//! 数据库连接的**新建 / 编辑**对话框（阶段 13）。
//!
//! **为什么连接信息要搬出工作台**：工作台里那块表单（类型 / 地址 / 端口 /
//! 用户 / 库 / 密码）占掉整整四行，把对象树和结果网格挤得没地方站。连接信息
//! 属于"连接"这一层，不属于"数据库操作"这一层——所以它搬到连接管理器与
//! 会话树里，工作台只留一行「当前连接」。
//!
//! **对话框的字段顺序就是用户说的那个顺序**：
//!
//! 1. **数据库类型**（PostgreSQL / MySQL）——先定类型，后面的默认值跟着走；
//! 2. **在哪个会话上连**——数据库通道是**复用这条 SSH 连接**的
//!    （`direct-tcpip` 转发，不新建 SSH 连接），所以"在哪连"就是"挂在哪个
//!    SSH 会话下"，这决定了它在连接树里的位置；
//! 3. 名称 / 地址 / 端口 / 用户 / 库 / 密码。
//!
//! **保存即落盘**（`databases.ini` + 可选的凭据库），不像从前那样"连上了才
//! 存"——现在连接是**先建好再用**，工作台不再负责创建。

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk::prelude::*;

use crate::backend::db::DbProto;
use crate::backend::dbstore::DbProfile;
use crate::backend::dbstore;
use crate::panel::dialogs;
use zeroize::Zeroizing;
use crate::i18n::tr;
use crate::trf;

/// 一个待保存的数据库连接。
#[derive(Debug, Clone)]
pub struct DbConnDraft {
    /// 数据库类型
    pub proto: DbProto,
    /// 连接名（ini 里的主键）；空 = 自动生成
    pub name: String,
    /// 从**跳板机视角**看的主机（`127.0.0.1` = 跳板机回环）
    pub host: String,
    pub port: u16,
    pub user: String,
    pub dbname: String,
    /// 密码（`None` = 这次不设密码）
    pub password: Option<Zeroizing<String>>,
    /// 密码存进凭据库
    pub remember: bool,
    /// 挂在哪个 SSH 会话下（`databases.ini` 的分组键）
    pub session_key: String,
}

impl DbConnDraft {
    /// 落盘成一条连接配置。
    ///
    /// **连接名是主键**：留空就按「类型 地址:端口/库」自动生成一个。
    pub fn to_profile(&self) -> DbProfile {
        let name = if self.name.trim().is_empty() {
            DbProfile::default_name(self.proto, &self.host, self.port, &self.dbname)
        } else {
            self.name.trim().to_string()
        };
        DbProfile {
            name,
            proto: self.proto,
            host: self.host.clone(),
            port: self.port,
            user: self.user.clone(),
            dbname: self.dbname.clone(),
            remember: self.remember,
        }
    }

    /// 校验；返回中文原因（`Ok` 通过）。
    pub fn validate(&self) -> Result<(), String> {
        if self.session_key.is_empty() {
            return Err(tr("请先选择「在哪个会话上连」").into());
        }
        if self.host.trim().is_empty() {
            return Err(tr("数据库地址不能为空").into());
        }
        if self.port == 0 {
            return Err(tr("端口无效（1-65535）").into());
        }
        if self.user.trim().is_empty() {
            return Err(tr("数据库用户不能为空").into());
        }
        Ok(())
    }
}

/// 把「**当场输入**的密码」放进**那个会话**的口袋（`PanelState.db_pass`）。
///
/// ⚠️ **为什么必须有这一步**（用户 2026-10-27 报的现象）：
/// 用户在「新建数据库连接」对话框里敲了密码，可**没勾**「记住密码」
/// → 密码**不落盘**（这是对的，不该偷偷存）→ 但**这次连接**也得用它啊！
/// 以前这里把密码直接丢了，工作台连的时候只能**再弹一次密码框**问用户
/// ——"刚才不是刚输过吗？"，看着就像密码框根本没生效。
///
/// 口袋是**按连接名**存的（见 `PanelState.db_pass`），所以同一个会话里
/// 多条连接各管各的密码。
///
/// **找不到对应会话就跳过**（那个会话没开标签页）：这时没有内存口袋可
/// 放，密码确实只能用一次——等用户打开那个会话的工作台时再问。
fn stash_password(session_key: &str, name: &str, pw: Option<&str>) {
    let Some(pw) = pw else { return };
    let Some(st) = crate::tabs::panel_state_by_session_key(session_key) else {
        return;
    };
    st.db_pass.borrow_mut().insert(
        name.to_string(),
        zeroize::Zeroizing::new(pw.to_string()),
    );
}

