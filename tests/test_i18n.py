"""Английский интерфейс: в окне, вкладках и диалогах не остаётся русских строк (кроме названия языка).
Сценарий идёт в отдельном процессе: он подменяет методы Qt, а остальным тестам нужен русский."""
import os
import subprocess
import sys
from pathlib import Path

SCAN = Path(__file__).resolve().parent / "i18n_scan.py"


def _run(lang):
    env = dict(os.environ, SVINOPONOS_LANG=lang, QT_QPA_PLATFORM="offscreen")
    r = subprocess.run([sys.executable, str(SCAN), lang], capture_output=True, text=True, env=env, timeout=120)
    lines = [ln for ln in r.stdout.splitlines() if ln.startswith("(")]
    return r, lines


def test_english_has_no_russian_left():
    r, left = _run("en")
    assert r.returncode == 0, r.stderr[-800:]
    assert left == [], "\n".join(left)


def test_russian_keeps_russian():
    r, left = _run("ru")
    assert r.returncode == 0, r.stderr[-800:]
    assert any("Карта" in ln or "Сундуки" in ln or "Взято" in ln for ln in left) or len(left) > 10


def test_resolve_and_tr():
    from svinoponos import i18n
    assert i18n.resolve("en") == "en" and i18n.resolve("ru") == "ru"
    assert i18n.tr("Взято") == "Взято"          # в русском режиме строки не меняются
