//! Built-in formant synthesizer. Always available (offline, Android, CI).
//!
//! v2.1: five voice presets, a smoother glottal source with spectral tilt and aspiration,
//! five formants, proper stop closures + bursts, fricative noise shaped per consonant,
//! Tokyo-style pitch accent with declination and question rise, long vowels, and a
//! click-free, DC-free, soft-limited output.

use super::{Engine, SynthRequest};
use crate::audio::Clip;
use crate::kana::{moras, Mora};
use std::f32::consts::PI;

pub struct Builtin;

const RATE: u32 = 24_000;

/// A voice preset: base pitch, formant scaling (vocal tract length), source character.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VoicePreset {
    pub id: &'static str,
    pub label: &'static str,
    f0: f32,
    formant_scale: f32,
    /// 0 = smooth, 1 = very buzzy
    buzz: f32,
    breath: f32,
    vibrato: f32,
    /// robot: flat pitch, ring modulation
    robot: bool,
    /// pitch range of the accent (ratio)
    range: f32,
}

pub const PRESETS: [VoicePreset; 5] = [
    VoicePreset { id: "yukkuri", label: "ゆっくり", f0: 245.0, formant_scale: 1.08, buzz: 0.85, breath: 0.03, vibrato: 0.004, robot: false, range: 0.10 },
    VoicePreset { id: "female", label: "女性", f0: 225.0, formant_scale: 1.12, buzz: 0.35, breath: 0.08, vibrato: 0.010, robot: false, range: 0.22 },
    VoicePreset { id: "male", label: "男性", f0: 120.0, formant_scale: 0.92, buzz: 0.45, breath: 0.05, vibrato: 0.008, robot: false, range: 0.20 },
    VoicePreset { id: "child", label: "子供", f0: 300.0, formant_scale: 1.25, buzz: 0.30, breath: 0.07, vibrato: 0.012, robot: false, range: 0.25 },
    VoicePreset { id: "robot", label: "ロボット", f0: 150.0, formant_scale: 1.0, buzz: 1.0, breath: 0.0, vibrato: 0.0, robot: true, range: 0.0 },
];

/// Preset by id; Bouyomi-style ids (f1, m1, r1 …) map to the closest preset.
pub fn preset(id: &str) -> VoicePreset {
    let id = match id {
        "f1" | "" => "yukkuri",
        "f2" | "imd1" => "female",
        "m1" | "m2" => "male",
        "r1" | "dvd" => "robot",
        "jgr" => "child",
        x => x,
    };
    PRESETS.iter().copied().find(|p| p.id == id).unwrap_or(PRESETS[0])
}

/// (frequency, bandwidth) of F1..F5 for a vowel (adult male reference, scaled by the preset).
fn formants(v: char) -> [(f32, f32); 5] {
    match v {
        'a' => [(750.0, 90.0), (1200.0, 100.0), (2550.0, 140.0), (3500.0, 200.0), (4300.0, 250.0)],
        'i' => [(290.0, 60.0), (2250.0, 100.0), (2950.0, 140.0), (3600.0, 200.0), (4300.0, 250.0)],
        'u' => [(330.0, 70.0), (1300.0, 110.0), (2350.0, 140.0), (3400.0, 200.0), (4300.0, 250.0)],
        'e' => [(470.0, 70.0), (1900.0, 100.0), (2600.0, 140.0), (3500.0, 200.0), (4300.0, 250.0)],
        'o' => [(500.0, 80.0), (850.0, 90.0), (2450.0, 140.0), (3400.0, 200.0), (4300.0, 250.0)],
        // ん: nasal murmur
        'N' => [(250.0, 100.0), (1050.0, 200.0), (2300.0, 300.0), (3400.0, 300.0), (4300.0, 300.0)],
        _ => [(500.0, 90.0), (1500.0, 110.0), (2500.0, 150.0), (3500.0, 200.0), (4300.0, 250.0)],
    }
}

#[derive(Clone, Copy, Default)]
struct Reso {
    y1: f32,
    y2: f32,
}

