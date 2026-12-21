//! Перенос отметок из других журналов (как marks_import.py): каждая запись сопоставляется с точкой основной базы.
//! Понимает:
//!   * профиль (JSON: collected / postponed / review — номера базы);
//!   * собственный профиль (JSON: states);
//!   * CSV с колонками id / status или x / y;
//!   * JSON-список номеров или объектов {id|x,y, status};
//!   * просто текст: номера через пробел, запятую или с новой строки.
//! Сопоставление: номер основной базы (= номер silverpalacetracker) → id silverpalace.gg (t11114501) →
//! id вики (6000000002543 = точка 2543) → координаты в радиусе 3 ед.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use fancy_regex::Regex;
use serde_json::Value;

use crate::markers::Marker;

const WIKI_BASE: i64 = 6_000_000_000_000;

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub r#ref: Option<String>,
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub status: String,
}

impl Entry {
    fn id(r: impl Into<String>, status: &str) -> Entry {
        Entry { r#ref: Some(r.into()), x: None, y: None, status: status.into() }
    }
}

#[derive(Debug, Default)]
pub struct MatchResult {
    /// id базы → статус
    pub matched: BTreeMap<i64, String>,
    pub unmatched: Vec<Entry>,
    pub source: String,
}

impl MatchResult {
    pub fn count(&self, st: &str) -> usize {
        self.matched.values().filter(|s| *s == st).count()
    }
}

fn status_word(s: &str) -> Option<&'static str> {
    Some(match s.trim().to_lowercase().as_str() {
        "collected" | "взято" | "done" | "found" | "taken" => "collected",
        "postponed" | "отложено" | "skip" => "postponed",
        "review" | "на проверке" | "check" => "review",
        _ => return None,
    })
}

/// Текст файла: UTF-8 (с BOM и без), UTF-16, Windows-1251.
pub fn decode(raw: &[u8]) -> String {
    if raw.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(&raw[3..]).into_owned();
    }
    if raw.starts_with(&[0xFF, 0xFE]) || raw.starts_with(&[0xFE, 0xFF]) {
        let enc = if raw[0] == 0xFF { encoding_rs::UTF_16LE } else { encoding_rs::UTF_16BE };
        return enc.decode(&raw[2..]).0.into_owned();
    }
    match std::str::from_utf8(raw) {
        Ok(s) => s.to_string(),
        Err(_) => encoding_rs::WINDOWS_1251.decode(raw).0.into_owned(),
    }
}

pub fn parse_file(path: &Path) -> std::io::Result<(Vec<Entry>, String)> {
    let raw = std::fs::read(path)?;
    let ext = path.extension().map(|e| format!(".{}", e.to_string_lossy().to_lowercase())).unwrap_or_default();
    Ok(parse_text(&decode(&raw), &ext))
}

pub fn parse_text(text: &str, suffix: &str) -> (Vec<Entry>, String) {
    let t = text.trim();
    if t.starts_with('{') || t.starts_with('[') {
        if let Ok(v) = serde_json::from_str::<Value>(t) {
            return from_json(&v);
        }
    }
    let first = t.lines().next().unwrap_or("");
    let header = Regex::new(r"(?i)\b(id|x)\b").unwrap();
    if suffix == ".csv" || (first.contains(',') && header.is_match(first).unwrap_or(false)) {
        let rows = from_csv(t);
        if !rows.is_empty() {
            return (rows, "CSV".into());
        }
    }
    let re = Regex::new(r"#?(\d{1,13}|t\d{6,})").unwrap();
    let out = re.captures_iter(t).filter_map(|c| c.ok()).filter_map(|c| c.get(1).map(|m| Entry::id(m.as_str(), "collected"))).collect();
    (out, "список номеров".into())
}

