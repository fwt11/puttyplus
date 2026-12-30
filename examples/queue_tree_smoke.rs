//! 阶段 246 冒烟：**传输队列画成树**（点文件夹 ⇒ 每个文件一行，各有各的进度）
//! ＋ **目录进度按「完成的文件数」算**。
//!
//! ⚠️ **背景**（用户 2026-12-30）：
//!   「下载文件夹的进度应该是按**完成的文件数**来算，另完在传输队列中
//!   应该显示**每个文件**的进度，可以做成**树形**，点击文件夹显示每个
//!   文件的进度」。
//!
//! **断言**：
//! 1. 队列是**树**：一个文件夹项下面挂着**每个文件**一行；
//! 2. **每个文件各有各的进度**（不是文件夹那个百分比）；
//! 3. 文件夹那一行的进度 = **完成的文件数 / 总文件数**（不是字节）；
//! 4. 文件夹那一行的「大小」列写「几个文件」（不是字节）；
//! 5. 文件夹行**自动展开** ⇒ 用户点完「下载文件夹」就看得见每个文件；
//! 6. 筛选「失败」时父行看不见 ⇒ **子行也不孤零零地挂着**。
//!
//! 运行（无桌面时用 xvfb-run）：
//!   xvfb-run -a cargo run --example queue_tree_smoke

use std::rc::Rc;
use std::sync::{Arc, Mutex};

use gtk::prelude::*;
use puttyplus::args::ConnOptions;
use puttyplus::panel::queue::{self, QueueItem};
use puttyplus::panel::worker::{XferFile, XferKind, XferShared, XferState};
use puttyplus::panel::SftpPanel;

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

/// 顶层行：（文件名, 进度, 大小列）。
fn top_rows(model: &gtk::TreeStore) -> Vec<(String, i32, String)> {
    let mut out = Vec::new();
    for i in 0.. {
        let path = gtk::TreePath::from_indices(&[i]);
        let Some(ti) = model.iter(&path) else { break };
        out.push((
            model.get::<String>(&ti, queue::QCOL_FILE),
            model.get::<i32>(&ti, queue::QCOL_PCT),
            model.get::<String>(&ti, queue::QCOL_SIZE),
        ));
    }
    out
}

/// 某个父行下面的**子行**（按路径走 ⇒ 稳；见 AGENTS.md 的坑）。
fn children_of(model: &gtk::TreeStore, parent_index: usize) -> Vec<(String, i32, String)> {
    let mut out = Vec::new();
    for i in 0.. {
        let path = gtk::TreePath::from_indices(&[parent_index as i32, i as i32]);
        let Some(ti) = model.iter(&path) else { break };
        out.push((
            model.get::<String>(&ti, queue::QCOL_FILE),
            model.get::<i32>(&ti, queue::QCOL_PCT),
            model.get::<String>(&ti, queue::QCOL_STATE),
        ));
    }
    out
}

/// 造一个**目录**传输项（带文件清单；两个传完、一个在传）。
fn dir_item(id: u64, name: &str) -> QueueItem {
    let shared = XferShared::new();
    {
        let mut g = shared.lock().unwrap();
        g.is_dir = true;
        g.files = vec![
            XferFile {
                rel: "a.txt".into(),
                name: "a.txt".into(),
                size: 100,
                done: 100,
                state: XferState::Done,
                msg: None,
            },
            XferFile {
                rel: "sub/b.bin".into(),
                name: "b.bin".into(),
                size: 200,
                done: 200,
                state: XferState::Done,
                msg: None,
            },
            XferFile {
                rel: "c.dat".into(),
                name: "c.dat".into(),
                size: 300,
                done: 150,
                state: XferState::Run,
                msg: None,
            },
        ];
        g.state = XferState::Run;
    }
    QueueItem {
        id,
        src: format!("/remote/{name}"),
        dst_dir: "/local".to_string(),
        upload: false,
        kind: XferKind::Transfer,
        shared: shared as Arc<Mutex<XferShared>>,
    }
}

