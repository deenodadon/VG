use crate::ui::render3d::{draw_card_slab_3d, draw_holo_ring_3d, Camera3D, Vec3};
use crate::ui::textures::TextureCache;
use crate::ui::theme;
use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, Vec2};
use std::f32::consts::PI;

pub struct FlyingCard3D {
    pub card_id: String,
    pub image: String,
    pub from: Vec3,
    pub to: Vec3,
    pub face_up: bool,
    pub elapsed: f32,
    pub duration: f32,
}

pub struct AttackBeam3D {
    pub from: Vec3,
    pub to: Vec3,
    pub elapsed: f32,
    pub duration: f32,
}

pub struct Shockwave3D {
    pub center: Vec3,
    pub color: Color32,
    pub max_radius: f32,
    pub elapsed: f32,
    pub duration: f32,
}

pub struct FloatingText3D {
    pub world_pos: Vec3,
    pub text: String,
    pub color: Color32,
    pub elapsed: f32,
    pub duration: f32,
}

pub struct BannerAnim {
    pub title: String,
    pub subtitle: String,
    pub color: Color32,
    pub elapsed: f32,
    pub duration: f32,
}

pub struct Particle3D {
    pub pos: Vec3,
    pub vel: Vec3,
    pub color: Color32,
    pub size: f32,
    pub elapsed: f32,
    pub duration: f32,
}

pub struct AnimManager {
    pub flying: Vec<FlyingCard3D>,
    pub beams: Vec<AttackBeam3D>,
    pub shockwaves: Vec<Shockwave3D>,
    pub popups: Vec<FloatingText3D>,
    pub banners: Vec<BannerAnim>,
    pub particles: Vec<Particle3D>,
    pub shake_time: f32,
    pub shake_intensity: f32,
    pub zoom_punch: f32,
    pub time: f32,
}

impl AnimManager {
    pub fn new() -> Self {
        AnimManager {
            flying: Vec::new(),
            beams: Vec::new(),
            shockwaves: Vec::new(),
            popups: Vec::new(),
            banners: Vec::new(),
            particles: Vec::new(),
            shake_time: 0.0,
            shake_intensity: 0.0,
            zoom_punch: 0.0,
            time: 0.0,
        }
    }

    pub fn update(&mut self, dt: f32) {
        self.time += dt;
        self.flying.retain_mut(|f| {
            f.elapsed += dt;
            f.elapsed < f.duration
        });
        self.beams.retain_mut(|b| {
            b.elapsed += dt;
            b.elapsed < b.duration
        });
        self.shockwaves.retain_mut(|s| {
            s.elapsed += dt;
            s.elapsed < s.duration
        });
        self.popups.retain_mut(|p| {
            p.elapsed += dt;
            p.world_pos.y += 1.65 * dt;
            p.elapsed < p.duration
        });
        self.banners.retain_mut(|b| {
            b.elapsed += dt;
            b.elapsed < b.duration
        });
        self.particles.retain_mut(|pt| {
            pt.elapsed += dt;
            pt.pos = pt.pos.add(pt.vel.mul(dt));
            pt.vel = pt.vel.mul(0.95);
            pt.vel.y -= 3.2 * dt; // subtle gravity
            pt.elapsed < pt.duration
        });
        if self.shake_time > 0.0 {
            self.shake_time = (self.shake_time - dt).max(0.0);
        }
        self.zoom_punch *= 0.90f32.powf(dt * 60.0);
    }

    #[allow(dead_code)]
    pub fn has_active(&self) -> bool {
        !self.flying.is_empty()
            || !self.beams.is_empty()
            || !self.shockwaves.is_empty()
            || !self.popups.is_empty()
            || !self.banners.is_empty()
            || !self.particles.is_empty()
            || self.shake_time > 0.0
            || self.zoom_punch > 0.01
    }

    pub fn shake_offset(&self) -> Vec2 {
        if self.shake_time <= 0.0 {
            return Vec2::ZERO;
        }
        let s = self.shake_intensity * (self.shake_time * 4.0).min(1.0);
        Vec2::new((self.time * 91.0).sin() * s, (self.time * 73.0).cos() * s)
    }

