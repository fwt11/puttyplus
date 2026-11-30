//! 界面「**设计标准**」构件层（阶段 195）。
//!
//! **为什么有这一层**：用户 2026-11-28 看了同类产品 Davish 的容器页
//! ⇒ 判定「设计比我们高一档」⇒ 要求**全程序照这个标准改**。
//! ⇒ 但**不能每页各画各的**（必然走样、改一处忘一处）⇒ 把这几样收成
//! **可复用的构件** ⇒ 各页只管**摆位置**。
//!
//! 这一族构件（**全部只用我们主题里已经有的 CSS 类**）：
//! - [`stat_card`]：**概览卡**（标题 ＋ 大数字 ＋ 说明 ＋ 进度条）；
//! - [`gauge`]：**环形仪表**（cairo 自绘）；
//! - [`meter`]：细进度条（cairo 自绘）；
//! - [`count_button`] / [`set_count`]：**带计数的分类按钮**；
//! - [`avatar_color`]：**彩色标识**取色（纯函数 ⇒ 可单测）。
//!
//! ⚠️ **只借鉴信息架构与视觉思路，不抄代码**：Davish 是 **GPL-3.0**，
//!   我们是 MIT ⇒ 不复制它的代码 / CSS / 图标资源（它的图标来自自己的
//!   `davi-icons`）⇒ 只做「同一类问题、同一种解法」的**独立实现**。
//!
//! ⚠️ **cairo 自绘的两处**（进度条 / 环形仪表）：GTK4 没有内建的
//!   「细进度条」控件 ⇒ 自己画（Windows 终端后端早就在用 cairo ⇒ 有底子）。

use gtk::prelude::*;
use gtk::cairo;

/// 画圆角矩形（cairo-rs 未必暴露 `rounded_rectangle` ⇒ 自己画）。
pub fn round_rect(cr: &cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -std::f64::consts::FRAC_PI_2, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, std::f64::consts::FRAC_PI_2);
    cr.arc(x + r, y + h - r, r, std::f64::consts::FRAC_PI_2, std::f64::consts::PI);
    cr.arc(x + r, y + r, r, std::f64::consts::PI, 3.0 * std::f64::consts::FRAC_PI_2);
    cr.close_path();
}

/// **细进度条**（cairo 自绘）。
///
/// `frac` 是 0..1 的占比（>1 会被截到 1）；`color` 是填充色。
pub fn meter(frac: f64, color: (f64, f64, f64)) -> gtk::DrawingArea {
    let da = gtk::DrawingArea::new();
    da.set_content_width(200);
    da.set_content_height(6);
    da.set_valign(gtk::Align::Start);
    da.set_hexpand(true);
    da.set_draw_func(move |_da, cr, w, h| {
        let (wf, hf) = (w as f64, h as f64);
        cr.set_source_rgb(0.90, 0.92, 0.95);
        round_rect(cr, 0.0, 0.0, wf, hf, hf / 2.0);
        cr.fill();
        let f = frac.clamp(0.0, 1.0);
        if f > 0.0 {
            cr.set_source_rgb(color.0, color.1, color.2);
            round_rect(cr, 0.0, 0.0, wf * f, hf, hf / 2.0);
            cr.fill();
        }
    });
    da
}

/// **环形仪表**（cairo 自绘）——「运行中 6 / 6」旁边那个圈。
///
/// ⚠️ **画法单独一个函数**（[`draw_gauge`]）⇒ 数据变了可以**重设**
///   （`set_gauge`）而不必重建控件。
pub fn gauge(done: usize, total: usize) -> gtk::DrawingArea {
    let da = gtk::DrawingArea::new();
    da.set_content_width(56);
    da.set_content_height(56);
    da.set_halign(gtk::Align::End);
    da.set_valign(gtk::Align::Center);
    da.set_draw_func(move |_da, cr, w, h| draw_gauge(cr, w, h, done, total));
    da
}

/// 画环形仪表（[`gauge`] 与 `set_gauge` 共用 ⇒ 口径一致）。
fn draw_gauge(cr: &cairo::Context, w: i32, h: i32, done: usize, total: usize) {
    let cx = w as f64 / 2.0;
    let cy = h as f64 / 2.0;
    let r = (w.min(h) as f64 / 2.0) - 4.0;
    // 轨道
    cr.set_source_rgb(0.90, 0.92, 0.96);
    cr.set_line_width(4.5);
    cr.arc(cx, cy, r, 0.0, 2.0 * std::f64::consts::PI);
    cr.stroke();
    // 进度
    if total > 0 {
        let frac = (done as f64 / total as f64).clamp(0.0, 1.0);
        cr.set_source_rgb(0.24, 0.45, 0.95);
        cr.set_line_width(4.5);
        cr.arc(
            cx,
            cy,
            r,
            -std::f64::consts::FRAC_PI_2,
            -std::f64::consts::FRAC_PI_2 + frac * 2.0 * std::f64::consts::PI,
        );
        cr.stroke();
    }
}

