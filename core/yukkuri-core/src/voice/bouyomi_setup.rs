//! BouyomiChan setup helpers: locate the program, build the plugin against the user's own
//! Bouyomichan.exe, (re)start BouyomiChan, and wait for the plugin to answer.
//!
//! The plugin is compiled on the user's PC with the .NET Framework 3.5 compiler that ships with
//! Windows (BouyomiChan itself needs .NET 3.5). Compiling against the real Bouyomichan.exe
//! guarantees that `IPlugin` and friends match the installed BouyomiChan exactly.

use super::bouyomi::Bouyomi;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// `BouyomiChan.exe` in `dir` (case-insensitive).
pub fn find_exe(dir: &Path) -> Option<PathBuf> {
    std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).find(|p| {
        p.file_name().map(|n| n.to_string_lossy().eq_ignore_ascii_case("BouyomiChan.exe")).unwrap_or(false)
    })
}

#[cfg(windows)]
fn hidden(cmd: &mut Command) -> &mut Command {
    use std::os::windows::process::CommandExt;
    cmd.creation_flags(0x0800_0000) // CREATE_NO_WINDOW
}

#[cfg(not(windows))]
fn hidden(cmd: &mut Command) -> &mut Command {
    cmd
}

pub fn is_running() -> bool {
    if !cfg!(windows) {
        return false;
    }
    hidden(Command::new("tasklist").args(["/FI", "IMAGENAME eq BouyomiChan.exe", "/NH"]))
        .stdin(Stdio::null())
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).to_lowercase().contains("bouyomichan.exe"))
        .unwrap_or(false)
}

/// Close BouyomiChan (politely first, then forcefully). Returns true if it was running.
pub fn stop() -> bool {
    if !is_running() {
        return false;
    }
    let _ = hidden(Command::new("taskkill").args(["/IM", "BouyomiChan.exe"])).stdin(Stdio::null()).output();
    let t = Instant::now();
    while is_running() && t.elapsed() < Duration::from_secs(6) {
        std::thread::sleep(Duration::from_millis(300));
    }
    if is_running() {
        let _ = hidden(Command::new("taskkill").args(["/F", "/IM", "BouyomiChan.exe"])).stdin(Stdio::null()).output();
        std::thread::sleep(Duration::from_millis(800));
    }
    true
}

pub fn start(dir: &Path) -> Result<(), String> {
    let exe = find_exe(dir).ok_or_else(|| format!("BouyomiChan.exe が見つかりません: {}", dir.display()))?;
    Command::new(&exe).current_dir(dir).spawn().map_err(|e| format!("棒読みちゃんを起動できません: {e}"))?;
    Ok(())
}

/// Wait until the Yukkuri Studio plugin answers (true) or the timeout elapses (false).
pub fn wait_for_plugin(addr: &str, timeout: Duration) -> bool {
    let t = Instant::now();
    while t.elapsed() < timeout {
        if Bouyomi::new(addr).ping().is_ok() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    false
}

/// Start BouyomiChan if it is not running and the plugin is not answering. Returns whether the
/// plugin answers afterwards.
pub fn ensure_started(dir: &str, addr: &str) -> bool {
    use once_cell::sync::Lazy;
    use std::sync::Mutex;
    // one attempt at a time; remember a failure for a minute so parallel synthesis doesn't stall
    static LAST_FAIL: Lazy<Mutex<Option<Instant>>> = Lazy::new(|| Mutex::new(None));
    if Bouyomi::new(addr).ping().is_ok() {
        return true;
    }
    if dir.trim().is_empty() || !cfg!(windows) {
        return false;
    }
    let mut g = LAST_FAIL.lock().unwrap();
    if Bouyomi::new(addr).ping().is_ok() {
        return true;
    }
    if g.is_some_and(|t| t.elapsed() < Duration::from_secs(60)) {
        return false;
    }
    let dir = Path::new(dir);
    let ok = (is_running() || start(dir).is_ok()) && wait_for_plugin(addr, Duration::from_secs(20));
    *g = if ok { None } else { Some(Instant::now()) };
    ok
}

/// The .NET Framework 2.0/3.5 C# compiler (CLR 2.0), present wherever BouyomiChan runs.
pub fn find_csc() -> Option<PathBuf> {
    let win = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
    ["v3.5", "v2.0.50727"]
        .iter()
        .map(|v| Path::new(&win).join("Microsoft.NET").join("Framework").join(v).join("csc.exe"))
        .find(|p| p.exists())
}

/// Compile the plugin against the user's Bouyomichan.exe. Returns the DLL path, or the compiler
/// output on failure.
pub fn compile_plugin(bouyomi_dir: &Path, src_dir: &Path, out_dir: &Path) -> Result<PathBuf, String> {
    let csc = find_csc().ok_or("NET Framework 3.5 のコンパイラ (csc.exe) が見つかりません")?;
    let exe = find_exe(bouyomi_dir).ok_or("BouyomiChan.exe が見つかりません")?;
    std::fs::create_dir_all(out_dir).map_err(|e| e.to_string())?;
    let out = out_dir.join("Plugin_YukkuriStudio.dll");
    let _ = std::fs::remove_file(&out);
    let mut cmd = Command::new(csc);
    cmd.arg("/nologo").arg("/target:library").arg("/platform:x86").arg("/optimize+");
    cmd.arg(format!("/r:{}", exe.display()));
    // managed helper assemblies that ship with BouyomiChan (FNF.*.dll)
    if let Ok(rd) = std::fs::read_dir(bouyomi_dir) {
        for p in rd.flatten().map(|e| e.path()) {
            let n = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
            if n.starts_with("fnf") && n.ends_with(".dll") {
                cmd.arg(format!("/r:{}", p.display()));
            }
        }
    }
    cmd.arg(format!("/out:{}", out.display()));
    cmd.arg(src_dir.join("Plugin_YukkuriStudio.cs")).arg(src_dir.join("BridgeCore.cs"));
    let o = hidden(&mut cmd).stdin(Stdio::null()).output().map_err(|e| format!("コンパイラを起動できません: {e}"))?;
    if o.status.success() && out.exists() {
        Ok(out)
    } else {
        let mut msg = String::from_utf8_lossy(&o.stdout).to_string();
        msg.push_str(&String::from_utf8_lossy(&o.stderr));
        Err(format!("プラグインのビルドに失敗しました:\n{}", msg.trim()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_exe_case_insensitively() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("bouyomichan.EXE"), b"x").unwrap();
        assert!(find_exe(d.path()).is_some());
        assert!(find_exe(&d.path().join("missing")).is_none());
    }

    #[test]
    fn not_started_without_dir() {
        assert!(!ensure_started("", "127.0.0.1:1"));
    }
}
