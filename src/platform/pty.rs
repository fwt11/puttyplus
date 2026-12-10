//! PTY（伪终端）会话（跨平台版 阶段 C0 起，Windows 分支见阶段 C4）。
//!
//! ## 为什么要有这一层
//!
//! 终端会话是「**跑一个 ssh 子进程，把它的输出接到终端上**」：
//! - Linux：**自己开 pty**（`posix_openpt` 那套）+ 自己起子进程；
//! - Windows：**ConPTY**（阶段 C4）——Windows 上**没有** forkpty，
//!   跑交互式子进程必须走 ConPTY。
//!
//! 这两者的 API 差得远 ⇒ 统一收口在这里，应用层（`term.rs`）只管
//! 「起会话、读输出、写输入、问它是不是 raw 了」。
//!
//! ## ⚠️ 阶段 221：Linux 的 PTY 层**不再依赖 libvte**
//!
//! 改造前 Linux 的 `PtySession` 是**建在 `vte4::Pty` 上的**（VTE 开 pty、
//! VTE 起子进程）⇒ 只要程序要用终端会话，就得硬链接 libvte ⇒ 没装
//! libvte 的机器上**程序根本起不来**。
//!
//! 现在：**pty 与子进程都由我们自己来**（POSIX 那套 + glib 的
//! `g_spawn_async_with_fds`）⇒ **libvte 变成纯粹的「终端控件」**，
//! 运行时可选（见 `termview::vteffi`）：
//!
//! - **VTE 后端**：我们 `dup` 一份 master fd 交给 VTE
//!   （`vte_pty_new_foreign_sync`），VTE 自己读它；
//! - **ghostty 后端**：我们自己起读线程（`spawn_reader`）喂给内核。
//!
//! ## Linux 上的两个坑（都保留原有行为）
//!
//! 1. **spawn 之前要把 pty 交给终端控件**（VTE 后端）——VTE 自己读 master。
//! 2. **pty 的 master 与 slave 共用同一份 termios**：ssh 认证通过后把
//!    slave 切到 raw，master 的 `c_lflag` 同步变了 ⇒ 拿 master fd 查就行。
//!
//! ## 「谁读 master」这件事，两个后端两种做法（阶段 C4）
//!
//! - **VTE 后端**：VTE 自己读 master（`set_pty` 之后）⇒ **不要**调
//!   [`PtySession::spawn_reader`]，否则两边抢着读，输出会被撕成两半。
//! - **ghostty 后端**：ghostty 只管解析字节，**不碰 PTY** ⇒ 得由我们
//!   [`PtySession::spawn_reader`] 起线程读，再喂给终端。

use std::io;

/// 子进程标识（**平台原生**）。
///
/// ⚠️ **为什么不能直接用 `glib::Pid`**：GLib 的 `GPid` 在 **Unix 上是
/// `c_int`**，在 **Windows 上是 `*mut c_void`**（GLib 在 Windows 上把 pid
/// 当指针存）⇒ 同一个 `glib::Pid` 在两个平台上**内部类型不一样**
/// ⇒ 任何 `glib::Pid(整数)` 的写法在 Windows 上都编不过（E0308）。
///
/// ⇒ Linux 上就是 `glib::Pid`（`child_watch_add` 要它）；
///    别的平台自己用 `u32` 表示（ghostty 后端不看它 ⇒ 值无所谓）。
#[cfg(target_os = "linux")]
pub type ChildPid = glib::Pid;

/// 子进程标识（**平台原生**）—— 非 Linux 平台见上面的说明。
#[cfg(not(target_os = "linux"))]
pub type ChildPid = u32;

/// 一个 PTY 会话（持有 master 端）。
#[cfg(target_os = "linux")]
#[derive(Clone)]
pub struct PtySession {
    inner: std::sync::Arc<PtyInner>,
}

/// Linux PTY 的**共享**内容（克隆出来的会话指着同一对 fd）。
#[cfg(target_os = "linux")]
struct PtyInner {
    /// master 端（我们一直拿着：读 / 写 / 查 termios / 设窗口大小）。
    master: std::os::fd::OwnedFd,
    /// slave 的路径（起子进程时现开，用完立刻关）。
    slave_path: std::ffi::CString,
}