/// **概览卡**：标题 ＋ 大数字 ＋ 说明 ＋ 进度条。
///
/// ⚠️ **大数字用 Adwaita 自带的 `title-3`**（GTK4 内建 ⇒ 不必自己加 CSS）
///   ⇒ 换主题也跟着走。
pub struct StatCard {
    /// 卡片本体（`.pp-card`）。
    pub root: gtk::Box,
    /// 大数字（可随时改文字）。
    pub value: gtk::Label,
    /// 说明行（可随时改文字）。
    pub sub: gtk::Label,
    /// 进度条（**可以没有** ⇒ 第三张卡放环形仪表）。
    pub meter: Option<gtk::DrawingArea>,
    /// 环形仪表（**可以没有** ⇒ 前两张卡只有进度条）。
    pub gauge: Option<gtk::DrawingArea>,
}

impl StatCard {
    /// 改大数字。
    pub fn set_value(&self, text: &str) {
        self.value.set_text(text);
    }
    /// 改说明行。
    pub fn set_sub(&self, text: &str) {
        self.sub.set_text(text);
    }
    /// 改进度条的占比与颜色（**重新画** ⇒ 换 `frac` / 颜色都要重设）。
    pub fn set_meter(&self, frac: f64, color: (f64, f64, f64)) {
        let Some(da) = self.meter.as_ref() else {
            return;
        };
        da.set_draw_func(move |_da, cr, w, h| {
            let (wf, hf) = (w as f64, h as f64);
            cr.set_source_rgb(0.90, 0.92, 0.95);
            round_rect(cr, 0.0, 0.0, wf, hf, hf / 2.0);
            cr.fill();
            let f = frac.clamp(0.0, 1.0);
            if f > 0.0 {
                cr.set_source_rgb(color.0, color.1, color.2);
                round_rect(cr, 0.0, 0.0, wf * f, hf, hf / 2.0);
                cr.fill();
            }
        });
        da.queue_draw();
    }
    /// 改环形仪表（`done / total`）。
    pub fn set_gauge(&self, done: usize, total: usize) {
        let Some(da) = self.gauge.as_ref() else {
            return;
        };
        da.set_draw_func(move |_da, cr, w, h| draw_gauge(cr, w, h, done, total));
        da.queue_draw();
    }
}

/// 建一张**概览卡**。
///
/// `meter` 传 `Some((占比, 颜色))` 就带进度条；传 `None` 就只有三行字
/// （第三张卡塞环形仪表时用这个）。
pub fn stat_card(
    title: &str,
    value: &str,
    sub: &str,
    meter: Option<(f64, (f64, f64, f64))>,
) -> StatCard {
    let root = gtk::Box::new(gtk::Orientation::Vertical, 4);
    root.add_css_class("pp-card");
    root.set_hexpand(true);

    let t = gtk::Label::new(Some(title));
    t.add_css_class("dim-label");
    t.set_xalign(0.0);
    root.append(&t);

    let v = gtk::Label::new(Some(value));
    v.add_css_class("title-3");
    v.set_xalign(0.0);
    root.append(&v);

    let s = gtk::Label::new(Some(sub));
    s.add_css_class("pp-card-sub");
    s.set_xalign(0.0);
    root.append(&s);

    let bar = meter.map(|(f, c)| {
        let m = meter_bar(f, c);
        root.append(&m);
        m
    });

    StatCard {
        root,
        value: v,
        sub: s,
        meter: bar,
        gauge: None,
    }
}

/// 内部用的进度条构造（`stat_card` 走它）。
fn meter_bar(frac: f64, color: (f64, f64, f64)) -> gtk::DrawingArea {
    meter(frac, color)
}

