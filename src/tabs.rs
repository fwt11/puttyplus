//! 多标签管理：窗口主体 = 会话侧边栏 + Notebook；每个标签 = 一套
//! SFTP 面板 + 终端。零业务标签时显示欢迎页（空状态）。

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use gtk::gdk;
use gtk::prelude::*;

use crate::args::ConnOptions;
use crate::connmgr;
use crate::panel;
use crate::recent;
use crate::term::{self, TermPane};
use crate::i18n::tr;
use crate::trf;

/// 标签头的标题 Label（阶段 75 / 审计 P1-14）。
///
/// ⚠️ **不要用 `width_chars(10)`**（原来那么写）：GTK4 里 `width-chars`
/// 把标签的**自然宽**也定成 10 个字符 ⇒ 标题再短也占 10 个字的宽、再长也
/// 只显示 10 个字（看着像 `ops@127.0...`）——单标签、满屏空白时也是那样，
/// `max_width_chars(18)` 根本没机会生效。
///
/// 现在改成**上限 + 显式最小宽**：
/// - `max_width_chars(18)`：再长也只到 18 个字，超出用省略号；
/// - `set_size_request(64, -1)`：显式最小宽（px）——Label 的最小宽度
///   默认是 0，页签挤一挤就会整个变成「… ×」，用户认不出哪个是哪个。
///
/// 单独抽成函数，冒烟才量得到它的宽度（标签本身要真会话才能建出来）。
pub fn tab_title_label(title: &str) -> gtk::Label {
    let label = gtk::Label::new(Some(title));
    label.set_ellipsize(gtk::pango::EllipsizeMode::End);
    label.set_max_width_chars(18);
    // ⚠️ **尺寸请求要跟着文字走**：页签里给标签分的宽度**就是**这个尺寸
    //    请求（实测：自然宽 80px 的 "demo-server" 只分到 64px ⇒ 被截成
    //    「demo-s…」）。固定 64px ⇒ 长标题一律只剩几个字。
    //    ⇒ 先量自然宽（`max_width_chars(18)` 已经把上限卡住了），再拿它
    //    当尺寸请求；下限 64px：页签挤一挤也不至于整个变成「… ×」。
    let (_, nat, _, _) = label.measure(gtk::Orientation::Horizontal, -1);
    label.set_size_request(nat.max(64), -1);
    label.set_xalign(0.0);
    label
}

/// 一个业务标签（欢迎页不在其中）。
pub struct Tab {
    pub page: gtk::Widget,
    pub panel_st: Rc<panel::PanelState>,
    /// **格子树**（阶段 144）：这一页的格子结构。
    ///
    /// ⚠️ **为什么要在 `Tab` 里存着**：`CellTree` 持有连接页的**根容器**
    /// （那层 Box）⇒ `CellTree` 一掉，根容器跟着掉 ⇒ **页面 widget 就没了**
    /// ⇒ 必须有个长命的地方拿着它（`Tab` 跟着连接页一起活）。
    pub cell_tree: Rc<crate::layout::tree::CellTree>,
    /// 该标签的终端（Ctrl+F 搜索用）
    pub term: crate::termview::TermView,
    /// 标签头（远程经 OSC 0/2 设置标题时更新文字）
    pub label: gtk::Label,
    /// 标签头左侧的连接状态点（颜色跟面板状态走）
    pub dot: gtk::Label,
    /// **主终端子页内**的左右分割（左＝SFTP 文件面板 / 右＝终端）。
    ///
    /// 阶段 97 起，连接页本身不再是 Paned（只有子标签区）⇒ 这个字段指的是
    /// 终端子页里那个「文件面板｜终端」的 Paned。
    pub paned: gtk::Paned,
    /// 3.1 分屏：首个终端 pane（日志/录制/跟随目录默认作用于它；
    /// 它被关掉时会顺延到剩下的第一个 pane）
    pub term_pane: TermPane,
    /// 面板树（3.1）：叶子是终端，Split 是左右/上下切分。
    /// 每个面板都能再分，所以这里是一棵二叉树而不是"一个分屏容器"。
    ///
    /// ⚠️ **阶段 37：每个终端子页签一棵**（key = 子页签 id）。
    /// 之前只有 Tab 级的一棵，额外终端子页签的面板压根不在树里——
    /// 于是那些页签上点「左右分屏」永远没反应（不在树里就被守卫拦下）。
    pub layouts: RefCell<Vec<(u64, PaneLayout)>>,
    /// 「终端」子页签的 id（阶段 25）。
    ///
    /// **为什么要记**：用户可以关掉「终端」子页签（子标签上的 ×）。这时
    /// 终端对象还在，但**看不见**——「重新连接终端」得靠这个 id 知道
    /// 该重建哪一页，否则重连的是一个用户看不到的会话（点了像没反应）。
    pub term_sub_id: Cell<u64>,
    /// 额外的终端子页签（子标签栏「+」新建的那些）。
    ///
    /// **和 `layout` 的区别**：`layout` 是"这一页里左右/上下分屏"的树，
    /// 终端都在同一块地方；这里记的是**平级的另一个终端页签**，各自一条
    /// 独立 SSH 会话（像 XTerminal 那样一个终端一页）。
    pub term_pages: RefCell<Vec<(u64, TermPane)>>,
    /// 当前聚焦的面板（决定"往哪块分"以及高亮哪块）
    pub active: Rc<RefCell<Option<TermPane>>>,
}

impl Tab {
    /// **这一页现在在哪个格子的容器里**（页签可以被拖到别的格子）。
    ///
    /// ⚠️ **为什么不能靠「面板记着的那一个」**（阶段 151）：
    ///   面板只记了**建页时**的那一个容器 ⇒
    ///   - 格子被关掉 ⇒ 它**已经不在树上**（挂上去 = 看不见）；
    ///   - 页签被拖走 ⇒ 它**在别的格子里**（在旧容器里找 = 找不到）。
    ///   ⇒ 一律**按页签 id 到树里问**。
    pub fn sub_of_page(&self, page_id: u64) -> Option<Rc<panel::subtabs::SubTabs>> {
        self.cell_tree
            .cell_of_page(page_id)
            .and_then(|id| self.cell_tree.cell(id))
            .map(|c| c.tabs.clone())
    }
}

/// 终端子页签的内容：一个 **Paned 容器**。
///
/// **为什么要容器**（阶段 37）：分屏要把目标面板塞进一个新的 Paned，而
/// `split_index` 要求「目标面板的父容器本身就是一个 Paned」——
/// 阶段 12 之后终端被放进**子标签**，父容器是 notebook 的页面容器（Box），
/// 于是分屏**静默失败**：点「左右分屏」看着毫无反应（`split_index` 里
/// `parent.and_downcast::<gtk::Paned>()` 拿不到就 `return`）。
///
/// 从一开始就给它一个 Paned 父容器，分屏那条路径就不用改。
///
/// GTK4 的 `Paned` 只有一个子控件时，子控件占满整个区域（实测），
/// 所以外面多这一层看不出来。
fn term_container(pane: &TermPane) -> gtk::Paned {
    let p = gtk::Paned::new(gtk::Orientation::Horizontal);
    p.set_start_child(Some(pane.widget()));
    p
}

/// 把「顶上来」的兄弟终端放回它该在的位置（阶段 108）。
///
/// ⚠️ **终端子页现在是两层 Paned**：
///
/// ```text
/// 终端子页（横向）              ← `Tab.paned`
/// ├── 左：文件面板
/// └── 右：终端列（竖向）
///     ├── 上：终端容器（横向，term_container）
///     └── 下：编辑区（阶段 108）
/// ```
///
/// ⇒ 兄弟终端要塞回**终端容器**那一格，塞到「终端子页」那格会把
/// 整个编辑区顶掉。
fn put_back_terminal(term_col: &gtk::Paned, sibling: &gtk::Widget) {
    // ⚠️ **阶段 146**：终端子页的内容**就是终端列**（竖向 Paned）
    //    ⇒ 终端列的上半 = 终端容器（横向）。
    if let Some(wrap) = term_col.start_child().and_downcast::<gtk::Paned>() {
        wrap.set_start_child(Some(sibling));
        return;
    }
    // 兜底：没有那层 ⇒ 直接塞回终端列的上半。
    term_col.set_start_child(Some(sibling));
}

/// 给一个**格子容器**装上「+」菜单（阶段 145：每个格子都要能建终端）。
///
/// ⚠️ **为什么是函数而不是内联**：初始格子与后来拆出来的格子都要装
///    ⇒ 写一遍就够（而且两个格子的行为必须**一样**）。
///
/// ⚠️ **闭包只抓弱引用**（AGENTS.md 的引用环红线）。
fn install_cell_new_hook(
    sub: &Rc<panel::subtabs::SubTabs>,
    tabs: Option<Rc<Tabs>>,
    pg_w: glib::WeakRef<gtk::Widget>,
    st: &Rc<panel::PanelState>,
) {
    let st_w = Rc::downgrade(st);
    let cell_sub = sub.clone();
    sub.set_new_hook(move |vb, pop| {
        let Some(t) = tabs.as_ref() else { return };
        let Some(pg) = pg_w.upgrade() else { return };
        let Some(st) = st_w.upgrade() else { return };
        let t2 = t.clone();
        let pg2 = pg.clone();
        let pop2 = pop.clone();
        let sub2 = cell_sub.clone();
        crate::newmenu::build_menu(
            crate::topmenus::NewEntry::SubTab,
            vb,
            crate::newmenu::NewCtx::with_session(),
            move |action| {
                pop2.popdown();
                match action {
                    // ⚠️ **阶段 223**：新建终端**先问一句**（当前服务器 / 经当前
                    //   连接连到别的服务器）⇒ 弹框；选完再在**这个格子**里建页。
                    "new_term" => {
                        let t3 = t2.clone();
                        let pg3 = pg2.clone();
                        let sub3 = sub2.clone();
                        let st3 = st.clone();
                        crate::jumpterm::open_dialog(
                            st3.topwin().as_ref(),
                            &st3.opts,
                            st3.pw.borrow().as_ref().map(|p| p.to_string()),
                            Rc::new(move |pick| match pick {
                                crate::jumpterm::Pick::Current => {
                                    t3.new_term_page_cwd_in(&pg3, sub3.clone(), None)
                                }
                                crate::jumpterm::Pick::Target(opts) => {
                                    t3.new_term_page_cwd_in_opts(&pg3, sub3.clone(), None, opts)
                                }
                            }),
                        );
                    }
                    other => crate::newmenu::run_in_session(&t2, &st, other),
                }
            },
        );
    });
}

/* ---------------- 阶段 147：布局的存与还原 ---------------- */

/// **默认布局**（阶段 147）：文件在左、终端在右。
///
/// ⚠️ **为什么是这个形状**：阶段 146 之后文件面板独立成格 ⇒ 默认就是
///    两个格子并排（右边是主角：终端）。
fn default_layout() -> crate::layout::persist::LayoutNode {
    use crate::layout::persist::{LayoutNode, SlotKind};
    // ⚠️ **阶段 178**：默认 = **单格**（终端）。
    //    文件面板搬进**主窗口左栏的侧边栏**了（不再占连接页的宽度）
    //    ⇒ 终端格子直接占满整页宽。
    LayoutNode::Leaf {
        tabs: vec![SlotKind::Terminal],
    }
}

/// 按**存下来的布局**给每一格配容器（阶段 147：还原上次会话的格子）。
///
/// 返回 `(布局, 容器列表)`——**布局可能被改过**（缺哪边就补一格）。
///
/// ⚠️ **为什么一个格子只能有一个容器**：格子 = 一个 `SubTabs`（页签栏
///    ＋ 页内容栈）⇒ 终端与文件面板挤在同一格时只能**并**进去。
fn plan_restore(
    layout: &crate::layout::persist::LayoutNode,
    term_sub: Rc<panel::subtabs::SubTabs>,
) -> (
    crate::layout::persist::LayoutNode,
    Vec<Rc<panel::subtabs::SubTabs>>,
) {
    use crate::layout::persist::{assign_roles, ensure_kinds, LeafRole, SlotKind};
    // ① 缺哪边补哪边（终端是**活的** ⇒ 得有格子放）。
    let mut need = vec![SlotKind::Terminal];
    let layout = ensure_kinds(layout, &need);
    // ② 每一格扮演什么角色。
    let roles = assign_roles(&layout);
    // ③ 按角色配容器。
    let slots = layout.slots();
    let mut out = Vec::with_capacity(slots.len());
    for (i, kinds) in slots.iter().enumerate() {
        let c = match roles.roles[i] {
            LeafRole::Terminal => term_sub.clone(),
            LeafRole::Placeholder => placeholder_container(kinds),
            // ⚠️ **阶段 178**：`LeafRole::Files` **不再产生** —— 文件面板
            //    已经搬去侧边栏了 ⇒ 老布局里的「文件」那一格在
            //    `strip_files()` 里就被摘掉了 ⇒ 这里不该走到。
            //    万一走到了（老布局没被剥干净），给提示页 ⇒ **绝不白屏**。
            _ => placeholder_container(kinds),
        };
        out.push(c);
    }
    (layout, out)
}

/// 还原不出内容的那一格 ⇒ 给一张**提示页**（**不假装恢复了内容**）。
///
/// ⚠️ **为什么不给真的终端**：SSH 会话、数据库连接、打开的文件**都不是
///    能存盘的东西** ⇒ 还原时要么重连（用户没要求 ⇒ 擅自重连会多出好
///    几个会话），要么给个提示 ⇒ 选后者。
///    ⇒ 用户点那一格里的「+」就能重建。
fn placeholder_container(
    kinds: &[crate::layout::persist::SlotKind],
) -> Rc<panel::subtabs::SubTabs> {
    use crate::layout::persist::SlotKind;
    let sub = panel::subtabs::SubTabs::new();
    let kinds: Vec<SlotKind> = if kinds.is_empty() {
        // 空格子也给一张提示（否则 notebook 空着像坏了）。
        vec![SlotKind::Other]
    } else {
        kinds.to_vec()
    };
    for k in kinds {
        let (icon, title, msg) = placeholder_of(k);
        sub.add_page_icon_kind(
            icon,
            title,
            placeholder_kind(k),
            placeholder_widget(msg),
            None,
        );
    }
    sub
}

/// 提示页的**图标 / 标题 / 文案**。
fn placeholder_of(
    k: crate::layout::persist::SlotKind,
) -> (Option<&'static str>, &'static str, &'static str) {
    use crate::layout::persist::SlotKind;
    match k {
        SlotKind::Terminal => (
            Some("utilities-terminal-symbolic"),
            tr("终端"),
            tr("这一格上次是终端。SSH 会话不会被保存，重新连接后请点「+」新建。"),
        ),
        SlotKind::Files => (
            Some("folder-symbolic"),
            tr("文件"),
            tr("文件面板还没有连上。"),
        ),
        SlotKind::Db => (
            Some("database-symbolic"),
            tr("数据库"),
            tr("数据库工作台需要重新连接。"),
        ),
        SlotKind::Docker => (
            Some("package-x-generic-symbolic"),
            tr("容器"),
            tr("容器页需要重新连接。"),
        ),
        SlotKind::Editor => (
            Some("document-edit-symbolic"),
            tr("编辑器"),
            tr("编辑器里的文件已经关闭了。"),
        ),
        SlotKind::Other => (None, tr("页面"), tr("这一格的内容不会保留。")),
    }
}

/// 提示页的**页签种类**（编辑器不是子页签 ⇒ 落到 `Other`）。
fn placeholder_kind(k: crate::layout::persist::SlotKind) -> panel::subtabs::PageKind {
    use crate::layout::persist::SlotKind;
    match k {
        SlotKind::Terminal => panel::subtabs::PageKind::Terminal,
        SlotKind::Db => panel::subtabs::PageKind::Db,
        SlotKind::Docker => panel::subtabs::PageKind::Docker,
        _ => panel::subtabs::PageKind::Other,
    }
}

/// 提示页的正文（一段居中的说明文字）。
fn placeholder_widget(msg: &str) -> gtk::Widget {
    let l = gtk::Label::new(Some(msg));
    l.set_wrap(true);
    l.set_justify(gtk::Justification::Center);
    l.set_valign(gtk::Align::Center);
    l.set_hexpand(true);
    l.set_vexpand(true);
    l.set_margin_start(24);
    l.set_margin_end(24);
    l.add_css_class("dim-label");
    l.upcast()
}

/// 布局变了 ⇒ **节流**存盘（阶段 147）。
///
/// ⚠️ **为什么节流**：拖一下分割条、连续搬页签都会触发 ⇒ 一次就写一次
///    设置文件太勤（写文件是同步的 ⇒ 会卡一下界面）。
///
/// ⚠️ **防抖**：每次变化都把上一次的定时器撤掉 ⇒ 一直拖就一直在等 ⇒
///    松手后才写一次。
///
/// ⚠️ **闭包只抓弱引用**（AGENTS.md 引用环红线）：钩子存在 `CellTree` 里
///    ⇒ 抓强引用 = Tab ⇄ CellTree 的环。
fn install_layout_save_hook(tree: &Rc<crate::layout::tree::CellTree>, session_key: &str) {
    let key = session_key.to_string();
    let tree_w = Rc::downgrade(tree);
    let slot: Rc<RefCell<Option<glib::SourceId>>> = Rc::new(RefCell::new(None));
    let slot2 = slot.clone();
    tree.set_changed_hook(move || {
        // 撤掉上一次还没写的那次 ⇒ **防抖**。
        if let Some(old) = slot2.borrow_mut().take() {
            old.remove();
        }
        let slot3 = slot2.clone();
        let tw = tree_w.clone();
        let k = key.clone();
        let id = glib::timeout_add_local(std::time::Duration::from_millis(800), move || {
            *slot3.borrow_mut() = None;
            if let Some(tree) = tw.upgrade() {
                crate::layout::persist::save(&k, &tree.snapshot().to_json());
            }
            glib::ControlFlow::Break
        });
        *slot2.borrow_mut() = Some(id);
    });
}

/// 装"会话存活"钩子（阶段 65）：终端起来 / 结束 → 面板状态跟着变。
///
/// ⚠️ 闭包只抓**弱引用**（AGENTS.md 的引用环红线）。
fn install_alive_hook(tp: &TermPane, st: &Rc<panel::PanelState>) {
    let stw = Rc::downgrade(st);
    tp.set_alive_hook(move |alive| {
        if let Some(st) = stw.upgrade() {
            panel::note_term_alive(&st, alive);
            // ⚠️⚠️ **终端的会话真的起来了 ⇒ 这时才救 SFTP**
            //   （用户 2026-11-27：「有时候连接断开，然后我点击重连终端，会报
            //   sftp 连接失败，是否因为 sftp 连接太早，他应该等到 term 连接完
            //   再连？」——**正是如此**）。
            //
            //   **为什么**：进程内 SSH 下，终端与文件面板**共用同一条连接**
            //   （连接中枢）⇒ 终端刚开始重连时，那条共享连接**还没换掉**
            //   ⇒ 这时候去连 SFTP ⇒ 拿到的可能是**那条将死的连接**
            //   ⇒ 开通道失败 ⇒ 弹「SFTP 连接失败」。
            //
            //   ⇒ 等终端的会话**真的起来**（进程内：通道建好；spawn：子进程
            //   起来）⇒ 共享连接已经是新的 ⇒ 这时救 SFTP 才稳。
            if alive {
                panel::note_term_session_ready(&st);
            }
        }
    });
}

