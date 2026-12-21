//! Application state and JSON command dispatcher used by the FFI layer (and the CLI).

use crate::ai::{self, AiConfig, ChatMessage};
use crate::audio::{self, Clip};
use crate::export::{self, ExportOptions};
use crate::kana;
use crate::model::*;
use crate::playback::Player;
use crate::render::{FrameContext, Renderer};
use crate::script;
use crate::voice::{self, EngineConfig, Voiced};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};

#[path = "engine_ext.rs"]
mod ext;
pub use ext::guess_expression;
#[path = "engine_v3.rs"]
mod v3;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct RecentEntry {
    pub path: String,
    pub name: String,
    pub modified: u64,
    pub duration: f64,
    pub thumbnail: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct AppConfig {
    pub engines: EngineConfig,
    pub ai: AiConfig,
    pub user_dict: BTreeMap<String, String>,
    pub recent: Vec<RecentEntry>,
    pub theme: String,
    pub autosave_seconds: u32,
    pub default_encoder: String,
    /// Saved subtitle designs (name → style), reusable across projects.
    pub subtitle_templates: BTreeMap<String, SubtitleStyle>,
    /// Folders scanned by the asset library.
    pub library_dirs: Vec<String>,
    /// User tags per asset path.
    pub asset_tags: BTreeMap<String, Vec<String>>,
    /// Changed keyboard shortcuts (action → keys).
    pub shortcuts: BTreeMap<String, String>,
    /// The first-run guide was finished or skipped.
    pub guide_done: bool,
    /// Deleting closes the gap by default.
    pub ripple: bool,
    /// Lower the preview quality automatically when the computer can't keep up.
    pub auto_quality: bool,
    /// Version an update was started for (checked at the next start).
    pub pending_update: Option<String>,
}

impl Default for AppConfig {
    fn default() -> Self {
        AppConfig {
            engines: EngineConfig::default(),
            ai: AiConfig::default(),
            user_dict: BTreeMap::new(),
            recent: vec![],
            theme: "system".into(),
            autosave_seconds: 60,
            default_encoder: "auto".into(),
            subtitle_templates: BTreeMap::new(),
            library_dirs: vec![],
            asset_tags: BTreeMap::new(),
            shortcuts: BTreeMap::new(),
            guide_done: false,
            ripple: false,
            auto_quality: true,
            pending_update: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct ExportStatus {
    pub running: bool,
    pub done: u64,
    pub total: u64,
    pub error: Option<String>,
    pub finished_path: Option<String>,
}

struct Cached {
    key: String,
    voiced: Voiced,
}

pub struct Engine {
    pub project: Project,
    pub path: Option<String>,
    pub dirty: bool,
    /// (what was changed afterwards, project before the change)
    undo: Vec<(String, Project)>,
    redo: Vec<(String, Project)>,
    op: String,
    frames: Mutex<FrameCache>,
    voices: HashMap<String, Cached>,
    pub config: AppConfig,
    data_dir: PathBuf,
    pub renderer: Arc<Renderer>,
    export: Arc<Mutex<ExportStatus>>,
    cancel: Arc<AtomicBool>,
    player: Player,
    mix_cache: Option<(u64, Arc<(Vec<f32>, Vec<f32>)>)>,
    queue: Arc<Mutex<ext::Queue>>,
    update_status: Arc<Mutex<Value>>,
    update_check: Arc<Mutex<Option<Value>>>,
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Recently rendered preview frames, valid for one exact project state.
#[derive(Default)]
struct FrameCache {
    project: Option<Project>,
    frames: HashMap<(u64, u32, u32), Arc<Vec<u8>>>,
    bytes: usize,
}

impl FrameCache {
    const LIMIT: usize = if cfg!(target_os = "android") { 32 << 20 } else { 128 << 20 };
    fn clear(&mut self) {
        *self = FrameCache::default();
    }
}

fn voice_key(p: &Project, it: &Item, line: &Line) -> String {
    let ch = p.character(&line.character);
    format!(
        "{}|{:?}|{:?}|{:?}|{:?}|{}|{:?}|{:?}",
        line.text,
        line.reading,
        line.speed,
        line.pitch,
        ch.map(|c| (&c.voice.engine, &c.voice.voice, c.voice.speed, c.voice.pitch)),
        kana::to_reading(line.reading.as_deref().unwrap_or(&line.text)),
        ch.filter(|c| c.voice.emotion > 0.0).map(|c| (line.expression.name(), c.voice.emotion)),
        it.extra.tune
    )
}

pub fn template(name: &str) -> Project {
    let mut p = Project::new("新しいプロジェクト");
    match name {
        "short" => {
            p.name = "ショート動画".into();
            p.settings.width = 1080;
            p.settings.height = 1920;
            p.settings.subtitle.max_chars = 14;
            p.settings.subtitle.size = 0.04;
            for c in p.characters.iter_mut() {
                c.scale = 0.26;
            }
        }
        "game" => {
            p.name = "ゲーム実況".into();
            p.settings.background = Background::Color { color: Rgba(0, 177, 64, 255) };
            for c in p.characters.iter_mut() {
                c.scale = 0.3;
            }
        }
        "chat" => {
            p.name = "雑談".into();
            p.settings.background = Background::Gradient { top: Rgba(255, 200, 220, 255), bottom: Rgba(190, 150, 240, 255) };
        }
        "news" => {
            p.name = "ニュース".into();
            p.settings.background = Background::Gradient { top: Rgba(20, 60, 120, 255), bottom: Rgba(5, 15, 40, 255) };
            p.settings.subtitle = SubtitleStyle::preset("news");
        }
        "story" => {
            p.name = "考察動画".into();
            p.settings.background = Background::Gradient { top: Rgba(30, 24, 48, 255), bottom: Rgba(6, 6, 14, 255) };
            p.settings.speaker_focus = true;
            p.items.push(Item::new(layers::BGM, 0.0, 3.0, ItemKind::Bgm { path: "builtin:bgm/mystery".into(), volume: 0.3 }));
        }
        "ranking" => {
            const SCRIPT: &str = "@bgm \"builtin:bgm/pop\" volume=0.25\n\
                @scene \"オープニング\" transition=zoom\n@telop \"〇〇ランキング TOP3\" duration=4 motion=bounce\nreimu(happy): 今日は〇〇ランキングを発表するわ！\nmarisa: 楽しみだぜ！\n\
                @scene \"第3位\" transition=wipe\n@se \"builtin:se/drumroll\"\n@telop \"第3位\" duration=3\nreimu: 第3位は、〇〇！\nmarisa(surprised): ここで来たか！\n\
                @scene \"第2位\" transition=wipe\n@se \"builtin:se/drumroll\"\n@telop \"第2位\" duration=3\nreimu: 第2位は、〇〇！\nmarisa(smug): 予想どおりだぜ。\n\
                @scene \"第1位\" transition=circle\n@se \"builtin:se/tada\"\n@effect confetti duration=4\n@telop \"第1位\" duration=4 motion=glow\nreimu(happy): そして第1位は、〇〇！\nmarisa(happy): おめでとうだぜ！\n";
            let chars = p.characters.clone();
            let head: String = script::to_script(&p).lines().filter(|l| l.starts_with("@project") || l.starts_with("@character") || l.starts_with("@bg ")).map(|l| format!("{l}\n")).collect();
            if let Ok(mut q) = script::parse(&(head + SCRIPT)) {
                q.id = p.id.clone();
                q.settings = p.settings.clone();
                q.characters = chars;
                p = q;
            }
            p.name = "ランキング".into();
        }
        _ => {
            p.name = "解説動画".into();
        }
    }
    for c in p.characters.iter_mut() {
        c.voice.emotion = 0.6;
    }
    p
}

impl Engine {
    pub fn new(data_dir: PathBuf) -> Engine {
        let config: AppConfig = std::fs::read_to_string(data_dir.join("config.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        kana::set_user_dict(config.user_dict.clone());
        Engine {
            project: template("explainer"),
            path: None,
            dirty: false,
            undo: vec![],
            redo: vec![],
            op: String::new(),
            frames: Mutex::new(FrameCache::default()),
            voices: HashMap::new(),
            config,
            data_dir,
            renderer: Arc::new(Renderer::new()),
            export: Arc::new(Mutex::new(ExportStatus::default())),
            cancel: Arc::new(AtomicBool::new(false)),
            player: Player::new(),
            mix_cache: None,
            queue: Arc::new(Mutex::new(ext::Queue::default())),
            update_status: Arc::new(Mutex::new(json!({}))),
            update_check: Arc::new(Mutex::new(None)),
        }
    }

    fn locked_lanes(&self) -> Vec<u32> {
        self.project.tracks.iter().filter(|t| t.locked).map(|t| t.layer).collect()
    }

    fn save_config(&self) {
        let _ = std::fs::create_dir_all(&self.data_dir);
        let _ = std::fs::write(self.data_dir.join("config.json"), serde_json::to_string_pretty(&self.config).unwrap());
    }

    fn checkpoint(&mut self) {
        self.undo.push((self.op.clone(), self.project.clone()));
        if self.undo.len() > 500 {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.dirty = true;
        self.mix_cache = None;
    }

    /// Media files next to the project (for AI suggestions): up to 200 paths.
    pub fn asset_files(&self) -> Vec<String> {
        let Some(p) = &self.path else { return vec![] };
        let Some(dir) = std::path::Path::new(p).parent() else { return vec![] };
        let exts = ["png", "jpg", "jpeg", "webp", "gif", "mp3", "wav", "ogg", "m4a", "flac", "mp4", "mov", "mkv", "webm"];
        let mut out = vec![];
        let mut stack = vec![(dir.to_path_buf(), 0)];
        while let Some((d, depth)) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&d) else { continue };
            for e in rd.flatten() {
                let path = e.path();
                if path.is_dir() {
                    if depth < 3 {
                        stack.push((path, depth + 1));
                    }
                } else if path.extension().is_some_and(|x| exts.contains(&x.to_string_lossy().to_lowercase().as_str())) {
                    out.push(path.to_string_lossy().to_string());
                    if out.len() >= 200 {
                        return out;
                    }
                }
            }
        }
        out
    }

    pub fn voices(&self) -> HashMap<String, Voiced> {
        self.voices.iter().map(|(k, v)| (k.clone(), v.voiced.clone())).collect()
    }

    /// Synthesize every line whose voice is missing or stale, then re-time the project.
    pub fn synth_all(&mut self) -> Vec<String> {
        let mut warnings = vec![];
        let jobs: Vec<(String, String, Line)> = self
            .project
            .items
            .iter()
            .filter_map(|i| i.as_line().map(|l| (i.id.clone(), voice_key(&self.project, i, l), l.clone())))
            .filter(|(id, key, _)| self.voices.get(id).is_none_or(|c| &c.key != key))
            .collect();
        // reuse audio by content: items get new ids on script apply / paste, the voice is the same
        let by_key: HashMap<String, Voiced> = self.voices.values().map(|c| (c.key.clone(), c.voiced.clone())).collect();
        let (reused, jobs): (Vec<_>, Vec<_>) = jobs.into_iter().partition(|(_, key, _)| by_key.contains_key(key));
        for (id, key, _) in reused {
            let v = by_key[&key].clone();
            self.voices.insert(id, Cached { key, voiced: v });
        }
        if !jobs.is_empty() || self.voices.len() != self.project.lines().len() {
            self.frames.lock().unwrap_or_else(|e| e.into_inner()).clear();
        }
        let cfg = self.config.engines.clone();
        let proj = self.project.clone();
        use rayon::prelude::*;
        let results: Vec<(String, String, Result<Voiced, String>)> = jobs
            .into_par_iter()
            .map(|(id, key, line)| {
                let ch = proj.character(&line.character).cloned().unwrap_or_else(Character::preset_a);
                let tune = proj.item(&id).map(|i| i.extra.tune.clone()).unwrap_or_default();
                (id, key, voice::synth_line_tuned(&cfg, &ch, &line, &tune))
            })
            .collect();
        let mut fell_back = false;
        for (id, key, r) in results {
            match r {
                Ok(v) => {
                    if v.engine == VoiceEngineKind::Builtin {
                        let ch = self.project.item(&id).and_then(|i| i.as_line()).and_then(|l| self.project.character(&l.character));
                        if ch.is_some_and(|c| c.voice.engine != VoiceEngineKind::Builtin) {
                            fell_back = true;
                        }
                    }
                    self.voices.insert(id, Cached { key, voiced: v });
                }
                Err(e) => warnings.push(e),
            }
        }
        if fell_back {
            warnings.push("棒読みちゃん/VOICEVOX に接続できなかったため、一部のセリフは内蔵音声で仮合成しました。".into());
        }
        let ids: std::collections::HashSet<String> = self.project.items.iter().map(|i| i.id.clone()).collect();
        self.voices.retain(|k, _| ids.contains(k));
        let durations: HashMap<String, f64> = self.voices.iter().map(|(k, v)| (k.clone(), v.voiced.clip.duration())).collect();
        let before = self.project.clone();
        script::relayout(&mut self.project, &durations);
        if before != self.project {
            self.mix_cache = None;
        }
        warnings
    }

    fn mix(&mut self) -> Arc<(Vec<f32>, Vec<f32>)> {
        let key = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            serde_json::to_string(&self.project).unwrap().hash(&mut h);
            let mut ids: Vec<&String> = self.voices.keys().collect();
            ids.sort();
            for i in ids {
                i.hash(&mut h);
                self.voices[i].key.hash(&mut h);
            }
            h.finish()
        };
        if let Some((k, m)) = &self.mix_cache {
            if *k == key {
                return m.clone();
            }
        }
        let clips: HashMap<String, Clip> = self.voices.iter().map(|(k, v)| (k.clone(), v.voiced.clip.clone())).collect();
        let ext = export::load_external_audio(&self.project);
        let m = Arc::new(audio::mix_project(&self.project, &clips, &ext, true));
        self.mix_cache = Some((key, m.clone()));
        m
    }

    pub fn render_rgba(&self, t: f64, w: u32, h: u32) -> Vec<u8> {
        // video frames decode in the background and may not be ready yet: never keep those
        let cacheable = !self.project.items.iter().any(|i| matches!(i.kind, ItemKind::Video { .. }) && i.start <= t && i.end() + 0.1 >= t);
        let key = (t.to_bits(), w, h);
        {
            let mut c = self.frames.lock().unwrap_or_else(|e| e.into_inner());
            if c.project.as_ref() != Some(&self.project) {
                c.clear();
                c.project = Some(self.project.clone());
            }
            if let Some(f) = c.frames.get(&key).filter(|_| cacheable) {
                return (**f).clone();
            }
        }
        // only the voices heard around `t` are needed (copying all of them was the slowest part)
        let voices: HashMap<String, Voiced> = self
            .project
            .items
            .iter()
            .filter(|i| i.as_line().is_some() && i.start <= t + 0.5 && i.end() >= t - 3.0)
            .filter_map(|i| self.voices.get(&i.id).map(|v| (i.id.clone(), v.voiced.clone())))
            .collect();
        let pm = self.renderer.render(&FrameContext { project: &self.project, voices: &voices }, t, w, h);
        let out = crate::render::to_rgba(&pm);
        if cacheable {
            let mut c = self.frames.lock().unwrap_or_else(|e| e.into_inner());
            if c.bytes + out.len() > FrameCache::LIMIT {
                c.frames.clear();
                c.bytes = 0;
            }
            c.bytes += out.len();
            c.frames.insert(key, Arc::new(out.clone()));
        }
        out
    }

    fn add_recent(&mut self, path: &str) {
        let entry = RecentEntry { path: path.into(), name: self.project.name.clone(), modified: now(), duration: self.project.duration(), thumbnail: None };
        self.config.recent.retain(|r| r.path != path);
        self.config.recent.insert(0, entry);
        self.config.recent.truncate(30);
        // thumbnail
        let thumb_dir = self.data_dir.join("thumbs");
        let _ = std::fs::create_dir_all(&thumb_dir);
        let t = self.project.lines().first().map(|i| i.start + 0.3).unwrap_or(0.0);
        let rgba = self.render_rgba(t, 384, (384 * self.project.settings.height / self.project.settings.width.max(1)).max(2));
        let h = rgba.len() as u32 / 4 / 384;
        if let Some(img) = image::RgbaImage::from_raw(384, h, rgba) {
            let tp = thumb_dir.join(format!("{}.png", self.project.id));
            if img.save(&tp).is_ok() {
                self.config.recent[0].thumbnail = Some(tp.to_string_lossy().into());
            }
        }
        self.save_config();
    }

    pub fn save(&mut self, path: &str) -> Result<(), String> {
        let p = std::path::Path::new(path);
        let mut out = self.project.clone();
        if let Some(base) = p.parent() {
            crate::files::to_relative(&mut out, base);
        }
        let json = serde_json::to_vec_pretty(&out).map_err(|e| e.to_string())?;
        let backups = self.data_dir.join("backups").join(&self.project.id);
        crate::files::atomic_write(p, &json, Some(&backups), 10)?;
        // saved: the crash-recovery copy is no longer needed
        let _ = std::fs::remove_file(self.data_dir.join("autosave").join(format!("{}.ykproj", self.project.id)));
        self.path = Some(path.into());
        self.dirty = false;
        self.add_recent(path);
        Ok(())
    }

    pub fn open(&mut self, path: &str) -> Result<(), String> {
        let fp = std::path::Path::new(path);
        let bytes = std::fs::read(fp).map_err(|e| crate::files::friendly(fp, &e))?;
        let s = String::from_utf8_lossy(bytes.strip_prefix(b"\xEF\xBB\xBF".as_slice()).unwrap_or(&bytes)).to_string();
        let lower = path.to_lowercase();
        let mut p: Project = if lower.ends_with(".ykscript") || lower.ends_with(".yks") {
            script::parse(&s).map_err(|e| e.iter().map(|e| e.to_string()).collect::<Vec<_>>().join("\n"))?
        } else {
            serde_json::from_str(&s).map_err(|e| format!("プロジェクトファイルを読めません（壊れている可能性があります。設定のバックアップから復元できます）: {e}"))?
        };
        if p.format_version > PROJECT_FORMAT_VERSION {
            return Err("このプロジェクトは新しいバージョンの Yukkuri Studio で保存されています。アプリをアップデートしてから開いてください".into());
        }
        if p.format_version < PROJECT_FORMAT_VERSION {
            // keep the file exactly as the older version wrote it
            if lower.ends_with(".ykproj") {
                let d = self.data_dir.join("backups").join(&p.id);
                let copy = d.join(format!("v{}形式-元のまま.ykproj", p.format_version));
                if !copy.exists() {
                    let _ = std::fs::create_dir_all(&d);
                    let _ = std::fs::write(&copy, &bytes);
                }
            }
            p.format_version = PROJECT_FORMAT_VERSION;
        }
        p.items.iter_mut().for_each(Item::sanitize);
        if let Some(base) = fp.parent() {
            crate::files::to_absolute(&mut p, base);
        }
        self.frames.lock().unwrap_or_else(|e| e.into_inner()).clear();
        self.project = p;
        self.path = if lower.ends_with(".ykproj") { Some(path.into()) } else { None };
        self.undo.clear();
        self.redo.clear();
        self.voices.clear();
        self.dirty = false;
        self.mix_cache = None;
        if self.path.is_some() {
            self.add_recent(path);
        }
        Ok(())
    }

    fn autosave(&self) {
        let d = self.data_dir.join("autosave");
        let _ = std::fs::create_dir_all(&d);
        let _ = std::fs::write(d.join(format!("{}.ykproj", self.project.id)), serde_json::to_vec(&self.project).unwrap_or_default());
    }

    fn state(&self) -> Value {
        json!({
            "project": self.project,
            "path": self.path,
            "dirty": self.dirty,
            "undo_label": self.undo.last().map(|u| u.0.clone()),
            "redo_label": self.redo.last().map(|u| u.0.clone()),
            "can_undo": !self.undo.is_empty(),
            "can_redo": !self.redo.is_empty(),
            "duration": self.project.duration(),
            "voiced": self.voices.keys().collect::<Vec<_>>(),
        })
    }

    /// Dispatch one JSON command. Afterwards every element is kept inside the video's time range.
    pub fn handle(&mut self, cmd: &Value) -> Result<Value, String> {
        let name = cmd["cmd"].as_str().unwrap_or_default();
        self.op = v3::label(name, cmd);
        let filtered = self.guard_locked(name, cmd)?;
        let mut r = self.handle_inner(filtered.as_ref().unwrap_or(cmd));
        let before = self.project.clone();
        self.project.clamp_to_bounds();
        if before != self.project {
            let fixed = before.items.iter().zip(self.project.items.iter()).filter(|(a, b)| a != b).count();
            if let Ok(v) = &mut r {
                if v.get("project").is_some() {
                    let mut st = self.state();
                    for (k, val) in v.as_object().cloned().unwrap_or_default() {
                        if st.get(&k).is_none() {
                            st[k] = val;
                        }
                    }
                    st["bounds_fixed"] = json!(fixed);
                    *v = st;
                }
            }
        }
        r
    }

    fn handle_inner(&mut self, cmd: &Value) -> Result<Value, String> {
        let c = cmd["cmd"].as_str().ok_or("cmd がありません")?;
        let s = |k: &str| cmd[k].as_str().map(String::from);
        match c {
            "version" => Ok(json!({"gpu": crate::gpu::info(), "version": env!("CARGO_PKG_VERSION"), "dictionary": kana::has_dictionary(), "font": self.renderer.fonts.main.is_some(), "ffmpeg": export::find_ffmpeg().map(|p| p.to_string_lossy().to_string()), "playback": self.player.available()})),
            "get_config" => Ok(serde_json::to_value(&self.config).unwrap()),
            "set_config" => {
                let mut cfg: AppConfig = serde_json::from_value(cmd["config"].clone()).map_err(|e| e.to_string())?;
                cfg.recent = self.config.recent.clone();
                cfg.pending_update = self.config.pending_update.clone();
                if cfg.user_dict != self.config.user_dict {
                    kana::set_user_dict(cfg.user_dict.clone());
                    self.voices.clear();
                }
                if cfg.engines != self.config.engines {
                    self.voices.clear();
                }
                self.config = cfg;
                self.save_config();
                Ok(json!({}))
            }
            "recent" => {
                self.config.recent.retain(|r| std::path::Path::new(&r.path).exists());
                Ok(json!({"recent": self.config.recent}))
            }
            "remove_recent" => {
                let p = s("path").unwrap_or_default();
                self.config.recent.retain(|r| r.path != p);
                self.save_config();
                Ok(json!({}))
            }
            "new_project" => {
                self.project = self.from_template(&s("template").unwrap_or_default())?;
                if let Some(n) = s("name") {
                    if !n.trim().is_empty() {
                        self.project.name = n;
                    }
                }
                self.path = None;
                self.undo.clear();
                self.redo.clear();
                self.voices.clear();
                self.dirty = false;
                self.mix_cache = None;
                Ok(self.state())
            }
            "open" => {
                self.open(&s("path").ok_or("path が必要です")?)?;
                Ok(self.state())
            }
            "save" => {
                let path = s("path").or(self.path.clone()).ok_or("保存先が指定されていません")?;
                self.save(&path)?;
                Ok(self.state())
            }
            "autosave" => {
                self.autosave();
                Ok(json!({}))
            }
            "state" | "get_project" => Ok(self.state()),
            "set_project" => {
                let mut p: Project = serde_json::from_value(cmd["project"].clone()).map_err(|e| e.to_string())?;
                p.items.iter_mut().for_each(Item::sanitize);
                self.checkpoint();
                self.project = p;
                Ok(self.state())
            }
            "add_line" => {
                let text = s("text").ok_or("text が必要です")?;
                if text.trim().is_empty() {
                    return Err("セリフが空です".into());
                }
                let ch_id = s("character").unwrap_or_else(|| self.project.characters.first().map(|c| c.id.clone()).unwrap_or_default());
                let ch = self.project.character(&ch_id).cloned().ok_or("キャラクターが見つかりません")?;
                let expression = s("expression").and_then(|e| Expression::parse(&e)).unwrap_or_default();
                let line = Line { character: ch.id.clone(), text: text.clone(), reading: None, expression, speed: cmd["speed"].as_u64().map(|v| v as u32), pitch: cmd["pitch"].as_u64().map(|v| v as u32), volume: None, emphasis: vec![] };
                let dur = script::estimate_line_duration(&text, line.speed.unwrap_or(ch.voice.speed));
                self.checkpoint();
                // insert after the given item, or at the end
                let start = match s("after").and_then(|id| self.project.item(&id).map(|i| i.end())) {
                    Some(t) => t + self.project.settings.line_gap,
                    None => {
                        let e = self.project.lines_end();
                        if e > 0.0 {
                            e + self.project.settings.line_gap
                        } else {
                            0.0
                        }
                    }
                };
                // shift later lines to make room
                let shift = dur + self.project.settings.line_gap;
                let after_end = s("after").is_some();
                if after_end {
                    let locked = self.locked_lanes();
                    for it in self.project.items.iter_mut() {
                        if it.start >= start - 1e-6 && !locked.contains(&it.layer) {
                            it.start += shift;
                        }
                    }
                }
                let it = Item::new(layers::LINE, start, dur, ItemKind::Line(line));
                let id = it.id.clone();
                self.project.items.push(it);
                self.project.sort_items();
                let warnings = if cmd["synth"].as_bool().unwrap_or(true) { self.synth_all() } else { vec![] };
                let mut st = self.state();
                st["added"] = json!(id);
                st["warnings"] = json!(warnings);
                Ok(st)
            }
            "add_item" => {
                let mut it: Item = serde_json::from_value(cmd["item"].clone()).map_err(|e| e.to_string())?;
                it.sanitize();
                if it.id.is_empty() {
                    it.id = uuid::Uuid::new_v4().to_string();
                }
                self.checkpoint();
                self.project.items.push(it);
                self.project.sort_items();
                self.project.fit_spanning_items();
                Ok(self.state())
            }
            "update_item" => {
                let mut it: Item = serde_json::from_value(cmd["item"].clone()).map_err(|e| e.to_string())?;
                it.sanitize();
                if self.project.item(&it.id).is_none() {
                    return Err("アイテムが見つかりません".into());
                }
                self.checkpoint();
                let slot = self.project.item_mut(&it.id).ok_or("アイテムが見つかりません")?;
                *slot = it;
                self.project.sort_items();
                let warnings = if cmd["synth"].as_bool().unwrap_or(false) { self.synth_all() } else { vec![] };
                let mut st = self.state();
                st["warnings"] = json!(warnings);
                Ok(st)
            }
            "move_item" => {
                let id = s("id").ok_or("id が必要です")?;
                self.checkpoint();
                let old = self.project.item(&id).cloned();
                let it = self.project.item_mut(&id).ok_or("アイテムが見つかりません")?;
                if let Some(t) = cmd["start"].as_f64() {
                    it.start = t;
                }
                if let Some(d) = cmd["duration"].as_f64() {
                    it.duration = d;
                }
                if let Some(l) = cmd["layer"].as_u64() {
                    it.layer = l as u32;
                }
                it.sanitize();
                // the rest of the group follows a pure move
                if let Some(o) = old.filter(|o| o.extra.group.is_some() && cmd["duration"].is_null()) {
                    let list = self.project.with_groups(std::slice::from_ref(&id));
                    let mut d = self.project.item(&id).map_or(0.0, |i| i.start) - o.start;
                    let free: Vec<bool> = self.project.items.iter().map(|i| i.id != id && list.contains(&i.id) && !self.project.locked(i.layer)).collect();
                    let first = self.project.items.iter().zip(&free).filter(|(_, f)| **f).map(|(i, _)| i.start).fold(o.start, f64::min);
                    d = d.max(-first);
                    for (i, f) in self.project.items.iter_mut().zip(free) {
                        if f {
                            i.start += d;
                        } else if i.id == id {
                            i.start = o.start + d;
                        }
                    }
                }
                self.project.sort_items();
                Ok(self.state())
            }
            "delete_items" => {
                let ids: Vec<String> = serde_json::from_value(cmd["ids"].clone()).map_err(|e| e.to_string())?;
                self.checkpoint();
                let ripple = cmd["ripple"].as_bool().unwrap_or(true);
                for id in &ids {
                    if let Some(pos) = self.project.items.iter().position(|i| &i.id == id) {
                        let it = self.project.items.remove(pos);
                        if ripple && it.as_line().is_some() {
                            let shift = it.duration + self.project.settings.line_gap;
                            let locked = self.locked_lanes();
                            for o in self.project.items.iter_mut() {
                                if o.start >= it.end() - 1e-6 && !locked.contains(&o.layer) {
                                    o.start = (o.start - shift).max(0.0);
                                }
                            }
                        }
                    }
                    self.voices.remove(id);
                }
                self.project.fit_spanning_items();
                Ok(self.state())
            }
            "split_line" => {
                // split a line into two at a character index
                let id = s("id").ok_or("id が必要です")?;
                let at = cmd["at"].as_u64().unwrap_or(0) as usize;
                let it = self.project.item(&id).cloned().ok_or("アイテムが見つかりません")?;
                let ItemKind::Line(l) = &it.kind else { return Err("セリフではありません".into()) };
                let chars: Vec<char> = l.text.chars().collect();
                if at == 0 || at >= chars.len() {
                    return Err("分割位置が不正です".into());
                }
                self.checkpoint();
                let mut a = it.clone();
                let mut b = Item::new(it.layer, it.end(), it.duration / 2.0, it.kind.clone());
                if let ItemKind::Line(la) = &mut a.kind {
                    la.text = chars[..at].iter().collect();
                }
                if let ItemKind::Line(lb) = &mut b.kind {
                    lb.text = chars[at..].iter().collect();
                }
                *self.project.item_mut(&id).unwrap() = a;
                self.project.items.push(b);
                self.synth_all();
                Ok(self.state())
            }
            "replace_text" => {
                let from = s("from").ok_or("from が必要です")?;
                let to = s("to").unwrap_or_default();
                if from.is_empty() {
                    return Err("検索語が空です".into());
                }
                self.checkpoint();
                let mut n = 0;
                for it in self.project.items.iter_mut() {
                    if let ItemKind::Line(l) = &mut it.kind {
                        if l.text.contains(&from) {
                            n += l.text.matches(&from).count();
                            l.text = l.text.replace(&from, &to);
                        }
                    }
                }
                self.synth_all();
                let mut st = self.state();
                st["replaced"] = json!(n);
                Ok(st)
            }
            "update_settings" => {
                let st: VideoSettings = serde_json::from_value(cmd["settings"].clone()).map_err(|e| e.to_string())?;
                self.checkpoint();
                self.project.settings = st;
                if let Some(n) = s("name") {
                    self.project.name = n;
                }
                Ok(self.state())
            }
            "update_character" => {
                let ch: Character = serde_json::from_value(cmd["character"].clone()).map_err(|e| e.to_string())?;
                self.checkpoint();
                match self.project.characters.iter_mut().find(|c| c.id == ch.id) {
                    Some(c) => *c = ch,
                    None => self.project.characters.push(ch),
                }
                let w = self.synth_all();
                let mut st = self.state();
                st["warnings"] = json!(w);
                Ok(st)
            }
            "delete_character" => {
                let id = s("id").ok_or("id が必要です")?;
                if self.project.items.iter().any(|i| i.as_line().is_some_and(|l| l.character == id)) {
                    return Err("このキャラクターのセリフが残っています".into());
                }
                self.checkpoint();
                self.project.characters.retain(|c| c.id != id);
                // its show/hide markers would point at nothing
                self.project.items.retain(|i| !matches!(&i.kind, ItemKind::Visibility { character, .. } if *character == id));
                Ok(self.state())
            }
            "undo" => {
                if let Some((l, p)) = self.undo.pop() {
                    self.redo.push((l, std::mem::replace(&mut self.project, p)));
                    self.dirty = true;
                    self.mix_cache = None;
                }
                Ok(self.state())
            }
            "redo" => {
                if let Some((l, p)) = self.redo.pop() {
                    self.undo.push((l, std::mem::replace(&mut self.project, p)));
                    self.dirty = true;
                    self.mix_cache = None;
                }
                Ok(self.state())
            }
            "synth_all" => {
                let w = self.synth_all();
                let mut st = self.state();
                st["warnings"] = json!(w);
                Ok(st)
            }
            "reading" => Ok(json!({"reading": kana::to_reading(&s("text").unwrap_or_default())})),
            "preview_voice" => {
                // synthesize & play a single line without touching the project
                // an unsaved character (dialog) can be passed whole
                let ch = match cmd.get("character_def").filter(|v| !v.is_null()) {
                    Some(v) => serde_json::from_value::<Character>(v.clone()).map_err(|e| e.to_string())?,
                    None => {
                        let ch_id = s("character").unwrap_or_default();
                        self.project.character(&ch_id).cloned().unwrap_or_else(Character::preset_a)
                    }
                };
                let line = Line { character: ch.id.clone(), text: s("text").unwrap_or_default(), reading: None, expression: Expression::Normal, speed: None, pitch: None, volume: None, emphasis: vec![] };
                let v = voice::synth_line(&self.config.engines, &ch, &line)?;
                // play at the mixer rate (engines return 22–24 kHz clips)
                let samples = v.clip.resample(audio::MIX_RATE).samples;
                self.player.play(Arc::new((samples.clone(), samples)), audio::MIX_RATE, 0.0)?;
                Ok(json!({"duration": v.clip.duration(), "engine": v.engine}))
            }
            "play" => {
                self.synth_all();
                let m = self.mix();
                self.player.play(m, audio::MIX_RATE, cmd["from"].as_f64().unwrap_or(0.0))?;
                Ok(json!({}))
            }
            "stop" => {
                self.player.stop();
                Ok(json!({}))
            }
            "playback" => Ok(json!({"playing": self.player.playing(), "t": self.player.position()})),
            "encoders" => {
                let mut list = vec!["auto".to_string()];
                list.extend(export::available_encoders());
                Ok(json!({"encoders": list, "ffmpeg": export::find_ffmpeg().is_some(), "auto": export::resolve_encoder("auto"), "gpu": crate::gpu::info()}))
            }
            "rec_start" => {
                let opt: crate::recorder::RecordOptions = serde_json::from_value(cmd["options"].clone()).unwrap_or_default();
                crate::recorder::enable_hotkeys();
                crate::recorder::start(&opt)?;
                Ok(serde_json::to_value(crate::recorder::status()).unwrap())
            }
            "rec_stop" => {
                let f = crate::recorder::stop()?;
                Ok(json!({"file": f}))
            }
            "rec_replay" => Ok(json!({"file": crate::recorder::save_replay()?})),
            "rec_status" => Ok(serde_json::to_value(crate::recorder::status()).unwrap()),
            "rec_hotkeys" => {
                crate::recorder::enable_hotkeys();
                Ok(json!({}))
            }
            "add_video" => {
                // place a video file (e.g. a fresh recording) at time t on the video layer
                let path = s("path").ok_or("path が必要です")?;
                let t = cmd["start"].as_f64().unwrap_or(0.0);
                let dur = crate::video::probe_duration(&path).unwrap_or(5.0).max(0.1);
                self.checkpoint();
                let mut it = Item::new(layers::VIDEO, t, dur, ItemKind::Video { path, x: 0.5, y: 0.42, scale: 0.6, trim: 0.0, speed: 1.0, volume: 1.0 });
                it.anim_in = Anim::Fade;
                it.anim_out = Anim::Fade;
                self.project.items.push(it);
                self.project.sort_items();
                Ok(self.state())
            }
            "gpu_info" => Ok(serde_json::to_value(crate::gpu::info()).unwrap()),
            "set_gpu" => {
                crate::gpu::set_enabled(cmd["enabled"].as_bool().unwrap_or(true));
                Ok(serde_json::to_value(crate::gpu::info()).unwrap())
            }
            "export_start" => {
                let opt: ExportOptions = serde_json::from_value(cmd["options"].clone()).map_err(|e| e.to_string())?;
                if self.export.lock().unwrap().running {
                    return Err("書き出し中です".into());
                }
                let w = self.synth_all();
                let project = self.project.clone();
                let voices = self.voices();
                let renderer = self.renderer.clone();
                let status = self.export.clone();
                let cancel = self.cancel.clone();
                cancel.store(false, Ordering::Relaxed);
                *status.lock().unwrap() = ExportStatus { running: true, ..Default::default() };
                std::thread::spawn(move || {
                    let st2 = status.clone();
                    let r = export::export(&project, &voices, &renderer, &opt, &cancel, &move |d, t| {
                        let mut s = st2.lock().unwrap();
                        s.done = d;
                        s.total = t;
                    });
                    let mut s = status.lock().unwrap();
                    s.running = false;
                    match r {
                        Ok(()) => s.finished_path = Some(opt.path.clone()),
                        Err(e) => s.error = Some(e),
                    }
                });
                Ok(json!({"warnings": w}))
            }
            "export_status" => Ok(serde_json::to_value(&*self.export.lock().unwrap()).unwrap()),
            "export_cancel" => {
                self.cancel.store(true, Ordering::Relaxed);
                Ok(json!({}))
            }
            "export_srt" => {
                let path = s("path").ok_or("path が必要です")?;
                std::fs::write(&path, export::srt(&self.project)).map_err(|e| e.to_string())?;
                Ok(json!({}))
            }
            "chapters" => Ok(json!({"text": export::youtube_chapters(&self.project)})),
            "script_get" => {
                let (text, map) = script::to_script_map(&self.project);
                Ok(json!({"script": text, "lines": map}))
            }
            "script_check" => match script::parse(&s("script").unwrap_or_default()) {
                Ok(p) => Ok(json!({"valid": true, "lines": p.lines().len(), "duration": p.duration()})),
                Err(e) => Ok(json!({"valid": false, "errors": e.iter().map(|e| json!({"line": e.line, "message": e.message})).collect::<Vec<_>>()})),
            },
            "script_apply" => {
                let src = s("script").unwrap_or_default();
                let mut p = script::parse(&src).map_err(|e| e.iter().map(|e| e.to_string()).collect::<Vec<_>>().join("\n"))?;
                p.id = self.project.id.clone();
                // YKScript can't express every setting: keep what the script doesn't mention
                let mentions = |k: &str| src.lines().any(|l| l.trim_start().starts_with("@project") && l.contains(&format!("{k}=")));
                let old = &self.project.settings;
                if !mentions("subtitle") {
                    let karaoke = if mentions("karaoke") { p.settings.subtitle.karaoke } else { old.subtitle.karaoke };
                    let ruby = if mentions("ruby") { p.settings.subtitle.ruby } else { old.subtitle.ruby };
                    let font = if mentions("font") { p.settings.subtitle.font.clone() } else { old.subtitle.font.clone() };
                    let names = if mentions("names") { p.settings.subtitle.show_name } else { old.subtitle.show_name };
                    p.settings.subtitle = SubtitleStyle { karaoke, ruby, font, show_name: names, ..old.subtitle.clone() };
                }
                if !mentions("lufs") {
                    p.settings.target_lufs = old.target_lufs;
                }
                if !mentions("ducking") {
                    p.settings.ducking = old.ducking;
                }
                if !mentions("gap") {
                    p.settings.line_gap = old.line_gap;
                }
                // the AI conversation belongs to the project, not to the script
                p.ai_history = self.project.ai_history.clone();
                script::keep_extras(&self.project, &mut p);
                p.thumbnail = self.project.thumbnail.clone();
                // keep the user's character assets when ids match
                for c in p.characters.iter_mut() {
                    if let Some(old) = self.project.character(&c.id) {
                        if !src.contains("emotion=") {
                            c.voice.emotion = old.voice.emotion;
                        }
                        if matches!(old.appearance, Appearance::Images { .. }) && matches!(c.appearance, Appearance::Builtin { .. }) {
                            c.appearance = old.appearance.clone();
                        }
                    }
                }
                self.checkpoint();
                self.project = p;
                let w = self.synth_all();
                let mut st = self.state();
                st["warnings"] = json!(w);
                Ok(st)
            }
            "ai_chat" => {
                let history: Vec<ChatMessage> = serde_json::from_value(cmd["history"].clone()).unwrap_or_default();
                let msg = s("message").ok_or("message が必要です")?;
                let current = script::to_script(&self.project);
                let mut opt: ai::AiOptions = serde_json::from_value(cmd["options"].clone()).unwrap_or_default();
                if opt.assets.is_empty() {
                    opt.assets = self.asset_files();
                }
                let r = ai::co_create_ex(&self.config.ai, &history, &current, &msg, &opt, &ai::call_claude)?;
                Ok(serde_json::to_value(r).unwrap())
            }
            "bouyomi_status" => match voice::bouyomi::Bouyomi::new(&self.config.engines.bouyomi_addr).ping() {
                Ok(v) => {
                    let current = v["version"].as_str().unwrap_or("").to_string();
                    Ok(json!({"connected": true, "info": v, "plugin_version": current, "bundled_version": BOUYOMI_PLUGIN_VERSION, "outdated": !current.is_empty() && current != BOUYOMI_PLUGIN_VERSION && current != "mock"}))
                }
                Err(e) => Ok(json!({"connected": false, "error": e})),
            },
            "voicevox_speakers" => voice::voicevox::Voicevox::new(&self.config.engines.voicevox_url).speakers().map(|v| json!({"speakers": v})),
            "install_bouyomi_plugin" => {
                let dir = s("dir").ok_or("dir が必要です")?;
                let addr = self.config.engines.bouyomi_addr.clone();
                let r = install_bouyomi_plugin(std::path::Path::new(&dir), &addr, &self.data_dir)?;
                self.config.engines.bouyomi_dir = dir.clone();
                self.save_config();
                Ok(r)
            }
            "missing_files" => Ok(json!({"missing": crate::files::missing(&self.project)})),
            "relink" => {
                let from = s("from").ok_or("from が必要です")?;
                let to = s("to").ok_or("to が必要です")?;
                self.checkpoint();
                let n = crate::files::relink(&mut self.project, &from, &to);
                self.renderer.clear_cache();
                let mut st = self.state();
                st["relinked"] = json!(n);
                Ok(st)
            }
            "auto_relink" => {
                let mut dirs = vec![];
                if let Some(p) = &self.path {
                    if let Some(d) = std::path::Path::new(p).parent() {
                        dirs.push(d.to_path_buf());
                        if let Some(dd) = d.parent() {
                            dirs.push(dd.to_path_buf());
                        }
                    }
                }
                if let Some(extra) = s("dir") {
                    dirs.insert(0, extra.into());
                }
                self.checkpoint();
                let fixes = crate::files::auto_relink(&mut self.project, &dirs);
                self.renderer.clear_cache();
                let mut st = self.state();
                st["fixed"] = json!(fixes.len());
                st["missing"] = json!(crate::files::missing(&self.project));
                Ok(st)
            }
            "backups" => {
                let dir = self.data_dir.join("backups").join(&self.project.id);
                let mut v: Vec<String> = std::fs::read_dir(&dir).map(|rd| rd.flatten().map(|e| e.path().to_string_lossy().to_string()).collect()).unwrap_or_default();
                v.sort();
                v.reverse();
                Ok(json!({"backups": v}))
            }
            "bouyomi_autostart" => {
                let e = &self.config.engines;
                let ok = if e.bouyomi_autostart { crate::voice::bouyomi_setup::ensure_started(&e.bouyomi_dir, &e.bouyomi_addr) } else { false };
                Ok(json!({"connected": ok}))
            }
            "bouyomi_voices" => Ok(json!({"voices": voice::bouyomi::VOICES.iter().map(|(id, n)| json!({"id": id, "name": n})).collect::<Vec<_>>()})),
            _ => self.handle_ext(c, cmd),
        }
    }
}

/// Bundled plugin version (must match `BridgeServer.Version` in plugins/bouyomi/BridgeCore.cs).
pub const BOUYOMI_PLUGIN_VERSION: &str = "1.0.2";

/// Install the BouyomiChan plugin into `dir`, removing every older copy first.
/// Old copies that BouyomiChan currently has loaded (locked) are renamed to `*.old` and deleted on
/// the next install; Windows lets a loaded DLL be renamed but not deleted.
pub fn install_bouyomi_plugin(dir: &std::path::Path, addr: &str, data_dir: &std::path::Path) -> Result<Value, String> {
    use crate::voice::bouyomi_setup as setup;
    if !dir.is_dir() {
        return Err(format!("フォルダが見つかりません: {}", dir.display()));
    }
    if setup::find_exe(dir).is_none() {
        return Err(format!("このフォルダに BouyomiChan.exe がありません: {}", dir.display()));
    }
    // 1) build against the user's own Bouyomichan.exe (exact interface match); fall back to the bundled DLL
    let res = crate::resource_dirs();
    let src_dir = res.iter().map(|d| d.join("bouyomi").join("src")).find(|p| p.join("BridgeCore.cs").exists());
    let bundled = res.iter().map(|d| d.join("bouyomi").join("Plugin_YukkuriStudio.dll")).find(|p| p.exists());
    let mut compile_error = None;
    let built = match &src_dir {
        Some(sd) => match setup::compile_plugin(dir, sd, &data_dir.join("plugin-build")) {
            Ok(p) => Some(p),
            Err(e) => {
                compile_error = Some(e);
                None
            }
        },
        None => None,
    };
    let src = built.clone().or(bundled).ok_or_else(|| compile_error.clone().unwrap_or("プラグインが同梱されていません".into()))?;
    // 2) BouyomiChan locks loaded plugins: close it while replacing
    let was_running = setup::stop();
    // 3) remove old versions and copy the new one
    let mut r = install_plugin_from(&src, dir)?;
    // 4) start BouyomiChan and wait for the plugin to answer
    setup::start(dir)?;
    let active = setup::wait_for_plugin(addr, std::time::Duration::from_secs(25));
    r["compiled_locally"] = json!(built.is_some());
    r["compile_error"] = json!(compile_error);
    r["was_running"] = json!(was_running);
    r["started"] = json!(true);
    r["plugin_active"] = json!(active);
    Ok(r)
}

fn install_plugin_from(src: &std::path::Path, dir: &std::path::Path) -> Result<Value, String> {
    let mut removed = vec![];
    let mut renamed = vec![];
    // BouyomiChan loads plugins from its own folder; also sweep one level of sub-folders
    // (users sometimes put plugins in "Plugin" or similar).
    let mut dirs = vec![dir.to_path_buf()];
    if let Ok(rd) = std::fs::read_dir(dir) {
        dirs.extend(rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()));
    }
    for d in &dirs {
        let Ok(rd) = std::fs::read_dir(d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            let name = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
            if !name.starts_with("plugin_yukkuristudio") {
                continue;
            }
            match std::fs::remove_file(&p) {
                Ok(()) => removed.push(p.to_string_lossy().to_string()),
                Err(_) if name.ends_with(".dll") => {
                    // locked by a running BouyomiChan: move it out of the way
                    let old = p.with_file_name(format!("{}.{}.old", name, now()));
                    if std::fs::rename(&p, &old).is_ok() {
                        renamed.push(old.to_string_lossy().to_string());
                    } else {
                        return Err("旧バージョンのプラグインを置き換えられません。棒読みちゃんを終了してから再試行してください".into());
                    }
                }
                Err(_) => {}
            }
        }
    }
    let dst = dir.join("Plugin_YukkuriStudio.dll");
    std::fs::copy(src, &dst).map_err(|e| format!("コピーに失敗しました（棒読みちゃんを終了してから再試行してください）: {e}"))?;
    Ok(json!({
        "installed": dst.to_string_lossy(),
        "version": BOUYOMI_PLUGIN_VERSION,
        "removed": removed,
        "pending_delete": renamed,
        "restart_required": false,
    }))
}

/// Global engine for the FFI layer.
pub static ENGINE: once_cell::sync::Lazy<RwLock<Option<Mutex<Engine>>>> = once_cell::sync::Lazy::new(|| RwLock::new(None));

#[cfg(test)]
mod tests {
    use super::*;

    fn engine() -> Engine {
        let d = tempfile::tempdir().unwrap();
        let mut e = Engine::new(d.keep());
        e.config.engines.bouyomi_addr = "127.0.0.1:1".into();
        e
    }

    #[test]
    fn add_lines_undo_redo_save_open() {
        let mut e = engine();
        e.handle(&json!({"cmd":"add_line","character":"reimu","text":"ゆっくりしていってね"})).unwrap();
        let r = e.handle(&json!({"cmd":"add_line","character":"marisa","text":"よろしくだぜ","expression":"smug"})).unwrap();
        assert_eq!(r["warnings"].as_array().unwrap().len(), 1); // fell back to builtin
        assert_eq!(e.project.lines().len(), 2);
        let l = e.project.lines();
        assert!(l[1].start >= l[0].end());
        e.handle(&json!({"cmd":"undo"})).unwrap();
        assert_eq!(e.project.lines().len(), 1);
        e.handle(&json!({"cmd":"redo"})).unwrap();
        assert_eq!(e.project.lines().len(), 2);
        let path = e.data_dir.join("p.ykproj").to_string_lossy().to_string();
        e.handle(&json!({"cmd":"save","path":path})).unwrap();
        let mut e2 = engine();
        e2.data_dir = e.data_dir.clone();
        e2.handle(&json!({"cmd":"open","path":path})).unwrap();
        assert_eq!(e2.project, e.project);
        assert_eq!(e.config.recent.len(), 1);
        assert!(e.config.recent[0].thumbnail.is_some());
    }

    #[test]
    fn delete_ripples() {
        let mut e = engine();
        for t in ["いち", "に", "さん"] {
            e.handle(&json!({"cmd":"add_line","text":t})).unwrap();
        }
        let ids: Vec<String> = e.project.lines().iter().map(|i| i.id.clone()).collect();
        let third_start = e.project.lines()[2].start;
        e.handle(&json!({"cmd":"delete_items","ids":[ids[1]]})).unwrap();
        assert_eq!(e.project.lines().len(), 2);
        assert!(e.project.lines()[1].start < third_start);
    }

    #[test]
    fn script_apply_and_get() {
        let mut e = engine();
        let s = "@character id=a name=\"A\" engine=builtin\na(happy): こんにちは\na: さようなら";
        e.handle(&json!({"cmd":"script_apply","script":s})).unwrap();
        assert_eq!(e.project.lines().len(), 2);
        let out = e.handle(&json!({"cmd":"script_get"})).unwrap();
        assert!(out["script"].as_str().unwrap().contains("a(happy): こんにちは"));
        let chk = e.handle(&json!({"cmd":"script_check","script":"zz: x"})).unwrap();
        assert_eq!(chk["valid"], false);
    }

    #[test]
    fn plugin_install_removes_old_versions() {
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("new.dll");
        std::fs::write(&src, b"NEW").unwrap();
        let bc = d.path().join("BouyomiChan");
        std::fs::create_dir_all(bc.join("Plugin")).unwrap();
        std::fs::write(bc.join("Plugin_YukkuriStudio.dll"), b"OLD").unwrap();
        std::fs::write(bc.join("plugin_yukkuristudio.dll.123.old"), b"OLDER").unwrap();
        std::fs::write(bc.join("Plugin").join("Plugin_YukkuriStudio_v0.9.dll"), b"OLD2").unwrap();
        std::fs::write(bc.join("Plugin_Other.dll"), b"KEEP").unwrap();
        let r = install_plugin_from(&src, &bc).unwrap();
        assert_eq!(r["removed"].as_array().unwrap().len(), 3);
        assert_eq!(std::fs::read(bc.join("Plugin_YukkuriStudio.dll")).unwrap(), b"NEW");
        assert!(bc.join("Plugin_Other.dll").exists());
        assert!(!bc.join("Plugin").join("Plugin_YukkuriStudio_v0.9.dll").exists());
    }

    #[test]
    fn deleting_character_removes_its_visibility_markers() {
        let mut e = engine();
        e.handle(&json!({"cmd":"update_character","character": Character { id: "c0".into(), name: "X".into(), ..Character::preset_a() }})).unwrap();
        e.handle(&json!({"cmd":"add_item","item": {"id":"","layer":4,"start":1.0,"duration":0.1,"anim_in":"none","anim_out":"none","kind":{"type":"visibility","character":"c0","visible":false}}})).unwrap();
        e.handle(&json!({"cmd":"delete_character","id":"c0"})).unwrap();
        assert!(!e.project.items.iter().any(|i| matches!(i.kind, ItemKind::Visibility { .. })));
        assert!(script::parse(&script::to_script(&e.project)).is_ok());
    }

    #[test]
    fn script_apply_keeps_unmentioned_settings() {
        let mut e = engine();
        e.project.settings.subtitle = SubtitleStyle::preset("yukkuri");
        e.project.settings.subtitle.show_name = false;
        e.project.settings.target_lufs = -16.0;
        e.project.ai_history.push(crate::model::AiTurn { role: "user".into(), content: "hi".into() });
        e.handle(&json!({"cmd":"script_apply","script":"@character id=a name=\"A\" engine=builtin\na: こんにちは"})).unwrap();
        assert_eq!(e.project.settings.subtitle.box_style, "none");
        assert!(!e.project.settings.subtitle.show_name);
        assert_eq!(e.project.settings.target_lufs, -16.0);
        assert_eq!(e.project.ai_history.len(), 1);
        // explicit settings in the script win
        e.handle(&json!({"cmd":"script_apply","script":"@project subtitle=band names=true\n@character id=a name=\"A\" engine=builtin\na: こんにちは"})).unwrap();
        assert_eq!(e.project.settings.subtitle.box_style, "band");
        assert!(e.project.settings.subtitle.show_name);
    }

    #[test]
    fn render_frame_size() {
        let e = engine();
        assert_eq!(e.render_rgba(0.0, 64, 36).len(), 64 * 36 * 4);
    }
}
