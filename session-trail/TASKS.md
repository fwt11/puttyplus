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

- [x] 阶段 223：`src/backend/forward.rs` 新增 `JumpSocks` ＋ `jump_socks_spec()` ＋
      `open_jump_socks()`（进程内动态 SOCKS5，端口 0、只听回环、**不进转发规则表**）
- [x] 阶段 223：新模块 `src/jumpterm.rs`（纯函数 `validate_target` / `jump_key` /
      `jump_spec` / `target_opts` ＋ 跳板隧道登记表 ＋ 二选一对话框）＋ `lib.rs` 注册
- [x] 阶段 223：`tabs.rs` 抽出 `new_term_page_cwd_in_opts`（带连接参数版）＋ 新增
      `new_term_page_with_opts` / `page_of_session`；子标签栏「+」改走对话框
- [x] 阶段 223：`newmenu.rs` 的 `new_terminal` 改走对话框（**唯一实现**，顶栏 / 「+」
      菜单 / 子标签栏共用）
- [x] 阶段 223：i18n 补 12 条英文译文 ＋ 重生成 `src/i18n_en.rs`（2412 条）
- [x] 阶段 223：修掉 **i18n 译文 lint 的守门漏洞**（`src/i18n.rs` 的截断点只认行首的
      `#[cfg(test)]` ⇒ `forward.rs` 里函数内部那个让其后 700 行从未被检查）
- [x] 阶段 223：新 GUI 冒烟 `examples/jumpterm_smoke.rs`（**19 项**）＋ 登记进 CI 名单
- [x] 阶段 223：端到端 `examples/jumpterm_e2e.rs`（跳板 ＋ 目标两台机器 ⇒ 不进 CI）
      ⇒ **本机实测真跑通**（临时起两个 sshd：2222 跳板 → SOCKS → 2223 目标 ⇒
      目标上 `echo JUMP_OK` 拿到）
- [x] 阶段 223：修掉**阶段 222 留下的 CI 红灯** —— **6 个在 CI 名单里的冒烟**一直红
      （`newmenu_smoke` / `db_ui_smoke` / `db_empty_smoke` / `db_rowno_smoke` /
      `db_sqlheight_smoke` / `tree_panel_smoke`）⇒ 根因：入口 `on_open_db` 改成开
      **全局清单**（建不出工作台）＋ 空态文案变了 ⇒ 冒烟改成 `dbui::ensure` 直接建
      工作台（16 个文件、18 处）＋ 断言按新文案改 ⇒ **CI 名单全绿**- [x] 阶段 223：**反向验证三条**（规则 11）：默认项改坏 ⇒ ④/⑤ 变红；报错改成关窗 ⇒
      ⑥ 变红；目标参数不挂跳板代理 ⇒ 两条单测变红
- [x] 阶段 223：`cargo test --lib` **1153 绿** ＋ `cargo check --examples` 0 错 ＋ 磁盘
      卫生检查 ＋ 出 release 可执行文件（**不发版、不打包、不安装**）

- [x] 阶段 224：**数据库结果表横向滚动 ＋ 长文本展开**（用户 2026-12-12 报的两条）
      ① 列数多时所有列被压扁且没有横向滚动条 ⇒ 改为「列宽缩到 **100px** 就停，
      放不下就出横向滚动条」（用户问卷拍板：选项 1）
      ② TEXT/JSON 长文本看不清 ⇒ 参考 DBeaver：单元格里加 **ⓘ 小提示按钮**（点它出
      底部编辑区）＋ **双击单元格就地膨胀显示全文**（用户问卷拍板：选项 1）
- [x] 阶段 224：查本机 GTK 源码定位根因（不是猜）：横向滚动条 GTK 早已支持
      （`gtkscrolledwindow.c:4360` / `deprecated/gtktreeview.c:2489-2499`）⇒
      真因是 `dbgrid.rs` 量**整格文字**（183 汉字 ≈ 2500px）把该列按比例吃满整行
- [x] 阶段 224：`dbgrid.rs` 列宽三档（铺满 / 缩到 100px / 保底 100px 且总量超视口
      ⇒ 滚动条出场）＋ **单列自然宽封顶 280px** ＋ 只量前 48 字符
- [x] 阶段 224：**顺手修掉横向滚动后点击坐标错位**（`TreeView::path_at_pos` 用的是
      bin_window 坐标，老代码没换算 ⇒ 点到的列会偏、点第 N 行算成第 N±1 行）
- [x] 阶段 224：新模块 `src/panel/hintcell.rs`（ⓘ 渲染器，复用 actioncell 染色）
      ＋ 新模块 `src/panel/dbvalue.rs`（底部「单元格详情 / 值编辑器」面板）
- [x] 阶段 224：`dbui.rs` 结果页签改竖向 `gtk::Paned`（grid 在上、值面板在下，
      默认隐藏）＋ 双击浮层（Popover，520×240 等宽 TextView）＋ 面板动作钩子
- [x] 阶段 224：i18n 补 9 条英文译文 ＋ 重生成 `src/i18n_en.rs`（2412 → 2421 条）
- [x] 阶段 224：真·GUI 冒烟 `examples/db_hscroll_smoke.rs`（12 列 ⇒ 数据列 ≥100px
      ＋ 合计 1256 > 视口 900 ＋ **调整量 upper-lower > page_size** ＋ 滚动条可见）
      ＋ `examples/db_value_smoke.rs`（xdotool 真点 ⓘ ⇒ 底部编辑器出全文；真点
      「复制值」⇒ 剪贴板是全文；真双击 ⇒ 就地浮层可见）⇒ **两个都登记进 CI 名单**
- [x] 阶段 224：**反向验证三条**（规则 11）：去掉自然宽封顶 ⇒ 单测红；`READABLE_COL`
      降回 60 ⇒ 冒烟红；`hint_zone_hit` 恒 false ⇒ 冒烟红
