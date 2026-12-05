//! Android export: hardware H.264 + AAC encoding through the NDK (AMediaCodec / AMediaMuxer).
//! Used when no ffmpeg binary is available (always the case on Android).

#![cfg(target_os = "android")]

use crate::audio;
use crate::export::ExportOptions;
use crate::model::Project;
use crate::render::{to_rgba, FrameContext, Renderer};
use crate::voice::Voiced;
use rayon::prelude::*;
use std::collections::HashMap;
use std::ffi::{c_char, c_void, CString};
use std::os::fd::IntoRawFd;
use std::sync::atomic::{AtomicBool, Ordering};

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct BufferInfo {
    offset: i32,
    size: i32,
    presentation_time_us: i64,
    flags: u32,
}

type Codec = c_void;
type Format = c_void;
type Muxer = c_void;

#[link(name = "mediandk")]
extern "C" {
    fn AMediaFormat_new() -> *mut Format;
    fn AMediaFormat_delete(f: *mut Format) -> i32;
    fn AMediaFormat_setString(f: *mut Format, name: *const c_char, value: *const c_char);
    fn AMediaFormat_setInt32(f: *mut Format, name: *const c_char, value: i32);
    fn AMediaCodec_createEncoderByType(mime: *const c_char) -> *mut Codec;
    fn AMediaCodec_configure(c: *mut Codec, f: *const Format, surface: *mut c_void, crypto: *mut c_void, flags: u32) -> i32;
    fn AMediaCodec_start(c: *mut Codec) -> i32;
    fn AMediaCodec_stop(c: *mut Codec) -> i32;
    fn AMediaCodec_delete(c: *mut Codec) -> i32;
    fn AMediaCodec_dequeueInputBuffer(c: *mut Codec, timeout_us: i64) -> isize;
    fn AMediaCodec_getInputBuffer(c: *mut Codec, idx: usize, out_size: *mut usize) -> *mut u8;
    fn AMediaCodec_queueInputBuffer(c: *mut Codec, idx: usize, offset: i64, size: usize, time_us: u64, flags: u32) -> i32;
    fn AMediaCodec_dequeueOutputBuffer(c: *mut Codec, info: *mut BufferInfo, timeout_us: i64) -> isize;
    fn AMediaCodec_getOutputBuffer(c: *mut Codec, idx: usize, out_size: *mut usize) -> *mut u8;
    fn AMediaCodec_getOutputFormat(c: *mut Codec) -> *mut Format;
    fn AMediaCodec_releaseOutputBuffer(c: *mut Codec, idx: usize, render: bool) -> i32;
    fn AMediaMuxer_new(fd: i32, format: i32) -> *mut Muxer;
    fn AMediaMuxer_delete(m: *mut Muxer) -> i32;
    fn AMediaMuxer_addTrack(m: *mut Muxer, f: *const Format) -> isize;
    fn AMediaMuxer_start(m: *mut Muxer) -> i32;
    fn AMediaMuxer_stop(m: *mut Muxer) -> i32;
    fn AMediaMuxer_writeSampleData(m: *mut Muxer, track: usize, data: *const u8, info: *const BufferInfo) -> i32;
}

const CONFIGURE_ENCODE: u32 = 1;
const FLAG_CODEC_CONFIG: u32 = 2;
const FLAG_EOS: u32 = 4;
const INFO_TRY_AGAIN: isize = -1;
const INFO_FORMAT_CHANGED: isize = -2;
const MUXER_MPEG4: i32 = 0;

fn cs(s: &str) -> CString {
    CString::new(s).unwrap()
}

struct Enc {
    codec: *mut Codec,
}

impl Drop for Enc {
    fn drop(&mut self) {
        unsafe {
            AMediaCodec_stop(self.codec);
            AMediaCodec_delete(self.codec);
        }
    }
}

