//! Журнал игрока: отдельный JSON на каждый UID (формат совместим с Python-версией).
//!
//! Статусы: remaining (по умолчанию, в файле не хранится), collected, postponed, review.
//! Файл пишется атомарно (через .tmp). «Копия» — снимок с отметкой времени, хранятся последние 20.
//! Отмена — до 200 последних изменений в рамках сессии.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use chrono::Local;
use serde_json::{Map, Value, json};

use crate::paths;

pub const STATUSES: [&str; 4] = ["remaining", "collected", "postponed", "review"];
pub const LOCAL_UID: &str = "local";
pub const UNDO_LIMIT: usize = 200;
pub const MAX_BACKUPS: usize = 20;
pub const HISTORY_LIMIT: usize = 5000;
pub const FORMAT: &str = "svinoponos-clone/1";

/// Статус на языке интерфейса.
pub fn status_name(s: &str) -> String {
    crate::i18n::tr(status_ru(s))
}

pub fn status_ru(s: &str) -> &'static str {
    match s {
        "collected" => "Взято",
        "postponed" => "Отложено",
        "review" => "На проверке",
        _ => "Осталось",
    }
}

pub fn is_uid(s: &str) -> bool {
    s.len() == 10 && s.bytes().all(|b| b.is_ascii_digit())
}

fn now_iso() -> String {
    Local::now().format("%Y-%m-%dT%H:%M:%S").to_string()
}

fn stamp() -> String {
    Local::now().format("%Y%m%d-%H%M%S").to_string()
}

#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    pub marker_id: i64,
    pub old: String,
    pub new: String,
    pub at: String,
}

pub struct Profile {
    pub uid: String,
    pub folder: PathBuf,
    pub path: PathBuf,
    pub states: BTreeMap<i64, String>,
    /// журнал находок: что, когда, во что
    pub history: Vec<Value>,
    /// настройки, привязанные к профилю
    pub settings: Map<String, Value>,
    undo: Vec<Change>,
    redo: Vec<Change>,
}

fn write_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

impl Profile {
    pub fn open(uid: &str, folder: Option<PathBuf>) -> Result<Profile, String> {
        if uid != LOCAL_UID && !is_uid(uid) {
            return Err(format!("UID должен состоять из 10 цифр, получено {uid:?}"));
        }
        let folder = folder.unwrap_or_else(paths::profiles_dir);
        let _ = std::fs::create_dir_all(&folder);
        let mut p = Profile {
            uid: uid.to_string(),
            path: folder.join(format!("{uid}.json")),
            folder,
            states: BTreeMap::new(),
            history: Vec::new(),
            settings: Map::new(),
            undo: Vec::new(),
            redo: Vec::new(),
        };
        p.load();
        Ok(p)
    }

    pub fn load(&mut self) {
        if !self.path.exists() {
            return;
        }
        let raw = std::fs::read_to_string(&self.path)
            .map_err(|e| e.to_string())
            .and_then(|t| serde_json::from_str::<Value>(&t).map_err(|e| e.to_string()));
        let raw = match raw {
            Ok(v) => v,
            Err(_) => {
                // повреждённый файл не затираем: копия рядом, начинаем пустой журнал
                let broken = self.path.with_extension(format!("broken-{}.json", stamp()));
                let _ = std::fs::copy(&self.path, broken);
                return;
            }
        };
        self.states = raw["states"]
            .as_object()
            .map(|m| {
                m.iter()
                    .filter_map(|(k, v)| {
                        let s = v.as_str()?;
                        (STATUSES.contains(&s) && s != "remaining").then(|| Some((k.trim().parse().ok()?, s.to_string())))?
                    })
                    .collect()
            })
            .unwrap_or_default();
        let hist = raw["history"].as_array().cloned().unwrap_or_default();
        let skip = hist.len().saturating_sub(HISTORY_LIMIT);
        self.history = hist.into_iter().skip(skip).collect();
        self.settings = raw["settings"].as_object().cloned().unwrap_or_default();
    }

    pub fn save(&self) -> std::io::Result<()> {
        let states: Map<String, Value> = self.states.iter().map(|(k, v)| (k.to_string(), json!(v))).collect();
        let skip = self.history.len().saturating_sub(HISTORY_LIMIT);
        let data = json!({
            "format": FORMAT,
            "uid": self.uid,
            "saved_at": now_iso(),
            "states": states,
            "history": self.history[skip..],
            "settings": self.settings,
        });
        // отступ в 1 пробел, как у Python json.dumps(indent=1)
        let mut buf = Vec::new();
        let fmt = serde_json::ser::PrettyFormatter::with_indent(b" ");
        let mut ser = serde_json::Serializer::with_formatter(&mut buf, fmt);
        serde::Serialize::serialize(&data, &mut ser).map_err(std::io::Error::other)?;
        write_atomic(&self.path, &String::from_utf8_lossy(&buf))
    }

    fn backups_dir(&self) -> PathBuf {
        self.folder.join("backups")
    }

