"""Захват выбранных областей экрана. Кадры живут только в памяти и на диск не пишутся."""
from __future__ import annotations

import logging

import numpy as np

from .config import Region
from .winapi import GameWindow

log = logging.getLogger("svinoponos.capture")


class ScreenGrabber:
    def __init__(self):
        self._sct = None

    def _mss(self):
        if self._sct is None:
            import mss  # импорт здесь: mss нужен только при включённом «Авто»
            self._sct = mss.mss()
        return self._sct

    def grab(self, region: Region, win: GameWindow) -> np.ndarray:
        """Возвращает RGB-массив (h, w, 3) области, пересчитанной под размер окна игры."""
        x, y, w, h = region.scaled(win.x, win.y, win.w, win.h)
        shot = self._mss().grab({"left": x, "top": y, "width": w, "height": h})
        arr = np.frombuffer(shot.bgra, dtype=np.uint8).reshape(shot.height, shot.width, 4)
        return arr[:, :, 2::-1].copy()   # BGRA -> RGB

    def grab_window(self, win: GameWindow) -> np.ndarray:
        shot = self._mss().grab({"left": win.x, "top": win.y, "width": win.w, "height": win.h})
        arr = np.frombuffer(shot.bgra, dtype=np.uint8).reshape(shot.height, shot.width, 4)
        return arr[:, :, 2::-1].copy()

    def close(self) -> None:
        if self._sct is not None:
            self._sct.close()
            self._sct = None
