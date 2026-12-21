//! Дизайн-токены SvinoPonos и тема egui.
//!
//! Три уровня, как в дизайн-системе: палитра (сырые значения) → смысловые токены (что значит цвет) →
//! компоненты (кнопки, карточки, чипы, плитки) ниже в этом файле. В коде окна — только смысловые токены и
//! компоненты, без «голых» цветов и чисел.
//!
//! Язык оформления (макет 2026): тёмно-синий фон, скруглённые панели с тонкой рамкой, значки Phosphor.
//! - розовый (action) — главное действие («Старт», «Взято»), выбранная вкладка и выбранный маршрут;
//! - бирюзовый (select) — выбранный сегмент переключателя;
//! - золото — цель, маршрут и коды сейфов; голубой — игрок;
//! - тон состояния (серый / зелёный / янтарный / красный) всегда дублируется словом или значком;
//! - тип точки никогда не передаётся только цветом: рядом всегда значок или подпись.

use egui::{Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Pos2, Rect, Response, Sense, Stroke, StrokeKind, TextStyle, pos2, vec2};

/// Значки интерфейса (Phosphor, MIT): `theme::icon::MAP_TRIFOLD` и т. д.
pub mod icon {
    pub use egui_phosphor::regular::*;
}

// ---------------------------------------------------------------- палитра
pub mod palette {
    use egui::Color32;
    // тёмно-синие поверхности, от фона окна к приподнятым элементам
    pub const INK_975: Color32 = Color32::from_rgb(0x08, 0x0c, 0x16);
    pub const INK_950: Color32 = Color32::from_rgb(0x0f, 0x13, 0x1f);
    pub const INK_925: Color32 = Color32::from_rgb(0x12, 0x17, 0x24);
    pub const INK_900: Color32 = Color32::from_rgb(0x17, 0x1d, 0x2c);
    pub const INK_850: Color32 = Color32::from_rgb(0x1b, 0x23, 0x34);
    pub const INK_800: Color32 = Color32::from_rgb(0x23, 0x2c, 0x40);
    pub const INK_750: Color32 = Color32::from_rgb(0x2a, 0x33, 0x47);
    pub const LINE_700: Color32 = Color32::from_rgb(0x21, 0x28, 0x38);
    pub const LINE_600: Color32 = Color32::from_rgb(0x2d, 0x36, 0x48);
    pub const GREY_400: Color32 = Color32::from_rgb(0x8b, 0x95, 0xa7);
    pub const GREY_500: Color32 = Color32::from_rgb(0x74, 0x7e, 0x90);
    pub const GREY_600: Color32 = Color32::from_rgb(0x56, 0x5f, 0x72);
    pub const WHITE_50: Color32 = Color32::from_rgb(0xea, 0xee, 0xf5);
    pub const WHITE: Color32 = Color32::from_rgb(0xff, 0xff, 0xff);
    pub const PINK_500: Color32 = Color32::from_rgb(0xff, 0x47, 0x69);
    pub const PINK_400: Color32 = Color32::from_rgb(0xff, 0x63, 0x82);
    pub const PINK_300: Color32 = Color32::from_rgb(0xff, 0x8f, 0xa8);
    pub const TEAL_600: Color32 = Color32::from_rgb(0x2b, 0x6f, 0x7e);
    pub const TEAL_500: Color32 = Color32::from_rgb(0x34, 0x83, 0x94);
    pub const GOLD_300: Color32 = Color32::from_rgb(0xf2, 0xc1, 0x4e);
    pub const SKY_300: Color32 = Color32::from_rgb(0x7f, 0xc4, 0xea);
    pub const BLUE_400: Color32 = Color32::from_rgb(0x62, 0xa4, 0xf4);
    pub const GREEN_400: Color32 = Color32::from_rgb(0x34, 0xd3, 0x99);
    pub const AMBER_400: Color32 = Color32::from_rgb(0xf2, 0xa5, 0x41);
    pub const RED_400: Color32 = Color32::from_rgb(0xff, 0x5c, 0x7a);
    pub const VIOLET_300: Color32 = Color32::from_rgb(0xc6, 0x9c, 0xf0);
    /// цвет моря на тайлах карты
    pub const SEA_700: Color32 = Color32::from_rgb(0x2e, 0x36, 0x44);
}

// ---------------------------------------------------------------- смысловые токены
pub mod color {
    use super::palette::*;
    use egui::Color32;
    /// фон окна между панелями
    pub const BG: Color32 = INK_975;
    /// верхняя панель
    pub const HEADER: Color32 = INK_950;
    /// панели (колонки, окна)
    pub const SURFACE: Color32 = INK_925;
    /// карточки внутри панели
    pub const SURFACE_RAISED: Color32 = INK_900;
    /// поля, кнопки, переключатели
    pub const CONTROL: Color32 = INK_850;
    pub const SURFACE_HOVER: Color32 = INK_800;
    pub const TRACK: Color32 = INK_750;
    /// тонкая рамка панелей и карточек
    pub const BORDER: Color32 = LINE_700;
    /// рамка полей и кнопок
    pub const BORDER_STRONG: Color32 = LINE_600;
    pub const TEXT: Color32 = WHITE_50;
    pub const TEXT_MUTED: Color32 = GREY_400;
    pub const TEXT_SUBTLE: Color32 = GREY_500;
    pub const TEXT_DISABLED: Color32 = GREY_600;
    pub const ACTION: Color32 = PINK_500;
    pub const ACTION_HOVER: Color32 = PINK_400;
    /// текст на розовом
    pub const ACTION_INK: Color32 = WHITE;
    /// розовый для текста на тёмном (контрастнее основного)
    pub const ACTION_TEXT: Color32 = PINK_300;
    /// выбранный сегмент
    pub const SELECT: Color32 = TEAL_600;
    pub const SELECT_HOVER: Color32 = TEAL_500;
    pub const TARGET: Color32 = GOLD_300;
    pub const PLAYER: Color32 = SKY_300;
    pub const INFO: Color32 = BLUE_400;
    pub const OK: Color32 = GREEN_400;
    pub const WARN: Color32 = AMBER_400;
    pub const BAD: Color32 = RED_400;
    pub const REVIEW: Color32 = VIOLET_300;
    /// поле карты за краем подложки — в тон моря, чтобы не было тёмной полосы
    pub const MAP_EMPTY: Color32 = SEA_700;
}

