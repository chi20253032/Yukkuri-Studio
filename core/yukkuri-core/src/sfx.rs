//! Built-in sound effects and background music, synthesized on the fly (no files, no licences).
//! Referenced like files with the path `builtin:se/<id>` or `builtin:bgm/<id>`.

use crate::audio::{Clip, MIX_RATE};
use std::collections::HashMap;
use std::f32::consts::TAU;
use std::sync::{Arc, Mutex};

pub const PREFIX: &str = "builtin:";

/// (id, label, what it suits)
pub const SE: &[(&str, &str, &str)] = &[
    ("pon", "ポン", "テロップの登場"),
    ("pikon", "ピコン", "ひらめき・通知"),
    ("correct", "ピンポン", "正解"),
    ("wrong", "ブブー", "不正解"),
    ("don", "ドン", "強調・衝撃"),
    ("whoosh", "シュッ", "場面転換・移動"),
    ("sparkle", "キラーン", "すごい・美しい"),
    ("shock", "ガーン", "ショック"),
    ("drumroll", "ドラムロール", "発表の前"),
    ("tada", "ジャジャーン", "発表・達成"),
    ("click", "カチッ", "操作・選択"),
    ("typing", "カタカタ", "文字入力"),
    ("laser", "ピューン", "ゲーム・SF"),
    ("bell", "チーン", "終わり・残念"),
];

pub const BGM: &[(&str, &str, &str)] = &[
    ("calm", "おだやか", "解説・雑談"),
    ("pop", "ポップ", "楽しい・紹介"),
    ("mystery", "ミステリー", "謎・考察"),
    ("tension", "緊張", "対決・ピンチ"),
    ("ending", "エンディング", "まとめ"),
];

pub fn exists(path: &str) -> bool {
    match path.strip_prefix(PREFIX) {
        Some(p) => match p.split_once('/') {
            Some(("se", id)) => SE.iter().any(|s| s.0 == id),
            Some(("bgm", id)) => BGM.iter().any(|s| s.0 == id),
            _ => false,
        },
        None => false,
    }
}

/// Generated clip (cached).
pub fn load(path: &str) -> Option<Clip> {
    static CACHE: once_cell::sync::Lazy<Mutex<HashMap<String, Arc<Clip>>>> = once_cell::sync::Lazy::new(Default::default);
    if !exists(path) {
        return None;
    }
    if let Some(c) = CACHE.lock().unwrap_or_else(|e| e.into_inner()).get(path) {
        return Some((**c).clone());
    }
    let (kind, id) = path.strip_prefix(PREFIX)?.split_once('/')?;
    let mut samples = if kind == "se" { se(id) } else { bgm(id) };
    let peak = samples.iter().fold(0.0f32, |m, v| m.max(v.abs())).max(1e-6);
    samples.iter_mut().for_each(|v| *v *= 0.7 / peak);
    if kind == "se" {
        let n = samples.len();
        for i in 0..n.min(480) {
            samples[n - 1 - i] *= i as f32 / 480.0;
        }
    }
    let c = Arc::new(Clip { rate: MIX_RATE, samples });
    CACHE.lock().unwrap_or_else(|e| e.into_inner()).insert(path.into(), c.clone());
    Some((*c).clone())
}

struct Buf(Vec<f32>);
struct Rng(u32);
impl Rng {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f32 / u32::MAX as f32 * 2.0 - 1.0
    }
}

fn midi(n: f32) -> f32 {
    440.0 * 2f32.powf((n - 69.0) / 12.0)
}

