//! Чтение экрана без Windows: разбор горячих клавиш, UID, строк наград, детектор новых уведомлений, OCR.

use std::path::PathBuf;

use svinoponos::collect::{ChangeGate, reward_groups, reward_lines};
use svinoponos::frame::Frame;
use svinoponos::hotkeys::{self, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, combo_active, normalize, parse_hotkey};
use svinoponos::ocr::{self, Ocr, parse_uid};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

fn v(s: &[&str]) -> Vec<String> {
    s.iter().map(|x| x.to_string()).collect()
}

#[test]
fn hotkeys_normalize_and_parse() {
    assert_eq!(normalize("ctrl+alt+f8").unwrap(), "Ctrl+Alt+F8");
    assert_eq!(normalize("Alt+Ctrl+F8").unwrap(), "Ctrl+Alt+F8");
    assert_eq!(normalize("Ctrl+Alt+Ins").unwrap(), "Ctrl+Alt+Insert");
    assert_eq!(normalize("Meta+Shift+PgUp").unwrap(), "Shift+Win+PageUp");
    assert!(hotkeys::is_bare("F9") && !hotkeys::is_bare("Ctrl+F9"));
    assert_eq!(normalize("k").unwrap(), "K");
    assert_eq!(normalize("`").unwrap(), "`");
    assert_eq!(normalize("mouse4").unwrap(), "Mouse4");
    assert_eq!(normalize("XButton2").unwrap(), "Mouse5");
    assert_eq!(normalize("ctrl+middle").unwrap(), "Ctrl+MouseMiddle");
    assert_eq!(normalize("shift+num5").unwrap(), "Shift+Num5");
    for bad in ["", "Ctrl+Alt", "Ctrl+Alt+Q+W", "Ctrl+Alt+Foo", "Ctrl", "Shift+Alt+Win", "F25"] {
        assert!(normalize(bad).is_err(), "{bad}");
    }
    assert_eq!(parse_hotkey("Ctrl+Alt+F8").unwrap(), (MOD_NOREPEAT | MOD_CONTROL | MOD_ALT, 0x77));
    assert_eq!(parse_hotkey("Mouse4").unwrap().1, 0x05);
    assert_eq!(parse_hotkey(&normalize("Shift+Num5").unwrap()).unwrap(), (MOD_NOREPEAT | MOD_SHIFT, 0x65));
    assert!(hotkeys::display("Mouse5").starts_with("Mouse5 ("));
    // старый конфиг с повтором: второй получает своё стандартное сочетание
    let eff = hotkeys::effective(&serde_json::json!({"collect": "K", "postpone": "k", "review": "Ctrl+Bad"}));
    assert_eq!(eff[0], ("collect".to_string(), "K".to_string()));
    assert_eq!(eff[1].1, "Ctrl+Alt+F9");
    assert_eq!(eff[2].1, "Ctrl+Alt+F10");
}

#[test]
fn combo_exact_modifiers() {
    let (f8, ctrl, shift) = (0x77, 0x11, 0x10);
    assert!(combo_active(MOD_NOREPEAT, f8, |k| k == f8));
    assert!(!combo_active(MOD_NOREPEAT, f8, |k| k == f8 || k == ctrl));
    assert!(combo_active(MOD_NOREPEAT | MOD_CONTROL, f8, |k| k == f8 || k == ctrl));
    assert!(!combo_active(MOD_NOREPEAT | MOD_SHIFT, f8, |k| k == shift));
}

#[test]
fn uid_parse() {
    assert_eq!(parse_uid("UID:4000000000").as_deref(), Some("4000000000"));
    assert_eq!(parse_uid("UlD:40OO000000 71ms").as_deref(), Some("4000000000"));
    assert_eq!(parse_uid("UID:400000000"), None);
    assert_eq!(parse_uid("UID: 4000 000000").as_deref(), Some("4000000000"));
}

#[test]
fn reward_line_filter() {
    assert_eq!(reward_lines(&v(&["x1000", "Найдите 2/5"])), v(&["x1000"]));
    assert_eq!(reward_lines(&v(&["KpucTann peaKTopa x10", "X2000"])), v(&["KpucTann peaKTopa x10", "X2000"]));
    assert!(reward_lines(&v(&["Alt"])).is_empty());
    assert_eq!(reward_groups(&v(&["Посылка x1"])), Some(vec!["mail"]));
    assert_eq!(reward_groups(&v(&["x1000"])), None);
}

#[test]
fn change_gate_finds_new_line() {
    let mut g = ChangeGate::default();
    let dark = Frame::new(560, 400);
    assert!(g.check(0, &dark).is_none()); // первый кадр — только запоминается
    let mut lit = dark.clone();
    for y in 200..230 {
        for x in 100..400 {
            let i = (y * lit.w + x) * 3;
            lit.data[i..i + 3].copy_from_slice(&[240, 230, 210]);
        }
    }
    let (x0, y0, x1, y1) = g.check(0, &lit).expect("новая строка");
    assert!(y0 <= 200 && y1 >= 230 && x0 == 0 && x1 == 560, "{x0} {y0} {x1} {y1}");
    assert!(g.check(0, &lit).is_none()); // ничего не изменилось
}

