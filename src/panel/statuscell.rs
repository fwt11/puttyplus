//! 状态单元格（阶段 205）：**彩点 ＋ 彩色文字**，**不要底色**。
//!
//! ## 为什么不是「药丸」
//!
//! 以前这里画的是**圆角胶囊底 + 色点 + 正文色文字**（美化·地基 2/5 的
//! 「药丸」：给状态一个**形状**，一屏 30 行时扫得出「哪些在跑」）。
//!
//! ⚠️ **阶段 205 按 Davish 那个观感改了**：Davish 的容器详情页写的是
//!   **「运行中: 已运行 13 小时 8 分钟」** —— 「运行中」是**绿色加粗**的
//!   **文字**，**底下没有任何底色** ⇒ 一行里只有**状态本身**带颜色。
//! ⇒ 现在这里是「**● 运行 2 小时**」：**点**是状态色、**字**也是状态色、
//!   **不画底色** ⇒ 跟详情页、与 Davish 都是同一套观感。
//!
//! ## 为什么字能是状态色
//!
//! - 以前字是正文色，是因为**字压在状态色淡底上**（同一个色系 ⇒ 对比度
//!   ~1.1:1）⇒ 现在**没有底色**了 ⇒ 字直接压在**面板底**上 ⇒ 状态色
//!   压面板底的对比度由 [`crate::theme`] 的单测钉着（≥4.5:1）。
//! - ⚠️ **选中行例外**：选中底是淡 accent ⇒ 状态色压在上面只有 ~4.1:1
//!   ⇒ 选中时**字改用选中态的文字色**（跟药丸时代一个口径），**点**
//!   保持状态色（非文字图形只要 3:1 ⇒ 够）。
//!
//! ## 颜色全部**跟主题走**（项目硬规矩，UI 审查 D1 的教训）
//!
//! - 圆点与文字：[`crate::theme::state_hex`]；
//! - 选中时的文字：样式上下文的文字色（见
//!   [`crate::panel::namecell::cell_text_state`]，`:focus` 那个坑的教训
//!   同样适用）。

use std::cell::{Cell as StdCell, RefCell};
use std::collections::HashMap;

use gtk::prelude::*;
use gtk::subclass::prelude::*;
use gtk::{gdk, glib, graphene, gsk};

/// 状态档位。
///
/// 比 [`crate::theme::State`] 多一个 `Dim`（灰）：「已停止 / 已创建」
/// **不是错误**，只是没在跑（跟 `state_markup` 的口径一致）；
/// compose 父行也没有自己的状态 ⇒ 同样灰。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StatusState {
    /// 运行中（绿）。
    Ok,
    /// 已暂停 / 重启中（黄）。
    Warn,
    /// 已失效（红）。
    Err,
    /// 中性：已停止 / 已创建 / compose 父行（灰）。
    ///
    /// **默认档**：未知状态宁可低调，不许装绿。
    #[default]
    Dim,
}

