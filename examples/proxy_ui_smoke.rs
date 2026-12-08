//! 代理清单管理器的**全按钮**冒烟（阶段 219）。
//!
//! ⚠️ **为什么是「全按钮」**：阶段 219 的头几版单测全绿，程序里却有两个
//! **一眼就能看出来**的毛病（点「新建…」没反应、点「保存」不生效）——
//! 因为**单测根本不进 GUI**。⇒ 这一条冒烟**把每个按钮都点一遍**并断言
//! **看得见的结果**：
//!
//! ① 新建：主机留空 → 保存 ⇒ 弹提示且**窗口不关**；填好 → **取消** ⇒ 什么都没存；
//! ② 新建：填好 → **保存** ⇒ 清单多一条；
//! ③ 修改：选中 → **改名** → 保存 ⇒ 名字变了 ＋ **连接里的引用跟着改**；
//!    选中 → 只改主机 → 保存 ⇒ 内容真的变了；
//! ④ 删除：确认框**先说影响面** ⇒ 确认 ⇒ 清单少一条 ＋ **引用被清掉**；
//! ⑤ **列表空**时点「修改…」「删除…」⇒ 都有提示；
//! ⑥ 全程：**别的老连接不许被弄丢**。
//!
//! ⚠️ GTK4 的 `ListBox` **加完行会自动选中第一行** ⇒ 「没选中」这个状态
//!    只在**列表为空**时出现 ⇒ 提示分支就放在空列表时测。

use gtk::prelude::*;

const MGR_TITLE: &str = "代理 — PuTTYPlus";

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

fn fail(msg: &str) -> ! {
    eprintln!("[代理清单冒烟] 失败：{msg}");
    std::process::exit(1);
}

fn click_button(root: &gtk::Widget, label: &str) -> bool {
    let mut ws = Vec::new();
    widgets(root, &mut ws);
    for w in &ws {
        if let Some(b) = w.downcast_ref::<gtk::Button>() {
            if b.label().as_deref() == Some(label) {
                b.emit_clicked();
                return true;
            }
        }
    }
    false
}

fn fill_entry(root: &gtk::Widget, ph_needle: &str, text: &str) -> bool {
    let mut ws = Vec::new();
    widgets(root, &mut ws);
    for w in &ws {
        if let Some(e) = w.downcast_ref::<gtk::Entry>() {
            let ph = e.placeholder_text().unwrap_or_default();
            if ph.contains(ph_needle) {
                e.set_text(text);
                return true;
            }
        }
    }
    false
}

/// 提示框（`gtk::AlertDialog`，窗口标题是空的 ⇒ 扫所有顶层窗口的 label）。
fn alert_shown(needle: &str) -> bool {
    for w in gtk::Window::list_toplevels() {
        let Some(d) = w.downcast::<gtk::Window>().ok() else { continue };
        let mut ws = Vec::new();
        widgets(d.upcast_ref::<gtk::Widget>(), &mut ws);
        for x in &ws {
            if let Some(l) = x.downcast_ref::<gtk::Label>() {
                if l.text().contains(needle) {
                    return true;
                }
            }
        }
    }
    false
}

/// 关掉提示框（点它的「好」）。
fn close_alert() {
    for w in gtk::Window::list_toplevels() {
        let Some(d) = w.downcast::<gtk::Window>().ok() else { continue };
        let mut ws = Vec::new();
        widgets(d.upcast_ref::<gtk::Widget>(), &mut ws);
        for x in &ws {
            if let Some(l) = x.downcast_ref::<gtk::Label>() {
                if l.text().contains("不能为空") || l.text().contains("先在列表里选一个代理") {
                    let _ = click_button(d.upcast_ref::<gtk::Widget>(), "好");
                    pump(300);
                    return;
                }
            }
        }
    }
}

fn ini_text(path: &std::path::Path) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

/// 代理列表（管理器里的 ListBox）。
fn list_box(mgr: &gtk::Window) -> Option<gtk::ListBox> {
    let mut ws = Vec::new();
    widgets(mgr.upcast_ref::<gtk::Widget>(), &mut ws);
    for w in &ws {
        if let Some(lb) = w.downcast_ref::<gtk::ListBox>() {
            return Some(lb.clone());
        }
    }
    None
}

