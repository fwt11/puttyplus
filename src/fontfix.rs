//! 阶段 216：**把「中文细笔画被 hinting 抹掉」在**本进程**里修掉**。
//!
//! ## 现象（用户 2026-12-03 报，真实机复现）
//!
//! 本机（Deepin 25，fontconfig 把 `sans-serif` 强绑到**思源黑体**）
//! 打开界面，中文里的**细横画会整条消失**：左栏「全部」的「**全**」
//! 少了**最底下一横**（王字底），看着像"字被从高度方向砍了一刀"。
//! 不止导航项，界面各处的中文都可能少一横。
//!
//! ## 真根因（真实环境逐行量墨迹 + 对照渲染得出）
//!
//! **不是布局问题，是字体 hinting 的问题。**
//!
//! 1. FreeType 的 **hinting** 会把字形轮廓「对齐到像素网格」。
//!    12～13px 的中文细横画只有 **1px** 高（甚至不到 1px），
//!    对齐时它的厚度被**舍入成 0** ⇒ 那一条横画**整条消失**。
//! 2. 证据（本机实测，`examples/cjk_stroke_probe.rs` + 截图逐行量墨迹）：
//!    - 把标签的 `min-height` 从 19px 加到 **40px**，渲染**一模一样**
//!      ⇒ **与控件高度无关**（阶段 215 的"最小高度不够"结论是错的）；
//!    - 把 fontconfig 的 `hinting` 关掉 ⇒ 底横**立刻回来**；
//!    - 同一字体在 11/12/14px 正常、**13px 丢** ⇒ 典型的"对齐舍入"，
//!      不是布局挤压。
//! 3. 为什么公司电脑看不出来：那边中文回退字体是**微软雅黑**，
//!    细横画比思源黑体粗 ⇒ 对齐后还剩 1px。
//!
//! ## 修法
//!
//! **只给"含中日韩字形"的字体关掉 hinting**（进程级，**不动用户系统配置**）：
//!
//! - 生成一份 fontconfig 覆盖文件（`FONTCONFIG_FILE` 指向它），
//!   里面 `<match target="font">` 用 `charset` 限定
//!   **只对含 U+4E00–U+9FFF 的字体**关 hinting；
//! - 西文与等宽字体（**终端就靠它**）**照旧 hinting** ⇒ 观感不变。
//!
//! ⚠️ **必须在 GTK 初始化之前调用**（fontconfig 只在进程启动时读一次配置）。
//!
//! ## 逃生门
//!
//! 设 `PUTTYPLUS_CJK_HINTING=keep` ⇒ **不装**这份覆盖（用户想保留系统
//! hinting 时用）。

use std::path::{Path, PathBuf};

/// 覆盖文件里的标记（用来识别"已经是自己写的"）。
const MARKER: &str = "puttyplus-cjk-nohint";

/// 逃生门的环境变量：设成 `keep` ⇒ 保留系统的 hinting（不装覆盖）。
pub const ENV_KEEP: &str = "PUTTYPLUS_CJK_HINTING";

/// 中文相关的 fontconfig 语言标签。
///
/// ⚠️ `compare="contains"` 对 lang 属性是**子串**匹配 ⇒ 光一个 `"zh"` 就能覆盖
///    `zh-cn` / `zh-tw` / `zh-sg` / `zh-hk` …；这里仍把常见的几个显式写上，
///    免得哪天 fontconfig 改成精确匹配就漏掉一半。
/// ⚠️ 一个 `<test>` 里**只能放一个值**（放多个 fontconfig 会警告
///    `Having multiple values in <test> isn't supported`）⇒ 每个标签一个独立的
///    `<match>` 块（块与块之间是「或」）。
const ZH_LANG_TAGS: [&str; 5] = ["zh", "zh-cn", "zh-tw", "zh-sg", "zh-hk"];

/// 系统默认的 fontconfig 主配置（Linux/BSD 通用路径）。
const SYSTEM_FONTCONFIG: &str = "/etc/fonts/fonts.conf";

