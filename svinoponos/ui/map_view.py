"""Карта: тайлы эталона (если скачаны), точки, игрок, цель. Колесо — масштаб, перетаскивание — сдвиг,
ЛКМ по точке — выбрать цель, ПКМ — меню «Я здесь»."""
from __future__ import annotations

import math
import time
from pathlib import Path

from PyQt6.QtCore import QPointF, QRectF, Qt, pyqtSignal
from PyQt6.QtGui import QBrush, QColor, QFont, QPainter, QPainterPath, QPen, QPixmap, QPolygonF
from PyQt6.QtWidgets import QGraphicsItem, QGraphicsScene, QGraphicsView, QMenu, QToolTip

from .. import glossary
from ..markers import Marker
from ..markerstyle import MarkerStyle
from ..navigation import PlayerPose
from . import marker_icons, theme

MAP_W, MAP_H, TILE = 6144, 4096, 1024
NEAR_STOPS = 6      # сколько ближайших остановок маршрута рисуем ярко и с номерами


class MarkerLayer(QGraphicsItem):
    """Все точки рисуются одним элементом — быстро даже для тысяч точек; размер не зависит от масштаба."""

    def __init__(self):
        super().__init__()
        self.markers: list[Marker] = []
        self.states: dict[int, str] = {}
        self.target: Marker | None = None
        self.pose: PlayerPose | None = None
        self.show_codes = True
        self.hover_id: int | None = None
        self.style = MarkerStyle()
        self.route: list[Marker] = []        # порядок обхода: ближайшие остановки впереди
        self.setZValue(10)

    def boundingRect(self) -> QRectF:
        return QRectF(-200, -200, MAP_W + 400, MAP_H + 400)

    def paint(self, p: QPainter, option, widget=None):
        s = p.worldTransform().m11() or 1.0
        p.setRenderHint(QPainter.RenderHint.Antialiasing)
        icons = self.style.mode == "icons"
        r = max(3.2, min(7.0, 4.0 * (s ** 0.25))) * self.style.size / s
        px = marker_icons.icon_px(self.style.size, s)
        visible = option.exposedRect if option else self.boundingRect()
        font = QFont("Segoe UI")
        font.setPixelSize(max(1, int(11)))
        self._paint_route(p, s)
        view = visible.adjusted(-20 / s, -20 / s, 20 / s, 20 / s)
        tr = p.worldTransform()
        for m in self.markers:
            if not view.contains(m.x, m.y):
                continue
            st = self.states.get(m.id, "remaining")
            hot = m.id == self.hover_id
            if icons:
                ring = theme.WARN if st == "postponed" else (theme.STATUS_COLOR["review"] if st == "review" else None)
                pm = marker_icons.icon_pixmap(m.type_id, self.style.color(glossary.group_of(m.type_id)), ring, px)
                q = tr.map(QPointF(m.x, m.y))
                side = px * (1.25 if hot else 1.0)
                p.save()
                p.resetTransform()
                if st == "collected":
                    p.setOpacity(0.3)
                elif m.status == "disputed" and st == "remaining":
                    p.setOpacity(0.6)
                if m.layer == "sewer":
                    p.setPen(QPen(QColor(theme.ACCENT_2), 1.5))
                    p.setBrush(Qt.BrushStyle.NoBrush)
                    p.drawRect(QRectF(q.x() - side / 2 - 2, q.y() - side / 2 - 2, side + 4, side + 4))
                p.drawPixmap(QRectF(q.x() - side / 2, q.y() - side / 2, side, side), pm, QRectF(pm.rect()))
                p.restore()
                label_off = px / 2 / s + 2 / s
            else:
                col = QColor(self.style.color(glossary.group_of(m.type_id)))
                if st == "collected":
                    col.setAlphaF(0.28)
                elif st == "postponed":
                    col = QColor(theme.WARN)
                elif st == "review":
                    col = QColor(theme.STATUS_COLOR["review"])
                if m.status == "disputed" and st == "remaining":
                    col.setAlphaF(0.55)
                p.setPen(QPen(QColor(0, 0, 0, 170), 1.2 / s))
                p.setBrush(QBrush(col))
                rr = r * (1.35 if hot else 1.0)
                if m.layer == "sewer":
                    p.drawRect(QRectF(m.x - rr, m.y - rr, 2 * rr, 2 * rr))
                else:
                    p.drawEllipse(QPointF(m.x, m.y), rr, rr)
                label_off = r * 1.6
            if self.show_codes and m.code and st != "collected" and s > 0.35:
                p.save()
                p.translate(m.x + label_off, m.y - label_off)
                p.scale(1 / s, 1 / s)
                p.setFont(font)
                p.setPen(QColor(theme.ACCENT))
                p.drawText(QPointF(0, 0), m.code)
                p.restore()
        # линия и кольцо цели
        if self.target is not None:
            t = self.target
            if self.pose is not None:
                pen = QPen(QColor(theme.ACCENT), 3 / s, Qt.PenStyle.DashLine)
                p.setPen(pen)
                p.drawLine(QPointF(self.pose.x, self.pose.y), QPointF(t.x, t.y))
            p.setBrush(Qt.BrushStyle.NoBrush)
            p.setPen(QPen(QColor(theme.ACCENT), 2.5 / s))
            p.drawEllipse(QPointF(t.x, t.y), r * 2.6, r * 2.6)
        # игрок
        if self.pose is not None:
            p.save()
            p.translate(self.pose.x, self.pose.y)
            p.scale(1 / s, 1 / s)
            p.setPen(QPen(QColor(0, 0, 0, 200), 1.5))
            p.setBrush(QColor(theme.ACCENT_2))
            p.drawEllipse(QPointF(0, 0), 7, 7)
            if self.pose.heading is not None:
                p.rotate(self.pose.heading)
                poly = QPolygonF([QPointF(0, -20), QPointF(7, -8), QPointF(-7, -8)])
                p.drawPolygon(poly)
            p.restore()


    def _paint_route(self, p: QPainter, s: float) -> None:
        """Путь по плану: бледная линия через весь маршрут и яркая — через ближайшие остановки с номерами."""
        route = self.route
        if len(route) < 2 and not (route and self.pose is not None):
            return
        pts = [QPointF(m.x, m.y) for m in route]
        if self.pose is not None:
            pts.insert(0, QPointF(self.pose.x, self.pose.y))
        p.setBrush(Qt.BrushStyle.NoBrush)
        if len(pts) > 2:
            faint = QPen(QColor(232, 194, 106, 60), 1.4 / s)
            p.setPen(faint)
            p.drawPolyline(QPolygonF(pts))
        near = pts[:NEAR_STOPS + 1]
        p.setPen(QPen(QColor(theme.ACCENT), 2.6 / s, Qt.PenStyle.SolidLine, Qt.PenCapStyle.RoundCap,
                      Qt.PenJoinStyle.RoundJoin))
        p.drawPolyline(QPolygonF(near))
        font = QFont("Segoe UI")
        font.setPixelSize(11)
        font.setBold(True)
        first = 1 if self.pose is not None else 0
        for k, q in enumerate(near[first:], start=1):
            p.save()
            p.translate(q)
            p.scale(1 / s, 1 / s)
            p.setPen(QPen(QColor(0, 0, 0, 200), 1.2))
            p.setBrush(QColor(theme.ACCENT))
            p.drawEllipse(QPointF(11, 11), 7.5, 7.5)
            p.setPen(QColor("#14171d"))
            p.setFont(font)
            p.drawText(QRectF(3.5, 3.5, 15, 15), Qt.AlignmentFlag.AlignCenter, str(k))
            p.restore()


