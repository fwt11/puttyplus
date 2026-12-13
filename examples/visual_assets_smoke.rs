//! 阶段 223 冒烟：**随包视觉资源真的被用上了吗**。
//!
//! ## 为什么要有这个冒烟
//!
//! 「跨平台视觉统一」这件事最容易**假绿**的地方在于：
//! 字体写进了 CSS，但**系统里没有那个字体** ⇒ Pango 静默回退 ⇒
//! 界面看着跟以前一模一样，测试却全绿。
//!
//! ⇒ 这里断言的是「**真的加载到了**」，不是「配置写对了」：
//! - 六个字体文件**真的存在**（不是「路径算对了」）；
//! - Pango 的字体映射里**真的能取到**这三个字体族；
//! - 随包图标主题**真的被 GTK 用上了**，且**全部 93 个图标都能取到**
//!   （少一个就是缺图占位符）；
//! - 固定主题的 CSS **真的**写着随包字体族；
//! - **负面对照**：把字体目录指到空目录 ⇒ 必须观察到「没加载」
//!   （否则会因为本机恰好装了 Noto 而假绿）。
//!
//! ## 用法
//!
//! ```bash
//! cargo run --example visual_assets_smoke
//! ```

use gtk::prelude::*;

fn ok(msg: &str) {
    println!("[ OK ] {msg}");
}

fn die(msg: &str) -> ! {
    eprintln!("[FAIL] {msg}");
    std::process::exit(1);
}

