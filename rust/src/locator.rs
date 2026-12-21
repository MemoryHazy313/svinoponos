//! Позиция игрока и курс камеры по мини-карте — без OpenCV.
//!
//! В Python-версии это SIFT + RANSAC. Здесь проще и быстрее, потому что два из четырёх неизвестных уже есть:
//!   * масштаб мини-карты постоянный (≈1,369 ед. карты на пиксель при 1080p);
//!   * курс камеры с точностью до 90° даёт кольцо компаса (compass.rs).
//! Остаётся найти сдвиг: круг мини-карты поворачивается в ориентацию карты и ищется на эталонной карте
//! нормированной корреляцией (как cv2.TM_CCOEFF_NORMED с маской) — грубо на сильно уменьшенной карте,
//! затем точнее вокруг лучших мест. Из четырёх вариантов курса берётся тот, что совпал лучше всего.
//! После первой привязки поиск идёт только вокруг прошлой позиции.

use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use crate::compass;
use crate::frame::{Frame, Gray};
use crate::navigation::PlayerPose;

pub const MAP_W: usize = 6144;
pub const MAP_H: usize = 4096;
pub const TILE: usize = 1024;
pub const MAP_PER_PX: f32 = 1.369;
/// радиус локального поиска вокруг прошлой позиции, ед. карты
pub const LOCAL_RADIUS: f32 = 450.0;
/// ниже этой корреляции совпадение не принимается
pub const MIN_SCORE: f32 = 0.40;
/// наименьший разброс яркости участка карты (и мини-карты), при котором сравнение имеет смысл
const MIN_STD: f64 = 4.0;
/// совпадение, после которого другие варианты курса при локальном поиске не проверяются
const GOOD_SCORE: f32 = 0.6;
/// сколько лучших мест грубого поиска по всей карте уточняется (на каждый вариант курса)
const GLOBAL_KEEP: usize = 6;
/// Поиск по всей карте принимается, только если место однозначное: совпадение не ниже GLOBAL_MIN
/// и на GLOBAL_MARGIN лучше любого другого места. По двум записям в игре: верные находки — запас ≥0.16,
/// ложные (здания со своей схемой, перекрытая мини-карта, экран загрузки) — запас ≤0.04.
const GLOBAL_MIN: f32 = 0.5;
const GLOBAL_MARGIN: f32 = 0.10;
/// Рядом с прошлой позицией хватает меньшего запаса (верные находки в записях — от 0.26).
const LOCAL_MARGIN: f32 = 0.15;

/// Лучшее совпадение в другом месте (дальше SECOND_DIST от лучшего).
fn runner_up(all: &[(f32, f32, f32)], b: (f32, f32, f32, f32)) -> f32 {
    all.iter().filter(|c| ((c.1 - b.1).powi(2) + (c.2 - b.2).powi(2)).sqrt() > SECOND_DIST)
        .map(|c| c.0).fold(0.0, f32::max)
}
/// кандидаты ближе этого считаются тем же местом
const SECOND_DIST: f32 = 150.0;
const LEVELS: [usize; 5] = [2, 4, 8, 16, 32];
/// Поиск меньше этого числа позиций идёт в текущем потоке, больше — частями в пуле (pool.rs).
const POOL_MIN_POSITIONS: usize = 2000;

/// Круг мини-карты внутри захваченной области, в пикселях эталона 1920×1080.
#[derive(Debug, Clone, Copy)]
pub struct Geometry {
    pub cx: f32,
    pub cy: f32,
    /// рабочий радиус (без кольца с буквами)
    pub radius: f32,
    /// стрелка игрока в центре
    pub center_mask: f32,
}

impl Default for Geometry {
    fn default() -> Self {
        Geometry { cx: 190.0, cy: 142.0, radius: 74.0, center_mask: 16.0 }
    }
}

#[derive(Debug, Clone)]
pub struct LocateResult {
    pub pose: Option<PlayerPose>,
    pub status: String,
    pub score: f32,
    /// лучшее совпадение в другом месте (дальше SECOND_DIST) — для проверки однозначности
    pub second: f32,
    /// позиция найдена поиском по всей карте, а не рядом с прошлой
    pub global: bool,
    pub ms: f64,
    /// значки кольца видны (мини-карта на экране)
    pub ring_visible: bool,
}

/// Эталонная карта в нескольких уменьшениях.
pub struct Reference {
    levels: Vec<(usize, Gray)>,
}

