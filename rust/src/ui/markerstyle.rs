//! Как рисовать точки: круги или значки по виду задания, размер, цвета групп (markerstyle.py + marker_icons.py).
//! Значки нарисованы кодом, ничего не берётся из игры.

use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, vec2};
use serde_json::{Value, json};

pub const GROUPS: [&str; 7] = ["chest", "safe", "puzzle", "combat", "mail", "lore", "other"];

pub fn default_color(group: &str) -> Color32 {
    super::theme::group_color(group)
}

/// Вид задания для образца группы.
pub fn sample_type(group: &str) -> i64 {
    match group {
        "chest" => 2,
        "safe" => 5,
        "puzzle" => 7,
        "combat" => 15,
        "mail" => 17,
        "lore" => 21,
        _ => 101,
    }
}

pub fn glyph_for(type_id: i64) -> &'static str {
    match type_id {
        1 | 2 | 3 | 4 | 16 => "chest",
        5 => "safe",
        6 | 7 | 9 | 53 => "puzzle",
        8 => "bulb",
        10 | 19 | 48 => "bolt",
        12 | 14 | 15 | 49 | 50 | 51 => "swords",
        17 => "parcel",
        18 => "envelope",
        21 | 60 | 61 | 64 => "scroll",
        22 => "frame",
        26 => "check",
        101 => "pin",
        102 => "speech",
        _ => "diamond",
    }
}

pub fn hex(c: Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
}

pub fn parse_hex(s: &str) -> Option<Color32> {
    let s = s.strip_prefix('#')?;
    if s.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(s, 16).ok()?;
    Some(Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8))
}

#[derive(Clone, PartialEq)]
pub struct MarkerStyle {
    pub icons: bool,
    pub size: f32, // 0.6 … 1.8
    pub colors: Vec<(String, Color32)>,
}

impl MarkerStyle {
    pub fn from_config(v: &Value) -> MarkerStyle {
        let icons = v["mode"].as_str() == Some("icons");
        let size = v["size"].as_f64().unwrap_or(1.0).clamp(0.6, 1.8) as f32;
        let colors = v["colors"].as_object().map(|o| {
            o.iter().filter(|(g, _)| GROUPS.contains(&g.as_str()))
                .filter_map(|(g, c)| Some((g.clone(), parse_hex(c.as_str()?)?))).collect()
        }).unwrap_or_default();
        MarkerStyle { icons, size, colors }
    }

    /// Хранятся только отличия от умолчаний.
    pub fn to_config(&self) -> Value {
        let custom: serde_json::Map<String, Value> = self.colors.iter()
            .filter(|(g, c)| *c != default_color(g))
            .map(|(g, c)| (g.clone(), json!(hex(*c)))).collect();
        json!({"mode": if self.icons { "icons" } else { "circles" }, "size": (self.size * 100.0).round() / 100.0, "colors": custom})
    }

    pub fn color(&self, group: &str) -> Color32 {
        self.colors.iter().find(|(g, _)| g == group).map(|(_, c)| *c).unwrap_or_else(|| default_color(group))
    }

    pub fn set_color(&mut self, group: &str, c: Color32) {
        self.colors.retain(|(g, _)| g != group);
        if c != default_color(group) {
            self.colors.push((group.to_string(), c));
        }
    }

    pub fn is_custom(&self, group: &str) -> bool {
        self.color(group) != default_color(group)
    }
}

/// Смешать два цвета без потери непрозрачности (t = 0 → a, t = 1 → b).
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

/// Яркость 0…255 (приближённо, по sRGB).
fn luma(c: Color32) -> f32 {
    0.299 * c.r() as f32 + 0.587 * c.g() as f32 + 0.114 * c.b() as f32
}

/// Серый, к которому тянем «взятые» и спорные точки: цвет гаснет, но точка остаётся непрозрачной.
const DIM_GREY: Color32 = Color32::from_rgb(0x6e, 0x74, 0x80);