/// 建一张**概览卡**，**带侧边小控件**（如环形仪表）。
///
/// ⚠️ **为什么单独一个**：第三张卡是「运行中 6 / 6」＋ 旁边的圈 ⇒ 侧边
///   控件得跟大数字**同一行** ⇒ 通用版（`stat_card`）把大数字独占一行。
pub fn stat_card_with_side(
    title: &str,
    value: &str,
    sub: &str,
    side: gtk::DrawingArea,
) -> StatCard {
    let root = gtk::Box::new(gtk::Orientation::Vertical, 4);
    root.add_css_class("pp-card");
    root.set_hexpand(true);

    let t = gtk::Label::new(Some(title));
    t.add_css_class("dim-label");
    t.set_xalign(0.0);
    root.append(&t);

    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let v = gtk::Label::new(Some(value));
    v.add_css_class("title-3");
    v.set_xalign(0.0);
    v.set_valign(gtk::Align::Center);
    row.append(&v);
    row.append(&side);
    root.append(&row);

    let s = gtk::Label::new(Some(sub));
    s.add_css_class("pp-card-sub");
    s.set_xalign(0.0);
    root.append(&s);

    StatCard {
        root,
        value: v,
        sub: s,
        meter: None,
        gauge: Some(side),
    }
}

/// **带计数的分类按钮**（如「全部 6」）。
///
/// ⚠️ **文字里带计数**（不是另开一列）⇒ 一眼能看出「这一类有几个」。
pub fn count_button(text: &str) -> gtk::Button {
    let b = gtk::Button::with_label(text);
    b.add_css_class("flat");
    b
}

/* ---------------- 左侧分组导航（阶段 201，对标 Davish 的侧栏） ---------------- */

/// **导航项**：图标 ＋ 文字 ＋ **右对齐的计数**。
///
/// ⚠️ **为什么计数单独一列**：Davish 那种侧栏里，计数是**右对齐**的一列
///   ⇒ 扫一眼就知道哪一类多；而且文字长短**不影响**计数的位置
///   （计数塞在文字后面的话，「运行中 3」和「所有数据卷 21」两行会错开）。
///
/// ⚠️ **用 ToggleButton 而非 Button**：导航是**单选**语义（当前在哪个组）
///   ⇒ GTK 的按钮组天生单选（点已选中的那颗不会把它关掉）。
#[derive(Clone)]
pub struct NavItem {
    /// 整颗按钮（挂进导航栏）。
    pub root: gtk::ToggleButton,
    /// **项名标签**（图标右边那个）。
    ///
    /// ⚠️ **留着句柄是为了量「字装不装得下」**（阶段 211）：窗口矮的时候
    ///   GTK 会压缩导航项 ⇒ 字被裁 ⇒ 冒烟要能读到「这一项的文字有多高」
    ///   才能断言「没被裁」。
    pub text_label: gtk::Label,
    /// 计数标签（刷新时改它的文字）。
    pub count: gtk::Label,
    /// 项的文字（**留着** ⇒ 冒烟能读「这一项叫什么」；按钮自己的
    /// `label()` 拿不到 —— 我们是自己摆内容的，没用 `with_label`）。
    pub label: String,
}

/// 建一个**导航项**。
///
/// ⚠️ **图标可以没有**（`icon` 传 `None`）⇒ 因为**图标主题不一定有那个
///   名字**（本机 Adwaita 目录是空的 ⇒ 实际用的是 bloom / Papirus）
///   ⇒ 调用方应当用 [`first_existing_icon`] 挑一个**确实存在**的。
pub fn nav_item(icon: Option<&str>, label: &str, count: usize) -> NavItem {
    let b = gtk::ToggleButton::new();
    b.add_css_class("pp-nav-item");
    // ⚠️ **不要用 `with_label`**：那会给按钮塞一个自己的 label 节点 ⇒
    //   再 `set_child` 就冲突了 ⇒ 这里自己摆内容。
    b.set_has_frame(false);

    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    if let Some(name) = icon {
        let img = gtk::Image::from_icon_name(name);
        img.set_pixel_size(16);
        img.add_css_class("pp-nav-icon");
        row.append(&img);
    }
    let lbl = gtk::Label::new(Some(label));
    lbl.set_xalign(0.0);
    lbl.set_hexpand(true);
    // ⚠️ **长名字截断**（左栏只有 168px ⇒ 「所有数据卷」这类长词要能截）
    lbl.set_ellipsize(gtk::pango::EllipsizeMode::End);
    row.append(&lbl);

    let cnt = gtk::Label::new(Some(&count.to_string()));
    cnt.add_css_class("pp-nav-count");
    cnt.set_xalign(1.0);
    row.append(&cnt);

    b.set_child(Some(&row));
    NavItem {
        root: b,
        text_label: lbl,
        count: cnt,
        label: label.to_string(),
    }
}

/// 改**导航项**的计数。
pub fn set_nav_count(item: &NavItem, count: usize) {
    item.count.set_text(&count.to_string());
}

