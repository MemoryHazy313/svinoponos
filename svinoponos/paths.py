"""Где лежат данные приложения и файлы рядом с программой."""
from __future__ import annotations

import os
import sys
from pathlib import Path


APP_FOLDER = "SvinoPonos"


def _root() -> Path:
    if sys.platform == "win32":
        return Path(os.environ.get("LOCALAPPDATA") or Path.home() / "AppData" / "Local")
    return Path(os.environ.get("XDG_DATA_HOME") or Path.home() / ".local" / "share")


def app_dir() -> Path:
    """%LOCALAPPDATA%\\SvinoPonos на Windows, ~/.local/share/SvinoPonos в остальных ОС."""
    override = os.environ.get("SVINOPONOS_HOME")
    if override:
        base = Path(override)
    else:
        base = _root() / APP_FOLDER
    base.mkdir(parents=True, exist_ok=True)
    return base


def profiles_dir() -> Path:
    p = app_dir() / "profiles"
    p.mkdir(parents=True, exist_ok=True)
    return p


def program_dir() -> Path:
    """Папка с программой: рядом с .exe после PyInstaller или корень проекта при запуске из исходников."""
    if getattr(sys, "frozen", False):
        return Path(sys.executable).resolve().parent
    return Path(__file__).resolve().parent.parent


def bundled_dir() -> Path | None:
    """Данные, вшитые в .exe (PyInstaller распаковывает их во временную папку)."""
    base = getattr(sys, "_MEIPASS", None)
    return Path(base) / "data" if base else None


def find_data_file(name: str) -> Path | None:
    """Ищет файл: в папке приложения (обновлённая база), рядом с программой, затем вшитый в .exe."""
    for folder in (app_dir(), program_dir(), program_dir() / "data", Path.cwd(), bundled_dir()):
        if folder is None:
            continue
        candidate = folder / name
        if candidate.is_file():
            return candidate
    return None


def map_tiles_write_dir() -> Path:
    """Сюда «Обновить точки и карту» складывает скачанные тайлы."""
    return app_dir() / "map"


def _count_tiles(d: Path | None) -> int:
    try:
        return len(list(d.glob("*_*.webp"))) + len(list(d.glob("*_*.png"))) + len(list(d.glob("*_*.jpg"))) if d else 0
    except OSError:
        return 0


def map_tiles_dir() -> Path:
    """Откуда читать карту: скачанная версия в папке приложения, если она полная, иначе карта, вшитая в .exe.
    Так программа работает без интернета и там, где сайты-источники недоступны."""
    mine = map_tiles_write_dir()
    if _count_tiles(mine) >= 24:
        return mine
    for base in (bundled_dir(), program_dir() / "data"):
        if base is not None and _count_tiles(base / "map") >= 24:
            return base / "map"
    return mine
