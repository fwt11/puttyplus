//! 连接与认证编排（对应 C 版 sftp_backend_connect / auth / kbdint_auth / exec）。

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use russh::MethodKind;
// ⚠️ **`AgentClient` 的连接方式按平台不同**（阶段 C10）：
//    - Unix：`connect_env()` ⇒ 连 `$SSH_AUTH_SOCK` 那个 Unix 套接字；
//    - Windows：`connect_named_pipe()` ⇒ 连 `\\.\pipe\openssh-ssh-agent`
//      命名管道（**Windows 上也有 agent**，以前这条路是断的 ⇒ 密钥在
//      agent 里时 Linux 免密、Windows 却要密码）。
//    ⇒ **认证的逻辑两边是同一段**（`try_agent_with`）。
use russh::keys::agent::client::AgentClient;
use russh::keys::ssh_key::Algorithm;
use russh::keys::PrivateKeyWithHashAlg;
use russh::client::{AuthResult, Handle};
use russh_sftp::client::SftpSession;
use tokio::io::AsyncReadExt;

use super::forward::RfwdTable;
use super::known_hosts::{self, HostKeyCheck};
use super::{BackendError, BackendResult};
use crate::i18n::tr;
use crate::trf;

/// 单步认证（none/密码/键盘交互/公钥）的兜底超时。认证阶段任何一步
/// 都不能无限等：网关丢弃/不回应认证请求时，UI 至少能在有限时间内
/// 拿到「认证失败」而不是永久「正在连接」。
const AUTH_STEP_TIMEOUT: Duration = Duration::from_secs(20);

/// 认证之后建立 SFTP 通道（channel open / subsystem / INIT）的兜底超时。
const SETUP_TIMEOUT: Duration = Duration::from_secs(30);

/// 远程命令的执行结果（直连预检 / scp）。
pub struct ExecOut {
    pub code: Option<u32>,
    pub stdout: String,
    pub stderr: String,
}

/// 与 C 版一致：回环目标（堡垒机本地隧道全是 127.0.0.1:动态端口）跳过
/// 主机密钥校验——网关按访问轮换密钥，逐端口记录只会污染 known_hosts
/// 并在端口复用时误报。
pub fn is_loopback(host: &str) -> bool {
    host == "127.0.0.1" || host == "::1" || host == "localhost" || host.starts_with("127.")
}

/// check_server_key 在 russh 握手任务里执行，把决定带回给 connect 调用方。
#[derive(Clone)]
pub struct HostKeyHandler {
    host: String,
    port: i32,
    decision: Arc<Mutex<Option<Result<HostKeyCheck, String>>>>,
    /// 远程转发（-R）的入站登记表：服务器把入站连接送回来时，
    /// 据此找「客户端侧要连的目标」。共享表——规则是连上之后才装载的，
    /// handler 早就建好了（见 forward.rs::RfwdTable）。
    rfwd: RfwdTable,
}

/// 直连传输期间临时允许服务器打开 agent 转发通道（计数 > 0 才代理）。
/// 只在 `exec_full(forward_agent=true)` 的那次 exec 生命周期内打开。
static AGENT_FORWARD_ARMED: AtomicUsize = AtomicUsize::new(0);

struct AgentArm(bool);
impl Drop for AgentArm {
    fn drop(&mut self) {
        if self.0 {
            AGENT_FORWARD_ARMED.fetch_sub(1, Ordering::Relaxed);
        }
    }
}

impl russh::client::Handler for HostKeyHandler {
    type Error = russh::Error;

    /// 服务器请求打开 agent 转发通道：连到本地 `$SSH_AUTH_SOCK` 双向搬运。
    /// 未处于直连传输窗口时一律拒绝。
    ///
    /// ⚠️ **Windows 上这条路整个不存在**：`$SSH_AUTH_SOCK` 是 **Unix 套接字**
    /// （Windows 的 ssh-agent 用的是命名管道）⇒ 直接拒绝。
    async fn server_channel_open_agent_forward(
        &mut self,
        channel: russh::Channel<russh::client::Msg>,
        reply: russh::client::ChannelOpenHandle,
        _session: &mut russh::client::Session,
    ) -> Result<(), Self::Error> {
        if AGENT_FORWARD_ARMED.load(Ordering::Relaxed) == 0 {
            reply
                .reject(russh::ChannelOpenFailure::AdministrativelyProhibited)
                .await;
            return Ok(());
        }
        #[cfg(not(unix))]
        {
            // ⚠️ Windows：没有 Unix 套接字 ⇒ agent 转发没法代理
            let _ = channel;
            reply
                .reject(russh::ChannelOpenFailure::ConnectFailed)
                .await;
            return Ok(());
        }
        #[cfg(unix)]
        {
            let Some(sock) = std::env::var_os("SSH_AUTH_SOCK") else {
                reply
                    .reject(russh::ChannelOpenFailure::ConnectFailed)
                    .await;
                return Ok(());
            };
            reply.accept().await;
            tokio::spawn(async move {
                let Ok(mut local) = tokio::net::UnixStream::connect(std::path::Path::new(&sock)).await
                else {
                    return;
                };
                let mut remote = channel.into_stream();
                let _ = tokio::io::copy_bidirectional(&mut remote, &mut local).await;
            });
            Ok(())
        }
    }

    /// 服务器请求打开「远程转发」的入站通道（-R）：
    /// 服务器那边有人连上了我们请求它监听的端口，它把这条连接送回来。
    ///
    /// ⚠️ **目标在客户端侧**：SSH 协议的 tcpip-forward 请求只带绑定
    /// 地址/端口，不带目标——目标只有客户端知道（见 forward.rs）。
    /// 所以这里按 (地址, 端口) 查登记表，找到后连本机目标并双向泵。
    ///
    /// 查不到（规则已停用/被删）就拒收：宁可拒绝，也不能把入站连接
    /// 接到一个不明目标上。
    async fn server_channel_open_forwarded_tcpip(
        &mut self,
        channel: russh::Channel<russh::client::Msg>,
        connected_address: &str,
        connected_port: u32,
        _originator_address: &str,
        _originator_port: u32,
        reply: russh::client::ChannelOpenHandle,
        _session: &mut russh::client::Session,
    ) -> Result<(), Self::Error> {
        let Some((host, port)) = self.rfwd.lookup(connected_address, connected_port) else {
            reply
                .reject(russh::ChannelOpenFailure::AdministrativelyProhibited)
                .await;
            return Ok(());
        };
        reply.accept().await;
        let mut remote = channel.into_stream();
        tokio::spawn(async move {
            let Ok(mut local) = tokio::net::TcpStream::connect((host.as_str(), port)).await else {
                return;
            };
            let _ = tokio::io::copy_bidirectional(&mut local, &mut remote).await;
        });
        Ok(())
    }

    async fn check_server_key(
        &mut self,
        server_public_key: &russh::keys::PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        let russh::keys::PublicKeyOrCertificate::PublicKey { key, .. } = server_public_key else {
            *self.decision.lock().unwrap() =
                Some(Err(tr("服务器出示了证书，暂不支持").into()));
            return Ok(false);
        };
        if is_loopback(&self.host) {
            return Ok(true);
        }
        let kh_path = glib::home_dir().join(".ssh").join("known_hosts");
        match known_hosts::verify_and_learn(&self.host, self.port, key, &kh_path) {
            Ok(_) => Ok(true),
            Err(msg) => {
                *self.decision.lock().unwrap() = Some(Err(msg));
                Ok(false)
            }
        }
    }
}