impl Buf {
    fn new(secs: f32) -> Buf {
        Buf(vec![0.0; (secs * MIX_RATE as f32) as usize])
    }
    /// `wrap`: tails continue at the beginning, so loops have no seam.
    fn add(&mut self, at: f32, len: f32, wrap: bool, mut f: impl FnMut(f32) -> f32) {
        let s0 = (at * MIX_RATE as f32) as usize;
        let n = self.0.len();
        for i in 0..(len * MIX_RATE as f32) as usize {
            let k = s0 + i;
            if k >= n && !wrap {
                break;
            }
            self.0[k % n] += f(i as f32 / MIX_RATE as f32);
        }
    }
    /// Plucked / mallet tone.
    fn pluck(&mut self, at: f32, freq: f32, amp: f32, decay: f32, wrap: bool) {
        self.add(at, decay * 5.0, wrap, |t| {
            let e = (t / 0.004).min(1.0) * (-t / decay).exp() * (((decay * 5.0 - t) / 0.02).clamp(0.0, 1.0));
            let p = TAU * freq * t;
            (p.sin() + 0.35 * (2.0 * p).sin() * (-t / decay * 1.5).exp() + 0.12 * (4.0 * p).sin() * (-t / decay * 4.0).exp()) * e * amp
        });
    }
    fn pad(&mut self, at: f32, freq: f32, amp: f32, len: f32, wrap: bool) {
        self.add(at, len + 0.4, wrap, |t| {
            let e = (t / 0.35).min(1.0) * ((len + 0.4 - t) / 0.4).clamp(0.0, 1.0);
            let p = TAU * freq * t;
            (p.sin() + (p * 1.003).sin() * 0.8 + 0.3 * (2.0 * p).sin() + 0.1 * (3.0 * p).sin()) * e * amp
        });
    }
    fn kick(&mut self, at: f32, amp: f32, wrap: bool) {
        self.add(at, 0.3, wrap, |t| (TAU * (48.0 * t + 9.0 * (1.0 - (-t * 28.0).exp()) / 2.8)).sin() * (-t * 13.0).exp() * amp * ((0.3 - t) / 0.02).min(1.0));
    }
    fn noise(&mut self, at: f32, len: f32, amp: f32, decay: f32, bright: bool, wrap: bool, r: &mut Rng) {
        let mut lp = 0.0;
        self.add(at, len, wrap, |t| {
            let x = r.next();
            lp += (x - lp) * 0.25;
            (if bright { x - lp } else { lp }) * (-t / decay).exp() * amp * ((len - t) / 0.01).clamp(0.0, 1.0)
        });
    }
}

