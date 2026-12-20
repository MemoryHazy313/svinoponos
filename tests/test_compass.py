"""Компас по кольцу мини-карты: проверка на реальном скриншоте 1920×1080 (курс камеры известен из привязки по улицам)."""
from pathlib import Path

import numpy as np
import pytest

cv2 = pytest.importorskip("cv2")
ROOT = Path(__file__).resolve().parent.parent


def _region():
    im = cv2.imread(str(ROOT / "docs" / "test_screenshot.png"))
    if im is None:
        pytest.skip("нет docs/test_screenshot.png")
    return cv2.cvtColor(im[50:234, 98:282], cv2.COLOR_BGR2GRAY)


def test_ring_visible_and_heading():
    from svinoponos.compass import RingCompass, default_data_file
    c = RingCompass(default_data_file())
    assert c.ready
    g = _region()
    c.note_heading(250.0)                      # курс из привязки по улицам (250° на этом кадре)
    r = c.read(g, 92, 92, 1.0)
    assert r.visible
    assert abs((r.heading - 250 + 180) % 360 - 180) < 1.5


def test_ring_not_visible_on_noise():
    from svinoponos.compass import RingCompass, default_data_file
    c = RingCompass(default_data_file())
    rng = np.random.default_rng(1)
    assert not c.read(rng.integers(0, 255, (184, 184), dtype=np.uint8), 92, 92, 1.0).visible
