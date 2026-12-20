"""Лёгкие замеры производительности: сколько миллисекунд тратят этапы и сколько процессора съедает программа.

Раз в 10 секунд одна строка в журнал (только числа, без картинок и сети). Нужна, чтобы видеть, что именно
нагружает систему на конкретном компьютере.
"""
from __future__ import annotations

import logging
import threading
import time

log = logging.getLogger("svinoponos.perf")

REPORT_EVERY = 10.0


class PerfStats:
    def __init__(self) -> None:
        self._lock = threading.Lock()
        self._acc: dict[str, list[float]] = {}   # имя → [сумма мс, число, максимум]
        self._t0 = time.monotonic()
        self._cpu0 = time.process_time()
        self._next = self._t0 + REPORT_EVERY

    def add(self, name: str, ms: float) -> None:
        with self._lock:
            a = self._acc.setdefault(name, [0.0, 0, 0.0])
            a[0] += ms
            a[1] += 1
            if ms > a[2]:
                a[2] = ms

    def count(self, name: str) -> None:
        self.add(name, 0.0)

    def maybe_report(self) -> None:
        now = time.monotonic()
        if now < self._next:
            return
        with self._lock:
            acc, self._acc = self._acc, {}
        wall = now - self._t0
        cpu = time.process_time() - self._cpu0
        self._t0, self._cpu0, self._next = now, time.process_time(), now + REPORT_EVERY
        parts = [f"cpu {100 * cpu / max(wall, 1e-6):.0f}% ядра"]
        for k in sorted(acc):
            s, n, mx = acc[k]
            parts.append(f"{k}: {n / wall:.1f}/с" + (f" ≈{s / n:.1f} мс (макс {mx:.0f})" if s > 0 else ""))
        log.info("perf · " + " · ".join(parts))


STATS = PerfStats()


# ---------------------------------------------------------------- подстройка под компьютер
import os
from dataclasses import dataclass


@dataclass(frozen=True)
class HwProfile:
    """Сколько ресурсов можно брать у игры. Зависит от числа логических процессоров и выбранного режима,
    а не от названия процессора: одинаково работает на Intel (в т.ч. гибридных), AMD Ryzen и старых 4-ядерных."""
    mode: str
    logical: int
    tier: str              # low | mid | high
    ort_threads: int       # потоков ONNX Runtime у распознавания
    cv_threads: int        # потоков OpenCV
    budget: float          # сколько «ядер» процессора программе позволено в среднем
    ocr_gap: float         # пауза после распознавания = длительность × это число (ограничение доли времени)


def detect(mode: str = "auto", logical: int | None = None) -> HwProfile:
    n = logical if logical else (os.cpu_count() or 4)
    tier = "low" if n <= 4 else ("mid" if n <= 8 else "high")
    if mode == "normal":
        return HwProfile(mode, n, tier, 2 if n > 4 else 1, 2 if n > 4 else 1, 99.0, 0.0)
    if mode == "light":
        return HwProfile(mode, n, tier, 1, 1, 0.15, 3.0)
    table = {"low": (1, 1, 0.25, 3.0), "mid": (1, 1, 0.30, 2.0), "high": (2, 2, 0.40, 1.0)}
    ort, cv, budget, gap = table[tier]
    return HwProfile("auto", n, tier, ort, cv, budget, gap)


class LoadGovernor:
    """Следит за процессорным временем самой программы и растягивает паузы между опросами, если оно выше бюджета.
    Раз в 2 секунды: выше бюджета — паузы ×1.3 (до ×4), заметно ниже — обратно к ×1. Игре от этого только легче:
    программа сама уступает, когда компьютеру тесно."""

    WINDOW = 2.0
    MAX_SCALE = 4.0

    def __init__(self, budget: float = 0.4):
        self.budget = budget
        self.scale = 1.0
        self._t = time.monotonic()
        self._cpu = time.process_time()

    def update(self) -> float:
        now = time.monotonic()
        wall = now - self._t
        if wall < self.WINDOW:
            return self.scale
        cpu = time.process_time() - self._cpu
        self._t, self._cpu = now, time.process_time()
        used = cpu / wall                       # в «ядрах»: 1.0 — одно ядро занято целиком
        if used > self.budget:
            self.scale = min(self.MAX_SCALE, self.scale * 1.3)
        elif used < 0.6 * self.budget:
            self.scale = max(1.0, self.scale / 1.15)
        return self.scale


PROFILE = detect("auto")
GOV = LoadGovernor(PROFILE.budget)


def configure(mode: str = "auto") -> HwProfile:
    """Выбрать режим нагрузки (auto | light | normal). Вызывается при запуске и при смене настройки."""
    global PROFILE
    if mode not in ("auto", "light", "normal"):
        mode = "auto"
    PROFILE = detect(mode)
    GOV.budget = PROFILE.budget
    GOV.scale = 1.0
    log.info("Нагрузка: режим %s, логических процессоров %d (%s), потоков OCR %d, OpenCV %d, бюджет %.2f ядра",
             PROFILE.mode, PROFILE.logical, PROFILE.tier, PROFILE.ort_threads, PROFILE.cv_threads, PROFILE.budget)
    return PROFILE