/// 装**重连钩子**（阶段 99）：这条终端重连时，顺带把断了的 SFTP 也救回来。
///
/// ⚠️ 闭包只抓**弱引用**（AGENTS.md 的引用环红线）。
///
/// **为什么要有**：终端与 SFTP 是**两条独立的连接**——用户点「重新连接
/// 终端」时，SFTP 那条可能也断了（服务端把会话一起关了）⇒ 只救终端的话，
/// 文件面板还是断的（用户 2026-11-06 报的现象：「重连终端后 sftp 仍然没有
/// 重连」）。
fn install_reconnect_hook(tp: &TermPane, st: &Rc<panel::PanelState>) {
    let stw = Rc::downgrade(st);
    // **「重连后回到原来的目录」**：终端自己不知道 cwd（OSC 7 只有部分
    // shell 会发）⇒ 重连前问我们要「我刚才在哪个目录」。
    //
    // ⚠️ 闭包只抓**弱引用**（AGENTS.md 的引用环红线）。
    let stw2 = stw.clone();
    tp.set_cwd_provider(move || stw2.upgrade().and_then(|st| panel::last_term_cwd(&st)));
    tp.set_reconnect_hook(move |spawn_at| {
        if let Some(st) = stw.upgrade() {
            // 目录跟随轮询靠 ssh 的**启动时刻**去远端找那个 shell（`ps` 里
            // 按 pts + 启动时间匹配）⇒ 重连后必须更新成**新的**那个时刻，
            // 否则它还拿旧时刻去比 ⇒ 找错 shell ⇒ 面板的目录乱跳。
            panel::set_term_spawn(&st, spawn_at);
            // ⚠️⚠️ **这里只记一笔「终端正在重连」**（2026-11-27 用户报：
            //   「点击重连终端，会报 sftp 连接失败」）：此刻终端**才刚开始**
            //   重连，共享连接还没换掉 ⇒ SFTP 会抢到那条将死的连接。
            //   ⇒ 改成等终端的会话**真的起来**再救（见 `install_alive_hook`）。
            panel::note_term_reconnecting(&st);
        }
    });
}

/// 算一个面板的状态点（级别 + tooltip）。
///
/// **聚合**三个维度：文件面板（SFTP）、终端、数据库（阶段 65）。
fn dot_state(st: &Rc<panel::PanelState>) -> (Option<crate::theme::State>, String) {
    let sftp = panel::current_state(st);
    let term = panel::term_state(st);
    let db = st.db_active.borrow().clone();
    (
        crate::active::aggregate(sftp, term, db.is_some()),
        crate::active::state_tooltip(sftp, term, db.as_deref()),
    )
}

/// 刷新一个标签的状态点（**聚合** SFTP + 终端 + 数据库，阶段 65）。
///
/// 终端已结束 ⇒ 不再是绿点；tooltip 说清是哪一部分出的问题。
fn update_dot(dot: &gtk::Label, st: &Rc<panel::PanelState>) {
    let (level, tip) = dot_state(st);
    match level {
        // 形状跟着状态走：● 已连 / ◐ 连接中（不只靠颜色，审计 P2-6）
        Some(level) => dot.set_markup(&format!("<span foreground='{}'>{}</span>",
            crate::theme::state_hex(level),
            crate::active::dot_char(Some(level))
        )),
        // 还没有任何状态 ⇒ 灰的**空心**圈（"还没连上"）
        None => dot.set_markup("<span foreground='#9aa0a6'>○</span>"),
    }
    dot.set_tooltip_text(Some(&tip));
}

/// 冒烟 / e2e 用：算某个面板的状态点（级别 + tooltip）。
pub fn dot_state_for(st: &Rc<panel::PanelState>) -> (Option<crate::theme::State>, String) {
    dot_state(st)
}

/// 冒烟 / e2e 用：把聚合状态画到状态点标签上（**真实**的那段逻辑）。
pub fn apply_dot(dot: &gtk::Label, st: &Rc<panel::PanelState>) {
    update_dot(dot, st);
}

/// 刷新**所有窗口**里标签的状态点（阶段 65）。
pub fn refresh_dots() {
    ALL_TABS.with(|v| {
        let list: Vec<std::rc::Weak<Tabs>> = v.borrow().clone();
        for w in list {
            let Some(t) = w.upgrade() else { continue };
            for tab in t.tabs.borrow().iter() {
                update_dot(&tab.dot, &tab.panel_st);
            }
        }
    });
}

/// 一个标签里的终端面板布局（3.1）。
pub enum PaneLayout {
    /// 终端面板（各自独立的 SSH 会话）
    Leaf(TermPane),
    /// 左右/上下切分：起点=左/上，终点=右/下
    Split {
        paned: gtk::Paned,
        a: Box<PaneLayout>,
        b: Box<PaneLayout>,
        /// true = 上下堆叠
        stacked: bool,
    },
    /// 只在摘除节点时短暂出现的占位
    Empty,
}

fn same_pane(a: &TermPane, b: &TermPane) -> bool {
    Rc::ptr_eq(a.handle(), b.handle())
}

fn leaf_is(layout: &PaneLayout, target: &TermPane) -> bool {
    matches!(layout, PaneLayout::Leaf(p) if same_pane(p, target))
}

impl PaneLayout {
    pub fn leaves(&self, out: &mut Vec<TermPane>) {
        match self {
            PaneLayout::Leaf(p) => out.push(p.clone()),
            PaneLayout::Split { a, b, .. } => {
                a.leaves(out);
                b.leaves(out);
            }
            PaneLayout::Empty => {}
        }
    }

    pub fn count(&self) -> usize {
        let mut v = Vec::new();
        self.leaves(&mut v);
        v.len()
    }

    /// 树里有没有这块面板。
    pub fn contains(&self, target: &TermPane) -> bool {
        let mut v = Vec::new();
        self.leaves(&mut v);
        v.iter().any(|p| same_pane(p, target))
    }

    pub fn first(&self) -> Option<TermPane> {
        let mut v = Vec::new();
        self.leaves(&mut v);
        v.into_iter().next()
    }

    pub fn widget(&self) -> Option<gtk::Widget> {
        match self {
            PaneLayout::Leaf(p) => Some(p.widget().clone()),
            PaneLayout::Split { paned, .. } => Some(paned.clone().upcast()),
            PaneLayout::Empty => None,
        }
    }
}

impl Tab {
    /// 某个面板属于**哪个终端子页签**（= 它在哪棵布局树里）。
    ///
    /// 阶段 37：布局树按子页签分组之后，「这个面板归谁管」就得现查——
    /// 右键菜单按的是"右键哪块"，不能假设它一定是主终端。
    fn sub_id_of_pane(&self, pane: &TermPane) -> Option<u64> {
        self.layouts
            .borrow()
            .iter()
            .find(|(_, l)| l.contains(pane))
            .map(|(id, _)| *id)
    }

    /// 某棵布局树（某个终端子页签）的叶子。
    fn leaves_of(&self, sub_id: u64) -> Vec<TermPane> {
        let mut v = Vec::new();
        if let Some((_, l)) = self.layouts.borrow().iter().find(|(id, _)| *id == sub_id) {
            l.leaves(&mut v);
        }
        v
    }

    /// 全部布局树的叶子（广播、重连、整页关闭用）。
    fn all_leaves(&self) -> Vec<TermPane> {
        let mut v = Vec::new();
        for (_, l) in self.layouts.borrow().iter() {
            l.leaves(&mut v);
        }
        v
    }
}

/// 把 `target` 叶子一分为二：`second` 放进新 Split。
fn split_in_tree(
    layout: &mut PaneLayout,
    target: &TermPane,
    paned: &gtk::Paned,
    second: TermPane,
    stacked: bool,
) -> bool {
    match layout {
        PaneLayout::Leaf(p) if same_pane(p, target) => {
            let old = std::mem::replace(layout, PaneLayout::Empty);
            let PaneLayout::Leaf(leaf) = old else {
                return false;
            };
            *layout = PaneLayout::Split {
                paned: paned.clone(),
                a: Box::new(PaneLayout::Leaf(leaf)),
                b: Box::new(PaneLayout::Leaf(second)),
                stacked,
            };
            true
        }
        PaneLayout::Split { a, b, .. } => {
            split_in_tree(a, target, paned, second.clone(), stacked)
                || split_in_tree(b, target, paned, second, stacked)
        }
        _ => false,
    }
}

/// 从树里摘掉 `target` 叶子，返回：被拆掉的容器、兄弟控件、
/// target 是否在起点侧、兄弟子树里的第一个叶子。
fn take_sibling(
    layout: &mut PaneLayout,
    target: &TermPane,
) -> Option<(gtk::Paned, gtk::Widget, bool, Option<TermPane>)> {
    let direct = match layout {
        PaneLayout::Split { a, b, .. } => leaf_is(a, target) || leaf_is(b, target),
        _ => false,
    };
    if direct {
        let PaneLayout::Split { paned, a, b, .. } =
            std::mem::replace(layout, PaneLayout::Empty)
        else {
            return None;
        };
        let target_is_a = leaf_is(&a, target);
        let keep = if target_is_a { *b } else { *a };
        let widget = keep.widget()?;
        let first = keep.first();
        *layout = keep;
        return Some((paned, widget, target_is_a, first));
    }
    match layout {
        PaneLayout::Split { a, b, .. } => {
            take_sibling(a, target).or_else(|| take_sibling(b, target))
        }
        _ => None,
    }
}

pub struct Tabs {
    pub notebook: gtk::Notebook,
    pub tabs: RefCell<Vec<Tab>>,
    /// 欢迎页是否挂载（有业务标签时移除，全部关闭时恢复）
    welcome_attached: Cell<bool>,
    /// 3.2 输入广播总开关（进程内，不持久化——重启后没人想被意外劫持按键）
    broadcast: Cell<bool>,
    /// 标签数量变化回调（顶栏主按钮据此在空状态隐藏，避免与欢迎页按钮重复）
    pages_hook: RefCell<Option<Box<dyn Fn(bool)>>>,
    /// 等着打开的数据库连接（阶段 13）：`(会话键, 连接名)`。
    ///
    /// **为什么要有这个**：数据库通道复用 SSH 连接，所以"打开数据库连接"
    /// 得先有那条 SSH 会话。用户在连接管理器里双击一个数据库连接时，
    /// 会话还没连上——连上之后再把工作台开出来。
    pending_db: RefCell<Option<(String, String)>>,
    /// **侧边栏「文件」页的槽位控件**（阶段 178）。
    ///
    /// ⚠️ **为什么是槽位的弱引用、不是 `SidebarHost` 的弱引用**
    ///   （2026-11-27 用户报的真 bug：终端连上了，文件页还是「还没有连接」）：
    ///
    ///   `build_main_window()` 返回的是 `(tabs, win)` ⇒ 里面的
    ///   `Rc<SidebarHost>` 是**局部变量** ⇒ **函数一返回就被 drop**
    ///   ⇒ 存 `Weak<SidebarHost>` ⇒ **永远 upgrade 不到**
    ///   ⇒ `sync_sidebar_files()` 每次都提前 return
    ///   ⇒ **文件面板永远挂不进侧边栏**（侧边栏本身看着正常 ——
    ///   控件树自己活着 ⇒ 只有"同步"这一环断了 ⇒ 肉眼极难发现）。
    ///
    ///   ⇒ 改成存**槽位控件**的 `glib::WeakRef` ⇒ 只要控件还在树上
    ///   （它确实在：侧边栏那一页里）就 upgrade 得到
    ///   ⇒ 与外壳结构体的生死**无关**。
    ///
    /// ⚠️ **弱引用 ⇒ 不构成引用环**（AGENTS.md 引用环红线）：槽位控件的
    ///   树里没有 `Rc<Tabs>` ⇒ `Tabs → 槽位` 不是环。
    sidebar_refs: RefCell<Option<crate::sidebarhost::SidebarRefs>>,
    /// 自弱引用（阶段 63：统一关闭流程要 `'static` 的回调）。
    ///
    /// **为什么不能抓强引用**：关闭确认的回调是 `'static` 的闭包，抓强引用
    /// 就成了 `Rc<Tabs> → 闭包 → Rc<Tabs>` 的环 ⇒ 窗口永远释放不掉。
    me: Weak<Tabs>,
}

impl Tabs {
    pub fn new() -> Rc<Tabs> {
        let notebook = gtk::Notebook::new();
        // pending_db 见字段注释
        notebook.set_hexpand(true);
        notebook.set_vexpand(true);
        // 标签太多时可横向滚动（不挤成一团）
        notebook.set_scrollable(true);

        // 拖拽排序：notebook 的页序要与 tabs 向量一致——`close_page` /
        // `current_index` 全靠这个顺序换算页号
        {
            let nb = notebook.clone();
            nb.connect_page_reordered(move |nb, child, num| {
                let Some(t) = TABS.with(|w| w.borrow().clone()) else {
                    return;
                };
                let mut v = t.tabs.borrow_mut();
                let Some(from) = v.iter().position(|x| x.page == *child) else {
                    return;
                };
                // 欢迎页占第 0 页时，业务标签的页号要减 1
                let off = usize::from(nb.n_pages() as usize == v.len() + 1);
                let to = (num as usize)
                    .saturating_sub(off)
                    .min(v.len().saturating_sub(1));
                if from != to {
                    let item = v.remove(from);
                    v.insert(to, item);
                }
            });
        }

        let tabs = Rc::new_cyclic(|me: &Weak<Tabs>| {
            Tabs {
                notebook,
                tabs: RefCell::new(Vec::new()),
                welcome_attached: Cell::new(true),
                broadcast: Cell::new(false),
                pages_hook: RefCell::new(None),
                pending_db: RefCell::new(None),
                sidebar_refs: RefCell::new(None),
                me: me.clone(),
            }
        });

        // 欢迎页（零业务标签时的空状态页；开首个标签时移除）
        let welcome_label = gtk::Label::new(Some(tr("欢迎")));
        tabs.notebook
            .append_page(&welcome_page(), Some(&welcome_label));

        // 标签栏不再放「+」：顶栏的全局主按钮就是"新建连接"，
        // 同屏只保留一个带文字的入口，标签栏保持干净。

        // 标签栏不再放「+」：顶栏的全局主按钮就是"新建连接"，
    // 同屏只保留一个带文字的入口，标签栏保持干净。

    // ⚠️ **阶段 178**：切连接标签 ⇒ 侧边栏的「文件」页**换人**
    // （文件面板是每会话一个 ⇒ 当前连接变了，挂在侧边栏的那个也得换）。
    //
    // ⚠️ **抓弱引用**（引用环红线）：闭包是 `'static` 的 ⇒ 抓强引用
    //   就成了 `Rc<Tabs> → 闭包 → Rc<Tabs>` 的环。
    {
        let tw = Rc::downgrade(&tabs);
        tabs.notebook.connect_switch_page(move |_nb, page, _num| {
            let Some(t) = tw.upgrade() else { return };
            // ⚠️⚠️ **必须用信号给的 `page`（新页的控件）**，
            //   **不能**读 `notebook.current_page()`：
            //
            //   GTK4 的 `switch-page` 是**在 `current_page()` 更新之前**发的
            //   （实测：`set_current_page(2)` ⇒ 信号里 `current_page()` 还是
            //   旧值 0；删页时甚至是 `None`）⇒ 读它会拿到**上一个**连接
            //   ⇒ **侧边栏的文件面板串台**（用户 2026-11-27 报：两个连接
            //   的面板互换了）。
            t.sync_sidebar_files_for(page);
        });
    }

    TABS.with(|w| *w.borrow_mut() = Some(Rc::clone(&tabs)));
        // 注册进全局表：连接管理器对话框要知道别的窗口里哪些连接是活的
        ALL_TABS.with(|v| v.borrow_mut().push(Rc::downgrade(&tabs)));
        tabs
    }

