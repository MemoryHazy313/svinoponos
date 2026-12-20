"""Фоновое чтение экрана тремя независимыми потоками, чтобы ничто не ждало друг друга:

  • позиция (этот поток): мини-карта → курс по кольцу каждый кадр (2 мс) + привязка по улицам, когда картинка
    изменилась (стоишь на месте — привязка почти не работает и не грузит процессор);
  • награды: дешёвое сравнение кадров ~12 раз в секунду, OCR только по новой строке уведомления;
  • UID: раз в пару секунд.
Когда окно игры не активно — пауза. Кадры живут только в памяти.
"""
from __future__ import annotations

import logging
import threading
import time
import traceback
from concurrent.futures import Future, ThreadPoolExecutor

import numpy as np
from PyQt6.QtCore import QThread, pyqtSignal

from . import GAME_PROCESS
from .capture import ScreenGrabber
from .collect import ChangeGate, reward_lines
from .config import Config, Region
from .locator import MinimapLocator
from .navigation import PlayerPose, shortest_turn
from .ocr import OcrUnavailable, UidReader
from . import perf
from .perf import STATS
from .winapi import IS_WINDOWS, foreground_game_window, lower_thread_priority

log = logging.getLogger("svinoponos.worker")

REWARD_PERIOD = 0.10        # как часто смотрим на область уведомлений
IDLE_PERIOD = 0.12          # частота кадров мини-карты, когда на экране ничего не меняется
IDLE_AFTER = 0.6            # через сколько секунд без изменений переходим на редкий режим
MAP_TRIES = 4               # сколько раз пробуем взять позицию с экрана карты за одно открытие
MAP_RETRY_PERIOD = 0.8
HIDDEN_GRACE = 1.5          # мини-карты нет дольше этого — это карта/меню, награды не ждём
SIGNATURE_SIZE = 48         # миниатюра мини-карты для проверки «картинка изменилась»
MOVED_DIFF = 2.0            # средняя разница яркости миниатюр, после которой запускаем привязку
FIX_MAX_AGE = 1.0           # но не реже раза в секунду
RETRY_AFTER_MISS = 0.25     # пауза между попытками привязки, когда улиц не видно


