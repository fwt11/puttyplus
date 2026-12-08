//! 代理清单（阶段 219）：**可复用的代理服务器清单**，连接只**引用**它。
//!
//! ## 为什么把代理从「每条连接一份」抽出来
//!
//! 代理是**服务器之外的基础设施**：公司代理、机房代理、跳板代理……
//! 同一台代理会被很多条连接复用 ⇒ 把它塞在连接条目里，等于让人把同一组
//! 主机 / 端口 / 账号密码**抄 N 遍**，抄错一处还只有那一条连接出问题。
//!
//! ⇒ 现在：**代理清单**是独立的一份（名字 ＋ 内容），连接条目只存
//! **一个名字**。代理改一次，所有引用它的连接一起变。
//!
//! ## 存储
//!
//! `connections.ini` 里另开一段 `[proxies]`：键 = 代理名，值 = 一条紧凑记录
//! `类型|主机|端口|账号|密码`（字段里的 `|` `\` 换行做转义 ⇒ 密码里
//! 带分隔符也不会把记录拆坏）。
//!
//! 连接条目那边**只存一把键** `proxy=名字` ⇒ 代理清单改了不用动连接。
//!
//! ## 名字 vs 内容
//!
//! 连接引用的是**名字**，但连接中枢的复用键（`hub::ServerKey.proxy`）用
//! **内容标签**（`ProxySpec::tag()`，含密码指纹）⇒
//! - 代理**改名** ⇒ 连接引用跟着改（不改也没关系：内容没变 ⇒ 标签没变 ⇒
//!   已建的连接照样复用）；
//! - 代理**内容**改了（换了主机/端口/密码）⇒ 标签变了 ⇒ 不会拿旧连接去用
//!   新代理。
//!
//! ## 旧格式的一次性迁移
//!
//! 阶段 218 发出去的 v0.9.11 是「每条连接一份」（连接条目组里有
//! `proxy_type` / `proxy_host` / `proxy_port` / `proxy_user` / `proxy_pass`）。
//! ⇒ [migrate_inline_to_list] 把它们**自动**收进清单、连接改成引用
//! ⇒ 用户已经配好的代理**不会丢**。迁移是**幂等**的（老键没了就没事了）。

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gtk::glib;
use gtk::prelude::*;
use zeroize::Zeroizing;

use crate::backend::proxy::{ProxyKind, ProxySpec};
use crate::i18n::tr;
use crate::trf;

/// 代理清单在 ini 里的**段名**。
pub const PROXY_GROUP: &str = "proxies";

/// 清单项：**名字** ＋ **内容**。
///
/// ⚠️ 名字是**引用**用的（连接条目存它）⇒ 必须唯一。
#[derive(Debug, Clone, PartialEq)]
pub struct ProxyEntry {
    pub name: String,
    pub spec: ProxySpec,
}

/* ---------------- 配置文件路径 ---------------- */

/// 连接配置文件（`connections.ini`）的路径。
///
/// ⚠️ **唯一一份**：connmgr 也用它（那边委托过来）⇒ 别在两处各写一遍
/// ——写两遍就会有一处忘了读环境变量覆盖。
pub fn ini_path() -> PathBuf {
    // 环境变量可覆盖：测试与调试时想看/改别的文件，不必动真实配置。
    if let Some(p) = std::env::var_os("PUTTYPLUS_CONN_INI") {
        if !p.is_empty() {
            return PathBuf::from(p);
        }
    }
    glib::user_config_dir().join("puttyplus").join("connections.ini")
}

fn kf_load(path: &Path) -> glib::KeyFile {
    let kf = glib::KeyFile::new();
    let _ = kf.load_from_file(path, glib::KeyFileFlags::NONE);
    kf
}

/// 存盘（**600 权限**：里面有代理密码）。
fn kf_save(kf: &glib::KeyFile, path: &Path) -> bool {
    if let Some(dir) = path.parent() {
        if !dir.as_os_str().is_empty() {
            if std::fs::create_dir_all(dir).is_err() {
                return false;
            }
            let _ = crate::platform::perm::set_private_dir(dir);
        }
    }
    let data = kf.to_data();
    let ok = std::fs::write(path, data.as_bytes()).is_ok();
    if ok {
        // 可能存有明文密码
        let _ = crate::platform::perm::set_private_file(path);
    }
    ok
}

