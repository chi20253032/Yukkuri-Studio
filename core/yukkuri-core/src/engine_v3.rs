//! v3 commands: history, markers, tracks, groups, script editing, import, packages, templates,
//! built-in sounds, waveform / silence, accent, checks, bundle export, microphone, AI director.

use super::*;
use crate::{audiofx, package, review, sfx, textimport};

/// Commands that edit one item (`id`) or several (`ids`): refused / filtered on locked lanes.
const EDIT_ONE: &[&str] = &["move_item", "split_line", "split_at", "set_keyframe", "delete_keyframe", "keyframe_preset", "silence_cut", "move_line"];
const EDIT_MANY: &[&str] = &["delete_items", "ripple_delete", "move_items", "auto_expressions", "group_items", "ungroup_items", "color_items"];

/// What a command is called in the history panel.
pub(super) fn label(c: &str, cmd: &Value) -> String {
    let n = cmd["ids"].as_array().map_or(0, |a| a.len());
    let many = |s: &str| if n > 1 { format!("{s}（{n}個）") } else { s.to_string() };
    match c {
        "add_line" => format!("セリフを追加「{}」", cmd["text"].as_str().unwrap_or("").chars().take(12).collect::<String>()),
        "add_item" => format!("{}を追加", match cmd["item"]["kind"]["type"].as_str().unwrap_or("") {
            "telop" => "テロップ",
            "image" => "画像",
            "video" => "動画",
            "bgm" => "BGM",
            "se" => "効果音",
            "scene" => "シーン",
            "background" => "背景",
            "effect" => "エフェクト",
            "shape" => "図形",
            _ => "アイテム",
        }),
        "add_video" => "動画を追加".into(),
        "update_item" => "アイテムを変更".into(),
        "move_item" => "移動・長さ変更".into(),
        "move_items" => many("移動"),
        "delete_items" => many("削除"),
        "ripple_delete" => many("削除して詰める"),
        "paste_items" => "貼り付け".into(),
        "split_line" | "split_at" => "分割".into(),
        "replace_text" => "文字の置き換え".into(),
        "update_settings" | "set_end_lock" => "動画の設定を変更".into(),
        "update_character" => "キャラクターを変更".into(),
        "delete_character" => "キャラクターを削除".into(),
        "script_apply" => cmd["label"].as_str().unwrap_or("台本コードを反映").into(),
        "set_keyframe" | "delete_keyframe" | "keyframe_preset" => "キーフレームを変更".into(),
        "auto_expressions" => "表情の自動設定".into(),
        "template_apply" => "字幕デザインを適用".into(),
        "thumbnail_set" => "サムネイルを変更".into(),
        "relink" | "auto_relink" => "素材をつなぎ直し".into(),
        "marker_set" | "marker_delete" => "マーカーを変更".into(),
        "track_set" => "トラックを変更".into(),
        "group_items" => many("グループ化"),
        "ungroup_items" => many("グループ解除"),
        "color_items" => many("色分け"),
        "silence_cut" => "無音をカット".into(),
        "move_line" => "セリフの並べ替え".into(),
        "import_apply" => "台本を取り込み".into(),
        "mic_stop" => "マイク録音を追加".into(),
        _ => "変更".into(),
    }
}

fn templates_dir(d: &std::path::Path) -> PathBuf {
    d.join("project-templates")
}

fn safe_name(n: &str) -> String {
    let s: String = n.trim().chars().map(|c| if "\\/:*?\"<>|".contains(c) || c.is_control() { '_' } else { c }).take(60).collect();
    let s = s.trim_matches(['.', ' ']).to_string();
    if s.is_empty() { "無題".into() } else { s }
}

impl Engine {
    /// Locked lanes: refuse single edits, drop locked items from group edits.
    pub(super) fn guard_locked(&self, c: &str, cmd: &Value) -> Result<Option<Value>, String> {
        if !self.project.tracks.iter().any(|t| t.locked) {
            return Ok(None);
        }
        const MSG: &str = "ロックされたトラックのアイテムは変更できません。トラック名の横の鍵を外してください";
        let locked = |id: &str| self.project.item(id).is_some_and(|i| self.project.locked(i.layer));
        if EDIT_ONE.contains(&c) && cmd["id"].as_str().is_some_and(locked) || c == "update_item" && cmd["item"]["id"].as_str().is_some_and(locked) {
            return Err(MSG.into());
        }
        if EDIT_MANY.contains(&c) {
            if let Some(a) = cmd["ids"].as_array().filter(|a| !a.is_empty()) {
                let keep: Vec<&Value> = a.iter().filter(|v| !v.as_str().is_some_and(locked)).collect();
                if keep.is_empty() {
                    return Err(MSG.into());
                }
                if keep.len() < a.len() {
                    let mut c2 = cmd.clone();
                    c2["ids"] = json!(keep);
                    return Ok(Some(c2));
                }
            }
        }
        Ok(None)
    }

    fn jump(&mut self, target: usize) {
        while self.undo.len() > target {
            let Some((l, p)) = self.undo.pop() else { break };
            self.redo.push((l, std::mem::replace(&mut self.project, p)));
        }
        while self.undo.len() < target {
            let Some((l, p)) = self.redo.pop() else { break };
            self.undo.push((l, std::mem::replace(&mut self.project, p)));
        }
        self.dirty = true;
        self.mix_cache = None;
    }

