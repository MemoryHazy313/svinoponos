//! Наложения поверх игры (как overlay.py и minimap_overlay.py):
//! - «стрелка»: таблетка с шевроном к цели, расстоянием, названием и кодом сейфа;
//! - «мини-карта»: круг ровно над мини-картой игры, повёрнутый как камера, — полупрозрачная карта,
//!   точки маршрута, цель и линия к ней; цель за краем — стрелка на ободе.
//! Оба окна прозрачны для мыши, не берут фокус и сами не попадают в захват экрана.
//! Показываются только после «Старт» и пока игра в фокусе.

use std::time::Instant;

use egui::{Color32, Pos2, Shape, Stroke, ViewportBuilder, ViewportId, pos2, vec2};

use super::theme::{self, color};
use crate::glossary;
use crate::locator::MAP_PER_PX;
use crate::markers::Marker;
use crate::navigation::shortest_turn;
use crate::winapi::{self, GameWindow};

pub const ARROW_TITLE: &str = "SvinoPonos · arrow";
pub const MM_TITLE: &str = "SvinoPonos · minimap";

/// Стиль стрелки поверх игры.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ArrowStyle {
    /// таблетка: стрелка, расстояние, название точки и код сейфа
    Full,
    /// маленькая таблетка: стрелка и расстояние
    Compact,
    /// только стрелка и расстояние под ней, без подложки
    Chevron,
}

impl ArrowStyle {
    pub const ALL: [ArrowStyle; 3] = [ArrowStyle::Full, ArrowStyle::Compact, ArrowStyle::Chevron];
    pub fn key(self) -> &'static str {
        match self {
            ArrowStyle::Full => "full",
            ArrowStyle::Compact => "compact",
            ArrowStyle::Chevron => "chevron",
        }
    }
    pub fn from_key(k: &str) -> ArrowStyle {
        match k {
            "compact" => ArrowStyle::Compact,
            "chevron" => ArrowStyle::Chevron,
            _ => ArrowStyle::Full,
        }
    }
    /// размер при масштабе 1, точки
    fn base(self) -> (f32, f32) {
        match self {
            ArrowStyle::Full => (320.0, 64.0),
            ArrowStyle::Compact => (176.0, 56.0),
            ArrowStyle::Chevron => (120.0, 118.0),
        }
    }
}

/// Внешний вид и место стрелки (раздел «overlay» настроек).
#[derive(Clone, Copy, Debug)]
pub struct ArrowLook {
    pub style: ArrowStyle,
    pub color: Color32,
    pub scale: f32,
    pub opacity: f32,
    /// центр стрелки в долях окна игры (0..1)
    pub pos: (f32, f32),
}

pub const ARROW_DEFAULT_COLOR: Color32 = color::TARGET;

impl ArrowLook {
    pub fn from_cfg(cfg: &serde_json::Value) -> ArrowLook {
        let style = ArrowStyle::from_key(cfg["style"].as_str().unwrap_or("full"));
        let color = cfg["color"].as_str().and_then(parse_hex).unwrap_or(ARROW_DEFAULT_COLOR);
        let scale = cfg["scale"].as_f64().unwrap_or(1.0).clamp(0.5, 2.5) as f32;
        let opacity = cfg["opacity"].as_f64().unwrap_or(0.92).clamp(0.2, 1.0) as f32;
        // старые настройки: «сверху/снизу + отступ в пикселях» при 1080p
        let pos = match (cfg["pos_x"].as_f64(), cfg["pos_y"].as_f64()) {
            (Some(x), Some(y)) => (x as f32, y as f32),
            _ => {
                let off = cfg["offset_y"].as_f64().unwrap_or(120.0) as f32;
                let h = style.base().1 * scale;
                let y = if cfg["anchor"].as_str() == Some("bottom") { 1080.0 - off - h / 2.0 } else { off + h / 2.0 };
                (0.5, y / 1080.0)
            }
        };
        ArrowLook { style, color, scale, opacity, pos: (pos.0.clamp(0.0, 1.0), pos.1.clamp(0.0, 1.0)) }
    }

