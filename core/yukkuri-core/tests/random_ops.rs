//! Randomized operation testing (fuzz-style) against the engine's command interface.
//!
//! Runs `YK_FUZZ_OPS` random commands (default 20 000) per seed and checks invariants after
//! every step. Reproduce a failure with `YK_FUZZ_SEED=<seed> YK_FUZZ_OPS=<n>`.

use serde_json::{json, Value};
use std::panic::{catch_unwind, AssertUnwindSafe};
use yukkuri_core::engine::Engine;
use yukkuri_core::model::*;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        if n == 0 {
            0
        } else {
            self.next() % n
        }
    }
    fn f(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (self.next() as f64 / u64::MAX as f64) * (hi - lo)
    }
    fn chance(&mut self, p: f64) -> bool {
        self.f(0.0, 1.0) < p
    }
    fn pick<'a, T>(&mut self, v: &'a [T]) -> Option<&'a T> {
        if v.is_empty() {
            None
        } else {
            Some(&v[self.below(v.len() as u64) as usize])
        }
    }
}

const PIECES: &[&str] = &[
    "ゆっくり", "霊夢", "魔理沙", "量子", "コンピュータ", "だぜ", "！", "？", "、", "。", "123", "3.14", "AI", "ABC", "x", " ", "　",
    "{漢字|かんじ}", "{壊れ", "|", "}", "\\n", "😀", "ｶﾀｶﾅ", "ー", "っ", "〜", "%", "&", "\"", "'", "\\", "#", "@wait", ":", "：", "ん", "ゔ", "ぁぃぅ",
    "とても長いセリフとても長いセリフとても長いセリフとても長いセリフ",
];

fn text(r: &mut Rng) -> String {
    let n = 1 + r.below(6);
    (0..n).map(|_| *r.pick(PIECES).unwrap()).collect()
}

fn ids(e: &Engine) -> Vec<String> {
    e.project.items.iter().map(|i| i.id.clone()).collect()
}

fn line_ids(e: &Engine) -> Vec<String> {
    e.project.items.iter().filter(|i| i.as_line().is_some()).map(|i| i.id.clone()).collect()
}

fn random_item(r: &mut Rng, e: &Engine) -> Value {
    let chars: Vec<String> = e.project.characters.iter().map(|c| c.id.clone()).collect();
    let t = r.f(0.0, 30.0);
    let (layer, kind) = match r.below(9) {
        8 => (layers::SHAPE, json!({"type":"shape","shape": *r.pick(&["arrow","bubble","frame","circle","table","bar_chart","countdown"]).unwrap(),"x":r.f(-3.0,4.0),"y":r.f(-1.0,2.0),"w":r.f(-0.5,5.0),"h":r.f(-0.5,2.0),"color":[200,30,60,255],"fill":[255,255,255,r.below(256)],"text": if r.chance(0.5) { "A|B\n1|2\nx=3\ny=5".to_string() } else { text(r) }})),
        7 => (layers::EFFECT, json!({"type":"effect","effect": *r.pick(&["shake","zoom","focus_lines","flash","blur","grayscale","sepia","warm","cool","vignette","glitch","rain","snow","confetti","sparkle","old_film"]).unwrap(),"strength":r.f(-0.5,1.5)})),
        0 => (layers::TELOP, json!({"type":"telop","text":text(r),"style":TelopStyle::default()})),
        1 => (layers::IMAGE, json!({"type":"image","path":"/nonexistent/img.png","x":r.f(-0.5,1.5),"y":r.f(-0.5,1.5),"scale":r.f(0.0,2.0)})),
        2 => (layers::SCENE, json!({"type":"scene","title":text(r),"transition": *r.pick(&["slide_left","fade","wipe","circle","zoom","mosaic","page"]).unwrap()})),
        3 => (layers::BGM, json!({"type":"bgm","path":"/nonexistent/bgm.mp3","volume":r.f(0.0,2.0)})),
        4 => (layers::VIDEO, json!({"type":"video","path":"/nonexistent/v.mp4","x":0.5,"y":0.5,"scale":r.f(0.0,1.5),"trim":r.f(0.0,10.0),"speed":r.f(0.25,4.0),"volume":1.0})),
        5 => (layers::SCENE, json!({"type":"visibility","character": r.pick(&chars).cloned().unwrap_or_default(),"visible": r.chance(0.5)})),
        _ => (layers::BACKGROUND, json!({"type":"background","background":{"type":"color","color":[r.below(256),r.below(256),r.below(256),255]}})),
    };
    json!({"id":"","layer":layer,"start":t,"duration":r.f(0.05,8.0),"anim_in":"pop","anim_out":"fade","kind":kind})
}

