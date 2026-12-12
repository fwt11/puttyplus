# 项目状态

- 初始化：2026-12-02 13:52 UTC（由 minimax-code mvs_0f797d4d 的交接创建）
- 来源会话简报见交接线程附件

## 当前状态

- ✅ **阶段 225（2026-12-12，代码 / 验证 / 台账都做完了，不发版）：结果表的「ⓘ /
  就地展开」改成按「**看不看得全**」判**（用户试了阶段 224 的版本，贴截图说
  「**似乎没作用**」——截图里 `name` 列那格**文字被列宽切断、却没有 ⓘ**；那格是
  TreeView 的**焦点格**（蓝框 ＋ 选中行淡蓝底），不是行内编辑器）。
  ⇒ **根因**：阶段 224 用「**字数 > 60**」判「长文本」⇒ 用户那格 **28 个字**
  < 60 ⇒ `is_long_text()` = false ⇒ **那一列压根没挂 ⓘ 渲染器** ⇒ 格子里当然
  没有 ⓘ；双击那条路也一样（`is_long_text_cell()` = false ⇒ 浮层根本不弹）。
  ⇒ **改法**：① 删掉 `is_long_text()` / `LONG_TEXT_CHARS`，换成两个纯函数
  `cell_is_truncated(text_px, col_w, has_hint, multiline)`（**格级**）＋
  `needs_hint_zone(text_like, max_text_px)`（**列级**）；② **列级**：文本类列且
  「**最宽的一格在列最窄时（`FIT_MIN` = 100−18−8 = 74px）也放不下**」⇒ 留 ⓘ 的
  位置（静态决定）；③ **格级**：`cell_data_func` 按每格判「字 > 可用宽没有」⇒
  画 ⓘ；④ 量文字用 `estimate_text_px()`（**前 48 字实测 ＋ 其余按每字宽外推**
  ——只量前一段会**低估** ⇒ 又判成「放得下」⇒ ⓘ 又不出现）；⑤ 每格宽度**缓存**
  （排序/筛选/改值时清）；⑥ **多行文字永远算「看不全」**（格子只有一行高）。
  ⇒ ⚠️ **顺带堵一个坑**：加 `value_editor_ready()` ⇒ **上层没装钩子的网格不画 ⓘ**
  （表结构页签的字段表要双击改字段名，不能被挡；否则就是「点了没反应」的死 UI）。
  ⇒ 验证：`cargo test --lib` **1158 绿** ＋ `cargo check --examples` 0 错 ＋
  `db_value_smoke`（**新增「36 字但被截断」用例**）全绿 ＋ `db_hscroll_smoke` 全绿
  ＋ **反向验证**：把判据临时退回「字数 > 60」⇒ `db_value_smoke` **红**
  （「不到 60 个字但被列宽截断的格子，点 ⓘ 底部的「值编辑器」没出来」），
  而 200 字那条**照样绿** ⇒ 新用例精确咬住这次的 bug。
  ⚠️ **本阶段不发版、不打包、不安装**。
