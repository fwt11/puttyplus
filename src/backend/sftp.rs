//! SFTP 文件操作与递归传输（对应 C 版 sftp_backend 的 list/mkdir/rename/
//! remove_rec/upload_rec/download_rec）。

use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use russh_sftp::protocol::{FileAttributes, OpenFlags};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};

use super::conn::SftpBackend;
use super::resume::{self, Mark};
use super::{checksum, BackendError, BackendResult, PathKind, SftpEntry};
use crate::panel::worker::XferConflict;
use crate::platform::localpath;
use crate::util::{human_size, path_basename, path_join, path_parent};
use crate::i18n::tr;
use crate::trf;

const XFER_CHUNK: usize = 64 * 1024;

/// 传输失败的**重试次数**（只对瞬时错误生效）。
///
/// ⚠️ **为什么要重试**：大文件传输动辄几十秒～几十分钟，中间一次网络
///    抖动（重传、连接重置）就足以让整个文件前功尽弃 ⇒ 用户还得从头再来。
///    ⇒ 瞬时错误**自动重试**，而且**接着断点续传往下传**（不是从头来）。
pub const XFER_RETRY: usize = 3;
/// 重试之间的等待（毫秒）：越等越久，别把网络压垮。
pub const XFER_RETRY_BACKOFF_MS: [u64; 3] = [1_000, 3_000, 8_000];

/// 传输内部的错误：**能不能重试**分开记。
///
/// - `Transient`：网络抖动 / 超时 / 连接断了 ⇒ **值得重试**（断点续传接着传）；
/// - `Fatal`：路径不存在、权限不足、校验和不一致 ⇒ 重试多少次都一样；
/// - `Cancelled`：用户自己中断的 ⇒ 不重试。
///
/// ⚠️ **为什么不直接用 BackendError**：它是给用户看的消息（`pub String`），
///    全仓库都在用 ⇒ 加字段会牵连一片 ⇒ 只在**传输路径内部**用这个类型，
///    最后再转成 BackendError。
enum TxErr {
    Transient(String),
    Fatal(String),
    Cancelled(String),
}

impl TxErr {
    fn into_backend(self) -> BackendError {
        BackendError(match self {
            TxErr::Transient(s) | TxErr::Fatal(s) | TxErr::Cancelled(s) => s,
        })
    }
}

/// 递归传输/删除的最大深度（修复 C 版无界递归）。
const MAX_DEPTH: usize = 32;

type BoxFutU<'a> = Pin<Box<dyn Future<Output = BackendResult<()>> + Send + 'a>>;

/// 递归传输里**一个文件**的身份（阶段 246）。
#[derive(Clone, Debug, PartialEq)]
pub struct FileRef {
    /// **相对源根**的路径（POSIX 分隔符；本地源那侧也是相对路径）。
    pub rel: String,
    /// 文件名（不含目录）。
    pub name: String,
    /// 总字节。
    pub size: u64,
}

/// 递归传输的**文件级**事件（阶段 246）。
///
/// ⚠️ **为什么要有这一层**（用户 2026-12-30：「下载文件夹的进度应该是按
///   **完成的文件数**来算，另完在传输队列中应该显示**每个文件**的进度，
///   可以做成**树形**，点击文件夹显示每个文件的进度」）：
///   以前递归传输只上报「**当前这个文件**的字节数」⇒ 目录传输时进度条
///   **每换一个文件就归零**（而且百分比在几个大文件之间乱跳）⇒
///   现在把「**这一批有哪些文件**」「**每个文件各自传了多少**」都报出来 ⇒
///   界面能（①）按**完成的文件数**算目录进度（②）把队列画成**树**。
#[derive(Clone, Debug)]
pub enum FileEvent {
    /// **计划**好了：这一批要传哪些文件（`dir` = 源是不是个目录）。
    Plan {
        dir: bool,
        files: Vec<FileRef>,
    },
    /// 某个文件**开始**传（`idx` = 它在计划里的下标）。
    Start { idx: usize },
    /// 某个文件的**字节进度**。
    Bytes { idx: usize, done: u64, total: u64 },
    /// 某个文件**传完了**。
    Done { idx: usize },
    /// 某个文件**失败**了。
    Failed { idx: usize, msg: String },
    /// 某个文件**被跳过**（目标已存在 ＋ 用户选了「跳过」）。
    Skipped { idx: usize },
}

/// 进度回调（done, total, 文件名）→ 返回 true 表示取消。
/// 放进共享句柄：递归传输只传共享引用，UI 侧（Phase 4）跨线程注入闭包。
#[derive(Default, Clone)]
pub struct ProgressSink {
    cb: Arc<Mutex<Option<Box<dyn FnMut(u64, u64, &str) -> bool + Send>>>>,
    /// **文件级**事件回调（阶段 246）：目录传输的树形进度靠它。
    ///
    /// ⚠️ **和老字节回调是两条独立的通道**：老的给「单文件」那一路用
    ///   （镜像 / 跨服务器 / 旧接口都走它），新的是给「目录 ⇒ 树」用的。
    fcb: Arc<Mutex<Option<Box<dyn FnMut(&FileEvent) -> bool + Send>>>>,
}

impl ProgressSink {
    pub fn new<F>(cb: F) -> Self
    where
        F: FnMut(u64, u64, &str) -> bool + Send + 'static,
    {
        ProgressSink {
            cb: Arc::new(Mutex::new(Some(Box::new(cb)))),
            fcb: Arc::default(),
        }
    }

    /// **加一个文件级事件回调**（老字节通道照旧还在）。
    pub fn with_file_events<F>(self, f: F) -> Self
    where
        F: FnMut(&FileEvent) -> bool + Send + 'static,
    {
        ProgressSink {
            cb: self.cb,
            fcb: Arc::new(Mutex::new(Some(Box::new(f)))),
        }
    }

    pub fn none() -> Self {
        Self::default()
    }

    /// 上报进度；返回 true 表示调用方应取消。
    pub fn report(&self, done: u64, total: u64, name: &str) -> bool {
        let mut g = self.cb.lock().unwrap();
        match g.as_mut() {
            Some(f) => f(done, total, name),
            None => false,
        }
    }

    /// 上报**文件级**事件；返回 true 表示调用方应取消。
    pub fn report_file(&self, ev: &FileEvent) -> bool {
        let mut g = self.fcb.lock().unwrap();
        match g.as_mut() {
            Some(f) => f(ev),
            None => false,
        }
    }
}

/// 传输附注（如"已校验 SHA-1"）：递归只传共享引用，一路往里写最后一条，
/// 顶层读完塞进队列项的消息里。
#[derive(Default, Clone)]
pub struct XferNote(std::sync::Arc<std::sync::Mutex<Option<String>>>);

