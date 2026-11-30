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
//!
//! ## ⚠️ 阶段 211：行高**必须**量得准，否则第二行会被切掉一半
//!
//! 用户 2026-11-30 报「红框框出来的字都没显示全」。像素统计（用户自己的
//! 截图）确认：容器表第 0 行的第二行「4 个容器」只画了 **7 行**（正常 12 行）
//! ⇒ **被行的下边界切掉了**。
//!
//! **根因**：这里**测量**与**绘制**各算各的 ——
//! - 测量（[`CellRendererImpl::preferred_height`]）用的是「字体高 ＋ 一个
//!   **写死的** `LINE2_DY = 11`」；
//! - 绘制（[`CellRendererImpl::snapshot`]）用的是「名字布局的**真实**高度」，
//!   第二行再往下挪 `max(LINE2_DY - th, 0)`。
//!
//! ⇒ 两个数**对不上**（实测：行高量成 **32px**，而两行实际要 **37px**）
//! ⇒ 差出来的 5px 全从第二行头上砍 ⇒ **字被切一半**。
//!
//! ⇒ 现在改成：**测量与绘制共用同一套真实布局高度**
//! （见 [`two_line_height`] ＋ 绘制时的「安全网」）⇒ 行高恒定够用。

use std::cell::{Cell as StdCell, RefCell};

use gtk::prelude::*;
use gtk::subclass::prelude::*;
use gtk::{gdk, graphene, gsk};

/// 彩色方块的边长（像素）。
const AVATAR: f32 = 18.0;
/// 方块与文字的间距。
const GAP: f32 = 7.0;
/// 第二行字号（pango 单位：1024 = 1pt）。
const TAG_SIZE: i32 = 9 * 1024;

