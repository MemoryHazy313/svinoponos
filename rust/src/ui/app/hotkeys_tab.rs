//! Вкладка «Горячие клавиши» (как hotkeys_tab.py): у каждой команды своё сочетание, меняется нажатием.
//! Ловится любая клавиша (и одна F1–F24 без Ctrl/Alt) и средняя/боковые кнопки мыши.

use egui::{Key, PointerButton, RichText};
use serde_json::json;

use super::App;
use crate::hotkeys::{self, COMMANDS};
use crate::ui::theme::{self, Kind, color, font, space, icon};
use crate::{t, tf};

/// Имя клавиши egui → имя, которое понимает hotkeys::normalize.
fn key_name(k: Key) -> Option<String> {
    let n = k.name();
    Some(match k {
        Key::ArrowUp => "Up".into(),
        Key::ArrowDown => "Down".into(),
        Key::ArrowLeft => "Left".into(),
        Key::ArrowRight => "Right".into(),
        Key::Escape => return None,
        _ if n.len() == 1 => n.to_uppercase(),
        _ => n.to_string(),
    })
}

fn prefix(m: egui::Modifiers) -> String {
    let mut s = String::new();
    if m.ctrl {
        s.push_str("Ctrl+");
    }
    if m.alt {
        s.push_str("Alt+");
    }
    if m.shift {
        s.push_str("Shift+");
    }
    if m.mac_cmd {
        s.push_str("Win+");
    }
    s
}

impl App {
    /// Пока идёт запись сочетания — перехватываем ввод раньше всего остального окна.
    pub(super) fn capture_hotkey(&mut self, ctx: &egui::Context) {
        let Some(cmd) = self.hk_capture else { return };
        let mut got: Option<Option<String>> = None; // Some(None) — отмена
        ctx.input(|i| {
            for e in &i.events {
                match e {
                    egui::Event::Key { key, pressed: true, modifiers, .. } => {
                        got = Some(key_name(*key).map(|n| prefix(*modifiers) + &n));
                    }
                    egui::Event::PointerButton { button, pressed: true, modifiers, .. } => {
                        got = Some(match button {
                            PointerButton::Extra1 => Some(prefix(*modifiers) + "Mouse4"),
                            PointerButton::Extra2 => Some(prefix(*modifiers) + "Mouse5"),
                            PointerButton::Middle => Some(prefix(*modifiers) + "MouseMiddle"),
                            _ => None, // левая и правая заняты интерфейсом: это отмена
                        });
                    }
                    _ => {}
                }
            }
        });
        if let Some(r) = got {
            self.hk_capture = None;
            if let Some(text) = r {
                self.apply_hotkey(cmd, &text);
            }
            // нажатие не должно сработать как обычная команда окна (Ctrl+Z и т. п.)
            ctx.input_mut(|i| i.events.clear());
        }
    }

    fn apply_hotkey(&mut self, key: &str, text: &str) {
        let title = COMMANDS.iter().find(|c| c.key == key).map_or("", |c| c.name());
        let norm = match hotkeys::normalize(text) {
            Ok(n) => n,
            Err(e) => {
                self.hk_msg = (tf!("«{title}»: {e}", "“{title}”: {e}"), false);
                return;
            }
        };
        let eff = hotkeys::effective(&self.cfg.data["hotkeys"]);
        if let Some((other, _)) = eff.iter().find(|(k, v)| k != key && *v == norm) {
            let ot = COMMANDS.iter().find(|c| c.key == other).map_or("", |c| c.name());
            self.hk_msg = (tf!("{norm} уже занято командой «{ot}». Выберите другое сочетание.", "{norm} is already used by “{ot}”. Pick another key."), false);
            return;
        }
        self.cfg.data["hotkeys"][key] = json!(norm);
        let _ = self.cfg.save();
        self.hk_msg = (tf!("«{title}»: {norm}", "“{title}”: {norm}"), true);
        self.restart_hotkeys();
    }

    /// Перезанять клавиши с новыми сочетаниями (на следующем кадре).
    pub(super) fn restart_hotkeys(&mut self) {
        if let Some(mut h) = self.hk.take() {
            h.stop();
        }
        self.hk_check = std::time::Instant::now() - std::time::Duration::from_secs(5);
    }

    fn hk_state(&self, key: &str, value: &str) -> (&'static str, egui::Color32) {
        if !cfg!(windows) {
            return (t!("Только в Windows", "Windows only"), color::TEXT_MUTED);
        }
        match &self.hk {
            None => (t!("· включится, когда игра в фокусе", "· becomes active when the game is in focus"), color::TEXT_MUTED),
            Some(h) if h.failed.iter().any(|f| f == value) => (t!("✗ сочетание не распознано — выберите другое", "✗ combination not recognised: pick another"), color::BAD),
            Some(h) if h.polled.contains(&hotkeys::hk_id(key)) && !hotkeys::has_mouse(value) => {
                (t!("✓ работает · эту клавишу видит и другая программа", "✓ works · another program also sees this key"), color::WARN)
            }
            Some(_) => (t!("✓ работает", "✓ works"), color::OK),
        }
    }

