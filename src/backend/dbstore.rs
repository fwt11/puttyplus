//! 数据库连接配置持久化（7.2.7 / 阶段 10）：`~/.config/puttyplus/databases.ini`。
//!
//! 只存非敏感字段（连接名/类型/地址/端口/用户/库/是否记住密码）；密码进
//! 凭据库（`vault`），键名 `db:<会话键>/<连接名>`，不落 ini、不进 argv/日志。
//!
//! **一个 SSH 会话下可以有多个数据库连接**（阶段 10）：ini 里会话键是父组，
//! 每个数据库连接是它的**子组**：
//!
//! ```ini
//! [root@10.0.0.1:22]
//! count=2
//!
//! [root@10.0.0.1:22/本地 PG]
//! proto=pg
//! host=127.0.0.1
//! port=5432
//! user=postgres
//! dbname=postgres
//! remember=true
//!
//! [root@10.0.0.1:22/测试库 MySQL]
//! proto=mysql
//! host=127.0.0.1
//! port=3306
//! user=root
//! dbname=demo
//! ```
//!
//! 连接之间靠**连接名**区分（用户可自己命名，见侧边栏的会话树）。
//!
//! **向后兼容**：老版本一个会话只有一份配置，直接写在会话组里
//! （`[root@h:22]` 下面就是 `proto=…`）。读的时候如果会话组自己带
//! `proto`，就当成一条"没有名字"的老配置——升级不会把用户的配置弄丢。

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

use glib::KeyFile;
use zeroize::Zeroizing;

use super::db::DbProto;
use crate::args::ConnOptions;
use crate::i18n::tr;
use crate::trf;

/// 一个数据库连接配置。
#[derive(Debug, Clone, PartialEq)]
pub struct DbProfile {
    /// 连接名（用户可命名）；同一 SSH 会话下靠它区分多个连接。
    /// 空 = 老版本遗留的那一份（没名字）。
    pub name: String,
    pub proto: DbProto,
    pub host: String,
    pub port: u16,
    pub user: String,
    pub dbname: String,
    /// 用户勾了「记住密码」；密码本身在凭据库里
    pub remember: bool,
}

impl DbProfile {
    /// 没填连接名时自动生成一个（省得用户每回都自己起名）。
    ///
    /// 形如 `pg 127.0.0.1:5432/postgres`——类型 + 地址 + 库，一眼能分清。
    pub fn default_name(proto: DbProto, host: &str, port: u16, dbname: &str) -> String {
        let db = if dbname.is_empty() { "" } else { dbname };
        format!("{} {}:{}/{}", proto.as_str(), host, port, db)
    }

    /// 一行摘要（侧边栏 / 状态栏用）。
    pub fn summary(&self) -> String {
        format!(
            "{} {}:{}/{}",
            self.proto.as_str(),
            self.host,
            self.port,
            self.dbname
        )
    }
}

/// 会话标识：会话名优先，否则 `user@host:port`（与连接管理器语义一致，
/// 重启后仍然稳定）。
pub fn session_key(o: &ConnOptions) -> String {
    if let Some(n) = o.session_name.as_deref().filter(|s| !s.is_empty()) {
        return format!("s:{n}");
    }
    format!("{}@{}:{}", o.user, o.host, o.port)
}

/// 凭据库里的名字 → `(会话键, 连接名)`。
///
/// **给"凭据库管理器"用**：用户想看库里存了些什么，光看 `db:root@h:22/postgres`
/// 这一坨不好读，拆成"哪个会话的哪条连接"就清楚了。
///
/// - 新格式 `db:<会话键>/<连接名>` → `(会话键, 连接名)`；
/// - 老格式 `db:<会话键>`（一个会话一份配置）→ `(会话键, "")`；
/// - 不带 `db:` 前缀的（理论上没有）→ 整体当会话键。
pub fn split_vault_name(full: &str) -> (String, String) {
    let body = full.strip_prefix("db:").unwrap_or(full);
    match body.split_once('/') {
        Some((k, n)) => (k.to_string(), n.to_string()),
        None => (body.to_string(), String::new()),
    }
}

/// 凭据库里的键名（避免和连接密码重名）。
///
/// 带连接名 → `db:<会话键>/<连接名>`；老版本（一个会话一份配置）的键是
/// `db:<会话键>`，读的时候两个都试（新的优先）。
pub fn vault_name(key: &str, name: &str) -> String {
    if name.is_empty() {
        format!("db:{key}")
    } else {
        format!("db:{key}/{name}")
    }
}

/// 老版本的凭据库键（一个会话一份配置）。
pub fn legacy_vault_name(key: &str) -> String {
    format!("db:{key}")
}

fn ini_path() -> PathBuf {
    // 环境变量可覆盖：测试与调试时想看/改别的文件，不必动真实配置。
    if let Some(p) = std::env::var_os("PUTTYPLUS_DB_INI") {
        if !p.is_empty() {
            return PathBuf::from(p);
        }
    }
    glib::user_config_dir()
        .join("puttyplus")
        .join("databases.ini")
}

/// KeyFile 组名不能含 `[` `]` 与换行；会话名可能带这些字符。
fn group(key: &str) -> String {
    key.chars()
        .map(|c| match c {
            '[' | ']' | '\n' | '\r' => '_',
            _ => c,
        })
        .collect()
}

/// 子组名（`<会话组>/<连接名>`）。
fn child_group(key: &str, name: &str) -> String {
    format!("{}/{}", group(key), group(name))
}

/// 读 ini（读不到就当空文件）。
fn load_kf(path: &std::path::Path) -> KeyFile {
    let kf = KeyFile::new();
    let _ = kf.load_from_file(path, glib::KeyFileFlags::NONE);
    kf
}

/// **原子写** ini（阶段 222 起所有写路径都走这里）。
///
/// - 同目录临时文件 + rename：两个标签同时写时不会因偏移交错把内容写重；
/// - **600 权限**：文件里可能有明文密码（全局清单的兜底落点）⇒ 临时文件
///   先设好权限再 rename（rename 会带着临时文件的权限过去）。
fn write_kf(path: &std::path::Path, kf: &KeyFile) -> bool {
    if let Some(dir) = path.parent() {
        if !dir.as_os_str().is_empty() {
            if std::fs::create_dir_all(dir).is_err() {
                return false;
            }
            let _ = crate::platform::perm::set_private_dir(dir);
        }
    }
    let data = kf.to_data();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    let name = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "databases.ini".into());
    let tmp = path.with_file_name(format!(".{name}.{}.{nanos}.tmp", std::process::id()));
    if std::fs::write(&tmp, data.as_bytes()).is_err() {
        return false;
    }
    let _ = crate::platform::perm::set_private_file(&tmp);
    if std::fs::rename(&tmp, path).is_err() {
        let _ = std::fs::remove_file(&tmp);
        return false;
    }
    true
}

/* ---------------- 读 ---------------- */

/// 列出会话下的所有数据库连接（按 ini 里的顺序）。
pub fn list(key: &str) -> Vec<DbProfile> {
    list_from(&ini_path(), key)
}

