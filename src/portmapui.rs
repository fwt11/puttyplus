//! 端口映射清单窗口（阶段 237）：**全局一份**的端口映射清单的增删改，
//! 以及把清单里的一条**落地**到某个会话 / 某条连接的配置。
//!
//! 入口：
//! - 顶栏那颗「端口映射…」按钮；
//! - 「工具 → 端口映射…」；
//! - 「＋」新建菜单里的「端口映射…」。
//!
//! ## 为什么要有这个窗口
//!
//! 代理清单（阶段 219）与数据库清单（阶段 222）都是全局一份 ⇒ 同一份东西
//! 不用抄 N 遍。端口映射以前只存在**每条连接**的配置里 ⇒ 堡垒机那套
//! 「本地 8080 → 内网 80」每台服务器都要手抄一遍。
//!
//! ⇒ 现在：清单全局一份 ⇒ 选一条 → 「现在启用」（当前会话立刻起这条
//! 转发）或「保存到连接配置」（写进那条连接，下次连接自动带上）。
//!
//! ## 形状
//!
//! 照数据库清单（`src/dbmgr.rs`）：说明行 ＋ 「通过会话」下拉 ＋ 列表
//! ＋ 错误提示行 ＋ 按钮条。
//! ⚠️ **错误提示留在窗口里**（窗口不关）—— 出错时用户要能当场改。

use std::cell::RefCell;
use std::rc::Rc;

use gtk::prelude::*;

use crate::backend::forward::FwdRule;
use crate::i18n::tr;
use crate::panel::worker::WorkerCmd;
use crate::portmaps::{self, PortMapEntry};
use crate::trf;

thread_local! {
    /// 打开时预选哪条会话（会话键）。
    static PREFER: RefCell<Option<String>> = const { RefCell::new(None) };
    /// 已经建好的窗口的零件（冒烟断言用）。
    static UI: RefCell<Option<PortMapUi>> = const { RefCell::new(None) };
    /// 已建好的窗口的**刷新动作**（外部也能叫它刷新）。
    static REFRESH: RefCell<Option<Rc<dyn Fn()>>> = const { RefCell::new(None) };
}

/// 窗口里要留给冒烟看的零件。
pub struct PortMapUi {
    /// 列表（每行一个清单项）。
    pub list: gtk::ListBox,
    /// 提示行（出错时写原因）。
    pub err: gtk::Label,
    /// 会话下拉。
    pub combo: gtk::ComboBoxText,
    /// 会话下拉里有几条（自己记着：ComboBoxText 的 model() 是 TreeModel，
    /// 不好数）。
    ///
    /// ⚠️ **必须用 `Rc<Cell<usize>>`**：刷新那边拿到的是**克隆**⇒ 要是
    ///   裸 `Cell`（值类型），改的就是副本 ⇒ 计数永远停在 0（阶段 238 修）。
    pub sessions: Rc<std::cell::Cell<usize>>,
}

/// 一条清单项在**选中的会话**里当前是什么状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MapState {
    /// 会话里没有这条
    NotEnabled,
    /// 在、开着、正在监听
    Enabled,
    /// 在、开着，但没在监听
    EnabledNotRunning,
    /// 在，但被停用了
    Disabled,
    /// 在，启动失败（原因在 `FwdView::err` 里）
    Failed,
}

impl MapState {
    /// 状态列上写的那几个字（**给用户看**的）。
    pub fn label(self) -> String {
        match self {
            MapState::NotEnabled => tr("未启用").to_string(),
            MapState::Enabled => tr("已启用").to_string(),
            MapState::EnabledNotRunning => tr("已启用（未在运行）").to_string(),
            MapState::Disabled => tr("已停用").to_string(),
            MapState::Failed => tr("启动失败").to_string(),
        }
    }
}

/// 在会话当前的转发集合里，找到**与这条清单项对应**的那一条。
///
/// ⚠️ **按语义匹配，不按字符串比**：会话里的规则可能来自连接配置
///   （手写成 `L:8080:db:80`，监听地址省略）⇒ 跟清单里的
///   `L:127.0.0.1:8080:db:80` 比字符串会判成两条 ⇒ 用户看到「未启用」，
///   其实那条早就在跑。
pub fn match_view<'a>(
    entry: &PortMapEntry,
    views: &'a [crate::panel::worker::FwdView],
) -> Option<&'a crate::panel::worker::FwdView> {
    views.iter().find(|v| {
        crate::backend::forward::parse_rules(&v.key)
            .iter()
            .any(|r| crate::backend::forward::same_rule(r, &entry.rule))
    })
}

/// 这条清单项在会话里当前是什么状态（**纯函数** ⇒ 单测能钉住）。
pub fn state_of(
    entry: &PortMapEntry,
    views: &[crate::panel::worker::FwdView],
) -> MapState {
    let Some(v) = match_view(entry, views) else {
        return MapState::NotEnabled;
    };
    if v.err.is_some() {
        return MapState::Failed;
    }
    if !v.enabled {
        return MapState::Disabled;
    }
    if v.active {
        MapState::Enabled
    } else {
        MapState::EnabledNotRunning
    }
}

/// 清单窗口开着就刷一遍（**会话里的转发变了** ⇒ 状态列要跟着变）。
///
/// ⚠️ **为什么需要**：状态列说的是「这条在**选中的会话**里启用了没有」
///   ⇒ 会话那边启停一条规则，这个窗口必须跟着变（不然用户看着还是旧的
///   「未启用」，又去点一次「现在启用」⇒ 撞「该转发已存在」）。
pub fn refresh_if_open() {
    let f = REFRESH.with(|r| r.borrow().clone());
    if let Some(f) = f {
        f();
    }
}

/// 防重入的小守卫（刷新里会动下拉 ⇒ 下拉的 changed 又会调刷新）。
struct Reentry(Rc<std::cell::Cell<bool>>);

impl Reentry {
    fn new(f: Rc<std::cell::Cell<bool>>) -> Self {
        f.set(true);
        Reentry(f)
    }
}