unsafe fn make_encoder(mime: &str, ints: &[(&str, i32)]) -> Result<Enc, String> {
    let codec = AMediaCodec_createEncoderByType(cs(mime).as_ptr());
    if codec.is_null() {
        return Err(format!("{mime} エンコーダーがありません"));
    }
    let f = AMediaFormat_new();
    AMediaFormat_setString(f, cs("mime").as_ptr(), cs(mime).as_ptr());
    for (k, v) in ints {
        AMediaFormat_setInt32(f, cs(k).as_ptr(), *v);
    }
    let r = AMediaCodec_configure(codec, f, std::ptr::null_mut(), std::ptr::null_mut(), CONFIGURE_ENCODE);
    AMediaFormat_delete(f);
    if r != 0 {
        AMediaCodec_delete(codec);
        return Err(format!("{mime} の設定に失敗しました ({r})"));
    }
    if AMediaCodec_start(codec) != 0 {
        AMediaCodec_delete(codec);
        return Err(format!("{mime} を開始できません"));
    }
    Ok(Enc { codec })
}

/// Encoded sample waiting for the muxer.
struct Sample {
    data: Vec<u8>,
    info: BufferInfo,
}

/// Drain available output. Returns the output format when it changes.
unsafe fn drain(e: &Enc, out: &mut Vec<Sample>, fmt: &mut Option<*mut Format>, timeout: i64) -> bool {
    let mut eos = false;
    loop {
        let mut info = BufferInfo::default();
        let idx = AMediaCodec_dequeueOutputBuffer(e.codec, &mut info, timeout);
        if idx == INFO_TRY_AGAIN {
            break;
        }
        if idx == INFO_FORMAT_CHANGED {
            *fmt = Some(AMediaCodec_getOutputFormat(e.codec));
            continue;
        }
        if idx < 0 {
            continue;
        }
        let mut size = 0usize;
        let p = AMediaCodec_getOutputBuffer(e.codec, idx as usize, &mut size);
        if !p.is_null() && info.size > 0 && info.flags & FLAG_CODEC_CONFIG == 0 {
            let s = std::slice::from_raw_parts(p.add(info.offset as usize), info.size as usize);
            out.push(Sample { data: s.to_vec(), info: BufferInfo { offset: 0, ..info } });
        }
        AMediaCodec_releaseOutputBuffer(e.codec, idx as usize, false);
        if info.flags & FLAG_EOS != 0 {
            eos = true;
            break;
        }
    }
    eos
}

/// RGBA → NV12 (BT.709, limited range).
fn rgba_to_nv12(rgba: &[u8], w: usize, h: usize, out: &mut [u8]) {
    let (y_plane, uv) = out.split_at_mut(w * h);
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) * 4;
            let (r, g, b) = (rgba[i] as f32, rgba[i + 1] as f32, rgba[i + 2] as f32);
            y_plane[y * w + x] = (16.0 + 0.1826 * r + 0.6142 * g + 0.0620 * b).clamp(0.0, 255.0) as u8;
        }
    }
    for y in (0..h).step_by(2) {
        for x in (0..w).step_by(2) {
            let mut acc = [0f32; 3];
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let i = (((y + dy).min(h - 1)) * w + (x + dx).min(w - 1)) * 4;
                acc[0] += rgba[i] as f32;
                acc[1] += rgba[i + 1] as f32;
                acc[2] += rgba[i + 2] as f32;
            }
            let (r, g, b) = (acc[0] / 4.0, acc[1] / 4.0, acc[2] / 4.0);
            let o = (y / 2) * w + x;
            if o + 1 < uv.len() {
                uv[o] = (128.0 - 0.1006 * r - 0.3386 * g + 0.4392 * b).clamp(0.0, 255.0) as u8;
                uv[o + 1] = (128.0 + 0.4392 * r - 0.3989 * g - 0.0403 * b).clamp(0.0, 255.0) as u8;
            }
        }
    }
}