/// 「记住密码」勾选框 ⇒ **写回 ini 的标记**（纯函数，可单测）。
///
/// ⚠️ **为什么要这么算**（用户 2026-11-18 报「编辑这个数据库连接没用」）：
/// - **存得了**（凭据库能写 + 不是堡垒机会话）⇒ 用**勾选框的状态**
///   （用户能改，改了就照改）；
/// - **存不了**（凭据库锁着 / 没启用 / 堡垒机会话）⇒ **沿用原来存着的标记**。
///
/// ⛔ 以前是 `remember.set_active(p.remember && pol.can_remember && !bastion)`
/// ⇒ 凭据库**只是暂时锁着**的时候，勾选框被强制取消 ⇒ 保存时把 ini 里的
/// `remember=true` **抹掉** ⇒ 库里那份密码变成**孤儿**（没人再会去用它）
/// ⇒ 这条连接从此每次都要重输密码 ⇒ 用户看着就是「编辑没用」。
pub fn remember_writeback(stored: bool, can_store: bool, checkbox: bool) -> bool {
    if can_store {
        checkbox
    } else {
        stored
    }
}

/// 存一条连接（配置进 ini，密码按需进凭据库）。
///
/// **返回一句提示**（可能为空）：密码没记上时要说清楚为什么——用户以为
/// 记住了、下次连却要重输，比一开始就说清楚糟糕得多。
pub fn save(draft: &DbConnDraft) -> Option<String> {
    let profile = draft.to_profile();
    let mut hint = None;
    if profile.remember {
        match &draft.password {
            None => hint = Some(tr("密码没填，这次不保存").to_string()),
            Some(pw) => {
                if !crate::vault::exists() {
                    // **要说清楚去哪儿办**：光说"没保存"，用户不知道该做什么
                    hint = Some(
                        tr("凭据库还没建，密码这次没保存。\n\n\
                         凭据库是本机存连接密码的地方（用主密码加密）。\
                         去顶栏菜单「凭据库…」设个主密码建一个，\
                         之后勾上「存进凭据库」就能存住。\n\n\
                         不建也能用——只是每次连库要重新输密码。")
                            .to_string(),
                    );
                } else if !crate::vault::is_unlocked() {
                    hint = Some(
                        tr("凭据库没解锁，密码这次没保存。\n\n\
                         去顶栏菜单「凭据库…」输入主密码解锁，再保存一次这条连接。")
                            .to_string(),
                    );
                } else if !crate::vault::put(
                    &dbstore::vault_name(&draft.session_key, &profile.name),
                    pw.as_str(),
                ) {
                    hint = Some(tr("密码写入凭据库失败（凭据库可能已满或被占用）").to_string());
                }
            }
        }
    } else if draft.password.is_some() {
        // ⚠️ 用户**填了密码**、但「记住密码」没勾（或者那个勾选框压根没摆出来
        // —— 凭据库锁着 / 堡垒机会话）⇒ 这个密码**不会存起来**。
        // ⛔ 以前这里**什么都不说** ⇒ 用户以为存住了（下次连接又要重输，
        // 还以为自己的密码坏了）⇒ 「编辑这个数据库连接」就变成了"没用"。
        hint = Some(
            tr("这次填的密码只用这一次，没有存起来（下次连接还要重输）。\n\n\
               想让它记住：解锁凭据库后重新保存一次这条连接，并勾上「记住密码」。")
                .to_string(),
        );
    }
    if !profile.remember {
        // 用户明确说「别记住」⇒ 凭据库里那一份也删掉（不然是孤儿）。
        // （跟连接编辑器一个做法：用户说"别记住"就别留着。）
        // ⚠️ 库锁着时删不掉（读不了加密内容）⇒ 只是这次没删掉。
        let _ = crate::vault::remove(&dbstore::vault_name(&draft.session_key, &profile.name));
    }
    dbstore::save(&draft.session_key, &profile);
    // 会话树 / 连接管理器里要立刻能看到这条连接
    crate::sidebar::refresh();
    hint
}

/// 可选的会话（新建时让用户挑「在哪个会话上连」）。
///
/// 一行一个：`(会话键, 显示名)`。
/// 把表单内容装进滚动容器并限宽限高（阶段 73b，审计 P1-11）。
///
/// ⚠️ GTK4 的 CSS **没有** `max-width` / `max-height`（写了整条规则会被
/// 丢弃），Label 只能靠 `set_max_width_chars` 限宽；**容器**层面要限宽
/// 就得套滚动容器（`max-content-width` / `max-content-height`）。
fn form_in_scroller(content: &gtk::Box) -> gtk::ScrolledWindow {
    let sw = gtk::ScrolledWindow::new();
    sw.set_policy(gtk::PolicyType::Automatic, gtk::PolicyType::Automatic);
    sw.set_max_content_width(640);
    sw.set_max_content_height(520);
    sw.set_propagate_natural_width(true);
    sw.set_propagate_natural_height(true);
    sw.set_vexpand(true);
    sw.set_child(Some(content));
    sw
}

