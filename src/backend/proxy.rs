//! ProxyCommand 支持（对应 OpenSSH 的 `-o ProxyCommand`）：
//! 展开 %h/%p/%r 令牌后用 `sh -c` 拉起代理命令，把它的 stdin/stdout
//! 包装成 AsyncRead+AsyncWrite 流喂给 russh 的 `connect_stream`。

use std::pin::Pin;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio::net::TcpStream;
use zeroize::Zeroizing;
use tokio::process::{Child, ChildStdin, ChildStdout};
use crate::i18n::tr;
use crate::trf;

/// 展开代理命令中的 OpenSSH 令牌：%h=主机 %p=端口 %r=用户。
fn expand(cmd: &str, host: &str, port: u16, user: &str) -> String {
    cmd.replace("%h", host)
        .replace("%p", &port.to_string())
        .replace("%r", user)
}

pub struct ProxyStream {
    rx: ChildStdout,
    tx: ChildStdin,
    _child: Child,
    stderr: Arc<Mutex<String>>,
}

impl ProxyStream {
    /// 拉起代理进程并返回流。失败时错误信息尽量带上代理进程的 stderr。
    pub async fn spawn(
        cmd: &str,
        host: &str,
        port: u16,
        user: &str,
    ) -> Result<ProxyStream, String> {
        let expanded = expand(cmd, host, port, user);
        let child = tokio::process::Command::new("sh")
            .arg("-c")
            .arg(&expanded)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| trf!("代理命令启动失败（{expanded}）: {e}", expanded = expanded, e = e))?;

        let mut child = child;
        let rx = child
            .stdout
            .take()
            .ok_or_else(|| tr("代理命令无 stdout").to_string())?;
        let tx = child
            .stdin
            .take()
            .ok_or_else(|| tr("代理命令无 stdin").to_string())?;
        let stderr_pipe = child.stderr.take().ok_or_else(|| tr("代理命令无 stderr").to_string())?;

        // 收集代理进程 stderr，连接失败时给用户看原因（代理工具都往 stderr 写诊断）
        let stderr = Arc::new(Mutex::new(String::new()));
        {
            let sink = Arc::clone(&stderr);
            tokio::spawn(async move {
                use tokio::io::AsyncReadExt;
                let mut err = stderr_pipe;
                let mut buf = Vec::new();
                // 读到 EOF；进程由 kill_on_drop 兜底回收
                let _ = err.read_to_end(&mut buf).await;
                if let Ok(text) = String::from_utf8(buf) {
                    *sink.lock().unwrap() = text;
                }
            });
        }

        Ok(ProxyStream {
            rx,
            tx,
            _child: child,
            stderr,
        })
    }

    /// 代理进程已输出的诊断文本（截断到末尾 500 字符）。
    pub fn stderr_tail(&self) -> String {
        let g = self.stderr.lock().unwrap();
        let s = g.trim();
        if s.chars().count() <= 500 {
            s.to_string()
        } else {
            s.chars().skip(s.chars().count() - 500).collect()
        }
    }
}

impl AsyncRead for ProxyStream {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.rx).poll_read(cx, buf)
    }
}

impl AsyncWrite for ProxyStream {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<Result<usize, std::io::Error>> {
        Pin::new(&mut self.tx).poll_write(cx, buf)
    }

    fn poll_flush(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Result<(), std::io::Error>> {
        Pin::new(&mut self.tx).poll_flush(cx)
    }

    fn poll_shutdown(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Result<(), std::io::Error>> {
        // 关闭写端即可让代理进程收到 EOF 而退出（kill_on_drop 兜底）
        Pin::new(&mut self.tx).poll_shutdown(cx)
    }
}


/* ==================================================================
 * 代理服务器支持（阶段 218）
 * ==================================================================
 *
 * 干什么用：让用户可以给**每条连接**配一个代理（类型/主机/端口/账号/密码），
 * 连接远程服务器时**先连代理、再由代理把流量转到目标**。
 *
 * ⚠️ **为什么不用「spawn 一条 proxycmd 命令」了事**：
 * - 那是 OpenSSH 的做法（`-o ProxyCommand=...`）⇒ 用户得自己先装
 *   proxychains / connect / nc 之类的东西 ⇒ 不是「设一下就能用」；
 * - 而且 ProxyCommand 那条路**只对外部 ssh 有用**（进程内的 russh
 *   没有这个概念）⇒ 同一个代理设置在两条链路上行为会不一样。
 *
 * ⇒ 这里**自己实现握手**（SOCKS5 / SOCKS4 / HTTP CONNECT）⇒ 两条链路
 *   （进程内 SSH、外部 ssh）用**同一份**代理设置、行为一致。
 */

/// **代理类型**（对齐 PuTTY 的 ProxyType 枚举）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ProxyKind {
    /// 不走代理（直连）
    #[default]
    None,
    /// SOCKS4（**只能** IPv4 目标 ⇒ 域名要先解析成 IP）
    Socks4,
    /// SOCKS5（目标可以是域名 ⇒ 由代理那边做 DNS）
    Socks5,
    /// HTTP CONNECT（HTTP 代理的隧道模式）
    Http,
}

impl ProxyKind {
    /// 落盘用的短名（ini 的 `proxy_type` 键）。
    pub fn as_str(&self) -> &'static str {
        match self {
            ProxyKind::None => "none",
            ProxyKind::Socks4 => "socks4",
            ProxyKind::Socks5 => "socks5",
            ProxyKind::Http => "http",
        }
    }

