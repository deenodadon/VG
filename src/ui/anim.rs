use crate::ui::render3d::{draw_card_slab_3d, draw_holo_ring_3d, Camera3D, Vec3};
use crate::ui::textures::TextureCache;
use egui::{Color32, Painter, Pos2, Rect, Stroke, Vec2};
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
            duration: 0.78,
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
            let col = Color32::from_rgba_unmultiplied(sw.color.r(), sw.color.g(), sw.color.b(), alpha);
            draw_holo_ring_3d(painter, cam, Vec3::new(sw.center.x, 0.04, sw.center.z), r, t * 2.0, 32, 4.0 * (1.0 - t * 0.6), col, false);
        }

        // attack arrows are drawn by the board from the battle state (chevrons)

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
                let col = Color32::from_rgba_unmultiplied(pt.color.r(), pt.color.g(), pt.color.b(), alpha);
                painter.circle_filled(sp, pt.size * (1.0 - t * 0.4), col);
            }
        }

        // 3D Floating Power / Crit Popups
        for p in &self.popups {
            let t = (p.elapsed / p.duration).clamp(0.0, 1.0);
            if let Some((sp, _)) = cam.project(p.world_pos) {
                let alpha = ((1.0 - t.powi(2)) * 255.0).clamp(0.0, 255.0) as u8;
                let col = Color32::from_rgba_unmultiplied(p.color.r(), p.color.g(), p.color.b(), alpha);
                let shadow = Color32::from_rgba_unmultiplied(0, 0, 0, alpha);
                let font = egui::FontId::proportional(24.0);
                painter.text(sp + Vec2::new(2.0, 2.0), egui::Align2::CENTER_CENTER, &p.text, font.clone(), shadow);
                painter.text(sp, egui::Align2::CENTER_CENTER, &p.text, font, col);
            }
        }
    }

    pub fn paint_banners(&self, painter: &Painter, viewport: Rect) {
        for b in &self.banners {
            let t = (b.elapsed / b.duration).clamp(0.0, 1.0);
            let enter = (t / 0.14).min(1.0);
            let exit = ((1.0 - t) / 0.18).min(1.0);
            let alpha = (enter.min(exit) * 245.0) as u8;
            let band_h = 104.0 * enter.min(1.0);
            let cy = viewport.center().y - 38.0;
            let band = Rect::from_center_size(Pos2::new(viewport.center().x, cy), Vec2::new(viewport.width() + 40.0, band_h));
            let fill = Color32::from_rgba_unmultiplied(3, 20, 28, (alpha as f32 * 0.88) as u8);
            painter.add(egui::Shape::convex_polygon(crate::ui::theme::chevron_rect_points(band, 30.0), fill, Stroke::NONE));
            let line_col = Color32::from_rgba_unmultiplied(b.color.r(), b.color.g(), b.color.b(), alpha);
            let ice = Color32::from_rgba_unmultiplied(225, 248, 255, alpha);
            for (y, w) in [(band.top(), 3.0f32), (band.bottom(), 3.0)] {
                painter.line_segment([Pos2::new(band.left(), y), Pos2::new(band.right(), y)], Stroke::new(w, line_col));
            }
            painter.line_segment([Pos2::new(band.left(), band.top() + 6.0), Pos2::new(band.right(), band.top() + 6.0)], Stroke::new(1.0_f32, ice.linear_multiply(0.4)));
            painter.line_segment([Pos2::new(band.left(), band.bottom() - 6.0), Pos2::new(band.right(), band.bottom() - 6.0)], Stroke::new(1.0_f32, ice.linear_multiply(0.4)));
            if enter > 0.3 {
                let slide = (1.0 - enter) * 160.0;
                let outline = Color32::from_rgba_unmultiplied(0, 0, 0, alpha);
                crate::ui::theme::outlined_text(
                    painter,
                    Pos2::new(viewport.center().x + slide, cy - 12.0),
                    egui::Align2::CENTER_CENTER,
                    &b.title,
                    crate::ui::theme::display(50.0),
                    line_col,
                    outline,
                );
                painter.text(
                    Pos2::new(viewport.center().x - slide * 0.5, cy + 30.0),
                    egui::Align2::CENTER_CENTER,
                    &b.subtitle,
                    crate::ui::theme::display(20.0),
                    ice,
                );
            }
        }
    }
}