fn random_extra(r: &mut Rng) -> Value {
    json!({"fade_in": r.f(-1.0,5.0),"fade_out": r.f(-1.0,5.0),"volume_to": if r.chance(0.5) { json!(r.f(-1.0,5.0)) } else { Value::Null },
        "echo": r.f(-0.5,1.5),"phone": r.f(-0.5,1.5),"denoise": r.f(-0.5,1.5),"trim": r.f(-2.0,5.0),"limit": r.chance(0.5),
        "crop": [r.f(-0.5,1.5),r.f(0.0,1.0),r.f(0.0,1.0),r.f(0.0,1.0)],
        "chroma": if r.chance(0.3) { json!({"color":[0,255,0,255],"tolerance": r.f(-1.0,2.0)}) } else { Value::Null },
        "text_anim": *r.pick(&["none","typewriter","bounce","wave","glow"]).unwrap(),
        "tune": (0..r.below(6)).map(|_| json!({"pitch": r.f(-30.0,30.0),"len": if r.chance(0.05) { r.f(-1.0,9.0) } else { r.f(0.3,1.5) }})).collect::<Vec<_>>(),
        "group": if r.chance(0.3) { json!("g") } else { Value::Null }})
}

/// One random command. Errors from the engine are fine (they must just not corrupt state).
fn step(r: &mut Rng, e: &mut Engine, history: &mut usize) -> String {
    let chars: Vec<String> = e.project.characters.iter().map(|c| c.id.clone()).collect();
    let all = ids(e);
    let lines = line_ids(e);
    let exprs = ["normal", "happy", "angry", "sad", "surprised", "smug", "???"];
    // keep projects at a realistic size (a long video has a few hundred items at most)
    if all.len() > 80 {
        let drop: Vec<String> = all.iter().filter(|_| r.chance(0.5)).cloned().collect();
        let _ = e.handle(&json!({"cmd":"delete_items","ids":drop,"ripple":false}));
        return "trim".into();
    }
    let roll = r.below(175);
    let cmd = match roll {
        0..=24 => json!({"cmd":"add_line","character": r.pick(&chars).cloned().unwrap_or("nobody".into()),"text":text(r),"expression":exprs[r.below(7) as usize],"synth":false,
                         "after": if r.chance(0.3) { r.pick(&lines).cloned() } else { None }}),
        25..=34 => {
            let Some(id) = r.pick(&all).cloned() else { return "skip".into() };
            let mut it = serde_json::to_value(e.project.item(&id).unwrap()).unwrap();
            match r.below(6) {
                5 => it["extra"] = random_extra(r),
                0 => it["start"] = json!(r.f(-5.0, 60.0)),
                1 => it["duration"] = json!(r.f(-1.0, 20.0)),
                2 => it["layer"] = json!(r.below(10)),
                3 => {
                    if it["kind"]["type"] == "line" {
                        it["kind"]["text"] = json!(text(r));
                        it["kind"]["speed"] = json!(r.below(400));
                    }
                }
                _ => it["anim_in"] = json!("shake"),
            }
            json!({"cmd":"update_item","item":it,"synth":false})
        }
        35..=41 => json!({"cmd":"move_item","id": r.pick(&all).cloned().unwrap_or_default(),"start":r.f(-10.0,60.0),"layer":r.below(9)}),
        42..=49 => {
            let n = 1 + r.below(3);
            let v: Vec<String> = (0..n).filter_map(|_| r.pick(&all).cloned()).collect();
            json!({"cmd":"delete_items","ids":v,"ripple":r.chance(0.7)})
        }
        50..=54 => json!({"cmd":"split_line","id": r.pick(&lines).cloned().unwrap_or_default(),"at": r.below(12)}),
        55..=57 => json!({"cmd":"replace_text","from": *r.pick(&["ゆ","量子","！","x","{","\\n"]).unwrap(),"to": text(r)}),
        58..=67 => json!({"cmd":"undo"}),
        68..=72 => json!({"cmd":"redo"}),
        73..=80 => json!({"cmd":"add_item","item": random_item(r, e)}),
        81..=82 => {
            let mut st = serde_json::to_value(&e.project.settings).unwrap();
            st["line_gap"] = json!(r.f(0.0, 2.0));
            st["fps"] = json!(*r.pick(&[24, 30, 60, 120]).unwrap());
            st["subtitle"]["max_chars"] = json!(r.below(60));
            st["subtitle"]["show_name"] = json!(r.chance(0.5));
            json!({"cmd":"update_settings","settings":st,"name":text(r)})
        }
        83 => {
            let mut c = serde_json::to_value(e.project.characters.first().cloned().unwrap_or_else(Character::preset_a)).unwrap();
            c["voice"]["engine"] = json!("builtin");
            c["voice"]["speed"] = json!(r.below(400));
            c["side"] = json!(*r.pick(&["left","right","center","hidden"]).unwrap());
            if r.chance(0.3) {
                c["id"] = json!(format!("c{}", r.below(5)));
            }
            json!({"cmd":"update_character","character":c})
        }
        84 => json!({"cmd":"delete_character","id": r.pick(&chars).cloned().unwrap_or_default()}),
        85..=87 => json!({"cmd":"script_apply","script": yukkuri_core::script::to_script(&e.project)}),
        88 => json!({"cmd":"script_check","script": text(r)}),
        89 => json!({"cmd":"relink","from":"/nonexistent/img.png","to":"/nonexistent/other.png"}),
        90 => json!({"cmd":"missing_files"}),
        91 => json!({"cmd":"reading","text":text(r)}),
        92 => json!({"cmd":"state"}),
        93 => json!({"cmd":"script_get"}),
        94 => json!({"cmd": *r.pick(&["nope","", "export_status","chapters","gpu_info","templates","export_queue","snap_points","thumbnail_get"]).unwrap()}),
        // ---- v2 editing ----
        95..=99 => {
            let n = 1 + r.below(4);
            let v: Vec<String> = (0..n).filter_map(|_| r.pick(&all).cloned()).collect();
            json!({"cmd":"move_items","ids":v,"delta":r.f(-40.0,40.0),"layer_delta": r.below(5) as i64 - 2})
        }
        100..=103 => {
            let n = 1 + r.below(3);
            let items: Vec<Value> = (0..n).filter_map(|_| r.pick(&all).cloned()).filter_map(|id| e.project.item(&id).map(|i| serde_json::to_value(i).unwrap())).collect();
            json!({"cmd":"paste_items","items":items,"at":r.f(-5.0,60.0),"synth":false})
        }
        104..=106 => json!({"cmd":"split_at","id": r.pick(&all).cloned().unwrap_or_default(),"t": r.f(0.0, 40.0)}),
        107..=109 => {
            let v: Vec<String> = (0..1 + r.below(2)).filter_map(|_| r.pick(&all).cloned()).collect();
            json!({"cmd":"ripple_delete","ids":v})
        }
        110..=111 => json!({"cmd":"set_end_lock","length": if r.chance(0.5) { json!(r.f(-5.0, 80.0)) } else { Value::Null }}),
        112..=115 => json!({"cmd":"set_keyframe","id": r.pick(&all).cloned().unwrap_or_default(),"t": r.f(-2.0,40.0),
                            "x": r.f(-3.0,4.0),"scale": r.f(-1.0,30.0),"rotation": r.f(-5000.0,5000.0),"opacity": r.f(-1.0,2.0),
                            "ease": *r.pick(&["linear","ease_in","ease_out","ease_in_out","back","bounce","step","??"]).unwrap()}),
        116..=118 => json!({"cmd":"keyframe_preset","id": r.pick(&all).cloned().unwrap_or_default(),
                            "preset": *r.pick(&["zoom_in","zoom_out","pan_left","pan_right","spin","bounce_in","float","clear","nope"]).unwrap()}),
        119 => json!({"cmd":"delete_keyframe","id": r.pick(&all).cloned().unwrap_or_default(),"local_t": r.f(0.0,5.0),"all": r.chance(0.3)}),
        120..=121 => json!({"cmd":"auto_expressions","overwrite": r.chance(0.5)}),
        122 => json!({"cmd":"item_boxes","t": r.f(0.0,40.0),"w": 64,"h": 36}),
        123 => {
            let mut th = serde_json::to_value(ThumbSpec::default()).unwrap();
            th["title"] = json!(text(r));
            th["characters"] = json!(chars.clone());
            json!({"cmd":"thumbnail_set","thumbnail":th})
        }
        124 => {
            let mut st = serde_json::to_value(&e.project.settings).unwrap();
            st["end_lock"] = json!(r.f(-1.0, 50.0));
            json!({"cmd":"update_settings","settings": st})
        }
        125..=126 => {
            // built-in look: body / hairstyle / hat (v2.1)
            let mut c = serde_json::to_value(e.project.characters.first().cloned().unwrap_or_else(Character::preset_a)).unwrap();
            c["appearance"] = json!({"type":"builtin","hair":[r.below(256),10,10,255],"accent":[10,r.below(256),10,255],"skin":[255,228,205,255],
                "body": *r.pick(&["manju","chibi","tall"]).unwrap(), "hairstyle": *r.pick(&["bob","long","twintail","ponytail","short"]).unwrap(),
                "hat": *r.pick(&["ribbon","witch","cat_ears","headband","none"]).unwrap(),
                "eyes": *r.pick(&["round","big","sharp","sleepy","star"]).unwrap(), "accessory": *r.pick(&["none","glasses","sunglasses","hairpin","headphones","scarf"]).unwrap(), "clothes": [1,2,r.below(256),255]});
            c["flip"] = json!(r.chance(0.5));
            // few steps: every new value re-synthesizes all lines of the character
            c["voice"]["emotion"] = json!(r.below(3) as f64 * 0.5);
            c["voice"]["voice"] = json!(*r.pick(&["yukkuri","female","male","child","robot","f1","zzz"]).unwrap());
            json!({"cmd":"update_character","character":c})
        }
        127 => json!({"cmd": *r.pick(&["template_save","template_apply","template_delete"]).unwrap(), "name": *r.pick(&["a","b",""]).unwrap()}),
        128 => {
            // mutated YKScript: random line dropped / duplicated / garbage inserted
            let sc = yukkuri_core::script::to_script(&e.project);
            let mut lines: Vec<String> = sc.lines().map(String::from).collect();
            if !lines.is_empty() {
                let k = r.below(lines.len() as u64) as usize;
                match r.below(3) {
                    0 => { lines.remove(k); }
                    1 => { let l = lines[k].clone(); lines.insert(k, l); }
                    _ => lines.insert(k, text(r)),
                }
            }
            json!({"cmd":"script_apply","script": lines.join("\n")})
        }
        129 => {
            let d = std::env::temp_dir().join(format!("yk-fuzz-{}.png", std::process::id()));
            if r.chance(0.5) {
                json!({"cmd":"character_preview","character": e.project.characters.first().cloned().unwrap_or_else(Character::preset_a),"expression":"happy","path": d,"w": 40,"h": 50})
            } else {
                json!({"cmd":"thumbnail_render","path": d,"w": 96,"h": 54})
            }
        }
        130 => {
            let _ = e.handle(&json!({"cmd":"autosave"}));
            let list = e.handle(&json!({"cmd":"autosave_list"})).unwrap_or_default();
            match list["autosaves"].as_array().and_then(|a| a.first()).and_then(|a| a["file"].as_str()) {
                Some(f) => json!({"cmd":"autosave_restore","file": f}),
                None => json!({"cmd":"state"}),
            }
        }
        // ---- v3 ----
        131..=133 => json!({"cmd":"history_jump","index": r.below(520)}),
        134..=136 => json!({"cmd":"marker_set","id": e.project.markers.first().filter(|_| r.chance(0.4)).map(|m| m.id.clone()),"t": r.f(-5.0,90.0),"text": text(r)}),
        137 => json!({"cmd":"marker_delete","id": e.project.markers.last().map(|m| m.id.clone()).unwrap_or_default()}),
        138..=142 => json!({"cmd":"track_set","track":{"layer": r.below(10),"name": text(r),"locked": r.chance(0.2),"hidden": r.chance(0.2),"muted": r.chance(0.2),"solo": r.chance(0.1)}}),
        143..=145 => {
            let v: Vec<String> = (0..2 + r.below(3)).filter_map(|_| r.pick(&all).cloned()).collect();
            json!({"cmd": *r.pick(&["group_items","group_items","ungroup_items","color_items"]).unwrap(),"ids": v,"color": [1,2,3,255]})
        }
        146..=149 => json!({"cmd":"move_line","id": r.pick(&lines).cloned().unwrap_or_default(),"before": if r.chance(0.8) { r.pick(&lines).cloned() } else { None }}),
        150..=151 => {
            let v: Vec<(f64, f64)> = (0..1 + r.below(4)).map(|_| (r.f(-1.0, 8.0), r.f(-1.0, 9.0))).collect();
            json!({"cmd":"silence_cut","id": r.pick(&all).cloned().unwrap_or_default(),"ranges": v,"ripple": r.chance(0.5)})
        }
        152 => json!({"cmd": *r.pick(&["lint","preflight","history","builtin_sounds","project_templates","mic_status","ai_progress","update_result"]).unwrap()}),
        153..=154 => json!({"cmd": if r.chance(0.5) { "import_apply" } else { "import_preview" },"text": format!("{}\n{}: {}", text(r), text(r), text(r)),"format": *r.pick(&["txt","csv","srt"]).unwrap(),"replace": r.chance(0.2),"synth": false}),
        155 => json!({"cmd":"accent","text": text(r)}),
        156 => {
            let a = yukkuri_core::script::to_script(&e.project);
            let b: Vec<&str> = a.lines().filter(|_| r.chance(0.8)).collect();
            let d = yukkuri_core::ai::line_diff(&a, &b.join("\n"));
            assert_eq!(yukkuri_core::ai::merge(&d, &[]), a.lines().collect::<Vec<_>>().join("\n"));
            json!({"cmd":"script_merge","diff": d,"accepted": [0, r.below(5)]})
        }
        157 => {
            // package round trip keeps the content
            let f = std::env::temp_dir().join(format!("yk-fuzz-{}-{}.ykpack", std::process::id(), r.next()));
            let into = std::env::temp_dir().join(format!("yk-fuzz-pack-{}-{}", std::process::id(), r.next()));
            e.handle(&json!({"cmd":"package_save","path": f})).expect("package_save");
            let before = e.project.clone();
            e.handle(&json!({"cmd":"package_open","path": f,"into": into})).expect("package_open");
            assert_eq!(e.project.items.len(), before.items.len());
            let _ = std::fs::remove_file(f);
            let _ = std::fs::remove_dir_all(into);
            json!({"cmd":"state"})
        }
        _ => {
            // rare: real (built-in) synthesis + a tiny render
            if r.chance(0.02) {
                for c in e.project.characters.iter_mut() {
                    c.voice.engine = VoiceEngineKind::Builtin;
                }
                let _ = e.handle(&json!({"cmd":"synth_all"}));
                let _ = e.render_rgba(r.f(0.0, e.project.duration() + 1.0), 64, 36);
                return "synth+render".into();
            }
            let _ = e.render_rgba(r.f(-1.0, e.project.duration() + 2.0), 32, 18);
            return "render".into();
        }
    };
    *history += 1;
    let name = cmd["cmd"].as_str().unwrap_or("").to_string();
    let _ = e.handle(&cmd);
    name
}

