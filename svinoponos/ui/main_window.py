"""Главное окно SvinoPonos."""
from __future__ import annotations

import logging
import math
import os
import subprocess
import sys
from pathlib import Path

from PyQt6.QtCore import QRectF, QThread, Qt, QTimer, pyqtSignal
from PyQt6.QtGui import QAction, QKeySequence, QShortcut
from PyQt6.QtWidgets import (QButtonGroup, QCheckBox, QComboBox, QFileDialog, QFrame, QHBoxLayout, QInputDialog,
                             QLabel, QLineEdit, QListWidget, QListWidgetItem, QMainWindow, QMessageBox, QProgressBar,
                             QPushButton, QScrollArea, QSizePolicy, QTabWidget, QVBoxLayout, QWidget)

from .. import APP_NAME, GAME_PROCESS, __version__, glossary, i18n
from ..config import EFFICIENT, HOLD_CHOICES, Config
from ..locator import MinimapLocator
from ..markers import Marker, filter_markers, load_markers
from ..markerstyle import MarkerStyle
from ..planner import plan_route
from ..navigation import PlayerPose, Router, bearing, relative_angle
from ..paths import app_dir, find_data_file, map_tiles_dir, profiles_dir
from ..profile import LOCAL_UID, STATUS_RU, UID_RE, Profile, known_profiles
from .. import exploration, perf
from .. import hotkeys as hkmod
from ..winapi import IS_WINDOWS, HotkeyListener, foreground_game_window, probe_hotkey
from . import theme
from .map_view import MapView, marker_tooltip
from .overlay import ArrowOverlay

log = logging.getLogger("svinoponos.ui")

STATUS_FILTERS = [
    ("verified", "Проверенные"),
    ("community", "От сообщества"),
    ("waiting", "Ждут проверки"),
    ("site", "Новые с сайтов"),
    ("disputed", "Спорные"),
]


def _panel() -> QWidget:
    w = QWidget()
    w.setObjectName("panel")
    return w


def _chip(text: str) -> QLabel:
    lb = QLabel(f"● {text}")
    lb.setObjectName("chip")
    return lb


def set_chip(chip: QLabel, text: str, color: str, tip: str = "") -> None:
    chip.setText(f"<span style='color:{color}'>●</span>&nbsp; {text}")
    chip.setToolTip(tip or text)


def _label(text: str, obj: str = "", muted: bool = False, wrap: bool = False) -> QLabel:
    lb = QLabel(text)
    if obj:
        lb.setObjectName(obj)
    if muted:
        lb.setProperty("muted", True)
    lb.setWordWrap(wrap)
    return lb


class PlanWorker(QThread):
    """Считает порядок обхода в фоне: на 1000+ точках это до пары секунд, окно не должно подвисать."""
    done = pyqtSignal(object, object)       # Plan, сигнатура набора

    def __init__(self, markers, start, start_layer, sig, parent=None):
        super().__init__(parent)
        self.markers, self.start_xy, self.start_layer, self.sig = markers, start, start_layer, sig

    def run(self):
        from ..winapi import lower_thread_priority
        lower_thread_priority(-1)
        try:
            plan = plan_route(self.markers, self.start_xy, self.start_layer, time_budget=3.0)
        except Exception:  # noqa: BLE001
            log.exception("Не удалось рассчитать маршрут")
            plan = None
        self.done.emit(plan, self.sig)