impl XferNote {
    pub fn set(&self, s: impl Into<String>) {
        *self.0.lock().unwrap() = Some(s.into());
    }

    pub fn get(&self) -> Option<String> {
        self.0.lock().unwrap().clone()
    }

    /// 追加一条附注（前面已有内容时用分号接起来）。
    pub fn append(&self, s: impl Into<String>) {
        let s = s.into();
        let mut g = self.0.lock().unwrap();
        match g.as_mut() {
            Some(v) => {
                v.push('；');
                v.push_str(&s);
            }
            None => *g = Some(s),
        }
    }
}

impl SftpBackend {
    /// 远程主目录（canonicalize "."）。
    pub async fn cwd(&self) -> BackendResult<String> {
        self.sftp()
            .canonicalize(".")
            .await
            .map_err(|e| BackendError(trf!("无法获取远程主目录: {e}", e = e)))
    }

    /// 目录列表；空目录返回空 Vec（对应 C 版“空目录 *ok=TRUE”）。
    pub async fn list(&self, path: &str) -> BackendResult<Vec<SftpEntry>> {
        let rd = self
            .sftp()
            .read_dir(path)
            .await
            .map_err(|e| BackendError(trf!("打开目录 {path} 失败: {e}", path = path, e = e)))?;
        let mut out = Vec::new();
        for entry in rd {
            let name = entry.file_name();
            if name == "." || name == ".." {
                continue;
            }
            let md = entry.metadata();
            let perms = md.permissions.unwrap_or(0);
            let is_dir = (perms & 0o170000) == 0o040000;
            let is_link = (perms & 0o170000) == 0o120000;
            out.push(SftpEntry {
                longname: String::new(),
                size: if !is_dir { md.size.unwrap_or(0) } else { 0 },
                perm: super::perm_string(perms, is_dir, is_link),
                is_dir,
                is_link,
                mtime: md.mtime.map(|t| t as i64).unwrap_or(0),
                name,
            });
        }
        Ok(out)
    }

    pub async fn mkdir(&self, path: &str) -> BackendResult<()> {
        self.sftp()
            .create_dir(path)
            .await
            .map_err(|e| BackendError(trf!("创建目录失败: {e}", e = e)))
    }

    pub async fn rename(&self, oldpath: &str, newpath: &str) -> BackendResult<()> {
        self.sftp()
            .rename(oldpath, newpath)
            .await
            .map_err(|e| BackendError(trf!("重命名失败: {e}", e = e)))
    }

    /// stat 判断目录；获取失败按“非目录”处理（与 C 版 is_dir_locked 一致）。
    pub async fn is_dir(&self, path: &str) -> bool {
        matches!(
            self.sftp().metadata(path).await,
            Ok(md) if (md.permissions.unwrap_or(0) & 0o170000) == 0o040000
        )
    }

    /// 问一句：这个路径指向的是**目录**还是**文件**（**跟随软链**）。
    ///
    /// ⚠️ **为什么要问**：SFTP 的目录列表里，软链是以**软链自己**的身份
    /// 出现的（权限位 `l` ⇒ `is_dir == false`）⇒ 面板会把它当成文件 ⇒
    /// 双击就去开编辑器 ⇒ 而服务端 `stat`（**跟随**软链）会说「这是目录」
    /// ⇒ 于是弹一句「/bin 是目录，无法用文本查看/编辑器打开」，还留下一个
    /// 空编辑器页。⇒ 先问一句「它到底指向什么」，再决定是**进目录**还是
    /// **开编辑器**。
    ///
    /// ⚠️ 这里的 `metadata()` 是 **stat**（跟随软链）；要**不跟随**得用
    /// `symlink_metadata()` —— 面板列表里的软链标记就是靠「不跟随」拿到的。
    pub async fn path_kind(&self, path: &str) -> BackendResult<PathKind> {
        let md = self
            .sftp()
            .metadata(path)
            .await
            .map_err(|e| BackendError(trf!("获取 {path} 属性失败: {e}", path = path, e = e)))?;
        // ⚠️ 有些服务器不回报 permissions ⇒ 分不出目录/文件 ⇒ **当成文件**
        //    （编辑器会自己报「读不了」；当成目录反而会弹「打开目录失败」，
        //    看着像程序坏了）。
        let Some(perms) = md.permissions else {
            return Ok(PathKind::File);
        };
        Ok(match perms & 0o170000 {
            0o040000 => PathKind::Dir,
            0o100000 => PathKind::File,
            _ => PathKind::Other,
        })
    }

    /// 读取文本查看/编辑器要打开的文件，最多 `max` 字节。
    ///
    /// 先 stat 挡掉目录和明显超限的文件；再用 `take(max + 1)` 兜住
    /// "stat 之后文件又长大了"的竞态——多读一个字节就足以判断超限，
    /// 不会把几个 GB 的文件读进内存。
    pub async fn read_file_limited(&self, path: &str, max: u64) -> BackendResult<Vec<u8>> {
        let md = self
            .sftp()
            .metadata(path)
            .await
            .map_err(|e| BackendError(trf!("获取 {path} 属性失败: {e}", path = path, e = e)))?;
        if md.is_dir() {
            return Err(BackendError(trf!("{path} 是目录，无法用文本查看/编辑器打开", path = path)));
        }
        // 有些服务器 stat 不回 permissions；那种情况下无法判断类型，
        // 交给后面的 open 自己报错，别把普通文件误判成特殊文件。
        if md.permissions.is_some() && !md.is_regular() {
            return Err(BackendError(trf!("{path} 不是普通文件，内置查看/编辑器只处理文本文件", path = path)));
        }
        if let Some(size) = md.size {
            if size > max {
                return Err(BackendError(trf!("文件 {path} 大小 {v1}，超过内置查看/编辑上限 {v2}", path = path, v1 = human_size(size), v2 = human_size(max))));
            }
        }
        let f = self
            .sftp()
            .open_with_flags(path, OpenFlags::READ)
            .await
            .map_err(|e| BackendError(trf!("打开远程文件 {path} 失败: {e}", path = path, e = e)))?;
        let mut limited = f.take(max.saturating_add(1));
        let mut data = Vec::new();
        limited
            .read_to_end(&mut data)
            .await
            .map_err(|e| BackendError(trf!("读取远程文件 {path} 失败: {e}", path = path, e = e)))?;
        if data.len() as u64 > max {
            return Err(BackendError(trf!("文件 {path} 超过内置查看/编辑上限 {v1}", path = path, v1 = human_size(max))));
        }
        Ok(data)
    }