    pub fn write(&self, cfg: &mut serde_json::Value) {
        cfg["style"] = serde_json::json!(self.style.key());
        cfg["color"] = serde_json::json!(to_hex(self.color));
        cfg["scale"] = serde_json::json!((self.scale * 100.0).round() / 100.0);
        cfg["opacity"] = serde_json::json!((self.opacity * 100.0).round() / 100.0);
        cfg["pos_x"] = serde_json::json!((self.pos.0 * 1000.0).round() / 1000.0);
        cfg["pos_y"] = serde_json::json!((self.pos.1 * 1000.0).round() / 1000.0);
    }

    /// размер окна стрелки, точки
    pub fn size(&self) -> egui::Vec2 {
        let (w, h) = self.style.base();
        vec2((w * self.scale).ceil(), (h * self.scale).ceil())
    }
}

pub fn parse_hex(s: &str) -> Option<Color32> {
    let s = s.trim().trim_start_matches('#');
    if s.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(s, 16).ok()?;
    Some(Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8))
}

pub fn to_hex(c: Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
}
/// ед. карты в секунду; быстрее — значит, привязка «прыгнула», а не игрок побежал
const MAX_SPEED: f64 = 900.0;
/// на сколько секунд вперёд догоняем движение между замерами
const LEAD_MAX: f64 = 0.30;

/// Что показывает стрелка.
#[derive(Clone, Default)]
pub struct ArrowInfo {
    /// угол к цели относительно камеры, градусы; None — нет цели
    pub angle: Option<f64>,
    pub has_heading: bool,
    pub stale: bool,
    pub distance: String,
    pub title: String,
    pub badge: String,
    pub code: String,
    pub paused: String,
}

#[derive(Default)]
struct Smooth {
    have: bool,
    x: f64,
    y: f64,
    heading: f64,
    fx: f64,
    fy: f64,
    vx: f64,
    vy: f64,
    th: f64,
    fix_at: Option<Instant>,
}

pub struct Overlays {
    arrow_angle: f64,
    last: Instant,
    mm: Smooth,
    protected: Vec<&'static str>,
    /// окна, раз созданные, не закрываются до выхода: закрытие окна Windows сопровождает активацией
    /// главного окна — оно выскакивало поверх игры при открытии карты. Ненужное окно просто пустое.
    arrow_at: Option<egui::Rect>,
    mm_at: Option<egui::Rect>,
    /// окно и показано ли оно сейчас: пустое наложение прячем целиком, иначе Windows оставляет на экране его след
    hwnds: Vec<(&'static str, isize, bool)>,
    /// размер окна стрелки, при котором стили наложения применены последний раз (winit мог их сбросить)
    arrow_applied: Option<egui::Vec2>,
}

impl Default for Overlays {
    fn default() -> Self {
        Overlays { arrow_angle: 0.0, last: Instant::now(), mm: Smooth::default(), protected: vec![], arrow_at: None, mm_at: None, hwnds: vec![], arrow_applied: None }
    }
}

/// Данные для круга над мини-картой.
pub struct MinimapScene<'a> {
    pub markers: &'a [Marker],
    /// уже взятые точки (пусто, если «Показывать взятые» выключено) — рисуются бледно
    pub collected: &'a [Marker],
    pub target: Option<&'a Marker>,
    pub show_codes: bool,
    pub map_tex: Option<egui::TextureId>,
    /// размер карты (ед. карты), на которую натянута подложка map_tex
    pub map_size: (f64, f64),
    pub map_opacity: f32,
    /// центр и радиус круга мини-карты в пикселях окна игры при 1920×1080
    pub circle: (f64, f64, f64),
    pub style: &'a super::markerstyle::MarkerStyle,
}

impl Overlays {
    /// Новая привязка по улицам: по двум последним замерам считаем скорость и чуть «догоняем» игрока вперёд
    /// (между замерами 0,1–0,3 с, без этого картинка всегда отстаёт).
    pub fn set_pose(&mut self, x: f64, y: f64, heading: Option<f64>) {
        let now = Instant::now();
        let s = &mut self.mm;
        let Some(h) = heading.or(s.have.then_some(s.th)) else { return };
        if !s.have {
            (s.x, s.y, s.heading) = (x, y, h);
        }
        let dt = s.fix_at.map_or(f64::INFINITY, |t| now.duration_since(t).as_secs_f64());
        if s.have && dt > 0.02 && dt < 0.6 {
            let (mut vx, mut vy) = ((x - s.fx) / dt, (y - s.fy) / dt);
            if vx.hypot(vy) > MAX_SPEED {
                (vx, vy) = (0.0, 0.0);
            }
            s.vx = 0.5 * s.vx + 0.5 * vx;
            s.vy = 0.5 * s.vy + 0.5 * vy;
        } else {
            (s.vx, s.vy) = (0.0, 0.0);
        }
        (s.fx, s.fy, s.fix_at, s.th, s.have) = (x, y, Some(now), h, true);
    }

