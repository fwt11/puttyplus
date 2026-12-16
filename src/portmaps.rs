//! 端口映射的**全局清单**（阶段 237）。
//!
//! ## 为什么端口映射要独立成一个清单
//!
//! 代理清单（阶段 219）与数据库清单（阶段 222）都已经是**全局一份**的：
//! 同一台代理 / 同一条数据库连接会被很多条连接复用 ⇒ 塞在连接条目里，
//! 等于让人把同一组主机 / 端口 / 账号密码**抄 N 遍**，改一次也要改 N 处。
//!
//! 端口映射是同一情形：堡垒机 / 跳板机上那套「本地 8080 → 内网 80」的
//! 映射，**每台服务器都要用** ⇒ 以前只能一条条手抄（规则存在每条连接
//! 自己的 `inprocess_forwardings` 键里，换台机器就带不过去）。
//!
//! ⇒ 现在：**端口映射清单**是独立的一份（名字 ＋ 规则），任何会话都能取用。
//!
//! ## 存储
//!
//! `connections.ini` 的 `[portmaps]` 段（跟代理清单同文件）：
//! - **键 = 清单项名字**（引用用的主键，必须唯一）；
//! - **值 = 内部形规则串**（`L:[监听地址:]监听端口:目标主机:目标端口` …）。
//!
//! ⚠️ **值为什么就是内部形**：这份串**同时**是三处要用的同一形状 ——
//! ① 进程内 worker 加规则（`WorkerCmd::ForwardAdd{spec}` → `forward::parse_rules`）；
//! ② 连接配置的 `inprocess_forwardings` 键（`forward::to_storage_value`）；
//! ③ 清单项自己的显示与校验（`FwdRule::to_local/to_remote/to_socks`）。
//! ⇒ **不新造格式**、不引入第二套解析器。
//!
//! ⚠️ 清单里**只有进程内**的规则（跑在应用自己那条 SSH 连接上）：终端
//!    承接的那套（交给 spawn 的 ssh -L/-R/-D）生效路径完全不同，混进来
//!    又会变成「两套机制长得一模一样、分不清哪条走哪套」
//!    （`src/fwdtable.rs` 的设计说明）。

use std::path::{Path, PathBuf};

use crate::backend::forward::{self, FwdRule};
use crate::i18n::tr;

/// 端口映射清单在 ini 里的**段名**。
pub const PORTMAP_GROUP: &str = "portmaps";

/// 清单项：**名字** ＋ **规则**。
///
/// ⚠️ 名字是**引用**用的（用户挑一条来落地）⇒ 必须唯一。
#[derive(Debug, Clone, PartialEq)]
pub struct PortMapEntry {
    pub name: String,
    pub rule: FwdRule,
}

impl PortMapEntry {
    pub fn new(name: &str, rule: FwdRule) -> Self {
        Self {
            name: name.trim().to_string(),
            rule,
        }
    }

    /// 带类型前缀的规格体（进程内 worker 与连接配置都要它）。
    pub fn spec(&self) -> String {
        format!("{}:{}", self.rule.kind, self.rule.spec)
    }

    /// 类型中文名（列表里那一列）——**复用规则自己的**（forward.rs 里已翻译过）。
    pub fn kind_name(&self) -> &'static str {
        self.rule.kind_name()
    }

    /// 「监听」那一列（`addr:port` 或 `port`）。
    pub fn listen(&self) -> String {
        crate::fwdtable::split_spec(self.rule.kind, &self.rule.spec).0
    }

    /// 「目标」那一列（`host:port`；动态 / SOCKS 没有目标，空）。
    pub fn target(&self) -> String {
        crate::fwdtable::split_spec(self.rule.kind, &self.rule.spec).1
    }

    /// 这一条能不能落成一条合法规则。
    pub fn is_valid(&self) -> bool {
        self.validate().is_ok()
    }

    /// 校验（名字 + 规则）。`Err` 的内容是**给用户看的原因**。
    pub fn validate(&self) -> Result<(), String> {
        if !name_is_valid(&self.name) {
            return Err(tr("清单项名字不合法（不能为空，也不能含「=」）。").to_string());
        }
        let r = &self.rule;
        match r.kind {
            'L' => r.to_local().map(|_| ()),
            'R' => r.to_remote().map(|_| ()),
            'D' => r.to_socks().map(|_| ()),
            _ => Err(tr("未知的转发类型。").to_string()),
        }
    }
}

/// 名字能不能当 ini 的键（glib KeyFile 的键不许含 `=` 或控制字符）。
pub fn name_is_valid(name: &str) -> bool {
    let n = name.trim();
    if n.is_empty() {
        return false;
    }
    !n.chars().any(|c| c == '=' || c.is_control())
}

