//! «Обновить точки и карту»: сведение базы точек из сайтов карт — по данным из кэша браузеров.
//!
//! Перенос `svinoponos/importer.py`. Программа сама в сеть не ходит: страницы и данные сайтов берутся
//! из кэша браузеров (см. `browser_cache`), то есть пользователь должен был открыть их сам.
//! * silverpalace.gg/map — точки зашиты в JS-чанк карты (`/_nuxt/*.js`); координаты сайта = наши + 2048.
//! * silverpalacegame.wiki/tools/interactive-map — `/data/map/city.json`: этажи (город + канализации),
//!   точки [id, категория, nx, ny], координаты = (nx·6144, ny·4096). Номера 6000000000000+N = точка N трекера.
//! * silverpalace.life/database/exploration — коды сейфов по районам (без координат) и таблица исследования.
//! * silverpalacetracker.com — robots.txt запрещает программам доступ к /api/, поэтому только то,
//!   что уже лежит в кэше после просмотра в браузере, или файл, сохранённый пользователем.
//!
//! Сведение: точка источника привязывается к записи базы по явной ссылке (тот же номер трекера или уже
//! сохранённый id источника), иначе по группе типа и расстоянию до MATCH_RADIUS. Подсказки и слой
//! пользователя не перезаписываются.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::SystemTime;

use regex::Regex;
use serde_json::Value;

use crate::browser_cache::{self, CachedResponse};

/// Насколько точки одного объекта у разных источников расходятся (см. docs/duplicates_report.md).
pub const MATCH_RADIUS: f64 = 8.0;
/// Сундук того же типа ближе этого — та же точка (у сайтов бывает два id на один сундук).
pub const SAME_SPOT: f64 = 1.0;
const CHEST_TYPES: [i64; 5] = [1, 2, 3, 4, 16];
pub const MAP_W: f64 = 6144.0;
pub const MAP_H: f64 = 4096.0;
pub const GG_OFFSET: f64 = 2048.0;
pub const TRACKER_ID_BASE: i64 = 6_000_000_000_000;

pub const FIELDS: [&str; 16] = [
    "id", "x", "y", "z", "zone", "type_id", "type_ru", "status", "hint", "note", "type_en", "layer", "sources",
    "gg_id", "wiki_id", "street",
];

/// Шаблоны адресов в кэше (начало URL без схемы).
pub const PAT_GG: &str = "silverpalace.gg/_nuxt/";
pub const PAT_WIKI_JSON: &str = "silverpalacegame.wiki/data/map/city.json";
pub const PAT_WIKI_JS: &str = "silverpalacegame.wiki/_astro/";
pub const PAT_LIFE: &str = "silverpalace.life/database/exploration";
pub const PAT_TRACKER: &str = "silverpalacetracker.com/api/map/silvernia/markers.json";
pub const PATTERNS: [&str; 5] = [PAT_GG, PAT_WIKI_JSON, PAT_WIKI_JS, PAT_LIFE, PAT_TRACKER];

/// Радиус сведения: по типу, иначе по группе, иначе MATCH_RADIUS (как TYPE_RADIUS / GROUP_RADIUS в Python).
pub fn match_radius(type_id: i64, group: &str) -> f64 {
    match type_id {
        5 | 7 | 8 | 9 | 10 | 12 | 14 | 15 | 19 | 49 | 50 | 51 | 53 | 103 => 16.0,
        17 => 12.0,
        48 => 8.0,
        _ => match group {
            "puzzle" | "commission" => 16.0,
            _ => MATCH_RADIUS,
        },
    }
}

/// Какие типы считаются «одной и той же точкой» при сведении источников.
fn match_group(type_id: i64) -> String {
    match type_id {
        1 | 2 | 3 | 4 | 16 => "chest".into(),
        5 | 6 | 7 | 8 | 9 | 10 | 48 | 53 => "puzzle".into(),
        26 | 19 | 104 | 105 => "commission".into(),
        t => t.to_string(),
    }
}

/// (ключ, type_id, type_ru, type_en)
const T: &[(&str, i64, &str, &str)] = &[
    ("treasure", 1, "Сундук", "Treasure"), ("basic", 2, "Обычный сундук", "Basic Chest"),
    ("fine", 3, "Богатый сундук", "Fine Chest"), ("luxury", 4, "Роскошный сундук", "Luxury Chest"),
    ("lockbox", 5, "Сейф", "Challenger's Lockbox"), ("puzzle", 6, "Загадка", "Puzzles (Mini Enigma)"),
    ("maze", 7, "Лабиринт", "Wallborne Maze"), ("light", 8, "Настройка освещения", "Lighting Recalibration"),
    ("street", 9, "Восстановление улиц", "Streetscape Recreation"), ("grid", 10, "Отключение сети", "Grid Shutdown"),
    ("contam", 12, "Волна заражения", "Contamination Clearance"), ("hostage", 14, "Спасение заложников", "Rescue Hostages"),
    ("adversary", 15, "Сильный противник", "Powerful Adversary"), ("festive", 16, "Праздничный сундук", "Festive Chests"),
    ("pkg", 17, "Посылка", "Lost Packages"), ("postbox", 18, "Почтовый ящик", "Postbox"),
    ("volta", 19, "Контейнер вольтацеллов", "Voltacell Containment"), ("doc", 21, "Документы и записки", "Documents & Notes"),
    ("errand", 26, "Поручения", "City Errands"), ("spino", 48, "Активация спинотрода", "Spinotrode Reactivation"),
    ("patrol", 49, "Совместный патруль", "Joint Patrol"), ("nightmare", 50, "Коллективные кошмары", "Collective Nightmares"),
    ("tide", 51, "Порча", "Corrupting Tide"), ("ruins", 53, "Реставрация руин", "Ruins Restoration"),
    ("pin", 101, "Аднотация", "Cognito Pin"), ("gossip", 102, "Уличные слухи", "Streetside Gossip"),
    ("special", 103, "Особые меры", "Special Response"), ("feline", 104, "Кошачий побег", "Feline Breakout"),
    ("royal", 105, "Королевский турнир", "Royal Equestrian Tournament"),
    ("conch", 111, "Ресурс: раковина", "Can Conch Site"), ("core", 112, "Ресурс: ядро", "Ephemeral Electrified Core Site"),
    ("mist", 113, "Ресурс: омела", "Golden Bough Mistletoe Site"), ("sand", 114, "Ресурс: белый песок", "Recyclable Whitesand Site"),
    ("material", 115, "Ресурс: материалы", "Material Sites"),
    ("shop", 121, "Магазин", "Shops"), ("vend", 122, "Автомат", "Auto Vendor"),
    ("sewer", 123, "Вход в канализацию", "Sewer Entrance/Exit"), ("landmark", 124, "Ориентир", "Landmarks"),
    ("item", 130, "Предмет на улице", "Street Item"), ("ounce", 131, "Унции", "Ounce"), ("food", 132, "Еда и мелочи", "Food & Sundries"),
];
/// Только с `items`.
const BULK: [&str; 8] = ["item", "ounce", "food", "conch", "core", "mist", "sand", "material"];

fn t(key: &str) -> Option<&'static (&'static str, i64, &'static str, &'static str)> {
    T.iter().find(|r| r.0 == key)
}

const DISTRICT_EN_CSV: [(&str, &str); 12] = [
    ("Central Toroid", "Центральный тороид"), ("North Church Quarter", "Северный церковный квартал"),
    ("South Church Quarter", "Южный церковный квартал"), ("Felix", "Феликс"), ("Riverside", "Набережная"),
    ("Sentinel", "Страж"), ("Meadow", "Луг"), ("Bridgehead", "Мостовой форпост"), ("Finance Quarter", "Финансовый квартал"),
    ("Boutique", "Бутик"), ("First Crown", "Первая корона"), ("UMI Branch Quarter", "Квартал филиала UMI"),
];

fn district_csv(en: &str) -> String {
    DISTRICT_EN_CSV.iter().find(|d| d.0 == en).map(|d| d.1).unwrap_or(en).to_string()
}

const GG_KIND: [(&str, &str); 32] = [
    ("chest1", "basic"), ("chest2", "fine"), ("chest3", "luxury"), ("challenger-s-lockbox", "lockbox"),
    ("wallborne-maze", "maze"), ("lighting-recalibration", "light"), ("streetscape-recreation", "street"),
    ("grid-shutdown", "grid"), ("contamination-clearance", "contam"), ("rescue-hostages", "hostage"),
    ("powerful-adversary", "adversary"), ("festive-chest", "festive"), ("pkg", "pkg"), ("postbox", "postbox"),
    ("voltacell-containment", "volta"), ("spinotrode-reactivation", "spino"), ("joint-patrol", "patrol"),
    ("collective-nightmares", "nightmare"), ("corrupting-tide", "tide"), ("ruins-restoration", "ruins"),
    ("pin", "pin"), ("streetside-gossip", "gossip"), ("special-response", "special"), ("feline-breakout", "feline"),
    ("royal-equestrian-tournament", "royal"), ("conch", "conch"), ("core", "core"), ("mist", "mist"), ("sand", "sand"),
    ("shop", "shop"), ("vend", "vend"), ("sewer", "sewer"),
];