pub fn export(project: &Project, voices: &HashMap<String, Voiced>, renderer: &Renderer, opt: &ExportOptions, cancel: &AtomicBool, progress: &dyn Fn(u64, u64)) -> Result<(), String> {
    let (ow, oh) = crate::export::output_size(project, opt);
    let w = (ow & !15).max(16) as usize;
    let h = (oh & !1).max(16) as usize;
    let fps = opt.fps.unwrap_or(project.settings.fps).max(1);
    let total = ((project.duration() + 0.3) * fps as f64).ceil() as u64;

    // ---- audio first (kept in memory) ----
    let clips: HashMap<String, audio::Clip> = voices.iter().map(|(k, v)| (k.clone(), v.clip.clone())).collect();
    let ext = crate::export::load_external_audio(project);
    let (l, r) = audio::mix_project(project, &clips, &ext, opt.normalize_loudness);
    let mut audio_samples = vec![];
    let mut audio_fmt = None;
    unsafe {
        let a = make_encoder("audio/mp4a-latm", &[("sample-rate", 48000), ("channel-count", 2), ("bitrate", (opt.audio_bitrate_k.min(320) * 1000) as i32), ("aac-profile", 2), ("max-input-size", 16384)])?;
        let n = l.len();
        let mut pos = 0usize;
        let mut sent_eos = false;
        while !sent_eos {
            let idx = AMediaCodec_dequeueInputBuffer(a.codec, 10_000);
            if idx >= 0 {
                let mut cap = 0usize;
                let buf = AMediaCodec_getInputBuffer(a.codec, idx as usize, &mut cap);
                let frames = ((cap / 4).min(1024)).min(n - pos);
                let dst = std::slice::from_raw_parts_mut(buf, cap);
                for i in 0..frames {
                    let ls = (l[pos + i].clamp(-1.0, 1.0) * 32767.0) as i16;
                    let rs = (r[pos + i].clamp(-1.0, 1.0) * 32767.0) as i16;
                    dst[i * 4..i * 4 + 2].copy_from_slice(&ls.to_le_bytes());
                    dst[i * 4 + 2..i * 4 + 4].copy_from_slice(&rs.to_le_bytes());
                }
                let pts = (pos as u64 * 1_000_000) / 48_000;
                pos += frames;
                let flags = if pos >= n { FLAG_EOS } else { 0 };
                AMediaCodec_queueInputBuffer(a.codec, idx as usize, 0, frames * 4, pts, flags);
                sent_eos = flags != 0;
            }
            drain(&a, &mut audio_samples, &mut audio_fmt, 0);
        }
        while !drain(&a, &mut audio_samples, &mut audio_fmt, 10_000) {}
    }

    // ---- video ----
    let file = std::fs::File::create(&opt.path).map_err(|e| format!("{}: {e}", opt.path))?;
    let fd = file.into_raw_fd();
    let bitrate = ((w * h) as f64 * fps as f64 * (0.25 - opt.crf.min(40) as f64 * 0.005)).max(1_000_000.0) as i32;
    let ctx = FrameContext { project, voices };
    unsafe {
        let mut v = None;
        let mut color = 21; // YUV420SemiPlanar (NV12)
        for c in [21, 19] {
            if let Ok(e) = make_encoder("video/avc", &[("width", w as i32), ("height", h as i32), ("color-format", c), ("bitrate", bitrate), ("frame-rate", fps as i32), ("i-frame-interval", 2)]) {
                v = Some(e);
                color = c;
                break;
            }
        }
        let v = v.ok_or("H.264 ハードウェアエンコーダーを初期化できません")?;
        let muxer = AMediaMuxer_new(fd, MUXER_MPEG4);
        if muxer.is_null() {
            return Err("MP4 マルチプレクサを作成できません".into());
        }
        let mut video_fmt = None;
        let mut video_samples = vec![];
        let mut started = false;
        let (mut vt, mut at) = (0usize, 0usize);
        let mut write_pending = |video_fmt: &Option<*mut Format>, video_samples: &mut Vec<Sample>, started: &mut bool, vt: &mut usize, at: &mut usize| {
            if !*started {
                let (Some(vf), Some(af)) = (video_fmt, audio_fmt) else { return };
                *vt = AMediaMuxer_addTrack(muxer, *vf) as usize;
                *at = AMediaMuxer_addTrack(muxer, af) as usize;
                AMediaMuxer_start(muxer);
                *started = true;
                for s in &audio_samples {
                    AMediaMuxer_writeSampleData(muxer, *at, s.data.as_ptr(), &s.info);
                }
            }
            for s in video_samples.drain(..) {
                AMediaMuxer_writeSampleData(muxer, *vt, s.data.as_ptr(), &s.info);
            }
        };
        let batch = (rayon::current_num_threads() * 2).max(2) as u64;
        let mut f = 0u64;
        let mut yuv = vec![0u8; w * h * 3 / 2];
        let mut err = None;
        while f < total {
            if cancel.load(Ordering::Relaxed) {
                err = Some("キャンセルされました".to_string());
                break;
            }
            let end = (f + batch).min(total);
            let frames: Vec<Vec<u8>> = (f..end).into_par_iter().map(|i| crate::export::frame_rgba(renderer, &ctx, i as f64 / fps as f64, w as u32, h as u32, opt.vertical)).collect();
            for (k, fr) in frames.iter().enumerate() {
                if color == 21 {
                    rgba_to_nv12(fr, w, h, &mut yuv);
                } else {
                    // planar I420: de-interleave the chroma
                    rgba_to_nv12(fr, w, h, &mut yuv);
                    let (_, uv) = yuv.split_at_mut(w * h);
                    let q = w * h / 4;
                    let tmp = uv.to_vec();
                    for i in 0..q {
                        uv[i] = tmp[i * 2];
                        uv[q + i] = tmp[i * 2 + 1];
                    }
                }
                let pts = ((f + k as u64) * 1_000_000) / fps as u64;
                loop {
                    let idx = AMediaCodec_dequeueInputBuffer(v.codec, 10_000);
                    if idx >= 0 {
                        let mut cap = 0usize;
                        let buf = AMediaCodec_getInputBuffer(v.codec, idx as usize, &mut cap);
                        let n = yuv.len().min(cap);
                        std::ptr::copy_nonoverlapping(yuv.as_ptr(), buf, n);
                        AMediaCodec_queueInputBuffer(v.codec, idx as usize, 0, n, pts, 0);
                        break;
                    }
                    drain(&v, &mut video_samples, &mut video_fmt, 0);
                    write_pending(&video_fmt, &mut video_samples, &mut started, &mut vt, &mut at);
                }
                drain(&v, &mut video_samples, &mut video_fmt, 0);
                write_pending(&video_fmt, &mut video_samples, &mut started, &mut vt, &mut at);
            }
            f = end;
            progress(f, total);
        }
        // end of stream
        loop {
            let idx = AMediaCodec_dequeueInputBuffer(v.codec, 10_000);
            if idx >= 0 {
                AMediaCodec_queueInputBuffer(v.codec, idx as usize, 0, 0, (total * 1_000_000) / fps as u64, FLAG_EOS);
                break;
            }
            drain(&v, &mut video_samples, &mut video_fmt, 0);
        }
        let mut guard = 0;
        while !drain(&v, &mut video_samples, &mut video_fmt, 10_000) && guard < 3000 {
            write_pending(&video_fmt, &mut video_samples, &mut started, &mut vt, &mut at);
            guard += 1;
        }
        write_pending(&video_fmt, &mut video_samples, &mut started, &mut vt, &mut at);
        if started {
            AMediaMuxer_stop(muxer);
        }
        AMediaMuxer_delete(muxer);
        libc_close(fd);
        if let Some(e) = err {
            let _ = std::fs::remove_file(&opt.path);
            return Err(e);
        }
        if !started {
            return Err("エンコーダーから出力が得られませんでした".into());
        }
    }
    if opt.write_srt {
        let _ = std::fs::write(std::path::Path::new(&opt.path).with_extension("srt"), crate::export::srt(project));
    }
    if opt.write_chapters {
        let _ = std::fs::write(std::path::Path::new(&opt.path).with_extension("chapters.txt"), crate::export::youtube_chapters(project));
    }
    Ok(())
}

extern "C" {
    fn close(fd: i32) -> i32;
}

unsafe fn libc_close(fd: i32) {
    close(fd);
}