/// **装上覆盖**（幂等）。**必须在 GTK 初始化之前调。**
///
/// 返回覆盖文件的路径（没装成则 `None`）。
///
/// ⚠️ **阶段 223：这里同时负责「把随包字体目录交给 fontconfig」** ——
///    Linux 上 Pango 走 fontconfig ⇒ 只有把**目录**告诉它，它才会去扫
///    那个目录 ⇒ 随包的 Noto Sans / Sans Mono / Sans CJK SC 才真的能用上
///    （否则固定主题写死的 `font-family` 找不到字形 ⇒ 静默回退到系统字体
///    ⇒ 两端观感又不一致了）。
///
/// ⚠️ **逃生门 `PUTTYPLUS_CJK_HINTING=keep` 只关「中文禁 hinting」那部分**，
///    **不关**随包字体的目录注入 —— 否则用户为了留住系统 hinting，
///    顺手把「跨平台字体一致」也一起关掉了。
pub fn install() -> Option<PathBuf> {
    let keep_hinting = std::env::var(ENV_KEEP).as_deref() == Ok("keep");
    let base = base_config()?;
    let path = override_path()?;
    let dirs = app_font_dirs();
    let xml = override_xml_with(&base, &dirs, !keep_hinting);
    // 内容一样就别重写（省得每次启动都动文件）。
    let same = std::fs::read_to_string(&path).map(|s| s == xml).unwrap_or(false);
    if !same {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if std::fs::write(&path, &xml).is_err() {
            return None;
        }
    }
    // fontconfig 只在**第一次**用到时读配置 ⇒ 设环境变量必须早于 GTK。
    unsafe {
        std::env::set_var("FONTCONFIG_FILE", &path);
    }
    Some(path)
}

/// **随包字体目录**（存在就交给 fontconfig；没有就空着）。
///
/// ⚠️ 这里只取**第一个真实存在**的候选目录 ⇒ 装好的包里命中
///    `share/puttyplus/fonts`，开发树里命中 `assets/fonts`。
fn app_font_dirs() -> Vec<PathBuf> {
    crate::visual_assets::font_dir().into_iter().collect()
}

/// 底配置：优先用**用户自己设的** `FONTCONFIG_FILE`，否则用系统那份。
///
/// ⚠️ 必须**原样 include 底配置** ⇒ 用户在 `~/.config/fontconfig/conf.d`
/// 里的映射（比如把 sans-serif 绑到思源黑体）才不会被我们弄丢。
pub fn base_config() -> Option<PathBuf> {
    base_config_from(std::env::var_os("FONTCONFIG_FILE").as_deref()).filter(|p| p.is_file())
}

/// 底配置的**纯逻辑**（不碰文件系统）⇒ 可以直接单测。
///
/// ⚠️ 「文件存不存在」交给 base_config 那一层判（.filter(is_file)），
///   这样这条逻辑在 **Windows 上也能测**（那儿根本没有 fontconfig）。
pub fn base_config_from(env_fc: Option<&std::ffi::OsStr>) -> Option<PathBuf> {
    if let Some(p) = env_fc {
        let p = PathBuf::from(p);
        if is_our_own(&p) {
            // 已经是自己写的（上次装过）⇒ 底配置就是它 include 的那份。
            return base_from_our_own(&p);
        }
        return Some(p);
    }
    Some(PathBuf::from(SYSTEM_FONTCONFIG))
}

/// 覆盖文件放哪儿：`$XDG_CACHE_HOME/puttyplus/`（放缓存目录，不污染配置）。
fn override_path() -> Option<PathBuf> {
    let dir = glib::user_cache_dir().join("puttyplus");
    Some(dir.join("fontconfig-cjk-nohint.conf"))
}

/// 是不是我们自己写的那份覆盖。
fn is_our_own(path: &Path) -> bool {
    std::fs::read_to_string(path)
        .map(|s| s.contains(MARKER))
        .unwrap_or(false)
}

