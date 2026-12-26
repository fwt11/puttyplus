//! 应用主题与终端配色（4.1）。
//!
//! **两个独立维度**，不搅在一起：
//! - 应用主题（界面）：深色 / 浅色 / 高对比，另加"跟随系统"
//! - 终端配色：只管终端的前景/背景/16 色，与界面主题各选各的
//!
//! 为什么界面主题只能自己写 CSS：`gtk4-rs 0.11` **没有** `StyleManager`
//! 绑定，也就拿不到 `gtk_style_manager_set_color_scheme()`。想切暗色只能
//! 自己注入 CssProvider 覆盖控件样式——这也正是"高对比"这种非系统预设
//! 唯一可行的实现路径。
//!
//! 注入用 `gtk_style_context_add_provider_for_display`（GTK4 里
//! `gtk_style_context_add_provider_for_entire_application` 只是它的新名字，
//! Rust 绑定只暴露了旧的这个）。优先级取 USER：比应用默认样式高，
//! 又不至于盖掉用户自己写进 `~/.config/gtk-4.0/gtk.css` 的东西。
//!
//! 能力边界：这里改的是本程序控件的配色，**不会**改变系统主题，
//! 也不会去动别的程序。另外 GTK 对 `TreeView` 这类老控件的样式名
//! （`.view` / `.treeview.view`）版本间有差异，CSS 里对二者都写了规则。

use gtk::gdk;
use gtk::glib;
use gtk::prelude::*;

/// 应用主题。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Theme {
    /// 不注入任何 CSS：完全跟随系统 GTK 主题（默认）
    #[default]
    System,
    Dark,
    Light,
    HighContrast,
}

impl Theme {
    pub const ALL: [Theme; 4] = [
        Theme::System,
        Theme::Dark,
        Theme::Light,
        Theme::HighContrast,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Theme::System => tr("跟随系统"),
            Theme::Dark => tr("深色"),
            Theme::Light => tr("浅色"),
            Theme::HighContrast => tr("高对比"),
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Theme::System => tr("不覆盖系统 GTK 主题"),
            Theme::Dark => tr("暗色底，夜间/暗光环境"),
            Theme::Light => tr("亮色底，白天/投影"),
            Theme::HighContrast => tr("高对比（黑底白字），投影与弱视场景"),
        }
    }

    pub fn parse(s: &str) -> Theme {
        match s {
            "dark" => Theme::Dark,
            "light" => Theme::Light,
            "contrast" => Theme::HighContrast,
            _ => Theme::System,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Theme::System => "system",
            Theme::Dark => "dark",
            Theme::Light => "light",
            Theme::HighContrast => "contrast",
        }
    }

    /// 这套主题的**颜色令牌**（`None` = 跟随系统 ⇒ 令牌由系统主题现算）。
    ///
    /// ⚠️ **对外一律用 [`css_text`]**——`apply` 曾经直接把半成品 CSS 塞给
    ///   `load_from_string`，结果只加载了 `@define-color`，整套组件规则
    ///   （窗口底色、选中态、滚动条…）从未生效，而单测比对的是拼好的
    ///   `css_text`，所以一直是绿的。
    fn tokens(self) -> Option<&'static Tokens> {
        match self {
            Theme::System => None,
            Theme::Dark => Some(&TOKENS_DARK),
            Theme::Light => Some(&TOKENS_LIGHT),
            Theme::HighContrast => Some(&TOKENS_CONTRAST),
        }
    }
}

/// 状态语义（连接中 / 已连接 / 失败 / 危险）。
///
/// 颜色**跟着主题走**：业务代码不再写死 `#2ecc71` 之类的 hex，否则切明暗或
/// 高对比主题后，状态点永远是同一批颜色（低对比、与整体不协调）。
/// CSS 里的 `pp_ok/pp_warn/pp_err` 与这里保持同一组值；`state_hex` 供
/// Pango markup 与 `CellRendererText.foreground`（只吃颜色字符串）使用。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Ok,
    Warn,
    Err,
}

impl State {
    pub const ALL: [State; 3] = [State::Ok, State::Warn, State::Err];
}

/// 某主题下某个状态的颜色（纯函数，便于单测）。
pub fn state_hex_for(t: Theme, s: State) -> &'static str {
    match (t, s) {
        // ⚠️ **固定三套主题从 [`Tokens`] 取**（阶段 200）：以前这里是**另抄
        //   一份**的（`#1a7f4b` / `#2fa86b` …）⇒ 改主题色时**只改一处**，
        //   CSS 画的药丸与 Rust 自绘的药丸就悄悄不是一个颜色了。
        //   ⇒ 现在只有一个事实来源。
        (Theme::Dark, State::Ok) => TOKENS_DARK.ok,
        (Theme::Dark, State::Warn) => TOKENS_DARK.warn,
        (Theme::Dark, State::Err) => TOKENS_DARK.err,
        (Theme::Light, State::Ok) => TOKENS_LIGHT.ok,
        (Theme::Light, State::Warn) => TOKENS_LIGHT.warn,
        (Theme::Light, State::Err) => TOKENS_LIGHT.err,
        (Theme::HighContrast, State::Ok) => TOKENS_CONTRAST.ok,
        (Theme::HighContrast, State::Warn) => TOKENS_CONTRAST.warn,
        (Theme::HighContrast, State::Err) => TOKENS_CONTRAST.err,
        // 深色与「跟随系统」：系统底色不可知，取一组在明暗底上都站得住的
        // 中间色（非文字指示器，只需满足 3:1）
        (_, State::Ok) => "#2fa86b",
        (_, State::Warn) => "#c98a1f",
        (_, State::Err) => "#d9534f",
    }
}

/// 当前主题下的状态色（走缓存，不读磁盘）。
pub fn state_hex(s: State) -> &'static str {
    state_hex_for(current_theme(), s)
}

/* ---------------- 颜色对比度（WCAG 2.x） ---------------- */

/// WCAG AA **正文**的对比度门槛。
pub const CONTRAST_AA: f64 = 4.5;

/// `#rrggbb` → `(r, g, b)`（0..=255）。认不出来返回 `None`。
fn parse_hex_rgb(h: &str) -> Option<(f64, f64, f64)> {
    let h = h.trim();
    let h = h.strip_prefix('#')?;
    if h.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&h[0..2], 16).ok()?;
    let g = u8::from_str_radix(&h[2..4], 16).ok()?;
    let b = u8::from_str_radix(&h[4..6], 16).ok()?;
    Some((r as f64, g as f64, b as f64))
}

/// WCAG 相对亮度。
fn rel_luminance(rgb: (f64, f64, f64)) -> f64 {
    let f = |c: f64| {
        let c = c / 255.0;
        if c <= 0.03928 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * f(rgb.0) + 0.7152 * f(rgb.1) + 0.0722 * f(rgb.2)
}

/// WCAG 对比度（1.0 ~ 21.0）。
///
/// **为什么自己算**：GTK4 的 `gdk::RGBA` 没有对比度接口，而审计（阶段 73 /
/// P1-10）要求"四套主题各加对比度断言" ⇒ 得有个**能单测的纯函数**（单测里
/// 没有显示服务，问不了系统主题）。
pub fn contrast_ratio(a: &str, b: &str) -> f64 {
    let (Some(x), Some(y)) = (parse_hex_rgb(a), parse_hex_rgb(b)) else {
        return 0.0;
    };
    let (l1, l2) = (rel_luminance(x), rel_luminance(y));
    let (hi, lo) = if l1 > l2 { (l1, l2) } else { (l2, l1) };
    (hi + 0.05) / (lo + 0.05)
}

/// 把前景色往背景色混（`t` = 往背景混的比例：0 = 原色，1 = 全背景）。
///
/// **pub**：药丸底色（[`pill_bg_hex`]）这类「cairo/Pango 自绘要 hex」的
/// 场景也用同一套混法——CSS 里 `mix()` 与这里必须一个口径，不然
/// widget 药丸与表格药丸差一档色。
pub fn mix_hex(fg: &str, bg: &str, t: f64) -> String {
    let (Some(f), Some(b)) = (parse_hex_rgb(fg), parse_hex_rgb(bg)) else {
        return fg.to_string();
    };
    let c = |f: f64, b: f64| (f + (b - f) * t).round().clamp(0.0, 255.0) as u8;
    format!("#{:02x}{:02x}{:02x}", c(f.0, b.0), c(f.1, b.1), c(f.2, b.2))
}

/// 给「跟随系统」算一个**读得清**的次要文字色。
///
/// ⚠️ **不能直接用系统的 `insensitive_fg_color`**（阶段 73 / 审计 P1-10）：
/// 那个色是"控件**禁用**时"用的，Adwaita 浅色下大约 `#8e8e8e` ⇒ 白底上只有
/// **3.03:1**，低于 WCAG AA 正文的 4.5:1 ⇒ 表单标签、欢迎页快捷键、空态
/// 副标题这些**要读的文字**全都偏淡（实测截图里说明文字最深也就 `#8e8e8e`）。
///
/// 现在改成：从正文色出发往背景色混，混到**对比度还够 4.5:1** 为止 ⇒
/// 依然是"淡"的（比正文淡），但读得清。文字可能落在窗口底色（bg）或输入框
/// 底色（base）上 ⇒ **两个底色都要满足**（取更差的那个）。
///
/// 正文色本身都不够 4.5:1 时（极怪的主题）就退回正文色——那已经是最优解。
pub fn dim_for(fg: &str, bgs: &[&str]) -> String {
    let worst = |c: &str| -> f64 {
        bgs.iter()
            .map(|b| contrast_ratio(c, b))
            .fold(f64::INFINITY, f64::min)
    };
    if bgs.is_empty() || worst(fg) < CONTRAST_AA {
        return fg.to_string();
    }
    // 二分找**最大的**混合比例（混得越狠越淡，但要留得住 4.5:1）
    let bg = bgs[0];
    let (mut lo, mut hi) = (0.0f64, 1.0f64);
    let mut best = fg.to_string();
    for _ in 0..24 {
        let mid = (lo + hi) / 2.0;
        let cand = mix_hex(fg, bg, mid);
        if worst(&cand) >= CONTRAST_AA {
            best = cand;
            lo = mid;
        } else {
            hi = mid;
        }
    }
    best
}

/// 把一个颜色**调到**对若干个底色都有 ≥4.5:1 的对比度（不够就往黑/白那边混）。
///
/// ⚠️ **为什么需要**：阶段 204 的「端口蓝」是**一组固定的蓝**（Davish 那个
///   味道）⇒ 但「跟随系统」时底色深浅不可知 ⇒ 固定的那组蓝在某个底色上
///   可能不够读 ⇒ 按底色调一档（**保色相**，只动明暗）。
///
/// ⚠️ **为什么按「最差的那个底色」判**：文字可能落在窗口底色（bg）也可能落在
///   输入框底色（base）上 ⇒ 两个都要够（与 [`dim_for`] 同一个口径）。
fn ensure_aa_against(color: &str, bgs: &[&str]) -> String {
    let worst = |c: &str| -> f64 {
        bgs.iter()
            .map(|b| contrast_ratio(c, b))
            .fold(f64::INFINITY, f64::min)
    };
    if bgs.is_empty() || worst(color) >= CONTRAST_AA {
        return color.to_string();
    }
    // 底色暗 ⇒ 往白里混；底色亮 ⇒ 往黑里混。
    let dark_bg = rel_luminance(parse_hex_rgb(bgs[0]).unwrap_or((0.0, 0.0, 0.0))) <= 0.179;
    let target = if dark_bg { "#ffffff" } else { "#000000" };
    // 二分找**最小**的混合比例（混得越少越保真）。
    let (mut lo, mut hi) = (0.0f64, 1.0f64);
    let mut best = target.to_string();
    for _ in 0..24 {
        let mid = (lo + hi) / 2.0;
        let cand = mix_hex(color, target, mid);
        if worst(&cand) >= CONTRAST_AA {
            best = cand;
            hi = mid;
        } else {
            lo = mid;
        }
    }
    best
}

fn solid_color_pair(bg: &str, preferred_fg: &str) -> (String, String) {
    if contrast_ratio(bg, preferred_fg) >= CONTRAST_AA {
        return (bg.to_string(), preferred_fg.to_string());
    }
    let alternate = if preferred_fg == "#000000" {
        "#ffffff"
    } else {
        "#000000"
    };
    if contrast_ratio(bg, alternate) >= CONTRAST_AA {
        return (bg.to_string(), alternate.to_string());
    }
    let fg = if contrast_ratio(bg, preferred_fg) >= contrast_ratio(bg, alternate) {
        preferred_fg
    } else {
        alternate
    };
    let target = if rel_luminance(parse_hex_rgb(fg).expect("前景色是 hex")) > 0.179 {
        "#000000"
    } else {
        "#ffffff"
    };
    let (mut lo, mut hi) = (0.0f64, 1.0f64);
    let mut adjusted = bg.to_string();
    for _ in 0..24 {
        let mid = (lo + hi) / 2.0;
        let candidate = mix_hex(bg, target, mid);
        if contrast_ratio(&candidate, fg) >= CONTRAST_AA {
            adjusted = candidate;
            lo = mid;
        } else {
            hi = mid;
        }
    }
    (adjusted, fg.to_string())
}

fn solid_state_bg(bg: &str, fg: &str, amount: f64) -> String {
    let target = if rel_luminance(parse_hex_rgb(fg).expect("前景色是 hex")) > 0.179 {
        "#000000"
    } else {
        "#ffffff"
    };
    solid_color_pair(&mix_hex(bg, target, amount), fg).0
}

/// 当前主题的次要文字色（CSS 里的 `pp_dim`）。
///
/// **用途**：冒烟/单测要能拿到"这个主题下说明文字到底是哪个色"来量对比度。
pub fn dim_hex() -> String {
    match current_theme() {
        // ⚠️ **固定主题从 [`Tokens`] 取**（阶段 200）：以前这里是**另抄一份**
        //   的 ⇒ 改 CSS 里的 `pp_dim` 时这里不会跟着变 ⇒ 自绘的次要文字
        //   跟 CSS 画的次要文字会差半档。
        Theme::System => system_dim().unwrap_or_else(|| "#5c636a".into()),
        t => tokens_for(t)
            .map(|k| k.dim.to_string())
            .unwrap_or_else(|| "#5c636a".into()),
    }
}

/// 当前主题的底色（CSS 里的 `pp_bg`）。
pub fn bg_hex() -> String {
    match current_theme() {
        Theme::System => system_bg().unwrap_or_else(|| "#f2f3f5".into()),
        t => tokens_for(t)
            .map(|k| k.bg.to_string())
            .unwrap_or_else(|| "#f2f3f5".into()),
    }
}

/// 次要文字色（行内地址、说明文字用的 markup 颜色）。
///
/// Pango markup 只吃颜色字符串，所以这里得把主题令牌"翻译"成 hex；
/// 「跟随系统」时按 [`dim_for`] 现算一个**读得清**的（不是系统的禁用色）。
pub fn muted_hex() -> String {
    dim_hex()
}

/// 当前主题下**端口映射**的颜色（阶段 204：CSS 里的 `pp_port`）。
///
/// ⚠️ **为什么单列一个令牌**：`accent` 是**选中/强调**色 ⇒ 端口再用它 ⇒
///   端口看着像「可点的链接」，跟选中态混 ⇒ 单开一个 `pp_port`。
pub fn port_hex() -> String {
    match current_theme() {
        // ⚠️ **「跟随系统」**：用一组固定的蓝，再按系统底色调到 ≥4.5:1。
        Theme::System => {
            let Some((_fg, bg, base)) = system_fg_bg() else {
                return "#2b6cb0".into();
            };
            let base_blue = if system_base_is_dark() {
                "#7fb3f0"
            } else {
                "#2b6cb0"
            };
            ensure_aa_against(&base_blue, &[&bg, &base])
        }
        // ⚠️ **固定主题从 [`Tokens`] 取**（阶段 200 的规矩：同一张表）。
        t => tokens_for(t)
            .map(|k| k.port.to_string())
            .unwrap_or_else(|| "#2b6cb0".into()),
    }
}

/// 当前主题的正文色（CSS 里的 `pp_fg`）。
///
/// **用途**：行内 markup 的**主标题**要显式上色。
/// ⚠️ 阶段 91a 的教训：行里的文字不能靠 GTK 的默认色——某些系统主题下
/// 那个默认色是白的（白底白字，字看着"没了"）。
pub fn fg_hex() -> String {
    match current_theme() {
        Theme::System => system_fg_bg()
            .map(|(fg, _, _)| fg)
            .unwrap_or_else(|| "#1f2328".into()),
        t => tokens_for(t)
            .map(|k| k.fg.to_string())
            .unwrap_or_else(|| "#1f2328".into()),
    }
}

/// 计数徽章的底色（CSS 里的 `pp_chip`）。
///
/// ⚠️ **徽章上的字用正文色，不用次要色**：徽章底色是"正文色往底色混
/// 0.86"来的（比底色深/浅一档），次要色压在这种底上只有 ~4.1:1
/// （低于 WCAG AA 的 4.5:1）⇒ 徽章里的数字读不清。正文色压上去
/// 恒 ≥ 4.5:1（底色夹在正文色与底色之间）。
pub fn chip_bg_hex() -> String {
    match current_theme() {
        Theme::System => system_fg_bg()
            .map(|(fg, bg, _)| mix_hex(&fg, &bg, 0.86))
            .unwrap_or_else(|| "#e8eaee".into()),
        // ⚠️ **固定主题从 [`Tokens`] 取**（阶段 200）：跟 CSS 里的 `pp_chip`
        //   必须是同一个值（单测 `徽章底色与调色板一致` 钉着）。
        t => tokens_for(t)
            .map(|k| k.chip.to_string())
            .unwrap_or_else(|| "#e8eaee".into()),
    }
}

/// 状态色当**文字色**用时的颜色（阶段 205）——**保证 ≥4.5:1**。
///
/// ⚠️ **为什么需要**：状态色本来是给**底色**用的（药丸/徽章都把它混淡了
///   当底）⇒ 阶段 205 把它直接当**文字色**（Davish 那个「运行中」绿字）
///   ⇒ **有的组合不够 AA**：实测**暗色主题**的 `pp_err`（`#c74743`）压窗底
///   只有 **3.70:1** ⇒ 读不清 ⇒ 这里按底色调一档（**保色相**，只动明暗）。
///
/// ⚠️ **判据按「最差的那个底色」**：状态文字可能落在窗底（`pp_bg`）、
///   面板底（`pp_panel`）或卡片底（`pp_card`）上 ⇒ 三个都要够
///   （与 [`dim_for`] 同一个口径）。
///
/// ⚠️ **为什么不是新令牌**：新令牌要**手挑三套主题 × 三个状态 = 9 个值**
///   ⇒ 迟早跟实际底色对不上 ⇒ 这里**现算**（一个公式 ⇒ 一处事实）。
pub fn status_text_hex(s: State) -> String {
    let bg = bg_hex();
    let panel = panel_hex();
    let card = card_hex();
    let raw = state_hex(s);
    ensure_aa_against(&raw, &[&bg, &panel, &card])
}

/// 状态药丸的**底色**（`#rrggbb`）＝状态色往**面板底色**混 0.84。
///
/// ⚠️ **谁在用**：**传输队列的计数徽章**（CSS `.pp-pill-ok/-warn/-err`，
///   同一配方 `mix(@pp_xx, @pp_panel, 0.84)`）⇒ 这个函数是那份配方的
///   **Rust 孪生**（单测靠它算对比度）。
///
/// ⚠️ **容器工作台的状态不再用药丸底**（阶段 205）：状态列改成
///   「**彩点 ＋ 彩色文字**」、详情页改成「**彩色字**」（Davish 那个观感）
///   ⇒ 状态色当**文字色**用 ⇒ 对比度由 [`status_of`] 那条单测钉着。
///
/// ⚠️ **药丸上的字必须用正文色**（[`fg_hex()`]），不能用状态色/次要色：
/// 与徽章（[`chip_bg_hex`]）同理——次要色压这种淡底只有 ~4.1:1，
/// 正文色压上去恒 ≥ 4.5:1（单测 `状态药丸的对比度够_aa` 钉着）。
pub fn pill_bg_hex(s: State) -> String {
    mix_hex(state_hex(s), &panel_hex(), 0.84)
}

thread_local! {
    /// 「跟随系统」时从系统样式取到的三个色（fg / bg / base）——**缓存**。
    ///
    /// ⚠️ **为什么必须缓存**：取一次要**造一个探针 Label**（`gtk::Label::new`
    ///   ⇒ GTK 对象只能在主线程建）⇒ 不缓存的话，**每画一行、每次刷新**
    ///   都要造一个控件（阶段 204 的端口蓝就是这么踩到的：一行一次）。
    /// ⇒ 改成「**切主题时取一次**」（[`refresh_system_colors`]）。
    static SYSTEM_COLORS: RefCell<Option<(String, String, String)>> = const { RefCell::new(None) };
}

/// 「跟随系统」时清掉**缓存的系统色**（切主题时调）。
///
/// ⚠️ **什么时候要清**：换主题 ⇒ 底色可能变了（从浅色主题切回「跟随系统」
///   ⇒ 系统底色跟缓存的不一样）⇒ 不清就会拿旧值算对比度。
pub(crate) fn refresh_system_colors() {
    SYSTEM_COLORS.with(|c| *c.borrow_mut() = None);
}

/// 「跟随系统」下的（正文色，窗底色，输入面底色）。
fn system_fg_bg() -> Option<(String, String, String)> {
    if let Some(v) = SYSTEM_COLORS.with(|c| c.borrow().clone()) {
        return Some(v);
    }
    let v = system_fg_bg_raw()?;
    SYSTEM_COLORS.with(|c| *c.borrow_mut() = Some(v.clone()));
    Some(v)
}

/// 真去系统样式里取色（**每次都造探针** ⇒ 只在缓存 miss 时调）。
fn system_fg_bg_raw() -> Option<(String, String, String)> {
    if !gtk::is_initialized_main_thread() || gdk::Display::default().is_none() {
        return None;
    }
    let probe = gtk::Label::new(None);
    let sc = probe.style_context();
    let hex = |n: &str| sc.lookup_color(n).map(|c| rgba_hex(&c));
    let bg = hex("theme_bg_color")?;
    let fg = hex("theme_fg_color")?;
    let base = hex("theme_base_color").unwrap_or_else(|| bg.clone());
    Some((fg, bg, base))
}

fn system_bg() -> Option<String> {
    system_fg_bg().map(|(_, bg, _)| bg)
}

/// 「跟随系统」主题下的次要文字色（≥ 4.5:1）。
fn system_dim() -> Option<String> {
    let (fg, bg, base) = system_fg_bg()?;
    Some(dim_for(&fg, &[&bg, &base]))
}

/// 主题切换后让侧边栏重画行内灰字。
pub(crate) fn refresh_sidebar() {
    crate::sidebar::refresh_theme();
}

/* ---------------- 语法高亮配色 ---------------- */

/// 语法高亮用的一组颜色。
///
/// **为什么单独一份而不是走 CSS**：GTK4 的 `GtkTextTag` 只认字面颜色
/// （`foreground` 属性收字符串），没有 CSS class——没法像其它控件那样
/// 写成 `.pp-tok-keyword { color: … }` 让主题自动接管。所以颜色在这里
/// 按主题算好，建 tag 时写死；切主题时重建一遍 tag 即可。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SynColors {
    /// 不着色的普通文字（用正文色）
    pub plain: &'static str,
    pub keyword: &'static str,
    pub string: &'static str,
    pub comment: &'static str,
    pub number: &'static str,
    pub type_: &'static str,
    pub literal: &'static str,
    pub var: &'static str,
    pub func: &'static str,
    pub meta: &'static str,
    pub tag: &'static str,
    pub attr: &'static str,
    pub heading: &'static str,
    pub strong: &'static str,
    pub emph: &'static str,
    pub add: &'static str,
    pub del: &'static str,
}

/// 深色底（One Dark 味）。
const SYN_DARK: SynColors = SynColors {
    plain: "#dcdfe4",
    keyword: "#c678dd",
    string: "#98c379",
    comment: "#7f848e",
    number: "#d19a66",
    type_: "#56b6c2",
    literal: "#e5c07b",
    var: "#e06c75",
    func: "#61afef",
    meta: "#c678dd",
    tag: "#e06c75",
    attr: "#d19a66",
    heading: "#61afef",
    strong: "#e5c07b",
    emph: "#c678dd",
    add: "#98c379",
    del: "#e06c75",
};

/// 浅色底（One Light 味）：颜色要压得够深，白底上才看得清。
const SYN_LIGHT: SynColors = SynColors {
    plain: "#1f2328",
    keyword: "#a626a4",
    string: "#50a14f",
    comment: "#9d9d9f",
    number: "#986801",
    type_: "#0184bc",
    literal: "#c18401",
    var: "#e45649",
    func: "#4078f2",
    meta: "#a626a4",
    tag: "#e45649",
    attr: "#986801",
    heading: "#4078f2",
    strong: "#c18401",
    emph: "#a626a4",
    add: "#50a14f",
    del: "#e45649",
};

/// 高对比主题（纯黑底）：全部用高饱和亮色。
const SYN_CONTRAST: SynColors = SynColors {
    plain: "#ffffff",
    keyword: "#ff7bff",
    string: "#55ff55",
    comment: "#b0b0b0",
    number: "#ffb86c",
    type_: "#66d9ef",
    literal: "#ffff55",
    var: "#ff79c6",
    func: "#8be9fd",
    meta: "#ff7bff",
    tag: "#ff79c6",
    attr: "#ffb86c",
    heading: "#8be9fd",
    strong: "#ffff55",
    emph: "#ff7bff",
    add: "#55ff55",
    del: "#ff79c6",
};

