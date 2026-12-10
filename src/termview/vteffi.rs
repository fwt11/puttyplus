//! libvte 的**运行时**绑定（dlopen）—— 让 libvte 变成**可选依赖**。
//!
//! ## 为什么不是 `vte4` crate
//!
//! `vte4`（及其 `vte4-sys`）在构建期用 pkg-config **硬链接**
//! `libvte-2.91-gtk4.so.0` ⇒ 动态加载器在 `main` 之前就要把它找出来
//! ⇒ **系统上没装 libvte 的机器上程序根本起不来**（
//! `error while loading shared libraries`）。
//!
//! 用户的要求（2026-12-11）：「我们的项目并不一定使用 libvte……如果系统上
//! 没有 libvte 的库，我们也可以启动」⇒ **不能硬链接** ⇒ 这里自己声明
//! 用到的那几十个 C 函数，启动时 `dlopen` + `dlsym` 逐个取地址；
//! **取不到就当本机没有 libvte**（后端退回 ghostty，见
//! `crate::settings::backend_usable`）。
//!
//! ## 三条硬规矩
//!
//! 1. **符号缺失 = 不可用**，绝不半残运行：只要有一个必需符号取不到，
//!    整个 VTE 后端就判为不可用（宁可退回 ghostty，也不要在
//!    「一半函数是空指针」的状态下跑到一半崩）。
//! 2. **只声明本程序真正用到的函数**（用多少声明多少）—— 少一个符号
//!    要在这里补，而不是散落在各处 `dlsym`。
//! 3. **所有权照 C 语义走**：`vte_terminal_new` / `vte_pty_new_foreign_sync`
//!    / `vte_regex_new_for_search` 返回的都是**我们持有一份引用**；
//!    `set_pty` / `search_set_regex` 是 **transfer none**（VTE 自己会
//!    再 ref 一次）⇒ 我们用完可以立刻放掉自己那份。
//!
//! ## 版本下限怎么判
//!
//! libvte 没有导出 `vte_get_major_version()` 之类的函数，所以**用符号
//! 存在性当版本闸门**：把 `vte_terminal_get_termprop_string`（0.78+）
//! 也列为**必需**符号 ⇒ 0.76 及更老的 libvte 一律判为不可用（退回
//! ghostty），不会出现「符号都在但语义是旧版」的错配。
//!
//! ## 自测用的两个环境变量
//!
//! - `PUTTYPLUS_VTE_LIB`：改用指定的库路径（指到一个不存在的文件
//!   就能**在装了 libvte 的机器上模拟「没装」**）；
//! - `PUTTYPLUS_NO_VTE=1`：直接判为不可用（不 dlopen）。

use std::cell::RefCell;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::sync::OnceLock;

use gtk::gdk;
use gtk::glib;
use gtk::glib::object::ObjectType;
use gtk::glib::translate::from_glib_full;

/// `GType`（`gsize`）。
type GType = usize;

/// 导出文本的格式（`VteFormat`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// 纯文本。
    Text = 1,
    /// 带样式的 HTML。
    Html = 2,
}

/// 光标闪烁模式（`VteCursorBlinkMode`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorBlinkMode {
    /// 跟着系统（`gtk-cursor-blink`）。
    System = 0,
    /// 强制闪。
    On = 1,
    /// 强制不闪。
    Off = 2,
}

/* ------------------------------------------------------------------ */
/* 符号表                                                              */
/* ------------------------------------------------------------------ */