/* ---------------- 清单的读写 ---------------- */

/// 全部代理清单项（按名字排序 ⇒ 界面上顺序稳定）。
pub fn load() -> Vec<ProxyEntry> {
    load_from(&ini_path())
}

/// 同 [load]，但路径可注入（测试用）。
pub fn load_from(path: &Path) -> Vec<ProxyEntry> {
    let kf = kf_load(path);
    let mut out = Vec::new();
    if !kf.has_group(PROXY_GROUP) {
        return out;
    }
    // ⚠️ `KeyFile::keys` 在组不存在时是 **Err**（不是空列表）⇒ 得先
    // `has_group` 挡一道，再 unwrap_or_else 兜底。
    let Ok(mut keys) = kf.keys(PROXY_GROUP) else {
        return out;
    };
    keys.sort();
    for k in keys {
        let name = k.to_string();
        let Ok(raw) = kf.string(PROXY_GROUP, &name) else {
            continue;
        };
        // 记录坏了（手改 ini 改坏了）⇒ 跳过这一条，不让整个清单都读不出来
        let Some(spec) = decode_record(&raw) else {
            continue;
        };
        out.push(ProxyEntry { name, spec });
    }
    out
}

/// 按名字找一条（连接条目解析引用时用）。
pub fn find(name: &str) -> Option<ProxySpec> {
    find_in(&ini_path(), name)
}

/// 同 [find]，但路径可注入。
pub fn find_in(path: &Path, name: &str) -> Option<ProxySpec> {
    let kf = kf_load(path);
    let raw = kf.string(PROXY_GROUP, name).ok()?;
    decode_record(&raw)
}

/// 新增或更新一条（**同名即覆盖** ⇒ 改名用它）。
pub fn save(entry: &ProxyEntry) -> bool {
    save_to(&ini_path(), entry)
}

/// 同 [save]，但路径可注入。
pub fn save_to(path: &Path, entry: &ProxyEntry) -> bool {
    if entry.name.trim().is_empty() {
        return false;
    }
    let kf = kf_load(path);
    kf.set_string(PROXY_GROUP, &entry.name, &encode_record(&entry.spec));
    let ok = kf_save(&kf, path);
    if ok {
        notify_changed();
    }
    ok
}

/// 删一条。
///
/// ⚠️ **还在被引用的连接会把引用一起清掉**（否则它们指向一个不存在的
/// 代理 ⇒ 连不上，而且用户看不出为什么）。
pub fn delete(name: &str) -> bool {
    delete_from(&ini_path(), name)
}

/// 同 [delete]，但路径可注入。
pub fn delete_from(path: &Path, name: &str) -> bool {
    let kf = kf_load(path);
    if !kf.has_key(PROXY_GROUP, name).unwrap_or(false) {
        return false;
    }
    let _ = kf.remove_key(PROXY_GROUP, name);
    let mut touched = false;
    for g in kf.groups() {
        let g = g.to_string();
        if g == PROXY_GROUP {
            continue;
        }
        if kf.string(&g, "proxy").ok().as_deref() == Some(name) {
            let _ = kf.remove_key(&g, "proxy");
            touched = true;
        }
    }
    let ok = kf_save(&kf, path);
    if ok {
        notify_changed();
    }
    ok
}

/// 改名（**连接里的引用跟着改**）。
pub fn rename(old: &str, new: &str) -> bool {
    rename_in(&ini_path(), old, new)
}

/// 同 [rename]，但路径可注入。
pub fn rename_in(path: &Path, old: &str, new: &str) -> bool {
    let new = new.trim();
    if new.is_empty() || new == old {
        return false;
    }
    let Some(spec) = find_in(path, old) else {
        return false;
    };
    if find_in(path, new).is_some() {
        return false; // 重名 ⇒ 拒绝（覆盖别人会静默丢配置）
    }
    let kf = kf_load(path);
    let _ = kf.remove_key(PROXY_GROUP, old);
    kf.set_string(PROXY_GROUP, new, &encode_record(&spec));
    for g in kf.groups() {
        let g = g.to_string();
        if g == PROXY_GROUP {
            continue;
        }
        if kf.string(&g, "proxy").ok().as_deref() == Some(old) {
            kf.set_string(&g, "proxy", new);
        }
    }
    let ok = kf_save(&kf, path);
    if ok {
        notify_changed();
    }
    ok
}