/// Отступы: шаг 4.
pub mod space {
    pub const XS: f32 = 4.0;
    pub const SM: f32 = 8.0;
    pub const MD: f32 = 12.0;
    pub const LG: f32 = 16.0;
    pub const XL: f32 = 24.0;
}

pub mod radius {
    pub const XS: u8 = 6;
    pub const SM: u8 = 8;
    pub const MD: u8 = 10;
    pub const LG: u8 = 12;
    pub const XL: u8 = 14;
    pub const PILL: u8 = 99;
}

/// Размеры строк и колонок.
pub mod size {
    pub const TOPBAR_H: f32 = 56.0;
    pub const LEFT_W: f32 = 276.0;
    pub const RIGHT_W: f32 = 336.0;
    pub const LEFT_W_MIN: f32 = 236.0;
    pub const RIGHT_W_MIN: f32 = 300.0;
    pub const CONTROL_H: f32 = 34.0;
    pub const PRIMARY_H: f32 = 44.0;
    pub const ROW_H: f32 = 30.0;
    pub const PILL_H: f32 = 26.0;
    pub const ICON_BTN: f32 = 34.0;
    pub const FLOAT_BTN: f32 = 32.0;
    pub const TILE_H: f32 = 50.0;
    /// зазор между панелями
    pub const GAP: f32 = 10.0;
}

/// Типографика: имена стилей, чтобы окно не задавало размеры само.
pub mod font {
    pub const CAPTION: f32 = 11.5; // подписи разделов, заглавными
    pub const SMALL: f32 = 12.0;
    pub const BODY: f32 = 13.0;
    pub const TITLE: f32 = 15.0;
    pub const DISPLAY: f32 = 17.0; // название цели
    pub const ICON: f32 = 16.0;
    pub const SEMIBOLD: &str = "semibold";
    pub const ICONS_FILL: &str = "phosphor-fill";
}

/// Цвет группы точки (как DEFAULT_COLORS в Python; переопределяется во вкладке «Маркеры»).
pub fn group_color(group: &str) -> Color32 {
    match group {
        "chest" => Color32::from_rgb(0xe8, 0xc2, 0x6a),
        "safe" => Color32::from_rgb(0xf2, 0x9a, 0x5c),
        "puzzle" => Color32::from_rgb(0x62, 0xcf, 0xe0),
        "combat" => Color32::from_rgb(0xf2, 0x77, 0x7a),
        "mail" => Color32::from_rgb(0x8f, 0xa8, 0xff),
        "lore" => Color32::from_rgb(0xb9, 0x9c, 0xf0),
        _ => Color32::from_rgb(0x9a, 0xa3, 0xb2),
    }
}

/// Значок группы — чтобы тип не читался только по цвету.
pub fn group_glyph(group: &str) -> &'static str {
    match group {
        "chest" => icon::TREASURE_CHEST,
        "safe" => icon::LOCK_KEY,
        "puzzle" => icon::PUZZLE_PIECE,
        "combat" => icon::SWORD,
        "mail" => icon::ENVELOPE_SIMPLE,
        "lore" => icon::SCROLL,
        _ => icon::DIAMOND,
    }
}

pub fn status_color(state: &str) -> Color32 {
    match state {
        "collected" => color::OK,
        "postponed" => color::WARN,
        "review" => color::REVIEW,
        _ => color::TEXT,
    }
}

/// Смешать цвет с поверхностью панели: заливки чипов, плиток и бейджей.
pub fn tint(c: Color32, amount: f32) -> Color32 {
    color::SURFACE.lerp_to_gamma(c, amount)
}

/// Тон компонента: текст/значок, заливка и рамка из одного цвета.
#[derive(Clone, Copy)]
pub struct Tone {
    pub fg: Color32,
    pub fill: Color32,
    pub border: Color32,
}

pub fn tone(c: Color32) -> Tone {
    Tone { fg: c, fill: tint(c, 0.13), border: tint(c, 0.45) }
}

/// Нейтральный (выключено / нет данных).
pub fn tone_off() -> Tone {
    Tone { fg: color::TEXT_MUTED, fill: color::CONTROL, border: color::BORDER_STRONG }
}

/// Тон процента маршрута: чем больше собрано, тем «спокойнее» цвет.
pub fn progress_color(frac: f32) -> Color32 {
    if frac >= 0.999 {
        color::OK
    } else if frac >= 0.4 {
        color::INFO
    } else {
        color::WARN
    }
}

// ---------------------------------------------------------------- шрифты и тема

fn load_font(paths: &[&str]) -> Option<Vec<u8>> {
    paths.iter().find_map(|p| std::fs::read(p).ok())
}

