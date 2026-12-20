"""Компактная стрелка поверх игры: «таблетка» с шевроном, расстоянием, названием и пометкой.

Окно прозрачно для мыши (WindowTransparentForInput) и не забирает фокус.
"""
from __future__ import annotations

from PyQt6.QtCore import QPointF, QRectF, Qt, QTimer
from PyQt6.QtGui import QColor, QFont, QFontMetrics, QGuiApplication, QPainter, QPainterPath, QPen, QPolygonF
from PyQt6.QtWidgets import QWidget

from ..navigation import shortest_turn
from . import theme


class ArrowOverlay(QWidget):
    W, H = 320, 64

    def __init__(self, smoothing: float = 0.25, opacity: float = 0.92):
        super().__init__(None, Qt.WindowType.FramelessWindowHint | Qt.WindowType.WindowStaysOnTopHint
                         | Qt.WindowType.Tool | Qt.WindowType.WindowTransparentForInput
                         | Qt.WindowType.WindowDoesNotAcceptFocus)
        self.setAttribute(Qt.WidgetAttribute.WA_TranslucentBackground)
        self.setAttribute(Qt.WidgetAttribute.WA_ShowWithoutActivating)
        self.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents)
        self.setWindowOpacity(opacity)
        self.resize(self.W, self.H)
        self.smoothing = smoothing
        self.angle = 0.0
        self.target_angle = 0.0
        self.has_heading = False
        self.title = ""
        self.subtitle = ""
        self.distance = ""
        self.code = ""
        self.badge = ""
        self.paused_text = ""
        self.stale = False
        self.active = False
        self._timer = QTimer(self)
        self._timer.timeout.connect(self._tick)
        self._timer.start(16)

    def place(self, anchor: str = "top", offset_y: int = 120, game_rect: QRectF | None = None):
        if game_rect is None:
            game_rect = QRectF(QGuiApplication.primaryScreen().geometry())
        x = game_rect.x() + (game_rect.width() - self.W) / 2
        y = game_rect.y() + offset_y if anchor == "top" else game_rect.bottom() - offset_y - self.H
        self.move(int(x), int(y))

    def set_target(self, angle: float | None, title: str, subtitle: str, distance: str, code: str = "",
                   has_heading: bool = True, badge: str = "", stale: bool = False):
        self.active = angle is not None
        if angle is not None:
            self.target_angle = angle
        self.has_heading = has_heading
        self.title, self.subtitle, self.distance, self.code = title, subtitle, distance, code
        self.badge, self.stale = badge, stale
        self.paused_text = ""
        self.update()

    def set_paused(self, text: str):
        self.paused_text = text
        self.update()

    def _tick(self):
        d = shortest_turn(self.angle, self.target_angle)
        if abs(d) > 0.05:
            self.angle = (self.angle + d * self.smoothing) % 360
            self.update()

    def paintEvent(self, _):
        p = QPainter(self)
        p.setRenderHint(QPainter.RenderHint.Antialiasing)
        r = QRectF(1, 1, self.W - 2, self.H - 2)
        bg = QPainterPath()
        bg.addRoundedRect(r, self.H / 2, self.H / 2)
        p.fillPath(bg, QColor(14, 16, 20, 205))
        p.setPen(QPen(QColor(255, 143, 171, 70), 1))
        p.drawPath(bg)

        if self.paused_text or not self.active:
            p.setPen(QColor(theme.MUTED))
            f = QFont("Segoe UI")
            f.setPixelSize(13)
            p.setFont(f)
            p.drawText(r, Qt.AlignmentFlag.AlignCenter, self.paused_text or "Нет цели")
            return

        # круг со стрелкой
        cx, cy, rr = self.H / 2, self.H / 2, self.H / 2 - 8
        col = QColor(theme.ACCENT if self.has_heading and not self.stale else theme.MUTED)
        p.setPen(Qt.PenStyle.NoPen)
        p.setBrush(QColor(col.red(), col.green(), col.blue(), 38))
        p.drawEllipse(QPointF(cx, cy), rr, rr)
        p.save()
        p.translate(cx, cy)
        p.rotate(self.angle)
        chevron = QPolygonF([QPointF(0, -rr + 4), QPointF(rr * 0.62, rr * 0.5), QPointF(0, rr * 0.18),
                             QPointF(-rr * 0.62, rr * 0.5)])
        p.setBrush(col)
        p.setPen(QPen(QColor(0, 0, 0, 160), 1.2))
        p.drawPolygon(chevron)
        p.restore()

        # текст: расстояние крупно, название и пометка мелко
        x0 = self.H + 2
        right = self.W - 16
        f = QFont("Segoe UI")
        f.setPixelSize(22)
        f.setWeight(QFont.Weight.Bold)
        p.setFont(f)
        p.setPen(QColor(theme.TEXT))
        dist = ("≈ " if self.stale else "") + self.distance
        dist_w = QFontMetrics(f).horizontalAdvance(dist)
        p.drawText(QRectF(x0, 7, dist_w + 4, 28), Qt.AlignmentFlag.AlignLeft | Qt.AlignmentFlag.AlignVCenter, dist)

        # чип с кодом сейфа справа от расстояния
        if self.code:
            fc = QFont("Consolas")
            fc.setPixelSize(14)
            fc.setWeight(QFont.Weight.Bold)
            cw = QFontMetrics(fc).horizontalAdvance(self.code) + 14
            chip = QRectF(right - cw, 11, cw, 20)
            p.setPen(Qt.PenStyle.NoPen)
            p.setBrush(QColor(232, 194, 106, 45))
            p.drawRoundedRect(chip, 7, 7)
            p.setPen(QColor(theme.ACCENT))
            p.setFont(fc)
            p.drawText(chip, Qt.AlignmentFlag.AlignCenter, self.code)

        f2 = QFont("Segoe UI")
        f2.setPixelSize(12)
        f2.setWeight(QFont.Weight.DemiBold)
        p.setFont(f2)
        line = (f"{self.badge}  ·  " if self.badge else "") + self.title
        line = QFontMetrics(f2).elidedText(line, Qt.TextElideMode.ElideRight, int(right - x0))
        p.setPen(QColor(theme.ACCENT if not self.stale else theme.MUTED))
        p.drawText(QRectF(x0, 36, right - x0, 18), Qt.AlignmentFlag.AlignLeft | Qt.AlignmentFlag.AlignVCenter, line)
