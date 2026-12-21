//! Обновление программы с GitHub: согласие при первом запуске, проверка в фоне (не чаще раза в сутки),
//! окно о новой версии, скачивание с ходом, замена файлов и перезапуск. Сеть — только в crate::updater
//! и только если пользователь разрешил проверку или сам нажал «Проверить обновления сейчас».

use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::sync::{Arc, Mutex};

use egui::RichText;
use serde_json::json;

use super::App;
use crate::paths;
use crate::ui::theme::{self, Kind, color, font, icon, space};
use crate::updater::{self, Progress, Release};
use crate::{t, tf};

#[derive(Default)]
pub(super) enum Upd {
    /// ничего не показываем
    #[default]
    Idle,
    /// «Проверять обновления на GitHub?» — ещё не ответили
    Consent,
    /// идёт проверка; manual — нажали «Проверить сейчас» (показываем ход и итог)
    Checking { rx: Receiver<Result<Release, String>>, manual: bool },
    UpToDate,
    Available(Release),
    /// скачивание и установка
    Working { rx: Receiver<Result<PathBuf, String>>, prog: Arc<Progress>, stage: Arc<Mutex<&'static str>>, version: String },
    Failed { msg: String, page: Option<String> },
}

#[derive(Default)]
pub(super) struct Updates {
    state: Upd,
    started: bool,
}

impl App {
    /// Первый кадр: уборка после прошлого обновления, окно согласия или фоновая проверка раз в сутки.
    fn updates_start(&mut self, ctx: &egui::Context) {
        self.upd.started = true;
        updater::cleanup_in_background(paths::program_dir());
        // проверка вида окон (--tab updates | updates-new), без сети
        let demo = match self.opts.tab.as_deref() {
            Some("updates") => Some(Upd::Consent),
            Some("updates-new") => Some(Upd::Available(demo_release())),
            _ => None,
        };
        if let Some(st) = demo {
            self.upd.state = st;
            return;
        }
        // снимки окна для проверки вида — без окон и без сети
        if self.opts.screenshot.is_some() {
            return;
        }
        match self.cfg.updates_check() {
            None => self.upd.state = Upd::Consent,
            Some(true) => {
                let age = chrono::Utc::now().timestamp() - self.cfg.updates_last_check();
                if !(0..updater::CHECK_EVERY_SECS).contains(&age) {
                    self.start_check(ctx, false);
                }
            }
            Some(false) => {}
        }
    }

    fn start_check(&mut self, ctx: &egui::Context, manual: bool) {
        let (tx, rx) = channel();
        let c = ctx.clone();
        let ok = std::thread::Builder::new().name("update-check".into()).spawn(move || {
            let _ = tx.send(updater::fetch_latest());
            c.request_repaint();
        });
        self.upd.state = match ok {
            Ok(_) => Upd::Checking { rx, manual },
            Err(e) if manual => Upd::Failed { msg: e.to_string(), page: None },
            Err(_) => Upd::Idle,
        };
    }

    fn start_install(&mut self, ctx: &egui::Context, rel: Release) {
        let prog = Arc::new(Progress::default());
        let stage = Arc::new(Mutex::new(t!("Готовлюсь…", "Preparing…")));
        let (tx, rx) = channel();
        let (p, s, c) = (prog.clone(), stage.clone(), ctx.clone());
        let version = rel.version.clone();
        let ok = std::thread::Builder::new().name("update-install".into()).spawn(move || {
            let r = updater::update_to(&rel, &paths::program_dir(), &p, &|st| *s.lock().unwrap() = st);
            let _ = tx.send(r);
            c.request_repaint();
        });
        self.upd.state = match ok {
            Ok(_) => Upd::Working { rx, prog, stage, version },
            Err(e) => Upd::Failed { msg: e.to_string(), page: None },
        };
    }

    fn set_update_check(&mut self, on: bool) {
        let _ = self.cfg.set_updates("check", json!(on));
    }