    /// 注册"是否有业务标签"的监听（回调收到 `true` = 有业务标签）。
    ///
    /// ⚠️ **一个窗口只有一个**（**覆盖式**）⇒ 重复注册会**替换**掉前一个。
    ///
    /// ⚠️ **阶段 194 起：顶栏那三颗「新建」按钮靠它刷新亮/灰** ——
    ///   `notebook` 的 `switch-page` 信号在**开首个连接时压根不发**
    ///   （欢迎页被摘掉 ⇒ 笔记本从非空变空）⇒ 只靠信号会**永远灰着**
    ///   （用户 2026-11-28 报的真 bug）⇒ 这条「标签数量变了」的路径是
    ///   **必须的第二条**（它在 `open()` / `close_page_forced()` 的**末尾**
    ///   触发 ⇒ 那时页已在册、`current_page()` 也已更新）。
    pub fn set_pages_hook<F: Fn(bool) + 'static>(&self, f: F) {
        *self.pages_hook.borrow_mut() = Some(Box::new(f));
    }

    /// **把侧边栏交给 `Tabs`**（阶段 178）：文件面板的新宿主。
    ///
    /// ⚠️ **只存弱引用**（引用环红线）：`Tabs` → `SidebarHost` → `Sidebar`
    ///   → `Rc<Tabs>` ⇒ 抓强引用就是环 ⇒ 窗口永远释放不掉。
    pub fn set_sidebar_host(&self, host: &Rc<crate::sidebarhost::SidebarHost>) {
        // ⚠️ **只存控件的弱引用**（不存 `Rc<SidebarHost>`）——
        //   原因见字段 `sidebar_refs` 的注释：外壳结构体在
        //   `build_main_window()` 返回时就被 drop 了。
        *self.sidebar_refs.borrow_mut() = Some(crate::sidebarhost::SidebarRefs::of(host));
        self.sync_sidebar_files();
    }

    /// **把当前连接的文件面板挂到侧边栏**（阶段 178）。
    ///
    /// ⚠️ **为什么跟着"当前连接"走**：文件面板是**每会话一个**
    ///   （`PanelState.root`，worker 绑在这条会话上）⇒ 侧边栏只有一格
    ///   ⇒ 切连接时得**换人**（把上一条的面板摘下来、挂上这一条的）。
    ///
    /// ⚠️ **欢迎页没有文件面板** ⇒ 显示占位（「还没有连接」）。
    pub fn sync_sidebar_files(&self) {
        // ⚠️ **只认控件**（不认外壳结构体）—— 见字段 `sidebar_refs`
        //   的注释：外壳那个 `Rc` 在真 app 里**当场就被 drop 了**。
        let Some(slot) = self.sidebar_slot() else {
            return;
        };
        // ⚠️ **这里读 `current_page()` 是安全的**：不在信号里 ⇒ GTK 已经
        //   更新好了（信号里才没更新，见 `connect_switch_page` 那段注释）。
        let page = self
            .notebook
            .current_page()
            .and_then(|n| self.notebook.nth_page(Some(n)));
        let Some(page) = page else {
            // 欢迎页 / 一个连接都没开 ⇒ 没有文件面板 ⇒ 占位。
            crate::sidebarhost::show_files_in(&slot, None);
            return;
        };
        self.sync_sidebar_files_for(&page);
    }

    /// **把某个连接页的文件面板挂到侧边栏**（按**页面控件**认连接）。
    ///
    /// ⚠️ **为什么按页面控件认、不按下标**（2026-11-27 用户报的真 bug）：
    ///   - GTK4 的 `switch-page` 在 `current_page()` **更新之前**发
    ///     ⇒ 读 `current_page()` 会拿到**上一个**连接 ⇒ **面板串台**；
    ///   - 关连接时 `self.tabs` **先**被 shorten、后 `notebook.remove_page`
    ///     ⇒ 那一刻「页号 ↔ `self.tabs` 下标」也对不上。
    ///   ⇒ **按页面控件认** ⇒ 两个问题一起绕开（也不用管欢迎页的偏移）。
    pub fn sync_sidebar_files_for(&self, page: &gtk::Widget) {
        let Some(slot) = self.sidebar_slot() else {
            return;
        };
        let st = {
            let tabs = self.tabs.borrow();
            tabs.iter()
                .find(|t| t.page == *page)
                .map(|t| t.panel_st.clone())
        };
        match st {
            Some(st) => {
                crate::sidebarhost::show_files_in(&slot, Some(st.root.upcast_ref::<gtk::Widget>()))
            }
            // 欢迎页 / 那一页还没登记 ⇒ 没有文件面板 ⇒ 占位。
            None => crate::sidebarhost::show_files_in(&slot, None),
        }
    }

    /// 侧边栏的「文件」页槽位（**弱引用** ⇒ 拿不到就当没有侧边栏）。
    fn sidebar_slot(&self) -> Option<gtk::Box> {
        self.sidebar_refs
            .borrow()
            .as_ref()
            .and_then(|r| r.slot.upgrade())
    }

    /// **把侧边栏切到「文件」页**（用户 2026-11-27）：
    /// 「双击某个连接，打开了终端，**同步的文件面板也应该显示**，
    ///  而不应该还是显示连接管理器」⇒ 开连接时切过去。
    pub fn show_sidebar_files_page(&self) {
        let Some(nb) = self
            .sidebar_refs
            .borrow()
            .as_ref()
            .and_then(|r| r.nb.upgrade())
        else {
            return;
        };
        if nb.n_pages() == 0 {
            return;
        }
        nb.set_current_page(Some(crate::sidebarhost::PAGE_FILES as u32));
    }

    /// **重建欢迎页**（设置里改了「最近连接条数」⇒ 内容要跟着变）。
    ///
    /// ⚠️ **为什么要重建**（用户 2026-11-27：「当用户选择的显示的最近连接
    ///   数量不同，它应该要能自动调整」）：欢迎页上摆的卡片数是建页那一刻
    ///   定的 ⇒ 用户在首选项里把条数改了，页面还是老的 ⇒ 得**重摆一次**。
    ///   `welcome_page()` 是纯函数（只读配置、不改状态）⇒ 重建没有副作用。
    ///
    /// ⚠️ **只在欢迎页还在的时候重建**：一有连接，欢迎页就被摘掉了
    ///   （`welcome_attached` = false）⇒ 这时重建等于凭空多出一页。
    pub fn refresh_welcome_page(&self) {
        if !self.welcome_attached.get() {
            return;
        }
        let label = gtk::Label::new(Some(tr("欢迎")));
        let page = welcome_page();
        // ⚠️ **欢迎页永远在第 0 页**（开首个连接时摘掉、关最后一条时插回 0）
        //   ⇒ 先摘旧的、再插新的。
        //
        // ⚠️ **笔记本被清空时 GTK 不发 `switch-page`**（实测）⇒ 这里不会
        //   触发侧边栏的同步钩子 ⇒ 不影响侧边栏。
        self.notebook.remove_page(Some(0));
        self.notebook.insert_page(&page, Some(&label), Some(0));
    }

    fn notify_pages(&self) {
        if let Some(f) = self.pages_hook.borrow().as_ref() {
            f(!self.tabs.borrow().is_empty());
        }
    }

    /// 打开一个数据库连接（阶段 13）：先把它的 SSH 会话连上，连上后开工作台。
    ///
    /// **为什么绕这一圈**：数据库通道是**复用** SSH 连接的（direct-tcpip
    /// 转发，不新建 SSH 连接、不占本地端口），所以没有那条 SSH 会话就没有
    /// 数据库通道。用户在连接管理器里双击数据库连接时，会话往往还没连上。
    pub fn open_db_conn(self: &Rc<Tabs>, key: &str, name: &str) {
        // 找这条会话键对应的 SSH 条目
        let Some(opts) = connmgr::find_opts_by_session_key(key) else {
            crate::panel::dialogs::show_error(
                None,
                tr("数据库连接"),
                tr("找不到这条数据库连接对应的 SSH 会话（那条会话不在连接列表里了）。\n\n先在会话树里连上它，再打开数据库工作台。"),
            );
            return;
        };
        // 记下"连上之后要开它"
        *self.pending_db.borrow_mut() = Some((key.to_string(), name.to_string()));
        self.open(&opts);
    }

    /// SSH 连上了 → 如果有等着开的数据库连接，现在把它开出来。
    fn maybe_open_pending_db(&self, st: &Rc<panel::PanelState>) {
        let pending = self.pending_db.borrow().clone();
        let Some((key, name)) = pending else { return };
        // 只认同一个会话：别的标签连上时不该在这里开工作台
        if crate::backend::dbstore::session_key(&st.opts) != key {
            return;
        }
        *self.pending_db.borrow_mut() = None;
        // 只开页面，**不连**：连哪条由 use_profile 决定（双击哪条连哪条）
        panel::on_open_db_page(st);
        crate::panel::dbui::use_profile(st, &key, &name);
    }

    /// 用给定连接参数直接开新标签。
    pub fn open(&self, opts: &ConnOptions) {
        // 会话级覆盖（1.5）：先落到连接参数，再分发给终端与 SFTP 面板。
        // 这里是唯一的总入口——命令行、侧边栏、连接管理器都走它。
        let mut opts = opts.clone();
        crate::settings::apply_session_override(&opts.session_key(), &mut opts);
        let opts = &opts;
        // 有业务标签后欢迎页没有存在价值——开首个标签时移除
        if self.welcome_attached.get() {
            self.notebook.remove_page(Some(0));
            self.welcome_attached.set(false);
        }
        // **阶段 97：连接页 = 子标签区（整页宽）**——
        // 以前这里是个横向 Paned：左＝常驻文件面板、右＝子标签区，
        // 切到数据库页时把左边的文件面板藏起来 ⇒ GTK4 的 Paned 把空间全给
        // 右边 ⇒ **子标签栏整体左移**（用户 2026-11-05 截图报的就是这个）。
        // 现在文件面板进了**终端子页内部**，切页 = 整页替换 ⇒ 子标签栏不动。
        let sub = panel::subtabs::SubTabs::new();

        let sp = panel::SftpPanel::new(opts);
        // 每个标签一个独立终端：spawn 的就是 ssh/plink 本身，
        // 子进程环境与 C 版基线一致（compat_check 第 3 段比对的就是它）。
        let tp = TermPane::new(opts);
        {
            let st = sp.st.clone();
            tp.set_cwd_callback(move |uri| panel::notify_cwd_uri(&st, uri));
        }
        // 阶段 65：会话起来 / 结束 → 状态点跟着变（终端掉了不再是绿点）
        install_alive_hook(&tp, &sp.st);
        install_reconnect_hook(&tp, &sp.st);
        panel::set_term_spawn(&sp.st, tp.spawn_time());
        panel::set_term(&sp.st, &tp.terminal());
        // 拖文件到终端 = 上传到当前远程目录
        panel::enable_drop_upload(&sp.st, tp.terminal());

        // 终端子页的内容 = **终端列**（竖向 Paned：上＝终端、下＝编辑区）。
        //
        // ⚠️ **阶段 146：文件面板独立成格** ⇒ 终端子页里**不再**有文件面板
        //    ⇒ 以前那层「文件面板｜终端列」的横向 Paned **拆掉了**
        //    （文件面板自己去自己的格子 ⇒ 见下面「文件面板独立成格」）。
        //
        // ⚠️ 终端面板的父容器**仍然是** `term_container()` 那层 Paned
        //（分屏逻辑要求「目标面板的父容器是 Paned」——AGENTS.md 记过这个
        // 隐式契约）⇒ 那层不能拆。
        let term_wrap = term_container(&tp);
        // 阶段 108：**终端列** = 竖向 Paned（上＝终端、下＝编辑区）。
        //
        // ⇒ 编辑器与终端**同宽**，也**不占文件列表的空间**
        // （用户 2026-11-15：「文本编辑器和 term 的宽度一样，就是不要
        // 占用文件列表的空间」）。
        let term_col = gtk::Paned::new(gtk::Orientation::Vertical);
        term_col.set_start_child(Some(term_wrap.upcast_ref::<gtk::Widget>()));
        term_col.set_hexpand(true);
        term_col.set_vexpand(true);
        // ⚠️ **阶段 178**：文件面板的宽度**归侧边栏管**了（它在侧边栏的
        //    「文件」页里）⇒ 这里不再有「文件格宽度」要复位。
        // ⚠️ **阶段 151：编辑区不再住进终端列**（编辑器恒为格子里的页签 ⇒
        //    「停靠区」没人用 ⇒ 白占终端列的下半 ⇒ 用户 2026-11-22 问的
        //    「中间那一块是什么」就是这个）。
        // 终端页签带图标：主标签头已经不放图标了，"这一页是终端"由子页签
        // 自己的图标说（标签头只留状态点 + 标题 + ×）。
        let term_sub_id = sub.add_page_icon_kind(
            Some("utilities-terminal-symbolic"),
            tr("终端"),
            panel::subtabs::PageKind::Terminal,
            term_col.clone().upcast(),
            None,
        );
        *sp.st.sub_tabs.borrow_mut() = Some(sub.clone());
        // 阶段 97：**切到「终端」页就把文件面板搬过去** ⇒ 编辑区跟着走。
        //
        // ⚠️ **钩子在下面按格子装**（阶段 147：还原出来的格子也得有）⇒
        //    这里不单独装，免得装两遍。
        // 连接页控件 = **格子树**（阶段 144）。
        //
        // ⚠️ **初始状态 = 一个叶子格子**，那个格子里装的就是**现有的整页
        // `SubTabs`** ⇒ **界面与今天完全一致**（阶段 144 的硬验收）。
        // 以后（阶段 145/146）格子可以横竖自由拆分 ⇒ 面板能自由组合。
        //
        // 连接页控件 = **子标签区的外层容器**（notebook + 尾部的「+」按钮），
        // 不是裸的 notebook —— 「+」要落在子标签栏那一行的最右端。
        // ---- 阶段 177/178：文件面板**搬去侧边栏** ＋ 还原上次的布局 ----
        //
        // ⚠️ **阶段 177→178 的关键变化**：文件面板**不再**是格子树里的
        //    一页 ⇒ 它住进**主窗口左栏的侧边栏**（「文件」页签）。
        //
        // ⚠️ **为什么不能"两边都留一份"**（计划里原以为可以做个过渡态）：
        //    文件面板是**一个 widget**（`PanelState.root`）⇒ GTK4 **一个
        //    widget 只能有一个父级** ⇒ 同时挂在格子树和侧边栏上 ⇒ GTK 直接
        //    报断言（`gtk_box_append: assertion 'child->parent == NULL'`）。
        //    ⇒ 必须**一并**从格子树摘出去。
        //
        // ---- 阶段 147：按**上次存下来的布局**建树 ----
        //
        // ⚠️ **没有存过 / 存坏了 ⇒ 用默认布局**（单格：终端）
        //    ⇒ **绝不白屏**。
        let saved = crate::layout::persist::load(&opts.session_key())
            .and_then(|j| crate::layout::persist::LayoutNode::from_json(&j));
        // ⚠️ **老布局里可能有「文件」那一格**（阶段 146 存进去的）⇒
        //    文件面板搬走之后那一格**没有内容可放** ⇒ 把它**摘掉**。
        let layout = saved
            .and_then(|l| crate::layout::persist::strip_files(&l))
            .unwrap_or_else(default_layout);
        // 给每一格配容器：终端格子用**主容器**，其余的格子给一个**提示页**
        // （不假装恢复了内容）。
        let (layout, leaf_tabs) = plan_restore(&layout, sub.clone());
        let cell_tree = match crate::layout::tree::CellTree::from_layout(&layout, leaf_tabs.clone())
        {
            Some(t) => t,
            // ⚠️ **还原不了 ⇒ 退回单格**（理论上到不了：容器是按叶子数
            //    配的）⇒ 宁可少一格，也别白屏。
            None => crate::layout::tree::CellTree::new(sub.clone()),
        };
        // ⚠️ **把格子树交给面板**（阶段 151：面板要问「家是哪一格」）。
        //
        // ⚠️ **弱引用**（AGENTS.md 的引用环红线）：格子树 → 格子 → 容器 →
        //   「+」菜单闭包 → `Rc<Tabs>` → 标签 → `Rc<PanelState>`
        //   ⇒ 面板**强引用**树 = 环 ⇒ 面板永远释放不掉。
        *sp.st.cell_tree.borrow_mut() = Some(Rc::downgrade(&cell_tree));
        // ⚠️ **阶段 145：新拆出来的格子也要能建终端** ⇒ 给它装同一套
        //    「+」菜单（建在**它自己**里面）。
        let page = cell_tree.root().clone();
        // ⚠️ **页面控件只抓弱引用**（AGENTS.md 引用环红线）：钩子存在
        // `CellTree` 里，而 `CellTree` 存在 `Tab` 里，`Tab.page` 就是这个
        // 控件 ⇒ 抓强引用 = Tab ⇄ CellTree 的环。
        let page_weak: glib::WeakRef<gtk::Widget> = {
            let mut wr = glib::WeakRef::new();
            wr.set(Some(&page));
            wr
        };
        let page_w = page.clone();
        {
            let t = TABS.with(|w| w.borrow().clone());
            // 子页签被 × 关掉时通知：**终端页签 → 收掉它的 SSH 会话**。
            // （数据库页签的断开由 dbui 自己注册——谁的东西谁管。）
            //
            // ⚠️ **弱引用**（AGENTS.md 引用环红线）：钩子存在 SubTabs 里，
            // 而 SubTabs 又挂在 `sp.st` 里 ⇒ 抓强引用 = PanelState ⇄ SubTabs
            // 互相引用，面板永远释放不掉。
            let t2 = t.clone();
            let pg2 = page_w.clone();
            sub.add_close_hook(move |id| {
                if let Some(t) = t2.as_ref() {
                    t.on_term_page_closed(&pg2, id);
                }
            });
            // ⚠️ **还原出来的格子也要继承关闭钩子**（否则关掉那一格里的
            //    终端页签 ⇒ SSH 会话收不掉 ⇒ 留下野 ssh 进程）。
            for c in &leaf_tabs {
                if !Rc::ptr_eq(c, &sub) {
                    sub.copy_close_hooks_to(c);
                }
            }
            // ⚠️ **每一格都要装同一套东西**：「+」菜单、切页钩子、
            //    「文件面板搬去哪儿了」⇒ 各格行为必须一致。
            let st2 = Rc::clone(&sp.st);
            let pg3 = page_weak.clone();
            for id in cell_tree.ids() {
                let Some(c) = cell_tree.cell(id) else { continue };
                install_cell_new_hook(&c.tabs, t.clone(), pg3.clone(), &st2);
            }
            // 以后**新拆出来**的格子也一样要装（钩子是闭包，搬不过去）。
            let t3 = t.clone();
            cell_tree.set_new_cell_hook(move |_id, cell_sub| {
                install_cell_new_hook(&cell_sub, t3.clone(), pg3.clone(), &st2);
            });
        }
        // ⚠️ **阶段 178：文件面板不在格子树里了** ⇒ 下面三块全删：
        //   ① 「宿主 = 某个格子的 notebook」——文件面板住在**侧边栏**；
        //   ② 「文件格子的宽度 = 根分割条位置」——格子树里**没有文件格**了
        //      ⇒ 宽度归**主窗口左栏**管（阶段 180 把它并进 `sidebar_width`）；
        //   ③ 「拖分割条 ⇒ 记住 `file_w`」——同上。
        //
        // ⚠️ **重画钩子还要留着**（阶段 145/146）：格子树重画时布局要复位。
        //    但**宽度复位**的那部分随文件格一起退场 ⇒ 钩子只留"重画"本身。

        // ⚠️ **初次也要复位一次**（钩子刚装上，之前的建树没走过它）。
        cell_tree.apply_rebuilt();
        page.set_hexpand(true);
        page.set_vexpand(true);

        // ---- 阶段 147：布局变了 ⇒ **节流**存盘 ----
        install_layout_save_hook(&cell_tree, &opts.session_key());

        let title = match opts.title.as_deref() {
            Some(t) if !t.is_empty() => t.to_string(),
            _ => format!("{}@{}", opts.user, opts.host),
        };

        // ---- 标签头：[状态点][标题][关闭] ----
        // 状态点让"哪个标签还连着"一眼可见；关闭按钮补上 GUI 里本该有的 ×，
        // 右键菜单给关闭其它/重连，中键也能关。
        let dot = gtk::Label::new(None);
        dot.set_markup("<span foreground='#9aa0a6'>●</span>");
        dot.set_tooltip_text(Some(tr("连接中…")));

        let label = tab_title_label(&title);
        label.set_tooltip_text(Some(&title));
        // 远程设置标题（OSC 0/2）→ 更新标签头文字（tooltip 保留连接基础信息）
        {
            let label2 = label.clone();
            tp.set_title_callback(move |t| label2.set_text(t));
        }

        let close = crate::a11y::icon_button("window-close-symbolic");
        close.add_css_class("flat");
        close.set_valign(gtk::Align::Center);
        close.set_focusable(false);
        close.set_tooltip_text(Some(tr("关闭标签（Ctrl+Shift+W）")));

        let hb = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        hb.set_margin_start(4);
        hb.set_margin_end(4);
        hb.append(&dot);
        hb.append(&label);

        // ⚠️ **标签头上不再放图标按钮**（2026-10-27 用户要求）。
        //
        // 原先这里有「快速命令」和「数据库」两个图标：标签头只有几十像素，
        // 两个图标挤在标题后面，既把标题挤成省略号，又跟子标签的图标
        // 抢注意力（"终端"和"数据库"本来就是**子标签**）。
        // 现在这两个图标改挂在**子标签**上（终端页签 / 数据库页签），
        // 一眼就知道右侧那些页签是什么。
        //
        // 两个功能的入口都还在：
        // - 数据库 → 标签头**右键菜单**里的「数据库…」「新建数据库连接…」；
        // - 快速命令 → 主菜单「终端 → 快速命令…」/ Ctrl+Shift+K /
        //   终端区域右键菜单。

        hb.append(&close);

        self.wire_tab_menu(&hb, &page_w);
        {
            let t = TABS.with(|w| w.borrow().clone());
            let pg = page_w.clone();
            close.connect_clicked(move |_| {
                if let Some(t) = &t {
                    t.close_page(&pg);
                }
            });
        }
        // 状态点跟随面板状态（连接中/已连接/失败）
        {
            let dot2 = dot.clone();
            let st2 = sp.st.clone();
            let t = TABS.with(|w| w.borrow().clone());
            crate::panel::set_status_hook(&sp.st, move |level| {
                // ⚠️ **别直接用 level 画点**（阶段 65）：那个 level 只反映
                // **文件面板**；终端掉了、数据库断连都看不出来 ⇒ 改走聚合。
                update_dot(&dot2, &st2);
                // SSH 连上了 → 如果有等着开的数据库连接，现在开
                // （阶段 13：从连接管理器双击数据库连接走这条路）
                if level == crate::theme::State::Ok {
                    if let Some(t) = &t {
                        t.maybe_open_pending_db(&st2);
                    }
                }
            });
        }

        // ⚠️ **顺序不能反**（阶段 86 / 复查 N1）：GTK 要求页**先在 notebook
        // 里**才谈得上"可重排"。先前写的是 `set_tab_reorderable` 在前、
        // `append_page` 在后 ⇒ GTK 报
        // `gtk_notebook_set_tab_reorderable: assertion 'list != NULL' failed`
        // 并**静默丢弃**这个标记 ⇒ **所有页签都拖不动**，而且不报错。
        self.notebook.append_page(&page_w, Some(&hb));
        self.notebook.set_tab_reorderable(&page_w, true);

        // 记录最近连接（label 与条目名对齐，便于重开时回查密码）
        //
        // ⚠️ **命令行启动的连接默认不记**（堡垒机场景：launcher 每次拉起
        // 都是一条一次性连接，全记下来「最近」列表就没法看了）——
        // 界面上点开的连接照记。判定见 `args::ConnOptions::record_recent`。
        if opts.record_recent {
            recent::push(recent::RecentConn {
                label: title.clone(),
                host: opts.host.clone(),
                // 端口归一化：0 与 22 是同一台机器，别在"最近"里存成两条
                port: if opts.port > 0 { opts.port } else { 22 },
                user: opts.user.clone(),
                ref_name: opts.title.clone().filter(|_| opts.session_name.is_some()),
            });
        }

        // 第一个面板即"活动面板"；后续分屏以它为起点
        let active: Rc<RefCell<Option<TermPane>>> = Rc::new(RefCell::new(Some(tp.clone())));
        self.wire_pane(&tp, &page_w, &active);
        self.tabs.borrow_mut().push(Tab {
            page: page_w.clone(),
            panel_st: sp.st.clone(),
            cell_tree: cell_tree.clone(),
            term: tp.terminal().clone(),
            label,
            dot,
            // 阶段 97：`Tab.paned` 指的是**主终端子页内**那个 Paned
            //（左＝文件面板、右＝终端），不再是连接页的 Paned。
            // ⚠️ **阶段 146**：`Tab.paned` 现在指的是**终端列**（竖向
            //    Paned）——文件面板那层横向 Paned 已经拆了。
            paned: term_col.clone(),
            term_pane: tp.clone(),
            // 布局树按子页签存：主终端子页签一棵
            layouts: RefCell::new(vec![(term_sub_id, PaneLayout::Leaf(tp.clone()))]),
            term_sub_id: Cell::new(term_sub_id),
            term_pages: RefCell::new(Vec::new()),
            active,
        });
        // 终端右键菜单（分屏入口 + 广播开关，3.1/3.2）
        {
            let page = page_w.clone();
            term::attach_split_menu(&tp, &page);
        }

        // ⚠️⚠️ **不能用 `notebook.next_page()`**（2026-11-27 用户报的真 bug）：
        //   `next_page()` 选的是「**当前页的下一页**」，而新页是
        //   **追加到末尾**的 ⇒ 只有当前页恰好是「倒数第二页」时才对得上。
        //   用户切回旧连接后再开新连接 ⇒ 选到的是**别的连接** ⇒
        //   侧边栏挂上**别的连接**的文件面板（用户原话：「我新开一个连接，
        //   文件面板总是先显示上一个连接的内容，然后才切过去」）。
        //
        //   ⇒ 改成**显式**按页面控件取页号 ⇒ 选中的永远是**刚开的这条**。
        if let Some(n) = self.notebook.page_num(&page_w) {
            self.notebook.set_current_page(Some(n));
        }
        // ⚠️ **阶段 178**：侧边栏的「文件」页挂上**这条**连接的文件面板。
        //
        // ⚠️ **按页面控件挂**（不读 `current_page()`）：上面那次切页也会触发
        //   `switch-page` 钩子（那里已经同步过一次）⇒ 这里再**显式**同步一次
        //   ⇒ 既不依赖钩子的触发时机，也就不会挂错连接。
        self.sync_sidebar_files_for(&page_w);
        // ⚠️ **用户 2026-11-27**：「双击某个连接，打开了终端，**同步的文件
        //   面板也应该显示**，而不应该还是显示连接管理器」⇒ 开连接时把
        //   侧边栏切到「文件」页（否则用户点完连接，右边开了终端，
        //   左边还是那张连接列表 ⇒ 看着像"没反应"）。
        self.show_sidebar_files_page();
        tp.terminal().grab_focus();
        // 广播开着时新开的终端也要能收/发按键
        self.sync_broadcast();
        self.notify_pages();
    }

    /// 标签头右键菜单（关闭 / 关闭其它 / 重新连接）+ 中键关闭。
    fn wire_tab_menu(&self, anchor: &gtk::Box, page: &gtk::Widget) {
        let pop = crate::menu::popover(anchor);
        let vb = crate::menu::body();
        let mut mk = |icon: &str, label: &str| -> gtk::Button {
            let b = crate::menu::item(icon, label, None);
            let pop2 = pop.clone();
            b.connect_clicked(move |_| pop2.popdown());
            vb.append(&b);
            b
        };

        {
            let b = mk("view-refresh-symbolic", tr("重新连接 SFTP"));
            let pg = page.clone();
            b.connect_clicked(move |_| {
                if let Some(t) = TABS.with(|w| w.borrow().clone()) {
                    t.reconnect_page(&pg);
                }
            });
        }
        {
            // 「重新连接终端」：与上面的「重新连接 SFTP」是**两条链路**。
            //
            // SFTP 走进程内的通道，终端是另起的 ssh 子进程——用户敲了 exit
            // 之后终端已经死了，点「重新连接 SFTP」一点反应都没有，
            // 于是"重建会话"这件事根本没地方做。
            let b = mk("view-refresh-symbolic", tr("重新连接终端"));
            let pg = page.clone();
            b.connect_clicked(move |_| {
                if let Some(t) = TABS.with(|w| w.borrow().clone()) {
                    t.reconnect_term_page(&pg);
                }
            });
        }
        {
            let b = mk("network-transmit-receive-symbolic", tr("端口转发…"));
            let pg = page.clone();
            b.connect_clicked(move |_| {
                if let Some(st) = TABS
                    .with(|w| w.borrow().clone())
                    .and_then(|t| t.panel_state_for(&pg))
                {
                    panel::on_open_forwards(&st);
                }
            });
        }
        {
            let b = mk("drive-harddisk-symbolic", tr("数据库…"));
            let pg = page.clone();
            b.connect_clicked(move |_| {
                if let Some(st) = TABS
                    .with(|w| w.borrow().clone())
                    .and_then(|t| t.panel_state_for(&pg))
                {
                    panel::on_open_db(&st);
                }
            });
        }
        {
            // 「容器…」：显示远程服务器上的容器运行情况（阶段 109）。
            //
            // 跟「数据库…」一样是**连接级**的（复用同一条 SSH 连接）。
            let b = mk("package-x-generic-symbolic", tr("容器…"));
            let pg = page.clone();
            b.connect_clicked(move |_| {
                if let Some(st) = TABS
                    .with(|w| w.borrow().clone())
                    .and_then(|t| t.panel_state_for(&pg))
                {
                    panel::on_open_docker(&st);
                }
            });
        }
        {
            // 「连接数据库…」：打开**数据库清单**窗口（阶段 222：全局一份）。
            //
            // 阶段 24 起这个入口跟着当前标签走（堡垒机会话不在连接列表里，
            // 侧栏树上没地方建）⇒ 清单窗口里**预选当前这条会话**。
            let b = mk("list-add-symbolic", tr("连接数据库…"));
            let pg = page.clone();
            b.connect_clicked(move |_| {
                let Some(t) = TABS.with(|w| w.borrow().clone()) else {
                    return;
                };
                let Some(st) = t.panel_state_for(&pg) else {
                    return;
                };
                let key = crate::backend::dbstore::session_key(&st.opts);
                let parent = st.topwin();
                crate::dbmgr::open(parent.as_ref(), Some(t), Some(&key));
            });
        }
        {
            let b = mk("preferences-system-symbolic", tr("会话选项…"));
            let pg = page.clone();
            b.connect_clicked(move |_| {
                if let Some(st) = TABS
                    .with(|w| w.borrow().clone())
                    .and_then(|t| t.panel_state_for(&pg))
                {
                    panel::on_open_session_opts(&st);
                }
            });
        }

        vb.append(&crate::menu::sep());
        {
            let b = mk("window-close-symbolic", tr("关闭其它标签"));
            let pg = page.clone();
            b.connect_clicked(move |_| {
                if let Some(t) = TABS.with(|w| w.borrow().clone()) {
                    t.close_others(&pg);
                }
            });
        }
        {
            let b = mk("window-close-symbolic", tr("关闭标签"));
            crate::menu::danger(&b);
            let pg = page.clone();
            b.connect_clicked(move |_| {
                if let Some(t) = TABS.with(|w| w.borrow().clone()) {
                    t.close_page(&pg);
                }
            });
        }
        pop.set_child(Some(&vb));

        let g = gtk::GestureClick::new();
        g.set_button(3);
        let pop2 = pop.clone();
        g.connect_pressed(move |_, _, x, y| {
            pop2.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
            pop2.popup();
        });
        anchor.add_controller(g);

        // 中键关闭：浏览器/终端用户的肌肉记忆
        let g2 = gtk::GestureClick::new();
        g2.set_button(2);
        let t2 = TABS.with(|w| w.borrow().clone());
        let pg2 = page.clone();
        g2.connect_pressed(move |_, _, _, _| {
            if let Some(t) = &t2 {
                t.close_page(&pg2);
            }
        });
        anchor.add_controller(g2);
    }

    /// 关闭除 `keep` 之外的所有业务标签。
    ///
    /// ⚠️ 一次问完（阶段 63）：别一个标签弹一次框。
    pub fn close_others(&self, keep: &gtk::Widget) {
        let pages: Vec<gtk::Widget> = self
            .tabs
            .borrow()
            .iter()
            .map(|t| t.page.clone())
            .filter(|p| p != keep)
            .collect();
        if pages.is_empty() {
            return;
        }
        let panels: Vec<Rc<panel::PanelState>> =
            pages.iter().filter_map(|p| self.panel_of(p)).collect();
        let me = self.me.clone();
        panel::closeguard::request_close_many(&panels, move || {
            let Some(t) = me.upgrade() else { return };
            for p in &pages {
                t.close_page_forced(p);
            }
        });
    }

    /// 重连某个标签的 SFTP 面板（标签右键菜单用）。
    pub fn reconnect_page(&self, page: &gtk::Widget) {
        let st = {
            let tabs = self.tabs.borrow();
            let Some(t) = tabs.iter().find(|t| t.page == *page) else {
                return;
            };
            t.panel_st.clone()
        };
        crate::panel::on_reconnect(&st);
    }

    /// 在当前连接里**新开一个终端子页签**（一条独立的 SSH 会话）。
    ///
    /// 子标签栏尾部的「+」用它。平级的终端页签跟分屏的区别：分屏把两块
    /// 终端挤在同一页里，这个是**另一个页签**——想同时看两个会话时用。
    pub fn new_term_page(&self, page: &gtk::Widget) {
        self.new_term_page_cwd(page, None);
    }

    /// 新开终端子页签；`dir` 给定时让新终端**进到那个目录**。
    ///
    /// 「在此处打开终端」用（见 `Tabs::open_term_at`）。
    pub fn new_term_page_cwd(&self, page: &gtk::Widget, dir: Option<&str>) {
        let sub = {
            let tabs = self.tabs.borrow();
            let Some(t) = tabs.iter().find(|t| t.page == *page) else {
                return;
            };
            // ⚠️ **要「活的」那个容器**（阶段 151）：直接读字段拿到的是
            //   **建页时的快照** ⇒ 那一格收拢之后就挂到看不见的地方了
            //   ⇒ 新终端**根本不出现**（跟编辑器是同一个毛病）。
            let Some(sub) = t.panel_st.sub_tabs() else {
                return;
            };
            sub
        };
        self.new_term_page_cwd_in(page, sub, dir);
    }

    /// 某个会话（`PanelState`）对应的那一页标签。
    ///
    /// ⚠️ **为什么要有**：阶段 223 的「新建终端」对话框要**落在这个会话里** ⇒
    ///   不能用「当前页」（多标签时当前页可能不是同一个会话）。
    pub fn page_of_session(&self, st: &Rc<panel::PanelState>) -> Option<gtk::Widget> {
        let tabs = self.tabs.borrow();
        let t = tabs.iter().find(|t| Rc::ptr_eq(&t.panel_st, st))?;
        Some(t.page.clone())
    }

    /// 在**当前会话**里新开一个终端页签，**用指定的连接参数**（阶段 223）。
    ///
    /// ⚠️ **给谁用**：「通过当前连接连到别的服务器」——那条终端连的是**另一台
    ///   机器**（经跳板隧道）⇒ 不能用当前会话那份 `opts`。
    pub fn new_term_page_with_opts(&self, page: &gtk::Widget, opts: ConnOptions) {
        let sub = {
            let tabs = self.tabs.borrow();
            let Some(t) = tabs.iter().find(|t| t.page == *page) else {
                return;
            };
            // ⚠️ **要「活的」那个容器**（同 `new_term_page_cwd` 的坑）。
            let Some(sub) = t.panel_st.sub_tabs() else {
                return;
            };
            sub
        };
        self.new_term_page_cwd_in_opts(page, sub, None, opts);
    }

    /// 新开终端子页签，**放进指定的容器**（阶段 145：新格子的「+」）。
    ///
    /// ⚠️ **为什么要有这一层**：阶段 145 之后**每个格子都有自己的页签栏**
    ///    ⇒ 新格子的「+」建出来的终端得**落在那个格子里**，而不是老格子里。
    pub fn new_term_page_cwd_in(
        &self,
        page: &gtk::Widget,
        sub: Rc<panel::subtabs::SubTabs>,
        dir: Option<&str>,
    ) {
        // ⚠️ **连接参数照旧**（当前会话那份）⇒ 行为与从前**逐字节一致**。
        let opts = {
            let tabs = self.tabs.borrow();
            let Some(t) = tabs.iter().find(|t| t.page == *page) else {
                return;
            };
            t.panel_st.opts.clone()
        };
        self.new_term_page_cwd_in_opts(page, sub, dir, opts);
    }

    /// 新开终端子页签，**放进指定的容器**，**用指定的连接参数**（阶段 223）。
    ///
    /// ⚠️ **为什么要有**：阶段 223 的「**通过当前连接连到别的服务器**」要开一条
    ///   **连的是另一台机器**的终端 ⇒ 不能照抄当前会话的 `opts`。
    /// ⚠️ **其余行为与 `new_term_page_cwd_in` 完全一样**（只多一个参数）。
    pub fn new_term_page_cwd_in_opts(
        &self,
        page: &gtk::Widget,
        sub: Rc<panel::subtabs::SubTabs>,
        dir: Option<&str>,
        opts: ConnOptions,
    ) {
        let (active, panel_st) = {
            let tabs = self.tabs.borrow();
            let Some(t) = tabs.iter().find(|t| t.page == *page) else {
                return;
            };
            (Rc::clone(&t.active), Rc::clone(&t.panel_st))
        };
        let tp = TermPane::new(&opts);
        // 阶段 65：额外终端页签也算进"这个会话有几个终端活着"
        install_alive_hook(&tp, &panel_st);
        install_reconnect_hook(&tp, &panel_st);
        // 进到指定目录：等**远端真的就绪了**（ready 钩子）再往 pty 写 `cd`。
        //
        // ⚠️ **不能早写**：pty 带行规程（本地回显 + 规范模式），ssh 还没
        //    切到 raw 模式时写进去的字节会被**本地回显**（屏幕上凭空多一
        //    行命令）并**缓冲**在本地，等 ssh 切 raw 后才转发给远端 ——
        //    那会儿远端可能还停在**登录流程**（堡垒机常见）里，这行就被
        //    它吃掉，`cd` 根本不执行。钩子自己会等（见 `term.rs` 的
        //    `feed_when_remote_ready`）。
        // ⚠️ 闭包**不捕获 TermPane**（自引用 = 引用环，面板释放不掉），
        //    钩子把终端传进来，往里写字节就行。
        if let Some(d) = dir {
            if !d.is_empty() {
                let cmd = cwd_cmd(d);
                tp.set_ready_hook(move |term, what| {
                    let bytes: &[u8] = match what {
                        // 初始命令：落进 shell 里
                        crate::term::ReadyCmd::Cmd => cmd.as_bytes(),
                        // 探路：只发一个空行（喂给登录脚本的「按回车」）
                        crate::term::ReadyCmd::Probe => b"\n",
                    };
                    term.feed_child(bytes);
                });
            }
        }
        // ⚠️ **阶段 146**：额外终端页签的内容**就是终端列**（文件面板已经
        //    独立成格了 ⇒ 这里不再有「文件面板｜终端列」那层 Paned）。
        let term_wrap = term_container(&tp);
        // 阶段 108：终端列 = 竖向 Paned（上＝终端、下＝编辑区）。
        let term_col = gtk::Paned::new(gtk::Orientation::Vertical);
        term_col.set_start_child(Some(term_wrap.upcast_ref::<gtk::Widget>()));
        term_col.set_hexpand(true);
        term_col.set_vexpand(true);
        // ⚠️ **阶段 151：编辑区不再住进这一列**（见上面的说明）。
        let id = sub.add_page_icon_kind(
            Some("utilities-terminal-symbolic"),
            tr("终端"),
            panel::subtabs::PageKind::Terminal,
            term_col.clone().upcast(),
            None,
        );
        sub.switch_to(id);
        self.wire_pane(&tp, page, &active);
        term::attach_split_menu(&tp, page);
        self.attach_term_drop(page, &tp);
        {
            let mut tabs = self.tabs.borrow_mut();
            if let Some(t) = tabs.iter_mut().find(|t| t.page == *page) {
                t.term_pages.borrow_mut().push((id, tp.clone()));
                // ⚠️ 阶段 37：额外终端子页签**自己一棵布局树**——
                // 这样在它上面点「左右分屏」也有地方放新面板（之前它不在
                // 任何树里，守卫直接拦下，看着就是"点了没反应"）。
                t.layouts
                    .borrow_mut()
                    .push((id, PaneLayout::Leaf(tp.clone())));
            }
        }
        self.sync_broadcast();
        tp.terminal().grab_focus();
    }

    /// **在某个会话里新开一个终端页，并预填一条命令**（阶段 210）。
    ///
    /// ⚠️ **给谁用**：容器工作台的镜像操作列「**在终端中运行**」——
    ///   用户 2026-11-30：「在终端中给出一个运行容器的命令，可以编辑，
    ///   然后回车就运行了容器」⇒ **命令写进去但**不**带回车**
    ///   ⇒ 用户能改了再回车。
    ///
    /// ⚠️ **为什么不带回车**：带了回车 ⇒ 命令**立刻执行** ⇒ 用户
    ///   「可以编辑」的需求就没了（而且 `docker run -it` 会**占住**这个
    ///   终端 ⇒ 用户没机会改）。
    ///
    /// ⚠️ **为什么等「远端就绪」再写**：跟 `cwd_cmd` 一个坑 ⇒ 写早了
    ///   会被**本地回显**并缓冲，或被**登录流程**吃掉 ⇒ 终端里看着像
    ///   多了一行命令，实际啥也没发生。
    pub fn new_term_page_cmd(&self, session_key: &str, cmd: &str) -> bool {
        let (page, sub) = {
            let tabs = self.tabs.borrow();
            let Some(t) = tabs
                .iter()
                .find(|t| t.panel_st.opts.session_key() == session_key)
            else {
                return false;
            };
            let Some(sub) = t.panel_st.sub_tabs() else {
                return false;
            };
            (t.page.clone(), sub)
        };
        // ⚠️ **命令**（不带换行 ⇒ 用户改了再回车）。
        let cmd = cmd.to_string();
        let (opts, active, panel_st) = {
            let tabs = self.tabs.borrow();
            let Some(t) = tabs.iter().find(|t| t.page == page) else {
                return false;
            };
            (
                t.panel_st.opts.clone(),
                Rc::clone(&t.active),
                Rc::clone(&t.panel_st),
            )
        };
        let tp = TermPane::new(&opts);
        install_alive_hook(&tp, &panel_st);
        install_reconnect_hook(&tp, &panel_st);
        // ⚠️ **就绪钩子**：远端真的起来了 ⇒ 把命令**写进 pty**（**不带回车**）。
        tp.set_ready_hook(move |term, what| {
            let bytes: &[u8] = match what {
                crate::term::ReadyCmd::Cmd => cmd.as_bytes(),
                // ⚠️ **探路的空行照样要发**（登录脚本要它）。
                crate::term::ReadyCmd::Probe => b"\n",
            };
            term.feed_child(bytes);
        });
        let term_wrap = term_container(&tp);
        let term_col = gtk::Paned::new(gtk::Orientation::Vertical);
        term_col.set_start_child(Some(term_wrap.upcast_ref::<gtk::Widget>()));
        term_col.set_hexpand(true);
        term_col.set_vexpand(true);
        let id = sub.add_page_icon_kind(
            Some("utilities-terminal-symbolic"),
            tr("终端"),
            panel::subtabs::PageKind::Terminal,
            term_col.clone().upcast(),
            None,
        );
        sub.switch_to(id);
        self.wire_pane(&tp, &page, &active);
        term::attach_split_menu(&tp, &page);
        self.attach_term_drop(&page, &tp);
        {
            let mut tabs = self.tabs.borrow_mut();
            if let Some(t) = tabs.iter_mut().find(|t| t.page == page) {
                t.term_pages.borrow_mut().push((id, tp.clone()));
                t.layouts
                    .borrow_mut()
                    .push((id, PaneLayout::Leaf(tp.clone())));
            }
        }
        self.sync_broadcast();
        // ⚠️ **焦点给终端**（用户要马上能改命令）。
        tp.terminal().grab_focus();
        true
    }

    /// **左右 / 上下拆分当前格子**（阶段 145）。
    ///
    /// ⚠️ **作用在"当前格子"上**（最近点过 / 切过页签的那个）——
    ///    与「左右分屏」（作用在终端面板上）是**两回事**。
    pub fn split_cell(&self, page: &gtk::Widget, stacked: bool) {
        let tree = {
            let tabs = self.tabs.borrow();
            let Some(t) = tabs.iter().find(|t| t.page == *page) else {
                return;
            };
            t.cell_tree.clone()
        };
        let zone = if stacked {
            crate::layout::dnd::SplitZone::Bottom
        } else {
            crate::layout::dnd::SplitZone::Right
        };
        tree.split_cell(tree.current_cell(), zone);
    }

    /// **关闭当前格子**（阶段 145）。
    pub fn close_cell(&self, page: &gtk::Widget) {
        let tree = {
            let tabs = self.tabs.borrow();
            let Some(t) = tabs.iter().find(|t| t.page == *page) else {
                return;
            };
            t.cell_tree.clone()
        };
        tree.close_cell(tree.current_cell());
    }

    /// **把文件面板接回来**（阶段 178：改成「切到侧边栏的文件页」）。
    ///
    /// ⚠️ **语义变了**：文件面板不再住在格子树里 ⇒ 它**一直都在**
    ///   （侧边栏的「文件」页签）⇒ 这一项现在做的是
    ///   **「把侧边栏切到『文件』页」**（用户要去那儿才看得见文件）。
    ///
    /// 返回是否真切过去了。
    pub fn show_file_panel(&self, _page: &gtk::Widget) -> bool {
        let Some(nb) = self
            .sidebar_refs
            .borrow()
            .as_ref()
            .and_then(|r| r.nb.upgrade())
        else {
            return false;
        };
        if nb.n_pages() == 0 {
            return false;
        }
        nb.set_current_page(Some(crate::sidebarhost::PAGE_FILES as u32));
        true
    }

    /// 侧边栏现在**没显示**文件面板吗（菜单项据此置灰）。
    ///
    /// ⚠️ **阶段 178 改了语义**：文件面板一直都在侧边栏里 ⇒
    ///   「看不见」= 侧边栏正显示着**「连接」**页签。
    pub fn sidebar_files_hidden(&self) -> bool {
        let Some(nb) = self
            .sidebar_refs
            .borrow()
            .as_ref()
            .and_then(|r| r.nb.upgrade())
        else {
            return false;
        };
        nb.current_page().map(|p| p as i32).unwrap_or(crate::sidebarhost::PAGE_CONN)
            != crate::sidebarhost::PAGE_FILES
    }

    /// 在**某个标签**里新开一个终端页签，并让它 `cd` 到指定目录。
    ///
    /// 「在此处打开终端」用：右键远程文件列表的某个目录 → 在**当前标签**里
    /// 开一个新终端页签（**新 SSH 会话**，跟子标签栏「+」→新建终端一样），
    /// 并让它进到那个目录。
    ///
    /// **为什么新开页签而不是复用当前终端**：当前终端可能正跑着命令，
    /// 往里塞 `cd` 会打断用户手上的事。
    pub fn open_term_at(&self, st: &Rc<panel::PanelState>, dir: &str) {
        let page = {
            let tabs = self.tabs.borrow();
            let Some(t) = tabs.iter().find(|t| Rc::ptr_eq(&t.panel_st, st)) else {
                return;
            };
            t.page.clone()
        };
        self.new_term_page_cwd(&page, Some(dir));
    }

    /// 子页签被关掉时的清理：终端子页要把会话收掉（否则留下野 ssh 进程）。
    fn on_term_page_closed(&self, page: &gtk::Widget, id: u64) {
        let mut tabs = self.tabs.borrow_mut();
        let Some(t) = tabs.iter_mut().find(|t| t.page == *page) else {
            return;
        };
        // 阶段 97：**文件面板不会被这一页带走**——
        //
        // 文件面板是**会话级的一个 widget**（`PanelState` 一直持有它），
        // 所以这一页没了它也不会被销毁；等用户点「重新连接终端」重建出
        // 新终端页时，`rebuild_term` 会把它搬回去。
        //
        // ⚠️ **这里不要主动 `unparent()`**：关掉的可能是**别的**终端页签，
        // 而文件面板此刻正托管在另一个页签里 ⇒ 主动解除父级会把那边的
        // 文件面板也弄掉。搬家统一由 `host_file_panel` 负责。
        //
        // ⚠️ 阶段 37：这个子页签的**布局树**要一起摘掉——树里除了它自己
        // 那个面板，还有它分屏出来的那些（分屏的副面板不在 `term_pages` 里）。
        // 漏掉的话，关掉页签后那些面板还在跑 ssh 子进程（野进程）。
        let mut to_stop = Vec::new();
        {
            let mut layouts = t.layouts.borrow_mut();
            if let Some(pos) = layouts.iter().position(|(lid, _)| *lid == id) {
                let (_, l) = layouts.remove(pos);
                l.leaves(&mut to_stop);
            }
        }
        {
            let mut pages = t.term_pages.borrow_mut();
            if let Some(pos) = pages.iter().position(|(pid, _)| *pid == id) {
                let (_pid, p) = pages.remove(pos);
                // 停日志/录制并摘掉定时器（不然定时器把面板钉住）
                if !to_stop.iter().any(|q| same_pane(q, &p)) {
                    to_stop.push(p);
                }
            }
        }
        for p in to_stop {
            p.shutdown();
        }
    }

    /// 重连某个标签里的**终端**（标签右键菜单用）。
    ///
    /// 与 `reconnect_page`（SFTP）是两条链路：终端是另起的 ssh 子进程，
    /// 会话结束（用户敲 exit / 网络断）之后必须重开子进程才能用。
    ///
    /// **三种情况都要管**（阶段 25）：
    /// 1. 终端子页签还在 → 重连它，并切到终端页签（用户可能在看数据库页签）；
    /// 2. **终端子页签被用户关掉了** → 重建一个终端页签出来。
    ///    不重建的话，重连的是那个已经看不见的会话，用户看着就是"点了没反应"；
    /// 3. 分屏过 → 每个 pane 都重连，否则只救回来一半。
    pub fn reconnect_term_page(&self, page: &gtk::Widget) {
        let Some(i) = self.index_of(page) else { return };
        let (sub, sub_id) = {
            let tabs = self.tabs.borrow();
            let Some(t) = tabs.get(i) else { return };
            let sub_id = t.term_sub_id.get();
            (
                // ⚠️ **找终端页现在待的那一格**（阶段 151）：它可能被拖到
                //   别的格子，也可能在**已经收拢**的那一格（= 看不见）
                //   ⇒ 一律按页签 id 到树里问。
                t.sub_of_page(sub_id).or_else(|| t.panel_st.sub_tabs()),
                sub_id,
            )
        };
        let Some(sub) = sub else { return };
        if !sub.has(sub_id) {
            // 终端页签被关掉了 → 重建（新的 TermPane 自己会 spawn，
            // 不用再重连一次）
            self.rebuild_term(i);
            return;
        }
        // 切到终端页签：用户点的是"重新连接终端"，得看得见结果
        sub.switch_to(sub_id);
        let panes: Vec<TermPane> = {
            let tabs = self.tabs.borrow();
            let Some(t) = tabs.get(i) else { return };
            // 所有终端子页签的面板（含各自分屏出来的）都要重连
            t.all_leaves()
        };
        for p in panes {
            p.reconnect_term();
        }
        // ⚠️ **断了的文件面板由「终端会话就绪」统一救**（2026-11-05 用户原话：
        // 「重连终端后，sftp仍然没有重连」⇒ 这个需求仍然要满足）。
        //
        // ⚠️⚠️ **但**不要**在这里**发起 SFTP 重连（2026-11-27 用户报：
        //   「点击重连终端，会报 sftp 连接失败」）：此刻终端才**刚开始**重连，
        //   共享连接（进程内 SSH 下终端与 SFTP 共用那条）**还没换掉**
        //   ⇒ SFTP 会抢到那条将死的连接 ⇒ 开通道失败 ⇒ 报「SFTP 连接失败」。
        //   ⇒ 改成等终端的会话**真的起来**再救（见 `install_alive_hook`）。
        //
        // ⚠️ 终端**自己**的重连按钮 / 「会话已结束」条走的是
        //   `install_reconnect_hook` 装的钩子 ⇒ 那里也一样不救 ⇒ 由
        //   **会话就绪**统一触发 ⇒ 两条路径口径一致。
    }

    /// 重建某个标签的**终端子页签**（阶段 25）。
    ///
    /// 用户把「终端」子页签关掉之后，终端对象还在但看不见。要"重新连接
    /// 终端"，就得**重新建一个页签**出来——新页签自带一条新的 SSH 会话
    /// （`TermPane::new` 自己 spawn），所以建好就是活的。
    fn rebuild_term(&self, i: usize) {
        let (sub, st, opts, page, active) = {
            let tabs = self.tabs.borrow();
            let Some(t) = tabs.get(i) else { return };
            // ⚠️ **要「活的」那个容器**（阶段 151）：重建出来的终端页必须
            //   落在**看得见**的那一格 ⇒ 用「家」（装终端页的那一格）。
            let Some(sub) = t.panel_st.sub_tabs() else {
                return;
            };
            (
                sub,
                t.panel_st.clone(),
                t.panel_st.opts.clone(),
                t.page.clone(),
                Rc::clone(&t.active),
            )
        };

        let tp = TermPane::new(&opts);
        {
            let st2 = st.clone();
            tp.set_cwd_callback(move |uri| panel::notify_cwd_uri(&st2, uri));
        }
        // 阶段 65：重建的终端也算一个
        install_alive_hook(&tp, &st);
        install_reconnect_hook(&tp, &st);
        // **重建出来的终端直接开到原来那个目录**（跟「重连」一个效果）：
        // 用户把「终端」子页签 × 掉再重建，不该又回到 home。
        if let Some(dir) = panel::last_term_cwd(&st) {
            tp.set_restore_dir(&dir);
        }
        panel::set_term_spawn(&st, tp.spawn_time());
        panel::set_term(&st, &tp.terminal());
        // 拖文件到终端 = 上传到当前远程目录
        panel::enable_drop_upload(&st, tp.terminal());

        // ⚠️ **阶段 146**：重建的主终端页签内容**就是终端列**（文件面板
        //    在自己的格子里 ⇒ 不再需要"把它搬回来"这一步）。
        let term_wrap = term_container(&tp);
        // 阶段 108：终端列 = 竖向 Paned（上＝终端、下＝编辑区）。
        let term_col = gtk::Paned::new(gtk::Orientation::Vertical);
        term_col.set_start_child(Some(term_wrap.upcast_ref::<gtk::Widget>()));
        term_col.set_hexpand(true);
        term_col.set_vexpand(true);
        // ⚠️ **阶段 151：编辑区不再住进这一列**（见上面的说明）。
        let id = sub.add_page_icon_kind(
            Some("utilities-terminal-symbolic"),
            tr("终端"),
            panel::subtabs::PageKind::Terminal,
            term_col.clone().upcast(),
            None,
        );
        sub.switch_to(id);
        self.wire_pane(&tp, &page, &active);
        term::attach_split_menu(&tp, &page);

        {
            let mut tabs = self.tabs.borrow_mut();
            let Some(t) = tabs.get_mut(i) else { return };
            let old_id = t.term_sub_id.get();
            t.term_sub_id.set(id);
            t.term = tp.terminal().clone();
            t.term_pane = tp.clone();
            // `Tab.paned` 指的是主终端页签里那个 Paned（**阶段 146 之后
            // 是终端列**）⇒ 跟着换
            t.paned = term_col.clone();
            // 原来的 pane 已经跟着子页签一起被丢掉了，布局重置成单块
            //
            // ⚠️ 阶段 37：布局树**按子页签存**，重建后是新的一棵（新 id）；
            // 旧的那棵（连同它上面的分屏）随旧页签一起没了，要从表里摘掉，
            // 否则表里会留下一棵指向已销毁面板的死树。
            {
                let mut layouts = t.layouts.borrow_mut();
                layouts.retain(|(sid, _)| *sid != old_id);
                layouts.push((id, PaneLayout::Leaf(tp.clone())));
            }
            *t.active.borrow_mut() = Some(tp.clone());
        }
        self.sync_broadcast();
        tp.terminal().grab_focus();
    }

    /// 用给定的连接参数**重新连接终端**（会话树右键菜单用）。
    ///
    /// **为什么要在会话这一层做**：终端页签可以被关掉、整个连接标签也可以
    /// 被关掉——关掉之后标签头上就没有「重新连接终端」可点了。会话树是
    /// 按会话组织的，它还在，所以"重建终端"的入口要挂在这儿：
    /// - 这个会话的标签还在 → 切过去，重连/重建它的终端；
    /// - 标签已经关掉了 → 用同一份连接参数**开一个新标签**（新标签自带终端）。
    pub fn reconnect_term_with_opts(self: &Rc<Tabs>, opts: &ConnOptions) {
        // 已有这个会话的标签 → 切过去，重连它的终端
        let key = crate::backend::dbstore::session_key(opts);
        let page = {
            let tabs = self.tabs.borrow();
            tabs.iter()
                .find(|t| crate::backend::dbstore::session_key(&t.panel_st.opts) == key)
                .map(|t| t.page.clone())
        };
        if let Some(page) = page {
            if let Some(n) = self.notebook.page_num(&page) {
                self.notebook.set_current_page(Some(n));
            }
            self.reconnect_term_page(&page);
            return;
        }
        // 标签没了 → 用同一份连接参数重建一个（连 SFTP 面板一起）
        self.open(opts);
    }

    /// 关闭指定页（欢迎页返回 false）。
    ///
    /// ⚠️ **关之前先问**（阶段 63 / 审计 P0-1）：这个标签里可能有
    /// 没保存的文件、没提交的数据库改动、正在跑的传输。统一走
    /// `panel::closeguard`，别再各关各的。
    pub fn close_page(&self, page: &gtk::Widget) -> bool {
        let Some(st) = self.panel_of(page) else {
            return false;
        };
        let me = self.me.clone();
        let pg = page.clone();
        panel::closeguard::request_close(&st, move || {
            // 保存可能还没完（延后到回包齐了才跑这儿）⇒ 用弱引用找回来
            let Some(t) = me.upgrade() else { return };
            t.close_page_forced(&pg);
        })
    }

    /// 找某个页对应的面板状态。
    fn panel_of(&self, page: &gtk::Widget) -> Option<Rc<panel::PanelState>> {
        self.tabs
            .borrow()
            .iter()
            .find(|t| t.page == *page)
            .map(|t| Rc::clone(&t.panel_st))
    }

    /// **不询问**直接关掉指定页。
    ///
    /// 用于"已经问过了"的路径：用户选了「保存并关闭」，保存完成后再关——
    /// 这时不能再问一遍。
    pub fn close_page_forced(&self, page: &gtk::Widget) -> bool {
        let mut tabs = self.tabs.borrow_mut();
        let Some(idx) = tabs.iter().position(|t| t.page == *page) else {
            return false;
        };
        // ⚠️ **阶段 147：关连接页前把布局存下来**（下次连上还原成一样的格子）。
        //
        // ⚠️ **为什么在这里存**：节流存盘是**定时器** ⇒ 关窗时那个定时器
        //    可能还没到 ⇒ 布局就丢了 ⇒ 关之前**同步写一次**。
        crate::layout::persist::save(
            &tabs[idx].panel_st.opts.session_key(),
            &tabs[idx].cell_tree.snapshot().to_json(),
        );
        let tab = tabs.remove(idx);
        // ⚠️ **阶段 178**：**不再**记「文件面板宽度」——文件面板住在
        //    **侧边栏**里 ⇒ 宽度由**侧边栏**那份记忆管（`sidebar_width`）。
        // 记住两侧文件列表的列宽（隐藏的列不记）
        for remote in [true, false] {
            let pane = tab.panel_st.pane(remote);
            let grab = |c: &gtk::TreeViewColumn| {
                c.is_visible().then(|| c.width()).filter(|w| *w >= 24)
            };
            crate::settings::set_col_widths(
                remote,
                crate::settings::ColWidths {
                    size: grab(&pane.col_size),
                    perm: pane.col_perm.as_ref().and_then(|c| grab(c)),
                    mtime: grab(&pane.col_mtime),
                },
            );
        }
        panel::shutdown(&tab.panel_st); // 取消传输、销毁队列/转发/数据库窗、停 worker
        // 面板退出前摘日志定时器：它闭包抓着 TermPane，不摘会把终端钉住不放
        let leaves = tab.all_leaves();
        for p in leaves {
            p.shutdown();
        }
        drop(tabs);
        let num = self.notebook.page_num(page).unwrap_or(0);
        self.notebook.remove_page(Some(num));
        // 全部关闭：恢复欢迎页（空状态）
        if self.tabs.borrow().is_empty() {
            let label = gtk::Label::new(Some(tr("欢迎")));
            self.notebook
                .insert_page(&welcome_page(), Some(&label), Some(0));
            self.welcome_attached.set(true);
        }
        // ⚠️ **侧边栏的「文件」页也得跟着清**（2026-11-27 用户报的真 bug）：
        //   关掉**最后一条**连接 ⇒ 笔记本被清空 ⇒ GTK **不发** `switch-page`
        //   ⇒ 钩子里的同步不会跑 ⇒ 侧边栏会**留着那条已关闭连接的面板**
        //   （面板的 worker 都已经停了 ⇒ 用户看到的是一个死面板）。
        //   ⇒ 这里**无条件**再同步一次：还有连接 ⇒ 挂当前那条；
        //   一条都没了 ⇒ 槽位回到占位（「还没有连接」）。
        self.sync_sidebar_files();
        // 终端 ssh 子进程随 PTY 关闭退出（与 C 版一致）
        self.sync_broadcast();
        self.notify_pages();
        true
    }

    /// 关闭当前业务标签（欢迎页/无标签时不动）。
    pub fn close_current(&self) -> bool {
        let Some(cur) = self.notebook.current_page() else { return false };
        let Some(page) = self.notebook.nth_page(Some(cur)) else { return false };
        self.close_page(&page)
    }

    /// 切分当前标签的**活动面板**（stacked=true 上下，false 左右）。
    pub fn split_current(&self, stacked: bool) {
        let Some(i) = self.current_index() else { return };
        self.split_index(i, stacked);
    }

    /// 分屏 = 给活动面板再开一个**独立终端**（各自一条 SSH 连接）。
    /// 每个面板都能再分（2×2、三栏都行）；不做输入/显示同步，
    /// 要同步按键用广播（3.2）。
    fn split_index(&self, i: usize, stacked: bool) {
        let (opts, target, active, page, sub_id) = {
            let tabs = self.tabs.borrow();
            let Some(t) = tabs.get(i) else { return };
            let target = t
                .active
                .borrow()
                .clone()
                .unwrap_or_else(|| t.term_pane.clone());
            // ⚠️ 阶段 37：**找它属于哪个终端子页签**，后面就在那棵布局树上
            // 分屏。之前这里只有 Tab 级的一棵树，额外终端子页签的面板不在
            // 任何树里 → 守卫直接拦下 → 点了「左右分屏」看着毫无反应。
            let Some(sub_id) = t.sub_id_of_pane(&target) else {
                return;
            };
            (
                t.panel_st.opts.clone(),
                target,
                Rc::clone(&t.active),
                t.page.clone(),
                sub_id,
            )
        };

        let second = TermPane::new(&opts);
        self.wire_pane(&second, &page, &active);
        term::attach_split_menu(&second, &page);
        self.attach_term_drop(&page, &second);

        let paned = gtk::Paned::new(if stacked {
            gtk::Orientation::Vertical
        } else {
            gtk::Orientation::Horizontal
        });
        paned.set_hexpand(true);
        paned.set_vexpand(true);

        // 新容器塞进目标面板原来的位置（父容器可能是页面 Paned，
        // 也可能是上一层的分屏 Paned）
        let pw: gtk::Widget = target.widget().clone();
        let Some(parent) = pw.parent().and_downcast::<gtk::Paned>() else {
            return;
        };
        if parent.start_child().as_ref() == Some(&pw) {
            parent.set_start_child(Some(&paned));
        } else if parent.end_child().as_ref() == Some(&pw) {
            parent.set_end_child(Some(&paned));
        } else {
            return;
        }
        paned.set_start_child(Some(target.widget()));
        paned.set_end_child(Some(second.widget()));
        paned.show();

        {
            let tabs = self.tabs.borrow();
            let Some(t) = tabs.get(i) else { return };
            // 记到**它自己那棵**布局树上（阶段 37）
            {
                let mut layouts = t.layouts.borrow_mut();
                if let Some((_, l)) = layouts.iter_mut().find(|(id, _)| *id == sub_id) {
                    split_in_tree(l, &target, &paned, second.clone(), stacked);
                }
            }
            *t.active.borrow_mut() = Some(second.clone());
        }
        // 分隔线摆中间（等尺寸算出来再摆）
        let p2 = paned.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(30), move || {
            let len = if stacked { p2.height() } else { p2.width() };
            if len > 0 {
                p2.set_position(len / 2);
            }
        });
        self.sync_broadcast();
        self.refresh_pane_highlight(&page);
        second.terminal().grab_focus();
    }

    /// 关闭当前活动面板（只剩一个面板时不动）。
    pub fn close_pane_current(&self) -> bool {
        let Some(i) = self.current_index() else {
            return false;
        };
        self.close_pane_index(i, None)
    }

    /// 关闭指定面板（右键哪块关哪块）。
    pub fn close_pane(&self, page: &gtk::Widget, pane: &TermPane) -> bool {
        let Some(i) = self.index_of(page) else {
            return false;
        };
        self.close_pane_index(i, Some(pane.clone()))
    }

    /// 「关闭当前终端」——右键哪块关哪块。
    ///
    /// **三种目标**（阶段 37）：
    /// 1. **分屏中**（那一页有 2 块以上）→ 关掉**这一半**，兄弟顶上来；
    /// 2. **只剩一块** → 这个终端就是整个子页签 → **关掉那个子页签**
    ///    （跟子页签上的 × 一个意思）；
    /// 3. 目标是**额外终端子页签**里的面板 → 关掉那个额外子页签。
    ///
    /// ⚠️ 阶段 37 之前 `count() <= 1` 直接 `return false`：用户点「关闭当前
    /// 终端」看着就是"没反应"（顶栏那个「关闭当前终端」也是同一条路）。
    fn close_pane_index(&self, i: usize, target: Option<TermPane>) -> bool {
        let mut tabs = self.tabs.borrow_mut();
        let Some(t) = tabs.get_mut(i) else { return false };
        let target = target
            .or_else(|| t.active.borrow().clone())
            .unwrap_or_else(|| t.term_pane.clone());

        // 目标属于哪个终端子页签？
        //   在布局树里 → 它是那个子页签的面板（含它分屏出来的副面板）
        //   不在       → 额外终端子页签（`term_pages` 里那条）
        let (sub_id, in_tree) = match t.sub_id_of_pane(&target) {
            Some(id) => (id, true),
            None => match t
                .term_pages
                .borrow()
                .iter()
                .find(|(_, p)| same_pane(p, &target))
            {
                Some((id, _)) => (*id, false),
                None => return false,
            },
        };

        // ② 只剩一块 / ③ 额外终端子页签 → **关掉那个终端子页签**
        if !(in_tree && t.leaves_of(sub_id).len() > 1) {
            // ⚠️ **找那一页现在待的那一格**（阶段 151）：页签可以被拖到
            //   别的格子 ⇒ 在旧容器里关 = **关不掉**（用户看着没反应）。
            let sub = t.sub_of_page(sub_id).or_else(|| t.panel_st.sub_tabs());
            // ⚠️ 必须先放掉 tabs 的借用：`close_page` 会触发子页签的关闭钩子，
            // 钩子回头要 `self.tabs.borrow_mut()`——还持着就是双重借用 panic。
            drop(tabs);
            let Some(sub) = sub else {
                return false;
            };
            // 先停会话再关页签：页签一关，控件就没了
            target.shutdown();
            return sub.close_page(sub_id);
        }

        // ① 分屏中 → 拆掉这一半，兄弟顶上来
        let taken = {
            let mut layouts = t.layouts.borrow_mut();
            let l = match layouts.iter_mut().find(|(id, _)| *id == sub_id) {
                Some((_, l)) => l,
                None => return false,
            };
            take_sibling(l, &target)
        };
        let Some((paned, sibling, target_is_a, first)) = taken else {
            return false;
        };

        // 兄弟先摘出来，再把旧容器从父容器里换成兄弟
        if target_is_a {
            paned.set_end_child(None::<&gtk::Widget>);
        } else {
            paned.set_start_child(None::<&gtk::Widget>);
        }
        let pw: gtk::Widget = paned.clone().upcast();
        if let Some(parent) = pw.parent().and_downcast::<gtk::Paned>() {
            if parent.start_child().as_ref() == Some(&pw) {
                parent.set_start_child(Some(&sibling));
            } else {
                parent.set_end_child(Some(&sibling));
            }
        } else {
            // ⚠️ 阶段 108：**终端列**是竖向的（终端列 = 竖 Paned，编辑区在
            // 它下面）⇒ 兄弟要塞回「终端容器」里，不能直接塞 `t.paned`
            // （那会把编辑区顶掉）。
            put_back_terminal(&t.paned, &sibling);
        }
        // 关掉的那半边的控件
        if target_is_a {
            paned.set_start_child(None::<&gtk::Widget>);
        } else {
            paned.set_end_child(None::<&gtk::Widget>);
        }
        target.shutdown();

        // 关掉的是主终端时，顺延到剩下的第一个面板
        let first = first.or_else(|| t.leaves_of(sub_id).first().cloned());
        if let Some(first) = first {
            if same_pane(&t.term_pane, &target) {
                t.term_pane = first.clone();
                t.term = first.terminal().clone();
                let lbl = t.label.clone();
                first.set_title_callback(move |s| lbl.set_text(s));
                crate::panel::set_term(&t.panel_st, &first.terminal());
                crate::panel::set_term_spawn(&t.panel_st, first.spawn_time());
            }
            *t.active.borrow_mut() = Some(first);
        }
        let page = t.page.clone();
        drop(tabs);
        self.sync_broadcast();
        self.refresh_pane_highlight(&page);
        true
    }

    /// 当前标签是不是分屏状态。
    ///
    /// 阶段 37：布局树按子页签分组，所以要看**活动面板所在那一页**是不是
    /// 分着的——另一个终端子页签分着屏，不该影响这里。
    pub fn current_is_split(&self) -> bool {
        let Some(i) = self.current_index() else {
            return false;
        };
        let tabs = self.tabs.borrow();
        let Some(t) = tabs.get(i) else {
            return false;
        };
        let active = t.active.borrow().clone();
        let Some(active) = active else {
            return false;
        };
        match t.sub_id_of_pane(&active) {
            Some(id) => t.leaves_of(id).len() > 1,
            None => false,
        }
    }

    /// 其它已连接 SFTP 的标签（跨服务器传输的目标候选）。
    pub fn remote_targets(
        &self,
        exclude: &Rc<panel::PanelState>,
    ) -> Vec<crate::panel::relayui::RemoteTarget> {
        self.tabs
            .borrow()
            .iter()
            .filter(|t| t.panel_st.conn_ok.get() && !Rc::ptr_eq(&t.panel_st, exclude))
            .map(|t| crate::panel::relayui::RemoteTarget {
                label: format!("{} — {}@{}:{}",
                    t.label.text(),
                    t.panel_st.opts.user,
                    t.panel_st.opts.host,
                    t.panel_st.opts.port
                ),
                st: Rc::clone(&t.panel_st),
                cwd: t.panel_st.remote_cwd.borrow().clone(),
            })
            .collect()
    }

    pub fn current_index(&self) -> Option<usize> {
        let cur = self.notebook.current_page()? as usize;
        // 有欢迎页时页码比 tabs 索引大 1
        let off = if self.welcome_attached.get() { 1 } else { 0 };
        let idx = cur.checked_sub(off)?;
        if idx < self.tabs.borrow().len() {
            Some(idx)
        } else {
            None
        }
    }

    pub fn is_empty(&self) -> bool {
        self.tabs.borrow().is_empty()
    }

    /// 当前业务标签的标题（欢迎页/无标签 → None）。
    pub fn current_title(&self) -> Option<String> {
        let cur = self.notebook.current_page()?;
        let page = self.notebook.nth_page(Some(cur))?;
        self.tabs
            .borrow()
            .iter()
            .find(|t| t.page == page)
            .map(|t| t.label.text().to_string())
    }

    /// 当前业务标签的页控件（欢迎页 None）。菜单里的分屏/日志要按页操作。
    pub fn current_page_widget(&self) -> Option<gtk::Widget> {
        let cur = self.notebook.current_page()?;
        self.notebook.nth_page(Some(cur))
    }

    /// **按会话名**找到某个连接页的页面控件（冒烟用）。
    ///
    /// ⚠️ **为什么需要**：冒烟要**切回**某一条连接 ⇒ 得先拿到它的页面
    ///   控件 ⇒ 而 GTK4 的 `switch-page` 信号里给的正是**页面控件**
    ///   ⇒ 切页与认连接都用同一个"页面控件"口径 ⇒ 不会错位。
    pub fn page_widget_of_session(&self, session_name: &str) -> Option<gtk::Widget> {
        self.tabs
            .borrow()
            .iter()
            .find(|t| {
                t.panel_st.opts.session_name.as_deref() == Some(session_name)
                    || t.panel_st.opts.title.as_deref() == Some(session_name)
            })
            .map(|t| t.page.clone())
    }

    /// **切到某个连接页**（冒烟用）。
    pub fn switch_to_page(&self, page: &gtk::Widget) {
        if let Some(n) = self.notebook.page_num(page) {
            self.notebook.set_current_page(Some(n));
        }
    }

    /// 当前业务标签的面板状态（欢迎页 None）。
    /// 菜单栏里的会话级动作（端口转发 / 会话选项）按它解析作用对象。
    pub fn current_panel_state(&self) -> Option<Rc<panel::PanelState>> {
        let page = self.current_page_widget()?;
        self.tabs
            .borrow()
            .iter()
            .find(|t| t.page == page)
            .map(|t| Rc::clone(&t.panel_st))
    }

    /// 这个窗口里所有已打开会话的 `(会话键, 面板状态)`。
    ///
    /// 两棵树用它判断"这条连接是不是正连着"（阶段 57）。
    pub fn sessions(&self) -> Vec<(String, Rc<panel::PanelState>)> {
        self.tabs
            .borrow()
            .iter()
            .map(|t| {
                (
                    crate::backend::dbstore::session_key(&t.panel_st.opts),
                    Rc::clone(&t.panel_st),
                )
            })
            .collect()
    }

    /// 某个连接页的**格子树**（阶段 146/147：面板怎么组合的都在里面）。
    pub fn cell_tree_for(&self, page: &gtk::Widget) -> Option<Rc<crate::layout::tree::CellTree>> {
        let tabs = self.tabs.borrow();
        tabs.iter()
            .find(|t| t.page == *page)
            .map(|t| t.cell_tree.clone())
    }

    /// 指定标签页的面板状态（标签右键菜单用：对着哪个标签操作就是哪一份）。
    pub fn panel_state_for(&self, page: &gtk::Widget) -> Option<Rc<panel::PanelState>> {
        self.tabs
            .borrow()
            .iter()
            .find(|t| t.page == *page)
            .map(|t| Rc::clone(&t.panel_st))
    }

    /// 按**会话键**找面板状态（`dbstore::session_key` 那套键）。
    ///
    /// **为什么需要**：用户在连接管理器 / 会话树里建了一条数据库连接，
    /// 可真正连库的是**某个标签页**里的工作台——两边得按会话键对上，
    /// 才能把"当场输入的密码"放进**那个会话**的口袋里。
    pub fn panel_state_by_session_key(&self, key: &str) -> Option<Rc<panel::PanelState>> {
        self.tabs
            .borrow()
            .iter()
            .find(|t| crate::backend::dbstore::session_key(&t.panel_st.opts) == key)
            .map(|t| Rc::clone(&t.panel_st))
    }

    /// 按会话键找面板状态（**不切标签页**）。
    ///
    /// 「启用/停用转发」这种操作不该把用户拽到别的标签页去。
    pub fn find_session(&self, key: &str) -> Option<Rc<panel::PanelState>> {
        let tabs = self.tabs.borrow();
        tabs.iter()
            .find(|t| crate::backend::dbstore::session_key(&t.panel_st.opts) == key)
            .map(|t| Rc::clone(&t.panel_st))
    }

    /// 找到已打开的**同一会话**的标签并切过去，返回它的面板状态。
    ///
    /// 侧边栏的会话树上有"数据库连接"子节点（阶段 10），双击它要打开
    /// 数据库窗口——而数据库通道是复用这条 SSH 连接的，所以得先找到这条
    /// 会话对应的标签（已经开着就切过去，别重复开一个）。
    pub fn activate_session(&self, key: &str) -> Option<Rc<panel::PanelState>> {
        let found = {
            let tabs = self.tabs.borrow();
            tabs.iter()
                .find(|t| crate::backend::dbstore::session_key(&t.panel_st.opts) == key)
                .map(|t| (t.page.clone(), Rc::clone(&t.panel_st)))
        };
        let (page, st) = found?;
        if let Some(n) = self.notebook.page_num(&page) {
            self.notebook.set_current_page(Some(n));
        }
        Some(st)
    }

    /// 当前标签的终端（欢迎页无终端）。
    pub fn current_terminal(&self) -> Option<crate::termview::TermView> {
        let cur = self.notebook.current_page()?;
        let page = self.notebook.nth_page(Some(cur))?;
        let tabs = self.tabs.borrow();
        let t = tabs.iter().find(|t| t.page == page)?;
        // 搜索/复制/粘贴作用在**活动面板**上，而不是固定第一个
        match t.active.borrow().clone() {
            Some(p) => Some(p.terminal().clone()),
            None => Some(t.term.clone()),
        }
    }

    /// 给面板挂焦点回调：聚焦时更新活动面板并刷新高亮。
    /// 给一个终端挂上「**拖文件进来 = 上传到当前远程目录**」。
    ///
    /// 挂之前先从 `tabs` 里找出这个标签的面板状态——终端本身不知道
    /// 自己属于哪个标签。
    fn attach_term_drop(&self, page: &gtk::Widget, pane: &TermPane) {
        let st = {
            let tabs = self.tabs.borrow();
            tabs.iter()
                .find(|t| t.page == *page)
                .map(|t| t.panel_st.clone())
        };
        if let Some(st) = st {
            panel::enable_drop_upload(&st, pane.terminal());
        }
    }

    fn wire_pane(
        &self,
        pane: &TermPane,
        page: &gtk::Widget,
        active: &Rc<RefCell<Option<TermPane>>>,
    ) {
        let p = pane.clone();
        let pg = page.clone();
        let act = Rc::clone(active);
        pane.set_focus_callback(move || {
            *act.borrow_mut() = Some(p.clone());
            if let Some(t) = TABS.with(|w| w.borrow().clone()) {
                t.mark_active(&pg, &p);
            }
        });
    }

    fn mark_active(&self, page: &gtk::Widget, pane: &TermPane) {
        let tabs = self.tabs.borrow();
        let Some(t) = tabs.iter().find(|t| t.page == *page) else {
            return;
        };
        *t.active.borrow_mut() = Some(pane.clone());
        // 高亮只看**活动面板所在那一页**（阶段 37：布局树按子页签分组，
        // 另一个终端页签分着屏，不该给这边也描边）。
        let leaves = match t.sub_id_of_pane(pane) {
            Some(id) => t.leaves_of(id),
            None => vec![pane.clone()],
        };
        let multi = leaves.len() > 1;
        for p in leaves {
            if multi && same_pane(&p, pane) {
                p.widget().add_css_class("pp-pane-active");
            } else {
                p.widget().remove_css_class("pp-pane-active");
            }
        }
    }

    /// 分屏数量变化后重刷高亮（只有一块面板时不描边）。
    fn refresh_pane_highlight(&self, page: &gtk::Widget) {
        let (active, leaves) = {
            let tabs = self.tabs.borrow();
            let Some(t) = tabs.iter().find(|t| t.page == *page) else {
                return;
            };
            let active = t.active.borrow().clone();
            // 同样只看活动面板所在那一页
            let leaves = match active.as_ref().and_then(|a| t.sub_id_of_pane(a)) {
                Some(id) => t.leaves_of(id),
                None => Vec::new(),
            };
            (active, leaves)
        };
        let multi = leaves.len() > 1;
        for p in leaves {
            let on = multi && active.as_ref().map(|a| same_pane(&p, a)).unwrap_or(false);
            if on {
                p.widget().add_css_class("pp-pane-active");
            } else {
                p.widget().remove_css_class("pp-pane-active");
            }
        }
    }

    /* ---- 输入广播（3.2） ---- */

    /// 当前所有终端面板（每标签的主 pane + 分屏副 pane + 额外终端页签），扁平化。
    fn panes(&self) -> Vec<TermPane> {
        let mut out = Vec::new();
        {
            let tabs = self.tabs.borrow();
            for t in tabs.iter() {
                // 布局树已经覆盖全部终端子页签（主终端 + 额外页签 + 各自的
                // 分屏副面板），不用再单独遍历 `term_pages`（那样会重复一遍）。
                out.extend(t.all_leaves());
            }
        }
        out
    }

    /// 能收到 `src` 按键的面板：除 `src` 自己之外的所有 pane。
    /// （分屏的两个 pane 现在是各自独立的会话，所以都该收到。）
    fn broadcast_targets(&self, src: &Rc<term::TermInner>) -> Vec<TermPane> {
        self.panes()
            .into_iter()
            .filter(|p| !Rc::ptr_eq(p.handle(), src))
            .collect()
    }

    /// 把一次按键广播给所有目标面板。
    fn broadcast_from(&self, src: &Rc<term::TermInner>, bytes: &[u8]) {
        for p in self.broadcast_targets(src) {
            p.feed_keys(bytes);
        }
    }

    /// 把全局广播状态铺到每个面板：装/卸钩子，刷新指示条与菜单勾选。
    /// 开标签、关标签、合并/切分分屏后都要调一次。
    pub(crate) fn sync_broadcast(&self) {
        let on = self.broadcast.get();
        for p in self.panes() {
            if on {
                p.set_broadcast_hook(Some(Box::new(move |src, bytes| {
                    // 走全局单例反查，避免闭包捕获 Rc<Tabs> 与面板成环
                    if let Some(t) = TABS.with(|w| w.borrow().clone()) {
                        t.broadcast_from(src, bytes);
                    }
                })));
            } else {
                p.set_broadcast_hook(None);
            }
            let n = self.broadcast_targets(p.handle()).len();
            p.sync_broadcast_ui(on, n);
        }
    }

    pub fn broadcast_on(&self) -> bool {
        self.broadcast.get()
    }

    /// 当前标签的**主**终端面板（分屏时取主面板；菜单项针对主终端）。
    fn current_term_pane(&self) -> Option<TermPane> {
        let page = self.current_page_widget()?;
        let i = self.index_of(&page)?;
        Some(self.tabs.borrow()[i].term_pane.clone())
    }

    /// 主终端是否在记日志（阶段 74：菜单开关项的勾选状态）。
    pub fn logging_on(&self) -> bool {
        self.current_term_pane()
            .map(|p| p.log_path().is_some())
            .unwrap_or(false)
    }

    /// 主终端是否在录制（阶段 74：菜单开关项的勾选状态）。
    pub fn recording_on(&self) -> bool {
        self.current_term_pane().map(|p| p.is_recording()).unwrap_or(false)
    }

    pub fn set_broadcast(&self, on: bool) {
        if self.broadcast.get() == on {
            return;
        }
        self.broadcast.set(on);
        self.sync_broadcast();
    }

    pub fn toggle_broadcast(&self) {
        self.set_broadcast(!self.broadcast.get());
    }

    /* ---- 终端日志（3.4） ---- */

    /// 切换主终端的日志开关（分屏的副终端有它自己的右键开关）。
    pub fn toggle_logging(&self, page: &gtk::Widget) {
        let Some(i) = self.index_of(page) else { return };
        let pane = self.tabs.borrow()[i].term_pane.clone();
        match pane.toggle_log() {
            Ok(_) => self.sync_log_ui(),
            Err(e) => {
                panel::dialogs::show_error(self.tabs.borrow()[i].panel_st.topwin().as_ref(), tr("无法记录日志"), &e);
                pane.sync_log_ui(); // 保持未勾选
            }
        }
    }

    pub fn stop_logging(&self, page: &gtk::Widget) {
        let Some(i) = self.index_of(page) else { return };
        let pane = self.tabs.borrow()[i].term_pane.clone();
        pane.stop_log();
        self.sync_log_ui();
    }

    fn sync_log_ui(&self) {
        for p in self.panes() {
            p.sync_log_ui();
        }
    }

    /* ---- 会话录制（6.1） ---- */

    /// 切换主终端的录制开关（分屏的副终端有它自己的右键开关）。
    pub fn toggle_recording(&self, page: &gtk::Widget) {
        let Some(i) = self.index_of(page) else {
            return;
        };
        let pane = self.tabs.borrow()[i].term_pane.clone();
        match pane.toggle_recording() {
            Ok(_) => self.sync_rec_ui(),
            Err(e) => {
                panel::dialogs::show_error(
                    self.tabs.borrow()[i].panel_st.topwin().as_ref(),
                    tr("无法开始录制"),
                    &e,
                );
                pane.sync_rec_ui(); // 保持未勾选
            }
        }
    }

    pub fn stop_recording(&self, page: &gtk::Widget) {
        let Some(i) = self.index_of(page) else {
            return;
        };
        let pane = self.tabs.borrow()[i].term_pane.clone();
        pane.stop_recording();
        self.sync_rec_ui();
    }

    fn sync_rec_ui(&self) {
        for p in self.panes() {
            p.sync_rec_ui();
        }
    }

    /// 主题切换后重刷主题相关的状态色（面板状态点 / 队列失败色）。
    fn refresh_theme_colors(&self) {
        let sts: Vec<Rc<panel::PanelState>> = self
            .tabs
            .borrow()
            .iter()
            .map(|t| Rc::clone(&t.panel_st))
            .collect();
        for st in sts {
            panel::reapply_status(&st);
            panel::queue::flush(&st);
            // 内置查看/编辑器的语法高亮颜色是写死在 tag 上的，得重画
            panel::fileedit::refresh_theme_colors(&st);
            // 数据库窗口的 SQL 编辑器同理
            panel::dbui::refresh_theme_colors(&st);
            // ⚠️ **容器工作台**：日志**时间戳的淡色**（阶段 203）＋ 端口**映射
            //   的蓝**（阶段 204）都是**写死在 tag / markup 里的字面色** ⇒
            //   切主题要重设（不然界面上还是旧颜色）。
            panel::dockerui::refresh_theme_colors(&st);
        }
    }

    /// 换终端配色方案（4.1）：所有已开的面板立即生效，不用重连。
    pub fn sync_term_palettes(&self) {
        for p in self.panes() {
            p.apply_palette();
        }
    }

    /// 换终端字体（字体名 / 字号）：所有已开的面板**立即生效**。
    ///
    /// ⚠️ 与配色同理：用户在首选项改字号时**正在看的终端**就该变，
    /// 不该要求「重开终端才生效」（用户 2026-11-09：「字体设置和字号修改后
    /// 应该实时生效，这样用户可以马上在终端上看出改变的效果」）。
    pub fn sync_term_fonts(&self) {
        for p in self.panes() {
            p.apply_font();
        }
    }
}

