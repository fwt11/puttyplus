//! ghostty 自绘终端控件（跨平台版 阶段 C3）。
//!
//! ## 为什么不能直接用 GTK 控件
//!
//! VTE（libvte）是 Linux 专属的 GTK 控件，Windows 上根本没有 ⇒
//! 终端这一层只能**自己画**：一个 [`gtk::DrawingArea`] + cairo + pango。
//!
//! ## 画字怎么画（最大的坑）
//!
//! ⚠️ **cairo 的「玩具文字」接口只认 ASCII** —— `cairo_show_text`
//! 遇到中文会画成一串问号（AGENTS.md 里记着这个坑：ER 图的表框改用
//! 真控件就是因为它）。
//!
//! 正解是 **pango 排版 + pangocairo 落笔**：`pango_cairo_show_layout`
//! 把 Pango 排好的版画到 cairo 上，字体回退、中文、emoji 全对。
//!
//! ⚠️ **gtk4-rs 没有绑 pangocairo**（`gtk::pango` 只是 pango crate 的
//! 重导出，没有 `pango_cairo_*`）⇒ 这里自己 extern 两个函数。
//!
//! ## 输入法怎么挂
//!
//! ⚠️ **GTK4 的 `WidgetExt` 没有 `set_im_context`**（GTK3 有）⇒
//! 自绘控件要自己挂：
//!
//! 1. `im.set_client_widget(Some(&area))`（GTK4 的 `set_client_window`
//!    在 GTK4 里没了，`set_client_widget` 才是对的那个）；
//! 2. 焦点进出时 `im.focus_in()` / `im.focus_out()`；
//! 3. 按键先给输入法 `im.filter_keypress(event)`，**它吃掉了就别再
//!    当普通按键处理**（否则预编辑时会打出重复的字符）。
//!
//! 预编辑（还没上屏的拼音）画在光标处；commit 之后按 UTF-8 字节发出去。

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk::gdk;
use gtk::glib;
use gtk::prelude::*;

use super::ghostty::{GhosttyTerm, KeyAction, KeyCode, KeyMods};
use ghostty_vt::render::{CellIterator, CursorVisualStyle, RenderState, RowIterator};
use ghostty_vt::style::RgbColor;

/* ---------------- pangocairo（gtk4-rs 没绑） ---------------- */

mod pangocairo {
    use std::sync::OnceLock;

    use glib::translate::ToGlibPtr;
    use gtk::pango;

    #[link(name = "pangocairo-1.0")]
    unsafe extern "C" {
        fn pango_cairo_font_map_get_default() -> *mut pango::ffi::PangoFontMap;
        // ⚠️⚠️ **参数顺序是 (cairo_t*, PangoLayout*)**——cairo 在**前**！
        // 写成 (PangoContext*, PangoLayout*) 会让 cairo 拿着 PangoContext
        // 的指针去建 surface ⇒ 直接 abort
        // （症状：`cairo-surface.c: _cairo_surface_create_in_error`）。
        fn pango_cairo_update_layout(
            cr: *mut gtk::cairo::ffi::cairo_t,
            layout: *mut pango::ffi::PangoLayout,
        );
        fn pango_cairo_show_layout(
            cr: *mut gtk::cairo::ffi::cairo_t,
            layout: *mut pango::ffi::PangoLayout,
        );
    }

    #[link(name = "pango-1.0")]
    unsafe extern "C" {
        fn pango_font_map_create_context(
            font_map: *mut pango::ffi::PangoFontMap,
        ) -> *mut pango::ffi::PangoContext;
    }

    /// 一个**用 cairo font map 建的** PangoContext（全局一份）。
    ///
    /// ⚠️⚠️ **别用 GTK 给的 `widget.pango_context()`**：那是 **Fc**
    /// font map 的 context，**和 pangocairo 混用会炸**（pango 的
    /// cairo 后端要往 font map 里塞 cairo 的字体选项，遇到不是
    /// cairo font map 的就一路走到「建不出 surface」而 abort——
    /// 症状是 `cairo-surface.c: _cairo_surface_create_in_error`）。
    ///
    /// 正确的做法就是 pangocairo 官方用法：**自己用
    /// `pango_cairo_font_map_get_default()` 建一个 context**。
    ///
    /// ⚠️ 这个 context 是**故意泄漏**的（PangoContext 不是 Send/Sync，
    /// 没法放进 `OnceLock<T>`；存裸指针又会被 Send 检查拦下 ⇒ 存
    /// `usize`）。它一辈子只用一次，泄漏一个 context 无所谓。
    pub fn context() -> &'static pango::Context {
        static PTR: OnceLock<usize> = OnceLock::new();
        let ptr = *PTR.get_or_init(|| unsafe {
            let font_map = pango_cairo_font_map_get_default();
            let ctx = pango_font_map_create_context(font_map);
            let wrapper = glib::translate::from_glib_full(ctx);
            Box::leak(Box::new(wrapper)) as *const pango::Context as usize
        });
        unsafe { &*(ptr as *const pango::Context) }
    }

    /// 按 cairo 上下文的字体设置刷新 layout（换字体/改字号后要调）。
    pub unsafe fn update_layout(cr: &gtk::cairo::Context, layout: &pango::Layout) {
        unsafe {
            pango_cairo_update_layout(cr.to_raw_none(), layout.to_glib_none().0);
        }
    }

    /// 把 layout 画到 cairo 上（当前 cairo 源色就是文字颜色）。
    pub unsafe fn show_layout(cr: &gtk::cairo::Context, layout: &pango::Layout) {
        unsafe {
            pango_cairo_show_layout(cr.to_raw_none(), layout.to_glib_none().0);
        }
    }
}

/* ---------------- 状态 ---------------- */

/// 控件上挂 State's 的键（从控件反查后端句柄用）。
const STATE_DATA_KEY: &str = "pp-ghostty-state";

/// 自绘终端控件的 CSS 类（`is_terminal_widget` 靠它认人）。
///
/// ⚠️ 不能只靠「是不是 DrawingArea」认——界面上别的 DrawingArea 多的是。
const TERM_CSS_CLASS: &str = "pp-ghostty-term";

/// 滚轮一格滚几行（阶段 118）。
///
/// ⚠️ 3 行是 VTE / ghostty 官方终端的观感（滚一格 = 3 行）。
const SCROLL_LINES_PER_WHEEL: i64 = 3;

/// 控件的全部可变状态（放在 `Rc` 里，好让 GTK 回调共享）。
struct State {
    /// 控件本体（**弱引用**）。
    ///
    /// ⚠️ 必须是弱的：控件的 data 里存着本 State（`Rc<State>`）⇒
    /// 强引用会成环（控件 → State → 控件），关掉标签也回收不掉。
    area: glib::WeakRef<gtk::DrawingArea>,
    /// 终端内核。
    term: RefCell<GhosttyTerm>,
    /// 渲染状态（ghostty 的增量刷新机制）。
    render: RefCell<RenderState>,
    /// 行迭代器。
    rows: RefCell<RowIterator>,
    /// 单元格迭代器。
    cells: RefCell<CellIterator>,
    /// 字体（**西文**那一套）。
    font: RefCell<gtk::pango::FontDescription>,
    /// 字体（**汉字**那一套）——画汉字的那几段用它。
    ///
    /// ⚠️ **必须单独一套**（阶段 217）：西文等宽字体（Consolas 之类）
    ///   **没有汉字字形** ⇒ 用它画汉字 ⇒ 方框 / 看不见。
    cjk_font: RefCell<gtk::pango::FontDescription>,
    /// 单元格尺寸（像素）。
    cell: RefCell<(f64, f64)>,
    /// 每行共用的**基线**（行顶往下主字体的 ascent 处，像素）。
    ///
    /// ⚠️ 终端的对齐规则是**一行一条基线**：行里不管混了什么回退字体
    /// （中文的字形普遍比 ASCII 高），基线都不动——VTE / ghostty 都这样。
    /// 量出来放在 state 里（`measure_cell`），`draw_text` 按每个 layout
    /// 自己的 baseline 反推排版框顶部。
    baseline: Cell<f64>,
    /// 输出回调：把字节交给子进程（PTY）。
    out: RefCell<Option<Rc<dyn Fn(&[u8])>>>,
    /// 输入法（GTK4 里要自己挂到控件上）。
    im: RefCell<Option<gtk::IMMulticontext>>,
    /// 输入法的预编辑文字（还没上屏的拼音）。
    preedit: RefCell<String>,
    /// 光标闪烁相位（true = 画实心光标）。
    cursor_on: Cell<bool>,
    /// 内核说这个光标**该不该闪**（DECSCUSR / DECSET 12 的结果）。
    ///
    /// 画一帧时从快照里记下来，闪烁定时器读它——**定时器不去借内核**
    /// （term/render 的 RefCell 在 draw 里被占着，别跟定时器抢）。
    kernel_blink: Cell<bool>,
    /// **强制不闪**（会话断了 ⇒ 光标停闪，阶段 125）。
    ///
    /// ⚠️ **为什么不能直接用 `kernel_blink`**：那个字段是**内核说的**
    ///   （DECSCUSR / DECSET 12）⇒ 远程随时能改回来 ⇒ 断线后远程发一条
    ///   序列就能让光标重新闪 ⇒ 所以另开一个「应用层强制」开关。
    blink_forced_off: Cell<bool>,
    /// 闪烁定时器。输入到来（敲键 / 粘贴 / 拿回焦点）时**摘掉重排**：
    /// 先实心一个相位，再从头开始闪。闭包只抓弱引用 ⇒ 控件销毁后
    /// 定时器自己 Break 收摊，不成环。
    blink_src: RefCell<Option<glib::SourceId>>,
    /// 挂着的 PTY（写给子进程用）。
    pty: RefCell<Option<crate::platform::pty::PtySession>>,
    /// 挂着的**进程内 SSH 通道**（阶段 C7：Windows 上不再 spawn ssh）。
    ///
    /// ⚠️ 与 `pty` **互斥**：有通道就没有 pty（进程内那条路没有本地
    /// pty）⇒ 写输入 / 改尺寸时先看通道、没有才看 pty。
    shell: RefCell<Option<crate::backend::shell::ShellChannel>>,
    /// 远程标题变化的回调（OSC 0/2）。
    title_cb: RefCell<Vec<Box<dyn Fn(&str)>>>,
    /// OSC 7 目录变化的回调。
    cwd_cb: RefCell<Vec<Box<dyn Fn(&str)>>>,
    /// 子进程退出的回调。
    exit_cb: RefCell<Option<Box<dyn Fn(i32)>>>,
    /// 选区当前端（视口坐标）——鼠标现在指着的那格。
    ///
    /// ⚠️ **起点不在这里**：锚点钉在**内容**上（内核的追踪引用，见
    ///    `ghostty::GhosttyTerm::begin_selection`）⇒ 边缘自动滚动时
    ///    视口坐标会变，锚点不能跟着变。
    sel_end: Cell<Option<(u16, u16)>>,
    /// 拖选**起点**（像素，控件局部坐标）——鼠标按下的那一点。
    ///
    /// ⚠️ **`drag-update` 给的 dx/dy 是「相对这个点」的总位移**
    /// ⇒ 绝对位置 = 起点 + 位移（**别自己累加**，见 `install_selection`）。
    sel_px: Cell<(f64, f64)>,
    /// 正在拖选（按下但还没抬手）。
    sel_dragging: Cell<bool>,
    /// 拖选时指针的**最新位置**（像素，控件局部坐标）。
    ///
    /// ⚠️ **出界时是负数 / 超过控件高度**（这正是「拖到边缘自动滚动」要
    ///    用的信号：VTE 里鼠标停在终端上方/下方 ⇒ 屏幕一直滚）。
    sel_cur: Cell<(f64, f64)>,
    /// 拖选期间的**自动滚动定时器**（阶段 122）。
    sel_timer: RefCell<Option<glib::SourceId>>,
    /// **画了几帧**（冒烟/测试用：验「重画了没」）。
    ///
    /// 干什么用：ghostty 是**我们自绘**的 ⇒ 「搜完之后画面上要出现高亮」
    /// 就必须**真的重画一帧** ⇒ 光看「搜索返回 true」不够 ⇒ 数帧数。
    renders: Cell<u64>,
}