    /// Пункты меню «⋯».
    pub(super) fn updates_menu(&mut self, ui: &mut egui::Ui) {
        let mut on = self.cfg.updates_check() == Some(true);
        if ui.checkbox(&mut on, t!("Проверять обновления при запуске", "Check for updates at startup"))
            .on_hover_text(t!("Раз в сутки спрашивать у GitHub (api.github.com), нет ли новой версии",
                              "Once a day ask GitHub (api.github.com) whether a new version is out"))
            .changed() {
            self.set_update_check(on);
            if on {
                // включили — проверим при следующем запуске; сейчас — только если давно не проверяли
                let age = chrono::Utc::now().timestamp() - self.cfg.updates_last_check();
                if !(0..updater::CHECK_EVERY_SECS).contains(&age) && matches!(self.upd.state, Upd::Idle) {
                    self.start_check(&ui.ctx().clone(), false);
                }
            }
        }
        let busy = matches!(self.upd.state, Upd::Checking { .. } | Upd::Working { .. });
        if ui.add_enabled(!busy, egui::Button::new(tf!("Проверить обновления сейчас (у вас {})", "Check for updates now (you have {})",
                                                       updater::current_version()))).clicked() {
            self.start_check(&ui.ctx().clone(), true);
            ui.close();
        }
    }

