//! 阶段 215：**全树「削字」守门** —— 容器页里**每一个**标签都量一遍，
//! 谁被压到装不下自己的字，就红。
//!
//! **为什么要它（而不是只盯左栏导航项）**：阶段 214／215 的断言只管
//! `.pp-nav-item` 一个控件 ⇒ 用户说的「文字总是被从高度方向截断」
//! 若发生在**别处**（分组标题、状态行、卡片、按钮…），那些断言**一条都抓不到**
//! ⇒ 用户 2026-12-03 的原话「**文字总是**被从高度方向截断」就是这么漏过去的。
//! ⇒ 这个守门**不假设位置**：遍历整棵控件树 ⇒ 谁被裁就报谁。
//!
//! **判据（「墨迹底」而不是布局高）**：GTK4 会把标签画在自己的分配范围内，
//! 分配范围比文字**布局高**矮时，超出的部分**直接裁掉**（不缩字、不换行）
//! ⇒ 用户看到的就是「字被从高度方向砍了一刀」。
//! ⚠️ **但布局高里含上下留白（leading）**：留白被挤掉**不影响字看不看得见**
//!   ⇒ 拿布局高当判据会**误报**（阶段 214 踩过：差 18px 的那一堆全是误报）。
//! ⇒ 真正要看的是**墨迹底**（ink 的下沿）落在哪儿 —— 跟
//!   `dockerui.rs` 的 `label_text_height()` 同款算法。
//! ⚠️ **还要算上 yalign**：居中（0.5）的标签整体下移了半行 ⇒ 墨迹底要加这个偏移。
//!
//! **覆盖**：三档密度 × 三档界面字号 × 三种窗口高度
//! ⇒ 「窗口矮 ⇒ GTK 压缩控件 ⇒ 削字」这条（uikit.rs 的 NavItem 注释里写着）
//! 也能被扫出来。
//!
//! **不连远端** ⇒ CI 跑得动。
//!
//! 运行：
//!   xvfb-run -a cargo run --example text_clip_smoke

use gtk::prelude::*;
use puttyplus::args::ConnOptions;
use puttyplus::density::{Density, UiFont};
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

/// 收集控件树里所有 Label。
fn labels_of(w: &gtk::Widget, out: &mut Vec<gtk::Label>) {
    let mut cur = w.first_child();
    while let Some(c) = cur {
        if let Some(l) = c.downcast_ref::<gtk::Label>() {
            out.push(l.clone());
        }
        labels_of(&c, out);
        cur = c.next_sibling();
    }
}

/// 标签的「类路径」：父链上的类名 ⇒ 报出来才知道是谁被削了。
fn path_of(l: &gtk::Label) -> String {
    let mut v: Vec<String> = Vec::new();
    let mut p = l.parent().and_then(|p| p.parent());
    let mut guard = 0;
    while let Some(w) = p {
        guard += 1;
        if guard > 12 {
            break;
        }
        let cls: Vec<String> = w.css_classes().iter().map(|c| c.to_string()).collect();
        let kind = w.widget_name();
        v.push(if cls.is_empty() {
            kind.to_string()
        } else {
            format!("{kind}.{}", cls.join("."))
        });
        p = w.parent();
    }
    v.reverse();
    v.join(" > ")
}

/// 一个标签的**墨迹底**离它的分配范围下沿还差多少（负数 ⇒ 被裁）。
///
/// ⚠️ **为什么要用「墨迹底」而不是布局高**（阶段 214／215 踩过）：
///   布局高含上下留白（leading），留白被挤掉**不影响字看不看得见**
///   ⇒ 拿布局高当判据 ⇒ 一次就误报一堆（差 18px 的其实好好的）。
fn ink_slack(l: &gtk::Label) -> Option<i32> {
    let alloc = l.height();
    if alloc <= 0 {
        return None; // 没布局（不可见）
    }
    let layout = l.create_pango_layout(Some(&l.text()));
    let (ink, logical) = layout.pixel_extents();
    let layout_h = logical.height();
    let ink_bottom = ink.y() + ink.height();
    // ⚠️ **yalign 决定墨迹落在哪儿**：居中（0.5）时整体下移半行。
    let yalign = l.yalign() as f64;
    let offset = (((1.0 - yalign) * (alloc as f64 - layout_h as f64)) / 2.0).max(0.0);
    Some(alloc - (offset as i32 + ink_bottom))
}

fn main() {
    // ⚠️ **隔离配置目录**（不许写用户真实的 settings.ini）。
    let root = std::env::temp_dir().join(format!("pp_clipsmoke_{}", std::process::id()));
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
    // ⚠️ **密度 CSS 必须自己装上**（跟 docker_nav_clip_smoke 同款踩坑）：
    //   主程序启动时走 density::load_saved() ⇒ 里面调了 install()；
    //   冒烟不调它 ⇒ 紧凑/超紧凑的 CSS 压根没装 ⇒ 挂上去的类什么也不改
    //   ⇒ 三档量出来的数字**一模一样**（假绿）。
    puttyplus::density::install();

    let panel = SftpPanel::new(&ConnOptions::default());
    dockerui::ensure(&panel.st);
    let page = dockerui::page_for_test(&panel.st).expect("应当有容器页");

    let win = gtk::Window::new();
    win.set_title(Some("削字守门"));
    win.set_child(Some(&page));
    win.present();

    // ⚠️ **窗口高度也要扫**：窗口矮 ⇒ GTK 压缩控件 ⇒ 削字
    //   （uikit.rs 的 NavItem 注释里就写着这条）。
    let heights = [820i32, 600, 420];
    let mut bad = 0usize;
    let mut tightest: Option<(i32, String, i32)> = None; // (余量, 文字, 分配高)

    for f in UiFont::ALL {
        puttyplus::density::apply_ui_font(f);
        for d in Density::ALL {
            puttyplus::density::apply_density(d);
            for h in heights {
                win.set_default_size(1400, h);
                pump(250);

                let mut labels = Vec::new();
                labels_of(&page, &mut labels);
                assert!(!labels.is_empty(), "一个标签都没扫到 ⇒ 断言没有意义");

                let mut hits = 0usize;
                for l in &labels {
                    let Some(slack) = ink_slack(l) else { continue };
                    if slack < tightest.as_ref().map(|t| t.0).unwrap_or(i32::MAX) {
                        tightest = Some((slack, l.text().to_string(), l.height()));
                    }
                    if slack < 0 {
                        hits += 1;
                        println!(
                            "   [X] 「{}」分配 {}px ⇒ 墨迹底超出 {}px | {}",
                            l.text(),
                            l.height(),
                            -slack,
                            path_of(l)
                        );
                    }
                }
                println!(
                    "-- 密度 {d:?} | 字号 {f:?} | 窗口高 {h}px : 标签 {} 个，被裁 {} 个",
                    labels.len(),
                    hits
                );
                bad += hits;
            }
        }
    }

    match &tightest {
        Some((m, t, a)) => println!("余量最紧的一处：「{t}」分配 {a}px，余量 {m}px"),
        None => println!("没有量到任何标签"),
    }

    puttyplus::panel::shutdown(&panel.st);
    drop(panel);
    let _ = std::fs::remove_dir_all(&root);

    assert_eq!(
        bad, 0,
        "❌ 容器页有 {bad} 处文字被从高度方向裁掉了（墨迹底超出分配范围）"
    );
    println!("text clip smoke ok：容器页没有一个标签被削字");
}
