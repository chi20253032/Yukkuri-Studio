//! v2 editor commands: clipboard / group editing, snapping, bounds, templates, library, thumbnails,
//! export queue, autosave recovery, update check and AI 2.0. Child module of `engine` (private access).

use super::*;
use crate::library;
use crate::render::FrameContext;

#[derive(Debug, Clone, Serialize)]
pub struct ExportJob {
    pub id: String,
    pub name: String,
    pub path: String,
    pub vertical: bool,
    /// waiting | running | done | error | canceled
    pub status: String,
    pub done: u64,
    pub total: u64,
    pub error: Option<String>,
    #[serde(skip)]
    pub cancel: Arc<AtomicBool>,
    #[serde(skip)]
    pub work: Option<Arc<(Project, HashMap<String, Voiced>, ExportOptions)>>,
}

#[derive(Default)]
pub struct Queue {
    pub jobs: Vec<ExportJob>,
    pub worker: bool,
}

/// Expression guessed from the wording of a line (offline, instant).
pub fn guess_expression(text: &str) -> Expression {
    let t = text.to_lowercase();
    let has = |ws: &[&str]| ws.iter().any(|w| t.contains(w));
    if has(&["許さ", "ふざけ", "怒", "ムカ", "むか", "いい加減に", "なんでだよ", "ぶっ"]) {
        Expression::Angry
    } else if has(&["悲し", "残念", "泣", "つら", "辛い", "ごめん", "しょんぼり", "がっかり", "落ち込", "うぅ", "ううっ"]) {
        Expression::Sad
    } else if has(&["!?", "！？", "?!", "？！", "えっ", "まさか", "なんだと", "驚", "マジで", "本当に？", "うそ", "嘘でしょ", "なにっ"]) {
        Expression::Surprised
    } else if has(&["ふふん", "ドヤ", "どや", "どうだ", "当然", "さすが私", "さすが俺", "でしょ？", "だろ？", "完璧"]) {
        Expression::Smug
    } else if has(&["笑", "楽し", "嬉し", "うれし", "やった", "いいね", "最高", "ありがと", "わーい", "すごい", "♪"]) || t.ends_with('w') {
        Expression::Happy
    } else {
        Expression::Normal
    }
}

fn job_worker(queue: Arc<Mutex<Queue>>, renderer: Arc<Renderer>) {
    loop {
        let next = {
            let mut q = queue.lock().unwrap();
            match q.jobs.iter_mut().find(|j| j.status == "waiting") {
                Some(j) => {
                    j.status = "running".into();
                    Some((j.id.clone(), j.work.clone(), j.cancel.clone()))
                }
                None => {
                    q.worker = false;
                    None
                }
            }
        };
        let Some((id, Some(work), cancel)) = next else { return };
        let (project, voices, opt) = &*work;
        let q2 = queue.clone();
        let id2 = id.clone();
        let r = export::export(project, voices, &renderer, opt, &cancel, &move |d, t| {
            if let Some(j) = q2.lock().unwrap().jobs.iter_mut().find(|j| j.id == id2) {
                j.done = d;
                j.total = t;
            }
        });
        let mut q = queue.lock().unwrap();
        if let Some(j) = q.jobs.iter_mut().find(|j| j.id == id) {
            j.work = None;
            match r {
                Ok(()) => j.status = "done".into(),
                Err(e) if cancel.load(Ordering::Relaxed) => {
                    j.status = "canceled".into();
                    j.error = Some(e);
                }
                Err(e) => {
                    j.status = "error".into();
                    j.error = Some(e);
                }
            }
        }
    }
}

use crate::ai::first_json;