/// Порядок категорий в city.json (индекс = номер категории); сверяется со скриптом страницы, если он в кэше.
pub const WIKI_CATS: [&str; 27] = [
    "gold-mistletoe", "can-conch", "electrified-core", "whitesand", "material-site", "chest",
    "festive-chest", "lost-package", "ounce", "document", "food", "puzzle", "postbox", "streetside-gossip",
    "boss", "powerful-adversary", "contamination-clearance", "rescue-hostages", "joint-patrol",
    "special-response", "collective-nightmares", "commission", "teleporter", "sewer", "shop",
    "auto-vendor", "landmark",
];
const WIKI_KEY: [(&str, &str); 27] = [
    ("gold-mistletoe", "mist"), ("can-conch", "conch"), ("electrified-core", "core"), ("whitesand", "sand"),
    ("material-site", "material"), ("chest", "treasure"), ("festive-chest", "festive"), ("lost-package", "pkg"),
    ("ounce", "ounce"), ("document", "doc"), ("food", "food"), ("puzzle", "puzzle"), ("postbox", "postbox"),
    ("streetside-gossip", "gossip"), ("boss", "tide"), ("powerful-adversary", "adversary"),
    ("contamination-clearance", "contam"), ("rescue-hostages", "hostage"), ("joint-patrol", "patrol"),
    ("special-response", "special"), ("collective-nightmares", "nightmare"), ("commission", "errand"),
    ("teleporter", "pin"), ("sewer", "sewer"), ("shop", "shop"), ("auto-vendor", "vend"), ("landmark", "landmark"),
];

/// Счётчик как `collections.Counter`; ключи отсортированы.
pub type Counter = BTreeMap<String, usize>;

fn bump(c: &mut Counter, k: impl Into<String>) {
    *c.entry(k.into()).or_insert(0) += 1;
}

// ====================================================================== точки источников

#[derive(Debug, Clone, PartialEq)]
pub struct Point {
    pub source: &'static str,
    pub sid: String,
    pub key: &'static str,
    pub type_id: i64,
    pub type_ru: String,
    pub type_en: String,
    pub x: f64,
    pub y: f64,
    pub layer: &'static str,
    pub district: String,
    pub hint: String,
    pub street: String,
    pub link_id: Option<i64>,
    pub status: Option<String>,
}

#[allow(clippy::too_many_arguments)]
fn point(source: &'static str, sid: String, key: &str, x: f64, y: f64, layer: &'static str, district: &str, hint: &str,
         street: &str, link_id: Option<i64>, status: Option<String>) -> Option<Point> {
    let &(key, type_id, ru, en) = t(key)?;
    Some(Point {
        source, sid, key, type_id, type_ru: ru.into(), type_en: en.into(), x, y, layer,
        district: district.into(), hint: hint.into(), street: street.into(), link_id, status,
    })
}

/// Python `repr(float)` для целых значений: «12.0».
fn py_float(v: f64) -> String {
    if v.is_finite() && v.fract() == 0.0 && v.abs() < 1e16 {
        format!("{v:.1}")
    } else {
        format!("{v}")
    }
}

// ---------------------------------------------------------------------- мини-парсер JS-литералов

/// Значение объектного литерала минифицированного JS.
#[derive(Debug, Clone, PartialEq)]
pub enum Js {
    Obj(Vec<(String, Js)>),
    Arr(Vec<Js>),
    Str(String),
    Num(f64),
    Bool(bool),
    Null,
}

impl Js {
    fn get(&self, k: &str) -> Option<&Js> {
        match self {
            Js::Obj(v) => v.iter().rev().find(|(kk, _)| kk == k).map(|(_, v)| v),
            _ => None,
        }
    }
    /// Python `str(v)`.
    fn py_str(&self) -> String {
        match self {
            Js::Str(s) => s.clone(),
            Js::Num(n) => py_float(*n),
            Js::Bool(b) => if *b { "True".into() } else { "False".into() },
            Js::Null => "None".into(),
            Js::Arr(_) | Js::Obj(_) => String::new(),
        }
    }
    fn truthy(&self) -> bool {
        match self {
            Js::Str(s) => !s.is_empty(),
            Js::Num(n) => *n != 0.0,
            Js::Bool(b) => *b,
            Js::Null => false,
            Js::Arr(a) => !a.is_empty(),
            Js::Obj(o) => !o.is_empty(),
        }
    }
    fn as_f64(&self) -> Option<f64> {
        match self {
            Js::Num(n) => Some(*n),
            Js::Str(s) => s.trim().parse().ok(),
            Js::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
            _ => None,
        }
    }
}

static NUM_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^-?(?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?").unwrap());
static KEY_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"^([A-Za-z_$][\w$]*|"[^"]*"|`[^`]*`)\s*:"#).unwrap());
static LIT_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:null|void 0|true|false)").unwrap());

/// Разбор литерала с позиции `pos`. Ничего не исполняет.
pub struct LiteralParser<'a> {
    s: &'a str,
    b: &'a [u8],
    pub i: usize,
}

impl<'a> LiteralParser<'a> {
    pub fn new(s: &'a str, pos: usize) -> Self {
        LiteralParser { s, b: s.as_bytes(), i: pos }
    }

    fn at(&self, i: usize) -> Result<u8, String> {
        self.b.get(i).copied().ok_or_else(|| "конец текста".to_string())
    }

    fn rest(&self) -> Result<&'a str, String> {
        if self.s.is_char_boundary(self.i) { Ok(&self.s[self.i..]) } else { Err(format!("позиция {}", self.i)) }
    }

    pub fn parse(&mut self) -> Result<Js, String> {
        let c = self.at(self.i)?;
        match c {
            b'{' => return self.obj(),
            b'[' => return self.arr(),
            b'`' | b'\'' | b'"' => return self.string().map(Js::Str),
            b'!' => {
                self.i += 2;
                return Ok(Js::Bool(self.at(self.i - 1)? == b'0'));
            }
            _ => {}
        }
        let rest = self.rest()?;
        if let Some(m) = NUM_RE.find(rest) {
            self.i += m.end();
            return m.as_str().parse().map(Js::Num).map_err(|e| e.to_string());
        }
        if let Some(m) = LIT_RE.find(rest) {
            self.i += m.end();
            return Ok(match m.as_str() {
                "true" => Js::Bool(true),
                "false" => Js::Bool(false),
                _ => Js::Null,
            });
        }
        Err(format!("неожиданный символ на позиции {}", self.i))
    }

    fn string(&mut self) -> Result<String, String> {
        let q = self.at(self.i)?;
        self.i += 1;
        let mut out = Vec::new();
        while self.at(self.i)? != q {
            if self.at(self.i)? == b'\\' {
                self.i += 1;
                match self.at(self.i)? {
                    b'n' => out.push(b'\n'),
                    b't' => out.push(b'\t'),
                    c => out.push(c),
                }
            } else {
                out.push(self.at(self.i)?);
            }
            self.i += 1;
        }
        self.i += 1;
        Ok(String::from_utf8_lossy(&out).into_owned())
    }

    fn obj(&mut self) -> Result<Js, String> {
        self.i += 1;
        let mut obj = Vec::new();
        while self.at(self.i)? != b'}' {
            let rest = self.rest()?;
            let caps = KEY_RE.captures(rest).ok_or_else(|| format!("ожидался ключ на позиции {}", self.i))?;
            self.i += caps.get(0).unwrap().end();
            let key = caps[1].trim_matches(|c| c == '"' || c == '`').to_string();
            let v = self.parse()?;
            obj.push((key, v));
            if self.at(self.i)? == b',' {
                self.i += 1;
            }
        }
        self.i += 1;
        Ok(Js::Obj(obj))
    }

    fn arr(&mut self) -> Result<Js, String> {
        self.i += 1;
        let mut arr = Vec::new();
        while self.at(self.i)? != b']' {
            arr.push(self.parse()?);
            if self.at(self.i)? == b',' {
                self.i += 1;
            }
        }
        self.i += 1;
        Ok(Js::Arr(arr))
    }
}

/// Есть ли в JS-чанке маркеры карты silverpalace.gg.
pub fn gg_is_bundle(js: &str) -> bool {
    js.contains("{k:`pkg`") || js.contains("{k:`chest1`")
}

pub fn gg_points(js: &str, items: bool, unknown: &mut Counter) -> Vec<Point> {
    let mut out = Vec::new();
    for (start, _) in js.match_indices("{k:`") {
        let o = match LiteralParser::new(js, start).parse() {
            Ok(o) => o,
            Err(_) => {
                bump(unknown, "gg: ошибка разбора");
                continue;
            }
        };
        let (Some(k), Some(x), Some(y), Some(id)) = (o.get("k"), o.get("x"), o.get("y"), o.get("id")) else { continue };
        let kind = k.py_str();
        let (key, hint): (&str, String) = if let Some(rest) = kind.strip_prefix("item:") {
            ("item", rest.replace("<i>", "").replace("</>", ""))
        } else {
            let Some(&(_, key)) = GG_KIND.iter().find(|g| g.0 == kind) else {
                bump(unknown, format!("gg:{kind}"));
                continue;
            };
            let name = o.get("n").filter(|n| n.truthy()).map(Js::py_str).unwrap_or_default();
            let en = t(key).map(|r| r.3).unwrap_or("");
            let hint = if !name.is_empty() && name != en && !["pkg", "postbox", "pin"].contains(&key) { name } else { String::new() };
            (key, hint)
        };
        if BULK.contains(&key) && !items {
            continue;
        }
        let q = o.get("q").filter(|q| q.truthy()).map(Js::py_str).unwrap_or_default();
        let (district, street) = q.split_once(',').unwrap_or((&q, ""));
        let (Some(x), Some(y)) = (x.as_f64(), y.as_f64()) else {
            bump(unknown, "gg: ошибка разбора");
            continue;
        };
        if let Some(p) = point("silverpalace.gg", id.py_str(), key, x - GG_OFFSET, y - GG_OFFSET, "surface",
                               district.trim(), &hint, street.trim(), None, None) {
            out.push(p);
        }
    }
    out
}

