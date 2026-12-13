//! 终端后端抽象（跨平台版 阶段 C1，阶段 C4 起接上 ghostty 后端）。
//!
//! ## 为什么要有这一层
//!
//! VTE（libvte 2.91）**只有 Linux 有**。要把 PuTTYPlus 搬到 Windows，
//! 终端这一层必须能换成别的引擎（跨平台版计划里是 libghostty-vt）。
//!
//! ## 为什么用**枚举**而不是 trait object
//!
//! `vte::Terminal` 是**具体类型**。枚举能单态化（零动态派发），
//! 而且**编译期就会把每个后端都检查一遍**——加了新后端却忘了实现某个
//! 方法 ⇒ 编译不过，而不是运行到一半才炸。
//!
//! ## 约定
//!
//! - 应用层（`term.rs` / `tabs.rs` / `panel/` / `main.rs`）**不许**出现
//!   `vte::` 字样；VTE 特有的东西（HTML 导出、正则搜索、信号名）全关在
//!   后端里。
//! - 跨后端语义**统一**的接口放在这一层：光标行号、带样式的行文本、
//!   查找、复制粘贴、标题/目录回调、子进程退出回调。
//! - 录制（asciicast）要的是**带样式的行文本**，两个后端的取法不同
//!   （VTE 给 HTML，ghostty 给 VT 序列）⇒ 这一层统一**产出 ANSI 行**，
//!   上层拿到的永远是 ANSI（见 [`TermView::ansi_rows`]）。
//!
//! ## 两个后端各在哪（阶段 C4）
//!
//! | 平台 | 后端 | 依赖 |
//! |---|---|---|
//! | Linux | **VTE**（主线，行为零变化） | 系统装 `libvte-2.91-dev` |
//! | Windows | **ghostty**（自绘） | 编译期要 **Zig 0.17** |
//!
//! Linux 上也可以用 `ghostty` 特性**试跑 ghostty 后端**（自测用，
//! 见 `examples/ghostty_view_smoke.rs`）。

/// libvte 的**运行时**绑定（dlopen）——阶段 221：libvte 变成**可选**依赖，
/// 没装 libvte 的机器上程序照常启动（退回 ghostty 后端）。
#[cfg(all(target_os = "linux", feature = "vte"))]
pub mod vteffi;

/// VTE 后端（Linux；**运行时**探测，见 [`vteffi::available`]）。
#[cfg(all(target_os = "linux", feature = "vte"))]
pub mod vte;

/// ghostty 终端内核（跨平台版 阶段 C2 起）。
///
/// ⚠️ Linux 上需要 `ghostty` 特性（会编译 libghostty-vt ⇒ 要 Zig 0.17）；
/// Windows 上**常驻**（Windows 没有 VTE，终端后端只能是它）。
#[cfg(feature = "ghostty")]
pub mod ghostty;

/// ghostty 自绘终端控件（跨平台版 阶段 C3 起）。
#[cfg(feature = "ghostty")]
pub mod ghostty_view;

/// 本程序目前只做了 Linux 与 Windows。
#[cfg(not(any(target_os = "linux", target_os = "windows")))]
compile_error!("目前只支持 Linux 与 Windows（macOS 待在后续版本做）");

/// ⚠️ 阶段 221：**至少要有一个终端后端**（ghostty，或 Linux 上的 vte）。
#[cfg(not(any(feature = "ghostty", all(target_os = "linux", feature = "vte"))))]
compile_error!("至少要有一个终端后端：ghostty，或（Linux 上）vte");

// ⚠️ `gtk::prelude` 是**无条件**导入：字体规则（`family_installed`
// 那些）两个平台都要用（阶段 217）。
use gtk::prelude::*;
#[cfg(all(target_os = "linux", feature = "vte"))]
use vteffi::VteTerm;
#[cfg(feature = "ghostty")]
use gtk::glib::prelude::*;

#[cfg(feature = "ghostty")]
use ghostty_view::GhosttyView;
#[cfg(feature = "ghostty")]
use ghostty::GhosttyTerm;

/// 终端视图：后端无关的句柄。
///
/// ⚠️ 克隆是**浅拷贝**（两个句柄指着同一个终端控件）——与改造前
/// `vte::Terminal` 的克隆语义一致。
#[derive(Clone)]
pub enum TermView {
    /// Linux：VTE 终端控件（**运行时**探测：本机没装 libvte 时压根不会有
    /// 这种句柄，`TermView::new()` 直接给 ghostty）。
    #[cfg(all(target_os = "linux", feature = "vte"))]
    Vte(VteTerm),
    /// Windows（以及 Linux 上的自测）：ghostty 自绘终端。
    #[cfg(feature = "ghostty")]
    Ghostty(GhosttyView),
}

/// **光标闪烁的状态**（跨后端统一）。
///
/// ⚠️ **为什么要有它**：会话断了（网络断了）之后，终端就是一幅"死画面"
///   ⇒ 光标还在闪 ⇒ 用户以为还能输入、以为程序卡住了。
///   （PuTTY 的做法：断开后窗口变灰、光标**停止闪烁**。）
///
/// ⚠️ **默认不是 `On`**：默认是「**跟着系统**」（`gtk-cursor-blink`）
///   ⇒ 用户在系统里关了闪烁，我们就不该硬闪。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorBlink {
    /// 跟着系统/默认（系统开了才闪）。
    Default,
    /// 强制闪。
    On,
    /// 强制**不**闪。
    Off,
}

