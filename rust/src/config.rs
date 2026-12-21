//! config.json: области экрана, маршруты, горячие клавиши, оверлей и т. д.
//!
//! Храним как JSON-дерево (serde_json::Value), а не как жёсткую структуру: так файл, записанный
//! Python-версией, читается без потерь, а неизвестные ключи сохраняются.
//! Области задаются в пикселях эталонного кадра 1920×1080 и масштабируются min(W/1920, H/1080).

use std::collections::BTreeSet;
use std::path::PathBuf;

use serde_json::{Map, Value, json};

use crate::{paths, py_round};

pub const REF_W: f64 = 1920.0;
pub const REF_H: f64 = 1080.0;
pub const EFFICIENT: &str = "Эффективный способ сделать 100%";
/// Маршрут из точек, которые никто не подтвердил: спорные у трекера и пропавшие с него.
/// Во всех остальных маршрутах точки «пропала с трекера» не показываются, что бы ни стояло в фильтре статусов.
pub const UNCONFIRMED: &str = "Неподтверждённые";
pub const UNCONFIRMED_STATUSES: [&str; 2] = ["disputed", crate::importer::REMOVED_ON_TRACKER];
pub const FULL_TYPES: [i64; 24] = [15, 101, 12, 14, 51, 7, 10, 5, 9, 48, 8, 53, 19, 104, 2, 3, 18, 4, 16, 17, 102, 49, 103, 50];
pub const HOLD_CHOICES: [Option<i64>; 4] = [None, Some(100), Some(150), Some(200)];

/// Значения по умолчанию — те же, что в Python-версии (выгружены tools/export_tables.py).
pub fn defaults() -> Value {
    serde_json::from_str(include_str!("../data/config_defaults.json")).expect("config_defaults.json")
}

