//! Загрузка markers_cleaned.csv / markers_merged.csv и фильтры.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;

pub const REQUIRED: [&str; 5] = ["id", "x", "y", "zone", "type_id"];
pub const SEWER_PREFIX: &str = "Канализация · ";
/// `removed_on_tracker` — запись от трекера, которой там больше нет (ставит импорт по опции);
/// в фильтры по умолчанию (navigation.statuses) не входит, поэтому в маршруты не попадает.
pub const KNOWN_STATUSES: [&str; 7] = ["verified", "community", "disputed", "waiting", "site", "unknown", "removed_on_tracker"];
/// `tracker_id` — номер точки трекера (колонка появилась позже; в старых csv её нет).
pub const EXTRA_COLUMNS: [&str; 5] = ["sources", "gg_id", "wiki_id", "street", "tracker_id"];

pub const CHEST_TYPES: [i64; 5] = [1, 2, 3, 4, 16];
pub const SAFE_TYPES: [i64; 1] = [5];
pub const PUZZLE_TYPES: [i64; 6] = [6, 7, 8, 10, 19, 48];
pub const NO_REWARD_TYPES: [i64; 1] = [59];

static CODE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(?:code\W*(\d{4})\b|\b(\d{4})\s*code\b)").unwrap());
static BARE_CODE_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*(\d{4})\s*$").unwrap());
static ANY_CODE_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b(\d{4})\b").unwrap());
static DICT_PAIR_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?s)['"](\w+)['"]\s*:\s*(?:'((?:[^'\\]|\\.)*)'|"((?:[^"\\]|\\.)*)")"#).unwrap());

#[derive(Debug, Clone, PartialEq)]
pub struct Marker {
    pub id: i64,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    /// как в файле, напр. «Канализация · Луг»
    pub zone: String,
    /// район без префикса слоя: «Луг»
    pub district: String,
    /// "surface" | "sewer"
    pub layer: String,
    pub type_id: i64,
    pub type_ru: String,
    pub type_en: String,
    pub status: String,
    pub hint: String,
    pub note: String,
    pub code: Option<String>,
    pub extra: BTreeMap<String, String>,
}

impl Marker {
    /// Короткий конструктор для тестов и импорта.
    pub fn simple(id: i64, x: f64, y: f64, type_id: i64, layer: &str, status: &str, district: &str) -> Self {
        Marker {
            id, x, y, z: 0.0, zone: district.into(), district: district.into(), layer: layer.into(), type_id,
            type_ru: String::new(), type_en: String::new(), status: status.into(), hint: String::new(),
            note: String::new(), code: None, extra: BTreeMap::new(),
        }
    }

    /// Слой на языке интерфейса.
    pub fn layer_name(&self) -> String {
        crate::i18n::tr(self.layer_ru())
    }

    pub fn layer_ru(&self) -> &'static str {
        if self.layer == "sewer" { "Канализация" } else { "Поверхность" }
    }

    pub fn distance_to(&self, x: f64, y: f64, z: Option<f64>) -> f64 {
        let dz = z.map_or(0.0, |z| self.z - z);
        ((self.x - x).powi(2) + (self.y - y).powi(2) + dz * dz).sqrt()
    }

    pub fn dist2d(&self, x: f64, y: f64) -> f64 {
        (self.x - x).hypot(self.y - y)
    }
}

/// Подсказки иногда лежат как Python-словарь: {'en': 'Safe'}. Достаём текст (ru, иначе en, иначе первый).
pub fn clean_hint(raw: &str) -> String {
    let s = raw.trim();
    let mut out = s.to_string();
    if s.starts_with('{') && s.ends_with('}') {
        let pairs: Vec<(String, String)> = DICT_PAIR_RE
            .captures_iter(s)
            .map(|c| {
                let v = c.get(2).or_else(|| c.get(3)).map_or("", |m| m.as_str());
                (c[1].to_string(), unescape_py(v))
            })
            .collect();
        if !pairs.is_empty() {
            let get = |k: &str| pairs.iter().find(|(kk, v)| kk == k && !v.is_empty()).map(|(_, v)| v.clone());
            out = get("ru").or_else(|| get("en")).unwrap_or_else(|| pairs[0].1.clone());
        }
    }
    out.replace("\r\n", "\n").trim().to_string()
}

fn unescape_py(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            match it.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('r') => out.push('\r'),
                Some(o) => out.push(o),
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

pub fn extract_code(hint: &str, type_id: i64) -> Option<String> {
    if let Some(c) = CODE_RE.captures(hint) {
        return c.get(1).or_else(|| c.get(2)).map(|m| m.as_str().to_string());
    }
    if SAFE_TYPES.contains(&type_id) {
        // у сейфов код бывает записан просто числом: «5280», «Window ..., 2468»
        let c = BARE_CODE_RE.captures(hint).or_else(|| ANY_CODE_RE.captures(hint))?;
        return Some(c[1].to_string());
    }
    None
}

fn num(value: &str, name: &str, rid: &str) -> Result<f64, String> {
    value.replace(',', ".").trim().parse::<f64>().map_err(|_| format!("#{rid}: поле {name}={value:?} не число"))
}

fn py_int(value: &str) -> Result<i64, String> {
    value.trim().parse::<i64>().map_err(|_| format!("не целое число: {value:?}"))
}

/// Возвращает (маркеры, предупреждения). Плохие строки пропускаются, а не роняют загрузку.
/// Дубли склеиваются (dedupe), таблица убранных id запоминается для aliases() / resolve_id().
pub fn load_markers(path: &Path) -> Result<(Vec<Marker>, Vec<String>), String> {
    let (markers, warnings) = load_markers_raw(path)?;
    let (markers, pairs) = dedupe(markers);
    set_aliases(&pairs);
    Ok((markers, warnings))
}

/// Как load_markers, но без склейки дублей (для проверок и отчётов).
pub fn load_markers_raw(path: &Path) -> Result<(Vec<Marker>, Vec<String>), String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let mut rdr = csv::ReaderBuilder::new().flexible(true).from_reader(text.as_bytes());
    let headers: Vec<String> = rdr.headers().map_err(|e| e.to_string())?.iter().map(str::to_string).collect();
    let missing: Vec<&str> = REQUIRED.iter().copied().filter(|c| !headers.iter().any(|h| h == c)).collect();
    if !missing.is_empty() {
        return Err(format!("{name}: нет обязательных колонок {missing:?}"));
    }
    let col: HashMap<&str, usize> = headers.iter().enumerate().map(|(i, h)| (h.as_str(), i)).collect();

    let mut markers = Vec::new();
    let mut warnings = Vec::new();
    let mut seen_ids = HashSet::new();

    for (n, rec) in rdr.records().enumerate() {
        let lineno = n + 2;
        let Ok(rec) = rec else {
            warnings.push(format!("строка {lineno}: не читается, пропущена"));
            continue;
        };
        let get = |c: &str| col.get(c).and_then(|&i| rec.get(i)).unwrap_or("");
        let rid = get("id").trim().to_string();
        if rec.len() > headers.len() {
            let extra: Vec<&str> = rec.iter().skip(headers.len()).collect();
            warnings.push(format!("строка {lineno} (#{rid}): лишние поля {extra:?} проигнорированы"));
        }
        let parsed = (|| -> Result<Marker, String> {
            let empty: Vec<&str> = REQUIRED.iter().copied().filter(|c| get(c).trim().is_empty()).collect();
            if !empty.is_empty() {
                return Err(format!("пустые поля {empty:?}"));
            }
            let id = py_int(&rid)?;
            let x = num(get("x"), "x", &rid)?;
            let y = num(get("y"), "y", &rid)?;
            let zraw = get("z");
            let z = num(if zraw.is_empty() { "0" } else { zraw }, "z", &rid)?;
            let type_id = py_int(get("type_id"))?;
            let zone = get("zone").trim().to_string();
            let mut layer = get("layer").trim().to_lowercase();
            if layer != "surface" && layer != "sewer" {
                layer = if z < 0.0 || zone.starts_with(SEWER_PREFIX) { "sewer" } else { "surface" }.into();
            }
            let district = zone.strip_prefix(SEWER_PREFIX).unwrap_or(&zone).to_string();
            let mut status = get("status").trim().to_lowercase();
            status = match status.as_str() {
                "checking" => "community".into(),
                "" => "unknown".into(),
                _ => status,
            };
            if !KNOWN_STATUSES.contains(&status.as_str()) {
                warnings.push(format!("#{id}: неизвестный статус {status:?}, считаю unknown"));
                status = "unknown".into();
            }
            let hint = clean_hint(get("hint"));
            let type_ru = get("type_ru").trim();
            let extra = EXTRA_COLUMNS
                .iter()
                .filter_map(|c| {
                    let v = get(c).trim();
                    (!v.is_empty()).then(|| (c.to_string(), v.to_string()))
                })
                .collect();
            Ok(Marker {
                id, x, y, z, district, layer, type_id,
                type_ru: if type_ru.is_empty() { format!("Тип {type_id}") } else { type_ru.to_string() },
                type_en: get("type_en").trim().to_string(),
                status, code: extract_code(&hint, type_id), hint,
                note: get("note").trim().to_string(), zone, extra,
            })
        })();
        let m = match parsed {
            Ok(m) => m,
            Err(e) => {
                let rid = if rid.is_empty() { "?".to_string() } else { rid };
                warnings.push(format!("строка {lineno} (#{rid}): пропущена — {e}"));
                continue;
            }
        };
        if !seen_ids.insert(m.id) {
            warnings.push(format!("строка {lineno}: повтор #{}, пропущен", m.id));
            continue;
        }
        markers.push(m);
    }
    Ok((markers, warnings))
}

// ====================================================================== дубли

/// Пометка импорта: слой точки не указан в источнике (silverpalace.gg слоёв не знает).
const NO_LAYER_NOTE: &str = "слой не указан";
/// «Одно и то же место» для сундуков: точки, стоящие ближе, — одна и та же точка.
pub const SAME_SPOT: f64 = 1.0;

/// Сейфы с одинаковым кодом (коды сайтов — с silverpalace.life) — один сейф и при расхождении до 32 ед.
pub const SAFE_SAME_CODE_RADIUS: f64 = 32.0;

/// Насколько далеко точка трекера и точка сайтов одного типа могут разойтись и всё ещё быть одним объектом.
/// Подобрано по базе и сверено со счётчиками silverpalace.life/database/exploration (docs/duplicates_report.md):
/// у заданий-событий и головоломок координаты сайтов и трекера расходятся до ~15 ед., у сундуков — до ~8.
pub fn dup_radius(type_id: i64) -> f64 {
    match type_id {
        // события и головоломки: точка — место задания, а не предмет
        5 | 7 | 8 | 9 | 10 | 12 | 14 | 15 | 19 | 49 | 50 | 51 | 53 | 103 => 16.0,
        // посылки
        17 => 12.0,
        // спинотрод: при 16 склеивались две разные точки (#2271 и #4174 в Центральном тороиде)
        48 => 8.0,
        _ => 8.0,
    }
}

fn sources(m: &Marker) -> Vec<String> {
    m.extra.get("sources").map(|s| s.split(';').map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect()).unwrap_or_default()
}

fn layer_unknown(m: &Marker) -> bool {
    m.note.contains(NO_LAYER_NOTE)
}

/// Тип 1 («Сундук» без уточнения) — это любой из 2, 3, 4.
fn same_kind(a: i64, b: i64) -> bool {
    a == b || (a == 1 && matches!(b, 2..=4)) || (b == 1 && matches!(a, 2..=4))
}

fn status_trust(s: &str) -> i32 {
    match s {
        "verified" => 5,
        "community" => 4,
        "waiting" => 3,
        "disputed" => 2,
        "site" => 1,
        _ => 0,
    }
}

/// Переносит в `kept` всё полезное из `dropped`: источники, id сайтов, улицу, подсказку, код,
/// уточнённый тип сундука и известный слой.
fn absorb(kept: &mut Marker, dropped: &Marker) {
    let mut src = sources(kept);
    for s in sources(dropped) {
        if !src.contains(&s) {
            src.push(s);
        }
    }
    if !src.is_empty() {
        kept.extra.insert("sources".into(), src.join(";"));
    }
    for key in ["gg_id", "wiki_id", "street", "tracker_id"] {
        if kept.extra.get(key).is_none_or(|v| v.is_empty()) {
            if let Some(v) = dropped.extra.get(key).filter(|v| !v.is_empty()) {
                kept.extra.insert(key.into(), v.clone());
            }
        }
    }
    if kept.hint.is_empty() && !dropped.hint.is_empty() {
        kept.hint = dropped.hint.clone();
    }
    if kept.type_id == 1 && matches!(dropped.type_id, 2..=4) {
        kept.type_id = dropped.type_id;
        kept.type_ru = dropped.type_ru.clone();
        kept.type_en = dropped.type_en.clone();
    }
    if kept.code.is_none() {
        kept.code = dropped.code.clone().or_else(|| extract_code(&kept.hint, kept.type_id));
    }
    if layer_unknown(kept) && !layer_unknown(dropped) {
        kept.layer = dropped.layer.clone();
        kept.z = dropped.z;
        kept.zone = dropped.zone.clone();
        kept.district = dropped.district.clone();
        kept.note = dropped.note.clone();
    }
    if status_trust(&dropped.status) > status_trust(&kept.status) {
        kept.status = dropped.status.clone();
    }
}

/// Склеивает записи базы, которые описывают один и тот же объект игры. Возвращает (точки, пары (оставлен, убран)).
///
/// Правило 1 («точка трекера + точка сайтов»): запись с источником tracker и запись только с сайтов
/// (silverpalace.gg / вики), у которых НЕТ общего источника (иначе этот источник сам перечисляет две точки),
/// тот же тип (или «Сундук» без уточнения + конкретный сундук), расстояние ≤ dup_radius(тип), тот же слой —
/// разный слой допускается, только если запись сайтов пришла с одного silverpalace.gg (там слоёв нет).
/// Разные коды (сейфы и т. п.) — никогда не склеиваются; сейфы с одинаковым кодом — до SAFE_SAME_CODE_RADIUS.
/// Пары подбираются один-к-одному: больше пар, затем меньше суммарное расстояние. Остаётся запись трекера.
///
/// Правило 2 («одно и то же место»): сундуки (1–4, 16) одного типа ближе SAME_SPOT ед.;
/// разные слои — только если у одной из записей слой не указан. Остаётся меньший id.
///
/// Разные типы (кроме уточнения сундука), гравюры слухов, входы в канализацию и прочие точки без
/// источника-пары не трогаются. На markers_cleaned.csv (без колонки sources) работает только правило 2.
pub fn dedupe(markers: Vec<Marker>) -> (Vec<Marker>, Vec<(i64, i64)>) {
    let mut ms = markers;
    let mut pairs: Vec<(i64, i64)> = Vec::new();

    // ---- правило 2: сундуки на одном месте (объединение по цепочкам, остаётся меньший id)
    let n = ms.len();
    let mut parent: Vec<usize> = (0..n).collect();
    fn root(p: &mut [usize], mut i: usize) -> usize {
        while p[i] != i {
            p[i] = p[p[i]];
            i = p[i];
        }
        i
    }
    for i in 0..n {
        let a = &ms[i];
        if !matches!(a.type_id, 1..=4 | 16) {
            continue;
        }
        for j in i + 1..n {
            let b = &ms[j];
            if !same_kind(a.type_id, b.type_id) || a.dist2d(b.x, b.y) > SAME_SPOT {
                continue;
            }
            if a.layer != b.layer && !(layer_unknown(a) || layer_unknown(b)) {
                continue;
            }
            let (ra, rb) = (root(&mut parent, i), root(&mut parent, j));
            if ra != rb {
                // корень — запись с меньшим id
                if ms[ra].id <= ms[rb].id { parent[rb] = ra } else { parent[ra] = rb }
            }
        }
    }
    let mut drop = vec![false; n];
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by_key(|&i| ms[i].id);
    for i in order {
        let r = root(&mut parent, i);
        if r != i {
            let d = ms[i].clone();
            absorb(&mut ms[r], &d);
            pairs.push((ms[r].id, d.id));
            drop[i] = true;
        }
    }
    let mut k = 0;
    ms.retain(|_| {
        k += 1;
        !drop[k - 1]
    });

    // ---- правило 1: трекер + сайты
    let srcs: Vec<Vec<String>> = ms.iter().map(sources).collect();
    let is_tracker = |i: usize| srcs[i].iter().any(|s| s == "tracker");
    let a_idx: Vec<usize> = (0..ms.len()).filter(|&i| is_tracker(i)).collect();
    let b_idx: Vec<usize> = (0..ms.len()).filter(|&i| !srcs[i].is_empty() && !is_tracker(i)).collect();
    // рёбра: (расстояние, a, b)
    let mut edges: Vec<(f64, usize, usize)> = Vec::new();
    for &a in &a_idx {
        for &b in &b_idx {
            let (ma, mb) = (&ms[a], &ms[b]);
            if !same_kind(ma.type_id, mb.type_id) || srcs[a].iter().any(|s| srcs[b].contains(s)) {
                continue;
            }
            if ma.layer != mb.layer && !(srcs[b].len() == 1 && srcs[b][0] == "silverpalace.gg") {
                continue;
            }
            // коды сейфа: разные — точно разные сейфы; одинаковые — тот же сейф, даже если точки разошлись дальше
            let radius = match (&ma.code, &mb.code) {
                (Some(ca), Some(cb)) if ca != cb => continue,
                (Some(_), Some(_)) if SAFE_TYPES.contains(&mb.type_id) => SAFE_SAME_CODE_RADIUS,
                _ => dup_radius(mb.type_id),
            };
            let d = ma.dist2d(mb.x, mb.y);
            if d <= radius {
                edges.push((d, a, b));
            }
        }
    }
    let chosen = assign(&edges);
    let mut drop = vec![false; ms.len()];
    for (a, b) in chosen {
        let d = ms[b].clone();
        absorb(&mut ms[a], &d);
        pairs.push((ms[a].id, d.id));
        drop[b] = true;
    }
    let mut k = 0;
    ms.retain(|_| {
        k += 1;
        !drop[k - 1]
    });
    (ms, pairs)
}

/// Паросочетание один-к-одному по компонентам связности: максимум пар, при равенстве — минимум суммы
/// расстояний. Компоненты в базе маленькие (до 3×3); для больших — жадно по расстоянию.
fn assign(edges: &[(f64, usize, usize)]) -> Vec<(usize, usize)> {
    // компоненты: объединяем a и b (b сдвинут, чтобы не пересекаться с a)
    let mut comp: HashMap<(bool, usize), (bool, usize)> = HashMap::new();
    fn find(c: &mut HashMap<(bool, usize), (bool, usize)>, x: (bool, usize)) -> (bool, usize) {
        let p = *c.entry(x).or_insert(x);
        if p == x { x } else {
            let r = find(c, p);
            c.insert(x, r);
            r
        }
    }
    for &(_, a, b) in edges {
        let (ra, rb) = (find(&mut comp, (false, a)), find(&mut comp, (true, b)));
        if ra != rb {
            comp.insert(rb, ra);
        }
    }
    let mut groups: BTreeMap<(bool, usize), Vec<(f64, usize, usize)>> = BTreeMap::new();
    for &e in edges {
        let r = find(&mut comp, (false, e.1));
        groups.entry(r).or_default().push(e);
    }
    let mut out = Vec::new();
    for (_, mut es) in groups {
        es.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.1.cmp(&y.1)).then(x.2.cmp(&y.2)));
        let mut a_nodes: Vec<usize> = es.iter().map(|e| e.1).collect();
        a_nodes.sort_unstable();
        a_nodes.dedup();
        let combos: f64 = a_nodes.iter().map(|a| (es.iter().filter(|e| e.1 == *a).count() + 1) as f64).product();
        if combos > 200_000.0 {
            let (mut ua, mut ub) = (HashSet::new(), HashSet::new());
            for &(_, a, b) in &es {
                if !ua.contains(&a) && !ub.contains(&b) {
                    ua.insert(a);
                    ub.insert(b);
                    out.push((a, b));
                }
            }
            continue;
        }
        // перебор: каждой точке трекера — одна из её пар или ничего
        let mut best: (usize, f64, Vec<(usize, usize)>) = (0, 0.0, vec![]);
        let mut cur: Vec<(usize, usize)> = Vec::new();
        #[allow(clippy::too_many_arguments)]
        fn go(k: usize, a_nodes: &[usize], es: &[(f64, usize, usize)], used: &mut HashSet<usize>, cost: f64,
              cur: &mut Vec<(usize, usize)>, best: &mut (usize, f64, Vec<(usize, usize)>)) {
            if k == a_nodes.len() {
                if cur.len() > best.0 || (cur.len() == best.0 && cost < best.1 - 1e-9) {
                    *best = (cur.len(), cost, cur.clone());
                }
                return;
            }
            let a = a_nodes[k];
            for &(d, ea, b) in es {
                if ea == a && !used.contains(&b) {
                    used.insert(b);
                    cur.push((a, b));
                    go(k + 1, a_nodes, es, used, cost + d, cur, best);
                    cur.pop();
                    used.remove(&b);
                }
            }
            go(k + 1, a_nodes, es, used, cost, cur, best);
        }
        go(0, &a_nodes, &es, &mut HashSet::new(), 0.0, &mut cur, &mut best);
        out.extend(best.2);
    }
    out
}