/* ---------------- 清单的读写 ---------------- */

/// 连接配置文件（`connections.ini`）的路径。
///
/// ⚠️ **唯一一份**：connmgr 与代理清单都用它 ⇒ 别在两处各写一遍
///    （写两遍就会有一处忘了读环境变量覆盖）。
pub fn ini_path() -> PathBuf {
    crate::proxies::ini_path()
}

/// 全部清单项（按名字排序 ⇒ 界面上顺序稳定）。
pub fn load() -> Vec<PortMapEntry> {
    load_from(&ini_path())
}

/// 同 [load]，但路径可注入（测试用——别去动用户真实的配置）。
pub fn load_from(path: &Path) -> Vec<PortMapEntry> {
    let kf = crate::connmgr::ini_load_from(path);
    let mut out = Vec::new();
    if !kf.has_group(PORTMAP_GROUP) {
        return out;
    }
    // ⚠️ `KeyFile::keys` 在组不存在时是 **Err**（不是空列表）⇒ 先
    // `has_group` 挡一道，再 unwrap_or_else 兜底。
    let Ok(mut keys) = kf.keys(PORTMAP_GROUP) else {
        return out;
    };
    keys.sort();
    for k in keys {
        let name = k.to_string();
        let Ok(raw) = kf.string(PORTMAP_GROUP, &name) else {
            continue;
        };
        // 记录坏了（手改 ini 改坏了）⇒ 跳过这一条，不让整个清单都读不出来
        let Some(rule) = first_rule(&raw) else {
            continue;
        };
        out.push(PortMapEntry { name, rule });
    }
    out
}

/// 一条记录 ⇒ 规则（取第一条**启用**的；`!` 前缀的停用规则不算）。
fn first_rule(value: &str) -> Option<FwdRule> {
    forward::parse_rules(value).into_iter().find(|r| r.enabled)
}

/// 按名字找一条。
pub fn find(name: &str) -> Option<PortMapEntry> {
    find_in(&ini_path(), name)
}

/// 同 [find]，但路径可注入。
pub fn find_in(path: &Path, name: &str) -> Option<PortMapEntry> {
    let kf = crate::connmgr::ini_load_from(path);
    let raw = kf.string(PORTMAP_GROUP, name).ok()?;
    let rule = first_rule(&raw)?;
    Some(PortMapEntry {
        name: name.to_string(),
        rule,
    })
}

/// 新增或更新一条（**同名即覆盖** ⇒ 「修改」用它）。
pub fn save(entry: &PortMapEntry) -> bool {
    save_to(&ini_path(), entry)
}

/// 同 [save]，但路径可注入。
pub fn save_to(path: &Path, entry: &PortMapEntry) -> bool {
    if !entry.is_valid() {
        return false;
    }
    let mut kf = crate::connmgr::ini_load_from(path);
    kf.set_string(PORTMAP_GROUP, &entry.name, &entry.spec());
    crate::connmgr::ini_save_to(&kf, path)
}

/// 删一条。
pub fn delete(name: &str) -> bool {
    delete_from(&ini_path(), name)
}

/// 同 [delete]，但路径可注入。
pub fn delete_from(path: &Path, name: &str) -> bool {
    let mut kf = crate::connmgr::ini_load_from(path);
    if !kf.has_key(PORTMAP_GROUP, name).unwrap_or(false) {
        return false;
    }
    if kf.remove_key(PORTMAP_GROUP, name).is_err() {
        return false;
    }
    crate::connmgr::ini_save_to(&kf, path)
}

/// 改名。
///
/// ⚠️ **新名字已经被别的条目占了 ⇒ 拒绝**（不许悄悄覆盖别人那条）。
pub fn rename(old: &str, new: &str) -> bool {
    rename_in(&ini_path(), old, new)
}

/// 同 [rename]，但路径可注入。
pub fn rename_in(path: &Path, old: &str, new: &str) -> bool {
    if old == new {
        return true;
    }
    if !name_is_valid(new) {
        return false;
    }
    let mut kf = crate::connmgr::ini_load_from(path);
    let Ok(raw) = kf.string(PORTMAP_GROUP, old) else {
        return false;
    };
    if kf.has_key(PORTMAP_GROUP, new).unwrap_or(false) {
        return false;
    }
    let _ = kf.remove_key(PORTMAP_GROUP, old);
    kf.set_string(PORTMAP_GROUP, new, &raw);
    crate::connmgr::ini_save_to(&kf, path)
}

