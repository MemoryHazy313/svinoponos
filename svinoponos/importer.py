"""Сбор базы точек из нескольких источников в markers_cleaned.csv.

Запускается вручную: из командной строки (import_data.py) или кнопкой «Обновить точки и карту» в программе.
Без этого действия приложение в сеть не ходит.

    python import_data.py                      # silverpalace.gg + вики + коды сейфов с silverpalace.life
    python import_data.py --tracker markers.json   # плюс файл трекера, сохранённый вручную (см. ниже)
    python import_data.py --tiles              # плюс эталонная карта для позиции по мини-карте
    python import_data.py --only gg,wiki       # выбрать источники: gg, wiki, life
    python import_data.py --items              # плюс предметы, еда, материалы (их тысячи)
    python import_data.py --out markers_cleaned.csv   # перезаписать базу (с резервной копией)

Источники
---------
* silverpalace.gg/map — точки зашиты в JS-чанк карты; координаты сайта = наши + 2048.
* silverpalacegame.wiki/tools/interactive-map — /data/map/city.json: этажи (город + 4 канализации),
  точки [id, категория, nx, ny], координаты = (nx·6144, ny·4096). Номера 6000000000000+N = точка N трекера.
* silverpalace.life/database/exploration — коды всех 30 сейфов по районам (без координат):
  проверяем коды в базе и подставляем, где соответствие однозначно.
* silverpalacetracker.com/en/map — автоматически НЕ скачивается: robots.txt сайта запрещает доступ
  программ к /api/. Если нужны свежие статусы трекера, откройте в браузере
  https://silverpalacetracker.com/api/map/silvernia/markers.json, сохраните страницу (Ctrl+S)
  как markers.json и передайте через --tracker. markers_cleaned.csv изначально собран из этого трекера:
  номера и координаты совпадают.

Сведение: точка источника привязывается к записи базы по явной ссылке (тот же номер трекера или уже
сохранённый id источника), иначе по группе типа и расстоянию до MATCH_RADIUS. В колонке sources
перечислено, какие источники подтверждают точку. Ваши подсказки и слой не перезаписываются.
"""
from __future__ import annotations

import argparse
import csv
import json
import math
import re
import sys
import urllib.request
from collections import Counter, defaultdict
from datetime import datetime
from pathlib import Path

USER_AGENT = "SvinoPonos-import/0.2 (manual run)"
MATCH_RADIUS = 8.0
# Насколько точки одного объекта у разных источников расходятся (сверено со счётчиками
# silverpalace.life/database/exploration, см. docs/duplicates_report.md). Прежние 3 ед. (8 для загадок)
# были слишком малы: трекерная и сайтовая точка одного задания/сундука расходились на 3–16 ед.
# и добавлялись дважды. Те же числа — в rust/src/markers.rs dup_radius().
TYPE_RADIUS = {5: 16.0, 7: 16.0, 8: 16.0, 9: 16.0, 10: 16.0, 12: 16.0, 14: 16.0, 15: 16.0, 19: 16.0,
               49: 16.0, 50: 16.0, 51: 16.0, 53: 16.0, 103: 16.0, 17: 12.0, 48: 8.0}
GROUP_RADIUS = {"puzzle": 16.0, "commission": 16.0}
SAME_SPOT = 1.0   # сундук того же типа ближе этого — та же точка (у сайтов бывает два id на один сундук)
CHEST_TYPES = {1, 2, 3, 4, 16}
MAP_W, MAP_H = 6144, 4096

FIELDS = ["id", "x", "y", "z", "zone", "type_id", "type_ru", "status", "hint", "note", "type_en", "layer",
          "sources", "gg_id", "wiki_id", "street"]

# какие типы считаются «одной и той же точкой» при сведении источников
# (у вики «puzzle» включает и сейфы, а «commission» — энергоклетки, кошачий побег и турнир)
MATCH_GROUP = {1: "chest", 2: "chest", 3: "chest", 4: "chest", 16: "festive",
               5: "puzzle", 6: "puzzle", 7: "puzzle", 8: "puzzle", 9: "puzzle", 10: "puzzle", 48: "puzzle", 53: "puzzle",
               26: "commission", 19: "commission", 104: "commission", 105: "commission"}

