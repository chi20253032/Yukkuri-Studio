//! Audio processing for items: echo, telephone, noise reduction, fades, silence detection and
//! waveform peaks for the timeline.

use crate::audio::Clip;
use crate::model::Extra;
use std::f32::consts::PI;

/// Clip as heard for an item: trimmed, processed and faded. `len` = item length in seconds
/// (used for fades and `limit`; 0 = the clip's own length).
pub fn process(clip: &Clip, ex: &Extra, len: f64) -> Clip {
    let mut c = clip.clone();
    if ex.trim > 0.0 {
        let n = ((ex.trim * c.rate as f64) as usize).min(c.samples.len());
        c.samples.drain(..n);
    }
    if ex.limit && len > 0.0 {
        c.samples.truncate((len * c.rate as f64).ceil() as usize);
    }
    if ex.denoise > 0.0 {
        c.samples = denoise(&c.samples, ex.denoise);
    }
    if ex.phone > 0.0 {
        phone(&mut c.samples, c.rate, ex.phone);
    }
    if ex.echo > 0.0 {
        echo(&mut c.samples, c.rate, ex.echo);
    }
    c
}

/// Does the item need processing at all?
pub fn needed(ex: &Extra) -> bool {
    ex.trim > 0.0 || ex.limit || ex.denoise > 0.0 || ex.phone > 0.0 || ex.echo > 0.0
}

/// Gain at `t` seconds into an item of length `len` (fades and volume ramp).
pub fn gain_at(ex: &Extra, t: f64, len: f64) -> f32 {
    let mut g = 1.0f32;
    if ex.fade_in > 0.0 {
        g *= (t as f32 / ex.fade_in).clamp(0.0, 1.0);
    }
    if ex.fade_out > 0.0 {
        g *= ((len - t) as f32 / ex.fade_out).clamp(0.0, 1.0);
    }
    if let Some(v) = ex.volume_to {
        let q = if len > 0.0 { (t / len).clamp(0.0, 1.0) as f32 } else { 1.0 };
        g *= 1.0 + (v - 1.0) * q;
    }
    g
}

fn echo(s: &mut Vec<f32>, rate: u32, amount: f32) {
    let d = (rate as f32 * 0.18) as usize;
    let fb = 0.25 + 0.4 * amount;
    // room for the tail (fades below -40 dB)
    s.extend(std::iter::repeat_n(0.0, d * 6));
    for i in d..s.len() {
        s[i] += s[i - d] * fb * (0.4 + 0.6 * amount);
    }
}

fn biquad(s: &mut [f32], b: [f32; 3], a: [f32; 2]) {
    let (mut x1, mut x2, mut y1, mut y2) = (0.0f32, 0.0, 0.0, 0.0);
    for v in s.iter_mut() {
        let x = *v;
        let y = b[0] * x + b[1] * x1 + b[2] * x2 - a[0] * y1 - a[1] * y2;
        x2 = x1;
        x1 = x;
        y2 = y1;
        y1 = y;
        *v = y;
    }
}

/// Band-limit to 300–3400 Hz with a little saturation, blended by `amount`.
fn phone(s: &mut [f32], rate: u32, amount: f32) {
    let mut w = s.to_vec();
    let coef = |f: f32| {
        let o = 2.0 * PI * f / rate as f32;
        (o.cos(), o.sin() / (2.0 * std::f32::consts::FRAC_1_SQRT_2))
    };
    for _ in 0..2 {
        let (c, al) = coef(300.0);
        let a0 = 1.0 + al;
        biquad(&mut w, [(1.0 + c) / 2.0 / a0, -(1.0 + c) / a0, (1.0 + c) / 2.0 / a0], [-2.0 * c / a0, (1.0 - al) / a0]);
        let (c, al) = coef(3400.0f32.min(rate as f32 * 0.45));
        let a0 = 1.0 + al;
        biquad(&mut w, [(1.0 - c) / 2.0 / a0, (1.0 - c) / a0, (1.0 - c) / 2.0 / a0], [-2.0 * c / a0, (1.0 - al) / a0]);
    }
    for (o, v) in s.iter_mut().zip(w) {
        *o = *o * (1.0 - amount) + (v * 2.2).tanh() * 0.8 * amount;
    }
}

