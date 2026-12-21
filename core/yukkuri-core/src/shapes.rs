//! Diagram parts (arrow, bubble, frame, circle, table, bar chart, countdown), per-character text
//! motion and scene blends. Extends `Renderer`.

use crate::model::*;
use crate::render::{ease_out_back, paint, placed, rounded_rect, wrap_text, Placement, Renderer};
use tiny_skia::*;

fn path_fill_stroke(pm: &mut Pixmap, path: &Path, fill: Rgba, stroke: Rgba, w: f32) {
    if fill.3 > 0 {
        pm.fill_path(path, &paint(fill, 1.0), FillRule::Winding, Transform::identity(), None);
    }
    if stroke.3 > 0 && w > 0.0 {
        let st = Stroke { width: w, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
        pm.stroke_path(path, &paint(stroke, 1.0), &st, Transform::identity(), None);
    }
}

/// White or black, whichever reads better on `c`.
fn contrast(c: Rgba) -> Rgba {
    if c.3 < 90 {
        return Rgba::WHITE;
    }
    let y = 0.299 * c.0 as f32 + 0.587 * c.1 as f32 + 0.114 * c.2 as f32;
    if y > 150.0 { Rgba(30, 30, 40, 255) } else { Rgba::WHITE }
}

/// "name=value" / "name:value" / "name,value" lines.
pub fn chart_data(text: &str) -> Vec<(String, f64)> {
    text.replace("\\n", "\n")
        .lines()
        .filter_map(|l| {
            let i = l.rfind(['=', ':', '：', ',', '、'])?;
            let sep = l[i..].chars().next()?.len_utf8();
            let v: f64 = l[i + sep..].trim().trim_end_matches(|c: char| !c.is_ascii_digit()).parse().ok()?;
            v.is_finite().then(|| (l[..i].trim().to_string(), v))
        })
        .take(12)
        .collect()
}

impl Renderer {
    fn fit_text(&self, pm: &mut Pixmap, text: &str, r: Rect, max_size: f32, color: Rgba) {
        let text = crate::kana::display_text(&text.replace("\\n", "\n"));
        if text.trim().is_empty() || self.fonts.main.is_none() {
            return;
        }
        // largest size at which the wrapped text fits
        let mut size = max_size.min(r.height() * 0.8);
        let mut lines;
        loop {
            lines = wrap_text(&text, ((r.width() / size) as usize).max(1));
            let w = lines.iter().map(|l| self.text_width(None, l, size)).fold(0.0, f32::max);
            if (w <= r.width() && lines.len() as f32 * size * 1.25 <= r.height()) || size < 5.0 {
                break;
            }
            size *= 0.9;
        }
        let dark = color.0 as u32 + (color.1 as u32) + color.2 as u32 > 380;
        let outline = if dark { Rgba(0, 0, 0, 150) } else { Rgba(255, 255, 255, 120) };
        self.draw_text_block(pm, &lines, (r.x() + r.width() / 2.0, r.y() + r.height() / 2.0), size, &|_| color, outline, size * 0.05, 1.0, None);
    }

    pub(crate) fn draw_shape(&self, pm: &mut Pixmap, it: &Item, pl: &Placement, t: f64) {
        let ItemKind::Shape { shape, w, h, color, fill, text, .. } = &it.kind else { return };
        let hf = pm.height() as f32;
        let (sw, sh) = ((w * hf * pl.scale).min(6000.0), (h * hf * pl.scale).min(6000.0));
        if sw < 2.0 || sh < 2.0 || pl.alpha <= 0.0 {
            return;
        }
        let pad = (sw.min(sh) * 0.3).max(4.0).ceil();
        let Some(mut layer) = Pixmap::new((sw + pad * 2.0).ceil() as u32, (sh + pad * 2.0).ceil() as u32) else { return };
        let lw = (hf * 0.006 * pl.scale.min(2.0)).clamp(1.0, 40.0);
        let Some(r) = Rect::from_xywh(pad, pad, sw, sh) else { return };
        let since = (t - it.start) as f32;
        let grow = 1.0 - (1.0 - (since / 0.6).clamp(0.0, 1.0)).powi(3);
        let inner = Rect::from_xywh(r.x() + sw * 0.06, r.y() + sh * 0.06, sw * 0.88, sh * 0.88).unwrap_or(r);
        let text_c = contrast(*fill);
        match shape {
            ShapeKind::Arrow => {
                // grows from left to right
                let len = (sw * grow).max(2.0);
                let head = (sh * 0.9).min(len * 0.6);
                let cy = r.y() + sh / 2.0;
                let x1 = r.x() + len;
                let th = sh * 0.2;
                let mut b = PathBuilder::new();
                b.move_to(r.x(), cy - th);
                b.line_to(x1 - head, cy - th);
                b.line_to(x1 - head, cy - sh * 0.5);
                b.line_to(x1, cy);
                b.line_to(x1 - head, cy + sh * 0.5);
                b.line_to(x1 - head, cy + th);
                b.line_to(r.x(), cy + th);
                b.close();
                if let Some(p) = b.finish() {
                    path_fill_stroke(&mut layer, &p, *fill, *color, lw);
                }
            }
            ShapeKind::Bubble => {
                let mut b = PathBuilder::new();
                rounded_rect(&mut b, r, sh * 0.28);
                let mut tail = PathBuilder::new();
                let bx = r.x() + sw * 0.28;
                tail.move_to(bx - sw * 0.05, r.bottom() - lw);
                tail.line_to(bx - sw * 0.08, r.bottom() + pad * 0.85);
                tail.line_to(bx + sw * 0.07, r.bottom() - lw);
                if let (Some(p), Some(q)) = (b.finish(), tail.finish()) {
                    path_fill_stroke(&mut layer, &p, *fill, *color, lw);
                    // the open tail covers the bubble's edge
                    path_fill_stroke(&mut layer, &q, *fill, *color, lw);
                    if let Some(c) = Rect::from_xywh(bx - sw * 0.05 + lw, r.bottom() - lw * 1.6, (sw * 0.12 - lw * 2.0).max(0.5), lw * 1.2) {
                        layer.fill_rect(c, &paint(*fill, 1.0), Transform::identity(), None);
                    }
                }
                self.fit_text(&mut layer, text, inner, hf * 0.08 * pl.scale, text_c);
            }
            ShapeKind::Frame | ShapeKind::Circle => {
                let p = if *shape == ShapeKind::Circle {
                    PathBuilder::from_oval(r)
                } else {
                    let mut b = PathBuilder::new();
                    rounded_rect(&mut b, r, lw * 2.0);
                    b.finish()
                };
                if let Some(p) = p {
                    path_fill_stroke(&mut layer, &p, *fill, *color, lw * 1.4);
                }
                self.fit_text(&mut layer, text, inner, hf * 0.08 * pl.scale, text_c);
            }
            ShapeKind::Table => {
                let src = text.replace("\\n", "\n");
                let rows: Vec<Vec<&str>> = src.lines().filter(|l| !l.trim().is_empty()).take(20).map(|l| l.split('|').map(str::trim).take(10).collect()).collect();
                let cols = rows.iter().map(|r| r.len()).max().unwrap_or(0);
                if cols > 0 {
                    let (cw, ch) = (sw / cols as f32, sh / rows.len() as f32);
                    for (y, row) in rows.iter().enumerate() {
                        for x in 0..cols {
                            let Some(c) = Rect::from_xywh(r.x() + x as f32 * cw, r.y() + y as f32 * ch, cw, ch) else { continue };
                            let bg = if y == 0 { *color } else { *fill };
                            path_fill_stroke(&mut layer, &PathBuilder::from_rect(c), bg, *color, lw * 0.6);
                            if let (Some(s), Some(i)) = (row.get(x), Rect::from_xywh(c.x() + cw * 0.05, c.y() + ch * 0.05, cw * 0.9, ch * 0.9)) {
                                self.fit_text(&mut layer, s, i, ch * 0.5, contrast(bg));
                            }
                        }
                    }
                }
            }
            ShapeKind::BarChart => {
                let data = chart_data(text);
                path_fill_stroke(&mut layer, &{ let mut b = PathBuilder::new(); rounded_rect(&mut b, r, lw * 2.0); b.finish().unwrap_or_else(|| PathBuilder::from_rect(r)) }, *fill, Rgba(0, 0, 0, 0), 0.0);
                let max = data.iter().map(|d| d.1).fold(0.0, f64::max).max(1e-9);
                let n = data.len().max(1) as f32;
                let slot = inner.width() / n;
                let (top, base) = (inner.y() + sh * 0.1, inner.bottom() - sh * 0.12);
                for (i, (name, v)) in data.iter().enumerate() {
                    // bars rise one after another
                    let q = 1.0 - (1.0 - ((since - i as f32 * 0.12) / 0.6).clamp(0.0, 1.0)).powi(3);
                    let bh = (base - top) * (v.max(0.0) / max) as f32 * q;
                    let x = inner.x() + slot * i as f32;
                    if let Some(b) = Rect::from_xywh(x + slot * 0.18, base - bh.max(0.5), slot * 0.64, bh.max(0.5)) {
                        layer.fill_rect(b, &Paint { anti_alias: false, ..paint(*color, 1.0) }, Transform::identity(), None);
                    }
                    if let Some(l) = Rect::from_xywh(x + slot * 0.03, base + sh * 0.01, slot * 0.94, sh * 0.11) {
                        self.fit_text(&mut layer, name, l, sh * 0.08, text_c);
                    }
                    if let Some(l) = Rect::from_xywh(x, (base - bh - sh * 0.1).max(r.y()), slot, sh * 0.1) {
                        let shown = v * q as f64;
                        let s = if v.fract().abs() < 1e-9 { format!("{shown:.0}") } else { format!("{shown:.1}") };
                        self.fit_text(&mut layer, &s, l, sh * 0.08, text_c);
                    }
                }
                let mut b = PathBuilder::new();
                b.move_to(inner.x(), base);
                b.line_to(inner.right(), base);
                if let Some(p) = b.finish() {
                    layer.stroke_path(&p, &paint(text_c, 0.8), &Stroke { width: lw * 0.6, ..Default::default() }, Transform::identity(), None);
                }
            }
            ShapeKind::Countdown => {
                let left = (it.end() - t).max(0.0);
                let q = (left / it.duration.max(0.05)).clamp(0.0, 1.0) as f32;
                let d = sw.min(sh);
                let (cx, cy, rad) = (r.x() + sw / 2.0, r.y() + sh / 2.0, d * 0.44);
                if let Some(c) = PathBuilder::from_circle(cx, cy, rad) {
                    path_fill_stroke(&mut layer, &c, *fill, Rgba(color.0, color.1, color.2, 70), d * 0.07);
                }
                let mut b = PathBuilder::new();
                let steps = ((90.0 * q) as usize).max(1);
                for i in 0..=steps {
                    let a = -std::f32::consts::FRAC_PI_2 - std::f32::consts::TAU * q * i as f32 / steps as f32;
                    let (x, y) = (cx + rad * a.cos(), cy + rad * a.sin());
                    if i == 0 { b.move_to(x, y) } else { b.line_to(x, y) }
                }
                if let Some(p) = b.finish() {
                    layer.stroke_path(&p, &paint(*color, 1.0), &Stroke { width: d * 0.07, line_cap: LineCap::Round, ..Default::default() }, Transform::identity(), None);
                }
                // the digit pops every second
                let n = left.ceil().max(1.0);
                let pop = 1.0 + 0.18 * (1.0 - ((n - left) as f32 / 0.25).min(1.0));
                self.draw_text_block(&mut layer, &[format!("{n:.0}")], (cx, cy), d * 0.42 * pop, &|_| text_c, Rgba(0, 0, 0, 90), d * 0.01, 1.0, None);
            }
        }
        let (lw_, lh_) = (layer.width() as f32, layer.height() as f32);
        let pp = PixmapPaint { opacity: pl.alpha.clamp(0.0, 1.0), quality: FilterQuality::Bilinear, ..Default::default() };
        pm.draw_pixmap(0, 0, layer.as_ref(), &pp, placed(lw_, lh_, lw_, lh_, pl), None);
    }

    /// Text whose characters move individually. `since` = seconds since the text appeared.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_text_anim(&self, pm: &mut Pixmap, lines: &[String], center: (f32, f32), size: f32, fill: &dyn Fn(usize) -> Rgba, outline: Rgba, outline_w: f32, alpha: f32, anim: TextAnim, since: f32, opts: &crate::render::TextOpts) {
        if anim == TextAnim::None {
            return self.draw_text_ex(pm, lines, center, size, fill, outline, outline_w, alpha, None, opts);
        }
        if anim == TextAnim::Glow {
            // soft pulsing halo behind the text
            let k = 0.5 + 0.5 * (since * 3.2).sin();
            let c = fill(0);
            for (m, a) in [(3.4f32, 0.16f32), (2.2, 0.28)] {
                let g = Rgba(c.0, c.1, c.2, 255);
                // quantised so the text cache keeps working
                self.draw_text_ex(pm, lines, center, size, &|_| g, g, (outline_w.max(size * 0.05) * m).round(), alpha * a * (0.4 + 0.6 * k), None, opts);
            }
            return self.draw_text_ex(pm, lines, center, size, fill, outline, outline_w, alpha, None, opts);
        }
        let line_h = size * if opts.line_mul > 0.0 { opts.line_mul } else { 1.25 };
        let mut glyphs = vec![];
        let mut idx = 0usize;
        for (li, l) in lines.iter().enumerate() {
            let w = self.text_width(opts.font.as_deref(), l, size);
            let mut x = center.0 - w / 2.0;
            let y = center.1 - line_h * lines.len() as f32 / 2.0 + line_h * (li as f32 + 0.5);
            for c in l.chars() {
                let s = c.to_string();
                let cw = self.text_width(opts.font.as_deref(), &s, size);
                let (mut dy, mut a, mut sc) = (0.0f32, 1.0f32, 1.0f32);
                match anim {
                    TextAnim::Typewriter => a = if since >= idx as f32 * 0.05 { 1.0 } else { 0.0 },
                    TextAnim::Bounce => {
                        let q = ((since - idx as f32 * 0.035) / 0.3).clamp(0.0, 1.0);
                        sc = ease_out_back(q).max(0.01);
                        a = (q * 3.0).min(1.0);
                    }
                    _ => dy = (since * 5.0 - idx as f32 * 0.55).sin() * size * 0.12,
                }
                if a > 0.0 && !c.is_whitespace() {
                    // few distinct sizes: each is rasterized once
                    glyphs.push((s, x + cw / 2.0, y + dy, (sc * 12.0).round() / 12.0, a, idx));
                }
                x += cw;
                idx += 1;
            }
        }
        // outlines first, so a neighbour's outline never covers a letter
        for pass in 0..2 {
            for (s, x, y, sc, a, i) in &glyphs {
                let c = fill(*i);
                let one = [s.clone()];
                if pass == 0 {
                    self.draw_text_ex(pm, &one, (*x, *y), size * sc, &|_| outline, outline, outline_w, alpha * a, None, &crate::render::TextOpts { font: opts.font.clone(), line_mul: 0.0 });
                } else {
                    self.draw_text_ex(pm, &one, (*x, *y), size * sc, &|_| c, c, 0.0, alpha * a, None, &crate::render::TextOpts { font: opts.font.clone(), line_mul: 0.0 });
                }
            }
        }
    }
}

