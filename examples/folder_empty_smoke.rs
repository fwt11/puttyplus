//! **空目录提示**冒烟（阶段 241）。
//!
//! 用户 2026-12-17：「空文件夹不要什么都不显示，用户搞不清是还没加载出来还是
//! 根本没有文件。操作系统上的空文件夹一般都会明确的显示「该文件夹为空」」
//!
//! ## 这里验什么（外部行为，不看实现）
//!
//! - ① **主文件面板**（本地 / 远程同一套）：目录真的是空的 ⇒ 明说
//!   「该文件夹为空」（⛔ 修之前：列表里**什么都不显示**，用户分不清是
//!   还没加载出来还是根本没有文件）；
//! - ② 主文件面板：目录**有内容** ⇒ 不显示任何空态提示；
//! - ③ 主文件面板：**过滤**把内容筛光了 ⇒ 换一句「没有匹配的文件」
//!   （⚠️ **不许**说「该文件夹为空」—— 文件夹里有东西，说空是假话）；
//! - ④ **上传内容选择窗**：空目录 ⇒ 提示行在；读不了的目录 ⇒ 提示
//!   「这个目录读不了」（≠ 空）；
//! - ⑤ **容器文件页 / 卷内容页**：空 ⇒ 明说「该文件夹为空」；有内容 ⇒ 不说。
//!
//! **不碰用户的真实配置**：ini / 凭据库 / `HOME` 全指到临时文件。
//!
//! 运行（无桌面时用 xvfb-run）：
//!   xvfb-run -a cargo run --example folder_empty_smoke

use gtk::prelude::*;
use puttyplus::args::ConnOptions;
use puttyplus::backend::docker;
use puttyplus::panel::{dockerui, dockerupload, pane, PanelState, SftpPanel};
use std::cell::RefCell;
use std::rc::Rc;

/// 跑主循环 ms 毫秒（例子没法进 app.run()，只能自己泵）。
///
/// ⚠️ **必须按「时间」泵**：GTK4 的**绘制**走帧时钟（超时源）⇒ 光转几圈
///   事件循环是**画不出来**的（截出来的图会是空白）。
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

