"""Загрузка markers_cleaned.csv и фильтры. Не зависит от PyQt6.

Проверка из консоли:  python -m svinoponos.markers markers_cleaned.csv
"""
from __future__ import annotations

import ast
import csv
import logging
import math
import re
import sys
from dataclasses import dataclass, field
from pathlib import Path
from typing import Iterable

log = logging.getLogger("svinoponos.markers")

REQUIRED = ("id", "x", "y", "zone", "type_id")
SEWER_PREFIX = "Канализация · "

# Статусы в файле: verified / community / disputed / waiting.
# Старые выгрузки называли community-записи "checking" — приводим к одному виду.
STATUS_ALIASES = {"checking": "community", "": "unknown"}
# "site" — точка добавлена импортом с silverpalace.gg и ещё не проверена вами
KNOWN_STATUSES = {"verified", "community", "disputed", "waiting", "site", "unknown"}
EXTRA_COLUMNS = ("sources", "gg_id", "wiki_id", "street")

# type_id → группы для пресетов. При необходимости правится в config.json.
CHEST_TYPES = {1, 2, 3, 4, 16}          # сундуки всех видов, включая праздничные
SAFE_TYPES = {5}                         # Challenger's Lockbox
PUZZLE_TYPES = {6, 7, 8, 10, 19, 48}     # загадки, лабиринты, свет, сеть, вольтацеллы, спинотроды
NO_REWARD_TYPES = {59}                   # электрические затворы — только открывают проход

PRESETS: dict[str, set[int] | None] = {
    "Сундуки": CHEST_TYPES,
    "Сундуки, сейфы и загадки": CHEST_TYPES | SAFE_TYPES | PUZZLE_TYPES,
    "Все награды": None,  # None = все типы, кроме NO_REWARD_TYPES
}

CODE_RE = re.compile(r"(?i)(?:code\W*(\d{4})\b|\b(\d{4})\s*code\b)")
BARE_CODE_RE = re.compile(r"^\s*(\d{4})\s*$")


@dataclass(slots=True)
class Marker:
    id: int
    x: float
    y: float
    z: float
    zone: str            # как в файле, напр. "Канализация · Луг"
    district: str        # район без префикса слоя: "Луг"
    layer: str           # "surface" | "sewer"
    type_id: int
    type_ru: str
    type_en: str
    status: str
    hint: str            # уже очищенный текст подсказки
    note: str
    code: str | None = None  # код сейфа/сундука, если найден в подсказке
    extra: dict = field(default_factory=dict)

    @property
    def layer_ru(self) -> str:
        return "Канализация" if self.layer == "sewer" else "Поверхность"

    def distance_to(self, x: float, y: float, z: float | None = None) -> float:
        dz = 0.0 if z is None else self.z - z
        return math.sqrt((self.x - x) ** 2 + (self.y - y) ** 2 + dz * dz)


def _clean_hint(raw: str) -> str:
    """Подсказки иногда лежат как Python-словарь: {'en': 'Safe'}. Достаём текст."""
    s = (raw or "").strip()
    if s.startswith("{") and s.endswith("}"):
        try:
            val = ast.literal_eval(s)  # только литералы, код не исполняется
            if isinstance(val, dict):
                s = str(val.get("ru") or val.get("en") or next(iter(val.values()), ""))
        except (ValueError, SyntaxError):
            pass
    return s.replace("\r\n", "\n").strip()


def _extract_code(hint: str, type_id: int) -> str | None:
    m = CODE_RE.search(hint)
    if m:
        return m.group(1) or m.group(2)
    if type_id in SAFE_TYPES:
        # у сейфов код бывает записан просто числом: "5280", "Window ..., 2468"
        m = BARE_CODE_RE.match(hint) or re.search(r"\b(\d{4})\b", hint)
        if m:
            return m.group(1)
    return None


def _num(value: str, name: str, row_id: str) -> float:
    try:
        return float(str(value).replace(",", ".").strip())
    except ValueError as exc:
        raise ValueError(f"#{row_id}: поле {name}={value!r} не число") from exc


