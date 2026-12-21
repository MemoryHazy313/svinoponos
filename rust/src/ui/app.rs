//! Главное окно: верхняя панель (профиль, вкладки, состояние, «Старт»), слева маршруты и фильтры,
//! в центре карта, справа цель и очередь. Логика — как в Python-версии (main_window.py).

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};
use std::time::Instant;

use egui::{Align, Color32, Layout, RichText, vec2};
use serde_json::{Value, json};

use super::map::{MapView, Scene};
use super::overlay::{ArrowInfo, MinimapScene, Overlays};
use super::theme::{self, Kind, color, font, icon, size, space};
use crate::autocollect::{AutoCollector, Context, Decision};
use crate::config::{Config, EFFICIENT, UNCONFIRMED, UNCONFIRMED_STATUSES};
use crate::importer::REMOVED_ON_TRACKER;
use crate::exploration;
use crate::glossary;
use crate::hotkeys;
use crate::locator::{Geometry, Locator, Reference};
use crate::markers::{self, Filter, Marker, Types};
use crate::navigation::{PlayerPose, Router, bearing, relative_angle};
use crate::paths;
use crate::planner::{self, Plan};
use crate::profile::{self, Profile};
use crate::winapi::{self, GameWindow};
use crate::GAME_PROCESS;
use crate::i18n::{self, tr};
use crate::{t, tf};
use crate::worker::{Event, Worker};

mod arrow_settings;
mod calibration;
mod hotkeys_tab;
mod map_wizard;
mod markers_tab;
mod updates;

use markers_tab::Dialog;
use super::markerstyle::MarkerStyle;

/// сколько секунд позиций держим и насколько назад от появления награды ищем точку
const TRAIL_SECS: f64 = 3.0;
const REWARD_LOOKBACK: f64 = 2.0;

const LOCAL_UID: &str = "local";
const QUEUE_LIMIT: usize = 300;

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Map,
    Markers,
    Hotkeys,
    Calibration,
}

#[derive(Clone, Copy, PartialEq)]
enum QueueView {
    Remaining,
    Postponed,
    Review,
    Collected,
}

impl QueueView {
    const ALL: [QueueView; 4] = [QueueView::Remaining, QueueView::Postponed, QueueView::Review, QueueView::Collected];
    fn title(self) -> &'static str {
        match self {
            QueueView::Remaining => t!("Осталось", "Left"),
            QueueView::Postponed => t!("Отложено", "Postponed"),
            QueueView::Review => t!("Проверка", "Review"),
            QueueView::Collected => t!("Взято", "Collected"),
        }
    }
    fn state(self) -> &'static str {
        match self {
            QueueView::Remaining => "remaining",
            QueueView::Postponed => "postponed",
            QueueView::Review => "review",
            QueueView::Collected => "collected",
        }
    }
}

struct RouteCard {
    name: String,
    left: usize,
    total: usize,
}

enum Engine {
    Off,
    Starting(Receiver<Result<Reference, String>>),
    On(Worker),
}

/// Что показывает верхняя панель про чтение экрана.
#[derive(Default)]
struct Live {
    game: Option<bool>,
    minimap: Option<bool>,
    last_fix: Option<Instant>,
    note: String,
}

pub struct Options {
    /// снимок окна в файл через N кадров и выход (для проверки вида без экрана)
    pub screenshot: Option<PathBuf>,
    /// показать цель/позицию для снимка
    pub demo_pose: Option<(f64, f64, f64)>,
    /// нарисовать наложения прямо в окне (проверка вида без игры)
    pub overlay_preview: bool,
    /// открыть вкладку: map | markers | hotkeys
    pub tab: Option<String>,
    /// кадр для калибровки (проверка вида)
    pub calib_image: Option<PathBuf>,
}

pub struct App {
    cfg: Config,
    markers: Vec<Marker>,
    data_file: String,
    /// полный путь открытой базы (основа для «Обновить точки из кэша браузеров»)
    data_path: Option<PathBuf>,
    profile: Profile,
    profiles: Vec<String>,
    tab: Tab,
    map: MapView,
    router: Router,
    plan: Option<Plan>,
    plan_sig: Option<String>,
    plan_job: Option<(String, Receiver<Plan>)>,
    pose: Option<PlayerPose>,
    /// позиции за последние секунды: награда читается с задержкой, а в полёте игрок уже далеко от точки
    trail: std::collections::VecDeque<(Instant, PlayerPose)>,
    target: Option<Marker>,
    search: String,
    queue_view: QueueView,
    routes: Vec<RouteCard>,
    pool: Vec<Marker>,
    state: HashMap<i64, String>,
    dirty: bool,
    engine: Engine,
    live: Live,
    auto: AutoCollector,
    hk_rx: Receiver<i32>,
    hk_tx: std::sync::mpsc::Sender<i32>,
    hk: Option<winapi::HotkeyListener>,
    hk_check: Instant,
    overlays: Overlays,
    hk_capture: Option<&'static str>,
    style: MarkerStyle,
    dialog: Option<Dialog>,
    /// шаг мастера первого запуска
    wizard: Option<usize>,
    /// мастер первого запуска ждёт ответа на вопрос о проверке обновлений
    wizard_pending: bool,
    /// мастер «Обновить карту с трекера»
    mapwiz: Option<map_wizard::MapWiz>,
    calib: Option<calibration::Calib>,
    hk_msg: (String, bool),
    game_win: Option<GameWindow>,
    pose_log: Instant,
    status: (String, Instant),
    frames: u32,
    opts: Options,
    shot_sent: bool,
    /// обновление с GitHub (согласие, проверка, установка)
    upd: updates::Updates,
}

fn s(v: &Value) -> String {
    v.as_str().unwrap_or("").to_string()
}

impl App {
    pub fn new(cc: &eframe::CreationContext, opts: Options) -> App {
        theme::apply(&cc.egui_ctx);
        let cfg = Config::open_default();
        i18n::set_from_config(&cfg.data);
        // новый компьютер: база точек и карта — из exe
        for what in paths::ensure_bundled_data() {
            crate::perf::log(&format!("распакованы встроенные данные: {what}"));
        }
        let csv = cfg.data.get("data_file").and_then(Value::as_str).map(PathBuf::from).filter(|p| p.is_file())
            .or_else(|| paths::find_data_file("markers_merged.csv"))
            .or_else(|| paths::find_data_file("markers_cleaned.csv"));
        let (markers, data_file) = match csv.as_ref().map(|p| markers::load_markers(p)) {
            Some(Ok((m, _))) => (m, csv.as_ref().unwrap().file_name().unwrap().to_string_lossy().to_string()),
            Some(Err(e)) => (vec![], tf!("ошибка базы: {e}", "database error: {e}")),
            None => (vec![], t!("база точек не найдена", "markers database not found").into()),
        };
        let uid = cfg.data.get("last_profile").and_then(Value::as_str).unwrap_or(LOCAL_UID).to_string();
        let profile = Profile::open(&uid, None).or_else(|_| Profile::open(LOCAL_UID, None)).expect("профиль");
        let tiles = [paths::map_tiles_dir(), std::env::current_dir().unwrap_or_default().join("data").join("map")]
            .into_iter()
            .find(|d| d.join("0_0.webp").is_file() || d.join("0_0.png").is_file())
            .unwrap_or_else(paths::map_tiles_dir);
        let hold = cfg.nav().get("hold_distance").and_then(Value::as_f64);
        let mut router = Router::new(hold);
        router.mode = cfg.nav().get("route_mode").and_then(Value::as_str).unwrap_or("plan").to_string();

        let (hk_tx, hk_rx) = channel();
        let mut app = App {
            profiles: profile::known_profiles(None),
            cfg,
            markers,
            data_path: csv.clone().filter(|p| p.is_file()),
            data_file,
            profile,
            tab: Tab::Map,
            map: MapView::new(tiles),
            router,
            plan: None,
            plan_sig: None,
            plan_job: None,
            pose: None,
            trail: std::collections::VecDeque::new(),
            target: None,
            search: String::new(),
            queue_view: QueueView::Remaining,
            routes: vec![],
            pool: vec![],
            state: HashMap::new(),
            dirty: true,
            engine: Engine::Off,
            live: Live::default(),
            auto: AutoCollector::default(),
            hk_rx,
            hk_tx,
            hk: None,
            hk_check: Instant::now() - std::time::Duration::from_secs(5),
            overlays: Overlays::default(),
            hk_capture: None,
            style: MarkerStyle::from_config(&serde_json::Value::Null),
            dialog: None,
            wizard: None,
            wizard_pending: false,
            mapwiz: None,
            calib: None,
            hk_msg: (String::new(), true),
            game_win: None,
            pose_log: Instant::now(),
            status: (String::new(), Instant::now()),
            frames: 0,
            opts,
            shot_sent: false,
            upd: Default::default(),
        };
        app.style = MarkerStyle::from_config(&app.cfg.data["marker_style"]);
        // данные переехали из %LOCALAPPDATA% в data рядом с программой — сообщаем, как и о распаковке
        if let Some(m) = paths::migration() {
            crate::perf::log(&format!("данные перенесены: {} -> {}, файлов {}", m.from.display(), m.to.display(), m.copied));
            for e in &m.errors {
                crate::perf::log(&format!("перенос данных, ошибка: {e}"));
            }
            app.say(if m.errors.is_empty() {
                tf!("Данные перенесены в {} (файлов: {})", "Data moved to {} ({} files)", m.to.display(), m.copied)
            } else {
                tf!("Данные перенесены в {} не полностью, ошибок: {} — см. журнал", "Data moved to {} with {} errors, see the log",
                    m.to.display(), m.errors.len())
            });
        }
        // мастер — только при первом запуске и после вопроса о проверке обновлений (см. updates_ui)
        if !app.cfg.data["wizard_done"].as_bool().unwrap_or(false) && app.opts.screenshot.is_none() {
            app.wizard_pending = true;
        }
        app.tab = match app.opts.tab.as_deref() {
            Some("markers") => Tab::Markers,
            Some("hotkeys") => Tab::Hotkeys,
            Some("calibration") => Tab::Calibration,
            Some("wizard") => {
                app.wizard = Some(0);
                Tab::Map
            }
            Some("progress") => {
                app.dialog = Some(Dialog::Progress);
                Tab::Map
            }
            Some("arrow") => {
                app.dialog = Some(Dialog::Arrow);
                Tab::Map
            }
            Some("mapwiz") => {
                app.mapwiz = Some(map_wizard::MapWiz::Intro);
                Tab::Map
            }
            Some("mapwiz-markers") => {
                app.mapwiz = Some(map_wizard::MapWiz::Markers);
                Tab::Map
            }
            Some("mapwiz-guide") => {
                app.mapwiz = Some(map_wizard::MapWiz::MarkersGuide(map_wizard::Browser::OperaGx));
                Tab::Map
            }
            Some("mapwiz-check") => {
                app.mapwiz = Some(map_wizard::MapWiz::Checked(crate::mapupdate::check(&paths::map_tiles_dir())));
                Tab::Map
            }
            Some("about") => {
                app.dialog = Some(Dialog::About);
                Tab::Map
            }
            Some("update") => {
                app.dialog = Some(Dialog::UpdateAsk);
                Tab::Map
            }
            Some("update-run") => {
                app.start_update();
                Tab::Map
            }
            _ => Tab::Map,
        };
        if let Some((x, y, h)) = app.opts.demo_pose {
            let mut p = PlayerPose::at(x, y);
            p.heading = Some(h);
            app.pose = Some(p);
        }
        if !app.markers.is_empty() {
            let (mut lo, mut hi) = (egui::pos2(f32::MAX, f32::MAX), egui::pos2(f32::MIN, f32::MIN));
            for m in &app.markers {
                lo = lo.min(egui::pos2(m.x as f32, m.y as f32));
                hi = hi.max(egui::pos2(m.x as f32, m.y as f32));
            }
            app.map.bounds = Some(egui::Rect::from_min_max(lo, hi));
        }
        if !app.profiles.contains(&app.profile.uid) {
            app.profiles.insert(0, app.profile.uid.clone());
        }
        app.carry_duplicates();
        app
    }

