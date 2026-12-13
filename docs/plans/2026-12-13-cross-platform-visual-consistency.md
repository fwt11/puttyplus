# Linux / Windows 界面观感统一 实施计划

> **For Claude:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task.

**Goal:** 让 PuTTYPlus 的 Linux 版与 Windows 版在**固定主题**下用同一套字体、同一套图标、同一套默认终端字体，消除「像两个软件」的观感差异。

**Architecture:** 新增 `src/visual_assets.rs`（纯资源定位 + 字体族常量）与 `src/platform/fonts.rs`（平台注册）。字体作为**外部文件**随包携带（`assets/fonts/`），Linux 走 fontconfig 目录注入、Windows 走 `pango_font_map_add_font_file`。固定主题在 CSS 里显式指定字体族与图标主题；`System` 主题保留原样（不参与一致性承诺）。

**Tech Stack:** Rust + GTK4 0.11（gtk4-rs）/ pango 0.22 / fontconfig / Inno Setup / debhelper / GitHub Actions。

**设计文档：** `docs/superpowers/specs/2026-12-13-cross-platform-visual-consistency-design.md`

**实施结果（2026-12-13）**：Task 1–10 全部完成。两处与本计划不同（实测修正）：
① 图标主题**不**用 `XDG_DATA_DIRS`，改用 GTK 的 `add_search_path` ＋
`GtkSettings`（理由见设计文档 §12.1）；② 8 个 Adwaita 没有的图标用**别名**
顶上（§12.2）。⚠️ **Windows 真机验收未做**（CI 无桌面会话）。

---

## 背景速览（给零上下文的执行者）

当前两端共用 GTK4 控件树、主题令牌与 CSS，但有四处分叉：

1. 默认主题读系统 GTK 颜色 ⇒ 配色随系统变。
2. 界面**字体族**没定死 ⇒ 由 Pango 按系统回退 ⇒ 字宽、行高、换行全不同。
3. 终端**默认字体**按平台各挑各的（Windows = Cascadia/Consolas，Linux = Monospace；汉字 Windows = 微软雅黑）。
4. **图标主题**由系统决定（Windows 包里是 gvsbuild 附带的 Adwaita，Linux 是发行版的）。

本计划只统一**应用层**（第 1～4 条），不换 Linux 默认终端后端（仍优先 VTE），不做逐像素对拍。

## 全局约定

- **一个功能一个提交**；每步提交前必须跑过该步的验证命令。
- **不主动打 deb、不安装、不发版**（项目规矩）。
- 所有测试用临时目录，不碰用户真实配置。
- 单测里**绝不 `gtk::init()`**（Windows CI 会死锁，见 `src/density.rs:838` 注释）；GTK 相关断言放 `examples/` 冒烟。
- 台账更新：`AGENTS.md` + `session-trail/{PROJECT,TASKS,DECISIONS}.md` + `RESUME.md`。

## 资产来源（固定，不追 main）

| 文件 | 上游 | 用途 |
|---|---|---|
| `NotoSans-Regular.ttf` / `NotoSans-Bold.ttf` | `notofonts/notofonts.github.io` → `fonts/NotoSans/hinted/ttf/` | 界面西文 |
| `NotoSansMono-Regular.ttf` / `NotoSansMono-Bold.ttf` | 同上 → `fonts/NotoSansMono/hinted/ttf/` | 终端西文/等宽 |
| `NotoSansCJKsc-Regular.otf` / `NotoSansCJKsc-Bold.otf` | `notofonts/noto-cjk` → `Sans/OTF/SimplifiedChinese/` | 界面 + 终端汉字 |

许可：SIL OFL 1.1 ⇒ `assets/fonts/OFL.txt` + `debian/copyright` 加一段。
清单：`assets/fonts/manifest.json`（每个文件记 `url` / `sha256` / `bytes` / `family` / `style`）。

---

### Task 1: 字体资产入库 + 校验闸门

**Files:**
- Create: `assets/fonts/{NotoSans-Regular.ttf,NotoSans-Bold.ttf,NotoSansMono-Regular.ttf,NotoSansMono-Bold.ttf,NotoSansCJKsc-Regular.otf,NotoSansCJKsc-Bold.otf}`
- Create: `assets/fonts/OFL.txt`
- Create: `assets/fonts/manifest.json`
- Create: `assets/fonts/README.md`
- Create: `tools/check_assets.py`

