//! Parts-based portraits in the YMM4 / "kitsune" folder layout.
//!
//! ```text
//! キャラ/
//!   後/  体/  顔/  髪/  眉/  目/  口/  他/     (English names also work: back body face hair brow eye mouth other)
//! ```
//! Each folder holds PNGs of the same canvas size, drawn bottom→top in the order above.
//! A file `00.png` is a part, `00a.png`, `00b.png`… are its animation frames: for `目` the frames
//! lead to closed eyes (blink), for `口` they lead to a wide-open mouth (lip sync).
//! Variants per expression: `目/01.png` is used for the 2nd expression (happy), `02` angry, …

use crate::model::Expression;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const ORDER: [(&str, &[&str]); 8] = [
    ("back", &["後", "back", "後ろ"]),
    ("body", &["体", "body"]),
    ("face", &["顔", "face"]),
    ("hair", &["髪", "hair"]),
    ("brow", &["眉", "brow", "eyebrow"]),
    ("eye", &["目", "eye", "eyes"]),
    ("mouth", &["口", "mouth"]),
    ("other", &["他", "other", "etc"]),
];

/// One part folder: stem → frames (frame 0 = the part itself).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Part {
    pub kind: &'static str,
    pub variants: BTreeMap<String, Vec<PathBuf>>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PartsSet {
    pub parts: Vec<Part>,
}

fn split_stem(stem: &str) -> (String, usize) {
    let base = stem.trim_end_matches(|c: char| c.is_ascii_lowercase());
    if base.is_empty() || base.len() == stem.len() {
        return (stem.to_string(), 0);
    }
    let suffix = &stem[base.len()..];
    // a, b, c… → 1, 2, 3…  (multi-letter suffixes sort after)
    let idx = suffix.bytes().fold(0usize, |acc, b| acc * 26 + (b - b'a' + 1) as usize);
    (base.to_string(), idx)
}

pub fn load(dir: &str) -> PartsSet {
    let root = Path::new(dir);
    let mut set = PartsSet::default();
    let Ok(entries) = std::fs::read_dir(root) else { return set };
    let subdirs: Vec<PathBuf> = entries.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    for (kind, names) in ORDER {
        let Some(sub) = subdirs.iter().find(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()).is_some_and(|n| names.iter().any(|x| x.to_lowercase() == n))) else {
            continue;
        };
        let mut files: Vec<(String, usize, PathBuf)> = vec![];
        if let Ok(rd) = std::fs::read_dir(sub) {
            for e in rd.flatten() {
                let p = e.path();
                if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("png")) {
                    let stem = p.file_stem().unwrap_or_default().to_string_lossy().to_string();
                    let (b, i) = split_stem(&stem);
                    files.push((b, i, p));
                }
            }
        }
        if files.is_empty() {
            continue;
        }
        files.sort();
        let mut part = Part { kind, variants: BTreeMap::new() };
        for (b, _, p) in files {
            part.variants.entry(b).or_default().push(p);
        }
        set.parts.push(part);
    }
    set
}

impl PartsSet {
    pub fn is_empty(&self) -> bool {
        self.parts.is_empty()
    }

    /// Files to draw (bottom → top) for this pose.
    pub fn frame(&self, expr: Expression, blink: bool, open: f32) -> Vec<PathBuf> {
        let expr_idx = Expression::ALL.iter().position(|e| *e == expr).unwrap_or(0);
        let mut out = vec![];
        for part in &self.parts {
            let expressive = matches!(part.kind, "eye" | "mouth" | "brow");
            let pick = |stem: &str| part.variants.get(stem);
            let frames = (if expressive { pick(&format!("{expr_idx:02}")) } else { None })
                .or_else(|| pick("00"))
                .or_else(|| part.variants.values().next());
            let Some(frames) = frames else { continue };
            let n = frames.len();
            let i = match part.kind {
                "eye" if blink => n - 1,
                "mouth" if open > 0.05 && n > 1 => (1 + ((open.clamp(0.0, 1.0)) * (n - 1) as f32) as usize).min(n - 1),
                _ => 0,
            };
            out.push(frames[i].clone());
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(p: &Path) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        image::RgbaImage::from_pixel(8, 8, image::Rgba([255, 0, 0, 255])).save(p).unwrap();
    }

    #[test]
    fn stems_and_frames() {
        assert_eq!(split_stem("00"), ("00".into(), 0));
        assert_eq!(split_stem("00a"), ("00".into(), 1));
        assert_eq!(split_stem("01c"), ("01".into(), 3));
        assert_eq!(split_stem("smile"), ("smile".into(), 0));
    }

    #[test]
    fn loads_kitsune_layout() {
        let d = tempfile::tempdir().unwrap();
        let r = d.path();
        for f in ["体/00.png", "顔/00.png", "目/00.png", "目/00a.png", "目/00b.png", "目/01.png", "口/00.png", "口/00a.png", "口/00b.png", "口/00c.png"] {
            png(&r.join(f));
        }
        let set = load(&r.to_string_lossy());
        assert_eq!(set.parts.iter().map(|p| p.kind).collect::<Vec<_>>(), vec!["body", "face", "eye", "mouth"]);
        let name = |v: &[PathBuf], i: usize| v[i].file_name().unwrap().to_string_lossy().to_string();
        let idle = set.frame(Expression::Normal, false, 0.0);
        assert_eq!(name(&idle, 2), "00.png");
        let blink = set.frame(Expression::Normal, true, 0.0);
        assert_eq!(name(&blink, 2), "00b.png");
        let talk = set.frame(Expression::Normal, false, 1.0);
        assert_eq!(name(&talk, 3), "00c.png");
        let happy = set.frame(Expression::Happy, false, 0.0);
        assert_eq!(name(&happy, 2), "01.png");
        assert!(load("/nonexistent").is_empty());
    }
}
