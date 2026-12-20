"""Рисование точек на карте: круг или значок по виду задания. Значки нарисованы кодом (векторные),
поэтому ничего не скачивается и не копируется из игры."""
from __future__ import annotations

from PyQt6.QtCore import QPointF, QRectF, Qt
from PyQt6.QtGui import QColor, QPainter, QPainterPath, QPen, QPixmap, QPolygonF

from ..markerstyle import glyph_for

BASE_PX = 22          # размер значка при множителе 1.0, экранные пиксели


def ink_for(badge: QColor) -> QColor:
    """Тёмные штрихи на светлом фоне, светлые — на тёмном (цвет можно выбрать любой)."""
    lum = 0.299 * badge.redF() + 0.587 * badge.greenF() + 0.114 * badge.blueF()
    return QColor("#14171d") if lum > 0.52 else QColor("#f4f5f8")


def _poly(*pts) -> QPolygonF:
    return QPolygonF([QPointF(x, y) for x, y in pts])


def draw_glyph(p: QPainter, name: str, ink: QColor, knock: QColor) -> None:
    """Рисунок в квадрате -1…1 (начало координат в центре). knock — цвет «выреза» (цвет подложки)."""
    p.setPen(Qt.PenStyle.NoPen)
    p.setBrush(ink)
    if name == "chest":
        p.drawRoundedRect(QRectF(-0.9, -0.85, 1.8, 0.8), 0.4, 0.4)
        p.drawRect(QRectF(-0.9, -0.12, 1.8, 0.95))
        p.setBrush(knock)
        p.drawRoundedRect(QRectF(-0.17, -0.3, 0.34, 0.5), 0.1, 0.1)
    elif name == "safe":
        p.drawRoundedRect(QRectF(-0.85, -0.85, 1.7, 1.7), 0.25, 0.25)
        p.setBrush(knock)
        p.drawEllipse(QPointF(0, 0), 0.5, 0.5)
        p.setBrush(ink)
        p.drawEllipse(QPointF(0, 0), 0.17, 0.17)
        p.setPen(QPen(ink, 0.16, Qt.PenStyle.SolidLine, Qt.PenCapStyle.RoundCap))
        p.drawLine(QPointF(0, 0), QPointF(0.36, -0.2))
    elif name == "puzzle":
        path = QPainterPath()
        path.addRect(QRectF(-0.7, -0.45, 1.25, 1.25))
        path.addEllipse(QPointF(0.55, 0.18), 0.3, 0.3)
        path.addEllipse(QPointF(-0.1, -0.5), 0.3, 0.3)
        p.drawPath(path.simplified())
    elif name == "bulb":
        p.drawEllipse(QPointF(0, -0.2), 0.62, 0.62)
        p.drawRoundedRect(QRectF(-0.32, 0.35, 0.64, 0.5), 0.1, 0.1)
        p.setBrush(knock)
        p.drawRect(QRectF(-0.32, 0.55, 0.64, 0.08))
    elif name == "bolt":
        p.drawPolygon(_poly((0.2, -0.95), (-0.6, 0.15), (-0.05, 0.15), (-0.25, 0.95), (0.62, -0.25), (0.08, -0.25)))
    elif name == "swords":
        p.setPen(QPen(ink, 0.24, Qt.PenStyle.SolidLine, Qt.PenCapStyle.RoundCap))
        p.drawLine(QPointF(-0.7, -0.7), QPointF(0.7, 0.7))
        p.drawLine(QPointF(0.7, -0.7), QPointF(-0.7, 0.7))
        p.setPen(QPen(ink, 0.18, Qt.PenStyle.SolidLine, Qt.PenCapStyle.RoundCap))
        p.drawLine(QPointF(-0.85, -0.2), QPointF(-0.2, -0.85))
        p.drawLine(QPointF(0.85, -0.2), QPointF(0.2, -0.85))
    elif name == "parcel":
        p.drawRoundedRect(QRectF(-0.85, -0.65, 1.7, 1.4), 0.12, 0.12)
        p.setBrush(knock)
        p.drawRect(QRectF(-0.14, -0.65, 0.28, 1.4))
    elif name == "envelope":
        p.drawRoundedRect(QRectF(-0.9, -0.62, 1.8, 1.24), 0.14, 0.14)
        p.setBrush(Qt.BrushStyle.NoBrush)
        p.setPen(QPen(knock, 0.15, Qt.PenStyle.SolidLine, Qt.PenCapStyle.RoundCap, Qt.PenJoinStyle.RoundJoin))
        p.drawPolyline(_poly((-0.8, -0.5), (0, 0.1), (0.8, -0.5)))
    elif name == "scroll":
        p.drawRoundedRect(QRectF(-0.62, -0.9, 1.24, 1.8), 0.16, 0.16)
        p.setPen(QPen(knock, 0.13, Qt.PenStyle.SolidLine, Qt.PenCapStyle.RoundCap))
        for y in (-0.45, -0.05, 0.35):
            p.drawLine(QPointF(-0.32, y), QPointF(0.32, y))
    elif name == "frame":
        p.setBrush(Qt.BrushStyle.NoBrush)
        p.setPen(QPen(ink, 0.24, Qt.PenStyle.SolidLine, Qt.PenCapStyle.RoundCap, Qt.PenJoinStyle.RoundJoin))
        p.drawRect(QRectF(-0.78, -0.62, 1.56, 1.24))
        p.setPen(Qt.PenStyle.NoPen)
        p.setBrush(ink)
        p.drawPolygon(_poly((-0.5, 0.35), (-0.1, -0.2), (0.15, 0.1), (0.3, -0.05), (0.55, 0.35)))
    elif name == "check":
        p.setPen(QPen(ink, 0.3, Qt.PenStyle.SolidLine, Qt.PenCapStyle.RoundCap, Qt.PenJoinStyle.RoundJoin))
        p.setBrush(Qt.BrushStyle.NoBrush)
        p.drawPolyline(_poly((-0.7, 0.05), (-0.2, 0.6), (0.75, -0.6)))
    elif name == "pin":
        path = QPainterPath()
        path.addEllipse(QPointF(0, -0.25), 0.62, 0.62)
        tri = QPainterPath()
        tri.addPolygon(_poly((-0.5, 0.1), (0.5, 0.1), (0, 0.95)))
        tri.closeSubpath()
        p.drawPath(path.united(tri))
        p.setBrush(knock)
        p.drawEllipse(QPointF(0, -0.25), 0.22, 0.22)
    elif name == "speech":
        p.drawRoundedRect(QRectF(-0.9, -0.75, 1.8, 1.25), 0.4, 0.4)
        p.drawPolygon(_poly((-0.35, 0.4), (0.05, 0.4), (-0.5, 0.92)))
        p.setBrush(knock)
        for x in (-0.4, 0.0, 0.4):
            p.drawEllipse(QPointF(x, -0.12), 0.1, 0.1)
    else:  # diamond
        p.drawPolygon(_poly((0, -0.9), (0.8, 0), (0, 0.9), (-0.8, 0)))


