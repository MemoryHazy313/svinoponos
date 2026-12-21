//! Размер карты города — не зашит в программу, а берётся из тайлов `{col}_{row}.webp|png|jpg`.
//!
//! Карта может расти с обновлениями игры в любую сторону. Вправо и вниз — просто появляются новые
//! столбцы и строки тайлов. Влево и вверх — у сайтов карт сдвигается вся сетка: прежний тайл 0_0
//! получает другой номер, и все координаты точек смещаются. Тогда [`find_offset`] находит сдвиг
//! (прежняя карта ищется внутри новой), а [`shift_markers_csv`] переносит на него координаты базы
//! точек. Отметки «взято» хранятся по номерам точек и от сдвига не зависят.

use std::path::{Path, PathBuf};
use std::sync::RwLock;

use crate::frame::{Frame, Gray};

/// Сторона тайла по умолчанию (у всех сайтов карт сейчас 1024).
pub const TILE: usize = 1024;
/// Описание карты рядом с тайлами: сторона тайла и история сдвигов.
pub const MAP_JSON: &str = "map.json";
const EXTS: [&str; 3] = ["webp", "png", "jpg"];

/// Сетка тайлов карты.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MapLayout {
    pub cols: usize,
    pub rows: usize,
    pub tile: usize,
}

impl Default for MapLayout {
    /// Карта, с которой программа вышла: 6×4 тайла по 1024 (6144×4096).
    fn default() -> Self {
        MapLayout { cols: 6, rows: 4, tile: TILE }
    }
}

impl MapLayout {
    pub fn width(&self) -> usize {
        self.cols * self.tile
    }
    pub fn height(&self) -> usize {
        self.rows * self.tile
    }
    pub fn size_f64(&self) -> (f64, f64) {
        (self.width() as f64, self.height() as f64)
    }
    /// Точка внутри карты (с краями).
    pub fn contains(&self, x: f64, y: f64) -> bool {
        (0.0..=self.width() as f64).contains(&x) && (0.0..=self.height() as f64).contains(&y)
    }

    /// Сетка по файлам в папке: столбцов и строк столько, сколько у самого дальнего тайла.
    /// Дыры (тайла нет) допустимы — на их месте пусто. None — тайлов нет совсем.
    pub fn scan(dir: &Path) -> Option<MapLayout> {
        let (mut cols, mut rows) = (0usize, 0usize);
        for e in std::fs::read_dir(dir).ok()?.filter_map(Result::ok) {
            let name = e.file_name().to_string_lossy().to_lowercase();
            if let Some((c, r)) = parse_tile_name(&name) {
                cols = cols.max(c + 1);
                rows = rows.max(r + 1);
            }
        }
        (cols > 0).then(|| MapLayout { cols, rows, tile: read_tile_size(dir).unwrap_or(TILE) })
    }

    /// Сколько тайлов сетки есть на диске.
    pub fn count_present(&self, dir: &Path) -> usize {
        (0..self.cols).flat_map(|c| (0..self.rows).map(move |r| (c, r))).filter(|&(c, r)| tile_path(dir, c, r).is_some()).count()
    }
}

/// «3_2.webp» → (3, 2). Только такие имена считаются тайлами карты.
pub fn parse_tile_name(name: &str) -> Option<(usize, usize)> {
    let (stem, ext) = name.rsplit_once('.')?;
    if !EXTS.contains(&ext) {
        return None;
    }
    let (c, r) = stem.split_once('_')?;
    let ok = |s: &str| !s.is_empty() && s.len() <= 3 && s.bytes().all(|b| b.is_ascii_digit());
    (ok(c) && ok(r)).then(|| Some((c.parse().ok()?, r.parse().ok()?))).flatten()
}

/// Файл тайла (col, row), если он есть.
pub fn tile_path(dir: &Path, col: usize, row: usize) -> Option<PathBuf> {
    EXTS.iter().map(|e| dir.join(format!("{col}_{row}.{e}"))).find(|p| p.is_file())
}

fn read_tile_size(dir: &Path) -> Option<usize> {
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(dir.join(MAP_JSON)).ok()?).ok()?;
    v.get("tile").and_then(serde_json::Value::as_u64).map(|t| t as usize).filter(|t| (64..=8192).contains(t))
}

