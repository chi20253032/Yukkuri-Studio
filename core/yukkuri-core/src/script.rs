//! YKScript — a small, line oriented language describing a yukkuri video.
//! It is what the AI writes ("code style" AI, not generative video) and can be
//! round-tripped from/to a project.
//!
//! ```text
//! # comment
//! @project title="量子コンピュータ解説" width=1920 height=1080 fps=60
//! @character id=reimu name="霊夢" voice=f1 side=right outline=#c81428
//! @bg gradient=#283c78,#0c1028
//! @bgm "bgm/calm.mp3" volume=0.25
//! @scene "導入" transition=fade
//! @telop "量子コンピュータとは？" duration=3 anim=pop
//! reimu(happy): ゆっくり霊夢よ。
//! marisa(smug, speed=110, emphasis="量子"): 今日は{量子|りょうし}コンピュータを解説するぜ！
//! @wait 0.5
//! ```

use crate::kana;
use crate::model::*;
use std::collections::HashMap;

pub const SPEC: &str = include_str!("../../../docs/YKSCRIPT.md");

#[derive(Debug, Clone, PartialEq)]
pub struct ScriptError {
    pub line: usize,
    pub message: String,
}

impl std::fmt::Display for ScriptError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}行目: {}", self.line, self.message)
    }
}

fn tokenize(s: &str) -> Result<Vec<String>, String> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut in_q = false;
    let mut had = false;
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if in_q {
            match c {
                '\\' => {
                    if let Some(n) = chars.next() {
                        cur.push(match n {
                            'n' => '\n',
                            x => x,
                        });
                    }
                }
                '"' => in_q = false,
                _ => cur.push(c),
            }
        } else if c == '"' {
            in_q = true;
            had = true;
        } else if c == ',' && cur.contains('=') && !{
            // keep commas inside values like gradient=#a,#b unless another key=value follows
            let rest: String = chars.clone().collect();
            let r = rest.trim_start();
            let key: String = r.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
            !key.is_empty() && r[key.len()..].starts_with('=')
        } {
            cur.push(c);
        } else if c.is_whitespace() || c == ',' {
            if had || !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
                had = false;
            }
        } else {
            cur.push(c);
        }
    }
    if in_q {
        return Err("閉じていない \" があります".into());
    }
    if had || !cur.is_empty() {
        out.push(cur);
    }
    Ok(out)
}

struct Args {
    pos: Vec<String>,
    kv: HashMap<String, String>,
}

fn args(tokens: &[String]) -> Args {
    let mut pos = vec![];
    let mut kv = HashMap::new();
    for t in tokens {
        match t.split_once('=') {
            Some((k, v)) if !k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') => {
                kv.insert(k.to_string(), v.to_string());
            }
            _ => pos.push(t.clone()),
        }
    }
    Args { pos, kv }
}

impl Args {
    fn f(&self, k: &str, d: f64) -> Result<f64, String> {
        match self.kv.get(k) {
            Some(v) => v.trim_end_matches('s').parse().map_err(|_| format!("{k} は数値で指定してください: {v}")),
            None => Ok(d),
        }
    }
    fn u(&self, k: &str) -> Result<Option<u32>, String> {
        match self.kv.get(k) {
            Some(v) => v.parse().map(Some).map_err(|_| format!("{k} は整数で指定してください: {v}")),
            None => Ok(None),
        }
    }
    fn color(&self, k: &str) -> Result<Option<Rgba>, String> {
        match self.kv.get(k) {
            Some(v) => Rgba::parse(v).map(Some).ok_or(format!("{k} の色が不正です: {v}")),
            None => Ok(None),
        }
    }
    fn anim(&self, k: &str) -> Result<Anim, String> {
        match self.kv.get(k) {
            Some(v) => Anim::parse(v).ok_or(format!("不明なアニメーション {v} (none/fade/pop/slide_left/slide_right/slide_up/shake/wipe/circle/zoom/mosaic/page)")),
            None => Ok(Anim::None),
        }
    }
    fn check(&self, allowed: &[&str]) -> Result<(), String> {
        for k in self.kv.keys() {
            if !allowed.contains(&k.as_str()) {
                return Err(format!("不明なパラメータ {k} (使えるもの: {})", allowed.join(", ")));
            }
        }
        Ok(())
    }
}

/// Rough duration estimate for a line before synthesis.
pub fn estimate_line_duration(text: &str, speed: u32) -> f64 {
    let n = kana::moras(&kana::to_reading(text)).len().max(1) as f64;
    (n * 0.115 * 100.0 / speed.max(1) as f64 + 0.2).max(0.6)
}