/// 欢迎页（空状态）：图标 + 定位 + 主操作 + 快捷键速查。
///
/// 原来只有三行居中文字，看着像"页面没加载完"；这里给一个明确的主行动
/// （新建连接）和一个次行动（快捷键），并把常用键位做成两列速查表。
/// 欢迎页内容列的**最小宽**（阶段 175 / UI-09）。
///
/// ⚠️ **为什么是「最小宽」而不是「最大宽」**：GTK4 没有可靠的 max-width
///   （`ScrolledWindow.max-content-width` 实测不生效）⇒ 上限只能靠
///   「每一块内容自己的宽度上限」⇒ 这里给的是**下限**：窄面板里内容
///   不至于塌成一团字。
const WELCOME_MIN_W: i32 = 560;
/// 欢迎页内容列的**上边距**（阶段 175 / UI-09）。
///
/// ⚠️ 阶段 175 这里是"靠上对齐 ＋ 固定边距"（当时要的是"重心稳定"）；
///   2026-11-27 用户改成**垂直居中**（"上面太挤，下面太空"）⇒ 边距只剩
///   "内容比视口高时顶上的留白"这一个作用（见 `welcome_page`）。
const WELCOME_TOP_MARGIN: i32 = crate::theme::space::XL;

/// 最近连接卡片的**列数**（纯函数，不碰 GTK ⇒ 有单测）。
///
/// ⚠️ **为什么要有它**（用户 2026-11-27：「当用户选择的显示的最近连接数量
///   不同，它应该要能自动调整」）：设置里能改「最近连接条数」
///   （3 / 5 / 10 / 20 / 不限）⇒ 欢迎页上卡片**行数**会变 ⇒ 列数也得
///   跟着变，否则末行要么空一大片、要么挤成一列。
///
/// **规则**：
/// - 0 条 ⇒ 0 列（不摆网格）；
/// - 1~3 条 ⇒ 各占一列（一行放得下）；
/// - 4 条 ⇒ 2×2（方阵）；
/// - 更多 ⇒ **三列**。
///
/// ⚠️ **为什么上限是 3 而不是 4**（2026-11-27 截图实测）：一张卡片要显示
///   完整的 `user@host:port`（≈250px）⇒ 4 列要 **≈1000px**；用户窗口的
///   内容区只有 **≈800px**（1225 宽的窗口 − 425 宽的侧边栏）⇒ 4 列会被
///   GTK 压扁 ⇒ 地址截成「root@182.92.244.1…」（**信息丢了**）。
///   3 列（≈750px）才放得下 ⇒ 地址完整。
///   ⇒ 末行不满时**居中**（见 `welcome_page`）⇒ 不会孤零零挂一张。
pub fn welcome_grid_cols(n: usize) -> i32 {
    match n {
        0 => 0,
        1..=3 => n as i32,
        4 => 2,
        _ => 3,
    }
}

