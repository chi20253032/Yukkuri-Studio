//! Setup.exe = this stub + a zip of the app image + 16-byte trailer (payload offset u64 LE, b"YKSETUP1").
//! It unpacks the app into a temp folder and starts its Material 3 Expressive setup UI (`--setup <dir>`).
//! `/S` (or `--silent`) installs without UI.
#![cfg_attr(windows, windows_subsystem = "windows")]

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::Command;

const MAGIC: &[u8; 8] = b"YKSETUP1";

/// Locates the payload range (offset, length) inside `exe`.
pub fn payload_range(f: &mut File) -> std::io::Result<(u64, u64)> {
    let len = f.seek(SeekFrom::End(0))?;
    if len < 16 {
        return Err(std::io::Error::other("no payload"));
    }
    f.seek(SeekFrom::End(-16))?;
    let mut t = [0u8; 16];
    f.read_exact(&mut t)?;
    if &t[8..] != MAGIC {
        return Err(std::io::Error::other("no payload"));
    }
    let off = u64::from_le_bytes(t[..8].try_into().unwrap());
    if off > len - 16 {
        return Err(std::io::Error::other("bad payload"));
    }
    Ok((off, len - 16 - off))
}

struct Slice {
    f: File,
    start: u64,
    len: u64,
    pos: u64,
}
impl Read for Slice {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let left = (self.len - self.pos) as usize;
        let n = buf.len().min(left);
        let r = self.f.read(&mut buf[..n])?;
        self.pos += r as u64;
        Ok(r)
    }
}
impl Seek for Slice {
    fn seek(&mut self, p: SeekFrom) -> std::io::Result<u64> {
        let np = match p {
            SeekFrom::Start(x) => x as i64,
            SeekFrom::End(x) => self.len as i64 + x,
            SeekFrom::Current(x) => self.pos as i64 + x,
        };
        if np < 0 {
            return Err(std::io::Error::other("seek before start"));
        }
        self.pos = np as u64;
        self.f.seek(SeekFrom::Start(self.start + self.pos))?;
        Ok(self.pos)
    }
}

pub fn extract(exe: &Path, to: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let mut f = File::open(exe)?;
    let (start, len) = payload_range(&mut f)?;
    f.seek(SeekFrom::Start(start))?;
    let mut z = zip::ZipArchive::new(Slice { f, start, len, pos: 0 })?;
    z.extract(to)?;
    Ok(())
}

fn find_exe(dir: &Path) -> Option<PathBuf> {
    let direct = dir.join("YukkuriStudio.exe");
    if direct.is_file() {
        return Some(direct);
    }
    std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path().join("YukkuriStudio.exe")).find(|p| p.is_file())
}

fn log(msg: &str) {
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(std::env::temp_dir().join("YukkuriStudioSetup.log")) {
        let _ = writeln!(f, "[setup] {msg}");
    }
}

fn fail(msg: &str, silent: bool) -> ! {
    eprintln!("{msg}");
    log(msg);
    #[cfg(windows)]
    if !silent {
        let _ = Command::new("powershell")
            .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &format!("Add-Type -AssemblyName PresentationFramework; [System.Windows.MessageBox]::Show('{}', 'Yukkuri Studio Setup')", msg.replace('\'', "''"))])
            .status();
    }
    std::process::exit(1)
}

fn main() {
    let silent = std::env::args().skip(1).any(|a| a.eq_ignore_ascii_case("/S") || a == "--silent");
    let exe = std::env::current_exe().unwrap_or_else(|_| fail("セットアップを開始できませんでした", silent));
    let tmp = std::env::temp_dir().join(format!("YukkuriStudioSetup-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    log(&format!("extract {} -> {}", exe.display(), tmp.display()));
    if let Err(e) = extract(&exe, &tmp) {
        let _ = std::fs::remove_dir_all(&tmp);
        fail(&format!("インストーラーが壊れています: {e}"), silent);
    }
    let Some(app) = find_exe(&tmp) else {
        let _ = std::fs::remove_dir_all(&tmp);
        fail("インストーラーの中身が見つかりません", silent);
    };
    let src = app.parent().unwrap().to_path_buf();
    let mut cmd = Command::new(&app);
    cmd.arg("--setup").arg(&src).current_dir(&src);
    if silent {
        cmd.arg("--silent");
    }
    log(&format!("launch {}", app.display()));
    let code = cmd.status().map(|s| s.code().unwrap_or(1)).unwrap_or(1);
    log(&format!("app exited {code}"));
    let _ = std::fs::remove_dir_all(&tmp);
    std::process::exit(code);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn roundtrip_payload() {
        let d = std::env::temp_dir().join(format!("yks-test-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let exe = d.join("setup.bin");
        let mut zbuf = std::io::Cursor::new(Vec::new());
        {
            let mut w = zip::ZipWriter::new(&mut zbuf);
            w.start_file("YukkuriStudio/YukkuriStudio.exe", zip::write::SimpleFileOptions::default()).unwrap();
            w.write_all(b"hello").unwrap();
            w.finish().unwrap();
        }
        let stub = b"MZ-stub-bytes".to_vec();
        let mut all = stub.clone();
        all.extend_from_slice(zbuf.get_ref());
        all.extend_from_slice(&(stub.len() as u64).to_le_bytes());
        all.extend_from_slice(MAGIC);
        std::fs::write(&exe, all).unwrap();
        let out = d.join("out");
        extract(&exe, &out).unwrap();
        let app = find_exe(&out).unwrap();
        assert_eq!(std::fs::read(app).unwrap(), b"hello");
        // a file without trailer is rejected
        std::fs::write(&exe, b"plain").unwrap();
        assert!(extract(&exe, &d.join("o2")).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }
}
