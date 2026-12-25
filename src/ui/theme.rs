//! Look and feel inspired by Cardfight!! Online and Cardfight!! Vanguard Dear Days:
//! deep obsidian-teal cyber arena, beveled glass panels, luminous sheen chevrons,
//! glowing magic-circle emblems, damage pip bars, and bold squared display typography.

use crate::ui::render3d::{Camera3D, Vec3};
use egui::epaint::{Mesh, Vertex};
use egui::{Align2, Color32, FontFamily, FontId, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, Vec2};
use std::f32::consts::PI;

pub const TEAL_DEEP: Color32 = Color32::from_rgb(4, 16, 26);
pub const TEAL_MID: Color32 = Color32::from_rgb(10, 48, 64);
pub const PANEL_BG: Color32 = Color32::from_rgba_premultiplied(5, 17, 28, 224);
pub const PANEL_BORDER: Color32 = Color32::from_rgb(56, 178, 212);
pub const CYAN: Color32 = Color32::from_rgb(72, 224, 255);
pub const CYAN_SOFT: Color32 = Color32::from_rgb(126, 214, 238);
pub const ICE: Color32 = Color32::from_rgb(232, 248, 255);
pub const RED_TEAM: Color32 = Color32::from_rgb(220, 46, 56);
pub const BLUE_TEAM: Color32 = Color32::from_rgb(32, 118, 238);
pub const GOLD: Color32 = Color32::from_rgb(255, 216, 68);
pub const RG_GREEN: Color32 = Color32::from_rgb(64, 232, 128);
pub const VC_BLUE: Color32 = Color32::from_rgb(68, 194, 255);

const FONT_BOLD: &[u8] = include_bytes!("../../assets/fonts/Rajdhani-Bold.ttf");
const FONT_SEMI: &[u8] = include_bytes!("../../assets/fonts/Rajdhani-SemiBold.ttf");

/// Bold squared display font for numbers, titles and HUD labels.
pub fn display(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("display".into()))
}

/// Install the fonts and the dark obsidian-teal Dear Days / CFO style used everywhere.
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
    style.text_styles.insert(Body, FontId::proportional(15.0));
    style.text_styles.insert(Button, FontId::proportional(15.0));
    style.text_styles.insert(Heading, display(24.0));
    style.text_styles.insert(Monospace, FontId::monospace(13.0));
    style.spacing.button_padding = Vec2::new(9.0, 4.0);
    // a list that goes on has to look like it: egui's own bars stay hidden until the mouse is there
    style.spacing.scroll = egui::style::ScrollStyle {
        bar_width: 11.0,
        floating_width: 7.0,
        floating_allocated_width: 9.0,
        handle_min_length: 34.0,
        dormant_background_opacity: 0.6,
        active_background_opacity: 0.7,
        interact_background_opacity: 0.8,
        dormant_handle_opacity: 0.5,
        active_handle_opacity: 0.65,
        interact_handle_opacity: 0.95,
        ..egui::style::ScrollStyle::floating()
    };

    let mut v = egui::Visuals::dark();
    v.panel_fill = Color32::from_rgb(5, 19, 30);
    v.window_fill = Color32::from_rgb(7, 24, 36);
    v.window_stroke = Stroke::new(1.5_f32, Color32::from_rgb(64, 190, 224));
    v.window_corner_radius = 6.0.into();
    v.extreme_bg_color = Color32::from_rgb(3, 12, 20);
    v.faint_bg_color = Color32::from_rgb(10, 32, 46);
    v.hyperlink_color = CYAN;
    v.selection.bg_fill = Color32::from_rgb(20, 122, 158);
    v.selection.stroke = Stroke::new(1.0_f32, ICE);
    v.widgets.noninteractive.bg_fill = Color32::from_rgb(7, 24, 36);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(30, 86, 108));
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(205, 232, 242));
    v.widgets.inactive.bg_fill = Color32::from_rgb(12, 42, 58);
    v.widgets.inactive.weak_bg_fill = Color32::from_rgb(12, 42, 58);
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(42, 128, 158));
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(220, 242, 248));
    v.widgets.inactive.corner_radius = 4.0.into();
    v.widgets.hovered.bg_fill = Color32::from_rgb(20, 74, 96);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(20, 74, 96);
    v.widgets.hovered.bg_stroke = Stroke::new(1.5_f32, CYAN);
    v.widgets.hovered.fg_stroke = Stroke::new(1.5_f32, Color32::WHITE);
    v.widgets.hovered.corner_radius = 4.0.into();
    v.widgets.active.bg_fill = Color32::from_rgb(28, 112, 140);
    v.widgets.active.weak_bg_fill = Color32::from_rgb(28, 112, 140);
    v.widgets.active.bg_stroke = Stroke::new(1.5_f32, ICE);
    v.widgets.active.corner_radius = 4.0.into();
    v.widgets.open.weak_bg_fill = Color32::from_rgb(16, 60, 78);
    style.visuals = v;
    // Always use this dark table theme, even when the OS is in light mode
    // (eframe follows the system theme, which made text unreadable on Windows).
    ctx.set_theme(egui::ThemePreference::Dark);
    ctx.set_style_of(egui::Theme::Dark, style.clone());
    ctx.set_style_of(egui::Theme::Light, style);
}

pub fn a(c: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alpha)
}

fn mix_rgb(c1: Color32, c2: Color32, k: f32, alpha: u8) -> Color32 {
    let t = k.clamp(0.0, 1.0);
    Color32::from_rgba_unmultiplied(
        (c1.r() as f32 + (c2.r() as f32 - c1.r() as f32) * t) as u8,
        (c1.g() as f32 + (c2.g() as f32 - c1.g() as f32) * t) as u8,
        (c1.b() as f32 + (c2.b() as f32 - c1.b() as f32) * t) as u8,
        alpha,
    )
}

pub fn series_color(s: crate::cards::Series) -> Color32 {
    match s {
        crate::cards::Series::Og => Color32::from_rgb(186, 124, 32),
        crate::cards::Series::V => Color32::from_rgb(38, 112, 212),
        crate::cards::Series::D => Color32::from_rgb(204, 42, 60),
    }
}

pub const SERIES_PILL: Vec2 = Vec2::new(24.0, 15.0);

/// The series of a card in a small box, like the mark printed on the card.
pub fn series_pill(painter: &Painter, rect: Rect, s: crate::cards::Series) {
    let col = series_color(s);
    painter.rect_filled(rect, 3.0, col);
    painter.rect_stroke(rect, 3.0, Stroke::new(1.0_f32, a(Color32::WHITE, 80)), egui::StrokeKind::Inside);
    painter.text(rect.center(), Align2::CENTER_CENTER, s.tag(), display(12.5), Color32::WHITE);
}

