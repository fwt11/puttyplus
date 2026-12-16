//! 「新建」入口统一的冒烟（审计 P1-2、P1-6，阶段 68）。
//!
//! **问题**：同一个"新建"以前有 5 个入口（顶栏 `+` / 侧栏 `+` / 子标签 `+`
//! / 欢迎页按钮 / 文件菜单），**各写各的** ⇒ 从哪个入口进来看到的东西不一样
//! （子标签 `+` 能建数据库连接，顶栏 `+` 不能；文件菜单叫「新建连接…」，
//! 标签头右键叫「增加数据库连接…」）⇒ 用户以为功能不一样，得多试几个地方。
//!
//! **断言**：
//! 1. 顶栏入口的菜单项 = 动作表**全集**，且**逐项**对得上（文字 + 图标）；
//! 2. 子标签入口只给"会话内能做"的（新建终端 / 新建数据库连接 / 容器）；
//! 3. 没有会话时「新建终端 / 新建数据库连接 / 容器」**置灰**（点了没反应最让人
//!    以为程序卡了），有会话时全部可用；
//! 4. 两个 `+` 长得**不一样**（子标签是 `tab-new-symbolic`），顶栏与侧栏
//!    是同一件事 ⇒ 图标一样；
//! 5. 侧栏的 `+` 点开后，弹层里就是动作表那几项（**走真按钮**）；
//! 6. **点子标签菜单里的「容器…」⇒ 主栏真的多出一个容器页签**（阶段 141）。
//!
//! ```text
//! xvfb-run -a cargo run --example newmenu_smoke
//! ```

use gtk::prelude::*;
use puttyplus::args::ConnOptions;
use puttyplus::newmenu::{self, NewCtx};
use puttyplus::topmenus::{NewEntry, NEW_ITEMS};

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

/// 盒子里的一排菜单项按钮。
fn buttons_in(b: &gtk::Box) -> Vec<gtk::Button> {
    let mut out = Vec::new();
    let mut cur = b.first_child();
    while let Some(c) = cur {
        if let Some(btn) = c.downcast_ref::<gtk::Button>() {
            out.push(btn.clone());
        }
        cur = c.next_sibling();
    }
    out
}

/// 控件树里**图标是 `tab-new-symbolic`** 的按钮（阶段 199：页签栏右端那颗
/// 「＋」**撤了** ⇒ 这条断言钉住「它别再冒出来」）。
fn find_buttons_with_tab_new_icon(root: &gtk::Widget) -> Vec<gtk::Button> {
    let mut out = Vec::new();
    let mut stack = vec![root.clone()];
    while let Some(w) = stack.pop() {
        if let Some(b) = w.downcast_ref::<gtk::Button>() {
            if b.icon_name().as_deref() == Some("tab-new-symbolic") {
                out.push(b.clone());
            }
        }
        let mut c = w.first_child();
        while let Some(ch) = c {
            stack.push(ch.clone());
            c = ch.next_sibling();
        }
    }
    out
}

