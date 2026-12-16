//! PuTTYPlus 库层：除 main 入口外的全部模块（供 bin 与 examples 共用）。

pub mod a11y;
pub mod about;
pub mod active;
pub mod appicon;
pub mod args;
pub mod backend;
pub mod bridge;
pub mod config;
pub mod connmgr;
pub mod dbmgr;
pub mod density;
pub mod emptystate;
pub mod findbar;
pub mod fontfix;
pub mod fwdtable;
pub mod i18n;
pub mod i18n_en;
pub mod jumpterm;
pub mod keymgr;
pub mod keyui;
pub mod layout;
pub mod menu;
pub mod newmenu;
pub mod notify;
pub mod panel;
pub mod platform;
pub mod portmaps;
pub mod portmapui;
pub mod proxies;
pub mod proxyui;
pub mod pwcache;
pub mod recent;
pub mod replay;
pub mod replayui;
pub mod settings;
pub mod settingsui;
pub mod shortcuts;
pub mod shortcutsui;
pub mod sidebar;
pub mod sidebarhost;
pub mod sshfail;
pub mod tabs;
pub mod term;
pub mod termview;
pub mod terms;
pub mod theme;
pub mod topbar;
pub mod uikit;
pub mod topmenus;
pub mod uitest;
pub mod util;
pub mod vault;
pub mod vaultui;
pub mod visual_assets;
pub mod windows;

/* ---------------- 全局文案 lint（阶段 81 / 审计 P2-4、P2-8） ---------------- */

#[cfg(test)]
mod lint_tests {
    use std::path::{Path, PathBuf};

