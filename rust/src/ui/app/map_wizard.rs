//! Мастер «Обновить карту с трекера»: пользователь открывает карту трекера в браузере, программа берёт
//! тайлы из кэша браузера (см. crate::mapupdate), проверяет их и ставит новую карту в папку программы.
//! Точки при этом не меняются; после карты мастер предлагает обновить точки — из кэша или из markers.json.

use std::sync::mpsc::{Receiver, channel};
use std::time::Instant;

use egui::RichText;

use super::App;
use super::markers_tab::{Dialog, site_links};
use crate::mapupdate::{self, Applied, Check, Prepared, Problem};
use crate::paths;
use crate::ui::map::MapView;
use crate::ui::theme::{self, Kind, color, font, icon, space};
use crate::{t, tf};

/// Браузеры, для которых есть отдельная подсказка, как сохранить markers.json.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Browser {
    Chrome,
    Yandex,
    OperaGx,
    Edge,
    Firefox,
}

impl Browser {
    const ALL: [Browser; 5] = [Browser::Chrome, Browser::Yandex, Browser::OperaGx, Browser::Edge, Browser::Firefox];

    fn name(self) -> &'static str {
        match self {
            Browser::Chrome => "Google Chrome",
            Browser::Yandex => t!("Яндекс Браузер", "Yandex Browser"),
            Browser::OperaGx => "Opera GX",
            Browser::Edge => "Microsoft Edge",
            Browser::Firefox => "Firefox",
        }
    }

    /// Как открыть инструменты разработчика.
    fn devtools(self) -> &'static str {
        match self {
            Browser::OperaGx => "Ctrl+Shift+I",
            _ => "F12",
        }
    }
}

pub(super) enum MapWiz {
    Intro,
    Checking(Receiver<Check>, Instant),
    Checked(Check),
    Preparing(Receiver<Result<Prepared, String>>, Instant),
    /// карта выросла влево или вверх, или прежняя карта нашлась в новой неуверенно: спросить
    Confirm(Prepared),
    Applying(Receiver<Result<Applied, String>>, Prepared, Instant),
    Failed(String),
    Done(Applied, Prepared),
    /// карта уже такая же: сразу к точкам
    Markers,
    MarkersGuide(Browser),
}

impl App {
    pub(super) fn open_map_wizard(&mut self) {
        self.mapwiz = Some(MapWiz::Intro);
    }

