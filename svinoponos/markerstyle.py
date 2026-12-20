"""Как рисовать точки на карте: круги или значки, цвета по группам. Не зависит от PyQt6."""
from __future__ import annotations

import re
from dataclasses import dataclass, field

DEFAULT_COLORS = {
    "chest": "#e8c26a",
    "safe": "#f29a5c",
    "puzzle": "#62cfe0",
    "combat": "#f2777a",
    "mail": "#8fa8ff",
    "lore": "#b99cf0",
    "other": "#9aa3b2",
}
_HEX = re.compile(r"^#[0-9a-fA-F]{6}$")

MODES = ("circles", "icons")
MODE_RU = {"circles": "Круги", "icons": "Значки (как в игре)"}

# type_id -> рисунок значка
_GLYPH_BY_TYPE = {
    1: "chest", 2: "chest", 3: "chest", 4: "chest", 16: "chest",
    5: "safe",
    6: "puzzle", 7: "puzzle", 9: "puzzle", 53: "puzzle",
    8: "bulb",
    10: "bolt", 19: "bolt", 48: "bolt",
    12: "swords", 14: "swords", 15: "swords", 49: "swords", 50: "swords", 51: "swords",
    17: "parcel", 18: "envelope",
    21: "scroll", 60: "scroll", 61: "scroll", 64: "scroll",
    22: "frame", 26: "check",
    101: "pin", 102: "speech",
}
GLYPHS = ("chest", "safe", "puzzle", "bulb", "bolt", "swords", "parcel", "envelope", "scroll", "frame",
          "check", "pin", "speech", "diamond")


def glyph_for(type_id: int) -> str:
    return _GLYPH_BY_TYPE.get(type_id, "diamond")


def valid_color(value) -> bool:
    return isinstance(value, str) and bool(_HEX.match(value))


@dataclass
class MarkerStyle:
    mode: str = "circles"
    size: float = 1.0                     # множитель размера: 0.6 … 1.8
    colors: dict[str, str] = field(default_factory=dict)

    def color(self, group: str) -> str:
        c = self.colors.get(group)
        return c.lower() if valid_color(c) else DEFAULT_COLORS.get(group, DEFAULT_COLORS["other"])

    @classmethod
    def from_config(cls, data: dict | None) -> "MarkerStyle":
        data = data or {}
        mode = data.get("mode") if data.get("mode") in MODES else "circles"
        try:
            size = min(1.8, max(0.6, float(data.get("size", 1.0))))
        except (TypeError, ValueError):
            size = 1.0
        colors = {g: str(c).lower() for g, c in (data.get("colors") or {}).items()
                  if g in DEFAULT_COLORS and valid_color(c)}
        return cls(mode, size, colors)

    def to_config(self) -> dict:
        # храним только то, что отличается от умолчаний
        custom = {g: c for g, c in self.colors.items() if g in DEFAULT_COLORS and valid_color(c)
                  and c.lower() != DEFAULT_COLORS[g]}
        return {"mode": self.mode, "size": round(self.size, 2), "colors": custom}
