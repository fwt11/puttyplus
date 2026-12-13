//! 阶段 228 冒烟：**text 列里「放得下」的格能行内编辑**。
//!
//! **用户 2026-12-13 报**：「数据库页面，当 **text 类型的列可以完全显示**时，
//! 反倒不能编辑了，其他列都是可以编辑的。」
//!
//! **不连真库**——纯界面验证（造一个表浏览页签 + 两行数据）：
//! - 第 0 行的 `name` **短**（放得下）⇒ **必须能行内编辑**（点开一个输入框、
//!   改完回写「待保存」）；
//! - 第 1 行的 `name` **长**（被列宽截断）⇒ **不能**行内编辑（那一格太窄 ⇒
//!   走 ⓘ / 双击浮层）。
//!
//! ⚠️ **关键**：`name` 这一列**留了 ⓘ 的位置**（因为第 1 行放不下）⇒
//!   正好是用户截图里 `email` 那种「同列有长有短」的情形。
//!
//! 用法（无桌面时用 xvfb-run）：
//!   xvfb-run -a cargo run --example db_cell_edit_smoke

#![allow(deprecated)] // 结果表沿用 TreeView/ListStore（与主程序一致）

use gtk::prelude::*;
use puttyplus::args::ConnOptions;
use puttyplus::backend::dbmeta::ColType;
use puttyplus::panel::dbgrid::GridData;
use puttyplus::panel::{SftpPanel, dbui};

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

