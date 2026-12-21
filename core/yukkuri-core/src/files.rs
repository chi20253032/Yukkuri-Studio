//! Robust file handling: friendly error messages, atomic writes with backups, project-relative
//! media paths and relinking of missing files.

use crate::model::{Appearance, Background, ItemKind, Project};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

/// Japanese, actionable message for an I/O error on `path`.
pub fn friendly(path: &Path, e: &std::io::Error) -> String {
    let p = path.display();
    let why = match (e.kind(), e.raw_os_error()) {
        (_, Some(32)) | (_, Some(33)) => "他のアプリがこのファイルを使用中です。動画プレイヤーや OneDrive の同期を閉じてから再試行してください".to_string(),
        (_, Some(206)) | (_, Some(3)) if !path.exists() => "パスが長すぎるか、途中のフォルダが存在しません".to_string(),
        (_, Some(112)) | (ErrorKind::StorageFull, _) => "ディスクの空き容量が足りません".to_string(),
        (ErrorKind::NotFound, _) => "ファイルまたはフォルダが見つかりません（移動・削除・外付けドライブの取り外しを確認してください）".to_string(),
        (ErrorKind::PermissionDenied, _) => "書き込み・読み込みの権限がありません（読み取り専用、保護されたフォルダ、OneDrive のオンライン専用ファイルの可能性があります）".to_string(),
        (ErrorKind::InvalidData, _) | (ErrorKind::UnexpectedEof, _) => "ファイルが壊れているか、対応していない形式です".to_string(),
        _ => e.to_string(),
    };
    format!("{why}\n{p}")
}

/// Write atomically: temp file in the same folder → flush → replace. Keeps the previous version
/// as a rotating backup in `backup_dir` (up to `keep` generations).
pub fn atomic_write(path: &Path, bytes: &[u8], backup_dir: Option<&Path>, keep: usize) -> Result<(), String> {
    use std::io::Write;
    if let Some(dir) = path.parent() {
        if !dir.as_os_str().is_empty() && !dir.exists() {
            std::fs::create_dir_all(dir).map_err(|e| friendly(dir, &e))?;
        }
    }
    if let (Some(bdir), true) = (backup_dir, path.exists()) {
        if std::fs::create_dir_all(bdir).is_ok() {
            let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
            let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "project".into());
            let _ = std::fs::copy(path, bdir.join(format!("{stamp}-{name}")));
            if let Ok(rd) = std::fs::read_dir(bdir) {
                let mut v: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
                v.sort();
                while v.len() > keep {
                    let _ = std::fs::remove_file(v.remove(0));
                }
            }
        }
    }
    let tmp = path.with_extension(format!("{}.tmp", path.extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_default()));
    {
        let mut f = std::fs::File::create(&tmp).map_err(|e| friendly(&tmp, &e))?;
        f.write_all(bytes).map_err(|e| friendly(&tmp, &e))?;
        f.sync_all().map_err(|e| friendly(&tmp, &e))?;
    }
    // rename can fail transiently on Windows (antivirus / indexer holding the target): retry
    let mut last = None;
    for i in 0..5 {
        match std::fs::rename(&tmp, path) {
            Ok(()) => return Ok(()),
            Err(e) => {
                last = Some(e);
                std::thread::sleep(std::time::Duration::from_millis(100 * (i + 1)));
            }
        }
    }
    let _ = std::fs::remove_file(&tmp);
    Err(friendly(path, &last.unwrap()))
}

/// Call `f` for every media path in the project.
pub fn for_each_path(p: &mut Project, mut f: impl FnMut(&mut String)) {
    if let Background::Image { path } = &mut p.settings.background {
        f(path);
    }
    if let Some(font) = &mut p.settings.subtitle.font {
        f(font);
    }
    for c in p.characters.iter_mut() {
        if let Appearance::Images { dir } | Appearance::Parts { dir } = &mut c.appearance {
            f(dir);
        }
    }
    for it in p.items.iter_mut() {
        match &mut it.kind {
            ItemKind::Image { path, .. } | ItemKind::Bgm { path, .. } | ItemKind::Se { path, .. } | ItemKind::Video { path, .. } => f(path),
            ItemKind::Background { background: Background::Image { path } } => f(path),
            _ => {}
        }
    }
}

/// Make paths inside `base` relative (stored as "./..."), so moving the project folder works.
pub fn to_relative(p: &mut Project, base: &Path) {
    for_each_path(p, |s| {
        let path = Path::new(s.as_str());
        if path.is_absolute() {
            if let Ok(rel) = path.strip_prefix(base) {
                *s = format!("./{}", rel.to_string_lossy().replace('\\', "/"));
            }
        }
    });
}

