//! 「新建终端」二选一对话框的冒烟（阶段 223）。
//!
//! 钉住用户 2026-12-12 的要求：
//! 「点顶栏『新建终端』⇒ 弹框 ⇒ 选『当前服务器』或者『通过当前连接连接到其他服务器』」。
//!
//! ⚠️ **为什么必须真点真按钮**：这个功能的全部价值在**界面上**
//!   （弹框 / 默认项 / 两个选择互斥 / 出错不关窗 / 选完真的建页）
//!   ⇒ 纯逻辑测不出来 ⇒ 必须走**顶栏那颗真按钮** + **真对话框**。
//!
//! ⚠️ **配置隔离**（AGENTS.md 规则 7）：这个冒烟会写「最近连接」等文件
//!   ⇒ 一律指到临时目录，**绝不碰用户真实配置**。
//!
//! 运行：`xvfb-run -a cargo run --example jumpterm_smoke`

use gtk::prelude::*;
use std::rc::Rc;

use puttyplus::args::ConnOptions;
use puttyplus::jumpterm;
use puttyplus::sidebar::Sidebar;
use puttyplus::tabs::Tabs;
use puttyplus::topbar;

/// 主线程转一转（让 GTK 处理事件）。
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

/// 递归找出所有**按钮**。
fn collect_buttons(root: &gtk::Widget, out: &mut Vec<gtk::Button>) {
    let mut c = root.first_child();
    while let Some(x) = c {
        if let Some(b) = x.downcast_ref::<gtk::Button>() {
            out.push(b.clone());
        }
        collect_buttons(&x, out);
        c = x.next_sibling();
    }
}

/// 按**控件名**在控件树里找（冒烟靠它找控件 ⇒ 名字是接口）。
fn find_by_name(root: &gtk::Widget, name: &str) -> Option<gtk::Widget> {
    if root.widget_name() == name {
        return Some(root.clone());
    }
    let mut c = root.first_child();
    while let Some(x) = c {
        if let Some(f) = find_by_name(&x, name) {
            return Some(f);
        }
        c = x.next_sibling();
    }
    None
}

/// 按控件名找某个**具体类型**的控件。
fn named<T: IsA<gtk::Widget>>(root: &gtk::Widget, name: &str) -> Option<T> {
    find_by_name(root, name).and_then(|w| w.downcast::<T>().ok())
}

/// 控件是不是**真的露在外面**（有效可见性）。
///
/// ⚠️ **不能直接写 `x.is_visible()`**：`gtk::Entry` 有自己的 `is_visible`
///   （那是「密码明文与否」）、`gtk::Window` 有 `NativeDialog` 的那个
///   ⇒ 编译器会报「两个都适用」⇒ 这里**点名 `WidgetExt`**。
fn shown(w: &gtk::Widget) -> bool {
    gtk::prelude::WidgetExt::is_visible(w)
}

/// 对话框里那颗响应按钮（「连接」/「取消」）。
#[allow(deprecated)]
fn resp_button(dlg: &gtk::Window, resp: gtk::ResponseType) -> Option<gtk::Button> {
    let d = dlg.clone().downcast::<gtk::Dialog>().ok()?;
    d.widget_for_response(resp)
        .and_then(|w| w.downcast::<gtk::Button>().ok())
}

/// **真点**对话框里的那颗按钮（不是直接发信号 ⇒ 走的跟用户一样那条路）。
#[allow(deprecated)]
fn click_resp(dlg: &gtk::Window, resp: gtk::ResponseType) -> bool {
    let Some(w) = resp_button(dlg, resp) else {
        return false;
    };
    w.emit_clicked();
    true
}

/// 收尾：打印结果并退出进程。
fn finish(fails: &std::cell::Cell<usize>) -> ! {
    if fails.get() == 0 {
        println!("jumpterm_smoke: 全部通过");
        std::process::exit(0);
    } else {
        println!("jumpterm_smoke: {} 条失败", fails.get());
        std::process::exit(1);
    }
}

