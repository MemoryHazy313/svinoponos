"""Вкладка «Маркеры»: круги или значки, размер, цвета по группам. Изменения применяются сразу."""
from __future__ import annotations

from PyQt6.QtCore import QPointF, QRectF, Qt, pyqtSignal
from PyQt6.QtGui import QColor, QPainter, QPen, QPixmap
from PyQt6.QtWidgets import (QButtonGroup, QColorDialog, QGridLayout, QHBoxLayout, QLabel, QPushButton, QRadioButton,
                             QSlider, QVBoxLayout, QWidget)

from .. import glossary
from ..markerstyle import DEFAULT_COLORS, MarkerStyle
from . import marker_icons, theme

# какой вид задания показывать в образце группы
SAMPLE_TYPE = {"chest": 2, "safe": 5, "puzzle": 7, "combat": 15, "mail": 17, "lore": 21, "other": 101}


def swatch(style: MarkerStyle, group: str, size: int = 34) -> QPixmap:
    """Образец группы в текущем режиме: круг или значок."""
    pm = QPixmap(size * 2, size * 2)
    pm.fill(Qt.GlobalColor.transparent)
    pm.setDevicePixelRatio(2)
    p = QPainter(pm)
    p.setRenderHint(QPainter.RenderHint.Antialiasing)
    col = style.color(group)
    if style.mode == "icons":
        ic = marker_icons.icon_pixmap(SAMPLE_TYPE[group], col, None, 28)
        p.drawPixmap(QRectF((size - 28) / 2, (size - 28) / 2, 28, 28), ic, QRectF(ic.rect()))
    else:
        p.setPen(QPen(QColor(0, 0, 0, 170), 1.4))
        p.setBrush(QColor(col))
        p.drawEllipse(QPointF(size / 2, size / 2), 9, 9)
    p.end()
    return pm


class MarkersTab(QWidget):
    changed = pyqtSignal(object)      # MarkerStyle

    def __init__(self, style: MarkerStyle, parent=None):
        super().__init__(parent)
        self.style = style
        outer = QVBoxLayout(self)
        outer.setContentsMargins(0, 0, 0, 0)
        panel = QWidget()
        panel.setObjectName("panel")
        outer.addWidget(panel)
        v = QVBoxLayout(panel)
        v.setContentsMargins(22, 20, 22, 20)
        v.setSpacing(12)

        intro = QLabel("Как рисовать точки на карте программы и поверх мини-карты игры. "
                       "Цвет задаётся для группы заданий; взятые точки бледнеют, отложенные и «на проверке» получают обводку.")
        intro.setWordWrap(True)
        intro.setProperty("muted", True)
        v.addWidget(intro)

        head = QLabel("ВИД ТОЧЕК")
        head.setObjectName("h2")
        v.addWidget(head)
        row = QHBoxLayout()
        self.rb_circles = QRadioButton("Круги")
        self.rb_icons = QRadioButton("Значки по виду задания: сундук, посылка, сейф…")
        grp = QButtonGroup(self)
        for rb in (self.rb_circles, self.rb_icons):
            grp.addButton(rb)
            row.addWidget(rb)
        row.addStretch(1)
        v.addLayout(row)
        (self.rb_icons if style.mode == "icons" else self.rb_circles).setChecked(True)
        self.rb_circles.toggled.connect(lambda _: self._mode_changed())

        srow = QHBoxLayout()
        srow.addWidget(QLabel("Размер"))
        self.sld = QSlider(Qt.Orientation.Horizontal)
        self.sld.setRange(60, 180)
        self.sld.setValue(int(round(style.size * 100)))
        self.sld.setFixedWidth(260)
        self.lbl_size = QLabel("")
        srow.addWidget(self.sld)
        srow.addWidget(self.lbl_size)
        srow.addStretch(1)
        v.addLayout(srow)
        self.sld.valueChanged.connect(self._size_changed)

        head2 = QLabel("ЦВЕТА ГРУПП")
        head2.setObjectName("h2")
        v.addSpacing(6)
        v.addWidget(head2)
        grid = QGridLayout()
        grid.setHorizontalSpacing(14)
        grid.setVerticalSpacing(8)
        self.rows: dict[str, tuple[QLabel, QPushButton, QPushButton]] = {}
        for i, g in enumerate(DEFAULT_COLORS):
            icon = QLabel()
            title = QLabel(glossary.GROUP_RU[g])
            btn = QPushButton("Изменить цвет…")
            btn.clicked.connect(lambda _=False, grp=g: self._pick(grp))
            rst = QPushButton("Сбросить")
            rst.setObjectName("ghost")
            rst.clicked.connect(lambda _=False, grp=g: self._reset(grp))
            grid.addWidget(icon, i, 0)
            grid.addWidget(title, i, 1)
            grid.addWidget(btn, i, 2)
            grid.addWidget(rst, i, 3)
            self.rows[g] = (icon, btn, rst)
        grid.setColumnStretch(4, 1)
        v.addLayout(grid)
        allrow = QHBoxLayout()
        b_all = QPushButton("Сбросить всё")
        b_all.clicked.connect(self.reset_all)
        allrow.addWidget(b_all)
        allrow.addStretch(1)
        v.addLayout(allrow)
        v.addStretch(1)
        self._refresh()

    # ------------------------------------------------------------- обработчики
    def _emit(self):
        self._refresh()
        self.changed.emit(self.style)

    def _mode_changed(self):
        self.style.mode = "circles" if self.rb_circles.isChecked() else "icons"
        self._emit()

    def _size_changed(self, value: int):
        self.style.size = value / 100
        self._emit()

    def _pick(self, group: str):
        col = QColorDialog.getColor(QColor(self.style.color(group)), self, f"Цвет: {glossary.GROUP_RU[group]}")
        if col.isValid():
            self.set_color(group, col.name())

    def set_color(self, group: str, hex_color: str):
        self.style.colors[group] = hex_color.lower()
        self._emit()

    def _reset(self, group: str):
        self.style.colors.pop(group, None)
        self._emit()

    def reset_all(self):
        self.style.colors.clear()
        self.style.size = 1.0
        self.sld.blockSignals(True)
        self.sld.setValue(100)
        self.sld.blockSignals(False)
        self._emit()

    def _refresh(self):
        self.lbl_size.setText(f"{round(self.style.size * 100)}%")
        for g, (icon, btn, rst) in self.rows.items():
            icon.setPixmap(swatch(self.style, g))
            custom = self.style.color(g) != DEFAULT_COLORS[g]
            rst.setEnabled(custom)