pub fn welcome_page() -> gtk::Widget {
    let box_ = gtk::Box::new(gtk::Orientation::Vertical, 0);
    // ⚠️ **阶段 175 / UI-09（治 P2-1）**：内容列的**宽度上限**与**垂直节奏**。
    //
    // ⚠️ **GTK4 没有可靠的「最大宽度」**（实测，`tools` 里那轮探针）：
    //   `ScrolledWindow.max-content-width` **不生效**（内容自然宽 1600 时
    //   实测仍分到 1600；`propagate-natural-width` 与策略组合都一样）⇒
    //   只能靠「**最小宽 ＋ 内容自身的自然宽上限**」⇒
    //   - 下面每一块的内容宽度都**有上限**（能力块 176×3＋间距、最近连接
    //     三列网格、卡片文字 `max_width_chars` 封顶）⇒ 内容列**不会无限拉大**；
    //   - 再给内容列一个**最小宽**（窄面板里不至于塌成一团字）。
    box_.set_halign(gtk::Align::Center);
    box_.set_hexpand(false);
    box_.set_size_request(WELCOME_MIN_W, -1);
    // ⚠️ **垂直居中**（2026-11-27 用户报：「这界面，上面太挤，下面太空」）：
    //   原来 `valign=Start` ＋ 固定上边距 ⇒ 内容全堆在顶部，窗口一高
    //   下面就是一大片空白（用户截图：1225×860 的窗口里，内容只占上面
    //   380px，下面 480px 全空 ⇒ 看着像"倒出来的一半"）。
    //   ⇒ 改成**居中** ⇒ 上下留白均衡，页面像个"开始页"。
    //
    // ⚠️ **实测（GTK4 探针，2026-11-27）**：
    //   - ScrolledWindow 的**直接子控件**由 Viewport 按 valign 摆 ⇒
    //     `Center` 生效（860 高的视口、42 高的内容 ⇒ y=409，正好居中）；
    //   - ⚠️ **外面再套一层 GtkBox 就不生效**（GtkBox 不看子控件的 valign
    //     ⇒ 实测 y=0）⇒ 内容列必须**直接**挂在 ScrolledWindow 下；
    //   - 内容比视口高时**仍然能滚**（实测 upper=840 / page_size=400）
    //     ⇒ 矮窗口里不会丢内容。
    //
    // ⚠️ **这推翻了阶段 175 的「重心稳定」**（那时是 `valign=Start`）：
    //   审核要的是"窗口多高内容都停在同一处"，用户 2026-11-27 明确说
    //   那样看着"上面太挤、下面太空" ⇒ **以用户为准** ⇒ 守门断言也改了
    //   （见 `examples/welcome_semantics_smoke.rs`）。
    box_.set_valign(gtk::Align::Center);
    box_.set_margin_top(WELCOME_TOP_MARGIN);

    // ⚠️ 阶段 80（审计 P2-9）：原来这儿摆着 **88px 大图标 + 一行大字
    // 「PuTTYPlus」**——可品牌在**顶栏**和**标签页**已经各出现一次，
    // 三处重复；用户第一眼看到的是"应用名"，不是"能干什么"。
    // ⇒ 去掉图标与大标题，只留一句定位 + 「最近连接 / 新建连接」两块。
    //
    // 阶段 91：定位句**提成标题**（正常色、稍大），下面加一句"下一步干什么"
    // 的副标题 ⇒ 一眼知道这是干什么的、也知道自己该点哪儿。
    let recents = crate::recent::load();

    // ---- 能力区（阶段 175 / UI-09：明确是**说明**，不是入口）----
    //
    // ⚠️ **原来这三张是 `.pp-card`**（有底色 ＋ 边框）⇒ 一看着就是能点的
    //   ⇒ 用户点了没反应 ⇒ 审核 P2-1：「能力区要么明确是说明，要么成为
    //   真实动作；不能『看起来能点但点不了』」。
    // ⇒ 改成 **`.pp-cap`**（**没有底色、没有边框、没有 hover**）＋ 上面加
    //   一行小标题「这个应用能干什么」⇒ 一眼看出这是**说明**。
    // ⚠️ **不新增第二套「新建连接」流程**（用户 2026-11-02 的硬决定）：
    //   入口仍然只有侧栏那一个 ⇒ 能力区只负责说明。
    let caps: [(&str, &str, &str); 3] = [
        ("utilities-terminal-symbolic", tr("SSH 终端"), tr("远程命令行与分屏")),
        ("folder-remote-symbolic", tr("SFTP 文件"), tr("上传下载与编辑")),
        ("drive-harddisk-symbolic", tr("数据库工作台"), tr("查询与导入导出")),
    ];
    let cap_head = gtk::Label::new(Some(tr("这个应用能干什么")));
    cap_head.add_css_class("pp-section");
    cap_head.set_halign(gtk::Align::Center);
    box_.append(&cap_head);
    let caps_row = gtk::Box::new(gtk::Orientation::Horizontal, crate::theme::space::XL);
    caps_row.set_halign(gtk::Align::Center);
    // ⚠️ **垂直节奏放宽**（2026-11-27 用户报「上面太挤」）：
    //   各块之间的间距都比原来大一档 ⇒ 内容不再"堆"在一起。
    caps_row.set_margin_top(12);
    for (icon_name, name, desc) in caps {
        let tile = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        tile.add_css_class("pp-cap");
        // ⚠️ **三块等宽**（AGENTS.md 阶段 96 的教训：一排块宽窄不一
        //    = 参差的锯齿 = "看着丑"的主因）⇒ 统一给最小宽。
        tile.set_size_request(176, -1);
        let icon = gtk::Image::from_icon_name(icon_name);
        icon.set_pixel_size(24);
        icon.set_valign(gtk::Align::Center);
        icon.add_css_class("pp-cap-icon");
        tile.append(&icon);
        let texts = gtk::Box::new(gtk::Orientation::Vertical, 4);
        let nl = gtk::Label::new(Some(name));
        nl.set_xalign(0.0);
        nl.add_css_class("pp-cap-title");
        texts.append(&nl);
        let dl = gtk::Label::new(Some(desc));
        dl.set_xalign(0.0);
        dl.set_ellipsize(gtk::pango::EllipsizeMode::End);
        dl.add_css_class("pp-cap-sub");
        texts.append(&dl);
        tile.append(&texts);
        caps_row.append(&tile);
    }
    caps_row.set_margin_bottom(16);
    box_.append(&caps_row);

    let sub = gtk::Label::new(Some(if recents.is_empty() {
        tr("从左侧建一个连接就能开工")
    } else {
        tr("选一个最近连接就能开工")
    }));
    sub.add_css_class("dim-label");
    // 间距特例: 欢迎页垂直节奏——标题/说明/卡片三段之间要「一大口气」，
    // 刻度里最大的 XL(24) 不够，30 是看着挑的（改它等于重排欢迎页）。
    sub.set_margin_bottom(30); // 间距特例: 欢迎页垂直节奏（24 不够，改它=重排）
    box_.append(&sub);

    // ---- 最近连接：做成**卡片**（阶段 91）----
    //
    // ⚠️ **为什么不是一排只写名字的按钮**（用户 2026-11-01）：
    // 那样看着像"一列文字"，**看不出能点**——首次打开软件的人根本不知道
    // 那些名字是干什么的。卡片有边框、有图标、有 `user@host:port` 的副标题、
    // 右侧还有一个箭头 ⇒ 一眼知道是什么，也知道点它会发生什么。
    //
    // 侧栏里有「最近」，欢迎页原来没有 ⇒ 两处说法不一致（审计 P2-9）。
    // 同一份数据、同一套转换（`sidebar::opts_for_recent`）⇒ 两处一致。
    if !recents.is_empty() {
        let head = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        head.set_halign(gtk::Align::Center);
        let h = gtk::Label::new(Some(tr("最近连接")));
        h.add_css_class("pp-section");
        head.append(&h);
        let hint = gtk::Label::new(Some(tr("点一下就连接")));
        hint.add_css_class("dim-label");
        head.append(&hint);
        box_.append(&head);

        let grid = gtk::Grid::new();
        grid.set_column_spacing(12);
        grid.set_row_spacing(12);
        grid.set_halign(gtk::Align::Center);
        grid.set_margin_top(8);
        let entries = crate::connmgr::load_all();
        // ⚠️ **条数跟着设置走**（用户 2026-11-27：「当用户选择的显示的最近
        //   连接数量不同，它应该要能自动调整」）：
        //   原来这里写死 `.take(6)` ⇒ 用户把「最近连接条数」设成 10 / 20，
        //   欢迎页**还是只摆 6 张** ⇒ 页面看着空 ⇒ 等于设置没生效。
        //   `recent::load()` 已经按设置截断过了 ⇒ 这里直接**全摆**。
        //
        // ⚠️ **列数也跟着条数走**：条数变了，网格的形状也得变 ⇒ 末行才
        //   不会空一大片（规则见 `welcome_grid_cols`，有单测）。
        let cols = welcome_grid_cols(recents.len()).max(1) as usize;
        let n = recents.len();
        for (i, r) in recents.iter().enumerate() {
            let card = recent_card(r, &entries);
            let row = i / cols;
            let col_in_row = i % cols;
            // ⚠️ **末行不满 ⇒ 往中间挪**（2026-11-27）：10 条按 4 列摆
            //   ⇒ 末行只有 2 张 ⇒ 贴着左边看着像"缺了两张" ⇒ 把它挪到
            //   中间两列（列宽一致时就是正中间）。
            let k = (n - row * cols).min(cols);
            let offset = (cols - k) / 2;
            grid.attach(&card, (col_in_row + offset) as i32, row as i32, 1, 1);
        }
        box_.append(&grid);
    } else {
        // 没有最近记录：**不摆**「最近连接」块（摆个空块更没用，审计 P2-9），
        // 只留一句提示，让人知道「新建连接」在哪儿。
        let hint = gtk::Label::new(Some(tr("还没有连接记录 —— 从左侧建一个连接")));
        hint.add_css_class("dim-label");
        hint.set_margin_bottom(4);
        box_.append(&hint);
    }

    // ⚠️ **这里原来有一颗「新建连接」大按钮，现在删了**
    // （用户 2026-11-02：「欢迎页面不要有『新建连接』按钮了。
    // 和侧栏的连接管理器中的重复了。」）。
    //
    // 理由跟顶栏那个「＋」一样（阶段 92c）：**同一个入口出现两遍** ——
    // 侧栏标题栏的「＋」（统一的新建菜单）和侧栏自己的空态 CTA
    // （`emptystate::sidebar()`，一条连接都没有时摆「新建连接」）都管这事，
    // 欢迎页再摆一颗就是第三份 ⇒ 功能一点不丢，屏幕干净了。
    //
    // ⚠️ 顶栏的「＋」早就删了（阶段 92c），所以**欢迎页上能点到的入口
    // 就是侧栏那个「＋」** ⇒ 文案要跟着改，不能再让人去找一个不存在的
    // 按钮（上面两句提示已经改过）。

    // ---- 常用键位：**键帽化**（阶段 131）----
    //
    // ⚠️ 原来这里是一张**两列六行**的速查表，跟 F1 的快捷键一览**重复**
    // （审计 P2-9）⇒ 收成一行；美化·地基 2 批再升级成**键帽**（.pp-kbd）——
    // 键名有底有边框，一眼就知道"这是要按的键"，不用混在说明文字里认。
    let d = |k: &str| {
        crate::shortcuts::by_display(k)
            .map(|b| b.display.to_string())
            .unwrap_or_else(|| k.to_string())
    };
    let keys_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    keys_row.set_halign(gtk::Align::Center);
    // 间距特例: 欢迎页底部键帽行——离上方卡片要有明显的分组感，
    // 24 不够、48 太散，38 是看着挑的（同上，改它等于重排欢迎页）。
    keys_row.set_margin_top(38); // 间距特例: 欢迎页键帽行（24 不够、48 太散）
    let mk_kbd = |k: &str| {
        let l = gtk::Label::new(Some(k));
        l.add_css_class("pp-kbd");
        l
    };
    let mk_dim = |t: &str| {
        let l = gtk::Label::new(Some(t));
        l.add_css_class("dim-label");
        l
    };
    let mut first = true;
    for (k, what) in [
        (d("Ctrl+Shift+T"), tr("新建标签")),
        (d("Ctrl+F"), tr("查找")),
        (d("F1"), tr("全部快捷键")),
    ] {
        if !first {
            keys_row.append(&mk_dim("·"));
        }
        first = false;
        keys_row.append(&mk_kbd(&k));
        keys_row.append(&mk_dim(&what));
    }
    box_.append(&keys_row);

    // ⚠️ **套一层滚动容器**（阶段 175 / UI-09）：内容改成靠上以后，
    //   **窗口矮的时候下面会被裁掉**（快捷键那行看不见了）⇒ 套滚动容器，
    //   矮窗口里能滚，宽窗口里不出现滚动条。
    // ⚠️ 横向也用 Automatic：窄面板里内容比视口宽 ⇒ 出横向滚动条，
    //   **别把内容直接裁掉**。
    let scroll = gtk::ScrolledWindow::new();
    scroll.set_policy(gtk::PolicyType::Automatic, gtk::PolicyType::Automatic);
    scroll.set_vexpand(true);
    scroll.set_child(Some(&box_));
    scroll.upcast()
}

