"""Проверка привязки по мини-карте на реальных скриншотах (нужны тайлы эталона и скриншоты)."""
import sys, time
from pathlib import Path
import cv2, numpy as np
sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
from svinoponos.locator import MinimapLocator
from svinoponos.config import Config, Region

tiles, shots = Path(sys.argv[1]), sys.argv[2:]
loc = MinimapLocator(tiles, cache_dir=Path('/tmp'))
t = time.time(); assert loc.prepare(), loc.error; print(f"эталон готов за {time.time()-t:.1f} с, точек {len(loc._kp)}")
reg = Region(0, 0, 428, 360)
for scale in (1.0, 4/3):            # 1920×1080 и 2560×1440
    for p in shots:
        im = cv2.imread(p)[:, :, ::-1]
        if scale != 1.0:
            im = cv2.resize(im, None, fx=scale, fy=scale, interpolation=cv2.INTER_CUBIC)
        x, y, w, h = reg.scaled(0, 0, im.shape[1], im.shape[0])
        loc.reset()
        r1 = loc.locate(im[y:y+h, x:x+w], None, scale)        # глобальный поиск
        r2 = loc.locate(im[y:y+h, x:x+w], None, scale)        # локальный (после привязки)
        p1 = r1.pose
        print(f"{scale:.2f} {Path(p).name[:8]}: " + (f"({p1.x:.0f},{p1.y:.0f}) камера {p1.heading:.0f}° inl {r1.inliers} {r1.ms:.0f}мс | локально {r2.ms:.0f}мс ({r2.pose.x:.0f},{r2.pose.y:.0f})" if p1 else r1.status))