/// Segoe UI из Windows (как в Python-версии); в облаке для снимков — DejaVu; иначе шрифт egui.
/// Значки Phosphor — запасной шрифт сразу после текстового, их можно смешивать с текстом.
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let regular = load_font(&[
        "C:\\Windows\\Fonts\\segoeui.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    ]);
    let semibold = load_font(&[
        "C:\\Windows\\Fonts\\seguisb.ttf",
        "C:\\Windows\\Fonts\\segoeuib.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
    ]);
    let symbols = load_font(&["C:\\Windows\\Fonts\\seguisym.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"]);
    if let Some(b) = regular {
        fonts.font_data.insert("ui".into(), FontData::from_owned(b).into());
        fonts.families.entry(FontFamily::Proportional).or_default().insert(0, "ui".into());
    }
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    egui_phosphor::add_font_bytes_as_family(&mut fonts, font::ICONS_FILL, egui_phosphor::Variant::Fill.font_bytes());
    if let Some(b) = symbols {
        fonts.font_data.insert("symbols".into(), FontData::from_owned(b).into());
        fonts.families.entry(FontFamily::Proportional).or_default().push("symbols".into());
    }
    let mut semi = vec![];
    if let Some(b) = semibold {
        fonts.font_data.insert("ui-semibold".into(), FontData::from_owned(b).into());
        semi.push("ui-semibold".to_string());
    }
    semi.extend(fonts.families[&FontFamily::Proportional].iter().cloned());
    fonts.families.insert(FontFamily::Name(font::SEMIBOLD.into()), semi);
    ctx.set_fonts(fonts);
}

pub fn semibold(px: f32) -> FontId {
    FontId::new(px, FontFamily::Name(font::SEMIBOLD.into()))
}

pub fn regular(px: f32) -> FontId {
    FontId::proportional(px)
}

/// Значок с заливкой (Phosphor Fill): «Старт», «Стоп».
pub fn icon_fill(px: f32) -> FontId {
    FontId::new(px, FontFamily::Name(font::ICONS_FILL.into()))
}

pub fn apply(ctx: &egui::Context) {
    install_fonts(ctx);
    ctx.all_styles_mut(|s| {
        s.text_styles = [
            (TextStyle::Small, regular(font::SMALL)),
            (TextStyle::Body, regular(font::BODY)),
            (TextStyle::Button, regular(font::BODY)),
            (TextStyle::Heading, semibold(font::TITLE)),
            (TextStyle::Monospace, FontId::monospace(font::BODY)),
        ]
        .into();
        let sp = &mut s.spacing;
        sp.item_spacing = egui::vec2(space::SM, space::SM);
        sp.button_padding = egui::vec2(space::MD, 7.0);
        sp.interact_size.y = size::CONTROL_H;
        sp.combo_width = 120.0;
        sp.menu_margin = Margin::same(6);
        let v = &mut s.visuals;
        v.dark_mode = true;
        v.override_text_color = Some(color::TEXT);
        v.panel_fill = color::BG;
        v.window_fill = color::SURFACE;
        v.window_stroke = Stroke::new(1.0, color::BORDER_STRONG);
        v.window_corner_radius = CornerRadius::same(radius::XL);
        v.menu_corner_radius = CornerRadius::same(radius::MD);
        v.extreme_bg_color = color::CONTROL; // поля ввода
        v.text_edit_bg_color = Some(color::CONTROL);
        v.faint_bg_color = color::SURFACE_RAISED;
        v.selection.bg_fill = tint(color::ACTION, 0.35);
        v.selection.stroke = Stroke::new(1.0, color::ACTION);
        v.hyperlink_color = color::PLAYER;
        v.warn_fg_color = color::WARN;
        v.error_fg_color = color::BAD;
        let w = &mut v.widgets;
        for (st, bg) in [
            (&mut w.noninteractive, color::SURFACE),
            (&mut w.inactive, color::CONTROL),
            (&mut w.hovered, color::SURFACE_HOVER),
            (&mut w.active, color::TRACK),
            (&mut w.open, color::SURFACE_HOVER),
        ] {
            st.bg_fill = bg;
            st.weak_bg_fill = bg;
            st.corner_radius = CornerRadius::same(radius::MD);
            st.bg_stroke = Stroke::new(1.0, color::BORDER_STRONG);
            st.fg_stroke = Stroke::new(1.0, color::TEXT);
            st.expansion = 0.0;
        }
        w.noninteractive.fg_stroke = Stroke::new(1.0, color::TEXT_MUTED);
        w.noninteractive.bg_stroke = Stroke::new(1.0, color::BORDER);
        w.hovered.bg_stroke = Stroke::new(1.0, color::TRACK);
        v.slider_trailing_fill = true;
        s.interaction.selectable_labels = false;
    });
}

// ---------------------------------------------------------------- рамки

/// Панель (левая/правая колонка, карта): поверхность с тонкой рамкой и скруглением.
pub fn panel_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(color::SURFACE)
        .stroke(Stroke::new(1.0, color::BORDER))
        .corner_radius(CornerRadius::same(radius::XL))
        .inner_margin(Margin::same(space::MD as i8 + 2))
}

/// Карточка внутри панели.
pub fn card_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(color::SURFACE_RAISED)
        .stroke(Stroke::new(1.0, color::BORDER))
        .corner_radius(CornerRadius::same(radius::LG))
        .inner_margin(Margin::same(space::MD as i8))
}

/// Карточка текущей цели: золотая рамка и тёплая подложка.
pub fn target_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(tint(color::TARGET, 0.09))
        .stroke(Stroke::new(1.0, tint(color::TARGET, 0.5)))
        .corner_radius(CornerRadius::same(radius::LG))
        .inner_margin(Margin::same(space::MD as i8 + 2))
}

/// Окно (диалог) поверх приложения.
pub fn dialog_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(color::SURFACE)
        .stroke(Stroke::new(1.0, color::BORDER_STRONG))
        .corner_radius(CornerRadius::same(radius::XL))
        .inner_margin(Margin::same(space::XL as i8 - 2))
        .shadow(egui::Shadow { offset: [0, 8], blur: 28, spread: 0, color: Color32::from_black_alpha(140) })
}

/// Мягкое свечение вокруг выбранного элемента (рисуется снаружи рамки, текст не задевает).
pub fn glow(ui: &egui::Ui, rect: Rect, rad: u8, c: Color32) {
    let p = ui.painter();
    for (i, a) in [(1.5, 0.28), (3.5, 0.11), (5.5, 0.04)] {
        p.rect_stroke(rect.expand(i), CornerRadius::same(rad.saturating_add(i as u8)), Stroke::new(2.0, c.gamma_multiply(a)), StrokeKind::Middle);
    }
}

// ---------------------------------------------------------------- текст