impl Reference {
    /// Собирает эталон из тайлов {col}_{row}.webp|png|jpg (6×4 тайлов по 1024).
    pub fn load(tiles: &Path) -> Result<Reference, String> {
        let mut full = Gray::new(MAP_W, MAP_H);
        let mut found = 0;
        for col in 0..MAP_W / TILE {
            for row in 0..MAP_H / TILE {
                let Some(p) = ["webp", "png", "jpg"].iter().map(|e| tiles.join(format!("{col}_{row}.{e}"))).find(|p| p.is_file()) else {
                    continue;
                };
                let mut f = Frame::load(&p)?;
                if (f.w, f.h) != (TILE, TILE) {
                    f = f.resize(TILE, TILE);
                }
                let g = Gray::from_frame(&f);
                for y in 0..TILE {
                    let d = (row * TILE + y) * MAP_W + col * TILE;
                    full.data[d..d + TILE].copy_from_slice(&g.data[y * TILE..(y + 1) * TILE]);
                }
                found += 1;
            }
        }
        if found == 0 {
            return Err(crate::tf!("нет тайлов эталонной карты в {}", "no reference map tiles in {}", tiles.display()));
        }
        let mut levels = Vec::new();
        let mut prev = full.downscale(2);
        levels.push((2, prev.clone()));
        for &l in &LEVELS[1..] {
            prev = prev.downscale(2);
            levels.push((l, prev.clone()));
        }
        Ok(Reference { levels })
    }

    pub(crate) fn level(&self, l: usize) -> &Gray {
        &self.levels.iter().find(|(k, _)| *k == l).unwrap().1
    }
}

/// Шаблон: круг мини-карты, повёрнутый в ориентацию карты, в масштабе уровня L.
struct Template {
    r: usize,
    /// (dx, dy, значение минус среднее)
    pts: Vec<(i32, i32, f32)>,
    tnorm: f32,
    /// те же точки отрезками строк для карты шириной `width`: (сдвиг от центра в массиве карты,
    /// начало в `vals`, длина). Порядок точек тот же, что в `pts`, поэтому суммы в `ncc` бит-в-бит
    /// такие же, как при обходе по точкам.
    runs: Vec<(isize, usize, usize)>,
    vals: Vec<f32>,
    width: usize,
}

impl Template {
    fn new(r: usize, pts: Vec<(i32, i32, f32)>, tnorm: f32, width: usize) -> Template {
        let mut runs: Vec<(isize, usize, usize)> = Vec::new();
        let mut vals = Vec::with_capacity(pts.len());
        let mut last: Option<(i32, i32)> = None;
        for &(dx, dy, v) in &pts {
            if last == Some((dx - 1, dy)) {
                runs.last_mut().unwrap().2 += 1;
            } else {
                runs.push((dy as isize * width as isize + dx as isize, vals.len(), 1));
            }
            vals.push(v);
            last = Some((dx, dy));
        }
        Template { r, pts, tnorm, runs, vals, width }
    }
}

/// Шаблоны одного вызова `locate`: один и тот же (курс, уровень) нужен и поиску, и уточнению каждого
/// кандидата — строим один раз.
struct Templates<'a> {
    gray: &'a Gray,
    cx: f32,
    cy: f32,
    s: f32,
    items: Vec<((u32, usize), Option<Arc<Template>>)>,
}

impl Templates<'_> {
    fn get(&mut self, heading: f32, l: usize, g: &Geometry, width: usize) -> Option<Arc<Template>> {
        let key = (heading.to_bits(), l);
        if let Some((_, t)) = self.items.iter().find(|(k, _)| *k == key) {
            return t.clone();
        }
        let t = template(self.gray, self.cx, self.cy, self.s, heading, l, g, width).map(Arc::new);
        self.items.push((key, t.clone()));
        t
    }
}

