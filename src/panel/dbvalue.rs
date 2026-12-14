//! 底部的「**值编辑器**」面板（阶段 224；**阶段 231 瘦身**）。
//!
//! ## 为什么要有它
//!
//! dbx（DBeaver）看长文本（TEXT / JSON）的路子是：**单元格里一颗 ⓘ** ⇒
//! 点它 ⇒ 底部展开「值编辑器」，全文在那儿看 / 改。
//! ⇒ 本模块就是这个底部面板。
//!
//! ## 阶段 231：**只留一个编辑器**（用户 2026-12-13）
//!
//! 用户贴截图说：「不需要红框里这么多，只需要简单的编辑，同样，双击 text 或
//! json 类型单元格出来的那个控件也不要有这些东西，否则他们的行为与其他列的
//! 行为差得太远用户会疑惑」⇒ 红框里是**页签**（「单元格详情 / 值编辑器」）
//! 与**底行五颗按钮**（设为 NULL / 复制列名 / 复制 SQL 条件 / 复制值 /
//! 应用到单元格）。
//!
//! ⇒ **页签撤了**（「单元格详情」挪去**网格右键菜单**的「单元格详情…」窗口，
//!   那里本来就有）；
//! ⇒ **五颗按钮撤了**（设为 NULL / 复制列名 / 复制单元格 都在**网格右键菜单**
//!   或**列头菜单**里，本来就有；「复制 SQL 条件」也挪进右键菜单了）。
//! ⇒ 面板只剩「**标题行 + 一个能打字的文本框**」。
//!
//! ## 手感：**和行内编辑一样**
//!
//! | 键 | 干什么 |
//! |---|---|
//! | Enter | **提交**（写回该格的待保存改动 ⇒ 还得点「保存修改」才写库） |
//! | Shift+Enter | 换行（JSON 多行还得能敲） |
//! | Esc | **取消**（把编辑框恢复成这一格当前的值） |
//!
//! ⚠️ **为什么 Enter 能当「提交」而不插换行**：GTK4 里 TextView **自己带一个**
//!   key 控制器（负责「Enter 插换行」），而 GTK 把控制器**后加的先派发**
//!   （`g_list_prepend`）⇒ 我们后挂的控制器能抢在它前面 ⇒ 返回
//!   `Propagation::Stop` 就拦得住（探针实测，见台账）。

use std::cell::RefCell;
use std::rc::Rc;

use gtk::prelude::*;
use gtk::gdk;

use crate::i18n::tr;

/// 面板上「当前显示的是哪个格子」。
#[derive(Clone, Debug, Default)]
pub struct CellRef {
    /// **显示行号**（网格里的第几行，从 0 起）。
    pub row: usize,
    /// **原始列下标**（跟网格的其它回调一个口径）。
    pub col: usize,
    /// 列名。
    pub col_name: String,
    /// 当前值（**显示值**：含改了但还没保存的）。
    pub value: String,
}

/// 面板触发的**动作**（要上层去做：改网格）。
#[derive(Clone, Debug)]
pub enum ValueAction {
    /// 把编辑框里的内容**写回单元格**（带新值）。
    Apply(String),
}

/// 编辑器里按了键 ⇒ 该干什么（**纯函数**，好测）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorKey {
    /// **提交**（Enter）—— 写回该格的待保存改动。
    Apply,
    /// **取消**（Esc）—— 丢弃改动。
    Cancel,
    /// **换行**（Shift+Enter）—— 放行给 TextView 自己插。
    Newline,
    /// 跟本编辑器无关的键。
    Ignore,
}

/// 按键 ⇒ 动作（**纯函数**；底部面板与双击浮层**共用这一份** ⇒ 口径不分叉）。
pub fn editor_key_action(keyval: gdk::Key, shift: bool) -> EditorKey {
    match keyval {
        // ⚠️ **小键盘的 Enter 也算**（笔记本上常用的那一个）。
        gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::ISO_Enter => {
            if shift {
                EditorKey::Newline
            } else {
                EditorKey::Apply
            }
        }
        gdk::Key::Escape => EditorKey::Cancel,
        _ => EditorKey::Ignore,
    }
}

/// 底部的「值编辑器」面板（阶段 231：**只剩标题行 + 一个编辑器**）。
pub struct ValuePanel {
    /// 面板本体（竖排容器；默认**隐藏**，用的时候才展开）。
    pub root: gtk::Box,
    /// 「值编辑器」的文本框。
    editor: gtk::TextView,
    /// 顶行的标题（列名 · 行号）。
    title: gtk::Label,
    /// 当前显示的格子。
    cell: RefCell<Option<CellRef>>,
    /// 动作回调（上层给）。
    hook: RefCell<Option<Rc<dyn Fn(ValueAction, CellRef)>>>,
}

