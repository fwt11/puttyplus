//! **端口映射清单的 GUI 冒烟**（阶段 237）。
//!
//! 钉住用户 2026-12-16 的三条要求：
//! ① 端口映射像数据库 / 代理那样**存下来**（全局清单、落 connections.ini）；
//! ② **点按钮后能选映射哪个端口**（顶栏那颗「端口映射…」按钮 ＋ 选一条
//!    就能落地）；
//! ③ 顶栏**有那颗按钮**。
//!
//! 断言清单：
//! ⓪ 顶栏有「端口映射…」按钮（按 tooltip 找）＋ 点它开得出清单窗口；
//! ① 没有 SSH 会话 ⇒ 两个落地按钮**置灰** ＋ 有提示行；
//! ② 新建：填好 ⇒ 清单多一条 ＋ **connections.ini 的 [portmaps] 里真落盘**
//!    （落盘的值是**内部形规则串**——连接配置与进程内 worker 都能用）；
//! ③ 新建：**重名** ⇒ 被拒、清单不变；
//! ④ 选一条 ⇒ 「启用」没有会话 ⇒ **提示行写明原因**（不许静默没反应）；
//! ⑤ 「保存到连接配置」没有会话 ⇒ **给出明确原因**（不许静默失败）；
//! ⑥ 删除：确认框 ⇒ 清单少一条、ini 里那条也没了。
//!
//! ## 阶段 242 追加（用户 2026-12-17）
//!
//! ⑦ 按钮叫「**启用**」（不是「现在启用」）＋ **不是蓝色的**（没有
//!    `suggested-action` 类 ⇒ 用户明确说「也不需要是蓝色的」）；
//! ⑧ 状态列**带颜色**（已启用 ⇒ 绿色 `pp-state-ok`）；
//! ⑨ **双击**那一行 ⇒ 停用（发 `ForwardSetEnabled(false)`）；
//! ⑩ **右键**那一行 ⇒ 弹出菜单（停用 / 保存到连接配置 / 修改… / 删除）
//!    ＋ 点菜单里那一条也真发命令。
//!
//! ⚠️ **不碰用户真实配置**：isolate_configs 把所有 ini 指到临时目录
//!    （AGENTS.md 规则 7）。
//!
//! 运行（无桌面时用 xvfb-run）：
//!   xvfb-run -a cargo run --example portmap_smoke

use gtk::prelude::*;
use std::rc::Rc;

use puttyplus::portmaps::{self, PortMapEntry};
use puttyplus::sidebar::Sidebar;
use puttyplus::tabs::Tabs;
use puttyplus::topbar;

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

/// 按标题找窗口（**进程内**找 ⇒ 不受 locale 影响）。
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
    eprintln!("[端口映射清单冒烟] 失败：{msg}");
    std::process::exit(1);
}

/// 点**真按钮**（按标签）。
fn click_button(root: &gtk::Widget, label: &str) -> bool {
    for b in all::<gtk::Button>(root) {
        if b.label().as_deref() == Some(label) {
            b.emit_clicked();
            return true;
        }
    }
    false
}

/// 按 **placeholder** 找输入框（比按下标稳：栈里三页的字段都在树里）。
fn entry_by_placeholder(root: &gtk::Widget, ph: &str) -> Option<gtk::Entry> {
    all::<gtk::Entry>(root)
        .into_iter()
        .find(|e| e.placeholder_text().as_deref() == Some(ph))
}

fn labels_of(root: &gtk::Widget) -> Vec<String> {
    all::<gtk::Label>(root)
        .into_iter()
        .map(|l| l.text().to_string())
        .collect()
}

/// 按**名字**选中清单里的一行（清单按名字排序 ⇒ 靠行号会选错）。
fn select_named(mgr: &gtk::Window, name: &str) -> bool {
    let Some(lb) = all::<gtk::ListBox>(mgr.upcast_ref::<gtk::Widget>())
        .into_iter()
        .next()
    else {
        return false;
    };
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
    let p = std::env::var("PUTTYPLUS_CONN_INI").unwrap();
    std::fs::read_to_string(p).unwrap_or_default()
}