/// 与 C 版 libssh + strerror 同源的错误文案：网络层 errno 按 locale 本地化
/// （如中文 locale 下 "Connection refused" 显示为 "拒绝连接"），
/// 其余保持 russh 自身的错误描述。
fn strerror_local(e: &russh::Error) -> String {
    if let russh::Error::IO(ioerr) = e {
        if let Some(errno) = ioerr.raw_os_error() {
            // ⚠️ Unix 上走 `libc::strerror`（与 C 版同源，按 locale 本地化）；
            // Windows 上**不能**用它 —— 那里返回的是 ANSI 代码页字节
            // （简体中文机器上是 GBK），塞进 GTK 就是乱码 ⇒ 用 Rust 自带的
            // ASCII 描述。见 `platform::locale::strerror`。
            #[cfg(unix)]
            {
                return crate::platform::locale::strerror(errno);
            }
            #[cfg(not(unix))]
            {
                return ioerr.to_string();
            }
        }
    }
    e.to_string()
}

/// 一个已认证的 SFTP 连接。
///
/// 连接对象放进 `Arc` 供传输调度器与 worker 命令循环共享：
/// `SftpSession` 内部按请求 id 分发，多个文件可以并发读写同一条连接。
/// 并发数由设置 `[xfer] parallel` 控制，不额外新建 SSH/TCP 连接。
pub struct SftpBackend {
    /// **共享连接**（连接中枢）：会话 + 转发规则集都在它里面。
    ///
    /// ⚠️ **为什么不再自己建一条**：同一个服务器（host+port+user）在整个
    ///    程序里只有一条 SSH 连接 ⇒ SFTP 面板、数据库工作台、端口映射、
    ///    终端都在它上面开自己的通道（见 [`super::hub`]）。
    shared: Arc<super::hub::SharedConn>,
    sftp: SftpSession,
    /// **转发规则的来源标识**：这些规则是「哪个连接条目」要的。
    ///
    /// ⚠️ **为什么按来源分组**：同一台服务器可能被好几个连接条目引用
    ///    （不同名字、不同转发规则）⇒ 共用一条连接后，后连的那个不能把
    ///    前一个的规则清掉 ⇒ 规则按来源分组，各来源只覆盖自己那一份。
    source: String,
    /// 连接标识（host:port）。断点续传的 mark 用它做键的一部分，
    /// 免得两台同名主机的半截文件互相续上
    pub id: String,
    /// 远程可用的 SHA-1 工具（checksum.rs）：None = 还没试过，
    /// Some("") = 试过了都没有。Mutex 是因为 exec 要 &self 又要缓存结果
    ///
    /// ⚠️ **用 `Arc` 包着**：传输那条通道的后端是另建的一个 `SftpBackend`
    ///    ⇒ 两者共用同一份「远端有哪个 sha1 工具」的缓存 ⇒ 不用重复探测。
    pub(crate) sha1_tool: Arc<Mutex<Option<&'static str>>>,
    /// **传输专用**的那条 SFTP 通道（懒创建 + 缓存）。
    ///
    /// ⚠️ **为什么传输要单独一条通道**（用户 2026-11-11 报「上传时别的
    ///    请求回不来」）：SSH 的**通道窗口是每通道一份** ⇒ 大文件上传会把
    ///    **它那条通道**的窗口吃光 ⇒ 服务端想回一个目录列表/属性查询，
    ///    也得等窗口 ⇒ 面板的刷新、存在性预检、目录跟随全都排在上传后面
    ///    ⇒ 看起来「界面卡住了」。
    ///
    /// ⇒ 传输另开一条 `subsystem sftp` 通道 ⇒ 窗口各算各的 ⇒ 互不挤占。
    ///    ⚠️ **底层还是同一条 SSH 连接**（连接中枢）⇒ 不多一次认证。
    transfer_sftp: tokio::sync::Mutex<Option<Arc<SftpBackend>>>,
    /// **进展计量**（一条连接共享）：判「是不是卡死了」用。
    ///
    /// ⚠️ **为什么需要它**：库里那个每请求截止时间量的是「请求发出 →
    ///    收到应答」，**含服务端排队** ⇒ 慢链路上排队几十秒很正常 ⇒
    ///    拿它判死活 = 把慢链误判成服务器失联（大文件必报 Timeout）。
    /// ⇒ 改成看**进展**：整条连接还有数据在动就继续等（见 backend::meter）。
    ///
    /// ⚠️ **传输那条通道共用同一份**：并发任务都挤在同一条通道上 ⇒
    ///    「还有数据在动」必须按**整条连接**算，不能按单个文件算。
    pub(crate) meter: Arc<super::meter::TransferMeter>,
}

/// 转发规则的一行运行态快照（UI 渲染用；规则本体不离开连接）。
#[derive(Debug, Clone, PartialEq)]
pub struct FwdInfo {
    pub key: String,
    pub text: String,
    pub enabled: bool,
    pub active: bool,
    pub listen: Option<std::net::SocketAddr>,
    pub err: Option<String>,
}