class MapView(QGraphicsView):
    marker_clicked = pyqtSignal(object)        # Marker
    position_set = pyqtSignal(float, float)    # ПКМ «Я здесь»

    def __init__(self, tiles_dir: Path | None = None, parent=None):
        super().__init__(parent)
        self.scene_ = QGraphicsScene(QRectF(-300, -300, MAP_W + 600, MAP_H + 600), self)
        self.setScene(self.scene_)
        self.setRenderHints(QPainter.RenderHint.Antialiasing | QPainter.RenderHint.SmoothPixmapTransform)
        self.setDragMode(QGraphicsView.DragMode.ScrollHandDrag)
        self.setTransformationAnchor(QGraphicsView.ViewportAnchor.AnchorUnderMouse)
        self.setViewportUpdateMode(QGraphicsView.ViewportUpdateMode.FullViewportUpdate)
        self.setHorizontalScrollBarPolicy(Qt.ScrollBarPolicy.ScrollBarAlwaysOff)
        self.setVerticalScrollBarPolicy(Qt.ScrollBarPolicy.ScrollBarAlwaysOff)
        self.setBackgroundBrush(QColor("#0b0d11"))
        self.setFrameShape(QGraphicsView.Shape.NoFrame)
        self.setMouseTracking(True)
        self._bg_items = []
        self.tiles_dir = tiles_dir
        self.has_tiles = self._load_tiles(tiles_dir)
        if not self.has_tiles:
            self._draw_placeholder()
        self.layer = MarkerLayer()
        self.scene_.addItem(self.layer)
        self._press_pos = None
        self.follow = True
        self.background = False     # игра в фокусе, окно программы не активно: рисуем реже
        self._drawn_at = 0.0
        self.fit_all()

    # ------------------------------------------------------------- фон
    def _load_tiles(self, tiles_dir: Path | None) -> bool:
        if not tiles_dir or not tiles_dir.exists():
            return False
        n = 0
        for col in range(MAP_W // TILE):
            for row in range(MAP_H // TILE):
                for ext in ("webp", "png", "jpg"):
                    f = tiles_dir / f"{col}_{row}.{ext}"
                    if f.is_file():
                        pm = QPixmap(str(f))
                        if not pm.isNull():
                            it = self.scene_.addPixmap(pm.scaled(TILE, TILE))
                            it.setPos(col * TILE, row * TILE)
                            it.setTransformationMode(Qt.TransformationMode.SmoothTransformation)
                            self._bg_items.append(it)
                            n += 1
                        break
        return n > 0

    def _draw_placeholder(self):
        add = self._bg_items.append
        add(self.scene_.addRect(QRectF(0, 0, MAP_W, MAP_H), QPen(QColor(theme.BORDER), 2), QBrush(QColor("#11141a"))))
        pen = QPen(QColor("#1a1e26"), 1)
        for x in range(0, MAP_W + 1, 256):
            add(self.scene_.addLine(x, 0, x, MAP_H, pen))
        for y in range(0, MAP_H + 1, 256):
            add(self.scene_.addLine(0, y, MAP_W, y, pen))
        txt = self.scene_.addText("Карта не скачана: меню «⋯» → «Обновить точки и карту»", QFont("Segoe UI", 40))
        txt.setDefaultTextColor(QColor("#2c3340"))
        txt.setPos(900, 1950)
        add(txt)

    def reload_tiles(self):
        for it in self._bg_items:
            self.scene_.removeItem(it)
        self._bg_items.clear()
        self.has_tiles = self._load_tiles(self.tiles_dir)
        if not self.has_tiles:
            self._draw_placeholder()

    # ------------------------------------------------------------- данные
    def set_markers(self, markers: list[Marker], states: dict[int, str]):
        self.layer.markers = markers
        self.layer.states = states
        self.layer.update()

    def set_target(self, m: Marker | None):
        self.layer.target = m
        self.layer.update()

    def set_pose(self, pose: PlayerPose | None):
        """Позиция приходит до 25 раз в секунду, а перерисовка всей карты — самое дорогое, что делает окно.
        Когда играют (окно программы не активно), перерисовываем 4 раза в секунду, иначе — 20."""
        self.layer.pose = pose
        now = time.monotonic()
        gap = 0.25 if self.background else 0.05
        if now - self._drawn_at < gap and pose is not None:
            return
        self._drawn_at = now
        self.layer.update()
        if pose is not None and self.follow and self.underMouse() is False:
            self.centerOn(pose.x, pose.y)

    def set_route(self, ordered: list[Marker]):
        """Ближайшие остановки плана (в порядке обхода) — рисуются линией с номерами."""
        self.layer.route = ordered
        self.layer.update()

    def set_style(self, style: MarkerStyle):
        self.layer.style = style
        self.layer.update()

    def set_show_codes(self, on: bool):
        self.layer.show_codes = on
        self.layer.update()

    def fit_all(self):
        self.fitInView(QRectF(0, 0, MAP_W, MAP_H), Qt.AspectRatioMode.KeepAspectRatio)

    def focus(self, x: float, y: float, zoom: float = 0.9):
        self.resetTransform()
        self.scale(zoom, zoom)
        self.centerOn(x, y)

    # ------------------------------------------------------------- мышь
    def wheelEvent(self, e):
        k = 1.2 if e.angleDelta().y() > 0 else 1 / 1.2
        s = self.transform().m11() * k
        if 0.08 <= s <= 4.0:
            self.scale(k, k)

    def _marker_at(self, pos) -> Marker | None:
        sp = self.mapToScene(pos)
        s = self.transform().m11() or 1
        best, best_d = None, (15 if self.layer.style.mode == 'icons' else 11) * max(1.0, self.layer.style.size) / s
        for m in self.layer.markers:
            d = math.hypot(m.x - sp.x(), m.y - sp.y())
            if d < best_d:
                best, best_d = m, d
        return best

    def mousePressEvent(self, e):
        self._press_pos = e.position().toPoint()
        if e.button() == Qt.MouseButton.RightButton:
            sp = self.mapToScene(self._press_pos)
            menu = QMenu(self)
            here = menu.addAction("Я здесь (задать позицию)")
            fit = menu.addAction("Показать всю карту")
            act = menu.exec(e.globalPosition().toPoint())
            if act is here:
                self.position_set.emit(sp.x(), sp.y())
            elif act is fit:
                self.fit_all()
            return
        super().mousePressEvent(e)

    def mouseReleaseEvent(self, e):
        super().mouseReleaseEvent(e)
        if e.button() == Qt.MouseButton.LeftButton and self._press_pos is not None:
            if (e.position().toPoint() - self._press_pos).manhattanLength() < 5:
                m = self._marker_at(self._press_pos)
                if m is not None:
                    self.marker_clicked.emit(m)
        self._press_pos = None

    def mouseMoveEvent(self, e):
        super().mouseMoveEvent(e)
        if e.buttons():
            return
        m = self._marker_at(e.position().toPoint())
        new_id = m.id if m else None
        if new_id != self.layer.hover_id:
            self.layer.hover_id = new_id
            self.layer.update()
        if m is not None:
            QToolTip.showText(e.globalPosition().toPoint(), marker_tooltip(m, self.layer.states.get(m.id, "remaining")), self)
        else:
            QToolTip.hideText()


def marker_tooltip(m: Marker, state: str) -> str:
    from ..profile import STATUS_RU
    badge = glossary.place_badge(m.hint, m.layer)
    lines = [f"<b>#{m.id} · {glossary.type_ru(m.type_en, m.type_ru)}</b>",
             (f"<b>{badge}</b> · " if badge else "") + f"{glossary.district_ru(m.district)} · {m.layer_ru}"]
    if m.code:
        lines.append(f"Код: <b>{m.code}</b>")
    if m.hint:
        lines.append(m.hint[:160].replace("\n", " "))
    lines.append(f"<span style='color:{theme.MUTED}'>{STATUS_RU[state]} · {m.status}</span>")
    return "<br>".join(lines)
