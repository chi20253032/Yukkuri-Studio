//! Built-in screen recorder (Windows).
//!
//! * Video: FFmpeg `ddagrab` (Desktop Duplication, GPU) → hardware encoder; falls back to
//!   `gdigrab` (also used for single-window capture).
//! * Audio: system sound (WASAPI loopback) and microphone recorded as **separate tracks**.
//! * Replay buffer: keeps the last N seconds in a ring of short segments; "save replay" writes
//!   them out as one file.
//! * Global hotkeys: Ctrl+Shift+F9 start/stop, Ctrl+Shift+F10 save replay.
//! Finished recordings can be dropped straight onto the timeline as video clips.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Mutex;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct RecordOptions {
    /// "screen" | "window"
    pub source: String,
    /// monitor index for "screen"
    pub monitor: u32,
    /// window title for "window"
    pub window: String,
    pub fps: u32,
    /// quality 0 (best) .. 51
    pub quality: u32,
    pub system_audio: bool,
    pub microphone: bool,
    pub out_dir: String,
    /// Replay buffer mode: keep only the last `replay_seconds`.
    pub replay: bool,
    pub replay_seconds: u32,
}

impl Default for RecordOptions {
    fn default() -> Self {
        RecordOptions {
            source: "screen".into(),
            monitor: 0,
            window: String::new(),
            fps: 60,
            quality: 20,
            system_audio: true,
            microphone: false,
            out_dir: String::new(),
            replay: false,
            replay_seconds: 60,
        }
    }
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct RecordStatus {
    pub recording: bool,
    pub replay: bool,
    pub seconds: f64,
    pub last_file: Option<String>,
    pub error: Option<String>,
    pub encoder: String,
    pub capture: String,
}

/// ffmpeg arguments for the video input.
pub fn video_input_args(opt: &RecordOptions, ddagrab: bool) -> Vec<String> {
    let fps = opt.fps.clamp(10, 144);
    if opt.source == "window" && !opt.window.is_empty() {
        return vec!["-f".into(), "gdigrab".into(), "-framerate".into(), fps.to_string(), "-draw_mouse".into(), "1".into(), "-i".into(), format!("title={}", opt.window)];
    }
    if ddagrab {
        vec!["-f".into(), "lavfi".into(), "-i".into(), format!("ddagrab=output_idx={}:framerate={fps}:draw_mouse=1", opt.monitor)]
    } else {
        vec!["-f".into(), "gdigrab".into(), "-framerate".into(), fps.to_string(), "-draw_mouse".into(), "1".into(), "-i".into(), "desktop".into()]
    }
}

/// Encoder arguments (hardware first).
pub fn encoder_args(encoder: &str, q: u32) -> Vec<String> {
    let q = q.to_string();
    let v: Vec<&str> = match encoder {
        "h264_nvenc" => vec!["-c:v", "h264_nvenc", "-preset", "p4", "-tune", "ll", "-rc", "vbr", "-cq", &q, "-b:v", "0"],
        "h264_qsv" => vec!["-c:v", "h264_qsv", "-preset", "faster", "-global_quality", &q],
        "h264_amf" => vec!["-c:v", "h264_amf", "-usage", "lowlatency", "-rc", "cqp", "-qp_i", &q, "-qp_p", &q],
        _ => vec!["-c:v", "libx264", "-preset", "veryfast", "-crf", &q],
    };
    let mut out: Vec<String> = v.into_iter().map(String::from).collect();
    out.extend(["-pix_fmt", "yuv420p", "-g", "120"].map(String::from));
    out
}

/// Concatenate replay segments (oldest first) into `out` with FFmpeg's concat demuxer.
pub fn concat_segments(ff: &std::path::Path, segments: &[PathBuf], out: &std::path::Path) -> Result<(), String> {
    if segments.is_empty() {
        return Err("リプレイ用の映像がまだありません".into());
    }
    let list = out.with_extension("txt");
    let body: String = segments.iter().map(|p| format!("file '{}'\n", p.to_string_lossy().replace('\'', "'\\''"))).collect();
    std::fs::write(&list, body).map_err(|e| e.to_string())?;
    let st = std::process::Command::new(ff)
        .args(["-v", "error", "-y", "-f", "concat", "-safe", "0", "-i"])
        .arg(&list)
        .args(["-c", "copy"])
        .arg(out)
        .status()
        .map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&list);
    if st.success() {
        Ok(())
    } else {
        Err("リプレイの保存に失敗しました".into())
    }
}