# (type_id, type_ru из CSV-стиля, type_en)
T = {
    "treasure": (1, "Сундук", "Treasure"), "basic": (2, "Обычный сундук", "Basic Chest"),
    "fine": (3, "Богатый сундук", "Fine Chest"), "luxury": (4, "Роскошный сундук", "Luxury Chest"),
    "lockbox": (5, "Сейф", "Challenger's Lockbox"), "puzzle": (6, "Загадка", "Puzzles (Mini Enigma)"),
    "maze": (7, "Лабиринт", "Wallborne Maze"), "light": (8, "Настройка освещения", "Lighting Recalibration"),
    "street": (9, "Восстановление улиц", "Streetscape Recreation"), "grid": (10, "Отключение сети", "Grid Shutdown"),
    "contam": (12, "Волна заражения", "Contamination Clearance"), "hostage": (14, "Спасение заложников", "Rescue Hostages"),
    "adversary": (15, "Сильный противник", "Powerful Adversary"), "festive": (16, "Праздничный сундук", "Festive Chests"),
    "pkg": (17, "Посылка", "Lost Packages"), "postbox": (18, "Почтовый ящик", "Postbox"),
    "volta": (19, "Контейнер вольтацеллов", "Voltacell Containment"), "doc": (21, "Документы и записки", "Documents & Notes"),
    "errand": (26, "Поручения", "City Errands"), "spino": (48, "Активация спинотрода", "Spinotrode Reactivation"),
    "patrol": (49, "Совместный патруль", "Joint Patrol"), "nightmare": (50, "Коллективные кошмары", "Collective Nightmares"),
    "tide": (51, "Порча", "Corrupting Tide"), "ruins": (53, "Реставрация руин", "Ruins Restoration"),
    "pin": (101, "Аднотация", "Cognito Pin"), "gossip": (102, "Уличные слухи", "Streetside Gossip"),
    "special": (103, "Особые меры", "Special Response"), "feline": (104, "Кошачий побег", "Feline Breakout"),
    "royal": (105, "Королевский турнир", "Royal Equestrian Tournament"),
    "conch": (111, "Ресурс: раковина", "Can Conch Site"), "core": (112, "Ресурс: ядро", "Ephemeral Electrified Core Site"),
    "mist": (113, "Ресурс: омела", "Golden Bough Mistletoe Site"), "sand": (114, "Ресурс: белый песок", "Recyclable Whitesand Site"),
    "material": (115, "Ресурс: материалы", "Material Sites"),
    "shop": (121, "Магазин", "Shops"), "vend": (122, "Автомат", "Auto Vendor"),
    "sewer": (123, "Вход в канализацию", "Sewer Entrance/Exit"), "landmark": (124, "Ориентир", "Landmarks"),
    "item": (130, "Предмет на улице", "Street Item"), "ounce": (131, "Унции", "Ounce"), "food": (132, "Еда и мелочи", "Food & Sundries"),
}
BULK = {"item", "ounce", "food", "conch", "core", "mist", "sand", "material"}   # только с --items

DISTRICT_EN_CSV = {
    "Central Toroid": "Центральный тороид", "North Church Quarter": "Северный церковный квартал",
    "South Church Quarter": "Южный церковный квартал", "Felix": "Феликс", "Riverside": "Набережная",
    "Sentinel": "Страж", "Meadow": "Луг", "Bridgehead": "Мостовой форпост", "Finance Quarter": "Финансовый квартал",
    "Boutique": "Бутик", "First Crown": "Первая корона", "UMI Branch Quarter": "Квартал филиала UMI",
}
CSV_DISTRICT_EN = {v: k for k, v in DISTRICT_EN_CSV.items()}


def http_get(url: str) -> str:
    req = urllib.request.Request(url, headers={"User-Agent": USER_AGENT})
    with urllib.request.urlopen(req, timeout=30) as resp:
        return resp.read().decode("utf-8", errors="replace")


def point(source, sid, key, x, y, layer="surface", district="", hint="", street="", link_id=None, status=None):
    type_id, type_ru, type_en = T[key]
    return {"source": source, "sid": str(sid), "key": key, "type_id": type_id, "type_ru": type_ru, "type_en": type_en,
            "x": float(x), "y": float(y), "layer": layer, "district": district, "hint": hint, "street": street,
            "link_id": link_id, "status": status}


# ====================================================================== silverpalace.gg

GG_SITE = "https://silverpalace.gg"
GG_OFFSET = 2048.0
GG_KIND = {
    "chest1": "basic", "chest2": "fine", "chest3": "luxury", "challenger-s-lockbox": "lockbox",
    "wallborne-maze": "maze", "lighting-recalibration": "light", "streetscape-recreation": "street",
    "grid-shutdown": "grid", "contamination-clearance": "contam", "rescue-hostages": "hostage",
    "powerful-adversary": "adversary", "festive-chest": "festive", "pkg": "pkg", "postbox": "postbox",
    "voltacell-containment": "volta", "spinotrode-reactivation": "spino", "joint-patrol": "patrol",
    "collective-nightmares": "nightmare", "corrupting-tide": "tide", "ruins-restoration": "ruins",
    "pin": "pin", "streetside-gossip": "gossip", "special-response": "special", "feline-breakout": "feline",
    "royal-equestrian-tournament": "royal", "conch": "conch", "core": "core", "mist": "mist", "sand": "sand",
    "shop": "shop", "vend": "vend", "sewer": "sewer",
}