/// 从 libvte 里取出来的函数指针表。
///
/// ⚠️ 全部是**裸函数指针**：调用前必须保证 `api()` 已经成功（各封装方法
/// 内部都先取一次 `api()`，取不到就什么都不做/返回 `None`）。
struct Api {
    /* ---- 终端控件 ---- */
    terminal_new: unsafe extern "C" fn() -> *mut c_void,
    terminal_get_type: unsafe extern "C" fn() -> GType,
    terminal_set_pty: unsafe extern "C" fn(*mut c_void, *mut c_void),
    terminal_feed: unsafe extern "C" fn(*mut c_void, *const c_char, isize),
    terminal_feed_child: unsafe extern "C" fn(*mut c_void, *const c_char, isize),
    terminal_reset: unsafe extern "C" fn(*mut c_void, c_int, c_int),
    terminal_get_row_count: unsafe extern "C" fn(*mut c_void) -> isize,
    terminal_get_column_count: unsafe extern "C" fn(*mut c_void) -> isize,
    terminal_set_size: unsafe extern "C" fn(*mut c_void, isize, isize),
    terminal_get_cursor_position: unsafe extern "C" fn(*mut c_void, *mut isize, *mut isize),
    terminal_get_text_range_format:
        unsafe extern "C" fn(*mut c_void, c_int, isize, isize, isize, isize, *mut usize) -> *mut c_char,
    terminal_get_text_format: unsafe extern "C" fn(*mut c_void, c_int) -> *mut c_char,
    terminal_set_font: unsafe extern "C" fn(*mut c_void, *const c_void),
    terminal_set_audible_bell: unsafe extern "C" fn(*mut c_void, c_int),
    terminal_set_colors: unsafe extern "C" fn(
        *mut c_void,
        *const gdk::ffi::GdkRGBA,
        *const gdk::ffi::GdkRGBA,
        *const gdk::ffi::GdkRGBA,
        usize,
    ),
    terminal_copy_clipboard_format: unsafe extern "C" fn(*mut c_void, c_int),
    terminal_paste_clipboard: unsafe extern "C" fn(*mut c_void),
    terminal_search_set_regex: unsafe extern "C" fn(*mut c_void, *mut c_void, u32),
    terminal_search_find_next: unsafe extern "C" fn(*mut c_void) -> c_int,
    terminal_search_find_previous: unsafe extern "C" fn(*mut c_void) -> c_int,
    terminal_watch_child: unsafe extern "C" fn(*mut c_void, c_int),
    terminal_set_cursor_blink_mode: unsafe extern "C" fn(*mut c_void, c_int),
    terminal_get_cursor_blink_mode: unsafe extern "C" fn(*mut c_void) -> c_int,
    terminal_set_mouse_autohide: unsafe extern "C" fn(*mut c_void, c_int),
    terminal_set_scrollback_lines: unsafe extern "C" fn(*mut c_void, isize),
    terminal_get_scrollback_lines: unsafe extern "C" fn(*mut c_void) -> isize,
    /// 0.78+ 的 termprop 读法（**必需**：兼作版本下限的闸门）。
    terminal_get_termprop_string:
        unsafe extern "C" fn(*mut c_void, *const c_char, *mut usize) -> *const c_char,
    /// 已废弃的老读法（0.80 里还在；将来若被删就退到 termprop）。
    terminal_get_window_title: Option<unsafe extern "C" fn(*mut c_void) -> *const c_char>,
    terminal_get_current_directory_uri: Option<unsafe extern "C" fn(*mut c_void) -> *const c_char>,

    /* ---- PTY ---- */
    pty_new_foreign_sync:
        unsafe extern "C" fn(c_int, *mut c_void, *mut *mut c_void) -> *mut c_void,

    /* ---- 正则 ---- */
    regex_new_for_search:
        unsafe extern "C" fn(*const c_char, isize, u32, *mut *mut c_void) -> *mut c_void,
    regex_unref: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
}

/// 库名候选（**soname 优先**：发行版装的是 `.so.0`，`.so` 只是开发包里的
/// 符号链接 ⇒ 没装 `-dev` 的机器上 `libvte-2.91-gtk4.so` 往往不存在）。
const LIB_CANDIDATES: &[&str] = &[
    "libvte-2.91-gtk4.so.0",
    "libvte-2.91-gtk4.so",
];

static API: OnceLock<Option<Api>> = OnceLock::new();

/// 取符号表（第一次调用时 dlopen，之后走缓存）。
///
/// ⚠️ **整个进程只探一次**：结果缓存进 `OnceLock` ⇒ 「本机有没有
/// libvte」是个**稳定**的判断（不会跑到一半后端突然变了）。
fn api() -> Option<&'static Api> {
    API.get_or_init(load_api).as_ref()
}

/// **本机能不能用 libvte**（运行时探测，结果缓存）。
///
/// ⚠️ 这是 `settings::backend_usable(BACKEND_VTE)` 的**唯一**依据：
/// 编译期我们根本不知道运行时有没有这个库。
pub fn available() -> bool {
    api().is_some()
}

/// 探测失败的原因（给「为什么没走 VTE」写诊断用）。
pub fn unavailable_reason() -> Option<String> {
    if api().is_some() {
        return None;
    }
    Some(UNAVAILABLE_REASON.with(|r| r.borrow().clone()).unwrap_or_else(|| "未知原因".into()))
}

thread_local! {
    static UNAVAILABLE_REASON: RefCell<Option<String>> = const { RefCell::new(None) };
}

fn note_unavailable(why: String) {
    UNAVAILABLE_REASON.with(|r| *r.borrow_mut() = Some(why));
}

