//! 阶段 224 冒烟：**列多时出横向滚动条**（用户 2026-12-12 报「所有列都压缩了，
//! 横向没有滚动条」）。
//!
//! **不连真库**——纯界面验证（造一个 12 列的结果表）。
//!
//! 验三件事：
//! 1. **每列都不低于可读下限**（100px）——不许再压成「一个字的省略号」；
//! 2. **列宽总和超出视口** ⇒ 横向滚动条**出场**（老策略缩到恰好等于视口 ⇒
//!    滚动条永远不出现 ⇒ 列一多就全被压扁）；
//! 3. **GTK 自己认为需要横向滚动**（调整量的 `upper - lower > page_size`）——
//!    ⚠️ 断言的是**调整量**（外部可见的量），不是「我们调了几次 API」
//!    （AGENTS.md 规则 11：断言要选与实现无关的度量）。
//!
//! 另外顺带验：**一个超长文本列不会吃掉整行宽度**（自然宽封顶 280px）。
//!
//! 用法（无桌面时用 xvfb-run）：
//!   xvfb-run -a cargo run --example db_hscroll_smoke

#![allow(deprecated)] // 结果表沿用 TreeView/ListStore（与主程序一致）

use gtk::prelude::*;
use puttyplus::backend::dbmeta::ColType;
use puttyplus::panel::dbgrid::{self, GridData};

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

/// 横向滚动条是不是**可见**（ScrolledWindow 的内部子控件）。
fn hscrollbar_visible(sw: &gtk::ScrolledWindow) -> Option<bool> {
    let mut child = sw.first_child();
    while let Some(c) = child {
        if let Some(sb) = c.downcast_ref::<gtk::Scrollbar>() {
            if sb.orientation() == gtk::Orientation::Horizontal {
                return Some(sb.is_visible());
            }
        }
        child = c.next_sibling();
    }
    None
}

fn main() {
    let app = gtk::Application::builder()
        .application_id("x.y.PpDbHScroll")
        .build();
    app.connect_activate(|app| {
        puttyplus::theme::apply(puttyplus::theme::Theme::Dark);
        let grid = dbgrid::DbGrid::new();

        // ---- 12 列：其中一列是很长的文本 ----
        let ncols = 12usize;
        let mut columns: Vec<String> = Vec::new();
        let mut types: Vec<ColType> = Vec::new();
        for i in 0..ncols {
            columns.push(format!("col{i}"));
            types.push(if i == 3 { ColType::Text } else { ColType::Text });
        }
        // 一行：第一列很短，第 4 列（col3）是很长的文本 ⇒
        // 它**不许**把别的列全压扁（自然宽封顶 280px）。
        let mut row: Vec<Option<String>> = Vec::new();
        for i in 0..ncols {
            if i == 3 {
                row.push(Some("很长的文本".repeat(60)));
            } else {
                row.push(Some(format!("v{i}")));
            }
        }
        grid.set_data(GridData {
            columns,
            types,
            rows: vec![row],
            pk: vec![0],
        });

        let win = gtk::ApplicationWindow::builder()
            .application(app)
            .title("阶段 224 横向滚动冒烟")
            .default_width(900)
            .default_height(320)
            .build();
        let sw = gtk::ScrolledWindow::new();
        sw.set_policy(gtk::PolicyType::Automatic, gtk::PolicyType::Automatic);
        sw.set_vexpand(true);
        sw.set_child(Some(&grid.view));
        win.set_child(Some(&sw));
        win.present();
        pump(900);

        let widths = grid.column_widths();
        let avail = grid.view.width();
        let sum: i32 = widths.iter().sum();
        println!("视口宽 {avail} / 列宽 {widths:?} / 合计 {sum}");

        // ---- ① 每列都不低于可读下限 ----
        //
        // ⚠️ **第 0 列是行号列**（Excel 式，固定 56px）⇒ 只管**数据列**。
        for (i, w) in widths.iter().enumerate().skip(1) {
            assert!(
                *w >= 100,
                "第 {i} 列只有 {w}px（< 100）⇒ 又被压成省略号了：{widths:?}"
            );
        }
        assert_eq!(
            widths[0], 56,
            "行号列的宽度应当还是 56px（Excel 那样窄窄一条）：{widths:?}"
        );

        // ---- ② 列宽总和超出视口 ⇒ 滚动条出场 ----
        assert!(
            sum > avail,
            "列宽合计 {sum} 没超出视口 {avail} ⇒ 横向滚动条不会出来：{widths:?}"
        );

        // ---- ③ GTK 自己认为需要横向滚动（外部可见的量）----
        let adj = grid
            .view
            .hadjustment()
            .expect("网格在 ScrolledWindow 里 ⇒ 该有横向调整量");
        let upper = adj.upper();
        let lower = adj.lower();
        let page = adj.page_size();
        println!("横向调整量：lower={lower} upper={upper} page={page}");
        assert!(
            upper - lower > page,
            "GTK 认为不需要横向滚动（upper={upper} lower={lower} page={page}）"
        );

        // ---- ④ 滚动条控件本身也可见 ----
        match hscrollbar_visible(&sw) {
            Some(v) => {
                println!("横向滚动条可见：{v}");
                assert!(v, "横向滚动条没露出来（列一多就全被压扁的老症状）");
            }
            None => println!("没找到横向滚动条控件（跳这条断言）"),
        }

        // ---- 截图 ----
        let _ = std::fs::remove_file("/tmp/db_hscroll.png");
        let st = std::process::Command::new("/usr/bin/scrot")
            .arg("-o")
            .arg("/tmp/db_hscroll.png")
            .status();
        println!("截图 /tmp/db_hscroll.png：{st:?}");

        println!("db_hscroll_smoke: OK");
        app.quit();
    });
    app.run_with_args::<&str>(&[]);
}