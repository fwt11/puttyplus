//! 逐个问图标主题：随包那 93 个**真找得到吗**（阶段 235：用户报「有些图标没显示」）。
//!
//! ⚠️ **要验的是「取不取得到」**，不是「文件在不在」—— 文件在包里但
//!   主题解析不出来，界面上就是缺图占位符。
//!
//! 运行：xvfb-run -a cargo run --example icon_manifest_smoke

use gtk::prelude::*;

fn main() {
    if !gtk::is_initialized_main_thread() {
        gtk::init().unwrap();
    }
    assert!(puttyplus::visual_assets::install_icon_theme(), "图标主题没装上");
    let theme = gtk::IconTheme::for_display(&gtk::gdk::Display::default().unwrap());
    println!("当前主题 = {:?}", puttyplus::visual_assets::current_icon_theme());
    println!("搜索路径 = {:?}", theme.search_path());
    println!("主题名   = {:?}", theme.theme_name());

    // 随包主题里有的
    let mut total = 0;
    let mut missing = Vec::new();
    for f in walk("assets/icons/PuttyPlus") {
        let name = std::path::Path::new(&f)
            .file_stem()
            .unwrap()
            .to_string_lossy()
            .to_string();
        total += 1;
        if !theme.has_icon(&name) {
            missing.push(name);
        }
    }
    println!("\n随包主题里 {total} 个，**取不到**的 {} 个", missing.len());
    for n in &missing {
        println!("  ✗ {n}");
    }

    // 代码里用到但主题里没有的（examples 里那两个）
    println!("\n代码里用到、主题里没有的名字：");
    for n in [
        "view-split-left-symbolic",
        "view-split-top-symbolic",
        "puttyplus",
    ] {
        println!("  {n}: 主题里 {}", theme.has_icon(n));
    }

    // 系统兜底还灵不灵（Inherits=Adwaita,hicolor）
    println!("\n系统兜底抽查（主题里没有、靠 Inherits）：");
    for n in ["folder-open-symbolic", "text-x-generic-symbolic", "nonexistent-icon-xyz"] {
        println!("  {n}: {}", theme.has_icon(n));
    }
}

fn walk(dir: &str) -> Vec<String> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(dir) else { return out };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(walk(p.to_str().unwrap()));
        } else if p.extension().map(|x| x == "svg").unwrap_or(false) {
            out.push(p.to_string_lossy().to_string());
        }
    }
    out
}
