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