/// 从自己写的覆盖里把**底配置**抠出来（第二次启动时用）。
fn base_from_our_own(path: &Path) -> Option<PathBuf> {
    let s = std::fs::read_to_string(path).ok()?;
    for line in s.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("<include ignore_missing=\"yes\">") {
            if let Some(p) = rest.strip_suffix("</include>") {
                let p = PathBuf::from(p);
                if p.is_file() {
                    return Some(p);
                }
            }
        }
    }
    None
}

/// 覆盖文件的内容。
///
/// ⚠️ **只对「含中日韩字形」的字体关 hinting**：
///    西文与纯等宽字体照旧 hinting ⇒ 终端观感不变。
///
/// ⚠️⚠️ **匹配方式从 `charset`（码位）换成了 `lang`（语言标签）** ——
///    原因是一次实测（2026-12-10，fontconfig 2.17.1）：
///
///    1. fontconfig 的合法 compare 取值只有
///       `eq / not_eq / less / less_eq / more / more_eq / contains / not_contains`
///       —— **没有 `subset`** ⇒ 原来那句 `compare="subset"` 会被 fontconfig
///       **整个 test 丢掉**（启动时打 `invalid test compare "subset"`）
///       ⇒ 这个 `<match>` 退化成**无条件匹配** ⇒ **所有字体**（含西文与终端字体）
///       的 hinting 都被关了 —— 与本文件的本意正好相反。
///    2. 换成 `compare="contains"` + `<charset>U+4E00-U+9FFF</charset>` 也不行：
///       fontconfig ≥ 2.13 的 test 解析器**不认 `<charset>` 表达式**
///       （报 `missing test expression`）⇒「按码位匹配」在现代 fontconfig 上走不通。
///    3. `lang` 这条**实测有效**：fontconfig 认、没有警告、只命中真正声明了
///       中文支持的字体 ⇒ 改用它。
///
///    ⚠️ 代价：CJK 字体里**也含汉字的等宽字体**（如 Maple Mono NF CN）同样会被关掉
///       hinting —— 但它本来就含汉字，符合本规则的本意。
///    ⚠️ 一个 `<test>` 里**只能放一个值** ⇒ 多个语言标签写成
///       **多个独立的 `<match>` 块**（块与块之间是「或」）。
pub fn override_xml(base: &Path) -> String {
    override_xml_with(base, &[], true)
}

