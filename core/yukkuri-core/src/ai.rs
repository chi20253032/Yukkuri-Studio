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
    /// line diff against the current script: (op, text) with op "=", "+", "-"
    #[serde(default)]
    pub diff: Vec<(String, String)>,
    /// outline produced in staged mode
    #[serde(default)]
    pub outline: Option<String>,
}

/// Options for one co-creation turn.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AiOptions {
    /// Only these script lines (1-based) may be changed.
    pub only_lines: Vec<usize>,
    /// Long videos: write an outline first, then the script.
    pub staged: bool,
    /// Extra self-review pass before proposing.
    pub polish: bool,
    /// Media files the AI may use (paths).
    pub assets: Vec<String>,
}

/// Line-based diff (LCS). Small scripts only (O(n*m)).
pub fn line_diff(a: &str, b: &str) -> Vec<(String, String)> {
    let x: Vec<&str> = a.lines().collect();
    let y: Vec<&str> = b.lines().collect();
    let (n, m) = (x.len(), y.len());
    if n * m > 4_000_000 {
        return y.iter().map(|l| ("+".to_string(), l.to_string())).collect();
    }
    let mut dp = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i][j] = if x[i] == y[j] { dp[i + 1][j + 1] + 1 } else { dp[i + 1][j].max(dp[i][j + 1]) };
        }
    }
    let (mut i, mut j) = (0, 0);
    let mut out = vec![];
    while i < n && j < m {
        if x[i] == y[j] {
            out.push(("=".into(), x[i].to_string()));
            i += 1;
            j += 1;
        } else if dp[i + 1][j] >= dp[i][j + 1] {
            out.push(("-".into(), x[i].to_string()));
            i += 1;
        } else {
            out.push(("+".into(), y[j].to_string()));
            j += 1;
        }
    }
    out.extend(x[i..].iter().map(|l| ("-".to_string(), l.to_string())));
    out.extend(y[j..].iter().map(|l| ("+".to_string(), l.to_string())));
    out
}

/// For partial edits: true if only the allowed lines changed (others identical, in order).
pub fn only_allowed_changed(old: &str, new: &str, allowed: &[usize]) -> bool {
    if allowed.is_empty() {
        return true;
    }
    let keep: Vec<&str> = old.lines().enumerate().filter(|(i, _)| !allowed.contains(&(i + 1))).map(|(_, l)| l).collect();
    let mut it = new.lines();
    keep.iter().all(|k| it.by_ref().any(|l| l == *k))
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
            // drop "  12| " prefixes if the model echoed the numbered listing
            let cleaned: Vec<&str> = body[..end]
                .lines()
                .map(|l| {
                    let t = l.trim_start();
                    match t.split_once("| ") {
                        Some((n, rest)) if !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) => rest,
                        _ => l,
                    }
                })
                .collect();
            best = Some(cleaned.join("\n").trim().to_string());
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
    co_create_ex(cfg, history, current_script, user, &AiOptions::default(), call)
}

