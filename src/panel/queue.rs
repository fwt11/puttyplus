//! 传输队列窗口（对应 C 版 queue_window_ensure / xfer_flush_idle / qwin_*）。

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gtk::gdk;
use gtk::glib;
use gtk::prelude::*;

use crate::util::{human_size, path_basename, path_parent};

use super::worker::{XferKind, XferShared, XferState};
use super::PanelState;
use crate::i18n::tr;
use crate::trf;

pub const QCOL_DIR: i32 = 0;
pub const QCOL_FILE: i32 = 1;
pub const QCOL_PCT: i32 = 2;
pub const QCOL_SIZE: i32 = 3;
pub const QCOL_SPEED: i32 = 4;
pub const QCOL_STATE: i32 = 5;
pub const QCOL_ID: i32 = 6;
/// 状态列前景色（失败 = 红，其余 = NULL 走主题色）
pub const QCOL_FAIL: i32 = 7;
/// **这一行正在传**（上传或下载）⇒ 方向列用 accent 色（随呼吸变亮/变暗）
pub const QCOL_ACTIVE: i32 = 8;
/// **状态码列**（阶段 175 / UI-11）：给筛选用的**机器可读**状态。
///
/// ⚠️ **为什么不能靠状态列的文字筛**：那一列在失败时放的是**错误原文**
///   （比如「权限不足」）⇒ 拿文字判断"是不是失败"不可靠 ⇒ 加一列整数
///   状态码，筛选只认它。
pub const QCOL_CODE: i32 = 9;
/// **明细列**（模型里有、**不显示**）：完整路径 ＋ 失败原因 ⇒ 悬停提示用。
///
/// ⚠️ **为什么要另开一列**：文件列只显示**文件名**、状态列只显示**短词**
///   （用户 2026-12-25：「状态列太长了……超时就显示『超时』就行了」）⇒
///   完整信息得留在模型里（tooltip ＋ 右键「查看原因」）。
pub const QCOL_DETAIL: i32 = 10;

/// 状态码（`QCOL_CODE` 的取值）。
pub const ST_WAIT: i32 = 0;
pub const ST_RUN: i32 = 1;
pub const ST_DONE: i32 = 2;
pub const ST_SKIP: i32 = 3;
pub const ST_ERR: i32 = 4;
pub const ST_CANCEL: i32 = 5;

/// 筛选档位（阶段 175 / UI-11）。
pub const FILTER_ALL: u8 = 0;
pub const FILTER_RUNNING: u8 = 1;
pub const FILTER_FAILED: u8 = 2;

/// 当前筛选档（**进程级**：队列窗口只有一个）。
thread_local! {
    static FILTER_MODE: std::cell::Cell<u8> = const { std::cell::Cell::new(FILTER_ALL) };
}

/// 当前筛选档（读）。
pub fn filter_mode() -> u8 {
    FILTER_MODE.with(|c| c.get())
}

/// 切到某个筛选档（**只改可见性，不动顺序** ⇒ 正在传的行不会被挪走）。
///
/// ⚠️ **顺序稳定**：筛选是 `GtkTreeModelFilter` 的可见性 ⇒ 底层模型顺序
///   一行没动 ⇒ 清除筛选后**原顺序原样回来**（审核验收）。
pub fn set_filter_mode(st: &Rc<PanelState>, mode: u8) {
    FILTER_MODE.with(|c| c.set(mode));
    let slot = st.queue_ui.borrow();
    let Some(qu) = slot.as_ref() else { return };
    qu.filter.refilter();
}

/// 视图里选中的行 → **模型行**（阶段 175 / UI-11）。
///
/// ⚠️ **视图显示的是筛选模型**（`GtkTreeModelFilter`）⇒ 视图里的行号与
///   模型行号**不一定一样** ⇒ 拿视图行号直接去 `model.iter()` 会读到
///   **别的行**（一筛选就明显）⇒ 一律先换回模型路径。
fn selected_model_paths(qu: &QueueUi) -> Vec<gtk::TreePath> {
    let (rows, _) = qu.view.selection().selected_rows();
    rows.into_iter()
        .filter_map(|p| qu.filter.convert_path_to_child_path(&p))
        .collect()
}

/// 队列顶部的**只读摘要**（阶段 175 / UI-11）。
///
/// ⚠️ **只读**：这里**只说清楚**有多少成多少败，不让人改（改设置的地方
///   只留一处）。
pub struct QueueSummary {
    /// 完成。
    pub done: gtk::Label,
    /// 失败。
    pub failed: gtk::Label,
    /// 跳过。
    pub skipped: gtk::Label,
    /// 取消。
    pub canceled: gtk::Label,
}

impl QueueSummary {
    /// 按四个计数刷新文案。
    pub fn set(&self, done: usize, failed: usize, skipped: usize, canceled: usize) {
        self.done.set_text(&trf!("完成 {n}", n = done));
        self.failed.set_text(&trf!("失败 {n}", n = failed));
        self.skipped.set_text(&trf!("跳过 {n}", n = skipped));
        self.canceled.set_text(&trf!("取消 {n}", n = canceled));
    }
}

/// 一个传输项在 UI 侧的记录。
pub struct QueueItem {
    pub id: u64,
    pub src: String,
    pub dst_dir: String,
    pub upload: bool,
    pub kind: XferKind,
    pub shared: std::sync::Arc<std::sync::Mutex<XferShared>>,
}

pub struct QueueUi {
    pub win: gtk::Window,
    pub view: gtk::TreeView,
    /// **树**（阶段 246）：顶层 = 队列项，**子行 = 目录项里的每个文件**。
    ///
    /// ⚠️ **为什么从「列表」改成「树」**（用户 2026-12-30：「在传输队列中
    ///   应该显示**每个文件**的进度，可以做成**树形**，点击文件夹显示每个
    ///   文件的进度」）：目录下载是一**批**文件 ⇒ 平铺成一长列看不出
    ///   「哪个文件卡住了」⇒ 树里文件夹是父行、每个文件是子行，
    ///   各自的进度各看各的。
    pub model: gtk::TreeStore,
    /// **筛选模型**（阶段 175 / UI-11）：视图显示的是它，不是 `model`。
    ///
    /// ⚠️ **为什么**：筛选只改「哪些行可见」，**不动顺序** ⇒ 正在传的
    ///   行不会被重排（审核验收：「不自动重排用户正在传输的行」）。
    pub filter: gtk::TreeModelFilter,
    /// 顶部的只读摘要。
    pub summary: Option<QueueSummary>,
    /// id → 行引用（模型行删除后自动失效）
    pub rows: RefCell<HashMap<u64, gtk::TreeRowReference>>,
    /// id → **子行**（这个目录项里的每个文件一行；顺序 = 计划里的顺序）。
    pub file_rows: RefCell<HashMap<u64, Vec<FileRow>>>,
    /// 已经**自动展开**过的目录项（阶段 246）。
    ///
    /// ⚠️ **为什么只自动展开一次**：用户点了「下载文件夹」就该**看得见**
    ///   每个文件的进度 ⇒ 第一次建好子行就展开；但用户**手动折起来**之后
    ///   不能再自动展开（否则每次刷新都弹开，烦人）。
    pub expanded: RefCell<std::collections::HashSet<u64>>,
}

/// 懒创建队列窗口。
/// 传输设置的**只读摘要**（队列窗口顶部用）。
///
/// ⚠️ 真正的设置在**首选项中心 →「传输」页**（阶段 69 / 审计 P1-4）——
/// 这里只把当前值说清楚，不让用户在这儿改（改设置的地方只留一处）。
pub fn xfer_summary() -> String {
    trf!("断点续传 {v0}　校验 SHA-1 {v1}　并发上限 {v2}", v0 = if crate::settings::xfer_resume() { tr("开") } else { tr("关") }, v1 = if crate::settings::xfer_checksum() { tr("开") } else { tr("关") }, v2 = crate::settings::xfer_parallel())
}