/// 截一张图（**可选**：`PP_PORTMAP_SHOT=/path` 时才截）。
///
/// ⚠️ 用 ImageMagick 的 `import` 截整屏（Xvfb 下只有本程序）⇒ 不用自己
///   折腾 GTK 离屏渲染。截不到**不算测试失败**（只是没图）。
fn shot(path: &str) {
    match std::process::Command::new("import")
        .args(["-window", "root", path])
        .status()
    {
        Ok(s) if s.success() => println!("[信息] 截图已存：{path}"),
        Ok(s) => println!("[信息] 截图命令退出码 {s}（没截到，不影响测试结果）"),
        Err(e) => println!("[信息] 截图失败（{e}）——不影响测试结果"),
    }
}

fn main() {
    // ⚠️ **配置隔离**（AGENTS.md 规则 7）：不许碰用户真实的 connections.ini
    let home = puttyplus::uitest::isolate_configs("portmap");
    gtk::init().expect("gtk init");
    // ⚠️ **主题可用环境变量切**（人工看配色时用）：`PP_PORTMAP_THEME=dark`
    //   ⇒ 换成深色主题跑一遍（颜色是按主题令牌来的 ⇒ 要一起验）。
    let theme = match std::env::var("PP_PORTMAP_THEME").as_deref() {
        Ok("dark") => puttyplus::theme::Theme::Dark,
        Ok("contrast") => puttyplus::theme::Theme::HighContrast,
        _ => puttyplus::theme::Theme::Light,
    };
    puttyplus::theme::apply(theme);

    let app = gtk::Application::new(Some("pp.portmap.smoke"), Default::default());
    let app2 = app.clone();
    app.connect_activate(move |_| {
        let app = app2.clone();
        let tabs = Rc::new(Tabs::new());
        let sb = Rc::new(Sidebar::new(Rc::clone(&tabs)));
        let toggle: Rc<dyn Fn()> = Rc::new(|| {});
        let title = gtk::Label::new(Some("prod-01"));
        let main_win = gtk::ApplicationWindow::new(&app);
        main_win.set_default_size(1200, 260);
        let header = topbar::build_header(&main_win, &tabs, &toggle, &sb, &title);
        main_win.set_titlebar(Some(&header));
        main_win.present();
        pump(300);

        /* ---- ⓪ 顶栏那颗「端口映射…」按钮 ---- */
        let mut btns = Vec::new();
        widgets(header.upcast_ref::<gtk::Widget>(), &mut btns);
        let fwd_btn = btns
            .iter()
            .filter_map(|w| w.downcast_ref::<gtk::Button>())
            .find(|b| {
                b.tooltip_text()
                    .map(|t| t.contains("端口映射"))
                    .unwrap_or(false)
            })
            .cloned();
        let Some(fwd_btn) = fwd_btn else {
            fail("顶栏右端没有那颗「端口映射…」按钮");
        };
        println!("[0/14] 顶栏有「端口映射…」按钮 ✔");

        // 点它 ⇒ 清单窗口开出来
        fwd_btn.emit_clicked();
        pump(600);
        let mgr_title = puttyplus::windows::ToolKind::PortMaps.title();
        let mgr = win(&mgr_title).unwrap_or_else(|| fail("点顶栏那颗按钮，端口映射窗口没出现"));
        let mroot = mgr.upcast_ref::<gtk::Widget>().clone();
        if !portmapui_open() {
            fail("端口映射窗口没有登记成工具窗");
        }
        println!("[1/14] 点它 ⇒ 端口映射窗口开出来了 ✔");

        /* ---- ① 没有 SSH 会话 ⇒ 两个落地按钮置灰 ＋ 有提示 ---- */
        // ⚠️ **菜单项也是 Button**（弹层挂在列表上 ⇒ 在控件树里）⇒ 找按钮
        //   时**排除菜单项**（它们带 `pp-menu-item` 类）。
        let b_enable = all::<gtk::Button>(&mroot)
            .into_iter()
            .find(|b| {
                b.label().as_deref() == Some("启用")
                    && !b.css_classes().iter().any(|c| c == "pp-menu-item")
            })
            .unwrap_or_else(|| fail("清单窗口里找不到「启用」按钮"));
        // ⚠️ **不许是蓝色的**（用户 2026-12-17：「也不需要是蓝色的」）⇒
        //   `suggested-action` 就是主题里的蓝色强调按钮。
        if b_enable.css_classes().iter().any(|c| c == "suggested-action") {
            fail("「启用」按钮不该是蓝色强调按钮（suggested-action）");
        }
        if b_enable.css_classes().iter().any(|c| c == "pp-primary") {
            fail("「启用」按钮不该是主色按钮（pp-primary）");
        }
        let b_save = all::<gtk::Button>(&mroot)
            .into_iter()
            .find(|b| b.label().as_deref() == Some("保存到连接配置"))
            .unwrap_or_else(|| fail("清单窗口里找不到「保存到连接配置」按钮"));
        if b_enable.is_sensitive() || b_save.is_sensitive() {
            fail("没有 SSH 会话时两个落地按钮应当置灰");
        }
        if !labels_of(&mroot)
            .iter()
            .any(|t| t.contains("还没有打开的 SSH 会话"))
        {
            fail("没有 SSH 会话时应当有一行提示");
        }
        println!("[2/14] 无 SSH 会话 ⇒ 两个落地按钮置灰 ＋ 提示行 ✔");

        /* ---- ② 新建：填好 ⇒ 清单多一条 ＋ ini 里真落盘 ---- */
        if !click_button(&mroot, "新建…") {
            fail("清单窗口里找不到「新建…」按钮");
        }
        pump(500);
        let dlg = win("新建端口映射").unwrap_or_else(|| fail("「新建端口映射」对话框没出现"));
        let droot = dlg.upcast_ref::<gtk::Widget>().clone();
        let name_entry = entry_by_placeholder(&droot, "留空 = 用「监听端口→目标」当名字")
            .unwrap_or_else(|| fail("对话框里找不到「名字」输入框"));
        name_entry.set_text("web");
        entry_by_placeholder(&droot, "监听地址（默认 127.0.0.1）")
            .unwrap_or_else(|| fail("对话框里找不到「监听地址」输入框"))
            .set_text("127.0.0.1");
        entry_by_placeholder(&droot, "监听端口")
            .unwrap_or_else(|| fail("对话框里找不到「监听端口」输入框"))
            .set_text("8080");
        entry_by_placeholder(&droot, "目标主机（服务器侧解析）")
            .unwrap_or_else(|| fail("对话框里找不到「目标主机」输入框"))
            .set_text("db.internal");
        entry_by_placeholder(&droot, "目标端口")
            .unwrap_or_else(|| fail("对话框里找不到「目标端口」输入框"))
            .set_text("80");
        if !click_button(&droot, "保存") {
            fail("对话框里找不到「保存」按钮");
        }
        pump(700);
        let list = portmaps::load();
        if list.len() != 1 {
            fail(&format!("保存后清单应当有 1 条，实际 {list:?}"));
        }
        let e = &list[0];
        if e.name != "web" || e.rule.kind != 'L' || e.rule.spec != "127.0.0.1:8080:db.internal:80" {
            fail(&format!("存进去的内容不对：{e:?}"));
        }
        let text = ini_text();
        if !text.contains("[portmaps]") {
            fail(&format!("清单应当落在 connections.ini 的 [portmaps] 段：{text}"));
        }
        if !text.contains("web=L:127.0.0.1:8080:db.internal:80") {
            fail(&format!("落盘的值应当是内部形规则串：{text}"));
        }
        println!("[3/14] 新建 ⇒ 清单多一条 ＋ ini 里真落盘 ✔");

        /* ---- ② 附：这一条现在是「未启用」⇒ 状态列**不该是绿的** ---- */
        // ⚠️ **颜色要跟着状态走**（用户 2026-12-17：「启用停用最好带有颜色的
        //   状态显示」）⇒ 没开过的那条是**灰**的，不是绿的。
        {
            let colors = puttyplus::portmapui::status_colors();
            let c = colors
                .iter()
                .find(|c| !c.is_empty())
                .unwrap_or_else(|| fail(&format!("拿不到状态列渲染出来的颜色：{colors:?}")));
            let ok = puttyplus::theme::state_hex(puttyplus::theme::State::Ok).to_lowercase();
            if c.to_lowercase() == ok {
                fail(&format!("未启用的那条状态列不该是绿的（{ok}）：{c}"));
            }
        }

        // 可选：截一张**清单里有一条**的图（人工看版式）
        if let Ok(p) = std::env::var("PP_PORTMAP_SHOT") {
            shot(&p);
        }

        /* ---- ③ 新建：重名 ⇒ 被拒、清单不变 ---- */
        if !click_button(&mroot, "新建…") {
            fail("清单窗口里找不到「新建…」按钮");
        }
        pump(500);
        let dlg2 = win("新建端口映射").unwrap_or_else(|| fail("第二个「新建端口映射」对话框没出现"));
        let droot2 = dlg2.upcast_ref::<gtk::Widget>().clone();
        entry_by_placeholder(&droot2, "留空 = 用「监听端口→目标」当名字")
            .unwrap_or_else(|| fail("第二个对话框里找不到「名字」输入框"))
            .set_text("web");
        entry_by_placeholder(&droot2, "监听端口")
            .unwrap_or_else(|| fail("第二个对话框里找不到「监听端口」输入框"))
            .set_text("9090");
        entry_by_placeholder(&droot2, "目标主机（服务器侧解析）")
            .unwrap_or_else(|| fail("第二个对话框里找不到「目标主机」输入框"))
            .set_text("db.internal");
        entry_by_placeholder(&droot2, "目标端口")
            .unwrap_or_else(|| fail("第二个对话框里找不到「目标端口」输入框"))
            .set_text("90");
        if !click_button(&droot2, "保存") {
            fail("第二个对话框里找不到「保存」按钮");
        }
        pump(700);
        let list = portmaps::load();
        if list.len() != 1 {
            fail(&format!("重名不该多出一条，实际 {list:?}"));
        }
        if list[0].rule.spec != "127.0.0.1:8080:db.internal:80" {
            fail("重名不该把原来那条改了");
        }
        println!("[4/14] 新建·重名 ⇒ 被拒、清单不变 ✔");

        /* ---- ④ 选一条 ⇒ 「启用」没会话 ⇒ 提示行写明原因 ---- */
        if !select_named(&mgr, "web") {
            fail("清单列表里找不到「web」这一行");
        }
        b_enable.emit_clicked();
        pump(300);
        let msg = portmapui_err_text();
        if msg.trim().is_empty() {
            fail("「启用」没有会话时应当写明原因（不许点了没反应）");
        }
        if !msg.contains("会话") {
            fail(&format!("「启用」的提示应当说清是会话的事：{msg}"));
        }
        if !msg.contains("没有打开的 SSH 会话") {
            fail(&format!(
                "一条会话都没开时，提示应当说清「先连一台服务器」：{msg}"
            ));
        }
        println!("[5/14] 启用·无会话 ⇒ 提示行写明原因 ✔");

        /* ---- ⑤ 「保存到连接配置」没会话 ⇒ 给出明确原因 ---- */
        b_save.emit_clicked();
        pump(300);
        let msg = portmapui_err_text();
        if msg.trim().is_empty() {
            fail("「保存到连接配置」没有会话时应当给出明确原因（不许静默失败）");
        }
        println!("[6/14] 保存到连接配置·无会话 ⇒ 给出明确原因 ✔");

        /* ---- ⑦ 状态列 + 停用：假会话里那条**已经启用**了 ---- */
        // ⚠️ **假会话**（不连真服务器）：面板状态里塞一条已启用的转发 ⇒
        //   状态列该显示「已启用」，「停用」该可点。
        {
            let mut opts = puttyplus::args::ConnOptions::default();
            opts.proto = "ssh".into();
            opts.user = "ops".into();
            opts.host = "10.0.0.9".into();
            opts.port = 22;
            opts.title = Some("假会话".into());
            let panel = puttyplus::panel::SftpPanel::new(&opts);
            let st = panel.st.clone();
            // 假装「已连接」（不然前置检查会说「还没连上」）
            *st.status.borrow_mut() =
                Some((puttyplus::theme::State::Ok, String::new(), String::new()));
            // ⚠️ **这条的 key 故意省掉监听地址**（"L:8080:db.internal:80"）——
            //   跟清单里那条（"L:127.0.0.1:8080:db.internal:80"）**语义相同、
            //   字符串不同** ⇒ 状态列必须按语义认出来（按字符串比会误报
            //   「未启用」——那正是用户抱怨的那个毛病）。
            *st.fwd_views.borrow_mut() = vec![puttyplus::panel::worker::FwdView {
                key: "L:8080:db.internal:80".into(),
                text: "本地 127.0.0.1:8080 → db.internal:80".into(),
                enabled: true,
                active: true,
                err: None,
            }];
            let (tx, rx) = std::sync::mpsc::channel();
            *st.tx.borrow_mut() = Some(tx);
            puttyplus::tabs::push_fake_session("fake-sess", st.clone());
            puttyplus::portmapui::refresh_if_open();
            pump(500);

            if portmapui_session_count() != 1 {
                fail("假会话应当出现在会话下拉里");
            }
            let rows = puttyplus::portmapui::probe();
            let row = rows
                .iter()
                .find(|r| r.contains("web"))
                .unwrap_or_else(|| fail(&format!("清单里找不到 web 那一行：{rows:?}")));
            if !row.contains("已启用") {
                fail(&format!(
                    "状态列应当显示「已启用」（省了监听地址也要按语义认出来）：{row}"
                ));
            }
            // ⚠️ **状态列要带颜色**（用户 2026-12-17：「启用停用最好带有
            //   颜色的状态显示」）⇒ 已启用 ⇒ 绿色（`pp-state-ok`）。
            let classes = puttyplus::portmapui::status_css_classes();
            let cls = classes
                .iter()
                .find(|c| !c.is_empty())
                .unwrap_or_else(|| fail(&format!("拿不到状态列的颜色类：{classes:?}")));
            if !cls.contains("pp-state-ok") {
                fail(&format!("已启用的那条状态列应当是绿的（pp-state-ok），实际：{cls}"));
            }
            // ⚠️⚠️ **还要看「**渲染出来**的颜色」**（阶段 242 实测踩到）：
            //   类挂上了 ≠ 颜色出来了 —— 主题里 `listbox > row:selected
            //   label` 那条会把**只写一个类**的选择器压掉 ⇒ 类在、颜色却是
            //   普通色 ⇒ 只断言类的冒烟**照样绿**（假绿）。
            let colors = puttyplus::portmapui::status_colors();
            let got = colors
                .iter()
                .find(|c| !c.is_empty())
                .unwrap_or_else(|| fail(&format!("拿不到状态列渲染出来的颜色：{colors:?}")));
            let want = puttyplus::theme::state_hex(puttyplus::theme::State::Ok).to_lowercase();
            if got.to_lowercase() != want {
                fail(&format!(
                    "已启用的那条状态列**渲染出来**应当是绿色（{want}），实际：{got}"
                ));
            }
            println!("[7/14] 状态列：已启用（按语义匹配）＋ 颜色是绿的 ✔");

            /* ---- ⑦ 附：**另外三种状态**的颜色也要对（实测踩过：只写一个类的
               选择器压不过行内那条 ⇒ 四种状态全是普通色） ---- */
            {
                // 把假会话里那条转发**改成某种状态** ⇒ 刷新 ⇒ 看渲染出来的颜色
                let set_state = |enabled: bool, active: bool, err: Option<&str>| {
                    *st.fwd_views.borrow_mut() = vec![puttyplus::panel::worker::FwdView {
                        key: "L:8080:db.internal:80".into(),
                        text: "本地 127.0.0.1:8080 → db.internal:80".into(),
                        enabled,
                        active,
                        err: err.map(|s| s.to_string()),
                    }];
                    puttyplus::portmapui::refresh_if_open();
                    pump(400);
                    let colors = puttyplus::portmapui::status_colors();
                    colors
                        .iter()
                        .find(|c| !c.is_empty())
                        .cloned()
                        .unwrap_or_default()
                };
                let shot_state = |tag: &str| {
                    if let Ok(p) = std::env::var("PP_PORTMAP_SHOT") {
                        pump(200);
                        shot(&format!("{p}.{tag}"));
                    }
                };
                // 已启用（未在运行）⇒ 黄
                let c = set_state(true, false, None);
                shot_state("warn");
                let want = puttyplus::theme::state_hex(puttyplus::theme::State::Warn).to_lowercase();
                if c.to_lowercase() != want {
                    fail(&format!("「已启用（未在运行）」应当是黄色的（{want}），实际：{c}"));
                }
                // 已停用 ⇒ 正文色（比「未启用」的次要色重一档 ⇒ 分得清）
                let c = set_state(false, false, None);
                shot_state("off");
                let want = puttyplus::theme::fg_hex().to_lowercase();
                if c.to_lowercase() != want {
                    fail(&format!("「已停用」应当是正文色（{want}），实际：{c}"));
                }
                // 启动失败 ⇒ 红
                let c = set_state(true, false, Some("端口被占"));
                shot_state("failed");
                let want = puttyplus::theme::state_hex(puttyplus::theme::State::Err).to_lowercase();
                if c.to_lowercase() != want {
                    fail(&format!("「启动失败」应当是红色的（{want}），实际：{c}"));
                }
                // 还原成「已启用」（后面的双击/右键用例依赖它）
                let c = set_state(true, true, None);
                let want = puttyplus::theme::state_hex(puttyplus::theme::State::Ok).to_lowercase();
                if c.to_lowercase() != want {
                    fail(&format!("还原成「已启用」后应当是绿色的（{want}），实际：{c}"));
                }
                println!("[7b/14] 另外三种状态的颜色（黄/正文色/红）也对 ✔");
            }

            // 「停用」：可点 ＋ 点下去发的是 ForwardSetEnabled(false)
            let b_disable = all::<gtk::Button>(&mroot)
                .into_iter()
                .find(|b| {
                    b.label().as_deref() == Some("停用")
                        && !b.css_classes().iter().any(|c| c == "pp-menu-item")
                })
                .unwrap_or_else(|| fail("清单窗口里找不到「停用」按钮"));
            if !b_disable.is_sensitive() {
                fail("这条在会话里开着 ⇒ 「停用」应当可点");
            }
            b_disable.emit_clicked();
            pump(300);
            match rx.try_recv() {
                Ok(puttyplus::panel::worker::WorkerCmd::ForwardSetEnabled { key, enabled }) => {
                    if enabled {
                        fail("「停用」发出去的命令必须是 enabled=false");
                    }
                    if key != "L:8080:db.internal:80" {
                        fail(&format!("「停用」要用会话自己那个 key：{key}"));
                    }
                }
                Ok(_) => fail("「停用」发错了命令（应当是 ForwardSetEnabled）"),
                Err(e) => fail(&format!("「停用」没有发出命令：{e}")),
            }
            let msg = portmapui_err_text();
            if !msg.contains("已停用") {
                fail(&format!("「停用」之后提示行应当写明已停用：{msg}"));
            }
            println!("[8/14] 「停用」⇒ 发 ForwardSetEnabled(false) ＋ 提示写明 ✔");

            // 「启用」对**已经启用**的那条 ⇒ 说清已经启用了，不许再发 Add
            b_enable.emit_clicked();
            pump(300);
            let msg = portmapui_err_text();
            if !msg.contains("已经启用了") {
                fail(&format!(
                    "已启用的那条再点「启用」应当说清已经启用了：{msg}"
                ));
            }
            if rx.try_recv().is_ok() {
                fail("已启用的那条不该再发命令（会撞「该转发已存在」）");
            }
            println!("[9/14] 「启用」对已启用的那条 ⇒ 说清已经启用了 ✔");

            /* ---- ⑩ **双击**那一行 ⇒ 启停（用户 2026-12-17） ---- */
            //
            // ⚠️ **双击在 GTK4 里就是 `row-activated`**：GTK 源码
            //   `gtklistbox.c` 的 `click_gesture_pressed` 里 `n_press == 2`
            //   ⇒ `gtk_list_box_activate` ⇒ 发 `row-activated`（单击只选中）
            //   ⇒ 这里发**同一个信号**，跟真双击走的是同一条路。
            {
                let Some(lb) = all::<gtk::ListBox>(&mroot).into_iter().next() else {
                    fail("清单窗口里找不到那个列表");
                };
                let Some(row) = lb.row_at_index(0) else {
                    fail("清单里没有第一行");
                };
                lb.emit_by_name::<()>("row-activated", &[&row]);
                pump(300);
                match rx.try_recv() {
                    Ok(puttyplus::panel::worker::WorkerCmd::ForwardSetEnabled { key, enabled }) => {
                        if enabled {
                            fail("双击一条**已启用**的 ⇒ 应当是停用（enabled=false）");
                        }
                        if key != "L:8080:db.internal:80" {
                            fail(&format!("双击停用要用会话自己那个 key：{key}"));
                        }
                    }
                    Ok(_) => fail("双击发错了命令（应当是 ForwardSetEnabled）"),
                    Err(e) => fail(&format!("双击那一行没有发出命令：{e}")),
                }
                let msg = portmapui_err_text();
                if !msg.contains("已停用") {
                    fail(&format!("双击停用之后提示行应当写明已停用：{msg}"));
                }
                println!("[10/14] 双击那一行 ⇒ 停用（发 ForwardSetEnabled(false)） ✔");
            }

            /* ---- ⑩ 附：**启用**这一路（会话里**没有**这条 ⇒ ForwardAdd） ---- */
            // ⚠️ 上面验的是「停用」那一路（ForwardSetEnabled(false)）⇒ 这一条
            //   验**启用**那一路：把会话里的转发**清空**（= 这条没启用过）⇒
            //   双击 ⇒ 应当发 ForwardAdd（**不是** SetEnabled）。
            {
                *st.fwd_views.borrow_mut() = Vec::new();
                puttyplus::portmapui::refresh_if_open();
                pump(400);
                let Some(lb) = all::<gtk::ListBox>(&mroot).into_iter().next() else {
                    fail("清单窗口里找不到那个列表");
                };
                let Some(row) = lb.row_at_index(0) else {
                    fail("清单里没有第一行");
                };
                lb.emit_by_name::<()>("row-activated", &[&row]);
                pump(300);
                match rx.try_recv() {
                    Ok(puttyplus::panel::worker::WorkerCmd::ForwardAdd { spec }) => {
                        if spec != "L:127.0.0.1:8080:db.internal:80" {
                            fail(&format!("启用这一路发的规则串不对：{spec}"));
                        }
                    }
                    Ok(_) => fail("启用这一路发错了命令（应当是 ForwardAdd）"),
                    Err(e) => fail(&format!("启用这一路没有发出命令：{e}")),
                }
                let msg = portmapui_err_text();
                if !msg.contains("已启用") {
                    fail(&format!("启用之后提示行应当写明已启用：{msg}"));
                }
                println!("[10b/14] 会话里没这条时双击 ⇒ 发 ForwardAdd ✔");
            }

            /* ---- ⑪ **右键**那一行 ⇒ 弹出菜单（用户 2026-12-17） ---- */
            {
                // ⚠️ **先把这条恢复成「已启用」**（上一步 10b 把会话里的转发清空
                //   了 ⇒ 状态变成「未启用」⇒ 菜单里给的是「启用」）⇒ 这里要验
                //   的是「开着的时候菜单里给『停用』」那一支。
                *st.fwd_views.borrow_mut() = vec![puttyplus::panel::worker::FwdView {
                    key: "L:8080:db.internal:80".into(),
                    text: "本地 127.0.0.1:8080 → db.internal:80".into(),
                    enabled: true,
                    active: true,
                    err: None,
                }];
                puttyplus::portmapui::refresh_if_open();
                pump(400);
                let Some(lb) = all::<gtk::ListBox>(&mroot).into_iter().next() else {
                    fail("清单窗口里找不到那个列表");
                };
                let Some(row) = lb.row_at_index(0) else {
                    fail("清单里没有第一行");
                };
                // ⚠️ **右键手势真的装上了吗**（不然冒烟只是直接调了动作，
                //   绕过了手势 ⇒ 手势没装上时冒烟照样绿 ⇒ 假绿）。
                let ctrl = lb.observe_controllers();
                let mut has_right_click = false;
                for i in 0..ctrl.n_items() {
                    if let Some(obj) = ctrl.item(i) {
                        if let Some(g) = obj.downcast_ref::<gtk::GestureClick>() {
                            if g.button() == 3 {
                                has_right_click = true;
                            }
                        }
                    }
                }
                if !has_right_click {
                    fail("清单列表上没有装右键手势（button=3 的 GestureClick）");
                }
                // ⚠️ **列表坐标**（右键手势给的就是列表坐标）
                let Some((x, y)) = row.translate_coordinates(&lb, 0.0, 0.0) else {
                    fail("拿不到那一行的位置");
                };
                puttyplus::portmapui::open_row_menu_at(x as i32, (y + 4.0) as i32);
                pump(300);
                let items = puttyplus::portmapui::row_menu_labels();
                for want in ["停用", "保存到连接配置", "修改…", "删除"] {
                    if !items.iter().any(|t| t == want) {
                        fail(&format!("右键菜单里应当有「{want}」，实际：{items:?}"));
                    }
                }
                // ⚠️ **只给「现在能做」的那个动作**（这条开着 ⇒ 只给「停用」）
                if items.iter().any(|t| t == "启用") {
                    fail(&format!(
                        "这条已经开着 ⇒ 菜单里只该有「停用」，不该有「启用」：{items:?}"
                    ));
                }
                println!("[11/14] 右键那一行 ⇒ 弹出菜单（停用/保存/修改/删除） ✔");

                // 可选：截一张**右键菜单**的图（人工看版式）
                if let Ok(p) = std::env::var("PP_PORTMAP_SHOT") {
                    pump(300);
                    shot(&format!("{p}.menu"));
                }

                // 点菜单里那一条「停用」⇒ 跟点按钮一样真发命令
                let btns = puttyplus::portmapui::row_menu_buttons();
                let b_menu = btns
                    .iter()
                    .find(|b| puttyplus::menu::item_label(b).as_deref() == Some("停用"))
                    .unwrap_or_else(|| fail("右键菜单里找不到「停用」那一项"));
                b_menu.emit_clicked();
                pump(300);
                match rx.try_recv() {
                    Ok(puttyplus::panel::worker::WorkerCmd::ForwardSetEnabled { key, enabled }) => {
                        if enabled {
                            fail("菜单里点「停用」发出去的命令必须是 enabled=false");
                        }
                        if key != "L:8080:db.internal:80" {
                            fail(&format!("菜单里点「停用」要用会话自己那个 key：{key}"));
                        }
                    }
                    Ok(_) => fail("菜单里点「停用」发错了命令"),
                    Err(e) => fail(&format!("菜单里点「停用」没有发出命令：{e}")),
                }
                let msg = portmapui_err_text();
                if !msg.contains("已停用") {
                    fail(&format!("菜单里点「停用」之后提示行应当写明已停用：{msg}"));
                }
                println!("[12/14] 右键菜单里点「停用」⇒ 真发命令 ✔");
            }

            // 可选：截一张「状态列显示已启用」的图（人工看版式）
            if let Ok(p) = std::env::var("PP_PORTMAP_SHOT") {
                shot(&format!("{p}.enabled"));
            }
            puttyplus::tabs::clear_fake_sessions();
        }

        /* ---- ⑧ 删除：确认框 ⇒ 清单少一条、ini 里那条也没了 ---- */
        if !click_button(&mroot, "删除") {
            fail("清单窗口里找不到「删除」按钮");
        }
        pump(500);
        let cdlg = win("删除端口映射").unwrap_or_else(|| fail("删除确认框没出现"));
        let croot = cdlg.upcast_ref::<gtk::Widget>().clone();
        if !click_button(&croot, "删除") {
            fail("确认框里找不到「删除」按钮");
        }
        pump(700);
        if !portmaps::load().is_empty() {
            fail("确认删除后清单应当少一条");
        }
        if ini_text().contains("web=L:") {
            fail("确认删除后 ini 里那条也该没了");
        }
        println!("[13/14] 删除 ⇒ 清单少一条、ini 里也没了 ✔");

        /* ---- ⑦ 清单里的项是**模板**：改名 / 改内容都走同一套 API ---- */
        let mut e2 = PortMapEntry::new(
            "socks",
            puttyplus::backend::forward::FwdRule::new('D', "1080", true),
        );
        assert!(portmaps::save(&e2));
        e2.name = "socks2".into();
        assert!(portmaps::rename("socks", "socks2"));
        let list = portmaps::load();
        if list.len() != 1 || list[0].name != "socks2" || list[0].rule.kind != 'D' {
            fail(&format!("改名后清单不对：{list:?}"));
        }
        let _ = std::fs::remove_dir_all(&home);
        println!("[14/14] 改名 / 改内容走同一套存储 API ✔");

        // 可选：再截一张**空清单**的图（人工看空态版式）
        if let Ok(p) = std::env::var("PP_PORTMAP_SHOT") {
            shot(&format!("{p}.empty"));
        }

        println!("[端口映射清单冒烟] 全部通过 ✔");
        std::process::exit(0);
    });
    app.run();
}

/// 清单窗口开着吗（工具窗登记）。
fn portmapui_open() -> bool {
    puttyplus::portmapui::is_open()
}

/// 清单窗口的提示行现在写着什么。
fn portmapui_err_text() -> String {
    puttyplus::portmapui::err_text()
}

/// 清单窗口的会话下拉里有几条会话。
fn portmapui_session_count() -> usize {
    puttyplus::portmapui::session_count()
}