- [x] 阶段 224：台账同步（`AGENTS.md` / `RESUME.md` / `docs/功能说明-内部.md` /
      `tools/DBX_PLAN.md` / `session-trail/{PROJECT,DECISIONS,TASKS}.md`）
- [x] 阶段 224：`cargo test --lib` **1157 绿** ＋ `cargo check --examples` 0 错 ＋
      磁盘卫生检查 ＋ cli contract 73 条（**不发版、不打包、不安装**）
- [ ] 阶段 224 遗留：**编辑模式下双击长文本格**保留 GTK 原生行内编辑（不弹浮层）
      ⇒ 要看/改全文走 ⓘ 打开底部值编辑器 ⇒ 等用户反馈再定是否改成浮层

- [x] 阶段 225：**结果表的「ⓘ / 就地展开」改成按「看不看得全」判**（用户试了
      阶段 224 的版本，贴截图说「似乎没作用」——他那格 28 个字、**被列宽切断**
      却**没有 ⓘ**）
      ⇒ 根因：阶段 224 按「字数 > 60」判长文本 ⇒ 28 个字不算 ⇒ **那一列压根
      没挂 ⓘ 渲染器** ⇒ 格子里当然没有 ⓘ；双击那条路也一样 ⇒ 浮层根本不弹。
- [x] 阶段 225：`dbgrid.rs` 删掉 `is_long_text()` / `LONG_TEXT_CHARS`，换成两个
      **纯函数**：`cell_is_truncated()`（格级：字放不下吗）＋ `needs_hint_zone()`
      （列级：这一列要不要留 ⓘ 的位置）；`FIT_MIN` = 100 − 18 − 8 = 74px
- [x] 阶段 225：**列级**判定（`col_needs_hint()`，静态：文本类列且「最宽的一格在
      列最窄时也放不下」）＋ **格级**判定（`cell_data_func` 里按每格判）
- [x] 阶段 225：量文字改 `estimate_text_px()`（**前 48 字实测 ＋ 其余按每字宽外推**
      ——只量前一段会**低估** ⇒ 又判成「放得下」）；多行取最长的一行、且一律算
      「看不全」；每格宽度**缓存**（排序/筛选/改值时清）
- [x] 阶段 225：加 `value_editor_ready()` ⇒ **上层没装钩子的网格不画 ⓘ**
      （表结构页签的字段表要双击改字段名，不能被挡）
- [x] 阶段 225：单测 `cell_is_truncated` / `needs_hint_zone`（`cargo test --lib`
      **1158 绿**）
- [x] 阶段 225：`db_value_smoke` **新增用例**：**36 个字**（比阶段 224 的 60 字
      阈值短）但被列宽截断 ⇒ ⓘ 照样出现 ⇒ 点它出底部值编辑器（是全文）⇒ 双击
      照样就地膨胀；另断言**数字列没有 ⓘ**。⚠️ **列宽用 `set_user_width` 钉死**
- [x] 阶段 225：**反向验证**：判据临时退回「字数 > 60」⇒ `db_value_smoke` **红**
      （「不到 60 个字但被列宽截断的格子，点 ⓘ 底部的「值编辑器」没出来」），
      而 200 字那条**照样绿** ⇒ 新用例精确咬住这次的 bug
- [x] 阶段 225：台账同步（`AGENTS.md` / `RESUME.md` / `docs/功能说明-内部.md` /
      `tools/DBX_PLAN.md` / `session-trail/{PROJECT,DECISIONS,TASKS}.md`）
- [x] 阶段 224/225 遗留：**已被阶段 226 取代**（打开表即可改 ＋ 双击弹**可编辑**浮层）
- [x] 阶段 226：**删掉「只读模式 / 进入编辑模式」这一层**（用户 2026-12-12：
      「目前默认打开数据库是只读的，必须点击编辑按钮才能编辑，我觉得这是多余的，
      因为编辑之后必须提交才会生效，所以只读模式没必要存在」）
      ⇒ **打开表就能改**；改动仍只在内存里，点「保存修改」才写库
- [x] 阶段 226：先查清「编辑模式」到底是什么 = **开事务**（BEGIN）；而改单元格
      **从来就只在内存里**（网格的待保存列表）⇒ 用户的判断成立 ⇒ 这一层纯属多余
- [x] 阶段 226：`dbui.rs` 删掉「进入编辑模式」按钮（`btn_edit` / `do_edit` /
      `begin_edit` / `leave_edit_mode` / `tab.editing` / `tab.in_tx` 全部退场）
      ⇒ `update_mode_chip()` 里 `grid.set_editable(editable)` ⇒ **表浏览页签打开即可编辑**
      （查询结果 / 视图仍只读：没有目标表 ⇒ 拼不出 UPDATE ⇒ **技术限制**，不是产品选择）
- [x] 阶段 226：**事务改到「保存时才 BEGIN」**（工作台只有一个连接 ⇒ 同一时刻只能有
      一个事务 ⇒ 以前两个页签同时进编辑模式会互相串扰）⇒ 顺带把隐患消掉；原子性不变
- [x] 阶段 226：「放弃」不再走 ROLLBACK（没保存过就没有事务）⇒ 直接清待保存改动；
      ⚠️ **「保存失败回滚」不再 `discard_edits()`**（以前一次失败就把用户改动全丢光）
- [x] 阶段 226：双击「看不全的格」的浮层**改成可编辑**（用户拍板：看全文 + 就地改 +
      回写待保存）＋ 多一颗「**应用到单元格**」（复用 `handle_value_action` 做类型校验）
