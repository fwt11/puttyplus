//! 空态规范（阶段 80 / 审计 P2-1）：**标题 + 一句解释 + 一个主 CTA**（可选一个次 CTA）。
//!
//! 以前每个地方的空态各写各的：有的是一行字，有的是一行**会被选中的**
//! Label（私钥管理器），有的干脆一片空白 ⇒ 用户看着像"功能坏了"。
//!
//! 现在所有空态都从 [`EmptyState`] 走：
//! - `primary` **不是 Option** ⇒ 没有主 CTA 的空态**构造不出来**
//!   （编译期就挡住"忘了放主按钮"这种事）；
//! - 文案与图标只有一份（[`all_empty_states`]），单元测试照它逐条断言。
//!
//! ⚠️ 图标名必须是**当前主题里真的存在**的：Adwaita 没有 `emblem-ok-symbolic`
//! （只有 Papirus 有）⇒ GTK 会静默回退成一个默认图标，看着完全不是那个意思。

use gtk::prelude::*;
use crate::i18n::tr;

/// 一个 CTA（按钮）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cta {
    /// 按钮文字。
    pub label: &'static str,
    /// 图标名（Adwaita 里真的存在的）。
    pub icon: &'static str,
}

/// 空态的内容。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmptyState {
    /// 标题：一句话说这是什么。
    pub title: String,
    /// 解释：为什么是空的 / 下一步能干什么。
    pub desc: String,
    /// **主 CTA**（必填）。
    pub primary: Cta,
    /// 次 CTA（可选）。
    pub secondary: Option<Cta>,
    /// **插画**（P4，阶段 234）：标题上方那枚极简线描。
    ///
    /// ⚠️ 纯装饰、**不承载语义**（语义在标题与说明里）⇒ 可以随时换掉。
    /// ⚠️ 单色、跟图标同一套描边语言（线性、圆角接头）⇒ 不抢 CTA 的注意力。
    pub ill: Ill,
}

/// 空态插画（P4）：四款极简线描 + 不画。
///
/// ⚠️ **自绘（cairo）而不是图标字体**：图标主题里没有「空盒子」「断线」
///   这类场景插画，而拿 `folder-open-symbolic` 之类充数语义不对。
/// ⚠️ **单色**（走 `theme::dim_hex()`）⇒ 深浅主题自适应、跟正文一个调子。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Ill {
    /// 不画（默认）。
    #[default]
    None,
    /// 空盒子：列表/队列空了。
    EmptyBox,
    /// 放大镜：搜了但没结果。
    Search,
    /// 断线：连不上 / 掉线。
    Unplugged,
    /// 数据库轮廓：没连库 / 库里没对象。
    Database,
}

impl EmptyState {
    /// 造一个空态（主 CTA 必填）。
    pub fn new(title: &str, desc: &str, primary: Cta) -> Self {
        Self {
            title: title.to_string(),
            desc: desc.to_string(),
            primary,
            secondary: None,
            ill: Ill::None,
        }
    }

    /// 加一个次 CTA。
    pub fn with_secondary(mut self, c: Cta) -> Self {
        self.secondary = Some(c);
        self
    }

    /// 配一枚插画。
    pub fn with_ill(mut self, ill: Ill) -> Self {
        self.ill = ill;
        self
    }
}

/* ---------------- 全应用用到的空态 ---------------- */

/// 侧栏：一条连接都没有。
pub fn sidebar() -> EmptyState {
    EmptyState::new(
        tr("还没有连接"),
        tr("连一台机器、传个文件、跑个数据库查询 —— 先建一个连接。"),
        Cta {
            label: tr("新建连接"),
            icon: "list-add-symbolic",
        },
    )
    .with_ill(Ill::EmptyBox)
}

/// 私钥管理器：~/.ssh 里一把钥匙都没有。
///
/// `has_ssh_dir` = ~/.ssh 目录在不在（说明文字不一样：
/// 「没找到私钥」与「目录还不存在」是两回事）。
pub fn keys(has_ssh_dir: bool) -> EmptyState {
    let desc = if has_ssh_dir {
        tr("~/.ssh 下没有找到私钥。生成一对就能用了。")
    } else {
        tr("~/.ssh 目录还不存在，先生成一对密钥（会一并建好目录）。")
    };
    EmptyState::new(
        tr("还没有密钥"),
        desc,
        Cta {
            label: tr("生成第一对密钥"),
            icon: "document-new-symbolic",
        },
    )
    .with_ill(Ill::EmptyBox)
}

