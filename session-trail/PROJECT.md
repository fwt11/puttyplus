# 项目状态

- 初始化：2026-12-02 13:52 UTC（由 minimax-code mvs_0f797d4d 的交接创建）
- 来源会话简报见交接线程附件

## 当前状态

- 项目：**PuTTYPlus**（Rust + GTK4 的 SSH 终端 / SFTP 客户端），
  crate 在仓库根，GitHub 上直接发布（`git push` 即发布）。
- 版本：**v0.9.8 已发布** ⇒ 下一个补丁版是 **v0.9.9**（功能走 v0.10.0）。
  ⚠️ deb 包名与版本来自 `debian/changelog`，**不是** `Cargo.toml`（v0.2.0 翻过车）。
- 日常命令（AGENTS.md 第 25 行起）：`cargo test --lib` ＋ `cargo check --examples`
  ＋ `bash tools/disk_hygiene_check.sh`；⚠️ **不许写裸 `cargo test`**
  （会编全部 example，磁盘会爆）。
- ✅ **Zig 0.17.1 已装**（2026-12-03，`mise install zig@0.17.1`，装在
  `~/.local/share/mise/installs/zig/0.17.1/zig`）⇒ **默认特性（ghostty）
  能正常构建**了。⚠️ 它的构建脚本认 `ZIG` 环境变量或 PATH ⇒ 每次手动构建
  要先 `export ZIG="$HOME/.local/share/mise/installs/zig/0.17.1/zig"`
  （mise 说「installed but not activated」⇒ 没进任何 config，shim 也没有）。
  ⇒ 本机单测口径 = **1084 条**（全量，与 CI 一致）。
- 台账三件套（都在库里）：`AGENTS.md`（按阶段的坑）＋ `RESUME.md`（按阶段的进展）
  ＋ `docs/功能说明-内部.md`（对外说明）。**每个阶段都要同步这三处**。
- 最近完成：**阶段 215**（2026-12-03）——「削字」在三档密度 × 三档字号下都守住。

## 下一步

- 若用户仍反馈「文字被从高度方向截断」：**先要一张当前版本的截图**
  （阶段 215 已把容器页全树扫成零削字 ⇒ 若还有，多半在**主窗口顶栏 / 连接侧栏 /
  弹窗**这些还没扫的面**上 ⇒ 需要扩 `text_clip_smoke` 的覆盖面）。
- 阶段 216 候选：把 `text_clip_smoke` 的扫描面从**容器页**扩到**整个主窗口**
  （顶栏 ＋ 连接侧栏 ＋ 文件面板），把「削字」守门做成全应用级。
