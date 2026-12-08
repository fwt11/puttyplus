//! 代理管理器窗口（阶段 219）：**代理清单**的增删改。
//!
//! 入口有两个：
//! - 顶栏「工具 → 代理…」（想先配好代理再去连）；
//! - 连接编辑器「会话」页里的「管理代理…」（配连接时顺手加）。
//!
//! ## 为什么代理要独立成一个清单
//!
//! 代理是**服务器之外的基础设施**（公司代理、机房代理、跳板代理……），
//! 同一台代理会被很多条连接复用 ⇒ 塞在连接条目里，等于让人把同一组
//! 主机 / 端口 / 账号密码**抄 N 遍**，改一次也要改 N 处。
//!
//! ⇒ 现在：**代理清单**是独立的一份（名字 ＋ 内容），连接条目只存一个名字。

use std::cell::RefCell;
use std::rc::Rc;

use gtk::prelude::*;
use zeroize::Zeroizing;

use crate::backend::proxy::{ProxyKind, ProxySpec};
use crate::i18n::tr;
use crate::trf;
use crate::proxies::{self, ProxyEntry};

/// 打开代理管理器（**工具窗**：同类只开一个 ＋ 记尺寸；**模不模态看是谁开的**）。
///
/// ⚠️ **阶段 220（用户 2026-12-09 报的 bug）**：「编辑连接」里的「管理代理…」
/// 弹出来的窗口**点不动**，反倒是「编辑连接」自己的按钮还能点。
///
/// **根因（GTK4 实测）**：模态对话框会**抓走输入**（grab）⇒ 模态框开着的时候，
/// 后开的**非模态**窗口显示得出来，却**收不到任何点击**。
/// 四种形态实测（探针：模态框 ＋ 子窗口，用 xdotool **真点**子窗口里的按钮）：
///
/// | 形态 | 收得到点击吗 |
/// |---|---|
/// | 非模态 ＋ 挂**主窗口** | ❌ **收不到**（= 之前代理管理器的做法） |
/// | 非模态 ＋ 挂**模态父窗口** | ✅ |
/// | **模态 ＋ 挂模态父窗口** | ✅ **（本函数采用这个）** |
/// | 模态 ＋ 挂主窗口 | ✅ |
///
/// ⇒ 落地项目铁律「**最后打开的窗口必须是模态的**」：
/// - 父窗口是**模态**的（= 从某个模态对话框里点进来的）⇒ 自己也 `modal(true)`
///   ＋ 挂在那个模态父窗口下面 ⇒ **最后打开的那个才是能点的那个**
///   （「编辑连接」上的按钮会暂时点不动——这才是模态该有的样子）；
/// - 从顶栏「工具 → 代理…」打开 ⇒ 仍是**非模态**工具窗（单例 ＋ 记尺寸）。
pub fn open(parent: Option<&gtk::Window>) {
    let parent = crate::windows::parent_of(parent);
    // ⚠️ 父窗口是**模态**的 ⇒ 说明是从某个模态对话框里点进来的
    let from_modal = parent.as_ref().map(|p| p.is_modal()).unwrap_or(false);
    let build_parent = parent.clone();
    let win = crate::windows::open_or_focus(crate::windows::ToolKind::Proxy, move || {
        let dlg = gtk::Window::new();
        dlg.set_title(Some(crate::windows::ToolKind::Proxy.title()));
        if let Some(p) = build_parent.as_ref() {
            dlg.set_transient_for(Some(p));
        }
        let (w, h) = crate::settings::window_size("proxy").unwrap_or((560, 420));
        dlg.set_default_size(w, h);

        // ⚠️ **子对话框的父窗口 = 管理器自己**（不是主窗口！）：
        //    AGENTS.md 铁律「从窗口里再弹窗口 ⇒ 父窗口给那个窗口自己」。
        //    这里更要紧：管理器从「编辑连接」里打开时是**模态**的 ⇒ 子框若
        //    挂在主窗口下面 ⇒ 它不在管理器的 transient 链上 ⇒ 被管理器的
        //    grab 挡住 ⇒ 又是「弹出来了却点不动」。
        // ⚠️ 抓**弱引用**：抓强引用就是 窗口 → 按钮 → 闭包 → 窗口 的环。
        let me_weak = dlg.downgrade();

        let vbox = gtk::Box::new(gtk::Orientation::Vertical, 8);
        vbox.set_margin_top(10);
        vbox.set_margin_bottom(10);
        vbox.set_margin_start(10);
        vbox.set_margin_end(10);

        let hint = gtk::Label::new(Some(
            tr("代理服务器清单。同一台代理可以给很多条连接用；\n\
             改一次代理，所有引用它的连接一起变。\n\
             代理密码只保存在本机（connections.ini），不会发给远程服务器。"),
        ));
        hint.add_css_class("dim-label");
        hint.set_xalign(0.0);
        hint.set_wrap(true);
        vbox.append(&hint);

        // ---- 列表 ----
        let list = gtk::ListBox::new();
        list.set_selection_mode(gtk::SelectionMode::Single);
        list.set_vexpand(true);
        vbox.append(&list);

        // ---- 按钮条 ----
        let btns = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let b_new = gtk::Button::with_label(tr("新建…"));
        let b_edit = gtk::Button::with_label(tr("修改…"));
        let b_del = gtk::Button::with_label(tr("删除"));
        btns.append(&b_new);
        btns.append(&b_edit);
        btns.append(&b_del);
        vbox.append(&btns);

        dlg.set_child(Some(&vbox));

        // ---- 刷新列表 ----
        let refresh: Rc<dyn Fn()> = {
            let list = list.clone();
            Rc::new(move || {
                while let Some(child) = list.first_child() {
                    list.remove(&child);
                }
                let entries = proxies::load();
                if entries.is_empty() {
                    let row = gtk::ListBoxRow::new();
                    let l = gtk::Label::new(Some(tr("还没有代理。点「新建…」加一个。")));
                    l.add_css_class("dim-label");
                    l.set_margin_top(10);
                    l.set_margin_bottom(10);
                    row.set_child(Some(&l));
                    list.append(&row);
                    return;
                }
                for e in entries {
                    let row = gtk::ListBoxRow::new();
                    let hb = gtk::Box::new(gtk::Orientation::Horizontal, 12);
                    hb.set_margin_top(4);
                    hb.set_margin_bottom(4);
                    let name = gtk::Label::new(Some(&e.name));
                    name.set_xalign(0.0);
                    name.set_size_request(170, -1);
                    let kind = gtk::Label::new(Some(e.spec.kind.label()));
                    kind.set_xalign(0.0);
                    kind.set_size_request(120, -1);
                    let addr = gtk::Label::new(Some(&format!("{}:{}", e.spec.host, e.spec.port)));
                    addr.set_xalign(0.0);
                    addr.set_hexpand(true);
                    hb.append(&name);
                    hb.append(&kind);
                    hb.append(&addr);
                    row.set_child(Some(&hb));
                    list.append(&row);
                }
            })
        };
        refresh();

        // ---- 当前选中的那条 ----
        let selected: Rc<dyn Fn() -> Option<ProxyEntry>> = {
            let list = list.clone();
            Rc::new(move || {
                let row = list.selected_row()?;
                let idx = row.index();
                if idx < 0 {
                    return None;
                }
                proxies::load().into_iter().nth(idx as usize)
            })
        };

        // ---- 新建 ----
        {
            let btn = b_new.clone();
            let me = me_weak.clone();
            let refresh = refresh.clone();
            btn.connect_clicked(move |_| {
                // ⚠️ 外层是 **Fn**（按钮可能被点多次）⇒ 内层闭包只能拿
                //    **副本**，不能把外层捕获的值 move 走。
                // ⚠️ **子对话框的父窗口 = 管理器自己**（`me`）：不是主窗口！
                //    （管理器模态时，挂主窗口的子框会被它的 grab 挡住 ⇒
                //    「新建代理」弹出来却点不动。）
                let parent_arg = me.upgrade();
                let me = me.clone();
                let refresh = refresh.clone();
                edit_dialog(parent_arg.as_ref(), None, move |opt| {
                    if let Some(e) = opt {
                        // ⚠️ **重名要拒绝**：`proxies::save` 是「有就覆盖」的
                        //    upsert ⇒ 不挡一下就会**静默覆盖**别人那条代理
                        //    （用户以为新建了一条，其实把旧的改了）。
                        let parent = me.upgrade();
                        if proxies::find(&e.name).is_some() {
                            crate::term::alert(
                                parent.as_ref(),
                                &tr("保存代理失败（可能名字重复，或没有写权限）。"),
                            );
                            return;
                        }
                        if !proxies::save(&e) {
                            crate::term::alert(
                                parent.as_ref(),
                                &tr("保存代理失败（可能名字重复，或没有写权限）。"),
                            );
                        }
                    }
                    refresh();
                });
            });
        }

        // ---- 修改 ----
        {
            let btn = b_edit.clone();
            let me = me_weak.clone();
            let refresh = refresh.clone();
            let selected = selected.clone();
            btn.connect_clicked(move |_| {
                let Some(cur) = selected() else {
                    let parent = me.upgrade();
                    crate::term::alert(parent.as_ref(), &tr("先在列表里选一个代理。"));
                    return;
                };
                // ⚠️ `Some(&cur)` 借了 `cur`，而内层闭包又要把 `cur`
                //    move 走 ⇒ 对话框拿一份**克隆**，闭包拿原件。
                let cur_for_dlg = cur.clone();
                // ⚠️ 子对话框的父窗口 = **管理器自己**（不是主窗口）
                let parent_arg = me.upgrade();
                let me = me.clone();
                let refresh = refresh.clone();
                edit_dialog(parent_arg.as_ref(), Some(&cur_for_dlg), move |opt| {
                    if let Some(mut e) = opt {
                        let parent = me.upgrade();
                        // ⚠️ **改名** ⇒ 旧名字的引用要跟着改（proxies::rename
                        //    干这件事）⇒ 这里只在名字没变时直接存。
                        if e.name != cur.name {
                            let new_name = e.name.clone();
                            if !proxies::rename(&cur.name, &new_name) {
                                crate::term::alert(
                                    parent.as_ref(),
                                    &tr("改名失败（可能新名字已经被别的代理用了）。"),
                                );
                                return;
                            }
                            // ⚠️ 改名成功后，**新名字**才是这条代理的名字。
                            //    （早先写的是 `e.name = cur.name.clone()` ⇒ 又把
                            //    旧名字存了一份 ⇒ 改名等于没改，还多出一条重复
                            //    的代理，连接引用也跟着乱。）
                            e.name = new_name;
                        }
                        let _ = proxies::save(&e);
                    }
                    refresh();
                });
            });
        }

        // ---- 删除 ----
        {
            let btn = b_del.clone();
            let me = me_weak.clone();
            let refresh = refresh.clone();
            let selected = selected.clone();
            btn.connect_clicked(move |_| {
                let Some(cur) = selected() else {
                    let parent = me.upgrade();
                    crate::term::alert(parent.as_ref(), &tr("先在列表里选一个代理。"));
                    return;
                };
                // ⚠️ **有连接在用 ⇒ 先说清楚影响面**（删了那些连接会退回
                //    直连，用户不该稀里糊涂被改掉）。
                let n = proxies::ref_count(&proxies::ini_path(), &cur.name);
                let msg = if n > 0 {
                    trf!(
                        "删除代理「{name}」？\n\n有 {n} 条连接在用它 ⇒ 删除后这些连接会改为直连。",
                        name = cur.name,
                        n = n
                    )
                } else {
                    trf!("删除代理「{name}」？", name = cur.name)
                };
                let me2 = me.clone();
                let refresh2 = refresh.clone();
                let cur2 = cur.clone();
                // ⚠️ 确认框的父窗口 = **管理器自己**（不是主窗口）
                let parent = me.upgrade();
                crate::panel::dialogs::confirm_title(
                    parent.as_ref(),
                    tr("删除代理"),
                    &msg,
                    tr("删除"),
                    move |yes| {
                        if yes {
                            let _ = proxies::delete(&cur2.name);
                            refresh2();
                        }
                        let _ = &me2;
                    },
                );
            });
        }

        dlg
    });
    // ⚠️ **已经开着**（比如先前从顶栏「工具 → 代理…」开过）⇒ `open_or_focus`
    //    只是**聚焦**它，压根没跑上面那段建窗口的代码 ⇒ 得在这里把它
    //    **升级成模态**，否则它仍然被「编辑连接」的 grab 挡住。
    if from_modal {
        if let Some(p) = parent.as_ref() {
            escalate_modal(&win, p);
        }
    }
}

