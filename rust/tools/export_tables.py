"""Выгружает таблицы из Python-версии в rust/data/*.json, чтобы Rust-версия брала те же значения.
Запуск из корня svinoponos_RUST:  python rust/tools/export_tables.py"""
import json, sys
from pathlib import Path
root = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(root))
from svinoponos import config, exploration, glossary, markers
out = root / "rust" / "data"
def dump(name, obj):
    (out / name).write_text(json.dumps(obj, ensure_ascii=False, indent=1), encoding="utf-8")
dump("config_defaults.json", config.DEFAULTS)
dump("exploration_default.json", {"kind_type": exploration.KIND_TYPE, "facet_ru": exploration.FACET_RU,
      "districts_en": exploration.DISTRICTS_EN, "default": exploration.DEFAULT})
dump("glossary.json", {"type_ru": glossary.TYPE_RU, "district_en_ru": glossary.DISTRICT_EN_RU,
      "csv_district_en": glossary.CSV_DISTRICT_EN, "groups": {k: sorted(v) for k, v in glossary.GROUPS.items()},
      "group_ru": glossary.GROUP_RU})
dump("marker_types.json", {"chest": sorted(markers.CHEST_TYPES), "safe": sorted(markers.SAFE_TYPES),
      "puzzle": sorted(markers.PUZZLE_TYPES), "no_reward": sorted(markers.NO_REWARD_TYPES)})
print("ok")
import numpy as np
z = np.load(root / "data" / "compass.npz")
dump("compass_badge.json", {"rows": int(z["badge"].shape[0]), "cols": int(z["badge"].shape[1]),
                            "data": [round(float(v), 6) for v in z["badge"].ravel()]})