/// Подпись раздела: мелко, заглавными, приглушённо.
pub fn caption(ui: &mut egui::Ui, text: &str) {
    ui.label(egui::RichText::new(text.to_uppercase()).font(semibold(font::CAPTION)).color(color::TEXT_MUTED).extra_letter_spacing(0.6));
}

/// Подпись раздела со значком слева.
pub fn caption_icon(ui: &mut egui::Ui, ic: &str, text: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.label(egui::RichText::new(ic).font(regular(font::BODY)).color(color::TEXT_MUTED));
        caption(ui, text);
    });
}

pub fn muted(text: impl Into<String>) -> egui::RichText {
    egui::RichText::new(text.into()).color(color::TEXT_MUTED)
}

/// Заголовок диалога или вкладки: значок акцентом и полужирный текст.
pub fn dialog_title(ui: &mut egui::Ui, ic: &str, text: &str, accent: Color32) {
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(ic).font(regular(font::DISPLAY + 3.0)).color(accent));
        ui.label(egui::RichText::new(text).font(semibold(font::DISPLAY)).color(color::TEXT));
    });
    ui.add_space(space::XS);
}

/// Строка «значок + текст с переносом» (место цели, подсказка).
pub fn info_line(ui: &mut egui::Ui, ic: &str, text: impl Into<egui::RichText>, ic_color: Color32) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.label(egui::RichText::new(ic).font(regular(font::BODY)).color(ic_color));
        ui.add(egui::Label::new(text.into()).wrap());
    });
}

/// Тонкий разделитель.
pub fn divider(ui: &mut egui::Ui) {
    let w = ui.available_width();
    let (r, _) = ui.allocate_exact_size(vec2(w, 1.0), Sense::hover());
    ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0, color::BORDER));
}

/// Текст, обрезанный «…» под ширину.
pub fn fit_text(ui: &egui::Ui, text: &str, f: FontId, max: f32) -> String {
    let width = |s: &str| ui.painter().layout_no_wrap(s.to_string(), f.clone(), color::TEXT).size().x;
    if width(text) <= max {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut n = chars.len();
    while n > 1 {
        n -= 1;
        let s: String = chars[..n].iter().collect::<String>() + "…";
        if width(&s) <= max {
            return s;
        }
    }
    "…".into()
}

/// Уменьшить шрифт (не мельче `min`), чтобы текст поместился в ширину.
pub fn shrink_font(ui: &egui::Ui, text: &str, f: FontId, max: f32, min: f32) -> FontId {
    let mut f = f;
    while f.size > min && text_width(ui, text, f.clone()) > max {
        f.size -= 0.5;
    }
    f
}

pub fn text_width(ui: &egui::Ui, text: &str, f: FontId) -> f32 {
    ui.painter().layout_no_wrap(text.to_string(), f, color::TEXT).size().x
}
use text_width as text_w;

// ---------------------------------------------------------------- кнопки

/// Варианты кнопок. Больше вариантов — значит, нужен другой компонент.
#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    /// главное действие экрана: одно-два на окно
    Primary,
    /// обычное действие: подложка с рамкой
    Secondary,
    /// третьестепенное: текстом, без подложки
    Ghost,
    /// переключатель «вкл/выкл» — включённое состояние показывает точка и акцентная рамка
    Toggle(bool),
    /// поле-значение, которое меняют нажатием (сочетание клавиш): утоплено, с рамкой
    Field,
}

pub fn button(ui: &mut egui::Ui, kind: Kind, text: &str, width: Option<f32>) -> Response {
    button_icon(ui, kind, "", text, width)
}

/// Кнопка со значком слева от текста (значок может быть пустым).
pub fn button_icon(ui: &mut egui::Ui, kind: Kind, ic: &str, text: &str, width: Option<f32>) -> Response {
    let (fill, ink, fnt, stroke) = match kind {
        Kind::Primary => (color::ACTION, color::ACTION_INK, semibold(font::BODY), Stroke::NONE),
        Kind::Secondary => (color::CONTROL, color::TEXT, semibold(font::BODY - 0.5), Stroke::new(1.0, color::BORDER_STRONG)),
        Kind::Ghost => (Color32::TRANSPARENT, color::TEXT_MUTED, regular(font::BODY), Stroke::NONE),
        Kind::Toggle(on) => (
            if on { tint(color::ACTION, 0.12) } else { color::CONTROL },
            if on { color::TEXT } else { color::TEXT_MUTED },
            regular(font::BODY),
            Stroke::new(1.0, if on { tint(color::ACTION, 0.55) } else { color::BORDER_STRONG }),
        ),
        Kind::Field => (color::BG, color::TEXT, semibold(font::BODY), Stroke::new(1.0, color::BORDER_STRONG)),
    };
    let ic = match kind {
        Kind::Toggle(on) if ic.is_empty() => if on { "●" } else { "○" },
        _ => ic,
    };
    let h = if kind == Kind::Primary { size::PRIMARY_H - 6.0 } else { size::CONTROL_H };
    let ic_w = if ic.is_empty() { 0.0 } else { text_w(ui, ic, regular(font::ICON)) + 8.0 };
    let tw = text_w(ui, text, fnt.clone());
    let w = width.unwrap_or(tw + ic_w + 2.0 * space::LG);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
    let enabled = ui.is_enabled();
    let hovered = resp.hovered() && enabled;
    let fill = match kind {
        Kind::Primary if !enabled => color::TRACK,
        Kind::Primary if hovered => color::ACTION_HOVER,
        Kind::Ghost if hovered => color::CONTROL,
        _ if hovered => color::SURFACE_HOVER,
        _ => fill,
    };
    let ink = if !enabled { color::TEXT_DISABLED } else if kind == Kind::Ghost && hovered { color::TEXT } else { ink };
    let p = ui.painter();
    p.rect(rect, CornerRadius::same(radius::MD), fill, stroke, StrokeKind::Inside);
    // при заданной ширине кнопка не растёт: длинный текст сначала мельче, потом обрезается «…»
    let max = (w - 2.0 * space::SM - ic_w).max(10.0);
    let fnt = shrink_font(ui, text, fnt, max, font::SMALL - 0.5);
    let label = fit_text(ui, text, fnt.clone(), max);
    let lw = text_w(ui, &label, fnt.clone());
    let x0 = rect.center().x - (lw + ic_w) / 2.0;
    if !ic.is_empty() {
        let ic_col = match kind {
            Kind::Toggle(true) if enabled => color::ACTION_TEXT,
            _ => ink,
        };
        p.text(pos2(x0, rect.center().y), egui::Align2::LEFT_CENTER, ic, regular(font::ICON), ic_col);
    }
    p.text(pos2(x0 + ic_w, rect.center().y), egui::Align2::LEFT_CENTER, label, fnt, ink);
    if enabled { resp.on_hover_cursor(egui::CursorIcon::PointingHand) } else { resp }
}

