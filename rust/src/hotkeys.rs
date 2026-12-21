//! Команды с глобальными горячими клавишами и разбор сочетаний (без WinAPI, проверяется где угодно).

use std::collections::BTreeMap;

pub const MOD_ALT: u32 = 0x1;
pub const MOD_CONTROL: u32 = 0x2;
pub const MOD_SHIFT: u32 = 0x4;
pub const MOD_WIN: u32 = 0x8;
pub const MOD_NOREPEAT: u32 = 0x4000;
pub const BASE_ID: i32 = 0xB001;

/// Кнопки мыши: RegisterHotKey их не умеет, за ними следит опрос GetAsyncKeyState.
pub const VK_MOUSE: [(&str, u32); 3] = [("MOUSE4", 0x05), ("MOUSE5", 0x06), ("MOUSEMIDDLE", 0x04)];

#[derive(Debug, Clone, Copy)]
pub struct Command {
    pub key: &'static str,
    pub title: &'static str,
    pub hint: &'static str,
    pub default: &'static str,
    pub title_en: &'static str,
    pub hint_en: &'static str,
}

impl Command {
    /// Название на языке интерфейса.
    pub fn name(&self) -> &'static str {
        if crate::i18n::is_en() { self.title_en } else { self.title }
    }

    /// Пояснение на языке интерфейса.
    pub fn about(&self) -> &'static str {
        if crate::i18n::is_en() { self.hint_en } else { self.hint }
    }
}

pub const COMMANDS: [Command; 7] = [
    Command { key: "collect", title: "Взято", hint: "Отметить текущую цель взятой", default: "Ctrl+Alt+F8",
      title_en: "Collected", hint_en: "Mark the current target as collected" },
    Command { key: "postpone", title: "Отложить", hint: "Убрать цель в конец очереди", default: "Ctrl+Alt+F9",
      title_en: "Postpone", hint_en: "Move the target to the end of the queue" },
    Command { key: "review", title: "Нет на месте", hint: "Убрать цель в «На проверке»", default: "Ctrl+Alt+F10",
      title_en: "Not there", hint_en: "Move the target to “Under review”" },
    Command { key: "startstop", title: "Старт / Стоп", hint: "Включить или выключить чтение экрана", default: "Ctrl+Alt+F7",
      title_en: "Start / Stop", hint_en: "Turn screen reading on or off" },
    Command { key: "arrow", title: "Стрелка", hint: "Показать или скрыть стрелку поверх игры", default: "Ctrl+Alt+F11",
      title_en: "Arrow", hint_en: "Show or hide the arrow over the game" },
    Command { key: "minimap", title: "Мини-карта", hint: "Показать или скрыть наложение на мини-карту", default: "Ctrl+Alt+F12",
      title_en: "Minimap", hint_en: "Show or hide the minimap overlay" },
    Command { key: "uncollect", title: "Вернуть взятое", hint: "Вернуть в невзятые выбранную взятую точку, а если цель не взята — последнюю отмеченную", default: "Ctrl+Alt+F6",
      title_en: "Un-collect", hint_en: "Return the selected collected point to not collected, or the last collected one" },
];

pub fn hk_id(key: &str) -> i32 {
    BASE_ID + COMMANDS.iter().position(|c| c.key == key).unwrap_or(0) as i32
}

pub fn by_id(id: i32) -> Option<&'static Command> {
    COMMANDS.iter().find(|c| hk_id(c.key) == id)
}

