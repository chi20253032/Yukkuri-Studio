//! Voice synthesis: engine abstraction, phoneme timing and lip-sync data.

pub mod bouyomi;
pub mod bouyomi_setup;
pub mod builtin;
pub mod voicevox;

use crate::audio::Clip;
use crate::kana::{self, Mora};
use crate::model::{Character, Expression, Line, MoraTune, VoiceEngineKind};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct EngineConfig {
    /// BouyomiChan install folder (used to auto-start the standalone bridge when the plugin is not loaded).
    pub bouyomi_dir: String,
    /// host:port of the Yukkuri Studio BouyomiChan plugin / bridge.
    pub bouyomi_addr: String,
    /// Base URL of a VOICEVOX compatible engine.
    pub voicevox_url: String,
    /// Fall back to the built-in voice when the selected engine is unreachable.
    pub fallback_builtin: bool,
    /// Start BouyomiChan automatically when its voice is needed (and when the app starts).
    pub bouyomi_autostart: bool,
}

impl Default for EngineConfig {
    fn default() -> Self {
        EngineConfig { bouyomi_dir: String::new(), bouyomi_addr: "127.0.0.1:50801".into(), voicevox_url: "http://127.0.0.1:50021".into(), fallback_builtin: true, bouyomi_autostart: true }
    }
}

/// Request passed to an engine.
#[derive(Debug, Clone)]
pub struct SynthRequest {
    pub text: String,
    pub reading: String,
    pub voice: String,
    pub speed: u32,
    pub pitch: u32,
    pub volume: u32,
    pub expression: Expression,
    /// 0..1 strength of the expression.
    pub emotion: f32,
    /// Accent edits per mora (built-in voice and VOICEVOX).
    pub tune: Vec<MoraTune>,
}

/// Result of synthesis with lip-sync timing.
#[derive(Debug, Clone)]
pub struct Voiced {
    pub clip: Clip,
    /// (start time, vowel) per mora; vowel in a,i,u,e,o,N,Q,_
    pub visemes: Vec<(f64, char)>,
    /// RMS envelope every 10 ms, normalized 0..1.
    pub envelope: Vec<f32>,
    /// Which engine actually produced the audio.
    pub engine: VoiceEngineKind,
}

impl Voiced {
    /// Mouth shape at time `t` (seconds from line start): (vowel, openness 0..1).
    pub fn mouth(&self, t: f64) -> (char, f32) {
        if t < 0.0 || t >= self.clip.duration() {
            return ('n', 0.0);
        }
        let idx = ((t / 0.01) as usize).min(self.envelope.len().saturating_sub(1));
        let amp = self.envelope.get(idx).copied().unwrap_or(0.0);
        let v = self.visemes.iter().rev().find(|(s, _)| *s <= t).map(|(_, v)| *v).unwrap_or('n');
        if amp < 0.08 || !matches!(v, 'a' | 'i' | 'u' | 'e' | 'o') {
            return ('n', 0.0);
        }
        (v, (amp * 1.4).min(1.0))
    }
}

pub trait Engine {
    fn synth(&self, req: &SynthRequest) -> Result<Clip, String>;
}

fn mora_weight(m: &Mora) -> f64 {
    match m.vowel {
        '_' => {
            if m.kana == "、" {
                1.6
            } else {
                2.2
            }
        }
        'Q' => 0.7,
        'N' => 0.9,
        _ => 1.0 + 0.15 * m.consonant.len() as f64,
    }
}

/// Distribute moras over the voiced portion of the clip.
pub fn align_visemes(reading: &str, clip: &Clip) -> (Vec<(f64, char)>, Vec<f32>) {
    let env = clip.envelope(0.01);
    let peak = env.iter().fold(0.0f32, |m, v| m.max(*v)).max(1e-6);
    let norm: Vec<f32> = env.iter().map(|v| v / peak).collect();
    let first = norm.iter().position(|v| *v > 0.06).unwrap_or(0) as f64 * 0.01;
    let last = (norm.iter().rposition(|v| *v > 0.06).unwrap_or(norm.len()) + 1) as f64 * 0.01;
    let moras = kana::moras(reading);
    let total: f64 = moras.iter().map(mora_weight).sum::<f64>().max(1e-6);
    let span = (last - first).max(0.01);
    let mut t = first;
    let mut out = Vec::with_capacity(moras.len());
    for m in &moras {
        out.push((t, m.vowel));
        t += span * mora_weight(m) / total;
    }
    (out, norm)
}

/// Synthesize a line using the character's voice, falling back as configured.
pub fn synth_line(cfg: &EngineConfig, ch: &Character, line: &Line) -> Result<Voiced, String> {
    synth_line_tuned(cfg, ch, line, &[])
}

