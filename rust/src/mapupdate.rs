//! «Обновить карту с трекера»: тайлы карты из кэша браузера → папка map программы.
//!
//! Программа сама на сайт не ходит: пользователь открывает https://silverpalacetracker.com/en/map,
//! браузер кладёт тайлы `/tiles/silvernia/{x}_{y}.webp?v=…` в свой кэш, а мы их оттуда берём.
//! Порядок: [`check`] (что есть в кэше и чего не хватает) → [`prepare`] (тайлы проверены, найден сдвиг
//! прежней карты внутри новой) → [`apply`] (прежняя карта — в резервную копию, новая — на её место,
//! при сдвиге координаты базы точек переносятся). Точки при этом не меняются: это отдельный шаг.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::browser_cache::{self, CacheRoot, CachedResponse};
use crate::importer::{self, TrackerMap};
use crate::maplayout::{self, MapLayout, Offset};

/// Страница карты трекера: её открывает пользователь.
pub const TRACKER_MAP_PAGE: &str = "https://silverpalacetracker.com/en/map";
/// Адрес markers.json трекера (его можно открыть в браузере и сохранить).
pub const TRACKER_MARKERS_URL: &str = "https://silverpalacetracker.com/api/map/silvernia/markers.json";
/// Тайлы карты трекера в кэше браузера.
pub const PAT_TILES: &str = "silverpalacetracker.com/tiles/silvernia/";

/// Тайлы одной версии карты, найденные в кэше.
#[derive(Debug, Clone)]
pub struct CachedMap {
    /// версия тайлов (параметр v= в адресе), "" — без версии
    pub version: String,
    pub browser: String,
    pub modified: SystemTime,
    pub tiles: BTreeMap<(usize, usize), Vec<u8>>,
    /// сетка, которую ждём: по markers.json трекера, иначе по самым дальним найденным тайлам
    pub layout: MapLayout,
}

impl CachedMap {
    /// Каких тайлов сетки не хватает.
    pub fn missing(&self) -> Vec<(usize, usize)> {
        let l = self.layout;
        (0..l.rows).flat_map(|r| (0..l.cols).map(move |c| (c, r))).filter(|k| !self.tiles.contains_key(k)).collect()
    }
}

/// Что не так с кэшем (для подсказки пользователю).
#[derive(Debug, Clone, PartialEq)]
pub enum Problem {
    /// не нашлось ни одного известного браузера
    NoBrowsers,
    /// браузеры есть, но карты трекера в их кэше нет
    NoTiles { browsers: Vec<String> },
    /// карта есть, но не вся: не хватает тайлов (обычно страница не догрузилась)
    Incomplete { browser: String, missing: Vec<(usize, usize)>, layout: MapLayout },
}

/// Итог проверки кэша.
#[derive(Debug, Clone)]
pub struct Check {
    /// браузеры, чей кэш удалось открыть
    pub browsers: Vec<String>,
    /// самая свежая полная карта трекера (если есть)
    pub found: Option<CachedMap>,
    /// сведения о карте из markers.json трекера (если он тоже в кэше)
    pub tracker_map: Option<TrackerMap>,
    /// карта в программе сейчас
    pub current: Option<MapLayout>,
    /// версия тайлов, с которой взята карта программы (из map.json), если известна
    pub current_version: Option<String>,
    /// найденная карта совпадает с картой программы до байта
    pub same: bool,
    pub problem: Option<Problem>,
}

/// «…/tiles/silvernia/3_2.webp?v=fd484710» → (3, 2, "fd484710").
pub fn parse_tile_url(url: &str) -> Option<(usize, usize, String)> {
    let (_, rest) = url.split_once("/tiles/silvernia/")?;
    let (file, query) = rest.split_once('?').unwrap_or((rest, ""));
    let (c, r) = maplayout::parse_tile_name(&file.to_ascii_lowercase())?;
    let version = query.split('&').find_map(|kv| kv.strip_prefix("v=")).unwrap_or("").to_string();
    Some((c, r, version))
}

/// Проверка кэша всех браузеров.
pub fn check(map_dir: &Path) -> Check {
    check_in(&browser_cache::default_roots(), map_dir)
}

