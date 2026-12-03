//! Built-in formant synthesizer. Always available (offline, Android, CI) and deliberately
//! "yukkuri-ish": a buzzy glottal source through three formant resonators.

use super::{Engine, SynthRequest};
use crate::audio::Clip;
use crate::kana::{moras, Mora};

pub struct Builtin;

const RATE: u32 = 22_050;

fn formants(v: char) -> [f32; 3] {
    match v {
        'a' => [800.0, 1250.0, 2600.0],
        'i' => [300.0, 2300.0, 3000.0],
        'u' => [340.0, 1350.0, 2400.0],
        'e' => [480.0, 1950.0, 2650.0],
        'o' => [500.0, 850.0, 2500.0],
        'N' => [260.0, 1100.0, 2300.0],
        _ => [500.0, 1500.0, 2500.0],
    }
}

/// Two-pole resonator.
#[derive(Clone, Copy, Default)]
struct Reso {
    y1: f32,
    y2: f32,
}

impl Reso {
    fn run(&mut self, x: f32, f: f32, bw: f32) -> f32 {
        let r = (-std::f32::consts::PI * bw / RATE as f32).exp();
        let c = -r * r;
        let b = 2.0 * r * (2.0 * std::f32::consts::PI * f / RATE as f32).cos();
        let a = 1.0 - b - c;
        let y = a * x + b * self.y1 + c * self.y2;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }
}

struct Seg {
    len: usize,
    voiced: f32,
    noise: f32,
    noise_hp: bool,
    f: [f32; 3],
    gain: f32,
    f0: f32,
}

fn segments(ms: &[Mora], speed: u32, pitch: u32) -> Vec<Seg> {
    let unit = 0.11 * 100.0 / speed as f32;
    let base = 250.0 * pitch as f32 / 100.0;
    let question = ms.last().is_some_and(|m| m.kana == "？");
    let n = ms.len().max(1) as f32;
    let mut out = vec![];
    for (i, m) in ms.iter().enumerate() {
        let decl = 1.0 - 0.18 * (i as f32 / n);
        let accent = if i == 0 { 0.92 } else { 1.06 };
        let mut f0 = base * decl * accent;
        if question && i as f32 >= n - 3.0 {
            f0 *= 1.0 + 0.18 * (i as f32 - (n - 3.0));
        }
        let samples = |s: f32| (s * unit * RATE as f32) as usize;
        match m.vowel {
            '_' => out.push(Seg { len: samples(if m.kana == "、" { 1.2 } else { 1.8 }), voiced: 0.0, noise: 0.0, noise_hp: false, f: formants('a'), gain: 0.0, f0 }),
            'Q' => out.push(Seg { len: samples(0.8), voiced: 0.0, noise: 0.0, noise_hp: false, f: formants('a'), gain: 0.0, f0 }),
            v => {
                let f = formants(v);
                let c = m.consonant;
                let (clen, cvoiced, cnoise, hp, cgain) = match c {
                    "s" | "sh" => (0.45, 0.0, 1.0, true, 0.5),
                    "z" | "j" => (0.3, 0.5, 0.7, true, 0.5),
                    "ts" | "ch" => (0.35, 0.0, 1.0, true, 0.55),
                    "h" | "f" => (0.3, 0.0, 0.8, false, 0.35),
                    "k" | "t" | "p" => (0.18, 0.0, 1.0, false, 0.45),
                    "g" | "d" | "b" => (0.15, 0.6, 0.3, false, 0.5),
                    "n" | "m" => (0.3, 1.0, 0.0, false, 0.45),
                    "r" | "y" | "w" | "v" => (0.18, 1.0, 0.0, false, 0.7),
                    _ => (0.0, 0.0, 0.0, false, 0.0),
                };
                if clen > 0.0 {
                    let cf = if matches!(c, "n" | "m") { formants('N') } else { f };
                    out.push(Seg { len: samples(clen), voiced: cvoiced, noise: cnoise, noise_hp: hp, f: cf, gain: cgain, f0 });
                }
                let vlen = if v == 'N' { 0.9 } else { 1.0 - clen * 0.5 };
                out.push(Seg { len: samples(vlen), voiced: 1.0, noise: 0.03, noise_hp: false, f, gain: 1.0, f0 });
            }
        }
    }
    out
}

