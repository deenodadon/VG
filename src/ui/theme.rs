//! Look and feel: teal holographic table, hex panels, chevron buttons and arrows,
//! glowing circle emblems, bold squared display font.

use crate::ui::render3d::{Camera3D, Vec3};
use egui::epaint::{Mesh, Vertex};
use egui::{Align2, Color32, FontFamily, FontId, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, Vec2};
use std::f32::consts::PI;

pub const TEAL_DEEP: Color32 = Color32::from_rgb(4, 22, 30);
pub const TEAL_MID: Color32 = Color32::from_rgb(10, 58, 70);
pub const CYAN: Color32 = Color32::from_rgb(70, 225, 255);
pub const CYAN_SOFT: Color32 = Color32::from_rgb(120, 220, 240);
pub const ICE: Color32 = Color32::from_rgb(225, 248, 255);
pub const RED_TEAM: Color32 = Color32::from_rgb(215, 40, 45);
pub const BLUE_TEAM: Color32 = Color32::from_rgb(30, 110, 230);
pub const GOLD: Color32 = Color32::from_rgb(255, 214, 60);
pub const RG_GREEN: Color32 = Color32::from_rgb(70, 235, 110);
pub const VC_BLUE: Color32 = Color32::from_rgb(70, 190, 255);

const FONT_BOLD: &[u8] = include_bytes!("../../assets/fonts/Rajdhani-Bold.ttf");
const FONT_SEMI: &[u8] = include_bytes!("../../assets/fonts/Rajdhani-SemiBold.ttf");

/// Bold squared display font for numbers, titles and HUD labels.
pub fn display(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("display".into()))
}

/// Install the fonts and the dark teal style used everywhere.
pub fn install(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert("raj_bold".into(), egui::FontData::from_static(FONT_BOLD).into());
    fonts.font_data.insert("raj_semi".into(), egui::FontData::from_static(FONT_SEMI).into());
    let mut defaults = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    // it has the signs the others lack: FL∀MMe-Glam, "UP↑↑", Astesice△Live
    defaults.push("Hack".into());
    let mut prop = vec!["raj_semi".to_string()];
    prop.extend(defaults.iter().cloned());
    fonts.families.insert(FontFamily::Proportional, prop);
    let mut disp = vec!["raj_bold".to_string()];
    disp.extend(defaults);
    fonts.families.insert(FontFamily::Name("display".into()), disp);
    ctx.set_fonts(fonts);

    let mut style = (*ctx.style()).clone();
    use egui::TextStyle::*;
    style.text_styles.insert(Small, FontId::proportional(12.5));
    style.text_styles.insert(Body, FontId::proportional(15.5));
    style.text_styles.insert(Button, FontId::proportional(15.5));
    style.text_styles.insert(Heading, display(24.0));
    style.text_styles.insert(Monospace, FontId::monospace(13.0));
    style.spacing.button_padding = Vec2::new(8.0, 3.0);

    let mut v = egui::Visuals::dark();
    v.panel_fill = Color32::from_rgb(6, 24, 32);
    v.window_fill = Color32::from_rgb(8, 30, 40);
    v.window_stroke = Stroke::new(1.5_f32, Color32::from_rgb(60, 190, 220));
    v.extreme_bg_color = Color32::from_rgb(3, 15, 21);
    v.faint_bg_color = Color32::from_rgb(10, 36, 46);
    v.hyperlink_color = CYAN;
    v.selection.bg_fill = Color32::from_rgb(20, 120, 150);
    v.selection.stroke = Stroke::new(1.0_f32, ICE);
    v.widgets.noninteractive.bg_fill = Color32::from_rgb(8, 30, 40);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(30, 90, 105));
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(200, 230, 238));
    v.widgets.inactive.bg_fill = Color32::from_rgb(14, 52, 64);
    v.widgets.inactive.weak_bg_fill = Color32::from_rgb(14, 52, 64);
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(40, 130, 150));
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(215, 240, 246));
    v.widgets.hovered.bg_fill = Color32::from_rgb(22, 84, 100);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(22, 84, 100);
    v.widgets.hovered.bg_stroke = Stroke::new(1.5_f32, CYAN);
    v.widgets.hovered.fg_stroke = Stroke::new(1.5_f32, Color32::WHITE);
    v.widgets.active.bg_fill = Color32::from_rgb(30, 120, 140);
    v.widgets.active.weak_bg_fill = Color32::from_rgb(30, 120, 140);
    v.widgets.active.bg_stroke = Stroke::new(1.5_f32, ICE);
    v.widgets.open.weak_bg_fill = Color32::from_rgb(18, 70, 84);
    style.visuals = v;
    // Always use this dark table theme, even when the OS is in light mode
    // (eframe follows the system theme, which made text unreadable on Windows).
    ctx.set_theme(egui::ThemePreference::Dark);
    ctx.set_style_of(egui::Theme::Dark, style.clone());
    ctx.set_style_of(egui::Theme::Light, style);
}