    /// Курс по кольцу компаса — приходит каждый кадр, поворот без задержки.
    pub fn set_heading(&mut self, h: f64) {
        self.mm.th = h;
    }

    pub fn reset(&mut self) {
        self.mm = Smooth::default();
    }

    fn protect(&mut self, title: &'static str) {
        if self.protected.contains(&title) {
            return;
        }
        if let Some(h) = winapi::own_window_by_title(title) {
            if !winapi::make_overlay(h) {
                crate::perf::log("наложение не скрыто от захвата экрана (нужна Windows 10 2004 или новее)");
            }
            self.protected.push(title);
            self.hwnds.push((title, h, true));
        }
    }

    /// Пустое наложение прячем (без закрытия и без смены фокуса), нужное — показываем.
    fn set_shown(&mut self, title: &'static str, show: bool) {
        if let Some(e) = self.hwnds.iter_mut().find(|e| e.0 == title) {
            if e.2 != show {
                winapi::show_no_activate(e.1, show);
                e.2 = show;
            }
        }
    }

    /// Вызывать каждый кадр главного окна; сами окна живут, пока вызывается.
    pub fn show(&mut self, ctx: &egui::Context, game: Option<&GameWindow>, arrow: Option<(&ArrowInfo, &serde_json::Value)>,
                mm: Option<&MinimapScene>) {
        let dt = self.last.elapsed().as_secs_f64().min(0.1);
        self.last = Instant::now();
        let ppp = ctx.pixels_per_point();
        let scale = game.map_or(1.0, |g| (g.w as f32 / 1920.0).min(g.h as f32 / 1080.0));
        // стрелка
        let arrow = arrow.zip(game);
        if let Some(((info, cfg), game)) = arrow {
            if let Some(a) = info.angle {
                let k = 1.0 - (1.0 - cfg["smoothing"].as_f64().unwrap_or(0.25)).powf(dt * 60.0);
                self.arrow_angle = (self.arrow_angle + shortest_turn(self.arrow_angle, a) * k).rem_euclid(360.0);
            }
            let look = ArrowLook::from_cfg(cfg);
            let sz = look.size() * ppp;
            let gx = game.x as f32 + game.w as f32 * look.pos.0 - sz.x / 2.0;
            let gy = game.y as f32 + game.h as f32 * look.pos.1 - sz.y / 2.0;
            // целиком внутри окна игры
            let x = gx.clamp(game.x as f32, (game.x + game.w) as f32 - sz.x);
            let y = gy.clamp(game.y as f32, (game.y + game.h) as f32 - sz.y);
            self.arrow_at = Some(egui::Rect::from_min_size(pos2(x / ppp, y / ppp), look.size()));
        }
        if let Some(at) = self.arrow_at {
            let what = arrow.map(|((info, cfg), _)| (info.clone(), ArrowLook::from_cfg(cfg)));
            let angle = self.arrow_angle;
            ctx.show_viewport_immediate(ViewportId::from_hash_of("arrow"), overlay_builder(ARROW_TITLE, at), |ui, _| {
                egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
                    if let Some((info, look)) = &what {
                        paint_arrow(ui, info, angle, look);
                    }
                });
            });
            self.protect(ARROW_TITLE);
            if self.arrow_applied != Some(at.size()) {
                // стиль или размер стрелки поменялись: окно пересоздаёт рамку — снова убираем её
                if let Some(e) = self.hwnds.iter().find(|e| e.0 == ARROW_TITLE) {
                    if self.arrow_applied.is_some() {
                        winapi::make_overlay(e.1);
                    }
                    self.arrow_applied = Some(at.size());
                }
            }
            self.set_shown(ARROW_TITLE, arrow.is_some());
        }
        // круг над мини-картой
        let mm = mm.zip(game);
        let mut view = None;
        if let Some((scene, game)) = mm {
            let (cx, cy, r) = scene.circle;
            let radius = r as f32 * scale;
            let size = (2.0 * radius + 4.0).ceil();
            let x = game.x as f32 + cx as f32 * scale - size / 2.0;
            let y = game.y as f32 + cy as f32 * scale - size / 2.0;
            self.mm_at = Some(egui::Rect::from_min_size(pos2(x / ppp, y / ppp), vec2(size / ppp, size / ppp)));
            let k = MAP_PER_PX as f64 / scale as f64; // ед. карты на экранный пиксель
            // сглаживание и упреждение (как в Python, только по реальному времени кадра)
            let s = &mut self.mm;
            if s.have {
                let lead = s.fix_at.map_or(0.0, |t| {
                    let a = t.elapsed().as_secs_f64();
                    if a > 0.6 { 0.0 } else { a.min(LEAD_MAX) }
                });
                let (tx, ty) = (s.fx + s.vx * lead, s.fy + s.vy * lead);
                let a = 1.0 - (1.0f64 - 0.55).powf(dt * 30.0);
                s.x += (tx - s.x) * a;
                s.y += (ty - s.y) * a;
                let b = 1.0 - (1.0f64 - 0.7).powf(dt * 30.0);
                s.heading = (s.heading + shortest_turn(s.heading, s.th) * b).rem_euclid(360.0);
                view = Some((s.x, s.y, s.heading, s.fix_at.is_none_or(|t| t.elapsed().as_secs_f64() > 2.0), k * ppp as f64, radius / ppp));
            }
        }
        if let Some(at) = self.mm_at {
            let scene = mm.map(|m| m.0);
            ctx.show_viewport_immediate(ViewportId::from_hash_of("minimap"), overlay_builder(MM_TITLE, at), |ui, _| {
                egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
                    if let (Some(scene), Some((x, y, h, stale, k, r))) = (scene, view) {
                        paint_minimap(ui, scene, x, y, h, k, r, stale);
                    }
                });
            });
            self.protect(MM_TITLE);
            self.set_shown(MM_TITLE, scene.is_some() && view.is_some());
        }
    }
}

