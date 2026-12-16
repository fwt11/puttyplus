//! 阶段 155 冒烟：**容器页改成一张满高的列表 ＋「操作」列**。
//!
//! **背景**（用户 2026-11-23）：
//! - 「容器页面，不要下面的那部分了，整个页面都改成列表，下面那些都通过弹窗展示」；
//! - 「去掉详情列，没啥用。去掉 CPU 和内存列」；
//! - 「放个操作列，把所有目前涉及的按钮都放在操作列，用图标按钮」。
//!
//! **断言**（**不连远端**，直接往模型里灌假容器 ⇒ CI 跑得动）：
//! 1. 页面**没有下半区**了（详情不在页面里 ⇒ 整页就是一张满高的列表）；
//! 2. 「CPU」「内存」「详情」三列**退役**了；
//! 3. 多了一列「操作」；
//! 4. 容器行 3 颗图标（启动 / 停止 / 重启）、
//!    compose 项目行 4 颗（启动 / 停止 / 重启 / **重建**
//!    ＝ `docker compose up -d --force-recreate`）；
//! 5. **图标名在系统主题里真的存在**（写错 ⇒ 界面上是空白方块）；
//! 6. **可用性看原始状态**：运行中 ⇒「启动」灰、「停止」亮；
//! 7. 点「详情」⇒ **弹窗**打开（详情不再在页面下半区）；
//! 8. 点「停止」⇒ **二次确认**框弹出（写操作仍然要问一句）；
//! 9. **坐标级**：点 compose 项目行的第 2 颗图标命中的是**编辑**（**不是**
//!    下一行容器的「进容器」）⇒ 抓「命中判定差一行」的老坑；
//! 10. 详情弹窗**关得掉**（内容里有「关闭」按钮）⇒ 而且**关完还能再开**
//!     （**不许**销毁弹窗里那块共享的详情内容）。
//!
//! 运行（无桌面时用 xvfb-run）：
//!   xvfb-run -a cargo run --example docker_actioncol_smoke

#![allow(deprecated)] // 容器页沿用 TreeView/TreeStore（与主程序一致）

use gtk::prelude::*;
use puttyplus::args::ConnOptions;
use puttyplus::backend::docker::{ContainerInfo, DockerDuration, DurUnit};
use puttyplus::panel::{SftpPanel, dockerui};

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

/// 灌一批假容器（**不连服务器**）——用来验界面的形状。
fn fake_containers() -> Vec<ContainerInfo> {
    let mk = |name: &str, compose: &str, running: bool| ContainerInfo {
        id: format!("{name}-id"),
        name: name.to_string(),
        image: "img:1".to_string(),
        status: if running { "Up 2 hours".into() } else { "Exited (0) 1 hour ago".into() },
        state: if running { "running".into() } else { "exited".into() },
        ports: String::new(),
        compose: compose.to_string(),
        compose_files: if compose.is_empty() {
            String::new()
        } else {
            "/srv/app/docker-compose.yml".to_string()
        },
        compose_dir: if compose.is_empty() {
            String::new()
        } else {
            "/srv/app".to_string()
        },
        cpu: "1.0%".to_string(),
        mem: "10MiB".to_string(),
        // ⚠️ **阶段 158**：状态列要显示时长 ⇒ 假数据也得带时长。
        duration: Some(if running {
            DockerDuration::Num(2, DurUnit::Hour)
        } else {
            DockerDuration::Num(1, DurUnit::Hour)
        }),
    };
    vec![
        mk("solo-a", "", true),  // 独立容器（顶层行，运行中）
        mk("web", "proj", true), // compose 项目 proj 的第 1 个（运行中）
        mk("solo-b", "", false), // 另一个独立容器（已停止）
        mk("db", "proj", true),  // compose 项目 proj 的第 2 个（运行中）
    ]
}

/// 当前**顶层窗口**的个数（用来验「点动作 ⇒ 弹出确认框」）。
fn toplevel_count() -> u32 {
    use gtk::gio::prelude::ListModelExt;
    gtk::Window::toplevels().n_items()
}

/// 关掉**最后一个**顶层窗口（冒烟里用来「取消」确认框）。
fn close_last_toplevel() {
    use gtk::gio::prelude::ListModelExt;
    let model = gtk::Window::toplevels();
    let n = model.n_items();
    if n == 0 {
        return;
    }
    if let Some(w) = model.item(n - 1).and_downcast::<gtk::Window>() {
        w.close();
    }
}

/// 某一行的**路径**（按名字找）（阶段 156 的坐标级冒烟用）。
fn row_path(view: &gtk::TreeView, name: &str) -> Option<gtk::TreePath> {
    let model = view.model()?;
    let mut it = model.iter_first()?;
    loop {
        let n: String = model.get(&it, 0);
        if n == name {
            return Some(model.path(&it));
        }
        if !model.iter_next(&mut it) {
            return None;
        }
    }
}