pub fn ensure(st: &Rc<PanelState>) {
    if st.queue_ui.borrow().is_some() {
        return;
    }
    let win = gtk::Window::new();
    win.set_title(Some(tr("传输队列 — PuTTYPlus")));
    // ⚠️ **宽度封顶**：以前列宽跟着内容走 ⇒ 窗口能被撑到几千像素宽，
    //    而且这个宽度会存进设置 ⇒ 下次打开还是那么宽 ⇒ 这里封个顶。
    let (qw, qh) = crate::settings::window_size("queue").unwrap_or((680, 320));
    win.set_default_size(qw.min(1100), qh);

    let vbox = gtk::Box::new(gtk::Orientation::Vertical, 4);

    let bbox = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    let bc = crate::a11y::icon_button("process-stop-symbolic");
    bc.set_tooltip_text(Some(tr("取消选中的传输")));
    bc.add_css_class("flat");
    {
        let st2 = Rc::clone(st);
        bc.connect_clicked(move |_| cancel_selected(&st2));
    }
    let bcl = crate::a11y::icon_button("edit-clear-all-symbolic");
    bcl.set_tooltip_text(Some(tr("清除已完成/已取消/失败的项")));
    bcl.add_css_class("flat");
    {
        let st2 = Rc::clone(st);
        bcl.connect_clicked(move |_| clear_finished(&st2));
    }
    bbox.append(&bc);
    bbox.append(&bcl);

    // 3.5 传输选项：⚠️ 阶段 69（审计 P1-4）**搬走了**——断点续传 / SHA-1
    // 校验 / 并发数现在住在**首选项中心 →「传输」页**。
    // 队列窗口顶部改成**只读摘要 + 「去设置」链接**：改设置的地方只有一处。
    let sp = gtk::Separator::new(gtk::Orientation::Vertical);
    bbox.append(&sp);
    let summary = gtk::Label::new(Some(&xfer_summary()));
    summary.set_xalign(0.0);
    summary.add_css_class("dim-label");
    summary.add_css_class("pp-hint");
    summary.set_tooltip_text(Some(
        tr("这些是全局设置，对之后新建的传输任务生效。\n\
         要改点「去设置」——设置只在首选项中心里改一处。"),
    ));
    bbox.append(&summary);
    let b_set = gtk::Button::with_label(tr("去设置…"));
    b_set.set_tooltip_text(Some(tr("打开首选项中心的「传输」页")));
    b_set.connect_clicked(|_| {
        crate::settingsui::open(crate::settingsui::Page::Transfer);
    });
    bbox.append(&b_set);

    vbox.append(&bbox);

    // ---- 摘要条 ＋ 筛选（阶段 175 / UI-11）----
    //
    // ⚠️ **摘要是只读的**：只说清楚「多少成、多少败」，不让人在这儿改
    //   （改设置的地方只留一处）。
    let summary = {
        let srow = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        srow.set_margin_top(crate::theme::space::XS);
        let mut mk = |text: &str, cls: &str| {
            let l = gtk::Label::new(Some(text));
            l.add_css_class(cls);
            l.set_xalign(0.0);
            srow.append(&l);
            l
        };
        let done = mk(&trf!("完成 {n}", n = 0), "pp-pill-ok");
        let failed = mk(&trf!("失败 {n}", n = 0), "pp-pill-err");
        let skipped = mk(&trf!("跳过 {n}", n = 0), "pp-pill-dim");
        let canceled = mk(&trf!("取消 {n}", n = 0), "pp-pill-dim");
        let summary = QueueSummary {
            done,
            failed,
            skipped,
            canceled,
        };
        // ---- 筛选：全部 / 进行中 / 失败 ----
        // ⚠️ **一排 ToggleButton 当分段控件用**（同一个 group ⇒ 互斥）。
        let frow = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        frow.set_halign(gtk::Align::End);
        frow.set_hexpand(true);
        let mut group: Option<gtk::ToggleButton> = None;
        for (i, (label, tip)) in [
            (tr("全部"), tr("显示所有传输项")),
            (tr("进行中"), tr("只看还在排队或正在传的")),
            (tr("失败"), tr("只看失败的")),
        ]
        .iter()
        .enumerate()
        {
            let b = gtk::ToggleButton::with_label(label);
            b.set_tooltip_text(Some(tip));
            b.add_css_class("flat");
            if i == 0 {
                b.set_active(true);
            }
            if let Some(g) = &group {
                b.set_group(Some(g));
            } else {
                group = Some(b.clone());
            }
            let st2 = Rc::clone(st);
            let mode = match i {
                1 => FILTER_RUNNING,
                2 => FILTER_FAILED,
                _ => FILTER_ALL,
            };
            b.connect_toggled(move |b| {
                if b.is_active() {
                    set_filter_mode(&st2, mode);
                }
            });
            frow.append(&b);
        }
        srow.append(&frow);
        // ⚠️ **左右留边距**：摘要胶囊原本**贴着窗口左边缘**（用户 2026-12-25：
        //    「红框里面的内容也要加点边距」）⇒ 整行统一留 8px（与上面那排
        //    按钮的视觉边距对齐）。
        srow.set_margin_start(8);
        srow.set_margin_end(8);
        vbox.append(&srow);
        summary
    };

    // ⚠️ **树**（阶段 246）：顶层是队列项，目录项的**子行**是每个文件
    let model = gtk::TreeStore::new(&[
        glib::Type::STRING, // DIR
        glib::Type::STRING, // FILE
        glib::Type::I32,    // PCT
        glib::Type::STRING, // SIZE
        glib::Type::STRING, // SPEED
        glib::Type::STRING, // STATE
        glib::Type::U64,    // ID
        glib::Type::STRING, // 失败态前景色（空 = 用主题默认色）
        glib::Type::BOOL,   // 正在传（方向列用 accent 色 + 呼吸）
        glib::Type::I32,    // 状态码（筛选用，阶段 175 / UI-11）
        glib::Type::STRING, // 明细（完整路径 ＋ 失败原因；**不显示**，tooltip 用）
    ]);

    // ⚠️ **阶段 175 / UI-11：筛选模型**。
    //   用 `GtkTreeModelFilter`（**只改可见性、不动顺序**）⇒ 正在传的
    //   行不会被重排（审核验收明写这条）；清除筛选后原顺序原样回来。
    let filter = gtk::TreeModelFilter::new(&model, None);
    filter.set_visible_func(|m, it| {
        let code: i32 = m.get(it, QCOL_CODE);
        if !code_visible(code) {
            return false;
        }
        // ⚠️ **子行的父行不可见 ⇒ 子行也不可见**（阶段 246）：
        //   筛「失败」时，某个目录项还在跑 ⇒ 它下面的文件不该冒出来
        //   （父行不可见、子行孤零零地挂着，很怪）。
        if let Some(parent) = m.iter_parent(it) {
            let pcode: i32 = m.get(&parent, QCOL_CODE);
            if !code_visible(pcode) {
                return false;
            }
        }
        true
    });

    let view = gtk::TreeView::with_model(&filter);
    // ⚠️ **列宽固定 + 文字省略**（用户 2026-12-25：「文件名列也太长了……
    //    整个对话框太长了，畸形的长」）：以前列宽跟着内容走 ⇒ 一个长文件名/
    //    长错误就能把整张表撑到几千像素宽 ⇒ 这里每列给死宽度，文字列一律
    //    省略号收尾（完整内容在 tooltip 里）。
    let cols: [(&str, bool, bool, i32); 5] = [
        (tr("方向"), false, false, 84),
        (tr("文件"), true, false, 220),
        (tr("进度"), false, true, 110),
        (tr("大小"), false, false, 140),
        (tr("速度"), false, false, 90),
    ];
    for (i, (title, expand, progress, width)) in cols.iter().enumerate() {
        let col = gtk::TreeViewColumn::new();
        col.set_title(title);
        col.set_resizable(true);
        // ⚠️ **列宽钉死**（Fixed ＋ min=max）：GtkTreeViewColumn 没有
        //    「固定宽度」属性 ⇒ 用 **min-width 与 max-width 同时给同一个值**
        //    把列钉在那儿。
        //    ⚠️ **为什么不能靠内容自适应**（Autosize）：列宽在**第一次布局**
        //    时算好（那时大小列的内容还是 "-"）⇒ 后面变成「4.5 MB / 401.6 MB」
        //    也不会重算 ⇒ **显示不全**（用户 2026-12-25：「大小列要足够宽…
        //    不然显示不全」）⇒ 钉死最稳，也不会有列宽抖动。
        col.set_sizing(gtk::TreeViewColumnSizing::Fixed);
        col.set_min_width(*width);
        col.set_max_width(*width);
        if *expand {
            // ⚠️ **文件列可以长**：它是唯一需要跟着窗口变宽的列（长文件名）
            //    ⇒ 给一个下限（120）与上限（220），多的空间给它。
            col.set_expand(true);
            col.set_min_width(120);
            col.set_max_width(220);
        }
        if i == 0 {
            col.set_min_width(84); // 「⬆ 上传」完整显示
        }
        let r: gtk::CellRenderer = if *progress {
            gtk::CellRendererProgress::new().upcast()
        } else {
            gtk::CellRendererText::new().upcast()
        };
        // ⚠️ **文字列一律省略号收尾**：列宽固定了，长文字不许把列撑开
        if let Some(rt) = r.downcast_ref::<gtk::CellRendererText>() {
            rt.set_ellipsize(gtk::pango::EllipsizeMode::End);
        }
        // renderer 必须 pack 进列才会渲染（此前漏掉导致除状态列外全空白）
        col.pack_start(&r, true);
        if *progress {
            col.add_attribute(&r, "value", QCOL_PCT);
        } else if i == 0 {
            // **方向列**：正在传的行用 accent 色（随呼吸变亮/变暗）
            // ⇒ 任务列表里一眼看出"现在在传哪几个"（用户 2026-11-10：
            // 「任务列表等图标也可以有一些动态效果」）。
            //
            // ⚠️ 颜色从**视图**的样式上下文取（跟着主题走）⇒ 闭包抓一份
            //    视图的克隆（视图是控件树里的强引用，不会成环）。
            let view_for_color = view.clone();
            col.set_cell_data_func(&r, move |_col, cell, model, iter| {
                let Some(rt) = cell.downcast_ref::<gtk::CellRendererText>() else {
                    return;
                };
                let dir: String = model.get(iter, QCOL_DIR);
                rt.set_text(Some(&dir));
                let active: bool = model.get(iter, QCOL_ACTIVE);
                if active {
                    let mut c = super::pulse::accent(&view_for_color);
                    c.set_alpha(super::pulse::alpha(0.55, 1.0));
                    // ⚠️ GTK4 的 CellRendererText「前景色」是**颜色字符串**
                    //    （不是 RGBA）⇒ 用 rgba() 的 CSS 写法（带透明度）。
                    rt.set_foreground(Some(&c.to_string()));
                } else {
                    // ⚠️ **要显式清掉**：否则上一行留下的 accent 色会粘着
                    rt.set_foreground(None);
                }
            });
        } else if i == 1 {
            // **文件列**（阶段 246）：正在传的那个文件用 accent 色
            // ⇒ 树里一眼看出「现在在传哪个文件」（用户 2026-12-30：
            // 「传输队列中应该显示每个文件的进度」⇒ 得能一眼找到
            // 「正卡在哪个文件上」）。
            //
            // ⚠️ 颜色从**视图**的样式上下文取（跟着主题走）⇒ 闭包抓一份
            //    视图的克隆（视图是控件树里的强引用，不会成环）。
            let view_for_color = view.clone();
            col.set_cell_data_func(&r, move |_col, cell, model, iter| {
                let Some(rt) = cell.downcast_ref::<gtk::CellRendererText>() else {
                    return;
                };
                let name: String = model.get(iter, QCOL_FILE);
                rt.set_text(Some(&name));
                let active: bool = model.get(iter, QCOL_ACTIVE);
                if active {
                    let mut c = super::pulse::accent(&view_for_color);
                    c.set_alpha(super::pulse::alpha(0.55, 1.0));
                    rt.set_foreground(Some(&c.to_string()));
                } else {
                    // ⚠️ **要显式清掉**：否则上一行留下的 accent 色会粘着
                    rt.set_foreground(None);
                }
            });
        } else {
            col.add_attribute(&r, "text", i as i32);
        }
        view.append_column(&col);
    }
    let col_state = gtk::TreeViewColumn::new();
    col_state.set_title(tr("状态"));
    // ⚠️ **状态列也是固定宽 + 省略号**：失败原因挪到 tooltip 了，这里只剩短词
    col_state.set_sizing(gtk::TreeViewColumnSizing::Fixed);
    col_state.set_min_width(90);
    col_state.set_max_width(90);
    let rs = gtk::CellRendererText::new();
    rs.set_ellipsize(gtk::pango::EllipsizeMode::End);
    col_state.pack_start(&rs, true);
    col_state.add_attribute(&rs, "text", QCOL_STATE);
    // 4.3 失败醒目态：状态列染红。失败项在列表里一眼能挑出来，
    // 不用逐行读到"Err: xxx"才知道出了事
    col_state.add_attribute(&rs, "foreground", QCOL_FAIL);
    view.append_column(&col_state);

    // ⚠️ **悬停提示**：文件列只放文件名、状态列只放短词 ⇒ 完整路径与失败
    //    原因靠悬停看（右键「查看原因」也有，但悬停更顺手）。
    let motion = gtk::EventControllerMotion::new();
    {
        let view2 = view.clone();
        motion.connect_motion(move |_c, x, y| {
            let tip = row_detail(&view2, x, y);
            view2.set_tooltip_text(tip.as_deref());
        });
    }
    view.add_controller(motion);

    // ---- 双击文件夹行 ⇒ 展开/收起（阶段 246）----
    //
    // ⚠️ **为什么还要双击**：展开器（那个小三角）要**点中**才管用
    //   ⇒ 双击整行也能展开/收起 ⇒ 用户不用瞄那个小三角
    //   （用户 2026-12-30：「点击文件夹显示每个文件的进度」）。
    view.connect_row_activated(move |view, path, _col| {
        let Some(model) = view.model() else { return };
        let Some(iter) = model.iter(path) else { return };
        if !model.iter_has_child(&iter) {
            return;
        }
        if view.row_expanded(path) {
            view.collapse_row(path);
        } else {
            view.expand_row(path, false);
        }
    });

    let sw = gtk::ScrolledWindow::new();
    sw.set_policy(gtk::PolicyType::Automatic, gtk::PolicyType::Automatic);
    sw.set_child(Some(&view));
    sw.set_hexpand(true);
    sw.set_vexpand(true);
    vbox.append(&sw);
    win.set_child(Some(&vbox));

    // 关闭即隐藏（对应 C 版 qwin_on_delete）
    win.connect_close_request(|w| {
        crate::settings::save_window_size("queue", w);
        w.hide();
        glib::Propagation::Stop
    });

    install_context_menu(st, &view);

    // 4.3：汇总窗口要挂在队列窗口上（notify.rs 反查它）
    crate::notify::set_queue_win(win.clone());

    st.queue_ui.replace(Some(QueueUi {
        win,
        view,
        model,
        filter,
        summary: Some(summary),
        rows: RefCell::new(HashMap::new()),
        file_rows: RefCell::new(HashMap::new()),
        expanded: RefCell::new(std::collections::HashSet::new()),
    }));
}