/// 这个会话是不是**堡垒机会话**（**没保存在连接列表里**）。
///
/// **为什么这么判**：堡垒机场景 = 用户**刻意不保存**会话（端口/密码下次
/// 就变，存下来是过期垃圾）⇒ 这条会话在连接列表里**找不到**。
/// 反过来，列表里有的会话 = 用户自己管理的普通连接。
///
/// ⚠️ 用户 2026-11-03：「对于堡垒机使用场景，**所有地方**都不要出现
///    『记住密码』」⇒ 这些会话里不摆那个勾选框（一次性会话的密码没有
///    "下次复用"可言，摆出来只会让人以为能存）。
pub fn is_bastion_session(session_key: &str) -> bool {
    !session_choices().iter().any(|(k, _)| k == session_key)
}

pub fn session_choices() -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    // 同一台机器的「主机:端口:用户」——用来去重
    let mut hosts = std::collections::HashSet::new();
    // 自建 + ssh config 的连接条目
    for e in crate::connmgr::load_all() {
        let o = e.to_opts();
        if !o.is_ssh() {
            continue; // 数据库通道只复用 SSH 连接
        }
        let key = dbstore::session_key(&o);
        if !seen.insert(key.clone()) {
            continue;
        }
        hosts.insert(host_tag(&o.host, o.port, &o.user));
        let label = o
            .title
            .clone()
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| format!("{}@{}:{}", o.user, o.host, o.port));
        out.push((key, label));
    }
    // 最近用过的（可能不在连接库里，比如命令行连的）
    for r in crate::recent::load() {
        let key = format!("{}@{}:{}", r.user, r.host, r.port);
        if !seen.insert(key.clone()) {
            continue;
        }
        // ⚠️ **同一台机器别列两遍**：连接条目里的会话键是 `s:<名字>`，
        // 最近项的是 `user@host:port` —— 两个键不一样，但指向同一台机器。
        // 都列出来的话用户会看到「srv-01」和「srv-01」两条，以为是两台服务器。
        let port = if r.port > 0 { r.port } else { 22 };
        if hosts.contains(&host_tag(&r.host, port, &r.user)) {
            continue;
        }
        out.push((key, r.label));
    }
    out
}

/// 主机去重标签（主机 + 端口 + 用户）。
fn host_tag(host: &str, port: i32, user: &str) -> String {
    format!("{}|{}|{}", host, port, user)
}

/* ---------------- 全局清单的新建 / 修改（阶段 222） ---------------- */

/// 一条**全局清单**条目的草稿（新建 / 修改对话框里的内容）。
#[derive(Debug, Clone)]
pub struct GlobalDraft {
    pub proto: DbProto,
    pub name: String,
    pub host: String,
    pub port: u16,
    pub user: String,
    pub dbname: String,
    /// 这次敲的密码（None = 没敲）。
    pub password: Option<Zeroizing<String>>,
    /// 「保存密码」勾了吗。
    pub save_password: bool,
}

impl GlobalDraft {
    /// 最终名字（留空就按「类型 地址:端口/库」自动生成）。
    pub fn effective_name(&self) -> String {
        let n = self.name.trim();
        if n.is_empty() {
            DbProfile::default_name(self.proto, &self.host, self.port, &self.dbname)
        } else {
            n.to_string()
        }
    }

    /// 校验；返回中文原因（Ok = 通过）。
    pub fn validate(&self) -> Result<(), String> {
        if self.host.trim().is_empty() {
            return Err(tr("数据库地址不能为空").into());
        }
        if self.port == 0 {
            return Err(tr("端口无效（1-65535）").into());
        }
        if self.user.trim().is_empty() {
            return Err(tr("数据库用户不能为空").into());
        }
        Ok(())
    }

    /// 落成一条清单项（**密码按混合落点处理**：优先凭据库，不可用时明文）。
    ///
    /// - 敲了密码 + 勾着保存 ⇒ 存（凭据库写不进去就退明文）；
    /// - 敲了密码 + 没勾 ⇒ **这次用一下，不存**（调用方塞口袋）；
    /// - 没敲密码 + 勾着 ⇒ **沿用已存的**（修改时「留空表示不改」）；
    /// - 没敲密码 + 没勾 ⇒ 忘掉已存的（明文键 + 凭据库那条都删）。
    pub fn to_entry(&self, old: Option<&dbstore::DbEntry>) -> dbstore::DbEntry {
        let mut e = dbstore::DbEntry {
            profile: DbProfile {
                name: self.effective_name(),
                proto: self.proto,
                host: self.host.trim().to_string(),
                port: self.port,
                user: self.user.trim().to_string(),
                dbname: self.dbname.trim().to_string(),
                // 全局条目不用「记住密码」那个标记（密码在哪看 pw_src）
                remember: false,
            },
            pw_src: old.map(|o| o.pw_src).unwrap_or(dbstore::PwSrc::None),
            password: old.and_then(|o| o.password.clone()),
        };
        match (&self.password, self.save_password) {
            (Some(pw), true) => dbstore::store_password(&mut e, pw.as_str()),
            (Some(_), false) => {}
            (None, true) => {}
            (None, false) => dbstore::forget_password(&mut e),
        }
        e
    }
}