    /// 把编辑器内容写回远端：先写同目录临时文件，再原子改名覆盖正式文件。
    ///
    /// 直接 `TRUNCATE` 打开正式文件再写，网络一断就会留下半个文件；
    /// 这里宁可多一次 rename。权限位从原文件抄到临时文件（属性不保留的
    /// 服务器上只是尽力而为，不因此判保存失败）。符号链接会被改名替换成
    /// 普通文件——这是原子写的代价，与"写坏原文件"相比选前者。
    pub async fn write_file_atomic(&self, path: &str, data: &[u8]) -> BackendResult<()> {
        let old = self.sftp().metadata(path).await.ok();
        if let Some(m) = &old {
            if m.is_dir() {
                return Err(BackendError(trf!("{path} 是目录，无法写入文本内容", path = path)));
            }
            if m.permissions.is_some() && !m.is_regular() {
                return Err(BackendError(trf!("{path} 不是普通文件，无法写入文本内容", path = path)));
            }
        }
        let perm = old
            .as_ref()
            .and_then(|m| m.permissions)
            .map(|p| p & 0o7777);
        let tmp = edit_temp_path(path);
        let mut attrs = FileAttributes::empty();
        attrs.permissions = perm;

        let mut f = self
            .sftp()
            .open_with_flags_and_attributes(
                &tmp,
                OpenFlags::CREATE | OpenFlags::TRUNCATE | OpenFlags::WRITE,
                attrs,
            )
            .await
            .map_err(|e| BackendError(trf!("创建临时文件 {tmp} 失败: {e}", tmp = tmp, e = e)))?;
        if let Err(e) = f.write_all(data).await {
            let _ = f.shutdown().await;
            let _ = self.sftp().remove_file(&tmp).await;
            return Err(BackendError(trf!("写入远程文件 {path} 失败: {e}", path = path, e = e)));
        }
        if let Err(e) = f.shutdown().await {
            let _ = self.sftp().remove_file(&tmp).await;
            return Err(BackendError(trf!("写入远程文件 {path} 失败: {e}", path = path, e = e)));
        }
        if let Some(p) = perm {
            let mut md = FileAttributes::empty();
            md.permissions = Some(p);
            if let Err(e) = self.sftp().set_metadata(&tmp, md).await {
                eprintln!("{}", trf!("PuTTYPlus: 保留 {path} 的权限位失败（不影响内容）: {e}", path = path, e = e));
            }
        }
        if let Err(e) = self.rename_over(&tmp, path).await {
            let _ = self.sftp().remove_file(&tmp).await;
            return Err(e);
        }
        Ok(())
    }

    /// 递归删除远端文件/目录树。
    pub async fn remove_rec(&self, path: &str) -> BackendResult<()> {
        self.remove_rec_inner(path, 0).await
    }

    fn remove_rec_inner<'a>(&'a self, path: &'a str, depth: usize) -> BoxFutU<'a> {
        Box::pin(async move {
            if depth > MAX_DEPTH {
                return Err(BackendError(trf!("目录层级过深（超过 {MAX_DEPTH} 层），已中止: {path}", MAX_DEPTH = MAX_DEPTH, path = path)));
            }
            let md = self
                .sftp()
                .metadata(path)
                .await
                .map_err(|e| BackendError(trf!("获取 {path} 属性失败: {e}", path = path, e = e)))?;
            let is_dir = (md.permissions.unwrap_or(0) & 0o170000) == 0o040000;

            if !is_dir {
                self.sftp()
                    .remove_file(path)
                    .await
                    .map_err(|e| BackendError(trf!("删除 {path} 失败: {e}", path = path, e = e)))?;
                return Ok(());
            }
            let rd = self
                .sftp()
                .read_dir(path)
                .await
                .map_err(|e| BackendError(trf!("打开目录 {path} 失败: {e}", path = path, e = e)))?;
            for entry in rd {
                let name = entry.file_name();
                if name == "." || name == ".." {
                    continue;
                }
                let sub = path_join(path, &name);
                self.remove_rec_inner(&sub, depth + 1).await?;
            }
            self.sftp()
                .remove_dir(path)
                .await
                .map_err(|e| BackendError(trf!("删除目录 {path} 失败: {e}", path = path, e = e)))?;
            Ok(())
        })
    }

    /// 递归上传本地 src 到远程 dst_dir/<basename(src)>。
    ///
    /// ⚠️ **阶段 246**：先**扫一遍**本地目录树拿到**计划**（一共有哪些文件），
    ///   再**逐个**传 ⇒ 界面能（①）按**完成的文件数**算目录进度
    ///   （用户 2026-12-30：「下载文件夹的进度应该是按完成的文件数来算」）
    ///   （②）把传输队列画成**树**（点文件夹 ⇒ 每个文件一行，各有各的进度）。
    /// 递归上传。Ok(false) = 单文件因"跳过已存在"策略未传输。
    pub async fn upload_rec(
        &self,
        src: &str,
        dst_dir: &str,
        progress: &ProgressSink,
        conflict: XferConflict,
        note: &XferNote,
    ) -> BackendResult<bool> {
        // ⚠️ **src 是本地路径**（Windows 上是 `C:\dir\a.txt`）⇒ 取名要用
        // 本地语义；dst_dir 是**远端** ⇒ 仍是 POSIX 拼接。
        let dst = path_join(dst_dir, &localpath::basename(src));
        let plan = scan_local_plan(src)?;
        // ⚠️ **先把计划报出去**：界面据此把队列画成**树**（阶段 246）
        progress.report_file(&FileEvent::Plan {
            dir: plan.dir,
            files: plan.files.clone(),
        });
        // 建目录（**父目录在前** ⇒ 逐个建就有序）
        if plan.dir {
            if let Err(e) = self.sftp().create_dir(&dst).await {
                if !self.is_dir(&dst).await {
                    return Err(BackendError(trf!(
                        "创建远程目录 {rdst} 失败: {e}",
                        rdst = dst,
                        e = e
                    )));
                }
            }
        }
        for d in &plan.dirs {
            let rdst = path_join(&dst, d);
            if let Err(e) = self.sftp().create_dir(&rdst).await {
                if !self.is_dir(&rdst).await {
                    return Err(BackendError(trf!(
                        "创建远程目录 {rdst} 失败: {e}",
                        rdst = rdst,
                        e = e
                    )));
                }
            }
        }
        let mut skipped = false;
        for (idx, f) in plan.files.iter().enumerate() {
            let lsrc = rel_to_local(Path::new(src), &f.rel).to_string_lossy().into_owned();
            let rdst = path_join(&dst, &f.rel);
            // 冲突预检：跳过已存在的目标文件
            if conflict == XferConflict::Skip
                && self.sftp().try_exists(&rdst).await.unwrap_or(false)
            {
                skipped = true;
                progress.report_file(&FileEvent::Skipped { idx });
                continue;
            }
            progress.report_file(&FileEvent::Start { idx });
            match self
                .upload_file(&lsrc, &rdst, progress, note, Some((idx, f)))
                .await
            {
                Ok(_) => {
                    progress.report_file(&FileEvent::Done { idx });
                }
                Err(e) => {
                    progress.report_file(&FileEvent::Failed {
                        idx,
                        msg: e.0.clone(),
                    });
                    return Err(e);
                }
            }
        }
        // ⚠️ **语义照旧**：只有「顶层就是**单个文件** ＋ 被跳过」才算 Skip
        //   （目录里跳过了几个文件 ⇒ 整体还是「完成」，与老实现一致）
        Ok(!(skipped && !plan.dir && plan.files.len() == 1))
    }

