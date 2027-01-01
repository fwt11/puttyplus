# PuTTYPlus 工作区说明

PuTTY 兼容的 SSH 终端 + SFTP 图形客户端，**双实现并存且功能必须保持一致**：

- **仓库根就是 crate**（`Cargo.toml` / `src/` / `examples/` / `debian/` / `tools/` /
  `docs/`）—— Rust 主线（GTK4 + russh + russh-sftp；**libvte 运行时可选**，
  阶段 221 起不再依赖 `vte4` crate），lib+bin 结构，1224 个单测（阶段 241 起）。
  ⚠️ **2026-11-01 起没有 `rust/` 子目录了**：本仓库**直接就是** GitHub 上的发布
  仓库（`git@github.com:fwt11/puttyplus.git`），改完 push 即发布。
- `c/` — 对照基线。C（GTK3 + VTE + libssh），**已冻结**（Rust 的功能改动不再反向
  移植）；只保留作命令行契约的历史依据，**不入库**（本地排除，见末节）。
- `README.md` 用户文档（**只说功能**：特色置顶 + 下载 + 构建，2026-11-21 用户
  要求大幅精简——项目定位不再局限堡垒机场景）；`docs/功能说明.md` 功能细节。
  ⚠️ **GitHub 仓库 About 描述与 topics 要跟 README 定位同步**（2026-11-21 更新：
  描述改为「全中文一体化 SSH 客户端……堡垒机场景可用」，topics 补齐 20 个
  ——之前 topics 一直是空的、描述还停在堡垒机定位）；改定位时两处一起改。
  （`docs/功能说明-内部.md` 是内部版，含阶段号，**已入库**）。
- ⚠️ **2026-11-11 起：台账全部入库**（`AGENTS.md` / `RESUME.md` /
  `tools/ROADMAP.md` / `tools/FEATURE_PARITY.md` / `tools/DBX_PLAN.md` /
  `docs/UI_AUDIT.md` 与 UI 审查文档 / `docs/功能说明-内部.md` /
  `docs/README-开发版.md`）⇒ **换台机器 clone 下来就能接着干**
  （用户 2026-11-11：「把本地台帐也加入git，方便在其他平台继续开发」）。
  仍是纯本地的只剩：`c/`、`tools/compat_check.sh`、`tools/shot_*.sh`
  与各机器的产物目录。

## 构建 / 测试

⚠️ **2026-11-10 起 `cargo build` 必须带 `ZIG`**：终端引擎 ghostty 变成
**默认特性**（用户拍板：Linux 默认就带 ghostty，用户能在设置里选 libvte
还是 ghostty）⇒ 编译 libghostty-vt 要 **Zig 0.17.x**。本机的 Zig 在
`~/.cache/puttyplus-zig/bin/zig`（**别删**）：

```bash
export ZIG=$HOME/.cache/puttyplus-zig/bin/zig
```

⇒ **每个阶段的第一条命令都要先 export 这个**（新开的 shell 不会自动有）。
⚠️ **Windows 上不能关 `ghostty`**（那儿没有 VTE，终端后端只能是它 ⇒
关掉就编不过）；Linux 上可以（省 Zig）。

⚠️ **阶段 221（2026-12-11）：libvte 变成运行时可选** —— 不再依赖 `vte4`
crate（它硬链接 `libvte-2.91-gtk4.so.0` ⇒ 没装 libvte 的机器上程序根本
起不来）。改成启动时 `dlopen`（`src/termview/vteffi.rs`）⇒ **没装 libvte
也能启动**，自动退回 ghostty。特性 `vte`（默认开）只决定编不编那层 dlopen
绑定；`--no-default-features --features ghostty` = 「无 vte」变体。
构建**不再需要** `libvte-2.91-gtk4-dev`；CI 与 release 都有闸门：**产物里
不许出现 libvte 的 NEEDED 项**（`readelf -d`）。

⚠️ 直接操作 VTE 控件的 **7 个 example 标了 `required-features = ["vte"]`**
（`vte_optional_smoke` **故意不标**：两种配置都要能编、能跑）；
`vteffi::VteTerm::new` 里**先 `g_object_ref_sink` 再 `from_glib_full`** ——
`vte_terminal_new()` 给的是**浮动引用**，直接接管会让挂进容器的控件被提前
finalize（详见 RESUME.md 阶段 221 的 ⑤）。

⚠️ **阶段 222（2026-12-11）：数据库连接有了独立的「全局清单」** —— 像代理
清单那样全局一份：点顶栏数据库按钮（或「工具 → 数据库…」）⇒ **选一条就连**，
地址 / 端口 / 账号 / 库名 / 密码都存下来、**不用每次输密码**；堡垒机每次启动
端口都不同也不再丢配置。存储在 `databases.ini` 的 `[dbs]` / `[dbs/<名字>]`
（`src/backend/dbstore.rs`），密码**优先凭据库**（键 `dbg:<名字>`）、写不进去
才退明文（文件 600 ＋ 原子写），读取**只认 `pw_src`**；管理窗口是新的
`src/dbmgr.rs`；启动时 `migrate_sessions_to_global()` **一次性**把老的按会话
连接按内容去重导入（老条目不删）。**新建一律进全局清单**，老条目照旧可用。
⚠️ 新增测试/冒烟**不许碰用户真实配置**：把 `PUTTYPLUS_DB_INI` /
`PUTTYPLUS_CONN_INI` / `PUTTYPLUS_VAULT` 等环境变量一律指到临时文件。

⚠️ **阶段 223（2026-12-12）：「新建终端」会先问一句去哪儿** —— 点顶栏那颗
「新建终端」⇒ 弹一个**二选一**对话框：① **当前服务器**（= 今天的行为）
② **通过当前连接连接到其他服务器**（把当前这条 SSH 连接当**跳板**）。
⇒ 新模块 `src/jumpterm.rs`（纯函数 ＋ 对话框）；`src/backend/forward.rs` 新增
`open_jump_socks()`（在当前会话那条连接上开**进程内动态 SOCKS5**，端口 0 ⇒
系统分配、只听回环）⇒ 新终端的 SSH 走它 ⇒ **目标由跳板那边解析**
（direct-tcpip）⇒ 目标只要跳板够得着就能连上。
⚠️ **不用新协议代码**：两条终端传输**本来就支持代理**（进程内 russh 直接拿
`opts.proxy` 去握手；spawn 出去的 ssh 走本程序自己的 `--proxy-connect` 助手）。
⚠️ **用户拍板三条**：① 所有「新建终端」入口弹**同一个**对话框（默认项 =
「当前服务器」⇒ 回车即开，与老行为一致）② 跳过去的连接是**一次性的**
（不进连接列表 / 不进最近连接 / 不进凭据库）③ 目标密码**对话框里填、可留空**
（留空则连接时按既有流程弹框问一次，只在内存、Zeroizing）。
⚠️ **目标连接是独立的一条物理连接**（复用键含 proxy 维度）⇒ 不会与当前会话
串台；主机密钥按**目标**主机校验。
⚠️ **跳板隧道随进程存活**（全局登记表，按跳板 ServerKey 复用）——目标会话何时
结束界面不好挂钩 ⇒ 干脆活到进程结束（只听回环 ⇒ 只有本机能用）。
⚠️ **GTK4 没有 `RadioButton` 绑定**（gtk4-rs 0.11）⇒ 两个选择用
`gtk::ToggleButton` ＋ `set_group()`（项目首选项分段控件同款写法）。
⚠️ **守门漏洞（已修）**：`src/i18n.rs` 的译文 lint 原先按「文件里**第一个**
`#[cfg(test)]`」截断，而 `src/backend/forward.rs` 里有个**函数内部**的
`#[cfg(test)]` ⇒ 其后约 700 行**从未被检查**（新文案漏译永远发现不了）
⇒ 改成只认**行首**（顶层）的 `#[cfg(test)]`。
⚠️ **顺手修掉阶段 222 留下的红灯（CI 从阶段 222 起就是红的）** —— 这一轮才
发现：**6 个在 CI 名单里的冒烟**一直红（`newmenu_smoke` / `db_ui_smoke` /
`db_empty_smoke` / `db_rowno_smoke` / `db_sqlheight_smoke` / `tree_panel_smoke`），
根因都是**阶段 222 把数据库改成「全局清单」后，冒烟还按老流程写**：
- 「新建连接」入口 `on_open_db` 改成「这个会话没有按会话存的数据库连接 ⇒ 打开
  **全局清单**窗口」（不再直接开工作台）⇒ 冒烟里那句 `on_open_db` 不再建得出
  工作台 ⇒ **改成 `dbui::ensure`（直接建工作台、不连库）**（16 个冒烟文件、
  18 处）。
- 空态文案变了（「连接数据库…」取代「新建数据库连接…」；提示句换成「从数据库
  清单里选一条连上…」）⇒ 断言跟着改。
- 「连接数据库…」阶段 222 起**恒可用**（清单不绑会话）⇒ `newmenu_smoke` 不该
  再按「scope = Session ⇒ 没会话就置灰」推 ⇒ 改成**按动作逐个写死期望**。
⚠️ **阶段 233（2026-12-13）：Linux 与 Windows 的界面观感统一** —— 「两个版本
像两个软件」的根因是**字体 / 图标 / 默认主题**各随系统变 ⇒ 现在：
① **字体随包携带**（`assets/fonts/`：Noto Sans + Noto Sans Mono +
Noto Sans CJK SC，SIL OFL 1.1，35MB）；② **图标主题随包携带**
（`assets/icons/PuttyPlus/`：93 个 Adwaita symbolic 图标）；③ **固定主题
（浅色/深色/高对比）在 CSS 里写死字体族**；④ **全新安装默认浅色**（老用户
配置一字不改）；⑤ **终端默认字体**统一成随包那两款。
⚠️ **资源路径是硬约定**：所有包都放在 `<前缀>/share/puttyplus/{fonts,icons}`
（程序按「exe 目录的上一级/share/puttyplus」找 ⇒ deb 的 `/usr/share`、
Windows 的 `<前缀>/share`、Linux tar 的 `./share` 都命中）⇒ **改打包路径必须
同步改 `src/visual_assets.rs` 的 `share_roots_from`**。
⚠️ **两个平台各自怎么注册**（别混）：Linux 把目录交给 **fontconfig**
（`src/fontfix.rs` 的 `<dir>`）；Windows 用 **Pango 的
`pango_font_map_add_font_file`**（`src/platform/fonts.rs`，Pango ≥ 1.56 ⇒
`Cargo.toml` 里**只给 Windows** 开 `pango/v1_56`，否则老发行版编不过）。
⚠️ **图标主题名必须经 `GtkSettings` 设**（`gtk_icon_theme_set_theme_name` 对
display 的那个主题会 `assertion '!self->is_display_singleton' failed` ⇒ 实测）；
**不要改 `XDG_DATA_DIRS`**（会顶掉 Windows 上 GTK 自己算出来的前缀目录 ⇒
系统的 Adwaita 反而找不到 ⇒ 图标全变缺图占位符）。

```bash
cargo build --release && cargo test --lib        # Rust（release 已带 strip/LTO/ring 配置）
cargo check --examples                       # ⚠️ **全部冒烟都得能编**（见下；⭐ 19 秒）
(cd c && make)                                      # C 版（已冻结，只作参照）
bash tools/compat_check.sh                    # 两版外部行为对照（81 项，需 C 版二进制）
PP_SSHD='127.0.0.1 2222 <user>' bash tools/compat_check.sh   # 含 selftest 全流程对照
bash tools/cli_contract_check.sh              # 命令行契约对照黄金基准（73 项，⭐ 不需要 C 版）
./target/release/puttyplus --sftp-selftest <host> <port> <user> [pw]   # SFTP 集成自检
bash tools/build_deb.sh                        # 打 deb 包（产物在仓库根目录）
bash tools/clean_build.sh                     # 回收构建产物（examples/incremental；见下）
bash tools/disk_hygiene_check.sh              # 构建产物卫生检查（防裸 cargo test 复发）
readelf -d target/debug/puttyplus | grep libvte    # ⚠️ 阶段 221：必须**为空**（不硬链接 libvte）
PUTTYPLUS_NO_VTE=1 PUTTYPLUS_EXPECT_NO_VTE=1 \
    xvfb-run -a cargo run --example vte_optional_smoke   # 模拟「系统没装 libvte」也要能起
xvfb-run -a cargo run --example db_ui_smoke         # 数据库工作台 GUI 冒烟（不连库）
xvfb-run -a cargo run --example visual_assets_smoke  # ⚠️ 阶段 233：随包字体/图标真加载（负面对照也在里）
python3 tools/check_assets.py                    # ⚠️ 阶段 233：随包字体的 SHA-256 闸门
python3 tools/build_icon_theme.py --check        # ⚠️ 阶段 233：随包图标主题齐不齐
xvfb-run -a cargo run --example db_conn_smoke       # 数据库连接树冒烟（多连接/树形/老格式）
xvfb-run -a cargo run --example dbmgr_ui_smoke      # ⚠️ 阶段 222：全局清单管理窗口（9 项）
xvfb-run -a cargo run --example dbmgr_connect_smoke # ⚠️ 阶段 222：选一条就连（真发连接，4 项）
xvfb-run -a cargo run --example dbmgr_modal_smoke   # ⚠️ 阶段 222：子对话框模态（xdotool 真点，6 项）
xvfb-run -a cargo run --example jumpterm_smoke      # ⚠️ 阶段 223：「新建终端」二选一对话框（19 项）
cargo run --example jumpterm_e2e -- <跳板主机> <跳板端口> <账号> <私钥> <目标主机> <目标端口>
    # ⚠️ 阶段 223：**跳板通路**端到端（需要跳板 ＋ 目标两台机器；不进 CI）xvfb-run -a cargo run --example db_ui_e2e -- <ssh_host> <ssh_port> <ssh_user> \
    <db_host> <db_port> <db_user> <dbname> <db_pass> [pg|mysql]   # 真库端到端
```

⚠️ **每完成一个阶段，都要出一次 release 可执行文件**（用户 2026-11-01 明确
要求：他要看效果，却"找不到你构建的可执行文件"）：

```bash
cargo build --release && mkdir -p release && cp target/release/puttyplus release/puttyplus
bash tools/clean_build.sh        # ⭐ 回收构建产物（examples/incremental）—— 磁盘纪律，见下
```

⚠️ **清理要在出 release 之后做**（顺序反了会把刚编出来的 example 又删掉）⇒
`clean_build.sh` **不碰** `target/release/puttyplus` 与 `release/`。

- 产物两处都有：`target/release/puttyplus`（cargo 的原生位置）与
  **仓库根 `release/puttyplus`**（一眼能找到；`.gitignore` 忽略 `/release/`，
  **不会**进 git）；
- ⚠️ **别放成仓库根的 `puttyplus`**：那个名字是 **C 版二进制**的候选路径
  （`compat_check.sh` 从 `./puttyplus` 或 `c/puttyplus` 里探测"C 版基线"）
- ⚠️ **C 版不再维护了**（用户 2026-11-01）⇒ 命令行的对外契约改由
  `tools/cli_contract_check.sh`（对照 **73 条黄金基准**，不依赖 C 版
  二进制）守住；`compat_check.sh` 是**活体对照**，C 版删掉后它会退场。
  ⇒ Rust 产物占了它，compat 就变成"自己跟自己比" ⇒ 必假失败
  （2026-11-01 踩过：差在 SSH_ASKPASS 指向的自身路径）。脚本已加保护
  （内容与 Rust 版相同就跳过），但**别再放那个名字**；
- **构建 ≠ 打包 ≠ 安装**：release 二进制是"给你看效果"的，不写系统目录、
  不碰 dpkg ⇒ 不受"装东西要先请示"的限制；`bash tools/build_deb.sh`
  （deb）与 `sudo dpkg -i`（装进系统）仍然一律先问用户；
- ⚠️ **`cargo test --lib` 与 `cargo build --release` 都不编 example** ⇒ 改了
  **公开签名**（如 `panel::on_row_activated` 多了个 `islink`）而漏改某个
  example ⇒ **本地全绿、CI 才红**。真踩过：`01efb43`（软链双击跟进去）改了
  那个签名却漏了 `examples/selfheal_smoke.rs` ⇒ CI 从第 50 轮起**连红
  10 轮**才被人看见（2026-11-11）。
  ⇒ **每个阶段都要跑 `cargo check --examples`**（全部 example 全查一遍）
  ⇒ 签名漂移本地就红。CI 里也是同名一步（`.github/workflows/ci.yml`）。
- ⭐⭐⭐ **`cargo test`（不带 `--lib`）会编译全部 example** ⇒ 一次就是
  **40G**（2026-11-26 实测：158 个 example × 每个 293MB ⇒ `target/debug/examples`
  堆到 40G，磁盘只剩 9.5G 差点写满）。
  ⇒ **裸 `cargo test` 一律改成 `cargo test --lib`**（本仓库**无 `tests/` 目录、
  无自定义 `[[test]]` 目标** ⇒ `--lib` 就是全量，不漏任何测试）。
  ⇒ 本仓库曾经有裸 `cargo test`（AGENTS.md 的日常命令 + `tools/build_deb.sh`）
  ⇒ 已于 2026-11-26 全部改掉。
  ⇒ **实测依据**：`cargo test` 会产出 `examples/foo` + `examples/foo-<hash>`；
  而 `cargo check --examples` **一个二进制都不产**（只做类型检查）。
  ⇒ 兜底清理：`bash tools/clean_build.sh`（见下）。
- ⭐⭐⭐ **磁盘纪律（2026-11-26 立规）**：本项目有 **158 个 example**，
  每个都是**独立可执行文件** ⇒ 调试信息的代价被放大 158 倍。
  ⇒ **`Cargo.toml` 里 `[profile.dev] debug = 1`（行号表）+ `[profile.dev.package."*"] debug = 0`**
    （第三方依赖不带调试信息）⇒ 单个产物从 **293MB 降到 113MB**（实测，降 61%）。
    ⚠️ 代价：第三方库内部崩溃时栈里只有符号名、没有行号（极少见）。
  ⇒ **`bash tools/clean_build.sh`** 是回收存量的标准动作：
    | 参数 | 行为 | 适合 |
    |---|---|---|
    | （无） | 删掉 `target/*/examples` 目录 | 日常（守门不依赖二进制） |
    | `--keep-latest` | 只删历史副本，保留每个 example 最新一份 | 还要频繁跑 example |
    | `--all` | 连 `incremental` 与遗留 `target/cargo-home` 一起清 | 磁盘告急 |
    | `--dry-run` | 只报要删什么 | 心里没底时先看 |
    ⇒ **每完成一个阶段跑一次**（在出 release 之后）。
    ⚠️ **脚本不碰** `target/release/puttyplus` / `release/` / `target/debug/deps`
      / `target/debug/build` / `.git` / `.qoder`（worktree 里有未提交改动）。
  ⇒ **实测数据**（2026-11-26，清理前 → 后）：
    `target/` 70G → 11.7G，**释放 58.3G**；磁盘可用 9.5G → 73G（99% → 86%）。
    ⇒ 堆积的根子已经拔掉三处：① 裸 `cargo test` ② 完整调试信息 ③ 没人清的缓存。
- ⭐⭐ **别用 `cargo build --release --examples` 做这件事**（2026-11-14 实测）：
  | 命令 | 耗时 | 说明 |
  |---|---|---|
  | `cargo check --examples` | **19 秒** | ✅ **日常用这个**：只验「能不能编过」，不做 codegen / 链接 |
  | `cargo build --examples`（dev） | 3 分 | 真编 + 真链接（不含 LTO） |
  | `cargo build --release --examples` | **40 分 27 秒**（2026-11-14 实测，**当时 131 个**；现在 158 个更慢） | ❌ **fat LTO × N 次链接** |
  ⇒ 慢的根因是 release profile 的 **`lto = "fat"` + `codegen-units = 1`**：
  每个 example 都要做一次**全程序 LTO 链接** ⇒ N 次全量 LTO。
  ⇒ **守门用 `check`**（签名漂移是**类型**问题 ⇒ check 抓得住；
  链接期才暴露的问题在本项目里没出现过）；**要真产物时**再单独 release 编
  （发版前、或者要跑某个 example 时 `cargo run --release --example X`）。
- ⚠️ **本地按 CI 那套跑 GUI 冒烟时，别乱改 `HOME`**（2026-11-11 踩过）：
  改了 `HOME` ⇒ cargo 找不到 rustup/cargo 的家 ⇒ **换了 rustc** ⇒ 依赖的
  指纹全变 ⇒ **全量重编**（158 个 example 要 40 分钟以上，还可能去重新拉依赖）。
  ⇒ 跑之前把 `CARGO_HOME` / `RUSTUP_HOME` **显式指回去**：
  `export CARGO_HOME=/home/fwt/.cargo RUSTUP_HOME=/home/fwt/.rustup`。
  ⚠️ **CI 没这个问题**（那边 `RUSTUP_HOME=/opt/rust/rustup`、
  `CARGO_HOME=/opt/rust/cargo` 是用 `$GITHUB_ENV` 固定到后续步骤的）。
- 冒烟与单测跑的是 **debug**（`cargo test --lib` / `cargo run --example`），
  慢的时候可以并行，**不能拿 debug 代替 release 交付**。
- ⚠️ **GUI 冒烟里用 xdotool 按窗口名找窗口 ⇒ 窗口名必须是 ASCII**
  （2026-12-13 踩过，CI 红了两个）：X11 的 `WM_NAME` 用的是**当前 locale 的
  编码** ⇒ **CI 容器是 C locale** ⇒ **中文窗口名存不进去** ⇒
  `xdotool search --name 数据库工作台` 搜不到 ⇒ 冒烟在 CI 上必红，
  而在开发机（`LANG=zh_CN.UTF-8`）却是绿的 ⇒ **本地全绿也发现不了**。
  ⇒ 冒烟自己给窗口起一个 **ASCII** 名（如 `pp-db-value-smoke`）再按它搜。
  ⚠️ 还没改的同类：`ghostty_scroll_smoke` / `ghostty_select_smoke` /
  `modal_pick_smoke`（后者的窗口名是**应用**的中文对话框标题，冒烟改不了
  ⇒ 真要进 CI 得先给应用加一个 ASCII 的可测试标题）。

打包：`debian/` 是标准 Debian 打包目录（MIT）。改 `Cargo.toml` 的
GTK/VTE 特性（`v4_18` / `v0_80`）后要同步 `debian/control` 的版本下限，
否则装到 GTK 4.14 的机器上会起不来。本机 cargo 来自 rustup 而非 dpkg，
`dpkg-checkbuilddeps` 会误报缺 cargo，脚本已用 `-d` 跳过。

本地测试 sshd：`$HOME/.cache/puttyplus-test-sshd`（端口 2233，公钥认证，
authorized_keys 含默认密钥）。⚠️ **主机密钥固定放这里，别放 /tmp** —— /tmp
会被清理，host key 一变 ssh 会因 `StrictHostKeyChecking=accept-new` 拒绝
已变更的密钥而秒退。⚠️ 2026-10-27 补了 `Subsystem sftp
/usr/lib/openssh/sftp-server` —— 之前那行**没有**，SFTP 子系统请求全被拒
（sshd 日志里的 "subsystem not found"），远程文件列表根本连不上，
`fileops_smoke` 这类要传文件的冒烟必挂。
仓库根 `.gitignore` 按 basename 忽略 `puttyplus`/`*.o`/`test_follow`，
对 `c/` 下同样生效。

### 跨平台分支（Windows 优先，`feature/cross-platform`）

⚠️ **2026-11-09：跨平台改造已合进 `main`**（快进 41 个提交）⇒ **主线现在
同时是 Linux 版 + Windows 版**。阶段 C0–C14 已完成。
⚠️ **`feature/cross-platform` 与 `fix/cursor-row` 两个分支已删除**（本地 +
远端）—— 内容全在 `main` 里，删了不丢提交 ⇒ **现在只有 `main` 一个分支**。
⇒ **在 Windows 上开发的那个 clone 要改**：切到 `main` 并 `git pull`
（它本地还留着旧分支 ⇒ **再往那个分支 push 会把分支重新建出来**）。

- **Linux 侧零回归**：终端**默认**仍走 **VTE**，一切照旧；⚠️ **但构建要
  Zig**（ghostty 是**默认特性**了 ⇒ 编译 libghostty-vt 要 Zig 0.17）。
  ⇒ 想省掉 Zig：`cargo build --release --no-default-features`（Linux 才行）。
  ⇒ **用户能在「首选项 → 终端」里选引擎**（libvte / ghostty，存
  `[ui] term_backend`；**只对新开的终端生效**；Windows 上那一项不显示）。
  ⇒ 后端优先级：`PP_TERM_BACKEND` 环境变量 > 设置项 > 平台默认。
- **Windows 侧**：终端内核换 **libghostty-vt**（Ghostty 的终端内核）+ 自绘
  控件（cairo + pangocairo）+ **ConPTY** 伪终端；SFTP 面板与命令行契约
  与 Linux 版一致（**73 条黄金基准 PASS=73 FAIL=0**）。
- ⚠️ **Windows 版不能在 Linux 上交叉编译**（`glib-sys` 要 Windows sysroot）
  ⇒ 只能 Windows / CI 上编。

常用命令：

```bash
# Linux 上试 ghostty 后端（不切平台也能跑）
PP_TERM_BACKEND=ghostty xvfb-run -a cargo run --example term_reconnect_smoke

# 在 Linux 上对「不依赖 GTK 的平台层」做 Windows 目标的交叉检查（几秒出结果）
bash tools/win_cross_check.sh
```

⚠️ **路径语义分两套，别混用**（阶段 C5 的核心）：
**远端路径恒为 POSIX**（`/srv/x`）⇒ 用 `crate::util::path_join/path_parent/
path_basename`；**本地路径是平台原生**（Windows 上 `C:\dir\x`）⇒ 用
`crate::platform::localpath::join/parent/basename`。
⇒ 混用会导致 Windows 上「上级」跳到根、重命名预填整条路径、
**上传后远端出现叫 `C:\dir\a.txt` 的文件**。

⚠️ **拼路径别手搓 `+ "/"`**（阶段 C6 踩过）：`~` 展开的**边界分隔符按平台**
（Windows `\`），其余部分原样保留 ⇒ 用 `Path::join`，或把分隔符收进
**可注入的参数**（`config::expand_tilde_for(p, home, windows)`）⇒
**Windows 的行为在 Linux 上就能测**，不用等一轮 Windows CI 才发现写错。
⚠️ **「像不像绝对路径」的形状判定**要与「当前平台的本地路径判定」分成
两个函数：`localpath::is_abs`（按运行平台）vs `localpath::is_abs_shape`
（不分平台：盘符/UNC/前导 `/` 都算绝对）⇒ 否则 Linux 上永远测不到
Windows 的盘符形态（`IdentityFile` 曾因此把 `C:\...` 当相对路径再补一层
`~/.ssh/`）。

✅ **2026-11-10：Windows 上数据库工作台与端口映射都已开放**（不再隐藏入口）：
- DB 工作台的 GTK 层**零平台分支**，后端走 SSH `direct-tcpip` → 本地桥接 →
  纯 Rust 驱动（不依赖外部 psql/mysql）；`backend/db.rs` 早有 `#[cfg(not(unix))]`
  分支（Windows 上 PostgreSQL 改走 127.0.0.1 回环 TCP 桥，与 MySQL 同构）。
  ⚠️ **一处部署侧差别**：Unix 走本地套接字（远端 pg_hba.conf 多半 peer/trust，
  不校验密码）vs Windows 走回环 TCP ⇒ **远端 pg_hba.conf 必须放行 TCP + 密码
  认证**；MySQL 两边都是回环 TCP。
- 端口映射由**程序内引擎**承接（`backend/forward.rs`，三类 `-L`/`-R`/`-D` 都走
  russh 的 `direct-tcpip` 通道）⇒ 判据是「**终端用哪条路连**」
  （`forward::needs_inproc_forwards`），**不是**「系统里有没有 ssh」
  （旧判据会让 Windows 装了 OpenSSH 的机器**静默失效**）。

Windows CI：`.github/workflows/ci-windows.yml`（**独立文件，不动 `ci.yml`**）
⇒ 装 MSVC 工具链 + gvsbuild 的 GTK4 + Zig 0.17 ⇒ 编译 + 单测 + 73 条契约
+ 打包**安装包**。⚠️ **Windows runner 没有桌面会话 ⇒ GUI 冒烟跑不了**（Linux job
用 xvfb、本地 Windows 机器人工验，清单见 `docs/跨平台-构建说明.md` §10）。
构建细节（GTK4 怎么装、Zig、pangocairo 的坑、ConPTY 的坑、CI 的三个坑）
见 **`docs/跨平台-构建说明.md`**。

### ⭐ Windows 打包：安装包替代 zip + exe 图标（2026-11-20，阶段 120/121）

- **产物形态（用户拍板）**：Release 里 Windows 只留 **Inno Setup 安装包**
  `puttyplus-windows-x86_64-setup.exe`，**zip 绿色版退场**；每用户安装
  （`PrivilegesRequired=lowest` ⇒ `%LOCALAPPDATA%\Programs\PuTTYPlus`，
  不弹 UAC）。本机**不装** Inno Setup ⇒ 安装包只在 CI 出
  （runner 预装 ISCC 6.7.1）；`tools/win_installer.ps1` 是本机同款脚本，
  找不到 ISCC 就明说、不自动装。
- ⚠️ **装出来的层级必须照抄 gvsbuild（`bin\` + `share\` 两级）**：GTK 按
  「自己 DLL 所在目录叫 `bin` ⇒ 上一级是前缀」找图标主题 ⇒ `share\icons`
  （Adwaita + hicolor）必须打进包里且在 `bin\` 旁边。以前 zip 全平铺又没带
  `share\` ⇒ 用户 2026-11-20 报「GitHub 下载版工具栏图标全是缺图占位符」
  （本机 `t\release` 那份有图标纯属开发环境假象：DLL 从 `C:\gtk\bin` 加载
  ⇒ 前缀指回 `C:\gtk`）。**别再把 GTK DLL 平铺到 exe 旁边了**。
- **exe 图标**：真源是 `src/appicon.rs` 内嵌 PNG（单一来源）⇒
  `tools/gen_windows_icon.py`（纯 stdlib）生成 `assets/puttyplus.ico`
  （生成物入库，CI 不用装图像库）⇒ `build.rs` 用 `winresource` 嵌进 exe
  + 版本资源。⚠️ build.rs 判目标平台必须看 `CARGO_CFG_TARGET_OS`
  （`#[cfg]` 判的是宿主）；Linux 上整个 return（CI 的
  `cargo check --examples` 不受影响）。⚠️ MSVC 下 winresource 要
  Windows SDK 的 `rc.exe`（CI 的 msvc-dev-cmd 自带）。
- ⚠️ **无签名 ⇒ SmartScreen 必拦**（MotW + 零信誉，「Windows 已保护你的
  电脑」）：文档口径是「更多信息 → 仍要运行」/「属性 → 解除锁定」；
  治本要买代码签名证书（未拍板）。MotW 的实测结论见 2026-11-20 会话记录：
  `Unblock-File` 清标记即可运行；这不是文件损坏，别往二进制兼容上猜。
- ⚠️ `.iss` / PowerShell 脚本要 **UTF-8 带 BOM**（英文 runner 上没 BOM 的
  中文按系统代码页解读必乱码）。
- ⚠️ **Inno 6.x 的 `ChineseSimplified.isl` 在 `Languages\Unofficial\`
  子目录**（中文翻译属"非官方维护"批次，新版才移回根目录）⇒ 写
  `Languages\ChineseSimplified.isl` 根路径在 CI 上必挂「文件不存在」
  （ISCC 退出码 1，2026-11-21 实测）。现在 `.iss` 的 `MessagesFile` 走
  `{#LangFile}` 占位，由 ci-windows.yml / win_installer.ps1 按
  「Unofficial → 根目录 → Default.isl（英文兜底）」的查找链传进来——
  **将来再加语言或换版本，别把查找链删了**。
- ⚠️ **`.iss` 注释只能用 `;` 不能用 `#`**（2026-11-21 连挂两轮 CI 才定位）：
  行首 `#` 是 Inno 预处理器（ISPP）的**指令前缀**，`#` 后面不是已知指令
  （define/if/...）＝「Unknown preprocessor directive」⇒ ISCC 在
  **Preprocessing 阶段**就退出码 1（编译阶段一行都到不了）——`# 中文`
  注释行的锅；`#ifndef/#define/#endif` 本身没事。
- ⚠️ **`::error::` 注解每个 step 只保留前 10 条**（2026-11-21 实测：逐行发
  ISCC 输出 ⇒ banner 占满 10 条、真正报错那行被截掉）⇒ 要发就拼成
  **一条多行注解**（换行转义 `%0A`、`%` 转义 `%25`，见 ci-windows.yml）；
  注解从 check-runs 的 annotations API 匿名可读。
- ⚠️ **查 CI 失败日志的路数**：匿名拿不到日志（API 403「Must have admin
  rights」、网页也要登录）⇒ 能看的只有 job 的 steps 列表 + Annotations
  （`/commits/<sha>/check-runs` 匿名可读，但常常只有「exit code N」）⇒
  靠「哪一步挂了 + 本机复现该步」定位（本机有同款环境：C:\gtk、
  CARGO_TARGET_DIR=C:\Users\fwt\t）。

⚠️ **Windows 上的 SSH 走哪条路（阶段 3，用户 2026-11-10 拍板）**：
**PATH 里有 `ssh.exe`（或 `plink.exe`）⇒ 就 spawn 它**（终端里跑的是用户
自己的客户端 ⇒ `~/.ssh/config`、agent、ProxyJump、known_hosts 语义**跟
Linux 版一样**）；**一个都没有**（Windows 默认没装 OpenSSH，它是可选功能）
⇒ 兜底走**进程内 russh**（`backend/shell.rs`：申请远程 pty + 开 shell +
键盘字节直接写进去 + 窗口尺寸用 SSH 的 window-change 告诉远程端）⇒
**不装任何外部程序也能跑**（telnet/串口走「自桥接」＝子进程就是本程序自己；
只有 `raw` 协议还要 `nc`）。
⚠️ **判定要认 `.exe`**：`util::find_program_in_path_win` 依次试
`名字.exe`/`.cmd`/`.bat`/原名 ⇒ 以前只找无扩展名的 `ssh` ⇒ **明明装了
OpenSSH 也说「找不到可用的客户端程序」**（用户 2026-11-08 报的正是这个）。
⚠️ **这条规则已被 2026-11-11 的「连接中枢」取代**：终端**默认并入共享
连接**（一个服务器一条 SSH 连接），并**留了开关**切回 spawn ⇒ 见下面
「⭐ 连接中枢」一节。
⚠️ **阶段 B2（2026-11-13）之后 VTE 也能用进程内 SSH**（**假 pty**
接入：自己开一对 pty，master 交给 VTE、slave 留给我们桥接）⇒
Linux 默认后端现在也能并入共享连接；`PP_TERM_SSH=inproc|spawn`
→ 可强制切换（首选项 →「终端」页 →「终端连接方式」也能切）。
⚠️ **ConPTY 双向都是 UTF-16LE** ⇒ 不转码就满屏乱码、中文打不进去 ⇒
转码在 `src/platform/utf16.rs`（**不带平台门控** ⇒ Linux 上能单测：
`read_decoded` + `Utf16Pipe`，24 条单测 + `examples/utf16_pipe_smoke.rs`
用真实 TCP 管道当 ConPTY 替身）。
⇒ **`conpty.rs` 整个文件是 `#![cfg(target_os="windows")]`** ⇒ Linux 上
编译不到 ⇒ 改它要靠 `bash tools/win_cross_check.sh`（阶段 3 起把
`conpty.rs` 也拉进 Windows 目标的交叉编译检查）。

⚠️ **GTK 版本差异会让同一个 bug 两边表现完全不同**（阶段 C7，用户 2026-11-08
在 Windows 上贴了一屏 GLib 警告）：`gtk::Adjustment::new` 的参数不满足
`lower + page_size <= upper` ⇒ **GTK 直接返回 NULL**（不是只警告）⇒ 之后
每次操作都是对着 NULL 做 ⇒ 满屏 `G_IS_OBJECT` / `GTK_IS_ADJUSTMENT` 警告 +
功能整个失效。⚠️ **新 GTK（Windows 上的 4.24）才有这条断言** ⇒ Linux 上
（GTK 4.18）只是「建出一个参数不对的对象」⇒ 症状轻得多 ⇒ 看着不像同一个
bug。⇒ **教训**：跨平台时**别指望 GTK 帮我们拦非法参数** ⇒ 断言要自己写，
而且要写成「值必须是我们给的那一套」（这样「NULL」与「参数不对」两种坏
都能抓到）。

⚠️ **Windows 上不需要装 MSYS2**（用户 2026-11-08 问）：跑 exe 只要 GTK4 的
DLL；编译要 Rust MSVC + VS C++ 生成工具 + gvsbuild 的 GTK4 + Zig；跑 73 条
契约要一个 `bash` ⇒ **Git for Windows 自带的 Git Bash 就够**（CI 就是用它）。
⚠️ 但 Git Bash **本身就是 MSYS 系的** ⇒ 自带「参数路径自动转换」的毛病。

⚠️ **Windows 特有的三个坑（都在测试/环境侧，不在程序）**（阶段 C6 第 12 轮
CI 实测 ⇒ 详见 `docs/跨平台-构建说明.md` §9.1）：
① **Windows 文件系统大小写不敏感** ⇒ `sw_t.txt` 与 `sw_T.txt` **互相覆盖**
⇒ 读到别的用例的基准 ⇒ **基准文件名不能只差大小写**；
② **Git Bash 自动把 `/xxx` 参数转成 Windows 路径**（`/dev/ttyUSB0` →
`C:/Program Files/Git/dev/ttyUSB0`）⇒ 契约脚本在 Windows 下
`export MSYS_NO_PATHCONV=1` + `MSYS2_ARG_CONV_EXCL='*'`；
③ 会话 fixture 叫 `Demo`、ssh 别名叫 `demo` ⇒ **只差大小写** ⇒ Windows 上
`puttyplus demo` 命中了 PuTTY 会话（C 版同样如此 ⇒ **不是程序 bug**）
⇒ 别名用例用**单独的 fixture home**（只有 `.ssh/config`）。
⇒ 三条都进了 `--selftest` ⇒ **少变量 / 基准撞车 ⇒ 自测立刻报错**。

⚠️ **Windows 的「逐字路径」前缀 `\\?\` 不该出现在界面上**（用户
2026-11-19 报的）：Windows 上 `std::fs::canonicalize` 返回的是**逐字路径**
（`\\?\C:\Users\fwt`）⇒ 本地面板的路径框里就显示成这个 ⇒ **不像 Windows 的
路径**（资源管理器 / cmd 里从来没有这个前缀，用户也删不得）。
⇒ 修法：新增 `platform::localpath::pretty()`（**不分平台** ⇒ Linux 上也能
单测）把前缀去掉（`\\?\C:\x` → `C:\x`；`\\?\UNC\srv\s` → `\\srv\s`；
`\\?\Volume{…}` 之类**去掉就指不到**的**原样**）⇒ 在**三个入口**调用：
① `panel::set_local_cwd`（本地 cwd 唯一变更口）② 启动时恢复
`settings::last_local_dir`（旧设置里存的就是带前缀的）③
`pane::set_cwd_entry`（显示层兜底）+ 目录镜像对话框。
⚠️ **显示层与实际读写的路径要长得一样** ⇒ 别只在一处去前缀。

### ⭐ 真库测试**一律用 aly 上的 postgres**（用户 2026-11-02 明确）

⚠️ **不要在本机装数据库**：本机没有 PG 服务（`pg_isready` 没响应、
`postgresql` 服务 inactive），要真库就上 aly。（AGENTS.md 第 9 条是
"往**用户机器**装东西要先请示"；aly 上本来就有 PG 容器，**用它不等于
在用户机器上装东西**。）

**aly 的环境**（实测，别自己猜）：

| 项 | 值 |
|---|---|
| 别名 | `aly`（`~/.ssh/config` 里 → `182.92.244.132`，user `root`） |
| PG 容器 | `some-postgres`，宿主机 `0.0.0.0:5432` |
| 库 / 用户 / 口令 | `postgres` / `postgres` / `mysecretpassword` |
| 已有表 | `public.demo_users`（3 行：id / name / email / age / active / created_at） |

**跑法**（`examples/db_ui_e2e` 的参数顺序）：
```bash
cargo run --example db_ui_e2e -- 182.92.244.132 22 root 127.0.0.1 5432 \
    postgres postgres mysecretpassword pg
```

⚠️ **端口是 5432 = 跳板机自己的回环**（容器发布到宿主机的那个端口）。
**从外网直连 182.92.244.132:5432 不通**（防火墙超时）——但**应用不需要
外网直连**：`backend/conn.rs` 是**通过 SSH 会话开 direct-tcpip 通道**去连库
⇒ 这里的 `127.0.0.1` 指的是**跳板机**，不是开发机。别在本地开隧道再写
隧道的端口（那是跳板机上的端口，写错了就是"连不上"，第一版就踩过）。

⚠️ **写库范围**：只碰 `id >= 900000` 的探针行 + 自建自删的 `pp_probe_*`
对象；用户自己的 3 行（id 1/2/3）不受影响；中途崩会残留探针对象
（e2e 开头会清 `id >= 900000` 的探针行）。

## ⭐ 连接中枢：一个服务器一条 SSH 连接（2026-11-11 起）

用户拍板的方向：
> 「我们默认情况下 sftp, 端口映射, 数据库管理等等都走通道，
> 　我们可以保证对每个服务器的访问只需要一个连接。」

⇒ **同一台服务器（host+port+user）在整个程序里只有一条 SSH 连接**，
各个功能在它上面开自己的**通道**：

| 功能 | 通道类型 |
|---|---|
| SFTP 文件面板 | `session` channel + `subsystem sftp` |
| 交互终端（进程内） | `session` channel + `request_pty` + `request_shell` |
| 端口映射（`-L`/`-R`/`-D`） | `direct-tcpip` / `tcpip-forward` |
| 数据库工作台 | `direct-tcpip` → 远程 5432/3306 |

⚠️ **SFTP 走 `subsystem` 而不是 `direct-tcpip`**：OpenSSH 默认是
`Subsystem sftp internal-sftp` —— 那个进程**只走 SSH 子系统**、**没有 TCP
端口** ⇒ `direct-tcpip` 连不上。通道类型不同，**底层是同一条连接**。

### 代码在哪

- `src/backend/hub.rs`：**连接中枢**。
  - `hub::runtime()`：**全局 multi_thread tokio 运行时**。⚠️ **必须只有
    一个**：russh 的 `Handle` 绑定在创建它的 runtime 上 ⇒ 跨 runtime 用不了
    ⇒「一条连接多方共用」的前提是各方同 runtime。⚠️ **必须 multi_thread**：
    SFTP worker 的命令循环是 `Runtime::block_on`（阻塞线程等命令）⇒
    current_thread 会被独占 ⇒ 多面板没法共用。
  - `hub::ServerKey`：**复用粒度** = `host+port+user`（**归一化过**：主机名
    大小写/空白、端口 0、空用户 ⇒ 同一个服务器不会因为写法不同被当成两台）。
  - `hub::acquire(key, creds)`：**拿（或建）一条共享连接**。⚠️ **不管调用方
    在哪个 runtime 上，连接都建在全局 runtime 上**（否则那条连接会跟着
    调用方的 runtime 一起死，别的使用者莫名断线）。
  - `hub::SharedConn`：会话 + 远程转发登记表 + **进程内转发规则集（按来源
    分组）**。
  - **引用计数**：最后一个使用者放手才断（面板关了但终端还在用 ⇒ 不断）。
- `src/backend/conn.rs`：`SftpBackend` 持有**共享连接**（不再自己建一条）；
  `close()` **只关 SFTP 通道、不断连接**；`connect_with_source()` 指定转发
  规则的来源；`open_sftp_session()` 在既有会话上开 SFTP 通道。
- `src/panel/worker.rs`：面板 worker 改用**全局运行时**（命令循环改成
  「处理完再挂下一条阻塞任务」⇒ 退出时不留挂着的任务）。
- `src/term.rs`：进程内 SSH 走 `hub::acquire` ⇒ 终端与面板共用一条连接。

### 转发规则挂在**连接**上，不挂面板

⚠️ **关掉文件面板不会把端口映射一起停掉**（映射是会话级功能）。
⚠️ **规则按来源分组**（`SharedConn::forwards` 是
`HashMap<来源, Vec<FwdEntry>>`）：同一台服务器可能被**好几个连接条目**引用
（不同名字、不同转发规则）⇒ 共用一条连接后，后连的那个不能把前一个的规则
清掉 ⇒ 各来源只覆盖自己那一份。来源 = 连接条目名（`conn::fwd_source`）。
⚠️ **停规则要等监听端口真释放**（`ActiveForward::wait`）：`abort()` 是异步
取消 ⇒ 端口还占着 ⇒ 紧接着重新 bind 同一个端口必撞 EADDRINUSE。

### 终端走哪条路（开关）

⚠️ **用户 2026-11-11 拍板**：终端**默认并入共享连接**，但**留一个开关**切回
spawn（首选项 →「终端」页 →「终端连接方式」，或环境变量
`PP_TERM_SSH=inproc|spawn`）。
⚠️ **并入的代价**：终端**不走用户自己的 ssh** ⇒ `~/.ssh/config`
（ProxyJump 等）不生效 ⇒ 需要的话切回 spawn。
⚠️ **后端不支持 ⇒ 退回 spawn**（不是报错）。
✅ **阶段 B2（2026-11-13）之后**：VTE 也能用进程内 SSH（**假 pty**
接入）⇒ **Linux 默认就是并入共享连接**（终端 + 文件面板 + 端口映射 +
数据库工作台 = 一台服务器一条 SSH 连接）。
⚠️ **代价**：并入后终端**不走用户自己的 ssh** ⇒ `~/.ssh/config`
（ProxyJump 等）、ssh-agent **都不生效** ⇒ 需要的话切回 spawn
（首选项 →「终端」页 →「终端连接方式」，或 `PP_TERM_SSH=spawn`）。
⚠️ **判定必须与「转发由谁承接」用同一个函数**（`term::use_inproc_ssh()`）⇒
否则会出现「终端没 spawn ssh、转发却发给了 ssh」的空转。
⚠️ **「会话起于何时」（`TermInner::spawn_wall`）两条路都要在
`spawn_term` 开头就记**：面板的**目录跟随轮询**靠它找远端那个 shell
（远端 `ps` 里按 pts + 启动时间匹配）⇒ 不记 ⇒ 轮询**整个不跑**
（`follow_poll_cb` 见到 0 就跳过）⇒ 面板永远跟不上终端的目录。
⚠️ **不能等会话真的起来再记**：进程内 SSH 是**异步**建连的 ⇒ 等它建好
时上层早就把 `spawn_time()` 取走了（拿到 0）⇒ 面板那边的值永远是 0
（阶段 B2 实测踩到；Windows 上一直有这个问题）。

### 怎么验

```bash
cargo run --example hub_share_smoke        # 中枢本体：复用 / 多通道 / 来源分组 / 引用计数
PP_TERM_SSH=inproc PP_TERM_BACKEND=ghostty \
  xvfb-run -a cargo run --example hub_shared_gui_smoke   # 端到端：终端 + 面板 = 1 条连接
xvfb-run -a cargo run --example vte_inproc_smoke        # 阶段 B2：VTE 后端 + 进程内 SSH
```
⚠️ 三个冒烟都要**本机测试 sshd 在 127.0.0.1:2233**（公钥认证）。

## ⭐ 侧边栏：主窗口左栏 = [连接 | 文件]（阶段 177–181，2026-11-27）

**用户拍板的两条**：
1. 侧边栏做在**主窗口左栏**（不是浮窗、不是可拖走的格子）⇒ 跨连接固定、
   **不会被拖走**、欢迎页也有连接列表；⇒ 阶段 146「文件面板可拖成独立格」
   **作废**。
2. **折叠 = 整栏收起**；**展开时回到上次看的页签**（`gtk::Notebook` 天然保持
   `current_page` ⇒ 实现上只需在冒烟里钉住这个行为）。

**代码**：`src/sidebarhost.rs`（`SidebarHost` = `gtk::Notebook` 两页：
`PAGE_CONN=0` / `PAGE_FILES=1`）⇒ 主窗口左栏挂 `host.root`；
`Tabs` 只存**弱引用** `sidebar_host`（引用环红线）⇒ `set_sidebar_host()` /
`sync_sidebar_files()`（按「当前连接」换人：文件面板是**每会话一个**）。
- ⚠️ **GTK4 一个 widget 只能有一个父级** ⇒ 挂新页签前**先摘旧槽位**
  （`show_files()` 就是这么写的）⇒ 计划里的「过渡态」（同时挂两处）**不成立**。
- ⚠️ **连接管理不做第二套 CRUD**（阶段 77a/77b，审计 P1-1）⇒ 侧栏「连接」页
  原封不动搬进**已有的会话树**，不复制。
- ⚠️ **宽度两套合一**：沿用 `settings::sidebar_width()`（默认 **340**，
  clamp 150–**420**）；`sftp_pane_pos` 的读写函数**保留但不再写**（老设置
  文件里还有那个键）。上限 `SIDEBAR_MAX_FRAC=0.45` / `SIDEBAR_MAX_PX=520`。
- ⚠️ **语言切换会重建外壳** ⇒ 重建后必须 `tabs2.set_sidebar_host(&host_new)`
  ⇒ 否则文件面板回不来。
- ⚠️ **老布局兼容**：`SlotKind::Files` 枚举与 `from_str` **必须保留**（老布局
  文件里存着 `"files"`）⇒ `layout/persist.rs` 的 `strip_files()` 只摘「本来含
  Files 且剥完为空」的叶子（**空叶子要留着**——它是提示格，删了会白屏）。
- ⚠️ **「视图 → 显示文件面板」语义变了** = 「把侧边栏切到『文件』页」
  （文件面板一直都在）。

**怎么验**：`cargo run --example sidebar_tabs_smoke`（13 条断言，已进 CI 的
「GUI 冒烟」名单）；计划与决策记录见 `docs/SIDEBAR_PLAN_2026-11-27.md` §8/§9。

- ⚠️ **组头（kind==0）的右键菜单可能是空的 ⇒ 弹出来「一小块什么都没有」**
  （用户 2026-12-17 报：「在『自定义』上点右键，出现的菜单**只高度很小的一块**，
  什么都看不见」）：`row_menu_items()` 里**组头只有「最近」组有动作**
  （「清空最近连接」）⇒「自定义」「ssh config」组头的清单是**空的**；而
  `show_row_menu()` 以前照旧 `pop.popup()` ⇒ GTK 画出一个**高 24 像素**、
  **0 个项**的空壳。⇒ **清单为空就不弹**（顺手 `pop.popdown()` 收掉上一次
  可能还开着的）⇒ 守门在 `examples/sidebar_groupmenu_smoke.rs`（**已进 CI 名单**）。
- ⚠️ **组头名字存的是中文原文**（COL_NAME）⇒ 显示层自己 `tr_dyn` 翻译
  ⇒ 组名是**识别用的键**（右键菜单靠它认组）⇒ 必须与界面语言无关
  ⇒ 传 `tr("自定义")` 是错的（英文界面下 COL_NAME 变成 "Custom" ⇒ 认不出来）。

## 堡垒机场景：回环目标不查 known_hosts（2026-11-11 记）

**症状**（用户 2026-11-11 报）：在堡垒机上**分屏失败** —— 分屏的那个终端报

```
WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED!
Offending ED25519 key in /home/fwt/.ssh/known_hosts:351
  remove with: ssh-keygen -f '/home/fwt/.ssh/known_hosts' -R '[127.0.0.1]:38863'
Host key for [127.0.0.1]:38863 has changed and you have requested strict checking.
Host key verification failed.
```

⇒ 退出码 **255** ⇒ **分屏开不出来**。第一次开终端没事，分屏就报。

### 根因

- 堡垒机在**本地开一个随机端口**，我们连的就是那个端口 ⇒ 目标恒是
  `127.0.0.1:<随机端口>`；
- 堡垒机的隧道**按访问轮换主机密钥**；
- OpenSSH 的 known_hosts 是按 **`[host]:port`** 记的。

⇒ 同一个端口第二次连就是**另一把 key** ⇒ OpenSSH 直接**硬失败**。

⚠️ **为什么「第一次开终端不报」**：那条端口在 known_hosts 里**还没有条目**
⇒ `accept-new` 当成新主机收下（"Permanently added"）⇒ 连上了；分屏时
条目已经在了 ⇒ 对不上 ⇒ 硬失败。

⚠️ **为什么之前用 plink 不报**：PuTTY 的主机密钥缓存**只按主机名**
（**不分端口**）⇒ 随机端口不影响它；而且 plink 是**询问**（y/n）不是
**硬失败** ⇒ 用户答一次 y 就过去了。

### 三条路本来就不一致（这才是真 bug）

| 路 | 之前的做法 | 对不对 |
|---|---|---|
| SFTP / 进程内（russh） | `backend::conn::is_loopback` ⇒ **回环直接放行** | ✅ |
| C 版 | `sftp_backend.c` 里也是**回环跳过** | ✅ |
| **终端 spawn（OpenSSH）** | 一律 `StrictHostKeyChecking=accept-new` | ❌ **漏了** |

⇒ 修法：spawn 那条路对**回环目标**也把 known_hosts 置空
（`term::loopback_host_key_opts`）⇒ 三条路一致。

### 实测（`examples/loopback_hostkey_smoke.rs`）

| 方案 | 结果 |
|---|---|
| 现状（accept-new + 用户 known_hosts） | **硬失败 255** |
| **`UserKnownHostsFile=/dev/null` + `GlobalKnownHostsFile=/dev/null`** | **连上 0**（只多一行 "Permanently added"，无害） |
| `StrictHostKeyChecking=no` | 连上了，**但照样刷那句吓人的 CHANGED** ⇒ ❌ 不是解法 |

⚠️ **两个 `/dev/null` 都要给**：只置 `UserKnownHostsFile` 的话，
`/etc/ssh/ssh_known_hosts`（全局）里若有该主机的条目仍会被查到。

⚠️ **别用 `$HOME` 定位 known_hosts 做测试**：OpenSSH 找 home 目录用的是
`getpwuid()`（passwd 条目），**不看 `$HOME`** ⇒ 设了也没用（踩过一次：
投毒文件根本没被读到，两步都绿 ⇒ 差点以为测对了）。

⚠️ **插 `-o` 必须插在 `--` 之前**：`--` 之后全是**远程命令** ⇒ 插在后面
ssh 根本不当选项看（拿它去跑远端命令 ⇒ 失败原因变成「远端命令出错」，
**测的就不是主机密钥那件事了**）。也踩过一次。

## 上传时界面整体卡死：根因与修法（2026-11-11 记，做任何带进度/动画的活都得读）

**症状**（用户 2026-11-11 深夜报）：堡垒机上上传 1GB 文件（8Mbps）⇒ 界面
**完全卡住**（终端、菜单都点不动），进度停在 2%，很久后突然跳到 80%，然后
才恢复。

### 根因 ①：整表重画（主因）

昨晚的呼吸动画每 60ms 对**整棵文件列表** `view.queue_draw()`，每个进度 tick
（每 64KB）又 `queue_draw()` ⇒ 每个可见行都要新建 Pango 布局 + 量文字宽度。

**实测数字**（`examples/xfer_stall_smoke.rs`）：

| 场景 | 主线程单次 iteration |
|---|---|
| 面板**没真正显示**（GTK 跳过绘制） | 12ms（**假数字**） |
| 面板挂到窗口、真正画出来 | **59ms** |
| 修复后稳态 | ≤16ms |

⇒ **成本几乎全在「整棵列表重画」**，不在网络、不在 SFTP。

⚠️ **测绘制成本必须 `win.present()`**：面板没挂到窗口时 GTK 根本不画 ⇒
测出来的 12ms 是假的（这个坑踩过一次）。

⇒ 堡垒机的远程桌面再乘一个 X 往返 ⇒ GTK 主循环被拖死（**菜单也卡**）⇒
积压的事件一起回放 ⇒「2% 突然跳到 80%」。

### 根因 ②：传输与面板请求挤同一条 SFTP 通道

SSH 的**通道窗口是每通道一份** ⇒ 大文件上传吃光它那条通道的窗口 ⇒ 服务端
连目录列表都回不来 ⇒ 刷新/预检/目录跟随全排在上传后面。

⇒ `backend/conn.rs` 新增 `transfer_backend()`：传输**另开一条 `subsystem
sftp` 通道**（**同一条 SSH 连接** ⇒ 不多认证、不多 TCP ⇒ **守住「一台服务器
一条连接」这条硬约束**）；老服务器开不出来就退回共用那条。

### 修法

- `panel/pane.rs`：`set_progress`/`set_terminal`/`tick_fade` **不再**
  `pane.view.queue_draw()` —— `model.set` 已经让**那一行**变脏 ⇒ GTK 只重画
  那一行；新增 `repaint_xfer_rows()`（只把 `COL_XFER==true` 的行标脏）与
  `queue_draw_full()`（整表重画的**统一入口** + 计数 `Pane::full_redraws`）。
- `panel/mod.rs`：`sync_xfer_anim`（60ms 动画帧）改调 `repaint_xfer_rows`。
- `panel/worker.rs`：**进度事件限流 100ms** —— 数字仍然**每次**写进
  `shared`（不丢进度），只是 UI 通知变稀 ⇒ 与网速解耦（100Mbps 下本来能到
  195 次/秒）。

### 断言怎么写（这轮最值钱的一条）

**别**断言「我们自己调了几次 `queue_draw`」⇒ 改回整表重画照样绿。

**要**断言**与实现无关的外部量**：数**单元格实际绘制次数**
（`panel/namecell.rs` 的 `draw_count()`）⇒ 按「每秒 ≤40 次」卡。

实测：**5727 次 → 39 次**（147 倍）；整表重绘 4 次/上传。

⚠️ **新断言必须先反向验证**：把 `sync_xfer_anim` 临时改回
`p.view.queue_draw()` ⇒ 5727 > 上限 694 ⇒ 退出码 101 ⇒ 断言真抓得住
（随后已恢复修复版）。

### 冒烟

- `examples/xfer_stall_smoke.rs`：限速 TCP 代理 + 真实上传 + 量主线程阻塞
  与定时器抖动（三条断言）。
- `examples/xfer_pulse_smoke.rs`：呼吸动画的像素差 —— ⚠️ **呼吸相位按时间
  算** ⇒ 只截两张图比像素会**随机翻红**（0.00027~0.00154）⇒ 改成
  `max_diff_over_cycle()`：扫完一个 1.6 秒周期取相邻差的最大值。

⚠️ **「失败要出现在最显眼的地方」**（用户 2026-11-19 报的）：远端账号不在
docker 组 ⇒ 容器页只在**底部一行小灰字**里写「当前账号没有访问 Docker 的
权限」⇒ 界面上是「**一张空表 + 角落一行小字**」⇒ 用户根本看不出是自己没
镜像。⇒ 修法（阶段 135）：① 镜像/卷/网络三页**也挂大号错态**（以前只有
容器页有）② **没权限 ⇒ 弹模态对话框**（说清「怎么办」），**每个连接只弹
一次** ③ **分类顺序**：后端那句「连不上远程的 Docker（服务没起，或当前账号
没权限）」**同时含「连不上」与「权限」** ⇒ 先认「守护进程没起」⇒ 否则会
**弹一个错的对话框**给用户。
⚠️ **「只弹一次」不能变成「每次行为不一致」**（用户 2026-11-19 明确）：
第一次只弹框、后面不弹 ⇒ 用户会诧异 ⇒ **页面上的大号错态一直都在** ⇒
每次点「容器」看到的都一样。
⚠️ **测试钩子必须走真路径那条**（否则把真路径删了测试照样绿 ⇒ 等于没测）：
`dockerui::seg_failed` 同时被消息循环与 `set_seg_error_for_test` 调用。

⚠️ **编辑器页签要标出「文件在哪台机器上」**（用户 2026-11-19 提的）：页签上
只有**文件名** ⇒ 「ntluser.ini」是远程的还是本机的分不出来 ⇒ 页签头挂两个
小图标：**位置**（远程＝`network-server-symbolic` / 本地＝`computer-symbolic`）
＋ **模式**（可编辑＝铅笔 / 只读＝文档）。⚠️ **图标名必须是主题里真有的**
（写错一个字母就是「缺图」）⇒ 两个名字都钉在单测里。

⚠️ **编辑器要能停靠在多个位置**（用户 2026-11-19 提的；第二个例子：「容器界面
打开 docker compose 文件，我也希望它可以停靠在多个位置，现在的位置是定死的，
有时候会不方便」）：以前打开文本文档是**与终端同窗上下分**（阶段 107 的默认家）
⇒ 用户要回到**与 term 并列的 tab**，而且那个 tab 要**能自由停靠**（VS Code 式）
⇒ 问卷里选了 **B 轻量档**：**主栏 / 底部 / 侧栏（左右分栏）**三处。
- **默认打开 = 主栏页签**（与终端并列）⇒ 内容是「编辑器」。
  ⚠️ **阶段 178 之后**：文件面板**搬去了主窗口的侧边栏**（页签 [连接 | 文件]）
  ⇒ 这一页左边那一格**恒为空**（原来阶段 121 的「文件面板｜编辑器」形态
  已作废）。
  ⚠️ **侧栏页不带文件面板**（这里说的是**编辑器停靠的左右分栏**，不是主窗口
  那个侧边栏 —— ⚠️ **两个「侧栏」不是一回事**，别混）。
- `EditorPlace { Main, Bottom, Side }` **取代** `EditorPage.docked: bool`
  （三处 ⇒ 位置本身成了数据）；`editor_is_docked()` 保留兼容（= Bottom）。
- 布局：`root(Overlay) → work(Paned H) → [main_group(Overlay[nb,+按钮]), side_box]`。
  ⚠️ **侧栏没页就整块藏起来**（`work.set_position(0)`）⇒ 用户没往侧栏拖东西时
  界面跟以前一模一样（不占地方）。
- 拖放落点：**左右各 22% ⇒ 开/换侧栏**，**中间 ⇒ 回主栏**；**页签栏那一段
  仍归 `attach_undock_target` 管**（GTK 先问**最里层**的控件 ⇒ 落点归它，
  `attach_work_target` 只管内容区与边缘）。
- ⚠️ **GTK4 Notebook 按下页签就切页** ⇒ `attach_editor_drag` 的 drag-begin
  **只在 `place == Bottom` 时**才切回终端页（否则会把正在拖的主栏页签藏起来）。
- ⚠️ **侧栏在左边 ⇒ Paned 的两个孩子对调** ⇒ **终端整块挪到右边**（宽度不变）。
  这是 VS Code「把编辑器组拖到左边 ⇒ 其余组右移」的同一套几何。
- ⚠️ **新冒烟要进 CI 的「GUI 冒烟」名单**（`.github/workflows/ci.yml`）：
  `editor_dock_smoke`（三停靠位）＋ `docker_perm_smoke`（弹框 + 大号错态）
  —— **都不连服务器** ⇒ 跑得快、不挑环境。
- ⚠️ **截图前要把窗口置顶**（`fileedit_panel_smoke`）：连接失败弹的模态框会
  **盖住页签栏** ⇒ 截图里页签头看着像「没文件名」（控件树其实是对的）⇒
  `shot()` 里加 `xdotool windowraise`（**CI 没装 xdotool ⇒ 找不到就跳过**）。

⚠️ **compose 文件打开时，文件面板要跳到项目目录**（用户 2026-11-19：
「点击『编辑compose文件』……sftp最好能跳转到docker-compose.yml文件所在
目录」）：编辑器在**主栏页签**里（阶段 137 的默认）⇒ 它左边那个文件面板
（**会话级的同一个 widget**）要**跳到 docker-compose.yml 所在目录**并
**选中那个文件** ⇒ 用户看到的是「**项目文件树 ｜ compose 编辑器**」，
一眼看到编辑的是哪个文件。
- ⚠️ **目录取「compose 工作目录」优先**（容器标签
  `com.docker.compose.project.working_dir` ⇒ 那**就是** compose 文件所在
  目录）⇒ 取不到才退回从文件路径推。
- ⚠️ **打开 compose 不要再抢终端页的底部编辑区**（那是**阶段 113 的老
  做法**：那时编辑器住在编辑区里 ⇒ 编辑区得跟着当前页走；阶段 137 之后
  编辑器是**自己的页签** ⇒ 再搬只会把用户终端页的编辑区抢走）。
- ⚠️ **没连上 ⇒ `goto_remote_dir` 是安全的空操作**（返回 false、不改
  cwd、不留「待选中」的脏状态）⇒ 不会因为点一下就弹「读取远程目录失败」。
- ⚠️ **测试要走真路径**：逻辑放在 `dockerui::open_compose_path`（**公开**
  的）⇒ 冒烟调的就是生产那条路（复制一份逻辑到测试里 ⇒ **那种测试是
  假的**）。

⚠️ **容器页里「点项目」和「点容器」要显示不同的东西**（用户 2026-11-19：
「点击容器显示的内容应该是容器自己的，而不是其他 compose 项目的」）：
**点项目行 ⇒ 只显示那个项目的 compose 内容；点容器行 ⇒ 只显示那个容器的
详情**（不该在旁边挂着别的 compose 项目）。
- ⚠️ **根因**：`proj_root`（项目详情块）是 `detail.root`（容器详情块）的
  **兄弟**（在 sub-tab stack **之外**）⇒ 不显式藏起来，它在**每个**页签都
  露着 ⇒ 选一个独立容器时看到的还是上一个项目的 compose。
- ⇒ `cursor_changed` 的**容器行分支**里要 `proj_root.set_visible(false)`
  ＋ 清空 `selected_project`（不然 `apply()` 刷新时又会把项目详情拉回来）。

⚠️ **容器文件页要瘦**（用户 2026-11-19：「文件、目录之类的要有图标吧，
不然看不出来是啥」「权限好像一般没有说还要翻译成汉语的」「大按钮、框框
占太多空间」）：
- **图标**：名称列前面加一条**窄图标列**（目录 `folder-symbolic` / 文件
  `text-x-generic-symbolic` / 链接 `insert-link-symbolic`）⇒ 顺带**去掉
  「类型」列**（图标已经表达了 ⇒ 省下的宽度给文件名）。
  ⚠️ **`CellRendererText` 没有 `icon-name` 属性** ⇒ 图标必须用
  `CellRendererPixbuf`（跟文件面板 `pane.rs` 同一套路）。
  ⚠️ **图标名必须是 Adwaita 真有的**（实测 `emblem-symbolic-link-symbolic`
  在 Adwaita 里**不存在** ⇒ 文件面板的软链图标一直是「缺图」⇒ 阶段 140
  一并改成 `insert-link-symbolic`）。
- **权限**：**不翻成中文**（用户明说）⇒ 原样给 `drwxr-xr-x` ⇒
  权限列从 250px 收到 110px。
  ⚠️ **这条推翻了 UI 审查 D11**（「权限翻成中文」）⇒ 单测
  `权限串翻成中文` 要改成 `权限列用通用写法不翻成中文`。
- **工具条**：两行（路径行 ＋ 按钮行）**合并成一行**，按钮全是**纯图标**
  （文字挪进 tooltip）⇒ 跟文件面板的工具条同一口径。
  ⚠️ 纯图标按钮**必须有 tooltip**（不然可访问名称也没有）⇒
  `crate::a11y::watch_tooltip(&b)`。
- ⚠️ **docker 的原话要换成「说人话」**：有些镜像**没有 `ls`** ⇒ 原话是
  `OCI runtime exec failed … "ls": executable file not found in $PATH`
  ⇒ 用户看不懂 ⇒ `files_err_zh` 把它换成「这个容器里没有 ls 命令 ⇒ 列不了
  目录。换个带 ls 的镜像，或者用「终端」页进容器自己看。」

⚠️ **主栏页签栏那个「＋」的菜单里要有「容器…」**（阶段 141，用户 2026-11-20：
「左上角这个图标点开后的菜单，增加『容器』，或者就直接不要这个菜单了，把图标
直接放在这栏上，做个小工具栏？」）。
- ⚠️ **选了「菜单里加一项」**，**没有**改成图标工具栏。三条理由（别再改回去）：
  1. **语义天然一致**：容器页本来就是**主栏里的一个页签**（`dockerui::mount`
     ⇒ `add_page_icon_kind(…, PageKind::Docker)`）⇒ 跟终端页、数据库页同类。
  2. **不拆掉已有收敛**：阶段 68 / 审计 P1-2 已把「新建」的**所有入口**收敛
     到一张表 `NEW_ITEMS`、动作实现只有一份 ⇒ 改成硬编码图标工具栏 = 多一份
     实现（当年 P1-2 的结论正是「各写各的 ⇒ 用户以为功能不一样」）。
  3. **工具栏方案在这个位置有硬伤**：这些图标都是**会话级**的（只在当前这条
     连接里有效）⇒ 用户切到别的连接页签就失效 ⇒ 要么变灰（「为什么有时候点
     不动」），要么一直亮着（点了没反应更糟）；而且那个「＋」是**浮**在页签
     栏右端、不占布局宽度的 Overlay ⇒ 再摆 2–3 个图标会顶到页签标题。
- **实现**：`NEW_ITEMS` 加一项 `{icon: "package-x-generic-symbolic", label:
  "容器…", action: "docker", scope: NewScope::Session}`；`newmenu::run_in_ctx`
  加 `"docker"` 分支 ⇒ `panel::on_open_docker(st)`；`NewCtx::allows` 把
  `"docker"` 算「要有会话」（没会话时**置灰**，不置灰就是「点了没反应」）。
- ⚠️ **图标只能用 Adwaita 真有的**：`docker-symbolic` 来自 docker-icon-theme
  包 ⇒ 大多数系统**没装** ⇒ 显示成「缺图」⇒ 用 `package-x-generic-symbolic`。
- ⚠️ **「连接」菜单里的「容器…」保留**（跟「数据库…」/「新建数据库连接…」并存
  是既有惯例）。

## SSH 连不上的提示 ＋ 每条连接各自的本地目录（阶段 154 记，2026-11-23）

用户原话两条：「每次打开软件会记住本地目录，现在希望能记住**每个连接**的本地目录」
＋「**ssh 登录超时退出，界面上应该能有提示**」。

### 一、每条连接各自的本地目录

- **全局那份**（`settings.ini` 的 `[navigation] local_dir`）**保留**，当**兜底**
  （没给这条连接单独记过时用它）⇒ **老行为不丢**。
- **每条连接那份**：`[conn_local_dirs]` 段，**键 = 会话键**
  （`ConnOptions::session_key()`：连接名优先，否则 `host:port`）
  ⇒ 与布局持久化（阶段 147）、会话级覆盖**同源** ⇒ 别另造一套键。
- ⚠ **写入口只有一个**：`panel::set_local_cwd`（本地 cwd 的唯一变更口）
  ⇒ `remember_local_dir_for` ⇒ `settings::set_local_dirs`
  （**一次落盘**写两处，别写两遍）。
- ⚠️ 旧设置里存的是 Windows 的**逐字路径**（`\\?\C:\Users\fwt`）⇒ 恢复时
  仍然要 `localpath::pretty()`（阶段 134 的规矩，见上面那条）。

### 二、SSH 连不上 ⇒ 界面要提示（两条路都得管）

- **进程内 SSH**（Linux 默认）：弹框改成 `dialogs::show_error_with_retry`
  （**带「重试」**）＋ **终端里也留一行**（那扇窗格本来是空的 ⇒ 弹框被忽略
  时用户就什么都没看到）。
- **外部 ssh/plink**（Windows 默认 / 用户切回 spawn）：**从屏幕文字里认
  ssh 自己打的那行报错** ⇒ 同样弹框 ＋ 重试。
- **原因分类**在 `src/sshfail.rs`（超时 / 认证 / 网络 / 不知道）
  ⇒ **关键词表要中英文都收**（错误文本随界面语言变，ssh 自己的报错是英文）。
- ⚠️ **认 ssh 报错只认行首特征**（`ssh:` / `plink:` / `fatal error:` /
  `unable to connect to`）＋ 行内特征（`host key verification failed` /
  `permission denied (publickey`…）⇒ 用户自己的输出里出现
  「Connection refused」**不该**被当成「SSH 连不上」。
- ⚠️ **中文别只认「认证」**：配置错误（「认证方式是『只用指定的私钥文件』」）
  里也有「认证」两个字 ⇒ 认得太宽会把**配置问题**说成**密码错了**。

### ⚠⚠ 别拿子进程退出码当「失败原因」的判据（实测，VTE）

- VTE 的 `child-exited` 信号给的是 **waitpid 的原始状态**（退出码 N ⇒ `N<<8`）
  ⇒ 要自己折算（`sshfail::exit_code`）。
- ⚠ **子进程秒退时那个信号要么不来、要么给 0**（实测：`sh -c 'exit 7'` 秒退 ⇒
  信号压根不响；ssh 连不上（也是秒退）⇒ 应用里拿到的是 **0**）
  ⇒ 「ssh 连不上」这种**最快的失败**恰恰是退出码最靠不住的时候
  ⇒ **判据要看它自己打的字**，退出码 255 只作兜底。
- ⇒ 顺带：以前终端里那句「会话已结束（**状态码见上**）」——**码压根没显示**
  ⇒ 现在真显示（非 0 时）；**码是 0 时不显示**（那个 0 可能是假的 ⇒ 不撒谎）。

## 容器页改成一张满高的列表 ＋「操作」列（阶段 155 记，2026-11-23）

用户原话：「容器页面，**不要下面的那部分了**，整个页面都改成列表，下面那些都通过
**弹窗**展示。去掉**详情列**，没啥用。去掉 **CPU 和内存**列。放个**操作列**，
把所有目前涉及的按钮都放在操作列，**用图标按钮**。」

### 一、页面形态

- **竖向 Paned 撤掉** ⇒ 容器页 = 工具条 ＋ **一张满高的列表**（以前下半区是
  详情区）。
- 详情（概览 / 日志 / 监控 / 文件 ＋ compose 项目详情）搬进**一扇常驻的弹窗**
  ⇒ **建一次、复用**，关掉只是**隐藏**（控件状态不丢）⇒ 点「操作」列里的
  **💡**（详情）打开。
- ⚠️ **弹窗必须挂父窗口**（`set_transient_for`）⇒ 不然可能落在主窗**后面**
  （UI 审查 D19 的老坑）。
- ⚠️ **关掉弹窗 ⇒ 回概览页** ⇒ 日志 / 监控两条流自动停（不然远端一直挂着
  `docker logs -f` / `docker stats`）。
- ⚠️ **关掉容器页签 ⇒ 弹窗也要关**（否则屏幕上留着一扇孤儿窗）。

### 二、「操作」列（图标按钮）

- GTK4 **没有 `GtkCellRendererWidget`** ⇒ 单元格里放不下真 widget ⇒ 自己画
  （`src/panel/actioncell.rs`：跟 `pillcell` / `namecell` 同一套路）。
- ⚠️ **命中判定自己算**：`TreeView::path_at_pos` 给的 **`cell_x` 是格内坐标**
  （相对列的左边缘，**实测确认**）⇒ `cell_x / 槽宽` = 第几颗图标。
- ⚠️ **GTK4 没有 `button-press-event` 信号** ⇒ 用 `GestureClick`（按钮 1 ＋
  **捕获阶段**）⇒ 命中图标时 `set_state(Claimed)` 独占这次点击
  （`gtk4-rs` **没暴露** `gtk_gesture_single_claim()`）。
- ⚠️ **双击图标会顺带触发表格的「激活」（进 shell）** ⇒ 记下点图标的时刻，
  激活时看一眼（太近就跳过）。
- 图标集合：**容器行 5 颗**（详情 / 进容器 / 启动 / 停止 / 重启）、
  **compose 项目行 6 颗**（详情 / 编辑 / 启动 / 停止 / 销毁 / 重建）。
- ⚠️ **可用性看 `COL_RAW_STATE`**（docker 的**原始**状态），不是界面上的中文
  标签（英文界面下文字会变 ⇒ 不能拿它判断）。
  项目行有**三态**：`running`（全在跑）/ `exited`（全停了）/ `mixed`（一半在跑）。
- ⚠️ **写操作仍然二次确认**（启停 / 销毁 / 重建）⇒ 别把确认逻辑省掉。

### 三、模型列号 ≠ 视图列下标

- ⚠️ **CPU / 内存 / 详情三列退役** ⇒ 视图下标跟模型列号**不再相等**
  ⇒ 建列时**必须按模型列号绑属性**（`col.add_attribute(&r, "text", model_col)`），
  别再拿循环下标当模型列号。
- 「操作」列**没有模型列** ⇒ 图标是**现算**的（`cell_data_func` 读
  `COL_KIND` + `COL_RAW_STATE`）。

### 四、测试

- ⚠️ **单测里绝不许建 GTK 对象** ⇒ `ActionCellRenderer` 的绘制只能靠冒烟验。
- 新的 CI 冒烟：**`examples/docker_actioncol_smoke.rs`**（**不连远端** ⇒ CI
  跑得动）⇒ 列退役 ＋ 图标集合 ＋ 图标名在主题里真的存在 ＋ 按状态决定
  启停能不能点 ＋ 点「详情」开弹窗 ＋ 点「停止」有二次确认。
- ⚠️ **界面组（不连远端）灌的假数据会被后台的真实刷新换掉** ⇒ 按名字查行
  会查不到 ⇒ 断言**偶发红**（实测：截图多花 1 秒就红了）⇒ 写操作那几步用
  **`dispatch_action_for_test`**（不查模型）。

## 容器页「操作」列的两个坑：命中差一行 ＋ 弹窗关不掉（阶段 156 记，2026-11-23）

用户原话（两条）：
- 「操作列点详情按钮，**弹出对话框没法关闭**」；
- 「在 docker compose 项目后面显示的是**编辑**按钮，但点击之后弹出的是
  **term 窗口**，应该是和容器搞混了，因为容器第二个操作按钮就是 term」。

### 一、命中判定**必须换 bin window 坐标**（阶段 156 记）

- ⚠️ **`TreeView::path_at_pos` 收的是 bin window 坐标**（**不含列头**），
  而**手势 / tooltip 给的是 widget 坐标** ⇒ **必须先换算**
  （`view.convert_widget_to_bin_window_coords(x, y)`）—— GTK 官方文档原话：
  「Widget-relative coordinates must be converted using
  `gtk_tree_view_convert_widget_to_bin_window_coords()`」。
- ⇒ **不换算就整体差一行**。⚠️ 而且**错得很隐蔽**：列头 25px ≈ 行高 27px
  ⇒ 点在**行首**时误差又落回同一行（**看不出来**），点在行的**下半部分**
  才会**点到下一行** ⇒ compose 项目行的**第 2 颗（编辑）**⇒ 命中它下面
  那个容器行的**第 2 颗（进容器）**⇒ **弹出 term 窗口**。
- 老坑早就有：`src/panel/pane.rs` 的右键、`src/panel/dbtree.rs` 的右键
  **都换算过** ⇒ 容器页这三处（`hit_action_column` / 右键 / 文件页 tooltip）
  **漏了** ⇒ 阶段 156 补上。
- ⚠️ **反过来的坑**：**测试里自己算的坐标基准也得对**。要用
  **`view.cell_area(path, column)`**（GTK 文档：这块矩形**等价于**传给
  `gtk_cell_renderer_render()` 的 `cell_area` ⇒ **就是图标画出来的那块**）
  换算回 widget 坐标 ⇒ 再按**槽宽**算第几颗 ⇒ **别自己扫行高**
  （扫出来的是行首 ⇒ 差一行的误差又落回同一行 ⇒ **测不出来**）。

### 二、会话级弹窗：必须有**显式关闭入口**，且**只隐藏不销毁**

- ⚠️ **普通 `gtk::Window` 没有自带标题栏**（项目自己的主窗口 / 编辑器窗口
  都是**显式** `set_titlebar(HeaderBar)` 才有的，见 `src/main.rs:189`、
  `src/panel/fileedit.rs:1126`）⇒ 弹窗里**必须**自己放一个**「关闭」按钮**
  （容器详情 / 项目详情**各一个** —— 一个 widget 只能有一个 parent）。
- ⚠️ **`close-request` 必须 `hide` + `Propagation::Stop`**：
  - `Proceed` = 走 GTK 的默认处理 ⇒ **GTK 4.18 的 `gtk_window_close()` 只有
    第一次有效**（第一次发信号并把窗口藏起来；之后再 `close()` 就只发信号、
    **窗口不藏** ⇒ 「第一次能关，第二次关不掉」—— 最小复现见
    `examples/gtktest.rs`）⇒ **第二次就关不掉**（用户 2026-11-23 报的）；
  - 弹窗里装的是**共享的**详情控件 ⇒ 销毁了就**再也开不出来**
    ⇒ 必须是 `set_visible(false)`（同款写法见
    `src/panel/dbui.rs::hide_tool_window`、`src/panel/fwdmgr.rs`）。
- ⇒ **统一收口**：窗口的 `hide` 信号里回概览页（停 `docker logs -f` /
  `docker stats` 两条流）⇒ **按钮 / X / Esc** 三种关法走同一条路。
- ⚠️ **工具窗要记尺寸**（本文档的老规矩）⇒ 这个弹窗也记
  （`settings::window_size("docker_detail")`）。

### 三、测试

- ⚠️ **`dispatch_action_for_test` / `click_row_action_for_test` 绕开了坐标**
  ⇒ **命中差一行这类 bug 根本测不出来** ⇒ 阶段 156 加了
  **`hit_action_at_for_test(x, y)`**（走**真·命中判定**那条路）。
- ⚠️ **关弹窗要关两次**：GTK 4.18 的 `close()` 只有第一次有效 ⇒ 只关一次
  **测不出**「第二次关不掉」。
- 断言在 **`examples/docker_actioncol_smoke.rs`**（**不连远端** ⇒ CI 跑得动）：
  **坐标级命中**（项目行第 2 颗 = `edit`、容器行第 2 颗 = `enter`）＋
  **弹窗关闭**（关完还能再开、内容没被销毁、连关两次都关得掉）。

## 容器页「整个界面」重做：图标看得见 ＋ tooltip ＋ 表格质感（阶段 157 记，2026-11-23）

用户原话（三条）：
- 「**按钮增加tooltip**」；
- 「不光是图标，是**整个界面**」；
- 「你改完之后，**自己先截图看看美不美**。你要以一个对视觉非常挑剔的
  **完美主义者**的视角来检查界面的美观程度」。

⇒ 这一阶段的**验收标准不是「能跑」而是「好看」** ⇒ **每改一处都要自己
截图看**（`PP_DOCKER_SHOT=/tmp/x xvfb-run -a cargo run --example
docker_ui_smoke` ⇒ `/tmp/x-expanded.png`），不满意就再改。

### 一、符号图标**自带固定颜色** ⇒ 几乎看不见（阶段 157 记）

- ⚠️ Adwaita 的**符号图标**（`*‑symbolic`）**自带一个固定颜色**
  （**#bebebe**）⇒ 直接画出来在白底上**对比度只有约 1.6:1** ⇒
  用户看到的「操作」列就是一排**灰糊点**。
- ✅ **解法：GSK 色彩矩阵染色**（`gtk::Snapshot::push_color_matrix`）——
  把图标那层固定浅灰**乘**成当前的前景色（浅色主题深色图标 / 深色主题
  浅色图标）⇒ 颜色**跟主题走**。
  - 矩阵是**列优先**（`graphene::Matrix::from_float` 一列一列填）⇒
    语义是 SVG 的 `feColorMatrix`：**对角线上放前景色的 r/g/b** 即可
    （见 `panel::actioncell::tint_matrix`，有单测）。
  - ⚠️ **结果比前景色略深**（图标本身是 0.745 ⇒ 乘完 0.745×前景色）
    ⇒ 浅色主题里图标比文字稍重，**正好更醒目**。
- ❌ **走过的弯路（别再走）**：`GtkImage` ＋ `GtkWidgetPaintable`
  —— 实测 **`GtkImage` 只有在「已映射」（在窗口里、看得见）时，
  `WidgetPaintable` 才画得出它**；不在层级里 ⇒ 画出来是**空白**
  （`allocate` 了 16×16 也没用）⇒ 为了几个图标去搞「藏起来的宿主控件」
  不值得 ⇒ 走色彩矩阵。
- ⚠️ **快照状态要弹干净**：`push_color_matrix` 之后**必须 `pop()`**
  （颜色矩阵在**画图标那一刻**就生效了 ⇒ 弹掉不影响结果）⇒ 否则 GTK 4.18
  会警告「Too many gtk_snapshot_push() calls」。

### 二、图标**语义**要挑对（阶段 157 记）

- ⚠️ **`dialog-information-symbolic` 在 Adwaita 里画的是「灯泡」** ⇒ 拿来当
  「详情」 ⇒ 用户以为那是「提示 / 灵感」⇒ 换成 **`help-about-symbolic`（ⓘ）**。
- ⚠️ **`system-reboot-symbolic` 画的是「⏻ 电源」** ⇒ 拿来当 compose 的
  「重建」⇒ 像「关机」！⇒ 换成 **`edit-copy-symbolic`（📋 两张纸）**。
- ⚠️ **Adwaita 只有「实心」的播放 / 停止图标**（▶ / ■）⇒ 混在一排**线性**
  图标里**视觉重量完全不对**（实测截图：实心黑方块特别扎眼）⇒
  **自己画描边版**（`panel::actioncell::custom_node`：`pp-play` / `pp-stop`，
  线宽 2.0 ＋ 圆角接头）⇒ 一整排图标是**同一套语言**。
- ⚠️ **自绘图标不在主题里** ⇒ 冒烟里「图标名在主题里真的存在」那条断言
  要**跳过 `pp-` 开头的**（否则必红）。

### 三、GTK4 树视图**默认不查 tooltip**（阶段 157 记）

- ⚠️ **`GtkTreeView` 默认 `has-tooltip = false`** ⇒ 不显式
  `view.set_has_tooltip(true)` 的话，`query-tooltip` **一次都不会触发**
  ⇒ tooltip 写了也白写（用户 2026-11-23：「按钮增加tooltip」——
  以前是**一次都没显示过**）。
- ⇒ 断言里要**显式验这一条**（`view.has_tooltip()`）⇒ 否则哪天有人
  「顺手清理」把它删了，冒烟还是绿的。

### 四、`.view` 这个 CSS 类：GTK4 的 `GtkTreeView` **不带**（阶段 157 记）

- ⚠️ 主题里那套表格节奏规则全都写在 **`treeview.view …`** 上
  （`cell { padding: 4px 7px }` ⇒ 行高有呼吸感；`:selected` ⇒ 淡 accent
  而不是 GTK 默认的**实心蓝**；表头降半调加粗）⇒ **GTK4 的
  `GtkTreeView` 不自带 `.view` 类**（那是 `GtkListView` 的）⇒ **全项目
  以前都没挂** ⇒ **这些规则从来没生效过**。
- ⇒ 容器页的表格 `view.add_css_class("view")` ⇒ 一挂上，行高、选中行、
  表头**立刻**变样。
- ⚠️ **别急着给全项目的树视图都挂**（文件面板 / 数据库表的取色是自己画的
  ⇒ 挂了可能打架）⇒ 记录成后续项。

### 五、药丸的**档位**要看**原始状态**（阶段 157 修的 bug）

- ⚠️ 状态列的**文字**和**颜色档位**来自**两列**：
  - `COL_STATE` = **显示用的中文标签**（"运行中" / "2/2 运行中"）；
  - `COL_RAW_STATE` = **docker 的原始状态**（"running" / "exited" / "mixed"）。
- ⇒ 以前拿 `COL_STATE`（中文）去判档位 ⇒ `pill_state_of` 认不出来 ⇒
  **永远是「灰」** ⇒ **整个状态列一片死灰**（用户 2026-11-23：
  「很不美」）。
- ⇒ **档位必须看 `COL_RAW_STATE`**；**项目行仍然是灰的**（项目本身没有
  「运行 / 停止」⇒ 灰点不假装它在跑，跟 `state_markup` 的口径一致）。

### 六、工具条：富余宽度**会被扩展子控件全吃掉**（阶段 157 记）

- ⚠️ GTK4 的 Box 把富余宽度**全给「扩展」的子控件** ⇒ 搜索框一旦
  `set_hexpand(true)`，它就**一个人吃掉整条工具条** ⇒ 「全部 / 运行中 /
  已停止」被顶到最右边，跟「自动刷新」挤成一团 ⇒ 整条栏看着是歪的。
- ⇒ **真要限宽，得让它不扩展**，再由**旁边一个显式的弹性空隙**
  （`spacer.set_hexpand(true)`）吸收富余。
- ⚠️ **`set_max_width_chars` 限不住分配宽度**（只影响自然尺寸）⇒ 别指望它。

### 七、测试

- 断言在 **`examples/docker_actioncol_smoke.rs`**（**不连远端** ⇒ CI 跑得动）：
  **tooltip**（`has_tooltip` 为真 ＋ 项目行「编辑」的文案 ＋ 禁用态要说明
  「为什么不能点」＋ 空白处没有 tooltip）＋ **坐标级命中**（阶段 156）＋
  **弹窗关闭**（阶段 156）。
- 新钩子：**`action_tooltip_at_for_test(x, y)`**（走**真·tooltip 处理器**
  同一条路：命中判定 ＋ 文案映射）。

## 阶段 161：容器页的四个「看着好好的其实不对」（2026-11-24 记）

> 这四条**都是自己截图复检时发现的**（不是用户报的）⇒ **界面做完必须自己看**。

- ⚠ **① 运行中的容器没有时长**（阶段 158 的漏网之鱼）：
  - docker 的 `Status` 对**跑了一小时上下**的容器给的是
    **`Up About an hour (healthy)`** ⇒ 「About」**不在句首**（前面还有 `Up `）
    ⇒ 旧的「按前缀匹配」**认不出来** ⇒ 状态列只显示「运行中」没有时长。
  - ⇒ **按词扫**（`About` ＋ `a`/`an` ＋ 单位词，**在句中哪都行**）。
  - ⚠ **教训**：docker 的人话措辞**不止一种**（`Up Less than a second` /
    `Up About an hour` / `Exited (0) 9 days ago` / `Created 3 minutes ago`）
    ⇒ **每种措辞都要有一条单测**。
- ⚠ **② 右键菜单里「启动 / 停止」是两块灰糊**（缺图占位符）：
  - 「操作」列用的是**自绘**图标 `pp-play` / `pp-stop`（`panel::actioncell`
    自己画的）⇒ **图标主题里根本没有这两个名字** ⇒ 放进菜单里就是缺图。
  - ⇒ **表格与菜单要用两套图标名**：表格用自绘的描边版，菜单用 Adwaita
    **真有的** `media-playback-start-symbolic` / `media-playback-stop-symbolic`
    （实心 ▶ 在「图标＋文字」的菜单行里不扎眼）。
  - ⇒ **冒烟要断言「菜单里的图标名主题里都有」**（`menu_action_icons_for_test`
    ＋ `theme.has_icon`）⇒ 写错就是红。
- ⚠ **③ 菜单里的启停不看状态**（运行中的容器菜单里还能点「启动」）：
  - ⇒ `MenuAction` 加 `enabled` 字段，**跟「操作」列共用 `row_actions` 的
    同一套算术**（菜单与列**不会漂**）⇒ 灰掉的是**真·点不了**。
- ⚠ **④ 写操作之后的那次刷新会被丢掉**（真 bug）：
  - 刷新有「不叠加」的守卫（正在飞就直接返回）⇒ 但**写操作之后**要刷的那次
    **正好撞上正在飞的那次** ⇒ 被丢掉 ⇒ 状态行说「已删除」而**表里那行还在**；
    镜像段更糟：**自动刷新默认关着** ⇒ 一直不更新。
  - ⇒ 加 **pending 标志**：撞上就**记一笔** ⇒ 这次回来后**立刻再刷一次**
    （容器 / 镜像 / 卷 / 网络四段都改）。
  - ⚠ **「不叠加」的守卫会静默吞掉请求** ⇒ 凡是有「守卫」的异步流程，
    都要想一遍「**撞上了怎么办**」。
- ⚠ **冒烟要会自愈**：上一次跑挂了 ⇒ 测试标签**留在远端** ⇒ 这一轮
  「界面第一行跟远端原文对得上」这类断言**莫名红** ⇒ **一次失败会毒掉后面
  所有轮** ⇒ 冒烟开跑前**先清掉遗留的测试对象**。

## 连接页：关掉终端后编辑器不出现 —— 「家格子」不能是快照（阶段 168 记，2026-11-25）

- ⚠ **用户 2026-11-25**：「**如果我关掉终端，然后新建终端，之后再在文件中打开
  文件编辑，编辑器就不会出现了**，检查原因」。
- ⚠ **① 根因：`PanelState::sub_tabs` 是「建页时记一次的快照」**：
  `tabs.rs` 里**只有一处**赋值（`*sp.st.sub_tabs.borrow_mut() = Some(sub.clone())`）
  ⇒ 之后**再也不更新** ⇒ 而**格子树是会变的**：
  - 关掉某一格里的**最后一个页签** ⇒ 那一格**收拢**（从树上摘掉）
    ⇒ 快照指着的那个容器**已经不在树上了**；
  - 页签被**拖到别的格子** ⇒ 快照指着的**不是它现在那一格**。
  ⇒ 把页挂上去 = **挂在看不见的地方** ⇒ 用户点「打开文件编辑」**毫无反应**
  （页签在、编辑器正文不在屏幕上）。
  ⇒ **同一族症状**：数据库页 / 容器页（都走 `st.sub_tabs()`）、从「新建」菜单
  出来的**新终端**（`new_term_page_cwd` 直接读字段）也会**看不见**。
- ⚠ **② 修法：面板**动态问格子树**「家是哪一格」**：
  - `CellTree::home_cell()`：**装着终端页的那一格**（终端是主角 ⇒ 那一格最宽 ⇒
    编辑器放那儿才看得清）；⚠ **粘性**（记下的那一格还活着就继续用它 ⇒
    「开着的编辑器那一格」不会因为别的格子变化而换人 ⇒ 关它 / 切它还找得到）；
    那一格收拢了 ⇒ 退到**当前格子**（用户刚动过的那一格）；
  - `CellTree::home_tabs()` ⇒ 那个格子的容器；
  - `PanelState::sub_tabs()` **改成动态解析**（先问树 ⇒ 问不到才退回旧指针）；
  - `PanelState::cell_tree`：**弱引用**（AGENTS.md 引用环红线：格子树 → 格子 →
    容器 →「+」菜单闭包 → `Rc<Tabs>` → 标签 → `Rc<PanelState>` ⇒ 强引用 = 环）。
- ⚠ **③ 按页签 id 找它现在在哪一格**（`Tab::sub_of_page(page_id)`）：
  关终端页 / 重连终端 / 新建终端**都不能靠「面板记着的那一个」** ⇒ 一律
  `cell_tree.cell_of_page(id)`。
- ⚠ **④ 编辑器要记住自己的宿主**（`FileEdit.host`，弱引用）：
  编辑器**可以被拖到别的格子** ⇒ 关它 / 切它 / 改它标题都得找**它自己那一格**
  ⇒ 问「面板当前的家」会找错 ⇒ **关不掉 / 点了没反应**。
- ⚠ **⑤ 纯函数化便于单测**：决策部分抽成 `pick_home_cell(current,
  current_has_term, term_cells)`（不碰 GTK ⇒ 单测里能钉住规则）；
  ⚠ **GTK 相关的断言一律放 `examples/`**（单测里不许初始化 GTK）。
- ⚠ **⑥ ⚠「秒退」⇒ 退出信号比终端渲染更早**（**CI 偶发红的真凶**，
  2026-11-25 22:5x）：外部 ssh 那条路判「连不上的原因」靠**读终端屏幕上
  ssh 自己打的那行报错** ⇒ 但「连接被拒绝」是**秒退** ⇒ `child-exited`
  信号**常常比 VTE 把那行画出来更早** ⇒ 那一刻屏幕上还是**空的** ⇒
  认不出原因 ⇒ 只能说出「ssh 客户端退出码 255」⇒ 用户不知道是网络问题
  ⇒ CI 上 `ssh_fail_hint_smoke` **偶发红**（实测：本机有时过、有时不过）。
  ⇒ 修法：**延后一点再判**（`glib::timeout_add_local_once` 120ms 起步、
  读不到就再等，**上限约 1 秒**）⇒ VTE 画完那一行就够了。
  ⚠ **别改成「无条件多等几秒」**（用户在等提示）⇒ 等的是「**认得出**报错」
  而不是「等满」。
  ⚠ **等不到也别瞎猜**：认不出原因就退回「退出码 255」那条兜底（只说
  「ssh 自己报错了」，**不猜**是网络/认证问题）。
- ⚠ **⑦ 防回归红线：生产代码不得直接读 `st.sub_tabs` 这个字段** ——
  一律走 `st.sub_tabs()`（**动态解析**：先问格子树的家 ⇒ 问不到才退回旧指针）。
  ⚠ 直接读字段 = 拿回那份**建页时的快照** ⇒ 就是本条 bug 的原样。
  （阶段 168 复查过：`src/` 里已无直接读字段的地方；`examples/` 里几处
  `*panel.st.sub_tabs.borrow_mut() = Some(...)` 是**冒烟自己搭场景**，
  `newmenu_smoke` 读字段是要拿**它自己那一格**的容器（场景下与家格子等价），
  **不是**漏网。）

## CI 红灯的真根因：屏幕底部的空行把 ssh 的报错顶出去了（阶段 169 记，2026-11-26）

- ⚠ **用户 2026-11-26**：「CI 红了」⇒ 阶段 168 推送（`e51cfd1`）后
  **arm64 与 amd64 两个 job 都红**（Windows 绿）⇒ 挂的都是
  **`ssh_fail_hint_smoke`** ⇒ ⚠ **不是「偶发」，是「必红」**。
- ⚠ **① 根因：`sshfail::find_ssh_error_line(screen, 6)` 取「屏幕最后 6 行」**
  ⇒ 而**终端屏幕底部常有一堆空行**（VTE 可见区没内容就是空的）⇒
  那 6 行**全是空行** ⇒ 真正那句 `ssh: connect to host …`（在屏幕**上面**）
  **被顶出去** ⇒ 认不出原因 ⇒ 用户只看到「ssh 客户端退出码 255」。
- ⚠ **② ⚠ 为什么本机测不出来**（同一个二进制、同一段内容）：
  | 环境 | `visible_text()` 末尾 | 结论 |
  |---|---|---|
  | 本机普通 HOME | **没空行**（内容落在屏幕底部） | 尾部 6 行含报错 ⇒ 碰巧过 |
  | **CI 的 HOME** | **底部 22 行全空**（内容落在顶部） | 尾部 6 行全空 ⇒ 认不出 ⇒ 红 |
  ⇒ **本地必红的复现姿势**：`HOME=/tmp/pp-ci-home`（空目录）＋
  `PUTTYPLUS_SETTINGS_INI=/tmp/pp-ci-home/settings.ini` ⇒ 同一个冒烟直接红。
- ⚠ **③ 修法**：**先滤掉空行，再取尾部 N 行**（保住「只看尾部」的语义，
  又不被空行顶出去）⇒ `find_ssh_error_line` 与 `ssh_error_tail` 都改
  ⇒ 新增单测「屏幕底部全是空行也认得出」。
- ⚠ **④ ⚠ 查 CI 的红，先在 CI 的环境里复现**：
  CI 脚本把 `HOME` 指到 `/tmp/pp-ci-home` ⇒ **本机与 CI 的差别可能只是一个
  空 HOME** ⇒ 别急着改代码，先 `HOME=…` 对齐再复现；
  ⚠ **「偶发红」这个判断要靠复现，不能靠感觉**（这次之前一直误判成「偶发」）。
- ⚠ **⑤ ⚠ CI 脚本的失败日志上报**（查失败极费劲的根因）：
  `cargo run --release --example X` 会把**几百行编译警告**混进日志 ⇒
  真正有用的 panic 消息在**最后** ⇒ 又被「**每个 step 只保留前 10 条注解**」
  截掉 ⇒ **失败原因根本看不到** ⇒
  ⇒ 改法：**先 `cargo build`（丢掉编译输出）→ 直接跑二进制** ⇒ 日志只有运行
  输出；失败时**先发一条人眼能读的文本尾部**（占住前 10 条的第 1 条），
  再发 gz 分片（只包尾部 40KB）。
- ⚠ **⑥ 阶段 168 的「延后 120ms 再判」不是这次的真根因**（它本身没错，留着），
  但**光靠它救不了** ⇒ 真根因是上面的「空行顶出去」。

## 容器页：修 CI ＋ 修「日志永远是空的」＋ 日志可下载 ＋ 三页美化 ＋ 文件页图标（阶段 167 记，2026-11-25）

- ⚠ **用户 2026-11-25** 五件事：「**CI出错了**」/「aly 上 nginx **确实有日志**，
  但日志窗说『**docker logs 是空的**』」/「**日志要增加一个下载按钮**」/
  「**查看容器里面的文件，现在只能显示1行**」/「**把这几个界面也都美化一下**」
  ＋「容器文件里这几个图标挺让人费解，**上箭头和下箭头并不对称** ⇒ 去掉
  『**回到上一级目录**』（已经有『..』了），其余图标**尽量一眼看得出意思**」。
- ⚠ **① 冒烟要自带环境隔离（CI 破口）**：CI 全局导出
  `PUTTYPLUS_SETTINGS_INI` ⇒ `settings::path()` **优先看它**（高于
  `XDG_CONFIG_HOME`）⇒ 冒烟自己用 `XDG_CONFIG_HOME` 做的隔离**被抢**
  ⇒ `settings.ini 没生成` panic（exit 134）
  ⇒ **冒烟里 `remove_var("PUTTYPLUS_SETTINGS_INI")`**（跟已有的清
  `PUTTYPLUS_LOCALDIR` 同套路）⇒ **别改 CI 去迁就冒烟**。
- ⚠ **② ⚠ 非交互 shell 的后台任务：stdin 会被重定向到 `/dev/null`**（**跨 shell
  的坑，本机测不出来**）：
  - 看门狗 `( read -r _; kill $p ) &` ⇒ `read` **立刻 EOF** ⇒ **当场把
    `docker logs` 杀了** ⇒ 用户永远看到「日志是空的」（远端其实有）；
  - ⚠ **本机是 zsh**（不重定向后台 stdin）⇒ **必现的是 bash / dash**
    ⇒ ⇒ **单测要用 `/bin/sh`（dash）复现**，别在 zsh 下测；
  - ⚠ **`<&0` 在 dash 下无效**（子进程 fd0 先被换成 `/dev/null`）
    ⇒ 唯一可靠写法：**`exec 3<&0` 提前把通道 stdin 存进 fd 3**，
    看门狗 `read -r _ <&3` ⇒ dash / bash / zsh 全对。
- ⚠ **③ 「查看文件只显示 1 行」是布局问题，不是数据问题**：先证伪数据（远端
  `cat` 78 行 ＋ 我们的后端也读到 78 行）⇒ 真根因是 **`ScrolledWindow` 没设
  `vexpand`** ⇒ GTK4 的 Box **只把富余高度分给扩展型子控件** ⇒ 它只拿到
  `TextView` 的**最小高度**（= 1 行）⇒ 修法：`set_vexpand(true)` ＋
  `set_hexpand(true)`。
  ⇒ **凡是「放进 ScrolledWindow 的内容只显示一点点」，先查 vexpand**。
- ⚠ **④ GTK4 的列宽分配规则（**实测**，不是审美问题）**：
  - **一列都不展开 ⇒ 富余宽度全给最后一列**（实测最后一列拿到 **870px**）
    ⇒ 页面右边出现一大片**空谷**；
  - **一列展开 ⇒ 富余全给它那一列**；
  - **多列一起展开 ⇒ 富余在它们之间平分**（实测 305/275/265/265）；
  ⇒ ⇒ 「哪一列展开」是**算术问题** ⇒ 想不出现空谷就得**多列一起分**
  （跟容器页阶段 164 同一个配方）；⚠ `TreeView` 自己还要 `set_hexpand(true)`，
  否则它在 `ScrolledWindow` 里只占自然宽度。
- ⚠ **⑤ 搜索框别吸富余宽度**：GTK4 的 Box 会把富余**全给扩展型子控件**
  ⇒ 搜索框 `hexpand(true)` ⇒ 它一个人吃掉整条工具条 ⇒ 按钮全被顶到最右边
  ⇒ 修法：`hexpand(false)` ＋ `width_chars` ＋ `max_width_chars`
  （跟容器页阶段 157 同口径）。
- ⚠ **⑥ 图标名必须是 Adwaita 真有的**（阶段 167 又核了一遍）：
  `view-refresh-symbolic`（刷新）/ `send-to-symbolic`（上传文件，纸飞机）/
  `folder-new-symbolic`（上传目录）/ `folder-download-symbolic`（下载）/
  `edit-find-symbolic`（查看内容）⇒ **全是 Adwaita 真有的**；
  ⚠ **上下箭头不要并排**（↑ = 上一级目录、↓ = 下载 ⇒ **不对称** ⇒ 谁也猜不出
  谁是谁）⇒ 「上一级」有「..」行顶替 ⇒ **直接去掉那颗**。
- ⚠ **⑦ GTK4 的 `is_hexpand_set()` 不是「实际值」**：它的语义是「**有没有被
  显式设过**」⇒ 你**显式设了 `false`**（正是我们要的）它照样返回 **true**
  ⇒ 断言会假红 ⇒ **要判实际值就用 `hexpands()`**。

## 「削字」的**真根因**：fontconfig 的 **hinting** 把中文细横画抹掉了（阶段 216 记，2026-12-03）

- ⚠ **用户 2026-12-03**（在阶段 215 修复之后）：「**我已经打开了容器界面，
  还是有截断**」＋「**不光是容器界面**，仔细看的话，**很多地方都有截断**」
  ⇒ ⇒ **阶段 215 的结论是错的**（那一版只把 `min-height` 抬到 1.9em，照样削）。
- ⚠⚠ **真根因**：**FreeType 的 hinting**（把字形轮廓对齐到像素网格）
  把 **1px 粗的中文细横画**的厚度**舍成 0** ⇒ 那一条横画**整条消失**
  ⇒ 看着像「字被从高度方向砍了一刀」（「全」少了王字最底下一横）。
- ⚠ **证据链（本机真实环境，逐步排除）**：
  ① **与控件高度无关**：同一个标签，`min-height` 19px 与 **40px**
     **渲染完全一样**（逐行墨迹一致）⇒ 阶段 215 的「最小高度不够」被否掉；
  ② **与 hinting 有关**：把 fontconfig 的 `hinting` 关掉 ⇒ 底横**立刻回来**
     （同一批截图对照）；
  ③ **与字号有关，但不是「越小越糟」**：11/12/14px 正常、**13px 丢**
     ⇒ 典型的「对齐舍入」，不是布局挤压；
  ④ **改 `FC_HINTING` / `FC_HINT_STYLE` 环境变量无效** ⇒ fontconfig 只认
     **配置文件** ⇒ 只能靠 `FONTCONFIG_FILE` 换一份配置；
  ⑤ **PIL 直接渲染同一份字体文件** ⇒ 底横**在** ⇒ 不是字体文件本身的问题。
- ⚠ **为什么公司电脑看不出来**：那边中文回退是**微软雅黑**，细横画更粗
  ⇒ 对齐后还剩 1px。
- ⚠ **修法**（`src/fontfix.rs`）：**只给「含中日韩字形」的字体关掉 hinting**，
  **进程级**、**不动用户系统配置**：
  - 生成一份 fontconfig 覆盖文件（`FONTCONFIG_FILE` 指向它），
    `<match target="font">` 里用 **语言标签 `lang`** 限定
    （⚠️ **原来写的是 `charset` + `compare="subset"`，那个 compare 取值
    fontconfig 根本不认 ⇒ 覆盖退化成「无条件匹配」⇒ 反而把**所有**字体的
    hinting 都关了** ⇒ 2026-12-10 已改，见下面那条），
    只对含汉字的字体 `hinting=false`；
  - **西文与等宽字体照旧 hinting** ⇒ **终端观感不变**（终端用等宽字体）；
  - ⚠️ **必须在 GTK 初始化之前装**（fontconfig 只在进程里读一次配置）；
  - 逃生门：`PUTTYPLUS_CJK_HINTING=keep` ⇒ 不装覆盖（用户想保留系统 hinting）。
- ⚠⚠ **这类 bug 的护栏只能是「真实环境看像素」**（阶段 216 实测）：
  - **xvfb 里测不出来**（字体栈不同）；**测布局也测不出来**
    （分配高跟「字有没有被抹掉」没关系）；
  - ⇒ `tools/cjk_stroke_check.sh`：**真实显示 ＋ 真实字体**下起探针
    （`examples/cjk_stroke_probe.rs`）⇒ 截图 ⇒ 逐字量墨迹 ⇒
    判「**最底下一行墨迹是不是一条横画**」；
  - ⇒ **负面对照必须留着**：`PUTTYPLUS_CJK_HINTING=keep` 跑同一个脚本
    ⇒ **必须红**（不然这个检查就是假绿）。
- ⚠ **探针字别挑「竖笔比横画还低」的**：如「干」「下」「百」——它们的竖笔
  本来就垂到最下面 ⇒ 判据会误报（阶段 216 踩过：用思源黑体逐个量过墨迹
  才挑的「全 主 王 生 土 工 三 至 止 五」）。
- ⚠⚠ **新写单测别假设「宿主机有某个系统文件」**（阶段 216 当晚踩的）：
  `fontfix` 那条「底配置优先用用户自己设的」断言了「`base_config()` 一定有值」
  ⇒ **Linux 绿、Windows 红**（Windows 压根没有 fontconfig）⇒ **只有 CI 能发现**。
  ⇒ 修法：把逻辑拆成**纯函数**（不碰文件系统）＋ 外层才判「文件在不在」
  ⇒ 断言写成「要么 None、要么真实存在」⇒ **跨平台都绿**。
- ⚠ **阶段 215 的 `min-height: 1.9em` 保留**（它是**防挤压的安全余量**，
  **不是**修这个 bug 的）⇒ 但**别再拿它当「削字已解决」的证据**。

## ⚠⚠ 阶段 216 的 fontconfig 覆盖**一直没按预期工作**（2026-12-10 记：阶段 216 的补充修正）

- ⚠ **症状**：程序启动时 stderr 一直有一行
  `Fontconfig warning: ".../fontconfig-cjk-nohint.conf", line 10: invalid test compare "subset"`。
- ⚠⚠ **根因**：**`compare="subset"` 不是 fontconfig 的合法取值**
  （合法只有 `eq / not_eq / less / less_eq / more / more_eq / contains / not_contains`）
  ⇒ fontconfig **把整个 `<test>` 丢掉** ⇒ 这个 `<match>` 退化成**无条件匹配**
  ⇒ **所有字体**（含西文与终端字体）的 `hinting` 都被关了
  ⇒ 与阶段 216 记的「西文与等宽字体照旧 hinting ⇒ 终端观感不变」**正好相反**。
  ⚠️ 症状（中文细横画消失）确实被治好了 ⇒ 所以当初的验证能过 ⇒
  **这个 bug 藏了 7 天**。
- ⚠⚠ **「按码位匹配」这条路在现代 fontconfig 上走不通**：
  改成 `compare="contains"` + `<charset>U+4E00-U+9FFF</charset>` ⇒ 报
  `missing test expression`（fontconfig ≥ 2.13 的 test 解析器**不认 `<charset>` 表达式**），
  **而且同样会退化成无条件匹配**（实测：西文字体也被关了 hinting）。
- ✅ **修法**：改用 **`lang`（语言标签）** 匹配 —— fontconfig 认、没有警告、
  且只命中真正声明了中文支持的字体：
  - `src/fontfix.rs` 的 `ZH_LANG_TAGS` = `zh / zh-cn / zh-tw / zh-sg / zh-hk`；
  - ⚠️ **一个 `<test>` 里只能放一个值**（放多个 fontconfig 会警告
    `Having multiple values in <test> isn't supported`）⇒ 每个标签写成
    **一个独立的 `<match>` 块**（块之间是「或」）。
  - `compare="contains"` 对 lang 属性是**子串**匹配 ⇒ 光一个 `zh` 就覆盖 `zh-cn` 等。
- ⚠ **代价（已确认可接受）**：CJK 字体里**也含汉字的等宽字体**（如 Maple Mono NF CN）
  同样被关掉 hinting —— 但它本来就含汉字，符合本规则本意；
  **纯西文/纯等宽字体**（DejaVu Sans / DejaVu Sans Mono / Liberation Mono）
  照旧 hinting ⇒ 终端观感不变。
- ⚠⚠ **护栏升级：字符串断言 ≠ 行为断言**
  原来那条单测只断言 XML 里有 `<charset>U+4E00-U+9FFF</charset>` 字符串
  ⇒ **字符串全对但 fontconfig 根本不认** ⇒ 绿灯放行。
  ⇒ 现在加了一条**行为级**单测（`覆盖文件真能让中文字体关掉_hinting_且不误伤西文`）：
  真的去调 `fc-match`，断言 ① fontconfig **不抱怨** ② 中文字体 `hinting: False`
  ③ 西文字体仍 `hinting: True`。
  ⇒ **负面对照已验**：把实现换回旧的 `charset` 版本 ⇒ 这条单测**必红**
  （报「fontconfig 抱怨我们的覆盖 ⇒ 它被降级了」）。
- ⚠ **通用教训**：**凡是交给外部程序消费的配置文件**（fontconfig / CSS / XML …），
  **光断言字符串不算护栏** ⇒ 必须**真的把那个程序跑起来**，比对
  「加配置前 / 加配置后」的**差别**。

## 「削字」的**真根因**：标签的最小高度 < 中文字体的行盒（阶段 215 记，2026-12-03）

> ⚠⚠ **本段的「真根因」结论已被阶段 216 推翻**（2026-12-03 当晚）：
> 真根因不是「标签最小高度 < 行盒」，而是 **fontconfig 的 hinting 把中文
> 细横画抹掉了** ⇒ 抬高 `min-height` **修不了它**（实测 19px 与 40px
> 渲染完全一样）⇒ 见上面「阶段 216」那节。**本段留作记录**（"当时的坑"）。


- ⚠ **用户 2026-12-03**：「**这台电脑上文字总是被从高度方向截断**」
  ＋ 截图：左栏「全部」的**「全」少了底下一横**（像素实测确认，见下）。
- ⚠⚠ **真根因不是密度档位，是 button label 的 min-height**：
  · GTK4 的 CSS min-height **顶替**控件的最小尺寸 ⇒ 标签的最小高度
    **就是那条值**；
  · 本机 1em = 13.33px ⇒ 旧的 **1.6em = 21.3px**；
  · 而本机 fontconfig（~/.config/fontconfig/conf.d/99-deepin.conf，
    deepin 字体管理器生成）把 sans-serif **强制映射到思源黑体**
    ⇒ 它的**行盒 ≈ 22px（1.65em）** ⇒ **最小高度比文字还矮 0.7px**；
  · ⚠ **GtkLabel 的 valign 默认居中（0.5）** ⇒ 它拿到的是**自己的
    自然高度**（不是按钮内容区）⇒ 少的 0.7px 直接从**底部**切
    ⇒ 凡是墨迹压到行盒下沿的字（「全」的底横、「止」的底横…）**都被削掉**；
  · 公司电脑是**微软雅黑**（行盒 ≈1.45em）⇒ 1.6em 有余量 ⇒ **那边看不出来**
    ⇒ **同一份代码，两边表现不同**。
- ⚠ **修法**：button label ／ .pp-menu-label ／ popover… modelbutton label
  的 min-height 全部 **1.6／1.7em → 1.9em**（≈25.3px，比行盒多 ≈3px）
  ⇒ 换任何中文字体都削不到。⚠️ **别再往下调**（阶段 214 的「1.7em 足够」
  是按 Noto Sans CJK 估的，本机实测不够）。
- ⚠⚠ **本 bug 的自动护栏只能是「CSS 值的单测」**（阶段 215 实测）：
  · 冒烟**测不出来** —— xvfb 里标签总能拿到**整块内容区**（余量 17px）
    ⇒ 把 CSS 调回 1.6em 冒烟**照样全绿**，而真实程序里照样削字；
  · ⇒ 加单测「按钮文字的最小高度用_em_且不低于_1_9em」（钉 CSS 本身）；
  · ⚠️ **单测里的选择器必须行首锚定**（前面带一个换行符）：
    否则 "button label {" 会命中 **"modelbutton label {" 的子串**
    ⇒ 测到**另一条规则** ⇒ 断言**假绿**（阶段 215 踩过）。
- ⚠ **「削字」得看像素，不能只信分配高**：阶段 215 拿用户截图逐行量墨迹
  ⇒「全」只有**两横**（第三横被切）；**放大截图 + 逐行墨迹剖面**才看得出来。
- ⚠ **两边的配置/字体不同**（本机 vs 公司）：本机 ui_font=small ＋
  density=xcompact ＋ 思源黑体 ⇒ 这就是「公司好好的、这边被削」的原因。
- ⚠ **阶段 214／215 的密度改动（导航项 2.1／2.2em → 2.4em）本身是对的**
  （它让**按钮内容区**更宽裕），但**不是这个 bug 的根因**
  ⇒ 保留，但别再拿它当「削字已解决」的证据。

## 行高口径统一 ＋ 左栏导航项**不削字**（阶段 214 记，2026-12-02）

- ⚠ **用户 2026-12-02**：「**镜像、数据卷页面的风格似乎与容器界面不同，行高之类的并不一样？**」
  ＋「**这部分的行高也放一下，现在有点挤，而且文字好像被截断了**」（附左栏截图：
  「已停止」的「止」少了底下一横）。
- ⚠ **两件事，别混成一件**：
  ① **行高口径**：容器页 = **自绘双行**（48px）⇒ 镜像 / 卷 / 网络三页的
     **普通文字渲染器**也调到同一量级（**每边留白 12px ⇒ 44px**，实测 43px）
     ⇒ 走 `density::table_row_padding()`（12/8/4）⇒ **用留白不写死行高**
     （跟着字号缩放，不会把字裁掉）；
  ② **左栏削字**：`.pp-nav-item` 的 `min-height` **写死 px**（26px）⇒
     中文字形的墨迹比西文高 ⇒ 被裁 ⇒ 改用 **em**。
- ⚠ **左栏导航项的高度必须用 `em` 且 ≥ 2.1em**（阶段 214 逐档实测：
  1.8em/1.9em/2.0em **全都把「止」的底下一横削掉**，**2.1em 才完整**）
  ⇒ 标准档取 **2.4em**（≈34px）；**紧凑 / 超紧凑也不许低于 2.1em**
  ⇒ 变紧靠**内边距**，不靠压高度。
- ⚠ **紧凑 / 超紧凑档要给 `.pp-nav-item` 单独一条 CSS**：通用
  `.pp-compact button { min-height: 24px }` 特异度 (0,1,1) **比** `.pp-nav-item`
  （0,1,0）更具体 ⇒ 会赢 ⇒ 必须写 `button.pp-nav-item`（0,2,1）。
- ⚠ **判「字被没被裁」不能比「按钮分配高 vs 自然高」**（阶段 214 踩过，
  第一次跑冒烟就**假红**）：按钮的**自然高含 CSS 内边距**、**分配高是边框盒**
  ⇒ 两者永远差一个内边距 ⇒ 要比**文字标签**的「分配高 vs 自己的自然高」
  ⇒ 再加一条「分配高 ≥ 文字自然高 × 1.25」（2.0em=1.23 倍挡在外面、
  2.1em=1.32 倍放行）。
- ⚠ **`nav_item_heights_for_test` 钩子从阶段 211 就有了、一直没人用** ⇒
  削字没人抓得到 ⇒ **钩子不是护栏，用了才是**。
- ⚠ **「削字」得截图放大逐档看**，读代码判断不出来 ⇒ 下限是**量出来的**。
- ⚠ **GTK4 的行高只由单元格渲染器决定**（阶段 142）：CSS 的 `treeview.view cell`
  那个节点压根不存在 ⇒ 压不动 ⇒ 只能给渲染器**留白**。
- ⚠ **两类表的行高要分开**（阶段 214）：**主表**（镜像 / 卷 / 网络）走
  `density::table_row_padding()`（12/8/4 ⇒ 44px，跟容器页同一量级）；
  **文件类小表**（「卷里的文件」）走 `density::row_padding()`（5/3/1 ⇒ ≈30px，
  跟主文件面板的 `NameCellRenderer` 对齐）⇒ `flat_table()` 因此多了个
  `row_pad` 参数（内部函数，不影响外部）。

## 卷页照 Davish 的「数据卷」重做（阶段 213 记，2026-12-01）

- ⚠ **用户 2026-12-01** 给了 Davish 数据卷页的截图 ⇒「都挺有意义的，可以参考下」
  ⇒ 列改成 **名称 ｜ 使用情况 ｜ 项目 ｜ 创建时间 ｜ 大小** ＋ 操作列
  （**去掉「驱动」列**）＋ 概览卡改成「**数据卷大小**」/「**没有容器使用**」。
- ⚠ **三条 docker 命令各管一段**（`src/backend/docker.rs`）：
  - `docker volume ls --format` ⇒ 清单（**没有 `.CreatedAt`** ⇒ 模板会报错）；
  - `docker volume inspect --format` ⇒ **项目 ＋ 创建时间**（**一次查全部**，
    本机 46 个卷 0.05s；项目名来自标签 `com.docker.compose.project`）；
  - `docker system df -v` ⇒ **大小 ＋ 使用情况**（**慢**：1.2s / 46 个卷；
    段标题「Local Volumes space usage」）⇒ **只在主动刷新 / 首次加载时跑**，
    自动刷新（7 秒一轮）**沿用缓存**；
  - ⚠ **老 docker 没有 `system df -v`** ⇒ 降级留空（表格显示「–」），**别挂页面**。
- ⚠ **「大小没采到」≠「没人用」** ⇒ 概览里**不计入**「没有容器使用」；
- ⚠ **匿名卷靠名字形状认**（**64 位 hex**）⇒ 匿名标签的**值是空串**，判不出来；
- ⚠ **显示名 ≠ 原始名**（匿名卷显示「名字（匿名）」）⇒ **操作列 / 选中 /
  删除**都要**原始名** ⇒ 加一列**隐藏的原始名**（卷表第 6 列）⇒
  读列**别再读第 0 列**（命中判定 / 选中钩子 / 操作列三处都改了）。
- ⚠ **GTK4：`CellRendererText` 挂上 `cell_data_func` ⇒ 属性绑定失效**
  ⇒ 光设 `foreground` 那一列会**整列空白** ⇒ 文字要在数据函数里自己写；
  且 **`foreground` 属性收字符串**（不是 RGBA）⇒ 上色走 **markup**
  （`set_markup` ＋ `<span foreground=…>`）⇒ 文字里的 `&` `<` 先转义。
- ⚠ **远端逐字回显** ⇒ 终端里先出现命令前半截 ⇒ 冒烟断言「命令里带着这个镜像」
  **只等前半截就收手 ⇒ 假红** ⇒ 改成**等到镜像名也出现**＋**比对去空白**。

## 容器页：卷 / 网络也能删 ＋ 修「刷新把选中顶掉」（阶段 166 记，2026-11-25）

- ⚠ **用户 2026-11-25**：「**卷和网络应该有可以删除的办法**」（附截图：卷页只有
  搜索栏，没有任何删除入口）。
- ⚠ **① 写操作的三件套**（卷页 / 网络页各一套，跟镜像页同套路）：
  - **选中才让点**：没选中 ⇒ 按钮**灰** ＋ 提示「选中一个卷才能删除」；选中 ⇒
    按钮**亮** ＋ 提示显示选中的名字；
  - **二次确认**（`dialogs::confirm_title`：默认焦点在「取消」）＋ 确认框**说清
    后果**（卷里的数据会一起没了 / 用着它的容器会受影响）⇒ **卷里是数据**，
    远端**不会**再问一次；
  - **删完重列 ＋ 结果贴回状态行** ⇒ ⚠ **刷新那条「共 N 个卷」会把结果冲掉**
    ⇒ 结果**先存着**（`*_op_msg`）、**刷新完再贴回去**（跟镜像页一个套路）。
- ⚠ **② 默认网络删不掉**（`bridge` / `host` / `none` 是 docker 预建的）：
  - 界面：按钮**灰** ＋ 提示「「bridge」是 Docker 默认网络，删不掉」
    ⇒ **别让用户点一下再吃一个远端报错**；
  - 后端：`remove_network` **也拒**（界面的判断可能被绕过 ⇒ 双保险）。
- ⚠ **③ ⚠ GTK4 的两个坑（都会让「选中」丢）**：
  - **坑 A**：`store.clear()` 会让 GTK **逐行**发 `cursor-changed`（每删掉一行
    发一次，最后一次是「没选中」）⇒ 「程序记着的选中」被清成空
    ⇒ 重建那一段要置 `restoring`（**复用容器页已有的那个标志**）挡掉假信号；
  - **坑 B（更阴）**：GTK4 **单选模式**下 `gtk_tree_selection_select_iter()`
    **不发** `cursor-changed` ⇒ 就算重建后把行选回去，**信号也不会来**
    ⇒ ⚠ **阶段 120 的「按名字找回来」其实没生效**（镜像页的按钮每 7 秒就灰一次）
    ⇒ 修法：**自己把选中写回去**（别指望信号）；
  - ⇒ 这三条坑在**镜像 / 卷 / 网络**三个平表上**都要**处理。
- ⚠ **④ Docker 29 的报错会被吃掉**（**实测** docker 29.10.0）：失败时 docker 打
  **两行** —— `Error response from daemon: network foo not found` ＋
  `exit status 1` ⇒ 以前 `docker_last_line()` 取**最后一行** ⇒ 用户看到的是
  「删除网络失败：exit status 1」⇒ **真正的原因没了**
  ⇒ 改成**从后往前找**第一个「不是 `exit status N`」的行
  （⚠ `exit status unknown` 这类**不算** ⇒ 宁可保守，别把真原因误扔）。
- ⚠ **⑤ 破坏性写操作的冒烟要用「不存在的名字」**（`pp-nonexistent-volume-166`
  之类）⇒ 验「失败要给中文原因」，又**不碰用户真数据**；要验「真删掉」就
  **自己造一个**（`docker volume create` ⇒ 界面删 ⇒ **表里没了 ＋ 远端也真没了**）。

## 容器页：概览 / 日志 / 文件各一扇窗 ＋ 删掉「监控」页（阶段 165 记，2026-11-24）

- ⚠ **用户 2026-11-24** 三条：
  1. 「这个日志窗口我**从来没看到日志**」；
  2. 「这里的**监控**我觉得也有些多余，如果真需要监控，我肯定会搭建监控的
     基础设施，而不是从这里看」；
  3. 「其他这几个 tab 都**单独出来**吧，每次点鼠标右键就**只出来一个窗口**
     就好了」。
- ⚠ **① 「没有日志」多数时候不是功能坏了**（**实测**）：
  - 后端链路**一直是好的**（真 SSH 通道实测：一条日志流收到 14538 字节）；
  - ⚠ **实测本机 4 个容器里 2 个 `docker logs` 就是空的**（那些容器根本没往
    stdout/stderr 写过东西）⇒ 界面以前只写「日志流已结束」⇒ 用户看着像
    功能坏了 ⇒ 白白地怀疑；
  - ⇒ 现在**说人话**：一行都没有 ⇒「这个容器没有日志输出（docker logs 是
    空的）」；流在跑但 3 秒还没输出 ⇒「正在接收日志…（暂时还没有输出；
    这个容器可能根本不写日志）」；
  - ⚠ **退出码非 0 时不这么说**（那是命令本身出错 ⇒ 错误原文已经落在正文里
    ⇒ 只补一句退出码）。
- ⚠ **② 起流要「显式」，别靠隐式事件**（**真 bug**）：以前靠「切到日志页」这个
  **页签切换事件**起流 ⇒ **日志页已经开着时**再点另一个容器的「日志」
  ⇒ 页签没变 ⇒ **不起流** ⇒ 看到的还是上一个容器的日志（或一片空白）
  ⇒ 现在**打开日志窗就起流**（`open_logs_window`）。
- ⚠ **③ 拆成三扇窗**：
  - `Stack` ＋ `StackSwitcher` **整个删掉**（页签条没了）；
  - 概览 / 日志 / 文件**各一扇窗**，三扇共用 `new_tool_window()`（记尺寸 /
    挂 transient parent / Esc 关闭 / **只藏不销毁**）⇒ 行为一致；
  - **同一时刻只显示一扇**（`show_only()`）⇒ 也只有一条流在跑；
  - 日志窗**关掉 ⇒ 停流**（`connect_hide` ⇒ `stop_logs`）⇒ 远端不留
    `docker logs -f`；
  - ⚠ **一个 widget 只能有一个 parent** ⇒ `detail_box` / `logs_box` /
    `files_box` **各一份**（别想着共用）。
- ⚠ **④「监控」页整个删掉**：4 个指标卡 ＋ 4 张 cairo 折线图 ＋ 持续采样流
  （`docker stats`）＋ `Msg::Stat*` 消息 **全部退场**（约 900 行）
  ⇒ ⚠ **表格的资源列还在用 `docker stats` 的一次性采样**（`stats_cmd()`）
  ⇒ **后端 `open_stats` / `parse_stats_line` / `StatsSampler` 留着**（界面不再
  调用，但单测还在）。
- ⚠ **⑤ 冒烟的 pgrep 要锚住命令行开头**：只写 `[d]ocker logs` ⇒ **别的进程**
  只要命令行里**含有**这几个字就被算进来（实测：跑冒烟的那条 bash 命令里正好
  有 ⇒ 误报「远端还挂着 docker logs」）⇒ 改成 `(^|/)docker logs`。

## 容器页：「操作」列再瘦身 ＋ 资源列（CPU / 内存）＋ 图标打磨（阶段 164 记，2026-11-24）

- ⚠ **用户 2026-11-24** 三条：
  1. 「这**界面怪怪的**」（操作列太宽、按钮太靠右、没有一点留白）；
  2. 「如果地方确实大的话，可以把 **cpu 占用、内存占用**加回来，只用 **1 列**，
     cpu 写百分比，内存只写占了多少内存，不用百分比」；
  3. 「这几个图标实在不够精致，尤其是 **recreate** 图标，看不出来是什么意思。
     你好好考虑考虑修改一下」。
- ⚠ **① GTK4 富余宽度的分配规则**（**实测**，已写进代码注释）：
  - **一列都不展开** ⇒ 富余**全给最后一列**（6 列各 200、窗口 1600 ⇒
    `[200,200,200,200,200,600]`）；
  - **多列展开** ⇒ 富余**平分**（实测 `333/333/334`）。
  ⇒ 「操作」列**不展开**（`set_expand(false)` ＋ 固定窄宽）⇒ 富余由
  镜像 / 端口 / 状态 / 资源 四列平分 ⇒ 操作列不再是个空谷。
- ⚠ **② 图标组改左对齐**（`actioncell::group_offset()` 现在恒返回 0）：
  以前右对齐（贴着格子右边）⇒ 列一宽按钮就跑到窗口右缘 ⇒ 用户说「太靠右了，
  没有一点留白」⇒ ⚠ **画与判必须共用同一个算术**（别各写一份 ⇒ 迟早漂移）。
- ⚠ **③ 资源列**（`COL_RES`，1 列 1 行）：
  - 文案 `CPU 2.30% · 内存 52.84MiB`（**只用 1 列**）；
  - 内存**只写用了多少**（不要上限、不要百分比）；
  - ⚠ **父子两行的单位要一致**：docker 原样给 `67.9MiB`（一位小数）⇒ 统一
    走 `human_size_bin`（两位小数 `67.90MiB`）⇒ 否则看着像两个不同的量；
  - ⚠ **`trf!` 不支持格式说明**（`{c:.2}` 会**原样显示在界面上**）⇒ 先
    `format!` 好再传进去；
  - ⚠ **阈值别错一档**（连踩两次：10MiB 显示成 0.01GiB；GiB 的除数写成 MiB）
    ⇒ `<1GiB ⇒ MiB（÷1024²）`、`<1TiB ⇒ GiB（÷1024³）`。
- ⚠ **④ 图标**：启动 / 停止**自绘**（描边三角 / 方块，主题里那两个是**实心**的
  ⇒ 混在一排线性图标里太扎眼）；重启保留主题 `view-refresh-symbolic`；
  **重建改用主题 `edit-copy-symbolic`**（📋 两个叠方框 = 「再造一批」）
  ⇒ ⚠ **自绘方案全试过并放弃**（圆弧绕容器 / 盒+下箭头 / 方形循环 / 细⟳ /
  叠方框）⇒ **16px 下全是糊的** ⇒ 主题图标明显更清楚。

## 容器页：compose 项目只留一颗「重建」（阶段 163 记，2026-11-24）

- ⚠ **用户 2026-11-24** 两句：
  1. 「docker compose **down** 了之后，是不是容器界面就看不到了？那 **up** 也没意义了」；
  2. 「如果是这样，那就**不要 up 和 down 了，就来一个 recreate 吧**，就是
     `docker compose up -d --force-recreate`」。
- ⚠ **① 为什么 down 不能放「操作」列**（**实测**）：
  - compose 项目行是**从容器推导出来的**（按 `com.docker.compose.project`
    标签分组，容器来自 `docker ps -a`）⇒ `down` 把容器删了 ⇒
    **项目行整行消失** ⇒ 用户**再也点不到那一行的任何按钮**
    （包括「把它拉回来」的那个）⇒ 是个**死路**；
  - 实测：`docker compose down` ⇒ 容器 `Removed`、网络删除、`docker ps -a`
    与 `docker compose ls` 都查不到；而 `docker compose stop` ⇒ 容器还在
    `ps -a` 里（`Exited`）⇒ **`up` 在「停着但没删」时才有用**。
- ⚠ **② 为什么 up 也要换掉**：光 `up` **只补缺的**（配置没变的容器**不重建**）
  ⇒ **实测**：容器已在跑时 `up -d` 只打印 `Container … Running`（**ID 不变**）
  ⇒ 用户要的「按新文件重建一遍」达不到 ⇒ 一律 `up -d --force-recreate`
  （实测：ID 从 `eeb596439a4c` 变成 `62a265b1d9c7`）。
- ⇒ **操作列**：compose 项目行 **4 颗**（启动 / 停止 / 重启 / **重建**）、
  容器行 3 颗；⚠ 列宽按 `action_col_icons_max()`（= 4）算。
- ⇒ **「销毁」只在右键菜单里**（`docker compose down`）：它是**唯一能拆掉
  整个项目**的入口（改完卷 / 换目录之后要清场）⇒ 留在菜单里（标红 ＋ 二次
  确认）⇒ **不放在「一眼就点得到」的操作列里**。
- ⚠ **二次确认要说清后果**（`ComposeAction::confirm_hint()`）：
  - 销毁 ⇒「容器和网络会被删除，**这个项目也会从列表里消失**」；
  - 重建 ⇒「容器会被重新创建（卷里的数据保留）」。
- ⚠ **命名**：后端 `ComposeAction::Up` ⇒ **`Recreate`**（`subcmd()` 仍是
  `up`，但**命令串**多 `--force-recreate`）；界面 `ActionKind::Up` ⇒
  **`Recreate`**（短名 `recreate`）⇒ 别再按 `up` 理解它。

## 容器页：compose 项目要「一眼认得出」＋ 端口写清主/容器 ＋ 文件页加「..」（阶段 162 记，2026-11-24）

- ⚠ **用户 2026-11-24** 三条：
  1. 「**compose 项目应该显著的区别于容器**。compose 项目的操作列中应该还有
     与 **up** 和 **down** 对应的按钮」；
  2. 「**端口应该显示为 主机端口：容器端口**，但现在只有一个端口，不知道
     是什么」；
  3. 「**容器的文件管理，文件夹中没有 ".."**，进入文件夹就没法出来了」。
- ⚠ **① 项目行**：
  - 名字**加粗** ＋ 后面跟一个灰色小字「**compose**」⇒ 一眼分得出
    （`COL_NAME_MK` 另开一列存 markup ⇒ `COL_NAME` 仍是**纯名字**，按名字找行 /
    排序 / 拼路径都不受影响）；
  - 「操作」列**多 ⌃ / ⌄ 两颗**（`docker compose up` / `down`）⇒ 项目行 5 颗、
    容器行 3 颗；⚠ 列宽按 `action_col_icons_max()`（= 5）算 ⇒ 自动够用；
    ⚠ **阶段 163 已把这两颗换成一颗「重建」**（`down` 会把项目删到找不回来
    ⇒ 死路）⇒ 见上面「阶段 163」一节 ⇒ **项目行现在 4 颗**；
  - ⚠ **up / down 一直能点**（改了 compose 文件想按 up；项目停着也能 down）
    ⇒ 灰掉反而挡路；
  - ⚠ **tooltip 得写明是哪条命令**（图标没字 ⇒ 「⌃」看不出是啥）⇒
    「…（docker compose up）」。
- ⚠ **② 端口列**：`0.0.0.0:5432->5432/tcp` ⇒ **`5432:5432/tcp`**（两个端口
  都留着 ⇒ 以前压成 `5432/tcp` ⇒ 用户不知道那是主机上的还是容器里的）；
  绑了具体地址就带地址（`127.0.0.1:9001:9001/tcp`）⇒ **写法跟 `docker run -p`
  一样**（好认）；表头改成「**端口（主机:容器）**」。
- ⚠ **③ 文件页的「..」**：列表**第一行**放一条「..」（类型键 `up`）⇒ 双击回
  上一级（根目录**不放** ⇒ `/` 的上一级还是 `/`）；「下载 / 查看」碰到它要说
  清楚「这是上一级目录」而不是当文件处理。
- ⚠ **两个真坑**：
  1. **GTK4 的 `GtkCellRendererText` 没有 `use-markup` 属性**（那是 GTK3 的）
     ⇒ GTK4 是**两个属性**：`text`（纯文字，内部自己转义）＋ `markup`
     （原始 markup）⇒ 开了 `use-markup` 会**运行时 panic**
     （`property 'use-markup' … not found`）。
  2. **双击回调要用「被双击的那一行」（path），不是「当前选中行」**
     ⇒ 以前问的是选中行 ⇒ 两者不一定一致 ⇒ 会动错行 ⇒ 新增 `files_row_at`。
- ⚠ **关机与否要查日志**（见「环境坑」一节）——**别靠「用户还在说话」倒推**。

## 容器页「操作」列瘦身 ＋ 右键菜单接管（阶段 160 记，2026-11-24）

- ⚠ **用户 2026-11-24**：「操作列只保留**启动、停止、重启**，把其他的都移到
  **右键菜单**里。另外，右键菜单新增**文件、日志、属性**（对应概览）」。
- ⇒ **操作列**：容器行与 compose 项目行**都只剩 3 颗** ⇒ 列宽统一
  （`action_col_icons_max()` = 3）。
- ⇒ **右键菜单按行类型不同** ⇒ **一次建好没法两用** ⇒ **弹出前按这一行
  重建**（`build_row_menu` ＋ `menu_actions(kind)`）⇒ 菜单很少弹 ⇒ 重建不心疼。
  - ⚠ **每一项都把「哪一行」记在闭包里** ⇒ 点它动的是**右键的那一行**
    （不是「当前选中那一行」）⇒ 免得「右键 A 实际动到 B」。
  - ⚠ 分隔线**按段号插**（同段里不插 ⇒ 不会插出一道多余的线）。
  - ⚠ **销毁（`docker compose down`）会删容器与网络** ⇒ 菜单项**标红**
    ＋ 确认框写清后果。
- ⚠ **顺手修了一个真 bug**：**项目行的启动 / 停止**原来走的是**容器**那条路
  （`docker start <项目名>` ⇒ 报「no such container」）⇒ 现在走
  `docker compose start/stop/restart`（`confirm_compose_action`）。
- ⚠ **测试钩子要能派发「只在菜单里」的动作** ⇒ `dispatch_action_for_test`
  / `click_row_action_for_test` 现在**列 ＋ 菜单**两处都找
  （否则冒烟点不到「详情 / 进容器」⇒ 会误以为功能坏了）。

## 容器文件页「双击目录 ⇒ 地址栏越拼越长」（阶段 159 记，2026-11-24）

- ⚠ **用户 2026-11-24**：「双击文件夹，路径名会在地址栏累积，也许是因为这个
  原因导致进不去文件夹」。
- ⚠ **根因是三件事叠一起**（**都不是「路径拼接写错了」**）：
  1. **空目录被判成失败** —— `ls -lA` 在**空目录**里只输出 `total 0`
     ⇒ 解析出 **0 行** ⇒ 旧代码「0 行 = 失败」⇒ **表格停在父目录**
     （用户以为没进去 ⇒ 又在旧表格里点一行）；
  2. **路径栏乐观更新** —— 先改地址栏再去列 ⇒ 失败后地址栏停在**根本进不去**
     的目录 ⇒ 下一次双击在失败路径上**再拼一层**；
  3. **名字可能是完整路径** —— 有的 `ls` 实现给 `/media/proc` 这种全路径
     ⇒ 名称列出现全路径 ⇒ 双击时又拼一次。
- ⇒ **修法**：**只有退出码 ≠ 0 才算失败**（空目录 = 成功、0 个条目）；
  **当前目录只在成功后推进**（新增 `files_req` 记「正在请求的目录」）⇒
  失败则路径栏**回退** ⇒ **路径栏 / 表格 / 拼接基准三者永远同一个目录**；
  `parse_ls` 取 **basename**。
- ⚠ **「空目录」与「失败」要分清**（凡是**解析不出东西**的地方都要想一遍：
  空列表可能是**合法的空**，也可能是**错误** ⇒ 判据要看**退出码**）。

## 容器页的列宽（阶段 158/160 记，2026-11-24）

- ⚠ **用户**：「容器名称列还是太宽了……既要尽量显示全所有的信息，又要各列之间
  有合理的比例」。
- ⇒ **每列按内容给宽度**（名称 200 / ID 96 / 镜像 280 / 端口 190 / 状态 130）
  ⇒ **都不展开** ⇒ **只有最后一列（操作）吸收富余** ⇒ 图标**右对齐**
  ⇒ 中间的列之间**不会隔出空洞**。
- ⚠ **只展开「最容易被截断的那列」那种做法在这里很难看**（镜像列被撑到
  700px ⇒ 端口列被推远 ⇒ 一大片空白）⇒ **富余宽度要塞进「内容右对齐」的
  那一列**（最后一列的图标组右对齐 ⇒ 贴着窗口右缘）。
- ⚠ **画与判必须同一套算术** ⇒ `actioncell::group_offset` /
  `hit_index_at`（**`n` 用「这一行」的图标数** ⇒ 不能用渲染器里存着的那个
  ⇒ 那是**最后绘制的那一行**的 ⇒ 拿它算会错位）。

## Windows：启动不再弹黑色命令行窗口 ＋ 终端「西文 + 汉字」两套字体（阶段 217 记，2026-12-08）

用户 2026-12-08 报了两件事（都在 Windows 版上）：

1. 「打开会有个黑色命令行窗口先启动」⇒ **不要**那个窗口；
2. 「默认的终端字体不好看，但如果选其他字体可能不带汉字，导致汉字看不到」
   ⇒ 想要**英文一种字体、汉字一个默认字体**。

### ① 启动的黑色命令行窗口

- **根因**：Windows 上默认是**控制台子系统** ⇒ 进程一启动，Windows 就给它
  **分配一个控制台** ⇒ 双击启动时**先弹一个黑框**（GUI 起来之前那一下）。
- **修法**：`src/main.rs` 顶部加
  `#![cfg_attr(windows, windows_subsystem = "windows")]` ⇒ **GUI 子系统**
  ⇒ Windows **不再分配控制台** ⇒ 不弹黑框。
- ⚠️ **代价**：进程**没有控制台** ⇒ 命令行模式（`--print-config` /
  `--sftp-selftest` / `--askpass` / `--bridge-*`）往 stdout 写东西时
  **没去处** ⇒ 新增 `src/platform/console.rs`：
  **标准输出句柄无效时**才 `AttachConsole(ATTACH_PARENT_PROCESS)` 接上
  父进程的控制台，再把 `CONOUT$` / `CONIN$` 绑到标准句柄上。
- ⚠️ **只在命令行模式下接**（`main.rs` 的 `is_cli_mode`）：GUI 模式也接的话
  ⇒ 父进程里按 Ctrl+C 会把本程序**一起**杀掉（Windows 的控制台把 Ctrl+C
  广播给所有附着进程）。
- ⚠️ askpass 助手是 ssh 给它**一根管道** ⇒ 标准输出句柄**本来就有效**
  ⇒ 什么都不做（密码照旧写进那根管道）。
- ⚠️ **Windows 专属代码没法在本机编译验证** ⇒ 用一个**只依赖 windows-sys 的
  临时 crate** + `cargo check --target x86_64-pc-windows-msvc` 单验那一段
  （本机的 msvc target 是装好的）。

### ② 终端的「西文 + 汉字」两套字体

- **根因**：好看等宽的西文字体（Consolas / Cascadia / FiraCode……）
  **普遍不含汉字字形** ⇒ 终端里汉字是方框、或**直接看不见**。
- ⚠️ **光在字体描述里追加一个中文字体是没用**（本阶段最关键的发现）：
  **Pango 的 Win32 后端只认字体族列表里第一个能匹配的族**
  （`pango_win32_font_map_load_font` 按逗号切开后取首个命中）
  ⇒ 「Consolas, 微软雅黑」在 Windows 上**仍然是 Consolas** ⇒ 汉字仍无字形。
  （Linux 的 fontconfig 后端没这个问题 ⇒ **同一个 bug 只在 Windows 上出现**
  ⇒ 在 Linux 上**根本复现不了** ⇒ 护栏不能只靠「画出来了」。）
- **修法（两层）**：
  1. **规则层**（`src/termview/mod.rs`）：`font_description()` 出
     「西文, 汉字」的家族列表；新增 `cjk_font_description()`（只带汉字字体）。
     平台默认：Windows = **Consolas / Cascadia**（不再用 `Monospace`
     ⇒ 它在 Win32 后端落到 **Courier New**，丑）＋ **微软雅黑**；
     其它 = `Monospace` ＋ 思源黑体 / Noto CJK。
  2. **渲染层**（`src/termview/ghostty_view.rs`）：一行里的**汉字段与西文段
     分开画**（`Run` 的每一段带一个 `cjk` 标记）⇒ 汉字用「汉字字体」画。
     汉字段再**横向拉满**它那 2 格（中文字宽是 1em，西文格子只有 0.5em
     左右 ⇒ 不拉的话一行汉字下来文字比光标短一大截）。
- **设置界面**：首选项「终端」页多一栏「**汉字字体**」⇒ 下拉里只列
  **本机真的含汉字字形**的字体（判据 = `Font::has_char('中')`，不靠名字猜）。
- **新设置项**：`ui/term_font_cjk`（`settings::term_font_cjk()` /
  `set_term_font_cjk()`）。
- ⚠️ **别把这两件事混为一谈**：「界面字体」走 CSS 的 `sans-serif`，
  由 Pango 自己回退 ⇒ **不用改**。

### ③ 护栏

- `examples/ghostty_cjk_font_smoke.rs`（**像素级**，已登记进 CI）：
  ① 汉字那几格**有墨迹**；② 换一款中文字体 ⇒ 那几格**像素变了**
  （证明确实用了「汉字字体」那一档，不是碰巧画出来了）；
  ③ 西文那格**像素完全没变**。
  ⚠️ 容器里没装中文字体 ⇒ 自行跳过（不算失败）。
- 单测：`termview::tests`（字体族列表 / 汉字判定）＋ `ghostty_view::tests`
  （汉字段与西文段分开、连续汉字合成一段）。


## 代理：每条连接可以配一个代理服务器（阶段 218 记，2026-12-08）

⚠️ **本节已被阶段 219 取代**（代理改成独立的「代理清单」，连接只**选**一个）
⇒ 现在的用法见下面「代理：独立成代理清单」那一节。

用户要的是「**让用户可以设置代理，连接可以用代理服务器连远程服务器**」
⇒ 做成了**每条连接一份**的代理设置（不是全局开关）：不同服务器可能走
不同出口（有的走内网代理、有的直连）。

### 类型（对齐 PuTTY 的 ProxyType）

| 类型 | 说明 |
|---|---|
| 不使用代理 | 直连（默认） |
| SOCKS5 | 目标可以是**域名** ⇒ 由代理那边做 DNS（推荐） |
| SOCKS4 | 目标**只能是 IPv4** ⇒ 域名要先在本地解析 |
| HTTP CONNECT | HTTP 代理的隧道模式 |

### ⚠️ 为什么不用 OpenSSH 的 `-o ProxyCommand=...`

- 那条路是「**拉一条本地命令**当传输」⇒ 用户得自己先装 proxychains /
  connect / nc 之类的东西 ⇒ 不是「设一下就能用」；
- 而且它**只对外部 ssh 有用**（进程内的 russh 没有这个概念）⇒ 同一个代理
  设置在两条链路上表现会不一样 ⇒ 用户会觉得「有时好用有时不好用」。

⇒ 所以**自己实现握手**（SOCKS5 / SOCKS4 / HTTP CONNECT）：
`backend::proxy::ProxySpec::connect()` 返回一条 `AsyncRead + AsyncWrite` 的
`ProxyTunnel` ⇒ 对上层来说跟直连**完全一样**（russh 的 `connect_stream`
直接吃它）。

### 两条链路用同一份设置

- **进程内**（SFTP 面板 / 终端 / 容器 / 数据库）：`conn::connect_session()`
  先握手拿隧道，再 `russh::client::connect_stream(config, 隧道, …)`；
- **外部 ssh**（终端走 spawn 那条路）：`-o ProxyCommand=<本程序> --proxy-connect …`
  ⇒ 新增**助手模式** `--proxy-connect`（跟 `--bridge-telnet` 一个套路：
  连上代理、做完握手、把 stdin/stdout 当隧道用）。

### ⚠️ 三个坑（写错了都不报错的坑）

1. **SOCKS5 应答的 BND.ADDR / BND.PORT 必须读满**：少读 ⇒ 残留字节混进
   SSH 流 ⇒ 握手莫名其妙失败；多读 ⇒ 把服务器的第一包 SSH 数据吃掉 ⇒
   连接卡死不动。⇒ 务必**按地址类型**读满。
2. **HTTP 代理的应答头必须逐字节读**（**不能用 `BufReader`**）：`BufReader`
   会**预读** ⇒ 把隧道里第一批数据吞进自己的缓冲区 ⇒ SSH 的第一包就没了
   ⇒ 连接永远卡在「正在连接」。
3. **代理密码不能进命令行**（`ps` 任何人可见）⇒ 走环境变量
   `PUTTYPLUS_PROXY_PASS`（`term::build_env_with_pw` 里设）。

### 连接中枢要按代理区分连接

`hub::ServerKey` 多了 `proxy` 维度（代理的「身份标签」）：同一台服务器走
**不同代理** ⇒ **两条不同的物理链路**（出口 IP 都可能不同）⇒ 不能共用
一条 SSH 连接。标签里带的是密码的**指纹**（不是明文）⇒ 换了代理密码
也不会继续复用旧连接。

### 落盘

`connections.ini` 的条目段：`proxy_type` / `proxy_host` / `proxy_port` /
`proxy_user` / `proxy_pass`；**没有代理 ⇒ 这几把键不写**（缺键 = 直连）。
⚠️ 走 `save_session_opts`（**局部回写**）⇒ 不走 `save_entry` 的整条覆盖
（那条会把没传的字段当「删掉」）。

⚠️ **阶段 219 已把这套「每条连接一份」改成「引用代理清单里的名字」**
⇒ 这几把老键现在只作为**迁移的输入**存在（见下节）。

## 代理：独立成**代理清单**，连接只「选」一个（阶段 219 记，2026-12-08）

阶段 218 把代理做成了「**每条连接一份**」（类型 / 主机 / 端口 / 账号 / 密码
五项**全抄一遍**）⇒ 同一台公司代理要在 N 条连接里填 N 遍，改一次也要改 N 处。

用户 2026-12-08 提的正是这条：「代理的设置能独立出来，连接设置里只选择代理
就行了」⇒ **完全赞成，已经照这个做了**。拆成两层：

- **代理清单**（全局一份，住在 `connections.ini` 的 `[proxies]` 段）：
  **键 = 代理名**，值 = 一条紧凑记录 `类型|主机|端口|账号|密码`；
- **连接条目**：只存**一把键** `proxy=名字`。

⇒ **代理改一次 ⇒ 所有引用它的连接一起变**（不用一条条去改）。

### 三条取舍（都是「引用」带来的必然）

1. **代理名必填**（留空 ⇒ 自动用 `host:port` 当名字；重名 ⇒ 加序号 ` (2)`）：
   连接条目里存的是**名字**，名字不能是空串 ⇒ 不然两条都没名字的连接会
   互相串。**重名直接拒绝**（覆盖别人会静默丢配置）。
2. **改名 ⇒ 连接里的引用跟着改**（`proxies::rename`）：名字是引用的钥匙 ⇒
   改名字**不搬家** ⇒ 用户的连接不会突然指向别的代理。
3. **删代理 ⇒ 被引用的连接退回直连**（那些引用一起清掉）：留着
   `proxy=名字` 指向一个不存在的代理 ⇒ 连不上，而且用户**看不出原因**。
   ⇒ 删除前弹框先说清影响面（有 N 条连接在用它）。

### 落盘格式与转义（`src/proxies.rs`）

- 段名 `proxies`（`proxies::PROXY_GROUP`），键 = 名字，值 = 紧凑记录；
- 字段分隔符 `|`、转义符 `\`、换行 ⇒ **全部转义后再拼** ⇒ 密码里带
  `|` / `\` / 换行**也不会把记录拆坏**（有单测钉着）；
- 记录坏了（手改 ini 改坏了）⇒ **跳过那一条**，不让整个清单读不出来；
- `connections.ini` 的路径**只有一份**（`proxies::ini_path()`）⇒ connmgr
  委托过来（两处各写一遍 ⇒ 总会有一处忘了读环境变量覆盖）。

### 迁移（老配置不丢）

阶段 218 的老键 `proxy_type/proxy_host/proxy_port/proxy_user/proxy_pass`
⇒ `proxies::migrate_inline_to_list()` **一次性收进清单**（名字按 `host:port`
起，重了加序号），连接改成只存 `proxy=名字`。

- **幂等**（老键没了就是空操作）⇒ 每次 `connmgr::load_all()` 调一次都没关系；
- 迁移**没改过就不写盘** ⇒ 不动用户文件的时间戳；
- ⚠️ `save_session_opts_to` 写新格式时**顺手删掉那几把老键**（兜底）：
  残留的老键会让下一次迁移**又造一条重复的代理**，还把用户选的
  `proxy=名字` 覆盖掉 ⇒ 选的代理被悄悄换掉。

### 界面（`src/proxyui.rs`）

- **代理管理器**：**工具窗**（非模态 ＋ 同类只开一个 ＋ 记尺寸，仿 `keyui`），
  列表（名字 / 类型 / 地址）＋ 新建 / 修改 / 删除；
- 入口两处：**顶栏「工具 → 代理…」** ＋ 连接编辑器「会话」页的
  「**管理代理…**」；
- 连接编辑器「会话」页：代理那一栏从**五个控件**变成
  **一个下拉 ＋ 一个按钮** ⇒ 选一个名字，或点按钮去管理器里加；
- 下拉靠 `proxies::add_change_hook` 刷新 ⇒ **保住当前选中项**（在管理器里
  改完代理回来，正在编辑的连接不会被重置回「不使用」）；
  ⚠️ 回调**带自己的存活句柄**（`Rc<Cell<bool>>`）⇒ 页面对话框关掉后
  那个下拉框没了 ⇒ 回调**自己注销**（不然每次开编辑器都多挂一个）。

### ⚠️ 代理栏在「**常规**」页，不在「会话」页（阶段 219 调整，2026-12-08）

用户 2026-12-08：「连接中的代理设置从「会话」中挪到「常规」中吧」⇒ **照做了**。

- 理由：代理是「**怎么连到这台服务器**」的一部分 ⇒ 跟主机 / 端口 / 协议放
  一起更顺眼；「会话」页留给**会话本身**的默认值（保活 / 终端类型 / 认证
  顺序 / 终端字号 / 响铃）。
- 实现：代理 UI 从 `session_page` 抽成独立函数 `proxy_pick_block()`，挂到
  「常规」页；会话页的读回调不再管代理 ⇒ 保存时由「常规」页那部分读出来
  填进 `SessionOpts.proxy_name`。
- ⚠️ 顺带修了一个**钩子泄漏**：填充函数原来**强引用**下拉框 ⇒ 下拉框永远
  不析构 ⇒ 变更钩子永远检测不到「页面没了」⇒ 每开一次编辑器多挂一个钩子。
  ⇒ 改成**弱引用**（升级不上去 ⇒ 钩子自己注销）。
- 冒烟 `examples/sessproxy_smoke.rs` 改成**钉住位置**：代理下拉在「常规」页、
  「会话」页里没有；「管理代理…」在「常规」页；加代理后下拉自动刷新且
  **当前选中项不被重置**。
### 连接中枢仍然按代理**内容**区分

连接引用的是**名字**，但 `hub::ServerKey.proxy` 用的是**内容标签**
（`ProxySpec::tag()`，含密码指纹）⇒

- 代理**改名** ⇒ 连接照旧（名字只是钥匙）；
- 代理**内容**改了 ⇒ 标签变了 ⇒ **不复用**旧连接（出口 IP 可能都变了）。

## 代理管理器：从**模态对话框**里打开时，**自己也得是模态的**（阶段 220 记，2026-12-09）

**① 症状（用户 2026-12-09 原话）**：「编辑连接」里的「管理代理…」弹出来的
窗口，**它上面的按钮点不动**，反倒是「编辑连接」自己的按钮还能点。

**② 根因**：代理管理器是**工具窗**（非模态）＋ `proxyui::open(None)`
⇒ 父窗口兜底成**主窗口** ⇒ 正好命中阶段 87 记的「**不 modal ＋ 挂主窗口**」
两个条件 ⇒ 被「编辑连接」的 grab 挡住（**显示得出来，收不到任何点击**）。

**③ 四种形态实测**（探针：模态框 ＋ 子窗口，xdotool **真点**子窗口里的按钮）：

| 形态 | 收得到点击吗 |
|---|---|
| 非模态 ＋ 挂**主窗口** | ❌ **收不到**（= 老代码） |
| 非模态 ＋ 挂**模态父窗口** | ✅ |
| **模态 ＋ 挂模态父窗口** | ✅ **（采用这个）** |
| 模态 ＋ 挂主窗口 | ✅ |

**④ 改法**（`src/proxyui.rs` ＋ `src/connmgr.rs`）：
- `connmgr::proxy_pick_block()` 现在**收父窗口**（= 「编辑连接」对话框
  自己）⇒ 「管理代理…」不再传 `None`；⚠️ 抓**弱引用**（否则成环）。
- `proxyui::open()` 看**父窗口是不是模态的**：是 ⇒ 把管理器**升级成
  模态**（`set_modal(true)` ＋ `set_transient_for(那个模态父窗口)`）；
  不是（顶栏「工具 → 代理…」）⇒ 仍是**非模态**工具窗（单例 ＋ 记尺寸）。
- ⚠️ **已经开着**时（`open_or_focus` 只聚焦、不重建）⇒ 也要**就地
  升级**，否则它仍然被 grab 挡住。
- ⚠️ **父对话框被关掉 ⇒ 必须把模态摘掉**（`connect_destroy`）⇒ 否则
  模态窗口一直抓着输入，整个程序像卡住；顺带把 transient 挂回主窗口。
- 管理器的**子对话框**（「新建代理」/「修改代理」/ 删除确认 / 提示）⇒ 父窗口
  改成**管理器自己**（弱引用）—— 不然它们挂在主窗口下面，会被管理器的
  grab 挡住 ⇒ 又是「弹出来了却点不动」。

**⑤ 护栏**：`examples/proxy_modal_smoke.rs`（**xdotool 真点**，9 条断言：
管理器是模态的 ＋ 挂在「编辑连接」下面 → 点「新建…」真的弹出「新建代理」→
子对话框的「取消」点得动 → 管理器开着时「编辑连接」**点不动** → 关掉管理器
后「编辑连接」**又点得动**）。
⚠️ **负面对照已验**：老代码上它**必红**（第 3 条就红）。
⚠️ 这个 bug 出在**事件投递**那一层 ⇒ `emit_clicked()` 那种「程序内部
直接触发」**测不到** ⇒ CI 的容器里**必须装 xdotool**。

## ⚠️ 改 `conn::connect` / `WorkerCmd::Connect` 的签名 ⇒ **examples 也要跟上**（阶段 219 记，2026-12-08）

阶段 218 给 `conn::connect` 加了 `proxy` 参数、给 `WorkerCmd::Connect` 加了
`proxy` 字段 ⇒ **11 个 example 冒烟脚本没跟上** ⇒ `cargo check --examples`
是**红的**。

⚠️ **这个坑之所以漏掉**：阶段 218 验证时用了
`cargo check --examples 2>&1 | grep -E "^(error|warning: unused)" -A 8 | **head -40**`
⇒ cargo 的错误排在**警告后面** ⇒ 被 `head -40` 截掉了 ⇒ 验证表上写着
「全过 ✅」，其实是**绿的假象**。

⇒ **铁律**：验 examples 时**别用 `head` 截**（要么不过滤，要么只过滤
`^error`）。

## ⚠️ 已知：release 产物里**找不到版本串**（阶段 218 记，2026-12-08，**预存问题**）

现象：`release/puttyplus`（以及 CI 出的 release 资产）里**搜不到**
`CARGO_PKG_VERSION` 的那个字面量 ⇒ 二进制里没有 `0.9.11` 这几个字节
（实测 `grep -c '0.9.11' release/puttyplus` = 0；而 **debug** 产物里有
`0.9.10` 1 次）。

⇒ **推测**：「关于」框在 release 构建里会显示**未替换的占位符**
「版本 {v0} · MIT 许可」（⚠️ **没在真机上验证过** —— 要跑起来点开
「关于」才谈得上确认）。

⚠️ **这是预存现象，不是阶段 218 引入的**：2026-12-01 那个
`release/puttyplus.old` 同样没有版本串 ⇒ 历次发布都这样 ⇒ **本阶段只
登记不修**（定位要复现 release 那套配置：strip ＋ lto=fat ＋ opt-level=s
＋ panic=abort ⇒ 得用最小 crate 做实验）。
⇒ 待办见 `session-trail/TASKS.md`。

## 阶段 235 记：两件「看着像缺东西 / 看着像坏了」的（2026-12-14）

### ① 顶栏最左的「程序图标」是 GTK 的**装饰位**，随桌面设置

- ⚠ **用户 2026-12-11**：单位电脑（Windows）顶栏最左侧**没有程序图标**，
  家里（Deepin）**有** ⇒ 「是程序没带图标吗？」
- **不是没带图标**：exe 里嵌了 `assets/puttyplus.ico`（`build.rs` + `winresource`），
  运行时也 `appicon::install()` + `win.set_icon_name()` 了。
- ⚠⚠ **那个位置不是我们画的控件**：它是 GTK HeaderBar 的**装饰位**
  （`decoration-layout` 里的 `icon`，画的就是**窗口图标**，见
  `gtkwindowcontrols.c::update_window_icon`）。
- ⚠⚠ **它默认不出现**：GTK 的 `gtk-decoration-layout` 默认值是
  `menu:minimize,maximize,close`（**没有 icon**）⇒ GNOME / Deepin 这类桌面
  会把它改成含 `icon` ⇒ **两台机器差的就是这一行桌面设置**。
- ✅ **修法**：`topbar::build_header` 里**显式定死**
  `header.set_decoration_layout(Some("icon:minimize,maximize,close"))`
  ⇒ 图标在左、窗口按钮在右，不再吃桌面设置。
- ⚠ **取不到图标时 GTK 会把这个装饰位藏掉**（`update_window_icon` 返回
  false 就 `set_visible(false)`）⇒ 图标主题那条路另由
  `examples/icon_smoke` 守（断言 `theme.has_icon("puttyplus")`）。
- ⚠ **时序没问题**：图标名是**建完顶栏之后**才设的，但
  `window_notify_cb` 监听 `icon-name` ⇒ 设完会重画（GTK 源码实证）。
- ⚠ **历史背景**：阶段 193 之前，顶栏最左放的是**侧栏开关**，它的图形
  （`sidebar-show-symbolic`）**看着就像软件图标**（用户 2026-11-28 提过）
  ⇒ 挪走后最左就只剩菜单 ⇒ 用户才觉得「图标没了」。
- 护栏：`topbar_actions_smoke` 新增断言 ④b（装饰位必须含 `icon`）。

### ② 长行的横向滚动条：折行模式 `Word` **折不动长串**

- ⚠ **用户 2026-12-14**：「行太长的话会有横向的滚动条，去掉这个横向滚动条
  就行了，然后要自动换行」＋「现在的好像不修改也行」⇒ **版式不动**，只治这一件事。
- ⚠⚠ **病根不在滚动条，在折行模式**：`WrapMode::Word` 只在**词/空格**处折
  ⇒ 一行里**没有空格的长串**（JSON 的长字符串、URL、base64…）**折不动**
  ⇒ 内容比框宽 ⇒ 只能横向滚。
- ✅ **修法**：`WrapMode::Word` → **`WordChar`**（平时按词折、词本身太长就
  按字符折）＋ 横向滚动条策略 `Automatic` → **`Never`**。
  两处都改：双击浮层（`dbui::open_cell_expand`）与底部「值编辑器」
  （`panel/dbvalue.rs`）。
- ⚠⚠ **量高度用的 Pango 布局要跟 TextView 用同一套折行**（也设
  `layout.set_wrap(WordChar)`）：布局默认按「词」折 ⇒ 长串量出来的行数**偏少**
  ⇒ 弹层高度不够 ⇒ 反倒更容易冒出滚动条。
- ⚠⚠ **断言别「数看得见的滚动条控件」**（实测）：GTK 关掉横向滚动条时
  **不一定改它的 `visible` 属性**（只是不给它分配空间）⇒ 数控件会**假红**
  （我先写成这样，当场假红了一轮）。
  ⇒ 要量**「横向到底有没有可滚的内容」**（调整量 `upper - lower > page_size`）
  —— 那才是用户看得到的事实。
- 护栏：`db_value_smoke` 新增 ⑥-3b（**400 字符无空格长串**）＋ 底部值编辑器
  各一条断言；⚠ **反向验证**：折行改回 `Word` ⇒ 当场红在「长串折不动」。


## 核心规则（改代码前必读）

1. **Rust 主线开发，C 版不再维护**（用户 2026-11-01：「我们现在不需要 c 版本
   了」，但 C 源码**保留**作历史依据与活体对照）。新功能只在仓库根的 Rust 代码里
   做，登记到 `tools/FEATURE_PARITY.md` 的"Rust-only"清单（该文件**已入库**，
   2026-11-11 起）；不再反向移植 C。
   ⚠️ **但 CLI 的外部特性是有契约的**：见下面「命令行参数契约」一节——
   那是**从 C 版源码逐条抄下来的**（C 版 args.c / main.c，2026-11-01 冻结）。
2. **CLI 与 PuTTY 逐字节兼容**（堡垒机无缝替换的生命线）：参数解析、
   `--print-config` 输出、退出码、askpass 协议（`--askpass` + `SSH_ASKPASS`
   指向自身 + `PUTTYPLUS_PW`）、spawn 的 ssh/plink argv 与环境变量。
   ⚠️ **改 `src/args.rs` 之前先跑 `bash tools/cli_contract_check.sh`
   （对照 73 条黄金基准，PASS=73 FAIL=0 才算绿），改完再跑一遍**——基准是
   C 版二进制生成的，对不上就是破坏了契约。
   `tools/compat_check.sh` 是**活体对照**（Rust ↔ C 二进制，81 项：CLI
   矩阵 + 假 ssh/plink 沙箱的 argv/env + selftest 全流程）；C 版删掉后它会
   报「缺 C 版二进制」⇒ **契约检查（cli_contract_check.sh）接手**。
3. **用户可见文案全部中文，两版逐字一致**（对照 c/ 源码里的字符串）。
4. **密码安全**：不进 argv/日志；连接管理器 spawn 用 `PUTTYPLUS_PW_SESSION`
   环境变量传递；Rust 侧用 Zeroizing，释放前抹零。
5. **atoi 语义**（契约要求）：端口等数值原样透传（可负/可溢出，不 clamp）。
   ⚠️ 这是 C 版 `atoi()` 的行为，**不是 bug**，别"顺手修正"。
6. **「点了会做事」的功能 ⇒ 必须有一条真·GUI 冒烟**（阶段 219 记，2026-12-08）。
   ⚠️ **单测根本不进 GUI** ⇒ 测的是存储层与纯函数，**不是「用户点下去会怎样」**。
   阶段 219 的单测 1127 条全绿，程序里却连着两个「一眼就能看出来」的毛病：
   点「新建…」没反应（对话框没 `present()`）、点「保存」不生效
   （`close()` 把回调一起丢了）⇒ **两个单测一个都抓不到**。
   ⇒ 规矩：**凡是「点了会做事」的功能，必须有一条真的去点、真的去输入、
   真的去看结果的冒烟**（放 `examples/`，登记进 `.github/workflows/ci.yml`
   的「GUI 冒烟」名单 ⇒ 每次 CI 都跑）。
   ⇒ **另外**：交付前拿**发布用的那个二进制**（`release/puttyplus`）在 Xvfb 里
   用 xdotool **真点一遍**（别只跑 example —— example 走的是库函数，
   真程序走的是菜单/快捷键那条路）。
7. **测试不许写用户真实配置**：数据库连接配置在 `databases.ini`、连接列表在
   `connections.ini`、SQL 执行历史在 `history.ini`、**列显示设置在
   `columns.ini`**，跑示例/冒烟前用
   `PUTTYPLUS_DB_INI` / `PUTTYPLUS_CONN_INI` / `PUTTYPLUS_HIST_INI` /
   **`PUTTYPLUS_COLS_INI`** 指到临时文件（退出时删掉）。否则一次冒烟就在用户
   配置里塞一条假连接（已经塞出过 `@:0` 这种空会话键的组）。
8. **一个功能一个提交**：每实现一个新功能并测试通过后，立即 git 提交（提交
   信息用中文、说明功能与阶段号，风格对齐现有提交）。不要攒多个功能一起提交，
   也不要把测试没通过的代码提交进去。
8. **传输完不弹窗**（用户 2026-10-27 明确要求）：批次结束只发桌面通知，
   **通知发不出去时也不许弹窗**——桌面没有通知守护进程是最常见的情况，
   兜底成模态窗等于"每传完一批弹一次"。改为在状态栏写一句。失败明细在
   通知正文里，**点通知**才展开汇总窗（用户主动点的，不算"传输完弹窗"）。
   ⚠️ `Notify` 是**异步**的，"守护进程拒收"稍后才回主线程——**最容易弹窗
   的正是那一刻**，所以测这条的单测必须**泵主循环**再数顶层窗口。
9. **⚠️ 往用户机器上装任何东西前必须先请示**（用户 2026-10-29 明确要求）：
   apt / dpkg / pip / cargo install / 装 systemd 服务 / 装数据库服务端……
   一律先问，用户同意再装。装完要**卸干净**（`apt-get purge` + 清残留目录、
   用户、组），别留半截。已有工具（如 `postgresql-client`）可以随便用，
   但**不许顺手升级/重装**。
   ⚠️ **「打包」和「装进系统」是两件事**（用户 2026-10-29 补充）：
   - **打包**（`bash tools/build_deb.sh`，产物落在仓库根）→ 以前是
     可以直接做，**但 2026-10-30 用户改了规矩：测试/开发阶段一律
     不打包、不安装**，要交付时他会另行通知 ⇒ **别再主动打包**
     （打包一次要一两分钟，拖慢迭代）；
   - **装进系统**（`sudo dpkg -i` / `apt install` / 任何写到 `/usr/bin`、
     `/usr/share`、dpkg 数据库的操作）→ **必须先问用户**，问完再动。
   ⛔ **2026-10-29 踩过**：交付阶段 54 时打完包直接 `sudo dpkg -i` 装进系统，
   没先问，被用户当场指出。**别拿"上次也是这么干的"当理由**——交付说明里
   写着"记得重新打包安装"，那说的是**打包**，不是**安装**。
   ⚠️ **2026-10-30 再踩一次**：测试期间顺手打了包（用户正要"加快速度"）。
   ⇒ **测试阶段的默认动作是：改代码 → 跑测试/冒烟 → 截图 → 提交，
   不打包、不安装。**
10. **⚠️ 传输/动画期不许整表重画**（用户 2026-11-11 报「上传时界面整体
    卡死」）：进度更新、呼吸动画、任何每帧变化 ⇒ **只重画受影响的那一行/
    那一个控件**，不许 `view.queue_draw()` 把整棵列表重画一遍。
    ⇒ 整表重画 = 每个可见行新建 Pango 布局 + 量文字宽度 = **主线程一帧
    59ms**（实测）⇒ 远程桌面再乘一个 X 往返 ⇒ GTK 主循环被拖死 ⇒
    **菜单也点不动** ⇒ 积压事件一起回放 ⇒「进度 2% 突然跳到 80%」。
    ⚠️ 详见下面「上传时界面整体卡死」那一节。
11. **⚠️ 断言要选「与实现无关」的度量**（同一次事故的教训）：别断言
    「我们自己调了几次 `queue_draw`」⇒ 改回坏行为照样绿；改成断言
    **实际绘制次数**（`panel/namecell.rs` 的 `draw_count()`）这类
    **外部可见**的量。⚠️ **新断言必须先反向验证**：把修复退回去，
    确认断言当场变红。
12. **⚠️ 单元格里 `=` 开头 = 数据库端表达式**（阶段 85 的「生成值」）：
    `dbmeta::edit_value()` 认这个前缀 ⇒ **原样拼进 SQL**（不加引号）⇒
    库里存的是**数据库算出来的值**（`=CURRENT_TIMESTAMP` / `=gen_random_uuid()`）。
    ⚠️ **只许改 `edit_value`，不许改 `edit_literal`**：后者还被**导入**
    （CSV 批量入库）与**导出脚本**共用 ⇒ 那些地方的文本是**数据**，
    绝不能当 SQL 执行（改了就是导入漏洞）。
13. **⚠️ 别把 GTK 的 "Deprecated" 当成"功能没了"**（阶段 85 踩过）：
    `TreeViewColumn::set_resizable` 标着 "Deprecated: 4.10"，台账里一度
    读成「GTK4 里没有交互式调宽」⇒ **差点白写一整套 GestureDrag 手势**。
    实际：那个 deprecation 说的是 **TreeView / TreeViewColumn 整个过时**
    （该换 `GtkColumnView`），**拖列宽照样能用**（抓住列按钮的外边缘）。
    ⇒ **写「某功能 GTK 没有」之前，先用实验证一下**（把它关掉，看行为在不
    在变）——本机 `/home/fwt/workspace/gtk` 有 GTK 源码可查
    （⚠️ `gtk/gtktreeviewcolumn.c` 在 **`gtk/deprecated/`** 下面）。
14. **⚠️ GTK 的多个手势之间，「谁先谁后」不保证**（阶段 86-④ 踩过）：
    同一个控件上同时挂 `GestureClick` 与 `GestureDrag` 时，实测
    **`drag-begin` 比 `click pressed` 先到**（两个信号都响了，但顺序不保证
    稳定）⇒ 「单击清选区」那一下会把**刚拖出来的选区清掉** ⇒ 症状是
    **"拖了没反应"**（很迷惑：手势明明响了，只是结果被后到的那下抹掉了）。
    ⇒ **凡是「一个手势的回调会清掉另一个手势刚建立的状态」，回调里先看
    状态标志**（本例是「正在拖选」），别假设顺序。
    ⚠️ 排查这类问题别猜：**在各个回调里打一行 `eprintln!` 探针**，
    一次就能看清"到底调没调到、顺序是啥"（本例就是这样定位到的）。

## 命令行参数契约（C 版基线，2026-11-01 冻结）

⚠️ **C 版不再维护，但它的命令行外部特性是"堡垒机无缝替换 PuTTY"的���命线**
（用户 2026-11-01：「我们现在不需要 c 版本了，但是你需要把 c 版本的命令行
参数写到 AGENTS.md，每次要严格遵守，确保命令行的外部特性不变」）。

⇒ **这份契约就是从 C 版源码逐条抄下来的**（`c/src/args.c` + `c/src/main.c`
+ `c/src/term.c`）。C 版删掉之后，契约靠**下面两样东西**活着：

| 东西 | 位置 | 作用 |
|---|---|---|
| 契约条文 | 本节 | 人读的规范（参数表 + 细则） |
| **黄金基准** | `tools/cli_contract/golden/*.txt`（73 条） | C 版二进制**生成一次**的 `--print-config` 输出（stdout + stderr + 退出码） |
| **检查脚本** | `tools/cli_contract_check.sh` | Rust 版逐条对照黄金基准 ⇒ **PASS=73 FAIL=0** |

```bash
bash tools/cli_contract_check.sh          # 检查 Rust 版（日常跑这个）
bash tools/cli_contract_check.sh --gen    # 用 C 版二进制重新生成基准
                                               #（只在 C 版还在时需要）
```

⚠️ **改 `src/args.rs` 的规矩**：改之前跑一遍（先绿）→ 改 → 再跑一遍
（**必须还是 PASS=73 FAIL=0**）。对不上只有两种可能：① **破坏了契约**
（必须改回来）；② **故意扩了对外行为**（那要先想清楚"堡垒机那边的 PuTTY
调用方会看到什么"，并同步改本节 + 重新生成基准）。

### 参数总表

| 参数 | 带值 | 语义（= C 版行为） | 落到哪 |
|---|---|---|---|
| `-ssh` `-telnet` `-rlogin` `-raw` `-serial` | 否 | **协议开关** | `proto` |
| `-N` | 否 | 不开 shell | `no_shell` |
| `-t` | 否 | 强制分配 pty | `force_pty` |
| `-T` | 否 | 禁用 pty | `no_pty` |
| `-4` / `-6` | 否 | 强制 IPv4 / IPv6 | `ipv4` / `ipv6` |
| `-C` | 否 | 压缩 | `compress` |
| `-v` | 否 | 详细 | `verbose` |
| `-batch` | 否 | 批处理（不交互） | `batch` |
| `-A` `-a` `-1` `-2` `-no-antispoof` `-share` `-noshare` `-beep` `-logappend` `-noagent` `-agent` | 否 | **接受但忽略**（**不告警**） | — |
| `--` | 否 | 选项结束，之后全是位置参数 | `end_of_opts` |
| `-P <port>` | 是 | 端口（**atoi 语义**） | `port` |
| `-l <user>` | 是 | 登录用户 | `user` |
| `-pw <pw>` | 是 | 密码 | `password` |
| `-pwfile <f>` | 是 | 密码文件：**只取第一行**，去掉行尾空白（含 `\r`） | `password` |
| `-i <key>` | 是 | 私钥路径（开头的 `~` / `~/` 展开成 home） | `keyfile` |
| `-m <f>` | 是 | 远程命令 = 文件**全部**内容 | `remote_cmd` |
| `-L <spec>` | 是 | 本地转发 | `forwards` += `L:spec` |
| `-R <spec>` | 是 | 远程转发 | `forwards` += `R:spec` |
| `-D <spec>` | 是 | SOCKS 代理 | `forwards` += `D:spec` |
| `-load <session>` | 是 | 载入 PuTTY 会话（`~/.putty/sessions/<name>`） | `session_name` |
| `-proxycmd <cmd>` | 是 | 代理命令 | `proxycmd` |
| `-hostkey <s>` | 是 | **接受但忽略** | — |
| `-sercfg <s>` | 是 | 串口参数（**C 版忽略**；Rust 版真的用） | `serial_*` |
| `-title <t>` | 是 | 窗口标题（堡垒机 launcher 传「账号@设备IP」） | `title` |
| `-title=<t>` | 连值 | 同 `-title <t>` | `title` |
| `-loghost <s>` | 是 | **接受但忽略** | — |
| `-sessionlog <f>` | 是 | **接受但忽略** | — |
| **位置参数** | — | 第一个 = `[user@]host` 或会话名；**其后全部** = 远程命令 | `host`/`user`/`remote_cmd` |
| **未知参数** | — | 告警「忽略未知参数: X」并跳过，**且不吞掉后面的值** | — |

### 细则（最容易踩的几条）

1. **端口是 atoi 语义**：`atoi()` 原样透传，**不 clamp**。`-P 99999999999`、
   `-P abc`（得 0 ⇒ 走默认端口）、`-P -1` 都照旧透传。
2. **未知参数不吞值**：`puttyplus -nosuch h` ⇒ `host=h`（`h` 不被 `-nosuch`
   吃掉）——这是堡垒机多传 GUI 专用参数时程序不炸的关键。
3. **缺值只告警不退出**：`-P`（后面没值）⇒ 告警「参数 -P 缺少值，已忽略」，
   继续解析后面的参数。
4. **位置参数的顺序**：第一个位置参数是 host（或会话名），**其后所有**位置
   参数拼成远程命令（空格分隔）；`--` 之后的位置参数也一样。
5. **`user@host` 只在 host 还是空时拆**；`-load` 载入的会话里的 `HostName`
   会被**命令行上的 host 覆盖**（会话给的端口/用户保留）。
6. **默认值**：端口为 0 ⇒ ssh=22 / telnet=23 / rlogin=513 / 其它=22；
   用户为空 ⇒ 当前登录用户；密码为空 ⇒ 读环境变量 **`SSHPASS`**（sshpass
   约定），命令行 `-pw` 优先。
7. **`-pwfile` 只取第一行**（行尾 `\r` 也去掉）；**`-m` 取文件全部内容**。
8. **`-i` 的 `~` 展开**：只有开头的 `~` 或 `~/` 展开；`~user/x` **不展开**。
9. **`-title=` 连值**与 `-title x` 等价；`-title=`（等号后为空）⇒ 标题为空串。
10. **解析告警不进 `--print-config`**：告警只显示在 GUI 的「以下 PuTTY 参数
    被忽略或需要留意」对话框里。
11. ⚠️ **`-serial` 是不带值的协议开关**（串口设备路径走**位置参数**）：
    `puttyplus -serial -P 115200 /dev/ttyUSB0`。⚠️ Rust 版曾经让它**吃掉
    后一个参数**⇒ `-P` 被当成设备路径、端口与设备全乱（阶段 95 修掉，
    契约检查的第 2、7 条用例就是钉这个的）。

### `--print-config` 的输出格式（逐字节固定）

```
proto=<proto> host=<host> port=<port> user=<user>
password=<set|-> keyfile=<keyfile|-> session=<session|->
title=<title|->
flags: N=<0|1> t=<0|1> T=<0|1> v4=<0|1> v6=<0|1> C=<0|1> v=<0|1> batch=<0|1>
forwards=<个数> remote_cmd=<set|->
  fwd[0]=<L|R|D>:spec
```

⚠️ **密码只打 `<set>`，绝不打明文**；`remote_cmd` 同理只打 `<set>`。
⚠️ `--print-config` **只在 argv[1] 那个位置才触发**：`puttyplus h --print-config`
不会打印，而是照常开 GUI。

### argv[1] 的特殊模式（C 版就有）

| argv[1] | 行为 | 退出码 |
|---|---|---|
| `--print-config` | 打印上面那几行，**不启动 GUI** | 0 |
| `--sftp-selftest <host> <port> <user> [pw]` | SFTP 自检 | 0/1 |
| `--askpass` | **不启动 GUI**：把 `PUTTYPLUS_PW` 的内容打到 stdout（后面跟一个 `\n`） | 0 |

- `--sftp-selftest` 缺参数 ⇒ stderr 打印「用法: `<argv0>` --sftp-selftest
  <host> <port> <user> [password]」，退出码 **2**。
- **askpass 协议**：ssh 会调 `SSH_ASKPASS=<puttyplus 自身路径> puttyplus` ⇒
  程序发现**自己就是 `SSH_ASKPASS` 指向的那个路径**时**自动进入 askpass
  模式**（不需要显式 `--askpass`）；输出密码后立刻 `_exit(0)`，不做任何清理。
  ⚠️ 判定靠 **`/proc/self/exe` 与 `SSH_ASKPASS` 的 realpath 相同**；显式
  `--askpass` 与环境变量隐式**两条路都要支持**。

### spawn 出去的子进程 argv（终端侧）

- **ssh**：`<ssh> [-p <port>] [-l <user>] [-i <key>] [-L|-R|-D <spec>]…
  [-N][-t][-T][-4][-6][-C][-v] [-o BatchMode=yes] -o
  StrictHostKeyChecking=accept-new -o ServerAliveInterval=30 -o
  ServerAliveCountMax=3 [-o ProxyCommand=<cmd>] -- <host> [remote_cmd]`
  - ⚠️ **回环目标多两条 `-o`**（`UserKnownHostsFile=/dev/null` +
    `GlobalKnownHostsFile=/dev/null`，插在 `StrictHostKeyChecking` 之后）：
    **只在 host 是回环时加**（`backend::conn::is_loopback`）⇒ 普通主机的
    argv **一个字节都不变**。
    ⇒ **为什么**：堡垒机在本地开**随机端口**、隧道**按访问轮换主机密钥**
    ⇒ OpenSSH 按 `[host]:port` 记的 known_hosts **必然对不上** ⇒
    `REMOTE HOST IDENTIFICATION HAS CHANGED` + **硬失败（255）**
    ⇒ 用户报「在堡垒机上分屏失败」。
    ⇒ 与**进程内那条路**（russh，`conn.rs` 的 `is_loopback` ⇒ 回环直接
    放行）和 **C 版**（`sftp_backend.c` 同样跳过）保持一致。
    ⇒ ⚠️ **`StrictHostKeyChecking=no` 不是解法**：实测它照样刷那句吓人的
    警告（只是不失败）⇒ 必须是「压根没有 known_hosts 可查」。
- **plink**：`<plink> -<proto> -P <port> [-l <user>] [-pw <pw>] [-i <key>]
  [-L|-R|-D <spec>]… [-N][-t][-T][-4][-6][-C][-v][-batch] <host> [remote_cmd]`
- ⚠️ **端口是 22 时不加 `-p`**（C 版 `if (o->port != 22)`）——别"顺手改成总是加"。
- ⚠️ ssh 的 `-o` **顺序固定**：`BatchMode=yes`（仅 `-batch` 时）→
  `StrictHostKeyChecking=accept-new` → `ServerAliveInterval=30` →
  `ServerAliveCountMax=3` →（有代理时）`ProxyCommand=…`。
- ⚠️ plink 的密码是**明文进 argv**（plink 就这样）⇒ Rust 版默认走 ssh；
  用 plink 时密码**只**经 `PUTTYPLUS_PW_SESSION` 环境变量传，别自己拼 `-pw`。

### Rust 内部的扩展（**不属于对外契约**）

这几个是 Rust 版自己用的，**别当成 PuTTY 兼容面**：

- `--bridge-telnet <host> <port>` / `--bridge-serial <设备> [sercfg]`：终端桥
  子进程模式（telnet / 串口会话的 VTE 子进程就是本程序自己）。
- `--sftp-selftest` 的**第 7 个参数**（`argv[6]`）= ProxyCommand（Rust 扩展，
  C 版没有）；缺省不影响。
- 连接管理器的「在新窗口打开」会 spawn 自身，密码走 `PUTTYPLUS_PW_SESSION`
  环境变量（**不进 argv**）。

## 环境坑（本机特有）

- `rustc`/`cargo` 的 rustup 代理被沙箱干扰（报 "unknown proxy name"）：命令前加
  `export PATH=$HOME/.rustup/toolchains/stable-x86_64-unknown-linux-gnu/bin:$PATH`。
- `import`/`pkill`/`head` 等被 ZCode.AppImage 包装：截图用 `/usr/bin/scrot`，
  杀进程用 `kill $(pgrep ...)` 而非 pkill；`make` 输出前缀显示 ZCode.AppImage
  但功能正常，"无需做任何事"常表示前一次调用已构建成功。
- python 脚本做批量文本替换后会**静默失败于结构不匹配**（发生过两次）：
  替换后必须 grep 验证落地。
- ⚠ **「关机了没有」要查日志，不要臆测**（2026-11-24 用户纠正）：
  - 我当时看到「用户还在发消息」就断定「机器还开着、关机没执行」⇒ **错的**
    ⇒ 实际 `shutdown -h +2` **执行成功**（08:34:45 下电，停到 19:46 才开机）；
  - ⇒ **判据**：`last -x | head`（有 `shutdown system down …` 那行 ⇒ 真的停了）
    ＋ `uptime -s`（本次开机时间）；`journalctl | grep COMMAND=/usr/sbin/shutdown`
    能看到**取消 / 重新安排**的每一条；
  - ⚠ **本机 `shutdown -c` 会把已安排的关机取消掉** ⇒ 想改时间就
    `shutdown -c` 之后**立刻**重新 `shutdown -h +N`（两次都会进日志，别只做前一半）。

## gtk4-rs 0.11 已踩过的坑

- ⚠️ **GTK4 的 CSS 选择器匹配的是「节点名」不是控件类型**（2026-11-11 查 GTK
  4.25 源码 `gtk/gtklabel.c` 的 `gtk_widget_class_set_css_name` 得出）：
  ① 按钮里的文字是**一个独立的 `label` 节点** ⇒ 我们主题里那条 blanket 规则
  `label { color: @pp_fg }` 给它一个**显式**颜色 ⇒ 按钮自己的
  `color: @pp_on_accent`（**只是继承**下去）被盖掉 ⇒ 浅色主题下 = 强调蓝底 +
  深色字（用户 2026-11-11 报：首选项里选中的「标准」「中」两个按钮）。
  ⇒ **凡是给容器设了状态色的，容器里的 label 都要单独再定一条**
  （`button:checked label { … }`）。
  ⚠️ `GtkToggleButton` 的节点名就是 `button`（`gtk/gtktogglebutton.c`）⇒
  `button:checked` **匹配得上**，只是颜色没传到里面的文字；
  ② **自己画的 cell renderer，取色要自己算对状态**：文件列表的文件名列是
  我们自己画的（`panel/namecell.rs`）⇒ 颜色由我们取 ⇒ 少算 `:focus` ⇒ 拿
  `:selected` 的深色字画在 GTK 的实心强调底上 = 蓝底黑字（其余列是 GTK 自己
  画的 ⇒ 是白的 ⇒ 只有文件名看不清）。
  ⚠️ `:focus` **只在树视图真有键盘焦点时**才算（跟 GTK 的
  `gtk_cell_renderer_get_state()` 一个口径）⇒ 否则「点别处之后」光标行底色
  退回浅色、字还是白的 ⇒ 白字压浅底 = 看不见。
  ⚠️ **CSS 单测别只 `contains()` 半句话**（注释里也写着那句话 ⇒ 删掉规则
  单测照样绿 = 假阳性）⇒ 要匹配**规则块本身**；
- ⚠️ **GTK 的 `mix()` 权重是「第二个颜色的占比」**：`mix(#ff0000, #0000ff, 0.25)`
  = **75% 红 + 25% 蓝** ⇒ 想要「淡强调底」得写 `mix(accent, bg, 0.86)`。
  ⚠️ 别当成「第一个颜色的权重」（差一次就反了）。实测法（不用截图）：
  CSS 里 `@define-color x mix(...)` + `style_context().lookup_color("x")`
  ⇒ 直接读出算出来的 RGBA；
- **GTK4 的 `TreePath` 没有 `parent()`**（GTK3 有）：找父行得用
  `path.indices()` 拿下标，再 `TreePath::from_indices(&idxs[..len-1])` 重建父路径；
  写 `child.parent()` 会编译到 `MountOperation::parent` 上去（报"方法名不匹配"）；
- ⚠️⚠️ **`cargo test --lib` 里绝不许初始化 GTK**（2026-11-23 踩过，代价很大）：
  测试跑在 libtest 的 **worker 线程**上 ⇒ **同一批测试里总有一个线程会抢到
  GTK 的初始化权** ⇒ 只有那个测试会真跑、其余跳过 ⇒ **「哪些测试会碰 GTK」
  取决于谁抢赢**（**会随测试增减而变**！）⇒ 而 GTK4 要求控件也在主线程上
  创建 ⇒ **Windows 的 Win32 后端在 worker 线程里创建控件会挂住**
  ⇒ ⚠️ **`catch_unwind` 只防 panic，防不住死锁**
  ⇒ v0.9.3 那轮 Windows CI 的单测**卡了 109 分钟**被 job 上限砍掉，
  **连带 Release 出不来**（job 日志与 artifact 都要登录才拿得到 ⇒ 当时连
  「卡在哪个用例」都查不出来）。
  ⇒ **规矩**：单测里**只认「主线程已经初始化好了」**
  （`gtk::is_initialized_main_thread()` 在 worker 线程上恒为 false ⇒ 干净地
  跳过）⇒ **GTK 相关的断言必须放进 example 冒烟**（冒烟在主线程跑，
  `gtk::init()` 成功），别指望单测兜底。
  ⚠️ **本地有 xvfb 时也别在单测里 init**（实测：worker 线程上 `gtk::init()`
  在 X11 下**会成功**，于是那条测试就真跑了 ⇒ 行为**随测试增减而漂**）。
  ⚠️ 顺带：**CI 的单测步骤要自己限时**（`.github/workflows/ci-windows.yml`
  里限 45 分钟）⇒ 超时就把**卡住的那个用例**报成公开注解
  （libtest 在用例**开始时**就打印 `test <名字> ... `，跑完才补 `ok`
  ⇒ 卡住的那行是「**开了头、没结果**」⇒ 照这个就能精确点名）；
- CellRenderer 必须 `column.pack_start()` 否则列空白（不报错）；
- **`pack_start()` 不会绑定 `text` 属性**：还要显式
  `column.add_attribute(&renderer, "text", col)`（列号是 i32），否则单元格
  全空白而列头照常显示（看着像"查出来是空的"）；
- **TreeView 对"没有子节点的行"不画展开箭头，`expand_row()` 也是静默无效**
  （不发 `row-expanded`）；要靠"展开才查"做懒加载，得先给节点挂一个占位
  子节点（如「载入中…」），真数据回来再摘掉；**摘掉占位后必须把父行重新
  展开**（摘占位会让 GTK 认为该行没孩子从而折叠它，而展开一个父行折叠的
  行同样无效）；
- **TreeView 的展开箭头和缩进画在第一列**：越深的节点留给第一列文字的宽度
  越少，第一列只有两三个字的内容会缩成 "…"（`min_width` 在这条路径上不
  顶用，实测把 `min_width` 设成 200 才会变宽）。类型信息要并进第二列；
- ⚠️ **`TreeViewColumn::set_widget()` 只换列头、不动列内容**（2026-10-29 实测，
  探针截图 `/tmp/tvc_probe*.png`）：可以放心用它做「列名 + 类型小字 + ⋮」
  这种自定义列头（dbx 风格），**列数据照常渲染**。
  ⚠️ 但 **`set_title()` 也要留着**：`set_widget` 只影响显示，`title` 属性
  还得有值——导出、过滤条件编辑器、列类型映射都靠 `col.title()` 拿列名，
  少写一句 `set_title` 那里就全是空串。
  ⚠️ 自定义列头 widget 里点子控件**仍会冒泡**到列头按钮（= 排序照样触发），
  得自己记个标志把那次排序吃掉；
- **深遍历 `GtkTreeStore` 不能用 `iter_next`**：在子行上调 `iter_children`
  会让**上层**的 iter 失效，递归两层后顶层 `iter_next` 直接返回 false，
  树只走了一半（测试钩子据此误报"树上没挂出子节点"，差点当成真 bug 去改树）。
  可靠写法是**按路径走**：`TreePath::from_indices(&[i])` + `append_index(i)`
  + `store.iter(&path)`，每步从根重新定位；
- ⚠️ **清空树时别把根节点也抹掉**：`DbTree::clear()` 一开始是
  `store.clear()` + `nodes.clear()`——**根节点也没了**，之后 `reload()`
  找不到根节点就直接 return，**树再也长不回来**。症状是「CSV 导入完
  对象树变空白」——刷新按钮也不管用（没有根节点可刷）。现在根节点的标签
  单独记一份（`root_label`），`reload()` 找不到根节点时按它重建；
  导入完要用 `reload()` 而不是 `clear()`。
- ⚠️ **`MenuButton::set_popover()` 自己就会给 popover 设父级**：别再手动
  `pop.set_parent(&btn)`——会报 `gtk_widget_set_parent: assertion
  'gtk_widget_get_parent (widget) == NULL' failed`（同一个 widget 被设两次
  父级）。这是 `set_parent` 那一类断言的又一个变体。
  → 统一菜单构件 `menu.rs` 里因此分了两个：`popover(parent)`（自己挂父）
  与 **`popover_detached()`（不挂父，给 `MenuButton::set_popover()` 用）**。
- ⚠️ **菜单统一后只有一个构件：`src/menu.rs`**。别再手搓
  `Button::with_label` + `flat` 类——那样**鼠标划过不高亮**（普通按钮没挂
  Motion 控制器；Popover 里 CSS `:hover` 常只更新 PRELIGHT 不刷背景，高亮
  全靠 `menu::attach_hover()` 显式加 `pp-menu-hover` 类）。
  原生 `gio::Menu` 模型（`PopoverMenu` / `PopoverMenuBar`）也不行：没图标、
  hover 样式对不上。改用 `menu::item(icon, label, accel)` +
  `menu::body()` + `menu::popover_detached()`。
- ⚠️ **`MenuButton` 自带的小三角压不掉**（GTK 4.18 里那不是普通 image
  节点，CSS `opacity: 0` 无效）。菜单栏要干净就**用普通 `gtk::Button`**，
  弹层自己 `set_parent(&btn)`，点按钮 `pop.popup()`。
- ⚠️ **CSS 后代选择器会漏进弹层**：弹层是按钮的子控件，
  `button.pp-menubar-item image { … }` 会把弹层里的**菜单图标一起命中**
  ——图标凭空消失（2026-10-28 实测）。给菜单栏写样式时别用后代选择器碰
  `image`。
- ⚠️ **菜单项按钮没有 `label` 属性**：`menu::item` 建的按钮 child 是一层
  Box（图标 + 文字 Label），`b.label()` 返回 `None`。e2e 里按文案找菜单项
  要走后代 Label（`db_ui_e2e.rs::button_text`）。
- ⚠️ **菜单项只建一次，文字/图标要后改**（阶段 58）：右键菜单的项在
  `install_row_menu` 里建好反复用，状态变了（「启用转发」↔「停用转发」）只能
  后改——`menu::set_item_label` / `menu::set_item_icon` 钻进按钮的 child Box 里
  找带 `pp-menu-label` / `pp-menu-icon` 类的那个 Label / Image。
- **回调里别再借 `RefCell`**：`changed` 回调触发时上层往往已经持着借用
  （`change_proto` 改字段 → 回调 → 再借同一个 RefCell = panic）。把要共享的
  状态用 `Rc<Cell<bool>>` / `Rc<RefCell<String>>` 单独拎出来，回调只抓它；
- **RefCell 的借用别跨 `match` / `if let` 撑着**：`match x.borrow().as_ref()`
  里那个临时 `Ref` 会活到整个 match 结束，在分支里再 `borrow_mut()` 就是双重
  借用 → panic。症状很迷惑：第一次操作"看着成功"，**第二次的结果刷不进去**，
  同时 GTK 报 `gtk_box_append: assertion 'gtk_widget_get_parent (child) ==
  NULL'`（东西建完没存下来，第二次又建一个，同一个 widget 被塞进第二个容器）。
  先 `let v = x.borrow().clone();` 把借用结束掉；
- **同一个 widget 别 append 进两个 Box**：GTK4 会报 `gtk_box_append: assertion
  'gtk_widget_get_parent (child) == NULL' failed`（第二个容器抢不走）——不是
  panic，只是那一份没显示出来，很容易漏看；
- **包内容的 `ScrolledWindow` 必须 `set_vexpand(true)`**（2026-10 实测）：
  不撑的话滚动窗口只按**内容高度**占位——树里当时只有一行，整个控件就缩成
  一行高，后面挂上来的子节点**全被裁掉**（模型里有、屏幕上没有，看着像
  "数据没加载出来"）。用户报的「连上数据库后左侧只显示一行」就是这个：
  `dbui.rs` 的 `tree_sw` 漏了 `vexpand`。**凡是"里面放列表/树"的滚动窗口
  都要撑满**（`set_size_request` 只管最小高度，不管"要不要占满剩余空间"）；
- **e2e 查模型 ≠ 查视图**：模型里明明有「public」这一行，屏幕上却一行都
  没有——只断言**模型行数**永远查不出这类问题。查**视图**要用
  `TreeView::visible_range()`（GTK4 没有 `get_visible_range` 的老写法，
  直接 `visible_range()`），断言"可见范围的最深路径 ≥ 1"；
- **背景 `DrawingArea` 必须给尺寸**（2026-10 实测）：它默认**不申请任何
  空间**，放进容器里就是 0×0——画的东西一条都看不见（ER 图的连线全没了，
  表框照常显示，看着特别像"图只有表没有关系"）。要给 `set_size_request`。
- **cairo 的"玩具文字"接口只认 ASCII**：`Context::show_text` 画中文会变成
  一堆问号。**要显示中文就用真控件**（Label / TextView）——字体、主题色、
  省略号全都自动对。所以 ER 图的表框是真实 Label，连线才用画布画。
- **拖动容器里的子控件要用 `move_`，不要 `put`**：`gtk::Fixed::put` 会把已经
  在里面的控件 unparent 再挂回去，**正在进行的拖动手势会被打断**；
  `move_` 只挪位置。
- **`gtk4-rs` 没绑 `n_press`，但信号参数里有**：`GestureClick::connect_pressed`
  的回调签名是 `(gesture, n_press, x, y)`——第二个参数就是按压次数，
  判双击用它（别去找 `n_press()` 方法，找不到）。
- **e2e 截图前要装主题**：自定义 CSS 类（`add_css_class`）只在
  `theme::apply()` 之后才生效。e2e 不装主题的话，截图里那些自定义样式的
  控件全是"没上妆"的样子（ER 图的表框没有边框和表头底色），**截图就白拍了**。
- DropTarget 构造只收单个 GType，多类型挂多个 target；
- **自绘 chip 标志别加 `flat`**：Adwaita 的 `button.flat` 是
  `background-color: transparent`，优先级比自定义 `.pp-chip` 高——加了 chip
  的底色就没了，标志变成"一串白字"（看着跟没标志一样）。换状态配色时也
  **别把基础类摘掉**：`.pp-chip` 身上带着底色、圆角、内边距，只该换
  「状态类」（`pp-chip-ok` / `-warn` / `-err`）。见 `vaultui::badge_button`；
- **Label 在页签里会被压成「…」**：只设 `max_width_chars` 不够——label 的最小
  宽度是 0，notebook 分页签时把它挤到只剩省略号（三个页签全变成「… ×」，
  用户认不出哪个是哪个）。必须给 `width_chars` 一个**最小宽度**；而且宽度要
  按**显示列**算，**一个汉字占两列**（`width_chars(4)` 只放得下两个汉字，
  「数据库」会被截成「数…」）。子标签页签头见 `panel/subtabs.rs::display_width`；
- glib 0.22 已移除 `MainContext::channel`，用 `async_channel` + 主线程
  `spawn_local` 循环；
- ⚠️ **改容器结构前先查"谁依赖某个控件的父容器是什么类型"**：阶段 12 把
  终端改成**子标签**后，终端面板的父容器从 `Paned` 变成了 notebook 的页面
  容器（`Box`），而 `split_index` 的做法是「把目标面板塞进新 `Paned`、再把
  新 Paned 换回原位」——**要求父容器本身是 `Paned`**，拿不到就**静默
  `return`**（不报错、不 panic）。于是「左右分屏」「上下分屏」点了跟没点
  一样，**拖了一年半才被用户报出来**。这类"把控件塞进新容器再换回原位"的
  实现，父容器类型是**隐式契约**，改结构时必须一起改。
  - 现在的做法：终端子页签内容套一层**单子控件的 `gtk::Paned`**
    （`tabs.rs::term_container`）——GTK4 里单子控件的 Paned 会让子控件占满
    全区，外面看不出来。
- ⚠️ **「只剩一块就不动」的守卫会变成永远 no-op**：`close_pane_index` 原本
  「只剩一块面板时不动」（没有另一半可顶上来），本意合理；但上游的分屏一旦
  坏掉，就**永远只有一块** → 这条守卫把「关闭当前终端」也一起废掉了。
  **一个功能坏了，另一个跟着坏、且症状完全不同**时，先怀疑共享前提。
- ⚠️ **容器树要按"拥有者"分组，别按"标签"分组**：阶段 37 之前布局树是
  Tab 级的一棵（`Tab.layout`），**额外终端子页签**（子标签栏「+」新建的）
  的面板不在任何树里 → 在那些页签上点分屏也是没反应。现在改成
  `Tab.layouts: Vec<(u64, PaneLayout)>`（每个终端子页签一棵）。
  ⚠️ 关掉一个子页签时要**把它的树一并摘掉**，并对树里分屏出来的副面板
  `shutdown()`——它们不在 `term_pages` 里，漏了就留下一堆野 ssh 进程。
- ⚠️ **GTK4 的 `GtkPopover` 没有 modal 概念**：那是 GTK3 `GtkMenu` 的东西，
  GTK4 里**没有** `gtk_popover_set_modal`，gtk4-rs 自然也没绑定
  `set_modal`（别照着 GTK3 的经验去写，编译不过）。弹层开着时
  **motion 照常派发到别的按钮上**，`autohide` 默认开着（点别处自动收起）。
  顶栏菜单栏的「悬停切换」（鼠标移到另一个菜单上那个菜单自动打开）就是靠
  给标题按钮挂 **`EventControllerMotion`** 实现的（`menu.rs::MenuBar`）——
  ⚠️ **只接 `clicked` 的话就只能点两下**（用户 2026-10-28 报的就是这个，
  是阶段 36 自绘菜单栏时漏的）。
- ⚠️ **图标按钮的文字要去处有个"三个地方"**（阶段 39）：改成纯图标后，
  ① 按钮自己的 tooltip（必须有，否则用户不知道它是干什么的）；② **界面
  上提到按钮名的说明文字**（工作台空状态原来写「写 SQL 点「执行」」——
  按钮变图标了，提示还指着旧文字就指空了，要改成「点 ▶」）；③ **文档 /
  冒烟里按文案找按钮的代码**（`find_button_by_label` 之类会突然找不到）。
  验证靠 `examples/icon_btn_smoke.rs`：断言按钮的 **child 是 `Image`
  （纯图标）**且**都有非空 tooltip**——少一条界面就悄悄退化回"一排字"，
  还不报错。⚠️ **范围只到按钮条**：弹窗对话框里的「保存修改 / 放弃修改」
  保持文字（表单动作，光看图标分不出来）。
- ⚠️ **调样式要量，别凭感觉**：「宽度太大」这类反馈光看截图很难判断改够
  没有。`examples/ui_shot.rs` 有 `menubar` 模式逐项打印按钮宽度
  （`cargo run --example ui_shot -- menubar`），改前改后各量一次才有数
  （阶段 40：每项 43px→35px，总宽 301→245）。
  ⚠️ **ui_shot 不会自行退出**（结尾 `MainLoop::new(None, false).run()`），
  得用 `timeout 30 cargo run ...` 跑，否则一直挂着。
- ⚠️ **「宽度太大」光调样式是不够的**（阶段 41 的教训）：阶段 40 把
  padding/字号收了一轮，301→245px（-19%），用户直接回「**我看不出变化啊**」，
  卸掉旧包改跑新 build 还是「为什么还不行呢」。**样式微调有天花板**——
  收到"挤成一团"之前顶多 -20%，肉眼分辨不出来。**要让用户一眼看出差别，
  只能动结构**：阶段 41 把顶级菜单从 7 个减到 5 个（编辑并入终端、帮助
  并入工具），总宽 **301 → 160px（-47%）**。
- ⚠️ **菜单表挪到了 lib（`src/topmenus.rs`）**：原来它在 `main.rs` 里，
  `ui_shot` 量宽度只能**手抄一份标题列表**——抄本会随菜单增删漂移
  （阶段 41 菜单从 7 减到 5 时抄本还是 7 项，**量了个寂寞**）。
  现在用 `topmenus::top_menu_titles()` 取**真实标题**，别再手抄。
- ⚠️ **e2e 走测试钩子 ≠ 用户点真实按钮**：用户 2026-10-28 报「数据库的
  提交和回滚按钮都是禁用的，改了数据之后也点不了」——而 e2e 里这段流程走
  的是测试钩子 `dbui::grid_save()`，**直接调内部函数 `do_save()`**，
  **从来不点真实按钮**。钩子绕过了整个按钮层，按钮灰着也照样"通过"。
  ⚠️ **和「e2e 查模型 ≠ 查视图」是同一类毛病**：测的不是用户实际交互的
  那一层，就等于没测。修法：交出**真实按钮**（`dbui::edit_toolbar_buttons()`）
  并断言 `is_sensitive()`。⚠️ **新加的断言要验证过它真抓得住**：临时回退
  修复跑一遍 e2e，确认它**失败**了再还原。
- ⚠️ **可见 ≠ 可点**（同上一条）：`set_visible(true)` 不会让
  `sensitive(false)` 的按钮能点。按钮建出来时 `set_sensitive(false)` 的，
  进了对应状态**必须一起把 sensitive 打开**——否则用户看到的是两个**灰**
  按钮，点了没反应，界面还不报错。
  ⚠️ 但**别乱动别人的 sensitive**：像「编辑 / 插入行 / 删除行」能不能点
  取决于"目标是不是可编辑的表"（视图表不能编辑），由别处按 `editable` 设，
  在工具栏切换函数里覆盖掉会让视图表也能进编辑模式。
- ⚠️ **菜单项与 action 要对账**（`topmenus::missing_actions`）：菜单并来
  并去最容易出的错是"**菜单项还在、action 没了**"——点了没反应、界面
  不报错，排查起来能磨一天。`main.rs` 启动时拿实际注册过的 action 对
  一遍，缺了往 stderr 打一行（`[菜单] 顶级菜单「X」的「Y」引用了未注册
  的 action：Z`）。改菜单时**别把 `act!` 一起删了**——删菜单项不影响
  快捷键，`act!` 是快捷键与菜单的公共底座。
- ⚠️ **交付前记得重新打包**（产物放仓库根，用户自己装或经他同意再装）：
  用户跑的是 `/usr/bin/puttyplus`（dpkg 装的 deb）。改完源码不
  `bash tools/build_deb.sh`，仓库里就没有新包——这正是上一轮
  "看不出变化"的直接原因。⚠️ **打包 ≠ 安装**：`sudo dpkg -i` 属于
  "往用户机器上装东西"，**必须先请示用户**（见核心规则第 9 条）。
- ⚠️ **GtkPopover 的四个脾气（阶段 54 实测，做菜单必读）**：
  1. **默认居中对着锚点**，没有左对齐开关（`set_pointing_to` 只换锚点、
     不改对齐方式）→ 要左对齐只能自己算 `set_offset`（见 `menu.rs` 的
     `base_rel_x` / `POPOVER_TRIM`）。
  2. **`translate_coordinates` 量到的位置含已施加的偏移**（偏移加在表面
     上），拿它当"基准位置"会把菜单又拉回去——**校准时必须减掉偏移**。
  3. **表面在 X11 上是不透明的**：没画到的像素是**黑块**。所以弹层背景
     不能写 `transparent`（圆角外会出现黑角），`box-shadow` 也不能要
     （GTK4 把它画成不透明黑块，整张菜单被 34px 黑框包住）。
  4. **只有真实指针事件才会让弹层 map**：`emit_clicked()` 或直接
     `popup()` 都弹不出来（`is_visible()` 一直是 false）→ 测弹层位置
     必须用 xdotool 挪真指针点。
- Application 必须 `NON_UNIQUE`（C 版无单实例语义，堡垒机连开多窗口）；
- ⚠️ **文字会被容器高度削掉（阶段 60 实测，做任何带文字的控件都得读）**：
  GTK4 的 `GtkLabel` 在**分配高度恰好等于**文字自然高度（ascent+descent）时，
  最后一行字形正好压在绘制边界上（抗锯齿 + 半像素落点）→ **底部那一横被削掉**
  （用户看到的是「左右分屏」的「左」字少一横、顶栏标题下半截被挡）。
  分配高度来自父容器的 `min-height`，**写死的 px 跟不上字号**（中文字体
  fallback 的 ascent/descent 比西文大，用户再调个系统字号就追上来）→
  **高度与字形余量一律用 `em`**（见 `theme.rs` 的 `.pp-menu-item` /
  `button label` 规则）。⚠️ **量余量不能直接看 Label 的 natural**：一旦给
  Label 设了 `min-height`，GTK 报的 natural 就被**抬高成 min-height 那个值**，
  "分配高度 = natural"恒成立 → 得另造一个**同字号、不受 min-height 规则
  影响**的对照 Label 量纯文本高度（见 `examples/menu_fit_smoke.rs`）。
  ⚠️ **别用"文字看着完整"当验收**：开发机的字体余量恰好够、用户机器不够，
  这类问题在本地**复现不了**，只能靠"多字号 + 几何断言"钉死。
- ⚠️ **GTK4 的 CSS 没有 `max-width` / `max-height` 属性**（阶段 62 实测）：
  写了会报 `Theme parser error: No property named "max-width"`，**整条规则
  被丢弃**（连带后面的规则也可能不生效），还会刷
  `gtk_css_node_insert_after: assertion failed`。
  ⇒ **想限制宽度只能靠内容自己收窄**：
  - Label → `set_max_width_chars()`（这就是 Label 版的 max-width）+ `wrap`；
  - 一排按钮 → **竖排**（自然宽 = 最宽的那个按钮），横排的自然宽是几个
    按钮并排，会把父容器一起撑破。
  ⚠️ **`wrap` 单独也不够**：wrap 是按**分配到的宽度**折行的，而父容器
  默认按**自然宽**排版 ⇒ 自然宽就是"不折行时的长度" ⇒ wrap 永远不
  触发。**必须同时给宽度上限**（`max_width_chars`）。
  ⚠️ 顺带记一条 GTK 的死结：`max-width: 100%` 相对的是**父容器的自然
  宽**，而父的自然宽又由子决定 ⇒ 循环 ⇒ 限不住（何况 GTK4 压根没这个
  属性）。
- ⚠️ **GTK4 移除了 `gtk_dialog_run()`**（阶段 63 实测，做任何"同步模态"都要读）：
  gtk4-rs 也没绑它 ⇒ 要等用户选完再往下走，只能自己跑**嵌套主循环**
  （`dialogs::run_modal`：`MainContext::iteration(true)`——`may_block=true` 才会
  阻塞等事件；用 `false` 会**空转烧 CPU**）。
  ⚠️ 嵌套循环里**别的定时器与 worker 回包也会被派发** ⇒ 只在一次性、幂等的
  场景用（关窗确认），别拿它做长流程。
- ⚠️ **「保存后关闭」是异步的，而关闭会杀掉 worker**（阶段 63）：
  保存走 worker 往返，关面板时 `panel::shutdown` 把 `tx` 丢了 ⇒ 不等回包齐了
  就关 = 白存 ⇒ 用"闸门"（登记还差几次回包，齐了再关）。
  ⚠️ **本地文件的保存是同步完成的**（写盘就在 `save()` 里）⇒ 批量保存的"完成
  报告"必须**延后一拍**，否则关闭会插进保存循环中间（面板先被关掉，循环还在
  往已经关掉的编辑器上写）。
  ⚠️ **回包里正借着某个 RefCell 时，完成报告也要延后**（数据库那边借着
  `st.db_ui`，顺着闸门去关面板会再借一次 ⇒ 双重借用 panic）。
- ⚠️ **关窗口时"存完再关"不能顺手 `w.close()`**（阶段 63）：会递归回自己的
  `close-request` 处理器 ⇒ 把「立刻关」与「存完再关」拆成两个回调。
- ⚠️ **`dialogs::style_dialog` 按**文案**认主操作**（阶段 63）：「不保存关闭」
  里也有"保存"两个字 ⇒ 它和「保存并关闭」**一起**被涂成主色（两个蓝按钮）⇒
  危险/主操作**必须自己定角色**，别指望文案匹配。
- russh 0.63 强制 ring 或 aws-lc-rs 二选一后端（体积原因选 ring）；
- russh-sftp 3.x 每请求默认 10s 超时，已放宽到 300s（慢链路大文件必需）。

## 自研扫描器的坑（高亮/解析这类手写游标循环）

- **手写游标循环必须保证每轮推进**：忘了推进 = **原地打转的无限循环**。
  而高亮跑在 **GTK 主线程**上（`panel/fileedit.rs::apply_highlight`），主
  线程一进去就再也回不来——窗口冻结、单核 100%、**零 syscall**，进程既不
  退出也不报错，用户只能杀进程。2026-10-26 办公机现场实锤：`.md` 的代码
  围栏分支原地打转 13 分钟（`panel/syntax.rs::scan_markdown`），伴随症状
  就是"SFTP 通道突然变安静"——那不是远端断流，是客户端自己死了。
- **`find_line_end()` 返回的是 '\n' 本身**，不是"下一行行首"（'\n' 不算进
  span）。拿它当行首，游标就停在 '\n' 上；若 `line_start` 又是 true，下一
  轮 `find_line_end` 返回**同一个下标** → 原地打转。要跳行用
  `next_line_start()`。
- 已有兜底 `panel/syntax.rs::Progress`：每轮检查游标有没有比上一轮前进，
  没前进就**强制走一格**并计数（`Highlight::stalls`）——死循环从此不再可能，
  最坏只是那一格没着色。**新写扫描器一律用 `while pg.step(&mut i, n)`**，
  别写裸 `while i < n`。
- `panel/syntax.rs::tests::扫描器一律不原地打转` 是语料回归测试（覆盖 30
  多种"容易不推进"的输入）。加新语言/新扫描器时把语料补进去。
- 扫描异常时 `apply_highlight` 会**整份放弃高亮**（宁可没颜色，也不贴半吊子
  的着色），并往 stderr 打一行 `[高亮] … 扫描异常`。

## 「用户可见文案」lint 的坑（阶段 93/94 记）

- ⚠ **lint 扫描器原来把「又长又带 `{}` 的界面文案」当成 CSS 放过了**：
  `src/lib.rs` 的 `user_visible_strings()` 有个「这段文字像 CSS 吗」的启发式，
  原来的判据是「长度 > 200 **且** 含 `{` **且** 含 `}`」⇒
  **长 `format!` tooltip（正好有 `{}` 占位符）整个被跳过** ⇒
  「`**`」「远端」「过时的 asciicast 版本」这些 lint **从来没见过**它们。
  用户 2026-11-01 报「录屏的 tooltip 与现在的真实情况显然已经是不符合了」
  ——那句过时的 tooltip 恰恰就是长 `format!`，所以历次 lint 一次都没报出来。
  ⇒ 判据已改成「**有『选择器 + `{`』的行**才算 CSS」（本项目的 CSS 全在
  **原始字符串** `r#"…"#` 里，本来就扫不到）。改完**立刻**扫出一个真 bug：
  `panel/fwdmgr.rs` 的确认框里写着 Markdown 的 `**清空**`（GTK 不渲染
  Markdown ⇒ 用户看到的是**字面的星号**）。
- ⇒ **写界面文案时**：tooltip 一律写成**公开函数**（`term::rec_menu_tooltip`
  那样）⇒ 纯逻辑单测能直接断言它的内容，不必等 GTK 冒烟。
- ⇒ **写 lint 时**：坏词要**拼出来**（`["录到的", "按键"].concat()`），
  否则 lint 会**扫到自己**（源码里的那个字面量自己就命中了）。

## GTK4 里「居中 / 等宽」的几条实测（阶段 96 记，做任何"排版好看"的活都得读）

- ⚠️ **GtkBox 不会居中非 FILL 的子控件**：`halign=CENTER` 在 Box 里**按左边缘
  摆** ⇒ 卡片一直贴着容器左边（宽屏下看着像"贴边的小纸条"）。
  **GtkStack 的 `allocate_child` 才会按 halign 居中那一页** ⇒ 想居中就把
  **整页**设成 CENTER，别指望 Box。
- ⚠️ **GtkBox 摆位时按子控件的「内容宽」算，却按「含 padding 的宽」分配**
  ⇒ 带 padding 的卡片会偏出去 **padding/2**（实测 16px，看着像"没居正"）。
  ⇒ **padding 放到内层**：外层卡片只留底色与边框（边框只差 1px，肉眼无感）。
- ⚠️ **GTK4 的 CSS `min-width` 量的是内容盒**，而控件分配到的宽度是**含
  padding 与边框**的 ⇒ 两者对不上 ⇒ 位置与宽度不一致（同样偏十几像素）。
  ⇒ **别在"要居中"的控件上写 min-width**，宽度交给**内容**决定
  （min == natural == 分配宽 ⇒ 位置与宽度一致）。
- ⚠️ **一列行要"等宽"就别让每行按自己的文字宽度排**：卡片是竖排 Box，子控件
  默认 FILL ⇒ 同一列的行拿到**同样的宽度**；要等宽就把**文字长度也写成一样**
  （「新建连接 / 新建查询 / 搜索对象」都是四字 ⇒ 宽窄一致；「新建数据库连接…」
  就比别的长一截 ⇒ 一列参差的锯齿 ⇒ 这就是"看着丑"的主因）。
- ⇒ 防回归用**几何断言**：卡片中心与容器中心的偏差 ≤ 2px；同一列的行**宽度
  完全相等**。光看截图判断不出偏没偏。

## 数据库方言坑（PG / MySQL 元数据）

- ⚠️ **tokio-postgres 的「简单查询协议」拿不到列类型**（阶段 64 实测）：
  `simple_query_raw` 回来的 `SimpleQueryMessage::RowDescription(Vec<SimpleColumn>)`
  里，**`SimpleColumn` 只有列名**——协议里的**类型 OID 被驱动丢掉了**。
  ⇒ 想拿列类型只能走**扩展协议**：`client.prepare(sql)`（Parse+Describe+Sync，
  **不执行、不传行**）→ `Statement::columns()` → `Column::type_().oid()`。
  ⚠️ 代价是**每条查询多一个来回**；且 `prepare` 失败（多语句 / 带占位符 /
  语法错）时**类型拿不到** ⇒ 只能显示「—」，**别猜**。
  ⚠️ **扩展协议拿不到"文本形态的值"**：`postgres_types` 的 `String` / `&str`
  只接受 TEXT/VARCHAR/BPCHAR/NAME/UNKNOWN ⇒ 整数列取不出字面量 ⇒ **值的
  通路还得留在简单查询协议**（它给的是原始字节）。
  ⇒ 结论：**类型走 `prepare`，值走 `simple_query_raw`**，两条路各管各的。
- ⚠️ **MySQL 的线协议就带类型**（`Column::column_type()`）⇒ 零成本，
  不用绕。⚠️ 但 MySQL 的 `BOOLEAN` 就是 `TINYINT(1)`，**线协议里分不出来**
  （协议不带显示长度）⇒ 按整数算。

- **定时事件只有 MySQL 有**：PostgreSQL 压根没有这个功能——它有的是
  `pg_event_trigger` / `CREATE EVENT TRIGGER`，那是 **DDL 钩子**（DDL 执行前后
  触发一个函数），不是定时任务。查过 PG 9.6/10/12/17/18 的官方系统目录清单，
  里面**只有 `pg_event_trigger`，从来没有 `pg_event`**；`CREATE EVENT` 与
  `pg_get_eventdef` 也从来不是 PG 的语法。硬查 `pg_event` 只会得到
  `relation "pg_event" does not exist`。**教训**：别靠"某版本文档 404"就推断
  "其它版本有"——曾按「PG 18 移除、PG 10~17 才有」写版本门槛，结果在
  PG 12/14/16 上照样炸（那些版本同样没有 `pg_event`）；要下结论就查目录清单。
- **MySQL `SHOW CREATE <对象>` 的列序各版本不同**：26.x 在中间插了
  `time_zone` 一列，"按固定下标取第 2 列当定义"会取错。`db.rs::pick_def_text`
  改成**按内容找「以 CREATE 开头的那一列」**（触发器/例程/事件一起受益）。
- **`information_schema` 的列也有版本差**：`EVENTS.SCHEDULING_TYPE` /
  `EVENT_TYPE` 只有 5.7/8.0 有，26.x 没有——只查各家都有的
  `INTERVAL_VALUE` / `INTERVAL_FIELD` / `STATUS`。
- ⚠️ **PG 的复合外键必须按位置配对列**：直接
  `key_column_usage JOIN constraint_column_usage`（按约束名连）会**叉乘**——
  两列的复合外键会变成 2×2 = 4 行，而且列名还可能配错（a 配 b、b 配 a）。
  正确写法是走 `referential_constraints`（拿到被引用的唯一约束）再用
  `key_column_usage.position_in_unique_constraint` **按位置**对上
  （见 `dbmeta::meta_schema_foreign_keys`）。ER 图上配错列 = 画出错的线。
- **PG 没有 `SHOW CREATE TABLE`**：DDL 自己从 information_schema 拼
  （`dbmeta::build_ddl`），默认值必须带上；外键查询按方言分派
  （`constraint_column_usage` 是 PG 专有表，MySQL 查它报 Unknown table）。

## 状态点与「聚合状态」的坑（阶段 65 记）

- **一个点代表的是"多个维度"**（文件面板 + 终端 + 数据库）⇒ 聚合要**取最严重的**
  （Err > Warn > Ok），而不是各管各的（否则标签、侧边栏、连接管理器三处的点
  会互相矛盾）。⇒ **一处算、处处用**（`active.rs::aggregate` 是唯一出口）。
- ⚠️ **每个维度都要有"没上报"这一态**（**三态**：Unknown / Alive / Dead）：
  **没上报 ≠ 已经结束**。用布尔就必然把"没起过"和"掉了"混成一样。
  没上报时**不参与判定**，tooltip 老实写「未知」——**不谎报绿点**。
- ⚠️ **Err 在两棵树里不画点** ⇒ 把"某一部分功能掉了"映射成 Err，用户看到的
  是"根本没连"，两种故障混成一样 ⇒ 这种半残状态映射成 **Warn（黄点）**。
- ⚠️ **可选功能不参与颜色判定**：数据库工作台没开**不是错误** ⇒ 只进
  tooltip，不进颜色。
- ⚠️ **tooltip 要说清"哪一部分"出的问题**：一句「已连接」在多维度下等于
  没说 ⇒ 「文件面板：已连接 / 终端：已结束 / 数据库：未连接」。
- ⚠️ **别凭"new 里调了 spawn"就断定回调时序**（阶段 65 踩过）：
  `pty.spawn_async` 是**异步**的 ⇒ 回调在主循环里跑，那时钩子早装好了 ⇒
  我以为"启动那次的存活事件会漏掉"、为此加的补报逻辑**其实用不上**。
  ⇒ 写"补报/兜底"之前先确认回调**到底什么时候**跑。
- ⚠️ **回退验证要挑对对象**：回退一个"当前路径上本来就用不到的分支"⇒
  断言照样通过 ⇒ **等于没验证**（阶段 65 第一次回退就踩了：去掉补报逻辑
  后冒烟照样绿，因为那条路径根本走不到）。⇒ 回退必须挑**真会挂**的那处
  （那次是摘掉 `install_alive_hook` ⇒ `Unknown ≠ Alive` ⇒ 挂）。

## GTK4 里「切页 / 显隐」的几条实测（阶段 66 记）

- ⚠️ **`GtkNotebook:current-page` 改了也不发通知**：实测
  `set_current_page()` 之后 `connect_notify_local(Some("current-page"), …)`
  **一次都不跑**。⇒ 要监听"切到哪一页"，用 **`switch-page` 信号**。
- ⚠️ **gtk4-rs 0.11 的 `connect_switch_page` 回调**签名是
  `Fn(&Notebook, &Widget, u32)`——**没有返回值**（GTK 那边返回 false 可以
  挡住切换，这套用不上；写 `return true` 直接编译不过）。
- ⚠️ **`switch-page` 是切换**之前**发的** ⇒ 那一刻 `current_page()` /
  `current_kind()` 还是**旧页**的 ⇒ 要按回调传进来的**页序号**查
  （自己维护 `page_num → 种类` 的映射）。
- ✅ **GTK4 的 `Paned`：把 start child 藏起来，空间会给 end child**——
  实测 1200 宽的连接页，子标签区从 856px 变成 1198px（占满）。
  ⇒ "这一页要独占宽度"用 `set_visible(false)` 就够，**不用**换 Paned 结构
  （换结构会踩"父容器类型隐式契约"那个坑）。
- ⚠️ **但这个"省空间"有副作用：左边界会跳**（阶段 97 的根因）——start child
  一藏，子标签栏的左边界就从 340 变成 0 ⇒ **整排页签头左右乱晃**，
  用户以为界面坏了（2026-11-05 报的截图就是这样）。
  ⇒ 现在的做法是**把文件面板搬进终端子页签**，切到数据库页时**整页替换**
  （文件面板跟着终端页让位），子标签栏全程不动。
  ⚠️ **阶段 178 之后机制又变了**（文件面板搬去主窗口侧边栏）⇒ 这段讲的是
  **当时的做法**；但那条教训（**「隐藏控件」≠「换布局」**）**至今有效**。
  ⇒ 教训：**"隐藏控件"和"换布局"对用户来说不是一回事**——前者会让页面
  边界位移，后者才是真的整页接管。
- ⚠️ **「标志位对了」不等于「界面对了」**：阶段 66 的对象树断言一开始只查
  "折叠标志位" ⇒ 回退"忘了隐藏那一列"时**照样通过** ⇒ 等于没测。
  ⇒ 断言要落在**真的几何**上（控件的 `is_visible()` / Paned 的 `position()`）。
- ⚠️ **折叠掉一列之后，"展开"入口不能也藏在那列里**：树收起来 ⇒ 树头上的
  「‹」跟着没了 ⇒ 只剩顶部的开关能把树拉回来 ⇒ **顶部那个开关是必须的**。

## 数据库工作台的新交互（阶段 84 记，改这块前必读）

- **WHERE 是自由文本，而且是唯一的真相**（`ResultTab.filter_where` 存的就是
  用户写的那段文本）：条件助手只负责**按列类型转义生成一段文本**（「填入」
  **不自动查库**——用户多半还要接着改，按回车才生效）。⚠️ `check_free_where()`
  只拦**引号外**的分号（一条查询只能一条语句；结尾那个句号放过并去掉）。
- **界面上有两个筛选，必须视觉可分**：服务端那个 = 蓝色粗体「WHERE」标签 +
  宽输入框（`.pp-where-label`）；本地那个 = 「筛本页」短名 + 搜索图标（只在已
  取回的这一页里筛，**不查库**）。⚠️ 这俩以前都叫「过滤」⇒ 用户点错了才发现
  不是一回事。
- ⚠️ **`GtkEntry` 的自然宽跟着 placeholder 走** ⇒ WHERE 框的 placeholder 只能
  写「条件…」，例子放 tooltip（一句例子能把这一行的**最小宽度**撑到 300 多
  px ⇒ 窗口一窄右边整排按钮被切掉）。
- **底栏三段式**（对标 dbx）：左 = 行数·耗时·待保存项数 + 页签自己的状态；
  中 = **当前 SQL 常驻**（`foot_sql`，完整内容在 tooltip 里）；右 = 「统计总行
  数」+ 每页行数 + 分页控件。
  ⚠️ **「总行数」是 COUNT(\*) 的真值**，跟对象树「详细模式」里那个**估算值**
  （≈，PG 的 reltuples / MySQL 的 TABLE_ROWS）**不是一回事**，文案要分清。
  ⚠️ **只有表浏览页签能数**：手写查询不知道是哪张表 ⇒ 按钮灰着，不给用户点出
  一个假答案。
- ⚠️ **条件条（WHERE + 助手 + 排序 + 清除）现在和动作按钮挤在同一行** ⇒ 这一
  行的**最小宽度**很敏感（实测 cond_bar 545px + 7 颗动作按钮）⇒ 新加控件前先
  量一遍（`ch.measure()` / `ch.width()`）。
  ⚠️ **别看到「右边少了两颗按钮」就当布局坏了**：编辑模式那两颗（保存 / 放弃）
  是**按设计隐藏**的（`set_edit_toolbar`）⇒ **被切掉的按钮 `measure()` 的 min
  不会变 0，隐藏的才会变 0**（本轮实测确认过）。
- ⚠️ **属性页那块统计 Grid 必须 flex**（`vexpand(true)`）：Grid 是**回包之后**
  才加行的 ⇒ 一开始量高度只有表头那一行 ⇒ 写成 `vexpand(false)`（按内容高）
  ⇒ 11 行属性全被裁掉，页面上只看得见「属性 | 值」两个表头字。
  ⇒ 反过来，下面那段「建表语句」是**固定高度**（240px，长了自己在里面滚）。
- ⚠️ **视图没有 CREATE TABLE**：视图定义要问数据库自己（PG 的
  `pg_get_viewdef` / MySQL 的 `SHOW CREATE VIEW`），我们没这条通路 ⇒ 属性页只
  显示一句说明，**不给一段拼错的 DDL**。

## 显式行序（阶段 88 记，改结果网格 / 表设计器前必读）

- **什么是「显式行序」**：用户用「上移一行 / 下移一行」定下来的那个顺序，
  它**不是**数据的原始顺序，也不是排序 ⇒ `DbGrid` 里单开一层
  `order: RefCell<Option<Vec<RowRef>>>`（`None` = 用户没动过 ⇒ 一律按数据
  顺序显示，**别一上来就套一个顺序上去**）。
- ⚠️ **只在没有排序时生效**：排序状态下「上移/下移」**直接拒绝**（返回
  `false` + 状态栏说「已经在最上面/最下面了，挪不动」一类的话）⇒ 别让
  用户以为挪成功了。
  - 实现：`rebuild_rows()` 里 `self.sort.get().is_some()` ⇒ 不套行序。
  - 字段表本来就 `set_sortable(false)` ⇒ 那里**永远**按显式行序走。
- ⚠️ **行序里没有的行要稳定地追加到后面**（`apply_row_order()`）：新加的行
  / 筛选后才出现的行**不能凭空消失** ⇒ 行序里找不到的行按原相对顺序接在末尾。
  行序里**有**但这页**没显示**的行（被筛选掉了）要**跳过**。
- ⚠️ **删掉一行时行序里的编号要跟着挪**（`remap_order_after_insert_removed()`）：
  待插入的新行在行序里是 `RowRef::Ins(i)`（**按插入序号编号**）⇒ 删掉
  `Ins(0)` 之后 `Ins(1)` 必须变成 `Ins(0)`，否则行序里会留下一个指向
  「已经不存在的行」的编号。
- ⚠️ **`set_data()` 要清空显式行序**：换了一批数据 ⇒ 旧行序的行号没有意义
  （`RowRef::Src(3)` 在新数据里是另一行）⇒ 必须清。
- **诚实边界（PG / MySQL 都一样）**：**已有列的物理顺序，`ALTER TABLE` 改不了**
  ⇒ 改顺序只改**列表显示**和**预览**；**真正生效**的是**新加字段的
  `ADD COLUMN` 顺序**（= 列表顺序）。
  ⇒ 预览里必须**明说**这件事（别让用户以为白改了），tooltip 也得说：
  「新加的字段会按这个顺序加进表里（已有列的物理顺序数据库改不了，要改得
  重建表）」。
- **UI 与冒烟共用一份**（别各写一遍）：
  - 菜单条目来自 `build_field_ops_body()` ⇒ 冒烟验到的就是界面上真会弹出来的；
  - 挪行动作来自 `move_field_row()` ⇒ 菜单和测试钩子 `struct_move_field()`
    走**同一条路**（否则冒烟验的是另一套逻辑）。
  - 「顺序变没变」是**纯函数** `field_order_changed()`（判据：已有列的**原下标**
    序列必须**递增**；一旦有后面的列跑到前面就是变了）⇒ 好测。

## 列宽的落盘（阶段 89 记，改结果网格前必读）

- **存哪儿**：跟「列显示设置」**同一个文件、同一个分组**，但**另一个键**：
  `~/.config/puttyplus/columns.ini`
  ```ini
  [pg/postgres@127.0.0.1:5432/postgres/public.demo_users]
  cols=id:1,email:1,name:0
  widths=email:220,id:96
  ```
  ⇒ 两个键各存各的（`save_to` / `save_widths_to` 都是「读整个文件 → 改一个键
  → 写回」⇒ 谁也不覆盖谁）。
- ⚠️ **宽度按「列名」存，不按下标**（跟 `cols` 一个道理）⇒ 藏过列、换了列
  顺序、表加了列，都不会错位。
- ⚠️ **只存用户拖过的那几列**：没拖过的列走「按内容自动分配」⇒ 存下来
  反而把它钉死（窗口一变窄，那列就卡在那儿不动）。
- ⚠️ **去抖 1.5 秒再写**：网格那边每 100ms 比一次列宽（拖拽过程中宽度一直
  在变）⇒ 不去抖就是**每 100ms 写一次文件**（拖一次能写几百次）。
  实现：`ResultTab::width_save_timer`（`glib::SourceId`）+ `schedule_width_save()`。
  ⚠️ `SourceId::remove()` 移除**已经结束**的 source 会 panic ⇒ 定时器触发时
  要**先把 id 清成 None**。
- ⚠️ **「恢复默认宽度」要把存的那份删掉**（`dbcols::clear_widths`）：宽度是
  「整体覆盖」写的 ⇒ 不删的话旧的 `widths` 键还留在文件里 ⇒ 下次打开又套上
  旧宽度 ⇒ 用户看到「恢复了默认，下次打开又变回那样」。
- ⚠️ **必须在 `set_data` 之后灌宽度**：`set_data` 会**清空**用户宽度（换了
  一批数据 ⇒ 旧宽度没意义）⇒ 先灌后清就没了。
  灌的入口统一在 `dbui::apply_stored_layout()`（列显示设置 + 列宽一起）。
- ⚠️ **只有表浏览页签落盘**（`col_key` 有值）：普通查询结果的列每次都不一样
  （SELECT 列表换了就是另一批列），存了没意义——跟列显示设置一个口径。
- **测试钩子**：`make_test_table_result_tab`（造一个带 `col_key` 的表浏览
  结果页签）+ `test_result_tab_grid` / `test_result_tab_window` /
  `test_result_tab_stored_widths` / `test_result_tab_reload`。
  ⚠️ 离线造页签时**连接标识是空的** ⇒ 组名长得像 `/public.demo_users`
  （真机上是 `pg/user@host:port/db/public.demo_users`）。

## 数据库结果表：横向滚动 ＋ 长文本展开（阶段 224 记，改结果网格前必读）

> 用户 2026-12-12 报：① 表的列数多时**所有列被压扁**，且**没有横向滚动条**；
> ② 列是 TEXT / JSON 这类**长文本**时，**一格挤在一行里根本看不清**
> ⇒ 参考 dbx（DBeaver）：单元格右侧加一颗 **ⓘ**，点它出**底部编辑区**；
> **双击单元格**则**就地膨胀**。

**① 横向滚动条不用自己写 —— GTK 早就支持（本机 GTK 源码实证）**

- `gtk/gtkscrolledwindow.c:4360`：child 是 `GtkScrollable`（TreeView 是）⇒
  ScrolledWindow **把滚动条调整量直接挂到 child 上**（同一个 adjustment）；
- `gtk/deprecated/gtktreeview.c:2489-2499`：TreeView 分配时
  `upper = MAX(视口宽, 所有列宽之和)`、`page_size = 视口宽`；
- `gtk/gtkscrolledwindow.c:1565`：横滚动条可见 = `upper - lower > page_size`。
  ⇒ **列宽总和 > 视口宽 ⇒ 滚动条自动出现** ⇒ 只要改「列宽分配策略」。
- ⚠️ `propagate_natural_width=false` ＋ 策略 `Automatic` 时，ScrolledWindow
  **不把 child 的宽度算进自己的最小宽** ⇒ 网格变宽**不会**把外层布局顶宽。

**② 「所有列被压扁」的真根因 = 自然宽没有上限**

- `recompute_nat_widths()` 量的是**整格文字**（183 个汉字 ≈ 2500px）
  ⇒ 按比例分配时这一列**吃掉整行宽度**，别的列全被压到下限；
- ⇒ 现在：**单列自然宽封顶 280px**（`MAX_NAT_COL`）＋ 量宽时**只看前 48 个字符**
  （`NAT_MEASURE_CHARS`：又快，又不会算出上万像素的宽度）。

**③ 列宽策略（三档；纯函数 `alloc_widths`）**

| 情况 | 结果 |
|---|---|
| 总自然宽 ≤ 可用宽 | 按比例分富余（铺满，右侧不留空白） |
| 不够宽、但 `100 × 列数` 放得下 | 按比例缩，**每列不低于 100px**（`READABLE_COL`） |
| `100 × 列数` 都放不下 | **每列保底 100px、总量超出** ⇒ **横向滚动条出场** |

- ⚠️ 老策略是「缩到总量**恰好等于**可用宽」⇒ 滚动条**永远不会出现**
  ⇒ 列一多就全被压成省略号（用户报的现象）。
- ⚠️ **用户拍板**（2026-12-12 问卷）：可读下限 = **100px**。
- ⚠️ **用户拖过的列照旧钉死**（`alloc_widths_with_fixed`）—— 拖宽一列就
  该看到滚动条。

**④ 长文本：ⓘ ＋ 底部「值编辑器」＋ 双击就地膨胀**

- **ⓘ**：新模块 `src/panel/hintcell.rs`（自定义 `CellRenderer`，与 `actioncell.rs`
  同一套染色矩阵写法）⇒ 在**可能有长文本的列**用 `pack_end` 挂到列尾，
  `cell_data_func` **按行**决定画不画；命中判定 `hint_zone_hit()`（纯函数）。
- **底部「值编辑器」**：新模块 `src/panel/dbvalue.rs`（两个页签：单元格详情 /
  值编辑器；右下角 dbx 同款三颗：设为 NULL / 复制列名 / 复制 SQL 条件；编辑模式
  多一颗「应用到单元格」）⇒ 结果页签用**竖向 Paned** 装（GTK4 的 Paned 对**隐藏的**
  子控件是安全的 ⇒ 默认收起时网格占满）。
- **双击就地膨胀**（**只读模式**）：锚定在那一格上弹浮层显示全文。
  ⚠️ **编辑模式不弹** —— 那儿双击是 GTK 原生行内编辑，不抢它（要看全文点 ⓘ）。
- ⚠️ **改值仍是「待保存」**：写的是网格里的待保存改动 ⇒ 还得点「保存修改」。

**⑤ ⚠️ `path_at_pos` 用的是「bin_window 坐标」，不是控件坐标**

- `gtk_tree_view_get_path_at_pos` 的说明写得很清楚：**坐标相对 bin_window**
  ⇒ 要先 `convert_widget_to_bin_window_coords()`（x 加横向滚动量、y 减列头高）。
- ⚠️ **老代码没换算** ⇒ 横向滚动后**点到的列会偏**、而且**点第 N 行会算成第 N±1 行**
  （同阶段 156「命中差一行」那类坑）⇒ 阶段 224 顺手修掉。
- 浮层锚点用「**点击坐标 − 格内偏移**」算（**不用** `get_cell_area`：它给的是
  **树坐标**，横向滚动后会偏）。

**⑥ 验证**

- 单测：`alloc_widths` 三档 ＋ 自然宽封顶 ＋ 长文本判定 ＋ ⓘ 命中判定
  （`cargo test --lib` **1157 绿**）；
- 真·GUI 冒烟：`examples/db_hscroll_smoke.rs`（12 列 ⇒ 断言**调整量**
  `upper - lower > page_size` ＋ **滚动条控件可见**）、
  `examples/db_value_smoke.rs`（xdotool **真点** ⓘ ⇒ 底部值编辑器 ⇒ 真双击 ⇒
  就地膨胀 ⇒ 真点「复制值」⇒ 剪贴板是全文 ⇒ 真点「关闭」）—— 两条都进 CI 名单；
- ⚠️ **反向验证三条**：
  ① 去掉自然宽封顶 ⇒ **单测**「自然宽有上限」红（⚠️ **不是冒烟红**：新策略下列宽
  有 100px 保底 ⇒ 冒烟照样绿 ⇒ 这条只能由**单测**守）；
  ② 可读下限降回 60 ⇒ `db_hscroll_smoke` 红（「列只有 60px ⇒ 又被压成省略号了」）；
  ③ `hint_zone_hit` 恒 false ⇒ `db_value_smoke` 红（「点了 ⓘ 底部的值编辑器没出来」）。

## 结果表的 JSON 编辑器：**显示美化、保存去空白**（阶段 232 记）

> 用户 2026-12-13：「我希望这个编辑器进行编辑显示的时候能格式化 json, 保存的时候能去掉
> 多余的空白……方便编辑但又不改变原来的格式」
> ⚠️ 用户明确说的是**数据库**这个编辑器（值编辑器 / 双击浮层），**不是 SFTP 文件编辑器**。

**① 用户拍板的三条**

1. 存回数据库＝**压缩版**（去掉所有空白，一行）；
2. 「这是不是 JSON」**按内容判断**（能解析成对象/数组就算）；
3. **JSON 坏了 ⇒ 原样保存 ＋ 状态栏提示错在哪**（不阻断）。

**② ⛔ 为什么不用 `serde_json`（这条最值钱）**

- `serde_json` 的 `Value` 默认用 `BTreeMap` ⇒ **键序会被重排**（`{"z":1,"a":2}` ⇒
  `{"a":2,"z":1}`）；
- 数字会被**重新序列化**（`1e10` → `10000000000.0`、超长整数掉精度）；
- 开 `preserve_order` + `arbitrary_precision` 能救回来，但要拉 `indexmap`，而且字符串转义
  仍会被改写（`"\u00e9"` → `"é"`）；
- ⇒ **自己写一个「只改空白」的扫描器**（`src/panel/dbjson.rs`，**零新依赖**）：
  **键序 / 数值字面量 / 字符串转义 / Unicode 一律原样搬运**。

**③ ⚠️ 安全网（必须保留）**

**只在「完整解析成功」时才重排** ⇒ 解析器有 bug 的最坏后果只是「不美化」，
**绝不可能损坏数据**（退化成原样显示 / 原样保存）。

**④ 挂钩点（改这块前先看）**

| 位置 | 改动 |
|---|---|
| `src/panel/dbui.rs` `open_value_panel()` | 取值后 `dbjson::for_display()` ⇒ 面板里是**美化后的**（`CellRef.value` 也是 ⇒ **Esc 恢复回来的正是用户看到的**） |
| `src/panel/dbui.rs` `open_cell_expand()` | 同样 `for_display()`；⚠️ **必须先美化、再量高度**（`create_pango_layout` 用的是这份文本）⇒ 高度与内容一致 |
| `src/panel/dbui.rs` `handle_value_action()` | **唯一漏斗** ⇒ `dbjson::for_save()`；解析不了 ⇒ **原样存 ＋ 状态栏提示错在哪** |

**⑤ ⚠️ 类型模型里认不出 JSON（所以只能按内容判）**

- `ColType` 只有 `Int / Float / Bool / Text / Other`；
- `from_pg_oid()`：`114 => Text`（json）、`3802 => Text`（jsonb）；`from_db_type()`：MySQL 的
  `json` 也落到 `Text`；
- ⇒ **按列类型判就得给 `ColType` 加 `Json` 变体**（牵动 `label()` / `edit_literal()` /
  排序 / 列头显示）⇒ 用户选了**按内容判断** ⇒ **类型模型零改动**。

**⑥ 验证**

- 单测 **11 条**（往返无损 / 键序保留 / 数值字面量保留 / 字符串转义保留 / 非 JSON 不动 /
  坏 JSON 原样且报错带行列 / 空容器留一行 / 中文与嵌套 / 尾随逗号不合法 / 后面有多余内容
  不合法 / 字符串里的空白不动）⇒ `cargo test --lib` **1174 绿 ＋ 1 条既有失败**
  （`term::tests::spawn_路径…`，**干净树上也红**）；
- 冒烟 `db_value_smoke` **新增四条断言**：JSON 显示时被美化 / 回车存回去是**压缩版** /
  坏 JSON **原样显示** / 坏 JSON **原样保存**；
- ⚠️ **反向验证三条**：不压缩 ⇒ 红在「JSON 存回去的不是压缩版」；不美化 ⇒ 红在「JSON 没有
  被美化」；坏 JSON 改成拒绝保存 ⇒ 红在「坏 JSON 存回去的不是原样」。

**⑦ ⚠️ 已知不一致（记着）**

- **行内编辑不做 JSON 美化/压缩**（走 `dbgrid` 的 `edited` 信号，不经 `handle_value_action`）
  ⇒ 同一个格用不同编辑器改，**存下来的空白形态会不一样**；
- **打开就回车**会多出一条待保存（原值是多行 JSON 时，压缩版 ≠ 原值）—— 这是用户选的
  口径（保存即去空白），不是 bug；
- **PG 的 `jsonb` / MySQL 的 `JSON` 在服务器上本来就会重排键** ⇒ 我们只保证**送出前**的
  内容是用户编辑的那份。
## 值编辑器与双击浮层：**只留一个编辑器**（阶段 231 记）

> 用户 2026-12-13（贴截图，红框圈住两处）：「不需要红框里这么多，只需要简单的编辑，
> 同样，双击 text 或 json 类型单元格出来的那个控件也不要有这些东西，否则他们的
> 行为与其他列的行为差得太远用户会疑惑」

**① 红框里是什么**

- 红框 ①：底部面板的**两枚页签**（「单元格详情 / 值编辑器」）；
- 红框 ②：底行**五颗按钮**（设为 NULL / 复制列名 / 复制 SQL 条件 / 复制值 /
  应用到单元格）；
- ⇒ 用户要的是「**就是个编辑器**」，不是「一个带工具条的面板」。

**② 改法：两处都只剩「标题行 + 编辑区」**

| 位置 | 改动 |
|---|---|
| `src/panel/dbvalue.rs` | 面板**重写**：去掉 `gtk::Notebook`（页签）与五颗按钮；`ValueAction` 只剩 `Apply`；新增纯函数 `editor_key_action()` |
| `src/panel/dbui.rs` | 双击浮层**去掉按钮行**（复制值 / 应用到单元格 / 关闭）⇒ 只剩「标题行 + 编辑区」；两处用**同一份** `editor_key_action()` |
| `src/panel/dbgrid.rs` | 新增 `GridMenuAction::CopySqlCondition` ⇒「复制 SQL 条件」**挪进网格右键菜单** |
| `src/theme.rs` | 删掉死 CSS `.pp-cell-action`（那排按钮的样式） |

**③ 手感（用户拍板）：Enter 提交 / Esc 取消**

| 键 | 干什么 |
|---|---|
| **Enter** | **提交**（写回该格的待保存改动 ⇒ 还得点「保存修改」才落库） |
| **Shift+Enter** | 换行（JSON 多行还得能敲） |
| **Esc** | **取消**（底部面板恢复原值；浮层关掉并丢弃） |

⇒ 两处各有一行小字提示「Enter 应用 · Esc 取消」（**不是按钮**）。

**④ ⚠️ 功能一个没丢**

- 设为 NULL / 复制单元格 / 单元格详情… / 行详情… / 列详情… ⇒ **本来就在网格右键菜单**；
- 复制列名 ⇒ **本来就在列头菜单**；
- 复制 SQL 条件 ⇒ 面板独有 ⇒ **补进网格右键菜单**。

**⑤ ⚠️ GTK 抓手（探针实测，别猜）**

- GTK4 的 `Widget` **没有** `key-press-event` 信号 ⇒ 只能用
  `gtk::EventControllerKey`；
- `GtkTextView` **自己带一个** key 控制器（负责「Enter 插换行」）⇒ 谁先跑决定
  「Enter 会不会既提交又插换行」；
- ⇒ **GTK 把事件控制器 `g_list_prepend` 存 ⇒ 后加的先派发** ⇒ 我们**后挂**的
  控制器能抢在它前面 ⇒ 返回 `Propagation::Stop` 就拦得住；
- ⇒ 探针（临时 example，真按键盘）：Enter 后编辑框里**没有**多出换行；
  Shift+Enter（放行）⇒ **正常插换行**；
- ⇒ **推论：想在 TextView 上抢键，就后挂**（先挂的会被 TextView 自带的那个抢先）。

**⑥ 验证**

- 单测 4 条（Enter=提交 / Shift+Enter=换行 / Esc=取消 / 别的键不管）⇒
  `cargo test --lib` **1163 绿 ＋ 1 条既有失败**（`term::tests::spawn_路径…`，
  **干净树上也红**）；
- `cargo check --examples` 0 错；
- 冒烟 `db_value_smoke` 改写：面板**没有**那五颗按钮 / **没有**页签 /
  **看得见**提示；浮层改完**按回车** ⇒ 回写待保存 ＋ 浮层收起；**底部面板**改完
  按回车 ⇒ 也回写待保存；
- 冒烟 `grid_header_smoke` 新增期望：行右键菜单里有「复制 SQL 条件」；
- ⚠️ **反向验证两条**：「Enter＝提交」判成不成立 ⇒ 冒烟**当场红**在「回车提交后
  浮层没收起来」；把「复制值」按钮偷偷塞回面板 ⇒ **当场红**在「底部面板里还有
  「复制值」按钮」。
## 值编辑器：**灰 = 只读、白 = 能改**（阶段 230 记）

> 用户 2026-12-13（贴截图）：「灰色的编辑器感觉怪怪的，灰色一般是表示禁用吧？」

**① 根因（不是 GTK 的锅，是本程序的「面色约定」）**

- 本程序的**块面**（`@pp_block` = 浅灰 `#f4f5f7`）= 「一块**只读**的内容」
  （代码 / 日志 / 文件正文，见阶段 200 的视觉基线）；
- 而**值编辑器是能改的**（能打字、能「应用到单元格」）⇒ 却也是灰的
  ⇒ 用户看着像**被禁用** ⇒ 反馈合理。

**② 改法（约定：灰 = 只读、白 = 能改）**

| 位置 | 改动 |
|---|---|
| `src/theme.rs` | 新增 `.pp-value-input`（**内容面** `@pp_panel` ＋ 边框色）与 `.pp-value-scroll`（滚动容器跟正文同色 ⇒ 白正文四周不露灰） |
| `src/panel/dbvalue.rs` | 底部「值编辑器」：**能改时**挂 `pp-value-input`、**只读时**不挂 ＋ 新增测试钩子 `editor_is_input_face()` |
| `src/panel/dbui.rs` | **双击的就地展开浮层**同样按可编辑态切面 |

**③ 验证**

- **像素对照**（浅色主题，截图取样）：改后 `(255,255,255)`（白）／改前
  `(244,245,247)`（灰块面）⇒ 「看着像被禁用」真的没了；
- 单测：`theme` 里断言两条规则存在（缺一条 ⇒ GTK 静默丢规则 ⇒ 灰又回来了）；
- 冒烟：`db_cell_edit_smoke` 新增断言「**可编辑**的值编辑器用内容面」＋
  `db_value_smoke` 新增断言「**只读**页签的值编辑器**仍留灰**」
  ⇒ 「灰 = 只读、白 = 能改」这条约定两头都钉住。

## 结果表：**编辑中点别处 ⇒ 被点的那格立刻选中**（阶段 229 记）

> 用户 2026-12-13：「现在有个 cell 是编辑状态，我单击其他 cell，被单击的 cell
> 并没有被选中，而是编辑态的 cell 先变为了非编辑态并且被选中了。我必须再次单击
> 我想选中的 cell 才能选中它。」

**① 根因（探针实测，不是猜）**

- 「`edited` 信号」是 GTK **结束编辑**时发的 ⇒ 它跑在 GTK 那次**点击处理当中**；
- 我们在信号处理里调 `rebuild_rows()` ⇒ 它**`store.clear()` 再把整张表重填**
  ⇒ GTK 正在算的**光标 / 选中**被冲掉 ⇒ **被点的那格没被选中**；
- ⇒ 探针（临时 example，量了三步）：「编辑中点第 1 行」⇒
  `[点了 B 之后] 选中行 = [0]`（还是原来那行）；**把 `rebuild_rows()` 去掉
  变成 `[1]`** ⇒ 根因坐实。

**② 改了什么**

| 位置 | 改动 |
|---|---|
| `src/panel/dbgrid.rs` | ① `set_edit()`：**不再重建 model**，改成 `refresh_cell_model()`（只 `store.set` **那一格**）⇒ 选中状态不动；② 抽出纯函数 `cell_display_text()`（整表重建与「只改一格」共用一个口径：NULL→「NULL」、布尔→「是/否」、改过的→新值、新行→空白）；③ 那一格的**文字宽度缓存**要失效（值变了 ⇒ 「放不下」得重算）；④ ⚠️ **排序用的是原始值** ⇒ 改值本来就不改行序 ⇒ **不需要任何重建**（改动最小） |

**③ ⚠️ 推论（记住）**

- **凡是会重建 model 的操作，都不许发生在 GTK 的事件处理当中**（编辑提交 / 排序 /
  筛选同理）⇒ 真要重排就**延后到 idle**；
- ⇒ 顺带**变快**：以前改一格 ⇒ 整表重建（清空 + 重填 + 重新量文字）；现在只写一格。

**④ 验证**

- 单测：新增 `cell_display_text` 的真值表（`cargo test --lib` **1159 绿**
  ＋ 1 条**既有**失败：`term::tests::spawn_路径的环境变量接上共享密码通道`
  ——**干净树上也红**，与本次无关）；
- 真·GUI 冒烟 `db_cell_edit_smoke` **新增两条断言**：
  ① 改完的值**要显示出来**（`model_text`）；② **编辑中点别处 ⇒ 那一行立刻
  被选中**（`selected_display_rows() == [1]`）；
- ⚠️ **反向验证**：临时把 `set_edit()` 退回「整表重建」⇒ 冒烟**当场红**在
  「编辑中单击别的格，**被点的那格没被选中**：[0]」。

## 结果表：**放得下的 text 格能行内编辑**（阶段 228 记）

> 用户 2026-12-13（贴截图）：「数据库页面，当 **text 类型的列可以完全显示**时，
> 反倒不能编辑了，其他列都是可以编辑的。」

**① 根因（不是猜的）**

- 阶段 226 定的规矩是「**长文本列的渲染器一律不许编辑**」
  （`renderer.set_editable(editable && !needs_hint)`）⇒ 那是**列级**的：
  **一列里只要有一格会被截断 ⇒ 整列都点不开**；
- ⇒ 用户那几列（`email` / `created_at` —— 截图里类型都是「文本」）
  **整列锁死**，而 int / bool 列照常能改 ⇒ 看着像「text 特殊」；
- ⚠️ 阶段 225 已经把「看不看得全」改成**按列宽判**（不是按字数）⇒
  「这一列**有可能**被截断」这个**列级**判据就过时了。

**② 改了什么（改成「格级」）**

| 位置 | 改动 |
|---|---|
| `src/panel/dbgrid.rs` | ① 新增纯函数 `cell_is_inline_editable(text_px, col_w, has_hint, multiline)`（= 「放得下」）；② 新增 `DbGrid::cell_fits_width()`：**ⓘ 的判据与「行内可编辑」的判据共用它** ⇒ 一格要么两者都成立、要么都不成立；③ `rebuild_columns()`：渲染器的 `editable` 只当**总闸**，另给**文字渲染器**挂 `cell_data_func` **按格**设 `editable`；④ `set_editable()`：改成设总闸 ＋ `queue_draw()`（格级判定是画的时候算的）；⑤ 新增 `max_char_px()`：**单字宽度的上界**（量一次「中」/「W」取大者，缓存） |

**③ ⚠️ GTK4 的抓手（查了源码，`/home/fwt/workspace/gtk`）**

- `gtk/deprecated/gtktreeview.c` 的 `gtk_tree_view_click_gesture_pressed()`
  在决定「要不要弹行内编辑器」**之前**会调
  `gtk_tree_view_column_cell_set_cell_data()` ⇒ **把被点的那一格的
  `cell_data_func` 再跑一遍** ⇒ 此刻渲染器的 `editable` 就是**这一格**的值；
- `gtk/deprecated/gtkcellrenderertext.c` 的 `PROP_EDITABLE` setter：
  `editable` 一变，**顺手把渲染器的 `mode` 切成 EDITABLE / INERT**
  ⇒ 那正是「点这一格能不能弹编辑器」的开关
  ⇒ **截断的格点不动、放得下的格能改**；
- ⚠️ `editable` 是**渲染器级**属性（每画一格都会改）⇒ 但
  **GtkCellAreaBox 不监听渲染器的 notify**（已查源码）⇒ **不会重绘循环**。

**④ ⚠️ 踩到的坑：预筛必须用「上界」**

- 便宜预筛（「字数 × 单字宽 ≤ 可用宽 ⇒ 一定放得下 ⇒ 不用量 pango」）
  **不能用字符宽的下界**（`MIN_CHAR_PX` = 4px/字）：
  26 个汉字实际 ~360px，下界只算出 104px ⇒ **以为放得下**
  ⇒ **长文本格也弹行内编辑器**（新冒烟当场抓出来）⇒ 改成量一次「中」/「W」
  取大者当**上界**；
- ⇒ 同一条教训提醒：`col_needs_hint()` 里那个预筛用的**也是下界** ⇒ 对 CJK
  偏保守（少留 ⓘ 的位置）——**本阶段不动它**（那是「留不留 ⓘ」的策略问题）。

**⑤ 验证**

- 单测：`cell_is_inline_editable` 的真值表（`cargo test --lib` **1158 绿**
  ＋ 1 条**既有**失败：`term::tests::spawn_路径的环境变量接上共享密码通道`
  ——**干净树上也红**，与本次无关）；
- 真·GUI 冒烟 **新** `examples/db_cell_edit_smoke.rs`（已登记进 **CI 名单**）：
  ① 真点**放得下**的 text 格 ⇒ **行内编辑器弹出来**（内容 = 原值）⇒ 打字回车
  ⇒ 「待保存」里出现新值；② 真点**放不下**的 text 格 ⇒ **不弹**行内编辑器；
  ③ 双击放不下的格 ⇒ 仍然**就地展开**（阶段 224 那条路没被改坏）；
- ⚠️ **反向验证**：把「放得下」判成**永远不成立**（退回阶段 226 的整列锁死）
  ⇒ 冒烟**当场红**在「**text 列里放得下的格点不开行内编辑器**」
  ⇒ 新冒烟精确咬住这次的 bug。

## 结果表：双击弹出来的编辑区做「轻」（阶段 227 记）

> 用户 2026-12-13（贴截图）：「双击 text 区域弹出的编辑区域有点太重了吧，参考下 dbx」。

**① 原来有多重（量出来的，不是猜）**

- 阶段 224 那个浮层是**写死 520×240** 的大盒子（`sw.set_size_request(520, 240)`）
  ⇒ 一句短话也撑出一个大盒子，还带标题行 ＋ 四颗**默认样式**的按钮（又高又带边框）
  ⇒ 用户看着就是「一张卡片盖在表上」；
- ⚠️ **dbx 的路子本来就是「那一格原地膨胀」**（本仓库的老记录就是这么写的：
  `examples/db_value_smoke.rs` 的注释「dbx 是那一格原地膨胀」）
  ⇒ 方向该是「那格长大了」，不是「弹了个窗」。

**② 改了什么**

| 位置 | 改动 |
|---|---|
| `src/panel/dbui.rs` | ① **宽度贴着那一格**：`clamp(格宽, 320, 520)`（不再写死 520）；② **高度按内容的行数**：用 Pango 量一遍这段字按可用宽度要几行 ⇒ `行数 × 20 + 8`（最多 6 行，再多在框里滚）（不再写死 240）；③ **锚点宽度改成编辑区宽度** ⇒ GTK 把它水平居中在锚点上 ⇒ **左边缘正好落在那一格的左边**（看着像「那格下面长了块板」）；④ 样式换成 **`.pp-cell-overlay`**（细边 / 小圆角 / 无阴影）；⑤ 动作按钮改成**小字平铺**（`.pp-cell-action`）；⑥ **去掉「在底部编辑」那颗**（它跟格子里那颗 **ⓘ** 是同一件事 ⇒ 摆两份只是把这一行撑宽、看着更重；要底部编辑器点 ⓘ） |
| `src/theme.rs` | 新增 `.pp-cell-overlay`（弹层扁平化）＋ `.pp-cell-action`（小字按钮）两组样式 |
| `examples/db_value_smoke.rs` | 新增断言「**编辑区不许再是大盒子**」＋ 新增钩子 `result_expand_size_now()`；多留一张编辑区开着的截图（`/tmp/db_value_overlay.png`） |

**③ 验证**

- 实测：双击一格（36 个字）⇒ 编辑区 **330×88**（旧版 **530×280**）；
- 真·GUI 冒烟 `db_value_smoke` 新增两条断言（宽度 ≤ 格宽+160、高度 ≤ 180）；
- ⚠️ **反向验证两条**（规则 11）：① 宽度临时写死 520 ⇒ 冒烟红（「编辑区宽度 530px 太宽了」，
  实测 530×280）；② 只把高度写死 240 ⇒ 冒烟红（「编辑区高度 280px 还是个大盒子」，
  实测 330×280）⇒ **两条断言各自都咬得住**。

## 结果表：打开表就能改，没有「只读模式」这一层（阶段 226 记）

> 用户 2026-12-12：「目前默认打开数据库是只读的，必须点击编辑按钮才能编辑，
> 我觉得这是多余的，因为编辑之后必须提交才会生效，所以只读模式没必要存在。」

**① 先把「编辑模式」到底是什么查清楚（不然会改错）**

- 「进入编辑模式」按钮干的事 = **开一个数据库事务**（`BEGIN`）；
- 改单元格**从来就只在内存里**（网格的待保存列表）——`do_save()` 才拼 SQL
  （INSERT → UPDATE → DELETE）并逐条发出去，最后 `COMMIT`；
  ⇒ 所以「先点编辑才能改」这一步**纯属多余**（用户的判断是对的）。
- ⚠️ **工作台只有一个连接** ⇒ **同一时刻只能有一个事务** ⇒ 以前「两个页签
  同时进编辑模式」会互相串扰（第二个 `BEGIN` 落在同一条连接上）。
  ⇒ 改成「**保存时才 BEGIN**」顺带把这个隐患消掉了。

**② 改了什么**

| 位置 | 改动 |
|---|---|
| `src/panel/dbui.rs` | ① **删掉「进入编辑模式」按钮**（`btn_edit` / `do_edit` / `begin_edit` / `leave_edit_mode` / `tab.editing` / `tab.in_tx` 全部退场）；② `update_mode_chip()` 里 `grid.set_editable(editable)` ⇒ **表浏览页签打开就是可编辑的**（查询结果 / 视图仍只读——**技术限制**：没有目标表 ⇒ 拼不出 UPDATE）；③ **事务改到保存时才开**：`do_save()` 先 `BEGIN` ⇒ 成了才逐条跑 SQL ⇒ 全成才 `COMMIT`（原子性不变，但不再有长事务）；④ **「放弃」不再走 ROLLBACK**（没保存过就没有事务）⇒ 直接清掉网格里的待保存改动；⑤ ⚠️ **「保存失败回滚」不再清用户的改动**（以前 `on_tx(Rollback)` 会 `discard_edits()` ⇒ 一次失败就把他改的东西全丢了 ⇒ 白改）；⑥ 工具栏：可编辑的表页签摆出「插入行 / 删除行 / 保存修改 / 放弃修改」，只读页签**一颗都不摆**；「保存修改 / 放弃修改」能不能点看**有没有待保存的改动**（底栏算出 `N 项待保存` 时顺带刷新） |
| `src/panel/dbgrid.rs` | 双击「看不全的格」⇒ **不再要求只读模式**（以前编辑模式下双击被让给 GTK 的行内编辑）⇒ 浮层在可编辑的表页签里也弹 |
| `src/panel/dbui.rs`（浮层） | 双击弹的浮层**改成可编辑**（用户 2026-12-12 拍板：「弹可编辑浮层：看全文 + 就地改，回写待保存」）＋ 多一颗「**应用到单元格**」（复用 `handle_value_action` ⇒ 类型校验与底部值编辑器同一条路） |

**③ ⚠️ GTK4 的一个事实（探针实测，别再猜）**

- **单击一个「可编辑」的格就会弹出行内编辑器**：`gtk_cell_area_real_event`
  （`gtk/deprecated/gtkcellarea.c`）在 `BUTTON_PRESS` 时直接调
  `gtk_cell_area_activate_cell()`（`gtkcellarea.c:3348`）⇒ 渲染器是
  EDITABLE 就当场起编辑器，**不等第二次点击**。
  ⚠️ **第一次探针用裸 TreeView 测**，点击坐标偏到表头去了 ⇒ 得出
  「双击不弹编辑器」的**错误结论**；换项目真 `DbGrid` 重测才看清
  （点第 1 下就 `entry=true`）⇒ **GTK 行为以真控件探针为准**。
- ⇒ 所以**长文本列的渲染器一律不许编辑**（阶段 226 改的）：不然单击点 ⓘ
  会被行内编辑器抢走（点击事件被编辑器吃掉）⇒ 双击的浮层也弹不出来；
  ⇒ 长文本列改值只走「**双击的浮层**」或「**ⓘ 底部的值编辑器**」；
- ⇒ 普通列保留 GTK 原生的「单击弹编辑器」手感（用户没要求改，就别动）。

**③之二 ⚠️ 顺带变了的行为（别当成 bug）**

- **「有待保存的改动」的判据不再看「在不在编辑模式」** ⇒
  - 关掉数据库页签时，**只要有没保存的改动就会弹「有未保存的工作」确认框**
    （以前只在编辑模式下才弹 ⇒ 改完直接关页签会白改丢）；
  - 应用退出时的脏检查同理（`closeguard::collect_dirty`）。
- ⇒ `db_ui_smoke` 因此要**先把改动放弃掉**再关页签（走真按钮「放弃修改」）。
- ⇒ 「放弃修改」**不再要求连着库**（放弃的是**本地内存**里的改动 ⇒ 连接断了
  也该能扔；以前 `do_discard` 里那个 `ui.connected` 的门是多余的）。

**④ 验证**

- 单测：工具栏可见性 / 可点性两条（判据改成「这一页能不能改」＋「有没有待保存改动」）；
- 真·GUI 冒烟 `db_value_smoke`：**新增**「打开表就能改」（表浏览页签的网格
  `is_editable()` 为真，**不用点任何按钮**）＋「双击被截断的格 ⇒ 浮层里的文本框
  **可编辑** ⇒ 打字 ⇒ 点「应用到单元格」⇒ **回写进待保存改动**」；
- 受影响的老冒烟：`db_ui_smoke` / `dbwidth_smoke` / `db_rowno_smoke` /
  `db_sqlheight_smoke` / `db_empty_smoke` / `db_narrow_smoke` / `db_wide_smoke` /
  `grid_colwidth_smoke` / `grid_header_smoke` / `dbfilter_smoke` 全绿。

## 结果表的「ⓘ / 就地展开」按「看不看得全」判，不按字数判（阶段 225 记）

> 用户 2026-12-12 试了阶段 224 的版本，贴截图说「**似乎没作用**」：
> 截图里 `name` 列那格（**28 个字**）**文字被列宽切断、却没有 ⓘ**。

**根因（不是猜）**：阶段 224 用「**字数 > 60**」判「长文本」
（`LONG_TEXT_CHARS` / `is_long_text()`）⇒

- 用户那格 28 个字 **< 60** ⇒ `is_long_text()` = false ⇒
- `column_has_long_text()` = false ⇒ **那一列压根没挂 ⓘ 渲染器**
  ⇒ 格子里当然没有 ⓘ（双击那条路也一样：`is_long_text_cell()` = false
  ⇒ 浮层根本不弹）；
- ⇒ **判据错了**：用户要的是「**看不全的字能点开看全**」，不是「字多」。

**改法（阶段 225）**

| 位置 | 改动 |
|---|---|
| `src/panel/dbgrid.rs` | ① `is_long_text()` / `LONG_TEXT_CHARS` **删掉**，换成两个纯函数：`cell_is_truncated(text_px, col_w, has_hint, multiline)`（**格级**：这格字放不下吗）＋ `needs_hint_zone(text_like, max_text_px)`（**列级**：这一列要不要留 ⓘ 的位置）；② **列级**：`col_needs_hint()` —— 文本类列（Text / Other / 类型未知）且「**最宽的一格在列最窄时也放不下**」（`FIT_MIN` = 100 − 18 − 8 = **74px**）⇒ 留 ⓘ 的位置（**静态决定**，重建列时算一次）；③ **格级**：`cell_data_func` 里按行判「这格的字 > 可用宽没有」⇒ 这一格画 ⓘ；④ 量文字改用 `estimate_text_px()`：**前 48 字实测 ＋ 其余按「每字多宽」外推**——⚠️ **只量前一段会低估** ⇒ 明明被截断了却判成「放得下」⇒ ⓘ 又不出现（这就是阶段 224 翻车的机制）；⑤ 每格宽度**缓存**（`cell_px`），排序 / 筛选 / 改值时清（键是 `(显示行, 列)` ⇒ 换序就串位） |
| | ⚠️ **多行文字永远算「看不全」**：格子只有一行高 ⇒ 第二行往后的根本看不见 ⇒ ⓘ 照样要给 |
| | ⚠️ **`path_at_pos` 的 `cell_x` 是「列内」偏移**（GTK 源码 `gtktreeview.c` 里 `remaining_x` 逐列相减）⇒ ⓘ 命中判定拿**列宽**比是对的 |

**⚠️ 顺带堵的一个坑：ⓘ 只在「上层装了钩子」的网格上画**

- 判据换成「被截断」之后，**表结构页签的字段表**那些列也会被判成截断
  ⇒ 会画出 ⓘ，可那边**没有值编辑器** ⇒ **点了没反应（死 UI）**，
  还会把 GTK 原生的**双击行内编辑**挡掉（字段表要双击改字段名）。
- ⇒ 加 `value_editor_ready()`：**上层装了 `value_hint_hook` / `cell_expand_hook`
  才启用** ⓘ 与就地展开；装钩子后 `rebuild_columns()` 一次（钩子是后装的）。

**⚠️ 冒烟里要把列宽钉死**（`set_user_width`）

- 列宽是**按内容比例**分的 ⇒ 窗口一宽，列就跟着变宽 ⇒ 长文本**放得下**
  ⇒ 不算「截断」⇒ ⓘ 不出现 ⇒ **冒烟换个窗口大小就红**（假红）。
- ⇒ `db_value_smoke` 里 `grid.set_user_width(1, 200)` 把 doc 列钉死。

**验证**

- 单测：`cell_is_truncated` / `needs_hint_zone`（`cargo test --lib` **1158 绿**）；
- 真·GUI 冒烟 `db_value_smoke`：**新增一个用例**——**36 个字**（比阶段 224 的
  60 字阈值**短**）但被列宽截断 ⇒ ⓘ 照样出现 ⇒ 点它出底部值编辑器（是全文）
  ⇒ 双击照样就地膨胀；另外断言**数字列没有 ⓘ**（点它右侧不弹面板）。
- ⚠️ **反向验证**：把判据临时退回「字数 > 60」⇒ `db_value_smoke` **红**
  （「不到 60 个字但被列宽截断的格子，点 ⓘ 底部的「值编辑器」没出来」），
  而 200 字那条**照样绿** ⇒ 新用例精确咬住这次修的 bug。

## GTK 手势的位移语义（阶段 90 记，**拖选类交互都适用**）

- ⚠️⚠️ **`GestureDrag` 的 `drag-update` 给的 dx/dy 是「相对拖动起点」的
  总位移，不是增量**（GDK 文档原文：*relative to the position at the start
  of the drag gesture*）。
  ⇒ 绝对位置 = **起点 + 位移**；**千万别自己累加**。
- **踩过的坑（2026-11-14，用户报「拖选范围和鼠标移动范围不一致」）**：把
  dx/dy 当增量累加 ⇒ 每来一次更新就多加一遍**总位移** ⇒ 位置越拖越偏
  （拖 4 步就到第 26 格）⇒ 用户看到的现象是「鼠标稍微动一下，选区就跳一大截」。
  ⚠️ 当年的注释就写着「内核只给增量，得自己累加」——**把 GTK 的语义搞反了**。
- **为什么这类 bug 能漏很久**：原来的冒烟只断言「**选出来的文本**对」⇒
  选区终点比鼠标远得多也看不出来（后面是空格子，`trim` 之后一样）。
  ⇒ **断言要钉在「范围」上**：用一串**可区分**的字符（「0123456789」），
  断言「拖到第 N 格 ⇒ 选区恰好是第 0..N 格」。
- ⚠️ **xdotool 的坐标是物理像素，GTK 的坐标是逻辑像素** ⇒ 缩放 ≠ 1 时
  两者差一个倍率（`GDK_SCALE=2` / Windows 的 150%）⇒ 冒烟里要把逻辑坐标
  **乘上 `gdk::Surface::scale()`** 再喂给 xdotool，否则「鼠标只走了一半」
  ⇒ 拖选断言会以「选区只有一半」的形式**假红**（2026-11-14 踩过）。
- ⚠️ **别乱改「量格子」那段**：`gtk_pango_layout_get_pixel_size()` 给的
  是**逻辑像素**（实测 `GDK_SCALE=1` 与 `=2` 都是 8）⇒ 它跟 cairo 绘制
  坐标、GTK 事件坐标**同一套** ⇒ 画的位置与命中的位置自洽。
  ⚠️ 我一度以为它给的是设备像素 ⇒ 白改了一版（实测推翻后已还原）。

## 窗口与对话框的规矩（阶段 67 记，审计 P2-17/P2-16）

- **三类容器，别再混着来**（新模块 `src/windows.rs`）：
  | 容器 | 形态 | 规矩 |
  |---|---|---|
  | **页面** | 连接页的子标签 | 随会话走（终端 / DB / 编辑器） |
  | **工具窗** | 独立 `gtk::Window` | **非模态**、**单例**、**记尺寸** |
  | **对话框** | `gtk::Dialog` | **模态**、**有父窗口**、短任务 |
- **工具窗一律走 `windows::open_or_focus(kind, build)`**：同类**只开一个**
  （已开着就聚焦），关掉时自动注销 + 记尺寸。
  ⇒ 以前连接管理器 / 私钥 / 凭据库每次都新建一个窗口 ⇒ 用户看见**两个**
  连接管理器，第二个盖着第一个（像程序卡住了）。
- **对话框一律走 `windows::dialog(title, parent, buttons)`**：必定挂上父
  窗口（没给就兜底到主窗口）⇒ 修掉"无父窗口的模态框"（多窗口时它浮在别的
  窗口上面，甚至被主窗口挡住）。
- ⚠️ **父窗口只存一份**：以前 connmgr / about / shortcutsui / replayui
  **各存一份** ⇒ 换个入口弹出来的对话框挂在**别的**窗口下面。现在统一在
  `windows::set_parent` 里。
- ⚠️ **"非模态 GtkDialog" 是被点名要改的混合形态** ⇒ 工具窗一律用
  `gtk::Window`（目录镜像原来就是"非模态 GtkDialog"）。
- ⚠️ **工具窗的按钮闭包只抓弱引用**：抓强引用就是
  窗口 → 按钮 → 闭包 → 窗口 的**环**，窗口永远回收不掉。
- ⚠️ **数窗口要只数"看得见"的**：`gtk_window_list_toplevels()` 里混着 GTK
  内部的**隐藏**窗口（弹层宿主之类）⇒ 把它们算进去，"开没开新窗口"就
  算错了（阶段 67 冒烟在这上面绕了一圈）。
- ⚠️ **测"同类工具只开一个"要走真实入口**（`connmgr::open_manager`），
  别直接调注册表——后者只测"我写的那段逻辑对不对"，测不到"用户点的那个
  入口到底开了几个窗口"。

## 模态对话框的 grab 规矩（阶段 87 记，用户 2026-11-14 报的 bug）

- **症状**：「数据库管理 → 导入数据库表」弹出的**文件选择对话框不能点、
  选不了文件**（它明明显示出来了，旁边的「导入数据（CSV）…」却能点）。
- **根因（GTK4 实测，独立探针 `/tmp/gtk_file_probe.c`）**：模态对话框会
  **抓走输入**（grab）⇒ 模态框开着的时候，后开的**非模态**窗口显示得出来，
  却**收不到任何点击**。探针对照：选择器非模态 ⇒ 选不中（`SEL=<none>`）；
  模态 ⇒ 选得中。
  ⚠️ **父窗口也得对**：挂在**模态父窗口**下面（哪怕自己不 modal）也能收到
  输入；挂在**主窗口**下面就不行（原 bug 就是「不 modal + 挂主窗口」
  两个条件同时成立）。
- ⇒ **铁律：最后打开的对话框必须是模态的**（要么自己 `modal`，要么挂在
  模态父窗口下面——两个都不是就点不动）。
- **实现规矩**：
  - 文件选择对话框**一律走 `windows::file_chooser_dialog(...)`**（强制
    `modal` + `transient_for`），别再手搓 `gtk::FileChooserDialog`
    （2026-11-14 那次就是手搓漏了 `.modal(true)`）。
  - 从对话框里再弹窗口 ⇒ **父窗口给那个对话框自己**
    （`dlg.upcast_ref::<gtk::Window>()`），别给主窗口。
  - 闭包要抓父窗口 ⇒ 抓**弱引用**（`downgrade()`），否则
    窗口 → 按钮 → 闭包 → 窗口 成环，窗口永远回收不掉。
- **有 lint 钉着**：`lint_tests::对话框与文件选择器都必须是模态的`
  （扫源码：文件选择器只许出现在 `windows.rs`；其余对话框构造必须带
  `.modal(true)` / `DialogFlags::MODAL`）。
- **有冒烟钉着**：`examples/modal_pick_smoke.rs`（xdotool 真按 Ctrl+L 敲
  绝对路径 ⇒ 路径回到输入框 **且** 选择器窗口已关闭）。
  ⚠️ **判据要两条**：只看「输入框有路径」会**误判成通过**——选择器要是
  死的，按键会落到**向导**那边（向导正抓着 grab）⇒ 向导的输入框也会被
  填上路径；必须再断言「选择器窗口已关闭」。
- ⚠️ **工具窗**（设置 / 凭据库 / 私钥 / 通知中心 / 转发 / 镜像 / 队列）
  **非模态是设计如此**；它们只能由**用户点击**触发（模态 grab 期间点不到
  顶栏）⇒ 实际不会被 grab 挡住。真要开工具窗，就走 `open_or_focus`。
- ⚠️⚠️ **例外（阶段 220 记，用户 2026-12-09 报的 bug）**：**代理管理器**是
  唯一一个**能从模态对话框里打开**的工具窗（「编辑连接」里的「管理代理…」）
  ⇒ 「工具窗只由顶栏触发」那条假设对它**不成立** ⇒ 它照样会被 grab 挡住。
  ⇒ **通用规矩**（从模态对话框里开任何窗口都适用）：
  1. 父窗口**给那个模态对话框自己**（别给主窗口）；
  2. 自己**也得是模态的**（`set_modal(true)`）—— 规矩是「**最后打开的
     窗口才是能点的那个**」；
  3. 父对话框一关 ⇒ **把模态摘掉**（`connect_destroy`）⇒ 否则程序卡住；
  4. 它的**子窗口**的父窗口 = **它自己**。
  ⇒ 四种形态实测见上面「阶段 220」那节的表。

## 「新建」入口与弹层的规矩（阶段 68 记，审计 P1-2/P1-6）

- **动作表是唯一来源**：`topmenus::NEW_ITEMS`（icon + label + action +
  scope），**动作的实现**只有一份（`newmenu::run_in` / `run_in_session`），
  各入口只是"从表的哪个角度看"（`topmenus::NewEntry`）。
  ⇒ 以前 5 个入口各写各的 ⇒ 从哪个入口进来看到的东西不一样。
- **会话内的入口只给会话内的动作**（`NewScope::Session`）：子标签 `+`
  不给"新建连接 / 导入 PuTTY 会话"（那不属于这个会话）。
- **没有会话时，会话内的动作要置灰**（`newmenu::NewCtx`）：点了没反应
  最让人以为程序卡了。
- ⚠️ **`MenuButton` 的弹层走 `set_popover()`，内容一次性建好** ⇒ 上下文变了
  （有没有会话）菜单**不跟着变**；而且 `MenuButton` 自带的小三角在 GTK 4.18
  里压不掉。⇒ 顶栏/侧栏的 `+` 用**普通 `gtk::Button`** + `menu::popover()`
  （自己挂父），**每次点击按当前上下文重建**菜单。
- ⚠️ **弹层是 `set_parent` 挂上去的，不进容器的 children 链** ⇒ 从控件树里
  **找不到它** ⇒ 冒烟要拿它得走**测试钩子**（`Sidebar::plus_popover()`）。
- ⚠️ **弹层必须在一个真实 toplevel 里**才能 `popup()`：没有 toplevel 时
  GTK-CRITICAL 一串之后**直接段错误**（`gdk_surface_new_popup` 断言）。
- ⚠️ **子标签的 `+` 建库连接必须落在"它自己的"会话里**
  （`newmenu::run_in_session`）：用 `current_panel_state()`（**当前**会话）
  ⇒ 用户切到别的标签页再点，就建到那边去了。
- ⚠️ **欢迎页上顶栏「＋」是隐藏的**（既有行为："同屏只留一个"）——排查
  "顶栏没有 +"时别当成 bug（阶段 68 查了半天才发现是**基线就这样**）。

## 设置项的规矩（阶段 69 记，审计 P1-4）

- **设置项的归属登记在** `settingsui::SETTINGS`（注册表）：一行一个设置项
  （`id` / `label` / `page` / `from`）⇒ **每个设置项有且只有一个归属页**。
  改设置落在哪一页 ⇒ 改注册表 + 改那一页，**两处一起改**。
- ⚠️ **注册表的 `label` 必须与页面上的文字一字不差**：冒烟按文字核对
  "每项只出现在它归属的那一页" ⇒ 页面上的标题改了，注册表也要改
  （阶段 69 就因为「快捷键」↔「快捷键一览」差一个字被冒烟逮到）。
- ⚠️ **别留第二处设置入口**：传输设置原来在队列窗口顶部，现在只在首选项
  中心；队列顶部只留**只读摘要 + 「去设置」链接**。
- ⚠️ **用户可见文字里别留 Markdown 的 `**`**：GTK 标签不渲染，会原样显示
  星号（截图里一眼就看见）。
- ⚠️ GTK4 的 `Notebook::tab_label` 认的是**页控件**不是页序号 ⇒ 得先
  `nth_page()` 拿控件再问标签。
- ⚠️ **页签里的汉字会被压成「…」**：宽度按**显示列**算（汉字两列），
  用 `panel::subtabs::display_width` 换算，别手抄字符个数。

## 阶段 86 记：收口时挖出来的几条"静默无效"

- ⚠️ **`set_tab_reorderable` 必须在 `append_page` **之后****：GTK 要求页**先在
  notebook 里**才谈得上"可重排"。反着写，GTK 报
  `gtk_notebook_set_tab_reorderable: assertion 'list != NULL' failed` 并
  **静默丢弃**这个标记 ⇒ **所有页签都拖不动**，而且界面不报错、用户根本
  不知道有这功能（第三轮复查 N1；这功能从加上去那天起就没生效过）。
  ⚠️ GTK4 **没有**"读回这一页可不可重排"的接口 ⇒ 只能断言**源码顺序**
  （`lint_tests::页签可重排要在挂页之后`）。**静默无效只能靠源码/几何断言钉。**
- ⚠️ **`gtk::is_initialized_main_thread()` 是线程局部的**（gtk4-rs 的 `rt.rs`
  里是 `thread_local!`）⇒ **单测跑在 libtest 的子线程上**，除非这个线程恰好
  是当初调 `gtk::init()` 的那个线程，否则永远是 false ⇒ "GTK 没初始化"是
  **常态**。⇒ 断言里别把"没初始化"当成"坏了"（阶段 86 的主题单测并行跑时
  2/3 概率假红，害得"全量回归全绿"差点卡住）。
- ⚠️ **扫描器的"跳过 CSS"启发式要用长度当闸门**：阶段 81 的文案 lint 靠
  "字符串里同时含 `{` 和 `}` ⇒ 当 CSS 放过" ⇒ 于是 `format!("{name} 的值")`
  这种**带占位符的短字符串**也被一起跳过 ⇒ 界面文案里混进 `**` /「远端」
  **扫不出来**（实测：往 `src/` 丢一个探针文件就能绕过 lint）。
  ⇒ CSS 块是**很长**的一段 ⇒ 判"长且带花括号"才当 CSS。
- ⚠️ **GTK4 的 `TextView` 没有 `set_placeholder_text`**（那是 `GtkEntry` 的）
  ⇒ 要占位提示得自己拿 `gtk::Overlay` 叠一个 Label，文本为空才显示。
  ⚠️ 那个 Label **必须 `set_can_target(false)`**：不然它盖在编辑框上面，
  用户点了却聚焦不进去 ⇒ "编辑器坏了"。
- ⚠️ **新页签的初始文案要真算一遍**，不能靠标签的默认值：表文档的「数据」
  视图建出来时就带 target（"这张表还没有数据"），新建的查询页签没有
  （"还没有结果"）——两个说法不一样，靠默认值就有一半是错的。
- ⚠️ **回退验证没变红 ⇒ 断言没在测那条路径**（阶段 83 踩过）：回退
  `grid_empty_text` 的一个分支，冒烟**照样绿** ⇒ 因为新页签的标题一直是
  标签的默认值，那次调**压根没被调用**。⇒ 回退之后**一定要看输出**，
  别只看它绿不绿。

## 阶段 99 记：断线自愈（失败 ⇒ 重连一次 ⇒ 重试原操作 ⇒ 还失败才报错）

**用户原话**（2026-11-06）：
- 「SFTP 断了显示断开了，但点重连终端时 SFTP 没重连，要手动点重连」；
- 「就是在**异常处理程序中重连一次**，如果还是失败就报错，否则就**继续执行
  原来的操作**」；
- 「**终端和数据库里面也可以这样处理**」。

⇒ 落成三条链路：SFTP / 终端 / 数据库，**同一套「失败 ⇒ 自愈 ⇒ 才报错」的
形状**。

### 分工：判定放 worker，执行放 UI

⚠️ **失败分两类**（这是整套逻辑的地基）：
- 「**连接断了**」⇒ 能自愈（重连一次 + 重试原来的操作）；
- 「**服务器说不行**」（权限不足、重名、SQL 写错）⇒ **只能报错**，重试也是
  同样的错。

⚠️ **判定**用 **worker 共享标志**（`PanelState::conn_dead:
Arc<AtomicBool>`）+ **UI 自己的 `conn_ok`**，**不靠匹配错误文案**——文案会
翻译、会改，匹配它是脆的。

⚠️ **worker 必须在发事件之前就把标志写好**（`worker.rs::send_ev`：先写标志、
再发事件）⇒ UI 收到事件时读到的一定是**那一刻**的真实状态，没有竞态。
反过来（先发事件后写标志）⇒ UI 读到的可能是上一次的旧值 ⇒ 误判 / 漏判。

⚠️ **数据库侧为此新增结构化事件** `PanelEvent::DbLost { id }`（worker.rs），
替换了原先 8 处「数据库连接已断开」的 `DbError` 文案事件——数据库要靠
**事件类型**判「连接断了」，不能靠文案。

### 只重试一次（`retried` 闸门）

⚠️ 用户说的是「重连**一次**」⇒ 必须有闸门：没有它 ⇒ 重连成功、重试又失败 ⇒
又重连 ⇒ **无限循环**（用户看着是"程序在疯狂重连"）。
⇒ `PanelState::retried`：**成功了就清掉**（下一条操作还能自愈），
**又失败了就报给用户并清掉**。

⚠️ **闸门什么时候清，三种情况都得想清楚**（阶段 99 实测踩出来的）：
- **操作成功了** ⇒ 清（**不清的话**：自愈成功一次之后闸门一直挂着 ⇒ 之后
  **每一次**断线都被当成「重试后又失败」⇒ 永远不再重连）；
- **重连本身失败了** ⇒ 也清（那次**没进**「重连成功 ⇒ 重试又失败」的循环 ⇒
  不该占着用户的额度，否则用户下一次操作只会看到一个错、连重连都不发起）；
- **重试又失败了** ⇒ 清（这时才报给用户）。

⚠️ **重发什么要按种类分别记**（`PanelState::retry_ops: HashMap<RetryKind,
RetryOp>`）：失败事件只带"路径"这类信息，**够不着一条完整命令**——「重命名」
要知道改成什么名、「写文件」要知道内容 ⇒ **发命令时把整条命令记下来**，失败
时按种类取出来重发（`RetryOp`：List / Simple / ReadFile / WriteFile）。

⚠️ **但「记住的那条」不一定就是「失败的那条」**（阶段 99 复查时发现的
竞态）：`retry_ops` 记的是**最后一次发出去**的操作，中间插进来一条后台
刷新（终端目录跟随 / 远端目录 mtime 变化触发的**静默列目录**）就会改写它
⇒ 重试的变成别的目录 / 别的文件。
⇒ **列目录**：失败事件**自带路径**（`Listed { path }`）⇒ 直接拿它重发；
**其余种类**（失败事件里没有内容）⇒ **核对路径对不对得上**（`retry_op_matches`
纯函数 + 单测），对不上就**不重试**（重试错的那条 = 替用户干了别的事）。

⚠️ **状态顺序**：`schedule_retry()` 里是**先重连、后写状态**——`on_reconnect()`
自己也会写状态（「正在连接 ……」），写在它后面就把「连接已断开，正在重新
连接…」盖掉了。

⚠️ **数据库只对「查询」做「重连 + 重试原查询」**：翻页 / 元数据 / 写语句
**只重连不重试**（游标已经挪动，重发会翻错页）。

⚠️ **数据库自愈重连必须保住结果页签**（`dbui::clear_tabs(ui, keep_pages)`）：
重连走的是 `do_connect`，它会 `clear_tabs`（**结果页签 + 待办表全清掉**）⇒
断线时失败的那条查询**重发回去也没有地方放结果**：回包按待办表找落点，
找不到就把结果**丢掉**（用户看着就是"重连了，但那条查询没结果"）。
⇒ 自愈重连走 `do_connect_inner(st, ui, keep_pages = true)`（保住页签），
重发时**补登记待办**（`pending[id] = Query { tab_id, sql }`）。
⚠️ 顺带：页签被清掉时 `ui.docs` / `ui.struct_tabs` 要一起清（阶段 72e 的老坑：
**页签被摘了但 `ui.docs` 还留着** ⇒ `find_doc` 找到已经死掉的文档）——
但**保住页签**时文档还活着 ⇒ 不用清。**待办表在任何情况下都要清**（旧连接
上那些「在飞」的请求永远不会有回包）。

### 终端：把用户敲的输入攒起来，等新会话就绪再补发

⚠️ 终端的「原操作」= **用户在会话死后敲进去的输入**。用现成的 `encode_key()`
采集字节（**不要用 VTE 的 `commit` 信号**——有 pty child 时它压根不触发），
存在 `TermInner::pending_input` 里。

⚠️ **补发时机 = 看见提示符之后**（`ReadyCmd::Cmd`），**不是 Probe 阶段**：
Probe 阶段远端还没出提示符 ⇒ 补发进去会被**登录脚本吃掉**（当成登录名）。
⇒ spawn 成功后把 `ready_hook` 合并进现有的那个钩子。

⚠️ **「会话已结束」条 + 终端自带的「重新连接终端」按钮**都走同一个
`reconnect_hook` ⇒ 顺手把 SFTP 也救回来（`panel::reconnect_sftp_if_dead`，
**幂等**：`connecting` 挡着重复发起）。
⇒ 三处终端创建点都要装钩子：`Tabs::open` / `new_term_page` / `rebuild_term`。

### 冒烟

`examples/selfheal_smoke.rs`（10 步，已进 CI 清单）：SFTP 失败⇒自动重连 /
**上次重连失败⇒下一次操作照样发起重连** / 连上⇒重发原操作 / 重试又失败⇒
不再重连 / 数据库 `DbLost`⇒重连 / 连上⇒重发查询（**待办已补登记**）/
**自愈成功⇒闸门清掉⇒下次断线照样自愈** / 重连终端⇒SFTP 也重连。

## 阶段 200 记：主题层的几条规矩（改 `src/theme.rs` 前必读）

> 阶段 200「视觉基线 v1」（学 Davish 的整体观感）里挖出来的**通用**教训。
> 下面每一条都对应一个**已经修好、并且有断言钉着**的真实问题。

### ① 颜色只有**一张表**

- CSS 的 `@define-color` 段与 Rust 侧的 `bg_hex` / `panel_hex` / `chip_bg_hex` /
  `state_hex_for` **必须同源**（现在都是 `Tokens`）。
- ⚠️ **以前两份早就抄岔了**：CSS 的浅色 `pp_panel` 是 `#f7f8fa`，Rust 侧
  `panel_hex()` 返回 `#ffffff` ⇒ cairo 自绘的药丸底色跟 CSS 画的药丸
  **不是一个颜色**（谁也说不清哪里不对，但整屏看着"不协调"）。
- ⇒ **加/改颜色只改 `Tokens`**，别再单独抄一份。
  （单测 `theme::css_与_rust_侧同源` 钉着）

### ② **类选择器之间比的是「谁写在后面」**

- GTK 4 的 CSS 里**同特异度**的选择器**后写的赢** ⇒ 裸的 `.view` 会命中
  **TextView**（GTK 4 里 `GtkTextView` 的样式类**含 `view`**，探针实测
  `css_classes() == ["view", …]`）。
- ⇒ BASE 里一条 `entry, spinbutton, textview, .view { … }`，**`.view` 排在
  后面 ⇒ 它赢** ⇒ 编辑器正文被刷成面板色（白）⇒ 块面失效（实测：文件查看窗
  里正文是白的，日志块却是灰的 —— 差别只在日志块有个专属类、且写在后面）。
- ⇒ **只允许带前缀的 `.view`**（`treeview.view` / `iconview.view`）。
  （单测 `theme::不许有裸的_view_选择器` 钉着）

### ③ **加了令牌就要接到 CSS 上**

- 加了 `@pp_block` 却没在规则里用 ⇒ 那一层等于没加（看着一样）。
- ⚠️ **「跟随系统」的令牌块也得齐全**：少一个 ⇒ 引用它的规则**整条被 GTK
  丢弃**（**不报错**，只是那条规则不生效）⇒ 同一段代码在固定主题与跟随系统下
  **两种观感**。（单测 `theme::跟随系统的令牌块不许缺令牌` 钉着）

### ④ **别信肉眼，要读像素**

- 浅灰 `#f4f5f7` 与白 `#ffffff` 在截图上**几乎分不出**（244 vs 255）⇒
  「看着没生效」经常是**错的**（阶段 200 因此差点误判）。
- ⇒ `convert 图.png -format "%[pixel:p{x,y}]" info:` 读实际值。

### ⑤ **同一个函数上不许有两个 `#[test]`**

- Rust **允许**一个函数带两个 `#[test]` 属性 ⇒ libtest 会把它**展开成两个同名
  测试** ⇒ **测试数虚增**（阶段 200 踩过：批量替换断言时残留 5 个 ⇒ 1036 变
  1045，**多出来的 5 条全是假的**，还把"到底改没改"的核对搅了）。
- ⇒ `src/lib.rs` 的 `lint_tests` 有这条 lint 守着。

### ⑥ 行高只由代码层说了算

- GTK 4.18 的 TreeView **没有 `cell` 这个 CSS 节点** ⇒
  `treeview.view cell { padding: … }` **空转**（行高实际由
  `density::row_padding()` 决定）⇒ 以前那条规则加上单测一起在**演空转**。
- ⇒ 别再往 CSS 里写行高。（单测 `theme::行高只由代码层说了算` 钉着）

## 阶段 201 记：横向 `Box` 的宽度分配（做「窄栏 + 内容区」布局前必读）

> 阶段 201「容器工作台的左侧分组导航」里挖出来的**通用**教训。
> 下面每一条都对应一个**已经修好、并且有断言钉着**的真实问题。

### ① **横向 `Box` 会把剩余宽度喂给「看起来可扩展」的孩子**

- GTK 4.18 的 `gtk_widget_compute_expand()` **不是只看 `hexpand` 属性** ⇒ 它
  **顺着控件树往下问**：某个孩子 `hexpand(true)` ⇒ 那行 `Box`「可扩展」⇒
  `GtkToggleButton`（**不是 `Orientable`** ⇒ 它问孩子）也「可扩展」⇒ 装着它的
  **竖 `Box`也跟着「可扩展」**。
- ⇒ 横向 `Box` 会把剩余宽度**平分**给这些「可扩展」的孩子 ⇒ **本来该固定宽度的
  窄栏会被撑成几百像素**（阶段 201 实测：自然宽 **177px** 的左栏被撑到 **427px**
  ⇒ 表格只剩一条缝）。
- ⚠️ **`hexpand` 属性读出来是 `false`** ⇒ 只看属性会得出「它明明不 expand」的
  错觉 ⇒ **要问 `compute_expand()`**。
- ⚠️ **肉眼看截图会以为「设计本来就是这么挤」** ⇒ **必须读数字**
  （钩子量宽度 / 冒烟里钉一个上限）。

### ② **窄栏 + 内容区 ⇒ 用 `GtkPaned`，别用横向 `Box`**

- `Paned` 不看「可扩展」：**分割线左边固定宽度，右边吃剩下的** ⇒ 宽度**确定**。
- ⚠️ 分割线位置必须 ≥ 窄栏的**最小**宽度（CSS `min-width` ＋ padding ＋ border）
  ⇒ 否则 `Paned` 会把窄栏缩到最小、**内容被裁**。
- 附带好处：用户能**拖分割线**改宽（跟主窗口左栏一个脾气）。

### ③ **`ToggleButton` 的选中态 CSS 要带 `button.` 前缀**

- Adwaita 给 `GtkToggleButton` 的默认样式类里**含 `flat`** ⇒
  `button.flat:checked`（特异度 0,2,1）压得过 `.pp-nav-item:checked`（0,2,0）
  ⇒ 我们的规则**赢不了** ⇒ 选中项变成 **Adwaita 的淡蓝底**而不是我们要的灰底。
- ⇒ 写 `button.pp-nav-item:checked`（同特异度、写在后面 ⇒ 赢）。

### ④ **图标名要运行时探测**

- 本机 `/usr/share/icons/Adwaita/symbolic/` **是空的**（实际用 bloom / Papirus）
  ⇒ 写死一个图标名可能画成「缺图占位符」。
- ⇒ 用 `uikit::first_existing_icon(&[…])` 挑一个**确实存在**的；挑不到就只画文字。

### ⑤ ⚠️ **断言里的窗口尺寸要按「显示器实际尺寸」取**

- **GTK 会把窗口夹在屏幕之内** ⇒ 请求一个比屏幕还宽的窗口 ⇒ 量到的宽度是
  **屏幕宽**，不是你请求的宽 ⇒ **按请求值写的断言必红**。
- ⚠️ **CI 的 Xvfb 屏幕只有 1280 宽**（CI 那步是 `xvfb-run -a`，**不带 `-s`**）
  ⇒ 而本地跑 GUI 冒烟习惯带 `-s "-screen 0 1600x1000x24"` ⇒
  **本地绿、CI 红**（阶段 201 在 `docker_actioncol_smoke` 上又踩了一次：
  本地 29 个冒烟全绿，CI 红了）。
- ⇒ **窗口尺寸按 `gtk::gdk::Display` → monitor 几何取**；
  ⇒ **判据按控件的实际分配宽度写**（「表格 ≥ 阈值 ⇒ 该有的列必须在」），
  **别按「我请求了多宽」写**；
  ⇒ **阈值从库里取**（`pub const`）⇒ 测试里不抄一份。
- ⇒ **本地要按 CI 的方式复跑**：`xvfb-run -a ./target/debug/examples/<冒烟>`
  （**不带 `-s`**）⇒ 否则本地永远是 1600 宽 ⇒ 永远发现不了。

## 阶段 202 记：观感要「一套」（改标题 / 字体前必读）

> 阶段 202「详情页键值表」里挖出来的**通用**教训。

### ① **同一个页面里不许有两套标题观感**

- 阶段 200 统一了「白页面 ＋ 浅灰块 ＋ **小灰字分组标题**」⇒ 但**详情页那四张
  键值卡的标题还挂着 Adwaita 的 `heading`**（大号黑体）⇒ **一个页面里「大号黑体」
  和「小灰字」并存** ⇒ 层次打架。
- ⚠️ 这跟阶段 201 的「两套导航并存」是**同一类病**：**观感要的是「一套」**，
  不是「多一套也没坏处」。
- ⇒ 改标题样式前，先 `grep` 一遍**这个页面里所有标题**（`.pp-section` / `heading`
  / `title` / `subtitle`）⇒ **一次全改齐**。
- ⇒ 标题样式**统一走 `.pp-section`**（小号、半调、加粗）⇒ 别再用 Adwaita 的
  `heading`（大号黑体）。

### ② **等宽字只给「技术值」，判据写成一条规则**

- `.pp-mono`（等宽）给**时间 / 路径 / 镜像 tag / 环境变量 / `root`** 这类技术值
  ⇒ 同列的值**上下对齐**。
- ⚠️ **中文值不要用等宽字**（运行中、已停止…）⇒ 等宽的中文又宽又不齐，很难看。
- ⚠️ **判据只写一条：「纯 ASCII」** ⇒ 一条规则覆盖全部字段。
  ⇒ **不要给每个字段手工标**（手工标 = 下次加字段就漏，而且没人记得补）。

### ③ **要断言「样式类」，不是断言「看起来像」**

- 「看起来像小灰字」没法测 ⇒ 冒烟要能**读到控件的 `css_classes()`**。
- ⇒ 控件构造函数**必要时把句柄一起返回**（阶段 202 把 `mk_kv_card()` 的返回值
  从 `(Box, Grid)` 改成 `(Box, Grid, Label)`，第三个就是**标题标签的句柄**）
  ⇒ 再配一个测试钩子把「文字 ＋ 样式类」吐出来。
- ⚠️ **反向断言也要写**：「中文值**不挂** `pp-mono`」这种**否定式**断言能抓住
  「顺手给所有值都挂上等宽」的退化（正向断言抓不住）。

## 阶段 208 记：单页化（把「弹窗」改成「换页」前必读）

> 阶段 208「容器工作台彻底单页化」里挖出来的**通用**教训。

### ① **GTK 能做单页，不是工具箱的短板**

- Web 的「单页应用」= 浏览器这个运行时；GTK4 的对应物就是 **`gtk::Stack`** ＋
  `set_visible_child_name()`（**本项目早就在用**）＋ `gtk::StackNavigator`
  （阶段 201 的左栏就是它）＋ `AdwNavigationView`（libadwaita 1.4+）。
- ⇒ 遇到「网页那样一点就换页，GTK 能不能做」的问题：**先查自己的架构是不是
  用了「另开一扇窗」**，而不是怪工具箱。

### ② **「一页」＝ 一个 Stack，页名用 `pub const`**

- 页名写成 `pub const WORK_DETAIL: &str = "detail"` ⇒ 冒烟**从库里取**，
  **不抄一份**（阶段 200 的教训：抄岔 ⇒ 假绿）。
- ⚠️ **多层 Stack 要说清分工**（本项目：外层「我在看什么」／内层「列表里看
  哪一段」）⇒ 不然半年后没人说得清为什么要两层。

### ③ ⚠️ **「显示这一页」不等于「这一页已经布局过」**

- 换成页面布局后，控件可能**还没分配到尺寸** ⇒ VTE 报的是**默认值 80×24**
  ⇒ 远端 pty 按 24×80 建 ⇒ 容器里的 `stty size` 一开始就是错的。
- ⚠️ **以前踩不到**：在一扇**窗**里时，`present()` 之后布局很快，而起会话要走
  网络（几百毫秒）⇒ 控件早就量好尺寸了；**连接中枢复用连接**（没有网络往返）
  ⇒ 会话起得**很快** ⇒ 就踩到了。
- ⇒ **起会话前先确认控件量到尺寸**（轮询 `width() > 0 && height() > 0`）。

### ④ ⚠️ **别用「数顶层窗口」当「不弹窗」的判据**

- 实测 GTK 会多造 `visible=false`、尺寸 **0×0**、**没有子控件**的窗口；面板窗口的
  可见性也会随事件循环变 ⇒ **同一份代码连跑三次，断言时绿时红**。
- ⇒ 改成**结构不变式**：内容**是不是工作区 Stack 的子控件**
  （`widget.is_ancestor(&stack)`）⇒ **确定**。

### ⑤ **关掉流式后台要跟着「换页」走**

- 以前「关掉日志窗 ⇒ `connect_hide` ⇒ 停流」；改成页面后 ⇒「**离开日志页就停**」。
- ⚠️ **终端不一样**：切走**不收**会话（切回来 shell 还在），要收得点「关闭终端」
  或关页签 ⇒ **别一刀切**。

### ⑥ **每页的「返回」出口要一致**

- 每页标题行前面摆**同一颗**「← 返回列表」；**下级页**（查看文件）回它的
  上级（文件列表）而不是最外层。
- ⚠️ **Esc 也算一个出口**（以前是「Esc 关窗」）⇒ 焦点在输入框里时**不抢**；
  终端页**不抢**（那儿是真 shell，Esc 可能有意义）。

## 阶段 205–207 记：三个「 Davish 观感」条目 + 一个设置项的删除

> 阶段 205（绿点＋绿字）/ 206（行高放宽）/ 207（SQL 区不记住展开）里挖出来的
> **通用**教训。

### ① **「整格上色」和「逐项上色」是两回事**

- 需求「端口用蓝色」⇒ 最省事的是给**整个单元格**上色 ⇒ 但那样**没用的
  东西也变蓝** ⇒ **颜色就不再代表那个意思** ⇒ 信号废了。
- ⇒ 需要**逐项**上色 ⇒ GTK4 的 `CellRendererText` 有**两个**属性：
  `text`（**纯文字**，内部自己转义）＋ `markup`（**原始 markup**）。
- ⚠️ **GTK4 没有 GTK3 的 `use-markup` 属性** ⇒ 别去设它（设了也没用）。

### ② **一个颜色常常要同时当「底色」和「文字色」用** ⇒ 那就分两路

- 状态色（`pp_ok`/`pp_warn`/`pp_err`）本来是**底色**（药丸/徽章混淡了用）
  ⇒ 阶段 205 把它当**文字色** ⇒ 实测**暗色主题的 `pp_err` 压窗底只有
  3.70:1** ⇒ 一个令牌**不可能**两头都够（当底色时白字压它要够、当文字色
  时压面板底也要够 ⇒ 一个亮一个暗，互相矛盾）。
- ⇒ 两条出路：① 新令牌（要手挑 3 主题 × 3 状态 = 9 个值 ⇒ 迟早对不上）
  ② **现算**（`theme::status_text_hex()`：按底色调一档，**保色相只动明暗**）
  ⇒ 选了 ② ⇒ **一个公式、一处事实**。
- ⇒ **现算的颜色只能走 markup**（CSS class 只能给**固定令牌**）。

### ③ ⚠️ **「跟随系统」取色会造控件** ⇒ 必须缓存

- `system_fg_bg()` 取一次系统色要**造一个探针 `gtk::Label`** ⇒ 谁在
  **每行 / 每次重画**里调它，谁就在批量造控件（阶段 204 的端口蓝是**一行
  一次** ⇒ 一屏几十行就是几十个控件）⇒ 改成 **thread_local 缓存** ＋
  **切主题时清一次**。

### ④ ⚠️ **测试钩子要记「真画上去的东西」**

- 第一版钩子记的是「**打算用的**颜色」⇒ **反向验证不红**（把文字改成正文色，
  钩子照样报状态色 ⇒ 断言永远绿）⇒ 修正成记**实际用的 RGBA** ⇒ 反向验证
  才真的变红。
- ⇒ **教训**：钩子读**渲染器/控件的真实状态**，别读「自己算的意图」。

### ⑤ **「按档位问」而不是「问最后画的那一格」**

- 一屏里各种状态的行都有 ⇒ 「最后画的那格」是**哪一档**取决于滚动位置
  ⇒ 断言得**按档位问**（「运行中那一档是什么色」）。

### ⑥ **行高只由 `density::row_padding()` 说了算**（GTK 4.18 实测）

- CSS 的 `treeview.view cell { padding }` **那个节点不存在** ⇒ 压不动
  ⇒ 想「放宽呼吸感」只能改 `row_padding()`（标准 2 → 5 ⇒ 文件列表行高
  21 → 29px）。
- ⚠️ **但有的单元格是写死的留白**（容器表的 `avatarcell.rs` 写死 +8）⇒
  它**不受密度设置影响** ⇒ 两张表一个样一个不一样 ⇒ 改成同一个来源。

### ⑦ **删设置项 ≠ 只删读取**

- 「SQL 区不记住展开过」⇒ 不只是**不写**设置 ⇒ 整个 `[db] sql_collapsed`
  **读写一起删**（否则留一个永远读不到、写着没人看的半截设置）。

## 阶段 204 记：给**一格里的某几项**染色（markup ＋ 独立令牌）

> 阶段 204「端口蓝色等宽字」里挖出来的**通用**教训。

### ① ⚠️ **「整格上色」和「逐项上色」是两回事**

- 需求「端口用蓝色」⇒ 最省事的做法是给**整个单元格**上色 ⇒ 但那样
  **没用的东西也变蓝** ⇒ **颜色就不再代表那个意思** ⇒ 信号废了。
- ⇒ 需要**逐项**上色 ⇒ GTK4 的 `CellRendererText` 有**两个**属性：
  `text`（**纯文字**，内部自己转义）＋ `markup`（**原始 markup**）⇒
  逐项上色只能走 `markup`。
- ⚠️ **GTK4 没有 GTK3 的 `use-markup` 属性** ⇒ 别去设它（设了也没用）。

### ② **颜色是主题令牌 ⇒ 存进模型的那份会过期**

- 把 markup 存进**模型的一列**（`COL_PORTS_MK`）比在渲染时现算好：
  现算 ⇒ 每次重画都要重取主题色。
- ⚠️ **但颜色是主题令牌** ⇒ **切主题时模型里那份会过期** ⇒ 切主题要
  **重算一遍**（`refresh_ports_markup()` ⇒ `refresh_theme_colors()`）⇒
  跟阶段 203 的 `GtkTextTag` 同一路子。
- ⚠️ **接线一定要 grep 一遍**：阶段 203 加了 `dockerui::refresh_theme_colors()`
  却**忘了在 `tabs::refresh_theme_colors()` 里调它** ⇒ 切主题时颜色不更新，
  **界面照常、没人看得出来** ⇒ 写「刷新钩子」时顺手 `grep` 一下调用点。
- ⚠️ **遍历模型别忘了子行**：`iter_first` / `iter_next` 只走**顶层行** ⇒
  compose 项目的容器是**子行** ⇒ 重算时要用 `iter_children` 一并处理。

### ③ ⚠️ **别用 `\` 续行拼 CSS**

- 「跟随系统」的颜色块原来是一长串 `\` 续行 ⇒ 手抖多打一个 `\` ⇒
  **GTK 报「Theme parser error: Expected a valid selector」⇒ 整块
  `@define-color` 都没解析出来 ⇒ 界面直接花掉**。
- ⚠️ **单测查不到**（单测只查固定主题的 CSS，不查「跟随系统」那段）⇒
  只有 `contrast_smoke` 撞得出来。
- ⇒ **根治**：拼 CSS 的地方改成**纯函数一行一行拼** ＋ 单测盯住
  「每行都是 `@define-color 名 值;`」。

### ④ **独立令牌，别复用 `accent`**

- `accent` 是**选中/强调**色 ⇒ 别的语义再用它 ⇒ 用户分不清「这是选中态
  还是这一项有特殊含义」⇒ **每个语义一个令牌**（`pp_port`）。
- ⚠️ **新令牌必须自己算对比度**：Davish 那个蓝在白底只有 3.05:1 ⇒ 换更深的
  ⇒ **别照抄别人的色值**（抄之前先算 WCAG）。

### ⑤ **markup 里的 `\n` 仍然算换行**（实测）

- 端口列「一个端口一行」靠的是文本里的 `\n` ⇒ 换成 markup 后要确认它还在
  ⇒ **临时探针实测**：一行高 **19px**、两行高 **37px** ⇒ 换行有效。
- ⇒ **但别假设**：涉及排版的地方，**改完读一次像素/量一次尺寸**。

## 阶段 203 记：给文本染色（`GtkTextTag`）

> 阶段 203「日志时间戳染色」里挖出来的**通用**教训。

### ① **`GtkTextTag` 只认字面颜色，没有 CSS class**

- CSS 里写 `.pp-log-ts { color: … }` **对 `GtkTextTag` 无效** ⇒ 颜色得
  **写死在一个字符串里**（`set_foreground(Some(&"#rrggbb"))`）。
- ⇒ **切主题时要重设** ⇒ 照 `fileedit::refresh_theme_colors` / `dbui::refresh_theme_colors`
  的路子，加一个同名的 `refresh_theme_colors`，由 `tabs::refresh_theme_colors()` 调。

### ② ⚠️ **往 `TextBuffer` 里插字之后，旧的 `TextIter` 失效**

- ⇒ 要按**偏移**（`iter_at_offset`）**重新取** iter ⇒ 别复用插入前那个。
- 染色范围用「**插入前的偏移** + **前缀长度**」算出来。

### ③ **判据写「形状」不写「解析」**

- 「这是不是时间戳」只要判**形状**（`YYYY-MM-DDTHH:MM:SS` ＋ 可选后缀）⇒
  纯函数 ⇒ 能单测 ⇒ 不用起 GTK。
- ⚠️ **宁可漏判不可错判**：错判 ⇒ 把普通内容染了（更难看）。

### ④ **给容器命令加开关之前，先看下游有没有别的出口**

- `docker logs` 加 `--timestamps` ⇒ **下载日志那条命令也得加** ⇒ 否则
  「界面上看到的」和「存下来的」不是同一份东西。

## 架构边界

Rust 分层（模块间通过消息 enum 往来，禁止手写打包传参）：
`main.rs`（入口/CLI 分支，顺序：askpass → parse → print-config → selftest → GUI）
→ `term.rs`（VTE 终端）/ `panel/`（双栏 UI，`Rc<PanelState>` 仅主线程）→
`panel/worker.rs`（tokio worker 线程独占连接）→ `backend/`（russh 封装）→
`args/config/connmgr/util`。GUI 状态不得跨线程；worker 用
`Arc<Mutex<XferShared>>` 回传传输进度。

**数据库连接不在工作台里（阶段 13）**：工作台顶部**没有连接表单**，只有一行
「当前连接 [下拉] [+] [连接] [断开]」。连接信息在**连接管理器**与**会话树**里
维护（新模块 `panel/dbconn.rs`）：新建时**先选数据库类型**→**再选「在哪个会话
上连」**→ 再填地址/端口/用户/库/密码。数据库连接在两棵树里都**挂在对应的
SSH 连接下面**。**连接是"先建后用"**（保存即落盘，工作台只负责用），不再
"连上了才存"。

⚠️ **会话键必须两边一致**（数据库连接是按会话键分组的）：ssh config 别名
（`aly`）连上之前会被展开成真实主机名——面板里的 opts 是展开后的，条目本身
还是别名。两边算出的会话键不一样的话，连接会"挂在这棵树里、却在那棵树上
找不到"。所以算键统一走 `connmgr::entry_session_key()`（用展开后的主机）；
自定义条目的键是 `s:<名字>`，从**最近项**打开时要把条目的 `session_name`
带上，否则键又对不上了。

**连接页的两层结构（阶段 12，阶段 97 重组、阶段 98 加编辑器页，**阶段 178 之后
文件面板搬走**）**：连接页 = **只有子标签 notebook**（`panel/subtabs.rs`）。
⚠️ **文件面板现在不在连接页里了**（阶段 178 ⇒ 搬进**主窗口侧边栏**的「文件」
页签 ⇒ 跨连接固定、不会被拖走）⇒ 下面「阶段 97 把它搬进子页签」那段讲的是
**历史**，**机制已作废**：
**终端是第一个子页**，
数据库工作台（`panel/dbui.rs`）与文件编辑器（`panel/fileedit.rs`）也都是
子页，**不再是独立弹窗**。子标签的关闭回调必须抓**弱引用**（`Weak`），否则
PanelState → 子标签 → 回调 → PanelState 成环，面板永远释放不掉。没有子标签
容器时（老路径 / 单测 / 示例）要**兜底退回独立窗口**，否则那一页「存在但谁也
看不见」；兜底窗口必须自己新建，**不能借主窗口**（`set_child` 会把主窗口内容
整个换掉）。

⚠️ **阶段 97 为什么把文件面板搬进子页签**（用户 2026-11-05 报的现象）：
文件面板原先在**连接页那一层**（子标签区左边）⇒ 切到数据库页时它还占着
340px，而 GTK4 的 `Paned` **把空间给 end child**（`set_visible(false)` 就够）
⇒ 子标签栏左边界从 340 跳到 0 ⇒ **整排页签头左右乱晃**。现在：
- 连接页**没有**外层 Paned，文件面板归**当前那一页**管；
- 切到**终端页 / 文本编辑页**（阶段 98 加的）⇒ 把文件面板**搬进**那个页签
  的 Paned 槽位；
- 切到**数据库页** ⇒ 文件面板**让位**（整页替换），子标签栏不动。
⇒ 机制在 `src/panel/mod.rs` 的 `host_file_panel()` / `track_file_width()`
（阶段 97 起在 `src/tabs.rs`，阶段 98 挪到 `panel/mod.rs`——编辑器页也要用，
`panel/` 是它的正确位置）：**搬家走 Paned 的槽位 API**
（`set_start_child(None)` → GTK 自己 unparent → 再 `set_start_child(Some(..))`
挂新宿主 → 按 `st.file_w` 复位宽度），**不要裸调 `unparent()`**（会误伤别的
终端页签的宿主）。

⚠️ **宿主 Paned 必须有人强引用**（`PanelState::file_host`）：GTK4 里容器被
finalize 时会把它子控件一起 `gtk_widget_destroy` ⇒ **宿主页签一关，文件面板
就跟着没了**（`PanelState` 手里那个 Rust 引用救不回来——widget 已经被标成
「不可再用」）。留一份强引用 ⇒ 宿主不会被 finalize ⇒ 文件面板安全等到
下一次搬家。⚠️ 同理：**「Rust 侧还拿着它」不等于「它还活着」**——
被 destroy 过的 widget 再挂回容器会出问题。

⚠️ **阶段 178 之后上面这套「宿主 Paned 强引用」已经作废**（文件面板不再寄居
在别的页签里 ⇒ 没有「宿主页签一关文件面板就没了」这回事了）：
- **删掉的东西**：`host_file_panel()` / `track_file_width()` /
  `PanelState.{file_host, file_page_id, file_sub, file_w}` /
  `PageKind::Files` / `PageKindTag::Files` / `watch_file_host` /
  `SFTP_PANE_MAX_*`。
- **新的宿主 = 主窗口侧边栏**（`src/sidebarhost.rs`）：文件面板挂在「文件」页签
  的槽位里 ⇒ `Tabs::sync_sidebar_files()` 按「当前连接」换人（每会话一个面板）。
- ⚠️ **必须保留** `SlotKind::Files` 枚举与它的 `from_str`（**老布局文件里存着
  `"files"`**）⇒ 只是不再生成/还原（`layout/persist.rs` 的 `strip_files()` 会把
  老布局里那一格摘掉）。

⚠️ **GTK4 里搬 widget 的通用规矩**：同一个 widget 不能同时有两个父级
（`gtk_widget_set_parent: assertion 'gtk_widget_get_parent (widget) == NULL'`
是「已经挂上了」的报错，不是「没挂上」）⇒ 搬之前**先把它从旧槽位摘掉**
（Paned 用 `set_start_child(None)`，Box 用 `remove()`），再挂新父级。

⚠️ **子标签化之后，`db_ui.win` / `file_edit.win` 是「宿主窗口」（主窗口），
不是工作台/编辑器自己的窗口**：`destroy()` 它等于把整个程序关掉（而且
`panel::shutdown()` 是在**关连接标签**时调用的，不只是退出程序）。要关的只有
它们自己那些浮窗（搜索结果 / 执行历史）。

**对象属性详情（阶段 13.5）**：对象树右键「对象属性…」弹一个「属性 | 值」两列
的窗口（对标 Navicat 的 Details 面板）。元数据查询在 `backend/dbmeta.rs`：
PG 走系统目录、MySQL 走 information_schema，两边**列序刻意保持一致**（同样
10 项），取不到的项显示「—」而不是编一个。行数是**估算值**（PG `reltuples` /
MySQL `TABLE_ROWS`），标题写明「行数（估算）」；PG 没有创建时间、也没有「自增」
概念，那些项一律「—」。属性用**独立窗口**（跟搜索结果、执行历史一致），不占
工作台地方。

**表设计器改结构（阶段 14）**：表结构页签的**字段表是可编辑的**（列名/类型/
可空/主键/默认值），工具栏在**字段页里**（不跟底部的「执行 DDL」挨着，免得
用户点错——一个跑 DDL 页的 SQL，一个跑字段表的改动）。改动打包成**一条**
`ALTER TABLE` 发出（PG 与 MySQL 都支持一条语句多动作；PG 的 DDL 在事务里、
MySQL 8.0 是原子 DDL，所以天然全成功或全不动，**不必**再包事务）。SQL 生成在
`backend/dbmeta.rs::build_alter_table`（纯函数，12 项单测钉死方言差异）。

⚠️ **DbGrid 的两个坑（阶段 14 踩的）**：
- **`set_data` 会重建列，新渲染器默认不可编辑** —— `rebuild_columns` 里必须
  重新 `renderer.set_editable(self.editable.get())`，否则换一次结果集编辑功能
  就悄悄没了（结果网格没这个坑是因为它每次都重新进编辑模式）；
- **结构表必须 `set_sortable(false)`** —— 行在表里的先后就是列的先后，生成
  ALTER 按原顺序；用户一排就乱了。

⚠️ **字段表的「默认值」列没有值时要显示空**，不能显示 `NULL`：`NULL` 是 SQL
的 NULL 字面量，保存时会被当成"默认值 = NULL"，凭空给用户加一条 `SET DEFAULT`。

**表设计器改索引（阶段 15）**：索引页的网格也可编辑（索引名 / 列 / 唯一），
改动**打包成若干条语句**（PG 的 `DROP INDEX` / `CREATE INDEX` 是独立语句，
`ALTER TABLE` 管不了索引；MySQL 一条 `ALTER TABLE` 就能删一个建一个）。因此
`StructTab` 里有个**语句队列**（`sql_queue`）：一条回包到了再发下一条。

⚠️ **PG 的多条语句必须包在事务里，且失败要显式 `ROLLBACK`**：PG 支持事务性
DDL，不包事务中途失败会留下"旧索引删了、新索引没建"的半截结构；而 PG 的事务
一旦有语句失败就进入 **aborted** 状态，不显式回滚的话，这个连接上的事务会
一直挂着（后面的语句全都失败）。

⚠️ **MySQL 的 TEXT / BLOB 列建索引必须给前缀长度**（`note(10)`），不给就报
`ERROR 1170 BLOB/TEXT column used in key specification without a key length`
——这是真库上撞出来的（手写 `CREATE INDEX idx ON t (text_col)` 直接失败）。
PG **不支持**前缀索引，填了长度要在生成语句前拦下。

**表设计器改外键（阶段 16）**：外键页的网格也可编辑（约束名 / 本表列 / 引用表 /
引用列）。**只改名**和**改了引用**是两条不同的路径——只改名时 PG 走
`RENAME CONSTRAINT`（一步）、MySQL 删了重建；改了引用一律删了重建。
⚠️ **最容易改坏的地方是"用户只想改个约束名，结果引用列被清空了"**，所以这两
条路径必须分开走。

**结果网格的列显示设置（阶段 17）**：结果页签工具栏多一颗 `view-columns-symbolic`
图标（Navicat 的字段显示设置），表浏览页签与**普通 SQL 查询页签**都开放。
⚠️ **存的是「原始列下标」，不是显示位置** —— 隐藏几列后显示位置跟原始下标就
错位了，编辑单元格时会把改动记到别的列上（改 A 列写进 B 列）。所以 `DbGrid`
存的是 `(原始列下标, 是否显示)` 的**完整顺序**，编辑回调捕获的也是原始下标。
⚠️ **必须存完整顺序，不能只存可见的那些**：只存可见列的话，藏起来的列没有
位置，用户点一次「全显示」列顺序就变了（被藏过的列跑到末尾）。**隐藏只影响
显示**——待保存的 UPDATE 与导出的 INSERT SQL 仍按**全部列**算。

⚠️ **驱动错误别直接甩给用户**（2026-10 实测）：tokio-postgres 在"服务端要密码、
我们没给"时抛的是 `Kind::Config`，`Display` 出来只有一句 **"invalid
configuration"**（真正的原因 "password missing" 藏在 `source()` 里）。用户看到
这句完全不知道该干嘛，只能来问人。**认 cause 而不是认 Display 文本**：PG 看
`source()` 是不是 "password missing"；MySQL 看 1045 且消息含 `using password: NO`
（`YES` 是密码真错了，不该再弹密码框）。识别出来就**弹密码框**让用户当场输、
输完自动重连（对标 Navicat），别甩英文。

⚠️ **当场输入的密码要按连接名分开存**：只有一个"口袋"的话，切到别的连接会把它
带过去——严重的会把 A 的密码发到 B 的服务器上。

⚠️ **别用 `git apply --cached --unidiff-zero` 拆提交**：`-U0` 的 hunk 没有上下文，
git 只能靠行号定位，**后面的 hunk 会插到错的位置**（实测把一段函数插进了
`on_meta` 的表达式中间，还把一行插进了别的函数）。要拆提交就**按行号切片**
删/摘（`python` 里逐行处理，别用大正则跨函数匹配——`.*?` 会在函数里提前收尾，
把中间的代码一起吃掉）。

**CSV 导入向导（阶段 18）**：对象树右键表 →「导入数据（CSV）…」。
⚠️ **MySQL 不能一次发多条语句**：`query_iter` 发的是一条 COM_QUERY，服务端
默认不允许多语句（除非客户端开了 `CLIENT_MULTI_STATEMENTS`）；PG 的
`simple_query` 可以。所以导入是**PG 一批 20 条、MySQL 一条**。
⚠️ **导入要整体回滚**：整批一个事务，任何一行失败就全部回滚（"要么都进、
要么都不进"）；PG 合并发送失败时先粗定位到那一批，再**逐行重试**找具体行
（反正马上要回滚，不怕重复插）。
⚠️ **导入前先本地校验**（`dbmeta::edit_literal`）：整数列里写着 `abc`，要在
**动库之前**报「第 N 行「age」：应为整数」——不然插到那一行才炸。
⚠️ **导入与导出必须用同一套转义**（`dbmeta::build_insert_rows`）：不然"导出再
导入"会把 `\` 和 `'` 转两次，对不上。
⚠️ **CSV 解析必须是纯函数 + 单测**：引号里的逗号、字段里的换行、`""` 转义、
BOM、CRLF 这些，在界面上只表现为"第 3 行多了个逗号"，根本没法查。
⚠️ **约束错误要翻成中文**（`backend::db::explain_constraint_error`）：PG / MySQL
的原文都是英文（`duplicate key value violates unique constraint …`），用户
只会来问"这是什么意思"。**原文要留着**（查资料、找是哪个约束）。

⚠️ **`exec_sql_now` 是执行 DDL 的，`run_sql_now` 才是查结果的**：`exec_sql_now`
走 `DbExec`（只回影响行数，**不开结果页签**），拿 `SELECT count(*)` 的结果要用
`run_sql_now`（走查询路径、会开页签）。搞混了会读到**上一个页签**的数据，
误以为行数不对。

## 仓库布局：主线 = 仓库根 = GitHub 仓库（2026-11-01 起）

⚠️ **本仓库就是公开发布的仓库**（`git@github.com:fwt11/puttyplus.git`，`main`
分支 + `v0.1.0` tag）。crate 在**仓库根**，**没有 `rust/` 子目录** ⇒ `cargo build`
直接在根目录跑，改完 `git push` 即发布（不用再"复制两棵树 + 手工脱敏"）。

**旧开发历史**（100+ 提交，阶段 1–96，还是 `rust/` 布局）在
`../putty-dev-history-2026-11-01.bundle`（`git bundle`，`git clone <bundle>` 可还原）。

### 台账：**已入库**（2026-11-11 起）

⚠️ **2026-11-11 用户拍板：「把本地台帐也加入git，方便在其他平台继续开发」**
⇒ 以前只在本机的过程台账，**现在都跟着仓库走**：

| 文件 | 内容 |
|---|---|
| `AGENTS.md` | 本文件：项目说明书 + 踩坑记录 |
| `RESUME.md` | 工作笔记（接着干先看这里） |
| `docs/功能说明-内部.md`、`docs/README-开发版.md` | 功能说明的内部版（含阶段号 / 审计编号） |
| `docs/UI_AUDIT.md`、`docs/UI_IMPROVE_*.md`、`docs/UI_REVIEW_*.md`、`docs/ui-review-*/` | UI 审查文档与证据截图 |
| `tools/ROADMAP.md`、`tools/FEATURE_PARITY.md`、`tools/DBX_PLAN.md` | 阶段总账 / Rust-only 清单 / 数据库工作台计划 |

⇒ **换台机器（Windows / 另一台 Linux）clone 下来就能接着干**，不必再手工搬
这些文件。

### 仍是纯本地、不入库的东西

| 文件 | 为什么 |
|---|---|
| `c/` | C 版源码（已冻结，只作命令行契约的历史依据） |
| `tools/compat_check.sh`、`tools/shot_*.sh` | 活体对照与截图脚本（C 版在时才有意义） |
| `release/`、`release-github/`、`.shots/`、`.ui-audit/`、`.zcode/`、`.git-dev-old/` | 各机器的产物目录 |

⚠️ 这些的排除规则**分两处**：产物目录写进 **`.gitignore`**（跟着仓库走 ⇒
各机器行为一致），`c/` 与本地脚本留在 **`.git/info/exclude`**（本地）。
⇒ `git add -A` 也不会误提交它们。

### 公开纪律

- **真实主机名 / IP / 密码 / 内网域名一律不进仓库**：示例与单测里用占位值
  （`10.0.0.9` / `host.example.com` / `srv-01` / `db-password` / `/home/user`）。
  ⚠️ 换 IP 时**别把两处不同主机撞成同一个** —— 有两个单测靠"主机不一样"来
  断言：`connmgr::find_fwd_target_ambiguous_aliases`（NoEntry 用例）与
  `known_hosts::wildcard_and_multi_hosts`（通配符用例）。
- **公司名不出现**在 README 与 `docs/` 的公开文档里。
- 阶段号（`（阶段 NN）`）与审计编号目前**留在源码注释里**，公开仓库也带着 ——
  已向用户说明，用户选择保留（那是开发过程的自述，不是机密）。
- `docs/功能说明.md` 是公开版（由内部版 `docs/功能说明-内部.md` 改写而来：
  删内部阶段号 / 审计编号 / 与早期实现的对照）；`docs/命令行契约.md` 同样。

### deb 的 libc 依赖被弱符号撑高（2026-11-01 用户报「装不上」）

**症状**：用户从 Releases 下 deb 装不上 —— `依赖关系问题 … 依赖于 libc6 (>= 2.39)；
然而系统中 libc6 的版本为 2.38-6deepin30`（Deepin 25 就是 glibc 2.38）。

**根因**（不是 bug，是链接期行为）：Rust 的 std 以**弱引用**方式用
`pidfd_spawnp` / `pidfd_getpid`（glibc 2.39 才有的函数）。**构建机 glibc ≥ 2.39**
（Debian 13 / Ubuntu 25.04）时，链接器给这些弱引用打上 `GLIBC_2.39` 版本标签 ⇒
`dpkg-shlibdeps` 把依赖算成 `libc6 (>= 2.39)`。可程序**本来能跑**（弱符号缺失时
std 会走回退路径），只是加载器每次启动打一行
`weak version 'GLIBC_2.39' not found`。

⇒ **在 glibc 2.38 的机器上构建就不会有这个问题**（那里根本没这两个符号，链接器
不打标签，依赖停在 `libc6 (>= 2.34)`）。所以"本地打的包能装、CI 打的包装不上"
是这个原因，不是 CI 环境脏。

**修法**：`tools/strip_weak_glibc_versions.py` 把弱符号的版本索引置 0，并从
`.gnu.version_r` 的 aux 链上摘掉对应的版本需求条目 ⇒ 二进制与"在老 glibc 上编译"
等价（加载器也不再报警告）。`debian/rules` 的 `override_dh_auto_build` 与两套
工作流在编译后各跑一遍；CI/Release 里还加了一步核对 deb 的 `Depends` 不许再出现
`libc6 (>= 2.35)`。

⚠️ 写这个脚本时踩过的坑：
- **ELF 绑定常量是 `STB_LOCAL=0 / STB_GLOBAL=1 / STB_WEAK=2`**（不是 1/2 反过来）——
  搞反了会把弱符号当强符号，脚本就啥也不干；
- **`.gnu.version` 里的版本索引 = 对应 `Elf64_Vernaux.vna_other`**，不是它在 aux
  链里的位置；
- 只清符号的版本索引**不够** —— 加载器还会逐条检查 `.gnu.version_r` 里的版本需求，
  那条 `GLIBC_2.39` 不摘掉，启动时照样打警告。

### GitHub Actions（`.github/workflows/ci.yml`）

在 **`debian:trixie` 容器**里跑：GTK 4.18.6 / VTE 0.80.1 正好是 `debian/control`
声明的依赖下限（Ubuntu runner 只有 GTK 4.14，编译期会被 gtk4-sys 的版本断言
挡下）。步骤 = 装依赖 → 装 stable 工具链 → 缓存 → 打印工具链版本 → 编译 release →
单测（**故意不给 DISPLAY**）→ GUI 冒烟（`xvfb-run`，example 跑在主线程）→
命令行契约回归 → 上传可执行文件 → 打 deb → 上传 deb。

⚠️ 三个踩过的坑：

- **容器 job 里 `HOME` 不是 `/root`**（runner 设成 `/github/home`）⇒ rustup 要装
  到**固定路径**（`/opt/rust`），并把 `CARGO_HOME` / `RUSTUP_HOME` 写进
  `$GITHUB_ENV`；写死 `$HOME/.cargo` 会让 `rustc`/`cargo` 根本不在 PATH，编译
  步直接 command not found。
- **`libudev-dev` 不能少**：`serialport` → `libudev-sys` 要 pkg-config 找
  `libudev.pc`，而它既不是 GTK 的依赖也不是 VTE 的依赖 ⇒ 干净环境默认没有，
  编译期就炸。已补进 `debian/control` 的 Build-Depends（这原本是被本机环境
  掩盖的缺陷：在别人机器上打 deb 也会挂）。
- **Actions 的日志下载要 admin 权限** ⇒ 调试 CI 失败时**别指望 API 拉日志**。
  替代办法：把失败详情做成 **`::error::` 注解**（check-runs API 能读）。
  ⚠️ 注解是**单行**文本：日志里的 ANSI/控制字符会**把整条注解吃掉**，
  整条太长（>1KB）也会被丢弃 ⇒ **gzip + base64 再分段发**（每段一条注解）。
  ⚠️ **run 级日志匿名也看不到**（网页上写着「Sign in to view logs」）；
  **artifact 也一样**（下载要登录 ⇒ 匿名 401）⇒ 诊断只能靠**注解** ⇒
  注解机制**必须真的发得出去**（见下面那条）。
- ⚠️ **编译失败必须看得见**（2026-12-01 改）：**别在脚本里用管道**
  （`cargo build | tee` ⇒ 退出码只能靠 `${PIPESTATUS[0]}` 拿）—— 上一版就
  因为「脚本在**别处**挂了」而**整段补救逻辑没跑到** ⇒ 页面上只剩一句
  「Process completed with exit code 2」，**一条注解都没有**。⇒ 现在：
  ① `cargo` **直接写日志文件**（不用管道 ⇒ 不依赖 `PIPESTATUS`）；
  ② **`trap ... EXIT`** ⇒ **无论怎么退出**（含意外）都发一条注解；
  ③ 注解带**日志尾部 40 行**（不只 `^error` 那几行 ⇒「failed to download」
     「zig 失败」这类也看得见），且**剥掉 ANSI 颜色**、转义 `%` 与 `::`。
- ⚠️ **缓存分两份，别再合**（2026-12-01 改）：`registry`（下载好的 .crate，
  **只读数据**）与 `target`（编好的产物，**半成品可能有害**）**分开缓存**：
  · registry **失败也要保存**（`if: always()`）⇒ 下载不会白费 ⇒ 下轮不用
    再冒网络抖动的风险（run 169–172 就是冷缓存重下 crate 时连环挂的）；
  · target **只在编译成功后保存** ⇒ 被取消的 run 不会把半成品写进缓存。
  ⚠️ **缓存键用「依赖图哈希」**（`tools/dep_cache_key.py`）⇒ **改版本号不再
  作废整份缓存**（原来用 `hashFiles('Cargo.lock')` ⇒ 每次发版都全冷编译）。
- **`xauth` 不能少**：Debian 的 `xvfb` 包**不依赖** `xauth`，而 `xvfb-run`
  找不到 `xauth` 就直接 exit 3（"xauth command not found"）⇒ GUI 冒烟全挂。
- **基础镜像里一个字体都没有**：GTK 没字体会起不来 ⇒ 装 `fontconfig` +
  `fonts-dejavu-core`（界面是中文的，再加 `fonts-noto-cjk`）。
- **单测那步不要给 DISPLAY**：libtest 把每个测试跑在子线程上，GTK 要求在主
  线程初始化。容器里有 xvfb ⇒ `gtk::init()` 真成功 ⇒ 那几个 GTK 用例就在
  子线程里操作 GTK ⇒ 命中 GTK 的致命断言 ⇒ **整个测试进程 abort**（失败段是
  空的，只有 "test failed"）。不给 DISPLAY 时 `gtk::init()` 返回 Err ⇒ 用例按
  设计跳过 ⇒ 与本机一致。**GUI 的断言要跑 example**（独立进程 ⇒ 主线程）。
- **契约检查依赖 HOME 的路径形状**：脚本里 `-i ~/.ssh/id_rsa` 的 `~` 是
  **eval 所在的那个 shell** 展开的（既不是 HOME 环境变量，也不是程序自己
  展开）⇒ 输出的 keyfile 长成 `$HOME/.ssh/...`；黄金基准是在 `/home/<用户>`
  下生成的 ⇒ HOME 不在这个形状下，73 条里那两条带 `~` 的全 DIFF
  （实测 `HOME=/tmp/xxx` ⇒ PASS=71 FAIL=2）。⇒ CI 里跑契约前
  `export HOME="/home/$(id -un)"`。

### 发布说明的写法（2026-11-14 用户定的格式，参考 deepseek harness）

**格式**：**分类 + 每条一句话** —— 一句话说清**一个问题**（用户能感知的事）；
不写文件名、不写函数名、不写 commit 号、不写「改了什么代码」。

```markdown
## PuTTYPlus {{VERSION}}

PuTTY 兼容的 SSH 终端 + 图形化 SFTP + 数据库工作台（Linux / GTK4）。

**下载**
- `puttyplus_{{VERSION}}-1_amd64.deb` —— x86-64 的 Debian / Ubuntu 等发行版安装包
- …（其余资产：arm64 deb / 免安装 tar.gz / Windows zip；校验和见 `SHA256SUMS`）

**新增功能**
- 一句话说明新增了什么。

**体验优化**
- 一句话说明体验变好了哪。

**修复**
- 一句话说明原来哪里坏了、现在好了。

**Windows 版的已知差异**
- 一句话一条（用户必须知道的行为差别）。

**特性**
- 一行总览（终端 + SFTP 双栏同窗口 · 数据库工作台 · …）。
```

- ⚠️ **分类只用这几个**：`新增功能` / `体验优化` / `修复`（外加固定的
  `下载`、`Windows 版的已知差异`、`特性` 三段）。
  **修复**段写「原来…现在…」⇒ 用户一眼看出差别。
- ⚠️ **每版只写本版的变化**：**不要**再写「上一版内容照旧」的回顾 ⇒
  GitHub Releases 页面自己就是完整历史（以前的版本号说明里有大段回顾，
  越滚越长 ⇒ 换格式时删掉）。
- ⚠️ **不要拼接作者**（用户 2026-11-14 定的）：deepseek harness 那种带
  `@名字` 的写法**不抄**——只留「一个问题一句话」。
- ⚠️ **模板**：`docs/发布说明/_模板.md`（照它抄，别每次现想结构）。

### 发版踩坑：**矩阵里一条腿挂了 ⇒ Release 整个不发**（2026-12-08 记，v0.9.10）

- **现象**：tag 推上去后，Release 工作流 **amd64 ✓ / Windows ✓ / arm64 ✗**
  ⇒ 「建 Release 并上传资产」那一步被跳过 ⇒ **GitHub 上没有 v0.9.10 的
  Release**（用户 2026-12-08 发现）。
- **为什么难查**：**run 级日志只有 admin 能下载** ⇒ 公开接口只给一条
  「Process completed with exit code 2」⇒ 看不出是哪一步、什么原因。
  （失败步骤的注解也只是一句退出码。）
- **已发生的同类事故**：
  | 版本 | 挂在哪 | 怎么修的 |
  |---|---|---|
  | v0.9.9（第一次） | **Windows 单元测试** | 删远程 tag 重打 ⇒ 第二次全绿 |
  | v0.9.10（第一次） | **arm64「打包 deb」** | 同上（本次） |
  ⇒ ⇒ **矩阵腿偶发挂是常态** ⇒ 修法固定：**删远程 tag 重推**。
- ⚠️ **重推前必须先确认 GitHub 上确实没有那个 Release**
  （查 releases 列表 ⇒ 没有 vX.Y.Z 才能动 tag）。
- ✅ **本次顺手加固**（release.yml）：「打包 deb」步骤改成**失败重试 2 次**
  ＋ 失败时把日志尾巴**传成 artifact**（build-deb-fail-<arch>.log）
  ⇒ 下次再挂，**不用 admin 就能拿到日志**。

### 发版（打 tag → GitHub Actions 出 Release）

⚠️ **2026-11-03 踩过的坑：v0.2.0 那次发布是坏的**——tag 打的是 `v0.2.0`，
可 `Cargo.toml` 与 `debian/changelog` 还停在 `0.1.0` ⇒ 产出的 deb 叫
`puttyplus_0.1.0-1_amd64.deb`（**和 v0.1.0 的同名**），Release 正文也写着
「PuTTYPlus 0.1.0」（正文硬编码在 workflow 里）⇒ 用户装上后「关于」里
显示的还是 0.1.0。⇒ 根因：**版本号有三个来源且互不校验**。

现在的护栏（三道）：

1. **`tools/check_version.py`** —— 版本号校验的**唯一入口**：
   `Cargo.toml` ⟷ `debian/changelog` ⟷ **`Cargo.lock`** ⟷ git tag 必须一致。
   ⚠️⚠️ **`Cargo.lock` 是**第四处**（2026-12-17 v0.9.23 实测踩到）——
   只改 `Cargo.toml` 的版本号、忘了同步 lock ⇒ CI 的 `cargo fetch --locked`
   直接报 *"cannot update the lock file ... because --locked was passed"*
   ⇒ **三条构建腿全挂 ⇒ Release 整个没产出**（要删远程 tag 重推）。
   ⇒ **改完 `Cargo.toml` 的版本号 ⇒ 立刻跑一次 `cargo fetch`**（把 lock
   里根包那条同步上）⇒ `check_version.py` 现在会把这一处也查出来。
   ```bash
   python3 tools/check_version.py            # 查 Cargo.toml ⟷ changelog
   python3 tools/check_version.py v0.3.0     # 再跟 tag 比
   python3 tools/check_version.py --print    # 只打印当前版本
   ```
2. **CI（`ci.yml`）**：checkout 之后先查一次（坏得快），打 deb 之后再核对
   **产出的 deb 文件名带的是不是当前版本号**。
3. **Release（`release.yml`）**：发版前再查一次（带 tag）；发布说明
   **不再硬编码** ⇒ 按版本放在 `docs/发布说明/<tag>.md`，`{{VERSION}}`
   会被替换成实际版本号；**文件不存在 ⇒ 直接失败**（宁可不发，也不要发
   一个说错版本的说明）。

⇒ **发版清单**（顺序别乱）：
```bash
# 1) 升版本号：**三处**一起改（第三处是 Cargo.lock！）
#    Cargo.toml      → [package] version = "0.3.0"
#    debian/changelog → 顶条加 puttyplus (0.3.0-1) unstable; urgency=medium
#    Cargo.lock      → cargo fetch（根包那条的 version 跟着 Cargo.toml 变）
# 2) 写发布说明：docs/发布说明/v0.3.0.md（正文里用 {{VERSION}} 占位）
# 3) 本地校验
python3 tools/check_version.py v0.3.0
bash tools/cli_contract_check.sh
# 4) 提交 + push
git add Cargo.toml Cargo.lock debian/changelog tools/check_version.py \
        .github/workflows/ docs/发布说明/ && git commit -F /tmp/msg.txt && git push origin main
# 5) 打 tag（push tag 触发 release.yml）
git tag -a v0.3.0 -m "PuTTYPlus 0.3.0：…" && git push origin v0.3.0
```

⚠️ **版本号现状（2026-12-13）**：`v0.9.17` **正在发布**（阶段 233：跨平台
视觉统一 ＋ 阶段 226–232：结果表可编辑那一串）⇒ tag 推上去后由 `release.yml`
出 Release（**8 个资产**：两个 deb、两个 tar.gz、两个「无 vte」变体 tar.gz、
Windows 安装包、SHA256SUMS）。
⚠️ **`v0.9.16` 这个 tag 只在本地、永远不推**：它是阶段 226 那轮打好的
（`a8d8032`），但**那一版之后的树里 CI 一直是红的**（阶段 223 顺带修掉的
「6 个冒烟一直红」＋「i18n 译文 lint 的截断点」两处修复都在它之后）
⇒ 推它只会得到一次**失败的**发版 ⇒ **直接跳到 v0.9.17**。
本地三处版本号必须一致（`python3 tools/check_version.py v0.9.17`：**Cargo.toml**
⟷ **debian/changelog** ⟷ **tag**）⇒ **已推的 tag 不移动**（要换版本就发新的）
⇒ **下一个版本是 `v0.9.18`**（补丁号；新功能仍走 `v0.10.0`）。
（`v0.9.0` 装了阶段 112/113/114/115/116/118/119/120/123/124/125 ＋
文件面板按文件名过滤：容器日志流式、容器内终端（`docker exec -it`）、容器
监控曲线、镜像/卷/网络只读列表、容器内文件浏览 ＋ 上传下载、容器 shell
入口三处、容器终端工具条（切 shell/重连/清屏/搜索）、镜像的推送/导出/打
标签/删除、容器页 loading 动画、编辑器落在容器页、断网后光标停闪；
＋ 修复：编辑器查找条横向乱动 ＋ 回车不跳下一个匹配、ghostty 查找看不见 ＋
输入后不回底、远程命令退出码恒 0。）
（历史：v0.6.0、v0.7.0、v0.7.1、v0.7.2、v0.8.0 也都发了。两次「想替换已发版本」的场合——
v0.5.5 与 v0.7.1——最后都选了**发新的**⇒ **已发版本的 tag 与资产保持原样**。）
⚠️ **替换已发布版本的技术代价**（用户问过，做之前先想清楚）：要删远端 tag
+ 删 GitHub Release + 重打 + 重跑发版；已下载过的人手上的包与新 tag 的
源码**对不上**、同名资产被覆盖后**校验和失效**。

⚠️ **deb 的包名与包版本来自 `debian/changelog`，不是 `Cargo.toml`** ⇒
只改 `Cargo.toml` 是**不生效**的（v0.2.0 就是这么翻车的）。
⚠️ 程序的「关于」框显示 `CARGO_PKG_VERSION`（= `Cargo.toml` 的 version）
⇒ 两处都得改。
⚠️ 本机**没有 `gh`、没有 GitHub token** ⇒ 只能 `git push` tag 触发 Actions；
**删已发布的 Release / 改 Release 正文**得用户在网页上自己弄。

## 阶段 237：端口映射**全局清单** ＋ 顶栏「端口映射…」按钮（2026-12-16 记）

用户要求：「端口映射也要参考数据库和代理设置，让用户可以将映射的端口存下来，
点击按钮后可以选映射哪个端口。另外，端口映射也在顶栏放一个按钮。」
⇒ **用户拍板三条**：① 选一条已保存的映射 ⇒ **两个**落地动作（`现在启用`
＋ `保存到连接配置`）② 顶栏按钮点开**就是清单窗口**（不是只弹选择列表）
③ 清单存 `connections.ini` 的 `[portmaps]` 段（跟代理清单同文件）。

- **存储**：新模块 `src/portmaps.rs` —— **键 = 清单项名字**，**值 = 内部形
  规则串**（`L:[监听地址:]监听端口:目标主机:目标端口` / `R:…` / `D:…`）。
  ⚠️ **值为什么就是内部形**：这份串**同时**是三处要用的同一形状 ——
  ① 进程内 worker 加规则（`WorkerCmd::ForwardAdd{spec}` → `forward::parse_rules`）
  ② 连接配置的 `inprocess_forwardings` 键（`forward::to_storage_value`）
  ③ 清单项自己的显示与校验（`FwdRule::to_local/to_remote/to_socks`）
  ⇒ **不新造格式**、不引入第二套解析器。
  ⚠️ 清单里**只有进程内**的规则：终端承接那套（交给 spawn 的 ssh -L/-R/-D）
  生效路径完全不同，混进来又变成「两套机制长得一模一样」。
- **界面**：新模块 `src/portmapui.rs`（形状照 `src/dbmgr.rs`：说明行 ＋
  「通过会话」下拉 ＋ 列表 ＋ **错误提示行** ＋ 按钮条）。**错误提示留在
  窗口里**（窗口不关）——出错时用户要能当场改。
- ⚠️ **「保存到连接配置」必须追加、不能覆盖**：`save_inproc_forwards_to_target`
  是**整段覆盖** ⇒ 直接拿它写一条规则会把那条连接**已有的**转发全清空
  （用户只想加一条，结果把之前配的全丢了）⇒ 新函数
  `connmgr::append_inproc_forward_to_target`（追加 ＋ 按 `kind+spec` 去重）。
  ⚠️ 转发管理窗口那个「保存列表到连接配置」是「保存整份列表」，语义不同，
  **不能照抄**。
- ⚠️ **connections.ini 现在住着三样东西**（连接条目、代理清单、端口映射
  清单）⇒ 读写**必须走同一个函数**（`connmgr::ini_load_from` /
  `ini_save_to`，本阶段放开成 `pub(crate)`；`src/proxies.rs` 也改走它）
  ⇒ 否则「保存代理清单」会把「端口映射清单」那段抹掉（整文件覆盖）。
- ⚠️ **`[portmaps]` 段不会被当成连接条目**：`connmgr::load_custom_from`
  要求组里**同时**有 `name` 与 `host` 两个键 ⇒ 新段没有 ⇒ 天然跳过
  （单测 `清单段不被当成连接条目` 钉住）。
- **入口**：顶栏 `SESSION_ACTIONS` 加第 4 颗（图标 `network-wired-symbolic`，
  随包 93 个里 ✔、`src/` 里没人用）；「工具 → 端口映射…」；「＋」新建菜单。
  ⚠️ 顶栏那颗**没会话时置灰**（跟另外三颗同款）⇒ 无会话时用「工具」那一项。
- **护栏**：单测 **13 条**（`portmaps` 9 ＋ `portmapui` 1 ＋ `connmgr` 2 ＋
  `topbar/newmenu` 各 1）＋ 新 GUI 冒烟 `examples/portmap_smoke.rs`
  （7 组，已进 CI）＋ **反向验证三条**（①「没有会话」的提示被改掉 ⇒ 红在
  「提示应当说清先连一台服务器」；②「追加」改成「覆盖」⇒ 红在「原有一条
  不能没」；③段名写错 ⇒ 红在「段名不对」）。
- ✅ **已发版：v0.9.20**（2026-12-16 21:30）—— 阶段 237 的全部内容随
  **v0.9.20** 发出（用户拍板走**补丁号** v0.9.20，**不走**「新功能走
  v0.10.0」的惯例）⇒ 版本**三处一致**：`Cargo.toml` ＋ `debian/changelog`
  顶条 ＋ tag `v0.9.20`；发布说明 `docs/发布说明/v0.9.20.md`。

## 阶段 238：端口映射清单加「状态」列 ＋「停用」（2026-12-16 记）

用户 2026-12-16 21:48（带截图）：「**不能显示是否已经启用，也没法停用**」
⇒ 阶段 237 的清单窗口只有「现在启用 / 保存到连接配置 / 新建 / 修改 / 删除」
⇒ **看不出这条在会话里开着没有**，也**没法把它关掉**。

- **状态列**（列表多一格）：显示这条在**选中的会话**里的状态 ——
  `未启用` / `已启用` / `已启用（未在运行）` / `已停用` / `启动失败`。
  ⚠️ **按语义匹配，不按字符串比**（新增 `forward::same_rule`）：会话里的规则
  可能来自连接配置（手写成 `L:8080:db:80`，**监听地址省略**）⇒ 跟清单里的
  `L:127.0.0.1:8080:db.internal:80` 比字符串会判成两条 ⇒ 用户看到「未启用」，
  其实那条早就在跑 ⇒ 改成比**解析后的有效字段**（空监听地址按 127.0.0.1 算、
  主机名大小写不敏感）。
  ⚠️ **状态是「选中的会话」的**：下拉里换会话 ⇒ 状态跟着换。
- **「停用」按钮**（按钮条多一颗）：发
  `WorkerCmd::ForwardSetEnabled{key, enabled:false}` ⇒ **规则留在会话里**
  （可以再启用），与转发管理窗口那套语义一致。
  ⚠️ 用**会话自己那个 key**（不一定跟清单里的串同形）。
  ⚠️ 从连接配置带过来的规则，**重新连接后还会自动带上**（tooltip 里写明）。
- **「现在启用」分三种情形**（原来只有一种）：会话里**没有**这条 ⇒
  `ForwardAdd`；**有但被停用** ⇒ `ForwardSetEnabled{true}`（直接 Add 会撞
  「该转发已存在」）；**已经开着** ⇒ 提示「这条已经启用了（要停用请点
  「停用」）」，**不再发命令**。
- **刷新时机**：会话下拉切换 ⇒ 重算；会话那边启停转发
  （`PanelEvent::Forwards`）⇒ 清单窗口跟着刷（`portmapui::refresh_if_open`）。
  ⚠️ 刷新会重建下拉 ⇒ 下拉的 changed 又会调刷新 ⇒ **防重入守卫**
  （`Reentry`）。
- ⚠️ **顺带修一个阶段 237 留下的 bug**：`PortMapUi.sessions` 原来是裸
  `Cell<usize>`（**值类型**）⇒ 刷新那边克隆的是**副本** ⇒ 改的是副本 ⇒
  冒烟里的会话数永远停在 0 ⇒ 改成 `Rc<Cell<usize>>`；并且**先登记再刷新**
  （登记晚了，第一次刷新的会话数就丢了）。
- **冒烟**：新增「假会话」机制（`tabs::push_fake_session`，**只给冒烟用**）
  ⇒ 不用连真服务器也能验「状态列显示已启用」＋「停用真的发出
  `ForwardSetEnabled(false)`」＋「对已启用的那条点『现在启用』会说明白」。
- **验证**：`cargo test --lib` **1218 绿 ＋ 1 条既有失败**
  （`term::tests::spawn_…`，src/term.rs 未碰）＋ `cargo check --examples` 0 错
  ＋ 冒烟 `portmap_smoke`（**12 步全绿**）＋ `topbar_actions` / `newmenu` /
  `conn_fwd` / `fwdpage` / `proxy_ui` / `dbmgr_ui` 全绿
  ＋ **单测新增 4 条**（`same_rule` / `state_of` 分五态 /
  `state_of` 按语义匹配 / `disable_precheck`）。
- ✅ **已发版：v0.9.21**（2026-12-16 23:06，用户拍板走**补丁号**）⇒ 版本
  **三处一致**（`Cargo.toml` / `debian/changelog` 顶条 / tag `v0.9.21`）
  ＋ 发布说明 `docs/发布说明/v0.9.21.md`。

### 阶段 242：端口映射清单的启停（按钮 / 双击 / 右键菜单 ＋ 状态颜色）

用户 2026-12-17：「这个界面，按钮『现在启用』改成『启用』，也不需要是蓝色的。可以通过
双击或者右键菜单来启用或禁用。启用停用最好带有颜色的状态显示。」

- **按钮**：「现在启用」⇒「**启用**」，并**去掉 `suggested-action`**（那才是主题里的
  蓝色强调按钮）⇒ 颜色**留给状态列说话**。
- **一份代码、三个入口**：启停逻辑从按钮回调里抽成 `do_enable` / `do_disable` /
  `do_toggle` ⇒ ① 按钮条 ② **双击**那一行（GTK4 的 `row-activated` ＝ **双击**
  才发）③ **右键**那一行 ⇒ 弹层菜单（**只给现在能做**的那个动作）**共用同一份**
  ⇒ 行为不会分叉。
- ⚠️ **右键弹层挂「窗口」，不挂「列表」**：端口映射清单**每次刷新都会清空子控件**
  ⇒ 挂在列表上的 popover 会被当成子控件去清 ⇒ GTK 报 *"Tried to remove non-child"*
  **而且清不掉** ⇒ 清空循环**转不出来**（**界面直接卡死**）⇒ 挂窗口上 ＋ 定位时把
  **列表坐标换算成窗口坐标**（`translate_coordinates`）。
- **状态颜色**：`MapState::css_class()`（纯函数 ＋ 单测）＋ 主题里的
  `.pp-state-ok`（绿=在跑）/ `.pp-state-warn`（黄=在但没跑）/ `.pp-state-off`
  （已停用）/ `.pp-error`（红=启动失败）；「未启用」是次要色（**正常状态，不是告警**）。
- ⚠️⚠️ **GTK 里 CSS 选择器要写两个类**：`label.pp-map-status.pp-state-ok`
  ⇒ 只写一个类（`label.pp-state-ok`）**压不过**主题自带的
  `listbox > row:selected label { color: @pp_fg; }` ⇒ 状态列**一直是普通色**
  （看着像没上色）。⇒ 标签上**同时挂两个类**（`pp-map-status` ＋ `pp-state-*`）。
  ⇒ **护栏**：冒烟**不只断言类**，**还断言渲染出来的颜色**（`status_colors()` 量
  样式上下文算出来的前景色）⇒ 「类在、颜色没出来」的**假绿**被堵住。
- **验证**：`cargo test --lib` **1225 绿 0 红**（新增 1 条）＋ 冒烟
  `examples/portmap_smoke.rs` 扩到 **16 步全绿**（含**另外三态的颜色**）
  ＋ **反向验证 5 条**（去掉颜色 ⇒ 红；选择器只写一个类 ⇒ 红；去掉双击联动 ⇒ 红；
  去掉右键手势 ⇒ 红；按钮改回蓝色 ⇒ 红）
  ＋ **真·指针实测**（真二进制 ＋ Xdotool：双击那一行 ⇒ 提示行写出「没有打开的
  SSH 会话…」⇒ 双击真的接到了处理函数；右键那一行 ⇒ 菜单在**鼠标处**弹出）
  ＋ 实拍（浅色 / 深色两套）。
  ⚠️ **本阶段不发版、不打包、不安装**。

### 阶段 243：端口映射清单的启停改成**开关**（用户 2026-12-18）

用户 2026-12-18（带截图，红框标在「状态」那一格）：「这里最好做成开关的形状。底下的
启用停用按钮就不需要了。这里增加一个按钮，保存并启用。」

- **状态列 = 一个开关**（`gtk::Switch`）＋ **必要时的状态小字**：
  - 开关**开着 ⇔ 这条在选中会话里是「启用」的**（在跑 / 在但没跑 / 启动失败 ⇒ 开；
    已停用 / 未启用 ⇒ 关）⇒ **拨动它天然就是「启用 / 停用」两个动作**。
  - 小字**只在需要解释时才有**：黄字「未在运行」、红字「启动失败」、正文色「已停用」；
    **已启用 / 未启用不写小字**（开关自己就说清楚了 ⇒ 再写一遍是冗余，还会把
    「开着但没在跑」和「好好开着」混在一起）。
  - ⚠️ **启动失败也算「开」**：规则确实在会话里、也确实是启用着的，只是没监听成功
    ⇒ 若显示成「关」，用户拨一下会走「启用」那一路 ⇒ 撞「这条已经启用了」⇒
    **拨了没反应**（**静默失败比显示错更糟**）。
- **按钮条上的「启用」「停用」撤掉** ⇒ 启停改由**开关** / 双击 / 右键菜单承担。
- **一份代码、三个入口**（阶段 242 的口径不变）：`enable_entry` / `disable_entry`
  是**唯一一份实现**；⚠️ **按「条目」而不是按「选中行」**（开关是**一行一个** ⇒ 拨的是
  **那一行**那条 ⇒ 用户可能压根没选中行，或者选中的是另一行）。
- ⚠️⚠️ **GTK4 的 `GtkSwitch` 两个坑**（对着 `gtk/gtkswitch.c` 源码核实过）：
  1. **`set_active()` 也会发 `state-set`**（不只是用户拨动）⇒ 建行必须**先设初值、
     后接 handler**，否则「建行」会被当成一次用户拨动 ⇒ 刚建好就发命令。
  2. **`set_active()` 不会因为 handler 返回 TRUE 就回退**（GTK4 里那个 `handled`
     没人用）⇒ 动作失败要**自己拨回去**，且**要用标志位挡住递归**（回拨那次
     `set_active` 也会发 `state-set`）。
  ⇒ 失败 ⇒ `set_active(!want)` ＋ 返回 `Stop`（不让默认处理器把 `state` 设回去）。
- ⚠️ **handler 里不许 `refresh()`**：刷新会**重建整张列表** ⇒ 正在发信号的开关当场被
  销毁 ⇒ 信号返回后 GTK 还要用这个 widget ⇒ 悬空引用。⇒ 改由会话回报
  `PanelEvent::Forwards` ⇒ `refresh_if_open()` 刷新。
- **「保存并启用」**：编辑对话框多一颗按钮（`ResponseType::Other(1)`）⇒ 存盘 **并**
  立刻在选中会话里起这条转发。⚠️ **保存成功 ≠ 启用成功**：没会话 / 没连上 ⇒
  **保存照样算成功**（用户的编辑成果不能丢）⇒ 但**要说清楚**为什么没起起来。
- **新探针**（冒烟用）：`row_switches()` / `row_switch_states()` / `row_status_hints()`。
- **验证**：`cargo test --lib` **1227 绿 0 红**（新增 2 条：`is_on` / `hint`）＋ 冒烟
  `examples/portmap_smoke.rs` 扩到 **17 步全绿**（新增：按钮条没有启用/停用、拨开关
  没会话 ⇒ 回拨、拨开关两个方向、「保存并启用」有/无会话两条）＋ **反向验证 5 条**
  ＋ 实拍（浅色：开关开=蓝 / 关=灰；黄字「未在运行」；红字「启动失败」；正文色「已停用」）。
  ⚠️ **本阶段不发版、不打包、不安装**。

- ✅ **已发版：v0.9.23**（2026-12-17 23:40）—— 阶段 240/241/242 的全部内容随
  v0.9.23 发出（**补丁号**：三条都是体验优化 / 修复，不走「新功能走 v0.10.0」）。
  ⚠️⚠️ **第一次推 tag 挂了**：只改了 `Cargo.toml`、**忘了同步 `Cargo.lock`** ⇒
  CI 三条构建腿全挂（`--locked` ⇒ 不许改 lock）⇒ **Release 没产出**。
  ⇒ 修法：`cargo fetch` 同步 lock（一行）＋ **`tools/check_version.py` 加查
  `Cargo.lock`**（版本号从三处变**四处**）＋ AGENTS.md 发版清单改成「四处一起改」。
  ⇒ 确认远端**没有**该 Release（`release not found`）⇒ **删远程 tag 重推** ⇒
  **GitHub Release 已产出**（**8 个资产**：两个 deb ＋ 四个 tar.gz ＋ Windows
  安装包 ＋ `SHA256SUMS`）。
  ⇒ ⚠️ **2026-12-18：用户指示「覆盖当前版本」** ⇒ **把 tag `v0.9.23` 挪到新提交
  `070f81a`（阶段 243 进来）＋ 重跑工作流** ⇒ **同名资产原地覆盖**（版本号与
  下载地址不变，**文件内容变了**）⇒ 发布说明的「下载」段**明说**（已下载过的要
  重新下载、重新对照 `SHA256SUMS` 校验）。
  ⇒ 💡 **覆盖同名资产不用手删 Release**：`release.yml` 的 publish job 本来就
  写好了 —— Release **已存在就复用它的 id**（并顺手 PATCH 一次正文 ⇒ 发布说明
  改了也能刷新）＋ 上传资产时**同名先删掉**（不然 GitHub 报 422）⇒
  「删远程 tag → 重推」即可。
  ⇒ 💡 **发布说明的改动要在打 tag 之前就进 main**（工作流按 **tag 指的那个
  commit** checkout）⇒ 否则 Release 正文会是旧的。
  ⚠️ **只发版，不安装到本机**（`dpkg -i` 要用户点头）。

### 阶段 245：点「去设置」要等 3 秒才出对话框（用户 2026-12-25）

用户：「在传输队列上点『去设置』为什么需要 3 秒才能打开对话框」

- **根因（读代码 ＋ 实测复现）**：`settingsui::open(page)` ⇒
  `windows::open_or_focus` ⇒ `build_window()` **一次把六个页签全建出来**；
  其中「终端」页要算「本机哪些字体含汉字」⇒ 逐个字体族 `load_font` 再问
  「有没有『中』」⇒ **本机 526 个族 ⇒ 2.1～3.0 秒** ⇒ 明明只要「传输」页
  （**1.13 毫秒**）也得陪着等。
  - **实测逐页**：外观 1.63ms / **终端 2.353880115s（罪魁）** / 传输 1.13ms /
    安全 0.59ms / 快捷键 0.62ms / 高级 2.72ms ⇒ 全部页 **2.362615412s**。
  - **再往下量**：`list_families` 7ms；`is_monospace` 全量 17µs；
    **`load_font` 全量 526 个「不同」族 = 1.7～3.0s**（同族重复 526 次只要
    3.6ms ⇒ 开销全在「逐个加载不同字体文件」）；`has_char`（已加载）0.7ms；
    ⚠️ **pango 自己不缓存**（同进程第二遍仍 2.3s）。
  - **走不通的路（都实测排除）**：子线程另建 Pango 上下文 ⇒ 列不出字体族；
    字体映射裸指针进线程 ⇒ 编不过；pango-sys 没有 `pango_font_map_get_default`；
    GTK4 没有 `gtk_notebook_set_child_page`（⇒「懒建页」只能 remove/insert）。
- **修法**：
  1. **别在关键路径上做**：汉字字体名单**改成异步补**（建页时只放「（系统默认）」，
     后台扫完再填进下拉框；当前选中的字体在名单补齐后定位回去，用户自己改过就不动）。
     ⚠️ 扫描用**空闲回调**而不是定时器：定时器优先级比 GTK 的重绘**高** ⇒ 会把
     **首帧**饿死（实测首帧被拖到 2.5 秒 ⇒ 用户看着还是"点了没反应"）。
  2. **扫法变快**：有 fontconfig ⇒ `fc-list ':charset=4e00' family`（**25 毫秒**）
     ∩ Pango 家族名单（**68 个**）；没有（Windows）⇒ Pango 逐族 `has_char` **分片**做。
  3. **结果进程内缓存**（Pango 不缓存 ⇒ 自己缓存）。
  4. **通用别名**（Sans/Serif/Monospace）不是具体字体 ⇒ 不进名单。
- **顺带修一个真 bug**：`FontDescription::from_string("{name} 12")` 对**带空格的字体名**
  解析错（"Arial Rounded MT Bold" → "Arial Rounded MT"）⇒ 问的是别的字体 ⇒ 名单里
  混进 24 个西文字体、漏掉 `DengXian`/`FangSong` ⇒ 改成显式 `set_family`。
- **实测**：打开首选项 **2.15 秒 → 84 毫秒**（第一帧 ≈ 265ms）；强制走 Pango 兜底
  （`PUTTYPLUS_NO_FONTCONFIG=1`）打开 84ms、第一帧 ≈ 222ms、名单同样 68 个。
- **验证**：`cargo test --lib` **1252 绿 0 红**（＋3）＋ `cargo check --examples` 0 错
  ＋ 冒烟 `settingsui_smoke` **＋5 条断言**全绿（打开 < 1 秒 / 第一帧 < 1 秒 /
  名单扫出来 / 没有通用别名 / 下拉框真填上）＋ **反向验证**（同步扫描塞回去 ⇒
  当场红 3 条）＋ `settings_live_smoke` / `queue_group_smoke` 全绿。
  ⇒ **顺手修掉一条既有失败**：`settings_live_smoke` 的「字体名改完立刻生效」断言
  写死 `"monospace"` ⇒ 阶段 233 随包字体（Noto Sans Mono）在位时必红 ⇒ 改成取
  当前默认值来比（该冒烟与 termview/settings 本轮一行未改 ⇒ 既有失败）。
- **视觉项复核（阶段 244 遗留）**：队列冒烟重拍 ⇒「大小」列（140px）显示
  "401.5 MB / 401.5 MB" **完整无省略号** ＋ 摘要胶囊行左边距 8px 到位。
- ⚠️ **未验证**：Windows 的 Pango 兜底路径（本机只能用 `PUTTYPLUS_NO_FONTCONFIG=1`
  模拟）⇒ 待真机复验。
- ⚠️ **本阶段不发版、不打包、不安装**。

- ✅ **已发版：v0.9.24**（2026-12-26）—— 阶段 244（大文件下载 Timeout 根治
  ＋ 传输并发动态化 ＋ 队列窗口瘦身）＋ 阶段 245（点「去设置」3 秒 → 80 毫秒）
  两批一起发（两批都是修复 / 优化 ⇒ 走**补丁号**，不动 v0.10.0）。
  ⇒ 提交 `cf78d61`（21 个文件）＋ `a17d1f0`（版本号四处 ＋
  `docs/发布说明/v0.9.24.md`）⇒ 本地闸门全过（1252 绿 / examples 0 错 /
  CLI 契约 73/0 / 版本号一致 / 磁盘 17G）⇒ push main ＋ annotated tag `v0.9.24`
  ⇒ release.yml 出 Release（run 51880797666：构建 amd64 / arm64 / Windows 版）。
  ⚠️ **只发版，不安装到本机**（`dpkg -i` 要用户点头）。
  ⚠️ `notebook.py` / `KIMI.md` / `CLAUDE.md` / `.session-trail/` **没进仓库**
  （仓库里 `AGENTS.md` 才是正牌的项目规矩文件）。
- ⚠️⚠️ **顺带修掉 CI 的一个真 bug（2026-12-26 当天就撞上）**：`ci.yml` 那段
  「失败时把错误做成注解」的脚本用了 **bash 专属写法** `${body//'%'/'%25'}`
  ⇒ 而**容器里的默认 shell 是 dash** ⇒ 编译一失败就报 "Bad substitution"
  ⇒ **注解整段挂掉**，网页上又只剩一句 "exit code 2"（2026-11-30 当初想根治的
  那个毛病，**绕了一圈又回来了**）⇒ 一律用 **POSIX 写法**（sed / tr）。
  ⇒ 教训：**容器 job 里的脚本不许假设 bash**（本机 `sh` 与 `bash` 各验一遍）。

### 阶段 246：传输队列画成**树** ＋ 文件夹进度按**完成的文件数**算（用户 2026-12-30）

- **用户要求**：① 下载**文件夹**的进度按**完成的文件数**来算；② 传输队列
  **显示每个文件的进度**，可以做成**树形**，点击文件夹显示每个文件的进度。
- **旧行为（为什么是缺陷）**：递归传输**只上报「当前这个文件」的字节数**
  ⇒ 文件夹的进度条**每换一个文件就归零**（目录里文件大小差很多 ⇒ 百分比乱跳）；
  队列是**平铺列表** ⇒ 一个文件夹的几十个文件挤成一列 ⇒ 看不出卡在哪个文件。
- **后端**：递归传输改成「**先出计划**（`scan_remote_plan` / `scan_local_plan`
  扫一遍整棵树 ⇒ `TransferPlan`）＋ **逐个传**」；新增**文件级事件**通道
  `FileEvent`（Plan / Start / Bytes / Done / Failed / Skipped）
  ⇒ ⚠️ **老字节通道保留**（单文件那一路 ＋ 镜像 ＋ 跨服务器都走它）⇒ 两边并存。
  ⚠️ **软链**：目录列表里的软链是「软链自己」⇒ 扫描时对它 stat（**跟随**）
  才知道它后面是不是个目录 ⇒ 不然会把「指向目录的软链」当文件下载。
- **界面**：队列模型 `GtkListStore` → **`GtkTreeStore`** ⇒ 目录项下面挂着
  **每个文件一行**（各有各的进度 ＋ 大小 ＋ 状态）⇒ 文件夹那一行的进度 =
  **完成的文件数 / 总文件数**，「大小」列写「3/12 个文件」；文件面板那一行
  也写「3/12」。
  ⚠️ **树 ＋ 筛选**：`GtkTreeModelFilter` 的可见性回调里**显式判父行**
  ⇒ 父行不可见 ⇒ **子行也不挂**（否则筛「失败」时冒出孤零零的子行）。
  ⚠️ **性能**：子行**只在值变了时才重写**（`FileRow` 记上次的 done/state）
  ⇒ 几千文件的目录也不会每 60ms 白刷模型（阶段 244 踩过的那个坑）。
- **交互**：文件夹行**自动展开一次**（点完「下载文件夹」就看得见每个文件）
  ⇒ 只展开一次（用户手动折起来后不再弹开）；**双击文件夹行**也能展开/收起。
- **护栏**：单测 **+9**（`cargo test --lib` **1261 绿 0 红**）
  ＋ `examples/queue_tree_smoke.rs`（**进 CI 名单**，12 条断言）
  ＋ `examples/dir_xfer_smoke.rs`（**对着真 sshd**：目录上传/下载各一遍
  ⇒ 计划清单对 ⇒ 每个文件都有开始/完成事件 ⇒ 本地文件**内容 SHA-1 一致**）。
- ✅ **已发版：v0.9.25**（2026-12-31）—— 阶段 246（传输队列画成树 ＋ 每个文件
  各有进度 ＋ 文件夹进度按**完成的文件数**算）⇒ 提交 `a11c1f7`（阶段 246）
  ＋ `b36270b`（版本号四处 ＋ `docs/发布说明/v0.9.25.md`）⇒ 本地闸门全过
  （1261 绿 / examples 0 错 / CLI 契约 73/0 / 版本号一致）⇒ tag `v0.9.25`
  ⇒ **GitHub Release 已发布**（deb ×2 ＋ tar.gz ×4 ＋ Windows 安装包 ＋ SHA256SUMS
  齐全；deb 的依赖是 `libc6 (>= 2.34)` ⇒ **没有** 2.39 那个坑）。
- ⚠️⚠️ **这轮发版连红三次，根因有两个（都已在仓库里修掉）**：
  ① **zig 拉不到 codeberg 上的 `aro`** ⇒ runner **连不上 codeberg**
     （`translate_c` 走 `deps.files.ghostty.org` 是通的 ⇒ 只有 `aro` 挂在 codeberg）
     ⇒ 修法：把**已算好哈希**的依赖包**随仓库带**（`vendor/zig/`）＋ 三个 workflow
     都加一步「把随包的 zig 依赖放进缓存」⇒ zig 直接命中缓存、**全程不联网**
     （本地用「依赖 URL 指向不可达域名」验过：照样构建成功 ⇒ 确实没走网络）。
  ② **Windows 腿红**：`backend::sftp::tests::相对路径拼成本地路径` 硬编码了
     **正斜杠** ⇒ Windows 上 `Path::push` 拼出的是**反斜杠** ⇒ **函数是对的、
     测试是错的**（Linux 侧 1261 条全绿 ⇒ 本地闸门看不出这个坑）⇒ 期望值改成跟
     `Path::join` 比 ⇒ 跨平台一致（`b57fe8e`）。
  ⇒ 最终结果（run 52978654970 / 52978620716 / 52978620652）：**CI（amd64 ＋ arm64）
  ／CI · Windows／Release 三条腿全绿**。

- ✅ **已发版：v0.9.26**（2027-01-01）—— **修：关掉连接标签/窗口后程序整体崩溃**
  （用户运行 v0.9.25 deb 实机复现 ⇒ 用「终端启动 + `ulimit -c` +
  `RUST_BACKTRACE=1`」抓到 core 与日志，panic 在 `src/panel/mod.rs:1517`
  `submit_list_full` 的 `st.tx.unwrap()`）。根因 = `panel::shutdown()` 摘掉
  `tx` 之后，worker 后台任务仍持有的 `ui_tx` 把在途 `PanelEvent` 送进无
  `dead` 门的 `handle_event` ⇒ `panic=abort` 杀死程序。修法：`handle_event`
  入口加 `dead` 门 ＋ 消除 `panel/mod.rs` 全部 6 处无保护 `tx.unwrap()`
  ＋ notify / DnD / 冲突弹窗 / `relayui` 迟到回调防护。护栏 =
  `examples/shutdown_callbacks_smoke.rs`（**进 CI**，按触发条件复现，
  负面对照旧代码必红在 1517）⇒ 本地闸门全过（1261 绿 / examples 0 错 /
  CLI 契约 / 版本号一致）⇒ tag `v0.9.26` ⇒ **GitHub Release**。


<!-- session-trail:project-memory begin -->
## 项目记忆（session-trail 维护）

以下文件是本项目的权威记忆，任务开始时请先阅读，状态变化时同步更新：

- 项目状态：`.session-trail/PROJECT.md`
- 已有决定：`.session-trail/DECISIONS.md`
- 任务清单：`.session-trail/TASKS.md`
- 各 Agent 在本项目的记忆与历史位置索引：`.session-trail/agent-index.md`（换了 agent 也要先看：它只知道自己那点原生记忆）
<!-- session-trail:project-memory end -->



