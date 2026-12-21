//! Интерфейс на egui: тема (дизайн-токены), карта, главное окно.
pub mod app;
pub mod logo;
pub mod map;
pub mod markerstyle;
pub mod overlay;
pub mod theme;

/// Сайты, которые можно открыть ссылкой из окна программы (сама программа на них не ходит).
const LINK_HOSTS: [&str; 4] = ["github.com", "silverpalacetracker.com", "silverpalacegame.wiki", "silverpalace.life"];

/// Открыть страницу в браузере по умолчанию — только по нажатию пользователя и только из списка сайтов.
pub fn open_url(url: &str) {
    if !link_allowed(url) {
        return;
    }
    #[cfg(windows)]
    let _ = std::process::Command::new("explorer").arg(url).spawn();
    #[cfg(not(windows))]
    let _ = std::process::Command::new("xdg-open").arg(url).spawn();
}

fn link_allowed(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else { return false };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    LINK_HOSTS.contains(&host) && !url.chars().any(|c| c.is_whitespace() || c == '"' || c.is_control())
}

/// Ссылка, которая открывается в браузере по умолчанию (в eframe без функции links egui сам их не открывает).
pub fn link(ui: &mut egui::Ui, text: &str, url: &str) -> egui::Response {
    let r = ui.link(text).on_hover_text(url);
    if r.clicked() {
        open_url(url);
    }
    r
}

#[cfg(test)]
mod tests {
    #[test]
    fn links_only_to_known_sites() {
        for ok in ["https://silverpalacetracker.com/en/map", "https://silverpalacegame.wiki/tools/interactive-map/",
                   "https://silverpalace.life/database/exploration/", "https://github.com/gtkdmg/svinoponos"] {
            assert!(super::link_allowed(ok), "{ok}");
        }
        for bad in ["http://silverpalace.life/", "https://silverpalace.life.evil.com/", "https://evil.com/?silverpalace.life",
                    "file:///C:/Windows", "https://github.com/a b", "https://github.com/\"x"] {
            assert!(!super::link_allowed(bad), "{bad}");
        }
    }
}
