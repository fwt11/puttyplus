//! 阶段 224 冒烟：**长文本的 ⓘ 与就地展开**（用户 2026-12-12 报「text / json
//! 这类长文本看起来很费劲」）。
//!
//! **不连真库**——纯界面验证（造一个含长文本列的结果页签）。
//!
//! 验四件事（**全部真点**，xdotool）：
//! 1. 长文本那一格**右侧有 ⓘ** ⇒ 点它 ⇒ **底部「值编辑器」展开**，
//!    里面是**全文**（不是省略号）；
//! 2. **双击**那一格 ⇒ **就地弹浮层**（dbx 的「膨胀」）；
//! 3. 底部面板的「**复制值**」⇒ 剪贴板里是全文；
//! 4. 「关闭」⇒ 面板收起。
//!
//! 用法（无桌面时用 xvfb-run）：
//!   xvfb-run -a cargo run --example db_value_smoke

#![allow(deprecated)] // 结果表沿用 TreeView/ListStore（与主程序一致）

use gtk::prelude::*;
use puttyplus::args::ConnOptions;
use puttyplus::backend::dbmeta::ColType;
use puttyplus::panel::dbgrid::GridData;
use puttyplus::panel::{SftpPanel, dbui};

/// ⓘ 占的宽度（跟网格里那个常量一致）。
const HINT_W: i32 = 18;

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

/// 找到窗口 id（xdotool 的 `mousemove --window` 要用）。
fn win_id(title: &str) -> String {
    let out = std::process::Command::new("xdotool")
        .args(["search", "--name", title])
        .output()
        .expect("xdotool 跑不起来");
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .next()
        .unwrap_or("")
        .trim()
        .to_string()
}

fn xdo(args: &[&str]) {
    let _ = std::process::Command::new("xdotool").args(args).status();
}

/// 在窗口里**真点**一个点（窗口坐标）。
fn click_at(winid: &str, x: f64, y: f64) {
    xdo(&[
        "mousemove",
        "--window",
        winid,
        &format!("{x:.0}"),
        &format!("{y:.0}"),
    ]);
    pump(120);
    xdo(&["click", "1"]);
    pump(300);
}

/// 在窗口里**真双击**一个点。
fn double_click_at(winid: &str, x: f64, y: f64) {
    xdo(&[
        "mousemove",
        "--window",
        winid,
        &format!("{x:.0}"),
        &format!("{y:.0}"),
    ]);
    pump(120);
    xdo(&["click", "--repeat", "2", "--delay", "120", "1"]);
    pump(400);
}

/// 在控件树里找一颗按钮（按文字 / 按提示）。
fn find_button(root: &gtk::Widget, label: Option<&str>, tip: Option<&str>) -> Option<gtk::Button> {
    let mut stack = vec![root.clone()];
    while let Some(w) = stack.pop() {
        if let Some(b) = w.downcast_ref::<gtk::Button>() {
            let l = b.label().map(|l| l.to_string()).unwrap_or_default();
            let t = b.tooltip_text().map(|t| t.to_string()).unwrap_or_default();
            // ⚠️ **没给的那一项不参与判定**（`None` = 不检查，不是「不匹配」）。
            let label_ok = label.map(|x| l == x).unwrap_or(true);
            let tip_ok = tip.map(|x| t == x).unwrap_or(true);
            if label_ok && tip_ok {
                return Some(b.clone());
            }
        }
        let mut child = w.first_child();
        while let Some(c) = child {
            stack.push(c.clone());
            child = c.next_sibling();
        }
    }
    None
}

/// 在控件树里找一个**页签容器**（阶段 231：面板里不许再有页签）。
fn find_notebook(root: &gtk::Widget) -> Option<gtk::Notebook> {
    let mut stack = vec![root.clone()];
    while let Some(w) = stack.pop() {
        if let Some(nb) = w.downcast_ref::<gtk::Notebook>() {
            return Some(nb.clone());
        }
        let mut child = w.first_child();
        while let Some(c) = child {
            stack.push(c.clone());
            child = c.next_sibling();
        }
    }
    None
}

/// 在控件树里找一段文字（阶段 231：面板里要看得见「Enter 应用 · Esc 取消」）。
fn find_label(root: &gtk::Widget, text: &str) -> Option<gtk::Label> {
    let mut stack = vec![root.clone()];
    while let Some(w) = stack.pop() {
        if let Some(l) = w.downcast_ref::<gtk::Label>() {
            if l.text() == text {
                return Some(l.clone());
            }
        }
        let mut child = w.first_child();
        while let Some(c) = child {
            stack.push(c.clone());
            child = c.next_sibling();
        }
    }
    None
}

