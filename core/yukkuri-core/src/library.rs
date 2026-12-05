//! Asset library: BGM / sound effects / images / videos from user folders, with tags.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Asset {
    pub path: String,
    pub name: String,
    /// "bgm" | "se" | "image" | "video"
    pub kind: String,
    pub tags: Vec<String>,
    pub size: u64,
}

pub fn kind_of(path: &Path) -> Option<&'static str> {
    let ext = path.extension()?.to_string_lossy().to_lowercase();
    Some(match ext.as_str() {
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" => "image",
        "mp4" | "mov" | "mkv" | "webm" | "avi" => "video",
        "mp3" | "wav" | "ogg" | "m4a" | "flac" | "opus" | "aac" => {
            // short clips and folders named like SE are effects; everything else is music
            let s = path.to_string_lossy().to_lowercase();
            let se_dir = ["se", "効果音", "sfx", "sound effect", "soundeffect"].iter().any(|k| {
                path.ancestors().skip(1).take(4).any(|a| a.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().contains(k)))
            });
            let small = std::fs::metadata(path).map(|m| m.len() < 400_000).unwrap_or(false);
            if se_dir || (small && !s.contains("bgm")) {
                "se"
            } else {
                "bgm"
            }
        }
        _ => return None,
    })
}

/// Scan folders (depth ≤ 5, at most `limit` files). Folder names become tags; user tags are merged.
pub fn scan(dirs: &[String], user_tags: &BTreeMap<String, Vec<String>>, limit: usize) -> Vec<Asset> {
    let mut out = vec![];
    for root in dirs {
        let rp = Path::new(root);
        let mut stack = vec![(rp.to_path_buf(), 0)];
        while let Some((d, depth)) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&d) else { continue };
            let mut entries: Vec<_> = rd.flatten().map(|e| e.path()).collect();
            entries.sort();
            for p in entries {
                if p.is_dir() {
                    if depth < 5 {
                        stack.push((p, depth + 1));
                    }
                    continue;
                }
                let Some(kind) = kind_of(&p) else { continue };
                let path = p.to_string_lossy().to_string();
                let mut tags: Vec<String> = p
                    .strip_prefix(rp)
                    .ok()
                    .and_then(|r| r.parent())
                    .map(|r| r.components().map(|c| c.as_os_str().to_string_lossy().to_string()).collect())
                    .unwrap_or_default();
                if let Some(t) = user_tags.get(&path) {
                    for x in t {
                        if !tags.contains(x) {
                            tags.push(x.clone());
                        }
                    }
                }
                out.push(Asset { name: p.file_stem().unwrap_or_default().to_string_lossy().to_string(), path, kind: kind.into(), tags, size: std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0) });
                if out.len() >= limit {
                    return out;
                }
            }
        }
    }
    out
}

/// Filter by kind ("" = any) and a free-text query matched against name and tags (all words must match).
pub fn search<'a>(assets: &'a [Asset], kind: &str, query: &str) -> Vec<&'a Asset> {
    let words: Vec<String> = query.split_whitespace().map(|w| w.to_lowercase()).collect();
    assets
        .iter()
        .filter(|a| kind.is_empty() || a.kind == kind)
        .filter(|a| {
            let hay = format!("{} {}", a.name, a.tags.join(" ")).to_lowercase();
            words.iter().all(|w| hay.contains(w))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_tags_and_searches() {
        let d = tempfile::tempdir().unwrap();
        let r = d.path();
        std::fs::create_dir_all(r.join("BGM/明るい")).unwrap();
        std::fs::create_dir_all(r.join("効果音")).unwrap();
        std::fs::write(r.join("BGM/明るい/morning.mp3"), vec![0u8; 500_000]).unwrap();
        std::fs::write(r.join("効果音/pon.wav"), b"x").unwrap();
        std::fs::write(r.join("bg.png"), b"x").unwrap();
        std::fs::write(r.join("readme.txt"), b"x").unwrap();
        let mut ut = BTreeMap::new();
        ut.insert(r.join("bg.png").to_string_lossy().to_string(), vec!["教室".to_string()]);
        let a = scan(&[r.to_string_lossy().to_string()], &ut, 100);
        assert_eq!(a.len(), 3);
        let m = a.iter().find(|x| x.name == "morning").unwrap();
        assert_eq!(m.kind, "bgm");
        assert_eq!(m.tags, vec!["BGM", "明るい"]);
        assert_eq!(a.iter().find(|x| x.name == "pon").unwrap().kind, "se");
        assert_eq!(search(&a, "", "教室").len(), 1);
        assert_eq!(search(&a, "bgm", "明る").len(), 1);
        assert_eq!(search(&a, "image", "明る").len(), 0);
    }
}