impl SynColors {
    /// 某个词法类别用哪种颜色。
    pub fn of(&self, tok: crate::panel::syntax::Tok) -> &'static str {
        use crate::panel::syntax::Tok;
        match tok {
            Tok::Plain => self.plain,
            Tok::Comment => self.comment,
            Tok::String => self.string,
            Tok::Number => self.number,
            Tok::Keyword => self.keyword,
            Tok::Type => self.type_,
            Tok::Literal => self.literal,
            Tok::Var => self.var,
            Tok::Func => self.func,
            Tok::Meta => self.meta,
            Tok::Tag => self.tag,
            Tok::Attr => self.attr,
            Tok::Heading => self.heading,
            Tok::Strong => self.strong,
            Tok::Emph => self.emph,
            Tok::Add => self.add,
            Tok::Del => self.del,
        }
    }
}

/// 某套主题下的语法高亮配色（纯函数，便于单测）。
pub fn syn_colors_for(t: Theme) -> SynColors {
    match t {
        Theme::Dark => SYN_DARK,
        Theme::Light => SYN_LIGHT,
        Theme::HighContrast => SYN_CONTRAST,
        // 「跟随系统」的底色不可知：问系统主题要 base 色，亮底用浅色配色、
        // 暗底用深色配色；问不到就按亮底（Adwaita 默认是亮底）。
        Theme::System => {
            if system_base_is_dark() {
                SYN_DARK
            } else {
                SYN_LIGHT
            }
        }
    }
}

/// 当前主题下的语法高亮配色。
pub fn syn_colors() -> SynColors {
    syn_colors_for(current_theme())
}

/// 当前主题下面板/行号栏的底色（`#rrggbb`）。
///
/// 与 CSS 里的 `@pp_panel` **保持一致**：行号栏的"影子字符"要画成这个
/// 颜色才隐形——GTK4 不吃前景色的 alpha（实测 alpha=0 的字照样画出来），
/// 只能用同色盖住。
pub fn panel_hex() -> String {
    match current_theme() {
        Theme::System => system_base_hex().unwrap_or_else(|| "#ffffff".into()),
        // ⚠️ **固定主题从 [`Tokens`] 取**（阶段 200）：跟 CSS 里的 `pp_panel`
        //   必须是同一个值 —— 药丸底色（`pill_bg_hex` 混的就是它）就靠这个
        //   与 CSS 画的药丸对得上。
        t => tokens_for(t)
            .map(|k| k.panel.to_string())
            .unwrap_or_else(|| "#ffffff".into()),
    }
}

/// 当前主题的**卡片面**（CSS 里的 `pp_card`）。
///
/// ⚠️ **为什么要有**（阶段 205）：状态文字可能落在**卡片**上 ⇒ 算对比度
///   时**卡片底也要算进去** ⇒ 暗色主题里卡片比面板**亮一档** ⇒ 漏了它
///   ⇒ 错误色压卡片底只有 4.08:1（实测，单测抓到的）。
pub fn card_hex() -> String {
    match current_theme() {
        // 「跟随系统」没有卡片色 ⇒ 退回面板色（跟 CSS 的 `pp_card` 同源：
        // 系统的 base 就是卡片面）。
        Theme::System => system_base_hex().unwrap_or_else(|| "#ffffff".into()),
        t => tokens_for(t)
            .map(|k| k.card.to_string())
            .unwrap_or_else(|| "#ffffff".into()),
    }
}

/* ---------------- 折线图（cairo 自绘）的颜色 ---------------- */

/// 折线图的**曲线颜色**（4 条，按顺序取）。
///
/// ⚠️ **为什么不能写死 RGB 常量**：容器工作台的监控曲线是 **cairo 自绘**
///   的 ⇒ **不过 CSS** ⇒ 写死的颜色在暗色主题下是「白底黑线」那种破相
///   （UI 审查 2026-11-18 D1/D3）。⇒ 曲线色也必须**跟主题走**。
///
/// ⚠️ **为什么每个主题给一套**：同一组颜色在亮底上要够深、在暗底上要够亮
///   ⇒ 一套颜色不可能同时够 ⇒ 按主题各给一套（对比度都 ≥ 3:1）。
pub fn chart_series_hexes() -> [&'static str; 4] {
    chart_series_hexes_for(current_theme())
}

/// 折线图的**曲线颜色**（**按主题给**；纯函数 ⇒ 能单测）。
///
/// ⚠️ **为什么拆出纯函数**：单测里没有 GTK ⇒ `current_theme()` 只能是
///   `System` ⇒ 没法验「换主题颜色真的变了」⇒ 纯函数能直接对比两套主题。
pub fn chart_series_hexes_for(t: Theme) -> [&'static str; 4] {
    match t {
        Theme::Dark => ["#58a6ff", "#56d364", "#f0883e", "#bc8cff"],
        Theme::Light => ["#0969da", "#1a7f37", "#bc4c00", "#8250df"],
        Theme::HighContrast => ["#4fc3ff", "#5cff9e", "#ffc44d", "#d59bff"],
        // ⚠️ **跟随系统**：看系统底色是亮是暗 ⇒ 借亮/暗那两套里的一套。
        Theme::System => {
            if system_base_is_dark() {
                ["#58a6ff", "#56d364", "#f0883e", "#bc8cff"]
            } else {
                ["#0969da", "#1a7f37", "#bc4c00", "#8250df"]
            }
        }
    }
}

/// 折线图的**网格线颜色**（半透明 ⇒ 画的时候自己调 alpha）。
pub fn chart_grid_hex() -> String {
    dim_hex()
}

/// 折线图的**坐标轴文字颜色**。
pub fn chart_axis_hex() -> String {
    fg_hex()
}

/// 「跟随系统」时系统主题的 base 色（CSS 里 `@pp_panel` 就是它）。
fn system_base_hex() -> Option<String> {
    if !gtk::is_initialized_main_thread() || gdk::Display::default().is_none() {
        return None;
    }
    let probe = gtk::Label::new(None);
    let sc = probe.style_context();
    sc.lookup_color("theme_base_color")
        .or_else(|| sc.lookup_color("theme_bg_color"))
        .map(|c| rgba_hex(&c))
}

/// 「跟随系统」时判断系统底色是亮是暗。
fn system_base_is_dark() -> bool {
    if !gtk::is_initialized_main_thread() || gdk::Display::default().is_none() {
        return false;
    }
    let probe = gtk::Label::new(None);
    let Some(c) = probe.style_context().lookup_color("theme_base_color") else {
        return false;
    };
    // 相对亮度：0.5 以下算暗底
    let lum = 0.2126 * c.red() + 0.7152 * c.green() + 0.0722 * c.blue();
    lum < 0.5
}

/// 终端配色方案。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Palette {
    /// 项目一直在用的深色（默认）
    #[default]
    Dark,
    Light,
    Solarized,
    HighContrast,
}

impl Palette {
    pub const ALL: [Palette; 4] = [
        Palette::Dark,
        Palette::Light,
        Palette::Solarized,
        Palette::HighContrast,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Palette::Dark => tr("深色（默认）"),
            Palette::Light => tr("浅色"),
            Palette::Solarized => "Solarized",
            Palette::HighContrast => tr("高对比"),
        }
    }

    pub fn parse(s: &str) -> Palette {
        match s {
            "light" => Palette::Light,
            "solarized" => Palette::Solarized,
            "contrast" => Palette::HighContrast,
            _ => Palette::Dark,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Palette::Dark => "dark",
            Palette::Light => "light",
            Palette::Solarized => "solarized",
            Palette::HighContrast => "contrast",
        }
    }

    /// (前景, 背景, 16 色 ANSI)
    pub fn colors(self) -> (&'static str, &'static str, [&'static str; 16]) {
        match self {
            Palette::Dark => (
                "#d9ded3",
                "#1c1f21",
                [
                    "#000000", "#cd3131", "#0dbc79", "#e5e510", "#2472c8", "#bc3fbc", "#11a8cd",
                    "#e5e5e5", "#666666", "#f14c4c", "#23d18b", "#f5f543", "#3b8eea", "#d670d6",
                    "#29b8db", "#ffffff",
                ],
            ),
            Palette::Light => (
                "#2e3436",
                "#fbfbfb",
                [
                    "#000000", "#c01c28", "#26a269", "#a2734c", "#12488b", "#a347ba", "#2aa1b3",
                    "#d3d7cf", "#555753", "#f66151", "#33d17a", "#e9ad0c", "#2a7bde", "#c061cb",
                    "#33c7de", "#eeeeec",
                ],
            ),
            Palette::Solarized => (
                "#93a1a1",
                "#002b36",
                [
                    "#073642", "#dc322f", "#859900", "#b58900", "#268bd2", "#d33682", "#2aa198",
                    "#eee8d5", "#002b36", "#cb4b16", "#586e75", "#657b83", "#839496", "#6c71c4",
                    "#93a1a1", "#fdf6e3",
                ],
            ),
            Palette::HighContrast => (
                "#ffffff",
                "#000000",
                [
                    "#000000", "#ff5555", "#55ff55", "#ffff55", "#5555ff", "#ff55ff", "#55ffff",
                    "#ffffff", "#808080", "#ff8080", "#80ff80", "#ffff80", "#8080ff", "#ff80ff",
                    "#80ffff", "#ffffff",
                ],
            ),
        }
    }
}

/* ---------------- 应用 ---------------- */

thread_local! {
    /// 当前注入的 provider：切主题时先摘旧的再挂新的。
    /// GTK 允许多个 provider 叠加，不摘的话两套 CSS 会打架。
    static PROVIDER: RefCell<Option<gtk::CssProvider>> = const { RefCell::new(None) };

    /// 当前生效的主题。`state_hex` 会被传输进度刷新（每秒多次）调用，
    /// 每次去读 settings.ini 是不可接受的；由 `apply` 负责维护。
    static CURRENT: std::cell::Cell<Theme> = const { std::cell::Cell::new(Theme::System) };
}

/// 当前生效的主题（不读磁盘）。
pub fn current_theme() -> Theme {
    CURRENT.with(|c| c.get())
}

/// 当前主题下的注册键，供 settings 使用（读磁盘，仅在切换时用）。
///
/// ⚠️ **阶段 233：新装默认固定浅色，老用户不动**。
/// - **没有 settings.ini** ⇒ 全新安装 ⇒ 默认 [`Theme::Light`]
///   （跟随系统的话，两端的配色会随各自的系统变 ⇒ 「像两个软件」）；
/// - **有 settings.ini 但没存过 `ui/theme`** ⇒ 老用户 ⇒ 维持
///   [`Theme::System`]（不擅自改他的观感）；
/// - 显式存过 ⇒ 一律按他存的值来。
///
/// ⇒ **只读不写**：绝不为了「统一」去改用户的配置文件。
fn saved_theme() -> Theme {
    default_theme_for(
        crate::settings::settings_file_exists(),
        crate::settings::get_str_opt("ui", "theme").as_deref(),
    )
}

/// **默认主题的纯逻辑**（不碰磁盘 ⇒ 直接单测）。
///
/// ⚠️ `saved` 是「用户存过的 `ui/theme`」：`None` = 从没存过。
///   ⚠️ 存了但值不认识（老版本写过的怪值）⇒ 走 `Theme::parse` 的兜底
///   ⇒ 仍是 `System`（**不改老用户的观感**）。
pub fn default_theme_for(has_settings_file: bool, saved: Option<&str>) -> Theme {
    match saved {
        Some(v) => Theme::parse(v),
        None => {
            if has_settings_file {
                Theme::System
            } else {
                Theme::Light
            }
        }
    }
}

use crate::i18n::tr;
use std::cell::RefCell;

/// 把主题装到当前 display 上。`Theme::System` = 摘掉 provider，还原成系统样式。
///
/// 返回是否真的装上了 CSS。`Theme::System` 依赖系统主题的语义色，某些平台
/// （Wayland / 设置门户）在首帧时主题还没解析出来，`system_tokens()` 会拿到
/// 空 → 整份 CSS 被跳过。调用方据此做短退避重试。
pub fn apply(t: Theme) -> bool {
    CURRENT.with(|c| c.set(t));
    // ⚠️ **系统色缓存要清**：换主题 ⇒ 底色可能变了 ⇒ 不清就会拿旧值算对比度。
    refresh_system_colors();
    let mut ok = false;
    // 无显示（不该发生）时静默跳过：总比 panic 好
    if let Some(display) = gdk::Display::default() {
        let old = PROVIDER.with(|p| p.borrow_mut().take());
        if let Some(p) = old {
            gtk::StyleContext::remove_provider_for_display(&display, &p);
        }
        // 必须用拼好骨架的 css_text：t.css() 里还是 BASE_PLACEHOLDER
        if let Some(css) = css_text(t) {
            let provider = gtk::CssProvider::new();
            provider.load_from_string(&css);
            gtk::StyleContext::add_provider_for_display(&display, &provider, PRIORITY_USER);
            PROVIDER.with(|p| *p.borrow_mut() = Some(provider));
            ok = true;
        }
    }
    // 状态点、队列失败色走的是 state_hex（markup / CellRenderer 只吃颜色字符串，
    // 不经过 CSS）。主题一换必须重刷，否则已连接状态还留着上一套主题的颜色。
    crate::tabs::refresh_theme_colors();
    // 侧边栏行内地址用的是 markup 灰字，同理
    refresh_sidebar();
    // ⚠️ **阶段 236：图标主题永远用随包那套**（用户 2026-12-15：「截图上好几个
    //   图标都没有」—— 顶栏那三颗是缺图占位符）。
    //   老做法是「跟随系统 ⇒ 连图标主题也交回系统」⇒ 系统那套里没有的名字
    //   就是**缺图占位符**（Papirus / bloom 这类主题不一定收全了 93 个）。
    //   ⇒ 图标是**我们用的那 93 个**，必须永远画得出来；主题档位只管配色/字体。
    //   ⚠️ 随包主题 `Inherits=Adwaita,hicolor` ⇒ 我们没有的名字照样回退到
    //     系统 ⇒ 「跟随系统」在**图标**上并没有损失（反而不再缺图）。
    crate::visual_assets::install_icon_theme();
    ok
}

/// 套用主题；系统主题尚未就绪时按短退避补几次。
///
/// 现场：首次启动（主题=跟随系统）滚动条等组件样式全部回落成系统默认，
/// 手动切一次主题再切回来就正常——说明首次 `apply` 太早，不是选择器问题。
fn apply_eventually(t: Theme, attempt: u32) {
    // 用户在这期间切了主题就不再补旧主题
    if theme() != t {
        return;
    }
    if apply(t) {
        return;
    }
    const DELAYS: [u64; 5] = [50, 120, 250, 500, 1000];
    if attempt as usize >= DELAYS.len() {
        return;
    }
    let delay = DELAYS[attempt as usize];
    gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(delay), move || {
        apply_eventually(t, attempt + 1);
    });
}

/// USER 优先级：盖过 Adwaita 的默认样式，但让位于用户自己写的 gtk.css。
///
/// ⚠️ **公开出来是为了让密度模块能断言优先级顺序**：
/// GTK4 里**跨 provider 不比特异性** ⇒ 密度 CSS（`density::PRIORITY`）
/// 必须比这个高，否则主题里 `treeview.view cell { padding }` 这类规则
/// 会把紧凑档的行高顶掉（切一次主题就失效）。
pub const PRIORITY_USER: u32 = 800;

/// 启动时套用已保存的主题/配色。
pub fn load_saved() {
    apply_eventually(theme(), 0);
    crate::tabs::sync_term_palettes();
}

pub fn theme() -> Theme {
    saved_theme()
}

pub fn set_theme(t: Theme) {
    crate::settings::set_str("ui", "theme", t.key());
    // 切到"跟随系统"时系统主题也可能尚未就绪：同样走带重试的入口
    apply_eventually(t, 0);
}

pub fn palette() -> Palette {
    Palette::parse(&crate::settings::get_str("ui", "term_palette"))
}

pub fn set_palette(p: Palette) {
    crate::settings::set_str("ui", "term_palette", p.key());
    crate::tabs::sync_term_palettes();
}

/* ---------------- CSS ---------------- */

/// `gdk::RGBA` → `#rrggbb`（CSS 里只用到不透明色）。
pub fn rgba_hex(c: &gdk::RGBA) -> String {
    let f = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", f(c.red()), f(c.green()), f(c.blue()))
}

/// 「跟随系统」时从当前 GTK 主题里读一组语义色，供**修复规则**使用。
///
/// 为什么要读而不是不注入：不注入的话，选中行仍是 Adwaita 的整行 accent 实底
/// （行内说明文字看不清）、滚动条拖块仍是主文字色。可我们又不想改用户主题的
/// 配色——所以只取它自己的颜色名，派生几个中间色（mix），再套一层小的修复
/// 规则。拿不到颜色名（非 Adwaita 系主题）时返回 None，退回"完全不动"。
fn system_tokens() -> Option<String> {
    // 构造控件前必须先有 GTK 与显示：单测在没有显示的环境里也会调到这里
    if !gtk::is_initialized_main_thread() || gdk::Display::default().is_none() {
        return None;
    }
    let probe = gtk::Label::new(None);
    let sc = probe.style_context();
    let hex = |n: &str| sc.lookup_color(n).map(|c| rgba_hex(&c));

    let bg = hex("theme_bg_color")?;
    let fg = hex("theme_fg_color")?;
    let base = hex("theme_base_color").unwrap_or_else(|| bg.clone());
    let border = hex("borders")
        .or_else(|| hex("unfocused_borders"))
        .or_else(|| hex("theme_base_color"))?;
    let accent = hex("theme_selected_bg_color")
        .or_else(|| hex("accent_bg_color"))
        .or_else(|| hex("theme_fg_color"))?;
    let on_accent = hex("theme_selected_fg_color")
        .or_else(|| hex("accent_fg_color"))
        .unwrap_or_else(|| "#ffffff".into());
    // ⚠️ **次要文字色不要用系统的 `insensitive_fg_color`**（阶段 73 / 审计
    // P1-10）：那是"控件**禁用**时"用的色，Adwaita 浅色下约 `#8e8e8e` ⇒
    // 白底上只有 3.03:1，低于 WCAG AA 正文的 4.5:1 ⇒ 表单标签、欢迎页
    // 快捷键、空态副标题这些**要读**的文字全都偏淡。
    // 现在按 [`dim_for`] 现算：从正文色往底色混，混到对比度还够 4.5:1 为止
    //（窗口底色与输入框底色两个都要满足）。
    let dim = dim_for(&fg, &[&bg, &base]);
    // GTK 默认主题有 success/warning/error 三个语义色；缺失时用一组
    // 在明暗底上都站得住的颜色兜底
    let ok = hex("success_color").unwrap_or_else(|| "#2e9e63".into());
    let warn = hex("warning_color").unwrap_or_else(|| "#b07d1a".into());
    let err = hex("error_color").unwrap_or_else(|| "#c0392b".into());
    // ⚠️ **阶段 204：端口映射的蓝**（「跟随系统」时用一组固定的蓝，
    //   再按系统底色调到 ≥4.5:1 ⇒ 底色深浅都能读）。
    let port = {
        let base_blue = if system_base_is_dark() {
            "#7fb3f0"
        } else {
            "#2b6cb0"
        };
        ensure_aa_against(&base_blue, &[&bg, &base])
    };
    let (accent, on_accent) = solid_color_pair(&accent, &on_accent);
    let (err, on_err) = solid_color_pair(&err, &on_accent);
    let accent_hover = solid_state_bg(&accent, &on_accent, 0.08);
    let accent_active = solid_state_bg(&accent, &on_accent, 0.16);
    let err_hover = solid_state_bg(&err, &on_err, 0.08);
    let err_active = solid_state_bg(&err, &on_err, 0.16);
    // 投影：跟固定主题同口径（浅色淡黑、深色加深）⇒ 三套固定主题 +
    // 跟随系统四条路的立体感一致。
    let shadow = if system_base_is_dark() {
        "rgba(0,0,0,0.55)"
    } else {
        "rgba(0,0,0,0.10)"
    };

    Some(system_define_colors(
        &[
            ("pp_bg", &bg),
            ("pp_panel", &base),
            ("pp_card", &base),
            ("pp_fg", &fg),
            ("pp_dim", &dim),
            ("pp_border", &border),
            ("pp_port", &port),
            ("pp_accent", &accent),
            ("pp_accent_hover", &accent_hover),
            ("pp_accent_active", &accent_active),
            ("pp_on_accent", &on_accent),
            ("pp_on_err", &on_err),
            ("pp_ok", &ok),
            ("pp_warn", &warn),
            ("pp_err", &err),
            ("pp_err_hover", &err_hover),
            ("pp_err_active", &err_active),
        ],
        &[
            ("pp_hover", "mix(@pp_fg, @pp_bg, 0.92)"),
            ("pp_accent_soft", "mix(@pp_accent, @pp_bg, 0.86)"),
            ("pp_scroll", "mix(@pp_fg, @pp_bg, 0.72)"),
            ("pp_chip", "mix(@pp_fg, @pp_bg, 0.86)"),
            ("pp_dim_sel", "@pp_fg"),
            ("pp_input", "mix(@pp_fg, @pp_bg, 0.94)"),
            ("pp_block", "mix(@pp_fg, @pp_bg, 0.94)"),
            ("pp_selected", "@pp_accent_soft"),
            ("pp_shadow", shadow),
        ],
    ))
}

/// 「跟随系统」的**颜色定义块**（一串 `@define-color`）。
///
/// ⚠️ **为什么抽成纯函数**：这段原来是一长串 `\` 续行拼出来的 ⇒ 手一抖就
///   能多打一个 `\`（2026-11-29 实测：写成 `;\n\\` ⇒ GTK 报
///   **「Theme parser error: Expected a valid selector」** ⇒ **整块颜色
///   都没了** ⇒ 界面直接花掉，而且**没有任何单测会发现**）⇒ 现在一行一行
///   拼 ⇒ 单测能查「每行都是 `@define-color 名 值;`、没有多余反斜杠」。
fn system_define_colors(solid: &[(&str, &str)], exprs: &[(&str, &str)]) -> String {
    let mut out = String::new();
    for (name, value) in solid.iter().chain(exprs.iter()) {
        out.push_str(&format!("@define-color {name} {value};\n"));
    }
    out
}

/// 「跟随系统」用的**修复规则**：只改对比度真正有问题的几处，不动按钮/输入框
/// 这些已经由系统主题画好的东西。
const FIX: &str = r#"
list > row:hover, listbox > row:hover { background-color: @pp_hover; }
list > row:selected, listbox > row:selected {
  background-color: @pp_selected;
  color: @pp_fg;
}
list > row:selected label, listbox > row:selected label { color: @pp_fg; }
list > row:selected .dim-label, listbox > row:selected .dim-label {
  color: @pp_dim_sel;
}
treeview.view:selected { background-color: @pp_selected; color: @pp_fg; }
/* 聚焦的那一行：实底 + on_accent 文字（同 BASE 那条）。 */
treeview.view:selected:focus {
  background-color: @pp_accent;
  color: @pp_on_accent;
}
scrollbar slider {
  background-color: @pp_scroll;
  min-height: 12px;
  min-width: 12px;
  border-radius: 6px;
}
scrollbar slider:hover { background-color: @pp_dim; }
"#;

/// 组件类：任何主题都该有的排版/小控件样式（只用 `@pp_*` 令牌，不写死颜色）。
const COMPONENTS: &str = r#"
.pp-section {
  /* P1b 字号刻度：caption 档（小灰字分组标题）。⚠️ 用 em 不用 pt ——
     pt 是绝对值，用户调系统字号时不跟着缩放。 */
  font-size: 0.85em;
  font-weight: 600;
  color: @pp_fg;
  opacity: 0.62;
  letter-spacing: 0.3px;
  margin-bottom: 6px;
}
.pp-hint { font-size: 0.95em; color: @pp_dim; }
/* ── P1b 字号刻度：语义档（跟 `theme::type_scale` 同源）──────────────
   GTK 的 CSS 没有字号变量（`@define-color` 只管颜色）⇒ 想用刻度要么
   写常量值、要么挂下面这几个类。⚠️ **只管语义档**：编辑器/ER 图的缩放
   档（`.pp-editor-zoom-*` / `.er-zoom-*`）是用户可调的绝对步进，不归这。 */
.pp-caption { font-size: 0.85em; }
.pp-body { font-size: 0.95em; }
.pp-subtitle { font-size: 1.15em; }
.pp-title { font-size: 1.3em; font-weight: 700; }
.pp-display { font-size: 1.5em; }
/* 内置查看/编辑器的行号栏：跟正文一个底色，**不画分隔线**——Zed、gedit、
   VS Code 都没有这条线，有了这道边框加上两栏之间的缝隙，整个行号栏看着
   就像"另一个窗口"。行号栏自己也不画滚动条（整屏只该有正文那一根）：
   实现上用 PolicyType::External 关掉，下面几条是兜底。
   ⚠️ **视觉基线 v1（阶段 200）**：底色改成**块面**（`@pp_block`）⇒
   编辑器是"嵌在页面里的一块"，跟 Davish 的日志块一个观感。 */
.pp-gutter { background-color: @pp_block; }
.pp-gutter-scroll scrollbar.vertical {
  min-width: 0; background: transparent; border: none; margin: 0; padding: 0;
}
/* 正文滚动区：底色跟行号栏一致，两者连成一片（不画边框、不留缝）
   ⚠️ **视觉基线 v1（阶段 200）**：底色是**块面**（`@pp_block`）⇒
   编辑器正文是一块"嵌在页面里的灰块"，跟 Davish 的日志区一致。
   ⚠️ **但滚动容器本身要用内容面色**（下面那条）：正文 TextView 自己画
   块面底 + 圆角 ⇒ 四角切掉的地方要露出**页面底**，否则圆角看不见
   （圆角处会露出同样颜色的块面 ⇒ 等于没圆角）。 */
.pp-editor-scroll { background-color: @pp_panel; }
/* 载入占位层（阶段 105）：双击远程文件后、内容到达之前盖在正文上的一层。
   ⚠️ **底色要跟正文一致**：底下那块空 TextView 要是露出来，用户会以为
   "编辑器已经开了但是空的"。
   ⚠️ **视觉基线 v1**：跟着正文一起改成块面。 */