impl StatusState {
    /// 这一档的**状态色**（点与字都用它）—— **全走主题令牌**。
    ///
    /// ⚠️ **走 `status_text_hex` 而不是 `state_hex`**：状态色当**文字色**
    ///   用时得够 AA（暗色主题的 `pp_err` 压窗底只有 3.70:1 ⇒ 那个函数
    ///   会把它调亮一档）⇒ 见 [`crate::theme::status_text_hex`]。
    pub fn color(self) -> String {
        use crate::theme::{state_hex, State};
        match self {
            StatusState::Ok => crate::theme::status_text_hex(State::Ok),
            StatusState::Warn => crate::theme::status_text_hex(State::Warn),
            StatusState::Err => crate::theme::status_text_hex(State::Err),
            StatusState::Dim => crate::theme::dim_hex(),
        }
    }
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct StatusCellRenderer {
        pub text: RefCell<String>,
        /// 状态档位（`StatusState` as u8；StdCell 不是字段类型限制，是够用）。
        pub state: StdCell<u8>,
        /// **每一档最后画上去的圆点色**（阶段 205：冒烟要读「真的画了什么」）。
        ///
        /// ⚠️ **为什么按档位分别记**：一屏里各种状态的容器都有 ⇒ 「最后画
        ///   的那一格」是**哪一档**取决于滚动位置 ⇒ 只记一个的话，冒烟得
        ///   猜「最后那格是不是运行中的」⇒ 按档位记 ⇒ 冒烟能直接问
        ///   「运行中那一档的点是什么色」。
        pub dot_by_state: RefCell<HashMap<u8, String>>,
        /// **每一档最后画上去的「没选中」那格的文字色**（阶段 205）。
        ///
        /// ⚠️ **为什么单独记「没选中」**：选中行的字必须换成**正文色**（状态
        ///   色压实心 accent 底只有 ~1:1 ⇒ 根本看不清）⇒ 验「绿字」要验
        ///   **没选中**的那些行。
        pub text_plain_by_state: RefCell<HashMap<u8, String>>,
        /// 最后那一格**是不是选中的**（选中 ⇒ 文字色换成了正文色）。
        pub last_selected: StdCell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for StatusCellRenderer {
        const NAME: &'static str = "PpStatusCellRenderer";
        type Type = super::StatusCellRenderer;
        type ParentType = gtk::CellRenderer;
    }

    impl ObjectImpl for StatusCellRenderer {}

    impl CellRendererImpl for StatusCellRenderer {
        fn preferred_width<P: IsA<gtk::Widget>>(&self, _widget: &P) -> (i32, i32) {
            // 列宽由列自己的 min_width 决定（跟 namecell 同款：内容不撑列）
            (1, 1)
        }

        fn preferred_height<P: IsA<gtk::Widget>>(&self, widget: &P) -> (i32, i32) {
            // 没有胶囊了 ⇒ 高度就是文字高（行高由密度那套管）
            let layout = widget.create_pango_layout(Some("Ag"));
            let (_, h) = layout.pixel_size();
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
            let text = self.text.borrow().clone();
            if text.is_empty() {
                return;
            }
            let state = StatusState::from_u8(self.state.get());

            // ⚠️ 颜色认不出来就整个不画（宁可没东西，不画错色）
            let hex = state.color();
            let Some(dot) = gdk::RGBA::parse(&hex).ok() else {
                return;
            };

            let mut layout = widget.create_pango_layout(Some(&text));
            layout.set_single_paragraph_mode(true);
            let (mut tw, mut th) = layout.pixel_size();

            // ⚠️ 太宽就省略（列宽固定 ⇒ 长状态不挤邻居列）
            let avail = (cell_area.width() as f32 - DOT - DOT_GAP).max(1.0);
            if tw as f32 > avail {
                layout.set_ellipsize(gtk::pango::EllipsizeMode::End);
                layout.set_width((avail as i32) * gtk::pango::SCALE);
                let (_, h2) = layout.pixel_size();
                tw = tw.min(avail as i32);
                th = h2;
            }

            // ⚠️ **选中行的字换色**：状态色压淡 accent 底只有 ~4.1:1 ⇒
            //   选中时用**选中态的文字色**（跟药丸时代一个口径）；
            //   **点**保持状态色（非文字图形只要 3:1 ⇒ 够）。
            let selected = flags.contains(gtk::CellRendererState::SELECTED);
            let text_color = if selected {
                #[allow(deprecated)]
                let ctx = widget.style_context();
                let st = crate::panel::namecell::cell_text_state(flags, widget.is_focus());
                ctx.save();
                ctx.set_state(st);
                let c = ctx.color();
                ctx.restore();
                c
            } else {
                dot
            };

            // 点：垂直居中，水平贴列起点
            let d = DOT - 1.0;
            let py = cell_area.y() as f32 + (cell_area.height() as f32 - DOT) / 2.0;
            let dot_bounds = graphene::Rect::new(cell_area.x() as f32, py, d, d);
            let drr = gsk::RoundedRect::new(
                dot_bounds,
                graphene::Size::new(d / 2.0, d / 2.0),
                graphene::Size::new(d / 2.0, d / 2.0),
                graphene::Size::new(d / 2.0, d / 2.0),
                graphene::Size::new(d / 2.0, d / 2.0),
            );
            snapshot.push_rounded_clip(&drr);
            snapshot.append_color(&dot, &dot_bounds);
            snapshot.pop();

            // ⚠️ **记下画了什么**（阶段 205）：冒烟要读「真的画了什么颜色」
            //   ⇒ 不能让冒烟自己重算一遍（那就是糊弄断言）。
            // ⚠️ **记的是「真的画上去的色」**（不是「打算用的色」）——
            //   否则断言就是空的：把文字改成正文色，钩子照样报状态色 ⇒
            //   断言永远绿（2026-11-29 实测踩到：反向验证**没变红**）。
            // ⚠️ **记的是 hex**（不是 `RGBA::to_string()` 的 `rgb(r,g,b)`）
            //   ⇒ 冒烟能直接跟 `theme::status_text_hex()` 的值比。
            let slot = state as u8;
            self.dot_by_state
                .borrow_mut()
                .insert(slot, crate::theme::rgba_hex(&dot));
            if !selected {
                self.text_plain_by_state
                    .borrow_mut()
                    .insert(slot, crate::theme::rgba_hex(&text_color));
            }

            // 文字：点右侧，垂直居中
            let ly = cell_area.y() as f32 + (cell_area.height() as f32 - th as f32) / 2.0;
            snapshot.save();
            snapshot.translate(&graphene::Point::new(
                cell_area.x() as f32 + DOT + DOT_GAP,
                ly,
            ));
            snapshot.append_layout(&layout, &text_color);
            snapshot.restore();
        }
    }
}

glib::wrapper! {
    pub struct StatusCellRenderer(ObjectSubclass<imp::StatusCellRenderer>)
        @extends gtk::CellRenderer;
}

/// 圆点直径。
const DOT: f32 = 8.0;
/// 圆点与文字的间距。
const DOT_GAP: f32 = 6.0;

impl StatusCellRenderer {
    pub fn new() -> Self {
        glib::Object::new()
    }