/// Квадратная кнопка-значок (наложения, прогресс, меню). `on` — состояние переключателя, если это он.
pub fn icon_button(ui: &mut egui::Ui, ic: &str, on: Option<bool>) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size::ICON_BTN, size::ICON_BTN), Sense::click());
    paint_icon_button(ui, rect, resp.hovered(), ic, on);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Рисунок кнопки-значка (для `menu_button` и своих кнопок).
pub fn paint_icon_button(ui: &egui::Ui, rect: Rect, hovered: bool, ic: &str, on: Option<bool>) {
    let active = on == Some(true);
    let fill = if active { tint(color::ACTION, 0.16) } else if hovered { color::SURFACE_HOVER } else { color::CONTROL };
    let border = if active { tint(color::ACTION, 0.6) } else { color::BORDER_STRONG };
    let ink = if active { color::ACTION_TEXT } else if hovered { color::TEXT } else { color::TEXT_MUTED };
    let p = ui.painter();
    p.rect(rect, CornerRadius::same(radius::MD), fill, Stroke::new(1.0, border), StrokeKind::Inside);
    p.text(rect.center(), egui::Align2::CENTER_CENTER, ic, regular(font::ICON + 1.0), ink);
    if active {
        // точка-индикатор «включено»: состояние читается не только цветом
        p.circle_filled(rect.right_top() + vec2(-6.0, 6.0), 2.6, color::ACTION);
    }
}

/// Круглая плавающая кнопка поверх карты.
pub fn float_button(ui: &mut egui::Ui, center: Pos2, ic: &str, enabled: bool, on: bool) -> Response {
    let rect = Rect::from_center_size(center, vec2(size::FLOAT_BTN, size::FLOAT_BTN));
    let id = ui.scope_id().with(("float", ic));
    let resp = ui.interact(rect, id, if enabled { Sense::click() } else { Sense::hover() });
    let p = ui.painter();
    let fill = if on { tint(color::ACTION, 0.22) } else if resp.hovered() && enabled { color::SURFACE_HOVER } else { color::HEADER.gamma_multiply(0.94) };
    let border = if on { tint(color::ACTION, 0.7) } else { color::BORDER_STRONG };
    p.circle(rect.center(), size::FLOAT_BTN / 2.0, fill, Stroke::new(1.0, border));
    p.text(rect.center(), egui::Align2::CENTER_CENTER, ic, regular(font::ICON + 1.0), if enabled { color::TEXT } else { color::TEXT_DISABLED });
    if enabled { resp.on_hover_cursor(egui::CursorIcon::PointingHand) } else { resp }
}

/// Большая кнопка «Старт» / «Стоп»: `running` — чтение экрана включено (кнопка становится контурной).
pub fn start_button(ui: &mut egui::Ui, ic: &str, text: &str, running: bool, compact: bool) -> Response {
    let fnt = semibold(font::BODY + 1.0);
    let label = text.to_uppercase();
    let tw = if compact { 0.0 } else { text_w(ui, &label, fnt.clone()) + 8.0 };
    let iw = text_w(ui, ic, icon_fill(font::ICON));
    let w = (tw + iw + 2.0 * space::LG).max(if compact { size::ICON_BTN + 6.0 } else { 104.0 });
    let (rect, resp) = ui.allocate_exact_size(vec2(w, size::CONTROL_H + 2.0), Sense::click());
    let hovered = resp.hovered();
    let p = ui.painter();
    if running {
        p.rect(rect, CornerRadius::same(radius::MD), if hovered { tint(color::ACTION, 0.25) } else { tint(color::ACTION, 0.14) },
               Stroke::new(1.0, color::ACTION), StrokeKind::Inside);
    } else {
        glow(ui, rect, radius::MD, color::ACTION);
        p.rect_filled(rect, CornerRadius::same(radius::MD), if hovered { color::ACTION_HOVER } else { color::ACTION });
    }
    let ink = if running { color::ACTION_TEXT } else { color::ACTION_INK };
    let x0 = rect.center().x - (tw + iw) / 2.0;
    p.text(pos2(x0, rect.center().y), egui::Align2::LEFT_CENTER, ic, icon_fill(font::ICON), ink);
    if !compact {
        p.text(pos2(x0 + iw + 8.0, rect.center().y), egui::Align2::LEFT_CENTER, label, fnt, ink);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Главная кнопка с подсказкой клавиши справа: «✓ COLLECTED ··· [Mouse5]».
pub fn primary_with_key(ui: &mut egui::Ui, ic: &str, text: &str, key: &str) -> Response {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, size::PRIMARY_H), Sense::click());
    let enabled = ui.is_enabled();
    let fill = if !enabled { color::TRACK } else if resp.hovered() { color::ACTION_HOVER } else { color::ACTION };
    let ink = if enabled { color::ACTION_INK } else { color::TEXT_DISABLED };
    if enabled {
        glow(ui, rect, radius::MD, color::ACTION);
    }
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(radius::MD), fill);
    let x = rect.left() + space::LG;
    p.text(pos2(x, rect.center().y), egui::Align2::LEFT_CENTER, ic, regular(font::ICON + 2.0), ink);
    let fnt = semibold(font::TITLE);
    let title = text.to_uppercase();
    p.text(pos2(x + 26.0, rect.center().y), egui::Align2::LEFT_CENTER, &title, fnt.clone(), ink);
    if !key.is_empty() {
        let left = x + 26.0 + text_w(ui, &title, fnt) + space::MD;
        let max = (rect.right() - space::MD - left - 16.0).max(20.0);
        let key = fit_text(ui, key, regular(font::SMALL), max);
        let g = p.layout_no_wrap(key, regular(font::SMALL), ink);
        let chip = Rect::from_min_size(pos2(rect.right() - space::MD - g.size().x - 16.0, rect.center().y - 12.0), vec2(g.size().x + 16.0, 24.0));
        p.rect_filled(chip, CornerRadius::same(radius::XS), Color32::from_white_alpha(if enabled { 46 } else { 12 }));
        p.galley(chip.center() - g.size() / 2.0, g, ink);
    }
    if enabled { resp.on_hover_cursor(egui::CursorIcon::PointingHand) } else { resp }
}

