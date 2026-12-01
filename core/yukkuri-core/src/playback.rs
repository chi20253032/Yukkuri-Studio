//! Audio playback for preview. Uses cpal on Windows/Android; no-op elsewhere.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

pub type Stereo = Arc<(Vec<f32>, Vec<f32>)>;

#[cfg(any(windows, target_os = "android"))]
mod imp {
    use super::*;
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

    pub struct Player {
        stream: Option<cpal::Stream>,
        pos: Arc<AtomicU64>,
        rate: Arc<AtomicU64>,
        playing: Arc<AtomicBool>,
    }

    // cpal::Stream is !Send on some platforms; the engine is used behind a Mutex on one thread at a time.
    unsafe impl Send for Player {}
    unsafe impl Sync for Player {}

    impl Player {
        pub fn new() -> Player {
            Player { stream: None, pos: Arc::new(AtomicU64::new(0)), rate: Arc::new(AtomicU64::new(48000)), playing: Arc::new(AtomicBool::new(false)) }
        }
        pub fn available(&self) -> bool {
            cpal::default_host().default_output_device().is_some()
        }
        pub fn play(&mut self, data: Stereo, rate: u32, from: f64) -> Result<(), String> {
            self.stop();
            let dev = cpal::default_host().default_output_device().ok_or("出力デバイスがありません")?;
            let cfg = dev.default_output_config().map_err(|e| e.to_string())?;
            let out_rate = cfg.sample_rate().0;
            let ch = cfg.channels() as usize;
            let step = rate as f64 / out_rate as f64;
            let start = (from * rate as f64) as u64;
            self.pos.store(start, Ordering::Relaxed);
            self.rate.store(rate as u64, Ordering::Relaxed);
            self.playing.store(true, Ordering::Relaxed);
            let pos = self.pos.clone();
            let playing = self.playing.clone();
            let mut cursor = start as f64;
            let sc: cpal::StreamConfig = cfg.clone().into();
            let err = |e| eprintln!("audio error: {e}");
            let stream = match cfg.sample_format() {
                cpal::SampleFormat::F32 => dev.build_output_stream(
                    &sc,
                    move |out: &mut [f32], _| {
                        let (l, r) = (&data.0, &data.1);
                        for frame in out.chunks_mut(ch) {
                            let i = cursor as usize;
                            let (a, b) = if i < l.len() { (l[i], r[i]) } else { playing.store(false, Ordering::Relaxed); (0.0, 0.0) };
                            for (k, s) in frame.iter_mut().enumerate() { *s = if k % 2 == 0 { a } else { b }; }
                            cursor += step;
                        }
                        pos.store(cursor as u64, Ordering::Relaxed);
                    },
                    err,
                    None,
                ),
                cpal::SampleFormat::I16 => dev.build_output_stream(
                    &sc,
                    move |out: &mut [i16], _| {
                        let (l, r) = (&data.0, &data.1);
                        for frame in out.chunks_mut(ch) {
                            let i = cursor as usize;
                            let (a, b) = if i < l.len() { (l[i], r[i]) } else { playing.store(false, Ordering::Relaxed); (0.0, 0.0) };
                            for (k, s) in frame.iter_mut().enumerate() { *s = ((if k % 2 == 0 { a } else { b }).clamp(-1.0, 1.0) * 32767.0) as i16; }
                            cursor += step;
                        }
                        pos.store(cursor as u64, Ordering::Relaxed);
                    },
                    err,
                    None,
                ),
                f => return Err(format!("unsupported sample format {f:?}")),
            }
            .map_err(|e| e.to_string())?;
            stream.play().map_err(|e| e.to_string())?;
            self.stream = Some(stream);
            Ok(())
        }
        pub fn stop(&mut self) {
            self.stream = None;
            self.playing.store(false, Ordering::Relaxed);
        }
        pub fn playing(&self) -> bool {
            self.playing.load(Ordering::Relaxed)
        }
        pub fn position(&self) -> f64 {
            self.pos.load(Ordering::Relaxed) as f64 / self.rate.load(Ordering::Relaxed).max(1) as f64
        }
    }
}

#[cfg(not(any(windows, target_os = "android")))]
mod imp {
    use super::*;
    pub struct Player {
        playing: AtomicBool,
        pos: AtomicU64,
    }
    impl Player {
        pub fn new() -> Player { Player { playing: AtomicBool::new(false), pos: AtomicU64::new(0) } }
        pub fn available(&self) -> bool { false }
        pub fn play(&mut self, _d: Stereo, _rate: u32, from: f64) -> Result<(), String> {
            self.pos.store((from * 1000.0) as u64, Ordering::Relaxed);
            Err("この環境では音声再生に対応していません".into())
        }
        pub fn stop(&mut self) { self.playing.store(false, Ordering::Relaxed); }
        pub fn playing(&self) -> bool { self.playing.load(Ordering::Relaxed) }
        pub fn position(&self) -> f64 { self.pos.load(Ordering::Relaxed) as f64 / 1000.0 }
    }
}

pub use imp::Player;

impl Default for Player {
    fn default() -> Self { Player::new() }
}