_CACHE: dict[tuple, QPixmap] = {}


def icon_pixmap(type_id: int, color: str, ring: str | None, px: int) -> QPixmap:
    """Значок px×px: цветная подложка с обводкой, на ней рисунок. Хранится в кэше."""
    key = (glyph_for(type_id), color, ring, px)
    pm = _CACHE.get(key)
    if pm is not None:
        return pm
    if len(_CACHE) > 400:
        _CACHE.clear()
    scale = 2
    pm = QPixmap(px * scale, px * scale)
    pm.fill(Qt.GlobalColor.transparent)
    pm.setDevicePixelRatio(scale)
    p = QPainter(pm)
    p.setRenderHint(QPainter.RenderHint.Antialiasing)
    badge = QColor(color)
    half = px / 2
    p.setPen(QPen(QColor(ring) if ring else QColor(0, 0, 0, 200), 2.2 if ring else 1.3))
    p.setBrush(badge)
    p.drawEllipse(QPointF(half, half), half - 1.4, half - 1.4)
    p.translate(half, half)
    p.scale(half * 0.62, half * 0.62)
    draw_glyph(p, glyph_for(type_id), ink_for(badge), badge)
    p.end()
    _CACHE[key] = pm
    return pm


def icon_px(style_size: float, scale: float) -> int:
    """Размер значка на экране: чуть растёт при приближении карты."""
    return int(max(12, min(40, BASE_PX * style_size * min(1.25, max(0.8, scale ** 0.12)))))
