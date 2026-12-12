//! 「新建终端」的二选一对话框（阶段 223）。
//!
//! **一句话**：点「新建终端」时给用户两个选择 ——
//! ① **当前服务器**（老行为：同一条物理连接上再开一个终端通道）；
//! ② **通过当前连接连接到其他服务器**（把当前这条 SSH 连接当**跳板**）。
//!
//! ## 跳板是怎么做的（不用新协议代码）
//!
//! 进程内动态转发（-D）本来就有一份：本地 SOCKS5 ⇒ `direct-tcpip` ⇒
//! **目标由服务器侧解析** ⇒ 目标只要跳板够得着就行
//! （[`crate::backend::forward::open_jump_socks`]）。
//! 而**两条终端传输本来就支持代理**：
//!
//! - 进程内 russh：直接拿 `opts.proxy` 去跟代理握手（[`crate::backend::proxy`]）；
//! - spawn 出去的 ssh：用本程序自己的 `--proxy-connect` 助手模式当 ProxyCommand
//!   （[`crate::term::proxy_command_string`]）。
//!
//! ⇒ 本模块只做三件事：**问用户**、**算目标连接参数**、**把跳板隧道接上**。

use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gtk::prelude::*;
use zeroize::Zeroizing;

use crate::args::ConnOptions;
use crate::backend::forward::{self, JumpSocks};
use crate::backend::hub::{self, SharedConn};
use crate::backend::proxy::{ProxyKind, ProxySpec};
use crate::i18n::tr;
use crate::trf;

/// 控件名（**冒烟靠它找控件** ⇒ 别改）。
pub const NAME_CHOICE_CURRENT: &str = "jump-choice-current";
pub const NAME_CHOICE_TARGET: &str = "jump-choice-target";
pub const NAME_HOST: &str = "jump-host";
pub const NAME_PORT: &str = "jump-port";
pub const NAME_USER: &str = "jump-user";
pub const NAME_PASSWORD: &str = "jump-password";
pub const NAME_MESSAGE: &str = "jump-message";

thread_local! {
    /// **当前打开的「新建终端」对话框**（冒烟用；GUI 对象不能进全局变量）。
    static LAST_DIALOG: std::cell::RefCell<Option<gtk::Window>> =
        const { std::cell::RefCell::new(None) };
}

/// 冒烟用：当前打开的「新建终端」对话框。
pub fn dialog_for_test() -> Option<gtk::Window> {
    LAST_DIALOG.with(|d| d.borrow().clone())
}

/// 用户在对话框里的选择。
pub enum Pick {
    /// 当前服务器（老行为）。
    Current,
    /// 经当前连接连到别的服务器（参数已备好；密码留空时连接时再问）。
    Target(ConnOptions),
}

/// 目标服务器（跳过去的那台）。
#[derive(Clone)]
struct Target {
    host: String,
    port: u16,
    user: String,
    pw: Option<Zeroizing<String>>,
}

/* ---------------- 纯函数（可单测，不碰 GTK） ---------------- */

/// 目标主机 / 端口的校验。
///
/// ⚠️ **端口不写死 22**：内网机器的 SSH 端口常常不是 22。
pub fn validate_target(host: &str, port: &str) -> Result<(String, u16), String> {
    let h = host.trim();
    if h.is_empty() {
        return Err(tr("目标主机不能为空").to_string());
    }
    let p = port.trim();
    let n: u32 = p
        .parse()
        .map_err(|_| tr("端口要在 1 到 65535 之间").to_string())?;
    if n == 0 || n > 65535 {
        return Err(tr("端口要在 1 到 65535 之间").to_string());
    }
    Ok((h.to_string(), n as u16))
}

/// 跳板（= 当前服务器）的**复用键**。
///
/// ⚠️ **必须与当前会话的键完全一致**：不一致 ⇒ 连接中枢会**另建一条连接**
/// ⇒ 那就不是「通过当前连接」了（而且会多问一次密码）。
pub fn jump_key(cur: &ConnOptions) -> hub::ServerKey {
    hub::ServerKey::new_with_proxy(&cur.host, cur.port, &cur.user, cur.proxy.as_ref())
}

/// 跳板隧道的 SOCKS5 代理规格（回环、无认证）。
pub fn jump_spec(socks_port: u16) -> ProxySpec {
    ProxySpec {
        kind: ProxyKind::Socks5,
        host: "127.0.0.1".to_string(),
        port: socks_port,
        user: String::new(),
        password: None,
    }
}