/// 欢迎页的**最近连接卡片**：图标 + 名字 + `user@host:port` + 右侧箭头。
///
/// ⚠️ **别加 `flat`**（AGENTS.md 记过）：Adwaita 的 `button.flat` 是
/// `background-color: transparent`，优先级比自定义类高 ⇒ 加了卡片的底色和
/// 边框就没了（看着像没卡片，只剩一行字）。
fn recent_card(r: &crate::recent::RecentConn, entries: &[crate::connmgr::ConnEntry]) -> gtk::Widget {
    let port = if r.port > 0 { r.port } else { 22 };
    let meta = format!("{}@{}:{}", r.user, r.host, port);

    let b = gtk::Button::new();
    b.add_css_class("pp-recent-card");
    b.set_tooltip_text(Some(&trf!("连到 {meta} —— 点一下就开", meta = meta)));

    let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let icon = gtk::Image::from_icon_name("network-server-symbolic");
    icon.set_pixel_size(20);
    icon.set_valign(gtk::Align::Center);
    row.append(&icon);

    let texts = gtk::Box::new(gtk::Orientation::Vertical, 4);
    let name = gtk::Label::new(Some(&r.label));
    name.set_xalign(0.0);
    name.add_css_class("pp-card-title");
    name.set_ellipsize(gtk::pango::EllipsizeMode::End);
    name.set_max_width_chars(20);
    texts.append(&name);
    let sub = gtk::Label::new(Some(&meta));
    sub.set_xalign(0.0);
    sub.add_css_class("pp-card-sub");
    sub.set_ellipsize(gtk::pango::EllipsizeMode::End);
    sub.set_max_width_chars(26);
    texts.append(&sub);
    row.append(&texts);

    // 右侧箭头：明确"点进去"（阶段 91）
    let arrow = gtk::Image::from_icon_name("go-next-symbolic");
    arrow.set_pixel_size(14);
    arrow.set_valign(gtk::Align::Center);
    arrow.add_css_class("pp-card-arrow");
    row.append(&arrow);

    b.set_child(Some(&row));

    let r2 = r.clone();
    let ents = entries.to_vec();
    b.connect_clicked(move |_| {
        let o = crate::sidebar::opts_for_recent(&r2, &ents);
        if let Some(t) = current_tabs() {
            t.open(&o);
        }
    });
    b.upcast()
}