**Step 1: 写校验脚本（先写测试）**

`tools/check_assets.py`：
- 读 `assets/fonts/manifest.json`；
- 对每个条目算 SHA-256，与清单比对；大小也比；
- 校验 `OFL.txt` 存在且非空；
- 校验清单里的 6 个字体文件**全部存在**；
- 缺文件/哈希不符 ⇒ 打印清单式错误并 `exit 1`。

**Step 2: 运行脚本，确认它失败（资产还没下载）**

Run: `python3 tools/check_assets.py`
Expected: 非零退出，提示缺文件。

**Step 3: 下载字体并生成清单**

```bash
cd /home/fwt/orca/workspaces/putty/goldeye
mkdir -p assets/fonts
B=https://raw.githubusercontent.com/notofonts/notofonts.github.io/main/fonts
C=https://raw.githubusercontent.com/notofonts/noto-cjk/main/Sans/OTF/SimplifiedChinese
curl -fsSL "$B/NotoSans/hinted/ttf/NotoSans-Regular.ttf"       -o assets/fonts/NotoSans-Regular.ttf
curl -fsSL "$B/NotoSans/hinted/ttf/NotoSans-Bold.ttf"          -o assets/fonts/NotoSans-Bold.ttf
curl -fsSL "$B/NotoSansMono/hinted/ttf/NotoSansMono-Regular.ttf" -o assets/fonts/NotoSansMono-Regular.ttf
curl -fsSL "$B/NotoSansMono/hinted/ttf/NotoSansMono-Bold.ttf"    -o assets/fonts/NotoSansMono-Bold.ttf
curl -fsSL "$C/NotoSansCJKsc-Regular.otf"                       -o assets/fonts/NotoSansCJKsc-Regular.otf
curl -fsSL "$C/NotoSansCJKsc-Bold.otf"                          -o assets/fonts/NotoSansCJKsc-Bold.otf
curl -fsSL "https://raw.githubusercontent.com/notofonts/notofonts.github.io/main/LICENSE" -o assets/fonts/OFL.txt
```

`manifest.json` 由脚本生成（避免手写哈希写错）：

```bash
python3 - <<'PY'
import hashlib, json, pathlib
d = pathlib.Path("assets/fonts")
src = {
 "NotoSans-Regular.ttf":      ("Noto Sans", "Regular", "https://raw.githubusercontent.com/notofonts/notofonts.github.io/main/fonts/NotoSans/hinted/ttf/NotoSans-Regular.ttf"),
 "NotoSans-Bold.ttf":         ("Noto Sans", "Bold",    "https://raw.githubusercontent.com/notofonts/notofonts.github.io/main/fonts/NotoSans/hinted/ttf/NotoSans-Bold.ttf"),
 "NotoSansMono-Regular.ttf":  ("Noto Sans Mono", "Regular", "https://raw.githubusercontent.com/notofonts/notofonts.github.io/main/fonts/NotoSansMono/hinted/ttf/NotoSansMono-Regular.ttf"),
 "NotoSansMono-Bold.ttf":     ("Noto Sans Mono", "Bold",    "https://raw.githubusercontent.com/notofonts/notofonts.github.io/main/fonts/NotoSansMono/hinted/ttf/NotoSansMono-Bold.ttf"),
 "NotoSansCJKsc-Regular.otf": ("Noto Sans CJK SC", "Regular", "https://raw.githubusercontent.com/notofonts/noto-cjk/main/Sans/OTF/SimplifiedChinese/NotoSansCJKsc-Regular.otf"),
 "NotoSansCJKsc-Bold.otf":    ("Noto Sans CJK SC", "Bold",    "https://raw.githubusercontent.com/notofonts/noto-cjk/main/Sans/OTF/SimplifiedChinese/NotoSansCJKsc-Bold.otf"),
}
out = []
for name, (fam, style, url) in src.items():
    b = (d / name).read_bytes()
    out.append({"file": name, "family": fam, "style": style, "url": url,
                "bytes": len(b), "sha256": hashlib.sha256(b).hexdigest()})
(d / "manifest.json").write_text(json.dumps({"license": "SIL OFL 1.1", "fonts": out}, indent=2, ensure_ascii=False) + "\n")
PY
```

