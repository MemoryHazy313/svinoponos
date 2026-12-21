//! Выбор цели и направление на неё.
//!
//! Координаты карты: x вправо, y вниз (пиксели эталонной карты 6144×4096).
//! Пеленг — по часовой стрелке от «вверх по карте», в градусах.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use crate::markers::Marker;

#[derive(Debug, Clone, PartialEq)]
pub struct PlayerPose {
    pub x: f64,
    pub y: f64,
    /// куда повёрнута камера, градусы; None — неизвестно
    pub heading: Option<f64>,
    pub layer: String,
    /// manual | minimap
    pub source: String,
    pub confidence: f64,
}

impl PlayerPose {
    pub fn at(x: f64, y: f64) -> Self {
        PlayerPose { x, y, heading: None, layer: "surface".into(), source: "manual".into(), confidence: 1.0 }
    }
}

/// Пеленг с точки 0 на точку 1: 0° — вверх по карте, 90° — вправо.
pub fn bearing(x0: f64, y0: f64, x1: f64, y1: f64) -> f64 {
    (x1 - x0).atan2(-(y1 - y0)).to_degrees().rem_euclid(360.0)
}

/// Угол стрелки на экране относительно камеры, если направление камеры известно.
pub fn relative_angle(target_bearing: f64, heading: Option<f64>) -> f64 {
    match heading {
        None => target_bearing,
        Some(h) => (target_bearing - h).rem_euclid(360.0),
    }
}

/// Разница углов в диапазоне (-180, 180] для плавного поворота стрелки.
pub fn shortest_turn(current: f64, target: f64) -> f64 {
    let d = (target - current + 180.0).rem_euclid(360.0) - 180.0;
    if d == -180.0 { 180.0 } else { d }
}

/// Ближайшая подходящая цель с удержанием, ручной фиксацией и режимом «по плану».
pub struct Router {
    pub hold_distance: Option<f64>,
    pub current: Option<Marker>,
    pub locked: bool,
    /// "nearest" | "plan"
    pub mode: String,
    pub rank: HashMap<i64, usize>,
}

type PlanKey = (bool, bool, usize, f64, i64);

fn cmp_key(a: &PlanKey, b: &PlanKey) -> Ordering {
    a.0.cmp(&b.0)
        .then(a.1.cmp(&b.1))
        .then(a.2.cmp(&b.2))
        .then(a.3.total_cmp(&b.3))
        .then(a.4.cmp(&b.4))
}

fn min_by<'a>(c: &'a [Marker], key: impl Fn(&Marker) -> PlanKey) -> &'a Marker {
    // первый из равных, как у Python min()
    let mut best = &c[0];
    let mut bk = key(best);
    for m in &c[1..] {
        let k = key(m);
        if cmp_key(&k, &bk) == Ordering::Less {
            best = m;
            bk = k;
        }
    }
    best
}

impl Router {
    pub fn new(hold_distance: Option<f64>) -> Self {
        Router { hold_distance, current: None, locked: false, mode: "nearest".into(), rank: HashMap::new() }
    }

    /// Готовый порядок обхода (planner::plan_route). Пусто — плана нет.
    pub fn set_plan(&mut self, ordered: &[Marker]) {
        self.rank = ordered.iter().enumerate().map(|(i, m)| (m.id, i)).collect();
    }

    pub fn planned(&self) -> bool {
        self.mode == "plan" && !self.rank.is_empty()
    }

    fn plan_key(&self, m: &Marker, postponed: &HashSet<i64>, pose: Option<&PlayerPose>) -> PlanKey {
        // отложенные — в конец; точки вне плана — после плана, ближайшие первыми
        let not_in = !self.rank.contains_key(&m.id);
        let far = match pose {
            Some(p) if not_in => m.dist2d(p.x, p.y),
            _ => 0.0,
        };
        (postponed.contains(&m.id), not_in, *self.rank.get(&m.id).unwrap_or(&0), far, m.id)
    }

    pub fn lock(&mut self, m: Option<Marker>) {
        self.locked = m.is_some();
        self.current = m;
    }

    pub fn unlock(&mut self) {
        self.locked = false;
    }

    pub fn pick(&mut self, candidates: &[Marker], pose: Option<&PlayerPose>, postponed: &HashSet<i64>) -> Option<Marker> {
        if candidates.is_empty() {
            self.current = None;
            self.locked = false;
            return None;
        }
        let ids: HashSet<i64> = candidates.iter().map(|m| m.id).collect();
        let cur_in = self.current.as_ref().is_some_and(|c| ids.contains(&c.id));
        if self.locked && cur_in {
            return self.current.clone();
        }
        self.locked = false;
        if self.planned() {
            let best = min_by(candidates, |m| self.plan_key(m, postponed, pose)).clone();
            self.current = Some(best);
            return self.current.clone();
        }
        let Some(pose) = pose else {
            // без позиции — первая по порядку (стабильно), но удерживаем выбранную
            if cur_in {
                return self.current.clone();
            }
            let best = min_by(candidates, |m| (postponed.contains(&m.id), false, 0, 0.0, m.id)).clone();
            self.current = Some(best);
            return self.current.clone();
        };
        let best = min_by(candidates, |m| (postponed.contains(&m.id), false, 0, m.dist2d(pose.x, pose.y), 0));
        if let (Some(cur), Some(hold)) = (self.current.as_ref(), self.hold_distance) {
            if cur_in
                && postponed.contains(&cur.id) == postponed.contains(&best.id)
                && cur.dist2d(pose.x, pose.y) <= hold
            {
                return self.current.clone();
            }
        }
        self.current = Some(best.clone());
        self.current.clone()
    }

    pub fn queue<'a>(&self, candidates: &'a [Marker], pose: Option<&PlayerPose>, postponed: &HashSet<i64>,
                     limit: usize) -> Vec<&'a Marker> {
        let mut v: Vec<(&Marker, PlanKey)> = candidates
            .iter()
            .map(|m| {
                let k = if self.planned() {
                    self.plan_key(m, postponed, pose)
                } else if let Some(p) = pose {
                    (postponed.contains(&m.id), false, 0, m.dist2d(p.x, p.y), 0)
                } else {
                    (postponed.contains(&m.id), false, 0, 0.0, m.id)
                };
                (m, k)
            })
            .collect();
        v.sort_by(|a, b| cmp_key(&a.1, &b.1)); // устойчивая сортировка, как sorted() в Python
        v.into_iter().take(limit).map(|(m, _)| m).collect()
    }
}