/// 真正去 dlopen + dlsym。
fn load_api() -> Option<Api> {
    // 自测：直接判为不可用（不碰 dlopen）
    if std::env::var("PUTTYPLUS_NO_VTE")
        .map(|v| !v.trim().is_empty() && v.trim() != "0")
        .unwrap_or(false)
    {
        note_unavailable("PUTTYPLUS_NO_VTE=1（自测强制关闭）".into());
        return None;
    }

    // 自测：指定库路径（指到不存在的文件 = 模拟「系统没装 libvte」）
    let override_lib = std::env::var("PUTTYPLUS_VTE_LIB").ok().filter(|s| !s.trim().is_empty());
    let candidates: Vec<String> = match &override_lib {
        Some(p) => vec![p.clone()],
        None => LIB_CANDIDATES.iter().map(|s| s.to_string()).collect(),
    };

    let mut handle: *mut c_void = std::ptr::null_mut();
    let mut last_err = String::from("没有候选库名");
    for name in &candidates {
        let cname = match CString::new(name.as_str()) {
            Ok(c) => c,
            Err(_) => continue,
        };
        // SAFETY：cname 是合法 C 串；dlopen 失败返回 NULL（不是 UB）。
        let h = unsafe { libc::dlopen(cname.as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL) };
        if !h.is_null() {
            handle = h;
            break;
        }
        last_err = dlerror_text();
    }
    if handle.is_null() {
        note_unavailable(format!("dlopen 失败：{last_err}"));
        return None;
    }

    // 必需符号：缺一个就整体不可用（见模块文档的「硬规矩 1」）。
    macro_rules! req {
        ($name:literal) => {{
            match sym(handle, $name) {
                Some(p) => unsafe { std::mem::transmute::<*mut c_void, _>(p) },
                None => {
                    note_unavailable(format!("libvte 缺符号 {}", $name));
                    return None;
                }
            }
        }};
    }
    // 可选符号：取不到就是 None（调用点自己决定退路）。
    macro_rules! opt {
        ($name:literal) => {
            sym(handle, $name)
                .map(|p| unsafe { std::mem::transmute::<*mut c_void, _>(p) })
        };
    }

    let api = Api {
        terminal_new: req!("vte_terminal_new"),
        terminal_get_type: req!("vte_terminal_get_type"),
        terminal_set_pty: req!("vte_terminal_set_pty"),
        terminal_feed: req!("vte_terminal_feed"),
        terminal_feed_child: req!("vte_terminal_feed_child"),
        terminal_reset: req!("vte_terminal_reset"),
        terminal_get_row_count: req!("vte_terminal_get_row_count"),
        terminal_get_column_count: req!("vte_terminal_get_column_count"),
        terminal_set_size: req!("vte_terminal_set_size"),
        terminal_get_cursor_position: req!("vte_terminal_get_cursor_position"),
        terminal_get_text_range_format: req!("vte_terminal_get_text_range_format"),
        terminal_get_text_format: req!("vte_terminal_get_text_format"),
        terminal_set_font: req!("vte_terminal_set_font"),
        terminal_set_audible_bell: req!("vte_terminal_set_audible_bell"),
        terminal_set_colors: req!("vte_terminal_set_colors"),
        terminal_copy_clipboard_format: req!("vte_terminal_copy_clipboard_format"),
        terminal_paste_clipboard: req!("vte_terminal_paste_clipboard"),
        terminal_search_set_regex: req!("vte_terminal_search_set_regex"),
        terminal_search_find_next: req!("vte_terminal_search_find_next"),
        terminal_search_find_previous: req!("vte_terminal_search_find_previous"),
        terminal_watch_child: req!("vte_terminal_watch_child"),
        terminal_set_cursor_blink_mode: req!("vte_terminal_set_cursor_blink_mode"),
        terminal_get_cursor_blink_mode: req!("vte_terminal_get_cursor_blink_mode"),
        terminal_set_mouse_autohide: req!("vte_terminal_set_mouse_autohide"),
        terminal_set_scrollback_lines: req!("vte_terminal_set_scrollback_lines"),
        terminal_get_scrollback_lines: req!("vte_terminal_get_scrollback_lines"),
        // ⚠️ 兼作版本闸门（0.78+）：老库上取不到 ⇒ 整体不可用。
        terminal_get_termprop_string: req!("vte_terminal_get_termprop_string"),
        terminal_get_window_title: opt!("vte_terminal_get_window_title"),
        terminal_get_current_directory_uri: opt!("vte_terminal_get_current_directory_uri"),
        pty_new_foreign_sync: req!("vte_pty_new_foreign_sync"),
        regex_new_for_search: req!("vte_regex_new_for_search"),
        regex_unref: req!("vte_regex_unref"),
    };
    Some(api)
}

/// 取一个符号（取不到返回 `None`）。
fn sym(handle: *mut c_void, name: &str) -> Option<*mut c_void> {
    let cname = CString::new(name).ok()?;
    // SAFETY：handle 是上面 dlopen 成功拿到的句柄；cname 是合法 C 串。
    let p = unsafe { libc::dlsym(handle, cname.as_ptr()) };
    if p.is_null() { None } else { Some(p) }
}

/// `dlerror()` 的文本（取不到就一句兜底）。
fn dlerror_text() -> String {
    // SAFETY：dlerror 返回的是线程局部的静态串（或 NULL）。
    unsafe {
        let p = libc::dlerror();
        if p.is_null() {
            "未知错误".into()
        } else {
            CStr::from_ptr(p).to_string_lossy().into_owned()
        }
    }
}

/* ------------------------------------------------------------------ */
/* VtePty                                                              */
/* ------------------------------------------------------------------ */

