//! SvinoPonos (Rust): главное окно.
//!   svinoponos                       — обычный запуск
//!   svinoponos --screenshot out.png  — снимок окна в файл и выход (проверка вида)
//!   --size 1600x900                  — размер окна
//!   --pose x,y,heading               — показать игрока (для снимка)
#![cfg_attr(windows, windows_subsystem = "windows")]

use std::path::PathBuf;

use svinoponos::ui::app::{App, Options};
use svinoponos::winapi;

fn arg(name: &str) -> Option<String> {
    let a: Vec<String> = std::env::args().collect();
    a.iter().position(|x| x == name).and_then(|i| a.get(i + 1).cloned())
}

fn main() -> eframe::Result {
    winapi::set_dpi_awareness();
    // «ниже обычного» (BELOW_NORMAL_PRIORITY_CLASS): игра на переднем плане важнее; окну хватает
    // простаивающих ядер, а потоки чтения экрана и так понижены относительно класса процесса
    winapi::lower_process_priority();
    let (w, h) = arg("--size")
        .and_then(|s| s.split_once('x').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?))))
        .unwrap_or((1480.0f32, 900.0f32));
    let opts = Options {
        screenshot: arg("--screenshot").map(PathBuf::from),
        tab: arg("--tab"),
        calib_image: arg("--calib-image").map(PathBuf::from),
        overlay_preview: std::env::args().any(|a| a == "--overlay-preview"),
        demo_pose: arg("--pose").and_then(|s| {
            let v: Vec<f64> = s.split(',').filter_map(|x| x.parse().ok()).collect();
            (v.len() == 3).then(|| (v[0], v[1], v[2]))
        }),
    };
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(concat!("SvinoPonos ", env!("CARGO_PKG_VERSION")))
        .with_inner_size([w, h])
        .with_min_inner_size([1100.0, 680.0])
        .with_transparent(true); // нужно для прозрачных окон-наложений (контекст общий)
    // значок окна и панели задач (без него Windows показывает пустой значок)
    if let Some(icon) = svinoponos::ui::logo::icon_data() {
        viewport = viewport.with_icon(std::sync::Arc::new(icon));
    }
    let native = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native("SvinoPonos", native, Box::new(move |cc| Ok(Box::new(App::new(cc, opts)))))
}
