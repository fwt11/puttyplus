//! 阶段 197：数据库工作台的 **SQL 编辑区不许占掉一大块屏幕**。
//!
//! **用户 2026-11-28 21:20 的原话**：
//! 「sql 编辑区域似乎又恢复之前的情况了，**占了很大一部分屏幕**」。
//!
//! ⚠️ **现场是什么样**：用户的设置里 `[db] sql_collapsed=false`
//!   （阶段 188「展开过就记住」留下的）⇒ **一打开工作台，编辑区就是展开的**。
//!   ⇒ 这时它如果按 **TextView 的自然高度**铺开（几百 px），下半区就没了。
//!
//! ⚠️ **根因（GTK4 实测）**：展开态的**位置**依赖 `paned.height()`，
//!   而工作台**刚建出来时高度还是 0** ⇒ 位置**根本没写进去** ⇒ GTK 只好
//!   按两个子控件的**自然高度**分 ⇒ 编辑区铺开。
//!   ⇒ 修法：**每次高度变化都重钉一次**（`notify::height`）。
//!
//! 盯的断言：
//! - **启动即展开**时，SQL 区的高度 **≤ 260px**（≈ 5 行）；
//! - **窗口拉大**后，SQL 区**仍然 ≤ 260px**（不是按自然高度铺开）；
//! - 收起来时，位置**贴到合法上限**（空间真的还给结果网格）。
//!
//! 运行（无桌面时用 xvfb-run）：
//!   xvfb-run -a cargo run --example db_sqlheight_smoke

#![allow(deprecated)] // 与主程序一致：结果表沿用 TreeView/ListStore

use gtk::prelude::*;
use puttyplus::args::ConnOptions;
use puttyplus::panel::{self, SftpPanel};

