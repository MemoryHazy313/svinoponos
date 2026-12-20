"""Вкладка «Горячие клавиши»: у каждой команды своё сочетание, меняется нажатием нужных клавиш."""
from __future__ import annotations

from PyQt6.QtCore import Qt, pyqtSignal
from PyQt6.QtGui import QKeySequence
from PyQt6.QtWidgets import (QCheckBox, QGridLayout, QHBoxLayout, QKeySequenceEdit, QLabel, QPushButton,
                             QVBoxLayout, QWidget)

from .. import hotkeys as hk
from . import theme


def _to_qt(text: str) -> QKeySequence:
    return QKeySequence(text.replace("Win", "Meta"))


class HotkeysTab(QWidget):
    changed = pyqtSignal(str, str)          # команда, новое сочетание
    only_in_game_changed = pyqtSignal(bool)

    def __init__(self, values: dict[str, str], only_in_game: bool, parent=None):
        super().__init__(parent)
        self.values = dict(values)
        self._edits: dict[str, QKeySequenceEdit] = {}
        self._status: dict[str, QLabel] = {}
        self._states: dict[str, str] = {}

        outer = QVBoxLayout(self)
        outer.setContentsMargins(0, 0, 0, 0)
        panel = QWidget()
        panel.setObjectName("panel")
        outer.addWidget(panel, 1)
        v = QVBoxLayout(panel)
        v.setContentsMargins(28, 24, 28, 20)
        v.setSpacing(10)

        title = QLabel("ГОРЯЧИЕ КЛАВИШИ")
        title.setObjectName("h2")
        v.addWidget(title)
        intro = QLabel("Нажмите на поле справа и просто нажмите свою клавишу — хватит одной, без Ctrl и Alt. "
                       "Сочетание сохранится и начнёт работать сразу, перезапуск не нужен. Клавиши глобальные: "
                       "срабатывают поверх игры, а саму игру эта клавиша уже не достигает — берите свободную.")
        intro.setWordWrap(True)
        intro.setProperty("muted", True)
        v.addWidget(intro)
        v.addSpacing(6)

        grid = QGridLayout()
        grid.setHorizontalSpacing(18)
        grid.setVerticalSpacing(12)
        grid.setColumnStretch(0, 1)
        for row, cmd in enumerate(hk.COMMANDS):
            name = QLabel(cmd.title)
            name.setStyleSheet("font-size:14px; font-weight:700;")
            hint = QLabel(cmd.hint)
            hint.setProperty("muted", True)
            box = QVBoxLayout()
            box.setSpacing(1)
            box.addWidget(name)
            box.addWidget(hint)
            grid.addLayout(box, row, 0)

            edit = QKeySequenceEdit()
            edit.setMaximumSequenceLength(1)
            edit.setMinimumWidth(230)
            edit.setKeySequence(_to_qt(self.values[cmd.key]))
            edit.editingFinished.connect(lambda k=cmd.key: self._edited(k))
            self._edits[cmd.key] = edit
            grid.addWidget(edit, row, 1)

            state = QLabel("")
            state.setMinimumWidth(250)
            state.setWordWrap(True)
            self._status[cmd.key] = state
            grid.addWidget(state, row, 2)

            reset = QPushButton("Сбросить")
            reset.setObjectName("ghost")
            reset.setToolTip(f"Вернуть {cmd.default}")
            reset.clicked.connect(lambda _=False, k=cmd.key: self._apply(k, hk.BY_KEY[k].default))
            grid.addWidget(reset, row, 3)
        v.addLayout(grid)

        v.addSpacing(8)
        self.chk_game = QCheckBox("Работают только когда игра в фокусе (в других окнах клавиши свободны)")
        self.chk_game.setChecked(only_in_game)
        self.chk_game.setToolTip("Рекомендуется: одиночные клавиши не будут перехватываться в чате, браузере и т. д.")
        self.chk_game.toggled.connect(self.only_in_game_changed.emit)
        v.addWidget(self.chk_game)

        self.lbl_msg = QLabel("")
        self.lbl_msg.setWordWrap(True)
        v.addWidget(self.lbl_msg)

        bottom = QHBoxLayout()
        b_all = QPushButton("Сбросить все")
        b_all.setObjectName("ghost")
        b_all.clicked.connect(self.reset_all)
        bottom.addWidget(b_all)
        bottom.addStretch(1)
        v.addLayout(bottom)
        v.addStretch(1)
        self._refresh_notes()

    # ------------------------------------------------------------------ правка
    def _show_msg(self, text: str, ok: bool = False) -> None:
        color = theme.OK if ok else theme.BAD
        self.lbl_msg.setText(f"<span style='color:{color}'>{text}</span>" if text else "")

    def _set_editor(self, key: str, text: str) -> None:
        e = self._edits[key]
        e.blockSignals(True)
        e.setKeySequence(_to_qt(text))
        e.blockSignals(False)

    def _edited(self, key: str) -> None:
        seq = self._edits[key].keySequence().toString(QKeySequence.SequenceFormat.PortableText)
        if not seq:                       # поле очистили — возвращаем прежнее
            self._set_editor(key, self.values[key])
            return
        self._apply(key, seq)

    def _apply(self, key: str, text: str) -> None:
        title = hk.BY_KEY[key].title
        try:
            norm = hk.normalize(text)
        except ValueError as exc:
            self._set_editor(key, self.values[key])
            self._show_msg(f"«{title}»: {exc}")
            return
        for other, val in self.values.items():
            if other != key and val == norm:
                self._set_editor(key, self.values[key])
                self._show_msg(f"{norm} уже занято командой «{hk.BY_KEY[other].title}». Выберите другое сочетание.")
                return
        self.values[key] = norm
        self._set_editor(key, norm)
        self._show_msg(f"«{title}»: {norm}", ok=True)
        self._refresh_notes()
        self.changed.emit(key, norm)

    def reset_all(self) -> None:
        for cmd in hk.COMMANDS:
            self._apply_force(cmd.key, cmd.default)
        self._show_msg("Все сочетания сброшены на стандартные", ok=True)

    def _apply_force(self, key: str, text: str) -> None:
        if self.values[key] != text:
            self.values[key] = text
            self._set_editor(key, text)
            self.changed.emit(key, text)
        self._refresh_notes()

    # ------------------------------------------------------------------ состояние
    def _refresh_notes(self) -> None:
        for cmd in hk.COMMANDS:
            st = self._states.get(cmd.key, "")
            text = {
                "ok": ("✓ работает", theme.OK),
                "free": ("✓ свободно · включится, когда игра в фокусе", theme.OK),
                "waiting": ("· включится, когда игра в фокусе", theme.MUTED),
                "busy": ("✗ занято другой программой — выберите другое", theme.BAD),
                "unsupported": ("Только в Windows", theme.MUTED),
            }.get(st)
            html = f"<span style='color:{text[1]}'>{text[0]}</span>" if text else ""
            if hk.is_bare(self.values[cmd.key]) and st in ("ok", "free", "waiting"):
                html += (f"<br><span style='color:{theme.WARN}'>Игра не получит эту клавишу, пока сочетание "
                         f"активно</span>")
            self._status[cmd.key].setText(html)

    def set_registration(self, states: dict[str, str]) -> None:
        """states: команда → ok | free | waiting | busy | unsupported (что показать рядом с полем)."""
        self._states = dict(states)
        self._refresh_notes()
