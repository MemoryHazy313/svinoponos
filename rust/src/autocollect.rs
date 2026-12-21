//! Автоотметка: появилась награда — какую точку рядом засчитать (логика главного окна Python-версии).

use std::collections::HashSet;
use std::time::Instant;

use serde_json::Value;

use crate::markers::Marker;
use crate::navigation::PlayerPose;
use crate::{exploration, glossary};

/// Позиция по мини-карте не обновлялась дольше этого — обычно игрок в помещении.
pub const STALE_AFTER: f64 = 2.5;

pub struct AutoCollector {
    last_auto: Option<(Instant, f64, f64, i64)>,
    last_auto_at: Option<Instant>,
    types: HashSet<i64>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Decision {
    Mark { id: i64, distance: f64, indoor: bool },
    Skip(String),
}

fn num(v: &Value, k: &str, d: f64) -> f64 {
    v.get(k).and_then(Value::as_f64).unwrap_or(d)
}

impl Default for AutoCollector {
    fn default() -> Self {
        let mut types: HashSet<i64> = exploration::kind_type().into_iter().map(|(_, t)| t).collect();
        types.insert(1);
        AutoCollector { last_auto: None, last_auto_at: None, types }
    }
}

pub struct Context<'a> {
    pub markers: &'a [Marker],
    pub status: &'a dyn Fn(i64) -> String,
    pub pose: &'a PlayerPose,
    /// секунд с последней привязки по мини-карте
    pub fix_age: f64,
    /// config.json целиком
    pub cfg: &'a Value,
    /// текущая цель маршрута
    pub current: Option<&'a Marker>,
}

impl Context<'_> {
    fn stale(&self) -> bool {
        self.pose.source == "minimap" && self.fix_age > STALE_AFTER
    }
}