fn se(id: &str) -> Vec<f32> {
    let mut r = Rng(0x1357_9bdf);
    let mut b;
    match id {
        "pon" => {
            b = Buf::new(0.35);
            b.add(0.0, 0.35, false, |t| (TAU * (620.0 * t + 6.0 * (1.0 - (-t * 40.0).exp()))).sin() * (-t * 16.0).exp());
        }
        "pikon" => {
            b = Buf::new(0.7);
            b.pluck(0.0, midi(88.0), 0.8, 0.07, false);
            b.pluck(0.08, midi(95.0), 1.0, 0.14, false);
        }
        "correct" => {
            b = Buf::new(1.3);
            for (i, n) in [88.0, 84.0, 88.0, 84.0].iter().enumerate() {
                b.pluck(i as f32 * 0.16, midi(*n), 1.0, 0.16, false);
            }
        }
        "wrong" => {
            b = Buf::new(0.75);
            for (a, l) in [(0.0, 0.18), (0.24, 0.48)] {
                b.add(a, l, false, |t| {
                    let sq = |f: f32| if (f * t).fract() < 0.5 { 1.0 } else { -1.0 };
                    (sq(155.0) + sq(164.0)) * 0.4 * ((l - t) / 0.02).min(1.0) * (t / 0.003).min(1.0)
                });
            }
        }
        "don" => {
            b = Buf::new(1.0);
            b.add(0.0, 1.0, false, |t| (TAU * (42.0 * t + 4.0 * (1.0 - (-t * 18.0).exp()))).sin() * (-t * 5.0).exp());
            b.noise(0.0, 0.3, 0.7, 0.05, false, false, &mut r);
        }
        "whoosh" => {
            b = Buf::new(0.45);
            let (mut lo, mut bp) = (0.0f32, 0.0f32);
            b.add(0.0, 0.45, false, |t| {
                let q = t / 0.45;
                let f = 2.0 * (std::f32::consts::PI * (500.0 + 4200.0 * (q * std::f32::consts::PI).sin()) / MIX_RATE as f32).sin();
                lo += f * bp;
                let hi = r.next() - lo - 0.6 * bp;
                bp += f * hi;
                bp * (q * std::f32::consts::PI).sin().powi(2)
            });
        }
        "sparkle" => {
            b = Buf::new(1.4);
            for (i, n) in [84.0, 88.0, 91.0, 96.0, 100.0, 103.0].iter().enumerate() {
                b.pluck(i as f32 * 0.055, midi(*n), 0.6, 0.2, false);
            }
        }
        "shock" => {
            b = Buf::new(1.8);
            for n in [38.0, 44.0, 50.0, 51.0, 57.0] {
                b.pluck(0.0, midi(n), 0.7, 0.35, false);
            }
            b.noise(0.0, 0.2, 0.5, 0.04, false, false, &mut r);
        }
        "drumroll" => {
            b = Buf::new(2.6);
            let mut t = 0.0;
            while t < 2.1 {
                b.noise(t, 0.06, 0.3 + 0.25 * t, 0.02, false, false, &mut r);
                t += 0.036;
            }
            b.kick(2.15, 1.4, false);
            b.noise(2.15, 0.42, 0.9, 0.12, true, false, &mut r);
        }
        "tada" => {
            b = Buf::new(1.9);
            for (at, notes, len) in [(0.0, [60.0, 64.0, 67.0, 72.0], 0.12), (0.17, [65.0, 69.0, 72.0, 77.0], 1.2)] {
                for n in notes {
                    let f = midi(n);
                    b.add(at, len, false, |t| {
                        let e = (t / 0.015).min(1.0) * ((len - t) / (len * 0.6)).clamp(0.0, 1.0);
                        (1..=6).map(|h| (TAU * f * h as f32 * t).sin() / h as f32).sum::<f32>() * e * 0.3
                    });
                }
            }
        }
        "click" => {
            b = Buf::new(0.08);
            b.noise(0.0, 0.03, 1.0, 0.004, true, false, &mut r);
            b.pluck(0.0, 1900.0, 0.4, 0.006, false);
        }
        "typing" => {
            b = Buf::new(1.2);
            let mut t = 0.0;
            while t < 1.1 {
                b.noise(t, 0.03, 0.7 + 0.3 * r.next(), 0.006, true, false, &mut r);
                t += 0.075 + 0.03 * r.next();
            }
        }
        "laser" => {
            b = Buf::new(0.45);
            let mut ph = 0.0f32;
            b.add(0.0, 0.45, false, |t| {
                ph += (250.0 + 2200.0 * (-t * 9.0).exp()) / MIX_RATE as f32;
                (if ph.fract() < 0.5 { 0.7 } else { -0.7 }) * (-t * 6.0).exp()
            });
        }
        _ => {
            // bell
            b = Buf::new(2.4);
            for (k, a, d) in [(1.0, 1.0, 0.5), (2.76, 0.6, 0.3), (5.4, 0.35, 0.15)] {
                b.add(0.0, 2.4, false, |t| (TAU * 1050.0 * k * t).sin() * (-t / d).exp() * a * (t / 0.002).min(1.0));
            }
        }
    }
    b.0
}

