//! Те же проверки, что tests/test_core.py и tests/test_features.py в Python-версии.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Once;

use svinoponos::config::{self, Config, Region};
use svinoponos::markers::{self, Filter, Marker, Types};
use svinoponos::navigation::{PlayerPose, Router, bearing, relative_angle, shortest_turn};
use svinoponos::planner::{LAYER_PENALTY, plan_route, prune_surplus};
use svinoponos::profile::Profile;
use svinoponos::{exploration, glossary};

static INIT: Once = Once::new();

fn home() -> PathBuf {
    INIT.call_once(|| {
        let d = std::env::temp_dir().join(format!("svinoponos-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        // SAFETY: вызывается один раз до любых обращений к окружению из тестов
        unsafe { std::env::set_var("SVINOPONOS_HOME", &d) };
    });
    PathBuf::from(std::env::var("SVINOPONOS_HOME").unwrap())
}

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

/// Старая выгрузка трекера markers_cleaned.csv (из версии на Python) в репозиторий не входит:
/// положите её в корень проекта, чтобы проверки с ней шли. Без неё они пропускаются.
fn cleaned() -> Option<PathBuf> {
    let p = root().join("markers_cleaned.csv");
    if p.is_file() {
        Some(p)
    } else {
        eprintln!("пропущено: нет {} (старая выгрузка трекера, в репозиторий не входит)", p.display());
        None
    }
}

fn mk(id: i64, x: f64, y: f64) -> Marker {
    Marker::simple(id, x, y, 2, "surface", "verified", "Луг")
}

fn mkl(id: i64, x: f64, y: f64, layer: &str, status: &str) -> Marker {
    Marker::simple(id, x, y, 2, layer, status, "Луг")
}

#[test]
fn region_scaling() {
    let r = Region::new(35, 1044, 175, 36);
    assert_eq!(r.scaled(0, 0, 1920, 1080), (35, 1044, 175, 36));
    assert_eq!(r.scaled(100, 50, 2560, 1440), (147, 1442, 233, 48));
    assert_eq!(r.scaled(0, 0, 2560, 1080).0, 35);
}

#[test]
fn config_roundtrip_and_defaults() {
    let dir = home().join("cfg1");
    std::fs::create_dir_all(&dir).unwrap();
    let mut c = Config::open(dir.join("config.json"));
    c.set_minimap_circle(200.0, 150.0, 70.0).unwrap();
    let c2 = Config::open(c.path.clone());
    assert_eq!(c2.minimap_circle(), (200.0, 150.0, 70.0));
    let (reg, gx, gy, r) = c2.minimap_capture();
    assert_eq!((gx, gy, r), (88.0, 88.0, 70.0));
    assert_eq!(reg.w, 176);
    assert!(c2.presets().iter().any(|(n, _)| n == config::EFFICIENT));
    assert_eq!(c2.nav()["route_mode"], "plan");
    assert_eq!(c2.data["marker_style"]["mode"], "circles");
    // старый файл без новых ключей всё равно загружается и дополняется
    let mut c3 = Config::open(c.path.clone());
    c3.data["presets"].as_object_mut().unwrap().shift_remove(config::EFFICIENT);
    c3.data.as_object_mut().unwrap().shift_remove("marker_style");
    c3.save().unwrap();
    let c4 = Config::open(c.path.clone());
    assert!(c4.presets().iter().any(|(n, _)| n == config::EFFICIENT));
    assert_eq!(c4.data["marker_style"]["mode"], "circles");
}

#[test]
fn config_reads_python_file() {
    // файл, записанный Python-версией: пользовательские значения сохраняются
    let dir = home().join("cfg2");
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join("config.json");
    std::fs::write(&p, r#"{"hotkeys": {"collect": "Ctrl+Shift+K"}, "presets": {"Мой": [2]}, "capture": {"interval_ms": 250}}"#).unwrap();
    let c = Config::open(p);
    assert_eq!(c.data["hotkeys"]["collect"], "Ctrl+Shift+K");
    assert_eq!(c.data["hotkeys"]["startstop"], "Ctrl+Alt+F7");
    assert_eq!(c.data["capture"]["interval_ms"], 40); // старое значение поправлено, как в Python
    let names: Vec<String> = c.presets().into_iter().map(|(n, _)| n).collect();
    assert_eq!(names[0], "Мой");
    assert!(names.contains(&"Сундуки".to_string()));
}

#[test]
fn profile_undo_backup() {
    let dir = home().join("prof");
    let mut p = Profile::open("4000000000", Some(dir.clone())).unwrap();
    assert!(p.set_status(5, "collected", true).unwrap() && p.status(5) == "collected");
    p.set_status(7, "postponed", true).unwrap();
    p.undo();
    assert_eq!(p.status(7), "remaining");
    p.redo();
    assert_eq!(p.status(7), "postponed");
    let b = p.backup().unwrap();
    assert!(b.exists());
    let p2 = Profile::open("4000000000", Some(dir.clone())).unwrap();
    assert_eq!(p2.status(5), "collected");
    assert!(Profile::open("123", Some(dir.clone())).is_err());
    // массовый перенос не понижает взятые
    let mut p3 = Profile::open("4000000000", Some(dir)).unwrap();
    let n = p3.apply_many(&[(5, "postponed".into()), (9, "collected".into())], "test").unwrap();
    assert_eq!(n, 1);
    assert_eq!(p3.status(5), "collected");
}

#[test]
fn profile_reads_python_file() {
    let dir = home().join("prof_py");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("4000000001.json"), r#"{"format": "svinoponos-clone/1", "uid": "4000000001",
        "states": {"12": "collected", "13": "remaining", "14": "bogus", "15": "review"},
        "history": [{"id": 12, "from": "remaining", "to": "collected", "at": "2026-12-19T10:00:00"}],
        "settings": {"x": 1}}"#).unwrap();
    let p = Profile::open("4000000001", Some(dir)).unwrap();
    assert_eq!(p.status(12), "collected");
    assert_eq!(p.status(13), "remaining");
    assert_eq!(p.status(14), "remaining");
    assert_eq!(p.status(15), "review");
    assert_eq!(p.history.len(), 1);
    assert_eq!(p.settings["x"], 1);
}

#[test]
fn router_hold_and_lock() {
    let (a, b) = (mk(1, 0.0, 0.0), mk(2, 100.0, 0.0));
    let ab = [a.clone(), b.clone()];
    let none = HashSet::new();
    let mut r = Router::new(Some(150.0));
    assert_eq!(r.pick(&ab, Some(&PlayerPose::at(10.0, 0.0)), &none).unwrap().id, 1);
    assert_eq!(r.pick(&ab, Some(&PlayerPose::at(90.0, 0.0)), &none).unwrap().id, 1);
    assert_eq!(r.pick(&ab, Some(&PlayerPose::at(200.0, 0.0)), &none).unwrap().id, 2);
    r.lock(Some(a.clone()));
    assert_eq!(r.pick(&ab, Some(&PlayerPose::at(100.0, 0.0)), &none).unwrap().id, 1);
    let post1: HashSet<i64> = [1].into();
    assert_eq!(r.pick(&ab, Some(&PlayerPose::at(10.0, 0.0)), &post1).unwrap().id, 1);
    r.unlock();
    assert_eq!(r.pick(&ab, Some(&PlayerPose::at(10.0, 0.0)), &post1).unwrap().id, 2);
}

#[test]
fn router_follows_plan_not_nearest() {
    let (a, b, c) = (mk(1, 0.0, 0.0), mk(2, 1000.0, 0.0), mk(3, 10.0, 0.0));
    let none = HashSet::new();
    let pose = PlayerPose::at(5.0, 0.0);
    let mut r = Router::new(Some(150.0));
    r.mode = "plan".into();
    r.set_plan(&[a.clone(), b.clone(), c.clone()]);
    assert_eq!(r.pick(&[a.clone(), b.clone(), c.clone()], Some(&pose), &none).unwrap().id, 1);
    assert_eq!(r.pick(&[b.clone(), c.clone()], Some(&pose), &none).unwrap().id, 2);
    assert_eq!(r.pick(&[b.clone(), c.clone()], Some(&pose), &[2].into()).unwrap().id, 3);
    let all = [a.clone(), b.clone(), c.clone()];
    let q: Vec<i64> = r.queue(&all, Some(&pose), &none, 200).iter().map(|m| m.id).collect();
    assert_eq!(q, vec![1, 2, 3]);
    r.mode = "nearest".into();
    assert_eq!(r.pick(&[b.clone(), c.clone()], Some(&pose), &none).unwrap().id, 3);
    r.mode = "plan".into();
    let d = mk(4, 7.0, 0.0);
    assert_eq!(r.pick(&[d, b], Some(&pose), &none).unwrap().id, 2);
}

#[test]
fn angles() {
    assert_eq!(bearing(0.0, 0.0, 0.0, -10.0), 0.0);
    assert_eq!(bearing(0.0, 0.0, 10.0, 0.0), 90.0);
    assert_eq!(bearing(0.0, 0.0, 0.0, 10.0), 180.0);
    assert_eq!(relative_angle(90.0, Some(90.0)), 0.0);
    assert_eq!(relative_angle(10.0, Some(350.0)), 20.0);
    assert_eq!(shortest_turn(350.0, 10.0), 20.0);
    assert_eq!(shortest_turn(10.0, 350.0), -20.0);
}

#[test]
fn glossary_names() {
    assert_eq!(glossary::district_ru("Луг"), "Мэдоу");
    assert_eq!(glossary::district_ru("Boutique"), "Модный квартал");
    assert_eq!(glossary::type_ru("Fine Chest", ""), "Изысканный сундук");
    assert_eq!(glossary::group_of(2), "chest");
    assert_eq!(glossary::group_of(99999), "other");
}

#[test]
fn hint_and_code() {
    assert_eq!(markers::clean_hint("{'en': 'Safe', 'ru': 'Сейф'}"), "Сейф");
    assert_eq!(markers::clean_hint("{'en': 'Window, 2468'}"), "Window, 2468");
    assert_eq!(markers::extract_code("door code 1234 here", 2).as_deref(), Some("1234"));
    assert_eq!(markers::extract_code("Window ..., 2468", 5).as_deref(), Some("2468"));
    assert_eq!(markers::extract_code("Window ..., 2468", 2), None);
}

#[test]
fn real_base() {
    let Some(cleaned) = cleaned() else { return };
    let (ms, w) = markers::load_markers(&cleaned).unwrap();
    assert!(ms.len() > 1000 && w.is_empty(), "{} {:?}", ms.len(), &w[..w.len().min(3)]);
    let f = Filter { types: Types::Only([1, 2, 3, 4, 16].into()), layer: Some("sewer".into()), ..Default::default() };
    let chests = markers::filter_markers(&ms, &f);
    assert!(!chests.is_empty() && chests.iter().all(|m| m.layer == "sewer"));
}

// ---------------------------------------------------------------- планировщик

struct Lcg(u64);
impl Lcg {
    fn f(&mut self, hi: f64) -> f64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64 * hi
    }
}

fn path_len(order: &[Marker], start: Option<(f64, f64)>) -> f64 {
    let mut pts: Vec<(f64, f64)> = start.into_iter().collect();
    pts.extend(order.iter().map(|m| (m.x, m.y)));
    pts.windows(2).map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1)).sum()
}