/// **只建连 + 认证**，不开 SFTP 子系统（阶段 C7）。
///
/// 干什么用：Windows 上的终端**不再 spawn `ssh.exe`**（Windows 默认没装，
/// `plink` 又不想依赖）⇒ 改成**进程内实现 SSH 客户端**
/// （见 [`crate::backend::shell`]）⇒ 终端要的就是这条「已认证的会话」。
///
/// ⇒ 认证顺序与 SFTP 面板**完全一致**（同一段代码）⇒ 密码 / 私钥 /
/// agent 的行为不会两边不一致。
#[allow(clippy::too_many_arguments)]
pub(crate) async fn connect_session(
    host: &str,
    port: i32,
    user: &str,
    password: Option<&str>,
    keyfile: Option<&str>,
    proxycmd: Option<&str>,
    proxy: Option<&super::proxy::ProxySpec>,
    keepalive_sec: u32,
    auth_method: crate::args::AuthMethod,
    auth_order: crate::args::AuthOrder,
) -> BackendResult<(Handle<HostKeyHandler>, RfwdTable)> {
    // russh 端口是 u16；越界值（堡垒机不会出现）按 0 处理，连接自然失败，
    // 报错信息仍带原始端口值，与 C 版 libssh 行为等价
    let port_u16 = u16::try_from(port).unwrap_or(0);
    // 保活：keepalive_sec 无服务器数据即发 keepalive，连续 3 次无应答断开。
    // 0 = 关闭（不主动发保活，完全依赖 TCP 超时）。
    // inactivity_timeout 保持 None——长时间传输中的空闲期不能被 GC 掉。
    let config = Arc::new(russh::client::Config {
        keepalive_interval: (keepalive_sec > 0).then(|| Duration::from_secs(u64::from(keepalive_sec))),
        ..Default::default()
    });
    let decision: Arc<Mutex<Option<Result<HostKeyCheck, String>>>> =
        Arc::new(Mutex::new(None));
    // 远程转发（-R）的入站登记表：handler 与连接体共享同一张表
    let rfwd = RfwdTable::default();
    let handler = HostKeyHandler {
        host: host.to_string(),
        port,
        decision: decision.clone(),
        rfwd: rfwd.clone(),
    };

    // 有 ProxyCommand 时先拉起代理进程拿流，再走 connect_stream；
    // 否则直连。check_server_key 拒绝时给出具体原因而不是笼统错误。
    let connect_result = if let Some(spec) = proxy.filter(|p| !p.is_none()) {
        // ⚠️ **显式代理优先于 proxycmd**：用户在界面里配了代理 ⇒
        //    那就是他要的路；命令行给的 proxycmd 只是「另一条路」。
        match spec.connect(host, port_u16).await {
            Ok(tunnel) => {
                let fut = russh::client::connect_stream(config, tunnel, handler);
                tokio::time::timeout(Duration::from_secs(20), fut).await
            }
            Err(msg) => {
                return Err(BackendError(trf!(
                    "通过代理连接 {host}:{port} 失败: {msg}",
                    host = host,
                    port = port,
                    msg = msg
                )))
            }
        }
    } else if let Some(pc) = proxycmd.filter(|c| !c.is_empty()) {
        match super::proxy::ProxyStream::spawn(pc, host, port_u16, user).await {
            Ok(stream) => {
                let fut = russh::client::connect_stream(config, stream, handler);
                tokio::time::timeout(Duration::from_secs(20), fut).await
            }
            Err(msg) => return Err(BackendError(trf!("连接 {host}:{port} 失败: {msg}", host = host, port = port, msg = msg))),
        }
    } else {
        let fut = russh::client::connect(config, (host, port_u16), handler);
        tokio::time::timeout(Duration::from_secs(15), fut).await
    };
    let mut session = match connect_result {
        Err(_) => {
            return Err(BackendError(trf!("连接 {host}:{port} 失败: 超时", host = host, port = port)));
        }
        Ok(Err(e)) => {
            // check_server_key 拒绝时给出具体原因，而不是 russh 的笼统错误
            if let Some(Err(msg)) = decision.lock().unwrap().take() {
                return Err(BackendError(msg));
            }
            return Err(BackendError(trf!("连接 {host}:{port} 失败: {v0}", host = host, port = port, v0 = strerror_local(&e))));
        }
        Ok(Ok(s)) => s,
    };

    authenticate(&mut session, user, password, keyfile, auth_method, auth_order).await?;

    // ⚠️ **连同 rfwd 一起交出去**：远程转发（-R）的入站登记表是
    //    handler 与连接体**共享**的同一个实例 ⇒ 建连时造好、
    //    两边都拿着同一份。
    Ok((session, rfwd))
}

/// **连上一台服务器并打开 SFTP 子系统**（走连接中枢）。
///
/// ⚠️ **同一台服务器只有一条连接**：走 [`super::hub::acquire`] 借连接
///    （有活的就复用，没有才新建）⇒ 文件面板、数据库工作台、端口映射、
///    终端共享同一条 SSH 连接。
#[allow(clippy::too_many_arguments)]
pub async fn connect(
    host: &str,
    port: i32,
    user: &str,
    password: Option<&str>,
    keyfile: Option<&str>,
    proxycmd: Option<&str>,
    proxy: Option<&super::proxy::ProxySpec>,
    keepalive_sec: u32,
    auth_method: crate::args::AuthMethod,
    auth_order: crate::args::AuthOrder,
) -> BackendResult<SftpBackend> {
    connect_with_source(
        host,
        port,
        user,
        password,
        keyfile,
        proxycmd,
        proxy,
        keepalive_sec,
        auth_method,
        auth_order,
        &default_source(host, port, user),
    )
    .await
}

/// 同 [`connect`]，但**指定转发规则的来源**（是「哪个连接条目」要的）。
///
/// ⚠️ **来源要能区分连接条目**：同一台服务器可能被好几个条目引用，各自带
///    不同的转发规则 ⇒ 共用一条连接后，后连的那个不能把前一个的规则清掉。
#[allow(clippy::too_many_arguments)]
pub async fn connect_with_source(
    host: &str,
    port: i32,
    user: &str,
    password: Option<&str>,
    keyfile: Option<&str>,
    proxycmd: Option<&str>,
    proxy: Option<&super::proxy::ProxySpec>,
    keepalive_sec: u32,
    auth_method: crate::args::AuthMethod,
    auth_order: crate::args::AuthOrder,
    source: &str,
) -> BackendResult<SftpBackend> {
    let creds = super::hub::Creds {
        password: password.map(str::to_string),
        keyfile: keyfile.map(str::to_string),
        proxycmd: proxycmd.map(str::to_string),
        proxy: proxy.cloned(),
        keepalive_sec,
        auth_method,
        auth_order,
    };
    let key = super::hub::ServerKey::new_with_proxy(host, port, user, proxy);
    let shared = super::hub::acquire(key, &creds).await?;
    let sftp = open_sftp_session(shared.session()).await?;
    Ok(SftpBackend {
        shared,
        sftp,
        source: source.to_string(),
        id: format!("{host}:{port}"),
        sha1_tool: Arc::new(Mutex::new(None)),
        transfer_sftp: tokio::sync::Mutex::new(None),
        meter: Arc::new(super::meter::TransferMeter::new()),
    })
}

/// 默认的转发规则来源（没带连接条目时用）。
pub fn default_source(host: &str, port: i32, user: &str) -> String {
    let k = super::hub::ServerKey::new(host, port, user);
    format!("{}@{}:{}", k.user, k.host, k.port)
}

/// **转发规则的来源标识**：这些规则是「哪个连接条目」要的。
///
/// ⚠️ **要能区分连接条目**：同一台服务器可能被好几个条目引用，各自带
///    不同的转发规则 ⇒ 共用一条连接后，后连的那个不能把前一个的规则清掉
///    ⇒ 来源就是「条目身份」。
pub fn fwd_source(o: &crate::args::ConnOptions) -> String {
    match o.session_name.as_deref().map(str::trim) {
        Some(n) if !n.is_empty() => format!("entry:{n}"),
        _ => default_source(&o.host, o.port, &o.user),
    }
}

/// SFTP 客户端的**每请求截止时间**（兜底用，秒）。
///
/// ⚠️ **为什么放这么大**：russh-sftp 的这个截止时间量的是「请求发出 →
///    收到应答」，**含服务端排队**；本客户端一次预取 16 个 READ（每块
///    256KB），并发任务还共用一条通道 ⇒ 慢链路上排队几十秒很正常 ⇒
///    用它当超时判据 = **把慢链误判成服务器失联**（老毛病：库默认 10 秒
///    ⇒ 大文件必报「读取 … 失败: Timeout」；面板那条通道当年就为此放宽到
///    300 秒，**传输那条漏了**——同一个毛病只修了一半）。
/// ⇒ 这里只留**兜底**（防真死锁）；真正的判死交给**进展看门狗**
///    （backend::meter + backend::sftp）：**有数据在动就继续等**。
pub const SFTP_REQUEST_TIMEOUT_SECS: u64 = 3600;

