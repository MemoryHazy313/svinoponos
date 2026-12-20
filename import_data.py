"""Обновление базы точек и карты из командной строки. Вся логика — в svinoponos/importer.py.

    python import_data.py --help
"""
import sys

from svinoponos.importer import main

if __name__ == "__main__":
    sys.exit(main())
