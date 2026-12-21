//! Окно «Стрелка поверх игры»: стиль, размер, цвет, прозрачность и место стрелки (в т. ч. над игроком).
//! Изменения сразу видны и в предпросмотре, и в самой игре; настройки пишутся на диск по отпусканию ползунка.

use egui::{Color32, Sense, Stroke, StrokeKind, pos2, vec2};

use super::App;
use crate::t;
use crate::ui::overlay::{self, ArrowInfo, ArrowLook, ArrowStyle};
use crate::ui::theme::{self, Kind, color, font, icon, space};

/// Готовые места: (подпись ru, en, x, y)
const PLACES: [(&str, &str, f32, f32); 4] = [
    ("Над игроком", "Above player", 0.5, 0.36),
    ("Вверху", "Top", 0.5, 0.14),
    ("Под игроком", "Below player", 0.5, 0.72),
    ("Внизу", "Bottom", 0.5, 0.88),
];

/// Готовые цвета
const SWATCHES: [Color32; 6] = [
    overlay::ARROW_DEFAULT_COLOR,
    Color32::from_rgb(255, 71, 105),
    Color32::from_rgb(80, 220, 140),
    Color32::from_rgb(70, 200, 255),
    Color32::from_rgb(190, 130, 255),
    Color32::from_rgb(245, 245, 245),
];

impl App {
    pub(super) fn arrow_settings(&mut self, ui: &mut egui::Ui, keep: &mut bool) {
        ui.set_width(560.0);
        theme::dialog_title(ui, icon::NAVIGATION_ARROW, t!("Стрелка поверх игры", "Arrow over the game"), color::ACTION_TEXT);
        let before = ArrowLook::from_cfg(&self.cfg.data["overlay"]);
        let mut look = before;
        let mut save = false;

        // предпросмотр: стрелка крутится к «цели», справа — где она будет на экране игры
        let t = ui.input(|i| i.time);
        ui.ctx().request_repaint();
        let info = ArrowInfo {
            angle: Some((t * 40.0) % 360.0),
            has_heading: true,
            stale: false,
            distance: "48 м".into(),
            title: t!("Обычный сундук", "Basic chest").into(),
            badge: "#2006".into(),
            code: String::new(),
            paused: String::new(),
        };
        ui.horizontal(|ui| {
            let size = look.size();
            let box_w = 300.0f32;
            let (rect, _) = ui.allocate_exact_size(vec2(box_w, 170.0), Sense::hover());
            ui.painter().rect(rect, 10.0, Color32::from_rgb(52, 66, 74), Stroke::new(1.0, color::BORDER_STRONG), StrokeKind::Inside);
            // картинка «город» за стрелкой, чтобы были видны прозрачность и цвет
            for i in 0..6 {
                let x = rect.left() + 10.0 + i as f32 * 48.0;
                let h = 40.0 + ((i * 37) % 50) as f32;
                ui.painter().rect_filled(egui::Rect::from_min_max(pos2(x, rect.bottom() - h), pos2(x + 38.0, rect.bottom())), 3.0, Color32::from_rgb(88, 98, 96));
            }
            let fit = ((box_w - 20.0) / size.x).min(150.0 / size.y).min(1.0);
            let mut shown = look;
            shown.scale *= fit;
            let s2 = shown.size();
            let at = egui::Rect::from_center_size(rect.center(), s2);
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(at));
            overlay::paint_arrow(&mut child, &info, info.angle.unwrap_or(0.0), &shown);

            // экран игры 16:9 с местом стрелки и игроком в центре
            let (scr, _) = ui.allocate_exact_size(vec2(230.0, 170.0), Sense::hover());
            let g = egui::Rect::from_center_size(scr.center(), vec2(220.0, 124.0));
            let p = ui.painter();
            p.rect(g, 6.0, Color32::from_rgb(30, 36, 44), Stroke::new(1.0, color::BORDER_STRONG), StrokeKind::Inside);
            let player = g.center() + vec2(0.0, 10.0);
            p.circle_filled(player, 5.0, color::TEXT_MUTED);
            p.text(player + vec2(0.0, 14.0), egui::Align2::CENTER_CENTER, t!("игрок", "player"), theme::regular(font::SMALL - 1.0), color::TEXT_MUTED);
            let k = g.width() / 1920.0;
            let ar = egui::Rect::from_center_size(pos2(g.left() + g.width() * look.pos.0, g.top() + g.height() * look.pos.1), look.size() * k);
            p.rect(ar, 3.0, look.color.gamma_multiply(0.35), Stroke::new(1.0, look.color), StrokeKind::Inside);
            p.circle_filled(pos2(g.right() - 16.0, g.top() + 16.0), 11.0, Color32::from_rgb(60, 66, 58));
        });
        ui.add_space(space::SM);