fn template(gray: &Gray, cx: f32, cy: f32, s: f32, heading: f32, l: usize, g: &Geometry, width: usize) -> Option<Template> {
    let r_map = (g.radius - 2.0) * MAP_PER_PX;
    let r = (r_map / l as f32) as usize;
    let (sn, cs) = heading.to_radians().sin_cos();
    let mut raw = Vec::new();
    for v in 0..=2 * r {
        for u in 0..=2 * r {
            let (dx, dy) = ((u as f32 - r as f32) * l as f32, (v as f32 - r as f32) * l as f32);
            // вектор карты → пиксели мини-карты: поворот на −курс и деление на масштаб
            let mx = (cs * dx + sn * dy) / MAP_PER_PX;
            let my = (-sn * dx + cs * dy) / MAP_PER_PX;
            let rr = mx.hypot(my);
            if rr > g.radius - 2.0 || rr < g.center_mask + 2.0 {
                continue;
            }
            if let Some(val) = gray.sample(cx + mx * s, cy + my * s) {
                raw.push((u as i32 - r as i32, v as i32 - r as i32, val));
            }
        }
    }
    if raw.len() < 30 {
        return None;
    }
    let mean = raw.iter().map(|p| p.2).sum::<f32>() / raw.len() as f32;
    let pts: Vec<(i32, i32, f32)> = raw.into_iter().map(|(x, y, v)| (x, y, v - mean)).collect();
    let tnorm = pts.iter().map(|p| p.2 * p.2).sum::<f32>();
    (tnorm as f64 > pts.len() as f64 * MIN_STD * MIN_STD).then(|| Template::new(r, pts, tnorm, width))
}

/// Корреляция шаблона с картой, центр шаблона в пикселе (x, y) уровня.
/// Обход по отрезкам строк (`Template::runs`): те же точки в том же порядке, что и раньше по одной,
/// поэтому результат бит-в-бит прежний (проверяет тест `ncc_runs_match_pointwise`), но без пересчёта
/// индекса на каждую точку.
#[inline]
fn ncc(img: &Gray, t: &Template, x: i32, y: i32) -> f32 {
    debug_assert_eq!(img.w, t.width);
    // суммы в f64: в f32 на однотонных местах (вода, край карты) дисперсия теряется в округлении,
    // и корреляция выходит больше единицы
    let (mut s1, mut s2, mut st) = (0.0f64, 0.0f64, 0.0f64);
    let base = y as isize * img.w as isize + x as isize;
    for &(off, start, len) in &t.runs {
        let i = (base + off) as usize;
        for (&v, &tv) in img.data[i..i + len].iter().zip(&t.vals[start..start + len]) {
            let v = v as f64;
            s1 += v;
            s2 += v * v;
            st += tv as f64 * v;
        }
    }
    let n = t.pts.len() as f64;
    let var = s2 - s1 * s1 / n;
    // однотонное место (разброс яркости меньше ~4 уровней) ничего не говорит о положении
    if var <= n * MIN_STD * MIN_STD { -1.0 } else { (st / (var * t.tnorm as f64).sqrt()).clamp(-1.0, 1.0) as f32 }
}

/// Лучшие места в прямоугольнике центров [x0, x1] × [y0, y1] (с подавлением соседей).
fn search(img: &Gray, t: &Template, x0: i32, y0: i32, x1: i32, y1: i32, keep: usize) -> Vec<(f32, i32, i32)> {
    let r = t.r as i32;
    let (x0, y0) = (x0.max(r), y0.max(r));
    let (x1, y1) = (x1.min(img.w as i32 - 1 - r), y1.min(img.h as i32 - 1 - r));
    if x0 > x1 || y0 > y1 {
        return vec![];
    }
    let rows: Vec<i32> = (y0..=y1).collect();
    let scan = |part: &[i32]| {
        let mut v = Vec::with_capacity(part.len() * (x1 - x0 + 1) as usize);
        for &y in part {
            for x in x0..=x1 {
                v.push((ncc(img, t, x, y), x, y));
            }
        }
        v
    };
    // мелкий поиск (уточнение 7×7) — здесь же: запуск потоков стоил дороже самого поиска;
    // крупный — частями в постоянном пуле. Порядок строк тот же, поэтому и результат тот же.
    let positions = rows.len() * (x1 - x0 + 1) as usize;
    let mut all: Vec<(f32, i32, i32)> = if positions < POOL_MIN_POSITIONS {
        scan(&rows)
    } else {
        let chunk = rows.len().div_ceil(crate::pool::parts()).max(1);
        let parts: Vec<&[i32]> = rows.chunks(chunk).collect();
        crate::pool::run(parts.len(), &|i| scan(parts[i])).into_iter().flatten().collect()
    };
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut out: Vec<(f32, i32, i32)> = Vec::new();
    let sep = (r / 2).max(2);
    for c in all {
        if out.iter().all(|o| (o.1 - c.1).abs() > sep || (o.2 - c.2).abs() > sep) {
            out.push(c);
            if out.len() >= keep {
                break;
            }
        }
    }
    out
}