    pub(super) fn map_wizard_window(&mut self, ctx: &egui::Context) {
        let Some(state) = self.mapwiz.take() else { return };
        let mut next: Option<MapWiz> = None;
        let mut keep = true;
        let modal = egui::Modal::new(egui::Id::unique("map_wizard")).frame(theme::dialog_frame());
        let busy = matches!(state, MapWiz::Checking(..) | MapWiz::Preparing(..) | MapWiz::Applying(..));
        let resp = modal.show(ctx, |ui| {
            ui.set_width(600.0);
            theme::dialog_title(ui, icon::MAP_TRIFOLD, t!("Обновить карту с трекера", "Update the map from the tracker"), color::ACTION_TEXT);
            match &state {
                MapWiz::Intro => {
                    ui.add(egui::Label::new(t!(
                        "Если в игре выросла карта города, её можно перенести в программу с silverpalacetracker.com. \
                         Программа сама на сайт не ходит: карту загружает ваш браузер, а программа берёт её из кэша браузера.",
                        "If the city map grew in the game, you can bring it into the app from silverpalacetracker.com. \
                         The app never visits the site itself: your browser loads the map, and the app takes it from the browser cache.")).wrap());
                    ui.add_space(space::SM);
                    step(ui, 1, t!("Откройте карту трекера", "Open the tracker map"), |ui| {
                        ui.horizontal_wrapped(|ui| {
                            crate::ui::link(ui, "silverpalacetracker.com/en/map", mapupdate::TRACKER_MAP_PAGE);
                            ui.label(theme::muted(t!("— откроется в вашем браузере", "opens in your browser")));
                        });
                        ui.add(egui::Label::new(theme::muted(t!(
                            "Подойдут Google Chrome, Яндекс Браузер, Opera GX, Edge, Firefox (не в режиме инкогнито). \
                             Дождитесь, пока город загрузится целиком; отдалите карту колёсиком, чтобы был виден весь город.",
                            "Google Chrome, Yandex Browser, Opera GX, Edge or Firefox will do (not in incognito mode). \
                             Wait until the whole city has loaded; zoom out with the wheel so that the whole city is visible.")).size(font::SMALL)).wrap());
                    });
                    step(ui, 2, t!("Нажмите «Проверить кэш»", "Press Check cache"), |ui| {
                        ui.add(egui::Label::new(theme::muted(t!(
                            "Программа найдёт карту в кэше браузера и сравнит её с картой программы. Если браузер только что \
                             загрузил страницу, подождите полминуты: кэш записывается на диск не сразу.",
                            "The app finds the map in the browser cache and compares it with its own. If the browser has just \
                             loaded the page, wait half a minute: the cache is not written to disk at once.")).size(font::SMALL)).wrap());
                    });
                    ui.add_space(space::SM);
                    ui.horizontal(|ui| {
                        if theme::button(ui, Kind::Primary, t!("Проверить кэш", "Check cache"), None).clicked() {
                            next = Some(start_check());
                        }
                        if theme::button(ui, Kind::Ghost, t!("Отмена", "Cancel"), None).clicked() {
                            keep = false;
                        }
                    });
                }
                MapWiz::Checking(rx, t0) => {
                    spinner(ui, &tf!("Читаю кэш браузеров… {:.0} с", "Reading browser caches… {:.0} s", t0.elapsed().as_secs_f64()));
                    if let Ok(c) = rx.try_recv() {
                        next = Some(MapWiz::Checked(c));
                    }
                }
                MapWiz::Checked(c) => self.checked_view(ui, c, &mut next, &mut keep),
                MapWiz::Preparing(rx, t0) => {
                    spinner(ui, &tf!("Проверяю тайлы и сравниваю с картой программы… {:.0} с",
                                     "Checking tiles and comparing them with the app's map… {:.0} s", t0.elapsed().as_secs_f64()));
                    match rx.try_recv() {
                        Ok(Ok(p)) if p.needs_shift() || !p.confident() => next = Some(MapWiz::Confirm(p)),
                        Ok(Ok(p)) => next = Some(self.start_apply(p)),
                        Ok(Err(e)) => next = Some(MapWiz::Failed(e)),
                        Err(_) => {}
                    }
                }
                MapWiz::Confirm(p) => {
                    let o = p.offset.unwrap_or(crate::maplayout::Offset { dx: 0, dy: 0, score: 0.0 });
                    if p.needs_shift() {
                        let tile = p.layout.tile as f64;
                        ui.add(egui::Label::new(tf!(
                            "Карта выросла влево на {:.1} и вверх на {:.1} тайла. Все точки базы нужно сдвинуть на столько же \
                             ({} и {} ед. карты), иначе они разъедутся с новой картой. Перед сдвигом база сохранится в копию; \
                             отметки «взято» не изменятся — они хранятся по номерам точек.",
                            "The map grew {:.1} tiles to the left and {:.1} up. Every marker must move by the same amount \
                             ({} and {} map units), or the markers will no longer line up with the new map. The database is backed up \
                             first; your collected marks stay as they are: they are stored by marker number.",
                            o.dx as f64 / tile, o.dy as f64 / tile, o.dx, o.dy)).wrap());
                    }
                    if !p.confident() {
                        ui.add_space(space::XS);
                        ui.label(RichText::new(tf!(
                            "Прежняя карта нашлась в новой неуверенно (совпадение {:.2}): карту, похоже, сильно перерисовали. \
                             Точки могут оказаться не на своих местах.",
                            "The previous map was found in the new one with low confidence (match {:.2}): the map seems to be redrawn. \
                             Markers may end up in the wrong places.", o.score)).color(color::WARN));
                    }
                    ui.add_space(space::SM);
                    ui.horizontal(|ui| {
                        let label = if p.needs_shift() { t!("Перенести карту и сдвинуть точки", "Move the map and shift markers") } else { t!("Всё равно перенести", "Move it anyway") };
                        if theme::button(ui, Kind::Primary, label, None).clicked() {
                            next = Some(self.start_apply(p.clone()));
                        }
                        if theme::button(ui, Kind::Ghost, t!("Отмена", "Cancel"), None).clicked() {
                            let _ = std::fs::remove_dir_all(&p.staging);
                            keep = false;
                        }
                    });
                }
                MapWiz::Applying(rx, p, t0) => {
                    spinner(ui, &tf!("Переношу карту… {:.0} с", "Moving the map… {:.0} s", t0.elapsed().as_secs_f64()));
                    match rx.try_recv() {
                        Ok(Ok(a)) => {
                            self.after_map_applied(&a);
                            next = Some(MapWiz::Done(a, p.clone()));
                        }
                        Ok(Err(e)) => next = Some(MapWiz::Failed(e)),
                        Err(_) => {}
                    }
                }
                MapWiz::Failed(e) => {
                    ui.label(RichText::new(t!("Карту перенести не удалось", "The map could not be moved")).color(color::BAD).strong());
                    ui.add(egui::Label::new(e.as_str()).wrap());
                    ui.add(egui::Label::new(theme::muted(t!(
                        "Прежняя карта программы не тронута. Попробуйте ещё раз: откройте карту трекера, дождитесь загрузки и проверьте кэш.",
                        "The app's previous map was not touched. Try again: open the tracker map, wait for it to load and check the cache."))).wrap());
                    retry_close(ui, &mut next, &mut keep);
                }
                MapWiz::Done(a, p) => {
                    ui.label(RichText::new(t!("Карта перенесена в программу", "The map is now in the app")).color(color::OK).strong());
                    let mut lines = vec![tf!("Карта: {}×{} тайлов ({}×{}), версия {}", "Map: {}×{} tiles ({}×{}), version {}",
                                             p.layout.cols, p.layout.rows, p.layout.width(), p.layout.height(), ver(&p.version))];
                    if let Some(b) = &a.map_backup {
                        lines.push(tf!("Прежняя карта сохранена: {}", "The previous map was saved to {}", b.display()));
                    }
                    if let Some((n, b)) = &a.shifted {
                        lines.push(tf!("Координаты точек сдвинуты: {n}. Копия базы до сдвига: {}", "Markers shifted: {n}. Backup of the database: {}", b.display()));
                    }
                    for l in lines {
                        ui.add(egui::Label::new(theme::muted(l)).wrap());
                    }
                    ui.add_space(space::SM);
                    ui.add(egui::Label::new(t!(
                        "Точки на карте пока прежние. Обновим их тоже: так появятся точки новых районов.",
                        "The markers are still the old ones. Let's update them too, so the new districts get their markers.")).wrap());
                    ui.add_space(space::SM);
                    ui.horizontal(|ui| {
                        if theme::button(ui, Kind::Primary, t!("Обновить точки", "Update markers"), None).clicked() {
                            next = Some(MapWiz::Markers);
                        }
                        if theme::button(ui, Kind::Ghost, t!("Позже", "Later"), None).clicked() {
                            keep = false;
                        }
                    });
                }
                MapWiz::Markers => self.markers_choice(ui, &mut next, &mut keep),
                MapWiz::MarkersGuide(b) => self.markers_guide(ui, *b, &mut next, &mut keep),
            }
        });
        if busy {
            ctx.request_repaint_after(std::time::Duration::from_millis(150));
        }
        // пока идёт работа, окно не закрывается
        if resp.should_close() && !busy {
            if let MapWiz::Confirm(p) = &state {
                let _ = std::fs::remove_dir_all(&p.staging);
            }
            keep = false;
        }
        if let Some(n) = next {
            self.mapwiz = Some(n);
        } else if keep {
            self.mapwiz = Some(state);
        }
    }