/// 刷新文件面板工具栏上「传输队列」按钮的忙态与数量角标（阶段 102）。
///
/// ⚠️ **什么时候调**：队列每次刷新（`flush`）都调 ⇒ 数量自己跟着变，
/// 不用各处手动同步（入队 / 传完 / 取消都会走到 flush）。
///
/// ⚠️ **别在 `st.items` 借用的期间调它**：它要读队列条目算数量 ⇒
/// `flush` 里必须先 `drop(items)` 再调（否则 `RefCell` 双重借用 panic）。
pub fn refresh_btn(st: &Rc<PanelState>) {
    let Some(b) = st.queue_btn.borrow().clone() else { return };
    let running = super::xfer_running(st);
    let n = running.total();
    // ⚠️ **转圈 = 「还有东西在传」**（用户 2026-11-11 要的动态效果）
    //    ⇒ 队列每次刷新都调这里 ⇒ 数量与转圈自己就同步了。
    set_btn_spinning(st, n > 0);
    // 角标数字（0 ⇒ 数字清空、蓝圆不画）。
    set_badge(st, n);

    if n > 0 {
        // tooltip 说清方向：「上传中 2 个」比「2 个进行中」有用
        let what = running.label().unwrap_or_default();
        b.set_tooltip_text(Some(&trf!("传输队列（{x}）", x = what)));
        // ⚠️ **忙态必须去掉 `flat`**：Adwaita 的 `button.flat` 是
        // `background-color: transparent`，优先级比自定义类高 —— 底色没了
        // 就还是那个灰图标（`.pp-chip` 踩过同一个坑，见 theme.rs）。
        b.remove_css_class("flat");
        b.add_css_class("pp-xfer-busy");
    } else {
        b.set_tooltip_text(Some(tr("传输队列")));
        b.remove_css_class("pp-xfer-busy");
        b.add_css_class("flat");
    }

    // 状态行上的「传输中 N 个」也跟着变（数量变了要重画）
    super::render_status(st);
}

/// 设角标上的数字（0 = 没有东西在传 ⇒ 数字清空、蓝圆不画）。
///
/// ⚠️ **数字和蓝圆一起管**：只清数字不画圆 ⇒ 传完了还剩个空蓝圆挂在
///    按钮上（用户 2026-10-07 报过「结束了就不要这个蓝色的块了吧」）。
pub fn set_badge(st: &Rc<PanelState>, n: usize) {
    if let Some(b) = st.xfer_badge.borrow().as_ref() {
        b.set_count(n);
    }
}

