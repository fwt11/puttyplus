//! 阶段 216 探针：**中文细横画有没有被 hinting 抹掉**。
//!
//! ## 为什么要有这个探针
//!
//! 用户 2026-12-03 报「这台电脑上文字总是被从高度方向截断」。
//! 真根因（真实机逐行量墨迹得出）：**FreeType 的 hinting** 把 12～13px
//! 的中文**细横画**（1px 高）对齐到像素网格时**厚度被舍成 0** ⇒
//! 那一条横画**整条消失**（「全」少了最底下一横）。
//!
//! ⚠️ **这类 bug 在 xvfb 里测不出来**（字体栈不同），也**测不出布局问题**
//!   （控件加高到 40px 渲染一模一样）⇒ 只能在**真实显示 + 真实字体**
//!   下**看像素**。
//!
//! ## 探针做什么
//!
//! - 用**程序自己的那套字体设置**（用户的 GTK 字体 ＋ 用户的界面字号档）
//!   摆一列探针字；
//! - 每个探针字的**最底下一行墨迹**必须是一条**横画**（宽），
//!   否则就是「细横画被抹掉了」；
//! - 把每个字在窗口里的位置打到 stdout ⇒ 截图脚本按坐标裁那块像素来判。
//!
//! ## 用法
//!
//! ```bash
//! DISPLAY=:0 bash tools/cjk_stroke_check.sh     # 真机检查（截图 + 判）
//! ```
//!
//! 直接跑也行（自己看输出）：
//! ```bash
//! DISPLAY=:0 ./target/debug/examples/cjk_stroke_probe
//! ```

use gtk::prelude::*;

/// 探针字：**最底下一笔都是一条横画** ⇒ 底横没了就看得出来。
///
/// ⚠️ **别挑「竖笔比横画还低」的字**：比如「干」「下」「百」——
///    它们的竖笔本来就垂到最下面 ⇒ 判据会误报。
///    （用思源黑体 13px 逐个量过墨迹才挑的这几个。）
const PROBE_CHARS: [&str; 10] = ["全", "主", "王", "生", "土", "工", "三", "至", "止", "五"];

/// 额外的字号档（px）：hinting 掉笔画与**字号**有关 ⇒ 多扫几档。
const EXTRA_PX: [u32; 4] = [11, 13, 14, 16];

fn main() {
    // ⚠️ **必须在 GTK 初始化之前**：fontconfig 只在进程里读一次配置。
    //   （装的是「只给含中日韩字形的字体关 hinting」的覆盖。）
    puttyplus::fontfix::install();

    gtk::init().expect("gtk init");

    // ⚠️ **用程序自己的那套设置**（用户的界面字号档 ＋ 密度）⇒
    //   探针量到的就是界面上真实的字号。
    puttyplus::density::load_saved();
    puttyplus::theme::apply(puttyplus::theme::Theme::Light);

    let css = gtk::CssProvider::new();
    let mut rules = String::new();
    for px in EXTRA_PX {
        rules.push_str(&format!("label.px{px} {{ font-size: {px}px; }}\n"));
    }
    css.load_from_data(&rules);
    if let Some(display) = gtk::gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &css,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }

    let win = gtk::Window::new();
    win.set_title(Some("PP-CJK-STROKE-PROBE"));
    // ⚠️ **不要标题栏**：截图脚本按「客户区坐标」裁像素 ⇒ 有标题栏就偏了。
    win.set_decorated(false);
    win.set_default_size(260, 520);
    let v = gtk::Box::new(gtk::Orientation::Vertical, 0);
    win.set_child(Some(&v));

    let mut labels: Vec<(String, gtk::Label)> = Vec::new();
    for ch in PROBE_CHARS {
        let l = gtk::Label::new(Some(ch));
        v.append(&l);
        labels.push((ch.to_string(), l));
    }
    for px in EXTRA_PX {
        let l = gtk::Label::new(Some("全"));
        l.add_css_class(&format!("px{px}"));
        v.append(&l);
        labels.push((format!("全@{px}px"), l));
    }
    win.present();

    let ctx = gtk::glib::MainContext::default();
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(900);
    while std::time::Instant::now() < deadline {
        while ctx.pending() {
            ctx.iteration(false);
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }

    // 字体与字号（打出来，脚本/人眼都能核对）
    if let Some(l) = labels.first().map(|(_, l)| l) {
        let layout = l.create_pango_layout(Some(&l.text()));
        let (_w, h) = layout.size();
        println!("PROBE-INFO 字号行盒={h} 单位=Pango");
    }
    for (i, (name, l)) in labels.iter().enumerate() {
        let b = l.compute_bounds(&win).unwrap_or_default();
        println!(
            "PROBE {i} {name} {} {} {} {}",
            b.x(),
            b.y(),
            b.width(),
            b.height()
        );
    }
    println!("PROBE-READY");
    use std::io::Write;
    let _ = std::io::stdout().flush();

    // 留在屏幕上，等截图脚本抓（脚本会 kill 掉它）。
    loop {
        while ctx.pending() {
            ctx.iteration(false);
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}
