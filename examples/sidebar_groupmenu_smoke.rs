//! 侧栏**组头右键**冒烟（用户 2026-12-17 报：「在『自定义』上点右键，出现的菜单
//! 只高度很小的一块，什么都看不见」）。
//!
//! ## 症状与根因
//!
//! 侧栏的行右键菜单是**每次右键重建**的：清单由纯函数 `row_menu_items`
//! 给出，UI 照清单建控件。
//!
//! ⚠️ **组头（kind==0）里只有「最近」组有动作**（「清空最近连接」）；
//! 「自定义」「ssh config」组头**一个动作都没有** ⇒ 清单是**空的**。
//! 以前代码照旧 `pop.popup()` ⇒ GTK 把一个**空的**菜单体画出来 ⇒
//! 用户看到的就是「**只高度很小的一块，什么都看不见**」。
//!
//! ⇒ 修法：**清单为空就不弹**（比弹一个空壳更像样）。
//!
//! ## 这里验什么（外部行为，不看实现）
//!
//! - 右键「自定义」组头 ⇒ **不出现空弹层**（要么不弹，要么弹出来有内容）；
//! - 右键「最近」组头 ⇒ 弹层照常出现，且有「清空最近连接」这一项；
//! - 右键一条连接 ⇒ 弹层照常出现，且**不是空壳**。
//!
//! **不碰用户的真实配置**：ini / 凭据库 / `HOME` 全指到临时文件。
//!
//! 运行（无桌面时用 xvfb-run）：
//!   xvfb-run -a cargo run --example sidebar_groupmenu_smoke

use gtk::prelude::*;

use puttyplus::sidebar::{row_menu_items, RowMenuCtx, RowMenuItem, Sidebar};
use puttyplus::tabs::Tabs;

fn pump(n: usize) {
    let ctx = gtk::glib::MainContext::default();
    for _ in 0..n {
        while ctx.iteration(false) {}
    }
}

/// 弹层里的菜单项文字。
fn menu_labels(pop: &gtk::Popover) -> Vec<String> {
    let mut out = Vec::new();
    let Some(child) = pop.child() else { return out };
    let Some(b) = child.downcast_ref::<gtk::Box>() else {
        return out;
    };
    let mut c = b.first_child();
    while let Some(ch) = c {
        if let Some(btn) = ch.downcast_ref::<gtk::Button>() {
            if let Some(l) = btn.child() {
                let mut cur = l.first_child();
                while let Some(cc) = cur {
                    if let Some(t) = cc.downcast_ref::<gtk::Label>() {
                        out.push(t.text().to_string());
                        break;
                    }
                    cur = cc.next_sibling();
                }
            }
        }
        c = ch.next_sibling();
    }
    out
}

/// 树里每一行的**路径**（按 `tree_rows()` 的顺序推出来）。
///
/// ⚠️ **组头是顶层行，其余行都是某个组头的子行** ⇒ 路径 = `[组头下标, 子下标]`。
///    （连接行不是顶层行——拿顶层下标去 `from_indices` 会指到别的行。）
fn row_paths(sb: &Sidebar) -> Vec<(gtk::TreePath, i32, String)> {
    let rows = sb.tree_rows();
    let mut out = Vec::new();
    let mut group_idx: Option<i32> = None;
    let mut child_idx: std::collections::HashMap<i32, i32> = std::collections::HashMap::new();
    for (kind, name, _, _) in rows {
        if kind == 0 {
            let gi = group_idx.map(|g| g + 1).unwrap_or(0);
            group_idx = Some(gi);
            child_idx.insert(gi, 0);
            out.push((
                gtk::TreePath::from_indices(&[gi]),
                kind,
                name,
            ));
        } else if let Some(gi) = group_idx {
            let ci = child_idx.get(&gi).copied().unwrap_or(0);
            child_idx.insert(gi, ci + 1);
            let mut p = gtk::TreePath::from_indices(&[gi]);
            p.append_index(ci);
            out.push((p, kind, name));
        }
    }
    out
}

/// 找一行（按 kind + 名字）的**路径**。
fn find_path(
    sb: &Sidebar,
    kind: i32,
    name: &str,
) -> Option<gtk::TreePath> {
    row_paths(sb)
        .into_iter()
        .find(|(_, k, n)| *k == kind && n == name)
        .map(|(p, _, _)| p)
}

fn group_ctx(name: &str) -> RowMenuCtx {
    RowMenuCtx {
        kind: 0,
        custom: false,
        has_db: false,
        fwd: None,
        group: Some(name.to_string()),
    }
}

fn labels(items: &[RowMenuItem]) -> Vec<&'static str> {
    items
        .iter()
        .filter_map(|i| match i {
            RowMenuItem::Act { label, .. } => Some(*label),
            RowMenuItem::Sep => None,
        })
        .collect()
}

