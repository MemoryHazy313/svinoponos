//! Калибровка областей экрана (как calibration.py): рамка UID и круг мини-карты поверх кадра игры,
//! перетаскиваются мышью или задаются числами; «Проверить» сразу читает UID и ищет позицию.
//! Кадр живёт только в памяти. И мастер первого запуска (wizard.py).

use std::sync::mpsc::{Receiver, channel};
use std::time::Instant;

use egui::{Color32, Pos2, Rect, RichText, Sense, Stroke, pos2, vec2};
use serde_json::json;

use super::{App, Tab};
use crate::config::Region;
use crate::frame::Frame;
use crate::locator::{Geometry, Locator, Reference};
use crate::ocr::Ocr;
use crate::paths;
use crate::ui::theme::{self, Kind, color, font, icon, space};
use crate::winapi;
use crate::GAME_PROCESS;
use crate::{t, tf};

const REF_W: f32 = 1920.0;
const REF_H: f32 = 1080.0;

pub(super) struct Calib {
    frame: Option<Frame>,
    tex: Option<egui::TextureHandle>,
    label: String,
    uid: [f32; 4],    // x, y, w, h в эталоне 1920×1080
    circle: [f32; 3], // cx, cy, r
    grab_at: Option<Instant>,
    test: Option<Receiver<Vec<(String, Color32)>>>,
    result: Vec<(String, Color32)>,
    drag: Option<Drag>,
}

#[derive(Clone, Copy)]
enum Drag {
    UidMove(egui::Vec2),
    UidSize,
    MmMove(egui::Vec2),
    MmRadius,
}

impl Calib {
    pub(super) fn new(app: &App) -> Calib {
        let r = app.cfg.region("uid").unwrap_or(Region::new(35, 1044, 175, 36));
        let (cx, cy, rr) = app.cfg.minimap_circle();
        Calib {
            frame: None,
            tex: None,
            label: t!("Кадр не загружен: снимите кадр игры или откройте скриншот", "No frame loaded: capture a game frame or open a screenshot").into(),
            uid: [r.x as f32, r.y as f32, r.w as f32, r.h as f32],
            circle: [cx as f32, cy as f32, rr as f32],
            grab_at: None,
            test: None,
            result: vec![],
            drag: None,
        }
    }
}

fn to_image(f: &Frame) -> egui::ColorImage {
    let mut px = Vec::with_capacity(f.w * f.h);
    for y in 0..f.h {
        for x in 0..f.w {
            let [r, g, b] = f.px(x, y);
            px.push(Color32::from_rgb(r, g, b));
        }
    }
    egui::ColorImage::new([f.w, f.h], px)
}

impl App {
    pub(super) fn open_calibration(&mut self) {
        self.calib = Some(Calib::new(self));
        self.tab = Tab::Calibration;
    }

    fn set_frame(&mut self, ctx: &egui::Context, f: Frame, label: String) {
        let Some(c) = self.calib.as_mut() else { return };
        c.tex = Some(ctx.load_texture("calib", to_image(&f), egui::TextureOptions::LINEAR));
        c.frame = Some(f);
        c.label = label;
        c.result.clear();
    }