    /// 递归下载远程 src 到本地 dst_dir/<basename(src)>。
    ///
    /// ⚠️ **阶段 246**：先**扫一遍**远端目录树拿到**计划**（一共有哪些文件），
    ///   再**逐个**传 ⇒ 目录进度按**完成的文件数**算，队列画成**树**
    ///   （点文件夹 ⇒ 每个文件一行，各有各的进度）。
    /// 递归下载。Ok(false) = 单文件因"跳过已存在"策略未传输。
    pub async fn download_rec(
        &self,
        src: &str,
        dst_dir: &str,
        progress: &ProgressSink,
        conflict: XferConflict,
        note: &XferNote,
    ) -> BackendResult<bool> {
        // ⚠️ **dst_dir 是本地目录**（Windows 上是 `C:\dir`）⇒ 用本地语义拼；
        // src 是**远端**路径 ⇒ 取名仍是 POSIX 语义。
        let dst = localpath::join(dst_dir, &path_basename(src));
        let plan = self.scan_remote_plan(src).await?;
        // ⚠️ **先把计划报出去**：界面据此把队列画成**树**（阶段 246）
        progress.report_file(&FileEvent::Plan {
            dir: plan.dir,
            files: plan.files.clone(),
        });
        // 建本地目录
        if plan.dir {
            tokio::fs::create_dir_all(&dst).await.map_err(|e| {
                BackendError(trf!("创建本地目录 {v0} 失败: {e}", e = e, v0 = dst))
            })?;
        }
        for d in &plan.dirs {
            let ldst = rel_to_local(Path::new(&dst), d);
            tokio::fs::create_dir_all(&ldst).await.map_err(|e| {
                BackendError(trf!(
                    "创建本地目录 {v0} 失败: {e}",
                    e = e,
                    v0 = ldst.display()
                ))
            })?;
        }
        let mut skipped = false;
        for (idx, f) in plan.files.iter().enumerate() {
            let rsrc = path_join(src, &f.rel);
            let ldst = rel_to_local(Path::new(&dst), &f.rel);
            // 冲突预检：跳过已存在的本地目标文件
            if conflict == XferConflict::Skip && ldst.is_file() {
                skipped = true;
                progress.report_file(&FileEvent::Skipped { idx });
                continue;
            }
            progress.report_file(&FileEvent::Start { idx });
            match self
                .download_file(&rsrc, &ldst, progress, note, Some((idx, f)))
                .await
            {
                Ok(_) => {
                    progress.report_file(&FileEvent::Done { idx });
                }
                Err(e) => {
                    progress.report_file(&FileEvent::Failed {
                        idx,
                        msg: e.0.clone(),
                    });
                    return Err(e);
                }
            }
        }
        // ⚠️ **语义照旧**：只有「顶层就是**单个文件** ＋ 被跳过」才算 Skip
        Ok(!(skipped && !plan.dir && plan.files.len() == 1))
    }

    /// 扫描**远端**目录树 ⇒ 传输计划（阶段 246）。
    ///
    /// ⚠️ **为什么先扫一遍**：目录进度要按**完成的文件数**算 ⇒ 得**事先**
    ///   知道一共有几个文件 ⇒ 扫描时顺带把每个文件的大小也记下来
    ///   （树形队列里每个文件一行，各有各的进度 ＋ 大小）。
    ///
    /// ⚠️ **软链要单独问一句**：目录列表里的软链是「软链自己」（不是目录）
    ///   ⇒ 得 stat 一下（**跟随**软链）才知道它后面是不是个目录
    ///   ——不然会把「指向目录的软链」当成文件去下载。
    async fn scan_remote_plan(&self, root: &str) -> BackendResult<TransferPlan> {
        let md = self
            .sftp()
            .metadata(root)
            .await
            .map_err(|e| BackendError(trf!("获取 {path} 属性失败: {e}", path = root, e = e)))?;
        let is_dir = (md.permissions.unwrap_or(0) & 0o170000) == 0o040000;
        if !is_dir {
            let name = path_basename(root).to_string();
            return Ok(TransferPlan {
                dir: false,
                files: vec![FileRef {
                    rel: name.clone(),
                    name,
                    size: md.size.unwrap_or(0),
                }],
                dirs: Vec::new(),
            });
        }
        let mut plan = TransferPlan {
            dir: true,
            files: Vec::new(),
            dirs: Vec::new(),
        };
        // ⚠️ **用显式栈，不用递归**：递归要借用 `&mut plan`
        //   ⇒ async 里借用来借用去很容易踩生命周期 ⇒ 栈迭代更省事。
        let mut stack: Vec<(String, String, usize)> = vec![(root.to_string(), String::new(), 0)];
        while let Some((dir, rel, depth)) = stack.pop() {
            if depth > MAX_DEPTH {
                return Err(BackendError(trf!(
                    "目录层级过深（超过 {MAX_DEPTH} 层），已中止: {lsrc}",
                    lsrc = dir
                )));
            }
            let items = self.list(&dir).await?;
            for e in items {
                let rsub = path_join(&dir, &e.name);
                let sub_rel = if rel.is_empty() {
                    e.name.clone()
                } else {
                    path_join(&rel, &e.name)
                };
                let is_dir = if e.is_link {
                    // ⚠️ **软链**：stat（跟随）才知道它后面是什么
                    matches!(self.path_kind(&rsub).await, Ok(PathKind::Dir))
                } else {
                    e.is_dir
                };
                if is_dir {
                    plan.dirs.push(sub_rel.clone());
                    stack.push((rsub, sub_rel, depth + 1));
                } else {
                    plan.files.push(FileRef {
                        rel: sub_rel,
                        name: e.name,
                        size: e.size,
                    });
                }
            }
        }
        Ok(plan)
    }