/// 冒烟用：队列按钮角上那个**转动的圈**现在转不转。
///
/// ⚠️ 为什么要单独开一个口：忙态（`pp-xfer-busy` 那个底色）与角标是
///    **两回事**——角标有数字、按钮变底色，都不代表「有东西在传」；
///    转圈才是「正在传」的唯一信号（用户 2026-11-11 要的就是它）。
pub fn btn_ring_spinning(st: &Rc<PanelState>) -> bool {
    st.xfer_badge
        .borrow()
        .as_ref()
        .map(|b| b.ring_spinning())
        .unwrap_or(false)
}

/// 冒烟用：队列按钮上那个圈现在转到哪个角度了（`None` = 面板还没建）。
pub fn btn_ring_angle(st: &Rc<PanelState>) -> Option<f64> {
    st.xfer_badge.borrow().as_ref().map(|b| b.ring_angle())
}

/// 冒烟用：队列按钮的当前状态
/// （**角标文字**, 是否忙态, 角标**有没有底色**）。
///
/// `None` = 面板上还没有这个按钮（面板还没建）。
///
/// ⚠️ 第三个值（有没有底色）是给「传完了不该剩个蓝胶囊」这条钉住的
/// （用户 2026-10-07 报）—— 蓝圆只在真有数字时才画。
pub fn btn_state(st: &Rc<PanelState>) -> Option<(String, bool, bool)> {
    let b = st.queue_btn.borrow().clone()?;
    // ⚠️ **别把角标 clone 出来**（`XferBadge` 不是 `Clone`）⇒ 借出来
    //    读两个数就还回去。
    let (badge, badge_on) = {
        let g = st.xfer_badge.borrow();
        let badge = g.as_ref()?;
        let n = badge.count();
        (
            if n > 0 { n.to_string() } else { String::new() },
            badge.has_dot(),
        )
    };
    Some((badge, b.has_css_class("pp-xfer-busy"), badge_on))
}

/// 新传输项入队：建行 + 保存行引用。
pub fn add_item(st: &Rc<PanelState>, it: &QueueItem) {
    // 传输开始了 ⇒ 文件面板工具栏上的「传输队列」按钮变忙态（阶段 102）
    refresh_btn(st);
    ensure(st);
    let qu = st.queue_ui.borrow();
    let Some(qu) = qu.as_ref() else { return };
    let it_ui = it;
    // 镜像的建目录/删除也在队列里（共用进度、取消、汇总），
    // 所以这里要按 kind 显示，别一律写成"上传"
    // ⚠️ **文件列只放文件名**（用户 2026-12-25：「文件名列也太长了」）：
    //    完整路径（源 → 目标）挪到 tooltip（QCOL_DETAIL）⇒ 表不会被撑开。
    let (dir, file, detail) = match it_ui.kind {
        XferKind::Transfer => (
            if it_ui.upload { tr("⬆ 上传") } else { tr("⬇ 下载") },
            display_name(it_ui.kind, it_ui.upload, &it_ui.src),
            format!("{} → {}", it_ui.src, it_ui.dst_dir),
        ),
        XferKind::Mkdir => (
            tr("＋ 建目录"),
            display_name(it_ui.kind, it_ui.upload, &it_ui.src),
            it_ui.src.clone(),
        ),
        XferKind::Remove => (
            tr("－ 删除"),
            display_name(it_ui.kind, it_ui.upload, &it_ui.src),
            it_ui.src.clone(),
        ),
        XferKind::MirrorUpload => (
            tr("⬆ 镜像"),
            display_name(it_ui.kind, it_ui.upload, &it_ui.src),
            format!("{} → {}", it_ui.src, it_ui.dst_dir),
        ),
        XferKind::Relay => (
            tr("⇄ 跨服务器"),
            display_name(it_ui.kind, it_ui.upload, &it_ui.src),
            format!("{} → {}", it_ui.src, it_ui.dst_dir),
        ),
    };
    let pct: i32 = 0;
    let dash = "-";
    let waiting = tr("等待");
    let id = it_ui.id;
    // ⚠️ **顶层行**（`None` = 没有父行）
    let iter = qu.model.append(None::<&gtk::TreeIter>);
    qu.model.set(
        &iter,
        &[
            (QCOL_DIR as u32, &dir),
            (QCOL_FILE as u32, &file),
            (QCOL_PCT as u32, &pct),
            (QCOL_SIZE as u32, &dash),
            (QCOL_SPEED as u32, &dash),
            (QCOL_STATE as u32, &waiting),
            (QCOL_ID as u32, &id),
            (QCOL_FAIL as u32, &""),
            (QCOL_ACTIVE as u32, &false),
            (QCOL_CODE as u32, &ST_WAIT),
            (QCOL_DETAIL as u32, &detail),
        ],
    );
    let path = qu.model.path(&iter);
    qu.rows
        .borrow_mut()
        .insert(it_ui.id, gtk::TreeRowReference::new(&qu.model, &path).expect("fresh row"));
    // 不主动 present：传输列表只在用户点「传输队列」时出现。
    // 进度已经画在文件面板的文件名后面（flush 里更新）。
}

/// 工具栏「传输队列」按钮：**传输中 ⇒ 角标外面转一个圈**。
///
/// 干什么用（用户 2026-11-11）：「上传下载文件时传输队列图标可以改为原来
/// 静态的图标上加个转动的圈」⇒ 底下还是原来那个队列图标，角标外面套一个
/// 在转的圈。
///
/// ⚠️ **比以前的「透明度呼吸」好在哪**：呼吸是「整张图标一起明暗」⇒ 看不出
///    「在转」还是「卡住了」；转圈是**进度语义**（业界通用）⇒ 一眼知道
///    还在忙。
pub fn set_btn_spinning(st: &Rc<PanelState>, on: bool) {
    // ⚠️ 直接拿 `PanelState` 里存的那个角标 ⇒ **不翻控件树**
    //    （翻树要认 `Overlay`/`DrawingArea` 的层级 ⇒ 改布局就静默失效）。
    let guard = st.xfer_badge.borrow();
    let Some(badge) = guard.as_ref() else {
        return;
    };
    badge.set_spinning(on);
}

