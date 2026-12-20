"""Минимум WinAPI через ctypes: активное окно игры, его клиентская область, глобальные хоткеи.

Только чтение информации об окнах. Никаких OpenProcess/ReadProcessMemory и инъекций.
Вне Windows все функции безопасно возвращают «окна нет», чтобы интерфейс можно было
запускать и тестировать где угодно.
"""
from __future__ import annotations

import logging
import sys
import threading
from dataclasses import dataclass

log = logging.getLogger("svinoponos.winapi")
IS_WINDOWS = sys.platform == "win32"

MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN, MOD_NOREPEAT = 0x1, 0x2, 0x4, 0x8, 0x4000
WM_HOTKEY = 0x0312

if IS_WINDOWS:
    import ctypes
    from ctypes import wintypes

    user32 = ctypes.WinDLL("user32", use_last_error=True)
    kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
    user32.GetForegroundWindow.restype = wintypes.HWND
    user32.GetWindowThreadProcessId.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.DWORD)]
    user32.GetClientRect.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.RECT)]
    user32.ClientToScreen.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.POINT)]
    user32.RegisterHotKey.argtypes = [wintypes.HWND, ctypes.c_int, wintypes.UINT, wintypes.UINT]
    user32.UnregisterHotKey.argtypes = [wintypes.HWND, ctypes.c_int]
    user32.GetMessageW.argtypes = [ctypes.POINTER(wintypes.MSG), wintypes.HWND, wintypes.UINT, wintypes.UINT]
    user32.GetMessageW.restype = wintypes.BOOL
    user32.GetAsyncKeyState.argtypes = [ctypes.c_int]
    user32.GetAsyncKeyState.restype = ctypes.c_short
    user32.PostThreadMessageW.argtypes = [wintypes.DWORD, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM]
    kernel32.GetCurrentThreadId.restype = wintypes.DWORD
    kernel32.OpenProcess.restype = wintypes.HANDLE
    kernel32.QueryFullProcessImageNameW.argtypes = [wintypes.HANDLE, wintypes.DWORD,
                                                     wintypes.LPWSTR, ctypes.POINTER(wintypes.DWORD)]
    PROCESS_QUERY_LIMITED_INFORMATION = 0x1000  # только имя процесса, без доступа к памяти


@dataclass
class GameWindow:
    hwnd: int
    x: int
    y: int
    w: int
    h: int


def _process_name(pid: int) -> str:
    h = kernel32.OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, False, pid)
    if not h:
        return ""
    try:
        buf = ctypes.create_unicode_buffer(1024)
        size = wintypes.DWORD(len(buf))
        if kernel32.QueryFullProcessImageNameW(h, 0, buf, ctypes.byref(size)):
            name = buf.value.rsplit("\\", 1)[-1]
            return name[:-4] if name.lower().endswith(".exe") else name
        return ""
    finally:
        kernel32.CloseHandle(h)


def foreground_game_window(process_name: str) -> GameWindow | None:
    """Окно игры, если оно сейчас активно; иначе None (тогда чтение экрана ставится на паузу)."""
    if not IS_WINDOWS:
        return None
    hwnd = user32.GetForegroundWindow()
    if not hwnd:
        return None
    pid = wintypes.DWORD()
    user32.GetWindowThreadProcessId(hwnd, ctypes.byref(pid))
    if _process_name(pid.value).lower() != process_name.lower():
        return None
    rect = wintypes.RECT()
    if not user32.GetClientRect(hwnd, ctypes.byref(rect)):
        return None
    pt = wintypes.POINT(0, 0)
    user32.ClientToScreen(hwnd, ctypes.byref(pt))
    w, h = rect.right - rect.left, rect.bottom - rect.top
    if h < 400 or w < 600:   # свёрнуто или служебное окно
        return None
    return GameWindow(int(hwnd), pt.x, pt.y, w, h)


def set_dpi_awareness() -> None:
    """Физические пиксели для mss и GetClientRect при масштабе 125%/150%."""
    if not IS_WINDOWS:
        return
    try:
        ctypes.windll.shcore.SetProcessDpiAwareness(2)
    except Exception:  # noqa: BLE001
        try:
            user32.SetProcessDPIAware()
        except Exception:  # noqa: BLE001
            pass


# ---------------------------------------------------------------- хоткеи

