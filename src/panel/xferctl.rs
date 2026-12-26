//! 动态并发：**慢启动 + 涨不动就退**。
//!
//! ⚠️ **为什么不用固定并发数**：固定值要么太小（浪费带宽），要么太大
//!    （把服务器/链路灌满 ⇒ 服务端排队暴涨 ⇒ 慢链路上把传输判成超时）。
//! ⇒ 改成**按实测速率自适应**：
//!    - 起步 **1**（不一口灌满管道）；
//!    - 每采样一次聚合速率：加并发确实带来了提升 ⇒ 再加一档；
//!      没提升 ⇒ 链路/服务器已经饱和 ⇒ **退一档**（别硬撑）。
//!
//! ⚠️ **天花板是用户设置**（首选项 → 传输 → 并发）：动态只在它之下活动，
//!    用户永远能按自己的网设一个上限；这里的 5 只是"别超过用户说的"。
//!
//! ⚠️ **为什么上限之外还要"退"**：用户说的 5 是"最多 5"，不是"就要 5"；
//!    链路只有 200KB/s 时硬开 5 个，只会让每个都更慢、排队更长。

/// 一次调整的结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Adjust {
    /// 并发数不变。
    Keep,
    /// 并发数改成这个值。
    Set(usize),
}

/// 加并发之后，聚合速率至少要涨这么多，才算「加并发有用」。
pub const PROBE_GAIN: f64 = 1.05;

/// 速率比之前**明显**变快（这个倍数）⇒ 之前的「这一档没用」作废 ⇒ 重新试探。
///
/// ⚠️ **为什么要这一条**：判「加并发没用」是基于**当时**的速率；带宽后来
///    提上去了（换了线路、限速解除、服务器变快）⇒ 该再试一次 ⇒ 不然会
///    永远锁在低并发上（用户那边可能是限速/按流量计费的带宽）。
pub const REGAIN: f64 = 1.5;

/// 动态并发控制器。
#[derive(Debug, Clone)]
pub struct ConcurrencyController {
    /// 天花板（用户设置）。
    ceiling: usize,
    /// 当前并发数。
    current: usize,
    /// 上一次「加并发」时的聚合速率（字节/秒）。
    probe_rate: f64,
    /// 正处在「加完并发、等验证」的阶段？
    probing: bool,
    /// **已经证明"加不上去"的那一档**：别再往上试了（免得来回震荡）。
    failed_at: Option<usize>,
    /// 判「那一档没用」时的速率（用来判断链路是不是后来变快了）。
    failed_rate: f64,
}

impl ConcurrencyController {
    pub fn new(ceiling: usize) -> Self {
        let ceiling = ceiling.max(1);
        ConcurrencyController {
            ceiling,
            current: 1,
            probe_rate: 0.0,
            probing: false,
            failed_at: None,
            failed_rate: 0.0,
        }
    }

    /// 当前并发数（**实际**同时在传的文件数）。
    pub fn current(&self) -> usize {
        self.current
    }

    /// 天花板（用户设置的上限）。
    pub fn ceiling(&self) -> usize {
        self.ceiling
    }

    /// 用户改了上限（设置里改并发数）：当前值不能超过它。
    ///
    /// ⚠️ **改了上限 ⇒ 之前的试探结论作废**：用户改设置，通常意味着
    ///    "我的网络情况变了" ⇒ 值得重新试探一遍。
    pub fn set_ceiling(&mut self, ceiling: usize) -> Adjust {
        let ceiling = ceiling.max(1);
        if ceiling != self.ceiling {
            self.ceiling = ceiling;
            self.probing = false;
            self.failed_at = None;
            self.failed_rate = 0.0;
        }
        if self.current > self.ceiling {
            self.current = self.ceiling;
            self.probing = false;
            return Adjust::Set(self.current);
        }
        Adjust::Keep
    }

    /// 采样到一次聚合速率（字节/秒）⇒ 看要不要调并发。
    ///
    /// - `queue_pending`：队列里还有活儿（没活儿就别加了）。
    ///
    /// ⚠️ **只在"确实有流量"时喂**：速率为 0（什么都没在传）不算
    ///    "加并发没用" ⇒ 那会把并发数一路退到 1 再也起不来。
    pub fn on_rate(&mut self, rate: f64, queue_pending: bool) -> Adjust {
        if rate <= 0.0 {
            return Adjust::Keep;
        }
        if !queue_pending {
            // 没活儿了 ⇒ 别试探（也没必要）
            self.probing = false;
            return Adjust::Keep;
        }
        if !self.probing {
            // ⚠️ **链路后来明显变快了 ⇒ 之前的结论作废 ⇒ 可以再试一次**
            if self.failed_at.is_some() && self.failed_rate > 0.0 && rate >= self.failed_rate * REGAIN
            {
                self.failed_at = None;
                self.failed_rate = 0.0;
            }
            // 没在试探 ⇒ 往上加一档试试水（慢启动：1 → 2 → 3…）
            if self.current < self.probe_target() {
                self.current += 1;
                self.probing = true;
                self.probe_rate = rate;
                return Adjust::Set(self.current);
            }
            return Adjust::Keep;
        }
        // 正在验证上一次加并发有没有用
        if rate >= self.probe_rate * PROBE_GAIN {
            // 有提升 ⇒ 这一档留着，继续往上试
            self.probe_rate = rate;
            if self.current < self.probe_target() {
                self.current += 1;
                return Adjust::Set(self.current);
            }
            self.probing = false;
            return Adjust::Keep;
        }
        // 没提升 ⇒ 链路/服务器已经饱和 ⇒ 退一档，并且**记住这一档没用**
        // （免得下个周期又去试它，来回震荡）
        self.failed_at = Some(self.current);
        self.failed_rate = self.probe_rate;
        self.current = self.current.saturating_sub(1).max(1);
        self.probing = false;
        Adjust::Set(self.current)
    }

