//! 冒烟：**libvte 是运行时可选的**（阶段 221）—— 系统上没有 libvte 也要能起。
//!
//! ## 为什么要有这条
//!
//! 用户 2026-12-11：「我们的项目并不一定使用 libvte……如果系统上没有 libvte
//! 的库，我们也可以启动」。改造前 `vte4` crate 会**硬链接**
//! `libvte-2.91-gtk4.so.0` ⇒ 动态加载器在 `main` 之前就要它 ⇒ 没装的机器上
//! 程序根本起不来。现在改成启动时 `dlopen`（`src/termview/vteffi.rs`）⇒
//! **取不到就当本机没有 libvte，自动退回 ghostty**。
//!
//! ## 覆盖
//!
//! 1. `termview::vte_available()` 与期望一致（见下面的跑法）；
//! 2. 不管有没有 libvte，`TermView::new()` 都**必须**建得出一个终端控件；
//! 3. 喂进去的字节能从屏幕读回来（两个后端都得行）；
//! 4. 本机没有 libvte 时，实际生效的后端**必须**是 ghostty；
//! 5. **PTY 层自己开 pty + 自己起子进程**（阶段 221 新写的路，完全不碰 libvte）。
//!
//! ## 跑法（无桌面用 xvfb-run）
//!
//! ```bash
//! # 本机装了 libvte：走 VTE
//! xvfb-run -a cargo run --example vte_optional_smoke
//!
//! # 模拟「系统没装 libvte」（两种写法等价，选一种）
//! PUTTYPLUS_NO_VTE=1 PUTTYPLUS_EXPECT_NO_VTE=1 \
//!   xvfb-run -a cargo run --example vte_optional_smoke
//! PUTTYPLUS_VTE_LIB=/nonexistent/libvte.so PUTTYPLUS_EXPECT_NO_VTE=1 \
//!   xvfb-run -a cargo run --example vte_optional_smoke
//! ```

use std::cell::RefCell;
use std::rc::Rc;

use gtk::prelude::*;

use puttyplus::termview::{TermView, vte_available};

/// 跑 GTK 主循环 ms 毫秒（例子没法进 app.run()，只能自己泵）。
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

/// 等某个条件成立（最多 timeout 毫秒）。返回是否成立。
fn wait_until(timeout_ms: u64, mut f: impl FnMut() -> bool) -> bool {
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(timeout_ms);
    while std::time::Instant::now() < deadline {
        if f() {
            return true;
        }
        pump(50);
    }
    f()
}

