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
    assert "занято" in tab._status["minimap"].text() and "работает" in tab._status["collect"].text()
    assert "свободно" in tab._status["arrow"].text() and "фокусе" in tab._status["review"].text()
    tab._apply("collect", "k")                              # одиночная клавиша — предупреждение, что игра её не получит
    assert "не получит" in tab._status["collect"].text()


if __name__ == "__main__":
    sys.exit(pytest.main([__file__, "-q"]))
