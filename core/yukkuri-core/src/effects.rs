//! Screen effects (shake, zoom, focus lines, flash, blur, color grades, vignette) applied to a
//! rendered frame while an `Effect` item is active.

use crate::model::{EffectKind, Item, ItemKind};
use tiny_skia::*;

/// 0..1 envelope: quick fade in/out so effects never pop.
fn envelope(it: &Item, t: f64) -> f32 {
    let d = 0.15f64.min(it.duration / 3.0).max(1e-3);
    let a = ((t - it.start) / d).clamp(0.0, 1.0);
    let b = ((it.end() - t) / d).clamp(0.0, 1.0);
    (a.min(b)) as f32
}

fn noise(seed: u64) -> f32 {
    let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xD1B5_4A32_D192_ED03;
    x ^= x >> 31;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 27;
    (x % 10_000) as f32 / 5_000.0 - 1.0
}

/// Geometric part (shake / zoom): returns (scale, dx, dy) for the whole frame.
pub fn frame_transform(items: &[&Item], t: f64, w: f32, h: f32) -> Option<(f32, f32, f32)> {
    let mut scale = 1.0f32;
    let (mut dx, mut dy) = (0.0f32, 0.0f32);
    let mut any = false;
    for it in items {
        let ItemKind::Effect { effect, strength } = &it.kind else { continue };
        let e = envelope(it, t) * strength;
        match effect {
            EffectKind::Shake => {
                let f = (t * 30.0) as u64;
                dx += noise(f * 2 + 1) * e * h * 0.035;
                dy += noise(f * 2 + 2) * e * h * 0.025;
                any = true;
            }
            EffectKind::Zoom => {
                let q = ((t - it.start) / it.duration.max(0.05)).clamp(0.0, 1.0) as f32;
                let eased = 1.0 - (1.0 - q).powi(3);
                scale *= 1.0 + strength * 0.35 * eased * envelope(it, t).max(if it.end() - t > 0.15 { 1.0 } else { 0.0 });
                any = true;
            }
            _ => {}
        }
    }
    let _ = w;
    any.then_some((scale, dx, dy))
}

/// Apply shake / zoom by redrawing the frame scaled about its centre.
pub fn apply_transform(pm: &mut Pixmap, scale: f32, dx: f32, dy: f32) {
    if (scale - 1.0).abs() < 1e-4 && dx.abs() < 0.3 && dy.abs() < 0.3 {
        return;
    }
    let src = pm.clone();
    let (w, h) = (pm.width() as f32, pm.height() as f32);
    // shaking reveals the edge: zoom a little so the border never shows
    let s = scale * if dx != 0.0 || dy != 0.0 { 1.0 + (dx.abs().max(dy.abs()) * 2.2 / h).min(0.12) } else { 1.0 };
    let tr = Transform::from_row(s, 0.0, 0.0, s, w / 2.0 - w * s / 2.0 + dx, h / 2.0 - h * s / 2.0 + dy);
    pm.fill(Color::BLACK);
    let pp = PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() };
    pm.draw_pixmap(0, 0, src.as_ref(), &pp, tr, None);
}

fn color_matrix(pm: &mut Pixmap, m: [[f32; 3]; 3], amount: f32) {
    if amount <= 0.001 {
        return;
    }
    for px in pm.data_mut().chunks_exact_mut(4) {
        let (r, g, b) = (px[0] as f32, px[1] as f32, px[2] as f32);
        let a = px[3] as f32;
        for (i, row) in m.iter().enumerate() {
            let v = row[0] * r + row[1] * g + row[2] * b;
            let orig = px[i] as f32;
            px[i] = (orig + (v - orig) * amount).clamp(0.0, a) as u8;
        }
    }
}

fn blur(pm: &mut Pixmap, amount: f32) {
    if amount <= 0.01 {
        return;
    }
    let (w, h) = (pm.width(), pm.height());
    let f = 1.0 + amount * 14.0;
    let sw = ((w as f32 / f) as u32).max(2);
    let sh = ((h as f32 / f) as u32).max(2);
    let Some(mut small) = Pixmap::new(sw, sh) else { return };
    let pp = PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() };
    small.draw_pixmap(0, 0, pm.as_ref(), &pp, Transform::from_scale(sw as f32 / w as f32, sh as f32 / h as f32), None);
    // second pass smooths the blockiness of the up-scale
    let Some(mut mid) = Pixmap::new((sw * 2).max(2), (sh * 2).max(2)) else { return };
    mid.draw_pixmap(0, 0, small.as_ref(), &pp, Transform::from_scale(2.0, 2.0), None);
    pm.fill(Color::TRANSPARENT);
    pm.draw_pixmap(0, 0, mid.as_ref(), &PixmapPaint { quality: FilterQuality::Bicubic, ..Default::default() }, Transform::from_scale(w as f32 / mid.width() as f32, h as f32 / mid.height() as f32), None);
}