fn a(c: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alpha)
}

/// Six corners of a hexagon. `pointy` puts a corner at the top.
pub fn series_color(s: crate::cards::Series) -> Color32 {
    match s {
        crate::cards::Series::Og => Color32::from_rgb(168, 112, 28),
        crate::cards::Series::V => Color32::from_rgb(38, 104, 196),
        crate::cards::Series::D => Color32::from_rgb(186, 38, 54),
    }
}

pub const SERIES_PILL: Vec2 = Vec2::new(24.0, 15.0);

/// The series of a card in a small box, like the mark printed on the card.
pub fn series_pill(painter: &Painter, rect: Rect, s: crate::cards::Series) {
    painter.rect_filled(rect, 4.0, series_color(s));
    painter.text(rect.center(), Align2::CENTER_CENTER, s.tag(), display(13.0), Color32::WHITE);
}

pub fn hex_points(center: Pos2, r: f32, pointy: bool) -> Vec<Pos2> {
    let off = if pointy { -PI / 2.0 } else { 0.0 };
    (0..6).map(|i| {
        let ang = off + i as f32 * PI / 3.0;
        Pos2::new(center.x + r * ang.cos(), center.y + r * ang.sin())
    }).collect()
}

/// Teal holographic backdrop: vertical gradient, faint hex grid and circuit traces.
pub fn paint_backdrop(painter: &Painter, rect: Rect, t: f32) {
    let mut mesh = Mesh::default();
    let top = Color32::from_rgb(3, 14, 22);
    let mid = Color32::from_rgb(8, 52, 62);
    let bot = Color32::from_rgb(4, 26, 34);
    let ys = [rect.top(), rect.center().y, rect.bottom()];
    let cs = [top, mid, bot];
    for i in 0..3 {
        mesh.vertices.push(Vertex { pos: Pos2::new(rect.left(), ys[i]), uv: Pos2::ZERO, color: cs[i] });
        mesh.vertices.push(Vertex { pos: Pos2::new(rect.right(), ys[i]), uv: Pos2::ZERO, color: cs[i] });
    }
    mesh.indices.extend_from_slice(&[0, 1, 3, 0, 3, 2, 2, 3, 5, 2, 5, 4]);
    painter.add(Shape::mesh(mesh));

    // hex grid
    let r = 40.0f32;
    let w = 3f32.sqrt() * r;
    let h = 1.5 * r;
    let rows = (rect.height() / h) as i32 + 2;
    let cols = (rect.width() / w) as i32 + 2;
    for row in -1..rows {
        for col in -1..cols {
            let x = rect.left() + col as f32 * w + if row % 2 != 0 { w * 0.5 } else { 0.0 };
            let y = rect.top() + row as f32 * h;
            let c = Pos2::new(x, y);
            // a slow glint sweeping across the grid
            let d = ((x - rect.left()) / rect.width().max(1.0) - (t * 0.06).fract()).abs();
            let glint = (1.0 - (d * 8.0).min(1.0)) * 40.0;
            let alpha = (18.0 + glint) as u8;
            let mut pts = hex_points(c, r - 2.0, true);
            pts.push(pts[0]);
            painter.add(Shape::line(pts, Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(70, 200, 220, alpha))));
        }
    }
    // circuit traces
    let trace = Color32::from_rgba_unmultiplied(80, 220, 240, 26);
    for i in 0..6 {
        let y = rect.top() + rect.height() * (0.12 + i as f32 * 0.16);
        let x0 = rect.left() + ((i * 137) % 300) as f32;
        let pts = vec![
            Pos2::new(x0, y),
            Pos2::new(x0 + 120.0, y),
            Pos2::new(x0 + 150.0, y + 30.0),
            Pos2::new(x0 + 340.0, y + 30.0),
        ];
        painter.add(Shape::line(pts, Stroke::new(1.5_f32, trace)));
        painter.circle_filled(Pos2::new(x0 + 340.0, y + 30.0), 3.0, trace);
    }
}

/// Text with a dark outline so it reads on any background.
pub fn outlined_text(painter: &Painter, pos: Pos2, align: Align2, text: &str, font: FontId, color: Color32, outline: Color32) {
    for (dx, dy) in [(-1.5, 0.0), (1.5, 0.0), (0.0, -1.5), (0.0, 1.5), (1.2, 1.2), (-1.2, 1.2), (1.2, -1.2), (-1.2, -1.2)] {
        painter.text(pos + Vec2::new(dx, dy), align, text, font.clone(), outline);
    }
    painter.text(pos, align, text, font, color);
}