/// Six corners of a hexagon. `pointy` puts a corner at the top.
pub fn hex_points(center: Pos2, r: f32, pointy: bool) -> Vec<Pos2> {
    let off = if pointy { -PI / 2.0 } else { 0.0 };
    (0..6).map(|i| {
        let ang = off + i as f32 * PI / 3.0;
        Pos2::new(center.x + r * ang.cos(), center.y + r * ang.sin())
    }).collect()
}

/// 8-sided chamfered (beveled corner) rectangle points used for Dear Days / CFO panels.
pub fn chamfer_rect_points(r: Rect, cut: f32) -> Vec<Pos2> {
    let c = cut.min(r.width() * 0.45).min(r.height() * 0.45).max(0.0);
    vec![
        Pos2::new(r.left() + c, r.top()),
        Pos2::new(r.right() - c, r.top()),
        Pos2::new(r.right(), r.top() + c),
        Pos2::new(r.right(), r.bottom() - c),
        Pos2::new(r.right() - c, r.bottom()),
        Pos2::new(r.left() + c, r.bottom()),
        Pos2::new(r.left(), r.bottom() - c),
        Pos2::new(r.left(), r.top() + c),
    ]
}

/// Draw a glowing vertical-gradient polygon mesh centered across `rect`.
fn gradient_chevron_fill(painter: &Painter, r: Rect, cut: f32, top_col: Color32, bot_col: Color32) {
    let mut mesh = Mesh::default();
    let mid_col = mix_rgb(top_col, bot_col, 0.5, ((top_col.a() as u16 + bot_col.a() as u16) / 2) as u8);
    let pts = chevron_rect_points(r, cut);
    let c = r.center();
    mesh.vertices.push(Vertex { pos: c, uv: Pos2::ZERO, color: mid_col });
    let cols = [top_col, top_col, mid_col, bot_col, bot_col, mid_col];
    for i in 0..6 {
        mesh.vertices.push(Vertex { pos: pts[i], uv: Pos2::ZERO, color: cols[i] });
    }
    for i in 0..6u32 {
        mesh.indices.extend_from_slice(&[0, 1 + i, 1 + (i + 1) % 6]);
    }
    painter.add(Shape::mesh(mesh));
}