/// 一个 `VtePty`（**持有一份引用**，析构时 unref）。
///
/// ⚠️ 我们**不再用 VTE 开 pty**（PTY 层自己开，见
/// `platform::pty`）⇒ 这里只有「把**现成的 master fd** 交给 VTE」这一条
/// （`vte_pty_new_foreign_sync`）：VTE 接管那个 fd（finalize 时关它）
/// ⇒ 交给它的必须是一份**独立**的 fd（`dup` 出来的），不能把我们自己
/// 还要用的那个给它。
pub struct VtePty {
    ptr: *mut c_void,
}

impl VtePty {
    /// 把一个**现成的 pty master fd** 交给 VTE（fd 的所有权转给它）。
    pub fn from_fd(fd: c_int) -> Option<Self> {
        let api = api()?;
        let mut err: *mut c_void = std::ptr::null_mut();
        // SAFETY：fd 由调用方保证是有效的 pty master；err 是栈上的指针。
        let ptr = unsafe { (api.pty_new_foreign_sync)(fd, std::ptr::null_mut(), &mut err) };
        if ptr.is_null() {
            if !err.is_null() {
                // SAFETY：err 是 VTE 填的 GError*，读完必须 g_error_free。
                unsafe { glib::ffi::g_error_free(err as *mut _) };
            }
            // ⚠️ 失败时 fd 归谁？C 侧失败不接管 ⇒ 我们自己关掉，免得泄漏。
            // SAFETY：fd 仍归我们（VTE 没接管）。
            unsafe { libc::close(fd) };
            return None;
        }
        Some(Self { ptr })
    }

    /// 裸指针（给 `set_pty` 用）。
    fn as_ptr(&self) -> *mut c_void {
        self.ptr
    }
}

impl Drop for VtePty {
    fn drop(&mut self) {
        // SAFETY：ptr 是我们持有的一份引用。
        unsafe { glib::gobject_ffi::g_object_unref(self.ptr as *mut _) };
    }
}

/* ------------------------------------------------------------------ */
/* 正则                                                                */
/* ------------------------------------------------------------------ */

/// 一个 `VteRegex`（**持有一份引用**）。
pub struct RegexHandle {
    ptr: *mut c_void,
}

impl RegexHandle {
    /// 建一个**搜索用途**的正则（`vte_regex_new_for_search`）。
    ///
    /// ⚠️ **必须是 search 用途**：用 `for_match` 建出来的会被
    /// `vte_terminal_search_set_regex` 当场拒收（详见 `termview::vte`）。
    pub fn for_search(pattern: &str, flags: u32) -> Option<Self> {
        let api = api()?;
        let mut err: *mut c_void = std::ptr::null_mut();
        // SAFETY：pattern 指针 + 长度成对传入（长度按字节，不要求 NUL 结尾）。
        let ptr = unsafe {
            (api.regex_new_for_search)(
                pattern.as_ptr() as *const c_char,
                pattern.len() as isize,
                flags,
                &mut err,
            )
        };
        if ptr.is_null() {
            if !err.is_null() {
                // SAFETY：err 是 VTE 填的 GError*。
                unsafe { glib::ffi::g_error_free(err as *mut _) };
            }
            return None;
        }
        Some(Self { ptr })
    }

    fn as_ptr(&self) -> *mut c_void {
        self.ptr
    }
}

impl Drop for RegexHandle {
    fn drop(&mut self) {
        if let Some(api) = api() {
            // SAFETY：ptr 是我们持有的一份引用。
            unsafe { (api.regex_unref)(self.ptr) };
        }
    }
}

/* ------------------------------------------------------------------ */
/* VteTerm                                                             */
/* ------------------------------------------------------------------ */

/// 一个 VTE 终端控件（包着 `vte4::Terminal` 那个类型）。
///
/// ⚠️ **克隆是浅拷贝**（两个句柄指着同一个控件）——与 `vte4::Terminal`
/// 的克隆语义一致。
#[derive(Clone)]
pub struct VteTerm {
    widget: gtk::Widget,
}

impl VteTerm {
    /// 新建一个终端控件（`vte_terminal_new`）。
    ///
    /// 返回 `None` = 本机没有可用的 libvte。
    ///
    /// ## ⚠️ 浮动引用必须先 `g_object_ref_sink`
    ///
    /// `vte_terminal_new()` 返回的是 **GtkWidget**（`GInitiallyUnowned`）⇒
    /// 那一份引用是**浮动的**：谁都不拥有它，要等容器 `set_child` 时
    /// GTK 才 `g_object_ref_sink` 把它坐实。
    ///
    /// - 直接 `from_glib_full`（=「这份引用归我」）⇒ 控件**挂进容器之后**
    ///   我们这份句柄一析构就 `g_object_unref` ⇒ 引用计数掉到 0 ⇒
    ///   **容器手里的控件被提前 finalize**（用到它就崩）；
    ///   没挂容器时则是「浮动对象被 finalize」的 GLib 警告
    ///   （`rec_smoke` 里实测到过）。
    /// - `vte4` crate 原来用的是 `from_glib_none`（自己再 ref 一次），
    ///   不 sink ⇒ 不崩，但没挂容器的终端会**永远不释放**（泄漏）。
    ///
    /// ⇒ 这里 `g_object_ref_sink`：浮动的就**转成我们持有的普通引用**
    ///   （计数不变），已经坐实的就**再加一份**；两种情况之后
    ///   `from_glib_full` 拿到的都是**我们自己的一份**，析构时 unref 正好。
    pub fn new() -> Option<Self> {
        let api = api()?;
        // SAFETY：vte_terminal_new 返回 transfer full 的 GtkWidget*（浮动引用）。
        let ptr = unsafe { (api.terminal_new)() };
        if ptr.is_null() {
            return None;
        }
        // SAFETY：ptr 是上面刚拿到的有效实例（VteTerminal 是 GtkWidget 子类）；
        //         `g_object_ref_sink` 只把浮动引用坐实 / 或加一份引用。
        let widget: gtk::Widget = unsafe {
            glib::gobject_ffi::g_object_ref_sink(ptr as *mut _);
            from_glib_full(ptr as *mut gtk::ffi::GtkWidget)
        };
        Some(Self { widget })
    }