fn vignette(pm: &mut Pixmap, amount: f32) {
    let (w, h) = (pm.width() as f32, pm.height() as f32);
    let r = (w * w + h * h).sqrt() / 2.0;
    let Some(shader) = RadialGradient::new(
        Point::from_xy(w / 2.0, h / 2.0),
        Point::from_xy(w / 2.0, h / 2.0),
        r,
        vec![
            GradientStop::new(0.0, Color::from_rgba8(0, 0, 0, 0)),
            GradientStop::new(0.55, Color::from_rgba8(0, 0, 0, 0)),
            GradientStop::new(1.0, Color::from_rgba(0.0, 0.0, 0.0, (0.85 * amount).clamp(0.0, 1.0)).unwrap()),
        ],
        SpreadMode::Pad,
        Transform::identity(),
    ) else {
        return;
    };
    let paint = Paint { shader, anti_alias: true, ..Default::default() };
    if let Some(rect) = Rect::from_xywh(0.0, 0.0, w, h) {
        pm.fill_rect(rect, &paint, Transform::identity(), None);
    }
}

fn flash(pm: &mut Pixmap, a: f32) {
    let (w, h) = (pm.width() as f32, pm.height() as f32);
    let mut p = Paint::default();
    p.set_color(Color::from_rgba(1.0, 1.0, 1.0, a.clamp(0.0, 1.0)).unwrap());
    if let Some(r) = Rect::from_xywh(0.0, 0.0, w, h) {
        pm.fill_rect(r, &p, Transform::identity(), None);
    }
}

fn focus_lines(pm: &mut Pixmap, amount: f32, frame: u64) {
    let (w, h) = (pm.width() as f32, pm.height() as f32);
    let (cx, cy) = (w / 2.0, h / 2.0);
    let outer = (w * w + h * h).sqrt() / 2.0 + 4.0;
    let n = 90;
    let mut pb = PathBuilder::new();
    for i in 0..n {
        let seed = frame / 2 * 1000 + i as u64;
        let ang = (i as f32 + noise(seed) * 0.45) / n as f32 * std::f32::consts::TAU;
        let inner = outer * (0.42 + 0.18 * (noise(seed + 77) * 0.5 + 0.5)) * (1.25 - amount * 0.45);
        let width = 0.010 + 0.012 * (noise(seed + 9) * 0.5 + 0.5);
        let (a0, a1) = (ang - width, ang + width);
        pb.move_to(cx + inner * ang.cos(), cy + inner * ang.sin());
        pb.line_to(cx + outer * a0.cos(), cy + outer * a0.sin());
        pb.line_to(cx + outer * a1.cos(), cy + outer * a1.sin());
        pb.close();
    }
    if let Some(path) = pb.finish() {
        let mut p = Paint::default();
        p.set_color(Color::from_rgba(1.0, 1.0, 1.0, (0.55 + amount * 0.4).min(1.0)).unwrap());
        p.anti_alias = true;
        pm.fill_path(&path, &p, FillRule::Winding, Transform::identity(), None);
    }
}

/// Shifted slices and split colours, in short bursts.
fn glitch(pm: &mut Pixmap, a: f32, f: u64) {
    let (w, h) = (pm.width() as usize, pm.height() as usize);
    let src = pm.data().to_vec();
    let d = pm.data_mut();
    let calm = noise(f / 3 + 5) < -0.2;
    let split = ((if calm { 0.004 } else { 0.014 }) * a * w as f32).ceil() as i64;
    let band = (h / 24).max(1);
    for y in 0..h {
        let n = noise(f * 97 + (y / band) as u64);
        let shift = if !calm && n.abs() > 0.72 { (n * a * w as f32 * 0.07) as i64 } else { 0 };
        for x in 0..w {
            let at = |o: i64| (y * w + (x as i64 + o).rem_euclid(w as i64) as usize) * 4;
            let i = (y * w + x) * 4;
            let al = src[at(shift) + 3];
            d[i] = src[at(shift + split)].min(al);
            d[i + 1] = src[at(shift) + 1];
            d[i + 2] = src[at(shift - split) + 2].min(al);
            d[i + 3] = al;
        }
    }
}