    /// 上传一个文件：**瞬时错误自动重试**（重试时接着断点续传往下传）。
    ///
    /// ⚠️ **为什么要有重试**：大文件上传动辄几十分钟，中间一次网络抖动
    ///    就足以让整个文件前功尽弃 ⇒ 用户还得从头再来 ⇒ 瞬时错误（网络/
    ///    超时）**自动重试**，而且**接着分片往下传**。
    ///
    /// ⚠️ **`ctx`** = 文件级事件上下文（阶段 246：目录传输的树形进度）：
    ///   `Some((下标, 文件))` ⇒ 每传一块就报一次「这个文件传了多少」。
    pub(crate) async fn upload_file(
        &self,
        lpath: &str,
        rpath: &str,
        progress: &ProgressSink,
        note: &XferNote,
        ctx: Option<(usize, &FileRef)>,
    ) -> BackendResult<bool> {
        let mut attempt = 0usize;
        loop {
            match self.upload_once(lpath, rpath, progress, note, ctx).await {
                Ok(v) => return Ok(v),
                Err(TxErr::Transient(_)) if attempt < XFER_RETRY => {
                    attempt += 1;
                    let wait = XFER_RETRY_BACKOFF_MS
                        [(attempt - 1).min(XFER_RETRY_BACKOFF_MS.len() - 1)];
                    tokio::time::sleep(std::time::Duration::from_millis(wait)).await;
                }
                Err(e) => return Err(e.into_backend()),
            }
        }
    }

    /// 上传一次（`upload_file` 的单次尝试）。
    async fn upload_once(
        &self,
        lpath: &str,
        rpath: &str,
        progress: &ProgressSink,
        note: &XferNote,
        ctx: Option<(usize, &FileRef)>,
    ) -> Result<bool, TxErr> {
        let meta = std::fs::metadata(lpath)
            .map_err(|e| TxErr::Fatal(trf!("获取本地 {lpath} 失败: {e}", lpath = lpath, e = e)))?;
        let total = meta.len();
        let src = Mark::new(total, meta_mtime(&meta));
        let part = resume::part_name(rpath);
        // mark 键带上连接标识：两台同名主机的半截文件不能互相续
        let key = format!("up|{}|{part}", self.id);

        let mut f = tokio::fs::File::open(lpath)
            .await
            .map_err(|e| TxErr::Fatal(trf!("打开本地文件 {lpath} 失败: {e}", lpath = lpath, e = e)))?;

        let (offset, flags) = match self.plan_resume(&key, &part, false, src).await {
            Some(off) => (off, OpenFlags::CREATE | OpenFlags::WRITE),
            None => (0, OpenFlags::CREATE | OpenFlags::TRUNCATE | OpenFlags::WRITE),
        };
        let mut rf = self
            .sftp()
            .open_with_flags(&part, flags)
            .await
            .map_err(|e| TxErr::Fatal(trf!("创建远程文件 {part} 失败: {e}", part = part, e = e)))?;
        if offset > 0 {
            rf.seek(std::io::SeekFrom::Start(offset))
                .await
                .map_err(|e| {
                    TxErr::Fatal(trf!("定位远程分片 {part} 失败: {e}", part = part, e = e))
                })?;
        }
        if offset > 0 {
            f.seek(std::io::SeekFrom::Start(offset))
                .await
                .map_err(|e| {
                    TxErr::Fatal(trf!("定位本地文件 {lpath} 失败: {e}", lpath = lpath, e = e))
                })?;
        }

        // mark 在开写时就落盘：进程被杀/断电走的不是错误分支，
        // 那时要是还没写 mark，下次就续不上了
        resume::save_mark(&key, &src);

        let mut buf = vec![0u8; XFER_CHUNK];
        let mut done: u64 = offset;
        let result: Result<(), TxErr> = loop {
            let n = match f.read(&mut buf).await {
                Ok(0) => break Ok(()),
                Ok(n) => n,
                // 读本地文件失败 = 磁盘/系统的问题 ⇒ 重试没用
                Err(e) => {
                    break Err(TxErr::Fatal(trf!("读取 {lpath} 失败: {e}", lpath = lpath, e = e)))
                }
            };
            // ⚠️ **写远端**：网络类错误是**瞬时**的 ⇒ 值得重试
            if let Err(e) = self.write_watched(&mut rf, &buf[..n], &part).await {
                break Err(TxErr::Transient(e.0));
            }
            done += n as u64;
            if progress.report(done, total, path_basename(rpath)) {
                break Err(TxErr::Cancelled(tr("已取消").into()));
            }
            // ⚠️ **文件级事件**（阶段 246）：目录传输的树形进度靠它
            //   （每个文件一行，各有各的字节进度）。
            if let Some((idx, _)) = ctx {
                if progress.report_file(&FileEvent::Bytes { idx, done, total }) {
                    break Err(TxErr::Cancelled(tr("已取消").into()));
                }
            }
        };
        let _ = rf.shutdown().await;

        if let Err(e) = result {
            match e {
                // 取消 / 瞬时错误：**留着分片** ⇒ 重试或下次能接着传
                TxErr::Cancelled(_) => {
                    progress.report(done, total, path_basename(rpath));
                }
                TxErr::Transient(_) => {}
                // 确定性错误：留着分片只会让人以为"传过" ⇒ 删掉
                TxErr::Fatal(_) => {
                    self.discard_part(&key, &part, false).await;
                }
            }
            return Err(e);
        }

        // 校验过了才改名：正式名一旦出现就该是完整的
        self.verify_checksum(&key, &part, lpath, note)
            .await
            .map_err(|e| TxErr::Fatal(e.0))?;
        self.rename_over(&part, rpath)
            .await
            .map_err(|e| TxErr::Fatal(e.0))?;
        resume::clear_mark(&key);
        Ok(true)
    }

    /// 改名，**允许覆盖已存在的目标**。
    ///
    /// 为什么需要它：OpenSSH 的 sftp-server 实现 `SSH_FXP_RENAME` 时，
    /// 只要目标存在就直接返回 `Failure`（SFTP 规格就是"已存在不许静默
    /// 覆盖"）。而 russh-sftp 没有暴露 `posix-rename@openssh.com` 扩展，
    /// 所以"覆盖上传一个已存在的文件"会**必然失败在最后一步改名**——
    /// 而那恰恰是最常见的操作（重传一个改过的文件、镜像一个更新过的文件）。
    ///
    /// 做法：先按正常改名试，只有失败**且目标确实存在**时才删掉目标再改
    /// 一次。这样在"rename 本来就能覆盖"的服务器上仍然是原子的，只有在
    /// 拒绝覆盖的服务器上才退化为 remove + rename。
    ///
    /// 代价要说清楚：那一步存在一个"旧文件已删、新文件还没就位"的小窗口。
    /// 远端要是有守护进程盯着这个目录，理论上能看见中间态。
    async fn rename_over(&self, old: &str, new: &str) -> BackendResult<()> {
        match self.sftp().rename(old, new).await {
            Ok(()) => Ok(()),
            Err(e) => {
                if !self.sftp().try_exists(new).await.unwrap_or(false) {
                    return Err(BackendError(trf!("把 {old} 改名为 {new} 失败: {e}", old = old, new = new, e = e)));
                }
                self.sftp()
                    .remove_file(new)
                    .await
                    .map_err(|x| BackendError(trf!("覆盖前删除旧文件 {new} 失败: {x}", new = new, x = x)))?;
                self.sftp()
                    .rename(old, new)
                    .await
                    .map_err(|x| BackendError(trf!("把 {old} 改名为 {new} 失败: {x}", old = old, new = new, x = x)))
            }
        }
    }

