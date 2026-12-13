//! 随包携带的**视觉资源**（字体 / 图标）定位与注册。
//!
//! ## 为什么要有这一层
//!
//! 「Linux 与 Windows 界面观感一致」这件事，落到代码上就是一句话：
//! **两端必须用同一份字体文件、同一批图标**。只要还依赖系统字体、
//! 系统图标主题，字宽、行高、字形、图标形状就必然随系统变。
//!
//! ⇒ 资源**随包携带**（`assets/fonts/`、`assets/icons/`），
//!   由本模块统一定位、统一注册；**其它模块不许自己抄字体名或路径**。
//!
//! ## 目录形态（所有打包形态统一）
//!
//! ```text
//! <prefix>/share/puttyplus/fonts/     6 个字体 + OFL.txt + manifest.json
//! <prefix>/share/puttyplus/icons/     图标主题 PuttyPlus/
//! ```
//!
//! | 形态 | exe | 资源 | 命中哪条规则 |
//! |---|---|---|---|
//! | Windows 安装包 | `<prefix>\bin\puttyplus.exe` | `<prefix>\share\puttyplus\…` | `<exe 目录>/../share` |
//! | Linux 主线 tar | `./puttyplus` | `./share/puttyplus/…` | `<exe 目录>/share` |
//! | deb | `/usr/bin/puttyplus` | `/usr/share/puttyplus/…` | `<exe 目录>/../share` |
//! | 绿色包 | `./puttyplus` | `./share/puttyplus/…` | `<exe 目录>/share` |
//! | 开发树 / examples | `target/debug/examples/x` | `assets/fonts` | 仓库回退 |
//!
//! ## 为什么要写成**纯函数**
//!
//! Windows 的目录形态（`bin\` 与 `share\` 同级）在 Linux 上**根本不存在**
//! ⇒ 直接写 `std::fs` 探测的代码没法在 Linux 上测 ⇒ 只能把「输入 exe 路径
//! ⇒ 输出候选目录」写成纯函数，Windows 的形态在 Linux 单测里照样能验。

use std::path::{Path, PathBuf};

/// 字体目录的**显式覆盖**环境变量。
///
/// ⚠️ 设了它就**只用这一个目录**，不再按别的规则找 ⇒ 负面对照
/// （把目录指到空目录 ⇒ 必须观察到「字体没加载」）才靠得住。
pub const ENV_FONT_DIR: &str = "PUTTYPLUS_FONT_DIR";

/// 图标目录的**显式覆盖**环境变量（同 [`ENV_FONT_DIR`] 的语义）。
pub const ENV_ICON_DIR: &str = "PUTTYPLUS_ICON_DIR";

/// 资源在 `share` 下的**固定子目录名**。
pub const RES_SUBDIR: &str = "puttyplus";

/// 随包图标主题的名字（固定主题下用它 ⇒ 两端图标同一份）。
pub const ICON_THEME_NAME: &str = "PuttyPlus";

/// **界面**字体族（西文 + 汉字）。
///
/// ⚠️ 写成 CSS `font-family` 的值 ⇒ 逗号分隔是**回退链**：
/// 西文用 Noto Sans，汉字（Noto Sans 没有的字形）自动落到 Noto Sans CJK SC。
pub const UI_FAMILY: &str = "Noto Sans, Noto Sans CJK SC";

/// **等宽**场景的字体族（`.pp-mono`、技术值）。
pub const MONO_FAMILY: &str = "Noto Sans Mono, Noto Sans CJK SC";

/// 终端**西文**字体族（随包那款等宽）。
pub const TERM_LATIN_FAMILY: &str = "Noto Sans Mono";

/// 终端**汉字**字体族（随包那款）。
pub const TERM_CJK_FAMILY: &str = "Noto Sans CJK SC";

/// 随包字体文件名（六个；与 `assets/fonts/manifest.json` 一一对应）。
///
/// ⚠️ 顺序固定 ⇒ 注册顺序、测试断言、日志输出都稳定。
pub const FONT_FILES: [&str; 6] = [
    "NotoSans-Regular.ttf",
    "NotoSans-Bold.ttf",
    "NotoSansMono-Regular.ttf",
    "NotoSansMono-Bold.ttf",
    "NotoSansCJKsc-Regular.otf",
    "NotoSansCJKsc-Bold.otf",
];