/// Слияние как в Python: словари рекурсивно, кроме "presets" (их пользователь задаёт целиком).
pub fn merge(base: &Value, over: &Value) -> Value {
    let mut out = base.clone();
    if let (Some(o), Some(ov)) = (out.as_object_mut(), over.as_object()) {
        for (k, v) in ov {
            let both_obj = v.is_object() && o.get(k).is_some_and(Value::is_object) && k != "presets";
            let merged = if both_obj { merge(&o[k], v) } else { v.clone() };
            o.insert(k.clone(), merged);
        }
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Region {
    pub x: i64,
    pub y: i64,
    pub w: i64,
    pub h: i64,
}

impl Region {
    pub fn new(x: i64, y: i64, w: i64, h: i64) -> Self {
        Region { x, y, w, h }
    }

    /// Область эталона → экранные координаты для окна игры заданного размера.
    pub fn scaled(&self, win_x: i64, win_y: i64, win_w: i64, win_h: i64) -> (i64, i64, i64, i64) {
        let s = (win_w as f64 / REF_W).min(win_h as f64 / REF_H);
        let r = |v: i64| py_round(v as f64 * s) as i64;
        (win_x + r(self.x), win_y + r(self.y), r(self.w).max(1), r(self.h).max(1))
    }

    pub fn as_json(&self) -> Value {
        json!({"x": self.x, "y": self.y, "w": self.w, "h": self.h})
    }

    fn from_json(v: &Value) -> Option<Region> {
        let g = |k: &str| v.get(k).and_then(Value::as_f64).map(|f| f as i64);
        Some(Region::new(g("x")?, g("y")?, g("w")?, g("h")?))
    }
}

pub struct Config {
    pub path: PathBuf,
    pub data: Value,
}

impl Config {
    /// Конфиг в папке приложения.
    pub fn open_default() -> Config {
        Config::open(paths::app_dir().join("config.json"))
    }

    pub fn open(path: PathBuf) -> Config {
        let mut c = Config { path, data: defaults() };
        c.load();
        c
    }

    pub fn load(&mut self) {
        if !self.path.exists() {
            let _ = self.save();
            return;
        }
        let parsed = std::fs::read_to_string(&self.path)
            .map_err(|e| e.to_string())
            .and_then(|t| serde_json::from_str::<Value>(&t).map_err(|e| e.to_string()));
        match parsed {
            Ok(user) if user.is_object() => {
                let defs = defaults();
                self.data = merge(&defs, &user);
                if self.migrate(&defs) {
                    let _ = self.save();
                }
            }
            _ => {
                // файл повреждён: откладываем его в сторону и начинаем с настроек по умолчанию
                let bad = self.path.with_extension("broken.json");
                let _ = std::fs::rename(&self.path, bad);
                self.data = defaults();
                let _ = self.save();
            }
        }
    }

    /// Те же поправки старых файлов, что в Python-версии. true — что-то поменялось и нужно сохранить.
    fn migrate(&mut self, defs: &Value) -> bool {
        let mut changed = false;
        // новые маршруты из обновлений программы добавляем к пользовательским
        if let (Some(dp), Some(up)) = (defs["presets"].as_object(), self.data["presets"].as_object_mut()) {
            for (name, ids) in dp {
                if !up.contains_key(name) {
                    up.insert(name.clone(), ids.clone());
                    changed = true;
                }
            }
        }
        let cap = &mut self.data["capture"]["interval_ms"];
        if cap.as_i64() == Some(250) || cap.as_i64() == Some(150) {
            *cap = json!(40);
            changed = true;
        }
        let cd = &mut self.data["autocollect"]["cooldown_s"];
        if cd.as_f64() == Some(4.0) {
            *cd = json!(1.2);
            changed = true;
        }
        if !self.data.get("mm_default_on").and_then(Value::as_bool).unwrap_or(false) {
            self.data["minimap_overlay"]["enabled"] = json!(true);
            self.data["mm_default_on"] = json!(true);
            changed = true;
        }
        changed
    }

    /// Атомарная запись через .tmp, отступ 2 пробела, как у Python json.dumps(indent=2).
    pub fn save(&self) -> std::io::Result<()> {
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = self.path.with_extension("tmp");
        let text = serde_json::to_string_pretty(&self.data).map_err(std::io::Error::other)?;
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, &self.path)
    }

    pub fn region(&self, name: &str) -> Option<Region> {
        Region::from_json(&self.data["regions"][name])
    }

    pub fn set_region(&mut self, name: &str, r: Region) -> std::io::Result<()> {
        self.data["regions"][name] = r.as_json();
        self.save()
    }

    pub fn minimap_circle(&self) -> (f64, f64, f64) {
        let c = &self.data["minimap_circle"];
        let g = |k: &str| c[k].as_f64().unwrap_or(0.0);
        (g("cx"), g("cy"), g("r"))
    }

    pub fn set_minimap_circle(&mut self, cx: f64, cy: f64, r: f64) -> std::io::Result<()> {
        let r1 = |v: f64| py_round(v * 10.0) / 10.0;
        self.data["minimap_circle"] = json!({"cx": r1(cx), "cy": r1(cy), "r": r1(r)});
        self.save()
    }

    /// Область захвата вокруг круга и положение круга внутри неё (всё в эталоне 1920×1080).
    pub fn minimap_capture(&self) -> (Region, f64, f64, f64) {
        let (cx, cy, r) = self.minimap_circle();
        let pad = 18.0; // запас на кольцо со значками сторон света
        let x0 = ((cx - r - pad) as i64).max(0);
        let y0 = ((cy - r - pad) as i64).max(0);
        let size = (2.0 * (r + pad)) as i64;
        (Region::new(x0, y0, size, size), cx - x0 as f64, cy - y0 as f64, r)
    }

    /// Маршруты по порядку, как в файле. None — «все награды».
    pub fn presets(&self) -> Vec<(String, Option<BTreeSet<i64>>)> {
        self.data["presets"]
            .as_object()
            .map(|m| {
                m.iter()
                    .map(|(k, v)| {
                        let ids = v.as_array().map(|a| a.iter().filter_map(Value::as_i64).collect());
                        (k.clone(), ids)
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn nav(&self) -> &Map<String, Value> {
        self.data["navigation"].as_object().expect("navigation")
    }

    pub fn set_nav(&mut self, key: &str, value: Value) -> std::io::Result<()> {
        self.data["navigation"][key] = value;
        self.save()
    }

    /// Проверять ли обновления на GitHub: None — пользователь ещё не ответил (окно при запуске),
    /// true/false — его выбор. Пока не true, программа сама в сеть не ходит.
    pub fn updates_check(&self) -> Option<bool> {
        self.data["updates"]["check"].as_bool()
    }

    /// Пропущенная версия («Пропустить эту версию»): о ней больше не напоминаем.
    pub fn updates_skipped(&self) -> String {
        self.data["updates"]["skipped"].as_str().unwrap_or("").to_string()
    }

    /// Время последней проверки обновлений (секунды Unix).
    pub fn updates_last_check(&self) -> i64 {
        self.data["updates"]["last_check"].as_i64().unwrap_or(0)
    }

    pub fn set_updates(&mut self, key: &str, value: Value) -> std::io::Result<()> {
        if !self.data["updates"].is_object() {
            self.data["updates"] = json!({});
        }
        self.data["updates"][key] = value;
        self.save()
    }
}
