//! 数据库清单管理器的**全按钮**冒烟（阶段 222）。
//!
//! ⚠️ **为什么要「全按钮」**：阶段 219 的头几版单测全绿，程序里却有两个
//! 一眼就能看出来的毛病（点「新建…」没反应、点「保存」不生效）——因为
//! **单测根本不进 GUI**。⇒ 这一条把每个按钮都点一遍，并断言**看得见的
//! 结果**：
//!
//! ⓪ 启动迁移：预置一条「按会话」的老连接 ⇒ 进清单 ＋ **老组一条不删**；
//! ① 没有 SSH 会话 ⇒ 「连接」置灰 ＋ 提示行；
//! ② 新建：地址留空 → 保存 ⇒ 提示写在框里、**窗口不关**；
//! ③ 新建：填好 → **取消** ⇒ 什么都没存；
//! ④ 新建：填好（带密码）→ 保存 ⇒ 清单多一条；**没有凭据库 ⇒ 明文**
//!    ＋ 文件权限 600；
//! ⑤ 新建：**重名** ⇒ 被拒、框不关、清单不变；
//! ⑥ 修改：改名 ＋ 改地址 ⇒ 生效（旧名没了）；
//! ⑦ 删除：确认框 ⇒ 清单少一条；
//! ⑧ 列表空了之后点「修改…」「删除…」⇒ **不开出空对话框**、清单不变；
//! ⑨ 有临时凭据库 ⇒ 带密码的新条目落**凭据库**，ini 里**没有明文**。
//!
//! ⚠️ **不碰用户真实配置**：所有 PUTTYPLUS_*_INI 与 PUTTYPLUS_VAULT 都指到
//! 临时文件（AGENTS.md 规则 7）。
//!
//! 运行（无桌面时用 xvfb-run）：
//!   xvfb-run -a cargo run --example dbmgr_ui_smoke

use gtk::prelude::*;
use puttyplus::backend::dbstore::{self, PwSrc};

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

fn widgets(w: &gtk::Widget, out: &mut Vec<gtk::Widget>) {
    out.push(w.clone());
    let mut c = w.first_child();
    while let Some(cur) = c {
        widgets(&cur, out);
        c = cur.next_sibling();
    }
}

fn all<T: Clone + IsA<gtk::Widget>>(root: &gtk::Widget) -> Vec<T> {
    let mut ws = Vec::new();
    widgets(root, &mut ws);
    ws.into_iter()
        .filter_map(|w| w.downcast::<T>().ok())
        .collect()
}

fn win(title: &str) -> Option<gtk::Window> {
    for w in gtk::Window::list_toplevels() {
        let Some(w) = w.downcast::<gtk::Window>().ok() else {
            continue;
        };
        if w.title().as_deref() == Some(title) {
            return Some(w);
        }
    }
    None
}

fn fail(msg: &str) -> ! {
    eprintln!("[数据库清单冒烟] 失败：{msg}");
    std::process::exit(1);
}

fn click_button(root: &gtk::Widget, label: &str) -> bool {
    for b in all::<gtk::Button>(root) {
        if b.label().as_deref() == Some(label) {
            b.emit_clicked();
            return true;
        }
    }
    false
}

/// 对话框里的输入框（顺序 = 版式顺序：名字 / 地址 / 端口 / 用户 / 库 / 密码）。
fn entries_of(root: &gtk::Widget) -> Vec<gtk::Entry> {
    all::<gtk::Entry>(root)
}

fn labels_of(root: &gtk::Widget) -> Vec<String> {
    all::<gtk::Label>(root)
        .into_iter()
        .map(|l| l.text().to_string())
        .collect()
}

fn list_box(mgr: &gtk::Window) -> Option<gtk::ListBox> {
    all::<gtk::ListBox>(mgr.upcast_ref::<gtk::Widget>())
        .into_iter()
        .next()
}

/// 按**名字**选中一行（清单按名字排序 ⇒ 靠行号会选错）。
fn select_named(mgr: &gtk::Window, name: &str) -> bool {
    let Some(lb) = list_box(mgr) else { return false };
    let mut i = 0;
    while let Some(row) = lb.row_at_index(i) {
        let texts = labels_of(row.upcast_ref::<gtk::Widget>());
        if texts.iter().any(|t| t == name) {
            lb.select_row(Some(&row));
            return true;
        }
        i += 1;
    }
    false
}