/// 终端字体（**西文主字体 + 汉字回退字体**）⇒ Pango 字体描述。
///
/// ## 为什么放在这一层
///
/// 两个后端（VTE / ghostty）都要用同一套字体规则，**各写一份就会漂**
/// （以前就漂过：两边的 `format!("Monospace {size}")` 是抄的）。
///
/// ## 优先级
///
/// - **字号**：会话/连接里设的 > 首选项中心的全局字号 > 内置 10.5；
/// - **西文字体**：首选项中心 →「终端」页那一档 > 平台默认
///   （Windows = Consolas；其它 = `Monospace`）；
/// - **汉字字体**：首选项中心 →「终端」页那一档 > 平台默认
///   （Windows = 微软雅黑；其它 = 思源黑体 / Noto CJK）。
///
/// ## ⚠️ 为什么汉字要**单独一档字体**（阶段 217）
///
/// 好看等宽的西文字体（Consolas / Cascadia / FiraCode……）**普遍不含汉字
/// 字形** ⇒ 终端里汉字要么是方框、要么**直接看不见**
/// （用户 2026-12-08 报：「win 版本默认的终端字体不好看，但要选别的字体
/// 可能不带汉字，导致汉字看不到」）。
///
/// ⇒ **西文用主字体，汉字用回退字体**。而**光靠字体描述里的字体族列表
/// 是不够的**：Pango 的 **Win32 后端只认列表里第一个能匹配的族**
/// （`pango_win32_font_map_load_font` 按逗号切开后取首个命中）
/// ⇒ 追加一个「微软雅黑」在 Windows 上**不起作用** ⇒ 汉字必须由
/// **渲染层单独**用回退字体画（见 `termview::ghostty_view`）。
/// 家族列表里仍然带上它：Linux（fontconfig）后端与别的消费者都按它走。
///
/// ⚠️ `PUTTYPLUS_FONT` 环境变量仍然可以**整个覆盖**（调试用）。
pub fn font_description(font_size: Option<f64>) -> gtk::pango::FontDescription {
    let font_env = std::env::var("PUTTYPLUS_FONT").unwrap_or_default();
    if !font_env.is_empty() {
        return gtk::pango::FontDescription::from_string(&font_env);
    }
    let size = font_size
        .or_else(crate::settings::term_font_size)
        .unwrap_or(10.5);
    let families = family_list(&latin_family(), cjk_family().as_deref());
    // ⚠️ 字体名里**可能有空格**（"Noto Sans Mono CJK SC"）⇒ 拼的时候
    // 字体名在前、字号在后（pango 按「最后一个是数字的词」认字号）。
    gtk::pango::FontDescription::from_string(&format!("{families} {size}"))
}

/// **只用汉字字体**的描述（渲染层画汉字那一段时用）。
///
/// ⚠️ 没有可用汉字字体时（本机压根没装中文字体）⇒ 退回西文字体
///   （⇒ 汉字是方框，和以前一样，不会更糟）。
pub fn cjk_font_description(font_size: Option<f64>) -> gtk::pango::FontDescription {
    let size = font_size
        .or_else(crate::settings::term_font_size)
        .unwrap_or(10.5);
    let family = cjk_family().unwrap_or_else(latin_family);
    gtk::pango::FontDescription::from_string(&format!("{family} {size}"))
}

/// 终端的**西文**字体（用户没设 ⇒ 平台默认）。
pub fn latin_family() -> String {
    crate::settings::term_font_family()
        .filter(|f| !f.trim().is_empty())
        .unwrap_or_else(default_latin_family)
}

/// 平台默认的**西文**终端字体。
///
/// ⚠️ **阶段 223：随包字体在位时，一律用随包那款等宽**
///   （`Noto Sans Mono`）⇒ 两端终端观感一致。
///   ⇒ 没在位（资源缺失 / 注册失败）才退回**平台候选**。
pub fn default_latin_family() -> String {
    if crate::visual_assets::bundled_fonts_ready() {
        return crate::visual_assets::TERM_LATIN_FAMILY.to_string();
    }
    default_latin_family_platform()
}

/// **平台候选**的西文终端字体（老行为；随包字体没在位时用）。
///
/// ⚠️ **Windows 上为什么不是 `Monospace`**：Pango 的 Win32 后端把
///   `Monospace` 落到 **Courier New**（又宽又丑——用户 2026-12-08 报
///   「win 版本默认的终端字体不好看」）⇒ 换成 Windows 自带的
///   **Cascadia / Consolas**（装了就用；都没装才退回 `Monospace`）。
pub fn default_latin_family_platform() -> String {
    #[cfg(windows)]
    {
        for cand in ["Cascadia Mono", "Cascadia Code", "Consolas", "Lucida Console"] {
            if family_installed(cand) {
                return cand.to_string();
            }
        }
    }
    "Monospace".to_string()
}

/// 终端的**汉字**字体（用户没设 ⇒ 平台默认；本机没装中文字体 ⇒ `None`）。
pub fn cjk_family() -> Option<String> {
    crate::settings::term_font_cjk()
        .filter(|f| !f.trim().is_empty())
        .or_else(default_cjk_family)
}