.pp-placeholder { background-color: @pp_block; }
/* 读取失败的提示文字（阶段 105） */
.pp-err-text { color: @pp_err; }
/* 编辑器的**字号档**（阶段 84）：正文与行号栏**同一档**——
   行号栏靠"影子字符"把行高撑成和正文一致，字号不同步整个文件看着是歪的。
   中间那档（2）是默认。 */
.pp-editor-zoom-0 { font-size: 9pt; }
.pp-editor-zoom-1 { font-size: 10.5pt; }
.pp-editor-zoom-2 { font-size: 12pt; }
.pp-editor-zoom-3 { font-size: 14pt; }
.pp-editor-zoom-4 { font-size: 17pt; }
/* 内置编辑器的**工具栏**（阶段 84）：一行紧凑的按钮条。
   底色跟正文一致、下面一条细分隔线——像 gedit / VS Code 的编辑器头，
   但不抢正文的注意力。子标签里原先摆的是一块内层 HeaderBar（长得像
   窗口标题栏、其实操作的是子标签页），现在换成这条工具栏。 */
.pp-toolbar {
  background-color: @pp_panel;
  border-bottom: 1px solid @pp_border;
  padding: 3px 6px;
}
.pp-toolbar button { padding: 2px 5px; }
/* 查找/替换条（阶段 84）：贴在正文上头，底色跟窗口一致 + 一条分隔线。
   默认是收起来的（`set_visible(false)`），按 Ctrl+F / Ctrl+H 才出来。 */
.pp-findbar {
  background-color: @pp_bg;
  border-bottom: 1px solid @pp_border;
  padding: 4px 8px;
}
.pp-findbar entry { min-width: 160px; }
.pp-gutter-scroll scrollbar.vertical > trough {
  min-width: 0; background: transparent; border: none; margin: 0; padding: 0;
}
.pp-gutter-scroll scrollbar.vertical > slider {
  min-width: 0; min-height: 0; background: transparent; border: none; margin: 0;
}
/* 快捷键一览的键位列：等宽 + 加粗，扫读时先看到键位。
   不用 @pp_accent：高对比主题的 accent 是纯蓝，黑底上读不清。 */
.pp-key { color: @pp_fg; font-weight: 600; }
.pp-app-title { font-weight: 700; }
.pp-chip {
  border-radius: 6px;
  padding: 2px 8px;
  background-color: @pp_accent_soft;
  color: @pp_fg;
}
.pp-chip-warn { background-color: mix(@pp_warn, @pp_bg, 0.84); color: @pp_fg; }
.pp-chip-err { background-color: mix(@pp_err, @pp_bg, 0.82); color: @pp_fg; }
/* ── 设计令牌 v2 的原语类（2026-11-18 美化·地基批）────────────────
   以前形状/层级各写各的（菜单一套、空态一套、欢迎卡一套）⇒ 收成四个
   可复用原语：卡片 / 药丸 / 键帽 / 等宽。圆角尺度：卡片 10、键帽 5、
   药丸 999（胶囊）。卡片面用 @pp_card——暗色下比窗口底亮两档（三层：
   窗底 < 面板 < 卡片），浅色/高对比下与面板同值（没有第三层可分）。
   ⚠️ **阴影不给弹层**（X11 弹层不透明 ⇒ box-shadow 画成黑块，见
   AGENTS.md「弹层四脾气」）；卡片本批也只靠边框+圆角做层次。 */
.pp-card {
  background-color: @pp_card;
  border: 1px solid @pp_border;
  border-radius: 8px;
  padding: 10px 12px;
  /* P2a 轻投影：卡片从内容面上「浮」起来。
     ⚠️ **弹层绝对不能有这条**（X11 弹层不透明 ⇒ box-shadow 画成黑块，
     见 AGENTS.md「弹层四脾气」）⇒ 弹层那几条规则仍是 `box-shadow: none`。 */
  box-shadow: 0 1px 2px @pp_shadow;
}
/* 表面样块（阶段 175 / UI-08）：把「窗底 / 面板面」画成**看得见**的块。
   ⚠️ **只给画廊与文档用**（`examples/design_gallery.rs`）——业务页面不要
     拿它当卡片用（那会造成「同义类」）。 */
.pp-surface-bg { background-color: @pp_bg; border: 1px solid @pp_border; border-radius: 6px; }
.pp-surface-panel { background-color: @pp_panel; border: 1px solid @pp_border; border-radius: 6px; }
/* 欢迎页的**能力说明**（阶段 175 / UI-09，治 P2-1）。   ⚠️ **这一族故意「不像卡片」**：`.pp-card` 有底色 ＋ 边框 ⇒ 一眼看着就是
     能点的（真能点的「最近连接」就是那个样子）⇒ 用户点了没反应 ⇒
     审核 P2-1 说的「看起来能点但点不了」。
   ⇒ 说明区**没有底色、没有边框、没有 hover** ⇒ 一眼看出是「说明」。
   ⚠️ 真能点的东西另有其类（`button.pp-recent-card`，带 hover ＋ focus 环）。 */
.pp-cap { padding: 0; }
.pp-cap-icon { color: @pp_accent; }
.pp-cap-title { font-weight: 600; color: @pp_fg; }
.pp-cap-sub { font-size: 0.85em; color: @pp_dim; }
/* 状态药丸：底色 = 状态色往**面板色**混 0.84（与 Rust 侧 pill_bg_hex 同一
   口径——药丸多落在面板底上；徽章那族用的是窗底，不混着用）。
   文字用 @pp_fg ⇒ 对比度由 fg 守住，WCAG 单测钉着。圆点由渲染器自画
   （statuscell.rs），CSS 这层只管"胶囊"的形状。 */
.pp-pill {
  border-radius: 999px;
  padding: 1px 9px;
  color: @pp_fg;
}
.pp-pill-ok   { background-color: mix(@pp_ok,   @pp_panel, 0.84); }
.pp-pill-warn { background-color: mix(@pp_warn, @pp_panel, 0.84); }
.pp-pill-err  { background-color: mix(@pp_err,  @pp_panel, 0.82); }
/* 灰档：已停止 / compose 父行——中性徽章底（不是错误，别染红）。 */
.pp-pill-dim  { background-color: @pp_chip; }
/* 键帽：快捷键提示用（欢迎页、空态）。等宽 + 淡底 + 细边框 ⇒ 一眼是"按这个键"。 */
.pp-kbd {
  font-family: monospace;
  font-size: 0.95em;
  background-color: @pp_bg;
  border: 1px solid @pp_border;
  border-radius: 6px;
  padding: 0px 6px;
  color: @pp_dim;
}
/* 等宽文字：ID、端口、路径这类"技术值"——比例字体让人数错位。 */
.pp-mono { font-family: monospace; }
/* 路径输入框（本地/远端路径栏、容器文件页地址栏）：路径是「技术值」⇒ 等宽
   （跟 `.pp-mono` 同一族；单开一类是因为路径框另有输入框样式要叠加）。
   ⚠️ `font-family: monospace;` 这一种写法会被 `components_with_mono()` 按
     主题替换成随包等宽字族（System 主题留系统的）⇒ 别改写法。 */
.pp-path { font-family: monospace; }

/* ---- 左侧分组导航（阶段 201，对标 Davish 的侧栏） ----
   ⚠️ **选中底色用中性灰（`@pp_hover`）而不是强调蓝**：Davish 侧栏里选中项是
     一块**浅灰**（不是蓝底白字）⇒ 蓝色太抢眼、而且跟页签栏的强调色打架。
   ⚠️ **必须比通用规则更具体**：BASE 里有 `button:checked { background-color:
     @pp_accent; }`（0,1,1）⇒ 这里写 `.pp-nav-item:checked`（0,2,0）才赢得过
     它；同理 `button:checked label { color: @pp_on_accent; }`（0,1,2）要靠
     `.pp-nav-item:checked label`（0,2,1）压住（淡底 ⇒ 字要回正常色）。 */
/* ⚠️ **阶段 211：边框挪到**滚动容器**上**（原来在 `.pp-nav-rail` 上）。
   侧栏现在裹了一层竖向滚动容器（窗口矮的时候**滚**，而不是把标题压扁）
   ⇒ 边框留在内容里的话，**一滚动边框就跟着滚走了** ⇒ 右侧的分割线会时有时无。
   ⇒ 边框画在**滚动容器**上（它是固定的那一层）。 */
.pp-nav-scroll {
  background-color: @pp_bg;
  border-right: 1px solid @pp_border;
  min-width: 168px;
}
.pp-nav-rail {
  background-color: @pp_bg;
  min-width: 168px;
  padding: 6px 4px 10px 4px;
}
.pp-nav-item {
  background-color: transparent;
  background-image: none;
  border: none;
  box-shadow: none;
  border-radius: 6px;
  /* ⚠️ **高度一律用 `em`**（别写死 px）—— 阶段 60/214 的老教训：
     写死 px 的 min-height 会把**中文**削掉底下一横（中文 fallback 字体
     的 ascent/descent 比西文大 ⇒ 分配高度=自然高度时正好压在绘制边界上
     ⇒ 被裁；用户 2026-12-02 截图里「已停止」的「止」就少了那一横）。
     ⇒ 用 em ⇒ 跟着字号走 ⇒ 任何字号都不会削字。
     ⚠️ **数值不能低于 2.1em**（阶段 214 实测）：本机 10.5pt 字（1em=14px）
     ⇒ 分配高 24px(1.8em) / 26px(1.9em) / 27px(2.0em) **全都削字**，
     29px(2.1em) 才完整 ⇒ **2.1em 是下限**。
     ⇒ 这里取 **2.4em**（≈34px）：既在下限之上（留 5px 余量），
     又满足用户 2026-12-02 的「这部分的行高也放一下，现在有点挤」。
     ⚠️ **阶段 215**：紧凑／超紧凑档也统一取 2.4em（原来 2.2／2.1em
     正好卡在实测临界值上，GTK 实际分配还比 min-height 少约 2px ⇒
     「小字号 × 超紧凑」余量只剩 1.30 倍 ⇒ 又削字）⇒ 密度差异
     只留在 padding，不再压高度。 */
  padding: 0.2em 8px;
  min-height: 2.4em;
}
.pp-nav-item:hover { background-color: @pp_hover; }
.pp-nav-item:active { background-color: mix(@pp_fg, @pp_bg, 0.14); }
/* ⚠️ **必须带 `button.` 前缀**：Adwaita 给 `GtkToggleButton` 的默认样式类里
     就带 `flat` ⇒ BASE 里那条 `button.flat:checked { background-color:
     @pp_accent_soft; }`（特异度 0,2,1）**比** `.pp-nav-item:checked`
     （0,2,0）更具体 ⇒ 我们的规则**赢不了** ⇒ 选中项是**淡蓝底**而不是
     想要的灰底（实测像素 (232,240,252) = accent_soft）。
   ⇒ 写成 `button.pp-nav-item:checked`（0,2,1）⇒ 同特异度、写在后面 ⇒ 赢。 */
button.pp-nav-item:checked {
  /* ⚠️ **比 `@pp_hover` 再深一档**：`@pp_hover`（#eceef1）跟侧栏底
     （#f2f3f5）只差 6 级 ⇒ 肉眼看不出「选中的是哪一项」（实测像素）。
     Davish 的选中项是**明显的浅灰块** ⇒ 这里用「正文色往底色混 0.92」
     （= #e1e2e5）⇒ 差 17 级 ⇒ 一眼可见、但仍是中性灰（不是蓝）。 */
  background-color: mix(@pp_fg, @pp_bg, 0.92);
  color: @pp_fg;
}
button.pp-nav-item:checked label { color: @pp_fg; }
.pp-nav-item image.pp-nav-icon { color: @pp_dim; }
.pp-nav-item:checked image.pp-nav-icon { color: @pp_accent; }
/* 计数：右对齐的一列 ⇒ 扫一眼就知道哪一类多（文字长短不影响它的位置） */
.pp-nav-count {
  color: @pp_dim;
  font-size: 0.85em;
  font-family: monospace;
}
/* 「传输队列」按钮上的**角标**（阶段 102 + 2026-11-11 重做）。
   形状：**一个蓝圆（圆里写数字），外面套一圈在转的弧**。

   ⚠️ **三个部件各拿一个类**，颜色全从样式上下文的前景色读
      （`style_context().color()`）⇒ 换主题/换配色自动跟着换，
      Rust 里一份配色都不抄：

      | 部件 | 类 | 颜色 |
      |---|---|---|
      | 蓝圆（数字底） | `.pp-xfer-dot` | `@pp_accent` |
      | 转动的弧 | `.pp-xfer-ring` | `@pp_fg` |
      | 数字 | `.pp-xfer-num` | `@pp_on_accent` |

   ⚠️ **弧用中性前景色而不是强调色**：蓝圆本身就是强调色 ⇒ 弧也是强调色
      的话两者糊成一坨、看不出是「一个圈」⇒ 用中性前景色才看得出是套在
      蓝圆外面的一圈。

   ⚠️ **数字用 `@pp_on_accent`**（强调色上的文字色）⇒ 白字配蓝底，
      对比度跟主题走。 */
.pp-xfer-dot {
  color: @pp_accent;
}
.pp-xfer-ring {
  color: @pp_fg;
}
.pp-xfer-num {
  color: @pp_on_accent;
  font-size: 0.85em;
  font-weight: 700;
}
/* 传输队列按钮的**忙态**（阶段 102）：有东西在传。
   ⚠️ **别给这个按钮加 `flat`**：Adwaita 的 `button.flat` 是
   `background-color: transparent`，优先级比自定义类高 ⇒ 底色没了
   （`.pp-chip` 踩过同一个坑）⇒ 忙态时把 `flat` 摘掉再上这个类。 */
button.pp-xfer-busy {
  background-color: @pp_accent_soft;
  color: @pp_fg;
  border: 1px solid @pp_accent;
}
/* 凭据库状态标志：绿=已启用且加密（这是"一切正常"） */
.pp-chip-ok { background-color: mix(@pp_ok, @pp_bg, 0.84); color: @pp_fg; }
/* 凭据库状态标志（侧栏标题栏）：它是个**状态**，不是标题栏里的主按钮。
   以前直接用 `.pp-chip` 的 accent 底 ⇒ 整个标题栏最响的就是它
   （用户 2026-11-01 看侧栏截图说"有点丑"）⇒ 底色去掉，只留
   **彩色文字 + 一圈同色淡边框**：状态还在，但不抢戏。
   ⚠️ 状态类（`pp-chip-ok` / `-warn` / `-err`）**仍然挂在按钮上**
   （冒烟要数它们），这里用 `.pp-vault-badge.pp-chip-xx` 提一级
   specificity，只改文字/边框色，底色归透明。 */
.pp-vault-badge {
  background-color: transparent;
  border: 1px solid @pp_border;
  color: @pp_dim;
}
.pp-vault-badge.pp-chip-ok { color: @pp_ok; border-color: @pp_ok; }
.pp-vault-badge.pp-chip-warn { color: @pp_warn; border-color: @pp_warn; }
.pp-vault-badge.pp-chip-err { color: @pp_err; border-color: @pp_err; }
/* 条件条（阶段 84 改版）：**一行**的 `WHERE [输入框] ▾ ✕ | 排序 列▾ ↑`。
   ⚠️ **「WHERE」标签是蓝色的**：界面上有两个筛选（这个=服务端条件，
   旁边的「筛本页」=本地筛行），用户最常犯的错就是把两者当成一回事。
   标签 + 颜色就是用来一眼分开的（dbx 也是这么做的）。 */
.pp-condbar { padding: 1px 0px; }
.pp-condbar button, .pp-condbar entry { padding-top: 2px; padding-bottom: 2px; }
.pp-where-label {
  color: @pp_accent;
  font-weight: bold;
  /* 标签文字别被压扁（中文 + 英文混排时容易挤成竖排） */
  padding: 0px 2px;
}
/* 分段控件（阶段 49）：表设计器里的 `字段 | 索引 | 外键 | 触发器 | DDL`。
   是一排自己画的 ToggleButton（**不是** GtkStackSwitcher——它内部那排
   按钮是 homogeneous 的，每个按钮平分整行宽度，5 个按钮摊满 640px，
   看着像一排导航链接）。当前段用强调色底标出来。 */
.pp-segmented { background-color: @pp_card; border-radius: 8px; padding: 2px; }
.pp-segmented button {
  border-radius: 6px;
  border: none;
  background-color: transparent;
  color: @pp_dim;
  padding: 4px 14px;
  font-weight: 600;
  box-shadow: none;
  min-height: 26px;
  min-width: 0px;
}
.pp-segmented button:hover { background-color: @pp_hover; color: @pp_fg; }
/* 选中的那一段：底色用 accent_soft（不是实心 accent——整排实心太抢眼） */
.pp-segmented button:checked,
.pp-segmented button:checked:hover {
  background-color: @pp_accent_soft;
  color: @pp_fg;
}
/* ⚠️ **这里的文字要回正常色**：按钮里的文字是**独立的 label 节点** ⇒
   下面那条 blanket 规则 `label { color: @pp_fg }` 给了它显式颜色 ⇒
   按钮自己那条 `color: @pp_fg` 只是继承 ⇒ 而 `button:checked label`
   （强调底 ⇒ 白字）会盖住它 ⇒ **淡底 + 白字 = 看不清**。
   ⇒ 淡底的选中态都要在这里把 label 拉回正常色。 */
.pp-segmented button:checked label { color: @pp_fg; }
.pp-segmented button:focus-visible { outline: 2px solid alpha(@pp_accent, 0.55); }
/* 空态（阶段 51 结构化；**阶段 96 重新设计**）：工作台还没有任何页签时
   那一屏。
   阶段 51：原来是**一句居中的提示文字** + 一大片空白 ⇒ 改成一张"开始页"
     卡片（标题 / 副标题 / 连接按钮 / 快速开始）。
   阶段 96（用户 2026-11-01：「这个页面有点丑」）：那张卡**贴在主区左边**
     （GtkBox 里 halign=CENTER 根本不居中 ⇒ 卡片一直靠左）、标题居中而
     小节标题左对齐、按钮各按自己的文字宽度排成**锯齿**、快捷键提示跟
     工具栏上的一模一样 ⇒ 整张卡看着像"随手拼的"。
     现在：**真的居中**（dbui.rs 里左右各一个会伸展的撑杆）、全部左对齐、
     每行 = 图标 + 文字且**整列等宽**、快捷键提示删掉（工具栏上已有）。 */
.pp-empty {
  background-color: @pp_card;
  border: 1px solid @pp_border;
  border-radius: 12px;
  box-shadow: 0 1px 2px @pp_shadow;
  /* ⚠️ **宽度不能超过容器**（审计 P0-2，2026-10-30）：DB 工作台活在一块
     被 SFTP 面板挤过的窄区里（默认窗口 1200 宽 → 工作台只剩 630px，
     再扣掉对象树，主区 300px）。原来 padding 左右各 28px + min-width
     260px ⇒ 卡片本身就要 316px，比主区还宽 → **整张卡连同里面的主 CTA
     「新建数据库连接…」一起被裁**（用户以为功能坏了）。
     padding 收窄、min-width 降下来。⚠️ **GTK4 的 CSS 没有 `max-width`
     属性**（写了会报 "No property named max-width"，整条规则被丢弃）——
     所以上限只能靠**内容自己收窄**（副标题限宽 + 省略号）。
     ⚠️ **别写 min-width，也别把 padding 写在这一层**（阶段 96 实测）：
     ① GTK4 的 CSS `min-width` 量的是**内容盒**，而控件分配到的宽度是
        **含 padding 与边框**的 ⇒ 两者对不上 ⇒ GtkBox 按 min-width 摆位置、
        按实际宽分配 ⇒ 卡片偏出去十几像素；
     ② GtkBox 摆子控件时**按内容宽算位置**、却按**含 padding 的宽**分配
        ⇒ padding 写在这一层 ⇒ 卡片偏出去 padding/2（实测 16px）。
     ⇒ **padding 挪到内层**（`.pp-empty-inner`），这一层只留底色与边框
     （边框只差 1px，肉眼看不见）。 */
}
/* 内层：只管 padding（内容装在这里） */
.pp-empty-inner { padding: 18px 16px 16px; }
/* 标题 / 副标题：跟下面那一列行同靠左 */
.pp-empty-title { font-size: 1.15em; font-weight: 700; }
.pp-empty-sub { color: @pp_dim; font-size: 0.95em; margin-top: 2px; }
.pp-empty-hint { color: @pp_dim; font-size: 0.85em; margin-top: 14px; }
/* 一行 = 图标 + 文字，整列等宽（卡片是竖排 Box，子控件默认 FILL ⇒
   同一列的行拿到同样的宽度） */
.pp-empty-btn {
  padding: 6px 10px;
  margin-top: 3px;
  border-radius: 8px;
}
/* 主 CTA（新建连接）：实心强调色。
   ⚠️ **别给主按钮加 `flat`**：Adwaita 的 `button.flat` 是
   `background-color: transparent`，优先级比自定义类高 ⇒ 实心底没了
   （`.pp-chip` 踩过同一个坑）。实心底由 `button.pp-primary` 提供。 */
button.pp-empty-primary { margin-top: 6px; }
/* ---- 品牌页（阶段 97）----
   用户 2026-11-02：「不知道这里应该显示啥，或者显示个漂亮的 logo？图片？艺术字？」
   ⇒ 上面加一座"招牌"：**应用自己的图标 + 产品名 + 这一屏是什么**。
   招牌**居中**，下面才接左对齐的活 ⇒ 一眼能看出"这是谁的界面、我在干嘛"。 */
/* 分隔线：招牌与"手上的活"之间（没有它就成一坨）。
   ⚠️ 用 `gtk::Separator` 画的——自己拿空 Box 画的话，GTK4 **不画空 Box
   的背景**（实测：background-color 完全没生效 ⇒ 那条线根本看不见）。 */
/* chip：当前开着哪个库（**只表示状态、不可点**）。
   ⚠️ 别用 `flat` 那套按钮样式——那是一排"能点的行"。 */
.pp-empty-chip {
  background-color: @pp_bg;
  border: 1px solid @pp_border;
  border-radius: 8px;
  padding: 5px 10px;
  margin-top: 6px;
}
.pp-empty-chip-label { font-weight: 600; }
.pp-empty-chip-sub { color: @pp_dim; font-size: 0.85em; }
/* ER 图（阶段 19）：表框 / 列 / 标记。
   字号用 em / 相对值，跟着缩放档（.er-zoom-*）一起变——
   .er-table 上**不能**写死 font-size，否则会盖掉缩放档的继承。 */
.er-table {
  background-color: @pp_bg;
  border: 1px solid @pp_border;
  border-radius: 6px;
}
.er-table-title {
  background-color: @pp_accent_soft;
  font-weight: 700;
  padding: 3px 8px;
}
.er-col { padding: 0px 8px; }
.er-mark { font-size: 0.85em; color: @pp_dim; }
.er-type { font-size: 0.95em; color: @pp_dim; }
/* 缩放档：几何尺寸在 Rust 里算，字号在这里定（两者一起变才不失调） */
.er-zoom-0 { font-size: 8pt; }
.er-zoom-1 { font-size: 10.5pt; }
.er-zoom-2 { font-size: 15pt; }
.er-zoom-3 { font-size: 20pt; }
/* 侧边栏与内容区之间的界线：浅色主题下两侧都是白底，没这条线会糊成一片。
   ⚠️ 阶段 93：**整条侧栏一个底色**（跟窗口一致），里面的树透明——
   以前树是白卡片、上面是灰底，过滤框底下突然贴了块白板。 */
.pp-sidebar {
  /* ⚠️ **阶段 142：margin 从 `set_margin_*` 搬到这里** ⇒ 密度切换立即生效 */
  margin: 8px 4px 8px 6px;
  border-right: 1px solid @pp_border; background-color: @pp_bg;
}
.pp-sidebar treeview.view { background-color: transparent; }
/* ⚠️ 阶段 177：**侧边栏外壳**（主窗口左栏 = 页签 [连接 | 文件]）。
   - 页签栏要跟里面的内容**对齐**：内容（`.pp-sidebar`）自己带 8/4/8/6 的
     margin ⇒ 页签栏不给 margin 就会贴边、内容缩进 ⇒ 看着像两层不对齐；
   - Notebook 的 stack 默认是 `@pp_panel`（`notebook > stack` 那条规则）
     ⇒ 侧边栏里会多出一块**比窗口深的底色** ⇒ 压回 `@pp_bg`，
     跟 `.pp-sidebar` 一样（阶段 93 的决定：整条侧栏一个底色）。 */
.pp-sidebar-host > notebook > header { margin: 8px 6px 0 6px; }
.pp-sidebar-host > notebook > stack { background-color: @pp_bg; }
/* 分屏：活动面板描边（outline 不吃布局，不会把终端挤动） */
.pp-pane-active { outline: 1px solid alpha(@pp_accent, 0.55); outline-offset: -1px; }
/* 面板之间的分割线：2px 细线（悬停高亮，仍可拖动调宽窄） */
paned > separator {
  min-width: 2px; min-height: 2px; margin: 0; padding: 0;
  background-color: @pp_border;
}
paned > separator:hover { background-color: @pp_accent; }
/* 实心操作按钮：文字与图标是独立节点，必须显式跟随各自的语义前景色。 */
button.pp-primary, button.suggested-action {
  background-color: @pp_accent;
  color: @pp_on_accent;
  border-color: @pp_accent;
}
button.pp-primary { font-weight: 600; }
button.pp-primary:hover, button.suggested-action:hover {
  background-color: @pp_accent_hover;
}
button.pp-primary:active, button.suggested-action:active {
  background-color: @pp_accent_active;
}
button.destructive-action {
  background-color: @pp_err;
  color: @pp_on_err;
  border-color: @pp_err;
}
button.destructive-action:hover { background-color: @pp_err_hover; }
button.destructive-action:active { background-color: @pp_err_active; }
button:checked {
  background-color: @pp_accent;
  background-image: none;
  color: @pp_on_accent;
}
button:checked:hover { background-color: @pp_accent_hover; }
button:checked:active { background-color: @pp_accent_active; }
button.pp-primary label, button.suggested-action label,
button:checked label { color: @pp_on_accent; }
button.flat:checked label { color: @pp_fg; }
button.destructive-action label { color: @pp_on_err; }
button.pp-primary image, button.suggested-action image { color: @pp_on_accent; }
button.destructive-action image { color: @pp_on_err; }
button.pp-primary:disabled {
  background-color: @pp_hover;
  color: @pp_dim;
  border-color: @pp_border;
}
button.pp-primary:disabled label, button.pp-primary:disabled image { color: @pp_dim; }

