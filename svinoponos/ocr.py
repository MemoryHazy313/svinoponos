"""Чтение UID через rapidocr (ONNX, работает без языковых пакетов Windows).

Основной вариант — `rapidocr_onnxruntime`: модели лежат внутри пакета, сеть не нужна.
Новый `rapidocr` (2.x) используется только если первого нет; он может скачать модели при первом запуске.
Если ни один не установлен, причина отказа явно пишется в лог и показывается в интерфейсе.
"""
from __future__ import annotations

import logging
import re
import threading

import numpy as np

log = logging.getLogger("svinoponos.ocr")

UID_RE = re.compile(r"(?<![0-9])([0-9]{10})(?![0-9])")
# частые ошибки распознавания цифр
_DIGIT_FIX = str.maketrans({"O": "0", "o": "0", "О": "0", "о": "0", "D": "0", "I": "1", "l": "1", "|": "1",
                            "і": "1", "S": "5", "B": "8", "З": "3", "Б": "6", "g": "9", "q": "9"})


_ORT_THREADS = 2
_ort_patched = False
_LOAD_LOCK = threading.Lock()


def limit_onnx_threads(intra: int = 2) -> None:
    """ONNX Runtime по умолчанию берёт все ядра и крутит рабочие потоки вхолостую (spinning) —
    у распознавания это 6–8 ядер на сотни миллисекунд, и игра теряет кадры. Подменяем создание сессии:
    потоков столько, сколько нужно читателю (задаётся перед созданием движка), без холостого ожидания.
    Подмена на уровне onnxruntime.InferenceSession работает независимо от того, где rapidocr создаёт сессию."""
    global _ORT_THREADS, _ort_patched
    _ORT_THREADS = max(1, int(intra))
    if _ort_patched:
        return
    try:
        import onnxruntime as ort
    except Exception:  # noqa: BLE001
        return
    orig = ort.InferenceSession.__init__

    def patched(self, path_or_bytes, sess_options=None, providers=None, provider_options=None, **kw):
        try:
            if sess_options is None:
                sess_options = ort.SessionOptions()
            sess_options.intra_op_num_threads = _ORT_THREADS
            sess_options.inter_op_num_threads = 1
            try:
                sess_options.add_session_config_entry("session.intra_op.allow_spinning", "0")
                sess_options.add_session_config_entry("session.inter_op.allow_spinning", "0")
            except Exception:  # noqa: BLE001
                pass
        except Exception:  # noqa: BLE001
            pass
        orig(self, path_or_bytes, sess_options, providers, provider_options, **kw)

    ort.InferenceSession.__init__ = patched
    _ort_patched = True


class OcrUnavailable(RuntimeError):
    pass


class UidReader:
    def __init__(self, threads: int = 2):
        self._engine = None
        self.threads = threads
        self.error: str | None = None

    def _load(self):
        if self._engine is not None:
            return self._engine
        errors = []
        with _LOAD_LOCK:
            limit_onnx_threads(self.threads)
            return self._create(errors)

    def _create(self, errors):
        try:
            from rapidocr_onnxruntime import RapidOCR  # rapidocr_onnxruntime 1.x
            self._engine = ("v1", RapidOCR())
            return self._engine
        except Exception as exc:  # noqa: BLE001
            errors.append(f"rapidocr_onnxruntime: {type(exc).__name__}: {exc}")
        try:
            from rapidocr import RapidOCR  # rapidocr >= 2
            self._engine = ("v2", RapidOCR())
            return self._engine
        except Exception as exc:  # noqa: BLE001
            errors.append(f"rapidocr: {type(exc).__name__}: {exc}")
        self.error = "OCR недоступен. " + " | ".join(errors) + \
            "  →  установите: python -m pip install rapidocr_onnxruntime"
        log.error(self.error)
        raise OcrUnavailable(self.error)

    def read_lines(self, rgb: np.ndarray) -> list[str]:
        kind, engine = self._load()
        img = _prepare(rgb)
        if kind == "v2":
            res = engine(img)
            return [str(t) for t in (getattr(res, "txts", None) or [])]
        result, _ = engine(img)
        return [r[1] for r in (result or [])]

    def read_text(self, rgb: np.ndarray) -> str:
        return " ".join(self.read_lines(rgb))

    def read_uid(self, rgb: np.ndarray) -> str | None:
        return parse_uid(self.read_text(rgb))


def parse_uid(text: str) -> str | None:
    # сначала после метки «UID», затем где угодно; пробел внутри числа допускаем только если иначе не находится
    tail = re.split(r"(?i)u\W?[il1|]\W?d", text, maxsplit=1)
    for chunk in ([tail[1]] if len(tail) > 1 else []) + [text]:
        cleaned = chunk.translate(_DIGIT_FIX)
        m = UID_RE.search(cleaned)
        if m:
            return m.group(1)
        joined = re.sub(r"(?<=[0-9])[ \u00a0](?=[0-9])", "", cleaned)   # «4000 000000» -> слитно
        m = UID_RE.search(joined)
        if m:
            return m.group(1)
    return None


def _prepare(rgb: np.ndarray) -> np.ndarray:
    """Мелкий светлый текст на тёмном фоне: увеличиваем в 3 раза для устойчивого распознавания цифр."""
    h, w = rgb.shape[:2]
    if h < 64:
        k = max(2, 64 // max(h, 1) + 1)
        rgb = np.repeat(np.repeat(rgb, k, axis=0), k, axis=1)
    return np.ascontiguousarray(rgb[:, :, ::-1])  # rapidocr ждёт BGR, как OpenCV