    /// 用**现成的** VTE 实例包一层（从控件反查时用；**加一份引用**）。
    pub fn from_widget(w: &gtk::Widget) -> Option<Self> {
        if !Self::is_instance(w) {
            return None;
        }
        Some(Self {
            widget: w.clone(),
        })
    }

    /// 这个控件是不是一个 VTE 终端（**运行时判类型**）。
    pub fn is_instance(w: &gtk::Widget) -> bool {
        let Some(api) = api() else { return false };
        // SAFETY：w.as_ptr() 是有效的 GObject 实例指针；类型由 VTE 自己给。
        unsafe {
            glib::gobject_ffi::g_type_check_instance_is_a(
                w.as_ptr() as *mut _,
                (api.terminal_get_type)(),
            ) != 0
        }
    }

    /// 控件本体（塞进容器 / 挂控制器都用它）。
    pub fn widget(&self) -> &gtk::Widget {
        &self.widget
    }

    /// 实例指针（所有 C 调用都走它）。
    fn ptr(&self) -> *mut c_void {
        self.widget.as_ptr() as *mut c_void
    }

    /* ---------------- PTY / 输出输入 ---------------- */

    /// 把 pty 交给终端（VTE 自己读 master）。
    ///
    /// ⚠️ `transfer none`：VTE 会自己再 ref 一次 ⇒ 我们这份可以立刻放掉。
    pub fn set_pty(&self, pty: &VtePty) {
        let Some(api) = api() else { return };
        // SAFETY：两个指针都有效；VTE 内部会 ref pty。
        unsafe { (api.terminal_set_pty)(self.ptr(), pty.as_ptr()) };
    }

    /// 把**远程来的字节**喂给终端。
    pub fn feed(&self, bytes: &[u8]) {
        let Some(api) = api() else { return };
        // SAFETY：指针 + 长度成对；VTE 只读这段内存。
        unsafe { (api.terminal_feed)(self.ptr(), bytes.as_ptr() as *const c_char, bytes.len() as isize) };
    }

    /// 把**用户敲的字节**写给子进程（写进 pty 的 master）。
    pub fn feed_child(&self, bytes: &[u8]) {
        let Some(api) = api() else { return };
        // SAFETY：同上。
        unsafe {
            (api.terminal_feed_child)(self.ptr(), bytes.as_ptr() as *const c_char, bytes.len() as isize)
        };
    }

    /// 清屏 / 复位。
    pub fn reset(&self, clear_tabstops: bool, clear_history: bool) {
        let Some(api) = api() else { return };
        // SAFETY：实例有效。
        unsafe { (api.terminal_reset)(self.ptr(), clear_tabstops as c_int, clear_history as c_int) };
    }

    /* ---------------- 尺寸 ---------------- */

    pub fn row_count(&self) -> i64 {
        let Some(api) = api() else { return 0 };
        // SAFETY：实例有效。
        unsafe { (api.terminal_get_row_count)(self.ptr()) as i64 }
    }

    pub fn column_count(&self) -> i64 {
        let Some(api) = api() else { return 0 };
        // SAFETY：实例有效。
        unsafe { (api.terminal_get_column_count)(self.ptr()) as i64 }
    }

    pub fn set_size(&self, cols: i64, rows: i64) {
        let Some(api) = api() else { return };
        // SAFETY：实例有效。
        unsafe { (api.terminal_set_size)(self.ptr(), cols as isize, rows as isize) };
    }

    /// 光标位置 ⇒ **(列, 行)**。
    ///
    /// ⚠️ 顺序反直觉（见 `termview::vte::cursor_row` 的说明）。
    pub fn cursor_position(&self) -> (i64, i64) {
        let Some(api) = api() else { return (0, 0) };
        let (mut col, mut row): (isize, isize) = (0, 0);
        // SAFETY：两个出参都是栈上的有效指针。
        unsafe { (api.terminal_get_cursor_position)(self.ptr(), &mut col, &mut row) };
        (col as i64, row as i64)
    }