/// 仓库里的资源目录（开发树回退用；编译期常量 ⇒ 不依赖运行期环境）。
fn dev_tree_assets(sub: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("assets")
        .join(sub)
}

/// 把路径里的 `\` 换成 `/`（**只在非 Windows 上做**）。
///
/// ⚠️ **为什么需要**：Windows 上 `Path` 原生认 `\`；Linux 上不认 ⇒
///    单测里写 `C:\Program Files\…\puttyplus.exe` 时，`Path::parent()`
///    会认为那是**一个**组件 ⇒ 算不出「`bin\` 的上一级」。
///    ⇒ 统一成 `/` 之后，**Windows 的目录形态能在 Linux 上验**。
///
/// ⚠️ Linux 上真实路径里带反斜杠的**文件名**会被改掉 —— 但本函数只处理
///    「自身 exe 路径」，那玩意儿不可能带反斜杠。
fn normalize(p: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        p.to_path_buf()
    }
    #[cfg(not(windows))]
    {
        PathBuf::from(p.to_string_lossy().replace('\\', "/"))
    }
}

/// 从 exe 路径推出**候选的 `share` 目录**（按优先级）。
///
/// ⚠️ **纯函数**（不碰文件系统）⇒ Windows / deb / tar 三种形态都能在
/// Linux 单测里验。
///
/// 规则：
/// 1. `<exe 目录>/../share` —— Windows（`bin\` 的上一级）与 deb（`/usr/bin` 的上一级）；
/// 2. `<exe 目录>/share` —— Linux tar 与绿色包（exe 与 `share` 同级）。
pub fn share_roots_from(exe: Option<&Path>) -> Vec<PathBuf> {
    let Some(exe) = exe else { return Vec::new() };
    let exe = normalize(exe);
    let Some(dir) = exe.parent() else { return Vec::new() };
    let mut out = Vec::new();
    // ① 上一级（Windows 的 bin\ / deb 的 /usr/bin）
    if let Some(up) = dir.parent() {
        out.push(up.join("share"));
    }
    // ② 同级（Linux tar 的根目录）
    out.push(dir.join("share"));
    out
}

/// 字体目录候选（按优先级）。
///
/// ⚠️ `env` 一旦给了（且非空）⇒ **只返回它一个**（不再按别的规则找）。
pub fn font_dir_candidates(exe: Option<&Path>, env: Option<&std::ffi::OsStr>) -> Vec<PathBuf> {
    if let Some(e) = env {
        if !e.is_empty() {
            return vec![PathBuf::from(e)];
        }
    }
    let mut out = Vec::new();
    for root in share_roots_from(exe) {
        out.push(root.join(RES_SUBDIR).join("fonts"));
    }
    // 开发树回退（examples 与 target/release 都靠它）
    out.push(dev_tree_assets("fonts"));
    out
}

/// 图标目录候选（按优先级；语义同 [`font_dir_candidates`]）。
pub fn icon_dir_candidates(exe: Option<&Path>, env: Option<&std::ffi::OsStr>) -> Vec<PathBuf> {
    if let Some(e) = env {
        if !e.is_empty() {
            return vec![PathBuf::from(e)];
        }
    }
    let mut out = Vec::new();
    for root in share_roots_from(exe) {
        out.push(root.join(RES_SUBDIR).join("icons"));
    }
    out.push(dev_tree_assets("icons"));
    out
}

/// **XDG 数据目录**候选（图标主题要靠它被 GTK 找到）。
///
/// ⚠️ GTK 找图标主题的规则是「在 `$XDG_DATA_DIRS` 的每个目录下找
/// `icons/<主题名>`」⇒ 我们把 `share/puttyplus` 整个塞进 `XDG_DATA_DIRS`
/// ⇒ `share/puttyplus/icons/PuttyPlus` 就能被认出来。
pub fn data_dir_candidates(exe: Option<&Path>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for root in share_roots_from(exe) {
        out.push(root.join(RES_SUBDIR));
    }
    out
}

/* ---------------- 运行期 ---------------- */

/// 自身的 exe 路径（拿不到就 `None`）。
fn self_exe() -> Option<PathBuf> {
    crate::platform::exe::self_exe_path().ok()
}

