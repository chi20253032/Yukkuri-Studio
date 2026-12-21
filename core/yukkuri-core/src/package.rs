//! One-file project packages (`.ykpack`): the project plus every asset it uses, so it can be
//! moved between Windows and Android.

use crate::files::for_each_path;
use crate::model::{Item, Project};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

const PROJECT: &str = "project.ykproj";

fn walk(dir: &Path, out: &mut Vec<PathBuf>, depth: u32) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        // no symlinks: they could point anywhere on the disk
        let Ok(t) = e.file_type() else { continue };
        if t.is_dir() && depth < 6 {
            walk(&e.path(), out, depth + 1);
        } else if t.is_file() {
            out.push(e.path());
        }
    }
}

/// Write `p` and its assets to `dest`. Returns (files packed, missing paths).
pub fn save(p: &Project, dest: &Path) -> Result<(usize, Vec<String>), String> {
    let tmp = dest.with_extension("ykpack.tmp");
    let r = write(p, &tmp).and_then(|v| {
        std::fs::rename(&tmp, dest).map_err(|e| crate::files::friendly(dest, &e))?;
        Ok(v)
    });
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    r
}

fn write(p: &Project, tmp: &Path) -> Result<(usize, Vec<String>), String> {
    let mut q = p.clone();
    let mut map: HashMap<String, String> = HashMap::new();
    let mut files: Vec<(PathBuf, String)> = vec![];
    let mut missing = vec![];
    for_each_path(&mut q, |s| {
        if s.is_empty() || s.starts_with(crate::sfx::PREFIX) {
            return;
        }
        if let Some(n) = map.get(s) {
            *s = n.clone();
            return;
        }
        let src = PathBuf::from(s.as_str());
        let base = src.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "file".into());
        // the index keeps equal names from different folders apart
        let rel = format!("assets/{:03}/{}", map.len() + 1, base);
        if src.is_dir() {
            let mut v = vec![];
            walk(&src, &mut v, 0);
            for f in v {
                if let Ok(r) = f.strip_prefix(&src) {
                    files.push((f.clone(), format!("{rel}/{}", r.to_string_lossy().replace('\\', "/"))));
                }
            }
        } else if src.is_file() {
            files.push((src, rel.clone()));
        } else {
            missing.push(s.clone());
            return;
        }
        map.insert(s.clone(), format!("./{rel}"));
        *s = format!("./{rel}");
    });
    let f = std::fs::File::create(tmp).map_err(|e| crate::files::friendly(tmp, &e))?;
    let mut z = zip::ZipWriter::new(std::io::BufWriter::new(f));
    let opt = zip::write::SimpleFileOptions::default().large_file(true);
    let err = |e: zip::result::ZipError| format!("パッケージを書けません: {e}");
    z.start_file(PROJECT, opt).map_err(err)?;
    z.write_all(&serde_json::to_vec_pretty(&q).map_err(|e| e.to_string())?).map_err(|e| crate::files::friendly(tmp, &e))?;
    for (src, name) in &files {
        // media is already compressed
        let packed = ["mp4", "mov", "mkv", "webm", "mp3", "m4a", "ogg", "png", "jpg", "jpeg", "webp", "gif"].contains(&src.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default().as_str());
        z.start_file(name.as_str(), if packed { opt.compression_method(zip::CompressionMethod::Stored) } else { opt }).map_err(err)?;
        let mut r = std::fs::File::open(src).map_err(|e| crate::files::friendly(src, &e))?;
        std::io::copy(&mut r, &mut z).map_err(|e| crate::files::friendly(tmp, &e))?;
    }
    z.finish().map_err(err)?.flush().map_err(|e| crate::files::friendly(tmp, &e))?;
    Ok((files.len(), missing))
}