/// Small angled status pill with a glowing dot (used in Lobby legend and headers).
pub fn status_pill(ui: &mut Ui, dot_color: Color32, text: &str) {
    let font = display(13.5);
    let galley = ui.painter().layout_no_wrap(text.to_string(), font.clone(), ICE);
    let size = Vec2::new(galley.size().x + 28.0, 22.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let p = ui.painter();
    p.add(Shape::convex_polygon(
        chamfer_rect_points(rect, 5.0),
        Color32::from_rgba_unmultiplied(6, 24, 36, 210),
        Stroke::new(1.0_f32, a(dot_color, 150)),
    ));
    let dot = Pos2::new(rect.left() + 11.0, rect.center().y);
    p.circle_filled(dot, 5.5, a(dot_color, 65));
    p.circle_filled(dot, 3.2, dot_color);
    p.galley(Pos2::new(dot.x + 8.0, rect.center().y - galley.size().y * 0.5), galley, ICE);
}

/// Rotating concentric Vanguard magic circle (logo backdrop & empty portrait emblem).
pub fn v_emblem(painter: &Painter, center: Pos2, r: f32, color: Color32, t: f32, alpha_scale: f32) {
    let al = |v: f32| (v * alpha_scale).clamp(0.0, 255.0) as u8;
    // soft radial halo
    painter.circle_filled(center, r * 1.15, a(color, al(16.0)));
    painter.circle_filled(center, r * 0.85, a(color, al(22.0)));
    painter.circle_stroke(center, r, Stroke::new(2.0_f32, a(color, al(170.0))));
    painter.circle_stroke(center, r * 0.86, Stroke::new(1.0_f32, a(color, al(110.0))));
    painter.circle_stroke(center, r * 0.58, Stroke::new(1.5_f32, a(color, al(150.0))));
    // rotating ticks
    let ticks = 24;
    for i in 0..ticks {
        let ang = t * 0.25 + i as f32 * 2.0 * PI / ticks as f32;
        let len = if i % 6 == 0 { r * 0.14 } else if i % 3 == 0 { r * 0.1 } else { r * 0.06 };
        let p0 = Pos2::new(center.x + (r * 0.86) * ang.cos(), center.y + (r * 0.86) * ang.sin());
        let p1 = Pos2::new(center.x + (r * 0.86 + len) * ang.cos(), center.y + (r * 0.86 + len) * ang.sin());
        painter.line_segment([p0, p1], Stroke::new(if i % 6 == 0 { 2.2_f32 } else { 1.0_f32 }, a(color, al(155.0))));
    }
    // counter-rotating inner dashed arc
    let segs = 32;
    let ring: Vec<Pos2> = (0..segs).map(|i| {
        let ang = -t * 0.35 + i as f32 * 2.0 * PI / segs as f32;
        Pos2::new(center.x + r * 0.72 * ang.cos(), center.y + r * 0.72 * ang.sin())
    }).collect();
    for i in (0..segs - 1).step_by(2) {
        painter.line_segment([ring[i], ring[i + 1]], Stroke::new(1.5_f32, a(color, al(120.0))));
    }
    // subtle 6-point rotating geometric star
    let star_a: Vec<Pos2> = (0..4).map(|i| {
        let ang = t * 0.18 + i as f32 * 2.0 * PI / 3.0;
        Pos2::new(center.x + r * 0.56 * ang.cos(), center.y + r * 0.56 * ang.sin())
    }).collect();
    painter.add(Shape::line(star_a, Stroke::new(1.2_f32, a(ICE, al(75.0)))));
    let star_b: Vec<Pos2> = (0..4).map(|i| {
        let ang = t * 0.18 + PI / 3.0 + i as f32 * 2.0 * PI / 3.0;
        Pos2::new(center.x + r * 0.56 * ang.cos(), center.y + r * 0.56 * ang.sin())
    }).collect();
    painter.add(Shape::line(star_b, Stroke::new(1.2_f32, a(color, al(90.0)))));
}

/// Deep cyber-arena backdrop inspired by Cardfight!! Online & Dear Days:
/// obsidian-navy vertical gradient, subtle dual-team red/blue horizon glows,
/// soft drifting hex lattice, atmospheric light rays, and subtle circuit traces.
pub fn paint_backdrop(painter: &Painter, rect: Rect, t: f32) {
    // 1. Rich obsidian-teal base gradient
    let mut mesh = Mesh::default();
    let top = Color32::from_rgb(2, 10, 20);
    let mid = Color32::from_rgb(7, 36, 50);
    let bot = Color32::from_rgb(3, 14, 24);
    let ys = [rect.top(), rect.top() + rect.height() * 0.48, rect.bottom()];
    let cs = [top, mid, bot];
    for i in 0..3 {
        mesh.vertices.push(Vertex { pos: Pos2::new(rect.left(), ys[i]), uv: Pos2::ZERO, color: cs[i] });
        mesh.vertices.push(Vertex { pos: Pos2::new(rect.right(), ys[i]), uv: Pos2::ZERO, color: cs[i] });
    }
    mesh.indices.extend_from_slice(&[0, 1, 3, 0, 3, 2, 2, 3, 5, 2, 5, 4]);
    painter.add(Shape::mesh(mesh));

    // 2. Subtle dual-team ambient glow (warm crimson bottom-left vs cool cobalt top-right)
    let glow_disc = |center: Pos2, rad: f32, col: Color32, max_a: u8| {
        let mut m = Mesh::default();
        let segs = 24usize;
        m.vertices.push(Vertex { pos: center, uv: Pos2::ZERO, color: a(col, max_a) });
        for i in 0..segs {
            let ang = i as f32 * 2.0 * PI / segs as f32;
            m.vertices.push(Vertex {
                pos: Pos2::new(center.x + rad * ang.cos(), center.y + rad * ang.sin()),
                uv: Pos2::ZERO,
                color: Color32::TRANSPARENT,
            });
        }
        for i in 0..segs as u32 {
            m.indices.extend_from_slice(&[0, 1 + i, 1 + (i + 1) % segs as u32]);
        }
        painter.add(Shape::mesh(m));
    };
    let span = rect.width().max(rect.height());
    glow_disc(Pos2::new(rect.center().x, rect.center().y - rect.height() * 0.08), span * 0.44, Color32::from_rgb(20, 150, 195), 32);
    glow_disc(Pos2::new(rect.left() + rect.width() * 0.08, rect.bottom() - rect.height() * 0.12), span * 0.34, RED_TEAM, 28);
    glow_disc(Pos2::new(rect.right() - rect.width() * 0.08, rect.top() + rect.height() * 0.12), span * 0.34, BLUE_TEAM, 30);

    // 3. Diagonal cyber light streaks (subtle Dear Days motion feel)
    let streak_col = a(CYAN, 5);
    for i in 0..5 {
        let base_x = rect.left() + rect.width() * (0.1 + i as f32 * 0.22);
        let drift = ((t * 10.0 + i as f32 * 80.0).rem_euclid(rect.width() + 300.0)) - 150.0;
        let x = rect.left() + (base_x - rect.left() + drift * 0.08).rem_euclid(rect.width());
        let p0 = Pos2::new(x, rect.top());
        let p1 = Pos2::new(x - rect.height() * 0.26, rect.bottom());
        painter.line_segment([p0, p1], Stroke::new(if i % 2 == 0 { 28.0_f32 } else { 12.0_f32 }, streak_col));
    }

    // 4. Refined low-noise hex grid with sweeping glint & edge vignette fade
    let r = 46.0f32;
    let w = 3f32.sqrt() * r;
    let h = 1.5 * r;
    let rows = (rect.height() / h) as i32 + 2;
    let cols = (rect.width() / w) as i32 + 2;
    let sweep = (t * 0.045).fract();
    for row in -1..rows {
        for col in -1..cols {
            let x = rect.left() + col as f32 * w + if row % 2 != 0 { w * 0.5 } else { 0.0 };
            let y = rect.top() + row as f32 * h;
            let nx = (x - rect.left()) / rect.width().max(1.0);
            let ny = (y - rect.top()) / rect.height().max(1.0);
            let dist_c = ((nx - 0.5).powi(2) + (ny - 0.5).powi(2)).sqrt();
            let d = (nx - sweep).abs();
            let glint = (1.0 - (d * 9.0).min(1.0)) * 28.0;
            let fade = (1.0 - dist_c * 0.7).clamp(0.25, 1.0);
            let alpha = ((11.0 + glint) * fade) as u8;
            if alpha < 4 { continue; }
            let mut pts = hex_points(Pos2::new(x, y), r - 2.0, true);
            pts.push(pts[0]);
            painter.add(Shape::line(pts, Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(72, 204, 228, alpha))));
        }
    }

    // 5. Crisp circuit traces with glowing nodes
    let trace = Color32::from_rgba_unmultiplied(80, 220, 245, 22);
    let node = Color32::from_rgba_unmultiplied(120, 236, 255, 42);
    for i in 0..4 {
        let left_side = i % 2 == 0;
        let y = rect.top() + rect.height() * (0.18 + i as f32 * 0.21);
        let pts = if left_side {
            let x0 = rect.left();
            vec![Pos2::new(x0, y), Pos2::new(x0 + 110.0, y), Pos2::new(x0 + 140.0, y + 26.0), Pos2::new(x0 + 280.0, y + 26.0)]
        } else {
            let x0 = rect.right();
            vec![Pos2::new(x0, y), Pos2::new(x0 - 110.0, y), Pos2::new(x0 - 140.0, y - 26.0), Pos2::new(x0 - 280.0, y - 26.0)]
        };
        let end = *pts.last().unwrap();
        painter.add(Shape::line(pts, Stroke::new(1.2_f32, trace)));
        painter.circle_filled(end, 3.0, node);
    }

    // 6. Subtle floating ambient energy motes
    for i in 0..14 {
        let seed = i as f32 * 13.37;
        let px = rect.left() + ((seed * 73.1 + (t * 6.0 + seed).sin() * 20.0).rem_euclid(rect.width().max(1.0)));
        let py = rect.bottom() - ((seed * 41.9 + t * (10.0 + (i % 4) as f32 * 4.5)).rem_euclid(rect.height().max(1.0)));
        let mcol = if i % 5 == 0 { RED_TEAM } else if i % 3 == 0 { GOLD } else { CYAN };
        let twinkle = ((t * 1.8 + seed).sin() * 0.5 + 0.5) * 90.0 + 25.0;
        painter.circle_filled(Pos2::new(px, py), 1.6 + (i % 3) as f32 * 0.8, a(mcol, twinkle as u8));
    }
}