class LiteralParser:
    """Мини-парсер объектных литералов минифицированного JS. Ничего не исполняет."""
    NUM = re.compile(r"-?(?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?")
    KEY = re.compile(r"""([A-Za-z_$][\w$]*|"[^"]*"|`[^`]*`)\s*:""")
    LIT = re.compile(r"null|void 0|true|false")

    def __init__(self, s: str, pos: int):
        self.s, self.i = s, pos

    def parse(self):
        c = self.s[self.i]
        if c == "{":
            return self._obj()
        if c == "[":
            return self._arr()
        if c in "`'\"":
            return self._str()
        if c == "!":
            self.i += 2
            return self.s[self.i - 1] == "0"
        m = self.NUM.match(self.s, self.i)
        if m:
            self.i = m.end()
            return float(m.group())
        m = self.LIT.match(self.s, self.i)
        if m:
            self.i = m.end()
            return {"true": True, "false": False}.get(m.group())
        raise ValueError(f"неожиданный символ {c!r} на позиции {self.i}")

    def _str(self):
        q = self.s[self.i]
        self.i += 1
        out = []
        while self.s[self.i] != q:
            if self.s[self.i] == "\\":
                self.i += 1
                out.append({"n": "\n", "t": "\t"}.get(self.s[self.i], self.s[self.i]))
            else:
                out.append(self.s[self.i])
            self.i += 1
        self.i += 1
        return "".join(out)

    def _obj(self):
        self.i += 1
        obj = {}
        while self.s[self.i] != "}":
            m = self.KEY.match(self.s, self.i)
            if not m:
                raise ValueError(f"ожидался ключ на позиции {self.i}")
            self.i = m.end()
            obj[m.group(1).strip("\"`")] = self.parse()
            if self.s[self.i] == ",":
                self.i += 1
        self.i += 1
        return obj

    def _arr(self):
        self.i += 1
        arr = []
        while self.s[self.i] != "]":
            arr.append(self.parse())
            if self.s[self.i] == ",":
                self.i += 1
        self.i += 1
        return arr


def gg_find_bundle() -> tuple[str, str]:
    html = http_get(GG_SITE + "/map/")
    queue = list(dict.fromkeys(re.findall(r"/_nuxt/[\w.-]+\.js", html)))
    seen: set[str] = set()
    while queue and len(seen) < 60:
        path = queue.pop(0)
        if path in seen:
            continue
        seen.add(path)
        text = http_get(GG_SITE + path)
        if "{k:`pkg`" in text or "{k:`chest1`" in text:
            return GG_SITE + path, text
        for dep in re.findall(r"""["'`](?:\./|/_nuxt/)([\w.-]+\.js)["'`]""", text):
            if "/_nuxt/" + dep not in seen:
                queue.append("/_nuxt/" + dep)
    raise RuntimeError("silverpalace.gg: не нашёл чанк с маркерами — формат сайта мог измениться (можно --gg-bundle)")


def gg_points(js: str, items: bool, unknown: Counter) -> list[dict]:
    out = []
    for m in re.finditer(r"\{k:`", js):
        try:
            o = LiteralParser(js, m.start()).parse()
        except (ValueError, IndexError):
            unknown["gg: ошибка разбора"] += 1
            continue
        if not isinstance(o, dict) or not {"k", "x", "y", "id"} <= o.keys():
            continue
        kind = str(o["k"])
        if kind.startswith("item:"):
            key, hint = "item", kind[5:].replace("<i>", "").replace("</>", "")
        else:
            key, hint = GG_KIND.get(kind), ""
            if key is None:
                unknown[f"gg:{kind}"] += 1
                continue
            name = str(o.get("n") or "")
            if name and name != T[key][2] and key not in ("pkg", "postbox", "pin"):
                hint = name
        if key in BULK and not items:
            continue
        q = str(o.get("q") or "")
        district, _, street = q.partition(",")
        out.append(point("silverpalace.gg", o["id"], key, float(o["x"]) - GG_OFFSET, float(o["y"]) - GG_OFFSET,
                         district=district.strip(), hint=hint, street=street.strip()))
    return out


# ====================================================================== silverpalacegame.wiki

WIKI_SITE = "https://silverpalacegame.wiki"
# порядок категорий в city.json (индекс = номер категории); сверяется с JS страницы при загрузке
WIKI_CATS = ["gold-mistletoe", "can-conch", "electrified-core", "whitesand", "material-site", "chest",
             "festive-chest", "lost-package", "ounce", "document", "food", "puzzle", "postbox", "streetside-gossip",
             "boss", "powerful-adversary", "contamination-clearance", "rescue-hostages", "joint-patrol",
             "special-response", "collective-nightmares", "commission", "teleporter", "sewer", "shop",
             "auto-vendor", "landmark"]
WIKI_KEY = {
    "gold-mistletoe": "mist", "can-conch": "conch", "electrified-core": "core", "whitesand": "sand",
    "material-site": "material", "chest": "treasure", "festive-chest": "festive", "lost-package": "pkg",
    "ounce": "ounce", "document": "doc", "food": "food", "puzzle": "puzzle", "postbox": "postbox",
    "streetside-gossip": "gossip", "boss": "tide", "powerful-adversary": "adversary",
    "contamination-clearance": "contam", "rescue-hostages": "hostage", "joint-patrol": "patrol",
    "special-response": "special", "collective-nightmares": "nightmare", "commission": "errand",
    "teleporter": "pin", "sewer": "sewer", "shop": "shop", "auto-vendor": "vend", "landmark": "landmark",
}
TRACKER_ID_BASE = 6_000_000_000_000