    /// Опрос фоновых задач и окна обновления. Вызывается каждый кадр.
    pub(super) fn updates_ui(&mut self, ctx: &egui::Context) {
        if !self.upd.started {
            self.updates_start(ctx);
        }
        self.updates_poll(ctx);
        // мастер первого запуска открывается после ответа на вопрос о проверке обновлений, и только один раз
        if self.wizard_pending && !matches!(self.upd.state, Upd::Consent) && self.dialog.is_none() {
            self.wizard_pending = false;
            self.wizard = Some(0);
            self.cfg.data["wizard_done"] = json!(true);
            let _ = self.cfg.save();
        }
        // поверх других окон не лезем: подождём, пока закроют мастер или диалог
        let shown = match self.upd.state {
            Upd::Idle => false,
            Upd::Checking { manual, .. } => manual,
            _ => true,
        };
        if !shown || self.dialog.is_some() || self.wizard.is_some() || self.mapwiz.is_some() {
            return;
        }
        let state = std::mem::take(&mut self.upd.state);
        let modal = egui::Modal::new(egui::Id::unique("updates")).frame(theme::dialog_frame());
        let mut next: Option<Upd> = None;
        let resp = modal.show(ctx, |ui| {
            match &state {
                Upd::Idle => {}
                Upd::Consent => {
                    ui.set_max_width(500.0);
                    theme::dialog_title(ui, icon::CLOUD_ARROW_DOWN, t!("Проверять обновления на GitHub?", "Check for updates on GitHub?"), color::ACTION_TEXT);
                    ui.add(egui::Label::new(t!(
                        "Программа может раз в сутки при запуске узнавать, не вышла ли новая версия. Для этого она обратится \
                         только к api.github.com, а если вы решите обновиться — скачает архив релиза с github.com. \
                         О вас ничего не отправляется: в запросе только номер версии программы.",
                        "Once a day at startup the app can check whether a new version is out. It only contacts api.github.com, \
                         and, if you choose to update, downloads the release archive from github.com. Nothing about you is sent: \
                         the request carries only the app version.")).wrap());
                    ui.add_space(space::XS);
                    ui.add(egui::Label::new(theme::muted(t!(
                        "Без вашего согласия программа в интернет не ходит. Обновление ставится только по кнопке «Обновить». \
                         Решение можно поменять в меню «⋯».",
                        "Without your consent the app never goes online. An update is installed only when you press “Update”. \
                         You can change this later in the “⋯” menu."))).wrap());
                    ui.add_space(space::SM);
                    ui.horizontal(|ui| {
                        if theme::button(ui, Kind::Primary, t!("Да, проверять", "Yes, check"), None).clicked() {
                            self.set_update_check(true);
                            self.start_check(ctx, false);
                            next = Some(std::mem::take(&mut self.upd.state));
                        }
                        if theme::button(ui, Kind::Ghost, t!("Нет", "No"), None).clicked() {
                            self.set_update_check(false);
                            next = Some(Upd::Idle);
                        }
                    });
                }
                Upd::Checking { .. } => {
                    ui.set_width(380.0);
                    theme::dialog_title(ui, icon::ARROWS_CLOCKWISE, t!("Проверка обновлений", "Checking for updates"), color::ACTION_TEXT);
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(t!("Спрашиваю GitHub…", "Asking GitHub…"));
                    });
                }
                Upd::UpToDate => {
                    ui.set_max_width(420.0);
                    theme::dialog_title(ui, icon::CHECK_CIRCLE, t!("Обновлений нет", "No updates"), color::OK);
                    ui.label(tf!("У вас последняя версия: {}.", "You have the latest version: {}.", updater::current_version()));
                    ui.add_space(space::SM);
                    if theme::button(ui, Kind::Secondary, t!("Закрыть", "Close"), None).clicked() {
                        next = Some(Upd::Idle);
                    }
                }
                Upd::Available(rel) => {
                    ui.set_max_width(560.0);
                    theme::dialog_title(ui, icon::CLOUD_ARROW_DOWN, &tf!("Вышла версия {}", "Version {} is out", rel.version), color::ACTION_TEXT);
                    ui.label(theme::muted(tf!("У вас {}.", "You have {}.", updater::current_version())));
                    let body = updater::short_body(&rel.body, updater::BODY_LIMIT);
                    if !body.is_empty() {
                        ui.add_space(space::XS);
                        theme::card_frame().show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                                ui.add(egui::Label::new(RichText::new(body).size(font::SMALL + 1.0)).wrap());
                            });
                        });
                    }
                    if rel.sha256.is_none() {
                        ui.add_space(space::XS);
                        ui.add(egui::Label::new(RichText::new(t!(
                            "К релизу не приложен файл контрольной суммы — установить автоматически не получится, только скачать вручную.",
                            "The release has no checksum file, so it can't be installed automatically, only downloaded manually.")).color(color::BAD)).wrap());
                    }
                    if let Some(z) = &rel.zip {
                        ui.label(theme::muted(tf!("Архив: {}, {:.1} МБ. Папки data и profiles не трогаются.",
                                                  "Archive: {}, {:.1} MB. The data and profiles folders are left alone.",
                                                  z.name, z.size as f64 / 1048576.0)).size(font::SMALL));
                    }
                    ui.add_space(space::SM);
                    ui.horizontal(|ui| {
                        let can = cfg!(windows) && rel.zip.is_some() && rel.sha256.is_some();
                        if can {
                            if theme::button(ui, Kind::Primary, t!("Обновить", "Update"), None).clicked() {
                                self.start_install(ctx, rel.clone());
                                next = Some(std::mem::take(&mut self.upd.state));
                            }
                        } else if theme::button(ui, Kind::Primary, t!("Открыть страницу релиза", "Open the release page"), None).clicked() {
                            open_url(&rel.page);
                            next = Some(Upd::Idle);
                        }
                        if theme::button(ui, Kind::Secondary, t!("Позже", "Later"), None).clicked() {
                            next = Some(Upd::Idle);
                        }
                        if theme::button(ui, Kind::Ghost, t!("Пропустить эту версию", "Skip this version"), None).clicked() {
                            let _ = self.cfg.set_updates("skipped", json!(rel.version));
                            next = Some(Upd::Idle);
                        }
                    });
                }
                Upd::Working { prog, stage, version, .. } => {
                    ui.set_width(440.0);
                    theme::dialog_title(ui, icon::ARROWS_CLOCKWISE, &tf!("Обновление до {version}", "Updating to {version}"), color::ACTION_TEXT);
                    let st = *stage.lock().unwrap();
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(st);
                    });
                    let (done, total) = (prog.done.load(Ordering::Relaxed), prog.total.load(Ordering::Relaxed));
                    if total > 0 {
                        ui.add_space(space::XS);
                        theme::progress_bar(ui, done as f32 / total as f32, color::ACTION, 8.0);
                    }
                    if done > 0 {
                        let mb = |b: u64| b as f64 / 1048576.0;
                        let text = if total > 0 { tf!("{:.1} из {:.1} МБ", "{:.1} of {:.1} MB", mb(done), mb(total)) } else { tf!("{:.1} МБ", "{:.1} MB", mb(done)) };
                        ui.label(theme::muted(text).size(font::SMALL));
                    }
                    ui.add_space(space::SM);
                    // отменить можно только скачивание: замену файлов не прерываем
                    let downloaded = total > 0 && done >= total;
                    let cancelling = prog.cancel.load(Ordering::Relaxed);
                    if ui.add_enabled_ui(!cancelling && !downloaded, |ui| theme::button(ui, Kind::Ghost, t!("Отмена", "Cancel"), None)).inner.clicked() {
                        prog.cancel.store(true, Ordering::Relaxed);
                    }
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(150));
                }
                Upd::Failed { msg, page } => {
                    ui.set_max_width(520.0);
                    theme::dialog_title(ui, icon::WARNING, t!("Обновление не удалось", "Update failed"), color::BAD);
                    ui.add(egui::Label::new(msg.as_str()).wrap());
                    ui.add_space(space::SM);
                    ui.horizontal(|ui| {
                        if let Some(p) = page.as_ref().filter(|p| !p.is_empty()) {
                            if theme::button(ui, Kind::Secondary, t!("Открыть страницу релиза", "Open the release page"), None).clicked() {
                                open_url(p);
                                next = Some(Upd::Idle);
                            }
                        }
                        if theme::button(ui, Kind::Ghost, t!("Закрыть", "Close"), None).clicked() {
                            next = Some(Upd::Idle);
                        }
                    });
                }
            }
        });
        // Esc / щелчок мимо: «Позже» для предложения, закрыть для итогов; согласие и работа не закрываются
        if next.is_none() && resp.should_close() && matches!(state, Upd::Available(_) | Upd::UpToDate | Upd::Failed { .. }) {
            next = Some(Upd::Idle);
        }
        // кнопки могли запустить новую задачу (self.upd.state) — тогда она в next
        self.upd.state = next.unwrap_or(state);
    }

    fn updates_poll(&mut self, ctx: &egui::Context) {
        match &self.upd.state {
            Upd::Checking { rx, manual } => {
                let manual = *manual;
                let r = match rx.try_recv() {
                    Ok(r) => r,
                    Err(TryRecvError::Empty) => return,
                    Err(TryRecvError::Disconnected) => Err(t!("проверка прервалась", "the check was interrupted").into()),
                };
                self.upd.state = match r {
                    Ok(rel) => {
                        let _ = self.cfg.set_updates("last_check", json!(chrono::Utc::now().timestamp()));
                        let newer = updater::is_newer(&rel.version, updater::current_version());
                        crate::perf::log(&format!("обновления: на GitHub {}, у нас {}", rel.version, updater::current_version()));
                        if newer && (manual || rel.version != self.cfg.updates_skipped()) {
                            Upd::Available(rel)
                        } else if manual {
                            Upd::UpToDate
                        } else {
                            Upd::Idle
                        }
                    }
                    Err(e) => {
                        crate::perf::log(&format!("обновления: проверка не удалась: {e}"));
                        if manual { Upd::Failed { msg: e, page: None } } else { Upd::Idle }
                    }
                };
            }
            Upd::Working { rx, version, .. } => {
                let r = match rx.try_recv() {
                    Ok(r) => r,
                    Err(TryRecvError::Empty) => return,
                    Err(TryRecvError::Disconnected) => Err(t!("обновление прервалось", "the update was interrupted").into()),
                };
                let page = Some(format!("https://github.com/{}/releases/tag/v{version}", updater::REPO));
                self.upd.state = match r {
                    Ok(exe) => match std::process::Command::new(&exe).current_dir(paths::program_dir()).spawn() {
                        Ok(_) => {
                            crate::perf::log("обновление: новая версия запущена, закрываюсь");
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                            Upd::Idle
                        }
                        Err(e) => Upd::Failed {
                            msg: tf!("Обновление установлено, но новую версию не удалось запустить ({e}). Закройте программу и откройте её снова.",
                                     "The update is installed but the new version could not be started ({e}). Close the app and open it again."),
                            page: None,
                        },
                    },
                    Err(e) => Upd::Failed { msg: e, page },
                };
            }
            _ => {}
        }
    }
}

/// Пример релиза для снимка окна.
fn demo_release() -> Release {
    let v = "9.9.9";
    let zip = format!("SvinoPonos-{v}-windows-x64.zip");
    let url = format!("{}v{v}/{zip}", updater::DOWNLOAD_PREFIX);
    Release {
        tag: format!("v{v}"),
        version: v.into(),
        name: format!("SvinoPonos {v}"),
        body: "**SvinoPonos 9.9.9**\n\nЧто нового:\n- обновление с GitHub по согласию;\n- данные рядом с программой.".into(),
        page: format!("https://github.com/{}/releases/tag/v{v}", updater::REPO),
        sha256: Some(updater::Asset { name: format!("{zip}.sha256"), url: format!("{url}.sha256"), size: 100 }),
        zip: Some(updater::Asset { name: zip, url, size: 31024704 }),
    }
}

/// Открыть страницу релиза в браузере по умолчанию (по кнопке пользователя).
fn open_url(url: &str) {
    if url.starts_with("https://github.com/") {
        crate::ui::open_url(url);
    }
}
