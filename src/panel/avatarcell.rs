//! 容器表的「**名称格**」：**彩色标识 ＋ 双行名称**（阶段 196）。
//!
//! 仿 Davish 的容器列表：左边一个**按名字上色的圆角方块**，右边
//! **容器名（第一行）＋ 镜像 tag（第二行，小字等宽）**。
//!
//! ⚠️ **为什么必须自绘**（探针实测 2026-11-28，探针用完即删）：
//!   GTK4 的 `TreeView` **同一列里放两个渲染器是左右排**（不是上下叠）⇒
//!   「双行」靠两个 `CellRendererText` **做不出来**。
//!
//! ⚠️ **文字怎么画**：依赖树里**没有 pangocairo**（cairo 画不了字）⇒
//!   用 `widget.create_pango_layout()` ＋ GSK 的 `snapshot.append_layout()`
//!   （[`crate::panel::pillcell`] / [`crate::panel::namecell`] 早就在用同一
//!   套路 ⇒ **不新增任何依赖**）。
//!
//! ⚠️ **颜色**：方块色由 [`crate::uikit::avatar_color`] 给（同一个名字永远
//!   同一个颜色 ⇒ 用户能靠颜色认容器）；文字色**跟选择态走**（选中行底色会
//!   变 ⇒ 文字也得跟着变，见 [`crate::panel::namecell::cell_text_state`]）。

use std::cell::{Cell as StdCell, RefCell};

use gtk::prelude::*;
use gtk::subclass::prelude::*;
use gtk::{gdk, graphene, gsk};