fn list_from(path: &std::path::Path, key: &str) -> Vec<DbProfile> {
    let kf = KeyFile::new();
    if kf.load_from_file(path, glib::KeyFileFlags::NONE).is_err() {
        return Vec::new();
    }
    let g = group(key);
    let mut out: Vec<DbProfile> = Vec::new();
    // 子组 = 正式的多连接条目
    for gname in kf.groups() {
        if !gname.starts_with(&format!("{g}/")) {
            continue;
        }
        let name = gname[g.len() + 1..].to_string();
        if let Some(p) = profile_from(&kf, &gname, &name) {
            out.push(p);
        }
    }
    // 老格式：会话组自己带 proto（升级前写的那一份）
    if out.is_empty() {
        if let Some(p) = profile_from(&kf, &g, "") {
            out.push(p);
        }
    }
    out
}

/// 取指定名字的连接。
pub fn get(key: &str, name: &str) -> Option<DbProfile> {
    get_from(&ini_path(), key, name)
}

fn get_from(path: &std::path::Path, key: &str, name: &str) -> Option<DbProfile> {
    let kf = KeyFile::new();
    if kf.load_from_file(path, glib::KeyFileFlags::NONE).is_err() {
        return None;
    }
    if !name.is_empty() {
        let g = child_group(key, name);
        if kf.has_group(&g) {
            return profile_from(&kf, &g, name);
        }
    }
    // 名字对不上就退回第一条（用户改名后老配置还在）
    list_from(path, key).into_iter().next()
}

/// 会话下的第一个连接（打开数据库窗口时默认预填它）。
pub fn first(key: &str) -> Option<DbProfile> {
    list(key).into_iter().next()
}

/// 从 KeyFile 的一个组里读出一份配置。
fn profile_from(kf: &KeyFile, g: &str, name: &str) -> Option<DbProfile> {
    if !kf.has_group(g) {
        return None;
    }
    let proto = kf
        .string(g, "proto")
        .ok()
        .and_then(|s| DbProto::from_str(&s))
        .unwrap_or(DbProto::Postgres);
    let host = kf.string(g, "host").ok()?.to_string();
    if host.is_empty() {
        return None;
    }
    let port = kf
        .string(g, "port")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or_else(|| proto.default_port());
    let user = kf.string(g, "user").ok().unwrap_or_default().to_string();
    let dbname = kf.string(g, "dbname").ok().unwrap_or_default().to_string();
    let remember = kf.boolean(g, "remember").unwrap_or(false);
    Some(DbProfile {
        name: name.to_string(),
        proto,
        host,
        port,
        user,
        dbname,
        remember,
    })
}

/* ---------------- 写 ---------------- */

/// 存一个连接（按连接名覆盖；同名就是更新，不同名就是新增）。
pub fn save(key: &str, p: &DbProfile) -> bool {
    save_to(&ini_path(), key, p)
}

fn save_to(path: &std::path::Path, key: &str, p: &DbProfile) -> bool {
    let before = std::fs::read_to_string(path).unwrap_or_default();
    if let Some(dir) = path.parent() {
        if std::fs::create_dir_all(dir).is_err() {
            return false;
        }
        let _ = crate::platform::perm::set_private_dir(dir);
    }
    let kf = KeyFile::new();
    let _ = kf.load_from_file(path, glib::KeyFileFlags::NONE);
    let parent = group(key);
    // 会话组里记一份数量（给人看的，也方便将来直接读）
    let count = kf
        .groups()
        .iter()
        .filter(|x| x.starts_with(&format!("{parent}/")))
        .count();
    kf.set_string(&parent, "count", &(count.max(1)).to_string());

    // **老格式迁移**：升级前一个会话只有一份配置，直接写在会话组里
    // （`[key]` 下面就是 proto=…）。现在配置住子组，老的那份得搬过去——
    // 不搬的话它既不在子组里（读不到），又还占着会话组（同一条连接出现两次）。
    if kf.has_key(&parent, "proto").unwrap_or(false) {
        if let Some(old) = profile_from(&kf, &parent, "") {
            let same = old.proto == p.proto
                && old.host == p.host
                && old.port == p.port
                && old.user == p.user
                && old.dbname == p.dbname;
            if !same {
                // 内容不同 → 当成另一条连接保留下来（别把用户的配置弄丢）
                let old_name = DbProfile::default_name(old.proto, &old.host, old.port, &old.dbname);
                write_profile(&kf, &child_group(key, &old_name), &old);
            }
        }
        for k in ["proto", "host", "port", "user", "dbname", "remember"] {
            let _ = kf.remove_key(&parent, k);
        }
    }

    write_profile(&kf, &child_group(key, &p.name), p);
    let _ = before;
    write_kf(path, &kf)
}

/// 把一份配置写进 KeyFile 的一个组。
fn write_profile(kf: &KeyFile, g: &str, p: &DbProfile) {
    kf.set_string(g, "proto", p.proto.as_str());
    kf.set_string(g, "host", &p.host);
    kf.set_string(g, "port", &p.port.to_string());
    kf.set_string(g, "user", &p.user);
    kf.set_string(g, "dbname", &p.dbname);
    if p.remember {
        kf.set_boolean(g, "remember", true);
    } else {
        let _ = kf.remove_key(g, "remember");
    }
}

/// 删掉一个连接（按名字）。返回是否真的删掉了。
pub fn remove(key: &str, name: &str) -> bool {
    remove_from(&ini_path(), key, name)
}

fn remove_from(path: &std::path::Path, key: &str, name: &str) -> bool {
    let kf = KeyFile::new();
    if kf.load_from_file(path, glib::KeyFileFlags::NONE).is_err() {
        return false;
    }
    let parent = group(key);
    let g = child_group(key, name);
    if !kf.has_group(&g) {
        return false;
    }
    let _ = kf.remove_group(&g);
    let count = kf
        .groups()
        .iter()
        .filter(|x| x.starts_with(&format!("{parent}/")))
        .count();
    kf.set_string(&parent, "count", &count.to_string());
    write_kf(path, &kf)
}

/* ---------------- 全局「数据库清单」（阶段 222） ---------------- */
//
// **为什么要有全局清单**：老模型把数据库连接**按会话键**存（键 = 「s:<连接名>」
// 或「用户@主机:端口」）。堡垒机每次启动端口都不同 ⇒ 键每次都变 ⇒
// 存过的连接下次找不到；而且堡垒机会话压根不显示「记住密码」⇒ 密码永远
// 存不下来。
//
// ⇒ 现在：**清单是全局一份**（名字 + 内容），不绑定任何会话；连接时由
// 调用方指定走哪条 SSH 会话的通道（直接转发，不新建 SSH 连接）。
//
// ## 存储
//
// 同一个 databases.ini，父组 [dbs]，每条一个子组 [dbs/<名字>]：
//
//     [dbs]
//     migrated=true
//
//     [dbs/生产库]
//     proto=pg
//     host=127.0.0.1
//     port=5432
//     user=postgres
//     dbname=postgres
//     pw_src=vault          ; vault | plain（没有这个键 = 没存密码）
//     password=…            ; 仅 pw_src=plain 时才有
//
// ⚠️ 父组名 dbs 不可能与会话键撞名（会话键必带「s:」或「@」/「:」）。
//
// ## 密码落点（用户 2026-12-11 拍板：优先凭据库，不可用时明文）
//
// - 存：先试凭据库「dbg:<名字>」；写不进去（没建 / 锁着）⇒ 退明文；
// - 取：**只认 pw_src**（不跨源回退）——否则「锁着时存了明文、解锁后
//   又读到库里那条旧密码」会连错库。

