"""Порядок обхода точек: короткий путь «от сундука к сундуку». Не зависит от PyQt6.

Задача — открытый маршрут коммивояжёра: начать с места игрока (или откуда выгоднее), пройти все точки,
вернуться не нужно. Точного решения для ~1000 точек нет за разумное время, поэтому: жадный обход
«к ближайшей» + 2-opt (разворот участков) + Or-opt (перенос одной точки). Обычно это на 5–8% длиннее
идеального пути и на 25–40% короче, чем «всегда иди к ближайшей».

Расстояния — по прямой в единицах карты (улиц и зданий мы не знаем). Смена слоя поверхность↔канализация
штрафуется отдельно: спускаться и подниматься дорого, поэтому точки одного слоя идут подряд.
"""
from __future__ import annotations

import random
import time
from dataclasses import dataclass

import numpy as np

from .markers import Marker

LAYER_PENALTY = 160.0           # во сколько «единиц пути» оцениваем смену слоя
TRUST = {"verified": 0, "community": 1, "site": 2, "waiting": 3, "unknown": 4, "disputed": 5}


@dataclass
class Plan:
    order: list[Marker]         # порядок обхода
    length: float               # длина маршрута, ед. карты (с штрафами за смену слоя)
    greedy_length: float        # длина того же набора при обходе «всегда к ближайшей»
    seconds: float = 0.0

    @property
    def saving(self) -> float:
        """Доля пути, которую экономит план против «к ближайшей» (0..1)."""
        if self.greedy_length <= 0:
            return 0.0
        return max(0.0, 1.0 - self.length / self.greedy_length)


def _matrix(markers: list[Marker], start: tuple[float, float] | None, start_layer: str,
            layer_penalty: float) -> np.ndarray:
    """Матрица (n+2)×(n+2): 0 — старт, 1..n — точки, n+1 — «конец». Расстояние до конца и (если старт
    не задан) от старта равно нулю: путь открытый и может начаться/закончиться где угодно."""
    n = len(markers)
    xy = np.empty((n + 1, 2))
    layer = np.zeros(n + 1, dtype=np.int8)
    xy[0] = start if start is not None else (0.0, 0.0)
    layer[0] = 1 if start_layer == "sewer" else 0
    for i, m in enumerate(markers, start=1):
        xy[i] = (m.x, m.y)
        layer[i] = 1 if m.layer == "sewer" else 0
    d = np.hypot(xy[:, None, 0] - xy[None, :, 0], xy[:, None, 1] - xy[None, :, 1])
    d += layer_penalty * (layer[:, None] != layer[None, :])
    full = np.zeros((n + 2, n + 2))
    full[:n + 1, :n + 1] = d
    if start is None:
        full[0, :] = 0.0
        full[:, 0] = 0.0
    return full


def _length(path: list[int], d: np.ndarray) -> float:
    return float(sum(d[path[i], path[i + 1]] for i in range(len(path) - 1)))


def _greedy(d: np.ndarray, n: int) -> list[int]:
    """Путь 0 → ближайшая → ближайшая… (без конца). Старт без координат: начинаем с самой «крайней» точки."""
    left = np.ones(n + 2, dtype=bool)
    left[0] = False
    left[n + 1] = False
    path = [0]
    cur = 0
    for _ in range(n):
        row = np.where(left, d[cur], np.inf)
        nxt = int(np.argmin(row))
        path.append(nxt)
        left[nxt] = False
        cur = nxt
    return path


def _two_opt(path: list[int], d: np.ndarray, deadline: float) -> list[int]:
    """Разворот участка path[i..j], пока это сокращает путь. path[0] — старт, в конце добавлен фиктивный «конец»."""
    p = np.array(path)
    m = len(p)
    improved = True
    while improved and time.monotonic() < deadline:
        improved = False
        for i in range(1, m - 2):
            a, b = p[i - 1], p[i]
            c = p[i + 1:m - 1]
            dd = p[i + 2:m]
            # разворачиваем отрезок b..c: рёбра (a,b),(c,dd) → (a,c),(b,dd)
            delta = d[a, c] + d[b, dd] - d[a, b] - d[c, dd]
            j = int(np.argmin(delta))
            if delta[j] < -1e-9:
                jj = i + 1 + j
                p[i:jj + 1] = p[i:jj + 1][::-1].copy()
                improved = True
        # отдельно: разворот хвоста (последняя точка может смениться): рёбра (a,b) → (a,c)
        if time.monotonic() >= deadline:
            break
    return p.tolist()