/// 在控件树里找一个 TextView（浮层里那个可编辑的文本框）。
fn find_text_view(root: &gtk::Widget) -> Option<gtk::TextView> {
    let mut stack = vec![root.clone()];
    while let Some(w) = stack.pop() {
        if let Some(tv) = w.downcast_ref::<gtk::TextView>() {
            return Some(tv.clone());
        }
        let mut child = w.first_child();
        while let Some(c) = child {
            stack.push(c.clone());
            child = c.next_sibling();
        }
    }
    None
}

/// 横向**有没有可滚的内容**（阶段 235）。
///
/// 有 ⇒ 就会冒出横向滚动条；没有 ⇒ 折行把内容全装进宽度里了。
/// ⚠️ 判据是调整量 `upper - lower > page_size`（= 用户「拖到底还有一段」），
///   **不是**「滚动条控件在不在 / 可不可见」：GTK 关掉横向滚动条时不一定改
///   它的 `visible` 属性（只是不给它分配空间）⇒ 数控件会假红。
fn h_overflows(tv: &gtk::TextView) -> bool {
    use gtk::prelude::ScrollableExt as _;
    match tv.hadjustment() {
        Some(adj) => (adj.upper() - adj.lower()) > adj.page_size() + 1.0,
        None => false,
    }
}

