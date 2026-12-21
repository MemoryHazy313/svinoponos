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

/// Перед переносом данных из прежней папки — спросить (окно до главного окна программы).
/// `missing` — папка, где программа работала в последний раз, но данных там уже нет.
fn ask_migration(from: &std::path::Path, to: &std::path::Path, missing: Option<&std::path::Path>) -> bool {
    let ru = svinoponos::i18n::resolve("auto") != "en"; // config.json ещё не прочитан: язык системы
    let (title, text) = match (ru, missing) {
        (true, Some(m)) => ("SvinoPonos — перенос данных",
            format!("Данные из папки, где программа работала в последний раз, не найдены:\n{}\n\n\
                     Есть более старые данные SvinoPonos (настройки, журналы «взято», база точек):\n{}\n\n\
                     «Да» — скопировать эти старые данные в папку рядом с программой:\n{}\n\
                     «Нет» — ничего не переносить и начать с чистыми настройками.",
                    m.display(), from.display(), to.display())),
        (false, Some(m)) => ("SvinoPonos: move data",
            format!("The data from the folder the app last used was not found:\n{}\n\n\
                     Older SvinoPonos data was found (settings, collected progress, markers database):\n{}\n\n\
                     “Yes” copies this older data to the folder next to the program:\n{}\n\
                     “No” moves nothing and starts with clean settings.",
                    m.display(), from.display(), to.display())),
        (true, None) => ("SvinoPonos — перенос данных",
            format!("Найдены ваши прежние данные SvinoPonos (настройки, журналы «взято», база точек):\n{}\n\n\
                     Скопировать их в папку рядом с программой?\n{}\n\n\
                     Прежняя папка останется как есть. «Нет» — начать с чистыми настройками.", from.display(), to.display())),
        (false, None) => ("SvinoPonos: move data",
            format!("Your previous SvinoPonos data was found (settings, collected progress, markers database):\n{}\n\n\
                     Copy it to the folder next to the program?\n{}\n\n\
                     The previous folder stays as it is. “No” starts with clean settings.", from.display(), to.display())),
    };
    rfd::MessageDialog::new()
        .set_title(title)
        .set_description(text)
        .set_buttons(rfd::MessageButtons::YesNo)
        .set_level(if missing.is_some() { rfd::MessageLevel::Warning } else { rfd::MessageLevel::Info })
        .show()
        == rfd::MessageDialogResult::Yes
}

fn main() -> eframe::Result {
    // снимок окна для проверки вида — без вопросов
    if arg("--screenshot").is_none() {
        svinoponos::paths::set_migration_prompt(ask_migration);
    }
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
