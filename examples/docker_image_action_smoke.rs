//! 阶段 210 冒烟：镜像 / 卷的**操作列**（真连 ＋ 真坐标 ＋ 真端到端）。
//!
//! **背景**（用户 2026-11-30）：
//! > 「我们也可以参看 davish，不要右键菜单了，直接用操作列列出动作，一个是
//! >  在终端中运行，就是在终端中给出一个运行容器的命令，可以编辑，然后回车
//! >  就运行了容器，一个是显示镜像层，还有一个删除镜像。」
//! > 「数据卷，也参考 davish，有一个在文件夹打开的操作，可以直接看卷中的内容」
//!
//! **断言**：
//! ① 真连上（127.0.0.1:2233 的测试 sshd）＋ 镜像表 / 卷表都有真数据；
//! ② **坐标级**：镜像操作列第 1/2/3 颗 = 运行 / 镜像层 / 删除（**真坐标**命中，
//!    跟真·手势同一条路 ⇒ 「命中差一行」这种 bug 抓得住）；
//! ③ **端到端**：「显示镜像层」⇒ 镜像层页打开 ＋ 真层到了 ＋ **最大层占满 100%**；
//! ④ **端到端**：「在终端中运行」⇒ **真开了终端页** ＋ 命令**已经在终端里**
//!    （读终端的**可见文本**，不是读「自己算的意图」）＋ **没有执行**
//!    （远端**没有**多出容器）；
//! ⑤ **端到端**：卷操作列第 1 颗 = 在文件夹打开 ⇒ 卷内容页打开 ＋
//!    真的列出了卷里的文件。
//!
//! 运行前提：本机测试 sshd 在 127.0.0.1:2233（公钥认证），且那台机器上
//! **装了 docker**（本机就是 ⇒ 远端 = 本机 ⇒ 跑的是真 docker）。
//! 端口可用 `PP_DOCKER_PORT` 覆盖。
//!
//! 用法（无桌面时用 xvfb-run）：
//!   xvfb-run -a cargo run --example docker_image_action_smoke

#![allow(deprecated)] // 容器工作台的表格沿用 TreeView/TreeStore（与主程序一致）

use gtk::prelude::*;
use puttyplus::args::ConnOptions;
use puttyplus::backend::docker;
use puttyplus::backend::hub;
use puttyplus::panel::dockerui;

const HOST: &str = "127.0.0.1";
/// 冒烟自己造的卷（**有内容** ⇒ 「在文件夹打开」才有东西可看）。
const VOL: &str = "pp_actioncol_smoke";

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

/// 「操作」列里第 N 颗图标的**屏幕坐标**（widget 坐标）。
///
/// ⚠️ **坐标必须从 GTK 自己要**：`cell_area` 给的就是**渲染器画图标的那块
///   矩形** ⇒ 图标从这块矩形的**左边缘**开始排（一个 `SLOT_W` 一颗）
///   ⇒ 算出来的就是**用户眼睛看到的那颗图标**的位置。
///
/// ⚠️ **y 取行的中间**（不是行的第一像素）：列头高度和行高差不多 ⇒ 差一行
///   的误差点在行首时又落回同一行（测不出来）⇒ 必须点中间。
fn action_icon_pos(
    view: &gtk::TreeView,
    path: &gtk::TreePath,
    idx: i32,
    n_icons: usize,
) -> Option<(i32, i32)> {
    use puttyplus::panel::actioncell::{group_offset, ICON_SIZE, SLOT_W};
    // 「操作」列 = 最后一列（阶段 210 把它 append 在最后）。
    let col = view.column((view.n_columns() - 1) as i32)?;
    let area = view.cell_area(Some(path), Some(&col));
    if area.height() <= 0 {
        // 行没显示出来（不在屏幕上）⇒ 算不了。
        return None;
    }
    let (x0, y0) = view.convert_bin_window_to_widget_coords(area.x(), area.y());
    let x = x0 + group_offset(area.width(), n_icons) + idx * SLOT_W + ICON_SIZE / 2;
    let y = y0 + area.height() / 2;
    Some((x, y))
}

