//! Порядок обхода точек: короткий путь «от сундука к сундуку».
//!
//! Открытый маршрут коммивояжёра: жадный обход «к ближайшей» + 2-opt + Or-opt, затем итеративный
//! поиск со встряской «двойной мост». Алгоритм тот же, что в Python-версии; на Rust он делает в десятки
//! раз больше итераций за то же время, поэтому останавливается раньше, когда улучшения закончились.
//! Расстояния — по прямой; смена слоя поверхность↔канализация штрафуется.

use std::time::{Duration, Instant};

use crate::markers::Marker;

pub const LAYER_PENALTY: f64 = 160.0;
/// Встрясок подряд без улучшения, после которых поиск считаем законченным (в Python этого нет:
/// там всегда уходил весь бюджет времени). Каждая встряска — полный 2-opt/Or-opt, поэтому их немного
/// (на базе в 520 сундуков ~100 в секунду): последние улучшения на «Сундуках» — около 160-й встряски,
/// дальше до 360-й ничего не находится. 200 подряд без улучшения — с запасом.
pub const IDLE_KICKS: usize = 200;

pub fn trust(status: &str) -> u8 {
    match status {
        "verified" => 0,
        "community" => 1,
        "site" => 2,
        "waiting" => 3,
        "disputed" => 5,
        _ => 4,
    }
}

#[derive(Debug, Clone)]
pub struct Plan {
    pub order: Vec<Marker>,
    pub length: f64,
    pub greedy_length: f64,
    pub seconds: f64,
}

impl Plan {
    /// Доля пути, которую план экономит против «к ближайшей» (0..1).
    pub fn saving(&self) -> f64 {
        if self.greedy_length <= 0.0 { 0.0 } else { (1.0 - self.length / self.greedy_length).max(0.0) }
    }
}

/// Квадратная матрица (n+2)×(n+2): 0 — старт, 1..n — точки, n+1 — «конец».
struct Dist {
    n: usize,
    d: Vec<f64>,
}

impl Dist {
    #[inline]
    fn at(&self, a: usize, b: usize) -> f64 {
        self.d[a * self.n + b]
    }

    fn new(markers: &[Marker], start: Option<(f64, f64)>, start_layer: &str, penalty: f64) -> Dist {
        let n = markers.len();
        let size = n + 2;
        let mut xy = vec![(0.0, 0.0); n + 1];
        let mut layer = vec![0u8; n + 1];
        xy[0] = start.unwrap_or((0.0, 0.0));
        layer[0] = (start_layer == "sewer") as u8;
        for (i, m) in markers.iter().enumerate() {
            xy[i + 1] = (m.x, m.y);
            layer[i + 1] = (m.layer == "sewer") as u8;
        }
        let mut d = vec![0.0; size * size];
        for a in 0..=n {
            for b in 0..=n {
                let mut v = (xy[a].0 - xy[b].0).hypot(xy[a].1 - xy[b].1);
                if layer[a] != layer[b] {
                    v += penalty;
                }
                d[a * size + b] = v;
            }
        }
        if start.is_none() {
            for k in 0..size {
                d[k] = 0.0;
                d[k * size] = 0.0;
            }
        }
        Dist { n: size, d }
    }

    fn length(&self, path: &[usize]) -> f64 {
        path.windows(2).map(|w| self.at(w[0], w[1])).sum()
    }
}

fn greedy(d: &Dist, n: usize) -> Vec<usize> {
    let mut left = vec![true; n + 2];
    left[0] = false;
    left[n + 1] = false;
    let mut path = vec![0];
    let mut cur = 0;
    for _ in 0..n {
        let mut best = usize::MAX;
        let mut bv = f64::INFINITY;
        for (j, &free) in left.iter().enumerate() {
            if free && d.at(cur, j) < bv {
                bv = d.at(cur, j);
                best = j;
            }
        }
        path.push(best);
        left[best] = false;
        cur = best;
    }
    path
}

/// Разворот участков, пока это сокращает путь (path[0] — старт, в конце фиктивный «конец»).
fn two_opt(p: &mut [usize], d: &Dist, deadline: Instant) {
    let m = p.len();
    if m < 4 {
        return;
    }
    let mut improved = true;
    while improved && Instant::now() < deadline {
        improved = false;
        for i in 1..m - 2 {
            let (a, b) = (p[i - 1], p[i]);
            let base = d.at(a, b);
            let mut best_j = usize::MAX;
            let mut best = -1e-9;
            for j in (i + 1)..(m - 1) {
                let (c, dd) = (p[j], p[j + 1]);
                let delta = d.at(a, c) + d.at(b, dd) - base - d.at(c, dd);
                if delta < best {
                    best = delta;
                    best_j = j;
                }
            }
            if best_j != usize::MAX {
                p[i..=best_j].reverse();
                improved = true;
            }
        }
    }
}

