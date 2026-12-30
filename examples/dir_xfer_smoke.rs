//! 阶段 246 冒烟：**目录**上传/下载对着真 sshd 跑一遍（计划 ＋ 文件级事件）。
//!
//! ⚠️ **为什么要有**：阶段 246 把递归传输从「边走边传」改成
//!   「**先出计划**，再逐个传」⇒ 这一路必须对着**真服务器**验：
//!   ① 计划里的文件清单对不对（相对路径 ＋ 大小）；
//!   ② 每个文件的**进度事件**有没有来（开始 / 字节 / 完成）；
//!   ③ 文件真的落到位（内容一致）吗。
//!
//! ⚠️ **单文件那一路老早就有真机冒烟**（`xfer_smoke`）⇒ 这里只补
//!   **目录**这一路（改动最大的那一路）。
//!
//! 运行前提：本机用户态 sshd（端口 2222，公钥认证）。
//!   xvfb-run -a cargo run --example dir_xfer_smoke

use std::sync::{Arc, Mutex};

use puttyplus::backend::checksum;
use puttyplus::backend::conn;
use puttyplus::backend::sftp::{FileEvent, ProgressSink, XferNote};
use puttyplus::args::{AuthMethod, AuthOrder};
use puttyplus::panel::worker::XferConflict;

fn home() -> String {
    std::env::var("HOME").unwrap_or_else(|_| "/home/fwt".into())
}

/// 事件序列里某一类事件出现了几次。
fn count(evs: &[FileEvent], want: &str) -> usize {
    evs.iter()
        .filter(|e| match (e, want) {
            (FileEvent::Plan { .. }, "plan") => true,
            (FileEvent::Start { .. }, "start") => true,
            (FileEvent::Bytes { .. }, "bytes") => true,
            (FileEvent::Done { .. }, "done") => true,
            (FileEvent::Failed { .. }, "failed") => true,
            (FileEvent::Skipped { .. }, "skipped") => true,
            _ => false,
        })
        .count()
}