/// 在控件树里找一颗 `GtkEntry`（行内编辑器就是它）。
fn find_entry(root: &gtk::Widget) -> Option<gtk::Entry> {
    let mut stack = vec![root.clone()];
    while let Some(w) = stack.pop() {
        if let Some(e) = w.downcast_ref::<gtk::Entry>() {
            return Some(e.clone());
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
        .application_id("x.y.PpDbCellEdit")
        .build();
    app.connect_activate(|app| {
        puttyplus::theme::apply(puttyplus::theme::Theme::Dark);

        // 别碰用户的真实配置
        let db_ini =
            std::env::temp_dir().join(format!("pp-dbcelledit-smoke-{}.ini", std::process::id()));
        let _ = std::fs::remove_file(&db_ini);
        unsafe { std::env::set_var("PUTTYPLUS_DB_INI", &db_ini) };

        let panel = SftpPanel::new(&ConnOptions::default());
        puttyplus::panel::dbui::ensure(&panel.st);
        puttyplus::panel::dbui::mount_for_test(&panel.st);
        assert!(panel.st.db_ui.borrow().is_some(), "数据库工作台没建起来");
        pump(500);

        // ---- 表浏览页签（**可编辑**：阶段 226「打开表就能改」）----
        dbui::fake_connected_now(&panel.st);
        let tidx = dbui::open_table_now(&panel.st, "public", "demo_users")
            .expect("应当能打开表浏览页签");
        pump(400);
        let grid = dbui::result_grid_now(&panel.st, tidx).expect("应当能拿到表浏览页签的网格");
        assert!(grid.is_editable(), "表浏览页签应当是可编辑的");

        // ---- 两行数据：**同一列**有长有短 ----
        //
        // ⚠️ **第 1 行的 name 很长** ⇒ 这一列会留 ⓘ 的位置 ⇒ 文字区少 18px
        //   ⇒ 正好复现用户截图里 `email` 那种「同列有长有短」的情形。
        let short_name = "张三";
        let long_name = "王五五五五五五五五五五五五五五五五五五五五五五五五五五五";
        let long_note = "这是一段很长的备注文字，用来把这一列撑到放不下。";
        grid.set_data(GridData {
            columns: vec!["id".into(), "name".into(), "note".into()],
            types: vec![ColType::Int, ColType::Text, ColType::Text],
            rows: vec![
                vec![
                    Some("1".into()),
                    Some(short_name.into()),
                    Some(long_note.into()),
                ],
                vec![
                    Some("2".into()),
                    Some(long_name.into()),
                    Some("短".into()),
                ],
            ],
            pk: vec![0],
        });
        // ⚠️ **把列宽钉死**（同 `db_value_smoke`）：列宽按内容比例分 ⇒ 窗口
        //   一宽，长文本可能**放得下** ⇒ 判定会飘 ⇒ 冒烟变得不稳定。
        grid.set_user_width(1, 200);
        grid.set_user_width(2, 200);
        pump(800);

        let win = grid
            .view
            .root()
            .and_then(|w| w.downcast::<gtk::Window>().ok())
            .expect("网格应当在窗口里");
        // ⚠️ **窗口名必须用 ASCII**（阶段 233 修 CI 红灯）：
        //   xdotool 是按**窗口名**找窗口的，而 X11 的 `WM_NAME` 用的是
        //   **当前 locale 的编码** ⇒ CI 容器是 **C locale** ⇒ 中文标题
        //   **存不进去** ⇒ xdotool 搜不到 ⇒ 这两个冒烟在 CI 上必红
        //   （2026-12-13 实测：本地 `LC_ALL=C` 跑同样报「没找到窗口」）。
        //   ⇒ 这里给测试窗口起一个 **ASCII** 的名字，再按它搜。
        win.set_title(Some("pp-db-cell-edit-smoke"));
        pump(200);
        let winid = win_id("pp-db-cell-edit-smoke");
        assert!(!winid.is_empty(), "xdotool 没找到测试窗口");
        println!("窗口 id = {winid}");

        // ---- 某一格在**窗口坐标**里的位置（view 第 0 列是行号列 ⇒ name 是第 2 列）----
        let cell_pos = |view_col: usize, row: usize| -> (f64, f64) {
            let col = grid.view.columns()[view_col].clone();
            let path = gtk::TreePath::from_indices(&[row as i32]);
            let area = grid.view.background_area(Some(&path), Some(&col));
            let (wx, wy) = grid.view.convert_bin_window_to_widget_coords(area.x(), area.y());
            grid.view
                .translate_coordinates(
                    &win,
                    wx as f64 + 20.0,
                    wy as f64 + area.height() as f64 / 2.0,
                )
                .expect("换算坐标失败")
        };

        // ================= ① 短的那格 ⇒ **必须能行内编辑** =================
        //
        // ⚠️ **点两次**：GTK4 的 TreeView 里，**点已选中的那一行**才会把事件
        //   交给 cell area（第一次点只是选中）⇒ 第二次点才弹出行内编辑器。
        //   ⚠️ 两下之间**要隔开**（> 400ms）⇒ 别被当成双击（双击会走浮层）。
        let (nx, ny) = cell_pos(2, 0);
        println!("第 0 行 name 在窗口坐标 ({nx:.0}, {ny:.0})");
        click_at(&winid, nx, ny);
        pump(700);
        click_at(&winid, nx, ny);
        pump(700);

        let entry = find_entry(grid.view.upcast_ref::<gtk::Widget>());
        assert!(
            entry.is_some(),
            "**text 列里放得下的格点不开行内编辑器**（用户 2026-12-13 报的现象）"
        );
        let entry = entry.unwrap();
        println!("行内编辑器里的内容：{}", entry.text());
        assert_eq!(
            entry.text(),
            short_name,
            "行内编辑器里不是这一格原来的值"
        );
        println!("短文本格能行内编辑 ✓");

        // ---- 改一下 ⇒ 回写「待保存」 ----
        xdo(&["type", "--delay", "40", "abc"]);
        pump(300);
        xdo(&["key", "Return"]);
        pump(600);
        let edits = grid.pending_edits();
        println!("待保存的改动：{edits:?}");
        let got = edits
            .get(&0)
            .and_then(|m| m.get(&1))
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            got, "abc",
            "行内改完的值没有回写待保存（改了等于没改）"
        );
        println!("行内改值回写待保存 ✓");

        // ---- 改完的值**要显示出来**（只改那一格 ⇒ 也得刷到屏幕上）----
        assert_eq!(
            grid.model_text(0, 1),
            "abc",
            "改完的格子屏幕上还是老值"
        );
        println!("改完的格子里显示新值 ✓");

        // ================= ② 长的那格 ⇒ **不该**行内编辑 =================
        //
        // ⚠️ **那一格太窄**（被列宽截断）⇒ 行内编辑器看不清 ⇒ 走 ⓘ / 双击浮层。
        let (lx, ly) = cell_pos(2, 1);
        click_at(&winid, lx, ly);
        pump(700);
        click_at(&winid, lx, ly);
        pump(700);
        assert!(
            find_entry(grid.view.upcast_ref::<gtk::Widget>()).is_none(),
            "放不下的长文本格也弹了行内编辑器（那一格看不清）"
        );
        println!("长文本格不弹行内编辑器 ✓");

        // ---- ③ 双击放不下的格 ⇒ 仍然走「就地展开」浮层（没被改坏）----
        xdo(&[
            "mousemove",
            "--window",
            &winid,
            &format!("{lx:.0}"),
            &format!("{ly:.0}"),
        ]);
        pump(120);
        xdo(&["click", "--repeat", "2", "--delay", "120", "1"]);
        pump(600);
        assert!(
            dbui::result_expand_visible_now(&panel.st, tidx),
            "双击放不下的格没有就地展开（阶段 224 那条路被改坏了）"
        );
        println!("双击长文本仍能就地展开 ✓");
        xdo(&["key", "Escape"]);
        pump(400);

        // ================= ④ **编辑中点别处 ⇒ 那一格要被选中** =================
        //
        // ⚠️ **用户 2026-12-13 报**：「现在有个 cell 是编辑状态，我单击其他 cell，
        //   被单击的 cell 并没有被选中，而是编辑态的 cell 先变为了非编辑态并且
        //   被选中了。我必须再次单击我想选中的 cell 才能选中它。」
        // ⇒ **根因**：`edited` 信号是 GTK **结束编辑**时发的 ⇒ 它跑在 GTK
        //   那次**点击处理当中** ⇒ 以前这里 `rebuild_rows()`（**清空整个
        //   model 再重填**）把 GTK 正在算的**光标 / 选中**冲掉了。
        // ⇒ 现在**只更新那一格**（不动 model 结构）⇒ 选中状态不被冲掉。
        //
        // ---- 先让第 0 行那格重新进入编辑态 ----
        click_at(&winid, nx, ny);
        pump(700);
        click_at(&winid, nx, ny);
        pump(700);
        assert!(
            find_entry(grid.view.upcast_ref::<gtk::Widget>()).is_some(),
            "第 0 行那格没能重新进入编辑态（后面的用例没法做）"
        );
        println!("第 0 行又进编辑态了 ✓");

        // ---- 编辑中单击**第 1 行** ⇒ 第 1 行必须被选中 ----
        click_at(&winid, lx, ly);
        pump(900);
        let sel = grid.selected_display_rows();
        println!("编辑中点了第 1 行之后，选中的行 = {sel:?}");
        assert!(
            sel == vec![1],
            "编辑中单击别的格，**被点的那格没被选中**（用户 2026-12-13 报的现象）：{sel:?}"
        );
        assert!(
            find_entry(grid.view.upcast_ref::<gtk::Widget>()).is_none(),
            "编辑中点别的格，编辑态没收掉"
        );
        println!("编辑中点别处 ⇒ 被点的那格立刻选中 ✓");


        // ================= ⑤ **可编辑的值编辑器不许是灰块面** =================
        //
        // ⚠️ **用户 2026-12-13**：「灰色的编辑器感觉怪怪的，灰色一般是表示禁用吧？」
        // ⇒ 灰块面在本程序里 = 「一块**只读**的内容」⇒ 灰 ⇒ 看着像被禁用
        // ⇒ **能改的时候用内容面（白）**，只读的仍留灰 ⇒ 灰 = 只读、白 = 能改。
        //
        // ---- 点第 1 行（长文本 ⇒ 有 ⓘ）右侧的 ⓘ ⇒ 底部值编辑器 ----
        let tcol = grid.view.columns()[2].clone();
        let tpath = gtk::TreePath::from_indices(&[1]);
        let tarea = grid.view.background_area(Some(&tpath), Some(&tcol));
        let (twx, twy) = grid
            .view
            .convert_bin_window_to_widget_coords(tarea.x(), tarea.y());
        let (hint_tx, hint_ty) = grid
            .view
            .translate_coordinates(
                &win,
                twx as f64 + tarea.width() as f64 - 9.0,
                twy as f64 + tarea.height() as f64 / 2.0,
            )
            .expect("换算坐标失败");
        click_at(&winid, hint_tx, hint_ty);
        pump(800);
        let tpanel = dbui::result_value_panel_now(&panel.st, tidx).expect("应当能拿到值编辑器");
        assert!(tpanel.is_shown(), "点了 ⓘ 底部的「值编辑器」没出来");
        assert!(
            tpanel.editor_is_input_face(),
            "**可编辑的值编辑器还是灰块面**（看着像被禁用 —— 用户 2026-12-13 反馈）"
        );
        println!("可编辑的值编辑器用内容面（白），不再像被禁用 ✓");
        println!("\n全部通过 ✓");
        let _ = std::fs::remove_file(&db_ini);
        println!("db_cell_edit_smoke: OK");
        app.quit();
    });
    app.run_with_args::<&str>(&[]);
}