impl Reso {
    #[inline]
    fn run(&mut self, x: f32, f: f32, bw: f32) -> f32 {
        let f = f.min(RATE as f32 * 0.45);
        let r = (-PI * bw / RATE as f32).exp();
        let c = -r * r;
        let b = 2.0 * r * (2.0 * PI * f / RATE as f32).cos();
        let a = 1.0 - b - c;
        let y = a * x + b * self.y1 + c * self.y2;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Silence,
    /// stop closure (silent or voice bar for voiced stops)
    Closure { voiced: bool },
    /// stop release burst; centre frequency of the burst noise
    Burst { freq: f32 },
    /// fricative noise; centre frequency, voiced?
    Fric { freq: f32, voiced: bool },
    /// nasal / approximant / vowel (voiced, formant-filtered)
    Voiced,
}

#[derive(Clone, Debug)]
struct Seg {
    len: usize,
    kind: Kind,
    vowel: char,
    gain: f32,
    /// pitch multiplier relative to the base at segment end
    f0: f32,
}

/// Simple Tokyo accent: first mora low, rest high (heiban), with the drop on the last word of
/// a phrase; overall declination and a final fall (or rise for questions).
fn pitch_contour(ms: &[Mora]) -> Vec<f32> {
    let n = ms.len();
    let mut out = vec![1.0; n];
    let mut phrase_start = 0;
    let question = ms.iter().rev().find(|m| m.vowel != '_').is_none() || ms.last().is_some_and(|m| m.kana == "？" || m.kana == "?");
    for i in 0..=n {
        let end = i == n || ms[i].vowel == '_';
        if !end {
            continue;
        }
        let len = i - phrase_start;
        for (k, j) in (phrase_start..i).enumerate() {
            let rel = k as f32 / len.max(1) as f32;
            let mut v = if k == 0 && len > 1 { 0.86 } else { 1.0 };
            // phrase declination
            v *= 1.0 - 0.12 * rel;
            out[j] = v;
        }
        phrase_start = i + 1;
    }
    // sentence-level declination
    for (i, v) in out.iter_mut().enumerate() {
        *v *= 1.0 - 0.10 * (i as f32 / n.max(1) as f32);
    }
    // final: fall, or rise on questions
    let voiced: Vec<usize> = (0..n).filter(|&i| !matches!(ms[i].vowel, '_' | 'Q')).collect();
    if let Some(&last) = voiced.last() {
        if question {
            out[last] *= 1.28;
            if voiced.len() > 1 {
                out[voiced[voiced.len() - 2]] *= 1.06;
            }
        } else {
            out[last] *= 0.9;
        }
    }
    out
}

fn segments(ms: &[Mora], speed: u32) -> Vec<Seg> {
    let unit = 0.115 * 100.0 / speed.max(10) as f32;
    let samples = |s: f32| ((s * unit * RATE as f32) as usize).max(1);
    let pc = pitch_contour(ms);
    let mut out: Vec<Seg> = vec![];
    let mut prev_vowel = 'a';
    for (i, m) in ms.iter().enumerate() {
        let f0 = pc[i];
        match m.vowel {
            '_' => {
                let long = !(m.kana == "、" || m.kana == ",");
                out.push(Seg { len: samples(if long { 2.2 } else { 1.3 }), kind: Kind::Silence, vowel: prev_vowel, gain: 0.0, f0 });
            }
            'Q' => out.push(Seg { len: samples(0.85), kind: Kind::Closure { voiced: false }, vowel: prev_vowel, gain: 0.0, f0 }),
            '-' => out.push(Seg { len: samples(0.95), kind: Kind::Voiced, vowel: prev_vowel, gain: 0.95, f0 }),
            v => {
                let c = m.consonant;
                let stop = |out: &mut Vec<Seg>, voiced: bool, freq: f32, close: f32| {
                    out.push(Seg { len: samples(close), kind: Kind::Closure { voiced }, vowel: v, gain: if voiced { 0.12 } else { 0.0 }, f0 });
                    out.push(Seg { len: samples(0.09), kind: Kind::Burst { freq }, vowel: v, gain: if voiced { 0.45 } else { 0.6 }, f0 });
                };
                let mut vowel_len = 0.92;
                match c {
                    "k" | "ky" => { stop(&mut out, false, if v == 'i' { 3200.0 } else { 1800.0 }, 0.30); out.push(Seg { len: samples(0.12), kind: Kind::Fric { freq: 1800.0, voiced: false }, vowel: v, gain: 0.25, f0 }); vowel_len = 0.8 }
                    "g" | "gy" => { stop(&mut out, true, 1700.0, 0.22); vowel_len = 0.85 }
                    "t" => { stop(&mut out, false, 4200.0, 0.30); vowel_len = 0.82 }
                    "d" => { stop(&mut out, true, 3800.0, 0.22); vowel_len = 0.85 }
                    "p" | "py" => { stop(&mut out, false, 900.0, 0.30); vowel_len = 0.82 }
                    "b" | "by" => { stop(&mut out, true, 800.0, 0.22); vowel_len = 0.85 }
                    "s" => { out.push(Seg { len: samples(0.50), kind: Kind::Fric { freq: 6500.0, voiced: false }, vowel: v, gain: 0.55, f0 }); vowel_len = 0.78 }
                    "sh" => { out.push(Seg { len: samples(0.50), kind: Kind::Fric { freq: 3800.0, voiced: false }, vowel: v, gain: 0.6, f0 }); vowel_len = 0.78 }
                    "z" | "j" => { out.push(Seg { len: samples(0.32), kind: Kind::Fric { freq: if c == "z" { 6000.0 } else { 3700.0 }, voiced: true }, vowel: v, gain: 0.45, f0 }); vowel_len = 0.82 }
                    "ts" => { stop(&mut out, false, 5000.0, 0.22); out.push(Seg { len: samples(0.28), kind: Kind::Fric { freq: 6500.0, voiced: false }, vowel: v, gain: 0.5, f0 }); vowel_len = 0.75 }
                    "ch" => { stop(&mut out, false, 3800.0, 0.22); out.push(Seg { len: samples(0.30), kind: Kind::Fric { freq: 3800.0, voiced: false }, vowel: v, gain: 0.55, f0 }); vowel_len = 0.75 }
                    "h" | "hy" => { out.push(Seg { len: samples(0.32), kind: Kind::Fric { freq: if v == 'i' { 3300.0 } else { 1400.0 }, voiced: false }, vowel: v, gain: 0.28, f0 }); vowel_len = 0.85 }
                    "f" => { out.push(Seg { len: samples(0.32), kind: Kind::Fric { freq: 1200.0, voiced: false }, vowel: v, gain: 0.25, f0 }); vowel_len = 0.85 }
                    "n" | "ny" | "m" | "my" => { out.push(Seg { len: samples(0.32), kind: Kind::Voiced, vowel: 'N', gain: 0.55, f0 }); vowel_len = 0.85 }
                    "r" | "ry" => { out.push(Seg { len: samples(0.10), kind: Kind::Voiced, vowel: 'N', gain: 0.5, f0 }); vowel_len = 0.92 }
                    "y" => { out.push(Seg { len: samples(0.16), kind: Kind::Voiced, vowel: 'i', gain: 0.75, f0 }); vowel_len = 0.88 }
                    "w" | "v" => { out.push(Seg { len: samples(0.16), kind: Kind::Voiced, vowel: 'u', gain: 0.75, f0 }); vowel_len = 0.88 }
                    _ => {}
                }
                let (vv, g) = if v == 'N' { ('N', 0.6) } else { (v, 1.0) };
                // devoiced i/u between voiceless consonants (す・し at the end sound whispery)
                let devoice = matches!(v, 'i' | 'u') && matches!(c, "s" | "sh" | "k" | "t" | "ts" | "ch" | "h" | "p" | "f")
                    && ms.get(i + 1).is_none_or(|n| matches!(n.vowel, '_') || matches!(n.consonant, "s" | "sh" | "k" | "t" | "ts" | "ch" | "h" | "p" | "f"));
                if devoice {
                    out.push(Seg { len: samples(0.35), kind: Kind::Fric { freq: 2500.0, voiced: false }, vowel: vv, gain: 0.12, f0 });
                } else {
                    out.push(Seg { len: samples(vowel_len), kind: Kind::Voiced, vowel: vv, gain: g, f0 });
                }
                prev_vowel = vv;
            }
        }
    }
    out
}

struct Rng(u32);
impl Rng {
    #[inline]
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 as f32 / u32::MAX as f32) * 2.0 - 1.0
    }
}