def wiki_categories() -> list[str]:
    """Читает актуальный порядок категорий из скриптов страницы; при неудаче — встроенный список."""
    try:
        html = http_get(WIKI_SITE + "/tools/interactive-map/")
        for js in re.findall(r"/_astro/[\w.-]+\.js", html):
            text = http_get(WIKI_SITE + js)
            m = re.search(r"=\[(\{key:\"gold-mistletoe\".*?)\];", text)
            if m:
                keys = re.findall(r"\{key:\"([\w-]+)\",name:", m.group(1))
                if len(keys) >= 20:
                    return keys
    except Exception as exc:  # noqa: BLE001
        print(f"  вики: порядок категорий не прочитан ({exc}), беру встроенный")
    return WIKI_CATS


def wiki_points(data: dict, cats: list[str], items: bool, unknown: Counter) -> list[dict]:
    out = []
    for floor_idx, floor in enumerate(data.get("floors", [])):
        layer = "surface" if floor_idx == 0 else "sewer"
        for rec in floor:
            pid, ci, nx, ny = rec[0], int(rec[1]), float(rec[2]), float(rec[3])
            cat = cats[ci] if 0 <= ci < len(cats) else f"#{ci}"
            key = WIKI_KEY.get(cat)
            if key is None:
                unknown[f"wiki:{cat}"] += 1
                continue
            if key in BULK and not items:
                continue
            link = int(pid) - TRACKER_ID_BASE if int(pid) > TRACKER_ID_BASE else None
            out.append(point("wiki", pid, key, nx * MAP_W, ny * MAP_H, layer=layer, link_id=link))
    return out


# ====================================================================== silverpalacetracker.com (файл)

def tracker_points(path: Path, unknown: Counter) -> list[dict]:
    """Файл, сохранённый пользователем вручную. Номера категорий трекера = type_id в базе."""
    raw = json.loads(path.read_text(encoding="utf-8"))
    markers = raw.get("markers", raw if isinstance(raw, list) else [])
    by_type = {v[0]: k for k, v in T.items()}
    names = {}
    for c in raw.get("categories", []) if isinstance(raw, dict) else []:
        if isinstance(c, dict) and "id" in c:
            nm = c.get("name")
            names[int(c["id"])] = (nm.get("en") if isinstance(nm, dict) else nm) or ""
    out = []
    for m in markers:
        cat = int(m.get("category") or 0)
        key = by_type.get(cat)
        desc = m.get("description") or {}
        hint = (desc.get("ru") or desc.get("en") or "") if isinstance(desc, dict) else str(desc)
        name = m.get("name") or {}
        if not hint and isinstance(name, dict):
            hint = name.get("en") or ""
        if key is None:
            unknown[f"tracker:{cat} {names.get(cat, '')}".strip()] += 1
            continue
        p = point("tracker", m["id"], key, m["x"], m["y"], hint=hint, link_id=int(m["id"]), status=m.get("status"))
        p["type_en"] = names.get(cat) or p["type_en"]
        out.append(p)
    return out


# ====================================================================== silverpalace.life (коды)

LIFE_URL = "https://silverpalace.life/database/exploration/"


def life_codes(html: str | None = None) -> dict[str, list[tuple[str, str]]]:
    """{район EN: [(код, игровой id сейфа), …]} из списка <ul class="vaults"> на странице исследования."""
    html = html if html is not None else http_get(LIFE_URL)
    start = html.find('class="vaults"')
    if start < 0:
        raise RuntimeError("silverpalace.life: список кодов сейфов не найден — разметка сайта изменилась")
    end = html.find("</section>", start)
    sect = html[start:end if end > 0 else start + 60000]
    token = re.compile(
        r"<h3[^>]*>\s*(?:<a[^>]*>)?\s*([^<]+?)\s*(?:</a>)?\s*</h3>"            # район
        r"|<b[^>]*>\s*(\d{4})\s*</b>"                                          # код
        r"|marker=[a-z-]*?(\d{6,})")                                           # ссылка на точку карты
    codes: dict[str, list[tuple[str, str]]] = {}
    current, pending = None, None
    for m in token.finditer(sect):
        if m.group(1):
            current = m.group(1).replace("&#39;", "'").strip()
            codes.setdefault(current, [])
        elif m.group(2) and current:
            if pending:
                codes[current].append((pending, ""))
            pending = m.group(2)
        elif m.group(3) and current and pending:
            codes[current].append((pending, m.group(3)))
            pending = None
    if pending and current:
        codes[current].append((pending, ""))
    return codes


def life_exploration(html: str) -> dict:
    """Виды заданий «Исследования города»: {kind: [группа, всего, {район: n}]}."""
    out = {}
    starts = [m for m in re.finditer(r'<li class="kind[^"]*" id="([\w-]+)"[^>]*?data-facet="([\w-]+)"', html)]
    for i, m in enumerate(starts):
        block = html[m.end(): starts[i + 1].start() if i + 1 < len(starts) else m.end() + 20000]
        tot = re.search(r"×\s*([\d,]+)", block)
        per = {d.strip(): int(n) for d, n in
               re.findall(r'district=\d+"[^>]*>\s*([^<]+?)\s*<b[^>]*>(\d+)</b>', block)}
        if tot:
            out[m.group(1)] = [m.group(2), int(tot.group(1).replace(",", "")), per]
    return out


