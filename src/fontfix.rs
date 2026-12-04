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

/// 系统默认的 fontconfig 主配置（Linux/BSD 通用路径）。
const SYSTEM_FONTCONFIG: &str = "/etc/fonts/fonts.conf";

/// **装上覆盖**（幂等）。**必须在 GTK 初始化之前调。**
///
/// 返回覆盖文件的路径（没装成则 `None`）。
pub fn install() -> Option<PathBuf> {
    if std::env::var(ENV_KEEP).as_deref() == Ok("keep") {
        return None;
    }
    let base = base_config()?;
    let path = override_path()?;
    let xml = override_xml(&base);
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
/// ⚠️ **只对"含中日韩字形"的字体关 hinting**：
///    西文与等宽字体照旧 hinting ⇒ 终端观感不变（终端用等宽字体）。
///    目标匹配用 `charset`（字体**含有**这些码位）而不是 family
///    ⇒ 不依赖具体字体名，换一台机器照样管用。
pub fn override_xml(base: &Path) -> String {
    format!(
        r#"<?xml version="1.0"?>
<!DOCTYPE fontconfig SYSTEM "fonts.dtd">
<!-- {MARKER}: 只给含中日韩字形的字体关掉 hinting（细横画会被对齐舍成 0 而抹掉） -->
<fontconfig>
  <!-- 底配置原样 include ⇒ 用户的字体映射一个字都不改 -->
  <include ignore_missing="yes">{}</include>
  <match target="font">
    <test name="charset" compare="subset">
      <charset>U+4E00-U+9FFF</charset>
    </test>
    <edit name="hinting" mode="assign"><bool>false</bool></edit>
  </match>
</fontconfig>
"#,
        base = base.display()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 覆盖文件只对含汉字的字体关_hinting() {
        let xml = override_xml(Path::new("/etc/fonts/fonts.conf"));
        assert!(xml.contains(MARKER), "覆盖文件要有标记（免得把自己当底配置）");
        assert!(
            xml.contains(r#"<charset>U+4E00-U+9FFF</charset>"#),
            "要按码位范围限定（不能写死字体名）"
        );
        assert!(
            xml.contains(r#"<edit name="hinting" mode="assign"><bool>false</bool></edit>"#),
            "要关掉 hinting"
        );
        assert!(
            xml.contains(r#"<include ignore_missing="yes">/etc/fonts/fonts.conf</include>"#),
            "要原样 include 底配置（用户的字体映射不能丢）"
        );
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