impl State {
    /// 把字节交给输出回调。
    ///
    /// ⚠️ **没有输出回调就写给子进程**（阶段 C8）。
    ///
    /// 以前这里只调 `self.out`（`set_output_handler` 设的回调）⇒ 而**生产
    /// 代码路径从来没调过 `set_output_handler`**（只有冒烟 `ghostty_view_smoke`
    /// 用它收集字节）⇒ 键盘敲出来的字节被**直接丢掉**：程序喂进去的字节
    /// 能出字（那条路走 `feed_child` → `write_to_child`），真人敲键盘却没
    /// 反应——Windows 上表现为「终端打不出字」。
    ///
    /// ⇒ 没有回调时**直接写给子进程**（进程内 SSH 通道 / 本地 pty）。
    fn emit(&self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        let cb = self.out.borrow().clone();
        if let Some(cb) = cb {
            cb(bytes);
        } else {
            self.write_to_child(bytes);
        }
        // ⚠️ **用户一有输入 ⇒ 视口回到底部**（VTE 同款）。
        //
        // 用户 2026-11-17 报的：「libvte 中，用户有输入时自动滚动到最底下，
        // ghostty 中似乎还没有实现」。
        //
        // ⚠️ **为什么必须显式做**：内核的视口有「活动 / 历史」两态 ——
        // 用户往上翻了历史之后，新来的输出**不会**把画面拽回底部
        // （那是**故意**的：别打断用户读历史）⇒ 「回到底部」只能自己做。
        {
            let mut term = self.term.borrow_mut();
            term.scroll_to_bottom();
        }
        self.queue_draw_self();
    }

    /// 重画（GTK 控件那边）。
    fn queue_draw(&self, area: &gtk::DrawingArea) {
        area.queue_draw();
    }

    /// 重画（控件可能已经没了 ⇒ 取不到就跳过）。
    fn queue_draw_self(&self) {
        if let Some(area) = self.area.upgrade() {
            area.queue_draw();
        }
    }

    /// 读系统的光标闪烁设置：`(是否闪, 半周期毫秒)`。
    ///
    /// 尊重 GTK 全局设置（`gtk-cursor-blink` / `gtk-cursor-blink-time`）
    /// ——跟文本框一个脾气。半周期取 150ms 起步、600ms 兜底（设置读不到
    /// 或被改得离谱时别让光标抽搐）。
    fn blink_settings() -> (bool, u64) {
        let Some(s) = gtk::Settings::default() else {
            return (true, 600);
        };
        let on = s.property::<bool>("gtk-cursor-blink");
        let phase = (s.property::<i32>("gtk-cursor-blink-time").max(60) as u64 / 2).max(150);
        (on, phase)
    }

    /// 重启闪烁周期：**先实心一个相位**，再开始切换。
    ///
    /// 输入到来（敲键 / 粘贴）、拿回焦点时调——敲字时光标要**马上实心**
    /// （半路灭着的样子像卡了），相位从头计。
    ///
    /// ⚠️ 定时器闭包只抓 `Weak<State>`：强引用会成「State → blink_src →
    /// 闭包 → State」的环，面板永远回收不掉（AGENTS.md 红线）。控件销毁
    /// 后 upgrade 失败 ⇒ 定时器自己 Break 收摊。
    fn reset_blink(self: &Rc<Self>) {
        self.cursor_on.set(true);
        if let Some(src) = self.blink_src.borrow_mut().take() {
            src.remove();
        }
        let weak = Rc::downgrade(self);
        let (enabled, phase_ms) = Self::blink_settings();
        let src = glib::timeout_add_local(
            std::time::Duration::from_millis(phase_ms),
            move || {
                let Some(st) = weak.upgrade() else {
                    return glib::ControlFlow::Break;
                };
                let Some(area) = st.area.upgrade() else {
                    return glib::ControlFlow::Break;
                };
                // 该闪的场合：系统开了闪烁 + 内核允许（DECSCUSR 没关）
                // + **应用层没强制关**（会话断了 ⇒ 阶段 125）
                // + 控件有焦点 + 可见。不满足 ⇒ 保持**实心**（稳态光标，
                // VTE 对无焦点/被远端要求稳态时的做法）。
                let should_blink = enabled
                    && st.kernel_blink.get()
                    && !st.blink_forced_off.get()
                    && area.has_focus()
                    && area.is_visible();
                if should_blink {
                    st.cursor_on.set(!st.cursor_on.get());
                    st.queue_draw(&area);
                } else if !st.cursor_on.get() {
                    st.cursor_on.set(true);
                    st.queue_draw(&area);
                }
                glib::ControlFlow::Continue
            },
        );
        *self.blink_src.borrow_mut() = Some(src);
    }

    /// 设置视口大小（**内核与 pty 一起**）。
    ///
    /// ⚠️ 两者必须同步：内核决定画几列，pty 决定**远程**以为屏幕多大。
    /// 不同步 ⇒ 远程一直按旧尺寸排版（画面看着正常其实错位）。
    fn set_term_size(&self, cols: u16, rows: u16) {
        let _ = self.term.borrow_mut().set_size(cols, rows);
        // ⚠️ **先看进程内 SSH 通道**（阶段 C7）：有通道就没有 pty ⇒
        //    尺寸要通过 SSH 的 window-change 告诉远程。
        if let Some(sh) = self.shell.borrow().clone() {
            sh.resize(cols, rows);
            return;
        }
        let pty = self.pty.borrow().clone();
        if let Some(p) = pty {
            let _ = p.set_size(cols, rows);
        }
    }

    /// 写给子进程（pty 在的话）。
    fn write_to_child(&self, bytes: &[u8]) {
        // ⚠️ **进程内 SSH 通道优先**（阶段 C7）：Windows 上没有 pty，
        //    键盘字节直接写进 SSH 通道。
        if let Some(sh) = self.shell.borrow().clone() {
            sh.send(bytes);
            return;
        }
        let pty = self.pty.borrow().clone();
        if let Some(p) = pty {
            let _ = p.write(bytes);
        }
    }

    /// 触发「远程标题变了」的回调。
    ///
    /// ⚠️ **先把回调取出来再调**（`drain` 出去、调完再放回去）——
    /// 回调里要是又碰这个 RefCell（比如顺手改标题），直接
    /// `borrow()` 就会死锁。
    fn fire_title(&self, title: &str) {
        let cbs: Vec<Box<dyn Fn(&str)>> = self.title_cb.borrow_mut().drain(..).collect();
        for cb in &cbs {
            cb(title);
        }
        self.title_cb.borrow_mut().extend(cbs);
    }

    /// 触发「远程目录变了」的回调。
    fn fire_cwd(&self, uri: &str) {
        let cbs: Vec<Box<dyn Fn(&str)>> = self.cwd_cb.borrow_mut().drain(..).collect();
        for cb in &cbs {
            cb(uri);
        }
        self.cwd_cb.borrow_mut().extend(cbs);
    }

    /// 触发「子进程退出了」的回调（只报一次）。
    fn fire_exit(&self, status: i32) {
        let cb = self.exit_cb.borrow_mut().take();
        if let Some(cb) = cb {
            cb(status);
        }
    }
}

/// 一段连续的、样式相同的单元格（画的时候合成一次，省一堆 layout）。
#[derive(Default)]
struct Run {
    /// 段（见 [Seg]）。
    ///
    /// ⚠️ **空格也要占位**：空单元格没有文字，若直接拼起来，
    /// 行首的缩进就整个丢了（"    marker" 被画成 "marker" 贴在左边）。
    segs: Vec<Seg>,
    fg: Option<RgbColor>,
    bg: Option<RgbColor>,
    bold: bool,
    underline: bool,
    selected: bool,
    /// 总共占了几列。
    cols: u16,
}

/// 一段文字（**要么全是西文、要么全是汉字** ⇒ 一次 layout 画完）。
#[derive(Default, Clone)]
struct Seg {
    /// 文字。
    text: String,
    /// 占几列（宽字符 1 个 = 2 列）。
    cols: u16,
    /// 这段是不是「**汉字段**」（⇒ 用**汉字字体**画）。
    ///
    /// ⚠️ **为什么要分段**（阶段 217）：Pango 的 **Win32 后端只认字体族
    ///   列表里第一个能匹配的族**（`pango_win32_font_map_load_font`
    ///   按逗号切开后取首个命中）⇒ 「Consolas, 微软雅黑」写在同一个
    ///   描述里**汉字仍然没有字形**（用户报：「选别的字体可能不带汉字，
    ///   导致汉字看不到」）⇒ 汉字必须**单独一段、单独一种字体**画。
    cjk: bool,
}

impl Run {
    /// 加一个单元格（`text` 为空就是空格）。
    ///
    /// ⚠️ **一个单元格 = 一列**：网格里每个格子放一个 grapheme ⇒
    /// 合并文字时列数也要跟着加（漏了的话 x 会短一截）。
    ///
    /// ⚠️ `width` 是这个格子**占几列**：宽字符（中文）占 2 列。
    fn push(&mut self, text: &str, width: u16, cjk: bool) {
        if text.is_empty() {
            // 连续的空格合成一段
            match self.segs.last_mut() {
                Some(s) if s.text.is_empty() => s.cols += width,
                _ => self.segs.push(Seg {
                    text: String::new(),
                    cols: width,
                    cjk,
                }),
            }
        } else {
            match self.segs.last_mut() {
                // ⚠️ **只有同一种字体才合并**：西文段与汉字段不能并成一段
                //   （并了就只能用一种字体画 ⇒ 汉字又没字形了）。
                Some(s) if !s.text.is_empty() && s.cjk == cjk => {
                    s.text.push_str(text);
                    s.cols += width;
                }
                _ => self.segs.push(Seg {
                    text: text.to_string(),
                    cols: width,
                    cjk,
                }),
            }
        }
        self.cols += width;
    }

    /// 整段文字（空格补齐）。
    fn text(&self) -> String {
        let mut out = String::new();
        for s in &self.segs {
            out.push_str(&s.text);
            for _ in s.text.chars().count() as u16..s.cols {
                out.push(' ');
            }
        }
        out
    }
}

/* ---------------- 控件 ---------------- */

/// 自绘的终端控件（DrawingArea + ghostty 内核）。
#[derive(Clone)]
pub struct GhosttyView {
    area: gtk::DrawingArea,
    state: Rc<State>,
}

impl GhosttyView {
    /// 新建一个 80×24 的自绘终端。
    pub fn new() -> Self {
        let mut term = GhosttyTerm::new(80, 24).expect("建 ghostty 终端");
        // 光标默认**闪烁**（内核内置默认不闪 ⇒ 普通 shell 的光标是死的）。
        // 观感对齐 VTE / PuTTY；远端仍可用 DECSCUSR 随时改（内核会报在
        // Cursor.blinking 里，渲染层照办）。
        term.set_default_cursor_blink(Some(true));
        let render = RenderState::new().expect("建渲染状态");
        let rows = RowIterator::new().expect("建行迭代器");
        let cells = CellIterator::new().expect("建单元格迭代器");
        // ⚠️ 字体规则**只有一份**（在 `termview` 那层）⇒ 这里不再抄一份
        //   "Monospace 10.5"（以前两边各抄一份 ⇒ 改一处就漂，阶段 217 收口）。
        let font = crate::termview::font_description(None);
        let cjk_font = crate::termview::cjk_font_description(None);
        let area = gtk::DrawingArea::new();
        area.set_focusable(true);
        area.set_can_focus(true);
        area.set_hexpand(true);
        area.set_vexpand(true);
        if let Some(cur) = gdk::Cursor::from_name("text", None) {
            area.set_cursor(Some(&cur));
        }

        area.add_css_class(TERM_CSS_CLASS);
        let state = Rc::new(State {
            area: glib::object::ObjectExt::downgrade(&area),
            term: RefCell::new(term),
            render: RefCell::new(render),
            rows: RefCell::new(rows),
            cells: RefCell::new(cells),
            font: RefCell::new(font),
            cjk_font: RefCell::new(cjk_font),
            cell: RefCell::new((0.0, 0.0)),
            baseline: Cell::new(0.0),
            out: RefCell::new(None),
            im: RefCell::new(None),
            preedit: RefCell::new(String::new()),
            cursor_on: Cell::new(true),
            kernel_blink: Cell::new(true),
            blink_forced_off: Cell::new(false),
            blink_src: RefCell::new(None),
            pty: RefCell::new(None),
            shell: RefCell::new(None),
            title_cb: RefCell::new(Vec::new()),
            cwd_cb: RefCell::new(Vec::new()),
            exit_cb: RefCell::new(None),
            sel_end: Cell::new(None),
            sel_px: Cell::new((0.0, 0.0)),
            sel_dragging: Cell::new(false),
            sel_cur: Cell::new((0.0, 0.0)),
            sel_timer: RefCell::new(None),
            renders: Cell::new(0),
        });
        // 控件上挂一份 State ⇒ 能从控件反查回后端句柄
        // （`TermView::from_widget` 要用）。
        //
        // SAFETY：State 是 'static 的（只含 GTK 对象与 Rc）⇒ glib 的
        // data 槽能安全持有它；控件销毁时 glib 会把它 drop 掉。
        unsafe {
            area.set_data(STATE_DATA_KEY, state.clone());
        }

        // 闪烁定时器从建视图起就在跑：没焦点/内核说稳态时它把光标按在
        // 实心上（不重画），有焦点才切换相位（见 `reset_blink`）。
        // ⚠️ 要在 state 移进 view **之前**调（这里只抓它的弱引用）。
        state.reset_blink();
        let view = GhosttyView { area, state };
        view.install_draw();
        view.install_click_focus();
        view.install_selection();
        view.install_scroll();
        view.install_keys();
        view.install_ime();
        view
    }

