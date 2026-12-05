//! Video export via FFmpeg (raw RGBA frames piped to stdin), subtitles and chapters.

use crate::audio;
use crate::kana;
use crate::model::{ItemKind, Project};
use crate::render::{to_rgba, FrameContext, Renderer};
use crate::voice::Voiced;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ExportOptions {
    pub path: String,
    /// libx264 | libx265 | h264_nvenc | hevc_nvenc | av1_nvenc | h264_qsv | h264_amf | libsvtav1 | prores_ks
    pub encoder: String,
    /// Quality 0 (best) .. 51
    pub crf: u32,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub fps: Option<u32>,
    pub audio_bitrate_k: u32,
    pub normalize_loudness: bool,
    pub write_srt: bool,
    pub write_chapters: bool,
    /// Vertical 9:16 "shorts" version (picture centred, subtitle below).
    #[serde(default)]
    pub vertical: bool,
}

/// One output frame (RGBA) for the export options.
pub fn frame_rgba(renderer: &Renderer, ctx: &FrameContext, t: f64, w: u32, h: u32, vertical: bool) -> Vec<u8> {
    if vertical {
        to_rgba(&renderer.render_vertical(ctx, t, w, h))
    } else {
        to_rgba(&renderer.render(ctx, t, w, h))
    }
}

/// Output size for the options (vertical: 9:16 at the requested short side).
pub fn output_size(project: &Project, opt: &ExportOptions) -> (u32, u32) {
    let w = opt.width.unwrap_or(project.settings.width);
    let h = opt.height.unwrap_or(project.settings.height);
    if opt.vertical {
        let short = w.min(h).max(2);
        (short & !1, ((short as f64 * 16.0 / 9.0).round() as u32) & !1)
    } else {
        (w & !1, h & !1)
    }
}

impl Default for ExportOptions {
    fn default() -> Self {
        ExportOptions {
            path: "output.mp4".into(),
            encoder: "auto".into(),
            crf: 18,
            width: None,
            height: None,
            fps: None,
            audio_bitrate_k: 320,
            normalize_loudness: true,
            write_srt: true,
            write_chapters: true,
            vertical: false,
        }
    }
}

pub fn find_ffmpeg() -> Option<PathBuf> {
    let exe = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };
    if let Ok(p) = std::env::var("YK_FFMPEG") {
        let p = PathBuf::from(p);
        if p.exists() {
            return Some(p);
        }
    }
    for d in crate::resource_dirs() {
        for c in [d.join(exe), d.join("ffmpeg").join(exe), d.join("bin").join(exe)] {
            if c.exists() {
                return Some(c);
            }
        }
    }
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|d| d.join(exe)).find(|p| p.exists())
}

/// Encoders that the bundled ffmpeg supports *and* that actually work on this machine.
pub fn available_encoders() -> Vec<String> {
    // probing hardware encoders spawns FFmpeg several times: do it once per run
    use once_cell::sync::Lazy;
    static CACHE: Lazy<std::sync::Mutex<Option<Vec<String>>>> = Lazy::new(|| std::sync::Mutex::new(None));
    if let Some(v) = CACHE.lock().unwrap().as_ref() {
        return v.clone();
    }
    let v = probe_encoders();
    if !v.is_empty() {
        *CACHE.lock().unwrap() = Some(v.clone());
    }
    v
}