fn main() {
    // ⚠️ **必须在任何 glib 调用之前**（AGENTS.md 规则 7）。
    let _home = puttyplus::uitest::isolate_configs("jumpterm");

    let fails = std::cell::Cell::new(0usize);
    macro_rules! check {
        ($name:expr, $cond:expr, $detail:expr) => {{
            if $cond {
                println!("[ok] {}", $name);
            } else {
                println!("[FAIL] {}：{}", $name, $detail);
                fails.set(fails.get() + 1);
            }
        }};
    }

    let app = gtk::Application::new(Some("pp.jumpterm.smoke"), Default::default());
    let app2 = app.clone();
    app.connect_activate(move |_| {
        let app = app2.clone();
        puttyplus::theme::apply(puttyplus::theme::Theme::Light);

        let tabs = Rc::new(Tabs::new());
        let sb = Rc::new(Sidebar::new(Rc::clone(&tabs)));
        sb.setup();
        // ⚠️ **左栏要和真 app 一样**：侧边栏外壳（[连接 | 文件] 两页）里的
        //   「文件」页放的是**这个会话的文件面板**（PanelState.root）
        //   ⇒ 面板的 topwin()（对话框的父窗口）就是从这儿找窗口的
        //   ⇒ 少了这一段，冒烟里弹出来的对话框就会**没有父窗口**。
        let host = puttyplus::sidebarhost::SidebarHost::new(&sb);
        tabs.set_sidebar_host(&host);
        let toggle: Rc<dyn Fn()> = Rc::new(|| {});
        let title = gtk::Label::new(Some("jump-smoke"));

        let win = gtk::ApplicationWindow::new(&app);
        // ⚠️ **给窗口一个能认出来的标题**（断言「对话框挂在哪个窗口上」用）。
        win.set_title(Some("jump-smoke-main"));
        win.set_default_size(1000, 700);
        let header = topbar::build_header(&win, &tabs, &toggle, &sb, &title);
        win.set_titlebar(Some(&header));
        // ⚠️ **和真 app 一样的左右布局**：左边侧边栏、右边标签区。
        let paned = gtk::Paned::new(gtk::Orientation::Horizontal);
        let sb_wrap = gtk::Box::new(gtk::Orientation::Vertical, 0);
        sb_wrap.set_size_request(180, -1);
        sb_wrap.append(&host.root);
        paned.set_start_child(Some(&sb_wrap));
        paned.set_end_child(Some(&tabs.notebook));
        win.set_child(Some(&paned));
        win.present();
        pump(80);

        // ---- 造一个会话（连一个不存在的地址：只关心「有没有会话」这件事）----
        let opts = ConnOptions {
            proto: "ssh".into(),
            host: "127.0.0.1".into(),
            port: 9,
            user: "nobody".into(),
            ..Default::default()
        };
        tabs.open(&opts);
        pump(800);
        let st = tabs.current_panel_state().expect("应当有会话状态");
        let sub = st
            .sub_tabs
            .borrow()
            .clone()
            .expect("连接页应当有子标签栏");

        // ---- 找顶栏那颗「新建终端」并**真点** ----
        let mut btns = Vec::new();
        collect_buttons(header.upcast_ref::<gtk::Widget>(), &mut btns);
        let tip = puttyplus::i18n::tr(
            topbar::SESSION_ACTIONS
                .iter()
                .find(|(_, _, a)| *a == "new_term")
                .expect("动作表里得有「新建终端」")
                .1,
        );
        let new_term = btns
            .iter()
            .find(|b| b.tooltip_text().map(|t| t == tip).unwrap_or(false))
            .cloned()
            .expect("顶栏应当有「新建终端」按钮");
        new_term.emit_clicked();
        pump(300);

        // ---- ① 点「新建终端」⇒ 对话框真的弹出来了 ----
        let Some(dlg) = jumpterm::dialog_for_test() else {
            check!(
                "① 点顶栏「新建终端」⇒ 弹出选择对话框",
                false,
                "对话框压根没出现"
            );
            finish(&fails);
        };
        let dw = dlg.upcast_ref::<gtk::Widget>();
        check!(
            "① 点顶栏「新建终端」⇒ 弹出选择对话框",
            shown(dw),
            "对话框出现了但不可见"
        );
        check!(
            "① 对话框标题是「新建终端」",
            dlg.title().map(|t| t == "新建终端").unwrap_or(false),
            format!("{:?}", dlg.title())
        );

        // ---- ② 模态（挡住主窗口；不模态 ⇒ 点主窗口会没反应）----
        check!("② 对话框是**模态**的", dlg.is_modal(), "is_modal = false");

        // ---- ③ 挂了父窗口（多窗口下不许浮在别的窗口上面）----
        let parent_title = dlg
            .transient_for()
            .and_then(|w| w.title().map(|t| t.to_string()));
        check!(
            "③ 对话框挂在主窗口上（transient_for）",
            parent_title.as_deref() == Some("jump-smoke-main"),
            format!("transient_for = {parent_title:?}")
        );
        check!(
            "③ 没有「无父窗口的对话框」被记账",
            puttyplus::windows::dialogs_without_parent().is_empty(),
            format!("{:?}", puttyplus::windows::dialogs_without_parent())
        );

        // ---- ④ 两个选择都在，**默认选中「当前服务器」** ----
        let Some(cur_tb) = named::<gtk::ToggleButton>(dw, jumpterm::NAME_CHOICE_CURRENT) else {
            check!("④ 有「当前服务器」这个选项", false, "控件没找到");
            finish(&fails);
        };
        let Some(jump_tb) = named::<gtk::ToggleButton>(dw, jumpterm::NAME_CHOICE_TARGET) else {
            check!(
                "④ 有「通过当前连接连接到其他服务器」这个选项",
                false,
                "控件没找到"
            );
            finish(&fails);
        };
        check!(
            "④ 默认选中「当前服务器」（回车即开，与老行为一致）",
            cur_tb.is_active(),
            "默认没选中它"
        );
        check!(
            "④ 默认没选「通过当前连接连接到其他服务器」",
            !jump_tb.is_active(),
            "它默认是选中的"
        );

        // ---- ⑤ 目标那几栏：默认隐藏，选了第二项才露出来 ----
        let Some(host) = named::<gtk::Entry>(dw, jumpterm::NAME_HOST) else {
            check!("⑤ 有「目标主机」输入框", false, "控件没找到");
            finish(&fails);
        };
        let Some(port) = named::<gtk::Entry>(dw, jumpterm::NAME_PORT) else {
            check!("⑤ 有「目标端口」输入框", false, "控件没找到");
            finish(&fails);
        };
        let Some(user) = named::<gtk::Entry>(dw, jumpterm::NAME_USER) else {
            check!("⑤ 有「目标账号」输入框", false, "控件没找到");
            finish(&fails);
        };
        let Some(msg) = named::<gtk::Label>(dw, jumpterm::NAME_MESSAGE) else {
            check!("⑤ 有提示/错误那一行", false, "控件没找到");
            finish(&fails);
        };
        check!(
            "⑤ 默认**不显示**目标那几栏（没选第二项就别占地方）",
            !shown(host.upcast_ref::<gtk::Widget>()),
            "它默认就露出来了"
        );
        jump_tb.set_active(true);
        pump(150);
        check!(
            "⑤ 选了「通过当前连接…」⇒ 目标那几栏露出来",
            shown(host.upcast_ref::<gtk::Widget>())
                && shown(port.upcast_ref::<gtk::Widget>())
                && shown(user.upcast_ref::<gtk::Widget>()),
            format!(
                "host={} port={} user={}",
                shown(host.upcast_ref::<gtk::Widget>()),
                shown(port.upcast_ref::<gtk::Widget>()),
                shown(user.upcast_ref::<gtk::Widget>())
            )
        );
        check!(
            "⑤ 两个选择**互斥**（选了一个另一个自动取消）",
            !cur_tb.is_active(),
            "两个同时选中了"
        );

        // ---- ⑥ 目标主机为空 ⇒ **不关窗**，就地报错 ----
        host.set_text("");
        port.set_text("22");
        let ok_clicked = click_resp(&dlg, gtk::ResponseType::Ok);
        pump(300);
        check!("⑥ 点「连接」有反应", ok_clicked, "找不到那颗按钮");
        check!(
            "⑥ 目标主机为空 ⇒ 对话框**不关**（就地报错，别让用户重开一遍）",
            shown(dw),
            "它自己关了 ⇒ 用户看不到错在哪"
        );
        check!(
            "⑥ 错误消息显示在窗口里",
            !msg.text().is_empty() && shown(msg.upcast_ref::<gtk::Widget>()),
            format!("msg = {:?}", msg.text())
        );

        // ---- ⑦ 选「当前服务器」⇒ 会话里**真的多了一个终端页签** ----
        cur_tb.set_active(true);
        pump(100);
        let before = sub.page_count();
        click_resp(&dlg, gtk::ResponseType::Ok);
        pump(600);
        let after = sub.page_count();
        check!(
            "⑦ 选「当前服务器」⇒ 会话里真的多了一个终端页签",
            after == before + 1,
            format!("页签数 {before} → {after}")
        );
        check!("⑦ 选完之后对话框关掉了", !shown(dw), "它还开着");

        // ---- ⑧ 经当前连接连别的服务器：跳板连不上 ⇒ **不关窗**、就地报错 ----
        new_term.emit_clicked();
        pump(300);
        let Some(dlg2) = jumpterm::dialog_for_test() else {
            check!("⑧ 再点一次「新建终端」⇒ 又弹一个对话框", false, "没弹");
            finish(&fails);
        };
        let dw2 = dlg2.upcast_ref::<gtk::Widget>();
        let Some(jump_tb2) = named::<gtk::ToggleButton>(dw2, jumpterm::NAME_CHOICE_TARGET) else {
            check!("⑧ 第二个对话框也有那两个选择", false, "控件没找到");
            finish(&fails);
        };
        jump_tb2.set_active(true);
        pump(100);
        let Some(host2) = named::<gtk::Entry>(dw2, jumpterm::NAME_HOST) else {
            check!("⑧ 第二个对话框有主机输入框", false, "控件没找到");
            finish(&fails);
        };
        let Some(port2) = named::<gtk::Entry>(dw2, jumpterm::NAME_PORT) else {
            check!("⑧ 第二个对话框有端口输入框", false, "控件没找到");
            finish(&fails);
        };
        let Some(msg2) = named::<gtk::Label>(dw2, jumpterm::NAME_MESSAGE) else {
            check!("⑧ 第二个对话框有提示行", false, "控件没找到");
            finish(&fails);
        };
        host2.set_text("db1.internal");
        port2.set_text("2222");
        click_resp(&dlg2, gtk::ResponseType::Ok);
        // 跳板是 127.0.0.1:9（连不上）⇒ 准备很快就有结论（"连接"按钮会变回可点）。
        let mut waited = 0u32;
        while waited < 20000 {
            let busy = resp_button(&dlg2, gtk::ResponseType::Ok)
                .map(|w| !w.is_sensitive())
                .unwrap_or(false);
            if !busy {
                break;
            }
            pump(200);
            waited += 200;
        }
        check!(
            "⑧ 跳板连不上 ⇒ 对话框**不关**（用户看得见为什么失败）",
            shown(dw2),
            "它自己关了"
        );
        check!(
            "⑧ 跳板连不上 ⇒ 窗口里显示错误（不是静默失败）",
            !msg2.text().is_empty(),
            format!("msg = {:?}", msg2.text())
        );

        // ---- ⑨ 点「取消」⇒ 对话框关掉、什么也没发生 ----
        let before3 = sub.page_count();
        click_resp(&dlg2, gtk::ResponseType::Cancel);
        pump(300);
        check!(
            "⑨ 点「取消」⇒ 对话框关掉、不建页签",
            !shown(dw2) && sub.page_count() == before3,
            format!(
                "visible={} 页签 {before3} → {}",
                shown(dw2),
                sub.page_count()
            )
        );

        finish(&fails);
    });
    app.run();
}