static CURRENT: RwLock<Option<MapLayout>> = RwLock::new(None);

/// Сетка карты, с которой работает программа: из папки тайлов (paths::map_tiles_dir), один раз за запуск
/// или после [`reload`]. Нет тайлов — карта по умолчанию.
pub fn current() -> MapLayout {
    if let Some(l) = *CURRENT.read().unwrap_or_else(|e| e.into_inner()) {
        return l;
    }
    reload()
}

/// Перечитать сетку (после обновления тайлов).
pub fn reload() -> MapLayout {
    // в проверках библиотеки папку данных не трогаем: карта по умолчанию
    let l = if cfg!(test) { MapLayout::default() } else { MapLayout::scan(&crate::paths::map_tiles_dir()).unwrap_or_default() };
    *CURRENT.write().unwrap_or_else(|e| e.into_inner()) = Some(l);
    l
}

/// Задать сетку явно (эталон собран из другой папки, тесты).
pub fn set_current(l: MapLayout) {
    *CURRENT.write().unwrap_or_else(|e| e.into_inner()) = Some(l);
}

/// Собрать карту из тайлов в одно изображение с уменьшением в `div` раз; пустые места — `bg`.
/// Возвращает (сетку, ширину, высоту, пиксели RGB построчно) или None, если тайлов нет.
pub fn assemble_rgb(dir: &Path, div: usize, bg: [u8; 3]) -> Option<(MapLayout, usize, usize, Vec<[u8; 3]>)> {
    let l = MapLayout::scan(dir)?;
    let t = (l.tile / div).max(1);
    let (w, h) = (l.cols * t, l.rows * t);
    let mut px = vec![bg; w * h];
    let mut found = 0;
    for col in 0..l.cols {
        for row in 0..l.rows {
            let Some(p) = tile_path(dir, col, row) else { continue };
            let Ok(f) = Frame::load(&p) else { continue };
            let f = if (f.w, f.h) == (t, t) { f } else { f.resize(t, t) };
            for y in 0..t {
                for x in 0..t {
                    px[(row * t + y) * w + col * t + x] = f.px(x, y);
                }
            }
            found += 1;
        }
    }
    (found > 0).then_some((l, w, h, px))
}

/// Карта в оттенках серого в полном размере (для привязки по мини-карте и для поиска сдвига).
pub fn assemble_gray(dir: &Path) -> Option<(MapLayout, Gray)> {
    let l = MapLayout::scan(dir)?;
    let mut full = Gray::new(l.width(), l.height());
    let mut found = 0;
    for col in 0..l.cols {
        for row in 0..l.rows {
            let Some(p) = tile_path(dir, col, row) else { continue };
            let Ok(mut f) = Frame::load(&p) else { continue };
            if (f.w, f.h) != (l.tile, l.tile) {
                f = f.resize(l.tile, l.tile);
            }
            let g = Gray::from_frame(&f);
            for y in 0..l.tile {
                let d = (row * l.tile + y) * l.width() + col * l.tile;
                full.data[d..d + l.tile].copy_from_slice(&g.data[y * l.tile..(y + 1) * l.tile]);
            }
            found += 1;
        }
    }
    (found > 0).then_some((l, full))
}

/// Сдвиг прежней карты внутри новой.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Offset {
    /// где в новой карте оказался прежний левый верхний угол (в пикселях карты; ≥ 0, если карта
    /// выросла влево или вверх)
    pub dx: i64,
    pub dy: i64,
    /// совпадение 0…1 (нормированная корреляция)
    pub score: f32,
}

impl Offset {
    pub fn is_zero(&self) -> bool {
        self.dx == 0 && self.dy == 0
    }
}

/// Хорошее совпадение: ниже — карты разные или сильно перерисованы, и сдвигать точки нельзя.
pub const OFFSET_MIN_SCORE: f32 = 0.6;