/// The newest segments covering `seconds` (segment files are `seg_XXX.mkv`, `seg_secs` long).
pub fn pick_replay_segments(dir: &std::path::Path, seconds: u32, seg_secs: u32) -> Vec<PathBuf> {
    let mut v: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("seg_")))
                .filter_map(|p| Some((p.metadata().ok()?.modified().ok()?, p)))
                .collect()
        })
        .unwrap_or_default();
    v.sort_by_key(|(t, _)| *t);
    // the newest segment is still being written: skip it
    v.pop();
    let need = (seconds.div_ceil(seg_secs.max(1))) as usize;
    let start = v.len().saturating_sub(need);
    v[start..].iter().map(|(_, p)| p.clone()).collect()
}

#[cfg(windows)]
mod imp {
    use super::*;
    use crate::audio::write_wav;
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use std::process::{Child, Command, Stdio};
    use std::sync::{Arc, Mutex as StdMutex};
    use std::time::Instant;

    struct AudioCap {
        _stream: cpal::Stream,
        buf: Arc<StdMutex<(Vec<f32>, Vec<f32>)>>,
        rate: u32,
    }

    pub struct Session {
        opt: RecordOptions,
        child: Child,
        video: PathBuf,
        seg_dir: Option<PathBuf>,
        sys: Option<AudioCap>,
        mic: Option<AudioCap>,
        started: Instant,
        encoder: String,
        capture: String,
    }
    // cpal streams are !Send on Windows; the session is only touched behind a Mutex.
    unsafe impl Send for Session {}

    fn capture_audio(dev: cpal::Device, keep_secs: Option<u32>) -> Option<AudioCap> {
        let cfg = dev.default_output_config().or_else(|_| dev.default_input_config()).ok()?;
        let rate = cfg.sample_rate().0;
        let ch = cfg.channels() as usize;
        let buf: Arc<StdMutex<(Vec<f32>, Vec<f32>)>> = Arc::new(StdMutex::new((vec![], vec![])));
        let b2 = buf.clone();
        let cap = keep_secs.map(|s| s as usize * rate as usize);
        let sc: cpal::StreamConfig = cfg.clone().into();
        let push = move |data: &[f32]| {
            let mut g = b2.lock().unwrap();
            for fr in data.chunks(ch) {
                let l = fr[0];
                let r = if ch > 1 { fr[1] } else { l };
                g.0.push(l);
                g.1.push(r);
            }
            if let Some(c) = cap {
                if g.0.len() > c * 2 {
                    let cut = g.0.len() - c;
                    g.0.drain(..cut);
                    g.1.drain(..cut);
                }
            }
        };
        let err = |e| eprintln!("audio capture: {e}");
        let stream = match cfg.sample_format() {
            cpal::SampleFormat::F32 => dev.build_input_stream(&sc, move |d: &[f32], _| push(d), err, None).ok()?,
            cpal::SampleFormat::I16 => {
                let mut tmp = vec![];
                dev.build_input_stream(
                    &sc,
                    move |d: &[i16], _| {
                        tmp.clear();
                        tmp.extend(d.iter().map(|v| *v as f32 / 32768.0));
                        push(&tmp)
                    },
                    err,
                    None,
                )
                .ok()?
            }
            _ => return None,
        };
        stream.play().ok()?;
        Some(AudioCap { _stream: stream, buf, rate })
    }

    /// Voice-over recording from the default microphone.
    pub struct Mic(AudioCap);
    unsafe impl Send for Mic {}