    /// 控件本体（塞进容器用）。
    pub fn widget(&self) -> &gtk::Widget {
        self.area.upcast_ref::<gtk::Widget>()
    }

    /// **光标要不要闪**（`None` = 恢复默认 ⇒ 跟着系统）。
    ///
    /// ⚠️ **干什么用**：会话断了（网络断了）之后，终端是幅"死画面"⇒ 光标
    ///   还在闪 ⇒ 用户以为还能输入（PuTTY 的做法：断开后光标停止闪烁）。
    ///
    /// ⚠️ **ghostty 没有「强制闪」这档**：闪不闪是**系统设置**说了算 ⇒
    ///   `Some(true)` 只是「恢复默认」（不是硬要闪）。
    pub fn set_cursor_blink(&self, on: Option<bool>) {
        self.state.blink_forced_off.set(on == Some(false));
        // ⚠️ **重排闪烁定时器** ⇒ 光标**马上实心**（不然要等一个相位
        //   才停下来 ⇒ 用户看着像"没反应"）。
        self.state.reset_blink();
    }

    /// 读回**当前的光标闪烁状态**（跨后端统一的那个枚举）。
    pub fn cursor_blink(&self) -> crate::termview::CursorBlink {
        if self.state.blink_forced_off.get() {
            crate::termview::CursorBlink::Off
        } else {
            crate::termview::CursorBlink::Default
        }
    }

    /// **滚动视口**（`lines` **负数往回看**＝看更早的内容）。
    ///
    /// 干什么用（阶段 118）：用户报「ghostty 下看不到屏幕之前的内容」⇒
    /// 滚轮、滚动键、程序自己（比如「回到末尾」）都走这一个口子。
    pub fn scroll_lines(&self, lines: i64) {
        scroll_lines(&self.state, lines);
    }

    /// 视口是不是**贴着底部**（没往上滚）。
    ///
    /// 冒烟用：滚上去之后应当变成 false ⇒ 证明「真的滚上去了」。
    pub fn viewport_active(&self) -> bool {
        self.state.term.borrow().viewport_active()
    }

    /// DrawingArea 本体（要拿焦点、加控制器时用）。
    pub fn area(&self) -> &gtk::DrawingArea {
        &self.area
    }