/// Five-pointed star (critical icon).
pub fn star(painter: &Painter, center: Pos2, r: f32, fill: Color32, outline: Color32) {
    let mut mesh = Mesh::default();
    mesh.vertices.push(Vertex { pos: center, uv: Pos2::ZERO, color: fill });
    let mut ring = Vec::new();
    for i in 0..10 {
        let ang = -PI / 2.0 + i as f32 * PI / 5.0;
        let rr = if i % 2 == 0 { r } else { r * 0.45 };
        let p = Pos2::new(center.x + rr * ang.cos(), center.y + rr * ang.sin());
        ring.push(p);
        mesh.vertices.push(Vertex { pos: p, uv: Pos2::ZERO, color: fill });
    }
    for i in 0..10u32 {
        mesh.indices.extend_from_slice(&[0, 1 + i, 1 + (i + 1) % 10]);
    }
    painter.add(Shape::mesh(mesh));
    ring.push(ring[0]);
    painter.add(Shape::line(ring, Stroke::new(1.0_f32, outline)));
}

/// Unit stat label in the style of the online game: grade dot, critical star, power.
pub fn unit_label(painter: &Painter, center: Pos2, grade: i32, crit: i32, power: &str, power_col: Color32, scale: f32) {
    let s = scale.clamp(0.5, 1.4);
    let font = display(22.0 * s);
    let galley = painter.layout_no_wrap(power.to_string(), font.clone(), power_col);
    let pw = galley.size().x;
    let total = 18.0 * s + 34.0 * s + pw;
    let left = center.x - total * 0.5;
    // grade dot
    let g = Pos2::new(left + 8.0 * s, center.y);
    painter.circle_filled(g, 8.0 * s, Color32::from_rgb(250, 250, 250));
    painter.circle_stroke(g, 8.0 * s, Stroke::new(1.5_f32, Color32::from_rgb(120, 40, 40)));
    painter.text(g, Align2::CENTER_CENTER, grade.to_string(), display(13.0 * s), Color32::from_rgb(140, 20, 20));
    // critical star
    let st = Pos2::new(left + 28.0 * s, center.y);
    star(painter, st, 9.0 * s, GOLD, Color32::from_rgb(90, 60, 0));
    outlined_text(painter, Pos2::new(st.x + 10.0 * s, center.y + 1.0), Align2::LEFT_CENTER, &crit.to_string(), display(14.0 * s), Color32::WHITE, Color32::BLACK);
    outlined_text(painter, Pos2::new(left + 52.0 * s, center.y), Align2::LEFT_CENTER, power, font, power_col, Color32::from_rgb(40, 20, 0));
}

/// Angled (hexagonal ended) shape used for buttons and bars.
pub fn chevron_rect_points(r: Rect, cut: f32) -> Vec<Pos2> {
    vec![
        Pos2::new(r.left() + cut, r.top()),
        Pos2::new(r.right() - cut, r.top()),
        Pos2::new(r.right(), r.center().y),
        Pos2::new(r.right() - cut, r.bottom()),
        Pos2::new(r.left() + cut, r.bottom()),
        Pos2::new(r.left(), r.center().y),
    ]
}

/// Paint an angled panel.
pub fn chevron_panel(painter: &Painter, r: Rect, fill: Color32, stroke: Stroke) {
    let cut = (r.height() * 0.5).min(18.0);
    painter.add(Shape::convex_polygon(chevron_rect_points(r, cut), fill, stroke));
}

/// Angled button like the online game's "End Phase" / "OK".
pub fn chevron_button(ui: &mut Ui, text: &str, size: Vec2, accent: Color32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let painter = ui.painter();
    let hov = resp.hovered();
    let fill = if resp.is_pointer_button_down_on() {
        a(accent, 150)
    } else if hov {
        Color32::from_rgba_unmultiplied((accent.r() as f32 * 0.45) as u8, (accent.g() as f32 * 0.45) as u8, (accent.b() as f32 * 0.45) as u8, 240)
    } else {
        Color32::from_rgba_unmultiplied((accent.r() as f32 * 0.22) as u8, (accent.g() as f32 * 0.22) as u8, (accent.b() as f32 * 0.22 + 10.0).min(255.0) as u8, 235)
    };
    let cut = (rect.height() * 0.5).min(16.0);
    if hov {
        painter.add(Shape::convex_polygon(chevron_rect_points(rect.expand(3.0), cut + 2.0), Color32::TRANSPARENT, Stroke::new(3.0_f32, a(accent, 90))));
    }
    painter.add(Shape::convex_polygon(chevron_rect_points(rect, cut), fill, Stroke::new(2.0_f32, accent)));
    let inner = rect.shrink2(Vec2::new(cut * 0.6, 4.0));
    painter.add(Shape::convex_polygon(chevron_rect_points(inner, (inner.height() * 0.5).min(12.0)), Color32::TRANSPARENT, Stroke::new(1.0_f32, a(Color32::WHITE, 60))));
    let fsize = if text.len() > 22 { 16.0f32.min(size.y * 0.5) } else { (size.y * 0.5).clamp(13.0, 22.0) };
    let font = display(fsize);
    // text that does not fit ends in "..." and shows in full on hover
    let mut job = egui::text::LayoutJob::simple(text.to_string(), font.clone(), Color32::WHITE, rect.width() - cut * 2.0);
    let row = ui.fonts(|f| f.row_height(&font)).max(1.0);
    job.wrap.max_rows = ((size.y - 4.0) / row).floor().max(1.0) as usize;
    job.wrap.overflow_character = Some('…');
    let galley = ui.fonts(|f| f.layout_job(job));
    let cut_off = galley.elided;
    let pos = rect.center() - galley.size() * 0.5;
    ui.painter().galley(pos, galley, Color32::WHITE);
    if cut_off { resp.on_hover_text(text) } else { resp }
}