    fn checked_view(&mut self, ui: &mut egui::Ui, c: &Check, next: &mut Option<MapWiz>, keep: &mut bool) {
        if let Some(p) = &c.problem {
            ui.label(RichText::new(t!("Карта трекера в кэше не найдена", "The tracker map was not found in the cache")).color(color::WARN).strong());
            ui.add_space(space::XS);
            for l in problem_guide(p) {
                ui.add(egui::Label::new(l).wrap());
            }
            retry_close(ui, next, keep);
            return;
        }
        let Some(f) = &c.found else { return };
        let when: chrono::DateTime<chrono::Local> = f.modified.into();
        ui.add(egui::Label::new(tf!("Найдена карта трекера: {}, {}, версия {}, {}×{} тайлов.",
                                    "Found the tracker map: {}, {}, version {}, {}×{} tiles.",
                                    f.browser, when.format("%Y-%m-%d %H:%M"), ver(&f.version), f.layout.cols, f.layout.rows)).wrap());
        match c.current {
            Some(l) => ui.add(egui::Label::new(theme::muted(tf!("Карта программы: {}×{} тайлов, версия {}.", "The app's map: {}×{} tiles, version {}.",
                                                                 l.cols, l.rows, c.current_version.as_deref().map_or(t!("неизвестна", "unknown"), ver)))).wrap()),
            None => ui.add(egui::Label::new(theme::muted(t!("В программе карты нет.", "The app has no map."))).wrap()),
        };
        ui.add_space(space::SM);
        if c.same {
            ui.label(RichText::new(t!("Карта в программе уже такая же, как на трекере.", "The app's map is already the same as the tracker's.")).color(color::OK).strong());
            ui.add_space(space::SM);
            ui.horizontal(|ui| {
                if theme::button(ui, Kind::Primary, t!("Перейти к точкам", "Go to markers"), None).clicked() {
                    *next = Some(MapWiz::Markers);
                }
                if theme::button(ui, Kind::Ghost, t!("Закрыть", "Close"), None).clicked() {
                    *keep = false;
                }
            });
            return;
        }
        if let Some(l) = c.current.filter(|l| l.cols > f.layout.cols || l.rows > f.layout.rows) {
            ui.label(RichText::new(tf!("Карта трекера меньше карты программы ({}×{}). Так не бывает — переносить не буду.",
                                       "The tracker map is smaller than the app's ({}×{}). That should not happen, so it will not be moved.",
                                       l.cols, l.rows)).color(color::BAD));
            retry_close(ui, next, keep);
            return;
        }
        ui.add(egui::Label::new(t!(
            "Перенести эту карту в программу? Будут заменены только тайлы карты (папка map, прежняя сохранится в копию). \
             Точки не меняются — их обновим следующим шагом.",
            "Move this map into the app? Only the map tiles are replaced (the map folder; the previous one is backed up). \
             The markers do not change: we update them in the next step.")).wrap());
        ui.add_space(space::SM);
        ui.horizontal(|ui| {
            if theme::button(ui, Kind::Primary, t!("Перенести карту", "Move the map"), None).clicked() {
                let found = f.clone();
                let (tx, rx) = channel();
                std::thread::spawn(move || {
                    let _ = tx.send(mapupdate::prepare(&found, &paths::map_tiles_write_dir()));
                });
                *next = Some(MapWiz::Preparing(rx, Instant::now()));
            }
            if theme::button(ui, Kind::Ghost, t!("Отмена", "Cancel"), None).clicked() {
                *keep = false;
            }
        });
    }

