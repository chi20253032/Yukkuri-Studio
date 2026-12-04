//! Video clips on the timeline: probing, frame decoding (FFmpeg) and audio extraction.
//!
//! Export renders frames in order, so each clip keeps a running decoder that streams frames
//! forward and caches the most recent ones (parallel workers ask for neighbouring frames).
//! Random access (preview scrubbing) restarts the decoder at the requested time.

use crate::audio::{self, Clip};
use crate::export::find_ffmpeg;
use std::collections::{HashMap, VecDeque};
use std::io::Read;
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::{Arc, Mutex};

#[cfg(windows)]
fn hide(cmd: &mut Command) -> &mut Command {
    use std::os::windows::process::CommandExt;
    cmd.creation_flags(0x0800_0000)
}
#[cfg(not(windows))]
fn hide(cmd: &mut Command) -> &mut Command {
    cmd
}

/// Media duration in seconds (parsed from `ffmpeg -i`).
pub fn probe_duration(path: &str) -> Option<f64> {
    let ff = find_ffmpeg()?;
    let o = hide(Command::new(ff).args(["-hide_banner", "-i", path])).stdin(Stdio::null()).output().ok()?;
    let text = String::from_utf8_lossy(&o.stderr);
    let i = text.find("Duration: ")? + 10;
    let d = &text[i..i + 11];
    let parts: Vec<f64> = d.split(':').filter_map(|x| x.trim().parse().ok()).collect();
    (parts.len() == 3).then(|| parts[0] * 3600.0 + parts[1] * 60.0 + parts[2])
}

/// Decoded RGBA frame (straight alpha, opaque).
pub struct Frame {
    pub w: u32,
    pub h: u32,
    pub rgba: Arc<Vec<u8>>,
}

struct Stream {
    child: Child,
    out: ChildStdout,
    /// index (in output frames) of the next frame the stream will deliver
    next: u64,
}

impl Drop for Stream {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Decoder {
    stream: Option<Stream>,
    cache: VecDeque<(u64, Arc<Vec<u8>>)>,
    /// the source could not be decoded at all: don't relaunch FFmpeg every frame
    dead: bool,
}

/// Key: path + output size + timing parameters.
#[derive(Clone, PartialEq, Eq, Hash)]
struct Key {
    path: String,
    w: u32,
    h: u32,
    fps_milli: u64,
    trim_ms: i64,
    speed_milli: u32,
}

#[derive(Default)]
pub struct VideoCache {
    decoders: Mutex<HashMap<Key, Arc<Mutex<Decoder>>>>,
}

const CACHE_FRAMES: usize = 96;

fn spawn(key: &Key, start_frame: u64) -> Option<Stream> {
    let ff = find_ffmpeg()?;
    let fps = key.fps_milli as f64 / 1000.0;
    let speed = key.speed_milli as f64 / 1000.0;
    let src_t = key.trim_ms as f64 / 1000.0 + start_frame as f64 / fps * speed;
    let vf = format!("setpts=(PTS-STARTPTS)/{speed},fps={fps},scale={}:{}:flags=bicubic,format=rgba", key.w, key.h);
    let mut cmd = Command::new(ff);
    cmd.args(["-v", "error", "-ss", &format!("{src_t:.3}"), "-i", &key.path, "-an", "-vf", &vf, "-f", "rawvideo", "-pix_fmt", "rgba", "-"]);
    let mut child = hide(&mut cmd).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let out = child.stdout.take()?;
    Some(Stream { child, out, next: start_frame })
}

impl VideoCache {
    /// Frame of clip `path` at local time `local_t` (seconds since the clip started on the timeline).
    pub fn frame(&self, path: &str, trim: f64, speed: f32, local_t: f64, fps: f64, w: u32, h: u32) -> Option<Frame> {
        if w == 0 || h == 0 || !std::path::Path::new(path).is_file() {
            return None;
        }
        let key = Key { path: path.to_string(), w, h, fps_milli: (fps * 1000.0) as u64, trim_ms: (trim * 1000.0) as i64, speed_milli: (speed.max(0.05) * 1000.0) as u32 };
        let idx = (local_t.max(0.0) * fps).round() as u64;
        let dec = {
            let mut m = self.decoders.lock().unwrap();
            if m.len() > 16 {
                m.clear();
            }
            m.entry(key.clone()).or_insert_with(|| Arc::new(Mutex::new(Decoder { stream: None, cache: VecDeque::new(), dead: false }))).clone()
        };
        let mut d = dec.lock().unwrap();
        if d.dead {
            return None;
        }
        if let Some((_, f)) = d.cache.iter().find(|(i, _)| *i == idx) {
            return Some(Frame { w, h, rgba: f.clone() });
        }
        let size = (w as usize) * (h as usize) * 4;
        // restart when going backwards or jumping far ahead
        let restart = match &d.stream {
            Some(s) => idx < s.next || idx > s.next + 90,
            None => true,
        };
        if restart {
            d.stream = spawn(&key, idx);
        }
        let mut last: Option<Arc<Vec<u8>>> = None;
        loop {
            let Some(s) = d.stream.as_mut() else { break };
            if s.next > idx {
                break;
            }
            let mut buf = vec![0u8; size];
            if s.out.read_exact(&mut buf).is_err() {
                d.stream = None; // end of clip
                break;
            }
            let n = s.next;
            s.next += 1;
            let a = Arc::new(buf);
            d.cache.push_back((n, a.clone()));
            if d.cache.len() > CACHE_FRAMES {
                d.cache.pop_front();
            }
            last = Some(a);
        }
        if let Some((_, f)) = d.cache.iter().find(|(i, _)| *i == idx) {
            return Some(Frame { w, h, rgba: f.clone() });
        }
        if d.cache.is_empty() && last.is_none() && idx == 0 {
            d.dead = true; // not even the first frame decodes
        }
        // past the end: hold the last frame
        last.or_else(|| d.cache.back().map(|(_, f)| f.clone())).map(|rgba| Frame { w, h, rgba })
    }