/// 全局清单在 ini 里的**父组名**。
pub const DBS_GROUP: &str = "dbs";

/// 这条数据库的密码**存在哪**。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PwSrc {
    /// 没存。
    None,
    /// 在凭据库里（「dbg:<名字>」）。
    Vault,
    /// 明文在本机 databases.ini（600 权限）。
    Plain,
}

impl PwSrc {
    fn as_str(self) -> &'static str {
        match self {
            PwSrc::None => "",
            PwSrc::Vault => "vault",
            PwSrc::Plain => "plain",
        }
    }

    fn parse(s: &str) -> Self {
        match s.trim() {
            "vault" => PwSrc::Vault,
            "plain" => PwSrc::Plain,
            _ => PwSrc::None,
        }
    }
}

/// 清单里的一条数据库（**名字** + **内容** + 密码在哪）。
#[derive(Debug, Clone, PartialEq)]
pub struct DbEntry {
    /// 名字 + 连接内容（remember 在全局条目里不用）。
    pub profile: DbProfile,
    /// 密码存在哪。
    pub pw_src: PwSrc,
    /// 明文密码（**仅** pw_src == Plain 时有值）。
    pub password: Option<Zeroizing<String>>,
}

impl DbEntry {
    /// 名字（清单里的主键）。
    pub fn name(&self) -> &str {
        &self.profile.name
    }

    /// 密码存着了吗（不管存在哪）。
    pub fn has_password(&self) -> bool {
        self.pw_src != PwSrc::None
    }
}

/// 凭据库的**抽象**（单测注入假实现 ⇒ **不碰用户真实凭据库**，AGENTS.md 规则 7）。
pub trait VaultLike {
    /// 写一条；写不进去（没建 / 锁着）⇒ false。
    fn put(&self, name: &str, pw: &str) -> bool;
    /// 取一条；读不到（锁着 / 没有）⇒ None。
    fn get(&self, name: &str) -> Option<Zeroizing<String>>;
    /// 删一条。
    fn remove(&self, name: &str) -> bool;
}

/// 真的凭据库（转发到 crate::vault）。
pub struct RealVault;

impl RealVault {
    /// 明文库（建了库、没设主密码）**顺手解锁**——它没有密码要验，
    /// unlock("") 秒过、不跑 Argon2。
    ///
    /// ⚠️ **为什么必须有这一步**（阶段 222 实测踩到的）：vault::put/get
    /// 要求「已解锁」，**连明文库也是**；而 vaultui::remember_policy 把
    /// Plain 算「存得住」、界面说明也写着「密码会存进本机凭据库」。两边
    /// 不对齐的话，用户明明建了凭据库，密码却退进 databases.ini 的明文
    /// 兜底——**界面说的和实际做的自相矛盾**。
    ///
    /// ⚠️ **加密库锁着时绝不做**：那要用户输主密码，不能替用户解 ⇒
    /// put 照旧失败 ⇒ 退明文兜底（这正是设计里「锁着就明文」那一档）。
    fn ensure_plain_unlocked() {
        if crate::vault::state() == crate::vault::State::Plain && !crate::vault::is_unlocked() {
            let _ = crate::vault::unlock("");
        }
    }
}

impl VaultLike for RealVault {
    fn put(&self, name: &str, pw: &str) -> bool {
        Self::ensure_plain_unlocked();
        crate::vault::put(name, pw)
    }
    fn get(&self, name: &str) -> Option<Zeroizing<String>> {
        Self::ensure_plain_unlocked();
        crate::vault::get(name)
    }
    fn remove(&self, name: &str) -> bool {
        Self::ensure_plain_unlocked();
        crate::vault::remove(name)
    }
}

/// 全局条目在凭据库里的键名（「db:」前缀是按会话的老条目，别混）。
pub fn global_vault_name(name: &str) -> String {
    format!("dbg:{name}")
}

/* ---------------- 读 / 写 ---------------- */

/// 全部清单项（**按名字排序** ⇒ 界面上顺序稳定）。
pub fn global_list() -> Vec<DbEntry> {
    global_list_from(&ini_path())
}

/// 同 [global_list]，但路径可注入（测试用）。
fn global_list_from(path: &std::path::Path) -> Vec<DbEntry> {
    let kf = load_kf(path);
    let prefix = format!("{DBS_GROUP}/");
    let mut groups: Vec<String> = kf
        .groups()
        .into_iter()
        .map(|g| g.to_string())
        .filter(|g| g.starts_with(&prefix))
        .collect();
    groups.sort();
    groups
        .into_iter()
        .filter_map(|g| {
            let name = g[prefix.len()..].to_string();
            entry_from(&kf, &g, &name)
        })
        .collect()
}

/// 按名字找一条。
pub fn global_get(name: &str) -> Option<DbEntry> {
    global_get_from(&ini_path(), name)
}

/// 同 [global_get]，但路径可注入。
fn global_get_from(path: &std::path::Path, name: &str) -> Option<DbEntry> {
    let kf = load_kf(path);
    let g = child_group(DBS_GROUP, name);
    entry_from(&kf, &g, name)
}

/// 从一个组里读出一条清单项（**坏了就 None** ⇒ 那一条被跳过，不影响别的）。
fn entry_from(kf: &KeyFile, g: &str, name: &str) -> Option<DbEntry> {
    let profile = profile_from(kf, g, name)?;
    let mut pw_src = kf
        .string(g, "pw_src")
        .ok()
        .map(|s| PwSrc::parse(&s))
        .unwrap_or(PwSrc::None);
    let password = if pw_src == PwSrc::Plain {
        kf.string(g, "password")
            .ok()
            .map(|s| Zeroizing::new(s.to_string()))
            .filter(|s| !s.is_empty())
    } else {
        None
    };
    // 标着「明文」却没读到密码 ⇒ 当没存（别让界面说「已存密码」却连不上）
    if pw_src == PwSrc::Plain && password.is_none() {
        pw_src = PwSrc::None;
    }
    Some(DbEntry {
        profile,
        pw_src,
        password,
    })
}

/// 新增或更新一条（**同名即覆盖**）。
pub fn global_save(entry: &DbEntry) -> bool {
    let ok = global_save_from(&ini_path(), entry);
    if ok {
        notify_changed();
    }
    ok
}

/// 同 [global_save]，但路径可注入。
fn global_save_from(path: &std::path::Path, entry: &DbEntry) -> bool {
    if entry.profile.name.trim().is_empty() {
        return false;
    }
    let kf = load_kf(path);
    write_entry(&kf, entry);
    write_kf(path, &kf)
}