impl Engine for Builtin {
    fn synth(&self, req: &SynthRequest) -> Result<Clip, String> {
        let ms = moras(&req.reading);
        if ms.is_empty() {
            return Ok(Clip::silence(RATE, 0.2));
        }
        let segs = segments(&ms, req.speed, req.pitch);
        let total: usize = segs.iter().map(|s| s.len).sum::<usize>() + RATE as usize / 10;
        let mut out = Vec::with_capacity(total);
        let mut res = [Reso::default(); 3];
        let mut phase = 0.0f32;
        let mut seed: u32 = 0x1234_5678;
        let mut hp_prev = 0.0f32;
        let mut cur_f = segs[0].f;
        let mut cur_g = 0.0f32;
        let mut cur_f0 = segs[0].f0;
        for s in &segs {
            for i in 0..s.len {
                // smooth parameter transitions (coarticulation)
                let k = 0.0025;
                for j in 0..3 {
                    cur_f[j] += (s.f[j] - cur_f[j]) * k * 2.0;
                }
                cur_g += (s.gain - cur_g) * 0.004;
                cur_f0 += (s.f0 - cur_f0) * 0.002;
                let vib = 1.0 + 0.012 * (out.len() as f32 * 2.0 * std::f32::consts::PI * 5.5 / RATE as f32).sin();
                phase += cur_f0 * vib / RATE as f32;
                if phase >= 1.0 {
                    phase -= 1.0;
                }
                // Rosenberg-like glottal pulse (buzzy)
                let g = if phase < 0.4 { 0.5 - 0.5 * (std::f32::consts::PI * phase / 0.4).cos() } else if phase < 0.56 { (std::f32::consts::PI * 0.5 * (phase - 0.4) / 0.16).cos() } else { 0.0 };
                let glottal = g - 0.3;
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                let mut noise = (seed as f32 / u32::MAX as f32) * 2.0 - 1.0;
                if s.noise_hp {
                    let n2 = noise - hp_prev;
                    hp_prev = noise;
                    noise = n2 * 0.7;
                }
                let burst_env = if s.voiced == 0.0 && s.noise > 0.0 && s.len > 0 { 1.0 - i as f32 / s.len as f32 * 0.5 } else { 1.0 };
                let src = glottal * s.voiced + noise * s.noise * burst_env;
                let mut y = 0.0;
                let bws = [90.0, 110.0, 170.0];
                let amps = [1.0, 0.6, 0.3];
                for j in 0..3 {
                    y += res[j].run(src, cur_f[j], bws[j]) * amps[j];
                }
                if s.noise_hp {
                    y = y * 0.4 + noise * s.noise * 0.25;
                }
                out.push(y * cur_g * 0.5);
            }
        }
        out.extend(std::iter::repeat_n(0.0, RATE as usize / 10));
        // normalize to -3 dBFS
        let peak = out.iter().fold(0.0f32, |m, v| m.max(v.abs())).max(1e-6);
        let g = 0.7 / peak * req.volume as f32 / 100.0;
        out.iter_mut().for_each(|v| *v *= g);
        Ok(Clip { rate: RATE, samples: out })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speed_changes_length() {
        let mk = |speed| SynthRequest { text: String::new(), reading: "ゆっくりしていってね".into(), voice: String::new(), speed, pitch: 100, volume: 100 };
        let slow = Builtin.synth(&mk(80)).unwrap();
        let fast = Builtin.synth(&mk(160)).unwrap();
        assert!(slow.duration() > fast.duration() * 1.5);
        assert!(slow.peak() > 0.5 && slow.peak() <= 0.71);
        assert!(slow.samples.iter().all(|s| s.is_finite()));
    }
}