    /// 解析落盘的短名（多认几个常见别名，免得用户手改 ini 时踩坑）。
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "none" | "" => Some(ProxyKind::None),
            "socks4" => Some(ProxyKind::Socks4),
            "socks5" | "socks" => Some(ProxyKind::Socks5),
            "http" | "http-connect" | "httpconnect" => Some(ProxyKind::Http),
            _ => None,
        }
    }

    /// 界面上显示的名字（下拉框里那几项）。
    pub fn label(&self) -> &'static str {
        match self {
            ProxyKind::None => tr("不使用代理"),
            ProxyKind::Socks4 => tr("SOCKS4 代理"),
            ProxyKind::Socks5 => tr("SOCKS5 代理"),
            ProxyKind::Http => tr("HTTP CONNECT 代理"),
        }
    }

    /// **默认端口**（用户没填端口时用；与 PuTTY 的默认值一致）。
    pub fn default_port(&self) -> u16 {
        match self {
            ProxyKind::None => 0,
            ProxyKind::Socks4 | ProxyKind::Socks5 => 1080,
            ProxyKind::Http => 8080,
        }
    }
}

/// **一条连接的代理设置**（连接编辑器「会话」页填的那几项）。
///
/// ⚠️ **密码用 `Zeroizing` 包着**：它跟 SSH 密码一个待遇（释放时抹零）
/// ⇒ 代理密码也不会在内存里留残迹。
#[derive(Debug, Clone, Default)]
pub struct ProxySpec {
    pub kind: ProxyKind,
    pub host: String,
    pub port: u16,
    /// 代理账号（HTTP CONNECT 用 Basic 认证；SOCKS5 用用户名/密码）
    pub user: String,
    /// 代理密码
    pub password: Option<Zeroizing<String>>,
}

impl PartialEq for ProxySpec {
    /// ⚠️ **手写**（不 derive）：`Zeroizing` 不保证实现 `PartialEq`
    /// ⇒ 这里比**明文**（代理密码不进日志、不进界面，只用来判等）。
    fn eq(&self, other: &Self) -> bool {
        self.kind == other.kind
            && self.host == other.host
            && self.port == other.port
            && self.user == other.user
            && self.password.as_ref().map(|p| p.as_str())
                == other.password.as_ref().map(|p| p.as_str())
    }
}

impl ProxySpec {
    /// **这份设置是不是「不用代理」**。
    ///
    /// ⚠️ **主机为空也算不用**：用户在下拉框里选了 SOCKS5 但没填主机
    /// ⇒ 那就当没配代理（直连），而不是拿一个空主机去连（必然失败）。
    pub fn is_none(&self) -> bool {
        self.kind == ProxyKind::None || self.host.trim().is_empty()
    }

    /// **代理的「身份标签」**：连接中枢按它区分连接。
    ///
    /// ⚠️ **为什么连接中枢要认这个**：同一台服务器用**不同的代理**时，
    ///   那是**两条不同的物理链路**（走的出口不一样）⇒ 不能共用一条
    ///   SSH 连接 ⇒ 代理必须进复用键。
    ///
    /// ⚠️ **密码只留指纹不留明文**：指纹用来区分「换了密码」与「没换」
    ///   （换密码后老连接不再复用），而标签会出现在诊断输出里 ⇒ 不能带明文。
    pub fn tag(&self) -> String {
        if self.is_none() {
            return String::new();
        }
        format!(
            "{}://{}@{}:{}#{}",
            self.kind.as_str(),
            self.user,
            self.host.trim(),
            self.port,
            self.pw_fingerprint()
        )
    }

    /// 代理密码的**短指纹**（FNV-1a ⇒ 32bit ⇒ 8 位十六进制）。
    fn pw_fingerprint(&self) -> String {
        let Some(p) = self.password.as_ref() else {
            return "-".to_string();
        };
        let mut h: u32 = 0x811c_9dc5;
        for b in p.as_bytes() {
            h ^= u32::from(*b);
            h = h.wrapping_mul(0x0100_0193);
        }
        format!("{h:08x}")
    }

    /// **界面上显示的一行**（状态栏/诊断用）。
    pub fn describe(&self) -> String {
        if self.is_none() {
            return tr("直连（不用代理）").to_string();
        }
        let mut s = format!("{} {}:{}", self.kind.label(), self.host.trim(), self.port);
        if !self.user.is_empty() {
            s.push_str(&format!("（用户 {}）", self.user));
        }
        s
    }

    /// **连上代理并完成握手**，返回一条可以直接当 SSH 传输用的字节流。
    ///
    /// ⚠️ **握手失败 ⇒ 这里报错**（不是连上就算数）：代理服务器说
    ///   「拒绝」「要认证」「不认识你」时必须让用户看见原因，
    ///   否则表现是「连不上服务器」，用户会以为是服务器的问题。
    pub async fn connect(
        &self,
        target_host: &str,
        target_port: u16,
    ) -> Result<ProxyTunnel, String> {
        if self.is_none() {
            return Err(tr("没有配置代理").to_string());
        }
        let host = self.host.trim().to_string();
        let stream = TcpStream::connect((host.as_str(), self.port)).await.map_err(|e| {
            trf!(
                "连代理 {host}:{port} 失败: {e}",
                host = host,
                port = self.port,
                e = e
            )
        })?;
        // ⚠️ **nodelay**：SSH 是「小包、大量往返」的协议 ⇒ Nagle 会把
        //    认证包攒起来等 40ms ⇒ 每次连接慢一截。
        let _ = stream.set_nodelay(true);
        let mut tunnel = ProxyTunnel { stream };
        let user = self.user.as_str();
        let pass = self.password.as_ref().map(|p| p.as_str()).unwrap_or("");
        match self.kind {
            ProxyKind::None => {}
            ProxyKind::Socks5 => tunnel.socks5(target_host, target_port, user, pass).await?,
            ProxyKind::Socks4 => tunnel.socks4(target_host, target_port, user).await?,
            ProxyKind::Http => tunnel.http(target_host, target_port, user, pass).await?,
        }
        Ok(tunnel)
    }
}