/// Render segments to samples.
fn render(segs: &[Seg], p: VoicePreset, pitch: u32) -> Vec<f32> {
    let base = p.f0 * pitch as f32 / 100.0;
    let total: usize = segs.iter().map(|s| s.len).sum();
    let mut out = Vec::with_capacity(total + RATE as usize / 5);
    let mut res = [Reso::default(); 5];
    let mut nres = Reso::default();
    let mut phase = 0.0f32;
    let mut rng = Rng(0x2468_ace1);
    let mut cur_f: [f32; 5] = formants(segs.first().map_or('a', |s| s.vowel)).map(|x| x.0 * p.formant_scale);
    let mut cur_bw: [f32; 5] = formants('a').map(|x| x.1);
    let mut cur_g = 0.0f32;
    let mut cur_voice = 0.0f32;
    let mut cur_f0 = base * segs.first().map_or(1.0, |s| s.f0);
    let mut tilt = 0.0f32;
    let mut n = 0usize;
    for s in segs {
        let target = formants(s.vowel);
        let voice_target = match s.kind {
            Kind::Voiced => 1.0,
            Kind::Closure { voiced: true } => 0.25,
            Kind::Fric { voiced: true, .. } => 0.5,
            Kind::Burst { .. } => 0.0,
            _ => 0.0,
        };
        let (noise_amt, noise_f) = match s.kind {
            Kind::Burst { freq } => (1.0, freq),
            Kind::Fric { freq, .. } => (1.0, freq),
            _ => (0.0, 1000.0),
        };
        for i in 0..s.len {
            // coarticulation: formants glide, gains ramp (no clicks)
            let fk = 0.0035;
            for j in 0..5 {
                cur_f[j] += (target[j].0 * p.formant_scale - cur_f[j]) * fk;
                cur_bw[j] += (target[j].1 - cur_bw[j]) * fk;
            }
            let gk = if matches!(s.kind, Kind::Burst { .. }) { 0.03 } else { 0.006 };
            cur_g += (s.gain - cur_g) * gk;
            cur_voice += (voice_target - cur_voice) * 0.01;
            cur_f0 += (base * s.f0 - cur_f0) * 0.0015;
            let t = n as f32 / RATE as f32;
            let vib = 1.0 + p.vibrato * (2.0 * PI * 5.2 * t).sin() + p.vibrato * 0.5 * rng.next() * 0.2;
            let f0 = if p.robot { base } else { cur_f0 * vib };
            phase += f0 / RATE as f32;
            if phase >= 1.0 {
                phase -= 1.0;
            }
            // LF-ish glottal flow derivative: open phase rise, sharp closure; buzz shortens the open phase
            let open = 0.7 - 0.25 * p.buzz;
            let g = if phase < open {
                let x = phase / open;
                (PI * x).sin() * (1.0 - x * 0.3)
            } else {
                0.0
            };
            // spectral tilt: one-pole low-pass, less for buzzy voices
            let a = 0.35 + 0.5 * (1.0 - p.buzz);
            tilt += (g - tilt) * (1.0 - a);
            let glottal = (g * p.buzz + tilt * (1.0 - p.buzz)) - 0.35;
            let aspiration = rng.next() * p.breath * (if phase < open { 1.0 } else { 0.4 });
            let src = (glottal + aspiration) * cur_voice;

            let mut y = 0.0;
            let amps = [1.0, 0.7, 0.45, 0.25, 0.15];
            for j in 0..5 {
                y += res[j].run(src, cur_f[j], cur_bw[j]) * amps[j];
            }
            // frication / burst: band-limited noise
            if noise_amt > 0.0 {
                let env = match s.kind {
                    Kind::Burst { .. } => (1.0 - i as f32 / s.len.max(1) as f32).powi(2),
                    _ => {
                        let x = i as f32 / s.len.max(1) as f32;
                        (x * 6.0).min(1.0) * ((1.0 - x) * 4.0).min(1.0)
                    }
                };
                let nz = nres.run(rng.next(), noise_f, noise_f * 0.6);
                y += nz * env * noise_amt * 2.2;
            }
            if p.robot {
                y *= 0.6 + 0.4 * (2.0 * PI * 60.0 * t).sin();
            }
            out.push(y * cur_g);
            n += 1;
        }
    }
    out.extend(std::iter::repeat_n(0.0, RATE as usize / 10));
    out
}