/// 目标（跳过去的那台服务器）的连接参数。
///
/// ⚠️ **不是同一个会话** ⇒ 名字 / 标题 / 转发规则 / 最近连接**都不能继承**：
/// - `session_name` / `title`：那是当前会话的名字 ⇒ 继承过去会串台；
/// - `forwards` / `inproc_forwards`：那是**当前服务器**的端口映射 ⇒ 对目标无意义；
/// - `proxycmd`：那是「怎么连到当前服务器」的命令 ⇒ 现在走的是跳板隧道；
/// - `record_recent`：跳过去的一次性连接**不进「最近连接」**（用户拍板）。
pub fn target_opts(
    cur: &ConnOptions,
    host: &str,
    port: u16,
    user: &str,
    pw: Option<&str>,
    socks_port: u16,
) -> ConnOptions {
    let mut o = cur.clone();
    o.host = host.trim().to_string();
    o.port = i32::from(port);
    let u = user.trim();
    if !u.is_empty() {
        o.user = u.to_string();
    }
    o.password = pw
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(|p| Zeroizing::new(p.to_string()));
    o.proxy = Some(jump_spec(socks_port));
    o.proxycmd = None;
    o.session_name = None;
    o.title = None;
    o.forwards.clear();
    o.inproc_forwards.clear();
    o.record_recent = false;
    o
}

/* ---------------- 跳板隧道登记表 ---------------- */

/// 一条跳板隧道（跳板连接 + 它的 SOCKS5 端口）。
struct JumpEntry {
    key: hub::ServerKey,
    conn: Arc<SharedConn>,
    socks: JumpSocks,
}

/// **跳板隧道登记表**：每个跳板连接一条，**随进程存活**。
///
/// ⚠️ **为什么必须登记**：隧道断了目标会话就断了 ⇒ 它得活到目标会话结束；
///   而「目标会话什么时候结束」界面这边不好挂钩（页签会被拖来拖去、会被关）
///   ⇒ 干脆**活到进程结束**。
/// ⚠️ **安全性**：端口只听**回环** ⇒ 只有本机能用；跳板连接断了隧道自然失效。
/// ⚠️ **复用**：同一个跳板只开一条隧道 ⇒ 跳到多台服务器时共用（与「每个服务器
///   一条连接」的思路一致）。
static JUMPS: Mutex<Vec<JumpEntry>> = Mutex::new(Vec::new());

/// 查一条**还活着**的跳板隧道（跳板连接没断才算数）。
fn find_jump(key: &hub::ServerKey) -> Option<u16> {
    let g = JUMPS.lock().unwrap_or_else(|e| e.into_inner());
    g.iter()
        .find(|e| &e.key == key && !e.conn.is_closed())
        .map(|e| e.socks.port)
}

/// 登记一条跳板隧道（**替掉同键的旧隧道**）。
fn register_jump(key: hub::ServerKey, conn: Arc<SharedConn>, socks: JumpSocks) {
    let mut g = JUMPS.lock().unwrap_or_else(|e| e.into_inner());
    g.retain(|e| e.key != key);
    g.push(JumpEntry { key, conn, socks });
}

/// 拿到（或建）跳板隧道：返回 SOCKS5 端口。
///
/// ⚠️ **走的是中枢里同一条连接**（复用键 = 当前会话的键）⇒ 不额外开连接、
///   不额外问密码（当前会话走进程内时）。
async fn jump_tunnel(cur: &ConnOptions, pw: Option<&str>) -> Result<u16, String> {
    let key = jump_key(cur);
    if let Some(port) = find_jump(&key) {
        return Ok(port);
    }
    let creds = hub::Creds {
        password: pw.map(|p| p.to_string()),
        keyfile: cur.keyfile.clone().filter(|k| !k.is_empty()),
        proxycmd: cur.proxycmd.clone().filter(|c| !c.is_empty()),
        proxy: cur.proxy.clone(),
        keepalive_sec: cur.keepalive_sec,
        auth_method: cur.auth_method,
        auth_order: cur.auth_order,
    };
    let conn = hub::acquire(key.clone(), &creds)
        .await
        .map_err(|e| e.0)?;
    let socks = forward::open_jump_socks(conn.session().clone())
        .await
        .map_err(|e| e.0)?;
    let port = socks.port;
    register_jump(key, conn, socks);
    Ok(port)
}

/// 备好目标连接参数（**会连一次跳板** ⇒ 可能要几秒）。
fn prepare(
    cur: &ConnOptions,
    cur_pw: Option<&str>,
    target: &Target,
) -> Result<ConnOptions, String> {
    let rt = hub::runtime();
    rt.block_on(async {
        let port = jump_tunnel(cur, cur_pw).await?;
        Ok(target_opts(
            cur,
            &target.host,
            target.port,
            &target.user,
            target.pw.as_ref().map(|p| p.as_str()),
            port,
        ))
    })
}