fn ini_text() -> String {
    std::fs::read_to_string(std::env::var("PUTTYPLUS_DB_INI").unwrap()).unwrap_or_default()
}

fn main() {
    gtk::init().expect("gtk init");
    let dir = std::env::temp_dir().join(format!("pp_dbmgr_smoke_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("建临时目录");
    let db_ini = dir.join("databases.ini");
    // ⚠️ 凭据库先指到一个**不存在**的文件 ⇒ 模拟「凭据库没启用」
    let vault = dir.join("vault.bin");
    unsafe {
        std::env::set_var("PUTTYPLUS_DB_INI", &db_ini);
        std::env::set_var("PUTTYPLUS_CONN_INI", dir.join("connections.ini"));
        std::env::set_var("PUTTYPLUS_RECENT_INI", dir.join("recent.ini"));
        std::env::set_var("PUTTYPLUS_SETTINGS_INI", dir.join("settings.ini"));
        std::env::set_var("PUTTYPLUS_HIST_INI", dir.join("history.ini"));
        std::env::set_var("PUTTYPLUS_COLS_INI", dir.join("cols.ini"));
        std::env::set_var("PUTTYPLUS_VAULT", &vault);
    }
    puttyplus::theme::apply(puttyplus::theme::Theme::Light);

    /* ---- ⓪ 启动迁移：老连接进清单，老组一条不删 ---- */
    std::fs::write(
        &db_ini,
        "[root@10.0.0.9:22]\ncount=1\n\n[root@10.0.0.9:22/老库]\nproto=pg\nhost=127.0.0.1\nport=5432\nuser=postgres\ndbname=old\n",
    )
    .unwrap();
    if !dbstore::migrate_sessions_to_global() {
        fail("第一次迁移应当真的写盘");
    }
    let list = dbstore::global_list();
    if list.len() != 1 || list[0].name() != "老库" {
        fail(&format!("迁移后清单应当有 1 条「老库」，实际 {list:?}"));
    }
    if dbstore::list("root@10.0.0.9:22").len() != 1 {
        fail("迁移**不许**删老会话组（侧栏树照旧能用）");
    }
    if dbstore::migrate_sessions_to_global() {
        fail("第二次迁移不该再写盘（打过标记）");
    }
    println!("[0/9] 启动迁移：老连接进清单 ＋ 老组还在 ＋ 一次性 ✔");

    /* ---- 打开管理器 ---- */
    puttyplus::dbmgr::open(None, None, None);
    pump(700);
    let mgr_title = puttyplus::windows::ToolKind::Db.title();
    let mgr = win(mgr_title).unwrap_or_else(|| fail("数据库清单窗口没出现"));
    let mroot = mgr.upcast_ref::<gtk::Widget>().clone();

    /* ---- ① 没有 SSH 会话 ⇒ 「连接」置灰 ＋ 提示行 ---- */
    let conn_btn = all::<gtk::Button>(&mroot)
        .into_iter()
        .find(|b| b.label().as_deref() == Some("连接"))
        .unwrap_or_else(|| fail("管理器里找不到「连接」按钮"));
    if conn_btn.is_sensitive() {
        fail("没有 SSH 会话时「连接」应当置灰");
    }
    if !labels_of(&mroot).iter().any(|t| t.contains("还没有打开的 SSH 会话")) {
        fail("没有 SSH 会话时应当有一行提示");
    }
    println!("[1/9] 无 SSH 会话 ⇒ 「连接」置灰 ＋ 提示行 ✔");

    /* ---- ② 新建：地址留空 ⇒ 提示 ＋ 窗口不关 ---- */
    if !click_button(&mroot, "新建…") {
        fail("管理器里找不到「新建…」按钮");
    }
    pump(600);
    let dlg = win("新建数据库连接").unwrap_or_else(|| fail("「新建数据库连接」对话框没出现"));
    let droot = dlg.upcast_ref::<gtk::Widget>().clone();
    let es = entries_of(&droot);
    if es.len() < 6 {
        fail(&format!("对话框输入框应当 ≥6 个，实际 {}", es.len()));
    }
    es[1].set_text("");
    if !click_button(&droot, "保存") {
        fail("对话框里找不到「保存」按钮");
    }
    pump(600);
    if win("新建数据库连接").is_none() {
        fail("地址留空时对话框不该被关掉（要让用户当场改）");
    }
    if !labels_of(&droot).iter().any(|t| t.contains("数据库地址不能为空")) {
        fail("地址留空 ⇒ 应当把原因写在对话框里");
    }
    println!("[2/9] 新建·地址为空 ⇒ 有提示、窗口还在 ✔");

    /* ---- ③ 新建：取消 ⇒ 什么都没存 ---- */
    es[1].set_text("127.0.0.1");
    if !click_button(&droot, "取消") {
        fail("对话框里找不到「取消」按钮");
    }
    pump(600);
    if dbstore::global_list().len() != 1 {
        fail("点了「取消」却把条目存进去了");
    }
    println!("[3/9] 新建·取消 ⇒ 什么都没存 ✔");

    /* ---- ④ 新建：填好（带密码）⇒ 清单多一条；无凭据库 ⇒ 明文 ＋ 600 ---- */
    if !click_button(&mroot, "新建…") {
        fail("管理器里找不到「新建…」按钮");
    }
    pump(600);
    let dlg = win("新建数据库连接").unwrap_or_else(|| fail("对话框第二次没出现"));
    let droot = dlg.upcast_ref::<gtk::Widget>().clone();
    let es = entries_of(&droot);
    es[0].set_text("生产库");
    es[1].set_text("10.0.0.5");
    es[2].set_text("5432");
    es[3].set_text("postgres");
    es[4].set_text("prod");
    es[5].set_text("pp-secret-222");
    if !click_button(&droot, "保存") {
        fail("对话框里找不到「保存」按钮");
    }
    pump(800);
    let list = dbstore::global_list();
    if list.len() != 2 {
        fail(&format!("保存后清单应当有 2 条，实际 {list:?}"));
    }
    let e = dbstore::global_get("生产库").unwrap_or_else(|| fail("清单里没有「生产库」"));
    if e.profile.host != "10.0.0.5" || e.profile.dbname != "prod" {
        fail(&format!("存进去的内容不对：{:?}", e.profile));
    }
    if e.pw_src != PwSrc::Plain {
        fail(&format!("没有凭据库时密码应当退明文，实际 {:?}", e.pw_src));
    }
    if !ini_text().contains("pp-secret-222") {
        fail("明文落点应当写进 databases.ini");
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&db_ini).unwrap().permissions().mode() & 0o777;
        if mode != 0o600 {
            fail(&format!("存了明文密码的文件权限必须是 600，实际 {mode:o}"));
        }
    }
    println!("[4/9] 新建·保存 ⇒ 清单多一条；无凭据库 ⇒ 明文 ＋ 权限 600 ✔");

    /* ---- ⑤ 新建：重名 ⇒ 被拒、框不关、清单不变 ---- */
    if !click_button(&mroot, "新建…") {
        fail("管理器里找不到「新建…」按钮");
    }
    pump(600);
    let dlg = win("新建数据库连接").unwrap_or_else(|| fail("对话框第三次没出现"));
    let droot = dlg.upcast_ref::<gtk::Widget>().clone();
    let es = entries_of(&droot);
    es[0].set_text("生产库");
    es[1].set_text("10.0.0.6");
    if !click_button(&droot, "保存") {
        fail("对话框里找不到「保存」按钮");
    }
    pump(600);
    if win("新建数据库连接").is_none() {
        fail("重名时对话框不该关（要让用户改名）");
    }
    if !labels_of(&droot).iter().any(|t| t.contains("这个名字已经被别的数据库用了")) {
        fail("重名 ⇒ 应当把原因写在对话框里");
    }
    if dbstore::global_list().len() != 2 {
        fail("重名不该把清单改掉");
    }
    if !click_button(&droot, "取消") {
        fail("对话框里找不到「取消」按钮");
    }
    pump(500);
    println!("[5/9] 新建·重名 ⇒ 被拒、框不关、清单不变 ✔");

    /* ---- ⑥ 修改：改名 ＋ 改地址 ⇒ 生效 ---- */
    if !select_named(&mgr, "生产库") {
        fail("清单列表里找不到「生产库」这一行");
    }
    if !click_button(&mroot, "修改…") {
        fail("管理器里找不到「修改…」按钮");
    }
    pump(600);
    let dlg = win("修改数据库").unwrap_or_else(|| fail("「修改数据库」对话框没出现"));
    let droot = dlg.upcast_ref::<gtk::Widget>().clone();
    let es = entries_of(&droot);
    es[0].set_text("生产库（改名）");
    es[1].set_text("10.0.0.7");
    if !click_button(&droot, "保存") {
        fail("修改对话框里找不到「保存」按钮");
    }
    pump(800);
    if dbstore::global_get("生产库").is_some() {
        fail("改名后旧名字不该还在");
    }
    let e = dbstore::global_get("生产库（改名）")
        .unwrap_or_else(|| fail("改名后清单里没有新名字"));
    if e.profile.host != "10.0.0.7" {
        fail(&format!("改地址没生效：{:?}", e.profile));
    }
    if e.pw_src != PwSrc::Plain {
        fail("改名时明文密码应当跟着走");
    }
    println!("[6/9] 修改·改名＋改地址 ⇒ 生效、明文密码跟着走 ✔");

    /* ---- ⑦ 删除：确认框 ⇒ 少一条 ---- */
    if !select_named(&mgr, "生产库（改名）") {
        fail("清单列表里找不到「生产库（改名）」这一行");
    }
    if !click_button(&mroot, "删除") {
        fail("管理器里找不到「删除」按钮");
    }
    pump(700);
    let cdlg = win("删除数据库").unwrap_or_else(|| fail("删除确认框没出现"));
    let croot = cdlg.upcast_ref::<gtk::Widget>().clone();
    if !labels_of(&croot).iter().any(|t| t.contains("只删清单里的这条配置")) {
        fail("删除确认框应当说清影响面");
    }
    if !click_button(&croot, "删除") {
        fail("确认框里找不到「删除」按钮");
    }
    pump(800);
    if dbstore::global_list().len() != 1 {
        fail("确认删除后清单应当只剩 1 条");
    }
    println!("[7/9] 删除 ⇒ 清单少一条 ✔");

    /* ---- ⑧ 空列表点「修改…」「删除…」⇒ 不开出空对话框、清单不变 ---- */
    if !select_named(&mgr, "老库") {
        fail("应当还剩「老库」这一行");
    }
    if !click_button(&mroot, "删除") {
        fail("管理器里找不到「删除」按钮");
    }
    pump(700);
    let cdlg = win("删除数据库").unwrap_or_else(|| fail("第二次删除确认框没出现"));
    if !click_button(cdlg.upcast_ref::<gtk::Widget>(), "删除") {
        fail("确认框里找不到「删除」按钮");
    }
    pump(800);
    if !dbstore::global_list().is_empty() {
        fail("两条都删掉后清单应当空了");
    }
    if !click_button(&mroot, "修改…") {
        fail("管理器里找不到「修改…」按钮");
    }
    pump(600);
    if win("修改数据库").is_some() {
        fail("列表为空时点「修改…」不该开出一个空对话框");
    }
    if !click_button(&mroot, "删除") {
        fail("管理器里找不到「删除」按钮");
    }
    pump(600);
    if win("删除数据库").is_some() {
        fail("列表为空时点「删除」不该开出确认框");
    }
    println!("[8/9] 空列表点「修改…」「删除…」⇒ 不开空对话框、清单不变 ✔");

    /* ---- ⑨ 有临时凭据库 ⇒ 密码落凭据库，ini 里没有明文 ---- */
    puttyplus::vault::create("", &[]).expect("建临时明文凭据库");
    if puttyplus::vault::state() != puttyplus::vault::State::Plain {
        fail("临时凭据库应当处于 Plain 状态");
    }
    if !click_button(&mroot, "新建…") {
        fail("管理器里找不到「新建…」按钮");
    }
    pump(600);
    let dlg = win("新建数据库连接").unwrap_or_else(|| fail("对话框（凭据库那次）没出现"));
    let droot = dlg.upcast_ref::<gtk::Widget>().clone();
    let es = entries_of(&droot);
    es[0].set_text("加密库");
    es[1].set_text("10.0.0.8");
    es[5].set_text("pp-vault-333");
    if !click_button(&droot, "保存") {
        fail("对话框里找不到「保存」按钮");
    }
    pump(900);
    let e = dbstore::global_get("加密库").unwrap_or_else(|| fail("清单里没有「加密库」"));
    if e.pw_src != PwSrc::Vault {
        fail(&format!("有凭据库时密码应当进凭据库，实际 {:?}", e.pw_src));
    }
    if ini_text().contains("pp-vault-333") {
        fail("密码进了凭据库 ⇒ databases.ini 里**不许**再留明文");
    }
    println!("[9/9] 有凭据库 ⇒ 密码落凭据库、ini 无明文 ✔");

    let _ = std::fs::remove_dir_all(&dir);
    println!("[数据库清单冒烟] 全部通过");
    std::process::exit(0);
}
