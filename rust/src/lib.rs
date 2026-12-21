//! SvinoPonos на Rust: ядро без интерфейса.
//!
//! Модули повторяют Python-версию (папка `svinoponos/` рядом) один к одному, чтобы файлы данных,
//! профили и config.json оставались совместимыми: старая и новая версия читают одно и то же.

pub mod autocollect;
pub mod browser_cache;
pub mod collect;
pub mod compass;
pub mod config;
pub mod exploration;
pub mod frame;
pub mod fullmap;
pub mod glossary;
pub mod importer;
pub mod hotkeys;
pub mod i18n;
pub mod locator;
pub mod maplayout;
pub mod mapupdate;
pub mod marks_import;
pub mod markers;
pub mod navigation;
pub mod ocr;
pub mod paths;
pub mod perf;
pub mod planner;
pub mod pool;
pub mod profile;
pub mod winapi;
pub mod ui;
pub mod updater;
pub mod worker;

/// Имя процесса игры (без .exe).
pub const GAME_PROCESS: &str = "SilverPalaceClient-Win64-Shipping";

/// Python `round()`: половинки к чётному. Нужен, чтобы области экрана считались так же, как раньше.
pub fn py_round(v: f64) -> f64 {
    v.round_ties_even()
}