/// 把「当场敲的密码」放进那个会话的口袋（全局条目带 g: 前缀，与老条目隔开）。
pub fn stash_global_password(session_key: &str, name: &str, pw: Option<&str>) {
    let Some(pw) = pw else { return };
    let Some(st) = crate::tabs::panel_state_by_session_key(session_key) else {
        return;
    };
    st.db_pass
        .borrow_mut()
        .insert(format!("g:{name}"), Zeroizing::new(pw.to_string()));
}

/// 新建 / 修改一条**全局清单**里的数据库（阶段 222）。
///
/// - 校验不过 / check 不过 ⇒ **提示写在框里、不关窗**；
/// - 先跑 done 再 close（关早了回调会被一起丢掉）；
/// - 子对话框的父窗口由调用方给（管理窗口要传**它自己**）。
pub fn ui_entry(
    parent: Option<&gtk::Window>,
    init: Option<&dbstore::DbEntry>,
    primary: &str,
    check: impl Fn(&GlobalDraft) -> Result<(), String> + 'static,
    done: impl FnOnce(Option<GlobalDraft>) + 'static,
) {
    ui_entry_impl(parent, init, primary, None, check, done)
}

/// 上面那个的内部版：test_st 给了就**先测连**（测通了才回调）。
fn ui_entry_impl(
    parent: Option<&gtk::Window>,
    init: Option<&dbstore::DbEntry>,
    primary: &str,
    test_st: Option<Rc<super::PanelState>>,
    check: impl Fn(&GlobalDraft) -> Result<(), String> + 'static,
    done: impl FnOnce(Option<GlobalDraft>) + 'static,
) {
    let title = match init {
        Some(_) => tr("修改数据库"),
        None => tr("新建数据库连接"),
    };
    // ⚠️ 走 windows::dialog：必定挂上父窗口（阶段 67 / 审计 P2-16）
    let dlg = crate::windows::dialog(
        title,
        parent,
        &[
            (tr("取消"), gtk::ResponseType::Cancel),
            (primary, gtk::ResponseType::Ok),
        ],
    );
    dlg.set_default_response(gtk::ResponseType::Ok);
    // ⚠️ 限宽（阶段 73b，审计 P1-11）：顶部说明只 wrap 不限宽会把框撑到 1030px
    dlg.set_default_size(560, -1);
    dialogs::style_dialog(&dlg);

    let box_ = dialogs::form_box();

    // ---- 1) 数据库类型 ----
    let proto = gtk::ComboBoxText::new();
    proto.append(Some("pg"), "PostgreSQL");
    proto.append(Some("mysql"), "MySQL");
    let cur_proto = init.map(|e| e.profile.proto).unwrap_or(DbProto::Postgres);
    proto.set_active_id(Some(cur_proto.as_str()));
    proto.set_tooltip_text(Some(tr("数据库类型；切换会按默认端口补全端口栏")));
    box_.append(&dialogs::form_row(tr("数据库类型"), &proto));

    // ---- 2) 说明：清单是全局一份，不绑会话 ----
    let tip = gtk::Label::new(Some(tr(
        "这条数据库会存进数据库清单（全局一份，不绑定会话）。连接时通过当前会话开通道，不新建连接、不占本地端口。",
    )));
    tip.add_css_class("pp-hint");
    tip.set_xalign(0.0);
    tip.set_wrap(true);
    tip.set_max_width_chars(60);
    box_.append(&tip);

    // ---- 3) 名字 ----
    let name = gtk::Entry::new();
    name.set_text(init.map(|e| e.profile.name.as_str()).unwrap_or(""));
    name.set_placeholder_text(Some(tr("名字（留空自动生成）")));
    box_.append(&dialogs::form_row(tr("名字"), &name));

    // ---- 4) 地址 / 端口 ----
    let host = gtk::Entry::new();
    host.set_text(init.map(|e| e.profile.host.as_str()).unwrap_or("127.0.0.1"));
    host.set_placeholder_text(Some(tr("数据库主机（从跳板机看）")));
    let port = gtk::Entry::new();
    port.set_text(
        &init
            .map(|e| e.profile.port)
            .unwrap_or_else(|| cur_proto.default_port())
            .to_string(),
    );
    port.set_width_chars(7);
    let (hp, _, _) = dialogs::form_pair(tr("地址"), &host, tr("端口"), &port);
    box_.append(&hp);

    // ---- 5) 用户 / 数据库 ----
    let user = gtk::Entry::new();
    user.set_text(init.map(|e| e.profile.user.as_str()).unwrap_or("postgres"));
    let dbname = gtk::Entry::new();
    dbname.set_text(init.map(|e| e.profile.dbname.as_str()).unwrap_or("postgres"));
    let (ud, _, _) = dialogs::form_pair(tr("用户"), &user, tr("数据库"), &dbname);
    box_.append(&ud);

    // ---- 6) 密码 + 保存密码 + 落点说明 ----
    let pass = gtk::Entry::new();
    pass.set_visibility(false);
    pass.set_placeholder_text(Some(if init.is_some() {
        tr("留空表示不改")
    } else {
        tr("密码（可留空）")
    }));
    let save_pw = gtk::CheckButton::with_label(tr("保存密码"));
    // ⚠️ **始终显示、默认勾上**（不按堡垒机会话判定：清单是全局一份，
    //    密码就该存下来；存不进去退明文，由下面那行说明讲清楚）。
    save_pw.set_active(true);
    let (pr, _, _) = dialogs::form_pair(tr("密码"), &pass, "", &save_pw);
    box_.append(&pr);
    box_.append(&dialogs::password_landing_label());

    let hint = gtk::Label::new(Some(""));
    hint.add_css_class("dim-label");
    hint.set_xalign(0.0);
    hint.set_wrap(true);
    box_.append(&hint);

    // 切换类型：端口 / 默认账号跟着走（只在还是默认值时改）
    {
        let port2 = port.clone();
        let user2 = user.clone();
        let dbname2 = dbname.clone();
        let proto2 = proto.clone();
        proto.connect_changed(move |_| {
            let p = proto2
                .active_id()
                .and_then(|s| DbProto::from_str(&s))
                .unwrap_or(DbProto::Postgres);
            let cur = port2.text().trim().to_string();
            if cur.is_empty() || cur == "5432" || cur == "3306" {
                port2.set_text(&p.default_port().to_string());
            }
            match p {
                DbProto::MySql => {
                    if user2.text().trim() == "postgres" {
                        user2.set_text("root");
                    }
                    if dbname2.text().trim() == "postgres" {
                        dbname2.set_text("");
                    }
                }
                DbProto::Postgres => {
                    if user2.text().trim() == "root" {
                        user2.set_text("postgres");
                    }
                    if dbname2.text().trim().is_empty() {
                        dbname2.set_text("postgres");
                    }
                }
            }
        });
    }

    // 套滚动容器 + 限宽限高（阶段 73b，审计 P1-11）
    dlg.content_area().append(&form_in_scroller(&box_));
    // ⚠️ **必须 present()**：不 present 就永远不会出现（点了像没反应）
    dlg.present();

    // ⚠️ connect_response 的回调是 Fn（可能被调多次），done 是 FnOnce
    //    ⇒ 用 Rc<RefCell<Option<Box<dyn FnOnce>>>> 包一层，第一次触发就 take。
    let done: Rc<RefCell<Option<Box<dyn FnOnce(Option<GlobalDraft>)>>>> =
        Rc::new(RefCell::new(Some(Box::new(done))));
    let check: Rc<dyn Fn(&GlobalDraft) -> Result<(), String>> = Rc::new(check);
    // 测连的结果要跨过异步回包 ⇒ 放共享格里
    let pending: Rc<RefCell<Option<GlobalDraft>>> = Rc::new(RefCell::new(None));
    let testing = Rc::new(Cell::new(false));

    dlg.connect_response(move |dlg, resp| {
        if resp != gtk::ResponseType::Ok {
            if let Some(f) = done.borrow_mut().take() {
                f(None);
            }
            dlg.close();
            return;
        }
        if testing.get() {
            return; // 正在测，别重复提交
        }
        let pw = pass.text().to_string();
        let draft = GlobalDraft {
            proto: proto
                .active_id()
                .and_then(|s| DbProto::from_str(&s))
                .unwrap_or(DbProto::Postgres),
            name: name.text().trim().to_string(),
            host: host.text().trim().to_string(),
            port: port.text().trim().parse().unwrap_or(0),
            user: user.text().trim().to_string(),
            dbname: dbname.text().trim().to_string(),
            password: (!pw.is_empty()).then(|| Zeroizing::new(pw)),
            save_password: save_pw.is_active(),
        };
        if let Err(e) = draft.validate() {
            hint.set_text(&format!("⚠ {e}"));
            return; // 不关对话框，让用户改
        }
        if let Err(e) = check(&draft) {
            hint.set_text(&format!("⚠ {e}"));
            return;
        }
        // ⚠️ **没有会话状态 ⇒ 没法测**（那个会话没开标签页）：直接存。
        let Some(st) = test_st.clone() else {
            if let Some(f) = done.borrow_mut().take() {
                f(Some(draft));
            }
            dlg.close();
            return;
        };
        // ---- 当场测连 ----
        //
        // ⚠️ **为什么不先打开工作台**：那样用户看到的是「工作台弹出来 + 一个
        //    『请输入密码』的框」，那个框很容易被错过。
        //    ⇒ **先测通再往下走**；不通就留在原地、在密码框那儿提示。
        testing.set(true);
        pass.remove_css_class("error");
        hint.set_text(tr("正在连接…（验证地址与密码）"));
        let cfg = crate::backend::db::DbConfig {
            proto: draft.proto,
            host: draft.host.clone(),
            port: draft.port,
            user: draft.user.clone(),
            dbname: draft.dbname.clone(),
            password: draft.password.clone(),
        };
        *pending.borrow_mut() = Some(draft);
        let pending2 = Rc::clone(&pending);
        let testing2 = Rc::clone(&testing);
        let hint2 = hint.clone();
        let pass2 = pass.clone();
        let dlg2 = dlg.clone();
        let done2 = Rc::clone(&done);
        st.db_test(cfg, move |result, needs_password| {
            testing2.set(false);
            let Some(draft) = pending2.borrow_mut().take() else {
                return;
            };
            match result {
                Ok(()) => {
                    hint2.set_text("");
                    // ⚠️ 先跑回调再关窗
                    if let Some(f) = done2.borrow_mut().take() {
                        f(Some(draft));
                    }
                    dlg2.close();
                }
                Err(msg) => {
                    // ⚠️ **留在原地**，把原因写在**密码框**那儿
                    let wrong_pw = crate::backend::db::is_password_error(&msg);
                    let tip = if needs_password {
                        tr("⚠ 服务器要密码，但这条连接没有密码 —— 请在上面填写密码").to_string()
                    } else if wrong_pw {
                        trf!("⚠ 密码不对：{msg}", msg = msg)
                    } else {
                        trf!("⚠ 连接失败：{msg}", msg = msg)
                    };
                    hint2.set_text(&tip);
                    if needs_password || wrong_pw {
                        pass2.add_css_class("error");
                        pass2.grab_focus();
                        if wrong_pw {
                            pass2.set_text("");
                        }
                    }
                }
            }
        });
    });
}