    /// 读一块：**与「整条连接无进展」赛跑**。
    ///
    /// ⚠️ **为什么不用库里那个每请求超时**：它量的是「请求发出 → 收到应答」，
    ///    **含服务端排队**；客户端一次预取 16 个 READ（每块 256KB）、并发任务
    ///    还共用一条通道 ⇒ 慢链路上排队几十秒很正常 ⇒ 拿它判死活 =
    ///    **把慢链误判成「服务器没响应」**（老毛病：大文件必报
    ///    「读取 … 失败: Timeout」）。
    ///
    /// 这里改成看**进展**：只要**这条连接上**还有数据在动（哪怕是别的文件
    ///    在传）就继续等；真的一个字节都不来（停滞超过自适应上限）才判死。
    ///
    /// ⚠️ **上限是自适应的**（`backend::meter`）：按**实测**单块耗时放大
    ///    ⇒ 慢链路自动放宽、快链路自动收紧 ⇒ **换网络不用重调任何常数**。
    async fn read_watched(
        &self,
        r: &mut (impl tokio::io::AsyncRead + Unpin),
        buf: &mut [u8],
        what: &str,
    ) -> BackendResult<usize> {
        let t0 = std::time::Instant::now();
        let read = r.read(buf);
        tokio::pin!(read);
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(1));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                res = &mut read => {
                    let n = res
                        .map_err(|e| BackendError(trf!("读取 {what} 失败: {e}", what = what, e = e)))?;
                    if n > 0 {
                        self.meter.note(n as u64, t0.elapsed().as_millis() as u64);
                    }
                    return Ok(n);
                }
                _ = tick.tick() => {
                    let limit = self.meter.stall_limit_ms();
                    if super::meter::stalled(
                        self.meter.idle_ms(),
                        t0.elapsed().as_millis() as u64,
                        limit,
                    ) {
                        return Err(BackendError(trf!(
                            "服务器 {secs} 秒没有响应，已中止",
                            secs = limit / 1000
                        )));
                    }
                }
            }
        }
    }

    /// 写一块：与 `read_watched` 同一套判据（上传方向）。
    async fn write_watched(
        &self,
        w: &mut (impl tokio::io::AsyncWrite + Unpin),
        buf: &[u8],
        what: &str,
    ) -> BackendResult<usize> {
        let t0 = std::time::Instant::now();
        let mut written = 0usize;
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(1));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        while written < buf.len() {
            let fut = w.write(&buf[written..]);
            tokio::pin!(fut);
            let mut got = false;
            while !got {
                tokio::select! {
                    res = &mut fut => {
                        let n = res
                            .map_err(|e| BackendError(trf!("写入 {what} 失败: {e}", what = what, e = e)))?;
                        if n == 0 {
                            return Err(BackendError(trf!("写入 {what} 失败: 连接已关闭", what = what)));
                        }
                        written += n;
                        got = true;
                    }
                    _ = tick.tick() => {
                        let limit = self.meter.stall_limit_ms();
                        if super::meter::stalled(
                            self.meter.idle_ms(),
                            t0.elapsed().as_millis() as u64,
                            limit,
                        ) {
                            return Err(BackendError(trf!(
                                "服务器 {secs} 秒没有响应，已中止",
                                secs = limit / 1000
                            )));
                        }
                    }
                }
            }
        }
        if written > 0 {
            self.meter.note(written as u64, t0.elapsed().as_millis() as u64);
        }
        Ok(written)
    }

    /// 下载一个文件：**瞬时错误自动重试**（重试时接着断点续传往下传）。
    async fn download_file(
        &self,
        rpath: &str,
        lpath: &Path,
        progress: &ProgressSink,
        note: &XferNote,
        ctx: Option<(usize, &FileRef)>,
    ) -> BackendResult<bool> {
        let mut attempt = 0usize;
        loop {
            match self.download_once(rpath, lpath, progress, note, ctx).await {
                Ok(v) => return Ok(v),
                Err(TxErr::Transient(_)) if attempt < XFER_RETRY => {
                    attempt += 1;
                    let wait = XFER_RETRY_BACKOFF_MS
                        [(attempt - 1).min(XFER_RETRY_BACKOFF_MS.len() - 1)];
                    tokio::time::sleep(std::time::Duration::from_millis(wait)).await;
                }
                Err(e) => return Err(e.into_backend()),
            }
        }
    }

    /// 下载一次（`download_file` 的单次尝试）。
    async fn download_once(
        &self,
        rpath: &str,
        lpath: &Path,
        progress: &ProgressSink,
        note: &XferNote,
        ctx: Option<(usize, &FileRef)>,
    ) -> Result<bool, TxErr> {
        let md = self
            .sftp()
            .metadata(rpath)
            .await
            .map_err(|e| TxErr::Fatal(trf!("获取 {rpath} 属性失败: {e}", rpath = rpath, e = e)))?;
        let total = md.size.unwrap_or(0);
        let src = Mark::new(total, md.mtime.unwrap_or(0));
        let lpart = resume::part_path(lpath);
        let rpart = rpath.to_string();
        let key = format!("down|{}|{rpart}", self.id);

        let lpart_str = lpart.to_string_lossy().into_owned();
        let offset = self.plan_resume(&key, &lpart_str, true, src).await.unwrap_or(0);

        let mut rf = self
            .sftp()
            .open_with_flags(rpath, OpenFlags::READ)
            .await
            .map_err(|e| TxErr::Fatal(trf!("打开远程文件 {rpath} 失败: {e}", rpath = rpath, e = e)))?;
        if offset > 0 {
            rf.seek(std::io::SeekFrom::Start(offset))
                .await
                .map_err(|e| {
                    TxErr::Fatal(trf!("定位远程文件 {rpath} 失败: {e}", rpath = rpath, e = e))
                })?;
        }
        let mut f = tokio::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(offset == 0)
            .open(&lpart)
            .await
            .map_err(|e| {
                TxErr::Fatal(trf!("创建本地分片 {v0} 失败: {e}", e = e, v0 = lpart.display()))
            })?;
        if offset > 0 {
            // 关键：不定位就等于从 0 开始写，把已下好的前半截覆盖掉。
            // OpenOptions 不带 append 时文件位置在开头。
            f.seek(std::io::SeekFrom::Start(offset))
                .await
                .map_err(|e| {
                    TxErr::Fatal(trf!("定位本地分片 {v0} 失败: {e}", e = e, v0 = lpart.display()))
                })?;
        }

        // 同上：mark 必须在开写时就落盘
        resume::save_mark(&key, &src);

        let mut buf = vec![0u8; XFER_CHUNK];
        let mut done: u64 = offset;
        let result: Result<(), TxErr> = loop {
            // ⚠️ **读远端**：与「整条连接无进展」赛跑 ⇒ **有数据在动就不报
            //    超时**；真没动静了才判死（见 `read_watched`）
            let n = match self.read_watched(&mut rf, &mut buf, rpath).await {
                Ok(0) => break Ok(()),
                Ok(n) => n,
                // 读远端失败 = 网络类 ⇒ 瞬时 ⇒ 值得重试
                Err(e) => break Err(TxErr::Transient(e.0)),
            };
            if let Err(e) = f.write_all(&buf[..n]).await {
                break Err(TxErr::Fatal(trf!(
                    "写入本地 {v0} 失败: {e}",
                    e = e,
                    v0 = lpart.display()
                )));
            }
            done += n as u64;
            if progress.report(done, total, path_basename(rpath)) {
                break Err(TxErr::Cancelled(tr("已取消").into()));
            }
            // ⚠️ **文件级事件**（阶段 246）：目录传输的树形进度靠它
            //   （每个文件一行，各有各的字节进度）。
            if let Some((idx, _)) = ctx {
                if progress.report_file(&FileEvent::Bytes { idx, done, total }) {
                    break Err(TxErr::Cancelled(tr("已取消").into()));
                }
            }
        };
        let _ = f.flush().await;

        if let Err(e) = result {
            // 取消与出错都留分片——断网重连后续传比重来快得多
            if done == 0 {
                // 一点没传进去，留个空壳只会让人以为"传过"
                self.discard_part(&key, &lpart_str, true).await;
            }
            return Err(e);
        }

        self.verify_checksum(&key, rpath, &lpart_str, note)
            .await
            .map_err(|e| TxErr::Fatal(e.0))?;
        resume::clear_mark(&key);
        tokio::fs::rename(&lpart, lpath)
            .await
            .map_err(|e| {
                TxErr::Fatal(trf!("把 {v0} 改名为目标失败: {e}", e = e, v0 = lpart.display()))
            })?;
        Ok(true)
    }
}

