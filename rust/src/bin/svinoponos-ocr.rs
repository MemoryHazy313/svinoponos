//! Проверка и замер распознавания по картинкам:
//!   svinoponos-ocr <скриншот 1920×1080> [полоса уведомления.png] [потоков]
//! Печатает UID, текст полосы и время каждого этапа (медиана из 10 запусков).

use std::path::PathBuf;
use std::time::Instant;

use svinoponos::collect::reward_lines;
use svinoponos::frame::Frame;
use svinoponos::ocr::Ocr;

fn median_ms(mut f: impl FnMut()) -> f64 {
    f(); // прогрев
    let mut v: Vec<f64> = (0..10)
        .map(|_| {
            let t = Instant::now();
            f();
            t.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let shot = args.get(1).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("docs/test_screenshot.png"));
    let strip = args.get(2).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("rust/tests/data/reward_strip.png"));
    let threads: usize = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(2);

    let t = Instant::now();
    let ocr = match Ocr::new(threads) {
        Ok(o) => o,
        Err(e) => {
            println!("[FAIL] распознавание: {e}");
            std::process::exit(1);
        }
    };
    println!("[OK]   модели загружены за {:.0} мс, потоков {threads}", t.elapsed().as_secs_f64() * 1000.0);

    match Frame::load(&shot) {
        Ok(f) => {
            let uid = f.crop(35, 1044, 35 + 175, 1044 + 36);
            let got = ocr.read_uid(&uid).unwrap_or_else(|e| Some(format!("ошибка: {e}")));
            let ms = median_ms(|| {
                let _ = ocr.read_uid(&uid);
            });
            println!("[{}]   UID: {} ({ms:.1} мс)", if got.is_some() { "OK" } else { "--" }, got.as_deref().unwrap_or("не прочитан"));
        }
        Err(e) => println!("[--]   скриншот: {e}"),
    }
    match Frame::load(&strip) {
        Ok(f) => {
            let lines = ocr.read_reward_strip(&f).unwrap_or_default();
            let ms = median_ms(|| {
                let _ = ocr.read_reward_strip(&f);
            });
            let padded = f.pad(16, 16, 16, 16, [0, 0, 0]);
            let det = median_ms(|| {
                let _ = ocr.detect(&padded, 960);
            });
            println!("[{}]   полоса награды: {:?} → награды {:?} ({ms:.1} мс, из них поиск строк {det:.1} мс)",
                     if reward_lines(&lines).is_empty() { "--" } else { "OK" }, lines, reward_lines(&lines));
        }
        Err(e) => println!("[--]   полоса: {e}"),
    }
}