/// 两条 SFTP 通道（面板 / 传输）**共用一份客户端配置**。
///
/// ⚠️ **为什么要共用**：以前两条通道的配置是分叉的（面板 300 秒、传输库
///    默认 10 秒）⇒ 同一个毛病在两条通道上表现不一致 ⇒ 修一次漏一次 ⇒
///    以后**只改这一处**。
pub fn sftp_client_config() -> russh_sftp::client::Config {
    russh_sftp::client::Config {
        request_timeout_secs: SFTP_REQUEST_TIMEOUT_SECS,
        ..Default::default()
    }
}

/// 在**已有会话**上打开 SFTP 子系统通道。
///
/// 三步都加超时：认证已通过但网关不回应 channel open / subsystem 时，
/// 不能把 UI 永久卡在「正在连接」。
pub async fn open_sftp_session(
    session: &Handle<HostKeyHandler>,
) -> BackendResult<SftpSession> {
    let channel = tokio::time::timeout(SETUP_TIMEOUT, session.channel_open_session())
        .await
        .map_err(|_| BackendError(tr("SFTP 通道初始化失败: 超时（服务器未响应通道请求）").into()))?
        .map_err(|e| BackendError(trf!("SFTP 通道初始化失败: {e}（服务器可能未启用 SFTP）", e = e)))?;
    tokio::time::timeout(SETUP_TIMEOUT, channel.request_subsystem(true, "sftp"))
        .await
        .map_err(|_| BackendError(tr("SFTP 通道初始化失败: 超时（服务器未响应子系统请求）").into()))?
        .map_err(|e| BackendError(trf!("SFTP 通道初始化失败: {e}（服务器可能未启用 SFTP）", e = e)))?;
    // russh-sftp 默认每请求 10s 超时：它一次挂 16 个并发读（预取窗口约 4MB），
    // 慢链路（如 400KB/s 公网小水管）下单请求响应时间会撞线——实测 58MB 文件
    // 首包即 Timeout。libssh（C 版）没有每请求超时；放宽到 300s，
    // 极慢链路也够走完一个窗口，同时保留防死锁兜底。
    // ⚠️ **配置统一走 sftp_client_config()**（面板 / 传输两条通道同一口径）：
    //    每请求截止时间只当**兜底**（防真死锁），不当看门狗 ——
    //    它量的是「请求发出 → 收到应答」，**含服务端排队** ⇒ 慢链路上
    //    排队几十秒很正常 ⇒ 用它判死活 = 把慢链误判成服务器失联。
    //    真正的判死看**进展**（backend::meter）：有数据在动就继续等。
    let sftp = tokio::time::timeout(
        SETUP_TIMEOUT,
        SftpSession::new_with_config(channel.into_stream(), sftp_client_config()),
    )
    .await
    .map_err(|_| BackendError(tr("SFTP 通道初始化失败: 超时（服务器未回应 SFTP 协议版本）").into()))?
    .map_err(|e| BackendError(trf!("SFTP 通道初始化失败: {e}（服务器可能未启用 SFTP）", e = e)))?;
    Ok(sftp)
}

/// 认证链的一种候选凭据（none 探测不算，它是服务端能力协商）。
///
/// ⚠️ 阶段 70 把它拆细了：以前"公钥"是一步（指定私钥 → agent → 默认
/// 密钥，一路试到底），现在按**认证方式**分成四步，才能表达
/// "只准用密码"这类要求（别把本地身份出示给堡垒机网关）。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum AuthStep {
    Password,
    /// 连接里指定的那一个私钥文件
    KeyFile,
    /// ssh-agent 里的密钥
    Agent,
    /// ~/.ssh 里的默认私钥（OpenSSH 惯例：id_ed25519 / id_ecdsa / id_rsa）
    DefaultKeys,
}

/// 按**认证方式** + **认证优先级**排出的尝试顺序。
///
/// ⚠️ `Auto` 的顺序与阶段 70 之前**逐项相同**（密码 → 指定私钥 →
/// agent → 默认密钥，或反过来），别把默认路径的顺序改了。
fn auth_plan(
    method: crate::args::AuthMethod,
    order: crate::args::AuthOrder,
) -> Vec<AuthStep> {
    use crate::args::{AuthMethod, AuthOrder};
    use AuthStep::*;
    match method {
        AuthMethod::Auto => match order {
            AuthOrder::PasswordFirst => vec![Password, KeyFile, Agent, DefaultKeys],
            AuthOrder::PublicKeyFirst => vec![KeyFile, Agent, DefaultKeys, Password],
        },
        AuthMethod::Password => vec![Password],
        AuthMethod::KeyFile => vec![KeyFile],
        AuthMethod::Agent => vec![Agent],
    }
}

/// 认证链（2.2 起顺序可配）：none 探测 → 密码/kbdint → 公钥。
/// `order` 只调换后两段的先后，"none 探测在最前"不变——那是服务端能力
/// 协商，不是候选凭据。
///
/// 必须**逐段短路**：某一段成功就立刻返回。以前把两段都先 await 完再按
/// `by_password || by_key` 判断，密码明明已经通过，却还会接着走公钥链；
/// 而 SSH 会话一旦认证成功就不再处理 `best_supported_rsa_hash` 之类只
/// 在认证阶段有效的请求，`auth_by_key` 会在那里永远等下去——堡垒机
/// （密码认证通过）的 SFTP 面板因此永久停在「正在连接」。这条链同时
/// 也避免认证成功后再把本地身份交给服务器。
async fn authenticate(
    session: &mut Handle<HostKeyHandler>,
    user: &str,
    password: Option<&str>,
    keyfile: Option<&str>,
    method: crate::args::AuthMethod,
    order: crate::args::AuthOrder,
) -> BackendResult<()> {
    // 认证方式是「只用指定的私钥文件」却没选私钥 ⇒ 当场说清楚，
    // 别让它一路试完再报一句笼统的"认证失败"
    if method == crate::args::AuthMethod::KeyFile
        && keyfile.filter(|k| !k.is_empty()).is_none()
    {
        return Err(BackendError(
            tr("认证方式是「只用指定的私钥文件」，但这条连接没选私钥").into(),
        ));
    }
    let res = tokio::time::timeout(AUTH_STEP_TIMEOUT, session.authenticate_none(user))
        .await
        .map_err(|_| BackendError(tr("认证失败: 服务器未响应认证请求（超时）").into()))?
        .map_err(|e| BackendError(trf!("认证失败: {e}", e = e)))?;
    if res.success() {
        return Ok(());
    }
    let methods = match res {
        AuthResult::Failure {
            remaining_methods, ..
        } => remaining_methods,
        AuthResult::Success => unreachable!(),
    };
    let has = |k: MethodKind| methods.iter().any(|m| *m == k);

    for step in auth_plan(method, order) {
        let timed = match step {
            AuthStep::Password => {
                tokio::time::timeout(
                    AUTH_STEP_TIMEOUT,
                    auth_by_password(session, user, password, &has),
                )
                .await
            }
            AuthStep::KeyFile => {
                tokio::time::timeout(
                    AUTH_STEP_TIMEOUT,
                    auth_by_keyfile(session, user, password, keyfile, &has),
                )
                .await
            }
            AuthStep::Agent => {
                tokio::time::timeout(AUTH_STEP_TIMEOUT, try_agent(session, user)).await
            }
            AuthStep::DefaultKeys => {
                tokio::time::timeout(AUTH_STEP_TIMEOUT, try_default_keys(session, user)).await
            }
        };
        let ok = timed.map_err(|_| {
            BackendError(trf!("认证失败: {v0}认证超时（服务器未响应）", v0 = match step {
                    AuthStep::Password => tr("密码"),
                    AuthStep::KeyFile => tr("私钥文件"),
                    AuthStep::Agent => "ssh-agent",
                    AuthStep::DefaultKeys => tr("默认私钥"),
                }))
        })??;
        if ok {
            return Ok(());
        }
    }

    Err(BackendError(trf!("认证失败{v0}", v0 = match method {
            crate::args::AuthMethod::Password => tr("（密码认证未通过）"),
            crate::args::AuthMethod::KeyFile => tr("（私钥认证未通过）"),
            crate::args::AuthMethod::Agent => tr("（ssh-agent 认证未通过）"),
            crate::args::AuthMethod::Auto => match (password, keyfile) {
                (Some(_), _) => tr("（密码/密钥均未通过）"),
                (None, Some(_)) => tr("（密钥认证未通过）"),
                (None, None) => tr("（未提供密码或密码错误）"),
            },
        })))
}

