//! 阶段 211 冒烟：容器表的「**双行名称格**」**不许把第二行切一半**。
//!
//! **背景**（用户 2026-11-30 报「红框框出来的字都没显示全」）：
//! 像素统计（用户自己的截图）确认 —— 容器表第 0 行的第二行「4 个容器」
//! 只画了 **7 行**（正常 12 行）⇒ **被行的下边界切掉了**。
//!
//! **根因**：渲染器的「**测量**」与「**绘制**」各算各的 ⇒
//! 测量算成 32px、绘制实际要 37px ⇒ 差出来的 5px 全从第二行头上砍。
//!
//! **断言**（**不连远端**，本地造一张只有「名称列」的树）：
//! 1. **真的画过了**（`draw_count`）—— 不然「余量」是空数据，会伪装成通过；
//! 2. ⚠️ **最差余量 ≥ 0** —— 余量 = 格子底 − 内容底；**负数就是被切**；
//! 3. **行高够两行**（格子高 ≥ 两行所需高度）—— 钉的是「量得准」；
//! 4. ⚠️ **中文第二行也算数** —— 「4 个容器」是 CJK，它的行高比拉丁高
//!    ⇒ 参考文字里必须带中文（否则参考值偏小 ⇒ 又切一次）。
//!
//! 运行（无桌面时用 xvfb-run）：
//!   xvfb-run -a cargo run --example avatar_cell_smoke

#![allow(deprecated)] // 跟主程序一致（TreeView/TreeStore）

use gtk::prelude::*;
use puttyplus::panel::avatarcell::{AvatarCellRenderer, two_line_height};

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

/// 一行要画的东西：**名字 / 第二行（tag）/ 是不是项目行（加粗）**。
struct Row {
    name: &'static str,
    tag: &'static str,
    bold: bool,
}

fn main() {
    // ⚠️ **设置文件指到临时文件**（别碰用户真的配置）。
    let ini = std::env::temp_dir().join(format!("pp-avatar-cell-{}.ini", std::process::id()));
    let _ = std::fs::remove_file(&ini);
    unsafe { std::env::set_var("PUTTYPLUS_SETTINGS_INI", &ini) };
    gtk::init().expect("gtk init");
    puttyplus::theme::apply(puttyplus::theme::Theme::Light);
    // ⚠️ **跑在「超紧凑」档**（用户 2026-11-30 那台机器就是这个档：
    //   实测行高 32px ＝ 字体高 19 ＋ 写死的 11 ＋ 留白 2 ⇒ 每边 1px）。
    //   ⇒ 留白最小 ⇒ **最挑** ⇒ 标准档能被下留白盖住的问题，在这里露出来。
    puttyplus::density::install();
    puttyplus::density::apply_density(puttyplus::density::Density::ExtraCompact);

    let rows = vec![
        // ⚠️ **中文第二行**（用户那张截图里的 compose 项目行就是它：
        //   「4 个容器」）⇒ CJK 的行高比拉丁高 ⇒ 最容易把行撑破。
        Row {
            name: "eng_tut",
            tag: "4 个容器",
            bold: true,
        },
        Row {
            name: "eng_tut-backend-1",
            tag: "eng_tut-backend-1:latest",
            bold: false,
        },
        Row {
            name: "solo",
            tag: "",
            bold: false,
        },
        // ⚠️ **中文名字**（容器名带中文时，第一行也更高）
        Row {
            name: "数据库",
            tag: "postgres:16",
            bold: false,
        },
    ];

    // ---- 造一张只有「名称列」的树 ----
    let store = gtk::TreeStore::new(&[glib::Type::STRING, glib::Type::STRING]);
    let view = gtk::TreeView::new();
    view.set_model(Some(&store));
    let ar = AvatarCellRenderer::new();
    let col = gtk::TreeViewColumn::new();
    col.set_title("名称");
    col.set_resizable(true);
    col.pack_start(&ar, false);
    col.set_cell_data_func(&ar, move |_c, cell, model, iter| {
        let a = cell
            .downcast_ref::<AvatarCellRenderer>()
            .expect("名称列的渲染器必须是 AvatarCellRenderer");
        let n: String = model.get(iter, 0);
        let t: String = model.get(iter, 1);
        a.set_name(n.clone());
        a.set_tag(t.clone());
        a.set_bold(n.ends_with("tut"));
        a.set_avatar_color(puttyplus::uikit::avatar_color(&n));
    });
    view.append_column(&col);
    for r in &rows {
        let it = store.append(None);
        store.set(&it, &[(0, &r.name), (1, &r.tag)]);
    }

    let win = gtk::Window::new();
    win.set_default_size(520, 360);
    let scroll = gtk::ScrolledWindow::new();
    scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    scroll.set_child(Some(&view));
    win.set_child(Some(&scroll));
    win.present();
    pump(700);

    // ---- 断言 ----
    let need = two_line_height(&view);
    println!("[冒烟] 两行需要高度={need}px｜实际格子高={}px", ar.last_cell_height());
    println!(
        "[冒烟] 画了 {} 格｜最大溢出={}px｜最差余量={}",
        ar.draw_count(),
        ar.worst_overflow(),
        ar.worst_slack()
    );

    assert!(
        ar.draw_count() >= rows.len() as u32,
        "只画了 {} 格（应 ≥ {}）⇒ 没真画出来，断言没有意义",
        ar.draw_count(),
        rows.len()
    );
    // ⚠️ **判据是「溢出量」而不是「余量」**：余量被安全网兜着（恒 ≥ 0）
    //   ⇒ 拿它当判据会**掩盖**「行高量小了」⇒ 断言会永远绿。
    assert!(
        ar.worst_overflow() == 0,
        "❌ 第二行本来会被切：溢出 {}px（内容底 − 格子底）⇒ 行高量小了",
        ar.worst_overflow()
    );
    assert!(
        ar.worst_slack() >= 0,
        "❌ 内容画到了格子外面：余量 {}px",
        ar.worst_slack()
    );
    assert!(
        ar.last_cell_height() >= need,
        "❌ 行高 {}px < 两行需要的 {need}px ⇒ 装不下",
        ar.last_cell_height()
    );

    // ⚠️ **参考文字必须含中文** ⇒ CJK 的第二行才装得下。
    //    这一条是「反向验证」的锚：把 REF_TEXT 里的「汉」去掉 ⇒
    //    上面那条「最差余量」当场变负（中文行被切）。
    println!("[冒烟] ✅ 双行名称格：第二行完整，没被行边界切");

    if let Ok(base) = std::env::var("PP_SHOT") {
        let out = format!("{base}-avatar-cell.png");
        let _ = std::process::Command::new("import")
            .args(["-window", "root", &out])
            .status();
        println!("[冒烟] 截图 {out}");
    }
}