/* ---------------- 断点续传 / 校验和（3.5） ---------------- */

impl SftpBackend {
/// 决定这次从哪儿开始续；Some(off) = 续，None = 从头。
    ///
    /// `part` 是分片路径（本地 `Path` 或远程字符串，看 `local`）。
    /// 续传不成立时把陈旧分片删掉——留着它只会让用户目录里堆垃圾，
    /// 而下一次续传因为 mark 对不上照样不会用它。
    async fn plan_resume(
        &self,
        key: &str,
        part: &str,
        local: bool,
        src: Mark,
    ) -> Option<u64> {
        if !crate::settings::xfer_resume() {
            return None;
        }
        let size = if local {
            tokio::fs::metadata(part).await.ok().map(|m| m.len())
        } else {
            self.sftp().metadata(part).await.ok().and_then(|m| m.size)
        };
        let mark = resume::load_mark(key);
        let off = size.and_then(|n| resume::resume_offset(mark, n, &src));
        if off.is_none() {
            self.discard_part(key, part, local).await;
        }
        off
    }

    /// 删掉分片与它的 mark。只动持有分片的那一侧——
    /// 拿同一个字符串去另一侧删同名文件，撞上了就是误删。
    async fn discard_part(&self, key: &str, part: &str, local: bool) {
        if local {
            let _ = tokio::fs::remove_file(part).await;
        } else {
            let _ = self.sftp().remove_file(part).await;
        }
        resume::clear_mark(key);
    }

    /// 传输完成后的 SHA-1 校验。
    ///
    /// `local_part` 是本地那一侧（本地源或本地分片），`remote_part` 是
    /// 远程那一侧。对不上就是**传输坏了**：报失败并删分片，绝不把坏文件
    /// 改名成正式名。服务器没有可用工具时只留一句附注，不算失败。
    async fn verify_checksum(
        &self,
        key: &str,
        remote_part: &str,
        local_part: &str,
        note: &XferNote,
    ) -> BackendResult<()> {
        if !crate::settings::xfer_checksum() {
            return Ok(());
        }
        let local = checksum::sha1_file(Path::new(local_part))
            .map_err(|e| BackendError(trf!("计算 {local_part} 的校验和失败: {e}", local_part = local_part, e = e)))?;
        match checksum::remote_sha1(self, remote_part).await {
            Ok(remote) if remote.eq_ignore_ascii_case(&local) => {
                note.set(tr("已校验 SHA-1"));
                Ok(())
            }
            Ok(remote) => {
                self.discard_part(key, remote_part, false).await;
                Err(BackendError(trf!("校验和不一致（本地 {local} / 远程 {remote}），已删除分片，请重传", local = local, remote = remote)))
            }
            Err(e) => {
                note.set(trf!("未校验：{v0}", v0 = e.0));
                Ok(())
            }
        }
    }
}

/// 递归传输的**计划**（阶段 246）：要传哪些文件、要建哪些目录。
struct TransferPlan {
    /// 源是个**目录**？
    dir: bool,
    /// 文件清单（相对源根的路径 ＋ 大小）。
    files: Vec<FileRef>,
    /// 要建的目录（相对源根；**父目录在前**）。
    dirs: Vec<String>,
}

/// 扫描**本地**目录树 ⇒ 传输计划（阶段 246）。
fn scan_local_plan(root: &str) -> BackendResult<TransferPlan> {
    let meta = std::fs::metadata(root)
        .map_err(|e| BackendError(trf!("获取本地 {lsrc} 失败: {e}", lsrc = root, e = e)))?;
    if !meta.is_dir() {
        let name = localpath::basename(root);
        return Ok(TransferPlan {
            dir: false,
            files: vec![FileRef {
                rel: name.clone(),
                name,
                size: meta.len(),
            }],
            dirs: Vec::new(),
        });
    }
    let mut plan = TransferPlan {
        dir: true,
        files: Vec::new(),
        dirs: Vec::new(),
    };
    scan_local_dir(Path::new(root), "", &mut plan, 0)?;
    Ok(plan)
}