def load_markers(path: str | Path) -> tuple[list[Marker], list[str]]:
    """Возвращает (маркеры, предупреждения). Плохие строки пропускаются, а не роняют загрузку."""
    path = Path(path)
    markers: list[Marker] = []
    warnings: list[str] = []
    seen_ids: set[int] = set()
    seen_pos: dict[tuple, int] = {}

    # utf-8-sig снимает BOM: без этого первый столбец называется "\ufeffid"
    with path.open(encoding="utf-8-sig", newline="") as fh:
        reader = csv.DictReader(fh)
        missing = [c for c in REQUIRED if c not in (reader.fieldnames or [])]
        if missing:
            raise ValueError(f"{path.name}: нет обязательных колонок {missing}")

        for lineno, row in enumerate(reader, start=2):
            rid = (row.get("id") or "").strip()
            try:
                if None in row:  # лишние поля в строке
                    warnings.append(f"строка {lineno} (#{rid}): лишние поля {row[None]!r} проигнорированы")
                empty = [c for c in REQUIRED if not (row.get(c) or "").strip()]
                if empty:
                    raise ValueError(f"пустые поля {empty}")

                mid = int(rid)
                x, y = _num(row["x"], "x", rid), _num(row["y"], "y", rid)
                z = _num(row.get("z") or "0", "z", rid)
                type_id = int(row["type_id"])
                zone = row["zone"].strip()

                layer = (row.get("layer") or "").strip().lower()
                if layer not in ("surface", "sewer"):
                    layer = "sewer" if (z < 0 or zone.startswith(SEWER_PREFIX)) else "surface"
                district = zone.removeprefix(SEWER_PREFIX)

                status = (row.get("status") or "").strip().lower()
                status = STATUS_ALIASES.get(status, status)
                if status not in KNOWN_STATUSES:
                    warnings.append(f"#{mid}: неизвестный статус {status!r}, считаю unknown")
                    status = "unknown"

                hint = _clean_hint(row.get("hint", ""))
                m = Marker(
                    id=mid, x=x, y=y, z=z, zone=zone, district=district, layer=layer,
                    type_id=type_id,
                    type_ru=(row.get("type_ru") or "").strip() or f"Тип {type_id}",
                    type_en=(row.get("type_en") or "").strip(),
                    status=status, hint=hint, note=(row.get("note") or "").strip(),
                    code=_extract_code(hint, type_id),
                    extra={c: row[c].strip() for c in EXTRA_COLUMNS if (row.get(c) or "").strip()},
                )
            except ValueError as exc:
                warnings.append(f"строка {lineno} (#{rid or '?'}): пропущена — {exc}")
                continue

            if m.id in seen_ids:
                warnings.append(f"строка {lineno}: повтор #{m.id}, пропущен")
                continue
            pos = (round(m.x, 1), round(m.y, 1), round(m.z, 1), m.type_id)
            if pos in seen_pos and m.type_id < 100:   # слухи, входы, магазины бывают по несколько в одной точке
                log.debug("#%s: те же координаты и тип, что у #%s", m.id, seen_pos[pos])
            seen_ids.add(m.id)
            seen_pos[pos] = m.id
            markers.append(m)

    for w in warnings:
        log.warning(w)
    log.info("Загружено %d маркеров из %s (%d предупреждений)", len(markers), path, len(warnings))
    return markers, warnings


_ALL = object()


def filter_markers(
    markers: Iterable[Marker],
    preset: str | None = None,
    types: "set[int] | None | object" = _ALL,   # явный набор типов вместо пресета; None = все награды
    districts: set[str] | None = None,
    layer: str | None = None,            # "surface" | "sewer" | None
    statuses: set[str] | None = None,    # напр. {"verified", "community"}
    id_query: str | None = None,         # "#2401" или "2401"
) -> list[Marker]:
    use_types = types is not _ALL
    if not use_types:
        types = PRESETS.get(preset) if preset else None
    restrict = use_types or bool(preset)
    q = (id_query or "").lstrip("#").strip()
    out = []
    for m in markers:
        if q:
            if str(m.id).startswith(q):
                out.append(m)
            continue
        if restrict:
            if types is None:
                if m.type_id in NO_REWARD_TYPES:
                    continue
            elif m.type_id not in types:
                continue
        if districts and m.district not in districts:
            continue
        if layer and m.layer != layer:
            continue
        if statuses and m.status not in statuses:
            continue
        out.append(m)
    return out


class TargetHolder:
    """Удержание цели: не переключаться на другой ближайший маркер, пока текущий
    ближе hold_distance (по прямой). hold_distance=None — удержание выключено."""

    def __init__(self, hold_distance: float | None = None):
        self.hold_distance = hold_distance
        self.current: Marker | None = None

    def pick(self, candidates: list[Marker], x: float, y: float, z: float | None = None) -> Marker | None:
        if not candidates:
            self.current = None
            return None
        nearest = min(candidates, key=lambda m: m.distance_to(x, y, z))
        cur = self.current
        if (
            self.hold_distance is not None
            and cur is not None
            and cur in candidates
            and cur.distance_to(x, y, z) <= self.hold_distance
        ):
            return cur
        self.current = nearest
        return nearest


def _main(argv: list[str]) -> int:
    from collections import Counter

    logging.basicConfig(level=logging.INFO, format="%(levelname)s %(message)s")
    path = argv[1] if len(argv) > 1 else "markers_cleaned.csv"
    markers, warnings = load_markers(path)
    print(f"Маркеров: {len(markers)}, предупреждений: {len(warnings)}")
    print("Статусы:", dict(Counter(m.status for m in markers)))
    print("Слои:", dict(Counter(m.layer_ru for m in markers)))
    print("С кодом:", sum(1 for m in markers if m.code))
    for name in PRESETS:
        print(f"Пресет «{name}»:", len(filter_markers(markers, preset=name)))
    return 0


if __name__ == "__main__":
    sys.exit(_main(sys.argv))