impl Drop for Reentry {
    fn drop(&mut self) {
        self.0.set(false);
    }
}

/// 打开端口映射清单窗口（**工具窗**：同类只开一个 ＋ 记尺寸）。
///
/// `prefer` = 想预选哪条会话（会话键）。
pub fn open(parent: Option<&gtk::Window>, prefer: Option<String>) {
    PREFER.with(|p| *p.borrow_mut() = prefer.clone());
    // 父窗口是**模态**的 ⇒ 说明是从某个模态对话框里点进来的
    let parent = crate::windows::parent_of(parent);
    let from_modal = parent.as_ref().map(|p| p.is_modal()).unwrap_or(false);
    let build_parent = parent.clone();
    let win = crate::windows::open_or_focus(crate::windows::ToolKind::PortMaps, move || {
        build(build_parent.as_ref())
    });
    // ⚠️ **已经开着**（先前从别的入口开过）⇒ open_or_focus 只是聚焦它，
    //    压根没跑建窗口那段 ⇒ 得在这里把它升级成模态。
    if from_modal {
        if let Some(p) = parent.as_ref() {
            escalate_modal(&win, p);
        }
    }
}

/// 把清单窗口**升级成模态**（从模态对话框里打开时用）。
///
/// ⚠️ 同代理管理器：父对话框被关掉 ⇒ 必须把模态摘掉（否则整个程序像卡住）。
fn escalate_modal(win: &gtk::Window, modal_parent: &gtk::Window) {
    win.set_transient_for(Some(modal_parent));
    win.set_modal(true);
    let weak = win.downgrade();
    modal_parent.connect_destroy(move |_| {
        let Some(w) = weak.upgrade() else { return };
        w.set_modal(false);
        if let Some(main) = crate::windows::parent_of(None) {
            w.set_transient_for(Some(&main));
        }
    });
}

