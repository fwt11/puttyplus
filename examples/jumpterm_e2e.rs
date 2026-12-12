//! 「通过当前连接连接到其他服务器」的**端到端验证**（阶段 223）。
//!
//! **干什么用**：这个功能的核心是「**跳板**」——把当前那条 SSH 连接当跳板，
//! 在上面开一条本地 SOCKS5 ⇒ 新终端的 SSH 走它 ⇒ **目标由跳板那边解析**
//! （direct-tcpip）。
//! ⚠️ **光有单测不够**：单测只测「参数算得对不对」，测不出「隧道到底通不通」
//!   ⇒ 这条是**真连真服务器**的验证（需要两台机器：跳板 + 目标）。
//!
//! **怎么用**（跳板 1.2.3.4:2222，目标 10.0.0.9:22，私钥 ~/.ssh/id_ed25519）：
//!
//! ```text
//! cargo run --example jumpterm_e2e -- 1.2.3.4 2222 root ~/.ssh/id_ed25519 10.0.0.9 22
//! ```
//!
//! ⚠️ **不连远端 ⇒ 不进 CI 名单**（CI 上没有服务器可连）——同 `db_ui_e2e`。
//! ⚠️ **配置隔离**：本例子会写 `known_hosts`（首次见到主机时追加）
//!   ⇒ 建议先 `HOME=<临时目录>` 再跑（别往用户真实的 known_hosts 里塞条目）。

use puttyplus::args::{AuthMethod, AuthOrder};
use puttyplus::backend::forward;
use puttyplus::backend::hub;
use puttyplus::backend::shell::{ShellChannel, ShellEvent};
use puttyplus::jumpterm;

fn usage() -> ! {
    eprintln!("用法：jumpterm_e2e <跳板主机> <跳板端口> <账号> <私钥> <目标主机> <目标端口>");
    eprintln!("例：  jumpterm_e2e 1.2.3.4 2222 root ~/.ssh/id_ed25519 10.0.0.9 22");
    std::process::exit(2);
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    if a.len() < 6 {
        usage();
    }
    let (jh, jp, user, keyfile, th, tp) = (
        a[0].clone(),
        a[1].clone(),
        a[2].clone(),
        a[3].clone(),
        a[4].clone(),
        a[5].clone(),
    );
    let jp: i32 = jp.parse().unwrap_or_else(|_| usage());
    let tp: i32 = tp.parse().unwrap_or_else(|_| usage());

    let rt = hub::runtime();
    let r = rt.block_on(async {
        // ---- 1. 连上**跳板**（走连接中枢：与界面里那条连接同一条路）----
        let creds = hub::Creds {
            password: None,
            keyfile: Some(keyfile.clone()),
            proxycmd: None,
            proxy: None,
            keepalive_sec: 0,
            auth_method: AuthMethod::default(),
            auth_order: AuthOrder::default(),
        };
        let jkey = hub::ServerKey::new(&jh, jp, &user);
        let jconn = match hub::acquire(jkey, &creds).await {
            Ok(c) => c,
            Err(e) => return Err(format!("连不上跳板 {jh}:{jp}（{}）", e.0)),
        };
        println!("[1] 跳板连上了（{jh}:{jp}）");

        // ---- 2. 在跳板上开 SOCKS5（端口 0 ⇒ 系统分配）----
        let socks = match forward::open_jump_socks(jconn.session().clone()).await {
            Ok(s) => s,
            Err(e) => return Err(format!("开不了跳板隧道（{}）", e.0)),
        };
        println!("[2] 跳板 SOCKS 端口 = {}", socks.port);

        // ---- 3. 经跳板连**目标**（另一条物理连接：键里带 proxy 维度）----
        let spec = jumpterm::jump_spec(socks.port);
        let tcreds = hub::Creds {
            proxy: Some(spec.clone()),
            ..creds.clone()
        };
        let tkey =
            hub::ServerKey::new_with_proxy(&th, tp, &user, Some(&spec));
        let tconn = match hub::acquire(tkey, &tcreds).await {
            Ok(c) => c,
            Err(e) => return Err(format!("经跳板连不上目标 {th}:{tp}（{}）", e.0)),
        };
        println!("[3] 经跳板连上目标了（{th}:{tp}）");

        // ---- 4. 在目标上跑一条命令（证明这条连接真的能干活）----
        let ch = match ShellChannel::open_exec(
            tconn.session().as_ref(),
            "echo JUMP_OK && id -un",
            80,
            24,
            false,
        )
        .await
        {
            Ok(c) => c,
            Err(e) => return Err(format!("在目标上开不了通道（{}）", e.0)),
        };
        let mut out = String::new();
        while let Some(ev) = ch.next_event().await {
            match ev {
                ShellEvent::Data(d) => out.push_str(&String::from_utf8_lossy(&d)),
                ShellEvent::Exit(code) => {
                    println!("[4] 远端退出码 = {code}");
                    break;
                }
            }
        }
        println!("[4] 远端输出 = {:?}", out.trim());
        if out.contains("JUMP_OK") {
            Ok(())
        } else {
            Err("目标上没有拿到 JUMP_OK（连接可能没真的通）".to_string())
        }
    });
    match r {
        Ok(()) => println!("jumpterm_e2e: 跳板通路正常 ✔"),
        Err(e) => {
            eprintln!("jumpterm_e2e: {e}");
            std::process::exit(1);
        }
    }
}