/// **穿过代理的字节流**：握手完成后，它就是一条普通的 TCP 流
///（对上层来说跟直连没有任何区别）。
pub struct ProxyTunnel {
    stream: TcpStream,
}

impl AsyncRead for ProxyTunnel {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.stream).poll_read(cx, buf)
    }
}

impl AsyncWrite for ProxyTunnel {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<Result<usize, std::io::Error>> {
        Pin::new(&mut self.stream).poll_write(cx, buf)
    }

    fn poll_flush(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Result<(), std::io::Error>> {
        Pin::new(&mut self.stream).poll_flush(cx)
    }

    fn poll_shutdown(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Result<(), std::io::Error>> {
        Pin::new(&mut self.stream).poll_shutdown(cx)
    }
}

impl ProxyTunnel {
    /// **SOCKS5 握手**（RFC 1928 + RFC 1929）。
    async fn socks5(
        &mut self,
        host: &str,
        port: u16,
        user: &str,
        pass: &str,
    ) -> Result<(), String> {
        // 1) 问候：宣告我们支持的认证方式
        self.write_all(&socks5_greeting()).await?;
        // 2) 读服务器选定的认证方式
        let mut m = [0u8; 2];
        self.read_exact(&mut m).await?;
        if m[0] != 0x05 {
            return Err(trf!(
                "代理返回的不是 SOCKS5 应答（版本号 {v}）",
                v = m[0]
            ));
        }
        match m[1] {
            0x00 => {}
            0x02 => {
                // 用户名/密码认证（RFC 1929）
                if user.is_empty() {
                    return Err(tr("代理要求用户名/密码认证，但没有填账号").to_string());
                }
                self.write_all(&socks5_userpass_request(user, pass)).await?;
                let mut r = [0u8; 2];
                self.read_exact(&mut r).await?;
                if r[1] != 0x00 {
                    return Err(tr("SOCKS5 代理认证失败（账号或密码不对）").to_string());
                }
            }
            0xff => return Err(tr("SOCKS5 代理不接受我们提供的认证方式").to_string()),
            other => {
                return Err(trf!(
                    "SOCKS5 代理选了不支持的认证方式（{v}）",
                    v = other
                ))
            }
        }
        // 3) CONNECT 请求
        self.write_all(&socks5_connect_request(host, port)).await?;
        // 4) 应答：版本 + 状态 + 保留 + 地址类型
        let mut h = [0u8; 4];
        self.read_exact(&mut h).await?;
        if h[0] != 0x05 {
            return Err(tr("SOCKS5 应答格式不对").to_string());
        }
        if h[1] != 0x00 {
            return Err(trf!(
                "SOCKS5 代理拒绝连接：{reason}",
                reason = socks5_reply_text(h[1])
            ));
        }
        // ⚠️⚠️ **必须把 BND.ADDR 与 BND.PORT 全部读完**：
        //    少读 ⇒ 残留字节混进后面的 SSH 流 ⇒ 握手莫名其妙失败；
        //    多读 ⇒ 把服务器的第一包 SSH 数据吃掉 ⇒ 连接卡死不动。
        //    ⇒ 这几行是整个握手里最容易写错的地方，务必按类型读满。
        match h[3] {
            0x01 => {
                let mut a = [0u8; 4];
                self.read_exact(&mut a).await?;
            }
            0x03 => {
                let mut l = [0u8; 1];
                self.read_exact(&mut l).await?;
                let mut a = vec![0u8; l[0] as usize];
                self.read_exact(&mut a).await?;
            }
            0x04 => {
                let mut a = [0u8; 16];
                self.read_exact(&mut a).await?;
            }
            other => {
                return Err(trf!(
                    "SOCKS5 应答里的地址类型不认识（{v}）",
                    v = other
                ))
            }
        }
        let mut p = [0u8; 2];
        self.read_exact(&mut p).await?;
        Ok(())
    }

    /// **SOCKS4 握手**（RFC 1928 的 SOCKS4a 变体）。
    ///
    /// ⚠️ **SOCKS4 只能 IPv4** ⇒ 域名目标要先解析成 IP
    ///    （⇒ DNS 在本地做，不是代理那边）。
    async fn socks4(
        &mut self,
        host: &str,
        port: u16,
        user: &str,
    ) -> Result<(), String> {
        let ip = resolve_ipv4(host).await.ok_or_else(|| {
            trf!(
                "SOCKS4 代理只能用 IPv4 目标，解析不了 {host}",
                host = host
            )
        })?;
        self.write_all(&socks4_request(ip.octets(), port, user)).await?;
        // 应答固定 8 字节：版本(0) + 状态(0x5a = granted) + 端口 + IP
        let mut r = [0u8; 8];
        self.read_exact(&mut r).await?;
        if r[1] != 0x5a {
            return Err(trf!(
                "SOCKS4 代理拒绝连接（状态 {code}）",
                code = r[1]
            ));
        }
        Ok(())
    }

    /// **HTTP CONNECT 握手**（HTTP 代理的隧道模式）。
    async fn http(
        &mut self,
        host: &str,
        port: u16,
        user: &str,
        pass: &str,
    ) -> Result<(), String> {
        if !valid_host(host) {
            return Err(tr("代理目标主机名不合法").to_string());
        }
        self.write_all(&http_connect_request(host, port, user, pass)).await?;
        // ⚠️⚠️ **必须逐字节读**（不能用 BufReader）：
        //    BufReader 会**预读** ⇒ 把隧道里第一批数据吞进自己的缓冲区
        //    ⇒ SSH 的第一包就没了 ⇒ 连接永远卡在「正在连接」。
        //    ⇒ 逐字节读到 CRLFCRLF 为止，一个字节都不多读。
        let mut buf: Vec<u8> = Vec::new();
        loop {
            let mut b = [0u8; 1];
            let n = self.read(&mut b).await?;
            if n == 0 {
                return Err(tr("HTTP 代理在应答完成前就断了连接").to_string());
            }
            buf.push(b[0]);
            if buf.len() > 8192 {
                return Err(tr("HTTP 代理应答头过长").to_string());
            }
            if buf.ends_with(b"\r\n\r\n") {
                break;
            }
        }
        let text = String::from_utf8_lossy(&buf);
        let first = text.lines().next().unwrap_or("").trim().to_string();
        if !http_status_ok(&first) {
            return Err(trf!(
                "HTTP 代理拒绝连接：{line}",
                line = first
            ));
        }
        Ok(())
    }

    /// 写一段并冲掉（握手报文都是「发一包、等一包」⇒ 每次都要 flush）。
    async fn write_all(&mut self, buf: &[u8]) -> Result<(), String> {
        self.stream
            .write_all(buf)
            .await
            .map_err(|e| trf!("写代理失败: {e}", e = e))?;
        self.stream
            .flush()
            .await
            .map_err(|e| trf!("写代理失败: {e}", e = e))
    }

    /// 读满一个缓冲（**不多读** ⇒ 不多消费隧道里的数据）。
    async fn read_exact(&mut self, buf: &mut [u8]) -> Result<(), String> {
        self.stream
            .read_exact(buf)
            .await
            .map(|_| ())
            .map_err(|e| trf!("读代理失败: {e}", e = e))
    }

    /// 读一个字节（HTTP 应答头用）。
    async fn read(&mut self, buf: &mut [u8]) -> Result<usize, String> {
        self.stream
            .read(buf)
            .await
            .map_err(|e| trf!("读代理失败: {e}", e = e))
    }
}

/* ---------------- 握手报文的纯函数（可单测） ---------------- */

/// **SOCKS5 客户端问候**：版本 5 + 我们支持的认证方式（无认证、用户名/密码）。
pub fn socks5_greeting() -> Vec<u8> {
    vec![0x05, 0x02, 0x00, 0x02]
}

/// **SOCKS5 CONNECT 请求**（目标是域名还是 IP 由代理那边决定）。
pub fn socks5_connect_request(host: &str, port: u16) -> Vec<u8> {
    let mut v = vec![0x05, 0x01, 0x00];
    let h = host.trim();
    if let Ok(ip) = h.parse::<std::net::Ipv4Addr>() {
        v.push(0x01);
        v.extend_from_slice(&ip.octets());
    } else if let Ok(ip) = h.parse::<std::net::Ipv6Addr>() {
        v.push(0x04);
        v.extend_from_slice(&ip.octets());
    } else {
        // 域名（长度最多 255 ⇒ 超长就截断，代理那边会拒绝，总比
        // 自己写出越界的包要好）
        let b = h.as_bytes();
        let n = b.len().min(255);
        v.push(0x03);
        v.push(n as u8);
        v.extend_from_slice(&b[..n]);
    }
    v.extend_from_slice(&port.to_be_bytes());
    v
}

/// **SOCKS5 用户名/密码认证请求**（RFC 1929）。
pub fn socks5_userpass_request(user: &str, pass: &str) -> Vec<u8> {
    let u = user.as_bytes();
    let p = pass.as_bytes();
    let un = u.len().min(255);
    let pn = p.len().min(255);
    let mut v = vec![0x01, un as u8];
    v.extend_from_slice(&u[..un]);
    v.push(pn as u8);
    v.extend_from_slice(&p[..pn]);
    v
}

/// **SOCKS4 CONNECT 请求**（目标只能是 IPv4 ⇒ 调用方要先解析）。
pub fn socks4_request(ip: [u8; 4], port: u16, user: &str) -> Vec<u8> {
    let mut v = vec![0x04, 0x01];
    v.extend_from_slice(&port.to_be_bytes());
    v.extend_from_slice(&ip);
    v.extend_from_slice(user.as_bytes());
    v.push(0x00);
    v
}

/// **HTTP CONNECT 请求**（带可选的 Basic 认证头）。
pub fn http_connect_request(host: &str, port: u16, user: &str, pass: &str) -> Vec<u8> {
    let mut s = String::new();
    s.push_str(&format!("CONNECT {host}:{port} HTTP/1.1\r\n"));
    s.push_str(&format!("Host: {host}:{port}\r\n"));
    if !user.is_empty() {
        let raw = format!("{user}:{pass}");
        s.push_str(&format!(
            "Proxy-Authorization: Basic {}\r\n",
            base64_encode(raw.as_bytes())
        ));
    }
    s.push_str("Proxy-Connection: keep-alive\r\n");
    s.push_str("\r\n");
    s.into_bytes()
}

/// **HTTP 状态行是不是「隧道已建立」**（2xx 都算）。
pub fn http_status_ok(status_line: &str) -> bool {
    let mut it = status_line.split_whitespace();
    let ver = it.next().unwrap_or("");
    if !ver.starts_with("HTTP/") {
        return false;
    }
    match it.next().and_then(|c| c.parse::<u16>().ok()) {
        Some(code) => (200..300).contains(&code),
        None => false,
    }
}

/// **标准 base64**（HTTP Basic 认证用）。
pub fn base64_encode(data: &[u8]) -> String {
    const T: &[u8; 64] =
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((data.len() + 2) / 3 * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(T[((n >> 18) & 63) as usize] as char);
        out.push(T[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            T[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            T[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

/// **SOCKS5 应答状态码的人话**（给用户看的）。
pub fn socks5_reply_text(code: u8) -> &'static str {
    match code {
        0x00 => "成功",
        0x01 => "一般性失败",
        0x02 => "不允许的连接（规则不允许）",
        0x03 => "网络不可达",
        0x04 => "主机不可达",
        0x05 => "连接被拒绝",
        0x06 => "TTL 过期",
        0x07 => "命令不支持",
        0x08 => "地址类型不支持",
        _ => "未知错误",
    }
}

/// **主机名是否只含合法字符**（防止把 CRLF 之类塞进 HTTP 请求行）。
pub fn valid_host(host: &str) -> bool {
    !host.is_empty()
        && host.chars().all(|c| {
            c.is_ascii_alphanumeric()
                || c == '.'
                || c == '-'
                || c == '_'
                || c == ':'
                || c == '['
                || c == ']'
        })
}

/// **把主机名解析成 IPv4**（SOCKS4 只能用 IPv4 目标）。
pub async fn resolve_ipv4(host: &str) -> Option<std::net::Ipv4Addr> {
    if let Ok(ip) = host.trim().parse::<std::net::Ipv4Addr>() {
        return Some(ip);
    }
    let addrs = tokio::net::lookup_host((host.trim(), 0u16)).await.ok()?;
    for a in addrs {
        if let std::net::IpAddr::V4(v4) = a.ip() {
            return Some(v4);
        }
    }
    None
}

/* ---------------- --proxy-connect 助手模式 ---------------- */

/// **代理密码的环境变量名**。
///
/// ⚠️ **为什么走环境变量而不是命令行**：`-o ProxyCommand=...` 的内容
///   会出现在**进程列表**里（`ps` 任何人可见）⇒ 密码不能写进去。
///   ⇒ 密码放环境变量（同用户可读），命令行里只放不敏感的参数。
pub const PROXY_PASS_ENV: &str = "PUTTYPLUS_PROXY_PASS";

/// **本程序自己的可执行文件路径**（拼 ProxyCommand 用）。
pub fn self_exe() -> Option<String> {
    std::env::current_exe()
        .ok()
        .map(|p| p.to_string_lossy().into_owned())
}

/// **POSIX shell 引号**（ProxyCommand 是被 `sh -c` 执行的 ⇒ 得自己加引号）。
pub fn shell_quote(s: &str) -> String {
    let q = char::from(39u8);
    let mut out = String::new();
    out.push(q);
    for c in s.chars() {
        if c == q {
            // 单引号里的单引号：闭合 → 转义 → 重新打开
            out.push('\\');
            out.push(q);
            out.push(q);
        } else {
            out.push(c);
        }
    }
    out.push(q);
    out
}

/// **--proxy-connect 助手模式**：连上代理、做完握手，然后把 stdin/stdout
/// 当成隧道用。
///
/// 干什么用：终端走**外部 ssh** 那条路时，ssh 只认 `-o ProxyCommand=...`
/// ⇒ 得有个程序替我们「先连代理、再把字节原样倒来倒去」⇒ 就是本模式。
///
/// 用法：`puttyplus --proxy-connect <类型> <代理主机> <代理端口> <目标主机> <目标端口> [账号]`
/// （密码从环境变量 `PROXY_PASS_ENV` 读）。
pub fn run_connect_helper(args: &[String]) -> Result<bool, String> {
    if args.first().map(String::as_str) != Some("--proxy-connect") {
        return Ok(false);
    }
    let usage =
        tr("用法: --proxy-connect <类型> <代理主机> <代理端口> <目标主机> <目标端口> [账号]");
    if args.len() < 6 {
        return Err(usage.to_string());
    }
    let kind = ProxyKind::parse(&args[1]).ok_or_else(|| tr("代理类型不认识").to_string())?;
    let proxy_host = args[2].clone();
    let proxy_port: u16 = args[3]
        .parse()
        .map_err(|_| tr("代理端口不是数字").to_string())?;
    let target_host = args[4].clone();
    let target_port: u16 = args[5]
        .parse()
        .map_err(|_| tr("目标端口不是数字").to_string())?;
    let user = args.get(6).cloned().unwrap_or_default();
    let pass = std::env::var(PROXY_PASS_ENV).unwrap_or_default();

    let spec = ProxySpec {
        kind,
        host: proxy_host,
        port: proxy_port,
        user,
        password: if pass.is_empty() {
            None
        } else {
            Some(Zeroizing::new(pass))
        },
    };
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| trf!("建运行时失败: {e}", e = e))?;
    let res: Result<(), String> = rt.block_on(async move {
        let tunnel = spec.connect(&target_host, target_port).await?;
        let (mut r, mut w) = tokio::io::split(tunnel);
        let mut stdin = tokio::io::stdin();
        let mut stdout = tokio::io::stdout();
        // ⚠️ **两个方向各跑一个复制循环**：stdin → 隧道（上行）、
        //    隧道 → stdout（下行）。任一方向结束（EOF）就收工：
        //    上行 EOF ⇒ 半关闭写端 ⇒ 服务器那边能收到「输入结束」。
        let up = async {
            let r = tokio::io::copy(&mut stdin, &mut w).await;
            let _ = w.shutdown().await;
            r
        };
        let down = tokio::io::copy(&mut r, &mut stdout);
        tokio::select! {
            res = up => res.map(|_| ()).map_err(|e| trf!("上行中断: {e}", e = e)),
            res = down => res.map(|_| ()).map_err(|e| trf!("下行中断: {e}", e = e)),
        }
    });
    // ⚠️ **握手失败 ⇒ 返回 Err** ⇒ 调用方（main）打印原因并以非零码退出
    //    ⇒ ssh 那边能看出 ProxyCommand 失败，而不是"连上了但没数据"。
    match res {
        Ok(()) => Ok(true),
        Err(e) => Err(e),
    }
}


#[cfg(test)]
mod proxy_tests {
    use super::*;

    /* ---------------- 握手报文的字节（纯函数） ---------------- */

    /// SOCKS5 问候：版本 5 + 我们宣告的两种认证方式。
    #[test]
    fn socks5_greeting_bytes() {
        assert_eq!(socks5_greeting(), vec![0x05, 0x02, 0x00, 0x02]);
    }

    /// SOCKS5 CONNECT：域名走 0x03 + 长度 + 名字；IPv4 走 0x01 + 4 字节。
    #[test]
    fn socks5_connect_request_bytes() {
        let dom = socks5_connect_request("example.com", 22);
        assert_eq!(&dom[..4], &[0x05, 0x01, 0x00, 0x03]);
        assert_eq!(dom[4], 11);
        assert_eq!(&dom[5..16], b"example.com");
        assert_eq!(&dom[16..], &[0x00, 0x16]);

        let v4 = socks5_connect_request("10.1.2.3", 2222);
        assert_eq!(&v4[..4], &[0x05, 0x01, 0x00, 0x01]);
        assert_eq!(&v4[4..8], &[10, 1, 2, 3]);
        assert_eq!(&v4[8..], &[0x08, 0xae]);
    }

    /// SOCKS5 用户名/密码认证请求（RFC 1929）。
    #[test]
    fn socks5_userpass_request_bytes() {
        assert_eq!(
            socks5_userpass_request("ops", "pw"),
            vec![0x01, 3, b'o', b'p', b's', 2, b'p', b'w']
        );
    }

    /// SOCKS4 请求：版本/命令/端口/IP/用户名/结尾 0。
    #[test]
    fn socks4_request_bytes() {
        let v = socks4_request([10, 1, 2, 3], 22, "ops");
        assert_eq!(&v[..2], &[0x04, 0x01]);
        assert_eq!(&v[2..4], &[0x00, 0x16]);
        assert_eq!(&v[4..8], &[10, 1, 2, 3]);
        assert_eq!(&v[8..], b"ops\0");
    }

    /// HTTP CONNECT 请求 + 状态行判定。
    #[test]
    fn http_connect_request_bytes() {
        let s = String::from_utf8(http_connect_request("example.com", 22, "ops", "pw")).unwrap();
        assert!(s.starts_with("CONNECT example.com:22 HTTP/1.1\r\n"), "{s}");
        assert!(s.contains("Host: example.com:22\r\n"), "{s}");
        assert!(s.contains("Proxy-Authorization: Basic b3BzOnB3\r\n"), "{s}");
        assert!(s.ends_with("\r\n\r\n"), "{s}");

        assert!(http_status_ok("HTTP/1.1 200 Connection established"));
        assert!(http_status_ok("HTTP/1.0 200 OK"));
        assert!(!http_status_ok("HTTP/1.1 407 Proxy Authentication Required"));
        assert!(!http_status_ok("garbage"));
    }

    /// base64：RFC 4648 的标准向量（HTTP Basic 认证靠它对不对）。
    #[test]
    fn base64_标准向量() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(base64_encode(b"foob"), "Zm9vYg==");
        assert_eq!(base64_encode(b"fooba"), "Zm9vYmE=");
        assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");
        assert_eq!(base64_encode(b"ops:pw"), "b3BzOnB3");
    }

    /// shell 引号：可执行文件路径里有空格也得安全。
    #[test]
    fn shell_quote_bytes() {
        assert_eq!(shell_quote("/usr/bin/puttyplus"), "'/usr/bin/puttyplus'");
        assert_eq!(shell_quote("a b"), "'a b'");
        // 单引号要被转义（POSIX：闭合 → 反斜杠 + 引号 + 引号）
        let sq = char::from(39u8);
        let bs = char::from(92u8);
        let expect: String = [sq, 'i', 't', bs, sq, sq, 's', sq].iter().collect();
        assert_eq!(shell_quote("it's"), expect);
    }

    /// 主机名合法性：防止把 CRLF 塞进 HTTP 请求行。
    #[test]
    fn valid_host_挡住注入() {
        assert!(valid_host("example.com"));
        assert!(valid_host("127.0.0.1"));
        assert!(!valid_host(""));
        assert!(!valid_host("a\r\nX-Evil: 1"));
        assert!(!valid_host("a b"));
    }

    /// 代理的标签要能区分「不同代理」与「换了密码」，且**不带明文密码**。
    #[test]
    fn proxy_tag_区分代理与密码() {
        let mk = |kind: ProxyKind, host: &str, port: u16, user: &str, pw: Option<&str>| ProxySpec {
            kind,
            host: host.into(),
            port,
            user: user.into(),
            password: pw.map(|p| Zeroizing::new(p.to_string())),
        };
        let a = mk(ProxyKind::Socks5, "1.1.1.1", 1080, "u", Some("s3cret"));
        let b = mk(ProxyKind::Socks5, "1.1.1.1", 1080, "u", Some("s3cret"));
        let c = mk(ProxyKind::Socks5, "2.2.2.2", 1080, "u", Some("s3cret"));
        let d = mk(ProxyKind::Socks5, "1.1.1.1", 1080, "u", Some("s3cret2"));
        let e = mk(ProxyKind::Socks5, "1.1.1.1", 1080, "u", None);
        assert_eq!(a.tag(), b.tag(), "同样的设置 ⇒ 同样的标签");
        assert_ne!(a.tag(), c.tag(), "代理不同 ⇒ 标签不同");
        assert_ne!(a.tag(), d.tag(), "密码不同 ⇒ 标签不同");
        assert_ne!(a.tag(), e.tag(), "有密码 / 没密码 ⇒ 标签不同");
        // 没有代理 ⇒ 空标签（不拖长复用键）
        assert_eq!(mk(ProxyKind::None, "", 0, "", None).tag(), "");
        // ⚠️ 标签会出现在诊断输出里 ⇒ 不能带明文密码
        assert!(!a.tag().contains("s3cret"), "{}", a.tag());
        // 主机为空 ⇒ 当没配代理
        assert!(mk(ProxyKind::Socks5, "  ", 1080, "", None).is_none());
        assert!(!a.is_none());
    }

    /* ---------------- 端到端：对着真的代理服务器握手 ---------------- */

    /// **最小 SOCKS5 服务器**（测试用）：只支持「无认证 + CONNECT」，
    /// 握手成功后原样回声。
    async fn socks5_server() -> (u16, tokio::task::JoinHandle<()>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let h = tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            // 1) 客户端问候
            let mut g = [0u8; 4];
            sock.read_exact(&mut g).await.unwrap();
            assert_eq!(g, [0x05, 0x02, 0x00, 0x02], "问候要对得上");
            // 2) 选「无认证」
            sock.write_all(&[0x05, 0x00]).await.unwrap();
            // 3) CONNECT 请求
            let mut h2 = [0u8; 4];
            sock.read_exact(&mut h2).await.unwrap();
            assert_eq!(h2, [0x05, 0x01, 0x00, 0x03], "CONNECT 请求要对得上");
            let mut l = [0u8; 1];
            sock.read_exact(&mut l).await.unwrap();
            let mut name = vec![0u8; l[0] as usize];
            sock.read_exact(&mut name).await.unwrap();
            assert_eq!(&name, b"example.com");
            let mut p = [0u8; 2];
            sock.read_exact(&mut p).await.unwrap();
            assert_eq!(p, [0x00, 0x16], "端口 22");
            // 4) 应答（绑定地址用 IPv4）
            sock.write_all(&[0x05, 0x00, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
                .await
                .unwrap();
            // 5) 回声
            let mut buf = [0u8; 1024];
            loop {
                let n = sock.read(&mut buf).await.unwrap();
                if n == 0 {
                    break;
                }
                sock.write_all(&buf[..n]).await.unwrap();
            }
        });
        (port, h)
    }

    /// **最小 SOCKS4 服务器**（测试用）。
    async fn socks4_server() -> (u16, tokio::task::JoinHandle<()>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let h = tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut head = [0u8; 8];
            sock.read_exact(&mut head).await.unwrap();
            assert_eq!(head[0], 0x04, "SOCKS4 版本号");
            assert_eq!(head[1], 0x01, "SOCKS4 CONNECT");
            assert_eq!(&head[2..4], &[0x00, 0x16], "端口 22");
            assert_eq!(&head[4..8], &[127, 0, 0, 1], "目标是 IPv4");
            // 用户名（到 0 结束）
            let mut user = Vec::new();
            let mut b = [0u8; 1];
            loop {
                sock.read_exact(&mut b).await.unwrap();
                if b[0] == 0 {
                    break;
                }
                user.push(b[0]);
            }
            assert_eq!(&user, b"ops");
            // 应答：0x00 0x5a（granted）+ 端口 + IP
            sock.write_all(&[0x00, 0x5a, 0x00, 0x16, 127, 0, 0, 1])
                .await
                .unwrap();
            let mut buf = [0u8; 1024];
            loop {
                let n = sock.read(&mut buf).await.unwrap();
                if n == 0 {
                    break;
                }
                sock.write_all(&buf[..n]).await.unwrap();
            }
        });
        (port, h)
    }

    /// **最小 HTTP CONNECT 代理**（测试用）。
    async fn http_server() -> (u16, tokio::task::JoinHandle<()>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let h = tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            // 读到 CRLFCRLF 为止
            let mut head = Vec::new();
            let mut b = [0u8; 1];
            while !head.ends_with(b"\r\n\r\n") {
                sock.read_exact(&mut b).await.unwrap();
                head.push(b[0]);
            }
            let text = String::from_utf8_lossy(&head).to_string();
            assert!(text.starts_with("CONNECT example.com:22 HTTP/1.1"), "{text}");
            sock.write_all(b"HTTP/1.1 200 Connection established\r\n\r\n")
                .await
                .unwrap();
            let mut buf = [0u8; 1024];
            loop {
                let n = sock.read(&mut buf).await.unwrap();
                if n == 0 {
                    break;
                }
                sock.write_all(&buf[..n]).await.unwrap();
            }
        });
        (port, h)
    }

    /// **SOCKS5 端到端**：握手成功 + 数据原样往返。
    #[tokio::test]
    async fn socks5_端到端握手与数据往返() {
        let (port, h) = socks5_server().await;
        let spec = ProxySpec {
            kind: ProxyKind::Socks5,
            host: "127.0.0.1".into(),
            port,
            user: String::new(),
            password: None,
        };
        let mut tunnel = spec.connect("example.com", 22).await.expect("握手应当成功");
        tunnel.write_all(b"hello proxy").await.unwrap();
        let mut buf = [0u8; 11];
        tunnel.read_exact(&mut buf).await.unwrap();
        assert_eq!(&buf, b"hello proxy");
        drop(tunnel);
        let _ = h.await;
    }

    /// **SOCKS4 端到端**。
    #[tokio::test]
    async fn socks4_端到端握手与数据往返() {
        let (port, h) = socks4_server().await;
        let spec = ProxySpec {
            kind: ProxyKind::Socks4,
            host: "127.0.0.1".into(),
            port,
            user: "ops".into(),
            password: None,
        };
        let mut tunnel = spec.connect("127.0.0.1", 22).await.expect("握手应当成功");
        tunnel.write_all(b"ping").await.unwrap();
        let mut buf = [0u8; 4];
        tunnel.read_exact(&mut buf).await.unwrap();
        assert_eq!(&buf, b"ping");
        drop(tunnel);
        let _ = h.await;
    }

    /// **HTTP CONNECT 端到端**。
    #[tokio::test]
    async fn http_端到端握手与数据往返() {
        let (port, h) = http_server().await;
        let spec = ProxySpec {
            kind: ProxyKind::Http,
            host: "127.0.0.1".into(),
            port,
            user: String::new(),
            password: None,
        };
        let mut tunnel = spec.connect("example.com", 22).await.expect("握手应当成功");
        tunnel.write_all(b"GET / HTTP/1.1").await.unwrap();
        let mut buf = [0u8; 14];
        tunnel.read_exact(&mut buf).await.unwrap();
        assert_eq!(&buf, b"GET / HTTP/1.1");
        drop(tunnel);
        let _ = h.await;
    }

    /// **代理说「拒绝」⇒ 要报错**（不能连上了却什么都不说）。
    #[tokio::test]
    async fn 代理拒绝时要有原因() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let h = tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut g = [0u8; 4];
            sock.read_exact(&mut g).await.unwrap();
            sock.write_all(&[0x05, 0x00]).await.unwrap();
            let mut h2 = [0u8; 4];
            sock.read_exact(&mut h2).await.unwrap();
            let mut l = [0u8; 1];
            sock.read_exact(&mut l).await.unwrap();
            let mut name = vec![0u8; l[0] as usize];
            sock.read_exact(&mut name).await.unwrap();
            let mut p = [0u8; 2];
            sock.read_exact(&mut p).await.unwrap();
            // 拒绝：0x05 0x05（连接被拒绝）
            sock.write_all(&[0x05, 0x05, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
                .await
                .unwrap();
        });
        let spec = ProxySpec {
            kind: ProxyKind::Socks5,
            host: "127.0.0.1".into(),
            port,
            user: String::new(),
            password: None,
        };
        let err = match spec.connect("example.com", 22).await {
            Ok(_) => panic!("代理拒绝了 ⇒ 不该握手成功"),
            Err(e) => e,
        };
        assert!(err.contains("拒绝"), "{err}");
        let _ = h.await;
    }