fn permutations(v: &mut Vec<Marker>, k: usize, start: (f64, f64), best: &mut f64) {
    if k == v.len() {
        *best = best.min(path_len(v, Some(start)));
        return;
    }
    for i in k..v.len() {
        v.swap(k, i);
        permutations(v, k + 1, start, best);
        v.swap(k, i);
    }
}

#[test]
fn plan_matches_bruteforce_on_small_sets() {
    let mut rnd = Lcg(7);
    for _ in 0..6 {
        let mut ms: Vec<Marker> = (1..8).map(|i| mk(i, rnd.f(1000.0), rnd.f(1000.0))).collect();
        let start = (rnd.f(1000.0), rnd.f(1000.0));
        let mut best = f64::INFINITY;
        permutations(&mut ms, 0, start, &mut best);
        let got = path_len(&plan_route(&ms, Some(start), "surface", LAYER_PENALTY, 4.0).order, Some(start));
        assert!(got <= best * 1.03 + 1e-6, "{got} {best}");
    }
}

#[test]
fn plan_covers_every_point_once_and_beats_greedy() {
    let mut rnd = Lcg(3);
    let ms: Vec<Marker> = (1..400).map(|i| mk(i, rnd.f(6000.0), rnd.f(4000.0))).collect();
    let plan = plan_route(&ms, Some((3000.0, 2000.0)), "surface", LAYER_PENALTY, 2.0);
    let mut ids: Vec<i64> = plan.order.iter().map(|m| m.id).collect();
    ids.sort();
    assert_eq!(ids, (1..400).collect::<Vec<_>>());
    assert!(plan.length <= plan.greedy_length + 1e-6 && plan.saving() > 0.05);
    assert!(plan.seconds < 5.0);
}