    fn start_apply(&mut self, p: Prepared) -> MapWiz {
        let base = self.data_path.clone().or_else(|| paths::find_data_file("markers_merged.csv"));
        let (tx, rx) = channel();
        let pc = p.clone();
        std::thread::spawn(move || {
            let _ = tx.send(mapupdate::apply(&pc, &paths::map_tiles_write_dir(), base.as_deref()));
        });
        MapWiz::Applying(rx, p, Instant::now())
    }

    /// Новая карта на месте: перечитать подложку, базу (если сдвигалась) и эталон для чтения экрана.
    fn after_map_applied(&mut self, a: &Applied) {
        self.map = MapView::new(paths::map_tiles_dir());
        if a.shifted.is_some() {
            if let Some(p) = self.data_path.clone().or_else(|| paths::find_data_file("markers_merged.csv")) {
                self.open_data(&p);
            }
        }
        self.restart_engine_if_on();
        self.dirty = true;
    }

    fn markers_choice(&mut self, ui: &mut egui::Ui, next: &mut Option<MapWiz>, keep: &mut bool) {
        ui.add(egui::Label::new(t!(
            "Точки берутся из markers.json трекера. Его можно взять двумя способами:",
            "Markers come from the tracker's markers.json. There are two ways to get it:")).wrap());
        ui.add_space(space::SM);
        theme::card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(t!("Из кэша браузера", "From the browser cache")).font(theme::semibold(font::TITLE)));
            ui.add(egui::Label::new(theme::muted(t!(
                "Карта трекера только что была открыта, значит markers.json, скорее всего, уже в кэше. Заодно подтянутся \
                 вики и silverpalace.life, если вы их открывали:",
                "The tracker map was just open, so markers.json is most likely in the cache already. The wiki and \
                 silverpalace.life are picked up too if you opened them:")).size(font::SMALL)).wrap());
            site_links(ui);
            if theme::button(ui, Kind::Primary, t!("Обновить точки из кэша…", "Update markers from the cache…"), None).clicked() {
                *keep = false;
                self.dialog = Some(Dialog::UpdateAsk);
            }
        });
        ui.add_space(space::XS);
        theme::card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(t!("Из файла markers.json", "From a markers.json file")).font(theme::semibold(font::TITLE)));
            ui.add(egui::Label::new(theme::muted(t!(
                "Если в кэше точек не нашлось, сохраните markers.json сами. Выберите свой браузер — покажу, как:",
                "If the cache has no markers, save markers.json yourself. Pick your browser and I'll show you how:")).size(font::SMALL)).wrap());
            ui.horizontal_wrapped(|ui| {
                for b in Browser::ALL {
                    if theme::button(ui, Kind::Secondary, b.name(), None).clicked() {
                        *next = Some(MapWiz::MarkersGuide(b));
                    }
                }
            });
        });
        ui.add_space(space::SM);
        if theme::button(ui, Kind::Ghost, t!("Закрыть", "Close"), None).clicked() {
            *keep = false;
        }
    }

    fn markers_guide(&mut self, ui: &mut egui::Ui, b: Browser, next: &mut Option<MapWiz>, keep: &mut bool) {
        ui.label(RichText::new(tf!("Как сохранить markers.json в {}", "How to save markers.json in {}", b.name())).font(theme::semibold(font::TITLE)));
        ui.add_space(space::XS);
        step(ui, 1, t!("Откройте файл точек трекера", "Open the tracker's markers file"), |ui| {
            ui.horizontal_wrapped(|ui| {
                crate::ui::link(ui, "silverpalacetracker.com/api/map/silvernia/markers.json", mapupdate::TRACKER_MARKERS_URL);
            });
            ui.add(egui::Label::new(theme::muted(tf!(
                "Ссылка откроется в браузере по умолчанию. Если он у вас не {0}, скопируйте адрес (наведите на ссылку) и откройте его в {0}.",
                "The link opens in your default browser. If that is not {0}, copy the address (hover the link) and open it in {0}.",
                b.name())).size(font::SMALL)).wrap());
        });
        let save = match b {
            Browser::Firefox => t!(
                "Firefox покажет точки в просмотрщике JSON. Нажмите вверху «Сохранить» (или Ctrl+S) и сохраните файл как markers.json.",
                "Firefox shows the markers in its JSON viewer. Press Save at the top (or Ctrl+S) and save the file as markers.json."),
            _ => t!(
                "На странице будет длинный текст. Нажмите Ctrl+S и сохраните файл как markers.json. Если браузер предлагает тип \
                 файла, выберите «Все файлы» или JSON, но не «Веб-страница полностью».",
                "The page shows a long text. Press Ctrl+S and save the file as markers.json. If the browser asks for a file type, \
                 choose All files or JSON, not Webpage, complete."),
        };
        step(ui, 2, t!("Сохраните файл", "Save the file"), |ui| {
            ui.add(egui::Label::new(theme::muted(save).size(font::SMALL)).wrap());
        });
        let devtools = match b {
            Browser::Firefox => tf!(
                "Если страница не открылась: откройте карту трекера, нажмите {}, вкладка «Сеть», обновите страницу (F5), \
                 в фильтре наберите markers.json, нажмите на строку правой кнопкой → «Сохранить ответ как».",
                "If the page does not open: open the tracker map, press {}, go to the Network tab, reload (F5), type markers.json \
                 in the filter, right-click the line → Save Response As.", b.devtools()),
            _ => tf!(
                "Если страница не открылась: откройте карту трекера, нажмите {}, вкладка «Сеть» (Network), обновите страницу (F5), \
                 в фильтре наберите markers.json, нажмите на строку правой кнопкой → «Открыть в новой вкладке», там Ctrl+S.",
                "If the page does not open: open the tracker map, press {}, go to the Network tab, reload (F5), type markers.json \
                 in the filter, right-click the line → Open in new tab, then press Ctrl+S there.", b.devtools()),
        };
        ui.add(egui::Label::new(theme::muted(devtools).size(font::SMALL)).wrap());
        ui.add_space(space::SM);
        step(ui, 3, t!("Укажите файл программе", "Show the file to the app"), |ui| {
            ui.add(egui::Label::new(theme::muted(t!(
                "Программа сведёт точки трекера с базой. Отметки «взято» сохранятся, прежняя база уйдёт в резервную копию.",
                "The app merges the tracker markers into its database. Your collected marks stay, and the previous database is backed up.")).size(font::SMALL)).wrap());
        });
        ui.add_space(space::SM);
        ui.horizontal(|ui| {
            if theme::button(ui, Kind::Primary, t!("Выбрать markers.json…", "Choose markers.json…"), None).clicked() {
                if let Some(p) = rfd::FileDialog::new().set_title("markers.json").add_filter("JSON", &["json"]).pick_file() {
                    *keep = false;
                    self.start_update_with(Some(p));
                }
            }
            if theme::button(ui, Kind::Ghost, t!("Назад", "Back"), None).clicked() {
                *next = Some(MapWiz::Markers);
            }
        });
    }
}