/// Mix the previous picture into `pm` (the new one) while a scene starts. `q` 0..1.
pub(crate) fn blend(pm: &mut Pixmap, prev: &Pixmap, kind: Anim, q: f32) {
    let (w, h) = (pm.width() as f32, pm.height() as f32);
    let e = q * q * (3.0 - 2.0 * q);
    let pp = PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() };
    match kind {
        Anim::Wipe => {
            // the new picture enters from the left behind a slanted edge
            let edge = -h * 0.3 + (w + h * 0.6) * e;
            let mut b = PathBuilder::new();
            b.move_to(edge + h * 0.15, 0.0);
            b.line_to(w * 3.0, 0.0);
            b.line_to(w * 3.0, h);
            b.line_to(edge - h * 0.15, h);
            b.close();
            clip_draw(pm, prev, b);
        }
        Anim::Circle => {
            let mut b = PathBuilder::new();
            b.push_rect(Rect::from_xywh(0.0, 0.0, w, h).unwrap());
            if let Some(c) = PathBuilder::from_circle(w / 2.0, h / 2.0, ((w * w + h * h).sqrt() / 2.0 * e).max(0.5)) {
                b.push_path(&c);
            }
            clip_draw(pm, prev, b);
        }
        Anim::Zoom => {
            // the old picture flies towards the viewer and dissolves
            let s = 1.0 + e * 1.2;
            let tr = Transform::from_row(s, 0.0, 0.0, s, w / 2.0 * (1.0 - s), h / 2.0 * (1.0 - s));
            pm.draw_pixmap(0, 0, prev.as_ref(), &PixmapPaint { opacity: 1.0 - e, ..pp }, tr, None);
        }
        Anim::Mosaic => {
            // blocks grow on the old picture, then shrink on the new one
            let k = 1.0 - (q * 2.0 - 1.0).abs();
            if q < 0.5 {
                pm.data_mut().copy_from_slice(prev.data());
            }
            let block = (h * 0.12 * k).max(1.0) as usize;
            if block > 1 {
                mosaic(pm, block);
            }
        }
        Anim::Page => {
            // the old page is pulled to the left, narrowing as it turns
            let s = (1.0 - e).max(0.001);
            let tr = Transform::from_row(s, 0.0, 0.0, 1.0, 0.0, 0.0);
            pm.draw_pixmap(0, 0, prev.as_ref(), &pp, tr, None);
            let x = w * s;
            let sw = w * 0.08 * (1.0 - (2.0 * q - 1.0).abs()).max(0.05);
            for (x0, x1, a0, a1) in [(x, x + sw, 0.45f32, 0.0f32), (x - sw, x, 0.0, 0.3)] {
                let c = |a: f32| Color::from_rgba(0.0, 0.0, 0.0, a).unwrap();
                let Some(sh) = LinearGradient::new(Point::from_xy(x0, 0.0), Point::from_xy(x1, 0.0), vec![GradientStop::new(0.0, c(a0)), GradientStop::new(1.0, c(a1))], SpreadMode::Pad, Transform::identity()) else { continue };
                if let Some(r) = Rect::from_ltrb(x0, 0.0, x1, h) {
                    pm.fill_rect(r, &Paint { shader: sh, ..Default::default() }, Transform::identity(), None);
                }
            }
        }
        _ => {}
    }
}

