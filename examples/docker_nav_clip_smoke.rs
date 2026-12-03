//! 阶段 215 冒烟：**左栏导航项在「三档密度」下都不许把中文削掉**。
//!
//! **背景**（用户 2026-12-03 报的「这台电脑上文字总是被从高度方向截断」）：
//! - 现象：侧栏「全部 / 运行中 / 已停止」这类**中文导航项**的**最后一横被削掉**
//!   （「全」的底横不见了）⇒ 看着像字被从**高度方向**砍了一刀；
//! - **真根因**（阶段 215 定位）：**两边的配置/字体不同**，不是代码回归：
//!   ① 本机 `~/.config/puttyplus/settings.ini` 存的是 `ui_font=small` ＋
//!      `density=xcompact`（最紧的一档）；
//!   ② 本机 `~/.config/fontconfig/conf.d/99-deepin.conf`（deepin 字体管理器
//!      生成）把 `sans-serif` 强制映射到**思源黑体** ⇒ 中文字形的
//!      ascent/descent 比公司电脑的中文回退字体（微软雅黑）大
//!      ⇒ **行盒更高** ⇒ 同样的高度这里装不下。
//!   ⇒ **修复在「标签的最小高度」**：`button label { min-height }`
//!     必须**盖过行盒**（1.65em）⇒ 取 **1.9em**（见 theme.rs 的说明）。
//!
//! **断言**（**不连远端**，直接建界面 ⇒ CI 跑得动）：
//! 1. **三档密度 × 三档界面字号**逐档跑（9 个组合，含用户本机的
//!    「小字号 × 超紧凑」）；
//! 2. 每个导航项的**文字分配高 ≥ 它的纯文字需要高**（分配不够 ⇒ 字被裁）；
//! 3. **分配高 ≥ 纯文字需要高 + 2px**（**要 2px 余量**）——
//!    ⚠️ **只判「≥ 需要高」会漏**：真实程序里差的就是那 0.7px
//!    （行盒 22px ＋ 最小高度 21.3px ⇒ 底下一横被切）；
//! 4. **按钮分配高 ≥ 纯文字需要高 × 1.32**（阶段 214 实测的**放行线**：
//!    2.0em ⇒ 1.23 倍挡在外面，2.1em ⇒ 1.32 倍才完整）。
//!
//! ⚠️ **判据必须用「纯文字高度」（墨迹底）**：拿 `measure()` 的自然高去比
//!    会**假红** —— CSS 的 `min-height` 会**顶替**标签的自然高度
//!    （阶段 215 实测：1.9em ⇒ measure 报 23px，而纯文字只有 20px）。
//!
//! **看图**（可选）：设环境变量 PP_DOCKER_SHOT=<前缀> ⇒ 每档存一张整屏 PNG。
//!
//! 运行（无桌面时用 xvfb-run）：
//!   xvfb-run -a cargo run --example docker_nav_clip_smoke

use gtk::prelude::*;
use puttyplus::args::ConnOptions;
use puttyplus::density::Density;
use puttyplus::panel::{SftpPanel, dockerui};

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