/// Bracketed glowing bar used for prompts ("Select card(s) to return to deck.").
pub fn prompt_bar(painter: &Painter, center: Pos2, width: f32, text: &str, accent: Color32, t: f32) {
    let font = display(20.0);
    let galley = painter.layout(text.to_string(), font, Color32::WHITE, width - 80.0);
    let h = galley.size().y + 16.0;
    let r = Rect::from_center_size(center, Vec2::new(width, h));
    let pulse = (t * 3.0).sin() * 0.5 + 0.5;
    painter.add(Shape::convex_polygon(chevron_rect_points(r.expand(4.0), 14.0), Color32::TRANSPARENT, Stroke::new(4.0_f32, a(accent, (40.0 + 40.0 * pulse) as u8))));
    painter.add(Shape::convex_polygon(chevron_rect_points(r, 12.0), Color32::from_rgba_unmultiplied(4, 20, 30, 230), Stroke::new(2.0_f32, accent)));
    // bracket ends
    for side in [-1.0f32, 1.0] {
        let x = if side < 0.0 { r.left() + 6.0 } else { r.right() - 6.0 };
        for k in 0..2 {
            let dx = side * k as f32 * 7.0;
            painter.line_segment([Pos2::new(x - dx, r.top() + 4.0), Pos2::new(x - dx, r.bottom() - 4.0)], Stroke::new(3.0_f32, a(ICE, 200)));
        }
    }
    painter.galley(r.center() - galley.size() * 0.5, galley, Color32::WHITE);
}

/// Big hexagonal "Power" / "Shield" badge shown during a battle.
pub fn battle_badge(painter: &Painter, center: Pos2, r: f32, title: &str, value: &str, sub: &str, base: Color32, t: f32) {
    let pulse = (t * 4.0).sin() * 0.5 + 0.5;
    let glow = hex_points(center, r + 8.0 + pulse * 3.0, false);
    painter.add(Shape::convex_polygon(glow, a(base, 60), Stroke::NONE));
    let outer = hex_points(center, r, false);
    painter.add(Shape::convex_polygon(outer, Color32::from_rgba_unmultiplied((base.r() as f32 * 0.75) as u8, (base.g() as f32 * 0.75) as u8, (base.b() as f32 * 0.75) as u8, 245), Stroke::new(3.0_f32, Color32::WHITE)));
    let inner = hex_points(center, r - 7.0, false);
    let mut inner_closed = inner.clone();
    inner_closed.push(inner[0]);
    painter.add(Shape::line(inner_closed, Stroke::new(1.5_f32, a(Color32::WHITE, 150))));
    outlined_text(painter, Pos2::new(center.x, center.y - r * 0.42), Align2::CENTER_CENTER, title, display(r * 0.3), Color32::WHITE, a(base, 255));
    outlined_text(painter, Pos2::new(center.x, center.y + r * 0.04), Align2::CENTER_CENTER, value, display(r * 0.52), Color32::WHITE, Color32::from_rgb(20, 10, 10));
    outlined_text(painter, Pos2::new(center.x, center.y + r * 0.5), Align2::CENTER_CENTER, sub, display(r * 0.22), Color32::WHITE, a(base, 255));
}

/// Screen size of one world unit at a point (used to scale labels drawn on the table).
pub fn world_scale(cam: &Camera3D, p: Vec3) -> f32 {
    match (cam.project(Vec3::new(p.x - 0.5, p.y, p.z)), cam.project(Vec3::new(p.x + 0.5, p.y, p.z))) {
        (Some((l, _)), Some((r, _))) => (r - l).length(),
        _ => 40.0,
    }
}