/// 当前**实际生效**的字体目录（第一个**真实存在**的候选）。
pub fn font_dir() -> Option<PathBuf> {
    let env = std::env::var_os(ENV_FONT_DIR);
    font_dir_candidates(self_exe().as_deref(), env.as_deref())
        .into_iter()
        .find(|p| p.is_dir())
}

/// 当前**实际生效**的图标目录（第一个真实存在的候选）。
pub fn icon_dir() -> Option<PathBuf> {
    let env = std::env::var_os(ENV_ICON_DIR);
    icon_dir_candidates(self_exe().as_deref(), env.as_deref())
        .into_iter()
        .find(|p| p.is_dir())
}

/// 字体目录下**真实存在**的字体文件（按 [`FONT_FILES`] 的顺序）。
pub fn font_files() -> Vec<PathBuf> {
    let Some(dir) = font_dir() else {
        return Vec::new();
    };
    FONT_FILES
        .iter()
        .map(|f| dir.join(f))
        .filter(|p| p.is_file())
        .collect()
}

/// 随包字体**是否齐了**（六个都在）。
pub fn fonts_complete() -> bool {
    font_files().len() == FONT_FILES.len()
}

thread_local! {
    /// 上一次注册的结果（Windows 上才用得上；Linux 上是空的）。
    static REGISTERED: std::cell::RefCell<Vec<crate::platform::fonts::Registered>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// **随包字体是不是真的能用**（⇒ 可以拿它当默认字体）。
///
/// ⚠️ **为什么不能只看「文件在不在」**：文件在 ≠ 字体真的被加载了
///   （Windows 上 `add_font_file` 可能失败；Linux 上 fontconfig 可能没扫到）。
///   ⇒ Windows 看**注册结果**，Linux 看**目录齐不齐**（fontconfig 那条路
///   是「目录给了就一定扫到」）。
///
/// ⚠️ **负面对照靠的就是它**：把 `PUTTYPLUS_FONT_DIR` 指到空目录 ⇒
///   `fonts_complete()` 为假 ⇒ 默认字体退回平台候选 ⇒ 冒烟能观察到
///   「随包字体没生效」，而**不会**因为本机恰好装了 Noto 就假绿。
pub fn bundled_fonts_ready() -> bool {
    if !fonts_complete() {
        return false;
    }
    #[cfg(windows)]
    {
        let reg = REGISTERED.with(|r| r.borrow().clone());
        !reg.is_empty() && reg.iter().all(|r| r.ok)
    }
    #[cfg(not(windows))]
    {
        true
    }
}

/* ---------------- 启动时装资源 ---------------- */

/// **必须在 GTK 初始化之前**调：把随包资源挂进进程的环境。
///
/// - `XDG_DATA_DIRS`：让 GTK 找得到随包图标主题；
/// - Windows：走 `platform::fonts` 注册字体文件（那步需要 GTK 已初始化，
///   由 [`register_fonts`] 单独调）。
///
/// ⚠️ `XDG_DATA_DIRS` 是**追加**而不是覆盖 ⇒ 系统的图标目录仍然有效
/// （Adwaita 等主题照样能用）⇒ 随包主题只是**排在前面**。
pub fn install_data_dirs() {
    let exe = self_exe();
    let dirs = data_dir_candidates(exe.as_deref());
    if dirs.is_empty() {
        return;
    }
    // 只加**真实存在**的那个（加不存在的目录 GTK 会当噪音忽略，但别添乱）。
    let Some(ours) = dirs.into_iter().find(|p| p.is_dir()) else {
        return;
    };
    let existing = std::env::var("XDG_DATA_DIRS").unwrap_or_default();
    let mut parts: Vec<String> = vec![ours.display().to_string()];
    for p in existing.split(':') {
        if !p.is_empty() && !parts.iter().any(|x| x == p) {
            parts.push(p.to_string());
        }
    }
    // ⚠️ **必须在 GTK 初始化之前**改 ⇒ GTK 初始化时才会读这个变量。
    unsafe {
        std::env::set_var("XDG_DATA_DIRS", parts.join(":"));
    }
}

/// **GTK 初始化之后、建任何控件之前**调：注册随包字体。
///
/// - Linux：fontconfig 那条路（`fontfix::install` 负责把目录塞进配置）；
/// - Windows：Pango 的 `pango_font_map_add_font_file`。
///
/// 返回每个字体的加载结果（供设置页与冒烟断言）。
pub fn register_fonts() -> Vec<crate::platform::fonts::Registered> {
    let files = font_files();
    if files.is_empty() {
        return Vec::new();
    }
    let out = crate::platform::fonts::register_files(&files);
    REGISTERED.with(|r| *r.borrow_mut() = out.clone());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> PathBuf {
        PathBuf::from(s)
    }

    #[test]
    fn 环境变量_覆盖后_不再找别的目录() {
        let exe = p("/opt/app/bin/puttyplus.exe");
        let got = font_dir_candidates(Some(&exe), Some(std::ffi::OsStr::new("/tmp/only")));
        assert_eq!(got, vec![p("/tmp/only")], "设了环境变量就只能用它一个");
    }

    #[test]
    fn 空环境变量_等于没设() {
        let exe = p("/opt/app/bin/puttyplus.exe");
        let got = font_dir_candidates(Some(&exe), Some(std::ffi::OsStr::new("")));
        assert!(got.len() > 1, "空值不该短路成只有一个候选");
    }

    #[test]
    fn windows_形态_从_bin_的上一级找_share() {
        let exe = p(r"C:\Program Files\PuTTYPlus\bin\puttyplus.exe");
        let got = font_dir_candidates(Some(&exe), None);
        assert!(
            got.iter()
                .any(|d| d.to_string_lossy().contains("Program Files/PuTTYPlus/share")
                    && d.to_string_lossy().contains("puttyplus/fonts")),
            "Windows 形态要能找到 share/puttyplus/fonts，实际：{got:?}"
        );
    }

    #[test]
    fn linux_tar_形态_从_exe_同级找_share() {
        let exe = p("/home/u/puttyplus-linux/puttyplus");
        let got = font_dir_candidates(Some(&exe), None);
        assert!(
            got.iter()
                .any(|d| d == &p("/home/u/puttyplus-linux/share/puttyplus/fonts")),
            "tar 形态要能找到同级的 share/puttyplus/fonts，实际：{got:?}"
        );
    }

    #[test]
    fn deb_形态_从_bin_的上一级找_share() {
        let exe = p("/usr/bin/puttyplus");
        let got = font_dir_candidates(Some(&exe), None);
        assert!(
            got.iter()
                .any(|d| d == &p("/usr/share/puttyplus/fonts")),
            "deb 形态要能找到 /usr/share/puttyplus/fonts，实际：{got:?}"
        );
    }

    #[test]
    fn 开发树_回退到仓库里的_assets_fonts() {
        let got = font_dir_candidates(None, None);
        assert!(
            got.iter().any(|d| d.ends_with("assets/fonts")),
            "没有 exe 路径时也要能回退到开发树，实际：{got:?}"
        );
    }

    #[test]
    fn 图标目录_与字体目录_同构() {
        let exe = p("/usr/bin/puttyplus");
        let fonts = font_dir_candidates(Some(&exe), None);
        let icons = icon_dir_candidates(Some(&exe), None);
        assert_eq!(fonts.len(), icons.len());
        for (f, i) in fonts.iter().zip(icons.iter()) {
            assert_eq!(f.parent(), i.parent(), "字体与图标应在同一个 share 子树下");
        }
    }

    #[test]
    fn xdg_数据目录_指向_share_下的_puttyplus() {
        let exe = p("/usr/bin/puttyplus");
        let got = data_dir_candidates(Some(&exe));
        assert!(got.contains(&p("/usr/share/puttyplus")), "实际：{got:?}");
    }

    #[test]
    fn 字体族常量_是合法的_css_回退链() {
        for fam in [UI_FAMILY, MONO_FAMILY] {
            assert!(!fam.contains(';'), "字体族里不能有分号：{fam}");
            assert!(fam.split(',').count() >= 2, "应当是「西文, 汉字」的回退链：{fam}");
        }
        assert!(UI_FAMILY.contains("Noto Sans CJK SC"));
        assert!(MONO_FAMILY.contains("Noto Sans Mono"));
    }

    #[test]
    fn 随包字体文件名_与清单一致() {
        assert_eq!(FONT_FILES.len(), 6);
        assert!(FONT_FILES.contains(&"NotoSansCJKsc-Regular.otf"));
        assert!(FONT_FILES.contains(&"NotoSansMono-Bold.ttf"));
    }
}