/// Проверка по заданным папкам кэша (для проверок).
pub fn check_in(roots: &[CacheRoot], map_dir: &Path) -> Check {
    let mut browsers: Vec<String> = roots.iter().map(|r| r.browser.clone()).collect();
    browsers.dedup();
    let browsers = browsers.into_iter().fold(Vec::<String>::new(), |mut v, b| {
        if !v.contains(&b) {
            v.push(b);
        }
        v
    });
    let resp = browser_cache::find_in(roots, &[PAT_TILES, importer::PAT_TRACKER]);
    let tracker_map = resp
        .iter()
        .filter(|r| browser_cache::url_matches(&r.url, &[importer::PAT_TRACKER]))
        .find_map(|r| serde_json::from_slice::<serde_json::Value>(&r.body).ok().and_then(|v| importer::tracker_map(&v)));
    let (current, current_version) = (MapLayout::scan(map_dir), read_version(map_dir));
    let mut out = Check { browsers, found: None, tracker_map: tracker_map.clone(), current, current_version, same: false, problem: None };
    if roots.is_empty() {
        out.problem = Some(Problem::NoBrowsers);
        return out;
    }
    let maps = group_tiles(&resp, tracker_map.as_ref());
    // самая свежая полная; если полной нет — сообщаем про самую свежую неполную
    match maps.iter().find(|m| m.missing().is_empty()) {
        Some(m) => {
            out.same = current.is_some_and(|l| l == m.layout) && m.tiles.iter().all(|(&(c, r), b)| {
                maplayout::tile_path(map_dir, c, r).and_then(|p| std::fs::read(p).ok()).is_some_and(|old| &old == b)
            });
            out.found = Some(m.clone());
        }
        None => {
            out.problem = Some(match maps.first() {
                Some(m) => Problem::Incomplete { browser: m.browser.clone(), missing: m.missing(), layout: m.layout },
                None => Problem::NoTiles { browsers: out.browsers.clone() },
            });
        }
    }
    out
}

/// Тайлы из ответов кэша, по версиям и браузерам; свежие первыми.
fn group_tiles(resp: &[CachedResponse], tm: Option<&TrackerMap>) -> Vec<CachedMap> {
    let mut by: BTreeMap<(String, String), CachedMap> = BTreeMap::new();
    for r in resp {
        let Some((c, row, version)) = parse_tile_url(&r.url) else { continue };
        let m = by.entry((version.clone(), r.browser.clone())).or_insert_with(|| CachedMap {
            version,
            browser: r.browser.clone(),
            modified: r.modified,
            tiles: BTreeMap::new(),
            layout: MapLayout { cols: 0, rows: 0, tile: maplayout::TILE },
        });
        m.modified = m.modified.max(r.modified);
        // одинаковый тайл из кэша и из CacheStorage: берём первый (они отсортированы от новых к старым)
        m.tiles.entry((c, row)).or_insert_with(|| r.body.clone());
    }
    let mut maps: Vec<CachedMap> = by.into_values().collect();
    for m in &mut maps {
        let (mut cols, mut rows) = m.tiles.keys().fold((0, 0), |(a, b), &(c, r)| (a.max(c + 1), b.max(r + 1)));
        let mut tile = maplayout::TILE;
        // markers.json той же версии знает настоящий размер карты (тайлы по краям могли не догрузиться)
        if let Some(t) = tm.filter(|t| t.version().unwrap_or("") == m.version && t.tile > 0) {
            tile = t.tile;
            cols = cols.max((t.width / t.tile as f64).ceil() as usize);
            rows = rows.max((t.height / t.tile as f64).ceil() as usize);
        }
        m.layout = MapLayout { cols, rows, tile };
    }
    maps.sort_by(|a, b| b.modified.cmp(&a.modified));
    maps
}

/// Подготовленная к установке карта.
#[derive(Debug, Clone)]
pub struct Prepared {
    /// временная папка с проверенными тайлами (рядом с папкой карты)
    pub staging: PathBuf,
    pub layout: MapLayout,
    pub version: String,
    /// где прежняя карта лежит в новой; None — прежней карты нет
    pub offset: Option<Offset>,
}

impl Prepared {
    /// Карта выросла влево или вверх: координаты точек нужно сдвинуть.
    pub fn needs_shift(&self) -> bool {
        self.offset.is_some_and(|o| !o.is_zero())
    }
    /// Прежняя карта нашлась в новой уверенно.
    pub fn confident(&self) -> bool {
        self.offset.is_none_or(|o| o.score >= maplayout::OFFSET_MIN_SCORE)
    }
}