/// DC removal, fade edges, soft-limit and normalise to `peak`.
fn finish(mut v: Vec<f32>, peak: f32) -> Vec<f32> {
    // gentle 2-tap smoothing tames aliasing of the sharp glottal closure
    let mut prev = 0.0f32;
    for s in v.iter_mut() {
        let x = *s;
        *s = 0.6 * x + 0.4 * prev;
        prev = x;
    }
    // DC blocker
    let (mut x1, mut y1) = (0.0f32, 0.0f32);
    for s in v.iter_mut() {
        let y = *s - x1 + 0.995 * y1;
        x1 = *s;
        y1 = y;
        *s = y;
    }
    let fade = (RATE as usize / 200).min(v.len() / 2);
    for i in 0..fade {
        let g = i as f32 / fade as f32;
        v[i] *= g;
        let j = v.len() - 1 - i;
        v[j] *= g;
    }
    let m = v.iter().fold(0.0f32, |m, s| m.max(s.abs())).max(1e-6);
    for s in v.iter_mut() {
        // soft knee so loud bursts never clip
        let x = *s / m * 1.15;
        *s = x.tanh() / 1.15f32.tanh() * peak;
    }
    v
}

impl Engine for Builtin {
    fn synth(&self, req: &SynthRequest) -> Result<Clip, String> {
        let ms = moras(&req.reading);
        if ms.is_empty() {
            return Ok(Clip::silence(RATE, 0.2));
        }
        let p = preset(&req.voice);
        let segs = segments(&ms, req.speed);
        let raw = render(&segs, p, req.pitch);
        let out = finish(raw, 0.7 * (req.volume as f32 / 100.0).clamp(0.0, 1.4));
        Ok(Clip { rate: RATE, samples: out })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req(reading: &str, voice: &str) -> SynthRequest {
        SynthRequest { text: String::new(), reading: reading.into(), voice: voice.into(), speed: 100, pitch: 100, volume: 100 }
    }

    #[test]
    fn speed_changes_length() {
        let mk = |speed| SynthRequest { speed, ..req("ゆっくりしていってね", "") };
        let slow = Builtin.synth(&mk(80)).unwrap();
        let fast = Builtin.synth(&mk(160)).unwrap();
        assert!(slow.duration() > fast.duration() * 1.5);
        assert!(slow.peak() > 0.5 && slow.peak() <= 0.71);
        assert!(slow.samples.iter().all(|s| s.is_finite()));
    }

    #[test]
    fn every_preset_is_clean() {
        for p in PRESETS {
            let c = Builtin.synth(&req("きょうはいいてんきですね？ちょっとさんぽにいこう。", p.id)).unwrap();
            assert!(c.samples.iter().all(|s| s.is_finite()), "{}", p.id);
            assert!(c.peak() <= 0.701, "{} clips: {}", p.id, c.peak());
            assert!(c.peak() > 0.5, "{} too quiet", p.id);
            // no clicks: sample-to-sample jumps stay small
            // (fricatives are legitimately high-frequency, so look at the low-passed signal)
            let mut lp = 0.0f32;
            let smooth: Vec<f32> = c.samples.iter().map(|s| { lp += (s - lp) * 0.5; lp }).collect();
            let jump = smooth.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
            assert!(jump < 0.5, "{} has a click ({jump})", p.id);
            // starts and ends silent
            assert!(c.samples[0].abs() < 1e-3 && c.samples.last().unwrap().abs() < 1e-3);
            // no DC offset
            let dc = c.samples.iter().sum::<f32>() / c.samples.len() as f32;
            assert!(dc.abs() < 0.01, "{} dc {dc}", p.id);
        }
    }

    #[test]
    fn presets_sound_different() {
        let a = Builtin.synth(&req("あいうえお", "male")).unwrap();
        let b = Builtin.synth(&req("あいうえお", "child")).unwrap();
        // zero-crossing rate is a cheap pitch/brightness proxy
        let zcr = |c: &Clip| c.samples.windows(2).filter(|w| (w[0] < 0.0) != (w[1] < 0.0)).count() as f32 / c.samples.len() as f32;
        assert!(zcr(&b) > zcr(&a) * 1.2, "{} vs {}", zcr(&b), zcr(&a));
    }

    #[test]
    fn question_rises() {
        let ms = moras("いく？");
        let pc = pitch_contour(&ms);
        let last = (0..ms.len()).rev().find(|&i| ms[i].vowel != '_').unwrap();
        assert!(pc[last] > pc[0]);
        let ms = moras("いく。");
        let pc = pitch_contour(&ms);
        let last = (0..ms.len()).rev().find(|&i| ms[i].vowel != '_').unwrap();
        assert!(pc[last] < 1.0);
    }

    #[test]
    fn bouyomi_ids_map() {
        assert_eq!(preset("m1").id, "male");
        assert_eq!(preset("r1").id, "robot");
        assert_eq!(preset("nope").id, "yukkuri");
    }
}