/// 传输队列：一批都没传。
pub fn queue() -> EmptyState {
    EmptyState::new(
        tr("还没有传输"),
        tr("从文件面板拖一个文件过去，或在文件菜单里选「传输…」。"),
        Cta {
            label: tr("打开传输队列"),
            icon: "folder-download-symbolic",
        },
    )
    .with_ill(Ill::EmptyBox)
}

/// 通知中心：一条通知都没有。
pub fn notifications() -> EmptyState {
    EmptyState::new(
        tr("还没有通知"),
        tr("传输完成、连接失败这些事会记在这里，错过桌面通知也还能回看。"),
        Cta {
            label: tr("知道了"),
            icon: "dialog-information-symbolic",
        },
    )
    .with_ill(Ill::EmptyBox)
}

/// 容器工作台：**一台容器都没有**。
pub fn docker_empty() -> EmptyState {
    EmptyState::new(
        tr("这台服务器上没有容器"),
        tr("用 docker compose 起一个，或先去「镜像」页看看有哪些可用的镜像。"),
        Cta {
            label: tr("刷新"),
            icon: "view-refresh-symbolic",
        },
    )
    .with_ill(Ill::EmptyBox)
}

/// 容器工作台：**取不到容器**（连不上 / 没权限 / 没装 docker）。
///
/// ⚠️ **为什么按后端的错误分类给不同标题**：最常见的三个「第一分钟错误」
///   ——远端没装 docker、当前账号不在 docker 组、docker 守护进程没起
///   ——在界面上**长得一模一样** ⇒ 用户只能猜 ⇒ 标题说清楚是哪一种。
pub fn docker_error(kind: DockerErrorKind, msg: &str) -> EmptyState {
    let title = match kind {
        DockerErrorKind::NoDocker => tr("这台服务器上没有 Docker"),
        DockerErrorKind::NoPermission => tr("没有访问 Docker 的权限"),
        DockerErrorKind::NotRunning => tr("Docker 服务没有运行"),
        DockerErrorKind::TooOld => tr("Docker 版本太老"),
        DockerErrorKind::Other => tr("取不到容器"),
    };
    EmptyState::new(
        title,
        msg,
        Cta {
            label: tr("重试"),
            icon: "view-refresh-symbolic",
        },
    )
    .with_ill(Ill::Unplugged)
}

/// 容器工作台的错误**分类**（决定空态的标题）。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DockerErrorKind {
    /// 远端没装 docker。
    NoDocker,
    /// 当前账号不在 docker 组。
    NoPermission,
    /// docker 守护进程没起。
    NotRunning,
    /// docker 版本太老（模板不支持）。
    TooOld,
    /// 认不出来。
    Other,
}

/// 快速命令管理器：一条都没有。
///
/// ⚠️ **这个空态以前是列表里的一行 Label**（阶段 174 / UI-13）：
///   GTK4 的 `ListBox` 会把**非 row 的子控件包成一行**（实测）⇒
///   那行提示**能被方向键选中** ⇒ 用户看着像「空列表里有东西」。
///   ⇒ 现在它**待在列表外面**，而且主 CTA 直接是「新建第一条」。
pub fn quick_commands() -> EmptyState {
    EmptyState::new(
        tr("还没有快速命令"),
        tr("把常用的一行命令存成一条，点一下就敲进当前终端。"),
        Cta {
            label: tr("新建第一条"),
            icon: "list-add-symbolic",
        },
    )
    .with_ill(Ill::EmptyBox)
}