        theme::caption(ui, t!("Стиль", "Style"));
        let names = [t!("Подробная", "Detailed"), t!("Компактная", "Compact"), t!("Только стрелка", "Arrow only")];
        let items: Vec<(&str, Option<String>)> = names.iter().map(|n| (*n, None)).collect();
        let sel = ArrowStyle::ALL.iter().position(|s| *s == look.style).unwrap_or(0);
        if let Some(i) = theme::segmented(ui, &items, sel, true) {
            look.style = ArrowStyle::ALL[i];
            save = true;
        }
        ui.add_space(space::XS);

        theme::caption(ui, t!("Цвет", "Colour"));
        ui.horizontal(|ui| {
            for c in SWATCHES {
                let (r, resp) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
                let on = look.color == c;
                ui.painter().circle(r.center(), 11.0, c, Stroke::new(if on { 2.5 } else { 1.0 }, if on { color::TEXT } else { color::BORDER_STRONG }));
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    look.color = c;
                    save = true;
                }
            }
            ui.add_space(space::SM);
            let mut rgb = [look.color.r(), look.color.g(), look.color.b()];
            let r = ui.color_edit_button_srgb(&mut rgb).on_hover_text(t!("Свой цвет", "Custom colour"));
            if r.changed() {
                look.color = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
                save = true;
            }
        });
        ui.add_space(space::XS);

        let slider = |ui: &mut egui::Ui, label: &str, v: &mut f32, lo: f32, hi: f32, pct: bool| -> (bool, bool) {
            ui.horizontal(|ui| {
                ui.add_sized(vec2(150.0, 20.0), egui::Label::new(theme::muted(label)));
                ui.spacing_mut().slider_width = 300.0;
                let mut s = egui::Slider::new(v, lo..=hi);
                if pct {
                    s = s.custom_formatter(|n, _| format!("{:.0}%", n * 100.0)).custom_parser(|t| t.trim_end_matches('%').trim().parse::<f64>().ok().map(|n| n / 100.0));
                }
                let r = ui.add(s);
                (r.changed(), r.drag_stopped() || (r.changed() && !r.dragged()))
            })
            .inner
        };
        theme::caption(ui, t!("Размер и прозрачность", "Size and opacity"));
        let (c1, s1) = slider(ui, t!("Размер", "Size"), &mut look.scale, 0.5, 2.5, true);
        let (c2, s2) = slider(ui, t!("Непрозрачность", "Opacity"), &mut look.opacity, 0.2, 1.0, true);
        ui.add_space(space::XS);

        theme::caption(ui, t!("Место на экране", "Position on screen"));
        ui.horizontal_wrapped(|ui| {
            for (ru, en, x, y) in PLACES {
                let on = (look.pos.0 - x).abs() < 0.005 && (look.pos.1 - y).abs() < 0.005;
                let kind = Kind::Toggle(on);
                if theme::button(ui, kind, if crate::i18n::is_en() { en } else { ru }, None).clicked() {
                    look.pos = (x, y);
                    save = true;
                }
            }
        });
        let (c3, s3) = slider(ui, t!("По горизонтали", "Horizontal"), &mut look.pos.0, 0.0, 1.0, true);
        let (c4, s4) = slider(ui, t!("По вертикали", "Vertical"), &mut look.pos.1, 0.0, 1.0, true);
        ui.label(theme::muted(t!(
            "Игрок в игре — примерно в центре экрана; «Над игроком» ставит стрелку чуть выше головы персонажа.",
            "In game the player is near the screen centre; “Above player” puts the arrow just above the character.",
        )).size(font::SMALL));
        save |= s1 || s2 || s3 || s4;
        let changed = save || c1 || c2 || c3 || c4;

        ui.add_space(space::SM);
        ui.horizontal(|ui| {
            if theme::button(ui, Kind::Primary, t!("Готово", "Done"), None).clicked() {
                *keep = false;
            }
            if theme::button(ui, Kind::Ghost, t!("Как было по умолчанию", "Reset to default"), None).clicked() {
                look = ArrowLook::from_cfg(&serde_json::json!({}));
                look.pos = (PLACES[1].2, PLACES[1].3);
                save = true;
            }
            if !self.cfg_on("overlay") {
                ui.label(theme::muted(t!("Стрелка сейчас выключена (кнопка в шапке)", "The arrow is off now (button in the header)")).size(font::SMALL));
            }
        });

        if changed || save {
            look.write(&mut self.cfg.data["overlay"]);
        }
        if save || !*keep {
            let _ = self.cfg.save();
        }
    }
}
