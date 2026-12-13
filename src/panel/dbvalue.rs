//! 底部的「**值编辑器**」面板（阶段 224）。
//!
//! ## 为什么要有它
//!
//! dbx（DBeaver）看长文本（TEXT / JSON）的路子是：**单元格里一颗 ⓘ** ⇒
//! 点它 ⇒ 底部展开「值编辑器」，全文在那儿看 / 改。
//! ⇒ 本模块就是这个底部面板（另配一个「单元格详情」页签）。
//!
//! ## 它只管「显示」与「抛动作」
//!
//! 面板**不认识网格**（网格归 `ResultTab` 所有）⇒ 需要改数据 / 拼 SQL 的动作
//! （设为 NULL / 应用到单元格 / 复制 SQL 条件）一律**抛给上层**（`dbui`）。
//!
//! ## 改值仍然是「待保存」
//!
//! 「应用到单元格」写的是网格里的**待保存改动** ⇒ 还得点工具栏的「保存修改」
//! 才真正写库 ⇒ 与行内编辑同一条路（AGENTS.md 阶段 44 的语义）。

use std::cell::RefCell;
use std::rc::Rc;

use gtk::prelude::*;
use gtk::gdk;

use crate::i18n::tr;
use crate::trf;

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

/// 面板上按钮触发的**动作**（要上层去做：改网格 / 拼 SQL）。
#[derive(Clone, Debug)]
pub enum ValueAction {
    /// 设为 NULL。
    SetNull,
    /// 把编辑框里的内容**写回单元格**（带新值）。
    Apply(String),
    /// 复制「列 = 值」的 SQL 条件（字面量要按类型转义 ⇒ 上层做）。
    CopySqlCondition,
}

/// 底部的「值编辑器 + 单元格详情」面板。
pub struct ValuePanel {
    /// 面板本体（竖排容器；默认**隐藏**，用的时候才展开）。
    pub root: gtk::Box,
    /// 两个页签：单元格详情 / 值编辑器。
    notebook: gtk::Notebook,
    /// 「单元格详情」页的容器（每次显示单元格都**重建**里面的表格）。
    detail_sw: gtk::ScrolledWindow,
    /// 「单元格详情」页的文字（测试钩子）。
    detail_text_buf: RefCell<String>,
    /// 「值编辑器」页的文本框。
    editor: gtk::TextView,
    /// 顶行的标题（列名 · 行号）。
    title: gtk::Label,
    /// 当前显示的格子。
    cell: RefCell<Option<CellRef>>,
    /// 动作回调（上层给）。
    hook: RefCell<Option<Rc<dyn Fn(ValueAction, CellRef)>>>,
    /// 剪贴板（「复制值」「复制列名」用）。
    clipboard: RefCell<Option<gdk::Clipboard>>,
    /// 「设为 NULL」（只读模式下置灰）。
    btn_set_null: gtk::Button,
    /// 「应用到单元格」（只读模式下置灰）。
    btn_apply: gtk::Button,
}

impl ValuePanel {
    /// 造一个面板（**默认隐藏**）。
    pub fn new() -> Rc<ValuePanel> {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 4);
        root.set_margin_start(8);
        root.set_margin_end(8);
        root.set_margin_top(4);
        root.set_margin_bottom(4);

        // ---- 顶行：标题 + 关闭 ----
        let title = gtk::Label::new(Some(""));
        title.set_xalign(0.0);
        title.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
        title.add_css_class("dim-label");
        title.set_hexpand(true);
        let btn_close = crate::a11y::icon_button("window-close-symbolic");
        btn_close.set_tooltip_text(Some(tr("关闭")));
        btn_close.add_css_class("pp-icon-btn");
        let head = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        head.append(&title);
        head.append(&btn_close);
        root.append(&head);

        // ---- 页签 ①：单元格详情（属性 | 值）----
        let detail_grid = gtk::Grid::new();
        detail_grid.set_row_spacing(4);
        detail_grid.set_column_spacing(12);
        detail_grid.set_hexpand(true);
        let detail_sw = gtk::ScrolledWindow::new();
        detail_sw.set_policy(gtk::PolicyType::Automatic, gtk::PolicyType::Automatic);
        detail_sw.set_child(Some(&detail_grid));