fn ring_pts(cam: &Camera3D, c: Vec3, r: f32, segs: usize, rot: f32) -> Vec<Pos2> {
    (0..segs).filter_map(|i| {
        let ang = rot + i as f32 / segs as f32 * 2.0 * PI;
        cam.project(Vec3::new(c.x + ang.cos() * r, c.y, c.z + ang.sin() * r)).map(|p| p.0)
    }).collect()
}

fn closed(mut v: Vec<Pos2>) -> Vec<Pos2> {
    if let Some(f) = v.first().copied() {
        v.push(f);
    }
    v
}

/// Glowing circle emblem on the table (V, R, G) like the online game's circles.
pub fn circle_emblem(painter: &Painter, cam: &Camera3D, c: Vec3, r: f32, letter: &str, color: Color32, t: f32, strong: bool) {
    let boost = if strong { 1.0_f32 } else { 0.0_f32 };
    // soft disc
    let disc = ring_pts(cam, c, r, 40, 0.0);
    if disc.len() > 2 {
        painter.add(Shape::convex_polygon(disc, a(color, (34.0_f32 + 40.0_f32 * boost) as u8), Stroke::NONE));
    }
    // outer band and rings
    painter.add(Shape::line(closed(ring_pts(cam, c, r, 48, 0.0)), Stroke::new(2.5_f32 + boost * 1.5_f32, a(color, 230))));
    painter.add(Shape::line(closed(ring_pts(cam, c, r * 0.86, 48, 0.0)), Stroke::new(1.2_f32, a(color, 170))));
    painter.add(Shape::line(closed(ring_pts(cam, c, r * 0.52, 36, 0.0)), Stroke::new(2.0_f32, a(color, 220))));
    // ticks between the outer rings, slowly turning
    for i in 0..24 {
        let ang = t * 0.35 + i as f32 / 24.0 * 2.0 * PI;
        let p0 = Vec3::new(c.x + ang.cos() * r * 0.88, c.y, c.z + ang.sin() * r * 0.88);
        let p1 = Vec3::new(c.x + ang.cos() * r * 0.98, c.y, c.z + ang.sin() * r * 0.98);
        if let (Some((s0, _)), Some((s1, _))) = (cam.project(p0), cam.project(p1)) {
            painter.line_segment([s0, s1], Stroke::new(if i % 3 == 0 { 2.5_f32 } else { 1.0_f32 }, a(color, 200)));
        }
    }
    // dashed middle ring turning the other way
    let mid = ring_pts(cam, c, r * 0.7, 32, -t * 0.5);
    for i in (0..mid.len().saturating_sub(1)).step_by(2) {
        painter.line_segment([mid[i], mid[i + 1]], Stroke::new(1.5_f32, a(color, 160)));
    }
    // inner filled medallion + letter
    let med = ring_pts(cam, c, r * 0.5, 32, 0.0);
    if med.len() > 2 {
        painter.add(Shape::convex_polygon(med, Color32::from_rgba_unmultiplied(4, 24, 20, 200), Stroke::NONE));
    }
    if let Some((sp, _)) = cam.project(c) {
        let sc = world_scale(cam, c);
        outlined_text(painter, sp, Align2::CENTER_CENTER, letter, display((sc * r * 0.62).clamp(10.0, 48.0)), a(Color32::WHITE, 235), a(color, 255));
    }
}

/// Flat zone plate (Damage Zone, Drop Zone ...) on the table.
pub fn zone_plate(painter: &Painter, cam: &Camera3D, c: Vec3, w: f32, d: f32, label: &str, color: Color32) {
    let corners = [
        Vec3::new(c.x - w * 0.5, c.y, c.z - d * 0.5),
        Vec3::new(c.x + w * 0.5, c.y, c.z - d * 0.5),
        Vec3::new(c.x + w * 0.5, c.y, c.z + d * 0.5),
        Vec3::new(c.x - w * 0.5, c.y, c.z + d * 0.5),
    ];
    if let Some(pts) = cam.project_quad(corners) {
        painter.add(Shape::convex_polygon(pts.to_vec(), a(color, 40), Stroke::new(2.0_f32, a(color, 210))));
        let inset: Vec<Vec3> = corners.iter().map(|p| Vec3::new(c.x + (p.x - c.x) * 0.9, c.y, c.z + (p.z - c.z) * 0.92)).collect();
        if let Some(ip) = cam.project_quad([inset[0], inset[1], inset[2], inset[3]]) {
            painter.add(Shape::line(closed(ip.to_vec()), Stroke::new(1.0_f32, a(color, 120))));
        }
    }
    if !label.is_empty() {
        if let Some((sp, _)) = cam.project(c) {
            let sc = world_scale(cam, c);
            painter.text(sp, Align2::CENTER_CENTER, label, display((sc * 0.32).clamp(9.0, 20.0)), a(ICE, 170));
        }
    }
}