fn engine() -> Option<Ocr> {
    if ocr::models_dir().is_none() {
        eprintln!("нет моделей — проверка OCR пропущена");
        return None;
    }
    match Ocr::new(2) {
        Ok(o) => Some(o),
        Err(e) => {
            eprintln!("OCR недоступен ({e}) — проверка пропущена");
            None
        }
    }
}

#[test]
fn ocr_reads_uid_and_reward() {
    let Some(ocr) = engine() else { return };
    let shot = Frame::load(&root().join("docs").join("test_screenshot.png")).unwrap();
    let uid = ocr.read_uid(&shot.crop(35, 1044, 210, 1080)).unwrap();
    // в копии с закрашенным UID строка не читается — это тоже правильный результат
    assert!(uid.as_deref().is_none_or(|u| u.len() == 10 && u.starts_with("4000")), "{uid:?}");
    let strip = Frame::load(&root().join("rust").join("tests").join("data").join("reward_strip.png")).unwrap();
    let lines = ocr.read_reward_strip(&strip).unwrap();
    assert_eq!(reward_lines(&lines).len(), 2, "{lines:?}");
}

// ---------------------------------------------------------------- автоотметка по записи из игры
// Кадры записи (область наград 1360,80 560×850 с основного монитора 1920×1080):
// посылка #115 «отерянная по x1» (22:20:33), тот же вид без уведомления (22:20:36), сундук #1735 (22:20:03–05).

fn rec(name: &str) -> Frame {
    Frame::load(&root().join("rust").join("tests").join("data").join(name)).unwrap()
}

fn blend(a: &Frame, b: &Frame, t: f32) -> Frame {
    let d = a.data.iter().zip(&b.data).map(|(x, y)| (*x as f32 * (1.0 - t) + *y as f32 * t) as u8).collect();
    Frame::from_rgb(a.w, a.h, d)
}

fn decide_at(x: f64, y: f64, lines: &[String]) -> svinoponos::autocollect::Decision {
    use svinoponos::autocollect::{AutoCollector, Context};
    use svinoponos::navigation::PlayerPose;
    let (ms, _) = svinoponos::markers::load_markers(&root().join("rust").join("data").join("bundled").join("markers_merged.csv")).unwrap();
    let cfg = svinoponos::config::defaults();
    let st = |_id: i64| "remaining".to_string();
    let mut pose = PlayerPose::at(x, y);
    pose.source = "minimap".into();
    let cx = Context { markers: &ms, status: &st, pose: &pose, fix_age: 0.1, cfg: &cfg, current: None };
    AutoCollector::default().decide(&cx, lines)
}

#[test]
fn parcel_group_from_truncated_ocr() {
    // название бегущей строкой обрезано, кириллица прочитана латиницей
    for l in ["rePAHHa nOCI X1", "HHanOCbIAKa x1", "lorepa  X1", "OTePa OX1", "OTEP OX1", "orePHHaOx1", "отерянная по x1", "Потерянная посылка x1"] {
        assert_eq!(reward_groups(&v(&[l])), Some(vec!["mail"]), "{l}");
        assert_eq!(reward_lines(&v(&[l])).len(), 1, "{l}");
    }
    assert_eq!(reward_groups(&v(&["x1000", "Ka06o BCeM》,x2", "Repertoire x2"])), None);
    // подсказки управления из записи 21.12 07:51–07:52 — не посылка
    let prompts = ["OcMOTpeTb", "CnewNTbCA", "BoTH B 3aHOC", "BoNTH B 3aHOC", "PbIBOK", "3axBaTNTb", "npN3BaTb", "CKaKyHa", "08.32", "Alt"];
    assert_eq!(reward_groups(&v(&prompts)), None);
}

#[test]
fn parcel_notification_fires_gate_once() {
    // одиночная строка посылки: детектор срабатывает на появлении и потом молчит, хотя строка ещё на экране —
    // поэтому пустое первое чтение надо повторять (worker::RECHECK_AFTER), второго срабатывания не будет
    let (gone, parcel) = (rec("reward_parcel_gone_1797794436163.jpg"), rec("reward_parcel_1797794433553.jpg"));
    let mut g = ChangeGate::default();
    assert!(g.check(0, &gone).is_none());
    let bx = g.check(0, &blend(&gone, &parcel, 0.85)).expect("уведомление посылки не замечено");
    assert!(bx.1 <= 300 && bx.3 >= 350, "{bx:?}");
    assert!(g.check(0, &parcel).is_none(), "строка проявилась до конца, новых ярких точек мало");
    assert!(g.check(0, &parcel).is_none());
    // кадр без уведомления
    let mut g2 = ChangeGate::default();
    assert!(g2.check(0, &gone).is_none() && g2.check(0, &gone).is_none());
}

