//! 首选项中心的冒烟（审计 P1-4，阶段 69）。
//!
//! **问题**：设置项散在**四个地方**——「外观」窗口、「会话选项」、连接
//! 编辑器、传输队列窗口顶部 ⇒ 用户想调一个设置得先知道它在哪。
//!
//! **断言**：
//! 1. **每个设置项有且只有一个归属页**（注册表里的每一项，它的标题只
//!    出现在它归属的那一页里）——这是审计 P1-4 的验收点；
//! 2. 窗口有**六个页签**，名字就是那六页；
//! 3. 从别的入口进来能**切到指定的那一页**（「外观…」进的是外观页）；
//! 4. 同类**只开一个**窗口（阶段 67 的规矩）。
//!
//! ```text
//! xvfb-run -a cargo run --example settingsui_smoke
//! ```

use gtk::prelude::*;
use puttyplus::settingsui::{self, Page, SETTINGS};
use puttyplus::windows::ToolKind;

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

/// 下拉框第 `i` 项的文字。
fn dd_item(d: &gtk::DropDown, i: u32) -> Option<String> {
    let m = d.model()?;
    let sl = m.downcast_ref::<gtk::StringList>()?;
    sl.string(i).map(|s| s.to_string())
}

/// 下拉框第 0 项的文字（用来认出「汉字字体」那一档）。
fn dd_first_item(d: &gtk::DropDown) -> Option<String> {
    dd_item(d, 0)
}

/// 递归找出控件树里的所有下拉框。
fn collect_dropdowns(w: &gtk::Widget, out: &mut Vec<gtk::DropDown>) {
    if let Some(d) = w.downcast_ref::<gtk::DropDown>() {
        out.push(d.clone());
    }
    let mut cur = w.first_child();
    while let Some(c) = cur {
        collect_dropdowns(&c, out);
        cur = c.next_sibling();
    }
}