fn start_check() -> MapWiz {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let _ = tx.send(mapupdate::check(&paths::map_tiles_dir()));
    });
    MapWiz::Checking(rx, Instant::now())
}

/// Что делать при каждой беде — по шагам.
fn problem_guide(p: &Problem) -> Vec<String> {
    match p {
        Problem::NoBrowsers => vec![
            t!("Не нашёл кэш ни одного браузера. Программа умеет читать Google Chrome, Яндекс Браузер, Opera и Opera GX, \
                Edge, Brave, Vivaldi и Firefox (обычные версии, не переносные).",
               "No browser cache was found. The app reads Google Chrome, Yandex Browser, Opera and Opera GX, Edge, Brave, \
                Vivaldi and Firefox (regular installs, not portable ones).").into(),
            t!("Откройте карту трекера в одном из них и проверьте ещё раз.", "Open the tracker map in one of them and check again.").into(),
        ],
        Problem::NoTiles { browsers } => vec![
            tf!("Посмотрел кэш: {}. Карты трекера там нет.", "Looked in: {}. The tracker map is not there.", browsers.join(", ")),
            t!("1. Откройте карту трекера в одном из этих браузеров — не в режиме инкогнито: в нём кэш не сохраняется.",
               "1. Open the tracker map in one of these browsers, not in incognito mode: it does not keep a cache.").into(),
            t!("2. Дождитесь, пока город загрузится, и отдалите карту, чтобы был виден весь город.",
               "2. Wait until the city loads, and zoom out so that the whole city is visible.").into(),
            t!("3. Подождите полминуты (или закройте вкладку): браузер записывает кэш на диск не сразу. Потом «Проверить ещё раз».",
               "3. Wait half a minute (or close the tab): the browser does not write the cache to disk at once. Then press Check again.").into(),
            t!("Если пользуетесь другим браузером, откройте карту в одном из перечисленных.",
               "If you use another browser, open the map in one of those listed.").into(),
        ],
        Problem::Incomplete { browser, missing, layout } => {
            let list: Vec<String> = missing.iter().take(12).map(|(c, r)| format!("{c}_{r}")).collect();
            vec![
                tf!("В кэше {} есть карта трекера, но не вся: не хватает {} из {} тайлов ({}{}).",
                    "{}'s cache has the tracker map, but not all of it: {} of {} tiles are missing ({}{}).",
                    browser, missing.len(), layout.cols * layout.rows, list.join(", "), if missing.len() > 12 { "…" } else { "" }),
                t!("Откройте карту трекера ещё раз, отдалите её до упора и проведите по всем краям города, чтобы догрузились \
                    все части. Подождите полминуты и проверьте ещё раз.",
                   "Open the tracker map again, zoom all the way out and pan along every edge of the city so that every part \
                    loads. Wait half a minute and check again.").into(),
            ]
        }
    }
}