thread_local! {
    static FAILS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// 一条断言（**不中断** ⇒ 一条挂了后面照样能跑）。
macro_rules! check {
    ($name:expr, $cond:expr, $($arg:tt)*) => {{
        if $cond {
            println!("✔ {}", $name);
        } else {
            let msg = format!($($arg)*);
            println!("✘ {}：{}", $name, msg);
            FAILS.with(|f| f.borrow_mut().push(format!("{}：{}", $name, msg)));
        }
    }};
}

/// 一行文件（给主文件面板灌数据用）。
fn row(name: &str) -> pane::RowData {
    pane::RowData {
        name: name.to_string(),
        size: 12,
        is_dir: false,
        perm: "-rw-r--r--".to_string(),
        mtime: 0,
        hidden: false,
    }
}

/// 容器里的一个文件（给容器文件页 / 卷内容页灌数据用）。
fn cfile(name: &str) -> docker::ContainerFile {
    docker::ContainerFile {
        name: name.to_string(),
        size: 12,
        kind: docker::FileKind::File,
        perms: "-rw-r--r--".to_string(),
        mtime: 0,
        link_target: None,
    }
}

fn main() {
    // ---- 临时 home：别读用户真实的 ~/.ssh/config ----
    let home = std::env::temp_dir().join(format!("pp-folderempty-home-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(home.join(".ssh")).expect("建临时 home");
    unsafe {
        std::env::set_var("HOME", &home);
    }

    gtk::init().expect("gtk init");
    // ⚠️ **必须装主题**：`.dim-label` 的颜色是主题 CSS 给的 ⇒ 不装主题的话
    //   提示是「没上妆的默认样式」（截图里会看不见）⇒ 验的就不是真界面了。
    puttyplus::theme::apply(puttyplus::theme::Theme::Light);

    let tmp = |tag: &str| {
        std::env::temp_dir().join(format!("pp-folderempty-{tag}-{}", std::process::id()))
    };
    let ini = tmp("db");
    let conn_ini = tmp("conn");
    let vault = tmp("vault");
    let recent = tmp("recent");
    let settings = tmp("settings");
    for p in [&ini, &conn_ini, &vault, &recent, &settings] {
        let _ = std::fs::remove_file(p);
    }
    unsafe {
        std::env::set_var("PUTTYPLUS_DB_INI", &ini);
        std::env::set_var("PUTTYPLUS_CONN_INI", &conn_ini);
        std::env::set_var("PUTTYPLUS_VAULT", &vault);
        std::env::set_var("PUTTYPLUS_RECENT_INI", &recent);
        std::env::set_var("PUTTYPLUS_SETTINGS_INI", &settings);
    }

    // ---- 离线建一个面板（**不连任何服务器**）----
    let opts = ConnOptions {
        proto: "ssh".into(),
        host: String::new(),
        ..Default::default()
    };
    let panel = SftpPanel::new(&opts);
    let st: Rc<PanelState> = Rc::clone(&panel.st);
    pump(100);

    let p = st.pane(false);

    /* ---- ① 空目录 ⇒ 明说「该文件夹为空」 ---- */
    pane::fill_model(&p, true, vec![]);
    check!(
        "① 空目录时明说「该文件夹为空」",
        p.empty_lbl.is_visible() && p.empty_lbl.text() == "该文件夹为空",
        "看得见吗 = {}，文字 = {:?}",
        p.empty_lbl.is_visible(),
        p.empty_lbl.text()
    );

    /* ---- ② 有内容 ⇒ 不显示提示 ---- */
    pane::fill_model(&p, true, vec![row("a.txt")]);
    check!(
        "② 目录有内容时不显示空态提示",
        !p.empty_lbl.is_visible(),
        "有内容却还显示着 {:?}",
        p.empty_lbl.text()
    );

    /* ---- ②b 列表在飞 ⇒ 说清「正在读取」（不然跟「空」分不清） ---- */
    pane::fill_model(&p, true, vec![]);
    pane::set_loading_hint(&p, true);
    check!(
        "②b 列表在飞时说「正在读取远程目录…」",
        p.empty_lbl.is_visible() && p.empty_lbl.text() == "正在读取远程目录…",
        "看得见吗 = {}，文字 = {:?}",
        p.empty_lbl.is_visible(),
        p.empty_lbl.text()
    );

    pane::fill_model(&p, true, vec![row("a.txt")]);
    pane::set_loading_hint(&p, true);
    check!(
        "②c 列表里还有内容 ⇒ 不说「正在读取」（旧内容还摆着）",
        !p.empty_lbl.is_visible(),
        "却显示着 {:?}",
        p.empty_lbl.text()
    );
    pane::set_loading_hint(&p, false);

    /* ---- ③ 过滤筛光了 ⇒ 换一句（不许说「为空」） ---- */
    pane::apply_filter(&p, "zzz");
    check!(
        "③ 过滤筛光了说「没有匹配的文件」",
        p.empty_lbl.is_visible() && p.empty_lbl.text() == "没有匹配的文件",
        "看得见吗 = {}，文字 = {:?}",
        p.empty_lbl.is_visible(),
        p.empty_lbl.text()
    );
    pane::apply_filter(&p, "");

    /* ---- ④ 上传内容选择窗 ---- */
    let empty_dir = tmp("empty-dir");
    let full_dir = tmp("full-dir");
    let _ = std::fs::remove_dir_all(&empty_dir);
    let _ = std::fs::remove_dir_all(&full_dir);
    std::fs::create_dir_all(&empty_dir).expect("建空目录");
    std::fs::create_dir_all(&full_dir).expect("建有内容的目录");
    std::fs::write(full_dir.join("x.txt"), b"x").expect("写文件");

    let picker = dockerupload::build_picker(None, &empty_dir, Rc::new(|_| {}));
    picker.set_dir(&empty_dir);
    check!(
        "④ 上传选择窗：空目录 ⇒ 提示「该文件夹为空」",
        picker.hint_text().as_deref() == Some("该文件夹为空"),
        "提示 = {:?}",
        picker.hint_text()
    );

    picker.set_dir(&full_dir);
    check!(
        "④ 上传选择窗：目录有内容 ⇒ 不提示",
        picker.hint_text().is_none(),
        "提示 = {:?}",
        picker.hint_text()
    );

    let missing = tmp("no-such-dir");
    picker.set_dir(&missing);
    check!(
        "④ 上传选择窗：目录读不了 ⇒ 说「这个目录读不了」（不是空）",
        picker.hint_text().as_deref() == Some("这个目录读不了"),
        "提示 = {:?}",
        picker.hint_text()
    );

    /* ---- ⑤ 容器文件页 / 卷内容页 ---- */
    dockerui::ensure(&st);
    pump(200);

    dockerui::files_apply_for_test(&st, &[]);
    let (shown, text) = dockerui::files_empty_hint_for_test(&st);
    check!(
        "⑤ 容器文件页：空目录 ⇒ 明说「该文件夹为空」",
        shown && text == "该文件夹为空",
        "看得见吗 = {shown}，文字 = {text:?}"
    );

    dockerui::files_apply_for_test(&st, &[cfile("x.txt")]);
    let (shown, text) = dockerui::files_empty_hint_for_test(&st);
    check!(
        "⑤ 容器文件页：有内容 ⇒ 不提示",
        !shown,
        "有内容却还显示着 {text:?}"
    );

    dockerui::volume_files_apply_for_test(&st, &[]);
    let (shown, text) = dockerui::volume_files_empty_hint_for_test(&st);
    check!(
        "⑤ 卷内容页：空 ⇒ 明说「该文件夹为空」",
        shown && text == "该文件夹为空",
        "看得见吗 = {shown}，文字 = {text:?}"
    );

    dockerui::volume_files_apply_for_test(&st, &[cfile("x.txt")]);
    let (shown, text) = dockerui::volume_files_empty_hint_for_test(&st);
    check!(
        "⑤ 卷内容页：有内容 ⇒ 不提示",
        !shown,
        "有内容却还显示着 {text:?}"
    );

    /* ---- 可选：截一张图（**实拍**，别只看断言） ---- */
    //
    // ⚠️ **为什么要有**：这个提示是**给人看的** ⇒ 「看不看得见 / 有没有被削掉」
    //   只能看真实画面（项目的老教训：断言绿了 ≠ 画面好看）。
    if let Ok(path) = std::env::var("PP_SHOT") {
        // ⚠️ **上传选择窗会挡住画面**（它建好就显示了）⇒ 先藏起来。
        picker.win.set_visible(false);
        pane::fill_model(&p, true, vec![]);
        let win = gtk::Window::new();
        win.set_title(Some("空目录提示"));
        // ⚠️ **要高一点**：面板是竖着分的（远程在上、本地在下）⇒ 窗口太矮
        //   只看得见远程那一半。
        win.set_default_size(360, 900);
        // ⚠️ **摆整个面板容器**（两栏都在里面）⇒ 截出来才是「用户看到的那一片」。
        //    ⚠️ 不能把**某一个面板**塞进窗：它已经有父节点（那个分隔条）⇒
        //    GTK4 会拒绝 ⇒ 窗里就啥都没有 ⇒ 摆**分隔条**才装得下。
        win.set_child(Some(&st.root));
        // ⚠️ **用 set_visible(true)，不用 present()**：无窗口管理器（Xvfb）下
        //   `present()` 的窗口**画不出来**（截出来是空白）⇒ 换成实测能画的那种。
        win.set_visible(true);
        pump(900);
        // ⚠️ **用 scrot**（不是 import）：实测 `import -window root` 在这台
        //   机器上截到的是**没画出来的空白帧** ⇒ 换成项目里别的截图冒烟
        //   用的那个（`connmgr_shot` 就是用 scrot）。
        let _ = std::process::Command::new("scrot")
            .arg("-o")
            .arg(&path)
            .status();
        println!("[信息] 截图已存：{path}");
    }

    // ---- 汇总 ----
    let fails = FAILS.with(|f| f.borrow().len());
    if fails == 0 {
        println!("folder_empty_smoke: OK");
    } else {
        println!("folder_empty_smoke: {fails} 条断言没过");
        std::process::exit(1);
    }
}
