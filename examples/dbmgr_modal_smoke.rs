//! 冒烟（阶段 222）：**数据库清单管理器的子对话框必须真能点**。
//!
//! 阶段 219/220 踩过的坑：GTK4 里模态对话框会**抓走输入**（grab）⇒ 后开的
//! 非模态窗口显示得出来却收不到点击；反过来，子对话框的父窗口给错（挂主窗口
//! 而不是管理器自己）也会被 grab 挡住 ⇒ 「弹出来了却点不动」。
//!
//! ⚠️ **必须用 xdotool 真点**：bug 出在**事件投递**那一层，emit_clicked()
//! 那种「程序内部直接触发」测不到。
//!
//! 断言：
//! ① 管理器是**非模态**工具窗；
//! ② 真点「新建…」⇒ 子对话框真的出现；
//! ③ 子对话框**是模态的**、父窗口 = **管理器自己**；
//! ④ 子对话框开着时，管理器上的按钮点不动（grab 生效）；
//! ⑤ 真点子对话框的「保存」⇒ 条目**真的存进清单**（先跑回调再关窗）；
//! ⑥ 真点子对话框的「取消」⇒ 关掉、清单不变。
//!
//! ⚠️ 不碰用户真实配置：所有 PUTTYPLUS_*_INI 与 PUTTYPLUS_VAULT 都指到临时文件。
//!
//! 用法（无桌面时用 xvfb-run）：
//!   xvfb-run -a cargo run --example dbmgr_modal_smoke

use gtk::prelude::*;
use puttyplus::backend::dbstore;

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
        let Some(w) = w.downcast::<gtk::Window>().ok() else {
            continue;
        };
        if w.title().as_deref() == Some(title) {
            return Some(w);
        }
    }
    None
}

/// 按标签找按钮（优先找看得见的那个）。
fn find_button(root: &gtk::Widget, label: &str) -> Option<gtk::Button> {
    let mut ws = Vec::new();
    widgets(root, &mut ws);
    let mut fallback = None;
    for w in &ws {
        let Some(b) = w.downcast_ref::<gtk::Button>() else {
            continue;
        };
        if b.label().as_deref() != Some(label) {
            continue;
        }
        if b.is_visible() {
            return Some(b.clone());
        }
        fallback.get_or_insert(b.clone());
    }
    fallback
}

fn entries_of(root: &gtk::Widget) -> Vec<gtk::Entry> {
    let mut ws = Vec::new();
    widgets(root, &mut ws);
    ws.into_iter()
        .filter_map(|w| w.downcast::<gtk::Entry>().ok())
        .collect()
}

#[allow(deprecated)]
fn screen_center(w: &impl IsA<gtk::Widget>) -> Option<(i32, i32)> {
    let widget = w.as_ref();
    let root = widget.root()?;
    let (x, y) = widget.translate_coordinates(&root, 0.0, 0.0)?;
    let ww = widget.width() as f64;
    let hh = widget.height() as f64;
    Some(((x + ww / 2.0).round() as i32, (y + hh / 2.0).round() as i32))
}

/// **真鼠标点击**（XTEST ⇒ 跟真人点一样 ⇒ 才测得到 grab）。
fn real_click(w: &impl IsA<gtk::Widget>) -> bool {
    let Some((x, y)) = screen_center(w) else {
        return false;
    };
    let _ = std::process::Command::new("xdotool")
        .args(["mousemove", &x.to_string(), &y.to_string(), "click", "1"])
        .status();
    pump(500);
    true
}

fn fail(msg: &str) -> ! {
    eprintln!("[数据库模态冒烟] 失败：{msg}");
    std::process::exit(1);
}