/// 建窗口（只在第一次打开时跑）。
fn build(parent: Option<&gtk::Window>) -> gtk::Window {
    let dlg = gtk::Window::new();
    dlg.set_title(Some(crate::windows::ToolKind::PortMaps.title()));
    if let Some(p) = parent {
        dlg.set_transient_for(Some(p));
    }
    let (w, h) = crate::settings::window_size("portmaps").unwrap_or((760, 520));
    dlg.set_default_size(w, h);

    // ⚠️ 回调只抓**弱引用**（窗口 → 按钮 → 闭包 → 窗口 的环要避免）
    let me_weak = dlg.downgrade();

    let vbox = gtk::Box::new(gtk::Orientation::Vertical, 8);
    vbox.set_margin_top(12);
    vbox.set_margin_bottom(12);
    vbox.set_margin_start(12);
    vbox.set_margin_end(12);

    let hint = gtk::Label::new(Some(tr(
        "端口映射清单。全局一份，任何会话都能用。\n\
         「状态」列显示这条在下面选中的会话里启用了没有；\n\
         选一条可以「现在启用」（当前会话立刻起这条转发）或「停用」，\n\
         也可以「保存到连接配置」（写进那条连接，下次连接自动带上）。",
    )));
    hint.add_css_class("dim-label");
    hint.set_xalign(0.0);
    hint.set_wrap(true);
    hint.set_max_width_chars(64);
    vbox.append(&hint);

    // ---- 会话行 ----
    let srow = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let slabel = gtk::Label::new(Some(tr("通过会话")));
    slabel.set_xalign(0.0);
    let combo = gtk::ComboBoxText::new();
    combo.set_hexpand(true);
    combo.set_tooltip_text(Some(tr(
        "这条映射作用在哪条已打开的 SSH 会话上（转发跑在应用自己那条连接上）。",
    )));
    srow.append(&slabel);
    srow.append(&combo);
    vbox.append(&srow);

    let sess_hint = gtk::Label::new(Some(tr(
        "还没有打开的 SSH 会话——先连一台服务器，再回来启用映射。",
    )));
    sess_hint.add_css_class("dim-label");
    sess_hint.set_xalign(0.0);
    sess_hint.set_wrap(true);
    sess_hint.set_max_width_chars(64);
    sess_hint.set_visible(false);
    vbox.append(&sess_hint);

    // ---- 列表 ----
    let list = gtk::ListBox::new();
    list.set_selection_mode(gtk::SelectionMode::Single);
    list.set_vexpand(true);
    vbox.append(&list);

    // ---- 提示行（出错时显示原因，窗口不关） ----
    let err = gtk::Label::new(Some(""));
    err.add_css_class("dim-label");
    err.set_xalign(0.0);
    err.set_wrap(true);
    err.set_max_width_chars(64);
    vbox.append(&err);

    // ---- 按钮条 ----
    let btns = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let b_enable = gtk::Button::with_label(tr("现在启用"));
    b_enable.add_css_class("suggested-action");
    b_enable.set_tooltip_text(Some(tr(
        "在下面选中的会话上立刻起这条转发（进程内，连接断了就没了）。",
    )));
    let b_save_cfg = gtk::Button::with_label(tr("保存到连接配置"));
    b_save_cfg.set_tooltip_text(Some(tr(
        "把这条映射写进选中的那条连接的配置（追加，不动它已有的规则）\n\
         下次连接自动带上。",
    )));
    let b_disable = gtk::Button::with_label(tr("停用"));
    b_disable.set_tooltip_text(Some(tr(
        "停用这条转发（规则留在会话里，可以再启用）。\n\
         从连接配置带过来的规则，重新连接后还会自动带上。",
    )));
    let b_new = gtk::Button::with_label(tr("新建…"));
    let b_edit = gtk::Button::with_label(tr("修改…"));
    let b_del = gtk::Button::with_label(tr("删除"));
    btns.append(&b_enable);
    btns.append(&b_disable);
    btns.append(&b_save_cfg);
    btns.append(&b_new);
    btns.append(&b_edit);
    btns.append(&b_del);
    vbox.append(&btns);

    dlg.set_child(Some(&vbox));

    // ---- 快照（刷新时认的是**名字**，不是行号） ----
    let sessions: Rc<RefCell<Vec<(String, Rc<crate::panel::PanelState>)>>> =
        Rc::new(RefCell::new(Vec::new()));
    let snapshot: Rc<RefCell<Vec<PortMapEntry>>> = Rc::new(RefCell::new(Vec::new()));
    // ⚠️ **防重入**：刷新里会重建会话下拉 ⇒ 下拉的 changed 又会调刷新
    let in_refresh: Rc<std::cell::Cell<bool>> = Rc::new(std::cell::Cell::new(false));

    // ---- 选中的会话当前有哪些转发（状态列与按钮都要看它） ----
    let session_views: Rc<dyn Fn() -> Vec<crate::panel::worker::FwdView>> = {
        let combo = combo.clone();
        let sessions = sessions.clone();
        Rc::new(move || {
            combo
                .active_id()
                .and_then(|k| {
                    sessions
                        .borrow()
                        .iter()
                        .find(|(kk, _)| kk.as_str() == k.as_str())
                        .map(|(_, st)| st.fwd_views.borrow().clone())
                })
                .unwrap_or_default()
        })
    };

    // ---- 当前选中的那条清单项 ----
    let selected_entry: Rc<dyn Fn() -> Option<PortMapEntry>> = {
        let list = list.clone();
        let snapshot = snapshot.clone();
        Rc::new(move || {
            let row = list.selected_row()?;
            let idx = row.index();
            if idx < 0 {
                return None;
            }
            snapshot.borrow().get(idx as usize).cloned()
        })
    };

    // ---- 当前选中的那条会话 ----
    let selected_session: Rc<dyn Fn() -> Option<Rc<crate::panel::PanelState>>> = {
        let combo = combo.clone();
        let sessions = sessions.clone();
        Rc::new(move || {
            let key = combo.active_id()?.to_string();
            sessions
                .borrow()
                .iter()
                .find(|(k, _)| *k == key)
                .map(|(_, st)| Rc::clone(st))
        })
    };

    // ---- 按钮可用性（「停用」只在「选中的那条在会话里开着」时可点） ----
    let update_buttons: Rc<dyn Fn()> = {
        let list = list.clone();
        let snapshot = snapshot.clone();
        let session_views = session_views.clone();
        let b_disable = b_disable.clone();
        Rc::new(move || {
            let sel = {
                let idx = list.selected_row().map(|r| r.index()).unwrap_or(-1);
                if idx >= 0 {
                    snapshot.borrow().get(idx as usize).cloned()
                } else {
                    None
                }
            };
            let on = match sel {
                Some(e) => matches!(
                    state_of(&e, &session_views()),
                    MapState::Enabled | MapState::EnabledNotRunning
                ),
                None => false,
            };
            b_disable.set_sensitive(on);
        })
    };

    // ---- 刷新（会话下拉 + 列表） ----
    let refresh: Rc<dyn Fn()> = {
        let list = list.clone();
        let combo = combo.clone();
        let sess_hint = sess_hint.clone();
        let b_enable = b_enable.clone();
        let b_save_cfg = b_save_cfg.clone();
        let b_disable = b_disable.clone();
        let snapshot = snapshot.clone();
        let sessions = sessions.clone();
        let session_views = session_views.clone();
        let update_buttons = update_buttons.clone();
        let in_refresh = in_refresh.clone();
        Rc::new(move || {
            let _guard = Reentry::new(in_refresh.clone());
            // ---- 会话下拉：只列**已打开的 SSH 会话** ----
            let prev = combo.active_id().map(|s| s.to_string());
            combo.remove_all();
            let live: Vec<(String, Rc<crate::panel::PanelState>)> = crate::tabs::live_sessions()
                .into_iter()
                .filter(|(_, st)| st.opts.is_ssh())
                .map(|(k, st)| (k, st))
                .collect();
            for (k, st) in &live {
                let label = st
                    .opts
                    .title
                    .clone()
                    .filter(|t| !t.is_empty())
                    .unwrap_or_else(|| {
                        format!("{}@{}:{}", st.opts.user, st.opts.host, st.opts.port)
                    });
                combo.append(Some(k), &label);
            }
            *sessions.borrow_mut() = live.clone();
            let prefer = PREFER.with(|p| p.borrow().clone());
            let has = |k: &str| live.iter().any(|(s, _)| s == k);
            let want = prev
                .filter(|k| has(k))
                .or(prefer.filter(|k| has(k)))
                .or_else(|| {
                    crate::tabs::current_panel_state()
                        .map(|st| crate::backend::dbstore::session_key(&st.opts))
                        .filter(|k| has(k))
                })
                .or_else(|| live.first().map(|(k, _)| k.clone()));
            match want {
                Some(k) => {
                    combo.set_active_id(Some(&k));
                }
                None => combo.set_active(None),
            }
            let none = live.is_empty();
            if let Some(ui) = UI.with(|u| u.borrow().as_ref().map(|ui| ui.sessions.clone())) {
                ui.set(live.len());
            }
            sess_hint.set_visible(none);
            b_enable.set_sensitive(!none);
            b_save_cfg.set_sensitive(!none);

            // ---- 选中的会话当前有哪些转发（状态列看它） ----
            let views = session_views();

            // ---- 列表（记住原来选中哪条，刷新后尽量还选它） ----
            let keep = {
                let idx = list.selected_row().map(|r| r.index()).unwrap_or(-1);
                if idx >= 0 {
                    snapshot
                        .borrow()
                        .get(idx as usize)
                        .map(|e| e.name.clone())
                } else {
                    None
                }
            };
            while let Some(child) = list.first_child() {
                list.remove(&child);
            }
            let entries = portmaps::load();
            if entries.is_empty() {
                let row = gtk::ListBoxRow::new();
                let l = gtk::Label::new(Some(tr("还没有保存的端口映射。点「新建…」加一个。")));
                l.add_css_class("dim-label");
                l.set_margin_top(12);
                l.set_margin_bottom(12);
                row.set_child(Some(&l));
                list.append(&row);
            }
            let mut restore: Option<i32> = None;
            for (i, e) in entries.iter().enumerate() {
                let row = gtk::ListBoxRow::new();
                let hb = gtk::Box::new(gtk::Orientation::Horizontal, 12);
                hb.set_margin_top(4);
                hb.set_margin_bottom(4);
                let name = gtk::Label::new(Some(&e.name));
                name.set_xalign(0.0);
                name.set_size_request(170, -1);
                let kind = gtk::Label::new(Some(e.kind_name()));
                kind.set_xalign(0.0);
                kind.set_size_request(60, -1);
                let target = e.target();
                let addr = gtk::Label::new(Some(&format!(
                    "{} → {}",
                    e.listen(),
                    if target.is_empty() {
                        tr("（SOCKS）")
                    } else {
                        &target
                    }
                )));
                addr.set_xalign(0.0);
                addr.set_hexpand(true);
                // ---- 状态列：这条在**选中的会话**里启用了没有 ----
                let state = state_of(e, &views);
                let status = gtk::Label::new(Some(&state.label()));
                status.set_xalign(0.0);
                status.set_size_request(96, -1);
                match state {
                    MapState::Enabled => {}
                    MapState::Failed => {
                        status.add_css_class("pp-error");
                    }
                    _ => {
                        status.add_css_class("dim-label");
                    }
                }
                hb.append(&name);
                hb.append(&kind);
                hb.append(&status);
                hb.append(&addr);
                row.set_child(Some(&hb));
                list.append(&row);
                if keep.as_deref() == Some(e.name.as_str()) {
                    restore = Some(i as i32);
                }
            }
            if let Some(i) = restore {
                if let Some(row) = list.row_at_index(i) {
                    list.select_row(Some(&row));
                }
            }
            *snapshot.borrow_mut() = entries;
            // ---- 按钮可用性跟着「选中的那条 + 会话」变 ----
            update_buttons();
        })
    };
    // ⚠️ **先登记，再刷新**（刷新会把会话数写进这个 Cell ⇒ 登记晚了
    //   第一次的会话数就丢了）
    UI.with(|u| {
        *u.borrow_mut() = Some(PortMapUi {
            list: list.clone(),
            err: err.clone(),
            combo: combo.clone(),
            sessions: Rc::new(std::cell::Cell::new(0)),
        });
    });
    refresh();

    // ---- 会话下拉换了会话 ⇒ 状态列要重算 ----
    {
        let combo = combo.clone();
        let refresh = refresh.clone();
        let in_refresh = in_refresh.clone();
        combo.connect_changed(move |_| {
            // ⚠️ **刷新自己也会动下拉** ⇒ 这里要防重入
            if in_refresh.get() {
                return;
            }
            refresh();
        });
    }

    // ---- 选中哪一行变了 ⇒ 「停用」的可点性要跟着变 ----
    {
        let list = list.clone();
        let update_buttons = update_buttons.clone();
        list.connect_row_selected(move |_, _| update_buttons());
    }

    // ---- 外部（会话里的转发变了）也能叫它刷新 ----
    REFRESH.with(|r| *r.borrow_mut() = Some(Rc::clone(&refresh)));

    // ---- 现在启用 ----
    {
        let b = b_enable.clone();
        let selected_entry = selected_entry.clone();
        let selected_session = selected_session.clone();
        let err = err.clone();
        b.connect_clicked(move |_| {
            let Some(e) = selected_entry() else {
                err.set_text(&tr("先在列表里选一条端口映射。"));
                return;
            };
            let Some(st) = selected_session() else {
                // ⚠️ **一条会话都没开** ⇒ 说清「先连一台服务器」；
                //    有会话只是没选中 ⇒ 说清「先选一条」（两回事）。
                if ssh_session_count() == 0 {
                    err.set_text(&tr("没有打开的 SSH 会话——先连一台服务器，再回来启用映射。"));
                } else {
                    err.set_text(&tr("先选一条已打开的 SSH 会话。"));
                }
                return;
            };
            // ⚠️ **没连上就别发命令**（发了也只会被 worker 挡回「未连接」，
            //    用户只看到一句反话，猜不出真正的原因）。
            let connected =
                matches!(crate::panel::current_state(&st), Some(crate::theme::State::Ok));
            if let Err(why) = enable_precheck(true, connected) {
                err.set_text(&why);
                return;
            }
            let tx = st.tx.borrow().clone();
            let Some(tx) = tx else {
                err.set_text(&tr("这条会话没有可用的后台通道。"));
                return;
            };
            // ⚠️ **会话里已经有这条了** ⇒ 别再发 Add（会撞「该转发已存在」）：
            //   正开着 ⇒ 告诉用户已经开着；被停用过的 ⇒ 直接把它启起来。
            let views = st.fwd_views.borrow().clone();
            if let Some(v) = match_view(&e, &views) {
                if v.enabled {
                    err.set_text(&tr("这条已经启用了（要停用请点「停用」）。"));
                    return;
                }
                if tx
                    .send(WorkerCmd::ForwardSetEnabled {
                        key: v.key.clone(),
                        enabled: true,
                    })
                    .is_err()
                {
                    err.set_text(&tr("发送失败：这条会话的连接已经结束了。"));
                    return;
                }
                err.set_text(&trf!("已启用：{v0}", v0 = e.rule.display()));
                return;
            }
            let spec = e.spec();
            if tx.send(WorkerCmd::ForwardAdd { spec }).is_err() {
                err.set_text(&tr("发送失败：这条会话的连接已经结束了。"));
                return;
            }
            err.set_text(&trf!("已启用：{v0}", v0 = e.rule.display()));
        });
    }

    // ---- 停用 ----
    {
        let b = b_disable.clone();
        let selected_entry = selected_entry.clone();
        let selected_session = selected_session.clone();
        let err = err.clone();
        b.connect_clicked(move |_| {
            let Some(e) = selected_entry() else {
                err.set_text(&tr("先在列表里选一条端口映射。"));
                return;
            };
            let Some(st) = selected_session() else {
                if ssh_session_count() == 0 {
                    err.set_text(&tr("没有打开的 SSH 会话——先连一台服务器，再回来停用。"));
                } else {
                    err.set_text(&tr("先选一条已打开的 SSH 会话。"));
                }
                return;
            };
            let views = st.fwd_views.borrow().clone();
            let Some(v) = match_view(&e, &views) else {
                err.set_text(&tr("这条在这条会话里还没启用过——没什么可停用的。"));
                return;
            };
            if !v.enabled {
                err.set_text(&tr("这条已经停用了。"));
                return;
            }
            let connected =
                matches!(crate::panel::current_state(&st), Some(crate::theme::State::Ok));
            if let Err(why) = disable_precheck(true, connected) {
                err.set_text(&why);
                return;
            }
            let tx = st.tx.borrow().clone();
            let Some(tx) = tx else {
                err.set_text(&tr("这条会话没有可用的后台通道。"));
                return;
            };
            // ⚠️ **用会话自己那个 key**（不一定跟清单里的串同形）
            if tx
                .send(WorkerCmd::ForwardSetEnabled {
                    key: v.key.clone(),
                    enabled: false,
                })
                .is_err()
            {
                err.set_text(&tr("发送失败：这条会话的连接已经结束了。"));
                return;
            }
            err.set_text(&trf!("已停用：{v0}", v0 = e.rule.display()));
        });
    }

    // ---- 保存到连接配置 ----
    {
        let b = b_save_cfg.clone();
        let selected_entry = selected_entry.clone();
        let selected_session = selected_session.clone();
        let err = err.clone();
        b.connect_clicked(move |_| {
            let Some(e) = selected_entry() else {
                err.set_text(&tr("先在列表里选一条端口映射。"));
                return;
            };
            let Some(st) = selected_session() else {
                if ssh_session_count() == 0 {
                    err.set_text(&tr("没有打开的 SSH 会话——先连一台服务器，再回来保存。"));
                } else {
                    err.set_text(&tr("先选一条已打开的 SSH 会话。"));
                }
                return;
            };
            let key = crate::backend::dbstore::session_key(&st.opts);
            let hint = st.opts.title.clone();
            match crate::connmgr::find_fwd_save_target(&key, hint.as_deref()) {
                Ok(target) => {
                    let name = match &target {
                        crate::connmgr::FwdSaveTarget::Custom(n) => n.clone(),
                        crate::connmgr::FwdSaveTarget::Alias(a) => a.clone(),
                    };
                    // ⚠️ **追加**，不是覆盖（覆盖会把那条连接已有的规则清空）
                    match crate::connmgr::append_inproc_forward_to_target(&target, &e.spec()) {
                        crate::connmgr::AppendFwd::Added => {
                            err.set_text(&trf!(
                                "已把「{v0}」存进连接「{name}」的「进程内端口映射」——下次连接自动带上。",
                                v0 = e.rule.display(),
                                name = name
                            ));
                        }
                        crate::connmgr::AppendFwd::AlreadyThere => {
                            err.set_text(&tr("这条已经在那条连接的配置里了。"));
                        }
                        crate::connmgr::AppendFwd::Failed => {
                            err.set_text(&tr("写不进 connections.ini（目录权限或磁盘问题）。"));
                        }
                    }
                }
                Err(crate::connmgr::FwdTargetErr::NoEntry) => {
                    err.set_text(&tr(
                        "这条会话不是从连接管理器里的条目连上的（命令行直接开的），\n\
                         没有地方写回配置。先在连接管理器里建一个条目，或从已有的条目连上再来保存。",
                    ));
                }
                Err(crate::connmgr::FwdTargetErr::Ambiguous(names)) => {
                    err.set_text(&trf!(
                        "有多个 ssh 别名指向这台机器（{v0}），\n说不清规则该存哪一条。\n请在连接管理器里建一个自建条目，再从它连接。",
                        v0 = names.join(tr("、"))
                    ));
                }
            }
        });
    }

    // ---- 新建 ----
    {
        let b = b_new.clone();
        let me = me_weak.clone();
        let refresh = refresh.clone();
        b.connect_clicked(move |_| {
            // ⚠️ **子对话框的父窗口 = 清单窗口自己**（不是主窗口）
            let parent_arg = me.upgrade();
            let me = me.clone();
            let refresh = refresh.clone();
            edit_dialog(parent_arg.as_ref(), None, move |opt| {
                if let Some(e) = opt {
                    let parent = me.upgrade();
                    // ⚠️ **重名要拒绝**（save 是「有就覆盖」的 upsert ⇒
                    //    不挡一下就会静默覆盖别人那条）
                    if portmaps::find(&e.name).is_some() {
                        crate::term::alert(
                            parent.as_ref(),
                            &tr("保存失败：已经有同名的端口映射了。"),
                        );
                        return;
                    }
                    if !portmaps::save(&e) {
                        crate::term::alert(
                            parent.as_ref(),
                            &tr("保存端口映射失败（规则不合法，或没有写权限）。"),
                        );
                        return;
                    }
                }
                refresh();
            });
        });
    }

    // ---- 修改 ----
    {
        let b = b_edit.clone();
        let me = me_weak.clone();
        let refresh = refresh.clone();
        let selected = selected_entry.clone();
        b.connect_clicked(move |_| {
            let Some(cur) = selected() else {
                let parent = me.upgrade();
                crate::term::alert(parent.as_ref(), &tr("先在列表里选一条端口映射。"));
                return;
            };
            let cur_for_dlg = cur.clone();
            let parent_arg = me.upgrade();
            let me = me.clone();
            let refresh = refresh.clone();
            edit_dialog(parent_arg.as_ref(), Some(&cur_for_dlg), move |opt| {
                if let Some(mut e) = opt {
                    let parent = me.upgrade();
                    // ⚠️ **改名** ⇒ **先存新的、再删旧的**（反过来：改名成功
                    //   而保存失败 ⇒ 那条规则会以新名字留着旧内容，用户看不出来）
                    //   ⇒ 存失败时**老条目原封不动**。
                    let renamed = e.name != cur.name;
                    if renamed {
                        // 新名字已经被别的条目占了 ⇒ 拒绝（不许悄悄覆盖）
                        if portmaps::find(&e.name).is_some() {
                            crate::term::alert(
                                parent.as_ref(),
                                &tr("改名失败（可能新名字已经被别的条目用了）。"),
                            );
                            return;
                        }
                    }
                    if !portmaps::save(&e) {
                        crate::term::alert(
                            parent.as_ref(),
                            &tr("保存端口映射失败（规则不合法，或没有写权限）。"),
                        );
                        return;
                    }
                    if renamed {
                        // 新的一条已经存好了 ⇒ 这时删旧的（删不掉也只是多一条）
                        let _ = portmaps::delete(&cur.name);
                    }
                }
                refresh();
            });
        });
    }

    // ---- 删除 ----
    {
        let b = b_del.clone();
        let me = me_weak.clone();
        let refresh = refresh.clone();
        let selected = selected_entry.clone();
        b.connect_clicked(move |_| {
            let Some(cur) = selected() else {
                let parent = me.upgrade();
                crate::term::alert(parent.as_ref(), &tr("先在列表里选一条端口映射。"));
                return;
            };
            let parent = me.upgrade();
            let refresh2 = refresh.clone();
            let cur2 = cur.clone();
            crate::panel::dialogs::confirm_title(
                parent.as_ref(),
                tr("删除端口映射"),
                &trf!("删除端口映射「{name}」？", name = cur2.name),
                tr("删除"),
                move |yes| {
                    if yes {
                        let _ = portmaps::delete(&cur2.name);
                        refresh2();
                    }
                },
            );
        });
    }

    dlg
}

