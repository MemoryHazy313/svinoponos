"""Окно «Прогресс исследования»: районы × группы заданий, как в игре."""
from __future__ import annotations

from PyQt6.QtCore import Qt
from PyQt6.QtGui import QColor
from PyQt6.QtWidgets import (QDialog, QHBoxLayout, QHeaderView, QLabel, QPushButton, QTableWidget, QTableWidgetItem,
                             QVBoxLayout)

from .. import exploration, glossary, i18n
from . import theme


class ProgressDialog(QDialog):
    def __init__(self, markers, profile, on_route=None, parent=None):
        super().__init__(parent)
        self.setWindowTitle("Прогресс исследования города")
        self.resize(1240, 600)
        data = exploration.progress(markers, profile.status, glossary.district_en)
        facets = list(exploration.FACET_RU)
        lay = QVBoxLayout(self)
        head = QLabel("Что засчитывает игра в «Исследование города». «взято / всего в районе» — по вашему журналу. "
                      "Оранжевым — в базе точек меньше, чем заданий в игре: часть точек ещё не известна сообществу.")
        head.setWordWrap(True)
        head.setProperty("muted", True)
        lay.addWidget(head)

        t = QTableWidget(len(exploration.DISTRICTS_EN) + 1, len(facets) + 1)
        t.setHorizontalHeaderLabels([i18n.tr(exploration.FACET_RU[f]).replace(" ", "\n", 1) for f in facets] + ["Итого"])
        t.horizontalHeader().setMinimumHeight(46)
        t.setVerticalHeaderLabels([glossary.district_ru(d) for d in exploration.DISTRICTS_EN] + ["Весь город"])
        t.setEditTriggers(QTableWidget.EditTrigger.NoEditTriggers)
        t.setSelectionMode(QTableWidget.SelectionMode.NoSelection)
        t.horizontalHeader().setSectionResizeMode(QHeaderView.ResizeMode.Stretch)
        t.horizontalHeader().setSectionResizeMode(len(facets), QHeaderView.ResizeMode.ResizeToContents)
        t.verticalHeader().setDefaultSectionSize(30)
        t.setShowGrid(False)
        t.setAlternatingRowColors(True)
        city = {f: [0, 0, 0] for f in facets}
        for r, d in enumerate(exploration.DISTRICTS_EN):
            row_done = row_total = 0
            for c, f in enumerate(facets):
                done, total, have = data[d].get(f, (0, 0, 0))
                for i, v in enumerate((done, total, have)):
                    city[f][i] += v
                row_done += done
                row_total += total
                t.setItem(r, c, self._cell(done, total, have))
            t.setItem(r, len(facets), self._cell(row_done, row_total, row_total, pct=True))
        all_done = all_total = 0
        for c, f in enumerate(facets):
            done, total, have = city[f]
            all_done += done
            all_total += total
            t.setItem(len(exploration.DISTRICTS_EN), c, self._cell(done, total, have))
        t.setItem(len(exploration.DISTRICTS_EN), len(facets), self._cell(all_done, all_total, all_total, pct=True))
        lay.addWidget(t, 1)

        bottom = QHBoxLayout()
        pct = 100 * all_done / all_total if all_total else 0
        summary = QLabel(f"Весь город: {all_done} из {all_total} ({pct:.1f}%)")
        summary.setStyleSheet(f"font-size:16px; font-weight:700; color:{theme.BRAND};")
        bottom.addWidget(summary)
        bottom.addStretch(1)
        if on_route:
            b = QPushButton("Вести по маршруту «Эффективный способ сделать 100%»")
            b.setObjectName("primary")
            b.clicked.connect(lambda: (on_route(), self.accept()))
            bottom.addWidget(b)
        close = QPushButton("Закрыть")
        close.clicked.connect(self.accept)
        bottom.addWidget(close)
        lay.addLayout(bottom)

    @staticmethod
    def _cell(done: int, total: int, have: int, pct: bool = False) -> QTableWidgetItem:
        if total == 0:
            it = QTableWidgetItem("—")
            it.setForeground(QColor(theme.BORDER))
        else:
            text = f"{done} / {total}" + (f"   {100 * done / total:.0f}%" if pct else "")
            it = QTableWidgetItem(text)
            if done >= total:
                it.setForeground(QColor(theme.OK))
            elif have < total:
                it.setForeground(QColor(theme.WARN))
                it.setToolTip(f"В базе точек только {have} из {total}")
            else:
                it.setForeground(QColor(theme.TEXT))
        it.setTextAlignment(Qt.AlignmentFlag.AlignCenter)
        return it
