//! Проверка ядра из консоли:
//!   svinoponos-core stats <markers.csv>          — сводка по базе (как python -m svinoponos.markers)
//!   svinoponos-core plan  <markers.csv> [секунды] — план «Эффективного способа» и сколько он считался
//!   svinoponos-core import <markers.csv> <markers.json трекера> <итог.csv> — сведение базы с трекером

use std::collections::HashSet;
use std::path::PathBuf;

use svinoponos::config::{Config, EFFICIENT, FULL_TYPES};
use svinoponos::markers::{self, Filter, Types};
use svinoponos::{exploration, glossary, planner};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let cmd = args.get(1).map(String::as_str).unwrap_or("stats");
    let path = PathBuf::from(args.get(2).map(String::as_str).unwrap_or("data/markers_merged.csv"));
    let t = std::time::Instant::now();
    let (ms, warns) = match markers::load_markers(&path) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };
    let load_ms = t.elapsed().as_secs_f64() * 1000.0;
    match cmd {
        "stats" => {
            println!("Маркеров: {}, предупреждений: {}, загрузка {:.1} мс", ms.len(), warns.len(), load_ms);
            let mut st: Vec<(String, usize)> = Vec::new();
            for m in &ms {
                match st.iter_mut().find(|(s, _)| *s == m.status) {
                    Some(e) => e.1 += 1,
                    None => st.push((m.status.clone(), 1)),
                }
            }
            println!("Статусы: {st:?}");
            println!("Канализация: {}", ms.iter().filter(|m| m.layer == "sewer").count());
            println!("С кодом: {}", ms.iter().filter(|m| m.code.is_some()).count());
            let cfg = Config::open(std::env::temp_dir().join("svinoponos-core-config.json"));
            for (name, ids) in cfg.presets() {
                let f = Filter { types: Types::from_preset(ids.map(|s| s.into_iter().collect::<Vec<_>>()).as_deref()), ..Default::default() };
                println!("Маршрут «{name}»: {}", markers::filter_markers(&ms, &f).len());
            }
        }
        "plan" => {
            let budget: f64 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(3.0);
            let f = Filter {
                types: Types::Only(FULL_TYPES.into_iter().collect()),
                statuses: Some(["verified", "community", "waiting", "site"].map(String::from).into()),
                ..Default::default()
            };
            let pool: Vec<_> = markers::filter_markers(&ms, &f).into_iter().cloned().collect();
            let t = std::time::Instant::now();
            let need = exploration::quota_active(&ms, |_| "remaining".into(), glossary::district_en, &pool);
            let quota_ms = t.elapsed().as_secs_f64() * 1000.0;
            let plan = planner::plan_route(&need, None, "surface", planner::LAYER_PENALTY, budget);
            let _ = HashSet::<i64>::new();
            println!("«{EFFICIENT}»: в пуле {}, нужно {} (отбор {:.1} мс)", pool.len(), need.len(), quota_ms);
            println!("План: {} точек, путь {:.0} ед. (к ближайшей {:.0}, −{:.0}%), {:.2} с",
                     plan.order.len(), plan.length, plan.greedy_length, plan.saving() * 100.0, plan.seconds);
        }
        "import" => {
            // svinoponos-core import <база.csv> <markers.json трекера> <итог.csv>
            // сведение с сохранённым файлом трекера (и тем, что есть в кэше браузеров); пропавшие с трекера
            // помечаются статусом и уходят в маршрут «Неподтверждённые»
            let (Some(tracker), Some(out)) = (args.get(3), args.get(4)) else {
                eprintln!("svinoponos-core import <база.csv> <markers.json> <итог.csv>");
                std::process::exit(2);
            };
            let out = PathBuf::from(out);
            let opts = svinoponos::importer::Options {
                tracker_file: Some(PathBuf::from(tracker)),
                mark_removed_on_tracker: true,
                report_file: Some(out.with_extension("report.txt")),
                ..Default::default()
            };
            match svinoponos::importer::update_with(&path, &out, &opts) {
                Ok(rep) => {
                    for l in &rep.lines {
                        println!("{l}");
                    }
                }
                Err(e) => {
                    eprintln!("{e}");
                    std::process::exit(1);
                }
            }
        }
        _ => eprintln!("команды: stats | plan | import"),
    }
}
