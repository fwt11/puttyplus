# 待办

<!-- 语法：- [ ] 待办 / - [x] 已完成 / - [!] 受阻: 原因 -->

- [x] 阅读交接简报与全量记录，确认任务现状
- [x] 阶段 215：把「削字」的断言覆盖扩到**三档密度 × 三档界面字号**
      （新增 `docker_nav_clip_smoke` ＋ `text_clip_smoke`，并登记进 CI 名单）
- [x] 阶段 215：**定位并修掉「削字」的真根因** —— ⚠️ **结论已被阶段 216 推翻**
      （1.9em 的 min-height 只是防挤压的安全余量，修不了细笔画被抹掉）
- [x] 阶段 216：**定位真根因** = fontconfig 的 **hinting** 把中文细横画舍成 0
      ⇒ 新增 src/fontfix.rs（只给含中日韩字形的字体关 hinting，进程级）
- [x] 阶段 216：**真实环境的护栏** = examples/cjk_stroke_probe.rs ＋
      tools/cjk_stroke_check.py/.sh（真实屏截图 + 逐字量墨迹 + 负面对照）
- [x] 阶段 216：发版 **v0.9.9**（tag 已推）⇒ 用户重启程序即吃到修复
- [x] 阶段 216 补：**修掉只有 Windows 会红的那条单测**（别假设宿主机有系统文件）
      ⇒ 重新打 v0.9.9 的 tag ⇒ **GitHub Release 已发布**（deb/tar.gz/安装包齐全）
- [x] 阶段 217：Windows **不再弹黑色命令行窗口**（GUI 子系统 ＋ CLI 模式
      接回父进程的控制台）
- [x] 阶段 217：终端字体**分两档**（西文 + 汉字）⇒ 选别的西文字体也不丢汉字
      （新增设置项 ui/term_font_cjk ＋ 首选项「汉字字体」下拉）
- [x] 阶段 217：护栏 = examples/ghostty_cjk_font_smoke.rs（像素级，已进 CI）
      ＋ 单测（termview 字体规则 / ghostty_view 分段）
- [x] 阶段 217：**发版 v0.9.10** —— 第一次推 tag 时 **arm64 打包腿挂了**
      ⇒ 已给「打包 deb」加重试 + 失败日志 artifact，并**删远程 tag 重推**
      ⇒ **Release 已发布**（deb / tar.gz / Windows 安装包 / SHA256SUMS 齐全）
- [x] 阶段 217：把「矩阵一条腿挂 ⇒ Release 不发」的坑与修法写进 AGENTS.md
- [!] 阶段 217：**真机 Windows 复验**（黑窗口真的没了？换字体后汉字还在？）
- [ ] 阶段 219（候选）：把「真实环境看像素」推广到基线/行距等其它维度；
      并考虑在 CI 的「真实字体」那条腿上跑一遍 cjk_stroke_check.sh
- [x] 本机装 Zig 0.17.1（2026-12-03）⇒ 默认特性能构建 ⇒ 单测口径 1085 条

- [x] 阶段 218：**代理功能** —— 每条连接可配代理（SOCKS5 / SOCKS4 /
      HTTP CONNECT），进程内链路与外部 ssh 两条路都生效
- [x] 阶段 218：握手字节单测 ＋ 对着真 socket 服务器的三种端到端 ＋
      `--proxy-connect` 穿过本地 SOCKS5 服务器的冒烟
- [x] 阶段 218：代理设置落盘（connections.ini 的 proxy_* 键）＋ 连接
      编辑器「会话」页的代理设置 UI ＋ 英文译文

- [x] 阶段 218：**发版 v0.9.11** ⇒ **GitHub Release 已产出**（deb / tar.gz /
      Windows 安装包 / SHA256SUMS 齐全；四个作业全绿，一次过）
- [ ] 阶段 218 遗留 ①：**release 产物里搜不到版本串** ⇒ 「关于」框在 release
      构建里可能显示未替换的占位符 ⇒ **预存问题**（12 月 1 日的 puttyplus.old
      同样没有）⇒ 另开阶段定位（用最小 crate 复现 strip/lto/opt-level=s）
- [ ] 阶段 218 遗留 ②：**plink 那条路没接代理**（-proxycmd 的 cmd.exe 引号规则
      与本程序的 POSIX 引号不通用 ⇒ 宁可不接；Windows 默认走进程内 SSH）

- [x] 阶段 219：**代理独立成「代理清单」** —— 新增 src/proxies.rs（清单存储层 ＋
      幂等迁移 ＋ 变更钩子）＋ src/proxyui.rs（代理管理器窗口）；连接条目改成
      只存 `proxy=名字`；连接编辑器「会话」页的代理栏换成下拉 ＋ 「管理代理…」
