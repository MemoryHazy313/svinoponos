"""config.json: области экрана, пресеты, удержание цели, горячие клавиши, оверлей.

Области задаются в пикселях эталонного кадра 1920×1080. Для окна другого размера они
масштабируются коэффициентом min(W/1920, H/1080) — так же, как в игре масштабируется интерфейс.
"""
from __future__ import annotations

import copy
import json
import logging
from dataclasses import dataclass
from pathlib import Path

from .paths import app_dir

log = logging.getLogger("svinoponos.config")

REF_W, REF_H = 1920, 1080

EFFICIENT = "Эффективный способ сделать 100%"
FULL_TYPES = [15, 101, 12, 14, 51, 7, 10, 5, 9, 48, 8, 53, 19, 104, 2, 3, 18, 4, 16, 17, 102, 49, 103, 50]

DEFAULTS: dict = {
    "language": "auto",              # auto | ru | en
    "version": 1,
    "regions": {
        # x, y, w, h в эталоне 1920×1080
        "uid": {"x": 35, "y": 1044, "w": 175, "h": 36},
        "minimap": {"x": 0, "y": 0, "w": 428, "h": 360},   # не используется, оставлено для совместимости
    },
    # круг мини-карты в эталоне 1920×1080: центр и рабочий радиус (без кольца с буквами)
    "minimap_circle": {"cx": 190, "cy": 142, "r": 74},
    "capture": {
        "interval_ms": 40,           # минимальная пауза между кадрами мини-карты (привязка запускается по изменению картинки)
        "uid_interval_ms": 2000,     # опрос UID
        "pause_when_unfocused": True,
    },
    "navigation": {
        "preset": "Сундуки",
        "hold_distance": 150,        # null = удержание выключено; 100 / 150 / 200
        "statuses": ["verified", "community", "waiting", "site"],
        "layer": "surface",
        "district": "",
        "show_codes": True,
        "show_collected": False,
        "route_mode": "plan",        # plan — по рассчитанному порядку «от точки к точке»; nearest — всегда к ближайшей
    },
    # как рисуются точки на карте: круги или значки по виду задания; цвета по группам (пусто — по умолчанию)
    "marker_style": {"mode": "circles", "size": 1.0, "colors": {}},
    # нагрузка на процессор: auto — подстраивается под компьютер, light — минимум, normal — без ограничений
    "performance": {"mode": "auto"},
    "presets": {
        EFFICIENT: FULL_TYPES,
        # type_id из markers_cleaned.csv; «100% исследования» — ровно то, что игра считает в прогресс районов
        "100% исследования": FULL_TYPES,
        "Сундуки": [1, 2, 3, 4, 16],
        "Сундуки и почтовые ящики": [2, 3, 4, 16, 18],
        "Посылки": [17],
        "Сундуки, сейфы и загадки": [1, 2, 3, 4, 16, 5, 6, 7, 8, 10, 19, 48],
        "Все награды": None,   # всё, кроме типов без наград
    },
    "hotkeys": {
        "collect": "Ctrl+Alt+F8",
        "postpone": "Ctrl+Alt+F9",
        "review": "Ctrl+Alt+F10",
        "startstop": "Ctrl+Alt+F7",
        "arrow": "Ctrl+Alt+F11",
        "minimap": "Ctrl+Alt+F12",
        "only_in_game": True,
    },
    "overlay": {
        "enabled": False,
        "anchor": "top",             # top | bottom
        "offset_y": 120,
        "opacity": 0.92,
        "smoothing": 0.25,           # 0..1, доля поворота стрелки за кадр
    },
    "minimap_overlay": {
        "enabled": True,
        "map_opacity": 0.35,        # 0 — только точки и линия, без карты
    },
    "autocollect": {
        "enabled": True,
        "radius": 14,               # ед. карты: насколько близко к точке нужно стоять (по умолчанию)
        # по группам: загадки и бои решают в стороне от маркера — для них радиус больше
        "radius_by_group": {"chest": 14, "mail": 12, "safe": 20, "puzzle": 45, "combat": 60,
                            "lore": 25, "other": 40},
        "indoor_radius": 40,
        "indoor_radius_by_group": {"chest": 30, "mail": 24, "safe": 32, "puzzle": 60, "combat": 70, "lore": 28, "other": 32},
        "burst_window_s": 4.0,      # одно уведомление читается несколько раз: в это окно вторую точку рядом не отмечаем
        "burst_move": 22,           # ...если игрок не сдвинулся дальше, чем на столько единиц
        # если привязка по мини-карте потеряна (внутри здания) — радиус шире (indoor_radius_by_group)
        "indoor_target_radius": 70, # …а текущей цели засчитываем и дальше
        "interval_ms": 700,         # как часто читать уведомления, пока рядом есть точка
        "cooldown_s": 1.2,          # минимум между двумя автоотметками
        # где игра показывает полученные награды (эталон 1920×1080)
        "regions": [
            {"x": 1360, "y": 80, "w": 560, "h": 850},
            {"x": 425, "y": 904, "w": 1070, "h": 162},
        ],
    },
    "ocr": {
        "engine": "rapidocr",
        "uid_confirmations": 2,      # сколько одинаковых чтений подряд нужно для смены профиля
    },
}

