//! Что игра засчитывает в «Исследование города» (100% по районам) и сколько этого в каждом районе.
//!
//! Встроенная копия таблицы — из Python-версии; свежая лежит в exploration.json в папке приложения
//! (её сохраняет обновление точек).

use std::collections::{BTreeMap, HashMap};
use std::sync::LazyLock;

use serde_json::Value;

use crate::markers::Marker;
use crate::paths;
use crate::planner::prune_surplus;

static BUILTIN: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../data/exploration_default.json")).expect("exploration_default.json")
});

/// вид задания → type_id
pub fn kind_type() -> Vec<(String, i64)> {
    BUILTIN["kind_type"].as_object().unwrap().iter().map(|(k, v)| (k.clone(), v.as_i64().unwrap())).collect()
}

pub fn facet_ru(facet: &str) -> String {
    BUILTIN["facet_ru"].get(facet).and_then(Value::as_str).unwrap_or(facet).to_string()
}

/// Название группы на языке интерфейса; английское — как в игре («perilous-personage» → «Perilous Personage»).
pub fn facet_name(facet: &str) -> String {
    if !crate::i18n::is_en() {
        return facet_ru(facet);
    }
    facet
        .split('-')
        .map(|w| {
            let mut c = w.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn districts_en() -> Vec<String> {
    BUILTIN["districts_en"].as_array().unwrap().iter().filter_map(|v| v.as_str().map(str::to_string)).collect()
}

/// Одна строка таблицы: группа, всего по игре, сколько в каждом районе.
#[derive(Debug, Clone)]
pub struct Kind {
    pub facet: String,
    pub total: i64,
    pub per_district: HashMap<String, i64>,
}

/// Таблица по видам в исходном порядке.
pub type Table = Vec<(String, Kind)>;

fn parse(v: &Value) -> Option<Table> {
    let obj = v.as_object()?;
    if obj.len() < 20 {
        return None;
    }
    obj.iter()
        .map(|(k, row)| {
            let a = row.as_array()?;
            let per = a.get(2)?.as_object()?.iter().map(|(d, n)| (d.clone(), n.as_i64().unwrap_or(0))).collect();
            Some((k.clone(), Kind { facet: a.first()?.as_str()?.to_string(), total: a.get(1)?.as_i64()?, per_district: per }))
        })
        .collect()
}

/// Свежая таблица из exploration.json, иначе встроенная.
pub fn load() -> Table {
    if let Some(p) = paths::find_data_file("exploration.json") {
        if let Some(t) = std::fs::read_to_string(p).ok().and_then(|s| serde_json::from_str(&s).ok()).and_then(|v| parse(&v)) {
            return with_builtin_districts(t);
        }
    }
    parse(&BUILTIN["default"]).expect("встроенная таблица исследования")
}

/// silverpalace.life иногда отдаёт вид без разбивки по районам: тогда разбивка берётся из встроенной таблицы.
fn with_builtin_districts(mut t: Table) -> Table {
    let builtin = parse(&BUILTIN["default"]).unwrap_or_default();
    for (k, kind) in t.iter_mut() {
        if kind.per_district.is_empty() {
            if let Some((_, b)) = builtin.iter().find(|(bk, _)| bk == k) {
                kind.per_district = b.per_district.clone();
            }
        }
    }
    t
}

/// (взято, всего по игре, точек в базе) по районам и группам; группы в порядке таблицы.
pub fn progress(markers: &[Marker], status_of: impl Fn(i64) -> String, district_en_of: impl Fn(&str) -> String)
    -> BTreeMap<String, Vec<(String, [i64; 3])>> {
    let data = load();
    let kt: HashMap<i64, &str> = kind_type().into_iter().filter_map(|(k, t)| {
        data.iter().find(|(dk, _)| *dk == k).map(|(dk, _)| (t, dk.as_str()))
    }).collect();
    let kinds: HashMap<&str, &Kind> = data.iter().map(|(k, v)| (k.as_str(), v)).collect();
    let mut have: HashMap<(String, String), i64> = HashMap::new();
    let mut done: HashMap<(String, String), i64> = HashMap::new();
    for m in markers {
        let Some(kind) = kt.get(&m.type_id) else { continue };
        // пропавшие с трекера в «точек в базе» не считаем; взятые — считаем (раз взяли, точка была)
        if m.status == crate::importer::REMOVED_ON_TRACKER && status_of(m.id) != "collected" {
            continue;
        }
        let key = (district_en_of(&m.district), kinds[kind].facet.clone());
        *have.entry(key.clone()).or_default() += 1;
        if status_of(m.id) == "collected" {
            *done.entry(key).or_default() += 1;
        }
    }
    let known: std::collections::HashSet<String> = kind_type().into_iter().map(|(k, _)| k).collect();
    let mut out = BTreeMap::new();
    for d in districts_en() {
        let mut row: Vec<(String, [i64; 3])> = Vec::new();
        for (kind, k) in &data {
            if !known.contains(kind) {
                continue;
            }
            let pos = match row.iter().position(|(f, _)| *f == k.facet) {
                Some(p) => p,
                None => {
                    row.push((k.facet.clone(), [0, 0, 0]));
                    row.len() - 1
                }
            };
            row[pos].1[1] += k.per_district.get(&d).copied().unwrap_or(0);
        }
        for (facet, v) in row.iter_mut() {
            let key = (d.clone(), facet.clone());
            v[2] = have.get(&key).copied().unwrap_or(0);
            v[0] = done.get(&key).copied().unwrap_or(0).min(v[1]);
        }
        out.insert(d, row);
    }
    out
}

/// Какие из невзятых точек реально нужны для 100%: как только район закрыт по виду, остальные точки
/// этой группы не нужны; если их больше, чем осталось закрыть, лишние — самые сомнительные и далёкие.
pub fn quota_active(markers: &[Marker], status_of: impl Fn(i64) -> String, district_en_of: impl Fn(&str) -> String,
                    base_active: &[Marker]) -> Vec<Marker> {
    let data = load();
    let kinds: HashMap<&str, &Kind> = data.iter().map(|(k, v)| (k.as_str(), v)).collect();
    let kt: HashMap<i64, String> = kind_type().into_iter().filter(|(k, _)| kinds.contains_key(k.as_str()))
        .map(|(k, t)| (t, k)).collect();
    let mut collected: HashMap<(String, String), i64> = HashMap::new();
    for m in markers {
        if let Some(kind) = kt.get(&m.type_id) {
            if status_of(m.id) == "collected" {
                *collected.entry((district_en_of(&m.district), kind.clone())).or_default() += 1;
            }
        }
    }
    let mut free = Vec::new();
    let mut order: Vec<(String, String)> = Vec::new();
    let mut groups: HashMap<(String, String), Vec<Marker>> = HashMap::new();
    for m in base_active {
        match kt.get(&m.type_id) {
            None => free.push(m.clone()),
            Some(kind) => {
                let key = (district_en_of(&m.district), kind.clone());
                if !groups.contains_key(&key) {
                    order.push(key.clone());
                }
                groups.entry(key).or_default().push(m.clone());
            }
        }
    }
    let mut out = free;
    for key in order {
        let items = &groups[&key];
        let need = kinds[key.1.as_str()].per_district.get(&key.0).copied().unwrap_or(0)
            - collected.get(&key).copied().unwrap_or(0);
        if need < items.len() as i64 {
            out.extend(prune_surplus(items, need));
        } else {
            out.extend(items.iter().cloned());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_districts_come_from_builtin() {
        let mut v = BUILTIN["default"].clone();
        v["streetside-gossip"][2] = serde_json::json!({});
        let t = with_builtin_districts(parse(&v).unwrap());
        let g = &t.iter().find(|(k, _)| k == "streetside-gossip").unwrap().1;
        assert!(!g.per_district.is_empty());
    }
}