fn main() {
    gtk::init().expect("gtk init");

    // ⚠️ **别碰用户真实配置**（AGENTS.md 第 6 条）
    let home = std::env::temp_dir().join(format!("pp-vte-optional-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).unwrap();
    unsafe {
        std::env::set_var("HOME", &home);
        std::env::set_var("XDG_CONFIG_HOME", home.join(".config"));
        std::env::set_var("PUTTYPLUS_SETTINGS_INI", home.join("settings.ini"));
        std::env::set_var("PUTTYPLUS_DB_INI", home.join("databases.ini"));
        std::env::set_var("PUTTYPLUS_CONN_INI", home.join("connections.ini"));
        std::env::set_var("PUTTYPLUS_HIST_INI", home.join("history.ini"));
        std::env::set_var("PUTTYPLUS_COLS_INI", home.join("columns.ini"));
        std::env::set_var("PUTTYPLUS_RECENT_INI", home.join("recent.ini"));
        std::env::set_var("PUTTYPLUS_VAULT", home.join("vault.bin"));
    }

    /* ---- 1) 探测结果与期望一致 ---- */

    let expect_no_vte = std::env::var("PUTTYPLUS_EXPECT_NO_VTE")
        .map(|v| v.trim() == "1")
        .unwrap_or(false);
    let avail = vte_available();
    println!("[1] 本机 libvte 可用：{avail}（期望不可用：{expect_no_vte}）");
    if expect_no_vte {
        assert!(
            !avail,
            "期望「本机没有 libvte」，但探测结果是有 —— \
             PUTTYPLUS_NO_VTE / PUTTYPLUS_VTE_LIB 没生效？"
        );
    }

    /* ---- 2) 不管有没有 libvte，都得建得出终端控件 ---- */

    let term = TermView::new();
    let widget = term.widget();
    assert!(
        TermView::is_terminal_widget(widget),
        "新建的控件不被认作终端（is_terminal_widget 为 false）"
    );
    // ⚠️ **必须挂进窗口**：VTE 只有在 widget 被 realize 之后才会处理输出。
    let win = gtk::Window::new();
    win.set_default_size(800, 500);
    win.set_child(Some(widget));
    win.present();
    pump(300);
    println!("[2] 终端控件建出来了（没因为缺 libvte 而失败）");

    /* ---- 3) 喂字节 ⇒ 屏幕读得回来 ---- */

    const MARK: &str = "PP_OPTIONAL_VTE_OK";
    term.feed(format!("{MARK}\r\n").as_bytes());
    let shown = wait_until(5_000, || {
        term.visible_text().unwrap_or_default().contains(MARK)
    });
    let eff = puttyplus::settings::effective_term_backend();
    assert!(
        shown,
        "喂进去的字节没显示出来（实际后端：{eff}）\n屏幕内容：\n{}",
        term.visible_text().unwrap_or_default()
    );
    println!("[3] 喂进去的字节能读回来（实际后端：{eff}）");

    /* ---- 4) 没 libvte ⇒ 必须退回 ghostty ---- */

    if !avail {
        assert_eq!(
            eff,
            puttyplus::settings::BACKEND_GHOSTTY,
            "本机没有 libvte 时，实际生效的后端必须是 ghostty，实际是 {eff}"
        );
        println!("[4] 没有 libvte ⇒ 已自动退回 ghostty");
    } else {
        println!("[4] 本机有 libvte ⇒ 后端按设置/平台默认走（{eff}）");
    }

    /* ---- 5) PTY 层自己开 pty + 自己起子进程（完全不碰 libvte） ---- */

    let pty = puttyplus::platform::pty::PtySession::new().expect("开 pty");
    let (tx, rx) = std::sync::mpsc::channel::<Vec<u8>>();
    pty.spawn_reader(Box::new(move |bytes| {
        let _ = tx.send(bytes.to_vec());
    }))
    .expect("起 pty 读线程");

    let spawn_result: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
    let slot = Rc::clone(&spawn_result);
    pty.spawn_async(
        "/",
        &["/bin/sh", "-c", "echo PP_PTY_SPAWN_OK"],
        &["PATH=/usr/bin:/bin"],
        move |res| match res {
            Ok(pid) => {
                // ⚠️ 我们起子进程时带了 G_SPAWN_DO_NOT_REAP_CHILD ⇒ 这里
                //    必须有人收尸（这个冒烟没有终端去 watch_child）。
                gtk::glib::child_watch_add_local(pid, |_, _| {});
                *slot.borrow_mut() = Some("ok".into());
            }
            Err(e) => *slot.borrow_mut() = Some(e),
        },
    );

    let mut got = String::new();
    let seen = wait_until(8_000, || {
        while let Ok(bytes) = rx.try_recv() {
            got.push_str(&String::from_utf8_lossy(&bytes));
        }
        got.contains("PP_PTY_SPAWN_OK")
    });
    let spawn_msg = spawn_result.borrow().clone();
    assert_eq!(
        spawn_msg.as_deref(),
        Some("ok"),
        "起子进程失败：{spawn_msg:?}"
    );
    assert!(
        seen,
        "子进程的输出没从 pty 读回来（自建 pty + spawn 那条路断了？）\n读到：{got:?}"
    );
    println!("[5] 自建 pty + 自起子进程通了（不依赖 libvte）");

    /* ---- 6) 所有权回归：句柄先析构，控件还在容器里 ⇒ 不能被提前 finalize ---- */
    //
    // ⚠️ `vte_terminal_new()` 返回的是**浮动引用**（GtkWidget）。dlopen 层
    //    要是直接 `from_glib_full` 接管它，控件挂进容器之后我们这份句柄
    //    一析构就会把**容器手里的控件**引用计数打到 0 ⇒ 提前 finalize
    //    ⇒ 后面谁再碰它就是 use-after-free（详见 `vteffi::VteTerm::new`）。
    //    这条就是钉那个的：先 `drop` 句柄，再从容器里把控件摸回来接着用。
    #[cfg(all(target_os = "linux", feature = "vte"))]
    if avail {
        use puttyplus::termview::vteffi::{Format, VteTerm};

        let win2 = gtk::Window::new();
        win2.set_default_size(600, 400);
        let owned = VteTerm::new().expect("本机应有 libvte");
        win2.set_child(Some(owned.widget()));
        win2.present();
        pump(200);
        // 句柄先走（应用里 TermView 会被搬进各种闭包，析构顺序不由我们定）
        drop(owned);

        let child = win2.child().expect("窗口里的终端控件不见了");
        let back = VteTerm::from_widget(&child).expect("容器里的控件已经不是 VTE 终端了（被提前 finalize？）");
        back.feed(b"PP_STILL_ALIVE\r\n");
        pump(200);
        let txt = back.text_format(Format::Text).unwrap_or_default();
        assert!(
            txt.contains("PP_STILL_ALIVE"),
            "句柄析构后控件就废了（浮动引用没 sink）\n屏幕：\n{txt}"
        );
        win2.close();
        println!("[6] 句柄先析构，容器里的 VTE 控件仍然活着（浮动引用已 sink）");
    }

    println!("vte_optional_smoke: 全部通过");
}
