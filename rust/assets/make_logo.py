"""Логотип: assets/logo.svg -> assets/logo_256.png и assets/icon.ico (16…256).
Запуск вручную после правки svg: python rust/assets/make_logo.py (нужны cairosvg и pillow).
Готовые файлы лежат в репозитории, сборке Python не нужен."""
import io
from pathlib import Path

import cairosvg
from PIL import Image

ASSETS = Path(__file__).resolve().parent
SVG = (ASSETS / "logo.svg").read_bytes()
SIZES = [16, 24, 32, 48, 64, 128, 256]


def render(px: int) -> Image.Image:
    return Image.open(io.BytesIO(cairosvg.svg2png(bytestring=SVG, output_width=px, output_height=px))).convert("RGBA")


def main() -> None:
    render(256).save(ASSETS / "logo_256.png", optimize=True)
    # каждый размер рисуем отдельно из svg — мелкие получаются чётче, чем уменьшение 256
    imgs = [render(s) for s in SIZES]
    imgs[-1].save(ASSETS / "icon.ico", format="ICO", sizes=[(s, s) for s in SIZES], append_images=imgs[:-1])
    print("ok:", ", ".join(f"{s}px" for s in SIZES))


if __name__ == "__main__":
    main()
