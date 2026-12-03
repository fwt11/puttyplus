//! 阶段 215 冒烟：**左栏导航项在「三档密度」下都不许把中文削掉**。
//!
//! **背景**（用户 2026-12-02 报的「这台电脑上文字总是被从高度方向截断」）：
//! - 现象：侧栏「全部 / 运行中 / 已停止」这类**中文导航项**的**最后一横被削掉**
//!   （「全」的底横、「止」的底横不见了）⇒ 看着像字被从**高度方向**砍了一刀；
//! - 公司的电脑**没有**这个问题 ⇒ 两边**配置文件不同**（阶段 215 定位）：
//!   ① 本机 `~/.config/puttyplus/settings.ini` 存的是 `ui_font=small` ＋
//!      `density=xcompact`（最紧的一档）；公司电脑是默认的正常档；
//!   ② 本机 `~/.config/fontconfig/conf.d/99-deepin.conf`（deepin 字体管理器
//!      生成）把 `sans-serif` 强制映射到**思源黑体**，其中文字形的
//!      ascent/descent 比公司电脑的中文回退字体（微软雅黑）大 ⇒ 同样
//!      的高度这边装不下。**同一份代码、不同的本机配置** ⇒ 不是代码回归。
//! - ⚠️ **阶段 214 的断言只跑了「标准密度」**（docker_actioncol_smoke
//!   只调 theme::apply，**没调 density::apply_density**）
//!   ⇒ 而用户默认是**紧凑**、这次实际是**超紧凑** ⇒ 那两档**从没被断言过**
//!   ⇒ 缺陷从缝里漏了过去。
//! - ⚠️ **阶段 215 实测**：超紧凑档三档字号的「按钮分配高／文字自然高」
//!   只有 1.30／1.32／1.32 倍，正好压在放行线 1.32 上；其余档位 ≥1.35
//!   ⇒ 用户那台「小字号 × 超紧凑」是唯一的 1.30（临界值还被 GTK 分配
//!   再吃掉约 2px）⇒ 把三档 `min-height` 统一抬到 2.4em，留足余量。
//!
//! **断言**（**不连远端**，直接建界面 ⇒ CI 跑得动）：
//! 1. **三档密度 × 三档界面字号**逐档跑（9 个组合，含用户本机的
//!    「小字号 × 超紧凑」）；
//! 2. 每个导航项的**文字标签分配高 ≥ 它自己的自然高**
//!    （分配不够 ⇒ 字被裁）；
//! 3. **按钮分配高 ≥ 文字自然高 × 1.32**（阶段 214 实测的**放行线**：
//!    2.0em ⇒ 1.23 倍挡在外面，2.1em ⇒ 1.32 倍才完整）。
//!    ⚠️ 阶段 214 里用的是 1.25，**比放行线还松** ⇒ 超紧凑档 1.30
//!    假绿漏了过去；这里按实测值收紧。
//! 4. **三档的行高必须单调**（紧凑/超紧凑不许比标准档高）。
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

    // ⚠️ **把真实的主题 CSS 导出来**（阶段 215 排查用）：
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
    //   而且**字号档位也要一起跑**（小/中/大）⇒
    //   GTK 实际分配给按钮的高度恒比 CSS min-height 少约 2px，
    //   字号越小这 2px 占的比例越大 ⇒ 余量倍数越低（本机 small 档
    //   只有 1.30 倍）⇒ 必须按实测放行线 1.32 逐组合验，不能只看
    //   某一个「标准密度 + 默认字号」。
    let mut heights_by_density: Vec<(Density, i32)> = Vec::new();
    let fonts = puttyplus::density::UiFont::ALL;
    for f in fonts {
    puttyplus::density::apply_ui_font(f);
    for d in Density::ALL {
        puttyplus::density::apply_density(d);
        pump(300);

        let navs = dockerui::nav_item_heights_for_test(&panel.st);
        assert!(!navs.is_empty(), "侧栏导航项一个都没有 ⇒ 断言没有意义");
        println!("── 密度 {d:?}｜界面字号 {f:?} ──");
        let mut min_alloc = i32::MAX;
        for (label, alloc, min_h, nat_h, text_alloc, text_nat) in &navs {
            println!(
                "  导航项 {label:?}：按钮 分配 {alloc}px｜最小 {min_h}px｜自然 {nat_h}px｜文字 分配 {text_alloc}px｜自然 {text_nat}px"
            );
            assert!(
                *text_alloc >= *text_nat,
                "❌ 密度 {d:?}：侧栏导航项「{label}」的文字被压扁了：分配 {text_alloc}px < 自然 {text_nat}px ⇒ 字会被裁掉"
            );
            assert!(
                *alloc * 25 >= *text_nat * 33,
                "❌ 密度 {d:?}／字号 {f:?}：侧栏导航项「{label}」太挤了：分配 {alloc}px 不到文字自然高 {text_nat}px 的 1.32 倍 ⇒ 中文底下一横会被削掉"
            );
            min_alloc = min_alloc.min(*alloc);
        }
        heights_by_density.push((d, min_alloc));

        if let Some(prefix) = &shot_prefix {
            let path = format!("{prefix}-nav-{}-{}.png", d.key(), f.key());
            println!("  存图 → {path}（{}）", shoot_screen(&path));
        }
    }
    }

    // ⚠️ **三档必须单调**：超紧凑不许比紧凑高，紧凑不许比标准高。
    let by = |d: Density| {
        heights_by_density
            .iter()
            .find(|(k, _)| *k == d)
            .map(|(_, v)| *v)
            .unwrap_or(0)
    };
    assert!(
        by(Density::ExtraCompact) <= by(Density::Compact),
        "❌ 超紧凑档的导航项比紧凑档还高（{} > {}）",
        by(Density::ExtraCompact),
        by(Density::Compact)
    );
    assert!(
        by(Density::Compact) <= by(Density::Normal),
        "❌ 紧凑档的导航项比标准档还高（{} > {}）",
        by(Density::Compact),
        by(Density::Normal)
    );

    puttyplus::panel::shutdown(&panel.st);
    drop(panel);
    let _ = std::fs::remove_dir_all(&root);
    println!("docker nav clip smoke ok");
}