/// **测量用的参考文字**（**含中文** ⇒ 连 CJK 回退字体的行高一起覆盖）。
///
/// ⚠️ **为什么不用「当前内容」去量**（阶段 211 的根因之一）：
///   GTK4 的 TreeView 是**先量行高、后填内容**（`cell_data_func` 是绘制时
///   才跑的）⇒ 量行高那一刻渲染器里可能还是**空的** ⇒ 量出来的行高偏小
///   ⇒ 行矮 ⇒ **第二行被切**。
///   ⇒ 改成量一段**参考文字** ⇒ 得到一个**上限** ⇒ 任何真实内容都装得下
///   ⇒ 行高**恒定**（也不再随「这一行有没有 tag」变来变去）。
const REF_TEXT: &str = "Ag汉";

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
        /// **画过多少格**（冒烟用：确认「真的画过了」，别拿空数据当通过）。
        pub draw_count: StdCell<u32>,
        /// 最后一格的高度（像素；冒烟用：跟 [`super::two_line_height`] 比）。
        pub last_cell_h: StdCell<i32>,
        /// 所有画过的格里**最差的余量**（格子底 − 内容底，**安全网生效后**）。
        ///
        /// ⚠️ **它恒 ≥ 0**（安全网把第二行往上收了）⇒ **不能**拿它当
        ///   「有没有被切」的判据 ⇒ 判据是 [`Self::worst_overflow`]。
        pub worst_slack: StdCell<i32>,
        /// 所有画过的格里**最大的溢出**（内容底 − 格子底，**不算安全网**）。
        ///
        /// ⚠️ **正数 = 行高不够，第二行本来会被切掉**（用户 2026-11-30
        ///   报的那个）⇒ 这是**对 bug 敏感**的量（安全网之前算的）。
        pub worst_overflow: StdCell<i32>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for AvatarCellRenderer {
        const NAME: &'static str = "PpAvatarCellRenderer";
        type Type = super::AvatarCellRenderer;
        type ParentType = gtk::CellRenderer;
    }

    impl ObjectImpl for AvatarCellRenderer {
        fn constructed(&self) {
            self.parent_constructed();
            // ⚠️ **「还没画过」不能当成 0 余量**（那会伪装成「刚好贴边」）
            //   ⇒ 初始给一个**极大值** ⇒ 冒烟要连 `draw_count` 一起看。
            self.worst_slack.set(i32::MAX);
            self.worst_overflow.set(0);
        }
    }

    impl CellRendererImpl for AvatarCellRenderer {
        fn preferred_width<P: IsA<gtk::Widget>>(&self, _widget: &P) -> (i32, i32) {
            // 列宽由**列自己**的 min_width 决定（跟 namecell / pillcell 同款
            // ⇒ 内容不撑列 ⇒ 响应式分档才换得掉）。
            (1, 1)
        }

        fn preferred_height<P: IsA<gtk::Widget>>(&self, widget: &P) -> (i32, i32) {
            // ⚠️ **阶段 211：这里必须是「两行的真实需要高度」**，
            //   而且**不能依赖当前内容**（量的时候内容还没填）。
            //   ⇒ 走 [`super::two_line_height`]（参考文字 ⇒ 上限 ⇒ 恒定）。
            let h = super::two_line_height(widget);
            (h, h)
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
            // ⚠️ **留白按密度走**（跟 [`crate::density::row_padding`] 一致）
            //   ⇒ 测量与绘制用的是**同一个**数（阶段 211）。
            let pad = crate::density::row_padding() as f32;

            // 第一行：容器名
            let mut layout = super::name_layout(widget, &name, self.bold.get());
            let (tw, th1) = layout.pixel_size();
            if tw as f32 > avail {
                layout.set_ellipsize(gtk::pango::EllipsizeMode::End);
                layout.set_width((avail as i32) * gtk::pango::SCALE);
            }
            let y1 = if tag.is_empty() {
                // 没有第二行 ⇒ 垂直居中（单行时看着不飘）。
                cell_y + (cell_h - th1 as f32) / 2.0
            } else {
                cell_y + pad
            };
            snapshot.save();
            snapshot.translate(&graphene::Point::new(text_x, y1));
            snapshot.append_layout(&layout, &color);
            snapshot.restore();

            // 第二行：镜像 tag（小字、等宽、淡一点）
            let mut bottom = cell_y + cell_h;
            if !tag.is_empty() {
                let mut l = super::tag_layout(widget, &tag);
                let (_, th2) = l.pixel_size();
                if l.pixel_size().0 as f32 > avail {
                    l.set_ellipsize(gtk::pango::EllipsizeMode::End);
                    l.set_width((avail as i32) * gtk::pango::SCALE);
                }
                let mut dim = color.clone();
                dim.set_alpha(color.alpha() * 0.66);
                // ⚠️ **阶段 211：第二行紧跟第一行**（不再用写死的偏移量）
                let mut y2 = y1 + th1 as f32;
                // ⚠️ **溢出量**：内容**本来**要超出格子多少（**安全网之前**）
                //   ⇒ 这才是「行高够不够」的判据（安全网之后余量恒 ≥ 0，
                //   拿它当判据会**掩盖**行高量小了这件事）。
                let overflow = (y2 + th2 as f32 - (cell_y + cell_h)).ceil().max(0.0) as i32;
                if overflow > self.worst_overflow.get() {
                    self.worst_overflow.set(overflow);
                }
                // ⚠️ **安全网**：格子不够高时**把第二行往上收**
                //   ⇒ 宁可两行挨得紧，也**不要把字切一半**
                //   （用户 2026-11-30 报的就是「字被切一半」）。
                if y2 + th2 as f32 > bottom {
                    y2 = (bottom - th2 as f32).max(cell_y);
                }
                snapshot.save();
                snapshot.translate(&graphene::Point::new(text_x, y2));
                snapshot.append_layout(&l, &dim);
                snapshot.restore();
                // 内容底 = 第二行的底 ⇒ 余量 = 格子底 − 内容底
                bottom = (y2 + th2 as f32).min(cell_y + cell_h);
            }

            // ---- 记录「真的画了什么」（冒烟要读**画出来的**东西）----
            self.draw_count.set(self.draw_count.get() + 1);
            self.last_cell_h.set(cell_area.height());
            let slack = ((cell_y + cell_h) - bottom).round() as i32;
            if slack < self.worst_slack.get() {
                self.worst_slack.set(slack);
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

    /// 测试钩子：**画过多少格**。
    ///
    /// ⚠️ **为什么要有**：光看「余量」不够 —— 一格都没画过时余量是
    ///   「没意义的大数」⇒ 会伪装成通过 ⇒ 必须连这个一起看。
    pub fn draw_count(&self) -> u32 {
        self.imp().draw_count.get()
    }

    /// 测试钩子：**最后一格的高度**（像素）。
    pub fn last_cell_height(&self) -> i32 {
        self.imp().last_cell_h.get()
    }

    /// 测试钩子：**所有画过的格里最差的余量**（格子底 − 内容底，安全网之后）。
    ///
    /// ⚠️ **它恒 ≥ 0**（安全网把第二行往上收了）⇒ **不能**拿它当「有没有被
    ///   切」的判据 ⇒ 判据是 [`AvatarCellRenderer::worst_overflow`]。
    ///   `i32::MAX` = 一格都没画过 ⇒ 要连 [`AvatarCellRenderer::draw_count`]
    ///   一起看。
    pub fn worst_slack(&self) -> i32 {
        self.imp().worst_slack.get()
    }

    /// 测试钩子：**所有画过的格里最大的溢出**（内容底 − 格子底，安全网之前）。
    ///
    /// ⚠️ **正数 = 行高不够 ⇒ 第二行本来会被切掉**（用户 2026-11-30 报的
    ///   那个 bug）⇒ 冒烟拿它当判据（**0 = 没被切**）。
    pub fn worst_overflow(&self) -> i32 {
        self.imp().worst_overflow.get()
    }
}

/// 第一行（容器名）的**布局**（**加粗走 markup**，见下）。
///
/// ⚠️ **为什么加粗走 markup 而不是换 `FontDescription`**：
///   后者会把**字体族**也换掉（描述里没写族 ⇒ 落到默认字体）
///   ⇒ 名字就跟别的字不一样大了。
fn name_layout<P: IsA<gtk::Widget>>(widget: &P, name: &str, bold: bool) -> gtk::pango::Layout {
    let mut layout = widget.create_pango_layout(Some(name));
    if bold {
        layout.set_markup(&format!("<b>{}</b>", glib::markup_escape_text(name)));
    }
    layout.set_single_paragraph_mode(true);
    layout
}

/// 第二行（镜像 tag）的**布局**（小字、等宽）。
fn tag_layout<P: IsA<gtk::Widget>>(widget: &P, tag: &str) -> gtk::pango::Layout {
    let mut layout = widget.create_pango_layout(Some(tag));
    layout.set_single_paragraph_mode(true);
    let mut desc = gtk::pango::FontDescription::new();
    desc.set_size(TAG_SIZE);
    desc.set_family("monospace");
    layout.set_font_description(Some(&desc));
    layout
}

/// 参考文字的**布局高度**（`size` = pango 字号；`None` = 跟随控件字体）。
fn ref_line_height<P: IsA<gtk::Widget>>(widget: &P, size: Option<i32>) -> i32 {
    let layout = widget.create_pango_layout(Some(REF_TEXT));
    if let Some(sz) = size {
        let mut desc = gtk::pango::FontDescription::new();
        desc.set_size(sz);
        desc.set_family("monospace");
        layout.set_font_description(Some(&desc));
    }
    layout.pixel_size().1
}

/// 两行内容**需要**的高度（**单一来源**：测量与绘制共用它）。
///
/// ⚠️ **为什么用参考文字而不是当前内容**：见 [`REF_TEXT`] 的说明
///   （GTK4 先量后填 ⇒ 量的时候内容还是空的）。
pub fn two_line_height<P: IsA<gtk::Widget>>(widget: &P) -> i32 {
    two_line_height_from(
        ref_line_height(widget, None),
        ref_line_height(widget, Some(TAG_SIZE)),
        crate::density::row_padding(),
    )
}

/// [`two_line_height`] 的**纯函数版**（单测直接测它，不依赖 GTK）。
///
/// ⚠️ **为什么要有纯函数版**：阈值不许在测试里抄一份 ⇒ 公式只此一处。
pub fn two_line_height_from(h1: i32, h2: i32, pad: i32) -> i32 {
    pad + h1 + h2 + pad
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 两行高度**必须**装得下两行字（还多出上下留白）。
    ///
    /// ⚠️ **这条是「反向验证」的锚**：把 `two_line_height_from` 里的
    ///    `h2` 去掉（回到旧公式「写死的 11px」）⇒ 它立刻会红。
    #[test]
    fn 两行高度装得下两行字() {
        for (h1, h2, pad) in [(19, 15, 5), (20, 18, 1), (17, 13, 3)] {
            let h = two_line_height_from(h1, h2, pad);
            assert!(
                h >= h1 + h2,
                "两行需要 {h1}+{h2}={}px，算出来只有 {h}px ⇒ 第二行会被切",
                h1 + h2
            );
            assert_eq!(h, h1 + h2 + pad * 2, "上下留白各 {pad}px 不该丢");
        }
    }

    /// **旧公式就是不够**：写死的 11px 第二行 + 字体高 ⇒ 比真实需要小。
    ///
    /// ⚠️ 这条钉的是「为什么不能回到老公式」⇒ 免得以后有人「优化」回去。
    #[test]
    fn 旧公式不够用() {
        let (h1, h2, pad) = (19, 18, 1);
        let old = h1 + 11 + pad * 2; // 老公式：第二行按写死的 11px 算
        assert!(
            old < h1 + h2 + pad * 2,
            "老公式 {old} 竟然够了 ⇒ 那就不用改（结论反了）"
        );
    }
}
