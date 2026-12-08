//! 冒烟（阶段 220）：**从模态对话框里打开的代理管理器必须能点**。
//!
//! **用户 2026-12-09 报的 bug**：「编辑连接」里的「管理代理…」弹出来的窗口，
//! **它上面的按钮点不动**，反倒是「编辑连接」自己的按钮还能点。
//!
//! **根因（GTK4 实测）**：模态对话框会**抓走输入**（grab）⇒ 模态框开着的时候，
//! 后开的**非模态**窗口显示得出来，却**收不到任何点击**。
//! 四种形态实测（探针：模态框 ＋ 子窗口，xdotool 真点子窗口里的按钮）：
//! 非模态＋挂主窗口 ⇒ ❌ 收不到；模态＋挂模态父窗口 ⇒ ✅ 收得到。
//!
//! ⚠️ **这个冒烟必须用 xdotool 真点**：bug 出在**事件投递**那一层（grab），
//!    `emit_clicked()` 那种「程序内部直接触发」**测不到** ⇒ 一律真鼠标事件。
//!
//! 走**真路径**：连接编辑对话框（模态）→「管理代理…」→「新建…」⇒
//! 「新建代理」对话框必须真的出现。
//!
//! 另外三条断言（把「**最后打开的窗口是模态的**」这条规矩钉死）：
//! ① 代理管理器打开时**是模态的**、且挂在「编辑连接」下面；
//! ② 代理管理器开着时，「编辑连接」的按钮**点不动**（被 grab 挡住）；
//! ③ 代理管理器关掉后，「编辑连接」的按钮**又点得动了**（grab 交还）。
//!
//! 用法（无桌面时用 xvfb-run）：
//!   xvfb-run -a cargo run --example proxy_modal_smoke

use gtk::prelude::*;

const MGR_TITLE: &str = "代理 — PuTTYPlus";
const EDIT_TITLE: &str = "编辑连接";
const NEW_DLG_TITLE: &str = "新建代理";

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

fn win(title: &str) -> Option<gtk::Window> {
    for w in gtk::Window::list_toplevels() {
        let Some(w) = w.downcast::<gtk::Window>().ok() else { continue };
        if w.title().as_deref() == Some(title) {
            return Some(w);
        }
    }
    None
}

/// 按标签找按钮。
///
/// ⚠️ **优先找"看得见"的**：对话框里的控件不止一层（Notebook 的其它页也在
///    树里）⇒ 不看可见性就可能找到**别的页**上的同名按钮。
fn find_button(root: &gtk::Widget, label: &str) -> Option<gtk::Button> {
    let mut ws = Vec::new();
    widgets(root, &mut ws);
    let mut fallback = None;
    for w in &ws {
        let Some(b) = w.downcast_ref::<gtk::Button>() else { continue };
        if b.label().as_deref() != Some(label) {
            continue;
        }
        if b.is_visible() {
            return Some(b.clone());
        }
        fallback.get_or_insert(b.clone());
    }
    fallback
}

/// 控件中心在**屏幕**上的坐标（翻译到 root widget = 屏幕坐标系）。
///
/// ⚠️ `translate_coordinates` 在 GTK 4.12 起被标记为废弃（它跨 toplevel
///    时语义有坑），但**对 root widget 仍然准**（探针实测过）⇒ 这里继续用，
///    只是把废弃警告按掉。
#[allow(deprecated)]
fn screen_center(w: &impl IsA<gtk::Widget>) -> Option<(i32, i32)> {
    let widget = w.as_ref();
    let root = widget.root()?;
    let (x, y) = widget.translate_coordinates(&root, 0.0, 0.0)?;
    let ww = widget.width() as f64;
    let hh = widget.height() as f64;
    Some((
        (x + ww / 2.0).round() as i32,
        (y + hh / 2.0).round() as i32,
    ))
}

/// 把控件**滚进可视区**（它在 ScrolledWindow 里，可能被滚到看不见的地方）。
#[allow(deprecated)]
fn ensure_visible(btn: &gtk::Button) {
    let mut p = btn.parent();
    while let Some(w) = p {
        if let Some(sw) = w.downcast_ref::<gtk::ScrolledWindow>() {
            {
                let adj = sw.vadjustment();
                // ⚠️ 拿的是**当前视图里**的 y ⇒ 要往回滚多少得**增量**算
                let (_, view_y) = btn.translate_coordinates(sw, 0.0, 0.0).unwrap_or((0.0, 0.0));
                let h = btn.height() as f64;
                let page = adj.page_size();
                if view_y < 0.0 || view_y + h > page {
                    let delta = view_y - page / 2.0 + h / 2.0;
                    let max_v = (adj.upper() - page).max(0.0);
                    adj.set_value((adj.value() + delta).clamp(0.0, max_v));
                }
            }
            break;
        }
        p = w.parent();
    }
}