/// Compile YKScript into a project. Unknown characters referenced by lines are errors.
pub fn parse(src: &str) -> Result<Project, Vec<ScriptError>> {
    let mut p = Project::new("AIプロジェクト");
    let mut errors = vec![];
    let mut defined_chars = false;
    let mut cursor = 0.0f64;
    let mut open_until_scene: Vec<usize> = vec![];
    for (ln, raw) in src.lines().enumerate() {
        let ln = ln + 1;
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with("//") || line.starts_with("```") {
            continue;
        }
        let res: Result<(), String> = (|| {
            if let Some(rest) = line.strip_prefix('@') {
                let (cmd, tail) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
                let a = args(&tokenize(tail)?);
                match cmd {
                    "project" => {
                        a.check(&["title", "width", "height", "fps", "gap", "lufs", "ducking", "karaoke", "subtitle", "ruby", "font", "names", "length"])?;
                        if a.kv.contains_key("length") {
                            let l = a.f("length", 0.0)?;
                            p.settings.end_lock = (l > 0.0).then_some(l);
                        }
                        if let Some(name) = a.kv.get("subtitle") {
                            let k = p.settings.subtitle.karaoke;
                            p.settings.subtitle = SubtitleStyle::preset(name);
                            p.settings.subtitle.karaoke = k;
                        }
                        if let Some(r) = a.kv.get("ruby") {
                            p.settings.subtitle.ruby = r == "true" || r == "on";
                        }
                        if let Some(f) = a.kv.get("font") {
                            p.settings.subtitle.font = Some(f.clone());
                        }
                        // after the preset, which resets the subtitle style
                        if let Some(n) = a.kv.get("names") {
                            p.settings.subtitle.show_name = !(n == "false" || n == "off" || n == "hide");
                        }
                        if let Some(t) = a.kv.get("title") {
                            p.name = t.clone();
                        }
                        if let Some(v) = a.u("width")? {
                            p.settings.width = v.clamp(320, 7680);
                        }
                        if let Some(v) = a.u("height")? {
                            p.settings.height = v.clamp(240, 4320);
                        }
                        if let Some(v) = a.u("fps")? {
                            p.settings.fps = v.clamp(1, 240);
                        }
                        p.settings.line_gap = a.f("gap", p.settings.line_gap)?;
                        p.settings.target_lufs = a.f("lufs", p.settings.target_lufs)?;
                        p.settings.ducking = a.f("ducking", p.settings.ducking)?.clamp(0.0, 1.0);
                        if let Some(k) = a.kv.get("karaoke") {
                            p.settings.subtitle.karaoke = k == "true" || k == "on";
                        }
                    }
                    "character" => {
                        a.check(&["id", "name", "engine", "voice", "speed", "pitch", "volume", "side", "color", "outline", "hair", "accent", "skin", "body", "hairstyle", "hat", "clothes", "eyes", "accessory", "flip", "emotion", "images", "parts", "scale"])?;
                        if !defined_chars {
                            p.characters.clear();
                            defined_chars = true;
                        }
                        let id = a.kv.get("id").cloned().or_else(|| a.pos.first().cloned()).ok_or("@character には id が必要です")?;
                        if !id.chars().all(|c| c.is_alphanumeric() || c == '_') {
                            return Err(format!("キャラクターIDに使えない文字があります: {id}"));
                        }
                        let base = if p.characters.len() % 2 == 0 { Character::preset_a() } else { Character::preset_b() };
                        let mut c = Character { id: id.clone(), name: a.kv.get("name").cloned().unwrap_or(id.clone()), ..base };
                        if let Some(e) = a.kv.get("engine") {
                            c.voice.engine = match e.as_str() {
                                "bouyomi" | "aquestalk" | "yukkuri" => VoiceEngineKind::Bouyomi,
                                "voicevox" => VoiceEngineKind::Voicevox,
                                "builtin" => VoiceEngineKind::Builtin,
                                _ => return Err(format!("不明な音声エンジン {e} (bouyomi/voicevox/builtin)")),
                            };
                        }
                        if let Some(v) = a.kv.get("voice") {
                            c.voice.voice = v.clone();
                        }
                        if let Some(v) = a.u("speed")? {
                            c.voice.speed = v.clamp(50, 300);
                        }
                        if let Some(v) = a.u("pitch")? {
                            c.voice.pitch = v.clamp(50, 200);
                        }
                        if let Some(v) = a.u("volume")? {
                            c.voice.volume = v.clamp(0, 200);
                        }
                        if let Some(s) = a.kv.get("side") {
                            c.side = match s.as_str() {
                                "left" => Side::Left,
                                "right" => Side::Right,
                                "center" => Side::Center,
                                "hidden" => Side::Hidden,
                                _ => return Err(format!("side は left/right/center/hidden: {s}")),
                            };
                        }
                        if let Some(v) = a.color("color")? {
                            c.color = v;
                        }
                        if let Some(v) = a.color("outline")? {
                            c.outline = v;
                        }
                        c.scale = a.f("scale", c.scale as f64)?.clamp(0.05, 1.5) as f32;
                        if a.kv.contains_key("emotion") {
                            c.voice.emotion = a.f("emotion", 0.0)?.clamp(0.0, 1.0) as f32;
                        }
                        if let Some(v) = a.kv.get("flip") {
                            c.flip = v == "true" || v == "on";
                        }
                        if let Some(dir) = a.kv.get("parts") {
                            c.appearance = Appearance::Parts { dir: dir.clone() };
                        } else if let Some(dir) = a.kv.get("images") {
                            c.appearance = Appearance::Images { dir: dir.clone() };
                        } else if let Appearance::Builtin { hair, accent, skin, body, hairstyle, hat, clothes, eyes, accessory } = &mut c.appearance {
                            if let Some(v) = a.color("clothes")? {
                                *clothes = Some(v);
                            }
                            if let Some(v) = a.kv.get("eyes") {
                                *eyes = Eyes::parse(v).ok_or_else(|| format!("eyes は {} のどれかです", Eyes::ALL.iter().map(|b| b.name()).collect::<Vec<_>>().join(" / ")))?;
                            }
                            if let Some(v) = a.kv.get("accessory") {
                                *accessory = Accessory::parse(v).ok_or_else(|| format!("accessory は {} のどれかです", Accessory::ALL.iter().map(|b| b.name()).collect::<Vec<_>>().join(" / ")))?;
                            }
                            if let Some(v) = a.kv.get("body") {
                                *body = BodyType::parse(v).ok_or_else(|| format!("body は {} のどれかです", BodyType::ALL.iter().map(|b| b.name()).collect::<Vec<_>>().join(" / ")))?;
                            }
                            if let Some(v) = a.kv.get("hairstyle") {
                                *hairstyle = HairStyle::parse(v).ok_or_else(|| format!("hairstyle は {} のどれかです", HairStyle::ALL.iter().map(|b| b.name()).collect::<Vec<_>>().join(" / ")))?;
                            }
                            if let Some(v) = a.kv.get("hat") {
                                *hat = Hat::parse(v).ok_or_else(|| format!("hat は {} のどれかです", Hat::ALL.iter().map(|b| b.name()).collect::<Vec<_>>().join(" / ")))?;
                            }
                            if let Some(v) = a.color("hair")? {
                                *hair = v;
                            }
                            if let Some(v) = a.color("accent")? {
                                *accent = v;
                            }
                            if let Some(v) = a.color("skin")? {
                                *skin = v;
                            }
                        }
                        p.characters.retain(|x| x.id != id);
                        p.characters.push(c);
                    }
                    "bg" | "background" => {
                        a.check(&["color", "gradient", "image"])?;
                        let bg = if let Some(c) = a.color("color")? {
                            Background::Color { color: c }
                        } else if let Some(g) = a.kv.get("gradient") {
                            let (t, b) = g.split_once(',').or_else(|| g.split_once(';')).ok_or("gradient=#上,#下 で指定してください")?;
                            Background::Gradient { top: Rgba::parse(t).ok_or("色が不正")?, bottom: Rgba::parse(b).ok_or("色が不正")? }
                        } else if let Some(i) = a.kv.get("image").or(a.pos.first()) {
                            Background::Image { path: i.clone() }
                        } else {
                            return Err("@bg には color= / gradient= / image= が必要です".into());
                        };
                        if cursor <= 0.0 && !p.items.iter().any(|i| matches!(i.kind, ItemKind::Background { .. })) {
                            p.settings.background = bg;
                        } else {
                            p.items.push(Item::new(layers::BACKGROUND, cursor, 1.0, ItemKind::Background { background: bg }));
                        }
                    }
                    "bgm" => {
                        a.check(&["volume"])?;
                        let path = a.pos.first().ok_or("@bgm にはファイルパスが必要です")?.clone();
                        p.items.push(Item::new(layers::BGM, cursor, 1.0, ItemKind::Bgm { path, volume: a.f("volume", 0.3)? as f32 }));
                    }
                    "se" => {
                        a.check(&["volume"])?;
                        let path = a.pos.first().ok_or("@se にはファイルパスが必要です")?.clone();
                        p.items.push(Item::new(layers::SE, cursor, 1.0, ItemKind::Se { path, volume: a.f("volume", 1.0)? as f32 }));
                    }
                    "scene" => {
                        a.check(&["transition"])?;
                        for i in open_until_scene.drain(..) {
                            p.items[i].duration = (cursor - p.items[i].start).max(0.5);
                        }
                        let title = a.pos.first().cloned().unwrap_or_default();
                        let tr = match a.kv.get("transition") {
                            Some(v) => Anim::parse(v).ok_or(format!("不明なトランジション {v}"))?,
                            None => Anim::Fade,
                        };
                        p.items.push(Item::new(layers::SCENE, cursor, 2.2, ItemKind::Scene { title, transition: tr }));
                    }
                    "telop" => {
                        a.check(&["duration", "anim", "out", "x", "y", "size", "color", "outline", "motion"])?;
                        let text = a.pos.first().ok_or("@telop にはテキストが必要です")?.clone();
                        let mut st = TelopStyle::default();
                        st.x = a.f("x", st.x as f64)? as f32;
                        st.y = a.f("y", st.y as f64)? as f32;
                        st.size = a.f("size", st.size as f64)? as f32;
                        if let Some(c) = a.color("color")? {
                            st.color = c;
                        }
                        if let Some(c) = a.color("outline")? {
                            st.outline = c;
                        }
                        let mut it = Item::new(layers::TELOP, cursor, a.f("duration", 3.0)?, ItemKind::Telop { text, style: st });
                        it.anim_in = if a.kv.contains_key("anim") { a.anim("anim")? } else { Anim::Pop };
                        it.anim_out = if a.kv.contains_key("out") { a.anim("out")? } else { Anim::Fade };
                        if let Some(v) = a.kv.get("motion") {
                            it.extra.text_anim = TextAnim::parse(v).ok_or_else(|| format!("motion は {} のどれかです", TextAnim::ALL.iter().map(|b| b.name()).collect::<Vec<_>>().join(" / ")))?;
                        }
                        p.items.push(it);
                    }
                    "shape" => {
                        a.check(&["duration", "anim", "out", "x", "y", "w", "h", "color", "fill"])?;
                        let name = a.pos.first().ok_or("@shape には種類が必要です")?;
                        let shape = ShapeKind::parse(name).ok_or_else(|| format!("不明な図形 {name} ({})", ShapeKind::ALL.iter().map(|b| b.name()).collect::<Vec<_>>().join("/")))?;
                        let text = a.pos.get(1).cloned().unwrap_or_default();
                        let (dw, dh) = match shape {
                            ShapeKind::Arrow => (0.4, 0.14),
                            ShapeKind::Table | ShapeKind::BarChart => (0.9, 0.5),
                            ShapeKind::Countdown => (0.3, 0.3),
                            _ => (0.6, 0.25),
                        };
                        let mut it = Item::new(
                            layers::SHAPE,
                            cursor,
                            a.f("duration", 3.0)?,
                            ItemKind::Shape {
                                shape,
                                x: a.f("x", 0.5)? as f32,
                                y: a.f("y", 0.35)? as f32,
                                w: a.f("w", dw)? as f32,
                                h: a.f("h", dh)? as f32,
                                color: a.color("color")?.unwrap_or(Rgba(220, 50, 70, 255)),
                                fill: a.color("fill")?.unwrap_or(Rgba(255, 255, 255, 235)),
                                text,
                            },
                        );
                        it.anim_in = if a.kv.contains_key("anim") { a.anim("anim")? } else { Anim::Pop };
                        it.anim_out = if a.kv.contains_key("out") { a.anim("out")? } else { Anim::Fade };
                        p.items.push(it);
                    }
                    "image" => {
                        a.check(&["duration", "anim", "out", "x", "y", "scale"])?;
                        let path = a.pos.first().ok_or("@image にはファイルパスが必要です")?.clone();
                        let has_dur = a.kv.contains_key("duration");
                        let mut it = Item::new(
                            layers::IMAGE,
                            cursor,
                            a.f("duration", 4.0)?,
                            ItemKind::Image { path, x: a.f("x", 0.5)? as f32, y: a.f("y", 0.42)? as f32, scale: a.f("scale", 0.5)? as f32 },
                        );
                        it.anim_in = if a.kv.contains_key("anim") { a.anim("anim")? } else { Anim::Fade };
                        it.anim_out = if a.kv.contains_key("out") { a.anim("out")? } else { Anim::Fade };
                        p.items.push(it);
                        if !has_dur {
                            open_until_scene.push(p.items.len() - 1);
                        }
                    }
                    "video" => {
                        a.check(&["duration", "anim", "out", "x", "y", "scale", "trim", "speed", "volume"])?;
                        let path = a.pos.first().ok_or("@video にはファイルパスが必要です")?.clone();
                        let speed = (a.f("speed", 1.0)? as f32).clamp(0.25, 4.0);
                        let trim = a.f("trim", 0.0)?;
                        let dur = match a.kv.get("duration") {
                            Some(_) => a.f("duration", 5.0)?,
                            None => crate::video::probe_duration(&path).map(|d| ((d - trim) / speed as f64).max(0.1)).unwrap_or(5.0),
                        };
                        let mut it = Item::new(
                            layers::VIDEO,
                            cursor,
                            dur,
                            ItemKind::Video {
                                path,
                                x: a.f("x", 0.5)? as f32,
                                y: a.f("y", 0.42)? as f32,
                                scale: a.f("scale", 0.6)? as f32,
                                trim: a.f("trim", 0.0)?.max(0.0),
                                speed,
                                volume: a.f("volume", 1.0)? as f32,
                            },
                        );
                        it.anim_in = if a.kv.contains_key("anim") { a.anim("anim")? } else { Anim::Fade };
                        it.anim_out = if a.kv.contains_key("out") { a.anim("out")? } else { Anim::Fade };
                        p.items.push(it);
                    }
                    "effect" => {
                        a.check(&["duration", "strength"])?;
                        let name = a.pos.first().ok_or("@effect にはエフェクト名が必要です")?;
                        let effect = EffectKind::parse(name).ok_or(format!(
                            "不明なエフェクト {name} ({})",
                            EffectKind::ALL.iter().map(|e| e.name()).collect::<Vec<_>>().join("/")
                        ))?;
                        let strength = (a.f("strength", 0.5)? as f32).clamp(0.0, 1.0);
                        p.items.push(Item::new(layers::EFFECT, cursor, a.f("duration", 1.0)?.max(0.05), ItemKind::Effect { effect, strength }));
                    }
                    "key" => {
                        a.check(&["t", "x", "y", "scale", "rotation", "opacity", "ease"])?;
                        let it = p.items.iter_mut().rev().find(|i| i.base_xy().is_some()).ok_or("@key の前に @image / @video / @telop / @shape が必要です")?;
                        let (bx, by) = it.base_xy().unwrap();
                        let prev = it.keyframes.last().copied();
                        let ease = match a.kv.get("ease") {
                            Some(e) => Ease::parse(e).ok_or(format!("不明なイージング {e} (linear/ease_in/ease_out/ease_in_out/back/bounce/step)"))?,
                            None => Ease::EaseInOut,
                        };
                        let d = |k: &str, v: f32| a.f(k, v as f64).map(|x| x as f32);
                        let kf = Keyframe {
                            t: a.f("t", 0.0)?.max(0.0),
                            x: d("x", prev.map_or(bx, |k| k.x))?,
                            y: d("y", prev.map_or(by, |k| k.y))?,
                            scale: d("scale", prev.map_or(1.0, |k| k.scale))?,
                            rotation: d("rotation", prev.map_or(0.0, |k| k.rotation))?,
                            opacity: d("opacity", prev.map_or(1.0, |k| k.opacity))?,
                            ease,
                        };
                        it.keyframes.push(kf);
                        it.keyframes.sort_by(|a, b| a.t.total_cmp(&b.t));
                    }
                    "hide" | "show" => {
                        let id = a.pos.first().ok_or(format!("@{cmd} にはキャラクターIDが必要です"))?.clone();
                        let ch = p.characters.iter().find(|c| c.id == id || c.name == id).ok_or(format!("未定義のキャラクター {id}"))?;
                        let character = ch.id.clone();
                        p.items.push(Item::new(layers::SCENE, cursor, 0.1, ItemKind::Visibility { character, visible: cmd == "show" }));
                    }
                    "wait" => {
                        let s: f64 = a.pos.first().map(|v| v.trim_end_matches('s').parse().map_err(|_| format!("@wait の秒数が不正: {v}"))).transpose()?.unwrap_or(1.0);
                        cursor += s.max(0.0);
                    }
                    _ => return Err(format!("不明なコマンド @{cmd}")),
                }
                return Ok(());
            }
            // dialogue line: id(expr, k=v): text
            let (head, text) = line.split_once(':').or_else(|| line.split_once('：')).ok_or("セリフ行は `キャラID: セリフ` の形式で書いてください")?;
            let head = head.trim();
            let (id, opts) = match head.split_once('(').or_else(|| head.split_once('（')) {
                Some((id, rest)) => (id.trim(), rest.trim_end_matches([')', '）'])),
                None => (head, ""),
            };
            let ch = p.characters.iter().find(|c| c.id == id || c.name == id).ok_or(format!("未定義のキャラクター {id}"))?.clone();
            let a = args(&tokenize(opts)?);
            a.check(&["speed", "pitch", "volume", "emphasis", "reading", "expr"])?;
            let mut expression = Expression::Normal;
            for p in &a.pos {
                expression = Expression::parse(p).ok_or(format!("不明な表情 {p} (normal/happy/angry/sad/surprised/smug)"))?;
            }
            if let Some(e) = a.kv.get("expr") {
                expression = Expression::parse(e).ok_or(format!("不明な表情 {e}"))?;
            }
            // an empty line is allowed (e.g. a silent beat); edge whitespace is insignificant
            let text = text.trim().to_string();
            let speed = a.u("speed")?;
            let dur = estimate_line_duration(&text, speed.unwrap_or(ch.voice.speed));
            let emphasis = a.kv.get("emphasis").map(|e| e.split('|').map(String::from).collect()).unwrap_or_default();
            p.items.push(Item::new(
                layers::LINE,
                cursor,
                dur,
                ItemKind::Line(Line { character: ch.id.clone(), text, reading: a.kv.get("reading").cloned(), expression, speed, pitch: a.u("pitch")?, volume: a.u("volume")?, emphasis }),
            ));
            cursor += dur + p.settings.line_gap;
            Ok(())
        })();
        if let Err(m) = res {
            errors.push(ScriptError { line: ln, message: m });
        }
    }
    let end = cursor;
    for i in open_until_scene.drain(..) {
        p.items[i].duration = (end - p.items[i].start).max(0.5);
    }
    if !errors.is_empty() {
        return Err(errors);
    }
    p.items.iter_mut().for_each(Item::sanitize);
    p.sort_items();
    p.fit_spanning_items();
    p.clamp_to_bounds();
    Ok(p)
}