/// 截图（`import` 是 ImageMagick 的；没有也不影响测试结果）。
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
    // ⚠️ **别碰用户的真实配置**。
    let settings_ini =
        std::env::temp_dir().join(format!("pp-img-action-smoke-{}.ini", std::process::id()));
    let _ = std::fs::remove_file(&settings_ini);
    unsafe { std::env::set_var("PUTTYPLUS_SETTINGS_INI", &settings_ini) };

    gtk::init().expect("gtk init");
    puttyplus::theme::apply(puttyplus::theme::Theme::Light);

    thread_local! {
        static FAILS: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
    }
    macro_rules! check {
        ($name:expr, $cond:expr, $detail:expr) => {{
            if $cond {
                println!("[ok] {}", $name);
            } else {
                println!("[FAIL] {}：{}", $name, $detail);
                FAILS.with(|f| f.borrow_mut().push(format!("{}：{}", $name, $detail)));
            }
        }};
    }

    let port: i32 = std::env::var("PP_DOCKER_PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(2233);
    let user = std::env::var("USER").unwrap_or_else(|_| "fwt".into());
    let keyfile = std::env::var("HOME")
        .map(|h| format!("{h}/.ssh/id_rsa"))
        .unwrap_or_default();
    let opts = ConnOptions {
        proto: "ssh".into(),
        host: HOST.into(),
        port,
        user: user.clone(),
        keyfile: Some(keyfile.clone()),
        ..Default::default()
    };

    // ⚠️ **真的建一个 Tabs**（阶段 210：「在终端中运行」要开**真终端页**
    //   ⇒ 终端页挂在 Tabs 上 ⇒ 没有 Tabs 就验不了这一段）。
    let live = puttyplus::tabs::Tabs::new();
    live.open(&opts);
    let win = gtk::Window::new();
    win.set_title(Some("docker 镜像操作列冒烟"));
    win.set_default_size(1200, 900);
    win.set_child(Some(&live.notebook));
    win.present();
    pump(600);

    let Some(st) = live.current_panel_state() else {
        println!("[FAIL] 没有当前面板");
        std::process::exit(101);
    };
    let mut connected = false;
    for _ in 0..200 {
        pump(50);
        if st.conn_ok.get() {
            connected = true;
            break;
        }
    }
    check!(
        "① 连上了测试 sshd",
        connected,
        format!("127.0.0.1:{port} 一直没连上")
    );
    if !connected {
        std::process::exit(101);
    }

    // ---- 拿共享连接 ＋ 造一个**有内容**的卷（真跑 docker）----
    let (_shared, session) = hub::runtime().block_on(async {
        let creds = hub::Creds {
            keyfile: Some(keyfile.clone()),
            ..Default::default()
        };
        let key = hub::ServerKey::new(HOST, port, &user);
        let shared = hub::acquire(key, &creds).await.expect("应当能连上");
        let session = shared.session().clone();
        let _ = docker::run_cmd(&session, &format!("docker volume rm -f {VOL} 2>&1")).await;
        let _ = docker::run_cmd(&session, &format!("docker volume create {VOL} 2>&1")).await;
        // ⚠️ **用本机已有的镜像**（别去 pull ⇒ 离线也能跑）。
        let _ = docker::run_cmd(
            &session,
            &format!("docker run --rm -v {VOL}:/v postgres:16-alpine sh -c 'echo hi > /v/hello.txt' 2>&1"),
        )
        .await;
        (shared, session)
    });

    // ---- 挂容器页 ⇒ 真数据 ----
    dockerui::mount(&st);
    pump(300);
    dockerui::refresh_for_test(&st);
    let mut waited = 0;
    while waited < 60 && dockerui::images_rows_for_test(&st).is_empty() {
        pump(200);
        waited += 1;
    }
    let imgs = dockerui::images_rows_for_test(&st);
    check!(
        "① 镜像表有真数据",
        !imgs.is_empty(),
        format!("等了 {waited} 次还是空的")
    );
    let mut waited2 = 0;
    while waited2 < 60 && dockerui::volumes_rows_for_test(&st).is_empty() {
        pump(200);
        waited2 += 1;
    }
    let vols = dockerui::volumes_rows_for_test(&st);
    check!(
        "① 卷表有真数据",
        !vols.is_empty(),
        format!("等了 {waited2} 次还是空的")
    );
    check!(
        "① 冒烟自己造的卷在列表里",
        vols.iter().any(|v| v.0 == VOL),
        format!("卷表={vols:?}")
    );

    // ================= ② 坐标级：镜像操作列三颗图标 =================
    //
    // ⚠️ **挑「名字最短」的那个非悬空镜像**：④ 要看终端里的**那行文字**
    //   ⇒ 命令太长会被**终端换行**截断 ⇒ 断言就「看着命令在、其实缺一截」。
    let mut names: Vec<String> = imgs
        .iter()
        .map(|r| {
            if r.1.is_empty() || r.1 == "<none>" {
                r.0.clone()
            } else {
                format!("{}:{}", r.0, r.1)
            }
        })
        .filter(|n| !n.starts_with("<none>"))
        .collect();
    names.sort_by_key(|n| n.len());
    let image_name = names.first().cloned().unwrap_or_default();
    println!("[信息] 测的镜像：{image_name:?}");
    {
        dockerui::seg_show_for_test(&st, dockerui::SEG_IMAGES);
        pump(400);
        let view = dockerui::images_view_for_test(&st).expect("应当有镜像表");
        let path = gtk::TreePath::from_indices(&[0]);
        let n = dockerui::IMAGE_ACTIONS;
        // ⚠️ **第 0 行「该是」的名字**（单一来源：跟生产代码同一个函数）。
        let row0 = &imgs[0];
        let want_name = dockerui::image_row_target_name_of(&row0.0, &row0.1, &row0.2);
        for (idx, want) in [(0, "run"), (1, "layers"), (2, "remove")] {
            let (x, y) = action_icon_pos(&view, &path, idx as i32, n)
                .unwrap_or_else(|| panic!("应当算出镜像操作列第 {} 颗图标", idx + 1));
            let hit = dockerui::hit_images_action_at_for_test(&st, x, y);
            check!(
                &format!("② 镜像操作列第 {} 颗是「{want}」", idx + 1),
                hit.as_ref().map(|h| h.0.as_str()) == Some(want),
                format!("命中={hit:?}（坐标 {x},{y}）")
            );
            // ⚠️ **必须落在「那一行」**：只查动作名会漏掉「命中差一行」——
            //   实测：不换算坐标 ⇒ 差 25px（列头高）⇒ 命中**下一行**，
            //   而每一行的动作名都一样 ⇒ **看不出来**。
            check!(
                &format!("② 镜像操作列第 {} 颗命中的是**第 0 行**", idx + 1),
                hit.as_ref().map(|h| h.1.as_str()) == Some(want_name.as_str()),
                format!("命中={hit:?} 应当是第 0 行（{want_name:?}）")
            );
        }
        if let Ok(base) = std::env::var("PP_DOCKER_SHOT") {
            shot(&format!("{base}-images-actioncol.png"));
        }
        // ⚠️ **点在别的列上** ⇒ 不算命中（不能误触发）。
        if let Some(col0) = view.column(0) {
            let area = view.cell_area(Some(&path), Some(&col0));
            if area.height() > 0 {
                let (ox, oy) = view.convert_bin_window_to_widget_coords(
                    area.x() + 5,
                    area.y() + area.height() / 2,
                );
                check!(
                    "② 点在「仓库」列不算命中",
                    dockerui::hit_images_action_at_for_test(&st, ox, oy).is_none(),
                    format!("坐标 {ox},{oy} 竟然命中了")
                );
            }
        }
    }

    // ================= ③ 端到端：「显示镜像层」 =================
    {
        dockerui::dispatch_image_action_for_test(&st, &image_name, "layers");
        let mut w = 0;
        while w < 60 && dockerui::image_layers_rows_for_test(&st).is_empty() {
            pump(200);
            w += 1;
        }
        let layers = dockerui::image_layers_rows_for_test(&st);
        check!(
            "③ 镜像层页开着",
            dockerui::image_layers_page_open_for_test(&st),
            "工作区没换到镜像层页"
        );
        check!(
            "③ 镜像层页的标题带着镜像名",
            dockerui::image_layers_title_for_test(&st).contains(&image_name),
            format!("标题={:?}", dockerui::image_layers_title_for_test(&st))
        );
        check!(
            "③ 真的取到层了",
            !layers.is_empty(),
            format!("等了 {w} 次还是空的")
        );
        if let Ok(base) = std::env::var("PP_DOCKER_SHOT") {
            shot(&format!("{base}-image-layers.png"));
        }
        // ⚠️ **大小条**：最大的一层要**占满**（100%）。
        check!(
            "③ 最大的一层大小条占满 100%",
            layers.iter().any(|l| l.2 == "100"),
            format!("层={layers:?}")
        );
        // ⚠️ **层号从 0 起**（跟 Davish 截图一致）。
        check!(
            "③ 层号从 0 起",
            layers.first().map(|l| l.0 == "0").unwrap_or(false),
            format!("第一层={:?}", layers.first())
        );
    }

    // ================= ④ 端到端：「在终端中运行」 =================
    {
        let before_pages = {
            let tabs = live.tabs.borrow();
            let t = tabs
                .iter()
                .find(|t| std::rc::Rc::ptr_eq(&t.panel_st, &st))
                .expect("应当有这个标签");
            t.term_pages.borrow().len()
        };
        // ⚠️ **远端用这个镜像的容器数**（执行前后比）⇒ 证明「命令没被执行」。
        let count_cmd = format!(
            "docker ps -a --filter ancestor={} --format '{{{{.ID}}}}' 2>/dev/null | wc -l",
            image_name
        );
        let before_containers = hub::runtime().block_on(async {
            match docker::run_cmd(&session, &count_cmd).await {
                Ok((_, out)) => out.trim().parse::<usize>().unwrap_or(0),
                Err(_) => 0,
            }
        });
        dockerui::dispatch_image_action_for_test(&st, &image_name, "run");
        // ⚠️ **等终端真的起来**（要建 SSH 会话 ⇒ 有延迟）。
        //
        // ⚠️ **要等「整条命令都回显完」**（2026-12-01 实测踩到）：
        //   远端是**逐字回显**的 ⇒ 屏幕上先出现命令的**前半截**
        //   （`docker run --rm -it --entrypoint /bin/sh 'mysq`）⇒
        //   只等前半截就收手 ⇒ 后面的镜像名还没到 ⇒ 断言「命令里没有
        //   这个镜像」⇒ **假红**。
        //   ⇒ 改成：**等到镜像名也出现**为止（或者超时）。
        //   ⇒ 而且**比对时去掉所有空白** ⇒ 命令太长被终端**换行**
        //   （屏幕窄 ⇒ 折到下一行）也不算少。
        let mut text = String::new();
        for _ in 0..300 {
            pump(100);
            let tp = {
                let tabs = live.tabs.borrow();
                let t = tabs
                    .iter()
                    .find(|t| std::rc::Rc::ptr_eq(&t.panel_st, &st))
                    .expect("应当有这个标签");
                let pages = t.term_pages.borrow();
                pages.last().map(|(_, tp)| tp.clone())
            };
            if let Some(tp) = tp {
                if let Some(t) = tp.terminal().visible_text() {
                    text = t;
                    let flat: String = text.chars().filter(|c| !c.is_whitespace()).collect();
                    if flat.contains(&image_name.replace(char::is_whitespace, "")) {
                        break;
                    }
                }
            }
        }
        // ⚠️ **去掉空白再比**（终端换行 ⇒ 屏幕上是断开的）。
        let flat: String = text.chars().filter(|c| !c.is_whitespace()).collect();
        let after_pages = {
            let tabs = live.tabs.borrow();
            let t = tabs
                .iter()
                .find(|t| std::rc::Rc::ptr_eq(&t.panel_st, &st))
                .expect("应当有这个标签");
            t.term_pages.borrow().len()
        };
        check!(
            "④ 真的多开了一个终端页",
            after_pages > before_pages,
            format!("终端页数 {before_pages} → {after_pages}")
        );
        check!(
            "④ 终端里已经有那条 docker run 命令",
            text.contains("docker run --rm -it --entrypoint /bin/sh"),
            format!("终端文本={text:?}")
        );
        check!(
            "④ 命令里带着这个镜像",
            flat.contains(&image_name.replace(char::is_whitespace, "")),
            format!("终端文本={text:?}")
        );
        // ⚠️ **命令只是「摆在那儿」**：没带回车 ⇒ **不该执行** ⇒
        //   远端**不该**多出用这个镜像的容器。
        let after_containers = hub::runtime().block_on(async {
            match docker::run_cmd(&session, &count_cmd).await {
                Ok((_, out)) => out.trim().parse::<usize>().unwrap_or(0),
                Err(_) => 0,
            }
        });
        check!(
            "④ 命令只是摆在那儿，没有执行",
            before_containers == after_containers,
            format!("用这个镜像的容器 {before_containers} → {after_containers}")
        );
    }

    // ================= ⑤ 端到端：卷的「在文件夹打开」 =================
    {
        // ⚠️ **先切回容器页**：④ 开了个**终端子页签**（当前页签变成终端了）
        //   ⇒ 容器页被**藏起来** ⇒ 它的表格**没被 realize** ⇒
        //   `cell_area` 会报 GTK-CRITICAL（坐标算不出来）。
        dockerui::mount(&st);
        pump(600);
        // ⚠️ **还要切回「列表页」**：③ 把工作区换到了**镜像层页** ⇒
        //   卷表（在列表页里）也就没被 realize ⇒ 同样算不出坐标。
        dockerui::goto_list_page_for_test(&st);
        pump(400);
        dockerui::seg_show_for_test(&st, dockerui::SEG_VOLUMES);
        pump(600);
        let view = dockerui::volumes_view_for_test(&st).expect("应当有卷表");
        check!(
            "⑤ 卷表已经画出来了（能算坐标）",
            view.is_realized(),
            "卷表没 realize ⇒ 算不出图标坐标"
        );
        // ⚠️ **找冒烟自己那个卷**（在第几行不知道 ⇒ 按名字找）。
        let idx = vols.iter().position(|v| v.0 == VOL).unwrap_or(0) as i32;
        let path = gtk::TreePath::from_indices(&[idx]);
        let (x, y) = action_icon_pos(&view, &path, 0, 1).expect("应当算出卷操作列那颗图标");
        let hit = dockerui::hit_volume_action_at_for_test(&st, x, y);
        check!(
            "⑤ 卷操作列那颗是「在文件夹打开」",
            hit.as_ref().map(|h| h.0.as_str()) == Some("open"),
            format!("命中={hit:?}（坐标 {x},{y}）")
        );
        check!(
            "⑤ 命中的是那个卷",
            hit.as_ref().map(|h| h.1.as_str()) == Some(VOL),
            format!("命中={hit:?}")
        );
        dockerui::dispatch_volume_action_for_test(&st, VOL);
        let mut w = 0;
        while w < 60 && dockerui::volume_files_rows_for_test(&st).is_empty() {
            pump(200);
            w += 1;
        }
        let files = dockerui::volume_files_rows_for_test(&st);
        check!(
            "⑤ 卷内容页开着",
            dockerui::volume_files_page_open_for_test(&st),
            "工作区没换到卷内容页"
        );
        check!(
            "⑤ 卷内容页的标题带着卷名",
            dockerui::volume_files_title_for_test(&st).contains(VOL),
            format!("标题={:?}", dockerui::volume_files_title_for_test(&st))
        );
        if let Ok(base) = std::env::var("PP_DOCKER_SHOT") {
            shot(&format!("{base}-volume-files.png"));
        }
        check!(
            "⑤ 真的列出了卷里的文件",
            files.iter().any(|f| f.0 == "hello.txt"),
            format!("卷内容={files:?}")
        );
    }

    // ---- 收尾：把冒烟造的卷删掉（不留垃圾）----
    hub::runtime().block_on(async {
        let _ = docker::run_cmd(&session, &format!("docker volume rm -f {VOL} 2>&1")).await;
    });

    let fails = FAILS.with(|f| f.borrow().clone());
    if fails.is_empty() {
        println!("\n[全部通过] 阶段 210 冒烟");
    } else {
        println!("\n[失败 {} 条]", fails.len());
        for f in &fails {
            println!("  - {f}");
        }
        std::process::exit(1);
    }
}