_VK = {f"F{i}": 0x6F + i for i in range(1, 25)}
_VK.update({chr(c): c for c in range(ord("A"), ord("Z") + 1)})
_VK.update({str(d): 0x30 + d for d in range(10)})
_VK.update({"SPACE": 0x20, "INSERT": 0x2D, "DELETE": 0x2E, "HOME": 0x24, "END": 0x23,
            "PAGEUP": 0x21, "PAGEDOWN": 0x22, "TAB": 0x09, "ENTER": 0x0D, "BACKSPACE": 0x08, "ESCAPE": 0x1B,
            "LEFT": 0x25, "UP": 0x26, "RIGHT": 0x27, "DOWN": 0x28,
            "`": 0xC0, "-": 0xBD, "=": 0xBB, "[": 0xDB, "]": 0xDD, ";": 0xBA, "'": 0xDE,
            ",": 0xBC, ".": 0xBE, "/": 0xBF, "\\": 0xDC})
_VK.update({f"NUM{d}": 0x60 + d for d in range(10)})
_VK.update({"PAUSE": 0x13, "SCROLLLOCK": 0x91, "PRINTSCREEN": 0x2C})
# Кнопки мыши. RegisterHotKey их не умеет, поэтому они (и клавиши, которые заняты другой программой)
# отслеживаются опросом GetAsyncKeyState: это обычный запрос состояния, без перехватчиков (hook) и без
# доступа к игре. Клик при этом доходит до игры как обычно.
VK_MOUSE = {"MOUSE4": 0x05, "MOUSE5": 0x06, "MOUSEMIDDLE": 0x04}
_VK.update(VK_MOUSE)
_MODS = {"CTRL": MOD_CONTROL, "CONTROL": MOD_CONTROL, "ALT": MOD_ALT, "SHIFT": MOD_SHIFT, "WIN": MOD_WIN}


def parse_hotkey(text: str) -> tuple[int, int]:
    """'Ctrl+Alt+F8' -> (модификаторы, виртуальный код)."""
    mods, vk = MOD_NOREPEAT, None
    for part in [p.strip().upper() for p in text.split("+") if p.strip()]:
        if part in _MODS:
            mods |= _MODS[part]
        elif part in _VK:
            vk = _VK[part]
        else:
            raise ValueError(f"Неизвестная клавиша {part!r} в {text!r}")
    if vk is None:
        raise ValueError(f"В {text!r} нет основной клавиши")
    return mods, vk


def is_mouse_hotkey(text: str) -> bool:
    return any(p.strip().upper() in VK_MOUSE for p in (text or "").split("+"))


def combo_active(mods: int, vk: int, down) -> bool:
    """Сочетание нажато прямо сейчас: основная клавиша и ровно те модификаторы, что заданы.
    down(vk) -> bool говорит, нажата ли клавиша (в тестах подставляется своя)."""
    if not down(vk):
        return False
    want = ((MOD_CONTROL, (0x11,)), (MOD_ALT, (0x12,)), (MOD_SHIFT, (0x10,)), (MOD_WIN, (0x5B, 0x5C)))
    return all(bool(mods & bit) == any(down(k) for k in keys) for bit, keys in want)


def _async_down(vk: int) -> bool:
    return bool(user32.GetAsyncKeyState(vk) & 0x8000)


def probe_hotkey(text: str) -> bool:
    """Свободно ли сочетание в системе: занимаем и тут же отпускаем (в этом же потоке, как требует Windows)."""
    if not IS_WINDOWS:
        return False
    try:
        mods, vk = parse_hotkey(text)
    except ValueError:
        return False
    if is_mouse_hotkey(text):
        return True
    if not user32.RegisterHotKey(None, 0xBFFF, mods, vk):
        return False
    user32.UnregisterHotKey(None, 0xBFFF)
    return True


def keep_topmost(hwnd: int) -> None:
    """Поднять окно наложения над игрой, не забирая фокус (окно без рамки иногда перекрывает «поверх всех»)."""
    if not IS_WINDOWS or not hwnd:
        return
    HWND_TOPMOST = -1
    SWP_NOSIZE, SWP_NOMOVE, SWP_NOACTIVATE, SWP_SHOWWINDOW = 0x1, 0x2, 0x10, 0x40
    user32.SetWindowPos(wintypes.HWND(hwnd), wintypes.HWND(HWND_TOPMOST), 0, 0, 0, 0,
                        SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE | SWP_SHOWWINDOW)


def lower_process_priority() -> None:
    """Ниже обычного: когда процессору тесно, кадры достаются игре, а не программе-помощнику."""
    if not IS_WINDOWS:
        return
    try:
        BELOW_NORMAL_PRIORITY_CLASS = 0x4000
        kernel32 = ctypes.windll.kernel32
        kernel32.GetCurrentProcess.restype = wintypes.HANDLE
        kernel32.SetPriorityClass(kernel32.GetCurrentProcess(), BELOW_NORMAL_PRIORITY_CLASS)
    except Exception:  # noqa: BLE001
        pass