/// 数据库工作台：**当前会话里还没有数据库连接**（阶段 175 / UI-06）。
///
/// ⚠️ **为什么不再摆品牌区**（审核 P1-3）：原来未连接时摆的是**大号应用
///   图标 ＋ 产品名 ＋ 「数据库工作台」**⇒ 占满视觉中心，用户看到的是
///   「品牌」不是「现在该干什么」⇒ 空态应当**以任务为主**。
///
/// ⚠️ **主 CTA 走既有流程**：`newmenu::run_in_session(…, "new_db")`
///   —— 不在这里复制一份建连接的逻辑（审核验收：「不在测试中复制一份
///   逻辑」）。
///
/// ⚠️ **次 CTA 只在选过连接时才有**：「重新连接」要有连接可重连；
///   一次都没选过时摆它 = 摆一个点了没反应的按钮。
pub fn db_not_connected(has_profile: bool) -> EmptyState {
    let s = EmptyState::new(
        tr("还没有数据库连接"),
        tr("从数据库清单里选一条连上，或者新建一条。清单是全局一份，不绑定会话。"),
        Cta {
            // ⚠️ 阶段 222：CTA 打开的是**数据库清单**窗口（不是"给当前会话建一条"）
            label: tr("连接数据库…"),
            icon: "drive-harddisk-symbolic",
        },
    );
    let s = s.with_ill(Ill::Database);
    if has_profile {
        s.with_secondary(Cta {
            label: tr("重新连接"),
            icon: "view-refresh-symbolic",
        })
    } else {
        s
    }
}

/// 数据库工作台：**连过了，但没连上**（阶段 175 / UI-06）。
///
/// ⚠️ **为什么单独一种**（审核验收：「不把『没连接』『连接失败』『没有表』
///   混为一谈」）：选过连接却连不上 ⇒ 用户要的是**重试**，不是「新建」。
pub fn db_failed() -> EmptyState {
    EmptyState::new(
        tr("数据库连接没有连上"),
        tr("刚才那条连接没能建立。点「重新连接」再试一次，或者换一个连接。"),
        Cta {
            label: tr("重新连接"),
            icon: "view-refresh-symbolic",
        },
    )
    .with_secondary(Cta {
        label: tr("连接数据库…"),
        icon: "drive-harddisk-symbolic",
    })
    .with_ill(Ill::Unplugged)
}

/// 数据库工作台：**连上了，但这个库还没有对象**（阶段 175 / UI-06）。
///
/// ⚠️ 三个动作（浏览对象 / 写一条查询 / 执行历史）都是**真动作**，
///   界面上还是那三个行按钮（见 `dbui::refresh_empty`）⇒ 这里登记它们
///   是为了**统一清点**：标题、解释、CTA 不许是空的。
pub fn db_connected() -> EmptyState {
    EmptyState::new(
        tr("当前库还没有对象"),
        tr("左边的对象树里看表、视图、函数；也可以直接写一条 SQL 跑起来。"),
        Cta {
            label: tr("浏览对象"),
            icon: "view-list-symbolic",
        },
    )
    .with_ill(Ill::Database)
}

/// 全应用声明过的空态（单元测试照这份清单断言）。
pub fn all_empty_states() -> Vec<EmptyState> {
    vec![
        sidebar(),
        keys(true),
        queue(),
        notifications(),
        docker_empty(),
        quick_commands(),
        // ⚠️ **数据库工作台的三种状态**（阶段 175 / UI-06）：「没连接」
        //   「连失败」「连上了但没对象」**不许混为一谈**。
        db_not_connected(false),
        db_not_connected(true),
        db_failed(),
        db_connected(),
        // ⚠️ **错态也要有解释**（测试钩子照这条断言「解释不许是空的」）
        //   ⇒ 这里给一条真会出现的说明。
        docker_error(DockerErrorKind::Other, "远程执行 docker 命令失败"),
    ]
}

/* ---------------- 目录列表为空时的提示（阶段 241） ---------------- */

/// **目录列表是空的**时的提示文案。
///
/// ⚠️ **为什么不是完整的 [`EmptyState`]**：目录空**没有下一步可点**
///   （没有文件 ⇒ 没有「新建」「打开」这类能点的动作）⇒ 硬凑一个主 CTA
///   只会摆一颗**点了没反应**的按钮 ⇒ 这里只给**一行字**。
///
/// ⚠️ **为什么要有**：用户 2026-12-17：「空文件夹不要什么都不显示，用户搞不清
///   是还没加载出来还是根本没有文件。操作系统上的空文件夹一般都会明确的显示
///   「该文件夹为空」」⇒ 四处目录浏览（主文件面板 / 容器文件页 / 卷内容页 /
///   上传内容选择窗）**共用这一句** ⇒ 口径一致、改一处就够。
pub fn folder_empty() -> &'static str {
    tr("该文件夹为空")
}