static ALIASES: LazyLock<std::sync::RwLock<HashMap<i64, i64>>> = LazyLock::new(Default::default);

/// Пары (оставлен, убран) -> таблица «убранный id -> оставленный id».
pub fn alias_map(pairs: &[(i64, i64)]) -> HashMap<i64, i64> {
    pairs.iter().map(|&(kept, dropped)| (dropped, kept)).collect()
}

fn set_aliases(pairs: &[(i64, i64)]) {
    if let Ok(mut a) = ALIASES.write() {
        *a = alias_map(pairs);
    }
}

/// Убранные дубли последней загруженной базы: убранный id -> оставленный id.
/// Профили хранят отметки по id, поэтому старые отметки убранных id переносятся через эту таблицу.
pub fn aliases() -> HashMap<i64, i64> {
    ALIASES.read().map(|a| a.clone()).unwrap_or_default()
}

/// id точки в текущей базе: для убранного дубля — id оставленной записи.
pub fn resolve_id(id: i64) -> i64 {
    ALIASES.read().ok().and_then(|a| a.get(&id).copied()).unwrap_or(id)
}

/// Какие отметки поставить оставленным записям, чтобы не потерять отметки убранных дублей:
/// (оставленный id, статус), только если у убранного статус «сильнее» (collected > review > postponed > remaining).
/// Отметки убранных id в профиле не удаляются — перенос только добавляет.
pub fn carry_statuses(aliases: &HashMap<i64, i64>, status_of: impl Fn(i64) -> String) -> Vec<(i64, String)> {
    let rank = |s: &str| match s {
        "collected" => 3,
        "review" => 2,
        "postponed" => 1,
        _ => 0,
    };
    let mut best: BTreeMap<i64, String> = BTreeMap::new();
    for (&dropped, &kept) in aliases {
        let s = status_of(dropped);
        let cur = best.get(&kept).cloned().unwrap_or_else(|| status_of(kept));
        if rank(&s) > rank(&cur) {
            best.insert(kept, s);
        }
    }
    best.into_iter().filter(|(k, s)| rank(s) > rank(&status_of(*k))).collect()
}