    /// Кнопка «Копия».
    pub fn backup(&self) -> std::io::Result<PathBuf> {
        self.save()?;
        let dest = self.backups_dir();
        std::fs::create_dir_all(&dest)?;
        let target = dest.join(format!("{}-{}.json", self.uid, stamp()));
        std::fs::copy(&self.path, &target)?;
        let mut old = self.backups();
        old.reverse(); // по возрастанию
        if old.len() > MAX_BACKUPS {
            for extra in &old[..old.len() - MAX_BACKUPS] {
                let _ = std::fs::remove_file(extra);
            }
        }
        Ok(target)
    }

    /// Копии, новые первыми.
    pub fn backups(&self) -> Vec<PathBuf> {
        let prefix = format!("{}-", self.uid);
        let mut v: Vec<PathBuf> = std::fs::read_dir(self.backups_dir())
            .map(|rd| {
                rd.filter_map(Result::ok)
                    .map(|e| e.path())
                    .filter(|p| {
                        let n = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                        n.starts_with(&prefix) && n.ends_with(".json")
                    })
                    .collect()
            })
            .unwrap_or_default();
        v.sort();
        v.reverse();
        v
    }

    pub fn restore(&mut self, backup: &Path) -> std::io::Result<()> {
        self.backup()?; // текущее тоже сохраняем, чтобы восстановление можно было откатить
        std::fs::copy(backup, &self.path)?;
        self.undo.clear();
        self.redo.clear();
        self.states.clear();
        self.history.clear();
        self.settings.clear();
        self.load();
        Ok(())
    }

    pub fn status(&self, id: i64) -> &str {
        self.states.get(&id).map_or("remaining", String::as_str)
    }

    fn apply(&mut self, id: i64, status: &str) {
        if status == "remaining" {
            self.states.remove(&id);
        } else {
            self.states.insert(id, status.to_string());
        }
    }

    /// true — статус поменялся (и записан на диск).
    pub fn set_status(&mut self, id: i64, status: &str, record: bool) -> Result<bool, String> {
        if !STATUSES.contains(&status) {
            return Err(status.to_string());
        }
        let old = self.status(id).to_string();
        if old == status {
            return Ok(false);
        }
        self.apply(id, status);
        if record {
            let ch = Change { marker_id: id, old: old.clone(), new: status.into(), at: now_iso() };
            self.history.push(json!({"id": id, "from": old, "to": status, "at": ch.at}));
            self.undo.push(ch);
            if self.undo.len() > UNDO_LIMIT {
                let n = self.undo.len() - UNDO_LIMIT;
                self.undo.drain(..n);
            }
            self.redo.clear();
        }
        self.save().map_err(|e| e.to_string())?;
        Ok(true)
    }

    /// Массовый перенос отметок (перед ним делается копия). Взятые не понижаются до отложенных.
    pub fn apply_many(&mut self, changes: &[(i64, String)], source: &str) -> std::io::Result<usize> {
        self.backup()?;
        let rank = |s: &str| match s {
            "postponed" => 1,
            "review" => 2,
            "collected" => 3,
            _ => 0,
        };
        let now = now_iso();
        let mut n = 0;
        for (id, st) in changes {
            let old = self.status(*id).to_string();
            if *st == old || rank(st) < rank(&old) {
                continue;
            }
            self.apply(*id, st);
            self.history.push(json!({"id": id, "from": old, "to": st, "at": now, "import": source}));
            n += 1;
        }
        self.save()?;
        Ok(n)
    }

    pub fn undo(&mut self) -> Option<Change> {
        let ch = self.undo.pop()?;
        self.apply(ch.marker_id, &ch.old.clone());
        self.history.push(json!({"id": ch.marker_id, "from": ch.new, "to": ch.old, "at": now_iso(), "undo": true}));
        self.redo.push(ch.clone());
        let _ = self.save();
        Some(ch)
    }

    pub fn redo(&mut self) -> Option<Change> {
        let ch = self.redo.pop()?;
        self.apply(ch.marker_id, &ch.new.clone());
        self.undo.push(ch.clone());
        let _ = self.save();
        Some(ch)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    /// Сколько точек в каждом статусе среди ids (None — среди отмеченных).
    pub fn counts(&self, ids: Option<&HashSet<i64>>) -> BTreeMap<&'static str, usize> {
        let mut out: BTreeMap<&'static str, usize> = STATUSES.iter().map(|s| (*s, 0)).collect();
        let own: Vec<i64>;
        let pool: Box<dyn Iterator<Item = &i64>> = match ids {
            Some(s) => Box::new(s.iter()),
            None => {
                own = self.states.keys().copied().collect();
                Box::new(own.iter())
            }
        };
        for id in pool {
            let st = self.status(*id);
            if let Some(key) = STATUSES.iter().find(|s| **s == st) {
                *out.get_mut(key).unwrap() += 1;
            }
        }
        out
    }
}

/// UID профилей в папке (и "local"), по алфавиту.
pub fn known_profiles(folder: Option<PathBuf>) -> Vec<String> {
    let folder = folder.unwrap_or_else(paths::profiles_dir);
    let mut v: Vec<String> = std::fs::read_dir(folder)
        .map(|rd| {
            rd.filter_map(Result::ok)
                .filter_map(|e| {
                    let p = e.path();
                    if p.extension()? != "json" {
                        return None;
                    }
                    let stem = p.file_stem()?.to_string_lossy().to_string();
                    (is_uid(&stem) || stem == LOCAL_UID).then_some(stem)
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}