fn check(e: &Engine, seed: u64, i: usize, last: &str) {
    let ctx = |m: &str| format!("seed={seed} step={i} after `{last}`: {m}");
    for it in &e.project.items {
        assert!(it.start.is_finite() && it.start >= 0.0, "{}", ctx(&format!("bad start {}", it.start)));
        assert!(it.duration.is_finite() && it.duration > 0.0, "{}", ctx(&format!("bad duration {}", it.duration)));
        if let Some(l) = it.as_line() {
            assert!(e.project.character(&l.character).is_some() || e.project.characters.is_empty(), "{}", ctx("line references a missing character"));
        }
    }
    let d = e.project.duration();
    assert!(d.is_finite() && d >= 0.0, "{}", ctx("bad project duration"));
    // nothing outside the video: content ends by definition at d; markers and spanning items start before it
    let lock = e.project.settings.end_lock;
    for it in &e.project.items {
        if d > 0.0 {
            assert!(it.start < d + 1e-6, "{}", ctx(&format!("{:?} starts at {} after the end {d}", it.kind, it.start)));
        }
        if lock.is_some() && it.as_line().is_none() {
            assert!(it.end() <= d + 1e-6, "{}", ctx(&format!("{:?} ends at {} past the fixed length {d}", it.kind, it.end())));
        }
        assert!(it.keyframes.windows(2).all(|w| w[0].t < w[1].t), "{}", ctx("keyframes not sorted"));
        for k in &it.keyframes {
            assert!(k.t >= 0.0 && k.t <= it.duration + 1e-9 && k.opacity >= 0.0 && k.opacity <= 1.0 && k.scale.is_finite(), "{}", ctx(&format!("bad keyframe {k:?}")));
        }
        if let ItemKind::Effect { strength, .. } = &it.kind {
            assert!((0.0..=1.0).contains(strength), "{}", ctx("effect strength out of range"));
        }
    }
    assert!(e.project.markers.iter().all(|m| m.t >= 0.0 && m.t <= d + 1e-6), "{}", ctx("marker outside the video"));
    // the saved form must load back identically
    let s = serde_json::to_string(&e.project).expect("serialize");
    let back: Project = serde_json::from_str(&s).unwrap_or_else(|err| panic!("{}", ctx(&format!("reload failed: {err}"))));
    assert_eq!(back, e.project, "{}", ctx("JSON round trip changed the project"));
}