- [x] 阶段 226：**长文本列的渲染器不许编辑**（GTK4 里单击可编辑的格就弹行内编辑器 ⇒
      会把 ⓘ 的点击抢走、双击也弹不成浮层）⇒ 长文本列改值走双击浮层 / ⓘ 底部值编辑器；
      普通列保留 GTK 原生的「单击弹编辑器」手感
- [x] 阶段 226：GTK 行为**用项目真控件探针实测**（第一次用裸 TreeView 测，点击坐标偏了
      ⇒ 误判「双击不弹编辑器」；真 `DbGrid` 上**单击就弹行内编辑器**）
- [x] 阶段 226：真·GUI 冒烟 `db_value_smoke` 新增两条：⑥「表浏览页签打开就是可编辑的
      （**不用点任何按钮**）」＋ ⑥-2「双击被截断的格 ⇒ 浮层可编辑 ⇒ 打字 ⇒ 点
      『应用到单元格』⇒ 回写进待保存改动」；`a11y_smoke` / `db_ui_e2e` 同步适配
- [x] 阶段 226：台账同步（`AGENTS.md` / `RESUME.md` / `docs/功能说明-内部.md` /
      `tools/DBX_PLAN.md` / `session-trail/{PROJECT,DECISIONS,TASKS}.md`）
- [x] 阶段 226：**打 tag `v0.9.16`**（用户 2026-12-12 22:07：「改完了就提交，tag，关机」）
      —— 版本号三处一致（`Cargo.toml` 0.9.16 ⟷ `debian/changelog` 0.9.16-1 ⟷ tag）、
      发布说明 `docs/发布说明/v0.9.16.md` 已写好、`python3 tools/check_version.py v0.9.16`
      通过 ⇒ **本地已打 tag（未推远端；推上去才由 `release.yml` 出 GitHub Release）**
- [x] 阶段 227：**双击弹出来的编辑区做「轻」**（用户 2026-12-13 贴截图：「双击 text 区域
      弹出的编辑区域有点太重了吧，参考下 dbx」）⇒ dbx 的路子是「**那一格原地膨胀**」
- [x] 阶段 227：`dbui.rs` 改 `open_cell_expand()`：**宽度贴着那一格**（`clamp(格宽, 320, 520)`，
      不再写死 520）＋ **高度按内容的行数**（Pango 量一遍 ⇒ `行数 × 20 + 8`，最多 6 行，
      不再写死 240）＋ **锚点宽度 = 编辑区宽度** ⇒ 左边缘对齐那一格、紧贴格子下方
- [x] 阶段 227：`theme.rs` 加 `.pp-cell-overlay`（扁平弹层）＋ `.pp-cell-action`（小字按钮）
- [x] 阶段 227：编辑区里那颗「**在底部编辑**」去掉（跟格子里那颗 **ⓘ** 是一件事 ⇒ 少一颗更轻）
- [x] 阶段 227：真·GUI 冒烟 `db_value_smoke` 新增断言「**编辑区不许再是大盒子**」
      （宽度 ≤ 格宽+160、高度 ≤ 180）＋ 钩子 `result_expand_size_now()` ＋ 多留一张截图
- [x] 阶段 227：**反向验证两条**：宽度写死 520 ⇒ 红（530×280）；高度写死 240 ⇒ 红（330×280）
- [x] 阶段 227：台账同步（`AGENTS.md` / `RESUME.md` / `docs/功能说明-内部.md` /
      `tools/DBX_PLAN.md` / `session-trail/{PROJECT,DECISIONS,TASKS}.md`）
- [x] 阶段 228：**结果表「放得下的 text 格能行内编辑」**（用户 2026-12-13 报「text 的
      列**能完全显示**时反倒不能编辑，其他列都能编辑」）⇒ 可编辑性从**列级**改成
      **格级**（按「这一格的字放不放得下」判）＋ 新 GUI 冒烟 `db_cell_edit_smoke`
      （真点 ⇒ 弹行内编辑器 ⇒ 改值回写待保存 ⇒ 长文本格不弹 ⇒ 双击仍能就地展开），
      **已登记进 CI 名单**
- [x] 阶段 229：**结果表「一格在编辑态时点别处 ⇒ 被点的那格立刻选中」**（用户
      2026-12-13 报「必须再次单击我想选中的 cell 才能选中它」）⇒ 根因＝
      `edited` 信号在 GTK 的点击处理当中发出来，而我们在这时候**重建了整个
      model** ⇒ 把 GTK 正在算的选中状态冲掉 ⇒ 改成**只更新那一格** ＋
      抽出纯函数 `cell_display_text` ＋ 只有改了排序列才**延后**重建
- [x] 阶段 230：**能改的值编辑器不再是一片灰**（用户：「灰色的编辑器感觉怪怪的，
      灰色一般是表示禁用吧？」）⇒ 约定 **灰 = 只读、白 = 能改** ＋ 新增
      `.pp-value-input` / `.pp-value-scroll` 两条 CSS ＋ 底部值编辑器与就地
      展开浮层都按可编辑态切面 ＋ 像素对照（白 `(255,255,255)` / 灰 `(244,245,247)`）
- [x] 阶段 232：**数据库结果表的 JSON 编辑器**（用户：「我希望这个编辑器进行编辑显示的时候
      能格式化 json, 保存的时候能去掉多余的空白……方便编辑但又不改变原来的格式」；
      ⚠️ 用户明确说的是**数据库**这个编辑器，**不是文件编辑器**）⇒ 显示时美化、保存时压缩，
      **只动空白**
- [x] 阶段 232：用户拍板三条：① 存回＝**压缩版** ② 「是不是 JSON」**按内容判断**
      ③ **JSON 坏了 ⇒ 原样保存 ＋ 提示错在哪**（不阻断）
