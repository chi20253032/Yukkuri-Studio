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