        // ---- 页签 ②：值编辑器（全文）----
        let editor = gtk::TextView::new();
        editor.set_monospace(true);
        // ⚠️ **自动换行**：长文本不分行 ⇒ 一行拉到几千像素 ⇒ 横向拖很久。
        editor.set_wrap_mode(gtk::WrapMode::Word);
        editor.set_top_margin(6);
        editor.set_bottom_margin(6);
        editor.set_left_margin(6);
        editor.set_right_margin(6);
        let editor_sw = gtk::ScrolledWindow::new();
        editor_sw.set_policy(gtk::PolicyType::Automatic, gtk::PolicyType::Automatic);
        editor_sw.set_vexpand(true);
        // ⚠️ **滚动容器的底色跟着正文**（阶段 230）：正文改白 ⇒ 四周别露灰。
        editor_sw.add_css_class("pp-value-scroll");
        editor_sw.set_child(Some(&editor));

        let notebook = gtk::Notebook::new();
        notebook.append_page(
            &detail_sw,
            Some(&gtk::Label::new(Some(tr("单元格详情")))),
        );
        notebook.append_page(
            &editor_sw,
            Some(&gtk::Label::new(Some(tr("值编辑器")))),
        );
        notebook.set_vexpand(true);
        root.append(&notebook);

        // ---- 底行按钮（dbx 同款三颗 + 两颗）----
        let btn_set_null = gtk::Button::with_label(tr("设为 NULL"));
        let btn_copy_col = gtk::Button::with_label(tr("复制列名"));
        let btn_copy_sql = gtk::Button::with_label(tr("复制 SQL 条件"));
        let btn_copy_val = gtk::Button::with_label(tr("复制值"));
        let btn_apply = gtk::Button::with_label(tr("应用到单元格"));
        let spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        spacer.set_hexpand(true);
        let bar = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        bar.append(&spacer);
        bar.append(&btn_set_null);
        bar.append(&btn_copy_col);
        bar.append(&btn_copy_sql);
        bar.append(&btn_copy_val);
        bar.append(&btn_apply);
        root.append(&bar);

        let panel = Rc::new_cyclic(|weak: &std::rc::Weak<ValuePanel>| {
            let p = ValuePanel {
                root: root.clone(),
                notebook: notebook.clone(),
                detail_sw: detail_sw.clone(),
                detail_text_buf: RefCell::new(String::new()),
                editor: editor.clone(),
                title: title.clone(),
                cell: RefCell::new(None),
                hook: RefCell::new(None),
                clipboard: RefCell::new(None),
                btn_set_null: btn_set_null.clone(),
                btn_apply: btn_apply.clone(),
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
            // ---- 设为 NULL ----
            {
                let weak = weak.clone();
                btn_set_null.connect_clicked(move |_| {
                    let Some(p) = weak.upgrade() else { return };
                    let Some(cell) = p.cell.borrow().clone() else { return };
                    let hook = p.hook.borrow().clone();
                    if let Some(h) = hook {
                        h(ValueAction::SetNull, cell);
                    }
                });
            }
            // ---- 应用到单元格 ----
            {
                let weak = weak.clone();
                btn_apply.connect_clicked(move |_| {
                    let Some(p) = weak.upgrade() else { return };
                    let Some(cell) = p.cell.borrow().clone() else { return };
                    let text = p.editor_text();
                    let hook = p.hook.borrow().clone();
                    if let Some(h) = hook {
                        h(ValueAction::Apply(text), cell);
                    }
                });
            }
            // ---- 复制 SQL 条件 ----
            {
                let weak = weak.clone();
                btn_copy_sql.connect_clicked(move |_| {
                    let Some(p) = weak.upgrade() else { return };
                    let Some(cell) = p.cell.borrow().clone() else { return };
                    let hook = p.hook.borrow().clone();
                    if let Some(h) = hook {
                        h(ValueAction::CopySqlCondition, cell);
                    }
                });
            }
            // ---- 复制值 ----
            {
                let weak = weak.clone();
                btn_copy_val.connect_clicked(move |_| {
                    let Some(p) = weak.upgrade() else { return };
                    let Some(cell) = p.cell.borrow().clone() else { return };
                    if let Some(cb) = p.clipboard.borrow().as_ref() {
                        cb.set_text(&cell.value);
                    }
                });
            }
            // ---- 复制列名 ----
            {
                let weak = weak.clone();
                btn_copy_col.connect_clicked(move |_| {
                    let Some(p) = weak.upgrade() else { return };
                    let Some(cell) = p.cell.borrow().clone() else { return };
                    if let Some(cb) = p.clipboard.borrow().as_ref() {
                        cb.set_text(&cell.col_name);
                    }
                });
            }
            p
        });
        // ⚠️ **默认收起**：网格占满，底部面板要点了 ⓘ 才出来。
        panel.root.set_visible(false);
        panel
    }

