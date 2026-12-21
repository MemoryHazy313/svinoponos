//! Где лежат данные приложения и файлы рядом с программой.

use std::path::{Path, PathBuf};

pub const APP_FOLDER: &str = "SvinoPonos";

fn root() -> PathBuf {
    let home = || std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| home().join("AppData").join("Local"))
    } else {
        std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|| home().join(".local").join("share"))
    }
}

/// %LOCALAPPDATA%\SvinoPonos на Windows, ~/.local/share/SvinoPonos в остальных ОС.
/// Переменная SVINOPONOS_HOME переопределяет папку (тесты, переносная версия).
pub fn app_dir() -> PathBuf {
    let base = match std::env::var_os("SVINOPONOS_HOME") {
        Some(p) if !p.is_empty() => PathBuf::from(p),
        _ => root().join(APP_FOLDER),
    };
    let _ = std::fs::create_dir_all(&base);
    base
}

pub fn profiles_dir() -> PathBuf {
    let p = app_dir().join("profiles");
    let _ = std::fs::create_dir_all(&p);
    p
}

/// Папка с exe.
pub fn program_dir() -> PathBuf {
    std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_else(|| PathBuf::from("."))
}

/// Ищет файл: в папке приложения (обновлённая база), рядом с программой, в data рядом с программой, в текущей папке.
pub fn find_data_file(name: &str) -> Option<PathBuf> {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let prog = program_dir();
    [app_dir(), prog.clone(), prog.join("data"), cwd.clone(), cwd.join("data")]
        .into_iter()
        .map(|d| d.join(name))
        .find(|p| p.is_file())
}

pub fn map_tiles_write_dir() -> PathBuf {
    app_dir().join("map")
}

fn count_tiles(d: &Path) -> usize {
    let Ok(rd) = std::fs::read_dir(d) else { return 0 };
    rd.filter_map(Result::ok)
        .filter(|e| {
            let n = e.file_name().to_string_lossy().to_lowercase();
            n.contains('_') && (n.ends_with(".webp") || n.ends_with(".png") || n.ends_with(".jpg"))
        })
        .count()
}

/// Откуда читать карту: скачанная версия, если она полная, иначе data/map рядом с программой.
pub fn map_tiles_dir() -> PathBuf {
    let mine = map_tiles_write_dir();
    if count_tiles(&mine) >= 24 {
        return mine;
    }
    let near = program_dir().join("data").join("map");
    if count_tiles(&near) >= 24 {
        return near;
    }
    mine
}

// ------------------------------------------------------------ встроенные данные
/// База точек, вшитая в exe: на новом компьютере программа сразу с точками (свежая база из
/// «Обновить точки» или рядом с программой — главнее).
pub const BUNDLED_MARKERS: &[u8] = include_bytes!("../data/bundled/markers_merged.csv");

/// Тайлы карты города, вшитые в exe (нужны и для вида карты, и для позиции по мини-карте).
pub const BUNDLED_TILES: &[(&str, &[u8])] = &[
    ("0_0.webp", include_bytes!("../data/bundled/map/0_0.webp")),
    ("0_1.webp", include_bytes!("../data/bundled/map/0_1.webp")),
    ("0_2.webp", include_bytes!("../data/bundled/map/0_2.webp")),
    ("0_3.webp", include_bytes!("../data/bundled/map/0_3.webp")),
    ("1_0.webp", include_bytes!("../data/bundled/map/1_0.webp")),
    ("1_1.webp", include_bytes!("../data/bundled/map/1_1.webp")),
    ("1_2.webp", include_bytes!("../data/bundled/map/1_2.webp")),
    ("1_3.webp", include_bytes!("../data/bundled/map/1_3.webp")),
    ("2_0.webp", include_bytes!("../data/bundled/map/2_0.webp")),
    ("2_1.webp", include_bytes!("../data/bundled/map/2_1.webp")),
    ("2_2.webp", include_bytes!("../data/bundled/map/2_2.webp")),
    ("2_3.webp", include_bytes!("../data/bundled/map/2_3.webp")),
    ("3_0.webp", include_bytes!("../data/bundled/map/3_0.webp")),
    ("3_1.webp", include_bytes!("../data/bundled/map/3_1.webp")),
    ("3_2.webp", include_bytes!("../data/bundled/map/3_2.webp")),
    ("3_3.webp", include_bytes!("../data/bundled/map/3_3.webp")),
    ("4_0.webp", include_bytes!("../data/bundled/map/4_0.webp")),
    ("4_1.webp", include_bytes!("../data/bundled/map/4_1.webp")),
    ("4_2.webp", include_bytes!("../data/bundled/map/4_2.webp")),
    ("4_3.webp", include_bytes!("../data/bundled/map/4_3.webp")),
    ("5_0.webp", include_bytes!("../data/bundled/map/5_0.webp")),
    ("5_1.webp", include_bytes!("../data/bundled/map/5_1.webp")),
    ("5_2.webp", include_bytes!("../data/bundled/map/5_2.webp")),
    ("5_3.webp", include_bytes!("../data/bundled/map/5_3.webp")),
];

/// Первый запуск на новом компьютере: если базы точек или карты нигде нет, кладём встроенные
/// в папку приложения. Уже лежащие файлы не трогаем. Возвращает, что пришлось распаковать.
pub fn ensure_bundled_data() -> Vec<&'static str> {
    let mut done = vec![];
    if find_data_file("markers_merged.csv").is_none() && find_data_file("markers_cleaned.csv").is_none() {
        if std::fs::write(app_dir().join("markers_merged.csv"), BUNDLED_MARKERS).is_ok() {
            done.push("markers_merged.csv");
        }
    }
    if count_tiles(&map_tiles_dir()) < BUNDLED_TILES.len() {
        let dir = map_tiles_write_dir();
        if std::fs::create_dir_all(&dir).is_ok() {
            let mut ok = true;
            for (name, bytes) in BUNDLED_TILES {
                let p = dir.join(name);
                if !p.is_file() {
                    ok &= std::fs::write(&p, bytes).is_ok();
                }
            }
            if ok {
                done.push("map");
            }
        }
    }
    done
}