/// 新建一条数据库连接（**存进全局清单**，阶段 222）。
///
/// 签名没变（preset_session / on_done(会话键, 名字)），行为改了：
/// - 不再按会话存 ⇒ 堡垒机每次端口不同也不会丢配置；
/// - 给了会话状态 ⇒ 主按钮「连接」+ **先测连**；没有 ⇒ 主按钮「保存」。
pub fn ui_new(
    parent: Option<&gtk::Window>,
    preset_session: &str,
    st: Option<Rc<super::PanelState>>,
    on_done: impl Fn(&str, &str) + 'static,
) {
    let session_key = preset_session.to_string();
    let primary = if st.is_some() { tr("连接") } else { tr("保存") };
    let on_done: Rc<dyn Fn(&str, &str)> = Rc::new(on_done);
    ui_entry_impl(
        parent,
        None,
        &primary,
        st,
        |_d| Ok(()),
        move |opt| {
            let Some(d) = opt else { return };
            let e = d.to_entry(None);
            let name = e.profile.name.clone();
            dbstore::global_save(&e);
            // ⚠️ **这次连接就用刚敲的密码**（没勾「保存密码」也用）——
            //    否则工作台连的时候会再问一遍，看着像密码框没生效。
            stash_global_password(
                &session_key,
                &name,
                d.password.as_deref().map(|z| z.as_str()),
            );
            on_done(&session_key, &name);
        },
    );
}

