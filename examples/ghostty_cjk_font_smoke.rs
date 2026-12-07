//! 阶段 217：终端的「**西文 + 汉字**」两套字体 ⇒ 冒烟。
//!
//! ## 验什么
//!
//! 1. **汉字真的画出来了**：喂「中A文」⇒ 那几格里有墨迹（不是空白）——
//!    用户 2026-12-08 报的就是「汉字看不到」。
//! 2. **汉字用的是「汉字字体」那一档**：换一个**别的**中文字体再渲一遍
//!    ⇒ 汉字那几格的像素**必须不同**（不同字体 ⇒ 不同字形）。
//!    ⇒ 这一条钉的是「汉字段真的用了回退字体」，不是碰巧画出来了。
//! 3. **西文那几格不受影响**：换汉字字体时，西文那格的像素**必须完全
//!    一样** ⇒ 换字体不会把西文也带跑。
//!
//! ## 为什么 Linux 上也能验
//!
//! Linux（fontconfig）本来就会给汉字回退 ⇒ 「汉字有没有画出来」在 Linux
//! 上**证明不了** Windows 的行为 ⇒ 真正要钉的是第 2 条：**渲染层确实按
//! 「这一段是不是汉字」选了不同的字体**（Windows 的 Pango 后端不做这件事，
//! 见 `termview::font_description` 的注释）。
//!
//! 运行：
//! ```text
//! cargo run --example ghostty_cjk_font_smoke --features ghostty
//! ```
//! ⚠️ 需要 **Zig 0.17**（编译 libghostty-vt 用）与**真显示服务**
//!    （Linux 上用 `xvfb-run -a`）。
//! ⚠️ 本机**没有中文字体** ⇒ 直接跳过（不算失败）。

use gtk::glib;
use gtk::prelude::*;

/// 屏幕内容（西文 + 汉字）。
const SAMPLE: &[u8] = "A中文".as_bytes();

