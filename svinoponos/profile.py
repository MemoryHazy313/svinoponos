"""Журнал игрока: отдельный JSON на каждый UID.

Статусы точки:
  remaining  — ещё не взята (по умолчанию, в файле не хранится);
  collected  — взята;
  postponed  — отложена, идёт в конец очереди;
  review     — нужно проверить (точка не нашлась, сомнения и т. п.).

Файл пишется атомарно (через .tmp). «Копия» — снимок журнала с отметкой времени,
хранятся последние MAX_BACKUPS. Undo — до 200 последних изменений в рамках сессии.
"""
from __future__ import annotations

import json
import logging
import re
import shutil
from dataclasses import dataclass
from datetime import datetime
from pathlib import Path

from .paths import profiles_dir

log = logging.getLogger("svinoponos.profile")

STATUSES = ("remaining", "collected", "postponed", "review")
STATUS_RU = {
    "remaining": "Осталось",
    "collected": "Взято",
    "postponed": "Отложено",
    "review": "На проверке",
}
UID_RE = re.compile(r"^[0-9]{10}$")
LOCAL_UID = "local"
UNDO_LIMIT = 200
MAX_BACKUPS = 20


@dataclass
class Change:
    marker_id: int
    old: str
    new: str
    at: str


class Profile:
    def __init__(self, uid: str = LOCAL_UID, folder: Path | None = None):
        if uid != LOCAL_UID and not UID_RE.match(uid):
            raise ValueError(f"UID должен состоять из 10 цифр, получено {uid!r}")
        self.uid = uid
        self.folder = folder or profiles_dir()
        self.path = self.folder / f"{uid}.json"
        self.states: dict[int, str] = {}
        self.history: list[dict] = []        # журнал находок: что, когда, во что
        self.settings: dict = {}             # настройки, привязанные к профилю (напр. коды сейфов)
        self._undo: list[Change] = []
        self._redo: list[Change] = []
        self.load()

    # ---------- файл
    def load(self) -> None:
        if not self.path.exists():
            return
        try:
            raw = json.loads(self.path.read_text(encoding="utf-8"))
        except (OSError, json.JSONDecodeError) as exc:
            broken = self.path.with_suffix(f".broken-{datetime.now():%Y%m%d-%H%M%S}.json")
            log.error("Профиль %s повреждён (%s). Сохранил его как %s, начинаю пустой.", self.uid, exc, broken.name)
            shutil.copy2(self.path, broken)
            return
        self.states = {int(k): v for k, v in raw.get("states", {}).items() if v in STATUSES and v != "remaining"}
        self.history = list(raw.get("history", []))[-5000:]
        self.settings = dict(raw.get("settings", {}))

    def save(self) -> None:
        data = {
            "format": "svinoponos-clone/1",
            "uid": self.uid,
            "saved_at": datetime.now().isoformat(timespec="seconds"),
            "states": {str(k): v for k, v in sorted(self.states.items())},
            "history": self.history[-5000:],
            "settings": self.settings,
        }
        tmp = self.path.with_suffix(".tmp")
        tmp.write_text(json.dumps(data, ensure_ascii=False, indent=1), encoding="utf-8")
        tmp.replace(self.path)

    def backup(self) -> Path:
        """Кнопка «Копия»."""
        self.save()
        dest = self.folder / "backups"
        dest.mkdir(exist_ok=True)
        target = dest / f"{self.uid}-{datetime.now():%Y%m%d-%H%M%S}.json"
        shutil.copy2(self.path, target)
        old = sorted(dest.glob(f"{self.uid}-*.json"))
        for extra in old[:-MAX_BACKUPS]:
            extra.unlink(missing_ok=True)
        return target

    def backups(self) -> list[Path]:
        return sorted((self.folder / "backups").glob(f"{self.uid}-*.json"), reverse=True)

    def restore(self, backup: Path) -> None:
        self.backup()  # текущее состояние тоже сохраняем, чтобы восстановление можно было откатить
        shutil.copy2(backup, self.path)
        self._undo.clear()
        self._redo.clear()
        self.load()

    # ---------- статусы
    def status(self, marker_id: int) -> str:
        return self.states.get(marker_id, "remaining")

    def set_status(self, marker_id: int, status: str, record: bool = True) -> bool:
        if status not in STATUSES:
            raise ValueError(status)
        old = self.status(marker_id)
        if old == status:
            return False
        self._apply(marker_id, status)
        if record:
            ch = Change(marker_id, old, status, datetime.now().isoformat(timespec="seconds"))
            self._undo.append(ch)
            del self._undo[:-UNDO_LIMIT]
            self._redo.clear()
            self.history.append({"id": marker_id, "from": old, "to": status, "at": ch.at})
        self.save()
        return True

    def _apply(self, marker_id: int, status: str) -> None:
        if status == "remaining":
            self.states.pop(marker_id, None)
        else:
            self.states[marker_id] = status

    def apply_many(self, changes: dict[int, str], source: str = "") -> int:
        """Массовый перенос отметок (перед ним делается копия). Взятые не понижаются до отложенных."""
        self.backup()
        rank = {"remaining": 0, "postponed": 1, "review": 2, "collected": 3}
        now = datetime.now().isoformat(timespec="seconds")
        n = 0
        for mid, st in changes.items():
            old = self.status(mid)
            if st == old or rank.get(st, 0) < rank.get(old, 0):
                continue
            self._apply(mid, st)
            self.history.append({"id": mid, "from": old, "to": st, "at": now, "import": source})
            n += 1
        self.save()
        return n

    def undo(self) -> Change | None:
        if not self._undo:
            return None
        ch = self._undo.pop()
        self._apply(ch.marker_id, ch.old)
        self._redo.append(ch)
        self.history.append({"id": ch.marker_id, "from": ch.new, "to": ch.old,
                             "at": datetime.now().isoformat(timespec="seconds"), "undo": True})
        self.save()
        return ch

    def redo(self) -> Change | None:
        if not self._redo:
            return None
        ch = self._redo.pop()
        self._apply(ch.marker_id, ch.new)
        self._undo.append(ch)
        self.save()
        return ch

    @property
    def can_undo(self) -> bool:
        return bool(self._undo)

    def counts(self, ids: set[int] | None = None) -> dict[str, int]:
        out = {s: 0 for s in STATUSES}
        pool = ids if ids is not None else set(self.states)
        for i in pool:
            out[self.status(i)] += 1
        return out


def known_profiles(folder: Path | None = None) -> list[str]:
    folder = folder or profiles_dir()
    return sorted(p.stem for p in folder.glob("*.json") if UID_RE.match(p.stem) or p.stem == LOCAL_UID)