    /// Append dialogue after the last line (or after `after`). Returns the new ids.
    fn append_lines(&mut self, list: &[textimport::Imported]) -> Vec<String> {
        let gap = self.project.settings.line_gap;
        let mut t = self.project.lines_end();
        if t > 0.0 {
            t += gap;
        }
        let mut ids = vec![];
        for l in list {
            let Some(ch) = self.project.character(&l.character) else { continue };
            let d = script::estimate_line_duration(&l.text, ch.voice.speed);
            let line = Line { character: l.character.clone(), text: l.text.clone(), reading: None, expression: l.expression, speed: None, pitch: None, volume: None, emphasis: vec![] };
            let it = Item::new(layers::LINE, t, d, ItemKind::Line(line));
            ids.push(it.id.clone());
            self.project.items.push(it);
            t += d + gap;
        }
        self.project.sort_items();
        ids
    }

    fn imported(&self, cmd: &Value) -> Result<Vec<textimport::Imported>, String> {
        let (text, ext) = match cmd["path"].as_str() {
            Some(p) => {
                let fp = std::path::Path::new(p);
                let b = std::fs::read(fp).map_err(|e| crate::files::friendly(fp, &e))?;
                if b.len() > 5_000_000 {
                    return Err("ファイルが大きすぎます（5MBまで）".into());
                }
                (textimport::decode(&b), fp.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default())
            }
            None => (cmd["text"].as_str().unwrap_or_default().to_string(), cmd["format"].as_str().unwrap_or("txt").to_string()),
        };
        let v = textimport::parse(&text, &ext, &self.project.characters);
        if v.is_empty() {
            return Err("取り込めるセリフがありませんでした".into());
        }
        Ok(v)
    }

