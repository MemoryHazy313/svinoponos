"""Официальные русские названия из игры (по русской версии silverpalace.life) и сопоставления.

В markers_cleaned.csv названия взяты из перевода трекера («Богатый сундук», «Луг»),
а в игре они другие («Изысканный сундук», «Мэдоу»). В интерфейсе показываем игровые.
"""
from __future__ import annotations

# type_en (как в CSV) -> название в игре
TYPE_RU = {
    "Treasure": "Сундук",
    "Basic Chest": "Обычный сундук",
    "Fine Chest": "Изысканный сундук",
    "Luxury Chest": "Великолепный сундук",
    "Challenger's Lockbox": "Сейф-головоломка",
    "Puzzles (Mini Enigma)": "Мини-загадка",
    "Wallborne Maze": "Настенный лабиринт",
    "Lighting Recalibration": "Настройка освещения",
    "Streetscape Recreation": "Воссоздание улиц",
    "Grid Shutdown": "Отключение энергосети",
    "Contamination Clearance": "Зачистка заражённой области",
    "Rescue Hostages": "Спасение заложников",
    "Powerful Adversary": "Грозный противник",
    "Festive Chests": "Праздничный сундук",
    "Lost Packages": "Потерянная посылка",
    "Postbox": "Почтовый ящик",
    "Voltacell Containment": "Поимка энергоклетки",
    "Documents & Notes": "Документы и записки",
    "Pictures": "Картины",
    "City Errands": "Обычные поручения",
    "Spinotrode Reactivation": "Перезапуск спинотрода",
    "Joint Patrol": "Совместный патруль",
    "Collective Nightmares": "Всеобщий кошмар",
    "Corrupting Tide": "Волна скверны",
    "Ruins Restoration": "Восстановление руин",
    "Mislocked Electric Gate Override": "Электрический затвор",
    "Old Tales": "Старые истории",
    "Untold Cases": "Нераскрытые дела",
    "Evidence": "Улики",
    "Cognito Pin": "Аднотация",
    "Streetside Gossip": "Уличные слухи",
    "Special Response": "Особые меры",
    "Feline Breakout": "Кошачий побег",
    "Royal Equestrian Tournament": "Королевский турнир",
    "Shops": "Магазин",
    "Auto Vendor": "Автомат",
    "Sewer Entrance/Exit": "Вход в канализацию",
}

# район: английское название / название из CSV -> название в игре
DISTRICT_EN_RU = {
    "Riverside": "Риверсайд",
    "Felix": "Феликс",
    "Meadow": "Мэдоу",
    "Bridgehead": "Бриджхед",
    "Boutique": "Модный квартал",
    "Sentinel": "Дозорный квартал",
    "Finance Quarter": "Финансовый квартал",
    "First Crown": "Первая Корона",
    "UMI Branch Quarter": "Квартал филиала ЕДК",
    "Central Toroid": "Центральный тороид",
    "North Church Quarter": "Северный церковный квартал",
    "South Church Quarter": "Южный церковный квартал",
}
CSV_DISTRICT_EN = {
    "Набережная": "Riverside",
    "Феликс": "Felix",
    "Луг": "Meadow",
    "Мостовой форпост": "Bridgehead",
    "Бутик": "Boutique",
    "Страж": "Sentinel",
    "Финансовый квартал": "Finance Quarter",
    "Первая корона": "First Crown",
    "Квартал филиала UMI": "UMI Branch Quarter",
    "Центральный тороид": "Central Toroid",
    "Центральное кольцо": "Central Toroid",
    "Северный церковный квартал": "North Church Quarter",
    "Северный церковный": "North Church Quarter",
    "Южный церковный квартал": "South Church Quarter",
    "Южный церковный": "South Church Quarter",
    "Филиал UMI": "UMI Branch Quarter",
}


def district_ru(name: str) -> str:
    """Название района как в игре, из любого варианта (CSV, английский)."""
    if name in DISTRICT_EN_RU:
        return DISTRICT_EN_RU[name]
    en = CSV_DISTRICT_EN.get(name)
    return DISTRICT_EN_RU.get(en, name) if en else name


def district_en(name: str) -> str:
    if name in DISTRICT_EN_RU:
        return name
    return CSV_DISTRICT_EN.get(name, name)


def type_ru(type_en: str, fallback: str = "") -> str:
    return TYPE_RU.get(type_en, fallback or type_en)


# группы для оформления и пресетов
GROUPS = {
    "chest": {1, 2, 3, 4, 16},
    "safe": {5},
    "puzzle": {6, 7, 8, 9, 10, 19, 48, 53},
    "combat": {12, 14, 15, 49, 50, 51},
    "mail": {17, 18},
    "lore": {21, 22, 26, 60, 61, 64},
    "other": set(),
}
GROUP_RU = {"chest": "Сундуки", "safe": "Сейфы", "puzzle": "Загадки", "combat": "Бои",
            "mail": "Посылки и почта", "lore": "Документы и поручения", "other": "Прочее"}


def group_of(type_id: int) -> str:
    for g, ids in GROUPS.items():
        if type_id in ids:
            return g
    return "other"


# ------------------------------------------------------------------ где точка относительно здания
import re as _re

_PLACE = [
    (_re.compile(r"(?i)\b(roof|rooftop|on top of|крыш)"), "на крыше"),
    (_re.compile(r"(?i)\b(tower|башн|bell)"), "на башне"),
    (_re.compile(r"(?i)\b(balcon|балкон|porch|terrace|террас)"), "на балконе"),
    (_re.compile(r"(?i)(underground|sewer|канализ|подвал|basement)"), "под землёй"),
    (_re.compile(r"(?i)\b(inside|indoors|in the house|room|interior|внутри|в здании|window|окн)"), "внутри здания"),
    (_re.compile(r"(?i)\b(upstairs|up the stairs|по лестнице|наверх|above|zipline|ascent device|grapple)"), "наверху"),
]
_FLOOR = _re.compile(r"(?i)\b(\d)\s*(?:st|nd|rd|th|n)?\s*floor|(\d)\s*(?:-?й)?\s*этаж|last floor|"
                    r"\b(first|second|third|fourth|fifth)\s+floor|\b(top|upper)\s+floor")
_WORD_FLOOR = {"first": "1", "second": "2", "third": "3", "fourth": "4", "fifth": "5"}


def place_badge(hint: str, layer: str = "surface") -> str:
    """Короткая пометка для карточки и стрелки: «на крыше», «2-й этаж», «внутри здания»…"""
    if layer == "sewer":
        return "в канализации"
    h = hint or ""
    m = _FLOOR.search(h)
    if m:
        n = m.group(1) or m.group(2) or _WORD_FLOOR.get((m.group(3) or "").lower(), "")
        return f"{n}-й этаж" if n else "верхний этаж"
    for rx, text in _PLACE:
        if rx.search(h):
            return text
    return ""


def level_of(hint: str, layer: str = "surface") -> str:
    """Грубый «уровень» точки по подсказке: ground — на земле, indoor — в здании (в т.ч. 1-й этаж),
    elevated — крыша, башня, балкон, верхние этажи, underground — подвал и канализация.
    Реальной высоты в базе нет (z = 0 у всех точек поверхности), поэтому берём то, что сообщество написало в подсказках."""
    badge = place_badge(hint, layer)
    if badge in ("в канализации", "под землёй"):
        return "underground"
    if badge in ("на крыше", "на башне", "на балконе", "верхний этаж", "наверху"):
        return "elevated"
    if badge.endswith("-й этаж"):
        return "indoor" if badge.startswith("1-") else "elevated"
    if badge == "внутри здания":
        return "indoor"
    return "ground"