/* 对话框底部动作区：统一尺寸、圆角与"主/次/危险"三级层次 */
.dialog-action-area {
  padding: 12px 16px 14px 16px;
  border-top: 1px solid @pp_border;
}
.dialog-action-area button {
  min-height: 34px;
  min-width: 64px;
  padding: 5px 16px;
  border-radius: 8px;
  border: 1px solid @pp_border;
  background-color: transparent;
  color: @pp_fg;
  font-weight: 600;
  box-shadow: none;
}
.dialog-action-area button:hover { background-color: @pp_hover; }
.dialog-action-area button:active { background-color: mix(@pp_fg, @pp_bg, 0.14); }
.dialog-action-area button:disabled { opacity: 0.45; }
.dialog-action-area button:focus-visible {
  outline: 2px solid alpha(@pp_accent, 0.55);
  outline-offset: 2px;
}
/* 对话框的**默认按钮**（回车按的那个）：画一道看得见的框。
   危险操作的默认往往是「取消」——它既不是强调色也不是危险色，
   跟旁边的按钮长得一模一样 ⇒ 用户看不出回车会按哪个（审计 P2-5/P2-6）。 */
.dialog-action-area button.pp-default {
  outline: 2px solid @pp_fg;
  outline-offset: 2px;
}
.dialog-action-area button.suggested-action {
  background-color: @pp_accent;
  border-color: @pp_accent;
  color: @pp_on_accent;
}
.dialog-action-area button.suggested-action:hover { background-color: @pp_accent_hover; }
.dialog-action-area button.destructive-action {
  background-color: @pp_err;
  border-color: @pp_err;
  color: @pp_on_err;
}
.dialog-action-area button.destructive-action:hover { background-color: @pp_err_hover; }

/* 文件列表专用：窄滚动条（横向只占 8px，不跟终端抢高度） */
.pp-thin-scrollbar scrollbar { background: transparent; border: none; margin: 0; min-width: 4px; min-height: 4px; }
.pp-thin-scrollbar scrollbar > trough {
  background: transparent; border: none; margin: 0; min-width: 4px; min-height: 4px;
}
.pp-thin-scrollbar scrollbar slider {
  min-width: 3px; min-height: 3px; border-radius: 3px; border: none;
  background-color: alpha(@pp_fg, 0.30);
}
.pp-thin-scrollbar scrollbar.vertical { min-width: 4px; }
.pp-thin-scrollbar scrollbar.horizontal { min-height: 4px; }
.pp-thin-scrollbar scrollbar.vertical slider { min-height: 36px; }
.pp-thin-scrollbar scrollbar.horizontal slider { min-width: 36px; }
.pp-thin-scrollbar scrollbar slider:hover { background-color: alpha(@pp_fg, 0.50); }

/* 文件列表的横向滚动条（**自己画的那条**，2026-11-10）
 *
 * ⚠️ **为什么自己画**：GTK 自带那条是 overlay（浮在内容上、鼠标蹭到底边
 *    才浮出来、只有 4px 粗）⇒ 用户反馈「远程文件列表下面的横向滚动条很难
 *    选中并拖动」。⇒ 横向改成 External（ScrolledWindow 不画它），自己在
 *    列表下面挂一条**常驻**的：12px 高、槽有底色、滑块够粗 ⇒ 一眼看得见、
 *    一把抓得住。
 */
scrollbar.pp-hscroll {
  min-height: 12px; background: transparent; border: none; margin: 0;
}
scrollbar.pp-hscroll > trough {
  background-color: alpha(@pp_fg, 0.10); border: none; border-radius: 6px;
  min-height: 6px; margin: 3px 4px;
}
scrollbar.pp-hscroll > slider {
  min-height: 6px; min-width: 40px; border-radius: 3px; border: none;
  background-color: alpha(@pp_fg, 0.38);
}
scrollbar.pp-hscroll > slider:hover { background-color: alpha(@pp_fg, 0.60); }

/* 文件名列专用：只滚名称文字（比横向滚动条细一点，但也要抓得住） */
scrollbar.pp-name-scroll { min-height: 10px; background: transparent; border: none; margin: 0; }
scrollbar.pp-name-scroll > trough {
  background-color: alpha(@pp_fg, 0.08); border: none; border-radius: 6px;
  min-height: 4px; margin: 3px 0;
}
scrollbar.pp-name-scroll slider {
  min-height: 6px; min-width: 40px; border-radius: 3px; border: none;
  background-color: alpha(@pp_fg, 0.35);
}
scrollbar.pp-name-scroll slider:hover { background-color: alpha(@pp_fg, 0.60); }

/* ---------------- 右键菜单（自建 Popover） ----------------
   终端右键菜单是 Popover + Box + Button，不是 PopoverMenu，所以系统主题不会
   给它任何"菜单感"：默认是一摞等宽居中按钮。这里用一套 .pp-menu-* 类补齐：
   圆角卡片、图标 + 左对齐文字、右侧快捷键/勾选、危险项红字。
   颜色只用 @pp_* 令牌，深色/浅色/高对比/跟随系统都能用。

   ⚠️ **弹层表面必须是不透明的**：GtkPopover 的表面在 X11 上是**不透明**
   的，没画到的像素会显示成**黑块**——原来这里写 transparent + 圆角，
   结果菜单四周（以及圆角外的那圈）是一圈黑框（2026-10 用户截图里能看到）。
   改成 @pp_panel（跟卡片同色）之后，黑边没了、圆角外的留白跟卡片融在一起。

   ⚠️ **box-shadow 也不能要**：GTK4 把弹层上的 box-shadow 画成**不透明**
   黑块（不是半透明投影），整张菜单会被一圈黑色矩形包住（实测 34px 宽）。
   去掉阴影后弹层表面 = 卡片本身，左对齐也就简单了（见 menu.rs 的
   CARD_CHROME）。 */
popover.pp-menu, popover.pp-menu.background {
  background-color: @pp_panel;
  border: none;
  box-shadow: none;
}
popover.pp-menu > contents {
  background-color: @pp_panel;
  border: 1px solid @pp_border;
  border-radius: 8px;
  padding: 6px;
  box-shadow: none;
}
.pp-menu-body { min-width: 236px; }
/* ---------------- 单元格的「原地膨胀」编辑区（阶段 227） ----------------
   双击长文本格弹出来的编辑区**不是一张卡片**，而是「那一格长大了一点」：
   细边、小圆角、无阴影、内边距收紧；动作按钮是小字平铺（默认按钮又高又带
   边框 ⇒ 一排四个摆在那儿就是「重」）。
   ⚠️ **别把 box-shadow 写回来**（GTK4 把它画成不透明黑块，见上面那段）。 */
popover.pp-cell-overlay, popover.pp-cell-overlay.background {
  background-color: @pp_panel;
  border: none;
  box-shadow: none;
}
popover.pp-cell-overlay > contents {
  background-color: @pp_panel;
  border: 1px solid @pp_border;
  border-radius: 6px;
  padding: 4px;
  box-shadow: none;
}
/* ⚠️ **阶段 231：浮层里那排小字按钮（pp-cell-action）的样式删了**——
   浮层现在**只剩编辑器**（提交＝Enter / 取消＝Esc）⇒ 那排按钮没了 ⇒
   样式也一起撤（别留死 CSS）。 */
label.pp-cell-title { font-size: 0.85em; }
button.pp-menu-item {
  background-color: transparent;
  background-image: none;
  border: none;
  border-radius: 6px;
  padding: 4px 10px;
  /* ⚠️ **高度必须跟字号走，不能写死 px**（用户 2026-10-29：右键菜单里
     「左右分屏」的「左」字**底下一横不见了**，顶栏菜单标题下半截也被削）。
     机制：GTK4 的 `GtkLabel` 在**分配高度小于文字的自然高度**时，
     直接把多出来的部分裁掉（不缩字、不换行）——底部那一横就这么没了。
     而这里的分配高度来自按钮的 `min-height`（GTK CSS 里是 **content box**，
     再加上下 padding）。写死 24px 时，本机字体的自然高度是 20px，
     看着富余 4px；可换个中文字体（fallback 字体的 ascent/descent 比西文大）
     或用户调大字号，自然高度就超过 24px → **削字**。
     写成 `em` 就跟着字号走，1.8em 足够容下中文 fallback 字体的行高
     （实测 Noto Sans CJK 的 ascent+descent ≈ 1.45em）。 */
  min-height: 1.8em;
  /* ⚠️ **菜单项比正文小一号**（用户 2026-10-28：「菜单的字体又有些大」）。
     菜单项是"内容"，正文是"内容"，顶栏菜单栏标题是"入口"——
     层级必须是 **标题 ≥ 正文 > 菜单项**，不然界面看着"标题比内容还小"。
     阶段 41 把菜单栏标题压到 0.88em、菜单项却留着默认 1em，正好反了，
     这次把两边一起摆正。 */
  font-size: 0.95em;
  color: @pp_fg;
  box-shadow: none;
}
button.pp-menu-item:hover { background-color: @pp_hover; }
/* 显式 hover 类：Popover 里按钮的 :hover 有时只更新 PRELIGHT 状态而不刷
   背景（文件面板右键菜单实测），menu.rs 的 Motion 控制器直接加这个类。 */
button.pp-menu-item.pp-menu-hover { background-color: @pp_hover; }
button.pp-menu-item:active { background-color: mix(@pp_fg, @pp_panel, 0.16); }
button.pp-menu-item:focus-visible {
  /* 键盘焦点用淡强调底，不画蓝框：鼠标点开时 GTK 也可能把首项设成
     focus-visible，蓝框看起来像“默认选中了第一项”。 */
  background-color: @pp_accent_soft;
  outline: none;
}
button.pp-menu-item .pp-menu-label { color: @pp_fg; }
button.pp-menu-item .pp-menu-accel { color: @pp_dim; font-size: 0.85em; margin-left: 18px; }
button.pp-menu-item image.pp-menu-icon { color: @pp_dim; }
button.pp-menu-item:hover image.pp-menu-icon { color: @pp_fg; }
button.pp-menu-item.pp-menu-hover image.pp-menu-icon { color: @pp_fg; }
button.pp-menu-item image.pp-menu-check { color: @pp_accent; }
button.pp-menu-item:disabled { opacity: 0.45; }
button.pp-menu-item.pp-menu-danger .pp-menu-label { color: @pp_err; }
button.pp-menu-item.pp-menu-danger image.pp-menu-icon { color: @pp_err; }
button.pp-menu-item.pp-menu-danger:hover { background-color: mix(@pp_err, @pp_panel, 0.88); }
button.pp-menu-item.pp-menu-danger.pp-menu-hover {
  background-color: mix(@pp_err, @pp_panel, 0.88);
}
/* 顶栏菜单栏（自绘）：一排 MenuButton，点开的是统一的 pp-menu 弹层。
   原来是原生 PopoverMenuBar——下拉是 gio::Menu 模型渲染的，跟终端右键
   菜单对不上（用户要求"所有菜单风格都要像终端右键菜单看齐"）。 */
.pp-menubar { margin: 0; }
button.pp-menubar-item {
  background-color: transparent;
  background-image: none;
  border: none;
  border-radius: 6px;
  /* ⚠️ **别太宽**（用户 2026-10-28："主菜单宽度有些太大"）：标题
     挤在顶栏，padding 是"看不见但占地方"的大头——Adwaita 默认按钮
     padding 左右各 12px，7 项就是 168px 的空白。阶段 40 收到 5px 后
     每项 43→35px、总宽 301→245px，用户反馈"看不出变化"——19% 的差别
     肉眼分辨不出来。阶段 41 因此把顶级菜单从 7 个减到 5 个（编辑并入
     终端、帮助并入工具），这里再把 padding / 字号各收一档做叠加。
     ⚠️ **字号别压过菜单项**（用户 2026-10-28：「菜单栏的字体有些小」）：
     菜单栏标题是"入口"、菜单项是"内容"，**标题要 ≥ 正文**，
     菜单项才是小一号的那个（见 `button.pp-menu-item` 的 font-size）。
     阶段 41 一度把标题压到 0.88em、比菜单项的 0.92em 还小——层级反了。 */
  padding: 1px 4px;
  /* ⚠️ **同理，高度跟着字号走**（用户 2026-10-29：顶栏菜单标题下半截被截断）。
     写死 20px 时，1em 的中文字体自然高度就有 22px → 顶栏标题天天少一截。
     详见 `button.pp-menu-item` 里那段说明。 */
  min-height: 1.8em;
  /* 标题与正文同大：菜单栏是"入口"，但也不该比正文还小——
     那会让顶栏那排字看着像"脚注"。 */
  font-size: 1em;
  color: @pp_fg;
  box-shadow: none;
}
button.pp-menubar-item:hover { background-color: @pp_hover; }
/* 顶栏菜单的键盘焦点：底色 + **看得见的框**。
   以前只写 `outline: none` ⇒ 键盘用户完全看不出焦点在哪（审计 P2-6：
   高对比主题下尤其要命）。框画在按钮内侧（offset 为负），不占布局。 */
button.pp-menubar-item:focus-visible {
  background-color: @pp_accent_soft;
  outline: 2px solid @pp_fg;
  outline-offset: -2px;
}
/* ⚠️ **别在这里写 `button.pp-menubar-item image { … }`**：弹层是挂在菜单栏
   按钮上的（`pop.set_parent(&btn)`），后代选择器会连弹层里的菜单图标
   一起命中——图标会凭空消失（实测踩过）。 */

separator.pp-menu-sep {
  min-height: 1px;
  margin: 5px 4px;
  background-color: @pp_border;
  border: none;
}
/* 分组标题 / 空状态：菜单里的小字，不抢行内容 */
.pp-menu-section {
  font-size: 0.85em;
  font-weight: 600;
  color: @pp_dim;
  margin: 6px 10px 2px 10px;
}
.pp-menu-empty { color: @pp_dim; margin: 8px 10px; }
/* 原生 PopoverMenu 若显式挂了 pp-menu 类（连接管理器 ⋯），也给同一张卡片。
   GTK 的模型菜单节点是 modelbutton，不能套 .pp-menu-item 的图标骨架，
   但可把内边距/圆角/悬停对齐到自绘菜单。 */
popover.pp-menu > contents { min-width: 236px; }
popover.pp-menu modelbutton {
  padding: 4px 10px;
  min-height: 24px;
  border-radius: 6px;
  /* 跟自绘菜单项同号（见 button.pp-menu-item）：原生菜单项不该比
     自绘的大一号，否则同一个菜单里两种字号。 */
  font-size: 0.95em;
}
popover.pp-menu modelbutton:hover { background-color: @pp_hover; }
popover.pp-menu separator { margin: 5px 4px; background-color: @pp_border; }

/* ⚠️ **阶段 142：这些留白从代码搬到了 CSS**。
   原因：GTK 里 **CSS provider 的优先级（USER=800）高于 widget 自己的
   inline style（APPLICATION=600）** ⇒ 把 `set_margin_*` 删掉、让 CSS 说了算，
   用户在「首选项 → 界面密度」里切档位时**立刻生效**；
   以前这些数值写死在代码里 ⇒ 切了密度界面纹丝不动。
   （margin 简写顺序 = 上 右 下 左，同 CSS。） */
.pp-form-box { margin: 16px; }
.pp-settings-root { margin: 16px 18px; }
.pp-setting-row { margin: 7px 12px; }
.pp-pane-toolbar { margin: 6px 4px 4px 6px; }
.pp-panel-head { margin: 6px 6px 2px 8px; }
.pp-term-status { margin: 4px 8px 2px 8px; }
.pp-sidebar-head { margin: 0 2px; }
.pp-dialog-root { margin: 14px 16px; }

/* ⚠️ **阶段 145/146b：跨格子拖放的反馈**。
   - `.pp-drop-caret`：拖到页签栏上时的**蓝色插入符**（竖着一条）；
   - `.pp-drop-frame`：**落点高亮框**（阶段 146b，照 xterminal）——
     **整块要落进去的区域亮起来** ⇒ 用户不用精准对准，而且框本身就是
     指引（一眼看出会落在哪儿）。⚠️ 用 `border` ＋ 半透明底色（不是实心）
     ⇒ 底下的内容还看得见（知道自己在往哪儿拖）。 */
.pp-drop-caret { background-color: @pp_accent; min-width: 3px; }
.pp-drop-frame {
  border: 3px solid @pp_accent;
  border-radius: 6px;
  background-color: alpha(@pp_accent, 0.22);
}
"#;

/// 共用骨架：只列需要改的属性，靠 `@define-color` 给整套配色命名。
const BASE: &str = r#"
/* 注意：这里**不要**再写「把 pp_bg 指向 @bg」这种别名定义。
   那三行会把每套主题自己定义的 pp_bg/pp_fg/pp_border 覆盖成对
   @bg / @fg / @border 的引用，而这三个名字在 GTK 默认主题里并不存在——
   实际解析结果退化成白色，于是"深色"主题的窗口底与文字全白、形同没生效。
   颜色只由各主题块定义，BASE 只负责使用。 */
window, .background { background-color: @pp_bg; color: @pp_fg; }

headerbar {
  background-color: @pp_bg;
  background-image: none;
  color: @pp_fg;
  border-bottom: 1px solid @pp_border;
  box-shadow: none;
  /* ⚠️ **左内边距**：顶栏最左边那颗是 GTK 的**窗口图标装饰位**
     （阶段 235 显式定死 decoration-layout ⇒ 图标在左、窗口按钮在右，
     两边平台观感一致）⇒ **系统主题不给内边距时**（Deepin 的主题就是）
     它会**贴着窗口左边缘**，看着像「溢出界面」（用户 2026-12-25 报）。
     ⇒ 自己定死，不靠系统主题 ⇒ 两边平台一致。
     ⚠️ **只补左边**：右边是窗口按钮（最小化/最大化/关闭），别动。 */
  padding-left: 14px;
}
headerbar .pp-app-title { font-weight: 700; color: @pp_fg; }

label, button, entry, checkbutton, radiobutton, treeview, textview,
menubutton, notebook, treeview.view {
  color: @pp_fg;
}

/* ⚠️ **给文字留"字形余量"**（用户 2026-10-29：右键菜单里「左右分屏」的
   「左」字**底下一横不见了**，顶栏菜单标题下半截也被削掉）。

   **机制**：GTK4 的 `GtkLabel` 在**分配高度恰好等于**文字的自然高度
   （ascent+descent）时，最后一行的字形正好压在绘制边界上——抗锯齿 +
   半像素落点，**底部那一横就被削掉了**。多一分余量就没这回事。
   而分配高度来自父容器的 `min-height`；之前那些值是**写死的 px**，
   字号一变（中文字体 fallback 的 ascent/descent 比西文大，
   用户再调个系统字号）自然高度就追上来，余量归零 → 削字。

   **为什么用 em**：写死的 px 跟不上字号；`em` 是"按当前字号留够空间"，
   1.7em 足够盖住中文 fallback 字体的行高（Noto Sans CJK 的
   ascent+descent ≈ 1.45em），还剩 ~0.25em 的余量。

   **为什么写在这几个选择器上**：Label 的 minimum 会顺着
   Label → 行 Box → 按钮 一路传上去，父容器因此**必须**给足高度，
   不管那个按钮的 `min-height` 写的是多少。
   ⚠️ **没有写成全局 `label { … }`**：全局规则会把每一个 Label（包括
   小 chip、分组标题）都抬高，界面变松；而且**一旦设了 min-height，
   Label 的 natural height 就被抬成这个值**，余量就没法量了
   （见 `examples/menu_fit_smoke.rs`：判定要用"同字号的对照 Label"
   才能量出纯文本高度）。 */
.pp-menu-label {
  /* ⚠️ **阶段 215**：1.7em → 1.9em。
     ⚠️ **阶段 216 更正**：这条**修不了**「中文细横画被抹掉」（那是 fontconfig
     的 hinting 干的，见 src/fontfix.rs）⇒ 这里只是**防挤压的安全余量**。 */
  min-height: 1.9em;
}
/* 原生 PopoverMenu 的菜单项文字（连接管理器 ⋯ 那种）——它们不是自绘的
   `.pp-menu-item`，得单独点名。 */
popover.pp-menu modelbutton label {
  /* ⚠️ **阶段 215**：1.7em → 1.9em（同上；⚠️ 阶段 216 已更正其作用）。 */
  min-height: 1.9em;
}
/* 通用兜底：按钮里的文字（对话框「保存修改」、**顶栏菜单标题**、页签标题…）
   ⚠️ **阶段 215：1.6em → 1.9em**。

   ⚠️⚠️ **阶段 216 更正**：这条规则**修不了**用户报的「中文被削一横」——
   那个的**真根因是 fontconfig 的 hinting**（1px 粗的中文细横画被对齐
   舍成 0 ⇒ 整条横画消失），**跟控件高度毫无关系**（实测：同一个标签
   min-height 19px 与 40px **渲染完全一样**）⇒ 真正的修法在
   **`src/fontfix.rs`**（只给含中日韩字形的字体关掉 hinting）。

   ⇒ 那这条规则还留着干什么？**当"防挤压的安全余量"**：
   父容器把标签压扁时，多一点余量 ⇒ 文字不会被挤掉半截
   （阶段 60 的老教训）。⚠️ **别再拿它当"削字已解决"的证据**。 */
button label {
  min-height: 1.9em;
}

/* GtkNotebook 的节点名是 notebook（类型选择器），`.notebook`（类选择器）
   匹配不到任何控件——这条曾经写成 `.notebook > header`，于是标签栏一直用
   Adwaita 的浅灰底，跟深色主题割裂。 */
notebook > header { background-color: @pp_bg; border-color: @pp_border; }
notebook > header > tabs > tab { color: @pp_fg; }
notebook > header > tabs > tab:checked { background-color: @pp_panel; }
notebook > header > tabs > tab:hover { background-color: @pp_hover; }
/* 页面区（标签内容）用面板色：不设的话 Adwaita 会给一层白色 base 底，
   深色主题下就是"黑壳子里的白纸" */
notebook > stack { background-color: @pp_panel; }

/* ⚠️ **阶段 151：编辑区那套 CSS 全删了**——「底部编辑区」退役 ⇒
   `.pp-editor-area` / `.pp-editor-tabs` / `.pp-editor-tab` /
   `.pp-editor-tab-active` / `.pp-editor-tab-name` / `.pp-editor-hint`
   **都没有控件在用了**（编辑器恒为格子里的页签 ⇒ 用普通页签样式）。 */

button, .circular, .flat {
  background-image: none;
  background-color: @pp_panel;
  border-color: @pp_border;
  color: @pp_fg;
}
/* ⚠️ **视觉基线 v1（阶段 200）：按钮要有圆角**。
   Davish 那种"浅灰圆角按钮"是它的气质的一半；我们以前全是直角 ⇒
   看着像一堆系统默认控件拼起来的。
   ⚠️ **必须排除 `.circular`**：那是圆形按钮（刷新之类）⇒ 给了 6px 圆角
     就变成"切了一刀的圆"，比直角还怪。
   ⚠️ **`.flat` 也要**：平面按钮虽然无边框，但悬停时有一块底 ⇒ 方角
     的底块跟周围的圆角元素不搭。 */
button:not(.circular) { border-radius: 6px; }
button:hover { background-color: @pp_hover; }
/* P1d 按下态：比 hover 再深一档（同一套 mix 口径，跟对话框按钮一致）。
   ⚠️ 实心按钮（`.pp-primary` / `button:checked`）的按下态另有
     `@pp_accent_active`，写在后面 ⇒ 那边赢，不会被这条盖掉。 */
button:active { background-color: mix(@pp_fg, @pp_bg, 0.14); }
button.flat:active { background-color: mix(@pp_fg, @pp_bg, 0.12); }
/* ── P1c 焦点环全覆盖 ──────────────────────────────────────────────
   以前只有分段控件 / 对话框 / 菜单 / 菜单栏 / 最近卡片 5 个家族有
   `:focus-visible` ⇒ 键盘 Tab 到普通按钮、输入框、树行上**完全看不出
   焦点在哪**（专业软件的基本功，也是可访问性）。
   ⚠️ **只画 `:focus-visible`**（键盘焦点），不画 `:focus`（鼠标点进去也算）
      —— 鼠标用户不需要一圈框。
   ⚠️ **`outline` 不吃布局**（不会把按钮挤动），比 border 安全。
   ⚠️ 与已有 5 个家族**同一套样式**（`alpha(@pp_accent, 0.55)` + 2px 偏移）
      ⇒ 键盘焦点全项目一个观感。 */
button:focus-visible,
entry:focus-visible,
spinbutton:focus-visible,
checkbutton:focus-visible,
radiobutton:focus-visible,
button.pp-nav-item:focus-visible,
button.pp-icon-btn:focus-visible,
button.flat:focus-visible {
  outline: 2px solid alpha(@pp_accent, 0.55);
  outline-offset: 2px;
}
/* 树/列表：焦点在**行**上（GTK 用 `:selected:focus` 表达）⇒ 焦点环画在
   行的底色外沿；`:focus-visible` 只在键盘导航时触发。 */
treeview.view:selected:focus-visible,
list > row:focus-visible,
listbox > row:focus-visible {
  outline: 2px solid alpha(@pp_accent, 0.55);
  outline-offset: -2px;
}
/* 输入框的焦点要更显眼一点（表单里最需要看清焦点）：加一道亮环 +
   边框跟着 accent 走。 */
