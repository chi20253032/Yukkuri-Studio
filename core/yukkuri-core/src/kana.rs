//! Japanese text → reading (hiragana) conversion and mora analysis.
//!
//! * `{漢字|かんじ}` inline ruby markup overrides the reading of a span.
//! * With the `kanji-dict` feature, kanji are read through morphological analysis (IPADIC).
//! * Numbers and latin letters are expanded into kana.
//! * The user dictionary (word → reading) is applied before analysis.

use once_cell::sync::Lazy;
use std::collections::BTreeMap;
use std::sync::RwLock;

/// Display text and reading segments extracted from inline markup.
#[derive(Debug, Clone, PartialEq)]
pub struct Parsed {
    pub display: String,
    /// (surface, forced reading)
    pub segments: Vec<(String, Option<String>)>,
}

pub fn parse_markup(src: &str) -> Parsed {
    let mut display = String::new();
    let mut segments = vec![];
    let mut buf = String::new();
    let mut chars = src.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '{' {
            let mut inner = String::new();
            let mut closed = false;
            for d in chars.by_ref() {
                if d == '}' {
                    closed = true;
                    break;
                }
                inner.push(d);
            }
            if closed {
                if let Some((surf, read)) = inner.split_once('|') {
                    if !buf.is_empty() {
                        segments.push((std::mem::take(&mut buf), None));
                    }
                    display.push_str(surf);
                    segments.push((surf.to_string(), Some(read.to_string())));
                    continue;
                }
            }
            buf.push('{');
            buf.push_str(&inner);
            display.push('{');
            display.push_str(&inner);
            if closed {
                buf.push('}');
                display.push('}');
            }
            continue;
        }
        buf.push(c);
        display.push(c);
    }
    if !buf.is_empty() {
        segments.push((buf, None));
    }
    Parsed { display, segments }
}

/// Strip markup, leaving the text that is displayed in subtitles.
pub fn display_text(src: &str) -> String {
    parse_markup(src).display
}

static USER_DICT: Lazy<RwLock<BTreeMap<String, String>>> = Lazy::new(|| RwLock::new(BTreeMap::new()));

pub fn set_user_dict(entries: BTreeMap<String, String>) {
    *USER_DICT.write().unwrap() = entries;
}

pub fn user_dict() -> BTreeMap<String, String> {
    USER_DICT.read().unwrap().clone()
}

pub fn kata_to_hira(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'ァ'..='ヶ' => char::from_u32(c as u32 - 0x60).unwrap_or(c),
            _ => c,
        })
        .collect()
}

pub fn hira_to_kata(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'ぁ'..='ゖ' => char::from_u32(c as u32 + 0x60).unwrap_or(c),
            _ => c,
        })
        .collect()
}

fn is_kana(c: char) -> bool {
    matches!(c, 'ぁ'..='ゖ' | 'ァ'..='ヺ' | 'ー')
}

const DIGITS: [&str; 10] = ["ぜろ", "いち", "に", "さん", "よん", "ご", "ろく", "なな", "はち", "きゅう"];

/// Read an integer in Japanese (supports up to 10^16).
pub fn number_to_kana(n: u64) -> String {
    if n == 0 {
        return "ぜろ".into();
    }
    fn under_10000(n: u64) -> String {
        let mut s = String::new();
        let units = [(1000, "せん"), (100, "ひゃく"), (10, "じゅう")];
        let mut rest = n;
        for (u, name) in units {
            let d = rest / u;
            rest %= u;
            if d == 0 {
                continue;
            }
            let special = match (u, d) {
                (1000, 3) => Some("さんぜん"),
                (1000, 8) => Some("はっせん"),
                (100, 3) => Some("さんびゃく"),
                (100, 6) => Some("ろっぴゃく"),
                (100, 8) => Some("はっぴゃく"),
                _ => None,
            };
            if let Some(sp) = special {
                s.push_str(sp);
            } else {
                if d > 1 {
                    s.push_str(DIGITS[d as usize]);
                }
                s.push_str(name);
            }
        }
        if rest > 0 {
            s.push_str(DIGITS[rest as usize]);
        }
        s
    }
    let big = [(1_0000_0000_0000u64, "ちょう"), (1_0000_0000, "おく"), (1_0000, "まん")];
    let mut s = String::new();
    let mut rest = n;
    for (u, name) in big {
        let d = rest / u;
        rest %= u;
        if d > 0 {
            s.push_str(&under_10000(d));
            s.push_str(name);
        }
    }
    s.push_str(&under_10000(rest));
    s
}