fn main() {
    // ⚠️ **不许碰用户真实配置**（队列窗口关掉时会存档窗口大小）
    puttyplus::uitest::isolate_configs("queue_tree_smoke");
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

    let panel = SftpPanel::new(&ConnOptions::default());
    let st: Rc<puttyplus::panel::PanelState> = Rc::clone(&panel.st);
    queue::ensure(&st);

    let it = dir_item(1, "dist");
    {
        let mut items = st.items.borrow_mut();
        items.push(QueueItem {
            id: it.id,
            src: it.src.clone(),
            dst_dir: it.dst_dir.clone(),
            upload: it.upload,
            kind: it.kind,
            shared: it.shared.clone(),
        });
    }
    queue::add_item(&st, &it);
    queue::flush(&st);
    pump(200);

    {
        let qu = st.queue_ui.borrow();
        let qu = qu.as_ref().unwrap();

        /* ---------- ① 树：文件夹下面挂着每个文件 ---------- */
        let tops = top_rows(&qu.model);
        println!("[实测] 顶层行：{tops:?}");
        check!(
            "队列是**树**（顶层是队列项）",
            tops.len() == 1,
            format!("{} 个顶层行", tops.len())
        );
        check!(
            "顶层那一行是**文件夹**",
            tops[0].0 == "dist",
            format!("{:?}", tops[0].0)
        );

        let kids = children_of(&qu.model, 0);
        println!("[实测] 子行：{kids:?}");
        check!(
            "文件夹下面有**每个文件**一行（3 个文件 ⇒ 3 行）",
            kids.len() == 3,
            format!("{} 个子行", kids.len())
        );
        check!(
            "子行写的是**相对路径**（sub/b.bin 看得出在哪个子目录）",
            kids[1].0 == "sub/b.bin",
            format!("{:?}", kids[1].0)
        );

        /* ---------- ② 每个文件各有各的进度 ---------- */
        check!(
            "**每个文件各有各的进度**（a.txt 传完 ⇒ 100%）",
            kids[0].1 == 100,
            format!("{:?}", kids[0])
        );
        check!(
            "正在传的文件按**自己的字节**算（150/300 ⇒ 50%）",
            kids[2].1 == 50,
            format!("{:?}", kids[2])
        );
        check!(
            "子行写**状态**",
            kids[2].2 == "传输中",
            format!("{:?}", kids[2].2)
        );

        /* ---------- ③ 文件夹的进度按「完成的文件数」算 ---------- */
        check!(
            "文件夹的进度 = **完成的文件数 / 总文件数**（2/3 ⇒ 66%）",
            tops[0].1 == 66,
            format!("{:?}", tops[0].1)
        );
        check!(
            "文件夹的「大小」列写「几个文件」（不是字节）",
            tops[0].2 == "2/3 个文件",
            format!("{:?}", tops[0].2)
        );

        /* ---------- ④ 自动展开 ---------- */
        let child_path = gtk::TreePath::from_indices(&[0]);
        let expanded = qu
            .filter
            .convert_child_path_to_path(&child_path)
            .map(|p| qu.view.row_expanded(&p))
            .unwrap_or(false);
        check!(
            "文件夹行**自动展开**（点完下载就看得见每个文件）",
            expanded,
            "没展开".to_string()
        );

        /* ---------- ⑤ 筛选：父行看不见 ⇒ 子行也不挂着 ---------- */
        queue::set_filter_mode(&st, queue::FILTER_FAILED);
        pump(200);
        let mut visible_kids = 0usize;
        for i in 0.. {
            let p = gtk::TreePath::from_indices(&[0, i as i32]);
            // ⚠️ **找不到就停**（筛选后行数会变少 ⇒ 不停就是死循环）
            if qu.filter.iter(&p).is_none() {
                break;
            }
            visible_kids += 1;
        }
        check!(
            "筛选「失败」时父行不可见 ⇒ **子行也不孤零零地挂着**",
            visible_kids == 0,
            format!("还有 {visible_kids} 个子行可见")
        );
        queue::set_filter_mode(&st, queue::FILTER_ALL);
        pump(150);
    }

    if fails.is_empty() {
        println!("[ok] 全部通过");
    } else {
        println!("[FAIL] {} 条断言没过：", fails.len());
        for f in &fails {
            println!("  - {f}");
        }
        std::process::exit(1);
    }
}