fn particles(pm: &mut Pixmap, kind: EffectKind, strength: f32, env: f32, t: f32) {
    let (w, h) = (pm.width() as f32, pm.height() as f32);
    let n = (match kind { EffectKind::Rain => 260.0, EffectKind::Snow => 170.0, EffectKind::Confetti => 150.0, _ => 60.0 } * (0.25 + 0.75 * strength)) as u64;
    let r = |i: u64, k: u64| noise(i * 131 + k * 7919) * 0.5 + 0.5;
    for i in 0..n {
        let depth = 0.45 + 0.55 * r(i, 1);
        let mut p = Paint { anti_alias: true, ..Default::default() };
        match kind {
            EffectKind::Rain => {
                let y = (r(i, 2) + t * (1.5 + depth)).fract() * 1.2 - 0.1;
                let x = (r(i, 3) - y * 0.12).rem_euclid(1.0);
                let mut b = PathBuilder::new();
                b.move_to(x * w, y * h);
                b.line_to(x * w - h * 0.012 * depth, y * h + h * 0.075 * depth);
                p.set_color(Color::from_rgba(0.8, 0.9, 1.0, 0.5 * depth * env).unwrap());
                if let Some(path) = b.finish() {
                    pm.stroke_path(&path, &p, &Stroke { width: (h * 0.0022 * depth).max(0.6), ..Default::default() }, Transform::identity(), None);
                }
            }
            EffectKind::Snow => {
                let y = (r(i, 2) + t * (0.07 + 0.09 * depth)).fract() * 1.1 - 0.05;
                let x = (r(i, 3) + 0.02 * (t * (0.7 + r(i, 4)) + r(i, 5) * 6.0).sin()) * w;
                p.set_color(Color::from_rgba(1.0, 1.0, 1.0, 0.85 * depth * env).unwrap());
                if let Some(c) = PathBuilder::from_circle(x, y * h, h * 0.0075 * depth) {
                    pm.fill_path(&c, &p, FillRule::Winding, Transform::identity(), None);
                }
            }
            EffectKind::Confetti => {
                const C: [(f32, f32, f32); 6] = [(1.0, 0.3, 0.35), (1.0, 0.8, 0.2), (0.3, 0.8, 0.45), (0.3, 0.6, 1.0), (0.8, 0.45, 1.0), (1.0, 0.55, 0.8)];
                let y = (r(i, 2) + t * (0.16 + 0.16 * depth)).fract() * 1.15 - 0.08;
                let x = r(i, 3) * w + (t * 2.0 + r(i, 4) * 6.0).sin() * h * 0.03;
                let c = C[(i % 6) as usize];
                p.set_color(Color::from_rgba(c.0, c.1, c.2, 0.95 * env).unwrap());
                let s = h * 0.016 * depth;
                // tumbling = the height swings through zero
                let flip = (t * (4.0 + 3.0 * r(i, 5)) + r(i, 6) * 6.0).cos().abs().max(0.12);
                if let Some(q) = Rect::from_xywh(-s / 2.0, -s * flip * 0.75, s, s * flip * 1.5) {
                    pm.fill_rect(q, &p, Transform::from_rotate(t * 90.0 * (r(i, 7) - 0.5) + r(i, 8) * 360.0).post_translate(x, y * h), None);
                }
            }
            _ => {
                let cyc = t * (0.5 + 0.5 * r(i, 1)) + r(i, 2);
                let k = cyc as u64;
                let a = (cyc.fract() * std::f32::consts::PI).sin();
                let (x, y) = (r(i + k * 53, 3) * w, r(i + k * 53, 4) * h);
                let s = h * 0.022 * depth * a;
                if s < 0.4 {
                    continue;
                }
                p.set_color(Color::from_rgba(1.0, 0.96, 0.7, a * env).unwrap());
                let mut b = PathBuilder::new();
                b.move_to(x, y - s);
                b.quad_to(x, y, x + s, y);
                b.quad_to(x, y, x, y + s);
                b.quad_to(x, y, x - s, y);
                b.quad_to(x, y, x, y - s);
                b.close();
                if let Some(path) = b.finish() {
                    pm.fill_path(&path, &p, FillRule::Winding, Transform::identity(), None);
                }
            }
        }
    }
}