// ---------------------------------------------------------------------- вики

static WIKI_CATS_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"=\[(\{key:"gold-mistletoe".*?)\];"#).unwrap());
static WIKI_KEY_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"\{key:"([\w-]+)",name:"#).unwrap());

/// Порядок категорий из скрипта страницы карты (если в нём есть список), иначе None.
pub fn wiki_categories_from_js(js: &str) -> Option<Vec<String>> {
    let m = WIKI_CATS_RE.captures(js)?;
    let keys: Vec<String> = WIKI_KEY_RE.captures_iter(&m[1]).map(|c| c[1].to_string()).collect();
    (keys.len() >= 20).then_some(keys)
}

fn json_py_str(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => {
            if n.is_f64() { py_float(n.as_f64().unwrap_or(0.0)) } else { n.to_string() }
        }
        Value::Bool(b) => if *b { "True".into() } else { "False".into() },
        Value::Null => "None".into(),
        _ => v.to_string(),
    }
}

fn json_int(v: &Value) -> Option<i64> {
    match v {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f.trunc() as i64)),
        Value::String(s) => s.trim().parse().ok(),
        Value::Bool(b) => Some(*b as i64),
        _ => None,
    }
}

fn json_f64(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        Value::Bool(b) => Some(*b as i64 as f64),
        _ => None,
    }
}

fn json_truthy(v: Option<&Value>) -> Option<&Value> {
    v.filter(|v| match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::String(s) => !s.is_empty(),
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    })
}

pub fn wiki_points(data: &Value, cats: &[String], items: bool, unknown: &mut Counter) -> Vec<Point> {
    let mut out = Vec::new();
    let floors = data.get("floors").and_then(Value::as_array).cloned().unwrap_or_default();
    for (fi, floor) in floors.iter().enumerate() {
        let layer = if fi == 0 { "surface" } else { "sewer" };
        for rec in floor.as_array().into_iter().flatten() {
            let Some(r) = rec.as_array() else { continue };
            let (Some(pid), Some(ci), Some(nx), Some(ny)) =
                (r.first(), r.get(1).and_then(json_int), r.get(2).and_then(json_f64), r.get(3).and_then(json_f64))
            else {
                continue;
            };
            let cat = if ci >= 0 && (ci as usize) < cats.len() { cats[ci as usize].clone() } else { format!("#{ci}") };
            let Some(&(_, key)) = WIKI_KEY.iter().find(|w| w.0 == cat) else {
                bump(unknown, format!("wiki:{cat}"));
                continue;
            };
            if BULK.contains(&key) && !items {
                continue;
            }
            let pid_i = json_int(pid).unwrap_or(0);
            let link = (pid_i > TRACKER_ID_BASE).then(|| pid_i - TRACKER_ID_BASE);
            if let Some(p) = point("wiki", json_py_str(pid), key, nx * MAP_W, ny * MAP_H, layer, "", "", "", link, None) {
                out.push(p);
            }
        }
    }
    out
}

// ---------------------------------------------------------------------- трекер (кэш или файл)

pub fn tracker_points(raw: &Value, unknown: &mut Counter) -> Vec<Point> {
    let empty = Vec::new();
    let markers = match raw {
        Value::Object(o) => o.get("markers").and_then(Value::as_array).unwrap_or(&empty),
        Value::Array(a) => a,
        _ => &empty,
    };
    let mut names: HashMap<i64, String> = HashMap::new();
    for c in raw.get("categories").and_then(Value::as_array).into_iter().flatten() {
        if let (Some(id), true) = (c.get("id").and_then(json_int), c.is_object()) {
            let nm = c.get("name");
            let s = match nm {
                Some(Value::Object(o)) => json_truthy(o.get("en")).map(json_py_str),
                other => json_truthy(other).map(json_py_str),
            };
            names.insert(id, s.unwrap_or_default());
        }
    }
    let mut out = Vec::new();
    for m in markers {
        let cat = json_truthy(m.get("category")).and_then(json_int).unwrap_or(0);
        let key = T.iter().find(|r| r.1 == cat).map(|r| r.0);
        let hint = match json_truthy(m.get("description")) {
            None => String::new(),
            Some(Value::Object(d)) => json_truthy(d.get("ru")).or(json_truthy(d.get("en"))).map(json_py_str).unwrap_or_default(),
            Some(other) => json_py_str(other),
        };
        let hint = if hint.is_empty() {
            match m.get("name") {
                Some(Value::Object(n)) => json_truthy(n.get("en")).map(json_py_str).unwrap_or_default(),
                _ => hint,
            }
        } else {
            hint
        };
        let Some(key) = key else {
            let nm = names.get(&cat).cloned().unwrap_or_default();
            bump(unknown, format!("tracker:{cat} {nm}").trim().to_string());
            continue;
        };
        let (Some(id), Some(x), Some(y)) =
            (m.get("id"), m.get("x").and_then(json_f64), m.get("y").and_then(json_f64)) else { continue };
        let Some(link) = json_int(id) else { continue };
        let status = match m.get("status") {
            None | Some(Value::Null) => None,
            Some(s) => Some(json_py_str(s)),
        };
        if let Some(mut p) = point("tracker", json_py_str(id), key, x, y, "surface", "", &hint, "", Some(link), status) {
            if let Some(n) = names.get(&cat).filter(|n| !n.is_empty()) {
                p.type_en = n.clone();
            }
            out.push(p);
        }
    }
    out
}

// ---------------------------------------------------------------------- silverpalace.life

static LIFE_TOKEN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"<h3[^>]*>\s*(?:<a[^>]*>)?\s*([^<]+?)\s*(?:</a>)?\s*</h3>",
        r"|<b[^>]*>\s*(\d{4})\s*</b>",
        r"|marker=[a-z-]*?(\d{6,})"
    ))
    .unwrap()
});

/// Смещение через `n` символов от байта `from` (как срез строки в Python).
fn char_offset(s: &str, from: usize, n: usize) -> usize {
    s[from..].char_indices().nth(n).map(|(i, _)| from + i).unwrap_or(s.len())
}

/// Коды сейфов: [(район EN, [(код, игровой id сейфа)])] в порядке страницы.
pub type LifeCodes = Vec<(String, Vec<(String, String)>)>;

pub fn life_codes(html: &str) -> Result<LifeCodes, String> {
    let start = html
        .find("class=\"vaults\"")
        .ok_or("silverpalace.life: список кодов сейфов не найден — разметка сайта изменилась")?;
    let end = html[start..].find("</section>").map(|e| start + e);
    let sect = &html[start..end.filter(|&e| e > 0).unwrap_or_else(|| char_offset(html, start, 60000))];
    let mut codes: LifeCodes = Vec::new();
    let mut current: Option<usize> = None;
    let mut pending: Option<String> = None;
    for c in LIFE_TOKEN.captures_iter(sect) {
        if let Some(d) = c.get(1) {
            let name = d.as_str().replace("&#39;", "'").trim().to_string();
            current = Some(match codes.iter().position(|(n, _)| *n == name) {
                Some(i) => i,
                None => {
                    codes.push((name, Vec::new()));
                    codes.len() - 1
                }
            });
        } else if let (Some(code), Some(cur)) = (c.get(2), current) {
            if let Some(p) = pending.take() {
                codes[cur].1.push((p, String::new()));
            }
            pending = Some(code.as_str().to_string());
        } else if let (Some(id), Some(cur)) = (c.get(3), current) {
            if let Some(p) = pending.take() {
                codes[cur].1.push((p, id.as_str().to_string()));
            }
        }
    }
    if let (Some(p), Some(cur)) = (pending, current) {
        codes[cur].1.push((p, String::new()));
    }
    Ok(codes)
}

static KIND_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"<li class="kind[^"]*" id="([\w-]+)"[^>]*?data-facet="([\w-]+)""#).unwrap());
static TOT_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"×\s*([\d,]+)").unwrap());
static PER_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"district=\d+"[^>]*>\s*([^<]+?)\s*<b[^>]*>(\d+)</b>"#).unwrap());