fn run(seed: u64, ops: usize) {
    let dir = tempfile::tempdir().unwrap();
    let mut e = Engine::new(dir.path().to_path_buf());
    e.config.engines.bouyomi_addr = "127.0.0.1:1".into();
    e.config.engines.bouyomi_autostart = false;
    e.config.engines.fallback_builtin = true;
    let mut r = Rng(seed.max(1).wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let mut hist = 0;
    let mut prof: std::collections::HashMap<String, (u32, f64)> = Default::default();
    for i in 0..ops {
        let t0 = std::time::Instant::now();
        let res = catch_unwind(AssertUnwindSafe(|| step(&mut r, &mut e, &mut hist)));
        let dt = t0.elapsed().as_secs_f64();
        if let Ok(n) = &res {
            let ent = prof.entry(n.clone()).or_default();
            ent.0 += 1;
            ent.1 += dt;
        }
        let last = match res {
            Ok(n) => n,
            Err(p) => {
                let msg = p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
                panic!("seed={seed} step={i}: engine panicked: {msg}")
            }
        };
        check(&e, seed, i, &last);
        if i > 0 && i % 25_000 == 0 {
            eprintln!("  seed {seed}: {i} ops ok");
        }
        // periodic heavier invariants
        if i % 997 == 0 {
            // YKScript round trip keeps the dialogue
            let script = yukkuri_core::script::to_script(&e.project);
            match yukkuri_core::script::parse(&script) {
                Ok(p2) => {
                    let a: Vec<String> = e.project.lines().iter().map(|l| l.as_line().unwrap().text.replace('\n', " ").trim().to_string()).collect();
                    let b: Vec<String> = p2.lines().iter().map(|l| l.as_line().unwrap().text.clone()).collect();
                    assert_eq!(a, b, "seed={seed} step={i}: YKScript round trip lost lines\n{script}");
                    let ka: usize = e.project.items.iter().map(|i| i.keyframes.len()).sum();
                    let kb: usize = p2.items.iter().map(|i| i.keyframes.len()).sum();
                    assert_eq!(ka, kb, "seed={seed} step={i}: YKScript round trip lost keyframes\n{script}");
                    let shapes = |p: &Project| p.items.iter().filter(|i| matches!(i.kind, ItemKind::Shape { .. })).count();
                    assert_eq!(shapes(&e.project), shapes(&p2), "seed={seed} step={i}: YKScript round trip lost shapes\n{script}");
                    let fa = e.project.items.iter().filter(|i| matches!(i.kind, ItemKind::Effect { .. })).count();
                    let fb = p2.items.iter().filter(|i| matches!(i.kind, ItemKind::Effect { .. })).count();
                    assert_eq!(fa, fb, "seed={seed} step={i}: YKScript round trip lost effects\n{script}");
                }
                Err(errs) => panic!("seed={seed} step={i}: to_script produced invalid YKScript: {errs:?}\n{script}"),
            }
            // undo everything, then redo everything: same project
            let before = e.project.clone();
            let mut n = 0;
            while e.handle(&json!({"cmd":"state"})).unwrap()["can_undo"] == true && n < 600 {
                e.handle(&json!({"cmd":"undo"})).unwrap();
                n += 1;
            }
            for _ in 0..n {
                e.handle(&json!({"cmd":"redo"})).unwrap();
            }
            assert_eq!(e.project, before, "seed={seed} step={i}: undo/redo of {n} steps did not restore the project");
        }
    }
    if std::env::var("YK_FUZZ_PROFILE").is_ok() {
        let mut v: Vec<_> = prof.into_iter().collect();
        v.sort_by(|a, b| b.1 .1.total_cmp(&a.1 .1));
        eprintln!("  seed {seed}: {} items, {} lines, {:.0}s", e.project.items.len(), e.project.lines().len(), e.project.duration());
        for (k, (n, t)) in v.iter().take(8) {
            eprintln!("  {k:<16} {n:>6} calls {t:>8.2}s  {:.2} ms/call", t * 1000.0 / *n as f64);
        }
    }
}

#[test]
fn random_operations() {
    let ops: usize = std::env::var("YK_FUZZ_OPS").ok().and_then(|v| v.parse().ok()).unwrap_or(20_000);
    let seeds: Vec<u64> = match std::env::var("YK_FUZZ_SEED") {
        Ok(s) => vec![s.parse().unwrap()],
        Err(_) => (1..=8).collect(),
    };
    let per = (ops / seeds.len()).max(1);
    let t = std::time::Instant::now();
    std::thread::scope(|sc| {
        for &seed in &seeds {
            sc.spawn(move || run(seed, per));
        }
    });
    eprintln!("random_operations: {} ops over {} seeds in {:.1}s", per * seeds.len(), seeds.len(), t.elapsed().as_secs_f64());
}
