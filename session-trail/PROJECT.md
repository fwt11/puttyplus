# 项目状态

- 初始化：2026-12-02 13:52 UTC（由 minimax-code mvs_0f797d4d 的交接创建）
- 来源会话简报见交接线程附件

## 当前状态

- 项目：**PuTTYPlus**（Rust + GTK4 的 SSH 终端 / SFTP 客户端），
  crate 在仓库根，GitHub 上直接发布（`git push` 即发布）。
- 版本：**v0.9.8 已发布** ⇒ 下一个补丁版是 **v0.9.9**（功能走 v0.10.0）。
  ⚠️ deb 包名与版本来自 `debian/changelog`，**不是** `Cargo.toml`（v0.2.0 翻过车）。
- 日常命令（AGENTS.md 第 25 行起）：`cargo test --lib` ＋ `cargo check --examples`
  ＋ `bash tools/disk_hygiene_check.sh`；⚠️ **不许写裸 `cargo test`**。
- ✅ **Zig 0.17.1 已装**（2026-12-03，`mise install zig@0.17.1`，在
  `~/.local/share/mise/installs/zig/0.17.1/zig`）⇒ 默认特性（ghostty）能构建。
  ⚠️ 它的构建脚本认 `ZIG` 环境变量 ⇒ 每次手动构建先
  `export ZIG="$HOME/.local/share/mise/installs/zig/0.17.1/zig"`。
  ⇒ 本机单测口径 = **1085 条**（含 ghostty，与 CI 一致）。
- 台账三件套（都在库里）：`AGENTS.md` ＋ `RESUME.md` ＋ `docs/功能说明-内部.md`
  ⇒ **每个阶段都要同步这三处**。
- 最近完成：**阶段 215**（2026-12-03）——「削字」的真根因是
  **按钮里标签的 CSS 最小高度（1.6em）小于中文字体的行盒（≈1.65em）**
  ⇒ 已在**真实运行中的程序**上验证修复（截图逐行量墨迹：底横回来了）。

## 下一步

- 用户那个窗口是 21:39 启动的**旧进程** ⇒ 需要**重启**才能吃到修复；
  （或直接用已经开着的新窗口）。
- 阶段 216 候选：把「真实程序截图逐行量墨迹」这套取证做成**可复用的脚本**，
  以后凡是「用户说哪里看着不对」，先截图取证再改代码（阶段 215 靠它才定位到根因）。
