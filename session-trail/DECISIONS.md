# 项目决定

<!-- append-only：新决定追加在末尾，旧决定不删除 -->

- 2026-12-02 13:52 UTC 项目记忆初始化（来源：minimax-code mvs_0f797d4d 交接）
- 2026-12-03 阶段 215：**左栏导航项的高度三档密度统一取 `2.4em`**
  （紧凑 2.2em / 超紧凑 2.1em 一律抬到 2.4em）⇒ **变紧靠内边距，不靠压高度**。
- 2026-12-03 阶段 215：**判「字被没被裁」用「墨迹底」（ink 下沿），不用「布局高」**。
  理由：布局高含上下留白（leading），留白被挤掉不影响字看不看得见 ⇒ 用布局高
  会大面积误报。⚠️ **也别用 measure 的「自然高」**：CSS 的 min-height 会把它顶替掉。
- 2026-12-03 阶段 215：**按钮里标签的 CSS 最小高度必须 ≥ 1.9em**
  （`button label` / `.pp-menu-label` / `popover… modelbutton label`）。
  理由：GTK4 的 CSS min-height **顶替**控件的最小尺寸 ⇒ 标签的最小高度就是那条值；
  本机思源黑体的行盒 ≈1.65em ⇒ 旧的 1.6em 比它还矮 0.7px ⇒ 又 GtkLabel 的
  valign 默认居中（拿的是自然高度）⇒ 底下一横被切 ⇒ **公司电脑（微软雅黑）看不出来**。
- 2026-12-03 阶段 215：**这类「削字」bug 的自动护栏只能是「CSS 值的单测」**——
  冒烟测不出来（xvfb 里标签总拿到整块内容区 ⇒ 把 CSS 调回旧值冒烟照样全绿）。
  ⚠️ 单测里切 CSS **必须行首锚定**（否则 "button label {" 命中
  "modelbutton label {" 的子串 ⇒ 测到别的规则 ⇒ 假绿）。
- 2026-12-03 阶段 215：**取证先看真实像素，别只信分配高**：用户截图放大 +
  逐行墨迹剖面才看得出「全」少了底横；并用 wmctrl/xdotool + import
  直接截**正在运行的真实程序**来做前后对比。
- 2026-12-03 阶段 216：**「削字」的真根因是 fontconfig 的 hinting 把中文细横画
  舍成了 0**，不是布局挤压（阶段 215 的「标签最小高度 < 行盒」结论被推翻：
  同一个标签 min-height 19px 与 40px **渲染完全一样**）。
  修法：**只给含中日韩字形的字体关掉 hinting**（进程级覆盖，不动用户系统配置）
  ⇒ 西文与终端字体照旧 hinting ⇒ 终端观感不变。
- 2026-12-03 阶段 216：**遇到「字看着被削」先分清是「布局挤的」还是「渲染丢的」**
  —— 判据：把控件加高 2 倍，**像素一模一样** ⇒ 就不是布局问题；
  再拿**参考渲染**（PIL 直接渲染同一份字体文件）比 ⇒ 字体文件没问题 ⇒ 查渲染参数。
- 2026-12-03 阶段 216：**查 fontconfig 要改配置文件，不是改环境变量**
  （FC_HINTING / FC_HINT_STYLE 无效 ⇒ 只有 FONTCONFIG_FILE 管用）。
- 2026-12-03 阶段 216：**这类 bug 的护栏只能在真实环境看像素**
  ⇒ tools/cjk_stroke_check.sh（真实屏 + 真实字体 + 截图 + 逐字量墨迹）
  ⇒ **必须带负面对照**（PUTTYPLUS_CJK_HINTING=keep 跑同一脚本必须红），
  否则检查就是假绿。
- 2026-12-04 阶段 216 补：**新写单测别假设「宿主机有某个系统文件」**——
  fontfix 那条断言「base_config() 一定有值」在 Linux 绿、**Windows 红**
  ⇒ 只有 CI 才发现 ⇒ 逻辑拆成**纯函数**（不碰文件系统）＋ 外层才判文件在不在。