/// 刷新所有行的进度显示（对应 C 版 xfer_flush_idle）。
pub fn flush(st: &Rc<PanelState>) {
    // ⚠️ **先同步动画**：有东西在传就起呼吸定时器（传完自动停）。
    //    放前面是因为下面有一堆提前 return 的路径。
    super::sync_xfer_anim(st);
    let qu = st.queue_ui.borrow();
    let Some(qu) = qu.as_ref() else { return };
    let items = st.items.borrow();
    // 失败色按主题取一次就够：这个函数每个传输 tick 都会跑，别在循环里反复取
    let fail_color = crate::theme::state_hex(crate::theme::State::Err);
    for it in items.iter() {
        let rows = qu.rows.borrow();
        let Some(rr) = rows.get(&it.id) else { continue };
        let Some(path) = rr.path() else { continue };
        drop(rows);
        let Some(ti) = qu.model.iter(&path) else { continue };
        let g = it.shared.lock().unwrap();
        // ⚠️ **目录**：进度按**完成的文件数**算（阶段 246；用户 2026-12-30
        //   「下载文件夹的进度应该是按完成的文件数来算」）⇒ 大小列写
        //   「3/12 个文件」而不是字节 —— 目录里每个文件大小差太多，
        //   字节百分比会在几个大文件之间乱跳（传完一个大文件直接 90%，
        //   再传一个 1KB 的又回到 0%）。
        let (pct, sz) = if g.is_dir {
            (g.pct(), item_size_text(&g))
        } else if g.total > 0 {
            (
                (g.done * 100 / g.total) as i32,
                format!("{} / {}", human_size(g.done), human_size(g.total)),
            )
        } else {
            (if g.state == XferState::Done { 100 } else { 0 }, "-".into())
        };
        let sp = if g.speed > 1.0 {
            human_size(g.speed as u64)
        } else {
            "-".into()
        };
        // ⚠️ **状态列只放短词**（用户 2026-12-25：「状态列太长了……超时就显示
        //    『超时』就行了」）：失败原因整段进 tooltip（QCOL_DETAIL）⇒
        //    一行长文字就能把整张表撑开 ⇒ 表看起来「畸形的长」。
        let state = short_state(g.state, g.msg.as_deref());
        // 明细（tooltip）：完整路径 ＋ 失败原因
        let detail = {
            let path: String = qu.model.get(&ti, QCOL_DETAIL);
            match (g.state, &g.msg) {
                // ⚠️ **失败原因与完成附注都进 tooltip**：状态列只有 90px 宽
                //    （省略号收尾）⇒ 「已校验 SHA-1」这类附注会被截掉
                (XferState::Err | XferState::Done, Some(m)) if !m.is_empty() => format!("{path}\n{m}"),
                _ => path,
            }
        };
        // 失败色跟着主题走（CellRenderer 只吃颜色字符串，不经过 CSS）
        let fail = if g.state == XferState::Err {
            fail_color
        } else {
            ""
        };
        // **正在传**（只有真在跑的那些才算；排队等待的不算——否则一长串
        // 等待项都在呼吸，反而看不出"现在在传哪个"）。
        let active = g.state == XferState::Run;
        // ⚠️ **状态码**（阶段 175 / UI-11）：筛选只认它（状态列在失败时
        //   放的是**错误原文**，没法拿来判断"是不是失败"）。
        let code = match g.state {
            XferState::Wait => ST_WAIT,
            XferState::Run => ST_RUN,
            XferState::Done => ST_DONE,
            XferState::Skip => ST_SKIP,
            XferState::Err => ST_ERR,
            XferState::Cancel => ST_CANCEL,
        };
        qu.model.set(
            &ti,
            &[
                (QCOL_PCT as u32, &pct),
                (QCOL_SIZE as u32, &sz),
                (QCOL_SPEED as u32, &sp),
                (QCOL_STATE as u32, &state),
                (QCOL_FAIL as u32, &fail),
                (QCOL_ACTIVE as u32, &active),
                (QCOL_CODE as u32, &code),
                (QCOL_DETAIL as u32, &detail),
            ],
        );

        // ---- 子行：目录项里的**每个文件**一行（阶段 246）----
        //
        // ⚠️ **为什么只在目录项下建子行**：单文件传输就是一行 ⇒ 没什么
        //   可展开的 ⇒ 只有「一个文件夹 ⇒ 一批文件」才需要树。
        if g.is_dir && !g.files.is_empty() {
            sync_file_rows(qu, it.id, &path, &g, &it.src, it.upload);
        }

        // 文件面板里在文件名后画进度：上传看本地源文件、下载看远程源文件。
        // 源文件不在当前目录时找不到行，静默跳过；完整明细仍可开队列窗口。
        if it.kind == XferKind::Transfer {
            let remote_src = !it.upload;
            let cwd = st.pane_cwd(remote_src);
            // ⚠️ **源路径有两种**：上传 = 本地路径（Windows 上 `C:\dir\a.txt`），
            //    下载 = 远端 POSIX 路径 ⇒ 取父目录/取名要分语义。
            let (src_parent, src_name) = if remote_src {
                (path_parent(&it.src), path_basename(&it.src).to_string())
            } else {
                (
                    crate::platform::localpath::parent(&it.src),
                    crate::platform::localpath::basename(&it.src),
                )
            };
            if src_parent == cwd {
                // ⚠️ **xfer = 正在传**（只有 Run 才算）：文件列表里这一行
                // 画呼吸背景（用户 2026-11-10）。排队等待的不算——一长串
                // 等待项都在呼吸，反而看不出"现在在传哪个"。
                //
                // ⚠️ **终态文案（「完成」/「失败」…）走另一条路**：
                //    `set_terminal` 让它**显示一会儿再渐隐**（用户 2026-11-10：
                //    「下载完了，就显示一下完成，然后就慢慢消失吧，不要把
                //    「完成」一直显示在那里」）。
                let terminal = matches!(
                    g.state,
                    XferState::Done | XferState::Err | XferState::Skip | XferState::Cancel
                );
                if terminal {
                    let (tpct, ttext) = match g.state {
                        XferState::Done => (100, tr("完成").to_string()),
                        XferState::Skip => (0, tr("跳过").to_string()),
                        XferState::Err => (0, tr("失败").to_string()),
                        _ => (0, tr("取消").to_string()),
                    };
                    super::pane::set_terminal(
                        &st.pane(remote_src),
                        &src_name,
                        tpct,
                        &ttext,
                        super::pane::now_ms(),
                    );
                } else {
                    let (ppct, ptext, pxfer) = if g.is_dir {
                        // ⚠️ **目录**：按**完成的文件数**算（阶段 246）
                        //   ⇒ 「3/12」＝ 12 个文件里传完了 3 个。
                        let done = g.files_done();
                        let total = g.files.len();
                        (g.pct(), format!("{done}/{total}"), true)
                    } else {
                        match g.state {
                            XferState::Wait => (0, tr("等待").to_string(), false),
                            _ => (pct, format!("{pct}%"), true),
                        }
                    };
                    super::pane::set_progress(&st.pane(remote_src), &src_name, ppct, &ptext, pxfer);
                }
            }
        }
    }
    // ⚠️ **先放掉 `st.items` 的借用**再刷按钮：刷新要读队列算"还在传几个"
    // ⇒ 借用没放掉就是 RefCell 双重借用 panic。
    //
    // ⚠️ **摘要条**（阶段 175 / UI-11）：完成 / 失败 / 跳过 / 取消各多少。
    {
        let mut done = 0usize;
        let mut failed = 0usize;
        let mut skipped = 0usize;
        let mut canceled = 0usize;
        for it in items.iter() {
            let g = it.shared.lock().unwrap();
            match g.state {
                XferState::Done => done += 1,
                XferState::Err => failed += 1,
                XferState::Skip => skipped += 1,
                XferState::Cancel => canceled += 1,
                _ => {}
            }
        }
        if let Some(su) = qu.summary.as_ref() {
            su.set(done, failed, skipped, canceled);
        }
    }
    drop(items);
    refresh_btn(st);
    // ⚠️ **再同步一次动画**：这一轮可能刚给某一行写上终态文案（「完成」）
    //    ⇒ 得让动画定时器**继续跑**，把那行慢慢淡掉（不然它会一直挂着）。
    super::sync_xfer_anim(st);
}

/// 一个传输项在队列里的**大小列**文案（阶段 246）。
///
/// ⚠️ **目录写「几个文件」**：目录进度按**完成的文件数**算 ⇒ 大小列
///   写「3/12 个文件」⇒ 用户一眼知道「还剩几个」；单文件才写字节。
fn item_size_text(g: &super::worker::XferShared) -> String {
    if g.is_dir {
        return trf!("{d}/{n} 个文件", d = g.files_done(), n = g.files.len());
    }
    if g.total > 0 {
        return format!("{} / {}", human_size(g.done), human_size(g.total));
    }
    "-".into()
}

/// 这个状态码在**当前筛选档**下要不要显示（纯函数 ⇒ 好单测）。
///
/// ⚠️ **抽成函数**：筛选的判定在**两处**用（可见性回调 ＋ 单测）⇒
///   写死两遍的话，改一处忘另一处 ⇒ 筛选行为前后不一致。
fn code_visible(code: i32) -> bool {
    match FILTER_MODE.with(|c| c.get()) {
        FILTER_RUNNING => code == ST_WAIT || code == ST_RUN,
        FILTER_FAILED => code == ST_ERR,
        _ => true,
    }
}

/// 一个**子行**（目录项里的一个文件；阶段 246）。
struct FileRow {
    /// 行引用（模型行删除后自动失效）。
    rr: gtk::TreeRowReference,
    /// 上次写进去的**已传字节**。
    done: u64,
    /// 上次写进去的**状态**。
    state: XferState,
    /// 写过一次没有（第一次**一定要**写：行刚建出来还是空的）。
    written: bool,
}