/// Faded colours, flicker, grain, scratches and a dark rim.
fn old_film(pm: &mut Pixmap, a: f32, f: u64) {
    color_matrix(pm, [[0.44, 0.60, 0.17], [0.36, 0.60, 0.15], [0.27, 0.48, 0.13]], a);
    let flick = 1.0 - a * 0.07 * (noise(f) * 0.5 + 0.5);
    let mut s = f.wrapping_mul(0x9E37_79B9).wrapping_add(12345) as u32 | 1;
    for px in pm.data_mut().chunks_exact_mut(4) {
        s ^= s << 13;
        s ^= s >> 17;
        s ^= s << 5;
        let g = ((s & 31) as f32 - 15.5) * a * 0.9;
        for i in 0..3 {
            px[i] = (px[i] as f32 * flick + g).clamp(0.0, px[3] as f32) as u8;
        }
    }
    let (w, h) = (pm.width() as f32, pm.height() as f32);
    // scratches are about one pixel wide: crisp edges, and tiny-skia's AA rectangles assert on such widths
    let mut p = Paint { anti_alias: false, ..Default::default() };
    p.set_color(Color::from_rgba(0.95, 0.92, 0.8, 0.35 * a).unwrap());
    for i in 0..3u64 {
        if noise(f * 11 + i) > 0.2 {
            let x = (noise(f / 6 * 31 + i * 5) * 0.5 + 0.5) * w;
            if let Some(r) = Rect::from_xywh(x.floor(), 0.0, (w * 0.0008).max(1.0).round(), h) {
                pm.fill_rect(r, &p, Transform::identity(), None);
            }
        }
    }
    vignette(pm, a * 0.7);
}

/// Apply every active effect except the geometric ones (handled by `frame_transform`).
pub fn apply(pm: &mut Pixmap, items: &[&Item], t: f64, fps: f64) {
    for it in items {
        let ItemKind::Effect { effect, strength } = &it.kind else { continue };
        let env = envelope(it, t);
        let a = env * strength;
        match effect {
            EffectKind::Shake | EffectKind::Zoom => {}
            EffectKind::Grayscale => color_matrix(pm, [[0.299, 0.587, 0.114], [0.299, 0.587, 0.114], [0.299, 0.587, 0.114]], a),
            EffectKind::Sepia => color_matrix(pm, [[0.393, 0.769, 0.189], [0.349, 0.686, 0.168], [0.272, 0.534, 0.131]], a),
            EffectKind::Warm => color_matrix(pm, [[1.12, 0.05, 0.0], [0.02, 1.0, 0.0], [0.0, 0.0, 0.82]], a),
            EffectKind::Cool => color_matrix(pm, [[0.85, 0.0, 0.0], [0.0, 0.98, 0.04], [0.0, 0.06, 1.15]], a),
            EffectKind::Blur => blur(pm, a),
            EffectKind::Vignette => vignette(pm, a),
            EffectKind::Flash => {
                // bright at the start, decays over the effect
                let q = ((t - it.start) / it.duration.max(0.05)).clamp(0.0, 1.0) as f32;
                flash(pm, strength * (1.0 - q).powi(2) * ((t - it.start) / 0.03).clamp(0.0, 1.0) as f32);
            }
            EffectKind::Glitch => glitch(pm, a, (t * 14.0) as u64),
            EffectKind::Rain | EffectKind::Snow | EffectKind::Confetti | EffectKind::Sparkle => particles(pm, *effect, *strength, env, (t - it.start) as f32),
            EffectKind::OldFilm => old_film(pm, a, (t * 18.0) as u64),
            EffectKind::FocusLines => focus_lines(pm, a, (t * fps) as u64),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{layers, Item};

    fn fx(e: EffectKind) -> Item {
        Item::new(layers::EFFECT, 0.0, 2.0, ItemKind::Effect { effect: e, strength: 1.0 })
    }

    #[test]
    fn every_effect_changes_the_frame() {
        for e in EffectKind::ALL {
            let mut pm = Pixmap::new(64, 36).unwrap();
            for (i, px) in pm.pixels_mut().iter_mut().enumerate() {
                let v = (i * 7 % 255) as u8;
                *px = PremultipliedColorU8::from_rgba(v, 255 - v, (v / 2).max(10), 255).unwrap();
            }
            let before = pm.clone();
            let it = fx(e);
            let refs = [&it];
            if let Some((s, dx, dy)) = frame_transform(&refs, 1.0, 64.0, 36.0) {
                apply_transform(&mut pm, s, dx, dy);
            }
            apply(&mut pm, &refs, 1.0, 30.0);
            assert_ne!(before.data(), pm.data(), "{e:?} did nothing");
        }
    }

    #[test]
    fn envelope_is_zero_outside_and_full_inside() {
        let it = fx(EffectKind::Flash);
        assert_eq!(envelope(&it, 0.0), 0.0);
        assert_eq!(envelope(&it, 1.0), 1.0);
        assert_eq!(envelope(&it, 2.0), 0.0);
    }
}