/// 泵一会儿主循环。
fn pump(ms: u64) {
    let ctx = glib::MainContext::default();
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(ms);
    while std::time::Instant::now() < deadline {
        while ctx.pending() {
            ctx.iteration(false);
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// 这个字体**有没有汉字字形**。
fn has_cjk(family: &str) -> bool {
    let probe = gtk::Label::new(None);
    let ctx = probe.create_pango_context();
    let desc = gtk::pango::FontDescription::from_string(&format!("{family} 12"));
    ctx.load_font(&desc)
        .map(|f| f.has_char('中'))
        .unwrap_or(false)
}

/// 渲一帧 ⇒ 拿到 ARGB32 像素（另存一份 PPM 供人工看）。
///
/// 顺带把**单元格尺寸**带出来（区域要按真实格子切，不能拍脑袋）。
fn render(
    view: &puttyplus::termview::ghostty_view::GhosttyView,
    w: i32,
    h: i32,
) -> (Vec<u8>, usize, usize) {
    let mut surf = gtk::cairo::ImageSurface::create(gtk::cairo::Format::ARgb32, w, h)
        .expect("建内存 surface");
    {
        let cr = gtk::cairo::Context::new(&surf).expect("建 cairo 上下文");
        view.render_to(&cr, w as f64, h as f64);
    }
    surf.flush();
    let stride = surf.stride() as usize;
    let data = surf.data().expect("读 surface 像素");
    let bytes = data.to_vec();

    // 留个 PPM（零依赖），人工也能看
    let ppm = std::env::temp_dir().join("pp_cjk_font_smoke.ppm");
    {
        use std::io::Write as _;
        if let Ok(mut f) = std::fs::File::create(&ppm) {
            let _ = write!(f, "P6\n{w} {h}\n255\n");
            let mut buf = Vec::with_capacity((w * h * 3) as usize);
            for y in 0..h as usize {
                for x in 0..w as usize {
                    let o = y * stride + x * 4;
                    buf.extend_from_slice(&[bytes[o + 2], bytes[o + 1], bytes[o]]);
                }
            }
            let _ = f.write_all(&buf);
        }
    }
    let (cw, _ch) = view.cell_size();
    (bytes, stride, cw.max(1.0) as usize)
}

/// 取一块区域的像素（x0,y0 起 w×h）。
fn region(bytes: &[u8], stride: usize, x0: usize, y0: usize, w: usize, h: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(w * h * 4);
    for y in y0..y0 + h {
        for x in x0..x0 + w {
            let o = y * stride + x * 4;
            out.extend_from_slice(&bytes[o..o + 4]);
        }
    }
    out
}

/// 这块区域里**有没有墨迹**（不是背景色）。
fn has_ink(bytes: &[u8], stride: usize, x0: usize, y0: usize, w: usize, h: usize) -> bool {
    // 背景色取**右下角**采样（那里必然没画东西）
    let bg = {
        let o = (stride * (y0 + h - 1)) + (x0 + w - 1) * 4;
        (bytes[o + 2], bytes[o + 1], bytes[o])
    };
    for y in y0..y0 + h {
        for x in x0..x0 + w {
            let o = y * stride + x * 4;
            let (r, g, b) = (bytes[o + 2], bytes[o + 1], bytes[o]);
            if (r as i32 - bg.0 as i32).abs() > 14
                || (g as i32 - bg.1 as i32).abs() > 14
                || (b as i32 - bg.2 as i32).abs() > 14
            {
                return true;
            }
        }
    }
    false
}

fn main() {
    gtk::init().expect("gtk init");

    // ---- 找两样东西：一个**不含汉字**的等宽字体 + 两个中文字体 ----
    let fams = puttyplus::termview::installed_families();
    let latin = fams
        .iter()
        .find(|f| f.eq_ignore_ascii_case("DejaVu Sans Mono"))
        .or_else(|| {
            fams.iter()
                .find(|f| f.to_lowercase().contains("mono") && !has_cjk(f))
        })
        .cloned();
    let Some(latin) = latin else {
        println!("[skip] 本机没有可用的等宽西文字体");
        return;
    };
    // ⚠️ **优先挑「正经的中文字体」**：有些西文装饰字体也带一个「中」字形
    //   （字体合集里常混着）⇒ 拿它们当样本 看不出真实效果。
    const CJK_HINT: [&str; 10] = [
        "cjk",
        "yahei",
        "simsun",
        "simhei",
        "song",
        "hei",
        "kai",
        "思源",
        "微软雅黑",
        "黑体",
    ];
    let cjk: Vec<String> = fams
        .iter()
        .filter(|f| has_cjk(f))
        .filter(|f| {
            let low = f.to_lowercase();
            CJK_HINT.iter().any(|h| low.contains(h))
        })
        .cloned()
        .collect();
    if cjk.is_empty() {
        println!("[skip] 本机没有中文字体 ⇒ 验不了「汉字用回退字体」");
        return;
    }
    println!("[info] 西文字体：{latin}；中文字体候选：{cjk:?}");

    // ---- 渲染两份：汉字字体 A 与 B ----
    let mut shots: Vec<(Vec<u8>, usize, usize)> = Vec::new();
    for cjk_font in cjk.iter().take(2) {
        let view = puttyplus::termview::ghostty_view::GhosttyView::new();
        view.set_fonts(
            gtk::pango::FontDescription::from_string(&format!("{latin} 12")),
            gtk::pango::FontDescription::from_string(&format!("{cjk_font} 12")),
        );
        let win = gtk::Window::new();
        win.set_default_size(320, 120);
        win.set_child(Some(view.widget()));
        win.present();
        pump(200);
        view.feed(SAMPLE);
        pump(300);
        shots.push(render(&view, 320, 120));
    }

    let (bytes_a, stride_a, cell_w) = &shots[0];
    let (bytes_b, stride_b, _) = &shots[1];
    println!("[info] 单元格宽：{cell_w}px");

    // 区域按**真实格子**切：
    //   · 「A」= 第 0 格 ⇒ x ∈ [0, 1 格)
    //   · 「中文」= 第 1～4 格 ⇒ x ∈ [1 格, 5 格)
    let row_h = 40usize; // 第一行往下的一小段（够覆盖字形）
    let latin_x0 = 0usize;
    let latin_w = *cell_w;
    let cjk_x0 = *cell_w;
    let cjk_w = cell_w * 4;

    // ---- 1. 汉字那几格**有墨迹**（不是空白）----
    assert!(
        has_ink(bytes_a, *stride_a, cjk_x0, 4, cjk_w, row_h),
        "汉字那几格**一点墨迹都没有** ⇒ 汉字没画出来（用户报的就是这个）"
    );
    println!("[ok] 汉字那几格有墨迹");

    // ---- 2. 换汉字字体 ⇒ 汉字那几格的像素**必须不同** ----
    if shots.len() > 1 {
        let cjk_a = region(bytes_a, *stride_a, cjk_x0, 4, cjk_w, row_h);
        let cjk_b = region(bytes_b, *stride_b, cjk_x0, 4, cjk_w, row_h);
        assert_ne!(
            cjk_a, cjk_b,
            "换中文字体后汉字那几格的像素**一模一样** ⇒ 汉字段没在用「汉字字体」那一档"
        );
        println!("[ok] 换中文字体 ⇒ 汉字那几格像素变了（确实用的是汉字字体）");

        // ---- 3. 西文那格**不受影响** ----
        let latin_a = region(bytes_a, *stride_a, latin_x0, 4, latin_w, row_h);
        let latin_b = region(bytes_b, *stride_b, latin_x0, 4, latin_w, row_h);
        assert!(
            has_ink(bytes_a, *stride_a, latin_x0, 4, latin_w, row_h),
            "西文那格**没有墨迹** ⇒ 测的不是西文（区域切错了）"
        );
        assert_eq!(
            latin_a, latin_b,
            "换中文字体把西文那格也带跑了 ⇒ 西文段不该受影响"
        );
        println!("[ok] 西文那格像素完全没变（西文段与汉字段是分开的）");
    } else {
        println!("[warn] 本机只有一款中文字体 ⇒ 跳过第 2/3 条（换字体对比）");
    }

    println!("[ok] 阶段 217 冒烟全过");
}