class MainWindow(QMainWindow):
    hotkey_pressed = pyqtSignal(int)

    def __init__(self, config: Config, data_file: Path | None = None):
        super().__init__()
        self._hotkeys: HotkeyListener | None = None
        self.hotkey_pressed.connect(self._on_hotkey)
        self.config = config
        self.setWindowTitle(f"{APP_NAME} {__version__}")
        self.resize(1480, 900)
        self.markers: list[Marker] = []
        self.by_id: dict[int, Marker] = {}
        self.data_file = data_file
        self.profile = Profile(config.data.get("last_profile") or LOCAL_UID)
        self.router = Router(config.nav.get("hold_distance"))
        self.router.mode = config.nav.get("route_mode", "plan")
        self._plan = None
        self._plan_sig = None            # для какого набора точек построен текущий план
        self._plan_worker: PlanWorker | None = None
        self._plan_next_try = 0.0
        self._plan_auto_at = 0.0
        self._plan_retry = False
        self._last_xy: tuple[float, float] | None = None    # где взяли последнюю точку: откуда считать план без позиции
        self.marker_style = MarkerStyle.from_config(config.data.get("marker_style"))
        perf.configure(config.data.get("performance", {}).get("mode", "auto"))
        self.pose: PlayerPose | None = None
        self.worker = None
        self.locator = MinimapLocator(map_tiles_dir(), cache_dir=app_dir())
        self.overlay = ArrowOverlay(config.data["overlay"]["smoothing"], config.data["overlay"]["opacity"])
        from .minimap_overlay import MinimapOverlay
        self.mm_overlay = MinimapOverlay(map_tiles_dir(), config.data["minimap_overlay"].get("map_opacity", 0.35))
        self._game_focused = False
        self._last_fix = 0.0           # когда последний раз нашли позицию по мини-карте
        self._was_stale = False
        self.game_rect: QRectF | None = None
        self._hotkeys_on = False

        self._build()
        self.map.set_style(self.marker_style)
        self.mm_overlay.set_style(self.marker_style)
        self._load_data(data_file)
        self._apply_profile()
        self.refresh()
        self._hk_live = False
        self._register_hotkeys()
        self._hk_timer = QTimer(self)
        self._hk_timer.timeout.connect(self._hk_focus_tick)
        self._hk_timer.start(300)
        QShortcut(QKeySequence.StandardKey.Undo, self, activated=self.undo)
        self._house = QTimer(self)
        self._house.timeout.connect(self._housekeeping)
        self._house.start(1000)
        if not self.config.data.get("wizard_done"):
            QTimer.singleShot(500, self.run_wizard)
        else:
            QTimer.singleShot(1500, self._offer_old_journals)
        QShortcut(QKeySequence("Ctrl+F"), self, activated=lambda: self.search.setFocus())

    # ================================================================== построение
    def _build(self):
        root = QWidget()
        lay = QVBoxLayout(root)
        lay.setContentsMargins(12, 12, 12, 4)
        lay.setSpacing(10)
        lay.addWidget(self._build_top())
        page_map = QWidget()
        body = QHBoxLayout(page_map)
        body.setContentsMargins(0, 0, 0, 0)
        body.setSpacing(10)
        body.addWidget(self._build_filters())
        self.map = MapView(map_tiles_dir())
        self.map.marker_clicked.connect(self.on_marker_clicked)
        self.map.position_set.connect(self.on_manual_position)
        mwrap = _panel()
        ml = QVBoxLayout(mwrap)
        ml.setContentsMargins(0, 0, 0, 0)
        ml.addWidget(self.map)
        self.map.setStyleSheet("border-radius:16px;")
        body.addWidget(mwrap, 1)
        body.addWidget(self._build_right())
        from .hotkeys_tab import HotkeysTab
        self.hk_tab = HotkeysTab(hkmod.effective(self.config.data["hotkeys"]),
                                 self.config.data["hotkeys"].get("only_in_game", True))
        self.hk_tab.changed.connect(self._hotkey_changed)
        self.hk_tab.only_in_game_changed.connect(self._hotkey_game_only)
        self.tabs = QTabWidget()
        self.tabs.tabBar().setDrawBase(False)
        self.tabs.addTab(page_map, "Карта")
        from .markers_tab import MarkersTab
        self.mk_tab = MarkersTab(self.marker_style)
        self.mk_tab.changed.connect(self._style_changed)
        self.tabs.addTab(self.mk_tab, "Маркеры")
        self.tabs.addTab(self.hk_tab, "Горячие клавиши")
        lay.addWidget(self.tabs, 1)
        self.setCentralWidget(root)
        self.status = self.statusBar()
        self.lbl_state = QLabel("")
        self.lbl_state.setProperty("muted", True)
        self.status.addWidget(self.lbl_state, 1)
        self.btn_undo = QPushButton("↶  Отменить  Ctrl+Z")
        self.btn_undo.setObjectName("ghost")
        self.btn_undo.clicked.connect(self.undo)
        self.status.addPermanentWidget(self.btn_undo)

    def _build_top(self) -> QWidget:
        top = _panel()
        h = QHBoxLayout(top)
        h.setContentsMargins(14, 10, 12, 10)
        h.setSpacing(10)
        logo = QLabel()
        logo.setPixmap(theme.app_icon().pixmap(30, 30))
        h.addWidget(logo)
        title = QLabel("SvinoPonos")
        title.setStyleSheet(f"color:{theme.BRAND}; font-size:18px; font-weight:800;")
        h.addWidget(title)
        h.addSpacing(8)
        self.cmb_profile = QComboBox()
        self.cmb_profile.setMinimumWidth(190)
        self.cmb_profile.setToolTip("Журнал находок ведётся отдельно для каждого UID")
        self.cmb_profile.activated.connect(self._on_profile_chosen)
        h.addWidget(self.cmb_profile)
        b_uid = QPushButton("+ UID")
        b_uid.setObjectName("ghost")
        b_uid.setToolTip("Ввести UID вручную")
        b_uid.clicked.connect(self.enter_uid)
        h.addWidget(b_uid)
        h.addSpacing(6)
        # строка состояний
        self.chip_game = _chip("Игра")
        self.chip_uid = _chip("UID")
        self.chip_pos = _chip("Позиция")
        for c in (self.chip_game, self.chip_uid, self.chip_pos):
            h.addWidget(c)
        self.pill = self.chip_pos      # совместимость: сюда пишется состояние фонового чтения
        h.addStretch(1)

        b_prog = QPushButton("Прогресс")
        b_prog.setToolTip("Исследование города по районам — как считает игра")
        b_prog.clicked.connect(self.open_progress)
        h.addWidget(b_prog)
        # что показывать поверх игры
        self.btn_overlay = QPushButton("Стрелка")
        self.btn_overlay.setCheckable(True)
        self.btn_overlay.setToolTip("Стрелка с расстоянием поверх игры")
        self.btn_overlay.setChecked(self.config.data["overlay"].get("enabled", False))
        self.btn_overlay.toggled.connect(self.set_overlay)
        self.btn_mm = QPushButton("Мини-карта")
        self.btn_mm.setCheckable(True)
        self.btn_mm.setToolTip("Точки и линия к цели прямо поверх мини-карты игры")
        self.btn_mm.setChecked(self.config.data["minimap_overlay"].get("enabled", False))
        self.btn_mm.toggled.connect(self.set_minimap_overlay)
        for b in (self.btn_overlay, self.btn_mm):
            h.addWidget(b)
        # «Авто» — внутренний переключатель, им управляет большая кнопка «Старт»
        self.btn_auto = QPushButton()
        self.btn_auto.setCheckable(True)
        self.btn_auto.toggled.connect(self.set_auto)
        self.btn_auto.hide()
        self.btn_start = QPushButton("▶  Старт")
        self.btn_start.setObjectName("start")
        self.btn_start.setCheckable(True)
        self.btn_start.toggled.connect(self._on_start)
        h.addWidget(self.btn_start)

        b_more = QPushButton("⋯")
        b_more.setFixedWidth(40)
        from PyQt6.QtWidgets import QMenu
        menu = QMenu(self)
        menu.addAction("Калибровка областей экрана…", self.open_calibration)
        menu.addAction("Обновить точки и карту из интернета…", self.update_from_web)
        menu.addSeparator()
        menu.addAction("Перенести отметки из файла…", self.import_marks_file)
        menu.addAction("Вставить номера взятых точек…", self.import_marks_text)
        menu.addSeparator()
        menu.addAction("Копия журнала", self.make_backup)
        menu.addAction("Восстановить из копии…", self.restore_backup)
        menu.addSeparator()
        menu.addAction("Открыть другую базу точек…", self.choose_data)
        menu.addAction("Открыть папку с данными", lambda: _open_folder(app_dir()))
        menu.addAction("Мастер первого запуска…", lambda: self.run_wizard(force=True))
        menu.addSeparator()
        lang_menu = menu.addMenu("Language / Язык")
        for code, title in i18n.LANGS.items():
            act = lang_menu.addAction(title)
            act.setCheckable(True)
            act.setChecked(i18n.LANG == code)
            act.triggered.connect(lambda _=False, c=code: self._set_language(c))
        menu.addAction("О программе", self.about)
        b_more.setMenu(menu)
        h.addWidget(b_more)
        return top

    def _build_filters(self) -> QWidget:
        p = _panel()
        p.setFixedWidth(300)
        outer = QVBoxLayout(p)
        outer.setContentsMargins(0, 8, 0, 12)
        outer.setSpacing(8)
        # всё содержимое — в прокручиваемой области: на низком окне или с «Дополнительно» элементы не наезжают друг на друга
        scroll = QScrollArea()
        scroll.setWidgetResizable(True)
        scroll.setFrameShape(QFrame.Shape.NoFrame)
        scroll.setHorizontalScrollBarPolicy(Qt.ScrollBarPolicy.ScrollBarAlwaysOff)
        inner = QWidget()
        inner.setObjectName("inner")
        v = QVBoxLayout(inner)
        v.setContentsMargins(14, 8, 14, 6)
        v.setSpacing(8)
        scroll.setWidget(inner)
        outer.addWidget(scroll, 1)
        nav = self.config.nav

        v.addWidget(_label("МАРШРУТ", "h2"))
        self.lst_routes = QListWidget()
        self.lst_routes.setObjectName("routes")
        self.lst_routes.setVerticalScrollBarPolicy(Qt.ScrollBarPolicy.ScrollBarAlwaysOff)
        self.lst_routes.setHorizontalScrollBarPolicy(Qt.ScrollBarPolicy.ScrollBarAlwaysOff)
        self.lst_routes.currentTextChanged.connect(self._route_chosen)
        v.addWidget(self.lst_routes)
        # скрытый комбобокс — единый источник выбранного пресета
        self.cmb_preset = QComboBox()
        self.cmb_preset.setProperty("i18n_skip", True)      # здесь текст — ключ пресета, его не переводим
        self.cmb_preset.addItems(list(self.config.presets()))
        self.cmb_preset.setCurrentText(nav.get("preset", "Сундуки"))
        self.cmb_preset.currentTextChanged.connect(lambda t: self._nav_changed("preset", t))
        self.cmb_preset.hide()

        v.addSpacing(4)
        v.addWidget(_label("СЛОЙ", "h2"))
        lay_row = QHBoxLayout()
        lay_row.setSpacing(6)
        self.btn_surface = QPushButton("Поверхность")
        self.btn_sewer = QPushButton("Канализация")
        grp = QButtonGroup(self)
        for b, key in ((self.btn_surface, "surface"), (self.btn_sewer, "sewer")):
            b.setCheckable(True)
            b.setObjectName("seg")
            grp.addButton(b)
            lay_row.addWidget(b)
            b.clicked.connect(lambda _=False, k=key: self._nav_changed("layer", k))
        (self.btn_sewer if nav.get("layer") == "sewer" else self.btn_surface).setChecked(True)
        v.addLayout(lay_row)

        v.addSpacing(4)
        v.addWidget(_label("РАЙОН", "h2"))
        self.cmb_district = QComboBox()
        self.cmb_district.currentIndexChanged.connect(
            lambda _: self._nav_changed("district", self.cmb_district.currentData() or ""))
        v.addWidget(self.cmb_district)

        v.addSpacing(4)
        self.chk_autocollect = QCheckBox("Автоотметка сбора")
        self.chk_autocollect.setToolTip("Отмечать точку взятой, когда рядом с ней появляется уведомление о награде")
        self.chk_autocollect.setChecked(self.config.data["autocollect"].get("enabled", True))
        self.chk_autocollect.toggled.connect(self._autocollect_changed)
        v.addWidget(self.chk_autocollect)
        self.chk_codes = QCheckBox("Коды сейфов")
        self.chk_codes.setChecked(nav.get("show_codes", True))
        self.chk_codes.toggled.connect(self._codes_changed)
        v.addWidget(self.chk_codes)

        # дополнительно (свёрнуто)
        from PyQt6.QtWidgets import QToolButton
        more = QToolButton()
        more.setText("Дополнительно")
        more.setCheckable(True)
        more.setToolButtonStyle(Qt.ToolButtonStyle.ToolButtonTextBesideIcon)
        more.setArrowType(Qt.ArrowType.RightArrow)
        v.addWidget(more)
        adv = QWidget()
        av = QVBoxLayout(adv)
        av.setContentsMargins(0, 0, 0, 0)
        av.setSpacing(6)
        av.addWidget(_label("Удержание цели", muted=True))
        self.cmb_hold = QComboBox()
        for val in HOLD_CHOICES:
            self.cmb_hold.addItem("выключено" if val is None else f"{val} ед. по прямой", val)
        self.cmb_hold.setCurrentIndex(HOLD_CHOICES.index(nav.get("hold_distance")) if nav.get("hold_distance") in HOLD_CHOICES else 0)
        self.cmb_hold.currentIndexChanged.connect(lambda _: self._nav_changed("hold_distance", self.cmb_hold.currentData()))
        av.addWidget(self.cmb_hold)
        av.addWidget(_label("Какие точки вести", muted=True))
        self.chk_status = {}
        for key, text in STATUS_FILTERS:
            cb = QCheckBox(text)
            cb.setChecked(key in nav.get("statuses", []))
            cb.toggled.connect(self._statuses_changed)
            av.addWidget(cb)
            self.chk_status[key] = cb
        av.addWidget(_label("Порядок обхода", muted=True))
        self.cmb_mode = QComboBox()
        self.cmb_mode.addItem("По плану «от точки к точке»", "plan")
        self.cmb_mode.addItem("Всегда к ближайшей", "nearest")
        self.cmb_mode.setCurrentIndex(0 if nav.get("route_mode", "plan") == "plan" else 1)
        self.cmb_mode.currentIndexChanged.connect(lambda _: self._nav_changed("route_mode", self.cmb_mode.currentData()))
        av.addWidget(self.cmb_mode)
        self.btn_replan = QPushButton("Пересчитать маршрут")
        self.btn_replan.setObjectName("ghost")
        self.btn_replan.setToolTip("Построить порядок обхода заново от вашей позиции")
        self.btn_replan.clicked.connect(self.replan)
        av.addWidget(self.btn_replan)
        av.addWidget(_label("Нагрузка на процессор", muted=True))
        self.cmb_perf = QComboBox()
        self.cmb_perf.addItem("Авто (под ваш компьютер)", "auto")
        self.cmb_perf.addItem("Минимальная (меньше влияет на FPS)", "light")
        self.cmb_perf.addItem("Без ограничений", "normal")
        pm = self.config.data.get("performance", {}).get("mode", "auto")
        self.cmb_perf.setCurrentIndex(max(0, self.cmb_perf.findData(pm)))
        self.cmb_perf.setToolTip("Применяется сразу к частоте опроса, к потокам распознавания — при следующем «Старт»")
        self.cmb_perf.currentIndexChanged.connect(lambda _: self._perf_changed(self.cmb_perf.currentData()))
        av.addWidget(self.cmb_perf)
        self.chk_collected = QCheckBox("Показывать взятые на карте")
        self.chk_collected.setChecked(nav.get("show_collected", False))
        self.chk_collected.toggled.connect(lambda on: self._nav_changed("show_collected", on))
        av.addWidget(self.chk_collected)
        adv.setVisible(False)
        more.toggled.connect(lambda on: (adv.setVisible(on),
                                         more.setArrowType(Qt.ArrowType.DownArrow if on else Qt.ArrowType.RightArrow)))
        v.addWidget(adv)

        v.addStretch(1)
        card = QWidget()
        card.setObjectName("card")
        cv = QVBoxLayout(card)
        cv.setContentsMargins(12, 10, 12, 12)
        cv.setSpacing(6)
        self.lbl_progress_title = _label("Прогресс маршрута", muted=True, wrap=True)
        cv.addWidget(self.lbl_progress_title)
        self.lbl_progress = QLabel("")
        self.lbl_progress.setStyleSheet("font-size:15px; font-weight:600;")
        cv.addWidget(self.lbl_progress)
        self.progress = QProgressBar()
        self.progress.setTextVisible(False)
        cv.addWidget(self.progress)
        self.lbl_plan = _label("", muted=True, wrap=True)
        self.lbl_plan.setStyleSheet("font-size:11px;")
        cv.addWidget(self.lbl_plan)
        wrap = QWidget()
        wl = QVBoxLayout(wrap)
        wl.setContentsMargins(14, 0, 14, 0)
        wl.addWidget(card)
        outer.addWidget(wrap)
        return p

    def _build_right(self) -> QWidget:
        p = _panel()
        p.setFixedWidth(348)
        v = QVBoxLayout(p)
        v.setContentsMargins(14, 16, 14, 14)
        v.setSpacing(8)
        head = QHBoxLayout()
        head.addWidget(_label("ЦЕЛЬ", "h2"))
        head.addStretch(1)
        self.lbl_lock = _label("", muted=True)
        head.addWidget(self.lbl_lock)
        v.addLayout(head)

        card = QWidget()
        card.setObjectName("card")
        cv = QVBoxLayout(card)
        cv.setContentsMargins(14, 12, 14, 14)
        cv.setSpacing(4)
        self.lbl_t_title = QLabel("—")
        self.lbl_t_title.setWordWrap(True)
        self.lbl_t_title.setStyleSheet(f"font-size:16px; font-weight:700; color:{theme.ACCENT};")
        self.lbl_t_where = _label("", muted=True, wrap=True)
        self.lbl_t_dist = QLabel("")
        self.lbl_t_dist.setStyleSheet("font-size:30px; font-weight:700; padding-top:4px;")
        self.lbl_t_code = QLabel("")
        self.lbl_t_code.setStyleSheet(f"font-family:Consolas,monospace; font-size:18px; font-weight:700; color:{theme.ACCENT};"
                                      f"background:#2b2617; border-radius:8px; padding:3px 10px;")
        self.lbl_t_code.setSizePolicy(QSizePolicy.Policy.Maximum, QSizePolicy.Policy.Fixed)
        self.lbl_t_hint = _label("", wrap=True)
        self.lbl_t_meta = _label("", muted=True, wrap=True)
        self.lbl_t_meta.setStyleSheet("font-size:11px;")
        for w in (self.lbl_t_title, self.lbl_t_where, self.lbl_t_dist, self.lbl_t_code, self.lbl_t_hint, self.lbl_t_meta):
            cv.addWidget(w)
        v.addWidget(card)

        self.btn_collect = QPushButton("✓  Взято        Ctrl+Alt+F8")
        self.btn_collect.setObjectName("primary")
        self.btn_collect.clicked.connect(lambda: self.mark_target("collected"))
        v.addWidget(self.btn_collect)
        row = QHBoxLayout()
        row.setSpacing(6)
        self.btn_postpone = QPushButton("Отложить")
        self.btn_postpone.setToolTip("Ctrl+Alt+F9 — точка уйдёт в конец очереди")
        self.btn_postpone.clicked.connect(lambda: self.mark_target("postponed"))
        self.btn_review = QPushButton("Нет на месте")
        self.btn_review.setToolTip("Убрать в «На проверке» — из очереди до вашего решения")
        self.btn_review.clicked.connect(lambda: self.mark_target("review"))
        row.addWidget(self.btn_postpone)
        row.addWidget(self.btn_review)
        v.addLayout(row)
        row2 = QHBoxLayout()
        row2.setSpacing(6)
        self.btn_show = QPushButton("Показать на карте")
        self.btn_show.setObjectName("ghost")
        self.btn_show.clicked.connect(self.show_target)
        self.btn_auto_route = QPushButton("Вернуть маршрут")
        self.btn_auto_route.setObjectName("ghost")
        self.btn_auto_route.setToolTip("Снять ручной выбор цели и вернуться к маршруту")
        self.btn_auto_route.clicked.connect(self.unlock_target)
        row2.addWidget(self.btn_show)
        row2.addWidget(self.btn_auto_route)
        v.addLayout(row2)

        v.addSpacing(6)
        qh = QHBoxLayout()
        qh.addWidget(_label("ОЧЕРЕДЬ", "h2"))
        qh.addStretch(1)
        self.cmb_list = QComboBox()
        self.cmb_list.addItems(["Осталось", "Отложено", "На проверке", "Взято"])
        self.cmb_list.currentIndexChanged.connect(lambda _: self.refresh_list())
        qh.addWidget(self.cmb_list)
        v.addLayout(qh)
        self.search = QLineEdit()
        self.search.setPlaceholderText("🔍  #2401, код, район, подсказка…")
        self.search.setClearButtonEnabled(True)
        self.search.textChanged.connect(lambda _: self.refresh_list())
        v.addWidget(self.search)
        self.lst = QListWidget()
        self.lst.setHorizontalScrollBarPolicy(Qt.ScrollBarPolicy.ScrollBarAlwaysOff)
        self.lst.setTextElideMode(Qt.TextElideMode.ElideRight)
        self.lst.itemClicked.connect(self.on_list_clicked)
        self.lst.itemDoubleClicked.connect(self.on_list_double)
        v.addWidget(self.lst, 1)
        return p

    # ---------------------------------------------------------- маршруты и старт
    def _fill_routes(self):
        """Карточки маршрутов с числом оставшихся точек."""
        st = self.profile.status
        cur = self.cmb_preset.currentText()
        self.lst_routes.blockSignals(True)
        self.lst_routes.clear()
        presets = self.config.presets()
        names = ([EFFICIENT] if EFFICIENT in presets else []) + [n for n in presets if n != EFFICIENT]
        for name in names:
            pool = self._pool_for(name)
            left = sum(1 for m in pool if st(m.id) in ("remaining", "postponed"))
            it = QListWidgetItem(f"{name}\n{left} осталось из {len(pool)}")
            it.setData(Qt.ItemDataRole.UserRole, name)
            self.lst_routes.addItem(it)
            if name == cur:
                self.lst_routes.setCurrentItem(it)
        self.lst_routes.setFixedHeight(self.lst_routes.count() * 58 + 6)
        self.lst_routes.blockSignals(False)

    def _route_chosen(self, _text: str):
        it = self.lst_routes.currentItem()
        if it is not None:
            self.cmb_preset.setCurrentText(it.data(Qt.ItemDataRole.UserRole))

    def _on_start(self, on: bool):
        self.btn_start.setText("■  Стоп" if on else "▶  Старт")
        self.btn_auto.setChecked(on)

    # ================================================================== данные и профиль
    def _load_data(self, path: Path | None):
        path = path or (Path(self.config.data["data_file"]) if self.config.data.get("data_file") else None)
        if path is None or not path.is_file():
            path = find_data_file("markers_merged.csv") or find_data_file("markers_cleaned.csv")
        if path is None:
            QMessageBox.information(self, "База точек", "Не нашёл markers_cleaned.csv рядом с программой. Укажите файл.")
            fn, _ = QFileDialog.getOpenFileName(self, "База точек", "", "CSV (*.csv)")
            if not fn:
                return
            path = Path(fn)
        try:
            self.markers, warnings = load_markers(path)
        except Exception as exc:  # noqa: BLE001
            QMessageBox.critical(self, "База точек", f"Не удалось прочитать {path.name}:\n{exc}")
            return
        self.data_file = path
        self.by_id = {m.id: m for m in self.markers}
        self.config.data["data_file"] = str(path)
        self.config.save()
        districts = sorted({m.district for m in self.markers}, key=glossary.district_ru)
        self.cmb_district.blockSignals(True)
        self.cmb_district.clear()
        self.cmb_district.addItem("Все районы", "")
        for d in districts:
            self.cmb_district.addItem(glossary.district_ru(d), d)
        idx = self.cmb_district.findData(self.config.nav.get("district", ""))
        self.cmb_district.setCurrentIndex(max(0, idx))
        self.cmb_district.blockSignals(False)
        msg = f"База: {path.name}, точек {len(self.markers)}"
        if warnings:
            msg += f", пропущено строк {len(warnings)} (подробности в журнале)"
        self.status.showMessage(msg, 8000)

    def choose_data(self):
        fn, _ = QFileDialog.getOpenFileName(self, "База точек", str(self.data_file or ""), "CSV (*.csv)")
        if fn:
            self._load_data(Path(fn))
            self.refresh()

    def _apply_profile(self):
        self.cmb_profile.blockSignals(True)
        self.cmb_profile.clear()
        names = known_profiles()
        if self.profile.uid not in names:
            names.append(self.profile.uid)
        for uid in sorted(set(names)):
            self.cmb_profile.addItem("Без UID (локальный)" if uid == LOCAL_UID else f"UID {uid}", uid)
        self.cmb_profile.setCurrentIndex(self.cmb_profile.findData(self.profile.uid))
        self.cmb_profile.blockSignals(False)
        show = self.profile.settings.get("show_codes")
        if show is not None:
            self.chk_codes.setChecked(bool(show))
        self.config.data["last_profile"] = self.profile.uid
        self.config.save()
        if hasattr(self, "chip_uid") and self.worker is None:
            set_chip(self.chip_uid, "UID" if self.profile.uid == LOCAL_UID else f"UID {self.profile.uid}", theme.MUTED)

    def switch_profile(self, uid: str):
        if uid == self.profile.uid:
            return
        self.profile.save()
        self.profile = Profile(uid)
        self.router.lock(None)
        self._apply_profile()
        self.refresh()
        self.status.showMessage(f"Профиль: {'локальный' if uid == LOCAL_UID else 'UID ' + uid}", 5000)

    def _on_profile_chosen(self, idx: int):
        self.switch_profile(self.cmb_profile.itemData(idx))

    def enter_uid(self):
        uid, ok = QInputDialog.getText(self, "UID", "UID из 10 цифр (левый нижний угол экрана игры):")
        if not ok:
            return
        uid = uid.strip()
        if not UID_RE.match(uid):
            QMessageBox.warning(self, "UID", "Нужен UID из 10 цифр")
            return
        self.switch_profile(uid)

    def make_backup(self):
        p = self.profile.backup()
        self.status.showMessage(f"Копия журнала: {p.name}", 6000)

    def restore_backup(self):
        items = self.profile.backups()
        if not items:
            QMessageBox.information(self, "Копии", "Копий этого профиля ещё нет")
            return
        names = [p.name for p in items]
        name, ok = QInputDialog.getItem(self, "Восстановить", "Копия (текущий журнал тоже сохранится в копию):",
                                        names, 0, False)
        if ok:
            self.profile.restore(items[names.index(name)])
            self.refresh()

    # ================================================================== фильтры
    def _nav_changed(self, key, value):
        self.config.set_nav(key, value)
        if key == "hold_distance":
            self.router.hold_distance = value
        if key == "route_mode":
            self.router.mode = value
            self.router.lock(None)
        if key in ("preset", "layer", "district"):
            self.router.lock(None)
        self.refresh()

    def _statuses_changed(self):
        self._nav_changed("statuses", [k for k, cb in self.chk_status.items() if cb.isChecked()])

    def _codes_changed(self, on: bool):
        self.profile.settings["show_codes"] = on
        self.profile.save()
        self._nav_changed("show_codes", on)

    def _autocollect_changed(self, on: bool):
        self.config.data["autocollect"]["enabled"] = on
        self.config.save()
        self._update_reward_watch()

    def _pool_for(self, preset: str) -> list[Marker]:
        """Точки маршрута. У «Эффективного способа» слой не ограничивается (обход идёт и по поверхности,
        и по канализации), а лишние точки — те, что игра уже не просит, — отбрасываются."""
        nav = self.config.nav
        types = self.config.presets().get(preset)
        efficient = preset == EFFICIENT
        base = filter_markers(self.markers, types=types,
                              districts={nav["district"]} if nav.get("district") else None,
                              layer=None if efficient else (nav.get("layer") or None),
                              statuses=set(nav.get("statuses", [])))
        if not efficient:
            return base
        st = self.profile.status
        active = [m for m in base if st(m.id) in ("remaining", "postponed")]
        keep = {m.id for m in exploration.quota_active(self.markers, st, glossary.district_en, active)}
        return [m for m in base if m.id in keep or st(m.id) in ("collected", "review")]

    def route_pool(self) -> list[Marker]:
        return self._pool_for(self.config.nav.get("preset", "Сундуки"))

    # ================================================================== порядок обхода
    def _plan_signature(self) -> tuple:
        nav = self.config.nav
        eff = nav.get("preset") == EFFICIENT
        return (nav.get("preset"), nav.get("district", ""), "" if eff else nav.get("layer", ""),
                tuple(sorted(nav.get("statuses", []))), self.profile.uid, len(self.markers))

    def _ensure_plan(self, active: list[Marker]):
        """Порядок обхода строится в фоне. Пока его нет (или набор точек поменялся) ведём к ближайшей."""
        import time
        r = self.router
        r.mode = self.config.nav.get("route_mode", "plan")
        if r.mode != "plan" or not active:
            r.set_plan(None)
            self._plan = None
            self._plan_sig = None
            return
        sig = self._plan_signature()
        if sig != self._plan_sig:
            r.set_plan(None)
            self._plan = None
        missing = any(m.id not in r.rank for m in active) if self._plan_sig == sig else True
        if missing and self._plan_worker is None and time.monotonic() < self._plan_next_try and not self._plan_retry:
            self._plan_retry = True        # повтор после паузы без внешнего события (позиции может и не быть)
            QTimer.singleShot(int((self._plan_next_try - time.monotonic()) * 1000) + 100, self._plan_retry_fire)
        if missing and self._plan_worker is None and time.monotonic() >= self._plan_next_try:
            start = (self.pose.x, self.pose.y) if self.pose is not None else self._last_xy
            layer = "surface" if self.pose is not None else self.config.nav.get("layer", "surface")
            self._plan_worker = PlanWorker(list(active), start, layer, sig, self)
            self._plan_worker.done.connect(self._plan_ready)
            self._plan_worker.start(QThread.Priority.LowPriority)

    def _plan_retry_fire(self):
        self._plan_retry = False
        self.refresh()

    def _plan_ready(self, plan, sig):
        import time
        w, self._plan_worker = self._plan_worker, None
        if w is not None:
            w.deleteLater()
        self._plan_next_try = time.monotonic() + 3.0
        if plan is None:
            return self.refresh()          # ошибка расчёта: ведём к ближайшей, повтор через 3 с (см. _ensure_plan)
        if sig != self._plan_signature():
            self._plan_next_try = 0.0      # пока считали, набор поменялся — строим заново сразу
            return self.refresh()
        self._plan, self._plan_sig = plan, sig
        self.router.set_plan(plan.order)
        log.info("План маршрута: %d точек, путь %.0f ед. (к ближайшей было бы %.0f, −%.0f%%), %.2f с",
                 len(plan.order), plan.length, plan.greedy_length, 100 * plan.saving, plan.seconds)
        self.refresh()

    def replan(self):
        self._plan_sig = None
        self._plan_next_try = 0.0
        self.router.set_plan(None)
        self.router.lock(None)
        self.status.showMessage("Пересчитываю маршрут…", 3000)
        self.refresh()

    def _maybe_replan_from_pose(self):
        """Ушли далеко от плана и рядом другие точки — строим порядок заново от текущей позиции."""
        import time
        r = self.router
        if not r.planned or self.pose is None or r.current is None or self._plan_worker is not None:
            return
        now = time.monotonic()
        if now - self._plan_auto_at < 25 or r.locked:
            return
        active = getattr(self, "_active", [])
        if not active:
            return
        d_target = r.current.distance_to(self.pose.x, self.pose.y)
        d_near = min(m.distance_to(self.pose.x, self.pose.y) for m in active)
        if d_target > 600 and d_near < 0.3 * d_target:
            self._plan_auto_at = now
            self.replan()

    def _push_route(self, active: list[Marker], postponed: set[int]):
        """Ближайшие остановки плана — на карту линией с номерами; сводка — под прогрессом."""
        r = self.router
        if not r.planned:
            self.map.set_route([])
            self.lbl_plan.setText("Порядок: к ближайшей точке" if r.mode == "nearest" else
                                  ("Считаю порядок обхода…" if active else ""))
            return
        ordered = r.queue(active, self.pose, postponed, limit=len(active))
        self.map.set_route(ordered)
        pts = ([(self.pose.x, self.pose.y)] if self.pose is not None else []) + [(m.x, m.y) for m in ordered]
        length = sum(math.hypot(pts[i + 1][0] - pts[i][0], pts[i + 1][1] - pts[i][1]) for i in range(len(pts) - 1))
        txt = f"Осталось по плану: {len(ordered)} точек, путь ≈ {length / 1000:.1f} тыс. ед."
        if self._plan is not None and self._plan.saving > 0.01:
            txt += f"\nПлан короче «к ближайшей» примерно на {100 * self._plan.saving:.0f}%"
        self.lbl_plan.setText(txt)

    def _style_changed(self, style: MarkerStyle):
        self.marker_style = style
        self.config.data["marker_style"] = style.to_config()
        self.config.save()
        self.map.set_style(style)
        self.mm_overlay.set_style(style)

    def _perf_changed(self, mode: str):
        self.config.data["performance"] = {"mode": mode}
        self.config.save()
        perf.configure(mode)
        self.status.showMessage("Нагрузка на процессор изменена. Потоки распознавания обновятся при следующем «Старт».", 6000)

    # ================================================================== обновление
    def refresh(self):
        pool = self.route_pool()
        st = self.profile.status
        active = [m for m in pool if st(m.id) in ("remaining", "postponed")]
        postponed = {m.id for m in active if st(m.id) == "postponed"}
        self._ensure_plan(active)
        target = self.router.pick(active, self.pose, postponed)
        self._active, self._postponed = active, postponed
        self._last_full_refresh = __import__("time").monotonic()
        shown = pool if self.config.nav.get("show_collected") else [m for m in pool if st(m.id) != "collected"]
        self.map.set_markers(shown, self.profile.states)
        self.mm_overlay.set_route(active, target, self.config.nav.get("show_codes", True))
        self.map.set_show_codes(self.config.nav.get("show_codes", True))
        self.map.set_target(target)
        self._push_route(active, postponed)
        self.map.set_pose(self.pose)
        done = sum(1 for m in pool if st(m.id) == "collected")
        self.progress.setMaximum(max(1, len(pool)))
        self.progress.setValue(done)
        self.lbl_progress_title.setText(f"«{self.config.nav.get('preset', '')}»")
        pct = 100 * done / len(pool) if pool else 0
        self.lbl_progress.setText(f"{done} из {len(pool)}  ·  {pct:.0f}%")
        self._fill_routes()
        self._show_target(target)
        self.refresh_list()
        self.btn_undo.setEnabled(self.profile.can_undo)
        self._update_reward_watch()

    def _show_target(self, m: Marker | None):
        has = m is not None
        for b in (self.btn_collect, self.btn_postpone, self.btn_review, self.btn_show):
            b.setEnabled(has)
        self.lbl_lock.setText("закреплена вручную" if self.router.locked else
                              ("по плану" if self.router.planned else ("ближайшая" if self.pose else "")))
        self.btn_auto_route.setEnabled(self.router.locked)
        if not has:
            self.lbl_t_title.setText("Нет подходящих точек")
            for w in (self.lbl_t_where, self.lbl_t_dist, self.lbl_t_code, self.lbl_t_hint, self.lbl_t_meta):
                w.setText("")
            self.lbl_t_where.setText("Поменяйте маршрут, район или слой")
            self.overlay.set_target(None, "", "", "")
            return
        tname = glossary.type_ru(m.type_en, m.type_ru)
        badge = glossary.place_badge(m.hint, m.layer)
        self.lbl_t_title.setText(f"#{m.id}  {tname}")
        street = m.extra.get("street", "")
        self.lbl_t_where.setText((f"<b style='color:{theme.BRAND}'>{badge}</b> · " if badge else "")
                                 + f"{glossary.district_ru(m.district)} · {m.layer_ru}" + (f" · {street}" if street else ""))
        show_code = self.config.nav.get("show_codes", True) and m.code
        self.lbl_t_code.setText(f"код {m.code}" if show_code else "")
        self.lbl_t_code.setVisible(bool(show_code))
        self.lbl_t_hint.setText(m.hint)
        self.lbl_t_hint.setVisible(bool(m.hint))
        srcs = [s for s in m.extra.get("sources", "").split(";") if s]
        meta = f"Статус в базе: {m.status}"
        if srcs:
            meta += f" · подтверждают {len(srcs)}: {', '.join(srcs)}"
        st = self.profile.status(m.id)
        if st != "remaining":
            meta = f"{STATUS_RU[st]} · " + meta
        self.lbl_t_meta.setText(meta)
        if self.pose is not None:
            d = m.distance_to(self.pose.x, self.pose.y)
            self._dist_style(True)
            self.lbl_t_dist.setText(f"{d:.0f} ед.")
            ang = relative_angle(bearing(self.pose.x, self.pose.y, m.x, m.y), self.pose.heading)
            stale = self.pose_stale()
            self.overlay.set_target(ang, f"#{m.id} {tname}", (m.hint or glossary.district_ru(m.district))[:90],
                                    f"{d:.0f} ед.", m.code if show_code else "", self.pose.heading is not None,
                                    badge=badge, stale=stale)
            if stale:
                self.lbl_t_dist.setText(f"≈ {d:.0f} ед.")
        else:
            self.lbl_t_dist.setText("позиция неизвестна")
            self._dist_style(False)
            self.overlay.set_target(None, "", "", "")

    def _dist_style(self, big: bool):
        """Крупные цифры расстояния или мелкая надпись «позиция неизвестна» (иначе не влезает в панель)."""
        if getattr(self, "_dist_big", None) is big:
            return
        self._dist_big = big
        self.lbl_t_dist.setStyleSheet("font-size:30px; font-weight:700; padding-top:4px;" if big else
                                      f"font-size:16px; font-weight:600; padding-top:8px; color:{theme.MUTED};")

    def refresh_list(self):
        which = ["remaining", "postponed", "review", "collected"][self.cmb_list.currentIndex()]
        q = self.search.text().strip().lower()
        pool = self.route_pool() if not q.startswith("#") else self.markers
        st = self.profile.status
        items = [m for m in pool if st(m.id) == which or (q.startswith("#") and q[1:] and str(m.id).startswith(q[1:]))]
        if q and not q.startswith("#"):
            items = [m for m in items if q in m.hint.lower() or q in (m.code or "")
                     or q in glossary.district_ru(m.district).lower() or q in glossary.type_ru(m.type_en).lower()]
        if q.startswith("#") and q[1:]:
            items = [m for m in self.markers if str(m.id).startswith(q[1:])]
        if self.pose is not None:
            items.sort(key=lambda m: m.distance_to(self.pose.x, self.pose.y))
        self.lst.clear()
        cur = self.router.current
        for m in items[:300]:
            d = f"{m.distance_to(self.pose.x, self.pose.y):>5.0f}  " if self.pose else ""
            it = QListWidgetItem(f"{d}#{m.id}  {glossary.type_ru(m.type_en, m.type_ru)}"
                                 + (f"   ·  {m.code}" if m.code and self.config.nav.get('show_codes', True) else ""))
            it.setData(Qt.ItemDataRole.UserRole, m.id)
            it.setToolTip(marker_tooltip(m, st(m.id)))
            from PyQt6.QtGui import QColor
            it.setForeground(QColor(theme.GROUP_COLOR[glossary.group_of(m.type_id)]) if st(m.id) == "remaining"
                             else QColor(theme.STATUS_COLOR[st(m.id)]))
            if cur is not None and m.id == cur.id:
                it.setSelected(True)
            self.lst.addItem(it)

    # ================================================================== действия
    def mark_target(self, status: str):
        m = self.router.current
        if m is None:
            return
        self.profile.set_status(m.id, status)
        if status == "collected":
            self._last_xy = (m.x, m.y)
        self.router.lock(None)
        self.status.showMessage(f"#{m.id}: {STATUS_RU[status].lower()}. Ctrl+Z — отменить", 6000)
        self.refresh()

    def undo(self):
        ch = self.profile.undo()
        if ch:
            self.status.showMessage(f"Отменено: #{ch.marker_id} снова «{STATUS_RU[ch.old]}»", 5000)
            self.refresh()

    def on_marker_clicked(self, m: Marker):
        self.router.lock(m)
        self.refresh()

    def on_list_clicked(self, item: QListWidgetItem):
        m = self.by_id.get(item.data(Qt.ItemDataRole.UserRole))
        if m:
            self.router.lock(m)
            self.refresh()

    def on_list_double(self, item: QListWidgetItem):
        self.on_list_clicked(item)
        self.show_target()

    def show_target(self):
        m = self.router.current
        if m:
            self.map.follow = False
            self.map.focus(m.x, m.y)

    def unlock_target(self):
        self.router.unlock()
        self.map.follow = True
        self.refresh()

    def on_manual_position(self, x: float, y: float):
        layer = self.config.nav.get("layer", "surface")
        self.pose = PlayerPose(x, y, None, layer, "manual")
        self.status.showMessage(f"Позиция задана вручную: {x:.0f}, {y:.0f}", 4000)
        self.refresh()

    # ================================================================== привязка и наложения
    def pose_stale(self) -> bool:
        """Позиция по мини-карте не обновлялась > 2,5 с — обычно это помещение или меню."""
        import time
        return self.pose is not None and self.pose.source == "minimap" and time.monotonic() - self._last_fix > 2.5

    def _protect_overlay(self, w):
        """Наложения невидимы для захвата экрана — программа не должна читать свой же рисунок."""
        from ..winapi import exclude_from_capture
        hwnd = int(w.winId())
        done = self.__dict__.setdefault("_excluded_hwnds", set())
        if hwnd not in done:
            if exclude_from_capture(hwnd):
                done.add(hwnd)
            else:
                log.warning("Не удалось скрыть наложение от захвата экрана (нужна Windows 10 2004 или новее)")
                done.add(hwnd)

    def _housekeeping(self):
        from ..winapi import keep_topmost
        for w in (self.overlay, self.mm_overlay):
            if w.isVisible():
                self._protect_overlay(w)
                keep_topmost(int(w.winId()))
        self._maybe_replan_from_pose()
        stale = self.pose_stale()
        if stale != self._was_stale:
            self._was_stale = stale
            self._show_target(self.router.current)
            self._update_reward_watch()

    # ================================================================== автоотметка
    def _auto_candidates(self, radius: float | None = None, scale: float = 1.0,
                         groups: set[str] | None = None) -> list[tuple[float, Marker]]:
        """Невзятые точки рядом. radius=None — радиус по группе типа (загадки и бои — шире, чем сундуки).
        Порядок: доля радиуса × поправка на «уровень». На улице точки с крыш и из зданий менее вероятны,
        внутри здания — наоборот; так сундук на крыше над головой не перебивает сундук под ногами."""
        if self.pose is None:
            return []
        from ..exploration import EXPLORATION_TYPES
        ac = self.config.data["autocollect"]
        by_group = ac.get("radius_by_group", {})
        st = self.profile.status
        stale = self.pose_stale()
        ctx_layer = self.config.nav.get("layer", "surface")
        layers = {self.pose.layer} | ({ctx_layer} if stale else set())
        if stale:
            pen = {"indoor": 1.0, "elevated": 1.0, "ground": 1.4}
        else:
            pen = {"ground": 1.0, "indoor": 1.4, "elevated": 1.8}
        out = []
        for m in self.markers:
            if not ((m.type_id in EXPLORATION_TYPES or m.type_id == 1) and m.layer in layers
                    and st(m.id) in ("remaining", "postponed")):
                continue
            g = glossary.group_of(m.type_id)
            if groups and g not in groups:
                continue
            r = radius if radius is not None else by_group.get(g, ac.get("radius", 14)) * scale
            d = m.distance_to(self.pose.x, self.pose.y)
            if d > r:
                continue
            lvl = glossary.level_of(m.hint, m.layer)
            if lvl == "underground":
                k = 1.0 if (stale and m.layer == ctx_layer) else (1.4 if stale else 2.5)
            else:
                k = pen[lvl]
            out.append((d / max(r, 1) * k, d, m))
        out.sort(key=lambda t: t[0])
        return [(d, m) for _, d, m in out]

    def _update_reward_watch(self):
        """Оставлено для совместимости: уведомления теперь читаются всегда, отдельный поток их не ждёт."""
        if self.worker is not None:
            self.worker.watch_rewards = True

    def _indoor_candidates(self, groups: set[str] | None = None) -> list[tuple[float, Marker]]:
        """В здании привязки нет — берём последнюю позицию и радиусы по группам (шире, чем на улице)."""
        ac = self.config.data["autocollect"]
        out = []
        for g, rr in ac.get("indoor_radius_by_group", {}).items():
            if groups and g not in groups:
                continue
            for d, m in self._auto_candidates(radius=rr, groups={g}):
                out.append((d, m))
        # сортировка по тому же правилу «доля радиуса × уровень» уже применена внутри групп; объединяем по ней
        rank = {m.id: i for i, (_, m) in enumerate(self._auto_candidates(radius=max(
            ac.get("indoor_radius_by_group", {"chest": 30}).values()), groups=groups))}
        out.sort(key=lambda t: rank.get(t[1].id, 1e9))
        return out

    def on_reward_seen(self, lines: list):
        import time
        ac = self.config.data["autocollect"]
        now = time.monotonic()
        if self.pose is None:
            log.info("Уведомление прочитано, но позиции ещё нет: %s", lines)
            return
        # Одно уведомление читается 2–3 раза (строки появляются по очереди, текст каждый раз с другим мусором):
        # пока игрок стоит там же, где была последняя отметка, повторы пропускаем — иначе второе чтение
        # отметит соседнюю точку.
        last = getattr(self, "_last_auto", None)
        if last is not None and now - last[0] < ac.get("burst_window_s", 4.0):
            if math.hypot(self.pose.x - last[1], self.pose.y - last[2]) < ac.get("burst_move", 22):
                log.info("Повтор уведомления после отметки #%s пропущен: %s", last[3], lines)
                return
        if now - getattr(self, "_last_auto_at", 0) < ac.get("cooldown_s", 1.2):
            log.info("Уведомление в паузе после прошлой отметки: %s", lines)
            return
        from ..collect import reward_groups
        kinds = reward_groups(lines)
        if self.pose_stale():
            # внутри здания позиция по мини-карте теряется: засчитываем текущую цель, если она недалеко,
            # иначе ближайшую подходящую точку в расширенных радиусах от последней привязки
            cur = self.router.current
            cands = []
            if cur is not None and self.profile.status(cur.id) in ("remaining", "postponed"):
                dc = cur.distance_to(self.pose.x, self.pose.y)
                if dc <= ac.get("indoor_target_radius", 70) and (not kinds or glossary.group_of(cur.type_id) in kinds):
                    cands = [(dc, cur)]
            cands = cands or (kinds and self._indoor_candidates(kinds)) or self._indoor_candidates()
        else:
            cands = (kinds and self._auto_candidates(groups=kinds)) or self._auto_candidates()
        if not cands:
            log.info("Награда без точки рядом: %s", lines)
            return
        d, m = cands[0]
        self._last_auto_at = now
        self._last_auto = (now, self.pose.x, self.pose.y, m.id)
        self.profile.set_status(m.id, "collected")
        self._last_xy = (m.x, m.y)
        t_det, t_ocr = getattr(self.worker, "reward_timing", (0.0, 0.0)) if getattr(self, "worker", None) else (0.0, 0.0)
        lag = (f" · задержка: уведомление→OCR {1000 * (t_ocr - t_det):.0f} мс, →отметка {1000 * (now - t_det):.0f} мс"
               if t_det else "")
        log.info("Автоотметка #%s (%.0f ед., %s) по уведомлению: %s%s", m.id, d,
                 "в здании" if self.pose_stale() else "на улице", lines, lag)
        if self.router.current is not None and self.router.current.id == m.id:
            self.router.lock(None)
        self.status.showMessage(f"Автоотметка: #{m.id} {glossary.type_ru(m.type_en, m.type_ru)} — «{lines[0][:40]}». "
                                "Ctrl+Z — отменить", 8000)
        self.refresh()

    # ================================================================== перенос отметок
    def import_marks_file(self, path: Path | None = None):
        if path is None:
            fn, _ = QFileDialog.getOpenFileName(self, "Файл с отметками", "",
                                                "Файлы отметок (*.json *.csv *.txt *.bak);;Все файлы (*)")
            if not fn:
                return
            path = Path(fn)
        from ..marks_import import parse_file
        try:
            entries, src = parse_file(path)
        except Exception as exc:  # noqa: BLE001
            QMessageBox.warning(self, "Перенос отметок", f"Не удалось прочитать {path.name}:\n{exc}")
            return False
        return self._apply_import(entries, f"{src}: {path.name}")

    def import_marks_text(self):
        text, ok = QInputDialog.getMultiLineText(self, "Номера взятых точек",
                                                 "Номера точек через пробел, запятую или с новой строки "
                                                 "(можно #2401, id silverpalace.gg или вики):")
        if ok and text.strip():
            from ..marks_import import parse_text
            entries, src = parse_text(text)
            self._apply_import(entries, src)

    def _apply_import(self, entries, src: str) -> bool:
        from collections import Counter
        from ..marks_import import match
        res = match(entries, self.markers, src)
        if not res.matched:
            QMessageBox.information(self, "Перенос отметок",
                                    f"{src}\nЗаписей: {len(entries)}. Ни одна не нашлась в базе точек.")
            return False
        c = Counter(res.matched.values())
        prof = "без UID" if self.profile.uid == LOCAL_UID else f"UID {self.profile.uid}"
        text = (f"{src}\n\nЗаписей: {len(entries)}\nНайдено в базе: {len(res.matched)}"
                f"  (взято {c['collected']}, отложено {c['postponed']}, на проверке {c['review']})\n"
                f"Не найдено: {len(res.unmatched)}\n\nПеренести в профиль {prof}? "
                "Перед переносом сделаю копию журнала; уже взятые точки не изменятся.")
        if QMessageBox.question(self, "Перенос отметок", text) != QMessageBox.StandardButton.Yes:
            return False
        n = self.profile.apply_many(res.matched, src)
        self.router.lock(None)
        self.refresh()
        self.status.showMessage(f"Перенесено отметок: {n}", 8000)
        return True

    def _offer_old_journals(self):
        from ..marks_import import known_old_journals
        done = set(self.config.data.get("imported_journals", []))
        for p in known_old_journals():
            key = f"{p}|{int(p.stat().st_mtime)}"
            if key in done or p.parent == profiles_dir() and p.stem == self.profile.uid:
                continue
            done.add(key)
            self.config.data["imported_journals"] = sorted(done)
            self.config.save()
            if QMessageBox.question(self, "Найден старый журнал",
                                    f"Нашёл журнал другой программы:\n{p}\n\nПеренести из него отметки?") \
                    == QMessageBox.StandardButton.Yes:
                self.import_marks_file(p)

    def open_progress(self):
        from .progress import ProgressDialog

        def use_route():
            self.cmb_preset.setCurrentText(EFFICIENT)
        ProgressDialog(self.markers, self.profile, use_route, self).exec()

    # ================================================================== авто, оверлей, хоткеи
    def set_auto(self, on: bool):
        if on:
            if not IS_WINDOWS:
                set_chip(self.chip_game, "Только Windows", theme.BAD)
                self.btn_start.setChecked(False)
                return
            from ..worker import ScreenWorker
            self.worker = ScreenWorker(self.config, self.locator, self)
            self.worker.state_changed.connect(self.on_worker_state)
            self.worker.uid_found.connect(self.on_uid)
            self.worker.pose_found.connect(self.on_pose)
            self.worker.game_focus.connect(self.on_game_focus)
            self.worker.reward_seen.connect(self.on_reward_seen)
            self.worker.heading_found.connect(self.on_heading)
            self.worker.minimap_visible.connect(self.on_minimap_visible)
            self.worker.start()
            set_chip(self.chip_pos, "Готовлю карту…", theme.WARN)
            set_chip(self.chip_game, "Жду игру", theme.MUTED)
        else:
            if self.worker:
                self.worker.stop()
                self.worker = None
            self._game_focused = False
            self._sync_overlays()
            for c, t in ((self.chip_game, "Игра"), (self.chip_uid, "UID"), (self.chip_pos, "Позиция")):
                set_chip(c, t, theme.MUTED)

    def on_worker_state(self, code: str, text: str):
        color = {"tracking": theme.OK, "paused": theme.MUTED, "no_pose": theme.WARN}.get(code, theme.BAD)
        if code in ("no_uid", "ocr_error"):
            set_chip(self.chip_uid, "UID не читается" if code == "no_uid" else "OCR недоступен",
                     theme.WARN if code == "no_uid" else theme.BAD, text)
        elif code == "paused":
            set_chip(self.chip_game, "Игра не в фокусе", theme.MUTED, text)
            self._sync_overlays()
        else:
            label = {"tracking": "Позиция найдена", "no_pose": "Ищу позицию", "no_map": "Нет карты",
                     "unsupported": "Только Windows"}.get(code, "Ошибка")
            set_chip(self.chip_pos, label, color, text)
        if code in ("ocr_error", "no_map", "error"):
            self.lbl_state.setText(text)

    def on_uid(self, uid: str):
        set_chip(self.chip_uid, f"UID {uid}", theme.OK)
        if uid != self.profile.uid:
            self.switch_profile(uid)

    def on_pose(self, pose: PlayerPose):
        """Позиция приходит часто. Полное обновление (список, карта, прогресс) — не чаще раза в секунду
        или когда сменилась цель; между ними обновляются только стрелка, расстояние и наложение."""
        import time
        pose.layer = "surface"
        self.pose = pose
        now = time.monotonic()
        self._last_fix = now
        self.mm_overlay.set_pose(pose.x, pose.y, pose.heading)
        active = getattr(self, "_active", None)
        if active is None or now - getattr(self, "_last_full_refresh", 0) > 1.0:
            self.refresh()
        else:
            prev = self.router.current
            target = self.router.pick(active, pose, self._postponed)
            if (target.id if target else None) != (prev.id if prev else None):
                self.refresh()
            else:
                self.map.set_pose(pose)
                self.mm_overlay.target = target
                self._show_target(target)
        self._sync_mm_visibility()

    def on_heading(self, heading: float):
        """В помещении: позиция прежняя, но курс камеры известен по кольцу мини-карты — стрелка не врёт."""
        if self.pose is None or self.pose.source != "minimap":
            return
        self.pose.heading = heading
        self.mm_overlay.set_heading(heading)
        import time
        now = time.monotonic()
        if now - getattr(self, "_last_arrow_at", 0) > 0.04:      # стрелке хватает 25 обновлений в секунду
            self._last_arrow_at = now
            self._show_target(self.router.current)

    def on_minimap_visible(self, visible: bool):
        self._mm_visible = visible
        self._sync_overlays()

    def set_minimap_overlay(self, on: bool):
        self.config.data["minimap_overlay"]["enabled"] = on
        self.config.save()
        self._sync_overlays()

    def _sync_overlays(self):
        """Поверх игры рисуем только после «Старт» и пока игра в фокусе — над другими окнами ничего не висит."""
        running = self.worker is not None and self._game_focused
        show_mm = (running and self.btn_mm.isChecked() and self.pose is not None and self.pose.source == "minimap"
                   and getattr(self, "_mm_visible", True))   # открыта карта или меню — кругу не место
        show_arrow = running and self.btn_overlay.isChecked()
        for w, show in ((self.mm_overlay, show_mm), (self.overlay, show_arrow)):
            if show and not w.isVisible():
                w.show()
                self._protect_overlay(w)
            elif not show and w.isVisible():
                w.hide()

    _sync_mm_visibility = _sync_overlays

    def on_game_focus(self, focused: bool, win):
        self._game_focused = focused
        set_chip(self.chip_game, "Игра активна" if focused else "Игра не в фокусе",
                 theme.OK if focused else theme.MUTED)
        if focused and win is not None:
            self.game_rect = QRectF(win.x, win.y, win.w, win.h)
            ov = self.config.data["overlay"]
            self.overlay.place(ov["anchor"], ov["offset_y"], self.game_rect)
            cx, cy, r = self.config.minimap_circle()
            self.mm_overlay.place(win.x, win.y, win.w, win.h, cx, cy, r)
        self._sync_mm_visibility()
        self.refresh()

    def set_overlay(self, on: bool):
        self.config.data["overlay"]["enabled"] = on
        self.config.save()
        if self.game_rect is not None:
            ov = self.config.data["overlay"]
            self.overlay.place(ov["anchor"], ov["offset_y"], self.game_rect)
        self._sync_overlays()

    def _hotkey_values(self) -> dict[str, str]:
        return hkmod.effective(self.config.data["hotkeys"])

    def _hk_wanted(self) -> bool:
        """Клавиши нужны сейчас: всегда или (по умолчанию) только пока в фокусе игра."""
        if not self.config.data["hotkeys"].get("only_in_game", True):
            return True
        return foreground_game_window(GAME_PROCESS) is not None

    def _register_hotkeys(self):
        """Занимает клавиши в системе. По умолчанию — только пока игра в фокусе: так одиночные клавиши
        (R, K, Q…) не перехватываются в чате и браузере. При смене настроек — заново."""
        self._refresh_hotkey_labels()
        if self._hotkeys is not None:
            self._hotkeys.stop()
            self._hotkeys = None
        vals = self._hotkey_values()
        if not IS_WINDOWS:
            self.hk_tab.set_registration({c.key: "unsupported" for c in hkmod.COMMANDS})
            return
        self._hk_live = self._hk_wanted()
        if self._hk_live:
            self._hotkeys = HotkeyListener({c.hk_id: vals[c.key] for c in hkmod.COMMANDS}, self.hotkey_pressed.emit)
            failed = self._hotkeys.start()          # сигнал безопасно передаёт в поток GUI
            busy = set(self._hotkeys.failed_ids)
            polled = set(self._hotkeys.polled_ids)
            states = {c.key: ("busy" if c.hk_id in busy else
                              "shared" if c.hk_id in polled and not hkmod.has_mouse(vals[c.key]) else "ok")
                      for c in hkmod.COMMANDS}
            if failed:
                self.status.showMessage("Горячие клавиши заняты другой программой: " + ", ".join(failed), 10000)
        else:
            states = {c.key: ("free" if probe_hotkey(vals[c.key]) else "waiting") for c in hkmod.COMMANDS}
        self.hk_tab.set_registration(states)

    def _hk_focus_tick(self):
        self.map.background = self._game_focused and not self.isActiveWindow()
        if IS_WINDOWS and self._hk_wanted() != self._hk_live:
            self._register_hotkeys()

    def _hotkey_changed(self, key: str, text: str):
        self.config.data["hotkeys"][key] = text
        self.config.save()
        self._register_hotkeys()

    def _hotkey_game_only(self, on: bool):
        self.config.data["hotkeys"]["only_in_game"] = on
        self.config.save()
        self._register_hotkeys()

    def _refresh_hotkey_labels(self):
        v = self._hotkey_values()
        self.btn_collect.setText(f"✓  Взято        {v['collect']}")
        self.btn_postpone.setText("Отложить")
        self.btn_postpone.setToolTip(f"{v['postpone']} — точка уйдёт в конец очереди")
        self.btn_review.setToolTip(f"{v['review']} — убрать в «На проверке», из очереди до вашего решения")
        self.btn_start.setToolTip(f"Читать мини-карту и UID, пока игра в фокусе · {v['startstop']}")
        self.btn_overlay.setToolTip(f"Стрелка с расстоянием поверх игры · {v['arrow']}")
        self.btn_mm.setToolTip(f"Точки и линия к цели прямо поверх мини-карты игры · {v['minimap']}")

    def _on_hotkey(self, hk_id: int):
        cmd = hkmod.BY_ID.get(hk_id)
        if cmd is None:
            return
        if self.config.data["hotkeys"].get("only_in_game", True) and foreground_game_window(GAME_PROCESS) is None:
            return
        if cmd.key in ("collect", "postpone", "review"):
            self.mark_target({"collect": "collected", "postpone": "postponed", "review": "review"}[cmd.key])
            return
        btn = {"startstop": self.btn_start, "arrow": self.btn_overlay, "minimap": self.btn_mm}[cmd.key]
        btn.setChecked(not btn.isChecked())
        self.status.showMessage(f"{cmd.title}: {'вкл' if btn.isChecked() else 'выкл'}", 3000)

    # ================================================================== обновление из интернета
    def run_wizard(self, force: bool = False):
        from .wizard import FirstRunWizard
        FirstRunWizard(self).exec()
        self.config.data["wizard_done"] = True
        self.config.save()

    def _offer_first_download(self):
        if self.config.data.get("asked_download"):
            return
        from ..paths import map_tiles_dir
        if len(list(map_tiles_dir().glob("*_*.*"))) >= 24:     # карта и база уже вшиты в программу
            return
        self.config.data["asked_download"] = True
        self.config.save()
        self.update_from_web(first_run=True)

    def update_from_web(self, first_run: bool = False, ask: bool = True):
        text = ("Обновить точки с сайтов-источников?\n\n"
                "Карта города и база точек уже встроены в программу — для работы интернет не нужен.\n"
                "Источники: silverpalace.gg, silverpalacegame.wiki, silverpalace.life "
                "(из некоторых стран они недоступны — тогда просто продолжайте пользоваться встроенной базой). "
                "Ваш журнал и профили не отправляются никуда.")
        if first_run:
            text = "Похоже, это первый запуск.\n\n" + text
        if ask and QMessageBox.question(self, "Обновление", text) != QMessageBox.StandardButton.Yes:
            return
        from PyQt6.QtWidgets import QProgressDialog
        dlg = QProgressDialog("Подключаюсь…", None, 0, 0, self)
        dlg.setWindowTitle("Обновление")
        dlg.setMinimumWidth(420)
        dlg.setWindowModality(Qt.WindowModality.WindowModal)
        dlg.show()
        # всегда от исходной базы: так повторное обновление не копит дубли
        base = find_data_file("markers_cleaned.csv") or self.data_file
        out = app_dir() / "markers_merged.csv"
        from ..paths import map_tiles_dir
        args = ["--base", str(base), "--out", str(out), "--report", str(app_dir() / "merge_report.txt")]
        if len(list(map_tiles_dir().glob("*_*.*"))) < 24:
            args.insert(4, "--tiles")                 # скачиваем карту, только если её нет
        self._upd = UpdateThread(args, self)
        self._upd.progress.connect(lambda t: dlg.setLabelText(t.splitlines()[0][:90]))
        self._upd.finished_ok.connect(lambda report: self._update_done(dlg, out, report))
        self._upd.failed.connect(lambda err: (dlg.close(), QMessageBox.warning(self, "Обновление", err)))
        self._upd.start()

    def _update_done(self, dlg, out: Path, report: str):
        dlg.close()
        self.map.reload_tiles()
        self.mm_overlay._map = None
        if self.locator is not None:
            self.locator.ready = False
        if out.is_file():
            self._load_data(out)
        self.refresh()
        QMessageBox.information(self, "Обновление готово", report[:1500] + f"\n\nПолный отчёт: {app_dir() / 'merge_report.txt'}")

    # ================================================================== прочее
    def open_calibration(self):
        from .calibration import CalibrationDialog
        dlg = CalibrationDialog(self.config, self.locator, self)
        def saved():
            self.config.data["calibrated"] = True
            self.config.save()
            self.status.showMessage("Калибровка сохранена", 4000)
        dlg.saved.connect(saved)
        dlg.exec()

    def _set_language(self, code: str):
        if code == i18n.LANG and self.config.data.get("language") == code:
            return
        self.config.data["language"] = code
        self.config.save()
        QMessageBox.information(self, APP_NAME, i18n.RAW + "Restart the program to change the language.\nПерезапустите программу, чтобы сменить язык.")

    def about(self):
        QMessageBox.about(self, APP_NAME, f"<b>{APP_NAME} {__version__}</b><br>"
                          "Открытый навигатор по точкам Silver Palace.<br><br>"
                          "Читает только изображение на экране: мини-карту и UID. Память игры не читается, "
                          "команды в игру не отправляются, кадры не сохраняются.<br><br>"
                          f"Данные: {app_dir()}<br>Профили: {profiles_dir()}<br><br>"
                          "Точки: silverpalacetracker.com, silverpalace.gg, silverpalacegame.wiki, silverpalace.life.<br>"
                          "Silver Palace и игровые материалы принадлежат их правообладателям.")

    def _stop_plan(self):
        """Дождаться фонового расчёта маршрута: поток нельзя уничтожать, пока он считает."""
        w = self._plan_worker
        if w is not None:
            try:
                w.done.disconnect()
            except TypeError:
                pass
            w.wait(8000)
            self._plan_worker = None

    def closeEvent(self, e):
        self._stop_plan()
        if self.worker:
            self.worker.stop()
        if self._hotkeys is not None:
            self._hotkeys.stop()
            self._hotkeys = None
        self.overlay.close()
        self.mm_overlay.close()
        self.profile.save()
        super().closeEvent(e)


from PyQt6.QtCore import QThread, pyqtSignal  # noqa: E402


class UpdateThread(QThread):
    progress = pyqtSignal(str)
    finished_ok = pyqtSignal(str)
    failed = pyqtSignal(str)

    def __init__(self, args: list[str], parent=None):
        super().__init__(parent)
        self.args = args

    def run(self):
        from .. import importer
        lines: list[str] = []

        def report(text: str):
            lines.append(text)
            self.progress.emit(text)

        importer.PROGRESS = report
        try:
            code = importer.main(self.args)
            if code:
                self.failed.emit("Обновление не удалось:\n" + "\n".join(lines[-5:]))
            else:
                self.finished_ok.emit("\n".join(lines[-3:]))
        except Exception as exc:  # noqa: BLE001
            log.exception("Ошибка обновления")
            self.failed.emit(f"Нет связи или сайт изменился:\n{type(exc).__name__}: {exc}")
        finally:
            importer.PROGRESS = print


def _open_folder(path: Path):
    if sys.platform == "win32":
        os.startfile(str(path))  # noqa: S606 — открыть папку в проводнике
    else:
        subprocess.Popen(["xdg-open", str(path)])
