"""Что игра засчитывает в «Исследование города» (100% по районам) и сколько этого в каждом районе.

Источник количеств — silverpalace.life/database/exploration (данные игры). Встроенная копия ниже
от 19.12.2026; import_data / «Обновить точки» сохраняет свежую в exploration.json в папке приложения.
Всего 1021 задание в 10 группах.
"""
from __future__ import annotations

import json
import logging
from collections import defaultdict

from .paths import app_dir

log = logging.getLogger("svinoponos.exploration")

# вид задания -> type_id в базе
KIND_TYPE = {
    "powerful-adversary": 15, "cognito-pin": 101, "contamination-clearance": 12, "rescue-hostages": 14,
    "corrupting-tide": 51, "wallborne-maze": 7, "grid-shutdown": 10, "challengers-lockbox": 5,
    "streetscape-recreation": 9, "spinotrode-reactivation": 48, "lighting-recalibration": 8,
    "ruins-restoration": 53, "voltacell-containment": 19, "feline-breakout": 104, "basic-chest": 2,
    "fine-chest": 3, "postbox": 18, "luxury-chest": 4, "festive-chest": 16, "lost-package": 17,
    "streetside-gossip": 102, "joint-patrol": 49, "special-response": 103, "collective-nightmares": 50,
}
EXPLORATION_TYPES = set(KIND_TYPE.values())

# группы, как в игре (порядок — как в окне исследования)
FACET_RU = {
    "perilous-personage": "Опасная личность",
    "cognito-pin": "Аднотация",
    "borough-blitz": "Зачистка квартала",
    "mini-enigma": "Мини-загадка",
    "casual-commissions": "Обычные поручения",
    "resource-recycle": "Переработка ресурсов",
    "lost-package": "Потерянная посылка",
    "streetside-gossip": "Уличные слухи",
    "crisis-resolved": "Кризис разрешён",
    "collective-nightmares": "Всеобщий кошмар",
}

DISTRICTS_EN = ["Riverside", "Felix", "Meadow", "Bridgehead", "Boutique", "Sentinel", "Finance Quarter",
                "First Crown", "UMI Branch Quarter", "Central Toroid", "North Church Quarter", "South Church Quarter"]

_D = DISTRICTS_EN


def _all(n):
    return {d: n for d in _D}


# kind: [группа, всего, {район: количество}]
DEFAULT = {
    "powerful-adversary": ["perilous-personage", 12, _all(1)],
    "cognito-pin": ["cognito-pin", 20, dict(zip(_D, [2, 2, 1, 2, 1, 2, 2, 1, 1, 2, 2, 2]))],
    "contamination-clearance": ["borough-blitz", 42, {"Riverside": 3, "Felix": 4, "Meadow": 7, "Bridgehead": 2, "Boutique": 1, "Finance Quarter": 4, "First Crown": 4, "UMI Branch Quarter": 3, "Central Toroid": 5, "North Church Quarter": 6, "South Church Quarter": 3}],
    "rescue-hostages": ["borough-blitz", 5, {"Felix": 1, "Bridgehead": 1, "Boutique": 1, "Finance Quarter": 2}],
    "corrupting-tide": ["borough-blitz", 4, {"Sentinel": 1, "Central Toroid": 1, "North Church Quarter": 1, "South Church Quarter": 1}],
    "wallborne-maze": ["mini-enigma", 38, dict(zip(_D, [3, 5, 2, 3, 2, 3, 2, 2, 3, 7, 3, 3]))],
    "grid-shutdown": ["mini-enigma", 34, dict(zip(_D, [3, 4, 3, 2, 2, 1, 4, 3, 2, 5, 3, 2]))],
    "challengers-lockbox": ["mini-enigma", 30, dict(zip(_D, [1, 1, 2, 3, 2, 2, 1, 2, 1, 8, 4, 3]))],
    "streetscape-recreation": ["mini-enigma", 17, {"Riverside": 2, "Felix": 1, "Meadow": 2, "Bridgehead": 2, "Boutique": 2, "Sentinel": 1, "Finance Quarter": 1, "First Crown": 1, "UMI Branch Quarter": 2, "Central Toroid": 2, "North Church Quarter": 1}],
    "spinotrode-reactivation": ["mini-enigma", 16, {"Boutique": 2, "Sentinel": 1, "Finance Quarter": 2, "First Crown": 3, "UMI Branch Quarter": 2, "Central Toroid": 6}],
    "lighting-recalibration": ["mini-enigma", 13, {"Riverside": 3, "Felix": 4, "Meadow": 4, "Bridgehead": 2}],
    "ruins-restoration": ["mini-enigma", 7, {"North Church Quarter": 4, "South Church Quarter": 3}],
    "voltacell-containment": ["casual-commissions", 12, _all(1)],
    "feline-breakout": ["casual-commissions", 2, {"Riverside": 1, "South Church Quarter": 1}],
    "basic-chest": ["resource-recycle", 193, dict(zip(_D, [15, 12, 18, 10, 9, 10, 6, 12, 13, 35, 25, 28]))],
    "fine-chest": ["resource-recycle", 159, dict(zip(_D, [12, 12, 12, 11, 10, 10, 11, 23, 9, 31, 10, 8]))],
    "postbox": ["resource-recycle", 64, dict(zip(_D, [6, 7, 5, 6, 3, 5, 4, 5, 3, 7, 7, 6]))],
    "luxury-chest": ["resource-recycle", 34, dict(zip(_D, [2, 2, 3, 2, 1, 1, 2, 3, 1, 12, 3, 2]))],
    "festive-chest": ["resource-recycle", 30, dict(zip(_D, [2, 3, 3, 3, 1, 2, 2, 3, 1, 3, 3, 4]))],
    "lost-package": ["lost-package", 148, dict(zip(_D, [16, 15, 11, 8, 10, 10, 10, 10, 10, 18, 18, 12]))],
    "streetside-gossip": ["streetside-gossip", 129, dict(zip(_D, [4, 24, 10, 17, 9, 14, 5, 12, 4, 9, 3, 18]))],
    "joint-patrol": ["crisis-resolved", 3, {"Felix": 1, "Bridgehead": 1, "South Church Quarter": 1}],
    "special-response": ["crisis-resolved", 3, {"Meadow": 1, "Finance Quarter": 1, "UMI Branch Quarter": 1}],
    "collective-nightmares": ["collective-nightmares", 6, {"Meadow": 1, "Boutique": 1, "Sentinel": 1, "First Crown": 1, "Central Toroid": 1, "North Church Quarter": 1}],
}