- [x] 阶段 232：新模块 `src/panel/dbjson.rs`（**零新依赖**）：手写「只改空白」的 JSON
      重排器 ⇒ 键序 / 数值字面量 / 字符串转义 / Unicode 原样搬运；**只在解析成功时才动**
      ⇒ 解析器有 bug 最坏只是「不美化」，不会损坏数据
- [x] 阶段 232：挂钩点 —— 显示：`dbui::open_value_panel()` + `dbui::open_cell_expand()`
      （⚠️ 双击浮层**先美化再量高度**）；保存：`dbui::handle_value_action()`（唯一漏斗）
- [x] 阶段 232：**类型模型零改动**（`ColType` 里 json/jsonb 本来就是 `Text` ⇒ 正好按内容判断）
- [x] 阶段 232：i18n 新增 11 条（`ErrKind` 10 种 ＋ 外层 1 条）⇒ 走 `tools/i18n_add.py` ＋
      `tools/i18n.py gen` 生成 ⇒ i18n 守门测试全绿
- [x] 阶段 232：单测 11 条 ＋ 冒烟 `db_value_smoke` 新增四条断言（显示被美化 / 存回是压缩版 /
      坏 JSON 原样显示 / 坏 JSON 原样保存）
- [x] 阶段 232：**反向验证三条**（不压缩 ⇒ 红；不美化 ⇒ 红；拒绝保存 ⇒ 红）
- [x] 阶段 232：`cargo test --lib` **1174 绿 ＋ 1 条既有失败** ＋ `cargo check --examples` 0 错
      ＋ 受影响冒烟全绿 ＋ release 产物 + clean_build + 磁盘卫生
- [x] 阶段 232：台账同步（`AGENTS.md` / `RESUME.md` / `docs/功能说明-内部.md` /
      `tools/DBX_PLAN.md` / `session-trail/{PROJECT,DECISIONS,TASKS}.md`）
- [x] 阶段 231：**值编辑器与双击浮层「只留一个编辑器」**（用户 2026-12-13 贴截图
      圈红：「不需要红框里这么多，只需要简单的编辑，同样，双击 text 或 json 类型
      单元格出来的那个控件也不要有这些东西，否则他们的行为与其他列的行为差得太远
      用户会疑惑」）⇒ 底部面板**去页签 + 去五颗按钮**、双击浮层**去按钮行** ⇒
      两处都只剩「标题行 + 编辑区」＋ **Enter 提交 / Shift+Enter 换行 / Esc 取消**
- [x] 阶段 231：「复制 SQL 条件」从面板挪进**网格右键菜单**（新增
      `GridMenuAction::CopySqlCondition`）⇒ 面板瘦身**功能一个不丢**
- [x] 阶段 231：GTK 抓手（探针实测）：GTK4 `Widget` 无 `key-press-event` ⇒ 用
      `gtk::EventControllerKey`；`GtkTextView` 自带 key 控制器 ⇒ **后加的先派发**
      （`g_list_prepend`）⇒ 后挂的控制器能抢在前面 ⇒ Stop 拦得住「Enter 插换行」
- [x] 阶段 231：单测 4 条（Enter=提交 / Shift+Enter=换行 / Esc=取消 / 别的键不管）
      ＋ 冒烟 `db_value_smoke` 改写（无按钮 / 无页签 / 有提示 / 浮层回车提交 /
      底部面板回车提交）＋ `grid_header_smoke` 加期望「复制 SQL 条件」
- [x] 阶段 231：**反向验证两条**：「Enter＝提交」判坏 ⇒ 红在「回车提交后浮层没收
      起来」；偷偷塞回「复制值」按钮 ⇒ 红在「底部面板里还有「复制值」按钮」
- [x] 阶段 231：台账同步（`AGENTS.md` / `RESUME.md` / `docs/功能说明-内部.md` /
      `tools/DBX_PLAN.md` / `session-trail/{PROJECT,DECISIONS,TASKS}.md`）
- [x] 阶段 233：**Linux / Windows 界面观感统一**（2026-12-13）
- [x] 阶段 233：设计（`docs/superpowers/specs/2026-12-13-cross-platform-visual-consistency-design.md`）
      ＋ 实施计划（`docs/plans/2026-12-13-cross-platform-visual-consistency.md`）
- [x] 阶段 233：**随包字体入库**（`assets/fonts/`：Noto Sans / Sans Mono /
      Sans CJK SC 六件套 ＋ OFL ＋ manifest.json ＋ README）＋
      `tools/check_assets.py`（SHA-256 闸门）＋ `tools/fetch_fonts.sh`（可重入下载）
- [x] 阶段 233：**资源定位层 `src/visual_assets.rs`**（路径判定是**纯函数**
      ⇒ Windows 的目录形态能在 Linux 上单测）＋ `src/platform/fonts.rs`
      （Windows 的 `pango_font_map_add_font_file`）
- [x] 阶段 233：Linux 侧把字体目录注入 fontconfig（`src/fontfix.rs` 的 `<dir>`）；
      逃生门 `PUTTYPLUS_CJK_HINTING=keep` **只关 hinting、不关字体目录**
- [x] 阶段 233：**固定主题写死随包字体族**（`src/theme.rs`）＋ **新装默认浅色**
      （老用户配置一字不改）＋ **终端默认字体**统一
- [x] 阶段 233：**随包图标主题**（`assets/icons/PuttyPlus/`，93 个 symbolic）
      ＋ `tools/build_icon_theme.py`（含 8 个 Adwaita 没有的**别名**）
- [x] 阶段 233：**五种打包形态**都携带 `share/puttyplus/{fonts,icons}`
      （deb / Linux 主线 tar / 无 vte tar / Windows 安装包 / 绿色包）