/// **过滤后一个都不剩**时的文案。
///
/// ⚠️ **不能也说「该文件夹为空」**：文件夹里**有**文件，只是被过滤词筛没了
///   ⇒ 说空了是**假话** ⇒ 用户会以为文件丢了（用户 2026-12-17 的诉求就是
///   「别让用户猜」⇒ 猜错了更糟）。
pub fn no_match() -> &'static str {
    tr("没有匹配的文件")
}

/// 目录列表的**空态判定**（**纯函数** ⇒ 四处共用一个口径、可单测）。
///
/// - `total`：目录里**本来**有多少条目（后端给的，**不含**「..」这种导航行）；
/// - `visible`：**真正显示出来**的条目数（去掉隐藏项 ＋ 过滤）；
/// - `filtering`：过滤词**正开着**（工具条上那个 🔍）。
///
/// 返回 `None` = 不显示提示（有东西 ⇒ 不用废话）。
pub fn folder_list_hint(total: usize, visible: usize, filtering: bool) -> Option<&'static str> {
    if visible > 0 {
        return None;
    }
    if total == 0 {
        // 文件夹**真的是空的**（连隐藏项都没有）。
        return Some(folder_empty());
    }
    if filtering {
        // 目录里有东西，只是被过滤词筛没了 ⇒ 不能说「为空」。
        return Some(no_match());
    }
    // ⚠️ **只剩隐藏项**（隐藏开关关着）⇒ 跟操作系统一个口径：看不见就是空。
    Some(folder_empty())
}

/* ---------------- 构件 ---------------- */

/// 按规范建一个空态：标题 + 解释 + 主 CTA（+ 次 CTA）。
///
/// 返回 (容器, 主 CTA 按钮) —— 主按钮的句柄给调用方接点击回调
/// （也带 CSS 类 `pp-empty-primary`，冒烟能定位）。
pub fn build(s: &EmptyState) -> (gtk::Box, gtk::Button) {
    let d = build_dynamic(s);
    (d.root, d.primary)
}

/// 一个**文案可以改**的空态（标题 / 解释会变）。
///
/// ⚠️ **为什么要有**：容器工作台的空态有三种（空的 / 连不上 / 没权限）
///   ⇒ 标题与解释要**按错误类型换** ⇒ 一次性的 [`build`] 不够用
///   （重建的话主 CTA 的点击回调也要重接 ⇒ 麻烦且容易漏）。
pub struct DynamicEmptyState {
    /// 整块（挂到界面上的那个）。
    pub root: gtk::Box,
    /// 主 CTA（调用方接点击回调）。
    pub primary: gtk::Button,
    /// **次 CTA**（阶段 175 / UI-06：数据库空态要「重新连接」这个次入口）。
    ///
    /// ⚠️ 以前次 CTA 的按钮**建完就扔了**（`build_dynamic` 里 append 完
    ///   就没人能拿到它）⇒ 调用方没法给它接回调 ⇒ 只能做「只有主 CTA」
    ///   的空态。
    pub secondary: Option<gtk::Button>,
    /// 标题。
    pub title: gtk::Label,
    /// 解释。
    pub desc: gtk::Label,
}

impl DynamicEmptyState {
    /// **换文案**（标题 + 解释；主 CTA 的文字不变）。
    pub fn set_texts(&self, title: &str, desc: &str) {
        self.title.set_text(title);
        self.desc.set_text(desc);
    }
}

/// 造一个**文案可改**的空态。
pub fn build_dynamic(s: &EmptyState) -> DynamicEmptyState {
    let box_ = gtk::Box::new(gtk::Orientation::Vertical, 8);
    box_.set_halign(gtk::Align::Center);
    box_.set_valign(gtk::Align::Center);

    // P4 插画（可选）：标题上方那一枚线描 ⇒ 空白处有一块视觉锚点。
    if !matches!(s.ill, Ill::None) {
        let da = illustration(s.ill);
        da.set_halign(gtk::Align::Center);
        // 离标题稍微空开一点（画布自己 64×64，再加 4px 的缝）
        da.set_margin_bottom(4);
        box_.append(&da);
    }

    let title = gtk::Label::new(Some(&s.title));
    title.add_css_class("pp-empty-title");
    box_.append(&title);

    let desc = gtk::Label::new(Some(&s.desc));
    desc.add_css_class("pp-empty-sub");
    desc.set_xalign(0.5);
    desc.set_wrap(true);
    // ⚠️ 必须限宽 + 开 wrap：不限宽的话这一行文字的自然宽能把整个容器撑破
    // （窄面板里最典型的"卡片被裁"）。
    desc.set_max_width_chars(40);
    box_.append(&desc);

    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    row.set_halign(gtk::Align::Center);
    let primary = cta_button(&s.primary, true);
    row.append(&primary);
    let secondary = s.secondary.as_ref().map(|c| {
        let b = cta_button(c, false);
        row.append(&b);
        b
    });
    box_.append(&row);

    DynamicEmptyState {
        root: box_,
        primary,
        secondary,
        title,
        desc,
    }
}