    /// 设输出回调（把字节交给子进程）。
    pub fn set_output_handler<F: Fn(&[u8]) + 'static>(&self, f: F) {
        *self.state.out.borrow_mut() = Some(Rc::new(f));
    }

    /// 换字体（**只换西文**那一套；汉字那套按当前设置另算）。
    pub fn set_font(&self, desc: gtk::pango::FontDescription) {
        *self.state.font.borrow_mut() = desc;
        self.area.queue_draw();
    }

    /// 换字体（**西文 + 汉字两套**，阶段 217）。
    ///
    /// ⚠️ 两套必须**一起换**：字号变了而汉字那套没跟上 ⇒ 汉字大小
    ///   与西文对不上（基线错位、行高跳）。
    pub fn set_fonts(
        &self,
        latin: gtk::pango::FontDescription,
        cjk: gtk::pango::FontDescription,
    ) {
        *self.state.font.borrow_mut() = latin;
        *self.state.cjk_font.borrow_mut() = cjk;
        self.area.queue_draw();
    }

    /// 把远程来的字节喂给内核（并重画）。
    ///
    /// ⚠️ **喂完要把事件取出来**（标题变了、目录变了、响铃……）——
    /// 不取的话事件队列会一直涨，标题回调也永远不触发。
    pub fn feed(&self, bytes: &[u8]) {
        let events = {
            let mut term = self.state.term.borrow_mut();
            term.feed(bytes);
            term.drain_events()
        };
        self.handle_events(events);
        self.area.queue_draw();
    }

    /// 处理内核排队的事件（标题、目录、响铃……）。
    fn handle_events(&self, events: Vec<ghostty_vt::terminal::Event>) {
        use ghostty_vt::terminal::Event;
        for ev in events {
            match ev {
                Event::TitleChanged(title) => {
                    if !title.is_empty() {
                        self.state.fire_title(&title);
                    }
                }
                Event::PwdChanged(uri) => {
                    if !uri.is_empty() {
                        self.state.fire_cwd(&uri);
                    }
                }
                _ => {}
            }
        }
    }

    /// 模拟一次按键（**走的是真实按键回调同一条路**）。
    ///
    /// ⚠️ 给冒烟/测试用：GTK 的按键回调自己也会调它 ⇒ 测的就是
    /// 「按键 ⇒ 字节」这条真路径，不是另写一份。
    pub fn press_key(&self, keyval: gdk::Key, mods: gdk::ModifierType) {
        handle_key(&self.state, keyval, mods);
    }

    /// 模拟输入法的 commit（**走的是真实 commit 回调同一条路**）。
    pub fn commit_text(&self, text: &str) {
        commit_text(&self.state, text);
    }

    /* ---------------- 尺寸 / 内容 ---------------- */

    /// 视口行数。
    pub fn row_count(&self) -> i64 {
        self.state.term.borrow().row_count()
    }

    /// 视口列数。
    pub fn column_count(&self) -> i64 {
        self.state.term.borrow().column_count()
    }

    /// 设置视口大小（**并同步给 pty**）。
    ///
    /// ⚠️ 远程 ssh 靠 pty 的窗口大小知道屏幕多大 ⇒ 不同步的话，
    /// 远程会一直按 80×24 排版（画面能看，但不对齐）。
    pub fn set_size(&self, cols: i64, rows: i64) {
        self.state
            .set_term_size(cols.max(1) as u16, rows.max(1) as u16);
        self.area.queue_draw();
    }

    /// 光标的**绝对行号**（从最早还留着的那行起算）。
    ///
    /// ⚠️ 没越过回滚上限时与 VTE 语义一致；内核**裁掉历史之后**行号会
    /// 随之重新编号（前移甚至倒退，VTE 不回头）⇒ 只影响「越过后」的
    /// 录制（详见 [`GhosttyTerm::cursor_row`]），不影响显示。
    pub fn cursor_row(&self) -> i64 {
        self.state.term.borrow().cursor_row()
    }

    /// 回滚缓冲里的行数（屏幕外还存着的历史行）。
    pub fn scrollback_lines(&self) -> i64 {
        let t = self.state.term.borrow();
        (t.total_rows() - t.row_count()).max(0)
    }

    /// 设置回滚缓冲的**行数上限**。
    ///
    /// ⚠️ 内核两个限制（字节 / 行数）先到先算 ⇒ 这里把字节上限一起
    /// 放宽（见 [`GhosttyTerm::set_scrollback_lines`]），否则行数上限
    /// 会被内核默认的 10MB 字节上限架空。
    pub fn set_scrollback_lines(&self, n: i64) {
        self.state.term.borrow_mut().set_scrollback_lines(n);
    }

    /// 按配色方案刷终端配色（前景 / 背景 / 16 色 ANSI）。
    ///
    /// ⚠️ 用的是内核的 **default** 颜色 ⇒ **OSC 改色仍然压得过它**
    /// （远程程序自己改色 ⇒ 以远程为准）。
    pub fn set_palette(&self, p: crate::theme::Palette) {
        self.state.term.borrow_mut().apply_palette(p);
        self.area.queue_draw();
    }

    /// 带样式的屏幕行（每行一段 ANSI）。
    ///
    /// ⚠️ **行号是绝对行号**（与 VTE 后端对齐）⇒ 下标直接就是缓冲区
    /// 行号（内核的 Formatter 给的是**整个缓冲区**：回滚缓冲 + 屏幕，
    /// 从最顶上那行开始）。
    ///
    /// ⚠️ 基准是**最早还留着的那行** ⇒ 内核裁掉历史之后，行号会随之
    /// 重新编号（VTE 从终端启动起算、不回头）⇒ 只影响「越过回滚上限
    /// 之后」的录制，不影响显示。
    pub fn ansi_rows(&self, start: i64, end: i64) -> Vec<String> {
        let rows = self.state.term.borrow().ansi_rows();
        let mut out = Vec::new();
        for i in start..=end {
            if i < 0 || i as usize >= rows.len() {
                out.push(String::new());
            } else {
                out.push(rows[i as usize].clone());
            }
        }
        out
    }

    /// 屏幕文字（不带样式）。
    pub fn screen_text(&self, _rows: i64, _cols: i64) -> String {
        self.state.term.borrow().screen_text()
    }

    /// 可见屏幕的文字。
    ///
    /// ⚠️ ghostty 侧**总是取得到**（内核里就有屏幕）⇒ 不会返回 `None`。
    pub fn visible_text(&self) -> Option<String> {
        Some(self.state.term.borrow().screen_text())
    }

    /* ---------------- 查找 ---------------- */

    /// 设置查找模式（**普通文本**，不是正则）。
    pub fn search_set_pattern(&self, text: Option<&str>) {
        self.state.term.borrow_mut().search_set_pattern(text);
        // ⚠️ **搜索完必须重画**：ghostty 后端是**我们自绘**的 ⇒
        // 不重画 ⇒ 匹配的高亮不会出现在屏幕上 ⇒ 用户看到的是「搜了没反应」
        // （VTE 是控件自己画 ⇒ 不用管这件事）。
        self.state.queue_draw_self();
    }

    /// 找下一个。
    pub fn search_find_next(&self) -> bool {
        let ok = self.state.term.borrow_mut().search_find_next();
        self.state.queue_draw_self();
        ok
    }

    /// 找上一个。
    pub fn search_find_previous(&self) -> bool {
        let ok = self.state.term.borrow_mut().search_find_previous();
        self.state.queue_draw_self();
        ok
    }

    /// 当前查找到的匹配数（冒烟/测试用）。
    pub fn search_match_count(&self) -> usize {
        self.state.term.borrow().search_match_count()
    }

    /* ---------------- 剪贴板 ---------------- */

    /// 复制选区到剪贴板（纯文本）。
    ///
    /// ⚠️ 选区是**鼠标拖出来的**（`install_selection`）⇒ 文本由内核的
    /// selection 模块给出（跟 Ghostty 自己复制的一致）。
    ///
    /// ⚠️ 没有选区就**什么都不做**（不写空串进剪贴板——那会把用户
    /// 剪贴板里原有的内容冲掉）。
    pub fn copy_selection(&self) {
        let text = self.state.term.borrow().selection_text();
        let Some(text) = text else {
            return;
        };
        crate::platform::clipboard::write_text(&text);
    }

    /// 当前选区的**纯文本**（没有选区 ⇒ `None`）。
    ///
    /// ⚠️ 主要是给**冒烟/测试**用的（用户侧走「复制」动作）。
    pub fn selection_text(&self) -> Option<String> {
        self.state.term.borrow().selection_text()
    }

    /// 一个单元格的像素尺寸（宽, 高）。
    ///
    /// ⚠️ 主要是给**冒烟/测试**用的（要把「第几格」换算成像素坐标才能
    /// 用 xdotool 真拖）。没绘制过时是 (0,0)。
    pub fn cell_size(&self) -> (f64, f64) {
        *self.state.cell.borrow()
    }

    /// 从剪贴板粘贴。
    ///
    /// ⚠️ GTK4 的剪贴板**只能异步读** ⇒ 读完再写给子进程。
    pub fn paste_clipboard(&self) {
        let state = self.state.clone();
        // 粘贴也是输入 ⇒ 光标实心、相位从头计（和敲键一致）。
        state.reset_blink();
        crate::platform::clipboard::read_text(move |text| {
            if let Some(t) = text {
                state.write_to_child(t.as_bytes());
                // ⚠️ 粘贴也是**用户输入** ⇒ 视口回到底部（VTE 同款，
                // 跟 `State::emit` 里那一条一个道理）。
                state.term.borrow_mut().scroll_to_bottom();
                state.queue_draw_self();
            }
        });
    }

    /* ---------------- 子进程 ---------------- */

    /// 接管子进程。
    ///
    /// ⚠️ ghostty 后端**不接管**——子进程归 PTY 层管（读线程结束时
    /// 就知道它没了）⇒ 这里什么都不做。
    pub fn watch_child(&self) {}

    /// 子进程退出回调（退出时会被调一次）。
    pub fn connect_child_exited<F: Fn(i32) + 'static>(&self, cb: F) {
        *self.state.exit_cb.borrow_mut() = Some(Box::new(cb));
    }

    /// 远程标题变化回调（OSC 0/2）。
    pub fn connect_title_changed<F: Fn(&str) + 'static>(&self, cb: F) {
        self.state.title_cb.borrow_mut().push(Box::new(cb));
    }

    /// OSC 7 目录变化回调（`file://` URI）。
    pub fn connect_cwd_changed<F: Fn(&str) + 'static>(&self, cb: F) {
        self.state.cwd_cb.borrow_mut().push(Box::new(cb));
    }

    /* ---------------- PTY ---------------- */

    /// 把 PTY 交给终端：起读线程把 master 的输出喂给内核。
    ///
    /// ⚠️ 与 VTE 后端的区别：**VTE 自己读 master**（`set_pty` 之后），
    /// ghostty 不碰 PTY ⇒ 这里要自己读。
    ///
    /// ⚠️ **读线程结束时 = 子进程没了**（pty 关闭）⇒ 这时上报退出。
    pub fn attach_pty(&self, pty: &crate::platform::pty::PtySession) {
        *self.state.pty.borrow_mut() = Some(pty.clone());

        // ⚠️ **pty 的窗口大小要跟终端对齐**：远程 ssh 靠它知道屏幕多大
        // （不同步 ⇒ 远程一直按 80×24 排版，画面和实际宽度对不上）。
        {
            let t = self.state.term.borrow();
            let _ = pty.set_size(t.column_count().max(1) as u16, t.row_count().max(1) as u16);
        }

        // worker 线程读 pty ⇒ 事件通道 ⇒ 主线程喂给内核
        // （glib 0.22 移除了 MainContext::channel，用 async-channel +
        // 主线程 spawn_local 循环）。
        let (tx, rx) = async_channel::unbounded::<Vec<u8>>();
        let state = self.state.clone();
        if pty
            .spawn_reader(Box::new(move |bytes| {
                let _ = tx.send_blocking(bytes.to_vec());
            }))
            .is_err()
        {
            return;
        }
        let area = self.area.clone();
        glib::MainContext::default().spawn_local(async move {
            while let Ok(bytes) = rx.recv().await {
                {
                    let mut term = state.term.borrow_mut();
                    term.feed(&bytes);
                    let events = term.drain_events();
                    drop(term);
                    // 事件（标题/目录）要在**主线程**回调 ⇒ 这里直接处理。
                    for ev in events {
                        use ghostty_vt::terminal::Event;
                        match ev {
                            Event::TitleChanged(t) if !t.is_empty() => state.fire_title(&t),
                            Event::PwdChanged(u) if !u.is_empty() => state.fire_cwd(&u),
                            _ => {}
                        }
                    }
                }
                area.queue_draw();
            }
            // 读完了 ⇒ pty 关闭 ⇒ 子进程大概没了
            state.fire_exit(0);
        });
    }

    /// 把**用户敲的字节**写给子进程。
    pub fn feed_child(&self, bytes: &[u8]) {
        self.state.write_to_child(bytes);
    }

    /// 接上**进程内 SSH 通道**（阶段 C7：Windows 上不再 spawn `ssh.exe`）。
    ///
    /// ⚠️ **与 [`Self::attach_pty`] 互斥**：有通道就没有本地 pty。
    ///
    /// 干什么用：Windows 上默认没有 `ssh.exe`、`plink` 又不想依赖 ⇒
    /// 终端改成**进程内实现 SSH 客户端**（`backend::shell`）⇒
    /// 远程字节直接喂给内核，键盘字节直接写进通道。
    ///
    /// ⚠️ **读循环跑在 tokio 线程上**（建通道时那个运行时），
    /// 数据经 async_channel 送回**主线程**再喂内核（GTK 的状态只能在
    /// 主线程动）——与 `attach_pty` 的做法一致。
    /// ⚠️ **读循环不在这里**（阶段 C7）：读循环跑在**后台线程的 tokio
    ///    运行时**上（那边才是网络 I/O 该待的地方），数据经
    ///    `rx` 送回主线程 ⇒ 这里只负责「喂内核」+「退出回调」。
    pub fn attach_shell(
        &self,
        chan: crate::backend::shell::ShellChannel,
        rx: async_channel::Receiver<crate::backend::shell::ShellEvent>,
    ) {
        *self.state.shell.borrow_mut() = Some(chan.clone());

        // ⚠️ **尺寸要先同步一次**：远程 pty 是按申请时的尺寸建的，
        //    不发 window-change 的话远程会一直按那个尺寸排版。
        {
            let t = self.state.term.borrow();
            chan.resize(
                t.column_count().max(1) as u16,
                t.row_count().max(1) as u16,
            );
        }

        let area = self.area.clone();
        let state = self.state.clone();
        glib::MainContext::default().spawn_local(async move {
            while let Ok(ev) = rx.recv().await {
                use crate::backend::shell::ShellEvent;
                match ev {
                    ShellEvent::Data(bytes) => {
                        {
                            let mut term = state.term.borrow_mut();
                            term.feed(&bytes);
                            let events = term.drain_events();
                            drop(term);
                            for ev in events {
                                use ghostty_vt::terminal::Event;
                                match ev {
                                    Event::TitleChanged(t) if !t.is_empty() => state.fire_title(&t),
                                    Event::PwdChanged(u) if !u.is_empty() => state.fire_cwd(&u),
                                    _ => {}
                                }
                            }
                        }
                        area.queue_draw();
                    }
                    ShellEvent::Exit(code) => {
                        state.fire_exit(code);
                        break;
                    }
                }
            }
        });
    }

    /// 复位（重连时用）。
    pub fn reset(&self, _hard: bool, _clear: bool) {
        self.state.term.borrow_mut().reset();
        self.area.queue_draw();
    }

    /// 重画。
    pub fn queue_draw(&self) {
        self.area.queue_draw();
    }

    /// 把当前画面画到**任意 cairo 目标**上（宽高自己给，像素照实算）。
    ///
    /// 给冒烟/截图用：渲到内存 surface 上做像素级断言（文字行必须落在
    /// 网格行里）。⚠️ 宽高会当一次真实的视口尺寸用——比当前小也会
    /// 触发内核重排（没有远程连接时无副作用）。
    pub fn render_to(&self, cr: &gtk::cairo::Context, width: f64, height: f64) {
        render_frame(&self.state, cr, width, height);
    }

    /// **画了几帧**（冒烟/测试用：验「重画了没」）。
    ///
    /// ⚠️ 数的是**真正画到屏幕上的帧**（GTK 的 draw 回调 ⇒ `render_to`）
    /// ⇒ 「搜完画面上出现高亮」这件事能从这里看出来。
    pub fn render_count(&self) -> u64 {
        self.state.renders.get()
    }

    /// 这个控件**是不是一个自绘终端**。
    pub fn is_terminal_widget(w: &gtk::Widget) -> bool {
        w.has_css_class(TERM_CSS_CLASS)
    }

    /// 从控件反查回后端句柄。
    pub fn from_widget(w: &gtk::Widget) -> Option<Self> {
        let area = w.downcast_ref::<gtk::DrawingArea>()?;
        if !area.has_css_class(TERM_CSS_CLASS) {
            return None;
        }
        // SAFETY：data 里存的是 `Rc<State>`（'static）⇒ 指针有效，
        // 直到控件销毁为止（我们此刻正拿着控件的引用）。
        let ptr = unsafe { area.data::<Rc<State>>(STATE_DATA_KEY) }?;
        let state = unsafe { (*ptr.as_ptr()).clone() };
        Some(GhosttyView {
            area: area.clone(),
            state,
        })
    }

    /// 内核的当前屏幕文字（每行一段，去掉行尾空白）。
    ///
    /// ⚠️ 这是**模型**（网格里的字符），不是画出来的像素——用来做断言
    /// 和「看见提示符了吗」那种粗判。
    pub fn screen_rows(&self) -> Vec<String> {
        let mut rows = Vec::new();
        let mut term = self.state.term.borrow_mut();
        let mut render = self.state.render.borrow_mut();
        let Ok(snapshot) = term.update_render(&mut render) else {
            return rows;
        };
        let mut rows_iter = self.state.rows.borrow_mut();
        let mut cells_iter = self.state.cells.borrow_mut();
        let Ok(mut row_iter) = rows_iter.update(&snapshot) else {
            return rows;
        };
        while let Some(row) = row_iter.next() {
            let mut line = String::new();
            let Ok(mut cell_iter) = cells_iter.update(row) else {
                continue;
            };
            while let Some(cell) = cell_iter.next() {
                // ⚠️ 宽字符的尾巴格不算内容（否则中文后面会多一个空格）
                let wide = cell
                    .raw_cell()
                    .ok()
                    .and_then(|c| c.wide().ok())
                    .unwrap_or(ghostty_vt::screen::CellWide::Narrow);
                if matches!(
                    wide,
                    ghostty_vt::screen::CellWide::SpacerTail
                        | ghostty_vt::screen::CellWide::SpacerHead
                ) {
                    continue;
                }
                let g = cell.graphemes().unwrap_or_default();
                if g.is_empty() {
                    // ⚠️ 空格单元格**没有 grapheme** ⇒ 不补空格的话，
                    // 行首的缩进就整个丢了（"    marker" 变成 "marker"）。
                    line.push(' ');
                } else {
                    line.extend(g);
                }
            }
            rows.push(line.trim_end().to_string());
        }
        rows
    }

    /* ---------------- 画 ---------------- */

    fn install_draw(&self) {
        let area = self.area.clone();
        let state = self.state.clone();
        area.set_draw_func(move |area, cr, _w, _h| {
            draw_frame(area, &state, cr);
        });
    }

    /// **点一下就聚焦**（阶段 C14）。
    ///
    /// ⚠️ 为什么显式做：终端与文件面板同处一个标签（阶段 97），点了文件树
    /// 之后焦点在树上——键盘就不再进终端（这是终端的正确行为），**但用户
    /// 点回终端必须能把焦点拿回来**。GTK 的默认「点击聚焦」依赖各后端的
    /// 事件路径（Windows 上 DrawingArea 未必走默认处理），不赌它——自己
    /// 挂一个 GestureClick：按下就 grab_focus，**不吞事件**（Proceed），
    /// 以后的选区/右键等照常走。
    ///
    /// 顺带把闪烁相位重置为实心：焦点回来了，光标马上以实心出现
    /// （灭着的相位开头像「点了没反应」）。
    fn install_click_focus(&self) {
        let area = self.area.clone();
        let state = self.state.clone();
        let g = gtk::GestureClick::new();
        // 0 = 任意键（左/中/右都算「点终端」）；右键菜单不受影响——
        // 菜单由别的控制器处理，这里只负责聚焦。
        g.set_button(0);
        g.connect_pressed(move |g, _n, _x, _y| {
            // ⚠️ **左键单击清掉选区**（VTE / PuTTY 的行为）：不这样的话，
            // 拖选过一次之后选区会一直挂着，用户看着像"取消不掉"。
            //
            // ⚠️ 只清**左键**：右键要弹菜单（清掉选区会让用户正在复制的东西
            // 莫名其妙没了），中键是粘贴。
            //
            // ⚠️ GTK 的按键编号：1 = 主键（左）、2 = 次键（右）、3 = 中键。
            //
            // ⚠️ **正在拖选中就别清**：GTK 的两个手势谁先谁后不保证（实测
            // `drag-begin` 比 `click pressed` 先到）⇒ 不看这个标志的话，
            // 拖完选区会被这一下清掉 ⇒ 表现为"拖了没反应"。
            if g.current_button() == 1 && !state.sel_dragging.get() {
                clear_selection(&state);
            }
            if !area.has_focus() {
                area.grab_focus();
                state.reset_blink();
            }
        });
        self.area.add_controller(g);
    }

    /// 装**鼠标拖选**（左键按下拖动 ⇒ 选中一段文字）。
    ///
    /// ⚠️ 用 `GestureDrag` 而不是自己写手势：GTK 管命中、拖动阈值、
    /// 按键过滤（这里只吃左键）——自己写容易和点击抢焦点抢到手势。
    ///
    /// ⚠️ 拖动的回调只给**增量**（dx/dy）⇒ 自己累加出绝对位置。
    fn install_selection(&self) {
        let state = self.state.clone();
        let drag = gtk::GestureDrag::new();
        // 只用左键：右键留给菜单，中键留给粘贴
        drag.set_button(1);
        drag.connect_drag_begin({
            let state = state.clone();
            move |_g, x, y| {
                state.sel_px.set((x, y));
                state.sel_cur.set((x, y));
                let Some(cell) = cell_at(&state, x, y) else {
                    return;
                };
                // ⚠️ **锚点钉在内容上**（不是「视口第几行」）⇒ 边缘自动
                //    滚动把视口滚走时，选区的起点不会跑掉（阶段 122）。
                {
                    let mut term = state.term.borrow_mut();
                    if !term.begin_selection(cell) {
                        return;
                    }
                }
                state.sel_end.set(Some(cell));
                state.sel_dragging.set(true);
                apply_selection(&state);
                // 阶段 122：开始**边缘自动滚动**（指针停在上下边缘外就滚）。
                start_autoscroll(&state);
            }
        });
        drag.connect_drag_update({
            let state = state.clone();
            move |_g, dx, dy| {
                if !state.sel_dragging.get() {
                    return;
                }
                // ⚠️⚠️ **dx/dy 是「相对拖动起点」的总位移，不是增量**
                // （GDK 文档原文：relative to the position at the start of
                // the drag gesture）⇒ 绝对位置 = 起点 + 总位移。
                //
                // ⚠️ **千万别自己累加**（2026-11-14 修，用户报的 bug）：
                // 当成增量累加 ⇒ 每来一次更新就多加一遍**总位移** ⇒ 位置
                // 越拖越偏（拖 4 步就到第 26 格）⇒ 用户看到的现象是
                // 「拖选的范围和鼠标移动的范围不一致，鼠标稍微移动拖选的
                // 范围就很大」。
                //
                // ⚠️ 以前 `State::sel_px` 的注释就写着「内核只给增量，得自己
                // 累加」——**当年就搞反了 GTK 的语义**。
                let (bx, by) = state.sel_px.get();
                let cur = (bx + dx, by + dy);
                // ⚠️ **出界时 y 是负数 / 超过控件高度**（GTK 的手势坐标是
                //    「相对控件分配区」的，**不夹取**）⇒ 这正是「鼠标在
                //    终端上方 / 下方」的信号（阶段 122 的自动滚动靠它）。
                // ⚠️ **最新位置要记下来**：指针停在边缘外**不动**时 GTK 不再
                //    发 `drag-update` ⇒ 自动滚动定时器只能靠这个值（阶段 122）。
                state.sel_cur.set(cur);
                let Some(cell) = cell_at(&state, cur.0, cur.1) else {
                    return;
                };
                state.sel_end.set(Some(cell));
                apply_selection(&state);
            }
        });
        drag.connect_drag_end({
            let state = state.clone();
            move |_g, _dx, _dy| {
                state.sel_dragging.set(false);
                stop_autoscroll(&state);
            }
        });
        self.area.add_controller(drag);
    }

    /// 装**滚轮**（阶段 118）：往上滚 ⇒ 看**更早的内容**（回滚缓冲）。
    ///
    /// 干什么用（用户 2026-11-15）：「ghostty 下面还不能查看和选择屏幕当前
    /// 显示的内容**之前**的内容」⇒ 之前根本没有滚动的入口（VTE 是控件
    /// 自己滚的，ghostty 是自绘的 ⇒ 得自己接）。
    ///
    /// ⚠️ **滚上去之后内核不会把视口拽回底部**（新输出也不拽）⇒ 用户能
    /// 安心翻旧内容；要回到底部往下滚（或按 `Shift+PageDown`）。
    fn install_scroll(&self) {
        let area = self.area.clone();
        let state = self.state.clone();
        let ctrl = gtk::EventControllerScroll::new(
            gtk::EventControllerScrollFlags::VERTICAL | gtk::EventControllerScrollFlags::DISCRETE,
        );
        ctrl.connect_scroll(move |_c, _dx, dy| {
            // ⚠️ **dy < 0 = 往上滚**（GTK 的约定，源码 `gdkevents.c` 的
            //    `gdk_scroll_event_new_discrete`：`GDK_SCROLL_UP ⇒ delta_y = -1`）
            //    ⇒ 往上滚 = 看更早的内容 = 视口往回滚（内核的 Delta 负数）。
            let lines = if dy < 0.0 {
                -SCROLL_LINES_PER_WHEEL
            } else {
                SCROLL_LINES_PER_WHEEL
            };
            scroll_lines(&state, lines);
            glib::Propagation::Stop
        });
        area.add_controller(ctrl);
    }

    /* ---------------- 按键 ---------------- */

    fn install_keys(&self) {
        let area = self.area.clone();
        let state = self.state.clone();
        let ctrl = gtk::EventControllerKey::new();
        ctrl.connect_key_pressed(move |ctrl, keyval, _code, mods| {
            // ⚠️ **先给输入法**：预编辑中的按键必须被输入法吃掉，
            // 否则拼音会既进预编辑又发出去（屏幕上出现重复字符）。
            if let Some(im) = state.im.borrow().clone() {
                if let Some(ev) = ctrl.current_event() {
                    if im.filter_keypress(ev) {
                        return glib::Propagation::Stop;
                    }
                }
            }
            handle_key(&state, keyval, mods);
            glib::Propagation::Stop
        });
        area.add_controller(ctrl);
    }

    /* ---------------- 输入法 ---------------- */

    fn install_ime(&self) {
        let im = gtk::IMMulticontext::new();
        // ⚠️ GTK4 没有 `Widget::set_im_context` ⇒ 自己挂：
        // `set_client_widget` + 焦点进出时 focus_in/focus_out。
        im.set_client_widget(Some(&self.area));

        let state = self.state.clone();
        im.connect_commit(move |_im, text| {
            commit_text(&state, text);
        });

        let state2 = self.state.clone();
        im.connect_preedit_changed(move |im| {
            let (text, _attrs, _cursor) = im.preedit_string();
            *state2.preedit.borrow_mut() = text.to_string();
            state2.queue_draw_self();
        });

        let im2 = im.clone();
        let state3 = self.state.clone();
        self.area.connect_has_focus_notify(move |area| {
            if area.has_focus() {
                im2.focus_in();
                // 拿回焦点 ⇒ 光标实心、相位从头计（灭着的样子像没反应）。
                state3.reset_blink();
            } else {
                im2.focus_out();
            }
        });

        *self.state.im.borrow_mut() = Some(im);
    }
}