- 2026-12-04 阶段 216 补：**tag 推上去但 Release 没建出来时**（作业红了 ⇒
  建 Release 那步被跳过）可以**删掉远程 tag 重打** ⇒ Release 重跑；
  重打前先确认 GitHub 上**确实没有**那个 Release。

- 2026-12-08 阶段 217：**Windows 上改成 GUI 子系统**（main.rs 顶部
  cfg_attr(windows, windows_subsystem = "windows")）⇒ 启动不再弹**黑色命令行
  窗口**。⇒ 代价（没有控制台 ⇒ CLI 模式的 stdout 没去处）⇒ 新增
  platform::console：**标准输出句柄无效时**才 AttachConsole(父进程)
  ＋ 绑 CONOUT$/CONIN$；**只在命令行模式下接**（GUI 模式接了 ⇒
  父进程 Ctrl+C 会连带杀掉本程序）。
- 2026-12-08 阶段 217：**终端字体分两档**（西文 + 汉字）⇒ 新设置项
  ui/term_font_cjk；Windows 默认西文 = Consolas/Cascadia（不再用
  Monospace ⇒ 它在 Win32 后端落到 **Courier New**，丑）、汉字 = 微软雅黑。
- 2026-12-08 阶段 217：⚠️ **Pango 的 Win32 后端只认字体族列表里第一个能
  匹配的族**（pango_win32_font_map_load_font 按逗号切开后取首个命中）
  ⇒ **光在字体描述里追加中文字体没用** ⇒ 汉字必须由**渲染层单独**用
  回退字体画（Run 的段带 cjk 标记，汉字段与西文段分开画）。
  ⚠️ Linux（fontconfig）没这个问题 ⇒ **同一个 bug 只在 Windows 上出现**
  ⇒ 护栏不能只测「画出来了」，要测「换一款中文字体 ⇒ 像素变了」。
- 2026-12-08 阶段 217：汉字段**横向拉满**它占的 2 格（中文字宽 1em，
  西文格子 ≈0.5em ⇒ 不拉的话一行汉字下来文字比光标短一大截）。

- 2026-12-08 阶段 217 补：**发版矩阵里一条腿挂了 ⇒ Release 整个不发**
  （v0.9.10 挂在 **arm64「打包 deb」**；v0.9.9 第一次挂在 **Windows 单测**）
  ⇒ 修法固定：**确认 GitHub 上没有那个 Release** ⇒ **删远程 tag 重推**
  ⇒ 工作流重跑。⚠️ **run 级日志只有 admin 能下** ⇒ 公开只看得到
  「Process completed with exit code 2」⇒ 已给「打包 deb」加**重试 2 次**
  ＋**失败日志传 artifact**（build-deb-fail-<arch>.log）⇒ 下次可自查。

- 2026-12-08 阶段 218：代理做成**每条连接一份**（不是全局开关）⇒ 不同
  服务器可以走不同出口。类型对齐 PuTTY 的 ProxyType：SOCKS5 / SOCKS4 /
  HTTP CONNECT（外加「不使用」）。
- 2026-12-08 阶段 218：**自己实现握手**，不用 OpenSSH 的
  `-o ProxyCommand=...` ⇒ ① 用户不用装 proxychains 之类的东西；
  ② 进程内链路（russh）与外部 ssh 用**同一份**设置、行为一致。
- 2026-12-08 阶段 218：⚠️ **SOCKS5 的 BND.ADDR/BND.PORT 必须读满**
  （少读 ⇒ 残留字节混进 SSH 流；多读 ⇒ 吃掉服务器第一包 ⇒ 卡死）；
  ⚠️ **HTTP 应答头必须逐字节读**（`BufReader` 会预读 ⇒ 吞掉隧道里的第一批
  数据 ⇒ SSH 第一包没了）。