- ✅ **阶段 224（2026-12-12，代码 / 验证 / 台账都做完了，不发版）：数据库结果表的
  **横向滚动条** ＋ **长文本的就地展开与底部「值编辑器」**」（用户：「如果表的列数比较多，
  现在所有列就压缩了，横向没有滚动条，要加上。另外如果列是 text，或者 json 等长文本，
  看起来就很费劲。可以参考下 dbx 的做法，点红框中的小提示按钮，就出来底部的编辑区，
  如果双击单元格，单元格就会膨胀显示。」）。
  ⇒ **用户拍板两条**：① 列宽**缩到 100px 就停**，放不下 ⇒ **出横向滚动条**；
  ② **双击长文本格 ⇒ 就地弹浮层**显示全文。
  ⇒ **根因（查了本机 GTK 源码 `/home/fwt/workspace/gtk`，不是猜的）**：
  **横向滚动条 GTK 早就支持**（`gtkscrolledwindow.c:1565` + `gtktreeview.c:2489`：
  横滚动条可见 = `upper - lower > page_size`，而 `upper` = 所有列宽之和）——
  **没有**滚动条是因为 `alloc_widths()` 把总量缩到「恰好等于」视口；
  **所有列被压扁**是因为 `recompute_nat_widths()` 量的是**整格文字**（183 汉字 ≈
  2500px）⇒ 那一列吃掉整行宽度。
  ⇒ 改动：`dbgrid.rs`（列宽三档 ＋ 自然宽封顶 280px ＋ ⓘ 渲染器 ＋ 两个钩子 ＋
  **长文本判定 / ⓘ 命中判定**）、**新** `src/panel/hintcell.rs`（ⓘ）、**新**
  `src/panel/dbvalue.rs`（底部值编辑器）、`dbui.rs`（竖向 Paned ＋ 双击浮层 ＋
  动作处理）。⇒ ⚠️ **顺手修掉一个真 bug**：`path_at_pos` 用的是 **bin_window 坐标**，
  老代码没换算 ⇒ 横向滚动后点到的列会偏、**点第 N 行会算成第 N±1 行**。
  ⇒ 验证：`cargo test --lib` **1157 绿**（＋4）＋ `cargo check --examples` 0 错 ＋
  **两条新真·GUI 冒烟**（`db_hscroll_smoke`：断言**调整量** `upper - lower >
  page_size` ＋ 滚动条控件可见；`db_value_smoke`：xdotool **真点** ⓘ / 真双击 /
  真点按钮）全绿并登记进 CI ＋ 十条受影响的冒烟全绿 ＋ **反向验证三条**
  （去掉自然宽封顶 ⇒ **单测**红；可读下限降回 60 ⇒ 冒烟红；`hint_zone_hit` 恒
  false ⇒ 冒烟红）。⚠️ **本阶段不发版、不打包、不安装**。
- ✅ **阶段 223（2026-12-12，代码 / 验证 / 台账都做完了，不发版）：「新建终端」会先问
  一句去哪儿**（用户：「当点击顶栏的『新建终端』按钮，弹出对话框，给用户一个选择，
  允许用户通过当前连接连接到其他服务器或者当前服务器」）。
  ⇒ 新模块 `src/jumpterm.rs`（纯函数 + 对话框）：点「新建终端」弹**二选一**
  （① 当前服务器 = 今天的行为、**默认项** ⇒ 回车即开；② 通过当前连接连别的服务器）；
  `src/backend/forward.rs` 新增 `open_jump_socks()` ⇒ 在当前会话那条连接上开**进程内
  动态 SOCKS5**（端口 0、只听回环）⇒ 新终端的 SSH 走它 ⇒ **目标由跳板那边解析**
  （direct-tcpip）⇒ 目标只要跳板够得着就能连上。⚠️ **不用新协议代码**（两条终端传输
  本来就支持代理）。⇒ 用户拍板三条：所有入口弹**同一个**对话框 / 跳过去的连接是
  **一次性的**（不进连接列表、最近连接、凭据库）/ 目标密码**可留空**（留空则连接时
  按老流程问一次）。
  ⇒ 验证：`cargo test --lib` **1153 绿**（jumpterm 9 条）＋ `cargo check --examples`
  0 错 ＋ 新 GUI 冒烟 `jumpterm_smoke`（**19 项**，已进 CI）全绿 ＋ **端到端
  `jumpterm_e2e` 本机真跑通**（临时起两个 sshd：跳板 2222 → SOCKS → 目标 2223 ⇒
  目标上 `echo JUMP_OK` 拿到）＋ **反向验证三条全做过**。
  ⇒ ⚠️ 顺手修掉两个真问题：⒈ **i18n 译文 lint 的守门漏洞**（`src/i18n.rs` 按「文件里
  第一个 `#[cfg(test)]`」截断 ⇒ `forward.rs` 里函数内部的 `#[cfg(test)]` 让其后约
  700 行**从未被检查** ⇒ 改成只认行首的）；⒉ ⚠️ **发现 CI 从阶段 222 起就是红的**
  —— **6 个在 CI 名单里的冒烟**一直红（`newmenu_smoke` / `db_ui_smoke` /
  `db_empty_smoke` / `db_rowno_smoke` / `db_sqlheight_smoke` / `tree_panel_smoke`），
  根因都是**阶段 222 把数据库改成「全局清单」后冒烟还按老流程写** ⇒ 全部修好
  （`on_open_db` 那句改成 `dbui::ensure`；空态文案与「连接数据库…恒可用」按新规则
  改断言）⇒ **CI 名单现在全绿**。
