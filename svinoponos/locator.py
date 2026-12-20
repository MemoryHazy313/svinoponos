"""Позиция и поворот камеры по мини-карте.

Как это работает:
  1. Из области мини-карты вырезается круг (центр и радиус задаются в config.json, эталон 1920×1080).
     Кольцо с буквами сторон света и стрелка игрока в центре маскируются.
  2. На круге ищутся SIFT-точки и сопоставляются с точками эталонной карты (6144×4096,
     тайлы с silverpalace.gg, координаты совпадают с markers_cleaned.csv).
  3. RANSAC подбирает подобие (сдвиг + поворот + масштаб). Центр круга → позиция игрока,
     угол → куда смотрит камера. Масштаб мини-карты в игре постоянный (≈1,369 ед. карты на пиксель
     при 1080p), поэтому совпадения с другим масштабом отбрасываются.
  4. После первой привязки поиск идёт только вокруг последней позиции — быстрее и надёжнее.

Проверено на 5 скриншотах 1920×1080 (разные районы и повороты камеры): ошибка — единицы пикселей карты.
"""
from __future__ import annotations

import logging
import math
import time
from dataclasses import dataclass
from pathlib import Path

import numpy as np

from .navigation import PlayerPose

log = logging.getLogger("svinoponos.locator")

MAP_W, MAP_H, TILE = 6144, 4096, 1024
REF_SCALE = 0.5          # эталон обрабатывается в половинном разрешении
MINIMAP_UPSCALE = 2.0    # мини-карта увеличивается вдвое: больше устойчивых точек
EXPECTED_MAP_PER_PX = 1.369   # ед. карты на пиксель мини-карты при высоте окна 1080
SCALE_TOLERANCE = 0.08
LOCAL_RADIUS = 450       # радиус локального поиска вокруг прошлой позиции, ед. карты
MIN_INLIERS = 8


@dataclass
class LocateResult:
    pose: PlayerPose | None
    status: str
    score: float = 0.0
    inliers: int = 0
    scale: float = 0.0
    ms: float = 0.0


@dataclass
class MinimapGeometry:
    """Круг мини-карты внутри захваченной области, в пикселях эталона 1920×1080."""
    cx: float = 190.0
    cy: float = 142.0
    radius: float = 74.0       # рабочий радиус (без кольца с буквами)
    center_mask: float = 16.0  # стрелка игрока


