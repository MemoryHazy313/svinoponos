"""Язык интерфейса: русский или английский.

Тексты в коде написаны по-русски. При выборе английского они переводятся «на лету»: словарь RU_EN
(целые строки и их куски) применяется ко всему, что попадает в виджеты Qt (конструкторы, setText,
подсказки, заголовки, элементы списков и т. п.). Для английского режима названия типов и районов
берутся из базы точек (type_en / district_en).
"""
from __future__ import annotations

import locale
import os
import re

LANG = "ru"
_CYR = re.compile("[А-Яа-яЁё]")
RAW = "\u200b"                           # префикс «не переводить»
_cache: dict[str, str] = {}
_installed = False

LANGS = {"ru": "Русский", "en": "English"}


def resolve(choice: str | None) -> str:
    """'auto' / None → язык системы (русский или английский), иначе 'ru' / 'en'."""
    if choice in LANGS:
        return choice
    env = os.environ.get("SVINOPONOS_LANG")
    if env in LANGS:
        return env
    try:
        name = (locale.getlocale()[0] or "") or os.environ.get("LANG", "")
        if not name and os.name == "nt":
            import ctypes
            lid = ctypes.windll.kernel32.GetUserDefaultUILanguage()
            return "ru" if (lid & 0x3FF) == 0x19 else "en"
    except Exception:  # noqa: BLE001
        name = ""
    return "ru" if name.lower().startswith(("ru", "russian")) else "en"


def is_en() -> bool:
    return LANG == "en"


def tr(s):
    """Перевод строки на текущий язык; не-строки и русский режим возвращаются как есть."""
    if LANG != "en" or not isinstance(s, str) or not s or not _CYR.search(s):
        return s.lstrip(RAW) if isinstance(s, str) and s.startswith(RAW) else s
    if s.startswith(RAW):                 # строка уже на нужных языках — не переводим
        return s[1:]
    hit = _cache.get(s)
    if hit is not None:
        return hit
    out = RU_EN.get(s)
    if out is None:
        out = s
        for rx, rep in PATTERNS:
            out = rx.sub(rep, out)
        for key in _KEYS:
            if key in out:
                out = out.replace(key, RU_EN[key])
    if len(_cache) < 5000:
        _cache[s] = out
    return out