/// Найти, где прежняя карта `old` лежит внутри новой `new` (обе в полном размере).
/// Сначала перебор всех сдвигов на сильно уменьшенных копиях, потом уточнение до пикселя.
/// Карта может вырасти в любую сторону; уменьшиться — нет (тогда None).
pub fn find_offset(old: &Gray, new: &Gray) -> Option<Offset> {
    if new.w < old.w || new.h < old.h {
        return None;
    }
    // уровень, на котором перебор недорог: меньшая карта — не больше ~200 точек по ширине
    let mut k = 1;
    while old.w / (k * 2) >= 96 && old.h / (k * 2) >= 64 && k < 64 {
        k *= 2;
    }
    let (o, n) = (old.downscale(k), new.downscale(k));
    let mut best: Option<(f32, i64, i64)> = None;
    for y in 0..=(n.h - o.h) {
        for x in 0..=(n.w - o.w) {
            let s = ncc_window(&o, &n, x, y, 1);
            if best.is_none_or(|b| s > b.0) {
                best = Some((s, x as i64, y as i64));
            }
        }
    }
    let (_, mut bx, mut by) = best?;
    bx *= k as i64;
    by *= k as i64;
    // уточнение: на каждом более крупном уровне — окрестность ±2 шага
    let mut level = k;
    while level >= 1 {
        let (o, n) = if level == 1 { (old.clone(), new.clone()) } else { (old.downscale(level), new.downscale(level)) };
        // на крупных уровнях считаем по прореженной сетке, иначе дорого
        let stride = (o.w / 256).max(1);
        let (cx, cy) = (bx / level as i64, by / level as i64);
        let mut lb: Option<(f32, i64, i64)> = None;
        for dy in -2..=2i64 {
            for dx in -2..=2i64 {
                let (x, y) = (cx + dx, cy + dy);
                if x < 0 || y < 0 || x as usize + o.w > n.w || y as usize + o.h > n.h {
                    continue;
                }
                let s = ncc_window(&o, &n, x as usize, y as usize, stride);
                if lb.is_none_or(|b| s > b.0) {
                    lb = Some((s, x, y));
                }
            }
        }
        let (s, x, y) = lb?;
        bx = x * level as i64;
        by = y * level as i64;
        if level == 1 {
            return Some(Offset { dx: bx, dy: by, score: s });
        }
        level /= 2;
    }
    None
}

/// Нормированная корреляция `o` с окном `n` в (x, y), по каждой `stride`-й точке.
fn ncc_window(o: &Gray, n: &Gray, x: usize, y: usize, stride: usize) -> f32 {
    let (mut sa, mut sb, mut saa, mut sbb, mut sab, mut cnt) = (0f64, 0f64, 0f64, 0f64, 0f64, 0f64);
    for j in (0..o.h).step_by(stride) {
        let ro = &o.data[j * o.w..(j + 1) * o.w];
        let rn = &n.data[(y + j) * n.w + x..(y + j) * n.w + x + o.w];
        for i in (0..o.w).step_by(stride) {
            let (a, b) = (ro[i] as f64, rn[i] as f64);
            sa += a;
            sb += b;
            saa += a * a;
            sbb += b * b;
            sab += a * b;
            cnt += 1.0;
        }
    }
    let va = saa - sa * sa / cnt;
    let vb = sbb - sb * sb / cnt;
    if va <= 1e-6 || vb <= 1e-6 {
        return 0.0;
    }
    ((sab - sa * sb / cnt) / (va * vb).sqrt()) as f32
}

/// Сдвинуть координаты всех точек базы (колонки x и y) на (dx, dy): карта выросла влево или вверх.
/// Прежний файл сохраняется рядом с пометкой времени. Возвращает число сдвинутых точек и путь копии.
pub fn shift_markers_csv(path: &Path, dx: f64, dy: f64) -> Result<(usize, PathBuf), String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let bom = text.starts_with('\u{feff}');
    let mut rd = csv::ReaderBuilder::new().flexible(true).from_reader(text.trim_start_matches('\u{feff}').as_bytes());
    let headers = rd.headers().map_err(|e| e.to_string())?.clone();
    let col = |n: &str| headers.iter().position(|h| h == n).ok_or_else(|| format!("нет колонки {n}"));
    let (cx, cy) = (col("x")?, col("y")?);
    let mut out = Vec::new();
    if bom {
        out.extend_from_slice("\u{feff}".as_bytes());
    }
    let mut n = 0;
    {
        let mut wr = csv::WriterBuilder::new().flexible(true).terminator(csv::Terminator::Any(b'\n')).from_writer(&mut out);
        wr.write_record(&headers).map_err(|e| e.to_string())?;
        for rec in rd.records() {
            let rec = rec.map_err(|e| e.to_string())?;
            let mut row: Vec<String> = rec.iter().map(str::to_string).collect();
            for (i, d) in [(cx, dx), (cy, dy)] {
                if let Some(v) = row.get(i).and_then(|s| s.trim().parse::<f64>().ok()) {
                    row[i] = fmt_coord(v + d);
                }
            }
            n += 1;
            wr.write_record(&row).map_err(|e| e.to_string())?;
        }
        wr.flush().map_err(|e| e.to_string())?;
    }
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "markers".into());
    let backup = path.with_file_name(format!("{stem}.before-shift-{stamp}.csv"));
    std::fs::copy(path, &backup).map_err(|e| format!("{}: {e}", backup.display()))?;
    std::fs::write(path, out).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok((n, backup))
}