entry:focus-visible, spinbutton:focus-visible {
  outline: 2px solid alpha(@pp_accent, 0.45);
  outline-offset: -1px;
  border-color: @pp_accent;
}
button:checked {
  background-color: @pp_accent;
  background-image: none;
  color: @pp_on_accent;
}
button.flat { background-color: transparent; border-color: transparent; }
button.flat:hover { background-color: @pp_hover; }
/* 平面开关按钮（隐藏文件 / 跟随目录）checked 时必须单独给底色与前景色：
   通用 `button:checked` 是「强调底 + on_accent 文字」，而 `.flat` 随后又把底
   改成透明——浅色主题下 on_accent 是白色，于是图标白字白底，按钮看着像空
   了一块。这里换成浅强调底 + 正常文字色，两种状态都看得见、也还能分辨。 */
button.flat:checked { background-color: @pp_accent_soft; color: @pp_fg; }
button.flat:checked:hover { background-color: mix(@pp_accent, @pp_bg, 0.80); }
/* ⚠️ **按钮里的文字是独立的 `label` 节点**（不是按钮自己画字）⇒ 上面那条
   blanket 规则 `label { color: @pp_fg }` 给它一个**显式**颜色 ⇒ 按钮自己
   那条 `color: @pp_on_accent`（选中态 / 主按钮）只是**继承**下去 ⇒ 被盖掉。
   ⇒ 浅色主题下就是「强调蓝底 + 深色字」，看不清（用户 2026-11-11 报：
   首选项里选中的「标准」「中」两个按钮）。
   ⇒ 这里给 label 节点**单独**定一条（`button:checked label` 的特异度
   高于 blanket 的 `label` ⇒ 赢）。 */
button:checked label,
button.suggested-action label,
button.pp-primary label {
  color: @pp_on_accent;
}
/* 平面按钮的选中态是「淡强调底 + 正常文字」⇒ 文字也得跟着正常色 */
button.flat:checked label { color: @pp_fg; }
/* ⚠️ **凡是「淡底」的选中态都要来一条**（白字压淡底 = 看不清）：
   上面 `button.flat:checked`、COMPONENTS 里的 `.pp-segmented button:checked`
   都是淡底 ⇒ 各自都要把 label 拉回正常色。实底（`button:checked`）才用
   on_accent（白字）。 */
/* 工具栏上的纯图标按钮：压到 30px 见方。
   结果表工具栏一排要放 5-8 颗（下一页/导出/编辑/插入/删除/保存/放弃），
   Adwaita 默认 padding 一颗就 40px 宽，右侧会被窗口切掉。文字改成图标后
   再压一压内边距，一整排才放得下。 */
button.pp-icon-btn {
  padding: 2px 4px;
  min-width: 30px;
  min-height: 30px;
}
entry, spinbutton {
  background-color: @pp_panel;
  color: @pp_fg;
  border-color: @pp_border;
}
/* ⚠️ **`.view` 会命中 TextView**（GTK4 里 GtkTextView 也带 `view` 样式类）
   ⇒ 它把**编辑器正文**设成了面板色（白）⇒ 块面失效（实测：文件查看窗里
   正文是白的，而日志块是灰的 —— 差别只在日志块有个专属类且写在后面）。
   ⚠️ **类选择器比节点选择器更具体**（`.view` 0,1,0 > `textview` 0,0,1）
     ⇒ 光在后面加 `textview` 规则**赢不了**。
   ⇒ 这里只点名要控制的两类；TextView 的底色交给下面那条 `textview` 规则。 */
treeview.view, iconview.view { background-color: @pp_panel; }
/* P2b 表格数字对齐：数字列用**等宽数字**（OpenType `tnum`）⇒ 同列数字
   上下对齐，扫读时位数一眼可比（VS Code / TablePlus / dbx 都是这个做法）。
   ⚠️ 只给树/列表（表格）：正文与编辑器里数字长短不一本来就该比例字体。
   ⚠️ `font-feature-settings` 是 GTK4 真支持的属性（gtkcssstylepropertyimpl.c
     注册了它；语法是 `"tnum"`，缺省即开）⇒ 不是「写了没人认」的假属性。
   ⚠️ **不动 line-height**：行高口径由 `density::row_padding()` 说了算
     （阶段 200/205），CSS 里再调会跟它打架，还会动摇「削字」防线。 */
treeview.view, iconview.view { font-feature-settings: "tnum"; }
/* ⚠️ **视觉基线 v1（阶段 200）：编辑器正文用块面**（`@pp_block`）。
   原来 textview 跟 `entry` 挤在同一条规则里 ⇒ 跟面板同色 ⇒ 编辑器
   跟页面**连成一片**，看不出"这是一块可以读代码/日志的地方"。
   Davish 的日志区是**浅灰块**浮在白页面上 ⇒ 这里同构。
   ⚠️ 单独一条（不放进上面那条）⇒ 优先级靠"更晚出现"取胜。
   ⚠️ **这里不设圆角**：编辑器是「行号栏 + 正文」并排 ⇒ 正文切角会在
     两块之间裂开一道白缝 ⇒ 整块保持矩形（跟 Zed / gedit / VS Code 一致）。
     要圆角的是**独立成块的日志区** ⇒ 见 `.pp-log-block`。 */
textview {
  background-color: @pp_block;
  color: @pp_fg;
  border-color: @pp_border;
}
/* 内置编辑器的正文（`fileedit.rs` 挂的类）：显式声明是**块面** ——
   免得将来又被某条更具体的规则盖掉（`.view` 那条就盖过一次）。 */
.pp-editor { background-color: @pp_block; }
/* 日志块：Davish 的日志区是**浅灰圆角块**浮在白页面上。
   ⚠️ **正文自己画底 ⇒ 圆角被自己的矩形底盖掉**（实测：只给 TextView 设
     `border-radius` 时看不见圆角）⇒ **反过来**：外层容器画圆角底、内层
     正文透明。
   ⚠️ **为什么这能成**：GTK4 的 ScrolledWindow 会画自己的底色（带圆角），
     而 TextView 设透明后不再用自己的矩形底去盖住那个角。 */
/* ⚠️ **实测结论（阶段 200 用探针查过）**：
     ① TextView **自己画底**，内部**没有** viewport（`first_child` 为空）
        ⇒ `border-radius` 直接生效（16px 品红圆角清晰可见）；
     ② 但 TextView 的样式类里**有 `view`** ⇒ BASE 里那条 `.view`（类选择器）
        **排在后面就赢** ⇒ 编辑器正文曾被设成面板色（白）。
   ⇒ 下面这条要**排在 `.view` 之后**才生效（它在 COMPONENTS 段，BASE 之后）。
   ⚠️ **类选择器之间比的是「谁写在后面」**（同特异度），不是谁名字更长。 */
.pp-log-block {
  background-color: @pp_block;
  border-radius: 8px;
}
/* 日志块的滚动容器：块面底（万一 TextView 没铺满时不露白）。 */
.pp-log-scroll {
  background-color: @pp_block;
  border-radius: 8px;
}
/* ---- 值编辑器：一个**能打字**的字段（阶段 230）----
   ⚠️ **为什么不用块面（灰）**：块面在本程序里 = 「一块**只读**的内容」
     （代码 / 日志 / 文件正文）⇒ 值编辑器是**能改的**，却也是灰的 ⇒ 用户
     看着像**被禁用**（用户 2026-12-13 反馈：「灰色的编辑器感觉怪怪的，
     灰色一般是表示禁用吧」）。
   ⇒ **能改的时候用内容面（白）**，**只读的时候仍用块面（灰）** ⇒
     **灰 = 只读、白 = 能改**，一眼分得清。
   ⚠️ **放在 `.view` 之后**：TextView 的样式类里含 `view` ⇒ 同为类选择器
     ⇒ 谁写在后面谁赢（见上面 `.pp-log-block` 那条注释）。 */
.pp-value-input {
  background-color: @pp_panel;
  border-color: @pp_border;
}
/* 值编辑器的滚动容器：跟着正文走（不然白正文四周露一圈灰）。 */
.pp-value-scroll { background-color: @pp_panel; }
/* ---- 输入面（阶段 175 / UI-08）----
   ⚠️ **为什么单独一个面**：输入框跟面板**分开** ⇒ 一眼看出「这里能打字」。
   ⚠️ **只改 entry / spinbutton**：`.view` 是列表、textview 是编辑器 ⇒
     一起改会把侧栏列表与 SQL 编辑器的底色也换掉（老页面的既得视觉）。
   ⚠️ **放在上面那条之后**（同优先级 ⇒ 后者赢）。 */
entry, spinbutton { background-color: @pp_input; }
treeview.view { background-color: @pp_panel; }
/* ⚠️ **别给整棵树加 hover 底色**（阶段 93）：`treeview.view:hover` 是
   「指针在树上任意位置」⇒ 鼠标一进列表，**所有行**一起变灰——看着像
   「整块被选中」。GTK4 的 TreeView 没有「按行 hover」的 CSS 节点，
   行级高亮只能靠选中态。 */

/* ⚠️ **阶段 200：删掉了「treeview.view cell + padding」这条规则**。
   它**从来没有生效过**：GTK 4.18 的 TreeView 里没有 `cell` 这个 CSS 节点
   （横向 padding 也不起作用），行高由**单元格渲染器自己的 padding** 决定
   ⇒ 代码层 `density::row_padding()`（见 density.rs 里的实测记录）。
   ⇒ 以前这里写 4px 7px、density.rs 里还写着「紧凑会覆盖回 1px 4px」，
   两处都在描述一条**不存在**的规则 ⇒ 谁照着改行高，谁白改。
   ⇒ 现在删掉：**行高只有一个地方说了算** —— `density::row_padding()`。
   ⚠️ 上面刻意不把那条规则的原文抄进来（带花括号的完整写法）——
   免得下面的回归断言「CSS 里不许再出现它」把**注释**也命中了。 */

treeview header button, .treeview header button {
  /* ⚠️ **视觉基线 v1（阶段 200）：表头跟内容区同底色**。
     以前是 `@pp_bg`（窗底）⇒ 表头是**比表格内容更深的一块** ⇒ 一眼
     像"另一个区域"。Davish 的表头是**白底 + 灰色小字**，靠字色跟正文
     分层，不靠底色 ⇒ 现在跟内容区同底（`@pp_panel`）。
     ⚠️ 深色主题下这同样成立（表头跟内容区连成一片，靠灰字分层）。 */
  background-color: @pp_panel;
  border-color: @pp_border;
  /* 表头降半调：小一号的次要色 + 加粗 ⇒ 数据是主角，表头是标签。 */
  color: @pp_dim;
  font-weight: 600;
}

popover, modelbutton, .background.popover { background-color: @pp_bg; color: @pp_fg; border-color: @pp_border; }
/* GTK4 的弹层真正画底色的是内部 contents 节点：只改 popover 节点的话，
   深色主题下弹层仍是一张白纸（白底 + 浅色字，几乎读不出来）。 */
popover > contents, popover.background > contents {
  background-color: @pp_bg;
  color: @pp_fg;
  border-color: @pp_border;
}
popover > arrow { background-color: @pp_bg; border-color: @pp_border; }
modelbutton:hover { background-color: @pp_hover; }
/* 复选框/单选框：默认 Adwaita 的浅色方块压在深色弹层里像块白斑 */
checkbutton check, radiobutton radio {
  background-color: @pp_panel;
  border-color: @pp_border;
  color: @pp_accent;
}
checkbutton check:checked, radiobutton radio:checked {
  background-color: @pp_accent;
  border-color: @pp_accent;
  color: @pp_on_accent;
}

/* 选中态：**淡底 + 正常文字**，不用整行 accent 实底。
   整行实底会把行内说明文字（.dim-label）压成灰字压蓝底，几乎读不出来；
   实底只留给「聚焦的」树视图，作为"当前焦点在这里"的强提示。 */
/* GtkListBox 的节点名是 list：底色必须一起改，否则未选中的行会露出
   Adwaita 的白色 base（深色主题下就是浅灰字压白底，几乎读不出来）。 */
list, listbox { background-color: @pp_panel; }
list > row, listbox > row { background-color: transparent; }
/* 行里的**文字**：**所有**行都显式上前景色。
   ⚠️ 以前只给「选中行」的 label 上色（下面那条 `:selected label`）⇒ 没选中的
   行用的是 **GTK 的默认色**——在某些系统主题下那个色**是白的**（用户
   2026-11-01 报：首选项「终端」页四个配色名只剩第一行看得见，而那一行正好
   是**当前选中的**那行）。阶段 89 把「选中行」当事实来源去掉后
   （`SelectionMode::None`）**所有**行都没颜色了 ⇒ 必须给所有行上色。 */
list > row label, listbox > row label { color: @pp_fg; }
list > row:hover, listbox > row:hover { background-color: @pp_hover; }
list > row:selected, listbox > row:selected {
  background-color: @pp_selected;
  color: @pp_fg;
}
list > row:selected label, listbox > row:selected label { color: @pp_fg; }
list > row:selected .dim-label, listbox > row:selected .dim-label {
  color: @pp_dim_sel;
}
treeview.view:selected { background-color: @pp_selected; color: @pp_fg; }
/* 聚焦的那一行（键盘光标行）：**实底 + on_accent 文字**。
   ⚠️ 文字颜色要由**取色的一方**自己算对：文件名的单元格是我们自己画的
   （`panel::namecell`），它得把 `:focus` 状态也算进去，否则会拿
   `:selected` 的深色字画在实底上 = 蓝底黑字（用户 2026-11-11 报）。 */
treeview.view:selected:focus {
  background-color: @pp_accent;
  color: @pp_on_accent;
}

/* 侧栏标题栏的「＋新建」（阶段 92）。
   ⚠️ 不用 `list-add-symbolic`：symbolic 图标是细线条，浅色底上几乎看不见
   （用户 2026-11-01：「『＋』号是否可以搞得粗一点、明显一点」）⇒ 改用
   **全角文字加号**，各主题下都粗、都显眼。
   ⚠️ 高度用 em：字形余量跟着字号走（阶段 60 的坑——高度写死 px，用户调大
   字号时最后一行会被削掉半截）。 */
.pp-plus {
  font-size: 1.5em;
  font-weight: 700;
  color: @pp_fg;
  min-height: 1.25em;
}
button.pp-plus-btn:hover label.pp-plus { color: @pp_accent; }

/* 欢迎页（阶段 91）：标题 + 最近连接卡片。
   ⚠️ **卡片别加 `flat`**：Adwaita 的 `button.flat` 是
   `background-color: transparent`，优先级比自定义类高 ⇒ 加了卡片的底色和
   边框就没了（看着像没卡片，只剩一行字）。 */
button.pp-recent-card {
  background-color: @pp_card;
  border: 1px solid @pp_border;
  border-radius: 8px;
  padding: 8px 12px;
  box-shadow: 0 1px 2px @pp_shadow;
  /* 高度用 em：两行文字 + 内边距，字号变了余量也跟着变（阶段 60 的坑：
     高度写死 px 的话，用户调大字号时最后一行会被削掉半截）。 */
  min-height: 3.4em;
}
button.pp-recent-card:hover {
  background-color: @pp_accent_soft;
  border-color: @pp_accent;
  /* 悬停时投影加深一档 ⇒ 「抬起来」的暗示。 */
  box-shadow: 0 2px 6px @pp_shadow;
}
button.pp-recent-card:focus-visible {
  outline-style: solid;
  outline-width: 2px;
  outline-color: @pp_accent;
  outline-offset: 1px;
}
button.pp-recent-card label.pp-card-title { font-weight: 600; color: @pp_fg; }
button.pp-recent-card label.pp-card-sub { font-size: 0.85em; color: @pp_dim; }
button.pp-recent-card image.pp-card-arrow { color: @pp_dim; }
button.pp-recent-card:hover image.pp-card-arrow { color: @pp_accent; }

/* 滚动条拖块：次要控件，用中性色而不是主文字色（原来 28px 纯白/纯黑，
   在长列表旁边像一根实心杠）。 */
scrollbar { background-color: @pp_bg; }
scrollbar slider {
  background-color: @pp_scroll;
  min-height: 14px;
  min-width: 14px;
  border-radius: 999px;
}
scrollbar slider:hover { background-color: @pp_dim; }
scrollbar slider:active { background-color: @pp_accent; }

separator { background-color: @pp_border; min-width: 1px; min-height: 1px; }

tooltip { background-color: @pp_bg; color: @pp_fg; border-color: @pp_border; }
.dim-label { color: @pp_dim; }

/* 面包屑芯片（阶段 43）：对标 dbx 标签页下面那排
   `SQLite_du3h / test@main / 3 字段`——一眼看清"我在哪"。
   ⚠️ **别复用 `.pp-chip`**：那个类带着状态色语义（绿/黄/红，
   用来标「凭据库 未启用」），拿来标面包屑会看成"告警"。 */
.pp-crumb {
  background-color: @pp_hover;
  color: @pp_fg;
  border-radius: 999px;
  padding: 1px 8px;
  font-size: 0.85em;
}
/* 面包屑最后一片（"N 字段" / "N 列"）：是补充信息，压暗一点 */
.pp-crumb.pp-crumb-dim { color: @pp_dim; }

/* 底栏的**分隔竖线**（阶段 188：用户「这行显示的有些混乱」）。
 *
 * ⚠️ **为什么用 border 画、不用「│」字符**：字体不一定有那个字形
 *   （缺字形就是一块豆腐）⇒ 跟字体无关才稳。
 * ⚠️ **min-height 要给**：空 Label 的自然高度是 0 ⇒ 不给高度就**看不见**。 */
.pp-foot-sep {
  border-left: 1px solid @pp_border;
  min-width: 1px;
  min-height: 14px;
}

/* 错误提示（解锁失败、约束冲突…）。
 *
 * ⚠️ **不能用 GTK 内置的 `.error`**：Adwaita 写的是 `label.error`，但本项目
 * 上面有一条 `label, button, … { color: @pp_fg; }`（见 BASE 段），把
 * Adwaita 那条盖掉了——实际渲染出来错误提示是**正常前景色**，一点都
 * 不像错误。所以自带一个 `.pp-error`。
 */
label.pp-error { color: @pp_err; }

/* 端口映射清单的**状态列**（阶段 242）：一眼看出这条开着没。
 *
 * ⚠️ **颜色语义跟 `State`（成功/警告/错误）一致**：绿=在跑、黄=在但没跑、
 *   红=启动失败、灰=没开、正常色=已停用。
 * ⚠️ **别用 GTK 内置的 `.warning` / `.error`**：本项目 BASE 段有一条
 *   `label, button, … { color: @pp_fg; }`（见上）⇒ 内置类会被盖掉 ⇒
 *   自带 `.pp-state-*`。
 *
 * ⚠️⚠️ **选择器要写**两个**类**（`label.pp-map-status.pp-state-ok`）——
 *   这是**实测**出来的（阶段 242 踩到）：主题里有一条
 *   `listbox > row:selected label { color: @pp_fg; }`（两个元素 + 一个
 *   伪类）⇒ **只写一个类**（`label.pp-state-ok`）的选择器**压不过它** ⇒
 *   状态列**一直是普通色**（看着像没上色）。实测：
 *     `label.pp-t-a`        ⇒ 输（被行内那条盖掉）
 *     `label.pp-t-a.pp-t-b` ⇒ 赢 ✔
 *   ⇒ 标签上**同时挂两个类**（`pp-map-status` ＋ `pp-state-*`），选择器
 *   也**把两个类都写上** ⇒ 颜色才真的出来。
 */
label.pp-map-status.pp-state-ok   { color: @pp_ok; font-weight: 600; }
label.pp-map-status.pp-state-warn { color: @pp_warn; font-weight: 600; }
/* 「已停用」：比「未启用」**更重一点**（用户停过 ⇒ 不是从来没开过）⇒
   用前景色而不是次要色，但仍不带语义色（别看成告警）。 */
label.pp-map-status.pp-state-off  { color: @pp_fg; font-weight: 600; }
/* ⚠️ **失败态也照这个口径写两个类**（否则「启动失败」那行也是普通色）。 */
label.pp-map-status.pp-error      { color: @pp_err; font-weight: 600; }
"#;

/* ---------------- 视觉基线 v1：颜色令牌（阶段 200） ----------------

⚠️ **为什么把三套主题的色值收成一张表**（原来这里是三段各抄一遍的
   `@define-color` CSS 串）：

   **两份早就抄岔了，而且是静悄悄地岔**：CSS 里的浅色 `pp_panel` 是
   `#f7f8fa`，而 Rust 侧的 `panel_hex()` 返回 `#ffffff` ⇒ cairo 自绘的
   药丸底色（`pill_bg_hex` 混的是 `panel_hex`）跟 CSS 画的药丸底色
   **不是一个颜色**；`bg_hex()`（`#f3f4f6`）也跟 CSS 的 `pp_bg`
   （`#eceef1`）不是一回事。⇒ 自绘的东西跟 CSS 画的东西永远差半档，
   谁也说不清哪里不对，但看着就是"不协调"。

   ⇒ 现在**只留这一份表**：CSS 的 `@define-color` 段由它生成，Rust 侧的
   `bg_hex` / `panel_hex` / `chip_bg_hex` / `state_hex_for` 也从它取
   ⇒ **不可能再岔**（单测 `css_与_rust_侧同源` 钉着）。

⚠️ **浅色主题的取法**（视觉基线 v1，对标 Davish 的层次）：
   它的页面是**白**的，**块**（概览卡 / 日志块 / 侧栏）是**浅灰**的 ——
   块靠"比页面暗一档"浮出来，不是靠边框。而我们原来是
   `窗底 #eceef1 / 面板 #f7f8fa / 卡片 #ffffff` ⇒ 卡片是**白**的，
   跟内容面几乎同色 ⇒ **层次是扁的**（卡片浮不出来）。
   ⇒ 现在反过来：`窗底 #f2f3f5 / 面板 #ffffff / 卡片 #f4f5f7`
   —— 白内容区 + 浅灰块，块靠色差浮出来，**边框只留一丝**。
*/

//// 一套主题的**全部颜色令牌**。
///
/// ⚠️ **单一事实来源**：CSS 的 `@define-color` 段与 Rust 侧的
///   `bg_hex` / `panel_hex` / `chip_bg_hex` / `state_hex_for` **都从这里取**
///   ⇒ 不存在"CSS 一份、Rust 一份"的漂移（那正是阶段 200 之前的老毛病）。
pub struct Tokens {
    /// 窗底：窗口背景、侧栏、页签栏（最外层那一面）。
    pub bg: &'static str,
    /// 内容面：页面主体、表格、列表（Davish 的白纸）。
    pub panel: &'static str,
    /// 卡片面：概览卡、键值卡、药丸容器（浮在内容面上的块）。
    pub card: &'static str,
    /// 块面：代码块 / 日志块 / 编辑器正文（Davish 的日志区那种灰块）。
    pub block: &'static str,
    /// 正文色。
    pub fg: &'static str,
    /// 次要文字色（必须够 4.5:1，见 `固定主题的说明文字对比度够_aa`）。
    pub dim: &'static str,
    /// 选中行上的次要文字色（选中底色更深 ⇒ 文字要更深才读得清）。
    pub dim_sel: &'static str,
    /// 分割线 / 边框。
    pub border: &'static str,
    /// 悬停底色。
    pub hover: &'static str,
    /// **端口映射的蓝**（阶段 204：Davish 把「主机:容器」的映射染成蓝色）。
    ///
    /// ⚠️ **为什么不用 `accent`**：`accent` 是**选中/强调**色（选中行底色
    ///   就是它）⇒ 端口再用它 ⇒ 端口看着像「可点的链接」，跟选中态混。
    /// ⇒ 单开一个令牌。
    pub port: &'static str,
    /// 强调色。
    pub accent: &'static str,
    pub accent_hover: &'static str,
    pub accent_active: &'static str,
    /// 强调色**淡底**（选中段、淡强调按钮）。
    pub accent_soft: &'static str,
    /// 强调色上的文字色。
    pub on_accent: &'static str,
    /// 错误色上的文字色。
    pub on_err: &'static str,
    /// 滚动条滑块。
    pub scroll: &'static str,
    /// 中性徽章底。
    pub chip: &'static str,
    /// 语义色：成功 / 警告 / 错误（与 `State` 一一对应）。
    pub ok: &'static str,
    pub warn: &'static str,
    pub err: &'static str,
    pub err_hover: &'static str,
    pub err_active: &'static str,
    /// 输入面（输入框 / 搜索框）：跟内容面分开 ⇒ 一眼看出"这里能打字"。
    pub input: &'static str,
    /// 选中行底色。
    pub selected: &'static str,
    /// **投影色**（P2a，阶段 234）：卡片 / 对话框 / 工具窗的轻投影。
    ///
    /// ⚠️ **绝不给弹层加阴影**（X11 弹层不透明 ⇒ `box-shadow` 画成黑块，
    ///   见 AGENTS.md「弹层四脾气」）⇒ 弹层仍然 `box-shadow: none`。
    /// ⚠️ **深色主题下阴影本来就弱**（暗底上再压暗看不见）⇒ 那一层的
    ///   立体感靠「三层表面」（窗底 < 面板 < 卡片）本来就够，阴影只是
    ///   补一丝柔和。
    pub shadow: &'static str,
}