/// Seamless 8-bar loops from chord progressions.
fn bgm(id: &str) -> Vec<f32> {
    let mut r = Rng(0x2468_ace1);
    // (bpm, chords as root + intervals, melody pool, drums, pad level)
    type Chord = [f32; 4];
    let (bpm, chords, drums, pad): (f32, [Chord; 8], u8, f32) = match id {
        "calm" => (84.0, [[48., 64., 67., 71.], [45., 60., 64., 67.], [53., 60., 65., 69.], [43., 59., 62., 67.], [48., 64., 67., 71.], [52., 59., 64., 67.], [53., 60., 65., 69.], [43., 59., 65., 67.]], 0, 0.16),
        "pop" => (124.0, [[48., 64., 67., 72.], [43., 62., 67., 71.], [45., 60., 64., 69.], [53., 60., 65., 69.], [48., 64., 67., 72.], [43., 62., 67., 71.], [53., 60., 65., 69.], [43., 62., 65., 71.]], 2, 0.08),
        "mystery" => (76.0, [[45., 60., 64., 68.], [44., 59., 62., 68.], [45., 60., 64., 69.], [41., 57., 60., 65.], [45., 60., 64., 68.], [47., 59., 62., 65.], [40., 59., 62., 68.], [40., 56., 62., 64.]], 0, 0.18),
        "tension" => (140.0, [[40., 59., 64., 67.], [40., 60., 64., 67.], [36., 60., 64., 67.], [38., 57., 62., 66.], [40., 59., 64., 67.], [41., 60., 65., 69.], [36., 60., 64., 67.], [35., 59., 63., 66.]], 3, 0.1),
        _ => (92.0, [[53., 60., 65., 69.], [55., 59., 62., 67.], [52., 59., 64., 67.], [45., 60., 64., 69.], [50., 60., 65., 69.], [43., 59., 65., 67.], [48., 60., 64., 67.], [48., 60., 64., 72.]], 1, 0.16),
    };
    let beat = 60.0 / bpm;
    let bar = beat * 4.0;
    let mut b = Buf::new(bar * 8.0);
    for (i, c) in chords.iter().enumerate() {
        let t0 = i as f32 * bar;
        for n in &c[1..] {
            b.pad(t0, midi(*n), pad * 0.5, bar, true);
        }
        // bass
        match id {
            "tension" => (0..8).for_each(|k| b.pluck(t0 + k as f32 * beat / 2.0, midi(c[0]), 0.55, 0.09, true)),
            "pop" => (0..4).for_each(|k| b.pluck(t0 + k as f32 * beat, midi(c[0] + if k % 2 == 1 { 12.0 } else { 0.0 }), 0.55, 0.16, true)),
            _ => {
                b.pluck(t0, midi(c[0]), 0.5, 0.5, true);
                b.pluck(t0 + beat * 2.0, midi(c[0] + 7.0), 0.3, 0.4, true);
            }
        }
        // arpeggio
        let pat: &[usize] = match id {
            "pop" => &[1, 3, 2, 3, 1, 3, 2, 1],
            "mystery" => &[1, 9, 9, 3, 9, 2, 9, 9],
            "tension" => &[3, 2, 1, 2, 3, 2, 1, 2],
            _ => &[1, 2, 3, 2, 1, 2, 3, 9],
        };
        for (k, &p) in pat.iter().enumerate() {
            if p < 4 {
                b.pluck(t0 + k as f32 * beat / 2.0, midi(c[p] + 12.0), 0.22, if id == "tension" { 0.08 } else { 0.28 }, true);
            }
        }
        for q in 0..4 {
            let t = t0 + q as f32 * beat;
            if drums >= 1 && q % 2 == 0 || drums >= 2 {
                b.kick(t, if drums == 1 { 0.35 } else { 0.6 }, true);
            }
            if drums >= 2 && q % 2 == 1 {
                b.noise(t, 0.16, 0.4, 0.045, false, true, &mut r);
            }
            if drums >= 1 {
                b.noise(t + beat / 2.0, 0.05, 0.14, 0.012, true, true, &mut r);
            }
        }
    }
    b.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_sounds_are_clean() {
        for (kind, list) in [("se", SE), ("bgm", BGM)] {
            for (id, _, _) in list {
                let p = format!("builtin:{kind}/{id}");
                let c = load(&p).unwrap();
                assert!(c.duration() > 0.05 && c.duration() < 60.0, "{p} {}", c.duration());
                assert!(c.samples.iter().all(|v| v.is_finite() && v.abs() <= 0.71), "{p}");
                let rms = (c.samples.iter().map(|v| v * v).sum::<f32>() / c.samples.len() as f32).sqrt();
                assert!(rms > 0.01, "{p} is silent");
                if kind == "bgm" {
                    // no click where the loop restarts
                    let j = (c.samples[0] - c.samples[c.samples.len() - 1]).abs();
                    assert!(j < 0.12, "{p} seam {j}");
                }
            }
        }
        assert!(load("builtin:se/nope").is_none());
        assert!(!exists("a.wav"));
    }
}