/// **有几条连接在引用这个代理**（删除前告诉用户影响面）。
pub fn ref_count(path: &Path, name: &str) -> usize {
    let kf = kf_load(path);
    let mut n = 0;
    for g in kf.groups() {
        let g = g.to_string();
        if g == PROXY_GROUP {
            continue;
        }
        if kf.string(&g, "proxy").ok().as_deref() == Some(name) {
            n += 1;
        }
    }
    n
}

/* ---------------- 名字 ---------------- */

/// **建议的名字**（`host:port`；没有主机就用类型名）。
pub fn suggest_name(spec: &ProxySpec) -> String {
    let host = spec.host.trim();
    if host.is_empty() {
        return spec.kind.label().to_string();
    }
    format!("{}:{}", host, spec.port)
}

/// **不重名的名字**（重了就在后面加序号）。
pub fn unique_name(base: &str, taken: &[String]) -> String {
    let base = base.trim();
    let base = if base.is_empty() { "proxy" } else { base };
    if !taken.iter().any(|t| t == base) {
        return base.to_string();
    }
    for i in 2..1000 {
        let cand = format!("{} ({})", base, i);
        if !taken.iter().any(|t| *t == cand) {
            return cand;
        }
    }
    format!("{} ({})", base, taken.len() + 1)
}

/* ---------------- 记录的编码 / 解码 ---------------- */

/// **一条代理的紧凑记录**：`类型|主机|端口|账号|密码`。
pub fn encode_record(spec: &ProxySpec) -> String {
    format!(
        "{}|{}|{}|{}|{}",
        spec.kind.as_str(),
        encode_field(spec.host.trim()),
        spec.port,
        encode_field(&spec.user),
        spec.password
            .as_ref()
            .map(|p| encode_field(p.as_str()))
            .unwrap_or_default()
    )
}

/// 解一条记录（**坏了就返回 None** ⇒ 那一行被跳过，不影响别的）。
pub fn decode_record(s: &str) -> Option<ProxySpec> {
    let f = split_fields(s);
    if f.len() != 5 {
        return None;
    }
    let kind = ProxyKind::parse(f[0].trim())?;
    if kind == ProxyKind::None {
        return None;
    }
    let host = decode_field(&f[1]).trim().to_string();
    if host.is_empty() {
        return None;
    }
    let port = f[2]
        .trim()
        .parse::<u16>()
        .ok()
        .filter(|p| *p > 0)
        .unwrap_or_else(|| kind.default_port());
    let user = decode_field(&f[3]);
    let pw = decode_field(&f[4]);
    Some(ProxySpec {
        kind,
        host,
        port,
        user,
        password: if pw.is_empty() {
            None
        } else {
            Some(Zeroizing::new(pw))
        },
    })
}

/// 字段转义（`\` → `\\`，`|` → `\|`，换行 → `\n`）。
fn encode_field(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '|' => out.push_str("\\|"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            _ => out.push(c),
        }
    }
    out
}