/// 欢迎页「新建连接」：走连接管理器（选已有或新建）。
pub fn prompt_new() {
    if let Some(t) = TABS.with(|w| w.borrow().clone()) {
        TabsHandle(t).prompt_new();
    }
}

/// 弹连接管理器，选中后开新标签（取消则不打扰）。
/// 按标签页控件切分/合屏（菜单回调用；TermPane 不知道自己在哪个标签）。
pub fn split_page(page: &gtk::Widget, stacked: bool) {
    if let Some(t) = TABS.with(|w| w.borrow().clone()) {
        t.split_page(page, stacked);
    }
}

/// **拆分当前格子**（阶段 145：顶栏「视图」菜单）。
pub fn split_cell(page: &gtk::Widget, stacked: bool) {
    if let Some(t) = TABS.with(|w| w.borrow().clone()) {
        t.split_cell(page, stacked);
    }
}

/// **关闭当前格子**（阶段 145：顶栏「视图」菜单）。
pub fn close_cell(page: &gtk::Widget) {
    if let Some(t) = TABS.with(|w| w.borrow().clone()) {
        t.close_cell(page);
    }
}

/// 当前**有没有格子**可拆（阶段 145：菜单项据此置灰）。
pub fn has_cell() -> bool {
    current_page().is_some()
}