/// 编辑一条已存在的数据库连接。
///
/// `key` = 会话键，`name` = 连接名。
pub fn ui_edit(parent: Option<&gtk::Window>, key: &str, name: &str) {
    let Some(p) = dbstore::get(key, name) else {
        dialogs::show_error(parent, tr("数据库连接"), &trf!("找不到连接「{name}」。", name = name));
        return;
    };
    // ⚠️ 走 `windows::dialog`：必定挂上父窗口（阶段 67 / 审计 P2-16）
    let dlg = crate::windows::dialog(tr("编辑数据库连接"), parent, &[
            (tr("取消"), gtk::ResponseType::Cancel),
            (tr("保存"), gtk::ResponseType::Ok),
        ]);
    dlg.set_default_response(gtk::ResponseType::Ok);
    // ⚠️ 限宽（阶段 73b，审计 P1-11）：与「新建」同一个版式 ⇒ 同样限 520–640
    dlg.set_default_size(560, -1);
    dialogs::style_dialog(&dlg);

    let box_ = dialogs::form_box();

    let proto = gtk::ComboBoxText::new();
    proto.append(Some("pg"), "PostgreSQL");
    proto.append(Some("mysql"), "MySQL");
    proto.set_active_id(Some(p.proto.as_str()));
    box_.append(&dialogs::form_row(tr("数据库类型"), &proto));

    // 会话不能改：连接属于哪条 SSH 连接是它的"位置"，挪走等于删了重建
    // （历史分组键、凭据库键都跟着会话键走）。
    let sess_label = gtk::Label::new(Some(&key.to_string()));
    sess_label.set_xalign(0.0);
    sess_label.add_css_class("dim-label");
    sess_label.set_selectable(true);
    box_.append(&dialogs::form_row(tr("所属会话（不能改）"), &sess_label));

    let name_e = gtk::Entry::new();
    name_e.set_text(&p.name);
    box_.append(&dialogs::form_row(tr("连接名"), &name_e));

    let host = gtk::Entry::new();
    host.set_text(&p.host);
    let port = gtk::Entry::new();
    port.set_text(&p.port.to_string());
    port.set_width_chars(7);
    let (hp, _, _) = dialogs::form_pair(tr("地址"), &host, tr("端口"), &port);
    box_.append(&hp);

    let user = gtk::Entry::new();
    user.set_text(&p.user);
    let dbname = gtk::Entry::new();
    dbname.set_text(&p.dbname);
    let (ud, _, _) = dialogs::form_pair(tr("用户"), &user, tr("数据库"), &dbname);
    box_.append(&ud);

    let pass = gtk::Entry::new();
    pass.set_visibility(false);
    pass.set_placeholder_text(Some(tr("密码（留空表示不改）")));
    let remember = gtk::CheckButton::with_label(tr("记住密码（存进凭据库）"));
    // ⚠️ 右边不要再写一遍「记住密码」（阶段 73b，审计 P1-11）
    // ⚠️ **凭据库存不住密码 ⇒ 整个不显示**（用户 2026-11-02）：同上。
    // ⚠️ **堡垒机会话 ⇒ 也不显示**（用户 2026-11-03）：同上。
    let pol = crate::vaultui::remember_policy(crate::vault::state());
    // ⚠️ **堡垒机会话 ⇒ 连"带着勾"都不行**（用户 2026-11-03）：勾选框已经
    //    藏起来了，要是还留着 `active`，保存时就会**悄悄**把密码写进
    //    凭据库 —— 用户压根没勾过。
    let bastion = is_bastion_session(key);
    // **存得了** = 凭据库能写 + 不是堡垒机会话。
    let can_store = pol.can_remember && !bastion;
    remember.set_visible(can_store);
    remember.set_sensitive(can_store);
    // 存不住的时候不许"带着勾"（看着像已经记住了，其实压根没存）
    remember.set_active(p.remember && can_store);
    // ⚠️ **写回 ini 的标记另算**（`remember_writeback`）：存不了的时候
    //    **沿用原来存着的标记** —— 凭据库只是暂时锁着，抹掉它会让库里
    //    那份密码变成孤儿（这条连接从此每次都要重输密码）。
    let (pr, _, _) = dialogs::form_pair(tr("密码"), &pass, "", &remember);
    box_.append(&pr);

    let hint = gtk::Label::new(Some(""));
    hint.add_css_class("dim-label");
    hint.set_xalign(0.0);
    hint.set_wrap(true);
    box_.append(&hint);

    // 套滚动容器 + 限宽限高（阶段 73b，审计 P1-11）
    dlg.content_area().append(&form_in_scroller(&box_));
    dlg.present();

    let key2 = key.to_string();
    dlg.connect_response(move |dlg, resp| {
        if resp != gtk::ResponseType::Ok {
            dlg.close();
            return;
        }
        let proto = proto
            .active_id()
            .and_then(|s| DbProto::from_str(&s))
            .unwrap_or(DbProto::Postgres);
        let pw = pass.text().to_string();
        let draft = DbConnDraft {
            proto,
            name: name_e.text().trim().to_string(),
            host: host.text().trim().to_string(),
            port: port.text().trim().parse().unwrap_or(0),
            user: user.text().trim().to_string(),
            dbname: dbname.text().trim().to_string(),
            password: (!pw.is_empty()).then(|| Zeroizing::new(pw)),
            // ⚠️ 写回的标记：存得了 ⇒ 用勾选框（用户能改）；存不了 ⇒
            //    **沿用原来存着的**（别因为库暂时锁着就把它抹掉）。
            remember: remember_writeback(p.remember, can_store, remember.is_active()),
            session_key: key2.clone(),
        };
        if let Err(e) = draft.validate() {
            hint.set_text(&format!("⚠ {e}"));
            return;
        }
        let profile = draft.to_profile();
        // 改名 = 换主键：老名字那条要删掉，否则树里会多出一条
        let renamed = profile.name != p.name;
        if renamed {
            dbstore::remove(&key2, &p.name);
            // ⚠️ 凭据库里**旧名字**那一条也删掉（键跟着连接名走）⇒
            //    不留一个没人再会用的孤儿密码（它在库里躺着，用户还以为
            //    密码存着）。
            let _ = crate::vault::remove(&dbstore::vault_name(&key2, &p.name));
        }
        let saved = save(&draft);
        // 改完的密码**这次连接就用它**（不勾「记住密码」也用）——
        // 否则用户明明改了密码，下次连还要重输一遍。
        stash_password(
            &key2,
            &profile.name,
            draft.password.as_deref().map(|z| z.as_str()),
        );
        dlg.close();
        // ⚠️ **总要有个回音**（用户 2026-11-18：「编辑这个数据库连接」没用）：
        //    以前只有"密码没存上"的时候才弹提示 ⇒ 正常保存时对话框一关
        //    就没动静了 ⇒ 用户看着像"点了没反应"。
        let body = match saved {
            Some(h) => trf!("「{v0}」已保存。\n\n{h}", v0 = profile.name, h = h),
            None => trf!("「{v0}」已保存。", v0 = profile.name),
        };
        dialogs::info(None, tr("连接已保存"), &body);
    });
}