    pub fn mic_start() -> Result<Mic, String> {
        let dev = cpal::default_host().default_input_device().ok_or("マイクが見つかりません。マイクをつないでから試してください")?;
        capture_audio(dev, None).map(Mic).ok_or_else(|| "マイクを使えません。Windows の設定 → プライバシー → マイク で、アプリの使用を許可してください".to_string())
    }

    impl Mic {
        /// (seconds, level 0..1 of the last 100 ms)
        pub fn status(&self) -> (f64, f32) {
            let g = self.0.buf.lock().unwrap();
            let n = g.0.len();
            let tail = &g.0[n.saturating_sub(self.0.rate as usize / 10)..];
            (n as f64 / self.0.rate as f64, tail.iter().fold(0.0f32, |m, v| m.max(v.abs())).min(1.0))
        }
        pub fn finish(self, path: &std::path::Path) -> Result<f64, String> {
            let (d, _) = self.status();
            dump_audio(&self.0, path, None).ok_or("何も録音されませんでした")?;
            Ok(d)
        }
    }

    fn hidden(cmd: &mut Command) -> &mut Command {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000)
    }

    pub fn start(opt: &RecordOptions) -> Result<Session, String> {
        let ff = crate::export::find_ffmpeg().ok_or("ffmpeg が見つかりません")?;
        let out_dir = if opt.out_dir.is_empty() {
            dirs_video().join("YukkuriStudio")
        } else {
            PathBuf::from(&opt.out_dir)
        };
        std::fs::create_dir_all(&out_dir).map_err(|e| crate::files::friendly(&out_dir, &e))?;
        let encoder = crate::export::resolve_encoder("auto");
        let stamp = chrono_stamp();
        let video = out_dir.join(format!("rec_{stamp}.mkv"));
        let seg_dir = opt.replay.then(|| std::env::temp_dir().join(format!("yk-replay-{stamp}")));
        if let Some(d) = &seg_dir {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        let try_spawn = |ddagrab: bool| -> Result<Child, String> {
            let mut args: Vec<String> = vec!["-hide_banner".into(), "-loglevel".into(), "error".into(), "-y".into()];
            args.extend(video_input_args(opt, ddagrab));
            if ddagrab && opt.source != "window" {
                args.extend(["-vf".into(), "hwdownload,format=bgra".into()]);
            }
            args.extend(encoder_args(&encoder, opt.quality));
            match &seg_dir {
                Some(d) => {
                    let n = (opt.replay_seconds.max(10) / 5 + 2).to_string();
                    args.extend(["-f", "segment", "-segment_time", "5", "-segment_wrap"].map(String::from));
                    args.push(n);
                    args.extend(["-reset_timestamps", "1"].map(String::from));
                    args.push(d.join("seg_%03d.mkv").to_string_lossy().to_string());
                }
                None => args.push(video.to_string_lossy().to_string()),
            }
            let mut c = hidden(Command::new(&ff).args(&args)).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
            std::thread::sleep(std::time::Duration::from_millis(1200));
            if let Ok(Some(_)) = c.try_wait() {
                let mut e = String::new();
                if let Some(mut s) = c.stderr.take() {
                    use std::io::Read;
                    let _ = s.read_to_string(&mut e);
                }
                return Err(e);
            }
            Ok(c)
        };
        let (child, capture) = match try_spawn(opt.source != "window") {
            Ok(c) => (c, if opt.source == "window" { "gdigrab(window)" } else { "ddagrab(GPU)" }),
            Err(_) if opt.source != "window" => (try_spawn(false).map_err(|e| format!("画面キャプチャを開始できません: {e}"))?, "gdigrab"),
            Err(e) => return Err(format!("ウィンドウキャプチャを開始できません: {e}")),
        };
        let host = cpal::default_host();
        let keep = opt.replay.then_some(opt.replay_seconds.max(10));
        let sys = if opt.system_audio { host.default_output_device().and_then(|d| capture_audio(d, keep)) } else { None };
        let mic = if opt.microphone { host.default_input_device().and_then(|d| capture_audio(d, keep)) } else { None };
        Ok(Session { opt: opt.clone(), child, video, seg_dir, sys, mic, started: Instant::now(), encoder, capture: capture.into() })
    }

    fn dirs_video() -> PathBuf {
        std::env::var("USERPROFILE").map(|h| PathBuf::from(h).join("Videos")).unwrap_or_else(|_| std::env::temp_dir())
    }

    fn chrono_stamp() -> String {
        let s = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        s.to_string()
    }

    fn dump_audio(cap: &AudioCap, path: &std::path::Path, tail_secs: Option<f64>) -> Option<PathBuf> {
        let g = cap.buf.lock().unwrap();
        if g.0.is_empty() {
            return None;
        }
        let start = tail_secs.map(|s| g.0.len().saturating_sub((s * cap.rate as f64) as usize)).unwrap_or(0);
        let wav = write_wav(&[&g.0[start..], &g.1[start..]], cap.rate);
        std::fs::write(path, wav).ok()?;
        Some(path.to_path_buf())
    }

    /// Mux video + separate audio tracks (system, mic) into an MP4.
    fn mux(video: &std::path::Path, audios: &[PathBuf], out: &std::path::Path) -> Result<(), String> {
        let ff = crate::export::find_ffmpeg().ok_or("ffmpeg が見つかりません")?;
        let mut cmd = Command::new(ff);
        cmd.args(["-v", "error", "-y", "-i"]).arg(video);
        for a in audios {
            cmd.arg("-i").arg(a);
        }
        cmd.args(["-map", "0:v"]);
        for i in 0..audios.len() {
            cmd.args(["-map", &format!("{}:a", i + 1)]);
        }
        cmd.args(["-c:v", "copy", "-c:a", "aac", "-b:a", "192k", "-shortest", "-movflags", "+faststart"]).arg(out);
        let st = hidden(&mut cmd).status().map_err(|e| e.to_string())?;
        if st.success() {
            Ok(())
        } else {
            Err("録画ファイルの結合に失敗しました".into())
        }
    }

    impl Session {
        pub fn elapsed(&self) -> f64 {
            self.started.elapsed().as_secs_f64()
        }
        pub fn info(&self) -> (String, String) {
            (self.encoder.clone(), self.capture.clone())
        }
        pub fn is_replay(&self) -> bool {
            self.seg_dir.is_some()
        }

        /// Save the replay buffer (last N seconds) to an MP4.
        pub fn save_replay(&self) -> Result<String, String> {
            let dir = self.seg_dir.as_ref().ok_or("リプレイバッファが有効ではありません")?;
            let ff = crate::export::find_ffmpeg().ok_or("ffmpeg が見つかりません")?;
            let segs = pick_replay_segments(dir, self.opt.replay_seconds, 5);
            let tmp = dir.join(format!("replay_{}.mkv", chrono_stamp()));
            concat_segments(&ff, &segs, &tmp)?;
            let secs = segs.len() as f64 * 5.0;
            let mut audios = vec![];
            if let Some(a) = &self.sys {
                audios.extend(dump_audio(a, &dir.join("sys.wav"), Some(secs)));
            }
            if let Some(a) = &self.mic {
                audios.extend(dump_audio(a, &dir.join("mic.wav"), Some(secs)));
            }
            let out = self.video.with_file_name(format!("replay_{}.mp4", chrono_stamp()));
            mux(&tmp, &audios, &out)?;
            let _ = std::fs::remove_file(tmp);
            Ok(out.to_string_lossy().to_string())
        }

        pub fn stop(mut self) -> Result<Option<String>, String> {
            use std::io::Write;
            // ask FFmpeg to finish cleanly ("q"), then wait
            if let Some(mut si) = self.child.stdin.take() {
                let _ = si.write_all(b"q");
            }
            let _ = self.child.wait();
            if self.seg_dir.is_some() {
                let r = self.save_replay().map(Some);
                if let Some(d) = &self.seg_dir {
                    let _ = std::fs::remove_dir_all(d);
                }
                return r;
            }
            let mut audios = vec![];
            if let Some(a) = &self.sys {
                audios.extend(dump_audio(a, &self.video.with_extension("sys.wav"), None));
            }
            if let Some(a) = &self.mic {
                audios.extend(dump_audio(a, &self.video.with_extension("mic.wav"), None));
            }
            let out = self.video.with_extension("mp4");
            mux(&self.video, &audios, &out)?;
            let _ = std::fs::remove_file(&self.video);
            for a in audios {
                let _ = std::fs::remove_file(a);
            }
            Ok(Some(out.to_string_lossy().to_string()))
        }
    }

    /// Ctrl+Shift+F9 = start/stop, Ctrl+Shift+F10 = save replay.
    pub fn start_hotkeys(on_toggle: fn(), on_replay: fn()) {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, VK_F10, VK_F9};
        use windows_sys::Win32::UI::WindowsAndMessaging::{GetMessageW, MSG, WM_HOTKEY};
        std::thread::spawn(move || unsafe {
            let mods = MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT;
            RegisterHotKey(std::ptr::null_mut(), 1, mods, VK_F9 as u32);
            RegisterHotKey(std::ptr::null_mut(), 2, mods, VK_F10 as u32);
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                if msg.message == WM_HOTKEY {
                    match msg.wParam {
                        1 => on_toggle(),
                        2 => on_replay(),
                        _ => {}
                    }
                }
            }
        });
    }
}

