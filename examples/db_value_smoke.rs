//! 阶段 224 冒烟：**长文本的 ⓘ 与就地展开**（用户 2026-12-12 报「text / json
//! 这类长文本看起来很费劲」）。
//!
//! **不连真库**——纯界面验证（造一个含长文本列的结果页签）。
//!
//! 验四件事（**全部真点**，xdotool）：
//! 1. 长文本那一格**右侧有 ⓘ** ⇒ 点它 ⇒ **底部「值编辑器」展开**，
//!    里面是**全文**（不是省略号）；
//! 2. **双击**那一格 ⇒ **就地弹浮层**（dbx 的「膨胀」）；
//! 3. 底部面板的「**复制值**」⇒ 剪贴板里是全文；
//! 4. 「关闭」⇒ 面板收起。
//!
//! 用法（无桌面时用 xvfb-run）：
//!   xvfb-run -a cargo run --example db_value_smoke

#![allow(deprecated)] // 结果表沿用 TreeView/ListStore（与主程序一致）

use std::rc::Rc;

use gtk::prelude::*;
use puttyplus::args::ConnOptions;
use puttyplus::backend::dbmeta::ColType;
use puttyplus::panel::dbgrid::GridData;
use puttyplus::panel::{SftpPanel, dbui};

/// ⓘ 占的宽度（跟网格里那个常量一致）。
const HINT_W: i32 = 18;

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

/// 找到窗口 id（xdotool 的 `mousemove --window` 要用）。
fn win_id(title: &str) -> String {
    let out = std::process::Command::new("xdotool")
        .args(["search", "--name", title])
        .output()
        .expect("xdotool 跑不起来");
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .next()
        .unwrap_or("")
        .trim()
        .to_string()
}

fn xdo(args: &[&str]) {
    let _ = std::process::Command::new("xdotool").args(args).status();
}

/// 在窗口里**真点**一个点（窗口坐标）。
fn click_at(winid: &str, x: f64, y: f64) {
    xdo(&[
        "mousemove",
        "--window",
        winid,
        &format!("{x:.0}"),
        &format!("{y:.0}"),
    ]);
    pump(120);
    xdo(&["click", "1"]);
    pump(300);
}

/// 在窗口里**真双击**一个点。
fn double_click_at(winid: &str, x: f64, y: f64) {
    xdo(&[
        "mousemove",
        "--window",
        winid,
        &format!("{x:.0}"),
        &format!("{y:.0}"),
    ]);
    pump(120);
    xdo(&["click", "--repeat", "2", "--delay", "120", "1"]);
    pump(400);
}

/// 在控件树里找一颗按钮（按文字 / 按提示）。
fn find_button(root: &gtk::Widget, label: Option<&str>, tip: Option<&str>) -> Option<gtk::Button> {
    let mut stack = vec![root.clone()];
    while let Some(w) = stack.pop() {
        if let Some(b) = w.downcast_ref::<gtk::Button>() {
            let l = b.label().map(|l| l.to_string()).unwrap_or_default();
            let t = b.tooltip_text().map(|t| t.to_string()).unwrap_or_default();
            // ⚠️ **没给的那一项不参与判定**（`None` = 不检查，不是「不匹配」）。
            let label_ok = label.map(|x| l == x).unwrap_or(true);
            let tip_ok = tip.map(|x| t == x).unwrap_or(true);
            if label_ok && tip_ok {
                return Some(b.clone());
            }
        }
        let mut child = w.first_child();
        while let Some(c) = child {
            stack.push(c.clone());
            child = c.next_sibling();
        }
    }
    None
}