- 2026-12-08 阶段 218：**代理密码不进命令行**（`ps` 任何人可见）⇒ 走环境
  变量 `PUTTYPLUS_PROXY_PASS`；`hub::ServerKey` 的代理维度用**密码指纹**
  （不是明文）⇒ 换密码不复用旧连接，标签也不会泄进诊断输出。
- 2026-12-08 阶段 218：连接中枢的**复用键加代理维度** ⇒ 同一台服务器走
  不同代理 ⇒ 两条不同物理链路 ⇒ 不能共用一条 SSH 连接。

- 2026-12-08 阶段 218 收口：**v0.9.11 一次就发出来了**（run 48056885113 四个
  作业全绿）⇒ 阶段 217 给「打包 deb」加的**重试 2 次 ＋ 失败日志 artifact**
  这次没用上，但仍留着（arm64 那条腿是历史薄弱点：v0.9.10 就挂在那）。
- 2026-12-08 阶段 218 收口：**release 产物里搜不到 CARGO_PKG_VERSION 的字面量**
  ⇒ 「关于」框在 release 构建里可能显示未替换的占位符 ⇒ 判定为**预存问题**
  （12 月 1 日的产物同样没有，debug 产物有）⇒ **本阶段只登记不修**，另开阶段
  定位（要复现 strip ＋ lto=fat ＋ opt-level=s ＋ panic=abort 那套配置）。

- 2026-12-08 阶段 219：代理从「**每条连接一份**」改成「**全局代理清单 ＋ 连接只存
  名字**」⇒ 用户不用把同一组主机/端口/账号密码抄 N 遍，改一次也不用改 N 处。
- 2026-12-08 阶段 219：**代理名必填**（留空 ⇒ 自动 `host:port`；重名 ⇒ 加序号
  ` (2)`；重名直接拒绝）—— 连接条目里存的是名字，空名会让连接互相串，覆盖
  别人会静默丢配置。
- 2026-12-08 阶段 219：**改名 ⇒ 连接里的引用跟着改**；**删代理 ⇒ 被引用的连接
  退回直连**（引用一起清掉）—— 留着指向不存在代理的引用 ⇒ 连不上且看不出原因。