/// 字段反转义（**未知转义原样保留** ⇒ 手改 ini 也不会吞字符）。
fn decode_field(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('\\') => out.push('\\'),
            Some('|') => out.push('|'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

/// **按未转义的分隔符切字段**（先切后解码 ⇒ 转义过的 `\|` 不会被切开）。
fn split_fields(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        match c {
            '\\' => {
                cur.push('\\');
                if let Some(n) = it.next() {
                    cur.push(n);
                }
            }
            '|' => out.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    out.push(cur);
    out
}

/* ---------------- 老格式（每条连接一份）的读取与迁移 ---------------- */

/// **读老格式的代理设置**（连接条目组里的 `proxy_type` 等那几把键）。
pub fn read_inline(kf: &glib::KeyFile, group: &str) -> Option<ProxySpec> {
    let kind = ProxyKind::parse(kf.string(group, "proxy_type").ok()?.trim())?;
    if kind == ProxyKind::None {
        return None;
    }
    let host = kf.string(group, "proxy_host").ok()?.trim().to_string();
    if host.is_empty() {
        return None;
    }
    let port = kf
        .uint64(group, "proxy_port")
        .ok()
        .map(|v| v.clamp(1, 65535) as u16)
        .unwrap_or_else(|| kind.default_port());
    let user = kf
        .string(group, "proxy_user")
        .ok()
        .unwrap_or_default()
        .trim()
        .to_string();
    let password = kf
        .string(group, "proxy_pass")
        .ok()
        .map(|s| s.to_string())
        .filter(|s| !s.is_empty())
        .map(Zeroizing::new);
    Some(ProxySpec {
        kind,
        host,
        port,
        user,
        password,
    })
}

/// **把「每条连接一份」的老设置迁进清单**（阶段 219 的一次性迁移）。
///
/// ⇒ 每个老代理变成清单里的一条（名字按 `host:port` 起，重了加序号），
/// 连接条目改成只存 `proxy=名字`。
/// ⇒ **幂等**：老键没了就没事了 ⇒ 每次启动都可以放心调一次。
///
/// 返回值 = 有没有真的改过（没改过就不写盘 ⇒ 不动用户文件的时间戳）。
pub fn migrate_inline_to_list(path: &Path) -> bool {
    let kf = kf_load(path);
    // 1) 找出所有还带老键的组
    let mut plans: Vec<(String, ProxySpec)> = Vec::new();
    for g in kf.groups() {
        let g = g.to_string();
        if g == PROXY_GROUP {
            continue;
        }
        if !kf.has_key(&g, "proxy_type").unwrap_or(false) {
            continue;
        }
        let Some(spec) = read_inline(&kf, &g) else {
            continue;
        };
        plans.push((g, spec));
    }
    if plans.is_empty() {
        return false;
    }
    // 2) 起不重名的名字
    let mut taken: Vec<String> = load_from(path).iter().map(|e| e.name.clone()).collect();
    let mut named: Vec<(String, String, ProxySpec)> = Vec::new();
    for (group, spec) in plans {
        let name = unique_name(&suggest_name(&spec), &taken);
        taken.push(name.clone());
        named.push((group, name, spec));
    }
    // 3) 写清单 + 改连接
    for (group, name, spec) in &named {
        kf.set_string(PROXY_GROUP, name, &encode_record(spec));
        for k in ["proxy_type", "proxy_host", "proxy_port", "proxy_user", "proxy_pass"] {
            let _ = kf.remove_key(group, k);
        }
        kf.set_string(group, "proxy", name);
    }
    let ok = kf_save(&kf, path);
    if ok {
        notify_changed();
    }
    ok
}

/* ---------------- 变更通知（界面刷新用） ---------------- */

/// 代理清单变了要刷新的回调。
struct ChangeHook {
    /// 回调还活着吗？死了就摘掉（别让列表越积越长）。
    ///
    /// ⚠️ 用 `Rc<Cell<bool>>`（不是 `Cell<bool>`）：回调**自己**也要能
    ///    注销自己（页面对话框关掉了 ⇒ 那个下拉框没了 ⇒ 没必要再刷它）
    ///    ⇒ 需要一份能带进闭包里的句柄。
    alive: Rc<Cell<bool>>,
    f: Rc<dyn Fn(Rc<Cell<bool>>)>,
}

thread_local! {
    /// 代理清单变了要刷新界面的回调。
    static CHANGE_HOOKS: RefCell<Vec<ChangeHook>> = const { RefCell::new(Vec::new()) };
}

/// 注册「代理清单变了」的回调。
///
/// ⚠️ 回调**自带自己的存活句柄**（参数 `alive`）：页面对话框关掉了 ⇒
///    那个下拉框没了 ⇒ 回调把 `alive` 置否就等于**自己注销**
///    （否则每次打开连接编辑器都多挂一个回调，越积越多）。
pub fn add_change_hook(f: impl Fn(Rc<Cell<bool>>) + 'static) -> Rc<Cell<bool>> {
    let alive = Rc::new(Cell::new(true));
    let alive_for_hook = Rc::clone(&alive);
    CHANGE_HOOKS.with(|h| {
        h.borrow_mut().push(ChangeHook {
            alive: alive_for_hook,
            f: Rc::new(f),
        })
    });
    alive
}

/// 通知所有订阅者（清单增删改之后调）。
///
/// ⚠️ 先把回调**取出来**再调（不在借用里调）：回调里可能又去改代理
///    （比如保存 ⇒ 再次通知）⇒ 在借用里调就是二次借用 → panic。
pub fn notify_changed() {
    let hooks: Vec<(Rc<Cell<bool>>, Rc<dyn Fn(Rc<Cell<bool>>)>)> = CHANGE_HOOKS.with(|h| {
        let mut v = h.borrow_mut();
        v.retain(|x| x.alive.get());
        v.iter().map(|x| (Rc::clone(&x.alive), Rc::clone(&x.f))).collect()
    });
    for (alive, hk) in hooks {
        hk(alive);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 记录往返：域名目标 + 账号 + 密码。
    #[test]
    fn 记录能往返() {
        let spec = ProxySpec {
            kind: ProxyKind::Socks5,
            host: "proxy.corp".into(),
            port: 1080,
            user: "ops".into(),
            password: Some(Zeroizing::new("s3cret".into())),
        };
        let rec = encode_record(&spec);
        let back = decode_record(&rec).expect("记录应当能解开");
        assert_eq!(back.kind, ProxyKind::Socks5);
        assert_eq!(back.host, "proxy.corp");
        assert_eq!(back.port, 1080);
        assert_eq!(back.user, "ops");
        assert_eq!(back.password.as_ref().unwrap().as_str(), "s3cret");
    }

    /// 密码里带分隔符 / 反斜杠 / 换行 ⇒ 记录不能被拆坏。
    #[test]
    fn 分隔符在密码里也安全() {
        let spec = ProxySpec {
            kind: ProxyKind::Http,
            host: "1.2.3.4".into(),
            port: 8080,
            user: "a|b".into(),
            password: Some(Zeroizing::new("p|w\\x\ny".into())),
        };
        let rec = encode_record(&spec);
        let back = decode_record(&rec).expect("记录应当能解开");
        assert_eq!(back.user, "a|b");
        assert_eq!(back.password.as_ref().unwrap().as_str(), "p|w\\x\ny");
    }

    /// 坏记录 ⇒ 解不开（**跳过这一条**，不让整个清单报废）。
    #[test]
    fn 坏记录解不开() {
        assert!(decode_record("").is_none());
        assert!(decode_record("socks5|host").is_none());
        assert!(decode_record("none|h|1|u|p").is_none());
        assert!(decode_record("socks5||1080|u|p").is_none());
        assert!(decode_record("socks5|h|1080|u|p|多").is_none());
    }

    /// 端口缺失 / 非法 ⇒ 用该类型的默认端口。
    #[test]
    fn 端口缺失用默认值() {
        let s = decode_record("socks5|proxy.corp|0||").expect("应当能解开");
        assert_eq!(s.port, 1080);
        let h = decode_record("http|proxy.corp|abc||").expect("应当能解开");
        assert_eq!(h.port, 8080);
    }

    /// 名字重了 ⇒ 加序号。
    #[test]
    fn 名字重了加序号() {
        let taken = vec!["1.1.1.1:1080".to_string()];
        assert_eq!(unique_name("1.1.1.1:1080", &taken), "1.1.1.1:1080 (2)");
        assert_eq!(
            unique_name("2.2.2.2:1080", &taken),
            "2.2.2.2:1080",
            "没重名就原样"
        );
    }

    /// 清单落盘往返 ＋ 删除时把引用清掉。
    #[test]
    fn 清单落盘与删除() {
        let path = std::env::temp_dir().join(format!("pp_proxies_{}.ini", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let entry = ProxyEntry {
            name: "公司代理".into(),
            spec: ProxySpec {
                kind: ProxyKind::Socks5,
                host: "proxy.corp".into(),
                port: 1080,
                user: "ops".into(),
                password: Some(Zeroizing::new("pw".into())),
            },
        };
        assert!(save_to(&path, &entry));
        let list = load_from(&path);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "公司代理");
        assert_eq!(list[0].spec.host, "proxy.corp");
        assert!(find_in(&path, "公司代理").is_some());

        // 别处引用了它 ⇒ 删除要把引用清掉
        let kf = kf_load(&path);
        kf.set_string("conn1", "proxy", "公司代理");
        assert!(kf_save(&kf, &path));
        assert_eq!(ref_count(&path, "公司代理"), 1);
        assert!(delete_from(&path, "公司代理"));
        assert!(load_from(&path).is_empty());
        let kf2 = kf_load(&path);
        assert_eq!(kf2.string("conn1", "proxy").ok().as_deref(), None);
        let _ = std::fs::remove_file(&path);
    }

    /// 改名 ⇒ 连接里的引用跟着改。
    #[test]
    fn 改名带着引用一起改() {
        let path = std::env::temp_dir().join(format!("pp_proxies_rename_{}.ini", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let entry = ProxyEntry {
            name: "旧名".into(),
            spec: ProxySpec {
                kind: ProxyKind::Socks5,
                host: "proxy.corp".into(),
                port: 1080,
                user: String::new(),
                password: None,
            },
        };
        assert!(save_to(&path, &entry));
        let kf = kf_load(&path);
        kf.set_string("conn1", "proxy", "旧名");
        assert!(kf_save(&kf, &path));
        assert!(rename_in(&path, "旧名", "新名"));
        assert!(find_in(&path, "新名").is_some());
        let kf2 = kf_load(&path);
        assert_eq!(kf2.string("conn1", "proxy").ok().as_deref(), Some("新名"));
        let _ = std::fs::remove_file(&path);
    }

    /// 改名**之后**再存新内容 ⇒ **只剩新名字**（代理管理器的「修改」流程
    /// 依赖这个语义）。
    ///
    /// ⚠️ 这个语义曾经被搞坏过：改名的回调里把名字又改回了**旧名** ⇒
    ///    旧名被重新存了一份 ⇒ **① 用户改的内容没生效**（连接引用的新名
    ///    还是旧内容）＋ **② 多出一条重复的代理**。
    #[test]
    fn 改名后存新内容只剩新名字() {
        let path = std::env::temp_dir().join(format!("pp_proxies_ren2_{}.ini", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let entry = ProxyEntry {
            name: "旧名".into(),
            spec: ProxySpec {
                kind: ProxyKind::Socks5,
                host: "proxy.corp".into(),
                port: 1080,
                user: String::new(),
                password: None,
            },
        };
        assert!(save_to(&path, &entry));
        // 改名
        assert!(rename_in(&path, "旧名", "新名"));
        // 改名后把内容改了，**存回新名字**（管理器就是这么做的）
        let mut spec = find_in(&path, "新名").expect("改名后应当能按新名字找到");
        spec.host = "10.0.0.9".into();
        assert!(save_to(
            &path,
            &ProxyEntry {
                name: "新名".into(),
                spec,
            }
        ));
        // ⇒ 只剩一条，名字是新的，内容是改过的
        let list = load_from(&path);
        assert_eq!(list.len(), 1, "不该多出重复条目：{list:?}");
        assert_eq!(list[0].name, "新名");
        assert_eq!(list[0].spec.host, "10.0.0.9", "改名后保存的内容要生效");
        let _ = std::fs::remove_file(&path);
    }

    /// **老格式迁移**：连接里的老键 ⇒ 清单条目 ＋ 连接改成引用。
    #[test]
    fn 老格式能迁进清单() {
        let path = std::env::temp_dir().join(format!("pp_proxies_mig_{}.ini", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let kf = kf_load(&path);
        kf.set_string("conn1", "host", "10.0.0.1");
        kf.set_string("conn1", "proxy_type", "socks5");
        kf.set_string("conn1", "proxy_host", "proxy.corp");
        kf.set_string("conn1", "proxy_port", "1080");
        kf.set_string("conn1", "proxy_user", "ops");
        kf.set_string("conn1", "proxy_pass", "s3cret");
        assert!(kf_save(&kf, &path));

        assert!(migrate_inline_to_list(&path), "应当迁移过一次");
        let list = load_from(&path);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].spec.host, "proxy.corp");
        assert_eq!(list[0].spec.password.as_ref().unwrap().as_str(), "s3cret");
        let kf2 = kf_load(&path);
        assert_eq!(kf2.string("conn1", "proxy").ok().as_deref(), Some("proxy.corp:1080"));
        assert_eq!(kf2.string("conn1", "proxy_type").ok().as_deref(), None);

        // 幂等：再跑一次没事
        assert!(!migrate_inline_to_list(&path), "第二次应当是空操作");
        assert_eq!(load_from(&path).len(), 1);
        let _ = std::fs::remove_file(&path);
    }
}
