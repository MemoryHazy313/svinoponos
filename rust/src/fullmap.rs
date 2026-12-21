//! Позиция с экрана большой карты (M), без OpenCV.
//!
//! Игра открывает карту по центру на игроке, «север вверх», но с любым приближением (ползунок справа).
//! Поэтому ищем только сдвиг и масштаб: прямоугольник из середины экрана (без рамок интерфейса)
//! сравнивается нормированной корреляцией с эталонной картой — грубо на 1/32 по набору масштабов,
//! затем уточняется на 1/16 → 1/2. Центр экрана и есть позиция.

use std::time::Instant;

use crate::frame::{Frame, Gray};
use crate::locator::{Reference, MAP_H, MAP_W};

/// Область экрана для сравнения (эталон 1920×1080): середина, без названия района, счётчиков,
/// ползунка приближения, подсказок внизу и панели описания места справа (открывается с x≈1330).
const AREA: (f32, f32, f32, f32) = (470.0, 150.0, 1320.0, 850.0);
/// Масштаб экрана карты, ед. карты на пиксель 1080p: от самого крупного до самого мелкого приближения.
const SCALE_MIN: f32 = 0.5;
const SCALE_MAX: f32 = 3.0;
const SCALE_STEP: f32 = 1.04;
/// Точек шаблона не больше этого (берём через одну и т. д.) — скорость важнее мелочей на грубом шаге.
const COARSE_POINTS: usize = 700;
const FINE_POINTS: usize = 5000;
const COARSE_KEEP: usize = 24;
const MIN_STD: f64 = 6.0;
/// Принимаем, только если совпадение уверенное и однозначное (см. тест fullmap_* и запись в игре).
pub const MIN_SCORE: f32 = 0.45;
pub const MIN_MARGIN: f32 = 0.15;
/// другие кандидаты ближе этого — то же место
const SECOND_DIST: f32 = 300.0;

#[derive(Clone, Debug)]
pub struct FullmapFix {
    pub x: f64,
    pub y: f64,
    /// ед. карты на пиксель экрана 1080p
    pub scale: f32,
    pub score: f32,
    pub second: f32,
    pub ms: f64,
}

impl FullmapFix {
    pub fn accepted(&self) -> bool {
        self.score >= MIN_SCORE && self.score - self.second >= MIN_MARGIN
    }
}

struct Rect {
    rx: i32,
    ry: i32,
    pts: Vec<(i32, i32, f32)>,
}

/// Пирамида экрана: размытые уменьшенные копии, чтобы при сильном уменьшении не было ряби.
struct ScreenPyr {
    levels: Vec<Gray>, // 1, 2, 4, …
    ui: f32,           // пикселей экрана на пиксель 1080p
    cx: f32,
    cy: f32,
}

impl ScreenPyr {
    fn new(screen: &Frame) -> ScreenPyr {
        let g = Gray::from_frame(screen);
        let ui = (screen.w as f32 / 1920.0).min(screen.h as f32 / 1080.0);
        let (cx, cy) = (screen.w as f32 / 2.0, screen.h as f32 / 2.0);
        let mut levels = vec![g];
        while levels.last().unwrap().w > 64 {
            let next = levels.last().unwrap().downscale(2);
            levels.push(next);
        }
        ScreenPyr { levels, ui, cx, cy }
    }

    /// Шаблон для уровня карты `l` при масштабе `s`: точка (u, v) уровня ↔ сдвиг (u·l, v·l) ед. карты.
    fn rect(&self, l: usize, s: f32, max_pts: usize) -> Option<Rect> {
        let px_per_cell = l as f32 / s * self.ui; // пикселей экрана на клетку уровня
        let mut k = 0;
        while k + 1 < self.levels.len() && (1usize << (k + 1)) as f32 <= px_per_cell {
            k += 1;
        }
        let img = &self.levels[k];
        let div = (1usize << k) as f32;
        let to_cells = s / l as f32; // клеток на пиксель 1080p
        let (x0, y0, x1, y1) = AREA;
        let (u0, u1) = (((x0 - 960.0) * to_cells).ceil() as i32, ((x1 - 960.0) * to_cells).floor() as i32);
        let (v0, v1) = (((y0 - 540.0) * to_cells).ceil() as i32, ((y1 - 540.0) * to_cells).floor() as i32);
        let total = ((u1 - u0 + 1) * (v1 - v0 + 1)).max(1) as usize;
        let stride = ((total as f32 / max_pts as f32).sqrt().ceil() as i32).max(1);
        let mut raw = Vec::new();
        let mut v = v0;
        while v <= v1 {
            let mut u = u0;
            while u <= u1 {
                let (sx, sy) = (self.cx + u as f32 / to_cells * self.ui, self.cy + v as f32 / to_cells * self.ui);
                if let Some(val) = img.sample(sx / div - 0.5 + 0.5 / div, sy / div - 0.5 + 0.5 / div) {
                    raw.push((u, v, val));
                }
                u += stride;
            }
            v += stride;
        }
        if raw.len() < 40 {
            return None;
        }
        let mean = raw.iter().map(|p| p.2 as f64).sum::<f64>() / raw.len() as f64;
        let pts: Vec<(i32, i32, f32)> = raw.into_iter().map(|(u, v, x)| (u, v, (x as f64 - mean) as f32)).collect();
        let tnorm = pts.iter().map(|p| (p.2 as f64).powi(2)).sum::<f64>();
        if tnorm <= pts.len() as f64 * MIN_STD * MIN_STD {
            return None; // однотонный экран (загрузка, меню)
        }
        Some(Rect { rx: u0.abs().max(u1.abs()), ry: v0.abs().max(v1.abs()), pts })
    }
}

