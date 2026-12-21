//! Логотип: голова свинки анфас. Рисуется фигурами egui (чётко при любом масштабе экрана);
//! геометрия та же, что в assets/logo.svg (координаты в квадрате 256×256).
//! Для значка окна и exe — assets/logo_256.png и assets/icon.ico (их делает rust/assets/make_logo.py).

use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, vec2};

const PINK: Color32 = Color32::from_rgb(0xff, 0x8f, 0xab);
const OUTLINE: Color32 = Color32::from_rgb(0xb8, 0x3a, 0x62);
const EAR_IN: Color32 = Color32::from_rgb(0xf0, 0x62, 0x8a);
const CHEEK: Color32 = Color32::from_rgb(0xff, 0x74, 0x99);
const EYE: Color32 = Color32::from_rgb(0x2a, 0x10, 0x19);
const SNOUT: Color32 = Color32::from_rgb(0xff, 0xc2, 0xd1);
const NOSTRIL: Color32 = Color32::from_rgb(0x8f, 0x2a, 0x46);

/// PNG 256×256 с прозрачным фоном — для значка окна.
pub const PNG_256: &[u8] = include_bytes!("../../assets/logo_256.png");

/// Значок окна (заголовок, панель задач) из встроенного PNG.
pub fn icon_data() -> Option<egui::IconData> {
    let img = image::load_from_memory(PNG_256).ok()?.into_rgba8();
    let (width, height) = img.dimensions();
    Some(egui::IconData { rgba: img.into_raw(), width, height })
}

/// Занять квадрат size×size в разметке и нарисовать в нём логотип.
pub fn logo(ui: &mut egui::Ui, size: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(size, size), egui::Sense::hover());
    paint(ui.painter(), rect);
}

/// Нарисовать логотип в прямоугольнике (вписывается по меньшей стороне).
pub fn paint(p: &Painter, rect: Rect) {
    let side = rect.width().min(rect.height());
    let k = side / 256.0;
    let o = rect.center() - vec2(side, side) / 2.0;
    let at = |x: f32, y: f32| -> Pos2 { o + vec2(x, y) * k };
    let ell = |x: f32, y: f32, rx: f32, ry: f32, c: Color32| Shape::ellipse_filled(at(x, y), vec2(rx, ry) * k, c);
    let tri = |pts: [(f32, f32); 3], fill: Color32, stroke: Stroke| {
        Shape::convex_polygon(pts.iter().map(|&(x, y)| at(x, y)).collect(), fill, stroke)
    };
    // обводка не тоньше 1 px, иначе на 16–24 px голова сливается с фоном
    let ow = |w: f32| (w * k).max(1.0);
    // уши (за головой)
    for (a, b, c, i1, i2, i3) in [
        ((38.0, 112.0), (26.0, 34.0), (106.0, 54.0), (54.0, 96.0), (44.0, 54.0), (88.0, 64.0)),
        ((218.0, 112.0), (230.0, 34.0), (150.0, 54.0), (202.0, 96.0), (212.0, 54.0), (168.0, 64.0)),
    ] {
        // скруглённые углы, как stroke-linejoin=round в svg
        let r = ow(10.0) / 2.0;
        for (x, y) in [a, b, c] {
            p.circle_filled(at(x, y), r, OUTLINE);
        }
        p.add(tri([a, b, c], PINK, Stroke::new(ow(10.0), OUTLINE)));
        p.add(tri([a, b, c], PINK, Stroke::NONE));
        p.add(tri([i1, i2, i3], EAR_IN, Stroke::NONE));
    }
    // голова: обводка — эллипс побольше под заливкой
    let hw = ow(10.0) / 2.0 / k;
    p.add(ell(128.0, 146.0, 102.0 + hw, 88.0 + hw, OUTLINE));
    p.add(ell(128.0, 146.0, 102.0 - hw, 88.0 - hw, PINK));
    // щёки
    p.add(ell(60.0, 170.0, 17.0, 11.0, CHEEK));
    p.add(ell(196.0, 170.0, 17.0, 11.0, CHEEK));
    // глаза с бликами
    for x in [86.0, 170.0] {
        p.add(ell(x, 126.0, 12.0, 15.0, EYE));
        if side >= 20.0 {
            p.circle_filled(at(x + 4.0, 120.0), 4.5 * k, Color32::WHITE);
        }
    }
    // пятачок
    let sw = ow(7.0) / 2.0 / k;
    p.add(ell(128.0, 176.0, 52.0 + sw, 37.0 + sw, OUTLINE));
    p.add(ell(128.0, 176.0, 52.0 - sw, 37.0 - sw, SNOUT));
    p.add(ell(109.0, 176.0, 9.0, 14.0, NOSTRIL));
    p.add(ell(147.0, 176.0, 9.0, 14.0, NOSTRIL));
}