fn latin_to_kana(c: char) -> Option<&'static str> {
    Some(match c.to_ascii_lowercase() {
        'a' => "えー",
        'b' => "びー",
        'c' => "しー",
        'd' => "でぃー",
        'e' => "いー",
        'f' => "えふ",
        'g' => "じー",
        'h' => "えいち",
        'i' => "あい",
        'j' => "じぇー",
        'k' => "けー",
        'l' => "える",
        'm' => "えむ",
        'n' => "えぬ",
        'o' => "おー",
        'p' => "ぴー",
        'q' => "きゅー",
        'r' => "あーる",
        's' => "えす",
        't' => "てぃー",
        'u' => "ゆー",
        'v' => "ぶい",
        'w' => "だぶりゅー",
        'x' => "えっくす",
        'y' => "わい",
        'z' => "ぜっと",
        _ => return None,
    })
}

/// Normalize a raw reading so that it only contains characters AquesTalk accepts.
fn normalize_reading(src: &str) -> String {
    let mut out = String::new();
    let chars: Vec<char> = src.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_ascii_digit() || ('０'..='９').contains(&c) {
            let mut n = String::new();
            while i < chars.len() && (chars[i].is_ascii_digit() || ('０'..='９').contains(&chars[i])) {
                let d = chars[i];
                n.push(if d.is_ascii_digit() { d } else { char::from_u32(d as u32 - '０' as u32 + '0' as u32).unwrap() });
                i += 1;
            }
            // decimals
            if i + 1 < chars.len() && chars[i] == '.' && chars[i + 1].is_ascii_digit() {
                out.push_str(&number_to_kana(n.parse().unwrap_or(0)));
                out.push_str("てん");
                i += 1;
                while i < chars.len() && chars[i].is_ascii_digit() {
                    out.push_str(DIGITS[chars[i].to_digit(10).unwrap() as usize]);
                    i += 1;
                }
                continue;
            }
            match n.parse::<u64>() {
                Ok(v) if n.len() <= 16 => out.push_str(&number_to_kana(v)),
                _ => n.chars().for_each(|d| out.push_str(DIGITS[d.to_digit(10).unwrap() as usize])),
            }
            continue;
        }
        let c = if ('Ａ'..='ｚ').contains(&c) { char::from_u32(c as u32 - 0xFEE0).unwrap_or(c) } else { c };
        if let Some(k) = latin_to_kana(c) {
            out.push_str(k);
        } else if is_kana(c) {
            out.push(c);
        } else {
            match c {
                '、' | ',' | '，' => out.push('、'),
                '。' | '.' | '．' | '!' | '！' | '?' | '？' | '\n' => {
                    if c == '?' || c == '？' {
                        out.push('？');
                    } else {
                        out.push('。');
                    }
                }
                '%' | '％' => out.push_str("ぱーせんと"),
                '+' | '＋' => out.push_str("ぷらす"),
                '=' | '＝' => out.push_str("いこーる"),
                '&' | '＆' => out.push_str("あんど"),
                '〜' | '~' => out.push('ー'),
                _ => {} // drop unsupported symbols / unknown kanji
            }
        }
        i += 1;
    }
    let out = kata_to_hira(&out);
    // collapse repeated punctuation
    let mut res = String::new();
    for c in out.chars() {
        if matches!(c, '、' | '。' | '？') && res.chars().last().is_some_and(|p| matches!(p, '、' | '。' | '？')) {
            continue;
        }
        res.push(c);
    }
    res.trim_start_matches(['、', '。']).to_string()
}

#[cfg(feature = "kanji-dict")]
mod dict {
    use lindera::dictionary::load_dictionary;
    use lindera::mode::Mode;
    use lindera::segmenter::Segmenter;
    use once_cell::sync::Lazy;

    static SEG: Lazy<Option<Segmenter>> =
        Lazy::new(|| load_dictionary("embedded://ipadic").ok().map(|d| Segmenter::new(Mode::Normal, d, None)));

    pub fn read(text: &str) -> String {
        let Some(seg) = SEG.as_ref() else { return text.to_string() };
        let Ok(mut toks) = seg.segment(text.into()) else { return text.to_string() };
        let mut out = String::new();
        for t in toks.iter_mut() {
            let surface = t.surface.to_string();
            let det = t.details();
            // IPADIC: [pos, ..., base, reading, pronunciation]
            if det.len() >= 9 && det[8] != "*" {
                out.push_str(det[8]);
            } else if det.len() >= 8 && det[7] != "*" {
                out.push_str(det[7]);
            } else {
                out.push_str(&surface);
            }
        }
        out
    }
}