#[cfg(windows)]
static SESSION: once_cell::sync::Lazy<Mutex<Option<imp::Session>>> = once_cell::sync::Lazy::new(|| Mutex::new(None));
static LAST: once_cell::sync::Lazy<Mutex<RecordStatus>> = once_cell::sync::Lazy::new(|| Mutex::new(RecordStatus::default()));
#[allow(dead_code)]
static OPTS: once_cell::sync::Lazy<Mutex<RecordOptions>> = once_cell::sync::Lazy::new(|| Mutex::new(RecordOptions::default()));

pub fn start(opt: &RecordOptions) -> Result<(), String> {
    #[cfg(windows)]
    {
        let mut g = SESSION.lock().unwrap();
        if g.is_some() {
            return Err("すでに録画中です".into());
        }
        *OPTS.lock().unwrap() = opt.clone();
        let s = imp::start(opt)?;
        *g = Some(s);
        LAST.lock().unwrap().error = None;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = opt;
        Err("録画は Windows 版のみ対応しています".into())
    }
}

pub fn stop() -> Result<Option<String>, String> {
    #[cfg(windows)]
    {
        let s = SESSION.lock().unwrap().take();
        let r = match s {
            Some(s) => s.stop(),
            None => Ok(None),
        };
        let mut l = LAST.lock().unwrap();
        match &r {
            Ok(Some(p)) => l.last_file = Some(p.clone()),
            Err(e) => l.error = Some(e.clone()),
            _ => {}
        }
        r
    }
    #[cfg(not(windows))]
    Ok(None)
}