- 2026-12-08 阶段 219：代理清单的记录用紧凑格式 `类型|主机|端口|账号|密码`，
  字段里的 `|` / `\` / 换行**全部转义** ⇒ 密码里带分隔符也不会拆坏记录；
  记录坏了 ⇒ **跳过那一条**，不让整个清单读不出来。
- 2026-12-08 阶段 219：**老格式（阶段 218 的 proxy_* 键）一次性、幂等地迁进清单**
  ⇒ 每次 load_all 调一次都没关系；没改过就不写盘（不动用户文件时间戳）。
  ⚠️ `save_session_opts_to` 写新格式时**顺手删掉老键**（兜底）—— 残留的老键会让
  下一次迁移**又造一条重复的代理**，还把用户选的 `proxy=名字` 覆盖掉。
- 2026-12-08 阶段 219：连接引用**名字**，但连接中枢的复用键仍用**内容标签**
  （`ProxySpec::tag()`）⇒ 改名不影响连接；改内容则不复用旧连接（出口 IP 可能变了）。
- 2026-12-08 阶段 219：代理密码**仍明文**存本机 connections.ini（600 权限）——
  有意不引入凭据库解锁摩擦。
- 2026-12-08 阶段 219：**代理改名的语义** = 改名成功后，条目的名字就是
  **新名字**（连接里的引用跟着改）⇒ 界面上「改名 ＋ 改内容」必须存回**新名**。
  ⚠️ 自审时抓到过写反的版本 ⇒ 旧名被重新存了一份 ⇒ **改的内容没生效** ＋
  **多出一条重复的代理**。⇒ 加了回归测试钉住这个语义。
- 2026-12-08 阶段 219：**新建代理时重名要拒绝**（`proxies::save` 是 upsert ⇒
  不挡就会**静默覆盖**别人那条代理）。
- 2026-12-08 阶段 219：⚠️ **本项目每个对话框都必须 `present()`** ——
  `gtk::Dialog::with_buttons` 只是**造**了对话框，不 present 它**永远不会出现**
  ⇒ 用户看到的是「点了没反应」（代理管理器的「新建…」就是这么被发现的）。
- 2026-12-08 阶段 219：⚠️ **GTK4 的 `close()` 会销毁窗口 ⇒ 顺带丢掉信号闭包** ⇒
  闭包持有的回调**当场被丢弃** ⇒ 点「保存」什么也不会发生 ⇒ **先跑回调，
  再关窗口**（顺序反了就白搭）。
- 2026-12-08 阶段 219：⚠️ **用户 2026-12-08 的批评（最要紧的一条）**：
  「你的测试都通过了，但我打开程序还是看到一个一个非常明显的问题」——
  **单测根本不进 GUI** ⇒ 「点一下会怎样」这件事单测一个都测不到 ⇒
  **凡是「点了会做事」的功能，必须有一条真·GUI 冒烟**：真的去点、真的去输入、
  真的去看结果（例：`examples/proxy_ui_smoke.rs`、`examples/sessproxy_smoke.rs`，
  已进 CI 的 GUI 冒烟名单）。
- 2026-12-08 阶段 219：GTK4 实测两条：① **ListBox 加完行会自动选中第一行**
  ⇒「没选中」只在**列表为空**时出现；② `gtk::AlertDialog` 的**窗口标题是空的**
  ⇒ 测提示要扫所有顶层窗口的 label，不能按标题找。
- 2026-12-08 阶段 219：⚠️ **打 tag 之前必须写 `docs/发布说明/<tag>.md`** ——
  publish job 找不到它就直接失败 ⇒ 三个构建作业全绿、**Release 照样出不来**。
- 2026-12-08 阶段 219：变更钩子 `proxies::add_change_hook` 返回
  `Rc<Cell<bool>>` 并**把句柄当参数传进回调** ⇒ 回调能**自己注销**（页面对话框
  关掉 ⇒ 下拉框没了 ⇒ 弱引用升不上去 ⇒ 置否）—— 否则每次开编辑器都多挂一个。
- 2026-12-08 阶段 219 调整：**代理栏从「会话」页挪到「常规」页**（用户要求）——
  代理是「**怎么连到这台服务器**」的一部分 ⇒ 跟主机 / 端口 / 协议放一起更顺眼；
  「会话」页留给**会话本身**的默认值（保活 / 终端类型 / 认证顺序 / 字号 / 响铃）。
- 2026-12-08 阶段 219 调整：⚠️ 代理 UI 抽成独立函数 `proxy_pick_block()` ⇒ 会话页的
  读回调不再管代理（`proxy_name: None`）⇒ 保存时由「常规」页那部分填进 SessionOpts。
- 2026-12-08 阶段 219 调整：⚠️ **钩子泄漏**：填充函数原来**强引用**下拉框 ⇒ 下拉框
  永远不析构 ⇒ 变更钩子永远检测不到「页面没了」⇒ 每开一次编辑器多挂一个钩子
  ⇒ 改成**弱引用**（升级不上去 ⇒ 钩子自己注销）。
- 2026-12-09 阶段 220：**代理管理器按「谁开的」决定模不模态** —— 从**模态**父
  窗口（=「编辑连接」对话框）打开 ⇒ 它**自己也 `modal(true)`** ＋ 挂在那个
  模态父窗口下面；从顶栏「工具 → 代理…」打开 ⇒ 仍是**非模态**工具窗（单例 ＋
  记尺寸）。理由 = 项目铁律「**最后打开的窗口必须是模态的**」：模态框抓着输入
  （grab）⇒ 后开的非模态窗口**显示得出来却收不到点击**。
- 2026-12-09 阶段 220：⚠️ **「工具窗非模态是设计如此」这条有个例外** ——
  **能从模态对话框里打开**的工具窗（目前只有代理管理器）必须**自己也模态**；
  顶栏开的那些（设置 / 凭据库 / 私钥 / 通知中心）不受影响（模态 grab 期间
  点不到顶栏 ⇒ 压根打不开它们）。
- 2026-12-09 阶段 220：⚠️ **模态窗口的父窗口被关掉 ⇒ 必须把模态摘掉**
  （`connect_destroy`）⇒ 否则它一直抓着输入，整个程序像卡住；顺带把
  transient 挂回主窗口。
- 2026-12-09 阶段 220：⚠️ **工具窗的子窗口**（新建/修改代理、删除确认、提示）
  父窗口 = **工具窗自己**（弱引用）—— 挂在主窗口下面会被工具窗的 grab 挡住
  ⇒ 又是「弹出来了却点不动」。
- 2026-12-09 阶段 220：⚠️ **grab 类的 bug 只能用「真 X 事件」测** ——
  `emit_clicked()` 那种「程序内部直接触发」**绕过事件投递** ⇒ 测不到 ⇒
  必须 xdotool 真点（CI 容器因此**必须装 xdotool**）⇒ 新冒烟
  `examples/proxy_modal_smoke.rs`（9 条断言 ＋ 负面对照）。
- 2026-12-08 阶段 219 调整 收口：**覆盖上一版 v0.9.12 Release**（用户 2026-12-08 要求）
  ⇒ 删 tag 重推 ⇒ 新一轮 run 的 publish job 会**先删同名资产再上传** ⇒
  Release 页面上的 6 个资产被**换成新构建**（run 48091871371 四作业全绿；
  资产 updated_at 全部刷新、x86_64.tar.gz 由 4652040 变成 4652534 字节）。

- 2026-12-10 **glibc 最低版本（实测）**：程序自身硬下限 = **GLIBC_2.34**（强符号
  pthread_create / __libc_start_main / shm_open 等，glibc 2.34 把 libpthread 并进
  libc 造成的）；deb 声明 `libc6 (>= 2.34)`；但**实际能跑的系统要 glibc >= 2.38**
  —— GTK 4.18 / GLib 2.80 / VTE 0.80 自身就要 GLIBC_2.38。⇒ 对外说「最低要求」
  一律报 2.38（Deepin 25 / Debian 13 / Ubuntu 25.04+）。
  ⚠️ **GLIBC_2.39 是假需求**：Rust std 弱引用 pidfd_spawnp / pidfd_getpid，
  构建机 glibc >= 2.39 时会被打标签 ⇒ deb 依赖被算成 libc6 (>= 2.39) ⇒ glibc 2.38
  的机器装不上；`tools/strip_weak_glibc_versions.py` 摘标签解决（已在发布链路生效）。
- 2026-12-10 **老系统（glibc 2.31 + 只有 GTK3 + 不允许装任何东西）**：当前 Rust/GTK4
  版**无法原生运行**（三条硬约束：loader 要 2.34、bullseye 没有 GTK4 包、装不了）。
  ⇒ **降 GTK4 版本救不了**（代码最低只能降到 GTK 4.12，而 GTK 4.12 要 GLib 2.76 ⇒
  对应发行版 glibc >= 2.34；VTE 侧最少要 0.78）。⇒ 走**绿色包**：把 glibc 2.38 +
  GTK4 全栈打包（88 个库 / 89 MB），用**自带的 ld.so** 启动 ⇒ 宿主 glibc / GTK3
  完全不参与。新增 `tools/build_green_bundle.py` + `docs/老旧系统部署.md`。
  ⚠️ **glibc 的 `--library-path` 选项实测不生效**（依赖照样落到宿主机 ld.so.cache）
  ⇒ 启动脚本必须设 **LD_LIBRARY_PATH**。
- 2026-12-10 **发现阶段 216 的 fontconfig 覆盖一直没按预期工作**：`src/fontfix.rs`
  生成的 `<test name="charset" compare="subset">` 里 **subset 不是 fontconfig 的合法
  compare 取值**（合法：eq/not_eq/less/less_eq/more/more_eq/contains/not_contains）
  ⇒ fontconfig 丢弃该 test ⇒ `<match>` 变成**无条件匹配** ⇒ **所有字体**（含西文与
  终端字体）都被关了 hinting，与阶段 216 记录的「只对中日韩字体关」相反。
  实测（fontconfig 2.17.1）：`lang` 写法（`<test name="lang" compare="contains">
  <string>zh-cn</string></test>`）有效且不误伤西文 ⇒ 候选修法，**尚未修**。
- 2026-12-10 晚 **阶段 216 补充修正**：fontconfig 覆盖里的 `compare="subset"` **不是
  合法取值** ⇒ fontconfig 丢掉整个 `<test>` ⇒ `<match>` 退化成**无条件匹配** ⇒
  **所有字体**（含西文与终端字体）都被关 hinting（与阶段 216 记录相反，藏了 7 天）。
  ⚠️ 改成 `compare="contains"` + `<charset>…</charset>` 也不行（fontconfig ≥ 2.13
  的 test 解析器不认 `<charset>` 表达式，同样退化成无条件匹配）。
  ⇒ **改用 `lang` 语言标签**（`zh / zh-cn / zh-tw / zh-sg / zh-hk`，一个 `<test>` 一个值、
  多个标签写成多个独立 `<match>` 块）⇒ 实测有效且不误伤纯西文/纯等宽字体。
  ⇒ **护栏升级**：字符串断言 ≠ 行为断言 ⇒ 新增**行为级**单测（真调 `fc-match` 比对
  加配置前/后的差别）+ **负面对照已验**（换回旧实现必红）。
  ⇒ 通用教训：交给外部程序消费的配置文件，必须真的把那个程序跑起来验证。

- 2026-12-11 **阶段 221：libvte 从「硬依赖」改成「运行时可选（dlopen）」**
  （用户拍板：① 要**运行时**可选——同一个二进制在没装 libvte 的机器上也要能
  启动；② 同时加一个「无 vte」发布变体）。
  ⇒ **删掉 `vte4` / `vte4-sys` 依赖**：它们用 pkg-config **硬链接**
  `libvte-2.91-gtk4.so.0` ⇒ 动态加载器在 `main` 之前就要它 ⇒ 没装的机器上
  「error while loading shared libraries」，**改 Cargo feature 救不了这一点**
  （编译期可选只解决「构建机没装」，不解决「运行机没装」）。
  ⇒ 新增 `src/termview/vteffi.rs`：自己声明用到的三十来个 C 函数，启动时
  `dlopen` + `dlsym`；**任何一个必需符号取不到 ⇒ 整体判为不可用**
  （宁可退回 ghostty，也不要半残运行）；用
  `vte_terminal_get_termprop_string`（0.78+）当**版本下限闸门**
  （libvte 没有 `vte_get_*_version` 可问）。
  ⇒ **PTY 层必须一起改**：改造前 Linux 的 `PtySession` 建在 `vte4::Pty` 上
  （VTE 开 pty、VTE 起子进程）⇒ 只要开终端会话就离不开 libvte。现在**自己
  `posix_openpt` + `g_spawn_async_with_fds`**（子进程里 `setsid` +
  `ioctl(TIOCSCTTY)`）⇒ VTE 后端只拿一份 `dup` 出来的 master
  （`vte_pty_new_foreign_sync`）。
  ⇒ ⚠️ `G_SPAWN_DO_NOT_REAP_CHILD` 必须加，且**只能有一个收尸的**：VTE 后端
  走 `vte_terminal_watch_child`（发 `child-exited`），ghostty 后端自己加
  `glib::child_watch_add_local` 只收尸（退出事件由读线程报）——两处都收会
  抢 waitpid。
  ⇒ 打包：deb 的 libvte `Depends` → `Recommends`；**Build-Depends 里删掉**
  `libvte-2.91-gtk4-dev`（构建不再需要头文件）；release 多产一份
  `puttyplus-novte-linux-*.tar.gz`（纯 ghostty）。
  ⇒ 护栏：CI 与 release 各一道 `readelf -d | grep libvte` **必须为空**的闸门；
  自测环境变量 `PUTTYPLUS_NO_VTE=1` / `PUTTYPLUS_VTE_LIB=<路径>`
  （指到不存在的文件即可在装了 libvte 的机器上模拟「没装」）。
  ⇒ **examples**：直接操作 VTE 控件的 7 个（rec_cmp / rec_smoke / rec_echo_smoke /
  rec_long_smoke / rec_typing_smoke / rec_e2e_smoke / vte_inproc_smoke）标
  `required-features = ["vte"]`；`ghostty_vt_smoke` 的 VTE 对拍段用
  `#[cfg(all(target_os="linux", feature="vte"))]` ＋ 运行时 `None` 就跳过；
  `vte_optional_smoke` **不标**（两种配置都要能编、能跑）。