fn num_or_str(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn from_json(d: &Value) -> (Vec<Entry>, String) {
    let mut out = Vec::new();
    if let Some(o) = d.as_object() {
        if ["collected", "postponed", "review"].iter().any(|k| o.contains_key(*k)) {
            for st in ["collected", "postponed", "review"] {
                for i in o.get(st).and_then(Value::as_array).into_iter().flatten() {
                    if let Some(r) = num_or_str(i) {
                        out.push(Entry::id(r, st));
                    }
                }
            }
            return (out, "профиль (collected / postponed / review)".into());
        }
        if let Some(states) = o.get("states").and_then(Value::as_object) {
            for (k, v) in states {
                if let Some(st) = v.as_str().filter(|s| matches!(*s, "collected" | "postponed" | "review")) {
                    out.push(Entry::id(k.clone(), st));
                }
            }
            return (out, "профиль SvinoPonos".into());
        }
    }
    let items: Vec<Value> = match d {
        Value::Array(a) => a.clone(),
        Value::Object(o) => o.values().find_map(|v| v.as_array().cloned()).unwrap_or_default(),
        _ => vec![],
    };
    for it in items {
        match &it {
            Value::String(_) | Value::Number(_) => out.push(Entry::id(num_or_str(&it).unwrap(), "collected")),
            Value::Object(o) => {
                if o.get("done") == Some(&Value::Bool(false)) || o.get("collected") == Some(&Value::Bool(false)) {
                    continue;
                }
                let st = o.get("status").or(o.get("state")).and_then(Value::as_str).and_then(status_word).unwrap_or("collected");
                let r = o.get("id").or(o.get("marker")).or(o.get("marker_id")).and_then(num_or_str);
                let f = |k: &str| o.get(k).and_then(|v| v.as_f64().or_else(|| v.as_str()?.parse().ok()));
                out.push(Entry { r#ref: r, x: f("x"), y: f("y"), status: st.into() });
            }
            _ => {}
        }
    }
    (out, "JSON".into())
}

fn from_csv(t: &str) -> Vec<Entry> {
    let mut rd = csv::ReaderBuilder::new().flexible(true).from_reader(t.as_bytes());
    let Ok(headers) = rd.headers().cloned() else { return vec![] };
    let cols: HashMap<String, usize> = headers.iter().enumerate().map(|(i, h)| (h.trim().to_lowercase(), i)).collect();
    let mut out = Vec::new();
    for rec in rd.records().flatten() {
        let g = |k: &str| cols.get(k).and_then(|&i| rec.get(i)).map(|s| s.trim().to_string()).unwrap_or_default();
        let st = if cols.contains_key("status") { status_word(&g("status")).unwrap_or("collected") } else { "collected" };
        let (x, y) = (g("x"), g("y"));
        out.push(Entry {
            r#ref: Some(g("id")).filter(|s| !s.is_empty()),
            x: x.parse().ok(),
            y: y.parse().ok(),
            status: st.into(),
        });
    }
    out
}

fn strip_letters(s: &str) -> &str {
    s.trim_start_matches(|c: char| c.is_ascii_lowercase())
}

/// Сопоставление с базой. Номера убранных дублей (markers::dedupe) переводятся в номер оставленной записи.
pub fn match_entries(entries: &[Entry], markers: &[Marker], source: &str) -> MatchResult {
    match_entries_with(entries, markers, source, crate::markers::resolve_id)
}

/// Как match_entries, но с явной заменой номеров дублей (для проверок).
pub fn match_entries_with(entries: &[Entry], markers: &[Marker], source: &str, resolve: impl Fn(i64) -> i64) -> MatchResult {
    let by_id: HashMap<i64, &Marker> = markers.iter().map(|m| (m.id, m)).collect();
    let by_gg: HashMap<&str, &Marker> = markers.iter()
        .filter_map(|m| m.extra.get("gg_id").filter(|s| !s.is_empty()).map(|g| (strip_letters(g), m))).collect();
    let by_wiki: HashMap<&str, &Marker> = markers.iter()
        .filter_map(|m| m.extra.get("wiki_id").filter(|s| !s.is_empty()).map(|w| (w.as_str(), m))).collect();
    let rank = |s: &str| match s {
        "collected" => 3,
        "review" => 2,
        _ => 1,
    };
    let mut res = MatchResult { source: source.into(), ..Default::default() };
    for e in entries {
        let mut m: Option<&Marker> = None;
        if let Some(r) = &e.r#ref {
            let r = r.trim().trim_start_matches('#');
            let n: Option<i64> = r.parse().ok().filter(|_| r.chars().all(|c| c.is_ascii_digit()));
            // номер трекера (и номер вики 6000000000000+N) — через таблицу дублей
            let own = n.filter(|_| r.len() <= 6).map(&resolve);
            let wiki = n.filter(|&n| n > WIKI_BASE).map(|n| resolve(n - WIKI_BASE));
            m = match (own, wiki) {
                (Some(id), _) if by_id.contains_key(&id) => by_id.get(&id).copied(),
                (_, Some(id)) if by_id.contains_key(&id) => by_id.get(&id).copied(),
                _ => by_gg.get(strip_letters(r)).or(by_wiki.get(r)).copied(),
            };
        }
        if m.is_none() {
            if let (Some(x), Some(y)) = (e.x, e.y) {
                let mut bd = 3.0;
                for c in markers {
                    let d = (c.x - x).hypot(c.y - y);
                    if d <= bd {
                        (m, bd) = (Some(c), d);
                    }
                }
            }
        }
        match m {
            None => res.unmatched.push(e.clone()),
            Some(m) => {
                let better = res.matched.get(&m.id).is_none_or(|p| rank(&e.status) > rank(p));
                if better {
                    res.matched.insert(m.id, e.status.clone());
                }
            }
        }
    }
    res
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk(id: i64, x: f64, y: f64) -> Marker {
        let mut m = Marker::simple(id, x, y, 2, "surface", "verified", "Луг");
        m.extra.insert("gg_id".into(), format!("t{}", 11114000 + id));
        m.extra.insert("wiki_id".into(), (WIKI_BASE + id).to_string());
        m
    }

    #[test]
    fn formats_and_matching() {
        let ms = vec![mk(2401, 100.0, 200.0), mk(2402, 300.0, 400.0), mk(7, 10.0, 10.0)];
        let (e, src) = parse_text("#2401, 2402\n7", "");
        assert_eq!(src, "список номеров");
        assert_eq!(match_entries(&e, &ms, &src).matched.len(), 3);
        let (e, _) = parse_text(r#"{"collected":[2401],"postponed":["2402"]}"#, ".json");
        let r = match_entries(&e, &ms, "");
        assert_eq!(r.matched[&2402], "postponed");
        let (e, _) = parse_text(r#"{"version":1,"states":{"2401":"review","7":"remaining"}}"#, ".json");
        assert_eq!(e.len(), 1);
        let (e, src) = parse_text("id,status\n2401,взято\nt11116402,done\n", ".csv");
        assert_eq!(src, "CSV");
        let r = match_entries(&e, &ms, &src);
        assert_eq!(r.matched.len(), 2, "{r:?}");
        let (e, _) = parse_text(r#"[{"x":301.5,"y":399,"status":"skip"},{"id":"6000000002401"},{"id":999999}]"#, "");
        let r = match_entries(&e, &ms, "");
        assert_eq!(r.matched[&2402], "postponed");
        assert_eq!(r.matched[&2401], "collected");
        assert_eq!(r.unmatched.len(), 1);
        // повтор с более «сильным» статусом побеждает
        let (e, _) = parse_text(r#"{"postponed":[7],"collected":[7]}"#, "");
        assert_eq!(match_entries(&e, &ms, "").matched[&7], "collected");
        assert_eq!(decode(&[0xCF, 0xF0, 0xE8]), "При");
    }

    #[test]
    fn duplicate_ids_resolve_to_kept() {
        // 2403 и 9 — убранные дубли записей 2401 и 7 (markers::dedupe)
        let ms = vec![mk(2401, 100.0, 200.0), mk(7, 10.0, 10.0)];
        let alias: HashMap<i64, i64> = [(2403, 2401), (9, 7)].into();
        let resolve = |id: i64| alias.get(&id).copied().unwrap_or(id);
        let (e, _) = parse_text(r#"{"collected":[2403],"review":["9"],"postponed":["6000000002403"]}"#, ".json");
        let r = match_entries_with(&e, &ms, "", resolve);
        assert!(r.unmatched.is_empty(), "{r:?}");
        assert_eq!(r.matched[&2401], "collected");
        assert_eq!(r.matched[&7], "review");
        assert_eq!(r.matched.len(), 2);
        // без таблицы дублей номер 2403 не находится
        let (e, _) = parse_text("2403", "");
        assert_eq!(match_entries_with(&e, &ms, "", |i| i).unmatched.len(), 1);
    }
}
