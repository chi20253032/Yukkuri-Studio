//! Checks without AI: script lint and the pre-export check.

use crate::kana;
use crate::model::*;
use std::collections::HashMap;

#[derive(Debug, Clone, serde::Serialize, PartialEq)]
pub struct Finding {
    /// error | warning | info
    pub level: String,
    pub message: String,
    pub t: f64,
    pub id: Option<String>,
}

fn finding(level: &str, t: f64, id: Option<&str>, message: String) -> Finding {
    Finding { level: level.into(), message, t, id: id.map(String::from) }
}

fn is_kanji(c: char) -> bool {
    ('\u{4e00}'..='\u{9fff}').contains(&c) || c == '々'
}

fn short(s: &str) -> String {
    let v: String = s.chars().take(16).collect();
    if s.chars().count() > 16 { format!("{v}…") } else { v }
}

/// Long lines, repeats, monologues and words likely to be misread.
pub fn lint(p: &Project) -> Vec<Finding> {
    let mut out = vec![];
    let lines = p.lines();
    let mut seen: HashMap<String, f64> = HashMap::new();
    let mut run = 0;
    for (i, it) in lines.iter().enumerate() {
        let l = it.as_line().unwrap();
        let text = kana::display_text(&l.text);
        let n = text.chars().filter(|c| !c.is_whitespace()).count();
        let id = Some(it.id.as_str());
        if n == 0 {
            out.push(finding("warning", it.start, id, "セリフが空です".into()));
            continue;
        }
        if n > 45 {
            out.push(finding("warning", it.start, id, format!("セリフが長すぎます（{n}文字）。2つに分けると読みやすくなります: 「{}」", short(&text))));
        }
        let key: String = text.chars().filter(|c| c.is_alphanumeric()).collect();
        if key.chars().count() >= 6 {
            if let Some(t) = seen.insert(key, it.start) {
                out.push(finding("info", it.start, id, format!("{}秒のセリフと同じ内容です: 「{}」", t.round(), short(&text))));
            }
        }
        // reading still containing kanji = the dictionary did not know it
        let reading = kana::to_reading(l.reading.as_deref().unwrap_or(&l.text));
        let unread: String = reading.chars().filter(|c| is_kanji(*c)).take(6).collect();
        if !unread.is_empty() {
            out.push(finding("warning", it.start, id, format!("読み方が分からない字があります（{unread}）。{{漢字|よみ}} で読みを付けてください")));
        } else if l.reading.is_none() {
            let long: Vec<String> = kanji_runs(&l.text).into_iter().filter(|w| w.chars().count() >= 5).collect();
            if let Some(w) = long.first() {
                out.push(finding("info", it.start, id, format!("読み間違えやすい長い漢字の語です（{w} → {}）", kana::to_reading(w))));
            }
        }
        let same = i > 0 && lines[i - 1].as_line().is_some_and(|q| q.character == l.character);
        run = if same { run + 1 } else { 1 };
        if run == 6 && p.characters.len() > 1 {
            out.push(finding("info", it.start, id, "同じキャラが6回続けて話しています。掛け合いを入れるとテンポが良くなります".into()));
        }
        let end = |t: &str| t.chars().rev().filter(|c| !"。！？!?…".contains(*c)).take(3).collect::<String>();
        if i >= 2 {
            let e = end(&text);
            let prev: Vec<String> = lines[i - 2..i].iter().filter_map(|x| x.as_line()).map(|x| end(&kana::display_text(&x.text))).collect();
            if e.chars().count() == 3 && prev.iter().all(|x| *x == e) {
                out.push(finding("info", it.start, id, format!("語尾「{}」が3回続いています", e.chars().rev().collect::<String>())));
            }
        }
    }
    out
}

/// Kanji runs that have no explicit `{..|..}` reading.
fn kanji_runs(src: &str) -> Vec<String> {
    let mut out = vec![];
    for (surf, r) in kana::parse_markup(src).segments {
        if r.is_some() {
            continue;
        }
        let mut cur = String::new();
        for c in surf.chars().chain([' ']) {
            if is_kanji(c) {
                cur.push(c);
            } else if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
        }
    }
    out
}

