"""Тема SvinoPonos: тёмная, мягкие поверхности, розовый фирменный цвет, золото — цель и коды."""
from __future__ import annotations

from PyQt6.QtCore import QPointF, QRectF, Qt
from PyQt6.QtGui import QColor, QFont, QIcon, QPainter, QPalette, QPixmap
from PyQt6.QtWidgets import QApplication

from ..markerstyle import DEFAULT_COLORS

BG = "#0e1014"
PANEL = "#15181e"          # поверхность панелей
PANEL_2 = "#1c2028"        # поля ввода, карточки
HOVER = "#232834"
BORDER = "#262b35"
TEXT = "#eceef3"
MUTED = "#8a93a3"
BRAND = "#ff8fab"          # SvinoPonos
BRAND_DARK = "#2a1019"
ACCENT = "#e8c26a"         # цель, коды сейфов
ACCENT_2 = "#7fc4ea"       # игрок
OK = "#5dd39e"
WARN = "#f2b25c"
BAD = "#f2777a"

GROUP_COLOR = DEFAULT_COLORS      # цвета можно менять во вкладке «Маркеры»; здесь — значения по умолчанию
STATUS_COLOR = {"remaining": TEXT, "collected": OK, "postponed": WARN, "review": "#c69cf0"}

QSS = f"""
* {{ font-size: 13px; color: {TEXT}; outline: none; }}
QMainWindow, QDialog {{ background: {BG}; }}
QWidget#panel {{ background: {PANEL}; border-radius: 16px; }}
QWidget#card {{ background: {PANEL_2}; border-radius: 14px; }}
QLabel {{ background: transparent; }}
QLabel#h1 {{ font-size: 15px; font-weight: 600; }}
QLabel#h2 {{ font-size: 11px; font-weight: 600; color: {MUTED}; letter-spacing: 0.6px; }}
QLabel[muted="true"] {{ color: {MUTED}; }}
QLabel#chip {{ background: {PANEL_2}; border-radius: 11px; padding: 4px 11px; color: {MUTED}; }}

QPushButton {{ background: {PANEL_2}; border: none; border-radius: 10px; padding: 8px 14px; }}
QPushButton:hover {{ background: {HOVER}; }}
QPushButton:pressed {{ background: #2a3040; }}
QPushButton:disabled {{ color: #59606d; background: #181b22; }}
QPushButton:checked {{ background: {BRAND_DARK}; color: {BRAND}; }}
QPushButton#primary {{ background: {BRAND}; color: {BRAND_DARK}; font-weight: 700; }}
QPushButton#primary:hover {{ background: #ffa6bd; }}
QPushButton#primary:disabled {{ background: #3a2a30; color: #6d5960; }}
QPushButton#start {{ background: {BRAND}; color: {BRAND_DARK}; font-weight: 700; font-size: 14px;
                     border-radius: 12px; padding: 9px 22px; }}
QPushButton#start:hover {{ background: #ffa6bd; }}
QPushButton#start:checked {{ background: {BRAND_DARK}; color: {BRAND}; border: 1px solid {BRAND}; }}
QPushButton#ghost {{ background: transparent; color: {MUTED}; padding: 6px 10px; }}
QPushButton#ghost:hover {{ color: {TEXT}; background: {HOVER}; }}
QPushButton#seg {{ border-radius: 9px; padding: 7px 4px; }}
QPushButton::menu-indicator {{ width: 0; }}

QLineEdit, QComboBox, QSpinBox, QDoubleSpinBox {{ background: {PANEL_2}; border: 1px solid transparent;
    border-radius: 10px; padding: 7px 10px; }}
QLineEdit:focus, QComboBox:focus, QSpinBox:focus, QDoubleSpinBox:focus {{ border-color: {BRAND}; }}
QComboBox::drop-down {{ border: none; width: 22px; }}
QComboBox QAbstractItemView {{ background: {PANEL_2}; border: 1px solid {BORDER}; border-radius: 8px;
    selection-background-color: {HOVER}; padding: 4px; }}

QCheckBox {{ spacing: 9px; padding: 2px 0; }}
QCheckBox::indicator {{ width: 34px; height: 18px; border-radius: 9px; background: #2a2f3b; }}
QCheckBox::indicator:checked {{ background: {BRAND}; }}

QListWidget {{ background: transparent; border: none; }}
QListWidget::item {{ padding: 7px 10px; border-radius: 9px; margin: 1px 0; }}
QListWidget::item:selected {{ background: {HOVER}; color: {TEXT}; }}
QListWidget::item:hover {{ background: #1f232c; }}
QListWidget#routes::item {{ padding: 10px 12px; margin: 2px 0; background: {PANEL_2}; }}
QListWidget#routes::item:selected {{ background: {BRAND_DARK}; color: {BRAND}; }}

QRadioButton {{ spacing: 9px; padding: 3px 0; }}
QRadioButton::indicator {{ width: 18px; height: 18px; border-radius: 9px; background: #2a2f3b; }}
QRadioButton::indicator:checked {{ background: qradialgradient(cx:0.5, cy:0.5, radius:0.5, fx:0.5, fy:0.5, stop:0 #ffffff, stop:0.34 #ffffff, stop:0.36 {BRAND}, stop:1 {BRAND}); }}
QSlider::groove:horizontal {{ height: 6px; background: #2a2f3b; border-radius: 3px; }}
QSlider::sub-page:horizontal {{ background: {BRAND}; border-radius: 3px; }}
QSlider::handle:horizontal {{ background: {TEXT}; width: 16px; margin: -6px 0; border-radius: 8px; }}
QScrollArea, QScrollArea > QWidget > QWidget#inner {{ background: transparent; border: none; }}
QScrollBar:vertical {{ background: transparent; width: 8px; margin: 4px; }}
QScrollBar::handle:vertical {{ background: #2c3240; border-radius: 4px; min-height: 30px; }}
QScrollBar::add-line, QScrollBar::sub-line, QScrollBar::add-page, QScrollBar::sub-page {{ height: 0; background: none; }}
QToolTip {{ background: {PANEL_2}; color: {TEXT}; border: 1px solid {BORDER}; border-radius: 8px; padding: 6px; }}
QStatusBar {{ background: {BG}; color: {MUTED}; }}
QStatusBar::item {{ border: none; }}
QProgressBar {{ background: #232833; border: none; border-radius: 4px; max-height: 8px; }}
QProgressBar::chunk {{ background: {BRAND}; border-radius: 4px; }}
QMenu {{ background: {PANEL_2}; border: 1px solid {BORDER}; border-radius: 10px; padding: 6px; }}
QMenu::item {{ padding: 7px 16px; border-radius: 7px; }}
QMenu::item:selected {{ background: {HOVER}; }}
QMenu::separator {{ height: 1px; background: {BORDER}; margin: 5px 8px; }}
QToolButton {{ background: transparent; border: none; color: {MUTED}; padding: 4px 0; font-weight: 600; }}
QToolButton:hover {{ color: {TEXT}; }}
QTabWidget::pane {{ border: none; top: 0px; }}
QTabWidget::tab-bar {{ left: 0px; }}
QTabBar {{ background: transparent; }}
QTabBar::tab {{ background: transparent; color: {MUTED}; padding: 7px 18px; margin-right: 4px;
               border-radius: 9px; font-weight: 600; }}
QTabBar::tab:hover {{ color: {TEXT}; background: {HOVER}; }}
QTabBar::tab:selected {{ color: {BRAND}; background: {BRAND_DARK}; }}
QTableWidget {{ background: {PANEL}; border: none; gridline-color: {BORDER}; border-radius: 12px; }}
QHeaderView::section {{ background: {PANEL_2}; color: {MUTED}; border: none; padding: 6px; font-weight: 600; }}
"""