/// (speed, pitch) factors of an expression at full strength.
fn emotion_factors(e: Expression) -> (f32, f32) {
    match e {
        Expression::Normal => (1.0, 1.0),
        Expression::Happy => (1.05, 1.07),
        Expression::Angry => (1.08, 0.96),
        Expression::Sad => (0.86, 0.93),
        Expression::Surprised => (1.10, 1.14),
        Expression::Smug => (0.94, 0.97),
    }
}

/// Like `synth_line` with per-mora accent edits.
pub fn synth_line_tuned(cfg: &EngineConfig, ch: &Character, line: &Line, tune: &[MoraTune]) -> Result<Voiced, String> {
    let reading = match &line.reading {
        Some(r) if !r.trim().is_empty() => kana::to_reading(r),
        _ => kana::to_reading(&line.text),
    };
    let emotion = if ch.voice.emotion.is_finite() { ch.voice.emotion.clamp(0.0, 1.0) } else { 0.0 };
    let (es, ep) = emotion_factors(line.expression);
    let scale = |v: u32, f: f32| (v as f32 * (1.0 + (f - 1.0) * emotion)).round() as u32;
    let req = SynthRequest {
        text: kana::display_text(&line.text),
        reading: reading.clone(),
        voice: ch.voice.voice.clone(),
        speed: scale(line.speed.unwrap_or(ch.voice.speed), es).clamp(50, 300),
        pitch: scale(line.pitch.unwrap_or(ch.voice.pitch), ep).clamp(50, 200),
        volume: 100,
        expression: line.expression,
        emotion,
        tune: tune.to_vec(),
    };
    let primary: Result<Clip, String> = match ch.voice.engine {
        VoiceEngineKind::Bouyomi => {
            if cfg.bouyomi_autostart {
                bouyomi_setup::ensure_started(&cfg.bouyomi_dir, &cfg.bouyomi_addr);
            }
            bouyomi::ensure_bridge(cfg);
            bouyomi::Bouyomi::new(&cfg.bouyomi_addr).synth(&req)
        }
        VoiceEngineKind::Voicevox => voicevox::Voicevox::new(&cfg.voicevox_url).synth(&req),
        VoiceEngineKind::Builtin => builtin::Builtin.synth(&req),
    };
    let (clip, engine) = match primary {
        Ok(c) => (c, ch.voice.engine),
        Err(e) if cfg.fallback_builtin && ch.voice.engine != VoiceEngineKind::Builtin => {
            let _ = e;
            (builtin::Builtin.synth(&req)?, VoiceEngineKind::Builtin)
        }
        Err(e) => return Err(e),
    };
    let clip = clip.trim_silence(0.004).resample(crate::audio::MIX_RATE);
    let (visemes, envelope) = align_visemes(&reading, &clip);
    Ok(Voiced { clip, visemes, envelope, engine })
}

/// Cheap pitch shift: resample by `factor` (changes pitch and length together).
pub fn pitch_resample(clip: &Clip, factor: f64) -> Clip {
    if (factor - 1.0).abs() < 1e-3 {
        return clip.clone();
    }
    // play back `factor` times faster: treat as if recorded at rate*factor
    let c = Clip { rate: (clip.rate as f64 * factor) as u32, samples: clip.samples.clone() };
    c.resample(clip.rate)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Expression, Character};

    #[test]
    fn builtin_line_has_visemes() {
        let mut ch = Character::preset_a();
        ch.voice.engine = VoiceEngineKind::Builtin;
        let line = Line {
            character: "reimu".into(),
            text: "ゆっくりしていってね".into(),
            reading: None,
            expression: Expression::Normal,
            speed: None,
            pitch: None,
            volume: None,
            emphasis: vec![],
        };
        let v = synth_line(&EngineConfig::default(), &ch, &line).unwrap();
        assert!(v.clip.duration() > 0.5 && v.clip.duration() < 4.0, "{}", v.clip.duration());
        assert_eq!(v.visemes.len(), kana::moras("ゆっくりしていってね").len());
        let opened = (0..100).map(|i| v.mouth(v.clip.duration() * i as f64 / 100.0)).filter(|m| m.1 > 0.0).count();
        assert!(opened > 20);
    }

    #[test]
    fn bouyomi_unreachable_falls_back() {
        let ch = Character::preset_a();
        let cfg = EngineConfig { bouyomi_dir: String::new(), bouyomi_addr: "127.0.0.1:1".into(), ..Default::default() };
        let line = Line {
            character: "reimu".into(),
            text: "てすと".into(),
            reading: None,
            expression: Expression::Normal,
            speed: None,
            pitch: None,
            volume: None,
            emphasis: vec![],
        };
        let v = synth_line(&cfg, &ch, &line).unwrap();
        assert_eq!(v.engine, VoiceEngineKind::Builtin);
        let strict = EngineConfig { fallback_builtin: false, ..cfg };
        assert!(synth_line(&strict, &ch, &line).is_err());
    }
}