/* ---------------- 画一帧 ---------------- */

/// 画一帧：背景 → 网格 → 光标 → 预编辑。
fn draw_frame(area: &gtk::DrawingArea, state: &Rc<State>, cr: &gtk::cairo::Context) {
    // ⚠️ 计数放在**这里**（GTK 的 draw 回调）而不是 `render_to`：
    // GTK 画帧走的是 `draw_frame` ⇒ `render_to` 那是冒烟手动渲到内存
    // surface 用的另一条路（数它就数不到「屏幕真的重画了」）。
    state.renders.set(state.renders.get() + 1);
    render_frame(state, cr, area.width() as f64, area.height() as f64);
}

/// 画一帧的本体：画到**任意** cairo 目标上（宽高自己给）。
///
/// 为什么要和 `draw_frame` 分开：GTK 的 draw_func 只能画到窗口表面，
/// 冒烟要把画面渲到**内存 surface** 上做像素级断言（文字行必须落在
/// 网格行里——2026-11-08「光标跑到提示符上一行」就是这里画歪的，
/// 网格断言抓不住，只有像素抓得住）。
fn render_frame(state: &Rc<State>, cr: &gtk::cairo::Context, width: f64, height: f64) {
    // 1. 算单元格尺寸（按当前字体量），顺带记下每行共用的基线
    let font = state.font.borrow().clone();
    let (cell_w, cell_h, baseline) = measure_cell(&font);
    *state.cell.borrow_mut() = (cell_w, cell_h);
    state.baseline.set(baseline);
    if cell_w <= 0.0 || cell_h <= 0.0 {
        return;
    }

    // 2. 视口大小（按像素算行列）
    let cols = (width / cell_w).floor().max(1.0) as u16;
    let rows = (height / cell_h).floor().max(1.0) as u16;

    // 3. 尺寸变了就告诉内核（内核会重排屏幕）
    //
    // ⚠️ **必须连 pty 一起改**（`set_term_size`）——远程 ssh 靠 pty 的
    // 窗口大小知道屏幕多大 ⇒ 只改内核的话，远程会一直按旧尺寸排版。
    {
        let changed = {
            let term = state.term.borrow();
            term.column_count() != cols as i64 || term.row_count() != rows as i64
        };
        if changed {
            state.set_term_size(cols, rows);
        }
    }

    // 4. 快照 + 背景
    //
    // ⚠️ **背景色也来自快照**（内核的默认背景色）⇒ 配色方案改了背景
    //    才会真的变。之前这里用的是**写死**的深灰 ⇒ 换浅色配色方案时
    //    屏幕底色纹丝不动（只有字色变了）⇒ 用户看着像"配色没生效"。
    let mut term = state.term.borrow_mut();
    let mut render = state.render.borrow_mut();
    let Ok(snapshot) = term.update_render(&mut render) else {
        // 拿不到快照 ⇒ 至少把背景涂掉（否则残留上一帧的鬼影）。
        paint_bg(cr, &default_bg(), width, height);
        return;
    };
    let Ok(defaults) = snapshot.colors() else {
        paint_bg(cr, &default_bg(), width, height);
        return;
    };
    let fg_default = (
        defaults.foreground.r as f64 / 255.0,
        defaults.foreground.g as f64 / 255.0,
        defaults.foreground.b as f64 / 255.0,
    );
    let bg_default = (
        defaults.background.r as f64 / 255.0,
        defaults.background.g as f64 / 255.0,
        defaults.background.b as f64 / 255.0,
    );
    paint_bg(cr, &bg_default, width, height);

    // 5. 网格
    let mut cursor_pos: Option<(f64, f64)> = None;
    let mut rows_iter = state.rows.borrow_mut();
    let mut cells_iter = state.cells.borrow_mut();
    let Ok(mut row_iter) = rows_iter.update(&snapshot) else {
        return;
    };
    while let Some(row) = row_iter.next() {
        let vy = row.viewport_y().unwrap_or(-1);
        if vy < 0 || vy as f64 >= rows as f64 {
            continue;
        }
        let y = vy as f64 * cell_h;
        let Ok(mut cell_iter) = cells_iter.update(row) else {
            continue;
        };
        let mut col = 0u16;
        let mut run = Run::default();
        while let Some(cell) = cell_iter.next() {
            // ⚠️ **宽字符（中文）的尾巴格不能画、也不占列**——
            // 画了会多出一个空格，位置就全歪了。
            let wide = cell
                .raw_cell()
                .ok()
                .and_then(|c| c.wide().ok())
                .unwrap_or(ghostty_vt::screen::CellWide::Narrow);
            if matches!(
                wide,
                ghostty_vt::screen::CellWide::SpacerTail
                    | ghostty_vt::screen::CellWide::SpacerHead
            ) {
                continue;
            }
            let cell_width = if wide == ghostty_vt::screen::CellWide::Wide {
                2
            } else {
                1
            };
            let fg = cell.fg_color().ok().flatten();
            let bg = cell.bg_color().ok().flatten();
            let selected = cell.is_selected().unwrap_or(false);
            let style = cell.style().ok();
            let bold = style.map(|s| s.bold).unwrap_or(false);
            let underline = style.map(|s| s.underline != ghostty_vt::style::Underline::None)
                .unwrap_or(false);
            let text: String = cell.graphemes().unwrap_or_default().iter().collect();

            // 样式变了 ⇒ 先把上一段画掉
            if run.cols > 0
                && (run.fg != fg
                    || run.bg != bg
                    || run.bold != bold
                    || run.underline != underline
                    || run.selected != selected)
            {
                draw_run(
                    state,
                    cr,
                    &run,
                    col as f64 * cell_w - run.cols as f64 * cell_w,
                    y,
                    cell_w,
                    cell_h,
                    fg_default,
                    bg_default,
                );
                run = Run::default();
            }
            run.fg = fg;
            run.bg = bg;
            run.bold = bold;
            run.underline = underline;
            run.selected = selected;
            // ⚠️ **汉字段要单独一种字体**（阶段 217）：西文等宽字体没有
            //   汉字字形 ⇒ 这一段改用「汉字字体」画（见 draw_text）。
            let cjk = crate::termview::text_needs_cjk(&text);
            run.push(&text, cell_width, cjk);
            col += cell_width;
        }
        if run.cols > 0 {
            draw_run(
                state,
                cr,
                &run,
                (col - run.cols) as f64 * cell_w,
                y,
                cell_w,
                cell_h,
                fg_default,
                bg_default,
            );
        }
    }

    // 6. 光标
    if let Ok(cursor) = snapshot.cursor() {
        if cursor.visible {
            // 内核说该不该闪（DECSCUSR / DECSET 12 的结果）⇒ 记下来给
            // 闪烁定时器用（定时器不借内核，见 `reset_blink`）。
            state.kernel_blink.set(cursor.blinking);
            if let Some(vp) = cursor.viewport {
                let x = vp.x as f64 * cell_w;
                let y = vp.y as f64 * cell_h;
                cursor_pos = Some((x, y));
                if state.cursor_on.get() {
                    // ⚠️ **没有焦点 ⇒ 画空心块**（VTE 同款）：终端与文件面板
                    //    同处一个标签，点了面板焦点就过去——键盘不再进终端。
                    //    这时如果还画**实心**块，看上去就像「终端死了」
                    //    （用户 2026-11-09 报的正是这个观感）；空心 = 一眼
                    //    看出「键盘不在这，点一下终端再敲」。
                    let focused = state.area.upgrade().map(|a| a.has_focus()).unwrap_or(true);
                    let style = if focused {
                        cursor.visual_style
                    } else {
                        ghostty_vt::render::CursorVisualStyle::BlockHollow
                    };
                    draw_cursor(
                        cr,
                        x,
                        y,
                        cell_w,
                        cell_h,
                        style,
                        &defaults.cursor,
                        fg_default,
                        bg_default,
                    );
                }
            }
        }
    }

    // 7. 预编辑（输入法还没上屏的拼音，画在光标处）
    let preedit = state.preedit.borrow().clone();
    if !preedit.is_empty() {
        let (x, y) = cursor_pos.unwrap_or((0.0, 0.0));
        // ⚠️ 预编辑是**输入法还没上屏的拼音** ⇒ 西文 ⇒ 用西文那套字体，
        //   也不拉伸（`grid_w = 0` ⇒ 不动它的宽度）。
        draw_text(
            state,
            cr,
            &preedit,
            x,
            y,
            0.0,
            fg_default,
            false,
            true,
            false,
        );
    }
}