/// Поправка до долей пикселя по параболе через три точки.
fn subpixel(img: &Gray, t: &Template, x: i32, y: i32) -> (f32, f32) {
    let r = t.r as i32;
    let ok = |xx: i32, yy: i32| xx >= r && yy >= r && xx < img.w as i32 - r && yy < img.h as i32 - r;
    let fit = |a: f32, b: f32, c: f32| {
        let d = a - 2.0 * b + c;
        if d.abs() < 1e-6 { 0.0 } else { (0.5 * (a - c) / d).clamp(-0.5, 0.5) }
    };
    let c = ncc(img, t, x, y);
    let fx = if ok(x - 1, y) && ok(x + 1, y) { fit(ncc(img, t, x - 1, y), c, ncc(img, t, x + 1, y)) } else { 0.0 };
    let fy = if ok(x, y - 1) && ok(x, y + 1) { fit(ncc(img, t, x, y - 1), c, ncc(img, t, x, y + 1)) } else { 0.0 };
    (x as f32 + fx, y as f32 + fy)
}

pub struct Locator {
    pub reference: Reference,
    pub geometry: Geometry,
    last: Option<PlayerPose>,
    misses: u32,
}

impl Locator {
    pub fn new(reference: Reference, geometry: Geometry) -> Locator {
        Locator { reference, geometry, last: None, misses: 0 }
    }

    pub fn reset(&mut self) {
        self.last = None;
        self.misses = 0;
    }

    /// Уточнение кандидата (центр в пикселях уровня `from`) на уровнях мельче, до L=2.
    fn refine(&self, tpl: &mut Templates, heading: f32, from: usize, x: i32, y: i32) -> Option<(f32, f32, f32)> {
        let (mut x, mut y, mut l) = (x, y, from);
        let mut score = -1.0;
        while l > 2 {
            let nl = l / 2;
            let t = tpl.get(heading, nl, &self.geometry, self.reference.level(nl).w)?;
            let (nx, ny) = (((x as f32 + 0.5) * 2.0 - 0.5).round() as i32, ((y as f32 + 0.5) * 2.0 - 0.5).round() as i32);
            let best = search(self.reference.level(nl), &t, nx - 3, ny - 3, nx + 3, ny + 3, 1);
            let b = best.first()?;
            (score, x, y, l) = (b.0, b.1, b.2, nl);
        }
        let t = tpl.get(heading, 2, &self.geometry, self.reference.level(2).w)?;
        let (fx, fy) = subpixel(self.reference.level(2), &t, x, y);
        Some((score, (fx + 0.5) * 2.0, (fy + 0.5) * 2.0))
    }

    /// minimap — захват области мини-карты; cx, cy — центр круга в ней (пиксели эталона 1080p);
    /// s = min(W/1920, H/1080) окна игры; hint — известная позиция (например, «Я здесь»).
    pub fn locate(&mut self, minimap: &Frame, cx: f32, cy: f32, s: f32, hint: Option<&PlayerPose>) -> LocateResult {
        let gray = Gray::from_frame(minimap);
        let phase = compass::phase(&gray, cx * s, cy * s, s);
        self.locate_prepared(&gray, phase, cx, cy, s, hint)
    }