#[test]
fn plan_edge_cases() {
    assert!(plan_route(&[], None, "surface", LAYER_PENALTY, 4.0).order.is_empty());
    let one = plan_route(&[mk(1, 5.0, 5.0)], None, "surface", LAYER_PENALTY, 4.0);
    assert_eq!(one.order.iter().map(|m| m.id).collect::<Vec<_>>(), vec![1]);
    let line: Vec<Marker> = [5, 1, 4, 2, 3].iter().map(|&i| mk(i, i as f64 * 100.0, 0.0)).collect();
    let got: Vec<i64> = plan_route(&line, None, "surface", LAYER_PENALTY, 4.0).order.iter().map(|m| m.id).collect();
    assert!(got == vec![1, 2, 3, 4, 5] || got == vec![5, 4, 3, 2, 1], "{got:?}");
}

#[test]
fn plan_keeps_layers_together() {
    let ms: Vec<Marker> = (1..11)
        .map(|i| mkl(i, i as f64 * 10.0, 0.0, if i % 2 == 1 { "sewer" } else { "surface" }, "verified"))
        .collect();
    let order = plan_route(&ms, Some((0.0, 0.0)), "surface", LAYER_PENALTY, 4.0).order;
    let switches = order.windows(2).filter(|w| w[0].layer != w[1].layer).count();
    assert!(switches <= 1);
}

