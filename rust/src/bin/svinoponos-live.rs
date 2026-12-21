//! Проверка в игре без интерфейса: читает экран, как будущая программа, и пишет в консоль и журнал
//! (svinoponos_rust.log), что увидела: UID, позицию, курс, награды и какую точку отметила бы.
//!   svinoponos-live            — только наблюдает, профиль не меняет (можно запускать рядом с Python-версией)
//!   svinoponos-live --write    — ещё и ставит отметки в профиль (закройте Python-версию, чтобы не спорить за файл)

use std::collections::HashSet;
use std::time::Instant;

use svinoponos::autocollect::{AutoCollector, Context, Decision};
use svinoponos::config::Config;
use svinoponos::locator::{Geometry, Locator, Reference};
use svinoponos::markers::{self, Filter, Types};
use svinoponos::navigation::{PlayerPose, Router};
use svinoponos::profile::Profile;
use svinoponos::worker::{Event, Worker};
use svinoponos::{glossary, hotkeys, paths, perf, winapi};

fn say(line: &str) {
    println!("{} {line}", chrono::Local::now().format("%H:%M:%S%.3f"));
    perf::log(line);
}

fn main() {
    let write = std::env::args().any(|a| a == "--write");
    winapi::set_dpi_awareness();
    winapi::lower_process_priority();
    let cfg = Config::open_default();
    say(&format!("SvinoPonos RUST — проверка в игре ({})", if write { "отметки пишутся в профиль" } else { "только наблюдение" }));

    let _ = paths::ensure_bundled_data();
    let Some(csv) = paths::find_data_file("markers_merged.csv") else {
        say("[FAIL] не найдена база точек markers_merged.csv");
        return;
    };
    let (ms, _) = markers::load_markers(&csv).unwrap_or_default();
    say(&format!("[OK] точек: {} ({})", ms.len(), csv.display()));

    let tiles = [paths::map_tiles_dir(), std::env::current_dir().unwrap_or_default().join("data").join("map")]
        .into_iter()
        .find(|d| d.join("0_0.webp").is_file() || d.join("0_0.png").is_file())
        .unwrap_or_else(paths::map_tiles_dir);
    let t = Instant::now();
    let reference = match Reference::load(&tiles) {
        Ok(r) => r,
        Err(e) => {
            say(&format!("[FAIL] эталонная карта: {e}"));
            return;
        }
    };
    say(&format!("[OK] эталонная карта за {:.0} мс ({})", t.elapsed().as_secs_f64() * 1000.0, tiles.display()));
    let mut worker = Worker::start(cfg.data.clone(), Locator::new(reference, Geometry::default()));

    let eff = hotkeys::effective(&cfg.data["hotkeys"]);
    let (hk_tx, hk_rx) = std::sync::mpsc::channel::<i32>();
    let listener = winapi::HotkeyListener::start(eff.iter().map(|(k, v)| (hotkeys::hk_id(k), v.clone())).collect(), move |id| {
        let _ = hk_tx.send(id);
    });
    say(&format!("[OK] горячие клавиши: {} (опросом {})", eff.iter().map(|(_, v)| hotkeys::display(v)).collect::<Vec<_>>().join(", "),
                 listener.polled.len()));

    // маршрут для «текущей цели» (нужен автоотметке в помещениях)
    let types = cfg.presets().into_iter().find(|(n, _)| Some(n.as_str()) == cfg.nav()["preset"].as_str()).and_then(|(_, t)| t);
    let filt = Filter {
        types: Types::from_preset(types.map(|s| s.into_iter().collect::<Vec<_>>()).as_deref()),
        statuses: Some(["verified", "community", "waiting", "site"].map(String::from).into()),
        ..Default::default()
    };
    let mut router = Router::new(Some(150.0));
    let mut profile: Option<Profile> = None;
    let mut pose: Option<PlayerPose> = None;
    let mut last_fix = Instant::now();
    let mut auto = AutoCollector::default();
    let mut last_pose_log = Instant::now();

    say("Переключитесь в игру. Закройте это окно, чтобы остановить.");
    loop {
        while let Ok(id) = hk_rx.try_recv() {
            let name = hotkeys::by_id(id).map_or("?", |c| c.title);
            say(&format!("Клавиша: «{name}»"));
        }
        let ev = match worker.events.recv_timeout(std::time::Duration::from_millis(50)) {
            Ok(e) => e,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
            Err(_) => break,
        };
        match ev {
            Event::Focus(w) => say(&match w {
                Some(w) => format!("Игра в фокусе: {}×{}", w.w, w.h),
                None => "Пауза: игра не в фокусе".into(),
            }),
            Event::Uid(u) => {
                say(&format!("UID: {u}"));
                profile = Profile::open(&u, None).ok();
            }
            Event::UidUnreadable => {}
            Event::Pose(p, score) => {
                // каждые 250 мс — в журнал (для сверки с записью экрана по времени), в консоль — только заметные сдвиги
                if p.source == "fullmap" {
                    say(&format!("Позиция с экрана карты: {:.0}, {:.0} (совпадение {score:.2})", p.x, p.y));
                    perf::log(&format!("pose {:.1} {:.1} {:.1} {score:.3} fullmap", p.x, p.y, p.heading.unwrap_or(-1.0)));
                } else if last_pose_log.elapsed().as_millis() >= 250 {
                    last_pose_log = Instant::now();
                    perf::log(&format!("pose {:.1} {:.1} {:.1} {score:.3}", p.x, p.y, p.heading.unwrap_or(-1.0)));
                }
                if p.source != "fullmap" && pose.as_ref().is_none_or(|q| (q.x - p.x).hypot(q.y - p.y) > 30.0) {
                    say(&format!("Позиция: {:.0}, {:.0}, камера {:.0}° (совпадение {score:.2})", p.x, p.y, p.heading.unwrap_or(0.0)));
                }
                pose = Some(p);
                last_fix = Instant::now();
            }
            Event::Heading(h) => {
                if let Some(p) = pose.as_mut() {
                    p.heading = Some(h);
                }
            }
            Event::MinimapVisible(v) => say(if v { "Мини-карта видна" } else { "Мини-карты не видно (карта или меню)" }),
            Event::State(code, text) if code != "tracking" && code != "no_pose" => say(&text),
            Event::State(..) => {}
            Event::Perf(line) => println!("{line}"),
            Event::Reward { lines, detected, read } => {
                let Some(p) = pose.clone() else {
                    say(&format!("Награда {lines:?}, но позиции ещё нет"));
                    continue;
                };
                let st = |id: i64| profile.as_ref().map_or("remaining".to_string(), |pr| pr.status(id).to_string());
                let active: Vec<_> = markers::filter_markers(&ms, &filt).into_iter().filter(|m| st(m.id) == "remaining").cloned().collect();
                let current = router.pick(&active, Some(&p), &HashSet::new());
                let cx = Context { markers: &ms, status: &st, pose: &p, fix_age: last_fix.elapsed().as_secs_f64(), cfg: &cfg.data, current: current.as_ref() };
                let decision = auto.decide(&cx, &lines);
                let lag = format!("задержка: уведомление→OCR {:.0} мс, →решение {:.0} мс",
                                  (read - detected).as_secs_f64() * 1000.0, detected.elapsed().as_secs_f64() * 1000.0);
                match decision {
                    Decision::Mark { id, distance, indoor } => {
                        let m = ms.iter().find(|m| m.id == id).unwrap();
                        say(&format!("Автоотметка #{id} {} ({distance:.0} ед., {}) по уведомлению {lines:?} · {lag}",
                                     glossary::type_ru(&m.type_en, &m.type_ru), if indoor { "в здании" } else { "на улице" }));
                        if write {
                            if let Some(pr) = profile.as_mut() {
                                let _ = pr.set_status(id, "collected", true);
                            }
                        }
                    }
                    Decision::Skip(why) => say(&format!("Награда {lines:?}: {why} · {lag}")),
                }
            }
        }
    }
    worker.stop();
}