/// 计划里的文件清单（相对路径 ＋ 大小）。
fn plan_files(evs: &[FileEvent]) -> Vec<(String, u64)> {
    for e in evs {
        if let FileEvent::Plan { files, .. } = e {
            return files.iter().map(|f| (f.rel.clone(), f.size)).collect();
        }
    }
    Vec::new()
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // ⚠️ **不许碰用户真实配置**
    puttyplus::uitest::isolate_configs("dir_xfer_smoke");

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

    let user = std::env::var("USER").unwrap();
    let key = format!("{}/.ssh/id_rsa", home());

    /* ---------- 造本地目录树 ---------- */
    let base = std::env::temp_dir().join(format!("pp_dir_xfer_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let src = base.join("tree");
    std::fs::create_dir_all(src.join("sub").join("deep"))?;
    std::fs::write(src.join("a.txt"), b"AAAA")?;
    std::fs::write(src.join("sub").join("b.txt"), b"BBBBBB")?;
    std::fs::write(src.join("sub").join("deep").join("c.bin"), b"CCCCCCCCCCCC")?;
    let want_a = checksum::sha1_file(&src.join("a.txt"))?;
    let want_b = checksum::sha1_file(&src.join("sub").join("b.txt"))?;
    let want_c = checksum::sha1_file(&src.join("sub").join("deep").join("c.bin"))?;

    let be = conn::connect(
        "127.0.0.1",
        2222,
        &user,
        None,
        Some(&key),
        None,
        None,
        30,
        AuthMethod::default(),
        AuthOrder::default(),
    )
    .await?;

    let rdir = format!("{}/pp_dir_xfer_{}", be.cwd().await?, std::process::id());
    let _ = be.remove_rec(&rdir).await;
    be.mkdir(&rdir).await?;

    /* ---------- ① 上传**整个目录** ---------- */
    let up_events = Arc::new(Mutex::new(Vec::new()));
    let up_ev2 = up_events.clone();
    let sink = ProgressSink::new(|_d, _t, _n| false).with_file_events(move |ev| {
        up_ev2.lock().unwrap().push(ev.clone());
        false
    });
    let ok = be
        .upload_rec(
            src.to_str().unwrap(),
            &rdir,
            &sink,
            XferConflict::Overwrite,
            &XferNote::default(),
        )
        .await?;
    check!("上传整个目录成功", ok, "返回 {ok}".to_string());

    let evs = up_events.lock().unwrap().clone();
    let files = plan_files(&evs);
    println!("[实测] 上传计划：{files:?}");
    check!(
        "**先出计划**（一次 Plan 事件）",
        count(&evs, "plan") == 1,
        format!("{} 次", count(&evs, "plan"))
    );
    check!(
        "计划里是**每个文件**（相对路径 ＋ 大小）",
        files.len() == 3
            && files.iter().any(|(r, s)| r == "a.txt" && *s == 4)
            && files.iter().any(|(r, s)| r == "sub/b.txt" && *s == 6)
            && files.iter().any(|(r, s)| r == "sub/deep/c.bin" && *s == 12),
        format!("{files:?}")
    );
    check!(
        "**每个文件**都有开始 ＋ 完成事件",
        count(&evs, "start") == 3 && count(&evs, "done") == 3,
        format!(
            "start={} done={}",
            count(&evs, "start"),
            count(&evs, "done")
        )
    );
    check!(
        "没有失败事件",
        count(&evs, "failed") == 0,
        format!("{} 次", count(&evs, "failed"))
    );

    /* ---------- ② 远端确实有那三个文件 ---------- */
    let rl = be.list(&rdir).await?;
    println!("[实测] 远端顶层：{:?}", rl.iter().map(|e| &e.name).collect::<Vec<_>>());
    check!(
        "远端目录建好了（顶层有 tree ＋ 空目录不进列表）",
        rl.iter().any(|e| e.name == "tree"),
        format!("{:?}", rl.iter().map(|e| &e.name).collect::<Vec<_>>())
    );
    let rtree = format!("{rdir}/tree");
    let rsub = be.list(&rtree).await?;
    check!(
        "远端 tree 下有 a.txt ＋ sub",
        rsub.iter().any(|e| e.name == "a.txt") && rsub.iter().any(|e| e.name == "sub"),
        format!("{:?}", rsub.iter().map(|e| &e.name).collect::<Vec<_>>())
    );

    /* ---------- ③ 下载**整个目录** ---------- */
    let dst = base.join("back");
    let _ = std::fs::remove_dir_all(&dst);
    std::fs::create_dir_all(&dst)?;
    let dn_events = Arc::new(Mutex::new(Vec::new()));
    let dn_ev2 = dn_events.clone();
    let sink2 = ProgressSink::new(|_d, _t, _n| false).with_file_events(move |ev| {
        dn_ev2.lock().unwrap().push(ev.clone());
        false
    });
    let ok2 = be
        .download_rec(
            &rtree,
            dst.to_str().unwrap(),
            &sink2,
            XferConflict::Overwrite,
            &XferNote::default(),
        )
        .await?;
    check!("下载整个目录成功", ok2, "返回 {ok2}".to_string());

    let devs = dn_events.lock().unwrap().clone();
    let dfiles = plan_files(&devs);
    println!("[实测] 下载计划：{dfiles:?}");
    check!(
        "下载也**先出计划**（3 个文件）",
        count(&devs, "plan") == 1 && dfiles.len() == 3,
        format!("{} 次 plan / {} 个文件", count(&devs, "plan"), dfiles.len())
    );
    check!(
        "下载时每个文件也有开始 ＋ 完成事件",
        count(&devs, "start") == 3 && count(&devs, "done") == 3,
        format!(
            "start={} done={}",
            count(&devs, "start"),
            count(&devs, "done")
        )
    );

    /* ---------- ④ 本地真的落到位（内容一致） ---------- */
    let back = dst.join("tree");
    let got_a = checksum::sha1_file(&back.join("a.txt")).unwrap_or_default();
    let got_b = checksum::sha1_file(&back.join("sub").join("b.txt")).unwrap_or_default();
    let got_c = checksum::sha1_file(&back.join("sub").join("deep").join("c.bin")).unwrap_or_default();
    check!(
        "**子目录结构**也建对了",
        back.join("sub").join("deep").is_dir(),
        format!("{:?}", back)
    );
    check!("a.txt 内容一致", got_a == want_a, format!("{got_a} vs {want_a}"));
    check!("sub/b.txt 内容一致", got_b == want_b, format!("{got_b} vs {want_b}"));
    check!(
        "sub/deep/c.bin 内容一致",
        got_c == want_c,
        format!("{got_c} vs {want_c}")
    );

    let _ = be.remove_rec(&rdir).await;
    be.close().await;
    let _ = std::fs::remove_dir_all(&base);

    if fails.is_empty() {
        println!("[ok] 全部通过");
        Ok(())
    } else {
        println!("[FAIL] {} 条断言没过：", fails.len());
        for f in &fails {
            println!("  - {f}");
        }
        std::process::exit(1);
    }
}