#[cfg(not(feature = "kanji-dict"))]
mod dict {
    pub fn read(text: &str) -> String {
        text.to_string()
    }
}

pub fn has_dictionary() -> bool {
    cfg!(feature = "kanji-dict")
}

/// Convert a line of text (with optional markup) into a hiragana reading.
pub fn to_reading(src: &str) -> String {
    let parsed = parse_markup(src);
    let udict = USER_DICT.read().unwrap();
    let mut raw = String::new();
    for (surf, forced) in parsed.segments {
        if let Some(r) = forced {
            raw.push_str(&r);
            continue;
        }
        // apply user dictionary (longest match first) by substituting markers
        let mut text = surf.clone();
        let mut keys: Vec<&String> = udict.keys().collect();
        keys.sort_by_key(|k| std::cmp::Reverse(k.chars().count()));
        let mut pieces: Vec<(String, bool)> = vec![(text.clone(), false)];
        for k in keys {
            let mut next = vec![];
            for (p, fixed) in pieces {
                if fixed || !p.contains(k.as_str()) {
                    next.push((p, fixed));
                    continue;
                }
                let parts: Vec<&str> = p.split(k.as_str()).collect();
                for (i, part) in parts.iter().enumerate() {
                    if !part.is_empty() {
                        next.push((part.to_string(), false));
                    }
                    if i + 1 < parts.len() {
                        next.push((udict[k].clone(), true));
                    }
                }
            }
            pieces = next;
        }
        text.clear();
        for (p, fixed) in pieces {
            if fixed {
                raw.push_str(&p);
            } else {
                raw.push_str(&dict::read(&p));
            }
        }
    }
    normalize_reading(&raw)
}

/// A single mora with its vowel class used for lip sync and synthesis.
#[derive(Debug, Clone, PartialEq)]
pub struct Mora {
    pub kana: String,
    pub consonant: &'static str,
    /// 'a','i','u','e','o' ; 'N' = ん ; 'Q' = っ ; '_' = pause ; '-' = long vowel
    pub vowel: char,
}

fn kana_info(c: char) -> Option<(&'static str, char)> {
    let table: &[(&str, &str, char)] = &[
        ("あ", "", 'a'), ("い", "", 'i'), ("う", "", 'u'), ("え", "", 'e'), ("お", "", 'o'),
        ("か", "k", 'a'), ("き", "k", 'i'), ("く", "k", 'u'), ("け", "k", 'e'), ("こ", "k", 'o'),
        ("が", "g", 'a'), ("ぎ", "g", 'i'), ("ぐ", "g", 'u'), ("げ", "g", 'e'), ("ご", "g", 'o'),
        ("さ", "s", 'a'), ("し", "sh", 'i'), ("す", "s", 'u'), ("せ", "s", 'e'), ("そ", "s", 'o'),
        ("ざ", "z", 'a'), ("じ", "j", 'i'), ("ず", "z", 'u'), ("ぜ", "z", 'e'), ("ぞ", "z", 'o'),
        ("た", "t", 'a'), ("ち", "ch", 'i'), ("つ", "ts", 'u'), ("て", "t", 'e'), ("と", "t", 'o'),
        ("だ", "d", 'a'), ("ぢ", "j", 'i'), ("づ", "z", 'u'), ("で", "d", 'e'), ("ど", "d", 'o'),
        ("な", "n", 'a'), ("に", "n", 'i'), ("ぬ", "n", 'u'), ("ね", "n", 'e'), ("の", "n", 'o'),
        ("は", "h", 'a'), ("ひ", "h", 'i'), ("ふ", "f", 'u'), ("へ", "h", 'e'), ("ほ", "h", 'o'),
        ("ば", "b", 'a'), ("び", "b", 'i'), ("ぶ", "b", 'u'), ("べ", "b", 'e'), ("ぼ", "b", 'o'),
        ("ぱ", "p", 'a'), ("ぴ", "p", 'i'), ("ぷ", "p", 'u'), ("ぺ", "p", 'e'), ("ぽ", "p", 'o'),
        ("ま", "m", 'a'), ("み", "m", 'i'), ("む", "m", 'u'), ("め", "m", 'e'), ("も", "m", 'o'),
        ("や", "y", 'a'), ("ゆ", "y", 'u'), ("よ", "y", 'o'),
        ("ら", "r", 'a'), ("り", "r", 'i'), ("る", "r", 'u'), ("れ", "r", 'e'), ("ろ", "r", 'o'),
        ("わ", "w", 'a'), ("ゐ", "w", 'i'), ("ゑ", "w", 'e'), ("を", "", 'o'), ("ゔ", "v", 'u'),
        ("ぁ", "", 'a'), ("ぃ", "", 'i'), ("ぅ", "", 'u'), ("ぇ", "", 'e'), ("ぉ", "", 'o'),
    ];
    let s = c.to_string();
    table.iter().find(|(k, _, _)| *k == s).map(|(_, c, v)| (*c, *v))
}

