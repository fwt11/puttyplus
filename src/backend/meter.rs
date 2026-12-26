//! 传输进展计量：**一条连接共享**（并发任务都往里写）。
//!
//! ⚠️ **为什么要有这个**：判「这次传输是不是卡死了」不能看**单个请求**
//!    花了多久，只能看**整条连接还有没有数据在动**。
//!
//! - 客户端一次预取 16 个 READ（每块 256KB），并发任务还共用一条通道
//!   ⇒ 排在后面的请求要等前面几十块都传完 ⇒ **慢链路上单个请求等几十秒
//!   是正常的**；
//! - 用「单请求超时」判死活 ⇒ **把慢链误判成服务器失联**
//!   （老毛病：russh-sftp 默认 10 秒 ⇒ 大文件必报 "读取 … 失败: Timeout"）。
//!
//! ⇒ 所以：库里的每请求截止时间只留作**兜底**（防真死锁），
//!   真正的判死在传输循环里做：**有数据在动就继续等，一个字节都不来
//!   才判死**。

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

/// 停滞判定的**下限**：再慢的链路，一块数据也不该这么久不来。
pub const STALL_FLOOR_MS: u64 = 60_000;
/// 停滞判定的**上限**：超过这么久还没进展 ⇒ 一定出问题了（别无限等）。
pub const STALL_CEIL_MS: u64 = 600_000;
/// 停滞上限相对「实测单块耗时」的倍数。
///
/// ⚠️ **为什么要按实测值放大**：链路慢 ⇒ 一块来得慢 ⇒ 停滞上限跟着放大
/// ⇒ **不需要为不同链路重调任何常数**。
pub const STALL_FACTOR: u64 = 4;

/// 进展计量（一条连接一份，跨并发任务共享）。
pub struct TransferMeter {
    /// 计时基准（单调时钟）。
    base: Instant,
    /// 累计收到的字节数（聚合；算速率用）。
    total_bytes: AtomicU64,
    /// 最近一次「有进展」的时刻（相对 `base` 的毫秒）。
    last_ms: AtomicU64,
    /// 单块耗时 EWMA（毫秒）。
    block_ms: AtomicU64,
}

impl Default for TransferMeter {
    fn default() -> Self {
        Self::new()
    }
}

impl TransferMeter {
    pub fn new() -> Self {
        let base = Instant::now();
        TransferMeter {
            base,
            total_bytes: AtomicU64::new(0),
            // 建表时刻当作「刚有进展」⇒ 空闲连接不会一上来就被判死
            last_ms: AtomicU64::new(0),
            block_ms: AtomicU64::new(0),
        }
    }

    fn now_ms(&self) -> u64 {
        self.base.elapsed().as_millis() as u64
    }

    /// 记一次进展：这一块收到了 `n` 字节，从发起到到手花了 `block_ms`。
    pub fn note(&self, n: u64, block_ms: u64) {
        if n == 0 {
            return;
        }
        self.total_bytes.fetch_add(n, Ordering::Relaxed);
        self.last_ms.store(self.now_ms(), Ordering::Relaxed);
        let old = self.block_ms.load(Ordering::Relaxed);
        // EWMA（新值占 1/4）⇒ 对偶发慢块不敏感，对持续变慢反应够快
        let next = if old == 0 {
            block_ms
        } else {
            old.saturating_mul(3) / 4 + block_ms / 4
        };
        self.block_ms.store(next, Ordering::Relaxed);
    }

    /// 距上次有进展过了多久（毫秒）。
    pub fn idle_ms(&self) -> u64 {
        self.now_ms().saturating_sub(self.last_ms.load(Ordering::Relaxed))
    }

    /// 实测单块耗时（毫秒，EWMA）。
    pub fn block_ms(&self) -> u64 {
        self.block_ms.load(Ordering::Relaxed)
    }

    /// 停滞上限（毫秒）：按实测单块耗时放大，带上下限。
    pub fn stall_limit_ms(&self) -> u64 {
        let want = self.block_ms().saturating_mul(STALL_FACTOR);
        want.clamp(STALL_FLOOR_MS, STALL_CEIL_MS)
    }

    /// 聚合字节数（算速率用）。
    pub fn total_bytes(&self) -> u64 {
        self.total_bytes.load(Ordering::Relaxed)
    }
}

/// 停滞判定（**纯函数**，好测）。
///
/// - `conn_idle_ms`：这条连接有多久**没收到任何字节**（跨并发任务）；
/// - `op_elapsed_ms`：本次操作（一次读/写）已经等了多久；
/// - `limit_ms`：自适应上限（见 [`TransferMeter::stall_limit_ms`]）。
///
/// ⚠️ **取两者的较小值**：连接早于本次操作就空闲了很久时，**不能一上来
///    就判死**（这次操作自己还没等到第一块数据）；反过来，本次操作已经
///    很久没进展、而连接上还有别的文件在动 ⇒ 连接还活着 ⇒ 继续等。
///
/// ⇒ 判据是「**整条连接还有没有数据在动**」，不是「这次请求花了多久」
///    ⇒ 慢链路（每块都要几秒）**不会被误判成卡死**。
pub fn stalled(conn_idle_ms: u64, op_elapsed_ms: u64, limit_ms: u64) -> bool {
    conn_idle_ms.min(op_elapsed_ms) >= limit_ms
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 连接早于本次操作就空闲了很久时不判死() {
        // 连接空闲了 10 分钟，但这次操作才刚开始 ⇒ 不该判死
        assert!(!stalled(600_000, 100, 60_000));
    }

    #[test]
    fn 本次操作很久没进展且整条连接也没动静才判死() {
        assert!(stalled(90_000, 90_000, 60_000));
    }

    #[test]
    fn 连接上还有别的文件在动就不判死() {
        // 本次操作等了 90 秒，但连接 1 秒前还有数据 ⇒ 连接还活着
        assert!(!stalled(1_000, 90_000, 60_000));
    }

    #[test]
    fn 停滞上限有上下限() {
        let m = TransferMeter::new();
        // 还没实测过 ⇒ 用下限
        assert_eq!(m.stall_limit_ms(), STALL_FLOOR_MS);
        // 实测一块要 5 秒 ⇒ 4 倍 = 20 秒，仍在下限之下 ⇒ 还是下限
        m.note(1024, 5_000);
        assert_eq!(m.stall_limit_ms(), STALL_FLOOR_MS);
        // 实测一块要 60 秒 ⇒ 4 倍 = 240 秒 ⇒ 按实测放大
        m.note(1024, 60_000);
        assert!(m.stall_limit_ms() > STALL_FLOOR_MS);
        assert!(m.stall_limit_ms() <= STALL_CEIL_MS);
    }

    #[test]
    fn 块耗时是滑动平均不是瞬时值() {
        let m = TransferMeter::new();
        m.note(1, 1_000);
        // 一次很慢的块只占 1/4 权重
        m.note(1, 9_000);
        let ms = m.block_ms();
        assert!(ms > 1_000 && ms < 9_000, "实测块耗时 {ms} 应该在 1000 与 9000 之间");
    }

    #[test]
    fn 有进展时空闲时间归零() {
        let m = TransferMeter::new();
        m.note(4096, 10);
        assert_eq!(m.idle_ms(), 0);
    }

    #[test]
    fn 零字节不算进展() {
        let m = TransferMeter::new();
        let before = m.total_bytes();
        m.note(0, 100);
        assert_eq!(m.total_bytes(), before);
    }
}