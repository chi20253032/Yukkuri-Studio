//! PCM utilities: WAV I/O, resampling, mixing, loudness normalization and ducking.

use crate::model::{ItemKind, Project};
use std::collections::HashMap;
use std::io::{Read, Write};

pub const MIX_RATE: u32 = 48_000;

/// Mono audio clip.
#[derive(Debug, Clone, PartialEq)]
pub struct Clip {
    pub rate: u32,
    pub samples: Vec<f32>,
}

impl Clip {
    pub fn silence(rate: u32, seconds: f64) -> Clip {
        Clip { rate, samples: vec![0.0; (rate as f64 * seconds) as usize] }
    }

    pub fn duration(&self) -> f64 {
        self.samples.len() as f64 / self.rate as f64
    }

    /// Parse a RIFF WAV (PCM 8/16/24/32-bit int or 32-bit float; any channel count → mono).
    pub fn from_wav(bytes: &[u8]) -> Result<Clip, String> {
        if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
            return Err("not a WAV file".into());
        }
        let mut pos = 12;
        let (mut fmt, mut ch, mut rate, mut bits) = (0u16, 0u16, 0u32, 0u16);
        let mut data: Option<&[u8]> = None;
        while pos + 8 <= bytes.len() {
            let id = &bytes[pos..pos + 4];
            let size = u32::from_le_bytes(bytes[pos + 4..pos + 8].try_into().unwrap()) as usize;
            let body_end = (pos + 8 + size).min(bytes.len());
            let body = &bytes[pos + 8..body_end];
            if id == b"fmt " && body.len() >= 16 {
                fmt = u16::from_le_bytes([body[0], body[1]]);
                ch = u16::from_le_bytes([body[2], body[3]]);
                rate = u32::from_le_bytes(body[4..8].try_into().unwrap());
                bits = u16::from_le_bytes([body[14], body[15]]);
                if fmt == 0xFFFE && body.len() >= 26 {
                    fmt = u16::from_le_bytes([body[24], body[25]]);
                }
            } else if id == b"data" {
                data = Some(body);
            }
            pos = pos + 8 + size + (size & 1);
        }
        let data = data.ok_or("no data chunk")?;
        if ch == 0 || rate == 0 {
            return Err("bad fmt chunk".into());
        }
        let bps = (bits / 8) as usize;
        let frame = bps * ch as usize;
        if frame == 0 {
            return Err("bad bit depth".into());
        }
        let n = data.len() / frame;
        let mut samples = Vec::with_capacity(n);
        for f in 0..n {
            let mut acc = 0.0f32;
            for c in 0..ch as usize {
                let o = f * frame + c * bps;
                let s = &data[o..o + bps];
                acc += match (fmt, bits) {
                    (1, 8) => (s[0] as f32 - 128.0) / 128.0,
                    (1, 16) => i16::from_le_bytes([s[0], s[1]]) as f32 / 32768.0,
                    (1, 24) => ((i32::from_le_bytes([0, s[0], s[1], s[2]])) >> 8) as f32 / 8_388_608.0,
                    (1, 32) => i32::from_le_bytes([s[0], s[1], s[2], s[3]]) as f32 / 2_147_483_648.0,
                    (3, 32) => f32::from_le_bytes([s[0], s[1], s[2], s[3]]),
                    _ => return Err(format!("unsupported WAV format {fmt}/{bits}")),
                };
            }
            samples.push(acc / ch as f32);
        }
        Ok(Clip { rate, samples })
    }

    pub fn to_wav_mono16(&self) -> Vec<u8> {
        write_wav(&[&self.samples], self.rate)
    }

    pub fn resample(&self, rate: u32) -> Clip {
        if rate == self.rate || self.samples.is_empty() {
            return Clip { rate, samples: self.samples.clone() };
        }
        let ratio = self.rate as f64 / rate as f64;
        let n = (self.samples.len() as f64 / ratio) as usize;
        let mut out = Vec::with_capacity(n);
        // windowed-sinc (4 taps each side) with low-pass when downsampling
        let cutoff = (1.0 / ratio).min(1.0);
        let taps = 8i64;
        for i in 0..n {
            let x = i as f64 * ratio;
            let xi = x.floor() as i64;
            let mut acc = 0.0;
            let mut wsum = 0.0;
            for k in (xi - taps + 1)..=(xi + taps) {
                if k < 0 || k as usize >= self.samples.len() {
                    continue;
                }
                let d = x - k as f64;
                let sinc = if d.abs() < 1e-9 { 1.0 } else { (std::f64::consts::PI * d * cutoff).sin() / (std::f64::consts::PI * d * cutoff) };
                let win = 0.5 + 0.5 * (std::f64::consts::PI * d / taps as f64).cos();
                let w = sinc * win;
                acc += self.samples[k as usize] as f64 * w;
                wsum += w;
            }
            out.push(if wsum.abs() > 1e-9 { (acc / wsum) as f32 } else { 0.0 });
        }
        Clip { rate, samples: out }
    }

    pub fn peak(&self) -> f32 {
        self.samples.iter().fold(0.0f32, |m, s| m.max(s.abs()))
    }

    /// RMS envelope per window (seconds).
    pub fn envelope(&self, window: f64) -> Vec<f32> {
        let w = ((self.rate as f64 * window) as usize).max(1);
        self.samples.chunks(w).map(|c| (c.iter().map(|s| s * s).sum::<f32>() / c.len() as f32).sqrt()).collect()
    }

    /// Trim leading/trailing near-silence (keeps a small margin).
    pub fn trim_silence(&self, threshold: f32) -> Clip {
        let margin = (self.rate as f64 * 0.03) as usize;
        let first = self.samples.iter().position(|s| s.abs() > threshold).unwrap_or(0);
        let last = self.samples.iter().rposition(|s| s.abs() > threshold).unwrap_or(self.samples.len().saturating_sub(1));
        let a = first.saturating_sub(margin);
        let b = (last + margin).min(self.samples.len());
        if a >= b {
            return self.clone();
        }
        Clip { rate: self.rate, samples: self.samples[a..b].to_vec() }
    }
}