    pub fn clear(&self) {
        self.decoders.lock().unwrap().clear();
    }
}

/// Video pixel size (width, height) from `ffmpeg -i`.
pub fn probe_size(path: &str) -> Option<(u32, u32)> {
    let ff = find_ffmpeg()?;
    let o = hide(Command::new(ff).args(["-hide_banner", "-i", path])).stdin(Stdio::null()).output().ok()?;
    let text = String::from_utf8_lossy(&o.stderr);
    for line in text.lines().filter(|l| l.contains("Video:")) {
        for tok in line.split([',', ' ']) {
            if let Some((a, b)) = tok.split_once('x') {
                if let (Ok(w), Ok(h)) = (a.parse::<u32>(), b.trim_end_matches(|c: char| !c.is_ascii_digit()).parse::<u32>()) {
                    if w > 15 && h > 15 {
                        return Some((w, h));
                    }
                }
            }
        }
    }
    None
}

/// Audio track of a clip, trimmed and time-stretched to match the timeline (48 kHz mono).
pub fn clip_audio(path: &str, trim: f64, speed: f32, duration: f64) -> Option<Clip> {
    let ff = find_ffmpeg()?;
    let speed = speed.clamp(0.25, 4.0) as f64;
    // atempo accepts 0.5..2.0 per instance: chain as needed
    let mut tempo = vec![];
    let mut s = speed;
    while s > 2.0 {
        tempo.push("atempo=2.0".to_string());
        s /= 2.0;
    }
    while s < 0.5 {
        tempo.push("atempo=0.5".to_string());
        s /= 0.5;
    }
    tempo.push(format!("atempo={s:.4}"));
    let mut cmd = Command::new(ff);
    cmd.args(["-v", "error", "-ss", &format!("{trim:.3}"), "-t", &format!("{:.3}", duration * speed), "-i", path, "-vn", "-af", &tempo.join(","), "-ac", "1", "-ar", "48000", "-f", "wav", "-"]);
    let o = hide(&mut cmd).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    Clip::from_wav(&o.stdout).ok().filter(|c| !c.samples.is_empty())
}

/// Extract audio for every video item: item id → clip.
pub fn project_video_audio(p: &crate::model::Project) -> HashMap<String, (Clip, f32)> {
    let mut m = HashMap::new();
    for it in &p.items {
        if let crate::model::ItemKind::Video { path, trim, speed, volume, .. } = &it.kind {
            if *volume > 0.0 {
                if let Some(c) = clip_audio(path, *trim, *speed, it.duration) {
                    m.insert(it.id.clone(), (c, *volume));
                }
            }
        }
    }
    let _ = audio::MIX_RATE;
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_clip(dir: &std::path::Path) -> Option<String> {
        find_ffmpeg()?;
        let p = dir.join("clip.mp4");
        let ok = Command::new(find_ffmpeg()?)
            .args(["-v", "error", "-f", "lavfi", "-i", "testsrc=size=160x90:rate=30:duration=2", "-f", "lavfi", "-i", "sine=frequency=440:duration=2", "-shortest", "-pix_fmt", "yuv420p"])
            .arg(&p)
            .status()
            .ok()?
            .success();
        ok.then(|| p.to_string_lossy().to_string())
    }

    #[test]
    fn decode_probe_and_audio() {
        let d = tempfile::tempdir().unwrap();
        let Some(path) = make_clip(d.path()) else { return };
        let dur = probe_duration(&path).unwrap();
        assert!((dur - 2.0).abs() < 0.1, "{dur}");
        assert_eq!(probe_size(&path), Some((160, 90)));
        let cache = VideoCache::default();
        let a = cache.frame(&path, 0.0, 1.0, 0.0, 30.0, 80, 45).unwrap();
        assert_eq!(a.rgba.len(), 80 * 45 * 4);
        // sequential access is served from the running stream; different times differ
        let b = cache.frame(&path, 0.0, 1.0, 1.0, 30.0, 80, 45).unwrap();
        assert_ne!(a.rgba, b.rgba);
        let back = cache.frame(&path, 0.0, 1.0, 0.0, 30.0, 80, 45).unwrap();
        assert_eq!(a.rgba, back.rgba);
        // past the end holds the last frame
        assert!(cache.frame(&path, 0.0, 1.0, 5.0, 30.0, 80, 45).is_some());
        let c = clip_audio(&path, 0.5, 2.0, 0.75).unwrap();
        assert!((c.duration() - 0.75).abs() < 0.1, "{}", c.duration());
    }
}