// ---------------------------------------------------------------- чипы, бейджи

/// Маленький бейдж (процент маршрута, редкость, версия).
pub fn badge(ui: &mut egui::Ui, text: &str, t: Tone) -> Response {
    let g = ui.painter().layout_no_wrap(text.to_string(), semibold(font::SMALL - 0.5), t.fg);
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + 14.0, 20.0), Sense::hover());
    let p = ui.painter();
    p.rect(rect, CornerRadius::same(radius::XS), t.fill, Stroke::new(1.0, t.border), StrokeKind::Inside);
    p.galley(rect.center() - g.size() / 2.0, g, t.fg);
    resp
}

pub fn badge_width(ui: &egui::Ui, text: &str) -> f32 {
    text_w(ui, text, semibold(font::SMALL - 0.5)) + 14.0
}

/// Чип состояния: точка-индикатор, текст и цветная рамка. Цвет всегда дублируется словом («off», «none»).
/// `compact` — только точка (узкое окно); полный текст остаётся во всплывающей подсказке.
pub fn status_pill(ui: &mut egui::Ui, t: Tone, text: &str, hint: &str, compact: bool) -> Response {
    let fnt = regular(font::SMALL);
    let w = status_pill_width(ui, text, compact);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, size::PILL_H), Sense::hover());
    let p = ui.painter();
    p.rect(rect, CornerRadius::same(radius::PILL), t.fill, Stroke::new(1.0, t.border), StrokeKind::Inside);
    if compact {
        p.circle_filled(rect.center(), 4.5, t.fg);
        return resp.on_hover_text(format!("{text}\n{hint}"));
    }
    p.circle_filled(pos2(rect.left() + 13.0, rect.center().y), 4.0, t.fg);
    p.text(pos2(rect.left() + 23.0, rect.center().y), egui::Align2::LEFT_CENTER, text, fnt, t.fg);
    resp.on_hover_text(hint)
}

pub fn status_pill_width(ui: &egui::Ui, text: &str, compact: bool) -> f32 {
    if compact { size::PILL_H } else { text_w(ui, text, regular(font::SMALL)) + 34.0 }
}

/// Совместимость: нейтральный чип с цветной точкой.
pub fn status_chip(ui: &mut egui::Ui, dot: Color32, text: &str, hint: &str) -> Response {
    status_pill(ui, Tone { fg: dot, ..tone_off() }, text, hint, false)
}

/// Подсказка клавиши: «Mouse5» в рамке.
pub fn kbd(ui: &mut egui::Ui, text: &str, on: Color32) {
    let g = ui.painter().layout_no_wrap(text.to_string(), regular(font::SMALL), on.gamma_multiply(0.9));
    let (rect, _) = ui.allocate_exact_size(vec2(g.size().x + 12.0, 22.0), Sense::hover());
    ui.painter().rect(rect, CornerRadius::same(radius::XS), color::BG, Stroke::new(1.0, color::BORDER_STRONG), StrokeKind::Inside);
    ui.painter().galley(rect.center() - g.size() / 2.0, g, on.gamma_multiply(0.9));
}

/// Бейдж версии рядом с названием.
pub fn version_badge(ui: &mut egui::Ui, v: &str) -> Response {
    badge(ui, &format!("v{v}"), tone(color::ACTION_TEXT))
}

// ---------------------------------------------------------------- вкладки и переключатели

/// Одна вкладка (совместимость): розовая «таблетка», если выбрана.
pub fn tab(ui: &mut egui::Ui, text: &str, selected: bool) -> Response {
    let fnt = semibold(font::BODY);
    let (rect, resp) = ui.allocate_exact_size(vec2(text_w(ui, text, fnt) + 2.0 * space::LG, size::CONTROL_H - 4.0), Sense::click());
    paint_tab(ui, rect, resp.hovered(), "", text, selected, false);
    resp
}

fn paint_tab(ui: &egui::Ui, rect: Rect, hovered: bool, ic: &str, text: &str, selected: bool, icon_only: bool) {
    let p = ui.painter();
    if selected {
        p.rect_filled(rect, CornerRadius::same(radius::SM), color::ACTION);
    } else if hovered {
        p.rect_filled(rect, CornerRadius::same(radius::SM), color::SURFACE_HOVER);
    }
    let ink = if selected { color::ACTION_INK } else if hovered { color::TEXT } else { color::TEXT_MUTED };
    let fnt = semibold(font::BODY);
    if icon_only || text.is_empty() {
        p.text(rect.center(), egui::Align2::CENTER_CENTER, ic, regular(font::ICON), ink);
        return;
    }
    let iw = if ic.is_empty() { 0.0 } else { text_w(ui, ic, regular(font::ICON)) + 7.0 };
    let x0 = rect.center().x - (iw + text_w(ui, text, fnt.clone())) / 2.0;
    if !ic.is_empty() {
        p.text(pos2(x0, rect.center().y), egui::Align2::LEFT_CENTER, ic, regular(font::ICON), ink);
    }
    p.text(pos2(x0 + iw, rect.center().y), egui::Align2::LEFT_CENTER, text, fnt, ink);
}

