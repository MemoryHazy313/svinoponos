"""Курс камеры по кольцу мини-карты — работает и там, где карта улиц не видна (помещения, подземелья).

На кольце вокруг мини-карты стоят четыре значка N/E/S/W строго через 90°, кольцо поворачивается
вместе с камерой. Значки находятся надёжно (точность ~0,5°), а вот какая из четырёх букв — N,
по мелким буквам определяется хуже. Поэтому курс ведётся по непрерывности: из четырёх вариантов
берётся ближайший к последнему известному курсу (его даёт привязка по улицам до входа в здание),
а распознавание букв подстраховывает, когда прошлого курса нет или он явно сбился.

Отсюда же видно, есть ли мини-карта на экране вообще: если значков нет, открыт экран карты или меню.
"""
from __future__ import annotations

import logging
import time
from dataclasses import dataclass
from pathlib import Path

import numpy as np

log = logging.getLogger("svinoponos.compass")

BADGE_R = 79.0          # радиус центров значков, пиксели эталона 1080p
R0, R1, RSTEP = 70.0, 88.0, 0.5
ASTEP = 0.5             # шаг развёртки по углу, градусы
BADGE_HALF_DEG = 12     # полуширина окна значка в развёртке
GLYPH_HALF, GLYPH_OUT = 5.0, 24
RING_VISIBLE = 0.30     # средняя корреляция значков, выше которой мини-карта считается видимой
LETTER_MARGIN = 0.15    # отрыв лучшей раскладки букв, при котором ей можно верить без прошлого курса
TRACK_MAX_AGE = 4.0     # сколько секунд доверяем прошлому курсу для выбора из четырёх вариантов


@dataclass
class CompassReading:
    visible: bool
    score: float                  # насколько уверенно найдены значки
    heading: float | None = None  # итоговый курс камеры, градусы (0 — север вверх, по часовой)
    via: str = ""                 # track | letters


def _polar(gray: np.ndarray, cx: float, cy: float, s: float) -> np.ndarray:
    import cv2
    angs = np.deg2rad(np.arange(0, 360, ASTEP))
    rs = np.arange(R0, R1, RSTEP) * s
    xs = cx + np.outer(rs, np.sin(angs))
    ys = cy - np.outer(rs, np.cos(angs))
    return cv2.remap(gray, xs.astype(np.float32), ys.astype(np.float32), cv2.INTER_LINEAR).astype(np.float32)


def _glyph(gray: np.ndarray, cx: float, cy: float, s: float, ang: float) -> np.ndarray:
    import cv2
    a = np.deg2rad(ang)
    x, y = cx + BADGE_R * s * np.sin(a), cy - BADGE_R * s * np.cos(a)
    hs = GLYPH_HALF * s
    src = np.float32([[x - hs, y - hs], [x + hs, y - hs], [x - hs, y + hs]])
    dst = np.float32([[0, 0], [GLYPH_OUT, 0], [0, GLYPH_OUT]])
    p = cv2.warpAffine(gray.astype(np.float32), cv2.getAffineTransform(src, dst), (GLYPH_OUT, GLYPH_OUT),
                       flags=cv2.INTER_CUBIC, borderMode=cv2.BORDER_REPLICATE)
    p = p - cv2.GaussianBlur(p, (0, 0), 4)
    return (p - p.mean()) / (p.std() + 1e-6)


def default_data_file() -> Path | None:
    from .paths import bundled_dir
    for folder in (bundled_dir(), Path(__file__).resolve().parent.parent / "data"):
        if folder is not None and (folder / "compass.npz").is_file():
            return folder / "compass.npz"
    return None