    pub fn spawn_flight(&mut self, card_id: String, image: String, from: Vec3, to: Vec3, face_up: bool) {
        if from.sub(to).len() < 0.25 {
            return;
        }
        self.flying.push(FlyingCard3D {
            card_id,
            image,
            from,
            to,
            face_up,
            elapsed: 0.0,
            duration: 0.42,
        });
    }

    pub fn spawn_attack_beam(&mut self, from: Vec3, to: Vec3) {
        self.beams.push(AttackBeam3D {
            from,
            to,
            elapsed: 0.0,
            duration: 0.62,
        });
        self.zoom_punch = (self.zoom_punch + 0.55).min(1.1);
    }

    pub fn spawn_shockwave(&mut self, center: Vec3, rgb: [u8; 3], max_radius: f32, duration: f32) {
        self.shockwaves.push(Shockwave3D {
            center,
            color: Color32::from_rgb(rgb[0], rgb[1], rgb[2]),
            max_radius,
            elapsed: 0.0,
            duration,
        });
    }

    pub fn spawn_popup(&mut self, world_pos: Vec3, text: String, rgb: [u8; 3]) {
        self.popups.push(FloatingText3D {
            world_pos,
            text,
            color: Color32::from_rgb(rgb[0], rgb[1], rgb[2]),
            elapsed: 0.0,
            duration: 1.25,
        });
    }

    pub fn spawn_banner(&mut self, title: String, subtitle: String, rgb: [u8; 3], duration: f32) {
        self.banners.clear();
        self.banners.push(BannerAnim {
            title,
            subtitle,
            color: Color32::from_rgb(rgb[0], rgb[1], rgb[2]),
            elapsed: 0.0,
            duration,
        });
        self.zoom_punch = (self.zoom_punch + 0.8).min(1.3);
    }

    pub fn spawn_burst(&mut self, center: Vec3, rgb: [u8; 3], count: usize, speed: f32) {
        let color = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
        for i in 0..count {
            let theta = (i as f32 / count as f32) * 2.0 * PI + (self.time * 3.7).sin() * 0.25;
            let spd = speed * (0.5 + ((i * 37) % 10) as f32 * 0.09);
            let up = 2.0 + ((i * 19) % 7) as f32 * 0.55;
            self.particles.push(Particle3D {
                pos: Vec3::new(center.x, center.y + 0.25, center.z),
                vel: Vec3::new(theta.cos() * spd, up, theta.sin() * spd),
                color,
                size: 3.5 + (i % 4) as f32 * 1.4,
                elapsed: 0.0,
                duration: 0.65 + (i % 3) as f32 * 0.16,
            });
        }
    }

    pub fn trigger_shake(&mut self, intensity: f32, duration: f32) {
        self.shake_intensity = intensity;
        self.shake_time = duration;
    }