/// Everything worth fixing before rendering.
pub fn preflight(p: &Project) -> Vec<Finding> {
    let mut out = vec![];
    if p.duration() <= 0.0 {
        return vec![finding("error", 0.0, None, "動画の中身がありません".into())];
    }
    let gone = crate::files::missing(p);
    for path in &gone {
        let user = p.items.iter().find(|i| {
            let mut one = Project { items: vec![(*i).clone()], characters: vec![], ..Project::new("") };
            let mut hit = false;
            crate::files::for_each_path(&mut one, |s| hit |= s == path);
            hit
        });
        let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
        out.push(finding("error", user.map_or(0.0, |i| i.start), user.map(|i| i.id.as_str()), format!("素材が見つかりません: {name}")));
    }
    for it in &p.items {
        if let ItemKind::Se { path, .. } | ItemKind::Bgm { path, .. } = &it.kind {
            if path.starts_with(crate::sfx::PREFIX) && !crate::sfx::exists(path) {
                out.push(finding("error", it.start, Some(&it.id), format!("内蔵の音が見つかりません: {path}")));
            }
        }
    }
    let lines = p.lines();
    for w in lines.windows(2) {
        let over = w[0].end() - w[1].start;
        if over > 0.05 {
            out.push(finding("warning", w[1].start, Some(&w[1].id), format!("セリフが{over:.1}秒重なっています")));
        }
    }
    // nothing audible or new for a long time
    let mut busy: Vec<(f64, f64)> = p.items.iter().filter(|i| matches!(i.kind, ItemKind::Line(_) | ItemKind::Video { .. } | ItemKind::Telop { .. } | ItemKind::Shape { .. } | ItemKind::Image { .. } | ItemKind::Scene { .. })).map(|i| (i.start, i.end())).collect();
    busy.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut t = 0.0f64;
    for (a, b) in busy.into_iter().chain([(p.duration(), p.duration())]) {
        if a - t > 4.0 {
            out.push(finding("warning", t, None, format!("{:.0}秒間、何も起こらない時間があります", a - t)));
        }
        t = t.max(b);
    }
    for l in p.tracks.iter() {
        let used = p.items.iter().any(|i| i.layer == l.layer);
        if used && (l.hidden || l.muted) {
            let name = if l.name.is_empty() { format!("レーン{}", l.layer + 1) } else { l.name.clone() };
            out.push(finding("info", 0.0, None, format!("「{name}」は{}のまま書き出されます", if l.hidden { "非表示" } else { "ミュート" })));
        }
    }
    if p.tracks.iter().any(|t| t.solo) {
        out.push(finding("warning", 0.0, None, "ソロ再生がオンです。ほかのレーンの音は書き出されません".into()));
    }
    out.extend(lint(p).into_iter().filter(|f| f.level == "warning"));
    out.sort_by_key(|f| match f.level.as_str() { "error" => 0, "warning" => 1, _ => 2 });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(t: f64, d: f64, c: &str, text: &str) -> Item {
        Item::new(layers::LINE, t, d, ItemKind::Line(Line { character: c.into(), text: text.into(), reading: None, expression: Expression::Normal, speed: None, pitch: None, volume: None, emphasis: vec![] }))
    }

    #[test]
    fn lint_finds_problems() {
        let mut p = Project::new("t");
        p.items.push(line(0.0, 2.0, "reimu", &"あ".repeat(60)));
        p.items.push(line(3.0, 2.0, "marisa", "これはおなじセリフです"));
        p.items.push(line(6.0, 2.0, "reimu", "これはおなじセリフです！"));
        let v = lint(&p);
        assert!(v.iter().any(|f| f.message.contains("長すぎ")));
        assert!(v.iter().any(|f| f.message.contains("同じ内容")));
    }

    #[test]
    fn preflight_finds_problems() {
        assert_eq!(preflight(&Project::new("t"))[0].level, "error");
        let mut p = Project::new("t");
        p.items.push(line(0.0, 2.0, "reimu", "やあ"));
        p.items.push(line(1.0, 2.0, "marisa", "うん"));
        p.items.push(line(20.0, 2.0, "marisa", "おそい"));
        p.items.push(Item::new(layers::SE, 1.0, 1.0, ItemKind::Se { path: "/none.wav".into(), volume: 1.0 }));
        p.tracks.push(Track { layer: layers::SE, muted: true, ..Default::default() });
        let v = preflight(&p);
        assert_eq!(v[0].level, "error");
        assert!(v[0].message.contains("none.wav") && v[0].id.is_some());
        for w in ["重なって", "何も起こらない", "ミュート"] {
            assert!(v.iter().any(|f| f.message.contains(w)), "{w}: {v:?}");
        }
    }
}