/// Виртуальный код клавиши по имени (как в Python-версии).
pub fn vk(name: &str) -> Option<u32> {
    if let Some(n) = name.strip_prefix('F').and_then(|s| s.parse::<u32>().ok()) {
        return (1..=24).contains(&n).then_some(0x6F + n);
    }
    if let Some(n) = name.strip_prefix("NUM").and_then(|s| s.parse::<u32>().ok()) {
        return (n <= 9).then_some(0x60 + n);
    }
    if name.len() == 1 {
        let c = name.as_bytes()[0];
        if c.is_ascii_uppercase() || c.is_ascii_digit() {
            return Some(c as u32);
        }
    }
    if let Some((_, v)) = VK_MOUSE.iter().find(|(n, _)| *n == name) {
        return Some(*v);
    }
    Some(match name {
        "SPACE" => 0x20, "INSERT" => 0x2D, "DELETE" => 0x2E, "HOME" => 0x24, "END" => 0x23,
        "PAGEUP" => 0x21, "PAGEDOWN" => 0x22, "TAB" => 0x09, "ENTER" => 0x0D, "BACKSPACE" => 0x08,
        "ESCAPE" => 0x1B, "LEFT" => 0x25, "UP" => 0x26, "RIGHT" => 0x27, "DOWN" => 0x28,
        "`" => 0xC0, "-" => 0xBD, "=" => 0xBB, "[" => 0xDB, "]" => 0xDD, ";" => 0xBA, "'" => 0xDE,
        "," => 0xBC, "." => 0xBE, "/" => 0xBF, "\\" => 0xDC,
        "PAUSE" => 0x13, "SCROLLLOCK" => 0x91, "PRINTSCREEN" => 0x2C,
        _ => return None,
    })
}

fn modifier(name: &str) -> Option<u32> {
    match name {
        "CTRL" | "CONTROL" => Some(MOD_CONTROL),
        "ALT" => Some(MOD_ALT),
        "SHIFT" => Some(MOD_SHIFT),
        "WIN" => Some(MOD_WIN),
        _ => None,
    }
}

fn alias(p: &str) -> &str {
    match p {
        "INS" => "INSERT", "DEL" => "DELETE", "PGUP" => "PAGEUP", "PGDOWN" | "PGDN" => "PAGEDOWN",
        "META" => "WIN", "RETURN" => "ENTER", "ESC" => "ESCAPE", "BKSP" => "BACKSPACE",
        "PRINT" => "PRINTSCREEN", "SCRLK" => "SCROLLLOCK", "MIDDLE" | "MOUSE3" => "MOUSEMIDDLE",
        "XBUTTON1" => "MOUSE4", "XBUTTON2" => "MOUSE5",
        other => other,
    }
}

fn split(text: &str) -> Vec<String> {
    text.replace(' ', "").split('+').filter(|p| !p.trim().is_empty()).map(|p| alias(&p.trim().to_uppercase()).to_string()).collect()
}

fn pretty(key: &str) -> String {
    let fixed = match key {
        "CTRL" => "Ctrl", "ALT" => "Alt", "SHIFT" => "Shift", "WIN" => "Win", "SPACE" => "Space",
        "INSERT" => "Insert", "DELETE" => "Delete", "HOME" => "Home", "END" => "End", "PAGEUP" => "PageUp",
        "PAGEDOWN" => "PageDown", "UP" => "Up", "DOWN" => "Down", "LEFT" => "Left", "RIGHT" => "Right",
        "TAB" => "Tab", "ENTER" => "Enter", "BACKSPACE" => "Backspace", "ESCAPE" => "Esc",
        "MOUSE4" => "Mouse4", "MOUSE5" => "Mouse5", "MOUSEMIDDLE" => "MouseMiddle", "PAUSE" => "Pause",
        "SCROLLLOCK" => "ScrollLock", "PRINTSCREEN" => "PrintScreen",
        _ => "",
    };
    if !fixed.is_empty() {
        fixed.to_string()
    } else if let Some(n) = key.strip_prefix("NUM") {
        format!("Num{n}")
    } else {
        key.to_string()
    }
}

/// «ctrl+alt+f8» → «Ctrl+Alt+F8». Ошибка с понятным текстом, если сочетание не годится.
pub fn normalize(text: &str) -> Result<String, String> {
    let parts = split(text);
    let keys: Vec<&String> = parts.iter().filter(|p| modifier(p).is_none()).collect();
    if keys.is_empty() {
        return Err(crate::t!("Нужна основная клавиша, а не только Ctrl/Alt/Shift", "A main key is required, not only Ctrl/Alt/Shift").into());
    }
    if keys.len() > 1 {
        return Err(crate::t!("Только одно сочетание: модификаторы и одна клавиша", "One combination only: modifiers and a single key").into());
    }
    let key = keys[0];
    if vk(key).is_none() {
        let mut t = key.to_lowercase();
        if let Some(f) = t.get_mut(0..1) {
            f.make_ascii_uppercase();
        }
        return Err(crate::tf!("Клавиша {t} не поддерживается", "Key {t} is not supported"));
    }
    let mut out: Vec<String> = ["CTRL", "ALT", "SHIFT", "WIN"]
        .iter()
        .filter(|m| parts.iter().any(|p| modifier(p) == modifier(m)))
        .map(|m| pretty(m))
        .collect();
    out.push(pretty(key));
    Ok(out.join("+"))
}