/// **真鼠标点击**（XTEST ⇒ 跟真人点一样 ⇒ 才测得到 grab）。
fn real_click(w: &impl IsA<gtk::Widget>) -> bool {
    let Some((x, y)) = screen_center(w) else { return false };
    let _ = std::process::Command::new("xdotool")
        .args(["mousemove", &x.to_string(), &y.to_string(), "click", "1"])
        .status();
    pump(500);
    true
}

fn fail(msg: &str) -> ! {
    eprintln!("[代理模态冒烟] 失败：{msg}");
    std::process::exit(1);
}

fn main() {
    gtk::init().expect("gtk init");
    // ⚠️ **必须有 xdotool**：这个冒烟靠真鼠标事件才测得到 grab
    let has_xdo = std::process::Command::new("xdotool")
        .arg("version")
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if !has_xdo {
        eprintln!("[代理模态冒烟] 失败：没有 xdotool ⇒ 没法真点（CI 的容器必须装它）");
        std::process::exit(1);
    }

    // ---- 临时 ini：放一条连接（走真路径：侧栏「编辑…」那个对话框）----
    let ini = std::env::temp_dir().join(format!("pp_proxy_modal_{}.ini", std::process::id()));
    let _ = std::fs::remove_file(&ini);
    std::fs::write(&ini, "[c1]\nname=测试连接\nhost=10.0.0.1\nport=22\nuser=u\n").unwrap();
    unsafe { std::env::set_var("PUTTYPLUS_CONN_INI", &ini) };

    let main_win = gtk::Window::new();
    main_win.set_title(Some("冒烟主窗口"));
    main_win.set_default_size(320, 220);
    puttyplus::windows::set_parent(main_win.clone());
    main_win.present();
    pump(600);

    let entry = puttyplus::connmgr::load_all()
        .into_iter()
        .next()
        .unwrap_or_else(|| fail("没从临时 ini 里读到测试连接"));
    puttyplus::connmgr::ui_edit_connection(Some(&main_win), entry, || {});
    pump(1000);

    let edit = win(EDIT_TITLE).unwrap_or_else(|| fail("「编辑连接」对话框没出现"));
    println!("[1/9] 「编辑连接」对话框已打开 ✔");

    // ---- 点「管理代理…」⇒ 代理管理器必须出现 ----
    let b_mgr = find_button(edit.upcast_ref::<gtk::Widget>(), "管理代理…")
        .unwrap_or_else(|| fail("「编辑连接」里找不到「管理代理…」按钮"));
    ensure_visible(&b_mgr);
    pump(500);
    if !real_click(&b_mgr) {
        fail("算不出「管理代理…」的屏幕坐标");
    }
    pump(900);
    let mgr = win(MGR_TITLE).unwrap_or_else(|| fail("代理管理器窗口没出现"));
    println!("[2/9] 点「管理代理…」⇒ 代理管理器出现了 ✔");

    // ---- 它必须**是模态的**、且挂在「编辑连接」下面 ----
    if !mgr.is_modal() {
        fail("代理管理器不是模态的 ⇒ 它会被「编辑连接」的 grab 挡住（用户 2026-12-09 报的 bug）");
    }
    match mgr.transient_for() {
        Some(t) if t == edit => {}
        _ => fail("代理管理器没挂在「编辑连接」对话框下面"),
    }
    println!("[3/9] 代理管理器是模态的 ＋ 挂在「编辑连接」下面 ✔");

    // ---- 点管理器里的「新建…」⇒ 「新建代理」必须真的出现 ----
    let b_new = find_button(mgr.upcast_ref::<gtk::Widget>(), "新建…")
        .unwrap_or_else(|| fail("代理管理器里找不到「新建…」按钮"));
    if !real_click(&b_new) {
        fail("算不出「新建…」的屏幕坐标");
    }
    pump(900);
    let new_dlg = win(NEW_DLG_TITLE).unwrap_or_else(|| {
        fail("「新建代理」对话框没出现 ⇒ 代理管理器**没收到点击**（grab 挡住了它）")
    });
    println!("[4/9] 点「新建…」⇒ 「新建代理」真的出现了 ✔（管理器收得到点击了）");

    // ---- 子对话框也要能点：「取消」把它关掉 ----
    let b_cancel_new = find_button(new_dlg.upcast_ref::<gtk::Widget>(), "取消")
        .unwrap_or_else(|| fail("「新建代理」里找不到「取消」按钮"));
    real_click(&b_cancel_new);
    pump(800);
    if win(NEW_DLG_TITLE).is_some() {
        fail("点了「取消」但「新建代理」没关 ⇒ 子对话框也收不到输入");
    }
    println!("[5/9] 「新建代理」的「取消」点得动（子对话框也能收到输入）✔");

    // ---- 管理器开着时，「编辑连接」的点不动（最后打开的才是模态的）----
    let b_cancel_edit = find_button(edit.upcast_ref::<gtk::Widget>(), "取消")
        .unwrap_or_else(|| fail("「编辑连接」里找不到「取消」按钮"));
    real_click(&b_cancel_edit);
    pump(800);
    if win(EDIT_TITLE).is_none() {
        fail("代理管理器开着时「编辑连接」竟然能点 ⇒ 管理器没抓住输入（模态没生效）");
    }
    println!("[6/9] 管理器开着时「编辑连接」点不动（最后打开的窗口才是模态的）✔");

    // ---- 关掉管理器 ⇒「编辑连接」又能点（grab 交还）----
    mgr.close();
    pump(800);
    real_click(&b_cancel_edit);
    pump(800);
    if win(EDIT_TITLE).is_some() {
        fail("代理管理器关掉后「编辑连接」还是点不动 ⇒ grab 没交还（程序像卡住）");
    }
    println!("[7/9] 关掉代理管理器 ⇒「编辑连接」又能点了 ✔");

    /* ---- ⑧ 从顶栏打开 ⇒ 仍是**非模态**工具窗（不能一律改成模态） ---- */
    puttyplus::proxyui::open(Some(&main_win));
    pump(700);
    let mgr2 = win(MGR_TITLE).unwrap_or_else(|| fail("代理管理器窗口没出现"));
    if mgr2.is_modal() {
        fail("从顶栏「工具 → 代理…」打开的代理管理器不该是模态的（工具窗就该非模态）");
    }
    println!("[8/9] 从顶栏打开 ⇒ 代理管理器仍是**非模态**工具窗 ✔");

    /* ---- ⑨ **已经开着**时点「管理代理…」⇒ 要能**就地升级成模态** ---- */
    // ⚠️ `open_or_focus` 只会**聚焦**已开着的窗口（不重建）⇒ 升级逻辑
    //    必须在 `open()` 里另做一份，否则这个窗口仍然被 grab 挡住。
    let entry2 = puttyplus::connmgr::load_all()
        .into_iter()
        .next()
        .unwrap_or_else(|| fail("没读到第二条测试连接"));
    puttyplus::connmgr::ui_edit_connection(Some(&main_win), entry2, || {});
    pump(1000);
    let edit2 = win(EDIT_TITLE).unwrap_or_else(|| fail("第二个「编辑连接」对话框没出现"));
    let b_mgr2 = find_button(edit2.upcast_ref::<gtk::Widget>(), "管理代理…")
        .unwrap_or_else(|| fail("第二个「编辑连接」里找不到「管理代理…」按钮"));
    ensure_visible(&b_mgr2);
    pump(500);
    if !real_click(&b_mgr2) {
        fail("算不出「管理代理…」的屏幕坐标");
    }
    pump(900);
    let mgr2b = win(MGR_TITLE).unwrap_or_else(|| fail("代理管理器不见了"));
    if !mgr2b.is_modal() {
        fail("已经开着时点「管理代理…」⇒ 那个窗口没被升级成模态 ⇒ 它仍然点不动");
    }
    // 升级之后它也得能点：真点「新建…」⇒「新建代理」要出现
    let b_new2 = find_button(mgr2b.upcast_ref::<gtk::Widget>(), "新建…")
        .unwrap_or_else(|| fail("代理管理器里找不到「新建…」按钮"));
    real_click(&b_new2);
    pump(900);
    if win(NEW_DLG_TITLE).is_none() {
        fail("升级成模态后仍然点不动 ⇒「新建代理」没出现");
    }
    println!("[9/9] 已经开着时点「管理代理…」⇒ 就地升级成模态 ＋ 点得动 ✔");

    println!("[代理模态冒烟] 全部通过");
    std::process::exit(0);
}