    /// **代理要认证但没填账号 ⇒ 要报错**（不能傻等）。
    #[tokio::test]
    async fn 代理要认证但没账号时报错() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let h = tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut g = [0u8; 4];
            sock.read_exact(&mut g).await.unwrap();
            // 选「用户名/密码」
            sock.write_all(&[0x05, 0x02]).await.unwrap();
        });
        let spec = ProxySpec {
            kind: ProxyKind::Socks5,
            host: "127.0.0.1".into(),
            port,
            user: String::new(),
            password: None,
        };
        let err = match spec.connect("example.com", 22).await {
            Ok(_) => panic!("代理要认证 ⇒ 不该握手成功"),
            Err(e) => e,
        };
        assert!(err.contains("账号"), "{err}");
        let _ = h.await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_expansion() {
        assert_eq!(
            expand("nc -X connect -x gw:8080 %h %p", "10.1.1.1", 2222, "ops"),
            "nc -X connect -x gw:8080 10.1.1.1 2222"
        );
        assert_eq!(
            expand("ssh -W %h:%p %r@jump", "h", 22, "u"),
            "ssh -W h:22 u@jump"
        );
        // 无令牌原样保留
        assert_eq!(expand("nc host 22", "h", 22, "u"), "nc host 22");
    }
}