#[test]
fn prune_surplus_prefers_trusted_and_close() {
    let c = vec![mkl(1, 0.0, 0.0, "surface", "verified"), mkl(2, 10.0, 0.0, "surface", "verified"),
                 mkl(3, 5000.0, 0.0, "surface", "verified"), mkl(4, 5.0, 5.0, "surface", "disputed")];
    let kept: HashSet<i64> = prune_surplus(&c, 2).iter().map(|m| m.id).collect();
    assert_eq!(kept, [1, 2].into());
    assert!(prune_surplus(&c, 0).is_empty());
    assert_eq!(prune_surplus(&c, 10).len(), 4);
}

#[test]
fn quota_active_drops_points_the_game_does_not_ask_for() {
    home();
    let (ms, _) = markers::load_markers(&root().join("rust").join("data").join("bundled").join("markers_merged.csv")).unwrap();
    let f = Filter {
        types: Types::Only(config::FULL_TYPES.into_iter().collect()),
        statuses: Some(["verified", "community", "waiting", "site"].map(String::from).into()),
        ..Default::default()
    };
    let pool: Vec<Marker> = markers::filter_markers(&ms, &f).into_iter().cloned().collect();
    let need = exploration::quota_active(&ms, |_| "remaining".into(), glossary::district_en, &pool);
    assert!(!need.is_empty() && need.len() <= pool.len());
    let data = exploration::load();
    let total = data.iter().find(|(k, _)| k == "basic-chest").unwrap().1.per_district["Riverside"] as usize;
    let group: Vec<&Marker> = pool.iter().filter(|m| m.type_id == 2 && glossary::district_en(&m.district) == "Riverside").collect();
    assert!(group.len() >= total);
    let done: HashSet<i64> = group[..total].iter().map(|m| m.id).collect();
    let st = |i: i64| if done.contains(&i) { "collected".to_string() } else { "remaining".to_string() };
    let active: Vec<Marker> = pool.iter().filter(|m| st(m.id) == "remaining").cloned().collect();
    let left = exploration::quota_active(&ms, st, glossary::district_en, &active);
    assert!(!left.iter().any(|m| m.type_id == 2 && glossary::district_en(&m.district) == "Riverside"));
}

// ---------------------------------------------------------------- дубли базы (docs/duplicates_report.md)

fn src_marker(id: i64, x: f64, y: f64, t: i64, layer: &str, srcs: &str) -> Marker {
    let mut m = Marker::simple(id, x, y, t, layer, if srcs.contains("tracker") { "verified" } else { "site" }, "Луг");
    m.extra.insert("sources".into(), srcs.into());
    if !srcs.contains("tracker") && !srcs.contains("wiki") {
        m.note = "слой не указан в источнике".into();
    }
    m
}