- 2026-12-11 **阶段 221 补：`VteTerm::new()` 必须先 `g_object_ref_sink`**
  （迁移 examples 时实测出来的真坑，不是理论推演）。
  `vte_terminal_new()` 返回的是 **GtkWidget**（`GInitiallyUnowned`）⇒ 那份
  引用是**浮动**的（谁都不拥有，等容器 `set_child` 时 GTK 才 sink）。
  ⇒ 直接 `from_glib_full` 接管它 = 谎称「这份引用归我」⇒ 控件挂进容器之后
  我们这份句柄一析构就 `g_object_unref` ⇒ **容器手里的控件被提前 finalize**
  （use-after-free）；没挂容器时是 GLib 警告「A floating object was finalized」
  （`rec_smoke` 里实测到两条）。
  ⇒ `vte4` crate 原来用 `from_glib_none`（自己再 ref，不 sink）⇒ 不崩，但
  **没挂容器的终端永远不释放**（泄漏）。
  ⇒ 决定：`g_object_ref_sink(ptr)` 之后才 `from_glib_full`（浮动的转成我们
  持有的普通引用；已坐实的再加一份）⇒ 两种情况都拿到**我们自己的一份**。
  回归护栏：`vte_optional_smoke` 第 ⑥ 步（句柄先 `drop`，再从容器里把控件
  摸回来接着喂字节）。
  ⇒ 顺带按 gir 核实过所有权：`vte_terminal_set_pty` 的 pty 与
  `vte_terminal_search_set_regex` 的 regex 都是 **transfer none**；
  `vte_pty_new_foreign_sync` 返回 **transfer full** 且**接管 fd** ⇒
  `VtePty` / `RegexHandle` 现有的 ref/unref 是对的。