    /// То же, что `locate`, но яркость кадра и фаза компаса уже посчитаны (поток позиции считает их
    /// каждый кадр сам: `Gray::from_frame(minimap)` и `compass::phase(&gray, cx·s, cy·s, s)`).
    pub fn locate_prepared(&mut self, gray: &Gray, phase: (f32, f32), cx: f32, cy: f32, s: f32, hint: Option<&PlayerPose>)
                           -> LocateResult {
        let t0 = Instant::now();
        let (cxs, cys) = (cx * s, cy * s);
        let (ang, ring) = phase;
        let mut tpl = Templates { gray, cx: cxs, cy: cys, s, items: Vec::new() };
        let mut diag = (0.0f32, false);
        let done = |me: &mut Locator, pose: Option<PlayerPose>, status: String, score: f32, vis: bool, diag: (f32, bool)| {
            if pose.is_some() {
                me.misses = 0;
                me.last = pose.clone();
            } else {
                me.misses += 1;
            }
            LocateResult { pose, status, score, second: diag.0, global: diag.1, ms: t0.elapsed().as_secs_f64() * 1000.0, ring_visible: vis }
        };
        if ring < compass::RING_VISIBLE {
            return done(self, None, crate::t!("Мини-карты не видно", "Minimap not visible").into(), ring, false, diag);
        }
        let cands = compass::candidates(ang);
        let prev = hint.cloned().or_else(|| self.last.clone()).filter(|_| self.misses < 4);

        let mut best: Option<(f32, f32, f32, f32)> = None; // score, x, y, heading
        let mut all: Vec<(f32, f32, f32)> = Vec::new(); // все уточнённые кандидаты: score, x, y
        fn consider(best: &mut Option<(f32, f32, f32, f32)>, all: &mut Vec<(f32, f32, f32)>, r: Option<(f32, f32, f32)>, h: f32) {
            if let Some((sc, x, y)) = r {
                all.push((sc, x, y));
                if best.is_none_or(|b| sc > b.0) {
                    *best = Some((sc, x, y, h));
                }
            }
        }
        if let Some(p) = &prev {
            // рядом с прошлой позицией; курс — ближайший к прошлому, если он известен
            let hs: Vec<f32> = match p.heading {
                Some(h) => {
                    // сначала ближайший к прошлому курсу; остальные три — если камеру резко развернули
                    let first = compass::nearest(&cands, h as f32);
                    std::iter::once(first).chain(cands.iter().copied().filter(|c| *c != first)).collect()
                }
                None => cands.to_vec(),
            };
            let l = 8;
            for h in hs {
                let Some(t) = tpl.get(h, l, &self.geometry, self.reference.level(l).w) else { continue };
                let (px, py) = ((p.x / l as f64) as i32, (p.y / l as f64) as i32);
                let rad = (LOCAL_RADIUS / l as f32) as i32;
                for c in search(self.reference.level(l), &t, px - rad, py - rad, px + rad, py + rad, 2) {
                    consider(&mut best, &mut all, self.refine(&mut tpl, h, l, c.1, c.2), h);
                }
                if best.is_some_and(|b| b.0 >= GOOD_SCORE) {
                    break; // уверенно нашли с этим курсом — остальные варианты не нужны
                }
            }
        }
        let local_found = best.is_some_and(|b| b.0 >= MIN_SCORE && b.0 - runner_up(&all, b) >= LOCAL_MARGIN);
        if !local_found {
            diag.1 = true;
            let tg = Instant::now();
            // по всей карте: грубо на 1/16, лучшие места уточняются
            let l = 16;
            for h in cands {
                let img = self.reference.level(l);
                let Some(t) = tpl.get(h, l, &self.geometry, img.w) else { continue };
                for c in search(img, &t, 0, 0, img.w as i32, img.h as i32, GLOBAL_KEEP) {
                    consider(&mut best, &mut all, self.refine(&mut tpl, h, l, c.1, c.2), h);
                }
            }
            crate::perf::STATS.add("привязка·глобальная", tg.elapsed().as_secs_f64() * 1000.0);
        }
        if let Some(b) = best {
            diag.0 = runner_up(&all, b);
        }
        let unambiguous = if diag.1 {
            best.is_some_and(|b| b.0 >= GLOBAL_MIN && b.0 - diag.0 >= GLOBAL_MARGIN)
        } else {
            true // local_found уже проверил запас
        };
        match best {
            Some((sc, x, y, h)) if sc >= MIN_SCORE && unambiguous && (0.0..=MAP_W as f32).contains(&x) && (0.0..=MAP_H as f32).contains(&y) => {
                let mut pose = PlayerPose::at(x as f64, y as f64);
                pose.heading = Some(h as f64);
                pose.source = "minimap".into();
                pose.confidence = ((sc - MIN_SCORE) / (1.0 - MIN_SCORE)).clamp(0.0, 1.0) as f64;
                done(self, Some(pose), crate::tf!("По мини-карте · совпадение {sc:.2}", "From the minimap · match {sc:.2}"), sc, true, diag)
            }
            other => {
                let sc = other.map_or(0.0, |b| b.0);
                done(self, None, crate::t!("Ищу совпадение улиц…", "Matching streets…").into(), sc, true, diag)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Прежний ncc — по одной точке, с индексом на каждую. Эталон для нового обхода по отрезкам.
    fn ncc_pointwise(img: &Gray, t: &Template, x: i32, y: i32) -> f32 {
        let (mut s1, mut s2, mut st) = (0.0f64, 0.0f64, 0.0f64);
        for &(dx, dy, tv) in &t.pts {
            let v = img.data[(y + dy) as usize * img.w + (x + dx) as usize] as f64;
            s1 += v;
            s2 += v * v;
            st += tv as f64 * v;
        }
        let n = t.pts.len() as f64;
        let var = s2 - s1 * s1 / n;
        if var <= n * MIN_STD * MIN_STD { -1.0 } else { (st / (var * t.tnorm as f64).sqrt()).clamp(-1.0, 1.0) as f32 }
    }

    /// Прежний search: тот же обход, без потоков (порядок строк тот же, что был у потоков по частям).
    fn search_pointwise(img: &Gray, t: &Template, x0: i32, y0: i32, x1: i32, y1: i32, keep: usize) -> Vec<(f32, i32, i32)> {
        let r = t.r as i32;
        let (x0, y0) = (x0.max(r), y0.max(r));
        let (x1, y1) = (x1.min(img.w as i32 - 1 - r), y1.min(img.h as i32 - 1 - r));
        let mut all = vec![];
        for y in y0..=y1 {
            for x in x0..=x1 {
                all.push((ncc_pointwise(img, t, x, y), x, y));
            }
        }
        all.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut out: Vec<(f32, i32, i32)> = Vec::new();
        let sep = (r / 2).max(2);
        for c in all {
            if out.iter().all(|o| (o.1 - c.1).abs() > sep || (o.2 - c.2).abs() > sep) {
                out.push(c);
                if out.len() >= keep {
                    break;
                }
            }
        }
        out
    }

    fn fixture() -> Option<(Reference, Gray, f32, f32)> {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let shot = root.parent()?.join("docs/test_screenshot.png");
        if !shot.is_file() {
            return None;
        }
        let shot = Frame::load(&shot).ok()?;
        // область мини-карты по умолчанию (cx 190, cy 142, r 74, запас 18), скриншот 1919×1079 → s≈1
        let crop = shot.crop(98, 50, 282, 234);
        let reference = Reference::load(&root.join("data/bundled/map")).ok()?;
        Some((reference, Gray::from_frame(&crop), 92.0, 92.0))
    }

    #[test]
    fn ncc_runs_match_pointwise() {
        let Some((reference, gray, cx, cy)) = fixture() else { return };
        let g = Geometry::default();
        let (ang, _) = compass::phase(&gray, cx, cy, 1.0);
        let mut checked = 0;
        for h in compass::candidates(ang) {
            for l in [2, 4, 8, 16] {
                let img = reference.level(l);
                let Some(t) = template(&gray, cx, cy, 1.0, h, l, &g, img.w) else { continue };
                let r = t.r as i32;
                let step = (img.w as i32 / 37).max(1);
                for y in (r..img.h as i32 - r).step_by(step as usize) {
                    for x in (r..img.w as i32 - r).step_by(step as usize) {
                        assert_eq!(ncc(img, &t, x, y).to_bits(), ncc_pointwise(img, &t, x, y).to_bits(), "L{l} h{h} ({x},{y})");
                        checked += 1;
                    }
                }
                // крайние допустимые позиции
                for (x, y) in [(r, r), (img.w as i32 - 1 - r, img.h as i32 - 1 - r), (r, img.h as i32 - 1 - r)] {
                    assert_eq!(ncc(img, &t, x, y).to_bits(), ncc_pointwise(img, &t, x, y).to_bits());
                }
            }
        }
        assert!(checked > 1000);
    }

    #[test]
    fn search_matches_pointwise() {
        let Some((reference, gray, cx, cy)) = fixture() else { return };
        let g = Geometry::default();
        let (ang, _) = compass::phase(&gray, cx, cy, 1.0);
        for h in compass::candidates(ang) {
            // по всей карте на 1/16 (крупный поиск — в пуле), рядом с позицией на 1/8 и 7×7 на 1/2
            let img = reference.level(16);
            let t = template(&gray, cx, cy, 1.0, h, 16, &g, img.w).unwrap();
            assert_eq!(search(img, &t, 0, 0, img.w as i32, img.h as i32, GLOBAL_KEEP),
                       search_pointwise(img, &t, 0, 0, img.w as i32, img.h as i32, GLOBAL_KEEP));
            let img = reference.level(8);
            let t = template(&gray, cx, cy, 1.0, h, 8, &g, img.w).unwrap();
            assert_eq!(search(img, &t, 240 - 56, 400 - 56, 240 + 56, 400 + 56, 2), search_pointwise(img, &t, 240 - 56, 400 - 56, 240 + 56, 400 + 56, 2));
            let img = reference.level(2);
            let t = template(&gray, cx, cy, 1.0, h, 2, &g, img.w).unwrap();
            assert_eq!(search(img, &t, 956, 1593, 962, 1599, 1), search_pointwise(img, &t, 956, 1593, 962, 1599, 1));
        }
    }
}