/// Hex grid and circuit lines drawn on the table surface.
pub fn table_grid(painter: &Painter, cam: &Camera3D, half_w: f32, half_d: f32, t: f32) {
    let r = 0.62f32;
    let w = 3f32.sqrt() * r;
    let h = 1.5 * r;
    let rows = (half_d * 2.0 / h) as i32 + 1;
    let cols = (half_w * 2.0 / w) as i32 + 1;
    for row in 0..=rows {
        for col in 0..=cols {
            let x = -half_w + col as f32 * w + if row % 2 != 0 { w * 0.5 } else { 0.0 };
            let z = -half_d + row as f32 * h;
            if x.abs() > half_w || z.abs() > half_d {
                continue;
            }
            let wave = ((z * 0.6 - t * 1.2).sin() * 0.5 + 0.5) * 24.0;
            let col32 = Color32::from_rgba_unmultiplied(80, 220, 230, (20.0 + wave) as u8);
            let pts: Vec<Pos2> = (0..=6).filter_map(|i| {
                let ang = -PI / 2.0 + i as f32 * PI / 3.0;
                cam.project(Vec3::new(x + (r - 0.04) * ang.cos(), 0.0, z + (r - 0.04) * ang.sin())).map(|p| p.0)
            }).collect();
            if pts.len() == 7 {
                painter.add(Shape::line(pts, Stroke::new(1.0_f32, col32)));
            }
        }
    }
}

/// Animated chevron arrow along the table from `from` to `to` (attack indicator).
pub fn chevron_arrow_3d(painter: &Painter, cam: &Camera3D, from: Vec3, to: Vec3, t: f32, warm: bool) {
    let dx = to.x - from.x;
    let dz = to.z - from.z;
    let len = (dx * dx + dz * dz).sqrt();
    if len < 0.3 {
        return;
    }
    let (ux, uz) = (dx / len, dz / len);
    let (nx, nz) = (-uz, ux);
    let spacing = 0.36f32;
    let half_w = 0.42f32;
    let depth = 0.22f32;
    let thick = 0.12f32;
    let start = 0.7f32;
    let end = len - 0.6;
    let offset = (t * 1.6).rem_euclid(spacing);
    let mut s = start + offset;
    while s < end {
        let u = (s - start) / (end - start).max(0.01);
        let lift = 0.35 + (u * PI).sin() * 0.55;
        let cx = from.x + ux * s;
        let cz = from.z + uz * s;
        let base = |along: f32, side: f32| Vec3::new(cx + ux * along + nx * side, lift, cz + uz * along + nz * side);
        let tip = base(depth, 0.0);
        let tip_in = base(depth - thick, 0.0);
        let l_out = base(0.0, -half_w);
        let l_in = base(-thick, -half_w);
        let r_out = base(0.0, half_w);
        let r_in = base(-thick, half_w);
        let (c1, c2) = if warm {
            (Color32::from_rgb(255, 90, 20), Color32::from_rgb(255, 220, 60))
        } else {
            (Color32::from_rgb(40, 110, 255), Color32::from_rgb(150, 230, 255))
        };
        let mix = |k: f32| Color32::from_rgb(
            (c1.r() as f32 + (c2.r() as f32 - c1.r() as f32) * k) as u8,
            (c1.g() as f32 + (c2.g() as f32 - c1.g() as f32) * k) as u8,
            (c1.b() as f32 + (c2.b() as f32 - c1.b() as f32) * k) as u8,
        );
        let fade = (u * 6.0).min(1.0) * ((1.0 - u) * 6.0).min(1.0);
        let col = a(mix(u), (fade * 235.0) as u8);
        for arm in [[l_out, tip, tip_in, l_in], [tip, r_out, r_in, tip_in]] {
            if let Some(p) = cam.project_quad(arm) {
                painter.add(Shape::convex_polygon(p.to_vec(), col, Stroke::new(1.0_f32, a(Color32::WHITE, (fade * 120.0) as u8))));
            }
        }
        s += spacing;
    }
}