/// 递归扫本地目录（填进计划里）。
fn scan_local_dir(
    dir: &Path,
    rel: &str,
    plan: &mut TransferPlan,
    depth: usize,
) -> BackendResult<()> {
    if depth > MAX_DEPTH {
        return Err(BackendError(trf!(
            "目录层级过深（超过 {MAX_DEPTH} 层），已中止: {lsrc}",
            lsrc = dir.display()
        )));
    }
    let rd = std::fs::read_dir(dir).map_err(|e| {
        BackendError(trf!(
            "打开本地目录 {lsrc} 失败: {e}",
            lsrc = dir.display(),
            e = e
        ))
    })?;
    for ent in rd {
        let Ok(ent) = ent else { continue };
        let name = ent.file_name().to_string_lossy().into_owned();
        let sub_rel = if rel.is_empty() {
            name.clone()
        } else {
            path_join(rel, &name)
        };
        // ⚠️ **拿不到就跳过**（软链断了 / 权限不足）⇒ 别让整个目录传不下去
        let Ok(meta) = std::fs::metadata(ent.path()) else {
            continue;
        };
        if meta.is_dir() {
            plan.dirs.push(sub_rel.clone());
            scan_local_dir(&ent.path(), &sub_rel, plan, depth + 1)?;
        } else {
            plan.files.push(FileRef {
                rel: sub_rel,
                name,
                size: meta.len(),
            });
        }
    }
    Ok(())
}

/// 相对路径（POSIX 分隔）→ 本地路径（**按平台语义**逐段拼）。
///
/// ⚠️ **为什么不能直接 `Path::join(rel)`**：rel 里带的是 `/`（远端语义）
///   ⇒ Windows 上拼出来是 `C:\dir\sub/a.txt` ——能用但不统一 ⇒ 逐段 push 最稳。
fn rel_to_local(base: &Path, rel: &str) -> std::path::PathBuf {
    let mut p = base.to_path_buf();
    for part in rel.split('/').filter(|s| !s.is_empty()) {
        p.push(part);
    }
    p
}

/// 编辑器保存用的远端临时文件：与目标同目录（保证 rename 是同一文件系统内
/// 的原子操作），文件名带进程号 + 纳秒，避免两个窗口同时保存时撞名。
fn edit_temp_path(path: &str) -> String {
    let dir = path_parent(path);
    let n = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    path_join(
        &dir,
        &format!(".puttyplus-edit-{}-{n}.tmp", std::process::id()),
    )
}

/// 本地 mtime → Unix 秒；平台拿不到就 0（mark 只用于同一次传输的连续性判断）。
fn meta_mtime(m: &std::fs::Metadata) -> u32 {
    m.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as u32)
        .unwrap_or(0)
}


#[cfg(test)]
mod tests {
    use super::*;

    /// 造一个临时目录树（本地扫描用）。
    fn tmp_tree(tag: &str) -> std::path::PathBuf {
        let base = std::env::temp_dir().join(format!("pp_sftp_plan_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("sub")).unwrap();
        std::fs::write(base.join("a.txt"), b"12345").unwrap();
        std::fs::write(base.join("sub").join("b.bin"), b"1234567890").unwrap();
        base
    }

    /// 扫描本地目录树 ⇒ 计划里要有**每个文件**（相对路径 ＋ 大小）。
    ///
    /// ⚠️ **这条是阶段 246 的地基**：目录进度按「完成的文件数」算 ⇒
    ///   得先知道一共有几个文件 ⇒ 扫描这一步不能少。
    #[test]
    fn 扫描本地目录拿到文件清单() {
        let base = tmp_tree("tree");
        let plan = scan_local_plan(&base.to_string_lossy()).unwrap();
        assert!(plan.dir, "这是个目录");
        let mut got: Vec<(String, u64)> = plan.files.iter().map(|f| (f.rel.clone(), f.size)).collect();
        got.sort();
        assert_eq!(
            got,
            vec![
                ("a.txt".to_string(), 5),
                ("sub/b.bin".to_string(), 10)
            ]
        );
        assert_eq!(plan.dirs, vec!["sub".to_string()]);
        let _ = std::fs::remove_dir_all(&base);
    }

    /// 顶层就是**单个文件** ⇒ 计划里一个文件，且**不是**目录。
    #[test]
    fn 单个文件不是目录() {
        let base = tmp_tree("one");
        let f = base.join("a.txt");
        let plan = scan_local_plan(&f.to_string_lossy()).unwrap();
        assert!(!plan.dir);
        assert_eq!(plan.files.len(), 1);
        assert_eq!(plan.files[0].rel, "a.txt");
        assert_eq!(plan.files[0].size, 5);
        let _ = std::fs::remove_dir_all(&base);
    }

    /// 相对路径（POSIX 分隔）⇒ 本地路径（逐段拼）。
    ///
    /// ⚠️ **期望值必须按平台算**（2026-12-31，Windows 腿实拍）：拼出来的是
    ///    **本机原生路径** —— Windows 上分隔符是反斜杠（不是正斜杠）⇒
    ///    硬编码正斜杠的期望值会**只在 Windows 上红**（Linux 侧全绿 ⇒ 本地
    ///    闸门看不出这个坑）。⇒ 改成跟 `Path::join` 的结果比。
    #[test]
    fn 相对路径拼成本地路径() {
        let base = Path::new("/tmp/x");
        let p = rel_to_local(base, "sub/a.txt");
        assert_eq!(p, base.join("sub").join("a.txt"));
        // 空相对路径 ⇒ 就是 base 自己
        assert_eq!(rel_to_local(base, ""), base.to_path_buf());
    }

    /// 文件级事件（阶段 246）：计划 ＋ 开始 ＋ 字节 ＋ 完成。
    #[test]
    fn 文件级事件能收到() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen2 = seen.clone();
        let sink = ProgressSink::new(|_d, _t, _n| false).with_file_events(move |ev| {
            seen2.lock().unwrap().push(match ev {
                FileEvent::Plan { dir, files } => format!("plan {dir} {}", files.len()),
                FileEvent::Start { idx } => format!("start {idx}"),
                FileEvent::Bytes { idx, done, .. } => format!("bytes {idx} {done}"),
                FileEvent::Done { idx } => format!("done {idx}"),
                FileEvent::Failed { idx, .. } => format!("failed {idx}"),
                FileEvent::Skipped { idx } => format!("skip {idx}"),
            });
            false
        });
        sink.report_file(&FileEvent::Plan {
            dir: true,
            files: vec![FileRef {
                rel: "a".into(),
                name: "a".into(),
                size: 10,
            }],
        });
        sink.report_file(&FileEvent::Start { idx: 0 });
        sink.report_file(&FileEvent::Bytes {
            idx: 0,
            done: 5,
            total: 10,
        });
        sink.report_file(&FileEvent::Done { idx: 0 });
        let v = seen.lock().unwrap().clone();
        assert_eq!(
            v,
            vec!["plan true 1", "start 0", "bytes 0 5", "done 0"]
        );
    }
}