/// Приглушить цвет: 0 — как есть, 1 — совсем серый. Альфа не трогается (в отличие от gamma_multiply).
pub fn dim(c: Color32, amount: f32) -> Color32 {
    mix(c, DIM_GREY, amount)
}

/// Насколько гасить точку по её состоянию: взята — сильно, спорная — немного.
pub fn dim_for(state: &str, disputed: bool) -> f32 {
    if state == "collected" { 0.68 } else if disputed { 0.35 } else { 0.0 }
}

const PLATE_DARK: Color32 = Color32::from_rgb(0x12, 0x15, 0x1b);
const PLATE_LIGHT: Color32 = Color32::from_rgb(0xee, 0xf0, 0xf4);

/// Значок диаметром d: тёмная непрозрачная плашка, обод и рисунок цветом группы.
/// ring — дополнительное кольцо снаружи (отложено, на проверке).
pub fn draw_icon(p: &Painter, c: Pos2, d: f32, type_id: i64, color: Color32, ring: Option<Color32>) {
    draw_icon_dim(p, c, d, type_id, color, ring, 0.0);
}

/// То же, с приглушением 0…1 (взятые/спорные). Плашка всегда непрозрачна: на любом фоне и при любом цвете
/// значок читается. Для очень тёмного цвета плашка светлая, иначе рисунок слился бы с ней.
pub fn draw_icon_dim(p: &Painter, c: Pos2, d: f32, type_id: i64, color: Color32, ring: Option<Color32>, dim_amount: f32) {
    let half = d / 2.0;
    let light = luma(color) < 92.0;
    let base_plate = if light { PLATE_LIGHT } else { PLATE_DARK };
    let ink = dim(color, dim_amount);
    // плашка слегка тонирована цветом группы — группу видно даже по силуэту
    let plate = mix(base_plate, ink, if light { 0.10 } else { 0.16 });
    let plate = if dim_amount > 0.0 { mix(plate, if light { Color32::from_rgb(0xb8, 0xbc, 0xc4) } else { Color32::from_rgb(0x22, 0x25, 0x2b) }, dim_amount * 0.6) } else { plate };
    let rim_w = (d * 0.075).clamp(1.2, 2.6);
    let mut outer = half;
    if let Some(r) = ring {
        // внешнее кольцо состояния, отделено от обода тонкой тёмной щелью
        let w = (d * 0.11).clamp(2.0, 3.4);
        p.circle_filled(c, half + w * 0.5 + 0.6, Color32::from_black_alpha(150));
        p.circle_stroke(c, half + 0.2, Stroke::new(w, r));
        outer = half - w * 0.5;
    }
    // тень и тонкий чёрный контур — отрыв от пёстрой подложки
    p.circle_filled(c + vec2(0.0, 0.8), outer, Color32::from_black_alpha(110));
    p.circle_filled(c, outer, Color32::from_rgb(0x07, 0x08, 0x0a));
    p.circle_filled(c, outer - 0.8, ink);
    p.circle_filled(c, outer - 0.8 - rim_w, plate);
    let s = (outer - 0.8 - rim_w) * 0.78;
    draw_glyph(p, glyph_for(type_id), c, s, ink, plate);
}