fn main() {
    let app = gtk::Application::builder()
        .application_id("x.y.PpDbValue")
        .build();
    app.connect_activate(|app| {
        puttyplus::theme::apply(puttyplus::theme::Theme::Dark);

        // 别碰用户的真实配置
        let db_ini =
            std::env::temp_dir().join(format!("pp-dbvalue-smoke-{}.ini", std::process::id()));
        let _ = std::fs::remove_file(&db_ini);
        unsafe { std::env::set_var("PUTTYPLUS_DB_INI", &db_ini) };

        let panel = SftpPanel::new(&ConnOptions::default());
        // ⚠️ **阶段 222**：入口 on_open_db 改成「打开全局清单窗口」⇒ 这里要的
        //   是**工作台本身** ⇒ 直接 dbui::ensure 建它（不连库）。
        puttyplus::panel::dbui::ensure(&panel.st);
        puttyplus::panel::dbui::mount_for_test(&panel.st);
        assert!(panel.st.db_ui.borrow().is_some(), "数据库工作台没建起来");
        pump(500);

        // ---- 造一个含长文本列的结果页签 ----
        let idx = dbui::new_result_tab_now(&panel.st, "SELECT * FROM demo_users")
            .expect("应当能造出结果页签");
        pump(300);
        let grid = dbui::result_grid_now(&panel.st, idx).expect("应当能拿到网格");
        let long_text = "这是一段很长的文本。".repeat(20);
        grid.set_data(GridData {
            columns: vec!["id".into(), "doc".into()],
            types: vec![ColType::Int, ColType::Text],
            rows: vec![vec![Some("1".into()), Some(long_text.clone())]],
            pk: vec![0],
        });
        // ⚠️ **把 doc 列钉成 200px**（阶段 225）：列宽是按内容比例分的 ⇒
        //   窗口一宽，列就跟着变宽 ⇒ 长文本可能**放得下** ⇒ 就不算「截断」
        //   ⇒ ⓘ 不出现 ⇒ 冒烟变得不稳定（换个窗口大小就红）。钉死 ⇒ 每次一样。
        grid.set_user_width(1, 200);
        pump(700);

        // ---- 找窗口（真点要用）----
        let win = grid
            .view
            .root()
            .and_then(|w| w.downcast::<gtk::Window>().ok())
            .expect("网格应当在窗口里");
        // ⚠️ **窗口名必须用 ASCII**（阶段 233 修 CI 红灯）：
        //   xdotool 是按**窗口名**找窗口的，而 X11 的 `WM_NAME` 用的是
        //   **当前 locale 的编码** ⇒ CI 容器是 **C locale** ⇒ 中文标题
        //   **存不进去** ⇒ xdotool 搜不到 ⇒ 这两个冒烟在 CI 上必红
        //   （2026-12-13 实测：本地 `LC_ALL=C` 跑同样报「没找到窗口」）。
        //   ⇒ 这里给测试窗口起一个 **ASCII** 的名字，再按它搜。
        win.set_title(Some("pp-db-value-smoke"));
        pump(200);
        let winid = win_id("pp-db-value-smoke");
        assert!(!winid.is_empty(), "xdotool 没找到测试窗口");
        println!("窗口 id = {winid}");

        // ---- 长文本那一格的位置（控件坐标 → 窗口坐标）----
        // ⚠️ **第 2 个视图列才是 doc**（第 0 个是行号列）。
        let col = grid.view.columns()[2].clone();
        let path = gtk::TreePath::from_indices(&[0]);
        let area = grid.view.background_area(Some(&path), Some(&col));
        let (wx, wy) = grid.view.convert_bin_window_to_widget_coords(area.x(), area.y());
        let hint_x = wx as f64 + area.width() as f64 - (HINT_W as f64) / 2.0;
        let row_y = wy as f64 + area.height() as f64 / 2.0;
        let (tx, ty) = grid
            .view
            .translate_coordinates(&win, hint_x, row_y)
            .expect("换算坐标失败");
        println!("ⓘ 在窗口坐标 ({tx:.0}, {ty:.0})");

        // ---- ① 真点 ⓘ ⇒ 底部「值编辑器」展开，显示全文 ----
        click_at(&winid, tx, ty);
        let vpanel = dbui::result_value_panel_now(&panel.st, idx).expect("应当能拿到值编辑器面板");
        println!("底部面板展开着：{}", vpanel.is_shown());
        assert!(
            vpanel.is_shown(),
            "点了 ⓘ 底部的「值编辑器」没出来（长文本还是看不清）"
        );
        let shown = vpanel.editor_text();
        println!("面板里的值（前 30 字）：{}", &shown.chars().take(30).collect::<String>());
        assert_eq!(
            shown, long_text,
            "面板里显示的不是这一格的全文"
        );
        println!("ⓘ ⇒ 底部值编辑器 ✓");

        // ---- 阶段 230：**只读**页签的值编辑器**仍留灰块面** ----
        //
        // ⚠️ 「灰 = 只读、白 = 能改」⇒ 这个页签是**查询结果**（只读）⇒ 灰。
        assert!(
            !vpanel.editor_is_input_face(),
            "只读页签的值编辑器也换成白面了 ⇒ 「灰 = 只读」这条说不通了"
        );
        println!("只读的值编辑器仍是灰块面 ✓");

        // ---- ② 阶段 231：**面板里只剩「标题 + 编辑器」** ----
        //
        // ⚠️ **用户 2026-12-13 贴截图**：「不需要红框里这么多，只需要简单的编辑，
        //   同样，双击 text 或 json 类型单元格出来的那个控件也不要有这些东西，
        //   否则他们的行为与其他列的行为差得太远用户会疑惑」
        //   ⇒ 红框里 = 「单元格详情 / 值编辑器」两枚**页签** ＋ 底行**五颗按钮**
        //   （设为 NULL / 复制列名 / 复制 SQL 条件 / 复制值 / 应用到单元格）。
        // ⇒ 提交＝**Enter**、取消＝**Esc** ⇒ 与行内编辑同一套手感。
        let vroot = vpanel.root.upcast_ref::<gtk::Widget>();
        for gone in [
            "复制值",
            "应用到单元格",
            "设为 NULL",
            "复制 SQL 条件",
            "复制列名",
        ] {
            assert!(
                find_button(vroot, Some(gone), None).is_none(),
                "底部面板里还有「{gone}」按钮 —— 阶段 231：面板只留「标题 + 编辑器」"
            );
        }
        assert!(
            find_notebook(vroot).is_none(),
            "底部面板里还有**页签**（单元格详情 / 值编辑器）—— 阶段 231：只剩编辑器"
        );
        assert!(
            find_label(vroot, "Enter 应用 · Esc 取消").is_some(),
            "面板里没有「Enter 应用 · Esc 取消」的提示 ⇒ 用户不知道怎么办"
        );
        println!("底部面板只剩「标题 + 编辑器」✓");

        // ---- ③ 真双击那一格 ⇒ 就地弹浮层 ----
        let (bx, by) = grid
            .view
            .translate_coordinates(&win, wx as f64 + 20.0, row_y)
            .expect("换算坐标失败");
        double_click_at(&winid, bx, by);
        let expanded = dbui::result_expand_visible_now(&panel.st, idx);
        println!("就地展开的浮层开着：{expanded}");
        assert!(
            expanded,
            "双击长文本格没有就地展开（dbx 是那一格原地膨胀）"
        );
        println!("双击就地膨胀 ✓");
        // ---- ④ 「关闭」⇒ 面板收起 ----
        //
        // ⚠️ **先按 Esc 把浮层关掉**：弹层抓着输入 ⇒ 它在的时候
        //   底部的按钮点不到。
        xdo(&["key", "Escape"]);
        pump(300);
        let btn_close = find_button(vpanel.root.upcast_ref::<gtk::Widget>(), None, Some("关闭"))
            .expect("底部面板里该有关闭按钮");
        let (ex, ey) = btn_close
            .translate_coordinates(&win, 8.0, 8.0)
            .expect("换算按钮坐标失败");
        click_at(&winid, ex, ey);
        assert!(
            !vpanel.is_shown(),
            "点了关闭，底部面板没收起来"
        );
        println!("关闭 ✓");

        // ---- ⑤ 阶段 225：**不到 60 个字、但被列宽截断**的格子也要有 ⓘ ----
        //
        // ⚠️ **这才是用户 2026-12-12 报的那个现象**：他那格只有 28 个字，
        //   小于阶段 224 的 60 字阈值 ⇒ 阶段 224 压根没给那一列挂 ⓘ ⇒
        //   格子里没有 ⓘ ⇒ 他说「似乎没作用」。
        //   ⇒ 判据必须是「**被列宽截断了**」，跟字数多少无关。
        let mid_text = "长文本示例".repeat(6); // 36 个字（< 阶段 224 的 60）
        assert!(
            mid_text.chars().count() < 60,
            "这个用例必须比阶段 224 的 60 字阈值短，否则测不出新判据"
        );
        grid.set_data(GridData {
            columns: vec!["id".into(), "doc".into()],
            types: vec![ColType::Int, ColType::Text],
            rows: vec![vec![Some("1".into()), Some(mid_text.clone())]],
            pk: vec![0],
        });
        // ⚠️ **换结果集 ⇒ 用户拖过的列宽被清掉** ⇒ 得重新钉。
        grid.set_user_width(1, 200);
        pump(700);

        // ---- ⑤-1 数字列（id）**不该有 ⓘ** ⇒ 点它右侧什么也不该发生 ----
        let id_col = grid.view.columns()[1].clone();
        let id_area = grid.view.background_area(Some(&path), Some(&id_col));
        let (ix, iy) = grid
            .view
            .convert_bin_window_to_widget_coords(id_area.x(), id_area.y());
        let (itx, ity) = grid
            .view
            .translate_coordinates(
                &win,
                ix as f64 + id_area.width() as f64 - 5.0,
                iy as f64 + id_area.height() as f64 / 2.0,
            )
            .expect("换算坐标失败");
        click_at(&winid, itx, ity);
        assert!(
            !vpanel.is_shown(),
            "数字列本来没有 ⓘ，点它右侧却把底部「值编辑器」弹出来了"
        );
        println!("数字列没有 ⓘ ✓");

        // ---- ⑤-2 这一格虽然不到 60 个字，但**被列宽截断了** ⇒ 有 ⓘ ----
        let col2 = grid.view.columns()[2].clone();
        let area2 = grid.view.background_area(Some(&path), Some(&col2));
        let (wx2, wy2) = grid
            .view
            .convert_bin_window_to_widget_coords(area2.x(), area2.y());
        let hint_x2 = wx2 as f64 + area2.width() as f64 - (HINT_W as f64) / 2.0;
        let row_y2 = wy2 as f64 + area2.height() as f64 / 2.0;
        let (tx2, ty2) = grid
            .view
            .translate_coordinates(&win, hint_x2, row_y2)
            .expect("换算坐标失败");
        println!("ⓘ 在窗口坐标 ({tx2:.0}, {ty2:.0})");
        click_at(&winid, tx2, ty2);
        assert!(
            vpanel.is_shown(),
            "不到 60 个字但被列宽截断的格子，点 ⓘ 底部的「值编辑器」没出来"
        );
        assert_eq!(
            vpanel.editor_text(),
            mid_text,
            "面板里显示的不是这一格的全文"
        );
        println!("短字数的截断格也有 ⓘ ✓");

        // ---- ⑤-3 双击这一格 ⇒ 就地弹浮层 ----
        let (bx2, by2) = grid
            .view
            .translate_coordinates(&win, wx2 as f64 + 20.0, row_y2)
            .expect("换算坐标失败");
        double_click_at(&winid, bx2, by2);
        assert!(
            dbui::result_expand_visible_now(&panel.st, idx),
            "双击不到 60 个字但被截断的格子，没有就地展开"
        );
        println!("短字数的截断格双击也展开 ✓");
        xdo(&["key", "Escape"]);
        pump(300);

        // ---- ⑥ 阶段 226：**打开表就能改**（不用先点「进入编辑模式」）----
        //
        // ⚠️ **用户 2026-12-12**：「目前默认打开数据库是只读的，必须点击编辑
        //   按钮才能编辑，我觉得这是多余的，因为编辑之后必须提交才会生效，
        //   所以只读模式没必要存在。」
        // ⇒ **表浏览页签**（不是查询结果）⇒ 网格**直接就是可编辑的**。
        dbui::fake_connected_now(&panel.st);
        let tidx = dbui::open_table_now(&panel.st, "public", "demo_users")
            .expect("应当能打开表浏览页签");
        pump(400);
        let tgrid = dbui::result_grid_now(&panel.st, tidx).expect("应当能拿到表浏览页签的网格");
        assert!(
            tgrid.is_editable(),
            "表浏览页签**还不是可编辑的** —— 打开表就能改（不用点「进入编辑模式」）"
        );
        println!("打开表即可编辑 ✓");

        // ---- ⑥-2 双击被截断的格 ⇒ 弹**可编辑**浮层 ⇒ 就地改 ⇒ 回写待保存 ----
        let mid2 = "长文本示例".repeat(6);
        tgrid.set_data(GridData {
            columns: vec!["id".into(), "doc".into()],
            types: vec![ColType::Int, ColType::Text],
            rows: vec![vec![Some("1".into()), Some(mid2.clone())]],
            pk: vec![0],
        });
        tgrid.set_user_width(1, 200);
        pump(700);
        let tcol = tgrid.view.columns()[2].clone();
        let tpath = gtk::TreePath::from_indices(&[0]);
        let tarea = tgrid.view.background_area(Some(&tpath), Some(&tcol));
        let (twx, twy) = tgrid
            .view
            .convert_bin_window_to_widget_coords(tarea.x(), tarea.y());
        let (tbx, tby) = tgrid
            .view
            .translate_coordinates(&win, twx as f64 + 20.0, twy as f64 + tarea.height() as f64 / 2.0)
            .expect("换算坐标失败");
        double_click_at(&winid, tbx, tby);
        assert!(
            dbui::result_expand_visible_now(&panel.st, tidx),
            "表浏览页签里双击被截断的格，没有弹出就地浮层"
        );

        // ---- ⑥-3 **编辑区不许再是「大盒子」**（阶段 227）----
        //
        // ⚠️ **用户 2026-12-13**：「双击 text 区域弹出的编辑区域有点太重了吧，
        //   参考下 dbx」⇒ dbx 是「**那一格原地膨胀**」⇒ 咱们也别弹一张卡片。
        // ⇒ **宽度贴着那一格**（这一列被钉成 200px ⇒ 上限约 320 + 边距）、
        //   **高度按内容的行数**走（最多 6 行）。
        // ⚠️ 旧版是**写死 520×240** ⇒ 下面两条断言都会红（反向验证）。
        let (ow, oh) = dbui::result_expand_size_now(&panel.st, tidx)
            .expect("应当能问出编辑区的尺寸");
        println!("编辑区尺寸：{ow}×{oh}");
        assert!(
            ow <= 200 + 160,
            "编辑区宽度 {ow}px 太宽了 —— 阶段 227：宽度要贴着那一格（格宽 200 ⇒ 上限约 360）"
        );
        assert!(
            oh <= 180,
            "编辑区高度 {oh}px 还是个大盒子 —— 阶段 227：高度按内容的行数走（最多 6 行）"
        );
        // 留一张「编辑区开着」的截图（看样子用；CI 里也能翻到）
        let _ = std::fs::remove_file("/tmp/db_value_overlay.png");
        let _ = std::process::Command::new("/usr/bin/scrot")
            .arg("-o")
            .arg("/tmp/db_value_overlay.png")
            .status();
        // 浮层里的文本框要能改 ⇒ 找它、点它、打字
        let tv = find_text_view(&tgrid.view.upcast_ref::<gtk::Widget>())
            .expect("浮层里该有一个可编辑的文本框");
        assert!(
            tv.is_editable(),
            "浮层里的文本框是**只读**的 —— 阶段 226 要「就地改」"
        );
        let (tvx, tvy) = tv
            .translate_coordinates(&win, 20.0, 10.0)
            .expect("换算文本框坐标失败");
        click_at(&winid, tvx, tvy);
        xdo(&["key", "ctrl+a"]);
        xdo(&["type", "changed"]);
        pump(300);
        // ⚠️ **阶段 231：浮层里没有按钮了** ⇒ 提交＝**回车**（与行内编辑同构）。
        assert!(
            find_button(tgrid.view.upcast_ref::<gtk::Widget>(), Some("应用到单元格"), None).is_none(),
            "浮层里还有「应用到单元格」按钮 —— 阶段 231：浮层只留编辑器"
        );
        xdo(&["key", "Return"]);
        pump(600);
        assert!(
            !dbui::result_expand_visible_now(&panel.st, tidx),
            "回车提交后浮层没收起来"
        );
        let (_ins, _del, cells) = dbui::grid_pending(&panel.st, tidx);
        assert_eq!(cells, 1, "浮层里改完按回车没回写进待保存改动：{cells}");
        println!("浮层里就地改 + 回车提交 + 回写待保存 ✓");

        // ---- ⑥-3b 阶段 235：**长串要折行，不许出横向滚动条** ----
        //
        // ⚠️ **用户 2026-12-14**：「行太长的话会有横向的滚动条，去掉这个横向
        //   滚动条就行了，然后要自动换行」。
        // ⚠️ **病根**：折行模式是 `Word` ⇒ 只在词/空格处折 ⇒ 一行里**没有空格
        //   的长串**（JSON 的长字符串、URL、base64…）折不动 ⇒ 只能横向滚。
        //   ⇒ 用**一个不带空格的长串**当内容，正好咬住这个 bug。
        let long_token = "0123456789".repeat(40); // 400 个字符、一个空格都没有
        tgrid.set_data(GridData {
            columns: vec!["id".into(), "doc".into()],
            types: vec![ColType::Int, ColType::Text],
            rows: vec![vec![Some("1".into()), Some(long_token.clone())]],
            pk: vec![0],
        });
        tgrid.set_user_width(1, 200);
        pump(700);
        let tcol3 = tgrid.view.columns()[2].clone();
        let tarea3 = tgrid.view.background_area(Some(&tpath), Some(&tcol3));
        let (twx3, twy3) = tgrid
            .view
            .convert_bin_window_to_widget_coords(tarea3.x(), tarea3.y());
        let (tbx3, tby3) = tgrid
            .view
            .translate_coordinates(
                &win,
                twx3 as f64 + 20.0,
                twy3 as f64 + tarea3.height() as f64 / 2.0,
            )
            .expect("换算坐标失败");
        double_click_at(&winid, tbx3, tby3);
        assert!(
            dbui::result_expand_visible_now(&panel.st, tidx),
            "长串那一格双击没弹出编辑区"
        );
        let tv3 = find_text_view(&tgrid.view.upcast_ref::<gtk::Widget>())
            .expect("浮层里该有一个编辑框");
        assert!(
            !h_overflows(&tv3),
            "长串折不动 ⇒ 横向还有可滚的内容 ⇒ 必定冒出横向滚动条 —— 用户：「去掉这个横向滚动条」"
        );
        // **折行真发生了**：400 个字符折进 300px 宽的框里，行数远不止 1 行
        //   ⇒ 弹层高度必须明显超过「一行」（否则就是没折、被裁掉了）。
        let (_, oh3) = dbui::result_expand_size_now(&panel.st, tidx)
            .expect("应当能问出编辑区的尺寸");
        assert!(
            oh3 >= 60,
            "长串没被折成多行（编辑区只有 {oh3}px 高 ≈ 一行）—— 用户：「要自动换行」"
        );
        println!("长串自动换行、没有横向滚动条 ✓（编辑区高 {oh3}px）");
        xdo(&["key", "Escape"]);
        pump(300);

        // ---- ⑥-4 阶段 231：**底部值编辑器也是回车提交**（同一套手感）----
        //
        // ⚠️ **用户 2026-12-13**：「只需要简单的编辑……否则他们的行为与其他列的
        //   行为差得太远」⇒ 底部面板与双击浮层**必须一样**：
        //   **Enter 提交 / Esc 取消**，没有别的按钮。
        //
        // ---- 先把数据换回**长文本**（短了就不截断 ⇒ ⓘ 没了）----
        tgrid.set_data(GridData {
            columns: vec!["id".into(), "doc".into()],
            types: vec![ColType::Int, ColType::Text],
            rows: vec![vec![Some("1".into()), Some(mid2.clone())]],
            pk: vec![0],
        });
        tgrid.set_user_width(1, 200);
        pump(700);
        // 点 ⓘ ⇒ 底部面板出来
        let tcol2 = tgrid.view.columns()[2].clone();
        let tarea2 = tgrid.view.background_area(Some(&tpath), Some(&tcol2));
        let (twx2, twy2) = tgrid
            .view
            .convert_bin_window_to_widget_coords(tarea2.x(), tarea2.y());
        let (hint_x3, hint_y3) = tgrid
            .view
            .translate_coordinates(
                &win,
                twx2 as f64 + tarea2.width() as f64 - 9.0,
                twy2 as f64 + tarea2.height() as f64 / 2.0,
            )
            .expect("换算坐标失败");
        click_at(&winid, hint_x3, hint_y3);
        pump(700);
        let tpanel = dbui::result_value_panel_now(&panel.st, tidx).expect("应当能拿到值编辑器");
        assert!(tpanel.is_shown(), "点了 ⓘ 底部的「值编辑器」没出来");
        // 点进底部面板的编辑区 ⇒ 打字 ⇒ 回车提交
        let ptv = find_text_view(tpanel.root.upcast_ref::<gtk::Widget>())
            .expect("底部面板里该有一个编辑框");
        // ⚠️ **阶段 235**：底部值编辑器跟双击浮层是同一类毛病 —— 长串不许横向滚。
        assert!(
            !h_overflows(&ptv),
            "底部值编辑器横向还有可滚的内容 ⇒ 长串没折住（阶段 235）"
        );
        let (ptx, pty) = ptv
            .translate_coordinates(&win, 20.0, 10.0)
            .expect("换算编辑框坐标失败");
        click_at(&winid, ptx, pty);
        xdo(&["key", "ctrl+a"]);
        xdo(&["type", "panel-edited"]);
        pump(300);
        xdo(&["key", "Return"]);
        pump(600);
        let edits = tgrid.pending_edits();
        let vals: Vec<&String> = edits.values().flat_map(|m| m.values()).collect();
        println!("底部面板回车提交后的改动：{vals:?}");
        assert!(
            vals.iter().any(|v| v.as_str() == "panel-edited"),
            "底部面板里改完按回车，没回写进待保存改动：{vals:?}"
        );
        println!("底部值编辑器回车提交 ✓");

        // ---- ⑦ 阶段 232：**JSON —— 显示时美化、保存时压成一行** ----
        //
        // ⚠️ **用户 2026-12-13**：「我希望这个编辑器进行编辑显示的时候能格式化 json,
        //   保存的时候能去掉多余的空白……方便编辑但又不改变原来的格式」
        // ⇒ 显示：多行缩进；保存：一行压缩；**键序 / 数值 / 转义原样**。
        let json_ok = r#"{"name":"张三","tags":["a","b"],"n":1,"extra":"这里还有一些字"}"#;
        let json_bad = r#"{"name":"张三","tags":["a","b"],"broken":"这里也有一些字"#;
        tgrid.set_data(GridData {
            columns: vec!["id".into(), "doc".into()],
            types: vec![ColType::Int, ColType::Text],
            rows: vec![
                vec![Some("1".into()), Some(json_ok.to_string())],
                vec![Some("2".into()), Some(json_bad.to_string())],
            ],
            pk: vec![0],
        });
        tgrid.set_user_width(1, 200);
        pump(700);

        // ---- ⑦-1 点第 0 行的 ⓘ ⇒ 面板里是**美化后**的 JSON ----
        let jcol = tgrid.view.columns()[2].clone();
        let jpath0 = gtk::TreePath::from_indices(&[0]);
        let jarea0 = tgrid.view.background_area(Some(&jpath0), Some(&jcol));
        let (jx0, jy0) = tgrid
            .view
            .convert_bin_window_to_widget_coords(jarea0.x(), jarea0.y());
        let (jhx0, jhy0) = tgrid
            .view
            .translate_coordinates(
                &win,
                jx0 as f64 + jarea0.width() as f64 - 9.0,
                jy0 as f64 + jarea0.height() as f64 / 2.0,
            )
            .expect("换算坐标失败");
        click_at(&winid, jhx0, jhy0);
        pump(700);
        let jpanel = dbui::result_value_panel_now(&panel.st, tidx).expect("应当能拿到值编辑器");
        assert!(jpanel.is_shown(), "点了 ⓘ 底部的「值编辑器」没出来");
        let shown = jpanel.editor_text();
        println!("JSON 显示（前 80 字）：\n{}", shown.chars().take(80).collect::<String>());
        assert!(
            shown.contains('\n'),
            "JSON 没有被美化（显示时应当是多行缩进）：{shown:?}"
        );
        assert!(
            shown.contains("\"name\": \"张三\""),
            "JSON 美化后的样子不对（键与值之间应当有一个空格）：{shown:?}"
        );
        println!("JSON 显示时美化 ✓");

        // ---- ⑦-2 面板里按回车 ⇒ 存的是**压缩版**（一行）----
        let jtv = find_text_view(jpanel.root.upcast_ref::<gtk::Widget>())
            .expect("底部面板里该有一个编辑框");
        let (jtx, jty) = jtv
            .translate_coordinates(&win, 20.0, 10.0)
            .expect("换算编辑框坐标失败");
        click_at(&winid, jtx, jty);
        xdo(&["key", "Return"]);
        pump(600);
        let edits = tgrid.pending_edits();
        let v0 = edits.get(&0).and_then(|m| m.get(&1)).cloned().unwrap_or_default();
        println!("JSON 存回去的值：{v0}");
        assert_eq!(v0, json_ok, "JSON 存回去的不是压缩版（应当是一行且内容不变）");
        println!("JSON 保存时压成一行 ✓");

        // ---- ⑦-3 坏 JSON ⇒ **原样显示**（不被美化、也不丢内容）----
        let jpath1 = gtk::TreePath::from_indices(&[1]);
        let jarea1 = tgrid.view.background_area(Some(&jpath1), Some(&jcol));
        let (jx1, jy1) = tgrid
            .view
            .convert_bin_window_to_widget_coords(jarea1.x(), jarea1.y());
        let (jhx1, jhy1) = tgrid
            .view
            .translate_coordinates(
                &win,
                jx1 as f64 + jarea1.width() as f64 - 9.0,
                jy1 as f64 + jarea1.height() as f64 / 2.0,
            )
            .expect("换算坐标失败");
        click_at(&winid, jhx1, jhy1);
        pump(700);
        let bad_shown = jpanel.editor_text();
        println!("坏 JSON 显示：{bad_shown:?}");
        assert_eq!(bad_shown, json_bad, "坏 JSON 被改动了（应当原样显示）");
        println!("坏 JSON 原样显示 ✓");

        // ---- ⑦-4 坏 JSON 回车 ⇒ **原样保存**（不阻断）----
        let jtv2 = find_text_view(jpanel.root.upcast_ref::<gtk::Widget>())
            .expect("底部面板里该有一个编辑框");
        let (jtx2, jty2) = jtv2
            .translate_coordinates(&win, 20.0, 10.0)
            .expect("换算编辑框坐标失败");
        click_at(&winid, jtx2, jty2);
        xdo(&["key", "Return"]);
        pump(600);
        let edits2 = tgrid.pending_edits();
        let v1 = edits2.get(&1).and_then(|m| m.get(&1)).cloned().unwrap_or_default();
        println!("坏 JSON 存回去的值：{v1:?}");
        assert_eq!(v1, json_bad, "坏 JSON 存回去的不是原样：{v1:?}");
        println!("坏 JSON 原样保存 ✓");
        // ---- 截图 ----
        let _ = std::fs::remove_file("/tmp/db_value.png");
        let st = std::process::Command::new("/usr/bin/scrot")
            .arg("-o")
            .arg("/tmp/db_value.png")
            .status();
        println!("截图 /tmp/db_value.png：{st:?}");

        let _ = std::fs::remove_file(&db_ini);
        println!("db_value_smoke: OK");
        app.quit();
    });
    app.run_with_args::<&str>(&[]);
}