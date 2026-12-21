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
        AiConfig { api_key: String::new(), model: "claude-opus-5-6".into(), endpoint: "https://api.anthropic.com/v1/messages".into(), effort: "high".into() }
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
    /// The diff grouped into changes that can be accepted one by one.
    #[serde(default)]
    pub hunks: Vec<Hunk>,
}

/// One change of a proposal with the AI's reason.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Hunk {
    /// 1-based line in the current script where the change happens.
    pub line: usize,
    pub removed: Vec<String>,
    pub added: Vec<String>,
    pub reason: String,
}

/// Marker the AI writes above every changed passage: `#! 理由`.
const REASON: &str = "#!";

/// Remove the `#!` markers; returns the clean script and (0-based line of the clean script, reason).
pub fn take_reasons(script: &str) -> (String, Vec<(usize, String)>) {
    let mut out: Vec<&str> = vec![];
    let mut why = vec![];
    for l in script.lines() {
        match l.trim_start().strip_prefix(REASON) {
            Some(r) => why.push((out.len(), r.trim().to_string())),
            None => out.push(l),
        }
    }
    (out.join("\n"), why)
}

/// Group a line diff into changes and attach the reasons.
pub fn hunks(diff: &[(String, String)], reasons: &[(usize, String)]) -> Vec<Hunk> {
    let mut out: Vec<Hunk> = vec![];
    // (first, last) line in the new script per hunk
    let mut span: Vec<(usize, usize)> = vec![];
    let (mut old, mut new, mut open) = (0usize, 0usize, false);
    for (op, text) in diff {
        if op == "=" {
            open = false;
            old += 1;
            new += 1;
            continue;
        }
        if !open {
            out.push(Hunk { line: old + 1, removed: vec![], added: vec![], reason: String::new() });
            span.push((new, new));
            open = true;
        }
        let h = out.last_mut().unwrap();
        if op == "-" {
            h.removed.push(text.clone());
            old += 1;
        } else {
            h.added.push(text.clone());
            new += 1;
            span.last_mut().unwrap().1 = new;
        }
    }
    for (line, why) in reasons {
        // the marker sits directly above the change; tolerate one unchanged line in between
        let hit = span.iter().position(|(a, b)| line >= a && line <= b).or_else(|| span.iter().position(|(a, _)| *a == line + 1));
        if let Some(i) = hit {
            let r = &mut out[i].reason;
            if !r.is_empty() {
                r.push_str(" / ");
            }
            r.push_str(why);
        }
    }
    out
}

/// The current script with only the accepted changes applied.
pub fn merge(diff: &[(String, String)], accepted: &[usize]) -> String {
    let mut out = vec![];
    let (mut idx, mut open) = (0usize, false);
    for (op, text) in diff {
        if op == "=" {
            if open {
                idx += 1;
            }
            open = false;
            out.push(text.as_str());
            continue;
        }
        open = true;
        let yes = accepted.contains(&idx);
        if (op == "+") == yes {
            out.push(text.as_str());
        }
    }
    out.join("\n")
}

// ---------- progress and cancellation (one AI job at a time) ----------

#[derive(Default, Clone, Serialize)]
pub struct Progress {
    pub running: bool,
    /// what the AI is doing now
    pub phase: String,
    pub chars: usize,
    /// last lines written so far
    pub tail: String,
}

static PROGRESS: once_cell::sync::Lazy<std::sync::Mutex<Progress>> = once_cell::sync::Lazy::new(Default::default);
static CANCEL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub const CANCELED: &str = "AI の作業を中止しました";

pub fn progress() -> Progress {
    PROGRESS.lock().unwrap_or_else(|e| e.into_inner()).clone()
}
pub fn cancel() {
    CANCEL.store(true, std::sync::atomic::Ordering::Relaxed);
}
fn canceled() -> bool {
    CANCEL.load(std::sync::atomic::Ordering::Relaxed)
}
fn phase(name: &str) {
    let mut p = PROGRESS.lock().unwrap_or_else(|e| e.into_inner());
    p.phase = name.into();
    p.chars = 0;
    p.tail.clear();
}