/// Player banner across the top (red for you, blue for the opponent).
pub fn player_banner(painter: &Painter, r: Rect, color: Color32, name: &str, left_side: bool, turn_player: bool) {
    let mut mesh = Mesh::default();
    let strong = a(color, 235);
    let fade = a(color, 0);
    let (cl, cr) = if left_side { (strong, fade) } else { (fade, strong) };
    mesh.vertices.push(Vertex { pos: r.left_top(), uv: Pos2::ZERO, color: cl });
    mesh.vertices.push(Vertex { pos: r.right_top(), uv: Pos2::ZERO, color: cr });
    mesh.vertices.push(Vertex { pos: r.right_bottom(), uv: Pos2::ZERO, color: cr });
    mesh.vertices.push(Vertex { pos: r.left_bottom(), uv: Pos2::ZERO, color: cl });
    mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
    painter.add(Shape::mesh(mesh));
    let line_y = r.bottom();
    painter.line_segment([Pos2::new(r.left(), line_y), Pos2::new(r.right(), line_y)], Stroke::new(2.0_f32, a(Color32::WHITE, 110)));
    let (pos, align) = if left_side { (Pos2::new(r.left() + 74.0, r.center().y), Align2::LEFT_CENTER) } else { (Pos2::new(r.right() - 74.0, r.center().y), Align2::RIGHT_CENTER) };
    outlined_text(painter, pos, align, name, display(24.0), Color32::WHITE, Color32::from_rgb(10, 10, 20));
    if turn_player {
        let tp = if left_side { Pos2::new(r.left() + 74.0, r.top() + 2.0) } else { Pos2::new(r.right() - 74.0, r.top() + 2.0) };
        let al = if left_side { Align2::LEFT_TOP } else { Align2::RIGHT_TOP };
        painter.text(tp, al, "TURN PLAYER", display(11.0), GOLD);
    }
}

/// Square-ish portrait frame (shows the vanguard's art).
pub fn portrait_frame(painter: &Painter, r: Rect, color: Color32, tex: Option<egui::TextureId>) {
    let pts = chevron_rect_points(r, 8.0);
    painter.add(Shape::convex_polygon(pts.clone(), Color32::from_rgb(10, 18, 30), Stroke::NONE));
    if let Some(tid) = tex {
        // top part of the card art
        painter.image(tid, r.shrink(4.0), Rect::from_min_max(Pos2::new(0.12, 0.08), Pos2::new(0.88, 0.5)), Color32::WHITE);
    }
    painter.add(Shape::closed_line(pts, Stroke::new(2.5_f32, color)));
}

/// Stat block in the corners: Damage n/6, Hand, Deck, Drop (+ extra line).
pub fn stat_block(painter: &Painter, r: Rect, color: Color32, left_side: bool, damage: usize, hand: usize, deck: usize, drop: usize, extra: &str) {
    let skew = 14.0;
    let pts = if left_side {
        vec![r.left_top(), Pos2::new(r.right(), r.top()), Pos2::new(r.right() - skew, r.bottom()), r.left_bottom()]
    } else {
        vec![r.left_top(), r.right_top(), r.right_bottom(), Pos2::new(r.left() + skew, r.bottom())]
    };
    painter.add(Shape::convex_polygon(pts, Color32::from_rgba_unmultiplied((color.r() as f32 * 0.5) as u8, (color.g() as f32 * 0.5) as u8, (color.b() as f32 * 0.5) as u8, 200), Stroke::new(1.5_f32, a(color, 230))));
    let x0 = r.left() + 10.0;
    let x1 = r.right() - 18.0;
    let ink = Color32::WHITE;
    let o = Color32::from_rgb(10, 10, 20);
    outlined_text(painter, Pos2::new(x0, r.top() + 6.0), Align2::LEFT_TOP, "Damage", display(15.0), ink, o);
    let dmg_col = if damage >= 5 { Color32::from_rgb(255, 120, 110) } else { ink };
    outlined_text(painter, Pos2::new(x1, r.top() + 14.0), Align2::RIGHT_TOP, &format!("{}/6", damage), display(30.0), dmg_col, o);
    let rows = [("Hand", hand.to_string()), ("Deck", deck.to_string()), ("Drop", drop.to_string())];
    for (i, (k, v)) in rows.iter().enumerate() {
        let y = r.top() + 50.0 + i as f32 * 19.0;
        outlined_text(painter, Pos2::new(x0, y), Align2::LEFT_TOP, k, display(15.0), ink, o);
        outlined_text(painter, Pos2::new(x1, y), Align2::RIGHT_TOP, v, display(17.0), ink, o);
    }
    if !extra.is_empty() {
        outlined_text(painter, Pos2::new(x0, r.top() + 108.0), Align2::LEFT_TOP, extra, display(14.0), GOLD, o);
    }
}

