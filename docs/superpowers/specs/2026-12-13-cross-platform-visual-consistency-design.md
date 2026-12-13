# Linux / Windows 界面观感统一设计

日期：2026-12-13  
状态：**已实现**（2026-12-13；用户 2026-12-13 拍板「按你的建议来」）

⚠️ **实施中相对本设计的两处修正**（实测得出，见文末「实施记录」）：
1. **图标主题不靠 `XDG_DATA_DIRS`**，改用 GTK 自己的
   `gtk_icon_theme_add_search_path()` ＋ `GtkSettings` 的 `gtk-icon-theme-name`
   （原设计 §4.3/§6.2 写的是环境变量 ⇒ 实测会顶掉 Windows 的前缀目录）。
2. **8 个 Adwaita 压根没有的图标**用语义相近的 Adwaita 图标顶上
   （原设计只说「随包的 Adwaita」⇒ 实际有缺口）。

## 1. 背景与目标

PuTTYPlus 两端共用 GTK4 控件树、主题令牌和大部分 CSS，但默认主题会读取系统颜色，界面和终端字体按平台选择，图标也可能来自不同主题。因此，同一逻辑界面在 Linux 与 Windows 上会出现字体、行盒、图标形状和颜色的细微差别。

目标是在**不改变产品布局与交互**的前提下，让两端固定浅色/深色主题使用同一套应用资源：

- 相同的控件结构、尺寸规则、配色、字体族、字号与图标；
- 相同的中英文默认终端字体；
- 所有正式发布形态都携带同一份视觉资源；
- 保留用户显式选择，不把“统一”变成强制覆盖。

不追求逐像素一致。字体抗锯齿、hinting、分数缩放取整、输入法候选窗、原生窗口装饰以及终端后端的光标/选区细节仍允许不同。

## 2. 已确认的边界

1. **Linux 默认终端后端不变**：有 libvte 时仍优先 VTE，Windows 仍使用 ghostty。本阶段只统一默认字体；强制两端使用 ghostty 是后续独立决定。
2. **保留“跟随系统”**：它继续使用系统颜色和系统界面字体，不承诺与其他平台一致。
3. **保留显式设置**：已有的主题、终端西文字体、终端汉字字体、终端字号、界面字号与密度均不改写；`PUTTYPLUS_FONT` 的覆盖优先级不变。
4. **不做逐像素对拍作为通过条件**：几何、资源身份和关键颜色严格检查；文字像素只做同平台防退化检查与容差复核。
5. 本阶段不更换 GTK 大版本，不重做页面，不统一终端转义行为，不处理与本任务无关的界面问题。

## 3. 总体方案

新增一个应用资源层，统一负责：

- 定位随包携带的字体与图标；
- 在创建控件前注册字体；
- 为固定主题选择统一界面字体与 Adwaita 图标；
- 给设置页、终端和冒烟测试提供同一份资源状态。

资源采用**外部文件**，不用 `include_bytes!` 内嵌整套 CJK 字体。后者会被库及大量 example 重复链入，进一步放大本仓库已经敏感的构建体积。

建议新增 `src/visual_assets.rs`（纯资源定位与状态）和 `src/platform/fonts.rs`（平台注册）；主题、终端和打包脚本只使用这里的常量与查询结果，不各自抄字体名或路径。

## 4. 同一份字体资源

### 4.1 字体清单

使用静态字重、SIL OFL 许可的 Noto 字体：

| 用途 | 字体族 | 文件 |
|---|---|---|
| 界面西文 | Noto Sans | Regular、Bold |
| 界面及终端汉字 | Noto Sans CJK SC | Regular、Bold |
| 终端西文及技术值 | Noto Sans Mono | Regular、Bold |

采用独立 TTF/OTF，不采用 TTC 或可变字体，避免 Windows DirectWrite/Pango 对集合下标和变量实例的额外差异。预计增加约 35 MB 未压缩资源，以实际入库文件为准；不为界面文案裁字符集，因为终端需要显示用户远程输出中的任意汉字。

汉字终端字体使用 Noto Sans CJK SC，而不是再携带一套 Mono CJK：ghostty 已有“汉字段横向拉满两格”的逻辑，VTE 也按终端格子布局。这样两端仍使用完全相同的字形，同时少带两张大字体。