impl ValuePanel {
    /// 造一个面板（**默认隐藏**）。
    pub fn new() -> Rc<ValuePanel> {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 4);
        root.set_margin_start(8);
        root.set_margin_end(8);
        root.set_margin_top(4);
        root.set_margin_bottom(4);

        // ---- 顶行：标题 + 快捷键提示 + 关闭 ----
        let title = gtk::Label::new(Some(""));
        title.set_xalign(0.0);
        title.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
        title.add_css_class("dim-label");
        title.set_hexpand(true);
        // ⚠️ **阶段 231：提交/取消全靠键盘 ⇒ 必须让人看得见**（一行小字，
        //   不是按钮 ⇒ 不重）。
        let hint = gtk::Label::new(Some(tr("Enter 应用 · Esc 取消")));
        hint.add_css_class("dim-label");
        hint.add_css_class("pp-cell-title");
        let btn_close = crate::a11y::icon_button("window-close-symbolic");
        btn_close.set_tooltip_text(Some(tr("关闭")));
        btn_close.add_css_class("pp-icon-btn");
        let head = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        head.append(&title);
        head.append(&hint);
        head.append(&btn_close);
        root.append(&head);

        // ---- 编辑器（**面板的主体**，阶段 231：没有页签、没有按钮行）----
        let editor = gtk::TextView::new();
        editor.set_monospace(true);
        // ⚠️ **自动换行**：长文本不分行 ⇒ 一行拉到几千像素 ⇒ 横向拖很久。
        // ⚠️ **阶段 235：要能折「长串」**（用户 2026-12-14：「行太长的话会有
        //   横向的滚动条…要自动换行」）：`Word` 只在词/空格处折 ⇒ 一行里没有
        //   空格的长串（JSON 的长字符串、URL、base64…）折不动 ⇒ 只能横向滚。
        //   `WordChar` = 平时按词折、词太长就按字符折 ⇒ 横向不再有东西可滚。
        editor.set_wrap_mode(gtk::WrapMode::WordChar);
        editor.set_top_margin(6);
        editor.set_bottom_margin(6);
        editor.set_left_margin(6);
        editor.set_right_margin(6);
        let editor_sw = gtk::ScrolledWindow::new();
        // ⚠️ **横向滚动条不要**（阶段 235）：内容已自动换行 ⇒ 横向不该可滚；
        //   纵向留着（内容超出高度才滚）。
        editor_sw.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        editor_sw.set_vexpand(true);
        // ⚠️ **滚动容器的底色跟着正文**（阶段 230）：正文改白 ⇒ 四周别露灰。
        editor_sw.add_css_class("pp-value-scroll");
        editor_sw.set_child(Some(&editor));
        root.append(&editor_sw);