/// 「操作」列里第 N 颗图标的**屏幕坐标**（widget 坐标）（阶段 156 的坐标级冒烟用）。
///
/// ⚠️ **坐标必须从 GTK 自己要**：`cell_area` 给的就是**渲染器画图标的那块
///   矩形**（GTK 文档：「等价于传给 `gtk_cell_renderer_render()` 的
///   `cell_area`」）⇒ 图标从这块矩形的**左边缘**开始排（一个 `SLOT_W` 一颗）
///   ⇒ 算出来的就是**用户眼睛看到的那颗图标**的位置。
///
/// ⚠️ **两处换算，各有各的用处**：
///   - `cell_area` 给的是 **bin window 坐标** ⇒ 要换算回 **widget 坐标**
///     （手势/tooltip 给的是 widget 坐标）；
///   - `path_at_pos` 收的**也是** bin window 坐标 ⇒ 生产代码必须先把
///     widget 坐标换算过去 ⇒ **不换算就整体差一行**（老坑见
///     `src/panel/pane.rs:1881`；用户 2026-11-23 报的「点项目行的编辑却
///     弹出 term 窗口」就是这个）。
///
/// ⚠️ **y 取行的中间**（不是行的第一像素）：列头高度（25px）和行高（27px）
///   **差不多** ⇒ 差一行的误差点在行首时**又落回同一行**（测不出来），
///   点在行中间才会暴露 ⇒ 必须点中间。
fn action_icon_pos(
    view: &gtk::TreeView,
    path: &gtk::TreePath,
    idx: i32,
    n_icons: usize,
) -> Option<(i32, i32)> {
    use puttyplus::panel::actioncell::{group_offset, ICON_SIZE, SLOT_W};
    // 「操作」列 = 最后一列（阶段 155 把它 append 在最后）。
    let col = view.column((view.n_columns() - 1) as i32)?;
    let area = view.cell_area(Some(path), Some(&col));
    if area.height() <= 0 {
        // 行没显示出来（不在屏幕上）⇒ 算不了。
        return None;
    }
    let (x0, y0) = view.convert_bin_window_to_widget_coords(area.x(), area.y());
    // ⚠️ **阶段 158：图标组是右对齐的** ⇒ 第 idx 颗的左边缘 =
    //   格子宽 − 组宽 + idx×槽宽 ⇒ 用**同一个** `group_offset`（别自己算）。
    let x = x0 + group_offset(area.width(), n_icons) + idx * SLOT_W + ICON_SIZE / 2;
    let y = y0 + area.height() / 2;
    Some((x, y))
}