fn overlay_builder(title: &str, at: egui::Rect) -> ViewportBuilder {
    ViewportBuilder::default()
        .with_title(title)
        .with_position(at.min)
        .with_inner_size(at.size())
        .with_decorations(false)
        .with_transparent(true)
        .with_resizable(false)
        .with_taskbar(false)
        .with_active(false)
        .with_mouse_passthrough(true)
        .with_window_level(egui::WindowLevel::AlwaysOnTop)
}

/// Стрелка к цели в выбранном стиле; рисуется от левого верхнего угла `ui`, размер — `look.size()`.
pub fn paint_arrow(ui: &mut egui::Ui, info: &ArrowInfo, angle: f64, look: &ArrowLook) {
    let o = ui.max_rect().min;
    let s = look.scale;
    let p = ui.painter();
    let a = |c: Color32| c.gamma_multiply(look.opacity);
    let size = look.size();
    let live = info.has_heading && !info.stale;
    let col = if live { look.color } else { color::TEXT_MUTED };
    let no_target = !info.paused.is_empty() || info.angle.is_none();
    let note = if info.paused.is_empty() { crate::t!("Нет цели", "No target").to_string() } else { info.paused.clone() };
    let dist = format!("{}{}", if info.stale { "≈ " } else { "" }, info.distance);
    // шеврон с тёмной обводкой: центр, радиус
    let chevron = |c: Pos2, rr: f32, fill: Color32, outline: f32| {
        let (sn, cs) = (angle as f32).to_radians().sin_cos();
        let rot = |x: f32, y: f32| c + vec2(x * cs - y * sn, x * sn + y * cs);
        let pts = vec![rot(0.0, -rr), rot(rr * 0.66, rr * 0.62), rot(0.0, rr * 0.26), rot(-rr * 0.66, rr * 0.62)];
        // невыпуклый шеврон — двумя треугольниками
        p.add(Shape::convex_polygon(vec![pts[0], pts[1], pts[2]], fill, Stroke::NONE));
        p.add(Shape::convex_polygon(vec![pts[0], pts[2], pts[3]], fill, Stroke::NONE));
        p.add(Shape::closed_line(pts, Stroke::new(outline, a(Color32::from_black_alpha(190)))));
    };
    match look.style {
        ArrowStyle::Full | ArrowStyle::Compact => {
            let rect = egui::Rect::from_min_size(o, size).shrink(1.0);
            let h = size.y;
            p.rect(rect, egui::CornerRadius::same((h / 2.0).min(127.0) as u8), a(color::HEADER.gamma_multiply(0.88)),
                   Stroke::new(1.0, a(look.color.gamma_multiply(0.5))), egui::StrokeKind::Inside);
            if no_target {
                p.text(rect.center(), egui::Align2::CENTER_CENTER, note, theme::regular(13.0 * s), a(color::TEXT_MUTED));
                return;
            }
            let c = o + vec2(h / 2.0, h / 2.0);
            let rr = h / 2.0 - 8.0 * s;
            p.circle_filled(c, rr, a(col.gamma_multiply(0.16)));
            chevron(c, rr - 4.0 * s, a(col), 1.2 * s);
            let x0 = h + 2.0 * s;
            if look.style == ArrowStyle::Compact {
                p.text(o + vec2(x0, h / 2.0), egui::Align2::LEFT_CENTER, dist, theme::semibold(21.0 * s), a(color::TEXT));
                return;
            }
            let right = size.x - 16.0 * s;
            p.text(o + vec2(x0, 21.0 * s), egui::Align2::LEFT_CENTER, dist, theme::semibold(22.0 * s), a(color::TEXT));
            if !info.code.is_empty() {
                let g = p.layout_no_wrap(info.code.clone(), egui::FontId::monospace(14.0 * s), look.color);
                let cw = g.size().x + 14.0 * s;
                let chip = egui::Rect::from_min_size(o + vec2(right - cw, 11.0 * s), vec2(cw, 20.0 * s));
                p.rect_filled(chip, 7.0 * s, a(look.color.gamma_multiply(0.2)));
                p.galley(chip.center() - g.size() / 2.0, g, a(look.color));
            }
            let line = if info.badge.is_empty() { info.title.clone() } else { format!("{}  ·  {}", info.badge, info.title) };
            let fnt = theme::semibold(12.0 * s);
            let line = theme::fit_text(ui, &line, fnt.clone(), right - x0);
            p.text(o + vec2(x0, 45.0 * s), egui::Align2::LEFT_CENTER, line, fnt, a(if info.stale { color::TEXT_MUTED } else { look.color }));
        }
        ArrowStyle::Chevron => {
            let c = o + vec2(size.x / 2.0, 44.0 * s);
            // текст с тенью — читается на любом фоне
            let shadow_text = |at: Pos2, t: &str, f: egui::FontId, ink: Color32| {
                for d in [vec2(1.5, 1.5), vec2(-1.0, 1.0), vec2(1.0, -1.0)] {
                    p.text(at + d * s, egui::Align2::CENTER_CENTER, t, f.clone(), a(Color32::from_black_alpha(200)));
                }
                p.text(at, egui::Align2::CENTER_CENTER, t, f, a(ink));
            };
            if no_target {
                shadow_text(o + size / 2.0, &note, theme::semibold(13.0 * s), color::TEXT_MUTED);
                return;
            }
            chevron(c, 38.0 * s, a(col), 2.4 * s);
            shadow_text(o + vec2(size.x / 2.0, 100.0 * s), &dist, theme::semibold(20.0 * s), color::TEXT);
        }
    }
}