### 4.2 来源与许可

- 在 `assets/fonts/` 入库上述 6 个文件。
- 用机器可读清单记录上游项目、**固定 commit/tag**、原始 URL、文件名和 SHA-256；构建期间不访问网络、不追 `main`。
- 同目录携带对应 OFL 许可与版权文本；`debian/copyright` 增加相应许可段。
- 提供资产校验脚本并接入 CI，防止缺文件、错版本或静默替换。

### 4.3 资源定位

所有包统一把资源放在 `share/puttyplus/` 下。运行时顺序：

1. `PUTTYPLUS_FONT_DIR`（显式诊断/测试覆盖；设置后不再偷偷换目录）；
2. 可执行文件相对路径 `../share/puttyplus/fonts`；
3. Linux tar 根目录形态的 `./share/puttyplus/fonts`；
4. 开发树回退 `CARGO_MANIFEST_DIR/assets/fonts`。

deb、绿色包和 Windows 安装包都可由第 2 条覆盖；Linux 两种 tar 由第 3 条覆盖；`release/puttyplus` 与 examples 在开发树由第 4 条覆盖。路径判定抽成可注入参数的纯函数，使 Windows 的目录形态能在 Linux 单测中验证。

图标使用同样的资源根：`share/puttyplus/icons`。Windows 不再从构建机的 `C:\gtk\share\icons` 取“碰巧那个版本”的图标，改从仓库的固定资源 staging。

## 5. 字体注册与失败回退

### Linux

在现有 `src/fontfix.rs` 的进程级 fontconfig 覆盖中加入应用字体目录，继续原样 include 用户底配置，且仍在 GTK 初始化前执行。

`PUTTYPLUS_CJK_HINTING=keep` 只关闭“中文禁 hinting”修正，**不应顺带禁用应用字体注册**。系统字体映射与用户 fontconfig 配置保持有效。

### Windows

已核实当前打包环境 gvsbuild 2026.10.0 使用 Pango 1.58.2：