/// Записать тайлы во временную папку, проверить, что каждый открывается, и найти сдвиг.
pub fn prepare(found: &CachedMap, map_dir: &Path) -> Result<Prepared, String> {
    if !found.missing().is_empty() {
        return Err(crate::tf!("в кэше не вся карта: не хватает тайлов {}", "the cache does not hold the whole map: {} tiles missing",
                              found.missing().len()));
    }
    let parent = map_dir.parent().ok_or("нет папки данных")?;
    let staging = parent.join("map.new");
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging).map_err(|e| format!("{}: {e}", staging.display()))?;
    let r = prepare_in(found, map_dir, &staging);
    if r.is_err() {
        let _ = std::fs::remove_dir_all(&staging);
    }
    r
}

fn prepare_in(found: &CachedMap, map_dir: &Path, staging: &Path) -> Result<Prepared, String> {
    let staging = staging.to_path_buf();
    for (&(c, r), body) in &found.tiles {
        let img = image::load_from_memory(body).map_err(|e| crate::tf!("тайл {c}_{r} не открывается: {e}", "tile {c}_{r} cannot be opened: {e}"))?;
        if img.width() as usize != found.layout.tile || img.height() as usize != found.layout.tile {
            return Err(crate::tf!("тайл {c}_{r}: размер {}×{}, ждали {}", "tile {c}_{r}: size {}×{}, expected {}",
                                  img.width(), img.height(), found.layout.tile));
        }
        let ext = match image::guess_format(body) {
            Ok(image::ImageFormat::Png) => "png",
            Ok(image::ImageFormat::Jpeg) => "jpg",
            _ => "webp",
        };
        let p = staging.join(format!("{c}_{r}.{ext}"));
        std::fs::write(&p, body).map_err(|e| format!("{}: {e}", p.display()))?;
    }
    maplayout::record_layout(&staging, &found.layout, None)?;
    let offset = match (maplayout::assemble_gray(map_dir), maplayout::assemble_gray(&staging)) {
        (Some((_, old)), Some((_, new))) => Some(maplayout::find_offset(&old, &new).ok_or_else(|| {
            crate::t!("новая карта меньше прежней — так не бывает, карта не перенесена",
                      "the new map is smaller than the previous one, which should not happen; the map was not moved").to_string()
        })?),
        _ => None,
    };
    Ok(Prepared { staging, layout: found.layout, version: found.version.clone(), offset })
}

/// Итог установки.
#[derive(Debug, Clone, Default)]
pub struct Applied {
    /// куда сохранена прежняя карта
    pub map_backup: Option<PathBuf>,
    /// сколько точек базы сдвинуто и где копия базы до сдвига
    pub shifted: Option<(usize, PathBuf)>,
}

/// Поставить подготовленную карту на место прежней. `base_csv` — база точек: при сдвиге её координаты
/// переносятся (с резервной копией), иначе не трогается.
pub fn apply(p: &Prepared, map_dir: &Path, base_csv: Option<&Path>) -> Result<Applied, String> {
    let mut out = Applied::default();
    if p.needs_shift() {
        let o = p.offset.unwrap_or(Offset { dx: 0, dy: 0, score: 0.0 });
        if let Some(base) = base_csv.filter(|b| b.is_file()) {
            out.shifted = Some(maplayout::shift_markers_csv(base, o.dx as f64, o.dy as f64)?);
        }
    }
    // история сдвигов переходит из прежнего map.json
    if let Ok(old) = std::fs::read_to_string(map_dir.join(maplayout::MAP_JSON)) {
        let _ = std::fs::write(p.staging.join("map.prev.json"), old);
    }
    merge_history(&p.staging);
    maplayout::record_layout(&p.staging, &p.layout, p.offset)?;
    write_version(&p.staging, &p.version)?;
    if map_dir.is_dir() {
        let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
        let backup = map_dir.with_file_name(format!("map.bak-{stamp}"));
        std::fs::rename(map_dir, &backup).map_err(|e| format!("{}: {e}", map_dir.display()))?;
        out.map_backup = Some(backup);
    }
    if let Err(e) = std::fs::rename(&p.staging, map_dir) {
        // вернуть прежнюю карту на место
        if let Some(b) = &out.map_backup {
            let _ = std::fs::rename(b, map_dir);
        }
        return Err(format!("{}: {e}", map_dir.display()));
    }
    maplayout::reload();
    Ok(out)
}