/// Координата как в базе: без лишних нулей, не больше одного знака после запятой.
fn fmt_coord(v: f64) -> String {
    let r = (v * 10.0).round() / 10.0;
    if r.fract() == 0.0 { format!("{r:.1}") } else { format!("{r}") }
}

/// Записать в map.json сторону тайла и сдвиг (история — чтобы было видно, что и когда сдвигалось).
pub fn record_layout(dir: &Path, l: &MapLayout, shift: Option<Offset>) -> Result<(), String> {
    let p = dir.join(MAP_JSON);
    let mut v: serde_json::Value = std::fs::read_to_string(&p).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_else(|| serde_json::json!({}));
    v["tile"] = l.tile.into();
    v["cols"] = l.cols.into();
    v["rows"] = l.rows.into();
    if let Some(s) = shift.filter(|s| !s.is_zero()) {
        let entry = serde_json::json!({"dx": s.dx, "dy": s.dy, "score": s.score, "at": chrono::Local::now().to_rfc3339()});
        match v.get_mut("shifts").and_then(serde_json::Value::as_array_mut) {
            Some(a) => a.push(entry),
            None => v["shifts"] = serde_json::json!([entry]),
        }
    }
    std::fs::write(&p, serde_json::to_string_pretty(&v).unwrap_or_default()).map_err(|e| format!("{}: {e}", p.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put_tile(dir: &Path, c: usize, r: usize, size: usize, seed: u32) {
        let mut f = Frame::new(size, size);
        for y in 0..size {
            for x in 0..size {
                let v = (((x as u32 * 7 + y as u32 * 13 + seed * 31) ^ (x as u32 * y as u32)) % 251) as u8;
                f.data[(y * size + x) * 3..(y * size + x) * 3 + 3].copy_from_slice(&[v, v, v]);
            }
        }
        let img = image::RgbImage::from_raw(size as u32, size as u32, f.data).unwrap();
        img.save(dir.join(format!("{c}_{r}.png"))).unwrap();
    }

    #[test]
    fn tile_names() {
        assert_eq!(parse_tile_name("0_0.webp"), Some((0, 0)));
        assert_eq!(parse_tile_name("12_3.png"), Some((12, 3)));
        for bad in ["0_0.txt", "a_0.webp", "0-0.webp", "0_0_1.webp", "_0.webp", "map.json", "1234_0.webp"] {
            assert_eq!(parse_tile_name(bad), None, "{bad}");
        }
    }

    #[test]
    fn layout_follows_tiles() {
        let t = tempfile::tempdir().unwrap();
        assert_eq!(MapLayout::scan(t.path()), None);
        put_tile(t.path(), 0, 0, 16, 1);
        put_tile(t.path(), 6, 1, 16, 2); // карта выросла вправо на столбец, с дырами
        std::fs::write(t.path().join("map.json"), r#"{"tile": 512}"#).unwrap();
        let l = MapLayout::scan(t.path()).unwrap();
        assert_eq!((l.cols, l.rows, l.tile), (7, 2, 512));
        assert_eq!((l.width(), l.height()), (3584, 1024));
        assert_eq!(l.count_present(t.path()), 2);
        assert!(l.contains(3584.0, 0.0) && !l.contains(3585.0, 0.0) && !l.contains(-1.0, 5.0));
    }

    #[test]
    fn bundled_map_is_default() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("data/bundled/map");
        let l = MapLayout::scan(&dir).unwrap();
        assert_eq!(l, MapLayout::default());
        assert_eq!(l.count_present(&dir), 24);
    }

    /// Прежняя карта 3×2 тайла; новая выросла на тайл влево и вверх (и ещё вправо).
    #[test]
    fn offset_when_map_grows_left_and_up() {
        let (old_d, new_d) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let s = 64;
        for c in 0..3 {
            for r in 0..2 {
                put_tile(old_d.path(), c, r, s, (c * 10 + r) as u32);
                put_tile(new_d.path(), c + 1, r + 1, s, (c * 10 + r) as u32);
            }
        }
        for c in 0..5 {
            put_tile(new_d.path(), c, 0, s, 900 + c as u32);
        }
        for r in 1..3 {
            put_tile(new_d.path(), 0, r, s, 950 + r as u32);
            put_tile(new_d.path(), 4, r, s, 970 + r as u32);
        }
        std::fs::write(old_d.path().join("map.json"), r#"{"tile": 64}"#).unwrap();
        std::fs::write(new_d.path().join("map.json"), r#"{"tile": 64}"#).unwrap();
        let (_, old) = assemble_gray(old_d.path()).unwrap();
        let (nl, new) = assemble_gray(new_d.path()).unwrap();
        assert_eq!((nl.cols, nl.rows), (5, 3));
        let o = find_offset(&old, &new).unwrap();
        assert_eq!((o.dx, o.dy), (64, 64), "{o:?}");
        assert!(o.score > 0.99, "{o:?}");
        // та же карта — сдвига нет
        let z = find_offset(&old, &old).unwrap();
        assert!(z.is_zero() && z.score > 0.99);
        // карта не может уменьшиться
        assert!(find_offset(&new, &old).is_none());
    }

    /// Настоящая карта: город вырос на тайл влево; новое место заполнено другой частью карты.
    #[test]
    fn offset_on_real_map() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("data/bundled/map");
        let (l, old) = assemble_gray(&dir).unwrap();
        let (w, h) = (l.width() + 1024, l.height() + 1024);
        let mut new = Gray::new(w, h);
        for y in 0..h {
            for x in 0..w {
                // вокруг — та же карта, но перевёрнутая: похожие улицы, другое место
                new.data[y * w + x] = old.data[(h - 1 - y).min(old.h - 1) * old.w + x % old.w];
            }
        }
        for y in 0..old.h {
            new.data[(y + 1024) * w + 1024..(y + 1024) * w + 1024 + old.w].copy_from_slice(&old.data[y * old.w..(y + 1) * old.w]);
        }
        let t0 = std::time::Instant::now();
        let o = find_offset(&old, &new).unwrap();
        assert_eq!((o.dx, o.dy), (1024, 1024), "{o:?}");
        assert!(o.score > 0.99 && t0.elapsed().as_secs() < 20, "{o:?} {:?}", t0.elapsed());
    }

    #[test]
    fn shift_csv_moves_only_coordinates() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("markers_merged.csv");
        std::fs::write(&p, "\u{feff}id,x,y,name\n1,10.5,20,Сундук\n2,6143.9,4095,\"a, b\"\n").unwrap();
        let (n, backup) = shift_markers_csv(&p, 1024.0, 2048.0).unwrap();
        assert_eq!(n, 2);
        assert!(backup.is_file());
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "\u{feff}id,x,y,name\n1,1034.5,2068.0,Сундук\n2,7167.9,6143.0,\"a, b\"\n");
    }

    #[test]
    fn layout_record_keeps_history() {
        let t = tempfile::tempdir().unwrap();
        let l = MapLayout { cols: 7, rows: 5, tile: 1024 };
        record_layout(t.path(), &l, Some(Offset { dx: 1024, dy: 0, score: 0.9 })).unwrap();
        record_layout(t.path(), &l, Some(Offset { dx: 0, dy: 0, score: 1.0 })).unwrap();
        record_layout(t.path(), &l, Some(Offset { dx: 0, dy: 1024, score: 0.8 })).unwrap();
        let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(t.path().join(MAP_JSON)).unwrap()).unwrap();
        assert_eq!(v["cols"], 7);
        assert_eq!(v["shifts"].as_array().unwrap().len(), 2);
        assert_eq!(MapLayout::scan(t.path()), None, "map.json — не тайл");
    }
}