fn main() {
    // ⚠️ **先隔离配置**（本仓库规矩）：首选项窗口关掉时会**存窗口大小**
    //   ⇒ 不隔离就写到**用户真实的** settings.ini 里了。
    puttyplus::uitest::isolate_configs("settingsui");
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

    // ---------- 0. 打开首选项**不能慢**（阶段 245）----------
    //
    // ⚠️ **用户报的现象**：在传输队列上点「去设置」，要等 **3 秒**才出对话框。
    //   根因：建窗口时把六页全建出来，其中「终端」页要扫一遍本机字体
    //   （526 族逐个 load_font ≈ 2.1 秒）⇒ 明明只要「传输」页，也得陪着等。
    //
    // ⚠️ **必须是冷进程的第一件事**：字体缓存、GTK 缓存都冷 ⇒ 慢才暴露得出来。
    {
        let t = std::time::Instant::now();
        settingsui::open(Page::Appearance);
        let open_ms = t.elapsed();
        // 「第一帧」的代理指标：GTK 的重绘优先级比空闲回调**高**
        // ⇒ 这个空闲回调跑到时，窗口已经画出来了。
        let first = std::rc::Rc::new(std::cell::Cell::new(None));
        let f2 = first.clone();
        gtk::glib::idle_add_local_once(move || {
            f2.set(Some(t.elapsed()));
        });
        pump(300);
        let first_ms = first.get();
        println!(
            "[实测] 打开首选项（建窗口+present）= {open_ms:?}，第一帧 ≈ {first_ms:?}"
        );
        check!(
            "打开首选项 < 1 秒（以前要 3 秒）",
            open_ms.as_millis() < 1000,
            format!("{open_ms:?}")
        );
        check!(
            "第一帧 < 1 秒（后台扫字体不能把首帧饿死）",
            first_ms.map(|d| d.as_millis() < 1000).unwrap_or(false),
            format!("{first_ms:?}")
        );
    }

    // ---------- 1. 每个设置项有且只有一个归属页 ----------
    {
        let pages: Vec<(Page, Vec<String>)> = Page::all()
            .into_iter()
            .map(|p| {
                let labels = settingsui::page_labels(p);
                (p, labels)
            })
            .collect();
        for it in SETTINGS {
            let mut hits: Vec<Page> = Vec::new();
            for (p, labels) in &pages {
                if labels.iter().any(|l| l == it.label) {
                    hits.push(*p);
                }
            }
            check!(
                &format!("设置项「{}」只出现在一页", it.label),
                hits.len() == 1 && hits[0] == it.page,
                format!(
                    "出现在 {:?}（登记在 {:?}）",
                    hits.iter().map(|p| p.title()).collect::<Vec<_>>(),
                    it.page.title()
                )
            );
        }
    }

    // ---------- 2. 窗口：六个页签 ----------
    settingsui::open(Page::Appearance);
    pump(300);
    check!("首选项窗口开着", settingsui::is_open(), "开都没开");
    let nb = settingsui::pages_notebook().expect("窗口里应当有页签容器");
    check!(
        "六个页签",
        nb.n_pages() == 6,
        format!("{} 个", nb.n_pages())
    );

    // 页签名字就是那六页
    let mut titles: Vec<String> = Vec::new();
    for i in 0..nb.n_pages() {
        // ⚠️ GTK4 的 `tab_label` 认的是**页控件**，不是页序号
        let Some(page_w) = nb.nth_page(Some(i)) else {
            continue;
        };
        let w = nb.tab_label(&page_w);
        if let Some(l) = w.and_then(|w| w.downcast::<gtk::Label>().ok()) {
            titles.push(l.text().to_string());
        }
    }
    let want: Vec<String> = Page::all().iter().map(|p| p.title().to_string()).collect();
    check!(
        "页签名字就是那六页",
        titles == want,
        format!("{titles:?} vs {want:?}")
    );

    // ---------- 3. 能切到指定的那一页 ----------
    settingsui::open(Page::Security);
    pump(200);
    check!(
        "切到「安全」页",
        nb.current_page() == Some(Page::Security.index()),
        format!("当前页 {:?}", nb.current_page())
    );
    settingsui::open(Page::Transfer);
    pump(200);
    check!(
        "切到「传输」页",
        nb.current_page() == Some(Page::Transfer.index()),
        format!("当前页 {:?}", nb.current_page())
    );

    // ---------- 3b. 窗口高度跟着**当前页**走（阶段 172 / UI-04）----------
    //
    // ⚠️ **老行为**：六个页签共用一个 640px 高的窗口 ⇒ 「外观」页只有
    //   几项设置，下方一大片空白（UI 审核 P1-1「上密下空」）。
    {
        let win = puttyplus::windows::tool_window(ToolKind::Settings)
            .expect("首选项窗口应当开着");
        // 每页正文的自然高度
        let natural: Vec<i32> = (0..nb.n_pages())
            .filter_map(|i| nb.nth_page(Some(i)))
            .filter_map(|p| p.downcast::<gtk::ScrolledWindow>().ok())
            .map(|s| {
                s.child()
                    .map(|c| c.measure(gtk::Orientation::Vertical, s.width().max(1)).1)
                    .unwrap_or(0)
            })
            .collect();
        let mut heights = Vec::new();
        for i in 0..nb.n_pages() {
            nb.set_current_page(Some(i));
            pump(500);
            heights.push(win.height());
        }
        println!("[实测] 首选项各页正文自然高 = {natural:?}");
        println!("[实测] 首选项各页窗口高 = {heights:?}");
        let max_h = heights.iter().copied().max().unwrap_or(0);
        let min_h = heights.iter().copied().min().unwrap_or(0);
        check!(
            "不同页签的窗口高度不一样（不再按最高页撑满）",
            max_h - min_h >= 40,
            format!("最高 {max_h}px / 最低 {min_h}px")
        );
        for i in 0..nb.n_pages() as usize {
            let eff = natural[i].min(760);
            let blank = heights[i] - eff;
            check!(
                &format!("第 {i} 页不留大片空白"),
                blank <= eff + 120,
                format!("窗口 {}px − 正文 {eff}px = 空白 {blank}px", heights[i])
            );
        }
    }

    // ---------- 4. 同类只开一个 ----------
    settingsui::open(Page::Appearance);
    pump(200);
    check!(
        "同类只开一个窗口",
        puttyplus::windows::tool_window(ToolKind::Settings).is_some()
            && puttyplus::windows::open_count() == 1,
        format!("登记了 {} 个工具窗", puttyplus::windows::open_count())
    );

    // ---------- 5. 传输设置搬走了：队列窗口顶部只剩摘要 ----------
    {
        let sum = puttyplus::panel::queue::xfer_summary();
        check!(
            "队列顶部摘要说清三样设置",
            sum.contains("断点续传") && sum.contains("SHA-1") && sum.contains("并发"),
            sum
        );
    }

    // ---------- 6. 汉字字体名单**最终补齐**（阶段 245：改成后台补的）----------
    //
    // ⚠️ 现在名单是**异步**来的（建页时只有「（系统默认）」）⇒ 必须验
    //   两件事：① 后台扫出来了；② 真的填进了下拉框。
    {
        settingsui::open(Page::Terminal);
        let mut ready: Option<Vec<String>> = None;
        for _ in 0..60 {
            pump(200);
            if let Some(v) = settingsui::cjk_families_ready() {
                ready = Some(v);
                break;
            }
        }
        let list = ready.clone().unwrap_or_default();
        println!("[实测] 汉字字体名单 = {} 个：{:?}", list.len(), &list[..list.len().min(8)]);
        check!("汉字字体名单扫出来了", !list.is_empty(), "扫了 12 秒还是空的");
        let aliases: Vec<&String> = list
            .iter()
            .filter(|n| n.as_str() == "Sans" || n.as_str() == "Serif" || n.as_str() == "Monospace")
            .collect();
        check!(
            "名单里没有 Pango 的通用别名",
            aliases.is_empty(),
            format!("{aliases:?}")
        );

        // 下拉框里也得真的填进去了
        let nb = settingsui::pages_notebook().expect("窗口里应当有页签容器");
        let page = nb
            .nth_page(Some(Page::Terminal.index()))
            .expect("终端页应当存在");
        let mut dds: Vec<gtk::DropDown> = Vec::new();
        collect_dropdowns(&page.upcast_ref::<gtk::Widget>(), &mut dds);
        let cjk_dd = dds
            .iter()
            .find(|d| dd_first_item(d).as_deref() == Some("（系统默认）"));
        let items = cjk_dd
            .and_then(|d| d.model())
            .map(|m| m.n_items())
            .unwrap_or(0);
        check!(
            "「汉字字体」下拉框里真的填上了字体",
            items > 1,
            format!("只有 {items} 项")
        );
    }

    // ---------- 7. 名单补齐后的「自动定位」不能改坏设置（阶段 245）----------
    //
    // ⚠️ 名单是**异步**来的 ⇒ 补齐后程序会把下拉框**定位**到当前选中的字体
    //   ⇒ 那是**程序**改的 ⇒ 不能当成用户的选择再存一遍 ⇒ 断言设置没被改坏。
    {
        let list = settingsui::cjk_families_ready().unwrap_or_default();
        if let Some(fam) = list.first().cloned() {
            puttyplus::settings::set_term_font_cjk(Some(&fam));
            // 关掉窗口再重开 ⇒ 终端页**重建**（带新的当前值）⇒ 补齐后应定位到它
            if let Some(w) = puttyplus::windows::tool_window(ToolKind::Settings) {
                w.close();
            }
            pump(300);
            settingsui::open(Page::Terminal);
            pump(300);

            let nb = settingsui::pages_notebook().expect("窗口里应当有页签容器");
            let page = nb
                .nth_page(Some(Page::Terminal.index()))
                .expect("终端页应当存在");
            let mut dds: Vec<gtk::DropDown> = Vec::new();
            collect_dropdowns(&page.upcast_ref::<gtk::Widget>(), &mut dds);
            let dd = dds
                .iter()
                .find(|d| dd_first_item(d).as_deref() == Some("（系统默认）"));
            let text = dd.and_then(|d| dd_item(d, d.selected()));
            check!(
                "名单补齐后定位到当前选中的字体",
                text.as_deref() == Some(fam.as_str()),
                format!("下拉框选中 {text:?}，应为 {fam:?}")
            );
            check!(
                "自动定位没有把设置改坏",
                puttyplus::settings::term_font_cjk().as_deref() == Some(fam.as_str()),
                format!("{:?}", puttyplus::settings::term_font_cjk())
            );
        } else {
            check!("本机有含汉字的字体（拿一款来验定位）", false, "名单是空的".to_string());
        }
    }

    if fails.is_empty() {
        println!("settingsui smoke ok");
    } else {
        println!("settingsui smoke 失败 {} 项：", fails.len());
        for f in &fails {
            println!("  - {}", f);
        }
        std::process::exit(1);
    }
}