/// Рисунок в квадрате −1…1 вокруг c, масштаб s. ink — цвет рисунка, knock — цвет плашки (прорези).
fn draw_glyph(p: &Painter, name: &str, c: Pos2, s: f32, ink: Color32, knock: Color32) {
    let pt = |x: f32, y: f32| c + vec2(x, y) * s;
    let rect = |x0: f32, y0: f32, x1: f32, y1: f32| Rect::from_min_max(pt(x0, y0), pt(x1, y1));
    let poly = |pts: &[(f32, f32)], col: Color32| Shape::convex_polygon(pts.iter().map(|&(x, y)| pt(x, y)).collect(), col, Stroke::NONE);
    // толщина линий не тоньше 1.3 px — иначе на 16 px рисунок рассыпается
    let w = |k: f32| (k * s).max(1.3);
    let line = |a: (f32, f32), b: (f32, f32), k: f32, col: Color32| Shape::line_segment([pt(a.0, a.1), pt(b.0, b.1)], Stroke::new(w(k), col));
    let path = |pts: &[(f32, f32)], k: f32, col: Color32| Shape::line(pts.iter().map(|&(x, y)| pt(x, y)).collect(), Stroke::new(w(k), col));
    let round = |k: f32| egui::CornerRadius::same((k * s).round().clamp(0.0, 255.0) as u8);
    match name {
        "chest" => {
            // крышка-дуга, корпус, щель между ними и замок
            p.rect_filled(rect(-0.95, -0.8, 0.95, -0.05), round(0.45), ink);
            p.rect_filled(rect(-0.95, -0.3, 0.95, 0.85), round(0.12), ink);
            p.add(line((-0.95, -0.12), (0.95, -0.12), 0.16, knock));
            p.rect_filled(rect(-0.22, -0.38, 0.22, 0.22), round(0.08), knock);
            p.rect_filled(rect(-0.08, -0.22, 0.08, 0.08), 0.0, ink);
        }
        "safe" => {
            // ящик с ножками и кодовым диском
            p.rect_filled(rect(-0.88, -0.88, 0.88, 0.7), round(0.2), ink);
            p.rect_filled(rect(-0.75, 0.6, -0.38, 0.95), 0.0, ink);
            p.rect_filled(rect(0.38, 0.6, 0.75, 0.95), 0.0, ink);
            p.circle_filled(pt(0.0, -0.09), 0.56 * s, knock);
            p.circle_filled(pt(0.0, -0.09), 0.36 * s, ink);
            p.circle_filled(pt(0.0, -0.09), (0.13 * s).max(0.7), knock);
        }
        "puzzle" => {
            // деталь пазла: квадрат, выступ сверху и справа, выемка слева
            p.rect_filled(rect(-0.8, -0.45, 0.45, 0.8), round(0.08), ink);
            p.circle_filled(pt(-0.17, -0.55), 0.3 * s, ink);
            p.circle_filled(pt(0.55, 0.18), 0.3 * s, ink);
            p.circle_filled(pt(-0.8, 0.18), 0.24 * s, knock);
        }
        "bulb" => {
            // лампа: колба, цоколь с полосками, блик
            p.circle_filled(pt(0.0, -0.28), 0.62 * s, ink);
            p.add(poly(&[(-0.4, 0.0), (0.4, 0.0), (0.3, 0.42), (-0.3, 0.42)], ink));
            p.rect_filled(rect(-0.3, 0.48, 0.3, 0.68), 0.0, ink);
            p.rect_filled(rect(-0.2, 0.74, 0.2, 0.92), round(0.08), ink);
            p.add(Shape::line(
                (0..6).map(|i| {
                    let a = std::f32::consts::PI * (1.1 + 0.07 * i as f32);
                    pt(0.38 * a.cos(), -0.28 + 0.38 * a.sin())
                }).collect(),
                Stroke::new(w(0.12), knock),
            ));
        }
        "bolt" => {
            // молния: два встречных треугольника, перекрытых посередине
            p.add(poly(&[(0.32, -0.95), (-0.58, 0.16), (0.12, 0.16)], ink));
            p.add(poly(&[(-0.32, 0.95), (0.58, -0.16), (-0.12, -0.16)], ink));
        }
        "swords" => {
            // два скрещённых меча: клинок, гарда, рукоять
            for sx in [1.0f32, -1.0] {
                p.add(poly(&[(-0.9 * sx, -0.9), (-0.58 * sx, -0.78), (0.42 * sx, 0.28), (0.28 * sx, 0.42), (-0.78 * sx, -0.58)], ink));
                p.add(line((0.16 * sx, 0.66), (0.66 * sx, 0.16), 0.2, ink));
                p.add(line((0.42 * sx, 0.42), (0.86 * sx, 0.86), 0.28, ink));
            }
        }
        "parcel" => {
            // коробка: крышка шире корпуса, лента посередине
            p.rect_filled(rect(-0.72, -0.35, 0.72, 0.88), round(0.08), ink);
            p.rect_filled(rect(-0.9, -0.72, 0.9, -0.28), round(0.08), ink);
            p.add(line((-0.9, -0.28), (0.9, -0.28), 0.12, knock));
            p.rect_filled(rect(-0.13, -0.72, 0.13, 0.88), 0.0, knock);
        }
        "envelope" => {
            p.rect_filled(rect(-0.92, -0.62, 0.92, 0.66), round(0.14), ink);
            p.add(path(&[(-0.78, -0.48), (0.0, 0.14), (0.78, -0.48)], 0.16, knock));
        }
        "scroll" => {
            // свиток: лист и два валика
            p.rect_filled(rect(-0.6, -0.7, 0.6, 0.7), 0.0, ink);
            p.rect_filled(rect(-0.85, -0.92, 0.85, -0.58), round(0.17), ink);
            p.rect_filled(rect(-0.85, 0.58, 0.85, 0.92), round(0.17), ink);
            p.add(line((-0.85, -0.52), (0.85, -0.52), 0.1, knock));
            p.add(line((-0.85, 0.52), (0.85, 0.52), 0.1, knock));
            for y in [-0.25, 0.05, 0.3] {
                p.add(line((-0.35, y), (0.35, y), 0.12, knock));
            }
        }
        "frame" => {
            // картина: рама, горы и солнце
            p.rect_filled(rect(-0.92, -0.75, 0.92, 0.75), round(0.08), ink);
            p.rect_filled(rect(-0.66, -0.5, 0.66, 0.5), 0.0, knock);
            p.add(poly(&[(-0.66, 0.5), (-0.2, -0.1), (0.15, 0.5)], ink));
            p.add(poly(&[(-0.05, 0.5), (0.3, 0.08), (0.66, 0.5)], ink));
            p.circle_filled(pt(0.32, -0.22), 0.14 * s, ink);
        }
        "check" => {
            p.add(path(&[(-0.75, 0.02), (-0.22, 0.58), (0.78, -0.6)], 0.34, ink));
        }
        "pin" => {
            p.circle_filled(pt(0.0, -0.28), 0.62 * s, ink);
            p.add(poly(&[(-0.54, 0.02), (0.54, 0.02), (0.0, 0.95)], ink));
            p.circle_filled(pt(0.0, -0.28), 0.24 * s, knock);
        }
        "speech" => {
            p.rect_filled(rect(-0.92, -0.78, 0.92, 0.48), round(0.4), ink);
            p.add(poly(&[(-0.5, 0.3), (0.0, 0.3), (-0.62, 0.95)], ink));
            for x in [-0.42, 0.0, 0.42] {
                p.circle_filled(pt(x, -0.15), (0.12 * s).max(0.8), knock);
            }
        }
        _ => {
            // самоцвет: огранка сверху, острие снизу
            p.add(poly(&[(-0.9, -0.28), (-0.48, -0.78), (0.48, -0.78), (0.9, -0.28), (0.0, 0.9)], ink));
            p.add(line((-0.9, -0.28), (0.9, -0.28), 0.1, knock));
            p.add(path(&[(-0.22, -0.78), (0.0, -0.28), (0.22, -0.78)], 0.1, knock));
        }
    }
}

/// Размер значка на экране: чуть растёт при приближении карты.
pub fn icon_px(size: f32, zoom: f32) -> f32 {
    (22.0 * size * zoom.powf(0.12).clamp(0.8, 1.25)).clamp(12.0, 40.0)
}

