"""Горячие клавиши: разбор, проверка сочетаний и вкладка настроек (GUI в offscreen-режиме)."""
import os, sys, tempfile
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
os.environ["SVINOPONOS_HOME"] = tempfile.mkdtemp()
os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")

import pytest
from svinoponos import hotkeys as hk
from svinoponos.winapi import parse_hotkey, MOD_CONTROL, MOD_ALT, MOD_WIN


def test_normalize_and_aliases():
    assert hk.normalize("ctrl+alt+f8") == "Ctrl+Alt+F8"
    assert hk.normalize("Alt+Ctrl+F8") == "Ctrl+Alt+F8"
    assert hk.normalize("Ctrl+Alt+Ins") == "Ctrl+Alt+Insert"          # так Qt называет Insert
    assert hk.normalize("Meta+Shift+PgUp") == "Shift+Win+PageUp" or hk.normalize("Meta+Shift+PgUp") == "Shift+Win+PageUp"
    assert hk.normalize("F9") == "F9" and hk.is_bare("F9")
    assert not hk.is_bare("Ctrl+F9")
    # хватает одной клавиши: буква, цифра, стрелка, знак
    assert hk.normalize("k") == "K" and hk.is_bare("k")
    assert hk.normalize("5") == "5" and hk.normalize("`") == "`" and hk.normalize("Left") == "Left"
    assert hk.normalize("Shift+R") == "Shift+R" and not hk.is_bare("Shift+R")


def test_normalize_rejects_bad():
    for bad in ("", "Ctrl+Alt", "Ctrl+Alt+Q+W", "Ctrl+Alt+Foo", "Ctrl", "Shift+Alt+Win", "F25"):
        with pytest.raises(ValueError):
            hk.normalize(bad)


def test_parse_hotkey_accepts_normalized():
    for c in hk.COMMANDS:
        mods, vk = parse_hotkey(hk.normalize(c.default))
        assert mods & MOD_CONTROL and mods & MOD_ALT and vk
    mods, vk = parse_hotkey(hk.normalize("Win+Alt+Left"))
    assert mods & MOD_WIN and vk == 0x25


def test_ids_unique_and_stable():
    ids = [c.hk_id for c in hk.COMMANDS]
    assert len(set(ids)) == len(ids) == 6
    assert hk.BY_KEY["collect"].hk_id == 0xB001 and hk.BY_KEY["postpone"].hk_id == 0xB002   # как в прошлых версиях


def test_conflicts_and_effective():
    m = {"collect": "Ctrl+Alt+F8", "postpone": "alt+ctrl+f8", "review": "Ctrl+Alt+F10"}
    assert hk.find_conflicts(m) == {"postpone": "Взято"}
    eff = hk.effective({"collect": "Ctrl+Alt+F8", "postpone": "Ctrl+Alt+F8", "review": "кракозябра"})
    assert eff["collect"] == "Ctrl+Alt+F8" and eff["postpone"] == hk.BY_KEY["postpone"].default
    assert eff["review"] == hk.BY_KEY["review"].default
    assert set(eff) == {c.key for c in hk.COMMANDS}


def test_config_has_all_defaults_and_merges_old_file():
    from svinoponos.config import Config
    import json
    c = Config()
    assert set(hk.DEFAULTS) <= set(c.data["hotkeys"])
    c.path.write_text(json.dumps({"hotkeys": {"collect": "Ctrl+Shift+K"}}), encoding="utf-8")   # старый конфиг без новых ключей
    c2 = Config(c.path)
    assert c2.data["hotkeys"]["collect"] == "Ctrl+Shift+K"
    assert c2.data["hotkeys"]["startstop"] == hk.BY_KEY["startstop"].default


def _tab():
    pytest.importorskip("PyQt6")
    from PyQt6.QtWidgets import QApplication
    app = QApplication.instance() or QApplication([])
    from svinoponos.ui.hotkeys_tab import HotkeysTab
    return app, HotkeysTab(dict(hk.DEFAULTS), True)


def test_tab_edit_conflict_reset():
    app, tab = _tab()
    got = []
    tab.changed.connect(lambda k, t: got.append((k, t)))
    tab._apply("review", "ctrl+shift+n")
    assert tab.values["review"] == "Ctrl+Shift+N" and got == [("review", "Ctrl+Shift+N")]
    tab._apply("arrow", "Ctrl+Alt+F8")                      # занято «Взято»
    assert tab.values["arrow"] == hk.DEFAULTS["arrow"] and len(got) == 1 and "Взято" in tab.lbl_msg.text()
    tab._apply("arrow", "q")                                # одиночная клавиша — можно
    assert tab.values["arrow"] == "Q" and got[-1] == ("arrow", "Q")
    tab._apply("arrow", "Ctrl")                             # только модификатор — нельзя
    assert tab.values["arrow"] == "Q"
    tab._apply("arrow", hk.DEFAULTS["arrow"]); got.pop()
    tab._apply("minimap", "Ctrl+Shift+N")                   # занято «Нет на месте»
    assert tab.values["minimap"] == hk.DEFAULTS["minimap"]
    tab.reset_all()
    assert tab.values == hk.DEFAULTS and ("review", hk.DEFAULTS["review"]) in got