    pub(super) fn handle_v3(&mut self, c: &str, cmd: &Value) -> Result<Value, String> {
        let s = |k: &str| cmd[k].as_str().map(String::from);
        let ids = |k: &str| -> Vec<String> { serde_json::from_value(cmd[k].clone()).unwrap_or_default() };
        match c {
            // ---------- history ----------
            "history" => {
                let mut v: Vec<&str> = vec!["開いたとき"];
                v.extend(self.undo.iter().map(|u| u.0.as_str()));
                v.extend(self.redo.iter().rev().map(|u| u.0.as_str()));
                Ok(json!({"history": v, "current": self.undo.len()}))
            }
            "history_jump" => {
                let n = cmd["index"].as_u64().ok_or("index が必要です")? as usize;
                self.jump(n.min(self.undo.len() + self.redo.len()));
                Ok(self.state())
            }
            // ---------- markers / tracks / groups ----------
            "marker_set" => {
                let id = s("id").filter(|i| !i.is_empty());
                let old = id.as_ref().and_then(|i| self.project.markers.iter().find(|m| &m.id == i)).cloned();
                let t = cmd["t"].as_f64().or(old.as_ref().map(|m| m.t)).filter(|t| t.is_finite()).ok_or("t が必要です")?;
                let m = Marker {
                    id: id.unwrap_or_else(|| uuid::Uuid::new_v4().to_string()),
                    t: t.max(0.0),
                    text: s("text").or(old.as_ref().map(|m| m.text.clone())).unwrap_or_default(),
                    color: serde_json::from_value(cmd["color"].clone()).ok().or(old.map(|m| m.color)).unwrap_or(Rgba(255, 180, 0, 255)),
                };
                self.checkpoint();
                let new_id = m.id.clone();
                self.project.markers.retain(|x| x.id != m.id);
                self.project.markers.push(m);
                self.project.clamp_to_bounds();
                let mut st = self.state();
                st["added"] = json!(new_id);
                Ok(st)
            }
            "marker_delete" => {
                let id = s("id").ok_or("id が必要です")?;
                self.checkpoint();
                self.project.markers.retain(|m| m.id != id);
                Ok(self.state())
            }
            "track_set" => {
                let t: Track = serde_json::from_value(cmd["track"].clone()).map_err(|e| e.to_string())?;
                self.checkpoint();
                self.project.tracks.retain(|x| x.layer != t.layer);
                if t != (Track { layer: t.layer, ..Default::default() }) {
                    self.project.tracks.push(t);
                    self.project.tracks.sort_by_key(|t| t.layer);
                }
                Ok(self.state())
            }
            "group_items" | "ungroup_items" | "color_items" => {
                let list = self.project.with_groups(&ids("ids"));
                if list.is_empty() || c == "group_items" && list.len() < 2 {
                    return Err("アイテムを2つ以上選んでください".into());
                }
                let color: Option<Rgba> = serde_json::from_value(cmd["color"].clone()).ok();
                self.checkpoint();
                let g = uuid::Uuid::new_v4().to_string();
                for it in self.project.items.iter_mut().filter(|i| list.contains(&i.id)) {
                    match c {
                        "group_items" => it.extra.group = Some(g.clone()),
                        "ungroup_items" => it.extra.group = None,
                        _ => it.extra.color = color,
                    }
                }
                Ok(self.state())
            }
            // ---------- script ----------
            "move_line" => {
                // reorder dialogue: the line is placed before `before` (null = at the end)
                let id = s("id").ok_or("id が必要です")?;
                let order: Vec<Item> = self.project.lines().into_iter().cloned().collect();
                let from = order.iter().position(|i| i.id == id).ok_or("セリフが見つかりません")?;
                let mut ids: Vec<String> = order.iter().map(|i| i.id.clone()).collect();
                ids.remove(from);
                let to = match s("before") {
                    Some(b) => ids.iter().position(|i| *i == b).ok_or("移動先が見つかりません")?,
                    None => ids.len(),
                };
                ids.insert(to, id);
                self.checkpoint();
                // the pauses stay where they are; short items over a line travel with it
                let gaps: Vec<f64> = order.windows(2).map(|w| w[1].start - w[0].end()).collect();
                let mut moved: Vec<(String, f64)> = vec![];
                let mut t = order[0].start;
                for (n, i) in ids.iter().enumerate() {
                    let k = order.iter().position(|o| o.id == *i).unwrap();
                    let o = &order[k];
                    let delta = t - o.start;
                    let next = order.get(k + 1).map_or(f64::INFINITY, |x| x.start);
                    for a in &self.project.items {
                        if matches!(a.kind, ItemKind::Telop { .. } | ItemKind::Se { .. } | ItemKind::Effect { .. } | ItemKind::Shape { .. }) && a.start >= o.start - 1e-6 && a.start < next - 1e-6 && !self.project.locked(a.layer) {
                            moved.push((a.id.clone(), a.start + delta));
                        }
                    }
                    moved.push((i.clone(), t));
                    t += o.duration + gaps.get(n).copied().unwrap_or(0.0);
                }
                for (i, t) in moved {
                    if let Some(it) = self.project.item_mut(&i) {
                        it.start = t.max(0.0);
                    }
                }
                self.project.sort_items();
                Ok(self.state())
            }
            "lint" => Ok(json!({"findings": review::lint(&self.project)})),
            "preflight" => Ok(json!({"findings": review::preflight(&self.project)})),
            "import_preview" => Ok(json!({"lines": self.imported(cmd)?})),
            "import_apply" => {
                let v = self.imported(cmd)?;
                self.checkpoint();
                if cmd["replace"].as_bool().unwrap_or(false) {
                    self.project.items.retain(|i| i.as_line().is_none());
                }
                let added = self.append_lines(&v);
                let w = if cmd["synth"].as_bool().unwrap_or(true) { self.synth_all() } else { vec![] };
                let mut st = self.state();
                st["added"] = json!(added);
                st["warnings"] = json!(w);
                Ok(st)
            }
            "script_merge" => {
                let diff: Vec<(String, String)> = serde_json::from_value(cmd["diff"].clone()).map_err(|e| e.to_string())?;
                let accepted: Vec<usize> = serde_json::from_value(cmd["accepted"].clone()).unwrap_or_default();
                let script = ai::merge(&diff, &accepted);
                let errors: Vec<String> = script::parse(&script).err().unwrap_or_default().iter().map(|e| e.to_string()).collect();
                Ok(json!({"script": script, "valid": errors.is_empty(), "errors": errors}))
            }
            // ---------- voice ----------
            "accent" => {
                // moras of a line with the automatic pitch (semitones), for the accent editor
                let reading = match s("id").and_then(|i| self.project.item(&i).and_then(|i| i.as_line().cloned())) {
                    Some(l) => kana::to_reading(l.reading.as_deref().filter(|r| !r.trim().is_empty()).unwrap_or(&l.text)),
                    None => kana::to_reading(&s("text").unwrap_or_default()),
                };
                let ms = kana::moras(&reading);
                let auto = voice::builtin::accent_preview(&ms);
                Ok(json!({"moras": ms.iter().zip(auto).map(|(m, p)| json!({"kana": m.kana, "pause": m.vowel == '_', "pitch": p})).collect::<Vec<_>>()}))
            }
            "listen" => {
                // speak lines [[character, text], …] without touching the project (`tune` for one line)
                let list: Vec<(String, String)> = serde_json::from_value(cmd["lines"].clone()).map_err(|e| e.to_string())?;
                let tune: Vec<MoraTune> = serde_json::from_value(cmd["tune"].clone()).unwrap_or_default();
                let base = s("id").and_then(|i| self.project.item(&i).and_then(|i| i.as_line().cloned()));
                let mut out: Vec<f32> = vec![];
                for (ch, text) in list.iter().take(12) {
                    let ch = self.project.character(ch).cloned().unwrap_or_else(Character::preset_a);
                    let mut line = base.clone().unwrap_or(Line { character: ch.id.clone(), text: String::new(), reading: None, expression: guess_expression(text), speed: None, pitch: None, volume: None, emphasis: vec![] });
                    line.text = text.clone();
                    let v = voice::synth_line_tuned(&self.config.engines, &ch, &line, &tune)?;
                    out.extend(v.clip.resample(audio::MIX_RATE).samples);
                    out.extend(std::iter::repeat_n(0.0, audio::MIX_RATE as usize / 4));
                }
                if out.is_empty() {
                    return Err("聞くセリフがありません".into());
                }
                let d = out.len() as f64 / audio::MIX_RATE as f64;
                self.player.play(Arc::new((out.clone(), out)), audio::MIX_RATE, 0.0)?;
                Ok(json!({"duration": d}))
            }
            // ---------- built-in sounds ----------
            "builtin_sounds" => {
                let l = |k: &str, v: &[(&str, &str, &str)]| v.iter().map(|(id, n, u)| json!({"path": format!("{}{k}/{id}", sfx::PREFIX), "name": n, "use": u})).collect::<Vec<_>>();
                Ok(json!({"se": l("se", sfx::SE), "bgm": l("bgm", sfx::BGM)}))
            }
            "preview_sound" => {
                let c = sfx::load(&s("path").unwrap_or_default()).ok_or("内蔵の音ではありません")?;
                let v = c.resample(audio::MIX_RATE).samples;
                self.player.play(Arc::new((v.clone(), v)), audio::MIX_RATE, 0.0)?;
                Ok(json!({"duration": c.duration()}))
            }
            "waveform" | "silence_find" => self.prepare_v3(c, cmd)?(),
            "silence_cut" => {
                // remove item-local ranges from a video clip and close the gaps
                let id = s("id").ok_or("id が必要です")?;
                let it = self.project.item(&id).cloned().ok_or("アイテムが見つかりません")?;
                let ItemKind::Video { trim, speed, .. } = it.kind else { return Err("動画クリップを選んでください".into()) };
                let mut cut: Vec<(f64, f64)> = serde_json::from_value(cmd["ranges"].clone()).map_err(|e| e.to_string())?;
                cut.retain(|r| r.0.is_finite() && r.1.is_finite());
                cut.iter_mut().for_each(|r| *r = (r.0.max(0.0), r.1.min(it.duration)));
                cut.retain(|r| r.1 - r.0 > 0.05);
                cut.sort_by(|a, b| a.0.total_cmp(&b.0));
                let mut keep = vec![];
                let mut t = 0.0;
                for (a, b) in &cut {
                    if a - t > 0.05 {
                        keep.push((t, *a));
                    }
                    t = t.max(*b);
                }
                if it.duration - t > 0.05 {
                    keep.push((t, it.duration));
                }
                if cut.is_empty() || keep.is_empty() {
                    return Err("カットできる無音がありません".into());
                }
                self.checkpoint();
                self.project.items.retain(|i| i.id != id);
                let mut at = it.start;
                let n = keep.len();
                for (k, (a, b)) in keep.into_iter().enumerate() {
                    let mut p = it.clone();
                    if k > 0 {
                        p.id = uuid::Uuid::new_v4().to_string();
                        p.anim_in = Anim::None;
                    }
                    if k + 1 < n {
                        p.anim_out = Anim::None;
                    }
                    p.start = at;
                    p.duration = b - a;
                    p.keyframes.retain(|kf| kf.t >= a && kf.t <= b);
                    p.keyframes.iter_mut().for_each(|kf| kf.t -= a);
                    if let ItemKind::Video { trim: tr, .. } = &mut p.kind {
                        *tr = trim + a * speed as f64;
                    }
                    p.sanitize();
                    at += p.duration;
                    self.project.items.push(p);
                }
                // later items on the clip's own lane always close up; `ripple` moves every lane
                let (removed, ripple) = (it.end() - at, cmd["ripple"].as_bool().unwrap_or(false));
                for o in 0..self.project.items.len() {
                    let (layer, start) = (self.project.items[o].layer, self.project.items[o].start);
                    if start >= it.end() - 1e-6 && (ripple || layer == it.layer) && !self.project.locked(layer) {
                        self.project.items[o].start = (start - removed).max(0.0);
                    }
                }
                self.project.sort_items();
                self.project.fit_spanning_items();
                let mut st = self.state();
                st["removed"] = json!(removed);
                st["pieces"] = json!(n);
                Ok(st)
            }
            // ---------- microphone ----------
            "mic_start" => {
                crate::recorder::mic_start()?;
                Ok(json!({}))
            }
            "mic_status" => Ok(match crate::recorder::mic_status() {
                Some((t, l)) => json!({"available": true, "recording": true, "seconds": t, "level": l}),
                None => json!({"available": crate::recorder::mic_available(), "recording": false}),
            }),
            "mic_stop" => {
                if cmd["discard"].as_bool().unwrap_or(false) {
                    crate::recorder::mic_stop(None)?;
                    return Ok(self.state());
                }
                // next to the project when it is saved, else in the app's own folder
                let dir = self.path.as_ref().and_then(|p| std::path::Path::new(p).parent().map(|d| d.join("録音"))).unwrap_or_else(|| self.data_dir.join("recordings"));
                std::fs::create_dir_all(&dir).map_err(|e| crate::files::friendly(&dir, &e))?;
                let path = dir.join(format!("voice_{}.wav", now()));
                let d = crate::recorder::mic_stop(Some(&path))?;
                self.checkpoint();
                let mut it = Item::new(layers::SE, cmd["at"].as_f64().unwrap_or(0.0).max(0.0), d.max(0.1), ItemKind::Se { path: path.to_string_lossy().into(), volume: 1.0 });
                it.extra.denoise = 0.5;
                let id = it.id.clone();
                self.project.items.push(it);
                self.project.sort_items();
                let mut st = self.state();
                st["added"] = json!(id);
                Ok(st)
            }
            // ---------- packages and project templates ----------
            "package_save" => {
                let path = s("path").ok_or("path が必要です")?;
                let (n, missing) = package::save(&self.project, std::path::Path::new(&path))?;
                Ok(json!({"path": path, "files": n, "missing": missing}))
            }
            "package_open" => {
                let path = s("path").ok_or("path が必要です")?;
                let into = s("into").map(PathBuf::from).unwrap_or_else(|| self.data_dir.join("packages"));
                let p = package::open(std::path::Path::new(&path), &into)?;
                self.open(&p.to_string_lossy())?;
                Ok(self.state())
            }
            "project_templates" => {
                let mut v = vec![];
                for (id, name, about) in GENRES {
                    v.push(json!({"id": id, "name": name, "about": about, "user": false}));
                }
                if let Ok(rd) = std::fs::read_dir(templates_dir(&self.data_dir)) {
                    let mut u: Vec<String> = rd.flatten().filter(|e| e.path().extension().is_some_and(|x| x == "ykproj")).filter_map(|e| e.path().file_stem().map(|s| s.to_string_lossy().to_string())).collect();
                    u.sort();
                    v.extend(u.into_iter().map(|n| json!({"id": format!("user:{n}"), "name": n, "about": "自分で保存したテンプレート", "user": true})));
                }
                Ok(json!({"templates": v}))
            }
            "project_template_save" => {
                let name = safe_name(&s("name").filter(|n| !n.trim().is_empty()).ok_or("テンプレート名を入力してください")?);
                let mut p = self.project.clone();
                p.ai_history.clear();
                p.markers.clear();
                if !cmd["content"].as_bool().unwrap_or(false) {
                    // look and characters only
                    p.items.clear();
                    p.thumbnail = None;
                }
                let d = templates_dir(&self.data_dir);
                std::fs::create_dir_all(&d).map_err(|e| crate::files::friendly(&d, &e))?;
                crate::files::atomic_write(&d.join(format!("{name}.ykproj")), &serde_json::to_vec_pretty(&p).map_err(|e| e.to_string())?, None, 0)?;
                Ok(json!({"id": format!("user:{name}")}))
            }
            "project_template_delete" => {
                let id = s("id").unwrap_or_default();
                let name = safe_name(id.strip_prefix("user:").ok_or("自分で保存したテンプレートだけ削除できます")?);
                let _ = std::fs::remove_file(templates_dir(&self.data_dir).join(format!("{name}.ykproj")));
                Ok(json!({}))
            }
            // ---------- bundle export ----------
            "export_bundle" => {
                // everything for one upload into a folder; the videos go through the queue
                let dir = PathBuf::from(s("dir").ok_or("dir が必要です")?);
                let opt: ExportOptions = serde_json::from_value(cmd["options"].clone()).unwrap_or_default();
                let parts = ids("parts");
                let has = |k: &str| parts.iter().any(|p| p == k);
                std::fs::create_dir_all(&dir).map_err(|e| crate::files::friendly(&dir, &e))?;
                let name = safe_name(&self.project.name);
                let file = |suffix: &str| dir.join(format!("{name}{suffix}"));
                let mut made = vec![];
                let put = |p: PathBuf, text: String, made: &mut Vec<String>| -> Result<(), String> {
                    std::fs::write(&p, text).map_err(|e| crate::files::friendly(&p, &e))?;
                    made.push(p.to_string_lossy().to_string());
                    Ok(())
                };
                let w = self.synth_all();
                if has("srt") {
                    put(file(".srt"), export::srt(&self.project), &mut made)?;
                }
                if has("chapters") {
                    put(file("_チャプター.txt"), export::youtube_chapters(&self.project), &mut made)?;
                }
                if has("script") {
                    put(file("_台本.ykscript"), script::to_script(&self.project), &mut made)?;
                }
                if has("thumbnail") {
                    let spec = self.handle_ext("thumbnail_get", &json!({}))?["thumbnail"].clone();
                    let p = file("_サムネイル.png");
                    self.handle_ext("thumbnail_render", &json!({"path": p.to_string_lossy(), "thumbnail": spec}))?;
                    made.push(p.to_string_lossy().to_string());
                }
                let mut queued = vec![];
                for (key, suffix, vertical, format) in [("video", ".mp4", false, ""), ("vertical", "_縦.mp4", true, ""), ("audio", ".wav", false, "audio")] {
                    if has(key) {
                        let o = ExportOptions { path: file(suffix).to_string_lossy().into(), vertical, format: format.into(), write_srt: false, write_chapters: false, start: None, end: None, ..opt.clone() };
                        queued.push(self.handle_ext("export_enqueue", &json!({"options": o}))?["id"].clone());
                    }
                }
                Ok(json!({"files": made, "queued": queued, "warnings": w}))
            }
            // ---------- app update ----------
            "update_begin" => {
                self.config.pending_update = s("version");
                self.save_config();
                Ok(json!({}))
            }
            "update_result" => {
                // after a restart: did the update that was started arrive?
                let cur = s("current").unwrap_or_else(|| env!("CARGO_PKG_VERSION").into());
                let Some(want) = self.config.pending_update.take() else { return Ok(json!({"status": "none"})) };
                self.save_config();
                Ok(json!({"status": if crate::update::newer(&want, &cur) { "failed" } else { "done" }, "wanted": want, "current": cur}))
            }
            "ai_direct" | "ai_variants" | "ai_review" => self.prepare_v3(c, cmd)?(),
            "ai_progress" => Ok(serde_json::to_value(ai::progress()).unwrap()),
            "ai_cancel" => {
                ai::cancel();
                Ok(json!({}))
            }
            _ => Err(format!("unknown command: {c}")),
        }
    }

