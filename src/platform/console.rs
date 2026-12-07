//! Windows 的**控制台**（只在命令行模式下用得上）。
//!
//! ## 背景（阶段 217）
//!
//! Windows 上本程序是 **GUI 子系统**
//! （`src/main.rs` 里的 `#![cfg_attr(windows, windows_subsystem = "windows")]`）
//! ⇒ 双击启动**不再弹那个黑色命令行窗口**（用户 2026-12-08 报：
//! 「windows 版本打开会有个黑色命令行窗口先启动」）。
//!
//! ⇒ 代价：进程**默认没有控制台** ⇒ 命令行模式（`--print-config` /
//! `--sftp-selftest` / `--askpass`）写到标准输出的话**没去处**
//! ⇒ 这一层负责**把标准输出接回父进程的控制台**。
//!
//! ## 什么时候接
//!
//! - 标准输出句柄**已经有效**（父进程给了管道 / 重定向）⇒ **什么都不做**
//!   （askpass 助手就是这种：ssh 给它一根管道，密码要写进那根管道）；
//! - 句柄**无效** ⇒ `AttachConsole(ATTACH_PARENT_PROCESS)` 接上父进程的
//!   控制台 ⇒ 再把 `CONOUT$` / `CONIN$` 绑到标准句柄上
//!   （`AttachConsole` **不会**自动做这一步）。
//!
//! ⚠️ **只在命令行模式下接**：GUI 模式下接了控制台 ⇒ 父进程里按 Ctrl+C
//!   会把本程序**一起**杀掉（Windows 上控制台里的 Ctrl+C 广播给所有
//!   附着在同一控制台的进程）。

/// 把标准输出/错误/输入**接回父进程的控制台**（Windows）。
///
/// 返回「现在能不能往标准输出写东西」。
///
/// ⚠️ 非 Windows 平台是**空操作**（那边本来就有终端）。
pub fn ensure_stdout() -> bool {
    #[cfg(windows)]
    {
        windows_impl::ensure_stdout()
    }
    #[cfg(not(windows))]
    {
        true
    }
}

/// Windows 的真身（单独一个模块 ⇒ 非 Windows 平台**不编译**这段）。
#[cfg(windows)]
mod windows_impl {
    use std::os::windows::ffi::OsStrExt;

    use windows_sys::Win32::Foundation::{
        GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows_sys::Win32::System::Console::{
        AttachConsole, GetStdHandle, SetStdHandle, ATTACH_PARENT_PROCESS, STD_ERROR_HANDLE,
        STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
    };

    /// 标准句柄现在是不是**可用**的。
    fn handle_ok(h: HANDLE) -> bool {
        h != INVALID_HANDLE_VALUE && !h.is_null()
    }

    /// 打开一个控制台设备（`CONOUT$` / `CONIN$`）。
    fn open_console_device(name: &str, access: u32) -> HANDLE {
        let wide: Vec<u16> = std::ffi::OsStr::new(name)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        // SAFETY：wide 是 NUL 结尾的 UTF-16 串；参数都是常量；
        //   `htemplatefile` 传 NULL（不要模板文件）。
        unsafe {
            CreateFileW(
                wide.as_ptr(),
                access,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                std::ptr::null(),
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                std::ptr::null_mut(),
            )
        }
    }

    pub(super) fn ensure_stdout() -> bool {
        // 已经有可用的标准输出 ⇒ 什么都不做（管道 / 重定向 / 已接的控制台）
        // SAFETY：GetStdHandle 只是查句柄，不会出错。
        unsafe {
            let h = GetStdHandle(STD_OUTPUT_HANDLE);
            if handle_ok(h) {
                return true;
            }
        }
        // 接父进程的控制台（父进程没有控制台时失败 ⇒ 无所谓，继续跑）
        // SAFETY：AttachConsole 只是附着到父进程的控制台。
        unsafe {
            if AttachConsole(ATTACH_PARENT_PROCESS) == 0 {
                return false;
            }
        }
        // ⚠️ `AttachConsole` **不会**把标准句柄指到控制台上 ⇒ 自己绑。
        let out = open_console_device("CONOUT$", GENERIC_WRITE);
        if handle_ok(out) {
            // SAFETY：句柄是刚打开的，有效。
            unsafe {
                SetStdHandle(STD_OUTPUT_HANDLE, out);
                SetStdHandle(STD_ERROR_HANDLE, out);
            }
        }
        let inp = open_console_device("CONIN$", GENERIC_READ);
        if handle_ok(inp) {
            // SAFETY：同上。
            unsafe {
                SetStdHandle(STD_INPUT_HANDLE, inp);
            }
        }
        handle_ok(out)
    }
}