/// Resolve "./..." paths against `base`.
pub fn to_absolute(p: &mut Project, base: &Path) {
    for_each_path(p, |s| {
        if let Some(rel) = s.strip_prefix("./") {
            *s = base.join(rel).to_string_lossy().to_string();
        }
    });
}

/// Paths referenced by the project that do not exist.
pub fn missing(p: &Project) -> Vec<String> {
    let mut q = p.clone();
    let mut v = vec![];
    for_each_path(&mut q, |s| {
        if !s.is_empty() && !s.starts_with(crate::sfx::PREFIX) && !Path::new(s.as_str()).exists() && !v.contains(s) {
            v.push(s.clone());
        }
    });
    v
}

/// Replace every occurrence of `from` with `to`.
pub fn relink(p: &mut Project, from: &str, to: &str) -> usize {
    let mut n = 0;
    for_each_path(p, |s| {
        if s == from {
            *s = to.to_string();
            n += 1;
        }
    });
    n
}

/// Look for missing files by name under `search_dirs` (recursively, bounded). Returns fixes.
pub fn auto_relink(p: &mut Project, search_dirs: &[PathBuf]) -> Vec<(String, String)> {
    let miss = missing(p);
    let mut fixes = vec![];
    for m in miss {
        let Some(name) = Path::new(&m).file_name().map(|n| n.to_owned()) else { continue };
        let mut found = None;
        'outer: for d in search_dirs {
            let mut stack = vec![(d.clone(), 0)];
            let mut visited = 0;
            while let Some((dir, depth)) = stack.pop() {
                visited += 1;
                if visited > 4000 {
                    break;
                }
                let Ok(rd) = std::fs::read_dir(&dir) else { continue };
                for e in rd.flatten() {
                    let path = e.path();
                    if path.is_dir() {
                        if depth < 6 {
                            stack.push((path, depth + 1));
                        }
                    } else if path.file_name() == Some(name.as_os_str()) {
                        found = Some(path);
                        break 'outer;
                    }
                }
            }
        }
        if let Some(f) = found {
            let to = f.to_string_lossy().to_string();
            relink(p, &m, &to);
            fixes.push((m, to));
        }
    }
    fixes
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{layers, Item};

    #[test]
    fn atomic_write_with_backups() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("日本語 フォルダ #1").join("p.ykproj");
        let b = d.path().join("bk");
        for i in 0..5 {
            atomic_write(&f, format!("v{i}").as_bytes(), Some(&b), 3).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(3));
        }
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "v4");
        assert_eq!(std::fs::read_dir(&b).unwrap().count(), 3);
    }

    #[test]
    fn friendly_messages() {
        let e = std::io::Error::from(ErrorKind::NotFound);
        assert!(friendly(Path::new("x"), &e).contains("見つかりません"));
        let e = std::io::Error::from_raw_os_error(32);
        if cfg!(windows) {
            assert!(friendly(Path::new("x"), &e).contains("使用中"));
        }
    }

    #[test]
    fn relative_paths_and_relink() {
        let d = tempfile::tempdir().unwrap();
        let assets = d.path().join("assets");
        std::fs::create_dir_all(assets.join("sub")).unwrap();
        std::fs::write(assets.join("sub").join("bgm.mp3"), b"x").unwrap();
        let mut p = Project::new("t");
        let inside = assets.join("sub").join("bgm.mp3").to_string_lossy().to_string();
        p.items.push(Item::new(layers::BGM, 0.0, 1.0, ItemKind::Bgm { path: inside.clone(), volume: 0.3 }));
        p.items.push(Item::new(layers::IMAGE, 0.0, 1.0, ItemKind::Image { path: "/nowhere/pic.png".into(), x: 0.5, y: 0.5, scale: 1.0 }));
        to_relative(&mut p, d.path());
        assert!(matches!(&p.items[0].kind, ItemKind::Bgm { path, .. } if path == "./assets/sub/bgm.mp3"));
        to_absolute(&mut p, d.path());
        assert!(matches!(&p.items[0].kind, ItemKind::Bgm { path, .. } if Path::new(path).exists()));
        assert_eq!(missing(&p), vec!["/nowhere/pic.png".to_string()]);
        // the file reappears elsewhere: auto relink finds it by name
        std::fs::write(assets.join("pic.png"), b"x").unwrap();
        let fixes = auto_relink(&mut p, &[d.path().to_path_buf()]);
        assert_eq!(fixes.len(), 1);
        assert!(missing(&p).is_empty());
    }
}
