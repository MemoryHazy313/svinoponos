//! Игровые названия районов и видов заданий, группы для оформления (таблицы из Python-версии).

use std::sync::LazyLock;

use serde_json::Value;

static G: LazyLock<Value> =
    LazyLock::new(|| serde_json::from_str(include_str!("../data/glossary.json")).expect("glossary.json"));

fn s<'a>(table: &str, key: &str) -> Option<&'a str> {
    G[table].get(key).and_then(Value::as_str)
}

/// Название района по-русски, как в игре. Принимает английское имя или название из CSV.
pub fn district_ru(name: &str) -> String {
    if let Some(ru) = s("district_en_ru", name) {
        return ru.to_string();
    }
    match s("csv_district_en", name) {
        Some(en) => s("district_en_ru", en).unwrap_or(name).to_string(),
        None => name.to_string(),
    }
}

/// Английское имя района (ключ для «Исследования города»).
pub fn district_en(name: &str) -> String {
    if G["district_en_ru"].get(name).is_some() {
        return name.to_string();
    }
    s("csv_district_en", name).unwrap_or(name).to_string()
}

pub fn type_ru(type_en: &str, fallback: &str) -> String {
    s("type_ru", type_en)
        .map(str::to_string)
        .unwrap_or_else(|| if fallback.is_empty() { type_en.to_string() } else { fallback.to_string() })
}

/// Название вида задания на языке интерфейса (по-английски — как в английском клиенте игры, type_en).
pub fn type_name(type_en: &str, type_ru_fallback: &str) -> String {
    if crate::i18n::is_en() && !type_en.trim().is_empty() {
        return type_en.to_string();
    }
    type_ru(type_en, type_ru_fallback)
}

/// Название района на языке интерфейса (английское — как в игре).
pub fn district_name(name: &str) -> String {
    if crate::i18n::is_en() { district_en(name) } else { district_ru(name) }
}

/// Группа вида задания: chest, safe, puzzle, combat, mail, lore, other (первое совпадение по порядку).
pub fn group_of(type_id: i64) -> String {
    if let Some(groups) = G["groups"].as_object() {
        for (g, ids) in groups {
            if ids.as_array().is_some_and(|a| a.iter().any(|v| v.as_i64() == Some(type_id))) {
                return g.clone();
            }
        }
    }
    "other".into()
}

pub fn group_ru(group: &str) -> String {
    s("group_ru", group).unwrap_or(group).to_string()
}

/// Название группы на языке интерфейса.
pub fn group_name(group: &str) -> String {
    if !crate::i18n::is_en() {
        return group_ru(group);
    }
    match group {
        "chest" => "Chests", "safe" => "Safes", "puzzle" => "Puzzles", "combat" => "Combat",
        "mail" => "Parcels and mail", "lore" => "Documents and errands", "other" => "Other",
        g => g,
    }.to_string()
}

/// Пометка «где точка» на языке интерфейса.
pub fn place_badge_name(hint: &str, layer: &str) -> String {
    crate::i18n::tr(&place_badge(hint, layer))
}

// ------------------------------------------------------------------ где точка относительно здания

static PLACE: LazyLock<Vec<(regex::Regex, &'static str)>> = LazyLock::new(|| {
    [
        (r"(?i)\b(roof|rooftop|on top of|крыш)", "на крыше"),
        (r"(?i)\b(tower|башн|bell)", "на башне"),
        (r"(?i)\b(balcon|балкон|porch|terrace|террас)", "на балконе"),
        (r"(?i)(underground|sewer|канализ|подвал|basement)", "под землёй"),
        (r"(?i)\b(inside|indoors|in the house|room|interior|внутри|в здании|window|окн)", "внутри здания"),
        (r"(?i)\b(upstairs|up the stairs|по лестнице|наверх|above|zipline|ascent device|grapple)", "наверху"),
    ]
    .into_iter()
    .map(|(r, t)| (regex::Regex::new(r).unwrap(), t))
    .collect()
});
static FLOOR: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(concat!(
        r"(?i)\b(\d)\s*(?:st|nd|rd|th|n)?\s*floor|(\d)\s*(?:-?й)?\s*этаж|last floor|",
        r"\b(first|second|third|fourth|fifth)\s+floor|\b(top|upper)\s+floor"
    ))
    .unwrap()
});

/// Короткая пометка: «на крыше», «2-й этаж», «внутри здания»…
pub fn place_badge(hint: &str, layer: &str) -> String {
    if layer == "sewer" {
        return "в канализации".into();
    }
    if let Some(c) = FLOOR.captures(hint) {
        let word = c.get(3).map(|m| m.as_str().to_lowercase());
        let n = c.get(1).or(c.get(2)).map(|m| m.as_str().to_string()).or_else(|| {
            word.and_then(|w| match w.as_str() {
                "first" => Some("1".into()), "second" => Some("2".into()), "third" => Some("3".into()),
                "fourth" => Some("4".into()), "fifth" => Some("5".into()), _ => None,
            })
        });
        return n.map_or("верхний этаж".into(), |n| format!("{n}-й этаж"));
    }
    PLACE.iter().find(|(r, _)| r.is_match(hint)).map_or(String::new(), |(_, t)| t.to_string())
}

/// ground | indoor | elevated | underground — грубый «уровень» точки по подсказке.
pub fn level_of(hint: &str, layer: &str) -> &'static str {
    let b = place_badge(hint, layer);
    match b.as_str() {
        "в канализации" | "под землёй" => "underground",
        "на крыше" | "на башне" | "на балконе" | "верхний этаж" | "наверху" => "elevated",
        "внутри здания" => "indoor",
        s if s.ends_with("-й этаж") => if s.starts_with("1-") { "indoor" } else { "elevated" },
        _ => "ground",
    }
}