#[test]
fn parcel_and_chest_from_recording_are_marked() {
    use svinoponos::autocollect::Decision;
    let Some(ocr) = engine() else { return };
    let (gone, parcel) = (rec("reward_parcel_gone_1797794436163.jpg"), rec("reward_parcel_1797794433553.jpg"));
    let mut g = ChangeGate::default();
    g.check(0, &gone);
    let (x0, y0, x1, y1) = g.check(0, &parcel).unwrap();
    let lines = ocr.read_reward_strip(&parcel.crop(x0, y0, x1, y1)).unwrap();
    let rw = reward_lines(&lines);
    assert!(!rw.is_empty(), "{lines:?}");
    assert_eq!(reward_groups(&rw), Some(vec!["mail"]), "{rw:?}");
    match decide_at(4098.9, 1132.2, &rw) {
        Decision::Mark { id, .. } => assert_eq!(id, 115),
        d => panic!("{d:?}"),
    }
    // та же рамка без уведомления — пусто
    let empty = ocr.read_reward_strip(&gone.crop(x0, y0, x1, y1)).unwrap();
    assert!(reward_lines(&empty).is_empty(), "{empty:?}");

    // сундук: рамка как у детектора на появлении списка
    let chest = rec("reward_chest_1797794405182.jpg");
    let mut gc = ChangeGate::default();
    gc.check(0, &rec("reward_chest_before_1797794403221.jpg"));
    let bx = gc.check(0, &blend(&rec("reward_chest_before_1797794403221.jpg"), &chest, 0.5)).unwrap_or((0, 96, 560, 532));
    let lines = ocr.read_reward_strip(&chest.crop(bx.0, bx.1, bx.2, bx.3)).unwrap();
    let rw = reward_lines(&lines);
    assert!(rw.len() >= 2, "{lines:?}");
    assert_eq!(reward_groups(&rw), None, "{rw:?}");
    match decide_at(3954.9, 1146.9, &rw) {
        Decision::Mark { id, .. } => assert_eq!(id, 1735),
        d => panic!("{d:?}"),
    }
}

// Посылка #215, подобрана в полёте (21.12, 03:22:37): фон за уведомлением движется, детектор новых строк
// молчит (это похоже на поворот камеры) — worker тогда читает верх колонки по таймеру (MOTION_SCAN_*).
#[test]
fn parcel_while_flying_is_read_by_motion_scan() {
    use svinoponos::autocollect::Decision;
    let (before, parcel) = (rec("reward_fly_before_1797812555238.jpg"), rec("reward_fly_parcel_1797812557010.jpg"));
    let mut g = ChangeGate::default();
    assert!(g.check(0, &before).is_none());
    assert!(g.check(0, &parcel).is_none(), "в движении детектор не должен давать рамку");
    assert!(g.moving, "кадр должен быть помечен как «сцена движется»");
    let Some(ocr) = engine() else { return };
    let h = parcel.h.min(svinoponos::worker::MOTION_SCAN_H);
    let lines = ocr.read_reward_strip(&parcel.crop(0, 0, parcel.w, h)).unwrap();
    let rw = reward_lines(&lines);
    assert_eq!(reward_groups(&rw), Some(vec!["mail"]), "{lines:?}");
    // позиция, когда уведомление появилось (а не через полсекунды полёта)
    match decide_at(2353.2, 731.5, &rw) {
        Decision::Mark { id, .. } => assert_eq!(id, 215),
        d => panic!("{d:?}"),
    }
}

// 21.12, 07:51:47: в полёте подобрана посылка #233, уведомление прочитано как «rePAHHa nOCI X1» уже в 45 ед. от неё —
// тогда посылку не узнали, и отметился ближайший обычный сундук #2006. Теперь это посылка, и только она.
#[test]
fn flying_parcel_is_not_taken_for_nearby_chest() {
    use svinoponos::autocollect::Decision;
    let rw = reward_lines(&v(&["Alt", "rePAHHa nOCI X1"]));
    assert_eq!(reward_groups(&rw), Some(vec!["mail"]));
    // где игрок был, когда долетело чтение: рядом сундук #2006, посылки нет — отмечать нечего
    assert!(matches!(decide_at(1640.9, 2415.4, &rw), Decision::Skip(_)));
    // позиция в момент подбора (её берёт главное окно из следа последних секунд)
    match decide_at(1659.7, 2376.8, &rw) {
        Decision::Mark { id, .. } => assert_eq!(id, 233),
        d => panic!("{d:?}"),
    }
}