    pub fn paint_3d_effects(
        &self,
        painter: &Painter,
        cam: &Camera3D,
        textures: &mut TextureCache,
        ctx: &egui::Context,
    ) {
        // 3D Shockwave rings on the arena floor
        for sw in &self.shockwaves {
            let t = (sw.elapsed / sw.duration).clamp(0.0, 1.0);
            let ease = 1.0 - (1.0 - t).powi(3);
            let r = 0.35 + sw.max_radius * ease;
            let alpha = ((1.0 - t) * 235.0) as u8;
            let col = theme::a(sw.color, alpha);
            draw_holo_ring_3d(painter, cam, Vec3::new(sw.center.x, 0.04, sw.center.z), r, t * 2.0, 32, 4.0 * (1.0 - t * 0.6), col, false);
        }

        // Dynamic Dear Days-style attack lance beam & impact cross-slash
        for b in &self.beams {
            let t = (b.elapsed / b.duration).clamp(0.0, 1.0);
            let head_t = (t * 2.4).min(1.0);
            let tail_t = ((t - 0.16).max(0.0) * 1.65).min(1.0);
            let ease = |x: f32| 1.0 - (1.0 - x).powi(2);
            let p_tail = b.from.lerp(b.to, ease(tail_t));
            let p_head = b.from.lerp(b.to, ease(head_t));
            let lift = |u: f32| 0.55 + (u * PI).sin() * 0.7;
            let a3 = Vec3::new(p_tail.x, lift(ease(tail_t)), p_tail.z);
            let b3 = Vec3::new(p_head.x, lift(ease(head_t)), p_head.z);
            if let (Some((s0, _)), Some((s1, _))) = (cam.project(a3), cam.project(b3)) {
                let fade = (1.0 - t).clamp(0.0, 1.0);
                painter.line_segment([s0, s1], Stroke::new(14.0 * fade, Color32::from_rgba_unmultiplied(255, 110, 40, (fade * 120.0) as u8)));
                painter.line_segment([s0, s1], Stroke::new(6.0 * fade, Color32::from_rgba_unmultiplied(255, 220, 100, (fade * 220.0) as u8)));
                painter.line_segment([s0, s1], Stroke::new(2.2 * fade, Color32::from_white_alpha((fade * 255.0) as u8)));
            }
            // crisp X impact flash when the lance arrives
            if head_t >= 0.85 {
                let it = ((t - 0.32).max(0.0) / 0.3).clamp(0.0, 1.0);
                let flash = (1.0 - it) * 240.0;
                if let Some((sp, _)) = cam.project(Vec3::new(b.to.x, 0.7, b.to.z)) {
                    let len = 26.0 + it * 42.0;
                    for (dx, dy) in [(1.0, 0.65), (-1.0, 0.65)] {
                        let d = Vec2::new(dx * len, dy * len);
                        painter.line_segment([sp - d, sp + d], Stroke::new(6.0 * (1.0 - it), Color32::from_rgba_unmultiplied(255, 160, 50, (flash * 0.7) as u8)));
                        painter.line_segment([sp - d, sp + d], Stroke::new(2.5 * (1.0 - it), Color32::from_white_alpha(flash as u8)));
                    }
                }
            }
        }

        // 3D Flying Cards with smooth arc & flip
        for f in &self.flying {
            let t = (f.elapsed / f.duration).clamp(0.0, 1.0);
            let ease = 1.0 - (1.0 - t).powi(3);
            let mut pos = f.from.lerp(f.to, ease);
            pos.y += 0.45 + (t * PI).sin() * 3.1;
            let flip = (1.0 - t) * PI * if f.face_up { 1.0 } else { 0.0 };
            let tilt_x = -0.35 * (t * PI).sin();
            let tex = if f.face_up && flip < PI * 0.5 {
                textures.card(ctx, &f.card_id, &f.image)
            } else {
                textures.get_back(ctx)
            };
            draw_card_slab_3d(
                painter,
                cam,
                pos,
                1.35,
                1.92,
                0.05,
                0.0,
                tilt_x,
                flip,
                tex.map(|x| x.id()),
                Color32::from_rgb(200, 165, 80),
                Color32::from_rgb(255, 225, 110),
                Color32::WHITE,
                true,
            );
        }

        // 3D Particles
        for pt in &self.particles {
            let t = (pt.elapsed / pt.duration).clamp(0.0, 1.0);
            if let Some((sp, _)) = cam.project(pt.pos) {
                let alpha = ((1.0 - t) * 255.0) as u8;
                let col = theme::a(pt.color, alpha);
                painter.circle_filled(sp, pt.size * (1.0 - t * 0.4), col);
                painter.circle_filled(sp, pt.size * 0.45 * (1.0 - t * 0.4), Color32::from_white_alpha((alpha as f32 * 0.6) as u8));
            }
        }

        // 3D Floating Power / Crit Popups with crisp display font and elastic pop-in
        for p in &self.popups {
            let t = (p.elapsed / p.duration).clamp(0.0, 1.0);
            if let Some((sp, _)) = cam.project(p.world_pos) {
                let pop = if t < 0.14 { 0.75 + (t / 0.14) * 0.4 } else { (1.15 - (t - 0.14) * 0.2).max(0.95) };
                let alpha = ((1.0 - t.powi(2)) * 255.0).clamp(0.0, 255.0) as u8;
                let col = theme::a(p.color, alpha);
                let shadow = Color32::from_rgba_unmultiplied(0, 0, 0, alpha);
                theme::outlined_text(painter, sp, egui::Align2::CENTER_CENTER, &p.text, theme::display(24.0 * pop), col, shadow);
            }
        }
    }