/// Какие типы брать: все, явный набор, или «все награды» (всё, кроме типов без наград).
#[derive(Debug, Clone, Default)]
pub enum Types {
    /// фильтр по типу не применяется
    #[default]
    All,
    /// всё, кроме NO_REWARD_TYPES
    AllRewards,
    Only(HashSet<i64>),
}

impl Types {
    pub fn from_preset(ids: Option<&[i64]>) -> Self {
        match ids {
            None => Types::AllRewards,
            Some(v) => Types::Only(v.iter().copied().collect()),
        }
    }
    fn accepts(&self, t: i64) -> bool {
        match self {
            Types::All => true,
            Types::AllRewards => !NO_REWARD_TYPES.contains(&t),
            Types::Only(s) => s.contains(&t),
        }
    }
}

/// Встроенные пресеты Python-версии (config.json содержит свои, более полные).
pub fn builtin_preset(name: &str) -> Option<Types> {
    let chests: HashSet<i64> = CHEST_TYPES.into_iter().collect();
    match name {
        "Сундуки" => Some(Types::Only(chests)),
        "Сундуки, сейфы и загадки" => {
            Some(Types::Only(chests.into_iter().chain(SAFE_TYPES).chain(PUZZLE_TYPES).collect()))
        }
        "Все награды" => Some(Types::AllRewards),
        _ => None,
    }
}

#[derive(Debug, Clone, Default)]
pub struct Filter {
    pub types: Types,
    pub districts: Option<HashSet<String>>,
    /// "surface" | "sewer" | None
    pub layer: Option<String>,
    pub statuses: Option<HashSet<String>>,
    /// «#2401» или «2401»: тогда остальные условия не действуют
    pub id_query: Option<String>,
}

pub fn filter_markers<'a>(markers: impl IntoIterator<Item = &'a Marker>, f: &Filter) -> Vec<&'a Marker> {
    let q = f.id_query.as_deref().unwrap_or("").trim_start_matches('#').trim().to_string();
    markers
        .into_iter()
        .filter(|m| {
            if !q.is_empty() {
                return m.id.to_string().starts_with(&q);
            }
            f.types.accepts(m.type_id)
                && f.districts.as_ref().is_none_or(|d| d.is_empty() || d.contains(&m.district))
                && f.layer.as_deref().is_none_or(|l| l.is_empty() || m.layer == l)
                && f.statuses.as_ref().is_none_or(|s| s.is_empty() || s.contains(&m.status))
        })
        .collect()
}