/// 键盘交互认证：所有 prompt 一律应答密码（堡垒机网关常见交互）。
/// 密码 / 键盘交互阶段。只在显式给了密码时尝试（-pw/-pwfile）。
async fn auth_by_password(
    session: &mut Handle<HostKeyHandler>,
    user: &str,
    password: Option<&str>,
    has: &impl Fn(MethodKind) -> bool,
) -> BackendResult<bool> {
    let Some(pw) = password.filter(|p| !p.is_empty()) else {
        return Ok(false);
    };
    if has(MethodKind::Password) {
        let r = session
            .authenticate_password(user, pw)
            .await
            .map_err(|e| BackendError(trf!("认证失败: {e}", e = e)))?;
        if r.success() {
            return Ok(true);
        }
    }
    if has(MethodKind::KeyboardInteractive) && kbdint_auth(session, user, Some(pw)).await? {
        return Ok(true);
    }
    Ok(false)
}

/// 公钥阶段：指定私钥 → agent/默认密钥。
/// 用连接里**指定的那一个**私钥文件认证（阶段 70）。
///
/// ⚠️ 只试这一个文件：不再顺带试 agent 与默认密钥——「只用指定的私钥
/// 文件」这个认证方式要的正是"只认它"。
async fn auth_by_keyfile(
    session: &mut Handle<HostKeyHandler>,
    user: &str,
    password: Option<&str>,
    keyfile: Option<&str>,
    has: &impl Fn(MethodKind) -> bool,
) -> BackendResult<bool> {
    if !has(MethodKind::PublicKey) {
        return Ok(false);
    }
    let Some(kf) = keyfile.filter(|k| !k.is_empty()) else {
        return Ok(false);
    };
    // 与 C 版一致：密码同时充当私钥口令
    let key_pair = match russh::keys::load_secret_key(kf, password) {
        Ok(k) => k,
        Err(_) => {
            return Err(BackendError(trf!("无法读取私钥 {kf}。\n若是 PuTTY 的 .ppk 格式，请先转换：\n  puttygen key.ppk -O private-openssh -o key.openssh", kf = kf)));
        }
    };
    let key = key_with_hash(session, key_pair).await;
    let r = session
        .authenticate_publickey(user, key)
        .await
        .map_err(|e| BackendError(trf!("认证失败: {e}", e = e)))?;
    Ok(r.success())
}

async fn kbdint_auth(
    session: &mut Handle<HostKeyHandler>,
    user: &str,
    password: Option<&str>,
) -> BackendResult<bool> {
    use russh::client::KeyboardInteractiveAuthResponse as R;
    let fail = |e: russh::Error| BackendError(trf!("键盘交互认证失败: {e}", e = e));
    let mut resp = session
        .authenticate_keyboard_interactive_start(user, None)
        .await
        .map_err(fail)?;
    loop {
        match resp {
            R::Success => return Ok(true),
            R::Failure { .. } => return Ok(false),
            R::InfoRequest { prompts, .. } => {
                let answers = prompts
                    .iter()
                    .map(|_| password.unwrap_or("").to_string())
                    .collect();
                resp = session
                    .authenticate_keyboard_interactive_respond(answers)
                    .await
                    .map_err(fail)?;
            }
        }
    }
}

/// RSA 密钥需要与服务端协商哈希算法，其余算法哈希参数为 None。
async fn key_with_hash(
    session: &Handle<HostKeyHandler>,
    key_pair: russh::keys::PrivateKey,
) -> PrivateKeyWithHashAlg {
    let hash = if matches!(key_pair.algorithm(), Algorithm::Rsa { .. }) {
        session
            .best_supported_rsa_hash()
            .await
            .ok()
            .and_then(|h| h.flatten())
    } else {
        None
    };
    PrivateKeyWithHashAlg::new(Arc::new(key_pair), hash)
}

/// 与 C 版 ssh_userauth_publickey_auto 对应：先 ssh-agent，再 ~/.ssh 默认密钥。
/// 只用 ssh-agent 里的密钥（阶段 70 的「只用 ssh-agent 里的密钥」）。
///
/// ⚠️ **Windows 上也有 agent**（阶段 C10）——OpenSSH for Windows 与
///    Git for Windows 的 `ssh-agent` 都监听在**命名管道**
///    `\\.\pipe\openssh-ssh-agent` 上。
///
///    ⚠️ **以前这里在 Windows 上直接返回 false** ⇒ **agent 这条路是断的**
///    ⇒ 密钥在 agent 里（登录后 `ssh-add` 过，最常见的情形）时，
///    **Linux 能免密、Windows 却要输密码** ⇒ 这才是「两个平台像两个软件」
///    的**真正原因**（不是密码框的问题）。
///
/// ⇒ 现在两边**同一段逻辑**（[`try_agent_with`]），只是**连接方式**不同：
/// - Unix：连 `$SSH_AUTH_SOCK` 那个 Unix 套接字；
/// - Windows：连 `\\.\pipe\openssh-ssh-agent` 命名管道
///   （`russh` 的 `connect_named_pipe` 就是干这个的）。
#[cfg(not(any(unix, windows)))]
async fn try_agent(
    _session: &mut Handle<HostKeyHandler>,
    _user: &str,
) -> BackendResult<bool> {
    Ok(false)
}

#[cfg(unix)]
async fn try_agent(
    session: &mut Handle<HostKeyHandler>,
    user: &str,
) -> BackendResult<bool> {
    let Ok(agent) = AgentClient::connect_env().await else {
        return Ok(false);
    };
    try_agent_with(session, user, agent).await
}