/// 现在开着几条 **SSH 会话**（清单窗口的下拉就是它们）。
fn ssh_session_count() -> usize {
    crate::tabs::live_sessions()
        .into_iter()
        .filter(|(_, st)| st.opts.is_ssh())
        .count()
}

/// 「现在启用」的前置检查（**纯函数** ⇒ 单测能钉住，界面也只写一份口径）。
///
/// ⚠️ **为什么要抽出来**：以前这段判断写在按钮回调里 ⇒ 没法单测 ⇒ 改坏了
///    只有真连上服务器才看得出来（用户那边才发现）。
///
/// - 没有选中会话 ⇒ 说清「先选一条」；
/// - 会话没连上 ⇒ 说清「还没连上」（**发了命令也只会被 worker 挡回
///   「未连接」**，用户只看到一句反话，猜不出真正的原因）。
pub fn enable_precheck(has_session: bool, connected: bool) -> Result<(), String> {
    if !has_session {
        return Err(tr("先选一条已打开的 SSH 会话。").to_string());
    }
    if !connected {
        return Err(tr("这条会话还没连上——连上之后才能启用转发。").to_string());
    }
    Ok(())
}

/// 「停用」的前置检查（**纯函数** ⇒ 单测能钉住）。
///
/// ⚠️ **为什么要单独一份**：停用与启用是**两件不同的事** ⇒ 各自的原因
///    要说得更准（停用说「还没连上」，启用也这么说，但停用多一条「这条
///    在会话里还没启用过」在按钮回调里说）。
pub fn disable_precheck(has_session: bool, connected: bool) -> Result<(), String> {
    if !has_session {
        return Err(tr("先选一条已打开的 SSH 会话。").to_string());
    }
    if !connected {
        return Err(tr("这条会话还没连上——连上之后才能停用转发。").to_string());
    }
    Ok(())
}