/// 一个 PTY 会话。
#[cfg(windows)]
#[derive(Clone)]
pub struct PtySession {
    con: std::sync::Arc<crate::platform::conpty::ConPty>,
}

/// 一个 PTY 会话（其它平台：还没实现）。
#[cfg(not(any(target_os = "linux", windows)))]
#[derive(Clone)]
pub struct PtySession {
    _priv: (),
}

#[cfg(target_os = "linux")]
impl PtySession {
    /// 开一个新的 PTY。
    pub fn new() -> io::Result<Self> {
        // ⚠️ **程序名要在开 pty 之前设上**：VTE 0.80 的 `SpawnContext` 里
        // `m_systemd_scope` **默认 true** ⇒ 每 spawn 一个子进程都会走
        // 「挪进 systemd user scope」那条路 ⇒ 那儿要 `g_get_prgname()`
        // ⇒ 没设过就是 NULL ⇒ `g_utf8_make_valid(NULL)` ⇒
        // **每开一个终端都喷一条 GLib-CRITICAL**。
        //
        // ⚠️ 阶段 221：子进程**不再由 VTE 起**了，但程序名该设还得设
        // （别处也可能用到，且设了没坏处）。
        crate::util::init_prgname();
        let (master, slave_path) = open_pty_master()?;
        Ok(Self {
            inner: std::sync::Arc::new(PtyInner { master, slave_path }),
        })
    }

    /// master 端的 fd（**只读**用途：查 termios / 设窗口大小）。
    pub fn master_fd(&self) -> std::os::fd::RawFd {
        use std::os::fd::AsRawFd;
        self.inner.master.as_raw_fd()
    }

    /// **VTE 后端要用的那个 `VtePty`**（只有 VTE 后端能调）。
    ///
    /// ⚠️ 交给 VTE 的是一份 **`dup` 出来的** master：VTE 接管那个 fd
    /// （finalize 时关它），我们自己那份照旧留着（`is_raw` / `write` /
    /// `set_size` 都要用）。
    ///
    /// 返回 `None` = 本机没有可用的 libvte（见 `termview::vteffi`）。
    #[cfg(feature = "vte")]
    pub fn vte_pty(&self) -> Option<crate::termview::vteffi::VtePty> {
        // SAFETY：dup 出来的 fd 归我们，转手交给 VtePty（它接管所有权）。
        let fd = unsafe { libc::dup(self.master_fd()) };
        if fd < 0 {
            return None;
        }
        crate::termview::vteffi::VtePty::from_fd(fd)
    }

    /// 起子进程（异步）。回调拿到子进程 pid。
    ///
    /// ⚠️ 回调**不在调用栈上立刻跑**（推到主循环下一轮）——保持与改造前
    /// 「VTE 的 spawn 是 GTask 异步」一致的时序，别让上层依赖的顺序翻车。
    pub fn spawn_async(
        &self,
        cwd: &str,
        argv: &[&str],
        env: &[&str],
        cb: impl FnOnce(Result<ChildPid, String>) + 'static,
    ) {
        let res = self.spawn_now(cwd, argv, env);
        gtk::glib::idle_add_local_once(move || cb(res));
    }