/// 把一条清单项写进 KeyFile 的一个子组。
fn write_entry(kf: &KeyFile, e: &DbEntry) {
    let g = child_group(DBS_GROUP, &e.profile.name);
    kf.set_string(&g, "proto", e.profile.proto.as_str());
    kf.set_string(&g, "host", &e.profile.host);
    kf.set_string(&g, "port", &e.profile.port.to_string());
    kf.set_string(&g, "user", &e.profile.user);
    kf.set_string(&g, "dbname", &e.profile.dbname);
    // 全局条目不用「记住密码」那个标记（密码在哪看 pw_src）
    let _ = kf.remove_key(&g, "remember");
    match e.pw_src {
        PwSrc::None => {
            let _ = kf.remove_key(&g, "pw_src");
        }
        _ => kf.set_string(&g, "pw_src", e.pw_src.as_str()),
    }
    match (&e.pw_src, &e.password) {
        (PwSrc::Plain, Some(pw)) => kf.set_string(&g, "password", pw.as_str()),
        // ⚠️ 不是明文 ⇒ **必须把明文键删掉**（否则「升级进凭据库」后明文还躺着）
        _ => {
            let _ = kf.remove_key(&g, "password");
        }
    }
}

/// 删一条（顺带**尽力**删凭据库里那条；库锁着时删不掉，但也没人会再读它）。
pub fn global_remove(name: &str) -> bool {
    let ok = global_remove_from(&ini_path(), name, &RealVault);
    if ok {
        notify_changed();
    }
    ok
}

/// 同 [global_remove]，但路径与凭据库可注入。
fn global_remove_from(path: &std::path::Path, name: &str, vault: &dyn VaultLike) -> bool {
    let kf = load_kf(path);
    let g = child_group(DBS_GROUP, name);
    if !kf.has_group(&g) {
        return false;
    }
    let _ = kf.remove_group(&g);
    if !write_kf(path, &kf) {
        return false;
    }
    let _ = vault.remove(&global_vault_name(name));
    true
}

/// 改名（**清单里没有引用** ⇒ 不用带引用一起改；凭据库里的键要跟着搬）。
///
/// ⚠️ 密码在凭据库里、而凭据库**读不出来**（锁着 / 那条已经不在）⇒
/// **拒绝改名，一个字都不写盘**——否则用户以为改了个名，其实密码丢了。
pub fn global_rename(old: &str, new: &str) -> Result<(), String> {
    let r = global_rename_from(&ini_path(), old, new, &RealVault);
    if r.is_ok() {
        notify_changed();
    }
    r
}

/// 同 [global_rename]，但路径与凭据库可注入。
fn global_rename_from(
    path: &std::path::Path,
    old: &str,
    new: &str,
    vault: &dyn VaultLike,
) -> Result<(), String> {
    let new = new.trim();
    if new.is_empty() || new == old {
        return Err(tr("新名字不能为空，也不能和原来一样。").to_string());
    }
    let kf = load_kf(path);
    let old_g = child_group(DBS_GROUP, old);
    let new_g = child_group(DBS_GROUP, new);
    let Some(mut e) = entry_from(&kf, &old_g, old) else {
        return Err(trf!("清单里找不到「{name}」。", name = old));
    };
    if kf.has_group(&new_g) {
        return Err(tr("这个名字已经被别的数据库用了。").to_string());
    }
    if e.pw_src == PwSrc::Vault {
        let Some(pw) = vault.get(&global_vault_name(old)) else {
            return Err(tr("凭据库现在读不出这条数据库的密码（锁着，或那条已经不在库里）：改名会把密码丢掉。请先解锁凭据库再改名。").to_string());
        };
        if !vault.put(&global_vault_name(new), pw.as_str()) {
            return Err(tr("凭据库写不进去，改名没有做。").to_string());
        }
    }
    e.profile.name = new.to_string();
    write_entry(&kf, &e);
    let _ = kf.remove_group(&old_g);
    if !write_kf(path, &kf) {
        return Err(tr("写盘失败（没有写权限？）。").to_string());
    }
    if e.pw_src == PwSrc::Vault {
        let _ = vault.remove(&global_vault_name(old));
    }
    Ok(())
}

/* ---------------- 密码落点 ---------------- */

/// 把密码存到这条数据库上：**优先凭据库，写不进去就退明文**（用户 2026-12-11 拍板）。
pub fn store_password(entry: &mut DbEntry, pw: &str) {
    store_password_with(entry, pw, &RealVault)
}

/// 同 [store_password]，但凭据库可注入。
pub fn store_password_with(entry: &mut DbEntry, pw: &str, vault: &dyn VaultLike) {
    if vault.put(&global_vault_name(&entry.profile.name), pw) {
        entry.pw_src = PwSrc::Vault;
        entry.password = None;
    } else {
        entry.pw_src = PwSrc::Plain;
        entry.password = Some(Zeroizing::new(pw.to_string()));
    }
}

/// 忘掉这条数据库的密码（明文键 + 凭据库里那条都删；库锁着时凭据库那条删不掉）。
pub fn forget_password(entry: &mut DbEntry) {
    forget_password_with(entry, &RealVault)
}

/// 同 [forget_password]，但凭据库可注入。
pub fn forget_password_with(entry: &mut DbEntry, vault: &dyn VaultLike) {
    let _ = vault.remove(&global_vault_name(&entry.profile.name));
    entry.pw_src = PwSrc::None;
    entry.password = None;
}

/// 取这条数据库存着的密码（**只认 pw_src**，不跨源回退）。
pub fn global_resolve_password(entry: &DbEntry) -> Option<Zeroizing<String>> {
    global_resolve_password_with(entry, &RealVault)
}

/// 同 [global_resolve_password]，但凭据库可注入。
pub fn global_resolve_password_with(
    entry: &DbEntry,
    vault: &dyn VaultLike,
) -> Option<Zeroizing<String>> {
    match entry.pw_src {
        PwSrc::Vault => vault.get(&global_vault_name(&entry.profile.name)),
        PwSrc::Plain => entry.password.clone(),
        PwSrc::None => None,
    }
}

/* ---------------- 名字 ---------------- */

/// **不重名的名字**（重了就在后面加序号）。
pub fn unique_name(base: &str, taken: &[String]) -> String {
    let base = base.trim();
    let base = if base.is_empty() { "db" } else { base };
    if !taken.iter().any(|t| t == base) {
        return base.to_string();
    }
    for i in 2..1000 {
        let cand = format!("{base} ({i})");
        if !taken.iter().any(|t| *t == cand) {
            return cand;
        }
    }
    format!("{base} ({})", taken.len() + 1)
}

/// 「内容相同」的判据（迁移去重用）：类型 + 地址（小写）+ 端口 + 用户 + 库。
fn content_key(p: &DbProfile) -> (String, String, u16, String, String) {
    (
        p.proto.as_str().to_string(),
        p.host.trim().to_lowercase(),
        p.port,
        p.user.trim().to_string(),
        p.dbname.trim().to_string(),
    )
}