/// Write interleaved 16-bit PCM WAV from planar channels.
pub fn write_wav(channels: &[&[f32]], rate: u32) -> Vec<u8> {
    let ch = channels.len() as u16;
    let n = channels.iter().map(|c| c.len()).max().unwrap_or(0);
    let data_len = n * ch as usize * 2;
    let mut v = Vec::with_capacity(44 + data_len);
    v.extend_from_slice(b"RIFF");
    v.extend_from_slice(&(36 + data_len as u32).to_le_bytes());
    v.extend_from_slice(b"WAVEfmt ");
    v.extend_from_slice(&16u32.to_le_bytes());
    v.extend_from_slice(&1u16.to_le_bytes());
    v.extend_from_slice(&ch.to_le_bytes());
    v.extend_from_slice(&rate.to_le_bytes());
    v.extend_from_slice(&(rate * ch as u32 * 2).to_le_bytes());
    v.extend_from_slice(&(ch * 2).to_le_bytes());
    v.extend_from_slice(&16u16.to_le_bytes());
    v.extend_from_slice(b"data");
    v.extend_from_slice(&(data_len as u32).to_le_bytes());
    for i in 0..n {
        for c in channels {
            let s = c.get(i).copied().unwrap_or(0.0).clamp(-1.0, 1.0);
            v.extend_from_slice(&((s * 32767.0) as i16).to_le_bytes());
        }
    }
    v
}

/// Load any audio file. WAV is parsed natively; other formats are decoded via ffmpeg.
pub fn load_audio_file(path: &str) -> Result<Clip, String> {
    if path.starts_with(crate::sfx::PREFIX) {
        return crate::sfx::load(path).ok_or_else(|| format!("内蔵の音が見つかりません: {path}"));
    }
    let bytes = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    if bytes.starts_with(b"RIFF") {
        return Clip::from_wav(&bytes);
    }
    let ff = crate::export::find_ffmpeg().ok_or("ffmpeg not found (needed to decode non-WAV audio)")?;
    let mut child = crate::quiet_command(ff)
        .args(["-v", "error", "-i", path, "-f", "wav", "-ac", "1", "-ar", "48000", "-"])
        .stdout(std::process::Stdio::piped())
        .stdin(std::process::Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    let mut out = vec![];
    child.stdout.take().unwrap().read_to_end(&mut out).map_err(|e| e.to_string())?;
    child.wait().map_err(|e| e.to_string())?;
    Clip::from_wav(&out)
}

/// Approximate integrated loudness (ITU-R BS.1770 K-weighting + gating), mono/stereo.
pub fn loudness_lufs(channels: &[&[f32]], rate: u32) -> f64 {
    // K-weighting: high-shelf + high-pass biquads (coefficients for 48 kHz; good enough otherwise)
    fn biquad(x: &[f32], b: [f64; 3], a: [f64; 3]) -> Vec<f64> {
        let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
        x.iter()
            .map(|&s| {
                let s = s as f64;
                let y = b[0] * s + b[1] * x1 + b[2] * x2 - a[1] * y1 - a[2] * y2;
                x2 = x1;
                x1 = s;
                y2 = y1;
                y1 = y;
                y
            })
            .collect()
    }
    let _ = rate;
    let shelf_b = [1.53512485958697, -2.69169618940638, 1.19839281085285];
    let shelf_a = [1.0, -1.69065929318241, 0.73248077421585];
    let hp_b = [1.0, -2.0, 1.0];
    let hp_a = [1.0, -1.99004745483398, 0.99007225036621];
    let block = (rate as usize * 400) / 1000;
    let hop = block / 4;
    let filtered: Vec<Vec<f64>> = channels
        .iter()
        .map(|c| {
            let s1 = biquad(c, shelf_b, shelf_a);
            let s1f: Vec<f32> = s1.iter().map(|v| *v as f32).collect();
            biquad(&s1f, hp_b, hp_a)
        })
        .collect();
    let n = filtered.iter().map(|c| c.len()).max().unwrap_or(0);
    if n < block {
        let z: f64 = filtered.iter().map(|c| c.iter().map(|v| v * v).sum::<f64>() / n.max(1) as f64).sum();
        return if z > 0.0 { -0.691 + 10.0 * z.log10() } else { -70.0 };
    }
    let mut blocks = vec![];
    let mut start = 0;
    while start + block <= n {
        let z: f64 = filtered.iter().map(|c| c[start..start + block].iter().map(|v| v * v).sum::<f64>() / block as f64).sum();
        blocks.push(z);
        start += hop;
    }
    let l = |z: f64| -0.691 + 10.0 * z.max(1e-12).log10();
    let abs: Vec<f64> = blocks.iter().copied().filter(|z| l(*z) > -70.0).collect();
    if abs.is_empty() {
        return -70.0;
    }
    let mean = abs.iter().sum::<f64>() / abs.len() as f64;
    let rel_gate = l(mean) - 10.0;
    let rel: Vec<f64> = abs.iter().copied().filter(|z| l(*z) > rel_gate).collect();
    if rel.is_empty() {
        return l(mean);
    }
    l(rel.iter().sum::<f64>() / rel.len() as f64)
}

/// Voice clips placed on the timeline: (start seconds, clip, gain).
pub struct Placement<'a> {
    pub start: f64,
    pub clip: &'a Clip,
    pub gain: f32,
    pub pan: f32,
}