impl Tokens {
    /// 生成 CSS 的 `@define-color` 段。
    ///
    /// ⚠️ **顺序有意义**：`css_color_for_test` 靠**前缀**匹配找令牌
    ///   （`pp_accent` 是 `pp_accent_hover` 的前缀）⇒ 取第一个匹配 ⇒
    ///   `pp_accent` / `pp_dim` / `pp_err` 这几个**短名必须排在长名前面**。
    fn css_block(&self) -> String {
        let mut s = String::with_capacity(1024);
        for (name, value) in [
            ("pp_bg", self.bg),
            ("pp_panel", self.panel),
            ("pp_card", self.card),
            ("pp_block", self.block),
            ("pp_fg", self.fg),
            ("pp_dim", self.dim),
            ("pp_dim_sel", self.dim_sel),
            ("pp_border", self.border),
            ("pp_hover", self.hover),
            ("pp_port", self.port),
            ("pp_accent", self.accent),
            ("pp_accent_hover", self.accent_hover),
            ("pp_accent_active", self.accent_active),
            ("pp_accent_soft", self.accent_soft),
            ("pp_on_accent", self.on_accent),
            ("pp_on_err", self.on_err),
            ("pp_scroll", self.scroll),
            ("pp_chip", self.chip),
            ("pp_ok", self.ok),
            ("pp_warn", self.warn),
            ("pp_err", self.err),
            ("pp_err_hover", self.err_hover),
            ("pp_err_active", self.err_active),
            ("pp_input", self.input),
            ("pp_selected", self.selected),
            ("pp_shadow", self.shadow),
        ] {
            s.push_str(&format!("@define-color {name} {value};\n"));
        }
        s
    }
}

/// 深色：三层已经立住（窗底 < 面板 < 卡片）⇒ 视觉基线 v1 **只加块面**，
/// 其余不动。
const TOKENS_DARK: Tokens = Tokens {
    bg: "#17191c",
    panel: "#1e2124",
    card: "#26292e",
    /// 块面比面板**暗**一档（代码块是"嵌进去"的，不是浮出来）。
    /// ⚠️ **P2c 深色精修**：原来 `#191c1f` 与面板只差 Δlum 5.0（浅色那一档
    ///   是 10.1）⇒ 代码块 / 日志块在深色下**几乎看不出是块** ⇒ 压深到
    ///   Δlum ≈ 12（`#121519`）⇒ 「嵌进去」的深度一眼可辨。
    block: "#121519",
    fg: "#dcdfe4",
    dim: "#9aa0a6",
    dim_sel: "#aab2bb",
    border: "#3a3f47",
    hover: "#2f3339",
    port: "#7fb3f0",
    accent: "#3774c4",
    accent_hover: "#326db4",
    accent_active: "#2d64a5",
    accent_soft: "#253349",
    on_accent: "#ffffff",
    on_err: "#ffffff",
    scroll: "#454b54",
    chip: "#33383f",
    ok: "#2fa86b",
    warn: "#c98a1f",
    err: "#c74743",
    err_hover: "#b7413d",
    err_active: "#a93c38",
    input: "#141618",
    selected: "#253349",
    /// 深色下阴影本来就不明显（暗上压暗）⇒ 给足透明度，只求「柔和一丝」；
    /// 立体感主要靠三层表面（窗底 < 面板 < 卡片）。
    shadow: "rgba(0,0,0,0.55)",
};

/// 浅色：视觉基线 v1 的重点 —— **白内容区 + 浅灰块 + 一丝边框**。
const TOKENS_LIGHT: Tokens = Tokens {
    /// 窗底 / 侧栏：很浅的灰（Davish 的侧栏就是这个调子）。
    bg: "#f2f3f5",
    /// 内容面：**白**（Davish 的页面是白的）。
    panel: "#ffffff",
    /// 卡片面：浅灰 ⇒ 白底上浮得出来（这是与旧版的**方向性**差别）。
    card: "#f4f5f7",
    /// 块面（代码 / 日志）：浅灰，跟卡片同调。
    block: "#f4f5f7",
    fg: "#1f2328",
    dim: "#5c636a",
    dim_sel: "#4a5560",
    /// 分割线：比旧版（`#d3d7dd`）**淡一截** ⇒ Davish 的"弱分割线"。
    border: "#e4e6ea",
    hover: "#eceef1",
    port: "#2b6cb0",
    accent: "#2f6fd0",
    accent_hover: "#2b66bf",
    accent_active: "#275cad",
    accent_soft: "#e8f0fc",
    on_accent: "#ffffff",
    on_err: "#ffffff",
    scroll: "#c5cad1",
    chip: "#e8eaee",
    ok: "#1a7f4b",
    warn: "#8a5a00",
    err: "#c0392b",
    err_hover: "#b03526",
    err_active: "#a13022",
    /// 输入面：浅灰（Davish 的搜索框是灰底）⇒ 一眼看出"这里能打字"。
    input: "#f2f3f5",
    selected: "#dbe8fb",
    /// 浅色下投影要**看得见但不脏**：淡黑 ＋ 低透明度。
    shadow: "rgba(0,0,0,0.10)",
};

/// 高对比：黑就是黑 ⇒ 没有第三层可分；块面跟面板同色。
const TOKENS_CONTRAST: Tokens = Tokens {
    bg: "#000000",
    panel: "#000000",
    card: "#000000",
    block: "#000000",
    fg: "#ffffff",
    dim: "#ffffff",
    dim_sel: "#ffffff",
    border: "#ffffff",
    hover: "#333333",
    /// ⚠️ **不能沿用 `accent` 的 `#0000ff`**：这个主题底色是**纯黑**
    ///   ⇒ `#0000ff` 在上面只有 2.44:1 ⇒ 端口看不清 ⇒ 换成**亮一档的蓝**
    ///   （7.42:1，仍是纯正的蓝）。
    port: "#409cff",
    accent: "#0000ff",
    accent_hover: "#0000e6",
    accent_active: "#0000cc",
    accent_soft: "#0000ff",
    on_accent: "#ffffff",
    on_err: "#000000",
    scroll: "#ffffff",
    chip: "#333333",
    ok: "#00ff88",
    warn: "#ffd400",
    err: "#ff5555",
    err_hover: "#ff6767",
    err_active: "#ff7a7a",
    input: "#000000",
    selected: "#0000ff",
    /// 高对比：黑就是黑，靠边框分层次 ⇒ 投影关掉（`none` 在 CSS 里也是合法值）。
    shadow: "rgba(0,0,0,0)",
};

/// 某主题的令牌（`None` = 跟随系统 ⇒ 令牌由系统主题现算，见
/// [`system_tokens`]）。
fn tokens_for(t: Theme) -> Option<&'static Tokens> {
    t.tokens()
}

/// 某主题实际要交给 GTK 的完整 CSS。
///
/// - 显式主题：令牌 + 骨架 + 组件类 + **字体规则**
/// - 跟随系统：系统语义色 + 修复规则 + 组件类（拿不到系统色时 None，
///   即完全不注入，保持原来的行为）
pub fn css_text(t: Theme) -> Option<String> {
    match t {
        Theme::System => system_tokens().map(|tok| {
            format!(
                "{tok}{FIX}{}",
                components_with_mono(t)
            )
        }),
        _ => {
            let tk = tokens_for(t)?;
            Some(format!(
                "{}{}{}{}",
                tk.css_block(),
                BASE,
                fixed_font_css(),
                components_with_mono(t)
            ))
        }
    }
}

/// **固定主题的字体规则**（阶段 233：跨平台观感一致的关键）。
///
/// ⚠️ **为什么必须点名一堆节点类型**：GTK4 的 Adwaita 主题在 `label` 上
///   就写了 `font-family` ⇒「只在 `window` 上设一次」是**没用**的
///   （子节点本来会继承，但 `label` 自己被指定了 ⇒ 继承不到）。
///   ⇒ 这里把**画文字的节点类型**逐个点名。
///
/// ⚠️ **不写 `*`**：GTK4 里不是每个节点类型都支持 font 样式类
///   （`GtkBox` 之类就不支持）⇒ `*` 会刷一堆 GTK-WARNING。
///
/// ⚠️ **只在固定主题里加**：`System` 主题承诺「完全跟随系统 GTK 主题」
///   ⇒ 它的字体也该跟着系统走。
fn fixed_font_css() -> String {
    format!(
        r#"/* ⚠️ 阶段 233：固定主题的界面字体**写死**成随包那一套（Noto Sans +
   Noto Sans CJK SC）⇒ Linux 与 Windows 的字宽、行高、换行完全一致。
   ⚠️ 逗号是**回退链**：西文用 Noto Sans，汉字用它没有的字形 ⇒ 落到
      Noto Sans CJK SC（不是系统的中文字体！）⇒ 这正是「不依赖系统字体」
      的关键。 */
label, entry, textview, treeview, button, checkbutton, radiobutton,
menubutton, modelbutton, menuname, menuitem {{
  font-family: {ui};
}}
"#,
        ui = crate::visual_assets::UI_FAMILY
    )
}

/// 组件类（把等宽字体族按主题替换掉）。
///
/// ⚠️ **为什么按主题替换**：`System` 主题要用**系统的**等宽字体
///   （`monospace`），固定主题要用**随包的那款** ⇒ 组件类里写占位，
///   在这里按主题替换。
///
/// ⚠️ 组件类里凡是要等宽字体的地方（键帽、技术值、计数）**统一**用
///   `font-family: monospace;` 这一种写法 ⇒ 替换时不会漏。
fn components_with_mono(t: Theme) -> String {
    let mono = match t {
        Theme::System => "monospace",
        _ => crate::visual_assets::MONO_FAMILY,
    };
    COMPONENTS.replace("font-family: monospace;", &format!("font-family: {mono};"))
}

/// **间距尺度**（阶段 175 / UI-08，治 P2-2）。
///
/// ⚠️ **为什么只有五档**：间距随手写（`margin_top(7)`、`padding(11)`）⇒
///   同一个界面里 4/7/8/11/12 混着来 ⇒ 看着像不同时期拼的。
///   ⇒ **全项目只用这五档**（规则写在 `docs/UI_CHECKLIST.md` §9）：
///   - `XS` 4px：同组元素之间（图标与文字、药丸之间）；
///   - `S` 8px：控件之间（按钮之间、表单行之间）；
///   - `M` 12px：小组件之间（列表项之间、卡片内的块）；
///   - `L` 16px：区块之间（工具栏与内容之间）；
///   - `XL` 24px：页面级留白（页面外边距、空态与内容的距离）。
pub mod space {
    /// 4px —— 同组元素之间。
    pub const XS: i32 = 4;
    /// 8px —— 控件之间。
    pub const S: i32 = 8;
    /// 12px —— 小组件之间。
    pub const M: i32 = 12;
    /// 16px —— 区块之间。
    pub const L: i32 = 16;
    /// 24px —— 页面级留白。
    pub const XL: i32 = 24;
}

/// **字号刻度**（P1b，治「字号散布成十几种」）。
///
/// ⚠️ **只管语义档**：编辑器缩放（`.pp-editor-zoom-*`）与 ER 图缩放
///   （`.er-zoom-*`）是**用户可调的绝对步进**，不归这里管。
/// ⚠️ **一律用 `em`**（相对字号），不写 `pt` —— `pt` 是绝对值，用户
///   调系统字号时不会跟着缩放。
/// ⚠️ **CSS 侧没有变量**（GTK 的 `@define-color` 只管颜色）⇒ 想在 CSS 里
///   用刻度，走 `.pp-caption` / `.pp-body` 这些类，或直接写这里的常量值。
pub mod type_scale {
    /// 0.85em —— 辅助文字（列头类型小字、说明、快捷键提示）。
    pub const CAPTION: f64 = 0.85;
    /// 0.95em —— 正文（默认；比默认略收一点，清爽）。
    pub const BODY: f64 = 0.95;
    /// 1.0em —— 标签（控件默认；一般不用显式写）。
    pub const LABEL: f64 = 1.0;
    /// 1.15em —— 小标题（空态标题、强调句）。
    pub const SUBTITLE: f64 = 1.15;
    /// 1.3em —— 页面标题。
    pub const TITLE: f64 = 1.3;
    /// 1.5em —— 展示大字（统计数字、空态大标题）。
    pub const DISPLAY: f64 = 1.5;
}

/// **圆角刻度**（P3-A3，治「圆角 2→12px 散落」）。
///
/// ⚠️ **`pill` 不是几何值**：药丸/徽章用 `999px`（够大就自动成半圆）。
pub mod radius {
    /// 3px —— 小控件（键帽、小徽章、细条）。
    pub const S: i32 = 3;
    /// 6px —— 常规控件（按钮、输入框、卡片）。
    pub const M: i32 = 6;
    /// 8px —— 大块（对话框按钮、弹层、大卡片）。
    pub const L: i32 = 8;
    /// 12px —— 特大块（欢迎页卡片、空态容器）。
    pub const XL: i32 = 12;
    /// 999px —— 药丸/徽章（半圆端）。
    pub const PILL: i32 = 999;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::rc::Rc;

    #[test]
    fn 主题键值往返() {
        for t in Theme::ALL {
            assert_eq!(Theme::parse(t.key()), t, "{t:?} 往返失败");
        }
        assert_eq!(Theme::parse("不存在"), Theme::System);
        assert_eq!(Theme::default(), Theme::System);
    }

    #[test]
    fn 配色键值往返() {
        for p in Palette::ALL {
            assert_eq!(Palette::parse(p.key()), p, "{p:?} 往返失败");
        }
        assert_eq!(Palette::parse("不存在"), Palette::Dark);
        assert_eq!(Palette::default(), Palette::Dark);
    }

    #[test]
    fn 每套配色都是合法颜色() {
        for p in Palette::ALL {
            let (fg, bg, ansi) = p.colors();
            for c in [fg, bg].into_iter().chain(ansi) {
                assert!(gdk::RGBA::parse(c).is_ok(), "{p:?} 里 {c} 不是合法颜色");
            }
        }
    }

    #[test]
    fn 高对比配色必须真有对比度() {
        // 高对比的意义就在这儿，写死了也要钉一道：fg/bg 不能撞色
        let (fg, bg, _) = Palette::HighContrast.colors();
        assert_ne!(fg, bg);
        assert_eq!(fg, "#ffffff");
        assert_eq!(bg, "#000000");
    }

    /// **阶段 215：按钮里的文字（`button label` 等）的最小高度必须 ≥ 1.9em**。
    ///
    /// ⚠️ **为什么钉这条**（用户 2026-12-03 的「文字总是被从高度方向截断」）：
    ///   ① GTK4 的 CSS `min-height` **顶替**控件的最小尺寸 ⇒ 标签的最小
    ///      高度**就是这条值**（不是文字的自然高度）；
    ///   ② 本机 1em = 13.33px ⇒ 1.6em = **21.3px**，而**思源黑体**的行盒
    ///      ≈ **22px（1.65em）** ⇒ **最小高度比文字还矮 0.7px**；
    ///   ③ **GtkLabel 的 `valign` 默认居中** ⇒ 它拿到的是**自己的自然
    ///      高度**（不是按钮内容区）⇒ 少的 0.7px 直接从**底部**切
    ///      ⇒ 凡是墨迹压到行盒下沿的字（「全」的底横）**都被削掉**；
    ///   ④ 微软雅黑那边行盒更矮（≈1.45em）⇒ 1.6em 有余量
    ///      ⇒ **公司电脑看不出来** ⇒ 本机才复现。
    /// ⇒ **余量必须盖过行盒**：1.9em（≈25.3px）比 1.65em 多 ≈3px
    /// ⇒ 换任何中文字体都削不到。
    ///
    /// ⚠️ **这条单测是本 bug 唯一的自动护栏**：冒烟**测不出来**
    ///   （阶段 215 实测：xvfb 里标签总能拿到整块内容区 ⇒ 余量 17px
    ///   ⇒ 把 CSS 调回 1.6em 冒烟**照样全绿** ⇒ 真实程序里却照样削字）
    ///   ⇒ **只能把 CSS 值本身钉住**。
    ///
    /// ⚠️ **别再往下调**：阶段 214 的「1.7em 足够」是按 Noto Sans CJK 估的，
    ///   本机实测（思源黑体）不够。
    #[test]
    fn 按钮文字的最小高度用_em_且不低于_1_9em() {
        // ⚠️ **选择器必须行首锚定**（前面带 "\n"）：否则
        //   "button label {" 会命中 **"modelbutton label {" 的子串**
        //   ⇒ 测到的是**另一条规则** ⇒ 断言假绿（阶段 215 踩过）。
        for (sel, name) in [
            ("\nbutton label {", "button label"),
            ("\n.pp-menu-label {", ".pp-menu-label"),
            ("\npopover.pp-menu modelbutton label {", "popover 的 modelbutton label"),
        ] {
            // ⚠️ **这三条规则在 BASE 里**（不是 COMPONENTS）。
            let seg = BASE
                .split(sel)
                .nth(1)
                .unwrap_or_default()
                .split('}')
                .next()
                .unwrap_or_default();
            assert!(
                seg.contains("min-height:"),
                "{name} 规则里没有 min-height：{seg:?}"
            );
            let mh = seg
                .split("min-height:")
                .nth(1)
                .unwrap_or_default()
                .split(';')
                .next()
                .unwrap_or_default()
                .trim();
            assert!(
                mh.ends_with("em"),
                "{name} 的 min-height 写成了 {mh:?} ⇒ 应当用 em（写死 px 跟不住字号）"
            );
            let v: f64 = mh
                .trim_end_matches("em")
                .parse()
                .unwrap_or_else(|_| panic!("{name} 的 min-height {mh:?} 不是数字"));
            assert!(
                v >= 1.9,
                "{name} 的 min-height 是 {v}em ⇒ 低于 1.9em 时中文底下一横会被削掉                 （思源黑体的行盒 ≈1.65em，最小高度比它矮 ⇒ 从底部切）"
            );
        }
    }

    /// **阶段 214：侧栏导航项（`.pp-nav-item`）的高度必须用 `em` 且 ≥ 2.1em**。
    ///
    /// ⚠️ **为什么钉这两条**：
    ///   ① 写死 px 的 `min-height` 会把**中文**削掉底下一横（中文 fallback
    ///      字体的 ascent/descent 比西文大 ⇒ 分配高度正好压在绘制边界上
    ///      ⇒ 被裁；用户 2026-12-02 截图里「已停止」的「止」就少了那一横）
    ///      ⇒ 高度一律用 **em** 才跟得住字号；
    ///   ② **2.1em 是实测下限**（阶段 214 本机 10.5pt 字、1em=14px）：
    ///      分配高 24px(1.8em) / 26px(1.9em) / 27px(2.0em) **全都削字**，
    ///      29px(2.1em) 才完整 ⇒ 低于 2.1em 就会把字削掉。
    ///
    /// ⚠️ **只查 `min-height`**：水平方向的 `padding` 用 px 没问题（那不是
    ///   文字被裁的根因），别把这条单测写得太宽。
    #[test]
    fn 侧栏导航项高度用_em_且不低于_2_1em() {
        // ⚠️ **按 ".pp-nav-item {" 切**（不是 ".pp-nav-item"）—— 注释里
        //   出现过 `.pp-nav-item:checked` ⇒ 按后者切会切到注释里去。
        let seg = COMPONENTS
            .split(".pp-nav-item {")
            .nth(1)
            .unwrap_or_default()
            .split('}')
            .next()
            .unwrap_or_default();
        assert!(
            seg.contains("min-height:"),
            "`.pp-nav-item` 规则里没有 min-height：{:?}",
            seg
        );
        let mh = seg
            .split("min-height:")
            .nth(1)
            .unwrap_or_default()
            .split(';')
            .next()
            .unwrap_or_default()
            .trim();
        assert!(
            mh.ends_with("em"),
            "`.pp-nav-item` 的 min-height 写成了 {:?} ⇒ 应当用 em（写死 px 会削中文）",
            mh
        );
        let v: f64 = mh
            .trim_end_matches("em")
            .parse()
            .unwrap_or_else(|_| panic!("`.pp-nav-item` 的 min-height {:?} 不是数字", mh));
        assert!(
            v >= 2.1,
            "`.pp-nav-item` 的 min-height 是 {v}em ⇒ 低于 2.1em 会把中文削掉底下一横"
        );
    }

    /// CSS 写错时 GTK 只在 stderr 打一行警告，界面照样起得来——
    /// 那样就变成"主题不生效但没人知道"。这里把解析错误收集起来断言。
    #[test]
    fn css_能被_gtk_真解析() {
        // CssProvider 的构造要过 GTK 初始化，没有显示服务就跳过（并说清楚）
        // ⚠️ **单测里绝不初始化 GTK**（2026-11-23）：libtest 把每个测试跑在
        //   **各自的 worker 线程**上 ⇒ 同一批测试里**总有一个线程会抢到
        //   GTK 的初始化权** ⇒ 只有那个测试会真跑、其余都跳过 ⇒ 也就是
        //   说「哪些测试会碰 GTK」**取决于谁抢赢**（会随测试增减而变）⇒
        //   而 GTK4 要求控件也在主线程上创建 ⇒ 在 Windows 上（Win32 后端）
        //   **worker 线程里创建控件可能挂住** ⇒ v0.9.3 那轮 Windows CI 的
        //   单测卡了 109 分钟。
        //   ⇒ **单测一律不初始化 GTK**（下面那个「主线程已初始化」的判断
        //   在 worker 线程上永远为 false ⇒ 干净地跳过）；**需要真 GTK 的
        //   检查在 example 冒烟里**（那些跑在主线程上 ⇒ 安全）。
        if !gtk::is_initialized_main_thread() {
            eprintln!("跳过 css_能被_gtk_真解析：本机没有显示服务，CssProvider 起不来");
            return;
        }
        // System 只有在能读到系统语义色时才生成 CSS（需要显示环境）
        let mut themes = vec![Theme::Dark, Theme::Light, Theme::HighContrast];
        if gdk::Display::default().is_some() {
            themes.push(Theme::System);
        }
        for t in themes {
            let Some(css) = css_text(t) else {
                eprintln!("跳过 {t:?}：拿不到 CSS（无显示或系统色名缺失）");
                continue;
            };
            let p = gtk::CssProvider::new();
            let errs: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
            {
                let errs = errs.clone();
                p.connect_parsing_error(move |_, sec, err| {
                    let line = sec.start_location().lines() + 1;
                    errs.borrow_mut().push(format!("第 {line} 行：{err}"));
                });
            }
            p.load_from_string(&css);
            assert!(
                errs.borrow().is_empty(),
                "{t:?} 的 CSS 有解析错误：{:?}",
                errs.borrow()
            );
        }
    }

    #[test]
    fn 每个主题的状态色都是合法颜色() {
        for t in Theme::ALL {
            for s in State::ALL {
                let c = state_hex_for(t, s);
                assert!(
                    gdk::RGBA::parse(c).is_ok(),
                    "{t:?}/{s:?} 的 {c} 不是合法颜色"
                );
            }
        }
    }

    #[test]
    fn 浅色状态色压白底够深() {
        // 状态点（●）使用状态色：浅色主题下三色都必须够深，
        // 否则白底上那颗点等于没有
        for s in State::ALL {
            let c = gdk::RGBA::parse(state_hex_for(Theme::Light, s)).unwrap();
            let lum = 0.2126 * c.red() + 0.7152 * c.green() + 0.0722 * c.blue();
            assert!(lum < 0.45, "浅色主题 {s:?} 太亮（{lum:.2}），白底上看不清");
        }
    }

    #[test]
    fn 拼好的_css_才是给_gtk_的那份() {
        // 这条钉的是曾经的真实 bug：apply() 直接把带 BASE_PLACEHOLDER 的原始串
        // 交给 GTK，只有颜色定义生效、组件规则全丢。给 GTK 的必须是 css_text。
        for t in [Theme::Dark, Theme::Light, Theme::HighContrast] {
            let css = css_text(t).expect("非 System 主题都该有 CSS");
            assert!(!css.contains("BASE_PLACEHOLDER"), "{t:?} 没拼上骨架");
            assert!(css.contains("window, .background"), "{t:?} 缺窗口底色规则");
            assert!(css.contains("scrollbar slider"), "{t:?} 缺滚动条规则");
            assert!(css.contains(".pp-section"), "{t:?} 缺组件类");
        }
    }

    #[test]
    fn 跟随系统也能拿到修复规则() {
        // 有显示 → 从系统主题读语义色并生成修复规则；没显示 → 不注入（None）
        match css_text(Theme::System) {
            Some(css) => {
                assert!(css.contains("@define-color pp_bg"));
                assert!(css.contains("list > row:selected"));
                assert!(css.contains("scrollbar slider"));
                assert!(
                    !css.contains("window, .background"),
                    "跟随系统不该重刷窗口底色（那是系统主题的事）"
                );
            }
            None => {
                // 拿不到修复规则**是合法的**（见 `system_tokens` 的注释：非
                // Adwaita 系主题拿不到颜色名就退回"完全不动"）。但**不能**在
                // 「有显示、GTK 也在这个线程初始化过了」的情况下还拿不到。
                //
                // ⚠️ **`is_initialized_main_thread()` 是线程局部的**
                // （gtk4-rs 的 `rt.rs` 里是 `thread_local!`）⇒ 单测跑在
                // libtest 的**子线程**上，除非这个线程恰好是当初调
                // `gtk::init()` 的那个线程，否则它永远是 false ⇒ 单测里
                // "拿不到"是**常态**，不是坏了。
                // （旧断言只认「没有显示」⇒ 并行跑时 2/3 概率变红，
                //  害得阶段 86 的"全量回归全绿"差点卡在一条假红上。）
                assert!(
                    gdk::Display::default().is_none() || !gtk::is_initialized_main_thread(),
                    "有显示、GTK 也在这个线程初始化过了，却还是拿不到系统色 ⇒ 颜色名探测失效了"
                );
            }
        }
    }

    #[test]
    fn 次要文字色永远是合法颜色() {
        // markup 里的 foreground 只吃颜色字符串：拼错了 GTK 会静默丢样式
        assert!(gdk::RGBA::parse(&muted_hex()).is_ok(), "muted_hex 不合法");
    }

    #[test]
    fn 当前主题缓存默认为跟随系统() {
        // 未 apply 过时 state_hex 也该给出合法颜色（不能 panic / 读磁盘）
        assert_eq!(current_theme(), Theme::System);
        for s in State::ALL {
            assert!(gdk::RGBA::parse(state_hex(s)).is_ok());
        }
    }