def load() -> dict:
    from .paths import find_data_file
    p = find_data_file("exploration.json")        # свежая из папки приложения, иначе вшитая в .exe
    if p is not None:
        try:
            data = json.loads(p.read_text(encoding="utf-8"))
            if isinstance(data, dict) and len(data) >= 20:
                return data
        except (OSError, json.JSONDecodeError) as exc:
            log.warning("exploration.json не читается (%s), беру встроенные данные", exc)
    return DEFAULT


def save(data: dict) -> None:
    (app_dir() / "exploration.json").write_text(json.dumps(data, ensure_ascii=False, indent=1), encoding="utf-8")


def progress(markers, status_of, district_en_of) -> dict:
    """Прогресс по районам и группам.

    Возвращает {район_en: {группа: (взято, всего_по_игре, точек_в_базе)}}.
    «Взято» не может превышать «всего»; «точек в базе» показывает, хватает ли базе точек до 100%.
    """
    data = load()
    type_kind = {KIND_TYPE[k]: k for k in data if k in KIND_TYPE}
    have = defaultdict(lambda: defaultdict(int))
    done = defaultdict(lambda: defaultdict(int))
    for m in markers:
        kind = type_kind.get(m.type_id)
        if kind is None:
            continue
        d = district_en_of(m.district)
        facet = data[kind][0]
        have[d][facet] += 1
        if status_of(m.id) == "collected":
            done[d][facet] += 1
    out: dict[str, dict] = {}
    for d in DISTRICTS_EN:
        row = {}
        for kind, (facet, _total, per) in data.items():
            if kind not in KIND_TYPE:
                continue
            row.setdefault(facet, [0, 0, 0])
            row[facet][1] += int(per.get(d, 0))
        for facet in row:
            row[facet][2] = have[d][facet]
            row[facet][0] = min(done[d][facet], row[facet][1])
        out[d] = {f: tuple(v) for f, v in row.items()}
    return out


def quota_active(markers, status_of, district_en_of, base_active):
    """Какие из невзятых точек реально нужны для 100%.

    Игра просит в каждом районе столько заданий каждого вида (напр. 10 обычных сундуков в Бриджхеде),
    а в базе точек бывает больше: часть — дубли или ошибки сообщества. Как только район закрыт по виду,
    остальные точки этой группы идти не нужно. Если их больше, чем осталось закрыть, лишними считаются
    самые сомнительные по статусу и самые далёкие от остальных. Виды вне «Исследования» (напр. «Сокровище»)
    не ограничиваются."""
    from .planner import prune_surplus
    data = load()
    type_kind = {KIND_TYPE[k]: k for k in data if k in KIND_TYPE}
    collected = defaultdict(int)
    for m in markers:
        kind = type_kind.get(m.type_id)
        if kind is not None and status_of(m.id) == "collected":
            collected[(district_en_of(m.district), kind)] += 1
    groups: dict[tuple, list] = defaultdict(list)
    free = []
    for m in base_active:
        kind = type_kind.get(m.type_id)
        if kind is None:
            free.append(m)
        else:
            groups[(district_en_of(m.district), kind)].append(m)
    out = list(free)
    for (d, kind), items in groups.items():
        need = int(data[kind][2].get(d, 0)) - collected[(d, kind)]
        # отложенные уже были в пуле — считаем их такими же невзятыми
        out.extend(prune_surplus(items, need) if need < len(items) else items)
    return out