        let panel = Rc::new_cyclic(|weak: &std::rc::Weak<ValuePanel>| {
            let p = ValuePanel {
                root: root.clone(),
                editor: editor.clone(),
                title: title.clone(),
                cell: RefCell::new(None),
                hook: RefCell::new(None),
            };
            // ---- 关闭：把面板收起来（网格重新占满）----
            {
                let weak = weak.clone();
                btn_close.connect_clicked(move |_| {
                    if let Some(p) = weak.upgrade() {
                        p.root.set_visible(false);
                    }
                });
            }
            // ---- 键盘：**Enter 提交 / Shift+Enter 换行 / Esc 取消** ----
            //
            // ⚠️ **为什么后挂的控制器能抢在 TextView 自带的那个前面**：
            //   GTK 把事件控制器**后加的先派发**（`g_list_prepend`）⇒
            //   我们后挂的先跑 ⇒ 返回 `Stop` 就拦得住「Enter 插换行」
            //   （探针实测：Enter 后编辑框里**没有**多出换行）。
            {
                let weak = weak.clone();
                let ctrl = gtk::EventControllerKey::new();
                ctrl.connect_key_pressed(move |_c, keyval, _keycode, state| {
                    let shift = state.contains(gdk::ModifierType::SHIFT_MASK);
                    match editor_key_action(keyval, shift) {
                        EditorKey::Apply => {
                            if let Some(p) = weak.upgrade() {
                                p.apply_current();
                            }
                            glib::Propagation::Stop
                        }
                        EditorKey::Cancel => {
                            if let Some(p) = weak.upgrade() {
                                p.revert_editor();
                            }
                            glib::Propagation::Stop
                        }
                        // ⚠️ **Shift+Enter 放行** ⇒ TextView 自己插一个换行
                        //   （JSON 多行还得能敲）。
                        EditorKey::Newline | EditorKey::Ignore => glib::Propagation::Proceed,
                    }
                });
                editor.add_controller(ctrl);
            }
            p
        });
        // ⚠️ **默认收起**：网格占满，底部面板要点了 ⓘ 才出来。
        panel.root.set_visible(false);
        panel
    }

    /// 动作回调（上层给：改网格要网格上下文 ⇒ 面板做不了）。
    pub fn set_hook(&self, hook: Rc<dyn Fn(ValueAction, CellRef)>) {
        *self.hook.borrow_mut() = Some(hook);
    }

    /// 显示某个格子。
    ///
    /// - `cell`：是哪个格子；
    /// - `editable`：当前能不能改（决定能不能打字）。
    pub fn show_cell(&self, cell: CellRef, editable: bool) {
        self.title.set_text(&crate::trf!(
            "{col} · 第 {row} 行",
            col = cell.col_name,
            row = cell.row + 1
        ));
        // ---- 编辑器：全文 ----
        self.editor.buffer().set_text(&cell.value);
        self.editor.set_editable(editable);
        // ⚠️ **能改的编辑器用「内容面」（白），只读的留块面（灰）**
        //   （用户 2026-12-13：「灰色的编辑器感觉怪怪的，灰色一般是表示禁用吧」
        //   ⇒ 灰块面在本程序里 = 只读内容 ⇒ 灰 ⇒ 看着像被禁用）
        //   ⇒ **灰 = 只读、白 = 能改**，一眼分得清。
        if editable {
            self.editor.add_css_class("pp-value-input");
        } else {
            self.editor.remove_css_class("pp-value-input");
        }
        *self.cell.borrow_mut() = Some(cell);
        self.root.set_visible(true);
    }

    /// 收起面板。
    pub fn hide_panel(&self) {
        self.root.set_visible(false);
    }

    /// 面板是不是展开着（测试钩子）。
    pub fn is_shown(&self) -> bool {
        self.root.is_visible()
    }

    /// 编辑框里的内容。
    pub fn editor_text(&self) -> String {
        let buf = self.editor.buffer();
        buf.text(&buf.start_iter(), &buf.end_iter(), false).to_string()
    }

    /// 编辑框里的内容（测试钩子）。
    pub fn value_text(&self) -> String {
        self.editor_text()
    }

    /// 编辑框现在是不是「**能改**」的面（阶段 230）。
    ///
    /// ⚠️ **为什么要有这个钩子**：能改 = 内容面（白）、只读 = 块面（灰）
    ///   ⇒ 灰 ⇒ 看着像**被禁用**（用户 2026-12-13 反馈）⇒ 这条断言守住
    ///   「可编辑时必须换面」。
    pub fn editor_is_input_face(&self) -> bool {
        self.editor.has_css_class("pp-value-input")
    }

    /// 当前显示的格子（测试钩子）。
    pub fn current_cell(&self) -> Option<CellRef> {
        self.cell.borrow().clone()
    }

    /// **提交**：把编辑框里的内容写回该格（待保存改动）。
    fn apply_current(&self) {
        let Some(cell) = self.cell.borrow().clone() else { return };
        let text = self.editor_text();
        let hook = self.hook.borrow().clone();
        if let Some(h) = hook {
            h(ValueAction::Apply(text.clone()), cell.clone());
        }
        // ⚠️ **记下刚提交的值** ⇒ 之后按 Esc 恢复的是「提交后的值」，
        //   而不是打开面板时的旧值。
        if let Some(c) = self.cell.borrow_mut().as_mut() {
            c.value = text;
        }
    }

    /// **取消**：把编辑框恢复成这一格当前的值（丢弃没提交的改动）。
    fn revert_editor(&self) {
        let Some(cell) = self.cell.borrow().clone() else { return };
        self.editor.buffer().set_text(&cell.value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// **Enter = 提交**（阶段 231：与行内编辑同一套手感）。
    #[test]
    fn enter是提交() {
        assert_eq!(
            editor_key_action(gdk::Key::Return, false),
            EditorKey::Apply
        );
        assert_eq!(editor_key_action(gdk::Key::KP_Enter, false), EditorKey::Apply);
    }

    /// **Shift+Enter = 换行**（JSON 多行还得能敲）。
    #[test]
    fn shift加enter是换行() {
        assert_eq!(
            editor_key_action(gdk::Key::Return, true),
            EditorKey::Newline
        );
    }

    /// **Esc = 取消**。
    #[test]
    fn esc是取消() {
        assert_eq!(editor_key_action(gdk::Key::Escape, false), EditorKey::Cancel);
    }

    /// 别的键跟我们没关系。
    #[test]
    fn 别的键不管() {
        assert_eq!(editor_key_action(gdk::Key::a, false), EditorKey::Ignore);
        assert_eq!(editor_key_action(gdk::Key::Tab, false), EditorKey::Ignore);
    }
}