/// 把一个**目录项**的文件清单同步成**子行**（阶段 246）。
///
/// ⚠️ **为什么是「同步」不是「追加」**：文件清单（计划）是**一次性**给全的
///   ⇒ 子行一次建齐 ⇒ 后面只改值（不新增行）⇒ 树不会越刷越长，
///   也不会把同一批文件列成好几遍。
///
/// ⚠️ **没变就不重写**：一个几千文件的目录，每 60ms 刷一次 ⇒ 只改真正
///   变了的那些（正在传的那一个）⇒ 不然白刷模型 ⇒ 主线程被拖死
///   （阶段 244 踩过的坑：整表重画把界面卡住）。
fn sync_file_rows(
    qu: &QueueUi,
    id: u64,
    parent_path: &gtk::TreePath,
    g: &super::worker::XferShared,
    src: &str,
    upload: bool,
) {
    let mut map = qu.file_rows.borrow_mut();
    let rows = map.entry(id).or_default();
    // 数量对不上 ⇒ 重建（第一次建 / 计划变了）
    if rows.len() != g.files.len() {
        for fr in rows.drain(..) {
            if let Some(p) = fr.rr.path() {
                if let Some(it) = qu.model.iter(&p) {
                    qu.model.remove(&it);
                }
            }
        }
        let Some(parent) = qu.model.iter(parent_path) else { return };
        for _ in g.files.iter() {
            let it = qu.model.append(Some(&parent));
            let path = qu.model.path(&it);
            rows.push(FileRow {
                rr: gtk::TreeRowReference::new(&qu.model, &path).expect("fresh row"),
                done: 0,
                state: XferState::Wait,
                written: false,
            });
        }
        // ⚠️ **第一次建好 ⇒ 展开父行**（用户点了「下载文件夹」就该**看得见**
        //   每个文件的进度）⇒ 只展开一次（用户手动折起来之后不再弹开）。
        let already = qu.expanded.borrow().contains(&id);
        if !already {
            qu.expanded.borrow_mut().insert(id);
            if let Some(vpath) = qu.filter.convert_child_path_to_path(parent_path) {
                qu.view.expand_row(&vpath, false);
            }
        }
    }
    let fail_color = crate::theme::state_hex(crate::theme::State::Err);
    for (i, f) in g.files.iter().enumerate() {
        let Some(fr) = rows.get_mut(i) else { continue };
        // ⚠️ **没变就不重写**（见上面的说明）
        if fr.written && fr.done == f.done && fr.state == f.state {
            continue;
        }
        fr.written = true;
        fr.done = f.done;
        fr.state = f.state;
        let Some(p) = fr.rr.path() else { continue };
        let Some(it) = qu.model.iter(&p) else { continue };
        let sz = if f.size > 0 {
            format!("{} / {}", human_size(f.done), human_size(f.size))
        } else {
            "-".into()
        };
        let state = short_state(f.state, f.msg.as_deref());
        let code = match f.state {
            XferState::Wait => ST_WAIT,
            XferState::Run => ST_RUN,
            XferState::Done => ST_DONE,
            XferState::Skip => ST_SKIP,
            XferState::Err => ST_ERR,
            XferState::Cancel => ST_CANCEL,
        };
        let fail = if f.state == XferState::Err {
            fail_color.to_string()
        } else {
            String::new()
        };
        let active = f.state == XferState::Run;
        // 明细（tooltip）：这个文件的**完整路径** ＋ 失败原因
        let full = if upload {
            crate::platform::localpath::join(src, &f.rel)
        } else {
            crate::util::path_join(src, &f.rel)
        };
        let detail = match (&f.state, &f.msg) {
            (XferState::Err | XferState::Done, Some(m)) if !m.is_empty() => format!("{full}\n{m}"),
            _ => full,
        };
        qu.model.set(
            &it,
            &[
                // ⚠️ **子行的方向列留空**：方向在父行上写着 ⇒ 重复一遍
                //   只是噪音（树的缩进已经说清层级了）。
                (QCOL_DIR as u32, &""),
                (QCOL_FILE as u32, &f.rel),
                (QCOL_PCT as u32, &f.pct()),
                (QCOL_SIZE as u32, &sz),
                (QCOL_SPEED as u32, &"-"),
                (QCOL_STATE as u32, &state),
                // ⚠️ **子行带父项的 id** ⇒ 右键「取消/删除/查看原因」
                //   作用在**整个目录项**上（没法只取消一个文件）。
                (QCOL_ID as u32, &id),
                (QCOL_FAIL as u32, &fail),
                (QCOL_ACTIVE as u32, &active),
                (QCOL_CODE as u32, &code),
                (QCOL_DETAIL as u32, &detail),
            ],
        );
    }
}

/// 取消选中行：运行中的置取消标志，等待中的直接标记取消。
fn cancel_selected(st: &Rc<PanelState>) {
    let ids: Vec<u64> = {
        let qu = st.queue_ui.borrow();
        let Some(qu) = qu.as_ref() else { return };
        let mut ids = Vec::new();
        for path in selected_model_paths(qu) {
            let Some(ti) = qu.model.iter(&path) else { continue };
            let id: u64 = qu.model.get(&ti, QCOL_ID);
            ids.push(id);
        }
        ids
    };
    let items = st.items.borrow();
    for it in items.iter() {
        if !ids.contains(&it.id) {
            continue;
        }
        let mut g = it.shared.lock().unwrap();
        match g.state {
            XferState::Run => {
                g.cancel = true;
                g.cancel_flag
                    .store(true, std::sync::atomic::Ordering::Relaxed);
            }
            XferState::Wait => {
                // 调度器仍会把它取出来跑；cancel=true 让 run_transfer
                // 开头立即退出，不会真的开始传
                g.cancel = true;
                g.state = XferState::Cancel;
            }
            _ => {}
        }
    }
    drop(items);
    flush(st);
}

/// 清除已完成/取消/失败的行与项。
fn clear_finished(st: &Rc<PanelState>) {
    let qu = st.queue_ui.borrow();
    let Some(qu) = qu.as_ref() else { return };
    let mut ids_to_remove: Vec<u64> = Vec::new();
    {
        let items = st.items.borrow();
        for it in items.iter() {
            let g = it.shared.lock().unwrap();
            if !matches!(g.state, XferState::Run | XferState::Wait) {
                ids_to_remove.push(it.id);
            }
        }
    }
    for id in &ids_to_remove {
        let rows = qu.rows.borrow();
        if let Some(rr) = rows.get(id) {
            if let Some(path) = rr.path() {
                if let Some(ti) = qu.model.iter(&path) {
                    qu.model.remove(&ti);
                }
            }
        }
        drop(rows);
        qu.rows.borrow_mut().remove(id);
        // ⚠️ **子行的引用也得清**（阶段 246）：行没了，引用留着就是野指针
        //   ⇒ 下次同 id 再来一批文件时会用旧引用 ⇒ 写到错的行上。
        qu.file_rows.borrow_mut().remove(id);
        qu.expanded.borrow_mut().remove(id);
    }
    st.items.borrow_mut().retain(|it| !ids_to_remove.contains(&it.id));
    flush(st);
}


/* ---------------- 右键菜单：取消 / 删除 / 清除已完成 ---------------- */

/// 选中项里**失败的那一条**（id ＋ 错误原文）。
///
/// ⚠️ 「查看原因」「复制错误」「重新传输」都只对**失败项**有意义
///   （审核 P2-4：「失败行提供『查看原因』『复制路径/错误』等低风险动作」）。
fn selected_failed(st: &Rc<PanelState>) -> Option<(u64, String)> {
    let qu = st.queue_ui.borrow();
    let qu = qu.as_ref()?;
    let mut ids = Vec::new();
    for path in selected_model_paths(qu) {
        let Some(ti) = qu.model.iter(&path) else { continue };
        ids.push(qu.model.get::<u64>(&ti, QCOL_ID));
    }
    drop(qu);
    let items = st.items.borrow();
    for it in items.iter() {
        if !ids.contains(&it.id) {
            continue;
        }
        let g = it.shared.lock().unwrap();
        if g.state == XferState::Err {
            let msg = g.msg.clone().unwrap_or_else(|| tr("错误").into());
            return Some((it.id, msg));
        }
    }
    None
}

/// 「重新传输」能不能用（**能不能用由三件事决定**）。
///
/// ⚠️ **审核 P2-4**：「仅在源、目标、连接仍有效时可用」⇒
///   · 选中的那一项**是失败的**；
///   · 那一项**还在队列里**（源、目标信息还在 ⇒ 知道该重传什么）；
///   · **连接还活着**（`conn_ok`）⇒ 否则重传立刻又失败。
/// ⇒ 不可用时菜单项**灰掉**，并在 tooltip 里**说明为什么**。
pub fn retry_availability(st: &Rc<PanelState>) -> (bool, String) {
    if !st.conn_ok.get() {
        return (
            false,
            tr("连接已经断了 —— 重新连上以后才能重新传输").to_string(),
        );
    }
    let qu = st.queue_ui.borrow();
    let Some(qu) = qu.as_ref() else {
        return (false, tr("队列还没建起来").to_string());
    };
    let mut ids = Vec::new();
    for path in selected_model_paths(qu) {
        let Some(ti) = qu.model.iter(&path) else { continue };
        ids.push(qu.model.get::<u64>(&ti, QCOL_ID));
    }
    drop(qu);
    let items = st.items.borrow();
    for it in items.iter() {
        if !ids.contains(&it.id) {
            continue;
        }
        let g = it.shared.lock().unwrap();
        if g.state != XferState::Err {
            continue;
        }
        if it.kind != XferKind::Transfer {
            return (
                false,
                tr("只有文件传输能重新传（建目录、删除不能重做）").to_string(),
            );
        }
        if it.src.is_empty() || it.dst_dir.is_empty() {
            return (
                false,
                tr("这一项的源或目标已经找不到了 —— 重新选一次文件吧").to_string(),
            );
        }
        return (true, String::new());
    }
    (
        false,
        tr("选中一个失败的传输项才能重新传输").to_string(),
    )
}