/// 把代理管理器**升级成模态**（从模态对话框里打开时用）。
///
/// ⚠️ **为什么不能只「挂到模态父窗口下面」**：那样虽然也能收到点击，但
///    「编辑连接」上的按钮**仍然能点** ⇒ 用户会觉得「两个窗口都在响应」，
///    不知道该点哪个。规矩是「**最后打开的窗口是模态的**」⇒ 管理器自己
///    抓输入，「编辑连接」自然就点不动了（这才是模态该有的样子）。
///
/// ⚠️ **父对话框被关掉 ⇒ 必须把模态摘掉**：模态窗口会一直抓着输入，用户
///    就再也点不动主窗口了（整个程序像卡住）⇒ 父窗口一销毁就恢复成非模态，
///    并把 transient 挂回主窗口（别留一个指向已销毁窗口的父）。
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

/// **代理编辑对话框**（新建 / 修改共用）。
///
/// ⚠️ **主机没填就不让保存**（窗口不关）⇒ 用户当场改，不用重开。
fn edit_dialog<F: FnOnce(Option<ProxyEntry>) + 'static>(
    parent: Option<&gtk::Window>,
    init: Option<&ProxyEntry>,
    done: F,
) {
    let dlg = crate::windows::dialog(
        match init {
            Some(_) => tr("修改代理"),
            None => tr("新建代理"),
        },
        parent,
        &[
            (tr("取消"), gtk::ResponseType::Cancel),
            (tr("保存"), gtk::ResponseType::Ok),
        ],
    );
    dlg.set_default_size(420, -1);
    dlg.set_default_response(gtk::ResponseType::Ok);

    let root = crate::panel::dialogs::form_box();

    // 名字
    let w_name = gtk::Entry::new();
    w_name.set_text(init.map(|e| e.name.as_str()).unwrap_or(""));
    w_name.set_placeholder_text(Some(tr("留空 = 用「主机:端口」当名字")));
    w_name.set_tooltip_text(Some(
        tr("代理的名字。连接条目里存的就是这个名字，改了名引用会跟着改。"),
    ));

    // 类型
    let w_kind = gtk::ComboBoxText::new();
    for k in [ProxyKind::Socks5, ProxyKind::Socks4, ProxyKind::Http] {
        w_kind.append(Some(k.as_str()), k.label());
    }
    let cur_kind = init.map(|e| e.spec.kind).unwrap_or(ProxyKind::Socks5);
    w_kind.set_active_id(Some(cur_kind.as_str()));
    w_kind.set_tooltip_text(Some(
        tr("代理类型。SOCKS5 支持域名目标；SOCKS4 只能 IPv4 目标；HTTP CONNECT 走 HTTP 代理的隧道模式。"),
    ));

    // 主机
    let w_host = gtk::Entry::new();
    w_host.set_text(init.map(|e| e.spec.host.as_str()).unwrap_or(""));
    w_host.set_placeholder_text(Some(tr("代理主机，如 127.0.0.1")));

    // 端口
    let w_port = gtk::SpinButton::with_range(1.0, 65535.0, 1.0);
    w_port.set_digits(0);
    let cur_port = init.map(|e| e.spec.port).unwrap_or(cur_kind.default_port());
    w_port.set_value(f64::from(cur_port));

    // 账号
    let w_user = gtk::Entry::new();
    w_user.set_text(init.map(|e| e.spec.user.as_str()).unwrap_or(""));
    w_user.set_placeholder_text(Some(tr("没有就留空")));

    // 密码
    let w_pass = gtk::Entry::new();
    w_pass.set_text(
        init.and_then(|e| e.spec.password.as_ref())
            .map(|p| p.as_str())
            .unwrap_or(""),
    );
    w_pass.set_visibility(false);
    w_pass.set_placeholder_text(Some(tr("没有就留空")));

    root.append(&crate::panel::dialogs::form_section(tr("代理")));
    root.append(&crate::panel::dialogs::form_row(tr("名字"), &w_name));
    root.append(&crate::panel::dialogs::form_row(tr("类型"), &w_kind));
    root.append(&crate::panel::dialogs::form_row(tr("主机"), &w_host));
    root.append(&crate::panel::dialogs::form_row(tr("端口"), &w_port));
    root.append(&crate::panel::dialogs::form_row(tr("账号"), &w_user));
    root.append(&crate::panel::dialogs::form_row(tr("密码"), &w_pass));
    dlg.content_area().append(&root);

    // ⚠️ **必须 present()**：`gtk::Dialog::with_buttons` 只是**造**了对话框，
    //    不 present 它就**永远不会出现** ⇒ 点「新建…」看起来「点了没用」。
    //    （本项目其它对话框都是这么开的，见 settingsui / keyui / vaultui。）
    dlg.present();

    let parent = parent.cloned();
    // ⚠️ `connect_response` 的回调是 **Fn**（可能被调多次），而 `done` 是
    // **FnOnce**（只能被消费一次）⇒ 用 `Option` 包一层，第一次触发就 take
    // 走，后面再触发就是 None（不会重复回调）。
    let done = RefCell::new(Some(done));
    dlg.connect_response(move |dlg, resp| {
        // ⚠️⚠️ **先调 done，再 close()**（顺序反了 ⇒ 回调根本不会执行）
        //
        // GTK4 的 `gtk_window_close()` 是**销毁**窗口（不是 GTK3 的 hide）⇒
        // 对话框一销毁，**连着信号闭包一起没了** ⇒ 闭包持有的 `done`
        // （RefCell<Option<F>>）当场被丢弃 ⇒ 后面再调 `done(...)` 已经没
        // 东西可调了 ⇒ **用户点「保存」什么也不会发生**。
        //
        // ⇒ 所以：**把回调先跑掉，再关窗口**。
        if resp != gtk::ResponseType::Ok {
            if let Some(done) = done.borrow_mut().take() {
                done(None);
            }
            dlg.close();
            return;
        }
        let kind = w_kind
            .active_id()
            .as_deref()
            .and_then(ProxyKind::parse)
            .unwrap_or(ProxyKind::Socks5);
        let host = w_host.text().trim().to_string();
        if host.is_empty() {
            // ⚠️ **主机没填 ⇒ 不关窗口**（让用户当场改，别把对话框弹到眼前又弹走）
            crate::term::alert(parent.as_ref(), &tr("代理主机不能为空。"));
            return;
        }
        let spec = ProxySpec {
            kind,
            host: host.clone(),
            port: w_port.value().round().clamp(1.0, 65535.0) as u16,
            user: w_user.text().trim().to_string(),
            password: {
                let p = w_pass.text().to_string();
                if p.is_empty() {
                    None
                } else {
                    Some(Zeroizing::new(p))
                }
            },
        };
        // 名字留空 ⇒ 用「主机:端口」当名字（省得用户自己起名）
        let mut name = w_name.text().trim().to_string();
        if name.is_empty() {
            name = proxies::suggest_name(&spec);
        }
        // ⚠️ 同上：**先跑回调，再关窗口**（关早了回调就被丢了）。
        if let Some(done) = done.borrow_mut().take() {
            done(Some(ProxyEntry { name, spec }));
        }
        dlg.close();
    });
}