def load_reference_map(tiles_dir: Path):
    """Собирает эталон из тайлов {col}_{row}.(webp|png|jpg). Возвращает BGR-массив или None."""
    import cv2
    full = np.zeros((MAP_H, MAP_W, 3), np.uint8)
    found = 0
    for col in range(MAP_W // TILE):
        for row in range(MAP_H // TILE):
            for ext in ("webp", "png", "jpg"):
                p = tiles_dir / f"{col}_{row}.{ext}"
                if p.is_file():
                    img = cv2.imdecode(np.fromfile(str(p), np.uint8), cv2.IMREAD_COLOR)
                    if img is not None:
                        if img.shape[:2] != (TILE, TILE):
                            img = cv2.resize(img, (TILE, TILE), interpolation=cv2.INTER_AREA)
                        full[row * TILE:(row + 1) * TILE, col * TILE:(col + 1) * TILE] = img
                        found += 1
                    break
    return full if found else None


class MinimapLocator:
    def __init__(self, tiles_dir: Path | None = None, geometry: MinimapGeometry | None = None,
                 cache_dir: Path | None = None):
        self.tiles_dir = tiles_dir
        self.geometry = geometry or MinimapGeometry()
        self.cache_dir = cache_dir
        self.ready = False
        self.error: str | None = None
        self._kp: np.ndarray | None = None     # (N, 2) координаты точек эталона в ед. карты
        self._desc: np.ndarray | None = None
        self._sift = None
        self._flann = None
        self._last: PlayerPose | None = None
        self._misses = 0

    # ---------------------------------------------------------- подготовка
    def prepare(self, reference_bgr: np.ndarray | None = None) -> bool:
        """Готовит точки эталона (несколько секунд, результат кешируется на диск)."""
        try:
            import cv2
        except ImportError:
            self.error = "Нет OpenCV: python -m pip install opencv-python-headless"
            log.error(self.error)
            return False
        self._sift = cv2.SIFT_create()
        self._flann = cv2.FlannBasedMatcher(dict(algorithm=1, trees=5), dict(checks=64))

        cache = self.cache_dir / "reference_features.npz" if self.cache_dir else None
        stamp = self._tiles_stamp()
        if reference_bgr is None and cache and cache.exists():
            try:
                z = np.load(cache)
                if str(z["stamp"]) == stamp:
                    self._kp, self._desc = z["kp"], z["desc"]
                    self.ready = True
                    return True
            except Exception as exc:  # noqa: BLE001
                log.warning("Кеш эталона не читается (%s), пересчитываю", exc)

        if reference_bgr is None:
            if not self.tiles_dir:
                self.error = "Не задана папка с тайлами карты"
                return False
            reference_bgr = load_reference_map(self.tiles_dir)
            if reference_bgr is None:
                self.error = (f"Нет тайлов эталонной карты в {self.tiles_dir}. "
                              "Запустите: python site_import.py --tiles")
                log.error(self.error)
                return False
        t = time.perf_counter()
        small = cv2.resize(reference_bgr, None, fx=REF_SCALE, fy=REF_SCALE, interpolation=cv2.INTER_AREA)
        kps, desc = self._sift.detectAndCompute(cv2.cvtColor(small, cv2.COLOR_BGR2GRAY), None)
        self._kp = np.float32([k.pt for k in kps]) / REF_SCALE
        self._desc = desc
        log.info("Эталон: %d точек за %.1f с", len(kps), time.perf_counter() - t)
        if cache:
            try:
                np.savez_compressed(cache, kp=self._kp, desc=self._desc, stamp=stamp)
            except OSError as exc:
                log.warning("Не удалось сохранить кеш эталона: %s", exc)
        self.ready = True
        return True

    def _tiles_stamp(self) -> str:
        if not self.tiles_dir or not self.tiles_dir.exists():
            return "none"
        files = sorted(self.tiles_dir.glob("*_*.*"))
        return f"{len(files)}:{sum(f.stat().st_size for f in files)}"

    def reset(self) -> None:
        self._last = None
        self._misses = 0

    # ---------------------------------------------------------- основной вызов
    def locate(self, region_rgb: np.ndarray, hint: PlayerPose | None = None, ui_scale: float = 1.0) -> LocateResult:
        """region_rgb — захват области мини-карты; ui_scale = min(W/1920, H/1080) окна игры."""
        import cv2
        if not self.ready:
            return LocateResult(None, self.error or "Эталонная карта не готова")
        t = time.perf_counter()
        g = self.geometry
        cx, cy, r = g.cx * ui_scale, g.cy * ui_scale, g.radius * ui_scale
        x0, y0 = int(round(cx - r)), int(round(cy - r))
        size = int(round(2 * r))
        bgr = np.ascontiguousarray(region_rgb[:, :, ::-1])
        crop = bgr[max(0, y0):y0 + size, max(0, x0):x0 + size]
        if crop.shape[0] < size * 0.9 or crop.shape[1] < size * 0.9:
            return LocateResult(None, "Область мини-карты меньше ожидаемой — проверьте калибровку")
        # приводим к масштабу 1080p и увеличиваем
        k = MINIMAP_UPSCALE / ui_scale
        crop = cv2.resize(crop, None, fx=k, fy=k, interpolation=cv2.INTER_CUBIC)
        h, w = crop.shape[:2]
        mask = np.zeros((h, w), np.uint8)
        cc = (w // 2, h // 2)
        cv2.circle(mask, cc, int(g.radius * MINIMAP_UPSCALE) - 2, 255, -1)
        cv2.circle(mask, cc, int(g.center_mask * MINIMAP_UPSCALE), 0, -1)
        kp1, d1 = self._sift.detectAndCompute(cv2.cvtColor(crop, cv2.COLOR_BGR2GRAY), mask)
        if d1 is None or len(kp1) < MIN_INLIERS:
            return self._miss("Мало деталей на мини-карте", t)

        prev = hint or self._last
        idx = None
        if prev is not None and self._misses < 4:
            d = np.abs(self._kp - (prev.x, prev.y)).max(axis=1)
            idx = np.nonzero(d <= LOCAL_RADIUS)[0]
            if len(idx) < 50:
                idx = None
        res = self._match(kp1, d1, idx, cc)
        if res is None and idx is not None:
            res = self._match(kp1, d1, None, cc)   # локально не нашли — ищем по всей карте
        if res is None:
            return self._miss("Ищу совпадение улиц…", t)
        x, y, heading, scale, inl, n = res
        pose = PlayerPose(x=x, y=y, heading=heading, layer="surface", source="minimap",
                          confidence=min(1.0, inl / 30))
        self._last = pose
        self._misses = 0
        ms = (time.perf_counter() - t) * 1000
        return LocateResult(pose, f"По мини-карте · совпадений {inl}", inl / max(n, 1), inl, scale, ms)

    def _match(self, kp1, d1, idx, cc):
        import cv2
        desc2 = self._desc if idx is None else self._desc[idx]
        pts2 = self._kp if idx is None else self._kp[idx]
        if idx is None:
            matches = self._flann.knnMatch(d1, desc2, k=2)
        else:
            matches = cv2.BFMatcher(cv2.NORM_L2).knnMatch(d1, desc2, k=2)
        good = [m[0] for m in matches if len(m) == 2 and m[0].distance < 0.8 * m[1].distance]
        if len(good) < MIN_INLIERS:
            return None
        src = np.float32([kp1[m.queryIdx].pt for m in good]) / MINIMAP_UPSCALE   # пиксели мини-карты 1080p
        dst = pts2[[m.trainIdx for m in good]]
        M, inl = cv2.estimateAffinePartial2D(src, dst, method=cv2.RANSAC, ransacReprojThreshold=6.0,
                                             maxIters=4000, confidence=0.995)
        if M is None or inl is None:
            return None
        n_inl = int(inl.sum())
        scale = math.hypot(M[0, 0], M[1, 0])
        if n_inl < MIN_INLIERS or abs(scale / EXPECTED_MAP_PER_PX - 1) > SCALE_TOLERANCE:
            return None
        c = np.array([cc[0] / MINIMAP_UPSCALE, cc[1] / MINIMAP_UPSCALE, 1.0])
        x, y = (M @ c).tolist()
        if not (0 <= x <= MAP_W and 0 <= y <= MAP_H):
            return None
        fwd = M[:, :2] @ np.array([0.0, -1.0])          # «вверх» на мини-карте = вперёд для камеры
        heading = math.degrees(math.atan2(fwd[0], -fwd[1])) % 360.0
        return x, y, heading, scale, n_inl, len(good)

    # ---------------------------------------------------------- экран большой карты (M)
    # области интерфейса на экране карты (эталон 1920×1080), в которых нет подложки
    FULLMAP_MASK = ((0, 0, 460, 140), (1500, 0, 1920, 120), (0, 780, 560, 1080), (1520, 900, 1920, 1080),
                    (600, 860, 1320, 920))

    def locate_fullmap(self, frame_rgb: np.ndarray, ui_scale: float = 1.0):
        """Открыт экран карты: игра центрирует его на игроке, поэтому центр экрана → позиция.
        Возвращает (x, y, совпадений) или None. Карта всегда «север вверх», это заодно отсекает ложные совпадения."""
        import cv2
        if not self.ready:
            return None
        k = 0.5 / ui_scale
        g = cv2.cvtColor(np.ascontiguousarray(frame_rgb), cv2.COLOR_RGB2GRAY)
        g = cv2.resize(g, None, fx=k, fy=k, interpolation=cv2.INTER_AREA)
        h, w = g.shape
        mask = np.full((h, w), 255, np.uint8)
        for x0, y0, x1, y1 in self.FULLMAP_MASK:
            mask[int(y0 * 0.5):int(y1 * 0.5), int(x0 * 0.5):int(x1 * 0.5)] = 0
        # свои объекты OpenCV: метод вызывается из отдельного потока
        sift = cv2.SIFT_create()
        flann = cv2.FlannBasedMatcher(dict(algorithm=1, trees=5), dict(checks=64))
        kp1, d1 = sift.detectAndCompute(g, mask)
        if d1 is None or len(kp1) < 40:
            return None
        matches = flann.knnMatch(d1, self._desc, k=2)
        good = [m[0] for m in matches if len(m) == 2 and m[0].distance < 0.75 * m[1].distance]
        if len(good) < 20:
            return None
        src = np.float32([kp1[m.queryIdx].pt for m in good])
        dst = self._kp[[m.trainIdx for m in good]]
        M, inl = cv2.estimateAffinePartial2D(src, dst, method=cv2.RANSAC, ransacReprojThreshold=8.0,
                                             maxIters=4000, confidence=0.995)
        if M is None or inl is None or int(inl.sum()) < 20:
            return None
        rot = math.degrees(math.atan2(M[1, 0], M[0, 0]))
        scale = math.hypot(M[0, 0], M[1, 0]) * k        # ед. карты на пиксель экрана 1080p
        if abs(rot) > 3 or not (0.08 <= scale <= 8):
            return None
        x, y = (M @ np.array([w / 2, h / 2, 1.0])).tolist()
        if not (0 <= x <= MAP_W and 0 <= y <= MAP_H):
            return None
        return x, y, int(inl.sum())

    def _miss(self, status: str, t: float) -> LocateResult:
        self._misses += 1
        return LocateResult(None, status, ms=(time.perf_counter() - t) * 1000)