/// 平台默认的**汉字**字体。
///
/// ⚠️ **阶段 223：随包字体在位时用随包那款**（`Noto Sans CJK SC`）
///   ⇒ 两端终端的汉字字形完全一样（不再一个用微软雅黑、一个用思源黑体）。
pub fn default_cjk_family() -> Option<String> {
    if crate::visual_assets::bundled_fonts_ready() {
        return Some(crate::visual_assets::TERM_CJK_FAMILY.to_string());
    }
    default_cjk_family_platform()
}

/// **平台候选**的汉字字体（老行为；随包字体没在位时用）。
///
/// - Windows：**微软雅黑**（`Microsoft YaHei`，Vista 起自带；再退黑体/宋体）；
/// - 其它：思源黑体 / Noto CJK 那一族（装了就用）。
pub fn default_cjk_family_platform() -> Option<String> {
    #[cfg(windows)]
    let cands = [
        "Microsoft YaHei",
        "Microsoft YaHei UI",
        "SimHei",
        "SimSun",
        "NSimSun",
    ];
    #[cfg(not(windows))]
    let cands = [
        "Noto Sans Mono CJK SC",
        "Source Han Sans SC",
        "Noto Sans CJK SC",
        "WenQuanYi Zen Hei",
        "Microsoft YaHei",
        "SimHei",
        "SimSun",
    ];
    cands.iter().find(|c| family_installed(c)).map(|c| c.to_string())
}

/// 字体族列表（**西文在前、汉字在后**）⇒ 拼进字体描述。
///
/// ⚠️ **纯函数**（不碰 GTK）⇒ 有单测。
pub fn family_list(latin: &str, cjk: Option<&str>) -> String {
    let latin = latin.trim();
    let cjk = cjk.map(str::trim).filter(|c| !c.is_empty());
    match cjk {
        Some(c) if !c.eq_ignore_ascii_case(latin) => format!("{latin}, {c}"),
        _ => latin.to_string(),
    }
}

/// 这个字符是不是「**汉字类**」（⇒ 交给**汉字字体**画）。
///
/// ⚠️ 覆盖的是**东亚宽字符**（CJK 统一表意文字 + 扩展 A + 兼容汉字、
///   全角标点、假名、谚文）——它们在终端里占 **2 格**，而西文等宽字体
///   **基本都没有这些字形** ⇒ 必须换字体画，否则是方框或直接看不见。
///
/// ⚠️ **纯函数**（不碰 GTK）⇒ 有单测。
pub fn is_cjk_char(c: char) -> bool {
    let u = c as u32;
    (0x1100..=0x11FF).contains(&u) // 谚文字母
        || (0x2E80..=0x303E).contains(&u) // CJK 部首 / 康熙部首 / CJK 符号与标点
        || (0x3041..=0x33FF).contains(&u) // 平假名 / 片假名 / 注音 / CJK 兼容
        || (0x3400..=0x4DBF).contains(&u) // CJK 扩展 A
        || (0x4E00..=0x9FFF).contains(&u) // CJK 基本区（常用汉字都在这）
        || (0xA000..=0xA4CF).contains(&u) // 彝文
        || (0xAC00..=0xD7A3).contains(&u) // 谚文音节
        || (0xF900..=0xFAFF).contains(&u) // CJK 兼容汉字
        || (0xFE30..=0xFE4F).contains(&u) // CJK 兼容形式
        || (0xFF00..=0xFF60).contains(&u) // 全角形式
        || (0xFFE0..=0xFFE6).contains(&u) // 全角符号
}

/// 这串文字里有没有「汉字类」字符（⇒ 这一段要换字体画）。
pub fn text_needs_cjk(text: &str) -> bool {
    text.chars().any(is_cjk_char)
}

/// 本机装了的字体族（**缓存**：列一次要枚举全系统字体）。
pub fn installed_families() -> Vec<String> {
    FAMILIES.with(|c| {
        let mut slot = c.borrow_mut();
        if slot.is_none() {
            *slot = Some(collect_families());
        }
        slot.clone().unwrap_or_default()
    })
}

/// 本机装没装这个字体（**大小写不敏感**）。
pub fn family_installed(name: &str) -> bool {
    let n = name.trim();
    if n.is_empty() {
        return false;
    }
    installed_families().iter().any(|f| f.eq_ignore_ascii_case(n))
}

/// 枚举本机字体族（GTK 没初始化 ⇒ 空列表）。
fn collect_families() -> Vec<String> {
    if !gtk::is_initialized_main_thread() {
        return Vec::new();
    }
    let probe = gtk::Label::new(None);
    let ctx = probe.create_pango_context();
    let mut v: Vec<String> = ctx
        .list_families()
        .iter()
        .map(|f| f.name().to_string())
        .collect();
    v.sort();
    v.dedup();
    v
}

thread_local! {
    /// 本机字体族清单的**缓存**。
    static FAMILIES: std::cell::RefCell<Option<Vec<String>>> =
        const { std::cell::RefCell::new(None) };
}

/// 本机**运行时**能不能用 libvte（dlopen 探测，结果缓存）。
///
/// ⚠️ 阶段 221：编译期我们**不知道**运行时有没有这个库 ⇒ 后端可用性
/// （`settings::backend_usable`）必须问这里，而不是 `cfg!(target_os)`。
pub fn vte_available() -> bool {
    #[cfg(all(target_os = "linux", feature = "vte"))]
    {
        vteffi::available()
    }
    #[cfg(not(all(target_os = "linux", feature = "vte")))]
    {
        false
    }
}