#[test]
fn dedupe_rules() {
    let ms = vec![
        // трекер + сайты в 5 ед. — один противник
        src_marker(10, 100.0, 100.0, 15, "surface", "tracker"),
        src_marker(4000, 104.0, 103.0, 15, "surface", "silverpalace.gg;wiki"),
        // одна и та же точка у обоих: общий источник wiki — значит, wiki сама перечисляет две точки
        src_marker(11, 300.0, 300.0, 3, "sewer", "tracker;wiki"),
        src_marker(4001, 305.0, 300.0, 3, "surface", "silverpalace.gg;wiki"),
        // разные типы рядом — не трогаем
        src_marker(12, 500.0, 500.0, 2, "surface", "tracker"),
        src_marker(4002, 500.5, 500.0, 3, "surface", "silverpalace.gg;wiki"),
        // разный слой: вики знает слой — не склеиваем; только gg (слоя нет) — склеиваем
        src_marker(13, 700.0, 700.0, 12, "sewer", "tracker"),
        src_marker(4003, 703.0, 700.0, 12, "surface", "wiki"),
        src_marker(14, 900.0, 900.0, 50, "sewer", "tracker"),
        src_marker(4004, 903.0, 900.0, 50, "surface", "silverpalace.gg"),
        // два трекера и два сайта в ряд: пары один-к-одному с минимальной суммой
        src_marker(20, 1046.0, 703.4, 2, "surface", "tracker"),
        src_marker(21, 1053.5, 702.9, 2, "surface", "tracker"),
        src_marker(4005, 1049.0, 703.0, 2, "surface", "silverpalace.gg;wiki"),
        src_marker(4006, 1043.1, 704.8, 2, "surface", "silverpalace.gg;wiki"),
        // сундук «на одном месте» дважды (обе записи с сайтов)
        src_marker(30, 1500.0, 1500.0, 3, "surface", "tracker;silverpalace.gg;wiki"),
        src_marker(4007, 1500.0, 1500.5, 3, "surface", "silverpalace.gg;wiki"),
    ];
    let (out, pairs) = markers::dedupe(ms);
    let ids: HashSet<i64> = out.iter().map(|m| m.id).collect();
    let mut p = pairs.clone();
    p.sort();
    assert_eq!(p, vec![(10, 4000), (14, 4004), (20, 4006), (21, 4005), (30, 4007)]);
    for keep in [11, 4001, 12, 4002, 13, 4003] {
        assert!(ids.contains(&keep), "#{keep} не должен склеиваться");
    }
    let m10 = out.iter().find(|m| m.id == 10).unwrap();
    assert_eq!(m10.extra["sources"], "tracker;silverpalace.gg;wiki");
    assert_eq!((m10.x, m10.status.as_str()), (100.0, "verified"));
    assert_eq!(out.iter().find(|m| m.id == 14).unwrap().layer, "sewer");
}

