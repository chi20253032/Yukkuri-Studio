//! Frame renderer (CPU, tiny-skia + ab_glyph, multithreaded at export time).

use crate::kana;
use crate::model::*;
use crate::voice::Voiced;
use ab_glyph::{Font, FontVec, PxScale, ScaleFont};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tiny_skia::*;

pub struct Fonts {
    pub main: Option<FontVec>,
}

fn font_candidates() -> Vec<std::path::PathBuf> {
    let mut v: Vec<std::path::PathBuf> = vec![];
    if let Ok(p) = std::env::var("YK_FONT") {
        v.push(p.into());
    }
    for dir in crate::resource_dirs() {
        if let Ok(rd) = std::fs::read_dir(dir.join("fonts")) {
            let mut fs: Vec<_> = rd.flatten().map(|e| e.path()).collect();
            fs.sort();
            v.extend(fs);
        }
    }
    for p in [
        "C:\\Windows\\Fonts\\YuGothB.ttc",
        "C:\\Windows\\Fonts\\meiryob.ttc",
        "C:\\Windows\\Fonts\\meiryo.ttc",
        "C:\\Windows\\Fonts\\msgothic.ttc",
        "/system/fonts/NotoSansCJK-Regular.ttc",
        "/system/fonts/NotoSansJP-Regular.otf",
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Bold.ttc",
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc",
        "/usr/share/fonts/opentype/unifont/unifont_jp.otf",
    ] {
        v.push(p.into());
    }
    v
}

impl Fonts {
    pub fn load() -> Fonts {
        for p in font_candidates() {
            if let Ok(bytes) = std::fs::read(&p) {
                if let Ok(f) = FontVec::try_from_vec_and_index(bytes, 0) {
                    if f.glyph_id('あ').0 != 0 {
                        return Fonts { main: Some(f) };
                    }
                }
            }
        }
        Fonts { main: None }
    }
}

/// Duration of the subtitle exit animation (seconds).
pub const SUBTITLE_EXIT: f64 = 0.18;

/// Characters that must not start a line (kinsoku).
const NO_START: &str = "、。，．・：；？！ー）」』】〉》〕ぁぃぅぇぉっゃゅょゎァィゥェォッャュョヮ…‥～!?),.";
const NO_END: &str = "（「『【〈《〔(";

/// Wrap text into lines with Japanese line-breaking rules.
pub fn wrap_text(text: &str, max: usize) -> Vec<String> {
    let max = max.max(1);
    let mut lines = vec![];
    for para in text.split('\n') {
        let chars: Vec<char> = para.chars().collect();
        if chars.len() <= max {
            lines.push(para.to_string());
            continue;
        }
        // balance line lengths
        let count = chars.len().div_ceil(max);
        let target = chars.len().div_ceil(count);
        let mut start = 0;
        while start < chars.len() {
            let mut end = (start + target).min(chars.len());
            if end < chars.len() {
                // pull forbidden starters back onto this line, push forbidden enders down
                while end < chars.len() && NO_START.contains(chars[end]) && end - start < max + 2 {
                    end += 1;
                }
                while end > start + 1 && NO_END.contains(chars[end - 1]) {
                    end -= 1;
                }
            }
            lines.push(chars[start..end].iter().collect());
            start = end;
        }
    }
    lines
}

pub(crate) fn rounded_rect(pb: &mut PathBuilder, r: Rect, rad: f32) {
    let rad = rad.min(r.width() / 2.0).min(r.height() / 2.0);
    let (x0, y0, x1, y1) = (r.left(), r.top(), r.right(), r.bottom());
    pb.move_to(x0 + rad, y0);
    pb.line_to(x1 - rad, y0);
    pb.quad_to(x1, y0, x1, y0 + rad);
    pb.line_to(x1, y1 - rad);
    pb.quad_to(x1, y1, x1 - rad, y1);
    pb.line_to(x0 + rad, y1);
    pb.quad_to(x0, y1, x0, y1 - rad);
    pb.line_to(x0, y0 + rad);
    pb.quad_to(x0, y0, x0 + rad, y0);
    pb.close();
}

fn color(c: Rgba, alpha: f32) -> Color {
    Color::from_rgba8(c.0, c.1, c.2, ((c.3 as f32) * alpha.clamp(0.0, 1.0)) as u8)
}

/// `Pixmap::fill_rect` asserts on some rectangles that end up about a pixel wide (also after
/// clipping at the edge), so everything but full-canvas rectangles is filled as a path.
pub(crate) trait DrawRect {
    fn draw_rect(&mut self, r: Rect, p: &Paint);
}

impl DrawRect for Pixmap {
    fn draw_rect(&mut self, r: Rect, p: &Paint) {
        let (w, h) = (self.width() as f32, self.height() as f32);
        if r.left() <= 0.0 && r.top() <= 0.0 && r.right() >= w && r.bottom() >= h {
            self.fill_rect(r, p, Transform::identity(), None);
        } else {
            self.fill_path(&PathBuilder::from_rect(r), p, FillRule::Winding, Transform::identity(), None);
        }
    }
}

#[cfg(test)]
#[test]
fn rectangles_of_any_width_can_be_drawn() {
    let mut pm = Pixmap::new(64, 36).unwrap();
    for i in 0..900 {
        let x = -5.0 + i as f32 * 0.083;
        for w in [0.01, 0.4, 0.99, 1.0, 1.3, 1.99, 2.4, 40.0] {
            for y in [-3.0, 0.0, 7.37] {
                pm.draw_rect(Rect::from_xywh(x, y, w, 30.0).unwrap(), &paint(Rgba::WHITE, 0.5));
                pm.draw_rect(Rect::from_xywh(y, x, 30.0, w).unwrap(), &paint(Rgba::WHITE, 0.5));
            }
        }
    }
}

pub(crate) fn paint(c: Rgba, alpha: f32) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(color(c, alpha));
    p.anti_alias = true;
    p
}

pub(crate) fn ease_out_back(x: f32) -> f32 {
    let c1 = 1.70158;
    let c3 = c1 + 1.0;
    1.0 + c3 * (x - 1.0).powi(3) + c1 * (x - 1.0).powi(2)
}

/// Animation state for an item at time t: (alpha, dx, dy, scale) — offsets relative to height.
fn anim_state(it: &Item, t: f64) -> (f32, f32, f32, f32) {
    let d = 0.35;
    let (mut a, mut dx, mut dy, mut s) = (1.0f32, 0.0f32, 0.0f32, 1.0f32);
    let apply = |anim: Anim, p: f32, a: &mut f32, dx: &mut f32, dy: &mut f32, s: &mut f32| {
        let q = p.clamp(0.0, 1.0);
        match anim {
            Anim::None => {}
            Anim::Fade | Anim::Wipe | Anim::Circle | Anim::Mosaic | Anim::Page => *a *= q,
            Anim::Zoom => {
                *s *= 0.4 + 0.6 * (1.0 - (1.0 - q).powi(3));
                *a *= q;
            }
            Anim::Pop => {
                *s *= ease_out_back(q).max(0.0);
                *a *= (q * 3.0).min(1.0);
            }
            Anim::SlideLeft => {
                *dx += (1.0 - q).powi(3) * 0.6;
                *a *= q;
            }
            Anim::SlideRight => {
                *dx -= (1.0 - q).powi(3) * 0.6;
                *a *= q;
            }
            Anim::SlideUp => {
                *dy += (1.0 - q).powi(3) * 0.3;
                *a *= q;
            }
            Anim::Shake => {
                *dx += (1.0 - q) * 0.02 * (q * 60.0).sin();
            }
        }
    };
    let since = (t - it.start) as f32;
    let until = (it.end() - t) as f32;
    if since < d as f32 {
        apply(it.anim_in, since / d as f32, &mut a, &mut dx, &mut dy, &mut s);
    }
    if until < d as f32 {
        apply(it.anim_out, until / d as f32, &mut a, &mut dx, &mut dy, &mut s);
    }
    (a, dx, dy, s)
}

fn hash(a: &str, b: u64) -> u64 {
    let mut h: u64 = 1469598103934665603 ^ b.wrapping_mul(0x9E3779B97F4A7C15);
    for c in a.bytes() {
        h ^= c as u64;
        h = h.wrapping_mul(1099511628211);
    }
    h
}

/// Where a character stands: forward / back, sliding in or out.
struct Stage {
    alpha: f32,
    scale: f32,
    /// horizontal offset in character sizes
    dx: f32,
}

impl Stage {
    fn is_plain(&self) -> bool {
        self.alpha >= 0.999 && (self.scale - 1.0).abs() < 1e-3 && self.dx.abs() < 1e-3
    }
}

fn stage_state(p: &Project, ch: &Character, t: f64) -> Stage {
    let mut st = Stage { alpha: 1.0, scale: 1.0, dx: 0.0 };
    let visible = p.character_visible(&ch.id, t);
    let last = p.items.iter().filter(|i| i.start <= t && matches!(&i.kind, ItemKind::Visibility { character, .. } if *character == ch.id)).max_by(|a, b| a.start.total_cmp(&b.start));
    let since = last.map_or(f64::INFINITY, |i| t - i.start) as f32;
    let changed = last.is_some_and(|i| i.start > 0.0 && p.character_visible(&ch.id, i.start - 1e-4) != visible);
    if p.settings.stage_motion && changed && since < 0.45 {
        let q = since / 0.45;
        let shown = if visible { 1.0 - (1.0 - q).powi(3) } else { 1.0 - q.powi(2) };
        st.alpha = shown.min(1.0);
        st.dx = (1.0 - shown) * match ch.side { Side::Left => -0.8, Side::Right => 0.8, _ => 0.0 };
    } else if !visible {
        st.alpha = 0.0;
        return st;
    }
    if p.settings.speaker_focus {
        // eased presence of this character's / the others' speech around t
        let near = |own: bool| {
            p.items.iter().filter(|i| i.as_line().is_some_and(|l| (l.character == ch.id) == own)).map(|i| {
                let a = ((t - i.start) / 0.2).clamp(0.0, 1.0);
                let b = ((i.end() + 0.3 - t) / 0.3).clamp(0.0, 1.0);
                a.min(b) as f32
            }).fold(0.0, f32::max)
        };
        let (own, other) = (near(true), near(false));
        st.scale = 1.0 + 0.07 * own - 0.06 * other * (1.0 - own);
    }
    st
}

/// Is the character blinking at time t? Natural, deterministic, irregular blinks.
pub fn blinking(id: &str, t: f64) -> bool {
    let period = 3.2;
    let k = (t / period).floor() as u64;
    let offset = (hash(id, k) % 1000) as f64 / 1000.0 * (period - 0.4);
    let local = t - k as f64 * period - offset;
    let double = hash(id, k + 77) % 5 == 0;
    (0.0..0.12).contains(&local) || (double && (0.22..0.32).contains(&local))
}

#[derive(Default)]
struct ImageCache {
    map: HashMap<String, Option<Arc<Pixmap>>>,
}

pub struct Renderer {
    pub fonts: Fonts,
    images: Mutex<ImageCache>,
    pub video: crate::video::VideoCache,
    video_sizes: Mutex<HashMap<String, Option<(u32, u32)>>>,
    extra_fonts: Mutex<HashMap<String, Option<Arc<FontVec>>>>,
    text_cache: Mutex<TextCache>,
    sprites: Mutex<HashMap<u64, Arc<Pixmap>>>,
    backgrounds: Mutex<Option<(String, u32, u32, Arc<Pixmap>)>>,
    parts: Mutex<HashMap<String, Arc<crate::parts::PartsSet>>>,
    cut: Mutex<HashMap<String, Arc<Pixmap>>>,
}

/// Rendering switches (vertical shorts draw subtitles themselves).
#[derive(Debug, Clone, Copy)]
pub struct RenderOpts {
    pub subtitles: bool,
    /// Rendering the "previous picture" of a scene blend (no blend inside a blend).
    pub nested: bool,
}

impl Default for RenderOpts {
    fn default() -> Self {
        RenderOpts { subtitles: true, nested: false }
    }
}

/// On-screen box of a visual item (for direct manipulation in the preview), in output pixels.
#[derive(Debug, Clone, serde::Serialize, PartialEq)]
pub struct ItemBox {
    pub id: String,
    pub kind: String,
    pub cx: f32,
    pub cy: f32,
    pub w: f32,
    pub h: f32,
    pub rotation: f32,
}

/// Placement of a visual item at time t: centre (px), scale multiplier, rotation (deg), opacity.
pub struct Placement {
    pub cx: f32,
    pub cy: f32,
    pub scale: f32,
    pub rotation: f32,
    pub alpha: f32,
}

pub fn placement(it: &Item, t: f64, wf: f32, hf: f32) -> Option<Placement> {
    let (bx, by) = it.base_xy()?;
    let (a, dx, dy, s) = anim_state(it, t);
    let (x, y, ks, rot, op) = match it.transform_at(t) {
        Some(k) => (k.x, k.y, k.scale, k.rotation, k.opacity),
        None => (bx, by, 1.0, 0.0, 1.0),
    };
    Some(Placement { cx: x * wf + dx * hf, cy: y * hf + dy * hf, scale: s * ks, rotation: rot, alpha: a * op })
}

pub(crate) fn placed(iw: f32, ih: f32, pw: f32, phh: f32, pl: &Placement) -> Transform {
    // source pw×phh pixels → iw×ih, centred at (cx, cy), rotated about the centre
    Transform::from_row(iw / pw, 0.0, 0.0, ih / phh, -iw / 2.0, -ih / 2.0).post_rotate(pl.rotation).post_translate(pl.cx, pl.cy)
}

/// Rasterized text (straight RGBA fill + outline coverage), reused across frames.
pub struct TextPatch {
    mw: usize,
    mh: usize,
    fill: Vec<[u8; 4]>,
    outl: Vec<u8>,
}

/// Small LRU keyed by a hash of text + style (bounded by total pixels).
#[derive(Default)]
pub struct TextCache {
    map: HashMap<u64, (Arc<TextPatch>, u64)>,
    tick: u64,
    pixels: usize,
}

impl TextCache {
    const MAX_PIXELS: usize = 24_000_000; // ~120 MB at 5 bytes/px

    fn get(&mut self, k: u64) -> Option<Arc<TextPatch>> {
        self.tick += 1;
        let t = self.tick;
        self.map.get_mut(&k).map(|e| {
            e.1 = t;
            e.0.clone()
        })
    }