impl TermView {
    /// 新建一个终端控件（还没接 PTY、没设外观）。
    pub fn new() -> Self {
        // ⚠️ 阶段 221：**运行时**决定 —— 本机有 libvte 才走 VTE（主线零回归），
        //    没有就退回 ghostty（程序照常启动，不再因为缺库起不来）。
        #[cfg(all(target_os = "linux", feature = "vte"))]
        {
            if let Some(t) = VteTerm::new() {
                return TermView::Vte(t);
            }
        }
        #[cfg(feature = "ghostty")]
        {
            return TermView::Ghostty(GhosttyView::new());
        }
        unreachable!("至少要有一个终端后端（见模块顶部的 compile_error!）")
    }

    /// **新建一个 VTE 后端的终端**（本机没有可用的 libvte ⇒ `None`）。
    #[cfg(all(target_os = "linux", feature = "vte"))]
    pub fn new_vte() -> Option<Self> {
        VteTerm::new().map(TermView::Vte)
    }

    /// **新建一个 ghostty 后端的终端**（Windows 默认走这个）。
    ///
    /// ⚠️ Linux 上只是给自测用（主线仍然是 VTE）。
    #[cfg(feature = "ghostty")]
    pub fn new_ghostty() -> Self {
        TermView::Ghostty(GhosttyView::new())
    }

    /// 用**现成的 VTE 终端控件**包一层。
    ///
    /// ⚠️ **Linux 专用**：给那些直接操作 VTE 控件的工具用
    /// （录制比对的 example 等）。跨平台的后端应当用 [`TermView::new`]。
    #[cfg(all(target_os = "linux", feature = "vte"))]
    pub fn from_vte(t: VteTerm) -> Self {
        TermView::Vte(t)
    }

    /* ---------------- GTK 侧 ---------------- */

    /// 终端控件本体（塞进容器 / 挂控制器都用它）。
    pub fn widget(&self) -> &gtk::Widget {
        match self {
            #[cfg(all(target_os = "linux", feature = "vte"))]
            TermView::Vte(t) => t.widget(),
            #[cfg(feature = "ghostty")]
            TermView::Ghostty(v) => v.widget(),
        }
    }

    /// 这个控件**是不是一个终端**（快速命令弹层据此决定弹层指向哪）。
    pub fn is_terminal_widget(w: &gtk::Widget) -> bool {
        #[cfg(all(target_os = "linux", feature = "vte"))]
        {
            if VteTerm::is_instance(w) {
                return true;
            }
        }
        #[cfg(feature = "ghostty")]
        {
            if GhosttyView::is_terminal_widget(w) {
                return true;
            }
        }
        false
    }

    /// 从控件反查它所属的终端。
    ///
    /// ⚠️ **别在闭包里长期持有返回值**（控件 → 控制器 → 闭包 → 控件
    /// 的强引用环，关掉标签也回收不掉）。用法是「当场用一下就放」：
    /// ```ignore
    /// gesture.connect_pressed(|g, _, _, _| {
    ///     if let Some(t) = TermView::from_widget(g.widget().unwrap()) {
    ///         t.paste_clipboard();
    ///     }
    /// });
    /// ```
    pub fn from_widget(w: &gtk::Widget) -> Option<TermView> {
        #[cfg(all(target_os = "linux", feature = "vte"))]
        {
            if let Some(t) = VteTerm::from_widget(w) {
                return Some(TermView::Vte(t));
            }
        }
        #[cfg(feature = "ghostty")]
        {
            if let Some(v) = GhosttyView::from_widget(w) {
                return Some(TermView::Ghostty(v));
            }
        }
        None
    }

    /// 挂一个事件控制器（按键、手势、焦点……）。
    pub fn add_controller(&self, c: impl IsA<gtk::EventController>) {
        match self {
            #[cfg(all(target_os = "linux", feature = "vte"))]
            TermView::Vte(t) => t.widget().add_controller(c),
            #[cfg(feature = "ghostty")]
            TermView::Ghostty(v) => v.area().add_controller(c),
        }
    }

    /// 把焦点抢到终端上。
    pub fn grab_focus(&self) {
        match self {
            #[cfg(all(target_os = "linux", feature = "vte"))]
            TermView::Vte(t) => {
                t.widget().grab_focus();
            }
            #[cfg(feature = "ghostty")]
            TermView::Ghostty(v) => {
                v.area().grab_focus();
            }
        }
    }

    /// 撑满容器（VTE 必须显式 expand，否则最大化后右边留白）。
    pub fn set_expand(&self, hexpand: bool, vexpand: bool) {
        match self {
            #[cfg(all(target_os = "linux", feature = "vte"))]
            TermView::Vte(t) => {
                t.widget().set_hexpand(hexpand);
                t.widget().set_vexpand(vexpand);
            }
            #[cfg(feature = "ghostty")]
            TermView::Ghostty(v) => {
                v.area().set_hexpand(hexpand);
                v.area().set_vexpand(vexpand);
            }
        }
    }

    /* ---------------- 外观 ---------------- */