fn ver(v: &str) -> &str {
    if v.is_empty() { "—" } else { v }
}

fn spinner(ui: &mut egui::Ui, text: &str) {
    ui.horizontal(|ui| {
        ui.spinner();
        ui.label(text);
    });
}

fn retry_close(ui: &mut egui::Ui, next: &mut Option<MapWiz>, keep: &mut bool) {
    ui.add_space(space::SM);
    ui.horizontal(|ui| {
        if theme::button(ui, Kind::Primary, t!("Проверить ещё раз", "Check again"), None).clicked() {
            *next = Some(start_check());
        }
        if theme::button(ui, Kind::Ghost, t!("Закрыть", "Close"), None).clicked() {
            *keep = false;
        }
    });
}

/// Шаг с номером в кружке.
fn step(ui: &mut egui::Ui, n: usize, title: &str, body: impl FnOnce(&mut egui::Ui)) {
    theme::card_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_top(|ui| {
            let (r, _) = ui.allocate_exact_size(egui::vec2(26.0, 26.0), egui::Sense::hover());
            ui.painter().circle_filled(r.center(), 13.0, color::ACTION_INK);
            ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, n.to_string(), theme::semibold(font::BODY), color::ACTION);
            ui.vertical(|ui| {
                ui.label(RichText::new(title).font(theme::semibold(font::BODY)));
                body(ui);
            });
        });
    });
    ui.add_space(space::XS);
}