    fn put(&mut self, k: u64, p: Arc<TextPatch>) {
        self.tick += 1;
        self.pixels += p.mw * p.mh;
        if let Some(old) = self.map.insert(k, (p, self.tick)) {
            self.pixels -= old.0.mw * old.0.mh;
        }
        while self.pixels > Self::MAX_PIXELS && self.map.len() > 1 {
            let oldest = *self.map.iter().min_by_key(|(_, (_, t))| *t).map(|(k, _)| k).unwrap();
            if let Some((p, _)) = self.map.remove(&oldest) {
                self.pixels -= p.mw * p.mh;
            }
        }
    }
}

/// Extra text options (subtitle styles).
#[derive(Clone, Default)]
pub struct TextOpts {
    pub font: Option<Arc<FontVec>>,
    /// line height multiplier (0 = default 1.25)
    pub line_mul: f32,
}

pub struct FrameContext<'a> {
    pub project: &'a Project,
    pub voices: &'a HashMap<String, Voiced>,
}

impl Renderer {
    pub fn new() -> Renderer {
        Renderer {
            fonts: Fonts::load(),
            images: Mutex::new(ImageCache::default()),
            video: Default::default(),
            video_sizes: Mutex::new(HashMap::new()),
            extra_fonts: Mutex::new(HashMap::new()),
            text_cache: Mutex::new(TextCache::default()),
            sprites: Mutex::new(HashMap::new()),
            backgrounds: Mutex::new(None),
            parts: Mutex::new(HashMap::new()),
            cut: Mutex::new(HashMap::new()),
        }
    }

    /// Image with crop / colour key applied (cached).
    fn cut_image(&self, path: &str, ex: &Extra) -> Option<Arc<Pixmap>> {
        if ex.chroma.is_none() && ex.crop == [0.0; 4] {
            return self.image(path);
        }
        let key = format!("{path}|{:?}|{:?}", ex.chroma, ex.crop);
        if let Some(p) = self.cut.lock().unwrap().get(&key) {
            return Some(p.clone());
        }
        let mut pm = (*self.image(path)?).clone();
        let (w, h) = (pm.width() as usize, pm.height() as usize);
        crate::shapes::cut_out(pm.data_mut(), w, h, ex);
        let pm = Arc::new(pm);
        let mut m = self.cut.lock().unwrap();
        // dragging a slider creates many versions: keep only a few
        if m.len() >= 12 {
            m.clear();
        }
        m.insert(key, pm.clone());
        Some(pm)
    }

    pub fn image(&self, path: &str) -> Option<Arc<Pixmap>> {
        if let Some(v) = self.images.lock().unwrap().map.get(path) {
            return v.clone();
        }
        let loaded = image::open(path).ok().map(|img| {
            let rgba = img.to_rgba8();
            let (w, h) = rgba.dimensions();
            let mut pm = Pixmap::new(w.max(1), h.max(1)).unwrap();
            for (i, px) in rgba.pixels().enumerate() {
                let a = px[3] as u32;
                let d = &mut pm.data_mut()[i * 4..i * 4 + 4];
                d[0] = (px[0] as u32 * a / 255) as u8;
                d[1] = (px[1] as u32 * a / 255) as u8;
                d[2] = (px[2] as u32 * a / 255) as u8;
                d[3] = a as u8;
            }
            Arc::new(pm)
        });
        self.images.lock().unwrap().map.insert(path.to_string(), loaded.clone());
        loaded
    }

    pub fn clear_cache(&self) {
        self.images.lock().unwrap().map.clear();
        self.sprites.lock().unwrap().clear();
        *self.backgrounds.lock().unwrap() = None;
        self.parts.lock().unwrap().clear();
        self.video.clear();
        self.video_sizes.lock().unwrap().clear();
    }

    /// Load (and cache) a font file; None when it cannot be read.
    pub fn font_file(&self, path: &str) -> Option<Arc<FontVec>> {
        let mut m = self.extra_fonts.lock().unwrap();
        m.entry(path.to_string())
            .or_insert_with(|| std::fs::read(path).ok().and_then(|b| FontVec::try_from_vec_and_index(b, 0).ok()).map(Arc::new))
            .clone()
    }

    fn video_size(&self, path: &str) -> Option<(u32, u32)> {
        let mut m = self.video_sizes.lock().unwrap();
        *m.entry(path.to_string()).or_insert_with(|| crate::video::probe_size(path))
    }

    /// Width of a single line of text.
    pub fn text_width(&self, font: Option<&FontVec>, text: &str, size: f32) -> f32 {
        let Some(font) = font.or(self.fonts.main.as_ref()) else { return 0.0 };
        let sf = font.as_scaled(PxScale::from(size));
        text.chars().map(|c| sf.h_advance(font.glyph_id(c))).sum()
    }

    /// Render a frame at time `t` with output size w×h.
    pub fn render(&self, ctx: &FrameContext, t: f64, w: u32, h: u32) -> Pixmap {
        self.render_opts(ctx, t, w, h, RenderOpts::default())
    }

    /// Size of a visual item before its scale animation (output pixels).
    fn natural_size(&self, it: &Item, hf: f32) -> Option<(f32, f32)> {
        match &it.kind {
            ItemKind::Image { path, scale, .. } => {
                let img = self.image(path)?;
                let ih = scale * hf;
                Some((ih * img.width() as f32 / img.height() as f32, ih))
            }
            ItemKind::Video { path, scale, .. } => {
                let ih = (scale * hf).max(2.0);
                let (vw, vh) = self.video_size(path).unwrap_or((16, 9));
                Some(((ih * vw as f32 / vh.max(1) as f32).max(2.0), ih))
            }
            ItemKind::Telop { text, style } => {
                let size = style.size * hf;
                let lines = wrap_text(&kana::display_text(text), 20);
                let w = lines.iter().map(|l| self.text_width(None, l, size)).fold(0.0, f32::max);
                Some((w.max(size) + size * 0.2, size * 1.25 * lines.len().max(1) as f32))
            }
            ItemKind::Shape { w, h, .. } => Some((w * hf, h * hf)),
            _ => None,
        }
    }

    /// Boxes of the visual items visible at t (topmost last), for hit-testing in the preview.
    pub fn item_boxes(&self, project: &Project, t: f64, w: u32, h: u32) -> Vec<ItemBox> {
        let (wf, hf) = (w as f32, h as f32);
        let mut v: Vec<&Item> = project.items.iter().filter(|i| i.active(t) && i.base_xy().is_some() && !project.hidden(i.layer) && !project.locked(i.layer)).collect();
        // shapes are drawn above images and videos, telops above everything
        v.sort_by_key(|i| (match i.kind { ItemKind::Telop { .. } => 2, ItemKind::Shape { .. } => 1, _ => 0 }, i.layer));
        v.into_iter()
            .filter_map(|it| {
                let pl = placement(it, t, wf, hf)?;
                let (nw, nh) = self.natural_size(it, hf)?;
                let kind = match it.kind {
                    ItemKind::Image { .. } => "image",
                    ItemKind::Video { .. } => "video",
                    ItemKind::Shape { .. } => "shape",
                    _ => "telop",
                };
                Some(ItemBox { id: it.id.clone(), kind: kind.into(), cx: pl.cx, cy: pl.cy, w: nw * pl.scale, h: nh * pl.scale, rotation: pl.rotation })
            })
            .collect()
    }

    pub fn render_opts(&self, ctx: &FrameContext, t: f64, w: u32, h: u32, opts: RenderOpts) -> Pixmap {
        let mut pm = Pixmap::new(w.max(2), h.max(2)).unwrap();
        let p = ctx.project;
        let hf = h as f32;
        let wf = w as f32;

        // background
        let bg = p
            .items
            .iter()
            .filter(|i| i.active(t) && !p.hidden(i.layer))
            .filter_map(|i| if let ItemKind::Background { background: b } = &i.kind { Some(b.clone()) } else { None })
            .last()
            .unwrap_or_else(|| p.settings.background.clone());
        self.draw_background_cached(&mut pm, &bg);

        // images (in layer order)
        // (a hidden dialogue lane only hides its subtitles: the character keeps talking)
        let mut active: Vec<&Item> = p.items.iter().filter(|i| i.active(t) && (i.as_line().is_some() || !p.hidden(i.layer))).collect();
        active.sort_by_key(|i| i.layer);
        for it in &active {
            if let ItemKind::Video { path, scale, trim, speed, .. } = &it.kind {
                let Some(pl) = placement(it, t, wf, hf) else { continue };
                let a = pl.alpha;
                let ih = (scale * pl.scale * hf).max(2.0);
                let (vw, vh) = self.video_size(path).unwrap_or((16, 9));
                let iw = (ih * vw as f32 / vh.max(1) as f32).max(2.0);
                let (cx, cy) = (pl.cx, pl.cy);
                // decode at the drawn size (even, capped) to keep it light
                let dw = ((iw as u32).min(7680) & !1).max(2);
                let dh = ((ih as u32).min(4320) & !1).max(2);
                match self.video.frame(path, *trim, *speed, t - it.start, ctx.project.settings.fps as f64, dw, dh) {
                    Some(fr) => {
                        if let Some(mut vp) = Pixmap::new(fr.w, fr.h) {
                            vp.data_mut().copy_from_slice(&fr.rgba);
                            crate::shapes::cut_out(vp.data_mut(), fr.w as usize, fr.h as usize, &it.extra);
                            let tr = placed(iw, ih, fr.w as f32, fr.h as f32, &pl);
                            let pp = PixmapPaint { opacity: a, quality: FilterQuality::Bilinear, ..Default::default() };
                            pm.draw_pixmap(0, 0, vp.as_ref(), &pp, tr, None);
                        }
                    }
                    None => {
                        // no decoder (e.g. Android without FFmpeg): placeholder
                        if let Some(r) = Rect::from_xywh(cx - iw / 2.0, cy - ih / 2.0, iw, ih) {
                            pm.draw_rect(r, &paint(Rgba(30, 30, 40, 220), a));
                            self.draw_text_block(&mut pm, &["▶ 動画".to_string()], (cx, cy), ih * 0.15, &|_| Rgba::WHITE, Rgba::BLACK, 0.0, a, None);
                        }
                    }
                }
            }
            if let ItemKind::Image { path, scale, .. } = &it.kind {
                if let (Some(img), Some(pl)) = (self.cut_image(path, &it.extra), placement(it, t, wf, hf)) {
                    let ih = scale * pl.scale * hf;
                    let iw = ih * img.width() as f32 / img.height() as f32;
                    let tr = placed(iw, ih, img.width() as f32, img.height() as f32, &pl);
                    let pp = PixmapPaint { opacity: pl.alpha, quality: FilterQuality::Bicubic, ..Default::default() };
                    pm.draw_pixmap(0, 0, img.as_ref().as_ref(), &pp, tr, None);
                }
            }
        }

        // characters
        let speaking = active.iter().find(|i| i.as_line().is_some()).copied();
        for ch in &p.characters {
            let stage = stage_state(p, ch, t);
            if stage.alpha <= 0.0 {
                continue;
            }
            // current expression = last line of this character that has started
            let last = p
                .lines()
                .into_iter()
                .filter(|i| i.start <= t && i.as_line().is_some_and(|l| l.character == ch.id))
                .last();
            let expr = last.and_then(|i| i.as_line()).map(|l| l.expression).unwrap_or_default();
            let (mouth, open) = match speaking {
                Some(it) if it.as_line().is_some_and(|l| l.character == ch.id) => {
                    ctx.voices.get(&it.id).map(|v| v.mouth(t - it.start)).unwrap_or(('n', 0.0))
                }
                _ => ('n', 0.0),
            };
            let is_speaking = speaking.is_some_and(|it| it.as_line().is_some_and(|l| l.character == ch.id));
            let blink = blinking(&ch.id, t);
            if stage.is_plain() && !ch.flip {
                self.draw_character(&mut pm, ch, expr, mouth, open, blink, is_speaking, t);
            } else if let Some(mut layer) = Pixmap::new(w.max(2), h.max(2)) {
                self.draw_character(&mut layer, ch, expr, mouth, open, blink, is_speaking, t);
                let (cx, bottom, size) = self.char_anchor(&layer, ch);
                let sx = if ch.flip { -stage.scale } else { stage.scale };
                let tr = Transform::from_row(sx, 0.0, 0.0, stage.scale, cx - cx * sx + stage.dx * size, bottom - bottom * stage.scale);
                pm.draw_pixmap(0, 0, layer.as_ref(), &PixmapPaint { opacity: stage.alpha, quality: FilterQuality::Bilinear, ..Default::default() }, tr, None);
            }
        }

        // diagram parts
        for it in active.iter().filter(|i| matches!(i.kind, ItemKind::Shape { .. })) {
            if let Some(pl) = placement(it, t, wf, hf) {
                self.draw_shape(&mut pm, it, &pl, t);
            }
        }

        // telops
        for it in &active {
            if let ItemKind::Telop { text, style } = &it.kind {
                let Some(pl) = placement(it, t, wf, hf) else { continue };
                let size = style.size * hf * pl.scale;
                if size < 0.5 {
                    continue;
                }
                let lines = wrap_text(&kana::display_text(text), 20);
                let (anim, since) = (it.extra.text_anim, (t - it.start) as f32);
                if pl.rotation.abs() < 0.05 {
                    self.draw_text_anim(&mut pm, &lines, (pl.cx, pl.cy), size, &|_| style.color, style.outline, size * 0.1, pl.alpha, anim, since, &TextOpts::default());
                } else if let Some(mut layer) = Pixmap::new(w.max(2), h.max(2)) {
                    // rotated: draw on a layer at the centre, then place it rotated
                    self.draw_text_anim(&mut layer, &lines, (wf / 2.0, hf / 2.0), size, &|_| style.color, style.outline, size * 0.1, pl.alpha, anim, since, &TextOpts::default());
                    let tr = Transform::from_translate(-wf / 2.0, -hf / 2.0).post_rotate(pl.rotation).post_translate(pl.cx, pl.cy);
                    pm.draw_pixmap(0, 0, layer.as_ref(), &PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() }, tr, None);
                }
            }
        }