class ScreenWorker(QThread):
    state_changed = pyqtSignal(str, str)      # код состояния, текст для пользователя
    uid_found = pyqtSignal(str)
    pose_found = pyqtSignal(object)           # PlayerPose
    game_focus = pyqtSignal(bool, object)     # активна ли игра, GameWindow
    reward_seen = pyqtSignal(list)            # строки уведомлений о наградах
    heading_found = pyqtSignal(float)         # курс по кольцу мини-карты (между привязками и в помещениях)
    minimap_visible = pyqtSignal(bool)        # есть ли мини-карта на экране (нет — открыта карта или меню)

    def __init__(self, config: Config, locator: MinimapLocator, parent=None):
        super().__init__(parent)
        self.config = config
        self.locator = locator
        self._running = True
        self.track_position = True
        self.read_uid = True
        self.watch_rewards = False   # не используется: награды читаются всегда (оставлено для совместимости)
        self._win = None             # последнее окно игры (None — не в фокусе); читают соседние потоки
        self._ocr_dead = False
        self._last_state: tuple[str, str] = ("", "")
        self._last_state_at = 0.0
        self.hud_hidden = False      # мини-карта скрыта дольше HIDDEN_GRACE (карта, меню, диалог)
        self.reward_timing = (0.0, 0.0)   # (момент обнаружения уведомления, момент готовности OCR), monotonic

    def stop(self) -> None:
        self._running = False
        self.wait(4000)

    def _state(self, code: str, text: str) -> None:
        """Состояние в интерфейс: только при изменении или раз в полсекунды — не заваливаем очередь сигналов."""
        now = time.monotonic()
        if (code, text) != self._last_state or now - self._last_state_at > 0.5:
            self._last_state, self._last_state_at = (code, text), now
            self.state_changed.emit(code, text)

    # ------------------------------------------------------------------ поток UID
    def _uid_loop(self) -> None:
        lower_thread_priority(-1)
        _limit_cv()
        grabber = ScreenGrabber()                 # mss привязан к потоку — свой экземпляр в каждом
        reader = UidReader(threads=1)             # читается редко и не срочно — одного потока достаточно
        pool = ThreadPoolExecutor(max_workers=1, thread_name_prefix="uid-ocr",
                                  initializer=lower_thread_priority, initargs=(-2,))
        pending: Future | None = None
        candidate, streak, last_at = None, 0, 0.0
        need = int(self.config.data["ocr"].get("uid_confirmations", 2))
        interval = self.config.data["capture"].get("uid_interval_ms", 2000) / 1000
        try:
            while self._running:
                win = self._win
                if win is None or not self.read_uid or self._ocr_dead:
                    time.sleep(0.3)
                    continue
                if pending is not None and pending.done():
                    try:
                        uid = pending.result()
                        if uid and uid == candidate:
                            streak += 1
                        else:
                            candidate, streak = uid, (1 if uid else 0)
                        if uid and streak == need:
                            self.uid_found.emit(uid)
                        if not uid:
                            self.state_changed.emit("no_uid", "UID не читается — проверьте область в «Калибровке»")
                    except OcrUnavailable as exc:
                        self._ocr_dead = True
                        self.state_changed.emit("ocr_error", str(exc))
                    except Exception as exc:  # noqa: BLE001
                        log.error("Ошибка чтения UID: %s\n%s", exc, traceback.format_exc())
                        self.state_changed.emit("ocr_error", f"Ошибка OCR: {type(exc).__name__}: {exc}")
                    pending = None
                every = interval if streak < need else max(interval, 20.0)   # профиль найден — перепроверяем редко
                if pending is None and time.monotonic() - last_at >= every:
                    last_at = time.monotonic()
                    pending = pool.submit(_timed, "UID·OCR", reader.read_uid, grabber.grab(self.config.region("uid"), win))
                time.sleep(0.1)
        finally:
            pool.shutdown(wait=False, cancel_futures=True)
            grabber.close()

    # ------------------------------------------------------------------ поток наград
    def _reward_loop(self) -> None:
        lower_thread_priority(-1)
        _limit_cv()
        grabber = ScreenGrabber()
        reader = UidReader(threads=perf.PROFILE.ort_threads)   # свой движок: потоки OCR не делят один экземпляр
        noisy: dict[tuple[int, int], list] = {}    # (область, полоса) → [ошибки подряд, до какого момента молчим]
        pending_key = None
        pool = ThreadPoolExecutor(max_workers=1, thread_name_prefix="reward-ocr",
                                  initializer=lower_thread_priority, initargs=(-2,))
        gate = ChangeGate()
        pending: Future | None = None
        queued = None                              # самое свежее изменение, пока OCR занят
        turn = -1
        quiet_until = 0.0                          # после пустого OCR пару сотен мс не запускаем новый
        try:
            while self._running:
                t0 = time.monotonic()
                win = self._win
                ac = self.config.data.get("autocollect", {})
                if win is None or not ac.get("enabled", True) or self._ocr_dead or self.hud_hidden:
                    gate.reset()
                    time.sleep(0.3)
                    continue
                if pending is not None and pending.done():
                    try:
                        lines, t_det, t_ocr = pending.result()
                        log.info("Награды: OCR %d мс → %s", (t_ocr - t_det) * 1000, lines or "нет строк-наград")
                        # доля времени, которую OCR может занимать, ограничена: после чтения — пауза пропорционально его длительности
                        quiet_until = max(quiet_until, time.monotonic() + perf.PROFILE.ocr_gap * (t_ocr - t_det))
                        if not lines:
                            quiet_until = time.monotonic() + 0.6
                            st = noisy.setdefault(pending_key, [0, 0.0])
                            st[0] += 1
                            if st[0] >= 2:      # эта полоса дважды дала пустое чтение — там мигает интерфейс, а не награды
                                st[1] = time.monotonic() + 12.0
                        else:
                            noisy.pop(pending_key, None)
                        STATS.add("награды·OCR", (t_ocr - t_det) * 1000)
                        if lines:
                            self.reward_timing = (t_det, t_ocr)
                            self.reward_seen.emit(lines)
                    except Exception as exc:  # noqa: BLE001
                        log.warning("Ошибка чтения наград: %s", exc)
                    pending = None
                regions = ac.get("regions", [])
                if not regions:
                    time.sleep(0.3)
                    continue
                turn = (turn + 1) % len(regions)      # области опрашиваются по очереди: каждая ~5 раз в секунду
                for i, r in [(turn, regions[turn])]:
                    try:
                        tg = time.perf_counter()
                        frame = grabber.grab(Region(r["x"], r["y"], r["w"], r["h"]), win)
                        STATS.add("награды·захват", (time.perf_counter() - tg) * 1000)
                    except Exception as exc:  # noqa: BLE001
                        log.debug("Захват наград: %s", exc)
                        continue
                    box = gate.check(i, frame)
                    if box is not None and time.monotonic() >= quiet_until:
                        x0, y0, x1, y1 = box
                        key = (i, int((y0 + y1) // 2) // 48)
                        if noisy.get(key, [0, 0.0])[1] > time.monotonic():
                            STATS.count("награды·шум-пропуск")
                        else:
                            queued = (time.monotonic(), frame[y0:y1, x0:x1].copy(), key)
                if queued is not None and pending is None:
                    pending = pool.submit(_read_rewards, reader, queued[1], queued[0])
                    pending_key = queued[2]
                    queued = None
                time.sleep(max(0.0, REWARD_PERIOD * perf.GOV.scale - (time.monotonic() - t0)))
        finally:
            pool.shutdown(wait=False, cancel_futures=True)
            grabber.close()

    # ------------------------------------------------------------------ основной поток: позиция
    def run(self) -> None:
        if not IS_WINDOWS:
            self.state_changed.emit("unsupported", "Чтение экрана работает только в Windows")
            return
        import cv2
        cv2.setNumThreads(perf.PROFILE.cv_threads)   # OpenCV по умолчанию занимает все ядра
        lower_thread_priority(-1)
        try:
            cv2.ocl.setUseOpenCL(False)      # OpenCL поднимает видеокарту и конкурирует с игрой за неё
        except Exception:  # noqa: BLE001
            pass
        if not self.locator.ready and not self.locator.prepare():
            self.state_changed.emit("no_map", self.locator.error or "Эталонная карта не готова")

        from .compass import RingCompass, default_data_file
        compass = RingCompass(default_data_file())
        if not compass.ready:
            log.warning("Шаблоны компаса не найдены — курс в помещениях не определяется")

        helpers = [threading.Thread(target=self._uid_loop, name="uid-loop", daemon=True),
                   threading.Thread(target=self._reward_loop, name="reward-loop", daemon=True)]
        for t in helpers:
            t.start()

        grabber = ScreenGrabber()
        map_pool = ThreadPoolExecutor(max_workers=1, thread_name_prefix="fullmap")
        map_pending: Future | None = None
        map_last_at = 0.0
        map_done = False                     # позиция с экрана карты берётся один раз за открытие карты
        map_prev = None
        map_tries = 0
        hidden_since = None
        last_activity = 0.0
        last_heading_seen = None
        mm_visible = None
        focused = None
        last_fix_at = 0.0                    # когда последний раз запускали привязку по улицам
        last_fix_ok = False
        last_sig = None
        last_fix_heading = None
        sig_mask = None
        cap = self.config.data["capture"]
        base_period = max(0.016, cap.get("interval_ms", 40) / 1000)
        try:
            while self._running:
                t0 = time.monotonic()
                win = foreground_game_window(GAME_PROCESS)
                self._win = win
                if (win is not None) != focused:
                    focused = win is not None
                    self.game_focus.emit(focused, win)
                    if not focused:
                        self._state("paused", "Пауза: окно игры не активно")
                        self.locator.reset()
                        compass.reset()
                        mm_visible = None
                        hidden_since = None
                        self.hud_hidden = False
                if not focused or not self.track_position or not self.locator.ready:
                    time.sleep(0.3 if not focused else 0.1)
                    continue
                try:
                    ui_scale = min(win.w / 1920, win.h / 1080)
                    region, gx, gy, gr = self.config.minimap_capture()
                    g = self.locator.geometry
                    g.cx, g.cy, g.radius = gx, gy, gr
                    tg = time.perf_counter()
                    shot = grabber.grab(region, win)
                    STATS.add("мини-карта·захват", (time.perf_counter() - tg) * 1000)
                    gray = cv2.cvtColor(shot, cv2.COLOR_RGB2GRAY)
                    cxp, cyp = gx * ui_scale, gy * ui_scale

                    tc = time.perf_counter()
                    reading = compass.read(gray, cxp, cyp, ui_scale) if compass.ready else None
                    STATS.add("компас", (time.perf_counter() - tc) * 1000)
                    visible = True if reading is None else reading.visible
                    if visible != mm_visible:
                        mm_visible = visible
                        self.minimap_visible.emit(visible)
                        if visible:
                            map_done, map_prev, map_tries = False, None, 0
                            last_sig = None
                            hidden_since = None
                            self.hud_hidden = False
                        else:
                            hidden_since = time.monotonic()
                    if not visible and hidden_since is not None and time.monotonic() - hidden_since > HIDDEN_GRACE:
                        self.hud_hidden = True

                    if visible:
                        heading = reading.heading if reading is not None else None
                        # миниатюра круга (без центра с персонажем): картинка поменялась → нужна привязка
                        if sig_mask is None or sig_mask.shape != (SIGNATURE_SIZE, SIGNATURE_SIZE):
                            sig_mask = np.zeros((SIGNATURE_SIZE, SIGNATURE_SIZE), np.uint8)
                            c = SIGNATURE_SIZE // 2
                            cv2.circle(sig_mask, (c, c), int(c * 0.95), 1, -1)
                            cv2.circle(sig_mask, (c, c), int(c * 0.28), 0, -1)
                        x0 = int(round(cxp - gr * ui_scale))
                        y0 = int(round(cyp - gr * ui_scale))
                        side = int(round(2 * gr * ui_scale))
                        sig = cv2.resize(gray[max(0, y0):y0 + side, max(0, x0):x0 + side],
                                         (SIGNATURE_SIZE, SIGNATURE_SIZE), interpolation=cv2.INTER_AREA)
                        changed = (last_sig is None or
                                   float(np.abs(sig.astype(np.int16) - last_sig.astype(np.int16))[sig_mask > 0].mean())
                                   > MOVED_DIFF)
                        now = time.monotonic()
                        if changed or (heading is not None and (last_heading_seen is None or
                                       abs(shortest_turn(last_heading_seen, heading)) > 0.6)):
                            last_activity = now
                        if heading is not None:
                            last_heading_seen = heading
                        due = changed or now - last_fix_at >= FIX_MAX_AGE
                        if not last_fix_ok and now - last_fix_at < RETRY_AFTER_MISS:
                            due = False
                        res = None
                        if due:
                            last_fix_at = now
                            tl = time.perf_counter()
                            c0 = time.process_time()
                            res = self.locator.locate(shot, None, ui_scale)
                            STATS.add("привязка·cpu", (time.process_time() - c0) * 1000)
                            STATS.add("привязка", (time.perf_counter() - tl) * 1000)
                            last_fix_ok = res.pose is not None
                            last_sig = sig
                        if res is not None and res.pose is not None:
                            compass.note_heading(res.pose.heading)
                            self.pose_found.emit(res.pose)
                            self._state("tracking", res.status)
                        else:
                            if heading is not None:
                                self.heading_found.emit(float(heading))
                            if res is not None:
                                self._state("no_pose", f"{res.status} · улиц не видно, курс по компасу")
                    else:
                        # мини-карты нет: возможно, открыт экран карты — он даёт точную позицию
                        if map_pending is not None and map_pending.done():
                            try:
                                fix = map_pending.result()
                            except Exception as exc:  # noqa: BLE001
                                log.warning("Экран карты: %s", exc)
                                fix = None
                            map_pending = None
                            if fix is not None and not map_done:
                                if map_prev is not None and abs(fix[0] - map_prev[0]) + abs(fix[1] - map_prev[1]) < 25:
                                    pose = PlayerPose(fix[0], fix[1], compass._last_heading, "surface", "minimap", 0.8)
                                    map_done = True
                                    log.info("Позиция с экрана карты: %.0f, %.0f (совпадений %d)", *fix)
                                    self.pose_found.emit(pose)
                                    self._state("tracking", "Позиция взята с экрана карты")
                                map_prev = fix
                        if (not map_done and map_pending is None and map_tries < MAP_TRIES
                                and time.monotonic() - map_last_at >= MAP_RETRY_PERIOD):
                            map_last_at = time.monotonic()
                            map_tries += 1
                            frame = grabber.grab_window(win)
                            map_pending = map_pool.submit(_timed, "карта·привязка", self.locator.locate_fullmap, frame, ui_scale)
                        if not map_done:
                            self._state("no_pose", "Мини-карты не видно — откройте карту (M), чтобы уточнить позицию")
                        last_activity = 0.0
                except Exception as exc:  # noqa: BLE001
                    log.error("Ошибка мини-карты: %s\n%s", exc, traceback.format_exc())
                    self._state("error", f"Ошибка мини-карты: {exc}")
                    time.sleep(0.5)
                STATS.maybe_report()
                perf.GOV.update()
                idle = time.monotonic() - last_activity > IDLE_AFTER
                period = (IDLE_PERIOD if (idle or not mm_visible) else base_period) * perf.GOV.scale
                time.sleep(max(0.0, period - (time.monotonic() - t0)))
        finally:
            self._running = False
            map_pool.shutdown(wait=False, cancel_futures=True)
            grabber.close()
            for t in helpers:
                t.join(timeout=1.5)


def _limit_cv() -> None:
    try:
        import cv2
        cv2.setNumThreads(perf.PROFILE.cv_threads)
    except Exception:  # noqa: BLE001
        pass


def _timed(name: str, fn, *args):
    """Вызов с замером процессорного времени (всех потоков процесса за время вызова) для журнала perf."""
    c0, t0 = time.process_time(), time.perf_counter()
    try:
        return fn(*args)
    finally:
        STATS.add(name + "·cpu", (time.process_time() - c0) * 1000)
        STATS.add(name + "·мс", (time.perf_counter() - t0) * 1000)


def _read_rewards(reader: UidReader, frame, t_detect: float):
    """OCR области уведомления; возвращает (строки-награды, момент обнаружения, момент готовности)."""
    import cv2
    lines: list[str] = []
    for f in [frame]:
        # полоса дополняется чёрным до квадрата: детектор текста не растягивает её (быстро) и видит строку целиком
        h, w = f.shape[:2]
        side = max(h, w) + 48
        top = (side - h) // 2
        f = cv2.copyMakeBorder(f, top, side - h - top, 24, side - w - 24, cv2.BORDER_CONSTANT, value=(0, 0, 0))
        c0 = time.process_time()
        lines += reader.read_lines(f)
        STATS.add("награды·OCR·cpu", (time.process_time() - c0) * 1000)
    out = reward_lines(lines)
    if not out and lines:
        log.info("Награды: OCR сырой текст (не награда): %s", lines[:6])
    return out, t_detect, time.monotonic()