    pub(super) fn calibration_tab(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        if let Some(p) = self.opts.calib_image.take() {
            if let Ok(f) = Frame::load(&p) {
                let l = tf!("Скриншот {}×{}", "Screenshot {}×{}", f.w, f.h);
                self.set_frame(&ctx, f, l);
            }
        }
        // снимок игры через 3 с: окно свёрнуто, чтобы вы успели переключиться в игру
        if let Some(t) = self.calib.as_ref().and_then(|c| c.grab_at) {
            if t.elapsed().as_secs_f64() >= 3.0 {
                self.calib.as_mut().unwrap().grab_at = None;
                let win = winapi::foreground_game_window(GAME_PROCESS);
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                match win.and_then(|w| winapi::Grabber::new().grab_rect(w.x as i32, w.y as i32, w.w as i32, w.h as i32).map(|f| (w, f))) {
                    Some((w, f)) => self.set_frame(&ctx, f, tf!("Кадр игры {}×{} (только в памяти)", "Game frame {}×{} (in memory only)", w.w, w.h)),
                    None => self.calib.as_mut().unwrap().label = t!("Игра не была активным окном — переключитесь в неё за 3 секунды", "The game was not the active window: switch to it within 3 seconds").into(),
                }
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
            }
        }
        if let Some(c) = self.calib.as_mut() {
            if let Some(rx) = &c.test {
                if let Ok(r) = rx.try_recv() {
                    c.result = r;
                    c.test = None;
                } else {
                    ctx.request_repaint_after(std::time::Duration::from_millis(100));
                }
            }
        }
        egui::Panel::right("calib_side").exact_size(300.0).resizable(false).show_separator_line(false)
            .frame(egui::Frame::new().inner_margin(egui::Margin { left: space::MD as i8, ..Default::default() }))
            .show(ui, |ui| self.calibration_side(ui));
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| self.calibration_canvas(ui));
    }

    fn calibration_side(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let mut open: Option<std::path::PathBuf> = None;
        let mut save = false;
        let mut back = false;
        {
            let c = self.calib.as_mut().unwrap();
            theme::dialog_title(ui, icon::SCAN, t!("Кадр игры", "Game frame"), color::ACTION_TEXT);
            let w = ui.available_width();
            if theme::button(ui, Kind::Secondary, t!("Снять кадр игры через 3 с", "Capture a game frame in 3 s"), Some(w)).on_hover_text(t!("Окно свернётся на 3 секунды — переключитесь в игру", "This window minimizes for 3 seconds: switch to the game")).clicked() {
                c.grab_at = Some(Instant::now());
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
            }
            if theme::button(ui, Kind::Secondary, t!("Открыть скриншот…", "Open screenshot…"), Some(w)).clicked() {
                open = rfd::FileDialog::new().add_filter(t!("Изображения", "Images"), &["png", "jpg", "jpeg", "bmp", "webp"]).pick_file();
            }
            ui.add(egui::Label::new(theme::muted(&c.label).size(font::SMALL)).wrap());
            ui.add_space(space::MD);
            ui.label(RichText::new("UID").font(theme::semibold(font::BODY)).color(color::WARN));
            egui::Grid::new("uid").num_columns(2).spacing(vec2(10.0, 6.0)).show(ui, |ui| {
                for (i, name) in ["x", "y", t!("ширина", "width"), t!("высота", "height")].iter().enumerate() {
                    ui.label(theme::muted(*name));
                    ui.add(egui::DragValue::new(&mut c.uid[i]).range(0.0..=4000.0).speed(1.0).fixed_decimals(0));
                    ui.end_row();
                }
            });
            ui.add_space(space::SM);
            ui.label(RichText::new(t!("Мини-карта", "Minimap")).font(theme::semibold(font::BODY)).color(color::PLAYER));
            egui::Grid::new("mm").num_columns(2).spacing(vec2(10.0, 6.0)).show(ui, |ui| {
                for (i, name) in [t!("центр x", "center x"), t!("центр y", "center y"), t!("радиус", "radius")].iter().enumerate() {
                    ui.label(theme::muted(*name));
                    ui.add(egui::DragValue::new(&mut c.circle[i]).range(0.0..=4000.0).speed(0.5).fixed_decimals(1));
                    ui.end_row();
                }
            });
            ui.add(egui::Label::new(theme::muted(t!("Значения — в пикселях эталона 1920×1080. Круг — без кольца с буквами сторон света.", "Values are in pixels of the 1920×1080 reference. The circle excludes the ring with the compass letters.")).size(font::SMALL)).wrap());
            ui.add_space(space::SM);
            let can_test = c.frame.is_some() && c.test.is_none();
            if ui.add_enabled_ui(can_test, |ui| theme::button(ui, Kind::Secondary, if c.test.is_some() { t!("Проверяю…", "Checking…") } else { t!("Проверить", "Check") }, Some(w))).inner.clicked() {
                c.test = Some(start_test(c.frame.clone().unwrap(), c.uid, c.circle));
            }
            for (t, col) in &c.result {
                ui.add(egui::Label::new(RichText::new(t).color(*col)).wrap());
            }
            ui.add_space(space::LG);
            ui.horizontal(|ui| {
                let half = (w - space::SM) / 2.0;
                if theme::button(ui, Kind::Ghost, t!("По умолчанию", "Defaults"), Some(half)).clicked() {
                    c.uid = [35.0, 1044.0, 175.0, 36.0];
                    c.circle = [190.0, 142.0, 74.0];
                }
                if theme::button(ui, Kind::Primary, t!("Сохранить", "Save"), Some(half)).clicked() {
                    save = true;
                }
            });
            if theme::button(ui, Kind::Ghost, t!("← Назад без сохранения", "← Back without saving"), Some(w)).clicked() {
                back = true;
            }
        }
        if let Some(p) = open {
            match Frame::load(&p) {
                Ok(f) => {
                    let l = tf!("Скриншот {}×{}", "Screenshot {}×{}", f.w, f.h);
                    self.set_frame(&ctx, f, l);
                }
                Err(e) => self.calib.as_mut().unwrap().label = tf!("Не удалось открыть файл: {e}", "Could not open the file: {e}"),
            }
        }
        if save {
            let c = self.calib.as_ref().unwrap();
            let r = Region::new(c.uid[0].round() as i64, c.uid[1].round() as i64, c.uid[2].round() as i64, c.uid[3].round() as i64);
            let (cx, cy, rr) = (c.circle[0] as f64, c.circle[1] as f64, c.circle[2] as f64);
            let _ = self.cfg.set_region("uid", r);
            let _ = self.cfg.set_minimap_circle(cx, cy, rr);
            self.cfg.data["calibrated"] = json!(true);
            let _ = self.cfg.save();
            self.say(t!("Калибровка сохранена — действует со следующего «Старт»", "Calibration saved: it applies from the next Start").into());
            back = true;
        }
        if back {
            self.calib = None;
            self.tab = if self.wizard.is_some() { Tab::Map } else { Tab::Map };
        }
    }

    fn calibration_canvas(&mut self, ui: &mut egui::Ui) {
        let c = self.calib.as_mut().unwrap();
        let avail = ui.available_rect_before_wrap();
        let (fw, fh) = c.frame.as_ref().map_or((REF_W, REF_H), |f| (f.w as f32, f.h as f32));
        let k = (avail.width() / fw).min(avail.height() / fh); // экранных точек на пиксель кадра
        let img = Rect::from_center_size(avail.center(), vec2(fw * k, fh * k));
        let s = (fw / REF_W).min(fh / REF_H) * k; // экранных точек на пиксель эталона
        let resp = ui.allocate_rect(avail, Sense::click_and_drag());
        let p = ui.painter_at(avail);
        p.rect_filled(avail, 12.0, Color32::from_rgb(0x0b, 0x0d, 0x11));
        match &c.tex {
            Some(t) => {
                p.image(t.id(), img, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
            None => {
                p.rect_filled(img, 0.0, Color32::from_rgb(18, 18, 18));
                p.text(img.center(), egui::Align2::CENTER_CENTER, t!("Снимите кадр игры или откройте скриншот", "Capture a game frame or open a screenshot"), theme::regular(font::BODY), color::TEXT_MUTED);
            }
        }
        let to = |x: f32, y: f32| img.min + vec2(x, y) * s;
        let ur = Rect::from_min_size(to(c.uid[0], c.uid[1]), vec2(c.uid[2], c.uid[3]) * s);
        let mc = to(c.circle[0], c.circle[1]);
        let mr = c.circle[2] * s;
        let uid_handle = ur.max;
        let mm_handle = mc + vec2(mr, mr) * std::f32::consts::FRAC_1_SQRT_2;
        // перетаскивание
        if resp.drag_started() {
            if let Some(m) = resp.interact_pointer_pos() {
                c.drag = if m.distance(uid_handle) < 10.0 {
                    Some(Drag::UidSize)
                } else if m.distance(mm_handle) < 10.0 {
                    Some(Drag::MmRadius)
                } else if ur.contains(m) {
                    Some(Drag::UidMove(m - ur.min))
                } else if m.distance(mc) < mr {
                    Some(Drag::MmMove(m - mc))
                } else {
                    None
                };
            }
        }
        if let (Some(d), Some(m)) = (c.drag, resp.interact_pointer_pos()) {
            if resp.dragged() {
                let back = |q: Pos2| ((q - img.min) / s).to_pos2();
                match d {
                    Drag::UidMove(off) => {
                        let q = back(m - off);
                        c.uid[0] = q.x.round().max(0.0);
                        c.uid[1] = q.y.round().max(0.0);
                    }
                    Drag::UidSize => {
                        let q = back(m);
                        c.uid[2] = (q.x - c.uid[0]).round().max(10.0);
                        c.uid[3] = (q.y - c.uid[1]).round().max(8.0);
                    }
                    Drag::MmMove(off) => {
                        let q = back(m - off);
                        c.circle[0] = (q.x * 10.0).round() / 10.0;
                        c.circle[1] = (q.y * 10.0).round() / 10.0;
                    }
                    Drag::MmRadius => {
                        c.circle[2] = ((m.distance(mc) / s).max(20.0) * 10.0).round() / 10.0;
                    }
                }
            }
        }
        if resp.drag_stopped() {
            c.drag = None;
        }
        // фигуры
        p.rect(ur, 0.0, color::WARN.gamma_multiply(0.16), Stroke::new(2.0, color::WARN), egui::StrokeKind::Middle);
        p.rect_filled(Rect::from_center_size(uid_handle, vec2(10.0, 10.0)), 2.0, color::TARGET);
        p.circle(mc, mr, color::PLAYER.gamma_multiply(0.14), Stroke::new(2.0, color::PLAYER));
        p.rect_filled(Rect::from_center_size(mm_handle, vec2(10.0, 10.0)), 2.0, color::TARGET);
        if let Some(m) = resp.hover_pos() {
            if m.distance(uid_handle) < 10.0 || m.distance(mm_handle) < 10.0 {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeNwSe);
            } else if ur.contains(m) || m.distance(mc) < mr {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
            }
        }
    }

    // ------------------------------------------------------------ мастер первого запуска
    pub(super) fn wizard_window(&mut self, ctx: &egui::Context) {
        if self.wizard.is_none() || self.tab == Tab::Calibration {
            return;
        }
        let tiles = [paths::map_tiles_dir(), std::env::current_dir().unwrap_or_default().join("data").join("map")]
            .iter().any(|d| d.join("0_0.webp").is_file() || d.join("0_0.png").is_file());
        let calibrated = self.cfg.data["calibrated"].as_bool().unwrap_or(false);
        let imported = self.wizard == Some(1);
        let mut close = false;
        let mut calibrate = false;
        let mut import = false;
        let mut update = false;
        let hk = |k: &str| self.hotkey_text(k);
        let (h_collect, h_post) = (hk("collect"), hk("postpone"));
        let modal = egui::Modal::new(egui::Id::unique("wizard")).frame(theme::dialog_frame());
        let resp = modal.show(ctx, |ui| {
            ui.set_width(640.0);
            theme::dialog_title(ui, icon::MAGIC_WAND, t!("Настроим за пару минут", "Set up in a couple of minutes"), color::ACTION_TEXT);
            ui.add(egui::Label::new(theme::muted(t!(
                "SvinoPonos смотрит только на экран: мини-карту, UID и уведомления о наградах. Память игры не читается, \
                 команды в игру не отправляются, кадры не сохраняются.",
                "SvinoPonos only looks at the screen: the minimap, the UID and reward notifications. Game memory is not read, \
                 no input is sent to the game, and frames are not saved.",
            ))).wrap());
            ui.add_space(space::SM);
            let step = |ui: &mut egui::Ui, n: usize, done: bool, title: &str, text: &str, button: Option<&str>| -> bool {
                let mut clicked = false;
                theme::card_frame().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
                        let (bg, ink, t) = if done { (color::OK, Color32::from_rgb(0x0b, 0x1a, 0x12), "✓".to_string()) } else { (color::ACTION_INK, color::ACTION, n.to_string()) };
                        ui.painter().circle_filled(r.center(), 15.0, bg);
                        ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, t, theme::semibold(font::TITLE), ink);
                        ui.vertical(|ui| {
                            ui.set_width(ui.available_width() - if button.is_some() { 130.0 } else { 0.0 });
                            ui.label(RichText::new(title).font(theme::semibold(font::TITLE)));
                            ui.add(egui::Label::new(theme::muted(text).size(font::SMALL)).wrap());
                        });
                        if let Some(b) = button {
                            clicked = theme::button(ui, Kind::Secondary, b, Some(120.0)).clicked();
                        }
                    });
                });
                clicked
            };
            update = step(ui, 1, tiles, t!("Карта и точки", "Map and markers"),
                 &(if tiles { t!("Карта города и база точек уже встроены в программу, можно сразу играть. ", "The city map and the markers database are built in, you can play right away. ") }
                 else { t!("Карта города не найдена: переустановите программу из архива релиза. ", "The city map was not found: reinstall the app from the release archive. ") }
                     .to_owned()
                     + t!("Чтобы позже взять свежие точки: откройте три сайта ниже в своём браузере (Chrome, Яндекс, Opera GX, Edge, \
                           Firefox…), дождитесь загрузки карты и нажмите «Обновить…» — программа прочитает их из кэша браузера. \
                           Сама программа на эти сайты не ходит. Позже то же самое — в меню «⋯ → Обновить точки из кэша браузеров…».",
                          "To get fresh markers later: open the three sites below in your browser (Chrome, Yandex, Opera GX, Edge, \
                           Firefox…), wait for the map to load and press Update…: the app reads them from the browser cache. \
                           The app itself never visits these sites. Later, use “⋯ → Update points from browser cache…”.")),
                 Some(t!("Обновить…", "Update…")));
            ui.indent("wizard_sites", |ui| super::markers_tab::site_links(ui));
            ui.add_space(space::XS);
            calibrate = step(ui, 2, calibrated, t!("Калибровка", "Calibration"),
                             t!("Покажите, где на экране UID и мини-карта. Для 1920×1080 всё уже настроено — достаточно нажать «Проверить».",
                                "Show where the UID and the minimap are on screen. For 1920×1080 everything is already set: just press Check."),
                             Some(t!("Открыть", "Open")));
            import = step(ui, 3, imported, t!("Старые журналы", "Saved progress"),
                          t!("Перенесу отметки из файла профиля или списка номеров — каждая точка сопоставится с основной базой.",
                             "Imports progress from a profile file or a list of numbers; every entry is matched against the main database."),
                          Some(t!("Перенести…", "Import…")));
            step(ui, 4, true, t!("Как играть", "How to play"),
                 &tf!("Игра — в режиме «Окно без рамки». Нажмите «▶ Старт» и вернитесь в игру. {h_collect} — взято, {h_post} — отложить \
                       (меняются во вкладке «Горячие клавиши»), Ctrl+Z в окне — отменить. Сундуки отмечаются сами, когда рядом \
                       появляется уведомление о награде.",
                      "Run the game in borderless window mode. Press “▶ Start” and go back to the game. {h_collect}: collected, \
                       {h_post}: postpone (change them in the Hotkeys tab), Ctrl+Z in this window: undo. Chests are marked \
                       automatically when a reward notification appears nearby."),
                 None);
            ui.add_space(space::SM);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if theme::button(ui, Kind::Primary, t!("Готово", "Done"), Some(120.0)).clicked() {
                    close = true;
                }
            });
        });
        if calibrate {
            self.open_calibration();
        }
        if update {
            // окно обновления — поверх мастера нельзя: мастер закрывается, его можно открыть снова из меню «⋯»
            close = true;
            self.dialog = Some(super::markers_tab::Dialog::UpdateAsk);
        }
        if import {
            if let Some(p) = rfd::FileDialog::new().set_title(t!("Файл с отметками", "Progress file")).add_filter(t!("Файлы отметок", "Progress files"), &["json", "csv", "txt", "bak"]).pick_file() {
                self.import_file(&p);
            }
            self.wizard = Some(1);
        }
        if close || resp.should_close() {
            self.wizard = None;
            self.cfg.data["wizard_done"] = json!(true);
            let _ = self.cfg.save();
        }
    }
}