    // ------------------------------------------------------------ данные
    fn nav_str(&self, k: &str) -> String {
        self.cfg.nav().get(k).map(s).unwrap_or_default()
    }

    fn preset(&self) -> String {
        let p = self.nav_str("preset");
        if p.is_empty() { "Сундуки".into() } else { p }
    }

    fn show_collected(&self) -> bool {
        self.cfg.nav().get("show_collected").and_then(Value::as_bool).unwrap_or(false)
    }

    /// Цепочка «каждый раз к ближайшей» от цели: для линии маршрута в режиме «Ближайшая точка».
    fn nearest_chain(&self, n: usize) -> Vec<Marker> {
        let Some(first) = self.target.clone() else { return vec![] };
        let postponed = self.postponed();
        let mut left: Vec<Marker> = self.active().into_iter().filter(|m| m.id != first.id && !postponed.contains(&m.id)).collect();
        let mut out = vec![first];
        while out.len() < n && !left.is_empty() {
            let last = out.last().unwrap();
            let (i, _) = left.iter().enumerate()
                .map(|(i, m)| (i, m.dist2d(last.x, last.y)))
                .min_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
            out.push(left.swap_remove(i));
        }
        out
    }

    /// Взятые точки маршрута для мини-карты, если их показывать.
    fn collected_shown(&self) -> Vec<Marker> {
        if !self.show_collected() {
            return vec![];
        }
        self.pool.iter().filter(|m| self.state.get(&m.id).map(String::as_str) == Some("collected")).cloned().collect()
    }

    /// «Эффективный» (порядок от планировщика) или «Ближайшая точка»; ближайшая не ждёт планировщик.
    fn set_route_mode(&mut self, mode: &str) {
        if self.router.mode == mode {
            return;
        }
        self.router.mode = mode.to_string();
        self.router.unlock();
        self.set_nav("route_mode", json!(mode));
        self.say(if mode == "nearest" { t!("Порядок: всегда к ближайшей точке", "Order: always the nearest point").into() }
                 else { t!("Порядок: эффективный маршрут", "Order: efficient route").into() });
        self.retarget();
    }

    /// Отметки убранных дублей базы переносятся на оставленные записи (после загрузки базы и смены профиля).
    fn carry_duplicates(&mut self) {
        let ch = markers::carry_statuses(&markers::aliases(), |id| self.profile.status(id).to_string());
        if !ch.is_empty() {
            match self.profile.apply_many(&ch, "base duplicates") {
                Ok(n) => crate::perf::log(&format!("дубли базы: перенесено отметок {n}")),
                Err(e) => crate::perf::log(&format!("дубли базы: отметки не перенесены: {e}")),
            }
            self.dirty = true;
        }
    }

    fn set_nav(&mut self, k: &str, v: Value) {
        let _ = self.cfg.set_nav(k, v);
        self.dirty = true;
    }

    fn st(&self, id: i64) -> String {
        self.profile.status(id).to_string()
    }

