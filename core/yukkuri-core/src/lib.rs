//! Yukkuri Studio core: everything except the UI.

pub mod ai;
pub mod audio;
pub mod audiofx;
pub mod package;
pub mod sfx;
pub mod shapes;
pub mod textimport;
pub mod review;
pub mod dialog;
pub mod effects;
pub mod library;
pub mod parts;
pub mod update;
pub mod engine;
pub mod export;
pub mod files;
pub mod gpu;
#[cfg(target_os = "android")]
pub mod export_android;
pub mod ffi;
pub mod kana;
pub mod model;
pub mod playback;
pub mod recorder;
pub mod render;
pub mod script;
pub mod video;
pub mod voice;

use std::path::PathBuf;

/// Directories searched for bundled resources (fonts, ffmpeg, assets).
pub fn resource_dirs() -> Vec<PathBuf> {
    let mut v = vec![];
    if let Ok(d) = std::env::var("YK_RESOURCES") {
        v.push(PathBuf::from(d));
    }
    if let Ok(d) = std::env::var("COMPOSE_RESOURCES_DIR") {
        v.push(PathBuf::from(d));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(d) = exe.parent() {
            v.push(d.to_path_buf());
            v.push(d.join("resources"));
            v.push(d.join("app").join("resources"));
            if let Some(p) = d.parent() {
                v.push(p.join("app").join("resources"));
            }
        }
    }
    v
}

pub fn default_data_dir() -> PathBuf {
    if let Ok(a) = std::env::var("APPDATA") {
        return PathBuf::from(a).join("YukkuriStudio");
    }
    if let Ok(h) = std::env::var("HOME") {
        return PathBuf::from(h).join(".yukkuri-studio");
    }
    std::env::temp_dir().join("yukkuri-studio")
}

/// Create a command that never opens a console window on Windows (GUI app spawning FFmpeg etc.).
pub fn quiet_command<S: AsRef<std::ffi::OsStr>>(program: S) -> std::process::Command {
    #[allow(unused_mut)]
    let mut c = std::process::Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    c
}