impl Engine {
    pub(super) fn handle_ext(&mut self, c: &str, cmd: &Value) -> Result<Value, String> {
        let s = |k: &str| cmd[k].as_str().map(String::from);
        let ids = |k: &str| -> Vec<String> { serde_json::from_value(cmd[k].clone()).unwrap_or_default() };
        match c {
            // ---------- timeline editing ----------
            "snap_points" => Ok(json!({"points": self.project.snap_points(&ids("exclude")), "duration": self.project.duration()})),
            "set_end_lock" => {
                self.checkpoint();
                self.project.settings.end_lock = cmd["length"].as_f64().filter(|l| l.is_finite() && *l > 0.0);
                Ok(self.state())
            }
            "move_items" => {
                // move a group by `delta` seconds (and `layer_delta` lanes) without letting any part cross 0
                let list = ids("ids");
                let mut delta = cmd["delta"].as_f64().unwrap_or(0.0);
                if !delta.is_finite() {
                    return Err("移動量が不正です".into());
                }
                let min_start = self.project.items.iter().filter(|i| list.contains(&i.id)).map(|i| i.start).fold(f64::INFINITY, f64::min);
                if !min_start.is_finite() {
                    return Err("アイテムが見つかりません".into());
                }
                delta = delta.max(-min_start);
                if let Some(lock) = self.project.settings.end_lock {
                    let max_end = self.project.items.iter().filter(|i| list.contains(&i.id) && i.as_line().is_none()).map(|i| i.end()).fold(0.0, f64::max);
                    if max_end > 0.0 {
                        delta = delta.min((lock - max_end).max(0.0));
                    }
                }
                let ld = cmd["layer_delta"].as_i64().unwrap_or(0);
                self.checkpoint();
                for it in self.project.items.iter_mut().filter(|i| list.contains(&i.id)) {
                    it.start += delta;
                    it.layer = (it.layer as i64 + ld).clamp(0, 64) as u32;
                    it.sanitize();
                }
                self.project.sort_items();
                self.project.fit_spanning_items();
                Ok(self.state())
            }
            "paste_items" => {
                // items keep their relative timing; the earliest lands at `at`
                let mut items: Vec<Item> = serde_json::from_value(cmd["items"].clone()).map_err(|e| e.to_string())?;
                if items.is_empty() {
                    return Err("貼り付けるアイテムがありません".into());
                }
                let at = cmd["at"].as_f64().filter(|v| v.is_finite()).unwrap_or(0.0).max(0.0);
                let first = items.iter().map(|i| i.start).fold(f64::INFINITY, f64::min);
                self.checkpoint();
                let mut new_ids = vec![];
                for it in items.iter_mut() {
                    it.id = uuid::Uuid::new_v4().to_string();
                    it.start = at + (it.start - first);
                    if let ItemKind::Line(l) = &it.kind {
                        if self.project.character(&l.character).is_none() {
                            continue;
                        }
                    }
                    if let ItemKind::Visibility { character, .. } = &it.kind {
                        if self.project.character(character).is_none() {
                            continue;
                        }
                    }
                    it.sanitize();
                    new_ids.push(it.id.clone());
                    self.project.items.push(it.clone());
                }
                self.project.sort_items();
                self.project.fit_spanning_items();
                let w = if items.iter().any(|i| i.as_line().is_some()) && cmd["synth"].as_bool().unwrap_or(true) { self.synth_all() } else { vec![] };
                let mut st = self.state();
                st["added"] = json!(new_ids);
                st["warnings"] = json!(w);
                Ok(st)
            }
            "split_at" => {
                let id = s("id").ok_or("id が必要です")?;
                let t = cmd["t"].as_f64().ok_or("t が必要です")?;
                let it = self.project.item(&id).cloned().ok_or("アイテムが見つかりません")?;
                if it.as_line().is_some() {
                    return Err("セリフは文字の位置で分割してください（セリフを選んで「分割」）".into());
                }
                if matches!(it.kind, ItemKind::Visibility { .. } | ItemKind::Scene { .. }) {
                    return Err("このアイテムは分割できません".into());
                }
                if t <= it.start + 0.05 || t >= it.end() - 0.05 {
                    return Err("再生位置がアイテムの中にありません".into());
                }
                self.checkpoint();
                let cut = t - it.start;
                let mut a = it.clone();
                let mut b = it.clone();
                b.id = uuid::Uuid::new_v4().to_string();
                a.duration = cut;
                a.anim_out = Anim::None;
                b.start = t;
                b.duration = it.duration - cut;
                b.anim_in = Anim::None;
                if let ItemKind::Video { trim, speed, .. } = &mut b.kind {
                    *trim += cut * *speed as f64;
                }
                if !it.keyframes.is_empty() {
                    // both halves keep the exact transform at the cut
                    let at_cut = it.transform_at(t).unwrap();
                    let k = |t: f64| Keyframe { t, x: at_cut.x, y: at_cut.y, scale: at_cut.scale, rotation: at_cut.rotation, opacity: at_cut.opacity, ease: Ease::Linear };
                    a.keyframes.retain(|k| k.t < cut);
                    a.keyframes.push(k(cut));
                    b.keyframes = it.keyframes.iter().filter(|k| k.t > cut).map(|k| Keyframe { t: k.t - cut, ..*k }).collect();
                    b.keyframes.insert(0, k(0.0));
                }
                a.sanitize();
                b.sanitize();
                let new_id = b.id.clone();
                *self.project.item_mut(&id).unwrap() = a;
                self.project.items.push(b);
                self.project.sort_items();
                let mut st = self.state();
                st["added"] = json!(new_id);
                Ok(st)
            }
            "ripple_delete" => {
                // delete and close the gap: everything after each removed item moves left by its length
                let list = ids("ids");
                self.checkpoint();
                let mut removed: Vec<(f64, f64)> = self.project.items.iter().filter(|i| list.contains(&i.id)).map(|i| (i.start, i.duration)).collect();
                removed.sort_by(|a, b| b.0.total_cmp(&a.0));
                self.project.items.retain(|i| !list.contains(&i.id));
                for id in &list {
                    self.voices.remove(id);
                }
                for (start, dur) in removed {
                    let end = start + dur;
                    // only close the gap when nothing else still covers it
                    let covered = self.project.items.iter().any(|o| !matches!(o.kind, ItemKind::Bgm { .. } | ItemKind::Background { .. }) && o.start < end - 1e-6 && o.end() > start + 1e-6);
                    if covered {
                        continue;
                    }
                    let locked = self.locked_lanes();
                    for o in self.project.items.iter_mut() {
                        if o.start >= end - 1e-6 && !locked.contains(&o.layer) {
                            o.start = (o.start - dur).max(0.0);
                        }
                    }
                }
                self.project.sort_items();
                self.project.fit_spanning_items();
                Ok(self.state())
            }
            "item_boxes" => {
                let t = cmd["t"].as_f64().unwrap_or(0.0);
                let w = cmd["w"].as_u64().unwrap_or(self.project.settings.width as u64).clamp(2, 16384) as u32;
                let h = cmd["h"].as_u64().unwrap_or(self.project.settings.height as u64).clamp(2, 16384) as u32;
                Ok(json!({"boxes": self.renderer.item_boxes(&self.project, t, w, h)}))
            }
            "set_keyframe" => {
                // add / replace the keyframe at item-local time t with the item's transform there (or given values)
                let id = s("id").ok_or("id が必要です")?;
                let it = self.project.item(&id).cloned().ok_or("アイテムが見つかりません")?;
                let (bx, by) = it.base_xy().ok_or("このアイテムにはキーフレームを付けられません")?;
                let lt = (cmd["t"].as_f64().unwrap_or(it.start) - it.start).clamp(0.0, it.duration);
                let cur = it.transform_at(it.start + lt);
                let g = |k: &str, d: f32| cmd[k].as_f64().map(|v| v as f32).unwrap_or(d);
                let kf = Keyframe {
                    t: lt,
                    x: g("x", cur.map_or(bx, |c| c.x)),
                    y: g("y", cur.map_or(by, |c| c.y)),
                    scale: g("scale", cur.map_or(1.0, |c| c.scale)),
                    rotation: g("rotation", cur.map_or(0.0, |c| c.rotation)),
                    opacity: g("opacity", cur.map_or(1.0, |c| c.opacity)),
                    ease: s("ease").and_then(|e| Ease::parse(&e)).unwrap_or(Ease::EaseInOut),
                };
                self.checkpoint();
                let slot = self.project.item_mut(&id).unwrap();
                slot.keyframes.retain(|k| (k.t - lt).abs() > 1e-3);
                slot.keyframes.push(kf);
                slot.sanitize();
                Ok(self.state())
            }
            "delete_keyframe" => {
                let id = s("id").ok_or("id が必要です")?;
                let lt = cmd["local_t"].as_f64().unwrap_or(-1.0);
                self.checkpoint();
                let slot = self.project.item_mut(&id).ok_or("アイテムが見つかりません")?;
                if cmd["all"].as_bool().unwrap_or(false) {
                    slot.keyframes.clear();
                } else {
                    slot.keyframes.retain(|k| (k.t - lt).abs() > 1e-3);
                }
                Ok(self.state())
            }
            "keyframe_preset" => {
                // one-click motions built from keyframes
                let id = s("id").ok_or("id が必要です")?;
                let it = self.project.item(&id).cloned().ok_or("アイテムが見つかりません")?;
                let (x, y) = it.base_xy().ok_or("このアイテムにはキーフレームを付けられません")?;
                let d = it.duration;
                let k = |t: f64, x: f32, y: f32, scale: f32, rotation: f32, opacity: f32, ease: Ease| Keyframe { t, x, y, scale, rotation, opacity, ease };
                let kfs = match s("preset").unwrap_or_default().as_str() {
                    "zoom_in" => vec![k(0.0, x, y, 1.0, 0.0, 1.0, Ease::Linear), k(d, x, y, 1.25, 0.0, 1.0, Ease::EaseInOut)],
                    "zoom_out" => vec![k(0.0, x, y, 1.25, 0.0, 1.0, Ease::Linear), k(d, x, y, 1.0, 0.0, 1.0, Ease::EaseInOut)],
                    "pan_right" => vec![k(0.0, x - 0.08, y, 1.0, 0.0, 1.0, Ease::Linear), k(d, x + 0.08, y, 1.0, 0.0, 1.0, Ease::EaseInOut)],
                    "pan_left" => vec![k(0.0, x + 0.08, y, 1.0, 0.0, 1.0, Ease::Linear), k(d, x - 0.08, y, 1.0, 0.0, 1.0, Ease::EaseInOut)],
                    "spin" => vec![k(0.0, x, y, 0.2, -180.0, 0.0, Ease::Linear), k(0.6f64.min(d), x, y, 1.0, 0.0, 1.0, Ease::Back)],
                    "bounce_in" => vec![k(0.0, x, y - 0.6, 1.0, 0.0, 1.0, Ease::Linear), k(0.8f64.min(d), x, y, 1.0, 0.0, 1.0, Ease::Bounce)],
                    "float" => (0..=((d / 1.0) as usize).min(60)).map(|i| k(i as f64 * 1.0, x, y + if i % 2 == 0 { 0.0 } else { -0.02 }, 1.0, 0.0, 1.0, Ease::EaseInOut)).collect(),
                    "clear" => vec![],
                    p => return Err(format!("不明なプリセット {p}")),
                };
                self.checkpoint();
                let slot = self.project.item_mut(&id).unwrap();
                slot.keyframes = kfs;
                slot.sanitize();
                Ok(self.state())
            }
            "auto_expressions" => {
                let only = ids("ids");
                let overwrite = cmd["overwrite"].as_bool().unwrap_or(false);
                self.checkpoint();
                let mut n = 0;
                for it in self.project.items.iter_mut() {
                    if !only.is_empty() && !only.contains(&it.id) {
                        continue;
                    }
                    if let ItemKind::Line(l) = &mut it.kind {
                        if overwrite || l.expression == Expression::Normal {
                            let e = guess_expression(&l.text);
                            if e != l.expression {
                                l.expression = e;
                                n += 1;
                            }
                        }
                    }
                }
                let mut st = self.state();
                st["changed"] = json!(n);
                Ok(st)
            }
            // ---------- subtitle templates ----------
            "templates" => Ok(json!({"templates": self.config.subtitle_templates})),
            "template_save" => {
                let name = s("name").filter(|n| !n.trim().is_empty()).ok_or("テンプレート名を入力してください")?;
                self.config.subtitle_templates.insert(name.trim().to_string(), self.project.settings.subtitle.clone());
                self.save_config();
                Ok(json!({"templates": self.config.subtitle_templates}))
            }
            "template_delete" => {
                self.config.subtitle_templates.remove(&s("name").unwrap_or_default());
                self.save_config();
                Ok(json!({"templates": self.config.subtitle_templates}))
            }
            "template_apply" => {
                let name = s("name").unwrap_or_default();
                let st = self.config.subtitle_templates.get(&name).cloned().ok_or("テンプレートが見つかりません")?;
                self.checkpoint();
                self.project.settings.subtitle = st;
                Ok(self.state())
            }
            // ---------- asset library ----------
            "library_dirs" => {
                if let Some(v) = cmd.get("dirs") {
                    self.config.library_dirs = serde_json::from_value(v.clone()).map_err(|e| e.to_string())?;
                    self.save_config();
                }
                Ok(json!({"dirs": self.config.library_dirs}))
            }
            "library_scan" => self.ai_prepare(c, cmd)?(),
            "library_tag" => {
                let path = s("path").ok_or("path が必要です")?;
                let tags: Vec<String> = serde_json::from_value(cmd["tags"].clone()).unwrap_or_default();
                let tags: Vec<String> = tags.into_iter().map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect();
                if tags.is_empty() {
                    self.config.asset_tags.remove(&path);
                } else {
                    self.config.asset_tags.insert(path, tags);
                }
                self.save_config();
                Ok(json!({}))
            }
            // ---------- thumbnail ----------
            "thumbnail_get" => {
                let spec = self.project.thumbnail.clone().unwrap_or_else(|| ThumbSpec {
                    title: self.project.name.clone(),
                    characters: self.project.characters.iter().take(2).map(|c| c.id.clone()).collect(),
                    t: self.project.lines().first().map(|i| i.start).unwrap_or(0.0),
                    ..Default::default()
                });
                Ok(json!({"thumbnail": spec}))
            }
            "thumbnail_set" => {
                let spec: ThumbSpec = serde_json::from_value(cmd["thumbnail"].clone()).map_err(|e| e.to_string())?;
                self.checkpoint();
                self.project.thumbnail = Some(spec);
                Ok(self.state())
            }
            "thumbnail_render" => {
                let spec: ThumbSpec = match cmd.get("thumbnail") {
                    Some(v) if !v.is_null() => serde_json::from_value(v.clone()).map_err(|e| e.to_string())?,
                    _ => self.project.thumbnail.clone().unwrap_or_default(),
                };
                let path = s("path").ok_or("path が必要です")?;
                let w = cmd["w"].as_u64().unwrap_or(1280).clamp(64, 3840) as u32;
                let h = cmd["h"].as_u64().unwrap_or(720).clamp(36, 2160) as u32;
                let voices = self.voices();
                let pm = self.renderer.render_thumbnail(&FrameContext { project: &self.project, voices: &voices }, &spec, w, h);
                let rgba = crate::render::to_rgba(&pm);
                let img = image::RgbaImage::from_raw(w, h, rgba).ok_or("画像を作れませんでした")?;
                let lower = path.to_lowercase();
                if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
                    image::DynamicImage::ImageRgba8(img).to_rgb8().save(&path).map_err(|e| e.to_string())?;
                } else {
                    img.save(&path).map_err(|e| e.to_string())?;
                }
                Ok(json!({"path": path}))
            }
            // ---------- export queue (background) ----------
            "export_enqueue" => {
                let opt: ExportOptions = serde_json::from_value(cmd["options"].clone()).map_err(|e| e.to_string())?;
                let w = self.synth_all();
                let job = ExportJob {
                    id: uuid::Uuid::new_v4().to_string(),
                    name: self.project.name.clone(),
                    path: opt.path.clone(),
                    vertical: opt.vertical,
                    status: "waiting".into(),
                    done: 0,
                    total: 0,
                    error: None,
                    cancel: Arc::new(AtomicBool::new(false)),
                    work: Some(Arc::new((self.project.clone(), self.voices(), opt))),
                };
                let id = job.id.clone();
                let start = {
                    let mut q = self.queue.lock().unwrap();
                    if q.jobs.len() >= 30 {
                        q.jobs.retain(|j| !matches!(j.status.as_str(), "done" | "canceled"));
                    }
                    q.jobs.push(job);
                    !std::mem::replace(&mut q.worker, true)
                };
                if start {
                    let q = self.queue.clone();
                    let r = self.renderer.clone();
                    std::thread::spawn(move || job_worker(q, r));
                }
                Ok(json!({"id": id, "warnings": w}))
            }
            "export_queue" => Ok(json!({"jobs": self.queue.lock().unwrap().jobs})),
            "export_queue_cancel" => {
                let id = s("id").unwrap_or_default();
                let mut q = self.queue.lock().unwrap();
                if let Some(j) = q.jobs.iter_mut().find(|j| j.id == id) {
                    j.cancel.store(true, Ordering::Relaxed);
                    if j.status == "waiting" {
                        j.status = "canceled".into();
                        j.work = None;
                    }
                }
                Ok(json!({"jobs": q.jobs}))
            }
            "export_queue_clear" => {
                let mut q = self.queue.lock().unwrap();
                q.jobs.retain(|j| matches!(j.status.as_str(), "waiting" | "running"));
                Ok(json!({"jobs": q.jobs}))
            }
            // ---------- crash recovery ----------
            "autosave_list" => {
                let d = self.data_dir.join("autosave");
                let mut out = vec![];
                if let Ok(rd) = std::fs::read_dir(&d) {
                    for e in rd.flatten() {
                        let p = e.path();
                        let Ok(bytes) = std::fs::read(&p) else { continue };
                        let Ok(proj) = serde_json::from_slice::<Project>(&bytes) else { continue };
                        if proj.items.is_empty() {
                            continue;
                        }
                        let modified = e.metadata().ok().and_then(|m| m.modified().ok()).and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
                        out.push(json!({"file": p.to_string_lossy(), "name": proj.name, "modified": modified, "duration": proj.duration(), "lines": proj.lines().len(), "id": proj.id}));
                    }
                }
                out.sort_by(|a, b| b["modified"].as_u64().cmp(&a["modified"].as_u64()));
                Ok(json!({"autosaves": out}))
            }
            "autosave_restore" => {
                let f = s("file").ok_or("file が必要です")?;
                let bytes = std::fs::read(&f).map_err(|e| crate::files::friendly(std::path::Path::new(&f), &e))?;
                let mut p: Project = serde_json::from_slice(&bytes).map_err(|e| format!("自動保存を読めません: {e}"))?;
                p.items.iter_mut().for_each(Item::sanitize);
                p.format_version = PROJECT_FORMAT_VERSION;
                self.project = p;
                self.path = self.config.recent.iter().find(|r| {
                    std::fs::read(&r.path).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).is_some_and(|v| v["id"] == json!(self.project.id))
                }).map(|r| r.path.clone());
                self.undo.clear();
                self.redo.clear();
                self.voices.clear();
                self.dirty = true;
                self.mix_cache = None;
                Ok(self.state())
            }
            "autosave_discard" => {
                let f = s("file").ok_or("file が必要です")?;
                let d = self.data_dir.join("autosave");
                let p = std::path::Path::new(&f);
                if p.parent().map(|x| x == d).unwrap_or(false) {
                    let _ = std::fs::remove_file(p);
                }
                Ok(json!({}))
            }
            // ---------- updates ----------
            "check_update" => {
                let cur = s("current").unwrap_or_else(|| env!("CARGO_PKG_VERSION").into());
                let platform = s("platform").unwrap_or_else(|| if cfg!(target_os = "android") { "android".into() } else { "windows".into() });
                if cmd["async"].as_bool().unwrap_or(false) {
                    // network work must not hold the engine lock: run in the background, poll update_check_result
                    let slot = self.update_check.clone();
                    *slot.lock().unwrap() = None;
                    std::thread::spawn(move || {
                        let v = match crate::update::check(&cur, &platform) {
                            Ok(i) => serde_json::to_value(i).unwrap(),
                            Err(e) => json!({"error": e}),
                        };
                        *slot.lock().unwrap() = Some(v);
                    });
                    return Ok(json!({"pending": true}));
                }
                Ok(serde_json::to_value(crate::update::check(&cur, &platform)?).unwrap())
            }
            "character_preview" => {
                // PNG of a built-in look for the character dialog
                let c: Character = serde_json::from_value(cmd["character"].clone()).map_err(|e| e.to_string())?;
                let Appearance::Builtin { hair, accent, skin, body, hairstyle, hat, clothes, eyes, accessory } = c.appearance else {
                    return Err("内蔵キャラクターではありません".into());
                };
                let expr = s("expression").and_then(|e| serde_json::from_value(json!(e)).ok()).unwrap_or_default();
                let look = crate::render::BuiltinLook { hair, accent, skin, body, hairstyle, hat, clothes: clothes.unwrap_or(accent), eyes, accessory };
                let w = cmd["w"].as_u64().unwrap_or(280).clamp(16, 2048) as u32;
                let h = cmd["h"].as_u64().unwrap_or(350).clamp(16, 2048) as u32;
                let pm = crate::render::builtin_preview(&look, expr, w, h);
                let path = s("path").ok_or("path が必要です")?;
                let img = image::RgbaImage::from_raw(w, h, crate::render::to_rgba(&pm)).ok_or("画像を作れませんでした")?;
                img.save(&path).map_err(|e| e.to_string())?;
                Ok(json!({"path": path}))
            }
            "update_check_result" => Ok(match self.update_check.lock().unwrap().clone() {
                Some(v) => json!({"done": true, "result": v}),
                None => json!({"done": false}),
            }),
            "download_update" => {
                let url = s("url").ok_or("url が必要です")?;
                let name = url.rsplit('/').next().unwrap_or("YukkuriStudio-Setup.exe").to_string();
                // own folder per attempt: a stale or still-open copy from an earlier attempt can't block this one
                let dir = std::env::temp_dir().join(format!("YukkuriStudio-update-{}", std::process::id()));
                std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                let dest = dir.join(&name).to_string_lossy().to_string();
                let st = self.update_status.clone();
                *st.lock().unwrap() = json!({"running": true, "done": 0, "total": 0});
                let d2 = dest.clone();
                std::thread::spawn(move || {
                    let st2 = st.clone();
                    let r = crate::update::download(&url, &d2, &move |d, t| {
                        *st2.lock().unwrap() = json!({"running": true, "done": d, "total": t});
                    });
                    *st.lock().unwrap() = match r {
                        Ok(()) => json!({"running": false, "path": d2}),
                        Err(e) => json!({"running": false, "error": e}),
                    };
                });
                Ok(json!({"path": dest}))
            }
            "update_status" => Ok(self.update_status.lock().unwrap().clone()),
            // ---------- AI 2.0 ----------
            "ai_generate" | "ai_rewrite" | "ai_youtube" => self.ai_prepare(c, cmd)?(),
            _ => self.handle_v3(c, cmd),
        }
    }
}

