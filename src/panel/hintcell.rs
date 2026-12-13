//! 单元格里那颗 **ⓘ**（长文本提示按钮）的渲染器（阶段 224）。
//!
//! ## 为什么自己画
//!
//! GTK4 **没有 `GtkCellRendererWidget`**（GTK3 才有）⇒ TreeView 的单元格里
//! **放不下真的 widget** ⇒ 只能自己画：
//! - `CellRenderer` 子类（跟 [`crate::panel::actioncell`] 同一套路）⇒ 用
//!   `Snapshot` 把图标画进去；
//! - **点哪儿算哪儿** ⇒ 渲染器只管画；命中判定在调用方
//!   （[`crate::panel::dbgrid::hint_zone_hit`]，**纯函数** ⇒ 好测）。
//!
//! ## 画的是图标，不是按钮
//!
//! 真按钮（`gtk::Button`）有 hover、焦点、tooltip、键盘可达性；这里画的是
//! **图标** ⇒ 命中判定由调用方做（[`crate::panel::dbgrid::DbGrid`] 的左键
//! `GestureClick`）。
//!
//! ⚠️ **符号图标自带固定颜色**（Adwaita 是 #bebebe）⇒ 直接画出来在白底上
//! 几乎看不见 ⇒ 用**染色矩阵**乘成当前前景色（复用
//! [`crate::panel::actioncell::tint_matrix`]，与「操作」列那颗图标同款）。

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use gtk::prelude::*;
use gtk::subclass::prelude::*;
use gtk::{gdk, graphene, glib};

/// 提示按钮用的**图标名**。
///
/// ⚠️ **必须是 Adwaita 真有的**（AGENTS.md 的老坑：写错 ⇒ 显示成空白方块
/// ⇒ 用户以为功能坏了）。`dialog-information-symbolic` 项目里已经在用
/// （行右键菜单的「单元格详情…」）。
pub const HINT_ICON: &str = "dialog-information-symbolic";

/// 图标的边长（像素）。
pub const ICON_SIZE: i32 = 12;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct HintCellRenderer {
        /// 当前这一行**要不要画**（`cell_data_func` 每画一行换一次）。
        pub show: Cell<bool>,
        /// 图标名 ＋ 颜色 ＋ 缩放 ⇒ **画它用的节点**（染色后缓存）。
        ///
        /// ⚠️ **为什么要缓存**（同 `actioncell`）：表格重画很频繁 ⇒
        /// 每帧新建 `Snapshot` + 查图标主题太贵。
        pub nodes: RefCell<HashMap<(String, gdk::RGBA, i32), gtk::gsk::RenderNode>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for HintCellRenderer {
        const NAME: &'static str = "PpHintCellRenderer";
        type Type = super::HintCellRenderer;
        type ParentType = gtk::CellRenderer;
    }

    impl ObjectImpl for HintCellRenderer {}

    impl HintCellRenderer {
        /// 取（并缓存）染好色的图标节点。
        pub(super) fn node_for(
            &self,
            color: &gdk::RGBA,
            scale: i32,
        ) -> Option<gtk::gsk::RenderNode> {
            {
                let cache = self.nodes.borrow();
                if let Some(node) = cache.get(&(HINT_ICON.to_string(), color.clone(), scale)) {
                    return Some(node.clone());
                }
            }
            let disp = gdk::Display::default()?;
            let theme = gtk::IconTheme::for_display(&disp);
            let paintable = theme.lookup_icon(
                HINT_ICON,
                &[],
                ICON_SIZE,
                scale,
                gtk::TextDirection::None,
                gtk::IconLookupFlags::empty(),
            );
            let mut snap = gtk::Snapshot::new();
            snap.push_color_matrix(
                &crate::panel::actioncell::tint_matrix(color),
                &graphene::Vec4::new(0.0, 0.0, 0.0, 0.0),
            );
            paintable.snapshot(&mut snap, ICON_SIZE as f64, ICON_SIZE as f64);
            // ⚠️ **必须把状态弹回去**（同 `actioncell`）：GTK 的
            //   `gtk_snapshot_to_node` 见到没弹干净的状态会警告。
            snap.pop();
            let node = snap.to_node()?;
            self.nodes.borrow_mut().insert(
                (HINT_ICON.to_string(), color.clone(), scale),
                node.clone(),
            );
            Some(node)
        }
    }

    impl CellRendererImpl for HintCellRenderer {
        /// 宽度固定（[`crate::panel::dbgrid::HINT_W`]）⇒ 文字区少这么宽。
        fn preferred_width<P: IsA<gtk::Widget>>(&self, _widget: &P) -> (i32, i32) {
            (crate::panel::dbgrid::HINT_W, crate::panel::dbgrid::HINT_W)
        }

        fn preferred_height<P: IsA<gtk::Widget>>(&self, _widget: &P) -> (i32, i32) {
            (ICON_SIZE, ICON_SIZE)
        }

        fn snapshot<P: IsA<gtk::Widget>>(
            &self,
            snapshot: &gtk::Snapshot,
            widget: &P,
            _background_area: &gdk::Rectangle,
            cell_area: &gdk::Rectangle,
            flags: gtk::CellRendererState,
        ) {
            if !self.show.get() {
                return;
            }
            // ⚠️ **颜色要跟「选中 / 聚焦」状态走**（同 `namecell` / `actioncell`）：
            //   键盘光标行是实底 accent ⇒ 图标得是 on_accent，否则「蓝底黑图」。
            #[allow(deprecated)]
            let ctx = widget.style_context();
            let state = crate::panel::namecell::cell_text_state(flags, widget.is_focus());
            ctx.save();
            ctx.set_state(state);
            let fg = ctx.color();
            ctx.restore();
            let scale = widget.scale_factor();
            let Some(node) = self.node_for(&fg, scale) else {
                return;
            };
            // ⚠️ **居中**：这个渲染器拿到的 cell_area 就是列尾那一条 ⇒
            //   图标画在它中间。
            let x = cell_area.x() as f32 + (cell_area.width() as f32 - ICON_SIZE as f32) / 2.0;
            let y = cell_area.y() as f32 + (cell_area.height() as f32 - ICON_SIZE as f32) / 2.0;
            snapshot.save();
            snapshot.translate(&graphene::Point::new(x, y));
            snapshot.append_node(&node);
            snapshot.restore();
        }
    }
}

glib::wrapper! {
    pub struct HintCellRenderer(ObjectSubclass<imp::HintCellRenderer>)
        @extends gtk::CellRenderer;
}

impl HintCellRenderer {
    pub fn new() -> Self {
        glib::Object::new()
    }

    /// 这一行**要不要画那颗 ⓘ**（`cell_data_func` 每画一行调一次）。
    pub fn set_show(&self, show: bool) {
        self.imp().show.set(show);
    }

    /// 当前是不是在画（测试钩子）。
    pub fn show(&self) -> bool {
        self.imp().show.get()
    }
}