/* ---------------- 冒烟用的探针 ---------------- */

/// 清单窗口开着吗。
pub fn is_open() -> bool {
    crate::windows::is_open(crate::windows::ToolKind::PortMaps)
}

/// 清单窗口（开着的话）。
pub fn window() -> Option<gtk::Window> {
    crate::windows::tool_window(crate::windows::ToolKind::PortMaps)
}

/// 清单里的每一行（`名字 | 类型 | 监听 → 目标`）——冒烟断言用。
pub fn probe() -> Vec<String> {
    UI.with(|u| {
        let u = u.borrow();
        let Some(ui) = u.as_ref() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let mut cur = ui.list.first_child();
        while let Some(child) = cur {
            if let Some(row) = child.downcast_ref::<gtk::ListBoxRow>() {
                let mut texts: Vec<String> = Vec::new();
                collect_labels(row.upcast_ref::<gtk::Widget>(), &mut texts);
                out.push(texts.join(" | "));
            }
            cur = child.next_sibling();
        }
        out
    })
}

/// 提示行现在写着什么。
pub fn err_text() -> String {
    UI.with(|u| u.borrow().as_ref().map(|ui| ui.err.text().to_string()).unwrap_or_default())
}

/// 会话下拉里有几条会话。
pub fn session_count() -> usize {
    UI.with(|u| u.borrow().as_ref().map(|ui| ui.sessions.get()).unwrap_or(0))
}