- [x] 阶段 233：冒烟 `examples/visual_assets_smoke`（字体真加载 ＋ 93 个图标
      真在包里 ＋ 固定主题 CSS ＋ **负面对照**）＋ 登记进 CI
- [x] 阶段 233：**反向验证三条**（规则 11）：① 字体族名写错 ⇒ 单测与冒烟都红
      ② 随包图标少一个 ⇒ 校验脚本与冒烟都红 ③ fontconfig 少注入目录 ⇒ 单测红
- [x] 阶段 233：`cargo test --lib` **1165 绿** ＋ `cargo check --examples` 0 错
      ＋ `tools/win_cross_check.sh` 零错误
- [ ] 阶段 233：**Windows 真机验收**（字体真加载、像素、界面字号三档）——
      CI 里没有桌面会话 ⇒ 只能真机验；未验前**不许**宣称「跨平台视觉验收完成」
- [x] 阶段 233：**合并 main**（阶段 223–232：新建终端跳板、结果表可编辑那一串）
      ⇒ 冲突只在台账与 CI 冒烟名单处（手工合并，两边内容都保留）
- [x] 阶段 233：**阶段号 223 → 233**（main 上 223–232 已被别的特性占用 ⇒ 避免
      台账串号）
- [x] 阶段 233：**发版 v0.9.17**（版本号三处一致 ＋ `cli_contract_check` 73 条
      全过 ＋ 发布说明 `docs/发布说明/v0.9.17.md` 已写好）
      ⇒ ⚠️ **本地那个 `v0.9.16` tag 不推**（它那一版的树里 CI 一直是红的）
- [x] 阶段 233：**修 v0.9.17 那次发版的 CI 红灯**（三处，同一个根因两族）：
  ① **Windows 单测红**（我自己写的 `visual_assets::tests::windows_形态…`）：
     断言里写死了**正斜杠**，而 Windows 上 `Path::parent()` 保留**反斜杠**
     ⇒ 比较前把分隔符归一（`Path` 的 `PartialEq` 是按**分量**比的 ⇒
     其它几个路径断言本来就跨平台 ✓）。
  ② **Linux GUI 冒烟红**（`db_value_smoke` / `db_cell_edit_smoke`，阶段 227–232
     带来的那两个）：**CI 容器是 C locale** ⇒ 中文窗口名进不了 `WM_NAME`
     ⇒ xdotool 搜不到 ⇒ 冒烟报「没找到数据库工作台的窗口」。
     ⇒ 冒烟改用 **ASCII 窗口名**（`pp-db-value-smoke` / `pp-db-cell-edit-smoke`）。
     ⚠️ 本机 `LANG=zh_CN.UTF-8` ⇒ **本地全绿、只有 CI 红** ⇒ 已用
     `LC_ALL=C` 在本地复现并复验通过。
  ③ Release 那次：**Linux 两个架构的构建本来就绿**，只有 Windows 那个 job 红
     ⇒ 「建 Release 并上传资产」被跳过 ⇒ **GitHub 上没有 v0.9.17 的 Release**
     ⇒ 重打 tag 不会让任何已下载的包对不上。


- [x] 阶段 235：**顶栏最左的「程序图标」不再随平台丢**（用户 2026-12-11 报单位
      电脑没有、家里有）⇒ 根因＝那个位置是 GTK HeaderBar 的**装饰位**
      （`decoration-layout` 里的 `icon`，画的是窗口图标），**默认不含它**，
      GNOME/Deepin 才开 ⇒ `build_header` 显式定死 `icon:minimize,maximize,close`
      ＋ 冒烟 `topbar_actions_smoke` 新增 ④b ＋ 反向验证（去掉那行 ⇒ ④b 红）
- [x] 阶段 235：**长行自动换行、不再冒横向滚动条**（用户 2026-12-14：
      「行太长的话会有横向的滚动条…去掉这个横向滚动条就行了，然后要自动换行」，
      并明确「现在的好像不修改也行」⇒ **版式不动**）
      ⇒ 病根＝折行模式 `WrapMode::Word` 折不动无空格的长串 ⇒ 改 `WordChar`
      ＋ 横向滚动条策略 `Never`（双击浮层 ＋ 底部值编辑器两处）＋ 量高度的
      Pango 布局用同一套折行 ⇒ 冒烟 ⑥-3b（400 字符长串）＋ 反向验证已做
- [x] 阶段 235：**台账同步**（`AGENTS.md` 新增「阶段 235 记」两节 ＋ 本清单）；
      ⚠️ **`docs/功能说明-内部.md` / `tools/DBX_PLAN.md` 刻意不动**（两个 bug
      修复，不新增功能 ⇒ 功能清单与 DBX 计划没有变化）
- [x] 阶段 237：**端口映射全局清单**（用户 2026-12-16：「端口映射也要参考数据库
      和代理设置，让用户可以将映射的端口存下来，点击按钮后可以选映射哪个端口。
      另外，端口映射也在顶栏放一个按钮」）⇒ **用户拍板三条**：① 两个落地动作
      （现在启用 ＋ 保存到连接配置）② 顶栏按钮点开就是清单窗口 ③ 清单存
      `connections.ini` 的 `[portmaps]` 段
- [x] 阶段 237：新模块 `src/portmaps.rs`（存储层：键 = 名字、值 = 内部形规则串
      ⇒ 一份格式三处复用）＋ 新模块 `src/portmapui.rs`（清单窗口 ＋
      新建/修改对话框 ＋ 错误提示行）
- [x] 阶段 237：`connmgr::append_inproc_forward_to_target`（**追加** ＋ 去重）
      ⇒ 「保存到连接配置」不再覆盖那条连接已有的规则
- [x] 阶段 237：`connections.ini` 的读写**收敛成一份**（`ini_load_from` /
      `ini_save_to` 放开 `pub(crate)`，`proxies.rs` 也改走它）