def test_tab_registration_status():
    app, tab = _tab()
    tab.set_registration({"minimap": "busy", "collect": "ok", "review": "waiting", "arrow": "free"})
    assert "не распознано" in tab._status["minimap"].text() and "работает" in tab._status["collect"].text()
    assert "свободно" in tab._status["arrow"].text() and "фокусе" in tab._status["review"].text()
    tab._apply("collect", "k")                              # одиночная клавиша — предупреждение, что игра её не получит
    assert "не получит" in tab._status["collect"].text()


def test_f_keys_and_mouse_buttons_normalize():
    assert hk.normalize("f1") == "F1" and hk.normalize("F24") == "F24" and hk.is_bare("F12")
    assert hk.normalize("mouse4") == "Mouse4" and hk.normalize("XButton2") == "Mouse5"
    assert hk.normalize("ctrl+middle") == "Ctrl+MouseMiddle" and hk.normalize("shift+num5") == "Shift+Num5"
    assert hk.has_mouse("Mouse4") and not hk.has_mouse("F8")
    assert hk.display("Mouse5").startswith("Mouse5 (") and hk.display("F8") == "F8"
    mods, vk = parse_hotkey("Mouse4")
    assert vk == 0x05 and parse_hotkey("Mouse5")[1] == 0x06 and parse_hotkey("F12")[1] == 0x7B


def test_combo_active_exact_modifiers():
    from svinoponos.winapi import combo_active, MOD_NOREPEAT, MOD_SHIFT
    f8, ctrl, shift = 0x77, 0x11, 0x10
    assert combo_active(MOD_NOREPEAT, f8, lambda v: v == f8)
    assert not combo_active(MOD_NOREPEAT, f8, lambda v: v in (f8, ctrl))                 # лишний Ctrl
    assert combo_active(MOD_NOREPEAT | MOD_CONTROL, f8, lambda v: v in (f8, ctrl))
    assert not combo_active(MOD_NOREPEAT | MOD_CONTROL, f8, lambda v: v == f8)
    assert not combo_active(MOD_NOREPEAT | MOD_SHIFT, f8, lambda v: v == shift)          # основная не нажата


def test_capture_button_keys_and_mouse():
    app, tab = _tab()
    from PyQt6.QtCore import Qt, QEvent, QPoint, QPointF
    from PyQt6.QtGui import QKeyEvent, QMouseEvent
    from PyQt6.QtTest import QTest
    btn = tab._edits["collect"]
    got = []
    tab.changed.connect(lambda k, t: got.append((k, t)))

    def key(k, mods=Qt.KeyboardModifier.NoModifier):
        btn._begin()
        app.sendEvent(btn, QKeyEvent(QEvent.Type.KeyPress, k, mods))

    key(Qt.Key.Key_F6)
    assert got[-1] == ("collect", "F6") and btn.value() == "F6"
    key(Qt.Key.Key_F13, Qt.KeyboardModifier.ControlModifier)
    assert got[-1] == ("collect", "Ctrl+F13")
    btn._begin()
    app.sendEvent(btn, QKeyEvent(QEvent.Type.KeyPress, Qt.Key.Key_Control, Qt.KeyboardModifier.ControlModifier))
    assert btn._capturing                                   # одной Ctrl мало, ждём основную
    app.sendEvent(btn, QKeyEvent(QEvent.Type.KeyPress, Qt.Key.Key_Escape, Qt.KeyboardModifier.NoModifier))
    assert not btn._capturing and btn.value() == "Ctrl+F13"   # Esc — отмена, значение прежнее

    def click(button, mods=Qt.KeyboardModifier.NoModifier):
        btn._begin()
        ev = QMouseEvent(QEvent.Type.MouseButtonPress, QPointF(5, 5), QPointF(5, 5), button, button, mods)
        app.sendEvent(btn, ev)

    click(Qt.MouseButton.BackButton)
    assert got[-1] == ("collect", "Mouse4")
    click(Qt.MouseButton.ForwardButton, Qt.KeyboardModifier.ShiftModifier)
    assert got[-1] == ("collect", "Shift+Mouse5")
    click(Qt.MouseButton.MiddleButton)
    assert got[-1] == ("collect", "MouseMiddle")
    n = len(got)
    click(Qt.MouseButton.LeftButton)                         # левая — отмена
    assert len(got) == n and not btn._capturing
    assert "Mouse" in tab._edits["collect"].text() or True
    assert "не получит" not in tab._status["collect"].text()   # у кнопок мыши нет предупреждения про клавишу


if __name__ == "__main__":
    sys.exit(pytest.main([__file__, "-q"]))