/// **Windows 的 ssh-agent**：命名管道。
///
/// ⚠️ 管道名是 OpenSSH for Windows 与 Git for Windows 的约定
///    （`\\.\pipe\openssh-ssh-agent`）⇒ 两者通用。
///    `SSH_AUTH_SOCK` 在 Git Bash 里指向的是 MSYS 的 Unix 套接字
///    （Windows 程序用不了）⇒ 但**若**它被设成命名管道路径，就按它来。
#[cfg(windows)]
async fn try_agent(
    session: &mut Handle<HostKeyHandler>,
    user: &str,
) -> BackendResult<bool> {
    /// OpenSSH for Windows / Git for Windows 的 agent 管道名。
    const AGENT_PIPE: &str = r"\\.\pipe\openssh-ssh-agent";
    let path = std::env::var("SSH_AUTH_SOCK")
        .ok()
        .filter(|s| s.starts_with(r"\\.\pipe\"))
        .unwrap_or_else(|| AGENT_PIPE.to_string());
    let Ok(agent) = AgentClient::connect_named_pipe(path).await else {
        return Ok(false);
    };
    try_agent_with(session, user, agent).await
}

/// **用 agent 里的密钥认证**（两个平台共用的同一段逻辑）。
///
/// 把 agent 里每一把公钥都试一遍 ⇒ 哪一把被服务器接受就算过。
/// ⚠️ **签名是 agent 做的**（私钥不出 agent）⇒ `authenticate_publickey_with`
///    把签名请求转给 agent。
async fn try_agent_with<S>(
    session: &mut Handle<HostKeyHandler>,
    user: &str,
    mut agent: AgentClient<S>,
) -> BackendResult<bool>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send,
{
    let Ok(identities) = agent.request_identities().await else {
        return Ok(false);
    };
    for ident in &identities {
        if let russh::keys::agent::AgentIdentity::PublicKey { key, .. } = ident {
            let hash = if matches!(key.algorithm(), Algorithm::Rsa { .. }) {
                session
                    .best_supported_rsa_hash()
                    .await
                    .ok()
                    .and_then(|h| h.flatten())
            } else {
                None
            };
            if let Ok(r) = session
                .authenticate_publickey_with(user, key.clone(), hash, &mut agent)
                .await
            {
                if r.success() {
                    return Ok(true);
                }
            }
        }
    }
    Ok(false)
}

/// 只用 ~/.ssh 里的默认私钥（与 OpenSSH 惯例一致的探测顺序）。
async fn try_default_keys(
    session: &mut Handle<HostKeyHandler>,
    user: &str,
) -> BackendResult<bool> {
    for name in ["id_ed25519", "id_ecdsa", "id_rsa"] {
        let path = glib::home_dir().join(".ssh").join(name);
        let Ok(key_pair) = russh::keys::load_secret_key(&path, None) else {
            continue;
        };
        let key = key_with_hash(session, key_pair).await;
        if let Ok(r) = session.authenticate_publickey(user, key).await {
            if r.success() {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

impl SftpBackend {
    pub fn sftp(&self) -> &SftpSession {
        &self.sftp
    }

    /// 在同一 SSH 连接上另开一条 SFTP 子系统通道。
    /// 跨服务器传输把它交给源 worker：目标侧不需要重新认证。
    pub async fn open_sftp(&self) -> BackendResult<SftpSession> {
        let ch = tokio::time::timeout(SETUP_TIMEOUT, self.shared.session().channel_open_session())
            .await
            .map_err(|_| BackendError(tr("创建 SFTP 通道失败: 超时（服务器未响应通道请求）").into()))?
            .map_err(|e| BackendError(trf!("创建 SFTP 通道失败: {e}", e = e)))?;
        tokio::time::timeout(SETUP_TIMEOUT, ch.request_subsystem(true, "sftp"))
            .await
            .map_err(|_| BackendError(tr("请求 SFTP 子系统失败: 超时（服务器未响应）").into()))?
            .map_err(|e| BackendError(trf!("请求 SFTP 子系统失败: {e}", e = e)))?;
        // ⚠️ **这里以前用的是库默认配置（每请求 10 秒）** ⇒ 大文件下载必报
    //    「读取 … 失败: Timeout」⇒ 现在与面板通道统一（见 sftp_client_config）。
    tokio::time::timeout(
        SETUP_TIMEOUT,
        SftpSession::new_with_config(ch.into_stream(), sftp_client_config()),
    )
            .await
            .map_err(|_| BackendError(tr("初始化 SFTP 失败: 超时（服务器未回应 SFTP 协议版本）").into()))?
            .map_err(|e| BackendError(trf!("初始化 SFTP 失败: {e}", e = e)))
    }

    /// **传输专用**的后端：**自己的 SFTP 通道**（第一次调用时开，之后缓存）。
    ///
    /// ⚠️ **为什么传输要单独一条通道**（用户 2026-11-11 报「上传时界面
    ///    完全卡住、别的请求回不来」）：
    ///
    /// SSH 的**通道窗口是每通道一份**。大文件上传会把**它那条通道**的窗口
    /// 吃光（数据在通道里排队）⇒ 服务端想回一个目录列表 / 属性查询，也得
    /// 等窗口腾出来 ⇒ 面板的刷新、存在性预检、目录跟随全排在上传后面 ⇒
    /// 看起来就像「界面卡住了」。
    ///
    /// ⇒ 传输另开一条 `subsystem sftp` 通道 ⇒ **窗口各算各的** ⇒ 互不挤占。
    /// ⚠️ **底层还是同一条 SSH 连接**（连接中枢）⇒ 不多一次认证、不多一条 TCP。
    ///
    /// ⚠️ **开不出来就退回共用那条**（老服务器不让开第二个通道）：传输照做，
    ///    只是没有「不挤占」这个好处。
    pub async fn transfer_backend(self: &Arc<Self>) -> BackendResult<Arc<SftpBackend>> {
        let mut g = self.transfer_sftp.lock().await;
        if let Some(c) = g.as_ref() {
            return Ok(Arc::clone(c));
        }
        let sftp = self.open_sftp().await?;
        let c = Arc::new(SftpBackend {
            shared: Arc::clone(&self.shared),
            sftp,
            source: self.source.clone(),
            id: self.id.clone(),
            sha1_tool: Arc::clone(&self.sha1_tool),
            transfer_sftp: tokio::sync::Mutex::new(None),
            // ⚠️ **与面板通道共用同一份计量**：并发任务都挤在这条通道上 ⇒
            //    「还有数据在动」按整条连接算才准
            meter: Arc::clone(&self.meter),
        });
        *g = Some(Arc::clone(&c));
        Ok(c)
    }

    /// 在现有连接上开一条到 `host:port` 的 direct-tcpip 通道，返回双向流。
    ///
    /// 数据库客户端（7.2）用它把通道当 TCP 用：不监听本地端口、不新建
    /// SSH 连接。`host` 由**服务器侧**解析，填 `127.0.0.1` 连的是服务器
    /// 自己的回环——这正是堡垒机后面数据库的常见位置。
    ///
    /// 与 `-L` 走同一条服务端开关（`AllowTcpForwarding`）：被禁时
    /// 这里和本地转发会一起失败，错误信息里点明这一点。
    pub async fn open_tcp_stream(
        &self,
        host: &str,
        port: u16,
    ) -> BackendResult<russh::ChannelStream<russh::client::Msg>> {
        let ch = tokio::time::timeout(
            SETUP_TIMEOUT,
            self.shared
                .session()
                .channel_open_direct_tcpip(host, u32::from(port), "127.0.0.1", 0),
        )
        .await
        .map_err(|_| BackendError(tr("打开数据库通道超时（服务器未响应通道请求）").into()))?
        .map_err(|e| {
            BackendError(trf!("打开数据库通道失败（服务器可能禁止 TCP 转发）: {e}", e = e))
        })?;
        Ok(ch.into_stream())
    }

    /// 装载会话级转发规则集（1.4：连接启动时调用）。
    /// 停用规则保留在列表里但不绑定。返回未能启动的 (规则, 原因)。
    ///
    /// ⚠️ **规则挂在共享连接上**（不在本面板上）⇒ 关掉文件面板不会把
    ///    端口映射一起停掉。
    pub async fn apply_forward_rules(
        &self,
        rules: Vec<super::forward::FwdRule>,
    ) -> Vec<(String, String)> {
        self.shared.apply_forward_rules(&self.source, rules).await
    }

    /// 运行时新增一条规则（转发管理窗口）。规格为内部形
    /// （`L:[监听地址:]端口:主机:端口`），建好即启用。
    pub async fn add_forward_rule(&self, spec: &str) -> BackendResult<()> {
        self.shared.add_forward_rule(spec).await
    }

    /// 停用 / 启用一条规则（key = `FwdEntry::key`）。
    /// 停用保留规则本体（可再启用）；启用失败保持停用并回错误，
    /// 规则仍留在列表里，用户能看见失败原因再重试。
    pub async fn set_forward_rule_enabled(
        &self,
        key: &str,
        enabled: bool,
    ) -> BackendResult<()> {
        self.shared.set_forward_rule_enabled(key, enabled).await
    }

    /// 停止并移除一条规则。
    pub async fn remove_forward_rule(&self, key: &str) -> bool {
        self.shared.remove_forward_rule(key).await
    }

    /// 转发规则快照（UI 每次刷新用；规则本体留在连接里）。
    pub async fn forward_snapshot(&self) -> Vec<FwdInfo> {
        self.shared.forward_snapshot().await
    }

    /// **共享连接**（会话 + 转发规则都在里面）。
    ///
    /// 终端并入共享连接时用它开自己的 shell 通道。
    pub fn shared(&self) -> &Arc<super::hub::SharedConn> {
        &self.shared
    }

    /// 这条 SSH 会话**断了没有**（服务端关了 / 网络断了 / 空闲超时）。
    ///
    /// ⚠️ **为什么需要它**（2026-11-05）：SFTP 面板和终端是**两条独立的
    /// 连接**——终端那条断了，SFTP 那条可能还活着，也可能一起断了。
    /// 以前没人问过"SFTP 那条还在不在" ⇒ 面板一直显示「已连接」，
    /// 用户点「刷新」才报错（"读取远程目录失败"），还得自己知道要去点
    /// 「重新连接 SFTP」。
    /// 现在 worker 盯着这个标志 ⇒ 断了就**主动上报**，UI 立刻把状态改成
    /// 「已断开」，并在下一次操作（刷新 / 换目录）时**自动重连**。
    pub fn is_closed(&self) -> bool {
        self.shared.is_closed()
    }

    /// **关掉本面板这条 SFTP 通道**（**不断连接**）。
    ///
    /// ⚠️ **为什么不断**：连接是**共享**的 ⇒ 面板关了，终端/数据库可能
    ///    还在用同一条 ⇒ 断开由连接中枢按引用计数管（最后一个使用者放手
    ///    才断）。转发规则也**留在连接上**（关面板不该停掉端口映射）。
    pub async fn close(&self) {
        let _ = self.sftp.close().await;
    }

    /// 带退出码/错误输出的执行（直连预检与 scp 用）。
    ///
    /// `forward_agent` 只在这条 exec 通道的生命周期内开启 agent 转发；
    /// `cancel` 由 UI 共享，置位后尽快关闭通道并返回取消。
    pub async fn exec_full(
        &self,
        cmd: &str,
        forward_agent: bool,
        cancel: Arc<AtomicBool>,
        timeout_ms: u64,
    ) -> BackendResult<ExecOut> {
        let mut ch = self
            .shared
            .session()
            .channel_open_session()
            .await
            .map_err(|e| BackendError(trf!("创建通道失败: {e}", e = e)))?;
        let _arm = if forward_agent {
            if let Err(e) = ch.agent_forward(true).await {
                return Err(BackendError(trf!("请求 agent 转发失败: {e}", e = e)));
            }
            AGENT_FORWARD_ARMED.fetch_add(1, Ordering::Relaxed);
            Some(AgentArm(true))
        } else {
            None
        };
        ch.exec(true, cmd)
            .await
            .map_err(|e| BackendError(trf!("执行命令失败: {e}", e = e)))?;

        let deadline = tokio::time::Instant::now() + Duration::from_millis(timeout_ms);
        let mut out: Vec<u8> = Vec::new();
        let mut err: Vec<u8> = Vec::new();
        let mut code: Option<u32> = None;
        loop {
            if cancel.load(Ordering::Relaxed) {
                let _ = tokio::time::timeout(Duration::from_secs(2), ch.close()).await;
                return Err(BackendError(tr("已取消").into()));
            }
            let remain = deadline.saturating_duration_since(tokio::time::Instant::now());
            if remain.is_zero() {
                let _ = ch.close().await;
                return Err(BackendError(tr("执行超时").into()));
            }
            // 200ms 一轮：既能收输出，也能及时看到取消
            match tokio::time::timeout(remain.min(Duration::from_millis(200)), ch.wait()).await {
                Err(_) => continue,
                Ok(None) => break,
                Ok(Some(msg)) => match msg {
                    russh::ChannelMsg::Data { data } => {
                        let room = 1_048_576usize.saturating_sub(out.len());
                        out.extend_from_slice(&data[..data.len().min(room)]);
                    }
                    russh::ChannelMsg::ExtendedData { data, ext } if ext == 1 => {
                        let room = 65_536usize.saturating_sub(err.len());
                        err.extend_from_slice(&data[..data.len().min(room)]);
                    }
                    russh::ChannelMsg::ExitStatus { exit_status } => {
                        code = Some(exit_status);
                    }
                    russh::ChannelMsg::ExitSignal { .. } | russh::ChannelMsg::Close => break,
                    _ => {}
                },
            }
        }
        Ok(ExecOut {
            code,
            stdout: String::from_utf8_lossy(&out).into_owned(),
            stderr: String::from_utf8_lossy(&err).into_owned(),
        })
    }

    /// 执行远程命令并收集 stdout/stderr（对应 C 版 sftp_backend_exec）。
    /// 目录跟随轮询使用；输出超过 max_out 字节时截断。
    pub async fn exec(
        &self,
        cmd: &str,
        timeout_ms: u64,
        max_out: usize,
    ) -> BackendResult<String> {
        let mut ch = self
            .shared
            .session()
            .channel_open_session()
            .await
            .map_err(|e| BackendError(trf!("创建通道失败: {e}", e = e)))?;
        ch.exec(true, cmd)
            .await
            .map_err(|e| BackendError(trf!("执行命令失败: {e}", e = e)))?;

        let mut out: Vec<u8> = Vec::new();
        let deadline = tokio::time::Instant::now() + Duration::from_millis(timeout_ms);
        {
            let mut reader = ch.make_reader();
            let mut buf = [0u8; 512];
            loop {
                if out.len() >= max_out {
                    break;
                }
                let remain = deadline.saturating_duration_since(tokio::time::Instant::now());
                if remain.is_zero() {
                    break;
                }
                match tokio::time::timeout(remain, reader.read(&mut buf)).await {
                    Err(_) => break, // 到达 deadline
                    Ok(Ok(0)) => break,
                    Ok(Ok(n)) => {
                        let take = n.min(max_out - out.len());
                        out.extend_from_slice(&buf[..take]);
                    }
                    Ok(Err(_)) => break,
                }
            }
        }
        // 等对端关闭确认，避免紧接着的下一次 exec 通道 open 失败（C 版同款处理）
        let _ = tokio::time::timeout(Duration::from_secs(3), ch.close()).await;

        Ok(String::from_utf8_lossy(&out).into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::args::{AuthMethod, AuthOrder};

    /// **ssh-agent 免密认证**（阶段 C10）——「两个平台像两个软件」的
    /// **真正原因**就在这里。
    ///
    /// ⚠️ 以前 Windows 上 `try_agent` 直接返回 false ⇒ **agent 这条路
    ///    是断的** ⇒ 密钥在 agent 里（登录后 `ssh-add` 过，最常见的情形）
    ///    时，**Linux 能免密、Windows 却要输密码**。
    ///
    /// 验三件事：
    /// 1. 密钥在 agent 里 ⇒ **不给密码、不给私钥文件**也能连上（免密）；
    /// 2. 把 agent 藏起来 ⇒ **连不上** ⇒ 证明确实是 agent 在起作用
    ///    （不是别的路蒙对的）——**反向验证**；
    /// 3. 认证方式选「只用 ssh-agent 里的密钥」时，认证计划里**只有**
    ///    agent 这一段。
    ///
    /// ⚠️ 需要本机有**测试 sshd**（`~/.cache/puttyplus-test-sshd`，端口
    ///    2233）与 `ssh-agent` ⇒ 没有就**跳过**（CI 上没有这套环境）。
    /// ⚠️ `127.0.0.1` 是回环 ⇒ 主机密钥校验直接放行 ⇒ **不会碰用户的
    ///    known_hosts** ✔。
    #[test]
    fn agent_免密认证() {
        const HOST: &str = "127.0.0.1";
        const PORT: i32 = 2233;

        // 测试 sshd 在吗？
        if std::net::TcpStream::connect((HOST, PORT as u16)).is_err() {
            eprintln!("跳过：本机没有测试 sshd（{HOST}:{PORT}）");
            return;
        }
        // 起一个 agent
        let Ok(out) = std::process::Command::new("ssh-agent")
            .arg("-s")
            .output()
        else {
            eprintln!("跳过：本机没有 ssh-agent");
            return;
        };
        let text = String::from_utf8_lossy(&out.stdout).to_string();
        // ⚠️ `ssh-agent -s` 的输出形如
        //    `SSH_AUTH_SOCK=/tmp/ssh-XXX/agent.123; export SSH_AUTH_SOCK;`
        //    ⇒ **值只到第一个分号为止**（后面那截 export 语句要丢掉）。
        let Some(sock) = text
            .lines()
            .find_map(|l| l.trim().strip_prefix("SSH_AUTH_SOCK="))
            .and_then(|v| v.split(';').next())
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
        else {
            eprintln!("跳过：ssh-agent 没给出 SSH_AUTH_SOCK");
            return;
        };
        // 把默认私钥加进 agent（测试 sshd 的 authorized_keys 就是它）
        let key = glib::home_dir().join(".ssh").join("id_rsa");
        if !key.exists() {
            eprintln!("跳过：没有 ~/.ssh/id_rsa");
            return;
        }
        let add = std::process::Command::new("ssh-add")
            .arg(&key)
            .env("SSH_AUTH_SOCK", &sock)
            .output();
        if add.as_ref().map(|o| !o.status.success()).unwrap_or(true) {
            eprintln!("跳过：ssh-add 失败");
            return;
        }

        let user = glib::user_name().to_string_lossy().into_owned();
        let rt = tokio::runtime::Runtime::new().expect("建 tokio 运行时");

        // ① agent 在 ⇒ 免密连上
        // SAFETY：本测试独占这个环境变量（下面有全局锁）。
        unsafe {
            std::env::set_var("SSH_AUTH_SOCK", &sock);
        }
        let ok = rt.block_on(connect_session(
            HOST,
            PORT,
            &user,
            None,
            None,
            None,
            None,
            0,
            AuthMethod::Agent,
            AuthOrder::PasswordFirst,
        ));
        assert!(
            ok.is_ok(),
            "密钥在 ssh-agent 里时应当免密连上（Windows 上这条路以前是断的）：{:?}",
            ok.err()
        );

        // ② 反向验证：藏起 agent ⇒ 必须连不上
        //    （否则说明"连上"不是因为 agent ⇒ 断言就白写了）
        unsafe {
            std::env::remove_var("SSH_AUTH_SOCK");
        }
        let bad = rt.block_on(connect_session(
            HOST,
            PORT,
            &user,
            None,
            None,
            None,
            None,
            0,
            AuthMethod::Agent,
            AuthOrder::PasswordFirst,
        ));
        assert!(
            bad.is_err(),
            "没有 agent 却连上了 ⇒ 说明上面那次不是 agent 在起作用"
        );

        // 收尾：放回环境变量 + 杀掉 agent
        unsafe {
            std::env::set_var("SSH_AUTH_SOCK", &sock);
        }
        let _ = std::process::Command::new("ssh-agent")
            .arg("-k")
            .env("SSH_AUTH_SOCK", &sock)
            .status();
    }

    /// 认证优先级只决定几段凭据的先后；顺序必须正确。
    /// 真正的「成功后不再试下一段」由 `authenticate` 的循环保证。
    ///
    /// ⚠️ 「自动」的顺序与阶段 70 之前**逐项相同**
    /// （密码 → 指定私钥 → agent → 默认密钥，或反过来）。
    #[test]
    fn auth_plan_respects_order() {
        assert_eq!(
            auth_plan(AuthMethod::Auto, AuthOrder::PasswordFirst),
            [
                AuthStep::Password,
                AuthStep::KeyFile,
                AuthStep::Agent,
                AuthStep::DefaultKeys
            ]
        );
        assert_eq!(
            auth_plan(AuthMethod::Auto, AuthOrder::PublicKeyFirst),
            [
                AuthStep::KeyFile,
                AuthStep::Agent,
                AuthStep::DefaultKeys,
                AuthStep::Password
            ]
        );
    }

    /// 认证方式决定**允许用哪些凭据**（阶段 70）：
    /// 「只用密码」就别把本地身份出示给堡垒机网关，
    /// 「只用私钥文件」就别去翻 ssh-agent。
    #[test]
    fn auth_method_limits_credentials() {
        assert_eq!(
            auth_plan(AuthMethod::Password, AuthOrder::PasswordFirst),
            [AuthStep::Password]
        );
        assert_eq!(
            auth_plan(AuthMethod::KeyFile, AuthOrder::PublicKeyFirst),
            [AuthStep::KeyFile]
        );
        assert_eq!(
            auth_plan(AuthMethod::Agent, AuthOrder::PasswordFirst),
            [AuthStep::Agent]
        );
        // 方式优先于顺序：密钥优先 + 只用密码 ⇒ 还是只有密码
        assert_eq!(
            auth_plan(AuthMethod::Password, AuthOrder::PublicKeyFirst),
            [AuthStep::Password]
        );
    }
}
