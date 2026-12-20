"""Список команд с глобальными горячими клавишами и проверка сочетаний (без Qt и без WinAPI)."""
from __future__ import annotations

from dataclasses import dataclass

from .winapi import _MODS, _VK, VK_MOUSE

BASE_ID = 0xB001


@dataclass(frozen=True)
class Command:
    key: str          # ключ в config["hotkeys"]
    title: str
    hint: str
    default: str

    @property
    def hk_id(self) -> int:
        return BASE_ID + [c.key for c in COMMANDS].index(self.key)


COMMANDS: tuple[Command, ...] = (
    Command("collect", "Взято", "Отметить текущую цель взятой", "Ctrl+Alt+F8"),
    Command("postpone", "Отложить", "Убрать цель в конец очереди", "Ctrl+Alt+F9"),
    Command("review", "Нет на месте", "Убрать цель в «На проверке»", "Ctrl+Alt+F10"),
    Command("startstop", "Старт / Стоп", "Включить или выключить чтение экрана", "Ctrl+Alt+F7"),
    Command("arrow", "Стрелка", "Показать или скрыть стрелку поверх игры", "Ctrl+Alt+F11"),
    Command("minimap", "Мини-карта", "Показать или скрыть наложение на мини-карту", "Ctrl+Alt+F12"),
)
BY_KEY = {c.key: c for c in COMMANDS}
BY_ID = {c.hk_id: c for c in COMMANDS}
DEFAULTS = {c.key: c.default for c in COMMANDS}

# как называет клавиши Qt (QKeySequence.toString) → то, что понимает parse_hotkey
_ALIASES = {"INS": "INSERT", "DEL": "DELETE", "PGUP": "PAGEUP", "PGDOWN": "PAGEDOWN", "PGDN": "PAGEDOWN",
            "META": "WIN", "RETURN": "ENTER", "ESC": "ESCAPE", "BKSP": "BACKSPACE",
            "PRINT": "PRINTSCREEN", "SCRLK": "SCROLLLOCK", "MIDDLE": "MOUSEMIDDLE", "MOUSE3": "MOUSEMIDDLE",
            "XBUTTON1": "MOUSE4", "XBUTTON2": "MOUSE5"}
_MOD_ORDER = ("CTRL", "ALT", "SHIFT", "WIN")
_PRETTY = {"CTRL": "Ctrl", "ALT": "Alt", "SHIFT": "Shift", "WIN": "Win", "SPACE": "Space", "INSERT": "Insert",
           "DELETE": "Delete", "HOME": "Home", "END": "End", "PAGEUP": "PageUp", "PAGEDOWN": "PageDown",
           "UP": "Up", "DOWN": "Down", "LEFT": "Left", "RIGHT": "Right", "TAB": "Tab", "ENTER": "Enter",
           "BACKSPACE": "Backspace", "ESCAPE": "Esc", "MOUSE4": "Mouse4", "MOUSE5": "Mouse5",
           "MOUSEMIDDLE": "MouseMiddle", "PAUSE": "Pause", "SCROLLLOCK": "ScrollLock",
           "PRINTSCREEN": "PrintScreen"}


def _split(text: str) -> list[str]:
    parts = [p.strip().upper() for p in (text or "").replace(" ", "").split("+") if p.strip()]
    return [_ALIASES.get(p, p) for p in parts]


def normalize(text: str) -> str:
    """'ctrl+alt+f8' → 'Ctrl+Alt+F8'. ValueError с понятным текстом, если сочетание не годится."""
    parts = _split(text)
    mods = [p for p in parts if p in _MODS]
    keys = [p for p in parts if p not in _MODS]
    if not keys:
        raise ValueError("Нужна основная клавиша, а не только Ctrl/Alt/Shift")
    if len(keys) > 1:
        raise ValueError("Только одно сочетание: модификаторы и одна клавиша")
    key = keys[0]
    if key not in _VK:
        raise ValueError(f"Клавиша {key.title()} не поддерживается")
    mods = [m for m in _MOD_ORDER if m in {"CTRL" if x == "CONTROL" else x for x in mods}]
    return "+".join([_PRETTY[m] for m in mods] + [_PRETTY.get(key, "Num" + key[3:] if key.startswith("NUM") else key)])


def has_mouse(text: str) -> bool:
    return any(p in VK_MOUSE for p in _split(text))


_MOUSE_NAMES = {"Mouse4": "Mouse4 (боковая «назад»)", "Mouse5": "Mouse5 (боковая «вперёд»)",
                "MouseMiddle": "MouseMiddle (колёсико)"}


def display(text: str) -> str:
    """Как показывать сочетание в интерфейсе: у кнопок мыши добавляется пояснение."""
    for name, shown in _MOUSE_NAMES.items():
        if text.endswith(name):
            return text[:-len(name)] + shown
    return text


def is_bare(text: str) -> bool:
    """Одна клавиша без Ctrl/Alt/Shift/Win: игра её не получит, пока сочетание занято программой."""
    parts = _split(text)
    return len(parts) == 1 and parts[0] not in _MODS


def find_conflicts(mapping: dict[str, str]) -> dict[str, str]:
    """{команда: название команды, с которой совпало}. Сравнение без учёта регистра и порядка модификаторов."""
    seen: dict[str, str] = {}
    out: dict[str, str] = {}
    for key, text in mapping.items():
        try:
            norm = normalize(text)
        except ValueError:
            continue
        if norm in seen:
            out[key] = BY_KEY[seen[norm]].title
        else:
            seen[norm] = key
    return out


def effective(config_hotkeys: dict) -> dict[str, str]:
    """Сочетания из конфига; неверные значения заменяются стандартными."""
    out = {}
    for c in COMMANDS:
        try:
            out[c.key] = normalize(config_hotkeys.get(c.key) or c.default)
        except ValueError:
            out[c.key] = c.default
    # дубликаты в старом конфиге: второй получает стандартное сочетание
    for key, other in find_conflicts(out).items():
        out[key] = BY_KEY[key].default
    return out