/// 截整屏（用 ImageMagick 的 import —— GTK4 自己没有「存图」的 API）。
fn shoot_screen(path: &str) -> bool {
    std::process::Command::new("import")
        .args(["-window", "root", path])
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn main() {
    // ⚠️ **隔离配置目录**（不许写用户真实的 settings.ini）。
    let root = std::env::temp_dir().join(format!("pp_navclip_smoke_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let cfg = root.join("config");
    std::fs::create_dir_all(&cfg).unwrap();
    unsafe {
        for key in [
            "PUTTYPLUS_SETTINGS_INI",
            "PUTTYPLUS_CONN_INI",
            "PUTTYPLUS_DB_INI",
            "PUTTYPLUS_HIST_INI",
            "PUTTYPLUS_COLS_INI",
            "PUTTYPLUS_RECENT_INI",
            "PUTTYPLUS_VAULT",
        ] {
            std::env::remove_var(key);
        }
        std::env::set_var("XDG_CONFIG_HOME", &cfg);
    }

    gtk::init().expect("gtk init");
    puttyplus::theme::apply(puttyplus::theme::Theme::Light);
    // ⚠️ **密度 CSS 必须自己装上**（阶段 215 实测踩坑）：
    //   主程序启动时走 density::load_saved() ⇒ 里面调了 install()；
    //   **冒烟不调它 ⇒ 紧凑/超紧凑的 CSS 压根没装** ⇒
    //   apply_density() 挂上去的类**什么也不改** ⇒
    //   三档量出来的数字**一模一样**（假绿）。
    puttyplus::density::install();

    let panel = SftpPanel::new(&ConnOptions::default());
    dockerui::ensure(&panel.st);
    let page = dockerui::page_for_test(&panel.st).expect("应当有容器页");

    let win = gtk::Window::new();
    win.set_title(Some("侧栏导航项削字冒烟"));
    win.set_default_size(1400, 820);
    win.set_child(Some(&page));
    win.present();
    pump(400);

    let shot_prefix = std::env::var("PP_DOCKER_SHOT").ok();

    // ⚠️ **把真实的主题 CSS 导出来**（排查用）：
    //   主题 CSS 里有 @pp_* 变量 ⇒ 只有 css_text() 拼好的那份才是真的。
    if let Ok(path) = std::env::var("PP_DUMP_CSS") {
        if let Some(css) = puttyplus::theme::css_text(puttyplus::theme::Theme::Light) {
            let _ = std::fs::write(&path, css);
            println!("主题 CSS → {path}");
        }
        let dpath = path.replace(".css", ".density.css");
        let _ = std::fs::write(&dpath, puttyplus::density::all_css_text());
        println!("密度 CSS → {dpath}");
    }

    // ⚠️ **逐档跑**（阶段 215）：标准 / 紧凑 / 超紧凑**每一档都要量**，
    //   而且**字号档位也要一起跑** ⇒ 必须按实测放行线逐组合验。
    let fonts = puttyplus::density::UiFont::ALL;
    for f in fonts {
        puttyplus::density::apply_ui_font(f);
        for d in Density::ALL {
            puttyplus::density::apply_density(d);
            pump(300);

            let fits = dockerui::nav_item_text_fit_for_test(&panel.st);
            let heights = dockerui::nav_item_heights_for_test(&panel.st);
            assert!(!fits.is_empty(), "侧栏导航项一个都没有 ⇒ 断言没有意义");
            assert_eq!(
                fits.len(),
                heights.len(),
                "两个钩子返回的项数对不上 ⇒ 断言的前提坏了"
            );
            println!("── 密度 {d:?}｜界面字号 {f:?} ──");
            for ((label, alloc, need), (_, btn_alloc, _, _, _, _)) in fits.iter().zip(heights.iter()) {
                println!(
                    "  导航项 {label:?}：文字 分配 {alloc}px｜需要 {need}px｜余量 {}px｜按钮 分配 {btn_alloc}px",
                    alloc - need
                );
                assert!(
                    *alloc >= *need,
                    "❌ 密度 {d:?}／字号 {f:?}：侧栏导航项「{label}」的文字被压扁了：分配 {alloc}px < 纯文字需要 {need}px ⇒ 字会被裁掉"
                );
                assert!(
                    *alloc >= *need + 2,
                    "❌ 密度 {d:?}／字号 {f:?}：侧栏导航项「{label}」余量不足：分配 {alloc}px 只比纯文字需要 {need}px 多 {}px（要 2px）⇒ 差那 0.7px 就够把底下一横切掉",
                    alloc - need
                );
                assert!(
                    *btn_alloc * 25 >= *need * 33,
                    "❌ 密度 {d:?}／字号 {f:?}：侧栏导航项「{label}」太挤了：按钮分配 {btn_alloc}px 不到纯文字需要 {need}px 的 1.32 倍 ⇒ 中文底下一横会被削掉"
                );
            }

            if let Some(prefix) = &shot_prefix {
                let path = format!("{prefix}-nav-{}-{}.png", d.key(), f.key());
                println!("  存图 → {path}（{}）", shoot_screen(&path));
            }
        }
    }

    puttyplus::panel::shutdown(&panel.st);
    drop(panel);
    let _ = std::fs::remove_dir_all(&root);
    println!("docker nav clip smoke ok");
}