fn main() {
    gtk::init().expect("gtk init");
    let ini = std::env::temp_dir().join(format!("pp_proxy_smoke_{}.ini", std::process::id()));
    let _ = std::fs::remove_file(&ini);
    // 预置：一条**老连接**（引用了后面要建的代理）⇒ 顺带验引用跟着改 / 被清掉
    std::fs::write(
        &ini,
        "[conn1]\nname=旧连接\nhost=10.0.0.1\nport=22\nuser=abc\nproxy=127.0.0.1:1080\n",
    )
    .unwrap();
    unsafe { std::env::set_var("PUTTYPLUS_CONN_INI", &ini) };

    puttyplus::proxyui::open(None);
    pump(700);
    let mgr = win(MGR_TITLE).unwrap_or_else(|| fail("代理管理器窗口没出现"));

    /* ---- ① 新建：主机留空 → 保存 ⇒ 提示 ＋ 窗口不关 ---- */
    if !click_button(mgr.upcast_ref::<gtk::Widget>(), "新建…") {
        fail("管理器里找不到「新建…」按钮");
    }
    pump(600);
    let dlg = win("新建代理").unwrap_or_else(|| fail("「新建代理」对话框没出现（present 漏了？）"));
    if !click_button(dlg.upcast_ref::<gtk::Widget>(), "保存") {
        fail("对话框里找不到「保存」按钮");
    }
    pump(600);
    if !alert_shown("代理主机不能为空") {
        fail("主机留空保存 ⇒ 应当弹「代理主机不能为空。」");
    }
    close_alert();
    if win("新建代理").is_none() {
        fail("主机留空时对话框不该被关掉（要让用户当场改）");
    }
    println!("[1/7] 新建·主机为空 ⇒ 有提示、窗口还在 ✔");

    /* ---- ② 新建：取消 ⇒ 什么都没存 ---- */
    if !fill_entry(dlg.upcast_ref::<gtk::Widget>(), "127.0.0.1", "127.0.0.1") {
        fail("对话框里找不到「主机」输入框");
    }
    if !click_button(dlg.upcast_ref::<gtk::Widget>(), "取消") {
        fail("对话框里找不到「取消」按钮");
    }
    pump(600);
    if !puttyplus::proxies::load().is_empty() {
        fail("点了「取消」却把代理存进去了");
    }
    println!("[2/7] 新建·取消 ⇒ 什么都没存 ✔");

    /* ---- ③ 新建：填好 → 保存 ⇒ 清单多一条 ---- */
    if !click_button(mgr.upcast_ref::<gtk::Widget>(), "新建…") {
        fail("管理器里找不到「新建…」按钮");
    }
    pump(600);
    let dlg = win("新建代理").unwrap_or_else(|| fail("「新建代理」对话框第二次没出现"));
    if !fill_entry(dlg.upcast_ref::<gtk::Widget>(), "127.0.0.1", "127.0.0.1") {
        fail("对话框里找不到「主机」输入框");
    }
    if !click_button(dlg.upcast_ref::<gtk::Widget>(), "保存") {
        fail("对话框里找不到「保存」按钮");
    }
    pump(800);
    let list = puttyplus::proxies::load();
    if list.len() != 1 || list[0].spec.host != "127.0.0.1" {
        fail(&format!("保存后清单应当有 1 条 127.0.0.1，实际 {list:?}"));
    }
    println!("[3/7] 新建·保存 ⇒ 清单多了一条 ✔（{}）", list[0].name);

    /* ---- ④ 修改：改名 ⇒ 名字变了 ＋ 连接引用跟着改 ---- */
    {
        let lb = list_box(&mgr).unwrap_or_else(|| fail("管理器里找不到代理列表"));
        let row = lb.row_at_index(0).unwrap_or_else(|| fail("代理列表里没有行"));
        lb.select_row(Some(&row));
    }
    if !click_button(mgr.upcast_ref::<gtk::Widget>(), "修改…") {
        fail("管理器里找不到「修改…」按钮");
    }
    pump(600);
    let dlg2 = win("修改代理").unwrap_or_else(|| fail("「修改代理」对话框没出现"));
    if !fill_entry(dlg2.upcast_ref::<gtk::Widget>(), "主机:端口", "公司代理") {
        fail("修改对话框里找不到「名字」输入框");
    }
    if !click_button(dlg2.upcast_ref::<gtk::Widget>(), "保存") {
        fail("修改对话框里找不到「保存」按钮");
    }
    pump(800);
    let list2 = puttyplus::proxies::load();
    if list2.len() != 1 || list2[0].name != "公司代理" {
        fail(&format!("改名后清单应当只剩「公司代理」，实际 {list2:?}"));
    }
    let raw = ini_text(&ini);
    if !raw.contains("proxy=公司代理") {
        fail(&format!("改名后连接里的引用应当跟着改：\n{raw}"));
    }
    println!("[4/7] 修改·改名 ⇒ 名字变了 ＋ 连接引用跟着改 ✔");

    /* ---- ⑤ 修改：只改主机 ⇒ 内容真的变了 ---- */
    {
        let lb = list_box(&mgr).unwrap_or_else(|| fail("管理器里找不到代理列表"));
        let row = lb.row_at_index(0).unwrap_or_else(|| fail("代理列表里没有行"));
        lb.select_row(Some(&row));
    }
    if !click_button(mgr.upcast_ref::<gtk::Widget>(), "修改…") {
        fail("管理器里找不到「修改…」按钮");
    }
    pump(600);
    let dlg3 = win("修改代理").unwrap_or_else(|| fail("「修改代理」对话框（第二次）没出现"));
    if !fill_entry(dlg3.upcast_ref::<gtk::Widget>(), "127.0.0.1", "10.0.0.9") {
        fail("修改对话框里找不到「主机」输入框");
    }
    if !click_button(dlg3.upcast_ref::<gtk::Widget>(), "保存") {
        fail("修改对话框里找不到「保存」按钮");
    }
    pump(800);
    let list3 = puttyplus::proxies::load();
    if list3.len() != 1 || list3[0].spec.host != "10.0.0.9" {
        fail(&format!("改主机后内容没生效：{list3:?}"));
    }
    println!("[5/7] 修改·改主机 ⇒ 内容真的变了 ✔");

    /* ---- ⑥ 删除：确认框 ⇒ 先说影响面 ⇒ 确认 ⇒ 清掉 ---- */
    {
        let lb = list_box(&mgr).unwrap_or_else(|| fail("管理器里找不到代理列表"));
        let row = lb.row_at_index(0).unwrap_or_else(|| fail("代理列表里没有行"));
        lb.select_row(Some(&row));
    }
    if !click_button(mgr.upcast_ref::<gtk::Widget>(), "删除") {
        fail("管理器里找不到「删除」按钮");
    }
    pump(700);
    let cdlg = win("删除代理").unwrap_or_else(|| fail("删除确认框没出现"));
    if !alert_shown("条连接在用它") {
        fail("删被引用的代理 ⇒ 确认框应当先说清影响面");
    }
    if !click_button(cdlg.upcast_ref::<gtk::Widget>(), "删除") {
        fail("确认框里找不到「删除」按钮");
    }
    pump(800);
    if !puttyplus::proxies::load().is_empty() {
        fail("确认删除后清单应当空了");
    }
    let raw = ini_text(&ini);
    if raw.contains("proxy=") {
        fail(&format!("删代理后连接里的引用应当被清掉：\n{raw}"));
    }
    if !raw.contains("name=旧连接") {
        fail(&format!("老连接被弄丢了：\n{raw}"));
    }
    println!("[6/7] 删除 ⇒ 清单空了 ＋ 引用清掉 ＋ 老连接还在 ✔");

    /* ---- ⑦ 列表空了之后点「修改…」「删除…」⇒ 提示 ---- */
    if !click_button(mgr.upcast_ref::<gtk::Widget>(), "修改…") {
        fail("管理器里找不到「修改…」按钮");
    }
    pump(600);
    if !alert_shown("先在列表里选一个代理") {
        fail("列表为空时点「修改…」⇒ 应当弹提示");
    }
    close_alert();
    if !click_button(mgr.upcast_ref::<gtk::Widget>(), "删除") {
        fail("管理器里找不到「删除」按钮");
    }
    pump(600);
    if !alert_shown("先在列表里选一个代理") {
        fail("列表为空时点「删除…」⇒ 应当弹提示");
    }
    close_alert();
    println!("[7/7] 空列表点「修改…」「删除…」⇒ 都有提示 ✔");

    println!("[代理清单冒烟] 全部通过");
    std::process::exit(0);
}