/// 彩色方块的边长（像素）。
const AVATAR: f32 = 18.0;
/// 方块与文字的间距。
const GAP: f32 = 7.0;
/// 第二行相对第一行的下移量。
const LINE2_DY: f32 = 11.0;
/// 第二行字号（pango 单位：1024 = 1pt）。
const TAG_SIZE: i32 = 9 * 1024;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct AvatarCellRenderer {
        /// 容器名（第一行）。
        pub name: RefCell<String>,
        /// 镜像 tag（第二行；**空 ⇒ 不画第二行**，行高回到单行）。
        pub tag: RefCell<String>,
        /// 彩色标识的颜色（RGB，各 0..1）。
        pub color: StdCell<(f64, f64, f64)>,
        /// 名字要不要**加粗**（compose 项目行加粗 ⇒ 一眼认得出）。
        pub bold: StdCell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for AvatarCellRenderer {
        const NAME: &'static str = "PpAvatarCellRenderer";
        type Type = super::AvatarCellRenderer;
        type ParentType = gtk::CellRenderer;
    }

    impl ObjectImpl for AvatarCellRenderer {}

    impl CellRendererImpl for AvatarCellRenderer {
        fn preferred_width<P: IsA<gtk::Widget>>(&self, _widget: &P) -> (i32, i32) {
            // 列宽由**列自己**的 min_width 决定（跟 namecell / pillcell 同款
            // ⇒ 内容不撑列 ⇒ 响应式分档才换得掉）。
            (1, 1)
        }

        fn preferred_height<P: IsA<gtk::Widget>>(&self, widget: &P) -> (i32, i32) {
            let layout = widget.create_pango_layout(Some("Ag"));
            let (_, h) = layout.pixel_size();
            // 有第二行 ⇒ 行高多一行。
            let tag_h = if self.tag.borrow().is_empty() {
                0
            } else {
                LINE2_DY as i32
            };
            // ⚠️ **阶段 206：留白跟密度走**（`density::row_padding()`）。
            //   以前这里是**写死的 8** ⇒ ① 容器表**不受密度设置影响**
            //   （文件列表受、容器表不受 ⇒ 两张表一个样一个不一样）；
            //   ② 也没法「放宽呼吸感」（行高只由 `row_padding()` 说了算）。
            let pad = crate::density::row_padding() * 2;
            (h + tag_h + pad, h + tag_h + pad)
        }

        fn snapshot<P: IsA<gtk::Widget>>(
            &self,
            snapshot: &gtk::Snapshot,
            widget: &P,
            _background_area: &gdk::Rectangle,
            cell_area: &gdk::Rectangle,
            flags: gtk::CellRendererState,
        ) {
            let name = self.name.borrow().clone();
            if name.is_empty() {
                return;
            }
            let tag = self.tag.borrow().clone();
            let (r, g, b) = self.color.get();

            // 文字色：跟选择态走（选中行底色会变 ⇒ 文字也得跟着变）。
            #[allow(deprecated)]
            let ctx = widget.style_context();
            let st = crate::panel::namecell::cell_text_state(flags, widget.is_focus());
            ctx.save();
            ctx.set_state(st);
            let color = ctx.color();
            ctx.restore();

            let cell_x = cell_area.x() as f32;
            let cell_y = cell_area.y() as f32;
            let cell_w = cell_area.width() as f32;
            let cell_h = cell_area.height() as f32;

            // ---- 彩色方块（左边）----
            let ax = cell_x + 2.0;
            let ay = cell_y + (cell_h - AVATAR) / 2.0;
            let abounds = graphene::Rect::new(ax, ay, AVATAR, AVATAR);
            let radius = AVATAR * 0.3;
            let rr = gsk::RoundedRect::new(
                abounds,
                graphene::Size::new(radius, radius),
                graphene::Size::new(radius, radius),
                graphene::Size::new(radius, radius),
                graphene::Size::new(radius, radius),
            );
            let mut ac = gdk::RGBA::new(r as f32, g as f32, b as f32, 1.0);
            snapshot.push_rounded_clip(&rr);
            snapshot.append_color(&ac, &abounds);
            snapshot.pop();

            // ---- 文字（方块右边）----
            let text_x = ax + AVATAR + GAP;
            let avail = (cell_x + cell_w - text_x - 4.0).max(8.0);

            // 第一行：容器名
            let mut layout = widget.create_pango_layout(Some(&name));
            // ⚠️ **加粗走 markup**（`<b>…</b>`）而不是换 `FontDescription`
            //   ——后者会把**字体族**也换掉（描述里没写族 ⇒ 落到默认字体）
            //   ⇒ 名字就跟别的字不一样大了。
            if self.bold.get() {
                layout.set_markup(&format!("<b>{}</b>", glib::markup_escape_text(&name)));
            }
            layout.set_single_paragraph_mode(true);
            let (tw, th) = layout.pixel_size();
            if tw as f32 > avail {
                layout.set_ellipsize(gtk::pango::EllipsizeMode::End);
                layout.set_width((avail as i32) * gtk::pango::SCALE);
            }
            let y = if tag.is_empty() {
                // 没有第二行 ⇒ 垂直居中（单行时看着不飘）。
                cell_y + (cell_h - th as f32) / 2.0
            } else {
                cell_y + 3.0
            };
            snapshot.save();
            snapshot.translate(&graphene::Point::new(text_x, y));
            snapshot.append_layout(&layout, &color);
            snapshot.restore();

            // 第二行：镜像 tag（小字、等宽、淡一点）
            if !tag.is_empty() {
                let mut l = widget.create_pango_layout(Some(&tag));
                l.set_single_paragraph_mode(true);
                let mut desc = gtk::pango::FontDescription::new();
                desc.set_size(TAG_SIZE);
                desc.set_family("monospace");
                l.set_font_description(Some(&desc));
                if l.pixel_size().0 as f32 > avail {
                    l.set_ellipsize(gtk::pango::EllipsizeMode::End);
                    l.set_width((avail as i32) * gtk::pango::SCALE);
                }
                let mut dim = color.clone();
                dim.set_alpha(color.alpha() * 0.66);
                snapshot.save();
                snapshot.translate(&graphene::Point::new(
                    text_x,
                    y + th as f32 + (LINE2_DY - th as f32).max(0.0),
                ));
                snapshot.append_layout(&l, &dim);
                snapshot.restore();
            }
        }
    }
}

glib::wrapper! {
    pub struct AvatarCellRenderer(ObjectSubclass<imp::AvatarCellRenderer>)
        @extends gtk::CellRenderer;
}

impl AvatarCellRenderer {
    pub fn new() -> Self {
        glib::Object::new()
    }

    /// 容器名（第一行）。
    pub fn set_name(&self, text: String) {
        self.imp().name.replace(text);
    }

    /// 镜像 tag（第二行；空 ⇒ 不画第二行）。
    pub fn set_tag(&self, text: String) {
        self.imp().tag.replace(text);
    }

    /// 彩色标识的颜色（RGB，各 0..1）。
    pub fn set_avatar_color(&self, rgb: (f64, f64, f64)) {
        self.imp().color.set(rgb);
    }

    /// 名字要不要**加粗**（compose 项目行加粗 ⇒ 一眼认得出）。
    pub fn set_bold(&self, on: bool) {
        self.imp().bold.set(on);
    }

    /// 测试钩子：**当前的名字**（冒烟验「字真的画出来了」）。
    pub fn name_text(&self) -> String {
        self.imp().name.borrow().clone()
    }

    /// 测试钩子：**当前的镜像 tag**。
    pub fn tag_text(&self) -> String {
        self.imp().tag.borrow().clone()
    }
}
