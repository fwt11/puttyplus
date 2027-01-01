//! 2027-01-01 真崩溃的回归护栏：**关掉连接标签/窗口之后，残余事件与迟到回调不许再 panic**。
//!
//! 根因：`panel::shutdown()` 设 `dead = true` 并 `tx.take()`，但后台任务仍持有
//! `ui_tx` 克隆 ⇒ 在途 `PanelEvent` 会在 shutdown 之后被 `handle_event` 处理，
//! 落到 `submit_list_full` 等函数的 `tx.unwrap()` ⇒ `panic=abort` 杀死整个程序。
//!
//! 按触发条件复现（全部**不连服务器**）：
//!   A. 在途 worker 回包：Connected / DirStamp / SimpleDone / Moved /
//!      PathResolved / XferDrained / Disconnected；
//!   B. shutdown 后直接发起的操作：重连、导航、拖拽移动、上传预检、下载提交。
//!
//! 负面对照：把 `src/` 恢复到修复前再跑本例 ⇒ 必红在 `src/panel/mod.rs:1517`
//! （`called Option::unwrap() on a None value`）。
//!
//! 运行（无桌面时用 xvfb-run）：
//!   xvfb-run -a cargo run --example shutdown_callbacks_smoke

use std::rc::Rc;

use puttyplus::args::ConnOptions;
use puttyplus::backend::PathKind;
use puttyplus::panel::worker::PanelEvent;
use puttyplus::panel::{self, SftpPanel};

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
    // 关掉后台自动刷新定时器，免得它们干扰断言（启动前单线程设置）
    unsafe {
        std::env::set_var("PUTTYPLUS_WATCH_MS", "0");
        std::env::set_var("PUTTYPLUS_FOLLOW_MS", "0");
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

    let panel = SftpPanel::new(&ConnOptions::default());
    let st = Rc::clone(&panel.st);
    // 模拟「已连上 SFTP」：让那些先查 conn_ok 的入口真的走到 tx 解包
    st.conn_ok.set(true);
    *st.remote_cwd.borrow_mut() = "/tmp".into();
    pump(80);

    panel::shutdown(&st);
    check!("shutdown 置了 dead", st.dead.get(), "dead 应为 true");
    check!("shutdown 摘掉了 tx", st.tx.borrow().is_none(), "tx 应为 None");

    // ---- A 组：在途 worker 回包（6 条到 submit_list_full 的路径都在其中）----
    let events = vec![
        PanelEvent::Connected(Ok("/tmp".into())),
        PanelEvent::DirStamp {
            path: "/tmp".into(),
            mtime: 12345,
        },
        PanelEvent::SimpleDone {
            path: "/tmp/a".into(),
            result: Ok(()),
        },
        PanelEvent::Moved {
            path: "/tmp/a".into(),
            dst_dir: "/tmp/b".into(),
            result: Ok(()),
        },
        PanelEvent::PathResolved {
            path: "/tmp/link".into(),
            result: Ok(PathKind::Dir),
        },
        PanelEvent::XferDrained { results: vec![] },
        PanelEvent::Disconnected,
    ];
    for ev in events {
        panel::handle_event(&st, ev);
    }
    pump(120);
    check!(
        "在途回包没留下 pending 标志",
        !st.remote_list_pending.get() && !st.remote_stat_pending.get(),
        "remote_list_pending / remote_stat_pending 应为 false"
    );
    check!(
        "在途回包没往死队列塞行",
        st.items.borrow().is_empty(),
        "items 应为空"
    );

    // ---- B 组：shutdown 后直接发起的操作 ----
    panel::on_reconnect(&st);
    check!(
        "goto_remote_dir 在 dead 后返回 false",
        !panel::goto_remote_dir(&st, "/tmp", None),
        "未连接/已关时应返回 false"
    );
    panel::move_remote_into(&st, &["/tmp/a".into()], "/tmp");
    // 上传（走 CheckExists 预检）与下载（无冲突 ⇒ 直接 do_submit）
    panel::start_uploads_to(&st, vec!["/tmp/pp-shutdown-smoke-upload.bin".into()], "/tmp");
    panel::start_downloads_to(
        &st,
        vec!["/tmp/a".into()],
        "/tmp/pp-shutdown-smoke-nonexistent-dir",
    );
    pump(120);
    check!(
        "死面板的队列仍为空",
        st.items.borrow().is_empty(),
        "items 应为空"
    );
    check!(
        "上传预检没留下 pending_uploads",
        st.pending_uploads.borrow().is_empty(),
        "pending_uploads 应为空"
    );

    if fails.is_empty() {
        println!("shutdown_callbacks_smoke: OK");
    } else {
        for f in &fails {
            println!("[FAIL] {}", f);
        }
        std::process::exit(1);
    }
}