    /// 字号与响铃（会话级覆盖）。
    pub fn set_appearance(&self, font_size: Option<f64>, bell: Option<bool>) {
        match self {
            #[cfg(all(target_os = "linux", feature = "vte"))]
            TermView::Vte(t) => vte::set_appearance(t, font_size, bell),
            #[cfg(feature = "ghostty")]
            TermView::Ghostty(v) => {
                // ⚠️ ghostty 后端：字号自己算（响铃暂不支持——内核的
                // BEL 事件已经在事件流里，应用层要的话自己去取）。
                // ⚠️ `bell` 在这条分支用不上 ⇒ 显式丢掉（否则 Windows 上
                // 编译会报「unused variable」）。
                let _ = bell;
                // ⚠️ 字体规则与 VTE 后端**共用一份**（见 `font_description`）。
                // ⚠️ **西文 + 汉字两套一起换**（阶段 217）：西文等宽字体没有
                //   汉字字形 ⇒ 汉字必须用「汉字字体」画。
                v.set_fonts(
                    crate::termview::font_description(font_size),
                    crate::termview::cjk_font_description(font_size),
                );
            }
        }
    }

    /// **光标要不要闪**（`None` = 恢复默认 ⇒ 跟着系统）。
    ///
    /// ⚠️ **干什么用**：会话断了（网络断了）之后，终端就是一幅"死画面"
    ///   ⇒ 光标还在闪 ⇒ 用户以为还能输入、以为程序卡住了
    ///   （PuTTY 的做法：断开后光标**停止闪烁**）。
    ///
    /// ⚠️ **恢复时用 `None`**（不是 `Some(true)`）⇒ 回到"跟着系统"的
    ///   默认状态 ⇒ 用户在系统里关了闪烁，我们不会硬给他闪回来。
    pub fn set_cursor_blink(&self, on: Option<bool>) {
        match self {
            #[cfg(all(target_os = "linux", feature = "vte"))]
            TermView::Vte(t) => vte::set_cursor_blink(t, on),
            #[cfg(feature = "ghostty")]
            TermView::Ghostty(v) => v.set_cursor_blink(on),
        }
    }

    /// **光标闪烁的当前状态**（读回来 ⇒ 冒烟/单测能断言）。
    pub fn cursor_blink(&self) -> CursorBlink {
        match self {
            #[cfg(all(target_os = "linux", feature = "vte"))]
            TermView::Vte(t) => vte::cursor_blink(t),
            #[cfg(feature = "ghostty")]
            TermView::Ghostty(v) => v.cursor_blink(),
        }
    }

    /// 按当前配色方案刷终端配色。
    pub fn apply_colors(&self) {
        match self {
            #[cfg(all(target_os = "linux", feature = "vte"))]
            TermView::Vte(t) => vte::apply_colors(t),
            #[cfg(feature = "ghostty")]
            TermView::Ghostty(v) => {
                // ⚠️ ghostty 自绘用**内核自己那套配色** ⇒ 但配色方案仍然
                // 要刷进去：用的是内核的 `default_*` 接口 ⇒ **OSC 改色
                // 仍然压得过它**（远程程序自己改色 ⇒ 以远程为准）。
                v.set_palette(crate::theme::palette());
            }
        }
    }

    /// 按指定配色方案刷终端配色。
    pub fn apply_palette(&self, p: crate::theme::Palette) {
        match self {
            #[cfg(all(target_os = "linux", feature = "vte"))]
            TermView::Vte(t) => vte::apply_palette(t, p),
            #[cfg(feature = "ghostty")]
            TermView::Ghostty(v) => v.set_palette(p),
        }
    }

    /// 鼠标滚到底自动隐藏指针。
    pub fn set_mouse_autohide(&self, on: bool) {
        match self {
            #[cfg(all(target_os = "linux", feature = "vte"))]
            TermView::Vte(t) => t.set_mouse_autohide(on),
            #[cfg(feature = "ghostty")]
            TermView::Ghostty(v) => {
                // ⚠️ 自绘终端还没有接鼠标 ⇒ 没有「系统指针」可藏。
                let _ = on;
                v.queue_draw();
            }
        }
    }

    /// 回滚缓冲行数。
    pub fn set_scrollback_lines(&self, n: i64) {
        match self {
            #[cfg(all(target_os = "linux", feature = "vte"))]
            TermView::Vte(t) => t.set_scrollback_lines(n),
            #[cfg(feature = "ghostty")]
            TermView::Ghostty(v) => {
                // ⚠️ ghostty 内核**同时**有字节上限与行数上限，先到先算
                // ⇒ 只设行数会被内核默认的 10MB 字节上限架空（历史照样
                // 被挤掉）⇒ `GhosttyTerm::set_scrollback_lines` 把字节上限
                // 一并放宽，让**行数**成为真正管事的那个限制。
                v.set_scrollback_lines(n);
            }
        }
    }

    /// 当前回滚缓冲行数（录制时用来判断「行被挤掉了没有」）。
    pub fn scrollback_lines(&self) -> i64 {
        match self {
            #[cfg(all(target_os = "linux", feature = "vte"))]
            TermView::Vte(t) => t.scrollback_lines(),
            #[cfg(feature = "ghostty")]
            TermView::Ghostty(v) => v.scrollback_lines(),
        }
    }

    /* ---------------- 输出 / 输入 ---------------- */

    /// 把**远程来的字节**喂给终端。
    pub fn feed(&self, bytes: &[u8]) {
        match self {
            #[cfg(all(target_os = "linux", feature = "vte"))]
            TermView::Vte(t) => t.feed(bytes),
            #[cfg(feature = "ghostty")]
            TermView::Ghostty(v) => v.feed(bytes),
        }
    }