/// Перенос одной точки или короткого отрезка (до 3) в лучшее место пути.
fn or_opt(p: &mut Vec<usize>, d: &Dist, deadline: Instant) {
    let mut improved = true;
    let mut rest: Vec<usize> = Vec::with_capacity(p.len());
    while improved && Instant::now() < deadline {
        improved = false;
        for seg in 1..=3 {
            let mut i = 1;
            while i + seg <= p.len() - 2 {
                if Instant::now() >= deadline {
                    return;
                }
                let (prev, first, last, nxt) = (p[i - 1], p[i], p[i + seg - 1], p[i + seg]);
                let gain = d.at(prev, first) + d.at(last, nxt) - d.at(prev, nxt);
                rest.clear();
                rest.extend_from_slice(&p[..i]);
                rest.extend_from_slice(&p[i + seg..]);
                let mut bk = 0;
                let mut bc = f64::INFINITY;
                for k in 0..rest.len() - 1 {
                    let c = d.at(rest[k], first) + d.at(last, rest[k + 1]) - d.at(rest[k], rest[k + 1]);
                    if c < bc {
                        bc = c;
                        bk = k;
                    }
                }
                if bc < gain - 1e-9 {
                    let moved: Vec<usize> = p[i..i + seg].to_vec();
                    let mut np = Vec::with_capacity(p.len());
                    np.extend_from_slice(&rest[..=bk]);
                    np.extend_from_slice(&moved);
                    np.extend_from_slice(&rest[bk + 1..]);
                    *p = np;
                    improved = true;
                } else {
                    i += 1;
                }
            }
        }
    }
}

fn local_search(mut path: Vec<usize>, d: &Dist, deadline: Instant) -> Vec<usize> {
    for _ in 0..6 {
        let before = d.length(&path);
        two_opt(&mut path, d, deadline);
        or_opt(&mut path, d, deadline);
        if d.length(&path) > before - 1e-6 || Instant::now() >= deadline {
            break;
        }
    }
    path
}

/// Маленький детерминированный генератор (xorshift64*): план одинаковый от запуска к запуску.
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % n
    }

    /// Три разных числа из lo..hi, по возрастанию.
    fn three(&mut self, lo: usize, hi: usize) -> (usize, usize, usize) {
        let span = hi - lo;
        let a = lo + self.below(span);
        let mut b = lo + self.below(span);
        while b == a {
            b = lo + self.below(span);
        }
        let mut c = lo + self.below(span);
        while c == a || c == b {
            c = lo + self.below(span);
        }
        let mut v = [a, b, c];
        v.sort_unstable();
        (v[0], v[1], v[2])
    }
}

/// Порядок обхода. start — где стоит игрок; None — начать с самой выгодной точки.
pub fn plan_route(markers: &[Marker], start: Option<(f64, f64)>, start_layer: &str, layer_penalty: f64,
                  time_budget: f64) -> Plan {
    let t0 = Instant::now();
    let n = markers.len();
    if n == 0 {
        return Plan { order: vec![], length: 0.0, greedy_length: 0.0, seconds: 0.0 };
    }
    let d = Dist::new(markers, start, start_layer, layer_penalty);
    let mut g = greedy(&d, n);
    g.push(n + 1);
    let greedy_len = d.length(&g);
    let budget = time_budget.min(0.4 + n as f64 * 0.01).max(0.2);
    let deadline = t0 + Duration::from_secs_f64(budget);
    let path = local_search(g, &d, deadline);
    let mut rng = Rng(12345);
    let mut best_len = d.length(&path);
    let mut best = path;
    let mut idle = 0;
    while Instant::now() < deadline && n >= 5 && idle < IDLE_KICKS {
        let m = best.len();
        let (a, b, c) = if m > 4 { rng.three(1, m - 1) } else { (1, 2, 3) };
        let mut trial = Vec::with_capacity(m);
        trial.extend_from_slice(&best[..a]);
        trial.extend_from_slice(&best[b..c]);
        trial.extend_from_slice(&best[a..b]);
        trial.extend_from_slice(&best[c..]);
        let trial = local_search(trial, &d, deadline);
        let tl = d.length(&trial);
        if tl < best_len - 1e-6 {
            best = trial;
            best_len = tl;
            idle = 0;
        } else {
            idle += 1;
        }
    }
    let order = best.iter().filter(|&&i| (1..=n).contains(&i)).map(|&i| markers[i - 1].clone()).collect();
    Plan { order, length: best_len, greedy_length: greedy_len, seconds: t0.elapsed().as_secs_f64() }
}

/// Из точек одной группы (район + вид задания) оставить `keep`: сначала надёжные по статусу,
/// среди равных — те, до которых ближе идти от остальных точек группы. Порядок исходный.
pub fn prune_surplus(candidates: &[Marker], keep: i64) -> Vec<Marker> {
    if keep <= 0 {
        return vec![];
    }
    let keep = keep as usize;
    if candidates.len() <= keep {
        return candidates.to_vec();
    }
    let lonely: Vec<f64> = candidates
        .iter()
        .enumerate()
        .map(|(i, a)| {
            candidates.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, b)| a.dist2d(b.x, b.y)).fold(f64::INFINITY, f64::min)
        })
        .collect();
    let mut idx: Vec<usize> = (0..candidates.len()).collect();
    idx.sort_by(|&a, &b| trust(&candidates[a].status).cmp(&trust(&candidates[b].status)).then(lonely[a].total_cmp(&lonely[b])));
    let chosen: std::collections::HashSet<usize> = idx[..keep].iter().copied().collect();
    candidates.iter().enumerate().filter(|(i, _)| chosen.contains(i)).map(|(_, m)| m.clone()).collect()
}