    /// 真正起子进程（同步）。
    ///
    /// ## 为什么用 glib 的 `g_spawn_async_with_fds`
    ///
    /// 与改造前（VTE 内部也是走 glib 的 spawn）**同一套语义**：
    /// `G_SPAWN_SEARCH_PATH`（按 `PATH` 找程序）、环境变量整体替换、
    /// 工作目录、**子进程里把 >2 的 fd 全关掉**（别把我们的 socket / GTK
    /// 句柄漏给 ssh）。
    ///
    /// ## 控制终端怎么给
    ///
    /// `stdin/stdout/stderr` 都给**slave fd**（glib 负责 dup2 到 0/1/2），
    /// `child_setup` 里只做两件事：`setsid()` + `ioctl(0, TIOCSCTTY)`
    /// ⇒ 子进程成为**会话首进程**且**这个 pty 是它的控制终端**。
    ///
    /// ## ⚠️ `G_SPAWN_DO_NOT_REAP_CHILD`
    ///
    /// 不让 glib 自动收尸 ⇒ 由**看子进程的那一方**收：
    /// VTE 后端走 `vte_terminal_watch_child`（发 `child-exited`），
    /// ghostty 后端走 `glib::child_watch_add_local`（只收尸，
    /// 退出事件由读线程报）。
    fn spawn_now(&self, cwd: &str, argv: &[&str], env: &[&str]) -> Result<ChildPid, String> {
        use std::ffi::{c_char, c_void, CString};
        use std::os::fd::AsRawFd;

        if argv.is_empty() {
            return Err("argv 为空".into());
        }
        let cwd_c = CString::new(cwd).map_err(|e| format!("工作目录非法：{e}"))?;
        let argv_c: Vec<CString> = argv
            .iter()
            .map(|s| CString::new(*s).map_err(|e| format!("argv 含 NUL：{e}")))
            .collect::<Result<_, _>>()?;
        let env_c: Vec<CString> = env
            .iter()
            .map(|s| CString::new(*s).map_err(|e| format!("env 含 NUL：{e}")))
            .collect::<Result<_, _>>()?;

        let mut argv_ptrs: Vec<*mut c_char> =
            argv_c.iter().map(|s| s.as_ptr() as *mut c_char).collect();
        argv_ptrs.push(std::ptr::null_mut());
        let mut env_ptrs: Vec<*mut c_char> =
            env_c.iter().map(|s| s.as_ptr() as *mut c_char).collect();
        env_ptrs.push(std::ptr::null_mut());

        // slave：现开一个，用完**必须关掉**（否则子进程退出后 master 读
        // 不到 EOF/EIO ⇒ 「子进程没了」永远检测不出来）。
        // SAFETY：路径是我们自己 ptsname_r 拿到的。
        let slave = unsafe { libc::open(self.inner.slave_path.as_ptr(), libc::O_RDWR) };
        if slave < 0 {
            return Err(format!(
                "打开 pty slave 失败：{}",
                io::Error::last_os_error()
            ));
        }

        let mut pid: libc::c_int = 0;
        let mut err: *mut gtk::glib::ffi::GError = std::ptr::null_mut();
        let flags = gtk::glib::ffi::G_SPAWN_SEARCH_PATH
            | gtk::glib::ffi::G_SPAWN_DO_NOT_REAP_CHILD;
        // SAFETY：argv/envp 都是 NULL 结尾的 C 串数组；slave fd 有效；
        //         child_setup 只碰 fd 0（glib 已经把 slave dup2 到 0/1/2）。
        let ok = unsafe {
            gtk::glib::ffi::g_spawn_async_with_fds(
                cwd_c.as_ptr(),
                argv_ptrs.as_mut_ptr(),
                env_ptrs.as_mut_ptr(),
                flags,
                Some(child_setup_ctty),
                std::ptr::null_mut::<c_void>(),
                &mut pid,
                slave,
                slave,
                slave,
                &mut err,
            )
        };
        // ⚠️ 无论成败，父进程里的 slave fd 都要关（子进程已经有自己那份）。
        // SAFETY：slave 是上面打开的 fd，父进程不再需要它。
        unsafe { libc::close(slave) };

        if ok == 0 {
            let msg = if err.is_null() {
                "起子进程失败".to_string()
            } else {
                // SAFETY：err 是 glib 填的 GError*，读完必须 g_error_free。
                let m = unsafe {
                    let m = if (*err).message.is_null() {
                        String::new()
                    } else {
                        std::ffi::CStr::from_ptr((*err).message)
                            .to_string_lossy()
                            .into_owned()
                    };
                    gtk::glib::ffi::g_error_free(err);
                    m
                };
                format!("起子进程失败：{m}")
            };
            return Err(msg);
        }
        Ok(gtk::glib::Pid(pid))
    }