    /* ---------------- 屏幕内容 ---------------- */

    /// 取绝对行号区间的屏幕内容（`vte_terminal_get_text_range_format`）。
    pub fn text_range_format(
        &self,
        format: Format,
        start_row: i64,
        start_col: i64,
        end_row: i64,
        end_col: i64,
    ) -> Option<String> {
        let api = api()?;
        let mut len: usize = 0;
        // SAFETY：返回的是 g_malloc 的缓冲（transfer full），读完必须 g_free。
        let p = unsafe {
            (api.terminal_get_text_range_format)(
                self.ptr(),
                format as c_int,
                start_row as isize,
                start_col as isize,
                end_row as isize,
                end_col as isize,
                &mut len,
            )
        };
        if p.is_null() {
            return None;
        }
        // SAFETY：p 指向 len 字节的有效缓冲（VTE 保证）；拷贝后再 free。
        let s = unsafe {
            let bytes = std::slice::from_raw_parts(p as *const u8, len);
            let s = String::from_utf8_lossy(bytes).into_owned();
            glib::ffi::g_free(p as *mut _);
            s
        };
        Some(s)
    }

    /// 取**可见屏幕**的全部内容（`vte_terminal_get_text_format`）。
    pub fn text_format(&self, format: Format) -> Option<String> {
        let api = api()?;
        // SAFETY：返回 g_malloc 的 NUL 结尾串（transfer full）。
        let p = unsafe { (api.terminal_get_text_format)(self.ptr(), format as c_int) };
        if p.is_null() {
            return None;
        }
        // SAFETY：p 是 NUL 结尾串；读完 g_free。
        let s = unsafe {
            let s = CStr::from_ptr(p).to_string_lossy().into_owned();
            glib::ffi::g_free(p as *mut _);
            s
        };
        Some(s)
    }

    /* ---------------- 外观 ---------------- */

    /// 字体（`vte_terminal_set_font`，transfer none）。
    pub fn set_font(&self, desc: &gtk::pango::FontDescription) {
        let Some(api) = api() else { return };
        // ⚠️ 用 `as_ptr()`（boxed 类型的固有方法）而不是 `to_glib_none()`：
        //    后者的 `Stash` 泛型在这里推不出来（E0282）。
        let ptr = desc.as_ptr();
        // SAFETY：desc 在整个调用期间活着（VTE 自己会复制这份描述）。
        unsafe { (api.terminal_set_font)(self.ptr(), ptr as *const c_void) };
    }

    pub fn set_audible_bell(&self, on: bool) {
        let Some(api) = api() else { return };
        // SAFETY：实例有效。
        unsafe { (api.terminal_set_audible_bell)(self.ptr(), on as c_int) };
    }

    /// 前景 / 背景 / 调色板（`vte_terminal_set_colors`）。
    pub fn set_colors(
        &self,
        fg: Option<&gdk::RGBA>,
        bg: Option<&gdk::RGBA>,
        palette: &[gdk::RGBA],
    ) {
        let Some(api) = api() else { return };
        let raw = |c: &gdk::RGBA| gdk::ffi::GdkRGBA {
            red: c.red(),
            green: c.green(),
            blue: c.blue(),
            alpha: c.alpha(),
        };
        let fg_raw = fg.map(raw);
        let bg_raw = bg.map(raw);
        let pal: Vec<gdk::ffi::GdkRGBA> = palette.iter().map(raw).collect();
        // SAFETY：三个指针各自指向栈/堆上的有效数组，长度成对传入。
        unsafe {
            (api.terminal_set_colors)(
                self.ptr(),
                fg_raw.as_ref().map_or(std::ptr::null(), |c| c as *const _),
                bg_raw.as_ref().map_or(std::ptr::null(), |c| c as *const _),
                pal.as_ptr(),
                pal.len(),
            )
        };
    }

    pub fn set_mouse_autohide(&self, on: bool) {
        let Some(api) = api() else { return };
        // SAFETY：实例有效。
        unsafe { (api.terminal_set_mouse_autohide)(self.ptr(), on as c_int) };
    }

    pub fn set_scrollback_lines(&self, n: i64) {
        let Some(api) = api() else { return };
        // SAFETY：实例有效。
        unsafe { (api.terminal_set_scrollback_lines)(self.ptr(), n as isize) };
    }

    pub fn scrollback_lines(&self) -> i64 {
        let Some(api) = api() else { return 0 };
        // SAFETY：实例有效。
        unsafe { (api.terminal_get_scrollback_lines)(self.ptr()) as i64 }
    }

    pub fn set_cursor_blink_mode(&self, mode: CursorBlinkMode) {
        let Some(api) = api() else { return };
        // SAFETY：实例有效。
        unsafe { (api.terminal_set_cursor_blink_mode)(self.ptr(), mode as c_int) };
    }