fn main() {
    // ⚠️ **必须在 GTK 初始化之前**：fontconfig 只在进程里读一次配置
    //   （这一步同时把随包字体目录交给 fontconfig）。
    puttyplus::fontfix::install();
    gtk::init().expect("gtk init（需要显示服务：用 xvfb-run 跑）");

    /* ---------------- ① 随包字体文件 ---------------- */
    let font_dir = puttyplus::visual_assets::font_dir()
        .expect("找不到随包字体目录（开发树里应当是 assets/fonts）");
    assert!(
        font_dir.is_dir(),
        "字体目录不存在：{}",
        font_dir.display()
    );
    ok(&format!("字体目录：{}", font_dir.display()));

    let mut missing = Vec::new();
    for f in puttyplus::visual_assets::FONT_FILES {
        if !font_dir.join(f).is_file() {
            missing.push(f);
        }
    }
    if !missing.is_empty() {
        die(&format!("随包字体缺文件：{missing:?}"));
    }
    ok("六个随包字体文件齐全");

    /* ---------------- ② Pango 真的能取到这些字体族 ---------------- */
    let probe = gtk::Label::new(None);
    let ctx = probe.create_pango_context();
    let map = ctx.font_map().expect("拿不到 Pango 字体映射");
    let families = map.list_families();
    let names: Vec<String> = families.iter().map(|f| f.name().to_string()).collect();

    for want in [
        puttyplus::visual_assets::TERM_LATIN_FAMILY, // Noto Sans Mono
        puttyplus::visual_assets::TERM_CJK_FAMILY,   // Noto Sans CJK SC
        "Noto Sans",
    ] {
        if !names.iter().any(|n| n == want) {
            die(&format!(
                "Pango 的字体列表里没有 {want} ⇒ 随包字体**没被加载**（界面会静默回退到系统字体）"
            ));
        }
        ok(&format!("Pango 能取到字体族 {want}"));
    }

    /* ---------------- ③ Linux：fontconfig 真的扫到了我们的目录 ---------------- */
    #[cfg(target_os = "linux")]
    {
        // 用 fontconfig 自己回答「这个字体族是从哪个文件来的」。
        let out = std::process::Command::new("fc-match")
            .args(["-f", "%{file}", "Noto Sans CJK SC"])
            .output();
        if let Ok(o) = out {
            let file = String::from_utf8_lossy(&o.stdout).to_string();
            if !file.is_empty() {
                let in_ours = file.starts_with(font_dir.to_string_lossy().as_ref());
                if in_ours {
                    ok(&format!("fontconfig 把「Noto Sans CJK SC」指向随包文件：{file}"));
                } else {
                    // ⚠️ **不直接判死**：本机可能就装了同名的 Noto（CI 装
                    //   fonts-noto-cjk）⇒ fontconfig 先命中系统的那个。
                    //   ⇒ 只提示，不失败 —— 真正要证明的是「我们的目录在
                    //   配置里」，那条由单测钉住。
                    println!(
                        "[warn] fontconfig 当前命中的是系统的 {file}（本机也装了同名字体；\
                         随包目录是否在配置里由单测保证）"
                    );
                }
            }
        }
    }

    /* ---------------- ④ 随包图标主题 ---------------- */
    if !puttyplus::visual_assets::install_icon_theme() {
        die("装不上随包图标主题");
    }
    let cur = puttyplus::visual_assets::current_icon_theme()
        .expect("拿不到当前图标主题名");
    assert_eq!(
        cur,
        puttyplus::visual_assets::ICON_THEME_NAME,
        "图标主题名不对：{cur}"
    );
    ok(&format!("图标主题 = {cur}"));

    let display = gtk::gdk::Display::default().expect("display");
    let theme = gtk::IconTheme::for_display(&display);
    let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("assets/icons/manifest.txt");
    let text = std::fs::read_to_string(&manifest).expect("读不到图标清单");
    let mut n = 0usize;
    for line in text.lines() {
        let name = line.trim();
        if name.is_empty() {
            continue;
        }
        if !theme.has_icon(name) {
            die(&format!("图标 {name} 取不到 ⇒ 会显示成缺图占位符"));
        }
        n += 1;
    }
    ok(&format!("随包图标主题里 {n} 个图标全部可取"));

    /* ---------------- ⑤ 固定主题的 CSS 真的写着随包字体族 ---------------- */
    for t in [
        puttyplus::theme::Theme::Light,
        puttyplus::theme::Theme::Dark,
        puttyplus::theme::Theme::HighContrast,
    ] {
        let css = puttyplus::theme::css_text(t).expect("固定主题有 CSS");
        if !css.contains(puttyplus::visual_assets::UI_FAMILY) {
            die(&format!("{t:?} 的 CSS 里没有随包界面字体族"));
        }
        if !css.contains(puttyplus::visual_assets::MONO_FAMILY) {
            die(&format!("{t:?} 的 CSS 里没有随包等宽字体族"));
        }
    }
    ok("三套固定主题的 CSS 都写着随包字体族");

    /* ---------------- ⑥ 终端默认字体 ---------------- */
    if puttyplus::visual_assets::bundled_fonts_ready() {
        let latin = puttyplus::termview::default_latin_family();
        let cjk = puttyplus::termview::default_cjk_family();
        assert_eq!(
            latin,
            puttyplus::visual_assets::TERM_LATIN_FAMILY,
            "终端默认西文字体不是随包那款"
        );
        assert_eq!(
            cjk.as_deref(),
            Some(puttyplus::visual_assets::TERM_CJK_FAMILY),
            "终端默认汉字字体不是随包那款"
        );
        ok("终端默认西文 / 汉字字体都是随包那款");
    } else {
        die("随包字体明明齐全，`bundled_fonts_ready()` 却是 false");
    }

    /* ---------------- ⑦ 负面对照 ---------------- */
    // ⚠️ **必须有这一条**：否则「本机恰好装了 Noto」会让上面的检查假绿。
    let empty = std::env::temp_dir().join("puttyplus-empty-fonts");
    let _ = std::fs::create_dir_all(&empty);
    unsafe {
        std::env::set_var(puttyplus::visual_assets::ENV_FONT_DIR, &empty);
    }
    let ready = puttyplus::visual_assets::bundled_fonts_ready();
    let files = puttyplus::visual_assets::font_files();
    assert!(
        !ready,
        "字体目录指到空目录 ⇒ 仍说「随包字体可用」⇒ 负面对照失效"
    );
    assert!(
        files.is_empty(),
        "字体目录指到空目录 ⇒ 却仍列出了字体文件：{files:?}"
    );
    ok("负面对照：字体目录指到空目录 ⇒ 观察不到随包字体");

    println!("\n全部通过。");
}