    #[test]
    fn 主题令牌没有被未定义别名覆盖() {
        // 曾经 BASE 开头写了 `@define-color pp_bg @bg;`，把每套主题的
        // pp_bg/pp_fg 覆盖成对不存在的 @bg/@fg 的引用（解析退化成白色），
        // 结果"深色"主题白底白字。这里钉死：主题块里的定义必须原样生效。
        //
        // ⚠️ **阶段 200：改成从 CSS 里「解析」出真值**（`css_color_for_test`），
        //   不再匹配 `@define-color pp_bg      #xxxxxx;` 这样的**子串** ——
        //   以前那个写法把「对齐空格个数」也钉进去了 ⇒ 令牌一改格式
        //   （哪怕颜色没变）就假红（阶段 200 实际踩到：`pp_chip` 那条）。
        for (t, bg) in [
            (Theme::Dark, "#17191c"),
            // ⚠️ 浅色窗底在阶段 200 / 视觉基线 v1 改成了 `#f2f3f5`
            //   （Davish 的浅灰侧栏调子；旧值 `#eceef1` 更深）。
            (Theme::Light, "#f2f3f5"),
            (Theme::HighContrast, "#000000"),
        ] {
            let css = css_text(t).unwrap();
            assert_eq!(
                css_color_for_test(&css, "pp_bg"),
                bg,
                "{t:?} 的 pp_bg 定义被覆盖了"
            );
            assert!(
                !css.contains("@define-color pp_bg @bg;"),
                "{t:?} 里还有 `@define-color pp_bg @bg;` 这种覆盖"
            );
        }
    }

    #[test]
    fn css_带了选中态与滚动条规则() {
        for t in [Theme::Dark, Theme::Light, Theme::HighContrast] {
            let css = css_text(t).expect("非 System 主题都该有 CSS");
            for sel in [
                "list > row:selected",
                "pp_accent_soft",
                "pp_dim_sel",
                "scrollbar slider",
                "pp_scroll",
                "button.suggested-action",
                "button.flat:checked",
                ".pp-key",
            ] {
                assert!(css.contains(sel), "{t:?} 的 CSS 缺 {sel}");
            }
        }
    }

    /// 选中态的**文字**必须跟得住底色（用户 2026-11-11 报：「选中的颜色
    /// 都太深了，看不清文字」，首选项里选中的按钮与文件列表的选中行都中招）。
    ///
    /// ⚠️ **根因**：按钮/单元格里那行字是**独立的 `label` 节点** ⇒ blanket
    ///    规则 `label { color: @pp_fg }` 给它一个**显式**颜色 ⇒ 容器自己的
    ///    `color: @pp_on_accent`（只是继承）被盖掉 ⇒ 浅色主题下蓝底黑字。
    #[test]
    fn 选中态的文字跟得住底色() {
        for t in [Theme::Dark, Theme::Light, Theme::HighContrast] {
            let css = css_text(t).expect("非 System 主题都该有 CSS");
            // ① 按钮里的文字（独立 label 节点）要单独给一条
            //
            // ⚠️ **要匹配规则块本身，不能只匹配 "button:checked label"**——
            //    注释里也写着这句话 ⇒ 只匹配那半句的话，删掉规则单测照样绿
            //    （= 假阳性，钉不住）。
            assert!(
                css.contains(
                    "button:checked label,\nbutton.suggested-action label,\nbutton.pp-primary label {\n  color: @pp_on_accent;\n}"
                ),
                "{t:?} 的 CSS 缺「按钮里的文字跟着状态色」⇒ 选中时蓝底黑字"
            );
            assert!(
                css.contains("button.flat:checked label { color: @pp_fg; }"),
                "{t:?} 的 CSS 缺「平面按钮选中时文字回正常色」"
            );
            // ⚠️ **淡底的选中态也要有**：`.pp-segmented`（数据库工作台的分段
            //    控件）选中时是 accent_soft **淡底** ⇒ 文字必须回正常色，
            //    否则被上面那条「强调底 ⇒ 白字」盖成 **白字压淡底** = 看不清。
            assert!(
                css.contains(".pp-segmented button:checked label { color: @pp_fg; }"),
                "{t:?} 的 CSS 缺「分段控件选中时文字回正常色」"
            );
            // ② 树视图「聚焦的选中行」是**实底 + on_accent 文字**
            //    （取色的那一方要自己算对状态 ⇒ 见 `panel::namecell`）
            assert!(
                css.contains("treeview.view:selected:focus"),
                "{t:?} 的 CSS 缺树视图聚焦选中行规则"
            );
            assert!(
                css.contains("color: @pp_on_accent;"),
                "{t:?} 的树视图选中行没有 on_accent 文字色"
            );
        }
    }

    #[test]
    fn css_带右键菜单规则() {
        // 终端右键菜单的观感全在这几条类上：圆角卡片、行高/悬停、图标与
        // 右侧勾选、危险色。少一条就会退回"一摞居中按钮"。
        for t in [Theme::Dark, Theme::Light, Theme::HighContrast] {
            let css = css_text(t).expect("非 System 主题都该有 CSS");
            for sel in [
                "popover.pp-menu > contents",
                ".pp-menu-body",
                "button.pp-menu-item",
                ".pp-menu-label",
                ".pp-menu-accel",
                ".pp-menu-check",
                ".pp-menu-danger",
                ".pp-menu-section",
                "popover.pp-menu modelbutton",
                "separator.pp-menu-sep",
            ] {
                assert!(css.contains(sel), "{t:?} 的菜单 CSS 缺 {sel}");
            }
        }
    }

    #[test]
    fn css_骨架拼进去了() {
        for t in [Theme::Dark, Theme::Light, Theme::HighContrast] {
            let css = css_text(t).expect("非 System 主题都该有 CSS");
            assert!(!css.contains("BASE_PLACEHOLDER"), "{t:?} 骨架没拼上");
            assert!(css.contains("@define-color pp_bg"), "{t:?} 缺变量定义");
            assert!(css.contains("treeview.view"), "{t:?} 缺 TreeView 规则");
        }
        if gdk::Display::default().is_none() {
            assert!(css_text(Theme::System).is_none(), "无显示时系统色解析不了");
        }
    }

    /* ---------------- 对比度（阶段 73 / 审计 P1-10） ---------------- */

    /// WCAG 对比度算得对不对（拿标准里的黑白与几个已知值校）。
    #[test]
    fn 对比度算法符合_wcag() {
        assert!((contrast_ratio("#000000", "#ffffff") - 21.0).abs() < 0.01);
        assert!((contrast_ratio("#ffffff", "#ffffff") - 1.0).abs() < 0.01);
        // #767676 是 WCAG 给出的"白底上刚好过 4.5:1"的那个灰
        let c = contrast_ratio("#767676", "#ffffff");
        assert!(
            (4.4..=4.6).contains(&c),
            "#767676 对白底应是 4.5:1 左右，实得 {c}"
        );
    }

    /// 三套**固定**主题的说明文字色都要够 4.5:1（窗口底色与面板底色都算）。
    ///
    /// ⚠️ 这是阶段 73 的核心断言：审计 P1-10 说默认主题（跟随系统）把
    /// **禁用色**当说明文字用，白底上只有 3.03:1；固定主题本来就没问题，
    /// 但也得钉住——别哪天改配色改出个偏淡的。
    /// 三套**固定**主题的说明文字色都要够 4.5:1。
    ///
    /// ⚠️ **阶段 200：色值从 CSS 里解析**（不再抄一份副本）—— 以前这里
    ///   硬编码了 `#f3f4f6` / `#f7f8fa` 这些**当时的**值 ⇒ 改了配色它
    ///   根本不报（假绿）。现在改一个字节就报。
    /// ⚠️ **底色从 2 个加到 5 个**：新增的「卡片面 / 块面 / 输入面」也是
    ///   说明文字会落上去的地方（视觉基线 v1 引入的第三、第四层）。
    #[test]
    fn 固定主题的说明文字对比度够_aa() {
        for t in [Theme::Dark, Theme::Light, Theme::HighContrast] {
            let css = css_text(t).expect("固定主题有 CSS");
            let dim = css_color_for_test(&css, "pp_dim");
            for name in [
                "pp_bg",
                "pp_panel",
                "pp_card",
                "pp_block",
                "pp_input",
            ] {
                let b = css_color_for_test(&css, name);
                let c = contrast_ratio(&dim, &b);
                assert!(
                    c >= CONTRAST_AA,
                    "{t:?} 的说明文字 {dim} 在 {name}（{b}）上只有 {c:.2}:1，不到 {CONTRAST_AA}:1"
                );
            }
        }
    }

    #[test]
    fn 实心语义色自动满足_aa() {
        for (bg, fg) in [
            ("#3584e4", "#ffffff"),
            ("#3d7dd6", "#ffffff"),
            ("#808080", "#ffffff"),
            ("#ff5555", "#ffffff"),
            ("#eeeeee", "#000000"),
        ] {
            let (bg, fg) = solid_color_pair(bg, fg);
            assert!(
                contrast_ratio(&bg, &fg) >= CONTRAST_AA,
                "实心色 {bg} / {fg} 不够 AA"
            );
        }
        for t in [Theme::Dark, Theme::Light, Theme::HighContrast] {
            let css = css_text(t).expect("固定主题有 CSS");
            let color = |name| css_color_for_test(&css, name);
            assert!(contrast_ratio(&color("pp_accent"), &color("pp_on_accent")) >= CONTRAST_AA);
            assert!(
                contrast_ratio(&color("pp_accent_hover"), &color("pp_on_accent")) >= CONTRAST_AA
            );
            assert!(
                contrast_ratio(&color("pp_accent_active"), &color("pp_on_accent")) >= CONTRAST_AA
            );
            assert!(contrast_ratio(&color("pp_err"), &color("pp_on_err")) >= CONTRAST_AA);
            assert!(contrast_ratio(&color("pp_err_hover"), &color("pp_on_err")) >= CONTRAST_AA);
            assert!(contrast_ratio(&color("pp_err_active"), &color("pp_on_err")) >= CONTRAST_AA);
        }
    }

    /// **阶段 204：跟随系统的那块 CSS 必须是「一行一个 `@define-color`」**。
    ///
    /// ⚠️ **为什么要有这条**：2026-11-29 实测——这段原来是一长串 `\` 续行
    ///   拼的 ⇒ 多打一个 `\` ⇒ GTK 报「Theme parser error」⇒ **整块颜色
    ///   都没了**（界面直接花掉）⇒ 只能靠 `contrast_smoke` 撞出来。
    ///   ⇒ 现在改成纯函数一行一行拼 ⇒ 这条断言直接盯住它。
    #[test]
    fn 跟随系统的颜色块每行都合法() {
        let css = system_define_colors(
            &[("pp_bg", "#ffffff"), ("pp_port", "#2b6cb0")],
            &[("pp_hover", "mix(@pp_fg, @pp_bg, 0.92)")],
        );
        for line in css.lines() {
            assert!(!line.contains('\\'), "颜色块里不该有反斜杠：{line:?}");
            assert!(
                line.starts_with("@define-color ") && line.ends_with(';'),
                "不是一行一个 @define-color：{line:?}"
            );
            // ⚠️ **名字与值之间只隔一个空格**（GTK 的解析器挑这个）⇒
            //   值里可以有空格（`mix(@pp_fg, @pp_bg, 0.92)`），名字里不行。
            let body = line
                .trim_start_matches("@define-color ")
                .trim_end_matches(';');
            let (name, value) = body.split_once(' ').expect("名字和值之间要有空格");
            assert!(!name.contains(' '), "名字里不该有空格：{line:?}");
            assert!(!value.is_empty(), "值不该是空的：{line:?}");
        }
        assert!(css.contains("@define-color pp_port #2b6cb0;"), "{css}");
    }

    /// **阶段 204：端口的蓝必须读得清**（达 AA）。
    ///
    /// ⚠️ **为什么要有这条**：Davish 那个蓝（`#5996E4`）在白底只有 3.05:1
    ///   ⇒ 本项目换成更深的 `#2b6cb0`（5.36:1）⇒ 这条断言守住「别哪天
    ///   又把端口换回那个淡蓝 / 在黑底主题上用深蓝」。
    #[test]
    fn 端口蓝达_aa() {
        for t in [Theme::Dark, Theme::Light, Theme::HighContrast] {
            let css = css_text(t).expect("固定主题有 CSS");
            let color = |name| css_color_for_test(&css, name);
            let port = color("pp_port");
            for bg in ["pp_bg", "pp_panel", "pp_card"] {
                let c = contrast_ratio(&port, &color(bg));
                assert!(
                    c >= CONTRAST_AA,
                    "{t:?}：端口蓝 {port} 在 {bg}（{}）上只有 {c:.2}:1",
                    color(bg)
                );
            }
        }
    }

    fn css_color_for_test(css: &str, name: &str) -> String {        let prefix = format!("@define-color {name}");
        css.lines()
            .find_map(|line| {
                let value = line
                    .trim()
                    .strip_prefix(&prefix)?
                    .trim()
                    .trim_end_matches(';')
                    .trim();
                value.starts_with('#').then(|| value.to_string())
            })
            .unwrap_or_else(|| panic!("CSS 缺 {name}"))
    }

    /// 「跟随系统」算出来的说明文字色要够 4.5:1（拿几套真实系统配色代跑）。
    ///
    /// ⚠️ 单测里没有显示服务，问不到系统主题 ⇒ 这里**代跑算法**：喂几套
    /// Adwaita 的浅/深配色，断言算出来的色在**两个底色**上都够 4.5:1。
    #[test]
    fn 跟随系统的说明文字对比度够_aa() {
        // (系统主题的 正文色 / 窗口底色 / 输入框底色)
        let cases = [
            ("Adwaita 浅色", "#2e3436", "#f6f5f4", "#ffffff"),
            ("Adwaita 深色", "#ffffff", "#2e3436", "#242424"),
            ("Yaru 浅色", "#3d3846", "#f6f5f4", "#ffffff"),
            ("高对比浅色", "#000000", "#ffffff", "#ffffff"),
        ];
        for (name, fg, bg, base) in cases {
            let dim = dim_for(fg, &[bg, base]);
            for b in [bg, base] {
                let c = contrast_ratio(&dim, b);
                assert!(
                    c >= CONTRAST_AA,
                    "{name}：算出来的说明文字 {dim} 在 {b} 上只有 {c:.2}:1"
                );
            }
            // 还得**确实是淡的**（比正文色淡）——不然就退化成正文色了
            assert_ne!(dim, fg, "{name}：说明文字色没变淡");
        }
    }

    /// ⚠️ **回归钉**：系统那个**禁用色**在白底上只有 3.03:1 ⇒ 不能拿它当
    /// 说明文字色用（审计 P1-10 的原始实测值）。
    #[test]
    fn 系统禁用色不够_aa_不能当说明文字() {
        let insensitive = "#8e8e8e";
        let c = contrast_ratio(insensitive, "#ffffff");
        assert!(
            c < CONTRAST_AA,
            "禁用色 {insensitive} 在白底上是 {c:.2}:1（应当不够 {CONTRAST_AA}:1，\
             否则这条测试的前提变了）"
        );
        // 而我们算出来的替代色必须够
        let dim = dim_for("#2e3436", &["#f6f5f4", "#ffffff"]);
        assert!(contrast_ratio(&dim, "#ffffff") >= CONTRAST_AA);
    }

    /// ⚠️ **回归钉**：ListBox 行里的文字必须**显式**上前景色。
    ///
    /// 用户 2026-11-01 报「首选项终端页的配色名只剩第一行看得见」——那一行
    /// 正好是**当前选中的**那一行（我们只给 `:selected` 的 label 上过色），
    /// 其余行用的是 **GTK 的默认色**，在某些系统主题下那个色**是白的**
    /// ⇒ 白底白字，看不见。阶段 89 把「选中行」当事实来源去掉之后更糟：
    /// **所有**行都没颜色了。
    #[test]
    fn 列表行里的文字都显式上前景色() {
        for t in [Theme::Dark, Theme::Light, Theme::HighContrast] {
            let css = css_text(t).expect("非 System 主题都该有 CSS");
            assert!(
                css.contains("list > row label, listbox > row label { color: @pp_fg; }"),
                "{t:?}：ListBox 行里的文字没显式上色 ⇒ 系统主题下可能白字白底"
            );
        }
    }

    /// 行里的文字色（@pp_fg）压在行底色（@pp_panel）上要够 AA。
    ///
    /// 上一条钉的是"规则在不在"，这条钉的是"这个色够不够深"——
    /// 规则在、但前景色本身太浅，照样看不见。
    /// 行里的文字色（@pp_fg）压在行底色（@pp_panel）上要够 AA。
    ///
    /// 上一条钉的是"规则在不在"，这条钉的是"这个色够不够深"——
    /// 规则在、但前景色本身太浅，照样看不见。
    ///
    /// ⚠️ **阶段 200：色值从 CSS 解析**（原先是抄一份副本 ⇒ 改配色不报）。
    #[test]
    fn 列表行文字对比度够_aa() {
        for t in [Theme::Dark, Theme::Light, Theme::HighContrast] {
            let css = css_text(t).expect("固定主题有 CSS");
            let fg = css_color_for_test(&css, "pp_fg");
            let panel = css_color_for_test(&css, "pp_panel");
            let c = contrast_ratio(&fg, &panel);
            assert!(
                c >= CONTRAST_AA,
                "{t:?} 的行文字色 {fg} 在行底色 {panel} 上只有 {c:.2}:1"
            );
        }
    }

    /// 计数徽章：底色与上面的字必须读得清（阶段 93）。
    ///
    /// ⚠️ 徽章底色是"正文色往底色混 0.86"来的 ⇒ 次要色压上去只有
    /// ~4.1:1（低于 AA）⇒ 徽章里的数字必须用**正文色**。
    /// 计数徽章：底色与上面的字必须读得清（阶段 93）。
    ///
    /// ⚠️ 徽章底色是"正文色往底色混 0.86"来的 ⇒ 次要色压上去只有
    /// ~4.1:1（低于 AA）⇒ 徽章里的数字必须用**正文色**。
    ///
    /// ⚠️ **阶段 200：色值从 CSS 解析**（原先是抄一份副本 ⇒ 改配色不报）。
    #[test]
    fn 计数徽章的对比度够_aa() {
        for t in [Theme::Dark, Theme::Light, Theme::HighContrast] {
            let css = css_text(t).expect("固定主题有 CSS");
            let chip = css_color_for_test(&css, "pp_chip");
            let fg = css_color_for_test(&css, "pp_fg");
            let c = contrast_ratio(&fg, &chip);
            assert!(
                c >= CONTRAST_AA,
                "{t:?} 的徽章底色 {chip} 上的字 {fg} 只有 {c:.2}:1"
            );
        }
    }

    /// 卡片面（`pp_card`）要跟窗底（`pp_bg`）**分得开**——美化·地基批的
    /// 核心就是「暗色三层：窗底 < 面板 < 卡片」。用「对黑底的对比度」
    /// 当亮度次序（比 luma 计算省事，次序等价）。
    ///
    /// ⚠️ **阶段 175 / UI-08**：这条从「只有暗色有三层」扩到**浅色也有
    ///   三层**——浅色原来是 `bg #f3f4f6 / panel #ffffff / card #ffffff`
    ///   ⇒ **面板与卡片同色**，两层分不开（审核 P2-2：「浅色主题中窗口、
    ///   面板、卡片表面接近」）⇒ 现在浅色是
    ///   `bg #eceef1 / panel #f7f8fa / card #ffffff` ⇒ 三层都分得开。
    /// 三层表面（窗底 / 内容面 / 卡片面）必须**两两分得开**。
    ///
    /// ⚠️ **阶段 200 / 视觉基线 v1：浅色的方向变了**。
    ///   旧版浅色是「窗底 < 面板 < 卡片」一路**变亮**（卡片是纯白）⇒
    ///   卡片跟内容面几乎同色 ⇒ **层次是扁的**（审核 P2-2 说的那个问题）。
    ///   Davish 的做法相反：**页面是白的**，**块（卡片）是浅灰的** ⇒
    ///   块靠"比页面暗一档"浮出来。
    ///   ⇒ 断言不再钉"谁比谁亮"，改钉**两两可辨**：
    ///   ① 卡片 ↔ 内容面（"卡片感"的来源）；
    ///   ② 窗底 ↔ 内容面（侧栏 vs 页面）。
    ///
    /// ⚠️ **判据用"两者之间的对比度"**而不是亮度差：亮度差在暗色那几级
    ///   （#17191c / #1e2124 / #26292e）差得很小，阈值定高了会假红。
    ///   1.05:1 的"两者对比度"换算成肉眼刚好能看出深浅。
    /// ⚠️ **高对比没有第三层可分**（黑就是黑）——设计决定，不断言。
    #[test]
    fn 三层表面两两分得开() {
        for t in [Theme::Dark, Theme::Light] {
            let css = css_text(t).expect("固定主题有 CSS");
            let bg = css_color_for_test(&css, "pp_bg");
            let panel = css_color_for_test(&css, "pp_panel");
            let card = css_color_for_test(&css, "pp_card");
            let c = contrast_ratio(&card, &panel);
            assert!(
                c >= 1.05,
                "{t:?}：卡片面 {card} 与内容面 {panel} 挨得太近（{c:.3}:1）⇒ 卡片浮不出来"
            );
            let c = contrast_ratio(&bg, &panel);
            assert!(
                c >= 1.05,
                "{t:?}：窗底 {bg} 与内容面 {panel} 挨得太近（{c:.3}:1）⇒ 侧栏与页面分不开"
            );
        }
    }

    /// **阶段 175 / UI-08**：三套主题都必须有**同一套**语义令牌。
    ///
    /// ⚠️ **为什么要钉死**：表面层级（窗口底 / 面板面 / 卡片面 / 输入面 /
    ///   边框 / hover / 选中 / 焦点）一旦某个主题**少一个**，那一层就会
    ///   悄悄退回 Adwaita 默认 ⇒ 看着像"这个主题没调好"。
    #[test]
    fn 三套主题的表面令牌都齐() {
        for t in [Theme::Dark, Theme::Light, Theme::HighContrast] {
            let css = css_text(t).expect("非 System 主题都该有 CSS");
            for frag in [
                "@define-color pp_bg",
                "@define-color pp_panel",
                "@define-color pp_card",
                "@define-color pp_block",
                "@define-color pp_input",
                "@define-color pp_border",
                "@define-color pp_hover",
                "@define-color pp_selected",
                "@define-color pp_accent",
                "@define-color pp_accent_soft",
            ] {
                assert!(css.contains(frag), "{t:?} 缺表面令牌「{frag}」");
            }
        }
    }

    /// **阶段 175 / UI-08**：输入面与选中面**真的被用上了**。
    ///
    /// ⚠️ **为什么**：加了令牌却没接到 CSS 上 ⇒ 那一层等于没加（看着一样）。
    #[test]
    fn 输入面与选中面接到了css上() {
        for t in [Theme::Dark, Theme::Light, Theme::HighContrast] {
            let css = css_text(t).expect("非 System 主题都该有 CSS");
            assert!(
                css.contains("background-color: @pp_input;"),
                "{t:?} 的输入框没接到 pp_input 上"
            );
            assert!(
                css.contains("background-color: @pp_selected;"),
                "{t:?} 的选中行没接到 pp_selected 上"
            );
        }
    }

    /// 令牌 v2 的原语类必须每套主题都有（CSS 子串钉死，防止被人删了没察觉）。
    #[test]
    fn 令牌v2原语类都在() {
        for t in [Theme::Dark, Theme::Light, Theme::HighContrast] {
            let css = css_text(t).expect("非 System 主题都该有 CSS");
            for frag in [
                "@define-color pp_card",
                ".pp-card {",
                ".pp-pill {",
                ".pp-pill-ok",
                ".pp-pill-warn",
                ".pp-pill-err",
                ".pp-kbd {",
                ".pp-mono {",
            ] {
                assert!(css.contains(frag), "{t:?} 缺原语「{frag}」");
            }
        }
    }

    /// 徽章底色得跟调色板里的 `pp_chip` 对得上（一个写死、一个现算，
    /// 差了就说明有人只改了一处）。
    /// 徽章底色得跟调色板里的 `pp_chip` 对得上（一个写死、一个现算，
    /// 差了就说明有人只改了一处）。
    ///
    /// ⚠️ **阶段 200**：改成从 CSS 里**解析** `pp_chip` 的真值再比 ——
    ///   以前是匹配子串 `@define-color pp_chip    #xxxxxx;` ⇒ 把对齐空格
    ///   也钉进去了，令牌一改格式就假红（实际踩到）。
    #[test]
    fn 徽章底色与调色板一致() {
        for (t, chip) in [
            (Theme::Dark, "#33383f"),
            // ⚠️ 浅色徽章底在阶段 200 / 视觉基线 v1 改成了 `#e8eaee`
            //   （旧值 `#e4e8ec` 偏深，跟新的弱分割线体系不搭）。
            (Theme::Light, "#e8eaee"),
            (Theme::HighContrast, "#333333"),
        ] {
            let css = css_text(t).expect("固定主题有 CSS");
            assert_eq!(
                css_color_for_test(&css, "pp_chip"),
                chip,
                "{t:?} 的调色板里没有 pp_chip {chip}"
            );
        }
    }

    /// ⚠️ **折线图的颜色必须跟主题走**（UI 审查 2026-11-18 D1）。
    ///
    /// ⚠️ **为什么这条重要**：cairo 自绘的控件**不过 CSS** ⇒ 以前把
    ///   颜色写死（`set_source_rgb(1.0,1.0,1.0)`）⇒ 暗色主题下是**白盒子**。
    ///   ⇒ 这里钉死「每套主题给一套颜色，且各套**不一样**」。
    #[test]
    fn 折线图颜色跟主题走() {
        let dark = chart_series_hexes_for(Theme::Dark);
        let light = chart_series_hexes_for(Theme::Light);
        let contrast = chart_series_hexes_for(Theme::HighContrast);
        // ⚠️ **暗色与亮色必须不同**（相同 ⇒ 有一边看不清）。
        assert_ne!(dark, light, "暗色与亮色给了同一套曲线色");
        assert_ne!(dark, contrast, "暗色与高对比给了同一套曲线色");
        // ⚠️ **每条线都得是合法颜色**（cairo 要 RGB）。
        for set in [dark, light, contrast] {
            for c in set {
                assert!(gdk::RGBA::parse(c).is_ok(), "曲线色 {c} 不是合法颜色");
                // ⚠️ **不许是纯白 / 纯黑**（在暗底/亮底上必然有一边看不见）。
                assert_ne!(c.to_ascii_lowercase(), "#ffffff", "纯白曲线看不见");
                assert_ne!(c.to_ascii_lowercase(), "#000000", "纯黑曲线看不见");
            }
        }
    }