- [gvsbuild 的 Pango 定义](https://raw.githubusercontent.com/wingtk/gvsbuild/2026.10.0/gvsbuild/projects/pango.py)
- [`pango_font_map_add_font_file` 接口，自 1.56 起可用](https://raw.githubusercontent.com/GNOME/pango/1.58.2/pango/pango-fontmap.h)
- [Win32 实现通过 DirectWrite 注册字体文件并刷新字体映射](https://raw.githubusercontent.com/GNOME/pango/1.58.2/pango/pangowin32-dwrite-fontmap.cpp)

在 GTK application 已初始化、但**尚未创建任何控件**时，对当前线程的 Cairo 默认 font map 逐文件调用 `pango_font_map_add_font_file`。这里使用小范围 FFI，不向 Windows 系统安装字体，也不需要 `AddFontResourceExW` 或额外 windows-sys GDI feature。

注册后不能只检查“字体族出现在列表里”。必须实际 `load_font`，从返回字体的 face/family 验证它来自刚注册的族，并检查代表性西文与汉字字形；随后用真实控件像素确认中文和西文都被绘制。

### 失败行为

- 每个文件记录加载结果与来源；失败只输出一条清晰诊断，不弹启动模态框。
- 资源缺失或注册失败时，程序继续运行，并退回该平台的系统字体；不声称视觉统一已生效。
- 测试模式暴露资源状态，供冒烟断言；负面对照把 `PUTTYPLUS_FONT_DIR` 指到空目录，必须观察到“未加载”，不能因机器上另装了 Noto 而假绿。
- 正式发布包把“六个字体和许可证全部存在”作为构建闸门，不让回退路径掩盖漏打包。

## 6. 主题、字体和图标的生效规则

### 6.1 默认主题

采用“**新安装默认固定浅色，已有配置不变**”：

- 没有 settings.ini：缺省主题为 `Light`；
- 已有 settings.ini 但没有 `ui/theme`：维持原来的 `System`，避免升级后无意改变老用户外观；
- 显式 `system/light/dark/contrast`：完全按用户选择；
- 不为实施默认值而重写用户配置文件。

`System` 保留现有行为：使用系统颜色、系统界面字体和系统图标主题，不参与跨平台一致性承诺。

### 6.2 固定主题

`Light`、`Dark`、`HighContrast` 共用现有 `Tokens`，并额外明确：

- 普通界面字体：`Noto Sans, Noto Sans CJK SC`；
- `.pp-mono` 等等宽场景：`Noto Sans Mono, Noto Sans CJK SC`；
- 图标主题：随包的 Adwaita；
- 现有字号、密度、行高、间距、圆角和颜色令牌不变。

字体规则放在主题骨架的公共段，等宽专属规则保持更高优先级；避免裸 `.view`、后代选择器误伤等既有 CSS 坑。切回 `System` 时恢复进入固定主题前的图标主题，不能永久改写系统外观偏好。

### 6.3 字号与 DPI

保留现有小/中/大三档界面字号。`density::apply_ui_font` 除了设置 `gtk-xft-dpi`，还通过同一个 Cairo 默认 font map 设置相同 DPI，避免 Windows 忽略 GTK 的 Xft 设置时三档字号失效。

验收以实际 Pango 行盒和控件几何为准，不以“写进了设置值”作为成功证据。终端字号仍按现有优先级计算，不新增第二套缩放系数。

## 7. 终端默认字体

未自定义字体时，两端统一为：

- 西文：`Noto Sans Mono`；
- 汉字：`Noto Sans CJK SC`；
- 字号：沿用现有默认值及会话/全局覆盖。

显式设置过的西文字体、汉字字体和 `PUTTYPLUS_FONT` 完全优先。注册失败才使用当前的平台候选列表回退。

保留 ghostty 的西文/汉字分段绘制，也保留 Linux 默认 VTE。此次不试图消除两个终端内核在 shaping、光标和选区上的所有差异，只保证默认字体文件、字号、格内汉字布局规则一致。

## 8. 打包与发布链路

所有路径都使用仓库内同一份 `assets/fonts/` 与 `assets/icons/`，不依赖构建机另装的 Noto、思源黑体或 Adwaita 版本。

| 形态 | 需要调整的位置 | 产物中的位置 |
|---|---|---|
| deb | `debian/rules`、`debian/copyright` | `/usr/share/puttyplus/{fonts,icons}` |
| Linux 主线 tar | `.github/workflows/release.yml` | `share/puttyplus/{fonts,icons}` |
| Linux 无 vte tar | 同上 | 同上 |
| Windows 安装包 | `ci-windows.yml`、`tools/win_installer.ps1`、`tools/windows-installer.iss` | `share/puttyplus/{fonts,icons}`，与 `bin` 同级 |
| 老系统绿色包 | `tools/build_green_bundle.py` 及启动配置 | `share/puttyplus/{fonts,icons}` |

打包检查必须验证资源数量、相对路径、许可证和 SHA-256。Windows 保留现有 `bin + share` 层级与图标缺失防护，但图标来源改为固定资产。绿色包不再优先从构建机复制 Noto/Source Han TTC。

本次实施只更新打包逻辑并做可行的归档内容检查；按项目规矩，不主动打 deb、不安装、不发版。

## 9. 验证与验收

### 9.1 自动检查

1. 纯逻辑单测：资源搜索顺序、Windows/Linux 相对路径、默认主题选择、字体优先级、失败回退；不创建 GTK 对象。
2. Linux GUI 冒烟：
   - 六个字体均注册成功，且实际 load 的 face/family 正确；
   - 普通中西文、等宽技术值、粗体都使用预期字体；
   - 固定浅色/深色的关键颜色令牌、图标主题与图标身份正确；
   - 三档界面字号确实改变 Pango 行盒与布局；
   - 空字体目录的负面对照必须失败；
   - 显式 System 与用户字体不被固定主题资源覆盖。
3. 终端 GUI 冒烟：VTE 与 ghostty 的默认描述一致；ghostty 汉字段仍有墨迹，西文段使用 Mono，换显式字体仍生效。
4. 打包资产检查：各归档/暂存目录六个字体、固定图标和许可证齐全；Windows CI 额外检查 Pango DLL 导出所需接口。
5. 既有闸门：`cargo test --lib`、完整且不截断的 `cargo check --examples`、`bash tools/win_cross_check.sh`、受影响的 GUI 冒烟与命令行契约检查。

所有测试使用临时 ini/cache/字体目录，不碰用户真实配置。新增 GUI 冒烟登记进 CI；GTK 断言不放 libtest。

### 9.2 视觉复核

在相同逻辑窗口尺寸、`scale=1`、固定浅/深主题下，复核：

- 欢迎页与连接列表；
- 终端 + SFTP；
- 容器列表及详情；
- 数据库工作台；
- 首选项与一个模态对话框。

每种页面覆盖三档界面字号；密度至少覆盖当前默认档和标准档。严格比较布局边界、行列尺寸、配色和图标身份；截图用于检查截断、错位、缺字与异常留白，不用逐像素相等判定跨平台通过。

### 9.3 Windows 验证边界

Windows CI 没有桌面会话，Linux 也不能替代真实 Win32/DirectWrite 渲染。自动检查可以验证编译、资源注册逻辑、安装包内容和 Linux 行为，但**真实 Windows 的字体加载、像素与交互仍需 Windows 真机验收**。

交付时必须列出真机检查项及结果；未跑真机前只能声明“实现与 Linux/CI 验证完成”，不能宣称“跨平台视觉验收已全部完成”。

## 10. 实施顺序

1. 固定字体/图标资产、来源、许可证与校验闸门。
2. 资源定位与 Linux fontconfig 注册，补纯逻辑及真实加载测试。
3. Windows Pango 注册、加载验证与跨目标编译检查。
4. 固定主题字体/图标、DPI 和默认主题规则。
5. 终端默认字体切换及 VTE/ghostty 回归。
6. 五种打包路径与绿色包统一资源。
7. 页面截图复核、全量测试、release 可执行文件与台账更新。

按“一个功能一个提交”拆分，不把未通过测试的代码提交进去。实现完成后出 `target/release/puttyplus` 与 `release/puttyplus`，再运行标准清理；不主动打 deb、安装或发版。

## 11. 后续可选项

- 是否让 Linux 也默认 ghostty，以进一步减少终端渲染差异；
- 是否提供“界面字体：统一 Noto / 跟随系统”的显式选择，而不只靠主题维度表达；
- 是否固定 GTK/Pango 的完整运行时版本，进一步消除 GTK 4.18 与 4.24 的内部差异。

这些都不属于本次交付范围。

---

## 12. 实施记录（2026-12-13）

### 12.1 修正一：图标主题的挂载方式

**原设计**：把资源根塞进 `XDG_DATA_DIRS` ⇒ GTK 在那儿找图标主题。

**实测不成立**：改 `XDG_DATA_DIRS` 会**顶掉** Windows 上 GTK 自己算出来的
前缀目录（`share/icons` 就在那儿，Adwaita 装在那儿）⇒ 系统的图标反而找不到
⇒ 图标全变缺图占位符（2026-11-20 用户报过的那个现象）。

**改成**：
1. `gtk_icon_theme_add_search_path(<随包图标目录>)` —— 是**追加**（实测），
   系统的目录仍然有效；
2. 主题名经 `GtkSettings` 的 `gtk-icon-theme-name` 设
   —— `gtk_icon_theme_set_theme_name()` 对 display 的那个主题会
   `assertion '!self->is_display_singleton' failed`（实测）。

### 12.2 修正二：8 个图标 Adwaita 没有

查过 upstream `gnome-icon-theme`（最新版的 Adwaita 也没有）：
`database` / `document-export` / `document-import` / `emblem-default` /
`emblem-synchronizing` / `go-right` / `media-playlist-start` / `text-html`
——⇒ **两个平台今天都是缺图占位符**（不是跨平台差异，是共同的坑）。

⇒ 用**语义相近的 Adwaita 图标**顶上（`tools/build_icon_theme.py` 的 `ALIASES`），
   顺带把这 8 个坑也填了。

### 12.3 实施中发现并补上的测试洞

反向验证时发现：原计划的断言只是「CSS 里含有那个字体族名」⇒
**字体族名写错也绿**（Pango 会静默回退）⇒ 补了两道：
① 族名必须在随包清单里（`visual_assets` 单测拿 `manifest.json` 当唯一事实来源）；
② 冒烟里 Pango **真的能取到**那几个族（不是「名字对得上」）。
