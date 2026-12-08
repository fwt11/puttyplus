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
- [x] 阶段 219：**补两条真·GUI 冒烟**（代理管理器每个按钮 ＋ 会话页代理栏）
      ⇒ 进 CI 的 GUI 冒烟名单 ⇒ 以后「点了会做事」的功能都有真·GUI 兜底
- [ ] 阶段 219：**发版 v0.9.12** ⇒ GitHub Release 应产出 6 个资产
      （两个 deb / 两个 tar.gz / Windows 安装包 / SHA256SUMS）