CODE_RE = re.compile(r"(?i)(?:code\W*(\d{4})\b|\b(\d{4})\s*code\b)")


def hint_code(row: dict) -> str | None:
    m = CODE_RE.search(row.get("hint", ""))
    if m:
        return m.group(1) or m.group(2)
    if row.get("type_id") == "5":
        m = re.search(r"\b(\d{4})\b", row.get("hint", ""))
        return m.group(1) if m else None
    return None


def apply_codes(rows: list[dict], codes: dict[str, list]) -> list[str]:
    lines = []
    # точная привязка: id сейфа на silverpalace.life = id точки на silverpalace.gg
    by_gg = {re.sub(r"^[a-z]+", "", r["gg_id"]): r for r in rows if r.get("gg_id")}   # t11114501 -> 11114501
    exact = 0
    for lst in codes.values():
        for item in lst:
            code, gid = item if isinstance(item, tuple) else (item, "")
            r = by_gg.get(gid)
            if r is not None and hint_code(r) != code:
                old = hint_code(r)
                r["hint"] = r["hint"].replace(old, code) if old else \
                    (r["hint"] + "; " if r["hint"] else "") + f"Code: {code}"
                r["note"] = (r["note"] + "; " if r["note"] else "") + "код по silverpalace.life"
                lines.append(f"  #{r['id']}: код {code} по silverpalace.life" + (f" (был {old})" if old else ""))
                exact += 1
    if exact:
        lines.append(f"  кодов привязано точно по id точки: {exact}")
    codes = {d: [i[0] if isinstance(i, tuple) else i for i in lst] for d, lst in codes.items()}
    # где каждый код уже записан в базе (у сейфа в другом районе тоже считается: границы районов условны)
    safe_with = {hint_code(r): r for r in rows if r["type_id"] == "5" and hint_code(r)}
    for dist_en, lst in codes.items():
        dist_csv = DISTRICT_EN_CSV.get(dist_en, dist_en)
        safes = [r for r in rows if r["type_id"] == "5" and r["zone"].endswith(dist_csv)]
        have = {hint_code(r) for r in safes} - {None}
        # коды, записанные у других типов (часто сейф отмечен как сундук)
        elsewhere = {hint_code(r): r for r in rows
                     if r["zone"].endswith(dist_csv) and r["type_id"] != "5" and hint_code(r)}
        moved = [c for c in lst if c not in have and c in safe_with]
        for c in moved:
            lines.append(f"  {dist_en}: код {c} записан у сейфа #{safe_with[c]['id']} в районе «{safe_with[c]['zone']}»")
        missing = [c for c in lst if c not in have and c not in safe_with]
        no_code = [r for r in safes if not hint_code(r)]
        all_codes = {c for v in codes.values() for c in v}
        extra = sorted(c for c in have - set(lst) if c not in all_codes)
        if len(missing) == 1 and len(no_code) == 1:
            r = no_code[0]
            r["hint"] = (r["hint"] + "; " if r["hint"] else "") + f"Code: {missing[0]}"
            r["note"] = (r["note"] + "; " if r["note"] else "") + "код по silverpalace.life"
            lines.append(f"  {dist_en}: код {missing[0]} подставлен в #{r['id']}")
            missing = []
        for c in missing:
            where = f" (записан у #{elsewhere[c]['id']} {elsewhere[c]['type_en']})" if c in elsewhere else ""
            lines.append(f"  {dist_en}: код {c} есть на silverpalace.life, но не у сейфа в базе{where}")
        for c in extra:
            lines.append(f"  {dist_en}: код {c} в базе, но не в списке silverpalace.life")
    return lines


# ====================================================================== сведение

def match_radius(type_id: int, group: str) -> float:
    return TYPE_RADIUS.get(type_id, GROUP_RADIUS.get(group, MATCH_RADIUS))


def assign_pairs(cand: list[tuple[float, int, int]], limit: int = 200_000) -> list[tuple[int, int]]:
    """Пары (точка, запись) один-к-одному: в каждой связной группе — больше пар, при равенстве — меньше
    сумма расстояний. Жадный выбор ближайшей пары ошибается на рядах соседей: 106012 «забирал» #2843,
    и для #2844 пары не оставалось. Группы в базе маленькие; слишком большие — жадно по расстоянию."""
    parent: dict = {}

    def find(x):
        parent.setdefault(x, x)
        while parent[x] != x:
            parent[x] = parent[parent[x]]
            x = parent[x]
        return x

    for _, i, rid in cand:
        a, b = find(("p", i)), find(("r", rid))
        if a != b:
            parent[b] = a
    groups: dict = defaultdict(list)
    for e in sorted(cand):
        groups[find(("p", e[1]))].append(e)
    out = []
    for es in groups.values():
        pts_ = sorted({e[1] for e in es})
        combos = math.prod(1 + sum(1 for e in es if e[1] == i) for i in pts_)
        if combos > limit:
            used_p, used_r = set(), set()
            for _, i, rid in es:
                if i not in used_p and rid not in used_r:
                    used_p.add(i), used_r.add(rid), out.append((i, rid))
            continue
        best = [0, 0.0, []]

        def go(k, used, cost, cur):
            if k == len(pts_):
                if len(cur) > best[0] or (len(cur) == best[0] and cost < best[1] - 1e-9):
                    best[:] = [len(cur), cost, list(cur)]
                return
            for d, i, rid in es:
                if i == pts_[k] and rid not in used:
                    go(k + 1, used | {rid}, cost + d, cur + [(i, rid)])
            go(k + 1, used, cost, cur)

        go(0, frozenset(), 0.0, [])
        out += best[2]
    return out


