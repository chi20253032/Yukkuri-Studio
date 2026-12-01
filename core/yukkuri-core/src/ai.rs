//! AI co-creation ("code style" AI): Claude writes / edits YKScript, the app validates it,
//! feeds errors back automatically, and renders the result. No generative video.

use crate::script;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::Duration;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AiConfig {
    pub api_key: String,
    pub model: String,
    pub endpoint: String,
    /// low | medium | high | xhigh | max
    pub effort: String,
}

impl Default for AiConfig {
    fn default() -> Self {
        AiConfig { api_key: String::new(), model: "claude-opus-5-5".into(), endpoint: "https://api.anthropic.com/v1/messages".into(), effort: "high".into() }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiResult {
    pub explanation: String,
    pub script: Option<String>,
    pub attempts: u32,
    pub errors: Vec<String>,
}

pub fn system_prompt() -> String {
    format!(
        "あなたは Yukkuri Studio に組み込まれた、ゆっくり解説・実況動画の共同制作者です。\n\
         ユーザーと相談しながら、動画を YKScript というコードで書きます。動画そのものは生成しません。\n\
         - 台本・キャラクター・表情・テロップ・場面転換・BGM をすべて YKScript で表現してください。\n\
         - 動画を作る・直す依頼には、まず短い説明を日本語で書き、その後に完全な YKScript を ```ykscript コードブロック 1 つで出力してください（差分ではなく全体）。\n\
         - 相談や質問だけのときはコードブロックを出さずに答えてください。\n\
         - 掛け合いはテンポよく、1 セリフは 40 文字以内。表情を場面に合わせて変え、重要語は emphasis で強調し、難読語は {{漢字|よみ}} で読みを指定します。\n\
         - 存在が分からない画像・音声ファイルのパスは使わないでください（ユーザーが指定したものだけ使う）。\n\n\
         # YKScript 仕様\n{}",
        script::SPEC
    )
}

/// Extract the last ```ykscript (or bare ```) block from a reply.
pub fn extract_script(reply: &str) -> Option<String> {
    let mut best = None;
    let mut rest = reply;
    while let Some(i) = rest.find("```") {
        let after = &rest[i + 3..];
        let (lang, body_start) = match after.find('\n') {
            Some(n) => (after[..n].trim(), n + 1),
            None => break,
        };
        let body = &after[body_start..];
        let Some(end) = body.find("```") else { break };
        if lang.is_empty() || lang.eq_ignore_ascii_case("ykscript") || lang.eq_ignore_ascii_case("yk") {
            best = Some(body[..end].trim().to_string());
        }
        rest = &body[end + 3..];
    }
    best
}

fn strip_script(reply: &str) -> String {
    let mut out = String::new();
    let mut in_block = false;
    for l in reply.lines() {
        if l.trim_start().starts_with("```") {
            in_block = !in_block;
            continue;
        }
        if !in_block {
            out.push_str(l);
            out.push('\n');
        }
    }
    out.trim().to_string()
}

/// One Messages API call. Returns the concatenated text of the reply.
pub fn call_claude(cfg: &AiConfig, system: &str, messages: &[ChatMessage]) -> Result<String, String> {
    if cfg.api_key.trim().is_empty() {
        return Err("AI の API キーが設定されていません（設定 → AI）".into());
    }
    let body = json!({
        "model": cfg.model,
        "max_tokens": 16000,
        "system": system,
        "output_config": {"effort": cfg.effort},
        "fallbacks": "default",
        "messages": messages.iter().map(|m| json!({"role": m.role, "content": m.content})).collect::<Vec<_>>(),
    });
    let agent = ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(15)).timeout(Duration::from_secs(600)).build();
    let resp = agent
        .post(&cfg.endpoint)
        .set("x-api-key", cfg.api_key.trim())
        .set("anthropic-version", "2023-06-01")
        .set("anthropic-beta", "server-side-fallback-2026-07-01")
        .set("content-type", "application/json")
        .send_json(body);
    let v: Value = match resp {
        Ok(r) => r.into_json().map_err(|e| e.to_string())?,
        Err(ureq::Error::Status(code, r)) => {
            let t = r.into_string().unwrap_or_default();
            let msg = serde_json::from_str::<Value>(&t).ok().and_then(|v| v["error"]["message"].as_str().map(String::from)).unwrap_or(t);
            return Err(format!("AI API エラー ({code}): {msg}"));
        }
        Err(e) => return Err(format!("AI API に接続できません: {e}")),
    };
    if v["stop_reason"] == "refusal" {
        return Err("AI がこの依頼を断りました。内容を変えて試してください。".into());
    }
    let text: String = v["content"]
        .as_array()
        .map(|a| a.iter().filter(|b| b["type"] == "text").filter_map(|b| b["text"].as_str()).collect::<Vec<_>>().join(""))
        .unwrap_or_default();
    Ok(text)
}

/// Chat turn with automatic validate-and-repair loop.
pub fn co_create(cfg: &AiConfig, history: &[ChatMessage], current_script: &str, user: &str, call: &dyn Fn(&AiConfig, &str, &[ChatMessage]) -> Result<String, String>) -> Result<AiResult, String> {
    let system = system_prompt();
    let mut msgs: Vec<ChatMessage> = history.to_vec();
    msgs.push(ChatMessage { role: "user".into(), content: format!("現在のプロジェクト:\n```ykscript\n{current_script}\n```\n\n依頼: {user}") });
    let mut errors_seen = vec![];
    for attempt in 1..=3u32 {
        let reply = call(cfg, &system, &msgs)?;
        let explanation = strip_script(&reply);
        let Some(code) = extract_script(&reply) else {
            return Ok(AiResult { explanation, script: None, attempts: attempt, errors: errors_seen });
        };
        match script::parse(&code) {
            Ok(_) => return Ok(AiResult { explanation, script: Some(code), attempts: attempt, errors: errors_seen }),
            Err(errs) => {
                let list: Vec<String> = errs.iter().map(|e| e.to_string()).collect();
                errors_seen.extend(list.clone());
                msgs.push(ChatMessage { role: "assistant".into(), content: reply });
                msgs.push(ChatMessage {
                    role: "user".into(),
                    content: format!("YKScript の検証でエラーが出ました。修正した完全な YKScript をもう一度出力してください。\n{}", list.join("\n")),
                });
            }
        }
    }
    Err(format!("AI の出力を 3 回検証しましたが修正できませんでした:\n{}", errors_seen.join("\n")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn extract() {
        let r = "説明です\n```ykscript\nreimu: hi\n```\nおわり";
        assert_eq!(extract_script(r).unwrap(), "reimu: hi");
        assert_eq!(strip_script(r), "説明です\nおわり");
        assert!(extract_script("no code").is_none());
    }

    #[test]
    fn repair_loop_feeds_errors_back() {
        let n = Cell::new(0);
        let fake = |_: &AiConfig, _: &str, m: &[ChatMessage]| -> Result<String, String> {
            n.set(n.get() + 1);
            if n.get() == 1 {
                Ok("```ykscript\nunknown: hi\n```".into())
            } else {
                assert!(m.last().unwrap().content.contains("未定義のキャラクター"));
                Ok("直しました\n```ykscript\nreimu: こんにちは\n```".into())
            }
        };
        let r = co_create(&AiConfig::default(), &[], "", "作って", &fake).unwrap();
        assert_eq!(r.attempts, 2);
        assert_eq!(r.script.unwrap(), "reimu: こんにちは");
        assert_eq!(r.explanation, "直しました");
    }

    #[test]
    fn missing_key() {
        assert!(call_claude(&AiConfig::default(), "", &[]).unwrap_err().contains("API キー"));
    }
}