pub fn co_create_ex(
    cfg: &AiConfig,
    history: &[ChatMessage],
    current_script: &str,
    user: &str,
    opt: &AiOptions,
    call: &dyn Fn(&AiConfig, &str, &[ChatMessage]) -> Result<String, String>,
) -> Result<AiResult, String> {
    let system = system_prompt();
    let mut msgs: Vec<ChatMessage> = history.to_vec();
    let numbered: String = current_script.lines().enumerate().map(|(i, l)| format!("{:>4}| {l}\n", i + 1)).collect();
    let mut req = format!("現在のプロジェクト（行番号付き）:\n```\n{numbered}```\n\n依頼: {user}");
    if !opt.only_lines.is_empty() {
        req.push_str(&format!(
            "\n\n【部分修正】変更してよいのは {} 行目だけです。それ以外の行は一字一句そのまま残し、完全な YKScript（行番号なし）を出力してください。",
            opt.only_lines.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(", ")
        ));
    }
    if !opt.assets.is_empty() {
        req.push_str("\n\n使用できる素材ファイル（この中から選んで @image / @bgm / @se / @video に使えます）:\n");
        for a in opt.assets.iter().take(80) {
            req.push_str(&format!("- \"{a}\"\n"));
        }
    }
    let mut outline = None;
    if opt.staged {
        // step 1: outline only
        let mut m = msgs.clone();
        m.push(ChatMessage { role: "user".into(), content: format!("{req}\n\nまず動画の構成案（シーンごとの見出しと要点、各シーンのおおよその秒数）だけを箇条書きで出してください。コードはまだ書かないでください。") });
        let o = call(cfg, &system, &m)?;
        req.push_str(&format!("\n\n以下の構成案に沿って、全シーンの YKScript を書いてください:\n{}", strip_script(&o)));
        outline = Some(strip_script(&o));
    }
    msgs.push(ChatMessage { role: "user".into(), content: req });
    let mut errors_seen = vec![];
    for attempt in 1..=3u32 {
        let reply = call(cfg, &system, &msgs)?;
        let mut explanation = strip_script(&reply);
        let Some(mut code) = extract_script(&reply) else {
            return Ok(AiResult { explanation, script: None, attempts: attempt, errors: errors_seen, diff: vec![], outline });
        };
        let mut problem: Option<Vec<String>> = match script::parse(&code) {
            Ok(_) => None,
            Err(errs) => Some(errs.iter().map(|e| e.to_string()).collect()),
        };
        if problem.is_none() && !only_allowed_changed(current_script, &code, &opt.only_lines) {
            problem = Some(vec!["指定した行以外も変更されています。指定した行だけを変更してください".into()]);
        }
        match problem {
            None => {
                if opt.polish {
                    // self-review pass: improve tempo / expressions / emphasis without breaking syntax
                    let mut m = msgs.clone();
                    m.push(ChatMessage { role: "assistant".into(), content: reply.clone() });
                    m.push(ChatMessage {
                        role: "user".into(),
                        content: "この台本を自分でレビューし、テンポ・掛け合い・表情・強調語・読み指定を改善した完全な YKScript を出力してください。改善点を1〜3行で説明してください。".into(),
                    });
                    if let Ok(r2) = call(cfg, &system, &m) {
                        if let Some(c2) = extract_script(&r2) {
                            if script::parse(&c2).is_ok() && only_allowed_changed(current_script, &c2, &opt.only_lines) {
                                code = c2;
                                explanation = format!("{explanation}\n\n推敲: {}", strip_script(&r2));
                            }
                        }
                    }
                }
                let diff = line_diff(current_script, &code);
                return Ok(AiResult { explanation, script: Some(code), attempts: attempt, errors: errors_seen, diff, outline });
            }
            Some(list) => {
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
    fn diff_and_partial_edit_guard() {
        let d = line_diff("a\nb\nc", "a\nB\nc\nd");
        let ops: String = d.iter().map(|(o, _)| o.as_str()).collect();
        assert_eq!(ops, "=-+=+");
        assert!(only_allowed_changed("a\nb\nc", "a\nX\nc", &[2]));
        assert!(!only_allowed_changed("a\nb\nc", "Z\nX\nc", &[2]));
    }

    #[test]
    fn staged_and_polish() {
        let n = Cell::new(0);
        let fake = |_: &AiConfig, _: &str, m: &[ChatMessage]| -> Result<String, String> {
            n.set(n.get() + 1);
            let last = &m.last().unwrap().content;
            Ok(if last.contains("構成案（シーンごと") {
                "- 導入\n- 本編".into()
            } else if last.contains("レビュー") {
                "良くしました\n```ykscript\nreimu(happy): こんにちは！\n```".into()
            } else {
                assert!(last.contains("構成案に沿って"));
                "```ykscript\nreimu: こんにちは\n```".into()
            })
        };
        let opt = AiOptions { staged: true, polish: true, ..Default::default() };
        let r = co_create_ex(&AiConfig::default(), &[], "", "作って", &opt, &fake).unwrap();
        assert_eq!(n.get(), 3);
        assert_eq!(r.outline.as_deref(), Some("- 導入\n- 本編"));
        assert_eq!(r.script.unwrap(), "reimu(happy): こんにちは！");
        assert!(r.diff.iter().any(|(o, _)| o == "+"));
    }

    #[test]
    fn missing_key() {
        assert!(call_claude(&AiConfig::default(), "", &[]).unwrap_err().contains("API キー"));
    }
}
