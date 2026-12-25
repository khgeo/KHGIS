//! The north arrow.

use std::sync::{Arc, OnceLock};

use super::*;

/// A style's picture, premultiplied, whole and then halved again and again, for arrows drawn
/// small. Decoded once, when first drawn.
fn pictures(style: ArrowStyle) -> &'static [Arc<Pixmap>] {
    static KEPT: [OnceLock<Vec<Arc<Pixmap>>>; ArrowStyle::ALL.len()] = [const { OnceLock::new() }; ArrowStyle::ALL.len()];
    let Some(kept) = KEPT.get(style as usize) else { return &[] };
    kept.get_or_init(|| {
        let Some((w, h, mut px)) = style.pixels() else { return Vec::new() };
        for p in px.as_chunks_mut::<4>().0 {
            let a = u16::from(p[3]);
            for c in &mut p[..3] {
                *c = ((u16::from(*c) * a + 127) / 255) as u8;
            }
        }
        let whole = tiny_skia::IntSize::from_wh(w, h).and_then(|s| Pixmap::from_vec(px, s));
        let mut out: Vec<Arc<Pixmap>> = whole.map(Arc::new).into_iter().collect();
        while let Some(half) = out.last().filter(|p| p.width() > 32 && p.height() > 32).and_then(|p| halved(p)) {
            out.push(Arc::new(half));
        }
        out
    })
}

/// `p` at half its size, each pixel the mean of four.
fn halved(p: &Pixmap) -> Option<Pixmap> {
    let (w, h) = (p.width() / 2, p.height() / 2);
    let mut out = Pixmap::new(w, h)?;
    let (from, row) = (p.data(), p.width() as usize * 4);
    for (i, px) in out.data_mut().as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let at = (i / w as usize) * 2 * row + (i % w as usize) * 8;
        for (c, v) in px.iter_mut().enumerate() {
            let sum: u16 = [0, 4, row, row + 4].iter().map(|o| u16::from(from.get(at + o + c).copied().unwrap_or(0))).sum();
            *v = ((sum + 2) / 4) as u8;
        }
    }
    Some(out)
}

/// The north arrow `style` fitted in `r`, pointing north on a map turned to `bearing` (degrees
/// clockwise from north): turned about the middle of `r`, its N with it.
pub(super) fn north_arrow(pm: &mut Canvas, r: Rect, style: ArrowStyle, bearing: f64) {
    let all = pictures(style);
    let Some(whole) = all.first() else { return };
    let fit = |p: &Pixmap| (r.width() / p.width() as f32).min(r.height() / p.height() as f32);
    // The smallest that is still drawn at half its size or more: none of its pixels are skipped.
    // Kept as vectors (a PDF), the whole picture, to print at its best.
    let img = if pm.is_recording() { whole } else { all.iter().find(|p| fit(p) >= 0.5).or(all.last()).unwrap_or(whole) };
    let s = fit(img);
    if !(s.is_finite() && s > 0.0) {
        return;
    }
    // North lies `bearing` anticlockwise of the page's up.
    let turn = if bearing.is_finite() { -bearing as f32 } else { 0.0 };
    let (mx, my) = (r.x() + r.width() / 2.0, r.y() + r.height() / 2.0);
    let at = Transform::from_translate(-(img.width() as f32) / 2.0, -(img.height() as f32) / 2.0)
        .post_scale(s, s)
        .post_concat(Transform::from_rotate(turn))
        .post_translate(mx, my);
    let look = PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..PixmapPaint::default() };
    pm.draw_pixmap(0, 0, img.as_ref().as_ref(), &look, at, None);
}