    /// Точки маршрута (как _pool_for): у «Эффективного способа» слой не ограничивается, лишние отбрасываются.
    fn pool_for(&self, preset: &str) -> Vec<Marker> {
        let types = self.cfg.presets().into_iter().find(|(n, _)| n == preset).and_then(|(_, t)| t);
        let efficient = preset == EFFICIENT;
        let district = self.nav_str("district");
        let layer = self.nav_str("layer");
        // «Неподтверждённые» — только спорные и пропавшие с трекера; в остальных маршрутах пропавших нет никогда
        let statuses: HashSet<String> = if preset == UNCONFIRMED {
            UNCONFIRMED_STATUSES.iter().map(|s| s.to_string()).collect()
        } else {
            let mut s: HashSet<String> = self.cfg.nav().get("statuses").and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect()).unwrap_or_default();
            if s.is_empty() {
                // пустой фильтр значит «любой статус» — кроме пропавших
                s = markers::KNOWN_STATUSES.iter().map(|s| s.to_string()).collect();
            }
            s.remove(REMOVED_ON_TRACKER);
            s
        };
        let f = Filter {
            types: Types::from_preset(types.map(|s| s.into_iter().collect::<Vec<_>>()).as_deref()),
            districts: (!district.is_empty()).then(|| [district].into()),
            layer: if efficient || layer.is_empty() { None } else { Some(layer) },
            statuses: Some(statuses),
            id_query: None,
        };
        let base: Vec<Marker> = markers::filter_markers(&self.markers, &f).into_iter().cloned().collect();
        if !efficient {
            return base;
        }
        let st = |id: i64| self.st(id);
        let active: Vec<Marker> = base.iter().filter(|m| matches!(st(m.id).as_str(), "remaining" | "postponed")).cloned().collect();
        let keep: HashSet<i64> = exploration::quota_active(&self.markers, st, glossary::district_en, &active).iter().map(|m| m.id).collect();
        base.into_iter().filter(|m| keep.contains(&m.id) || matches!(st(m.id).as_str(), "collected" | "review")).collect()
    }

    fn refresh(&mut self) {
        if !self.dirty {
            return;
        }
        self.dirty = false;
        self.state = self.markers.iter().map(|m| (m.id, self.st(m.id))).collect();
        let mut names: Vec<String> = self.cfg.presets().into_iter().map(|(n, _)| n).collect();
        if let Some(i) = names.iter().position(|n| n == EFFICIENT) {
            let e = names.remove(i);
            names.insert(0, e);
        }
        self.routes = names
            .into_iter()
            .map(|name| {
                let pool = self.pool_for(&name);
                let left = pool.iter().filter(|m| matches!(self.state[&m.id].as_str(), "remaining" | "postponed")).count();
                RouteCard { total: pool.len(), left, name }
            })
            .collect();
        self.pool = self.pool_for(&self.preset());
        self.ensure_plan();
        self.retarget();
    }

    fn active(&self) -> Vec<Marker> {
        self.pool.iter().filter(|m| matches!(self.state.get(&m.id).map(String::as_str), Some("remaining" | "postponed"))).cloned().collect()
    }

    fn postponed(&self) -> HashSet<i64> {
        self.pool.iter().filter(|m| self.state.get(&m.id).map(String::as_str) == Some("postponed")).map(|m| m.id).collect()
    }

    /// Порядок обхода строится в фоне; пока его нет — к ближайшей.
    fn ensure_plan(&mut self) {
        if self.router.mode != "plan" {
            return;
        }
        let active = self.active();
        let sig = format!("{}|{}|{}|{}|{}", self.preset(), self.nav_str("district"), self.nav_str("layer"), self.profile.uid, self.markers.len());
        if self.plan_sig.as_deref() != Some(&sig) {
            self.router.set_plan(&[]);
            self.plan = None;
        }
        let missing = self.plan_sig.as_deref() != Some(&sig) || active.iter().any(|m| !self.router.rank.contains_key(&m.id));
        if missing && self.plan_job.is_none() && !active.is_empty() {
            let start = self.pose.as_ref().map(|p| (p.x, p.y));
            let layer = match self.nav_str("layer") {
                l if self.pose.is_none() && !l.is_empty() => l,
                _ => "surface".to_string(),
            };
            let (tx, rx) = channel();
            std::thread::Builder::new().name("plan".into()).spawn(move || {
                // до 3 с полной загрузки одного ядра — пусть уступает игре
                winapi::lower_thread_priority(-1);
                let _ = tx.send(planner::plan_route(&active, start, &layer, 600.0, 3.0));
            }).ok();
            self.plan_job = Some((sig, rx));
        }
    }

    fn poll_plan(&mut self) {
        let Some((sig, rx)) = &self.plan_job else { return };
        if let Ok(plan) = rx.try_recv() {
            self.router.set_plan(&plan.order);
            self.plan_sig = Some(sig.clone());
            self.plan = Some(plan);
            self.plan_job = None;
            self.retarget();
        }
    }

    fn retarget(&mut self) {
        // выбранная вручную взятая точка держится целью, пока её не вернут или не выберут другую
        if self.router.locked && self.router.current.as_ref().is_some_and(|c| self.st(c.id) == "collected") {
            self.target = self.router.current.clone();
            return;
        }
        let active = self.active();
        self.target = self.router.pick(&active, self.pose.as_ref(), &self.postponed());
    }

    fn mark(&mut self, id: i64, status: &str) {
        match self.profile.set_status(id, status, true) {
            Ok(true) => {
                crate::perf::log(&format!("mark #{id} {status}"));
                self.say(format!("#{id}: {}", profile::status_name(status)));
                self.router.unlock();
                self.dirty = true;
            }
            Ok(false) => {}
            Err(e) => self.say(tf!("Не сохранил отметку: {e}", "Could not save the mark: {e}")),
        }
    }

    /// Последняя отметка «взято», которая всё ещё взята.
    fn last_collected(&self) -> Option<i64> {
        self.profile.history.iter().rev().filter(|h| h["to"].as_str() == Some("collected")).filter_map(|h| h["id"].as_i64()).find(|id| self.st(*id) == "collected")
    }

    /// Вернуть точку из «взято» в «осталось» и сделать её целью.
    fn uncollect(&mut self, id: Option<i64>) {
        let Some(id) = id else {
            self.say(t!("Нет взятых точек, которые можно вернуть", "No collected points to return").to_string());
            return;
        };
        if self.st(id) != "collected" {
            return;
        }
        self.mark(id, "remaining");
        if let Some(m) = self.markers.iter().find(|m| m.id == id).cloned() {
            self.router.lock(Some(m.clone()));
            self.target = Some(m);
        }
        self.say(tf!("#{} снова не взята", "#{} is not collected again", id));
    }

    fn undo(&mut self) {
        if let Some(ch) = self.profile.undo() {
            self.say(tf!("Отменено: #{} снова «{}»", "Undone: #{} is back to “{}”", ch.marker_id, profile::status_name(&ch.old)));
            self.dirty = true;
        }
    }

    fn say(&mut self, text: String) {
        self.status = (text, Instant::now());
    }

    fn switch_profile(&mut self, uid: &str) {
        if uid == self.profile.uid {
            return;
        }
        if let Ok(p) = Profile::open(uid, None) {
            self.profile = p;
            self.cfg.data["last_profile"] = json!(uid);
            let _ = self.cfg.save();
            if !self.profiles.iter().any(|u| u == uid) {
                self.profiles.push(uid.to_string());
            }
            self.say(tf!("Профиль: {}", "Profile: {}", profile_title(uid)));
            self.carry_duplicates();
            self.dirty = true;
        }
    }

    // ------------------------------------------------------------ чтение экрана
    fn toggle_engine(&mut self) {
        match std::mem::replace(&mut self.engine, Engine::Off) {
            Engine::Off => {
                let tiles = paths::map_tiles_dir();
                let (tx, rx) = channel();
                std::thread::spawn(move || {
                    let dirs = [tiles, std::env::current_dir().unwrap_or_default().join("data").join("map")];
                    let r = dirs.iter().find(|d| d.join("0_0.webp").is_file() || d.join("0_0.png").is_file())
                        .map_or(Err(t!("нет тайлов карты", "no map tiles").to_string()), |d| Reference::load(d));
                    let _ = tx.send(r);
                });
                self.engine = Engine::Starting(rx);
                self.say(t!("Запускаю чтение экрана…", "Starting screen reading…").into());
            }
            Engine::Starting(_) => {}
            Engine::On(w) => {
                // остановка ждёт потоки — не в потоке окна
                std::thread::spawn(move || drop(w));
                self.live = Live::default();
                self.say(t!("Чтение экрана остановлено", "Screen reading stopped").into());
            }
        }
    }

    /// Перезапустить чтение экрана, если оно включено (новая карта — новый эталон).
    pub(super) fn restart_engine_if_on(&mut self) {
        if matches!(self.engine, Engine::On(_)) {
            self.toggle_engine();
            self.toggle_engine();
        }
    }

    fn poll_engine(&mut self, ctx: &egui::Context) {
        if let Engine::Starting(rx) = &self.engine {
            match rx.try_recv() {
                Ok(Ok(reference)) => {
                    self.engine = Engine::On(Worker::start(self.cfg.data.clone(), Locator::new(reference, Geometry::default())));
                    self.say(t!("Чтение экрана включено — переключитесь в игру", "Screen reading is on: switch to the game").into());
                }
                Ok(Err(e)) => {
                    self.engine = Engine::Off;
                    self.say(tf!("Не запустилось: {e}", "Could not start: {e}"));
                }
                Err(_) => ctx.request_repaint_after(std::time::Duration::from_millis(100)),
            }
        }
        let mut events = vec![];
        if let Engine::On(w) = &self.engine {
            while let Ok(e) = w.events.try_recv() {
                events.push(e);
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
        for e in events {
            self.on_event(e);
        }
    }

    fn on_event(&mut self, e: Event) {
        match e {
            Event::Focus(w) => {
                self.live.game = Some(w.is_some());
                if w.is_some() {
                    self.game_win = w;
                }
            }
            Event::Uid(u) => self.switch_profile(&u),
            Event::UidUnreadable => {}
            Event::Pose(p, _) => {
                self.trail.push_back((Instant::now(), p.clone()));
                while self.trail.front().is_some_and(|(t, _)| t.elapsed().as_secs_f64() > TRAIL_SECS) {
                    self.trail.pop_front();
                }
                if p.source == "fullmap" {
                    self.say(tf!("Позиция взята с экрана карты: {:.0}, {:.0}", "Position taken from the map screen: {:.0}, {:.0}", p.x, p.y));
                }
                if p.source == "minimap" {
                    self.overlays.set_pose(p.x, p.y, p.heading);
                }
                if self.pose_log.elapsed().as_millis() >= 250 || p.source == "fullmap" {
                    self.pose_log = Instant::now();
                    crate::perf::log(&format!("pose {:.1} {:.1} {:.1} {}", p.x, p.y, p.heading.unwrap_or(-1.0), p.source));
                }
                let moved = self.pose.as_ref().is_none_or(|q| (q.x - p.x).hypot(q.y - p.y) > 2.0);
                self.pose = Some(p);
                self.live.last_fix = Some(Instant::now());
                if moved {
                    self.retarget();
                }
            }
            Event::Heading(h) => {
                self.overlays.set_heading(h);
                if let Some(p) = self.pose.as_mut() {
                    p.heading = Some(h);
                }
            }
            Event::MinimapVisible(v) => self.live.minimap = Some(v),
            Event::State(_, text) => self.live.note = text,
            Event::Perf(_) => {} // поток сам пишет в журнал
            Event::Reward { lines, detected, .. } => self.on_reward(lines, detected),
        }
    }

    fn on_reward(&mut self, lines: Vec<String>, detected: Instant) {
        let enabled = self.cfg.data["autocollect"]["enabled"].as_bool().unwrap_or(true);
        let Some(cur) = self.pose.clone() else { return };
        if !enabled {
            return;
        }
        let state = self.state.clone();
        let st = move |id: i64| state.get(&id).cloned().unwrap_or_else(|| "remaining".into());
        let fix_age = self.live.last_fix.map_or(f64::INFINITY, |t| t.elapsed().as_secs_f64());
        // сначала текущая позиция, потом — где игрок был, когда уведомление появилось и чуть раньше
        let since = detected.checked_sub(std::time::Duration::from_secs_f64(REWARD_LOOKBACK)).unwrap_or(detected);
        let mut poses = vec![cur.clone()];
        poses.extend(self.trail.iter().rev().filter(|(t, _)| *t >= since).map(|(_, p)| p.clone()));
        // берём позицию, где подходящая точка была ближе всего: в полёте это момент подбора,
        // а не место, куда игрок долетел, пока читалось уведомление (там может стоять чужой сундук)
        let p = poses
            .into_iter()
            .filter_map(|p| {
                let cx = Context { markers: &self.markers, status: &st, pose: &p, fix_age, cfg: &self.cfg.data, current: self.target.as_ref() };
                let d = self.auto.pick(&cx, &lines).map(|(d, _)| d);
                d.map(|d| (d, p))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map_or(cur, |(_, p)| p);
        let cx = Context { markers: &self.markers, status: &st, pose: &p, fix_age, cfg: &self.cfg.data, current: self.target.as_ref() };
        match self.auto.decide(&cx, &lines) {
            Decision::Mark { id, distance, indoor } => {
                crate::perf::log(&format!("auto #{id} {distance:.0} ед.{}", if indoor { " (в здании)" } else { "" }));
                self.mark(id, "collected")
            }
            Decision::Skip(why) => crate::perf::log(&format!("auto skip: {why}")),
        }
    }

    fn on_hotkey(&mut self, id: i32) {
        let Some(cmd) = hotkeys::by_id(id) else { return };
        crate::perf::log(&format!("hotkey {}", cmd.key));
        let target = self.target.as_ref().map(|m| m.id);
        match (cmd.key, target) {
            ("collect", Some(t)) => self.mark(t, "collected"),
            ("postpone", Some(t)) => self.mark(t, "postponed"),
            ("review", Some(t)) => self.mark(t, "review"),
            ("startstop", _) => self.toggle_engine(),
            ("arrow", _) => self.toggle_cfg("overlay"),
            ("minimap", _) => self.toggle_cfg("minimap_overlay"),
            ("uncollect", _) => {
                let id = self.target.as_ref().map(|m| m.id).filter(|id| self.st(*id) == "collected").or_else(|| self.last_collected());
                self.uncollect(id);
            }
            _ => {}
        }
    }

    fn cfg_on(&self, section: &str) -> bool {
        self.cfg.data[section]["enabled"].as_bool().unwrap_or(false)
    }

    fn toggle_cfg(&mut self, section: &str) {
        let on = !self.cfg_on(section);
        self.cfg.data[section]["enabled"] = json!(on);
        let _ = self.cfg.save();
    }

    /// Клавиши занимаются в системе, только пока нужны: по умолчанию — пока в фокусе игра
    /// (так одиночные клавиши не перехватываются в чате и браузере).
    fn sync_hotkeys(&mut self, ctx: &egui::Context) {
        if self.hk_check.elapsed().as_millis() < 300 {
            return;
        }
        self.hk_check = Instant::now();
        let only_game = self.cfg.data["hotkeys"]["only_in_game"].as_bool().unwrap_or(true);
        let want = !only_game || winapi::foreground_game_window(GAME_PROCESS).is_some();
        if want == self.hk.is_some() {
            return;
        }
        if let Some(mut h) = self.hk.take() {
            h.stop();
        }
        if want {
            let eff = hotkeys::effective(&self.cfg.data["hotkeys"]);
            let tx = self.hk_tx.clone();
            let c = ctx.clone();
            let h = winapi::HotkeyListener::start(eff.iter().map(|(k, v)| (hotkeys::hk_id(k), v.clone())).collect(), move |id| {
                let _ = tx.send(id);
                c.request_repaint();
            });
            if !h.failed.is_empty() {
                self.say(tf!("Горячие клавиши заняты другой программой: {}", "Hotkeys used by another program: {}", h.failed.join(", ")));
            }
            self.hk = Some(h);
        }
    }

    fn arrow_info(&self) -> ArrowInfo {
        let Some(m) = &self.target else { return ArrowInfo::default() };
        let show_code = self.cfg.nav().get("show_codes").and_then(Value::as_bool).unwrap_or(true);
        let mut info = ArrowInfo {
            title: format!("#{} {}", m.id, glossary::type_name(&m.type_en, &m.type_ru)),
            badge: glossary::place_badge_name(&m.hint, &m.layer),
            code: if show_code { m.code.clone().unwrap_or_default() } else { String::new() },
            ..Default::default()
        };
        match &self.pose {
            Some(p) => {
                info.angle = Some(relative_angle(bearing(p.x, p.y, m.x, m.y), p.heading));
                info.has_heading = p.heading.is_some();
                info.stale = self.live.last_fix.is_none_or(|t| t.elapsed().as_secs_f64() > 3.0);
                info.distance = tf!("{:.0} ед.", "{:.0} units", m.dist2d(p.x, p.y));
            }
            None => info.paused = t!("Позиция неизвестна — откройте карту (M)", "Position unknown: open the map (M)").into(),
        }
        info
    }

    fn preview_overlays(&self, ctx: &egui::Context) {
        let Some(p) = self.pose.clone() else { return };
        let info = self.arrow_info();
        let route: Vec<Marker> = {
            let active = self.active();
            self.router.queue(&active, self.pose.as_ref(), &self.postponed(), 60).into_iter().cloned().collect()
        };
        let collected = self.collected_shown();
        let scene = MinimapScene {
            markers: &route,
            collected: &collected,
            target: self.target.as_ref(),
            show_codes: true,
            map_tex: self.map.texture_id(),
            map_size: (self.map.size().x as f64, self.map.size().y as f64),
            map_opacity: 0.35,
            circle: self.cfg.minimap_circle(),
            style: &self.style,
        };
        let look = super::overlay::ArrowLook::from_cfg(&self.cfg.data["overlay"]);
        egui::Area::new(egui::Id::unique("pv_arrow")).fixed_pos(egui::pos2(560.0, 80.0)).order(egui::Order::Foreground).show(ctx, |ui| {
            let (_, _) = ui.allocate_exact_size(look.size(), egui::Sense::hover());
            super::overlay::paint_arrow(ui, &info, info.angle.unwrap_or(0.0), &look);
        });
        egui::Area::new(egui::Id::unique("pv_mm")).fixed_pos(egui::pos2(320.0, 100.0)).order(egui::Order::Foreground).show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(152.0, 152.0), egui::Sense::hover());
            ui.painter().circle_filled(rect.center(), 75.0, Color32::from_rgb(40, 44, 36));
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
            super::overlay::paint_minimap(&mut child, &scene, p.x, p.y, p.heading.unwrap_or(0.0), crate::locator::MAP_PER_PX as f64, 74.0, false);
        });
    }

    fn show_overlays(&mut self, ctx: &egui::Context) {
        if self.opts.overlay_preview {
            return self.preview_overlays(ctx);
        }
        let running = matches!(self.engine, Engine::On(_)) && self.live.game == Some(true);
        let win = self.game_win.filter(|_| running);
        let arrow_on = win.is_some() && self.cfg_on("overlay");
        let mm_on = win.is_some() && self.cfg_on("minimap_overlay") && self.live.minimap != Some(false)
            && self.pose.as_ref().is_some_and(|p| p.source == "minimap");
        let info = self.arrow_info();
        let arrow_cfg = self.cfg.data["overlay"].clone();
        let route: Vec<Marker> = if mm_on {
            let active = self.active();
            self.router.queue(&active, self.pose.as_ref(), &self.postponed(), 60).into_iter().cloned().collect()
        } else {
            vec![]
        };
        let collected = if mm_on { self.collected_shown() } else { vec![] };
        let scene = MinimapScene {
            markers: &route,
            collected: &collected,
            target: self.target.as_ref(),
            show_codes: self.cfg.nav().get("show_codes").and_then(Value::as_bool).unwrap_or(true),
            map_tex: self.map.texture_id(),
            map_size: (self.map.size().x as f64, self.map.size().y as f64),
            map_opacity: self.cfg.data["minimap_overlay"]["map_opacity"].as_f64().unwrap_or(0.35) as f32,
            circle: self.cfg.minimap_circle(),
            style: &self.style,
        };
        self.overlays.show(ctx, win.as_ref(), arrow_on.then_some((&info, &arrow_cfg)), mm_on.then_some(&scene));
        if arrow_on || mm_on {
            ctx.request_repaint_after(std::time::Duration::from_millis(33));
        }
    }

    fn hotkey_text(&self, key: &str) -> String {
        hotkeys::effective(&self.cfg.data["hotkeys"]).into_iter().find(|(k, _)| k == key).map(|(_, v)| hotkeys::display(&v)).unwrap_or_default()
    }

    // ------------------------------------------------------------ окно
    /// Шапка: слева логотип, версия и профиль; по центру вкладки; справа состояние, наложения, «Старт» и меню.
    /// При узком окне чипы состояния сжимаются до точек, затем вкладки — до значков (ничего не перекрывается).
    fn top_bar(&mut self, ui: &mut egui::Ui) {
        let full = ui.max_rect();
        let tabs = [(icon::MAP_TRIFOLD, t!("Карта", "Map")), (icon::MAP_PIN, t!("Маркеры", "Markers")), (icon::KEYBOARD, t!("Горячие клавиши", "Hotkeys"))];
        let pills = self.status_pills();
        let (start_ic, start_text, running) = match self.engine {
            Engine::Off => (icon::PLAY, t!("Старт", "Start"), false),
            Engine::Starting(_) => (icon::HOURGLASS_MEDIUM, t!("Запуск", "Starting"), true),
            Engine::On(_) => (icon::STOP, t!("Стоп", "Stop"), true),
        };
        // ширины групп заранее: так решаем, что сжать (сначала чипы до точек, потом название, потом вкладки до значков)
        let gap = space::SM;
        let profile_w = 176.0;
        let brand_w = theme::text_width(ui, "SvinoPonos", theme::semibold(17.0)) + gap
            + theme::badge_width(ui, &format!("v{}", env!("CARGO_PKG_VERSION"))) + gap;
        let left_w = 30.0 + gap + space::LG + profile_w;
        let start_w = (theme::text_width(ui, &start_text.to_uppercase(), theme::semibold(font::BODY + 1.0)) + 8.0 + 16.0 + 2.0 * space::LG).max(104.0);
        let tools_w = 3.0 * size::ICON_BTN + 2.0 * space::XS + space::MD + start_w + gap + size::ICON_BTN;
        let pills_w = |compact: bool| pills.iter().map(|p| theme::status_pill_width(ui, &p.1, compact)).sum::<f32>() + 2.0 * 6.0 + space::MD;
        let room = full.width() - left_w - tools_w - 2.0 * space::LG;
        let tabs_full = theme::tab_bar_width(ui, &tabs, false);
        let compact_pills = room - brand_w - pills_w(false) < tabs_full;
        let show_brand = room - brand_w - pills_w(compact_pills) >= tabs_full || !compact_pills;
        let icon_tabs = room - if show_brand { brand_w } else { 0.0 } - pills_w(compact_pills) < tabs_full;

        // слева
        let mut left_end = full.left();
        ui.scope_builder(egui::UiBuilder::new().max_rect(full).layout(Layout::left_to_right(Align::Center)), |ui| {
            crate::ui::logo::logo(ui, 30.0);
            if show_brand {
                ui.label(RichText::new("SvinoPonos").font(theme::semibold(17.0)).color(color::TEXT));
                theme::version_badge(ui, env!("CARGO_PKG_VERSION"));
            }
            ui.add_space(space::LG - gap);
            let cur = self.profile.uid.clone();
            let mut pick = None;
            egui::ComboBox::from_id_salt("profile")
                .selected_text(theme::with_icon(icon::USER_CIRCLE, &profile_title(&cur)))
                .width(profile_w)
                .show_ui(ui, |ui| {
                    for u in &self.profiles {
                        if ui.selectable_label(*u == cur, profile_title(u)).clicked() {
                            pick = Some(u.clone());
                        }
                    }
                });
            if let Some(u) = pick {
                self.switch_profile(&u);
            }
            left_end = ui.min_rect().right();
        });

        // справа (справа налево)
        let mut right_start = full.right();
        ui.scope_builder(egui::UiBuilder::new().max_rect(full).layout(Layout::right_to_left(Align::Center)), |ui| {
            let more = theme::icon_button(ui, icon::DOTS_THREE, None).on_hover_text(t!("Ещё: перенос отметок, копии, база точек, язык", "More: import, backups, markers database, language"));
            egui::Popup::menu(&more).show(|ui| self.more_menu(ui));
            let r = theme::start_button(ui, start_ic, start_text, running, false);
            if r.on_hover_text(tf!("Чтение экрана игры · {}", "Read the game screen · {}", self.hotkey_text("startstop"))).clicked() {
                self.toggle_engine();
            }
            ui.add_space(space::MD - gap);
            ui.spacing_mut().item_spacing.x = space::XS;
            if theme::icon_button(ui, icon::CHART_BAR, None).on_hover_text(t!("Прогресс исследования города по районам — как считает игра", "City exploration progress by district, as the game counts it")).clicked() {
                self.dialog = Some(Dialog::Progress);
            }
            for (sec, ic, name, hint, key) in [("minimap_overlay", icon::COMPASS, t!("Мини-карта", "Minimap"), t!("Точки и линия к цели поверх мини-карты игры", "Markers and a line to the target on the game minimap"), "minimap"),
                                               ("overlay", icon::NAVIGATION_ARROW, t!("Стрелка", "Arrow"), t!("Стрелка с расстоянием поверх игры", "Arrow with distance over the game"), "arrow")] {
                let on = self.cfg_on(sec);
                let state = if on { t!("вкл", "on") } else { t!("выкл", "off") };
                let more = if sec == "overlay" { t!("\nПравый щелчок — вид и место стрелки", "\nRight-click: arrow look and position") } else { "" };
                let r = theme::icon_button(ui, ic, Some(on)).on_hover_text(format!("{name} ({state})\n{hint} · {}{more}", self.hotkey_text(key)));
                if r.clicked() {
                    self.toggle_cfg(sec);
                }
                if sec == "overlay" && r.secondary_clicked() {
                    self.dialog = Some(Dialog::Arrow);
                }
            }
            ui.add_space(space::MD);
            ui.spacing_mut().item_spacing.x = 6.0;
            for (tone, text, hint) in pills.iter().rev() {
                theme::status_pill(ui, *tone, text, hint, compact_pills);
            }
            right_start = ui.min_rect().left();
        });

        // вкладки — по центру окна, если помещаются, иначе между группами
        let tw = theme::tab_bar_width(ui, &tabs, icon_tabs);
        let lo = left_end + space::LG;
        let hi = right_start - space::LG - tw;
        let x = (full.center().x - tw / 2.0).clamp(lo, hi.max(lo));
        let rect = egui::Rect::from_min_size(egui::pos2(x, full.top()), vec2(tw, full.height()));
        ui.scope_builder(egui::UiBuilder::new().max_rect(rect).layout(Layout::left_to_right(Align::Center)), |ui| {
            let order = [Tab::Map, Tab::Markers, Tab::Hotkeys];
            let sel = order.iter().position(|t| *t == self.tab);
            if let Some(i) = theme::tab_bar(ui, &tabs, sel, icon_tabs) {
                self.tab = order[i];
            }
        });
    }

    /// Чипы состояния: игра, UID, позиция (тон + слово).
    fn status_pills(&self) -> Vec<(theme::Tone, String, &'static str)> {
        let off = !matches!(self.engine, Engine::On(_));
        let (pt, ps) = match (&self.pose, self.live.last_fix) {
            (Some(_), Some(t)) if t.elapsed().as_secs_f64() < 3.0 => (theme::tone(color::OK), t!("Позиция: есть", "Position: yes")),
            (Some(_), _) => (theme::tone(color::WARN), t!("Позиция: давно", "Position: stale")),
            _ => (theme::tone_off(), t!("Позиция: нет", "Position: none")),
        };
        let (ut, us) = if self.profile.uid == LOCAL_UID { (theme::tone_off(), t!("UID: нет", "UID: none").to_string()) } else { (theme::tone(color::OK), format!("UID {}", self.profile.uid)) };
        let (gt, gs) = match (off, self.live.game) {
            (true, _) => (theme::tone_off(), t!("Игра: выкл", "Game: off")),
            (false, Some(true)) => (theme::tone(color::OK), t!("Игра: в фокусе", "Game: in focus")),
            (false, _) => (theme::tone(color::WARN), t!("Игра: не в фокусе", "Game: not in focus")),
        };
        vec![
            (gt, gs.to_string(), t!("Чтение экрана работает, только пока окно игры активно", "Screen reading works only while the game window is active")),
            (ut, us, t!("Профиль выбирается по UID в углу экрана игры", "The profile is picked by the UID in the corner of the game screen")),
            (pt, ps.to_string(), t!("Где вы на карте — по мини-карте или экрану карты (M)", "Where you are, from the minimap or the map screen (M)")),
        ]
    }

    fn left_panel(&mut self, ui: &mut egui::Ui) {
        if ui.available_height() < 640.0 {
            // низкое окно: маршруты и настройки одной прокруткой, иначе маршрутам не остаётся места
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                self.routes_list(ui);
                self.left_controls(ui);
            });
            return;
        }
        // нижняя часть (слои, район, порядок, переключатели, база) закреплена; маршруты прокручиваются над ней
        egui::Panel::bottom("left_controls").show_separator_line(false).resizable(false).frame(egui::Frame::NONE)
            .show(ui, |ui| self.left_controls(ui));
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| self.routes_list(ui));
        });
    }

    fn routes_list(&mut self, ui: &mut egui::Ui) {
        theme::caption_icon(ui, icon::PATH, t!("Маршруты", "Routes"));
        let cur = self.preset();
        let mut pick = None;
        ui.add_space(3.0);
        ui.spacing_mut().item_spacing.y = 6.0;
        ui.horizontal(|ui| {
            // поля под свечение выбранной карточки
            ui.add_space(2.0);
            ui.vertical(|ui| {
                ui.set_max_width(ui.available_width() - 4.0);
                for r in &self.routes {
                    let frac = if r.total > 0 { (r.total - r.left) as f32 / r.total as f32 } else { 0.0 };
                    let sub = tf!("осталось {} из {} · {:.0}%", "{} of {} left · {:.0}%", r.left, r.total, frac * 100.0);
                    if theme::route_card(ui, &tr(&r.name), &sub, frac, r.name == cur).clicked() {
                        pick = Some(r.name.clone());
                    }
                }
            });
        });
        ui.add_space(4.0);
        ui.spacing_mut().item_spacing.y = space::SM;
        if let Some(p) = pick {
            self.set_nav("preset", json!(p));
        }
    }

    /// Слой карты: «Поверхность» / «Канализация» и переключатель «Оба слоя» (пустой слой в настройках).
    fn layer_control(&mut self, ui: &mut egui::Ui) {
        let layer = self.nav_str("layer");
        let sel = match layer.as_str() {
            "surface" => 0,
            "sewer" => 1,
            _ => usize::MAX,
        };
        if let Some(i) = theme::segmented(ui, &[(t!("Поверхность", "Surface"), None), (t!("Канализация", "Sewer"), None)], sel, true) {
            self.set_nav("layer", json!(["surface", "sewer"][i]));
        }
        let mut both = layer.is_empty();
        if theme::switch(ui, &mut both, t!("Оба слоя", "Both layers")).changed() {
            self.set_nav("layer", json!(if both { "" } else { "surface" }));
        }
    }

    fn left_controls(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.y = 6.0;
        ui.add_space(space::SM);
        let cur = self.preset();
        let efficient = cur == EFFICIENT;
        theme::caption_icon(ui, icon::STACK, t!("Слои карты", "Map layers"));
        self.layer_control(ui);
        if efficient && !self.nav_str("layer").is_empty() {
            ui.label(theme::muted(t!("Маршрут идёт по обоим слоям, на карте — только выбранный", "The route covers both layers; the map shows only this one")).size(font::SMALL));
        }
        ui.add_space(space::XS);
        theme::caption_icon(ui, icon::MAP_PIN_AREA, t!("Район", "District"));
        let district = self.nav_str("district");
        let mut districts: Vec<String> = self.markers.iter().map(|m| m.district.clone()).collect::<std::collections::BTreeSet<_>>().into_iter().collect();
        districts.retain(|d| !d.is_empty());
        let mut pick_d = None;
        let shown = if district.is_empty() { t!("Все районы", "All districts").to_string() } else { glossary::district_name(&district) };
        egui::ComboBox::from_id_salt("district")
            .selected_text(theme::with_icon(icon::MAP_PIN, &shown))
            .width(ui.available_width())
            .height(360.0)
            .show_ui(ui, |ui| {
                if ui.selectable_label(district.is_empty(), t!("Все районы", "All districts")).clicked() {
                    pick_d = Some(String::new());
                }
                for d in &districts {
                    if ui.selectable_label(*d == district, glossary::district_name(d)).clicked() {
                        pick_d = Some(d.clone());
                    }
                }
            });
        if let Some(d) = pick_d {
            self.set_nav("district", json!(d));
        }
        ui.add_space(space::XS);
        theme::caption_icon(ui, icon::SIGNPOST, t!("Порядок обхода", "Order"));
        let nearest = usize::from(self.router.mode == "nearest");
        if let Some(i) = theme::segmented(ui, &[(t!("Эффективный", "Efficient route"), None), (t!("К ближайшей", "Nearest point"), None)], nearest, true) {
            self.set_route_mode(if i == 0 { "plan" } else { "nearest" });
        }
        self.plan_note(ui);
        theme::divider(ui);
        let mut auto = self.cfg.data["autocollect"]["enabled"].as_bool().unwrap_or(true);
        if theme::switch(ui, &mut auto, t!("Автоотметка сбора", "Auto-mark collected")).on_hover_text(t!("Отмечать точку взятой по уведомлению о награде", "Mark a marker as collected when a reward notification appears")).changed() {
            self.cfg.data["autocollect"]["enabled"] = json!(auto);
            let _ = self.cfg.save();
        }
        let mut codes = self.cfg.nav().get("show_codes").and_then(Value::as_bool).unwrap_or(true);
        if theme::switch(ui, &mut codes, t!("Коды сейфов на карте", "Safe codes on the map")).changed() {
            self.set_nav("show_codes", json!(codes));
        }
        let mut collected = self.show_collected();
        if theme::switch(ui, &mut collected, t!("Показывать взятые", "Show collected"))
            .on_hover_text(t!("Взятые точки на карте и на мини-карте; в очереди они всегда во вкладке «Взято»",
                              "Collected markers on the map and the minimap; the queue always lists them under “Collected”"))
            .changed() {
            self.set_nav("show_collected", json!(collected));
        }
        theme::divider(ui);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.label(RichText::new(icon::DATABASE).size(font::SMALL).color(color::TEXT_SUBTLE));
            let text = tf!("База: {} ({} точек)", "Database: {} ({} markers)", self.data_file, self.markers.len());
            // длинное имя файла сокращается, число точек остаётся видно
            let f = theme::regular(font::SMALL);
            let rest = theme::text_width(ui, &text, f.clone()) - theme::text_width(ui, &self.data_file, f.clone());
            let name = theme::fit_text(ui, &self.data_file, f.clone(), ui.available_width() - rest - 2.0);
            let fitted = tf!("База: {} ({} точек)", "Database: {} ({} markers)", name, self.markers.len());
            ui.label(RichText::new(fitted).size(font::SMALL).color(color::TEXT_SUBTLE)).on_hover_text(&text);
        });
    }

    /// Строка о плане обхода под переключателем порядка.
    fn plan_note(&self, ui: &mut egui::Ui) {
        match (&self.plan, &self.plan_job) {
            (Some(p), _) if self.router.mode != "nearest" => {
                let mut s = tf!("{} точек · ≈ {:.1} тыс. ед.", "{} markers · ≈ {:.1}k units", p.order.len(), p.length / 1000.0);
                if p.saving() > 0.01 {
                    s.push_str(&tf!(" · −{:.0}%", " · −{:.0}%", p.saving() * 100.0));
                }
                ui.label(theme::muted(s).size(font::SMALL)).on_hover_text(t!("План обхода: точек, длина пути и насколько он короче обхода «к ближайшей»", "Route plan: markers, path length and how much shorter it is than “nearest first”"));
            }
            (None, Some(_)) => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(theme::muted(t!("Строю порядок обхода…", "Building the route order…")).size(font::SMALL));
                });
            }
            _ => {}
        }
    }

    fn right_panel(&mut self, ui: &mut egui::Ui) {
        egui::Panel::bottom("undo").show_separator_line(false).resizable(false).frame(egui::Frame::NONE).show(ui, |ui| {
            ui.add_space(space::XS);
            theme::divider(ui);
            ui.add_space(2.0);
            ui.vertical_centered(|ui| {
                let r = ui.add_enabled_ui(self.profile.can_undo(), |ui| {
                    theme::button_icon(ui, Kind::Ghost, icon::ARROW_U_UP_LEFT, t!("Отменить (Ctrl+Z)", "Undo (Ctrl+Z)"), None)
                }).inner;
                if r.on_hover_text(t!("Отменить последнюю отметку", "Undo the last mark")).clicked() {
                    self.undo();
                }
            });
        });
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| self.right_content(ui));
    }

    fn right_content(&mut self, ui: &mut egui::Ui) {
        // низкое окно: плотнее, подсказка цели — во всплывающей подсказке, чтобы очереди осталось место
        let tight = ui.ctx().content_rect().height() < 800.0;
        if tight {
            ui.spacing_mut().item_spacing.y = 6.0;
        }
        theme::caption_icon(ui, icon::CROSSHAIR, t!("Текущая цель", "Current target"));
        let target = self.target.clone();
        let inner = theme::target_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 6.0;
            match &target {
                Some(m) => {
                    let group = glossary::group_of(m.type_id);
                    let gname = glossary::group_name(&group);
                    let title = format!("#{}  {}", m.id, glossary::type_name(&m.type_en, &m.type_ru));
                    let f = theme::semibold(font::DISPLAY - 1.0);
                    // бейдж группы справа от названия; если названию остаётся мало места — строкой ниже
                    let bw = theme::badge_width(ui, &gname);
                    let badge_right = ui.available_width() - 40.0 - bw - space::SM >= 150.0;
                    ui.horizontal_top(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(32.0, 32.0), egui::Sense::hover());
                        super::markerstyle::draw_icon(ui.painter(), r.center(), 30.0, m.type_id, self.style.color(&group), None);
                        let tw = ui.available_width() - if badge_right { bw + space::SM } else { 0.0 };
                        ui.allocate_ui_with_layout(vec2(tw, 0.0), Layout::top_down(Align::Min), |ui| {
                            ui.set_max_width(tw);
                            if tight {
                                // одна строка; полное название — в подсказке
                                let short = theme::fit_text(ui, &title, f.clone(), tw);
                                ui.label(RichText::new(short).font(f.clone()).color(color::TARGET)).on_hover_text(&title);
                            } else {
                                ui.add(egui::Label::new(RichText::new(&title).font(f.clone()).color(color::TARGET)).wrap());
                            }
                            if !badge_right {
                                theme::badge(ui, &gname, theme::tone(color::TARGET));
                            }
                        });
                        if badge_right {
                            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                                theme::badge(ui, &gname, theme::tone(color::TARGET));
                            });
                        }
                    });
                    let badge = glossary::place_badge_name(&m.hint, &m.layer);
                    let mut line = format!("{} · {}", glossary::district_name(&m.district), m.layer_name());
                    if !badge.is_empty() {
                        line.push_str(&format!(" · {badge}"));
                    }
                    theme::info_line(ui, icon::MAP_PIN, theme::muted(line).size(font::SMALL), color::TEXT_MUTED);
                    match &self.pose {
                        Some(p) => {
                            let d = m.dist2d(p.x, p.y);
                            theme::info_line(ui, icon::NAVIGATION_ARROW, RichText::new(tf!("{:.0} ед. от вас", "{:.0} units away", d)).color(color::PLAYER), color::PLAYER);
                        }
                        None => {
                            theme::info_line(ui, icon::LIGHTBULB, theme::muted(t!("Позиция неизвестна — нажмите «Старт» или откройте карту (M)", "Position unknown: press Start or open the map (M)")).size(font::SMALL), color::TARGET);
                        }
                    }
                    if let Some(c) = &m.code {
                        theme::info_line(ui, icon::LOCK_KEY, RichText::new(tf!("Код сейфа: {c}", "Safe code: {c}")).font(theme::semibold(font::TITLE)).color(color::TARGET), color::TARGET);
                    }
                    if !m.hint.is_empty() && !tight {
                        ui.add(egui::Label::new(theme::muted(format!("“{}”", m.hint)).size(font::SMALL).italics()).wrap());
                    }
                }
                None => {
                    let (ic, text) = if self.pool.is_empty() {
                        (icon::INFO, t!("В маршруте нет точек — смените маршрут или район", "No markers on this route: change the route or district"))
                    } else {
                        (icon::CHECK_CIRCLE, t!("Всё собрано", "Everything is collected"))
                    };
                    theme::info_line(ui, ic, theme::muted(text), color::TARGET);
                }
            }
        });
        theme::glow(ui, inner.response.rect, theme::radius::LG, color::TARGET.gamma_multiply(0.5));
        if tight {
            if let Some(m) = target.as_ref().filter(|m| !m.hint.is_empty()) {
                inner.response.on_hover_text(format!("“{}”", m.hint));
            }
        }
        ui.add_space(space::SM);
        let has = target.is_some();
        ui.add_enabled_ui(has, |ui| {
            let w = ui.available_width();
            let taken = target.as_ref().is_some_and(|m| self.st(m.id) == "collected");
            if taken {
                // выбрана уже взятая точка (из очереди «Взято» или с карты) — её можно вернуть
                if theme::primary_with_key(ui, icon::ARROW_COUNTER_CLOCKWISE, t!("Вернуть в невзятые", "Mark not collected"), &self.hotkey_text("uncollect")).clicked() {
                    self.uncollect(target.as_ref().map(|m| m.id));
                }
            } else if theme::primary_with_key(ui, icon::CHECK, t!("Взято", "Collected"), &self.hotkey_text("collect")).clicked() {
                if let Some(m) = &target {
                    self.mark(m.id, "collected");
                }
            }
            ui.add_space(2.0);
            let half = (w - space::SM) / 2.0;
            ui.horizontal(|ui| {
                if theme::button_icon(ui, Kind::Secondary, icon::TIMER, t!("Отложить", "Postpone"), Some(half)).on_hover_text(self.hotkey_text("postpone")).clicked() {
                    if let Some(m) = &target {
                        self.mark(m.id, "postponed");
                    }
                }
                if theme::button_icon(ui, Kind::Secondary, icon::X, t!("Нет на месте", "Not there"), Some(half)).on_hover_text(self.hotkey_text("review")).clicked() {
                    if let Some(m) = &target {
                        self.mark(m.id, "review");
                    }
                }
            });
            ui.horizontal(|ui| {
                if theme::button_icon(ui, Kind::Secondary, icon::MAP_TRIFOLD, t!("На карте", "Show on map"), Some(half)).clicked() {
                    if let Some(m) = &target {
                        self.map.focus(m.x, m.y, 0.9);
                    }
                }
                let back = if self.router.mode == "nearest" { t!("К ближайшей", "Nearest") } else { t!("К маршруту", "Back to route") };
                if theme::button_icon(ui, Kind::Secondary, icon::PERSON_SIMPLE_WALK, back, Some(half)).on_hover_text(t!("Снять закрепление и снова вести к ближайшей по плану", "Clear the manual target and go back to the route")).clicked() {
                    self.router.unlock();
                    self.retarget();
                }
            });
        });
        if !tight {
            ui.add_space(space::XS);
            theme::divider(ui);
            ui.add_space(space::XS);
        }

        theme::caption_icon(ui, icon::LIST_NUMBERS, t!("Очередь маршрута", "Route queue"));
        let tones = [color::INFO, color::WARN, color::OK, color::ACTION_TEXT];
        let counts: Vec<(&str, usize, Color32)> = QueueView::ALL.iter().zip(tones).map(|(v, c)| {
            let n = self.pool.iter().filter(|m| self.state.get(&m.id).map(String::as_str) == Some(v.state())).count();
            (v.title(), n, c)
        }).collect();
        let sel = QueueView::ALL.iter().position(|v| *v == self.queue_view).unwrap_or(0);
        if let Some(i) = theme::counter_tiles(ui, &counts, sel, if tight { size::TILE_H - 6.0 } else { size::TILE_H }) {
            self.queue_view = QueueView::ALL[i];
        }
        theme::search_field(ui, &mut self.search, t!("Поиск: #2401, код, район, подсказка", "Search: #2401, code, district, hint"));
        let list: Vec<Marker> = if self.queue_view == QueueView::Remaining {
            let active = self.active();
            self.router.queue(&active, self.pose.as_ref(), &self.postponed(), QUEUE_LIMIT).into_iter().cloned().collect()
        } else {
            let want = self.queue_view.state();
            self.pool.iter().filter(|m| self.state.get(&m.id).map(String::as_str) == Some(want)).take(QUEUE_LIMIT).cloned().collect()
        };
        let q = self.search.trim().to_lowercase();
        let list: Vec<Marker> = list.into_iter().filter(|m| q.is_empty() || matches_query(m, &q)).collect();
        if list.is_empty() {
            ui.add_space(space::SM);
            ui.vertical_centered(|ui| ui.label(theme::muted(if q.is_empty() { t!("Здесь пока пусто", "Nothing here yet") } else { t!("Ничего не найдено", "No matches") }).size(font::SMALL)));
        }
        let tid = self.target.as_ref().map(|m| m.id);
        let mut pick = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, size::ROW_H, list.len(), |ui, range| {
            for m in &list[range] {
                let group = glossary::group_of(m.type_id);
                let sel = Some(m.id) == tid;
                let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), size::ROW_H), egui::Sense::click());
                if sel || resp.hovered() {
                    ui.painter().rect_filled(rect, theme::radius::SM, if sel { theme::tint(color::TARGET, 0.10) } else { color::SURFACE_RAISED });
                }
                if resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                let p = ui.painter();
                let y = rect.center().y;
                super::markerstyle::draw_icon(p, egui::pos2(rect.left() + 14.0, y), 20.0, m.type_id, self.style.color(&group), None);
                let id = format!("#{}", m.id);
                let idf = theme::semibold(font::BODY);
                p.text(egui::pos2(rect.left() + 32.0, y), egui::Align2::LEFT_CENTER, &id, idf.clone(), if sel { color::TARGET } else { color::TEXT });
                let right = if let Some(pose) = &self.pose {
                    format!("{:.0}", m.dist2d(pose.x, pose.y))
                } else if m.layer == "sewer" {
                    t!("канализация", "sewer").to_string()
                } else {
                    String::new()
                };
                let rw = if right.is_empty() { 0.0 } else { theme::text_width(ui, &right, theme::regular(font::SMALL)) + space::SM };
                let x = rect.left() + 32.0 + theme::text_width(ui, &id, idf).max(40.0) + space::SM;
                let name = theme::fit_text(ui, &glossary::type_name(&m.type_en, &m.type_ru), theme::regular(font::BODY), rect.right() - 8.0 - rw - x);
                p.text(egui::pos2(x, y), egui::Align2::LEFT_CENTER, name, theme::regular(font::BODY), color::TEXT.gamma_multiply(0.88));
                if !right.is_empty() {
                    p.text(egui::pos2(rect.right() - 8.0, y), egui::Align2::RIGHT_CENTER, right, theme::regular(font::SMALL), color::TEXT_SUBTLE);
                }
                if resp.clicked() {
                    pick = Some(m.clone());
                }
                resp.on_hover_ui(|ui| super::map::marker_tooltip(ui, m, self.state.get(&m.id).map(String::as_str).unwrap_or("remaining")));
            }
        });
        if let Some(m) = pick {
            self.map.focus(m.x, m.y, 0.6);
            self.router.lock(Some(m.clone()));
            self.target = Some(m);
        }
    }

    /// Карта в скруглённой панели: плавающие кнопки (масштаб, «ко мне», слои) и строка состояния внизу.
    fn map_panel(&mut self, ui: &mut egui::Ui) {
        let route: Vec<Marker> = if self.router.mode == "nearest" {
            // «Ближайшая точка»: линия только через ближайшие остановки цепочкой, без всего плана
            self.nearest_chain(super::map::NEAR_STOPS)
        } else {
            let active = self.active();
            self.router.queue(&active, self.pose.as_ref(), &self.postponed(), super::map::NEAR_STOPS * 40).into_iter().cloned().collect()
        };
        let show_codes = self.cfg.nav().get("show_codes").and_then(Value::as_bool).unwrap_or(true);
        // взятые скрываются переключателем «Показывать взятые» (в очереди «Взято» они остаются)
        let shown: Vec<Marker>;
        // слой карты: «Оба» — все точки; иначе только выбранный слой (текущая цель видна всегда)
        let layer = self.nav_str("layer");
        let keep_collected = self.show_collected();
        let target_id = self.target.as_ref().map(|m| m.id);
        shown = self
            .pool
            .iter()
            .filter(|m| layer.is_empty() || m.layer == layer || Some(m.id) == target_id)
            .filter(|m| keep_collected || self.state.get(&m.id).map(String::as_str) != Some("collected"))
            .cloned()
            .collect();
        let markers: &[Marker] = &shown;
        // плавающие кнопки: их области карта не принимает за щелчок по точке
        let area = ui.available_rect_before_wrap();
        let fb = size::FLOAT_BTN;
        let m = space::MD + fb / 2.0;
        let spots = [
            egui::pos2(area.left() + m, area.top() + m),
            egui::pos2(area.left() + m, area.top() + m + fb + 6.0),
            egui::pos2(area.right() - m, area.top() + m),
            egui::pos2(area.right() - m, area.top() + m + fb + 6.0),
        ];
        self.map.reserved = spots.iter().map(|c| egui::Rect::from_center_size(*c, vec2(fb + 4.0, fb + 4.0))).collect();
        let scene = Scene { markers, state: &self.state, route: &route, target: self.target.as_ref(), pose: self.pose.as_ref(), show_codes, style: &self.style };
        let out = self.map.show(ui, &scene);
        let rect = area;
        // скруглить углы подложки цветом панели
        ui.painter().rect_stroke(rect, egui::CornerRadius::same(theme::radius::MD), egui::Stroke::new(5.0, color::SURFACE), egui::StrokeKind::Outside);
        if let Some(id) = out.clicked {
            if let Some(m) = self.pool.iter().find(|m| m.id == id).cloned() {
                self.router.lock(Some(m.clone()));
                self.target = Some(m);
            }
        }
        if theme::float_button(ui, spots[0], icon::PLUS, true, false).on_hover_text(t!("Приблизить", "Zoom in")).clicked() {
            self.map.zoom_by(1.3);
        }
        if theme::float_button(ui, spots[1], icon::MINUS, true, false).on_hover_text(t!("Отдалить", "Zoom out")).clicked() {
            self.map.zoom_by(1.0 / 1.3);
        }
        let pose = self.pose.clone();
        let me = theme::float_button(ui, spots[2], icon::GPS_FIX, pose.is_some(), false)
            .on_hover_text(if pose.is_some() { t!("Показать меня на карте", "Center on me") } else { t!("Позиция неизвестна", "Position unknown") });
        if me.clicked() {
            if let Some(p) = &pose {
                self.map.focus(p.x, p.y, 0.6);
            }
        }
        let layers_open = egui::Popup::is_id_open(ui.ctx(), egui::Id::unique("map_layers"));
        let layers = theme::float_button(ui, spots[3], icon::STACK, true, layers_open).on_hover_text(t!("Слой и что показывать на карте", "Layer and what the map shows"));
        egui::Popup::menu(&layers).id(egui::Id::unique("map_layers")).align(egui::RectAlign::LEFT_START).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
            ui.set_width(260.0);
            theme::caption(ui, t!("Слой", "Layer"));
            self.layer_control(ui);
            ui.add_space(space::XS);
            theme::caption(ui, t!("На карте", "On the map"));
            let mut collected = self.show_collected();
            if theme::switch(ui, &mut collected, t!("Показывать взятые", "Show collected")).changed() {
                self.set_nav("show_collected", json!(collected));
            }
            let mut codes = self.cfg.nav().get("show_codes").and_then(Value::as_bool).unwrap_or(true);
            if theme::switch(ui, &mut codes, t!("Коды сейфов на карте", "Safe codes on the map")).changed() {
                self.set_nav("show_codes", json!(codes));
            }
            ui.add_space(space::XS);
            if theme::button_icon(ui, Kind::Ghost, icon::MAP_PIN, t!("Вид точек…", "Marker look…"), Some(ui.available_width())).clicked() {
                self.tab = Tab::Markers;
                ui.close();
            }
        });
        // строка состояния: что делает чтение экрана и последнее сообщение
        let mut note = String::new();
        if !self.live.note.is_empty() && matches!(self.engine, Engine::On(_)) {
            note = self.live.note.clone();
        }
        if self.status.1.elapsed().as_secs_f64() < 6.0 && !self.status.0.is_empty() {
            if !note.is_empty() {
                note.push_str("  ·  ");
            }
            note.push_str(&self.status.0);
        }
        if !note.is_empty() {
            let f = theme::regular(font::SMALL);
            let note = theme::fit_text(ui, &note, f.clone(), rect.width() - 60.0);
            let g = ui.painter().layout_no_wrap(note, f, color::TEXT);
            let r = egui::Rect::from_min_size(egui::pos2(rect.left() + space::MD, rect.bottom() - space::MD - 28.0), vec2(g.size().x + 34.0, 28.0));
            let p = ui.painter();
            p.rect(r, egui::CornerRadius::same(theme::radius::PILL), color::HEADER.gamma_multiply(0.94), egui::Stroke::new(1.0, color::BORDER_STRONG), egui::StrokeKind::Inside);
            p.text(egui::pos2(r.left() + 14.0, r.center().y), egui::Align2::CENTER_CENTER, icon::INFO, theme::regular(font::SMALL + 1.0), color::PLAYER);
            p.galley(egui::pos2(r.left() + 26.0, r.center().y - g.size().y / 2.0), g, color::TEXT);
        }
    }

    #[allow(dead_code)]
    fn placeholder(&self, ui: &mut egui::Ui, title: &str, text: &str) {
        ui.vertical_centered(|ui| {
            ui.add_space(ui.available_height() * 0.35);
            ui.label(RichText::new(title).font(theme::semibold(font::TITLE)));
            ui.label(theme::muted(text));
        });
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.frames += 1;
        let _frame_timer = FrameTimer(Instant::now());
        self.capture_hotkey(&ctx);
        while let Ok(id) = self.hk_rx.try_recv() {
            self.on_hotkey(id);
        }
        if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Z)) {
            self.undo();
        }
        self.sync_hotkeys(&ctx);
        self.poll_engine(&ctx);
        self.poll_plan();
        self.map.poll(&ctx);
        self.refresh();
        if self.plan_job.is_some() || self.map.loading() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }

        let gap = size::GAP as i8;
        egui::Panel::top("top").show_separator_line(false).exact_size(size::TOPBAR_H)
            .frame(egui::Frame::new().fill(color::HEADER).inner_margin(egui::Margin::symmetric(space::LG as i8, 0)))
            .show(ui, |ui| {
                let r = ui.max_rect();
                // нижняя граница шапки
                ui.painter().hline(ui.ctx().content_rect().x_range(), r.bottom() - 0.5, egui::Stroke::new(1.0, color::BORDER));
                self.top_bar(ui);
            });
        // колонки уже на узком окне, чтобы карте оставалось место
        let win = ctx.content_rect().width();
        let left_w = (win * 0.17).clamp(size::LEFT_W_MIN, size::LEFT_W);
        let right_w = (win * 0.21).clamp(size::RIGHT_W_MIN, size::RIGHT_W);
        let side = |left: bool| egui::Frame::new().fill(color::BG).inner_margin(egui::Margin {
            left: if left { gap } else { 0 }, right: if left { 0 } else { gap }, top: gap, bottom: gap });
        match self.tab {
            Tab::Map => {
                egui::Panel::left("left").show_separator_line(false).exact_size(left_w).resizable(false).frame(side(true))
                    .show(ui, |ui| {
                        theme::panel_frame().show(ui, |ui| {
                            ui.set_min_size(ui.available_size());
                            self.left_panel(ui);
                        });
                    });
                egui::Panel::right("right").show_separator_line(false).exact_size(right_w).resizable(false).frame(side(false))
                    .show(ui, |ui| {
                        theme::panel_frame().show(ui, |ui| {
                            ui.set_min_size(ui.available_size());
                            self.right_panel(ui);
                        });
                    });
                egui::CentralPanel::default().frame(egui::Frame::new().fill(color::BG).inner_margin(egui::Margin::same(gap)))
                    .show(ui, |ui| {
                        theme::panel_frame().inner_margin(egui::Margin::same(6)).show(ui, |ui| {
                            ui.set_min_size(ui.available_size());
                            self.map_panel(ui);
                        });
                    });
            }
            Tab::Markers => {
                egui::CentralPanel::default().frame(egui::Frame::new().fill(color::BG).inner_margin(egui::Margin::same(gap)))
                    .show(ui, |ui| {
                        theme::panel_frame().inner_margin(egui::Margin::same(space::XL as i8)).show(ui, |ui| {
                            ui.set_min_size(ui.available_size());
                            self.markers_tab(ui);
                        });
                    });
            }
            Tab::Calibration => {
                egui::CentralPanel::default().frame(egui::Frame::new().fill(color::BG).inner_margin(egui::Margin::same(gap)))
                    .show(ui, |ui| {
                        theme::panel_frame().show(ui, |ui| {
                            ui.set_min_size(ui.available_size());
                            if self.calib.is_none() {
                                self.calib = Some(calibration::Calib::new(self));
                            }
                            self.calibration_tab(ui);
                        });
                    });
            }
            Tab::Hotkeys => {
                egui::CentralPanel::default().frame(egui::Frame::new().fill(color::BG).inner_margin(egui::Margin::same(gap)))
                    .show(ui, |ui| {
                        theme::panel_frame().inner_margin(egui::Margin::same(space::XL as i8)).show(ui, |ui| {
                            ui.set_min_size(ui.available_size());
                            self.hotkeys_tab(ui);
                        });
                    });
            }
        }

        self.show_overlays(&ctx);
        self.dialogs(&ctx);
        self.wizard_window(&ctx);
        self.map_wizard_window(&ctx);
        self.updates_ui(&ctx);

        if let Some(path) = self.opts.screenshot.clone() {
            // снимок, когда подложка загрузилась и план построен
            if !self.shot_sent && self.frames > 5 && !self.map.loading() && self.plan_job.is_none() && !matches!(self.dialog, Some(Dialog::Updating(..))) {
                self.shot_sent = true;
                let c = ctx.clone();
                ctx.request_screenshot(move |img| {
                    let [w, h] = img.resolution();
                    let mut buf = image::RgbaImage::new(w as u32, h as u32);
                    for (i, p) in img.pixels().iter().enumerate() {
                        buf.put_pixel((i % w) as u32, (i / w) as u32, image::Rgba(p.to_array()));
                    }
                    let _ = buf.save(&path);
                    c.send_viewport_cmd(egui::ViewportCommand::Close);
                });
            }
            ctx.request_repaint();
        }
    }

    fn clear_color(&self, _v: &egui::Visuals) -> [f32; 4] {
        // прозрачный фон нужен окнам-наложениям; главное окно целиком закрашено панелями
        [0.0, 0.0, 0.0, 0.0]
    }
}

fn profile_title(uid: &str) -> String {
    if uid == LOCAL_UID { t!("Без UID (локальный)", "No UID (local)").into() } else { format!("UID {uid}") }
}

fn matches_query(m: &Marker, q: &str) -> bool {
    let id = q.trim_start_matches('#');
    if !id.is_empty() && id.chars().all(|c| c.is_ascii_digit()) {
        return m.id.to_string().starts_with(id) || m.code.as_deref() == Some(id);
    }
    [m.district.to_lowercase(), glossary::district_ru(&m.district).to_lowercase(), glossary::district_en(&m.district).to_lowercase(),
     m.hint.to_lowercase(), m.note.to_lowercase(), glossary::type_ru(&m.type_en, &m.type_ru).to_lowercase(), m.type_en.to_lowercase()]
        .iter()
        .any(|f| f.contains(q))
}

/// Время построения кадра главного окна (вместе с наложениями) — в отчёт perf как «кадр окна».
struct FrameTimer(Instant);

impl Drop for FrameTimer {
    fn drop(&mut self) {
        crate::perf::STATS.add("кадр окна", self.0.elapsed().as_secs_f64() * 1000.0);
    }
}