- 2026-12-11 **阶段 222：数据库连接的「全局清单」**（用户拍板四条）：
  ① 密码**优先凭据库**（键 `dbg:<名字>`），不可用时**明文**存 `databases.ini`（600）；
  ② 只做**一个**「数据库」窗口（与代理管理器同一形态）；
  ③ 启动时**一次性**自动导入老的按会话连接（按内容去重、老条目**不删**，`[dbs] migrated=true`）；
  ④ **新建一律进全局清单**（老条目照旧可用）。
  ⇒ 实现性决定：`pw_src` 是密码来源的**唯一**依据（不跨源回退）；改名时密码在凭据库
  而读不出来 ⇒ **拒绝改名且不写盘**；迁移用一次性标记，不会复活；全局条目的口袋键
  是 `"g:"+name`（与老条目隔离）；`do_connect_inner` 在 `Global` 时**不读**按会话那份；
  连接动作唯一入口 `dbmgr::connect_entry`；`databases.ini` 全部走**原子写** `write_kf`
  （临时文件 ＋ 600 ＋ rename），老写路径也不会丢 `[dbs]`。
  ⇒ ⚠️ 实测得出的补充决定：**明文凭据库（`State::Plain`）在 `RealVault` 里要自动
  `vault::unlock("")`** —— `vault::put/get` 要求「已解锁」，连明文库也是；不这样做的话
  界面说「会存进凭据库」而实际退进明文，**自相矛盾**。加密库锁着时**绝不**自动解锁。
  ⇒ 本阶段**不发版、不打包、不安装**（用户拍板）。
  ⇒ ⚠️ **补（2026-12-11 晚）**：用户随后拍板「发版」⇒ **v0.9.15**（补丁号，
  用户在「补丁号 v0.9.15 / 新功能号 v0.10.0」之间选了补丁号）⇒ 版本号三处一致
  ＋ `cli_contract_check` 73 条全过 ＋ 发布说明按 `docs/发布说明/_模板.md` 写好
  ⇒ tag 推上去后 `release.yml` **一次全绿**（run 48813709008，**8 个资产**齐全）。