**Step 4: 跑校验脚本，确认通过**

Run: `python3 tools/check_assets.py`
Expected: 退出码 0，打印 6 个字体全部 OK。

**Step 5: `assets/fonts/README.md`**

写清：这些字体为什么进仓库、来源 URL、许可、怎么更新（改 URL + 重跑清单生成）、**不要**手工改哈希。

**Step 6: 提交**

```bash
git add assets/fonts tools/check_assets.py
git commit -m "入库随包字体（Noto Sans / Sans Mono / Sans CJK SC）与校验闸门"
```

---

### Task 2: 资源定位层 `src/visual_assets.rs`

**Files:**
- Create: `src/visual_assets.rs`
- Modify: `src/lib.rs`（加 `pub mod visual_assets;`）

**Step 1: 写失败的测试**

```rust
// src/visual_assets.rs
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 环境变量优先() { /* PUTTYPLUS_FONT_DIR 指向的目录排最前 */ }

    #[test]
    fn windows_目录形态_从_exe_的上一级找_share() {
        // exe = C:\Program Files\PuTTYPlus\bin\puttyplus.exe
        // ⇒ 字体在 C:\Program Files\PuTTYPlus\share\puttyplus\fonts
    }

    #[test]
    fn linux_tar_形态_从_exe_同级的_share_找() {
        // exe = ./puttyplus ⇒ ./share/puttyplus/fonts
    }

    #[test]
    fn 开发树_回退到_仓库里的_assets_fonts() { /* CARGO_MANIFEST_DIR */ }
}
```

**Step 2: 运行确认失败**

Run: `cargo test --lib visual_assets`
Expected: 编译失败（模块还不存在）。

**Step 3: 实现**

```rust
//! 随包携带的视觉资源（字体 / 图标）定位。
//!
//! **纯逻辑**：所有路径判定都写成「输入 exe 路径 + 环境变量 ⇒ 输出候选目录」
//! 的纯函数 ⇒ Windows 的目录形态能在 Linux 上单测。

/// 环境变量名（显式覆盖，给测试与排障用）。
pub const ENV_FONT_DIR: &str = "PUTTYPLUS_FONT_DIR";
pub const ENV_ICON_DIR: &str = "PUTTYPLUS_ICON_DIR";

/// 随包资源的**固定子路径**（相对资源根）。
pub const RES_SUBDIR: &str = "puttyplus";

/// 界面西文 + 汉字字体族（固定主题用）。
pub const UI_FAMILY: &str = "Noto Sans, Noto Sans CJK SC";
/// 等宽场景（`.pp-mono`）字体族。
pub const MONO_FAMILY: &str = "Noto Sans Mono, Noto Sans CJK SC";

/// 字体文件名（六个，与 `assets/fonts/manifest.json` 一致）。
pub const FONT_FILES: [&str; 6] = [
    "NotoSans-Regular.ttf", "NotoSans-Bold.ttf",
    "NotoSansMono-Regular.ttf", "NotoSansMono-Bold.ttf",
    "NotoSansCJKsc-Regular.otf", "NotoSansCJKsc-Bold.otf",
];

/// 从 exe 路径推出「资源根」的候选目录（**纯函数**）。
pub fn bundle_roots_from(exe: Option<&std::path::Path>) -> Vec<std::path::PathBuf> { /* … */ }

/// 字体目录候选（按优先级）。
pub fn font_dir_candidates(exe: Option<&std::path::Path>, env: Option<&std::ffi::OsStr>) -> Vec<std::path::PathBuf> { /* … */ }
```