    /// 把**用户敲的字节**写给子进程。
    pub fn feed_child(&self, bytes: &[u8]) {
        match self {
            #[cfg(all(target_os = "linux", feature = "vte"))]
            TermView::Vte(t) => t.feed_child(bytes),
            #[cfg(feature = "ghostty")]
            TermView::Ghostty(v) => v.feed_child(bytes),
        }
    }

    /// 清屏 / 复位（重连时用）。
    pub fn reset(&self, hard: bool, clear: bool) {
        match self {
            #[cfg(all(target_os = "linux", feature = "vte"))]
            TermView::Vte(t) => t.reset(hard, clear),
            #[cfg(feature = "ghostty")]
            TermView::Ghostty(v) => v.reset(hard, clear),
        }
    }

    /* ---------------- 尺寸 ---------------- */

    /// 行数。
    pub fn row_count(&self) -> i64 {
        match self {
            #[cfg(all(target_os = "linux", feature = "vte"))]
            TermView::Vte(t) => t.row_count(),
            #[cfg(feature = "ghostty")]
            TermView::Ghostty(v) => v.row_count(),
        }
    }

    /// 列数。
    pub fn column_count(&self) -> i64 {
        match self {
            #[cfg(all(target_os = "linux", feature = "vte"))]
            TermView::Vte(t) => t.column_count(),
            #[cfg(feature = "ghostty")]
            TermView::Ghostty(v) => v.column_count(),
        }
    }

    /// 设置终端尺寸（列 × 行）。
    pub fn set_size(&self, cols: i64, rows: i64) {
        match self {
            #[cfg(all(target_os = "linux", feature = "vte"))]
            TermView::Vte(t) => t.set_size(cols, rows),
            #[cfg(feature = "ghostty")]
            TermView::Ghostty(v) => v.set_size(cols, rows),
        }
    }

    /* ---------------- 屏幕内容 ---------------- */

    /// **光标的绝对行号**（从终端启动起算）。
    ///
    /// ⚠️ 两个坑（VTE 后端的说明里有）：`cursor_position()` 返回的是
    /// **(列, 行)**，顺序反直觉；行号是**绝对**的。
    ///
    /// ⚠️ ghostty 后端也给**绝对行号**了（2026-11-14 阶段 86-③）：
    /// 绝对行号 = 回滚缓冲行数 + 光标在活动区里的行号（内核自己的坐标
    /// 换算与这个算式实测完全一致）。
    ///
    /// ⚠️ 但两边的「绝对」起点略有差别：VTE 从**终端启动**起算（历史被
    /// 裁掉也不回头，2026-11-14 实测：scrollback=10 灌 2500 行 ⇒ row=2500）；
    /// ghostty 从**最早还留着的那行**起算 ⇒ 内核裁掉历史之后行号会随之
    /// 重新编号（前移甚至倒退，实测 266 → 188）。没越过回滚上限时两边
    /// 语义一致；**越过后录制会丢行**（不影响显示）。
    pub fn cursor_row(&self) -> i64 {
        match self {
            #[cfg(all(target_os = "linux", feature = "vte"))]
            TermView::Vte(t) => vte::cursor_row(t),
            #[cfg(feature = "ghostty")]
            TermView::Ghostty(v) => v.cursor_row(),
        }
    }

    /// 取绝对行号区间 `[start, end]` 的**带样式**屏幕行（每行一段 ANSI）。
    ///
    /// ⚠️ **统一产出 ANSI**（不是 HTML）——两个后端的取法不同
    /// （VTE 给 HTML、ghostty 给 VT 序列），但上层（录制/日志）只认 ANSI。
    ///
    /// ⚠️ ghostty 后端给的是**整个缓冲区**（回滚缓冲 + 屏幕，从最顶上
    /// 那行开始）⇒ 下标就是绝对行号；基准是「最早还留着的那行」
    /// （内核裁掉历史后行号随之重新编号，与 VTE 分歧——只影响「越过
    /// 回滚上限之后」的录制，不影响显示）。
    pub fn ansi_rows(&self, start: i64, end: i64) -> Vec<String> {
        match self {
            #[cfg(all(target_os = "linux", feature = "vte"))]
            TermView::Vte(t) => vte::ansi_rows(t, start, end),
            #[cfg(feature = "ghostty")]
            TermView::Ghostty(v) => v.ansi_rows(start, end),
        }
    }

    /// 取屏幕文字（粗判「看见提示符了吗」用，不带样式）。
    pub fn screen_text(&self, rows: i64, cols: i64) -> String {
        match self {
            #[cfg(all(target_os = "linux", feature = "vte"))]
            TermView::Vte(t) => vte::screen_text(t, rows, cols),
            #[cfg(feature = "ghostty")]
            TermView::Ghostty(v) => v.screen_text(rows, cols),
        }
    }

    /// 取**可见屏幕**的全部文字（不带样式）。
    ///
    /// ⚠️ 返回 `None` 表示「取不到」（不是「屏幕是空的」）——
    /// 终端日志与 PTY 自动应答都靠它扫屏幕。
    pub fn visible_text(&self) -> Option<String> {
        match self {
            #[cfg(all(target_os = "linux", feature = "vte"))]
            TermView::Vte(t) => vte::visible_text(t),
            #[cfg(feature = "ghostty")]
            TermView::Ghostty(v) => v.visible_text(),
        }
    }

