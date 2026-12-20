"""Мастер калибровки: рамка UID и круг мини-карты поверх кадра игры, с мгновенной проверкой."""
from __future__ import annotations

import numpy as np
from PyQt6.QtCore import QPointF, QRectF, Qt, QTimer, pyqtSignal
from PyQt6.QtGui import QBrush, QColor, QImage, QPainter, QPen, QPixmap
from PyQt6.QtWidgets import (QDialog, QDoubleSpinBox, QFileDialog, QGraphicsEllipseItem, QGraphicsItem,
                             QGraphicsRectItem, QGraphicsScene, QGraphicsView, QGridLayout, QHBoxLayout, QLabel,
                             QPushButton, QSpinBox, QVBoxLayout, QWidget)

from .. import GAME_PROCESS
from ..config import REF_H, REF_W, Config, Region
from . import theme


def to_qimage(rgb: np.ndarray) -> QImage:
    rgb = np.ascontiguousarray(rgb)
    h, w = rgb.shape[:2]
    return QImage(rgb.data, w, h, 3 * w, QImage.Format.Format_RGB888).copy()


class _Handle(QGraphicsRectItem):
    """Квадратик для изменения размера."""

    def __init__(self, parent, on_move):
        super().__init__(-5, -5, 10, 10, parent)
        self.setBrush(QColor(theme.ACCENT))
        self.setPen(QPen(Qt.PenStyle.NoPen))
        self.setFlag(QGraphicsItem.GraphicsItemFlag.ItemIsMovable)
        self.setFlag(QGraphicsItem.GraphicsItemFlag.ItemSendsGeometryChanges)
        self.setFlag(QGraphicsItem.GraphicsItemFlag.ItemIgnoresTransformations)
        self.setCursor(Qt.CursorShape.SizeFDiagCursor)
        self._on_move = on_move

    def itemChange(self, change, value):
        if change == QGraphicsItem.GraphicsItemChange.ItemPositionHasChanged:
            self._on_move(self.pos())
        return super().itemChange(change, value)


