//! Client for the Yukkuri Studio BouyomiChan plugin (`plugins/bouyomi`).
//!
//! The plugin runs inside BouyomiChan (32-bit) and synthesizes with the AquesTalk voices
//! that ship with it, returning WAV data instead of playing it.
//!
//! Protocol (TCP, one request per connection):
//! ```text
//! -> {"cmd":"synth","kana":"ゆっくりしていってね","text":"…","voice":"f1","speed":100}\n
//! <- {"ok":true,"bytes":12345}\n  followed by 12345 bytes of RIFF WAV
//! <- {"ok":false,"error":"…"}\n
//! -> {"cmd":"ping"}\n
//! <- {"ok":true,"version":"1.0.0","voices":["f1","f2",…]}\n
//! ```

use super::{pitch_resample, Engine, SynthRequest};
use crate::audio::Clip;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

/// If the plugin is not answering and a BouyomiChan folder is configured, start the bundled
/// standalone bridge (`YukkuriBridge.exe`, 32-bit) which loads the same AquesTalk DLLs.
pub fn ensure_bridge(cfg: &super::EngineConfig) {
    use once_cell::sync::Lazy;
    use std::sync::Mutex;
    static STARTED: Lazy<Mutex<Option<std::process::Child>>> = Lazy::new(|| Mutex::new(None));
    if cfg.bouyomi_dir.trim().is_empty() || Bouyomi::new(&cfg.bouyomi_addr).ping().is_ok() {
        return;
    }
    let mut g = STARTED.lock().unwrap();
    if let Some(c) = g.as_mut() {
        if c.try_wait().ok().flatten().is_none() {
            return;
        }
    }
    let exe = crate::resource_dirs().into_iter().map(|d| d.join("bouyomi").join("YukkuriBridge.exe")).find(|p| p.exists());
    let Some(exe) = exe else { return };
    let port = cfg.bouyomi_addr.rsplit(':').next().unwrap_or("50801").to_string();
    if let Ok(c) = crate::quiet_command(exe).arg(&cfg.bouyomi_dir).arg(port).spawn() {
        *g = Some(c);
        for _ in 0..20 {
            std::thread::sleep(Duration::from_millis(150));
            if Bouyomi::new(&cfg.bouyomi_addr).ping().is_ok() {
                break;
            }
        }
    }
}

pub struct Bouyomi {
    addr: String,
}

/// Known AquesTalk1 voice ids bundled with BouyomiChan.
pub const VOICES: &[(&str, &str)] = &[
    ("f1", "女性1 (ゆっくり霊夢/魔理沙の声)"),
    ("f2", "女性2"),
    ("m1", "男性1"),
    ("m2", "男性2"),
    ("r1", "ロボット"),
    ("imd1", "中性"),
    ("dvd", "機械"),
    ("jgr", "特殊"),
];

impl Bouyomi {
    pub fn new(addr: &str) -> Bouyomi {
        Bouyomi { addr: addr.to_string() }
    }

    fn connect(&self) -> Result<TcpStream, String> {
        let addr = self
            .addr
            .to_socket_addrs()
            .map_err(|e| format!("棒読みちゃんプラグインのアドレスが不正です: {e}"))?
            .next()
            .ok_or("アドレスを解決できません")?;
        let s = TcpStream::connect_timeout(&addr, Duration::from_millis(800))
            .map_err(|e| format!("棒読みちゃん(Yukkuri Studio プラグイン)に接続できません ({}): {e}", self.addr))?;
        s.set_read_timeout(Some(Duration::from_secs(30))).ok();
        s.set_write_timeout(Some(Duration::from_secs(5))).ok();
        Ok(s)
    }

    fn request(&self, req: &Value) -> Result<(Value, Vec<u8>), String> {
        let mut s = self.connect()?;
        let mut line = serde_json::to_vec(req).unwrap();
        line.push(b'\n');
        s.write_all(&line).map_err(|e| e.to_string())?;
        let mut r = BufReader::new(s);
        let mut header = String::new();
        r.read_line(&mut header).map_err(|e| e.to_string())?;
        let v: Value = serde_json::from_str(header.trim()).map_err(|e| format!("プラグイン応答が不正です: {e}"))?;
        if v["ok"] != json!(true) {
            return Err(format!("棒読みちゃんプラグイン: {}", v["error"].as_str().unwrap_or("unknown error")));
        }
        let n = v["bytes"].as_u64().unwrap_or(0) as usize;
        let mut body = vec![0u8; n];
        if n > 0 {
            r.read_exact(&mut body).map_err(|e| e.to_string())?;
        }
        Ok((v, body))
    }

    pub fn ping(&self) -> Result<Value, String> {
        self.request(&json!({"cmd":"ping"})).map(|(v, _)| v)
    }
}

impl Engine for Bouyomi {
    fn synth(&self, req: &SynthRequest) -> Result<Clip, String> {
        // AquesTalk1 has no pitch parameter: synthesize faster/slower by the pitch factor and
        // resample so that the duration matches the requested speed with a shifted pitch.
        let pf = req.pitch as f64 / 100.0;
        let speed = ((req.speed as f64 / pf).round() as u32).clamp(50, 300);
        let (_, wav) = self.request(&json!({
            "cmd": "synth",
            "kana": req.reading,
            "text": req.text,
            "voice": req.voice,
            "speed": speed,
            "volume": req.volume,
        }))?;
        let clip = Clip::from_wav(&wav)?;
        Ok(pitch_resample(&clip, pf))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::net::TcpListener;

    /// Minimal fake plugin used for protocol tests.
    pub fn spawn_mock() -> String {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap().to_string();
        std::thread::spawn(move || {
            for s in l.incoming().flatten() {
                let mut r = BufReader::new(s.try_clone().unwrap());
                let mut line = String::new();
                r.read_line(&mut line).unwrap();
                let v: Value = serde_json::from_str(&line).unwrap();
                let mut s = s;
                if v["cmd"] == "ping" {
                    s.write_all(b"{\"ok\":true,\"version\":\"mock\",\"voices\":[\"f1\"]}\n").unwrap();
                } else {
                    let n = v["kana"].as_str().unwrap().chars().count();
                    let clip = Clip { rate: 8000, samples: (0..n * 800).map(|i| ((i as f32) * 0.3).sin() * 0.5).collect() };
                    let wav = clip.to_wav_mono16();
                    s.write_all(format!("{{\"ok\":true,\"bytes\":{}}}\n", wav.len()).as_bytes()).unwrap();
                    s.write_all(&wav).unwrap();
                }
            }
        });
        addr
    }

    #[test]
    fn protocol_roundtrip() {
        let addr = spawn_mock();
        let b = Bouyomi::new(&addr);
        assert_eq!(b.ping().unwrap()["version"], "mock");
        let c = b
            .synth(&SynthRequest { text: "あいう".into(), reading: "あいう".into(), voice: "f1".into(), speed: 100, pitch: 100, volume: 100, expression: Default::default(), emotion: 0.0, tune: vec![] })
            .unwrap();
        assert!((c.duration() - 0.3).abs() < 0.01);
    }
}
