# -*- mode: python ; coding: utf-8 -*-
# Сборка: python -m PyInstaller --noconfirm SvinoPonos.spec   (или build.bat)
# Результат: dist/SvinoPonos.exe — один файл, Python на целевом компьютере не нужен.
from PyInstaller.utils.hooks import collect_all, collect_submodules

datas = [("markers_cleaned.csv", "data"),            # исходная база точек
         ("data/markers_merged.csv", "data"),         # полная база из всех источников — без интернета
         ("data/exploration.json", "data"),           # задания 100% исследования
         ("data/compass.npz", "data"),                # шаблоны компаса мини-карты
         ("data/map", "data/map")]                    # карта города (24 тайла) — работает без сайтов-источников
binaries, hiddenimports = [], ["svinoponos.importer"]
for pkg in ("rapidocr_onnxruntime",):              # модели OCR и их настройки
    d, b, h = collect_all(pkg)
    datas += d
    binaries += b
    hiddenimports += h
hiddenimports += collect_submodules("cv2")

a = Analysis(
    ["run.py"],
    pathex=[],
    binaries=binaries,
    datas=datas,
    hiddenimports=hiddenimports,
    excludes=["tkinter", "matplotlib", "IPython", "pytest"],
    noarchive=False,
)
pyz = PYZ(a.pure)
exe = EXE(
    pyz,
    a.scripts,
    a.binaries,
    a.datas,
    [],
    name="SvinoPonos",
    console=False,          # без чёрного окна консоли
    upx=False,              # UPX часто путает антивирусы — не сжимаем
    disable_windowed_traceback=False,
    version=None,
    icon="docs/svinoponos.ico",
)