# ------------------------------------------------------------------ перевод
RU_EN: dict[str, str] = {
    # вкладки и верхняя панель
    "Карта": "Map", "Маркеры": "Markers", "Горячие клавиши": "Hotkeys",
    "↶  Отменить  Ctrl+Z": "↶  Undo  Ctrl+Z",
    "Журнал находок ведётся отдельно для каждого UID": "Progress is saved separately for each UID",
    "Ввести UID вручную": "Enter UID manually",
    "Игра": "Game", "Позиция": "Position", "Прогресс": "Progress",
    "Исследование города по районам — как считает игра": "City exploration by district, as the game counts it",
    "Стрелка": "Arrow", "Стрелка с расстоянием поверх игры": "Arrow with distance over the game",
    "Мини-карта": "Minimap", "Точки и линия к цели прямо поверх мини-карты игры": "Markers and a line to the target right on the game minimap",
    "▶  Старт": "▶  Start", "■  Стоп": "■  Stop", "▶ Старт": "▶ Start",
    # меню «⋯»
    "Калибровка областей экрана…": "Calibrate screen areas…",
    "Обновить точки и карту из интернета…": "Update markers and map from the internet…",
    "Перенести отметки из файла…": "Import progress from a file…",
    "Вставить номера взятых точек…": "Paste numbers of collected markers…",
    "Копия журнала": "Back up progress", "Восстановить из копии…": "Restore from backup…",
    "Открыть другую базу точек…": "Open another markers file…",
    "Открыть папку с данными": "Open data folder", "Мастер первого запуска…": "First-run wizard…",
    "О программе": "About",
    # левая панель
    "МАРШРУТ": "ROUTE", "СЛОЙ": "LAYER", "РАЙОН": "DISTRICT", "ЦЕЛЬ": "TARGET", "ОЧЕРЕДЬ": "QUEUE",
    "Эффективный способ сделать 100%": "Most efficient way to 100%",
    "Сундуки": "Chests", "100% исследования": "100% exploration",
    "Сундуки и почтовые ящики": "Chests and postboxes", "Посылки": "Parcels",
    "Сундуки, сейфы и загадки": "Chests, safes and puzzles", "Все награды": "All rewards",
    "Поверхность": "Surface", "Канализация": "Sewer",
    "Автоотметка сбора": "Auto-mark collected",
    "Отмечать точку взятой, когда рядом с ней появляется уведомление о награде":
        "Mark a marker as collected when a reward notification appears near it",
    "Коды сейфов": "Safe codes", "Дополнительно": "Advanced",
    "Удержание цели": "Target hold", "Какие точки вести": "Which markers to follow",
    "Порядок обхода": "Route order", "По плану «от точки к точке»": "Follow the plan, point to point",
    "Всегда к ближайшей": "Always the nearest",
    "Пересчитать маршрут": "Recalculate route",
    "Построить порядок обхода заново от вашей позиции": "Rebuild the visiting order from your position",
    "Нагрузка на процессор": "CPU load", "Авто (под ваш компьютер)": "Auto (matches your PC)",
    "Минимальная (меньше влияет на FPS)": "Minimal (least impact on FPS)", "Без ограничений": "Unlimited",
    "Применяется сразу к частоте опроса, к потокам распознавания — при следующем «Старт»":
        "Polling rate changes at once; recognition threads change on the next Start",
    "Показывать взятые на карте": "Show collected on the map",
    "Прогресс маршрута": "Route progress",
    "выключено": "off", "Все районы": "All districts",
    # карточка цели
    "✓  Взято        Ctrl+Alt+F8": "✓  Collected        Ctrl+Alt+F8",
    "Отложить": "Postpone", "Нет на месте": "Not there",
    "Ctrl+Alt+F9 — точка уйдёт в конец очереди": "Ctrl+Alt+F9: the marker moves to the end of the queue",
    "Убрать в «На проверке» — из очереди до вашего решения": "Move to “Under review”: out of the queue until you decide",
    "Показать на карте": "Show on map", "Вернуть маршрут": "Back to route",
    "Снять ручной выбор цели и вернуться к маршруту": "Clear the manual target and go back to the route",
    "Осталось": "Remaining", "Отложено": "Postponed", "На проверке": "Under review", "Взято": "Collected",
    "🔍  #2401, код, район, подсказка…": "🔍  #2401, code, district, hint…",
    "Нет подходящих точек": "No matching markers", "Поменяйте маршрут, район или слой": "Change the route, district or layer",
    "закреплена вручную": "pinned manually", "ближайшая": "nearest", "по плану": "by plan",
    "позиция неизвестна": "position unknown",
    "Нет цели": "No target",
    # статусы и сообщения
    "Журнал находок": "Progress",
    "Не удалось рассчитать маршрут": "Could not calculate the route",
    "Пересчитываю маршрут…": "Recalculating the route…", "Порядок: к ближайшей точке": "Order: to the nearest marker",
    "Считаю порядок обхода…": "Calculating the visiting order…",
    "Нагрузка на процессор изменена. Потоки распознавания обновятся при следующем «Старт».":
        "CPU load changed. Recognition threads will update on the next Start.",
    "Осталось по плану: ": "Left on the plan: ", ", путь ≈ ": ", path ≈ ", " тыс. ед.": "k units",
    "\nПлан короче «к ближайшей» примерно на ": "\nThe plan is shorter than “nearest first” by about ",
    " осталось из ": " left of ", " из ": " of ", " ед. по прямой": " units straight-line", " ед.": " units",
    "≈ ": "≈ ",
    "код ": "code ", "Статус в базе: ": "Status in database: ", " · подтверждают ": " · confirmed by ",
    "Автоотметка: #": "Auto-marked: #", ". Ctrl+Z — отменить": ". Ctrl+Z to undo", "». Ctrl+Z — отменить": "”. Ctrl+Z to undo",
    "Ctrl+Z — отменить": "Ctrl+Z to undo",
    "Отменено: #": "Undone: #", " снова «": " is back: “",
    "Позиция задана вручную: ": "Position set manually: ",
    "в здании": "indoors", "на улице": "outdoors",
    "Профиль: ": "Profile: ", "локальный": "local", "Без UID (локальный)": "No UID (local)",
    "Копия журнала: ": "Backup: ",
    "UID из 10 цифр (левый нижний угол экрана игры):": "10-digit UID (bottom-left corner of the game screen):",
    "Нужен UID из 10 цифр": "A 10-digit UID is required",
    "Копии": "Backups", "Копий этого профиля ещё нет": "This profile has no backups yet",
    "Восстановить": "Restore", "Копия (текущий журнал тоже сохранится в копию):": "Backup (the current progress is backed up too):",
    "База точек": "Markers database",
    "Не нашёл markers_cleaned.csv рядом с программой. Укажите файл.": "Could not find markers_cleaned.csv next to the program. Please choose the file.",
    "Не удалось прочитать ": "Could not read ", "База: ": "Database: ", ", точек ": ", markers ",
    ", пропущено строк ": ", skipped rows ", " (подробности в журнале)": " (see the log for details)",
    # импорт отметок
    "Файл с отметками": "Progress file", "Файлы отметок (*.json *.csv *.txt *.bak);;Все файлы (*)": "Progress files (*.json *.csv *.txt *.bak);;All files (*)",
    "Перенос отметок": "Import progress", "Номера взятых точек": "Collected marker numbers",
    "Номера точек через пробел, запятую или с новой строки (можно #2401, id silverpalace.gg или вики):":
        "Marker numbers separated by spaces, commas or new lines (#2401, silverpalace.gg id or wiki id are fine):",
    "\nЗаписей: ": "\nEntries: ", ". Ни одна не нашлась в базе точек.": ". None were found in the markers database.",
    "\n\nЗаписей: ": "\n\nEntries: ", "\nНайдено в базе: ": "\nFound in database: ", "  (взято ": "  (collected ",
    ", отложено ": ", postponed ", ", на проверке ": ", under review ", ")\nНе найдено: ": ")\nNot found: ",
    "\n\nПеренести в профиль ": "\n\nImport into profile ", "? Перед переносом сделаю копию журнала; уже взятые точки не изменятся.":
        "? A backup of your progress is made first; markers already collected stay as they are.",
    "без UID": "no UID", "Перенесено отметок: ": "Entries imported: ",
    "Найден старый журнал": "Saved progress found", "Нашёл журнал другой программы:\n": "Found a saved progress file:\n",
    "\n\nПеренести из него отметки?": "\n\nImport its entries?",
    # статусная строка игры
    "Готовлю карту…": "Preparing the map…", "Жду игру": "Waiting for the game", "OCR недоступен": "OCR unavailable",
    "UID не читается": "UID not readable", "Игра не в фокусе": "Game not in focus", "Ищу позицию": "Locating…",
    "Нет карты": "No map", "Позиция найдена": "Position found", "Ошибка": "Error", "Только Windows": "Windows only",
    "Игра активна": "Game active",
    "UID не читается — проверьте область в «Калибровке»": "UID not readable: check the area in Calibration",
    "Чтение экрана работает только в Windows": "Screen reading works only on Windows",
    "Эталонная карта не готова": "The reference map is not ready",
    "Шаблоны компаса не найдены — курс в помещениях не определяется": "Compass templates not found: heading indoors is unavailable",
    "Пауза: окно игры не активно": "Paused: the game window is not active",
    " · улиц не видно, курс по компасу": " · streets not visible, heading from the compass",
    "Мини-карты не видно — откройте карту (M), чтобы уточнить позицию": "Minimap not visible: open the map (M) to refine the position",
    "Позиция взята с экрана карты": "Position taken from the map screen",
    "Ошибка OCR: ": "OCR error: ", "Ошибка мини-карты: ": "Minimap error: ",
    "Горячие клавиши заняты другой программой: ": "Hotkeys used by another program: ",
    "Не удалось скрыть наложение от захвата экрана (нужна Windows 10 2004 или новее)":
        "Could not hide the overlay from screen capture (Windows 10 2004 or newer is required)",
    "вкл": "on", "выкл": "off",
    "Читать мини-карту и UID, пока игра в фокусе · ": "Read the minimap and UID while the game is in focus · ",
    "Стрелка с расстоянием поверх игры · ": "Arrow with distance over the game · ",
    "Точки и линия к цели прямо поверх мини-карты игры · ": "Markers and a line to the target on the game minimap · ",
    "✓  Взято        ": "✓  Collected        ", " — точка уйдёт в конец очереди": ": the marker moves to the end of the queue",
    " — убрать в «На проверке», из очереди до вашего решения": ": move to “Under review”, out of the queue until you decide",
    # обновление данных
    "Обновить точки с сайтов-источников?": "Update markers from the source sites?",
    "Карта города и база точек уже встроены в программу — для работы интернет не нужен.":
        "The city map and the markers database are already built in: no internet is needed to use the program.",
    "Источники: silverpalace.gg, silverpalacegame.wiki, silverpalace.life (из некоторых стран они недоступны — тогда просто продолжайте пользоваться встроенной базой). Ваш журнал и профили не отправляются никуда.":
        "Sources: silverpalace.gg, silverpalacegame.wiki, silverpalace.life (they are unavailable in some countries; just keep using the built-in data then). Your progress and profiles are not sent anywhere.",
    "Похоже, это первый запуск.\n\n": "This looks like the first run.\n\n",
    "Обновление": "Update", "Подключаюсь…": "Connecting…", "\n\nПолный отчёт: ": "\n\nFull report: ",
    "Обновление готово": "Update finished", "Калибровка сохранена": "Calibration saved",
    "Обновление не удалось:\n": "The update failed:\n", "Ошибка обновления": "Update error",
    "Нет связи или сайт изменился:\n": "No connection or the site has changed:\n",
    # о программе
    "Открытый навигатор по точкам Silver Palace.": "An open-source navigator for Silver Palace markers.",
    "Читает только изображение на экране: мини-карту и UID. Память игры не читается, команды в игру не отправляются, кадры не сохраняются.":
        "It only reads the image on screen: the minimap and the UID. Game memory is not read, no input is sent to the game, and frames are not saved.",
    "Данные: ": "Data: ", "<br>Профили: ": "<br>Profiles: ",
    "<br><br>Точки: silverpalacetracker.com, silverpalace.gg, silverpalacegame.wiki, silverpalace.life.<br>Silver Palace и игровые материалы принадлежат их правообладателям.":
        "<br><br>Markers: silverpalacetracker.com, silverpalace.gg, silverpalacegame.wiki, silverpalace.life.<br>Silver Palace and its game materials belong to their respective owners.",
    "Запуск": "Start",
    # источники достоверности
    "Проверенные": "Verified", "От сообщества": "Community", "Ждут проверки": "Awaiting review",
    "Новые с сайтов": "New from sites", "Спорные": "Disputed",
    # слои и места
    "на крыше": "on the roof", "на башне": "in a tower", "на балконе": "on a balcony", "под землёй": "underground",
    "внутри здания": "inside a building", "наверху": "upstairs", "в канализации": "in the sewer",
    "верхний этаж": "top floor",
    # прогресс
    "Прогресс исследования города": "City exploration progress",
    "Что засчитывает игра в «Исследование города». «взято / всего в районе» — по вашему журналу. Оранжевым — в базе точек меньше, чем заданий в игре: часть точек ещё не известна сообществу.":
        "What the game counts for “City exploration”. “collected / total in district” comes from your progress. Orange means the markers database has fewer markers than the game has tasks: some are not known to the community yet.",
    "Итого": "Total", "Весь город": "Whole city", "Весь город: ": "Whole city: ",
    "Вести по маршруту «Эффективный способ сделать 100%»": "Follow the route “Most efficient way to 100%”",
    "Закрыть": "Close", "В базе точек только ": "The database has only ",
    "Опасная личность": "Perilous Personage", "Аднотация": "Cognito Pin", "Зачистка квартала": "Borough Blitz",
    "Мини-загадка": "Mini Enigma", "Обычные поручения": "Casual Commissions", "Переработка ресурсов": "Resource Recycle",
    "Потерянная посылка": "Lost Package", "Уличные слухи": "Streetside Gossip", "Кризис разрешён": "Crisis Resolved",
    "Всеобщий кошмар": "Collective Nightmares",
    # мастер первого запуска
    "Добро пожаловать в SvinoPonos": "Welcome to SvinoPonos", "Настроим за пару минут": "Set up in a couple of minutes",
    "SvinoPonos смотрит только на экран: мини-карту, UID и уведомления о наградах. Память игры не читается, команды в игру не отправляются, кадры не сохраняются.":
        "SvinoPonos only looks at the screen: the minimap, the UID and reward notifications. Game memory is not read, no input is sent to the game, and frames are not saved.",
    "Карта и точки": "Map and markers",
    "Скачаю карту города (≈4 МБ) и свежие точки с silverpalace.gg, вики и silverpalace.life. Без карты позиция по мини-карте не определяется.":
        "Downloads the city map (≈4 MB) and fresh markers from silverpalace.gg, the wiki and silverpalace.life. Without the map the minimap position cannot be found.",
    "Скачать": "Download", "Калибровка": "Calibration",
    "Покажите, где на экране UID и мини-карта. Для 1920×1080 всё уже настроено — достаточно нажать «Проверить».":
        "Show where the UID and the minimap are on screen. For 1920×1080 everything is already set: just press Check.",
    "Открыть": "Open", "Старые журналы": "Saved progress",
    "Перенесу отметки из файла профиля или списка номеров — каждая точка сопоставится с основной базой.":
        "Imports progress from a profile file or a list of numbers; every entry is matched against the main database.",
    "Перенести…": "Import…", "Как играть": "How to play",
    "Игра — в режиме «Окно без рамки». Нажмите «▶ Старт» и вернитесь в игру. Ctrl+Alt+F8 — взято, Ctrl+Alt+F9 — отложить (меняются во вкладке «Горячие клавиши»), Ctrl+Z в окне — отменить. Сундуки отмечаются сами, когда рядом появляется уведомление о награде.":
        "Run the game in borderless window mode. Press “▶ Start” and go back to the game. Ctrl+Alt+F8: collected, Ctrl+Alt+F9: postpone (changeable in the Hotkeys tab), Ctrl+Z in the window: undo. Chests are marked automatically when a reward notification appears nearby.",
    "Готово": "Done",
    # калибровка
    "Калибровка областей экрана": "Screen area calibration", "Кадр игры": "Game frame",
    "Снять кадр игры через 3 с": "Capture a game frame in 3 s",
    "Окно калибровки скроется на 3 секунды — переключитесь в игру": "This window hides for 3 seconds: switch to the game",
    "Открыть скриншот…": "Open screenshot…", "Кадр не загружен": "No frame loaded",
    "UID  (оранжевая рамка)": "UID  (orange frame)", "высота": "height", "ширина": "width",
    "Мини-карта  (голубой круг)": "Minimap  (blue circle)", "радиус": "radius", "центр x": "center x", "центр y": "center y",
    "Значения — в пикселях эталона 1920×1080. Круг — без кольца с буквами сторон света.":
        "Values are in pixels of the 1920×1080 reference. The circle excludes the ring with the compass letters.",
    "Проверить": "Check", "По умолчанию": "Defaults", "Сохранить": "Save",
    "Кадр не загружен: снимите кадр игры или откройте скриншот": "No frame loaded: capture a game frame or open a screenshot",
    "Изображения (*.png *.jpg *.jpeg *.bmp *.webp)": "Images (*.png *.jpg *.jpeg *.bmp *.webp)",
    "Скриншот игры": "Game screenshot", "Не удалось открыть файл": "Could not open the file",
    "Скриншот ": "Screenshot ", "Игра не была активным окном — переключитесь в неё за 3 секунды":
        "The game was not the active window: switch to it within 3 seconds",
    " (только в памяти)": " (in memory only)", "Кадр игры ": "Game frame ",
    "не прочитан": "not read", "Позиция: ": "Position: ", ", камера ": ", camera ", "°, совпадений ": "°, matches ",
    "</b>, камера ": "</b>, camera ",
    # горячие клавиши
    "ГОРЯЧИЕ КЛАВИШИ": "HOTKEYS",
    "Нажмите на поле справа, а затем нажмите нужную клавишу (подойдёт и одна F1–F24 без Ctrl и Alt) или боковую либо среднюю кнопку мыши. Сочетание сохранится и заработает сразу, перезапуск не нужен. Клавиши клавиатуры срабатывают поверх игры, и игра их уже не получает, поэтому берите свободную. Клик мышью всё равно дойдёт до игры.":
        "Click the field on the right, then press the key you want (a single F1–F24 is fine, no Ctrl or Alt needed) or a side or middle mouse button. It is saved and works at once, no restart. Keyboard hotkeys work over the game and the game no longer receives them, so pick a free one. Mouse clicks still reach the game.",
    "Нажмите, затем нажмите клавишу или кнопку мыши. Esc — отмена": "Click, then press a key or a mouse button. Esc cancels",
    "Нажмите клавишу или кнопку мыши…": "Press a key or a mouse button…",
    " (боковая «назад»)": " (side button, back)", " (боковая «вперёд»)": " (side button, forward)", " (колёсико)": " (wheel click)",
    "✓ работает · эту клавишу видит и другая программа": "✓ works · another program also sees this key",
    "✗ сочетание не распознано — выберите другое": "✗ combination not recognised: pick another",
    "Сбросить": "Reset", "Вернуть ": "Restore ", "Сбросить все": "Reset all",
    "Работают только когда игра в фокусе (в других окнах клавиши свободны)": "Active only when the game is in focus (the keys are free in other windows)",
    "Рекомендуется: одиночные клавиши не будут перехватываться в чате, браузере и т. д.":
        "Recommended: single keys will not be intercepted in chat, the browser and so on.",
    " уже занято командой «": " is already used by “", "». Выберите другое сочетание.": "”. Pick another key.",
    "Все сочетания сброшены на стандартные": "All hotkeys were reset to the defaults",
    "✓ работает": "✓ works", "✓ свободно · включится, когда игра в фокусе": "✓ free · becomes active when the game is in focus",
    "· включится, когда игра в фокусе": "· becomes active when the game is in focus",
    "✗ занято другой программой — выберите другое": "✗ used by another program: pick another", "Только в Windows": "Windows only",
    "Игра не получит эту клавишу, пока сочетание активно": "The game will not get this key while the hotkey is active",
    "Отметить текущую цель взятой": "Mark the current target as collected",
    "Убрать цель в конец очереди": "Move the target to the end of the queue",
    "Убрать цель в «На проверке»": "Move the target to “Under review”",
    "Включить или выключить чтение экрана": "Turn screen reading on or off", "Старт / Стоп": "Start / Stop",
    "Показать или скрыть стрелку поверх игры": "Show or hide the arrow over the game",
    "Показать или скрыть наложение на мини-карту": "Show or hide the minimap overlay",
    "Нужна основная клавиша, а не только Ctrl/Alt/Shift": "A main key is required, not only Ctrl/Alt/Shift",
    "Только одно сочетание: модификаторы и одна клавиша": "One combination only: modifiers and a single key",
    " не поддерживается": " is not supported", "Клавиша ": "Key ",
    # маркеры
    "Как рисовать точки на карте программы и поверх мини-карты игры. Цвет задаётся для группы заданий; взятые точки бледнеют, отложенные и «на проверке» получают обводку.":
        "How markers are drawn on the program map and over the game minimap. The color is set per task group; collected markers fade, postponed and under-review ones get an outline.",
    "ВИД ТОЧЕК": "MARKER STYLE", "Круги": "Circles", "Значки по виду задания: сундук, посылка, сейф…": "Icons by task type: chest, parcel, safe…",
    "Размер": "Size", "ЦВЕТА ГРУПП": "GROUP COLORS", "Изменить цвет…": "Change color…", "Сбросить всё": "Reset all",
    "Цвет: ": "Color: ", "Значки (как в игре)": "Icons (like in the game)",
    "Документы и поручения": "Documents and errands", "Прочее": "Other", "Сейфы": "Safes", "Загадки": "Puzzles",
    "Бои": "Combat", "Посылки и почта": "Parcels and mail",
    # карта
    "Карта не скачана: меню «⋯» → «Обновить точки и карту»": "The map is not downloaded: menu “⋯” → “Update markers and map”",
    "Я здесь (задать позицию)": "I am here (set position)", "Показать всю карту": "Show the whole map", "Код: ": "Code: ",
    # прочее
    "SvinoPonos уже запущен. Закройте другую копию.": "SvinoPonos is already running. Close the other copy.",
    "SvinoPonos — ошибка": "SvinoPonos error", "\n\nПодробности в ": "\n\nDetails in ",
}