/// Виды заданий «Исследования города»: {kind: [группа, всего, {район: n}]} — как exploration.json.
pub fn life_exploration(html: &str) -> serde_json::Map<String, Value> {
    let mut out = serde_json::Map::new();
    let starts: Vec<_> = KIND_RE.captures_iter(html).collect();
    for (i, m) in starts.iter().enumerate() {
        let me = m.get(0).unwrap().end();
        let be = if i + 1 < starts.len() { starts[i + 1].get(0).unwrap().start() } else { char_offset(html, me, 20000) };
        let block = if be >= me { &html[me..be] } else { "" };
        let mut per = serde_json::Map::new();
        for c in PER_RE.captures_iter(block) {
            per.insert(c[1].trim().to_string(), Value::from(c[2].parse::<i64>().unwrap_or(0)));
        }
        if let Some(tot) = TOT_RE.captures(block) {
            let total: i64 = tot[1].replace(',', "").parse().unwrap_or(0);
            out.insert(m[1].to_string(), Value::Array(vec![Value::from(&m[2]), Value::from(total), Value::Object(per)]));
        }
    }
    out
}

// ====================================================================== строки базы

/// Строка markers_*.csv в порядке FIELDS.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Row(pub [String; 16]);

fn fi(name: &str) -> usize {
    FIELDS.iter().position(|f| *f == name).expect("поле")
}

impl Row {
    pub fn get(&self, f: &str) -> &str {
        &self.0[fi(f)]
    }
    pub fn set(&mut self, f: &str, v: impl Into<String>) {
        self.0[fi(f)] = v.into();
    }
    fn id(&self) -> i64 {
        self.get("id").trim().parse().unwrap_or(0)
    }
    fn xy(&self) -> (f64, f64) {
        (self.get("x").trim().parse().unwrap_or(0.0), self.get("y").trim().parse().unwrap_or(0.0))
    }
    fn type_id(&self) -> i64 {
        self.get("type_id").trim().parse().unwrap_or(0)
    }
}

/// Чтение базы (utf-8 с BOM или без) с теми же умолчаниями, что в Python.
pub fn read_rows(path: &Path) -> Result<Vec<Row>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    parse_rows(text.trim_start_matches('\u{feff}'))
}

pub fn parse_rows(text: &str) -> Result<Vec<Row>, String> {
    let mut rd = csv::ReaderBuilder::new().flexible(true).from_reader(text.as_bytes());
    let headers: Vec<String> = rd.headers().map_err(|e| e.to_string())?.iter().map(str::to_string).collect();
    let site_col = headers.iter().position(|h| h == "site_id");
    let mut rows = Vec::new();
    for rec in rd.records() {
        let rec = rec.map_err(|e| e.to_string())?;
        let mut row = Row::default();
        for (i, h) in headers.iter().enumerate() {
            if let Some(j) = FIELDS.iter().position(|f| f == h) {
                row.0[j] = rec.get(i).unwrap_or("").to_string();
            }
        }
        // формат прошлой версии импорта
        if let Some(sc) = site_col {
            let s = rec.get(sc).unwrap_or("");
            if !s.is_empty() && row.get("gg_id").is_empty() {
                row.set("gg_id", s);
            }
        }
        let id: i64 = row.get("id").trim().parse().map_err(|_| format!("неверный id «{}»", row.get("id")))?;
        if row.get("sources").is_empty() {
            row.set("sources", if id < 100000 { "tracker" } else { "local" });
        }
        rows.push(row);
    }
    Ok(rows)
}

/// Запись как у Python csv.DictWriter: BOM, CRLF, кавычки по необходимости.
pub fn write_rows(path: &Path, rows: &[Row]) -> Result<(), String> {
    let mut buf: Vec<u8> = "\u{feff}".as_bytes().to_vec();
    {
        let mut w = csv::WriterBuilder::new().terminator(csv::Terminator::CRLF).from_writer(&mut buf);
        w.write_record(FIELDS).map_err(|e| e.to_string())?;
        for r in rows {
            w.write_record(r.0.iter()).map_err(|e| e.to_string())?;
        }
        w.flush().map_err(|e| e.to_string())?;
    }
    if let Some(p) = path.parent() {
        if !p.as_os_str().is_empty() {
            std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
        }
    }
    let tmp = path.with_extension("csv.tmp");
    std::fs::write(&tmp, &buf).map_err(|e| format!("{}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("{}: {e}", path.display()))
}

// ====================================================================== сведение

pub struct MergeInfo {
    pub stats: Counter,
    /// индексы добавленных строк
    pub added: Vec<usize>,
}

fn cell(x: f64, y: f64) -> (i64, i64) {
    ((x / 16.0).floor() as i64, (y / 16.0).floor() as i64)
}

/// Пары (точка, запись) один-к-одному: в каждой связной группе — больше пар, при равенстве — меньше
/// сумма расстояний; слишком большие группы (> limit вариантов) — жадно по расстоянию.
/// `cand`: (расстояние, номер точки, id записи). Порядок результата — как в Python.
pub fn assign_pairs(cand: &[(f64, usize, i64)], limit: usize) -> Vec<(usize, i64)> {
    // объединение точек и записей в связные группы
    let mut nodes: HashMap<(bool, i64), usize> = HashMap::new();
    let mut parent: Vec<usize> = Vec::new();
    let mut node = |k: (bool, i64), parent: &mut Vec<usize>| -> usize {
        *nodes.entry(k).or_insert_with(|| {
            parent.push(parent.len());
            parent.len() - 1
        })
    };
    fn find(parent: &mut [usize], mut x: usize) -> usize {
        while parent[x] != x {
            parent[x] = parent[parent[x]];
            x = parent[x];
        }
        x
    }
    let mut ids = Vec::with_capacity(cand.len());
    for &(_, i, rid) in cand {
        let a = node((false, i as i64), &mut parent);
        let b = node((true, rid), &mut parent);
        ids.push(a);
        let (ra, rb) = (find(&mut parent, a), find(&mut parent, b));
        if ra != rb {
            parent[rb] = ra;
        }
    }
    let mut order: Vec<usize> = (0..cand.len()).collect();
    order.sort_by(|&x, &y| {
        let (a, b) = (cand[x], cand[y]);
        a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2))
    });
    let mut groups: Vec<(usize, Vec<(f64, usize, i64)>)> = Vec::new();
    for &e in &order {
        let root = find(&mut parent, ids[e]);
        match groups.iter_mut().find(|g| g.0 == root) {
            Some(g) => g.1.push(cand[e]),
            None => groups.push((root, vec![cand[e]])),
        }
    }
    let mut out = Vec::new();
    for (_, es) in groups {
        let mut pts: Vec<usize> = es.iter().map(|e| e.1).collect();
        pts.sort();
        pts.dedup();
        let mut combos: usize = 1;
        for &i in &pts {
            combos = combos.saturating_mul(1 + es.iter().filter(|e| e.1 == i).count());
        }
        if combos > limit {
            let (mut up, mut ur) = (HashSet::new(), HashSet::new());
            for &(_, i, rid) in &es {
                if !up.contains(&i) && !ur.contains(&rid) {
                    up.insert(i);
                    ur.insert(rid);
                    out.push((i, rid));
                }
            }
            continue;
        }
        struct Best {
            n: usize,
            cost: f64,
            pairs: Vec<(usize, i64)>,
        }
        fn go(k: usize, pts: &[usize], es: &[(f64, usize, i64)], used: &mut Vec<i64>, cost: f64,
              cur: &mut Vec<(usize, i64)>, best: &mut Best) {
            if k == pts.len() {
                if cur.len() > best.n || (cur.len() == best.n && cost < best.cost - 1e-9) {
                    *best = Best { n: cur.len(), cost, pairs: cur.clone() };
                }
                return;
            }
            for &(d, i, rid) in es {
                if i == pts[k] && !used.contains(&rid) {
                    used.push(rid);
                    cur.push((i, rid));
                    go(k + 1, pts, es, used, cost + d, cur, best);
                    cur.pop();
                    used.pop();
                }
            }
            go(k + 1, pts, es, used, cost, cur, best);
        }
        let mut best = Best { n: 0, cost: 0.0, pairs: Vec::new() };
        go(0, &pts, &es, &mut Vec::new(), 0.0, &mut Vec::new(), &mut best);
        out.extend(best.pairs);
    }
    out
}