#[inline]
fn ncc(img: &Gray, t: &Rect, x: i32, y: i32) -> f32 {
    // точки за краем карты не считаются, поэтому средние и нормы — только по тем, что легли на карту
    let (mut s1, mut s2, mut st, mut t1, mut t2, mut n) = (0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f64, 0usize);
    let full = x - t.rx >= 0 && y - t.ry >= 0 && x + t.rx < img.w as i32 && y + t.ry < img.h as i32;
    for &(dx, dy, tv) in &t.pts {
        let (px, py) = (x + dx, y + dy);
        if !full && (px < 0 || py < 0 || px >= img.w as i32 || py >= img.h as i32) {
            continue;
        }
        let v = img.data[py as usize * img.w + px as usize] as f64;
        let tv = tv as f64;
        s1 += v;
        s2 += v * v;
        st += tv * v;
        t1 += tv;
        t2 += tv * tv;
        n += 1;
    }
    // хотя бы 3/4 шаблона должно лечь на карту
    if n * 4 < t.pts.len() * 3 {
        return -1.0;
    }
    let nf = n as f64;
    let var = s2 - s1 * s1 / nf;
    let tvar = t2 - t1 * t1 / nf;
    if var <= nf * MIN_STD * MIN_STD || tvar <= nf * MIN_STD * MIN_STD {
        return -1.0;
    }
    ((st - t1 * s1 / nf) / (var * tvar).sqrt()).clamp(-1.0, 1.0) as f32
}

/// Лучшее место в окне ±rad вокруг (x, y) уровня.
fn best_near(img: &Gray, t: &Rect, x: i32, y: i32, rad: i32) -> (f32, i32, i32) {
    let mut b = (-1.0, x, y);
    for yy in y - rad..=y + rad {
        for xx in x - rad..=x + rad {
            let c = ncc(img, t, xx, yy);
            if c > b.0 {
                b = (c, xx, yy);
            }
        }
    }
    b
}

/// Центр экрана карты → позиция. None — на экране не карта (или однотонно).
pub fn locate(reference: &Reference, screen: &Frame) -> Option<FullmapFix> {
    let t0 = Instant::now();
    let pyr = ScreenPyr::new(screen);
    let mut scales = Vec::new();
    let mut s = SCALE_MIN;
    while s <= SCALE_MAX {
        scales.push(s);
        s *= SCALE_STEP;
    }
    // грубо: 1/32, все масштабы, вся карта (масштабы делятся между потоками)
    let l = 32;
    let img = reference.level(l);
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(1, 4);
    let chunk = scales.len().div_ceil(threads);
    let mut cands: Vec<(f32, i32, i32, f32)> = std::thread::scope(|sc| {
        let hs: Vec<_> = scales
            .chunks(chunk)
            .map(|part| {
                let pyr = &pyr;
                sc.spawn(move || {
                    let mut out = Vec::new();
                    for &s in part {
                        let Some(t) = pyr.rect(l, s, COARSE_POINTS) else { continue };
                        // центр экрана может быть у самого края карты, но не за ним
                        for y in 0..img.h as i32 {
                            for x in 0..img.w as i32 {
                                let c = ncc(img, &t, x, y);
                                if c > 0.2 {
                                    out.push((c, x, y, s));
                                }
                            }
                        }
                    }
                    out
                })
            })
            .collect();
        hs.into_iter().flat_map(|h| h.join().unwrap()).collect()
    });
    if cands.is_empty() {
        return None;
    }
    cands.sort_by(|a, b| b.0.total_cmp(&a.0));
    // подавление соседей: одно место (с любым масштабом) — один кандидат
    let mut keep: Vec<(f32, i32, i32, f32)> = Vec::new();
    for c in cands {
        if keep.iter().all(|k| (k.1 - c.1).abs() > 3 || (k.2 - c.2).abs() > 3) {
            keep.push(c);
            if keep.len() >= COARSE_KEEP {
                break;
            }
        }
    }
    // уточнение: 1/16 → 1/2, масштаб ±3 %, сдвиг ±2 клетки
    let mut refined: Vec<(f32, f32, f32, f32)> = Vec::new(); // score, x, y (ед. карты), scale
    for (_, mut x, mut y, mut s) in keep {
        let mut score = -1.0;
        let mut l = 32;
        while l > 2 {
            let nl = l / 2;
            let img = reference.level(nl);
            let (nx, ny) = (x * 2 + 1, y * 2 + 1);
            let mut best = (-1.0, nx, ny, s);
            for ds in [1.0 / 1.03, 1.0, 1.03] {
                let Some(t) = pyr.rect(nl, s * ds, FINE_POINTS) else { continue };
                let b = best_near(img, &t, nx, ny, 2);
                if b.0 > best.0 {
                    best = (b.0, b.1, b.2, s * ds);
                }
            }
            (score, x, y, s) = best;
            l = nl;
        }
        refined.push((score, (x as f32 + 0.5) * 2.0, (y as f32 + 0.5) * 2.0, s));
    }
    refined.sort_by(|a, b| b.0.total_cmp(&a.0));
    let b = refined[0];
    let second = refined
        .iter()
        .filter(|c| ((c.1 - b.1).powi(2) + (c.2 - b.2).powi(2)).sqrt() > SECOND_DIST)
        .map(|c| c.0)
        .fold(0.0, f32::max);
    if !(0.0..=MAP_W as f32).contains(&b.1) || !(0.0..=MAP_H as f32).contains(&b.2) {
        return None;
    }
    Some(FullmapFix { x: b.1 as f64, y: b.2 as f64, scale: b.3, score: b.0, second, ms: t0.elapsed().as_secs_f64() * 1000.0 })
}