/// In-place radix-2 FFT (`inv` = unnormalised inverse).
fn fft(re: &mut [f32], im: &mut [f32], inv: bool) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = 2.0 * PI / len as f32 * if inv { 1.0 } else { -1.0 };
        for k in 0..len / 2 {
            let (s, c) = (ang * k as f32).sin_cos();
            let mut i = k;
            while i < n {
                let o = i + len / 2;
                let (tr, ti) = (re[o] * c - im[o] * s, re[o] * s + im[o] * c);
                re[o] = re[i] - tr;
                im[o] = im[i] - ti;
                re[i] += tr;
                im[i] += ti;
                i += len;
            }
        }
        len <<= 1;
    }
}

const WIN: usize = 1024;
const HOP: usize = WIN / 4;

/// Spectral noise reduction. The noise profile is the quiet floor of every frequency band, so
/// steady noise (fans, hiss) goes down while speech is kept.
pub fn denoise(s: &[f32], amount: f32) -> Vec<f32> {
    if s.len() < WIN * 4 {
        return s.to_vec();
    }
    let window: Vec<f32> = (0..WIN).map(|i| 0.5 - 0.5 * (2.0 * PI * i as f32 / WIN as f32).cos()).collect();
    let mut padded = vec![0.0; WIN];
    padded.extend_from_slice(s);
    padded.extend(std::iter::repeat_n(0.0, WIN * 2));
    let frames = (padded.len() - WIN) / HOP;
    let spec = |f: usize| {
        let mut re: Vec<f32> = (0..WIN).map(|i| padded[f * HOP + i] * window[i]).collect();
        let mut im = vec![0.0f32; WIN];
        fft(&mut re, &mut im, false);
        (re, im)
    };
    // floor per band: 15th percentile over (at most 600) frames that contain sound
    let step = (frames / 600).max(1);
    let half = WIN / 2 + 1;
    let mut bands: Vec<Vec<f32>> = vec![vec![]; half];
    for f in (4..frames.saturating_sub(8)).step_by(step) {
        let (re, im) = spec(f);
        for k in 0..half {
            bands[k].push((re[k] * re[k] + im[k] * im[k]).sqrt());
        }
    }
    let floor: Vec<f32> = bands
        .iter_mut()
        .map(|b| {
            b.sort_by(f32::total_cmp);
            b.get(b.len() * 15 / 100).copied().unwrap_or(0.0)
        })
        .collect();
    let min_gain = 1.0 - 0.92 * amount;
    let over = 1.5 + 1.5 * amount;
    let mut out = vec![0.0f32; padded.len()];
    let mut prev = vec![1.0f32; half];
    for f in 0..frames {
        let (mut re, mut im) = spec(f);
        for k in 0..half {
            let m = (re[k] * re[k] + im[k] * im[k]).sqrt();
            let g = if m > 1e-9 { ((m - floor[k] * over) / m).max(min_gain) } else { min_gain };
            // fast attack, slow release: keeps word endings and avoids "musical" noise
            let g = if g > prev[k] { g } else { prev[k] * 0.7 + g * 0.3 };
            prev[k] = g;
            re[k] *= g;
            im[k] *= g;
            if k > 0 && k < WIN / 2 {
                re[WIN - k] *= g;
                im[WIN - k] *= g;
            }
        }
        fft(&mut re, &mut im, true);
        for i in 0..WIN {
            // Hann² with 75 % overlap sums to 1.5
            out[f * HOP + i] += re[i] / WIN as f32 * window[i] / 1.5;
        }
    }
    out[WIN..WIN + s.len()].to_vec()
}

