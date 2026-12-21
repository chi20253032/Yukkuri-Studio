//! C ABI used by the Kotlin UI (JNA on desktop and Android).
//!
//! * `yk_init(data_dir)` must be called once.
//! * `yk_call(json)` dispatches a command and returns a JSON string (free with `yk_free`).
//! * `yk_render(t, w, h, out)` renders a preview frame as straight RGBA into `out` (w*h*4 bytes).

use crate::engine::{Engine, ENGINE};
use serde_json::{json, Value};
use std::ffi::{c_char, CStr, CString};
use std::sync::Mutex;

fn to_c(v: Value) -> *mut c_char {
    CString::new(v.to_string()).unwrap_or_default().into_raw()
}

/// # Safety
/// `data_dir` must be a valid NUL terminated UTF-8 string.
#[no_mangle]
pub unsafe extern "C" fn yk_init(data_dir: *const c_char) -> i32 {
    let dir = if data_dir.is_null() { String::new() } else { CStr::from_ptr(data_dir).to_string_lossy().to_string() };
    let dir = if dir.is_empty() { crate::default_data_dir() } else { dir.into() };
    let mut g = ENGINE.write().unwrap();
    if g.is_none() {
        *g = Some(Mutex::new(Engine::new(dir)));
    }
    0
}

/// # Safety
/// `json` must be a valid NUL terminated UTF-8 string.
#[no_mangle]
pub unsafe extern "C" fn yk_call(json_cmd: *const c_char) -> *mut c_char {
    let s = if json_cmd.is_null() { "{}".into() } else { CStr::from_ptr(json_cmd).to_string_lossy().to_string() };
    let r = std::panic::catch_unwind(|| {
        let cmd: Value = serde_json::from_str(&s).map_err(|e| e.to_string())?;
        if ENGINE.read().unwrap().is_none() {
            yk_init(std::ptr::null());
        }
        let g = ENGINE.read().unwrap();
        if cmd["cmd"] == "pick_file" {
            // modal OS dialog: must not hold the engine lock
            return crate::dialog::pick(&cmd);
        }
        // these must answer while something else holds the engine
        match cmd["cmd"].as_str() {
            Some("ai_progress") => return Ok(serde_json::to_value(crate::ai::progress()).unwrap()),
            Some("ai_cancel") => {
                crate::ai::cancel();
                return Ok(json!({}));
            }
            _ => {}
        }
        if cmd["cmd"] == "ai_chat" {
            // the network round-trip must not block preview rendering: release the lock meanwhile
            let (cfg, current, assets) = {
                let e = g.as_ref().unwrap().lock().unwrap_or_else(|p| p.into_inner());
                (e.config.ai.clone(), crate::script::to_script(&e.project), e.asset_files())
            };
            let history: Vec<crate::ai::ChatMessage> = serde_json::from_value(cmd["history"].clone()).unwrap_or_default();
            let msg = cmd["message"].as_str().unwrap_or_default().to_string();
            let mut opt: crate::ai::AiOptions = serde_json::from_value(cmd["options"].clone()).unwrap_or_default();
            if opt.assets.is_empty() {
                opt.assets = assets;
            }
            let job = crate::ai::Job::begin()?;
            let r = crate::ai::co_create_ex(&cfg, &history, &current, &msg, &opt, &crate::ai::call_claude);
            drop(job);
            // keep the conversation with the project
            if let Ok(res) = &r {
                let mut e = g.as_ref().unwrap().lock().unwrap_or_else(|p| p.into_inner());
                e.project.ai_history.push(crate::model::AiTurn { role: "user".into(), content: msg.clone() });
                e.project.ai_history.push(crate::model::AiTurn { role: "assistant".into(), content: res.explanation.clone() });
                e.dirty = true;
            }
            return r.map(|r| serde_json::to_value(r).unwrap());
        }
        if let Some(c @ ("ai_generate" | "ai_rewrite" | "ai_youtube" | "library_scan" | "waveform" | "silence_find" | "ai_direct" | "ai_variants" | "ai_review")) = cmd["cmd"].as_str() {
            let job = {
                let e = g.as_ref().unwrap().lock().unwrap_or_else(|p| p.into_inner());
                e.ai_prepare(c, &cmd)?
            };
            return job();
        }
        let mut e = g.as_ref().unwrap().lock().unwrap_or_else(|p| p.into_inner());
        e.handle(&cmd)
    });
    match r {
        Ok(Ok(mut v)) => {
            if v.is_object() {
                v["ok"] = json!(true);
                to_c(v)
            } else {
                to_c(json!({"ok": true, "value": v}))
            }
        }
        Ok(Err(e)) => to_c(json!({"ok": false, "error": e})),
        Err(_) => to_c(json!({"ok": false, "error": "internal error (panic)"})),
    }
}

/// # Safety
/// `p` must come from `yk_call`.
#[no_mangle]
pub unsafe extern "C" fn yk_free(p: *mut c_char) {
    if !p.is_null() {
        drop(CString::from_raw(p));
    }
}

/// # Safety
/// `out` must point to at least `w*h*4` writable bytes.
#[no_mangle]
pub unsafe extern "C" fn yk_render(t: f64, w: u32, h: u32, out: *mut u8) -> i32 {
    if out.is_null() || w == 0 || h == 0 {
        return -1;
    }
    let r = std::panic::catch_unwind(|| {
        let g = ENGINE.read().unwrap();
        let Some(m) = g.as_ref() else { return None };
        let e = m.lock().unwrap_or_else(|p| p.into_inner());
        Some(e.render_rgba(t, w, h))
    });
    match r {
        Ok(Some(buf)) => {
            std::ptr::copy_nonoverlapping(buf.as_ptr(), out, buf.len().min(w as usize * h as usize * 4));
            0
        }
        _ => -2,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ffi_roundtrip() {
        unsafe {
            let d = tempfile::tempdir().unwrap();
            let dir = CString::new(d.path().to_string_lossy().to_string()).unwrap();
            yk_init(dir.as_ptr());
            let cmd = CString::new(r#"{"cmd":"version"}"#).unwrap();
            let p = yk_call(cmd.as_ptr());
            let s = CStr::from_ptr(p).to_string_lossy().to_string();
            yk_free(p);
            assert!(s.contains("\"ok\":true"), "{s}");
            let bad = CString::new(r#"{"cmd":"nope"}"#).unwrap();
            let p = yk_call(bad.as_ptr());
            assert!(CStr::from_ptr(p).to_string_lossy().contains("\"ok\":false"));
            yk_free(p);
            let mut buf = vec![0u8; 32 * 18 * 4];
            assert_eq!(yk_render(0.0, 32, 18, buf.as_mut_ptr()), 0);
            assert!(buf.iter().any(|b| *b != 0));
        }
    }
}