#[test]
fn dedupe_real_base() {
    let (raw, _) = markers::load_markers_raw(&root().join("rust").join("data").join("bundled").join("markers_merged.csv")).unwrap();
    let (ms, pairs) = markers::dedupe(raw);
    let al = markers::alias_map(&pairs);
    // пары «трекер + сайты» и «на одном месте»: 1662 -> 1566 записей (база 2.1.5)
    assert_eq!((pairs.len(), ms.len()), (96, 1566));
    let ids: HashSet<i64> = ms.iter().map(|m| m.id).collect();
    // реальные пары из базы: (оставлен, убран)
    for (kept, dropped) in [(3717, 4128), (2521, 4167), (3389, 4125), (2398, 4159), (2821, 4201), (3034, 3764),
                            (3193, 3763), (3712, 4163), (1930, 4196), (2038, 4158), (2946, 4185), (2843, 3790), (2844, 3787), (2575, 3777), (3782, 4269), (3783, 4270)] {
        assert!(ids.contains(&kept) && !ids.contains(&dropped), "#{kept} / #{dropped}");
        assert_eq!(al.get(&dropped), Some(&kept));
    }
    // настоящие соседи остаются: обычный и богатый сундук в 0.9 ед., разные слухи на одном месте,
    // две разные точки спинотрода, сундуки на разных слоях, которые вики перечисляет отдельно
    for keep in [3768, 3769, 3880, 3881, 2271, 4174, 2593, 3793, 3347, 4249] {
        assert!(ids.contains(&keep), "#{keep}");
    }
    // слой берётся у записи, где он известен: два богатых сундука канализации (вики: этаж канализации)
    let m = ms.iter().find(|m| m.id == 3782).unwrap();
    assert_eq!((m.layer.as_str(), m.type_id), ("sewer", 3));
    let m = ms.iter().find(|m| m.id == 3717).unwrap();
    assert_eq!((m.extra["gg_id"].as_str(), m.extra["sources"].as_str()), ("t11210901", "tracker;silverpalace.gg;wiki"));
    // счётчики silverpalace.life/database/exploration: после склейки совпадают
    let count = |t: i64| ms.iter().filter(|m| m.type_id == t).count();
    assert_eq!(count(15), 13); // противники: было 17, у life 12 (ещё одна пара дальше 16 ед.)
    assert_eq!(count(10), 34); // отключение сети: было 42, у life 34
    assert_eq!(count(53), 7); // реставрация руин: было 10, у life 7
    assert_eq!(count(50), 6); // коллективные кошмары: было 10, у life 6
    assert_eq!(count(102), 129); // слухи не трогаем: 129 = life
    assert_eq!(count(5), 34); // сейфы: было 47, у life 30 (13 пар с тем же кодом сейфа)
    // отметки убранных id не теряются
    let st = |id: i64| if id == 4128 { "collected".to_string() } else if id == 3790 { "postponed".into() } else { "remaining".into() };
    let mut ch = markers::carry_statuses(&al, st);
    ch.sort();
    assert_eq!(ch, vec![(2843, "postponed".to_string()), (3717, "collected".to_string())]);
    // старая база без колонки sources не меняется
    let Some(cleaned) = cleaned() else { return };
    let (clean, w) = markers::load_markers_raw(&cleaned).unwrap();
    let n = clean.len();
    assert!(w.is_empty() && markers::dedupe(clean).1.is_empty() && n == 1034);
}

#[test]
fn arrow_look_config_roundtrip_and_legacy() {
    use svinoponos::ui::overlay::{ArrowLook, ArrowStyle};
    // старые настройки «сверху + 120 px» — центр стрелки 120 + 32 px от верха при 1080p
    let old = serde_json::json!({"enabled": true, "anchor": "top", "offset_y": 120, "opacity": 0.92});
    let l = ArrowLook::from_cfg(&old);
    assert_eq!(l.style, ArrowStyle::Full);
    assert!((l.pos.1 - 152.0 / 1080.0).abs() < 1e-3, "{:?}", l.pos);
    assert_eq!(l.size(), egui::vec2(320.0, 64.0));
    // новые: стиль, цвет, размер, место
    let mut cfg = serde_json::json!({});
    let mut n = l;
    n.style = ArrowStyle::Chevron;
    n.scale = 1.5;
    n.color = egui::Color32::from_rgb(80, 220, 140);
    n.pos = (0.5, 0.36);
    n.write(&mut cfg);
    let back = ArrowLook::from_cfg(&cfg);
    assert_eq!(back.style, ArrowStyle::Chevron);
    assert_eq!(back.color, egui::Color32::from_rgb(80, 220, 140));
    assert!((back.scale - 1.5).abs() < 1e-6 && (back.pos.1 - 0.36).abs() < 1e-6);
    assert_eq!(cfg["color"], "#50dc8c");
}

#[test]
fn bundled_data_unpacks_on_a_new_computer() {
    // пустая папка приложения (как на новом компьютере): точки и карта берутся из exe
    let home = home();
    let _ = std::fs::remove_file(home.join("markers_merged.csv"));
    let _ = std::fs::remove_dir_all(home.join("map"));
    let done = svinoponos::paths::ensure_bundled_data();
    assert!(home.join("markers_merged.csv").is_file(), "{done:?}");
    assert_eq!(std::fs::read_dir(home.join("map")).unwrap().count(), 24);
    let (m, _) = svinoponos::markers::load_markers(&home.join("markers_merged.csv")).unwrap();
    assert!(m.len() > 1200, "{}", m.len());
    // второй запуск ничего не перезаписывает
    assert!(svinoponos::paths::ensure_bundled_data().is_empty());
}