pub fn save_replay() -> Result<String, String> {
    #[cfg(windows)]
    {
        let g = SESSION.lock().unwrap();
        let s = g.as_ref().ok_or("録画していません")?;
        let p = s.save_replay()?;
        LAST.lock().unwrap().last_file = Some(p.clone());
        Ok(p)
    }
    #[cfg(not(windows))]
    Err("録画は Windows 版のみ対応しています".into())
}

pub fn status() -> RecordStatus {
    #[allow(unused_mut)]
    let mut st = LAST.lock().unwrap().clone();
    #[cfg(windows)]
    {
        if let Some(s) = SESSION.lock().unwrap().as_ref() {
            st.recording = true;
            st.replay = s.is_replay();
            st.seconds = s.elapsed();
            let (e, c) = s.info();
            st.encoder = e;
            st.capture = c;
        }
    }
    st
}

/// Register global hotkeys once (Windows).
pub fn enable_hotkeys() {
    #[cfg(windows)]
    {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            imp::start_hotkeys(
                || {
                    if status().recording {
                        let _ = stop();
                    } else {
                        let o = OPTS.lock().unwrap().clone();
                        if let Err(e) = start(&o) {
                            LAST.lock().unwrap().error = Some(e);
                        }
                    }
                },
                || {
                    if let Err(e) = save_replay() {
                        LAST.lock().unwrap().error = Some(e);
                    }
                },
            )
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn args_and_replay_selection() {
        let o = RecordOptions { source: "window".into(), window: "Minecraft".into(), ..Default::default() };
        assert!(video_input_args(&o, true).contains(&"title=Minecraft".to_string()));
        let s = RecordOptions::default();
        assert!(video_input_args(&s, true).iter().any(|a| a.starts_with("ddagrab")));
        assert!(video_input_args(&s, false).contains(&"desktop".to_string()));
        assert!(encoder_args("h264_nvenc", 20).contains(&"-cq".to_string()));

        let d = tempfile::tempdir().unwrap();
        for i in 0..6 {
            std::fs::write(d.path().join(format!("seg_{i:03}.mkv")), b"x").unwrap();
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        // 12 s of replay with 5 s segments = 3 newest finished segments (the last one is in progress)
        let segs = pick_replay_segments(d.path(), 12, 5);
        let names: Vec<String> = segs.iter().map(|p| p.file_name().unwrap().to_string_lossy().to_string()).collect();
        assert_eq!(names, vec!["seg_002.mkv", "seg_003.mkv", "seg_004.mkv"]);
    }

    #[test]
    fn concat_real_segments() {
        let Some(ff) = crate::export::find_ffmpeg() else { return };
        let d = tempfile::tempdir().unwrap();
        let mut segs = vec![];
        for i in 0..2 {
            let p = d.path().join(format!("seg_{i:03}.mkv"));
            let ok = std::process::Command::new(&ff)
                .args(["-v", "error", "-f", "lavfi", "-i", "testsrc=size=64x36:rate=10:duration=1", "-c:v", "libx264", "-pix_fmt", "yuv420p"])
                .arg(&p)
                .status()
                .map(|s| s.success())
                .unwrap_or(false);
            if !ok {
                return;
            }
            segs.push(p);
        }
        let out = d.path().join("replay.mkv");
        concat_segments(&ff, &segs, &out).unwrap();
        let dur = crate::video::probe_duration(&out.to_string_lossy()).unwrap();
        assert!((dur - 2.0).abs() < 0.3, "{dur}");
    }
}


// ---------- voice-over (microphone) ----------

#[cfg(windows)]
static MIC: Mutex<Option<imp::Mic>> = Mutex::new(None);

pub fn mic_available() -> bool {
    cfg!(windows)
}

pub fn mic_start() -> Result<(), String> {
    #[cfg(windows)]
    {
        let m = imp::mic_start()?;
        *MIC.lock().unwrap_or_else(|e| e.into_inner()) = Some(m);
        Ok(())
    }
    #[cfg(not(windows))]
    Err("マイク録音は Windows 版だけの機能です".into())
}

/// (seconds, level) while recording.
pub fn mic_status() -> Option<(f64, f32)> {
    #[cfg(windows)]
    return MIC.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|m| m.status());
    #[cfg(not(windows))]
    None
}

/// Stop; `Some(path)` writes a WAV and returns its length, `None` discards.
pub fn mic_stop(path: Option<&std::path::Path>) -> Result<f64, String> {
    #[cfg(windows)]
    {
        let m = MIC.lock().unwrap_or_else(|e| e.into_inner()).take().ok_or("録音していません")?;
        match path {
            Some(p) => m.finish(p),
            None => Ok(0.0),
        }
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Err("録音していません".into())
    }
}
