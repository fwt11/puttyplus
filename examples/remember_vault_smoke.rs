//! 「记住密码」的凭据库状态 + 冲突对话框的层级（阶段 79 / 审计 P1-17、P1-18、P2-12）。
//!
//! 覆盖：
//! - 凭据库**没启用**时，DB 密码提示里的「记住密码」**不可勾**，并说清原因
//!   （以前能勾，勾了还照样不存，事后才弹「密码没有保存」）；
//! - ⚠️ **凭据库存不住密码时，「记住密码」整个不显示**（用户 2026-11-02：
//!   「只有在凭证库开启的时候才可以显示保存密码的选项，但你似乎并没有这么做」
//!   —— 根因是他的库**建了但锁着**（忘了主密码），而判定只挡住了"没启用"）；
//! - ⚠️ **堡垒机会话里，「记住密码」一个地方都不出现**（用户 2026-11-03：
//!   「对于堡垒机使用场景，所有地方都不要出现『记住密码』」）——判定 =
//!   **这个会话不在连接列表里**（堡垒机的 launcher 从命令行拉起的一次性
//!   连接，用户刻意不保存 ⇒ 列表里找不到；反过来列表里有的就是普通连接）；
//! - 传输冲突对话框：「覆盖全部」是**危险**动作（红色），默认响应是
//!   「跳过已存在」，正文列出冲突数量与示例。
//!
//! ⚠ HOME 与凭据库路径都要在**任何 glib 调用之前**隔离：
//! `glib::user_config_dir()` 在进程内缓存，换 HOME 不生效 ⇒ 凭据库用
//! `PUTTYPLUS_VAULT` 单独指到一个临时文件。
//!
//! 运行（无桌面时用 xvfb-run）：
//!   xvfb-run -a cargo run --example remember_vault_smoke

use gtk::prelude::*;
use puttyplus::panel::{dbconn, dialogs};

/// **已保存**的会话键（连接列表里有一条 ⇒ 普通会话，不是堡垒机）。
const SAVED_SESSION: &str = "s:saved-srv";
/// **堡垒机会话**的会话键（命令行拉起的一次性连接 ⇒ 不在连接列表里）。
const BASTION_SESSION: &str = "ops@10.0.0.9:2222";

