//! Проверка Windows-части без игры: захват экрана, окно игры, горячие клавиши, распознавание на живом кадре.
//! Пишет итог в консоль; build_rust.bat сохраняет его в rust_build_log.txt.

use std::time::Instant;

use svinoponos::config::Config;
use svinoponos::hotkeys;
use svinoponos::ocr::Ocr;
use svinoponos::winapi::{self, Grabber, HotkeyListener, probe_hotkey};

fn main() {
    winapi::set_dpi_awareness();
    let cfg = Config::open_default();

    // захват: весь основной монитор и маленькие области, как в работе
    let mut g = Grabber::new();
    for (name, w, h) in [("весь экран 1920×1080", 1920, 1080), ("область UID 175×36", 175, 36), ("уведомления 560×850", 560, 850)] {
        let t = Instant::now();
        let mut ok = 0;
        for _ in 0..20 {
            if g.grab_rect(0, 0, w, h).is_some() {
                ok += 1;
            }
        }
        let ms = t.elapsed().as_secs_f64() * 1000.0 / 20.0;
        println!("[{}]   захват, {name}: {ms:.1} мс ({ok}/20)", if ok == 20 { "OK" } else { "FAIL" });
    }
    if let Some(f) = g.grab_rect(0, 0, 64, 64) {
        let lit = f.data.iter().any(|&b| b != 0);
        println!("[{}]   в кадре есть изображение", if lit { "OK" } else { "--" });
    }

    match winapi::foreground_game_window(svinoponos::GAME_PROCESS) {
        Some(w) => println!("[OK]   игра в фокусе: {}×{} в ({}, {})", w.w, w.h, w.x, w.y),
        None => println!("[--]   игра сейчас не в фокусе (это нормально для проверки)"),
    }

    // горячие клавиши из config.json: можно ли их занять
    let eff = hotkeys::effective(&cfg.data["hotkeys"]);
    for (key, text) in &eff {
        let title = hotkeys::COMMANDS.iter().find(|c| c.key == key).map_or("", |c| c.title);
        let free = probe_hotkey(text);
        println!("[{}]   {title}: {} {}", if free { "OK" } else { "--" }, hotkeys::display(text),
                 if free { "свободно" } else { "занято другой программой — будет опрос" });
    }
    let mut l = HotkeyListener::start(eff.iter().map(|(k, t)| (hotkeys::hk_id(k), t.clone())).collect(), |_| {});
    println!("[{}]   слушатель клавиш: опросом {} шт., ошибок {}", if l.failed.is_empty() { "OK" } else { "FAIL" }, l.polled.len(), l.failed.len());
    l.stop();

    // распознавание на живом кадре (что сейчас в углу экрана)
    match Ocr::new(2) {
        Ok(ocr) => {
            if let Some(f) = g.grab_rect(35, 1044, 175, 36) {
                let t = Instant::now();
                let uid = ocr.read_uid(&f);
                println!("[OK]   OCR области UID на экране: {:?} ({:.0} мс)", uid, t.elapsed().as_secs_f64() * 1000.0);
            }
        }
        Err(e) => println!("[FAIL] OCR: {e}"),
    }
}