fn q(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n"))
}

fn num(v: f64) -> String {
    let s = format!("{:.3}", v);
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// Serialize a project back into YKScript (used to give the AI the current state).
pub fn to_script(p: &Project) -> String {
    to_script_map(p).0
}

/// Script plus, for each emitted item, its 1-based line number (item id → line).
pub fn to_script_map(p: &Project) -> (String, HashMap<String, usize>) {
    let mut map = HashMap::new();
    let mut s = String::new();
    let d = VideoSettings::default();
    s.push_str(&format!("@project title={} width={} height={} fps={}", q(&p.name), p.settings.width, p.settings.height, p.settings.fps));
    if !p.settings.subtitle.show_name {
        s.push_str(" names=false");
    }
    if (p.settings.line_gap - d.line_gap).abs() > 1e-6 {
        s.push_str(&format!(" gap={}", num(p.settings.line_gap)));
    }
    if let Some(l) = p.settings.end_lock {
        s.push_str(&format!(" length={}", num(l)));
    }
    s.push('\n');
    for c in &p.characters {
        let engine = match c.voice.engine {
            VoiceEngineKind::Bouyomi => "bouyomi",
            VoiceEngineKind::Voicevox => "voicevox",
            VoiceEngineKind::Builtin => "builtin",
        };
        let side = match c.side {
            Side::Left => "left",
            Side::Right => "right",
            Side::Center => "center",
            Side::Hidden => "hidden",
        };
        s.push_str(&format!(
            "@character id={} name={} engine={} voice={} speed={} pitch={} volume={} side={} color={} outline={} scale={}",
            c.id, q(&c.name), engine, q(&c.voice.voice), c.voice.speed, c.voice.pitch, c.voice.volume, side, c.color.hex(), c.outline.hex(), num(c.scale as f64)
        ));
        match &c.appearance {
            Appearance::Builtin { hair, accent, skin, body, hairstyle, hat, clothes, eyes, accessory } => {
                s.push_str(&format!(
                " hair={} accent={} skin={} body={} hairstyle={} hat={}",
                hair.hex(),
                accent.hex(),
                skin.hex(),
                body.name(),
                hairstyle.name(),
                hat.name()
                ));
                if let Some(c) = clothes {
                    s.push_str(&format!(" clothes={}", c.hex()));
                }
                if *eyes != Eyes::Round {
                    s.push_str(&format!(" eyes={}", eyes.name()));
                }
                if *accessory != Accessory::None {
                    s.push_str(&format!(" accessory={}", accessory.name()));
                }
            }
            Appearance::Images { dir } => s.push_str(&format!(" images={}", q(dir))),
            Appearance::Parts { dir } => s.push_str(&format!(" parts={}", q(dir))),
        }
        if c.voice.emotion > 0.0 {
            s.push_str(&format!(" emotion={}", num(c.voice.emotion as f64)));
        }
        if c.flip {
            s.push_str(" flip=true");
        }
        s.push('\n');
    }
    match &p.settings.background {
        Background::Color { color } => s.push_str(&format!("@bg color={}\n", color.hex())),
        Background::Gradient { top, bottom } => s.push_str(&format!("@bg gradient={},{}\n", top.hex(), bottom.hex())),
        Background::Image { path } => s.push_str(&format!("@bg image={}\n", q(path))),
    }
    let mut items: Vec<&Item> = p.items.iter().collect();
    items.sort_by(|a, b| a.start.total_cmp(&b.start).then(b.layer.cmp(&a.layer).reverse()));
    // order: at equal start, non-line items first
    items.sort_by(|a, b| a.start.total_cmp(&b.start).then((a.as_line().is_some()).cmp(&b.as_line().is_some())));
    let mut cursor = 0.0f64;
    for it in items {
        let gap = it.start - cursor;
        if gap > 0.02 {
            s.push_str(&format!("@wait {}\n", num(gap)));
            cursor = it.start;
        }
        map.insert(it.id.clone(), s.lines().count() + 1);
        let anims = |it: &Item, din: Anim, dout: Anim| {
            let mut a = String::new();
            if it.anim_in != din {
                a.push_str(&format!(" anim={}", it.anim_in.name()));
            }
            if it.anim_out != dout {
                a.push_str(&format!(" out={}", it.anim_out.name()));
            }
            a
        };
        match &it.kind {
            ItemKind::Line(l) => {
                let mut opts = vec![];
                if l.expression != Expression::Normal {
                    opts.push(l.expression.name().to_string());
                }
                if let Some(v) = l.speed {
                    opts.push(format!("speed={v}"));
                }
                if let Some(v) = l.pitch {
                    opts.push(format!("pitch={v}"));
                }
                if let Some(v) = l.volume {
                    opts.push(format!("volume={v}"));
                }
                if !l.emphasis.is_empty() {
                    opts.push(format!("emphasis={}", q(&l.emphasis.join("|"))));
                }
                if let Some(r) = &l.reading {
                    opts.push(format!("reading={}", q(r)));
                }
                let head = if opts.is_empty() { l.character.clone() } else { format!("{}({})", l.character, opts.join(", ")) };
                s.push_str(&format!("{}: {}\n", head, l.text.replace('\n', " ")));
                cursor = it.end() + p.settings.line_gap;
            }
            ItemKind::Telop { text, style } => {
                let ds = TelopStyle::default();
                let mut extra = String::new();
                if (style.x - ds.x).abs() > 1e-4 || (style.y - ds.y).abs() > 1e-4 {
                    extra.push_str(&format!(" x={} y={}", num(style.x as f64), num(style.y as f64)));
                }
                if (style.size - ds.size).abs() > 1e-4 {
                    extra.push_str(&format!(" size={}", num(style.size as f64)));
                }
                if style.color != ds.color {
                    extra.push_str(&format!(" color={}", style.color.hex()));
                }
                if style.outline != ds.outline {
                    extra.push_str(&format!(" outline={}", style.outline.hex()));
                }
                if it.extra.text_anim != TextAnim::None {
                    extra.push_str(&format!(" motion={}", it.extra.text_anim.name()));
                }
                s.push_str(&format!("@telop {} duration={}{}{}\n", q(text), num(it.duration), anims(it, Anim::Pop, Anim::Fade), extra));
            }
            ItemKind::Image { path, x, y, scale } => {
                s.push_str(&format!("@image {} duration={} x={} y={} scale={}{}\n", q(path), num(it.duration), num(*x as f64), num(*y as f64), num(*scale as f64), anims(it, Anim::Fade, Anim::Fade)));
            }
            ItemKind::Background { background: b } => match b {
                Background::Color { color } => s.push_str(&format!("@bg color={}\n", color.hex())),
                Background::Gradient { top, bottom } => s.push_str(&format!("@bg gradient={},{}\n", top.hex(), bottom.hex())),
                Background::Image { path } => s.push_str(&format!("@bg image={}\n", q(path))),
            },
            ItemKind::Bgm { path, volume } => s.push_str(&format!("@bgm {} volume={}\n", q(path), num(*volume as f64))),
            ItemKind::Se { path, volume } => s.push_str(&format!("@se {} volume={}\n", q(path), num(*volume as f64))),
            ItemKind::Scene { title, transition } => s.push_str(&format!("@scene {} transition={}\n", q(title), transition.name())),
            ItemKind::Video { path, x, y, scale, trim, speed, volume } => s.push_str(&format!(
                "@video {} duration={} x={} y={} scale={} trim={} speed={} volume={}{}\n",
                q(path), num(it.duration), num(*x as f64), num(*y as f64), num(*scale as f64), num(*trim), num(*speed as f64), num(*volume as f64), anims(it, Anim::Fade, Anim::Fade)
            )),
            ItemKind::Shape { shape, x, y, w, h, color, fill, text } => s.push_str(&format!(
                "@shape {} {} duration={} x={} y={} w={} h={} color={} fill={}{}\n",
                shape.name(), q(text), num(it.duration), num(*x as f64), num(*y as f64), num(*w as f64), num(*h as f64), color.hex(), fill.hex(), anims(it, Anim::Pop, Anim::Fade)
            )),
            ItemKind::Effect { effect, strength } => s.push_str(&format!("@effect {} duration={} strength={}\n", effect.name(), num(it.duration), num(*strength as f64))),
            ItemKind::Visibility { character, visible } => {
                // skip markers whose character no longer exists (they would make the script invalid)
                if p.character(character).is_some() {
                    s.push_str(&format!("@{} {}\n", if *visible { "show" } else { "hide" }, character));
                }
            }
        }
        for k in &it.keyframes {
            s.push_str(&format!(
                "@key t={} x={} y={} scale={} rotation={} opacity={} ease={}\n",
                num(k.t), num(k.x as f64), num(k.y as f64), num(k.scale as f64), num(k.rotation as f64), num(k.opacity as f64), k.ease.name()
            ));
        }
    }
    (s, map)
}

/// Carry what YKScript cannot express (groups, colours, audio processing, crop, accent, lanes,
/// markers) from the old project over to a freshly parsed one.
pub fn keep_extras(old: &Project, new: &mut Project) {
    new.markers = old.markers.clone();
    new.tracks = old.tracks.clone();
    new.settings.speaker_focus = old.settings.speaker_focus;
    new.settings.stage_motion = old.settings.stage_motion;
    // the same element = same kind and content; the n-th occurrence maps to the n-th
    let key = |i: &Item| match &i.kind {
        ItemKind::Line(l) => format!("l|{}|{}", l.character, l.text.replace('\n', " ").trim()),
        ItemKind::Telop { text, .. } => format!("t|{text}"),
        ItemKind::Image { path, .. } => format!("i|{path}"),
        ItemKind::Video { path, trim, .. } => format!("v|{path}|{trim:.2}"),
        ItemKind::Bgm { path, .. } => format!("b|{path}"),
        ItemKind::Se { path, .. } => format!("s|{path}"),
        ItemKind::Shape { shape, text, .. } => format!("p|{}|{text}", shape.name()),
        ItemKind::Scene { title, .. } => format!("c|{title}"),
        ItemKind::Effect { effect, .. } => format!("e|{}", effect.name()),
        ItemKind::Background { .. } => "g".into(),
        ItemKind::Visibility { character, visible } => format!("h|{character}|{visible}"),
    };
    let mut pool: HashMap<String, std::collections::VecDeque<&Item>> = HashMap::new();
    for i in &old.items {
        pool.entry(key(i)).or_default().push_back(i);
    }
    for i in new.items.iter_mut() {
        let Some(o) = pool.get_mut(&key(i)).and_then(|q| q.pop_front()) else { continue };
        let motion = i.extra.text_anim;
        i.extra = o.extra.clone();
        i.extra.text_anim = motion;
        // lanes chosen by hand
        i.layer = o.layer;
        if matches!(i.kind, ItemKind::Se { .. }) {
            i.duration = o.duration;
        }
    }
}

/// Re-time the project after real voice durations are known.
/// Lines are packed sequentially (keeping explicit pauses); other items are mapped through
/// the piecewise-linear old→new time function so they stay attached to the same lines.
pub fn relayout(p: &mut Project, durations: &HashMap<String, f64>) {
    let gap = p.settings.line_gap;
    let mut lines: Vec<(String, f64, f64)> = p.lines().iter().map(|i| (i.id.clone(), i.start, i.end())).collect();
    lines.sort_by(|a, b| a.1.total_cmp(&b.1));
    if lines.is_empty() {
        return;
    }
    // knots: (old, new)
    let mut knots: Vec<(f64, f64)> = vec![(0.0, 0.0)];
    let mut new_t = lines[0].1; // keep initial offset
    let mut prev_old_end: Option<f64> = None;
    let mut new_spans = HashMap::new();
    for (id, os, oe) in &lines {
        if let Some(pe) = prev_old_end {
            // extra pause beyond the normal gap is preserved
            let extra = (os - pe - gap).max(0.0);
            new_t += gap + extra;
        }
        let d = durations.get(id).copied().unwrap_or(oe - os);
        knots.push((*os, new_t));
        knots.push((*oe, new_t + d));
        new_spans.insert(id.clone(), (new_t, d));
        new_t += d;
        prev_old_end = Some(*oe);
    }
    let last_old = lines.last().unwrap().2;
    let map = |t: f64| -> f64 {
        if t >= last_old {
            return knots.last().unwrap().1 + (t - last_old);
        }
        for w in knots.windows(2) {
            let ((o0, n0), (o1, n1)) = (w[0], w[1]);
            if t >= o0 && t <= o1 {
                if (o1 - o0).abs() < 1e-9 {
                    return n0;
                }
                return n0 + (t - o0) / (o1 - o0) * (n1 - n0);
            }
        }
        t
    };
    for it in p.items.iter_mut() {
        if let Some((s, d)) = new_spans.get(&it.id) {
            it.start = *s;
            it.duration = *d;
        } else if matches!(it.kind, ItemKind::Video { .. } | ItemKind::Visibility { .. } | ItemKind::Se { .. }) {
            // media with an intrinsic length: move, never stretch
            it.start = map(it.start);
        } else {
            let s = map(it.start);
            let e = map(it.end());
            let old = it.duration;
            it.start = s;
            it.duration = (e - s).max(0.1);
            // keyframes follow the stretch so the motion keeps its shape
            if old > 0.0 && !it.keyframes.is_empty() {
                let f = it.duration / old;
                for k in it.keyframes.iter_mut() {
                    k.t = (k.t * f).min(it.duration);
                }
            }
        }
        if !it.keyframes.is_empty() {
            it.sanitize();
        }
    }
    p.sort_items();
    p.fit_spanning_items();
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"
# sample
@project title="テスト" fps=30
@character id=reimu name="霊夢" voice=f1 side=right
@character id=marisa name="魔理沙" voice=f1 pitch=90 side=left color=#ffdc32 outline=#3c2800
@bg gradient=#283c78,#0c1028
@scene "導入" transition=fade
@telop "量子コンピュータとは？" duration=3
reimu(happy): ゆっくり霊夢よ。
marisa(smug, speed=110, emphasis="量子"): 今日は{量子|りょうし}コンピュータを解説するぜ！
@wait 0.5
@scene "本編" transition=slide_left
reimu: よろしくね
"#;

    #[test]
    fn parse_sample() {
        let p = parse(SAMPLE).unwrap();
        assert_eq!(p.name, "テスト");
        assert_eq!(p.settings.fps, 30);
        assert_eq!(p.characters.len(), 2);
        assert_eq!(p.lines().len(), 3);
        let l2 = p.lines()[1].as_line().unwrap().clone();
        assert_eq!(l2.expression, Expression::Smug);
        assert_eq!(l2.speed, Some(110));
        assert_eq!(l2.emphasis, vec!["量子".to_string()]);
        assert_eq!(p.chapters().len(), 2);
        // wait creates a pause before the second scene
        let s2 = p.chapters()[1].0;
        assert!(s2 > p.lines()[1].end() + 0.5);
    }

    #[test]
    fn names_option_survives_preset() {
        let p = parse("@project names=false subtitle=yukkuri\n@character id=a name=\"A\"\na: x").unwrap();
        assert!(!p.settings.subtitle.show_name);
        assert_eq!(p.settings.subtitle.box_style, "none");
        assert!(to_script(&p).contains("names=false"));
    }

    #[test]
    fn relayout_keeps_video_length() {
        let mut p = parse("@character id=a name=\"A\"\n@video \"x.mp4\" duration=4\na: one\na: two").unwrap();
        let ids: Vec<String> = p.lines().iter().map(|i| i.id.clone()).collect();
        let d: HashMap<String, f64> = ids.iter().map(|i| (i.clone(), 3.0)).collect();
        relayout(&mut p, &d);
        let v = p.items.iter().find(|i| matches!(i.kind, ItemKind::Video { .. })).unwrap();
        assert!((v.duration - 4.0).abs() < 1e-9, "{}", v.duration);
    }

    #[test]
    fn hide_show_and_video() {
        let src = "@character id=a name=\"A\"\n@character id=b name=\"B\"\na: one\n@hide b\na: two\n@show b\n@video \"clip.mp4\" duration=3 trim=1.5 speed=2\na: three";
        let p = parse(src).unwrap();
        let l = p.lines();
        assert!(p.character_visible("b", l[0].start));
        assert!(!p.character_visible("b", l[1].start + 0.01));
        assert!(p.character_visible("b", l[2].start + 0.01));
        let v = p.items.iter().find(|i| matches!(i.kind, ItemKind::Video { .. })).unwrap();
        assert!((v.duration - 3.0).abs() < 1e-9);
        let again = parse(&to_script(&p)).unwrap();
        assert_eq!(again.items.iter().filter(|i| matches!(i.kind, ItemKind::Visibility { .. })).count(), 2);
        assert!(again.items.iter().any(|i| matches!(&i.kind, ItemKind::Video { trim, speed, .. } if (*trim - 1.5).abs() < 1e-6 && (*speed - 2.0).abs() < 1e-6)));
    }

    #[test]
    fn errors_have_line_numbers() {
        let e = parse("@character id=a\nb: hello\n@nope\na(weird): x").unwrap_err();
        let lines: Vec<usize> = e.iter().map(|e| e.line).collect();
        assert_eq!(lines, vec![2, 3, 4]);
    }

    #[test]
    fn roundtrip() {
        let p = parse(SAMPLE).unwrap();
        let s = to_script(&p);
        let p2 = parse(&s).unwrap_or_else(|e| panic!("{e:?}\n{s}"));
        assert_eq!(p2.lines().len(), p.lines().len());
        assert_eq!(p2.characters, p.characters);
        for (a, b) in p.lines().iter().zip(p2.lines().iter()) {
            assert_eq!(a.as_line(), b.as_line());
            assert!((a.start - b.start).abs() < 0.01, "{} vs {}", a.start, b.start);
        }
        assert_eq!(p2.chapters().iter().map(|c| c.1.clone()).collect::<Vec<_>>(), vec!["導入", "本編"]);
    }

    #[test]
    fn relayout_moves_attached_items() {
        let mut p = parse(SAMPLE).unwrap();
        let ids: Vec<String> = p.lines().iter().map(|i| i.id.clone()).collect();
        let mut d = HashMap::new();
        for id in &ids {
            d.insert(id.clone(), 5.0);
        }
        relayout(&mut p, &d);
        let ls = p.lines();
        assert!((ls[0].duration - 5.0).abs() < 1e-9);
        assert!((ls[1].start - (ls[0].end() + p.settings.line_gap)).abs() < 1e-6);
        // second scene stays between line 2 and line 3
        let s2 = p.chapters()[1].0;
        assert!(s2 >= ls[1].end() && s2 <= ls[2].start + 1e-6, "{s2}");
    }

    /// The AI learns the language from the documentation: its examples must work.
    #[test]
    fn examples_in_the_documentation_are_valid() {
        let mut blocks = 0;
        for (n, b) in SPEC.split("```").enumerate() {
            let code = b.split_once('\n').map_or("", |x| x.1);
            if n % 2 == 1 && code.contains('@') {
                parse(code).unwrap_or_else(|e| panic!("{code}\n{}", e[0]));
                blocks += 1;
            }
        }
        assert!(blocks >= 3);
        let p = parse("@shape table \"項目|A\\n速さ|速い\"\n@telop \"x\" motion=wave\n@effect snow\n@scene \"a\" transition=circle\n@se \"builtin:se/pon\"").unwrap();
        assert!(p.items.iter().any(|i| matches!(&i.kind, ItemKind::Shape { text, .. } if text.lines().count() == 2)));
    }
}