fn pump(ms: u64) {
    let ctx = gtk::glib::MainContext::default();
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(ms);
    while std::time::Instant::now() < deadline {
        while ctx.pending() {
            ctx.iteration(false);
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

fn walk(root: &gtk::Widget, f: &mut dyn FnMut(&gtk::Widget)) {
    let mut c = root.first_child();
    while let Some(ch) = c {
        f(&ch);
        walk(&ch, f);
        c = ch.next_sibling();
    }
}

fn all_of<T: IsA<gtk::Widget>>(root: &impl IsA<gtk::Widget>) -> Vec<T> {
    let root = root.as_ref().clone().upcast::<gtk::Widget>();
    let mut out: Vec<T> = Vec::new();
    walk(&root, &mut |w| {
        if let Some(t) = w.downcast_ref::<T>() {
            out.push(t.clone());
        }
    });
    out
}

fn toplevel(title: &str) -> Option<gtk::Window> {
    gtk::Window::list_toplevels()
        .iter()
        .filter_map(|w| w.downcast_ref::<gtk::Window>().cloned())
        .find(|w| w.title().map(|t| t == title).unwrap_or(false))
}

/// 当前所有顶层窗口。
fn toplevels() -> Vec<gtk::Window> {
    gtk::Window::list_toplevels()
        .into_iter()
        .filter_map(|w| w.downcast::<gtk::Window>().ok())
        .collect()
}

/// 打开一个界面 → 看它里面有没有**可见的**「记住密码/保存密码」勾选框。
///
/// 返回 `Err` = 不符合预期（界面还摆着那个选项 / 该摆的时候没摆）。
fn probe_visible_remember(tag: &str, expect_visible: bool, open: impl FnOnce()) -> Result<(), String> {
    let before: Vec<usize> = toplevels().iter().map(|w| w.as_ptr() as usize).collect();
    open();
    pump(400);
    let fresh: Vec<gtk::Window> = toplevels()
        .into_iter()
        .filter(|w| !before.contains(&(w.as_ptr() as usize)))
        .collect();
    if fresh.is_empty() {
        return Err(format!("{tag}：没开出窗口（探针自己坏了，不是功能坏了）"));
    }
    let mut seen_visible = false;
    for w in &fresh {
        for cb in all_of::<gtk::CheckButton>(w) {
            let label = cb.label().unwrap_or_default().to_string();
            if !label.contains("记住密码") && !label.contains("保存密码") {
                continue;
            }
            if cb.is_visible() {
                seen_visible = true;
                if !cb.is_sensitive() {
                    return Err(format!("{tag}：可见的「{label}」却是不可勾的（存不住还摆出来）"));
                }
            }
        }
    }
    for w in &fresh {
        w.close();
    }
    pump(150);
    if seen_visible != expect_visible {
        return Err(format!(
            "{tag}：期望「记住密码」{}，实际{}",
            if expect_visible { "可见" } else { "不可见" },
            if seen_visible { "可见" } else { "不可见" }
        ));
    }
    Ok(())
}

fn main() {
    let home = std::env::temp_dir().join(format!("pp-remember-smoke-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).unwrap();
    let vault = home.join("vault.bin");
    let _ = std::fs::remove_file(&vault);
    unsafe {
        std::env::set_var("HOME", &home);
        std::env::set_var("XDG_CONFIG_HOME", home.join(".config"));
        std::env::set_var("PUTTYPLUS_VAULT", &vault);
        std::env::set_var("PUTTYPLUS_SETTINGS_INI", home.join("settings.ini"));
        std::env::set_var("PUTTYPLUS_DB_INI", home.join("databases.ini"));
        std::env::set_var("PUTTYPLUS_CONN_INI", home.join("connections.ini"));
        // ⚠️ 「最近连接」也得隔离：它会决定"这个会话算不算堡垒机会话"
        //    （堡垒机拉起的一次性会话**不记**最近，见 `record_cli_recent`）。
        std::env::set_var("PUTTYPLUS_RECENT_INI", home.join("recent.ini"));
    }

    gtk::init().expect("gtk init");
    puttyplus::theme::apply(puttyplus::theme::Theme::Light);

    let mut fails: Vec<String> = Vec::new();
    macro_rules! check {
        ($name:expr, $cond:expr, $detail:expr) => {{
            if $cond {
                println!("[ok] {}", $name);
            } else {
                println!("[FAIL] {}：{}", $name, $detail);
                fails.push(format!("{}：{}", $name, $detail));
            }
        }};
    }

    // ---- ① DB 密码提示：凭据库没启用 ⇒「记住密码」不可勾、且不显示 ----
    dialogs::ask_password_remember(
        None,
        "数据库需要密码",
        "测试用的提示正文。",
        false,
        None,
        |_pw, _k| {},
    );
    pump(200);
    let dlg = toplevel("数据库需要密码").expect("密码提示框没开起来");
    let cbs = all_of::<gtk::CheckButton>(&dlg);
    // ⚠️ GtkCheckButton 的文字是**内部 label**（不是子控件 Label）⇒
    // 用 label() 取，别去 child() 里找。
    let remember = cbs
        .iter()
        .find(|c| c.label().map(|l| l.contains("记住密码")).unwrap_or(false))
        .expect("密码提示框里没有「记住密码」勾选框");
    check!(
        "凭据库未启用时「记住密码」不可勾",
        !remember.is_sensitive(),
        format!("勾选框仍然可点：sensitive={}", remember.is_sensitive())
    );
    check!(
        "凭据库未启用时「记住密码」不显示（用户 2026-11-02）",
        !remember.is_visible(),
        format!("勾选框还摆在那儿：visible={}", remember.is_visible())
    );
    let texts: Vec<String> = all_of::<gtk::Label>(&dlg)
        .iter()
        .map(|l| l.text().to_string())
        .collect();
    let has_reason = texts
        .iter()
        .any(|t| t.contains("凭据库") && t.contains("没启用"));
    check!(
        "不可勾时要说清原因（凭据库没启用）",
        has_reason,
        format!("提示框里的文字：{texts:?}")
    );
    let unlocks = all_of::<gtk::Button>(&dlg)
        .iter()
        .filter(|b| b.label().map(|l| l.contains("解锁")).unwrap_or(false))
        .count();
    check!(
        "没启用时不给「解锁」入口（解锁也没用）",
        unlocks == 0,
        format!("出现了 {unlocks} 个解锁按钮")
    );
    dlg.close();
    pump(100);

    // ---- ② 四种库状态 × 三个界面：「记住密码」该显的时候显、不该显的时候不显 ----
    //
    // ⚠️ 用户 2026-11-02 反馈的根因就在这一档：**库建了但锁着**（忘了主密码）
    // ⇒ 存不进去 ⇒ 不该摆那个选项。
    //
    // ⚠️ 先造一条**已保存**的连接（`s:saved-srv`）⇒ 它是"普通会话"，
    //    不是堡垒机会话（堡垒机会话判定见 ④）。不造的话连接列表是空的
    //    ⇒ 所有会话都成了堡垒机会话 ⇒ 这一档会全灭。
    assert!(
        puttyplus::connmgr::save_entry(
            "saved-srv",
            "10.0.0.9",
            22,
            Some("root"),
            None,
            Some("ssh"),
            None,
            None,
        ),
        "写不进临时 connections.ini"
    );
    assert!(
        !dbconn::is_bastion_session(SAVED_SESSION),
        "已保存的会话不该被当成堡垒机会话"
    );
    let cases: Vec<(&str, bool)> = vec![
        ("Off（没建库）", false),
        ("Locked（建了、锁着）", false),
        ("Plain（建了、没主密码）", true),
        ("Unlocked（建了、已解锁）", true),
    ];
    for (name, expect_visible) in cases {
        let _ = std::fs::remove_file(&vault);
        puttyplus::vault::lock();
        match name {
            "Plain（建了、没主密码）" => {
                puttyplus::vault::create("", &[]).expect("建明文库");
            }
            "Locked（建了、锁着）" => {
                puttyplus::vault::create("master-pw", &[]).expect("建加密库");
            }
            "Unlocked（建了、已解锁）" => {
                puttyplus::vault::create("master-pw", &[]).expect("建加密库");
                puttyplus::vault::unlock("master-pw").expect("解锁");
            }
            _ => {}
        }
        let st = puttyplus::vault::state();
        println!("—— 库状态 {name} ⇒ vault::state() = {st:?}");

        let probes: Vec<(&str, Result<(), String>)> = vec![
            (
                "SSH 新建连接",
                probe_visible_remember("SSH 新建连接", expect_visible, || {
                    puttyplus::connmgr::ui_new_connection(None, |_o| {});
                }),
            ),
            (
                "数据库密码提示框",
                probe_visible_remember("数据库密码提示框", expect_visible, || {
                    dialogs::ask_password_remember(
                        None,
                        "数据库需要密码",
                        "请输入密码：",
                        true,
                        Some(SAVED_SESSION),
                        |_p, _r| {},
                    );
                }),
            ),
        ];
        for (tag, r) in probes {
            // ⚠️ 先把结果取出来：`r.err()` 是**消耗** `r` 的，不能在宏里
            //    当参数用两次（宏的 else 分支会把 `$detail` 用两遍）。
            let ok = r.is_ok();
            let detail = r.err().unwrap_or_default();
            check!(
                &format!("{name} / {tag}：「记住密码」{}", if expect_visible { "可见" } else { "不可见" }),
                ok,
                detail
            );
        }

        // ⚠️ 阶段 222：新建对话框存的是**全局清单** ⇒「保存密码」**始终可见可勾**，
        //    不随凭据库状态变（存不进去就退明文，由界面上的说明文字讲清楚）。
        let r = probe_visible_remember("数据库新建连接（全局清单）", true, || {
            dbconn::ui_new(None, SAVED_SESSION, None, |_k, _n| {});
        });
        let ok = r.is_ok();
        let detail = r.err().unwrap_or_default();
        check!(
            &format!("{name} / 数据库新建连接（全局清单）：「保存密码」始终可见"),
            ok,
            detail
        );
    }

    // ---- ④ 堡垒机会话：所有地方都不出现「记住密码」（用户 2026-11-03）----
    //
    // 堡垒机场景 = 堡垒机的 launcher 从外面拉起本程序（命令行一次性会话）。
    // 这类会话**不在连接列表里** ⇒ 判定为「堡垒机会话」⇒
    // **所有地方都不摆「记住密码」**。
    //
    // ⚠️ 前置：先把凭据库设成"**存得住**"的状态（Plain）——不然分不清
    //    是"库存不住"把它藏了，还是"堡垒机会话"把它藏了。
    let _ = std::fs::remove_file(&vault);
    puttyplus::vault::lock();
    puttyplus::vault::create("", &[]).expect("建明文库");
    check!(
        "前置：凭据库已是「存得住」的状态",
        puttyplus::vault::state() == puttyplus::vault::State::Plain,
        format!("vault::state() = {:?}", puttyplus::vault::state())
    );
    check!(
        "堡垒机会话判定：不在连接列表里的会话 ⇒ 是堡垒机会话",
        dbconn::is_bastion_session(BASTION_SESSION),
        format!("{BASTION_SESSION} 被当成了普通会话")
    );

    let bastion_probes: Vec<(&str, Result<(), String>)> = vec![
        (
            "数据库密码提示框（堡垒机会话）",
            probe_visible_remember("数据库密码提示框（堡垒机会话）", false, || {
                dialogs::ask_password_remember(
                    None,
                    "数据库需要密码",
                    "请输入密码：",
                    true,
                    Some(BASTION_SESSION),
                    |_p, _r| {},
                );
            }),
        ),
    ];
    for (tag, r) in bastion_probes {
        let ok = r.is_ok();
        let detail = r.err().unwrap_or_default();
        check!(
            &format!("{tag}：不出现「记住密码」"),
            ok,
            detail
        );
    }

    // ⚠️ 阶段 222：全局清单**不绑会话** ⇒ 堡垒机会话里新建也照样摆「保存密码」
    //    （这正是「堡垒机每次端口不同、密码存不下来」要修的那件事）。
    let r = probe_visible_remember("数据库新建连接（堡垒机会话 / 全局清单）", true, || {
        dbconn::ui_new(None, BASTION_SESSION, None, |_k, _n| {});
    });
    let ok = r.is_ok();
    let detail = r.err().unwrap_or_default();
    check!(
        "数据库新建连接（堡垒机会话 / 全局清单）：「保存密码」照旧出现",
        ok,
        detail
    );

    // 对照组：同样凭据库状态、同样界面，换成**已保存**的会话 ⇒
    // 「记住密码」照旧出现（别把普通用户也误伤了）。
    let saved_probes: Vec<(&str, Result<(), String>)> = vec![
        (
            "数据库新建连接（已保存会话）",
            probe_visible_remember("数据库新建连接（已保存会话）", true, || {
                dbconn::ui_new(None, SAVED_SESSION, None, |_k, _n| {});
            }),
        ),
        (
            "数据库密码提示框（已保存会话）",
            probe_visible_remember("数据库密码提示框（已保存会话）", true, || {
                dialogs::ask_password_remember(
                    None,
                    "数据库需要密码",
                    "请输入密码：",
                    true,
                    Some(SAVED_SESSION),
                    |_p, _r| {},
                );
            }),
        ),
    ];
    for (tag, r) in saved_probes {
        let ok = r.is_ok();
        let detail = r.err().unwrap_or_default();
        check!(
            &format!("{tag}：「记住密码」照旧出现"),
            ok,
            detail
        );
    }

    // ---- ③ 冲突对话框：危险层级 + 默认响应 + 正文 ----
    dialogs::ask_conflict(None, &["/远端/a.txt".to_string(), "/远端/b.txt".to_string()], |_c| {});
    pump(200);
    let cdlg = toplevel("目标已存在").expect("冲突对话框没开起来");
    let btns = all_of::<gtk::Button>(&cdlg);
    let over = btns
        .iter()
        .find(|b| b.label().map(|l| l == "覆盖全部").unwrap_or(false))
        .expect("冲突对话框里没有「覆盖全部」");
    check!(
        "「覆盖全部」是危险动作（红色）",
        over.has_css_class("destructive-action"),
        format!("css classes={:?}", over.css_classes())
    );
    let skip = btns
        .iter()
        .find(|b| b.label().map(|l| l == "跳过已存在").unwrap_or(false))
        .expect("冲突对话框里没有「跳过已存在」");
    let default_is_skip = cdlg
        .default_widget()
        .and_then(|w| w.downcast_ref::<gtk::Button>().cloned())
        .map(|b| b.label().map(|l| l == "跳过已存在").unwrap_or(false))
        .unwrap_or(false);
    check!(
        "默认响应是「跳过已存在」（回车不覆盖）",
        default_is_skip,
        format!(
            "默认控件={:?}；「跳过已存在」敏感={}",
            cdlg.default_widget().map(|w| format!("{w:?}")),
            skip.is_sensitive()
        )
    );
    let ctexts: Vec<String> = all_of::<gtk::Label>(&cdlg)
        .iter()
        .map(|l| l.text().to_string())
        .collect();
    let body = ctexts.join("\n");
    check!(
        "正文列出冲突数量",
        body.contains("2 个目标已存在"),
        format!("正文：{body}")
    );
    check!(
        "正文列出冲突示例",
        body.contains("/远端/a.txt") && body.contains("/远端/b.txt"),
        format!("正文：{body}")
    );
    cdlg.close();
    pump(100);

    let _ = std::fs::remove_dir_all(&home);
    if fails.is_empty() {
        println!("remember_vault_smoke: OK");
    } else {
        println!("remember_vault_smoke: {} 条断言没过", fails.len());
        std::process::exit(1);
    }
}