    pub fn cursor_blink_mode(&self) -> CursorBlinkMode {
        let Some(api) = api() else { return CursorBlinkMode::System };
        // SAFETY：实例有效。
        match unsafe { (api.terminal_get_cursor_blink_mode)(self.ptr()) } {
            1 => CursorBlinkMode::On,
            2 => CursorBlinkMode::Off,
            _ => CursorBlinkMode::System,
        }
    }

    /* ---------------- 剪贴板 ---------------- */

    pub fn copy_clipboard_format(&self, format: Format) {
        let Some(api) = api() else { return };
        // SAFETY：实例有效。
        unsafe { (api.terminal_copy_clipboard_format)(self.ptr(), format as c_int) };
    }

    pub fn paste_clipboard(&self) {
        let Some(api) = api() else { return };
        // SAFETY：实例有效。
        unsafe { (api.terminal_paste_clipboard)(self.ptr()) };
    }

    /* ---------------- 查找 ---------------- */

    /// 设置查找正则（`None` = 取消查找）。
    ///
    /// ⚠️ **transfer none**：VTE 自己会 ref ⇒ 我们这份可以立刻放掉。
    pub fn search_set_regex(&self, rx: Option<&RegexHandle>, flags: u32) {
        let Some(api) = api() else { return };
        let p = rx.map_or(std::ptr::null_mut(), |r| r.as_ptr());
        // SAFETY：p 要么为空、要么是有效的 VteRegex*。
        unsafe { (api.terminal_search_set_regex)(self.ptr(), p, flags) };
    }

    pub fn search_find_next(&self) -> bool {
        let Some(api) = api() else { return false };
        // SAFETY：实例有效。
        unsafe { (api.terminal_search_find_next)(self.ptr()) != 0 }
    }

    pub fn search_find_previous(&self) -> bool {
        let Some(api) = api() else { return false };
        // SAFETY：实例有效。
        unsafe { (api.terminal_search_find_previous)(self.ptr()) != 0 }
    }

    /* ---------------- 子进程 ---------------- */

    /// 让 VTE 盯着子进程（退出时发 `child-exited`）。
    pub fn watch_child(&self, pid: i32) {
        let Some(api) = api() else { return };
        // SAFETY：实例有效；pid 是我们自己 spawn 出来的子进程。
        unsafe { (api.terminal_watch_child)(self.ptr(), pid as c_int) };
    }

    /* ---------------- 标题 / 目录 ---------------- */

    /// 远程标题（OSC 0/2）。
    pub fn window_title(&self) -> Option<String> {
        let api = api()?;
        // 老读法在就用老的（0.80 里还在），否则走 termprop。
        if let Some(f) = api.terminal_get_window_title {
            // SAFETY：返回的是 VTE 内部串（transfer none），只读。
            let p = unsafe { f(self.ptr()) };
            return cstr_opt(p);
        }
        self.termprop_string("xterm.title")
    }

    /// OSC 7 的当前目录 URI。
    pub fn current_directory_uri(&self) -> Option<String> {
        let api = api()?;
        if let Some(f) = api.terminal_get_current_directory_uri {
            // SAFETY：同上（transfer none）。
            let p = unsafe { f(self.ptr()) };
            return cstr_opt(p);
        }
        self.termprop_string("vte.cwd")
    }

    /// 读一个字符串型 termprop（0.78+ 的新读法）。
    fn termprop_string(&self, prop: &str) -> Option<String> {
        let api = api()?;
        let cprop = CString::new(prop).ok()?;
        let mut size: usize = 0;
        // SAFETY：prop 是合法 C 串；size 是栈上的出参；返回的是内部串。
        let p = unsafe {
            (api.terminal_get_termprop_string)(self.ptr(), cprop.as_ptr(), &mut size)
        };
        if p.is_null() {
            return None;
        }
        // SAFETY：p 指向 size 字节（不含结尾 NUL 也可能含，按 size 取）。
        let s = unsafe {
            if size == 0 {
                CStr::from_ptr(p).to_string_lossy().into_owned()
            } else {
                String::from_utf8_lossy(std::slice::from_raw_parts(p as *const u8, size))
                    .into_owned()
            }
        };
        Some(s)
    }

    /* ---------------- 信号 ---------------- */