/// 覆盖文件的内容（**带随包字体目录**、可选择**要不要**关 hinting）。
///
/// ⚠️ `no_hinting = false` ⇒ 只注入 `<dir>`，**不加**那些 `<match>` 块
///    （逃生门 `PUTTYPLUS_CJK_HINTING=keep` 走这条路）。
pub fn override_xml_with(base: &Path, app_font_dirs: &[PathBuf], no_hinting: bool) -> String {
    let mut xml = format!(
        r#"<?xml version="1.0"?>
<!DOCTYPE fontconfig SYSTEM "fonts.dtd">
<!-- {MARKER}: 只给含中日韩字形的字体关掉 hinting（细横画会被对齐舍成 0 而抹掉） -->
<fontconfig>
  <!-- 底配置原样 include ⇒ 用户的字体映射一个字都不改 -->
  <include ignore_missing="yes">{}</include>
"#,
        base = base.display()
    );
    // ⚠️ **阶段 223：随包字体目录** ⇒ fontconfig 会去扫它 ⇒ 固定主题
    //    写死的 `font-family` 才真的能找到字形。
    for dir in app_font_dirs {
        xml.push_str(&format!(
            "  <dir>{}</dir>\n",
            dir.display()
        ));
    }
    if no_hinting {
        for tag in ZH_LANG_TAGS {
            xml.push_str(&format!(
                r#"  <match target="font">
    <test name="lang" compare="contains"><string>{tag}</string></test>
    <edit name="hinting" mode="assign"><bool>false</bool></edit>
  </match>
"#,
                tag = tag
            ));
        }
    }
    xml.push_str("</fontconfig>
");
    xml
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn 覆盖文件按语言标签匹配_而不是失效的_charset() {
        let xml = override_xml(Path::new("/etc/fonts/fonts.conf"));
        assert!(xml.contains(MARKER), "覆盖文件要有标记（免得把自己当底配置）");
        assert!(
            !xml.contains(r#"compare="subset""#),
            "⚠️ fontconfig 没有 subset 这个 compare 取值 ⇒ test 会被丢掉 ⇒ 退化成无条件匹配"
        );
        assert!(
            !xml.contains("<charset>"),
            "⚠️ fontconfig ≥ 2.13 的 test 不认 <charset> 表达式 ⇒ 按码位匹配走不通"
        );
        for tag in ZH_LANG_TAGS {
            assert!(
                xml.contains(&format!("<string>{tag}</string>")),
                "要覆盖语言标签 {tag}"
            );
        }
        assert!(
            xml.contains(r#"<edit name="hinting" mode="assign"><bool>false</bool></edit>"#),
            "要关掉 hinting"
        );
        assert!(
            xml.contains(r#"<include ignore_missing="yes">/etc/fonts/fonts.conf</include>"#),
            "要原样 include 底配置（用户的字体映射不能丢）"
        );
    }

    /* ---------------- 阶段 223：随包字体目录 ---------------- */

    /// **随包字体目录必须进 fontconfig 配置** ——
    /// 否则固定主题写死的 `font-family: Noto Sans` 找不到字形 ⇒
    /// 静默回退到系统字体 ⇒ 两端观感又不一致了（而且**不报错**）。
    #[test]
    fn 覆盖文件含应用字体目录() {
        let xml = override_xml_with(
            Path::new("/etc/fonts/fonts.conf"),
            &[PathBuf::from("/opt/pp/share/puttyplus/fonts")],
            true,
        );
        assert!(
            xml.contains("<dir>/opt/pp/share/puttyplus/fonts</dir>"),
            "随包字体目录没进 fontconfig 配置：\n{xml}"
        );
        // 底配置仍要原样 include
        assert!(xml.contains(r#"<include ignore_missing="yes">/etc/fonts/fonts.conf</include>"#));
    }

    #[test]
    fn 没有字体目录时_配置里不出现_dir() {
        let xml = override_xml_with(Path::new("/etc/fonts/fonts.conf"), &[], true);
        assert!(!xml.contains("<dir>"), "没有目录就不该写空的 <dir>：\n{xml}");
    }

    /// **逃生门只关 hinting，不关字体目录** ——
    /// 用户为了留住系统 hinting，不该顺手把「跨平台字体一致」也关掉。
    #[test]
    fn 逃生门只关_hinting_不关字体目录() {
        let xml = override_xml_with(
            Path::new("/etc/fonts/fonts.conf"),
            &[PathBuf::from("/opt/pp/share/puttyplus/fonts")],
            false,
        );
        assert!(
            !xml.contains(r#"<edit name="hinting" mode="assign">"#),
            "keep 模式下不该再关 hinting：\n{xml}"
        );
        assert!(
            xml.contains("<dir>/opt/pp/share/puttyplus/fonts</dir>"),
            "keep 模式**也要**注入随包字体目录：\n{xml}"
        );
    }

    /// 老接口的行为**不能变**（`override_xml` 仍要带 hinting 规则）。
    #[test]
    fn 老接口_仍然带_hinting_规则() {
        let xml = override_xml(Path::new("/etc/fonts/fonts.conf"));
        assert!(xml.contains(r#"<edit name="hinting" mode="assign"><bool>false</bool></edit>"#));
    }

    /// ⚠️ **行为级护栏**（2026-12-10 加）
    ///
    /// 为什么需要它：光断言 XML 字符串**抓不到**这次的 bug ——
    /// 原来的 `<test name="charset" compare="subset">` 字符串全对，
    /// 但 fontconfig 根本不认 ⇒ 覆盖被静默降级成「无条件匹配」。
    /// ⇒ 这里真的去调 fontconfig，比对「加覆盖前 / 加覆盖后」的差别。
    #[test]
    fn 覆盖文件真能让中文字体关掉_hinting_且不误伤西文() {
        if !cfg!(target_os = "linux") {
            return; // Windows 没有 fontconfig
        }
        // 没有 fc-match（精简容器）⇒ 跳过，不让 CI 假红
        if Command::new("fc-match").arg("--version").output().is_err() {
            return;
        }
        // 找一个真的声明了中文的字体；找不到（容器没装中文字体）⇒ 跳过
        let cjk = Command::new("fc-list")
            .args([":lang=zh-cn", "family"])
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .unwrap_or_default();
        if cjk.is_empty() {
            return;
        }
        // 纯西文字体（CI 与开发机都装了 fonts-dejavu-core）
        let western = Command::new("fc-list")
            .args(["DejaVu Sans", "family"])
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .unwrap_or_default();
        if western.is_empty() {
            return;
        }

        let conf = std::env::temp_dir().join(format!(
            "puttyplus-fontfix-test-{}.conf",
            std::process::id()
        ));
        std::fs::write(&conf, override_xml(Path::new("/etc/fonts/fonts.conf"))).unwrap();

        let hinting_of = |pattern: &str, conf: &Path| -> (String, String) {
            let out = Command::new("fc-match")
                .arg("-v")
                .arg(pattern)
                .env("FONTCONFIG_FILE", conf)
                .output()
                .unwrap();
            let stdout = String::from_utf8_lossy(&out.stdout).to_string();
            let hinting = stdout
                .lines()
                .find(|l| l.trim_start().starts_with("hinting:"))
                .unwrap_or("(没找到 hinting 行)")
                .trim()
                .to_string();
            (hinting, String::from_utf8_lossy(&out.stderr).to_string())
        };

        // ① 加覆盖后：中文字体必须被关掉 hinting
        let (hinting, err) = hinting_of(":lang=zh-cn", &conf);
        assert!(
            !err.contains("invalid test compare")
                && !err.contains("missing test expression")
                && !err.contains("Having multiple values"),
            "⚠️ fontconfig 抱怨我们的覆盖 ⇒ 它被降级了：
{err}"
        );
        assert!(
            hinting.starts_with("hinting: False"),
            "中文字体应该被关掉 hinting（实际：{hinting}）"
        );

        // ② 西文字体：不该被误伤（终端观感靠它）
        let (hinting, _) = hinting_of("DejaVu Sans", &conf);
        assert!(
            hinting.starts_with("hinting: True"),
            "西文字体不该被误伤（实际：{hinting}）"
        );

        let _ = std::fs::remove_file(&conf);
    }

    #[test]
    fn 底配置优先用用户自己设的() {
        // ⚠️ **纯逻辑**（不碰文件系统）⇒ Windows 上也能测。
        let mine = base_config_from(Some(std::ffi::OsStr::new("/tmp/my-fonts.conf")));
        assert_eq!(
            mine,
            Some(PathBuf::from("/tmp/my-fonts.conf")),
            "用户自己设的 FONTCONFIG_FILE 优先"
        );
        // 没设 ⇒ 用系统那份
        assert_eq!(
            base_config_from(None),
            Some(PathBuf::from(SYSTEM_FONTCONFIG)),
            "没设 FONTCONFIG_FILE 时用系统主配置"
        );
    }

    #[test]
    fn 底配置要么没有_要么真实存在() {
        // ⚠️ **Windows 上压根没有 fontconfig** ⇒ 只能是 None
        //   ⇒ 这条断言不能写死「一定有」（阶段 216 踩过：那样写把 CI 弄红了）。
        if let Some(p) = base_config() {
            assert!(p.is_file(), "底配置必须真实存在：{p:?}");
        }
    }

    #[test]
    fn 覆盖文件落在缓存目录里() {
        let p = override_path().expect("缓存目录可用");
        assert!(
            p.to_string_lossy().contains("puttyplus"),
            "覆盖文件要放在自己的目录里：{}",
            p.display()
        );
        assert!(p.extension().map(|e| e == "conf").unwrap_or(false));
    }
}
