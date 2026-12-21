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

/// Корреляция значка с развёрткой кольца, начиная со столбца `start`.
#[inline]
fn response(strip: &[f32], rows: usize, n: usize, b: &Badge, t: &[f32], tn: f32, start: usize) -> f32 {
    let w = b.cols;
    let cnt = (rows * w) as f32;
    let (mut s1, mut s2, mut st) = (0.0f32, 0.0f32, 0.0f32);
    for r in 0..rows.min(b.rows) {
        for c in 0..w {
            let v = strip[r * n + ((start + c) % n)];
            s1 += v;
            s2 += v * v;
            st += t[r * w + c] * v;
        }
    }
    let var = s2 - s1 * s1 / cnt;
    if var > 1e-6 && tn > 0.0 { st / (var * tn).sqrt() } else { 0.0 }
}

/// Сколько лучших мест грубого шага (через столбец) уточняется соседними столбцами.
const COARSE_KEEP: usize = 4;

/// Угол одного из значков в [0, 90) и средняя корреляция четырёх значков.
///
/// Сумма четырёх откликов считается сначала через столбец (вдвое дешевле), затем у нескольких лучших
/// мест — в соседних столбцах. Отклики считаются той же формулой, что и раньше, поэтому при том же
/// найденном столбце результат бит-в-бит прежний (тест `coarse_matches_full_scan`).
pub fn phase(gray: &Gray, cx: f32, cy: f32, s: f32) -> (f32, f32) {
    let b = &*BADGE;
    let (rows, n, strip) = polar(gray, cx, cy, s);
    let w = b.cols;
    let tm = b.data.iter().sum::<f32>() / b.data.len() as f32;
    let t: Vec<f32> = b.data.iter().map(|v| v - tm).collect();
    let tn = t.iter().map(|v| v * v).sum::<f32>();
    let q = n / 4;
    let mut resp: Vec<Option<f32>> = vec![None; n];
    let quad = |i: usize, resp: &mut Vec<Option<f32>>| -> f32 {
        let mut f = 0.0f32;
        for k in 0..4 {
            let j = i + k * q;
            let v = *resp[j].get_or_insert_with(|| response(&strip, rows, n, b, &t, tn, j));
            f += v;
        }
        f
    };
    // грубо: чётные столбцы
    let mut coarse: Vec<(f32, usize)> = (0..q).step_by(2).map(|i| (quad(i, &mut resp), i)).collect();
    coarse.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    let mut cand: Vec<usize> = Vec::new();
    for &(_, i) in coarse.iter().take(COARSE_KEEP) {
        for j in [i.wrapping_sub(1), i, i + 1] {
            if j < q && !cand.contains(&j) {
                cand.push(j);
            }
        }
    }
    cand.sort_unstable();
    // как раньше: первый столбец с наибольшей суммой
    let (mut best, mut bi) = (f32::MIN, 0);
    for i in cand {
        let f = quad(i, &mut resp);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::Frame;

    /// Прежний полный перебор всех столбцов — эталон.
    fn phase_full(gray: &Gray, cx: f32, cy: f32, s: f32) -> (f32, f32) {
        let b = &*BADGE;
        let (rows, n, strip) = polar(gray, cx, cy, s);
        let w = b.cols;
        let tm = b.data.iter().sum::<f32>() / b.data.len() as f32;
        let t: Vec<f32> = b.data.iter().map(|v| v - tm).collect();
        let tn = t.iter().map(|v| v * v).sum::<f32>();
        let resp: Vec<f32> = (0..n).map(|i| response(&strip, rows, n, b, &t, tn, i)).collect();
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

    /// Кадр мини-карты, повёрнутый вокруг центра круга (курс камеры меняется — кольцо поворачивается).
    fn rotated(f: &Frame, cx: f32, cy: f32, deg: f32) -> Gray {
        let g = Gray::from_frame(f);
        let (sn, cs) = deg.to_radians().sin_cos();
        let mut out = Gray::new(g.w, g.h);
        for y in 0..g.h {
            for x in 0..g.w {
                let (dx, dy) = (x as f32 - cx, y as f32 - cy);
                out.data[y * g.w + x] = g.sample(cx + cs * dx - sn * dy, cy + sn * dx + cs * dy).unwrap_or(0.0);
            }
        }
        out
    }

    #[test]
    fn coarse_matches_full_scan() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let Ok(shot) = Frame::load(&root.join("../docs/test_screenshot.png")) else { return };
        let crop = shot.crop(98, 50, 282, 234);
        let mut frames = vec![Gray::from_frame(&crop)];
        for k in 0..360 {
            frames.push(rotated(&crop, 92.0, 92.0, k as f32 * 1.0 + 0.25));
        }
        // и без мини-карты: кусок игровой сцены
        frames.push(Gray::from_frame(&shot.crop(900, 500, 1084, 684)));
        for (i, g) in frames.iter().enumerate() {
            let (a, r) = phase(g, 92.0, 92.0, 1.0);
            let (fa, fr) = phase_full(g, 92.0, 92.0, 1.0);
            assert_eq!((a.to_bits(), r.to_bits()), (fa.to_bits(), fr.to_bits()), "кадр {i}: {a} {r} против {fa} {fr}");
        }
    }
}