/// Marks an AI job as running until dropped.
pub struct Job;
impl Job {
    pub fn begin() -> Result<Job, String> {
        let mut p = PROGRESS.lock().unwrap_or_else(|e| e.into_inner());
        if p.running {
            return Err("AI がほかの作業をしています。終わるまで待つか、中止してください".into());
        }
        *p = Progress { running: true, phase: "考えています".into(), ..Default::default() };
        CANCEL.store(false, std::sync::atomic::Ordering::Relaxed);
        Ok(Job)
    }
}
impl Drop for Job {
    fn drop(&mut self) {
        PROGRESS.lock().unwrap_or_else(|e| e.into_inner()).running = false;
    }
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

fn catalog(l: &[(&str, &str, &str)]) -> String {
    l.iter().map(|(id, name, use_)| format!("{id}={name}（{use_}）")).collect::<Vec<_>>().join("、")
}

pub fn system_prompt() -> String {
    format!(
        "あなたは Yukkuri Studio に組み込まれた、ゆっくり解説・実況動画の共同制作者です。\n\
         ユーザーと相談しながら、動画を YKScript というコードで書きます。動画そのものは生成しません。\n\
         - 台本・キャラクター・表情・テロップ・場面転換・BGM をすべて YKScript で表現してください。\n\
         - 動画を作る・直す依頼には、まず短い説明を日本語で書き、その後に完全な YKScript を ```ykscript コードブロック 1 つで出力してください（差分ではなく全体）。\n\
         - 相談や質問だけのときはコードブロックを出さずに答えてください。\n\
         - 掛け合いはテンポよく、1 セリフは 40 文字以内。表情を場面に合わせて変え、重要語は emphasis で強調し、難読語は {{漢字|よみ}} で読みを指定します。\n\
         - 既存の台本を直すときは、変更した箇所のすぐ上に `#! 理由（20文字程度）` という行を1つ書いてください（変更ごとに1行。アプリがカードにして見せます。変えていない行の上には書かない）。\n\
         - 内蔵の効果音とBGMはファイルなしで使えます（@se \"builtin:se/ID\"、@bgm \"builtin:bgm/ID\"）。効果音: {}。BGM: {}。\n\
         - 存在が分からない画像・音声ファイルのパスは使わないでください（ユーザーが指定したものだけ使う）。\n\n\
         # YKScript 仕様\n{}",
        catalog(crate::sfx::SE),
        catalog(crate::sfx::BGM),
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
        "max_tokens": 64000,
        "stream": true,
        "system": system,
        "output_config": {"effort": cfg.effort},
        "fallbacks": "default",
        "messages": messages.iter().map(|m| json!({"role": m.role, "content": m.content})).collect::<Vec<_>>(),
    });
    if canceled() {
        return Err(CANCELED.into());
    }
    // no overall limit (long videos take minutes); a silent connection is given up after 2 minutes
    let agent = ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(15)).timeout_read(Duration::from_secs(120)).build();
    let resp = agent
        .post(&cfg.endpoint)
        .set("x-api-key", cfg.api_key.trim())
        .set("anthropic-version", "2023-06-01")
        .set("anthropic-beta", "server-side-fallback-2026-07-01")
        .set("content-type", "application/json")
        .send_json(body);
    match resp {
        Ok(r) => read_stream(std::io::BufReader::new(r.into_reader())),
        Err(ureq::Error::Status(code, r)) => {
            let t = r.into_string().unwrap_or_default();
            let msg = serde_json::from_str::<Value>(&t).ok().and_then(|v| v["error"]["message"].as_str().map(String::from)).unwrap_or(t);
            let hint = match code {
                401 => "API キーが正しくありません（設定 → AI）",
                404 => "このモデルは使えません。設定 → AI でモデルを変えてください",
                429 => "使いすぎの制限にかかりました。少し待ってから試してください",
                529 | 503 => "AI が混み合っています。少し待ってから試してください",
                _ => "",
            };
            Err(format!("AI API エラー ({code}): {msg}{}{hint}", if hint.is_empty() { "" } else { "\n" }))
        }
        Err(e) => Err(format!("AI API に接続できません: {e}")),
    }
}