/* ---------------- 对话框 ---------------- */

/// 「当前连接」那一行的文字（`user@host:port`）。
fn describe_conn(cur: &ConnOptions) -> String {
    let port = if cur.port <= 0 { 22 } else { cur.port };
    if cur.user.trim().is_empty() {
        format!("{}:{}", cur.host, port)
    } else {
        format!("{}@{}:{}", cur.user, cur.host, port)
    }
}

/// 提示行（出错时标红，平时是灰提示）。
fn show_msg(l: &gtk::Label, text: &str, is_err: bool) {
    l.set_text(text);
    l.set_visible(!text.is_empty());
    if is_err {
        l.remove_css_class("pp-hint");
        l.add_css_class("pp-err-text");
    } else {
        l.remove_css_class("pp-err-text");
        l.add_css_class("pp-hint");
    }
}

/// 开始准备跳板（**在工作线程里做** ⇒ 不卡界面）。
///
/// ⚠️ `widget_for_response` 在 gtk4-rs 0.11 里标了 deprecated（GTK 4.10 起）
///   ⇒ 项目里 `panel` 模块整体 `allow(deprecated)` ⇒ 这里也单独放行。
#[allow(deprecated)]
fn start_prepare(
    dlg: gtk::Dialog,
    cur: ConnOptions,
    cur_pw: Option<String>,
    target: Target,
    on_pick: Rc<dyn Fn(Pick)>,
    msg: gtk::Label,
) {
    if let Some(w) = dlg.widget_for_response(gtk::ResponseType::Ok) {
        w.set_sensitive(false);
    }
    show_msg(&msg, &tr("正在准备跳板连接…"), false);
    dlg.present();

    let (tx, rx) = std::sync::mpsc::channel::<Result<ConnOptions, String>>();
    let cur_thread = cur.clone();
    let pw_thread = cur_pw.clone();
    let target_thread = target.clone();
    std::thread::Builder::new()
        .name("pp-jump".into())
        .spawn(move || {
            let r = prepare(&cur_thread, pw_thread.as_deref(), &target_thread);
            let _ = tx.send(r);
        })
        .ok();

    let mut asked_pw = false;
    glib::timeout_add_local(Duration::from_millis(120), move || {
        match rx.try_recv() {
            Ok(Ok(opts)) => {
                (on_pick)(Pick::Target(opts));
                dlg.destroy();
                glib::ControlFlow::Break
            }
            Ok(Err(e)) => {
                // ⚠️ **跳板要密码**（当前会话走 spawn 时中枢里没有进程内连接）
                //    ⇒ 当场问一次当前服务器的密码，再试一遍。
                if !asked_pw && crate::i18n::looks_like_auth_failure(&e) {
                    asked_pw = true;
                    let parent = dlg.transient_for();
                    let d2 = dlg.clone();
                    let m2 = msg.clone();
                    let c2 = cur.clone();
                    let t2 = target.clone();
                    let o2 = on_pick.clone();
                    crate::panel::dialogs::ask_password(
                        parent.as_ref(),
                        tr("需要当前服务器的密码"),
                        &trf!(
                            "要把当前连接当跳板，需要先连上当前服务器：\n{e}",
                            e = e
                        ),
                        move |pw| match pw {
                            Some(p) => {
                                start_prepare(
                                    d2.clone(),
                                    c2.clone(),
                                    Some(p),
                                    t2.clone(),
                                    o2.clone(),
                                    m2.clone(),
                                );
                            }
                            None => {
                                d2.destroy();
                            }
                        },
                    );
                    return glib::ControlFlow::Break;
                }
                if let Some(w) = dlg.widget_for_response(gtk::ResponseType::Ok) {
                    w.set_sensitive(true);
                }
                show_msg(&msg, &e, true);
                dlg.present();
                glib::ControlFlow::Break
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
            Err(_) => glib::ControlFlow::Break,
        }
    });
}

/// 打开「新建终端」的选择对话框。
///
/// ⚠️ **父窗口**：走 `windows::dialog` ⇒ **必定挂上**（没挂会被冒烟抓住）。
/// ⚠️ **回调**：`Rc<dyn Fn(Pick)>`（主线程内用 ⇒ 不必 Send）。
pub fn open_dialog(
    parent: Option<&gtk::Window>,
    cur: &ConnOptions,
    cur_pw: Option<String>,
    on_pick: Rc<dyn Fn(Pick)>,
) {
    let dlg = crate::windows::dialog(
        tr("新建终端"),
        parent,
        &[
            (tr("取消"), gtk::ResponseType::Cancel),
            (tr("连接"), gtk::ResponseType::Ok),
        ],
    );
    dlg.set_default_response(gtk::ResponseType::Ok);
    dlg.set_default_size(520, -1);
    crate::panel::dialogs::style_dialog(&dlg);

    let box_ = crate::panel::dialogs::form_box();

    // ---- 当前连接是什么（说清楚「经它跳」的前提）----
    let cur_line = gtk::Label::new(Some(&trf!(
        "当前连接：{v}",
        v = describe_conn(cur)
    )));
    cur_line.add_css_class("pp-hint");
    cur_line.set_xalign(0.0);
    cur_line.set_wrap(true);
    box_.append(&cur_line);

    // ---- 两个选择（默认 = 当前服务器）----
    //
    // ⚠️ **为什么用 ToggleButton 而不是 RadioButton**：gtk4-rs **没有**
    //   `RadioButton` 的绑定（gtk4 0.11 里只有 `ToggleButton`）⇒ 用 GTK4 的
    //   **togglebutton group** 语义（`set_group`）⇒ 天然互斥（项目首选项
    //   的分段控件也是这么做的，见 `settingsui::segmented`）。
    let radio_cur = gtk::ToggleButton::with_label(tr("当前服务器"));
    radio_cur.set_hexpand(true);
    radio_cur.set_widget_name(NAME_CHOICE_CURRENT);
    let radio_jump = gtk::ToggleButton::with_label(tr("通过当前连接连接到其他服务器"));
    radio_jump.set_hexpand(true);
    radio_jump.set_widget_name(NAME_CHOICE_TARGET);
    radio_jump.set_group(Some(&radio_cur));
    radio_cur.set_active(true);
    let choice_row = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    choice_row.add_css_class("linked");
    choice_row.append(&radio_cur);
    choice_row.append(&radio_jump);
    box_.append(&choice_row);

    // ---- 目标服务器那几栏（选第二项才露出来）----
    let target_box = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let host = gtk::Entry::new();
    host.set_placeholder_text(Some(tr("目标主机（从跳板看）")));
    host.set_widget_name(NAME_HOST);
    target_box.append(&crate::panel::dialogs::form_row(tr("主机"), &host));
    let port = gtk::Entry::new();
    port.set_text("22");
    port.set_width_chars(7);
    port.set_widget_name(NAME_PORT);
    let user = gtk::Entry::new();
    user.set_text(&cur.user);
    user.set_widget_name(NAME_USER);
    let (up, _, _) = crate::panel::dialogs::form_pair(tr("端口"), &port, tr("账号"), &user);
    target_box.append(&up);
    let pw = gtk::Entry::new();
    pw.set_visibility(false);
    pw.set_placeholder_text(Some(tr("密码（可留空，留空则连接时再问）")));
    pw.set_widget_name(NAME_PASSWORD);
    target_box.append(&crate::panel::dialogs::form_row(tr("密码"), &pw));
    let tip = gtk::Label::new(Some(tr(
        "目标主机名由当前连接的服务器解析 ⇒ 只要跳板够得着就能连上。",
    )));
    tip.add_css_class("pp-hint");
    tip.set_xalign(0.0);
    tip.set_wrap(true);
    target_box.append(&tip);
    target_box.set_visible(false);
    box_.append(&target_box);

    // ---- 提示行（出错 / 正在准备）----
    let msg = gtk::Label::new(Some(""));
    msg.set_xalign(0.0);
    msg.set_wrap(true);
    msg.set_visible(false);
    msg.set_widget_name(NAME_MESSAGE);
    box_.append(&msg);

    dlg.content_area().append(&box_);

    // 选第二项时才露出目标那几栏
    {
        let tb = target_box.clone();
        radio_jump.connect_toggled(move |r| {
            tb.set_visible(r.is_active());
        });
    }

    let cur2 = cur.clone();
    let cur_pw2 = cur_pw.clone();
    let on_pick2 = on_pick.clone();
    dlg.connect_response(move |d, resp| {
        if resp != gtk::ResponseType::Ok {
            d.destroy();
            return;
        }
        // ① 当前服务器（老行为）
        if radio_cur.is_active() {
            on_pick2(Pick::Current);
            d.destroy();
            return;
        }
        // ② 经当前连接连到别的服务器
        let (h, p) = match validate_target(&host.text(), &port.text()) {
            Ok(v) => v,
            Err(e) => {
                // ⚠️ **不关窗**：就地报错 ⇒ 用户改完再点（别让他重开一遍）
                show_msg(&msg, &e, true);
                d.present();
                return;
            }
        };
        let pw_text = pw.text().to_string();
        let target = Target {
            host: h,
            port: p,
            user: user.text().to_string(),
            pw: if pw_text.trim().is_empty() {
                None
            } else {
                Some(Zeroizing::new(pw_text))
            },
        };
        start_prepare(
            d.clone(),
            cur2.clone(),
            cur_pw2.clone(),
            target,
            on_pick2.clone(),
            msg.clone(),
        );
    });

    // 记下这一扇（**冒烟用**；GUI 对象不能进全局变量 ⇒ 用 thread_local）。
    LAST_DIALOG.with(|d| *d.borrow_mut() = Some(dlg.clone().upcast()));
    dlg.present();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cur_opts() -> ConnOptions {
        let mut o = ConnOptions::default();
        o.host = "10.0.0.5".into();
        o.port = 22;
        o.user = "root".into();
        o
    }

    #[test]
    fn 目标主机为空要报错() {
        assert!(validate_target("   ", "22").is_err());
    }

    #[test]
    fn 端口越界要报错() {
        assert!(validate_target("h", "0").is_err());
        assert!(validate_target("h", "65536").is_err());
        assert!(validate_target("h", "abc").is_err());
    }

    #[test]
    fn 正常目标能解析() {
        let (h, p) = validate_target(" db1 ", "2222").unwrap();
        assert_eq!(h, "db1");
        assert_eq!(p, 2222);
    }

    #[test]
    fn 目标参数覆盖主机端口账号() {
        let cur = cur_opts();
        let o = target_opts(&cur, "db1", 2222, "dba", None, 1080);
        assert_eq!(o.host, "db1");
        assert_eq!(o.port, 2222);
        assert_eq!(o.user, "dba");
    }

    #[test]
    fn 目标参数不继承会话身份与转发() {
        let mut cur = cur_opts();
        cur.session_name = Some("会话名".into());
        cur.title = Some("标题".into());
        cur.forwards.push("L:1.2.3.4:5:6:7".into());
        cur.inproc_forwards.push("D:1080".into());
        cur.proxycmd = Some("nc %h %p".into());
        let o = target_opts(&cur, "db1", 22, "dba", None, 1080);
        assert!(o.session_name.is_none());
        assert!(o.title.is_none());
        assert!(o.forwards.is_empty());
        assert!(o.inproc_forwards.is_empty());
        assert!(o.proxycmd.is_none());
        // ⚠️ 跳过去的是**一次性**连接 ⇒ 不进「最近连接」
        assert!(!o.record_recent);
    }

    #[test]
    fn 目标参数带跳板代理() {
        let cur = cur_opts();
        let o = target_opts(&cur, "db1", 22, "dba", None, 1080);
        let sp = o.proxy.expect("目标必须走跳板隧道");
        assert_eq!(sp.kind, ProxyKind::Socks5);
        assert_eq!(sp.host, "127.0.0.1");
        assert_eq!(sp.port, 1080);
        assert!(!sp.is_none());
    }

    #[test]
    fn 目标密码只在内存里不进argv() {
        let cur = cur_opts();
        let o = target_opts(&cur, "db1", 22, "dba", Some("s3cret"), 1080);
        assert_eq!(
            o.password.as_deref().map(|p| p.as_str()),
            Some("s3cret")
        );
        // ⚠️ 规则 4：密码**不进 argv**；spawn 那条路要走 SOCKS 跳板。
        if let Some(av) = crate::term::build_ssh_argv(&o) {
            let joined = av.join(" ");
            assert!(!joined.contains("s3cret"), "密码不许进 argv");
            assert!(joined.contains("socks5"), "spawn 那条路要走 SOCKS 跳板");
            assert!(joined.contains("db1"), "目标主机要进 ProxyCommand");
        }
    }

    #[test]
    fn 目标密码留空就是没有() {
        let cur = cur_opts();
        let o = target_opts(&cur, "db1", 22, "dba", None, 1080);
        assert!(o.password.is_none());
    }

    #[test]
    fn 跳板复用键等于当前会话的键() {
        let mut cur = cur_opts();
        cur.proxy = Some(jump_spec(1080));
        let k1 = jump_key(&cur);
        let k2 = hub::ServerKey::new_with_proxy(
            &cur.host,
            cur.port,
            &cur.user,
            cur.proxy.as_ref(),
        );
        assert_eq!(k1, k2);
    }
}