fn probe_encoders() -> Vec<String> {
    let Some(ff) = find_ffmpeg() else {
        return if cfg!(target_os = "android") { vec!["mediacodec_h264".into()] } else { vec![] };
    };
    let wanted = ["libx264", "libx265", "h264_nvenc", "hevc_nvenc", "av1_nvenc", "h264_qsv", "hevc_qsv", "h264_amf", "hevc_amf", "libsvtav1", "prores_ks"];
    let out = crate::quiet_command(&ff).args(["-hide_banner", "-encoders"]).stdin(Stdio::null()).output();
    let Ok(out) = out else { return vec![] };
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    wanted
        .iter()
        .filter(|e| text.contains(&format!(" {e} ")))
        .filter(|e| {
            if !e.contains("nvenc") && !e.contains("qsv") && !e.contains("amf") {
                return true;
            }
            // probe hardware encoder with a tiny encode
            crate::quiet_command(&ff)
                .args(["-v", "error", "-f", "lavfi", "-i", "color=black:s=256x256:d=0.1", "-c:v", e, "-f", "null", "-"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .map(|s| s.success())
                .unwrap_or(false)
        })
        .map(|s| s.to_string())
        .collect()
}

/// "auto" → best hardware H.264 encoder that works here, else libx264.
pub fn resolve_encoder(enc: &str) -> String {
    if enc != "auto" {
        return enc.to_string();
    }
    use once_cell::sync::Lazy;
    static BEST: Lazy<String> = Lazy::new(|| {
        let av = available_encoders();
        ["h264_nvenc", "h264_qsv", "h264_amf"].iter().find(|e| av.iter().any(|a| a == *e)).map(|s| s.to_string()).unwrap_or_else(|| "libx264".into())
    });
    BEST.clone()
}

fn encoder_args(enc: &str, crf: u32) -> Vec<String> {
    let q = crf.to_string();
    let v: Vec<&str> = match enc {
        "libx264" => vec!["-c:v", "libx264", "-preset", "slow", "-crf", &q, "-pix_fmt", "yuv420p", "-tune", "animation"],
        "libx265" => vec!["-c:v", "libx265", "-preset", "medium", "-crf", &q, "-pix_fmt", "yuv420p10le", "-tag:v", "hvc1"],
        "h264_nvenc" => vec!["-c:v", "h264_nvenc", "-preset", "p6", "-rc", "vbr", "-cq", &q, "-b:v", "0", "-pix_fmt", "yuv420p"],
        "hevc_nvenc" => vec!["-c:v", "hevc_nvenc", "-preset", "p6", "-rc", "vbr", "-cq", &q, "-b:v", "0", "-pix_fmt", "p010le", "-tag:v", "hvc1"],
        "av1_nvenc" => vec!["-c:v", "av1_nvenc", "-preset", "p6", "-cq", &q, "-pix_fmt", "p010le"],
        "h264_qsv" | "hevc_qsv" => vec!["-c:v", enc, "-global_quality", &q, "-pix_fmt", "nv12"],
        "h264_amf" | "hevc_amf" => vec!["-c:v", enc, "-quality", "quality", "-rc", "cqp", "-qp_i", &q, "-qp_p", &q, "-pix_fmt", "yuv420p"],
        "libsvtav1" => vec!["-c:v", "libsvtav1", "-preset", "6", "-crf", &q, "-pix_fmt", "yuv420p10le"],
        "prores_ks" => vec!["-c:v", "prores_ks", "-profile:v", "3", "-pix_fmt", "yuv422p10le"],
        _ => vec!["-c:v", "libx264", "-preset", "medium", "-crf", &q, "-pix_fmt", "yuv420p"],
    };
    v.into_iter().map(String::from).collect()
}

fn ts_srt(t: f64) -> String {
    let ms = (t * 1000.0).round() as u64;
    format!("{:02}:{:02}:{:02},{:03}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000)
}

pub fn srt(project: &Project) -> String {
    let mut s = String::new();
    for (i, it) in project.lines().iter().enumerate() {
        let l = it.as_line().unwrap();
        let name = project.character(&l.character).map(|c| c.name.clone()).unwrap_or_default();
        s.push_str(&format!("{}\n{} --> {}\n{}: {}\n\n", i + 1, ts_srt(it.start), ts_srt(it.end()), name, kana::display_text(&l.text.replace("\\n", "\n"))));
    }
    s
}

pub fn youtube_chapters(project: &Project) -> String {
    let mut ch = project.chapters();
    if ch.first().is_none_or(|c| c.0 > 0.01) {
        ch.insert(0, (0.0, "オープニング".into()));
    }
    ch.iter()
        .map(|(t, title)| {
            let s = *t as u64;
            if s >= 3600 {
                format!("{}:{:02}:{:02} {}", s / 3600, s / 60 % 60, s % 60, title)
            } else {
                format!("{}:{:02} {}", s / 60, s % 60, title)
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn load_external_audio(project: &Project) -> HashMap<String, audio::Clip> {
    let mut m: HashMap<String, audio::Clip> = crate::video::project_video_audio(project).into_iter().map(|(k, (c, _))| (k, c)).collect();
    for it in &project.items {
        if let ItemKind::Bgm { path, .. } | ItemKind::Se { path, .. } = &it.kind {
            if !m.contains_key(path) {
                if let Ok(c) = audio::load_audio_file(path) {
                    m.insert(path.clone(), c.resample(audio::MIX_RATE));
                }
            }
        }
    }
    m
}

/// Render the full video. `progress(done, total)` is called from the encoding thread.
pub fn export(
    project: &Project,
    voices: &HashMap<String, Voiced>,
    renderer: &Renderer,
    opt: &ExportOptions,
    cancel: &AtomicBool,
    progress: &dyn Fn(u64, u64),
) -> Result<(), String> {
    #[cfg(target_os = "android")]
    if find_ffmpeg().is_none() {
        return crate::export_android::export(project, voices, renderer, opt, cancel, progress);
    }
    let ff = find_ffmpeg().ok_or("ffmpeg が見つかりません")?;
    let (w, h) = output_size(project, opt);
    let fps = opt.fps.unwrap_or(project.settings.fps).max(1);
    let total = ((project.duration() + 0.3) * fps as f64).ceil() as u64;

    // audio
    let clips: HashMap<String, audio::Clip> = voices.iter().map(|(k, v)| (k.clone(), v.clip.clone())).collect();
    let ext = load_external_audio(project);
    let (l, r) = audio::mix_project(project, &clips, &ext, opt.normalize_loudness);
    let tmp = std::env::temp_dir().join(format!("yk-{}.wav", uuid::Uuid::new_v4()));
    audio::write_file(&tmp, &audio::write_wav(&[&l, &r], audio::MIX_RATE)).map_err(|e| e.to_string())?;

    let out = Path::new(&opt.path);
    if let Some(d) = out.parent() {
        if !d.as_os_str().is_empty() {
            std::fs::create_dir_all(d).map_err(|e| crate::files::friendly(d, &e))?;
            // fail early with a clear message instead of an FFmpeg error at the end
            let probe = d.join(format!(".yk-write-test-{}", uuid::Uuid::new_v4()));
            std::fs::write(&probe, b"").map_err(|e| crate::files::friendly(d, &e))?;
            let _ = std::fs::remove_file(probe);
        }
    }
    let encoder = resolve_encoder(&opt.encoder);
    let use_yuv = (crate::gpu::active() || std::env::var("YK_FORCE_GPU").is_ok()) && w % 8 == 0 && h % 2 == 0 && !encoder.contains("prores") && !encoder.contains("265") && !encoder.contains("hevc") && !encoder.contains("av1");
    let mut args: Vec<String> = vec![
        "-y".into(), "-hide_banner".into(), "-loglevel".into(), "error".into(),
        "-f".into(), "rawvideo".into(), "-pix_fmt".into(), (if use_yuv { "yuv420p" } else { "rgba" }).into(),
        "-s".into(), format!("{w}x{h}"), "-r".into(), fps.to_string(), "-i".into(), "-".into(),
        "-i".into(), tmp.to_string_lossy().into(),
    ];
    if use_yuv {
        args.extend(["-color_range", "tv", "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709"].map(String::from));
    }
    args.extend(encoder_args(&encoder, opt.crf));
    let is_mov = opt.path.to_lowercase().ends_with(".mov");
    if is_mov && opt.encoder == "prores_ks" {
        args.extend(["-c:a", "pcm_s16le"].map(String::from));
    } else if opt.path.to_lowercase().ends_with(".webm") {
        args.extend(["-c:a", "libopus", "-b:a", "256k"].map(String::from));
    } else {
        args.extend(["-c:a".into(), "aac".into(), "-b:a".into(), format!("{}k", opt.audio_bitrate_k)]);
    }
    args.extend(["-movflags", "+faststart", "-shortest"].map(String::from));
    args.push(opt.path.clone());

    let mut child = crate::quiet_command(&ff)
        .args(&args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("ffmpeg 起動失敗: {e}"))?;
    let mut stdin = child.stdin.take().unwrap();
    let ctx = FrameContext { project, voices };
    let batch = (rayon::current_num_threads() * 2).max(2) as u64;
    let mut f = 0u64;
    let mut err = None;
    while f < total {
        if cancel.load(Ordering::Relaxed) {
            err = Some("キャンセルされました".to_string());
            break;
        }
        let end = (f + batch).min(total);
        let mut frames: Vec<Vec<u8>> = (f..end).into_par_iter().map(|i| frame_rgba(renderer, &ctx, i as f64 / fps as f64, w, h, opt.vertical)).collect();
        if use_yuv {
            // GPU colour conversion (RGBA → YUV420p BT.709); CPU fallback per frame
            for fr in frames.iter_mut() {
                *fr = crate::gpu::rgba_to_yuv420(fr, w as usize, h as usize).0;
            }
        }
        for fr in frames {
            if let Err(e) = stdin.write_all(&fr) {
                err = Some(format!("ffmpeg への書き込みに失敗: {e}"));
                break;
            }
        }
        if err.is_some() {
            break;
        }
        f = end;
        progress(f, total);
    }
    drop(stdin);
    let output = child.wait_with_output().map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&tmp);
    if let Some(e) = err {
        let _ = std::fs::remove_file(&opt.path);
        return Err(e);
    }
    if !output.status.success() {
        return Err(format!("ffmpeg エラー: {}", String::from_utf8_lossy(&output.stderr)));
    }
    if opt.write_srt {
        let _ = std::fs::write(out.with_extension("srt"), srt(project));
    }
    if opt.write_chapters {
        let _ = std::fs::write(out.with_extension("chapters.txt"), youtube_chapters(project));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::*;

    #[test]
    fn srt_format() {
        assert_eq!(ts_srt(3661.5), "01:01:01,500");
        let mut p = Project::new("t");
        p.items.push(Item::new(layers::SCENE, 65.0, 1.0, ItemKind::Scene { title: "本編".into(), transition: Anim::Fade }));
        let c = youtube_chapters(&p);
        assert_eq!(c, "0:00 オープニング\n1:05 本編");
    }
}