/// Read a Messages API event stream to its end; returns the text.
fn read_stream(r: impl std::io::BufRead) -> Result<String, String> {
    let mut text = String::new();
    let mut stop = String::new();
    let mut finished = false;
    for line in r.lines() {
        if canceled() {
            return Err(CANCELED.into());
        }
        let line = line.map_err(|e| format!("AI との通信が途中で切れました: {e}"))?;
        let Some(data) = line.strip_prefix("data:") else { continue };
        let Ok(v) = serde_json::from_str::<Value>(data.trim()) else { continue };
        match v["type"].as_str().unwrap_or_default() {
            "content_block_delta" => {
                if let Some(t) = v["delta"]["text"].as_str().filter(|_| v["delta"]["type"] == "text_delta") {
                    text.push_str(t);
                    let mut p = PROGRESS.lock().unwrap_or_else(|e| e.into_inner());
                    p.chars = text.chars().count();
                    let mut tail: Vec<&str> = text.lines().rev().filter(|l| !l.trim().is_empty()).take(3).collect();
                    tail.reverse();
                    p.tail = tail.join("\n");
                }
            }
            "message_delta" => {
                if let Some(s) = v["delta"]["stop_reason"].as_str() {
                    stop = s.into();
                }
            }
            "error" => return Err(format!("AI API エラー: {}", v["error"]["message"].as_str().unwrap_or("不明なエラー"))),
            "message_stop" => {
                finished = true;
                break;
            }
            _ => {}
        }
    }
    match stop.as_str() {
        "refusal" => Err("AI がこの依頼を断りました。内容を変えて試してください。".into()),
        "max_tokens" => Err("AI の出力が長すぎて途中で切れました。動画を短くするか、範囲を選んで頼んでください。".into()),
        _ if !finished => Err("AI との通信が途中で切れました。もう一度試してください。".into()),
        _ => Ok(text),
    }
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
        phase("構成を考えています");
        let o = call(cfg, &system, &m)?;
        req.push_str(&format!("\n\n以下の構成案に沿って、全シーンの YKScript を書いてください:\n{}", strip_script(&o)));
        outline = Some(strip_script(&o));
    }
    msgs.push(ChatMessage { role: "user".into(), content: req });
    let mut errors_seen = vec![];
    for attempt in 1..=3u32 {
        phase(if attempt == 1 { "台本を書いています" } else { "間違いを直しています" });
        let reply = call(cfg, &system, &msgs)?;
        let mut explanation = strip_script(&reply);
        let Some((mut code, mut reasons)) = extract_script(&reply).map(|c| take_reasons(&c)) else {
            return Ok(AiResult { explanation, script: None, attempts: attempt, errors: errors_seen, diff: vec![], outline, hunks: vec![] });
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
                    phase("推敲しています");
                    let r2 = call(cfg, &system, &m);
                    if r2.is_err() && canceled() {
                        return Err(CANCELED.into());
                    }
                    if let Ok(r2) = r2 {
                        if let Some((c2, w2)) = extract_script(&r2).map(|c| take_reasons(&c)) {
                            if script::parse(&c2).is_ok() && only_allowed_changed(current_script, &c2, &opt.only_lines) {
                                code = c2;
                                reasons = w2;
                                explanation = format!("{explanation}\n\n推敲: {}", strip_script(&r2));
                            }
                        }
                    }
                }
                let diff = line_diff(current_script, &code);
                let hunks = hunks(&diff, &reasons);
                return Ok(AiResult { explanation, script: Some(code), attempts: attempt, errors: errors_seen, diff, outline, hunks });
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

/// A proposal for the opening or the ending.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Variant {
    pub title: String,
    pub reason: String,
    /// full script with the passage replaced
    pub script: String,
    pub hunks: Vec<Hunk>,
    pub diff: Vec<(String, String)>,
    /// dialogue of the passage: (character id, text)
    pub lines: Vec<(String, String)>,
}

/// JSON object in a reply (tolerates text and code fences around it).
pub fn first_json(text: &str) -> Option<Value> {
    let a = text.find('{')?;
    let b = text.rfind('}')?;
    serde_json::from_str(text.get(a..=b)?).ok()
}

/// 0-based [from, to) script lines of the opening / ending: the first / last scene, limited to
/// about six lines of dialogue.
pub fn passage(p: &crate::model::Project, map: &std::collections::HashMap<String, usize>, total: usize, ending: bool) -> Option<(usize, usize)> {
    let mut lines: Vec<usize> = p.lines().iter().filter_map(|l| map.get(&l.id)).map(|n| n - 1).collect();
    lines.sort();
    let mut scenes: Vec<usize> = p.items.iter().filter(|i| matches!(i.kind, crate::model::ItemKind::Scene { .. })).filter_map(|i| map.get(&i.id)).map(|n| n - 1).collect();
    scenes.sort();
    let (&first, &last) = (lines.first()?, lines.last()?);
    Some(if ending {
        let six = lines[lines.len().saturating_sub(6)];
        (scenes.iter().rev().find(|s| **s < last).map_or(six, |s| (s + 1).max(six)), total)
    } else {
        let six = lines[(lines.len() - 1).min(5)] + 1;
        (first, scenes.iter().find(|s| **s > first).map_or(six, |s| (*s).min(six)))
    })
}

type Call<'a> = &'a dyn Fn(&AiConfig, &str, &[ChatMessage]) -> Result<String, String>;