/* ---------------- 老数据的一次性导入 ---------------- */

/// 把「按会话保存」的老连接**一次性**收进全局清单（阶段 222）。
///
/// - **老条目一条都不删**（侧栏树照旧能用）；
/// - 按内容去重（同一台库在好几个会话键下存过 ⇒ 只进一条）；
/// - 密码：凭据库读得到才搬（db:<会话键>/<名字> ⇒ dbg:<新名>），
///   读不到（库锁着）就留空 ⇒ 列表里显示「未存密码」，用户补一次即可；
/// - **一次性**：[dbs] migrated=true 打过标记就不再跑
///   （否则用户删掉导入的条目后，重启又会被老数据**复活**）。
///
/// 返回值 = 有没有真的写过盘（没写过就不动用户文件）。
pub fn migrate_sessions_to_global() -> bool {
    let ok = migrate_sessions_to_global_from(&ini_path(), &RealVault);
    if ok {
        notify_changed();
    }
    ok
}

/// 同 [migrate_sessions_to_global]，但路径与凭据库可注入。
fn migrate_sessions_to_global_from(path: &std::path::Path, vault: &dyn VaultLike) -> bool {
    let kf = load_kf(path);
    // 1) 已经迁过 ⇒ 不碰文件
    if kf.boolean(DBS_GROUP, "migrated").unwrap_or(false) {
        return false;
    }
    // 2) 已有清单（内容键 + 已占的名字）
    let mut seen: Vec<(String, String, u16, String, String)> = Vec::new();
    let mut taken: Vec<String> = Vec::new();
    for e in global_list_from(path) {
        seen.push(content_key(&e.profile));
        taken.push(e.profile.name.clone());
    }
    // 3) 扫所有老组（子组 [<会话键>/<名字>] 与老格式「会话组自带 proto」）
    let prefix = format!("{DBS_GROUP}/");
    for g in kf.groups() {
        let gname = g.to_string();
        if gname == DBS_GROUP || gname.starts_with(&prefix) {
            continue;
        }
        let (key, name) = match gname.split_once('/') {
            Some((k, n)) => (k.to_string(), n.to_string()),
            None => (gname.clone(), String::new()),
        };
        // ⚠️ host 空的组 profile_from 自己会返回 None ⇒ 跳过
        let Some(p) = profile_from(&kf, &gname, &name) else {
            continue;
        };
        let ck = content_key(&p);
        if seen.contains(&ck) {
            continue;
        }
        let base = if p.name.trim().is_empty() {
            DbProfile::default_name(p.proto, &p.host, p.port, &p.dbname)
        } else {
            p.name.clone()
        };
        let nm = unique_name(&base, &taken);
        taken.push(nm.clone());
        seen.push(ck);
        let mut e = DbEntry {
            profile: DbProfile {
                name: nm.clone(),
                ..p
            },
            pw_src: PwSrc::None,
            password: None,
        };
        // 密码：老键在凭据库里 ⇒ 搬过去（读不到就算了，不影响连接配置）
        // ⚠️ 组名里的会话键/名字是**净化过**的（方括号、换行变成下划线），
        //    带这些字符的会话名会因此对不上凭据库键 ⇒ 那条密码搬不过来（用户补一次）。
        let pw = vault
            .get(&vault_name(&key, &name))
            .or_else(|| vault.get(&legacy_vault_name(&key)));
        if let Some(pw) = pw {
            if vault.put(&global_vault_name(&nm), pw.as_str()) {
                e.pw_src = PwSrc::Vault;
            }
        }
        write_entry(&kf, &e);
    }
    // 4) 打标记（**哪怕一条都没导入也要打** ⇒ 以后不再扫）
    kf.set_boolean(DBS_GROUP, "migrated", true);
    write_kf(path, &kf)
}

/* ---------------- 变更通知（界面刷新用） ---------------- */

/// 清单变了要刷新的回调。
struct ChangeHook {
    /// 回调还活着吗？死了就摘掉（别让列表越积越长）。
    alive: Rc<Cell<bool>>,
    f: Rc<dyn Fn(Rc<Cell<bool>>)>,
}

thread_local! {
    /// 清单变了要刷新界面的回调。
    static CHANGE_HOOKS: RefCell<Vec<ChangeHook>> = const { RefCell::new(Vec::new()) };
}

/// 注册「清单变了」的回调。
///
/// ⚠️ 回调**自带存活句柄**（参数 alive）：窗口关掉了就把它置否
/// ⇒ 等于自己注销（否则每开一次窗口就多挂一个回调）。
pub fn add_change_hook(f: impl Fn(Rc<Cell<bool>>) + 'static) -> Rc<Cell<bool>> {
    let alive = Rc::new(Cell::new(true));
    let alive_for_hook = Rc::clone(&alive);
    CHANGE_HOOKS.with(|h| {
        h.borrow_mut().push(ChangeHook {
            alive: alive_for_hook,
            f: Rc::new(f),
        });
    });
    alive
}