/// Mix the full project soundtrack to stereo 48 kHz.
pub fn mix_project(project: &Project, voices: &HashMap<String, Clip>, external: &HashMap<String, Clip>, normalize: bool) -> (Vec<f32>, Vec<f32>) {
    let dur = project.duration() + 0.5;
    let n = (dur * MIX_RATE as f64) as usize;
    let mut l = vec![0.0f32; n];
    let mut r = vec![0.0f32; n];
    let mut speech = vec![0.0f32; n];
    let place = |l: &mut [f32], r: &mut [f32], p: &Placement, loop_to: Option<f64>, it: &crate::model::Item| {
        let ex = &it.extra;
        let shaped = ex.fade_in > 0.0 || ex.fade_out > 0.0 || ex.volume_to.is_some();
        let owned;
        let p = if crate::audiofx::needed(ex) {
            owned = crate::audiofx::process(p.clip, ex, if loop_to.is_some() { 0.0 } else { it.duration });
            &Placement { start: p.start, clip: &owned, gain: p.gain, pan: p.pan }
        } else {
            p
        };
        // speech and SE play to their own end; the shape follows what is heard
        let len_s = if loop_to.is_some() || ex.limit { it.duration } else { it.duration.min(p.clip.duration()) };
        let s0 = (p.start * MIX_RATE as f64) as usize;
        let pl = ((1.0 - p.pan) * 0.5).sqrt() * std::f32::consts::SQRT_2;
        let pr = ((1.0 + p.pan) * 0.5).sqrt() * std::f32::consts::SQRT_2;
        let len = p.clip.samples.len();
        if len == 0 {
            return;
        }
        let total = match loop_to {
            Some(end) => ((end - p.start) * MIX_RATE as f64) as usize,
            None => len,
        };
        for i in 0..total {
            let j = s0 + i;
            if j >= l.len() {
                break;
            }
            let mut v = p.clip.samples[i % len] * p.gain;
            if shaped {
                v *= crate::audiofx::gain_at(ex, i as f64 / MIX_RATE as f64, len_s);
            }
            l[j] += v * pl;
            r[j] += v * pr;
        }
    };

    // speech
    for it in project.items.iter().filter(|i| project.audible(i.layer)) {
        if let ItemKind::Line(line) = &it.kind {
            if let Some(clip) = voices.get(&it.id) {
                let ch = project.character(&line.character);
                let vol = line.volume.or(ch.map(|c| c.voice.volume)).unwrap_or(100) as f32 / 100.0;
                let pan = match ch.map(|c| c.side) {
                    Some(crate::model::Side::Left) => -0.25,
                    Some(crate::model::Side::Right) => 0.25,
                    _ => 0.0,
                };
                place(&mut l, &mut r, &Placement { start: it.start, clip, gain: vol, pan }, None, it);
                let s0 = (it.start * MIX_RATE as f64) as usize;
                for i in 0..clip.samples.len() {
                    if let Some(s) = speech.get_mut(s0 + i) {
                        *s = 1.0;
                    }
                }
            }
        }
    }
    // smooth speech mask (attack 50ms / release 300ms) for ducking
    let mut env = 0.0f32;
    let att = 1.0 / (0.05 * MIX_RATE as f32);
    let rel = 1.0 / (0.3 * MIX_RATE as f32);
    for s in speech.iter_mut() {
        if *s > env {
            env = (env + att).min(1.0);
        } else {
            env = (env - rel).max(0.0);
        }
        *s = env;
    }
    // bgm + se
    let mut bl = vec![0.0f32; n];
    let mut br = vec![0.0f32; n];
    for it in project.items.iter().filter(|i| project.audible(i.layer)) {
        match &it.kind {
            ItemKind::Bgm { path, volume } => {
                if let Some(c) = external.get(path) {
                    place(&mut bl, &mut br, &Placement { start: it.start, clip: c, gain: *volume, pan: 0.0 }, Some(it.end()), it);
                    // fade out last 1.5 s (unless the item has its own fade)
                    if it.extra.fade_out > 0.0 {
                        continue;
                    }
                    let e = ((it.end() * MIX_RATE as f64) as usize).min(n);
                    let f = (1.5 * MIX_RATE as f64) as usize;
                    for i in e.saturating_sub(f)..e {
                        let g = (e - i) as f32 / f as f32;
                        bl[i] *= g;
                        br[i] *= g;
                    }
                }
            }
            ItemKind::Video { volume, .. } => {
                // keyed by item id (decoded, trimmed and time-stretched in video::clip_audio)
                if let Some(c) = external.get(&it.id) {
                    place(&mut l, &mut r, &Placement { start: it.start, clip: c, gain: *volume, pan: 0.0 }, None, it);
                }
            }
            ItemKind::Se { path, volume } => {
                if let Some(c) = external.get(path) {
                    place(&mut l, &mut r, &Placement { start: it.start, clip: c, gain: *volume, pan: 0.0 }, None, it);
                }
            }
            _ => {}
        }
    }
    let duck = project.settings.ducking as f32;
    for i in 0..n {
        let g = 1.0 - duck * speech[i];
        l[i] += bl[i] * g;
        r[i] += br[i] * g;
    }
    if normalize {
        let lufs = loudness_lufs(&[&l, &r], MIX_RATE);
        if lufs > -69.0 {
            let gain = 10f64.powf((project.settings.target_lufs - lufs) / 20.0) as f32;
            l.iter_mut().for_each(|s| *s *= gain);
            r.iter_mut().for_each(|s| *s *= gain);
        }
    }
    // true-peak-ish soft limiter at -1 dBFS
    let ceiling = 0.89f32;
    for s in l.iter_mut().chain(r.iter_mut()) {
        let a = s.abs();
        if a > ceiling * 0.9 {
            let over = (a - ceiling * 0.9) / (ceiling * 0.1);
            *s = s.signum() * (ceiling * 0.9 + ceiling * 0.1 * over.tanh());
        }
    }
    (l, r)
}