/// Three different openings / endings.
pub fn variants(cfg: &AiConfig, current: &str, range: (usize, usize), ending: bool, wish: &str, call: Call) -> Result<Vec<Variant>, String> {
    let all: Vec<&str> = current.lines().collect();
    let (a, b) = (range.0.min(all.len()), range.1.min(all.len()));
    let what = if ending { "オチ（終わり方）" } else { "冒頭（つかみ）" };
    let mut msg = format!(
        "次の動画の{what}を、方向性の違う3案で書き直してください。\n\
         書き直す部分（{}〜{}行目）:\n```\n{}\n```\n\n動画全体:\n```\n{current}\n```\n\n\
         JSON だけを出力してください。形式: {{\"variants\": [{{\"title\": \"案の名前（10文字以内）\", \"reason\": \"なぜ良いか（30文字以内）\", \"script\": \"置き換える部分だけの YKScript（改行は \\n）\"}}]}}\n\
         script には @project と @character を含めず、既存のキャラクターIDだけを使ってください。",
        a + 1,
        b,
        all[a..b].join("\n")
    );
    if !wish.trim().is_empty() {
        msg.push_str(&format!("\n希望: {wish}"));
    }
    let mut msgs = vec![ChatMessage { role: "user".into(), content: msg }];
    let mut problem = String::new();
    for attempt in 0..2 {
        phase(if attempt == 0 { "3つの案を考えています" } else { "案を直しています" });
        let reply = call(cfg, &system_prompt(), &msgs)?;
        let mut out = vec![];
        problem.clear();
        for v in first_json(&reply).and_then(|v| v["variants"].as_array().cloned()).unwrap_or_default().into_iter().take(3) {
            let (part, _) = take_reasons(v["script"].as_str().unwrap_or_default().trim());
            let mut full: Vec<&str> = all[..a].to_vec();
            full.extend(part.lines());
            full.extend(&all[b..]);
            let script = full.join("\n");
            match script::parse(&script) {
                Ok(p) if !part.is_empty() => {
                    let before = script::parse(&all[..a].join("\n")).map(|p| p.lines().len()).unwrap_or(0);
                    let n = script::parse(&full[..a + part.lines().count()].join("\n")).map(|p| p.lines().len()).unwrap_or(0);
                    let lines = p.lines()[before.min(n)..n].iter().filter_map(|i| i.as_line()).map(|l| (l.character.clone(), l.text.clone())).collect();
                    let diff = line_diff(current, &script);
                    let reason = v["reason"].as_str().unwrap_or_default().to_string();
                    let mut h = hunks(&diff, &[]);
                    h.iter_mut().for_each(|h| h.reason = reason.clone());
                    out.push(Variant { title: v["title"].as_str().unwrap_or("案").into(), reason, script, hunks: h, diff, lines });
                }
                Ok(_) => problem.push_str("script が空です\n"),
                Err(e) => problem.push_str(&e.iter().map(|e| e.message.clone() + "\n").collect::<String>()),
            }
        }
        if out.len() >= 2 {
            return Ok(out);
        }
        if problem.is_empty() {
            problem = "variants を3つ含む JSON を出力してください".into();
        }
        msgs.push(ChatMessage { role: "assistant".into(), content: reply });
        msgs.push(ChatMessage { role: "user".into(), content: format!("使えない案がありました。直した JSON をもう一度出力してください。\n{problem}") });
    }
    Err(format!("AI の案を使えませんでした: {problem}"))
}

/// Review of the whole script: (1-based script line, level, message, suggestion).
pub fn review(cfg: &AiConfig, current: &str, call: Call) -> Result<Vec<(usize, String, String, String)>, String> {
    phase("動画を見直しています");
    let numbered: String = current.lines().enumerate().map(|(i, l)| format!("{:>4}| {l}\n", i + 1)).collect();
    let msg = format!(
        "この動画を、初めて見る視聴者の目で厳しくレビューしてください。退屈・分かりにくい・事実があやしい・つながりが悪い・演出が足りない（または過剰な）箇所を、重要な順に最大12件。良い点は不要です。\n\
         JSON だけを出力: {{\"findings\": [{{\"line\": 行番号, \"level\": \"warning か info\", \"message\": \"問題（40文字以内）\", \"suggestion\": \"どう直すか（60文字以内）\"}}]}}\n\n```\n{numbered}```"
    );
    let reply = call(cfg, "あなたは経験豊富なゆっくり動画の編集者です。具体的で、すぐ直せる指摘だけをします。", &[ChatMessage { role: "user".into(), content: msg }])?;
    let v = first_json(&reply).ok_or("AI の出力を読めませんでした。もう一度試してください")?;
    let s = |v: &Value| v.as_str().unwrap_or_default().to_string();
    Ok(v["findings"].as_array().cloned().unwrap_or_default().iter().take(20).map(|f| (f["line"].as_u64().unwrap_or(1) as usize, s(&f["level"]), s(&f["message"]), s(&f["suggestion"]))).collect())
}