    pub fn set_text(&self, text: String) {
        self.imp().text.replace(text);
    }

    pub fn set_state(&self, state: StatusState) {
        self.imp().state.set(state as u8);
    }

    /// 冒烟用：当前生效的档位。
    pub fn state(&self) -> StatusState {
        StatusState::from_u8(self.imp().state.get())
    }

    /// 冒烟用：**某一档最后画上去的圆点色**（阶段 205）。
    pub fn dot_color_of(&self, state: StatusState) -> String {
        self.imp()
            .dot_by_state
            .borrow()
            .get(&(state as u8))
            .cloned()
            .unwrap_or_default()
    }

    /// 冒烟用：**某一档最后画上去的「没选中」那格的文字色**（阶段 205）。
    ///
    /// ⚠️ **这个才是「绿字」的真身**：选中行的字必须换成正文色（状态色压
    ///   实心 accent 底只有 ~1:1）⇒ 验绿字要验**没选中**的那些行。
    pub fn plain_text_color_of(&self, state: StatusState) -> String {
        self.imp()
            .text_plain_by_state
            .borrow()
            .get(&(state as u8))
            .cloned()
            .unwrap_or_default()
    }
}

impl StatusState {
    /// u8 往返（StdCell 存档用）。越界一律回退 Dim（渲染不 panic）。
    fn from_u8(v: u8) -> Self {
        match v {
            0 => StatusState::Ok,
            1 => StatusState::Warn,
            2 => StatusState::Err,
            _ => StatusState::Dim,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 档位的 u8 往返必须无损；越界回退 Dim（不能 panic）。
    ///
    /// ⚠️ **别在这里 `StatusCellRenderer::new()`**：libtest 跑在子线程，
    ///    GTK 对象只能在主线程建（AGENTS.md 的老坑）⇒ 渲染器本身
    ///    归冒烟管，单测只管纯逻辑。
    #[test]
    fn 档位往返无损() {
        for (s, v) in [
            (StatusState::Ok, 0u8),
            (StatusState::Warn, 1),
            (StatusState::Err, 2),
            (StatusState::Dim, 3),
        ] {
            assert_eq!(StatusState::from_u8(v), s, "档位 {s:?} 的 u8 往返丢了");
        }
        assert_eq!(StatusState::from_u8(99), StatusState::Dim, "越界该回退 Dim");
    }

    /// 三档 + 灰档的颜色都必须是**合法颜色**（cairo/gdk 要 RGB）。
    #[test]
    fn 档位颜色都合法() {
        for s in [
            StatusState::Ok,
            StatusState::Warn,
            StatusState::Err,
            StatusState::Dim,
        ] {
            let c = s.color();
            assert!(gdk::RGBA::parse(&c).is_ok(), "{s:?} 的颜色 {c} 不合法");
        }
    }

    /// 默认档是灰（Dim）：未知状态宁可低调，不许装绿。
    #[test]
    fn 默认档是灰() {
        assert_eq!(StatusState::default(), StatusState::Dim);
    }
}