def lower_thread_priority(level: int = -1) -> None:
    """Приоритет текущего потока: -1 ниже обычного, -2 низкий, -15 фоновый. Фоновые потоки (распознавание,
    расчёт маршрута) уступают процессор игре даже внутри нашего процесса."""
    if not IS_WINDOWS:
        return
    try:
        kernel32 = ctypes.windll.kernel32
        kernel32.GetCurrentThread.restype = wintypes.HANDLE
        kernel32.SetThreadPriority(kernel32.GetCurrentThread(), int(level))
    except Exception:  # noqa: BLE001
        pass


def exclude_from_capture(hwnd: int) -> bool:
    """Окно не попадает в снимки экрана (Windows 10 2004+). Иначе программа видела бы на мини-карте
    собственное полупрозрачное наложение и сбивала бы привязку."""
    if not IS_WINDOWS or not hwnd:
        return False
    WDA_EXCLUDEFROMCAPTURE = 0x11
    try:
        return bool(user32.SetWindowDisplayAffinity(wintypes.HWND(hwnd), wintypes.DWORD(WDA_EXCLUDEFROMCAPTURE)))
    except Exception:  # noqa: BLE001
        return False


class HotkeyListener:
    """Глобальные хоткеи в отдельном потоке со своей очередью сообщений Windows.

    Окна Qt не трогаем (переопределение nativeEvent в PyQt6 на Windows приводит к падениям):
    RegisterHotKey(NULL, …) присылает WM_HOTKEY в очередь этого потока, GetMessageW её читает.
    callback(hotkey_id) вызывается из этого потока — передавайте в Qt через сигнал.
    """

    def __init__(self, hotkeys: dict[int, str], callback):
        import threading
        self.hotkeys = hotkeys
        self.callback = callback
        self.failed: list[str] = []
        self.failed_ids: list[int] = []        # какие команды не удалось принять вообще (неверная запись)
        self.polled_ids: list[int] = []        # кнопки мыши и занятые другой программой клавиши: следим опросом
        self._poll: dict[int, tuple[int, int]] = {}
        self._stop_poll = threading.Event()
        self._poll_thread = None
        self._tid = None
        self._ready = threading.Event()
        self._thread = threading.Thread(target=self._run, name="hotkeys", daemon=True)

    def start(self) -> list[str]:
        """Запускает поток; возвращает список клавиш, которые занять не удалось."""
        if not IS_WINDOWS:
            return list(self.hotkeys.values())
        self._thread.start()
        self._ready.wait(2.0)
        return self.failed

    def _run(self):
        self._tid = kernel32.GetCurrentThreadId()
        registered = []
        for hk_id, text in self.hotkeys.items():
            try:
                mods, vk = parse_hotkey(text)
            except ValueError as exc:
                log.warning("%s", exc)
                self.failed.append(text)
                self.failed_ids.append(hk_id)
                continue
            if is_mouse_hotkey(text):
                self._poll[hk_id] = (mods, vk)
                self.polled_ids.append(hk_id)
            elif user32.RegisterHotKey(None, hk_id, mods, vk):
                registered.append(hk_id)
            else:
                log.info("%s уже занято другой программой: слежу за ней опросом", text)
                self._poll[hk_id] = (mods, vk)
                self.polled_ids.append(hk_id)
        if self._poll:
            self._poll_thread = threading.Thread(target=self._poll_loop, name="hotkeys-poll", daemon=True)
            self._poll_thread.start()
        self._ready.set()
        msg = wintypes.MSG()
        try:
            while user32.GetMessageW(ctypes.byref(msg), None, 0, 0) > 0:
                if msg.message == WM_HOTKEY:
                    try:
                        self.callback(int(msg.wParam))
                    except Exception:  # noqa: BLE001
                        log.exception("Ошибка обработчика хоткея")
        finally:
            for hk_id in registered:
                user32.UnregisterHotKey(None, hk_id)

    def _poll_loop(self):
        import time
        was = {hk_id: False for hk_id in self._poll}
        while not self._stop_poll.wait(0.012):
            for hk_id, (mods, vk) in self._poll.items():
                now = combo_active(mods, vk, _async_down)
                if now and not was[hk_id]:
                    try:
                        self.callback(hk_id)
                    except Exception:  # noqa: BLE001
                        log.exception("Ошибка обработчика хоткея")
                was[hk_id] = now

    def stop(self):
        self._stop_poll.set()
        if self._poll_thread is not None:
            self._poll_thread.join(1.0)
        if IS_WINDOWS and self._tid:
            user32.PostThreadMessageW(self._tid, 0x0012, 0, 0)   # WM_QUIT
            self._thread.join(1.0)    # дождаться, пока клавиши освободятся: сразу после стопа их регистрируют заново
            self._thread.join(2.0)
            self._tid = None