fn main() {
    // ---- 临时 home：别读用户真实的 ~/.ssh/config ----
    let home = std::env::temp_dir().join(format!("pp-sbgroup-home-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(home.join(".ssh")).expect("建临时 home");
    unsafe {
        std::env::set_var("HOME", &home);
    }

    gtk::init().expect("gtk init");

    let tmp = |tag: &str| {
        std::env::temp_dir().join(format!("pp-sbgroup-{tag}-{}", std::process::id()))
    };
    let ini = tmp("db");
    let conn_ini = tmp("conn");
    let vault = tmp("vault");
    let recent = tmp("recent");
    let settings = tmp("settings");
    for p in [&ini, &conn_ini, &vault, &recent, &settings] {
        let _ = std::fs::remove_file(p);
    }
    unsafe {
        std::env::set_var("PUTTYPLUS_DB_INI", &ini);
        std::env::set_var("PUTTYPLUS_CONN_INI", &conn_ini);
        std::env::set_var("PUTTYPLUS_VAULT", &vault);
        std::env::set_var("PUTTYPLUS_RECENT_INI", &recent);
        std::env::set_var("PUTTYPLUS_SETTINGS_INI", &settings);
    }

    // ---- 一条**自建连接** ⇒ 「自定义」组存在 ----
    {
        let kf = glib::KeyFile::new();
        kf.set_string("conn1", "name", "自建机器");
        kf.set_string("conn1", "host", "10.0.0.1");
        kf.set_uint64("conn1", "port", 22);
        kf.set_string("conn1", "user", "root");
        std::fs::write(&conn_ini, kf.to_data().as_bytes()).unwrap();
    }
    // ---- 一条**最近连接** ⇒ 「最近」组存在 ----
    puttyplus::recent::push(puttyplus::recent::RecentConn {
        label: "刚才连的机器".into(),
        host: "10.0.0.9".into(),
        port: 22,
        user: "ops".into(),
        ref_name: None,
    });

    let tabs = Tabs::new();
    let sb = Sidebar::new(tabs);
    // ⚠️ `setup()` 才装**行右键菜单**（`install_row_menu`）⇒ 不调就没有。
    sb.setup();
    sb.reload();
    pump(50);

    let win = gtk::Window::new();
    win.set_title(Some("侧栏组头右键"));
    win.set_default_size(420, 520);
    win.set_child(Some(&sb.widget));
    win.present();
    pump(120);

    let pop = sb.row_menu_popover().expect("侧栏没装行右键菜单");

    // ---- ① 组头都在树上 ----
    let rows = sb.tree_rows();
    let groups: Vec<&str> = rows
        .iter()
        .filter(|(k, _, _, _)| *k == 0)
        .map(|(_, n, _, _)| n.as_str())
        .collect();
    println!("[1] 组头：{groups:?}");
    assert!(
        groups.contains(&"自定义"),
        "树上没有「自定义」组头：{groups:?}"
    );
    assert!(groups.contains(&"最近"), "树上没有「最近」组头：{groups:?}");

    // ---- ② 右键「自定义」组头 ⇒ **不许出现空弹层** ----
    //
    // ⛔ 修之前：弹层照样弹出来 ⇒ 菜单体是空的 ⇒ 用户看到「只高度很小
    //    的一块，什么都看不见」。
    {
        let path = find_path(&sb, 0, "自定义").expect("找不到「自定义」组头");
        let area = sb.row_area(&path);
        println!("[2] 「自定义」组头：树坐标 y={} h={}", area.y(), area.height());
        assert!(area.height() > 0, "「自定义」组头没显示出来");

        sb.open_row_menu_at(area.x() + 8, area.y() + area.height() / 2);
        pump(120);

        let vis = pop.is_visible();
        let items = menu_labels(&pop);
        println!(
            "[2] 右键「自定义」组头：visible={} h={} 项={:?}",
            vis,
            pop.height(),
            items
        );
        assert!(
            !vis || !items.is_empty(),
            "右键「自定义」组头弹出了一个**空菜单**（高 {} 像素、一个项都没有）\
             ⇒ 用户看到的就是「只高度很小的一块，什么都看不见」",
            pop.height()
        );
    }

    // ---- ③ 右键「最近」组头 ⇒ 弹层照常，有「清空最近连接」 ----
    {
        let path = find_path(&sb, 0, "最近").expect("找不到「最近」组头");
        let area = sb.row_area(&path);
        sb.open_row_menu_at(area.x() + 8, area.y() + area.height() / 2);
        pump(120);

        let items = menu_labels(&pop);
        println!("[3] 右键「最近」组头：visible={} 项={:?}", pop.is_visible(), items);
        assert!(pop.is_visible(), "「最近」组头的菜单没弹出来");
        assert!(
            items.iter().any(|l| l.contains("清空最近连接")),
            "「最近」组头没有「清空最近连接」：{items:?}"
        );
    }

    // ---- ④ 右键一条连接 ⇒ 弹层照常，且不是空壳 ----
    {
        let path = find_path(&sb, 2, "自建机器").expect("树上没有那条自建连接");
        let area = sb.row_area(&path);
        sb.open_row_menu_at(area.x() + 8, area.y() + area.height() / 2);
        pump(120);

        let items = menu_labels(&pop);
        println!("[4] 右键连接行：visible={} 项={:?}", pop.is_visible(), items);
        assert!(pop.is_visible(), "连接行的右键菜单没弹出来");
        assert!(!items.is_empty(), "连接行的右键菜单是空的");
        assert!(
            items.iter().any(|l| l.contains("连接")),
            "连接行的菜单里没有「连接」：{items:?}"
        );
    }

    // ---- ⑤ 清单口径：别的组头**没有**动作（纯函数那份）----
    {
        let v = labels(&row_menu_items(&group_ctx("自定义")));
        assert!(v.is_empty(), "「自定义」组头不该有动作项：{v:?}");
        let v2 = labels(&row_menu_items(&group_ctx("最近")));
        assert!(
            v2.iter().any(|l| *l == "清空最近连接"),
            "「最近」组头该有「清空最近连接」：{v2:?}"
        );
    }

    for p in [&ini, &conn_ini, &vault, &recent, &settings] {
        let _ = std::fs::remove_file(p);
    }
    let _ = std::fs::remove_dir_all(&home);
    println!("sidebar_groupmenu_smoke: OK");
}