    /// 子进程退出（参数是退出状态码）。
    pub fn connect_child_exited<F: Fn(i32) + 'static>(&self, cb: F) {
        let Some(_) = api() else { return };
        let boxed: Box<Box<dyn Fn(i32)>> = Box::new(Box::new(cb));
        let data = Box::into_raw(boxed) as *mut c_void;
        // SAFETY：信号名与签名按 VTE 的 "child-exited"（int 状态码）；
        //         data 的所有权交给 destroy 回调（信号断开/对象销毁时释放）。
        unsafe {
            glib::gobject_ffi::g_signal_connect_data(
                self.ptr() as *mut _,
                c"child-exited".as_ptr(),
                Some(std::mem::transmute::<
                    unsafe extern "C" fn(*mut c_void, c_int, *mut c_void),
                    unsafe extern "C" fn(),
                >(child_exited_trampoline)),
                data,
                Some(drop_box::<Box<dyn Fn(i32)>>),
                0,
            );
        }
    }

    /// 远程标题变化（`notify::window-title`）。
    pub fn connect_window_title_notify<F: Fn() + 'static>(&self, cb: F) {
        let Some(_) = api() else { return };
        let boxed: Box<Box<dyn Fn()>> = Box::new(Box::new(cb));
        let data = Box::into_raw(boxed) as *mut c_void;
        // SAFETY：notify 信号的签名是 (实例, GParamSpec*, user_data)。
        unsafe {
            glib::gobject_ffi::g_signal_connect_data(
                self.ptr() as *mut _,
                c"notify::window-title".as_ptr(),
                Some(std::mem::transmute::<
                    unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void),
                    unsafe extern "C" fn(),
                >(notify_trampoline)),
                data,
                Some(drop_box::<Box<dyn Fn()>>),
                0,
            );
        }
    }

    /// termprop 变化（`termprop-changed`，参数是属性名）。
    pub fn connect_termprop_changed<F: Fn(&str) + 'static>(&self, cb: F) {
        let Some(_) = api() else { return };
        let boxed: Box<Box<dyn Fn(&str)>> = Box::new(Box::new(cb));
        let data = Box::into_raw(boxed) as *mut c_void;
        // SAFETY：签名是 (实例, const char *prop, user_data)。
        unsafe {
            glib::gobject_ffi::g_signal_connect_data(
                self.ptr() as *mut _,
                c"termprop-changed".as_ptr(),
                Some(std::mem::transmute::<
                    unsafe extern "C" fn(*mut c_void, *const c_char, *mut c_void),
                    unsafe extern "C" fn(),
                >(termprop_trampoline)),
                data,
                Some(drop_box::<Box<dyn Fn(&str)>>),
                0,
            );
        }
    }
}

/* ---------------- 信号跳板 ---------------- */

/// C 串 ⇒ `Option<String>`（空指针 / 空串都算 `None`）。
fn cstr_opt(p: *const c_char) -> Option<String> {
    if p.is_null() {
        return None;
    }
    // SAFETY：p 是 NUL 结尾串（调用方保证）。
    let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
    if s.is_empty() { None } else { Some(s) }
}

unsafe extern "C" fn child_exited_trampoline(_inst: *mut c_void, status: c_int, data: *mut c_void) {
    // SAFETY：data 是 connect 时 Box::into_raw 出来的。
    let cb = unsafe { &*(data as *const Box<dyn Fn(i32)>) };
    // ⚠️ 回调里的 panic **不能**穿过 C 栈（UB）⇒ 兜住。
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| cb(status)));
}

unsafe extern "C" fn notify_trampoline(_inst: *mut c_void, _pspec: *mut c_void, data: *mut c_void) {
    // SAFETY：同上。
    let cb = unsafe { &*(data as *const Box<dyn Fn()>) };
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| cb()));
}

unsafe extern "C" fn termprop_trampoline(
    _inst: *mut c_void,
    prop: *const c_char,
    data: *mut c_void,
) {
    // SAFETY：同上；prop 是 VTE 传的 C 串。
    let cb = unsafe { &*(data as *const Box<dyn Fn(&str)>) };
    let name = if prop.is_null() {
        String::new()
    } else {
        unsafe { CStr::from_ptr(prop) }.to_string_lossy().into_owned()
    };
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| cb(&name)));
}

/// 信号断开 / 对象销毁时释放回调（`GClosureNotify`）。
unsafe extern "C" fn drop_box<T>(data: *mut c_void, _closure: *mut glib::gobject_ffi::GClosure) {
    // SAFETY：data 是 connect 时 Box::into_raw 出来的，且只会被释放一次。
    drop(unsafe { Box::from_raw(data as *mut T) });
}

/* ------------------------------------------------------------------ */
/* 单测                                                                */
/* ------------------------------------------------------------------ */

#[cfg(test)]
mod tests {
    use super::*;

    /// 枚举值必须与 C 头文件一致（写错了会「看着正常、行为诡异」）。
    #[test]
    fn 枚举值与c头文件一致() {
        assert_eq!(Format::Text as i32, 1);
        assert_eq!(Format::Html as i32, 2);
        assert_eq!(CursorBlinkMode::System as i32, 0);
        assert_eq!(CursorBlinkMode::On as i32, 1);
        assert_eq!(CursorBlinkMode::Off as i32, 2);
    }

    /// 库名候选必须**先 soname**：没装 `-dev` 的机器上只有 `.so.0`。
    #[test]
    fn 库名候选先soname() {
        assert_eq!(LIB_CANDIDATES[0], "libvte-2.91-gtk4.so.0");
        assert!(LIB_CANDIDATES.iter().any(|s| *s == "libvte-2.91-gtk4.so"));
    }

    /// 「探测结果必须稳定」：同一个进程里问两次，答案不能变。
    #[test]
    fn 探测结果稳定() {
        let a = available();
        let b = available();
        assert_eq!(a, b, "libvte 可用性在进程内必须稳定");
    }
}