class CalibrationDialog(QDialog):
    saved = pyqtSignal()

    def __init__(self, config: Config, locator=None, parent=None):
        super().__init__(parent)
        self.setWindowTitle("Калибровка областей экрана")
        self.resize(1180, 760)
        self.config = config
        self.locator = locator
        self.frame: np.ndarray | None = None
        self.scale = 1.0       # пикселей кадра на пиксель эталона
        self._sync = False

        self.scene = QGraphicsScene(self)
        self.view = QGraphicsView(self.scene)
        self.view.setRenderHints(QPainter.RenderHint.Antialiasing | QPainter.RenderHint.SmoothPixmapTransform)
        self.view.setBackgroundBrush(QColor("#0b0d11"))
        self.pix = self.scene.addPixmap(QPixmap())

        pen_uid = QPen(QColor(theme.WARN), 2)
        pen_uid.setCosmetic(True)
        self.uid_item = QGraphicsRectItem()
        self.uid_item.setPen(pen_uid)
        self.uid_item.setBrush(QColor(224, 165, 72, 40))
        self.uid_item.setFlag(QGraphicsItem.GraphicsItemFlag.ItemIsMovable)
        self.uid_item.setFlag(QGraphicsItem.GraphicsItemFlag.ItemSendsGeometryChanges)
        self.scene.addItem(self.uid_item)
        self.uid_handle = _Handle(self.uid_item, self._uid_handle_moved)

        pen_mm = QPen(QColor(theme.ACCENT_2), 2)
        pen_mm.setCosmetic(True)
        self.mm_item = QGraphicsEllipseItem()
        self.mm_item.setPen(pen_mm)
        self.mm_item.setBrush(QColor(127, 184, 216, 35))
        self.mm_item.setFlag(QGraphicsItem.GraphicsItemFlag.ItemIsMovable)
        self.scene.addItem(self.mm_item)
        self.mm_handle = _Handle(self.mm_item, self._mm_handle_moved)

        # поля
        side = QWidget()
        side.setObjectName("panel")
        side.setFixedWidth(300)
        g = QGridLayout(side)
        g.setContentsMargins(14, 14, 14, 14)
        title = QLabel("Кадр игры")
        title.setObjectName("h1")
        g.addWidget(title, 0, 0, 1, 2)
        b_grab = QPushButton("Снять кадр игры через 3 с")
        b_grab.setToolTip("Окно калибровки скроется на 3 секунды — переключитесь в игру")
        b_grab.clicked.connect(self.grab_game)
        b_open = QPushButton("Открыть скриншот…")
        b_open.clicked.connect(self.open_image)
        g.addWidget(b_grab, 1, 0, 1, 2)
        g.addWidget(b_open, 2, 0, 1, 2)
        self.lbl_frame = QLabel("Кадр не загружен")
        self.lbl_frame.setProperty("muted", True)
        self.lbl_frame.setWordWrap(True)
        g.addWidget(self.lbl_frame, 3, 0, 1, 2)

        u = QLabel("UID  (оранжевая рамка)")
        u.setObjectName("h1")
        g.addWidget(u, 4, 0, 1, 2)
        self.sp_uid = []
        for i, name in enumerate(("x", "y", "ширина", "высота")):
            sp = QSpinBox()
            sp.setRange(0, 4000)
            sp.valueChanged.connect(self._uid_from_spins)
            g.addWidget(QLabel(name), 5 + i, 0)
            g.addWidget(sp, 5 + i, 1)
            self.sp_uid.append(sp)
        m = QLabel("Мини-карта  (голубой круг)")
        m.setObjectName("h1")
        g.addWidget(m, 9, 0, 1, 2)
        self.sp_mm = []
        for i, name in enumerate(("центр x", "центр y", "радиус")):
            sp = QDoubleSpinBox()
            sp.setRange(0, 4000)
            sp.setDecimals(1)
            sp.valueChanged.connect(self._mm_from_spins)
            g.addWidget(QLabel(name), 10 + i, 0)
            g.addWidget(sp, 10 + i, 1)
            self.sp_mm.append(sp)
        hint = QLabel("Значения — в пикселях эталона 1920×1080. Круг — без кольца с буквами сторон света.")
        hint.setProperty("muted", True)
        hint.setWordWrap(True)
        g.addWidget(hint, 13, 0, 1, 2)
        b_test = QPushButton("Проверить")
        b_test.clicked.connect(self.test)
        g.addWidget(b_test, 14, 0, 1, 2)
        self.lbl_test = QLabel("")
        self.lbl_test.setWordWrap(True)
        g.addWidget(self.lbl_test, 15, 0, 1, 2)
        g.setRowStretch(16, 1)
        b_reset = QPushButton("По умолчанию")
        b_reset.clicked.connect(self.reset_defaults)
        b_save = QPushButton("Сохранить")
        b_save.setObjectName("primary")
        b_save.clicked.connect(self.save)
        g.addWidget(b_reset, 17, 0)
        g.addWidget(b_save, 17, 1)

        lay = QHBoxLayout(self)
        lay.addWidget(self.view, 1)
        lay.addWidget(side)
        self._load_values()
        self._set_blank_frame()

    # ---------------------------------------------------------- кадр
    def _set_blank_frame(self):
        img = np.full((REF_H, REF_W, 3), 18, np.uint8)
        self.set_frame(img, "Кадр не загружен: снимите кадр игры или откройте скриншот")

    def set_frame(self, rgb: np.ndarray, label: str):
        self.frame = rgb
        h, w = rgb.shape[:2]
        self.scale = min(w / REF_W, h / REF_H)
        self.pix.setPixmap(QPixmap.fromImage(to_qimage(rgb)))
        self.scene.setSceneRect(QRectF(0, 0, w, h))
        self.lbl_frame.setText(label)
        self._place_items()
        self.view.fitInView(QRectF(0, 0, w, h), Qt.AspectRatioMode.KeepAspectRatio)

    def open_image(self):
        path, _ = QFileDialog.getOpenFileName(self, "Скриншот игры", "", "Изображения (*.png *.jpg *.jpeg *.bmp *.webp)")
        if path:
            self.load_image(path)

    def load_image(self, path: str):
        img = QImage(path).convertToFormat(QImage.Format.Format_RGB888)
        if img.isNull():
            self.lbl_frame.setText("Не удалось открыть файл")
            return
        ptr = img.constBits()
        ptr.setsize(img.sizeInBytes())
        arr = np.frombuffer(ptr, np.uint8).reshape(img.height(), img.bytesPerLine())[:, :img.width() * 3]
        self.set_frame(arr.reshape(img.height(), img.width(), 3).copy(), f"Скриншот {img.width()}×{img.height()}")

    def grab_game(self):
        self.hide()
        QTimer.singleShot(3000, self._do_grab)

    def _do_grab(self):
        from ..capture import ScreenGrabber
        from ..winapi import foreground_game_window
        win = foreground_game_window(GAME_PROCESS)
        self.show()
        self.raise_()
        if win is None:
            self.lbl_frame.setText("Игра не была активным окном — переключитесь в неё за 3 секунды")
            return
        g = ScreenGrabber()
        try:
            self.set_frame(g.grab_window(win), f"Кадр игры {win.w}×{win.h} (только в памяти)")
        finally:
            g.close()

    # ---------------------------------------------------------- синхронизация полей и фигур
    def _load_values(self):
        self._sync = True
        r = self.config.region("uid")
        for sp, v in zip(self.sp_uid, (r.x, r.y, r.w, r.h)):
            sp.setValue(v)
        for sp, v in zip(self.sp_mm, self.config.minimap_circle()):
            sp.setValue(v)
        self._sync = False

    def _place_items(self):
        s = self.scale
        x, y, w, h = (sp.value() * s for sp in self.sp_uid)
        self.uid_item.setRect(0, 0, w, h)
        self.uid_item.setPos(x, y)
        self.uid_handle.setPos(w, h)
        cx, cy, r = (sp.value() * s for sp in self.sp_mm)
        self.mm_item.setRect(-r, -r, 2 * r, 2 * r)
        self.mm_item.setPos(cx, cy)
        self.mm_handle.setPos(r * 0.7071, r * 0.7071)

    def _uid_from_spins(self):
        if not self._sync:
            self._sync = True
            self._place_items()
            self._sync = False

    _mm_from_spins = _uid_from_spins

    def _uid_handle_moved(self, pos: QPointF):
        if self._sync:
            return
        self._sync = True
        w, h = max(10.0, pos.x()), max(8.0, pos.y())
        self.uid_item.setRect(0, 0, w, h)
        self.sp_uid[2].setValue(round(w / self.scale))
        self.sp_uid[3].setValue(round(h / self.scale))
        self._sync = False

    def _mm_handle_moved(self, pos: QPointF):
        if self._sync:
            return
        self._sync = True
        r = max(20.0, (pos.x() ** 2 + pos.y() ** 2) ** 0.5)
        self.mm_item.setRect(-r, -r, 2 * r, 2 * r)
        self.sp_mm[2].setValue(r / self.scale)
        self._sync = False

    def _pull_positions(self):
        """Позиции перетащенных фигур -> поля."""
        self._sync = True
        s = self.scale
        self.sp_uid[0].setValue(round(self.uid_item.pos().x() / s))
        self.sp_uid[1].setValue(round(self.uid_item.pos().y() / s))
        self.sp_mm[0].setValue(self.mm_item.pos().x() / s)
        self.sp_mm[1].setValue(self.mm_item.pos().y() / s)
        self._sync = False

    def mouseReleaseEvent(self, e):
        super().mouseReleaseEvent(e)

    # ---------------------------------------------------------- проверка и сохранение
    def current(self) -> tuple[Region, tuple[float, float, float]]:
        self._pull_positions()
        r = Region(*(sp.value() for sp in self.sp_uid))
        c = tuple(sp.value() for sp in self.sp_mm)
        return r, c

    def test(self):
        if self.frame is None:
            return
        region, (cx, cy, rad) = self.current()
        h, w = self.frame.shape[:2]
        lines = []
        x, y, rw, rh = region.scaled(0, 0, w, h)
        try:
            from ..ocr import UidReader
            uid = UidReader().read_uid(self.frame[y:y + rh, x:x + rw])
            lines.append(f"UID: <b style='color:{theme.OK}'>{uid}</b>" if uid else
                         f"UID: <span style='color:{theme.BAD}'>не прочитан</span>")
        except Exception as exc:  # noqa: BLE001
            lines.append(f"UID: <span style='color:{theme.BAD}'>{exc}</span>")
        if self.locator is not None:
            if not self.locator.ready:
                self.locator.prepare()
            if self.locator.ready:
                pad = 8
                x0, y0 = max(0, int(cx - rad - pad)), max(0, int(cy - rad - pad))
                reg = Region(x0, y0, int(2 * (rad + pad)), int(2 * (rad + pad)))
                gx, gy, gw, gh = reg.scaled(0, 0, w, h)
                g = self.locator.geometry
                g.cx, g.cy, g.radius = cx - x0, cy - y0, rad
                self.locator.reset()
                res = self.locator.locate(self.frame[gy:gy + gh, gx:gx + gw], None, self.scale)
                if res.pose:
                    lines.append(f"Позиция: <b style='color:{theme.OK}'>{res.pose.x:.0f}, {res.pose.y:.0f}</b>, "
                                 f"камера {res.pose.heading:.0f}°, совпадений {res.inliers}")
                else:
                    lines.append(f"Позиция: <span style='color:{theme.BAD}'>{res.status}</span>")
            else:
                lines.append(f"Позиция: <span style='color:{theme.WARN}'>{self.locator.error}</span>")
        self.lbl_test.setText("<br>".join(lines))

    def reset_defaults(self):
        from ..config import DEFAULTS
        self._sync = True
        r = DEFAULTS["regions"]["uid"]
        for sp, k in zip(self.sp_uid, ("x", "y", "w", "h")):
            sp.setValue(r[k])
        c = DEFAULTS["minimap_circle"]
        for sp, k in zip(self.sp_mm, ("cx", "cy", "r")):
            sp.setValue(c[k])
        self._sync = False
        self._place_items()

    def save(self):
        region, (cx, cy, r) = self.current()
        self.config.set_region("uid", region)
        self.config.set_minimap_circle(cx, cy, r)
        self.saved.emit()
        self.accept()