fn tab_item_w(ui: &egui::Ui, ic: &str, text: &str, icon_only: bool) -> f32 {
    if icon_only {
        return 40.0;
    }
    let iw = if ic.is_empty() { 0.0 } else { text_w(ui, ic, regular(font::ICON)) + 7.0 };
    iw + text_w(ui, text, semibold(font::BODY)) + 2.0 * 14.0
}

/// Ширина панели вкладок — чтобы поставить её по центру шапки.
pub fn tab_bar_width(ui: &egui::Ui, items: &[(&str, &str)], icon_only: bool) -> f32 {
    items.iter().map(|(i, t)| tab_item_w(ui, i, t, icon_only)).sum::<f32>() + 2.0 * 4.0 + 2.0 * (items.len() as f32 - 1.0)
}

/// Панель вкладок со значками в общей подложке. Возвращает индекс щёлкнутой вкладки.
pub fn tab_bar(ui: &mut egui::Ui, items: &[(&str, &str)], selected: Option<usize>, icon_only: bool) -> Option<usize> {
    let w = tab_bar_width(ui, items, icon_only);
    let (rect, _) = ui.allocate_exact_size(vec2(w, size::CONTROL_H + 4.0), Sense::hover());
    ui.painter().rect(rect, CornerRadius::same(radius::LG), color::SURFACE, Stroke::new(1.0, color::BORDER_STRONG), StrokeKind::Inside);
    let mut x = rect.left() + 4.0;
    let mut out = None;
    for (i, (ic, text)) in items.iter().enumerate() {
        let iw = tab_item_w(ui, ic, text, icon_only);
        let r = Rect::from_min_size(pos2(x, rect.top() + 4.0), vec2(iw, rect.height() - 8.0));
        let resp = ui.interact(r, ui.scope_id().with(("tab", i)), Sense::click());
        paint_tab(ui, r, resp.hovered(), ic, text, Some(i) == selected, icon_only);
        let resp = if icon_only { resp.on_hover_text(*text) } else { resp };
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if resp.clicked() {
            out = Some(i);
        }
        x += iw + 2.0;
    }
    out
}