/// Do two scripts have the same dialogue?
pub fn same_dialogue(a: &str, b: &str) -> bool {
    let d = |s: &str| script::parse(s).ok().map(|p| p.lines().iter().filter_map(|l| l.as_line()).map(|l| (l.character.clone(), l.text.clone())).collect::<Vec<_>>());
    matches!((d(a), d(b)), (Some(x), Some(y)) if x == y)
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
    fn reasons_become_cards_and_merge() {
        let old = "@character id=a name=\"A\"\na: いち\na: に\na: さん";
        let fake = |_: &AiConfig, _: &str, _: &[ChatMessage]| -> Result<String, String> {
            Ok("直した\n```ykscript\n@character id=a name=\"A\"\n#! 元気に\na(happy): いち！\na: に\n#! 締めを追加\na: さん\na: おわり\n```".into())
        };
        let r = co_create(&AiConfig::default(), &[], old, "直して", &fake).unwrap();
        assert!(!r.script.as_ref().unwrap().contains("#!"));
        assert_eq!(r.hunks.len(), 2);
        assert_eq!((r.hunks[0].reason.as_str(), r.hunks[0].line), ("元気に", 2));
        assert_eq!(r.hunks[1].reason, "締めを追加");
        assert_eq!(merge(&r.diff, &[]), old);
        assert_eq!(&merge(&r.diff, &[0, 1]), r.script.as_ref().unwrap());
        assert_eq!(merge(&r.diff, &[1]), format!("{old}\na: おわり"));
    }

    #[test]
    fn stream_parsing() {
        let ok = "event: message_start\ndata: {\"type\":\"message_start\"}\n\ndata: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"thinking_delta\",\"thinking\":\"x\"}}\ndata: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"こん\"}}\ndata: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"にちは\"}}\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"}}\ndata: {\"type\":\"message_stop\"}\n";
        assert_eq!(read_stream(ok.as_bytes()).unwrap(), "こんにちは");
        assert!(read_stream(ok.replace("end_turn", "refusal").as_bytes()).unwrap_err().contains("断り"));
        assert!(read_stream(ok.replace("end_turn", "max_tokens").as_bytes()).unwrap_err().contains("長すぎ"));
        assert!(read_stream(&ok.as_bytes()[..ok.len() - 40]).unwrap_err().contains("切れ"));
    }

    #[test]
    fn three_openings_and_review() {
        let cur = "@character id=a name=\"A\"\n@scene \"導入\"\na: いち\na: に\n@scene \"本編\"\na: さん";
        let p = script::parse(cur).unwrap();
        let (_, map) = script::to_script_map(&p);
        // the canonical script has its own line numbers
        let canon = script::to_script(&p);
        let total = canon.lines().count();
        let rg = passage(&p, &map, total, false).unwrap();
        let part: Vec<&str> = canon.lines().skip(rg.0).take(rg.1 - rg.0).collect();
        assert_eq!(part.iter().filter(|l| l.starts_with("a")).count(), 2, "{part:?}");
        assert!(!part.iter().any(|l| l.contains("本編")));
        let end = passage(&p, &map, total, true).unwrap();
        assert!(canon.lines().nth(end.0).unwrap().contains("さん"));
        let fake = |_: &AiConfig, _: &str, _: &[ChatMessage]| -> Result<String, String> {
            Ok(r#"{"variants":[{"title":"驚き","reason":"引きつける","script":"a(surprised): えっ！\na: なに"},{"title":"静か","reason":"r","script":"a: ふう"},{"title":"壊れ","reason":"r","script":"zz: x"}]}"#.into())
        };
        let v = variants(&AiConfig::default(), &canon, rg, false, "", &fake).unwrap();
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].lines, vec![("a".into(), "えっ！".into()), ("a".into(), "なに".into())]);
        assert!(v[0].script.contains("さん") && !v[0].script.contains("いち"));
        let fake = |_: &AiConfig, _: &str, _: &[ChatMessage]| -> Result<String, String> { Ok("```json\n{\"findings\":[{\"line\":3,\"level\":\"warning\",\"message\":\"m\",\"suggestion\":\"s\"}]}\n```".into()) };
        assert_eq!(review(&AiConfig::default(), &canon, &fake).unwrap(), vec![(3, "warning".into(), "m".into(), "s".into())]);
    }

    #[test]
    fn missing_key() {
        assert!(call_claude(&AiConfig::default(), "", &[]).unwrap_err().contains("API キー"));
    }
}