- 2026-12-13 **阶段 233：Linux / Windows 界面观感统一**（用户问「两个版本
  观感不一致能不能一致」⇒ 拍板「按建议来」⇒ 统一**应用层**观感，
  **不换 Linux 默认终端后端**）：
  ① **字体随包携带**（外部文件，**不用 `include_bytes!`** —— 会被库与 158 个
  example 重复链入，放大本仓库已经敏感的构建体积）；选 Noto Sans ＋ Noto Sans
  Mono ＋ Noto Sans CJK SC（**独立 TTF/OTF，不用 TTC/可变字体** ⇒ 避开
  DirectWrite 的集合下标差异）；**不裁字符集**（终端要显示任意汉字）。
  ② **固定主题写死字体族**；`System` 主题保留系统字体与系统图标
  （**不承诺**跨平台一致）；**新装默认浅色、老用户配置一字不改**。
  ③ **Linux 用 fontconfig 目录注入、Windows 用 Pango `add_font_file`**
  （Win32 后端走 DirectWrite，**没有「字体目录」概念**；且**不装进系统字体表**
  ⇒ 只在本进程可见）。`pango/v1_56` **只给 Windows 目标开**（Linux 上老发行版
  的 Pango 可能 < 1.55 ⇒ 开了会编不过）。
  ④ ⚠️ **图标主题名必须经 `GtkSettings` 设**：`gtk_icon_theme_set_theme_name()`
  对 display 的那个主题会 `assertion '!self->is_display_singleton' failed`
  （实测）⇒ 只能走 `gtk-icon-theme-name` 设置项；**搜索路径用
  `gtk_icon_theme_add_search_path()`（追加，不覆盖）**。
  ⑤ ⚠️ **不改 `XDG_DATA_DIRS`**：改它会**顶掉** Windows 上 GTK 自己算出来的
  前缀目录（`share/icons` 就在那儿）⇒ 系统的 Adwaita 反而找不到 ⇒
  图标全变缺图占位符。这条是**实测排除**的（原设计里写的是改环境变量）。
  ⑥ **随包图标主题只带用到的 93 个**（Adwaita 有 600+）＋ `Inherits=Adwaita`
  兜底；**8 个 Adwaita 压根没有的图标用语义相近的别名顶上**（查过 upstream
  gnome-icon-theme，最新版也没有 ⇒ 两个平台今天都是缺图占位符）。
  ⑦ **许可**：字体 SIL OFL 1.1；图标取 Adwaita 的 symbolic（**CC-BY-SA-3.0 或
  LGPL-3** ⇒ 选 LGPL-3 一支）⇒ `debian/copyright` 相应分段。
  ⑧ **验收口径**：同布局 / 同配色 / 同字体文件 / 同终端字体 / 同图标；
  允许文字边缘与系统缩放带来的轻微像素差异；**不做逐像素对拍**。
  ⇒ 本阶段**不发版、不打包、不安装**。