/// CTA 按钮（图标 + 文字）。
fn cta_button(c: &Cta, primary: bool) -> gtk::Button {
    let b = gtk::Button::new();
    let h = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    if !c.icon.is_empty() {
        h.append(&gtk::Image::from_icon_name(c.icon));
    }
    h.append(&gtk::Label::new(Some(c.label)));
    b.set_child(Some(&h));
    b.add_css_class("pp-empty-btn");
    if primary {
        b.add_css_class("pp-empty-primary");
        // ⚠️ 主 CTA 要**一眼看出来**：它是这块地方唯一该点的按钮
        b.add_css_class("suggested-action");
    }
    b
}

/* ---------------- 空态插画（P4）---------------- */

/// `#rrggbb` → `(r,g,b)` 0..1（本地小工具；`theme::parse_hex_rgb` 是私有的）。
fn hex01(h: &str) -> (f64, f64, f64) {
    let h = h.trim().trim_start_matches('#');
    let g = |a: &str| u8::from_str_radix(a, 16).unwrap_or(0) as f64 / 255.0;
    if h.len() == 6 {
        (g(&h[0..2]), g(&h[2..4]), g(&h[4..6]))
    } else {
        (0.5, 0.5, 0.5)
    }
}

/// 造一枚空态插画（`DrawingArea`，64×64）。
///
/// ⚠️ **自绘**：图标主题里没有这类场景插画（空盒子 / 断线），拿通用图标
///   充数语义不对。⇒ 用 cairo 画线描，跟图标同一套语言（单色、线性、
///   圆角接头）。
/// ⚠️ **取色走 `theme::dim_hex()`** ⇒ 深浅主题自适应，跟说明文字一个调子
///   ⇒ 不抢 CTA 的注意力。
pub fn illustration(ill: Ill) -> gtk::DrawingArea {
    let da = gtk::DrawingArea::new();
    if matches!(ill, Ill::None) {
        da.set_size_request(0, 0);
        return da;
    }
    da.set_size_request(64, 64);
    da.set_draw_func(move |_, cr, w, h| {
        let (r, g, b) = hex01(&crate::theme::dim_hex());
        cr.set_source_rgb(r, g, b);
        cr.set_line_width(2.0);
        cr.set_line_cap(gtk::cairo::LineCap::Round);
        cr.set_line_join(gtk::cairo::LineJoin::Round);
        // 统一画在 64×64 的方框里，居中于实际分配区
        let ox = (w as f64 - 64.0) / 2.0;
        let oy = (h as f64 - 64.0) / 2.0;
        cr.save().ok();
        cr.translate(ox, oy);
        match ill {
            Ill::None => {}
            Ill::EmptyBox => {
                // 盒身（梯形）+ 开着的盒盖
                cr.move_to(10.0, 26.0);
                cr.line_to(54.0, 26.0);
                cr.line_to(48.0, 54.0);
                cr.line_to(16.0, 54.0);
                cr.close_path();
                cr.stroke().ok();
                // 盖子：从盒口往两边翻
                cr.move_to(10.0, 26.0);
                cr.line_to(4.0, 14.0);
                cr.line_to(20.0, 14.0);
                cr.move_to(54.0, 26.0);
                cr.line_to(60.0, 14.0);
                cr.line_to(44.0, 14.0);
                cr.stroke().ok();
            }
            Ill::Search => {
                // 镜圈 + 手柄
                cr.arc(27.0, 26.0, 14.0, 0.0, std::f64::consts::TAU);
                cr.stroke().ok();
                cr.move_to(37.5, 36.5);
                cr.line_to(54.0, 53.0);
                cr.stroke().ok();
            }
            Ill::Unplugged => {
                // 两截插头 + 中间断口
                cr.move_to(8.0, 32.0);
                cr.line_to(24.0, 32.0);
                cr.stroke().ok();
                cr.move_to(40.0, 32.0);
                cr.line_to(56.0, 32.0);
                cr.stroke().ok();
                // 左插头的两根针
                cr.move_to(24.0, 24.0);
                cr.line_to(24.0, 40.0);
                cr.stroke().ok();
                // 右插头的两根针
                cr.move_to(40.0, 24.0);
                cr.line_to(40.0, 40.0);
                cr.stroke().ok();
                // 断口的火花（两道短斜线）
                cr.move_to(28.0, 22.0);
                cr.line_to(32.0, 16.0);
                cr.move_to(32.0, 48.0);
                cr.line_to(36.0, 42.0);
                cr.stroke().ok();
            }
            Ill::Database => {
                // 圆柱（库）：顶椭圆 + 两条侧线 + 底弧
                let cx = 32.0;
                let top = 18.0;
                let bot = 46.0;
                let rx = 18.0;
                let ry = 7.0;
                cr.save().ok();
                cr.translate(cx, top);
                cr.scale(1.0, ry / rx);
                cr.arc(0.0, 0.0, rx, 0.0, std::f64::consts::TAU);
                cr.restore().ok();
                cr.stroke().ok();
                cr.move_to(cx - rx, top);
                cr.line_to(cx - rx, bot);
                cr.move_to(cx + rx, top);
                cr.line_to(cx + rx, bot);
                cr.stroke().ok();
                // 底弧（前半）
                cr.save().ok();
                cr.translate(cx, bot);
                cr.scale(1.0, ry / rx);
                cr.arc(0.0, 0.0, rx, 0.0, std::f64::consts::PI);
                cr.restore().ok();
                cr.stroke().ok();
            }
        }
        cr.restore().ok();
    });
    da
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 每个空态都有主CTA() {
        for s in all_empty_states() {
            assert!(
                !s.primary.label.is_empty(),
                "空态「{}」没有主 CTA 的文字",
                s.title
            );
            assert!(
                !s.primary.icon.is_empty(),
                "空态「{}」的主 CTA 没有图标",
                s.title
            );
            assert!(!s.title.is_empty(), "空态必须有标题（说明这是什么）");
            assert!(
                !s.desc.is_empty(),
                "空态必须有一句解释（为什么空 / 下一步能干什么）"
            );
        }
    }

    #[test]
    fn 空态清单不是空的() {
        // 清单空了就等于没人管空态了 ⇒ 断言它至少有几条
        assert!(
            all_empty_states().len() >= 3,
            "空态清单太短：{}",
            all_empty_states().len()
        );
    }

    /* ---------------- 目录列表为空时的提示（阶段 241） ---------------- */

    /// **空目录** ⇒ 明说「该文件夹为空」（用户 2026-12-17 的诉求）。
    #[test]
    fn 空目录显示该文件夹为空() {
        assert_eq!(
            folder_list_hint(0, 0, false),
            Some(folder_empty()),
            "空目录必须明说，不能一片空白"
        );
    }

    /// **有内容** ⇒ 不显示任何空态提示。
    #[test]
    fn 有内容时不显示空态提示() {
        assert_eq!(folder_list_hint(3, 3, false), None);
    }

    /// ⚠️ **过滤筛光了不能说实话**：文件夹里有文件 ⇒ 不能说「为空」。
    #[test]
    fn 过滤筛光了要说没有匹配而不是为空() {
        assert_eq!(
            folder_list_hint(3, 0, true),
            Some(no_match()),
            "被过滤词筛光 ≠ 文件夹是空的"
        );
    }

    /// **只剩隐藏项** ⇒ 跟操作系统一个口径：看不见就是空。
    #[test]
    fn 只有隐藏项时也按空文件夹算() {
        assert_eq!(folder_list_hint(2, 0, false), Some(folder_empty()));
    }

    /// **P4 插画**：每个空态都要配一枚线描（空白处得有视觉锚点）。
    ///
    /// ⚠️ **反向验证**：把任意一个 `.with_ill(…)` 摘掉 ⇒ 这条当场红。
    #[test]
    fn 每个空态都有插画() {
        for s in all_empty_states() {
            assert!(
                !matches!(s.ill, Ill::None),
                "空态「{}」没配插画 ⇒ 那块空白没有视觉锚点",
                s.title
            );
        }
    }
}
