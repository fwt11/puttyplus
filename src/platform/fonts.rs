//! 平台相关的**字体注册**。
//!
//! ## 两个平台为什么不一样
//!
//! - **Linux**：Pango 走 fontconfig ⇒ 只要把随包字体**目录**告诉 fontconfig，
//!   它自己会扫目录（见 [`crate::fontfix`]）⇒ 本模块在 Linux 上**什么都不做**。
//! - **Windows**：Pango 的 Win32 后端用 DirectWrite，**没有「字体目录」这个概念**
//!   ⇒ 只能逐个文件调 `pango_font_map_add_font_file`（Pango ≥ 1.56；
//!   Windows 包里的 Pango 是 1.58.2 ⇒ 可用）。
//!
//! ## 为什么不用「装进系统」
//!
//! `AddFontResourceExW` / 系统字体安装会**改用户的机器** ⇒ 不做。
//! `pango_font_map_add_font_file` 只在**本进程**的字体映射里加一份
//! ⇒ 关掉程序就没了，用户的「字体」设置里也不会多出奇怪的东西。

use std::path::PathBuf;

use gtk::prelude::*;

/// 一个字体的注册结果。
#[derive(Debug, Clone)]
pub struct Registered {
    /// 文件名（只取文件名，不含路径 ⇒ 日志好看）。
    pub file: String,
    /// 成功与否。
    pub ok: bool,
    /// 失败原因（成功时是 `None`）。
    pub error: Option<String>,
}

impl Registered {
    fn from_result(file: &PathBuf, r: Result<(), String>) -> Self {
        match r {
            Ok(()) => Self {
                file: file_name(file),
                ok: true,
                error: None,
            },
            Err(e) => Self {
                file: file_name(file),
                ok: false,
                error: Some(e),
            },
        }
    }
}

fn file_name(p: &PathBuf) -> String {
    p.file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| p.display().to_string())
}

/// 拿到**当前线程默认字体映射**（GTK 渲染文字用的就是它）。
///
/// ⚠️ 走 `pango_context_get_font_map()`：GTK4 的样式上下文用的就是
/// **Cairo 默认字体映射**，而它也正是 Pango 在 Win32 上挂 DirectWrite
/// 字体文件的那个对象 ⇒ 在这儿加文件，GTK 立刻认得。
fn default_font_map() -> Option<gtk::pango::FontMap> {
    // ⚠️ 用**控件**的 Pango context：它的字体映射就是 GTK 渲染时用的那个
    //   （自己 new 一个 Context 拿到的可能是另一个映射）。
    let probe = gtk::Label::new(None);
    let ctx = probe.create_pango_context();
    ctx.font_map()
}

/// 把字体文件逐个注册进字体映射。
#[cfg(windows)]
pub fn register_files(files: &[PathBuf]) -> Vec<Registered> {
    let Some(map) = default_font_map() else {
        return files
            .iter()
            .map(|f| {
                Registered::from_result(f, Err("拿不到 Pango 字体映射".to_string()))
            })
            .collect();
    };
    files
        .iter()
        .map(|f| {
            let r = map
                .add_font_file(f)
                .map_err(|e| e.to_string())
                .map_err(|e| e);
            Registered::from_result(f, r)
        })
        .collect()
}

/// Linux 上**什么都不用做**：fontconfig 那条路已经把目录交出去了
/// （见 [`crate::fontfix::install`]）。
#[cfg(not(windows))]
pub fn register_files(_files: &[PathBuf]) -> Vec<Registered> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 结果里只留文件名() {
        let r = Registered::from_result(
            &PathBuf::from("/a/b/NotoSans-Regular.ttf"),
            Ok(()),
        );
        assert_eq!(r.file, "NotoSans-Regular.ttf");
        assert!(r.ok);
        assert!(r.error.is_none());
    }

    #[test]
    fn 失败要带原因() {
        let r = Registered::from_result(&PathBuf::from("x.ttf"), Err("炸了".into()));
        assert!(!r.ok);
        assert_eq!(r.error.as_deref(), Some("炸了"));
    }

    /// **Linux 上注册是空操作**（fontconfig 那条路）⇒ 不能在这里报错。
    #[test]
    fn linux_上注册_是空操作() {
        if cfg!(windows) {
            return;
        }
        let out = register_files(&[PathBuf::from("/不存在的字体.ttf")]);
        assert!(out.is_empty(), "Linux 不该在这里注册字体");
    }

    #[test]
    fn 随包字体清单_与_资源层一致() {
        assert_eq!(crate::visual_assets::FONT_FILES.len(), 6);
    }
}