/// Сведение точек источников с базой (как `merge` в Python):
/// источники по очереди (silverpalace.gg, tracker, wiki); внутри источника —
/// 1) явная ссылка или уже сохранённый id этого источника;
/// 2) копия точки трекера у вики (6000000000000+N) рядом с обычной точкой вики того же вида — пропуск;
/// 3) по расстоянию один-к-одному (`assign_pairs`), кандидаты без СВОЕГО id этого источника;
/// 4) сундук того же типа ближе SAME_SPOT — та же точка (второй id сайта);
/// 5) остальное — новые записи.
pub fn merge(rows: &mut Vec<Row>, pts: &[Point]) -> MergeInfo {
    let mut by_id: HashMap<i64, usize> = HashMap::new();
    let mut by_src: HashMap<(String, String), usize> = HashMap::new();
    let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (i, r) in rows.iter().enumerate() {
        by_id.insert(r.id(), i);
    }
    for (i, r) in rows.iter().enumerate() {
        if !r.get("gg_id").is_empty() {
            by_src.insert(("silverpalace.gg".into(), r.get("gg_id").into()), i);
        }
    }
    for (i, r) in rows.iter().enumerate() {
        if !r.get("wiki_id").is_empty() {
            by_src.insert(("wiki".into(), r.get("wiki_id").into()), i);
        }
    }
    for (i, r) in rows.iter().enumerate() {
        let (x, y) = r.xy();
        grid.entry(cell(x, y)).or_default().push(i);
    }
    fn near(grid: &HashMap<(i64, i64), Vec<usize>>, x: f64, y: f64, radius: f64) -> Vec<usize> {
        let (cx, cy) = cell(x, y);
        let k = (radius / 16.0).floor() as i64 + 1;
        let mut out = Vec::new();
        for dx in -k..=k {
            for dy in -k..=k {
                if let Some(v) = grid.get(&(cx + dx, cy + dy)) {
                    out.extend_from_slice(v);
                }
            }
        }
        out
    }
    let mut claimed: HashMap<&str, HashSet<i64>> = HashMap::new();
    let mut next_id = by_id.keys().max().copied().unwrap_or(0) + 1;
    let mut stats = Counter::new();
    let mut added = Vec::new();

    let attach = |rows: &mut Vec<Row>, bi: usize, p: &Point, claimed: &mut HashMap<&'static str, HashSet<i64>>,
                  by_src: &mut HashMap<(String, String), usize>, stats: &mut Counter| {
        let src = p.source;
        let b = &mut rows[bi];
        claimed.entry(src).or_default().insert(b.id());
        let mut srcs: Vec<String> = b.get("sources").split(';').filter(|s| !s.is_empty()).map(str::to_string).collect();
        if !srcs.iter().any(|s| s == src) {
            srcs.push(src.to_string());
            b.set("sources", srcs.join(";"));
        }
        match src {
            "silverpalace.gg" => {
                if b.get("gg_id").is_empty() {
                    b.set("gg_id", p.sid.clone());
                }
                if b.get("street").is_empty() {
                    b.set("street", p.street.clone());
                }
                by_src.insert((src.into(), p.sid.clone()), bi);
            }
            "wiki" => {
                if b.get("wiki_id").is_empty() {
                    b.set("wiki_id", p.sid.clone());
                }
                by_src.insert((src.into(), p.sid.clone()), bi);
                if p.layer == "sewer" && b.get("layer") != "sewer" {
                    bump(stats, "wiki: слой исправлен на канализацию");
                    b.set("layer", "sewer");
                }
            }
            "tracker" => {
                if let Some(st) = p.status.as_deref().filter(|s| !s.is_empty() && *s != b.get("status")) {
                    let old = if b.get("status").is_empty() { "—" } else { b.get("status") };
                    bump(stats, format!("tracker: статус {old} → {st}"));
                    b.set("status", st);
                }
            }
            _ => {}
        }
        bump(stats, format!("{src}: совпало"));
    };

    let mut sources: Vec<&'static str> = pts.iter().map(|p| p.source).collect();
    sources.sort();
    sources.dedup();
    for src in sources {
        let own: Vec<&Point> = pts.iter().filter(|p| p.source == src).collect();
        let mut sorted = own.clone();
        sorted.sort_by(|a, b| a.sid.cmp(&b.sid));
        let mut todo: Vec<&Point> = Vec::new();
        for p in sorted {
            let mut base = p.link_id.and_then(|l| by_id.get(&l).copied());
            if base.is_none() {
                base = by_src.get(&(src.to_string(), p.sid.clone())).copied();
            }
            if let Some(bi) = base {
                attach(rows, bi, p, &mut claimed, &mut by_src, &mut stats);
                continue;
            }
            if src == "wiki" && p.link_id.is_some() {
                let g = match_group(p.type_id);
                let copy = own.iter().any(|q| {
                    !std::ptr::eq(*q, p) && q.link_id.is_none() && match_group(q.type_id) == g
                        && (q.x - p.x).hypot(q.y - p.y) <= SAME_SPOT
                });
                if copy {
                    bump(&mut stats, "wiki: копия точки трекера на том же месте, пропущена");
                    continue;
                }
            }
            todo.push(p);
        }
        // по расстоянию, один-к-одному
        let field = match src {
            "silverpalace.gg" => Some("gg_id"),
            "wiki" => Some("wiki_id"),
            _ => None,
        };
        let mut cand: Vec<(f64, usize, i64)> = Vec::new();
        {
            let cl = claimed.entry(src).or_default();
            for (i, p) in todo.iter().enumerate() {
                let g = match_group(p.type_id);
                let radius = match_radius(p.type_id, &g);
                for ri in near(&grid, p.x, p.y, radius) {
                    let r = &rows[ri];
                    if cl.contains(&r.id()) || match_group(r.type_id()) != g {
                        continue;
                    }
                    if field.is_some_and(|f| !r.get(f).is_empty()) {
                        continue; // у записи уже есть другая точка этого источника
                    }
                    let (rx, ry) = r.xy();
                    let d = (rx - p.x).hypot(ry - p.y);
                    if d <= radius {
                        cand.push((d, i, r.id()));
                    }
                }
            }
        }
        let mut done: HashSet<usize> = HashSet::new();
        for (i, rid) in assign_pairs(&cand, 200_000) {
            done.insert(i);
            let bi = by_id[&rid];
            attach(rows, bi, todo[i], &mut claimed, &mut by_src, &mut stats);
        }
        for (i, p) in todo.iter().enumerate() {
            if done.contains(&i) {
                continue;
            }
            let mut same = None;
            if CHEST_TYPES.contains(&p.type_id) {
                for ri in near(&grid, p.x, p.y, SAME_SPOT) {
                    let r = &rows[ri];
                    let (rx, ry) = r.xy();
                    if r.type_id() == p.type_id && r.get("layer") == p.layer && (rx - p.x).hypot(ry - p.y) <= SAME_SPOT {
                        same = Some(ri);
                        break;
                    }
                }
            }
            if let Some(si) = same {
                bump(&mut stats, format!("{src}: второй id сундука на том же месте"));
                let r = &mut rows[si];
                let mut srcs: Vec<String> = r.get("sources").split(';').filter(|s| !s.is_empty()).map(str::to_string).collect();
                if !srcs.iter().any(|s| s == src) {
                    srcs.push(src.to_string());
                    r.set("sources", srcs.join(";"));
                }
                by_src.insert((src.to_string(), p.sid.clone()), si);
                continue;
            }
            // новая точка
            let new_id = if src == "tracker" {
                p.sid.parse().unwrap_or(next_id)
            } else {
                next_id += 1;
                next_id - 1
            };
            let dist = district_csv(&p.district);
            let sewer = p.layer == "sewer";
            let zone = if sewer && !dist.is_empty() {
                format!("Канализация · {dist}")
            } else if !dist.is_empty() {
                dist
            } else if sewer {
                "Канализация".into()
            } else {
                String::new()
            };
            let row = Row([
                new_id.to_string(),
                format!("{:.1}", p.x),
                format!("{:.1}", p.y),
                if sewer { "-1".into() } else { "0".into() },
                zone,
                p.type_id.to_string(),
                p.type_ru.clone(),
                p.status.clone().filter(|s| !s.is_empty()).unwrap_or_else(|| "site".into()),
                p.hint.clone(),
                if sewer || src == "wiki" { String::new() } else { "слой не указан в источнике".into() },
                p.type_en.clone(),
                p.layer.into(),
                src.into(),
                if src == "silverpalace.gg" { p.sid.clone() } else { String::new() },
                if src == "wiki" { p.sid.clone() } else { String::new() },
                p.street.clone(),
            ]);
            rows.push(row);
            let ni = rows.len() - 1;
            by_id.insert(new_id, ni);
            by_src.insert((src.to_string(), p.sid.clone()), ni);
            grid.entry(cell(p.x, p.y)).or_default().push(ni);
            claimed.entry(src).or_default().insert(new_id);
            added.push(ni);
            bump(&mut stats, format!("{src}: добавлено"));
        }
    }
    MergeInfo { stats, added }
}

/// Новым точкам без района (вики) — район ближайшей точки базы.
pub fn fill_districts(rows: &mut [Row]) -> usize {
    let known: Vec<(f64, f64, String)> = rows
        .iter()
        .filter(|r| !r.get("zone").is_empty() && r.get("zone") != "Канализация")
        .map(|r| {
            let (x, y) = r.xy();
            (x, y, r.get("zone").to_string())
        })
        .collect();
    if known.is_empty() {
        return 0;
    }
    let mut fixed = 0;
    for r in rows.iter_mut() {
        if !r.get("zone").is_empty() && r.get("zone") != "Канализация" {
            continue;
        }
        let (x, y) = r.xy();
        let mut near = &known[0];
        let mut nd = f64::INFINITY;
        for k in &known {
            let d = (k.0 - x).powi(2) + (k.1 - y).powi(2);
            if d < nd {
                nd = d;
                near = k;
            }
        }
        let d = near.2.strip_prefix("Канализация · ").unwrap_or(&near.2).to_string();
        r.set("zone", if r.get("layer") == "sewer" { format!("Канализация · {d}") } else { d });
        fixed += 1;
    }
    fixed
}

// ---------------------------------------------------------------------- коды сейфов

static CODE_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)(?:code\W*(\d{4})\b|\b(\d{4})\s*code\b)").unwrap());
static ANY4_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b(\d{4})\b").unwrap());
static GG_PREFIX_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[a-z]+").unwrap());

pub fn hint_code(r: &Row) -> Option<String> {
    let hint = r.get("hint");
    if let Some(c) = CODE_RE.captures(hint) {
        return c.get(1).or(c.get(2)).map(|m| m.as_str().to_string());
    }
    if r.get("type_id") == "5" {
        return ANY4_RE.captures(hint).map(|c| c[1].to_string());
    }
    None
}