    pub(super) fn hotkeys_tab(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.set_max_width(980.0);
            theme::dialog_title(ui, icon::KEYBOARD, t!("Горячие клавиши", "Hotkeys"), color::ACTION_TEXT);
            ui.add(egui::Label::new(theme::muted(t!(
                "Нажмите на поле справа, а затем нужную клавишу (подойдёт и одна F1–F24 без Ctrl и Alt) или боковую либо \
                 среднюю кнопку мыши. Сочетание сохранится и заработает сразу. Клавиши клавиатуры срабатывают поверх игры, \
                 и игра их уже не получает, поэтому берите свободную. Клик мышью всё равно дойдёт до игры.",
                "Click the field on the right, then press the key you want (a single F1–F24 is fine, no Ctrl or Alt needed) \
                 or a side or middle mouse button. It is saved and works at once. Keyboard hotkeys work over the game and \
                 the game no longer receives them, so pick a free one. Mouse clicks still reach the game.",
            ))).wrap());
            ui.add_space(space::MD);
            let eff = hotkeys::effective(&self.cfg.data["hotkeys"]);
            for c in COMMANDS {
                let value = eff.iter().find(|(k, _)| k == c.key).map(|(_, v)| v.clone()).unwrap_or_default();
                theme::card_frame().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.set_width(220.0);
                            ui.label(RichText::new(c.name()).font(theme::semibold(font::TITLE)));
                            ui.label(theme::muted(c.about()).size(font::SMALL));
                        });
                        let capturing = self.hk_capture == Some(c.key);
                        let text = if capturing { t!("Нажмите клавишу или кнопку мыши…", "Press a key or a mouse button…").to_string() } else { hotkeys::display(&value) };
                        let kind = if capturing { Kind::Toggle(true) } else { Kind::Field };
                        if theme::button(ui, kind, &text, Some(260.0)).on_hover_text(t!("Нажмите, затем клавишу или кнопку мыши. Esc — отмена", "Click, then press a key or a mouse button. Esc cancels")).clicked() {
                            self.hk_capture = Some(c.key);
                        }
                        ui.add_space(space::MD);
                        let (st, col) = self.hk_state(c.key, &value);
                        ui.vertical(|ui| {
                            ui.set_width(300.0);
                            ui.label(RichText::new(st).size(font::SMALL).color(col));
                            if hotkeys::is_bare(&value) && !hotkeys::has_mouse(&value) {
                                ui.label(RichText::new(t!("Игра не получит эту клавишу, пока сочетание активно", "The game will not get this key while the hotkey is active")).size(font::SMALL).color(color::WARN));
                            }
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if theme::button(ui, Kind::Ghost, t!("Сбросить", "Reset"), None).on_hover_text(tf!("Вернуть {}", "Restore {}", c.default)).clicked() {
                                self.apply_hotkey(c.key, c.default);
                            }
                        });
                    });
                });
                ui.add_space(space::XS);
            }
            ui.add_space(space::SM);
            let mut only = self.cfg.data["hotkeys"]["only_in_game"].as_bool().unwrap_or(true);
            if theme::switch(ui, &mut only, t!("Работают только когда игра в фокусе (в других окнах клавиши свободны)",
                                            "Active only when the game is in focus (the keys stay free in other windows)"))
                .on_hover_text(t!("Рекомендуется: одиночные клавиши не будут перехватываться в чате, браузере и т. д.",
                                  "Recommended: single keys will not be intercepted in chat, the browser and so on.")).changed() {
                self.cfg.data["hotkeys"]["only_in_game"] = json!(only);
                let _ = self.cfg.save();
                self.restart_hotkeys();
            }
            if !self.hk_msg.0.is_empty() {
                ui.label(RichText::new(&self.hk_msg.0).color(if self.hk_msg.1 { color::OK } else { color::BAD }));
            }
            ui.add_space(space::SM);
            if theme::button(ui, Kind::Ghost, t!("Сбросить все", "Reset all"), None).clicked() {
                for c in COMMANDS {
                    self.cfg.data["hotkeys"][c.key] = json!(c.default);
                }
                let _ = self.cfg.save();
                self.hk_msg = (t!("Все сочетания сброшены на стандартные", "All hotkeys were reset to the defaults").into(), true);
                self.restart_hotkeys();
            }
        });
    }
}
