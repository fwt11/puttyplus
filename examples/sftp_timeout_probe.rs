#![allow(dead_code)]
//! **回归**：大文件在慢链路上**不该再报 Timeout**（阶段 244）。
//!
//! 用法：`cargo run --example sftp_timeout_probe`
//!
//! 做法：进程内跑一个 SFTP 服务端（russh-sftp 的 `server` 模块），它每次
//! `READ` 都故意慢 `READ_DELAY_MS` 毫秒（**模拟慢链路**）；客户端用
//! `tokio::io::duplex` 直接怼上去（跳过 SSH 传输层 —— 要验证的正是
//! **SFTP 协议层**的请求截止时间语义）。
//!
//! 服务端是**一个包一个包串行处理**的（`russh_sftp::server::run` 的循环），
//! 这跟 OpenSSH 的 sftp-server 一个连接一个进程、逐个回包的行为一致。
//! ⇒ 客户端预取出去的 N 个 READ 请求会**排队** ⇒ 排在后面的那个请求，
//! 从**发出**到**收到应答**要等前面 N-1 个都传完 —— 这个等待时间
//! **算在它的截止时间里**（老毛病的根）。
//!
//! **两个用例**：
//! ① **生产配置**（`backend::conn::sftp_client_config()`）⇒ 慢链路必须
//!    **传完**（这正是用户 2026-12-25 报的那个场景：10 秒 ⇒ 必 Timeout）；
//! ② **库默认配置**（每请求 10 秒）⇒ 必须复现出 Timeout（老行为，留作对照）。

use std::time::{Duration, Instant};

use russh_sftp::client::{Config, SftpSession};
use russh_sftp::protocol::{
    Attrs, Data, FileAttributes, Handle, OpenFlags, Status, StatusCode,
};
use russh_sftp::server::{run as sftp_server_run, Handler, StatusReply};
use tokio::io::AsyncReadExt;

/// 模拟的文件大小：4MB ⇒ 16 次 256KB 的 READ。
const FILE_SIZE: u64 = 4 * 1024 * 1024;
/// 服务端每给一块数据就慢这么久（模拟链路慢 + 服务端逐个处理）。
const READ_DELAY_MS: u64 = 800;
/// 客户端的读块大小：跟本项目 `XFER_CHUNK` 一致（64KB）。
const CHUNK: usize = 64 * 1024;

/// 慢服务端。
struct SlowServer;

impl Handler for SlowServer {
    type Error = StatusReply;

    fn unimplemented(&self) -> Self::Error {
        StatusReply::new(StatusCode::OpUnsupported)
    }

    async fn open(
        &mut self,
        id: u32,
        _filename: String,
        _pflags: OpenFlags,
        _attrs: FileAttributes,
    ) -> Result<Handle, Self::Error> {
        Ok(Handle {
            id,
            handle: "h1".to_string(),
        })
    }

    async fn read(
        &mut self,
        id: u32,
        _handle: String,
        offset: u64,
        len: u32,
    ) -> Result<Data, Self::Error> {
        // 慢链路：这一包数据「传输」要这么久
        tokio::time::sleep(Duration::from_millis(READ_DELAY_MS)).await;
        if offset >= FILE_SIZE {
            return Err(StatusReply::new(StatusCode::Eof));
        }
        let n = len.min((FILE_SIZE - offset) as u32);
        Ok(Data {
            id,
            data: vec![0u8; n as usize],
        })
    }

    async fn close(
        &mut self,
        id: u32,
        _handle: String,
    ) -> Result<Status, Self::Error> {
        Ok(Status {
            id,
            status_code: StatusCode::Ok,
            error_message: String::new(),
            language_tag: String::new(),
        })
    }

    async fn stat(
        &mut self,
        id: u32,
        _path: String,
    ) -> Result<Attrs, Self::Error> {
        Ok(Attrs {
            id,
            attrs: FileAttributes {
                size: Some(FILE_SIZE),
                ..Default::default()
            },
        })
    }
}

/// 跑一遍下载，返回 (结果描述, 已收到的字节, 耗时)。
async fn run_case(cfg: Config) -> (String, u64, f64) {
    let (client_side, server_side) = tokio::io::duplex(1024 * 1024);
    // 服务端在后台跑（tokio::spawn 由 server::run 自己做）
    let server = tokio::spawn(async move {
        sftp_server_run(server_side, SlowServer).await;
    });

    let sftp = SftpSession::new_with_config(client_side, cfg)
        .await
        .expect("握手失败");

    let mut f = sftp
        .open_with_flags("/root/app.tar.gz", OpenFlags::READ)
        .await
        .expect("打开失败");

    let mut buf = vec![0u8; CHUNK];
    let mut got: u64 = 0;
    let t0 = Instant::now();
    let msg = loop {
        match f.read(&mut buf).await {
            Ok(0) => break format!("成功：读完 {got} 字节"),
            Ok(n) => got += n as u64,
            Err(e) => break format!("失败：{e}"),
        }
    };
    let secs = t0.elapsed().as_secs_f64();
    server.abort();
    (msg, got, secs)
}

#[tokio::main]
async fn main() {
    println!("== 场景：慢链路（每次 READ 慢 {READ_DELAY_MS}ms），文件 {FILE_SIZE} 字节 ==");

    // ① **生产配置**：慢链路必须传完（用户 2026-12-25 报的场景）
    let (msg, got, secs) = run_case(puttyplus::backend::conn::sftp_client_config()).await;
    println!("[生产配置] {msg}｜已收 {got} 字节｜耗时 {secs:.1}s");

    // ② **库默认配置**（每请求 10 秒）：必须复现出 Timeout（老行为，对照）
    let (msg2, got2, secs2) = run_case(Config::default()).await;
    println!("[库默认 10s] {msg2}｜已收 {got2} 字节｜耗时 {secs2:.1}s");

    let ok = msg.contains("成功") && msg2.contains("Timeout");
    println!(
        "== 结论：{} ==",
        if ok {
            "符合预期（生产配置不再误杀慢链；库默认仍会超时）"
        } else {
            "不符合预期"
        }
    );
    if !ok {
        std::process::exit(1);
    }
}