/// 通知所有订阅者（清单增删改之后调）。
///
/// ⚠️ 先把回调**取出来**再调（不在借用里调）：回调里可能又去改清单
/// ⇒ 在借用里调就是二次借用 → panic。
pub fn notify_changed() {
    let hooks: Vec<(Rc<Cell<bool>>, Rc<dyn Fn(Rc<Cell<bool>>)>)> = CHANGE_HOOKS.with(|h| {
        let mut v = h.borrow_mut();
        v.retain(|x| x.alive.get());
        v.iter()
            .map(|x| (Rc::clone(&x.alive), Rc::clone(&x.f)))
            .collect()
    });
    for (alive, hk) in hooks {
        hk(alive);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp_ini(tag: &str) -> std::path::PathBuf {
        // ⚠ 文件放在一个临时目录里，**进程退出时整块删**（见
        // `util::testutil`）—— 以前这些 .ini 直接落在 `target/` 里，
        // 每次跑测试都多留一批。
        let dir = crate::util::testutil::temp_dir_in(
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target"),
            &format!("dbstore-tests-{}-{tag}", std::process::id()),
        );
        dir.join(format!("{tag}.ini"))
    }

    fn profile(name: &str, port: u16) -> DbProfile {
        DbProfile {
            name: name.to_string(),
            proto: DbProto::Postgres,
            host: "127.0.0.1".into(),
            port,
            user: "postgres".into(),
            dbname: "postgres".into(),
            remember: true,
        }
    }

    #[test]
    fn session_key_uses_name_then_address() {
        let mut o = ConnOptions::default();
        o.host = "h".into();
        o.user = "u".into();
        o.port = 2222;
        assert_eq!(session_key(&o), "u@h:2222");
        o.session_name = Some("prod".into());
        assert_eq!(session_key(&o), "s:prod");
    }

    #[test]
    fn group_name_is_keyfile_safe() {
        assert_eq!(group("a[b]c"), "a_b_c");
        assert_eq!(group("a[b]c"), group("a[b]c"));
    }

    #[test]
    fn one_session_keeps_multiple_profiles() {
        let path = tmp_ini("multi");
        let _ = std::fs::remove_file(&path);
        assert!(save_to(&path, "u@h:22", &profile("本地 PG", 5432)));
        assert!(save_to(&path, "u@h:22", &profile("测试 MySQL", 3306)));
        let list = list_from(&path, "u@h:22");
        assert_eq!(list.len(), 2, "{list:?}");
        assert_eq!(list[0].name, "本地 PG");
        assert_eq!(list[0].port, 5432);
        assert_eq!(list[1].name, "测试 MySQL");
        assert_eq!(list[1].port, 3306);
        // 换个会话键看不到别人的
        assert!(list_from(&path, "other@h:22").is_empty());
        // 按名字取
        assert_eq!(get_from(&path, "u@h:22", "测试 MySQL").unwrap().port, 3306);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn saving_same_name_updates_in_place() {
        let path = tmp_ini("update");
        let _ = std::fs::remove_file(&path);
        assert!(save_to(&path, "u@h:22", &profile("本地 PG", 5432)));
        let mut p2 = profile("本地 PG", 5433);
        p2.dbname = "other".into();
        assert!(save_to(&path, "u@h:22", &p2));
        let list = list_from(&path, "u@h:22");
        assert_eq!(list.len(), 1, "{list:?}");
        assert_eq!(list[0].port, 5433);
        assert_eq!(list[0].dbname, "other");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn remove_drops_one_profile_only() {
        let path = tmp_ini("remove");
        let _ = std::fs::remove_file(&path);
        assert!(save_to(&path, "u@h:22", &profile("A", 5432)));
        assert!(save_to(&path, "u@h:22", &profile("B", 3306)));
        assert!(remove_from(&path, "u@h:22", "A"));
        let list = list_from(&path, "u@h:22");
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "B");
        assert!(!remove_from(&path, "u@h:22", "不存在"));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn legacy_single_profile_is_still_readable() {
        // 升级前一个会话只有一份配置，直接写在会话组里
        let path = tmp_ini("legacy");
        std::fs::write(
            &path,
            "[u@h:22]\nproto=pg\nhost=h\nport=1111\nuser=u\ndbname=d\n",
        )
        .unwrap();
        let list = list_from(&path, "u@h:22");
        assert_eq!(list.len(), 1, "{list:?}");
        assert_eq!(list[0].host, "h");
        assert_eq!(list[0].port, 1111);
        assert_eq!(list[0].name, "");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn legacy_profile_is_migrated_on_save() {
        // 老配置 + 新保存一条 → 两条都在（老的那条名字为空）
        let path = tmp_ini("migrate");
        std::fs::write(
            &path,
            "[u@h:22]\nproto=pg\nhost=h\nport=1111\nuser=u\ndbname=d\n",
        )
        .unwrap();
        assert!(save_to(&path, "u@h:22", &profile("新连接", 5432)));
        let list = list_from(&path, "u@h:22");
        assert_eq!(list.len(), 2, "{list:?}");
        assert!(list.iter().any(|p| p.name == "新连接"));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn manual_file_is_migrated_into_subgroups() {
        // 升级前手写的 ini：一个会话一份配置，直接写在会话组里
        let path = tmp_ini("manual");
        std::fs::write(
            &path,
            "[g]\nproto=pg\nhost=h\nport=1111\nuser=u\ndbname=d\n",
        )
        .unwrap();
        let p = DbProfile {
            name: "本地 PG".into(),
            proto: DbProto::Postgres,
            host: "h".into(),
            port: 2222,
            user: "u".into(),
            dbname: "d".into(),
            remember: true,
        };
        assert!(save_to(&path, "g", &p));
        // 老的那份内容不同 → 保留成一条子组；新的也是一条子组
        let list = list_from(&path, "g");
        assert_eq!(list.len(), 2, "{list:?}");
        assert!(list.iter().any(|x| x.port == 1111), "{list:?}");
        assert!(list.iter().any(|x| x.port == 2222 && x.name == "本地 PG"), "{list:?}");
        // 会话组里不再留 proto（不然同一条连接会读出两次）
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("[g]\nproto"), "{text}");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn profile_roundtrip_in_temp_ini() {
        // 直接测 KeyFile 序列化，不碰用户真实配置文件
        let kf = KeyFile::new();
        let g = group("u@h:22");
        kf.set_string(&g, "proto", "mysql");
        kf.set_string(&g, "host", "127.0.0.1");
        kf.set_string(&g, "port", "3306");
        kf.set_boolean(&g, "remember", true);
        let data = kf.to_data();
        let kf2 = KeyFile::new();
        kf2.load_from_data(&data, glib::KeyFileFlags::NONE).unwrap();
        assert_eq!(kf2.string(&g, "proto").unwrap(), "mysql");
        assert!(kf2.boolean(&g, "remember").unwrap());
    }

    #[test]
    fn vault_name_distinguishes_profiles() {
        assert_eq!(vault_name("u@h:22", "本地 PG"), "db:u@h:22/本地 PG");
        // 老版本（一个会话一份配置）的键
        assert_eq!(vault_name("u@h:22", ""), "db:u@h:22");
        assert_eq!(legacy_vault_name("u@h:22"), "db:u@h:22");
    }

    #[test]
    fn default_name_is_readable() {
        assert_eq!(
            DbProfile::default_name(DbProto::Postgres, "127.0.0.1", 5432, "postgres"),
            "pg 127.0.0.1:5432/postgres"
        );
    }

    /* ---------- 全局清单（阶段 222） ---------- */

    use std::collections::HashMap;

    /// 假凭据库：单测注入，**绝不碰用户真实凭据库**（AGENTS.md 规则 7）。
    struct FakeVault {
        /// false = 模拟「没建 / 锁着」：put/get/remove 全部失败。
        open: bool,
        map: RefCell<HashMap<String, String>>,
    }

    impl FakeVault {
        fn new(open: bool) -> Self {
            FakeVault {
                open,
                map: RefCell::new(HashMap::new()),
            }
        }
    }

    impl VaultLike for FakeVault {
        fn put(&self, name: &str, pw: &str) -> bool {
            if !self.open {
                return false;
            }
            self.map
                .borrow_mut()
                .insert(name.to_string(), pw.to_string());
            true
        }
        fn get(&self, name: &str) -> Option<Zeroizing<String>> {
            if !self.open {
                return None;
            }
            self.map
                .borrow()
                .get(name)
                .map(|s| Zeroizing::new(s.clone()))
        }
        fn remove(&self, name: &str) -> bool {
            if !self.open {
                return false;
            }
            self.map.borrow_mut().remove(name).is_some()
        }
    }

    fn entry(name: &str, port: u16) -> DbEntry {
        DbEntry {
            profile: profile(name, port),
            pw_src: PwSrc::None,
            password: None,
        }
    }

    fn pw_of(o: &Option<Zeroizing<String>>) -> Option<&str> {
        o.as_deref().map(|s| s.as_str())
    }

    #[test]
    fn global_entry_roundtrip() {
        let path = tmp_ini("g-roundtrip");
        let _ = std::fs::remove_file(&path);
        assert!(global_save_from(&path, &entry("生产库", 5432)));
        let list = global_list_from(&path);
        assert_eq!(list.len(), 1, "{list:?}");
        assert_eq!(list[0].name(), "生产库");
        assert_eq!(list[0].profile.port, 5432);
        assert_eq!(list[0].pw_src, PwSrc::None);
        assert!(!list[0].has_password());
        assert!(global_get_from(&path, "生产库").is_some());
        assert!(global_get_from(&path, "不存在").is_none());
        // 名字空的条目不落盘
        assert!(!global_save_from(&path, &entry("  ", 5432)));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn global_save_overwrites_same_name_and_remove_drops_one() {
        let path = tmp_ini("g-upsert");
        let _ = std::fs::remove_file(&path);
        assert!(global_save_from(&path, &entry("A", 5432)));
        assert!(global_save_from(&path, &entry("B", 3306)));
        assert_eq!(global_list_from(&path).len(), 2);
        // 同名 = 覆盖（不新增）
        let mut e = entry("A", 6543);
        e.profile.dbname = "other".into();
        assert!(global_save_from(&path, &e));
        let list = global_list_from(&path);
        assert_eq!(list.len(), 2, "{list:?}");
        let a = global_get_from(&path, "A").unwrap();
        assert_eq!(a.profile.port, 6543);
        assert_eq!(a.profile.dbname, "other");
        // 删除只删一条
        let v = FakeVault::new(true);
        assert!(global_remove_from(&path, "A", &v));
        let list = global_list_from(&path);
        assert_eq!(list.len(), 1, "{list:?}");
        assert_eq!(list[0].name(), "B");
        assert!(!global_remove_from(&path, "A", &v), "删过了就返回 false");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn bad_entry_is_skipped_and_plain_without_password_reads_as_none() {
        let path = tmp_ini("g-bad");
        std::fs::write(
            &path,
            "[dbs]\nmigrated=true\n\n[dbs/坏的]\nproto=pg\nhost=\nport=5432\n\n[dbs/没密码]\nproto=pg\nhost=h\nport=5432\npw_src=plain\n\n[dbs/好的]\nproto=pg\nhost=h2\nport=5432\npw_src=plain\npassword=pw\n",
        )
        .unwrap();
        let list = global_list_from(&path);
        assert_eq!(list.len(), 2, "{list:?}");
        assert!(list.iter().all(|e| e.name() != "坏的"), "{list:?}");
        // 标着明文却没读到密码 ⇒ 当没存（别让界面说「已存密码」却连不上）
        let none = global_get_from(&path, "没密码").unwrap();
        assert_eq!(none.pw_src, PwSrc::None);
        assert!(!none.has_password());
        let ok = global_get_from(&path, "好的").unwrap();
        assert_eq!(ok.pw_src, PwSrc::Plain);
        assert_eq!(pw_of(&ok.password), Some("pw"));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn unique_name_avoids_collisions() {
        let taken = vec!["db".to_string(), "db (2)".to_string()];
        assert_eq!(unique_name("db", &taken), "db (3)");
        assert_eq!(unique_name("  ", &[]), "db");
        assert_eq!(unique_name("新库", &[]), "新库");
    }

    #[test]
    fn rename_moves_plain_password_and_rejects_bad_names() {
        let path = tmp_ini("g-rename-plain");
        let _ = std::fs::remove_file(&path);
        let mut e = entry("旧名", 5432);
        e.pw_src = PwSrc::Plain;
        e.password = Some(Zeroizing::new("secret".into()));
        assert!(global_save_from(&path, &e));
        let v = FakeVault::new(true);
        assert!(global_rename_from(&path, "旧名", "新名", &v).is_ok());
        assert!(global_get_from(&path, "旧名").is_none());
        let n = global_get_from(&path, "新名").unwrap();
        assert_eq!(n.pw_src, PwSrc::Plain);
        assert_eq!(pw_of(&n.password), Some("secret"), "明文密码要跟着改名走");
        // 空名 / 同名 / 重名 ⇒ 都拒
        assert!(global_rename_from(&path, "新名", "  ", &v).is_err());
        assert!(global_rename_from(&path, "新名", "新名", &v).is_err());
        assert!(global_save_from(&path, &entry("别的", 5432)));
        assert!(global_rename_from(&path, "新名", "别的", &v).is_err());
        // 清单里没有的
        assert!(global_rename_from(&path, "压根没有", "啥", &v).is_err());
        // 被拒的改名不改盘上的东西
        assert_eq!(global_list_from(&path).len(), 2);
        assert!(global_get_from(&path, "新名").is_some());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn rename_refuses_when_vault_password_unreadable() {
        let path = tmp_ini("g-rename-vault");
        let _ = std::fs::remove_file(&path);
        let mut e = entry("旧名", 5432);
        e.pw_src = PwSrc::Vault;
        assert!(global_save_from(&path, &e));
        let before = std::fs::read(&path).unwrap();
        let locked = FakeVault::new(false);
        let r = global_rename_from(&path, "旧名", "新名", &locked);
        assert!(r.is_err(), "库锁着改不了名（否则密码会静默丢掉）");
        assert_eq!(std::fs::read(&path).unwrap(), before, "拒绝改名时一个字都不能写盘");
        assert!(global_get_from(&path, "旧名").is_some());
        // 凭据库可读 ⇒ 改名成功，密码搬过去、旧键删掉
        let open = FakeVault::new(true);
        assert!(open.put(&global_vault_name("旧名"), "pw1"));
        assert!(global_rename_from(&path, "旧名", "新名", &open).is_ok());
        assert_eq!(pw_of(&open.get(&global_vault_name("新名"))), Some("pw1"));
        assert!(open.get(&global_vault_name("旧名")).is_none());
        assert!(global_get_from(&path, "旧名").is_none());
        let _ = std::fs::remove_file(&path);
    }

    #[cfg(unix)]
    #[test]
    fn written_file_is_private() {
        use std::os::unix::fs::PermissionsExt;
        let path = tmp_ini("g-perm");
        let _ = std::fs::remove_file(&path);
        let mut e = entry("带密码", 5432);
        e.pw_src = PwSrc::Plain;
        e.password = Some(Zeroizing::new("secret".into()));
        assert!(global_save_from(&path, &e));
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "明文密码文件必须只有本人可读");
        // 老路径 remove_from 现在也走原子写（以前是裸写、不设权限）
        assert!(save_to(&path, "u@h:22", &profile("A", 5432)));
        assert!(remove_from(&path, "u@h:22", "A"));
        let mode2 = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode2, 0o600);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn legacy_write_paths_keep_global_group() {
        let path = tmp_ini("g-keep");
        let _ = std::fs::remove_file(&path);
        assert!(global_save_from(&path, &entry("生产库", 5432)));
        // 老代码「读全文件再写」⇒ 不能把 [dbs] 组弄丢
        assert!(save_to(&path, "u@h:22", &profile("A", 5432)));
        assert_eq!(global_list_from(&path).len(), 1);
        assert!(remove_from(&path, "u@h:22", "A"));
        assert_eq!(global_list_from(&path).len(), 1);
        assert_eq!(global_get_from(&path, "生产库").unwrap().profile.port, 5432);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn password_lands_in_vault_when_possible_else_plain() {
        let open = FakeVault::new(true);
        let locked = FakeVault::new(false);
        let mut e = entry("生产库", 5432);
        store_password_with(&mut e, "pw1", &open);
        assert_eq!(e.pw_src, PwSrc::Vault);
        assert!(e.password.is_none(), "进了凭据库就不能再留明文");
        assert_eq!(pw_of(&global_resolve_password_with(&e, &open)), Some("pw1"));
        // 解析**只认 pw_src**：库锁着就读不到，不跨源回退
        assert!(global_resolve_password_with(&e, &locked).is_none());

        let mut e2 = entry("明文库", 5432);
        store_password_with(&mut e2, "pw2", &locked);
        assert_eq!(e2.pw_src, PwSrc::Plain);
        assert_eq!(pw_of(&e2.password), Some("pw2"));
        assert_eq!(pw_of(&global_resolve_password_with(&e2, &locked)), Some("pw2"));

        forget_password_with(&mut e2, &locked);
        assert_eq!(e2.pw_src, PwSrc::None);
        assert!(e2.password.is_none());
        assert!(global_resolve_password_with(&e2, &open).is_none());
        // forget 会尽力删凭据库那条
        assert!(open.put(&global_vault_name("生产库"), "x"));
        forget_password_with(&mut e, &open);
        assert!(open.get(&global_vault_name("生产库")).is_none());
    }

    #[test]
    fn upgrading_to_vault_wipes_plaintext_key() {
        let path = tmp_ini("g-pw-landing");
        let _ = std::fs::remove_file(&path);
        let mut e = entry("升级", 5432);
        e.pw_src = PwSrc::Plain;
        e.password = Some(Zeroizing::new("secret".into()));
        assert!(global_save_from(&path, &e));
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("password=secret"), "{text}");
        // 改存凭据库 ⇒ ini 里的明文键必须消失
        let open = FakeVault::new(true);
        let mut e2 = e.clone();
        store_password_with(&mut e2, "secret", &open);
        assert!(global_save_from(&path, &e2));
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("secret"), "{text}");
        assert!(text.contains("pw_src=vault"), "{text}");
        // 不存密码 ⇒ pw_src / password 两个键都不留
        let mut e3 = e2.clone();
        forget_password_with(&mut e3, &open);
        assert!(global_save_from(&path, &e3));
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("pw_src"), "{text}");
        assert!(!text.contains("password"), "{text}");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn migration_imports_once_dedupes_and_keeps_old_groups() {
        let path = tmp_ini("g-migrate");
        let text = "[u@h:22]\ncount=1\n\n[u@h:22/本地 PG]\nproto=pg\nhost=127.0.0.1\nport=5432\nuser=postgres\ndbname=postgres\n\n[u@h:2222/本地 PG]\nproto=pg\nhost=127.0.0.1\nport=5432\nuser=postgres\ndbname=postgres\n\n[u@h:3333/别的]\nproto=pg\nhost=10.0.0.9\nport=5432\nuser=postgres\ndbname=postgres\n\n[u@h:4444/坏的]\nproto=pg\nhost=\nport=5432\n\n[老格式]\nproto=mysql\nhost=127.0.0.1\nport=3306\nuser=root\ndbname=demo\n";
        std::fs::write(&path, text).unwrap();
        let v = FakeVault::new(true);
        assert!(migrate_sessions_to_global_from(&path, &v));
        let list = global_list_from(&path);
        // 同一台库在两个会话键下存过 ⇒ 只进一条；host 空的跳过
        assert_eq!(list.len(), 3, "{list:?}");
        assert!(list.iter().any(|e| e.name() == "本地 PG"), "{list:?}");
        assert!(list.iter().any(|e| e.name() == "别的"), "{list:?}");
        assert!(
            list.iter()
                .any(|e| e.name() == "mysql 127.0.0.1:3306/demo"),
            "{list:?}"
        );
        // 老会话组一条不少（侧栏树照旧能用）
        assert_eq!(list_from(&path, "u@h:22").len(), 1);
        assert_eq!(list_from(&path, "u@h:2222").len(), 1);
        assert_eq!(list_from(&path, "u@h:3333").len(), 1);
        assert_eq!(list_from(&path, "老格式").len(), 1);
        // 二次调用不写盘
        let before = std::fs::read(&path).unwrap();
        assert!(!migrate_sessions_to_global_from(&path, &v));
        assert_eq!(std::fs::read(&path).unwrap(), before);
        // 删掉导入的条目再跑 ⇒ 不会复活
        assert!(global_remove_from(&path, "别的", &v));
        assert!(!migrate_sessions_to_global_from(&path, &v));
        assert!(global_get_from(&path, "别的").is_none());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn migration_moves_password_only_when_vault_readable() {
        let text = "[u@h:22/本地 PG]\nproto=pg\nhost=127.0.0.1\nport=5432\nuser=postgres\ndbname=postgres\n\n[u@h:33/别的]\nproto=pg\nhost=10.0.0.9\nport=5432\nuser=postgres\ndbname=postgres\n";
        let path = tmp_ini("g-migrate-pw");
        std::fs::write(&path, text).unwrap();
        let open = FakeVault::new(true);
        assert!(open.put(&vault_name("u@h:22", "本地 PG"), "pw1"));
        assert!(migrate_sessions_to_global_from(&path, &open));
        let e = global_get_from(&path, "本地 PG").unwrap();
        assert_eq!(e.pw_src, PwSrc::Vault);
        assert_eq!(pw_of(&open.get(&global_vault_name("本地 PG"))), Some("pw1"));
        // 库里没有的那条 ⇒ 没密码（列表里显示「未存密码」）
        assert_eq!(global_get_from(&path, "别的").unwrap().pw_src, PwSrc::None);

        // 库锁着 ⇒ 密码搬不过来，但连接配置照样导入
        let path2 = tmp_ini("g-migrate-pw-locked");
        std::fs::write(&path2, text).unwrap();
        let locked = FakeVault::new(false);
        assert!(migrate_sessions_to_global_from(&path2, &locked));
        assert_eq!(global_get_from(&path2, "本地 PG").unwrap().pw_src, PwSrc::None);
        assert_eq!(global_list_from(&path2).len(), 2);
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(&path2);
    }

    #[test]
    fn change_hook_fires_and_dies_with_alive() {
        let hits = Rc::new(Cell::new(0));
        let hits2 = Rc::clone(&hits);
        let alive = add_change_hook(move |_alive| hits2.set(hits2.get() + 1));
        notify_changed();
        assert_eq!(hits.get(), 1);
        // 窗口关掉 ⇒ 置否 ⇒ 等于自己注销
        alive.set(false);
        notify_changed();
        assert_eq!(hits.get(), 1, "注销后不该再收到通知");
    }
}