    /// Slow v3 jobs: gathered under the lock, run without it.
    pub(super) fn prepare_v3(&self, c: &str, cmd: &Value) -> Result<Box<dyn FnOnce() -> Result<Value, String> + Send>, String> {
        let s = |k: &str| cmd[k].as_str().map(String::from);
        let cfg = self.config.ai.clone();
        match c {
            "waveform" => {
                let n = cmd["n"].as_u64().unwrap_or(400) as usize;
                let it = self.project.item(&s("id").unwrap_or_default()).cloned().ok_or("アイテムが見つかりません")?;
                let voice = self.voices.get(&it.id).map(|v| v.voiced.clip.clone());
                Ok(Box::new(move || {
                    let (d, ex) = (it.duration, &it.extra);
                    let peaks = match &it.kind {
                        ItemKind::Line(_) => audiofx::peaks(&voice.ok_or("音声がまだありません")?, d, n, false),
                        ItemKind::Bgm { path, .. } => audiofx::peaks(&audiofx::process(&audio::load_audio_file(path)?, &Extra { trim: ex.trim, ..Default::default() }, 0.0), d, n, true),
                        ItemKind::Se { path, .. } => audiofx::peaks(&audiofx::process(&audio::load_audio_file(path)?, &Extra { trim: ex.trim, ..Default::default() }, 0.0), d, n, false),
                        ItemKind::Video { path, trim, speed, .. } => audiofx::peaks(&crate::video::clip_audio(path, *trim, *speed, d).ok_or("この動画には音がありません")?, d, n, false),
                        _ => return Err("音のないアイテムです".into()),
                    };
                    Ok(json!({"peaks": peaks}))
                }))
            }
            "silence_find" => {
                let it = self.project.item(&s("id").unwrap_or_default()).cloned().ok_or("アイテムが見つかりません")?;
                let ItemKind::Video { path, trim, speed, .. } = it.kind.clone() else { return Err("動画クリップを選んでください".into()) };
                let db = cmd["db"].as_f64().unwrap_or(-35.0).clamp(-80.0, -5.0) as f32;
                let min = cmd["min"].as_f64().unwrap_or(0.6).clamp(0.1, 30.0);
                Ok(Box::new(move || {
                    let clip = crate::video::clip_audio(&path, trim, speed, it.duration).ok_or("この動画には音がありません")?;
                    let r: Vec<(f64, f64)> = audiofx::silences(&clip, db, min, 0.12).into_iter().map(|(a, b)| (a, b.min(it.duration))).filter(|(a, b)| b > a).collect();
                    let total: f64 = r.iter().map(|r| r.1 - r.0).sum();
                    Ok(json!({"ranges": r, "total": total}))
                }))
            }
            "ai_direct" => {
                let current = script::to_script(&self.project);
                if self.project.lines().is_empty() {
                    return Err("先にセリフを入れてください".into());
                }
                let wish = s("instruction").unwrap_or_default();
                let msg = format!(
                    "この動画のセリフは一字も変えずに、演出だけを一本まるごと付けてください。\n\
                     - 各セリフの表情（場面に合わせて変化を付ける）と emphasis\n\
                     - 話題の切れ目に @scene（transition は雰囲気に合わせて選ぶ）\n\
                     - 要点に @telop、比較や数字に @shape（表・棒グラフなど）\n\
                     - 盛り上がる所に内蔵の @se、全体に合う内蔵の @bgm\n\
                     - @effect は控えめに\n\
                     セリフの文章・順番・話者は絶対に変えないでください。すでにある演出で良いものは残してください。{}",
                    if wish.trim().is_empty() { String::new() } else { format!("\n希望: {wish}") }
                );
                let opt = ai::AiOptions { assets: self.asset_files(), ..Default::default() };
                let title = self.project.name.clone();
                Ok(Box::new(move || {
                    let _job = ai::Job::begin()?;
                    let r = ai::co_create_ex(&cfg, &[], &current, &msg, &opt, &ai::call_claude)?;
                    if let Some(sc) = &r.script {
                        if !ai::same_dialogue(&current, sc) {
                            return Err("AI がセリフまで変えてしまったため、結果を捨てました。もう一度試してください".into());
                        }
                    }
                    let mut v = serde_json::to_value(r).unwrap();
                    v["title"] = json!(title);
                    Ok(v)
                }))
            }
            "ai_variants" => {
                let ending = s("part").as_deref() == Some("ending");
                let (current, map) = script::to_script_map(&self.project);
                let range = ai::passage(&self.project, &map, current.lines().count(), ending).ok_or("先にセリフを入れてください")?;
                let wish = s("instruction").unwrap_or_default();
                Ok(Box::new(move || {
                    let _job = ai::Job::begin()?;
                    Ok(json!({"variants": ai::variants(&cfg, &current, range, ending, &wish, &ai::call_claude)?}))
                }))
            }
            "ai_review" => {
                let (current, map) = script::to_script_map(&self.project);
                if self.project.lines().is_empty() {
                    return Err("先にセリフを入れてください".into());
                }
                // script line → item
                let mut at: Vec<(usize, String, f64)> = self.project.items.iter().filter_map(|i| map.get(&i.id).map(|l| (*l, i.id.clone(), i.start))).collect();
                at.sort_by_key(|a| a.0);
                Ok(Box::new(move || {
                    let _job = ai::Job::begin()?;
                    let v = ai::review(&cfg, &current, &ai::call_claude)?;
                    let out: Vec<Value> = v
                        .into_iter()
                        .map(|(line, level, message, suggestion)| {
                            let hit = at.iter().rev().find(|a| a.0 <= line).or(at.first());
                            json!({"level": level, "message": message, "suggestion": suggestion, "t": hit.map_or(0.0, |h| h.2), "id": hit.map(|h| h.1.clone())})
                        })
                        .collect();
                    Ok(json!({"findings": out}))
                }))
            }
            _ => Err(format!("unknown command: {c}")),
        }
    }