/// 递归收集 Label 的文字（列表行是 Box 包 Label）。
fn collect_labels(w: &gtk::Widget, out: &mut Vec<String>) {
    if let Some(l) = w.downcast_ref::<gtk::Label>() {
        out.push(l.text().to_string());
    }
    let mut child = w.first_child();
    while let Some(c) = child {
        collect_labels(&c, out);
        child = c.next_sibling();
    }
}

/* ---------------- 编辑对话框 ---------------- */

/// **端口映射编辑对话框**（新建 / 修改共用）。
///
/// ⚠️ **不合法就不关窗口**（让用户当场改，别把对话框弹到眼前又弹走）。
fn edit_dialog<F: FnOnce(Option<PortMapEntry>) + 'static>(
    parent: Option<&gtk::Window>,
    init: Option<&PortMapEntry>,
    done: F,
) {
    let dlg = crate::windows::dialog(
        match init {
            Some(_) => tr("修改端口映射"),
            None => tr("新建端口映射"),
        },
        parent,
        &[
            (tr("取消"), gtk::ResponseType::Cancel),
            (tr("保存"), gtk::ResponseType::Ok),
        ],
    );
    dlg.set_default_size(480, -1);
    dlg.set_default_response(gtk::ResponseType::Ok);

    let root = crate::panel::dialogs::form_box();

    // 名字
    let w_name = gtk::Entry::new();
    w_name.set_text(init.map(|e| e.name.as_str()).unwrap_or(""));
    w_name.set_placeholder_text(Some(tr("留空 = 用「监听端口→目标」当名字")));
    w_name.set_tooltip_text(Some(tr("这条映射的名字。清单里靠它认人。")));

    // 类型
    let w_kind = gtk::ComboBoxText::new();
    w_kind.append(Some("L"), tr("本地（-L）：本机监听 → 服务器侧目标"));
    w_kind.append(Some("R"), tr("远程（-R）：远程监听 → 本机侧目标"));
    w_kind.append(Some("D"), tr("动态（-D）：本机 SOCKS5 代理"));
    let cur_kind = init.map(|e| e.rule.kind).unwrap_or('L');
    w_kind.set_active_id(Some(&cur_kind.to_string()));

    // ---- 字段（按类型切换） ----
    let mut l_addr = String::new();
    let mut l_port = String::new();
    let mut t_host = String::new();
    let mut t_port = String::new();
    let mut r_addr = String::new();
    let mut r_port = String::new();
    let mut rt_host = String::new();
    let mut rt_port = String::new();
    let mut d_addr = String::new();
    let mut d_port = String::new();
    if let Some(e) = init {
        match e.rule.kind {
            'L' => {
                if let Ok(l) = e.rule.to_local() {
                    l_addr = l.listen_host;
                    l_port = l.listen_port.to_string();
                    t_host = l.target_host;
                    t_port = l.target_port.to_string();
                }
            }
            'R' => {
                if let Ok(r) = e.rule.to_remote() {
                    r_addr = r.bind_host;
                    r_port = r.bind_port.to_string();
                    rt_host = r.target_host;
                    rt_port = r.target_port.to_string();
                }
            }
            'D' => {
                if let Ok(s) = e.rule.to_socks() {
                    d_addr = s.listen_host;
                    d_port = s.listen_port.to_string();
                }
            }
            _ => {}
        }
    }

    let e_laddr = entry(&l_addr, tr("监听地址（默认 127.0.0.1）"));
    let e_lport = entry(&l_port, tr("监听端口"));
    let e_thost = entry(&t_host, tr("目标主机（服务器侧解析）"));
    let e_tport = entry(&t_port, tr("目标端口"));
    let e_raddr = entry(&r_addr, tr("远程绑定地址（默认 127.0.0.1）"));
    let e_rport = entry(&r_port, tr("远程监听端口"));
    let e_rthost = entry(&rt_host, tr("目标主机（本机侧解析）"));
    let e_rtport = entry(&rt_port, tr("目标端口"));
    let e_daddr = entry(&d_addr, tr("监听地址（默认 127.0.0.1）"));
    let e_dport = entry(&d_port, tr("SOCKS 端口"));

    let page_local = gtk::Box::new(gtk::Orientation::Vertical, 12);
    page_local.append(&crate::panel::dialogs::form_row(tr("监听地址"), &e_laddr));
    page_local.append(&crate::panel::dialogs::form_row(tr("监听端口"), &e_lport));
    page_local.append(&crate::panel::dialogs::form_row(tr("目标主机"), &e_thost));
    page_local.append(&crate::panel::dialogs::form_row(tr("目标端口"), &e_tport));

    let page_remote = gtk::Box::new(gtk::Orientation::Vertical, 12);
    page_remote.append(&crate::panel::dialogs::form_row(tr("远程绑定地址"), &e_raddr));
    page_remote.append(&crate::panel::dialogs::form_row(tr("远程监听端口"), &e_rport));
    page_remote.append(&crate::panel::dialogs::form_row(tr("目标主机"), &e_rthost));
    page_remote.append(&crate::panel::dialogs::form_row(tr("目标端口"), &e_rtport));

    let page_socks = gtk::Box::new(gtk::Orientation::Vertical, 12);
    page_socks.append(&crate::panel::dialogs::form_row(tr("监听地址"), &e_daddr));
    page_socks.append(&crate::panel::dialogs::form_row(tr("SOCKS 端口"), &e_dport));

    let stack = gtk::Stack::new();
    stack.set_transition_type(gtk::StackTransitionType::Crossfade);
    stack.add_named(&page_local, Some("L"));
    stack.add_named(&page_remote, Some("R"));
    stack.add_named(&page_socks, Some("D"));
    stack.set_visible_child_name(&cur_kind.to_string());

    {
        let stack = stack.clone();
        let w_kind = w_kind.clone();
        w_kind.connect_changed(move |cb| {
            let kind = cb.active_id().map(|s| s.to_string()).unwrap_or_else(|| "L".into());
            stack.set_visible_child_name(&kind);
        });
    }

    root.append(&crate::panel::dialogs::form_section(tr("端口映射")));
    root.append(&crate::panel::dialogs::form_row(tr("名字"), &w_name));
    root.append(&crate::panel::dialogs::form_row(tr("类型"), &w_kind));
    root.append(&stack);
    dlg.content_area().append(&root);

    // ⚠️ **必须 present()**（不 present 它永远不会出现）
    dlg.present();

    let done = RefCell::new(Some(done));
    dlg.connect_response(move |dlg, resp| {
        // ⚠️⚠️ **先调 done，再 close()**（GTK4 的 close 是**销毁** ⇒ 顺序反了
        //    回调根本不会执行 ⇒ 用户点「保存」什么也不会发生）
        if resp != gtk::ResponseType::Ok {
            if let Some(done) = done.borrow_mut().take() {
                done(None);
            }
            dlg.close();
            return;
        }
        let kind = w_kind
            .active_id()
            .map(|s| s.to_string())
            .unwrap_or_else(|| "L".into());
        let kindc = kind.chars().next().unwrap_or('L');
        // ---- 拼规格体（内部形） ----
        let spec = match kindc {
            'R' => {
                let a = e_raddr.text().trim().to_string();
                let p = e_rport.text().trim().to_string();
                let th = e_rthost.text().trim().to_string();
                let tp = e_rtport.text().trim().to_string();
                if p.is_empty() || th.is_empty() || tp.is_empty() {
                    crate::term::alert(
                        Some(dlg),
                        &tr("远程转发（-R）要填：远程监听端口、目标主机、目标端口。"),
                    );
                    return;
                }
                if a.is_empty() {
                    format!("{p}:{th}:{tp}")
                } else {
                    format!("{a}:{p}:{th}:{tp}")
                }
            }
            'D' => {
                let a = e_daddr.text().trim().to_string();
                let p = e_dport.text().trim().to_string();
                if p.is_empty() {
                    crate::term::alert(Some(dlg), &tr("动态转发（-D）要填：SOCKS 端口。"));
                    return;
                }
                if a.is_empty() {
                    p
                } else {
                    format!("{a}:{p}")
                }
            }
            _ => {
                let a = e_laddr.text().trim().to_string();
                let p = e_lport.text().trim().to_string();
                let th = e_thost.text().trim().to_string();
                let tp = e_tport.text().trim().to_string();
                if p.is_empty() || th.is_empty() || tp.is_empty() {
                    crate::term::alert(
                        Some(dlg),
                        &tr("本地转发（-L）要填：监听端口、目标主机、目标端口。"),
                    );
                    return;
                }
                if a.is_empty() {
                    format!("{p}:{th}:{tp}")
                } else {
                    format!("{a}:{p}:{th}:{tp}")
                }
            }
        };
        let rule = FwdRule::new(kindc, &spec, true);
        // ⚠️ **不合法就不关窗口**（端口越界、目标主机空…）
        let probe_entry = PortMapEntry::new("probe", rule.clone());
        if let Err(why) = probe_entry.validate() {
            crate::term::alert(Some(dlg), &why);
            return;
        }
        // 名字留空 ⇒ 用「监听端口→目标」当名字
        let mut name = w_name.text().trim().to_string();
        if name.is_empty() {
            name = portmaps::suggest_name(&rule);
        }
        if let Some(done) = done.borrow_mut().take() {
            done(Some(PortMapEntry::new(&name, rule)));
        }
        dlg.close();
    });
}