/// **建议的名字**（`监听端口→目标`；动态就是 `SOCKS 端口`）。
pub fn suggest_name(rule: &FwdRule) -> String {
    match rule.kind {
        'L' => rule
            .to_local()
            .map(|l| format!("{}→{}:{}", l.listen_port, l.target_host, l.target_port))
            .unwrap_or_else(|_| rule.spec.clone()),
        'R' => rule
            .to_remote()
            .map(|r| format!("{}→{}:{}", r.bind_port, r.target_host, r.target_port))
            .unwrap_or_else(|_| rule.spec.clone()),
        'D' => rule
            .to_socks()
            .map(|s| format!("SOCKS {}", s.listen_port))
            .unwrap_or_else(|_| rule.spec.clone()),
        _ => rule.spec.clone(),
    }
}

/// **不重名的名字**（重了就在后面加序号）。
pub fn unique_name(base: &str, taken: &[String]) -> String {
    let base = base.trim();
    if !taken.iter().any(|t| t == base) {
        return base.to_string();
    }
    let mut i = 2;
    loop {
        let cand = format!("{base} {i}");
        if !taken.iter().any(|t| *t == cand) {
            return cand;
        }
        i += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::testutil::temp_dir;

    fn tmp_ini(tag: &str) -> std::path::PathBuf {
        temp_dir("pp_portmaps_test", tag).join("connections.ini")
    }

    fn entry(name: &str, kind: char, spec: &str) -> PortMapEntry {
        PortMapEntry::new(name, FwdRule::new(kind, spec, true))
    }

    /// **存进去能读回来**（三种类型各一条）。
    #[test]
    fn 清单往返无损() {
        let path = tmp_ini("roundtrip");
        assert!(save_to(
            &path,
            &entry("本地", 'L', "127.0.0.1:8080:db.internal:80")
        ));
        assert!(save_to(
            &path,
            &entry("远程", 'R', "127.0.0.1:9000:127.0.0.1:9000")
        ));
        assert!(save_to(&path, &entry("动态", 'D', "1080")));

        let list = load_from(&path);
        assert_eq!(list.len(), 3, "三条都要在：{list:?}");
        let l = list.iter().find(|e| e.name == "本地").unwrap();
        assert_eq!(l.rule.kind, 'L');
        assert_eq!(l.rule.spec, "127.0.0.1:8080:db.internal:80");
        assert_eq!(l.listen(), "127.0.0.1:8080");
        assert_eq!(l.target(), "db.internal:80");
        let d = list.iter().find(|e| e.name == "动态").unwrap();
        assert_eq!(d.rule.kind, 'D');
        assert!(d.target().is_empty(), "动态转发没有目标");
    }

    /// **落盘的形状**：段名是 portmaps，键是名字，值是内部形规则串。
    #[test]
    fn 落盘格式是portmaps段() {
        let path = tmp_ini("shape");
        assert!(save_to(&path, &entry("web", 'L', "127.0.0.1:8080:db:80")));
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("[portmaps]"), "段名不对：{text}");
        assert!(text.contains("web="), "键是清单项名字：{text}");
        assert!(
            text.contains("L:127.0.0.1:8080:db:80"),
            "值是内部形规则串：{text}"
        );
    }

    /// **坏记录只跳过那一条**，别的照常读出来。
    #[test]
    fn 坏记录被跳过其余照常() {
        let path = tmp_ini("bad");
        std::fs::write(
            &path,
            "[portmaps]\n\
             good=L:127.0.0.1:8080:db:80\n\
             bad=L:notaport:db:80\n\
             alsobad=X:whatever\n",
        )
        .unwrap();
        let list = load_from(&path);
        assert_eq!(list.len(), 1, "只该剩下那一条好的：{list:?}");
        assert_eq!(list[0].name, "good");
    }

    /// **非法规则存不进去**（端口越界 / 目标主机空 / 类型不认识）。
    #[test]
    fn 非法规则存不进去() {
        let path = tmp_ini("invalid");
        assert!(!save_to(&path, &entry("端口0", 'L', "127.0.0.1:0:db:80")));
        assert!(!save_to(&path, &entry("端口大", 'L', "127.0.0.1:70000:db:80")));
        assert!(!save_to(&path, &entry("没目标", 'L', "127.0.0.1:8080:")));
        assert!(!save_to(&path, &entry("乱类型", 'X', "whatever")));
        assert!(load_from(&path).is_empty(), "非法的一条都不该落盘");
    }

    /// **名字不合法**（空 / 含 `=`）⇒ 拒写。
    #[test]
    fn 名字不合法时拒写() {
        let path = tmp_ini("badname");
        assert!(!save_to(&path, &entry("", 'L', "127.0.0.1:8080:db:80")));
        assert!(!save_to(&path, &entry("a=b", 'L', "127.0.0.1:8080:db:80")));
        assert!(load_from(&path).is_empty());
        assert!(!name_is_valid(""));
        assert!(!name_is_valid("a=b"));
        assert!(name_is_valid("8080→db"));
    }

    /// **存的规格体 ＝ 进程内 worker 收的那份**（两份必须是同一形状）。
    ///
    /// ⚠️ **为什么钉**：清单里的值会被原样发给
    ///   `WorkerCmd::ForwardAdd{spec}`（`hub::add_forward_rule` 走
    ///   `forward::parse_rules`）⇒ 存的那份必须**正好**是它认的形状
    ///   （不然清单里看着对，一启用就「无法识别的转发规格」）。
    #[test]
    fn 存的规格体就是worker认的那份() {
        let e = entry("web", 'L', "127.0.0.1:8080:db.internal:80");
        let spec = e.spec();
        let rules = forward::parse_rules(&spec);
        assert_eq!(rules.len(), 1, "worker 应当只解析出一条：{spec}");
        assert_eq!(rules[0].kind, 'L');
        assert_eq!(rules[0].spec, "127.0.0.1:8080:db.internal:80");
        // 三种类型都过一遍
        for (kind, s) in [
            ('L', "127.0.0.1:8080:db:80"),
            ('R', "127.0.0.1:9000:127.0.0.1:9000"),
            ('D', "1080"),
        ] {
            let e = entry("x", kind, s);
            let r = forward::parse_rules(&e.spec());
            assert_eq!(r.len(), 1, "{kind} 应当解析出一条：{}", e.spec());
            assert_eq!(r[0].kind, kind);
            assert_eq!(r[0].spec, s);
        }
    }

    /// **删掉就真没了**。
    #[test]
    fn 删除生效() {
        let path = tmp_ini("del");
        assert!(save_to(&path, &entry("x", 'L', "127.0.0.1:8080:db:80")));
        assert!(delete_from(&path, "x"));
        assert!(load_from(&path).is_empty());
        assert!(!delete_from(&path, "x"), "删不存在的要返回 false");
    }

    /// **改名**：旧名查不到、新名查得到；新名被占了 ⇒ 拒绝。
    #[test]
    fn 改名生效且不覆盖别人() {
        let path = tmp_ini("rename");
        assert!(save_to(&path, &entry("old", 'L', "127.0.0.1:8080:db:80")));
        assert!(save_to(&path, &entry("other", 'L', "127.0.0.1:9090:db:90")));
        assert!(rename_in(&path, "old", "new"));
        assert!(find_in(&path, "old").is_none(), "旧名不该还在");
        assert_eq!(
            find_in(&path, "new").unwrap().rule.spec,
            "127.0.0.1:8080:db:80"
        );
        // ⚠️ **不许覆盖别人那条**
        assert!(!rename_in(&path, "new", "other"));
        assert_eq!(
            find_in(&path, "other").unwrap().rule.spec,
            "127.0.0.1:9090:db:90",
            "别人的条目不许被改"
        );
    }

    /// **建议的名字** 与 **不重名的名字**。
    #[test]
    fn 建议名字与去重() {
        let r = FwdRule::new('L', "127.0.0.1:8080:db.internal:80", true);
        assert_eq!(suggest_name(&r), "8080→db.internal:80");
        let s = FwdRule::new('D', "1080", true);
        assert_eq!(suggest_name(&s), "SOCKS 1080");

        let taken = vec!["a".to_string(), "a 2".to_string()];
        assert_eq!(unique_name("a", &taken), "a 3");
        assert_eq!(unique_name("b", &taken), "b");
    }

    /// **清单段不会把连接条目搞坏**（同文件里两样东西并存）。
    ///
    /// ⚠️ **为什么要有这条**：connections.ini 现在住着三样东西 ⇒ 新增一段
    ///    若被当成「一条连接」读出来，连接管理器就会多出一条空连接。
    #[test]
    fn 清单段不被当成连接条目() {
        let path = tmp_ini("coexist");
        std::fs::write(
            &path,
            "[conn1]\nname=堡垒机\nhost=10.0.0.9\nport=2222\nuser=ops\n",
        )
        .unwrap();
        assert!(save_to(&path, &entry("web", 'L', "127.0.0.1:8080:db:80")));
        // 连接条目还是那一条（不多不少）
        let kf = crate::connmgr::ini_load_from(&path);
        let names: Vec<String> = kf
            .groups()
            .iter()
            .filter_map(|g| kf.string(g, "name").ok().map(|s| s.to_string()))
            .collect();
        assert_eq!(
            names,
            vec!["堡垒机".to_string()],
            "多出来的段不能被当成连接"
        );
    }
}
