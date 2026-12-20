"""Автоотметка сбора: если рядом с точкой появилось уведомление о награде — точка взята.

Читаются области уведомлений (справа и внизу экрана), строки
проверяются на слова наград. Строки заданий («найдите…», «осталось…», «2/5») отбрасываются.
Отметку ставит главное окно: ближайшая невзятая точка в радиусе, одна награда — одна отметка, Ctrl+Z отменяет.
"""
from __future__ import annotations

import re

# слова наград (из строк оригинальной программы + названия наград с silverpalace.life)
REWARD_RE = re.compile(
    r"(?i)кристалл\w*\s+реактор|унци[яйи]\w*|закладк\w*|наук\w*\s+обо\s+вс[её]м|"
    r"reactor\s*crystal|[o0]unces?|bookmark|science\s+of\s+all\s+things|"
    r"(?:посылк\w*|package|parcel)\s*[xх×]?\s*[1ilі|]\b|"
    r"(?<![\dA-Za-z])[xх×]\s?\d{1,6}\b|(?<=[a-zа-я])[xх×]\d{1,6}\b")
# строки заданий и подсказок, а не наград
NOT_REWARD_RE = re.compile(
    r"(?i)\b(не|сдать|передать|нужно|требуется|осталось|принесите|найдите|отнесите|not|submit|find|required|deliver)\b"
    r"|\d+\s*/\s*\d+")


def reward_lines(lines: list[str]) -> list[str]:
    out = []
    for ln in lines:
        t = ln.strip().replace("ё", "е")
        if len(t) < 2 or NOT_REWARD_RE.search(t):
            continue
        if REWARD_RE.search(t):
            out.append(ln.strip())
    return out


PACKAGE_RE = re.compile(r"(?i)посылк|package|parcel")


def reward_groups(lines: list[str]) -> set[str] | None:
    """Какой тип точки мог дать эту награду. Пока уверенно различается только посылка; остальное — None (любой)."""
    if any(PACKAGE_RE.search(l) for l in lines):
        return {"mail"}
    return None


# ------------------------------------------------------------------ быстрый детектор появления уведомлений
import numpy as np


class ChangeGate:
    """Дешёвая проверка «появилось ли новое уведомление» без OCR.

    Кадр области уменьшается в 4 раза и переводится в яркость. Новые строки уведомлений — это яркий текст
    на месте, где его не было: считаем такие пиксели и возвращаем рамку изменившегося места в координатах
    исходного кадра. OCR запускается только по этой рамке — это в разы быстрее, чем читать всю область.
    """

    def __init__(self, scale: int = 4, min_pixels: int = 18, bright: int = 150, motion_frac: float = 0.06):
        self.scale = scale
        self.motion_frac = motion_frac
        self.min_pixels = min_pixels
        self.bright = bright
        self._prev: list[np.ndarray | None] = []

    def check(self, idx: int, rgb: np.ndarray, narrow_over: int = 700) -> tuple[int, int, int, int] | None:
        while len(self._prev) <= idx:
            self._prev.append(None)
        k = self.scale
        small = rgb[::k, ::k].astype(np.int16).mean(axis=2)
        prev = self._prev[idx]
        self._prev[idx] = small
        if prev is None or prev.shape != small.shape:
            return None
        changed = np.abs(small - prev) > 40
        new_bright = (small > self.bright) & (small - prev > 40)
        n = int(new_bright.sum())
        if n < self.min_pixels:
            return None
        ys, xs = np.nonzero(new_bright)
        # камера поворачивается / сцена движется: заметно меняется и то, что вне строк с новым текстом
        if (ys.max() - ys.min()) > 0.55 * len(changed):
            return None
        outside = np.ones(len(changed), bool)
        outside[max(0, ys.min() - 2):ys.max() + 3] = False
        if outside.any() and float(changed[outside].mean()) > self.motion_frac:
            return None
        pad = 6
        y0, y1 = max(0, (ys.min() - pad) * k), min(rgb.shape[0], (ys.max() + pad) * k)
        # у узкой области — вся ширина (строка читается целиком); у широкой — полоса вокруг нового текста,
        # иначе распознавание читает 1000+ пикселей впустую
        x0, x1 = 0, rgb.shape[1]
        if rgb.shape[1] > narrow_over:
            x0 = max(0, (xs.min() - 40) * k)
            x1 = min(rgb.shape[1], (xs.max() + 40) * k)
            if x1 - x0 < 360:
                mid = (x0 + x1) // 2
                x0, x1 = max(0, mid - 180), min(rgb.shape[1], mid + 180)
        return x0, y0, x1, y1

    def reset(self):
        self._prev = []
