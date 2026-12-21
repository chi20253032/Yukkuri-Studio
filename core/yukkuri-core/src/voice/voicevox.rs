//! VOICEVOX (and API compatible engines such as COEIROINK v1 / SHAREVOX) client.

use super::{Engine, SynthRequest};
use crate::audio::Clip;
use std::time::Duration;

pub struct Voicevox {
    base: String,
}

impl Voicevox {
    pub fn new(base: &str) -> Voicevox {
        Voicevox { base: base.trim_end_matches('/').to_string() }
    }

    fn agent() -> ureq::Agent {
        ureq::AgentBuilder::new().timeout_connect(Duration::from_millis(800)).timeout(Duration::from_secs(60)).build()
    }

    pub fn speakers(&self) -> Result<serde_json::Value, String> {
        Self::agent().get(&format!("{}/speakers", self.base)).call().map_err(|e| e.to_string())?.into_json().map_err(|e| e.to_string())
    }
}

impl Engine for Voicevox {
    fn synth(&self, req: &SynthRequest) -> Result<Clip, String> {
        let speaker: u32 = req.voice.parse().unwrap_or(3);
        let a = Self::agent();
        let mut q: serde_json::Value = a
            .post(&format!("{}/audio_query", self.base))
            .query("text", &req.text)
            .query("speaker", &speaker.to_string())
            .call()
            .map_err(|e| format!("VOICEVOX に接続できません: {e}"))?
            .into_json()
            .map_err(|e| e.to_string())?;
        q["speedScale"] = (req.speed as f64 / 100.0).into();
        q["pitchScale"] = ((req.pitch as f64 - 100.0) / 100.0 * 0.15).into();
        // accent edits: VOICEVOX pitches are natural-log Hz per mora
        if !req.tune.is_empty() {
            let mut i = 0;
            for ph in q["accent_phrases"].as_array_mut().into_iter().flatten() {
                for m in ph["moras"].as_array_mut().into_iter().flatten() {
                    if let Some(t) = req.tune.get(i) {
                        if let Some(p) = m["pitch"].as_f64().filter(|p| *p > 0.0) {
                            m["pitch"] = (p + t.pitch as f64 * std::f64::consts::LN_2 / 12.0).into();
                        }
                        if let Some(l) = m["vowel_length"].as_f64() {
                            m["vowel_length"] = (l * t.len as f64).into();
                        }
                    }
                    i += 1;
                }
                if !ph["pause_mora"].is_null() {
                    i += 1;
                }
            }
        }
        if req.emotion > 0.0 {
            use crate::model::Expression as E;
            let k = match req.expression { E::Normal => 0.0, E::Sad => -0.35, E::Smug => 0.1, E::Happy => 0.25, E::Angry => 0.3, E::Surprised => 0.4 };
            q["intonationScale"] = (1.0 + k * req.emotion as f64).into();
        }
        q["volumeScale"] = (req.volume as f64 / 100.0).into();
        let resp = a
            .post(&format!("{}/synthesis", self.base))
            .query("speaker", &speaker.to_string())
            .send_json(q)
            .map_err(|e| e.to_string())?;
        let mut bytes = vec![];
        std::io::Read::read_to_end(&mut resp.into_reader(), &mut bytes).map_err(|e| e.to_string())?;
        Clip::from_wav(&bytes)
    }
}