/// 画一段（样式相同的一串单元格）。
#[allow(clippy::too_many_arguments)]
fn draw_run(
    state: &Rc<State>,
    cr: &gtk::cairo::Context,
    run: &Run,
    x: f64,
    y: f64,
    cell_w: f64,
    cell_h: f64,
    fg_default: (f64, f64, f64),
    bg_default: (f64, f64, f64),
) {
    // 背景色
    if let Some(bg) = run.bg {
        cr.set_source_rgb(bg.r as f64 / 255.0, bg.g as f64 / 255.0, bg.b as f64 / 255.0);
        cr.rectangle(x, y, run.cols as f64 * cell_w, cell_h);
        cr.fill();
    }
    if run.selected {
        // 选区：底色画成前景色（反白），和 VTE 的观感一致
        cr.set_source_rgb(fg_default.0, fg_default.1, fg_default.2);
        cr.rectangle(x, y, run.cols as f64 * cell_w, cell_h);
        cr.fill();
    }
    if run.text().trim().is_empty() {
        return;
    }
    // ⚠️⚠️ **选中时文字也要反色**（用背景色）——只反底色是不够的！
    //
    // 以前只反底色 ⇒ 默认色的文字就是「**白底白字**」⇒ **选中的内容
    // 根本看不见**（2026-11-14 用户问「选中的部分应该变色」时用像素探针
    // 查出来的：选中区域的颜色**只有一种**（255,255,255））。
    //
    // ⇒ 真反白（VTE 同款）：底色 ← 前景色，文字 ← 背景色。
    let fg = if run.selected {
        RgbColor {
            r: (bg_default.0 * 255.0) as u8,
            g: (bg_default.1 * 255.0) as u8,
            b: (bg_default.2 * 255.0) as u8,
        }
    } else {
        run.fg.unwrap_or(RgbColor {
            r: (fg_default.0 * 255.0) as u8,
            g: (fg_default.1 * 255.0) as u8,
            b: (fg_default.2 * 255.0) as u8,
        })
    };
    let color = (fg.r as f64 / 255.0, fg.g as f64 / 255.0, fg.b as f64 / 255.0);
    // ⚠️ **按段画**：空格段也要往前挪（否则行首缩进会丢）。
    let mut seg_x = x;
    for seg in &run.segs {
        if !seg.text.is_empty() {
            draw_text(
                state,
                cr,
                &seg.text,
                seg_x,
                y,
                // 这段在网格里占的宽度 ⇒ 汉字段要**正好填满**它（见 draw_text）
                seg.cols as f64 * cell_w,
                color,
                run.bold,
                run.underline,
                seg.cjk,
            );
        }
        seg_x += seg.cols as f64 * cell_w;
    }
}

/// 画一串文字（pango 排版 + pangocairo 落笔）。
///
/// ⚠️ `cjk` = 这一段是不是**汉字**（⇒ 用「汉字字体」画，阶段 217）。
/// ⚠️ `grid_w` = 这一段在网格里占的宽度（像素）⇒ 汉字段会被**横向拉满**。
#[allow(clippy::too_many_arguments)]
fn draw_text(
    state: &Rc<State>,
    cr: &gtk::cairo::Context,
    text: &str,
    x: f64,
    y: f64,
    grid_w: f64,
    color: (f64, f64, f64),
    bold: bool,
    underline: bool,
    cjk: bool,
) {
    let ctx = pangocairo::context();
    let layout = gtk::pango::Layout::new(ctx);
    // ⚠️ **汉字段用「汉字字体」画**（阶段 217）：西文等宽字体（Consolas
    //   之类）**没有汉字字形** ⇒ 用它画 ⇒ 方框 / 直接看不见。
    let desc = if cjk {
        state.cjk_font.borrow().clone()
    } else {
        state.font.borrow().clone()
    };
    layout.set_font_description(Some(&desc));
    layout.set_text(text);
    // 粗体 / 下划线：pango 的属性
    if bold || underline {
        let mut attrs = gtk::pango::AttrList::new();
        if bold {
            attrs.insert(gtk::pango::AttrInt::new_weight(gtk::pango::Weight::Bold));
        }
        if underline {
            attrs.insert(gtk::pango::AttrInt::new_underline(gtk::pango::Underline::Single));
        }
        layout.set_attributes(Some(&attrs));
    }
    // ⚠️ **横向拉伸**（阶段 217）：汉字段要**正好填满**它在网格里那几格。
    //
    // 原因：中文字体的字宽是 **1em**，而西文等宽字体的格子只有 **0.5em**
    // 左右 ⇒ 不拉的话**每个汉字都比它的格子窄** ⇒ 一行汉字下来，文字比
    // 光标短一大截（远端画的表格对不齐）。
    //
    // ⇒ 只在**汉字段**上拉（西文那套本来就是等宽的，天然对齐 ⇒ 不动）。
    let natural_w = layout.pixel_size().0 as f64;
    let scale = if cjk && natural_w > 0.0 && grid_w > 0.0 {
        grid_w / natural_w
    } else {
        1.0
    };
    cr.save();
    let mut draw_x = x;
    if (scale - 1.0).abs() > 0.001 {
        // ⚠️ **只缩放 x**（y 不动）：字高保持在字体的自然高度 ⇒ 不会顶到
        //   上一行 / 下一行（上下都留白）。
        cr.translate(x, 0.0);
        cr.scale(scale, 1.0);
        draw_x = 0.0;
    }
    unsafe { pangocairo::update_layout(cr, &layout) };
    cr.set_source_rgb(color.0, color.1, color.2);
    // ⚠️ pangocairo 的当前点是排版框的**左上角**，不是基线——基线在框内
    // 顶部往下 `layout.baseline()` 处。所以排版框顶部要放在
    // `行基线 - 本段 layout 的 baseline`：
    //   · 纯 ASCII：本段 baseline == 主字体基线 ⇒ 框顶正好 = 行顶；
    //   · 混进更高大的回退字体（中文）：框顶上移一点，**基线不动**——
    //     一行一条基线，这正是终端该有的对齐（VTE / ghostty 同款）。
    // 以前这里写死 `y + cell_h * 0.8`：把当前点当基线用 ⇒ 框顶被压到
    // 行顶往下 0.8 格，基线掉到 ≈ 行顶 + 1.4 格 ⇒ 每行文字整体低一行，
    // 视觉上像「光标跑到了上一行」（用户 2026-11-08 报的现象；网格与
    // 光标都是对的，只有字画歪了）。
    let line_baseline = layout.baseline() as f64 / f64::from(gtk::pango::SCALE);
    cr.move_to(draw_x, y + state.baseline.get() - line_baseline);
    unsafe { pangocairo::show_layout(cr, &layout) };
    cr.restore();
}

