//! Карта: подложка из тайлов, точки, маршрут, цель и игрок. Перетаскивание — сдвиг, колесо — масштаб
//! вокруг курсора, щелчок по точке — выбрать её целью.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};

use egui::{Color32, Pos2, Rect, Sense, Shape, Stroke, Vec2, pos2, vec2};

use super::theme::{self, color};
use crate::maplayout::MapLayout;
use crate::glossary;
use crate::markers::Marker;
use crate::navigation::PlayerPose;

/// Подложка грузится в половинном разрешении (3072×2048): чётко при обычном приближении и быстро.
const TEX_DIV: usize = 2;
/// Самая длинная сторона текстуры подложки (видеокарты держат не меньше 8192).
const MAX_TEX_SIDE: usize = 8192;
/// сколько ближайших остановок маршрута рисуем ярко и с номерами
pub const NEAR_STOPS: usize = 6;

pub struct MapView {
    pub center: Pos2, // ед. карты
    pub zoom: f32,    // пикселей экрана на ед. карты
    fitted: bool,
    tex: Option<egui::TextureHandle>,
    loading: Option<Receiver<Option<(egui::ColorImage, MapLayout)>>>,
    /// сетка тайлов подложки: размер карты берётся из неё (карта растёт с обновлениями игры)
    layout: MapLayout,
    hover: Option<i64>,
    /// область с точками (ед. карты): её и вписываем при запуске, а не всю подложку с морем
    pub bounds: Option<Rect>,
    /// области поверх карты (плавающие кнопки): там точки не подсвечиваются и не выбираются
    pub reserved: Vec<Rect>,
}

pub struct Scene<'a> {
    pub markers: &'a [Marker],
    pub state: &'a HashMap<i64, String>,
    pub route: &'a [Marker],
    pub target: Option<&'a Marker>,
    pub pose: Option<&'a PlayerPose>,
    pub show_codes: bool,
    pub style: &'a super::markerstyle::MarkerStyle,
}

#[derive(Default)]
pub struct MapOutput {
    pub clicked: Option<i64>,
}

/// Во сколько раз уменьшать подложку: не меньше TEX_DIV и так, чтобы сторона текстуры влезала в видеокарту.
fn tex_div(l: &MapLayout) -> usize {
    let mut d = TEX_DIV;
    while l.width().max(l.height()) / d > MAX_TEX_SIDE {
        d *= 2;
    }
    d
}

fn load_tiles(dir: PathBuf) -> Option<(egui::ColorImage, MapLayout)> {
    let div = tex_div(&MapLayout::scan(&dir)?);
    let (layout, w, h, px) = crate::maplayout::assemble_rgb(&dir, div, [0x12, 0x14, 0x18])?;
    let px = px.into_iter().map(|[r, g, b]| Color32::from_rgb(r, g, b)).collect();
    Some((egui::ColorImage::new([w, h], px), layout))
}

