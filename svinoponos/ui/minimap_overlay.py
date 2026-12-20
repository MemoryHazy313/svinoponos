"""Маршрут поверх игровой мини-карты: прозрачный круг ровно над ней, повёрнутый как камера.

Показывает полупрозрачную карту программы, невзятые точки маршрута, цель и линию к ней.
Если цель за краем круга — стрелка на ободе. Окно не принимает мышь и клавиатуру.
Позиция приходит 4–6 раз в секунду, между замерами картинка плавно доводится (30 кадров/с).
"""
from __future__ import annotations

import math
import time
from pathlib import Path

from PyQt6.QtCore import QPointF, QRectF, Qt, QTimer
from PyQt6.QtGui import QColor, QFont, QPainter, QPainterPath, QPen, QPixmap, QPolygonF
from PyQt6.QtWidgets import QWidget

from .. import glossary
from ..locator import EXPECTED_MAP_PER_PX
from ..markerstyle import MarkerStyle
from ..navigation import shortest_turn
from . import marker_icons, theme

MAP_W, MAP_H, TILE = 6144, 4096, 1024
MAX_SPEED = 900.0    # ед. карты в секунду; быстрее — значит, привязка «прыгнула»
LEAD_MAX = 0.30      # на сколько секунд вперёд догоняем движение
HALF = 0.5   # карта для наложения хранится в половинном разрешении — хватает и экономит память


