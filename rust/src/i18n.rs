//! Язык интерфейса: английский или русский.
//!
//! Тексты пишутся прямо в месте вызова на обоих языках:
//! * `t!("Карта", "Map")` — строка (`&'static str`) на текущем языке;
//! * `tf!("{n} из {total}", "{n} of {total}")` — то же через `format!` (можно и с аргументами после строк).
//!
//! Строки, которые приходят из данных (названия маршрутов из config.json, пометки «на крыше» и т. п.),
//! переводятся словарём: `tr("Сундуки")`. Незнакомое возвращается как есть.
//!
//! Язык берётся из config.json, ключ `language`: "en" | "ru" | "auto" ("auto" — английский, пока
//! пользователь сам не выберет русский). SVINOPONOS_LANG=ru|en переопределяет (проверки, снимки).
//! До `set()` (ядро в тестах, утилиты) язык — русский, как и раньше.

use std::sync::atomic::{AtomicBool, Ordering};

static EN: AtomicBool = AtomicBool::new(false);

/// Языки для меню: (код, подпись).
pub const LANGS: [(&str, &str); 2] = [("en", "English"), ("ru", "Русский")];

/// "auto" / пусто / незнакомое → "en"; "ru" → "ru". Переменная SVINOPONOS_LANG важнее.
pub fn resolve(choice: &str) -> &'static str {
    if let Ok(env) = std::env::var("SVINOPONOS_LANG") {
        match env.as_str() {
            "ru" => return "ru",
            "en" => return "en",
            _ => {}
        }
    }
    if choice == "ru" { "ru" } else { "en" }
}

/// Включить язык ("en" | "ru"; остальное — как resolve).
pub fn set(lang: &str) {
    EN.store(resolve(lang) == "en", Ordering::Relaxed);
}

/// Язык из конфига (ключ `language`).
pub fn set_from_config(data: &serde_json::Value) {
    set(data.get("language").and_then(serde_json::Value::as_str).unwrap_or("auto"));
}

pub fn is_en() -> bool {
    EN.load(Ordering::Relaxed)
}

pub fn lang() -> &'static str {
    if is_en() { "en" } else { "ru" }
}

/// Строка на текущем языке: `t!("по-русски", "in English")`.
#[macro_export]
macro_rules! t {
    ($ru:literal, $en:literal $(,)?) => {
        if $crate::i18n::is_en() { $en } else { $ru }
    };
}

/// `format!` на текущем языке: `tf!("{n} из {m}", "{n} of {m}")`, аргументы — после обеих строк.
#[macro_export]
macro_rules! tf {
    ($ru:literal, $en:literal $(, $a:expr)* $(,)?) => {
        if $crate::i18n::is_en() { format!($en $(, $a)*) } else { format!($ru $(, $a)*) }
    };
}

/// Перевод строки из данных (русский оригинал → английский). В русском режиме — как есть.
pub fn tr(ru: &str) -> String {
    if !is_en() {
        return ru.to_string();
    }
    english(ru).unwrap_or_else(|| ru.to_string())
}

/// Английский вариант строки из словаря (без учёта текущего языка).
pub fn english(ru: &str) -> Option<String> {
    if let Some((_, en)) = DICT.iter().find(|(r, _)| *r == ru) {
        return Some(en.to_string());
    }
    // «2-й этаж» → «floor 2»
    ru.strip_suffix("-й этаж").map(|n| format!("floor {n}"))
}

/// Обратный перевод (для поиска): английская строка → русский оригинал, если он есть в словаре.
pub fn tr_back(en: &str) -> Option<&'static str> {
    DICT.iter().find(|(_, e)| *e == en).map(|(r, _)| *r)
}

/// Названия, которые хранятся по-русски в данных и конфиге (как RU_EN в svinoponos/i18n.py).
const DICT: &[(&str, &str)] = &[
    // маршруты (ключи presets в config.json)
    ("Эффективный способ сделать 100%", "Most efficient way to 100%"),
    ("100% исследования", "100% exploration"),
    ("Сундуки", "Chests"),
    ("Сундуки и почтовые ящики", "Chests and postboxes"),
    ("Посылки", "Parcels"),
    ("Сундуки, сейфы и загадки", "Chests, safes and puzzles"),
    ("Все награды", "All rewards"),
    ("Неподтверждённые", "Unconfirmed"),
    // слои
    ("Поверхность", "Surface"),
    ("Канализация", "Sewer"),
    // где точка
    ("на крыше", "on the roof"),
    ("на башне", "in a tower"),
    ("на балконе", "on a balcony"),
    ("под землёй", "underground"),
    ("внутри здания", "inside a building"),
    ("наверху", "upstairs"),
    ("в канализации", "in the sewer"),
    ("верхний этаж", "top floor"),
    // статусы отметок
    ("Взято", "Collected"),
    ("Отложено", "Postponed"),
    ("На проверке", "Under review"),
    ("Осталось", "Remaining"),
    // источники при переносе отметок
    ("список номеров", "list of numbers"),
    ("профиль (collected / postponed / review)", "profile (collected / postponed / review)"),
    ("профиль SvinoPonos", "SvinoPonos profile"),
    ("файл", "file"),
];

#[cfg(test)]
mod tests {
    use super::*;

    // глобальный язык здесь не переключается: тесты идут параллельно и ждут русских строк ядра
    #[test]
    fn lookup() {
        assert_eq!(english("Сундуки").as_deref(), Some("Chests"));
        assert_eq!(english("2-й этаж").as_deref(), Some("floor 2"));
        assert_eq!(english("нечто"), None);
        assert_eq!(tr_back("Chests"), Some("Сундуки"));
        if std::env::var("SVINOPONOS_LANG").is_err() {
            assert_eq!(resolve("auto"), "en");
            assert_eq!(resolve(""), "en");
            assert_eq!(resolve("ru"), "ru");
            assert_eq!(resolve("en"), "en");
        }
    }
}