/// Phase ladder on the left (Stand / Draw / Ride / Main / Battle / End).
pub fn phase_ladder(painter: &Painter, top_left: Pos2, turn: usize, phase: &str, color: Color32) {
    outlined_text(painter, top_left, Align2::LEFT_TOP, &format!("TURN {}", turn), display(20.0), Color32::from_rgb(255, 120, 90), Color32::from_rgb(30, 0, 0));
    let current = match phase {
        "stand" => 0,
        "draw" => 1,
        "ride" => 2,
        "main" => 3,
        "battle" | "guard" | "drive" | "damage" | "close" => 4,
        "end" => 5,
        _ => 99,
    };
    for (i, name) in ["Stand", "Draw", "Ride", "Main", "Battle", "End"].iter().enumerate() {
        let r = Rect::from_min_size(Pos2::new(top_left.x, top_left.y + 26.0 + i as f32 * 22.0), Vec2::new(78.0, 19.0));
        let on = i == current;
        let fill = if on { a(color, 230) } else { Color32::from_rgba_unmultiplied(20, 10, 14, 170) };
        painter.add(Shape::convex_polygon(chevron_rect_points(r, 6.0), fill, Stroke::new(1.0_f32, a(color, if on { 255 } else { 140 }))));
        painter.text(r.center(), Align2::CENTER_CENTER, *name, display(14.0), if on { Color32::WHITE } else { Color32::from_rgb(200, 170, 170) });
    }
}

/// Turn dial between the two banners.
pub fn turn_dial(painter: &Painter, c: Pos2, r: f32, color: Color32, label: &str, value: &str, t: f32) {
    painter.circle_filled(c, r, Color32::from_rgba_unmultiplied(8, 14, 24, 230));
    painter.circle_stroke(c, r, Stroke::new(3.0_f32, color));
    painter.circle_stroke(c, r - 6.0, Stroke::new(1.0_f32, a(color, 140)));
    // turning arc
    let seg: Vec<Pos2> = (0..=20).map(|i| {
        let ang = t * 1.4 + i as f32 / 20.0 * PI * 0.6;
        Pos2::new(c.x + (r + 4.0) * ang.cos(), c.y + (r + 4.0) * ang.sin())
    }).collect();
    painter.add(Shape::line(seg, Stroke::new(3.0_f32, a(Color32::WHITE, 200))));
    painter.text(Pos2::new(c.x, c.y - r * 0.35), Align2::CENTER_CENTER, label, display(r * 0.32), Color32::WHITE);
    outlined_text(painter, Pos2::new(c.x, c.y + r * 0.15), Align2::CENTER_CENTER, value, display(r * 0.62), Color32::WHITE, a(color, 255));
}

/// Toggle chip (angled) for choices such as format and mode.
pub fn chevron_toggle(ui: &mut Ui, text: &str, selected: bool, accent: Color32) -> Response {
    let font = display(17.0);
    let w = ui.painter().layout_no_wrap(text.to_string(), font.clone(), Color32::WHITE).size().x + 40.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 34.0), Sense::click());
    let painter = ui.painter();
    let fill = if selected {
        a(accent, 215)
    } else if resp.hovered() {
        Color32::from_rgba_unmultiplied(20, 70, 86, 235)
    } else {
        Color32::from_rgba_unmultiplied(8, 34, 44, 220)
    };
    let stroke = if selected { Stroke::new(2.0_f32, Color32::WHITE) } else { Stroke::new(1.2_f32, a(accent, 200)) };
    painter.add(Shape::convex_polygon(chevron_rect_points(rect, 12.0), fill, stroke));
    painter.text(rect.center(), Align2::CENTER_CENTER, text, font, if selected { Color32::WHITE } else { Color32::from_rgb(200, 235, 242) });
    resp
}

/// Big game title with glow.
pub fn title(painter: &Painter, center: Pos2, t: f32) {
    let glow = (t * 2.0).sin() * 0.5 + 0.5;
    for k in 0..3 {
        let e = 3.0 + k as f32 * 3.0;
        painter.text(center + Vec2::new(0.0, 0.0), Align2::CENTER_CENTER, "VANGUARD", display(86.0 + e), a(CYAN, (18.0 + 14.0 * glow) as u8));
    }
    outlined_text(painter, Pos2::new(center.x, center.y - 58.0), Align2::CENTER_CENTER, "CARDFIGHT!!", display(40.0), Color32::from_rgb(255, 80, 70), Color32::from_rgb(40, 0, 0));
    outlined_text(painter, center, Align2::CENTER_CENTER, "VANGUARD", display(86.0), ICE, Color32::from_rgb(0, 50, 90));
    let w = 420.0;
    painter.line_segment([Pos2::new(center.x - w, center.y + 46.0), Pos2::new(center.x + w, center.y + 46.0)], Stroke::new(2.0_f32, a(CYAN, 160)));
}

/// Angled frame for a panel; returns the inner frame to put widgets in.
pub fn panel_frame() -> egui::Frame {
    egui::Frame::NONE
        .fill(Color32::from_rgba_unmultiplied(4, 24, 34, 225))
        .stroke(Stroke::new(1.5_f32, Color32::from_rgb(70, 210, 235)))
        .corner_radius(4.0)
        .inner_margin(18.0)
}