/// «Ctrl+Alt+F8» → (модификаторы с MOD_NOREPEAT, виртуальный код).
pub fn parse_hotkey(text: &str) -> Result<(u32, u32), String> {
    let mut mods = MOD_NOREPEAT;
    let mut code = None;
    for part in text.split('+').map(|p| p.trim().to_uppercase()).filter(|p| !p.is_empty()) {
        if let Some(m) = modifier(&part) {
            mods |= m;
        } else if let Some(v) = vk(&part) {
            code = Some(v);
        } else {
            return Err(crate::tf!("Неизвестная клавиша {part:?} в {text:?}", "Unknown key {part:?} in {text:?}"));
        }
    }
    code.map(|c| (mods, c)).ok_or_else(|| crate::tf!("В {text:?} нет основной клавиши", "{text:?} has no main key"))
}

pub fn has_mouse(text: &str) -> bool {
    split(text).iter().any(|p| VK_MOUSE.iter().any(|(n, _)| n == p))
}

/// Одна клавиша без модификаторов: игра её не получит, пока сочетание занято программой.
pub fn is_bare(text: &str) -> bool {
    let p = split(text);
    p.len() == 1 && modifier(&p[0]).is_none()
}

/// Как показывать сочетание в интерфейсе: у кнопок мыши — пояснение.
pub fn display(text: &str) -> String {
    let names = if crate::i18n::is_en() {
        [("Mouse4", "Mouse4 (side button, back)"), ("Mouse5", "Mouse5 (side button, forward)"), ("MouseMiddle", "MouseMiddle (wheel click)")]
    } else {
        [("Mouse4", "Mouse4 (боковая «назад»)"), ("Mouse5", "Mouse5 (боковая «вперёд»)"), ("MouseMiddle", "MouseMiddle (колёсико)")]
    };
    for (name, shown) in names {
        if let Some(head) = text.strip_suffix(name) {
            return format!("{head}{shown}");
        }
    }
    text.to_string()
}

/// Нажато ли сочетание прямо сейчас: основная клавиша и ровно заданные модификаторы.
pub fn combo_active(mods: u32, code: u32, down: impl Fn(u32) -> bool) -> bool {
    if !down(code) {
        return false;
    }
    let want: [(u32, &[u32]); 4] = [(MOD_CONTROL, &[0x11]), (MOD_ALT, &[0x12]), (MOD_SHIFT, &[0x10]), (MOD_WIN, &[0x5B, 0x5C])];
    want.iter().all(|(bit, keys)| (mods & bit != 0) == keys.iter().any(|k| down(*k)))
}

/// {команда: название команды, с которой совпало}.
pub fn find_conflicts(mapping: &[(String, String)]) -> BTreeMap<String, String> {
    let mut seen: BTreeMap<String, String> = BTreeMap::new();
    let mut out = BTreeMap::new();
    for (key, text) in mapping {
        let Ok(n) = normalize(text) else { continue };
        if let Some(first) = seen.get(&n) {
            let title = COMMANDS.iter().find(|c| c.key == first).map_or("", |c| c.name());
            out.insert(key.clone(), title.to_string());
        } else {
            seen.insert(n, key.clone());
        }
    }
    out
}

/// Сочетания из config["hotkeys"]; неверные и повторяющиеся заменяются стандартными.
pub fn effective(cfg: &serde_json::Value) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = COMMANDS
        .iter()
        .map(|c| {
            let v = cfg.get(c.key).and_then(|v| v.as_str()).filter(|s| !s.is_empty()).unwrap_or(c.default);
            (c.key.to_string(), normalize(v).unwrap_or_else(|_| c.default.to_string()))
        })
        .collect();
    let conflicts = find_conflicts(&out);
    for (k, v) in out.iter_mut() {
        if conflicts.contains_key(k) {
            *v = COMMANDS.iter().find(|c| c.key == k).unwrap().default.to_string();
        }
    }
    out
}