fn main() {
    let app = gtk::Application::builder()
        .application_id("x.y.PpDbValue")
        .build();
    app.connect_activate(|app| {
        puttyplus::theme::apply(puttyplus::theme::Theme::Dark);

        // 别碰用户的真实配置
        let db_ini =
            std::env::temp_dir().join(format!("pp-dbvalue-smoke-{}.ini", std::process::id()));
        let _ = std::fs::remove_file(&db_ini);
        unsafe { std::env::set_var("PUTTYPLUS_DB_INI", &db_ini) };

        let panel = SftpPanel::new(&ConnOptions::default());
        // ⚠️ **阶段 222**：入口 on_open_db 改成「打开全局清单窗口」⇒ 这里要的
        //   是**工作台本身** ⇒ 直接 dbui::ensure 建它（不连库）。
        puttyplus::panel::dbui::ensure(&panel.st);
        puttyplus::panel::dbui::mount_for_test(&panel.st);
        assert!(panel.st.db_ui.borrow().is_some(), "数据库工作台没建起来");
        pump(500);

        // ---- 造一个含长文本列的结果页签 ----
        let idx = dbui::new_result_tab_now(&panel.st, "SELECT * FROM demo_users")
            .expect("应当能造出结果页签");
        pump(300);
        let grid = dbui::result_grid_now(&panel.st, idx).expect("应当能拿到网格");
        let long_text = "这是一段很长的文本。".repeat(20);
        grid.set_data(GridData {
            columns: vec!["id".into(), "doc".into()],
            types: vec![ColType::Int, ColType::Text],
            rows: vec![vec![Some("1".into()), Some(long_text.clone())]],
            pk: vec![0],
        });
        pump(700);

        // ---- 找窗口（真点要用）----
        let win = grid
            .view
            .root()
            .and_then(|w| w.downcast::<gtk::Window>().ok())
            .expect("网格应当在窗口里");
        let winid = win_id("数据库工作台");
        assert!(!winid.is_empty(), "xdotool 没找到数据库工作台的窗口");
        println!("窗口 id = {winid}");

        // ---- 长文本那一格的位置（控件坐标 → 窗口坐标）----
        // ⚠️ **第 2 个视图列才是 doc**（第 0 个是行号列）。
        let col = grid.view.columns()[2].clone();
        let path = gtk::TreePath::from_indices(&[0]);
        let area = grid.view.background_area(Some(&path), Some(&col));
        let (wx, wy) = grid.view.convert_bin_window_to_widget_coords(area.x(), area.y());
        let hint_x = wx as f64 + area.width() as f64 - (HINT_W as f64) / 2.0;
        let row_y = wy as f64 + area.height() as f64 / 2.0;
        let (tx, ty) = grid
            .view
            .translate_coordinates(&win, hint_x, row_y)
            .expect("换算坐标失败");
        println!("ⓘ 在窗口坐标 ({tx:.0}, {ty:.0})");

        // ---- ① 真点 ⓘ ⇒ 底部「值编辑器」展开，显示全文 ----
        click_at(&winid, tx, ty);
        let vpanel = dbui::result_value_panel_now(&panel.st, idx).expect("应当能拿到值编辑器面板");
        println!("底部面板展开着：{}", vpanel.is_shown());
        assert!(
            vpanel.is_shown(),
            "点了 ⓘ 底部的「值编辑器」没出来（长文本还是看不清）"
        );
        let shown = vpanel.editor_text();
        println!("面板里的值（前 30 字）：{}", &shown.chars().take(30).collect::<String>());
        assert_eq!(
            shown, long_text,
            "面板里显示的不是这一格的全文"
        );
        println!("ⓘ ⇒ 底部值编辑器 ✓");

        // ---- ② 底部面板的「复制值」⇒ 剪贴板里是全文 ----
        //
        // ⚠️ **必须在双击之前做**：双击弹出的浮层会**盖住**底部的按钮
        //   （弹层抓着输入 ⇒ 点按钮点不到）。
        let btn_copy = find_button(vpanel.root.upcast_ref::<gtk::Widget>(), Some("复制值"), None)
            .expect("底部面板里该有「复制值」按钮");
        let (cx, cy) = btn_copy
            .translate_coordinates(&win, 8.0, 8.0)
            .expect("换算按钮坐标失败");
        click_at(&winid, cx, cy);
        let got: Rc<std::cell::RefCell<Option<String>>> = Rc::new(std::cell::RefCell::new(None));
        let got2 = Rc::clone(&got);
        let cancellable: Option<gtk::gio::Cancellable> = None;
        win.clipboard()
            .read_text_async(cancellable.as_ref(), move |res| {
                *got2.borrow_mut() = res.ok().flatten().map(|s| s.to_string());
            });
        for _ in 0..60 {
            pump(100);
            if got.borrow().is_some() {
                break;
            }
        }
        let clip_text = got.borrow().clone().unwrap_or_default();
        println!("剪贴板长度：{}", clip_text.chars().count());
        assert_eq!(
            clip_text, long_text,
            "「复制值」复制出来的不是这一格的全文"
        );
        println!("复制值 ✓");

        // ---- ③ 真双击那一格 ⇒ 就地弹浮层 ----
        let (bx, by) = grid
            .view
            .translate_coordinates(&win, wx as f64 + 20.0, row_y)
            .expect("换算坐标失败");
        double_click_at(&winid, bx, by);
        let expanded = dbui::result_expand_visible_now(&panel.st, idx);
        println!("就地展开的浮层开着：{expanded}");
        assert!(
            expanded,
            "双击长文本格没有就地展开（dbx 是那一格原地膨胀）"
        );
        println!("双击就地膨胀 ✓");
        // ---- ④ 「关闭」⇒ 面板收起 ----
        //
        // ⚠️ **先按 Esc 把浮层关掉**：弹层抓着输入 ⇒ 它在的时候
        //   底部的按钮点不到。
        xdo(&["key", "Escape"]);
        pump(300);
        let btn_close = find_button(vpanel.root.upcast_ref::<gtk::Widget>(), None, Some("关闭"))
            .expect("底部面板里该有关闭按钮");
        let (ex, ey) = btn_close
            .translate_coordinates(&win, 8.0, 8.0)
            .expect("换算按钮坐标失败");
        click_at(&winid, ex, ey);
        assert!(
            !vpanel.is_shown(),
            "点了关闭，底部面板没收起来"
        );
        println!("关闭 ✓");

        // ---- 截图 ----
        let _ = std::fs::remove_file("/tmp/db_value.png");
        let st = std::process::Command::new("/usr/bin/scrot")
            .arg("-o")
            .arg("/tmp/db_value.png")
            .status();
        println!("截图 /tmp/db_value.png：{st:?}");

        let _ = std::fs::remove_file(&db_ini);
        println!("db_value_smoke: OK");
        app.quit();
    });
    app.run_with_args::<&str>(&[]);
}