/// 带占位提示的输入框。
fn entry(text: &str, placeholder: &str) -> gtk::Entry {
    let e = gtk::Entry::new();
    e.set_text(text);
    e.set_placeholder_text(Some(placeholder));
    e
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(
        key: &str,
        enabled: bool,
        active: bool,
        err: Option<&str>,
    ) -> crate::panel::worker::FwdView {
        crate::panel::worker::FwdView {
            key: key.to_string(),
            text: key.to_string(),
            enabled,
            active,
            err: err.map(|s| s.to_string()),
        }
    }

    fn entry(kind: char, spec: &str) -> PortMapEntry {
        PortMapEntry::new("x", FwdRule::new(kind, spec, true))
    }

    /// **状态列**：五种状态要分得清。
    #[test]
    fn 状态分得清() {
        let e = entry('L', "127.0.0.1:8080:db.internal:80");
        let key = "L:127.0.0.1:8080:db.internal:80";
        assert_eq!(state_of(&e, &[]), MapState::NotEnabled, "会话里没有 ⇒ 未启用");
        assert_eq!(
            state_of(&e, &[view(key, true, true, None)]),
            MapState::Enabled
        );
        assert_eq!(
            state_of(&e, &[view(key, true, false, None)]),
            MapState::EnabledNotRunning
        );
        assert_eq!(
            state_of(&e, &[view(key, false, false, None)]),
            MapState::Disabled
        );
        assert_eq!(
            state_of(&e, &[view(key, true, false, Some("端口被占"))]),
            MapState::Failed
        );
    }

    /// **按语义匹配，不按字符串**（连接配置里手写的规则常省掉监听地址）。
    #[test]
    fn 状态按语义匹配不按字符串() {
        let e = entry('L', "127.0.0.1:8080:db.internal:80");
        let v = view("L:8080:db.internal:80", true, true, None);
        assert_eq!(
            state_of(&e, std::slice::from_ref(&v)),
            MapState::Enabled,
            "省掉监听地址也要认成同一条（否则明明在跑却显示未启用）"
        );
        let e2 = entry('L', "8080:db.internal:80");
        let v2 = view("L:127.0.0.1:8080:db.internal:80", true, true, None);
        assert_eq!(state_of(&e2, std::slice::from_ref(&v2)), MapState::Enabled);
        // 真的不是同一条（端口不同）
        let v3 = view("L:9090:db.internal:80", true, true, None);
        assert_eq!(state_of(&e, std::slice::from_ref(&v3)), MapState::NotEnabled);
    }

    /// **停用**的前置检查要说清原因（不许点了没反应）。
    #[test]
    fn 停用的前置检查会说清原因() {
        assert!(disable_precheck(true, true).is_ok(), "有会话且连上了 ⇒ 应当放行");
        let e1 = disable_precheck(false, false).unwrap_err();
        assert!(e1.contains("会话"), "没会话要说清是会话的事：{e1}");
        let e2 = disable_precheck(true, false).unwrap_err();
        assert!(e2.contains("没连上"), "没连上要说清：{e2}");
    }

    /// **没会话 / 没连上 ⇒ 都要说清原因**（不许点了没反应）。
    #[test]
    fn 现在启用的前置检查会说清原因() {
        assert!(enable_precheck(true, true).is_ok(), "有会话且连上了 ⇒ 应当放行");
        let e1 = enable_precheck(false, false).unwrap_err();
        assert!(e1.contains("会话"), "没会话要说清是会话的事：{e1}");
        let e2 = enable_precheck(true, false).unwrap_err();
        assert!(e2.contains("没连上"), "没连上要说清：{e2}");
    }
}