class MinimapOverlay(QWidget):
    def __init__(self, tiles_dir: Path | None, map_opacity: float = 0.35):
        super().__init__(None, Qt.WindowType.FramelessWindowHint | Qt.WindowType.WindowStaysOnTopHint
                         | Qt.WindowType.Tool | Qt.WindowType.WindowTransparentForInput
                         | Qt.WindowType.WindowDoesNotAcceptFocus)
        self.setAttribute(Qt.WidgetAttribute.WA_TranslucentBackground)
        self.setAttribute(Qt.WidgetAttribute.WA_ShowWithoutActivating)
        self.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents)
        self.map_opacity = map_opacity
        self.tiles_dir = tiles_dir
        self._map: QPixmap | None = None
        self.markers = []
        self.target = None
        self.style = MarkerStyle()
        self.show_codes = True
        # текущее (сглаженное) и целевое положение
        self.x = self.y = 0.0
        self.heading = 0.0
        self._tx = self._ty = 0.0
        self._th = 0.0
        self._have_pose = False
        self._last_pose_at = 0.0
        self._fx = self._fy = 0.0
        self._vx = self._vy = 0.0
        self._fix_at = 0.0
        self._dirty = False
        self._shown = (0.0, 0.0, 0.0)
        self.k = EXPECTED_MAP_PER_PX   # ед. карты на экранный пиксель (с учётом масштаба окна игры)
        self.radius = 74.0
        self._timer = QTimer(self)
        self._timer.timeout.connect(self._tick)
        self._timer.start(33)   # ~30 кадров/с и только если что-то сдвинулось: чаще — лишняя нагрузка на композитор

    # ---------------------------------------------------------- карта
    def _load_map(self):
        if self._map is not None or not self.tiles_dir or not self.tiles_dir.exists():
            return
        full = QPixmap(int(MAP_W * HALF), int(MAP_H * HALF))
        full.fill(QColor(0, 0, 0, 0))
        p = QPainter(full)
        p.setRenderHint(QPainter.RenderHint.SmoothPixmapTransform)
        n = 0
        for col in range(MAP_W // TILE):
            for row in range(MAP_H // TILE):
                for ext in ("webp", "png", "jpg"):
                    f = self.tiles_dir / f"{col}_{row}.{ext}"
                    if f.is_file():
                        pm = QPixmap(str(f))
                        if not pm.isNull():
                            p.drawPixmap(QRectF(col * TILE * HALF, row * TILE * HALF, TILE * HALF, TILE * HALF),
                                         pm, QRectF(pm.rect()))
                            n += 1
                        break
        p.end()
        self._map = full if n else None

    # ---------------------------------------------------------- размещение и данные
    def place(self, win_x: int, win_y: int, win_w: int, win_h: int, cx: float, cy: float, r: float):
        s = min(win_w / 1920, win_h / 1080)
        self.radius = r * s
        self.k = EXPECTED_MAP_PER_PX / s
        size = int(2 * self.radius) + 4
        self.setGeometry(int(win_x + cx * s - size / 2), int(win_y + cy * s - size / 2), size, size)
        # маска окна по кругу — вне круга клики и так проходят, но так не мешает и рамка
        path = QPainterPath()
        path.addEllipse(QRectF(0, 0, size, size))
        from PyQt6.QtGui import QRegion
        self.setMask(QRegion(0, 0, size, size, QRegion.RegionType.Ellipse))

    def set_pose(self, x: float, y: float, heading: float | None):
        """Новая привязка по улицам. По двум последним замерам считаем скорость и чуть «догоняем» игрока вперёд:
        между замерами проходит 0,1–0.3 с, и без этого картинка всегда отстаёт."""
        now = time.monotonic()
        if heading is None:
            heading = self._th if self._have_pose else None
            if heading is None:
                return
        if not self._have_pose:
            self.x, self.y, self.heading = x, y, heading
        dt = now - self._fix_at
        if self._have_pose and 0.02 < dt < 0.6:
            vx, vy = (x - self._fx) / dt, (y - self._fy) / dt
            sp = math.hypot(vx, vy)
            if sp > MAX_SPEED:                       # скачок привязки — не скорость
                vx = vy = 0.0
            self._vx, self._vy = 0.5 * self._vx + 0.5 * vx, 0.5 * self._vy + 0.5 * vy
        else:
            self._vx = self._vy = 0.0
        self._fx, self._fy, self._fix_at = x, y, now
        self._th = heading
        self._have_pose = True
        self._last_pose_at = now
        self._dirty = True

    def set_heading(self, heading: float):
        """Курс по кольцу компаса — приходит каждый кадр, поворот без задержки."""
        self._th = heading
        self._have_pose = self._have_pose or False
        self._dirty = True

    def set_style(self, style: MarkerStyle):
        self.style = style
        self._dirty = True

    def set_route(self, markers, target, show_codes: bool):
        self.markers = markers
        self.target = target
        self.show_codes = show_codes

    def _tick(self):
        if not self.isVisible() or not self._have_pose:
            return
        now = time.monotonic()
        lead = min(now - self._fix_at, LEAD_MAX)
        if now - self._fix_at > 0.6:
            lead = 0.0
        tx, ty = self._fx + self._vx * lead, self._fy + self._vy * lead
        a = 0.55
        self.x += (tx - self.x) * a
        self.y += (ty - self.y) * a
        self.heading = (self.heading + shortest_turn(self.heading, self._th) * 0.7) % 360
        cur = (round(self.x, 1), round(self.y, 1), round(self.heading, 1))
        if cur != self._shown or self._dirty:       # стоим на месте — окно не перерисовываем
            self._shown, self._dirty = cur, False
            self.update()

    # ---------------------------------------------------------- рисование
    def paintEvent(self, _):
        if not self._have_pose:
            return
        stale = time.monotonic() - self._last_pose_at > 2.0
        p = QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing)
        p.setRenderHint(QPainter.RenderHint.SmoothPixmapTransform)
        c = QPointF(self.width() / 2, self.height() / 2)
        R = self.radius
        clip = QPainterPath()
        clip.addEllipse(c, R, R)
        p.setClipPath(clip)
        p.save()
        p.translate(c)
        p.rotate(-self.heading)
        p.scale(1 / self.k, 1 / self.k)
        p.translate(-self.x, -self.y)
        if self.map_opacity > 0:
            self._load_map()
            if self._map is not None:
                p.setOpacity(self.map_opacity * (0.4 if stale else 1.0))
                p.drawPixmap(QRectF(0, 0, MAP_W, MAP_H), self._map, QRectF(self._map.rect()))
                p.setOpacity(1.0)
        p.restore()

        # точки — в экранных координатах, чтобы размер не зависел от масштаба
        def to_screen(mx, my) -> QPointF:
            dx, dy = (mx - self.x) / self.k, (my - self.y) / self.k
            a = math.radians(-self.heading)
            return QPointF(c.x() + dx * math.cos(a) - dy * math.sin(a), c.y() + dx * math.sin(a) + dy * math.cos(a))

        reach = R * self.k * 1.05
        f = QFont("Segoe UI")
        f.setPixelSize(10)
        f.setBold(True)
        p.setFont(f)
        for m in self.markers:
            if abs(m.x - self.x) > reach or abs(m.y - self.y) > reach:
                continue
            q = to_screen(m.x, m.y)
            colname = self.style.color(glossary.group_of(m.type_id))
            off = 6.0
            if self.style.mode == "icons":
                side = int(max(12, 15 * self.style.size))
                pm = marker_icons.icon_pixmap(m.type_id, colname, None, side)
                p.drawPixmap(QRectF(q.x() - side / 2, q.y() - side / 2, side, side), pm, QRectF(pm.rect()))
                off = side / 2 + 2
            else:
                p.setPen(QPen(QColor(0, 0, 0, 220), 1.5))
                p.setBrush(QColor(colname))
                rr = 4.2 * self.style.size
                p.drawEllipse(q, rr, rr)
                off = rr + 2
            if self.show_codes and m.code:
                p.setPen(QColor(theme.ACCENT))
                p.drawText(q + QPointF(off, -off + 1), m.code)

        t = self.target
        if t is not None:
            q = to_screen(t.x, t.y)
            d = math.hypot(q.x() - c.x(), q.y() - c.y())
            pen = QPen(QColor(theme.ACCENT), 2.2, Qt.PenStyle.DashLine)
            p.setPen(pen)
            if d <= R - 8:
                p.drawLine(c, q)
                p.setBrush(Qt.BrushStyle.NoBrush)
                p.setPen(QPen(QColor(theme.ACCENT), 2.6))
                p.drawEllipse(q, 9, 9)
            else:
                # цель за краем — стрелка на ободе
                ux, uy = (q.x() - c.x()) / d, (q.y() - c.y()) / d
                edge = QPointF(c.x() + ux * (R - 10), c.y() + uy * (R - 10))
                p.drawLine(c, edge)
                ang = math.degrees(math.atan2(ux, -uy))
                p.save()
                p.translate(edge)
                p.rotate(ang)
                p.setPen(QPen(QColor(0, 0, 0, 220), 1.5))
                p.setBrush(QColor(theme.ACCENT))
                p.drawPolygon(QPolygonF([QPointF(0, -9), QPointF(7, 5), QPointF(-7, 5)]))
                p.restore()
        p.setClipping(False)
        p.setPen(QPen(QColor(212, 178, 106, 140 if not stale else 60), 2))
        p.setBrush(Qt.BrushStyle.NoBrush)
        p.drawEllipse(c, R - 1, R - 1)