- [x] 阶段 237：顶栏 `SESSION_ACTIONS` 加第 4 颗 ＋「工具 → 端口映射…」＋
      「＋」新建菜单里的一项 ＋ `ToolKind::PortMaps`
- [x] 阶段 237：单测 16 条（portmaps 10 ＋ portmapui 1 ＋ connmgr 2 ＋
      topmenus 1 ＋ topbar/newmenu 各 1）
- [x] 阶段 237：新 GUI 冒烟 `examples/portmap_smoke.rs`（7 组）＋ 登记进 CI
      ＋ 改 `topbar_actions_smoke` / `newmenu_smoke` 的期望（多了那颗按钮与
      那一项）
- [x] 阶段 237：**反向验证三条**（改掉「没有会话」的提示 ⇒ 红；把「追加」写成
      「覆盖」⇒ 红在「原有一条不能没」；段名写错 ⇒ 红在「段名不对」）
- [x] 阶段 237：i18n 新增 38 条（走 `tools/i18n_add.py` ＋ `tools/i18n.py gen`
      生成）⇒ i18n 守门测试全绿
- [x] 阶段 237：`cargo test --lib` **1214 绿 ＋ 1 条既有失败** ＋
      `cargo check --examples` 0 错 ＋ 受影响冒烟全绿 ＋ release 产物
- [x] 阶段 237：台账同步（`AGENTS.md` / `RESUME.md` /
      `tools/FEATURE_PARITY.md` / `docs/功能说明-内部.md` /
      `session-trail/{PROJECT,DECISIONS,TASKS}.md`）
- [x] 阶段 237：**发版 v0.9.20**（用户 2026-12-16 21:30：「发 v0.9.20，不要
      v0.10.0」⇒ 走**补丁号**，覆盖「新功能走 v0.10.0」的惯例）⇒ 版本三处
      一致（`Cargo.toml` / `debian/changelog` 顶条 / tag `v0.9.20`）＋ 发布说明
      `docs/发布说明/v0.9.20.md` ＋ release 产物重编（版本串进二进制）
- [x] 阶段 238：**端口映射清单加「状态」列 ＋「停用」**（用户 2026-12-16 21:48
      带截图：「不能显示是否已经启用，也没法停用」）
- [x] 阶段 238：`forward::same_rule`（**按语义比同一条规则**：空监听地址按
      127.0.0.1 算、主机名大小写不敏感）＋ 单测（省地址 / 端口不同 / 类型不同
      / 大小写）
- [x] 阶段 238：`portmapui` 的 `MapState`（五态）＋ `match_view` ＋
      `state_of`（**纯函数** ⇒ 单测能钉住）
- [x] 阶段 238：清单列表加「状态」列 ＋ 按钮条加「**停用**」
      （`ForwardSetEnabled{key, enabled:false}` ⇒ 规则保留、可再启用）
- [x] 阶段 238：「**现在启用**」分三种情形（没有 ⇒ Add / 被停用 ⇒
      SetEnabled(true) / 已开着 ⇒ 说清「已经启用了」）
- [x] 阶段 238：刷新时机（下拉换会话 ＋ `PanelEvent::Forwards` ⇒
      `portmapui::refresh_if_open`）＋ **防重入守卫**（`Reentry`）
- [x] 阶段 238：⚠️ **顺带修阶段 237 的 bug**：`PortMapUi.sessions` 裸
      `Cell<usize>`（值类型 ⇒ 克隆的是副本 ⇒ 会话数永远 0）⇒ 改
      `Rc<Cell<usize>>` ＋ 先登记再刷新
- [x] 阶段 238：`tabs::push_fake_session`（**只给冒烟用**的假会话）⇒
      不用连服务器也能验状态列与「停用」；冒烟 `portmap_smoke` 扩到 **12 步**
- [x] 阶段 238：i18n 新增 11 条译文 ＋ 单测新增 4 条
- [x] 阶段 238：`cargo test --lib` **1218 绿 ＋ 1 条既有失败** ＋
      `cargo check --examples` 0 错 ＋ 冒烟 7 个全绿（portmap 12 步 ＋
      topbar_actions / newmenu / conn_fwd / fwdpage / proxy_ui / dbmgr_ui）
- [x] 阶段 238：台账同步（`AGENTS.md` / `RESUME.md` /
      `docs/功能说明-内部.md` / `tools/FEATURE_PARITY.md` /
      `session-trail/{PROJECT,DECISIONS,TASKS}.md`）
- [x] 阶段 238：**发版 v0.9.21**（用户 2026-12-16 23:06 拍板走补丁号）⇒
      版本三处一致 ＋ 发布说明 `docs/发布说明/v0.9.21.md` ＋ release 产物重编
- [x] 阶段 239：**容器工作台「查看文件」页回不去文件列表**（用户 2026-12-17 报的）
      ⇒ 根因：那颗「← 返回文件列表」**没接点击、也没登记进 `back_btns`**
      ⇒ 修法：登记 `WORK_FILEVIEW` ＋ 抽纯函数 `back_target_for_page()`
      （按钮与 Esc 共用口径 ⇒ Esc 在预览页也回文件列表）
- [x] 阶段 239：单测新增 1 条（返回目标页跟页面层级对上）＋ `cargo test --lib`
      **1220 绿 0 红** ＋ `cargo check --examples` 0 错
- [x] 阶段 239：冒烟 `docker_actioncol_smoke`（**CI 名单内**）新增 3 条断言 ＋
      `docker_ui_smoke` ㉝ 组新增 2 条（`want_back_keys` 补 `WORK_FILEVIEW`）