pub fn write_file(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut f = std::fs::File::create(path)?;
    f.write_all(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(rate: u32, f: f32, secs: f32, amp: f32) -> Clip {
        Clip { rate, samples: (0..(rate as f32 * secs) as usize).map(|i| amp * (i as f32 * f * 2.0 * std::f32::consts::PI / rate as f32).sin()).collect() }
    }

    #[test]
    fn wav_roundtrip() {
        let c = sine(16000, 440.0, 0.1, 0.5);
        let w = c.to_wav_mono16();
        let d = Clip::from_wav(&w).unwrap();
        assert_eq!(d.rate, 16000);
        assert_eq!(d.samples.len(), c.samples.len());
        assert!((d.samples[100] - c.samples[100]).abs() < 1e-3);
    }

    #[test]
    fn resample_keeps_duration() {
        let c = sine(8000, 300.0, 1.0, 0.5);
        let r = c.resample(48000);
        assert!((r.duration() - 1.0).abs() < 0.01);
        assert!(r.peak() > 0.4 && r.peak() < 0.6);
    }

    #[test]
    fn loudness_of_full_scale_sine() {
        // 1 kHz sine at -20 dBFS peak ≈ -23 LUFS (mono)
        let c = sine(48000, 1000.0, 3.0, 0.1);
        let l = loudness_lufs(&[&c.samples], 48000);
        assert!((l - -23.0).abs() < 1.0, "lufs {l}");
    }

    #[test]
    fn trim() {
        let mut c = Clip::silence(1000, 1.0);
        c.samples[500] = 0.9;
        let t = c.trim_silence(0.01);
        assert!(t.samples.len() < 100);
    }
}