PATTERNS: list[tuple[re.Pattern, str]] = [
    (re.compile(r"(\d+)-й этаж"), r"floor \1"),
    (re.compile(r"(\d+)\s*точек"), r"\1 markers"),
]

_KEYS = sorted(RU_EN, key=len, reverse=True)


# ------------------------------------------------------------------ подключение к Qt
def install(lang: str) -> None:
    """Выбирает язык и (для английского) подменяет методы Qt так, чтобы все тексты проходили через tr()."""
    global LANG, _installed
    LANG = lang if lang in LANGS else "ru"
    _cache.clear()
    if LANG != "en" or _installed:
        if LANG == "en":
            _patch_glossary()
        return
    _installed = True
    _patch_qt()
    _patch_glossary()


def _patch_glossary() -> None:
    from . import glossary
    glossary.type_ru = lambda type_en, fallback="": type_en or fallback
    glossary.district_ru = lambda name: glossary.district_en(name)
    glossary.GROUP_RU.update({"chest": "Chests", "safe": "Safes", "puzzle": "Puzzles", "combat": "Combat",
                              "mail": "Parcels and mail", "lore": "Documents and errands", "other": "Other"})


def _wrap_init(cls, positions=(0,)):
    orig = cls.__init__

    def init(self, *a, **k):
        a = list(a)
        for p in positions:
            if len(a) > p and isinstance(a[p], str):
                a[p] = tr(a[p])
        orig(self, *a, **k)
    cls.__init__ = init