- [x] 阶段 239：**反向验证**（撤掉那行登记 ⇒ 冒烟当场红 ⇒ 恢复 ⇒ 全绿）
- [x] 阶段 239：台账同步（`session-trail/{PROJECT,DECISIONS,TASKS}.md`）
- [x] 阶段 239：**出 release 可执行文件**（`release/puttyplus`）给用户看效果
- [x] 阶段 239：**发版 v0.9.22**（用户 2026-12-17 07:17 指示「发版」）⇒ 补丁号
      ⇒ 版本三处一致 ＋ 发布说明 `docs/发布说明/v0.9.22.md` ＋ tag 已推
      ⇒ **GitHub Release 已产出**（两个 deb ＋ 四个 tar.gz ＋ Windows 安装包
      ＋ `SHA256SUMS` 齐全）；⚠️ **未安装到本机**（`dpkg -i` 要用户点头）
- [ ] 阶段 239 遗留：`docker_ui_smoke` 有一条**既有失败**（⑰ 之二：没有日志的容器
      ⇒ 状态行该说「没有日志输出」，实得「日志流已结束（退出码 143）」）⇒ 干净树上
      同样红 ⇒ 与本次无关 ⇒ 另开阶段定位（多半是 `docker logs -f` 被 SIGTERM）
- [x] 阶段 240：**侧栏（连接管理器）右键组头弹出一个「只高 24 像素的空菜单」**
      （用户 2026-12-17 报：「在『自定义』上点右键，出现的菜单只高度很小的一块，
      什么都看不见」）⇒ 根因：`row_menu_items()` 对**组头**只给「最近」组一个
      动作 ⇒「自定义」「ssh config」组头清单**为空**，而 UI 照旧 `pop.popup()`
      ⇒ 修法：**清单为空就不弹** ＋ 组头名字改存**中文原文**
- [x] 阶段 240：单测扩到两个组头（清单为空）＋ `cargo test --lib` **1220 绿 0 红**
      ＋ **新冒烟 `examples/sidebar_groupmenu_smoke.rs`**（已进 CI 名单）三组断言
      ＋ **反向验证**（守卫关掉 ⇒ 冒烟当场红在「弹出了一个空菜单（高 24 像素）」）
      ＋ `sidebar_menu_smoke` / `sidebar_rowmenu_pos_smoke` 全绿
      ⇒ ⚠️ `sidebar_design_smoke` 一条**既有失败**（干净树上同样红 ⇒ 与本次无关）
- [x] 阶段 240：台账同步（`session-trail/{PROJECT,DECISIONS,TASKS}.md` ＋
      `AGENTS.md` ＋ `RESUME.md` ＋ CI 名单）
- [ ] 阶段 240 遗留（可选）：右键「自定义 / ssh config」组头现在**完全没反应**
      ⇒ 若用户希望有反馈，可给「自定义」组头加一个真动作（如「新建自定义连接…」）
      ——⚠️ 本次按「不摆假项」原则**未加**

- [x] 阶段 241：**空目录要明说「该文件夹为空」**（用户 2026-12-17：「空文件夹不要什么
      都不显示，用户搞不清是还没加载出来还是根本没有文件。操作系统上的空文件夹一般
      都会明确的显示『该文件夹为空』，请参考」⇒ 用户拍板**全部 4 处**：主文件面板
      （本地 / 远程 SFTP）、容器「文件」页、卷内容页、「上传内容」选择窗）
- [x] 阶段 241：共用**纯函数** `emptystate::folder_list_hint(total, visible, filtering)`
      ＋ 文案「该文件夹为空」/「没有匹配的文件」＋ 远程面板的「正在读取远程目录…」
      ⇒ 四种状态（真空 / 过滤筛光 / 在读 / 读不了）**互相不串**
- [x] 阶段 241：单测新增 4 条 ＋ `cargo test --lib` **1224 绿 0 红** ＋ **新冒烟
      `examples/folder_empty_smoke.rs`**（12 条断言，**已进 CI 名单**）＋
      **反向验证**（共用函数改坏 ⇒ 冒烟当场红 4 条 ⇒ 恢复 ⇒ 全绿）＋
      `cargo check --examples` 0 错 ＋ **实拍**（提示看得见、不削字）
- [x] 阶段 241：台账同步（`session-trail/{PROJECT,DECISIONS,TASKS}.md` ＋ CI 名单）
- [ ] 阶段 241 遗留（可选）：目录**读不了**（没权限 / 不存在）时，主文件面板与容器
      文件页目前只有错框 / 状态行，**没有**像上传选择窗那样的一行提示 ⇒ 另开阶段
- [ ] 阶段 241 遗留：**本阶段不发版**（等用户发版指示）
- [x] 阶段 241 补：用户 2026-12-17 **截图指正**「该文件夹为空」的位置 ⇒ 第一版摆在
      路径栏与表头之间（"不够显眼"）⇒ 改成 **Overlay 浮在列表区域中间**（操作系
      统资源管理器的位置）⇒ 主文件面板 / 容器文件页 / 卷内容页三处同一口径 ＋
      `can_target(false)`（别让这行字把滚轮 / 点击吃了）⇒ 重新实拍验证

- [x] 阶段 242：端口映射清单：「现在启用」⇒「启用」＋ **去掉蓝色**
      （`suggested-action`）
- [x] 阶段 242：**双击**清单那一行 ⇒ 启用/停用（GTK4 的 `row-activated` ＝ 双击）
- [x] 阶段 242：**右键**那一行 ⇒ 弹层菜单（启用/停用、保存到连接配置、修改…、删除）
- [x] 阶段 242：状态列**上颜色**（绿=在跑、黄=在但没跑、红=失败、灰=没开）
- [x] 阶段 242：状态列的 CSS 选择器**必须写两个类**（GTK 里压不过行内那条）
      ＋ 冒烟断言**渲染出来的颜色**（堵「类在、颜色没出来」的假绿）