fn append(s: &str, add: &str) -> String {
    if s.is_empty() { add.to_string() } else { format!("{s}; {add}") }
}

pub fn apply_codes(rows: &mut [Row], codes: &LifeCodes) -> Vec<String> {
    let mut lines = Vec::new();
    // точная привязка: id сейфа на silverpalace.life = id точки на silverpalace.gg
    let mut by_gg: HashMap<String, usize> = HashMap::new();
    for (i, r) in rows.iter().enumerate() {
        if !r.get("gg_id").is_empty() {
            by_gg.insert(GG_PREFIX_RE.replace(r.get("gg_id"), "").into_owned(), i);
        }
    }
    let mut exact = 0;
    for (_, lst) in codes {
        for (code, gid) in lst {
            let Some(&ri) = by_gg.get(gid) else { continue };
            let r = &mut rows[ri];
            let old = hint_code(r);
            if old.as_deref() == Some(code.as_str()) {
                continue;
            }
            let hint = match &old {
                Some(o) => r.get("hint").replace(o.as_str(), code),
                None => append(r.get("hint"), &format!("Code: {code}")),
            };
            r.set("hint", hint);
            r.set("note", append(r.get("note"), "код по silverpalace.life"));
            lines.push(format!("  #{}: код {code} по silverpalace.life{}", r.get("id"),
                               old.map(|o| format!(" (был {o})")).unwrap_or_default()));
            exact += 1;
        }
    }
    if exact > 0 {
        lines.push(format!("  кодов привязано точно по id точки: {exact}"));
    }
    let codes: Vec<(String, Vec<String>)> =
        codes.iter().map(|(d, l)| (d.clone(), l.iter().map(|c| c.0.clone()).collect())).collect();
    let all_codes: HashSet<&String> = codes.iter().flat_map(|c| c.1.iter()).collect();
    // где каждый код уже записан в базе (у сейфа в другом районе тоже считается: границы районов условны)
    let mut safe_with: HashMap<String, usize> = HashMap::new();
    for (i, r) in rows.iter().enumerate() {
        if r.get("type_id") == "5" {
            if let Some(c) = hint_code(r) {
                safe_with.insert(c, i);
            }
        }
    }
    let safe_info: HashMap<String, (String, String)> = safe_with
        .iter()
        .map(|(c, &i)| (c.clone(), (rows[i].get("id").to_string(), rows[i].get("zone").to_string())))
        .collect();
    for (dist_en, lst) in &codes {
        let dist = district_csv(dist_en);
        let safes: Vec<usize> =
            (0..rows.len()).filter(|&i| rows[i].get("type_id") == "5" && rows[i].get("zone").ends_with(&dist)).collect();
        let have: HashSet<String> = safes.iter().filter_map(|&i| hint_code(&rows[i])).collect();
        // коды, записанные у других типов (часто сейф отмечен как сундук)
        let mut elsewhere: HashMap<String, (String, String)> = HashMap::new();
        for r in rows.iter() {
            if r.get("zone").ends_with(&dist) && r.get("type_id") != "5" {
                if let Some(c) = hint_code(r) {
                    elsewhere.insert(c, (r.get("id").to_string(), r.get("type_en").to_string()));
                }
            }
        }
        for c in lst.iter().filter(|c| !have.contains(*c) && safe_info.contains_key(*c)) {
            let (id, zone) = &safe_info[c];
            lines.push(format!("  {dist_en}: код {c} записан у сейфа #{id} в районе «{zone}»"));
        }
        let mut missing: Vec<&String> = lst.iter().filter(|c| !have.contains(*c) && !safe_info.contains_key(*c)).collect();
        let no_code: Vec<usize> = safes.iter().copied().filter(|&i| hint_code(&rows[i]).is_none()).collect();
        let mut extra: Vec<&String> = have.iter().filter(|c| !lst.contains(c) && !all_codes.contains(c)).collect();
        extra.sort();
        if missing.len() == 1 && no_code.len() == 1 {
            let r = &mut rows[no_code[0]];
            r.set("hint", append(r.get("hint"), &format!("Code: {}", missing[0])));
            r.set("note", append(r.get("note"), "код по silverpalace.life"));
            lines.push(format!("  {dist_en}: код {} подставлен в #{}", missing[0], r.get("id")));
            missing.clear();
        }
        for c in missing {
            let wh = elsewhere.get(c).map(|(id, en)| format!(" (записан у #{id} {en})")).unwrap_or_default();
            lines.push(format!("  {dist_en}: код {c} есть на silverpalace.life, но не у сейфа в базе{wh}"));
        }
        for c in extra {
            lines.push(format!("  {dist_en}: код {c} в базе, но не в списке silverpalace.life"));
        }
    }
    lines
}

// ====================================================================== источники из кэша

/// Откуда взят источник.
#[derive(Debug, Clone)]
pub struct SourceFound {
    /// «silverpalace.gg», «silverpalacegame.wiki», «silverpalace.life», «silverpalacetracker.com»
    pub source: String,
    pub browser: String,
    pub url: String,
    pub modified: SystemTime,
}

/// Данные сайтов, найденные в кэше (или в файле трекера).
#[derive(Debug, Clone, Default)]
pub struct Sources {
    pub gg: Option<(SourceFound, String)>,
    pub wiki: Option<(SourceFound, Value)>,
    /// порядок категорий вики из скрипта страницы (если найден)
    pub wiki_cats: Option<Vec<String>>,
    pub life: Option<(SourceFound, String)>,
    pub tracker: Option<(SourceFound, Value)>,
}

impl Sources {
    pub fn is_empty(&self) -> bool {
        self.gg.is_none() && self.wiki.is_none() && self.life.is_none() && self.tracker.is_none()
    }
}

fn found(source: &str, r: &CachedResponse) -> SourceFound {
    SourceFound { source: source.into(), browser: r.browser.clone(), url: r.url.clone(), modified: r.modified }
}

/// Выбор самых свежих подходящих ответов (список уже отсортирован: новые первыми).
pub fn pick_sources(responses: &[CachedResponse]) -> Sources {
    let mut s = Sources::default();
    for r in responses {
        let m = |p: &str| browser_cache::url_matches(&r.url, &[p]);
        if s.gg.is_none() && m(PAT_GG) {
            let text = r.text();
            if gg_is_bundle(&text) {
                s.gg = Some((found("silverpalace.gg", r), text));
            }
        } else if s.wiki.is_none() && m(PAT_WIKI_JSON) {
            if let Ok(v) = serde_json::from_slice::<Value>(&r.body) {
                if v.get("floors").is_some_and(Value::is_array) {
                    s.wiki = Some((found("silverpalacegame.wiki", r), v));
                }
            }
        } else if s.wiki_cats.is_none() && m(PAT_WIKI_JS) {
            s.wiki_cats = wiki_categories_from_js(&r.text());
        } else if s.life.is_none() && m(PAT_LIFE) {
            let text = r.text();
            if text.contains("class=\"vaults\"") || text.contains("class=\"kind") {
                s.life = Some((found("silverpalace.life", r), text));
            }
        } else if s.tracker.is_none() && m(PAT_TRACKER) {
            if let Ok(v) = serde_json::from_slice::<Value>(&r.body) {
                if v.get("markers").is_some() || v.is_array() {
                    s.tracker = Some((found("silverpalacetracker.com", r), v));
                }
            }
        }
    }
    s
}

// ====================================================================== обновление базы

#[derive(Debug, Clone, Default)]
pub struct Options {
    /// также предметы, еда, материалы (их тысячи)
    pub items: bool,
    /// markers.json трекера, сохранённый пользователем (важнее кэша)
    pub tracker_file: Option<PathBuf>,
    /// куда сохранить exploration.json (None — не сохранять)
    pub exploration_dir: Option<PathBuf>,
    /// куда записать текст отчёта (None — не писать)
    pub report_file: Option<PathBuf>,
}

#[derive(Debug, Clone, Default)]
pub struct Report {
    pub sources: Vec<SourceFound>,
    /// точек из каждого источника
    pub points: BTreeMap<String, usize>,
    pub errors: Vec<String>,
    pub base_count: usize,
    pub total: usize,
    pub matched: usize,
    pub added: usize,
    /// записей базы, у которых что-то поменялось
    pub changed: usize,
    pub stats: Counter,
    pub unknown: Counter,
    pub backup: Option<PathBuf>,
    pub exploration_saved: bool,
    /// полный текст отчёта по строкам
    pub lines: Vec<String>,
}

fn when(t: SystemTime) -> String {
    let dt: chrono::DateTime<chrono::Local> = t.into();
    dt.format("%Y-%m-%d %H:%M").to_string()
}

fn py_dict(c: &BTreeMap<String, usize>) -> String {
    let inner: Vec<String> = c.iter().map(|(k, v)| format!("'{k}': {v}")).collect();
    format!("{{{}}}", inner.join(", "))
}

/// Главная функция для кнопки «Обновить точки и карту»: данные из кэша браузеров, база → out_csv.
pub fn update_from_browser_cache(base_csv: &Path, out_csv: &Path) -> Result<Report, String> {
    let opts = Options {
        exploration_dir: Some(crate::paths::app_dir()),
        report_file: Some(out_csv.with_file_name("merge_report.txt")),
        ..Options::default()
    };
    update_with(base_csv, out_csv, &opts)
}