impl AutoCollector {
    /// Невзятые точки рядом: (расстояние, точка), лучшие первыми.
    pub fn candidates<'m>(&self, cx: &Context<'m>, radius: Option<f64>, groups: Option<&[&str]>) -> Vec<(f64, &'m Marker)> {
        let ac = &cx.cfg["autocollect"];
        let stale = cx.stale();
        // «Оба» (пустой слой) — в здании подходят точки обоих слоёв
        let nav_layer = cx.cfg["navigation"]["layer"].as_str().unwrap_or("surface");
        let ctx_layer = if nav_layer.is_empty() { cx.pose.layer.as_str() } else { nav_layer };
        let mut layers = vec![cx.pose.layer.as_str()];
        if stale {
            layers.push(ctx_layer);
            if nav_layer.is_empty() {
                layers.extend(["surface", "sewer"]);
            }
        }
        let pen = |lvl: &str| match (stale, lvl) {
            (true, "ground") => 1.4,
            (true, _) => 1.0,
            (false, "indoor") => 1.4,
            (false, "elevated") => 1.8,
            _ => 1.0,
        };
        // точки, пропавшие с трекера, отмечаем только на маршруте «Неподтверждённые»:
        // иначе награда с настоящего сундука рядом могла бы уйти на «призрак»
        let ghosts_ok = cx.cfg["navigation"]["preset"].as_str() == Some(crate::config::UNCONFIRMED);
        let mut out: Vec<(f64, f64, &Marker)> = Vec::new();
        for m in cx.markers {
            if !ghosts_ok && m.status == crate::importer::REMOVED_ON_TRACKER {
                continue;
            }
            let st = (cx.status)(m.id);
            if !(self.types.contains(&m.type_id) && layers.contains(&m.layer.as_str()) && (st == "remaining" || st == "postponed")) {
                continue;
            }
            let g = glossary::group_of(m.type_id);
            if groups.is_some_and(|gs| !gs.contains(&g.as_str())) {
                continue;
            }
            let r = radius.unwrap_or_else(|| num(&ac["radius_by_group"], &g, num(ac, "radius", 14.0)));
            let d = m.dist2d(cx.pose.x, cx.pose.y);
            if d > r {
                continue;
            }
            let lvl = glossary::level_of(&m.hint, &m.layer);
            let k = if lvl == "underground" {
                if stale && m.layer == ctx_layer { 1.0 } else if stale { 1.4 } else { 2.5 }
            } else {
                pen(lvl)
            };
            out.push((d / r.max(1.0) * k, d, m));
        }
        out.sort_by(|a, b| a.0.total_cmp(&b.0));
        out.into_iter().map(|(_, d, m)| (d, m)).collect()
    }

    fn indoor_candidates<'m>(&self, cx: &Context<'m>, groups: Option<&[&str]>) -> Vec<(f64, &'m Marker)> {
        let by = cx.cfg["autocollect"]["indoor_radius_by_group"].as_object().cloned().unwrap_or_default();
        let mut out = Vec::new();
        for (g, rr) in &by {
            if groups.is_some_and(|gs| !gs.contains(&g.as_str())) {
                continue;
            }
            out.extend(self.candidates(cx, rr.as_f64(), Some(&[g.as_str()])));
        }
        let maxr = by.values().filter_map(Value::as_f64).fold(30.0, f64::max);
        let rank: std::collections::HashMap<i64, usize> =
            self.candidates(cx, Some(maxr), groups).iter().enumerate().map(|(i, (_, m))| (m.id, i)).collect();
        out.sort_by_key(|(_, m)| rank.get(&m.id).copied().unwrap_or(usize::MAX));
        out
    }

    /// Решение по строкам награды. При Mark вызывающий ставит статус «collected».
    pub fn decide(&mut self, cx: &Context, lines: &[String]) -> Decision {
        let ac = &cx.cfg["autocollect"];
        let now = Instant::now();
        // одно уведомление читается 2–3 раза: пока игрок стоит у прошлой отметки, повторы пропускаем
        if let Some((t, x, y, id)) = self.last_auto {
            if (now - t).as_secs_f64() < num(ac, "burst_window_s", 4.0)
                && (cx.pose.x - x).hypot(cx.pose.y - y) < num(ac, "burst_move", 22.0)
            {
                return Decision::Skip(format!("повтор уведомления после отметки #{id}"));
            }
        }
        if self.last_auto_at.is_some_and(|t| (now - t).as_secs_f64() < num(ac, "cooldown_s", 1.2)) {
            return Decision::Skip("пауза после прошлой отметки".into());
        }
        let Some((d, m)) = self.pick(cx, lines) else {
            return Decision::Skip("награда без точки рядом".into());
        };
        let stale = cx.stale();
        self.last_auto_at = Some(now);
        self.last_auto = Some((now, cx.pose.x, cx.pose.y, m.id));
        Decision::Mark { id: m.id, distance: d, indoor: stale }
    }

    /// Какую точку дала бы эта награда при такой позиции (без пауз и без запоминания).
    pub fn pick<'m>(&self, cx: &Context<'m>, lines: &[String]) -> Option<(f64, &'m Marker)> {
        let ac = &cx.cfg["autocollect"];
        let kinds = crate::collect::reward_groups(lines);
        let kinds = kinds.as_deref();
        let stale = cx.stale();
        let cands = if stale {
            // в здании позиция теряется: текущая цель, если недалеко, иначе ближайшая в расширенных радиусах
            let mut c = Vec::new();
            if let Some(cur) = cx.current {
                let st = (cx.status)(cur.id);
                let dc = cur.dist2d(cx.pose.x, cx.pose.y);
                if (st == "remaining" || st == "postponed") && dc <= num(ac, "indoor_target_radius", 70.0)
                    && kinds.is_none_or(|k| k.contains(&glossary::group_of(cur.type_id).as_str()))
                {
                    c.push((dc, cur));
                }
            }
            if c.is_empty() {
                c = kinds.map(|k| self.indoor_candidates(cx, Some(k))).filter(|v| !v.is_empty()).unwrap_or_default();
            }
            if c.is_empty() {
                c = self.indoor_candidates(cx, None);
            }
            c
        } else {
            let c = kinds.map(|k| self.candidates(cx, None, Some(k))).unwrap_or_default();
            if c.is_empty() { self.candidates(cx, None, None) } else { c }
        };
        cands.first().copied()
    }
}
