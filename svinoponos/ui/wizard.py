"""Мастер первого запуска: карта → калибровка → старые журналы → как пользоваться."""
from __future__ import annotations

from PyQt6.QtCore import Qt
from PyQt6.QtWidgets import QDialog, QHBoxLayout, QLabel, QPushButton, QVBoxLayout, QWidget

from ..paths import map_tiles_dir
from . import theme


class _Step(QWidget):
    def __init__(self, num: int, title: str, text: str, button: str | None, action=None):
        super().__init__()
        self.setObjectName("card")
        h = QHBoxLayout(self)
        h.setContentsMargins(14, 12, 14, 12)
        h.setSpacing(14)
        self.badge = QLabel(str(num))
        self.badge.setFixedSize(30, 30)
        self.badge.setAlignment(Qt.AlignmentFlag.AlignCenter)
        h.addWidget(self.badge, 0, Qt.AlignmentFlag.AlignTop)
        v = QVBoxLayout()
        v.setSpacing(3)
        t = QLabel(title)
        t.setStyleSheet("font-size:14px; font-weight:700;")
        d = QLabel(text)
        d.setWordWrap(True)
        d.setProperty("muted", True)
        v.addWidget(t)
        v.addWidget(d)
        h.addLayout(v, 1)
        self.button = None
        if button:
            self.button = QPushButton(button)
            self.button.clicked.connect(action)
            h.addWidget(self.button, 0, Qt.AlignmentFlag.AlignVCenter)
        self.set_done(False)

    def set_done(self, done: bool):
        if done:
            self.badge.setText("✓")
            self.badge.setStyleSheet(f"background:{theme.OK}; color:#0b1a12; border-radius:15px; font-weight:800;")
        else:
            self.badge.setStyleSheet(f"background:{theme.BRAND_DARK}; color:{theme.BRAND}; border-radius:15px; font-weight:800;")


class FirstRunWizard(QDialog):
    def __init__(self, main):
        super().__init__(main)
        self.main = main
        self.setWindowTitle("Добро пожаловать в SvinoPonos")
        self.setMinimumWidth(640)
        v = QVBoxLayout(self)
        v.setContentsMargins(22, 20, 22, 18)
        v.setSpacing(10)
        head = QLabel("Настроим за пару минут")
        head.setStyleSheet(f"font-size:20px; font-weight:800; color:{theme.BRAND};")
        v.addWidget(head)
        sub = QLabel("SvinoPonos смотрит только на экран: мини-карту, UID и уведомления о наградах. "
                     "Память игры не читается, команды в игру не отправляются, кадры не сохраняются.")
        sub.setWordWrap(True)
        sub.setProperty("muted", True)
        v.addWidget(sub)

        self.s_map = _Step(1, "Карта и точки",
                           "Скачаю карту города (≈4 МБ) и свежие точки с silverpalace.gg, вики и silverpalace.life. "
                           "Без карты позиция по мини-карте не определяется.", "Скачать", self._download)
        self.s_cal = _Step(2, "Калибровка",
                           "Покажите, где на экране UID и мини-карта. Для 1920×1080 всё уже настроено — "
                           "достаточно нажать «Проверить».", "Открыть", self._calibrate)
        self.s_old = _Step(3, "Старые журналы",
                           "Перенесу отметки из файла профиля или списка номеров — "
                           "каждая точка сопоставится с основной базой.", "Перенести…", self._import)
        self.s_go = _Step(4, "Как играть",
                          "Игра — в режиме «Окно без рамки». Нажмите «▶ Старт» и вернитесь в игру. "
                          "Ctrl+Alt+F8 — взято, Ctrl+Alt+F9 — отложить (меняются во вкладке «Горячие клавиши»), Ctrl+Z в окне — отменить. "
                          "Сундуки отмечаются сами, когда рядом появляется уведомление о награде.", None)
        for s in (self.s_map, self.s_cal, self.s_old, self.s_go):
            v.addWidget(s)
        self.s_go.set_done(True)

        row = QHBoxLayout()
        row.addStretch(1)
        done = QPushButton("Готово")
        done.setObjectName("primary")
        done.clicked.connect(self.accept)
        row.addWidget(done)
        v.addLayout(row)
        self._refresh()

    def _refresh(self):
        self.s_map.set_done(any(map_tiles_dir().glob("*_*.*")))
        self.s_cal.set_done(bool(self.main.config.data.get("calibrated")))

    def _download(self):
        self.main.update_from_web(ask=False)
        if getattr(self.main, "_upd", None) is not None:
            self.main._upd.finished.connect(self._refresh)

    def _calibrate(self):
        self.main.open_calibration()
        self._refresh()

    def _import(self):
        from ..marks_import import known_old_journals
        found = known_old_journals()
        if found:
            for p in found:
                self.main.import_marks_file(p)
        else:
            self.main.import_marks_file()
        self.s_old.set_done(True)