/// Split a hiragana reading into moras.
pub fn moras(reading: &str) -> Vec<Mora> {
    let chars: Vec<char> = kata_to_hira(reading).chars().collect();
    let mut out: Vec<Mora> = vec![];
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        match c {
            'ん' => out.push(Mora { kana: "ん".into(), consonant: "", vowel: 'N' }),
            'っ' => out.push(Mora { kana: "っ".into(), consonant: "", vowel: 'Q' }),
            'ー' => {
                let v = out.last().map(|m| if m.vowel.is_ascii_lowercase() { m.vowel } else { '-' }).unwrap_or('-');
                out.push(Mora { kana: "ー".into(), consonant: "", vowel: if v == '-' { 'a' } else { v } });
            }
            '、' | '。' | '？' | ' ' | '　' => out.push(Mora { kana: c.to_string(), consonant: "", vowel: '_' }),
            _ => {
                if let Some((cons, vowel)) = kana_info(c) {
                    // small ya/yu/yo/vowel merges into the preceding mora
                    if let Some(n) = next {
                        let small = match n {
                            'ゃ' => Some('a'),
                            'ゅ' => Some('u'),
                            'ょ' => Some('o'),
                            'ぁ' => Some('a'),
                            'ぃ' => Some('i'),
                            'ぇ' => Some('e'),
                            'ぉ' => Some('o'),
                            _ => None,
                        };
                        if let Some(v) = small {
                            if !cons.is_empty() || c == 'う' {
                                out.push(Mora { kana: format!("{c}{n}"), consonant: if cons.is_empty() { "w" } else { cons }, vowel: v });
                                i += 2;
                                continue;
                            }
                        }
                    }
                    out.push(Mora { kana: c.to_string(), consonant: cons, vowel });
                }
            }
        }
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markup() {
        let p = parse_markup("今日は{量子|りょうし}だぜ");
        assert_eq!(p.display, "今日は量子だぜ");
        assert_eq!(p.segments[1], ("量子".into(), Some("りょうし".into())));
        assert_eq!(display_text("{broken"), "{broken");
    }

    #[test]
    fn numbers() {
        assert_eq!(number_to_kana(0), "ぜろ");
        assert_eq!(number_to_kana(15), "じゅうご");
        assert_eq!(number_to_kana(300), "さんびゃく");
        assert_eq!(number_to_kana(1234), "せんにひゃくさんじゅうよん");
        assert_eq!(number_to_kana(20000), "にまん");
        assert_eq!(number_to_kana(100_000_000), "いちおく");
    }

    #[test]
    fn reading_basic() {
        assert_eq!(to_reading("ゆっくりしていってね！"), "ゆっくりしていってね。");
        assert_eq!(to_reading("{霊夢|れいむ}は3人"), if has_dictionary() { "れいむわさんにん" } else { "れいむはさん" });
        assert_eq!(to_reading("AI"), "えーあい");
        assert_eq!(to_reading("3.14"), "さんてんいちよん");
    }

    #[cfg(feature = "kanji-dict")]
    #[test]
    fn reading_kanji() {
        assert_eq!(to_reading("今日は量子コンピュータを解説するぜ"), "きょーわりょーしこんぴゅーたをかいせつするぜ");
    }

    #[test]
    fn user_dictionary() {
        let mut d = BTreeMap::new();
        d.insert("ゆ虐".to_string(), "ゆぎゃく".to_string());
        set_user_dict(d);
        assert!(to_reading("ゆ虐です").starts_with("ゆぎゃく"));
        set_user_dict(BTreeMap::new());
    }

    #[test]
    fn mora_split() {
        let m = moras("きょうはっぴー");
        let v: String = m.iter().map(|m| m.vowel).collect();
        assert_eq!(v, "ouaQii");
        assert_eq!(m[0].kana, "きょ");
        assert_eq!(moras("ん。").len(), 2);
    }
}