pub fn update_with(base_csv: &Path, out_csv: &Path, opts: &Options) -> Result<Report, String> {
    let responses = browser_cache::find(&PATTERNS);
    let mut sources = pick_sources(&responses);
    if let Some(f) = &opts.tracker_file {
        let text = std::fs::read_to_string(f).map_err(|e| format!("{}: {e}", f.display()))?;
        let v: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| format!("{}: {e}", f.display()))?;
        let modified = std::fs::metadata(f).and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
        sources.tracker = Some((
            SourceFound { source: "silverpalacetracker.com".into(), browser: "файл".into(), url: f.display().to_string(), modified },
            v,
        ));
    }
    update_from_sources(base_csv, out_csv, &sources, opts)
}

/// Сведение по уже найденным источникам (без чтения кэша) — для проверок.
pub fn update_from_sources(base_csv: &Path, out_csv: &Path, src: &Sources, opts: &Options) -> Result<Report, String> {
    if src.is_empty() {
        return Err(crate::t!(
            "В кэше браузеров нет данных сайтов карт. Откройте в браузере silverpalace.gg/map, \
             silverpalacegame.wiki/tools/interactive-map и silverpalace.life/database/exploration, \
             дождитесь загрузки карты и повторите.",
            "No map-site data was found in your browser caches. Open silverpalace.gg/map, \
             silverpalacegame.wiki/tools/interactive-map and silverpalace.life/database/exploration in a browser, \
             wait for the map to load and try again."
        )
        .into());
    }
    let mut rep = Report::default();
    let mut lines = vec![format!("Сведение {} (из кэша браузеров)", chrono::Local::now().format("%Y-%m-%d %H:%M"))];
    let mut unknown = Counter::new();
    let mut pts: Vec<Point> = Vec::new();
    let from = |f: &SourceFound| format!("{}, {}, {}", f.browser, when(f.modified), f.url);

    if let Some((f, js)) = &src.gg {
        let got = gg_points(js, opts.items, &mut unknown);
        lines.push(format!("silverpalace.gg: {} точек ({})", got.len(), from(f)));
        rep.points.insert(f.source.clone(), got.len());
        rep.sources.push(f.clone());
        pts.extend(got);
    } else {
        lines.push("silverpalace.gg: нет в кэше (откройте silverpalace.gg/map в браузере)".into());
    }
    if let Some((f, data)) = &src.wiki {
        let cats: Vec<String> =
            src.wiki_cats.clone().unwrap_or_else(|| WIKI_CATS.iter().map(|s| s.to_string()).collect());
        let got = wiki_points(data, &cats, opts.items, &mut unknown);
        lines.push(format!("silverpalacegame.wiki: {} точек, категорий {} ({})", got.len(), cats.len(), from(f)));
        rep.points.insert(f.source.clone(), got.len());
        rep.sources.push(f.clone());
        pts.extend(got);
    } else {
        lines.push("silverpalacegame.wiki: нет в кэше (откройте silverpalacegame.wiki/tools/interactive-map)".into());
    }
    if let Some((f, data)) = &src.tracker {
        let got = tracker_points(data, &mut unknown);
        lines.push(format!("silverpalacetracker.com: {} точек ({})", got.len(), from(f)));
        rep.points.insert(f.source.clone(), got.len());
        rep.sources.push(f.clone());
        pts.extend(got);
    }

    let mut rows = read_rows(base_csv)?;
    let orig = rows.clone();
    rep.base_count = rows.len();
    let info = merge(&mut rows, &pts);
    let fixed = fill_districts(&mut rows);

    if let Some((f, html)) = &src.life {
        rep.sources.push(f.clone());
        let expl = life_exploration(html);
        if expl.len() >= 20 {
            let total: i64 = expl.values().filter_map(|v| v.get(1).and_then(Value::as_i64)).sum();
            if let Some(dir) = &opts.exploration_dir {
                let mut buf = Vec::new();
                let fmt = serde_json::ser::PrettyFormatter::with_indent(b" ");
                let mut ser = serde_json::Serializer::with_formatter(&mut buf, fmt);
                serde::Serialize::serialize(&Value::Object(expl.clone()), &mut ser).map_err(|e| e.to_string())?;
                match std::fs::create_dir_all(dir).and_then(|_| std::fs::write(dir.join("exploration.json"), &buf)) {
                    Ok(()) => {
                        rep.exploration_saved = true;
                        lines.push(format!("silverpalace.life: заданий исследования {total} в {} видах (сохранено в exploration.json)", expl.len()));
                    }
                    Err(e) => lines.push(format!("silverpalace.life: exploration.json не записан ({e})")),
                }
            }
        }
        match life_codes(html) {
            Ok(codes) => {
                let n: usize = codes.iter().map(|c| c.1.len()).sum();
                lines.push(format!("silverpalace.life: кодов сейфов {n} в {} районах ({})", codes.len(), from(f)));
                let l = apply_codes(&mut rows, &codes);
                if l.is_empty() {
                    lines.push("  все коды сейфов в базе совпадают".into());
                }
                lines.extend(l);
            }
            Err(e) => {
                lines.push(format!("silverpalace.life: ОШИБКА {e}"));
                rep.errors.push(e);
            }
        }
    } else {
        lines.push("silverpalace.life: нет в кэше (коды сейфов не сверены)".into());
    }

    // резервная копия прежнего файла
    if out_csv.exists() {
        let stem = out_csv.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let ext = out_csv.extension().map(|s| format!(".{}", s.to_string_lossy())).unwrap_or_default();
        let bak = out_csv.with_file_name(format!("{stem}.bak-{}{ext}", chrono::Local::now().format("%Y%m%d-%H%M%S")));
        std::fs::copy(out_csv, &bak).map_err(|e| format!("резервная копия {}: {e}", bak.display()))?;
        lines.push(format!("Резервная копия базы: {}", bak.file_name().unwrap_or_default().to_string_lossy()));
        rep.backup = Some(bak);
    }
    write_rows(out_csv, &rows)?;

    rep.total = rows.len();
    rep.added = info.added.len();
    rep.matched = info.stats.iter().filter(|(k, _)| k.ends_with(": совпало")).map(|(_, v)| v).sum();
    rep.changed = orig.iter().zip(rows.iter()).filter(|(a, b)| a != b).count();
    lines.push(format!("\nБыло записей: {}, стало: {} -> {}", rep.base_count, rep.total, out_csv.display()));
    lines.extend(info.stats.iter().map(|(k, v)| format!("  {k}: {v}")));
    if fixed > 0 {
        lines.push(format!("  район определён по соседям: {fixed}"));
    }
    lines.push(format!("  записей базы изменено: {}", rep.changed));
    let mut conf: BTreeMap<usize, usize> = BTreeMap::new();
    for r in &rows {
        *conf.entry(r.get("sources").split(';').filter(|s| !s.is_empty()).count()).or_insert(0) += 1;
    }
    lines.push(format!(
        "Подтверждений на точку: {}",
        conf.iter().map(|(k, v)| format!("{k} ист. — {v}")).collect::<Vec<_>>().join(", ")
    ));
    if !unknown.is_empty() {
        lines.push(format!("Незнакомые категории (пропущены): {}", py_dict(&unknown)));
    }
    let mut by_type: BTreeMap<String, usize> = BTreeMap::new();
    for &i in &info.added {
        *by_type.entry(rows[i].get("type_en").to_string()).or_insert(0) += 1;
    }
    lines.push(format!("\nДобавлено по типам: {}", py_dict(&by_type)));
    if let Some(rf) = &opts.report_file {
        if let Err(e) = std::fs::write(rf, lines.join("\n")) {
            rep.errors.push(format!("отчёт {}: {e}", rf.display()));
        }
    }
    rep.stats = info.stats;
    rep.unknown = unknown;
    rep.lines = lines;
    Ok(rep)
}

