"""Запуск: python -m svinoponos  (или run.py / SvinoPonos.exe)."""
from __future__ import annotations

import logging
import sys
from logging.handlers import RotatingFileHandler


def selftest(image: str | None) -> int:
    """SvinoPonos.exe --selftest [скриншот.png] — проверка сборки без окна.
    Результат пишется в selftest.txt в папке приложения (в сборке без консоли print не виден)."""
    import time
    from .paths import app_dir, find_data_file, map_tiles_dir
    out = []
    ok = True

    def say(line: str):
        out.append(line)
        print(line)

    data = find_data_file("markers_merged.csv") or find_data_file("markers_cleaned.csv")
    if data:
        from .markers import load_markers
        ms, w = load_markers(data)
        say(f"[OK]   база точек: {data} ({len(ms)} точек)")
    else:
        ok = False
        say("[FAIL] база точек не найдена")
    try:
        import cv2
        cv2.SIFT_create()
        say(f"[OK]   OpenCV {cv2.__version__}, SIFT есть")
    except Exception as exc:  # noqa: BLE001
        ok = False
        say(f"[FAIL] OpenCV: {exc}")
    from .ocr import UidReader
    reader = UidReader()
    try:
        reader._load()
        say("[OK]   rapidocr загружен")
    except Exception as exc:  # noqa: BLE001
        ok = False
        say(f"[FAIL] {exc}")
    tiles = list(map_tiles_dir().glob("*_*.*"))
    say(f"[{'OK' if len(tiles) >= 24 else '--'}]   тайлы карты: {len(tiles)}/24 в {map_tiles_dir()}")
    if image:
        import numpy as np
        from PyQt6.QtGui import QImage
        img = QImage(image).convertToFormat(QImage.Format.Format_RGB888)
        if img.isNull():
            say(f"[FAIL] не открыть {image}")
            ok = False
        else:
            ptr = img.constBits()
            ptr.setsize(img.sizeInBytes())
            arr = np.frombuffer(ptr, np.uint8).reshape(img.height(), img.bytesPerLine())[:, :img.width() * 3]
            arr = arr.reshape(img.height(), img.width(), 3).copy()
            from .config import Config
            cfg = Config()
            x, y, w, h = cfg.region("uid").scaled(0, 0, img.width(), img.height())
            t = time.perf_counter()
            say(f"[{'OK' if reader.read_uid(arr[y:y+h, x:x+w]) else '--'}]   UID на скриншоте: "
                f"{reader.read_uid(arr[y:y+h, x:x+w])} ({(time.perf_counter()-t)*1000:.0f} мс)")
            if len(tiles) >= 24:
                from .locator import MinimapLocator
                loc = MinimapLocator(map_tiles_dir(), cache_dir=app_dir())
                if loc.prepare():
                    reg, gx, gy, gr = cfg.minimap_capture()
                    loc.geometry.cx, loc.geometry.cy, loc.geometry.radius = gx, gy, gr
                    s = min(img.width() / 1920, img.height() / 1080)
                    rx, ry, rw, rh = reg.scaled(0, 0, img.width(), img.height())
                    res = loc.locate(arr[ry:ry+rh, rx:rx+rw], None, s)
                    say(f"[{'OK' if res.pose else '--'}]   позиция: " + (f"{res.pose.x:.0f}, {res.pose.y:.0f}, "
                        f"камера {res.pose.heading:.0f}° ({res.ms:.0f} мс)" if res.pose else res.status))
    (app_dir() / "selftest.txt").write_text("\n".join(out), encoding="utf-8")
    return 0 if ok else 1


def main() -> int:
    if len(sys.argv) > 1 and sys.argv[1] == "--selftest":
        return selftest(sys.argv[2] if len(sys.argv) > 2 else None)
    from .paths import app_dir

    # DPI: Qt 6 сам включает Per-Monitor-V2 — физические пиксели для mss и GetClientRect, свой вызов не нужен
    log_path = app_dir() / "svinoponos.log"
    handlers = [RotatingFileHandler(log_path, maxBytes=1_000_000, backupCount=2, encoding="utf-8")]
    if sys.stderr is not None:          # в сборке --noconsole stderr нет
        handlers.append(logging.StreamHandler())
    logging.basicConfig(level=logging.INFO, format="%(asctime)s %(levelname)s %(name)s: %(message)s", handlers=handlers)
    log = logging.getLogger("svinoponos")
    log.info("Запуск, Python %s, frozen=%s", sys.version.split()[0], getattr(sys, "frozen", False))

    # Падения на уровне Qt/C (без питоновского исключения) — тоже в файл
    import faulthandler
    crash_file = open(app_dir() / "crash.log", "a", encoding="utf-8")  # noqa: SIM115 — живёт до конца процесса
    faulthandler.enable(crash_file)

    # Без своего excepthook PyQt6 при ошибке в обработчике Qt молча завершает процесс
    def excepthook(exc_type, exc, tb):
        import traceback
        text = "".join(traceback.format_exception(exc_type, exc, tb))
        log.error("Необработанная ошибка:\n%s", text)
        try:
            from PyQt6.QtWidgets import QApplication, QMessageBox
            if QApplication.instance() is not None:
                QMessageBox.critical(None, "SvinoPonos — ошибка",
                                     f"{exc_type.__name__}: {exc}\n\nПодробности в {log_path}")
        except Exception:  # noqa: BLE001
            pass

    sys.excepthook = excepthook

    from PyQt6.QtCore import QLockFile
    from PyQt6.QtWidgets import QApplication, QMessageBox

    from . import APP_NAME
    from .config import Config
    from .ui import theme
    from .ui.main_window import MainWindow

    from . import i18n
    config = Config()
    i18n.install(i18n.resolve(config.data.get("language", "auto")))
    app = QApplication(sys.argv)
    app.setApplicationName(APP_NAME)
    from .winapi import lower_process_priority
    lower_process_priority()
    theme.apply(app)
    lock = QLockFile(str(app_dir() / "instance.lock"))
    if not lock.tryLock(100):
        QMessageBox.warning(None, APP_NAME, "SvinoPonos уже запущен. Закройте другую копию.")
        return 1
    log.info("Создаю главное окно")
    app.setWindowIcon(theme.app_icon())
    win = MainWindow(config)
    win.show()
    log.info("Окно показано")
    code = app.exec()
    lock.unlock()
    return code


if __name__ == "__main__":
    sys.exit(main())
