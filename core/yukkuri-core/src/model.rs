//! Project data model. Everything the editor shows lives here and is (de)serialized as JSON.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const PROJECT_FORMAT_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Rgba(pub u8, pub u8, pub u8, pub u8);

impl Rgba {
    pub const WHITE: Rgba = Rgba(255, 255, 255, 255);
    pub const BLACK: Rgba = Rgba(0, 0, 0, 255);

    pub fn parse(s: &str) -> Option<Rgba> {
        let h = s.trim().trim_start_matches('#');
        let v = |i: usize| u8::from_str_radix(h.get(i..i + 2)?, 16).ok();
        match h.len() {
            6 => Some(Rgba(v(0)?, v(2)?, v(4)?, 255)),
            8 => Some(Rgba(v(0)?, v(2)?, v(4)?, v(6)?)),
            3 => {
                let c = |i: usize| u8::from_str_radix(&h[i..i + 1], 16).ok().map(|x| x * 17);
                Some(Rgba(c(0)?, c(1)?, c(2)?, 255))
            }
            _ => None,
        }
    }

    pub fn hex(&self) -> String {
        if self.3 == 255 {
            format!("#{:02x}{:02x}{:02x}", self.0, self.1, self.2)
        } else {
            format!("#{:02x}{:02x}{:02x}{:02x}", self.0, self.1, self.2, self.3)
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VideoSettings {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub background: Background,
    /// Silence between consecutive lines, seconds.
    pub line_gap: f64,
    /// Target integrated loudness for export (LUFS).
    pub target_lufs: f64,
    /// Duck BGM while someone speaks (0 = off, 1 = full mute).
    pub ducking: f64,
    pub subtitle: SubtitleStyle,
    /// Fixed video length (seconds). None = the video ends where the last element ends.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_lock: Option<f64>,
}

impl Default for VideoSettings {
    fn default() -> Self {
        VideoSettings {
            width: 1920,
            height: 1080,
            fps: 60,
            background: Background::Gradient { top: Rgba(40, 60, 120, 255), bottom: Rgba(12, 16, 40, 255) },
            line_gap: 0.25,
            target_lufs: -14.0,
            ducking: 0.6,
            subtitle: SubtitleStyle::default(),
            end_lock: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Background {
    Color { color: Rgba },
    Gradient { top: Rgba, bottom: Rgba },
    Image { path: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SubtitleStyle {
    /// Font size relative to video height.
    pub size: f32,
    pub box_color: Rgba,
    pub outline_width: f32,
    /// Max characters per line before auto wrap.
    pub max_chars: usize,
    /// Karaoke style progressive reveal.
    pub karaoke: bool,
    /// "rounded" | "band" | "none"
    pub box_style: String,
    /// Second (outer) outline; width 0 = off. Relative to video height.
    pub outline2_color: Rgba,
    pub outline2_width: f32,
    /// Drop shadow offset relative to video height (0 = off).
    pub shadow: f32,
    /// Line height multiplier.
    pub line_spacing: f32,
    /// Show `{漢字|よみ}` readings as ruby above the text.
    pub ruby: bool,
    /// Distance of the subtitle from the bottom edge (relative to height).
    pub bottom: f32,
    /// Optional font file (TTF/OTF/TTC) for subtitles.
    pub font: Option<String>,
    /// Show the speaker's name tag above the subtitle.
    pub show_name: bool,
}

impl Default for SubtitleStyle {
    fn default() -> Self {
        SubtitleStyle {
            size: 0.055,
            box_color: Rgba(0, 0, 0, 150),
            outline_width: 0.006,
            max_chars: 26,
            karaoke: false,
            box_style: "rounded".into(),
            outline2_color: Rgba(255, 255, 255, 255),
            outline2_width: 0.0,
            shadow: 0.0,
            line_spacing: 1.25,
            ruby: false,
            bottom: 0.03,
            font: None,
            show_name: true,
        }
    }
}

impl SubtitleStyle {
    /// Named presets shown in the UI.
    pub fn preset(name: &str) -> SubtitleStyle {
        let d = SubtitleStyle::default();
        match name {
            "yukkuri" => SubtitleStyle { box_style: "none".into(), outline_width: 0.007, outline2_width: 0.004, outline2_color: Rgba::WHITE, shadow: 0.004, ..d },
            "band" => SubtitleStyle { box_style: "band".into(), box_color: Rgba(10, 10, 20, 190), ..d },
            "news" => SubtitleStyle { box_style: "band".into(), box_color: Rgba(20, 40, 120, 220), outline_width: 0.004, size: 0.05, ..d },
            "minimal" => SubtitleStyle { box_style: "none".into(), outline_width: 0.005, shadow: 0.003, ..d },
            _ => d,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VoiceEngineKind {
    /// Real yukkuri voice through the BouyomiChan plugin (AquesTalk inside BouyomiChan).
    Bouyomi,
    /// VOICEVOX / compatible HTTP engine.
    Voicevox,
    /// Built-in formant synthesizer (always available).
    Builtin,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VoiceSpec {
    pub engine: VoiceEngineKind,
    /// Bouyomi: "f1","f2","m1","m2","r1","dvd","imd1","jgr","aq_robo" ... ; Voicevox: speaker id.
    pub voice: String,
    /// 50..300, 100 = normal.
    pub speed: u32,
    /// 50..200, 100 = normal.
    pub pitch: u32,
    /// 0..200, 100 = normal.
    pub volume: u32,
}

impl Default for VoiceSpec {
    fn default() -> Self {
        VoiceSpec { engine: VoiceEngineKind::Bouyomi, voice: "f1".into(), speed: 100, pitch: 100, volume: 100 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Left,
    Right,
    Center,
    Hidden,
}

/// Body template of the built-in character.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BodyType {
    /// Head only ("yukkuri" manju)
    #[default]
    Manju,
    /// Big head, small body
    Chibi,
    /// Two-heads-tall
    Tall,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HairStyle {
    #[default]
    Bob,
    Long,
    Twintail,
    Ponytail,
    Short,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Hat {
    #[default]
    Ribbon,
    Witch,
    CatEars,
    Headband,
    None,
}

macro_rules! names {
    ($t:ty { $($v:ident = $n:literal / $l:literal),* $(,)? }) => {
        impl $t {
            pub const ALL: &'static [$t] = &[$(<$t>::$v),*];
            pub fn name(self) -> &'static str { match self { $(<$t>::$v => $n),* } }
            pub fn label(self) -> &'static str { match self { $(<$t>::$v => $l),* } }
            pub fn parse(s: &str) -> Option<$t> { match s { $($n => Some(<$t>::$v),)* _ => None } }
        }
    };
}
names!(BodyType { Manju = "manju" / "ゆっくり（頭だけ）", Chibi = "chibi" / "ちびキャラ", Tall = "tall" / "2頭身" });
names!(HairStyle { Bob = "bob" / "ボブ", Long = "long" / "ロング", Twintail = "twintail" / "ツインテール", Ponytail = "ponytail" / "ポニーテール", Short = "short" / "ショート" });
names!(Hat { Ribbon = "ribbon" / "リボン", Witch = "witch" / "魔女帽子", CatEars = "cat_ears" / "ネコ耳", Headband = "headband" / "カチューシャ", None = "none" / "なし" });

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Appearance {
    /// Procedurally drawn original round character.
    Builtin {
        hair: Rgba,
        accent: Rgba,
        skin: Rgba,
        #[serde(default)]
        body: BodyType,
        #[serde(default)]
        hairstyle: HairStyle,
        #[serde(default)]
        hat: Hat,
    },
    /// User supplied images: `dir/base.png`, `dir/eyes_open.png`, `dir/eyes_closed.png`,
    /// `dir/mouth_{a,i,u,e,o,n}.png`, optional `dir/<expression>/...` overrides.
    Images { dir: String },
    /// Parts-based portrait (YMM4 / "kitsune" style folder): sub folders such as
    /// `後` `体` `顔` `髪` `眉` `目` `口` `他` with PNG parts. In `目` and `口` the base frame is
    /// `00.png` (or the first file) and `00a.png`, `00b.png`... are the blink / mouth-open frames.
    Parts { dir: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Character {
    pub id: String,
    pub name: String,
    pub voice: VoiceSpec,
    pub appearance: Appearance,
    pub side: Side,
    /// Subtitle text color.
    pub color: Rgba,
    /// Subtitle outline color.
    pub outline: Rgba,
    /// Character scale relative to video height.
    pub scale: f32,
}

impl Character {
    pub fn preset_a() -> Character {
        Character {
            id: "reimu".into(),
            name: "霊夢".into(),
            voice: VoiceSpec { voice: "f1".into(), ..Default::default() },
            appearance: Appearance::Builtin { hair: Rgba(70, 40, 30, 255), accent: Rgba(220, 30, 50, 255), skin: Rgba(255, 228, 205, 255), body: BodyType::Manju, hairstyle: HairStyle::Bob, hat: Hat::Ribbon },
            side: Side::Right,
            color: Rgba(255, 255, 255, 255),
            outline: Rgba(200, 20, 40, 255),
            scale: 0.42,
        }
    }

    pub fn preset_b() -> Character {
        Character {
            id: "marisa".into(),
            name: "魔理沙".into(),
            voice: VoiceSpec { voice: "f1".into(), pitch: 92, speed: 105, ..Default::default() },
            appearance: Appearance::Builtin { hair: Rgba(250, 215, 90, 255), accent: Rgba(30, 30, 40, 255), skin: Rgba(255, 228, 205, 255), body: BodyType::Manju, hairstyle: HairStyle::Long, hat: Hat::Witch },
            side: Side::Left,
            color: Rgba(255, 220, 50, 255),
            outline: Rgba(60, 40, 0, 255),
            scale: 0.42,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Expression {
    #[default]
    Normal,
    Happy,
    Angry,
    Sad,
    Surprised,
    Smug,
}

impl Expression {
    pub const ALL: [Expression; 6] =
        [Expression::Normal, Expression::Happy, Expression::Angry, Expression::Sad, Expression::Surprised, Expression::Smug];

    pub fn name(&self) -> &'static str {
        match self {
            Expression::Normal => "normal",
            Expression::Happy => "happy",
            Expression::Angry => "angry",
            Expression::Sad => "sad",
            Expression::Surprised => "surprised",
            Expression::Smug => "smug",
        }
    }

    pub fn parse(s: &str) -> Option<Expression> {
        Some(match s.trim() {
            "normal" | "通常" | "普通" => Expression::Normal,
            "happy" | "笑顔" | "喜" => Expression::Happy,
            "angry" | "怒" | "怒り" => Expression::Angry,
            "sad" | "悲" | "悲しみ" => Expression::Sad,
            "surprised" | "驚" | "驚き" => Expression::Surprised,
            "smug" | "ドヤ" | "どや" => Expression::Smug,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Anim {
    #[default]
    None,
    Fade,
    Pop,
    SlideLeft,
    SlideRight,
    SlideUp,
    Shake,
}

impl Anim {
    pub fn parse(s: &str) -> Option<Anim> {
        Some(match s {
            "none" => Anim::None,
            "fade" => Anim::Fade,
            "pop" => Anim::Pop,
            "slide_left" => Anim::SlideLeft,
            "slide_right" => Anim::SlideRight,
            "slide_up" => Anim::SlideUp,
            "shake" => Anim::Shake,
            _ => return None,
        })
    }
    pub fn name(&self) -> &'static str {
        match self {
            Anim::None => "none",
            Anim::Fade => "fade",
            Anim::Pop => "pop",
            Anim::SlideLeft => "slide_left",
            Anim::SlideRight => "slide_right",
            Anim::SlideUp => "slide_up",
            Anim::Shake => "shake",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Line {
    pub character: String,
    pub text: String,
    /// Optional explicit reading (hiragana) for the whole line.
    pub reading: Option<String>,
    pub expression: Expression,
    /// Per-line voice overrides (None = character default).
    pub speed: Option<u32>,
    pub pitch: Option<u32>,
    pub volume: Option<u32>,
    /// Words to emphasise in the subtitle.
    pub emphasis: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TelopStyle {
    pub color: Rgba,
    pub outline: Rgba,
    pub size: f32,
    /// Normalized position (0..1).
    pub x: f32,
    pub y: f32,
}

impl Default for TelopStyle {
    fn default() -> Self {
        TelopStyle { color: Rgba(255, 240, 80, 255), outline: Rgba(30, 20, 0, 255), size: 0.08, x: 0.5, y: 0.18 }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ItemKind {
    Line(Line),
    Telop { text: String, style: TelopStyle },
    Image { path: String, x: f32, y: f32, scale: f32 },
    Background { background: Background },
    Bgm { path: String, volume: f32 },
    Se { path: String, volume: f32 },
    /// Scene marker: title shown as chapter, triggers a transition.
    Scene { title: String, transition: Anim },
    /// Video clip (decoded with FFmpeg). `trim` = start offset inside the source (s).
    Video { path: String, x: f32, y: f32, scale: f32, trim: f64, speed: f32, volume: f32 },
    /// Show / hide a character's portrait from this point on (voice and subtitles keep working).
    Visibility { character: String, visible: bool },
    /// Screen effect over the whole frame while active.
    Effect { effect: EffectKind, strength: f32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EffectKind {
    Shake,
    Zoom,
    FocusLines,
    Flash,
    Blur,
    Grayscale,
    Sepia,
    Warm,
    Cool,
    Vignette,
}

impl EffectKind {
    pub const ALL: [EffectKind; 10] = [
        EffectKind::Shake,
        EffectKind::Zoom,
        EffectKind::FocusLines,
        EffectKind::Flash,
        EffectKind::Blur,
        EffectKind::Grayscale,
        EffectKind::Sepia,
        EffectKind::Warm,
        EffectKind::Cool,
        EffectKind::Vignette,
    ];
    pub fn name(&self) -> &'static str {
        match self {
            EffectKind::Shake => "shake",
            EffectKind::Zoom => "zoom",
            EffectKind::FocusLines => "focus_lines",
            EffectKind::Flash => "flash",
            EffectKind::Blur => "blur",
            EffectKind::Grayscale => "grayscale",
            EffectKind::Sepia => "sepia",
            EffectKind::Warm => "warm",
            EffectKind::Cool => "cool",
            EffectKind::Vignette => "vignette",
        }
    }
    pub fn parse(s: &str) -> Option<EffectKind> {
        EffectKind::ALL.iter().copied().find(|e| e.name() == s)
    }
    pub fn label(&self) -> &'static str {
        match self {
            EffectKind::Shake => "揺れ",
            EffectKind::Zoom => "ズーム",
            EffectKind::FocusLines => "集中線",
            EffectKind::Flash => "フラッシュ",
            EffectKind::Blur => "ぼかし",
            EffectKind::Grayscale => "モノクロ",
            EffectKind::Sepia => "セピア",
            EffectKind::Warm => "暖色",
            EffectKind::Cool => "寒色",
            EffectKind::Vignette => "周辺減光",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub id: String,
    pub layer: u32,
    /// Start time in seconds.
    pub start: f64,
    /// Duration in seconds.
    pub duration: f64,
    pub anim_in: Anim,
    pub anim_out: Anim,
    pub kind: ItemKind,
    /// Keyframe animation (times relative to the item start). Applies to images, videos and telops.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keyframes: Vec<Keyframe>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Ease {
    #[default]
    Linear,
    EaseIn,
    EaseOut,
    EaseInOut,
    Back,
    Bounce,
    Step,
}

impl Ease {
    pub fn parse(s: &str) -> Option<Ease> {
        Some(match s {
            "linear" => Ease::Linear,
            "ease_in" | "in" => Ease::EaseIn,
            "ease_out" | "out" => Ease::EaseOut,
            "ease_in_out" | "in_out" | "smooth" => Ease::EaseInOut,
            "back" => Ease::Back,
            "bounce" => Ease::Bounce,
            "step" => Ease::Step,
            _ => return None,
        })
    }
    pub fn name(&self) -> &'static str {
        match self {
            Ease::Linear => "linear",
            Ease::EaseIn => "ease_in",
            Ease::EaseOut => "ease_out",
            Ease::EaseInOut => "ease_in_out",
            Ease::Back => "back",
            Ease::Bounce => "bounce",
            Ease::Step => "step",
        }
    }
    /// Map linear progress 0..1 to eased progress.
    pub fn apply(&self, x: f32) -> f32 {
        let x = x.clamp(0.0, 1.0);
        match self {
            Ease::Linear => x,
            Ease::EaseIn => x * x * x,
            Ease::EaseOut => 1.0 - (1.0 - x).powi(3),
            Ease::EaseInOut => {
                if x < 0.5 {
                    4.0 * x * x * x
                } else {
                    1.0 - (-2.0 * x + 2.0).powi(3) / 2.0
                }
            }
            Ease::Back => {
                let (c1, c3) = (1.70158f32, 2.70158f32);
                1.0 + c3 * (x - 1.0).powi(3) + c1 * (x - 1.0).powi(2)
            }
            Ease::Bounce => {
                let (n, d) = (7.5625f32, 2.75f32);
                if x < 1.0 / d {
                    n * x * x
                } else if x < 2.0 / d {
                    let x = x - 1.5 / d;
                    n * x * x + 0.75
                } else if x < 2.5 / d {
                    let x = x - 2.25 / d;
                    n * x * x + 0.9375
                } else {
                    let x = x - 2.625 / d;
                    n * x * x + 0.984375
                }
            }
            Ease::Step => {
                if x < 1.0 {
                    0.0
                } else {
                    1.0
                }
            }
        }
    }
}

/// One keyframe. Position is normalized (0..1 of the frame), scale is a multiplier of the item's own
/// size, rotation in degrees, opacity 0..1. `ease` shapes the segment that *ends* at this keyframe.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Keyframe {
    pub t: f64,
    pub x: f32,
    pub y: f32,
    pub scale: f32,
    pub rotation: f32,
    pub opacity: f32,
    #[serde(default)]
    pub ease: Ease,
}

/// Interpolated transform at item-local time `lt`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct KfTransform {
    pub x: f32,
    pub y: f32,
    pub scale: f32,
    pub rotation: f32,
    pub opacity: f32,
}

pub fn sample_keyframes(kfs: &[Keyframe], lt: f64) -> Option<KfTransform> {
    let first = kfs.first()?;
    let tf = |k: &Keyframe| KfTransform { x: k.x, y: k.y, scale: k.scale, rotation: k.rotation, opacity: k.opacity };
    if lt <= first.t {
        return Some(tf(first));
    }
    for w in kfs.windows(2) {
        let (a, b) = (&w[0], &w[1]);
        if lt <= b.t {
            let span = (b.t - a.t).max(1e-9);
            let e = b.ease.apply(((lt - a.t) / span) as f32);
            let l = |p: f32, q: f32| p + (q - p) * e;
            return Some(KfTransform { x: l(a.x, b.x), y: l(a.y, b.y), scale: l(a.scale, b.scale), rotation: l(a.rotation, b.rotation), opacity: l(a.opacity, b.opacity).clamp(0.0, 1.0) });
        }
    }
    Some(tf(kfs.last().unwrap()))
}

impl Item {
    pub fn new(layer: u32, start: f64, duration: f64, kind: ItemKind) -> Item {
        Item { id: Uuid::new_v4().to_string(), layer, start, duration, anim_in: Anim::None, anim_out: Anim::None, kind, keyframes: vec![] }
    }

    /// Keyframed transform at absolute time `t` (None when the item has no keyframes).
    pub fn transform_at(&self, t: f64) -> Option<KfTransform> {
        sample_keyframes(&self.keyframes, t - self.start)
    }

    /// Base position / size of a visual item (x, y, size) — used for keyframe defaults and hit testing.
    pub fn base_xy(&self) -> Option<(f32, f32)> {
        match &self.kind {
            ItemKind::Image { x, y, .. } | ItemKind::Video { x, y, .. } => Some((*x, *y)),
            ItemKind::Telop { style, .. } => Some((style.x, style.y)),
            _ => None,
        }
    }
    pub fn end(&self) -> f64 {
        self.start + self.duration
    }

    /// Clamp timing/geometry to valid ranges (used for every item entering the project).
    pub fn sanitize(&mut self) {
        let fix = |v: f64, lo: f64, hi: f64, d: f64| if v.is_finite() { v.clamp(lo, hi) } else { d };
        self.start = fix(self.start, 0.0, 24.0 * 3600.0, 0.0);
        self.duration = fix(self.duration, 0.05, 24.0 * 3600.0, 1.0);
        self.layer = self.layer.min(64);
        let f32fix = |v: f32, lo: f32, hi: f32, d: f32| if v.is_finite() { v.clamp(lo, hi) } else { d };
        match &mut self.kind {
            ItemKind::Image { x, y, scale, .. } => {
                *x = f32fix(*x, -2.0, 3.0, 0.5);
                *y = f32fix(*y, -2.0, 3.0, 0.5);
                *scale = f32fix(*scale, 0.01, 10.0, 0.5);
            }
            ItemKind::Video { x, y, scale, trim, speed, volume, .. } => {
                *x = f32fix(*x, -2.0, 3.0, 0.5);
                *y = f32fix(*y, -2.0, 3.0, 0.5);
                *scale = f32fix(*scale, 0.01, 10.0, 0.6);
                *trim = fix(*trim, 0.0, 24.0 * 3600.0, 0.0);
                *speed = f32fix(*speed, 0.25, 4.0, 1.0);
                *volume = f32fix(*volume, 0.0, 4.0, 1.0);
            }
            ItemKind::Bgm { volume, .. } | ItemKind::Se { volume, .. } => *volume = f32fix(*volume, 0.0, 4.0, 1.0),
            ItemKind::Line(l) => {
                l.speed = l.speed.map(|v| v.clamp(50, 300));
                l.pitch = l.pitch.map(|v| v.clamp(50, 200));
                l.volume = l.volume.map(|v| v.min(200));
            }
            ItemKind::Telop { style, .. } => {
                style.size = f32fix(style.size, 0.005, 1.0, 0.08);
                style.x = f32fix(style.x, -1.0, 2.0, 0.5);
                style.y = f32fix(style.y, -1.0, 2.0, 0.18);
            }
            ItemKind::Effect { strength, .. } => *strength = f32fix(*strength, 0.0, 1.0, 0.5),
            _ => {}
        }
        if self.base_xy().is_none() {
            self.keyframes.clear();
        }
        let dur = self.duration;
        for k in self.keyframes.iter_mut() {
            k.t = fix(k.t, 0.0, dur, 0.0);
            k.x = f32fix(k.x, -2.0, 3.0, 0.5);
            k.y = f32fix(k.y, -2.0, 3.0, 0.5);
            k.scale = f32fix(k.scale, 0.0, 20.0, 1.0);
            k.rotation = f32fix(k.rotation, -3600.0, 3600.0, 0.0);
            k.opacity = f32fix(k.opacity, 0.0, 1.0, 1.0);
        }
        self.keyframes.sort_by(|a, b| a.t.total_cmp(&b.t));
        self.keyframes.dedup_by(|a, b| (a.t - b.t).abs() < 1e-3);
        self.keyframes.truncate(256);
    }
    pub fn active(&self, t: f64) -> bool {
        t >= self.start && t < self.end()
    }
    pub fn as_line(&self) -> Option<&Line> {
        match &self.kind {
            ItemKind::Line(l) => Some(l),
            _ => None,
        }
    }
}

/// Default layer assignments (mirrors the YMM4 habit of fixed lanes).
pub mod layers {
    pub const BACKGROUND: u32 = 0;
    pub const IMAGE: u32 = 1;
    pub const LINE: u32 = 2;
    pub const TELOP: u32 = 3;
    pub const SCENE: u32 = 4;
    pub const BGM: u32 = 5;
    pub const SE: u32 = 6;
    pub const VIDEO: u32 = 7;
    pub const EFFECT: u32 = 8;
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub format_version: u32,
    pub id: String,
    pub name: String,
    pub settings: VideoSettings,
    pub characters: Vec<Character>,
    pub items: Vec<Item>,
    /// AI co-creation conversation (kept with the project).
    #[serde(default)]
    pub ai_history: Vec<AiTurn>,
    /// Thumbnail design (YouTube style).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail: Option<ThumbSpec>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ThumbSpec {
    /// Frame used as the backdrop.
    pub t: f64,
    pub title: String,
    pub sub: String,
    pub title_color: Rgba,
    pub outline: Rgba,
    pub sub_band: Rgba,
    /// "left" | "right" | "center": where the big title sits.
    pub layout: String,
    /// Characters drawn large in front.
    pub characters: Vec<String>,
    pub expression: Expression,
    /// 0..1 darkening of the backdrop.
    pub darken: f32,
    /// Title tilt in degrees.
    pub tilt: f32,
}

impl Default for ThumbSpec {
    fn default() -> Self {
        ThumbSpec {
            t: 0.0,
            title: String::new(),
            sub: String::new(),
            title_color: Rgba(255, 236, 60, 255),
            outline: Rgba(20, 10, 0, 255),
            sub_band: Rgba(220, 30, 60, 235),
            layout: "left".into(),
            characters: vec![],
            expression: Expression::Surprised,
            darken: 0.35,
            tilt: -4.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AiTurn {
    pub role: String,
    pub content: String,
}

impl Default for Project {
    fn default() -> Self {
        Project::new("新しいプロジェクト")
    }
}

impl Project {
    pub fn new(name: &str) -> Project {
        Project {
            format_version: PROJECT_FORMAT_VERSION,
            id: Uuid::new_v4().to_string(),
            name: name.into(),
            settings: VideoSettings::default(),
            characters: vec![Character::preset_a(), Character::preset_b()],
            items: vec![],
            ai_history: vec![],
            thumbnail: None,
        }
    }

    /// Is the character's portrait visible at time t (Side::Hidden or a Visibility item)?
    pub fn character_visible(&self, id: &str, t: f64) -> bool {
        let Some(c) = self.character(id) else { return false };
        let mut visible = c.side != Side::Hidden;
        let mut best = f64::NEG_INFINITY;
        for it in &self.items {
            if let ItemKind::Visibility { character, visible: v } = &it.kind {
                if character == id && it.start <= t && it.start >= best {
                    best = it.start;
                    visible = *v;
                }
            }
        }
        visible
    }

    pub fn character(&self, id: &str) -> Option<&Character> {
        self.characters.iter().find(|c| c.id == id)
    }

    pub fn item(&self, id: &str) -> Option<&Item> {
        self.items.iter().find(|i| i.id == id)
    }

    pub fn item_mut(&mut self, id: &str) -> Option<&mut Item> {
        self.items.iter_mut().find(|i| i.id == id)
    }

    /// Where the content ends (every element that has a meaningful length).
    pub fn content_end(&self) -> f64 {
        self.items
            .iter()
            .filter(|i| !matches!(i.kind, ItemKind::Bgm { .. } | ItemKind::Background { .. } | ItemKind::Visibility { .. }))
            .map(|i| i.end())
            .fold(0.0, f64::max)
    }

    /// Video length: the fixed length when locked (never shorter than the speech), otherwise the content end.
    pub fn duration(&self) -> f64 {
        let c = self.content_end();
        match self.settings.end_lock {
            Some(l) if l.is_finite() && l > 0.0 => l.max(self.items.iter().filter(|i| i.as_line().is_some()).map(|i| i.end()).fold(0.0, f64::max)),
            _ => c,
        }
    }

    /// Keep every element inside the video: nothing before 0, markers / spanning items never start
    /// after the end, and with a fixed length nothing (except speech) runs past it.
    pub fn clamp_to_bounds(&mut self) {
        if let Some(l) = self.settings.end_lock {
            if !l.is_finite() || l <= 0.0 {
                self.settings.end_lock = None;
            } else {
                self.settings.end_lock = Some(l.clamp(0.5, 24.0 * 3600.0));
            }
        }
        for it in self.items.iter_mut() {
            if !it.start.is_finite() || it.start < 0.0 {
                it.start = 0.0;
            }
        }
        if let Some(lock) = self.settings.end_lock {
            let lock = self.duration().max(lock);
            for it in self.items.iter_mut().filter(|i| i.as_line().is_none()) {
                if it.start > lock - 0.1 {
                    it.start = (lock - 0.1).max(0.0);
                }
                if it.end() > lock {
                    it.duration = (lock - it.start).max(0.05);
                    if !it.keyframes.is_empty() {
                        it.sanitize();
                    }
                }
            }
        }
        let end = self.duration();
        for it in self.items.iter_mut() {
            if matches!(it.kind, ItemKind::Bgm { .. } | ItemKind::Background { .. } | ItemKind::Visibility { .. }) && end > 0.0 && it.start >= end {
                it.start = (end - 0.1).max(0.0);
            }
        }
        self.fit_spanning_items();
    }

    /// Times an edited element can snap to: 0, the end, every element's start/end and scene markers.
    pub fn snap_points(&self, exclude: &[String]) -> Vec<f64> {
        let mut v = vec![0.0, self.duration()];
        for it in self.items.iter().filter(|i| !exclude.contains(&i.id)) {
            v.push(it.start);
            if !matches!(it.kind, ItemKind::Visibility { .. } | ItemKind::Scene { .. }) {
                v.push(it.end());
            }
        }
        v.sort_by(|a, b| a.total_cmp(b));
        v.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
        v
    }

    pub fn total_frames(&self) -> u64 {
        (self.duration() * self.settings.fps as f64).ceil() as u64
    }

    /// End time of the last line (where a newly typed line will be placed).
    pub fn lines_end(&self) -> f64 {
        self.items.iter().filter(|i| i.as_line().is_some()).map(|i| i.end()).fold(0.0, f64::max)
    }

    /// Lines sorted by start time.
    pub fn lines(&self) -> Vec<&Item> {
        let mut v: Vec<&Item> = self.items.iter().filter(|i| i.as_line().is_some()).collect();
        v.sort_by(|a, b| a.start.total_cmp(&b.start));
        v
    }

    pub fn sort_items(&mut self) {
        self.items.sort_by(|a, b| a.start.total_cmp(&b.start).then(a.layer.cmp(&b.layer)));
    }

    /// Stretch BGM/background items so they cover the whole video.
    pub fn fit_spanning_items(&mut self) {
        let d = self.duration().max(1.0);
        let mut starts: Vec<(u32, f64)> = vec![];
        for it in &self.items {
            if matches!(it.kind, ItemKind::Bgm { .. } | ItemKind::Background { .. }) {
                starts.push((it.layer, it.start));
            }
        }
        for i in 0..self.items.len() {
            let (layer, start) = (self.items[i].layer, self.items[i].start);
            if !matches!(self.items[i].kind, ItemKind::Bgm { .. } | ItemKind::Background { .. }) {
                continue;
            }
            let next = starts.iter().filter(|(l, s)| *l == layer && *s > start).map(|(_, s)| *s).fold(f64::INFINITY, f64::min);
            // keep the 0.1 s minimum inside the video (never poke past a fixed length)
            let start = if d - start < 0.1 { (d - 0.1).max(0.0) } else { start };
            self.items[i].start = start;
            self.items[i].duration = (next.min(d) - start).max(0.1);
        }
    }

    /// Scene markers as (time, title) — used for YouTube chapters.
    pub fn chapters(&self) -> Vec<(f64, String)> {
        let mut v: Vec<(f64, String)> = self
            .items
            .iter()
            .filter_map(|i| match &i.kind {
                ItemKind::Scene { title, .. } => Some((i.start, title.clone())),
                _ => None,
            })
            .collect();
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_parse_roundtrip() {
        assert_eq!(Rgba::parse("#ff0080"), Some(Rgba(255, 0, 128, 255)));
        assert_eq!(Rgba::parse("f08"), Some(Rgba(255, 0, 136, 255)));
        assert_eq!(Rgba::parse("#11223344").unwrap().hex(), "#11223344");
        assert_eq!(Rgba::parse("zz"), None);
    }

    #[test]
    fn project_json_roundtrip() {
        let mut p = Project::new("t");
        p.items.push(Item::new(
            layers::LINE,
            0.0,
            2.0,
            ItemKind::Line(Line {
                character: "reimu".into(),
                text: "こんにちは".into(),
                reading: None,
                expression: Expression::Happy,
                speed: None,
                pitch: None,
                volume: None,
                emphasis: vec![],
            }),
        ));
        p.items.push(Item::new(layers::BACKGROUND, 1.0, 1.0, ItemKind::Background { background: Background::Color { color: Rgba::BLACK } }));
        p.items.push(Item::new(layers::IMAGE, 1.0, 1.0, ItemKind::Image { path: "a.png".into(), x: 0.5, y: 0.5, scale: 1.0 }));
        let s = serde_json::to_string(&p).unwrap();
        let q: Project = serde_json::from_str(&s).unwrap();
        assert_eq!(p, q);
        assert!((q.duration() - 2.0).abs() < 1e-9);
    }
}
