# 项目状态

- 初始化：2026-12-02 13:52 UTC（由 minimax-code mvs_0f797d4d 的交接创建）
- 来源会话简报见交接线程附件

## 当前状态

- 项目：**PuTTYPlus**（Rust + GTK4 的 SSH 终端 / SFTP 客户端），
  crate 在仓库根，GitHub 上直接发布（`git push` 即发布）。
- 版本：**v0.9.9 已发布**（阶段 216）⇒ 下一个补丁版是 **v0.10.0**（功能走 v0.10.0）。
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
- 最近完成：**阶段 217**（2026-12-08）——Windows 两件事：① 改成 **GUI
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

- 阶段 217 **正在发版 v0.9.10**（用户拍板用补丁号）：⚠️ **第一次推 tag 时
  Release 没发出来** —— 矩阵里 **arm64「打包 deb」挂了**（amd64/Windows 都绿）
  ⇒ 已给该步骤加**重试 2 次 + 失败日志 artifact**，并**删远程 tag 重推**
  ⇒ 工作流重跑中。⇒ 用户**装新包**即可吃到「不弹黑窗口 + 汉字不丢」。
  ⇒ 版本号三处已校验一致（python3 tools/check_version.py v0.9.10）。
- 阶段 217 待办：**在真机 Windows 上复验**两件事（黑窗口真的没了？选
  FiraCode 时汉字还在？）。
- 阶段 218 候选：把「真实环境看像素」这套取证**推广到其它界面**（不只是中文
  细笔画）—— 例如「字距」「基线」「行盒」都能用同一套逐行墨迹剖面量出来；
  另外 tools/cjk_stroke_check.sh 目前要人肉跑，可以考虑挂进 CI 的
  「真实字体」那条腿（容器里装思源黑体 + 关 hinting 再跑一遍）。