/// 画光标（按内核给的形状：块 / 竖条 / 下划线——DECSCUSR 1~6）。
///
/// ⚠️ 闪烁的开关在 `cursor_on` 相位（`render_frame` 判过才走到这里）；
/// 这里只管**形状**。
fn draw_cursor(
    cr: &gtk::cairo::Context,
    x: f64,
    y: f64,
    cell_w: f64,
    cell_h: f64,
    style: CursorVisualStyle,
    cursor_color: &Option<RgbColor>,
    fg_default: (f64, f64, f64),
    bg_default: (f64, f64, f64),
) {
    let color = cursor_color.unwrap_or(RgbColor {
        r: (fg_default.0 * 255.0) as u8,
        g: (fg_default.1 * 255.0) as u8,
        b: (fg_default.2 * 255.0) as u8,
    });
    cr.set_source_rgb(color.r as f64 / 255.0, color.g as f64 / 255.0, color.b as f64 / 255.0);
    // 条形/下划线的厚度：格子的 1/5，最少 2px（再细就看不清了）
    let thickness = (cell_h / 5.0).max(2.0);
    match style {
        // 竖条：贴格子左缘（宽字符的格也只在起点画一条）
        CursorVisualStyle::Bar => {
            let w = (cell_w / 5.0).max(2.0);
            cr.rectangle(x, y, w, cell_h);
            cr.fill();
        }
        // 下划线：贴格子下缘
        CursorVisualStyle::Underline => {
            cr.rectangle(x, y + cell_h - thickness, cell_w, thickness);
            cr.fill();
        }
        // 块状：实心一格
        CursorVisualStyle::Block => {
            cr.rectangle(x, y, cell_w, cell_h);
            cr.fill();
        }
        // 空心块：描边不填充（内核在要求"稳态但空心"等场合给出）
        CursorVisualStyle::BlockHollow => {
            cr.set_line_width(1.0);
            cr.rectangle(x + 0.5, y + 0.5, cell_w - 1.0, cell_h - 1.0);
            cr.stroke();
        }
        // 内核以后加形状 ⇒ 按块画兜底（枚举标了 non_exhaustive）
        _ => {
            cr.rectangle(x, y, cell_w, cell_h);
            cr.fill();
        }
    }
    let _ = bg_default;
}

/// 量一个单元格有多大（像素），顺带量出**主字体的基线**。
///
/// ⚠️ **`pixel_size()` 给的是逻辑像素**（2026-11-14 实测：`GDK_SCALE=1` 与
/// `GDK_SCALE=2` 都是 8）⇒ 它跟 cairo 的绘制坐标、GTK 的事件坐标**同一
/// 套** ⇒ 画的位置与命中的位置自洽。
/// ⚠️ **别把它当设备像素**（我一度以为缩放时会翻倍 ⇒ 白改了一版；
/// 实测 `pixel_size() == size() / PANGO_SCALE`）。
fn measure_cell(font: &gtk::pango::FontDescription) -> (f64, f64, f64) {
    let ctx = pangocairo::context();
    let layout = gtk::pango::Layout::new(ctx);
    layout.set_font_description(Some(font));
    layout.set_text("M");
    let (w, _) = layout.pixel_size();
    let baseline = layout.baseline() as f64 / f64::from(gtk::pango::SCALE);
    layout.set_text("M\nM");
    let (_, h2) = layout.pixel_size();
    (w as f64, (h2 / 2).max(1) as f64, baseline.max(1.0))
}

/// 兜底的背景色（内核没给颜色时用）。
///
/// ⚠️ **只是兜底**：正常路径的背景色来自内核快照（跟着配色方案走）。
fn default_bg() -> (f64, f64, f64) {
    (0.10, 0.10, 0.12)
}

/// 铺满背景。
fn paint_bg(cr: &gtk::cairo::Context, rgb: &(f64, f64, f64), width: f64, height: f64) {
    cr.set_source_rgb(rgb.0, rgb.1, rgb.2);
    cr.rectangle(0.0, 0.0, width, height);
    cr.fill();
}

/* ---------------- 选区 ---------------- */

/// 像素坐标 ⇒ 单元格（`(列, 行)`，**视口坐标**）。
///
/// ⚠️ 格子大小用**上一次绘制时量出来的**（`state.cell`）——绘制时量过
/// 一次就存着，拖动时直接用（拖动事件很密，别每次都去问 Pango 量一遍）。
/// 万一还没绘制过（`cell` 是 0）⇒ 当场量一次。
fn cell_at(state: &Rc<State>, x: f64, y: f64) -> Option<(u16, u16)> {
    let (mut cw, mut ch) = *state.cell.borrow();
    if cw <= 0.0 || ch <= 0.0 {
        let font = state.font.borrow().clone();
        let (w, h, _) = measure_cell(&font);
        cw = w;
        ch = h;
    }
    if cw <= 0.0 || ch <= 0.0 {
        return None;
    }
    let (cols, rows) = {
        let t = state.term.borrow();
        (t.column_count().max(1) as usize, t.row_count().max(1) as usize)
    };
    let cx = (x / cw).floor().max(0.0) as usize;
    let cy = (y / ch).floor().max(0.0) as usize;
    // ⚠️ 拖到终端**外面**（比如右边留白、下边）⇒ 不选（返回 None）
    if cx >= cols || cy >= rows {
        return None;
    }
    Some((cx as u16, cy as u16))
}

/// `cell_at` 的**夹取**版本：越界时夹到边界（**不**返回 None）。
///
/// ⚠️ 只给「边缘自动滚动」用：指针在控件外时，普通 `cell_at` 返回 None
///    （「拖到终端外面不选」的旧规矩）⇒ 选区就没法扩大了。
fn cell_at_clamped(state: &Rc<State>, x: f64, y: f64) -> Option<(u16, u16)> {
    let (mut cw, mut ch) = *state.cell.borrow();
    if cw <= 0.0 || ch <= 0.0 {
        let font = state.font.borrow().clone();
        let (w, h, _) = measure_cell(&font);
        cw = w;
        ch = h;
    }
    if cw <= 0.0 || ch <= 0.0 {
        return None;
    }
    let (cols, rows) = {
        let t = state.term.borrow();
        (t.column_count().max(1) as usize, t.row_count().max(1) as usize)
    };
    let cx = (x / cw).floor().max(0.0) as usize;
    let cy = (y / ch).floor().max(0.0) as usize;
    Some((cx.min(cols - 1) as u16, cy.min(rows - 1) as u16))
}

/// 把当前端点交给内核（起点用**追踪锚点**，内核那边会自己排顺序、
/// 反向拖也行）。
///
/// ⚠️ 起点不在我们这儿：锚点钉在**内容**上（`begin_selection`）⇒ 视口
///    被自动滚动滚走时，选区起点不跑。
fn apply_selection(state: &Rc<State>) {
    let Some(end) = state.sel_end.get() else {
        return;
    };
    {
        let mut term = state.term.borrow_mut();
        let _ = term.set_selection_end(end);
    }
    // 选区变了 ⇒ 重画（高亮是内核给的 `is_selected` ⇒ 画的时候自动反白）
    state.queue_draw_self();
}

/// 清掉选区（单击别处时用）。
fn clear_selection(state: &Rc<State>) {
    state.sel_end.set(None);
    {
        let mut term = state.term.borrow_mut();
        term.clear_selection();
    }
    state.queue_draw_self();
}

/* ---------------- 拖选时的边缘自动滚动（阶段 122） ---------------- */

/// 自动滚动的节拍（毫秒）。
///
/// ⚠️ ghostty 自己是 15ms；我们 40ms ⇒ 慢一点 ⇒ **一次滚一行**看着更稳
///    （太快会让人眼花，而且每滚一行都要重算一次选区）。
const AUTOSCROLL_INTERVAL_MS: u64 = 40;

/// 边缘的**缓冲带**（像素）：指针离控件边缘这么近就算「出界了」。
///
/// ⚠️ **取 0**：只在指针**真的跑到控件外面**（y < 0 或 y > 控件高度）时
///    才自动滚动。
///    ⚠️ **别学 ghostty 用 1px 缓冲**：ghostty 的 surface 上面有内边距，
///    1px 缓冲是为了「贴着第一行也能滚」；而我们的控件**就是网格本身**
///    ⇒ 1px 缓冲会把「指针落在第一行上」误判成「出界」⇒ 一按下就滚
///    （2026-11-15 实测踩过：指针明明在第一行，屏幕却自己往上滚，
///    选区被撑成好几行）。
const AUTOSCROLL_EDGE_PX: f64 = 0.0;

/// 拖选时：指针停在**上下边缘外** ⇒ 屏幕持续滚动（阶段 122）。
///
/// 干什么用（用户 2026-11-15）：「libvte 中，如果选中文字，然后鼠标一直向上
/// 或者向下，屏幕会跟着滚动，选择范围会一直扩大。但 ghostty 中还不行」。
///
/// ⚠️ **为什么必须有定时器**：指针停在边缘外**不动**时，GTK 不再发
///    `drag-update` ⇒ 只靠拖动回调没法「一直滚」⇒ 得自己按节拍滚。
///
/// ⚠️ **指针位置从哪来**：用拖动回调记下的**最后一次位置**
///    （`State::sel_cur`）。GTK 的手势坐标是「相对控件分配区」的、
///    **不夹取** ⇒ 指针出界时 y 就是负数 / 超过控件高度 ⇒ 正好当
///    「出界了」的信号。
///    ⚠️ 指针停住不动时不会再有 `drag-update` ⇒ 但**最后那个位置已经
///    是出界的位置**了 ⇒ 照样能滚（这正是要的）。
///
/// ⚠️ **滚动后要重算选区端点**：视口一动 ⇒ 同一个指针位置对应**不同的行**
///    ⇒ 选区端点跟着走 ⇒ **选择范围持续扩大**（用户要的正是这个）。
///
/// ⚠️ 方向：`scroll_lines` 的**负数＝往回看**（更早的内容）⇒ 指针在**上方**
///    ⇒ 往回看；指针在**下方** ⇒ 往下看。
fn start_autoscroll(state: &Rc<State>) {
    stop_autoscroll(state);
    // ⚠️ 定时器闭包只抓**弱引用**：强引用会把 State 吊住（控件销毁了定时器
    //    还在跑）⇒ 照 `reset_blink` 的规矩来。
    let weak = Rc::downgrade(state);
    let id = glib::timeout_add_local(
        std::time::Duration::from_millis(AUTOSCROLL_INTERVAL_MS),
        move || {
            let Some(s) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            if !s.sel_dragging.get() {
                return glib::ControlFlow::Break;
            }
            // 控件没了（标签关了）⇒ 收摊。
            let Some(area) = s.area.upgrade() else {
                return glib::ControlFlow::Break;
            };
            let (x, y) = s.sel_cur.get();
            let h = area.height() as f64;
            let step = if y < AUTOSCROLL_EDGE_PX {
                -1 // 指针在**上方** ⇒ 往回看（更早的内容）
            } else if y > h + AUTOSCROLL_EDGE_PX {
                1 // 指针在**下方** ⇒ 往下看
            } else {
                0
            };
            if step != 0 {
                scroll_lines(&s, step);
                // ⚠️ **指针在控件外** ⇒ `cell_at` 会返回 None（那是「拖到
                //    终端外面不选」的旧规矩）⇒ 这里要用**夹取**版本 ⇒ 选到
                //    边缘那一行 ⇒ **选区跟着扩大**。
                if let Some(cell) = cell_at_clamped(&s, x, y) {
                    s.sel_end.set(Some(cell));
                    apply_selection(&s);
                }
            }
            glib::ControlFlow::Continue
        },
    );
    *state.sel_timer.borrow_mut() = Some(id);
}

/// 停掉自动滚动（拖选结束）。
fn stop_autoscroll(state: &Rc<State>) {
    if let Some(id) = state.sel_timer.borrow_mut().take() {
        id.remove();
    }
}

/* ---------------- 视口滚动 ---------------- */

/// 滚动视口（`lines` **负数往回看**＝看更早的内容）。
///
/// ⚠️ **重画是必须的**：视口一动 ⇒ 画出来的是不同的行（历史）⇒ 不重画
/// 用户看着像"滚了没反应"。
fn scroll_lines(state: &Rc<State>, lines: i64) {
    if lines == 0 {
        return;
    }
    {
        let mut term = state.term.borrow_mut();
        term.scroll_viewport(lines);
    }
    state.queue_draw_self();
}

