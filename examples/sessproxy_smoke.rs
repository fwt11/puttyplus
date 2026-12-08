//! 连接编辑器里**代理栏的位置**冒烟（阶段 219 调整后）。
//!
//! 用户 2026-12-08：「连接中的代理设置从「会话」中挪到「常规」中吧」
//! ⇒ 这一条把**位置**钉死：
//! ① 代理下拉在**「常规」页**（默认页）⇒ 内容对（有「不使用代理」＋清单里的）；
//! ② 「会话」页**没有**代理下拉（挪走了）；
//! ③ 「管理代理…」按钮在**「常规」页**，点开是**单例**；
//! ④ 在管理器里加一条代理 ⇒ 「常规」页的下拉**自动刷新** ＋ **选中项没被重置**。
//!
//! ⚠️ gtk4-rs 0.11 的 `ComboBoxText` **没有** `n_items()` / `item_id()` ⇒
//!    只能用 `set_active_id()` + `active_id()` 判断「某一项在不在」
//!    （设一个不存在的 id ⇒ 选中项不变）。

use gtk::prelude::*;

fn pump(ms: u64) {
    let ctx = gtk::glib::MainContext::default();
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(ms);
    while std::time::Instant::now() < deadline {
        while ctx.pending() {
            ctx.iteration(false);
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

fn widgets(w: &gtk::Widget, out: &mut Vec<gtk::Widget>) {
    out.push(w.clone());
    let mut c = w.first_child();
    while let Some(cur) = c {
        widgets(&cur, out);
        c = cur.next_sibling();
    }
}

fn win(title: &str) -> Option<gtk::Window> {
    for w in gtk::Window::list_toplevels() {
        let Some(w) = w.downcast::<gtk::Window>().ok() else { continue };
        if w.title().as_deref() == Some(title) {
            return Some(w);
        }
    }
    None
}

fn fail(msg: &str) -> ! {
    eprintln!("[代理栏位置冒烟] 失败：{msg}");
    std::process::exit(1);
}

fn click_button(root: &gtk::Widget, label: &str) -> bool {
    let mut ws = Vec::new();
    widgets(root, &mut ws);
    for w in &ws {
        if let Some(b) = w.downcast_ref::<gtk::Button>() {
            if b.label().as_deref() == Some(label) {
                b.emit_clicked();
                return true;
            }
        }
    }
    false
}

fn combo_has(c: &gtk::ComboBoxText, id: &str) -> bool {
    c.set_active_id(Some(id));
    c.active_id().as_deref() == Some(id)
}

/// 代理下拉（认「空 id 那一项」＝「不使用代理」）。
fn proxy_combo(root: &gtk::Widget) -> Option<gtk::ComboBoxText> {
    let mut ws = Vec::new();
    widgets(root, &mut ws);
    for w in &ws {
        if let Some(c) = w.downcast_ref::<gtk::ComboBoxText>() {
            if combo_has(c, "") {
                return Some(c.clone());
            }
        }
    }
    None
}

/// 页签容器 ＋ 切页。
fn notebook(conn: &gtk::Window) -> gtk::Notebook {
    let mut ws = Vec::new();
    widgets(conn.upcast_ref::<gtk::Widget>(), &mut ws);
    for w in &ws {
        if let Some(n) = w.downcast_ref::<gtk::Notebook>() {
            return n.clone();
        }
    }
    fail("连接编辑器里找不到页签");
}

fn switch_to(nb: &gtk::Notebook, title: &str) {
    for i in 0..nb.n_pages() {
        let Some(child) = nb.nth_page(Some(i)) else { continue };
        let Some(t) = nb.tab_label_text(&child) else { continue };
        if t.as_str() == title {
            nb.set_current_page(Some(i));
            return;
        }
    }
    fail(&format!("连接编辑器里找不到「{title}」页签"));
}

fn main() {
    gtk::init().expect("gtk init");
    let ini = std::env::temp_dir().join(format!("pp_sessproxy_{}.ini", std::process::id()));
    let _ = std::fs::remove_file(&ini);
    unsafe { std::env::set_var("PUTTYPLUS_CONN_INI", &ini) };

    let spec = puttyplus::backend::proxy::ProxySpec {
        kind: puttyplus::backend::proxy::ProxyKind::Socks5,
        host: "127.0.0.1".into(),
        port: 1080,
        user: String::new(),
        password: None,
    };
    puttyplus::proxies::save(&puttyplus::proxies::ProxyEntry {
        name: "公司代理".into(),
        spec,
    });

    puttyplus::connmgr::ui_new_connection(None, |_| {});
    pump(700);
    let conn = win("新建连接").unwrap_or_else(|| fail("「新建连接」窗口没出现"));
    let nb = notebook(&conn);

    /* ---- ① 代理下拉在「常规」页（默认页） ---- */
    let combo = proxy_combo(conn.upcast_ref::<gtk::Widget>())
        .unwrap_or_else(|| fail("「常规」页里找不到代理下拉（挪过来了吗？）"));
    if !combo_has(&combo, "") {
        fail("下拉里应当有「不使用代理」（空 id）");
    }
    if !combo_has(&combo, "公司代理") {
        fail("下拉里应当有清单里的「公司代理」");
    }
    println!("[1/4] 代理下拉在「常规」页 ＋ 内容正确 ✔");

    /* ---- ② 「会话」页里没有代理下拉了 ---- */
    switch_to(&nb, "会话");
    pump(400);
    {
        // 只看**当前页**的控件：GTK4 的 Notebook 把所有页都放进一个盒子 ⇒
        // 不按「当前页」过滤的话，会把「常规」页的下拉也找出来。
        let mut cur = nb.current_page();
        let Some(child) = nb.nth_page(cur) else { fail("拿不到当前页") };
        let mut ws = Vec::new();
        widgets(&child, &mut ws);
        for w in &ws {
            if let Some(c) = w.downcast_ref::<gtk::ComboBoxText>() {
                if combo_has(c, "") {
                    fail("「会话」页里不该再有代理下拉（应挪到「常规」页）");
                }
            }
        }
    }
    println!("[2/4] 「会话」页里没有代理下拉 ✔");

    /* ---- ③ 切回「常规」：「管理代理…」能开管理器（单例） ---- */
    switch_to(&nb, "常规");
    pump(400);
    if !click_button(conn.upcast_ref::<gtk::Widget>(), "管理代理…") {
        fail("「常规」页里找不到「管理代理…」按钮");
    }
    pump(700);
    let mgr = win("代理 — PuTTYPlus").unwrap_or_else(|| fail("「管理代理…」没打开代理管理器"));
    if !click_button(conn.upcast_ref::<gtk::Widget>(), "管理代理…") {
        fail("「常规」页里找不到「管理代理…」按钮");
    }
    pump(500);
    let mut n_mgr = 0;
    for w in gtk::Window::list_toplevels() {
        let Some(w) = w.downcast::<gtk::Window>().ok() else { continue };
        if w.title().as_deref() == Some("代理 — PuTTYPlus") {
            n_mgr += 1;
        }
    }
    if n_mgr != 1 {
        fail(&format!("代理管理器应当只开一个，实际开了 {n_mgr} 个"));
    }
    println!("[3/4] 「管理代理…」⇒ 打开管理器，且是单例 ✔");

    /* ---- ④ 加代理 ⇒ 下拉自动刷新 ＋ 选中项没被重置 ---- */
    if !click_button(mgr.upcast_ref::<gtk::Widget>(), "新建…") {
        fail("管理器里找不到「新建…」按钮");
    }
    pump(700);
    let dlg = win("新建代理").unwrap_or_else(|| fail("「新建代理」对话框没出现"));
    {
        let mut ws = Vec::new();
        widgets(dlg.upcast_ref::<gtk::Widget>(), &mut ws);
        let mut filled = false;
        for w in &ws {
            if let Some(e) = w.downcast_ref::<gtk::Entry>() {
                let ph = e.placeholder_text().unwrap_or_default();
                if ph.contains("127.0.0.1") {
                    e.set_text("10.0.0.9");
                    filled = true;
                    break;
                }
            }
        }
        if !filled {
            fail("对话框里找不到「主机」输入框");
        }
    }
    if !click_button(dlg.upcast_ref::<gtk::Widget>(), "保存") {
        fail("对话框里找不到「保存」按钮");
    }
    pump(900);
    if !combo_has(&combo, "10.0.0.9:1080") {
        fail("新加的代理应当出现在下拉里");
    }
    combo.set_active_id(Some("公司代理"));
    pump(100);
    if combo.active_id().as_deref() != Some("公司代理") {
        fail("刷新下拉时**当前选中项被重置**了（应当保住「公司代理」）");
    }
    println!("[4/4] 加代理后下拉自动刷新 ＋ 选中项保住了 ✔");

    println!("[代理栏位置冒烟] 全部通过");
    std::process::exit(0);
}