    /* ---------------- 查找 ---------------- */

    /// 设置查找模式（**普通文本**，不是正则）。
    pub fn search_set_pattern(&self, text: Option<&str>) {
        match self {
            #[cfg(all(target_os = "linux", feature = "vte"))]
            TermView::Vte(t) => vte::search_set_pattern(t, text),
            #[cfg(feature = "ghostty")]
            TermView::Ghostty(v) => v.search_set_pattern(text),
        }
    }

    /// 找下一个（找到返回 true）。
    pub fn search_find_next(&self) -> bool {
        match self {
            #[cfg(all(target_os = "linux", feature = "vte"))]
            TermView::Vte(t) => t.search_find_next(),
            #[cfg(feature = "ghostty")]
            TermView::Ghostty(v) => v.search_find_next(),
        }
    }

    /// 找上一个（找到返回 true）。
    pub fn search_find_previous(&self) -> bool {
        match self {
            #[cfg(all(target_os = "linux", feature = "vte"))]
            TermView::Vte(t) => t.search_find_previous(),
            #[cfg(feature = "ghostty")]
            TermView::Ghostty(v) => v.search_find_previous(),
        }
    }

    /* ---------------- 剪贴板 ---------------- */

    /// 复制选区到剪贴板。
    pub fn copy_selection(&self) {
        match self {
            #[cfg(all(target_os = "linux", feature = "vte"))]
            TermView::Vte(t) => vte::copy_selection(t),
            #[cfg(feature = "ghostty")]
            TermView::Ghostty(v) => {
                // ⚠️ ghostty 的选区还没接（内核有 selection 模块，
                // 但我们没做鼠标拖选）⇒ 暂时无事可做。
                v.copy_selection();
            }
        }
    }

    /// 从剪贴板粘贴。
    pub fn paste_clipboard(&self) {
        match self {
            #[cfg(all(target_os = "linux", feature = "vte"))]
            TermView::Vte(t) => vte::paste_clipboard(t),
            #[cfg(feature = "ghostty")]
            TermView::Ghostty(v) => v.paste_clipboard(),
        }
    }

    /* ---------------- 子进程与标题 ---------------- */

    /// 接管子进程（ssh 起来之后调用，让终端知道 pid）。
    pub fn watch_child(&self, pid: crate::platform::pty::ChildPid) {
        match self {
            #[cfg(all(target_os = "linux", feature = "vte"))]
            TermView::Vte(t) => t.watch_child(pid.0),
            #[cfg(feature = "ghostty")]
            TermView::Ghostty(v) => {
                // ⚠️ ghostty 后端不接管子进程——**我们自己管**（PTY 读
                // 线程结束时就知道子进程没了）。
                //
                // ⚠️⚠️ 阶段 221：子进程现在是我们自己 spawn 的，而且带了
                // `G_SPAWN_DO_NOT_REAP_CHILD`（VTE 后端要靠
                // `vte_terminal_watch_child` 收尸并发 `child-exited`）
                // ⇒ **ghostty 这条路必须自己收尸**，否则每开一个终端留一个
                // 僵尸进程。退出事件仍由读线程报（pty 关闭），这里**只收尸**，
                // 不重复上报。
                #[cfg(target_os = "linux")]
                {
                    gtk::glib::child_watch_add_local(pid, |_, _| {});
                }
                let _ = pid;
                v.watch_child();
            }
        }
    }