/// Unpack into a new folder under `into`; returns the path of the project file inside it.
pub fn open(src: &Path, into: &Path) -> Result<PathBuf, String> {
    let f = std::fs::File::open(src).map_err(|e| crate::files::friendly(src, &e))?;
    let mut z = zip::ZipArchive::new(std::io::BufReader::new(f)).map_err(|_| "このファイルは Yukkuri Studio のパッケージではないか、壊れています".to_string())?;
    // validate before writing anything
    let mut text = String::new();
    z.by_name(PROJECT).map_err(|_| "パッケージの中にプロジェクトがありません".to_string())?.read_to_string(&mut text).map_err(|e| e.to_string())?;
    let mut p: Project = serde_json::from_str(&text).map_err(|e| format!("パッケージのプロジェクトを読めません: {e}"))?;
    p.items.iter_mut().for_each(Item::sanitize);
    let stem = src.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "package".into());
    let mut dir = into.join(&stem);
    let mut n = 2;
    while dir.exists() {
        dir = into.join(format!("{stem} ({n})"));
        n += 1;
    }
    let r = (|| {
        for i in 0..z.len() {
            let mut e = z.by_index(i).map_err(|e| e.to_string())?;
            // refuses absolute paths and ".." (a crafted package must not write elsewhere)
            let Some(rel) = e.enclosed_name() else { return Err("パッケージに不正なパスが含まれています".to_string()) };
            if e.is_symlink() {
                return Err("パッケージに不正なファイルが含まれています".into());
            }
            let out = dir.join(rel);
            if e.is_dir() {
                std::fs::create_dir_all(&out).map_err(|x| crate::files::friendly(&out, &x))?;
                continue;
            }
            if let Some(d) = out.parent() {
                std::fs::create_dir_all(d).map_err(|x| crate::files::friendly(d, &x))?;
            }
            let mut w = std::fs::File::create(&out).map_err(|x| crate::files::friendly(&out, &x))?;
            std::io::copy(&mut e, &mut w).map_err(|x| crate::files::friendly(&out, &x))?;
        }
        Ok(dir.join(PROJECT))
    })();
    if r.is_err() {
        let _ = std::fs::remove_dir_all(&dir);
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::*;

    #[test]
    fn roundtrip_with_assets() {
        let d = tempfile::tempdir().unwrap();
        let (a, b) = (d.path().join("a"), d.path().join("b"));
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        // same file name in two folders
        std::fs::write(a.join("絵.png"), b"one").unwrap();
        std::fs::write(b.join("絵.png"), b"two").unwrap();
        let mut p = Project::new("t");
        for x in [&a, &b] {
            p.items.push(Item::new(1, 0.0, 1.0, ItemKind::Image { path: x.join("絵.png").to_string_lossy().into(), x: 0.5, y: 0.5, scale: 1.0 }));
        }
        p.items.push(Item::new(6, 0.0, 1.0, ItemKind::Se { path: "builtin:se/pon".into(), volume: 1.0 }));
        p.items.push(Item::new(6, 0.0, 1.0, ItemKind::Se { path: "/nope.wav".into(), volume: 1.0 }));
        let f = d.path().join("x.ykpack");
        let (n, miss) = save(&p, &f).unwrap();
        assert_eq!((n, miss), (2, vec!["/nope.wav".to_string()]));
        let proj = open(&f, &d.path().join("out")).unwrap();
        let again = open(&f, &d.path().join("out")).unwrap();
        assert_ne!(proj, again);
        let mut q: Project = serde_json::from_slice(&std::fs::read(&proj).unwrap()).unwrap();
        crate::files::to_absolute(&mut q, proj.parent().unwrap());
        let read = |i: usize| match &q.items[i].kind {
            ItemKind::Image { path, .. } => std::fs::read(path).unwrap(),
            _ => vec![],
        };
        assert_eq!((read(0), read(1)), (b"one".to_vec(), b"two".to_vec()));
        assert!(matches!(&q.items[2].kind, ItemKind::Se { path, .. } if path == "builtin:se/pon"));
    }

    #[test]
    fn rejects_escaping_paths() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("evil.ykpack");
        let mut z = zip::ZipWriter::new(std::fs::File::create(&f).unwrap());
        let o = zip::write::SimpleFileOptions::default();
        z.start_file(PROJECT, o).unwrap();
        z.write_all(&serde_json::to_vec(&Project::new("t")).unwrap()).unwrap();
        z.start_file("../evil.txt", o).unwrap();
        z.write_all(b"x").unwrap();
        z.finish().unwrap();
        assert!(open(&f, &d.path().join("out")).is_err());
        assert!(!d.path().join("evil.txt").exists());
        assert!(open(&d.path().join("none.ykpack"), d.path()).is_err());
    }
}