fn main() {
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

    // ---------- 1. 顶栏入口 = 动作表全集，逐项对得上 ----------
    {
        let vb = gtk::Box::new(gtk::Orientation::Vertical, 0);
        newmenu::build_menu(NewEntry::TopBar, &vb, NewCtx::with_session(), |_| {});
        let items = NewEntry::TopBar.items();
        let btns = buttons_in(&vb);
        check!(
            "顶栏菜单项数 = 动作表全集",
            btns.len() == NEW_ITEMS.len() && items.len() == NEW_ITEMS.len(),
            format!("菜单 {} 项 / 表 {} 项", btns.len(), NEW_ITEMS.len())
        );
        for (b, it) in btns.iter().zip(items.iter()) {
            check!(
                &format!("顶栏「{}」文字", it.label),
                puttyplus::menu::item_label(b).as_deref() == Some(it.label),
                format!("{:?}", puttyplus::menu::item_label(b))
            );
            check!(
                &format!("顶栏「{}」图标", it.label),
                puttyplus::menu::item_icon(b).as_deref() == Some(it.icon),
                format!("{:?}", puttyplus::menu::item_icon(b))
            );
        }
    }

    // ---------- 2. 子标签入口只给会话内的 ----------
    {
        let items = NewEntry::SubTab.items();
        let actions: Vec<&str> = items.iter().map(|i| i.action).collect();
        check!(
            "子标签只给「新建终端 / 新建数据库连接 / 容器 / 端口映射」",
            // ⚠️ 阶段 237：多了「端口映射…」（端口映射清单也是全局一份，
            //   入口跟「连接数据库…」同款 ⇒ 作用域仍是 Session）。
            actions == vec!["new_term", "new_db", "docker", "new_fwd"],
            format!("{actions:?}")
        );
        // ⚠️ **不许**出现全局动作（建连接 / 导入 PuTTY 会话）——那不属于这个会话
        check!(
            "子标签不给全局动作",
            !actions.contains(&"new") && !actions.contains(&"import"),
            format!("{actions:?}")
        );
        // ⚠️ **容器页也是会话内的**（阶段 141）：它复用**这条 SSH 连接**开
        //   exec 通道 ⇒ 没有会话就没法建 ⇒ 作用域必须是 Session。
        let docker = items.iter().find(|i| i.action == "docker");
        check!(
            "「容器…」是会话级动作（作用域 = Session）",
            docker.map(|i| i.scope) == Some(puttyplus::topmenus::NewScope::Session),
            format!("{:?}", docker.map(|i| i.scope))
        );
        // ⚠️ **图标要用 Adwaita 真有的**：`docker-symbolic` 来自 docker-icon-theme
        //   包，大多数系统没装 ⇒ 会显示成「缺图」。
        check!(
            "「容器…」的图标是 Adwaita 自带的箱子",
            docker.map(|i| i.icon) == Some("package-x-generic-symbolic"),
            format!("{:?}", docker.map(|i| i.icon))
        );
    }

    // ---------- 3. 没有会话 ⇒ 会话内的项置灰 ----------
    {
        let vb = gtk::Box::new(gtk::Orientation::Vertical, 0);
        newmenu::build_menu(NewEntry::TopBar, &vb, NewCtx::empty(), |_| {});
        let items = NewEntry::TopBar.items();
        for (b, it) in buttons_in(&vb).iter().zip(items.iter()) {
            // ⚠️ **按动作逐个写死期望**（**别从 scope 推**）：阶段 222 起
            //   「连接数据库…」打开的是**全局清单**（没会话也能管清单）
            //   ⇒ 它虽然 scope 仍写着 Session，**没有会话时也必须可用**。
            //   （之前这里按 scope 推 ⇒ 阶段 222 之后这条一直是红的。）
            // ⚠️ 阶段 237：「端口映射…」同理（清单也是全局一份）。
            let want = matches!(it.action, "new" | "import" | "new_db" | "new_fwd");
            check!(
                &format!(
                    "没有会话时「{}」{}",
                    it.label,
                    if want { "可用" } else { "置灰" }
                ),
                b.is_sensitive() == want,
                format!("is_sensitive = {}", b.is_sensitive())
            );
        }
    }

    // ---------- 4. 两个 + 长得不一样 ----------
    {
        check!(
            "顶栏 + 与子标签 + 图标不同",
            newmenu::entry_icon(NewEntry::TopBar) != newmenu::entry_icon(NewEntry::SubTab),
            format!(
                "{} vs {}",
                newmenu::entry_icon(NewEntry::TopBar),
                newmenu::entry_icon(NewEntry::SubTab)
            )
        );
        check!(
            "顶栏 + 与侧栏 + 图标相同（同一件事）",
            newmenu::entry_icon(NewEntry::TopBar) == newmenu::entry_icon(NewEntry::Sidebar),
            format!(
                "{} vs {}",
                newmenu::entry_icon(NewEntry::TopBar),
                newmenu::entry_icon(NewEntry::Sidebar)
            )
        );
        check!(
            "子标签 + 的 tooltip 写清作用域",
            newmenu::entry_tooltip(NewEntry::SubTab).contains("当前会话"),
            newmenu::entry_tooltip(NewEntry::SubTab).to_string()
        );
    }

    // ---------- 5. 侧栏的 +：点开就是动作表那几项（走真按钮） ----------
    {
        let tabs = puttyplus::tabs::Tabs::new();
        let sb = puttyplus::sidebar::Sidebar::new(std::rc::Rc::clone(&tabs));
        // ⚠️ **必须 setup**：接线（点「＋」的回调）在 `setup()` 里，不在
        // `new()` 里 ⇒ 不调它，按钮点了没反应（跟用户看到的不是一回事）。
        sb.setup();
        let plus = sb.plus_button();
        // ⚠️ 弹层要能 popup，控件必须**在一个真实窗口里**（没有 toplevel 时
        // `pop.popup()` 会 GTK-CRITICAL 直接段错误）。
        let win = gtk::Window::new();
        win.set_default_size(420, 640);
        win.set_title(Some("newmenu smoke"));
        win.set_child(Some(&sb.widget));
        win.present();
        pump(400);
        // ⚠️ 阶段 92b：侧栏的 ＋ 改成**文字加号**（symbolic 图标是细线条，
        // 浅色底上几乎看不见——用户 2026-11-01：「『＋』号是否可以搞得粗一点、
        // 明显一点」）⇒ 它不再有 icon_name，而是 child 是个写着「＋」的 Label。
        // 阶段 92c：顶栏那个 ＋ 已删 ⇒ "两个入口图标一致"不再是不变量。
        {
            let lbl = plus
                .child()
                .and_downcast::<gtk::Label>()
                .expect("侧栏 ＋ 应当是文字加号（Label）");
            check!(
                "侧栏 + 是文字加号（不是 symbolic 图标）",
                lbl.text() == "＋",
                format!("{:?}", lbl.text())
            );
            check!(
                "侧栏 + 不再是图标按钮（没有 icon_name）",
                plus.icon_name().is_none(),
                format!("{:?}", plus.icon_name())
            );
        }
        let tip = plus.tooltip_text().unwrap_or_default();
        check!("侧栏 + 有 tooltip", !tip.is_empty(), tip.clone());

        // ⚠️ 点**真按钮**（跟用户点的是同一条路径）
        plus.emit_clicked();
        pump(200);
        // ⚠️ 弹层是 `set_parent` 挂到按钮上的，**不进 children 链** ⇒
        // 只能从侧栏的测试钩子里拿。
        let pop = sb.plus_popover().expect("侧栏 + 点开后应当有弹层");
        let body = pop.child().expect("弹层里应当有内容");
        let body = body
            .downcast_ref::<gtk::Box>()
            .expect("弹层内容应当是菜单主体 Box")
            .clone();
        let btns = buttons_in(&body);
        let labels: Vec<String> = btns
            .iter()
            .filter_map(|b| puttyplus::menu::item_label(b))
            .collect();
        let want: Vec<String> = NewEntry::Sidebar
            .items()
            .iter()
            .map(|i| i.label.to_string())
            .collect();
        check!(
            "侧栏菜单 = 动作表全集",
            labels == want,
            format!("{labels:?} vs {want:?}")
        );
        // 没有会话 ⇒ **会话内的**项应当是灰的（「连接数据库…」除外：
        // 阶段 222 起它是**全局清单**，没会话也能管 ⇒ 必须可用）。
        for (b, it) in btns.iter().zip(NewEntry::Sidebar.items().iter()) {
            if matches!(it.action, "new_term" | "docker") {
                check!(
                    &format!("没有会话时侧栏「{}」置灰", it.label),
                    !b.is_sensitive(),
                    "它还能点"
                );
            }
        }
    }

    // ---------- 6. 有会话 ⇒ 上下文跟着变（不再置灰） ----------
    {
        let tabs = puttyplus::tabs::Tabs::new();
        check!(
            "空窗口没有会话",
            !NewCtx::of(&tabs).has_session,
            "刚建好就有会话了"
        );
        // 连一个不存在的地址：这里只关心"有没有会话"这件事
        let opts = ConnOptions {
            proto: "ssh".into(),
            host: "127.0.0.1".into(),
            port: 9,
            user: "nobody".into(),
            ..Default::default()
        };
        tabs.open(&opts);
        pump(300);
        check!(
            "打开连接后有会话",
            NewCtx::of(&tabs).has_session,
            "连接页开着却说有会话"
        );

        // ---- 子标签的「新建页」菜单：走**右键那条路径** ----
        //
        // ⚠️ **阶段 199**：页签栏右端那颗「＋」按钮**撤了**（用户 2026-11-28
        //   22:47 截图 ⇒ 「这按钮就不要了」）⇒ 菜单改从**右键**出来 ⇒
        //   这里走的是**同一条路径**（`right_click_new_menu_for_test`）。
        //
        // ⚠️ 弹层要能 popup，控件必须在一个**真实窗口**里。
        let win = gtk::Window::new();
        win.set_default_size(900, 600);
        win.set_title(Some("newmenu smoke sub"));
        win.set_child(Some(&tabs.notebook));
        win.present();
        pump(400);

        let st = tabs.current_panel_state().expect("应当有会话状态");
        let sub = st.sub_tabs.borrow().clone().expect("连接页应当有子标签栏");

        // ---- 阶段 212：右键落在**工作区**里 ⇒ **不该**弹这个菜单 ----
        //
        // ⚠️ **为什么钉这一条**（用户 2026-11-30 报）：那个手势挂在**整个
        //   notebook** 上 ⇒ 右键落在工作区里（容器工作台的镜像 / 卷表…）
        //   也会**冒泡**上来 ⇒ 弹出「新建终端 / 新建数据库连接…」这种
        //   跟当前界面毫不相干的全局菜单 ⇒ 现在只有**页签栏**上的右键算数。
        {
            let h = sub
                .tab_bar_height_for_test()
                .expect("连接页有页签 ⇒ 页签栏应当有高度");
            check!(
                "页签栏高度是 sane 的（20..=120）",
                (20..=120).contains(&h),
                format!("页签栏高 {h}px ⇒ 分界线不可信")
            );
            let opened = sub.right_click_new_menu_for_test(20.0, h as f64 + 80.0);
            check!(
                "**工作区**里右键**不弹**「新建页」菜单（阶段 212）",
                !opened,
                "它弹了（⇒ 右键落在工作区里也会冒泡到页签栏）"
            );
            check!(
                "工作区里右键**没生成**弹层",
                sub.new_popover().is_none(),
                "弹层被创建了"
            );
        }

        // ---- 页签栏上的右键 ⇒ 菜单照旧弹出来 ----
        let h = sub.tab_bar_height_for_test().expect("页签栏高度");
        let opened = sub.right_click_new_menu_for_test(20.0, (h / 2).max(1) as f64);
        check!(
            "页签栏**右键**能弹出「新建页」菜单（撤掉「＋」按钮后的入口）",
            opened,
            "菜单没弹出来（上层没挂钩？）"
        );
        pump(300);
        let pop = sub.new_popover().expect("右键应当弹出菜单");
        let body = pop.child().expect("弹层里应当有内容");
        let body = body
            .downcast_ref::<gtk::Box>()
            .expect("弹层内容应当是菜单主体 Box")
            .clone();
        let btns = buttons_in(&body);
        let labels: Vec<String> = btns
            .iter()
            .filter_map(|b| puttyplus::menu::item_label(b))
            .collect();
        check!(
            "子标签菜单 = 会话内的几项",
            // ⚠️ **阶段 222**：「新建数据库连接…」改叫「连接数据库…」（它开的是
            //   **全局清单**，不再是「给当前会话建一条」）⇒ 文案跟着改。
            // ⚠️ **阶段 237**：多了「端口映射…」（端口映射清单也是全局一份，
            //   入口跟「连接数据库…」同款）。
            labels == vec!["新建终端", "连接数据库…", "容器…", "端口映射…"],
            format!("{labels:?}")
        );
        // 有会话 ⇒ 这几项都该能点
        for b in btns.iter() {
            check!(
                &format!(
                    "有会话时子标签「{}」可用",
                    puttyplus::menu::item_label(b).unwrap_or_default()
                ),
                b.is_sensitive(),
                "它被置灰了"
            );
        }
        // ⚠️ **点「容器…」⇒ 容器页真的挂上**（阶段 141）。
        //
        // ⚠️ 断言的是**外部可见的结果**（主栏里多了一个「容器」页签），
        //   不是「我们调用了 on_open_docker」。
        let pages_before = sub.page_count();
        let docker_btn = btns
            .iter()
            .find(|b| puttyplus::menu::item_label(b).as_deref() == Some("容器…"))
            .expect("菜单里该有「容器…」");
        docker_btn.emit_clicked();
        pump(600);
        let pages_after = sub.page_count();
        check!(
            "点「容器…」后主栏多了一个页签",
            pages_after == pages_before + 1,
            format!("{pages_before} → {pages_after}")
        );
        let kinds: Vec<puttyplus::panel::subtabs::PageKind> = (0..pages_after as u32)
            .map(|i| sub.kind_by_page_num(i))
            .collect();
        check!(
            "多出来的那个页签是容器页",
            kinds.contains(&puttyplus::panel::subtabs::PageKind::Docker),
            format!("{kinds:?}")
        );
        // ⚠️ **阶段 199**：那颗「＋」按钮**撤了** ⇒ 「页签栏右端**没有**
        //   浮动按钮」这条要钉住（否则它哪天又冒出来）。
        let nb_widget: gtk::Widget = tabs.notebook.clone().upcast();
        let floating = find_buttons_with_tab_new_icon(&nb_widget);
        check!(
            "页签栏右端**没有**那颗「＋」按钮了（用户 2026-11-28 撤的）",
            floating.is_empty(),
            format!("又找到了 {} 颗", floating.len())
        );
        // 子标签菜单的图标跟顶栏**不一样**（长得一样分不清）
        check!(
            "子标签菜单的图标与顶栏不同",
            newmenu::entry_icon(NewEntry::SubTab) != newmenu::entry_icon(NewEntry::TopBar),
            format!("{:?}", newmenu::entry_icon(NewEntry::SubTab))
        );
    }

    if fails.is_empty() {
        println!("newmenu smoke ok");
    } else {
        println!("newmenu smoke 失败 {} 项：", fails.len());
        for f in &fails {
            println!("  - {}", f);
        }
        std::process::exit(1);
    }
}