    /// 说明文字的字号：10pt → 11pt（审计 P1-10："表单标签 10pt 提到 11pt
    /// 或至少提高对比"）。两条都做了 ⇒ 字号也钉死。
    /// P1b 改成字号刻度的 **body 档**（`0.95em`）⇒ 不再写 pt（pt 不随
    /// 用户的系统字号缩放）。
    #[test]
    fn 说明文字字号是_body_档() {
        for t in [Theme::Dark, Theme::Light, Theme::HighContrast] {
            let css = css_text(t).expect("非 System 主题都该有 CSS");
            assert!(
                css.contains(".pp-hint { font-size: 0.95em"),
                "{t:?}：说明文字的字号偏离 body 档（{}）",
                type_scale::BODY
            );
        }
    }

    /// **P2c 深色精修**：块面（代码 / 日志）必须跟内容面**分得开**。
    ///
    /// ⚠️ **为什么钉这条**：深色下块面原来只比面板深 Δlum 5.0（浅色是
    ///   10.1）⇒ 代码块 / 日志块几乎看不出是「嵌进去的块」，用户看到的
    ///   是「一片平的正文」。层次是「看着舒服」的一半，而**看不出来**的
    ///   层次没有任何单测会红 ⇒ 只能靠这条几何断言钉。
    /// ⚠️ **高对比豁免**：它的取舍就是「黑就是黑、靠边框分」（已有测试
    ///   钉住这个决定）⇒ 那里块面与面板同色是**故意的**。
    #[test]
    fn 块面与内容面分得开() {
        fn lum(h: &str) -> f64 {
            let h = h.trim_start_matches('#');
            let r = u32::from_str_radix(&h[0..2], 16).unwrap() as f64;
            let g = u32::from_str_radix(&h[2..4], 16).unwrap() as f64;
            let b = u32::from_str_radix(&h[4..6], 16).unwrap() as f64;
            0.2126 * r + 0.7152 * g + 0.0722 * b
        }
        for (t, tk) in [
            (Theme::Dark, &TOKENS_DARK),
            (Theme::Light, &TOKENS_LIGHT),
        ] {
            let d = (lum(tk.panel) - lum(tk.block)).abs();
            assert!(
                d >= 8.0,
                "{t:?}：块面 {} 与内容面 {} 只差 Δlum {:.1}（要 ≥ 8）\
                 ⇒ 代码/日志块看不出是「嵌进去的块」",
                tk.block,
                tk.panel,
                d
            );
        }
        // 高对比：块面与面板同色是故意的
        assert_eq!(TOKENS_CONTRAST.block, TOKENS_CONTRAST.panel);
    }

    /// **P3-A3 圆角刻度**：CSS 里的圆角必须落在 `theme::radius` 上。
    ///
    /// ⚠️ **`999px` 是药丸/圆形**（滚动条滑块、徽章），不是几何值。
    #[test]
    fn 圆角都落在刻度上() {
        let allowed = [
            radius::S as f64,
            radius::M as f64,
            radius::L as f64,
            radius::XL as f64,
            radius::PILL as f64,
        ];
        for t in [Theme::Dark, Theme::Light, Theme::HighContrast] {
            let css = css_text(t).expect("固定主题有 CSS");
            for line in css.lines() {
                let Some(pos) = line.find("border-radius: ") else { continue };
                let rest = &line[pos + "border-radius: ".len()..];
                let num: f64 = rest
                    .trim_end_matches(';')
                    .trim()
                    .trim_end_matches("px")
                    .parse()
                    .unwrap_or(f64::NAN);
                if num.is_nan() {
                    continue;
                }
                assert!(
                    allowed.iter().any(|a| (a - num).abs() < 0.001),
                    "{t:?}：圆角 {num}px 不在刻度上（{}）",
                    line.trim()
                );
            }
        }
    }

    /// **P1b 字号刻度**：CSS 里的语义字号必须落在刻度上。
    ///
    /// ⚠️ **缩放档不查**（`.pp-editor-zoom-*` / `.er-zoom-*`）：那是**用户可调
    ///   的绝对步进**，故意不随刻度走。
    /// ⚠️ **只查 `em`**：`pt` 是绝对值，语义档不该用它（还在用 pt 的只剩
    ///   缩放档 ＋ 一处死样式 `.pp-welcome-title`）。
    #[test]
    fn 语义字号都落在刻度上() {
        let allowed = [
            type_scale::CAPTION,
            type_scale::BODY,
            type_scale::LABEL,
            type_scale::SUBTITLE,
            type_scale::TITLE,
            type_scale::DISPLAY,
        ];
        for t in [Theme::Dark, Theme::Light, Theme::HighContrast] {
            let css = css_text(t).expect("固定主题有 CSS");
            for line in css.lines() {
                if line.contains(".pp-editor-zoom-") || line.contains(".er-zoom-") {
                    continue;
                }
                if let Some(pos) = line.find("font-size: ") {
                    let rest = &line[pos + "font-size: ".len()..];
                    let num: f64 = rest
                        .trim_end_matches(';')
                        .trim_end()
                        .trim_end_matches("em")
                        .parse()
                        .unwrap_or(f64::NAN);
                    if num.is_nan() {
                        continue;
                    }
                    assert!(
                        allowed.iter().any(|a| (a - num).abs() < 0.001),
                        "{t:?}：字号 {num}em 不在刻度上（{}）",
                        line.trim()
                    );
                }
            }
        }
    }

    /// **阶段 205：状态色当「文字色」用 ⇒ 压面板底要达 AA**。
    ///
    /// ⚠️ **为什么**：以前状态是「**淡底 ＋ 正文色字**」（药丸）⇒ 颜色是
    ///   底色 ⇒ 文字用正文色才够；阶段 205 改成「**彩点 ＋ 彩色字**」
    ///   （Davish 那个观感）⇒ **状态色直接当文字色** ⇒ 它压**面板底**／
    ///   **窗底**的对比度必须够。
    /// ⚠️ **实测挖出来的真问题**：暗色主题的 `pp_err`（`#c74743`）压窗底
    ///   只有 **3.70:1** ⇒ ⇒ `status_text_hex()` 会把它调亮一档。
    #[test]
    fn 状态色当文字色够_aa() {
        for t in [Theme::Dark, Theme::Light, Theme::HighContrast] {
            CURRENT.with(|c| c.set(t));
            let css = css_text(t).expect("固定主题有 CSS");
            let color = |name| css_color_for_test(&css, name);
            for bg in ["pp_bg", "pp_panel", "pp_card"] {
                for st in [State::Ok, State::Warn, State::Err] {
                    let fg = status_text_hex(st);
                    let c = contrast_ratio(&fg, &color(bg));
                    assert!(
                        c >= CONTRAST_AA,
                        "{t:?}：状态文字色 {fg}（{st:?}）压 {bg} 只有 {c:.2}:1"
                    );
                }
                // 灰档（Dim）压底也要够（它不走 status_text_hex：dim 本身就够）。
                let dim = dim_hex();
                let c = contrast_ratio(&dim, &color(bg));
                assert!(
                    c >= CONTRAST_AA,
                    "{t:?}：灰状态色 {dim} 当文字色压 {bg} 只有 {c:.2}:1"
                );
            }
        }
    }

    /// **阶段 205：状态文字色不能跟原色差太远**（调亮是为了达标，不是换色）。
    ///
    /// ⚠️ **为什么**：调色是「保色相、只动明暗」⇒ 不该变成另一种颜色
    ///   ⇒ 判据：**红/绿/蓝三通道的相对大小不变**（还是同一个色系）。
    #[test]
    fn 状态文字色还是同一个色系() {
        for t in [Theme::Dark, Theme::Light, Theme::HighContrast] {
            CURRENT.with(|c| c.set(t));
            for st in [State::Ok, State::Warn, State::Err] {
                let raw = state_hex(st);
                let tuned = status_text_hex(st);
                if raw == tuned {
                    continue; // 本来就够 ⇒ 没动
                }
                let (r0, g0, b0) = parse_hex_rgb(raw).expect("原色是 hex");
                let (r1, g1, b1) = parse_hex_rgb(&tuned).expect("调过的色也是 hex");
                // ⇒ 混向黑或白 ⇒ **相对大小不变**（同增同减）。
                let same_order = (r0 >= g0) == (r1 >= g1) && (g0 >= b0) == (g1 >= b1);
                assert!(
                    same_order,
                    "{t:?}：{st:?} 的 {raw} 调成了 {tuned} ⇒ 色相变了"
                );
            }
        }
    }

    /// 状态药丸：底色与上面的字必须读得清（美化·地基 2/5）。
    ///
    /// ⚠️ 药丸底色 = 状态色往面板底混 0.84 ⇒ **字不能用状态色**
    /// （底和字是同一个色系，对比度只有 ~1.1:1）⇒ 必须用正文色。
    /// 三档状态 × 三套固定主题全查一遍。
    #[test]
    fn 状态药丸的对比度够_aa() {
        // 「跟随系统」没有显示服务时 panel_hex 走兜底 ⇒ 只查固定主题。
        // 直接拨线程局部的 CURRENT（不碰 set_theme：那会写 settings.ini）
        for t in [Theme::Dark, Theme::Light, Theme::HighContrast] {
            CURRENT.with(|c| c.set(t));
            let fg = fg_hex();
            for s in State::ALL {
                let bg = pill_bg_hex(s);
                let c = contrast_ratio(&fg, &bg);
                assert!(
                    c >= CONTRAST_AA,
                    "{t:?} 的药丸底色 {bg}（状态 {s:?}）上的字 {fg} 只有 {c:.2}:1"
                );
                // 灰档（Dim）由 pillcell 用 mix_hex 现算，同样要够
                let dim_bg = mix_hex(&dim_hex(), &panel_hex(), 0.84);
                let c = contrast_ratio(&fg, &dim_bg);
                assert!(
                    c >= CONTRAST_AA,
                    "{t:?} 的灰药丸底色 {dim_bg} 上的字只有 {c:.2}:1"
                );
            }
        }
    }

    /* ---------------- 视觉基线 v1 的新事实（阶段 200） ---------------- */

    /// ⚠️ **阶段 200 的核心断言：CSS 与 Rust 侧必须是同一份色值。**
    ///
    /// **为什么这条最重要**：以前 CSS 里写着一份 `@define-color`，Rust 侧
    /// （`bg_hex` / `panel_hex` / `chip_bg_hex` / `state_hex_for`）又抄了
    /// 一份 ⇒ **两份早就岔了**：
    /// - CSS 浅色 `pp_panel` = `#f7f8fa`，Rust 侧 `panel_hex()` = `#ffffff`
    ///   ⇒ cairo 自绘的药丸底色（混的是 `panel_hex`）跟 CSS 画的药丸
    ///   **不是一个颜色**；
    /// - CSS `pp_bg` = `#eceef1`，Rust 侧 `bg_hex()` = `#f3f4f6`。
    ///
    /// 这种岔没人报得出来（都是"能看"的颜色），但整屏看着就是"不协调"。
    /// ⇒ 现在色值只有一张表（[`Tokens`]），CSS 由它生成、Rust 侧从它取
    /// ⇒ 这条断言把「别再抄一份」钉死。
    #[test]
    fn css_与_rust_侧同源() {
        for t in [Theme::Dark, Theme::Light, Theme::HighContrast] {
            // 直接拨线程局部的 CURRENT（不碰 set_theme：那会写 settings.ini）
            CURRENT.with(|c| c.set(t));
            let css = css_text(t).expect("固定主题有 CSS");
            let color = |name| css_color_for_test(&css, name);
            assert_eq!(bg_hex(), color("pp_bg"), "{t:?}：bg_hex 与 CSS 的 pp_bg 不一致");
            assert_eq!(
                panel_hex(),
                color("pp_panel"),
                "{t:?}：panel_hex 与 CSS 的 pp_panel 不一致"
            );
            assert_eq!(
                chip_bg_hex(),
                color("pp_chip"),
                "{t:?}：chip_bg_hex 与 CSS 的 pp_chip 不一致"
            );
            assert_eq!(
                dim_hex(),
                color("pp_dim"),
                "{t:?}：dim_hex 与 CSS 的 pp_dim 不一致"
            );
            assert_eq!(
                fg_hex(),
                color("pp_fg"),
                "{t:?}：fg_hex 与 CSS 的 pp_fg 不一致"
            );
            assert_eq!(
                port_hex(),
                color("pp_port"),
                "{t:?}：port_hex 与 CSS 的 pp_port 不一致"
            );
            assert_eq!(
                state_hex(State::Ok),
                color("pp_ok"),
                "{t:?}：state_hex(Ok) 与 CSS 的 pp_ok 不一致"
            );
            assert_eq!(
                state_hex(State::Warn),
                color("pp_warn"),
                "{t:?}：state_hex(Warn) 与 CSS 的 pp_warn 不一致"
            );
            assert_eq!(
                state_hex(State::Err),
                color("pp_err"),
                "{t:?}：state_hex(Err) 与 CSS 的 pp_err 不一致"
            );
        }
    }

    /// 「块面」（代码块 / 日志块）必须**真的接到 CSS 上**。
    ///
    /// ⚠️ **为什么要单测**：加了令牌却不接到 CSS 上 ⇒ 那一层等于没加
    ///   （看着一样）—— 这正是 `输入面与选中面接到了css上` 那条断言的思路。
    #[test]
    fn 块面接到了_css_上() {
        for t in [Theme::Dark, Theme::Light, Theme::HighContrast] {
            let css = css_text(t).expect("固定主题有 CSS");
            for frag in [
                "@define-color pp_block",
                ".pp-gutter { background-color: @pp_block; }",
                ".pp-placeholder { background-color: @pp_block; }",
                // 日志块：正文切角 + 容器用内容面底 ⇒ 圆角才露得出来
                ".pp-log-block {",
                ".pp-log-scroll {",
            ] {
                assert!(css.contains(frag), "{t:?}：块面没接到 CSS 上（缺 {frag}）");
            }
            // 编辑器正文（TextView）也要用块面 ⇒ 跟页面分得开
            assert!(
                css.contains("textview {\n  background-color: @pp_block;"),
                "{t:?}：编辑器正文没用块面"
            );
            // ⚠️ **滚动容器反而要用内容面**：正文切了角 ⇒ 四角处要露出
            //   **页面底**才看得出圆角（若容器也是块面 ⇒ 露同色 ⇒ 白切）。
            assert!(
                css.contains(".pp-editor-scroll { background-color: @pp_panel; }"),
                "{t:?}：编辑器的滚动容器底色不是内容面 ⇒ 圆角/块面层次不对"
            );
            // 日志块：容器画圆角底 + 正文透明 ⇒ 才是一块圆角灰块
            assert!(
                css.contains(".pp-log-scroll {\n  background-color: @pp_block;\n  border-radius: 8px;\n}"),
                "{t:?}：日志块不是「圆角块面」⇒ 跟 Davish 的观感差一层"
            );
            // ⚠️ **阶段 230：值编辑器「能改」的时候要用内容面（白）**——
            //   灰块面在本程序里 = 只读内容 ⇒ 灰 ⇒ 看着像**被禁用**
            //   （用户 2026-12-13：「灰色的编辑器感觉怪怪的，灰色一般是表示禁用吧」）
            assert!(
                css.contains(".pp-value-input {"),
                "{t:?}：值编辑器没有「能改时用内容面」的规则"
            );
            assert!(
                css.contains(".pp-value-scroll { background-color: @pp_panel; }"),
                "{t:?}：值编辑器的滚动容器底色不是内容面 ⇒ 白正文四周会露一圈灰"
            );
            // ⚠️ **类选择器之间比的是「谁写在后面」** ⇒ 日志块的类必须在
            //   `.view` 之后（BASE 段）才赢 ⇒ 它必须在 COMPONENTS 段。
            let log_block = css.find(".pp-log-block {").unwrap_or(0);
            let dot_view = css.find(".view {").unwrap_or(0);
            assert!(
                log_block > dot_view,
                "{t:?}：.pp-log-block 写在 .view 之前 ⇒ 会被它盖掉（块面失效）"
            );
            // 编辑器正文（`.pp-editor`）显式是块面 ⇒ 免得又被 `.view` 盖掉
            assert!(
                css.contains(".pp-editor { background-color: @pp_block; }"),
                "{t:?}：编辑器正文没显式声明块面"
            );
        }
    }

    /// **视觉基线 v1 的两处形状约定**（Davish 那种"圆角 + 无重边框"的观感）：
    /// - 按钮有圆角（但 `.circular` 圆形按钮要排除）；
    /// - 表头跟内容区**同底色**（靠灰色小字分层，不靠一块更深的底）。
    #[test]
    fn 视觉基线的按钮圆角与表头同底() {
        for t in [Theme::Dark, Theme::Light, Theme::HighContrast] {
            let css = css_text(t).expect("固定主题有 CSS");
            assert!(
                css.contains("button:not(.circular) { border-radius: 6px; }"),
                "{t:?}：按钮没有圆角"
            );
            // 表头那条规则里必须用 pp_panel（内容面），不能再用 pp_bg（窗底）
            // ⚠️ **必须用 `rfind`**：规则写的是
            //   `treeview header button, .treeview header button {` ⇒
            //   这个子串在**一行里出现两次** ⇒ 用 `split().nth(1)` 拿到的是
            //   中间那截 ", ."（实测踩过）。
            let head = css
                .rfind("treeview header button")
                .and_then(|i| css[i..].split_once('{'))
                .and_then(|(_, rest)| rest.split_once('}'))
                .map(|(body, _)| body)
                .unwrap_or_default();
            assert!(
                head.contains("background-color: @pp_panel;"),
                "{t:?}：表头底色不是内容面（{head}）"
            );
        }
    }

    /// ⚠️ **回归钉**：**跟随系统**的令牌块也得定义**每一个**被 CSS 用到的
    /// 令牌 —— 少一个 ⇒ 引用它的规则**整条被 GTK 丢弃**（不报错，只是那条
    /// 规则不生效）⇒ "加了令牌却没生效"最难查。
    /// ⚠️ 阶段 200 实测：`system_tokens()` 里没有 `pp_block` ⇒ 跟随系统时
    ///   编辑器正文不是块面（而固定主题是）⇒ **同一段代码两种观感**。
    #[test]
    fn 跟随系统的令牌块不许缺令牌() {
        let Some(css) = css_text(Theme::System) else {
            // 拿不到系统色是合法的（无显示环境）—— 那就没有 CSS 可查。
            return;
        };
        for name in [
            "pp_bg",
            "pp_panel",
            "pp_card",
            "pp_block",
            "pp_fg",
            "pp_dim",
            "pp_border",
            "pp_hover",
            "pp_accent",
            "pp_accent_soft",
            "pp_input",
            "pp_selected",
            "pp_shadow",
        ] {
            assert!(
                css.contains(&format!("@define-color {name} ")),
                "跟随系统的令牌块缺 {name} ⇒ 引用它的规则会被 GTK 丢弃"
            );
        }
    }

    /// ⚠️ **回归钉**：**不许有裸的 `.view` 选择器**。
    ///
    /// GTK 4 里 `GtkTextView` 的样式类里**含 `view`**（用探针查过：
    /// `css_classes() == ["view", "pp-log-block"]`）⇒ BASE 里一条
    /// `entry, spinbutton, textview, .view { … }` 会让 **`.view` 在同一条
    /// 规则里排在后面** ⇒ **它赢** ⇒ 编辑器正文被刷成面板色（白）⇒
    /// 块面失效（阶段 200 实测：文件查看窗里正文是白的，日志块却是灰的 ——
    /// 差别只在日志块有个专属类、且写在后面）。
    /// ⇒ 只允许**带前缀**的 `.view`（`treeview.view` / `iconview.view`）。
    #[test]
    fn 不许有裸的_view_选择器() {
        for t in [Theme::Dark, Theme::Light, Theme::HighContrast] {
            let css = css_text(t).expect("固定主题有 CSS");
            for rule in css.split('}') {
                let sel = rule.split('{').next().unwrap_or("");
                for one in sel.split(',') {
                    let s = one.trim();
                    assert!(
                        s != ".view",
                        "{t:?}：CSS 里有裸的 `.view` 选择器 ⇒ 它会命中 TextView\
                         （GTK 4 里 TextView 带 `view` 类）⇒ 编辑器正文被刷成面板色、块面失效"
                    );
                }
            }
        }
    }

    /// **左侧分组导航**（阶段 201）的样式类必须都在。
    ///
    /// ⚠️ **为什么要钉**：这些类名是 Rust 侧 `add_css_class` 的**唯一契约**
    ///   ⇒ 被人删了 CSS 不会编译报错，只会「左栏长得像一摞默认按钮」。
    /// ⚠️ **`.pp-nav-item:checked` 要带 `button.` 前缀**：Adwaita 给
    ///   `GtkToggleButton` 的默认样式类里就带 `flat` ⇒ BASE 里那条
    ///   `button.flat:checked`（特异度 0,2,1）比 `.pp-nav-item:checked`
    ///   （0,2,0）更具体 ⇒ 不带前缀就**赢不了** ⇒ 选中项是淡蓝底而不是
    ///   灰底（实测像素 (232,240,252) = accent_soft）。
    #[test]
    fn 导航栏的样式类都在() {
        for t in [Theme::Dark, Theme::Light, Theme::HighContrast] {
            let css = css_text(t).expect("固定主题有 CSS");
            for frag in [
                ".pp-nav-rail {",
                ".pp-nav-item {",
                "button.pp-nav-item:checked {",
                ".pp-nav-count {",
            ] {
                assert!(css.contains(frag), "{t:?}：导航栏缺 {frag}");
            }
        }
    }

    /// ⚠️ **回归钉**：行高**只能**由代码层决定（`density::row_padding()`）。
    ///
    /// GTK 4.18 的 TreeView 没有 `cell` 这个 CSS 节点 ⇒ 以前 theme.rs 里
    /// 那条 `treeview.view cell { padding: 4px 7px; }` 是**空转**的，
    /// 而单测还把它当成"行高已定"的证据 ⇒ **假绿**。
    /// ⇒ 现在钉死：CSS 里**不许**再出现那条无效规则。
    #[test]
    fn 行高只由代码层说了算() {
        for t in [Theme::Dark, Theme::Light, Theme::HighContrast] {
            let css = css_text(t).expect("固定主题有 CSS");
            assert!(
                !css.contains("treeview.view cell {"),
                "{t:?}：又写回了 `treeview.view cell` 规则（GTK 4.18 里没有这个节点 ⇒ 空转）"
            );
        }
    }

    /* ---------------- 阶段 233：跨平台观感统一 ---------------- */

    /// **固定主题必须写死随包字体族** —— 这是「两端看起来是同一个软件」的核心。
    #[test]
    fn 固定主题的_css_里有_明确的字体族() {
        for t in [Theme::Light, Theme::Dark, Theme::HighContrast] {
            let css = css_text(t).expect("固定主题有 CSS");
            assert!(
                css.contains(crate::visual_assets::UI_FAMILY),
                "{t:?}：缺界面字体族 {:?}",
                crate::visual_assets::UI_FAMILY
            );
            assert!(
                css.contains(crate::visual_assets::MONO_FAMILY),
                "{t:?}：缺等宽字体族 {:?}",
                crate::visual_assets::MONO_FAMILY
            );
        }
    }

    /// **`System` 主题不许被随包字体污染** —— 它承诺「完全跟随系统」。
    #[test]
    fn 跟随系统_不注入随包字体族() {
        // ⚠️ 没有显示服务时 `system_tokens()` 是 None ⇒ 这条测不了，跳过。
        let Some(css) = css_text(Theme::System) else {
            return;
        };
        assert!(
            !css.contains("Noto Sans CJK SC"),
            "「跟随系统」不该用随包字体（它要跟着系统走）"
        );
        assert!(
            css.contains("font-family: monospace;"),
            "「跟随系统」的技术值应当用系统的等宽字体"
        );
    }

    /// **等宽场景不许再写 `monospace`**（固定主题下它会落到平台默认等宽字体
    /// ⇒ 两端不一致）。
    #[test]
    fn 固定主题里_不许残留_monospace() {
        for t in [Theme::Light, Theme::Dark, Theme::HighContrast] {
            let css = css_text(t).expect("固定主题有 CSS");
            assert!(
                !css.contains("font-family: monospace;"),
                "{t:?}：还有 `monospace` ⇒ 那个会落到平台默认等宽字体 ⇒ 两端不一致"
            );
        }
    }

    /// **新装默认浅色，老用户维持跟随系统**（阶段 233 的拍板口径）。
    #[test]
    fn 新装默认浅色_老用户不动() {
        // 全新安装：没有 settings.ini，也没存过主题
        assert_eq!(default_theme_for(false, None), Theme::Light);
        // 老用户：有 settings.ini，但从来没碰过主题
        assert_eq!(default_theme_for(true, None), Theme::System);
        // 显式存过的，一律按他存的来
        assert_eq!(default_theme_for(false, Some("dark")), Theme::Dark);
        assert_eq!(default_theme_for(true, Some("light")), Theme::Light);
        assert_eq!(default_theme_for(true, Some("system")), Theme::System);
        assert_eq!(default_theme_for(true, Some("contrast")), Theme::HighContrast);
        // 存了但值不认识 ⇒ 仍旧是跟随系统（**不改老用户观感**）
        assert_eq!(default_theme_for(true, Some("看不懂")), Theme::System);
    }

}