/// 滚动键 ⇒ 滚几行（`None` = 不是滚动键 ⇒ 交给终端）。
///
/// ⚠️ **跟 VTE 的默认键位对齐**（VTE 那边是控件自己处理的）：
/// - `Shift+PageUp` / `Shift+PageDown` ⇒ 翻**一屏**；
/// - `Ctrl+Shift+Up` / `Ctrl+Shift+Down` ⇒ 翻**一行**。
///
/// ⚠️ 这些键**不发**给远端（VTE 也是自己吃掉）⇒ 远端程序（less / vim）
/// 收不到 `Shift+PageUp`。
fn scroll_key_lines(state: &Rc<State>, keyval: gdk::Key, mods: gdk::ModifierType) -> Option<i64> {
    if !mods.contains(gdk::ModifierType::SHIFT_MASK) {
        return None;
    }
    let ctrl = mods.contains(gdk::ModifierType::CONTROL_MASK);
    // 一屏 = 视口高度（至少 1 行）。
    let page = state.term.borrow().row_count().max(1);
    match keyval {
        gdk::Key::Page_Up | gdk::Key::KP_Page_Up => Some(-page),
        gdk::Key::Page_Down | gdk::Key::KP_Page_Down => Some(page),
        gdk::Key::Up | gdk::Key::KP_Up if ctrl => Some(-1),
        gdk::Key::Down | gdk::Key::KP_Down if ctrl => Some(1),
        _ => None,
    }
}

/* ---------------- 按键处理 ---------------- */

/// 输入法的 commit ⇒ 按 UTF-8 字节发出去。
fn commit_text(state: &Rc<State>, text: &str) {
    // 敲键了 ⇒ 光标马上实心、相位从头计（见 `reset_blink`）。
    state.reset_blink();
    let bytes = state.term.borrow_mut().encode_key(
        KeyAction::Press,
        KeyCode::Unidentified,
        KeyMods::empty(),
        Some(text),
    );
    state.emit(&bytes);
}

/// 一个按键 ⇒ 该发给终端什么。
fn handle_key(state: &Rc<State>, keyval: gdk::Key, mods: gdk::ModifierType) {
    // 敲键了 ⇒ 光标马上实心、相位从头计（见 `reset_blink`）。
    state.reset_blink();
    // ⚠️ **滚动键自己吃掉**（VTE 同款）：`Shift+PageUp` 等不该发给远端。
    if let Some(lines) = scroll_key_lines(state, keyval, mods) {
        scroll_lines(state, lines);
        return;
    }
    let Some(code) = keycode_from_gdk(keyval) else {
        return;
    };
    let key_mods = mods_from_gdk(mods);
    // 文本：可打印字符才带（控制键不带）。
    // ⚠️ **别滤掉空格**：空格键也要打出 " "（VTE 就是这么做的）——
    // 滤掉的话编码器只能靠逻辑键推，有些布局下会推不出来。
    //
    // ⚠️ **Shift 单独按时把字母转成大写**（阶段 C8）：ghostty 的编码器
    // **「传了 text 就以 text 为准」**（SHIFT 不会自己把 a 改成 A）⇒
    // 后端给的 keyval 若没带 shift（大写化由后端决定，有的后端/输入法
    // 给的是小写），大写就打不出来。
    // ⚠️ **带 Ctrl/Alt 时不转**：Ctrl+Shift+C 是**控制键**，不是字母 C。
    let shift_only = mods.contains(gdk::ModifierType::SHIFT_MASK)
        && !mods.contains(gdk::ModifierType::CONTROL_MASK)
        && !mods.contains(gdk::ModifierType::ALT_MASK);
    let text = keyval
        .to_unicode()
        .filter(|c| !c.is_control())
        .map(|c| {
            if shift_only {
                c.to_uppercase().to_string()
            } else {
                c.to_string()
            }
        });
    let bytes = state
        .term
        .borrow_mut()
        .encode_key(KeyAction::Press, code, key_mods, text.as_deref());
    state.emit(&bytes);
}

/// GTK 的修饰键 ⇒ ghostty 的修饰键。
fn mods_from_gdk(mods: gdk::ModifierType) -> KeyMods {
    let mut m = KeyMods::empty();
    if mods.contains(gdk::ModifierType::SHIFT_MASK) {
        m |= KeyMods::SHIFT;
    }
    if mods.contains(gdk::ModifierType::CONTROL_MASK) {
        m |= KeyMods::CTRL;
    }
    if mods.contains(gdk::ModifierType::ALT_MASK) {
        m |= KeyMods::ALT;
    }
    if mods.contains(gdk::ModifierType::SUPER_MASK) {
        m |= KeyMods::SUPER;
    }
    m
}

/// GTK 的键值 ⇒ ghostty 的逻辑键。
///
/// ⚠️ **拿不到就返回 None**（不认识就不发字节）——宁可少发一个键，
/// 也不能发错一个键（发错了会打乱用户的命令行）。
fn keycode_from_gdk(key: gdk::Key) -> Option<KeyCode> {
    use gdk::Key as K;
    Some(match key {
        K::Return | K::KP_Enter => KeyCode::Enter,
        K::Tab | K::KP_Tab => KeyCode::Tab,
        K::BackSpace => KeyCode::Backspace,
        K::Escape => KeyCode::Escape,
        K::space => KeyCode::Space,
        K::Delete | K::KP_Delete => KeyCode::Delete,
        K::Insert | K::KP_Insert => KeyCode::Insert,
        K::Home | K::KP_Home => KeyCode::Home,
        K::End | K::KP_End => KeyCode::End,
        K::Page_Up | K::KP_Page_Up => KeyCode::PageUp,
        K::Page_Down | K::KP_Page_Down => KeyCode::PageDown,
        K::Up | K::KP_Up => KeyCode::ArrowUp,
        K::Down | K::KP_Down => KeyCode::ArrowDown,
        K::Left | K::KP_Left => KeyCode::ArrowLeft,
        K::Right | K::KP_Right => KeyCode::ArrowRight,
        K::F1 => KeyCode::F1,
        K::F2 => KeyCode::F2,
        K::F3 => KeyCode::F3,
        K::F4 => KeyCode::F4,
        K::F5 => KeyCode::F5,
        K::F6 => KeyCode::F6,
        K::F7 => KeyCode::F7,
        K::F8 => KeyCode::F8,
        K::F9 => KeyCode::F9,
        K::F10 => KeyCode::F10,
        K::F11 => KeyCode::F11,
        K::F12 => KeyCode::F12,
        _ => {
            // 字母与数字
            let name = key.name().unwrap_or_default().to_string();
            if let Some(c) = name.chars().next() {
                if c.is_ascii_alphabetic() {
                    return Some(match c {
                        'a' => KeyCode::A,
                        'b' => KeyCode::B,
                        'c' => KeyCode::C,
                        'd' => KeyCode::D,
                        'e' => KeyCode::E,
                        'f' => KeyCode::F,
                        'g' => KeyCode::G,
                        'h' => KeyCode::H,
                        'i' => KeyCode::I,
                        'j' => KeyCode::J,
                        'k' => KeyCode::K,
                        'l' => KeyCode::L,
                        'm' => KeyCode::M,
                        'n' => KeyCode::N,
                        'o' => KeyCode::O,
                        'p' => KeyCode::P,
                        'q' => KeyCode::Q,
                        'r' => KeyCode::R,
                        's' => KeyCode::S,
                        't' => KeyCode::T,
                        'u' => KeyCode::U,
                        'v' => KeyCode::V,
                        'w' => KeyCode::W,
                        'x' => KeyCode::X,
                        'y' => KeyCode::Y,
                        'z' => KeyCode::Z,
                        _ => return None,
                    });
                }
                if c.is_ascii_digit() {
                    return Some(match c {
                        '0' => KeyCode::Digit0,
                        '1' => KeyCode::Digit1,
                        '2' => KeyCode::Digit2,
                        '3' => KeyCode::Digit3,
                        '4' => KeyCode::Digit4,
                        '5' => KeyCode::Digit5,
                        '6' => KeyCode::Digit6,
                        '7' => KeyCode::Digit7,
                        '8' => KeyCode::Digit8,
                        '9' => KeyCode::Digit9,
                        _ => return None,
                    });
                }
            }
            return None;
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 字母键映射到逻辑键() {
        assert_eq!(keycode_from_gdk(gdk::Key::a), Some(KeyCode::A));
        assert_eq!(keycode_from_gdk(gdk::Key::z), Some(KeyCode::Z));
        assert_eq!(keycode_from_gdk(gdk::Key::m), Some(KeyCode::M));
    }

    #[test]
    fn 数字键映射到数字键() {
        assert_eq!(keycode_from_gdk(gdk::Key::_0), Some(KeyCode::Digit0));
        assert_eq!(keycode_from_gdk(gdk::Key::_9), Some(KeyCode::Digit9));
    }

    #[test]
    fn 控制键映射到控制键() {
        assert_eq!(keycode_from_gdk(gdk::Key::Return), Some(KeyCode::Enter));
        assert_eq!(keycode_from_gdk(gdk::Key::Tab), Some(KeyCode::Tab));
        assert_eq!(keycode_from_gdk(gdk::Key::BackSpace), Some(KeyCode::Backspace));
        assert_eq!(keycode_from_gdk(gdk::Key::Escape), Some(KeyCode::Escape));
    }

    #[test]
    fn 方向键映射到方向键() {
        assert_eq!(keycode_from_gdk(gdk::Key::Up), Some(KeyCode::ArrowUp));
        assert_eq!(keycode_from_gdk(gdk::Key::Down), Some(KeyCode::ArrowDown));
        assert_eq!(keycode_from_gdk(gdk::Key::Left), Some(KeyCode::ArrowLeft));
        assert_eq!(keycode_from_gdk(gdk::Key::Right), Some(KeyCode::ArrowRight));
    }

    #[test]
    fn 不认识的键不发字节() {
        // 超级键、单独的修饰键 ⇒ 没有对应的逻辑键 ⇒ 不发。
        assert_eq!(keycode_from_gdk(gdk::Key::Super_L), None);
        assert_eq!(keycode_from_gdk(gdk::Key::Shift_L), None);
    }

    #[test]
    fn 修饰键映射() {
        let m = mods_from_gdk(gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::SHIFT_MASK);
        assert!(m.contains(KeyMods::CTRL));
        assert!(m.contains(KeyMods::SHIFT));
        assert!(!m.contains(KeyMods::ALT));
        assert!(!m.contains(KeyMods::SUPER));
    }

    #[test]
    fn 空格段也要占列() {
        // 行首 4 个空格 + marker ⇒ 画的时候 x 要往后挪 4 格。
        // ⚠️ 网格里**一个格子一个 grapheme** ⇒ marker 是 6 个格子。
        let mut run = Run::default();
        for _ in 0..4 {
            run.push("", 1, false);
        }
        for c in "marker".chars() {
            run.push(&c.to_string(), 1, false);
        }
        assert_eq!(run.cols, 10);
        assert_eq!(run.text(), "    marker");
        assert_eq!(run.segs.len(), 2);
        assert_eq!(run.segs[0].text, "");
        assert_eq!(run.segs[0].cols, 4);
        assert_eq!(run.segs[1].text, "marker");
        assert_eq!(run.segs[1].cols, 6);
    }

    /// 阶段 217：**汉字段与西文段必须分开**（否则汉字只能用西文字体画
    /// ⇒ 方框 / 看不见）。
    #[test]
    fn 汉字段与西文段分开() {
        let mut run = Run::default();
        run.push("A", 1, false);
        run.push("中", 2, true); // 宽字符占 2 列
        run.push("B", 1, false);
        assert_eq!(run.cols, 4);
        assert_eq!(run.segs.len(), 3, "西文/汉字/西文 ⇒ 三段");
        assert!(!run.segs[0].cjk);
        assert!(run.segs[1].cjk, "汉字那一段必须标成汉字段");
        assert_eq!(run.segs[1].text, "中");
        assert_eq!(run.segs[1].cols, 2);
        assert!(!run.segs[2].cjk);
    }

    /// 阶段 217：**连续的汉字合成一段**（省 layout），
    /// 但**不与西文合并**。
    #[test]
    fn 连续汉字合成一段() {
        let mut run = Run::default();
        run.push("中", 2, true);
        run.push("文", 2, true);
        run.push("x", 1, false);
        assert_eq!(run.segs.len(), 2);
        assert_eq!(run.segs[0].text, "中文");
        assert_eq!(run.segs[0].cols, 4);
        assert!(run.segs[0].cjk);
        assert_eq!(run.segs[1].text, "x");
        assert!(!run.segs[1].cjk);
    }
}