/// 从一组候选里挑**第一个主题里确实存在**的图标名。
///
/// ⚠️ **为什么需要**：图标名是**主题相关**的 —— 本机 `/usr/share/icons/Adwaita`
///   是**空的**（实际用 bloom / Papirus）⇒ 写死一个名字可能画成「缺图占位符」
///   （用户 2026-11-28 就报过「页签图标在系统主题里存在」那条断言）。
///   ⇒ 挑不到就返回 `None` ⇒ 那一项**只显示文字**（总比缺图强）。
pub fn first_existing_icon(candidates: &[&'static str]) -> Option<&'static str> {
    let Some(display) = gtk::gdk::Display::default() else {
        return None;
    };
    let theme = gtk::IconTheme::for_display(&display);
    candidates
        .iter()
        .find(|name| theme.has_icon(*name))
        .copied()
}

/// **导航分组标题**（Davish 侧栏里那个「容器」「镜像」的小灰字）。
pub fn nav_section(title: &str) -> gtk::Label {
    let l = gtk::Label::new(Some(title));
    // ⚠️ **复用 `.pp-section`**（小一号、半调、加粗）⇒ 与页面里的分组标题
    //   是同一套观感 ⇒ 不用再发明一个类。
    l.add_css_class("pp-section");
    l.set_xalign(0.0);
    l.set_margin_top(10);
    l.set_margin_bottom(2);
    l.set_margin_start(8);
    l
}

/// 建一组**互斥**的分类按钮（**单选**语义）。
///
/// ⚠️ **为什么收进构件层**：容器页（阶段 195）、镜像页 / 网络页（阶段 198）
///   都要「几颗只能选一颗的按钮」⇒ 每页各写一遍必然走样。
///
/// ⚠️ **为什么用 `set_group`、不自己写锁**：GTK 的按钮组天生就是**单选**
///   ⇒ 点已选中的那颗**不会**把它关掉（正是我们要的）⇒ 容器页当年手写的
///   那把「锁」（关掉别人会**又触发别人的 toggled** ⇒ 不挡一下就递归）
///   在这里不必重演。
pub fn exclusive_toggles(labels: &[&str]) -> Vec<gtk::ToggleButton> {
    let mut out: Vec<gtk::ToggleButton> = Vec::new();
    let mut group: Option<gtk::ToggleButton> = None;
    for l in labels {
        let b = gtk::ToggleButton::with_label(l);
        b.add_css_class("flat");
        match &group {
            Some(g) => b.set_group(Some(g)),
            None => group = Some(b.clone()),
        }
        out.push(b);
    }
    // ⚠️ **默认选第一颗**（不然三颗都灰着，用户不知道该点哪颗）。
    if let Some(first) = out.first() {
        first.set_active(true);
    }
    out
}

/// 改**带计数分类按钮**的文字（`label` ＋ 计数）。
///
/// ⚠️ **为什么单独一个函数**：按钮文字的拼法（「全部 6」）散在多处
///   ⇒ 迟早有一处漏掉空格或顺序 ⇒ 收在这里。
pub fn set_count<B: IsA<gtk::Button>>(btn: &B, label: &str, count: usize) {
    btn.set_label(&format!("{label} {count}"));
}

/// **彩色标识**取色（纯函数 ⇒ 可单测）。
///
/// ⚠️ **同一个种子永远同一个颜色**（哈希）⇒ 同一个容器每次刷新颜色不变
///   ⇒ 用户能靠颜色认容器。
pub fn avatar_color(seed: &str) -> (f64, f64, f64) {
    const PALETTE: [(f64, f64, f64); 6] = [
        (0.36, 0.62, 0.98),
        (0.55, 0.45, 0.95),
        (0.20, 0.72, 0.50),
        (0.95, 0.62, 0.25),
        (0.90, 0.36, 0.48),
        (0.30, 0.72, 0.78),
    ];
    let mut h: u64 = 0;
    for b in seed.as_bytes() {
        h = h.wrapping_mul(31).wrapping_add(*b as u64);
    }
    PALETTE[(h % PALETTE.len() as u64) as usize]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 彩色标识同种子同颜色() {
        assert_eq!(avatar_color("nginx"), avatar_color("nginx"));
        assert_ne!(avatar_color("nginx"), avatar_color("postgres"));
    }

    #[test]
    fn 彩色标识永远是调色板里的颜色() {
        let all = [
            (0.36, 0.62, 0.98),
            (0.55, 0.45, 0.95),
            (0.20, 0.72, 0.50),
            (0.95, 0.62, 0.25),
            (0.90, 0.36, 0.48),
            (0.30, 0.72, 0.78),
        ];
        for name in ["a", "eng_tut", "some-mysql", "", "很长很长很长的名字"] {
            let c = avatar_color(name);
            assert!(all.contains(&c), "「{name}」的颜色 {c:?} 不在调色板里");
        }
    }
}