/// 重新传输选中的那一项（阶段 175 / UI-11）。
///
/// ⚠️ **执行前说明覆盖风险**（审核验收：「重试不会隐式覆盖文件」）：
///   先弹一个确认框说明「目标文件会被覆盖」⇒ 用户点了才继续。
/// ⚠️ **不自动重试**：失败了就摆在那儿，用户决定要不要重来 ⇒ 程序**不会**
///   自己偷偷再传一遍。
/// ⚠️ 真正提交时走**既有**的 `submit_transfers` ⇒ 冲突预检照旧会问
///   （覆盖 / 跳过 / 逐项）⇒ 不会悄悄盖掉文件。
fn retry_selected(st: &Rc<PanelState>) {
    let (ok, why) = retry_availability(st);
    if !ok {
        super::dialogs::info(st.topwin().as_ref(), tr("不能重新传输"), &why);
        return;
    }
    // 找到那一项的源 / 目标 / 方向
    let Some((id, _)) = selected_failed(st) else { return };
    let Some((src, dst_dir, upload)) = (
        {
            let items = st.items.borrow();
            let mut found = None;
            for it in items.iter() {
                if it.id == id {
                    found = Some((it.src.clone(), it.dst_dir.clone(), it.upload));
                    break;
                }
            }
            found
        }
    ) else {
        return;
    };
    let st2 = Rc::clone(st);
    let msg = trf!(
        "重新传这一项：\n{src} → {dst}\n\n目标位置已经有同名文件的话会被覆盖。确定继续吗？",
        src = src,
        dst = dst_dir
    );
    super::dialogs::confirm_title(
        st.topwin().as_ref(),
        tr("重新传输"),
        &msg,
        tr("重新传输"),
        move |yes| {
            if !yes {
                return;
            }
            super::retry_transfer(&st2, &src, &dst_dir, upload);
        },
    );
}

/// 选中行里各状态的统计（决定菜单项可用性）。
fn selected_states(st: &Rc<PanelState>) -> (bool, bool, bool, bool) {
    // (有选中, 有运行中, 有等待中, 有可删除的已结束项)
    let qu = st.queue_ui.borrow();
    let Some(qu) = qu.as_ref() else { return (false, false, false, false) };
    let mut ids = Vec::new();
    for path in selected_model_paths(qu) {
        let Some(ti) = qu.model.iter(&path) else { continue };
        ids.push(qu.model.get::<u64>(&ti, QCOL_ID));
    }
    drop(qu);
    let items = st.items.borrow();
    let mut any = false;
    let mut running = false;
    let mut waiting = false;
    let mut finished = false;
    for it in items.iter() {
        if !ids.contains(&it.id) {
            continue;
        }
        any = true;
        let g = it.shared.lock().unwrap();
        match g.state {
            XferState::Run => running = true,
            XferState::Wait => waiting = true,
            _ => finished = true,
        }
    }
    (any, running, waiting, finished)
}

fn install_context_menu(st: &Rc<PanelState>, view: &gtk::TreeView) {
    let pop = crate::menu::popover(view);
    let vb = crate::menu::body();

    let b_cancel = crate::menu::item("process-stop-symbolic", tr("取消"), None);
    crate::menu::danger(&b_cancel);
    {
        let st2 = Rc::clone(st);
        let pop2 = pop.clone();
        b_cancel.connect_clicked(move |_| {
            cancel_selected(&st2);
            pop2.popdown();
        });
    }
    vb.append(&b_cancel);

    let b_remove = crate::menu::item("edit-delete-symbolic", tr("删除"), None);
    crate::menu::danger(&b_remove);
    {
        let st2 = Rc::clone(st);
        let pop2 = pop.clone();
        b_remove.connect_clicked(move |_| {
            remove_selected(&st2);
            pop2.popdown();
        });
    }
    vb.append(&b_remove);

    // ---- 失败项的动作（阶段 175 / UI-11）----
    //
    // ⚠️ **都是低风险动作**：「查看原因」「复制错误」只是读。
    //   「重新传输」是**独立子项**（不是「删除」那种顺手就干的）⇒
    //   它**单独确认**，而且**不隐式覆盖**（走既有的冲突预检）。
    let b_reason = crate::menu::item("dialog-information-symbolic", tr("查看原因"), None);
    {
        let st2 = Rc::clone(st);
        let pop2 = pop.clone();
        b_reason.connect_clicked(move |_| {
            if let Some((_, msg)) = selected_failed(&st2) {
                super::dialogs::info(st2.topwin().as_ref(), tr("失败原因"), &msg);
            }
            pop2.popdown();
        });
    }
    vb.append(&b_reason);

    let b_copy = crate::menu::item("edit-copy-symbolic", tr("复制错误"), None);
    {
        let st2 = Rc::clone(st);
        let pop2 = pop.clone();
        b_copy.connect_clicked(move |_| {
            if let Some((_, msg)) = selected_failed(&st2) {
                let top = st2.topwin();
                if let Some(w) = top.as_ref() {
                    w.clipboard().set_text(&msg);
                }
            }
            pop2.popdown();
        });
    }
    vb.append(&b_copy);

    let b_retry = crate::menu::item("view-refresh-symbolic", tr("重新传输"), None);
    {
        let st2 = Rc::clone(st);
        let pop2 = pop.clone();
        b_retry.connect_clicked(move |_| {
            pop2.popdown();
            retry_selected(&st2);
        });
    }
    vb.append(&b_retry);

    vb.append(&crate::menu::sep());

    let b_clear = crate::menu::item("edit-clear-all-symbolic", tr("清除已完成"), None);
    {
        let st2 = Rc::clone(st);
        let pop2 = pop.clone();
        b_clear.connect_clicked(move |_| {
            clear_finished(&st2);
            pop2.popdown();
        });
    }
    vb.append(&b_clear);
    pop.set_child(Some(&vb));

    let st = Rc::clone(st);
    let gesture = gtk::GestureClick::new();
    gesture.set_button(3);
    let view2 = view.clone();
    let (cancel_btn, remove_btn) = (b_cancel.clone(), b_remove.clone());
    let (reason_btn, copy_btn, retry_btn) = (b_reason.clone(), b_copy.clone(), b_retry.clone());
    gesture.connect_pressed(move |g, _n, x, y| {
        if g.current_button() != 3 {
            return;
        }
        // 点在未选中的行上时，先选中它（文件面板同款惯例）
        if let Some((Some(path), _, _, _)) = view2.path_at_pos(x as i32, y as i32) {
            let sel = view2.selection();
            if !sel.path_is_selected(&path) {
                sel.unselect_all();
                sel.select_path(&path);
            }
        }
        // 按选中项状态启停菜单项
        let (any, running, waiting, finished) = selected_states(&st);
        cancel_btn.set_sensitive(any && (running || waiting));
        // 运行中的项不允许删除（进度行还在被 worker 刷新）；
        // 等待中的删除 = 标记取消后立即移除行
        remove_btn.set_sensitive(any && !running);
        let _ = finished;
        // ⚠️ **阶段 175 / UI-11**：失败项的动作 —— 不可用时**灰掉**，
        //   并在 tooltip 里**说明为什么**（审核验收：「不可用时按钮灰掉
        //   并说明原因」）。
        let failed = selected_failed(&st).is_some();
        reason_btn.set_sensitive(failed);
        copy_btn.set_sensitive(failed);
        let (can_retry, why) = retry_availability(&st);
        retry_btn.set_sensitive(can_retry);
        retry_btn.set_tooltip_text(Some(&why));
        pop.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
        pop.popup();
    });
    view.add_controller(gesture);
}