HOLD_CHOICES = [None, 100, 150, 200]


def _merge(base: dict, override: dict) -> dict:
    out = copy.deepcopy(base)
    for k, v in (override or {}).items():
        if isinstance(v, dict) and isinstance(out.get(k), dict) and k != "presets":
            out[k] = _merge(out[k], v)
        else:
            out[k] = v
    return out


@dataclass
class Region:
    x: int
    y: int
    w: int
    h: int

    def scaled(self, win_x: int, win_y: int, win_w: int, win_h: int) -> tuple[int, int, int, int]:
        """Переводит область эталона в экранные координаты для окна игры заданного размера."""
        s = min(win_w / REF_W, win_h / REF_H)
        return (win_x + round(self.x * s), win_y + round(self.y * s),
                max(1, round(self.w * s)), max(1, round(self.h * s)))

    def as_dict(self) -> dict:
        return {"x": int(self.x), "y": int(self.y), "w": int(self.w), "h": int(self.h)}


class Config:
    def __init__(self, path: Path | None = None):
        self.path = path or app_dir() / "config.json"
        self.data = copy.deepcopy(DEFAULTS)
        self.load()

    def load(self) -> None:
        if not self.path.exists():
            self.save()
            return
        try:
            user = json.loads(self.path.read_text(encoding="utf-8"))
            self.data = _merge(DEFAULTS, user)
            # новые маршруты из обновлений программы добавляем к пользовательским
            added = False
            for name, ids in DEFAULTS["presets"].items():
                if name not in self.data["presets"]:
                    self.data["presets"][name] = ids
                    added = True
            # 0.2.1: наложение на мини-карту теперь включено по умолчанию
            # 0.2.1: быстрее мини-карта и автоотметка
            if self.data["capture"].get("interval_ms") in (250, 150):
                self.data["capture"]["interval_ms"] = 40
                added = True
            if self.data["autocollect"].get("cooldown_s") == 4:
                self.data["autocollect"]["cooldown_s"] = 1.2
                added = True
            if not self.data.get("mm_default_on"):
                self.data["minimap_overlay"]["enabled"] = True
                self.data["mm_default_on"] = True
                added = True
            if added:
                self.save()
        except (OSError, json.JSONDecodeError) as exc:
            bad = self.path.with_suffix(".broken.json")
            log.error("config.json не читается (%s), сохраняю как %s и беру настройки по умолчанию", exc, bad.name)
            try:
                self.path.replace(bad)
            except OSError:
                pass
            self.data = copy.deepcopy(DEFAULTS)
            self.save()

    def save(self) -> None:
        tmp = self.path.with_suffix(".tmp")
        tmp.write_text(json.dumps(self.data, ensure_ascii=False, indent=2), encoding="utf-8")
        tmp.replace(self.path)

    # удобные доступы
    def region(self, name: str) -> Region:
        r = self.data["regions"][name]
        return Region(int(r["x"]), int(r["y"]), int(r["w"]), int(r["h"]))

    def set_region(self, name: str, region: Region) -> None:
        self.data["regions"][name] = region.as_dict()
        self.save()

    def minimap_circle(self) -> tuple[float, float, float]:
        c = self.data["minimap_circle"]
        return float(c["cx"]), float(c["cy"]), float(c["r"])

    def set_minimap_circle(self, cx: float, cy: float, r: float) -> None:
        self.data["minimap_circle"] = {"cx": round(cx, 1), "cy": round(cy, 1), "r": round(r, 1)}
        self.save()

    def minimap_capture(self) -> tuple[Region, float, float, float]:
        """Область захвата вокруг круга и положение круга внутри неё (всё в эталоне 1920×1080)."""
        cx, cy, r = self.minimap_circle()
        pad = 18   # с запасом на кольцо со значками сторон света (компас)
        x0, y0 = max(0, int(cx - r - pad)), max(0, int(cy - r - pad))
        size = int(2 * (r + pad))
        return Region(x0, y0, size, size), cx - x0, cy - y0, r

    def presets(self) -> dict[str, set[int] | None]:
        return {name: (None if ids is None else {int(i) for i in ids})
                for name, ids in self.data["presets"].items()}

    @property
    def nav(self) -> dict:
        return self.data["navigation"]

    def set_nav(self, key: str, value) -> None:
        self.data["navigation"][key] = value
        self.save()