/// Проверка в фоне: UID распознаётся OCR, позиция ищется по кругу мини-карты.
fn start_test(frame: Frame, uid: [f32; 4], circle: [f32; 3]) -> Receiver<Vec<(String, Color32)>> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let mut out = vec![];
        let (w, h) = (frame.w as i64, frame.h as i64);
        let r = Region::new(uid[0] as i64, uid[1] as i64, uid[2] as i64, uid[3] as i64);
        let (x, y, rw, rh) = r.scaled(0, 0, w, h);
        let crop = frame.crop(x.max(0) as usize, y.max(0) as usize, ((x + rw) as usize).min(frame.w), ((y + rh) as usize).min(frame.h));
        match Ocr::new(2).and_then(|o| o.read_uid(&crop)) {
            Ok(Some(u)) => out.push((format!("UID: {u}"), color::OK)),
            Ok(None) => out.push((t!("UID: не прочитан", "UID: not read").into(), color::BAD)),
            Err(e) => out.push((format!("UID: {e}"), color::BAD)),
        }
        let tiles = [paths::map_tiles_dir(), std::env::current_dir().unwrap_or_default().join("data").join("map")];
        match tiles.iter().find(|d| d.join("0_0.webp").is_file() || d.join("0_0.png").is_file()).map(|d| Reference::load(d)) {
            Some(Ok(reference)) => {
                let (cx, cy, rad) = (circle[0] as f64, circle[1] as f64, circle[2] as f64);
                let pad = 18.0;
                let x0 = ((cx - rad - pad) as i64).max(0);
                let y0 = ((cy - rad - pad) as i64).max(0);
                let size = (2.0 * (rad + pad)) as i64;
                let (gx, gy, gw, gh) = Region::new(x0, y0, size, size).scaled(0, 0, w, h);
                let crop = frame.crop(gx as usize, gy as usize, ((gx + gw) as usize).min(frame.w), ((gy + gh) as usize).min(frame.h));
                let s = (w as f32 / REF_W).min(h as f32 / REF_H);
                let mut loc = Locator::new(reference, Geometry::default());
                loc.geometry.radius = rad as f32;
                let res = loc.locate(&crop, (cx - x0 as f64) as f32, (cy - y0 as f64) as f32, s, None);
                match res.pose {
                    Some(p) => out.push((tf!("Позиция: {:.0}, {:.0}, камера {:.0}°, совпадение {:.2}", "Position: {:.0}, {:.0}, camera {:.0}°, match {:.2}", p.x, p.y, p.heading.unwrap_or(0.0), res.score), color::OK)),
                    None => out.push((tf!("Позиция: {}", "Position: {}", res.status), color::BAD)),
                }
            }
            Some(Err(e)) => out.push((tf!("Позиция: {e}", "Position: {e}"), color::WARN)),
            None => out.push((t!("Позиция: нет карты (запустите import_data.py)", "Position: no map (run import_data.py)").into(), color::WARN)),
        }
        let _ = tx.send(out);
    });
    rx
}