impl MapView {
    pub fn new(tiles: PathBuf) -> MapView {
        let layout = MapLayout::scan(&tiles).unwrap_or_else(crate::maplayout::current);
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(load_tiles(tiles));
        });
        MapView { center: pos2(layout.width() as f32 / 2.0, layout.height() as f32 / 2.0), zoom: 0.2, fitted: false, tex: None, loading: Some(rx),
                  layout, hover: None, bounds: None, reserved: Vec::new() }
    }

    /// Принять загруженную подложку (вызывать каждый кадр, даже если карта не на экране).
    pub fn poll(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.loading {
            if let Ok(img) = rx.try_recv() {
                if let Some((_, l)) = &img {
                    self.layout = *l;
                }
                self.tex = img.map(|(i, _)| ctx.load_texture("map", i, egui::TextureOptions {
                    mipmap_mode: Some(egui::TextureFilter::Linear),
                    ..egui::TextureOptions::LINEAR
                }));
                self.loading = None;
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
            }
        }
    }

    /// Размер карты в ед. карты.
    pub fn size(&self) -> Vec2 {
        vec2(self.layout.width() as f32, self.layout.height() as f32)
    }

    pub fn texture_id(&self) -> Option<egui::TextureId> {
        self.tex.as_ref().map(|t| t.id())
    }

    /// Подложка ещё грузится
    pub fn loading(&self) -> bool {
        self.loading.is_some()
    }

    /// Карта целиком в область (по меньшей стороне, с полями).
    pub fn fit(&mut self, rect: Rect) {
        let b = self.bounds.unwrap_or(Rect::from_min_size(Pos2::ZERO, self.size())).expand2(vec2(120.0, 120.0));
        self.center = b.center();
        self.zoom = (rect.width() / b.width()).min(rect.height() / b.height());
    }

    /// Масштаб кнопками «+ / −» (вокруг центра).
    pub fn zoom_by(&mut self, k: f32) {
        self.zoom = (self.zoom * k).clamp(0.02, 6.0);
    }

    pub fn focus(&mut self, x: f64, y: f64, min_zoom: f32) {
        self.center = pos2(x as f32, y as f32);
        self.zoom = self.zoom.max(min_zoom);
    }

    fn to_screen(&self, rect: Rect, x: f32, y: f32) -> Pos2 {
        rect.center() + (vec2(x, y) - self.center.to_vec2()) * self.zoom
    }

    fn to_map(&self, rect: Rect, p: Pos2) -> Pos2 {
        self.center + (p - rect.center()) / self.zoom
    }

    pub fn show(&mut self, ui: &mut egui::Ui, scene: &Scene) -> MapOutput {
        let mut out = MapOutput::default();
        self.poll(ui.ctx());
        let (rect, resp) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        if !self.fitted && rect.width() > 10.0 {
            self.fit(rect);
            self.fitted = true;
        }
        // управление
        if resp.dragged() {
            self.center -= resp.drag_delta() / self.zoom;
        }
        if resp.hovered() {
            let (scroll, pointer) = ui.input(|i| (i.smooth_scroll_delta.y, i.pointer.hover_pos()));
            if scroll != 0.0 {
                if let Some(p) = pointer {
                    let before = self.to_map(rect, p);
                    let min_zoom = (rect.width() / self.size().x).min(rect.height() / self.size().y) * 0.5;
                    self.zoom = (self.zoom * (scroll * 0.0025).exp()).clamp(min_zoom, 6.0);
                    let after = self.to_map(rect, p);
                    self.center += before - after;
                }
            }
        }
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, egui::CornerRadius::same(theme::radius::MD), if self.tex.is_some() { color::MAP_EMPTY } else { color::BG });
        if let Some(tex) = &self.tex {
            let a = self.to_screen(rect, 0.0, 0.0);
            let b = self.to_screen(rect, self.size().x, self.size().y);
            painter.image(tex.id(), Rect::from_min_max(a, b), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        } else {
            painter.text(rect.center(), egui::Align2::CENTER_CENTER, if self.loading.is_some() { crate::t!("Загружаю карту…", "Loading the map…") } else { crate::t!("Нет тайлов карты", "No map tiles") },
                         theme::regular(theme::font::BODY), color::TEXT_MUTED);
        }

        let s = self.zoom;
        let r = (4.0 * s.powf(0.25) * 1.9).clamp(3.2, 7.0);
        let view = rect.expand(20.0);
        // маршрут: бледная линия через весь план и яркая — через ближайшие остановки
        let mut pts: Vec<Pos2> = scene.route.iter().map(|m| self.to_screen(rect, m.x as f32, m.y as f32)).collect();
        if let Some(p) = scene.pose {
            pts.insert(0, self.to_screen(rect, p.x as f32, p.y as f32));
        }
        if pts.len() > 2 {
            painter.add(Shape::line(pts.clone(), Stroke::new(1.4, color::TARGET.gamma_multiply(0.25))));
        }
        let near: Vec<Pos2> = pts.iter().take(NEAR_STOPS + 1).copied().collect();
        if near.len() >= 2 {
            painter.add(Shape::line(near.clone(), Stroke::new(2.6, color::TARGET)));
        }

        // точки
        let mut hover: Option<(f32, i64)> = None;
        let pointer = resp.hover_pos().filter(|p| !self.reserved.iter().any(|r| r.contains(*p)));
        for m in scene.markers {
            let q = self.to_screen(rect, m.x as f32, m.y as f32);
            if !view.contains(q) {
                continue;
            }
            let st = scene.state.get(&m.id).map(String::as_str).unwrap_or("remaining");
            let group = glossary::group_of(m.type_id);
            let base = scene.style.color(&group);
            let hot = self.hover == Some(m.id);
            // взятые и спорные гаснут к серому, но остаются непрозрачными (gamma_multiply съедал и альфу)
            let dim = super::markerstyle::dim_for(st, m.status == "disputed");
            let fade = |c: Color32| super::markerstyle::dim(c, dim);
            let shrink = if st == "collected" { 0.85 } else { 1.0 };
            let rr;
            if scene.style.icons {
                // значок: отложенные и «на проверке» — цветная обводка
                let d = super::markerstyle::icon_px(scene.style.size, s * 4.0) * shrink * if hot { 1.25 } else { 1.0 };
                let ring = match st {
                    "postponed" => Some(color::WARN),
                    "review" => Some(color::REVIEW),
                    _ => None,
                };
                super::markerstyle::draw_icon_dim(&painter, q, d, m.type_id, base, ring, dim);
                rr = d / 2.0;
            } else {
                let c = match st {
                    "postponed" => color::WARN,
                    "review" => color::REVIEW,
                    _ => base,
                };
                rr = r * scene.style.size * shrink * if hot { 1.35 } else { 1.0 };
                let edge = Stroke::new(1.2, Color32::from_rgb(0x07, 0x08, 0x0a));
                if m.layer == "sewer" {
                    let rc = Rect::from_center_size(q, Vec2::splat(rr * 2.0));
                    painter.rect_filled(rc, 2.0, fade(c));
                    painter.rect_stroke(rc, 2.0, edge, egui::StrokeKind::Outside);
                } else {
                    painter.circle(q, rr, fade(c), edge);
                }
            }
            if scene.show_codes && st != "collected" && s > 0.35 {
                if let Some(code) = &m.code {
                    painter.text(q + vec2(rr + 2.0, -rr), egui::Align2::LEFT_BOTTOM, code, theme::semibold(11.0), color::TARGET);
                }
            }
            if let Some(p) = pointer {
                let d = p.distance(q);
                if d <= rr + 4.0 && hover.is_none_or(|h| d < h.0) {
                    hover = Some((d, m.id));
                }
            }
        }
        // номера ближайших остановок
        let first = usize::from(scene.pose.is_some());
        for (k, q) in near.iter().enumerate().skip(first) {
            let c = *q + vec2(11.0, 11.0);
            painter.circle(c, 7.5, color::TARGET, Stroke::new(1.2, Color32::from_black_alpha(200)));
            painter.text(c, egui::Align2::CENTER_CENTER, (k + 1 - first).to_string(), theme::semibold(11.0), Color32::from_rgb(0x14, 0x17, 0x1d));
        }
        // цель и линия к ней
        if let Some(t) = scene.target {
            let q = self.to_screen(rect, t.x as f32, t.y as f32);
            if let Some(p) = scene.pose {
                let a = self.to_screen(rect, p.x as f32, p.y as f32);
                painter.add(Shape::dashed_line(&[a, q], Stroke::new(2.4, color::TARGET), 8.0, 6.0));
            }
            painter.circle_stroke(q, r * 2.6, Stroke::new(2.5, color::TARGET));
        }
        // игрок
        if let Some(p) = scene.pose {
            let q = self.to_screen(rect, p.x as f32, p.y as f32);
            if let Some(h) = p.heading {
                let (sn, cs) = (h as f32).to_radians().sin_cos();
                let rot = |dx: f32, dy: f32| q + vec2(dx * cs - dy * sn, dx * sn + dy * cs);
                painter.add(Shape::convex_polygon(vec![rot(0.0, -20.0), rot(7.0, -8.0), rot(-7.0, -8.0)], color::PLAYER,
                                                  Stroke::new(1.5, Color32::from_black_alpha(200))));
            }
            painter.circle(q, 7.0, color::PLAYER, Stroke::new(1.5, Color32::from_black_alpha(200)));
        }

        self.hover = hover.map(|h| h.1);
        if let Some(id) = self.hover {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            if let Some(m) = scene.markers.iter().find(|m| m.id == id) {
                let st = scene.state.get(&m.id).map(String::as_str).unwrap_or("remaining");
                let resp = resp.clone();
                resp.on_hover_ui_at_pointer(|ui| marker_tooltip(ui, m, st));
            }
            if ui.input(|i| i.pointer.primary_clicked()) {
                out.clicked = Some(id);
            }
        }
        out
    }
}

pub fn marker_tooltip(ui: &mut egui::Ui, m: &Marker, state: &str) {
    let group = glossary::group_of(m.type_id);
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(theme::group_glyph(&group)).color(theme::group_color(&group)));
        ui.label(egui::RichText::new(format!("#{}  {}", m.id, glossary::type_name(&m.type_en, &m.type_ru))).font(theme::semibold(theme::font::BODY)));
    });
    ui.label(theme::muted(format!("{} · {} · {}", glossary::district_name(&m.district), m.layer_name(), crate::profile::status_name(state))));
    if let Some(c) = &m.code {
        ui.label(egui::RichText::new(crate::tf!("Код: {c}", "Code: {c}")).color(color::TARGET));
    }
    if !m.hint.is_empty() {
        ui.add(egui::Label::new(theme::muted(&m.hint)).wrap());
    }
}