    /// Dear Days / CFO style dramatic cut-in banners with speed lines and beveled borders.
    pub fn paint_banners(&self, painter: &Painter, viewport: Rect) {
        for b in &self.banners {
            let t = (b.elapsed / b.duration).clamp(0.0, 1.0);
            let enter = (t / 0.14).min(1.0);
            let exit = ((1.0 - t) / 0.18).min(1.0);
            let alpha_f = enter.min(exit);
            let alpha = (alpha_f * 248.0) as u8;
            let band_h = 108.0 * (1.0 - (1.0 - enter).powi(3));
            let cy = viewport.center().y - 34.0;
            let band = Rect::from_center_size(Pos2::new(viewport.center().x, cy), Vec2::new(viewport.width() + 50.0, band_h));

            // dark translucent full-width slash band
            let fill = Color32::from_rgba_unmultiplied(3, 14, 24, (alpha as f32 * 0.9) as u8);
            painter.add(Shape::convex_polygon(theme::chevron_rect_points(band, 30.0), fill, Stroke::NONE));

            // subtle diagonal speed-line streaks across the banner
            let streak_col = theme::a(b.color, (alpha_f * 55.0) as u8);
            for i in 0..8 {
                let offset = ((t * 420.0 + i as f32 * 185.0).rem_euclid(viewport.width() + 260.0)) - 130.0;
                let x = viewport.left() + offset;
                let p0 = Pos2::new(x, band.bottom());
                let p1 = Pos2::new(x + band_h * 0.85, band.top());
                painter.line_segment([p0, p1], Stroke::new(if i % 2 == 0 { 16.0_f32 } else { 6.0_f32 }, streak_col));
            }

            let line_col = theme::a(b.color, alpha);
            let ice = theme::a(theme::ICE, alpha);
            // glowing edge rails
            for y in [band.top(), band.bottom()] {
                painter.line_segment([Pos2::new(band.left(), y), Pos2::new(band.right(), y)], Stroke::new(7.0_f32, theme::a(b.color, (alpha_f * 65.0) as u8)));
                painter.line_segment([Pos2::new(band.left(), y), Pos2::new(band.right(), y)], Stroke::new(2.8_f32, line_col));
            }
            painter.line_segment([Pos2::new(band.left(), band.top() + 6.0), Pos2::new(band.right(), band.top() + 6.0)], Stroke::new(1.0_f32, theme::a(theme::ICE, (alpha_f * 130.0) as u8)));
            painter.line_segment([Pos2::new(band.left(), band.bottom() - 6.0), Pos2::new(band.right(), band.bottom() - 6.0)], Stroke::new(1.0_f32, theme::a(theme::ICE, (alpha_f * 130.0) as u8)));

            if enter > 0.25 {
                let slide = (1.0 - enter).powi(2) * 180.0;
                let outline = Color32::from_rgba_unmultiplied(0, 0, 0, alpha);
                theme::outlined_text(
                    painter,
                    Pos2::new(viewport.center().x + slide, cy - 11.0),
                    egui::Align2::CENTER_CENTER,
                    &b.title,
                    theme::display(52.0),
                    line_col,
                    outline,
                );
                if !b.subtitle.is_empty() {
                    painter.text(
                        Pos2::new(viewport.center().x - slide * 0.5, cy + 31.0),
                        egui::Align2::CENTER_CENTER,
                        &b.subtitle,
                        theme::display(20.0),
                        ice,
                    );
                }
            }
        }
    }
}
