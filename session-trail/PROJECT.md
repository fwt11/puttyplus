# 项目状态

- 初始化：2026-12-02 13:52 UTC（由 minimax-code mvs_0f797d4d 的交接创建）
- 来源会话简报见交接线程附件

## 当前状态

- 项目：**PuTTYPlus**（Rust + GTK4 的 SSH 终端 / SFTP 客户端），
  crate 在仓库根，GitHub 上直接发布（`git push` 即发布）。
- 版本：**v0.9.12 已发布**（阶段 219）⇒ 下一个补丁版是 **v0.9.13**。
  ⚠️ deb 包名与版本来自 `debian/changelog`，**不是** `Cargo.toml`（v0.2.0 翻过车）。
- 日常命令（AGENTS.md 第 25 行起）：`cargo test --lib` ＋ `cargo check --examples`
  ＋ `bash tools/disk_hygiene_check.sh`；⚠️ **不许写裸 `cargo test`**。
- ✅ **Zig 0.17.1 已装**（2026-12-03，`mise install zig@0.17.1`，在
  `~/.local/share/mise/installs/zig/0.17.1/zig`）⇒ 默认特性（ghostty）能构建。
  ⚠️ 它的构建脚本认 `ZIG` 环境变量 ⇒ 每次手动构建先
  `export ZIG="$HOME/.local/share/mise/installs/zig/0.17.1/zig"`。
  ⇒ 本机单测口径 = **1126 条**（含 ghostty，与 CI 一致；阶段 219 ＋13）。
- 台账三件套（都在库里）：`AGENTS.md` ＋ `RESUME.md` ＋ `docs/功能说明-内部.md`
  ⇒ **每个阶段都要同步这三处**。
- 最近完成：**阶段 219**（2026-12-08）——**代理独立成「代理清单」**：全局一份
  代理清单（名字 ＋ 类型/主机/端口/账号/密码），连接条目只存**一把键**
  `proxy=名字` ⇒ 代理改一次，所有引用它的连接一起变（阶段 218 的「每条连接
  一份」已取代）。新增 `src/proxies.rs`（清单存储层 ＋ 幂等迁移 ＋ 变更钩子）
  与 `src/proxyui.rs`（代理管理器窗口）；连接编辑器「**常规**」页的代理栏从
  **五个控件**换成**下拉 ＋ 「管理代理…」按钮**；「工具」菜单加「代理…」。
- 再往前：**阶段 218**（2026-12-08）——**代理功能**：每条连接可配一个代理
  （SOCKS5 / SOCKS4 / HTTP CONNECT），进程内链路与外部 ssh 两条路**共用同一份
  设置**；握手**自己实现**（不用 OpenSSH 的 ProxyCommand ⇒ 用户不用装
  proxychains 之类的东西）；代理密码**不进命令行**（走环境变量）；连接中枢的
  复用键**加代理维度**（不同代理 ⇒ 不同物理链路 ⇒ 不共用连接）。
- 再往前：**阶段 217**（2026-12-08）——Windows 两件事：① 改成 **GUI
  子系统** ⇒ 启动**不再弹黑色命令行窗口**（代价：CLI 模式要把 stdout
  接回父进程的控制台 ⇒ 新增 platform::console）；② 终端字体**分两档**：
  **西文一套**（Windows 默认 Consolas/Cascadia）+ **汉字一套**（Windows
  默认微软雅黑）⇒ 选别的西文字体**也不会丢汉字**。⚠️ 关键：**Pango 的
  Win32 后端只认字体族列表的第一个族** ⇒ 汉字必须由**渲染层单独**用
  回退字体画。⇒ 新增 examples/ghostty_cjk_font_smoke.rs（像素级，已登记
  进 CI）。
- 再往前：**阶段 216**（2026-12-03）——「削字」的**真根因**是
  **fontconfig 的 hinting 把中文细横画（1px 粗）舍成了 0**（**不是**布局挤压；
  阶段 215 的「最小高度不够」结论已被推翻）⇒ 新增 src/fontfix.rs：
  **只给含中日韩字形的字体关掉 hinting**（进程级，不动用户系统配置）
  ⇒ 已在**真实运行中的程序**上验证（截图逐行量墨迹：左栏「全」的底横回来了）。
- ⚠️ **阶段 215 的 min-height: 1.9em 保留**（只是防挤压的安全余量），
  **别再拿它当「削字已解决」的证据**。

## 下一步

- 阶段 219 **已发版 v0.9.12**（补丁号）⇒ **GitHub Release 已产出**（run 48082662812
  四个作业全绿；6 个资产齐全：两个 deb / 两个 tar.gz / Windows 安装包 / SHA256SUMS）。
  ⚠️ 为此**重打了两次 tag**：中间发现两个 UI bug（详见 TASKS.md）⇒ 修好后
  删 tag 重推（旧的 run 会被自动 cancel）。
- 阶段 218 **已发版 v0.9.11**（补丁号）⇒ GitHub Release 已产出（6 个资产齐全）。
- 阶段 217 待办：**在真机 Windows 上复验**两件事（黑窗口真的没了？选
  FiraCode 时汉字还在？）。
- 阶段 218 遗留 ①：**release 产物里搜不到版本串**（`release/puttyplus` 里
  没有 `0.9.11` 那几个字节，debug 产物里有 `0.9.10`）⇒ 「关于」框在 release
  构建里可能显示未替换的占位符 ⇒ **预存问题**（12 月 1 日的 puttyplus.old
  同样没有）⇒ 另开阶段定位（要复现 strip/lto/opt-level=s 那套 release 配置）。
- 阶段 218 遗留 ②：**plink 那条路没接代理**（plink 的 -proxycmd 走 cmd.exe 的
  引号规则，与本程序的 POSIX 引号不通用 ⇒ 宁可不接；Windows 默认走进程内
  SSH ⇒ 代理照样生效）。
- 阶段 220 候选：把「真实环境看像素」这套取证**推广到其它界面**（不只是中文
  细笔画）—— 例如「字距」「基线」「行盒」都能用同一套逐行墨迹剖面量出来；
  另外 tools/cjk_stroke_check.sh 目前要人肉跑，可以考虑挂进 CI 的
  「真实字体」那条腿（容器里装思源黑体 + 关 hinting 再跑一遍）。
- 阶段 219 遗留：代理密码**仍明文**存本机 connections.ini（有意取舍，没接凭据库）；
  代理清单**不能按连接临时换**（没有「临时改一下再还原」）。