def app_icon() -> QIcon:
    """Пятачок: розовый круг и две ноздри."""
    icon = QIcon()
    for size in (16, 24, 32, 48, 64, 128, 256):
        pm = QPixmap(size, size)
        pm.fill(Qt.GlobalColor.transparent)
        p = QPainter(pm)
        p.setRenderHint(QPainter.RenderHint.Antialiasing)
        s = size
        p.setPen(Qt.PenStyle.NoPen)
        p.setBrush(QColor(BRAND))
        p.drawEllipse(QRectF(s * 0.04, s * 0.04, s * 0.92, s * 0.92))
        p.setBrush(QColor("#ffc2d1"))
        p.drawEllipse(QRectF(s * 0.2, s * 0.3, s * 0.6, s * 0.42))
        p.setBrush(QColor("#c2566f"))
        p.drawEllipse(QPointF(s * 0.39, s * 0.51), s * 0.07, s * 0.1)
        p.drawEllipse(QPointF(s * 0.61, s * 0.51), s * 0.07, s * 0.1)
        p.end()
        icon.addPixmap(pm)
    return icon


def apply(app: QApplication) -> None:
    app.setStyle("Fusion")
    pal = QPalette()
    for role, color in ((QPalette.ColorRole.Window, BG), (QPalette.ColorRole.Base, PANEL_2),
                        (QPalette.ColorRole.AlternateBase, PANEL), (QPalette.ColorRole.Text, TEXT),
                        (QPalette.ColorRole.WindowText, TEXT), (QPalette.ColorRole.Button, PANEL_2),
                        (QPalette.ColorRole.ButtonText, TEXT), (QPalette.ColorRole.Highlight, HOVER),
                        (QPalette.ColorRole.HighlightedText, TEXT), (QPalette.ColorRole.ToolTipBase, PANEL_2),
                        (QPalette.ColorRole.ToolTipText, TEXT), (QPalette.ColorRole.PlaceholderText, MUTED)):
        pal.setColor(role, QColor(color))
    app.setPalette(pal)
    f = QFont("Segoe UI Variable Text")
    if not f.exactMatch():
        f = QFont("Segoe UI")
    f.setStyleHint(QFont.StyleHint.SansSerif)
    f.setPointSizeF(9.5)
    app.setFont(f)
    app.setStyleSheet(QSS)
    app.setWindowIcon(app_icon())
