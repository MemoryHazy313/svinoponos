"""Выбор цели и направление на неё.

Координаты карты: x вправо, y вниз (пиксели эталонной карты 6144×4096).
Пеленг считается по часовой стрелке от «вверх по карте» (север), в градусах.
"""
from __future__ import annotations

import math
from dataclasses import dataclass

from .markers import Marker


@dataclass
class PlayerPose:
    x: float
    y: float
    heading: float | None = None   # куда повёрнута камера/мини-карта, градусы; None — неизвестно
    layer: str = "surface"
    source: str = "manual"         # manual | minimap
    confidence: float = 1.0


def bearing(x0: float, y0: float, x1: float, y1: float) -> float:
    """Пеленг с точки 0 на точку 1: 0° — вверх по карте, 90° — вправо."""
    return math.degrees(math.atan2(x1 - x0, -(y1 - y0))) % 360.0


def relative_angle(target_bearing: float, heading: float | None) -> float:
    """Угол стрелки на экране: относительно направления камеры, если оно известно."""
    if heading is None:
        return target_bearing
    return (target_bearing - heading) % 360.0


def shortest_turn(current: float, target: float) -> float:
    """Разница углов в диапазоне (-180, 180] для плавного поворота стрелки."""
    d = (target - current + 180.0) % 360.0 - 180.0
    return 180.0 if d == -180.0 else d


class Router:
    """Ближайшая подходящая цель с удержанием и ручной фиксацией.

    - hold_distance: пока текущая цель ближе этого расстояния, на другую не переключаемся;
    - locked: цель выбрана вручную (клик) — держим её, пока её не возьмут/отложат или пока не снимут фиксацию;
    - отложенные точки идут после всех остальных.
    """

    def __init__(self, hold_distance: float | None = 150):
        self.hold_distance = hold_distance
        self.current: Marker | None = None
        self.locked = False
        self.mode = "nearest"                 # "nearest" — ближайшая; "plan" — по готовому порядку обхода
        self.rank: dict[int, int] = {}        # id точки -> место в плане

    def set_plan(self, ordered: list[Marker] | None) -> None:
        """Готовый порядок обхода (planner.plan_route). None/пусто — плана нет."""
        self.rank = {m.id: i for i, m in enumerate(ordered or [])}

    @property
    def planned(self) -> bool:
        return self.mode == "plan" and bool(self.rank)

    def _plan_key(self, m: Marker, postponed: set[int], pose: "PlayerPose | None"):
        # отложенные — в конец; точки вне плана (появились после расчёта) — после плана, ближайшие первыми
        far = pose is not None and m.id not in self.rank
        return (m.id in postponed, m.id not in self.rank, self.rank.get(m.id, 0),
                m.distance_to(pose.x, pose.y) if far else 0.0, m.id)

    def lock(self, marker: Marker | None) -> None:
        self.current = marker
        self.locked = marker is not None

    def unlock(self) -> None:
        self.locked = False

    def pick(self, candidates: list[Marker], pose: PlayerPose | None,
             postponed: set[int] | None = None) -> Marker | None:
        postponed = postponed or set()
        if not candidates:
            self.current = None
            self.locked = False
            return None
        ids = {m.id for m in candidates}
        if self.locked and self.current is not None and self.current.id in ids:
            return self.current
        self.locked = False
        if self.planned:
            self.current = min(candidates, key=lambda m: self._plan_key(m, postponed, pose))
            return self.current
        if pose is None:
            # без позиции — первая по порядку (стабильно), но удерживаем выбранную
            if self.current is not None and self.current.id in ids:
                return self.current
            self.current = sorted(candidates, key=lambda m: (m.id in postponed, m.id))[0]
            return self.current

        def key(m: Marker):
            return (m.id in postponed, m.distance_to(pose.x, pose.y))

        best = min(candidates, key=key)
        cur = self.current
        if (cur is not None and cur.id in ids and self.hold_distance is not None
                and (cur.id in postponed) == (best.id in postponed)
                and cur.distance_to(pose.x, pose.y) <= self.hold_distance):
            return cur
        self.current = best
        return best

    def queue(self, candidates: list[Marker], pose: PlayerPose | None,
              postponed: set[int] | None = None, limit: int = 200) -> list[Marker]:
        postponed = postponed or set()
        if self.planned:
            return sorted(candidates, key=lambda m: self._plan_key(m, postponed, pose))[:limit]
        if pose is None:
            return sorted(candidates, key=lambda m: (m.id in postponed, m.id))[:limit]
        return sorted(candidates, key=lambda m: (m.id in postponed, m.distance_to(pose.x, pose.y)))[:limit]