/// Выключатель: розовая дорожка и белая ручка, когда включён.
pub fn switch(ui: &mut egui::Ui, on: &mut bool, text: &str) -> Response {
    let w = ui.available_width();
    let (rect, mut resp) = ui.allocate_exact_size(vec2(w, 28.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let p = ui.painter();
    let track = Rect::from_min_size(pos2(rect.left(), rect.center().y - 10.0), vec2(36.0, 20.0));
    let t = ui.ctx().animate_bool(resp.id, *on);
    p.rect_filled(track, CornerRadius::same(10), color::TRACK.lerp_to_gamma(color::ACTION, t));
    let knob_x = egui::lerp(track.left() + 10.0..=track.right() - 10.0, t);
    p.circle_filled(pos2(knob_x, track.center().y), 7.5, color::TEXT_MUTED.lerp_to_gamma(color::ACTION_INK, t));
    let label = fit_text(ui, text, regular(font::BODY), w - 48.0);
    p.text(pos2(track.right() + 10.0, rect.center().y), egui::Align2::LEFT_CENTER, label, regular(font::BODY),
           if resp.hovered() { color::TEXT } else { color::TEXT.gamma_multiply(0.92) });
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Сегментированный переключатель: равные доли ширины, выбранный сегмент залит бирюзовым.
/// `items` — (подпись, второе значение мелко, например число). Возвращает выбранный индекс, если щёлкнули.
pub fn segmented(ui: &mut egui::Ui, items: &[(&str, Option<String>)], selected: usize, enabled: bool) -> Option<usize> {
    let w = ui.available_width();
    let two = items.iter().any(|i| i.1.is_some());
    let h = if two { 44.0 } else { size::CONTROL_H + 2.0 };
    let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    let p = ui.painter().clone();
    p.rect(rect, CornerRadius::same(radius::MD), color::CONTROL, Stroke::new(1.0, color::BORDER_STRONG), StrokeKind::Inside);
    let n = items.len().max(1) as f32;
    let seg = (rect.width() - 6.0) / n;
    let mut out = None;
    for (i, (label, sub)) in items.iter().enumerate() {
        let r = Rect::from_min_size(pos2(rect.left() + 3.0 + seg * i as f32, rect.top() + 3.0), vec2(seg, h - 6.0));
        let resp = ui.interact(r, ui.scope_id().with(("seg", i, *label)), if enabled { Sense::click() } else { Sense::hover() });
        let sel = i == selected;
        if sel {
            let fill = if !enabled { color::TRACK } else if resp.hovered() { color::SELECT_HOVER } else { color::SELECT };
            p.rect_filled(r, CornerRadius::same(radius::SM), fill);
        } else if resp.hovered() && enabled {
            p.rect_filled(r, CornerRadius::same(radius::SM), color::SURFACE_HOVER);
        }
        let ink = if !enabled { color::TEXT_DISABLED } else if sel { color::ACTION_INK } else { color::TEXT_MUTED };
        let fnt = semibold(if two { font::SMALL } else { font::BODY - 0.5 });
        let text = fit_text(ui, label, fnt.clone(), r.width() - 10.0);
        if let Some(sub) = sub {
            p.text(pos2(r.center().x, r.top() + 12.0), egui::Align2::CENTER_CENTER, text, fnt, ink);
            p.text(pos2(r.center().x, r.bottom() - 10.0), egui::Align2::CENTER_CENTER, sub, semibold(font::BODY), ink);
        } else {
            p.text(r.center(), egui::Align2::CENTER_CENTER, text, fnt, ink);
        }
        if resp.hovered() && enabled {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if resp.clicked() {
            out = Some(i);
        }
    }
    out
}

// ---------------------------------------------------------------- карточки и данные

/// Тонкая полоса прогресса.
pub fn progress_bar(ui: &mut egui::Ui, frac: f32, fill: Color32, h: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    let p = ui.painter();
    let rr = CornerRadius::same((h / 2.0).ceil() as u8);
    p.rect_filled(rect, rr, color::TRACK.gamma_multiply(0.8));
    let mut f = rect;
    f.set_width((rect.width() * frac.clamp(0.0, 1.0)).max(if frac > 0.0 { h } else { 0.0 }));
    p.rect_filled(f, rr, fill);
}

/// Карточка маршрута: название, «x of y left · z%», бейдж процента и полоска; выбранная — розовая рамка со свечением.
pub fn route_card(ui: &mut egui::Ui, title: &str, sub: &str, frac: f32, selected: bool) -> Response {
    let pct = format!("{:.0}%", frac * 100.0);
    let accent = if selected { color::ACTION } else { progress_color(frac) };
    let frame = egui::Frame::new()
        .fill(if selected { tint(color::ACTION, 0.10) } else { color::SURFACE_RAISED })
        .stroke(Stroke::new(if selected { 1.5 } else { 1.0 }, if selected { color::ACTION } else { color::BORDER }))
        .corner_radius(CornerRadius::same(radius::LG))
        .inner_margin(Margin { left: 12, right: 10, top: 10, bottom: 10 });
    let inner = frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 4.0;
        let bw = badge_width(ui, &pct);
        ui.horizontal_top(|ui| {
            let tw = ui.available_width() - bw - space::SM;
            ui.scope(|ui| {
                ui.set_max_width(tw);
                ui.add(egui::Label::new(egui::RichText::new(title).font(semibold(font::BODY)).color(color::TEXT)).wrap());
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                badge(ui, &pct, tone(if selected { color::ACTION_TEXT } else { accent }));
            });
        });
        ui.label(egui::RichText::new(sub).font(regular(font::SMALL)).color(color::TEXT_MUTED));
        ui.add_space(2.0);
        progress_bar(ui, frac, if selected { color::ACTION } else { tint(accent, 0.6) }, 3.0);
    });
    let resp = inner.response.interact(Sense::click());
    if selected {
        glow(ui, resp.rect, radius::LG, color::ACTION);
    } else if resp.hovered() {
        ui.painter().rect_stroke(resp.rect, CornerRadius::same(radius::LG), Stroke::new(1.0, color::TRACK), StrokeKind::Inside);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Плитки-счётчики очереди («Left / Postponed / Review / Collected»): цветной тон, выбранная — ярче и с толстой рамкой.
pub fn counter_tiles(ui: &mut egui::Ui, items: &[(&str, usize, Color32)], selected: usize, h: f32) -> Option<usize> {
    let w = ui.available_width();
    let gap = 6.0;
    let n = items.len().max(1) as f32;
    let tw = (w - gap * (n - 1.0)) / n;
    let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    let mut out = None;
    for (i, (label, count, c)) in items.iter().enumerate() {
        let r = Rect::from_min_size(pos2(rect.left() + (tw + gap) * i as f32, rect.top()), vec2(tw, h));
        let resp = ui.interact(r, ui.scope_id().with(("tile", i)), Sense::click());
        let sel = i == selected;
        let hov = resp.hovered();
        let p = ui.painter();
        let fill = tint(*c, if sel { 0.26 } else if hov { 0.18 } else { 0.10 });
        let border = if sel { *c } else { tint(*c, 0.40) };
        p.rect(r, CornerRadius::same(radius::MD), fill, Stroke::new(if sel { 1.5 } else { 1.0 }, border), StrokeKind::Inside);
        let fnt = shrink_font(ui, label, regular(font::SMALL - 0.5), r.width() - 8.0, 10.0);
        let lbl = fit_text(ui, label, fnt.clone(), r.width() - 6.0);
        let p = ui.painter();
        p.text(pos2(r.center().x, r.top() + h * 0.3), egui::Align2::CENTER_CENTER, lbl, fnt, if sel { color::TEXT } else { *c });
        p.text(pos2(r.center().x, r.bottom() - h * 0.3), egui::Align2::CENTER_CENTER, count.to_string(), semibold(font::TITLE), if sel { color::TEXT } else { *c });
        if hov {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if resp.clicked() {
            out = Some(i);
        }
    }
    out
}

/// Поле поиска со значком лупы и крестиком очистки.
pub fn search_field(ui: &mut egui::Ui, text: &mut String, hint: &str) -> Response {
    let frame = egui::Frame::new()
        .fill(color::CONTROL)
        .stroke(Stroke::new(1.0, color::BORDER_STRONG))
        .corner_radius(CornerRadius::same(radius::MD))
        .inner_margin(Margin { left: 10, right: 8, top: 1, bottom: 1 });
    frame.show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.label(egui::RichText::new(icon::MAGNIFYING_GLASS).font(regular(font::ICON)).color(color::TEXT_MUTED));
            let clear_w = if text.is_empty() { 0.0 } else { 20.0 };
            let r = ui.add(egui::TextEdit::singleline(text).hint_text(muted(hint)).frame(egui::Frame::NONE)
                .desired_width(ui.available_width() - clear_w).margin(Margin::symmetric(0, 2)).align(egui::Align2::LEFT_CENTER));
            if !text.is_empty() {
                let c = ui.add(egui::Button::new(egui::RichText::new(icon::X).font(regular(font::SMALL)).color(color::TEXT_MUTED)).frame(false));
                if c.clicked() {
                    text.clear();
                }
            }
            r
        }).inner
    }).inner
}

/// Подпись выбранного варианта со значком слева (ComboBox).
pub fn with_icon(ic: &str, text: &str) -> String {
    format!("{ic}   {text}")
}