- ✅ **阶段 222（2026-12-11，代码 / 验证 / 台账都做完了，不发版）：数据库连接有了
  独立的「全局清单」**（用户：「数据库连接也要像代理那样有一份独立的清单……点一下
  选一条就连，地址端口账号库名密码都存下来」）。
  ⇒ `databases.ini` 新增 `[dbs]` / `[dbs/<名字>]`（`src/backend/dbstore.rs`：全局
  清单读写 / 改名 / 密码落点 / 一次性迁移 / 变更钩子，原子写 ＋ 600）；
  密码**优先凭据库**（键 `dbg:<名字>`）、写不进去才退明文，读取**只认 `pw_src`**；
  新增 `src/dbmgr.rs` 管理窗口（列表 / 连接 / 新建… / 修改… / 删除 / 双击即连 /
  会话下拉）；启动时 `migrate_sessions_to_global()` 一次性导入老的按会话连接
  （按内容去重、老条目不删）；**新建一律进全局清单**，老条目照旧可用。
  ⚠️ 实测挖出：**明文凭据库也要求「已解锁」** ⇒ `RealVault::ensure_plain_unlocked()`
  自动 `vault::unlock("")`，否则界面说存凭据库、实际退明文（自相矛盾）。
  ⇒ 验证：`cargo test --lib` **1144 绿**（dbstore 24 条）＋ `cargo check --examples`
  0 错 ＋ 三个新 GUI 冒烟（`dbmgr_ui_smoke` 9 / `dbmgr_connect_smoke` 4 /
  `dbmgr_modal_smoke` 6，xdotool 真点）全绿并登记进 CI ＋ **反向验证三条已验**。
- ✅ **阶段 221（2026-12-11，代码与验证已完，只剩发版）：libvte 改成「运行时可选」**（用户：
  「我们的项目并不一定使用 libvte……如果系统上没有 libvte 的库，我们也可以
  启动」＋「同时加一个无 vte 发布变体」）。
  ⇒ **删掉 `vte4` 依赖**（它硬链接 `libvte-2.91-gtk4.so.0` ⇒ 没装 libvte 的
  机器上程序在 `main` 之前就被动态加载器拒启）⇒ 新增
  `src/termview/vteffi.rs`（启动时 `dlopen` + 逐个 `dlsym`，缺符号即整体
  判为不可用）＋ **PTY 层自己开 pty / 自己起子进程**（不再用 `vte4::Pty`）
  ⇒ 没装 libvte 自动退回 ghostty。特性 `vte`（默认开）只决定编不编那层
  dlopen；`--no-default-features --features ghostty` = 「无 vte」变体。
  ⚠️ deb 的 libvte 从 `Depends` 降级成 `Recommends`；CI/release 加了
  **「产物不许出现 libvte 的 NEEDED 项」**闸门。
  ⇒ **收尾也做完了**：12 个用 `vte4` 的 example 全迁到 `vteffi`，7 个真依赖
  VTE 的加了 `required-features = ["vte"]`；新增 `examples/vte_optional_smoke.rs`
  （有 libvte / `PUTTYPLUS_NO_VTE=1` / `PUTTYPLUS_VTE_LIB=/nonexistent` 三种跑法全过）；
  `cargo test --lib` 1131 绿、`cargo check --examples` 两种配置都绿、
  `readelf -d` 里没有 libvte、主程序在「没 libvte」下能起来。
  ⚠️ 迁移时修掉一个真坑：`vte_terminal_new()` 给的是**浮动引用** ⇒
  `VteTerm::new` 必须先 `g_object_ref_sink`（否则控件挂进容器后句柄一析构就
  提前 finalize；详见 DECISIONS / RESUME 阶段 221 ⑤）。
- 项目：**PuTTYPlus**（Rust + GTK4 的 SSH 终端 / SFTP 客户端），
  crate 在仓库根，GitHub 上直接发布（`git push` 即发布）。
- 版本：**v0.9.15 已发布**（阶段 222：数据库「全局清单」）⇒ 下一个补丁版是 **v0.9.16**。
  ⚠️ deb 包名与版本来自 `debian/changelog`，**不是** `Cargo.toml`（v0.2.0 翻过车）。
- 日常命令（AGENTS.md 第 25 行起）：`cargo test --lib` ＋ `cargo check --examples`
  ＋ `bash tools/disk_hygiene_check.sh`；⚠️ **不许写裸 `cargo test`**。