    /// 值得试探的最高档位。
    ///
    /// ⚠️ **已经证明没用的那档不再试** ⇒ 稳定收敛，不会来回震荡。
    fn probe_target(&self) -> usize {
        let hard = self.failed_at.map_or(self.ceiling, |f| f.saturating_sub(1));
        hard.min(self.ceiling).max(self.current)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 起步是1不是用户设的上限() {
        let c = ConcurrencyController::new(5);
        assert_eq!(c.current(), 1);
        assert_eq!(c.ceiling(), 5);
    }

    #[test]
    fn 有活儿就往上加一档() {
        let mut c = ConcurrencyController::new(5);
        assert_eq!(c.on_rate(1000.0, true), Adjust::Set(2));
        // 加档后速率明显提升 ⇒ 继续加
        assert_eq!(c.on_rate(1100.0, true), Adjust::Set(3));
        assert_eq!(c.on_rate(1200.0, true), Adjust::Set(4));
    }

    #[test]
    fn 涨不动就退一档() {
        let mut c = ConcurrencyController::new(5);
        assert_eq!(c.on_rate(1000.0, true), Adjust::Set(2));
        // 加到 2 之后速率没提升 ⇒ 退回去
        assert_eq!(c.on_rate(1000.0, true), Adjust::Set(1));
        assert_eq!(c.current(), 1);
    }

    #[test]
    fn 退过的那档不再试探() {
        let mut c = ConcurrencyController::new(5);
        c.on_rate(1000.0, true); // → 2
        c.on_rate(1000.0, true); // 没用 ⇒ 回 1，且记住"2 没用"
        // 后面再采样也不该再涨（免得来回震荡）
        for _ in 0..5 {
            assert_eq!(c.on_rate(1000.0, true), Adjust::Keep);
        }
        assert_eq!(c.current(), 1);
    }

    #[test]
    fn 没活儿不加() {
        let mut c = ConcurrencyController::new(5);
        assert_eq!(c.on_rate(1000.0, false), Adjust::Keep);
        assert_eq!(c.current(), 1);
    }

    #[test]
    fn 没流量不当成没用() {
        let mut c = ConcurrencyController::new(5);
        // 速率 0（还没开始传）⇒ 不该把并发退掉
        assert_eq!(c.on_rate(0.0, true), Adjust::Keep);
        assert_eq!(c.current(), 1);
    }

    #[test]
    fn 不超过用户设的上限() {
        let mut c = ConcurrencyController::new(2);
        assert_eq!(c.on_rate(1000.0, true), Adjust::Set(2));
        // 到上限了 ⇒ 不再加
        assert_eq!(c.on_rate(2000.0, true), Adjust::Keep);
        assert_eq!(c.current(), 2);
    }

    #[test]
    fn 链路变快了会重新试探() {
        let mut c = ConcurrencyController::new(5);
        c.on_rate(1000.0, true); // → 2
        c.on_rate(1000.0, true); // 没用 ⇒ 回 1，记住「2 没用」与当时的速率
        assert_eq!(c.current(), 1);
        // 速率没变 ⇒ 不再试探（免得来回震荡）
        assert_eq!(c.on_rate(1000.0, true), Adjust::Keep);
        // ⚠️ **带宽提上去了** ⇒ 该重新往上试
        assert_eq!(c.on_rate(2000.0, true), Adjust::Set(2));
    }

    #[test]
    fn 用户改上限会重新试探() {
        let mut c = ConcurrencyController::new(2);
        c.on_rate(1000.0, true); // → 2
        c.on_rate(1000.0, true); // 没用 ⇒ 回 1，记住"2 没用"
        // 用户把上限改成 5 ⇒ 之前的结论作废 ⇒ 可以再试
        c.set_ceiling(5);
        assert_eq!(c.current(), 1);
        assert_eq!(c.on_rate(1000.0, true), Adjust::Set(2));
    }

    #[test]
    fn 改上限会把当前值压回去() {
        let mut c = ConcurrencyController::new(5);
        c.on_rate(1000.0, true); // → 2
        c.on_rate(2000.0, true); // → 3
        assert_eq!(c.set_ceiling(2), Adjust::Set(2));
        assert_eq!(c.current(), 2);
    }
}