fn main() {
    // ⚠️ **隔离配置目录**（不许写用户真实的 settings.ini）。
    let root = std::env::temp_dir().join(format!("pp_actioncol_smoke_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let cfg = root.join("config");
    std::fs::create_dir_all(&cfg).unwrap();
    unsafe {
        for key in [
            "PUTTYPLUS_SETTINGS_INI",
            "PUTTYPLUS_CONN_INI",
            "PUTTYPLUS_DB_INI",
            "PUTTYPLUS_HIST_INI",
            "PUTTYPLUS_COLS_INI",
            "PUTTYPLUS_RECENT_INI",
            "PUTTYPLUS_VAULT",
        ] {
            std::env::remove_var(key);
        }
        std::env::set_var("XDG_CONFIG_HOME", &cfg);
    }

    gtk::init().expect("gtk init");
    puttyplus::theme::apply(puttyplus::theme::Theme::Light);

    let panel = SftpPanel::new(&ConnOptions::default());
    // ⚠️ **只建界面，不连远端**（`ensure` 不会去连）⇒ CI 上也跑得动。
    dockerui::ensure(&panel.st);
    let page = dockerui::page_for_test(&panel.st).expect("应当有容器页");

    // 真实主窗几何：侧栏 240px，容器页在 Paned 的剩余宽度里。
    let tabs = puttyplus::tabs::Tabs::new();
    let sidebar = puttyplus::sidebar::Sidebar::new(std::rc::Rc::clone(&tabs));
    sidebar.setup();
    let sidebar_wrap = gtk::Box::new(gtk::Orientation::Vertical, 0);
    sidebar_wrap.set_size_request(180, -1);
    sidebar_wrap.append(&sidebar.widget);
    let paned = gtk::Paned::new(gtk::Orientation::Horizontal);
    paned.set_start_child(Some(&sidebar_wrap));
    paned.set_end_child(Some(&page));
    paned.set_position(240);

    let win = gtk::Window::new();
    win.set_title(Some("容器操作列冒烟"));
    win.set_default_size(1200, 780);
    win.set_child(Some(&paned));
    win.present();
    pump(300);

    dockerui::set_rows_for_test(&panel.st, fake_containers());
    pump(200);

    // ⚠️ **阶段 211：双行名称格的第二行不许被切**（用户 2026-11-30 报的
    //   「字没显示全」：容器表第一行的第二行「N 个容器」被行边界切掉一半）。
    //
    //   ⇒ 判据是「**溢出量**」：内容底 − 格子底（安全网之前算的）
    //   ⇒ **正数 = 行高量小了** ⇒ 0 = 没被切。
    //   ⇒ 假数据里那个 compose 项目行第二行是「N 个容器」（**中文**）
    //   ⇒ 中文行高比拉丁高 ⇒ 它就是最容易把行撑破的那一行。
    let (drawn, overflow) = dockerui::container_name_cell_overflow_for_test(&panel.st)
        .expect("容器表应当有名称列的渲染器");
    println!("[信息] 名称格画了 {drawn} 格｜最大溢出 {overflow}px");
    assert!(drawn > 0, "名称格一格都没画 ⇒ 断言没有意义");
    assert_eq!(
        overflow, 0,
        "❌ 名称格的第二行本来会被切：溢出 {overflow}px ⇒ 行高量小了"
    );

    // ---- 阶段 214：**左侧导航项不许把字裁掉** ----
    //
    // ⚠️ **用户 2026-12-02 截图里的「已停止」少了底下一横** ⇒ 那是
    //   「按钮给内容的那份高度不够」⇒ 中文的墨迹比西文高 ⇒ 被裁掉。
    //   ⇒ 阶段 214 实测（10.5pt 字、1em=14px）：分配高 24/26/27px **全都削字**，
    //     **29px（2.1em）才完整** ⇒ 高度必须 ≥ 2.1em。
    //
    // ⚠️ **钩子是阶段 211 就有的 `nav_item_heights_for_test`，一直没人用**
    //   ⇒ 以前削字没人抓得到 ⇒ 这条把它钉上。
    //
    // ⇒ 判据两条：
    //   ① **文字没被压扁**：文字标签的分配高 ≥ 它自己的自然高；
    //   ② **留白够**：按钮分配高 ≥ 文字自然高 × 1.25（2.0em ⇒ 1.23 倍
    //      ⇒ 会被挡在外面；2.1em ⇒ 1.32 倍 ⇒ 放行）。
    // ⚠️ **阶段 215：判据改用「纯文字需要高」（墨迹法）**：
    //   拿 measure() 的「自然高」当「文字需要多高」会**假红** ——
    //   CSS 的 min-height 会**顶替**标签的自然高度（1.9em ⇒ 报 26px，
    //   而纯文字只有 20px）⇒ 判据失真（阶段 215 踩过）。
    let navs = dockerui::nav_item_heights_for_test(&panel.st);
    let fits = dockerui::nav_item_text_fit_for_test(&panel.st);
    assert!(!navs.is_empty(), "侧栏导航项一个都没有 ⇒ 断言没有意义");
    assert_eq!(
        navs.len(),
        fits.len(),
        "两个钩子返回的项数对不上 ⇒ 断言的前提坏了"
    );
    for ((label, alloc, min_h, nat_h, _text_alloc, _text_nat), (_, fit_alloc, need)) in
        navs.iter().zip(fits.iter())
    {
        println!(
            "[信息] 导航项 {label:?}：按钮 分配 {alloc}px｜最小 {min_h}px｜自然 {nat_h}px｜文字 分配 {fit_alloc}px｜纯文字需要 {need}px｜余量 {}px",
            fit_alloc - need
        );
        assert!(
            *fit_alloc >= *need,
            "❌ 侧栏导航项「{label}」的文字被压扁了：分配 {fit_alloc}px < 纯文字需要 {need}px ⇒ 字会被裁掉"
        );
        // ⚠️ **要 2px 余量**（阶段 215：真实程序里差的就是那 0.7px）。
        assert!(
            *fit_alloc >= *need + 2,
            "❌ 侧栏导航项「{label}」余量不足：分配 {fit_alloc}px 只比纯文字需要 {need}px 多 {}px（要 2px）",
            fit_alloc - need
        );
        assert!(
            *alloc * 4 >= *need * 5,
            "❌ 侧栏导航项「{label}」太挤了：分配 {alloc}px 不到纯文字需要 {need}px 的 1.25 倍 ⇒ 中文底下一横会被削掉"
        );
    }

    // ---- ⓪ 真实分配宽度：窄窗与宽窗都必须完整显示操作列 ----
    //
    // ⚠️ **判据是「按表格的实际分配宽度」的**，不是写死一组列名：
    //   ① 表格 ≥「中」档阈值 ⇒ **端口列与资源列必须都在**；
    //   ② 表格 <「中」档阈值 ⇒ **端口列与资源列必须都不在**；
    //   ③ **操作列永远在、且完整可见**（这才是本冒烟的真正目的）。
    //   ⇒ **阈值从库里取**（`dockerui::COL_DENSITY_MEDIUM_MIN`）⇒ 不用在
    //     测试里抄一份数字（阶段 200 的教训：抄岔 ⇒ 假绿）。
    //
    // ⚠️⚠️ **窗口宽度必须按「显示器实际宽度」取**（2026-11-29 CI 实测）：
    //   CI 的 Xvfb 屏幕只有 **1280** 宽 ⇒ 请求 **1440** 宽的窗口会被**屏幕
    //   夹住**（实测：`窗口=1280px`）⇒ 表格只剩 840px ⇒ 掉回「窄」档
    //   ⇒ 写死「宽窗 ⇒ 5 列」的断言**在 CI 上恒红**（本地 1600 宽却是绿的
    //   ⇒ **典型的「本地绿、CI 红」**）。
    //   ⇒ 与 `welcome_semantics_smoke` 同一套路：宽度取显示器的值。
    //
    // ⚠️ **阶段 201：容器页多了一根 180px 的左侧导航栏**（Davish 那根）
    //   ⇒ 同样窗口宽度下表格窄了 ⇒ 1200 宽时表格 776px ⇒「窄」档。
    //
    // ⚠️ **阶段 196：没有「镜像」列了** —— 镜像名进了**名称格第二行**
    //   （小字 tag，仿 Davish）⇒ 省出一整列宽度。
    let screen_w = gtk::gdk::Display::default()
        .and_then(|d| {
            let mons = d.monitors();
            let first = mons.item(0)?;
            first.downcast::<gtk::gdk::Monitor>().ok()
        })
        .map(|m| m.geometry().width())
        .unwrap_or(1280) as i32;
    println!("[信息] 显示器宽度 = {screen_w}px（窗口宽度按它取，免得被屏幕夹住）");

    // 宽窗那一档：**另起一个面板**（同一个页面**不能有两个父级** ⇒ 不能把
    // 上面那个页面搬过来）⇒ **不带侧栏** ⇒ 表格能拿到整屏宽度 ⇒ 连 1280
    // 宽的 CI 屏幕也能进「中」档（表格 ≈ 1090px）⇒ **CI 也覆盖到端口/资源列**。
    let panel2 = SftpPanel::new(&ConnOptions::default());
    dockerui::ensure(&panel2.st);
    let wide_page = dockerui::page_for_test(&panel2.st).expect("应当有容器页");
    dockerui::set_rows_for_test(&panel2.st, fake_containers());
    let wide_win = gtk::Window::new();
    wide_win.set_title(Some("容器操作列冒烟（宽窗）"));
    wide_win.set_default_size(screen_w, 780);
    wide_win.set_child(Some(&wide_page));
    wide_win.present();
    pump(300);

    for (label, width, height, wide) in [
        ("窄窗（侧栏 240）", 1200.min(screen_w), 780, false),
        ("窄窗（1024）", 1024.min(screen_w), 700, false),
        ("宽窗（整屏，无侧栏）", screen_w, 780, true),
    ] {
        let win = if wide { &wide_win } else { &win };
        let st = if wide { &panel2.st } else { &panel.st };
        win.set_default_size(width, height);
        pump(300);
        let view = dockerui::view_for_test(st).expect("应当有表格");
        let titles = dockerui::column_titles_for_test(st);
        let has_port = titles.iter().any(|t| t.starts_with("端口"));
        let has_res = titles.iter().any(|t| t.starts_with("资源"));
        let medium = view.width() >= dockerui::COL_DENSITY_MEDIUM_MIN;
        println!(
            "[信息] {label} {width}×{height}：窗口={}px，TreeView={}px，档位={:?}，列={titles:?}",
            win.width(),
            view.width(),
            dockerui::column_layout_for_test(st).0
        );
        assert_eq!(
            (has_port, has_res),
            (medium, medium),
            "{label} {width}×{height}：表格 {}px，{}「中」档阈值 {} ⇒ 端口/资源列应当在={medium}，实际列={titles:?}",
            view.width(),
            if medium { "≥" } else { "<" },
            dockerui::COL_DENSITY_MEDIUM_MIN
        );
        // ⚠️ **操作列永远在**（这才是本冒烟的真正目的）。
        assert!(
            titles.iter().any(|t| t == "操作"),
            "{label} {width}×{height}：操作列没了：{titles:?}"
        );
        let col = view
            .column((view.n_columns() - 1) as i32)
            .expect("应当有操作列");
        let path = row_path(&view, "proj").expect("模型里应当有 proj 行");
        let area = view.cell_area(Some(&path), Some(&col));
        let (x0, _) = view.convert_bin_window_to_widget_coords(area.x(), area.y());
        let n = dockerui::row_action_icons_for_test(st, "proj").len();
        let group_w = (puttyplus::panel::actioncell::SLOT_W * n as i32
            - puttyplus::panel::actioncell::ICON_GAP)
            .max(puttyplus::panel::actioncell::ICON_SIZE);
        assert!(
            x0 >= 0 && x0 + area.width() <= view.width(),
            "{label} {width}×{height} 操作列跑出视口：x={x0}, w={}, view={}",
            area.width(),
            view.width()
        );
        assert!(
            area.width() >= group_w + 16,
            "{label} {width}×{height} 操作列裁掉图标：列宽 {}，图标组 {group_w}",
            area.width()
        );
        // ⚠️ **不许要横向滚动**（P0-1 验收：「任意宽度下不需要横向滚动才能
        //   执行启停、重启和查看详情」）⇒ 可见列的最小宽度之和必须塞得下。
        let min_total: i32 = (0..view.n_columns())
            .filter_map(|i| view.column(i as i32))
            .filter(|c| c.is_visible())
            .map(|c| c.min_width().max(0))
            .sum();
        assert!(
            min_total <= view.width(),
            "{label} {width}×{height} 可见列最小宽合计 {min_total} 超过表格宽 {} ⇒ 会出横向滚动条",
            view.width()
        );
        println!(
            "[信息] {label} {width}×{height}：TreeView={}px，最小宽合计={min_total}，操作列={}px，列={titles:?}",
            view.width(),
            area.width()
        );
        if let Ok(prefix) = std::env::var("PP_DOCKER_SHOT") {
            let _ = std::process::Command::new("xdotool")
                .arg("windowraise")
                .status();
            let path = format!("{prefix}-{width}.png");
            let _ = std::process::Command::new("import")
                .args(["-window", "root", &path])
                .status();
        }
    }
    win.set_default_size(1200, 780);
    pump(200);

    // ---- ① 列：CPU / 内存 / 详情退役了，多了「操作」----
    let titles = dockerui::column_titles_for_test(&panel.st);
    println!("[信息] 现在的列：{titles:?}");
    assert!(
        !titles.iter().any(|t| t == "CPU"),
        "「CPU」列应当退役：{titles:?}"
    );
    assert!(
        !titles.iter().any(|t| t == "内存"),
        "「内存」列应当退役：{titles:?}"
    );
    assert!(
        !titles.iter().any(|t| t == "详情"),
        "「详情」列应当退役：{titles:?}"
    );
    assert!(
        titles.iter().any(|t| t == "操作"),
        "应当有一列「操作」：{titles:?}"
    );

    // ---- ② **容器行 3 颗**（启动 / 停止 / 重启）—— 阶段 160 ----
    //
    // ⚠️ 用户 2026-11-24：「操作列只保留启动、停止、重启，把其他的都移到
    //   右键菜单里」⇒ **容器行**。
    let c_icons = dockerui::row_action_icons_for_test(&panel.st, "solo-a");
    let c_names: Vec<&str> = c_icons.iter().map(|(i, _)| i.as_str()).collect();
    println!("[信息] 容器行的操作图标：{c_names:?}");
    assert_eq!(c_icons.len(), 3, "容器行应当 3 颗图标：{c_names:?}");
    assert_eq!(
        c_names,
        vec!["pp-play", "pp-stop", "view-refresh-symbolic"],
        "容器行应当只有 启动/停止/重启：{c_names:?}"
    );
    // ⚠️ **阶段 162：compose 项目行还要 up / down**（用户 2026-11-24：
    //   「compose 项目的操作列中应该还有与 up 和 down 对应的按钮」）。
    // ⚠️ **阶段 163：换成一颗「重建」**（用户 2026-11-24：「down 了之后
    //   容器界面就看不到了 ⇒ 那 up 也没意义 ⇒ 就来一个 recreate 吧」）⇒
    //   **项目行 4 颗**、**没有「销毁」那颗**。
    let p_icons = dockerui::row_action_icons_for_test(&panel.st, "proj");
    let p_names: Vec<&str> = p_icons.iter().map(|(i, _)| i.as_str()).collect();
    println!("[信息] 项目行的操作图标：{p_names:?}");
    assert_eq!(p_icons.len(), 4, "项目行应当 4 颗图标：{p_names:?}");
    assert_eq!(
        p_names,
        vec![
            "pp-play",
            "pp-stop",
            "view-refresh-symbolic",
            "edit-copy-symbolic"
        ],
        "项目行应当是 启动/停止/重启/重建：{p_names:?}"
    );

    // ---- ③ 图标名在系统主题里真的存在（写错 ⇒ 空白方块）----
    let theme = gtk::IconTheme::for_display(&gtk::gdk::Display::default().expect("display"));
    for n in c_names.iter().chain(p_names.iter()) {
        // ⚠️ **`pp-` 开头的是自绘图标**（阶段 157：Adwaita 只有实心的 ▶ / ■
        //   ⇒ 混在一排线性图标里太扎眼 ⇒ 自己画描边版）⇒ 不在主题里。
        if n.starts_with("pp-") {
            continue;
        }
        assert!(theme.has_icon(*n), "系统主题里没有图标 {n}（会显示成空白方块）");
    }

    // ---- ④ 可用性看原始状态 ----
    assert!(
        !dockerui::row_action_enabled_for_test(&panel.st, "solo-a", "start"),
        "运行中的容器「启动」应当点不了"
    );
    assert!(
        dockerui::row_action_enabled_for_test(&panel.st, "solo-a", "stop"),
        "运行中的容器「停止」应当能点"
    );
    assert!(
        dockerui::row_action_enabled_for_test(&panel.st, "solo-b", "start"),
        "已停止的容器「启动」应当能点"
    );
    assert!(
        !dockerui::row_action_enabled_for_test(&panel.st, "solo-b", "stop"),
        "已停止的容器「停止」应当点不了"
    );
    // ⚠️ **项目全在跑 ⇒「启动」点不了**（没得启动）。
    assert!(
        !dockerui::row_action_enabled_for_test(&panel.st, "proj", "start"),
        "全在跑的项目「启动」应当点不了"
    );
    assert!(
        dockerui::row_action_enabled_for_test(&panel.st, "proj", "stop"),
        "全在跑的项目「停止」应当能点"
    );

    // ---- ⑤ 点「详情」⇒ 弹窗打开（详情不再在页面下半区）----
    assert!(
        !dockerui::detail_visible_for_test(&panel.st),
        "详情弹窗不该自己开着"
    );
    dockerui::dispatch_action_for_test(&panel.st, "solo-a", "container", "detail");
    pump(300);
    assert!(
        dockerui::detail_visible_for_test(&panel.st),
        "点「详情」应当打开详情弹窗"
    );
    let wtitle = dockerui::detail_window_title_for_test(&panel.st);
    println!("[信息] 弹窗标题：{wtitle:?}");
    assert!(wtitle.contains("solo-a"), "弹窗标题应当有容器名：{wtitle:?}");

    // ---- ⑥ 点「停止」⇒ 二次确认（写操作仍然要问一句）----
    let before = toplevel_count();
    let action_before = dockerui::last_action_for_test(&panel.st);
    dockerui::dispatch_action_for_test(&panel.st, "solo-a", "container", "stop");
    pump(300);
    let after = toplevel_count();
    println!("[信息] 顶层窗口数 {before} → {after}");
    assert!(after > before, "点「停止」应当弹出确认框（写操作有二次确认）");
    assert_eq!(
        dockerui::last_action_for_test(&panel.st),
        action_before,
        "没点确定就执行了！"
    );
    // 关掉确认框（**不是点确定**）⇒ 什么都不该发生。
    close_last_toplevel();
    pump(300);
    assert_eq!(
        dockerui::last_action_for_test(&panel.st),
        action_before,
        "取消之后动作还是跑了"
    );
    assert!(
        !puttyplus::windows::dialogs_without_parent()
            .iter()
            .any(|t| t.contains("请确认")),
        "确认框没有父窗口：{:?}",
        puttyplus::windows::dialogs_without_parent()
    );

    // ---- ⑦ 坐标级：点哪一行就是哪一行（阶段 156）----
    //
    // ⚠️ **为什么必须用真坐标**：`dispatch_action_for_test` /
    //   `click_row_action_for_test` 都**直接构造命中结果** ⇒ **完全绕开
    //   坐标** ⇒ 「点项目行的『编辑』却弹出 term 窗口」（命中**差一行**）
    //   这种 bug **根本测不出来**。
    //
    // ⚠️ **用户 2026-11-23 报的**：「在 docker compose 项目后面显示的是编辑
    //   按钮，但点击之后弹出的是 term 窗口」。
    {
        let view = dockerui::view_for_test(&panel.st).expect("应当有表格");

        // 项目行（compose 项目的父行）。
        let pp = row_path(&view, "proj").expect("模型里应当有 proj 行");
        // ⚠️ **阶段 160**：操作列只剩 3 颗 ⇒ 第 1 颗 = 启动、第 2 颗 = 停止。
        let n_proj = dockerui::row_action_icons_for_test(&panel.st, "proj").len();
        let (x0, y0) = action_icon_pos(&view, &pp, 0, n_proj).expect("应当算出 proj 行第 1 颗图标");
        assert_eq!(
            dockerui::hit_action_at_for_test(&panel.st, x0, y0).as_deref(),
            Some("start"),
            "项目行第 1 颗图标应当是「启动」"
        );
        let (x1, y1) = action_icon_pos(&view, &pp, 1, n_proj).expect("应当算出 proj 行第 2 颗图标");
        assert_eq!(
            dockerui::hit_action_at_for_test(&panel.st, x1, y1).as_deref(),
            Some("stop"),
            "项目行第 2 颗图标应当是「停止」"
        );
        // ⚠️ **阶段 163：项目行第 4 颗 = 重建**（`docker compose up -d
        //   --force-recreate`）⇒ **没有第 5 颗**（down 会删容器 ⇒ 项目行
        //   整行消失 ⇒ 是个死路）。
        let (x3, y3) = action_icon_pos(&view, &pp, 3, n_proj).expect("应当算出 proj 行第 4 颗图标");
        assert_eq!(
            dockerui::hit_action_at_for_test(&panel.st, x3, y3).as_deref(),
            Some("recreate"),
            "项目行第 4 颗图标应当是「重建」"
        );

        // 容器行（独立容器）：⚠️ **阶段 160** ⇒ 第 1 颗 = 启动、第 2 颗 = 停止
        let cp = row_path(&view, "solo-a").expect("模型里应当有 solo-a 行");
        let n_cont = dockerui::row_action_icons_for_test(&panel.st, "solo-a").len();
        let (cx0, cy0) = action_icon_pos(&view, &cp, 0, n_cont).expect("应当算出 solo-a 行第 1 颗图标");
        assert_eq!(
            dockerui::hit_action_at_for_test(&panel.st, cx0, cy0).as_deref(),
            Some("start"),
            "容器行第 1 颗图标应当是「启动」"
        );
        let (cx1, cy1) = action_icon_pos(&view, &cp, 1, n_cont).expect("应当算出 solo-a 行第 2 颗图标");
        assert_eq!(
            dockerui::hit_action_at_for_test(&panel.st, cx1, cy1).as_deref(),
            Some("stop"),
            "容器行第 2 颗图标应当是「停止」"
        );
        // 第 3 颗 = 重启。
        let (cx2, cy2) = action_icon_pos(&view, &cp, 2, n_cont).expect("应当算出 solo-a 行第 3 颗图标");
        assert_eq!(
            dockerui::hit_action_at_for_test(&panel.st, cx2, cy2).as_deref(),
            Some("restart"),
            "容器行第 3 颗图标应当是「重启」"
        );
    }

    // ---- ⑦ 之二：悬停有 tooltip（阶段 157）----
    //
    // ⚠️ **用户 2026-11-23 提的**：「按钮增加tooltip」。
    //
    // ⚠️ **为什么「树视图默认不查 tooltip」是个坑**：GTK4 的
    //   `GtkTreeView` **默认 `has-tooltip = false`** ⇒ 不显式打开的话
    //   `query-tooltip` **一次都不会触发** ⇒ tooltip 写了也白写。
    {
        let view = dockerui::view_for_test(&panel.st).expect("应当有表格");
        let n_proj = dockerui::row_action_icons_for_test(&panel.st, "proj").len();
        let n_cont = dockerui::row_action_icons_for_test(&panel.st, "solo-a").len();
        assert!(
            view.has_tooltip(),
            "表格没开 has-tooltip ⇒ GTK 根本不会来问 tooltip（写了也不显示）"
        );

        // ⚠️ **阶段 160**：操作列只剩 3 颗 ⇒ 第 1 颗 = 启动。
        //   项目全在跑 ⇒ 启动点不了 ⇒ tooltip 要说明原因。
        let pp = row_path(&view, "proj").expect("模型里应当有 proj 行");
        let (x1, y1) = action_icon_pos(&view, &pp, 0, n_proj).expect("应当算出 proj 行第 1 颗图标");
        let tip = dockerui::action_tooltip_at_for_test(&panel.st, x1, y1)
            .expect("项目行第 1 颗图标应当有 tooltip");
        println!("[信息] 项目行第 1 颗图标的 tooltip：{tip:?}");
        assert!(
            tip.contains("启动"),
            "项目行「启动」图标的 tooltip 应当提到启动：{tip:?}"
        );

        // 容器行第 3 颗 = 重启 ⇒ tooltip 提到重启。
        let cp = row_path(&view, "solo-a").expect("模型里应当有 solo-a 行");
        let (x2, y2) = action_icon_pos(&view, &cp, 2, n_cont).expect("应当算出 solo-a 行第 3 颗图标");
        let tip2 = dockerui::action_tooltip_at_for_test(&panel.st, x2, y2)
            .expect("容器行第 3 颗图标应当有 tooltip");
        println!("[信息] 容器行第 3 颗图标的 tooltip：{tip2:?}");
        assert!(
            tip2.contains("重启"),
            "容器行「重启」图标的 tooltip 应当提到重启：{tip2:?}"
        );

        // ⚠️ **阶段 163：项目行第 4 颗（重建）** ⇒ tooltip 得写清
        //   跑的是**哪条命令**（不然 ⬆ 看不出是啥）。
        let (x3, y3) = action_icon_pos(&view, &pp, 3, n_proj).expect("应当算出 proj 行第 4 颗图标");
        let tip3 = dockerui::action_tooltip_at_for_test(&panel.st, x3, y3)
            .expect("项目行第 4 颗图标应当有 tooltip");
        println!("[信息] 项目行第 4 颗（重建）的 tooltip：{tip3:?}");
        assert!(
            tip3.contains("compose up"),
            "项目行「重建」图标的 tooltip 应当写明是 docker compose up：{tip3:?}"
        );
        assert!(
            tip3.contains("--force-recreate"),
            "项目行「重建」图标的 tooltip 应当写明是强制重建：{tip3:?}"
        );

        // ⚠️ **阶段 162：项目行的名字带标记**（加粗 ＋「compose」），
        //   **容器行没有** ⇒ 一眼就分得出「项目」和「容器」。
        let proj_mk = dockerui::row_name_markup_for_test(&panel.st, "proj");
        let solo_mk = dockerui::row_name_markup_for_test(&panel.st, "solo-a");
        println!("[信息] 项目行的名字 markup：{proj_mk:?}");
        assert!(
            proj_mk.contains("<b>proj</b>") && proj_mk.contains("compose"),
            "项目行的名字应当加粗并带「compose」标记：{proj_mk:?}"
        );
        assert!(
            solo_mk.is_empty(),
            "容器行的名字不该带标记：{solo_mk:?}"
        );

        // 悬停**不在图标上**的地方 ⇒ 没有 tooltip（不该乱弹）。
        assert!(
            dockerui::action_tooltip_at_for_test(&panel.st, 3, 3).is_none(),
            "空白处不该有 tooltip"
        );
    }

    // ---- ⑧ 弹窗**关得掉**，而且**关完还能再开**（阶段 156）----
    //
    // ⚠️ **用户 2026-11-23 报的**：「操作列点详情按钮，弹出对话框没法关闭」。
    {
        // ⚠️⚠️ **阶段 191：内容里不再摆「关闭」按钮**（用户 2026-11-28：
        //   「右上角专门的关闭按钮也不需要了，用窗口本身的关闭按钮就够了」）
        //   ⇒ 关闭靠**窗口自己的 X**（`close-request`）＋ Esc。
        assert_eq!(
            dockerui::detail_close_button_count_for_test(&panel.st),
            0,
            "内容里不该再有「关闭」按钮（窗口自己那个 X 就够了）"
        );

        // ⚠️ **阶段 208：没有窗了** ⇒ 「关掉」＝ **回到列表页**。
        dockerui::request_close_detail_for_test(&panel.st);
        pump(300);
        assert!(
            !dockerui::detail_visible_for_test(&panel.st),
            "回到列表页后详情页还亮着"
        );
        // ⚠️ **离开详情页不许销毁内容**（内容是**共享的**）。
        assert!(
            dockerui::detail_content_attached_for_test(&panel.st),
            "离开详情页就把详情内容销毁了（内容被解除父子关系了）"
        );

        // **再打开还得能用**（这条专门抓「关一次就再也开不出来」）。
        dockerui::dispatch_action_for_test(&panel.st, "solo-a", "container", "detail");
        pump(300);
        assert!(
            dockerui::detail_visible_for_test(&panel.st),
            "关掉之后再点「详情」应当还能打开"
        );
        assert!(
            dockerui::detail_body_visible_for_test(&panel.st),
            "再打开时详情内容没了"
        );

        // ⚠️ **阶段 208：反复「进详情页 → 回列表页」** ⇒ 内容必须一直活着。
        for round in 1..=2 {
            dockerui::dispatch_action_for_test(&panel.st, "solo-a", "container", "detail");
            pump(300);
            assert!(
                dockerui::detail_visible_for_test(&panel.st),
                "第 {round} 轮：详情页应当能打开"
            );
            dockerui::request_close_detail_for_test(&panel.st);
            pump(300);
            assert!(
                !dockerui::detail_visible_for_test(&panel.st),
                "第 {round} 轮：回到列表页后详情页还亮着"
            );
            assert!(
                dockerui::detail_content_attached_for_test(&panel.st),
                "第 {round} 轮：离开详情页把详情内容销毁了"
            );
        }
    }

    // ---- ⑫ 阶段 239：「查看文件」页回得去文件列表 ----
    //
    // ⚠️ **背景**（用户 2026-12-17）：「查看容器文件，点击文本文件打开后，
    //   **没法返回文件列表**」⇒ 根因：那颗「← 返回文件列表」**既没接点击、
    //   也没登记进 `back_btns`** ⇒ 按钮摆在那儿**点了没反应** ⇒ 用户被
    //   困在预览页里。
    //
    // ⚠️ **为什么放这个冒烟**（CI 名单里有它）：它**只建界面、不连远端**
    //   ⇒ CI 跑得动 ⇒ 这条回归**CI 能守住**。
    {
        // ① **每页都有返回按钮**（查看文件页那颗以前是漏的）。
        let keys = dockerui::back_button_keys_for_test(&panel.st);
        assert!(
            keys.iter().any(|k| k == dockerui::WORK_FILEVIEW),
            "查看文件页没有「← 返回文件列表」按钮：{keys:?}"
        );

        // ② **打开查看文件页**（真走 `show_file_window` 那条路）。
        dockerui::file_view_show_for_test(&panel.st, "/etc/hosts", "127.0.0.1 localhost");
        pump(200);
        assert_eq!(
            dockerui::work_page_for_test(&panel.st),
            dockerui::WORK_FILEVIEW,
            "应当切到「查看文件」页"
        );

        // ③ **真的点那颗按钮** ⇒ 回**文件列表**（不是最外层的容器列表）。
        assert!(
            dockerui::click_back_for_test(&panel.st, dockerui::WORK_FILEVIEW),
            "点不到「← 返回文件列表」按钮"
        );
        pump(200);
        assert_eq!(
            dockerui::work_page_for_test(&panel.st),
            dockerui::WORK_FILES,
            "点「← 返回文件列表」后应当回到**文件页**"
        );
    }

    puttyplus::panel::shutdown(&panel.st);
    drop(panel);
    let _ = std::fs::remove_dir_all(&root);
    println!("docker actioncol smoke ok");
}