    /// 本地行规程是不是已经切到 **raw 模式**（ICANON / ECHO 关掉）。
    ///
    /// ssh **认证通过之后**才切；那之前往里写字节会被**本地回显**
    /// （屏幕上凭空多一行命令）并**缓冲**，等切了 raw 才转发给远端 ——
    /// 那会儿远端可能还停在登录流程里，命令就被吃掉了。
    pub fn is_raw(&self) -> bool {
        let mut tio: libc::termios = unsafe { std::mem::zeroed() };
        // SAFETY：`tio` 是本函数栈上的零初始化结构；fd 由 pty 持有且有效；
        // `tcgetattr` 只往里写，不读未初始化内存。
        let rc = unsafe { libc::tcgetattr(self.master_fd(), &mut tio) };
        if rc != 0 {
            // 取不到 ⇒ 当作还没切 raw（宁可多等，也别写出本地回显的噪声）
            return false;
        }
        tio.c_lflag & libc::ICANON == 0 && tio.c_lflag & libc::ECHO == 0
    }

    /// 写给子进程（用户敲的键）。
    pub fn write(&self, bytes: &[u8]) -> io::Result<()> {
        let fd = self.master_fd();
        let mut off = 0usize;
        while off < bytes.len() {
            // SAFETY：fd 由 pty 持有且有效；buf 是本函数的切片。
            let n = unsafe {
                libc::write(
                    fd,
                    bytes[off..].as_ptr() as *const libc::c_void,
                    bytes.len() - off,
                )
            };
            if n > 0 {
                off += n as usize;
                continue;
            }
            let err = io::Error::last_os_error();
            if err.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            if err.kind() == io::ErrorKind::WouldBlock {
                // ⚠️ VTE 接管过 master 之后会把**同一个 open file description**
                // 设成非阻塞（我们 dup 出去的那份共享标志位）⇒ 写满缓冲时
                // 会 EAGAIN ⇒ 等可写再写，别把用户的输入丢了。
                let mut pfd = libc::pollfd {
                    fd,
                    events: libc::POLLOUT,
                    revents: 0,
                };
                // SAFETY：pfd 是栈上的结构；poll 只往 revents 写。
                let rc = unsafe { libc::poll(&mut pfd, 1, 100) };
                if rc < 0 && io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
                    return Err(io::Error::last_os_error());
                }
                continue;
            }
            return Err(err);
        }
        Ok(())
    }

    /// 起一个线程读 master，把读到的字节交给回调。
    ///
    /// ⚠️ **只有 ghostty 后端才调**（VTE 自己读 master，两边抢着读
    /// 会把输出撕成两半）。
    pub fn spawn_reader(&self, on_data: Box<dyn Fn(&[u8]) + Send + 'static>) -> io::Result<()> {
        let fd = self.master_fd();
        std::thread::Builder::new()
            .name("pp-pty-reader".into())
            .spawn(move || {
                let mut buf = [0u8; 8192];
                loop {
                    // ⚠️⚠️ **master fd 可能是非阻塞的**（VTE 建 pty 时就那么设的，
                    // 因为它自己是用事件轮询读的）⇒ 直接 `read` 会立刻返回
                    // **EAGAIN**，一个字节都读不到。
                    // ⇒ 先 `poll` 等有数据（或挂断）再读。
                    let mut pfd = libc::pollfd {
                        fd,
                        events: libc::POLLIN,
                        revents: 0,
                    };
                    // SAFETY：pfd 是栈上的结构；poll 只往 revents 写。
                    let rc = unsafe { libc::poll(&mut pfd, 1, -1) };
                    if rc < 0 {
                        let err = io::Error::last_os_error();
                        if err.kind() == io::ErrorKind::Interrupted {
                            continue;
                        }
                        break;
                    }
                    if pfd.revents & (libc::POLLIN | libc::POLLHUP | libc::POLLERR) == 0 {
                        continue;
                    }
                    // SAFETY：fd 由 pty 持有（会话还活着），buf 是栈上数组。
                    let n =
                        unsafe { libc::read(fd, buf.as_mut_ptr() as *mut libc::c_void, buf.len()) };
                    if n > 0 {
                        on_data(&buf[..n as usize]);
                        continue;
                    }
                    if n == 0 {
                        // 对端关了 ⇒ 结束
                        break;
                    }
                    let err = io::Error::last_os_error();
                    if err.kind() == io::ErrorKind::Interrupted
                        || err.kind() == io::ErrorKind::WouldBlock
                    {
                        continue;
                    }
                    // ⚠️ Linux 上**子进程退出后读 master 得到 EIO**（不是 EOF）
                    // —— 这是正常现象，当作结束即可。
                    break;
                }
            })
            .map(|_| ())
    }

    /// 设置 pty 的窗口大小（列 × 行）。
    ///
    /// ⚠️ **远端 ssh 靠它知道屏幕多大**（不发窗口大小的 ssh 会一直按
    /// 80×24 排版）。VTE 后端不用管（VTE 自己设），ghostty 后端必须
    /// 自己在尺寸变化时调。
    pub fn set_size(&self, cols: u16, rows: u16) -> io::Result<()> {
        let ws = libc::winsize {
            ws_row: rows,
            ws_col: cols,
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        // SAFETY：`ws` 是栈上的零初始化结构；fd 有效。
        let rc = unsafe { libc::ioctl(self.master_fd(), libc::TIOCSWINSZ, &ws) };
        if rc != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

/// `child_setup`：**在子进程里**跑（glib 已经把 slave dup2 到 0/1/2）。
///
/// ⚠️ 这里只能调**异步信号安全**的函数（`setsid` / `ioctl` 都是）。
#[cfg(target_os = "linux")]
unsafe extern "C" fn child_setup_ctty(_data: *mut std::ffi::c_void) {
    // SAFETY：子进程里，fd 0 是 pty 的 slave。
    unsafe {
        libc::setsid();
        libc::ioctl(0, libc::TIOCSCTTY, 0);
    }
}

/* ---------------- 假 pty（阶段 B2） ---------------- */

/// **假 pty**（阶段 B2）：VTE 后端接**进程内 SSH**（russh）用。
///
/// ## 为什么需要它
///
/// VTE 的键盘输入**必须**经由一个 pty（`vte_terminal_feed_child` 把字节
/// 写进 pty 的 **master**）⇒ 进程内 SSH 那条路**没有子进程**、也就没有
/// pty ⇒ 键盘字节无处可去。
///
/// ⚠️ 这就是「**VTE 用不了进程内 SSH**」的根本原因（阶段 C7 留下的坑）：
///    ghostty 后端不需要 pty（它自己管字节），VTE 需要。
///
/// ⇒ 自己开**一对** fd（`posix_openpt` + `grantpt` + `unlockpt` +
/// `ptsname_r` + `open`）：
///
/// - **master 交给 VTE**（`vte_pty_new_foreign_sync`）⇒ 它往里写键盘
///   字节、从里面读显示内容；
/// - **slave 留给我们** ⇒ 从里面读出来的就是「用户敲的键」⇒ 转给 SSH。
///
/// ## 方向（别搞反）
///
/// - **键盘**：VTE 写 **master** ⇒ 行规程的**输入**处理 ⇒ 我们从
///   **slave** 读出来；
/// - **显示**：远程来的字节**直接**喂给 VTE（`vte_terminal_feed`），
///   **不**走 slave ⇒ 也就不会有「OPOST 把 `\n` 变成 `\r\n`」的二次
///   转换（真 ssh 也是这么干的：它把本地 tty 切成 raw）。
///
/// ## 行规程
///
/// slave 侧必须切成 **raw**（`cfmakeraw`），否则三个坑：
///
/// - `ICANON` 不关 ⇒ 敲一个键要等回车才送到远程；
/// - `ECHO` 不关 ⇒ 本地回显一遍、远程再回显一遍 = **双回显**；
/// - `ISIG` 不关 ⇒ Ctrl-C 变成本地信号（本地没有前台进程组，信号
///   没人收 ⇒ 远程根本收不到中断）。
///
/// ⚠️ **只能建在 GTK 主线程**（VTE 的 `foreign_sync` 内部有
///    `assert_initialized_main_thread!`）⇒ 别在单测里建（单测跑在
///    工作线程上 ⇒ 会 panic）⇒ 用 `examples/vte_inproc_smoke.rs` 验。
#[cfg(all(target_os = "linux", feature = "vte"))]
pub struct FakePty {
    /// VTE 接管的那一半（master）。
    vte: crate::termview::vteffi::VtePty,
    /// 我们这一半（slave）+ 停止标志（读线程用）。
    inner: std::sync::Arc<FakeInner>,
}

/// 假 pty 的**可共享部分**（读线程拿一份 `Arc` ⇒ 主体被丢了也不影响它）。
#[cfg(all(target_os = "linux", feature = "vte"))]
struct FakeInner {
    /// slave 端（读键盘字节）。
    slave: std::os::fd::OwnedFd,
    /// 让读线程收工（单独套一层 `Arc` ⇒ 别的线程也能拿一份）。
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

#[cfg(all(target_os = "linux", feature = "vte"))]
impl FakePty {
    /// 开一对 pty，把 **master 交给 VTE**。
    pub fn new() -> io::Result<Self> {
        use std::os::fd::{AsRawFd, IntoRawFd};
        let (master, slave) = open_pty_pair()?;
        set_raw_termios(slave.as_raw_fd())?;
        // ⚠️ **master 交给 VTE 之后就不能再自己关它**（VTE finalize 时关）
        //    ⇒ `into_raw_fd` 把所有权转出去。
        let vte = crate::termview::vteffi::VtePty::from_fd(master.into_raw_fd())
            .ok_or_else(|| io::Error::other("本机没有可用的 libvte（假 pty 交不出 master）"))?;
        Ok(Self {
            vte,
            inner: std::sync::Arc::new(FakeInner {
                slave,
                stop: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            }),
        })
    }

    /// VTE 那边要用的那个 `VtePty`（**master**）。
    pub fn vte_pty(&self) -> &crate::termview::vteffi::VtePty {
        &self.vte
    }

    /// 起一个线程读 **slave**（= VTE 写进来的键盘字节）⇒ 回调。
    ///
    /// ⚠️ 回调在**后台线程**里跑 ⇒ 别碰 GTK 的东西（要动就发事件回
    ///    主线程）。
    pub fn spawn_input_reader(
        &self,
        on_data: Box<dyn Fn(&[u8]) + Send + 'static>,
    ) -> io::Result<()> {
        let inner = std::sync::Arc::clone(&self.inner);
        std::thread::Builder::new()
            .name("pp-fake-pty-in".into())
            .spawn(move || {
                use std::os::fd::AsRawFd;
                let fd = inner.slave.as_raw_fd();
                let mut buf = [0u8; 4096];
                loop {
                    if inner.stop.load(std::sync::atomic::Ordering::Relaxed) {
                        break;
                    }
                    let mut pfd = libc::pollfd {
                        fd,
                        events: libc::POLLIN,
                        revents: 0,
                    };
                    // SAFETY：pfd 是栈上的结构；poll 只往 revents 写。
                    let rc = unsafe { libc::poll(&mut pfd, 1, 200) };
                    if rc < 0 {
                        let err = io::Error::last_os_error();
                        if err.kind() == io::ErrorKind::Interrupted {
                            continue;
                        }
                        break;
                    }
                    if rc == 0 {
                        // 超时 ⇒ 回去看 stop 标志（别在 poll 里死等）
                        continue;
                    }
                    if pfd.revents & (libc::POLLIN | libc::POLLHUP | libc::POLLERR) == 0 {
                        continue;
                    }
                    // SAFETY：fd 由 `inner` 里的 OwnedFd 持有（线程活着它就
                    // 活着）；buf 是栈上数组。
                    let n =
                        unsafe { libc::read(fd, buf.as_mut_ptr() as *mut libc::c_void, buf.len()) };
                    if n > 0 {
                        on_data(&buf[..n as usize]);
                        continue;
                    }
                    if n == 0 {
                        // 对端关了 ⇒ 结束
                        break;
                    }
                    let err = io::Error::last_os_error();
                    if err.kind() == io::ErrorKind::Interrupted
                        || err.kind() == io::ErrorKind::WouldBlock
                    {
                        continue;
                    }
                    // ⚠️ **master 关了 ⇒ 读 slave 得到 EIO**（不是 EOF）
                    // —— 正常现象，当作结束即可。
                    break;
                }
            })
            .map(|_| ())
    }

    /// 让读线程收工（会话结束时调）。
    ///
    /// ⚠️ **不是立刻停**（读线程最多 200ms 才醒一次）⇒ 只是别再往下读。
    pub fn stop(&self) {
        self.inner
            .stop
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }

    /// 停止标志的**副本**（给别的定时器用：会话结束就别再轮询了）。
    pub fn stop_flag(&self) -> std::sync::Arc<std::sync::atomic::AtomicBool> {
        std::sync::Arc::clone(&self.inner.stop)
    }
}

/// 开一个 pty 的 **master**（拿到 master fd + slave 的路径）。
///
/// ⚠️ **不用 `openpty`**：它在 **libutil** 里（老 glibc 要 `-lutil`，
///    Rust 的 `libc` crate 不会自动加这个链接参数）⇒ 用 POSIX 那套
///    （`posix_openpt` + `grantpt` + `unlockpt` + `ptsname_r`），
///    全在 libc 本身里。
#[cfg(target_os = "linux")]
fn open_pty_master() -> io::Result<(std::os::fd::OwnedFd, std::ffi::CString)> {
    use std::os::fd::{FromRawFd, OwnedFd};
    // SAFETY：只是打开 /dev/ptmx，返回的 fd 由我们自己接管。
    let master = unsafe { libc::posix_openpt(libc::O_RDWR | libc::O_NOCTTY) };
    if master < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY：master 是上面拿到的有效 fd。
    let master = unsafe { OwnedFd::from_raw_fd(master) };
    use std::os::fd::AsRawFd;
    // SAFETY：fd 有效。
    if unsafe { libc::grantpt(master.as_raw_fd()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY：同上。
    if unsafe { libc::unlockpt(master.as_raw_fd()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let mut name = [0 as libc::c_char; 256];
    // SAFETY：name 是栈上数组；`ptsname_r` 按 buflen 写，不会越界。
    let rc = unsafe { libc::ptsname_r(master.as_raw_fd(), name.as_mut_ptr(), name.len()) };
    if rc != 0 {
        return Err(io::Error::from_raw_os_error(rc));
    }
    // SAFETY：ptsname_r 写的是 NUL 结尾的路径。
    let path = unsafe { std::ffi::CStr::from_ptr(name.as_ptr()) }.to_owned();
    Ok((master, path))
}

/// 开一对 pty（**master** + **slave**）—— 假 pty 用（两边都要留）。
#[cfg(all(target_os = "linux", feature = "vte"))]
fn open_pty_pair() -> io::Result<(std::os::fd::OwnedFd, std::os::fd::OwnedFd)> {
    use std::os::fd::{FromRawFd, OwnedFd};
    let (master, path) = open_pty_master()?;
    // SAFETY：path 是 ptsname_r 给的有效路径（带 NUL）。
    let slave = unsafe { libc::open(path.as_ptr(), libc::O_RDWR | libc::O_NOCTTY) };
    if slave < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY：slave 是上面拿到的有效 fd。
    Ok((master, unsafe { OwnedFd::from_raw_fd(slave) }))
}

/// 把 fd 的行规程切成 **raw**（`cfmakeraw`）。
///
/// ⚠️ 切成 raw 之后：`ICANON`/`ECHO`/`ISIG`/`OPOST` 全关 ⇒
///    「敲键即发、不回显、Ctrl-C 当字节送远程、远程字节原样显示」。
#[cfg(all(target_os = "linux", feature = "vte"))]
fn set_raw_termios(fd: std::os::fd::RawFd) -> io::Result<()> {
    let mut tio: libc::termios = unsafe { std::mem::zeroed() };
    // SAFETY：tio 是本函数栈上的零初始化结构；fd 有效；`tcgetattr` 只往里写。
    if unsafe { libc::tcgetattr(fd, &mut tio) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY：tio 是刚取回来的有效 termios。
    unsafe { libc::cfmakeraw(&mut tio) };
    // SAFETY：同上。
    if unsafe { libc::tcsetattr(fd, libc::TCSANOW, &tio) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(windows)]
impl PtySession {
    /// 开一个新的 ConPTY 会话。
    pub fn new() -> io::Result<Self> {
        Ok(Self {
            con: std::sync::Arc::new(crate::platform::conpty::ConPty::new(80, 24)?),
        })
    }

    /// 起子进程（**同步**：ConPTY 的 `CreateProcess` 本身就是同步的）。
    ///
    /// ⚠️ 回调照样是异步风格（`spawn_async` 这个名字是历史包袱）——
    /// 上层（`term.rs`）两种都接得住。
    pub fn spawn_async(
        &self,
        cwd: &str,
        argv: &[&str],
        env: &[&str],
        cb: impl FnOnce(Result<ChildPid, String>) + 'static,
    ) {
        // ⚠️ **别用 `glib::Pid`**：GLib 的 `GPid` 在 Windows 上是
        //    `*mut c_void`（**不是整数**）⇒ `glib::Pid(pid as i32)` 报
        //    E0308（Windows CI 抓到的）⇒ 用自己的 `ChildPid`（= u32）。
        //    Windows 上这个 pid 没人用（ghostty 后端不 watch_child）。
        let res = self
            .con
            .spawn(cwd, argv, env)
            .map(|pid| pid as ChildPid);
        cb(res.map_err(|e| e.to_string()));
    }

    /// 行规程状态（ConPTY 没有本地行规程 ⇒ 恒为 true）。
    pub fn is_raw(&self) -> bool {
        true
    }

    /// 写给子进程（用户敲的键）。
    pub fn write(&self, bytes: &[u8]) -> io::Result<()> {
        self.con.write(bytes)
    }

    /// 起一个线程读子进程的输出。
    pub fn spawn_reader(&self, on_data: Box<dyn Fn(&[u8]) + Send + 'static>) -> io::Result<()> {
        let con = self.con.clone();
        std::thread::Builder::new()
            .name("pp-pty-reader".into())
            .spawn(move || {
                let mut buf = [0u8; 8192];
                loop {
                    match con.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => on_data(&buf[..n]),
                        Err(ref e) if e.kind() == io::ErrorKind::Interrupted => continue,
                        Err(_) => break,
                    }
                }
            })
            .map(|_| ())
    }

    /// 设置窗口大小。
    pub fn set_size(&self, cols: u16, rows: u16) -> io::Result<()> {
        self.con.resize(cols, rows)
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
impl PtySession {
    /// 开一个新的 PTY。
    ///
    /// ⚠️ **非 Linux/Windows 平台的 PTY 还没实现**（macOS 走 Unix PTY）。
    /// 现在直接报错，**不假装能用**。
    pub fn new() -> io::Result<Self> {
        Err(io::Error::other(
            "本平台还没有 PTY 实现（Windows 走 ConPTY，macOS 待做）",
        ))
    }

    /// 起子进程（异步）。
    pub fn spawn_async(
        &self,
        _cwd: &str,
        _argv: &[&str],
        _env: &[&str],
        cb: impl FnOnce(Result<ChildPid, String>) + 'static,
    ) {
        cb(Err("本平台还没有 PTY 实现（Windows 走 ConPTY，macOS 待做）".into()));
    }

    /// 行规程状态（非 Linux 恒为 true：没有本地行规程）。
    pub fn is_raw(&self) -> bool {
        true
    }

    /// 写给子进程。
    pub fn write(&self, _bytes: &[u8]) -> io::Result<()> {
        Err(io::Error::other("本平台还没有 PTY 实现"))
    }

    /// 读子进程输出。
    pub fn spawn_reader(&self, _on_data: Box<dyn Fn(&[u8]) + Send + 'static>) -> io::Result<()> {
        Err(io::Error::other("本平台还没有 PTY 实现"))
    }

    /// 设置窗口大小。
    pub fn set_size(&self, _cols: u16, _rows: u16) -> io::Result<()> {
        Err(io::Error::other("本平台还没有 PTY 实现"))
    }
}