    /// 子进程退出回调（参数是退出状态码）。
    pub fn connect_child_exited<F: Fn(i32) + 'static>(&self, cb: F) {
        match self {
            #[cfg(all(target_os = "linux", feature = "vte"))]
            TermView::Vte(t) => {
                t.connect_child_exited(cb);
            }
            #[cfg(feature = "ghostty")]
            TermView::Ghostty(v) => v.connect_child_exited(cb),
        }
    }

    /// 远程标题变化回调（OSC 0/2）。
    pub fn connect_title_changed<F: Fn(&str) + 'static>(&self, cb: F) {
        match self {
            #[cfg(all(target_os = "linux", feature = "vte"))]
            TermView::Vte(t) => {
                let t2 = t.clone();
                t.connect_window_title_notify(move || {
                    if let Some(title) = t2.window_title() {
                        if !title.is_empty() {
                            cb(&title);
                        }
                    }
                });
            }
            #[cfg(feature = "ghostty")]
            TermView::Ghostty(v) => v.connect_title_changed(cb),
        }
    }

    /// OSC 7 目录变化回调（`file://` URI）。
    pub fn connect_cwd_changed<F: Fn(&str) + 'static>(&self, cb: F) {
        match self {
            #[cfg(all(target_os = "linux", feature = "vte"))]
            TermView::Vte(t) => {
                let t2 = t.clone();
                t.connect_termprop_changed(move |prop| {
                    // ⚠️ 0.78+ 的 termprop 名字是 `vte.cwd`；老名字
                    //    `vte.current.directory` 也认（两个都收，别漏）。
                    if prop != "vte.current.directory" && prop != "vte.cwd" {
                        return;
                    }
                    if let Some(uri) = t2.current_directory_uri() {
                        if !uri.is_empty() {
                            cb(&uri);
                        }
                    }
                });
            }
            #[cfg(feature = "ghostty")]
            TermView::Ghostty(v) => v.connect_cwd_changed(cb),
        }
    }

    /* ---------------- PTY ---------------- */

    /// 把 PTY 交给终端（子进程的输出/输入都走它）。
    ///
    /// ⚠️ **Linux 上必须先接 PTY 再 spawn**（VTE 自己读 master 端）。
    ///
    /// ⚠️ ghostty 后端：**ghostty 不碰 PTY** ⇒ 这里要起读线程把
    /// master 的输出喂给内核，并把 pty 留下来给「写给子进程」用。
    pub fn attach_pty(&self, pty: &crate::platform::pty::PtySession) {
        match self {
            #[cfg(all(target_os = "linux", feature = "vte"))]
            TermView::Vte(t) => {
                // ⚠️ 阶段 221：pty 是**我们自己开的** ⇒ 给 VTE 一份 `dup`
                //    出来的 master（它接管那份；我们那份留着查 termios / 写键盘）。
                if let Some(vp) = pty.vte_pty() {
                    t.set_pty(&vp);
                }
            }
            #[cfg(feature = "ghostty")]
            TermView::Ghostty(v) => v.attach_pty(pty),
        }
    }

    /// 接上**进程内 SSH 通道**（阶段 C7：Windows 上不再 spawn `ssh.exe`；
    /// 阶段 B2：Linux 的 **VTE 后端**也能走这条了 —— 靠**假 pty**）。
    ///
    /// ## `on_exit`
    ///
    /// **会话结束时的回调**（退出码）。
    ///
    /// ⚠️ **只有 VTE 后端用得到它**：VTE 的「子进程退出」信号是给
    ///    *真子进程*用的 ⇒ 进程内 SSH 没有子进程 ⇒ 只能由这条通路自己
    ///    报（`ShellEvent::Exit`）。ghostty 后端**自己管退出**
    ///    （`state.fire_exit`）⇒ 用不到这个参数。
    pub fn attach_shell(
        &self,
        chan: crate::backend::shell::ShellChannel,
        rx: async_channel::Receiver<crate::backend::shell::ShellEvent>,
        on_exit: Box<dyn Fn(i32)>,
    ) -> bool {
        match self {
            #[cfg(all(target_os = "linux", feature = "vte"))]
            TermView::Vte(t) => {
                // ⚠️ 走**假 pty**：VTE 的键盘输入必须过一个 pty
                //    （`vte_terminal_feed_child` 写进 pty 的 master）。
                vte::attach_shell_fake(t, chan, rx, on_exit);
                true
            }
            #[cfg(feature = "ghostty")]
            TermView::Ghostty(v) => {
                // ⚠️ ghostty 后端**自己管退出** ⇒ 这里的 `on_exit` 用不上
                //    （显式丢掉，免得 Windows 上报「未使用」）。
                let _ = on_exit;
                v.attach_shell(chan, rx);
                true
            }
        }
    }
}

impl Default for TermView {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /* ---------------- 字体族列表（阶段 217） ---------------- */

    #[test]
    fn 字体族列表_西文在前汉字在后() {
        assert_eq!(
            family_list("Consolas", Some("Microsoft YaHei")),
            "Consolas, Microsoft YaHei"
        );
        // 没有汉字字体 ⇒ 就一个族
        assert_eq!(family_list("Consolas", None), "Consolas");
        assert_eq!(family_list("Consolas", Some("  ")), "Consolas");
        // 同一个字体不用写两遍
        assert_eq!(family_list("Consolas", Some("consolas")), "Consolas");
        // 前后空白要裁掉（字体名里本来就有空格，不能乱裁中间的）
        assert_eq!(
            family_list("  Noto Sans Mono CJK SC  ", Some(" SimSun ")),
            "Noto Sans Mono CJK SC, SimSun"
        );
    }

    /* ---------------- 汉字判定（阶段 217） ---------------- */

    #[test]
    fn 汉字判定_常用汉字与全角标点算汉字() {
        for c in ['中', '文', '汉', '字', '，', '。', '！', '　'] {
            assert!(is_cjk_char(c), "{c:?} 应当算汉字类");
        }
    }

    #[test]
    fn 汉字判定_西文与制表符不算() {
        for c in ['A', 'z', '0', ' ', '~', '─', '│', '←'] {
            assert!(!is_cjk_char(c), "{c:?} 不应当算汉字类");
        }
    }

    #[test]
    fn 汉字判定_整段文字() {
        assert!(text_needs_cjk("hello 世界"));
        assert!(!text_needs_cjk("hello world"));
        assert!(!text_needs_cjk(""));
    }

    /* ---------------- 默认字体（阶段 217） ---------------- */

    #[test]
    fn 默认西文字体_不是空串() {
        let f = default_latin_family();
        assert!(!f.trim().is_empty(), "默认西文字体不能是空串");
    }

    #[test]
    fn 字体描述_西文与汉字都进了家族列表() {
        // ⚠️ GTK 没初始化时 `family_installed` 一律 false ⇒ 汉字那档可能
        //   是 `None` ⇒ 这里只断言**西文那档**一定在描述里。
        let d = font_description(Some(12.0));
        let fam = d.family().map(|f| f.to_string()).unwrap_or_default();
        assert!(
            !fam.trim().is_empty(),
            "字体描述里必须有字体族，实际是 {fam:?}"
        );
        let size = d.size() as f64 / 1024.0;
        assert!((size - 12.0).abs() < 0.01, "字号应当是 12，实际 {size}");
    }
}