impl Engine {
    /// AI commands in two phases: gather everything under the engine lock, then run the network
    /// call with the lock released (the FFI layer does that so preview/playback never freeze).
    pub fn ai_prepare(&self, c: &str, cmd: &Value) -> Result<Box<dyn FnOnce() -> Result<Value, String> + Send>, String> {
        let s = |k: &str| cmd[k].as_str().map(String::from);
        let ids = |k: &str| -> Vec<String> { serde_json::from_value(cmd[k].clone()).unwrap_or_default() };
        let cfg = self.config.ai.clone();
        match c {
            "library_scan" => {
                // walking big asset folders can take a while: do it without the engine lock
                let mut dirs = self.config.library_dirs.clone();
                if let Some(p) = &self.path {
                    if let Some(d) = std::path::Path::new(p).parent() {
                        dirs.push(d.to_string_lossy().to_string());
                    }
                }
                let tags_cfg = self.config.asset_tags.clone();
                let (kind, query) = (s("kind").unwrap_or_default(), s("query").unwrap_or_default());
                Ok(Box::new(move || {
                    let all = library::scan(&dirs, &tags_cfg, 5000);
                    let found = library::search(&all, &kind, &query);
                    let tags: std::collections::BTreeSet<&String> = all.iter().flat_map(|a| a.tags.iter()).collect();
                    Ok(json!({"assets": found.into_iter().take(1000).collect::<Vec<_>>(), "total": all.len(), "tags": tags}))
                }))
            }
            "ai_generate" => {
                let theme = s("theme").filter(|t| !t.trim().is_empty()).ok_or("テーマを入力してください")?;
                let minutes = cmd["minutes"].as_f64().unwrap_or(3.0).clamp(0.5, 30.0);
                let tone = s("tone").unwrap_or_else(|| "解説".into());
                let chars: Vec<String> = self.project.characters.iter().map(|c| format!("{}（id={}）", c.name, c.id)).collect();
                let msg = format!(
                    "テーマ「{theme}」で、約{minutes}分の{tone}動画を一から作ってください。\n\
                     登場キャラクター: {}。\n\
                     導入→本題（複数シーン）→まとめ の構成にして、各シーンに @scene、要所に @telop、雰囲気に合う @effect（揺れ・集中線・フラッシュなど）を控えめに入れてください。\n\
                     表情を場面ごとに変え、1セリフは40文字以内でテンポよく。最初の @project と @character 定義も含めた完全な YKScript を書いてください。",
                    chars.join("、")
                );
                let opt = ai::AiOptions { staged: minutes >= 4.0, polish: cmd["polish"].as_bool().unwrap_or(false), assets: self.asset_files(), ..Default::default() };
                let current = script::to_script(&self.project);
                Ok(Box::new(move || {
                    let _job = ai::Job::begin()?;
                    let r = ai::co_create_ex(&cfg, &[], &current, &msg, &opt, &ai::call_claude)?;
                    Ok(serde_json::to_value(r).unwrap())
                }))
            }
            "ai_rewrite" => {
                // rewrite only the selected items (their script lines), keep everything else byte-for-byte
                let list = ids("ids");
                let instruction = s("instruction").filter(|t| !t.trim().is_empty()).ok_or("どう直すか入力してください")?;
                let (current, map) = script::to_script_map(&self.project);
                let mut lines: Vec<usize> = list.iter().filter_map(|id| map.get(id).copied()).collect();
                lines.sort();
                lines.dedup();
                if lines.is_empty() {
                    return Err("書き換える範囲を選んでください".into());
                }
                let opt = ai::AiOptions { only_lines: lines, ..Default::default() };
                Ok(Box::new(move || {
                    let _job = ai::Job::begin()?;
                    let r = ai::co_create_ex(&cfg, &[], &current, &instruction, &opt, &ai::call_claude)?;
                    Ok(serde_json::to_value(r).unwrap())
                }))
            }
            "ai_youtube" => {
                let script_text = script::to_script(&self.project);
                let chapters = export::youtube_chapters(&self.project);
                let msg = format!(
                    "次の動画の YouTube 投稿用素材を作ってください。JSON だけを出力してください（説明文なし）。\n\
                     形式: {{\"titles\": [タイトル案5つ（32文字以内）], \"description\": \"概要欄（3〜6行、最後にハッシュタグ3つ）\", \"tags\": [タグ10個], \"thumbnail_texts\": [サムネ用の短い文言5つ（10文字以内）]}}\n\n```\n{script_text}```"
                );
                Ok(Box::new(move || {
                    let _job = ai::Job::begin()?;
                    let reply = ai::call_claude(&cfg, "あなたは YouTube のゆっくり動画の投稿担当です。視聴者が思わずクリックしたくなるが誇張しすぎない文言を作ります。", &[ChatMessage { role: "user".into(), content: msg }])?;
                    let mut v = first_json(&reply).ok_or("AI の出力を読めませんでした。もう一度試してください")?;
                    if let Some(d) = v["description"].as_str() {
                        if !chapters.trim().is_empty() {
                            v["description"] = json!(format!("{d}\n\n{chapters}"));
                        }
                    }
                    v["chapters"] = json!(chapters);
                    Ok(v)
                }))
            }
            _ => self.prepare_v3(c, cmd),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn eng() -> (Engine, tempfile::TempDir) {
        let d = tempfile::tempdir().unwrap();
        let mut e = Engine::new(d.path().to_path_buf());
        e.config.engines.bouyomi_addr = "127.0.0.1:1".into();
        e.config.engines.voicevox_url = "http://127.0.0.1:1".into();
        (e, d)
    }

    fn call(e: &mut Engine, v: Value) -> Value {
        e.handle(&v).unwrap()
    }

    fn telop(start: f64, dur: f64) -> Item {
        Item::new(layers::TELOP, start, dur, ItemKind::Telop { text: "T".into(), style: TelopStyle::default() })
    }

    #[test]
    fn expressions_from_wording() {
        assert_eq!(guess_expression("えっ、まさか！？"), Expression::Surprised);
        assert_eq!(guess_expression("やった、嬉しい！"), Expression::Happy);
        assert_eq!(guess_expression("ふざけるな"), Expression::Angry);
        assert_eq!(guess_expression("残念だったね"), Expression::Sad);
        assert_eq!(guess_expression("ふふん、どうだ"), Expression::Smug);
        assert_eq!(guess_expression("今日は晴れです"), Expression::Normal);
    }

    #[test]
    fn group_move_never_crosses_zero_and_split_keeps_media_continuous() {
        let (mut e, _d) = eng();
        e.project.items.clear();
        let a = telop(1.0, 2.0);
        let b = telop(3.0, 2.0);
        let (ia, ib) = (a.id.clone(), b.id.clone());
        e.project.items.extend([a, b]);
        call(&mut e, json!({"cmd": "move_items", "ids": [ia, ib], "delta": -5.0}));
        assert_eq!(e.project.item(&ia).unwrap().start, 0.0);
        assert_eq!(e.project.item(&ib).unwrap().start, 2.0);
        let v = Item::new(layers::VIDEO, 0.0, 4.0, ItemKind::Video { path: "x.mp4".into(), x: 0.5, y: 0.5, scale: 0.5, trim: 1.0, speed: 2.0, volume: 1.0 });
        let vid = v.id.clone();
        e.project.items.push(v);
        let r = call(&mut e, json!({"cmd": "split_at", "id": vid, "t": 1.5}));
        let nb = r["added"].as_str().unwrap().to_string();
        assert!((e.project.item(&vid).unwrap().duration - 1.5).abs() < 1e-9);
        let b2 = e.project.item(&nb).unwrap();
        assert!((b2.start - 1.5).abs() < 1e-9 && (b2.duration - 2.5).abs() < 1e-9);
        let ItemKind::Video { trim, .. } = b2.kind else { panic!() };
        assert!((trim - 4.0).abs() < 1e-9);
    }

    #[test]
    fn paste_ripple_and_bounds() {
        let (mut e, _d) = eng();
        e.project.items.clear();
        let a = telop(0.0, 1.0);
        let b = telop(1.0, 1.0);
        let c = telop(2.0, 1.0);
        let (ib, ic) = (b.id.clone(), c.id.clone());
        e.project.items.extend([a.clone(), b, c]);
        // paste at a negative time lands at 0 with fresh ids
        let r = call(&mut e, json!({"cmd": "paste_items", "items": [a], "at": -3.0}));
        let added = r["added"].as_array().unwrap();
        assert_eq!(added.len(), 1);
        assert_eq!(e.project.items.len(), 4);
        // ripple delete of b moves c left (a and the pasted copy don't overlap 1..2)
        call(&mut e, json!({"cmd": "ripple_delete", "ids": [ib]}));
        assert_eq!(e.project.item(&ic).unwrap().start, 1.0);
        // fixed length: nothing runs past it; markers never start after the end
        call(&mut e, json!({"cmd": "set_end_lock", "length": 1.5}));
        for it in &e.project.items {
            assert!(it.end() <= 1.5 + 1e-9, "{:?}", it.kind);
        }
        call(&mut e, json!({"cmd": "set_end_lock", "length": null}));
        let mut bgm = Item::new(layers::BGM, 50.0, 1.0, ItemKind::Bgm { path: "a.mp3".into(), volume: 0.3 });
        bgm.id = "bgm".into();
        call(&mut e, json!({"cmd": "add_item", "item": bgm}));
        let d = e.project.duration();
        assert!(e.project.item("bgm").unwrap().start < d);
    }

    #[test]
    fn keyframes_presets_and_boxes() {
        let (mut e, _d) = eng();
        e.project.items.clear();
        let t = telop(0.0, 2.0);
        let id = t.id.clone();
        e.project.items.push(t);
        call(&mut e, json!({"cmd": "keyframe_preset", "id": id, "preset": "zoom_in"}));
        assert_eq!(e.project.item(&id).unwrap().keyframes.len(), 2);
        call(&mut e, json!({"cmd": "set_keyframe", "id": id, "t": 1.0, "rotation": 30.0}));
        let it = e.project.item(&id).unwrap();
        assert_eq!(it.keyframes.len(), 3);
        assert!((it.transform_at(1.0).unwrap().rotation - 30.0).abs() < 1e-4);
        let b = call(&mut e, json!({"cmd": "item_boxes", "t": 1.0, "w": 640, "h": 360}));
        let boxes = b["boxes"].as_array().unwrap();
        assert_eq!(boxes.len(), 1);
        assert_eq!(boxes[0]["kind"], "telop");
        call(&mut e, json!({"cmd": "delete_keyframe", "id": id, "all": true}));
        assert!(e.project.item(&id).unwrap().keyframes.is_empty());
        // keyframes survive a YKScript round trip
        call(&mut e, json!({"cmd": "keyframe_preset", "id": id, "preset": "pan_right"}));
        let src = script::to_script(&e.project);
        let p = script::parse(&src).unwrap();
        let k = &p.items.iter().find(|i| matches!(i.kind, ItemKind::Telop { .. })).unwrap().keyframes;
        assert_eq!(k.len(), 2);
    }

    #[test]
    fn templates_thumbnail_and_autosave() {
        let (mut e, d) = eng();
        e.project.settings.subtitle.size = 0.07;
        call(&mut e, json!({"cmd": "template_save", "name": "大きめ"}));
        e.project.settings.subtitle.size = 0.03;
        call(&mut e, json!({"cmd": "template_apply", "name": "大きめ"}));
        assert!((e.project.settings.subtitle.size - 0.07).abs() < 1e-6);
        let mut th = call(&mut e, json!({"cmd": "thumbnail_get"}))["thumbnail"].clone();
        th["title"] = json!("量子コンピュータ\nってなに？");
        th["sub"] = json!("3分でわかる");
        let out = d.path().join("thumb.png");
        call(&mut e, json!({"cmd": "thumbnail_render", "thumbnail": th, "path": out.to_string_lossy(), "w": 320, "h": 180}));
        assert!(image::open(&out).unwrap().width() == 320);
        e.project.items.push(telop(0.0, 1.0));
        call(&mut e, json!({"cmd": "autosave"}));
        let l = call(&mut e, json!({"cmd": "autosave_list"}));
        let file = l["autosaves"][0]["file"].as_str().unwrap().to_string();
        call(&mut e, json!({"cmd": "new_project", "template": "chat"}));
        let r = call(&mut e, json!({"cmd": "autosave_restore", "file": file}));
        assert_eq!(r["dirty"], true);
    }

    #[test]
    fn vertical_export_size() {
        let p = Project::new("x");
        let o = ExportOptions { vertical: true, ..Default::default() };
        assert_eq!(export::output_size(&p, &o), (1080, 1920));
    }
}