    fn src_dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src")
    }

    fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                rust_files(&p, out);
            } else if p.extension().map(|x| x == "rs").unwrap_or(false) {
                out.push(p);
            }
        }
    }

    /// 取源码里某个函数的**函数体**（按大括号配对）。
    ///
    /// ⚠️ **为什么要它**：有些约定**在运行期看不见**（调用顺序、谁在哪
    ///   一步调了什么）⇒ 只能读源码钉住（与
    ///   [`页签可重排要在挂页之后`] 同一路子）。
    ///
    /// ⚠️ **大括号配对**：函数体里的 `{` `}` 必须成对 ⇒ 注释里若写了
    ///   大括号会算错（所以这两个被读的函数里注释不写大括号）。
    fn fn_body(src: &str, sig: &str) -> String {
        let Some(start) = src.find(sig) else {
            return String::new();
        };
        let Some(open) = src[start..].find('{') else {
            return String::new();
        };
        let body_start = start + open;
        let mut depth = 0i32;
        for (i, c) in src[body_start..].char_indices() {
            match c {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        return src[body_start..body_start + i + 1].to_string();
                    }
                }
                _ => {}
            }
        }
        String::new()
    }

    /// 扫一个文件里的**用户可见字符串字面量**（跳过注释）。
    ///
    /// ⚠️ **必须处理跨行字符串**：界面上的 tooltip 大多是
    /// `"第一行\n\` 换行续写的 —— 只按行扫会把它们**整个漏掉**
    /// （回退验证时才发现：塞进去的错词一条都没报）。
    fn scan_file(src: &str, path: &str, out: &mut Vec<(String, String)>) {
        let chars: Vec<char> = src.chars().collect();
        let mut i = 0usize;
        let mut line = 1usize;
        let mut in_block = false;
        while i < chars.len() {
            let c = chars[i];
            if c == '\n' {
                line += 1;
                i += 1;
                continue;
            }
            if in_block {
                if c == '*' && i + 1 < chars.len() && chars[i + 1] == '/' {
                    in_block = false;
                    i += 2;
                    continue;
                }
                i += 1;
                continue;
            }
            // 行注释
            if c == '/' && i + 1 < chars.len() && chars[i + 1] == '/' {
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
                continue;
            }
            // 块注释
            if c == '/' && i + 1 < chars.len() && chars[i + 1] == '*' {
                in_block = true;
                i += 2;
                continue;
            }
            // 字符字面量 `'"'`：里面的双引号**不是**字符串的开始
            if c == '\'' && i + 2 < chars.len() && chars[i + 1] == '"' && chars[i + 2] == '\'' {
                i += 3;
                continue;
            }
            // **原始字符串**（`r"…"` / `r#"…"#`）：本项目里只有主题的 CSS
            // 用它 ⇒ 整段跳过（CSS 不是界面文案，里面当然有 `**`）。
            if c == 'r' {
                let mut j = i + 1;
                let mut hashes = 0usize;
                while j < chars.len() && chars[j] == '#' {
                    hashes += 1;
                    j += 1;
                }
                if j < chars.len() && chars[j] == '"' {
                    // 找到结尾的 `"` + 同样多的 `#`
                    let mut k = j + 1;
                    while k < chars.len() {
                        if chars[k] == '"' {
                            let mut m = k + 1;
                            let mut h = 0usize;
                            while m < chars.len() && chars[m] == '#' && h < hashes {
                                h += 1;
                                m += 1;
                            }
                            if h == hashes {
                                i = m;
                                break;
                            }
                        }
                        k += 1;
                    }
                    if k < chars.len() {
                        continue;
                    }
                }
            }
            if c == '"' {
                let start_line = line;
                let mut s = String::new();
                i += 1;
                while i < chars.len() {
                    let d = chars[i];
                    if d == '\\' {
                        // 转义（`\` + 换行 = 续行，不算内容）
                        if i + 1 < chars.len() {
                            if chars[i + 1] == '\n' {
                                line += 1;
                            }
                            i += 2;
                            continue;
                        }
                        i += 1;
                        continue;
                    }
                    if d == '"' {
                        i += 1;
                        break;
                    }
                    if d == '\n' {
                        line += 1;
                    }
                    s.push(d);
                    i += 1;
                }
                // ⚠️ **CSS 块不算界面文案**（主题表里的整段 CSS 里面当然有
                // `**`——那是注释，不是给用户看到的字）。
                //
                // ⚠️⚠️⚠️ **判据不能用「同时含 `{` 和 `}`」**（阶段 94 实测）：
                // 那条启发式会把**又长又带 `{}` 占位符的界面文案**整个当成
                // CSS 放过 ⇒ 那段文案里的过时说法**永远查不出来**
                // （用户 2026-11-01 报「录屏的 tooltip 与现在的真实情况显然
                // 已经是不符合了」——那句过时的 tooltip 恰恰是个长
                // `format!`，所以历次 lint 一次都没扫到它）。
                //
                // 现在改成：**有「选择器 + `{`」的行**才算 CSS——本项目的 CSS
                // 全在**原始字符串**（`r#"…"#`）里，压根不会被扫到（见上面的
                // 原始字符串跳过逻辑），这条判据只是双保险。
                let is_css_block = s.len() > 200 && looks_like_css(&s);
                if !is_css_block {
                    out.push((format!("{path}:{start_line}"), s));
                }
                continue;
            }
            i += 1;
        }
    }

    /// 这段文字**像不像一段 CSS**。
    ///
    /// 判据：有一行是「**选择器 + `{`」**（去掉空白后 `{` 前面全是 ASCII）。
    /// 本项目的 CSS 全在原始字符串里，本来就扫不到；这里只是**双保险**，
    /// 别再用「含 `{` 又含 `}`」那种判据——那会把长 tooltip 放过（阶段 94）。
    fn looks_like_css(s: &str) -> bool {
        for line in s.lines() {
            let t = line.trim();
            let Some(sel) = t.strip_suffix('{') else {
                continue;
            };
            let sel = sel.trim();
            if !sel.is_empty() && sel.chars().all(|c| c.is_ascii()) {
                return true;
            }
        }
        false
    }

    /// 这个文件是不是「语法高亮的测试语料」文件（lint 要跳过）。
    ///
    /// ⚠️ **不能拿字面量 `"panel/syntax.rs"` 直接 `ends_with`**：
    ///    Windows 上路径是 `…\src\panel\syntax.rs`（**反斜杠**）⇒ 匹配不上
    ///    ⇒ 文件没被跳过 ⇒ 扫到测试语料里的 `**粗体**`
    ///    ⇒ Windows CI 的 lint 用例直接炸（第 7 轮抓到的）。
    ///
    /// ⇒ 先把反斜杠归一成正斜杠再比 —— **与运行平台无关**
    ///    ⇒ Windows 形状的路径也能在 Linux 上测（见下面的用例）。
    fn is_syntax_highlight_src(path: &str) -> bool {
        path.replace('\\', "/").ends_with("panel/syntax.rs")
    }

    /// 源码里所有**用户可见**的字符串字面量（跳过注释）。
    fn user_visible_strings() -> Vec<(String, String)> {
        let mut files = Vec::new();
        rust_files(&src_dir(), &mut files);
        let mut out = Vec::new();
        for f in files {
            // ⚠️ 语法高亮的**测试语料**里故意有 markdown 的 **粗体**
            // （那是高亮器的输入，不是界面文案）⇒ 这个文件跳过。
            if is_syntax_highlight_src(&f.to_string_lossy()) {
                continue;
            }
            let Ok(src) = std::fs::read_to_string(&f) else {
                continue;
            };
            scan_file(&src, &f.to_string_lossy(), &mut out);
        }
        out
    }

    /// 审计 P2-4：GTK 的 tooltip / Label **不渲染 Markdown**，
    /// 写了 `**强调**` 用户看到的就是一堆星号。
    #[test]
    fn 用户可见文案里没有字面的双星号() {
        // ⚠️ 别在测试源码里直接写那两个星号（会把自己扫出来）⇒ 拼出来
        let stars: String = ['*', '*'].iter().collect();
        let bad: Vec<String> = user_visible_strings()
            .into_iter()
            .filter(|(_, s)| s.contains(&stars))
            .map(|(loc, s)| format!("{loc}: {s}"))
            .collect();
        assert!(
            bad.is_empty(),
            "界面文案里出现了字面的双星号（GTK 不渲染 Markdown）：\n{}",
            bad.join("\n")
        );
    }

    /// 跳过语法高亮的测试语料时，**Windows 形状的路径也要认**。
    ///
    /// ⚠️ 第 7 轮 Windows CI 抓到的：跳过判断拿字面量
    ///    `"panel/syntax.rs"` 去 `ends_with` ⇒ Windows 上路径是
    ///    `…\src\panel\syntax.rs` ⇒ **匹配不上** ⇒ 那个文件没被跳过
    ///    ⇒ 扫到测试语料里的 `**粗体**` ⇒ lint 用例炸。
    ///
    /// ⚠️ 这条断言在 **Linux 上就能验**（Windows 形状的路径写成字符串喂进去）
    ///    ⇒ 不用等 Windows CI 才发现。
    #[test]
    fn 跳过语法高亮语料认得反斜杠路径() {
        assert!(is_syntax_highlight_src("/a/puttyplus/src/panel/syntax.rs"));
        // Windows 上 CI 的实际路径形状
        assert!(is_syntax_highlight_src(
            r"D:\a\puttyplus\puttyplus\src\panel\syntax.rs"
        ));
        // 别的文件不能被误跳过
        assert!(!is_syntax_highlight_src("/a/puttyplus/src/panel/other.rs"));
        assert!(!is_syntax_highlight_src("/a/puttyplus/src/syntax.rs"));
    }

    /// 审计 P2-8：统一用「远程」（与「本地」成对），不用「远端」。
    #[test]
    fn 远端这个说法不用了() {
        // ⚠️ 同样别把那个词直接写出来（会把自己扫出来）⇒ 拼出来
        let bad_word: String = ['远', '端'].iter().collect();
        let bad: Vec<String> = user_visible_strings()
            .into_iter()
            .filter(|(_, s)| s.contains(&bad_word))
            .map(|(loc, s)| format!("{loc}: {s}"))
            .collect();
        assert!(
            bad.is_empty(),
            "统一用「远程」（与「本地」成对）：\n{}",
            bad.join("\n")
        );
    }

    /// 录制的说明里**不能再说过时的 asciicast 版本**（阶段 94）。
    ///
    /// 我们**写出**的是 asciicast v3（`replay.rs` 的头是 `"version": 3`），
    /// 只有**读入**才兼容 v2 ⇒ 用户可见文案里孤零零写「asciicast v2」
    /// 是错的（用户 2026-11-01 报「录屏的 tooltip 与现在的真实情况显然
    /// 已经是不符合了」）。
    #[test]
    fn 录制说明不再说过时的asciicast版本() {
        // ⚠️ 同样别把那个词直接写出来（会把自己扫出来）⇒ 拼出来
        let old_ver: String = ["asciicast ", "v2"].concat();
        let both: String = ["/ ", "v3"].concat();
        let bad: Vec<String> = user_visible_strings()
            .into_iter()
            .filter(|(_, s)| s.contains(&old_ver) && !s.contains(&both))
            .map(|(loc, s)| format!("{loc}: {s}"))
            .collect();
        assert!(
            bad.is_empty(),
            "我们写出的是 asciicast v3（只有读入兼容 v2）：\n{}",
            bad.join("\n")
        );
    }

    /// 录制的说明里**不能再声称录了输入**（阶段 94）。
    ///
    /// ⚠️ 旧文案写着「输入是编码后的按键字节」——那是阶段 87 之前的行为。
    /// 现在**输入事件根本不录**（明文密码不落盘）⇒ 照旧说会让人以为
    /// 文件里存着自己敲的密码。
    #[test]
    fn 录制说明不再声称录了输入() {
        // ⚠️ 同样别把那个词直接写出来（会把自己扫出来）⇒ 拼出来
        let bad_words: Vec<String> = [
            ["输入是编码后的", "按键字节"].concat(),
            ["录到的", "按键"].concat(),
        ]
        .into_iter()
        .collect();
        let bad: Vec<String> = user_visible_strings()
            .into_iter()
            .filter(|(_, s)| bad_words.iter().any(|w| s.contains(w)))
            .map(|(loc, s)| format!("{loc}: {s}"))
            .collect();
        assert!(
            bad.is_empty(),
            "我们不录输入事件（明文密码不落盘），文案别这么说：\n{}",
            bad.join("\n")
        );
    }

    /// 复查 N1：页签「可重排」的调用**必须在挂页之后**。
    ///
    /// GTK 要求页**先在 notebook 里**才谈得上可重排；反过来 GTK 报
    /// `gtk_notebook_set_tab_reorderable: assertion 'list != NULL' failed`
    /// 并**静默丢弃**这个标记 ⇒ **所有页签都拖不动**，而且界面不报错。
    ///
    /// ⚠️ GTK4 **没有**读回"这一页可不可重排"的接口 ⇒ 只能断言**源码顺序**
    /// （这类"静默无效"本来就得靠源码/几何断言钉住）。
    #[test]
    fn 页签可重排要在挂页之后() {
        let p = src_dir().join("tabs.rs");
        let src = std::fs::read_to_string(&p).expect("读 tabs.rs");
        let lines: Vec<&str> = src.lines().collect();
        let set_at = lines
            .iter()
            .position(|l| l.contains("set_tab_reorderable(&page_w"))
            .expect("tabs.rs 里应当有 set_tab_reorderable(&page_w …)");
        let app_at = lines
            .iter()
            .position(|l| l.contains("append_page(&page_w"))
            .expect("tabs.rs 里应当有 append_page(&page_w …)");
        assert!(
            app_at < set_at,
            "set_tab_reorderable 必须在 append_page 之后\
             （tabs.rs:{} 在 tabs.rs:{} 之前）\
             ⇒ 顺序反了 GTK 会静默丢弃标记，页签拖不动",
            set_at + 1,
            app_at + 1
        );
    }

    /// ⚠️ **回归钉**：开连接**不许**用 `notebook.next_page()`（用户 2026-11-27）。
    ///
    /// 用户原话：「我新开一个连接，文件面板总是先显示上一个连接的内容，然后才
    /// 切过去」⇒ **根因**：`next_page()` 选的是「**当前页的下一页**」，而新页
    /// 是**追加到末尾**的 ⇒ 选中的不是刚开的那条 ⇒ 而且切页信号里
    /// `current_page()` **还没更新** ⇒ 侧边栏会挂上**上一个连接**的面板。
    ///
    /// ⇒ 改成**显式** `set_current_page(page_num(新页))` + 按**页面控件**挂
    ///   面板（见 `tabs.rs` 的 `open()`）。
    ///
    /// ⚠️ **为什么用源码断言**：那个「闪一下」**在界面上一瞬间就没了**
    ///   ⇒ 冒烟（跑完再看）**抓不到** ⇒ 只能钉住「不许再用这个 API」。
    #[test]
    fn 开连接不许用_next_page() {
        let p = src_dir().join("tabs.rs");
        let src = std::fs::read_to_string(&p).expect("读 tabs.rs");
        // ⚠️ 匹配的是**调用点**（带 `self.` ＋ 分号）⇒ 注释里写的
        //   「不能用 notebook.next_page()」不会把自己扫出来。
        assert!(
            !src.contains("self.notebook.next_page();"),
            "开连接不许用 notebook.next_page()\
             ⇒ 它选的是「当前页的下一页」⇒ 侧边栏会先挂上「上一个连接」的面板\
             ⇒ 用户看到「先显示上一个连接的文件，再切过去」（用户 2026-11-27）\
             ⇒ 改成 set_current_page(page_num(新页))"
        );
    }

    /// ⚠️ **回归钉**：救 SFTP 的**时机**（用户 2026-11-27）。
    ///
    /// 用户原话：「有时候连接断开，然后我点击重连接term，会报 sftp连接失败，
    /// 是否因为sftp连接太早，他应该等到term连接完再连？」——**正是如此**：
    /// 进程内 SSH 下终端与文件面板**共用同一条连接**（连接中枢）⇒ 终端
    /// **刚开始**重连时那条连接**还没换掉** ⇒ SFTP 抢到的可能是**那条将死
    /// 的连接** ⇒ 开通道失败 ⇒ 弹「SFTP 连接失败」。
    ///
    /// ⇒ **重连钩子**（终端**刚开始**重连）**不许**当场救 SFTP；
    ///   **存活钩子**（会话**真的起来**）才救。
    ///
    /// ⚠️ **为什么用源码断言**：这两个钩子的时序**在界面上看不见**
    ///   ⇒ 只能钉「谁在哪一步调了什么」（与上面的
    ///   [`页签可重排要在挂页之后`] 同一路子）。
    #[test]
    fn 救sftp要等终端会话就绪() {
        let p = src_dir().join("tabs.rs");
        let src = std::fs::read_to_string(&p).expect("读 tabs.rs");
        let reconnect_hook = fn_body(&src, "fn install_reconnect_hook");
        assert!(
            !reconnect_hook.contains("reconnect_sftp_if_dead"),
            "重连钩子里不许当场救 SFTP\
             ⇒ 那一刻共享连接还没换好 ⇒ SFTP 会抢到那条将死的连接\
             ⇒ 弹「SFTP 连接失败」（用户 2026-11-27）"
        );
        assert!(
            reconnect_hook.contains("note_term_reconnecting"),
            "重连钩子应当记一笔「终端正在重连」"
        );
        let alive_hook = fn_body(&src, "fn install_alive_hook");
        assert!(
            alive_hook.contains("note_term_session_ready"),
            "会话「真的起来」的钩子里才救 SFTP\
             ⇒ 用户 2026-11-27：「sftp 连接太早 ⇒ 报 SFTP 连接失败」"
        );
    }

    /// ⚠️ **回归钉**：凭据库状态标志**只许建一处**（阶段 92）。
    ///
    /// 用户 2026-11-01 报「界面上有两处『凭证库 已锁定』是否重复」——
    /// 顶栏（`main.rs`）与**侧栏标题栏**（`sidebar.rs`）各建了一个徽标，
    /// 同一个状态在屏幕上出现两次。
    ///
    /// 留的是**侧栏那个**（阶段 77a/77b 的既定设计：那儿是配连接、勾
    /// 「记住密码」的地方）；顶栏那个已删。
    #[test]
    fn 凭据库标志只建一处() {
        // ⚠️ 名字**拼出来**：直接写会把自己扫出来
        let ctor = format!("{}badge_button(", "vaultui::");
        let mut files = Vec::new();
        rust_files(&src_dir(), &mut files);
        let mut hits: Vec<String> = Vec::new();
        for f in files {
            let Ok(src) = std::fs::read_to_string(&f) else {
                continue;
            };
            for (i, line) in src.lines().enumerate() {
                let t = line.trim_start();
                if t.starts_with("//") {
                    continue;
                }
                if line.contains(&ctor) {
                    hits.push(format!("{}:{}: {}", f.display(), i + 1, line.trim()));
                }
            }
        }
        assert_eq!(
            hits.len(),
            1,
            "凭据库状态标志只许建一处（现在建了 {} 处）：\n{}\n\
             顶栏那个已删（阶段 92）——同一个状态显示两次就是重复。",
            hits.len(),
            hits.join("\n")
        );
    }

    /// ⚠️ **回归钉**：顶栏**不再有「＋新建」按钮**（阶段 92c）。
    ///
    /// 用户 2026-11-01：「顶栏的加号也可以去掉了」——同一个「新建」入口出现
    /// 两遍（侧栏标题栏已经有一个，菜单项与顶栏那份**完全相同**：
    /// `NewEntry::items()` 对 TopBar / Sidebar 都给全集）⇒ 重复。
    ///
    /// 顶栏那个删了之后，"新建"只剩侧栏那一个 ⇒ 这条防它又长回来。
    #[test]
    fn 顶栏不再建新建按钮() {
        let src = std::fs::read_to_string(src_dir().join("main.rs")).expect("读 main.rs");
        // ⚠️ 名字**拼出来**：直接写会把自己扫出来
        let needle = format!("{}TopBar", "NewEntry::");
        let hits: Vec<String> = src
            .lines()
            .filter(|l| {
                let t = l.trim_start();
                !t.starts_with("//") && l.contains(&needle)
            })
            .map(|l| l.trim().to_string())
            .collect();
        assert!(
            hits.is_empty(),
            "顶栏不该再建「＋新建」按钮（侧栏已经有一个，菜单项完全相同）：\n{}",
            hits.join("\n")
        );
    }

    /// 审计 P2-7：图标按钮**统一**走 `a11y::icon_button`。    ///
    /// 绕过去建按钮 ⇒ 可访问名称没人管 ⇒ 读屏只会念"按钮"。
    /// （`a11y.rs` 里那个 helper 自己当然要用底下的构造器。）
    #[test]
    fn 图标按钮统一走可访问构件() {
        let mut files = Vec::new();
        rust_files(&src_dir(), &mut files);
        let mut bad = Vec::new();
        // ⚠ 构造器名字**拼出来**：直接写会把这条 lint 自己扫出来
        let ctor = format!("{}from_icon_name(", "gtk::Button::");
        for f in files {
            let Ok(src) = std::fs::read_to_string(&f) else {
                continue;
            };
            let mut line_no = 0usize;
            for line in src.lines() {
                line_no += 1;
                // 只看代码行：注释里提到构造器不算
                let t = line.trim_start();
                if t.starts_with("//") || t.starts_with("///") || t.starts_with("*") {
                    continue;
                }
                if line.contains(&ctor) && !f.ends_with("a11y.rs") {
                    bad.push(format!(
                        "{}:{}: {}",
                        f.display(),
                        line_no,
                        line.trim()
                    ));
                }
            }
        }
        assert!(
            bad.is_empty(),
            "图标按钮要走 `a11y::icon_button`（否则没有可访问名称）：\n{}",
            bad.join("\n")
        );
    }

    /// 审计 P2-5：对话框按钮词表统一。
    ///
    /// 同一个动作只能有一个说法：确定 / 取消 / 关闭 / 保存。
    /// 英文按钮（`gtk::ButtonsType::OkCancel` 之类）会**按系统语言翻译**——
    /// 没装中文翻译的机器上就冒出 "OK / Cancel"，跟全中文界面割裂。
    #[test]
    fn 对话框按钮词表统一() {
        // 只看**按钮位**（`("字", gtk::ResponseType::…)`），
        // 免得误伤命令行自测输出里的 "OK" 之类
        let banned = [
            "(\"OK\"",
            "(\"Cancel\"",
            "(\"Close\"",
            "(\"Yes\"",
            "(\"No\"",
            "(\"好\"",
        ];
        let mut files = Vec::new();
        rust_files(&src_dir(), &mut files);
        let mut bad = Vec::new();
        for f in files {
            let Ok(src) = std::fs::read_to_string(&f) else {
                continue;
            };
            for (i, line) in src.lines().enumerate() {
                let t = line.trim_start();
                if t.starts_with("//") {
                    continue;
                }
                if banned.iter().any(|b| line.contains(b)) {
                    bad.push(format!("{}:{}: {}", f.display(), i + 1, line.trim()));
                }
            }
        }
        assert!(
            bad.is_empty(),
            "对话框按钮只用「确定 / 取消 / 关闭 / 保存」（英文会跟着系统语言跑）：\n{}",
            bad.join("\n")
        );
    }

    /// ⚠️ **回归钉**：**所有**对话框 / 文件选择器都必须是**模态**的。
    ///
    /// 用户 2026-11-14 报：「导入数据库表」弹出的文件选择对话框**不能点击、
    /// 选不了文件**（它明明显示出来了，旁边的「导入数据（CSV）…」却能点）。
    ///
    /// 根因（GTK4 实测，独立探针 `/tmp/gtk_file_probe.c`）：
    /// 模态对话框会**抓走输入**（grab）⇒ 模态框开着的时候，后开的
    /// **非模态**窗口显示得出来，却**收不到任何点击**。
    /// 探针对照：选择器非模态 ⇒ 选不中（`SEL=<none>`）；模态 ⇒ 选得中。
    ///
    /// ⇒ 铁律：**最后打开的对话框必须是模态的**（要么自己 `modal`，
    /// 要么挂在模态父窗口下面——两个都不是就点不动）。
    ///
    /// 这条 lint 把「模态」钉死，别再靠人记：
    /// - 文件选择对话框只允许出现在 `windows.rs`（唯一工厂，强制 modal）；
    /// - 其余对话框构造必须带 `.modal(true)` / `DialogFlags::MODAL`。
    #[test]
    fn 对话框与文件选择器都必须是模态的() {
        // ⚠️ 名字**拼出来**：直接写会把自己扫出来
        let fc_dialog = format!("gtk::FileChooser{}::builder()", "Dialog");
        let fc_native = format!("gtk::FileChooser{}::builder()", "Native");
        let dlg_builder = format!("gtk::{}::builder()", "Dialog");
        let alert_builder = format!("gtk::Alert{}::builder()", "Dialog");
        let with_buttons = format!("gtk::{}::with_buttons(", "Dialog");
        let modal_mark = format!(".modal({})", "true");
        let flags_mark = format!("DialogFlags::{}", "MODAL");
        /// 构造器与「模态标记」之间最多隔几行（builder 链就那么几行）。
        const LOOKAHEAD: usize = 12;

        let mut files = Vec::new();
        rust_files(&src_dir(), &mut files);
        let mut bad = Vec::new();
        for f in files {
            let Ok(src) = std::fs::read_to_string(&f) else {
                continue;
            };
            // 文件选择对话框的**唯一工厂**（windows.rs）
            let is_factory = f.ends_with("windows.rs");
            let lines: Vec<&str> = src.lines().collect();
            for (i, line) in lines.iter().enumerate() {
                let t = line.trim_start();
                // 只看代码行：注释里提到构造器不算
                if t.starts_with("//") {
                    continue;
                }
                // 这个构造器要什么「模态标记」
                let need: Option<&str> = if line.contains(&fc_dialog) {
                    if !is_factory {
                        bad.push(format!(
                            "{}:{}: {}",
                            f.display(),
                            i + 1,
                            line.trim()
                        ));
                        continue;
                    }
                    Some(&modal_mark)
                } else if line.contains(&fc_native)
                    || line.contains(&dlg_builder)
                    || line.contains(&alert_builder)
                {
                    Some(&modal_mark)
                } else if line.contains(&with_buttons) {
                    Some(&flags_mark)
                } else {
                    None
                };
                let Some(need) = need else { continue };
                //往后找标记
                let hit = lines[i..]
                    .iter()
                    .take(LOOKAHEAD + 1)
                    .any(|l| l.contains(need));
                if !hit {
                    bad.push(format!("{}:{}: {}", f.display(), i + 1, line.trim()));
                }
            }
        }
        assert!(
            bad.is_empty(),
            "所有对话框 / 文件选择器都必须模态（模态框会抓走输入，\
             非模态的后开窗口就点不动）：\n{}",
            bad.join("\n")
        );
    }

    /* ---------------- 界面留白：CSS 化（阶段 142）----------------
     *
     * 背景：GTK 里 **CSS provider 的优先级（USER=800）高于 widget 自己的
     * inline style（APPLICATION=600）** ⇒ 只要把留白交给 CSS，用户在
     * 「首选项 → 界面密度」里切档位就**立刻生效**；写死在代码里的
     * `set_margin_*` 则纹丝不动。
     *
     * 这两条 lint 守住这个约定：
     * ① 挂了留白类的控件，**不许再**用 `set_margin_*`（否则 CSS 被盖掉）；
     * ② 每个留白类**都得有 CSS 规则**（否则静默失效 ⇒ 界面少一块留白，
     *    而且没人看得出来）。
     */

    /// 阶段 142 迁到 CSS 的那批留白类。
    const PP_SPACING_CLASSES: [&str; 9] = [
        "pp-form-box",
        "pp-dialog-root",
        "pp-settings-root",
        "pp-setting-row",
        "pp-pane-toolbar",
        "pp-panel-head",
        "pp-term-status",
        "pp-sidebar-head",
        "pp-sidebar",
    ];

    /// ⚠️ **回归钉**：留白类不许再配硬编码 `set_margin_*`。
    ///
    /// 为什么：CSS 优先级高于 widget 的 inline style ⇒ 两个都写的话，
    /// **CSS 赢**（这正是我们要的）—— 但读代码的人会以为
    /// `set_margin_*` 才是生效的那个 ⇒ 以后改 CSS 规则却"没反应"。
    /// ⚠️ **同一个函数上不许有两个 `#[test]`**（阶段 200 踩过）。
    ///
    /// **为什么要有这条**：Rust 允许一个函数带**两个** `#[test]` 属性 ⇒
    /// libtest 会把它**展开成两个同名测试** ⇒ 测试数**虚增**：看着像
    /// "多测了几条"，其实只是同一条断言跑了两遍。
    /// 阶段 200 批量替换断言时残留了 5 个重复属性 ⇒ 单测数从 1036 变成
    /// 1045，**多出来的 5 条全是假的**（且掩盖了"到底改没改"的核对）。
    ///
    /// **判据**：每个 `#[test]` 往后（跳过文档注释与空行）必须紧跟一个
    /// `fn`；两个 `#[test]` 指向**同一个函数的同一行**就是重复。
    /// ⚠️ **按「文件 + 行号」认领**（不按函数名）—— 不同模块里可能有
    ///   同名的 `fn`（按名字认会误报）。
    #[test]
    fn 同一个函数上不许有两个_test_属性() {
        let mut bad: Vec<String> = Vec::new();
        let mut files = Vec::new();
        rust_files(&src_dir(), &mut files);
        for f in files {
            let Ok(src) = std::fs::read_to_string(&f) else {
                continue;
            };
            let lines: Vec<&str> = src.lines().collect();
            let mut owners: Vec<usize> = Vec::new();
            for (idx, line) in lines.iter().enumerate() {
                if line.trim() != "#[test]" {
                    continue;
                }
                // 往后找这个 #[test] 归属的 fn
                // ⚠️ **要跳过属性行**（`#[...]`）：重复的 `#[test]` 正好是
                //   「属性 → 文档注释 → 属性」⇒ 只跳注释的话，遇到中间的
                //   属性就放弃认领 ⇒ **抓不到**（实测踩过）。
                let mut j = idx + 1;
                while j < lines.len() {
                    let t = lines[j].trim();
                    if t.is_empty() || t.starts_with("//") || t.starts_with("#[") {
                        j += 1;
                        continue;
                    }
                    if t.starts_with("fn ") {
                        owners.push(j);
                    }
                    break;
                }
            }
            let mut seen: Vec<usize> = Vec::new();
            for o in owners {
                if seen.contains(&o) {
                    let name = lines[o].trim_start_matches("fn ");
                    let name = name.split(['(', '<']).next().unwrap_or("").trim();
                    bad.push(format!(
                        "{}:{} 的 {name} 上有两个 #[test]",
                        f.display(),
                        o + 1
                    ));
                } else {
                    seen.push(o);
                }
            }
        }
        assert!(
            bad.is_empty(),
            "同一个函数上出现了重复的 #[test]（测试数会虚增）：\n{}",
            bad.join("\n")
        );
    }

    #[test]
    fn 留白类不许配硬编码margin() {
        /// `add_css_class` 前后这么多行内不许出现 `set_margin_`。
        /// （够覆盖"建控件 → 设 margin"这种挨着的写法。）
        const WINDOW: usize = 10;

        let mut files = Vec::new();
        rust_files(&src_dir(), &mut files);
        let mut bad = Vec::new();
        for f in files {
            let Ok(src) = std::fs::read_to_string(&f) else {
                continue;
            };
            let lines: Vec<&str> = src.lines().collect();
            for (i, line) in lines.iter().enumerate() {
                let t = line.trim_start();
                if t.starts_with("//") || t.starts_with("///") || t.starts_with('*') {
                    continue;
                }
                let Some(cls) = PP_SPACING_CLASSES
                    .iter()
                    .find(|c| line.contains(&format!("\"{c}\"")))
                else {
                    continue;
                };
                let lo = i.saturating_sub(WINDOW);
                let hi = (i + WINDOW + 1).min(lines.len());
                for l in &lines[lo..hi] {
                    let lt = l.trim_start();
                    // ⚠️ **块注释也要跳**（`/* … */` 的正文行以 `*` 开头）：
                    // 否则这条 lint 会**把自己脚下的说明文字**扫出来
                    //（说明里就写着那些类名与 `set_margin_*`）⇒ 自我误报。
                    if lt.starts_with("//") || lt.starts_with("///") || lt.starts_with('*')
                    {
                        continue;
                    }
                    if lt.contains("set_margin_") {
                        bad.push(format!(
                            "{}:{}: {} （类 {cls}）",
                            f.display(),
                            i + 1,
                            l.trim()
                        ));
                    }
                }
            }
        }
        assert!(
            bad.is_empty(),
            "留白类旁边的 set_margin_* 会让人以为它在生效（其实 CSS 优先级更高，\
             它是死的）⇒ 删掉它，改由 CSS 统一管：\n{}",
            bad.join("\n")
        );
    }

    /// ⚠️ **回归钉**：每个留白类**都得有 CSS 规则**。
    ///
    /// 为什么：加了类名却没写规则 ⇒ 静默失效（GTK 不报错）⇒
    /// 界面少一块留白，谁都看不出来是哪一步丢的。
    #[test]
    fn 留白类都得有_css规则() {
        let css = {
            let mut s = String::new();
            for f in ["src/theme.rs", "src/density.rs"] {
                let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(f);
                s.push_str(&std::fs::read_to_string(&p).unwrap_or_default());
            }
            s
        };
        for cls in PP_SPACING_CLASSES {
            // CSS 里出现 `.类名` 且后面跟着 `{`、`,` 或 `:` 才算一条规则
            let has_rule = css.lines().any(|l| {
                let t = l.trim();
                t.starts_with(&format!(".{cls}"))
                    && (t.contains('{') || t.ends_with(','))
            });
            assert!(has_rule, "留白类 .{cls} 没有 CSS 规则（会静默失效）");
        }
    }

    /// ⚠️ **回归钉（P1a，阶段 234）**：`set_margin_*` / `set_spacing` 的
    /// **字面值**必须落在 `theme::space` 刻度上。
    ///
    /// 为什么：间距随手写（`margin_top(7)`、`padding(11)`）⇒ 同一个界面里
    /// 4/7/8/11/12 混着来 ⇒ 看着像不同时期拼的（`theme::space` 的模块注释）。
    /// 阶段 234 把 164 处离刻度的值归并过了；这条 lint 防止新的又溜进来。
    ///
    /// ⚠️ **只查整数字面量**：`theme::space::S` 这类常量引用本来就合规；
    ///   `set_spacing(n)`（变量）也放过——它可能就是刻度算出来的。
    /// ⚠️ **0 合法**（显式清零）；**38/30 这类大值也放过**吗？——不放。
    ///   大值多半是「特调的定位」（`tabs.rs` 的欢迎页居中），那种应该写成
    ///   注释说明的常量，而不是裸数字。真有特例就在调用处加 `// 间距特例:`
    ///   注释（见下）。
    #[test]
    fn 间距字面值都落在刻度上() {
        const SCALE: [i32; 5] = [
            crate::theme::space::XS,
            crate::theme::space::S,
            crate::theme::space::M,
            crate::theme::space::L,
            crate::theme::space::XL,
        ];
        let mut files = Vec::new();
        rust_files(&src_dir(), &mut files);
        let mut bad = Vec::new();
        for f in files {
            let Ok(src) = std::fs::read_to_string(&f) else {
                continue;
            };
            for (i, line) in src.lines().enumerate() {
                let t = line.trim_start();
                // 注释里写例子不算（含 `间距特例:` 标记的整行放过）
                if t.starts_with("//") || t.starts_with("///") || t.starts_with('*') {
                    continue;
                }
                if line.contains("间距特例:") {
                    continue;
                }
                // 形如 set_margin_start(12) / set_spacing(6)
                for pat in [
                    "set_margin_start(",
                    "set_margin_end(",
                    "set_margin_top(",
                    "set_margin_bottom(",
                    "set_margin(",
                    "set_spacing(",
                    "set_row_spacing(",
                    "set_column_spacing(",
                ] {
                    let Some(pos) = line.find(pat) else { continue };
                    let rest = &line[pos + pat.len()..];
                    let Some(close) = rest.find(')') else { continue };
                    let arg = rest[..close].trim();
                    // 只查纯整数字面量
                    let Ok(n) = arg.parse::<i32>() else { continue };
                    if n == 0 || SCALE.contains(&n) {
                        continue;
                    }
                    bad.push(format!("{}:{}: {}（{n} 不在刻度上）", f.display(), i + 1, t));
                }
                // ⚠️ **构造器形式也要查**（阶段 234 补）：`gtk::Box::new(orient, 6)`
                //   的第二个参数就是 spacing ⇒ 漏了它 ⇒ 80 处 `6` 一直没被管。
                if let Some(pos) = line.find("gtk::Box::new(") {
                    let rest = &line[pos + "gtk::Box::new(".len()..];
                    // 第二个参数：跳过第一个逗号之前的部分
                    let Some(comma) = rest.find(',') else { continue };
                    let after = rest[comma + 1..].trim_start();
                    let Some(close) = after.find(')') else { continue };
                    let arg = after[..close].trim();
                    let Ok(n) = arg.parse::<i32>() else { continue };
                    if n != 0 && !SCALE.contains(&n) {
                        bad.push(format!(
                            "{}:{}: {}（Box 间距 {n} 不在刻度上）",
                            f.display(),
                            i + 1,
                            t
                        ));
                    }
                }
            }
        }
        assert!(
            bad.is_empty(),
            "间距字面值必须落在 theme::space 刻度（4/8/12/16/24）上——\
             顺手写会把节奏写乱（见 theme::space 注释）；\
             真是特例就在那行加 `// 间距特例: 原因`：\n{}",
            bad.join("\n")
        );
    }
}