pub fn paint_minimap(ui: &mut egui::Ui, scene: &MinimapScene, px: f64, py: f64, heading: f64, k: f64, r: f32, stale: bool) {
    let c = ui.max_rect().center();
    let p = ui.painter();
    let (sn, cs) = (-heading).to_radians().sin_cos();
    // экран → карта и обратно (карта повёрнута на −курс, масштаб 1/k)
    let to_screen = |mx: f64, my: f64| -> Pos2 {
        let (dx, dy) = ((mx - px) / k, (my - py) / k);
        c + vec2((dx * cs - dy * sn) as f32, (dx * sn + dy * cs) as f32)
    };
    let to_map = |q: Pos2| -> (f64, f64) {
        let (dx, dy) = ((q.x - c.x) as f64, (q.y - c.y) as f64);
        // обратный поворот
        (px + (dx * cs + dy * sn) * k, py + (-dx * sn + dy * cs) * k)
    };
    // подложка: веер треугольников по кругу — заодно и обрезка по кругу
    if let (Some(tex), true) = (scene.map_tex, scene.map_opacity > 0.0) {
        let tint = Color32::WHITE.gamma_multiply(scene.map_opacity * if stale { 0.4 } else { 1.0 });
        let mut mesh = egui::Mesh::with_texture(tex);
        let n = 72;
        let uv = |q: Pos2| {
            let (mx, my) = to_map(q);
            pos2((mx / scene.map_size.0) as f32, (my / scene.map_size.1) as f32)
        };
        mesh.colored_vertex(c, tint);
        mesh.vertices[0].uv = uv(c);
        for i in 0..=n {
            let t = i as f32 / n as f32 * std::f32::consts::TAU;
            let q = c + vec2(t.cos(), t.sin()) * r;
            mesh.vertices.push(egui::epaint::Vertex { pos: q, uv: uv(q), color: tint });
            if i > 0 {
                mesh.add_triangle(0, i as u32, i as u32 + 1);
            }
        }
        p.add(Shape::mesh(mesh));
    }
    let reach = r as f64 * k * 1.05;
    let faded = super::markerstyle::dim_for("collected", false);
    for m in scene.collected {
        if (m.x - px).abs() > reach || (m.y - py).abs() > reach {
            continue;
        }
        let q = to_screen(m.x, m.y);
        if q.distance(c) > r - 3.0 {
            continue;
        }
        let col = scene.style.color(&glossary::group_of(m.type_id));
        if scene.style.icons {
            let side = (13.0 * scene.style.size).max(10.0);
            super::markerstyle::draw_icon_dim(p, q, side, m.type_id, col, None, faded);
        } else {
            p.circle(q, 3.4 * scene.style.size, super::markerstyle::dim(col, faded), Stroke::new(1.2, Color32::from_black_alpha(200)));
        }
    }
    for m in scene.markers {
        if (m.x - px).abs() > reach || (m.y - py).abs() > reach {
            continue;
        }
        let q = to_screen(m.x, m.y);
        if q.distance(c) > r - 3.0 {
            continue;
        }
        let col = scene.style.color(&glossary::group_of(m.type_id));
        let off = if scene.style.icons {
            let side = (15.0 * scene.style.size).max(12.0);
            super::markerstyle::draw_icon(p, q, side, m.type_id, col, None);
            side / 2.0 + 2.0
        } else {
            let rr = 4.2 * scene.style.size;
            p.circle(q, rr, col, Stroke::new(1.5, Color32::from_black_alpha(220)));
            rr + 2.0
        };
        if scene.show_codes {
            if let Some(code) = &m.code {
                p.text(q + vec2(off, -off + 1.0), egui::Align2::LEFT_BOTTOM, code, theme::semibold(10.0), color::TARGET);
            }
        }
    }
    if let Some(t) = scene.target {
        let q = to_screen(t.x, t.y);
        let d = q.distance(c);
        if d <= r - 8.0 {
            p.add(Shape::dashed_line(&[c, q], Stroke::new(2.2, color::TARGET), 6.0, 4.0));
            p.circle_stroke(q, 9.0, Stroke::new(2.6, color::TARGET));
        } else {
            let u = (q - c) / d;
            let edge = c + u * (r - 10.0);
            p.add(Shape::dashed_line(&[c, edge], Stroke::new(2.2, color::TARGET), 6.0, 4.0));
            let ang = u.x.atan2(-u.y);
            let (s2, c2) = ang.sin_cos();
            let rot = |x: f32, y: f32| edge + vec2(x * c2 - y * s2, x * s2 + y * c2);
            p.add(Shape::convex_polygon(vec![rot(0.0, -9.0), rot(7.0, 5.0), rot(-7.0, 5.0)], color::TARGET,
                                        Stroke::new(1.5, Color32::from_black_alpha(220))));
        }
    }
    p.circle_stroke(c, r - 1.0, Stroke::new(2.0, Color32::from_rgba_unmultiplied(212, 178, 106, if stale { 60 } else { 140 })));
}
