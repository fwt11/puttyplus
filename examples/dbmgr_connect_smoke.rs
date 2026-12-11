//! 「连接」这一下真的走通（阶段 222）：清单 → 工作台，**密码自动带上**。
//!
//! 断言：
//! 1. 调 dbmgr::connect_entry（**与「连接」按钮同一个函数**）之后，
//!    工作台的「当前连接」是**清单那条**、来源是 Global；
//! 2. 真正发出去的参数摘要（last_connect_probe_now）**带了密码**，
//!    地址/端口/用户/库名都对 ⇒ 不用每次输密码；
//! 3. **同名老条目不许顶掉全局条目**（预置一条同名的按会话老连接，地址不同
//!    ⇒ 连的必须是清单那条，否则会连错库）；
//! 4. 清单里没有的名字 ⇒ 返回**当场错**（管理窗口据此不关窗）；
//! 5. 非 SSH 会话 ⇒ 返回当场错。
//!
//! ⚠️ 不连网：会话指向一个连不上的端口；连接命令发出去就够断言了。
//! ⚠️ 不碰用户真实配置：所有 PUTTYPLUS_*_INI 与 PUTTYPLUS_VAULT 都指到临时文件。
//!
//! 运行（无桌面时用 xvfb-run）：
//!   xvfb-run -a cargo run --example dbmgr_connect_smoke

use std::rc::Rc;

use gtk::prelude::*;
use puttyplus::args::ConnOptions;
use puttyplus::backend::dbstore;
use puttyplus::panel::{dbui, SftpPanel};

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

fn fail(msg: &str) -> ! {
    eprintln!("[数据库连接冒烟] 失败：{msg}");
    std::process::exit(1);
}

fn main() {
    let dir = std::env::temp_dir().join(format!("pp_dbmgr_conn_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("建临时目录");
    let db_ini = dir.join("databases.ini");
    unsafe {
        std::env::set_var("PUTTYPLUS_DB_INI", &db_ini);
        std::env::set_var("PUTTYPLUS_CONN_INI", dir.join("connections.ini"));
        std::env::set_var("PUTTYPLUS_RECENT_INI", dir.join("recent.ini"));
        std::env::set_var("PUTTYPLUS_SETTINGS_INI", dir.join("settings.ini"));
        std::env::set_var("PUTTYPLUS_HIST_INI", dir.join("history.ini"));
        std::env::set_var("PUTTYPLUS_COLS_INI", dir.join("cols.ini"));
        std::env::set_var("PUTTYPLUS_VAULT", dir.join("vault.bin"));
    }
    // 预置：清单一条（明文密码）＋ 一条**同名**的按会话老连接（地址不同）
    std::fs::write(
        &db_ini,
        "[u@127.0.0.1:1]\ncount=1\n\n[u@127.0.0.1:1/生产库]\nproto=pg\nhost=10.9.9.9\nport=5432\nuser=old\ndbname=old\n\n[dbs]\nmigrated=true\n\n[dbs/生产库]\nproto=pg\nhost=127.0.0.1\nport=5432\nuser=postgres\ndbname=prod\npw_src=plain\npassword=pp-pw-777\n",
    )
    .unwrap();

    gtk::init().expect("gtk init");
    puttyplus::theme::apply(puttyplus::theme::Theme::Light);

    let opts = ConnOptions {
        proto: "ssh".into(),
        host: "127.0.0.1".into(),
        port: 1,
        user: "u".into(),
        ..Default::default()
    };
    let panel = SftpPanel::new(&opts);
    pump(200);
    let st = Rc::clone(&panel.st);

    /* ---- ① ② ③ 连接清单里那条 ---- */
    let err = puttyplus::dbmgr::connect_entry(&st, "生产库");
    pump(200);
    if let Some(msg) = &err {
        // 连不上是正常的（没有真服务器）；但**不许**是配置类的当场错
        if !msg.contains("SSH") {
            fail(&format!("connect_entry 不该返回配置类错误：{msg}"));
        }
    }
    let (p, src) = dbui::current_conn_now(&st)
        .unwrap_or_else(|| fail("连接之后工作台应当有「当前连接」"));
    if src != dbui::ConnSrc::Global {
        fail("当前连接的来源应当是全局清单（Global）");
    }
    if p.host != "127.0.0.1" || p.port != 5432 || p.user != "postgres" || p.dbname != "prod" {
        fail(&format!(
            "连的必须是**清单那条**（同名老条目不许顶掉）：{:?}",
            p
        ));
    }
    println!("[1/4] 当前连接 = 清单那条（Global），同名老条目没顶掉 ✔");

    let probe = dbui::last_connect_probe_now(&st)
        .unwrap_or_else(|| fail("应当记下真正发出去的连接参数"));
    if !probe.has_password {
        fail("发出去的连接**没带密码** ⇒ 每次都要重输（这正是要修的问题）");
    }
    if probe.src != dbui::ConnSrc::Global
        || probe.host != "127.0.0.1"
        || probe.port != 5432
        || probe.user != "postgres"
        || probe.dbname != "prod"
    {
        fail(&format!("发出去的参数不对：{probe:?}"));
    }
    println!("[2/4] 发出去的连接参数带了密码、地址端口都对 ✔");

    /* ---- ④ 清单里没有的名字 ⇒ 当场错 ---- */
    let err = puttyplus::dbmgr::connect_entry(&st, "压根没有这条");
    match err {
        Some(msg) if msg.contains("清单里找不到") => {
            println!("[3/4] 清单里没有 ⇒ 返回当场错（窗口据此不关）✔");
        }
        other => fail(&format!("清单里没有时应当返回「清单里找不到」，实际 {other:?}")),
    }

    /* ---- ⑤ 非 SSH 会话 ⇒ 当场错 ---- */
    {
        let opts2 = ConnOptions {
            proto: "telnet".into(),
            host: "127.0.0.1".into(),
            port: 1,
            user: "u".into(),
            ..Default::default()
        };
        let panel2 = SftpPanel::new(&opts2);
        pump(150);
        let st2 = Rc::clone(&panel2.st);
        match puttyplus::dbmgr::connect_entry(&st2, "生产库") {
            Some(msg) if msg.contains("SSH") => {
                println!("[4/4] 非 SSH 会话 ⇒ 返回当场错 ✔");
            }
            other => fail(&format!("非 SSH 会话应当返回当场错，实际 {other:?}")),
        }
    }

    let _ = dbstore::global_list();
    let _ = std::fs::remove_dir_all(&dir);
    println!("[数据库连接冒烟] 全部通过");
    std::process::exit(0);
}