/// Quiet stretches (start, end) in seconds: below `db` (relative to the peak) for at least `min_len`.
/// `pad` seconds are left untouched on both sides of the sound.
pub fn silences(c: &Clip, db: f32, min_len: f64, pad: f64) -> Vec<(f64, f64)> {
    let env = c.envelope(0.01);
    let peak = env.iter().fold(0.0f32, |m, v| m.max(*v));
    if peak < 1e-6 {
        return vec![];
    }
    let th = peak * 10f32.powf(db / 20.0);
    let total = c.duration();
    let mut out = vec![];
    let mut start: Option<usize> = None;
    for i in 0..=env.len() {
        let quiet = i < env.len() && env[i] < th;
        match (quiet, start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                let a = if s == 0 { 0.0 } else { s as f64 * 0.01 + pad };
                let b = if i >= env.len() { total } else { i as f64 * 0.01 - pad };
                if b - a >= min_len {
                    out.push((a, b.min(total)));
                }
                start = None;
            }
            _ => {}
        }
    }
    out
}

/// `n` peak values (0..1) spread over `len` seconds of the clip.
pub fn peaks(c: &Clip, len: f64, n: usize, looped: bool) -> Vec<f32> {
    let n = n.clamp(1, 4000);
    let sl = c.samples.len();
    if sl == 0 {
        return vec![0.0; n];
    }
    let per = len * c.rate as f64 / n as f64;
    (0..n)
        .map(|i| {
            let a = (i as f64 * per) as usize;
            let b = (((i + 1) as f64 * per) as usize).max(a + 1);
            let step = ((b - a) / 200).max(1);
            (a..b)
                .step_by(step)
                .map(|j| if looped { c.samples[j % sl].abs() } else { c.samples.get(j).map_or(0.0, |v| v.abs()) })
                .fold(0.0f32, f32::max)
                .min(1.0)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(f: f32, secs: f32, amp: f32) -> Vec<f32> {
        (0..(48000.0 * secs) as usize).map(|i| (2.0 * PI * f * i as f32 / 48000.0).sin() * amp).collect()
    }
    fn rms(s: &[f32]) -> f32 {
        (s.iter().map(|v| v * v).sum::<f32>() / s.len().max(1) as f32).sqrt()
    }

    #[test]
    fn denoise_lowers_noise_and_keeps_speech() {
        let mut x = 1u32;
        let mut noise = || {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            (x as f32 / u32::MAX as f32 - 0.5) * 0.06
        };
        // tone bursts (0.5 s on / 0.5 s off) over constant hiss
        let t = tone(440.0, 4.0, 0.4);
        let s: Vec<f32> = t.iter().enumerate().map(|(i, v)| if i / 24000 % 2 == 0 { *v } else { 0.0 } + noise()).collect();
        let o = denoise(&s, 1.0);
        assert_eq!(o.len(), s.len());
        let gap = |v: &[f32]| rms(&v[30000..44000]);
        let on = |v: &[f32]| rms(&v[52000..68000]);
        assert!(gap(&o) < gap(&s) * 0.35, "{} {}", gap(&o), gap(&s));
        assert!(on(&o) > on(&s) * 0.85, "{} {}", on(&o), on(&s));
    }

    #[test]
    fn phone_cuts_bass_and_treble() {
        let level = |f: f32| {
            let mut s = tone(f, 0.5, 0.2);
            phone(&mut s, 48000, 1.0);
            rms(&s[5000..])
        };
        assert!(level(60.0) < level(1000.0) * 0.1);
        assert!(level(10000.0) < level(1000.0) * 0.1);
    }

    #[test]
    fn finds_silence() {
        let mut s = tone(440.0, 1.0, 0.5);
        s.extend(vec![0.0; 48000]);
        s.extend(tone(440.0, 1.0, 0.5));
        let v = silences(&Clip { rate: 48000, samples: s }, -35.0, 0.3, 0.1);
        assert_eq!(v.len(), 1);
        assert!((v[0].0 - 1.1).abs() < 0.03 && (v[0].1 - 1.9).abs() < 0.03, "{v:?}");
    }

    #[test]
    fn echo_adds_a_decaying_tail() {
        let mut s = vec![0.0f32; 48000 / 2];
        s[0] = 1.0;
        echo(&mut s, 48000, 0.8);
        assert!(s.len() > 24000);
        assert!(s.iter().skip(100).any(|v| *v > 0.1));
        assert!(s.iter().all(|v| v.abs() <= 1.0));
    }
}