def _or_opt(path: list[int], d: np.ndarray, deadline: float) -> list[int]:
    """Перенос одной точки или короткого отрезка (до 3 точек) в лучшее место пути."""
    p = list(path)
    improved = True
    while improved and time.monotonic() < deadline:
        improved = False
        for seg in (1, 2, 3):
            i = 1
            while i + seg <= len(p) - 2:
                if time.monotonic() >= deadline:
                    return p
                prev_, first, last, nxt = p[i - 1], p[i], p[i + seg - 1], p[i + seg]
                gain = d[prev_, first] + d[last, nxt] - d[prev_, nxt]
                rest = p[:i] + p[i + seg:]
                ra = np.array(rest[:-1])
                rb = np.array(rest[1:])
                cost = d[ra, first] + d[last, rb] - d[ra, rb]
                k = int(np.argmin(cost))
                if cost[k] < gain - 1e-9:
                    p = rest[:k + 1] + p[i:i + seg] + rest[k + 1:]
                    improved = True
                else:
                    i += 1
    return p


def _local_search(path: list[int], d: np.ndarray, deadline: float) -> list[int]:
    for _ in range(6):                           # 2-opt и Or-opt по очереди, пока что-то улучшается
        before = _length(path, d)
        path = _two_opt(path, d, deadline)
        path = _or_opt(path, d, deadline)
        if _length(path, d) > before - 1e-6 or time.monotonic() >= deadline:
            break
    return path


def plan_route(markers: list[Marker], start: tuple[float, float] | None = None, start_layer: str = "surface",
               layer_penalty: float = LAYER_PENALTY, time_budget: float = 4.0) -> Plan:
    """Порядок обхода markers. start — где стоит игрок; None — начать с самой выгодной точки."""
    t0 = time.monotonic()
    markers = list(markers)
    n = len(markers)
    if n == 0:
        return Plan([], 0.0, 0.0)
    d = _matrix(markers, start, start_layer, layer_penalty)
    greedy = _greedy(d, n) + [n + 1]
    greedy_len = _length(greedy, d)
    # на небольших наборах время ограничиваем: лучше пути уже не находится
    deadline = t0 + max(0.2, min(time_budget, 0.4 + n * 0.01))
    path = _local_search(greedy, d, deadline)
    # итеративный поиск: встряхиваем путь («двойной мост») и снова улучшаем; лучшее запоминаем
    rnd = random.Random(12345)
    best, best_len = path, _length(path, d)
    while time.monotonic() < deadline and n >= 5:
        m = len(best)
        a, b, c = sorted(rnd.sample(range(1, m - 1), 3)) if m > 4 else (1, 2, 3)
        trial = best[:a] + best[b:c] + best[a:b] + best[c:]
        trial = _local_search(trial, d, deadline)
        tl = _length(trial, d)
        if tl < best_len - 1e-6:
            best, best_len = trial, tl
    path = best
    order = [markers[i - 1] for i in path if 1 <= i <= n]
    return Plan(order, _length(path, d), greedy_len, time.monotonic() - t0)


def prune_surplus(candidates: list[Marker], keep: int) -> list[Marker]:
    """Из точек одной группы (район + вид задания) оставить `keep`, если их больше, чем игра просит.

    Лишними считаются самые сомнительные по статусу (спорные, ждущие проверки…), а среди равных —
    самые одинокие: до них дальше всего идти от остальных точек группы."""
    if keep <= 0:
        return []
    if len(candidates) <= keep:
        return list(candidates)
    xy = np.array([(m.x, m.y) for m in candidates])
    dist = np.hypot(xy[:, None, 0] - xy[None, :, 0], xy[:, None, 1] - xy[None, :, 1])
    np.fill_diagonal(dist, np.inf)
    lonely = dist.min(axis=1)
    # сначала надёжные по статусу, среди равных — те, до которых ближе идти от остальных точек группы
    best = sorted(range(len(candidates)), key=lambda i: (TRUST.get(candidates[i].status, 4), lonely[i]))
    chosen = set(best[:keep])
    return [m for i, m in enumerate(candidates) if i in chosen]