/// **把文件面板接回来**（阶段 146b：顶栏「视图」菜单）。
pub fn show_file_panel(page: &gtk::Widget) {
    if let Some(t) = TABS.with(|w| w.borrow().clone()) {
        t.show_file_panel(page);
    }
}

/// 文件面板现在**看不见**吗（菜单项据此置灰）。
///
/// ⚠️ **阶段 178 改了语义**：文件面板不再住在格子树里 ⇒ 它**一直都在**
///   （侧边栏的「文件」页签）⇒ 「看不见」现在指的是**侧边栏正显示着
///   「连接」页签**（用户要去那儿才看得见文件）。
pub fn file_panel_hidden() -> bool {
    let Some(t) = TABS.with(|w| w.borrow().clone()) else {
        return false;
    };
    t.sidebar_files_hidden()
}

/// 从指定面板分（右键菜单：右键哪块分哪块）。
pub fn split_pane(page: &gtk::Widget, pane: &TermPane, stacked: bool) {
    if let Some(t) = TABS.with(|w| w.borrow().clone()) {
        t.split_pane(page, pane, stacked);
    }
}

/// 关闭当前活动面板（"关闭当前终端"）。
pub fn close_pane_page(page: &gtk::Widget) {
    if let Some(t) = TABS.with(|w| w.borrow().clone()) {
        t.close_pane_current();
    }
}

/// 关闭指定面板（右键菜单：右键哪块关哪块）。
pub fn close_pane(page: &gtk::Widget, pane: &TermPane) {
    if let Some(t) = TABS.with(|w| w.borrow().clone()) {
        t.close_pane(page, pane);
    }
}

/// 某个连接页的**格子树**（阶段 146/147）。
pub fn cell_tree_for(page: &gtk::Widget) -> Option<Rc<crate::layout::tree::CellTree>> {
    TABS.with(|w| w.borrow().clone()).and_then(|t| t.cell_tree_for(page))
}

/// 指定标签页的面板状态（终端右键菜单用：对着哪个标签操作就是哪一份）。
pub fn panel_state_for(page: &gtk::Widget) -> Option<Rc<panel::PanelState>> {
    TABS.with(|w| w.borrow().clone()).and_then(|t| t.panel_state_for(page))
}

/// 会话树右键「重新连接终端」：标签还在就重连它，标签没了就重建一个。
pub fn reconnect_term_with_opts(opts: &ConnOptions) {
    if let Some(t) = TABS.with(|w| w.borrow().clone()) {
        t.reconnect_term_with_opts(opts);
    }
}

/// 广播总开关（右键菜单勾选框 / Alt+Shift+B / 指示条）。
pub fn set_broadcast(on: bool) {
    if let Some(t) = TABS.with(|w| w.borrow().clone()) {
        t.set_broadcast(on);
    }
}

pub fn broadcast_on() -> bool {
    TABS.with(|w| w.borrow().clone()).is_some_and(|t| t.broadcast_on())
}

/// 当前标签有没有终端（顶栏菜单里终端相关的项据此置灰，阶段 74）。
///
/// 欢迎页没有终端 ⇒ 「复制/粘贴/查找/分屏/关闭当前终端」这些点了没反应的
/// 项应该**灰掉**，而不是亮着让用户去试（审计 P1-13）。
pub fn has_terminal() -> bool {
    current_terminal().is_some()
}

/// 当前标签有没有会话（连接级动作据此置灰，阶段 74）。
pub fn has_session() -> bool {
    current_panel_state().is_some()
}

/// 当前有没有标签页（欢迎页没有 ⇒ 「关闭标签」没什么可关的，阶段 74）。
pub fn has_tab() -> bool {
    current_page().is_some()
}

/// 当前标签的主终端是否在记日志（菜单开关项的勾选状态，阶段 74）。
pub fn logging_on() -> bool {
    TABS.with(|w| w.borrow().clone()).is_some_and(|t| t.logging_on())
}

/// 当前标签的主终端是否在录制（菜单开关项的勾选状态，阶段 74）。
pub fn recording_on() -> bool {
    TABS.with(|w| w.borrow().clone()).is_some_and(|t| t.recording_on())
}

/// 主题切换后重刷所有依赖主题色的东西（面板状态点、传输队列失败色）。
/// 这些颜色走 `theme::state_hex`（Pango markup / CellRenderer 只吃颜色字符串），
/// 不经过 CSS，不会自动跟着变。
pub fn refresh_theme_colors() {
    if let Some(t) = TABS.with(|w| w.borrow().clone()) {
        t.refresh_theme_colors();
    }
}

/// 换终端配色：所有已开面板立即重刷（经单例反查，theme 模块不该知道 Tabs 的类型）。
pub fn sync_term_palettes() {
    if let Some(t) = TABS.with(|w| w.borrow().clone()) {
        t.sync_term_palettes();
    }
}

/// 换终端字体（字体名 / 字号）：所有已开面板**立即重刷**。
pub fn sync_term_fonts() {
    if let Some(t) = TABS.with(|w| w.borrow().clone()) {
        t.sync_term_fonts();
    }
}

/// 在**某个标签**里开一个终端并进到指定目录（「在此处打开终端」）。
pub fn open_term_at(st: &Rc<panel::PanelState>, dir: &str) {
    if let Some(t) = TABS.with(|w| w.borrow().clone()) {
        t.open_term_at(st, dir);
    }
}

/// **在某个会话里新开终端页并预填一条命令**（阶段 210：镜像的「在终端中运行」）。
pub fn new_term_page_cmd(session_key: &str, cmd: &str) -> bool {
    match TABS.with(|w| w.borrow().clone()) {
        Some(t) => t.new_term_page_cmd(session_key, cmd),
        None => false,
    }
}

/// 「在此处打开终端」往 pty 里写的初始命令。
///
/// ⚠️ **这里只有命令本身，不带前面的空行**：空行是**探路**用的
///    （`term::ReadyCmd::Probe`），由就绪钩子按需发 —— 看见 shell 提示符
///    时说明 shell 已经起来了，不用再喂空行（免得多出一个空提示符行）。
///
/// 空行为什么重要：堡垒机那类登录脚本会打印
/// "Access granted. Press Return to begin session." 然后**读掉一整行**
/// 才往下走 —— 空行正好当它那次回车，后面的 `cd` 才能落到真 shell 上
/// （用户实测：少了它，`cd` 被登录脚本吃掉，目录没进去）。
pub fn cwd_cmd(dir: &str) -> String {
    format!("cd {}\n", shell_quote(dir))
}

/// 给远端 shell 的路径加引号（空格/特殊字符安全的 `cd`）。
///
/// 单引号里不能有单引号 → 用 `'\''`（反斜杠 + 两个单引号）的经典转义。
fn shell_quote(p: &str) -> String {
    // ⚠️ Rust 里 `"'\''"` 是**两个**单引号，不是 shell 经典的 `\'\''`
    //    （反斜杠 + 两个单引号）—— 写错的话，路径里有单引号时
    //    `cd '/it''s'` 会被 shell 读成 `/its` ⇒ 静默进错目录。
    format!("'{}'", p.replace('\'', "'\\''"))
}

/// 当前标签的终端（菜单动作的公共前置）。
/// 其它已连接 SFTP 的标签（跨服务器传输用）。
pub fn remote_targets(
    exclude: &Rc<panel::PanelState>,
) -> Vec<crate::panel::relayui::RemoteTarget> {
    TABS.with(|w| w.borrow().clone())
        .map(|t| t.remote_targets(exclude))
        .unwrap_or_default()
}

pub fn current_terminal() -> Option<crate::termview::TermView> {
    TABS.with(|w| w.borrow().clone())
        .and_then(|t| t.current_terminal())
}

/// 当前标签页控件（菜单动作的公共前置）。
pub fn current_page() -> Option<gtk::Widget> {
    TABS.with(|w| w.borrow().clone())
        .and_then(|t| t.current_page_widget())
}

/// 当前窗口的 `Tabs`（阶段 68：「新建」入口要知道往哪儿建）。
pub fn current_tabs() -> Option<Rc<Tabs>> {
    TABS.with(|w| w.borrow().clone())
}

/// 当前标签的面板状态（菜单栏会话级动作的公共前置）。
pub fn current_panel_state() -> Option<Rc<panel::PanelState>> {
    TABS.with(|w| w.borrow().clone())
        .and_then(|t| t.current_panel_state())
}

/// 按**会话键**找面板状态（见 `Tabs::panel_state_by_session_key`）。
pub fn panel_state_by_session_key(key: &str) -> Option<Rc<panel::PanelState>> {
    TABS.with(|w| w.borrow().clone())
        .and_then(|t| t.panel_state_by_session_key(key))
}

pub fn toggle_broadcast() {
    if let Some(t) = TABS.with(|w| w.borrow().clone()) {
        t.toggle_broadcast();
    }
}

/// 日志开关（终端右键菜单勾选项）。开着时先起文件，起不来把原因报给用户。
pub fn toggle_logging(page: &gtk::Widget) {
    if let Some(t) = TABS.with(|w| w.borrow().clone()) {
        t.toggle_logging(page);
    }
}

pub fn stop_logging(page: &gtk::Widget) {
    if let Some(t) = TABS.with(|w| w.borrow().clone()) {
        t.stop_logging(page);
    }
}

/// 录制开关（终端右键菜单勾选项）。开着时先起文件，起不来把原因报给用户。
pub fn toggle_recording(page: &gtk::Widget) {
    if let Some(t) = TABS.with(|w| w.borrow().clone()) {
        t.toggle_recording(page);
    }
}

pub fn stop_recording(page: &gtk::Widget) {
    if let Some(t) = TABS.with(|w| w.borrow().clone()) {
        t.stop_recording(page);
    }
}

thread_local! {
    /// 当前 Tabs 实例：右键菜单回调需要从标签页控件反查回去
    static TABS: RefCell<Option<Rc<Tabs>>> = const { RefCell::new(None) };
    /// **所有**窗口的 Tabs 实例（弱引用）。
    ///
    /// 连接管理器是独立对话框，它不属于某个窗口——要显示"这条连接正连着"
    /// 就得跨窗口找（多窗口同时开着是堡垒机场景的常态）。
    static ALL_TABS: RefCell<Vec<std::rc::Weak<Tabs>>> = const { RefCell::new(Vec::new()) };
    /// **冒烟用**：假会话（会话键 ＋ 面板状态）。
    ///
    /// ⚠️ **为什么要有**：端口映射清单的「状态」列显示的是「这条在**选中的
    ///   会话**里启用了没有」⇒ 不塞一条假会话就验不到「已启用」那一格长
    ///   什么样（真去连一台服务器？冒烟不能依赖网络）。
    static FAKE_SESSIONS: RefCell<Vec<(String, Rc<panel::PanelState>)>> =
        const { RefCell::new(Vec::new()) };
}

/// **冒烟用**：把一条假会话塞进「所有已打开的会话」里。
///
/// ⚠️ **只给冒烟/自检用**（真程序走的是真连接）⇒ 用完记得
///   [clear_fake_sessions] 清掉。
pub fn push_fake_session(key: &str, st: Rc<panel::PanelState>) {
    FAKE_SESSIONS.with(|v| v.borrow_mut().push((key.to_string(), st)));
}

/// **冒烟用**：清掉所有假会话。
pub fn clear_fake_sessions() {
    FAKE_SESSIONS.with(|v| v.borrow_mut().clear());
}

/// 跨窗口按会话键找面板状态（**不切标签页**）。
///
/// 连接管理器是独立对话框，不属于某个窗口 —— 它要操作某条会话的转发规则时
/// 用这个找（找不到 = 那个会话没开着，只改配置即可）。
pub fn find_session(key: &str) -> Option<Rc<panel::PanelState>> {
    live_sessions()
        .into_iter()
        .find(|(k, _)| k == key)
        .map(|(_, st)| st)
}

/// 所有窗口里已打开的会话：`(会话键, 面板状态)`。
///
/// 会话键跟连接管理器/会话树用的是同一套（`dbstore::session_key`），
/// 两边才能对上同一条连接。
pub fn live_sessions() -> Vec<(String, Rc<panel::PanelState>)> {
    let mut out = Vec::new();
    ALL_TABS.with(|v| {
        let list: Vec<std::rc::Weak<Tabs>> = v.borrow().clone();
        let mut keep = Vec::new();
        for w in list {
            // 窗口已经关了 → 弱引用升不上去 → 顺手把这行扔掉（不然这张表只增不减）
            let Some(t) = w.upgrade() else { continue };
            keep.push(w.clone());
            out.extend(t.sessions());
        }
        *v.borrow_mut() = keep;
    });
    // ⚠️ **冒烟用的假会话**也算进来（见 push_fake_session 的说明）
    out.extend(FAKE_SESSIONS.with(|v| v.borrow().clone()));
    out
}

/// **所有窗口**的欢迎页都重建一遍。
///
/// ⚠️ **干什么用**（用户 2026-11-27：「当用户选择的显示的最近连接数量不同，
///   它应该要能自动调整」）：用户在首选项里改「最近连接条数」⇒ 正在显示的
///   欢迎页得**当场重摆**（不然要等关掉所有连接再重开才看得到）。
///
/// ⚠️ **多窗口**：欢迎页每个窗口各有一份 ⇒ 逐个窗口重建。
pub fn refresh_welcome_pages() {
    ALL_TABS.with(|v| {
        let list: Vec<std::rc::Weak<Tabs>> = v.borrow().clone();
        let mut keep = Vec::new();
        for w in list {
            // 窗口已经关了 → 弱引用升不上去 → 顺手把这行扔掉
            let Some(t) = w.upgrade() else { continue };
            keep.push(w.clone());
            t.refresh_welcome_page();
        }
        *v.borrow_mut() = keep;
    });
}

impl Tabs {
    fn index_of(&self, page: &gtk::Widget) -> Option<usize> {
        self.tabs.borrow().iter().position(|t| t.page == *page)
    }

    pub fn split_page(&self, page: &gtk::Widget, stacked: bool) {
        let Some(i) = self.index_of(page) else { return };
        self.split_index(i, stacked);
    }

    /// 从指定面板分（右键"左右/上下分屏"用：右键哪块就分哪块）。
    pub fn split_pane(&self, page: &gtk::Widget, pane: &TermPane, stacked: bool) {
        let Some(i) = self.index_of(page) else { return };
        if let Some(t) = self.tabs.borrow().get(i) {
            *t.active.borrow_mut() = Some(pane.clone());
        }
        self.split_index(i, stacked);
    }
}

#[cfg(test)]
mod tests {
    use super::{cwd_cmd, welcome_grid_cols};

    /// 「在此处打开终端」喂给 pty 的初始命令。
    ///
    /// ⚠️ **命令本身不带前面的空行**：空行是**探路**用的
    ///    （`term::ReadyCmd::Probe`）—— 堡垒机的登录脚本会
    ///    "Press Return to begin session."（**读掉一整行**才往下走），
    ///    空行正好当它那次回车；命令本身得落在 shell 里才有效。
    #[test]
    fn cwd_cmd_is_plain_cd() {
        assert_eq!(cwd_cmd("/tmp"), "cd '/tmp'\n");
    }

    /// 路径里有空格/单引号时也要安全（单引号包起来 + 经典转义）。
    #[test]
    fn cwd_cmd_quotes_path() {
        assert_eq!(cwd_cmd("/a b"), "cd '/a b'\n");
        assert_eq!(cwd_cmd("/it's"), "cd '/it'\\''s'\n");
    }

    /// 最近连接卡片的列数（用户 2026-11-27：「当用户选择的显示的最近连接
    /// 数量不同，它应该要能自动调整」）。
    ///
    /// ⚠️ **守的是两件事**：① 条数多时列数要**跟着涨**（不然挤成一列）；
    ///   ② 列数**封顶 4**（再宽就得横向滚了）。
    #[test]
    fn welcome_grid_cols_adapts_to_count() {
        assert_eq!(welcome_grid_cols(0), 0, "没记录 ⇒ 不摆网格");
        assert_eq!(welcome_grid_cols(1), 1);
        assert_eq!(welcome_grid_cols(2), 2);
        assert_eq!(welcome_grid_cols(3), 3, "三条一行放得下");
        assert_eq!(welcome_grid_cols(4), 2, "四条排 2×2（不空一行）");
        assert_eq!(welcome_grid_cols(5), 3);
        assert_eq!(welcome_grid_cols(6), 3, "六条 3×2");
        assert_eq!(welcome_grid_cols(7), 3, "七条 3+3+1（末行居中，不落单）");
        assert_eq!(welcome_grid_cols(9), 3, "九条 3×3");
        assert_eq!(welcome_grid_cols(10), 3, "十条 3+3+3+1（末行居中）");
        assert_eq!(welcome_grid_cols(20), 3, "二十条也是三列（4 列放不下）");
        // ⚠️ **上限 3**：4 列 ≈ 1000px，用户的窗口内容区只有 ≈800px
        //   ⇒ 放不下 ⇒ 地址会被截断（2026-11-27 截图实测）。
        assert!(welcome_grid_cols(100) <= 3);
        // ⚠️ **列数不能超过条数**（一条记录时不能摆成 3 列）。
        for n in 1..=12 {
            assert!(
                welcome_grid_cols(n) as usize <= n,
                "{n} 条 ⇒ 列数不能超过条数"
            );
        }
    }
}

pub struct TabsHandle(pub Rc<Tabs>);

impl TabsHandle {
    /// 新建连接：**直接开新建表单**，不再先弹连接管理器。
    /// 已有连接在侧边栏里点（那边才是"选择器"）。
    pub fn prompt_new(&self) {
        let t = Rc::clone(&self.0);
        // ⚠️ **带上父窗口**（审计 P2-16）：以前是 `None` ⇒ 多窗口时这个
        // 对话框可能浮在别的窗口上面。
        let parent = self.0.current_panel_state().and_then(|st| st.topwin());
        connmgr::ui_new_connection(parent.as_ref(), move |o| t.open(&o));
    }
}
