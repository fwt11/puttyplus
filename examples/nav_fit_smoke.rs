//! 阶段 211 冒烟：侧栏的「**字装得下吗**」（矮窗口 ＋ 大字号 ＋ 超紧凑）。
//!
//! **背景**（用户 2026-11-30 报「红框框出来的字都没显示全」）：
//! 侧栏被列进了那张截图 ⇒ 得查一遍「侧栏的字会不会被裁」。
//! ⚠️ **查完的结论：当时并没有被裁**（像素统计：侧栏各处文字 12～13 行
//!    墨迹，完整）⇒ 本冒烟是**回归护栏**：钉住「以后也不许被裁」。
//!
//! ⚠️ **最挑的组合**（本冒烟就按这个跑）：
//! - **矮窗口**（420px，可用 `PP_NAV_H` 调）⇒ GTK 开始压缩侧栏；
//! - **大字号**（1.15×）⇒ 文字变高 ⇒ 更容易装不下；
//! - **超紧凑**（留白每边 1px）⇒ 留白最少 ⇒ 最没有余地。
//!
//! **断言**（**不连远端**）：
//! 1. **每个导航项 / 分组标题的「分配高度 ≥ 墨迹底」**
//!    ⇒ 字没被裁（这是结构不变式，不靠肉眼）；
//! 2. ⚠️ **判据用「墨迹底」不用「布局高」**：布局高含上下留白（leading），
//!    留白被挤掉**不影响字看不看得见** ⇒ 拿布局高当判据会**误报**。
//!
//! 运行（无桌面时用 xvfb-run）：
//!   xvfb-run -a cargo run --example nav_fit_smoke

use gtk::prelude::*;
use puttyplus::args::ConnOptions;
use puttyplus::panel::{SftpPanel, dockerui, subtabs};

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

fn main() {
    // ⚠️ **隔离配置**（不许碰用户真的 settings.ini）。
    let root = std::env::temp_dir().join(format!("pp-navfit-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    unsafe {
        std::env::set_var("PUTTYPLUS_SETTINGS_INI", root.join("settings.ini"));
        std::env::set_var("XDG_CONFIG_HOME", root.join("config"));
    }

    gtk::init().expect("gtk init");
    puttyplus::theme::apply(puttyplus::theme::Theme::Light);
    // ⚠️ **最挑的组合**：大字号 ＋ 超紧凑。
    puttyplus::density::install();
    puttyplus::density::apply_ui_font(puttyplus::density::UiFont::Large);
    puttyplus::density::apply_density(puttyplus::density::Density::ExtraCompact);

    let panel = SftpPanel::new(&ConnOptions::default());
    *panel.st.sub_tabs.borrow_mut() = Some(subtabs::SubTabs::new());
    dockerui::ensure(&panel.st);
    pump(200);
    let page = dockerui::page_for_test(&panel.st).expect("应当有容器页");

    let win = gtk::Window::new();
    win.set_title(Some("侧栏文字冒烟（矮窗口）"));
    let h: i32 = std::env::var("PP_NAV_H")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(420);
    win.set_default_size(1200, h);
    win.set_child(Some(&page));
    win.present();
    pump(800);

    let fits = dockerui::nav_text_fit_for_test(&panel.st);
    assert!(!fits.is_empty(), "侧栏一个导航项都没有 ⇒ 断言没意义");
    for (text, alloc, need, ok) in &fits {
        println!("[冒烟] {text:?}：分配 {alloc}px｜文字要 {need}px｜装得下={ok}");
    }
    let bad: Vec<_> = fits.iter().filter(|(_, _, _, ok)| !ok).collect();
    assert!(
        bad.is_empty(),
        "❌ 有 {} 处字被裁了（分配高度 < 文字需要高度）：{:?}",
        bad.len(),
        bad.iter().map(|(t, a, n, _)| (t, a, n)).collect::<Vec<_>>()
    );

    println!("[冒烟] ✅ 侧栏 {} 处文字全部装得下，没被裁", fits.len());

    if let Ok(base) = std::env::var("PP_SHOT") {
        let out = format!("{base}-nav-fit.png");
        let _ = std::process::Command::new("import")
            .args(["-window", "root", &out])
            .status();
        println!("[冒烟] 截图 {out}");
    }
}