- [x] 阶段 242：右键弹层**挂窗口不挂列表**（挂列表 ⇒ 刷新清空时循环卡死）

- [x] 阶段 243：端口映射清单**状态列做成开关**（用户 2026-12-18「这里最好做成开关的形状」）
- [x] 阶段 243：**按钮条上的「启用」「停用」撤掉**（「底下的启用停用按钮就不需要了」）
- [x] 阶段 243：编辑对话框加**「保存并启用」**按钮（「这里增加一个按钮，保存并启用」）
- [x] 阶段 243：启停动作按**条目**（不是选中行）⇒ 开关 / 双击 / 右键菜单共用一份实现
- [x] 阶段 243：冒烟扩到 **17 步全绿** ＋ **反向验证 5 条** ＋ 单测 2 条
      （`cargo test --lib` **1227 绿 0 红**）
- [x] 阶段 243 补：**发版台账**补记 v0.9.23（第一次推 tag 因 `Cargo.lock` 没同步
      而三条腿全挂 ⇒ 删远程 tag 重推 ⇒ Release 已产出）
- [ ] 阶段 243：**本阶段不发版**（等用户发版指示）

- [x] 阶段 243：**覆盖当前版本 v0.9.23 重发**（用户 2026-12-18「做完重新发一次版，
      覆盖上一版」⇒ 澄清为「覆盖**当前版本**」）⇒ tag 挪到 `070f81a` ＋ 重跑工作流
      ⇒ 同名资产**原地覆盖**（版本号与下载地址不变）
- [x] 阶段 243：发布说明 `docs/发布说明/v0.9.23.md` 改成阶段 243 的口径
      ＋「下载」段明说「这一版覆盖了同名资产」

- [x] 阶段 244：**定位并根治大文件下载的「Timeout」**（传输通道仍用库默认 10 秒
      每请求超时 ⇒ 慢链路必炸）⇒ 进展看门狗 ＋ 两条通道统一配置 ＋ 自适应停滞上限
- [x] 阶段 244：**传输并发动态化**（慢启动 ＋ 涨不动就退；天花板＝用户设置）
- [x] 阶段 244：**瞬时错误自动重试**（3 次 ＋ 退避 ＋ 接着断点续传往下传）
- [x] 阶段 244：**传输队列窗口瘦身**（状态列短词 ＋ 文件列只放文件名 ＋ tooltip
      ＋ 每列封顶宽度）
- [x] 阶段 244：验证（单测 1247 绿 ＋ 反向验证红 5 条 ＋ 回归探针 ＋ 队列冒烟新断言）
- [x] 阶段 244：**顶栏左内边距**（左上角窗口图标太贴边 ⇒ `headerbar` 自己
      定死 `padding-left: 14px`，实测间距 2px → 8px）
- [ ] 阶段 244：**真机复验**（阿里云那台服务器上大文件下载不再报 Timeout）
- [x] 阶段 244：**已随 v0.9.24 发布**（见上面「阶段 244＋245：发版 v0.9.24」）

- [x] 阶段 245：**定位并根治「在传输队列上点『去设置』要等 3 秒」**（用户 2026-12-25）
      ⇒ 根因：首选项窗口**六页全建**，其中「终端」页逐族 `load_font` 扫本机字体
      （526 族 ≈ 2.1～3.0 秒）⇒ 改成**字体名单异步补** ＋ fontconfig 快速路径
      ＋ 结果进程内缓存 ⇒ **实测打开 2.15 秒 → 84 毫秒**
- [x] 阶段 245：顺带修「汉字字体名单把带空格的字体名拆错」的真 bug
      （`from_string` ⇒ `set_family`）＋ 通用别名（Sans/Serif/Monospace）不进名单
- [x] 阶段 245：单测 ＋3 条（1252 绿 0 红）＋ 冒烟 `settingsui_smoke` ＋5 条断言
      ＋ **反向验证**（同步扫描塞回去 ⇒ 当场红 3 条）＋ 修掉一条**既有失败**
      （`settings_live_smoke` 写死 "monospace"，阶段 233 随包字体在位时必红）
- [x] 阶段 245：**视觉项复核**（上一阶段遗留）—— 队列冒烟重拍 `/tmp/queue_shot2.png`
      ⇒ 「大小」列（140px）显示 "401.5 MB / 401.5 MB" **完整无省略号**
      ＋ 摘要胶囊行左边距 8px 到位（顺手把冒烟样例数据换成真会长出来的值）
- [x] 阶段 245：补「程序定位 vs 用户选择」护栏 ＋ 冒烟**配置隔离**
      （首选项冒烟以前会往用户真实的 settings.ini 里写窗口大小）
- [x] 阶段 244＋245：**发版 v0.9.24**（用户 2026-12-26 指示「发 v0.9.24
      （含 244＋245）」）⇒ 提交 `cf78d61` ＋ 版本号/发布说明 `a17d1f0`
      ＋ push main ＋ tag `v0.9.24` ⇒ release.yml 出 Release（run 51880797666）
      ⇒ ⚠️ **只发版不安装**（`dpkg -i` 要用户点头）
- [x] 阶段 245 补：**修掉 CI 失败注解路径的 bash-ism**（容器默认 shell 是
      dash ⇒ `${body//x/y}` 报 "Bad substitution" ⇒ 注解发不出来、网页上只剩
      exit code 2）⇒ 改 POSIX 的 sed 写法（bash / dash 都对，本地各验一遍）
- [ ] 阶段 245：**真机 Windows 复验**（那边没 fontconfig ⇒ 走 Pango 分片兜底；
      本机只能用 `PUTTYPLUS_NO_FONTCONFIG=1` 模拟同一条路径）
- [ ] 阶段 245：**本阶段不发版**（等用户发版指示）