/// Text with a crisp dark outline so it reads on any background.
pub fn outlined_text(painter: &Painter, pos: Pos2, align: Align2, text: &str, font: FontId, color: Color32, outline: Color32) {
    for (dx, dy) in [(-1.4, 0.0), (1.4, 0.0), (0.0, -1.4), (0.0, 1.4), (1.1, 1.1), (-1.1, 1.1), (1.1, -1.1), (-1.1, -1.1)] {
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

/// Unit stat pill inspired by Dear Days: dark beveled pill with grade badge,
/// critical star, and bold power readout.
pub fn unit_label(painter: &Painter, center: Pos2, grade: i32, crit: i32, power: &str, power_col: Color32, scale: f32) {
    let s = scale.clamp(0.5, 1.35);
    let font = display(20.0 * s);
    let galley = painter.layout_no_wrap(power.to_string(), font.clone(), power_col);
    let pw = galley.size().x;
    let total = 54.0 * s + pw + 12.0 * s;
    let h = 23.0 * s;
    let pill = Rect::from_center_size(center, Vec2::new(total, h));
    // dark glass pill backing
    painter.add(Shape::convex_polygon(
        chevron_rect_points(pill, 6.0 * s),
        Color32::from_rgba_unmultiplied(4, 14, 24, 226),
        Stroke::new(1.2_f32, a(power_col, 195)),
    ));
    let left = pill.left() + 6.0 * s;
    // grade badge
    let g = Pos2::new(left + 8.5 * s, center.y);
    painter.circle_filled(g, 8.0 * s, Color32::from_rgb(248, 250, 255));
    painter.circle_stroke(g, 8.0 * s, Stroke::new(1.4_f32, Color32::from_rgb(138, 36, 44)));
    painter.text(g, Align2::CENTER_CENTER, grade.to_string(), display(12.5 * s), Color32::from_rgb(148, 20, 28));
    // critical star + count
    let st = Pos2::new(left + 26.0 * s, center.y);
    star(painter, st, 7.8 * s, GOLD, Color32::from_rgb(90, 58, 0));
    outlined_text(painter, Pos2::new(st.x + 8.5 * s, center.y + 0.5), Align2::LEFT_CENTER, &crit.to_string(), display(13.0 * s), Color32::WHITE, Color32::BLACK);
    // power number
    outlined_text(painter, Pos2::new(left + 48.0 * s, center.y), Align2::LEFT_CENTER, power, font, power_col, Color32::from_rgb(18, 10, 0));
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

/// Paint an angled panel with subtle vertical sheen.
pub fn chevron_panel(painter: &Painter, r: Rect, fill: Color32, stroke: Stroke) {
    let cut = (r.height() * 0.5).min(18.0);
    let top = mix_rgb(fill, Color32::WHITE, 0.14, fill.a());
    let bot = mix_rgb(fill, Color32::BLACK, 0.25, fill.a());
    gradient_chevron_fill(painter, r, cut, top, bot);
    painter.add(Shape::closed_line(chevron_rect_points(r, cut), stroke));
}

/// Angled luminous button inspired by Cardfight!! Online / Dear Days ("End Phase" / "STAND UP!").
pub fn chevron_button(ui: &mut Ui, text: &str, size: Vec2, accent: Color32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let painter = ui.painter();
    let hov = resp.hovered();
    let down = resp.is_pointer_button_down_on();
    let cut = (rect.height() * 0.48).min(15.0);

    let (top_col, bot_col, rim_col) = if down {
        (mix_rgb(accent, Color32::WHITE, 0.18, 225), mix_rgb(accent, Color32::BLACK, 0.35, 240), Color32::WHITE)
    } else if hov {
        (mix_rgb(accent, Color32::from_rgb(10, 26, 38), 0.38, 248), mix_rgb(accent, Color32::from_rgb(6, 16, 26), 0.62, 250), mix_rgb(accent, Color32::WHITE, 0.48, 255))
    } else {
        (mix_rgb(accent, Color32::from_rgb(8, 22, 34), 0.64, 240), mix_rgb(accent, Color32::from_rgb(4, 12, 20), 0.80, 244), accent)
    };

    if hov {
        painter.add(Shape::convex_polygon(chevron_rect_points(rect.expand(4.0), cut + 2.5), Color32::TRANSPARENT, Stroke::new(4.0_f32, a(accent, 65))));
        painter.add(Shape::convex_polygon(chevron_rect_points(rect.expand(2.0), cut + 1.5), Color32::TRANSPARENT, Stroke::new(2.0_f32, a(accent, 130))));
    }
    gradient_chevron_fill(painter, rect, cut, top_col, bot_col);
    // crisp top glossy highlight line
    painter.line_segment(
        [Pos2::new(rect.left() + cut + 4.0, rect.top() + 2.5), Pos2::new(rect.right() - cut - 4.0, rect.top() + 2.5)],
        Stroke::new(1.5_f32, a(Color32::WHITE, if hov { 130 } else { 70 })),
    );
    painter.add(Shape::closed_line(chevron_rect_points(rect, cut), Stroke::new(1.8_f32, rim_col)));
    let inner = rect.shrink2(Vec2::new(cut * 0.52, 3.5));
    painter.add(Shape::closed_line(chevron_rect_points(inner, (inner.height() * 0.48).min(11.0)), Stroke::new(1.0_f32, a(Color32::WHITE, if hov { 95 } else { 42 }))));

    let fsize = if text.len() > 26 { 14.5f32.min(size.y * 0.48) } else if text.len() > 18 { 16.0f32.min(size.y * 0.5) } else { (size.y * 0.48).clamp(13.0, 21.0) };
    let font = display(fsize);
    // text that does not fit ends in "..." and shows in full on hover
    let mut job = egui::text::LayoutJob::simple(text.to_string(), font.clone(), Color32::WHITE, (rect.width() - cut * 2.0 - 4.0).max(20.0));
    let row = ui.fonts(|f| f.row_height(&font)).max(1.0);
    job.wrap.max_rows = ((size.y - 4.0) / row).floor().max(1.0) as usize;
    job.wrap.overflow_character = Some('…');
    job.halign = egui::Align::Center;
    let galley = ui.fonts(|f| f.layout_job(job));
    let cut_off = galley.elided;
    let pos = Pos2::new(rect.center().x, rect.center().y - galley.size().y * 0.5);
    ui.painter().galley(pos, galley, Color32::WHITE);
    if cut_off { resp.on_hover_text(text) } else { resp }
}

/// Sleek Dear Days bracketed command/prompt bar.
pub fn prompt_bar(painter: &Painter, center: Pos2, width: f32, text: &str, accent: Color32, t: f32) -> Rect {
    let font = display(19.0);
    let galley = painter.layout(text.to_string(), font, Color32::WHITE, (width - 72.0).max(80.0));
    let h = (galley.size().y + 15.0).max(38.0);
    let r = Rect::from_center_size(center, Vec2::new(width, h));
    let pulse = (t * 3.0).sin() * 0.5 + 0.5;
    let cut = (h * 0.44).min(15.0);
    // outer pulse glow
    painter.add(Shape::convex_polygon(
        chevron_rect_points(r.expand(4.5), cut + 2.5),
        Color32::TRANSPARENT,
        Stroke::new(3.5_f32, a(accent, (36.0 + 38.0 * pulse) as u8)),
    ));
    // dark glass gradient fill
    let top = Color32::from_rgba_unmultiplied(6, 26, 40, 236);
    let bot = Color32::from_rgba_unmultiplied(3, 14, 24, 242);
    gradient_chevron_fill(painter, r, cut, top, bot);
    painter.add(Shape::closed_line(chevron_rect_points(r, cut), Stroke::new(1.8_f32, accent)));
    // subtle bright center top line
    painter.line_segment(
        [Pos2::new(r.left() + cut + 16.0, r.top() + 2.0), Pos2::new(r.right() - cut - 16.0, r.top() + 2.0)],
        Stroke::new(1.4_f32, a(ICE, 120)),
    );
    // double diagonal bracket wings
    for side in [-1.0f32, 1.0] {
        let bx = if side < 0.0 { r.left() + 18.0 } else { r.right() - 18.0 };
        for k in 0..2 {
            let dx = side * k as f32 * 6.5;
            let p0 = Pos2::new(bx + dx, r.top() + 6.0);
            let p1 = Pos2::new(bx + dx - side * 5.0, r.center().y);
            let p2 = Pos2::new(bx + dx, r.bottom() - 6.0);
            painter.add(Shape::line(vec![p0, p1, p2], Stroke::new(2.2_f32, a(accent, if k == 0 { 240 } else { 150 }))));
        }
    }
    painter.galley(r.center() - galley.size() * 0.5, galley, Color32::WHITE);
    r
}

/// Big hexagonal "Power" / "Shield" clash badge shown during a battle.
pub fn battle_badge(painter: &Painter, center: Pos2, r: f32, title: &str, value: &str, sub: &str, base: Color32, t: f32) {
    let pulse = (t * 4.2).sin() * 0.5 + 0.5;
    // outer soft ring glow
    let glow_o = hex_points(center, r + 9.0 + pulse * 4.0, false);
    painter.add(Shape::convex_polygon(glow_o, a(base, 48), Stroke::new(1.5_f32, a(base, 95))));
    // main hexagonal gradient fill
    let outer = hex_points(center, r, false);
    let mut mesh = Mesh::default();
    mesh.vertices.push(Vertex { pos: center, uv: Pos2::ZERO, color: mix_rgb(base, Color32::from_rgb(10, 14, 24), 0.15, 248) });
    for (i, &p) in outer.iter().enumerate() {
        let edge_c = if i < 2 || i == 5 { mix_rgb(base, Color32::WHITE, 0.22, 245) } else { mix_rgb(base, Color32::BLACK, 0.35, 248) };
        mesh.vertices.push(Vertex { pos: p, uv: Pos2::ZERO, color: edge_c });
    }
    for i in 0..6u32 {
        mesh.indices.extend_from_slice(&[0, 1 + i, 1 + (i + 1) % 6]);
    }
    painter.add(Shape::mesh(mesh));
    painter.add(Shape::closed_line(outer, Stroke::new(2.6_f32, Color32::WHITE)));
    let inner = hex_points(center, r - 6.5, false);
    painter.add(Shape::closed_line(inner, Stroke::new(1.2_f32, a(ICE, 165))));
    outlined_text(painter, Pos2::new(center.x, center.y - r * 0.42), Align2::CENTER_CENTER, title, display(r * 0.26), ICE, mix_rgb(base, Color32::BLACK, 0.6, 255));
    outlined_text(painter, Pos2::new(center.x, center.y + r * 0.04), Align2::CENTER_CENTER, value, display(r * 0.5), Color32::WHITE, Color32::from_rgb(12, 8, 16));
    outlined_text(painter, Pos2::new(center.x, center.y + r * 0.48), Align2::CENTER_CENTER, sub, display(r * 0.2), a(ICE, 235), mix_rgb(base, Color32::BLACK, 0.6, 255));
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

/// Glowing circle emblem on the table (V, R, G) like Cardfight!! Online's circles.
pub fn circle_emblem(painter: &Painter, cam: &Camera3D, c: Vec3, r: f32, letter: &str, color: Color32, t: f32, strong: bool) {
    let boost = if strong { 1.0_f32 } else { 0.0_f32 };
    // soft disc
    let disc = ring_pts(cam, c, r, 40, 0.0);
    if disc.len() > 2 {
        painter.add(Shape::convex_polygon(disc, a(color, (26.0_f32 + 44.0_f32 * boost) as u8), Stroke::NONE));
    }
    // outer band and rings
    painter.add(Shape::line(closed(ring_pts(cam, c, r, 48, 0.0)), Stroke::new(2.4_f32 + boost * 1.4_f32, a(color, 235))));
    painter.add(Shape::line(closed(ring_pts(cam, c, r * 0.86, 48, 0.0)), Stroke::new(1.1_f32, a(ICE, 130))));
    painter.add(Shape::line(closed(ring_pts(cam, c, r * 0.54, 36, 0.0)), Stroke::new(1.8_f32, a(color, 220))));
    // ticks between the outer rings, slowly turning
    for i in 0..24 {
        let ang = t * 0.35 + i as f32 / 24.0 * 2.0 * PI;
        let p0 = Vec3::new(c.x + ang.cos() * r * 0.87, c.y, c.z + ang.sin() * r * 0.87);
        let p1 = Vec3::new(c.x + ang.cos() * r * 0.98, c.y, c.z + ang.sin() * r * 0.98);
        if let (Some((s0, _)), Some((s1, _))) = (cam.project(p0), cam.project(p1)) {
            painter.line_segment([s0, s1], Stroke::new(if i % 4 == 0 { 2.4_f32 } else { 1.0_f32 }, a(if i % 4 == 0 { ICE } else { color }, 205)));
        }
    }
    // dashed middle ring turning the other way
    let mid = ring_pts(cam, c, r * 0.7, 32, -t * 0.5);
    for i in (0..mid.len().saturating_sub(1)).step_by(2) {
        painter.line_segment([mid[i], mid[i + 1]], Stroke::new(1.5_f32, a(color, 165)));
    }
    // inner filled medallion + letter
    let med = ring_pts(cam, c, r * 0.52, 32, 0.0);
    if med.len() > 2 {
        painter.add(Shape::convex_polygon(med, Color32::from_rgba_unmultiplied(4, 18, 28, 212), Stroke::NONE));
    }
    if let Some((sp, _)) = cam.project(c) {
        let sc = world_scale(cam, c);
        outlined_text(painter, sp, Align2::CENTER_CENTER, letter, display((sc * r * 0.62).clamp(10.0, 48.0)), a(Color32::WHITE, 240), a(color, 255));
    }
}

/// Flat zone plate (Damage Zone, Drop Zone ...) on the table with subtle corner brackets.
pub fn zone_plate(painter: &Painter, cam: &Camera3D, c: Vec3, w: f32, d: f32, label: &str, color: Color32) {
    let corners = [
        Vec3::new(c.x - w * 0.5, c.y, c.z - d * 0.5),
        Vec3::new(c.x + w * 0.5, c.y, c.z - d * 0.5),
        Vec3::new(c.x + w * 0.5, c.y, c.z + d * 0.5),
        Vec3::new(c.x - w * 0.5, c.y, c.z + d * 0.5),
    ];
    if let Some(pts) = cam.project_quad(corners) {
        painter.add(Shape::convex_polygon(pts.to_vec(), a(color, 28), Stroke::new(1.6_f32, a(color, 185))));
        let inset: Vec<Vec3> = corners.iter().map(|p| Vec3::new(c.x + (p.x - c.x) * 0.88, c.y, c.z + (p.z - c.z) * 0.91)).collect();
        if let Some(ip) = cam.project_quad([inset[0], inset[1], inset[2], inset[3]]) {
            painter.add(Shape::line(closed(ip.to_vec()), Stroke::new(1.0_f32, a(ICE, 75))));
        }
    }
    if !label.is_empty() {
        if let Some((sp, _)) = cam.project(c) {
            let sc = world_scale(cam, c);
            painter.text(sp, Align2::CENTER_CENTER, label, display((sc * 0.28).clamp(9.0, 18.0)), a(ICE, 165));
        }
    }
}

/// Subtle hex grid drawn on the table surface with traveling pulse wave.
pub fn table_grid(painter: &Painter, cam: &Camera3D, half_w: f32, half_d: f32, t: f32) {
    let r = 0.68f32;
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
            let wave = ((z * 0.55 - t * 1.1).sin() * 0.5 + 0.5) * 20.0;
            let side_col = if z > 0.1 { Color32::from_rgb(100, 195, 225) } else { Color32::from_rgb(72, 185, 240) };
            let col32 = a(side_col, (14.0 + wave) as u8);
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
    let spacing = 0.38f32;
    let half_w = 0.44f32;
    let depth = 0.24f32;
    let thick = 0.13f32;
    let start = 0.7f32;
    let end = len - 0.6;
    let offset = (t * 1.8).rem_euclid(spacing);
    let mut s = start + offset;
    while s < end {
        let u = (s - start) / (end - start).max(0.01);
        let lift = 0.35 + (u * PI).sin() * 0.6;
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
            (Color32::from_rgb(255, 80, 30), Color32::from_rgb(255, 224, 68))
        } else {
            (Color32::from_rgb(40, 120, 255), Color32::from_rgb(150, 234, 255))
        };
        let fade = (u * 6.0).min(1.0) * ((1.0 - u) * 6.0).min(1.0);
        let col = mix_rgb(c1, c2, u, (fade * 240.0) as u8);
        for arm in [[l_out, tip, tip_in, l_in], [tip, r_out, r_in, tip_in]] {
            if let Some(p) = cam.project_quad(arm) {
                painter.add(Shape::convex_polygon(p.to_vec(), col, Stroke::new(1.0_f32, a(Color32::WHITE, (fade * 140.0) as u8))));
            }
        }
        s += spacing;
    }
}

/// Beveled Dear Days / CFO player banner across the top (red for you, blue for the opponent).
pub fn player_banner(painter: &Painter, r: Rect, color: Color32, name: &str, left_side: bool, turn_player: bool, role: &str) {
    let slope = 22.0;
    let pts = if left_side {
        vec![r.left_top(), r.right_top(), Pos2::new(r.right() - slope, r.bottom()), r.left_bottom()]
    } else {
        vec![r.left_top(), r.right_top(), r.right_bottom(), Pos2::new(r.left() + slope, r.bottom())]
    };
    // dark base plate
    painter.add(Shape::convex_polygon(pts.clone(), Color32::from_rgba_unmultiplied(6, 18, 28, 228), Stroke::NONE));
    // horizontal team energy fade
    let mut mesh = Mesh::default();
    let strong = a(color, if turn_player { 215 } else { 155 });
    let mid = a(color, if turn_player { 95 } else { 55 });
    let fade = a(color, 18);
    let (cl, cr) = if left_side { (strong, fade) } else { (fade, strong) };
    mesh.vertices.push(Vertex { pos: pts[0], uv: Pos2::ZERO, color: cl });
    mesh.vertices.push(Vertex { pos: Pos2::new(r.center().x, r.top()), uv: Pos2::ZERO, color: mid });
    mesh.vertices.push(Vertex { pos: pts[1], uv: Pos2::ZERO, color: cr });
    mesh.vertices.push(Vertex { pos: pts[2], uv: Pos2::ZERO, color: cr });
    mesh.vertices.push(Vertex { pos: Pos2::new(r.center().x, r.bottom()), uv: Pos2::ZERO, color: mid });
    mesh.vertices.push(Vertex { pos: pts[3], uv: Pos2::ZERO, color: cl });
    mesh.indices.extend_from_slice(&[0, 1, 4, 0, 4, 5, 1, 2, 3, 1, 3, 4]);
    painter.add(Shape::mesh(mesh));
    // crisp glowing bottom edge
    let edge_col = if turn_player { GOLD } else { a(ICE, 120) };
    painter.line_segment([pts[3], pts[2]], Stroke::new(if turn_player { 2.5_f32 } else { 1.5_f32 }, edge_col));
    // portrait clearance + clean text hierarchy
    let pad = 78.0;
    let (name_pos, align) = if left_side {
        (Pos2::new(r.left() + pad, r.center().y + 6.0), Align2::LEFT_CENTER)
    } else {
        (Pos2::new(r.right() - pad, r.center().y + 6.0), Align2::RIGHT_CENTER)
    };
    let (tag_pos, tal) = if left_side {
        (Pos2::new(r.left() + pad, r.top() + 5.0), Align2::LEFT_TOP)
    } else {
        (Pos2::new(r.right() - pad, r.top() + 5.0), Align2::RIGHT_TOP)
    };
    let tag_txt = if turn_player { format!("{}  •  TURN PLAYER", role) } else { role.to_string() };
    painter.text(tag_pos, tal, tag_txt, display(11.5), if turn_player { GOLD } else { a(ICE, 190) });
    outlined_text(painter, name_pos, align, name, display(23.0), Color32::WHITE, Color32::from_rgb(8, 10, 18));
}

/// Octagonal portrait frame (shows the vanguard's art, or a glowing V emblem before ride).
pub fn portrait_frame(painter: &Painter, r: Rect, color: Color32, tex: Option<egui::TextureId>, t: f32) {
    let pts = chamfer_rect_points(r, 9.0);
    painter.add(Shape::convex_polygon(pts.clone(), Color32::from_rgb(8, 18, 30), Stroke::NONE));
    if let Some(tid) = tex {
        // top part of the card art
        painter.image(tid, r.shrink(3.5), Rect::from_min_max(Pos2::new(0.12, 0.08), Pos2::new(0.88, 0.52)), Color32::WHITE);
    } else {
        v_emblem(painter, r.center(), r.height().min(r.width()) * 0.36, color, t, 0.85);
        outlined_text(painter, r.center(), Align2::CENTER_CENTER, "V", display(20.0), ICE, a(color, 220));
    }
    painter.add(Shape::closed_line(pts, Stroke::new(2.2_f32, color)));
    let inner = chamfer_rect_points(r.shrink(2.5), 7.5);
    painter.add(Shape::closed_line(inner, Stroke::new(0.9_f32, a(Color32::WHITE, 90))));
}

/// 6 diamond/shield damage pips inside the player stat block (pulsing warning at 5/6!).
pub fn damage_pips(painter: &Painter, r: Rect, damage: usize, color: Color32, pulse: f32) {
    let n = 6usize;
    let gap = 4.0;
    let pw = (r.width() - gap * (n - 1) as f32) / n as f32;
    for i in 0..n {
        let pr = Rect::from_min_size(Pos2::new(r.left() + i as f32 * (pw + gap), r.top()), Vec2::new(pw, r.height()));
        let pts = chamfer_rect_points(pr, 2.5);
        let filled = i < damage;
        let fill = if filled {
            if damage >= 5 {
                mix_rgb(Color32::from_rgb(255, 60, 50), Color32::from_rgb(255, 190, 80), pulse * 0.45, 250)
            } else {
                color
            }
        } else {
            Color32::from_rgba_unmultiplied(12, 24, 34, 210)
        };
        let stroke = if filled {
            Stroke::new(1.0_f32, Color32::from_white_alpha(190))
        } else {
            Stroke::new(1.0_f32, a(color, 95))
        };
        painter.add(Shape::convex_polygon(pts, fill, stroke));
    }
}

/// Sleek Dear Days fighter stat block in the corners: Damage pips + n/6, Hand/Deck/Drop/Extra.
#[allow(clippy::too_many_arguments)]
pub fn stat_block(painter: &Painter, r: Rect, color: Color32, left_side: bool, damage: usize, hand: usize, deck: usize, drop: usize, extra: &str, t: f32) {
    let cut = 10.0;
    let pts = chamfer_rect_points(r, cut);
    let fill = mix_rgb(color, Color32::from_rgb(6, 16, 26), 0.78, 226);
    painter.add(Shape::convex_polygon(pts.clone(), fill, Stroke::new(1.6_f32, a(color, 225))));
    // colored vertical side bar
    let bar = if left_side {
        Rect::from_min_size(Pos2::new(r.left(), r.top() + cut), Vec2::new(4.0, r.height() - cut * 2.0))
    } else {
        Rect::from_min_size(Pos2::new(r.right() - 4.0, r.top() + cut), Vec2::new(4.0, r.height() - cut * 2.0))
    };
    painter.rect_filled(bar, 1.0, color);

    let x0 = r.left() + if left_side { 12.0 } else { 10.0 };
    let x1 = r.right() - if left_side { 10.0 } else { 12.0 };
    let o = Color32::from_rgb(6, 10, 18);
    let pulse = (t * 6.0).sin() * 0.5 + 0.5;

    // Damage header + big readout
    painter.text(Pos2::new(x0, r.top() + 8.0), Align2::LEFT_TOP, "DAMAGE", display(12.5), a(ICE, 200));
    let dmg_col = if damage >= 5 { Color32::from_rgb(255, 118, 104) } else { Color32::WHITE };
    outlined_text(painter, Pos2::new(x1, r.top() + 3.0), Align2::RIGHT_TOP, &format!("{}/6", damage), display(25.0), dmg_col, o);

    // 6-pip damage bar
    let pip_rect = Rect::from_min_max(Pos2::new(x0, r.top() + 31.0), Pos2::new(x1, r.top() + 42.0));
    damage_pips(painter, pip_rect, damage, if left_side { RED_TEAM } else { BLUE_TEAM }, pulse);

    // divider
    painter.line_segment([Pos2::new(x0, r.top() + 48.0), Pos2::new(x1, r.top() + 48.0)], Stroke::new(1.0_f32, a(color, 100)));

    // compact 2-column resource readout (HAND, DECK, DROP)
    let cw = (x1 - x0) / 3.0;
    for (i, (k, v)) in [("HAND", hand), ("DECK", deck), ("DROP", drop)].iter().enumerate() {
        let cx = x0 + cw * (i as f32 + 0.5);
        painter.text(Pos2::new(cx, r.top() + 54.0), Align2::CENTER_TOP, *k, display(11.0), a(ICE, 175));
        outlined_text(painter, Pos2::new(cx, r.top() + 67.0), Align2::CENTER_TOP, &v.to_string(), display(19.0), Color32::WHITE, o);
        if i < 2 {
            let sx = x0 + cw * (i + 1) as f32;
            painter.line_segment([Pos2::new(sx, r.top() + 56.0), Pos2::new(sx, r.top() + 86.0)], Stroke::new(1.0_f32, a(ICE, 38)));
        }
    }

    if !extra.is_empty() {
        let pill = Rect::from_min_max(Pos2::new(x0, r.bottom() - 25.0), Pos2::new(x1, r.bottom() - 6.0));
        painter.add(Shape::convex_polygon(chamfer_rect_points(pill, 4.0), Color32::from_rgba_unmultiplied(4, 12, 20, 195), Stroke::new(1.0_f32, a(GOLD, 120))));
        painter.text(pill.center(), Align2::CENTER_CENTER, extra, display(12.5), GOLD);
    }
}

/// Phase stepper rail on the left (Stand / Draw / Ride / Main / Battle / End).
pub fn phase_ladder(painter: &Painter, top_left: Pos2, _turn: usize, phase: &str, color: Color32) {
    let current = match phase {
        "stand" => 0,
        "draw" => 1,
        "ride" => 2,
        "main" => 3,
        "battle" | "guard" | "drive" | "damage" | "close" => 4,
        "end" => 5,
        _ => 99,
    };
    let step_h = 20.0;
    let gap = 3.0;
    let w = 86.0;
    // vertical connector rail
    let rail_x = top_left.x + 11.0;
    painter.line_segment(
        [Pos2::new(rail_x, top_left.y + 8.0), Pos2::new(rail_x, top_left.y + 5.0 * (step_h + gap) + 10.0)],
        Stroke::new(2.0_f32, a(color, 85)),
    );
    for (i, name) in ["STAND", "DRAW", "RIDE", "MAIN", "BATTLE", "END"].iter().enumerate() {
        let y = top_left.y + i as f32 * (step_h + gap);
        let r = Rect::from_min_size(Pos2::new(top_left.x, y), Vec2::new(w, step_h));
        let on = i == current;
        let past = current < 99 && i < current;
        let fill = if on {
            a(color, 235)
        } else if past {
            Color32::from_rgba_unmultiplied(10, 26, 36, 175)
        } else {
            Color32::from_rgba_unmultiplied(6, 16, 26, 170)
        };
        let stroke = if on {
            Stroke::new(1.5_f32, Color32::WHITE)
        } else {
            Stroke::new(1.0_f32, a(color, if past { 125 } else { 70 }))
        };
        painter.add(Shape::convex_polygon(chevron_rect_points(r, 6.0), fill, stroke));
        let dot_col = if on { Color32::WHITE } else if past { a(color, 180) } else { a(ICE, 60) };
        painter.circle_filled(Pos2::new(rail_x, r.center().y), if on { 3.5 } else { 2.2 }, dot_col);
        painter.text(
            Pos2::new(r.left() + 21.0, r.center().y),
            Align2::LEFT_CENTER,
            *name,
            display(if on { 13.5 } else { 12.0 }),
            if on { Color32::WHITE } else if past { a(ICE, 185) } else { Color32::from_rgb(138, 164, 180) },
        );
    }
}

/// Centered octagonal Turn Dial nestled between the two player banners.
pub fn turn_dial(painter: &Painter, c: Pos2, r: f32, color: Color32, label: &str, value: &str, t: f32) {
    let outer = hex_points(c, r + 4.0, true);
    painter.add(Shape::convex_polygon(outer, Color32::from_rgba_unmultiplied(4, 14, 24, 238), Stroke::new(2.0_f32, a(color, 180))));
    painter.circle_filled(c, r - 2.0, Color32::from_rgba_unmultiplied(6, 20, 32, 240));
    painter.circle_stroke(c, r - 2.0, Stroke::new(2.4_f32, color));
    painter.circle_stroke(c, r - 7.0, Stroke::new(1.0_f32, a(ICE, 90)));
    // turning energy arc
    let seg: Vec<Pos2> = (0..=18).map(|i| {
        let ang = t * 1.4 + i as f32 / 18.0 * PI * 0.65;
        Pos2::new(c.x + (r + 1.0) * ang.cos(), c.y + (r + 1.0) * ang.sin())
    }).collect();
    painter.add(Shape::line(seg, Stroke::new(2.5_f32, a(Color32::WHITE, 215))));
    painter.text(Pos2::new(c.x, c.y - r * 0.36), Align2::CENTER_CENTER, label, display(r * 0.34), a(ICE, 220));
    outlined_text(painter, Pos2::new(c.x, c.y + r * 0.16), Align2::CENTER_CENTER, value, display(r * 0.7), Color32::WHITE, a(color, 255));
}

/// Sleek angled toggle chip for choices such as format and mode.
pub fn chevron_toggle(ui: &mut Ui, text: &str, selected: bool, accent: Color32) -> Response {
    let font = display(16.0);
    let w = ui.painter().layout_no_wrap(text.to_string(), font.clone(), Color32::WHITE).size().x + 38.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 33.0), Sense::click());
    let painter = ui.painter();
    let hov = resp.hovered();
    let cut = 11.0;
    if selected {
        painter.add(Shape::convex_polygon(chevron_rect_points(rect.expand(2.0), cut + 1.0), Color32::TRANSPARENT, Stroke::new(2.5_f32, a(accent, 90))));
        gradient_chevron_fill(painter, rect, cut, mix_rgb(accent, Color32::WHITE, 0.16, 232), mix_rgb(accent, Color32::BLACK, 0.3, 240));
    } else if hov {
        gradient_chevron_fill(painter, rect, cut, Color32::from_rgba_unmultiplied(24, 78, 98, 240), Color32::from_rgba_unmultiplied(10, 38, 52, 240));
    } else {
        gradient_chevron_fill(painter, rect, cut, Color32::from_rgba_unmultiplied(10, 36, 50, 224), Color32::from_rgba_unmultiplied(5, 20, 30, 232));
    }
    let stroke = if selected {
        Stroke::new(1.8_f32, Color32::WHITE)
    } else if hov {
        Stroke::new(1.4_f32, CYAN)
    } else {
        Stroke::new(1.1_f32, a(accent, 185))
    };
    painter.add(Shape::closed_line(chevron_rect_points(rect, cut), stroke));
    if selected {
        painter.line_segment(
            [Pos2::new(rect.left() + cut + 4.0, rect.bottom() - 3.5), Pos2::new(rect.right() - cut - 4.0, rect.bottom() - 3.5)],
            Stroke::new(2.0_f32, a(Color32::WHITE, 220)),
        );
    }
    painter.text(rect.center(), Align2::CENTER_CENTER, text, font, if selected { Color32::WHITE } else { Color32::from_rgb(202, 234, 244) });
    resp
}

/// Crisp Dear Days / CFO game title with rotating magic circle emblem behind it.
pub fn title(painter: &Painter, center: Pos2, t: f32) {
    let glow = (t * 2.2).sin() * 0.5 + 0.5;
    // rotating Vanguard circle emblem centered behind the logo
    v_emblem(painter, Pos2::new(center.x, center.y - 12.0), 76.0, CYAN, t, 0.34 + 0.1 * glow);
    // crisp angled wing lines flanking the divider bar
    let w = 290.0;
    let bar_y = center.y + 42.0;
    painter.line_segment([Pos2::new(center.x - w, bar_y), Pos2::new(center.x + w, bar_y)], Stroke::new(2.0_f32, a(CYAN, 185)));
    for side in [-1.0f32, 1.0] {
        let p0 = Pos2::new(center.x + side * w, bar_y);
        let p1 = Pos2::new(center.x + side * (w + 34.0), bar_y - 12.0);
        painter.line_segment([p0, p1], Stroke::new(2.0_f32, a(RED_TEAM, 200)));
        painter.circle_filled(Pos2::new(center.x + side * 6.0, bar_y), 2.5, ICE);
    }
    // subtle soft outer glow (centered, no horizontal ghosting)
    outlined_text(painter, Pos2::new(center.x, center.y - 52.0), Align2::CENTER_CENTER, "CARDFIGHT!!", display(32.0), Color32::from_rgb(255, 86, 78), Color32::from_rgb(42, 4, 8));
    // crisp title with subtle vertical sheen offset
    painter.text(center + Vec2::new(0.0, 2.0), Align2::CENTER_CENTER, "VANGUARD", display(78.0), a(CYAN, (48.0 + 30.0 * glow) as u8));
    outlined_text(painter, center, Align2::CENTER_CENTER, "VANGUARD", display(78.0), ICE, Color32::from_rgb(4, 34, 62));
}

/// Angled frame for a panel; returns the inner frame to put widgets in.
pub fn panel_frame() -> egui::Frame {
    egui::Frame::NONE
        .fill(PANEL_BG)
        .stroke(Stroke::new(1.5_f32, PANEL_BORDER))
        .corner_radius(6.0)
        .inner_margin(16.0)
}
