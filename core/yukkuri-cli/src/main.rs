//! Command line front-end: render a YKScript / project to video (used for E2E tests and batch work).
//!
//! yukkuri-cli render <input.ykscript|.ykproj> -o out.mp4 [--encoder libx264] [--width W --height H --fps F]
//! yukkuri-cli frame <input> <seconds> -o frame.png
//! yukkuri-cli check <input.ykscript>
//! yukkuri-cli reading <text>

use serde_json::json;
use yukkuri_core::engine::Engine;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let code = run(&args[1..]).unwrap_or_else(|e| {
        eprintln!("error: {e}");
        1
    });
    std::process::exit(code);
}

fn opt(args: &[String], k: &str) -> Option<String> {
    args.iter().position(|a| a == k).and_then(|i| args.get(i + 1)).cloned()
}

fn run(args: &[String]) -> Result<i32, String> {
    let cmd = args.first().map(String::as_str).unwrap_or("help");
    let data = std::env::temp_dir().join("yukkuri-cli");
    let mut e = Engine::new(data);
    if let Some(a) = opt(args, "--bouyomi") {
        e.config.engines.bouyomi_addr = a;
    }
    match cmd {
        "check" => {
            let src = std::fs::read_to_string(args.get(1).ok_or("input required")?).map_err(|e| e.to_string())?;
            match yukkuri_core::script::parse(&src) {
                Ok(p) => {
                    println!("OK: {} lines, ~{:.1}s", p.lines().len(), p.duration());
                    Ok(0)
                }
                Err(errs) => {
                    for x in errs {
                        println!("{x}");
                    }
                    Ok(2)
                }
            }
        }
        "reading" => {
            println!("{}", yukkuri_core::kana::to_reading(&args[1..].join(" ")));
            Ok(0)
        }
        "frame" => {
            e.open(args.get(1).ok_or("input required")?)?;
            e.synth_all();
            let t: f64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(0.0);
            let (w, h) = (e.project.settings.width, e.project.settings.height);
            let rgba = e.render_rgba(t, w, h);
            let img = image::RgbaImage::from_raw(w, h, rgba).ok_or("bad frame")?;
            img.save(opt(args, "-o").unwrap_or("frame.png".into())).map_err(|e| e.to_string())?;
            Ok(0)
        }
        "render" => {
            e.open(args.get(1).ok_or("input required")?)?;
            for w in e.synth_all() {
                eprintln!("warning: {w}");
            }
            let mut o = json!({"path": opt(args, "-o").unwrap_or("out.mp4".into()), "encoder": opt(args, "--encoder").unwrap_or("libx264".into()), "crf": 20, "audio_bitrate_k": 192, "normalize_loudness": true, "write_srt": true, "write_chapters": true});
            for k in ["width", "height", "fps"] {
                if let Some(v) = opt(args, &format!("--{k}")) {
                    o[k] = json!(v.parse::<u32>().map_err(|e| e.to_string())?);
                }
            }
            e.handle(&json!({"cmd":"export_start","options":o}))?;
            loop {
                std::thread::sleep(std::time::Duration::from_millis(300));
                let s = e.handle(&json!({"cmd":"export_status"}))?;
                if !s["running"].as_bool().unwrap_or(false) {
                    if let Some(err) = s["error"].as_str() {
                        return Err(err.into());
                    }
                    println!("done: {}", s["finished_path"]);
                    return Ok(0);
                }
                eprint!("\r{}/{}", s["done"], s["total"]);
            }
        }
        _ => {
            println!("usage: yukkuri-cli render|frame|check|reading ...");
            Ok(0)
        }
    }
}