/// 删除选中行：等待中的先标记取消（worker 轮到时快速跳过）再移除；
/// 运行中的不可删（菜单已禁用，这里防御性跳过）。
fn remove_selected(st: &Rc<PanelState>) {
    let qu = st.queue_ui.borrow();
    let Some(qu) = qu.as_ref() else { return };
    let mut ids: Vec<u64> = Vec::new();
    for path in selected_model_paths(qu) {
        let Some(ti) = qu.model.iter(&path) else { continue };
        ids.push(qu.model.get::<u64>(&ti, QCOL_ID));
    }
    drop(qu);

    let mut removed: Vec<u64> = Vec::new();
    {
        let items = st.items.borrow();
        for it in items.iter() {
            if !ids.contains(&it.id) {
                continue;
            }
            let mut g = it.shared.lock().unwrap();
            match g.state {
                XferState::Run => continue, // 防御：运行中不删
                XferState::Wait => {
                    // 未开始的直接作废：worker 轮到时按取消跳过
                    g.cancel = true;
                    g.cancel_flag
                        .store(true, std::sync::atomic::Ordering::Relaxed);
                    g.state = XferState::Cancel;
                }
                _ => {}
            }
            removed.push(it.id);
        }
    }
    if removed.is_empty() {
        return;
    }
    let qu = st.queue_ui.borrow();
    let Some(qu) = qu.as_ref() else { return };
    for id in &removed {
        let rows = qu.rows.borrow();
        if let Some(rr) = rows.get(id) {
            if let Some(path) = rr.path() {
                if let Some(ti) = qu.model.iter(&path) {
                    qu.model.remove(&ti);
                }
            }
        }
        drop(rows);
        qu.rows.borrow_mut().remove(id);
        // ⚠️ **子行的引用也得清**（阶段 246）：见 clear_finished 的说明
        qu.file_rows.borrow_mut().remove(id);
        qu.expanded.borrow_mut().remove(id);
    }
    drop(qu);
    st.items.borrow_mut().retain(|it| !removed.contains(&it.id));
    flush(st);
}

/* ---------------- 短文案 ＋ 明细（阶段 244） ---------------- */

/// 状态列的**短文案**。
///
/// ⚠️ **为什么不能放错误原文**（用户 2026-12-25：「状态列太长了……超时就显示
///    『超时』就行了」）：失败原因可能是一整句「读取 /root/xxx.tar.gz 失败:
///    Timeout」⇒ 状态列被撑开 ⇒ 整个窗口「畸形的长」⇒ 一眼扫过去全是字、
///    看不出状态。⇒ 这里只给短词；完整原因进 tooltip（＋右键「查看原因」）。
fn short_state(state: XferState, msg: Option<&str>) -> String {
    match state {
        XferState::Done => {
            // ⚠️ **完成附注（「已校验 SHA-1」）不进状态列**：状态列只放状态
            //    （用户 2026-12-25：「状态里面不需要显示文件名吧」同一个口径）
            //    ⇒ 附注放 tooltip（明细列）里。
            let _ = msg;
            tr("完成").to_string()
        }
        XferState::Skip => tr("已跳过").to_string(),
        XferState::Err => {
            if msg.map_or(false, is_timeout_msg) {
                tr("超时").to_string()
            } else {
                tr("失败").to_string()
            }
        }
        XferState::Cancel => tr("已取消").to_string(),
        // ⚠️ **只放状态，不放文件名**（用户 2026-12-25：「状态里面不需要显示
        //    文件名吧」）⇒ 文件名已经在**文件列**里了 ⇒ 状态列放一遍是重复，
        //    而且那一格窄（90px）⇒ 放不下还是省略号。
        XferState::Run => tr("传输中").to_string(),
        XferState::Wait => tr("等待").to_string(),
    }
}

/// 失败原因是不是「超时」这一类。
///
/// ⚠️ **为什么把超时单列**：超时和别的失败不一样 —— 超时往往是**链路慢**
///    （不是文件有问题）⇒ 一眼能分清「该等/该调并发/该重试」还是
///    「该改权限/重新选文件」。
fn is_timeout_msg(msg: &str) -> bool {
    msg.contains("Timeout") || msg.contains("超时") || msg.contains("没有响应")
}

/// 传输项的**显示文件名**（不带目录）。
///
/// ⚠️ **上传与下载的路径语义不同**：上传的源是**本地**路径（Windows 上是
///    `C:\dir\a.txt`）⇒ 得用本地语义取名；下载/建目录/删除的源是**远端**
///    POSIX 路径 ⇒ 用 POSIX 语义取名（取错了会把整条路径显示出来）。
fn display_name(kind: XferKind, upload: bool, src: &str) -> String {
    let local = match kind {
        XferKind::Transfer => upload,
        XferKind::MirrorUpload => true,
        _ => false,
    };
    if local {
        crate::platform::localpath::basename(src)
    } else {
        path_basename(src).to_string()
    }
}

/// 指针下的那一行的**明细**（完整路径 ＋ 失败原因）⇒ tooltip。
pub fn row_detail(view: &gtk::TreeView, x: f64, y: f64) -> Option<String> {
    let (path, _col, _cx, _cy) = view.path_at_pos(x as i32, y as i32)?;
    let path = path?;
    let filter = view.model()?.downcast::<gtk::TreeModelFilter>().ok()?;
    // ⚠️ path_at_pos 给的是**视图**路径（视图的模型是 filter）⇒ 要转模型路径
    let model_path = filter.convert_path_to_child_path(&path)?;
    let model = filter.model();
    let it = model.iter(&model_path)?;
    let detail: String = model.get(&it, QCOL_DETAIL);
    if detail.is_empty() { None } else { Some(detail) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 超时只显示短词() {
        assert_eq!(
            short_state(XferState::Err, Some("读取 /root/a.tar.gz 失败: Timeout")),
            tr("超时")
        );
        assert_eq!(short_state(XferState::Err, Some("权限不足")), tr("失败"));
        assert_eq!(short_state(XferState::Err, None), tr("失败"));
    }

    #[test]
    fn 超时能认出来() {
        assert!(is_timeout_msg("读取 /root/a.tar.gz 失败: Timeout"));
        assert!(is_timeout_msg("服务器 60 秒没有响应，已中止"));
        assert!(is_timeout_msg("连接超时"));
        assert!(!is_timeout_msg("权限不足"));
    }

    #[test]
    fn 状态列不长() {
        // 失败原因再长，状态列也只放短词（不然表会被撑开）
        let long = "读取 /root/very-long-name-xxxxx.tar.gz 失败: Timeout";
        let s = short_state(XferState::Err, Some(long));
        assert!(s.chars().count() <= 4, "状态列文案太长：{s}");
    }

    #[test]
    fn 状态列里没有文件名() {
        // 传输中也不该冒出文件名（文件列已经有了）
        assert_eq!(short_state(XferState::Run, None), tr("传输中"));
        assert_eq!(short_state(XferState::Wait, None), tr("等待"));
    }

    #[test]
    fn 文件名只取名字() {
        assert_eq!(
            display_name(XferKind::Transfer, false, "/root/app-1.2.3.tar.gz"),
            "app-1.2.3.tar.gz"
        );
        // 上传的源是本地路径（本地语义取名）
        assert_eq!(
            display_name(XferKind::Transfer, true, "/home/u/a.txt"),
            "a.txt"
        );
    }

    /// 目录项的**大小列**写「几个文件」（阶段 246）。
    ///
    /// ⚠️ **为什么不是字节**：目录进度按**完成的文件数**算 ⇒ 大小列
    ///   写「3/12 个文件」⇒ 用户一眼知道还剩几个。
    #[test]
    fn 目录的大小列写文件数() {
        let shared = crate::panel::worker::XferShared::new();
        let mut g = shared.lock().unwrap();
        g.is_dir = true;
        g.files = (0..3)
            .map(|i| crate::panel::worker::XferFile {
                rel: format!("f{i}"),
                name: format!("f{i}"),
                size: 100,
                done: 0,
                state: XferState::Wait,
                msg: None,
            })
            .collect();
        assert_eq!(item_size_text(&g), trf!("{d}/{n} 个文件", d = 0, n = 3));
        g.files[0].state = XferState::Done;
        assert_eq!(item_size_text(&g), trf!("{d}/{n} 个文件", d = 1, n = 3));
        // ⚠️ **单文件那一路还是字节**
        g.is_dir = false;
        g.done = 10;
        g.total = 100;
        assert_eq!(item_size_text(&g), format!("{} / {}", human_size(10), human_size(100)));
    }

    /// 筛选档决定哪些行看得见（阶段 246 的树也要按它走）。
    #[test]
    fn 筛选档决定看不看得见() {
        FILTER_MODE.with(|c| c.set(FILTER_ALL));
        assert!(code_visible(ST_RUN));
        assert!(code_visible(ST_DONE));
        FILTER_MODE.with(|c| c.set(FILTER_RUNNING));
        assert!(code_visible(ST_RUN));
        assert!(code_visible(ST_WAIT));
        assert!(!code_visible(ST_DONE));
        FILTER_MODE.with(|c| c.set(FILTER_FAILED));
        assert!(code_visible(ST_ERR));
        assert!(!code_visible(ST_RUN));
        FILTER_MODE.with(|c| c.set(FILTER_ALL));
    }
}