优先级（与设计文档 §4.3 一致）：
1. `PUTTYPLUS_FONT_DIR`（设了就**不再**换目录）；
2. `<exe 上一级>/share/puttyplus/fonts`（Windows 安装包形态：`bin\` 与 `share\` 同级）；
3. `<exe 同级>/share/puttyplus/fonts`（Linux tar 形态）；
4. `<CARGO_MANIFEST_DIR>/assets/fonts`（开发树）。

**Step 4: 跑测试确认通过**

Run: `cargo test --lib visual_assets`
Expected: 全绿。

**Step 5: 提交**

```bash
git add src/visual_assets.rs src/lib.rs
git commit -m "新增视觉资源定位层（字体/图标的路径判定是纯函数，可在 Linux 上测 Windows 形态）"
```

---

### Task 3: Linux 侧字体注册（fontconfig 目录注入）

**Files:**
- Modify: `src/fontfix.rs`

**Step 1: 写失败的测试**

```rust
#[test]
fn 覆盖文件_含_应用字体目录() {
    let xml = override_xml_with_dirs(
        Path::new("/etc/fonts/fonts.conf"),
        &[PathBuf::from("/opt/pp/share/puttyplus/fonts")],
    );
    assert!(xml.contains("<dir>/opt/pp/share/puttyplus/fonts</dir>"));
    // 底配置仍要原样 include
    assert!(xml.contains(r#"<include ignore_missing="yes">/etc/fonts/fonts.conf</include>"#));
}

#[test]
fn 没有字体目录时_覆盖文件不变() {
    let xml = override_xml_with_dirs(Path::new("/etc/fonts/fonts.conf"), &[]);
    assert!(!xml.contains("<dir>"));
}
```

**Step 2: 运行确认失败**

Run: `cargo test --lib fontfix`
Expected: 编译失败（`override_xml_with_dirs` 不存在）。

**Step 3: 实现**

- 把 `override_xml(base)` 改成 `override_xml_with_dirs(base, dirs)`，`override_xml` 保留为 `&[]` 的薄封装（不破坏现有调用点）。
- 在 `<fontconfig>` 里、`<include>` 之后，追加每个目录的 `<dir>…</dir>`。
- `install()` 里算出应用字体目录（`visual_assets::font_dir_candidates` 第一个**真实存在**的目录），一起传进去。
- ⚠️ `PUTTYPLUS_CJK_HINTING=keep` 的早退**保持不变**（它只关「中文禁 hinting」修正，不影响字体目录注入）。

**Step 4: 跑测试确认通过 + 行为级验证**

Run: `cargo test --lib fontfix`
Expected: 全绿（含原有的行为级 fontconfig 测试）。

行为级验证（手工，确认 fontconfig 真能命中随包字体）：
```bash
python3 tools/check_assets.py >/dev/null
fc-cache -f assets/fonts           # 生成缓存（可选）
FONTCONFIG_FILE=/tmp/pp-fc.conf fc-match "Noto Sans"
```
（实现后由 `src/fontfix.rs` 生成该 conf；用 `PUTTYPLUS_FONT_DIR=assets/fonts` 跑一次程序，进程内 `fc-match` 应命中 `assets/fonts/NotoSans-Regular.ttf`。）

**Step 5: 提交**

```bash
git add src/fontfix.rs
git commit -m "Linux 侧把随包字体目录注入 fontconfig（应用字体真的能被 Pango 找到）"
```

---

### Task 4: Windows 侧字体注册（Pango `add_font_file`）

**Files:**
- Create: `src/platform/fonts.rs`
- Modify: `src/platform/mod.rs`（加 `pub mod fonts;`）
- Modify: `Cargo.toml`（`[target.'cfg(windows)'.dependencies]` 加 `pango = { version = "0.22", features = ["v1_56"] }`）

**Step 1: 写失败的测试（跨平台可测的部分）**

```rust
// src/platform/fonts.rs
#[cfg(test)]
mod tests {
    #[test]
    fn 字体清单_与_资源层一致() {
        assert_eq!(crate::visual_assets::FONT_FILES.len(), 6);
    }

    #[test]
    fn 注册结果_逐文件记录成功与失败() { /* 用临时目录里的假文件 ⇒ 失败 */ }
}
```

**Step 2: 运行确认失败**

Run: `cargo test --lib platform::fonts`
Expected: 编译失败。

**Step 3: 实现**

```rust
//! 平台相关的**字体注册**。
//!
//! - Linux：fontconfig 目录注入（见 `crate::fontfix`）—— 这里只做「查目录」。
//! - Windows：Pango 的字体映射没有「目录」概念 ⇒ 逐文件调
//!   `pango_font_map_add_font_file`（Pango ≥ 1.56；Windows 包里的
//!   Pango 是 1.58.2 ⇒ 可用）。

/// 注册结果（每个文件一行）。
#[derive(Debug, Clone)]
pub struct Registered {
    pub file: String,
    pub ok: bool,
    pub error: Option<String>,
}

/// 找一个**能用**的字体映射（GTK 用的就是它）。
fn default_font_map() -> Option<gtk::pango::FontMap> {
    // ⚠️ 用控件的 Pango context ⇒ 拿到的就是 GTK 渲染文字用的那个映射。
    let probe = gtk::Label::new(None);
    let ctx = probe.create_pango_context();
    ctx.font_map()
}

/// 把字体文件逐个注册进当前线程的字体映射。
#[cfg(windows)]
pub fn register_files(files: &[std::path::PathBuf]) -> Vec<Registered> {
    let Some(map) = default_font_map() else { return files.iter().map(|f| Registered{ file: f.display().to_string(), ok: false, error: Some("拿不到字体映射".into()) }).collect() };
    files.iter().map(|f| match map.add_font_file(f) {
        Ok(()) => Registered { file: f.display().to_string(), ok: true, error: None },
        Err(e) => Registered { file: f.display().to_string(), ok: false, error: Some(e.to_string()) },
    }).collect()
}

/// Linux 上什么都不用做（fontconfig 那条路）。
#[cfg(not(windows))]
pub fn register_files(_files: &[std::path::PathBuf]) -> Vec<Registered> { Vec::new() }
```

**Step 4: 跑测试 + Windows 交叉编译检查**

Run: `cargo test --lib platform::fonts` → 全绿。
Run: `bash tools/win_cross_check.sh` → 通过（这一步会真正编译 Windows 目标 ⇒ 能验出 `pango/v1_56` 的特性接线对不对）。

**Step 5: 提交**

```bash
git add src/platform/fonts.rs src/platform/mod.rs Cargo.toml Cargo.lock
git commit -m "Windows 侧用 Pango 的 add_font_file 注册随包字体（不进系统字体表，只在本进程可见）"
```

---

### Task 5: 固定主题用随包字体 + 新装默认浅色

**Files:**
- Modify: `src/theme.rs`
- Modify: `src/settings.rs`（暴露「settings.ini 是否存在」）
- Modify: `src/main.rs`（启动顺序：先注册字体，再建界面）

**Step 1: 写失败的测试**

`src/theme.rs`：
```rust
#[test]
fn 固定主题的_css_里_有_明确的字体族() {
    for t in [Theme::Light, Theme::Dark, Theme::HighContrast] {
        let css = css_text(t).expect("固定主题有 CSS");
        assert!(css.contains(crate::visual_assets::UI_FAMILY), "{t:?} 缺界面字体族");
        assert!(css.contains(crate::visual_assets::MONO_FAMILY), "{t:?} 缺等宽字体族");
    }
}

#[test]
fn 跟随系统_不注入字体族() {
    // System 主题不承诺一致 ⇒ 不该被固定字体污染
}
```

`src/settings.rs`：
```rust
#[test]
fn settings_不存在_与_存在但没主题_要能区分() {
    // 纯函数版本：fn theme_default(has_settings_file: bool, saved: Option<&str>) -> Theme
}
```

**Step 2: 运行确认失败**

Run: `cargo test --lib theme::` / `cargo test --lib settings::`
Expected: 新测试红。

**Step 3: 实现**

1. `theme.rs` 的 `BASE` 骨架**公共段**加：

```css
/* ⚠️ 固定主题：界面字体**写死**为随包的那一套（跨平台观感一致的关键）。
   放在公共段 ⇒ 三套固定主题共用；`.pp-mono` 那条保持更高特异度。 */
window, .background, label, button, entry, textview, treeview { font-family: Noto Sans, Noto Sans CJK SC; }
.pp-mono, .pp-key { font-family: Noto Sans Mono, Noto Sans CJK SC; }
```
   ⚠️ 现有 `.pp-mono { font-family: monospace; }` 与 `font-family: monospace` 的规则要一起改掉（`monospace` 会落到平台的等宽字体 ⇒ 两端不一致）。

2. `settings.rs` 加：
```rust
/// 配置文件**存不存在**（新装 vs 老用户）。
pub fn settings_file_exists() -> bool { path().is_file() }
```

3. `theme.rs` 的 `saved_theme()` 改成：
```rust
fn saved_theme() -> Theme {
    match crate::settings::get_str_opt("ui", "theme") {
        Some(v) => Theme::parse(&v),
        // ⚠️ **没有 settings.ini ⇒ 全新安装 ⇒ 默认固定浅色**（跨平台一致）。
        //    已有配置文件但没存过主题 ⇒ 老用户 ⇒ 维持「跟随系统」，不改他的观感。
        None => if crate::settings::settings_file_exists() { Theme::System } else { Theme::Light },
    }
}
```
   ⚠️ `get_str_opt` 语义要确认是「键不存在 ⇒ None」（见 `src/density.rs:665` 的用法）。

4. `main.rs`：`connect_activate` 开头（**建任何控件之前**）调用字体注册：
```rust
// ⚠️ **必须在建任何控件之前**注册随包字体（否则首帧用的是系统字体）。
crate::visual_assets::install_fonts();
```

**Step 4: 跑测试确认通过**

Run: `cargo test --lib` → 全绿（1144 + 新增）。

**Step 5: 提交**

```bash
git add src/theme.rs src/settings.rs src/main.rs src/visual_assets.rs
git commit -m "固定主题写死随包字体族；全新安装默认浅色主题（老用户观感不动）"
```

---

### Task 6: 终端默认字体统一

**Files:**
- Modify: `src/termview/mod.rs`

**Step 1: 写失败的测试**

```rust
#[test]
fn 终端默认西文是_随包的_Noto_Sans_Mono() {
    // ⚠️ 这是**纯逻辑**版本：注册成功 ⇒ 用 Noto Sans Mono；
    //    没注册成功 ⇒ 退回平台候选列表（老行为）。
    assert_eq!(default_latin_family_with(true), "Noto Sans Mono");
    assert_eq!(default_latin_family_with(false), platform_default_latin_family());
}

#[test]
fn 终端默认汉字是_随包的_Noto_Sans_CJK_SC() {
    assert_eq!(default_cjk_family_with(true), Some("Noto Sans CJK SC".to_string()));
}
```

**Step 2: 运行确认失败**

Run: `cargo test --lib termview`
Expected: 红。

**Step 3: 实现**

- 把 `default_latin_family()` / `default_cjk_family()` 拆成「带 `bundled: bool` 参数的纯函数」＋「读注册状态的包装」。
- `bundled = visual_assets::ui_fonts_registered()`（Linux 看 fontconfig 里能不能找到、Windows 看注册结果）。
- ⚠️ **用户显式设置过的字体优先**（`term_font_family()` / `term_font_cjk()` 已在更上层判定，这里不动）。

**Step 4: 跑测试确认通过 + 终端冒烟**

Run: `cargo test --lib termview` → 全绿。
Run: `cargo run --example ghostty_cjk_font_smoke`（需 ghostty 特性 + 显示）→ 通过。

**Step 5: 提交**

```bash
git add src/termview/mod.rs
git commit -m "终端默认字体统一为随包的 Noto Sans Mono + Noto Sans CJK SC"
```

---

### Task 7: 图标主题统一

**Files:**
- Create: `assets/icons/PuttyPlus/index.theme`
- Create: `assets/icons/PuttyPlus/symbolic/actions/*.svg`（93 个）
- Create: `tools/build_icon_theme.py`（从系统 Adwaita 抽取 + 生成 index.theme）
- Modify: `src/visual_assets.rs`（图标目录定位 + `gtk-icon-theme-name` 设置）

**Step 1: 写失败的测试**

```rust
#[test]
fn 图标主题_名字_固定() {
    assert_eq!(crate::visual_assets::ICON_THEME_NAME, "PuttyPlus");
}

#[test]
fn 用到的图标_都在_随包图标主题里() {
    // 用 `tools/build_icon_theme.py` 产出的清单（`assets/icons/manifest.txt`）
    // 对照源码里出现的全部 `-symbolic` 名字 ⇒ 一个都不能缺。
}
```

**Step 2: 运行确认失败**

Run: `cargo test --lib visual_assets`
Expected: 红。

**Step 3: 实现**

- `tools/build_icon_theme.py`：扫描 `src/**/*.rs` 里所有 `"...-symbolic"` 名字 → 从 `/usr/share/icons/Adwaita/symbolic/**` 拷对应 SVG → 写 `assets/icons/PuttyPlus/symbolic/actions/` ＋ 生成 `index.theme`（`Inherits=Adwaita,hicolor`）＋ `assets/icons/manifest.txt`。
- `visual_assets.rs`：
  - `ICON_THEME_NAME = "PuttyPlus"`；
  - 启动时（GTK 初始化后、建控件前）把图标资源根塞进 `XDG_DATA_DIRS`（**在 GTK 初始化之前**改环境变量才有效 ⇒ 放到 `main.rs` 的 `fontfix::install()` 旁边）；
  - 设置 `GtkSettings::gtk-icon-theme-name = "PuttyPlus"`。
- ⚠️ `System` 主题下**不**改图标主题（跟系统一致）。

**Step 4: 跑测试 + 视觉抽查**

Run: `cargo test --lib visual_assets` → 全绿。
Run: `cargo run --example visual_assets_smoke`（Task 9 建的冒烟）→ 通过。

**Step 5: 提交**

```bash
git add assets/icons tools/build_icon_theme.py src/visual_assets.rs src/main.rs
git commit -m "随包图标主题（93 个 symbolic 图标固定成一份）+ 固定主题下固定图标主题"
```

---

### Task 8: 打包链路（5 种形态）

**Files:**
- Modify: `debian/rules`、`debian/copyright`
- Modify: `.github/workflows/release.yml`（Linux 主线 tar + 无 vte tar）
- Modify: `.github/workflows/ci-windows.yml`（Windows staging）
- Modify: `tools/windows-installer.iss`、`tools/win_installer.ps1`
- Modify: `tools/build_green_bundle.py`

**统一约定**：所有包把资源放在 **`share/puttyplus/`**：
- `share/puttyplus/fonts/`（6 个字体 + `OFL.txt` + `manifest.json`）
- `share/puttyplus/icons/`（图标主题）

运行时定位见 Task 2：`<exe 上一级>/share/puttyplus/fonts`（Windows：`bin\` 与 `share\` 同级）、`<exe 同级>/share/puttyplus/fonts`（Linux tar）、`<exe 同级>/share/puttyplus/fonts`（deb：exe 在 `/usr/bin`，资源在 `/usr/share` ⇒ 走「开发树/绝对路径」兜底 ⇒ **deb 需要额外一条规则**：`<exe 同级>/../share/puttyplus/fonts`）。

⇒ Task 2 的候选顺序要补上 `../share/puttyplus/fonts`（相对 exe 同级的上一级）—— 这条同时覆盖 deb（`/usr/bin/../share`）与 Windows（`bin/../share`）。

**Step 1: debian/rules**

在 `override_dh_auto_install` 里加：
```make
	install -d debian/puttyplus/usr/share/puttyplus/fonts
	install -m 0644 assets/fonts/*.ttf assets/fonts/*.otf assets/fonts/OFL.txt assets/fonts/manifest.json \
		debian/puttyplus/usr/share/puttyplus/fonts/
	install -d debian/puttyplus/usr/share/puttyplus/icons
	cp -r assets/icons/PuttyPlus debian/puttyplus/usr/share/puttyplus/icons/
```

`debian/copyright` 追加 Noto 字体段（SIL OFL 1.1）。

**Step 2: release.yml（Linux tar）**

打 tar 前把 `assets/fonts` + `assets/icons` 拷进暂存目录的 `share/puttyplus/`；并在「核对资产齐全」那一步加断言：tar 内 `share/puttyplus/fonts` 有 6 个字体文件。

**Step 3: ci-windows.yml + iss + win_installer.ps1**

- staging 时把仓库里的 `assets/fonts` / `assets/icons` 拷到 `release-windows\share\puttyplus\`；
- `windows-installer.iss` 的 `[Files]` 加一条：
  `Source: "{#StageDir}\share\puttyplus\*"; DestDir: "{app}\share\puttyplus"; Flags: ignoreversion recursesubdirs createallsubdirs`
- staging 自检加：字体文件 ≥ 6。

**Step 4: build_green_bundle.py**

- 改成从仓库 `assets/` 拷（不再从构建机找 `NotoSansCJK-*.ttc` / 思源黑体 TTC）；
- 保留它自己的 `etc/fonts/fonts.conf`（它指向 bundle 内的字体目录）—— 但要**额外**把 `share/puttyplus/fonts` 也加进 `<dir>`。

**Step 5: 验证**

- `bash -n tools/build_green_bundle.py`（语法）+ 干跑一次看目录结构；
- deb：只做 `dpkg-buildpackage` 的**目录装配**检查（不真打 deb，按项目规矩），或用 `debian/rules override_dh_auto_install` 的等价命令手跑一遍核对文件落位；
- CI 里的检查由工作流跑。

**Step 6: 提交**

```bash
git add debian/ .github/workflows/ tools/
git commit -m "五种打包形态统一携带随包字体与图标资源"
```

---

### Task 9: 验证

**Files:**
- Create: `examples/visual_assets_smoke.rs`
- Modify: `Cargo.toml`（登记 example）
- Modify: `.github/workflows/ci.yml`（登记冒烟）

**Step 1: 写冒烟**

`examples/visual_assets_smoke.rs` 断言：
1. 随包字体目录**存在**，6 个字体文件齐全；
2. 每个字体**真的能加载**：`pango` 的字体映射里能 `load_font` 出对应族（用 `FontMap::family()` / `Context::font_map()`），且字体的 `family()` 与期望一致；
3. 代表性西文字符（`A`）与汉字（`中`）都能取到字形（`Font::get_glyph` 非 0）；
4. **负面对照**：把 `PUTTYPLUS_FONT_DIR` 指到空目录 ⇒ 必须观察到「未加载」（不能因为本机装了 Noto 就假绿）——这条要在**独立进程**里跑（环境变量在进程启动时读）；
5. 固定浅色/深色主题下：关键颜色令牌取到预期值；图标主题名是 `PuttyPlus`；抽查几个图标 `has_icon` 为真；
6. 三档界面字号确实改变 Pango 行盒高度。

**Step 2: 跑冒烟**

Run: `cargo run --example visual_assets_smoke`
Expected: 每项打印 OK，全部通过。

**Step 3: 反向验证（规则 11：必须证明测试能抓错）**

- 把 `UI_FAMILY` 改成不存在的族 ⇒ 冒烟**必须红**；
- 把字体目录指向空目录 ⇒ 冒烟**必须红**；
- 恢复后再跑一次 ⇒ 绿。

**Step 4: 跑既有闸门**

```bash
cargo test --lib
cargo check --examples 2>&1 | tail -20      # 必须完整、不截断
bash tools/win_cross_check.sh
bash tools/cli_contract_check.sh
```

**Step 5: 登记进 CI**

`.github/workflows/ci.yml` 的 GUI 冒烟清单里加 `visual_assets_smoke`。

**Step 6: 提交**

```bash
git add examples/visual_assets_smoke.rs Cargo.toml .github/workflows/ci.yml
git commit -m "新增视觉资源冒烟（字体真加载、图标主题、字号档位、负面对照）并登记进 CI"
```

---

### Task 10: 交付与台账

**Files:**
- Modify: `AGENTS.md`、`session-trail/PROJECT.md`、`session-trail/TASKS.md`、`session-trail/DECISIONS.md`、`RESUME.md`
- Modify: `docs/跨平台-构建说明.md`（写清随包资源的位置与更新方式）

**Step 1: 构建产物**

```bash
cargo build --release
cp target/release/puttyplus release/puttyplus
```

**Step 2: 清理**

按项目标准清理（`tools/clean_build.sh` 的口径）。

**Step 3: 台账**

- `AGENTS.md`：新增一节「跨平台视觉统一（阶段 233）」，写清四件事：字体随包、图标主题随包、新装默认浅色、终端默认字体；
- `session-trail/*`：记决策与取舍；
- `RESUME.md`：写当前状态与「Windows 真机仍需验收」的提醒。

**Step 4: 提交**

```bash
git add -A
git commit -m "台账：跨平台视觉统一落地（阶段 233）"
```

---

## 验收口径（交付时必须逐条回答）

1. 两端固定浅色/深色主题下，界面字体族**都是** `Noto Sans` + `Noto Sans CJK SC`？
2. 两端终端默认西文**都是** `Noto Sans Mono`、汉字**都是** `Noto Sans CJK SC`？
3. 两端图标**都是** `PuttyPlus` 主题里的同一批 SVG？
4. 全新安装默认浅色；老用户配置**一字未改**？
5. 五种打包形态**都**携带这 6 个字体 + 图标主题 + 许可证？
6. Windows **真机**是否已验收？—— **未跑真机前只能声明「实现 + Linux/CI 验证完成」**。