- ✅ **Zig 0.17.1 已装**（2026-12-03，`mise install zig@0.17.1`，在
  `~/.local/share/mise/installs/zig/0.17.1/zig`）⇒ 默认特性（ghostty）能构建。
  ⚠️ 它的构建脚本认 `ZIG` 环境变量 ⇒ 每次手动构建先
  `export ZIG="$HOME/.local/share/mise/installs/zig/0.17.1/zig"`。
  ⇒ 本机单测口径 = **1158 条**（含 ghostty，与 CI 一致；阶段 225 ＋1）。
- 台账三件套（都在库里）：`AGENTS.md` ＋ `RESUME.md` ＋ `docs/功能说明-内部.md`
  ⇒ **每个阶段都要同步这三处**。
- 最近完成：**阶段 225**（2026-12-12）——结果表的 ⓘ / 就地展开改成按「看不看得全」判
  （见上面「当前状态」）；再往前：**阶段 224**——结果表横向滚动 ＋ 长文本展开。
- 再往前：**阶段 220**（2026-12-09）——**代理管理器从模态对话框里打开时，
  自己也得是模态的**：用户报「编辑连接里的『管理代理…』弹出来的窗口**点不动**，
  反倒『编辑连接』的按钮还能点」⇒ 根因 = 模态框**抓走输入**（grab）＋ 代理
  管理器是「**非模态 ＋ 挂主窗口**」的工具窗 ⇒ 改成「从**模态**父窗口打开 ⇒
  它**自己也 `modal(true)`** ＋ 挂在那个模态父窗口下面」；代理管理器的
  **子窗口**（「新建代理」等）父窗口改成**它自己**；新增
  `examples/proxy_modal_smoke.rs`（xdotool **真点** ＋ 9 条断言，
  **负面对照已验**：老代码上必红）＋ CI 容器**装 xdotool**。
- 再往前：**阶段 219**（2026-12-08）——**代理独立成「代理清单」**：全局一份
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

- **阶段 222 已收尾**（代码 / 验证 / 台账都做完）：按用户拍板**本阶段不发版、不打包、
  不安装**；真机手感（选一条就连、不用再输密码）等用户实际用过后再反馈。
- **阶段 222 发版 v0.9.15**（用户 2026-12-11 晚拍板「发版」）：版本号三处已一致
  （`Cargo.toml` 0.9.15 ⟷ `debian/changelog` 0.9.15-1）、`cli_contract_check`
  **73 条全过**、发布说明 `docs/发布说明/v0.9.15.md` 已写好 ⇒ 推 main + 打 tag。
  ⇒ **已发布**（2026-12-11，run 48813709008 **success**）：GitHub Release **8 个资产**
  齐全（两个 deb、两个 tar.gz、两个「无 vte」变体 tar.gz、Windows 安装包、SHA256SUMS）。
- 阶段 221 **已发版 v0.9.14**（libvte 运行时可选；deb 的 libvte 降级成 Recommends，
  release 另多产「无 vte」变体 tar.gz）。

- 阶段 220 **已发版 v0.9.13**（run 48185782457 四个作业全绿；6 个资产齐全：两个 deb / 两个 tar.gz / Windows 安装包 / SHA256SUMS）⇒ 修好的模态行为已经进到 GitHub Release。
- 阶段 219 **已发版 v0.9.12**（补丁号）⇒ **GitHub Release 已产出**（run 48082662812
  四个作业全绿；6 个资产齐全：两个 deb / 两个 tar.gz / Windows 安装包 / SHA256SUMS）。
  ⚠️ 为此**重打了三次 tag**：中间发现两个 UI bug ＋ 一次用户要求的调整
  删 tag 重推（旧的 run 会被自动 cancel）⇒ 每次都是**覆盖**同一个 Release。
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
- 2026-12-10 新增：**绿色包**（给 glibc 2.31 / 只有 GTK3 / 装不了东西的老系统用）
  ⇒ `tools/build_green_bundle.py` + `docs/老旧系统部署.md`；实测在 Xvfb 里界面完整
  渲染。✅ **阶段 216 的 fontconfig 覆盖已修**（2026-12-10 晚）：`compare="subset"`
  非法 ⇒ 覆盖退化成「无条件匹配」⇒ 所有字体都被关 hinting ⇒ 改用 `lang` 语言标签
  ＋ 新增**行为级**单测（真调 fc-match 比对前后差别，负面对照已验必红）。