fn main() {
    gtk::init().expect("gtk init");
    let has_xdo = std::process::Command::new("xdotool")
        .arg("version")
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if !has_xdo {
        eprintln!("[数据库模态冒烟] 失败：没有 xdotool ⇒ 没法真点（CI 的容器必须装它）");
        std::process::exit(1);
    }

    let dir = std::env::temp_dir().join(format!("pp_dbmgr_modal_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("建临时目录");
    unsafe {
        std::env::set_var("PUTTYPLUS_DB_INI", dir.join("databases.ini"));
        std::env::set_var("PUTTYPLUS_CONN_INI", dir.join("connections.ini"));
        std::env::set_var("PUTTYPLUS_RECENT_INI", dir.join("recent.ini"));
        std::env::set_var("PUTTYPLUS_SETTINGS_INI", dir.join("settings.ini"));
        std::env::set_var("PUTTYPLUS_HIST_INI", dir.join("history.ini"));
        std::env::set_var("PUTTYPLUS_COLS_INI", dir.join("cols.ini"));
        std::env::set_var("PUTTYPLUS_VAULT", dir.join("vault.bin"));
    }
    puttyplus::theme::apply(puttyplus::theme::Theme::Light);

    let main_win = gtk::Window::new();
    main_win.set_title(Some("冒烟主窗口"));
    main_win.set_default_size(360, 240);
    puttyplus::windows::set_parent(main_win.clone());
    main_win.present();
    pump(600);

    puttyplus::dbmgr::open(Some(&main_win), None, None);
    pump(800);
    let mgr_title = puttyplus::windows::ToolKind::Db.title();
    let mgr = win(mgr_title).unwrap_or_else(|| fail("数据库清单窗口没出现"));
    if mgr.is_modal() {
        fail("从主窗口打开的管理器不该是模态的（工具窗就该非模态）");
    }
    println!("[1/6] 管理器是非模态工具窗 ✔");

    /* ---- 真点「新建…」⇒ 子对话框必须出现 ---- */
    let b_new = find_button(mgr.upcast_ref::<gtk::Widget>(), "新建…")
        .unwrap_or_else(|| fail("管理器里找不到「新建…」按钮"));
    if !real_click(&b_new) {
        fail("算不出「新建…」的屏幕坐标");
    }
    pump(900);
    let dlg = win("新建数据库连接").unwrap_or_else(|| {
        fail("「新建数据库连接」没出现 ⇒ 管理器**没收到点击**（grab 挡住了它）")
    });
    println!("[2/6] 真点「新建…」⇒ 子对话框出现了 ✔");

    /* ---- 子对话框：模态 ＋ 父窗口 = 管理器自己 ---- */
    if !dlg.is_modal() {
        fail("子对话框必须是模态的（否则管理器上的按钮还能点，用户不知道该点哪个）");
    }
    match dlg.transient_for() {
        Some(t) if t == mgr => {}
        _ => fail("子对话框的父窗口必须是**管理器自己**（挂主窗口会被 grab 挡住）"),
    }
    println!("[3/6] 子对话框模态 ＋ 父窗口 = 管理器自己 ✔");

    /* ---- 子对话框开着时，管理器上的按钮点不动 ---- */
    real_click(&b_new);
    pump(700);
    let n_dlg = gtk::Window::list_toplevels()
        .into_iter()
        .filter_map(|w| w.downcast::<gtk::Window>().ok())
        .filter(|w| w.title().as_deref() == Some("新建数据库连接"))
        .count();
    if n_dlg != 1 {
        fail(&format!("子对话框开着时管理器居然还能开出第二个（{n_dlg} 个）"));
    }
    println!("[4/6] 子对话框开着时管理器点不动（grab 生效）✔");

    /* ---- 真点子对话框的「保存」⇒ 条目真的存进去 ---- */
    let droot = dlg.upcast_ref::<gtk::Widget>().clone();
    let es = entries_of(&droot);
    if es.len() < 6 {
        fail(&format!("子对话框输入框应当 ≥6 个，实际 {}", es.len()));
    }
    es[0].set_text("真点库");
    es[1].set_text("10.0.0.77");
    let b_save = find_button(&droot, "保存")
        .unwrap_or_else(|| fail("子对话框里找不到「保存」按钮"));
    if !real_click(&b_save) {
        fail("算不出「保存」的屏幕坐标");
    }
    pump(900);
    if win("新建数据库连接").is_some() {
        fail("点了「保存」但子对话框没关");
    }
    let list = dbstore::global_list();
    if list.len() != 1 || list[0].name() != "真点库" || list[0].profile.host != "10.0.0.77" {
        fail(&format!(
            "真点「保存」之后清单应当有「真点库」，实际 {list:?}（回调没跑？先 done 再 close 弄反了？）"
        ));
    }
    println!("[5/6] 真点「保存」⇒ 条目真的存进了清单 ✔");

    /* ---- 真点「取消」⇒ 关掉、清单不变 ---- */
    let b_new = find_button(mgr.upcast_ref::<gtk::Widget>(), "新建…")
        .unwrap_or_else(|| fail("管理器里找不到「新建…」按钮"));
    real_click(&b_new);
    pump(900);
    let dlg2 = win("新建数据库连接").unwrap_or_else(|| fail("第二次「新建…」没开出来"));
    let b_cancel = find_button(dlg2.upcast_ref::<gtk::Widget>(), "取消")
        .unwrap_or_else(|| fail("子对话框里找不到「取消」按钮"));
    real_click(&b_cancel);
    pump(800);
    if win("新建数据库连接").is_some() {
        fail("真点「取消」但子对话框没关 ⇒ 子对话框收不到输入");
    }
    if dbstore::global_list().len() != 1 {
        fail("取消之后清单不该变");
    }
    println!("[6/6] 真点「取消」⇒ 关掉、清单不变 ✔");

    let _ = std::fs::remove_dir_all(&dir);
    println!("[数据库模态冒烟] 全部通过");
    std::process::exit(0);
}