    /// Project for `new_project`: genre or user template.
    pub(super) fn from_template(&self, id: &str) -> Result<Project, String> {
        let Some(name) = id.strip_prefix("user:") else { return Ok(template(id)) };
        let f = templates_dir(&self.data_dir).join(format!("{}.ykproj", safe_name(name)));
        let b = std::fs::read(&f).map_err(|e| crate::files::friendly(&f, &e))?;
        let mut p: Project = serde_json::from_slice(&b).map_err(|e| format!("テンプレートを読めません: {e}"))?;
        p.id = uuid::Uuid::new_v4().to_string();
        for i in p.items.iter_mut() {
            i.id = uuid::Uuid::new_v4().to_string();
            i.sanitize();
        }
        Ok(p)
    }
}

/// Built-in project templates (id, name, about).
pub const GENRES: &[(&str, &str, &str)] = &[
    ("explainer", "解説", "2人の掛け合いで説明する定番の形"),
    ("game", "ゲーム実況", "録画を大きく、立ち絵は小さく。背景は緑"),
    ("chat", "雑談", "明るい背景でのんびり話す"),
    ("short", "ショート", "縦長・大きな字幕・速いテンポ"),
    ("news", "ニュース", "報道番組風の字幕と背景"),
    ("ranking", "ランキング", "順位ごとの場面と効果音つきのひな形"),
    ("story", "物語・考察", "暗めの背景と静かなBGM"),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn eng() -> (Engine, tempfile::TempDir) {
        let d = tempfile::tempdir().unwrap();
        let mut e = Engine::new(d.path().to_path_buf());
        e.config.engines.bouyomi_addr = "127.0.0.1:1".into();
        e.config.engines.bouyomi_autostart = false;
        e.project.characters.iter_mut().for_each(|c| c.voice.engine = VoiceEngineKind::Builtin);
        (e, d)
    }
    fn call(e: &mut Engine, v: Value) -> Value {
        e.handle(&v).unwrap()
    }
    fn say(e: &mut Engine, c: &str, t: &str) -> String {
        call(e, json!({"cmd":"add_line","character":c,"text":t,"synth":false}))["added"].as_str().unwrap().into()
    }

    #[test]
    fn history_labels_and_jump() {
        let (mut e, _d) = eng();
        say(&mut e, "reimu", "いち");
        say(&mut e, "marisa", "に");
        let after = e.project.clone();
        let h = call(&mut e, json!({"cmd":"history"}));
        assert_eq!(h["current"], 2);
        assert!(h["history"][1].as_str().unwrap().contains("いち"));
        call(&mut e, json!({"cmd":"history_jump","index":0}));
        assert!(e.project.items.is_empty());
        assert_eq!(call(&mut e, json!({"cmd":"history"}))["history"], h["history"]);
        call(&mut e, json!({"cmd":"history_jump","index":2}));
        assert_eq!(e.project, after);
    }

    #[test]
    fn locks_groups_and_colors() {
        let (mut e, _d) = eng();
        let a = say(&mut e, "reimu", "いち");
        let b = say(&mut e, "marisa", "に");
        let t = Item::new(layers::TELOP, 1.0, 1.0, ItemKind::Telop { text: "T".into(), style: TelopStyle::default() });
        let tid = t.id.clone();
        e.project.items.push(t);
        call(&mut e, json!({"cmd":"group_items","ids":[b, tid]}));
        let (b0, t0) = (e.project.item(&b).unwrap().start, 1.0);
        // dragging one member moves the group
        call(&mut e, json!({"cmd":"move_item","id":tid,"start":3.0}));
        assert!((e.project.item(&b).unwrap().start - (b0 + 3.0 - t0)).abs() < 1e-9);
        call(&mut e, json!({"cmd":"color_items","ids":[a],"color":[1,2,3,255]}));
        assert_eq!(e.project.item(&a).unwrap().extra.color, Some(Rgba(1, 2, 3, 255)));
        call(&mut e, json!({"cmd":"track_set","track":{"layer":layers::TELOP,"locked":true}}));
        assert!(e.handle(&json!({"cmd":"move_item","id":tid,"start":0.0})).unwrap_err().contains("ロック"));
        call(&mut e, json!({"cmd":"delete_items","ids":[a, tid]}));
        assert!(e.project.item(&a).is_none() && e.project.item(&tid).is_some());
        // back to default removes the entry
        call(&mut e, json!({"cmd":"track_set","track":{"layer":layers::TELOP}}));
        assert!(e.project.tracks.is_empty());
    }

    #[test]
    fn markers_and_reorder() {
        let (mut e, _d) = eng();
        let a = say(&mut e, "reimu", "いち");
        let b = say(&mut e, "marisa", "ににに");
        let c = say(&mut e, "reimu", "さんさんさん");
        let id = call(&mut e, json!({"cmd":"marker_set","t":1.0,"text":"ここ"}))["added"].clone();
        call(&mut e, json!({"cmd":"marker_set","id":id,"text":"直す"}));
        assert_eq!((e.project.markers.len(), e.project.markers[0].text.as_str(), e.project.markers[0].t), (1, "直す", 1.0));
        let end = e.project.lines_end();
        let mut se = Item::new(layers::SE, e.project.item(&c).unwrap().start + 0.1, 0.2, ItemKind::Se { path: "builtin:se/pon".into(), volume: 1.0 });
        se.id = "se".into();
        e.project.items.push(se);
        call(&mut e, json!({"cmd":"move_line","id":c,"before":a}));
        let order: Vec<String> = e.project.lines().iter().map(|i| i.id.clone()).collect();
        assert_eq!(order, [c.clone(), a, b]);
        assert!((e.project.lines_end() - end).abs() < 1e-6);
        assert!((e.project.item("se").unwrap().start - 0.1).abs() < 1e-9);
        // the script keeps what it cannot express
        let sc = script::to_script(&e.project);
        call(&mut e, json!({"cmd":"script_apply","script":sc}));
        assert_eq!(e.project.markers.len(), 1);
    }

    #[test]
    fn silence_cut_closes_gaps() {
        let (mut e, _d) = eng();
        e.project.items.clear();
        let v = Item::new(layers::VIDEO, 1.0, 10.0, ItemKind::Video { path: "x.mp4".into(), x: 0.5, y: 0.5, scale: 0.5, trim: 2.0, speed: 2.0, volume: 1.0 });
        let id = v.id.clone();
        e.project.items.push(v);
        let r = call(&mut e, json!({"cmd":"silence_cut","id":id,"ranges":[[2.0,4.0],[8.0,20.0]]}));
        assert_eq!(r["pieces"], 2);
        let p: Vec<(f64, f64, f64)> = e.project.items.iter().map(|i| (i.start, i.duration, match i.kind { ItemKind::Video { trim, .. } => trim, _ => 0.0 })).collect();
        assert_eq!(p, [(1.0, 2.0, 2.0), (3.0, 4.0, 10.0)]);
        assert!(e.handle(&json!({"cmd":"silence_cut","id":id,"ranges":[]})).is_err());
    }

    #[test]
    fn templates_import_accent_and_package() {
        let (mut e, d) = eng();
        for (id, ..) in GENRES {
            call(&mut e, json!({"cmd":"new_project","template":id}));
            assert!(e.project.characters.len() >= 2, "{id}");
            assert!(crate::files::missing(&e.project).is_empty(), "{id}");
            assert!(script::parse(&script::to_script(&e.project)).is_ok(), "{id}");
        }
        e.project.name = "型".into();
        call(&mut e, json!({"cmd":"project_template_save","name":"自分/の型"}));
        let l = call(&mut e, json!({"cmd":"project_templates"}));
        let u = l["templates"].as_array().unwrap().last().unwrap().clone();
        assert_eq!(u["id"], "user:自分_の型");
        call(&mut e, json!({"cmd":"new_project","template":u["id"]}));
        assert_eq!(e.project.name, "型");
        call(&mut e, json!({"cmd":"project_template_delete","id":u["id"]}));
        assert!(e.handle(&json!({"cmd":"new_project","template":u["id"]})).is_err());
        let r = call(&mut e, json!({"cmd":"import_apply","text":"やあ\nうん","synth":false}));
        assert_eq!(r["added"].as_array().unwrap().len(), 2);
        let a = call(&mut e, json!({"cmd":"accent","text":"こんにちは"}));
        assert_eq!(a["moras"].as_array().unwrap().len(), 5);
        let f = d.path().join("p.ykpack");
        call(&mut e, json!({"cmd":"package_save","path":f.to_string_lossy()}));
        call(&mut e, json!({"cmd":"package_open","path":f.to_string_lossy()}));
        assert_eq!(e.project.lines().len(), 2);
    }

    #[test]
    fn bundle_and_update_flow() {
        let (mut e, d) = eng();
        say(&mut e, "reimu", "いち");
        let r = call(&mut e, json!({"cmd":"export_bundle","dir":d.path().join("out").to_string_lossy(),"parts":["srt","chapters","thumbnail","script"]}));
        assert_eq!(r["files"].as_array().unwrap().len(), 4);
        for f in r["files"].as_array().unwrap() {
            assert!(std::path::Path::new(f.as_str().unwrap()).exists());
        }
        assert_eq!(call(&mut e, json!({"cmd":"update_result","current":"3.0.0"}))["status"], "none");
        call(&mut e, json!({"cmd":"update_begin","version":"3.0.1"}));
        assert_eq!(call(&mut e, json!({"cmd":"update_result","current":"3.0.0"}))["status"], "failed");
        assert_eq!(call(&mut e, json!({"cmd":"update_result","current":"3.0.0"}))["status"], "none");
        call(&mut e, json!({"cmd":"update_begin","version":"3.0.1"}));
        assert_eq!(call(&mut e, json!({"cmd":"update_result","current":"3.0.1"}))["status"], "done");
    }

    #[test]
    fn old_project_is_backed_up_and_newer_is_refused() {
        let (mut e, d) = eng();
        let mut v = serde_json::to_value(&e.project).unwrap();
        v["format_version"] = json!(1);
        let f = d.path().join("old.ykproj");
        std::fs::write(&f, v.to_string()).unwrap();
        call(&mut e, json!({"cmd":"open","path":f.to_string_lossy()}));
        assert_eq!(e.project.format_version, PROJECT_FORMAT_VERSION);
        let b = call(&mut e, json!({"cmd":"backups"}));
        assert!(b["backups"].as_array().unwrap().iter().any(|p| p.as_str().unwrap().contains("v1")));
        v["format_version"] = json!(PROJECT_FORMAT_VERSION + 1);
        std::fs::write(&f, v.to_string()).unwrap();
        assert!(e.handle(&json!({"cmd":"open","path":f.to_string_lossy()})).unwrap_err().contains("新しい"));
    }

    #[test]
    fn mute_solo_and_hidden_tracks() {
        let (mut e, _d) = eng();
        e.project.items.push(Item::new(layers::SE, 0.0, 1.0, ItemKind::Se { path: "builtin:se/don".into(), volume: 1.0 }));
        e.project.items.push(Item::new(layers::TELOP, 0.0, 1.0, ItemKind::Telop { text: "見える".into(), style: TelopStyle::default() }));
        let loud = |e: &mut Engine| e.mix().0.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(loud(&mut e) > 0.01);
        call(&mut e, json!({"cmd":"track_set","track":{"layer":layers::SE,"muted":true}}));
        assert!(loud(&mut e) < 1e-4);
        call(&mut e, json!({"cmd":"track_set","track":{"layer":layers::SE}}));
        call(&mut e, json!({"cmd":"track_set","track":{"layer":layers::LINE,"solo":true}}));
        assert!(loud(&mut e) < 1e-4);
        let a = e.render_rgba(0.5, 160, 90);
        call(&mut e, json!({"cmd":"track_set","track":{"layer":layers::TELOP,"hidden":true}}));
        let b = e.render_rgba(0.5, 160, 90);
        if e.renderer.fonts.main.is_some() {
            assert_ne!(a, b);
        }
    }
}
