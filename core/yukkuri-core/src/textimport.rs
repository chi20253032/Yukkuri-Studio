//! Import dialogue from plain text, CSV and SRT.

use crate::model::{Character, Expression};

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Imported {
    pub character: String,
    pub text: String,
    pub expression: Expression,
}

/// UTF-8 (with or without BOM), UTF-16 with BOM, otherwise Shift_JIS (common on Windows).
pub fn decode(bytes: &[u8]) -> String {
    if let Some((enc, _)) = encoding_rs::Encoding::for_bom(bytes) {
        return enc.decode(bytes).0.into_owned();
    }
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => encoding_rs::SHIFT_JIS.decode(bytes).0.into_owned(),
    }
}

/// CSV / TSV records (RFC 4180 quoting).
fn csv(text: &str) -> Vec<Vec<String>> {
    let sep = if text.lines().next().is_some_and(|l| l.contains('\t')) { '\t' } else { ',' };
    let (mut rows, mut row, mut cur, mut q) = (vec![], vec![], String::new(), false);
    let mut it = text.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '"' if q && it.peek() == Some(&'"') => {
                cur.push('"');
                it.next();
            }
            '"' if q => q = false,
            '"' if cur.is_empty() => q = true,
            '\r' if !q => {}
            '\n' if !q => {
                row.push(std::mem::take(&mut cur));
                rows.push(std::mem::take(&mut row));
            }
            c if c == sep && !q => row.push(std::mem::take(&mut cur)),
            c => cur.push(c),
        }
    }
    row.push(cur);
    rows.push(row);
    rows.retain(|r| r.iter().any(|c| !c.trim().is_empty()));
    rows
}

/// Turn a file's text into dialogue. Speakers are matched by name or id; lines without a known
/// speaker alternate between the first two characters.
pub fn parse(text: &str, ext: &str, chars: &[Character]) -> Vec<Imported> {
    let find = |n: &str| {
        let n = n.trim().trim_matches(|c| "「」【】[]".contains(c));
        chars.iter().find(|c| c.name == n || c.id == n).map(|c| c.id.clone())
    };
    let mut raw: Vec<(Option<String>, String, Expression)> = vec![];
    let split = |l: &str| -> (Option<String>, String) {
        for sep in ['：', ':', '「', '\t'] {
            if let Some((a, b)) = l.split_once(sep) {
                if let Some(id) = find(a) {
                    let b = if sep == '「' { b.trim_end().trim_end_matches('」') } else { b };
                    return (Some(id), b.trim().to_string());
                }
            }
        }
        (None, l.trim().to_string())
    };
    match ext {
        "csv" | "tsv" => {
            let mut rows = csv(text);
            // optional header
            if rows.first().is_some_and(|r| r.iter().any(|c| ["セリフ", "text", "台詞", "本文"].contains(&c.trim().to_lowercase().as_str()))) {
                rows.remove(0);
            }
            for r in rows {
                let c = |i: usize| r.get(i).map(|s| s.trim().replace('\n', "\\n")).unwrap_or_default();
                if r.len() == 1 {
                    let (who, t) = split(&c(0));
                    raw.push((who, t, Expression::Normal));
                } else {
                    raw.push((find(&c(0)), c(1), Expression::parse(&c(2)).unwrap_or_default()));
                }
            }
        }
        "srt" | "vtt" => {
            let clean = text.replace("\r\n", "\n");
            for block in clean.split("\n\n") {
                let lines: Vec<&str> = block.lines().collect();
                let Some(i) = lines.iter().position(|l| l.contains("-->")) else { continue };
                let body = lines[i + 1..].iter().map(|l| strip_tags(l).trim().to_string()).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("");
                let (who, t) = split(&body);
                raw.push((who, t, Expression::Normal));
            }
        }
        _ => {
            for l in text.lines() {
                let l = l.trim();
                if l.is_empty() || l.starts_with('#') {
                    continue;
                }
                let (who, t) = split(l);
                raw.push((who, t, Expression::Normal));
            }
        }
    }
    let pair: Vec<&String> = chars.iter().take(2).map(|c| &c.id).collect();
    if pair.is_empty() {
        return vec![];
    }
    let mut turn = 0;
    raw.into_iter()
        .filter(|r| !r.1.is_empty())
        .map(|(who, text, expression)| {
            let character = who.unwrap_or_else(|| pair[turn % pair.len()].clone());
            // the next unnamed line goes to the other one
            turn = pair.iter().position(|p| **p == character).map_or(turn, |i| i) + 1;
            Imported { character, text, expression }
        })
        .collect()
}

fn strip_tags(s: &str) -> String {
    let mut out = String::new();
    let mut tag = false;
    for c in s.chars() {
        match c {
            '<' => tag = true,
            '>' if tag => tag = false,
            c if !tag => out.push(c),
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chars() -> Vec<Character> {
        vec![Character::preset_a(), Character::preset_b()]
    }

    #[test]
    fn text_with_and_without_names() {
        let v = parse("霊夢：こんにちは\n魔理沙「よう」\n名前なし\n\n# コメント\n時刻: 12:30", "txt", &chars());
        let who: Vec<&str> = v.iter().map(|i| i.character.as_str()).collect();
        assert_eq!(who, ["reimu", "marisa", "reimu", "marisa"]);
        assert_eq!(v[1].text, "よう");
        assert_eq!(v[3].text, "時刻: 12:30");
    }

    #[test]
    fn csv_quotes_and_header() {
        let v = parse("キャラ,セリフ,表情\r\n霊夢,\"あ,\"\"い\"\"\nう\",happy\r\n魔理沙,ええ,", "csv", &chars());
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].text, "あ,\"い\"\\nう");
        assert_eq!(v[0].expression, Expression::Happy);
    }

    #[test]
    fn srt_and_sjis() {
        let v = parse("1\r\n00:00:01,000 --> 00:00:02,000\r\n<i>霊夢: やあ</i>\r\n\r\n2\r\n00:00:03,000 --> 00:00:04,000\r\nうん\r\n", "srt", &chars());
        assert_eq!(v.iter().map(|i| i.text.as_str()).collect::<Vec<_>>(), ["やあ", "うん"]);
        assert_eq!(v[1].character, "marisa");
        assert_eq!(decode(&encoding_rs::SHIFT_JIS.encode("霊夢です").0), "霊夢です");
        assert_eq!(decode("霊夢".as_bytes()), "霊夢");
    }
}