// ====================================================================== проверки

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser_cache::testutil::*;
    use crate::browser_cache::{find_in, CacheKind, CacheRoot};

    /// Набор сделан Python-версией (`importer.main` без сети), ожидаемые файлы — её вывод.
    const FIX: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/importer");

    fn fix(name: &str) -> String {
        std::fs::read_to_string(Path::new(FIX).join(name)).unwrap()
    }

    fn sf(source: &str) -> SourceFound {
        SourceFound { source: source.into(), browser: "тест".into(), url: source.into(), modified: SystemTime::UNIX_EPOCH }
    }

    fn fixture_sources() -> Sources {
        Sources {
            gg: Some((sf("silverpalace.gg"), fix("gg_chunk.js"))),
            wiki: Some((sf("silverpalacegame.wiki"), serde_json::from_str(&fix("city.json")).unwrap())),
            wiki_cats: None,
            life: Some((sf("silverpalace.life"), fix("life.html"))),
            tracker: Some((sf("silverpalacetracker.com"), serde_json::from_str(&fix("tracker.json")).unwrap())),
        }
    }

    fn assert_same_csv(got: &Path, expected: &str) {
        let got = std::fs::read(got).unwrap();
        let exp = std::fs::read(Path::new(FIX).join(expected)).unwrap();
        if got != exp {
            let g = String::from_utf8_lossy(&got);
            let e = String::from_utf8_lossy(&exp);
            for (i, (a, b)) in g.lines().zip(e.lines()).enumerate() {
                assert_eq!(a, b, "строка {i} в {expected}");
            }
            assert_eq!(g.lines().count(), e.lines().count(), "число строк {expected}");
            panic!("байты отличаются (BOM / переводы строк?)");
        }
    }

    #[test]
    fn same_as_python() {
        let tmp = tempfile::tempdir().unwrap();
        let out = tmp.path().join("markers_merged.csv");
        let opts = Options { exploration_dir: Some(tmp.path().into()), ..Options::default() };
        let rep = update_from_sources(&Path::new(FIX).join("base.csv"), &out, &fixture_sources(), &opts).unwrap();
        assert_same_csv(&out, "expected.csv");
        assert!(rep.backup.is_none());
        assert_eq!((rep.base_count, rep.total), (265, 297));
        assert_eq!(rep.stats["silverpalace.gg: совпало"], 125);
        assert_eq!(rep.stats["wiki: совпало"], 135);
        assert_eq!(rep.stats["silverpalace.gg: второй id сундука на том же месте"], 1);
        assert_eq!(rep.stats["wiki: копия точки трекера на том же месте, пропущена"], 1);
        assert_eq!(rep.matched, 125 + 135 + 36);
        assert_eq!(rep.added, 297 - 265);
        // случаи дублей: противник в 10 ед. сведён, два спинотрода в 16 ед. — разные, точка трекера в 6 ед. сведена
        let rows = read_rows(&out).unwrap();
        let by = |id: &str| rows.iter().find(|r| r.get("id") == id).unwrap().clone();
        assert_eq!(by("200010").get("sources"), "local;silverpalace.gg;wiki");
        assert_eq!((by("200011").get("gg_id"), by("200012").get("gg_id")), ("tD2", "tD3"));
        assert_eq!(by("200013").get("gg_id"), "tOWN");
        assert!(rows.iter().any(|r| r.get("gg_id") == "tD6" && r.get("sources") == "silverpalace.gg;tracker"));
        assert!(!rows.iter().any(|r| r.get("id") == "90003" || r.get("gg_id") == "tS2"));
        assert!(rep.changed > 100);
        assert_eq!(rep.unknown["gg: ошибка разбора"], 1);
        assert_eq!(rep.unknown["tracker:777 Weird"], 1);
        assert!(rep.exploration_saved);
        let got: Value = serde_json::from_str(&std::fs::read_to_string(tmp.path().join("exploration.json")).unwrap()).unwrap();
        let exp: Value = serde_json::from_str(&fix("expected_exploration.json")).unwrap();
        assert_eq!(got, exp);
        assert_eq!(std::fs::read_to_string(tmp.path().join("exploration.json")).unwrap(), fix("expected_exploration.json"));
        assert!(rep.lines.iter().any(|l| l.contains("кодов привязано точно по id точки")), "{:#?}", rep.lines);

        // повторный запуск поверх: резервная копия прежнего файла
        let before = std::fs::read(&out).unwrap();
        let rep2 = update_from_sources(&Path::new(FIX).join("base.csv"), &out, &fixture_sources(), &opts).unwrap();
        let bak = rep2.backup.expect("резервная копия");
        assert_eq!(std::fs::read(bak).unwrap(), before);

        // с предметами
        let out2 = tmp.path().join("items.csv");
        let opts = Options { items: true, ..Options::default() };
        update_from_sources(&Path::new(FIX).join("base.csv"), &out2, &fixture_sources(), &opts).unwrap();
        assert_same_csv(&out2, "expected_items.csv");
    }

    #[test]
    fn through_browser_caches() {
        let tmp = tempfile::tempdir().unwrap();
        let chrome = tmp.path().join("chrome");
        let ff = tmp.path().join("ff");
        let edge = tmp.path().join("edge");
        for d in [&chrome, &ff, &edge] {
            std::fs::create_dir_all(d).unwrap();
        }
        let gg = fix("gg_chunk.js");
        let k = |u: &str| format!("1/0/_dk_https://silverpalace.gg https://silverpalace.gg {u}");
        write_simple(&chrome, "00000000000000a1_0", &k("https://silverpalace.gg/_nuxt/Map.abc.js"), &br(gg.as_bytes()), Some("br"), 200, true);
        // другой чанк без точек и чужой сайт
        write_simple(&chrome, "00000000000000a2_0", &k("https://silverpalace.gg/_nuxt/entry.js"), &gzip(b"console.log(1)"), Some("gzip"), 200, true);
        write_simple(&chrome, "00000000000000a3_0", "https://mail.example/inbox", b"private", None, 200, false);
        let cats_js = format!(
            "const C=[{}];export{{C}}",
            WIKI_CATS.iter().map(|c| format!("{{key:\"{c}\",name:\"{c}\",icon:\"x\"}}")).collect::<Vec<_>>().join(",")
        );
        write_firefox(&ff, &"1".repeat(40), "a,:https://silverpalacegame.wiki/data/map/city.json", &gzip(fix("city.json").as_bytes()), Some("gzip"), 1_700_000_000, None);
        write_firefox(&ff, &"2".repeat(40), "a,:https://silverpalacegame.wiki/_astro/map.Bx1.js", &zstd(cats_js.as_bytes()), Some("zstd"), 1_700_000_000, None);
        write_blockfile(&edge, &[
            ("https://silverpalace.life/database/exploration/", br(fix("life.html").as_bytes()), Some("br")),
            ("1/0/_dk_https://silverpalacetracker.com https://silverpalacetracker.com https://silverpalacetracker.com/api/map/silvernia/markers.json",
             gzip(fix("tracker.json").as_bytes()), Some("gzip")),
        ]);
        let roots = [
            CacheRoot { browser: "Chrome".into(), profile: "Default".into(), path: chrome, kind: CacheKind::Chromium },
            CacheRoot { browser: "Firefox".into(), profile: "x.default".into(), path: ff, kind: CacheKind::Firefox },
            CacheRoot { browser: "Edge".into(), profile: "Profile 1".into(), path: edge, kind: CacheKind::Chromium },
        ];
        let resp = find_in(&roots, &PATTERNS);
        assert!(resp.iter().all(|r| !r.url.contains("mail.example")));
        let src = pick_sources(&resp);
        assert_eq!(src.gg.as_ref().unwrap().0.url, "https://silverpalace.gg/_nuxt/Map.abc.js");
        assert_eq!(src.wiki.as_ref().unwrap().0.browser, "Firefox (x.default)");
        assert_eq!(src.wiki_cats.as_ref().unwrap().len(), WIKI_CATS.len());
        assert_eq!(src.life.as_ref().unwrap().0.browser, "Edge (Profile 1)");
        assert!(src.tracker.is_some());
        let out = tmp.path().join("out.csv");
        let rep = update_from_sources(&Path::new(FIX).join("base.csv"), &out, &src, &Options::default()).unwrap();
        assert_same_csv(&out, "expected.csv");
        assert_eq!(rep.sources.len(), 4);
    }

    #[test]
    fn empty_cache_is_error() {
        let tmp = tempfile::tempdir().unwrap();
        let out = tmp.path().join("o.csv");
        let e = update_from_sources(&Path::new(FIX).join("base.csv"), &out, &Sources::default(), &Options::default());
        assert!(e.is_err());
        assert!(!out.exists());
    }

    #[test]
    fn one_to_one_pairs() {
        // жадный выбор отдал бы точке 0 запись 1, и точке 1 не осталось бы пары
        let cand = [(1.0, 0, 1), (2.0, 0, 2), (1.5, 1, 1)];
        assert_eq!(assign_pairs(&cand, 200_000), vec![(0, 2), (1, 1)]);
        assert_eq!(assign_pairs(&cand, 1), vec![(0, 1)]);
        // разные группы — в порядке ближайшей пары
        assert_eq!(assign_pairs(&[(5.0, 0, 10), (1.0, 1, 11)], 200_000), vec![(1, 11), (0, 10)]);
    }

    #[test]
    fn literal_parser() {
        let s = "x={k:`a\\`b`,n:\"q\\nr\",v:!0,w:!1,z:null,u:void 0,a:[1,.5,-2e3,'s'],o:{\"p\":5.},t:true};";
        let v = LiteralParser::new(s, 2).parse().unwrap();
        assert_eq!(v.get("k"), Some(&Js::Str("a`b".into())));
        assert_eq!(v.get("n"), Some(&Js::Str("q\nr".into())));
        assert_eq!(v.get("v"), Some(&Js::Bool(true)));
        assert_eq!(v.get("w"), Some(&Js::Bool(false)));
        assert_eq!(v.get("u"), Some(&Js::Null));
        assert_eq!(v.get("a"), Some(&Js::Arr(vec![Js::Num(1.0), Js::Num(0.5), Js::Num(-2000.0), Js::Str("s".into())])));
        assert_eq!(v.get("o").and_then(|o| o.get("p")), Some(&Js::Num(5.0)));
        assert!(LiteralParser::new("{k:`a`,x:", 0).parse().is_err());
        assert_eq!(Js::Num(12345.0).py_str(), "12345.0");
    }
}
