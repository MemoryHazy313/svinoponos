//! Курс камеры по кольцу мини-карты: четыре значка сторон света стоят через 90° и поворачиваются вместе
//! с камерой. Значки находятся надёжно (точность ~0,5°); какой из четырёх вариантов верный, решает
//! непрерывность (ближайший к прошлому курсу) или сопоставление с картой (locator пробует все четыре).
//! Если значков не видно, мини-карты на экране нет (открыта карта или меню).

use std::sync::LazyLock;

use crate::frame::Gray;

pub const R0: f32 = 70.0;
pub const R1: f32 = 88.0;
pub const RSTEP: f32 = 0.5;
pub const ASTEP: f32 = 0.5;
/// средняя корреляция значков, выше которой мини-карта считается видимой
pub const RING_VISIBLE: f32 = 0.30;

struct Badge {
    rows: usize,
    cols: usize,
    data: Vec<f32>,
}

static BADGE: LazyLock<Badge> = LazyLock::new(|| {
    let v: serde_json::Value = serde_json::from_str(include_str!("../data/compass_badge.json")).expect("compass_badge.json");
    Badge {
        rows: v["rows"].as_u64().unwrap() as usize,
        cols: v["cols"].as_u64().unwrap() as usize,
        data: v["data"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap() as f32).collect(),
    }
});

/// Развёртка кольца: строки — радиусы R0..R1, столбцы — углы 0..360 (0 — вверх, по часовой).
fn polar(gray: &Gray, cx: f32, cy: f32, s: f32) -> (usize, usize, Vec<f32>) {
    let rows = ((R1 - R0) / RSTEP).round() as usize;
    let cols = (360.0 / ASTEP).round() as usize;
    let mut out = vec![0.0; rows * cols];
    for c in 0..cols {
        let a = (c as f32 * ASTEP).to_radians();
        let (sn, cs) = a.sin_cos();
        for r in 0..rows {
            let rad = (R0 + r as f32 * RSTEP) * s;
            out[r * cols + c] = gray.sample(cx + rad * sn, cy - rad * cs).unwrap_or(0.0);
        }
    }
    (rows, cols, out)
}

/// Угол одного из значков в [0, 90) и средняя корреляция четырёх значков.
pub fn phase(gray: &Gray, cx: f32, cy: f32, s: f32) -> (f32, f32) {
    let b = &*BADGE;
    let (rows, n, strip) = polar(gray, cx, cy, s);
    let w = b.cols;
    let tm = b.data.iter().sum::<f32>() / b.data.len() as f32;
    let t: Vec<f32> = b.data.iter().map(|v| v - tm).collect();
    let tn = t.iter().map(|v| v * v).sum::<f32>();
    let cnt = (rows * w) as f32;
    let at = |r: usize, c: usize| strip[r * n + (c % n)];
    let mut resp = vec![0.0f32; n];
    for (start, out) in resp.iter_mut().enumerate() {
        let (mut s1, mut s2, mut st) = (0.0f32, 0.0f32, 0.0f32);
        for r in 0..rows.min(b.rows) {
            for c in 0..w {
                let v = at(r, start + c);
                s1 += v;
                s2 += v * v;
                st += t[r * w + c] * v;
            }
        }
        let var = s2 - s1 * s1 / cnt;
        *out = if var > 1e-6 && tn > 0.0 { st / (var * tn).sqrt() } else { 0.0 };
    }
    let q = n / 4;
    let (mut best, mut bi) = (f32::MIN, 0);
    for i in 0..q {
        let f = resp[i] + resp[i + q] + resp[i + 2 * q] + resp[i + 3 * q];
        if f > best {
            best = f;
            bi = i;
        }
    }
    (((bi as f32 + w as f32 / 2.0) * ASTEP) % 90.0, best / 4.0)
}

/// Четыре возможных курса камеры по фазе значков.
pub fn candidates(ang: f32) -> [f32; 4] {
    std::array::from_fn(|k| (-(ang + 90.0 * k as f32)).rem_euclid(360.0))
}

/// Ближайший к прошлому курсу вариант.
pub fn nearest(cands: &[f32; 4], last: f32) -> f32 {
    *cands
        .iter()
        .min_by(|a, b| {
            let d = |x: f32| crate::navigation::shortest_turn(last as f64, x as f64).abs();
            d(**a).total_cmp(&d(**b))
        })
        .unwrap()
}