class RingCompass:
    def __init__(self, data_file: Path | None = None):
        self.badge: np.ndarray | None = None     # (rows, cols) шаблон значка в развёртке
        self.letters: np.ndarray | None = None   # (K, 4, 24, 24) образцы букв N, E, S, W
        self._last_heading: float | None = None
        self._last_at = 0.0
        self._disagree = 0
        self._n = 0
        if data_file and data_file.is_file():
            try:
                z = np.load(data_file)
                self.badge, self.letters = z["badge"], z["letters"]
            except Exception as exc:  # noqa: BLE001
                log.warning("Шаблоны компаса не читаются: %s", exc)

    @property
    def ready(self) -> bool:
        return self.badge is not None

    def note_heading(self, heading: float | None) -> None:
        """Курс из привязки по улицам — опора для выбора из четырёх вариантов."""
        if heading is not None:
            self._last_heading, self._last_at, self._disagree = heading % 360, time.monotonic(), 0

    def reset(self) -> None:
        self._last_heading, self._disagree = None, 0

    # ------------------------------------------------------------ измерение
    def phase(self, gray: np.ndarray, cx: float, cy: float, s: float) -> tuple[float, float]:
        """Угол одного из значков в [0, 90) и средняя корреляция четырёх значков (несколько мс)."""
        import cv2
        strip = _polar(gray, cx, cy, s)
        n = strip.shape[1]
        t = self.badge
        w = t.shape[1]
        ext = np.concatenate([strip, strip[:, :w]], axis=1)
        resp = cv2.matchTemplate(ext, t, cv2.TM_CCOEFF_NORMED)[0][:n]       # отклик на каждом из 720 углов
        q = n // 4
        fold = resp[:q] + resp[q:2 * q] + resp[2 * q:3 * q] + resp[3 * q:4 * q]
        i = int(np.argmax(fold))
        ang = ((i + w / 2) * ASTEP) % 90.0
        return ang, float(fold[i] / 4)

    def letters_heading(self, gray, cx, cy, s, ang: float) -> tuple[float | None, float]:
        if self.letters is None:
            return None, 0.0
        import cv2
        g = [_glyph(gray, cx, cy, s, ang + 90 * k) for k in range(4)]
        # sim[k][i] — лучшее совпадение буквы на значке k с образцом буквы i (со сдвигом ±3 пикселя)
        sim = np.zeros((4, 4), np.float32)
        for i in range(4):
            tm = self.letters[:, i, 4:-4, 4:-4]
            for k in range(4):
                sim[k, i] = max(float(cv2.matchTemplate(g[k], t, cv2.TM_CCORR_NORMED).max()) for t in tm)
        sc = [float(sum(sim[(rot + i) % 4, i] for i in range(4)) / 4) for rot in range(4)]
        order = np.argsort(sc)
        best = int(order[-1])
        return (-(ang + 90 * best)) % 360, float(sc[order[-1]] - sc[order[-2]])

    def read(self, gray: np.ndarray, cx: float, cy: float, s: float) -> CompassReading:
        """gray — захват области мини-карты (оттенки серого), cx, cy — центр круга в её пикселях, s — масштаб окна."""
        if not self.ready:
            return CompassReading(False, 0.0)
        ang, score = self.phase(gray, cx, cy, s)
        if score < RING_VISIBLE:
            return CompassReading(False, score)
        cands = [(-(ang + 90 * k)) % 360 for k in range(4)]
        now = time.monotonic()
        track = None
        if self._last_heading is not None and now - self._last_at <= TRACK_MAX_AGE:
            track = min(cands, key=lambda h: abs((h - self._last_heading + 180) % 360 - 180))
        heading, via = track, "track"
        self._n += 1
        if track is None or self._n % 6 == 0 or self._disagree:
            lh, margin = self.letters_heading(gray, cx, cy, s, ang)
            if track is None:
                if lh is not None and margin >= LETTER_MARGIN:
                    heading, via = lh, "letters"
            elif lh is not None and margin >= 2 * LETTER_MARGIN and abs((lh - track + 180) % 360 - 180) > 45:
                self._disagree += 1        # буквы уверенно спорят с непрерывностью несколько кадров подряд
                if self._disagree >= 3:
                    heading, via, self._disagree = lh, "letters", 0
            else:
                self._disagree = 0
        if heading is not None:
            self._last_heading, self._last_at = heading, now
        return CompassReading(True, score, heading, via)