- [x] 阶段 219：「工具」菜单加「代理…」入口 ＋ 连接编辑器里的「管理代理…」按钮
- [x] 阶段 219：老格式（阶段 218 的 proxy_* 键）**一次性幂等迁移** ⇒ 老配置不丢
- [x] 阶段 219：单测（清单落盘往返 / 转义 / 坏记录 / 改名带引用 / 删代理清引用 /
      迁移幂等 / 引用解析 / 查不到退回直连 / 写新格式清老键）⇒ 本机 1126 条全过
- [x] 阶段 219：**补上阶段 218 漏的坑** —— 11 个 example 冒烟脚本没跟上
      `conn::connect` 的 proxy 参数 / `WorkerCmd::Connect` 的 proxy 字段
      ⇒ `cargo check --examples` 是红的 ⇒ 全部补齐（`proxy: None`）
- [x] 阶段 219：自审抓到并修掉代理管理器「改名」的两个真 bug
      （改的内容没生效 ＋ 多出重复代理；新建时重名静默覆盖）⇒ 补回归测试
- [x] 阶段 219 调整：**代理栏从「会话」页挪到「常规」页**（用户 2026-12-08 要求）
      ⇒ 冒烟 sessproxy_smoke 改成钉住位置（下拉在「常规」、会话页没有）
- [x] 阶段 219：**补两条真·GUI 冒烟**（代理管理器每个按钮 ＋ 会话页代理栏）
      ⇒ 进 CI 的 GUI 冒烟名单 ⇒ 以后「点了会做事」的功能都有真·GUI 兜底
- [x] 阶段 219：**发版 v0.9.12** ⇒ **GitHub Release 已产出**（run 48082662812 四作业
      全绿；6 个资产齐全：两个 deb / 两个 tar.gz / Windows 安装包 / SHA256SUMS）
- [x] 阶段 219：**真机程序复核**（拿发布用的二进制 ＋ xdotool 真点）：
      工具→代理… → 新建… → 填主机 → 保存 ⇒ 对话框关、清单多一条、ini 写入 ✔
- [x] 阶段 220：**「编辑连接 → 管理代理…」弹出来的窗口点不动**（用户 2026-12-09
      报的）⇒ 根因 = 模态 grab ＋ 代理管理器是「非模态 ＋ 挂主窗口」的工具窗
      ⇒ 改成「从模态父窗口打开 ⇒ **自己也模态** ＋ 挂上去」
- [x] 阶段 220：代理管理器的**子窗口**（新建/修改代理、删除确认、提示）父窗口
      改成「**管理器自己**」（弱引用）
- [x] 阶段 220：新增 examples/proxy_modal_smoke.rs（xdotool **真点** ＋
      **9 条断言** ＋ **负面对照**：老代码上必红）⇒ 进 CI 的 GUI 冒烟名单
- [x] 阶段 220：CI 容器**装 xdotool**（真鼠标事件 ⇒ 才测得到 grab）
- [x] 阶段 220：**全项目排查**「从模态对话框里打开非模态窗口」⇒ 只有代理
      管理器这一处（顶栏开的那些工具窗压根点不到 ⇒ 不受影响）
- [x] 阶段 220：**发版 v0.9.13**（用户 2026-12-09 明确要求「提交，打tag」） ⇒ run 48185782457 四个作业全绿；6 个资产齐全

- [x] 阶段 221：**libvte 运行时可选（dlopen）** —— 库侧改完
      （新增 `src/termview/vteffi.rs`、重写 `platform/pty.rs` 与 `termview/vte.rs`、
      `settings::backend_usable` 改运行时探测、删 `vte4` 依赖、加 `vte` 特性）
- [x] 阶段 221：examples 迁到 `vteffi`（12 个直接用 `vte4` 的冒烟）＋
      `Cargo.toml` 里给 7 个真依赖 VTE 的加 `required-features = ["vte"]`
- [x] 阶段 221：补「没装 libvte 也能起」的冒烟（`examples/vte_optional_smoke.rs`，
      `PUTTYPLUS_NO_VTE=1` / `PUTTYPLUS_VTE_LIB=/nonexistent` 两种模拟全过）
      ＋ `cargo test --lib`（1131 绿）/ `cargo check --examples`（两种配置）全绿
- [x] 阶段 221：验证产物**不硬链接** libvte（`readelf -d` 为空）；顺手修掉
      **浮动引用**坑（`VteTerm::new` 先 `g_object_ref_sink`，见 DECISIONS）
- [x] 阶段 221：**发版 v0.9.14**（2026-12-11 已发布；deb 的 libvte 降级成
      Recommends，release 多产「无 vte」变体 tar.gz）