fn clip_draw(pm: &mut Pixmap, prev: &Pixmap, b: PathBuilder) {
    let (Some(p), Some(mut m)) = (b.finish(), Mask::new(pm.width(), pm.height())) else { return };
    m.fill_path(&p, FillRule::EvenOdd, true, Transform::identity());
    pm.draw_pixmap(0, 0, prev.as_ref(), &PixmapPaint::default(), Transform::identity(), Some(&m));
}

fn mosaic(pm: &mut Pixmap, b: usize) {
    let (w, h) = (pm.width() as usize, pm.height() as usize);
    let d = pm.data_mut();
    for y in (0..h).step_by(b) {
        for x in (0..w).step_by(b) {
            let c = ((y + b / 2).min(h - 1) * w + (x + b / 2).min(w - 1)) * 4;
            let px = [d[c], d[c + 1], d[c + 2], d[c + 3]];
            for yy in y..(y + b).min(h) {
                for xx in x..(x + b).min(w) {
                    d[(yy * w + xx) * 4..][..4].copy_from_slice(&px);
                }
            }
        }
    }
}

/// Crop edges to transparent and remove the key colour. Input / output: premultiplied RGBA.
pub(crate) fn cut_out(data: &mut [u8], w: usize, h: usize, ex: &Extra) {
    if let Some(k) = &ex.chroma {
        // compare chroma (Cb/Cr) so shadows on the green screen disappear as well
        let cbcr = |r: f32, g: f32, b: f32| (-0.169 * r - 0.331 * g + 0.5 * b, 0.5 * r - 0.419 * g - 0.081 * b);
        let (kb, kr) = cbcr(k.color.0 as f32, k.color.1 as f32, k.color.2 as f32);
        let near = 10.0 + k.tolerance * 110.0;
        let far = near * 1.35 + 6.0;
        let green = k.color.1 > k.color.0 && k.color.1 > k.color.2;
        let blue = k.color.2 > k.color.0 && k.color.2 > k.color.1;
        for px in data.chunks_exact_mut(4) {
            let a = px[3] as f32;
            if a == 0.0 {
                continue;
            }
            let un = |v: u8| v as f32 * 255.0 / a;
            let (r, g, b) = (un(px[0]), un(px[1]), un(px[2]));
            let (cb, cr) = cbcr(r, g, b);
            let d = ((cb - kb).powi(2) + (cr - kr).powi(2)).sqrt();
            let keep = ((d - near) / (far - near)).clamp(0.0, 1.0);
            // remove the coloured rim that remains on the edges
            let (mut g2, mut b2) = (g, b);
            if green && d < far * 1.6 {
                g2 = g.min(r.max(b));
            } else if blue && d < far * 1.6 {
                b2 = b.min(r.max(g));
            }
            let na = a * keep;
            for (i, v) in [r, g2, b2].into_iter().enumerate() {
                px[i] = (v * na / 255.0).round().min(na.round()) as u8;
            }
            px[3] = na.round() as u8;
        }
    }
    let [l, t, r, b] = ex.crop;
    if l + t + r + b > 0.0 {
        let (x0, x1) = ((l * w as f32) as usize, w - (r * w as f32) as usize);
        let (y0, y1) = ((t * h as f32) as usize, h - (b * h as f32) as usize);
        for y in 0..h {
            let row = &mut data[y * w * 4..(y + 1) * w * 4];
            if y < y0 || y >= y1 {
                row.fill(0);
            } else {
                row[..x0 * 4].fill(0);
                row[x1.max(x0) * 4..].fill(0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::FrameContext;
    use std::collections::HashMap;

    fn shape(k: ShapeKind, text: &str) -> Item {
        Item::new(layers::SHAPE, 0.0, 3.0, ItemKind::Shape { shape: k, x: 0.5, y: 0.4, w: 0.6, h: 0.4, color: Rgba(220, 40, 60, 255), fill: Rgba(255, 255, 255, 230), text: text.into() })
    }
    fn bare() -> Project {
        let mut p = Project::new("t");
        p.characters.clear();
        p.settings.background = Background::Color { color: Rgba(10, 120, 40, 255) };
        p
    }

    #[test]
    fn every_shape_draws_and_can_be_picked() {
        let r = Renderer::new();
        let v = HashMap::new();
        let base = bare();
        let empty = r.render(&FrameContext { project: &base, voices: &v }, 1.5, 320, 180);
        for &k in ShapeKind::ALL {
            let mut p = bare();
            p.items.push(shape(k, "A|B\n1|2\nりんご=3\nみかん=5"));
            let f = r.render(&FrameContext { project: &p, voices: &v }, 1.5, 320, 180);
            let diff = f.pixels().iter().zip(empty.pixels()).filter(|(a, b)| a != b).count();
            assert!(diff > 300, "{k:?} {diff}");
            assert_eq!(r.item_boxes(&p, 1.5, 320, 180).len(), 1);
        }
    }

    #[test]
    fn chart_lines() {
        assert_eq!(chart_data("りんご=3\nみかん: 5.5%\n壊れ\nx：10円"), vec![("りんご".into(), 3.0), ("みかん".into(), 5.5), ("x".into(), 10.0)]);
    }

    #[test]
    fn blends_start_old_and_end_new() {
        let solid = |c: Color| { let mut p = Pixmap::new(160, 90).unwrap(); p.fill(c); p };
        let (old, new) = (solid(Color::from_rgba8(255, 0, 0, 255)), solid(Color::from_rgba8(0, 0, 255, 255)));
        for k in [Anim::Wipe, Anim::Circle, Anim::Zoom, Anim::Mosaic, Anim::Page] {
            let red = |q: f32| { let mut p = new.clone(); blend(&mut p, &old, k, q); p.pixels().iter().filter(|x| x.red() > 128).count() as f32 / (160.0 * 90.0) };
            assert!(red(0.0) > 0.9, "{k:?} {}", red(0.0));
            assert!(red(1.0) < 0.05, "{k:?} {}", red(1.0));
        }
    }

    #[test]
    fn chroma_and_crop() {
        // left half green, right half red
        let (w, h) = (20, 10);
        let mut d: Vec<u8> = (0..w * h).flat_map(|i| if i % w < 10 { [20, 220, 40, 255] } else { [230, 30, 30, 255] }).collect();
        let ex = Extra { chroma: Some(Chroma { color: Rgba(0, 255, 0, 255), tolerance: 0.4 }), crop: [0.0, 0.2, 0.0, 0.0], ..Default::default() };
        cut_out(&mut d, w, h, &ex);
        let a = |x: usize, y: usize| d[(y * w + x) * 4 + 3];
        assert_eq!((a(3, 5), a(15, 5), a(15, 0)), (0, 255, 0));
    }

    #[test]
    fn text_motion_changes_over_time() {
        let r = Renderer::new();
        if r.fonts.main.is_none() {
            return;
        }
        let v = HashMap::new();
        for a in [TextAnim::Typewriter, TextAnim::Bounce, TextAnim::Wave, TextAnim::Glow] {
            let mut p = bare();
            let mut it = Item::new(layers::TELOP, 0.0, 3.0, ItemKind::Telop { text: "うごく文字".into(), style: TelopStyle::default() });
            it.extra.text_anim = a;
            p.items.push(it);
            let c = FrameContext { project: &p, voices: &v };
            assert_ne!(r.render(&c, 0.12, 320, 180).data(), r.render(&c, 1.0, 320, 180).data(), "{a:?}");
        }
    }
}