/// 删除一条数据库连接（**二次确认**）。
///
/// 只删这一条连接的配置，不动它下面的表数据。
pub fn ui_remove(parent: Option<&gtk::Window>, key: &str, name: &str) {
    let label = trf!("删除数据库连接「{name}」？\n\n只删这条连接的配置（地址、账号、库名），不会动服务器上的数据。\n\n连接凭据也会一并删掉。", name = name);
    let key = key.to_string();
    let name = name.to_string();
    dialogs::confirm_with(parent, &label, tr("删除"), move |ok| {
        if !ok {
            return;
        }
        dbstore::remove(&key, &name);
        // 凭据库里的密码也删掉，别留孤儿
        let _ = crate::vault::remove(&dbstore::vault_name(&key, &name));
        crate::sidebar::refresh();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft() -> DbConnDraft {
        DbConnDraft {
            proto: DbProto::Postgres,
            name: String::new(),
            host: "127.0.0.1".into(),
            port: 5432,
            user: "postgres".into(),
            dbname: "postgres".into(),
            password: None,
            remember: false,
            session_key: "s:srv-01".into(),
        }
    }

    #[test]
    fn 连接名留空时自动生成() {
        let p = draft().to_profile();
        assert_eq!(p.name, "pg 127.0.0.1:5432/postgres");
    }

    #[test]
    fn 连接名用户填了就用用户的() {
        let mut d = draft();
        d.name = " 生产库 ".into();
        // 前后空白去掉（存进 ini 的主键不能带空格）
        assert_eq!(d.to_profile().name, "生产库");
    }

    #[test]
    fn 校验拦下空地址与空会话() {
        let mut d = draft();
        assert!(d.validate().is_ok());
        d.host = "  ".into();
        assert!(d.validate().is_err());
        let mut d2 = draft();
        d2.session_key = String::new();
        assert!(d2.validate().is_err());
        let mut d3 = draft();
        d3.port = 0;
        assert!(d3.validate().is_err());
        let mut d4 = draft();
        d4.user = String::new();
        assert!(d4.validate().is_err());
    }

    /// 凭据库**只是暂时锁着**时，编辑连接**不许**把「记住密码」抹掉
    /// （用户 2026-11-18 报「编辑这个数据库连接没用」）。
    ///
    /// ⛔ 以前是 `p.remember && pol.can_remember` ⇒ 锁着时勾被强制取消 ⇒
    ///    保存时 ini 里的 `remember=true` 没了 ⇒ 库里那份密码变成孤儿。
    #[test]
    fn 凭据库锁着时不抹掉记住密码标记() {
        // 存不了（锁着）⇒ 沿用原来存着的标记
        assert!(remember_writeback(true, false, false));
        // 存得了 ⇒ 用勾选框的状态（用户能改）
        assert!(remember_writeback(false, true, true));
        assert!(!remember_writeback(true, true, false));
        // 存不了、原来也没记 ⇒ 还是没记
        assert!(!remember_writeback(false, false, false));
    }
}
