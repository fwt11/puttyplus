//! 数据库清单管理器（阶段 222）：**全局「数据库清单」**的增删改查与连接。
//!
//! ## 为什么数据库要独立成一个清单
//!
//! 老模型把数据库连接**按会话键**存（键 = 「s:<连接名>」或「用户@主机:端口」）。
//! 堡垒机每次启动端口都不同 ⇒ 键每次都变 ⇒ 存过的连接下次找不到；而且
//! 堡垒机会话压根不显示「记住密码」⇒ 密码永远存不下来。
//!
//! ⇒ 现在：**清单是全局一份**（名字 + 内容 + 密码在哪），不绑定任何会话；
//! 连接时由这个窗口指定**走哪条已打开的 SSH 会话**的通道（直接转发，
//! 不新建 SSH 连接、不占本地端口）。
//!
//! 入口：顶栏的数据库按钮、「工具 → 数据库…」、子标签「+」、工作台空态 CTA、
//! 标签右键。

use std::cell::RefCell;
use std::rc::Rc;

use gtk::prelude::*;

use crate::backend::dbstore::{self, DbEntry, PwSrc};
use crate::i18n::tr;
use crate::trf;

thread_local! {
    /// 已经开着的窗口的「刷新」回调（单例：再点一次入口只刷新 + 聚焦）。
    static REFRESH: RefCell<Option<Rc<dyn Fn()>>> = const { RefCell::new(None) };
    /// 打开时预选哪条会话（会话键）。
    static PREFER: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// 打开数据库清单窗口（**工具窗**：同类只开一个 ＋ 记尺寸）。
///
/// - tabs：从哪个窗口来的（连接时切到那条会话的标签）；没有就用全局查找。
/// - prefer_session：预选哪条会话（当前标签那条）。
pub fn open(
    parent: Option<&gtk::Window>,
    tabs: Option<Rc<crate::tabs::Tabs>>,
    prefer_session: Option<&str>,
) {
    PREFER.with(|p| *p.borrow_mut() = prefer_session.map(|s| s.to_string()));
    // 已经开着 ⇒ 只刷新 + 聚焦（open_or_focus 不会再跑建窗口那段）
    if let Some(win) = crate::windows::tool_window(crate::windows::ToolKind::Db) {
        if let Some(f) = REFRESH.with(|r| r.borrow().clone()) {
            f();
        }
        win.present();
        return;
    }
    let build_parent = crate::windows::parent_of(parent);
    crate::windows::open_or_focus(crate::windows::ToolKind::Db, move || {
        build(build_parent.as_ref(), tabs)
    });
}

/// **连接清单里的一条**（唯一入口：按钮、双击、冒烟都走这里）。
///
/// 返回 Some(当场错) = 现在就能发现的错（非 SSH 会话 / 清单里没了 /
/// SSH 未就绪…）；None = 连接已发起（结果由工作台 / 密码框 / 错误框接手）。
pub fn connect_entry(st: &Rc<crate::panel::PanelState>, name: &str) -> Option<String> {
    if !crate::panel::on_open_db_page(st) {
        return Some(tr("这条会话不是 SSH 会话：数据库通道只能挂在 SSH 连接上。").to_string());
    }
    crate::panel::dbui::use_global(st, name)
}

/// 建窗口（只在第一次打开时跑）。
fn build(parent: Option<&gtk::Window>, tabs: Option<Rc<crate::tabs::Tabs>>) -> gtk::Window {
    let dlg = gtk::Window::new();
    dlg.set_title(Some(crate::windows::ToolKind::Db.title()));
    if let Some(p) = parent {
        dlg.set_transient_for(Some(p));
    }
    let (w, h) = crate::settings::window_size("db").unwrap_or((760, 460));
    dlg.set_default_size(w, h);

    // ⚠️ 回调只抓**弱引用**（窗口 → 按钮 → 闭包 → 窗口 的环要避免）
    let me_weak = dlg.downgrade();

    let vbox = gtk::Box::new(gtk::Orientation::Vertical, 8);
    vbox.set_margin_top(10);
    vbox.set_margin_bottom(10);
    vbox.set_margin_start(10);
    vbox.set_margin_end(10);

    let hint = gtk::Label::new(Some(tr(
        "数据库清单。全局一份，不绑定某条 SSH 会话；连接时通过下面选的会话开通道。\n\
         密码优先存进凭据库，凭据库不可用时明文存本机 databases.ini。",
    )));
    hint.add_css_class("dim-label");
    hint.set_xalign(0.0);
    hint.set_wrap(true);
    vbox.append(&hint);

    // ---- 会话行 ----
    let srow = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let slabel = gtk::Label::new(Some(tr("通过会话")));
    slabel.set_xalign(0.0);
    let combo = gtk::ComboBoxText::new();
    combo.set_hexpand(true);
    combo.set_tooltip_text(Some(tr(
        "数据库通道复用这条 SSH 连接（直接转发，不新建连接、不占本地端口）。",
    )));
    srow.append(&slabel);
    srow.append(&combo);
    vbox.append(&srow);

    let sess_hint = gtk::Label::new(Some(tr(
        "还没有打开的 SSH 会话——先连一台服务器，再回来点「连接」。",
    )));
    sess_hint.add_css_class("dim-label");
    sess_hint.set_xalign(0.0);
    sess_hint.set_wrap(true);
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
    vbox.append(&err);

    // ---- 按钮条 ----
    let btns = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let b_conn = gtk::Button::with_label(tr("连接"));
    b_conn.add_css_class("suggested-action");
    let b_new = gtk::Button::with_label(tr("新建…"));
    let b_edit = gtk::Button::with_label(tr("修改…"));
    let b_del = gtk::Button::with_label(tr("删除"));
    btns.append(&b_conn);
    btns.append(&b_new);
    btns.append(&b_edit);
    btns.append(&b_del);
    vbox.append(&btns);

    dlg.set_child(Some(&vbox));

    // ---- 选中项来自**刷新时的快照**（清单变了行号也不会对错） ----
    let snapshot: Rc<RefCell<Vec<DbEntry>>> = Rc::new(RefCell::new(Vec::new()));

    // ---- 刷新（会话下拉 + 列表） ----
    let refresh: Rc<dyn Fn()> = {
        let list = list.clone();
        let snapshot = snapshot.clone();
        let combo = combo.clone();
        let b_conn = b_conn.clone();
        let sess_hint = sess_hint.clone();
        Rc::new(move || {
            // 会话下拉：只列**已打开的 SSH 会话**
            let prev = combo.active_id().map(|s| s.to_string());
            combo.remove_all();
            let sessions: Vec<(String, String)> = crate::tabs::live_sessions()
                .into_iter()
                .filter(|(_, st)| st.opts.is_ssh())
                .map(|(k, st)| {
                    let label = st
                        .opts
                        .title
                        .clone()
                        .filter(|t| !t.is_empty())
                        .unwrap_or_else(|| {
                            format!("{}@{}:{}", st.opts.user, st.opts.host, st.opts.port)
                        });
                    (k, label)
                })
                .collect();
            for (k, label) in &sessions {
                combo.append(Some(k), label);
            }
            let prefer = PREFER.with(|p| p.borrow().clone());
            let has = |k: &str| sessions.iter().any(|(s, _)| s == k);
            let want = prev
                .filter(|k| has(k))
                .or(prefer.filter(|k| has(&k)))
                .or_else(|| {
                    crate::tabs::current_panel_state()
                        .map(|st| dbstore::session_key(&st.opts))
                        .filter(|k| has(k))
                })
                .or_else(|| sessions.first().map(|(k, _)| k.clone()));
            match want {
                Some(k) => {
                    combo.set_active_id(Some(&k));
                }
                None => combo.set_active(None),
            }
            let none = sessions.is_empty();
            sess_hint.set_visible(none);
            b_conn.set_sensitive(!none);

            // 列表（记住原来选中哪条，刷新后尽量还选它）
            let keep = {
                let idx = list.selected_row().map(|r| r.index()).unwrap_or(-1);
                if idx >= 0 {
                    snapshot
                        .borrow()
                        .get(idx as usize)
                        .map(|e| e.name().to_string())
                } else {
                    None
                }
            };
            while let Some(child) = list.first_child() {
                list.remove(&child);
            }
            let entries = dbstore::global_list();
            if entries.is_empty() {
                let row = gtk::ListBoxRow::new();
                let l = gtk::Label::new(Some(tr("还没有数据库。点「新建…」加一个。")));
                l.add_css_class("dim-label");
                l.set_margin_top(10);
                l.set_margin_bottom(10);
                row.set_child(Some(&l));
                list.append(&row);
            }
            let mut restore: Option<i32> = None;
            for (i, e) in entries.iter().enumerate() {
                let row = gtk::ListBoxRow::new();
                let hb = gtk::Box::new(gtk::Orientation::Horizontal, 12);
                hb.set_margin_top(4);
                hb.set_margin_bottom(4);
                let name = gtk::Label::new(Some(e.name()));
                name.set_xalign(0.0);
                name.set_size_request(180, -1);
                let kind = gtk::Label::new(Some(e.profile.proto.as_str()));
                kind.set_xalign(0.0);
                kind.set_size_request(60, -1);
                let addr = gtk::Label::new(Some(&format!(
                    "{}:{}/{}",
                    e.profile.host, e.profile.port, e.profile.dbname
                )));
                addr.set_xalign(0.0);
                addr.set_hexpand(true);
                let user = gtk::Label::new(Some(&e.profile.user));
                user.set_xalign(0.0);
                user.set_size_request(100, -1);
                let pw = gtk::Label::new(Some(if e.has_password() {
                    tr("已存密码")
                } else {
                    tr("未存密码")
                }));
                pw.set_xalign(0.0);
                pw.set_size_request(90, -1);
                if !e.has_password() {
                    pw.add_css_class("dim-label");
                }
                hb.append(&name);
                hb.append(&kind);
                hb.append(&addr);
                hb.append(&user);
                hb.append(&pw);
                row.set_child(Some(&hb));
                list.append(&row);
                if keep.as_deref() == Some(e.name()) {
                    restore = Some(i as i32);
                }
            }
            if let Some(i) = restore {
                if let Some(row) = list.row_at_index(i) {
                    list.select_row(Some(&row));
                }
            }
            *snapshot.borrow_mut() = entries;
        })
    };
    refresh();

    // ---- 当前选中的那条 ----
    let selected: Rc<dyn Fn() -> Option<DbEntry>> = {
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

    // ---- 连接（按钮与双击共用） ----
    let do_connect: Rc<dyn Fn()> = {
        let selected = selected.clone();
        let combo = combo.clone();
        let err = err.clone();
        let me = me_weak.clone();
        let refresh = refresh.clone();
        // ⚠️ tabs 用**弱引用**（别造 Tabs → 窗口 → 闭包 → Tabs 的环）
        let tabs_weak = tabs.as_ref().map(Rc::downgrade);
        Rc::new(move || {
            let Some(e) = selected() else {
                let parent = me.upgrade();
                crate::term::alert(parent.as_ref(), &tr("先在列表里选一个数据库。"));
                return;
            };
            let Some(key) = combo.active_id().map(|s| s.to_string()) else {
                err.set_text(&format!(
                    "⚠ {}",
                    tr("还没有打开的 SSH 会话——先连一台服务器。")
                ));
                return;
            };
            let st = tabs_weak
                .as_ref()
                .and_then(|w| w.upgrade())
                .and_then(|t| t.activate_session(&key))
                .or_else(|| crate::tabs::find_session(&key));
            let Some(st) = st else {
                err.set_text(&format!(
                    "⚠ {}",
                    tr("那个会话已经关了——重新选一条会话。")
                ));
                refresh();
                return;
            };
            match connect_entry(&st, e.name()) {
                // 当场错 ⇒ 提示行写原因，**窗口留着**让用户改
                Some(msg) => err.set_text(&format!("⚠ {msg}")),
                // 连接已发起 ⇒ 窗口自动关（结果由工作台 / 密码框接手）
                None => {
                    if let Some(w) = me.upgrade() {
                        w.close();
                    }
                }
            }
        })
    };

    {
        let do_connect = do_connect.clone();
        b_conn.connect_clicked(move |_| do_connect());
    }
    {
        let do_connect = do_connect.clone();
        list.connect_row_activated(move |_, _| do_connect());
    }

    // ---- 新建 ----
    {
        let me = me_weak.clone();
        let refresh = refresh.clone();
        b_new.connect_clicked(move |_| {
            // ⚠️ **子对话框的父窗口 = 管理器自己**（不是主窗口）
            let parent_arg = me.upgrade();
            let me2 = me.clone();
            let refresh2 = refresh.clone();
            crate::panel::dbconn::ui_entry(
                parent_arg.as_ref(),
                None,
                tr("保存"),
                // ⚠️ 重名要拒绝：global_save 是「有就覆盖」的 upsert
                |d| {
                    let n = d.effective_name();
                    if dbstore::global_get(&n).is_some() {
                        return Err(tr("这个名字已经被别的数据库用了。").to_string());
                    }
                    Ok(())
                },
                move |opt| {
                    if let Some(d) = opt {
                        let e = d.to_entry(None);
                        if !dbstore::global_save(&e) {
                            let parent = me2.upgrade();
                            crate::term::alert(
                                parent.as_ref(),
                                &tr("保存失败（可能没有写权限）。"),
                            );
                        }
                    }
                    refresh2();
                },
            );
        });
    }

    // ---- 修改 ----
    {
        let me = me_weak.clone();
        let refresh = refresh.clone();
        let selected = selected.clone();
        b_edit.connect_clicked(move |_| {
            let Some(cur) = selected() else {
                let parent = me.upgrade();
                crate::term::alert(parent.as_ref(), &tr("先在列表里选一个数据库。"));
                return;
            };
            let old_name = cur.name().to_string();
            let old_src = cur.pw_src;
            // ⚠️ 对话框拿一份克隆，闭包拿原件
            let cur_for_dlg = cur.clone();
            let parent_arg = me.upgrade();
            let me2 = me.clone();
            let refresh2 = refresh.clone();
            let check_name = old_name.clone();
            crate::panel::dbconn::ui_entry(
                parent_arg.as_ref(),
                Some(&cur_for_dlg),
                tr("保存"),
                move |d| {
                    let new = d.effective_name();
                    if new == check_name {
                        return Ok(());
                    }
                    if dbstore::global_get(&new).is_some() {
                        return Err(tr("这个名字已经被别的数据库用了。").to_string());
                    }
                    // ⚠️ 密码在凭据库而库读不出来 ⇒ **拒绝改名**（否则静默丢密码）
                    if old_src == PwSrc::Vault
                        && crate::vault::get(&dbstore::global_vault_name(&check_name)).is_none()
                    {
                        return Err(tr(
                            "凭据库现在读不出这条数据库的密码（锁着，或那条已经不在库里）：改名会把密码丢掉。请先解锁凭据库再改名。",
                        )
                        .to_string());
                    }
                    Ok(())
                },
                move |opt| {
                    if let Some(d) = opt {
                        let new = d.effective_name();
                        if new != old_name {
                            if let Err(msg) = dbstore::global_rename(&old_name, &new) {
                                let parent = me2.upgrade();
                                crate::term::alert(parent.as_ref(), &msg);
                                refresh2();
                                return;
                            }
                        }
                        // 改名之后才取「已存的密码」⇒ 落点跟着新名字走
                        let old_entry = dbstore::global_get(&new);
                        let e = d.to_entry(old_entry.as_ref());
                        if !dbstore::global_save(&e) {
                            let parent = me2.upgrade();
                            crate::term::alert(
                                parent.as_ref(),
                                &tr("保存失败（可能没有写权限）。"),
                            );
                        }
                    }
                    refresh2();
                },
            );
        });
    }

    // ---- 删除 ----
    {
        let me = me_weak.clone();
        let refresh = refresh.clone();
        let selected = selected.clone();
        b_del.connect_clicked(move |_| {
            let Some(cur) = selected() else {
                let parent = me.upgrade();
                crate::term::alert(parent.as_ref(), &tr("先在列表里选一个数据库。"));
                return;
            };
            let name = cur.name().to_string();
            let msg = trf!(
                "删除数据库「{name}」？\n\n只删清单里的这条配置，不动服务器上的数据；已保存的密码也一并删除。",
                name = name
            );
            let me2 = me.clone();
            let refresh2 = refresh.clone();
            let name2 = name.clone();
            // ⚠️ 确认框的父窗口 = **管理器自己**（不是主窗口）
            let parent = me.upgrade();
            crate::panel::dialogs::confirm_title(
                parent.as_ref(),
                tr("删除数据库"),
                &msg,
                tr("删除"),
                move |yes| {
                    if yes {
                        let _ = dbstore::global_remove(&name2);
                    }
                    refresh2();
                    let _ = &me2;
                },
            );
        });
    }

    // ---- 单例刷新 / 订阅清单变更 / 关窗清理 ----
    REFRESH.with(|r| *r.borrow_mut() = Some(refresh.clone()));
    {
        let refresh = refresh.clone();
        let hook_alive = dbstore::add_change_hook(move |_alive| refresh());
        dlg.connect_destroy(move |_| {
            hook_alive.set(false);
            REFRESH.with(|r| *r.borrow_mut() = None);
        });
    }
    {
        // 窗口重新映射时也刷一遍（别处改了清单 / 会话开合后能对上）
        let refresh = refresh.clone();
        dlg.connect_map(move |_| refresh());
    }

    dlg
}