fn pump(ms: u64) {
    let ctx = gtk::glib::MainContext::default();
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(ms);
    while std::time::Instant::now() < deadline {
        while ctx.pending() {
            ctx.iteration(false);
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

/// 控件树里带这个 CSS 类的节点有几个。
fn contains(root: &gtk::Widget, target: &gtk::Widget) -> bool {
    let mut stack = vec![root.clone()];
    while let Some(w) = stack.pop() {
        if &w == target {
            return true;
        }
        let mut c = w.first_child();
        while let Some(ch) = c {
            stack.push(ch.clone());
            c = ch.next_sibling();
        }
    }
    false
}

/// 找那个**装着 SQL 编辑器**的竖直 Paned（工作台右半：结果区 / SQL 区）。
fn find_sql_paned(root: &gtk::Widget, editor: &gtk::Widget) -> Option<gtk::Paned> {
    let mut stack = vec![root.clone()];
    while let Some(w) = stack.pop() {
        if let Some(p) = w.downcast_ref::<gtk::Paned>() {
            if p.orientation() == gtk::Orientation::Vertical {
                if let Some(end) = p.end_child() {
                    if contains(&end, editor) {
                        return Some(p.clone());
                    }
                }
            }
        }
        let mut c = w.first_child();
        while let Some(ch) = c {
            stack.push(ch.clone());
            c = ch.next_sibling();
        }
    }
    None
}

fn main() {
    let mut fails: Vec<String> = Vec::new();
    macro_rules! check {
        ($name:expr, $cond:expr, $detail:expr) => {{
            if $cond {
                println!("[ok] {}", $name);
            } else {
                println!("[FAIL] {}：{}", $name, $detail);
                fails.push(format!("{}：{}", $name, $detail));
            }
        }};
    }

    /* ================= 隔离配置（不许碰用户的真实设置） ================= */

    for (k, f) in [
        ("PUTTYPLUS_DB_INI", "pp-sqlheight-db.ini"),
        ("PUTTYPLUS_COLS_INI", "pp-sqlheight-cols.ini"),
        ("PUTTYPLUS_CONN_INI", "pp-sqlheight-conn.ini"),
        ("PUTTYPLUS_SETTINGS_INI", "pp-sqlheight-settings.ini"),
        ("PUTTYPLUS_RECENT_INI", "pp-sqlheight-recent.ini"),
    ] {
        let p = std::env::temp_dir().join(format!("{}-{}", f, std::process::id()));
        let _ = std::fs::remove_file(&p);
        unsafe { std::env::set_var(k, &p) };
    }
    // ⚠️ **现场复现**：用户设置里就是 `[db] sql_collapsed=false`
    //   （阶段 188「展开过就记住」留下的）⇒ **一打开就是展开态**。
    //   ⇒ 先把这个状态**写进隔离的设置文件**，再建工作台。
    {
        let p = std::env::temp_dir().join(format!(
            "pp-sqlheight-settings.ini-{}",
            std::process::id()
        ));
        let _ = std::fs::write(&p, "[db]\nsql_collapsed=false\n");
    }
    unsafe { std::env::set_var("GTK_A11Y", "none") };
    gtk::init().expect("gtk init");
    puttyplus::theme::apply(puttyplus::theme::Theme::Dark);

    /* ================= 建出工作台 ================= */

    let panel = SftpPanel::new(&ConnOptions::default());
    let win = gtk::Window::new();
    win.set_title(Some("db sqlheight smoke"));
    win.set_default_size(1100, 720);
    win.set_child(Some(panel.widget()));
    win.present();

    let sub = panel::subtabs::SubTabs::new();
    *panel.st.sub_tabs.borrow_mut() = Some(sub.clone());
    let sub_win = gtk::Window::new();
    sub_win.set_title(Some("db sqlheight smoke · 子标签"));
    sub_win.set_default_size(1200, 780);
    sub_win.set_child(Some(sub.root()));
    sub_win.present();
    pump(200);

    panel::on_open_db(&panel.st);
    puttyplus::panel::dbui::mount_for_test(&panel.st);
    pump(400);
    if let Some(sub) = panel.st.sub_tabs() {
        let db_id = panel
            .st
            .db_ui
            .borrow()
            .as_ref()
            .map(|u| u.tab_id.get())
            .unwrap_or(0);
        sub.switch_to(db_id);
    }
    pump(600);

    let (sql_editor, ui_page) = {
        let slot = panel.st.db_ui.borrow();
        let ui = slot.as_ref().expect("工作台");
        (ui.sql.clone(), ui.page.clone())
    };

    check!(
        "工作台建出来了",
        panel.st.db_ui.borrow().is_some(),
        "工作台没打开".to_string()
    );

    // ⚠️ **启动即展开**（设置里 sql_collapsed=false）
    check!(
        "启动时 SQL 编辑区是**展开的**（复现用户现场）",
        sql_editor.is_visible(),
        "编辑区没展开 ⇒ 没复现到现场".to_string()
    );
    check!(
        "记录的状态也是「展开」",
        !puttyplus::panel::dbui::sql_editor_collapsed(&panel.st),
        "状态还记着「收着」".to_string()
    );

    let editor_w: gtk::Widget = sql_editor.clone().upcast();
    let paned = find_sql_paned(&ui_page, &editor_w);
    check!(
        "找得到装着 SQL 编辑器的那条分隔",
        paned.is_some(),
        "没找到竖直 Paned".to_string()
    );
    let Some(paned) = paned else {
        eprintln!("找不到分隔条，后面没法测");
        std::process::exit(1);
    };

    /* ================= ① 启动时的 SQL 区高度 ================= */

    let sql_h = paned.height() - paned.position();
    println!(
        "[info] 启动时：分隔条高 {}px、位置 {}px ⇒ SQL 区 {}px",
        paned.height(),
        paned.position(),
        sql_h
    );
    check!(
        "**启动时** SQL 编辑区只占一小块（≤260px，不是按自然高度铺开）",
        sql_h > 0 && sql_h <= 260,
        format!(
            "启动时 SQL 区高 {sql_h}px（分隔高 {}px、位置 {}px）",
            paned.height(),
            paned.position()
        )
    );

    /* ================= ② 窗口拉大 ⇒ 仍然只占一小块 ================= */

    sub_win.set_default_size(1500, 1040);
    sub_win.set_size_request(1500, 1040);
    pump(600);
    let sql_h2 = paned.height() - paned.position();
    println!(
        "[info] 窗口拉大后：分隔条高 {}px、位置 {}px ⇒ SQL 区 {}px",
        paned.height(),
        paned.position(),
        sql_h2
    );
    check!(
        "**窗口拉大后** SQL 区仍然只占一小块（≤260px）",
        sql_h2 > 0 && sql_h2 <= 260,
        format!(
            "窗口拉大后 SQL 区高 {sql_h2}px（分隔高 {}px、位置 {}px）",
            paned.height(),
            paned.position()
        )
    );

    /* ================= ③ 结果区拿到的是「正常高度」 ================= */

    let start_h = paned
        .start_child()
        .map(|c| c.height())
        .unwrap_or(-1);
    check!(
        "结果区拿到的**高度是正常值**（不是 21 亿像素 ⇒ 布局不会崩）",
        start_h > 0 && start_h < 100_000,
        format!("结果区高度 = {start_h}px")
    );
    check!(
        "分隔条位置**不超过合法上限**",
        paned.position() <= paned.max_position(),
        format!(
            "position = {}，max_position = {}",
            paned.position(),
            paned.max_position()
        )
    );

    /* ================= ④ 收起来 ⇒ 位置贴底 ================= */

    let toggle = {
        let mut stack = vec![ui_page.clone()];
        let mut found: Option<gtk::Button> = None;
        while let Some(w) = stack.pop() {
            if let Some(b) = w.downcast_ref::<gtk::Button>() {
                if b.tooltip_text().map(|t| t.contains("SQL 编辑器")).unwrap_or(false) {
                    found = Some(b.clone());
                    break;
                }
            }
            let mut c = w.first_child();
            while let Some(ch) = c {
                stack.push(ch.clone());
                c = ch.next_sibling();
            }
        }
        found
    };
    let Some(toggle) = toggle else {
        eprintln!("找不到收起按钮，后面没法测");
        std::process::exit(1);
    };
    toggle.emit_clicked();
    pump(400);
    check!(
        "点一下 ⇒ SQL 编辑区**收起来**",
        !sql_editor.is_visible(),
        "编辑区没收起来".to_string()
    );
    println!(
        "[info] 收起后：分隔条高 {}px、位置 {}px（合法上限 {}px）",
        paned.height(),
        paned.position(),
        paned.max_position()
    );
    check!(
        "收起后**分隔条贴到合法上限**（空间真的还给结果网格）",
        paned.position() >= paned.max_position() - 2,
        format!(
            "position = {}，max_position = {}",
            paned.position(),
            paned.max_position()
        )
    );

    /* ================= ⑤ 收起态不许被「窗口变化」顶出来 ================= */

    // ⚠️ **重钉位置会带来一个副作用**：窗口一变，GTK 会把「夹紧后的位置」
    //   **写回** ⇒ 那个值可能**小于**合法上限 ⇒ 我们的「用户在拖分隔条」
    //   判据（位置 < 上限）会**误判** ⇒ 编辑区**自己冒出来**。
    //   ⇒ 收起态下窗口拉大，编辑区必须**还收着**。
    sub_win.set_default_size(1700, 1100);
    sub_win.set_size_request(1700, 1100);
    pump(600);
    check!(
        "收起态下**窗口拉大** ⇒ 编辑区**不会自己冒出来**",
        !sql_editor.is_visible(),
        "编辑区自己冒出来了（重钉位置被误判成「用户拖的」）".to_string()
    );
    check!(
        "收起态下窗口拉大 ⇒ 分隔条**仍然贴底**",
        paned.position() >= paned.max_position() - 2,
        format!(
            "position = {}，max_position = {}",
            paned.position(),
            paned.max_position()
        )
    );

    if fails.is_empty() {
        println!("\n全部通过");
    } else {
        println!("\n失败 {} 条：", fails.len());
        for f in &fails {
            println!("  - {}", f);
        }
        std::process::exit(1);
    }
}