        // screen effects (under the subtitle so it stays readable)
        let fx: Vec<&Item> = active.iter().copied().filter(|i| matches!(i.kind, ItemKind::Effect { .. })).collect();
        if !fx.is_empty() {
            if let Some((sc, dx, dy)) = crate::effects::frame_transform(&fx, t, wf, hf) {
                crate::effects::apply_transform(&mut pm, sc, dx, dy);
            }
            crate::effects::apply(&mut pm, &fx, t, p.settings.fps as f64);
        }

        if opts.subtitles {
            self.draw_subtitles(&mut pm, ctx, t);
        }

        // scene transitions + titles
        for it in &active {
            if let ItemKind::Scene { title, transition } = &it.kind {
                let since = (t - it.start) as f32;
                let d = 0.6f32;
                if since < d {
                    let q = since / d;
                    match transition {
                        k if k.is_blend() => {
                            if !opts.nested {
                                let prev = if it.start > 1e-3 {
                                    self.render_opts(ctx, it.start - 1e-3, w, h, RenderOpts { nested: true, ..opts })
                                } else {
                                    let mut b = Pixmap::new(w.max(2), h.max(2)).unwrap();
                                    b.fill(Color::BLACK);
                                    b
                                };
                                crate::shapes::blend(&mut pm, &prev, *k, q);
                            }
                        }
                        Anim::Fade | Anim::None => {
                            if *transition == Anim::Fade {
                                let rect = Rect::from_xywh(0.0, 0.0, wf, hf).unwrap();
                                pm.draw_rect(rect, &paint(Rgba::BLACK, 1.0 - q));
                            }
                        }
                        Anim::SlideLeft | Anim::SlideRight | Anim::SlideUp => {
                            let e = 1.0 - (1.0 - q).powi(3);
                            let rect = match transition {
                                Anim::SlideLeft => Rect::from_xywh(wf * e, 0.0, wf, hf),
                                Anim::SlideRight => Rect::from_xywh(-wf * e, 0.0, wf, hf),
                                _ => Rect::from_xywh(0.0, -hf * e, wf, hf),
                            };
                            if let Some(r) = rect {
                                pm.draw_rect(r, &paint(Rgba(25, 25, 35, 255), 1.0));
                            }
                        }
                        _ => {
                            let rect = Rect::from_xywh(0.0, 0.0, wf, hf).unwrap();
                            pm.draw_rect(rect, &paint(Rgba::WHITE, (1.0 - q) * 0.8));
                        }
                    }
                }
                let show = 2.2f32;
                if since < show && !title.is_empty() {
                    let a = if since < 0.3 { since / 0.3 } else if since > show - 0.4 { (show - since) / 0.4 } else { 1.0 };
                    // compact chapter badge in the top-left corner (never covers telops)
                    let size = hf * 0.042;
                    let slide = (1.0 - ease_out_back((since / 0.4).min(1.0)).min(1.0)) * hf * 0.3;
                    let bw = size * (title.chars().count() as f32 + 1.6);
                    let (bx, by) = (hf * 0.03 - slide, hf * 0.03);
                    if let Some(b) = Rect::from_xywh(bx, by, bw, size * 1.6) {
                        let mut pb = PathBuilder::new();
                        rounded_rect(&mut pb, b, size * 0.8);
                        if let Some(path) = pb.finish() {
                            pm.fill_path(&path, &paint(Rgba(230, 60, 80, 235), a), FillRule::Winding, Transform::identity(), None);
                        }
                    }
                    self.draw_text_block(&mut pm, &[title.clone()], (bx + bw / 2.0, by + size * 0.8), size, &|_| Rgba::WHITE, Rgba(120, 20, 40, 255), size * 0.06, a, None);
                }
            }
        }
        pm
    }

    /// Subtitle of the line being spoken (with exit animation after it ends).
    pub fn draw_subtitles(&self, pm: &mut Pixmap, ctx: &FrameContext, t: f64) {
        let p = ctx.project;
        let speaking = p.items.iter().filter(|i| i.active(t) && !p.hidden(i.layer)).find(|i| i.as_line().is_some());
        if let Some(it) = speaking {
            if let Some(line) = it.as_line() {
                self.draw_subtitle(pm, ctx, it, line, t, 0.0);
            }
        } else if let Some(it) = p
            .items
            .iter()
            .filter(|i| i.as_line().is_some() && !p.hidden(i.layer) && i.end() <= t && t < i.end() + SUBTITLE_EXIT)
            .max_by(|a, b| a.end().total_cmp(&b.end()))
        {
            let exit = ((t - it.end()) / SUBTITLE_EXIT) as f32;
            self.draw_subtitle(pm, ctx, it, it.as_line().unwrap(), t, exit);
        }
    }

    /// Vertical (shorts) frame w×h: the landscape picture in the middle over a blurred fill,
    /// with the subtitle moved below the picture.
    pub fn render_vertical(&self, ctx: &FrameContext, t: f64, w: u32, h: u32) -> Pixmap {
        let p = ctx.project;
        let (pw, ph) = (p.settings.width.max(1) as f32, p.settings.height.max(1) as f32);
        let iw = w;
        let ih = (((w as f32) * ph / pw) as u32).max(2) & !1;
        let inner = self.render_opts(ctx, t, iw, ih, RenderOpts { subtitles: false, nested: false });
        let mut out = Pixmap::new(w.max(2), h.max(2)).unwrap();
        out.fill(Color::BLACK);
        // background: the same picture, scaled to cover, blurred and darkened
        let cover = (h as f32 / ih as f32).max(w as f32 / iw as f32);
        let small_w = ((iw as f32 / 12.0) as u32).max(2);
        let small_h = ((ih as f32 / 12.0) as u32).max(2);
        if let Some(mut small) = Pixmap::new(small_w, small_h) {
            let pp = PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() };
            small.draw_pixmap(0, 0, inner.as_ref(), &pp, Transform::from_scale(small_w as f32 / iw as f32, small_h as f32 / ih as f32), None);
            let sx = iw as f32 * cover / small_w as f32;
            let sy = ih as f32 * cover / small_h as f32;
            let tx = (w as f32 - iw as f32 * cover) / 2.0;
            let ty = (h as f32 - ih as f32 * cover) / 2.0;
            out.draw_pixmap(0, 0, small.as_ref(), &PixmapPaint { quality: FilterQuality::Bicubic, ..Default::default() }, Transform::from_row(sx, 0.0, 0.0, sy, tx, ty), None);
            if let Some(r) = Rect::from_xywh(0.0, 0.0, w as f32, h as f32) {
                out.draw_rect(r, &paint(Rgba::BLACK, 0.45));
            }
        }
        let top = ((h as f32 - ih as f32) / 2.0 - h as f32 * 0.07).max(0.0);
        out.draw_pixmap(0, top as i32, inner.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
        // subtitle on a landscape-sized layer, placed under the picture
        if let Some(mut layer) = Pixmap::new(iw.max(2), ih.max(2)) {
            self.draw_subtitles(&mut layer, ctx, t);
            let below = top + ih as f32 + h as f32 * 0.03;
            let y = (below - ih as f32 * 0.55).min(h as f32 - ih as f32);
            out.draw_pixmap(0, y as i32, layer.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
        }
        out
    }

    /// YouTube-style thumbnail: darkened frame, characters drawn big, huge outlined title.
    pub fn render_thumbnail(&self, ctx: &FrameContext, spec: &ThumbSpec, w: u32, h: u32) -> Pixmap {
        let p = ctx.project;
        let (wf, hf) = (w as f32, h as f32);
        // backdrop without characters / subtitles
        let mut bare = p.clone();
        for c in bare.characters.iter_mut() {
            c.side = Side::Hidden;
        }
        bare.items.retain(|i| !matches!(i.kind, ItemKind::Visibility { .. }));
        let bctx = FrameContext { project: &bare, voices: ctx.voices };
        let mut pm = self.render_opts(&bctx, spec.t.max(0.0), w, h, RenderOpts { subtitles: false, nested: false });
        if let Some(r) = Rect::from_xywh(0.0, 0.0, wf, hf) {
            pm.draw_rect(r, &paint(Rgba::BLACK, spec.darken.clamp(0.0, 0.9)));
        }
        // characters, large, on the side opposite the title
        let chars: Vec<&Character> = spec.characters.iter().filter_map(|id| p.character(id)).collect();
        let n = chars.len().max(1) as f32;
        for (i, ch) in chars.iter().enumerate() {
            let mut c = (*ch).clone();
            c.scale = 0.95;
            let slot = (i as f32 + 0.5) / n;
            let x = match spec.layout.as_str() {
                "right" => wf * (0.05 + 0.4 * slot),
                "center" => wf * (0.1 + 0.8 * slot),
                _ => wf * (0.55 + 0.4 * slot),
            };
            c.side = Side::Center;
            let size = c.scale * hf;
            let mut layer = Pixmap::new(w.max(2), h.max(2)).unwrap();
            self.draw_character(&mut layer, &c, spec.expression, 'a', if spec.expression == Expression::Surprised { 0.6 } else { 0.0 }, false, false, 0.0);
            let tr = Transform::from_translate(x - wf / 2.0, hf * 0.08 + size * 0.0);
            pm.draw_pixmap(0, 0, layer.as_ref(), &PixmapPaint { quality: FilterQuality::Bicubic, ..Default::default() }, tr, None);
        }
        // title
        if !spec.title.trim().is_empty() {
            let lines: Vec<String> = spec.title.split('\n').flat_map(|l| wrap_text(l, 8)).take(4).collect();
            let longest = lines.iter().map(|l| l.chars().count()).max().unwrap_or(1).max(1) as f32;
            let area_w = if spec.layout == "center" { wf * 0.9 } else { wf * 0.56 };
            let size = (area_w / longest).min(hf * 0.8 / lines.len() as f32 / 1.15).min(hf * 0.22);
            let cx = match spec.layout.as_str() {
                "right" => wf * 0.70,
                "center" => wf * 0.5,
                _ => wf * 0.30,
            };
            let cy = if spec.sub.is_empty() { hf * 0.46 } else { hf * 0.40 };
            let mut layer = Pixmap::new(w.max(2), h.max(2)).unwrap();
            // thick white rim outside the dark outline, classic thumbnail look
            self.draw_text_block(&mut layer, &lines, (wf / 2.0, hf / 2.0), size, &|_| Rgba::WHITE, Rgba::WHITE, size * 0.22, 1.0, None);
            self.draw_text_block(&mut layer, &lines, (wf / 2.0, hf / 2.0), size, &|_| spec.title_color, spec.outline, size * 0.12, 1.0, None);
            let tr = Transform::from_translate(-wf / 2.0, -hf / 2.0).post_rotate(spec.tilt.clamp(-30.0, 30.0)).post_translate(cx, cy);
            pm.draw_pixmap(0, 0, layer.as_ref(), &PixmapPaint { quality: FilterQuality::Bicubic, ..Default::default() }, tr, None);
        }
        if !spec.sub.trim().is_empty() {
            let size = hf * 0.075;
            let bh = size * 1.7;
            if let Some(r) = Rect::from_xywh(0.0, hf - bh - hf * 0.04, wf, bh) {
                pm.draw_rect(r, &paint(spec.sub_band, spec.sub_band.3 as f32 / 255.0));
            }
            self.draw_text_block(&mut pm, &[spec.sub.clone()], (wf / 2.0, hf - bh / 2.0 - hf * 0.04), size, &|_| Rgba::WHITE, Rgba::BLACK, size * 0.08, 1.0, None);
        }
        pm
    }

    /// Backgrounds are identical across frames: render once per (background, size) and copy.
    fn draw_background_cached(&self, pm: &mut Pixmap, bg: &Background) {
        let key = serde_json::to_string(bg).unwrap_or_default();
        let (w, h) = (pm.width(), pm.height());
        {
            let g = self.backgrounds.lock().unwrap();
            if let Some((k, bw, bh, img)) = g.as_ref() {
                if *k == key && *bw == w && *bh == h {
                    pm.data_mut().copy_from_slice(img.data());
                    return;
                }
            }
        }
        self.draw_background(pm, bg);
        *self.backgrounds.lock().unwrap() = Some((key, w, h, Arc::new(pm.clone())));
    }

    fn draw_background(&self, pm: &mut Pixmap, bg: &Background) {
        let (w, h) = (pm.width() as f32, pm.height() as f32);
        let rect = Rect::from_xywh(0.0, 0.0, w, h).unwrap();
        match bg {
            Background::Color { color: c } => pm.fill(color(*c, 1.0)),
            Background::Gradient { top, bottom } => {
                let mut p = Paint::default();
                p.shader = LinearGradient::new(
                    Point::from_xy(0.0, 0.0),
                    Point::from_xy(0.0, h),
                    vec![GradientStop::new(0.0, color(*top, 1.0)), GradientStop::new(1.0, color(*bottom, 1.0))],
                    SpreadMode::Pad,
                    Transform::identity(),
                )
                .unwrap_or(Shader::SolidColor(color(*top, 1.0)));
                pm.draw_rect(rect, &p);
                // subtle vignette
                let mut v = Paint::default();
                v.shader = RadialGradient::new(
                    Point::from_xy(w / 2.0, h / 2.0),
                    Point::from_xy(w / 2.0, h / 2.0),
                    w.max(h) * 0.75,
                    vec![GradientStop::new(0.6, Color::from_rgba8(0, 0, 0, 0)), GradientStop::new(1.0, Color::from_rgba8(0, 0, 0, 90))],
                    SpreadMode::Pad,
                    Transform::identity(),
                )
                .unwrap_or(Shader::SolidColor(Color::TRANSPARENT));
                pm.draw_rect(rect, &v);
            }
            Background::Image { path } => {
                pm.fill(Color::BLACK);
                if let Some(img) = self.image(path) {
                    // cover
                    let s = (w / img.width() as f32).max(h / img.height() as f32);
                    let tx = (w - img.width() as f32 * s) / 2.0;
                    let ty = (h - img.height() as f32 * s) / 2.0;
                    let pp = PixmapPaint { quality: FilterQuality::Bicubic, ..Default::default() };
                    pm.draw_pixmap(0, 0, img.as_ref().as_ref(), &pp, Transform::from_row(s, 0.0, 0.0, s, tx, ty), None);
                }
            }
        }
    }

    fn char_anchor(&self, pm: &Pixmap, ch: &Character) -> (f32, f32, f32) {
        let (w, h) = (pm.width() as f32, pm.height() as f32);
        let size = ch.scale * h;
        let x = match ch.side {
            Side::Left => size * 0.62,
            Side::Right => w - size * 0.62,
            _ => w / 2.0,
        };
        (x, h - size * 0.02, size)
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_character(&self, pm: &mut Pixmap, ch: &Character, expr: Expression, mouth: char, open: f32, blink: bool, speaking: bool, t: f64) {
        let (cx, bottom, size) = self.char_anchor(pm, ch);
        let breathe = 1.0 + 0.008 * ((t * 2.1 + hash(&ch.id, 0) as f64 % 6.0).sin() as f32);
        let bounce = if speaking { -open * size * 0.015 } else { 0.0 };
        match &ch.appearance {
            Appearance::Images { dir } => self.draw_image_character(pm, dir, expr, mouth, open, blink, cx, bottom + bounce, size * breathe, ch.side == Side::Left),
            Appearance::Parts { dir } => {
                let set = {
                    let mut m = self.parts.lock().unwrap();
                    m.entry(dir.clone()).or_insert_with(|| Arc::new(crate::parts::load(dir))).clone()
                };
                let pp = PixmapPaint { quality: FilterQuality::Bicubic, ..Default::default() };
                for (i, f) in set.frame(expr, blink, open).iter().enumerate() {
                    let Some(img) = self.image(&f.to_string_lossy()) else { continue };
                    let sz = size * breathe;
                    let scale = sz / img.height() as f32;
                    // YMM4 parts face right/left as drawn; mirror the left-side character like image sets
                    let flip = ch.side == Side::Left;
                    let sx = if flip { -scale } else { scale };
                    let tx = if flip { cx + img.width() as f32 * scale / 2.0 } else { cx - img.width() as f32 * scale / 2.0 };
                    let tr = Transform::from_row(sx, 0.0, 0.0, scale, tx, bottom + bounce - sz);
                    let _ = i;
                    pm.draw_pixmap(0, 0, img.as_ref().as_ref(), &pp, tr, None);
                }
            }
            Appearance::Builtin { hair, accent, skin, body, hairstyle, hat, clothes, eyes, accessory } => {
                // render the pose once into a sprite (cached), then place it with the breathing/bounce transform
                let oq = (open * 8.0).round() / 8.0;
                let key = {
                    use std::hash::{Hash, Hasher};
                    let mut hs = std::collections::hash_map::DefaultHasher::new();
                    (hair.0, hair.1, hair.2, accent.0, accent.1, accent.2, skin.0, skin.1, skin.2).hash(&mut hs);
                    (body, hairstyle, hat, eyes, accessory).hash(&mut hs);
                    clothes.map(|c| (c.0, c.1, c.2)).hash(&mut hs);
                    (expr.name(), mouth, (oq * 8.0) as u8, blink, size.to_bits()).hash(&mut hs);
                    hs.finish()
                };
                let sw = (size * 1.4).ceil().max(4.0) as u32;
                let sh = (size * 1.75).ceil().max(4.0) as u32;
                let sprite = {
                    let hit = self.sprites.lock().unwrap().get(&key).cloned();
                    match hit {
                        Some(sp) => sp,
                        None => {
                            let mut sp = Pixmap::new(sw, sh).unwrap();
                            let look = BuiltinLook { hair: *hair, accent: *accent, skin: *skin, body: *body, hairstyle: *hairstyle, hat: *hat, clothes: clothes.unwrap_or(*accent), eyes: *eyes, accessory: *accessory };
                            draw_builtin(&mut sp, &look, expr, mouth, oq, blink, sw as f32 / 2.0, sh as f32 - size * 0.02, size);
                            let sp = Arc::new(sp);
                            let mut m = self.sprites.lock().unwrap();
                            if m.len() > 400 {
                                m.clear();
                            }
                            m.insert(key, sp.clone());
                            sp
                        }
                    }
                };
                // anchor: bottom-centre of the sprite = (cx, bottom + bounce); breathe stretches vertically
                let base_y = bottom + bounce + size * 0.02;
                // a slight stretch while talking reads as the head "bobbing" with the voice
                let sy = breathe * (1.0 + 0.012 * oq);
                let sxx = 1.0 - 0.006 * oq;
                let tr = Transform::from_row(sxx, 0.0, 0.0, sy, cx - sw as f32 * sxx / 2.0, base_y - sh as f32 * sy);
                let pp = PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() };
                pm.draw_pixmap(0, 0, sprite.as_ref().as_ref(), &pp, tr, None);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_image_character(&self, pm: &mut Pixmap, dir: &str, expr: Expression, mouth: char, open: f32, blink: bool, cx: f32, bottom: f32, size: f32, flip: bool) {
        let pick = |name: &str| -> Option<Arc<Pixmap>> {
            let e = std::path::Path::new(dir).join(expr.name()).join(name);
            if e.exists() {
                return self.image(&e.to_string_lossy());
            }
            let p = std::path::Path::new(dir).join(name);
            if p.exists() {
                self.image(&p.to_string_lossy())
            } else {
                None
            }
        };
        let Some(base) = pick("base.png") else { return };
        let scale = size / base.height() as f32;
        let sx = if flip { -scale } else { scale };
        let tx = if flip { cx + base.width() as f32 * scale / 2.0 } else { cx - base.width() as f32 * scale / 2.0 };
        let tr = Transform::from_row(sx, 0.0, 0.0, scale, tx, bottom - size);
        let pp = PixmapPaint { quality: FilterQuality::Bicubic, ..Default::default() };
        pm.draw_pixmap(0, 0, base.as_ref().as_ref(), &pp, tr, None);
        let eyes = if blink { "eyes_closed.png" } else { "eyes_open.png" };
        if let Some(e) = pick(eyes) {
            pm.draw_pixmap(0, 0, e.as_ref().as_ref(), &pp, tr, None);
        }
        let m = if open < 0.05 { 'n' } else { mouth };
        let mname = format!("mouth_{m}.png");
        if let Some(mm) = pick(&mname).or_else(|| if open > 0.05 { pick("mouth_a.png") } else { None }) {
            pm.draw_pixmap(0, 0, mm.as_ref().as_ref(), &pp, tr, None);
        }
    }

    /// Draw lines of text centered at `center` with outline. `fill(i)` gives the color of char i.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_text_block(&self, pm: &mut Pixmap, lines: &[String], center: (f32, f32), size: f32, fill: &dyn Fn(usize) -> Rgba, outline: Rgba, outline_w: f32, alpha: f32, reveal: Option<(usize, f32)>) {
        self.draw_text_ex(pm, lines, center, size, fill, outline, outline_w, alpha, reveal, &TextOpts::default());
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_text_ex(&self, pm: &mut Pixmap, lines: &[String], center: (f32, f32), size: f32, fill: &dyn Fn(usize) -> Rgba, outline: Rgba, outline_w: f32, alpha: f32, reveal: Option<(usize, f32)>, opts: &TextOpts) {
        let font: &FontVec = match (&opts.font, &self.fonts.main) {
            (Some(f), _) => f.as_ref(),
            (None, Some(f)) => f,
            _ => return,
        };
        if alpha <= 0.0 || size < 1.0 {
            return;
        }
        let sf = font.as_scaled(PxScale::from(size));
        let line_h = size * if opts.line_mul > 0.0 { opts.line_mul } else { 1.25 };
        let widths: Vec<f32> = lines.iter().map(|l| l.chars().map(|c| sf.h_advance(font.glyph_id(c))).sum()).collect();
        let bw = widths.iter().fold(0.0f32, |a, b| a.max(*b));
        let bh = line_h * lines.len() as f32;
        let pad = outline_w.ceil() as i32 + 2;
        let ox = (center.0 - bw / 2.0).floor() as i32 - pad;
        let oy = (center.1 - bh / 2.0).floor() as i32 - pad;
        let mw = (bw.ceil() as i32 + pad * 2).max(1) as usize;
        let mh = (bh.ceil() as i32 + pad * 2).max(1) as usize;
        // rasterizing + outline dilation is the costly part: cache it per text/style
        let key = {
            use std::hash::{Hash, Hasher};
            let mut hs = std::collections::hash_map::DefaultHasher::new();
            lines.hash(&mut hs);
            size.to_bits().hash(&mut hs);
            outline_w.to_bits().hash(&mut hs);
            line_h.to_bits().hash(&mut hs);
            (font as *const FontVec as usize).hash(&mut hs);
            let n: usize = lines.iter().map(|l| l.chars().count()).sum();
            for i in 0..n {
                let c = fill(i);
                (c.0, c.1, c.2, c.3).hash(&mut hs);
            }
            if let Some((rn, frac)) = reveal {
                rn.hash(&mut hs);
                ((frac * 16.0) as u8).hash(&mut hs);
            }
            hs.finish()
        };
        let cached = self.text_cache.lock().unwrap().get(key);
        let patch = match cached {
            Some(p) if p.mw == mw && p.mh == mh => p,
            _ => {
                let mut cover = vec![0f32; mw * mh];
                let mut fillbuf = vec![[0f32; 4]; mw * mh];
                let mut idx = 0usize;
                for (li, line) in lines.iter().enumerate() {
                    let mut x = (bw - widths[li]) / 2.0 + pad as f32;
                    let baseline = pad as f32 + li as f32 * line_h + sf.ascent() + (line_h - size) / 2.0;
                    for c in line.chars() {
                        let gid = font.glyph_id(c);
                        let col = fill(idx);
                        let ca = match reveal {
                            Some((n, frac)) if idx >= n => if idx == n { 0.35 + 0.65 * frac } else { 0.35 },
                            _ => 1.0,
                        };
                        let g = gid.with_scale_and_position(PxScale::from(size), ab_glyph::point(x, baseline));
                        if let Some(og) = font.outline_glyph(g) {
                            let b = og.px_bounds();
                            og.draw(|gx, gy, v| {
                                let px = gx as i32 + b.min.x as i32;
                                let py = gy as i32 + b.min.y as i32;
                                if px >= 0 && py >= 0 && (px as usize) < mw && (py as usize) < mh {
                                    let k = py as usize * mw + px as usize;
                                    cover[k] = (cover[k] + v).min(1.0);
                                    let f = &mut fillbuf[k];
                                    let a = v * ca;
                                    f[0] = f[0] * (1.0 - a) + col.0 as f32 / 255.0 * a;
                                    f[1] = f[1] * (1.0 - a) + col.1 as f32 / 255.0 * a;
                                    f[2] = f[2] * (1.0 - a) + col.2 as f32 / 255.0 * a;
                                    f[3] = f[3] * (1.0 - a) + a;
                                }
                            });
                        }
                        x += sf.h_advance(gid);
                        idx += 1;
                    }
                }
                // dilate coverage for outline (disc kernel)
                let r = outline_w.max(0.0);
                let ri = r.ceil() as i32;
                let mut offsets = vec![];
                for dy in -ri..=ri {
                    for dx in -ri..=ri {
                        let d = ((dx * dx + dy * dy) as f32).sqrt();
                        if d <= r + 0.5 {
                            offsets.push((dx, dy, (r + 0.5 - d).clamp(0.0, 1.0)));
                        }
                    }
                }
                let mut outl = vec![0f32; mw * mh];
                if ri > 0 {
                    for y in 0..mh as i32 {
                        for x in 0..mw as i32 {
                            let mut m = 0f32;
                            for &(dx, dy, wgt) in &offsets {
                                let (sx, sy) = (x + dx, y + dy);
                                if sx >= 0 && sy >= 0 && (sx as usize) < mw && (sy as usize) < mh {
                                    let v = cover[sy as usize * mw + sx as usize] * wgt;
                                    if v > m {
                                        m = v;
                                        if m >= 1.0 {
                                            break;
                                        }
                                    }
                                }
                            }
                            outl[y as usize * mw + x as usize] = m;
                        }
                    }
                }

                let fill8: Vec<[u8; 4]> = fillbuf
                    .iter()
                    .map(|f| {
                        if f[3] > 0.0 {
                            [(f[0] / f[3] * 255.0).round() as u8, (f[1] / f[3] * 255.0).round() as u8, (f[2] / f[3] * 255.0).round() as u8, (f[3] * 255.0).round() as u8]
                        } else {
                            [0; 4]
                        }
                    })
                    .collect();
                let outl8: Vec<u8> = outl.iter().map(|v| (v * 255.0).round() as u8).collect();
                let p = Arc::new(TextPatch { mw, mh, fill: fill8, outl: outl8 });
                self.text_cache.lock().unwrap().put(key, p.clone());
                p
            }
        };
        // composite (premultiplied)
        let (pw, ph) = (pm.width() as i32, pm.height() as i32);
        let data = pm.data_mut();
        let oc = [outline.0 as f32 / 255.0, outline.1 as f32 / 255.0, outline.2 as f32 / 255.0, outline.3 as f32 / 255.0];
        for y in 0..mh {
            let py = oy + y as i32;
            if py < 0 || py >= ph {
                continue;
            }
            for x in 0..mw {
                let px = ox + x as i32;
                if px < 0 || px >= pw {
                    continue;
                }
                let k = y * mw + x;
                let f = patch.fill[k];
                let oa = patch.outl[k] as f32 / 255.0 * oc[3] * alpha;
                let fa = f[3] as f32 / 255.0 * alpha;
                if oa <= 0.0 && fa <= 0.0 {
                    continue;
                }
                // fill over outline
                let fr = [f[0] as f32 / 255.0, f[1] as f32 / 255.0, f[2] as f32 / 255.0];
                let a = fa + oa * (1.0 - fa);
                let mut c = [0f32; 3];
                for j in 0..3 {
                    c[j] = fr[j] * fa + oc[j] * oa * (1.0 - fa);
                }
                let d = &mut data[(py as usize * pw as usize + px as usize) * 4..][..4];
                for j in 0..3 {
                    d[j] = ((c[j] * 255.0) + d[j] as f32 * (1.0 - a)).round().clamp(0.0, 255.0) as u8;
                }
                d[3] = ((a * 255.0) + d[3] as f32 * (1.0 - a)).round().clamp(0.0, 255.0) as u8;
            }
        }
    }

    /// `exit` 0..1 = progress of the exit animation (0 while the line is spoken).
    fn draw_subtitle(&self, pm: &mut Pixmap, ctx: &FrameContext, it: &Item, line: &Line, t: f64, exit: f32) {
        let p = ctx.project;
        let st = &p.settings.subtitle;
        let (w, h) = (pm.width() as f32, pm.height() as f32);
        let ch = p.character(&line.character);
        // "\n" (typed as backslash-n) forces a line break
        let src_text = line.text.replace("\\n", "\n");
        let text = kana::display_text(&src_text);
        let lines = wrap_text(&text, st.max_chars);
        let size = st.size * h;
        let line_mul = if st.line_spacing > 0.5 { st.line_spacing } else { 1.25 };
        let ruby_space = if st.ruby && src_text.contains('|') { size * 0.45 } else { 0.0 };
        let box_h = size * line_mul * lines.len() as f32 + size * 0.8 + ruby_space;
        let box_w = (w * 0.52).max(w - 2.0 * h * 0.42 * 1.1);
        let box_w = box_w.min(w * 0.9);
        let since = (t - it.start) as f32;
        let enter = (since / 0.12).min(1.0);
        let out = exit.clamp(0.0, 1.0);
        // ease-in for the exit, ease-out for the entrance
        let a = enter * (1.0 - out * out);
        let y0 = h - box_h - h * st.bottom.clamp(0.0, 0.8) + (1.0 - enter) * h * 0.01 + out * out * h * 0.012;
        let accent = ch.map(|c| c.outline).unwrap_or(Rgba::BLACK);
        let (bx, bwid) = if st.box_style == "band" { (0.0, w) } else { ((w - box_w) / 2.0, box_w) };
        if st.box_style != "none" {
            if let Some(r) = Rect::from_xywh(bx, y0, bwid, box_h) {
                let mut pb = PathBuilder::new();
                if st.box_style == "band" {
                    pb.push_rect(r);
                } else {
                    rounded_rect(&mut pb, r, size * 0.4);
                }
                if let Some(path) = pb.finish() {
                    pm.fill_path(&path, &paint(st.box_color, a), FillRule::Winding, Transform::identity(), None);
                    let mut s = Stroke::default();
                    s.width = (h * 0.004).max(1.0);
                    pm.stroke_path(&path, &paint(accent, a * 0.9), &s, Transform::identity(), None);
                }
            }
        }
        // speaker name tag (can be turned off)
        if let Some(c) = ch.filter(|_| st.show_name) {
            let ns = size * 0.55;
            let tag_w = ns * (c.name.chars().count() as f32 + 1.2);
            let tx = if st.box_style == "band" { (w - box_w) / 2.0 } else { bx } + size * 0.5;
            if let Some(tr) = Rect::from_xywh(tx, y0 - ns * 0.75, tag_w, ns * 1.4) {
                let mut pb = PathBuilder::new();
                rounded_rect(&mut pb, tr, ns * 0.5);
                if let Some(path) = pb.finish() {
                    pm.fill_path(&path, &paint(c.outline, a), FillRule::Winding, Transform::identity(), None);
                }
                self.draw_text_block(pm, &[c.name.clone()], (tr.x() + tag_w / 2.0, tr.y() + ns * 0.7), ns, &|_| Rgba::WHITE, c.outline, 0.0, a, None);
            }
        }
        let fillc = ch.map(|c| c.color).unwrap_or(Rgba::WHITE);
        let outl = accent;
        // emphasised character ranges
        let mut emph = vec![false; text.chars().count()];
        for e in &line.emphasis {
            if e.is_empty() {
                continue;
            }
            let tc: Vec<char> = text.chars().collect();
            let ec: Vec<char> = e.chars().collect();
            let mut i = 0;
            while i + ec.len() <= tc.len() {
                if tc[i..i + ec.len()] == ec[..] {
                    emph[i..i + ec.len()].iter_mut().for_each(|x| *x = true);
                    i += ec.len();
                } else {
                    i += 1;
                }
            }
        }
        let reveal = if st.karaoke && exit <= 0.0 {
            ctx.voices.get(&it.id).map(|v| {
                let d = v.clip.duration().max(0.01);
                let prog = ((t - it.start) / d).clamp(0.0, 1.0) as f32;
                let n = text.chars().filter(|c| *c != '\n').count() as f32 * prog;
                (n.floor() as usize, n.fract())
            })
        } else {
            None
        };
        // emphasis colour must contrast with the speaker's own (e.g. yellow) text
        let yellowish = fillc.0 > 200 && fillc.1 > 170 && fillc.2 < 140;
        let emph_c = if yellowish { Rgba(255, 110, 90, 255) } else { Rgba(255, 230, 60, 255) };
        let fill = move |i: usize| if emph.get(i).copied().unwrap_or(false) { emph_c } else { fillc };
        let opts = TextOpts { font: st.font.as_deref().and_then(|f| self.font_file(f)), line_mul };
        let center = (w / 2.0, y0 + ruby_space + (box_h - ruby_space) / 2.0);
        let ow = st.outline_width * h;
        // the static layers would give away text that has not appeared yet
        let still = matches!(st.anim, TextAnim::None | TextAnim::Glow) || reveal.is_some() || since > 1.6 && st.anim != TextAnim::Wave;
        if st.shadow > 0.0 && still {
            let d = st.shadow * h;
            let sh = Rgba(0, 0, 0, 160);
            self.draw_text_ex(pm, &lines, (center.0 + d, center.1 + d), size, &|_| sh, sh, ow + st.outline2_width * h, a * 0.8, None, &opts);
        }
        if st.outline2_width > 0.0 && still {
            let c2 = st.outline2_color;
            self.draw_text_ex(pm, &lines, center, size, &|_| c2, c2, ow + st.outline2_width * h, a, None, &opts);
        }
        if st.anim == TextAnim::None || reveal.is_some() {
            self.draw_text_ex(pm, &lines, center, size, &fill, outl, ow, a, reveal, &opts);
        } else {
            self.draw_text_anim(pm, &lines, center, size, &fill, outl, ow, a, st.anim, since, &opts);
        }
        // ruby (readings) above {漢字|よみ} segments
        if ruby_space > 0.0 {
            let parsed = kana::parse_markup(&src_text);
            let rs = size * 0.42;
            let font = opts.font.as_deref();
            let line_h = size * line_mul;
            let top = center.1 - line_h * lines.len() as f32 / 2.0;
            // char offset of each wrapped line
            let mut starts = vec![];
            let mut acc = 0usize;
            for l in &lines {
                starts.push(acc);
                acc += l.chars().count();
            }
            let mut pos = 0usize;
            for (surf, reading) in &parsed.segments {
                let n = surf.chars().count();
                if let Some(r) = reading {
                    if let Some(li) = starts.iter().rposition(|s| *s <= pos) {
                        let l = &lines[li];
                        let off = pos - starts[li];
                        let lw = self.text_width(font, l, size);
                        let pre: String = l.chars().take(off).collect();
                        let seg: String = l.chars().skip(off).take(n).collect();
                        let x = center.0 - lw / 2.0 + self.text_width(font, &pre, size) + self.text_width(font, &seg, size) / 2.0;
                        let y = top + li as f32 * line_h + (line_h - size) / 2.0 - rs * 0.55;
                        self.draw_text_ex(pm, &[r.clone()], (x, y), rs, &|_| fillc, outl, rs * 0.12, a, None, &opts);
                    }
                }
                pos += n;
            }
        }
    }
}

impl Default for Renderer {
    fn default() -> Self {
        Self::new()
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_head(pm: &mut Pixmap, look: &BuiltinLook, expr: Expression, mouth: char, open: f32, blink: bool, cx: f32, bottom: f32, size: f32, breathe: f32, shadow: bool) {
    let (hair, accent, skin) = (look.hair, look.accent, look.skin);
    let r = size * 0.5;
    let face_cy = bottom - r * 0.98 * breathe;
    let rx = r * 1.02;
    let ry = r * 0.95 * breathe;
    let line_w = (size * 0.012).max(1.0);
    let outline = Rgba(40, 25, 25, 255);
    let mut stroke = Stroke { width: line_w, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };

    // shadow
    if !shadow {
    } else if let Some(sh) = PathBuilder::from_oval(Rect::from_xywh(cx - rx * 0.9, bottom - r * 0.08, rx * 1.8, r * 0.14).unwrap()) {
        pm.fill_path(&sh, &paint(Rgba(0, 0, 0, 70), 1.0), FillRule::Winding, Transform::identity(), None);
    }
    // face (manju shape: slightly flat bottom)
    let mut pb = PathBuilder::new();
    let top = face_cy - ry;
    let bot = face_cy + ry * 0.95;
    pb.move_to(cx, top);
    pb.cubic_to(cx + rx * 0.56, top, cx + rx, face_cy - ry * 0.45, cx + rx, face_cy + ry * 0.15);
    pb.cubic_to(cx + rx, bot - ry * 0.15, cx + rx * 0.6, bot, cx, bot);
    pb.cubic_to(cx - rx * 0.6, bot, cx - rx, bot - ry * 0.15, cx - rx, face_cy + ry * 0.15);
    pb.cubic_to(cx - rx, face_cy - ry * 0.45, cx - rx * 0.56, top, cx, top);
    pb.close();
    let face = pb.finish().unwrap();
    let mut fp = Paint::default();
    fp.anti_alias = true;
    fp.shader = RadialGradient::new(
        Point::from_xy(cx - rx * 0.3, face_cy - ry * 0.3),
        Point::from_xy(cx, face_cy),
        rx * 1.3,
        vec![
            GradientStop::new(0.0, color(Rgba(skin.0.saturating_add(10), skin.1.saturating_add(10), skin.2.saturating_add(10), 255), 1.0)),
            GradientStop::new(1.0, color(Rgba((skin.0 as f32 * 0.88) as u8, (skin.1 as f32 * 0.82) as u8, (skin.2 as f32 * 0.8) as u8, 255), 1.0)),
        ],
        SpreadMode::Pad,
        Transform::identity(),
    )
    .unwrap_or(Shader::SolidColor(color(skin, 1.0)));
    pm.fill_path(&face, &fp, FillRule::Winding, Transform::identity(), None);
    pm.stroke_path(&face, &paint(outline, 1.0), &stroke, Transform::identity(), None);

    // hair cap with bangs
    let mut hb = PathBuilder::new();
    let ht = top - ry * 0.12;
    hb.move_to(cx - rx * 1.06, face_cy + ry * 0.25);
    hb.cubic_to(cx - rx * 1.1, face_cy - ry * 0.9, cx - rx * 0.4, ht, cx, ht);
    hb.cubic_to(cx + rx * 0.4, ht, cx + rx * 1.1, face_cy - ry * 0.9, cx + rx * 1.06, face_cy + ry * 0.25);
    // bangs zigzag
    let by = face_cy - ry * 0.32;
    let n = 6;
    for i in (0..=n).rev() {
        let fx = cx - rx * 0.92 + rx * 1.84 * i as f32 / n as f32;
        let depth = if i % 2 == 0 { by - ry * 0.1 } else { by + ry * 0.12 };
        hb.line_to(fx, depth);
    }
    hb.close();
    if let Some(hp) = hb.finish() {
        let mut p = Paint::default();
        p.anti_alias = true;
        p.shader = LinearGradient::new(
            Point::from_xy(0.0, ht),
            Point::from_xy(0.0, by),
            vec![
                GradientStop::new(0.0, color(Rgba(hair.0.saturating_add(30), hair.1.saturating_add(30), hair.2.saturating_add(30), 255), 1.0)),
                GradientStop::new(1.0, color(hair, 1.0)),
            ],
            SpreadMode::Pad,
            Transform::identity(),
        )
        .unwrap_or(Shader::SolidColor(color(hair, 1.0)));
        pm.fill_path(&hp, &p, FillRule::Winding, Transform::identity(), None);
        pm.stroke_path(&hp, &paint(outline, 1.0), &stroke, Transform::identity(), None);
    }
    // side locks
    for s in if look.hairstyle == HairStyle::Short { &[][..] } else { &[-1.0f32, 1.0][..] } {
        let s = *s;
        let mut lb = PathBuilder::new();
        let x0 = cx + s * rx * 0.98;
        lb.move_to(x0, face_cy - ry * 0.2);
        lb.cubic_to(x0 + s * rx * 0.12, face_cy + ry * 0.3, x0 + s * rx * 0.02, face_cy + ry * 0.6, x0 - s * rx * 0.08, face_cy + ry * 0.75);
        lb.line_to(x0 - s * rx * 0.16, face_cy + ry * 0.1);
        lb.close();
        if let Some(lp) = lb.finish() {
            pm.fill_path(&lp, &paint(hair, 1.0), FillRule::Winding, Transform::identity(), None);
            pm.stroke_path(&lp, &paint(outline, 1.0), &stroke, Transform::identity(), None);
        }
    }
    // ribbon accessory
    if look.hat == Hat::Ribbon {
        let bx = cx + rx * 0.35;
        let byy = ht + ry * 0.12;
        let bw = rx * 0.42;
        for s in [-1.0f32, 1.0] {
            let mut rb = PathBuilder::new();
            rb.move_to(bx, byy);
            rb.cubic_to(bx + s * bw * 0.4, byy - bw * 0.7, bx + s * bw, byy - bw * 0.5, bx + s * bw, byy);
            rb.cubic_to(bx + s * bw, byy + bw * 0.5, bx + s * bw * 0.4, byy + bw * 0.6, bx, byy);
            rb.close();
            if let Some(rp) = rb.finish() {
                pm.fill_path(&rp, &paint(accent, 1.0), FillRule::Winding, Transform::identity(), None);
                pm.stroke_path(&rp, &paint(outline, 1.0), &stroke, Transform::identity(), None);
            }
        }
        if let Some(k) = PathBuilder::from_circle(bx, byy, bw * 0.16) {
            pm.fill_path(&k, &paint(accent, 1.0), FillRule::Winding, Transform::identity(), None);
            pm.stroke_path(&k, &paint(outline, 1.0), &stroke, Transform::identity(), None);
        }
    }

    // eyes
    let ey = face_cy + ry * 0.02;
    let ex = rx * 0.38;
    let er = rx * 0.15;
    stroke.width = line_w * 1.4;
    for s in [-1.0f32, 1.0] {
        let x = cx + s * ex;
        let closed = blink && !matches!(expr, Expression::Happy);
        if closed {
            let mut b = PathBuilder::new();
            b.move_to(x - er, ey);
            b.quad_to(x, ey + er * 0.35, x + er, ey);
            if let Some(p) = b.finish() {
                pm.stroke_path(&p, &paint(outline, 1.0), &stroke, Transform::identity(), None);
            }
            continue;
        }
        match expr {
            Expression::Happy => {
                let mut b = PathBuilder::new();
                b.move_to(x - er, ey + er * 0.3);
                b.quad_to(x, ey - er * 0.9, x + er, ey + er * 0.3);
                if let Some(p) = b.finish() {
                    pm.stroke_path(&p, &paint(outline, 1.0), &stroke, Transform::identity(), None);
                }
            }
            _ => {
                let (kx, ky) = match look.eyes {
                    Eyes::Big => (1.15, 1.22),
                    Eyes::Sharp => (1.12, 0.82),
                    Eyes::Sleepy => (1.05, 0.62),
                    _ => (1.0, 1.0),
                };
                let (sx, sy) = match expr {
                    Expression::Surprised => (er * 1.0, er * 1.25),
                    Expression::Smug => (er * 0.95, er * 0.55),
                    _ => (er * 0.85, er * 1.1),
                };
                let (sx, sy) = (sx * kx, sy * ky);
                let eye_rect = Rect::from_xywh(x - sx, ey - sy, sx * 2.0, sy * 2.0).unwrap();
                if let Some(white) = PathBuilder::from_oval(eye_rect) {
                    pm.fill_path(&white, &paint(Rgba::WHITE, 1.0), FillRule::Winding, Transform::identity(), None);
                    let pr = if expr == Expression::Surprised { sx * 0.45 } else { sx * 0.78 };
                    if let Some(pupil) = PathBuilder::from_oval(Rect::from_xywh(x - pr, ey - pr * 1.15 + sy * 0.1, pr * 2.0, pr * 2.3).unwrap()) {
                        let mut pp = Paint::default();
                        pp.anti_alias = true;
                        pp.shader = LinearGradient::new(
                            Point::from_xy(0.0, ey - pr),
                            Point::from_xy(0.0, ey + pr),
                            vec![GradientStop::new(0.0, color(Rgba(30, 20, 30, 255), 1.0)), GradientStop::new(1.0, color(accent, 1.0))],
                            SpreadMode::Pad,
                            Transform::identity(),
                        )
                        .unwrap_or(Shader::SolidColor(Color::BLACK));
                        let mut clip = Mask::new(pm.width(), pm.height()).unwrap();
                        clip.fill_path(&white, FillRule::Winding, true, Transform::identity());
                        pm.fill_path(&pupil, &pp, FillRule::Winding, Transform::identity(), Some(&clip));
                    }
                    if let Some(hl) = PathBuilder::from_circle(x - sx * 0.3, ey - sy * 0.35, sx * 0.25) {
                        pm.fill_path(&hl, &paint(Rgba::WHITE, 0.95), FillRule::Winding, Transform::identity(), None);
                    }
                    pm.stroke_path(&white, &paint(outline, 1.0), &stroke, Transform::identity(), None);
                    if look.eyes == Eyes::Star {
                        let mut b = PathBuilder::new();
                        let k = sx * 0.55;
                        for i in 0..10 {
                            let a = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
                            let d = if i % 2 == 0 { k } else { k * 0.42 };
                            let (px, py) = (x + d * a.cos(), ey + d * a.sin());
                            if i == 0 { b.move_to(px, py) } else { b.line_to(px, py) }
                        }
                        b.close();
                        if let Some(p) = b.finish() {
                            pm.fill_path(&p, &paint(Rgba(255, 235, 120, 255), 1.0), FillRule::Winding, Transform::identity(), None);
                        }
                    }
                    if matches!(look.eyes, Eyes::Sharp | Eyes::Sleepy) && expr != Expression::Smug {
                        // lid: rising outwards (sharp) or drooping (sleepy)
                        let k = if look.eyes == Eyes::Sharp { -0.45 } else { 0.3 };
                        let mut b = PathBuilder::new();
                        b.move_to(x - s * sx * 1.05, ey - sy * 0.75);
                        b.line_to(x + s * sx * 1.25, ey - sy * 0.75 + sy * k);
                        if let Some(p) = b.finish() {
                            let s2 = Stroke { width: line_w * 2.4, line_cap: LineCap::Round, ..Default::default() };
                            pm.stroke_path(&p, &paint(outline, 1.0), &s2, Transform::identity(), None);
                        }
                    }
                    if expr == Expression::Smug {
                        // heavy upper lid
                        let mut b = PathBuilder::new();
                        b.move_to(x - sx * 1.15, ey - sy * 0.2);
                        b.line_to(x + sx * 1.15, ey - sy * 0.35);
                        if let Some(p) = b.finish() {
                            let s2 = Stroke { width: line_w * 2.2, line_cap: LineCap::Round, ..Default::default() };
                            pm.stroke_path(&p, &paint(outline, 1.0), &s2, Transform::identity(), None);
                        }
                    }
                }
            }
        }
        // brows
        let (by0, by1) = match expr {
            Expression::Angry => (-er * 1.9, -er * 1.3),
            Expression::Sad => (-er * 1.3, -er * 1.9),
            Expression::Surprised => (-er * 2.2, -er * 2.2),
            _ => (-er * 1.75, -er * 1.75),
        };
        let mut b = PathBuilder::new();
        b.move_to(x - s * er * 0.9, ey + by0);
        b.line_to(x + s * er * 0.9, ey + by1);
        if let Some(p) = b.finish() {
            pm.stroke_path(&p, &paint(Rgba((hair.0 as f32 * 0.6) as u8, (hair.1 as f32 * 0.6) as u8, (hair.2 as f32 * 0.6) as u8, 255), 1.0), &stroke, Transform::identity(), None);
        }
    }
    // cheeks
    for s in [-1.0f32, 1.0] {
        if let Some(c) = PathBuilder::from_oval(Rect::from_xywh(cx + s * rx * 0.62 - er, ey + er * 1.1, er * 2.0, er * 0.9).unwrap()) {
            pm.fill_path(&c, &paint(Rgba(255, 120, 140, 255), if expr == Expression::Happy { 0.55 } else { 0.3 }), FillRule::Winding, Transform::identity(), None);
        }
    }

    // mouth
    let my = ey + ry * 0.42;
    let mw = rx * 0.2;
    stroke.width = line_w * 1.3;
    if open < 0.05 || mouth == 'n' {
        let curve = match expr {
            Expression::Happy | Expression::Smug => mw * 0.45,
            Expression::Sad | Expression::Angry => -mw * 0.35,
            Expression::Surprised => 0.0,
            Expression::Normal => mw * 0.2,
        };
        let mut b = PathBuilder::new();
        if expr == Expression::Surprised {
            if let Some(o) = PathBuilder::from_oval(Rect::from_xywh(cx - mw * 0.3, my - mw * 0.3, mw * 0.6, mw * 0.6).unwrap()) {
                pm.fill_path(&o, &paint(Rgba(120, 30, 40, 255), 1.0), FillRule::Winding, Transform::identity(), None);
                pm.stroke_path(&o, &paint(outline, 1.0), &stroke, Transform::identity(), None);
            }
        } else {
            b.move_to(cx - mw * 0.6, my);
            b.quad_to(cx, my + curve, cx + mw * 0.6, my);
            if let Some(p) = b.finish() {
                pm.stroke_path(&p, &paint(outline, 1.0), &stroke, Transform::identity(), None);
            }
        }
    } else {
        let (w_, h_) = match mouth {
            'a' => (0.75, 0.75),
            'i' => (0.85, 0.28),
            'u' => (0.38, 0.42),
            'e' => (0.75, 0.48),
            'o' => (0.5, 0.62),
            _ => (0.5, 0.4),
        };
        let o = 0.35 + 0.65 * open;
        let mw2 = mw * w_ * (0.8 + 0.2 * o);
        let mh2 = mw * h_ * o;
        let mut b = PathBuilder::new();
        b.move_to(cx - mw2, my - mh2 * 0.3);
        b.cubic_to(cx - mw2 * 0.5, my - mh2 * 0.55, cx + mw2 * 0.5, my - mh2 * 0.55, cx + mw2, my - mh2 * 0.3);
        b.cubic_to(cx + mw2 * 0.9, my + mh2 * 1.2, cx - mw2 * 0.9, my + mh2 * 1.2, cx - mw2, my - mh2 * 0.3);
        b.close();
        if let Some(p) = b.finish() {
            pm.fill_path(&p, &paint(Rgba(140, 30, 45, 255), 1.0), FillRule::Winding, Transform::identity(), None);
            // tongue
            if mh2 > mw * 0.25 {
                if let Some(tg) = PathBuilder::from_oval(Rect::from_xywh(cx - mw2 * 0.5, my + mh2 * 0.25, mw2, mh2 * 0.6).unwrap()) {
                    let mut clip = Mask::new(pm.width(), pm.height()).unwrap();
                    clip.fill_path(&p, FillRule::Winding, true, Transform::identity());
                    pm.fill_path(&tg, &paint(Rgba(235, 100, 110, 255), 1.0), FillRule::Winding, Transform::identity(), Some(&clip));
                }
            }
            pm.stroke_path(&p, &paint(outline, 1.0), &stroke, Transform::identity(), None);
        }
    }
    // anger mark / sweat
    match expr {
        Expression::Angry => {
            let ax = cx + rx * 0.6;
            let ay = face_cy - ry * 0.55;
            let s = rx * 0.1;
            let st = Stroke { width: line_w * 1.6, line_cap: LineCap::Round, ..Default::default() };
            for (dx, dy) in [(-1.0f32, -1.0f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                let mut b = PathBuilder::new();
                b.move_to(ax + dx * s * 0.3, ay + dy * s);
                b.quad_to(ax + dx * s * 0.3, ay + dy * s * 0.3, ax + dx * s, ay + dy * s * 0.3);
                if let Some(p) = b.finish() {
                    pm.stroke_path(&p, &paint(Rgba(230, 30, 40, 255), 1.0), &st, Transform::identity(), None);
                }
            }
        }
        Expression::Sad => {
            let sx = cx - rx * 0.75;
            let sy = face_cy - ry * 0.25;
            let s = rx * 0.08;
            let mut b = PathBuilder::new();
            b.move_to(sx, sy - s * 1.6);
            b.cubic_to(sx + s, sy, sx + s * 0.8, sy + s, sx, sy + s);
            b.cubic_to(sx - s * 0.8, sy + s, sx - s, sy, sx, sy - s * 1.6);
            b.close();
            if let Some(p) = b.finish() {
                pm.fill_path(&p, &paint(Rgba(120, 190, 255, 255), 0.9), FillRule::Winding, Transform::identity(), None);
            }
            // gloomy vertical lines
            let st = Stroke { width: line_w * 1.1, line_cap: LineCap::Round, ..Default::default() };
            for i in 0..4 {
                let x = cx - rx * 0.45 + rx * 0.3 * i as f32;
                let mut b = PathBuilder::new();
                b.move_to(x, face_cy - ry * 0.75);
                b.line_to(x, face_cy - ry * (0.42 + 0.06 * (i % 2) as f32));
                if let Some(p) = b.finish() {
                    pm.stroke_path(&p, &paint(Rgba(90, 80, 160, 255), 0.6), &st, Transform::identity(), None);
                }
            }
        }
        Expression::Surprised => {
            // sweat drop + "!" lines
            let sx = cx + rx * 0.82;
            let sy = face_cy - ry * 0.35;
            let s = rx * 0.09;
            let mut b = PathBuilder::new();
            b.move_to(sx, sy - s * 1.7);
            b.cubic_to(sx + s, sy, sx + s * 0.8, sy + s, sx, sy + s);
            b.cubic_to(sx - s * 0.8, sy + s, sx - s, sy, sx, sy - s * 1.7);
            b.close();
            if let Some(p) = b.finish() {
                pm.fill_path(&p, &paint(Rgba(150, 210, 255, 255), 0.95), FillRule::Winding, Transform::identity(), None);
                pm.stroke_path(&p, &paint(Rgba(60, 120, 200, 255), 1.0), &Stroke { width: line_w * 0.8, ..Default::default() }, Transform::identity(), None);
            }
            let st = Stroke { width: line_w * 1.5, line_cap: LineCap::Round, ..Default::default() };
            for (i, ang) in [-0.5f32, 0.0, 0.5].iter().enumerate() {
                let (ox, oy) = (cx - rx * 0.75, face_cy - ry * 0.95);
                let d0 = rx * 0.08;
                let d1 = rx * if i == 1 { 0.26 } else { 0.2 };
                let a = -std::f32::consts::FRAC_PI_2 - 0.6 + ang;
                let mut b = PathBuilder::new();
                b.move_to(ox + a.cos() * d0, oy + a.sin() * d0);
                b.line_to(ox + a.cos() * d1, oy + a.sin() * d1);
                if let Some(p) = b.finish() {
                    pm.stroke_path(&p, &paint(Rgba(40, 25, 25, 255), 1.0), &st, Transform::identity(), None);
                }
            }
        }
        Expression::Smug | Expression::Happy => {
            // blush hatching
            let st = Stroke { width: line_w * 0.9, line_cap: LineCap::Round, ..Default::default() };
            for sd in [-1.0f32, 1.0] {
                for i in 0..3 {
                    let x = cx + sd * rx * 0.62 + (i as f32 - 1.0) * rx * 0.07;
                    let y = face_cy + ry * 0.2;
                    let mut b = PathBuilder::new();
                    b.move_to(x + rx * 0.025, y - rx * 0.04);
                    b.line_to(x - rx * 0.025, y + rx * 0.04);
                    if let Some(p) = b.finish() {
                        pm.stroke_path(&p, &paint(Rgba(220, 70, 90, 255), 0.8), &st, Transform::identity(), None);
                    }
                }
            }
            if expr == Expression::Happy {
                // sparkle
                let (sx, sy, k) = (cx + rx * 0.85, face_cy - ry * 0.8, rx * 0.12);
                let mut b = PathBuilder::new();
                b.move_to(sx, sy - k);
                b.quad_to(sx, sy, sx + k, sy);
                b.quad_to(sx, sy, sx, sy + k);
                b.quad_to(sx, sy, sx - k, sy);
                b.quad_to(sx, sy, sx, sy - k);
                b.close();
                if let Some(p) = b.finish() {
                    pm.fill_path(&p, &paint(Rgba(255, 220, 60, 255), 1.0), FillRule::Winding, Transform::identity(), None);
                }
            }
        }
        _ => {}
    }
}

/// Everything that defines the built-in character's look.
#[derive(Clone, Copy, Debug)]
pub struct BuiltinLook {
    pub hair: Rgba,
    pub accent: Rgba,
    pub skin: Rgba,
    pub body: BodyType,
    pub hairstyle: HairStyle,
    pub hat: Hat,
    pub clothes: Rgba,
    pub eyes: Eyes,
    pub accessory: Accessory,
}

fn shade(c: Rgba, k: f32) -> Rgba {
    Rgba((c.0 as f32 * k).min(255.0) as u8, (c.1 as f32 * k).min(255.0) as u8, (c.2 as f32 * k).min(255.0) as u8, c.3)
}

fn fill_stroke(pm: &mut Pixmap, pb: PathBuilder, fill: Rgba, outline: Rgba, w: f32) {
    if let Some(p) = pb.finish() {
        pm.fill_path(&p, &paint(fill, 1.0), FillRule::Winding, Transform::identity(), None);
        let st = Stroke { width: w, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
        pm.stroke_path(&p, &paint(outline, 1.0), &st, Transform::identity(), None);
    }
}

/// Full built-in character: back hair, body, head, hat. `size` = overall height of a manju head.
#[allow(clippy::too_many_arguments)]
fn draw_builtin(pm: &mut Pixmap, look: &BuiltinLook, expr: Expression, mouth: char, open: f32, blink: bool, cx: f32, bottom: f32, size: f32) {
    let outline = Rgba(40, 25, 25, 255);
    let lw = (size * 0.012).max(1.0);
    // head size and where it sits for each body template
    let (head, body_h) = match look.body {
        BodyType::Manju => (size, 0.0),
        BodyType::Chibi => (size * 0.72, size * 0.36),
        BodyType::Tall => (size * 0.56, size * 0.62),
    };
    let head_bottom = bottom - body_h * 0.92;
    let r = head * 0.5;
    let face_cy = head_bottom - r * 0.98;
    let rx = r * 1.02;
    let ry = r * 0.95;
    let top = face_cy - ry;

    // ground shadow
    if let Some(sh) = PathBuilder::from_oval(Rect::from_xywh(cx - size * 0.45, bottom - size * 0.04, size * 0.9, size * 0.07).unwrap()) {
        pm.fill_path(&sh, &paint(Rgba(0, 0, 0, 70), 1.0), FillRule::Winding, Transform::identity(), None);
    }

    // ---- back hair (behind everything) ----
    let hair_dark = shade(look.hair, 0.82);
    match look.hairstyle {
        HairStyle::Long => {
            let mut pb = PathBuilder::new();
            let low = (face_cy + ry * 1.5).min(bottom - lw);
            pb.move_to(cx - rx * 1.0, face_cy - ry * 0.3);
            pb.cubic_to(cx - rx * 1.25, face_cy + ry * 0.5, cx - rx * 1.2, low, cx - rx * 0.9, low);
            pb.line_to(cx + rx * 0.9, low);
            pb.cubic_to(cx + rx * 1.2, low, cx + rx * 1.25, face_cy + ry * 0.5, cx + rx * 1.0, face_cy - ry * 0.3);
            pb.close();
            fill_stroke(pm, pb, hair_dark, outline, lw);
        }
        HairStyle::Twintail => {
            for sd in [-1.0f32, 1.0] {
                let x0 = cx + sd * rx * 0.85;
                let y0 = top + ry * 0.45;
                let mut pb = PathBuilder::new();
                pb.move_to(x0, y0);
                pb.cubic_to(x0 + sd * rx * 0.75, y0 + ry * 0.1, x0 + sd * rx * 0.7, y0 + ry * 1.3, x0 + sd * rx * 0.35, y0 + ry * 1.9);
                pb.cubic_to(x0 + sd * rx * 0.3, y0 + ry * 1.2, x0 + sd * rx * 0.1, y0 + ry * 0.5, x0 - sd * rx * 0.05, y0 + ry * 0.3);
                pb.close();
                fill_stroke(pm, pb, hair_dark, outline, lw);
                // hair tie
                if let Some(c) = PathBuilder::from_circle(x0 + sd * rx * 0.08, y0 + ry * 0.12, rx * 0.09) {
                    pm.fill_path(&c, &paint(look.accent, 1.0), FillRule::Winding, Transform::identity(), None);
                }
            }
        }
        HairStyle::Ponytail => {
            let x0 = cx + rx * 0.55;
            let y0 = top + ry * 0.25;
            let mut pb = PathBuilder::new();
            pb.move_to(x0, y0);
            pb.cubic_to(x0 + rx * 0.9, y0 - ry * 0.1, x0 + rx * 0.85, y0 + ry * 1.1, x0 + rx * 0.45, y0 + ry * 1.6);
            pb.cubic_to(x0 + rx * 0.45, y0 + ry * 1.0, x0 + rx * 0.2, y0 + ry * 0.45, x0 - rx * 0.1, y0 + ry * 0.3);
            pb.close();
            fill_stroke(pm, pb, hair_dark, outline, lw);
        }
        _ => {}
    }

    // ---- body ----
    if body_h > 0.0 {
        let neck = head_bottom - ry * 0.12;
        let shoulder = rx * if look.body == BodyType::Tall { 0.62 } else { 0.7 };
        let hem = rx * if look.body == BodyType::Tall { 0.95 } else { 0.9 };
        let foot = bottom - body_h * 0.08;
        // arms (behind torso); the pose follows the expression
        for sd in [-1.0f32, 1.0] {
            let ax = cx + sd * shoulder;
            let ay = neck + body_h * 0.12;
            // hand position relative to the shoulder
            let (hx, hy) = match expr {
                Expression::Happy => (0.42, -0.24),
                Expression::Surprised => (0.36, 0.02),
                Expression::Angry => (0.06, 0.36),
                Expression::Smug if sd > 0.0 => (0.10, 0.34),
                Expression::Smug => (0.38, 0.06),
                Expression::Sad => (-0.06, 0.40),
                // a small gesture while talking
                Expression::Normal if sd > 0.0 => (0.24 + 0.08 * open, 0.42 - 0.3 * open),
                Expression::Normal => (0.16, 0.46),
            };
            let (tx, ty) = (ax + sd * rx * hx, ay + body_h * hy);
            let (mx, my) = ((ax + tx) / 2.0 + sd * rx * 0.12, (ay + ty) / 2.0 + body_h * 0.08);
            let mut pb = PathBuilder::new();
            pb.move_to(ax - sd * rx * 0.05, ay);
            pb.quad_to(mx, my, tx, ty);
            if let Some(p) = pb.finish() {
                let w = rx * 0.19;
                let st = |w: f32| Stroke { width: w, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
                pm.stroke_path(&p, &paint(outline, 1.0), &st(w + lw * 2.0), Transform::identity(), None);
                pm.stroke_path(&p, &paint(shade(look.clothes, 0.85), 1.0), &st(w), Transform::identity(), None);
            }
            if let Some(h) = PathBuilder::from_circle(tx, ty, rx * 0.11) {
                pm.fill_path(&h, &paint(look.skin, 1.0), FillRule::Winding, Transform::identity(), None);
                pm.stroke_path(&h, &paint(outline, 1.0), &Stroke { width: lw, ..Default::default() }, Transform::identity(), None);
            }
        }
        // legs / feet
        for sd in [-1.0f32, 1.0] {
            let fx = cx + sd * rx * 0.28;
            if let Some(f) = PathBuilder::from_oval(Rect::from_xywh(fx - rx * 0.17, foot - rx * 0.05, rx * 0.34, rx * 0.16).unwrap()) {
                pm.fill_path(&f, &paint(Rgba(60, 40, 40, 255), 1.0), FillRule::Winding, Transform::identity(), None);
            }
            if look.body == BodyType::Tall {
                let mut pb = PathBuilder::new();
                pb.move_to(fx - rx * 0.08, neck + body_h * 0.7);
                pb.line_to(fx + rx * 0.08, neck + body_h * 0.7);
                pb.line_to(fx + rx * 0.07, foot);
                pb.line_to(fx - rx * 0.07, foot);
                pb.close();
                fill_stroke(pm, pb, look.skin, outline, lw);
            }
        }
        // dress: torso + flared skirt
        let skirt_end = if look.body == BodyType::Tall { neck + body_h * 0.78 } else { foot - rx * 0.03 };
        let mut pb = PathBuilder::new();
        pb.move_to(cx - shoulder * 0.55, neck);
        pb.line_to(cx + shoulder * 0.55, neck);
        pb.cubic_to(cx + shoulder * 0.8, neck + body_h * 0.2, cx + shoulder * 0.6, neck + body_h * 0.35, cx + hem * 0.85, skirt_end - body_h * 0.05);
        pb.quad_to(cx + hem, skirt_end, cx + hem * 0.8, skirt_end);
        pb.line_to(cx - hem * 0.8, skirt_end);
        pb.quad_to(cx - hem, skirt_end, cx - hem * 0.85, skirt_end - body_h * 0.05);
        pb.cubic_to(cx - shoulder * 0.6, neck + body_h * 0.35, cx - shoulder * 0.8, neck + body_h * 0.2, cx - shoulder * 0.55, neck);
        pb.close();
        if let Some(p) = pb.finish() {
            let mut fp = Paint::default();
            fp.anti_alias = true;
            fp.shader = LinearGradient::new(
                Point::from_xy(0.0, neck),
                Point::from_xy(0.0, skirt_end),
                vec![GradientStop::new(0.0, color(look.clothes, 1.0)), GradientStop::new(1.0, color(shade(look.clothes, 0.78), 1.0))],
                SpreadMode::Pad,
                Transform::identity(),
            )
            .unwrap_or(Shader::SolidColor(color(look.clothes, 1.0)));
            pm.fill_path(&p, &fp, FillRule::Winding, Transform::identity(), None);
            pm.stroke_path(&p, &paint(outline, 1.0), &Stroke { width: lw, line_join: LineJoin::Round, ..Default::default() }, Transform::identity(), None);
        }
        // white apron / collar
        let mut pb = PathBuilder::new();
        let aw = shoulder * 0.38;
        pb.move_to(cx - aw, neck + body_h * 0.18);
        pb.line_to(cx + aw, neck + body_h * 0.18);
        pb.line_to(cx + aw * 1.35, skirt_end - body_h * 0.06);
        pb.line_to(cx - aw * 1.35, skirt_end - body_h * 0.06);
        pb.close();
        fill_stroke(pm, pb, Rgba(250, 250, 250, 255), outline, lw * 0.8);
        let mut pb = PathBuilder::new();
        pb.move_to(cx - shoulder * 0.5, neck);
        pb.quad_to(cx, neck + body_h * 0.22, cx + shoulder * 0.5, neck);
        pb.close();
        fill_stroke(pm, pb, Rgba(250, 250, 250, 255), outline, lw * 0.8);
    }

    // ---- head ----
    draw_head(pm, look, expr, mouth, open, blink, cx, head_bottom, head, 1.0, false);

    // ---- accessory ----
    let st = |w: f32| Stroke { width: w, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
    let (eye_y, eye_x, eye_r) = (face_cy + ry * 0.02, rx * 0.38, rx * 0.24);
    match look.accessory {
        Accessory::Glasses | Accessory::Sunglasses => {
            let dark = look.accessory == Accessory::Sunglasses;
            for sd in [-1.0f32, 1.0] {
                if let Some(c) = PathBuilder::from_oval(Rect::from_xywh(cx + sd * eye_x - eye_r, eye_y - eye_r * 0.9, eye_r * 2.0, eye_r * 1.8).unwrap()) {
                    pm.fill_path(&c, &paint(if dark { Rgba(20, 20, 30, 255) } else { Rgba(200, 230, 255, 255) }, if dark { 0.88 } else { 0.18 }), FillRule::Winding, Transform::identity(), None);
                    pm.stroke_path(&c, &paint(Rgba(50, 40, 50, 255), 1.0), &st(lw * 1.6), Transform::identity(), None);
                }
                let mut pb = PathBuilder::new();
                pb.move_to(cx + sd * (eye_x + eye_r), eye_y);
                pb.line_to(cx + sd * rx * 0.95, eye_y - ry * 0.05);
                if let Some(p) = pb.finish() {
                    pm.stroke_path(&p, &paint(Rgba(50, 40, 50, 255), 1.0), &st(lw * 1.6), Transform::identity(), None);
                }
            }
            let mut pb = PathBuilder::new();
            pb.move_to(cx - eye_x + eye_r, eye_y - eye_r * 0.1);
            pb.quad_to(cx, eye_y - eye_r * 0.45, cx + eye_x - eye_r, eye_y - eye_r * 0.1);
            if let Some(p) = pb.finish() {
                pm.stroke_path(&p, &paint(Rgba(50, 40, 50, 255), 1.0), &st(lw * 1.6), Transform::identity(), None);
            }
        }
        Accessory::Hairpin => {
            for i in 0..2 {
                let (x, y) = (cx + rx * 0.52, face_cy - ry * (0.52 - 0.12 * i as f32));
                let mut pb = PathBuilder::new();
                pb.move_to(x - rx * 0.13, y + ry * 0.05);
                pb.line_to(x + rx * 0.13, y - ry * 0.05);
                if let Some(p) = pb.finish() {
                    pm.stroke_path(&p, &paint(outline, 1.0), &st(rx * 0.05 + lw * 1.6), Transform::identity(), None);
                    pm.stroke_path(&p, &paint(Rgba(255, 215, 70, 255), 1.0), &st(rx * 0.05), Transform::identity(), None);
                }
            }
        }
        Accessory::Headphones => {
            let mut pb = PathBuilder::new();
            pb.move_to(cx - rx * 1.0, face_cy);
            pb.cubic_to(cx - rx * 0.95, top - ry * 0.18, cx + rx * 0.95, top - ry * 0.18, cx + rx * 1.0, face_cy);
            if let Some(p) = pb.finish() {
                pm.stroke_path(&p, &paint(outline, 1.0), &st(rx * 0.09 + lw * 2.0), Transform::identity(), None);
                pm.stroke_path(&p, &paint(Rgba(70, 75, 90, 255), 1.0), &st(rx * 0.09), Transform::identity(), None);
            }
            for sd in [-1.0f32, 1.0] {
                let mut pb = PathBuilder::new();
                rounded_rect(&mut pb, Rect::from_xywh(cx + sd * rx * 1.0 - rx * 0.13, face_cy - ry * 0.2, rx * 0.26, ry * 0.44).unwrap(), rx * 0.1);
                fill_stroke(pm, pb, look.clothes, outline, lw);
            }
        }
        Accessory::Scarf => {
            let y = (head_bottom - ry * 0.1).min(bottom - ry * 0.16);
            let mut pb = PathBuilder::new();
            rounded_rect(&mut pb, Rect::from_xywh(cx + rx * 0.22, y, rx * 0.24, (ry * 0.5).min(bottom - y - lw).max(1.0)).unwrap(), rx * 0.05);
            fill_stroke(pm, pb, shade(look.clothes, 0.8), outline, lw);
            let mut pb = PathBuilder::new();
            rounded_rect(&mut pb, Rect::from_xywh(cx - rx * 0.66, y - ry * 0.1, rx * 1.32, ry * 0.24).unwrap(), ry * 0.12);
            fill_stroke(pm, pb, look.clothes, outline, lw);
        }
        Accessory::None => {}
    }

    // ---- headwear ----
    let ht = top - ry * 0.12;
    match look.hat {
        Hat::Witch => {
            let brim_y = ht + ry * 0.28;
            let hat_c = if look.accent.0 as u32 + look.accent.1 as u32 + look.accent.2 as u32 > 600 { Rgba(40, 40, 50, 255) } else { look.accent };
            // cone (slightly bent tip)
            let mut pb = PathBuilder::new();
            pb.move_to(cx - rx * 0.62, brim_y);
            pb.cubic_to(cx - rx * 0.4, ht - ry * 0.5, cx - rx * 0.05, ht - ry * 1.05, cx + rx * 0.45, ht - ry * 1.15);
            pb.cubic_to(cx + rx * 0.2, ht - ry * 0.8, cx + rx * 0.45, ht - ry * 0.2, cx + rx * 0.62, brim_y);
            pb.close();
            fill_stroke(pm, pb, hat_c, outline, lw);
            // band
            let mut pb = PathBuilder::new();
            pb.move_to(cx - rx * 0.6, brim_y - ry * 0.02);
            pb.line_to(cx + rx * 0.6, brim_y - ry * 0.02);
            pb.line_to(cx + rx * 0.52, brim_y - ry * 0.2);
            pb.line_to(cx - rx * 0.53, brim_y - ry * 0.2);
            pb.close();
            fill_stroke(pm, pb, Rgba(245, 245, 245, 255), outline, lw * 0.8);
            // brim
            if let Some(b) = PathBuilder::from_oval(Rect::from_xywh(cx - rx * 1.3, brim_y - ry * 0.12, rx * 2.6, ry * 0.3).unwrap()) {
                pm.fill_path(&b, &paint(shade(hat_c, 1.15), 1.0), FillRule::Winding, Transform::identity(), None);
                pm.stroke_path(&b, &paint(outline, 1.0), &Stroke { width: lw, ..Default::default() }, Transform::identity(), None);
            }
            // big bow on the side
            let (bx, by, bw) = (cx + rx * 0.35, brim_y - ry * 0.1, rx * 0.25);
            for sd in [-1.0f32, 1.0] {
                let mut pb = PathBuilder::new();
                pb.move_to(bx, by);
                pb.cubic_to(bx + sd * bw * 0.4, by - bw * 0.7, bx + sd * bw, by - bw * 0.5, bx + sd * bw, by);
                pb.cubic_to(bx + sd * bw, by + bw * 0.5, bx + sd * bw * 0.4, by + bw * 0.6, bx, by);
                pb.close();
                fill_stroke(pm, pb, Rgba(250, 250, 250, 255), outline, lw * 0.8);
            }
        }
        Hat::CatEars => {
            for sd in [-1.0f32, 1.0] {
                let bx = cx + sd * rx * 0.55;
                let by = ht + ry * 0.2;
                let mut pb = PathBuilder::new();
                pb.move_to(bx - rx * 0.25, by + ry * 0.05);
                pb.line_to(bx + sd * rx * 0.12, by - ry * 0.55);
                pb.line_to(bx + rx * 0.25, by + ry * 0.02);
                pb.close();
                fill_stroke(pm, pb, look.hair, outline, lw);
                let mut pb = PathBuilder::new();
                pb.move_to(bx - rx * 0.13, by);
                pb.line_to(bx + sd * rx * 0.08, by - ry * 0.35);
                pb.line_to(bx + rx * 0.13, by);
                pb.close();
                if let Some(p) = pb.finish() {
                    pm.fill_path(&p, &paint(Rgba(255, 170, 185, 255), 1.0), FillRule::Winding, Transform::identity(), None);
                }
            }
        }
        Hat::Headband => {
            let mut pb = PathBuilder::new();
            pb.move_to(cx - rx * 0.98, face_cy - ry * 0.38);
            pb.cubic_to(cx - rx * 0.9, ht - ry * 0.02, cx + rx * 0.9, ht - ry * 0.02, cx + rx * 0.98, face_cy - ry * 0.38);
            if let Some(p) = pb.finish() {
                let st = Stroke { width: ry * 0.1, line_cap: LineCap::Round, ..Default::default() };
                pm.stroke_path(&p, &paint(outline, 1.0), &Stroke { width: ry * 0.1 + lw * 2.0, line_cap: LineCap::Round, ..Default::default() }, Transform::identity(), None);
                pm.stroke_path(&p, &paint(look.accent, 1.0), &st, Transform::identity(), None);
            }
        }
        Hat::Ribbon | Hat::None => {}
    }
}

/// Preview of a built-in character look (character dialog). Transparent background.
pub fn builtin_preview(look: &BuiltinLook, expr: Expression, w: u32, h: u32) -> Pixmap {
    let mut pm = Pixmap::new(w.max(8), h.max(8)).unwrap();
    // fit the 1.4 × 1.75 sprite box into w × h
    let size = (w as f32 / 1.4).min(h as f32 / 1.75) * 0.95;
    draw_builtin(&mut pm, look, expr, 'a', 0.0, false, w as f32 / 2.0, h as f32 - size * 0.04, size);
    pm
}

/// Convert a tiny-skia pixmap (premultiplied RGBA) to straight RGBA bytes.
pub fn to_rgba(pm: &Pixmap) -> Vec<u8> {
    let mut out = Vec::with_capacity(pm.data().len());
    for px in pm.pixels() {
        let c = px.demultiply();
        out.extend_from_slice(&[c.red(), c.green(), c.blue(), c.alpha()]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subtitle_fades_out_after_line() {
        let r = Renderer::new();
        if r.fonts.main.is_none() {
            return;
        }
        let mut p = Project::new("t");
        p.characters.iter_mut().for_each(|c| c.side = Side::Hidden);
        p.settings.background = Background::Color { color: Rgba::BLACK };
        p.items.push(Item::new(
            layers::LINE,
            0.0,
            1.0,
            ItemKind::Line(Line { character: "reimu".into(), text: "テスト".into(), reading: None, expression: Expression::Normal, speed: None, pitch: None, volume: None, emphasis: vec![] }),
        ));
        let v = HashMap::new();
        let ctx = FrameContext { project: &p, voices: &v };
        let lit = |t: f64| r.render(&ctx, t, 320, 180).pixels().iter().filter(|px| px.red() > 128).count();
        let during = lit(0.5);
        let early_exit = lit(1.0 + SUBTITLE_EXIT * 0.3);
        let late_exit = lit(1.0 + SUBTITLE_EXIT * 0.9);
        let after = lit(1.0 + SUBTITLE_EXIT + 0.05);
        assert!(during > 50, "{during}");
        assert!(early_exit > 0 && early_exit <= during, "{early_exit}");
        assert!(late_exit < early_exit, "{late_exit} {early_exit}");
        assert_eq!(after, 0);
    }

    #[test]
    fn text_cache_reuses_patches() {
        let r = Renderer::new();
        if r.fonts.main.is_none() {
            return;
        }
        let mut pm = Pixmap::new(200, 80).unwrap();
        let t0 = std::time::Instant::now();
        r.draw_text_block(&mut pm, &["キャッシュ".into()], (100.0, 40.0), 30.0, &|_| Rgba::WHITE, Rgba::BLACK, 6.0, 1.0, None);
        let first = t0.elapsed();
        let t1 = std::time::Instant::now();
        for _ in 0..10 {
            r.draw_text_block(&mut pm, &["キャッシュ".into()], (100.0, 40.0), 30.0, &|_| Rgba::WHITE, Rgba::BLACK, 6.0, 1.0, None);
        }
        let ten_cached = t1.elapsed();
        assert_eq!(r.text_cache.lock().unwrap().map.len(), 1);
        assert!(ten_cached < first * 10, "{first:?} {ten_cached:?}");
    }

    #[test]
    fn wrap_respects_kinsoku() {
        let l = wrap_text("あいうえおかきくけこ、さしすせそ", 10);
        assert!(l.iter().all(|x| !x.starts_with('、')), "{l:?}");
        assert_eq!(l.concat(), "あいうえおかきくけこ、さしすせそ");
        assert_eq!(wrap_text("短い", 10), vec!["短い"]);
    }

    #[test]
    fn blink_is_rare_and_deterministic() {
        let n = (0..1000).filter(|i| blinking("a", *i as f64 * 0.03)).count();
        assert!(n > 5 && n < 120, "{n}");
        assert_eq!(blinking("a", 1.234), blinking("a", 1.234));
    }

    #[test]
    fn renders_frame_with_characters() {
        let r = Renderer::new();
        let mut p = Project::new("t");
        p.items.push(Item::new(layers::TELOP, 0.0, 2.0, ItemKind::Telop { text: "テスト".into(), style: TelopStyle::default() }));
        let voices = HashMap::new();
        let pm = r.render(&FrameContext { project: &p, voices: &voices }, 0.5, 320, 180);
        assert_eq!(pm.width(), 320);
        // character area (bottom-right) should differ from plain background
        let px = pm.pixel(320 - 40, 140).unwrap();
        let bg = pm.pixel(160, 10).unwrap();
        assert_ne!((px.red(), px.green(), px.blue()), (bg.red(), bg.green(), bg.blue()));
    }
}

#[cfg(test)]
mod builtin_look_tests {
    use super::*;

    fn look(body: BodyType, hairstyle: HairStyle, hat: Hat) -> BuiltinLook {
        BuiltinLook { hair: Rgba(250, 215, 90, 255), accent: Rgba(30, 30, 40, 255), skin: Rgba(255, 228, 205, 255), body, hairstyle, hat, clothes: Rgba(30, 30, 40, 255), eyes: Eyes::Round, accessory: Accessory::None }
    }

    #[test]
    fn every_combination_draws_inside_the_sprite() {
        let size = 200.0;
        for &b in BodyType::ALL {
            for &h in HairStyle::ALL {
                for &hat in Hat::ALL {
                    for e in [Expression::Normal, Expression::Surprised, Expression::Happy] {
                        let (sw, sh) = ((size * 1.4) as u32, (size * 1.75) as u32);
                        let mut pm = Pixmap::new(sw, sh).unwrap();
                        draw_builtin(&mut pm, &look(b, h, hat), e, 'a', 0.6, false, sw as f32 / 2.0, sh as f32 - size * 0.02, size);
                        let drawn = pm.pixels().iter().filter(|p| p.alpha() > 0).count();
                        assert!(drawn > 5000, "{b:?} {h:?} {hat:?} drew nothing");
                        // nothing touches the top edge (hat would be clipped)
                        let top_row = pm.pixels()[..sw as usize].iter().filter(|p| p.alpha() > 0).count();
                        assert_eq!(top_row, 0, "{b:?} {h:?} {hat:?} clipped at the top");
                    }
                }
            }
        }
    }

    /// `YK_GALLERY=out.png cargo test gallery -- --ignored` writes a contact sheet for eyeballing.
    #[test]
    #[ignore]
    fn gallery() {
        let Ok(path) = std::env::var("YK_GALLERY") else { return };
        let size = 160.0;
        let (cw, ch) = ((size * 1.4) as u32, (size * 1.75) as u32);
        let combos: Vec<(BodyType, HairStyle, Hat, Expression, Rgba, Rgba)> = vec![
            (BodyType::Manju, HairStyle::Bob, Hat::Ribbon, Expression::Normal, Rgba(70, 40, 30, 255), Rgba(220, 30, 50, 255)),
            (BodyType::Manju, HairStyle::Long, Hat::Witch, Expression::Smug, Rgba(250, 215, 90, 255), Rgba(30, 30, 40, 255)),
            (BodyType::Chibi, HairStyle::Twintail, Hat::CatEars, Expression::Happy, Rgba(120, 170, 230, 255), Rgba(80, 120, 220, 255)),
            (BodyType::Chibi, HairStyle::Ponytail, Hat::Headband, Expression::Surprised, Rgba(60, 60, 70, 255), Rgba(40, 150, 90, 255)),
            (BodyType::Tall, HairStyle::Long, Hat::Witch, Expression::Angry, Rgba(250, 215, 90, 255), Rgba(30, 30, 40, 255)),
            (BodyType::Tall, HairStyle::Short, Hat::None, Expression::Sad, Rgba(110, 70, 40, 255), Rgba(230, 120, 40, 255)),
        ];
        let mut sheet = Pixmap::new(cw * combos.len() as u32, ch).unwrap();
        sheet.fill(Color::from_rgba8(200, 220, 240, 255));
        let ex = [(Eyes::Round, Accessory::None), (Eyes::Sharp, Accessory::Glasses), (Eyes::Star, Accessory::Headphones), (Eyes::Big, Accessory::Scarf), (Eyes::Sharp, Accessory::Sunglasses), (Eyes::Sleepy, Accessory::Hairpin)];
        for (i, (b, h, hat, e, hair, acc)) in combos.into_iter().enumerate() {
            let l = BuiltinLook { hair, accent: acc, skin: Rgba(255, 228, 205, 255), body: b, hairstyle: h, hat, clothes: Rgba(70, 110, 200, 255), eyes: ex[i].0, accessory: ex[i].1 };
            draw_builtin(&mut sheet, &l, e, 'a', 0.5, false, cw as f32 * (i as f32 + 0.5), ch as f32 - size * 0.02, size);
        }
        sheet.save_png(path).unwrap();
    }
}