def merge(rows: list[dict], pts: list[dict]) -> dict:
    """Сведение точек источников с базой.

    Порядок: источники по очереди (silverpalace.gg, tracker, wiki). Внутри источника:
      1) явная ссылка (номер трекера) или уже сохранённый id этого источника;
      2) копия точки трекера у вики (6000000000000+N), которой нет в базе, но на том же месте есть обычная
         точка вики того же вида, — пропускается (вики перечисляет такой сундук дважды, на двух этажах);
      3) по расстоянию — ОДИН-К-ОДНОМУ (assign_pairs: больше пар, затем меньше сумма расстояний; раньше брался
         ближайший для точек в порядке id, и соседняя точка «отнимала» пару у своей); кандидаты — записи той же
         группы типа, ещё не привязанные к этому источнику и без СВОЕГО id этого источника, радиус
         match_radius(); слой не сравнивается (у silverpalace.gg его нет, а у вики этаж бывает неверным);
      4) сундук того же типа ближе SAME_SPOT к уже привязанной записи — та же точка (второй id сайта);
      5) остальное — новые записи.
    """
    by_id = {int(r["id"]): r for r in rows}
    by_src_id = {("silverpalace.gg", r["gg_id"]): r for r in rows if r.get("gg_id")}
    by_src_id.update({("wiki", r["wiki_id"]): r for r in rows if r.get("wiki_id")})
    src_field = {"silverpalace.gg": "gg_id", "wiki": "wiki_id"}
    grid: dict[tuple, list[dict]] = defaultdict(list)

    def gkey(type_id: int) -> str:
        return MATCH_GROUP.get(type_id, str(type_id))

    def cell(x, y):
        return int(x // 16), int(y // 16)

    def near(x, y, radius):
        cx, cy = cell(x, y)
        k = int(radius // 16) + 1
        for dx in range(-k, k + 1):
            for dy in range(-k, k + 1):
                yield from grid.get((cx + dx, cy + dy), [])

    for r in rows:
        grid[cell(float(r["x"]), float(r["y"]))].append(r)
    claimed: dict[str, set[int]] = defaultdict(set)   # источник -> уже привязанные id базы
    next_id = max(by_id, default=0) + 1
    stats = Counter()
    added = []

    def attach(base, p):
        src = p["source"]
        claimed[src].add(int(base["id"]))
        srcs = [s for s in base["sources"].split(";") if s]
        if src not in srcs:
            base["sources"] = ";".join(srcs + [src])
        if src == "silverpalace.gg":
            base["gg_id"] = base["gg_id"] or p["sid"]
            base["street"] = base["street"] or p["street"]
            by_src_id[(src, p["sid"])] = base
        elif src == "wiki":
            base["wiki_id"] = base["wiki_id"] or p["sid"]
            by_src_id[(src, p["sid"])] = base
            if p["layer"] == "sewer" and base["layer"] != "sewer":
                stats["wiki: слой исправлен на канализацию"] += 1
                base["layer"] = "sewer"
        elif src == "tracker" and p["status"] and p["status"] != base["status"]:
            stats[f"tracker: статус {base['status'] or '—'} → {p['status']}"] += 1
            base["status"] = p["status"]
        stats[f"{src}: совпало"] += 1

    def add_new(p):
        nonlocal next_id
        src = p["source"]
        if src == "tracker":
            new_id = int(p["sid"])
        else:
            new_id, next_id = next_id, next_id + 1
        dist_csv = DISTRICT_EN_CSV.get(p["district"], p["district"])
        zone = ("Канализация · " + dist_csv if p["layer"] == "sewer" and dist_csv else
                dist_csv or ("Канализация" if p["layer"] == "sewer" else ""))
        row = {"id": str(new_id), "x": f"{p['x']:.1f}", "y": f"{p['y']:.1f}", "z": "-1" if p["layer"] == "sewer" else "0",
               "zone": zone, "type_id": str(p["type_id"]), "type_ru": p["type_ru"],
               "status": p["status"] or "site", "hint": p["hint"],
               "note": "" if p["layer"] == "sewer" or src == "wiki" else "слой не указан в источнике",
               "type_en": p["type_en"], "layer": p["layer"], "sources": src,
               "gg_id": p["sid"] if src == "silverpalace.gg" else "", "wiki_id": p["sid"] if src == "wiki" else "",
               "street": p["street"]}
        rows.append(row)
        by_id[new_id] = row
        by_src_id[(src, p["sid"])] = row
        grid[cell(p["x"], p["y"])].append(row)
        claimed[src].add(new_id)
        added.append(row)
        stats[f"{src}: добавлено"] += 1

    by_source: dict[str, list[dict]] = defaultdict(list)
    for p in pts:
        by_source[p["source"]].append(p)
    for src in sorted(by_source):
        todo = []
        own = by_source[src]
        for p in sorted(own, key=lambda p: p["sid"]):
            base = None
            if p["link_id"] is not None and p["link_id"] in by_id:
                base = by_id[p["link_id"]]
            if base is None:
                base = by_src_id.get((src, p["sid"]))
            if base is not None:
                attach(base, p)
                continue
            if src == "wiki" and p["link_id"] is not None and any(
                    q is not p and q["link_id"] is None and gkey(q["type_id"]) == gkey(p["type_id"])
                    and math.hypot(q["x"] - p["x"], q["y"] - p["y"]) <= SAME_SPOT for q in own):
                stats["wiki: копия точки трекера на том же месте, пропущена"] += 1
                continue
            todo.append(p)
        # по расстоянию, один-к-одному
        field = src_field.get(src)
        cand = []
        for i, p in enumerate(todo):
            radius = match_radius(p["type_id"], gkey(p["type_id"]))
            for r in near(p["x"], p["y"], radius):
                if int(r["id"]) in claimed[src] or gkey(int(r["type_id"])) != gkey(p["type_id"]):
                    continue
                if field and r.get(field):        # у записи уже есть другая точка этого источника
                    continue
                d = math.hypot(float(r["x"]) - p["x"], float(r["y"]) - p["y"])
                if d <= radius:
                    cand.append((d, i, int(r["id"])))
        done: dict[int, dict] = {}
        for i, rid in assign_pairs(cand):
            done[i] = by_id[rid]
            attach(by_id[rid], todo[i])
        for i, p in enumerate(todo):
            if i in done:
                continue
            same = None
            if p["type_id"] in CHEST_TYPES:
                for r in near(p["x"], p["y"], SAME_SPOT):
                    if (int(r["type_id"]) == p["type_id"] and r["layer"] == p["layer"]
                            and math.hypot(float(r["x"]) - p["x"], float(r["y"]) - p["y"]) <= SAME_SPOT):
                        same = r
                        break
            if same is not None:
                stats[f"{src}: второй id сундука на том же месте"] += 1
                srcs = [s for s in same["sources"].split(";") if s]
                if src not in srcs:
                    same["sources"] = ";".join(srcs + [src])
                by_src_id[(src, p["sid"])] = same
                continue
            add_new(p)
    return {"stats": stats, "added": added}


def fill_districts(rows: list[dict]) -> int:
    """Новым точкам без района (вики) — район ближайшей точки базы."""
    known = [r for r in rows if r["zone"] and r["zone"] != "Канализация"]
    fixed = 0
    for r in rows:
        if r["zone"] and r["zone"] != "Канализация":
            continue
        x, y = float(r["x"]), float(r["y"])
        near = min(known, key=lambda k: (float(k["x"]) - x) ** 2 + (float(k["y"]) - y) ** 2)
        d = near["zone"].removeprefix("Канализация · ")
        r["zone"] = ("Канализация · " + d) if r["layer"] == "sewer" else d
        fixed += 1
    return fixed


# ====================================================================== тайлы

PROGRESS = print   # программа подменяет на свою функцию, чтобы показывать ход в окне


def download_tiles(dest: Path) -> int:
    """silverpalace.gg /map/t/{row}_{col}.webp (1024 px) -> dest/{col-2}_{row-2}.webp в координатах базы."""
    dest.mkdir(parents=True, exist_ok=True)
    n = 0
    for row in range(2, 6):
        for col in range(2, 8):
            url = f"{GG_SITE}/map/t/{row}_{col}.webp"
            req = urllib.request.Request(url, headers={"User-Agent": USER_AGENT})
            with urllib.request.urlopen(req, timeout=30) as resp:
                data = resp.read()
            if data[:4] != b"RIFF" or data[8:12] != b"WEBP":
                raise RuntimeError(f"{url}: ответ не похож на WebP")
            (dest / f"{col - 2}_{row - 2}.webp").write_bytes(data)
            n += 1
            PROGRESS(f"Карта: тайл {n}/24")
    return n


# ====================================================================== main

def main(argv=None) -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--base", default="markers_cleaned.csv")
    ap.add_argument("--out", default="markers_merged.csv")
    ap.add_argument("--only", default="gg,wiki,life", help="источники через запятую: gg, wiki, life")
    ap.add_argument("--tracker", help="markers.json трекера, сохранённый вручную из браузера")
    ap.add_argument("--gg-bundle", help="сохранённый JS-чанк карты silverpalace.gg (без сети)")
    ap.add_argument("--wiki-json", help="сохранённый city.json вики (без сети)")
    ap.add_argument("--items", action="store_true", help="также предметы, еда, материалы")
    ap.add_argument("--tiles", action="store_true", help="также скачать эталонную карту")
    ap.add_argument("--tiles-only", action="store_true")
    ap.add_argument("--tiles-dir")
    ap.add_argument("--report", default="merge_report.txt")
    a = ap.parse_args(argv)

    if a.tiles or a.tiles_only:
        if a.tiles_dir:
            tdir = Path(a.tiles_dir)
        else:
            from .paths import map_tiles_write_dir
            tdir = map_tiles_write_dir()
        PROGRESS(f"Карта -> {tdir}")
        PROGRESS(f"Готово: {download_tiles(tdir)} тайлов")
        if a.tiles_only:
            return 0

    only = {s.strip() for s in a.only.split(",") if s.strip()}
    unknown: Counter = Counter()
    pts: list[dict] = []
    report = [f"Сведение {datetime.now():%Y-%m-%d %H:%M}"]

    if "gg" in only:
        PROGRESS("Точки: silverpalace.gg…")
        try:
            src, js = (a.gg_bundle, Path(a.gg_bundle).read_text(encoding="utf-8")) if a.gg_bundle else gg_find_bundle()
            got = gg_points(js, a.items, unknown)
            pts += got
            report.append(f"silverpalace.gg: {len(got)} точек ({src})")
        except Exception as exc:  # noqa: BLE001
            report.append(f"silverpalace.gg: ОШИБКА {exc}")
    if "wiki" in only:
        PROGRESS("Точки: silverpalacegame.wiki…")
        try:
            if a.wiki_json:
                data, cats = json.loads(Path(a.wiki_json).read_text(encoding="utf-8")), WIKI_CATS
            else:
                data, cats = json.loads(http_get(WIKI_SITE + "/data/map/city.json")), wiki_categories()
            got = wiki_points(data, cats, a.items, unknown)
            pts += got
            report.append(f"silverpalacegame.wiki: {len(got)} точек, категорий {len(cats)}")
        except Exception as exc:  # noqa: BLE001
            report.append(f"silverpalacegame.wiki: ОШИБКА {exc}")
    if a.tracker:
        try:
            got = tracker_points(Path(a.tracker), unknown)
            pts += got
            report.append(f"silverpalacetracker.com (файл): {len(got)} точек")
        except Exception as exc:  # noqa: BLE001
            report.append(f"silverpalacetracker.com: ОШИБКА чтения файла {exc}")

    with open(a.base, encoding="utf-8-sig", newline="") as fh:
        rows = [dict(r) for r in csv.DictReader(fh)]
    base_n = len(rows)
    for r in rows:
        for f in FIELDS:
            r.setdefault(f, "")
        if "site_id" in r and r["site_id"] and not r["gg_id"]:   # формат прошлой версии импорта
            r["gg_id"] = r.pop("site_id")
        if not r["sources"]:
            r["sources"] = "tracker" if int(r["id"]) < 100000 else "local"

    info = merge(rows, pts)
    fixed = fill_districts(rows)

    if "life" in only:
        PROGRESS("Коды сейфов и задания исследования: silverpalace.life…")
        try:
            life_html = http_get(LIFE_URL)
            try:
                expl = life_exploration(life_html)
                if len(expl) >= 20:
                    from .exploration import save as save_exploration
                    save_exploration(expl)
                    report.append(f"silverpalace.life: заданий исследования {sum(v[1] for v in expl.values())} "
                                  f"в {len(expl)} видах (сохранено в exploration.json)")
            except Exception as exc:  # noqa: BLE001
                report.append(f"silverpalace.life: задания исследования не прочитаны ({exc})")
            codes = life_codes(life_html)
            report.append(f"silverpalace.life: кодов сейфов {sum(map(len, codes.values()))} в {len(codes)} районах")
            report += apply_codes(rows, codes) or ["  все коды сейфов в базе совпадают"]
        except Exception as exc:  # noqa: BLE001
            report.append(f"silverpalace.life: ОШИБКА {exc}")

    out = Path(a.out)
    out.parent.mkdir(parents=True, exist_ok=True)
    Path(a.report).parent.mkdir(parents=True, exist_ok=True)
    if out.exists() and out.resolve() == Path(a.base).resolve():
        bak = out.with_name(f"{out.stem}.bak-{datetime.now():%Y%m%d-%H%M%S}{out.suffix}")
        bak.write_bytes(Path(a.base).read_bytes())
        report.append(f"Резервная копия базы: {bak.name}")
    with out.open("w", encoding="utf-8-sig", newline="") as fh:
        w = csv.DictWriter(fh, fieldnames=FIELDS, extrasaction="ignore")
        w.writeheader()
        w.writerows(rows)

    st = info["stats"]
    report.append(f"\nБыло записей: {base_n}, стало: {len(rows)} -> {out}")
    report += [f"  {k}: {v}" for k, v in sorted(st.items())]
    if fixed:
        report.append(f"  район определён по соседям: {fixed}")
    conf = Counter(len([s for s in r["sources"].split(";") if s]) for r in rows)
    report.append("Подтверждений на точку: " + ", ".join(f"{k} ист. — {v}" for k, v in sorted(conf.items())))
    if unknown:
        report.append("Незнакомые категории (пропущены): " + str(dict(unknown)))
    report.append("\nДобавлено по типам: " + str(dict(Counter(r["type_en"] for r in info["added"]))))
    Path(a.report).write_text("\n".join(report), encoding="utf-8")
    PROGRESS("\n".join(report[:40]))
    PROGRESS(f"\nПолный отчёт: {a.report}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