- [x] 阶段 222：**数据库「全局清单」存储层** —— `src/backend/dbstore.rs` 新增
      `[dbs]` / `[dbs/<名字>]`（`DbEntry` / `PwSrc` / `VaultLike` / `RealVault`、
      `global_list/get/save/remove/rename`、密码落点、一次性迁移、变更钩子、原子写 600）
      ＋ **24 条单测**（含「老写路径不丢 `[dbs]`」「凭据库读不到拒绝改名且文件不变」）
- [x] 阶段 222：管理窗口 `src/dbmgr.rs`（`ToolKind::Db`、单例、列表 ＋ 连接/新建…/
      修改…/删除、双击即连、连上自动关、会话下拉、子框挂管理器自己且模态）
- [x] 阶段 222：面板侧改接（`dbui.rs` 的 `ConnSrc` / 全局连接分支 / 口袋键 `g:`+名字；
      `dbconn.rs` 的 `GlobalDraft`；`dialogs.rs` 的 `ask_password_save`）＋ 各入口
      （顶栏 / 工具菜单 / 标签右键 / 侧栏右键 / 新建菜单 / 空态 / `main.rs` 启动迁移）
- [x] 阶段 222：i18n 补 38 条英文译文 ＋ 重生成 `src/i18n_en.rs`（2400 条）
- [x] 阶段 222：三个新 GUI 冒烟（`dbmgr_ui_smoke` 9 / `dbmgr_connect_smoke` 4 /
      `dbmgr_modal_smoke` 6）全绿 ＋ 登记进 CI ＋ 受影响老冒烟同步更新并跑通
- [x] 阶段 222：**反向验证三条**（规则 11）＋ `cargo test --lib` **1144 绿** ＋
      `cargo check --examples` 0 错 ＋ 磁盘卫生检查通过 ＋ 出 release 可执行文件
- [x] 阶段 222：**发版 v0.9.15**（用户 2026-12-11 晚拍板「发版」）—— 版本号三处
      一致（`Cargo.toml` 0.9.15 ⟷ `debian/changelog` 0.9.15-1 ⟷ tag）、
      `cli_contract_check` 73 条全过、发布说明 `docs/发布说明/v0.9.15.md` 已写好
      ⇒ **已发布**（run 48813709008 **success**；GitHub Release **8 个资产**齐全）

- [x] 阶段 223：**Linux / Windows 界面观感统一**（2026-12-13）
- [x] 阶段 223：设计（`docs/superpowers/specs/2026-12-13-cross-platform-visual-consistency-design.md`）
      ＋ 实施计划（`docs/plans/2026-12-13-cross-platform-visual-consistency.md`）
- [x] 阶段 223：**随包字体入库**（`assets/fonts/`：Noto Sans / Sans Mono /
      Sans CJK SC 六件套 ＋ OFL ＋ manifest.json ＋ README）＋
      `tools/check_assets.py`（SHA-256 闸门）＋ `tools/fetch_fonts.sh`（可重入下载）
- [x] 阶段 223：**资源定位层 `src/visual_assets.rs`**（路径判定是**纯函数**
      ⇒ Windows 的目录形态能在 Linux 上单测）＋ `src/platform/fonts.rs`
      （Windows 的 `pango_font_map_add_font_file`）
- [x] 阶段 223：Linux 侧把字体目录注入 fontconfig（`src/fontfix.rs` 的 `<dir>`）；
      逃生门 `PUTTYPLUS_CJK_HINTING=keep` **只关 hinting、不关字体目录**
- [x] 阶段 223：**固定主题写死随包字体族**（`src/theme.rs`）＋ **新装默认浅色**
      （老用户配置一字不改）＋ **终端默认字体**统一
- [x] 阶段 223：**随包图标主题**（`assets/icons/PuttyPlus/`，93 个 symbolic）
      ＋ `tools/build_icon_theme.py`（含 8 个 Adwaita 没有的**别名**）
- [x] 阶段 223：**五种打包形态**都携带 `share/puttyplus/{fonts,icons}`
      （deb / Linux 主线 tar / 无 vte tar / Windows 安装包 / 绿色包）
- [x] 阶段 223：冒烟 `examples/visual_assets_smoke`（字体真加载 ＋ 93 个图标
      真在包里 ＋ 固定主题 CSS ＋ **负面对照**）＋ 登记进 CI
- [x] 阶段 223：**反向验证三条**（规则 11）：① 字体族名写错 ⇒ 单测与冒烟都红
      ② 随包图标少一个 ⇒ 校验脚本与冒烟都红 ③ fontconfig 少注入目录 ⇒ 单测红
- [x] 阶段 223：`cargo test --lib` **1165 绿** ＋ `cargo check --examples` 0 错
      ＋ `tools/win_cross_check.sh` 零错误
- [ ] 阶段 223：**Windows 真机验收**（字体真加载、像素、界面字号三档）——
      CI 里没有桌面会话 ⇒ 只能真机验；未验前**不许**宣称「跨平台视觉验收完成」