/// Перенести список сдвигов из прежнего map.json (map.prev.json) в новый.
fn merge_history(staging: &Path) {
    let prev = staging.join("map.prev.json");
    let Some(old) = std::fs::read_to_string(&prev).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()) else { return };
    let _ = std::fs::remove_file(&prev);
    let cur = staging.join(maplayout::MAP_JSON);
    let mut v: serde_json::Value = std::fs::read_to_string(&cur).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_else(|| serde_json::json!({}));
    if let Some(s) = old.get("shifts") {
        v["shifts"] = s.clone();
    }
    let _ = std::fs::write(&cur, serde_json::to_string_pretty(&v).unwrap_or_default());
}

fn read_version(dir: &Path) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(dir.join(maplayout::MAP_JSON)).ok()?).ok()?;
    v.get("tracker_version").and_then(serde_json::Value::as_str).map(str::to_string)
}

fn write_version(dir: &Path, version: &str) -> Result<(), String> {
    let p = dir.join(maplayout::MAP_JSON);
    let mut v: serde_json::Value = std::fs::read_to_string(&p).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_else(|| serde_json::json!({}));
    v["tracker_version"] = version.into();
    std::fs::write(&p, serde_json::to_string_pretty(&v).unwrap_or_default()).map_err(|e| format!("{}: {e}", p.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser_cache::testutil::write_simple;
    use crate::browser_cache::CacheKind;

    fn tile_png(seed: u32, size: u32) -> Vec<u8> {
        let img = image::GrayImage::from_fn(size, size, |x, y| image::Luma([(((x * 7 + y * 13 + seed * 31) ^ (x * y)) % 251) as u8]));
        let mut out = Vec::new();
        image::DynamicImage::ImageLuma8(img).write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).unwrap();
        out
    }

    fn url(c: usize, r: usize, v: &str) -> String {
        format!("1/0/_dk_https://silverpalacetracker.com https://silverpalacetracker.com https://silverpalacetracker.com/tiles/silvernia/{c}_{r}.webp?v={v}")
    }

    fn root(dir: &Path) -> Vec<CacheRoot> {
        vec![CacheRoot { browser: "Chrome".into(), profile: String::new(), path: dir.to_path_buf(), kind: CacheKind::Chromium }]
    }

    #[test]
    fn tile_urls() {
        assert_eq!(parse_tile_url("https://silverpalacetracker.com/tiles/silvernia/3_2.webp?v=fd484710"), Some((3, 2, "fd484710".into())));
        assert_eq!(parse_tile_url("https://silverpalacetracker.com/tiles/silvernia/0_0.webp"), Some((0, 0, String::new())));
        assert_eq!(parse_tile_url("https://silverpalacetracker.com/tiles/silvernia/overview.webp?v=1"), None);
        assert_eq!(parse_tile_url("https://silverpalacetracker.com/assets/0_0.webp"), None);
    }

    /// Новая карта (3×2 тайла по 64, версия b) выросла на столбец влево; старая — 2×2.
    #[test]
    fn whole_flow_with_growth_to_the_left() {
        let t = tempfile::tempdir().unwrap();
        let (cache, data) = (t.path().join("cache"), t.path().join("data"));
        let map = data.join("map");
        std::fs::create_dir_all(&cache).unwrap();
        std::fs::create_dir_all(&map).unwrap();
        // программа: старая карта 2×2 (тайлы 64)
        for c in 0..2 {
            for r in 0..2 {
                std::fs::write(map.join(format!("{c}_{r}.png")), tile_png((c * 10 + r) as u32, 64)).unwrap();
            }
        }
        std::fs::write(map.join("map.json"), r#"{"tile": 64}"#).unwrap();
        let base = data.join("markers_merged.csv");
        std::fs::write(&base, "id,x,y\n1,10.0,20.0\n").unwrap();

        // пустой кэш
        let ch = check_in(&root(&cache), &map);
        assert_eq!(ch.problem, Some(Problem::NoTiles { browsers: vec!["Chrome".into()] }));
        assert!(matches!(check_in(&[], &map).problem, Some(Problem::NoBrowsers)));

        // в кэше новая карта: старые тайлы сдвинуты на столбец вправо, слева новый; markers.json знает размер
        let mut n = 0;
        let mut put = |key: String, body: Vec<u8>| {
            n += 1;
            write_simple(&cache, &format!("{n:016x}_0"), &key, &body, None, 200, false);
        };
        put(url(1, 0, "b"), tile_png(0, 64));
        put(url(2, 0, "b"), tile_png(10, 64));
        put(url(1, 1, "b"), tile_png(1, 64));
        put(url(0, 0, "b"), tile_png(500, 64));
        put(url(0, 1, "b"), tile_png(501, 64));
        let tracker = r#"{"map": {"width": 192, "height": 128, "tileSize": 64, "tiles": "/tiles/silvernia/{x}_{y}.webp?v=b"}, "markers": []}"#;
        put("1/0/_dk_https://silverpalacetracker.com https://silverpalacetracker.com https://silverpalacetracker.com/api/map/silvernia/markers.json".into(),
            tracker.as_bytes().to_vec());
        // не хватает 2_1: страница не догрузилась
        let ch = check_in(&root(&cache), &map);
        match ch.problem {
            Some(Problem::Incomplete { ref missing, layout, .. }) => {
                assert_eq!(missing, &vec![(2, 1)]);
                assert_eq!((layout.cols, layout.rows), (3, 2));
            }
            ref p => panic!("{p:?}"),
        }
        put(url(2, 1, "b"), tile_png(11, 64));
        let ch = check_in(&root(&cache), &map);
        assert!(ch.problem.is_none() && !ch.same, "{:?}", ch.problem);
        let found = ch.found.unwrap();
        assert_eq!((found.version.as_str(), found.layout.cols, found.layout.rows), ("b", 3, 2));

        let p = prepare(&found, &map).unwrap();
        let o = p.offset.unwrap();
        assert_eq!((o.dx, o.dy), (64, 0), "{o:?}");
        assert!(p.needs_shift() && p.confident());
        let a = apply(&p, &map, Some(&base)).unwrap();
        assert!(a.map_backup.as_ref().unwrap().join("0_0.png").is_file(), "прежняя карта сохранена");
        assert_eq!(a.shifted.as_ref().unwrap().0, 1);
        assert_eq!(std::fs::read_to_string(&base).unwrap(), "id,x,y\n1,74.0,20.0\n");
        assert_eq!(MapLayout::scan(&map), Some(MapLayout { cols: 3, rows: 2, tile: 64 }));
        assert!(!data.join("map.new").exists());

        // повторная проверка: карта уже та же
        let ch = check_in(&root(&cache), &map);
        assert!(ch.same, "{:?}", ch.problem);
        assert_eq!(ch.current_version.as_deref(), Some("b"));
        let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(map.join("map.json")).unwrap()).unwrap();
        assert_eq!(v["shifts"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn broken_tile_is_rejected() {
        let t = tempfile::tempdir().unwrap();
        let map = t.path().join("map");
        let mut tiles = BTreeMap::new();
        tiles.insert((0, 0), b"not an image".to_vec());
        let m = CachedMap { version: "x".into(), browser: "Chrome".into(), modified: SystemTime::now(), tiles,
                            layout: MapLayout { cols: 1, rows: 1, tile: 64 } };
        assert!(prepare(&m, &map).is_err());
        assert!(!map.exists(), "прежняя карта не тронута");
    }

    /// Настоящие тайлы: в кэше та же карта, что в программе, — «уже такая же»; тайлы трекера идут в map.
    #[test]
    fn real_tiles_same_map() {
        let bundled = Path::new(env!("CARGO_MANIFEST_DIR")).join("data/bundled/map");
        let t = tempfile::tempdir().unwrap();
        let (cache, map) = (t.path().join("cache"), t.path().join("data").join("map"));
        std::fs::create_dir_all(&cache).unwrap();
        std::fs::create_dir_all(&map).unwrap();
        let mut n = 0;
        for c in 0..6 {
            for r in 0..4 {
                let body = std::fs::read(bundled.join(format!("{c}_{r}.webp"))).unwrap();
                std::fs::write(map.join(format!("{c}_{r}.webp")), &body).unwrap();
                n += 1;
                write_simple(&cache, &format!("{n:016x}_0"), &url(c, r, "fd484710"), &body, None, 200, false);
            }
        }
        let ch = check_in(&root(&cache), &map);
        assert!(ch.problem.is_none() && ch.same, "{:?}", ch.problem);
        assert_eq!(ch.found.unwrap().layout, MapLayout::default());
    }

}