def _wrap_method(cls, name, positions=(0,), skip_prop=None):
    orig = getattr(cls, name)

    def method(self, *a, **k):
        if skip_prop and self.property(skip_prop):
            return orig(self, *a, **k)
        a = list(a)
        for p in positions:
            if len(a) > p:
                if isinstance(a[p], str):
                    a[p] = tr(a[p])
                elif isinstance(a[p], (list, tuple)):
                    a[p] = [tr(x) if isinstance(x, str) else x for x in a[p]]
        return orig(self, *a, **k)
    setattr(cls, name, method)


def _wrap_static(cls, name, positions):
    orig = getattr(cls, name)

    def func(*a, **k):
        a = list(a)
        for p in positions:
            if len(a) > p and isinstance(a[p], str):
                a[p] = tr(a[p])
        return orig(*a, **k)
    setattr(cls, name, staticmethod(func))


def _patch_qt() -> None:
    from PyQt6 import QtGui, QtWidgets as W

    for cls in (W.QLabel, W.QPushButton, W.QCheckBox, W.QRadioButton, W.QToolButton, W.QGroupBox, W.QMenu,
                W.QListWidgetItem, W.QTableWidgetItem, QtGui.QAction):
        _wrap_init(cls)
    for cls in (W.QLabel, W.QPushButton, W.QCheckBox, W.QRadioButton, W.QToolButton, W.QAbstractButton):
        _wrap_method(cls, "setText")
    for cls in (W.QWidget,):
        _wrap_method(cls, "setToolTip")
        _wrap_method(cls, "setWindowTitle")
        _wrap_method(cls, "setStatusTip")
    _wrap_method(W.QLineEdit, "setPlaceholderText")
    _wrap_method(W.QGroupBox, "setTitle")
    _wrap_method(W.QMenu, "setTitle")
    _wrap_method(QtGui.QAction, "setText")
    _wrap_method(QtGui.QAction, "setToolTip")
    _wrap_method(W.QListWidgetItem, "setText")
    _wrap_method(W.QListWidgetItem, "setToolTip")
    _wrap_method(W.QTableWidgetItem, "setText")
    _wrap_method(W.QTabWidget, "addTab", positions=(1, 2))
    _wrap_method(W.QTabWidget, "setTabText", positions=(1,))
    _wrap_method(W.QStatusBar, "showMessage")
    _wrap_method(W.QTableWidget, "setHorizontalHeaderLabels")
    _wrap_method(W.QTableWidget, "setVerticalHeaderLabels")
    _wrap_method(W.QComboBox, "addItem", positions=(0,), skip_prop="i18n_skip")
    _wrap_method(W.QComboBox, "addItems", skip_prop="i18n_skip")
    _wrap_method(W.QComboBox, "setItemText", positions=(1,), skip_prop="i18n_skip")
    # addAction(text, slot) у QMenu / QWidget
    _wrap_method(W.QMenu, "addAction")
    _wrap_method(W.QMenu, "addMenu")
    # окна сообщений и диалоги
    for name in ("information", "warning", "question", "critical"):
        _wrap_static(W.QMessageBox, name, (1, 2))
    _wrap_static(W.QMessageBox, "about", (1, 2))
    _wrap_static(W.QInputDialog, "getText", (1, 2))
    _wrap_static(W.QInputDialog, "getInt", (1, 2))
    _wrap_static(W.QFileDialog, "getOpenFileName", (1, 3))
    _wrap_static(W.QFileDialog, "getSaveFileName", (1, 3))
    _wrap_static(W.QColorDialog, "getColor", (2,))
    _wrap_method(W.QMessageBox, "setText")
    _wrap_method(W.QMessageBox, "setInformativeText")
    # рисование текста (стрелка, подписи)
    orig_draw = QtGui.QPainter.drawText

    def draw_text(self, *a, **k):
        a = [tr(x) if isinstance(x, str) else x for x in a]
        return orig_draw(self, *a, **k)
    QtGui.QPainter.drawText = draw_text