    /// 动作回调（上层给：改网格 / 拼 SQL 都要网格与连接 ⇒ 面板做不了）。
    pub fn set_hook(&self, hook: Rc<dyn Fn(ValueAction, CellRef)>) {
        *self.hook.borrow_mut() = Some(hook);
    }

    /// 剪贴板（「复制值」「复制列名」用）。
    pub fn set_clipboard(&self, cb: gdk::Clipboard) {
        *self.clipboard.borrow_mut() = Some(cb);
    }

    /// 显示某个格子。
    ///
    /// - `cell`：是哪个格子；
    /// - `detail_rows`：「单元格详情」页要显示的（属性 | 值）若干行；
    /// - `editable`：当前是不是编辑模式（决定能不能改）。
    pub fn show_cell(&self, cell: CellRef, detail_rows: Vec<(String, String)>, editable: bool) {
        self.title.set_text(&trf!(
            "{col} · 第 {row} 行",
            col = cell.col_name,
            row = cell.row + 1
        ));
        // ---- 单元格详情页：**重建**一张两列表格 ----
        //
        // ⚠️ **为什么重建而不是清空**：GTK4 的 `GtkGrid` 没有「列出子控件」
        //   的 API ⇒ 只能整张换掉（`ScrolledWindow::set_child` 会把旧的
        //   摘下来）。
        let grid = gtk::Grid::new();
        grid.set_row_spacing(4);
        grid.set_column_spacing(12);
        grid.set_hexpand(true);
        let mut text_buf = String::new();
        {
            let h1 = gtk::Label::new(Some(tr("属性")));
            h1.set_xalign(0.0);
            h1.add_css_class("dim-label");
            h1.add_css_class("heading");
            grid.attach(&h1, 0, 0, 1, 1);
            let h2 = gtk::Label::new(Some(tr("值")));
            h2.set_xalign(0.0);
            h2.add_css_class("dim-label");
            h2.add_css_class("heading");
            grid.attach(&h2, 1, 0, 1, 1);
        }
        for (i, (k, v)) in detail_rows.iter().enumerate() {
            let kl = gtk::Label::new(Some(k));
            kl.set_xalign(0.0);
            kl.add_css_class("dim-label");
            grid.attach(&kl, 0, (i + 1) as i32, 1, 1);
            let vl = gtk::Label::new(Some(v));
            vl.set_xalign(0.0);
            vl.set_selectable(true);
            vl.set_max_width_chars(60);
            vl.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
            grid.attach(&vl, 1, (i + 1) as i32, 1, 1);
            text_buf.push_str(k);
            text_buf.push('\n');
            text_buf.push_str(v);
            text_buf.push('\n');
        }
        *self.detail_text_buf.borrow_mut() = text_buf;
        self.detail_sw.set_child(Some(&grid));
        // ---- 值编辑器页：全文 ----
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
        self.btn_set_null.set_sensitive(editable);
        self.btn_apply.set_sensitive(editable);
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

    /// 切到「值编辑器」页（点 ⓘ 时用：用户就是来看全文的）。
    pub fn focus_value_tab(&self) {
        self.notebook.set_current_page(Some(1));
    }

    /// 「单元格详情」页的文字（测试钩子）。
    pub fn detail_text(&self) -> String {
        self.detail_text_buf.borrow().clone()
    }
}