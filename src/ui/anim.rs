use egui::{Color32, Pos2, Rect, Stroke, Vec2};
use std::f32::consts::PI;

pub struct FlyingCard {
    pub card_id: String,
    pub image: String,
    pub from: Pos2,
    pub to: Pos2,
    pub face_up: bool,
    pub elapsed: f32,
    pub duration: f32,
}

pub struct AttackArrow {
    pub from: Pos2,
    pub to: Pos2,
    pub elapsed: f32,
    pub duration: f32,
}

pub struct FloatingText {
    pub pos: Pos2,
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

pub struct Particle {
    pub pos: Pos2,
    pub vel: Vec2,
    pub color: Color32,
    pub size: f32,
    pub elapsed: f32,
    pub duration: f32,
}

pub struct AnimManager {
    pub flying: Vec<FlyingCard>,
    pub arrows: Vec<AttackArrow>,
    pub popups: Vec<FloatingText>,
    pub banners: Vec<BannerAnim>,
    pub particles: Vec<Particle>,
    pub shake_time: f32,
    pub shake_intensity: f32,
    pub time: f32,
}

impl AnimManager {
    pub fn new() -> Self {
        AnimManager {
            flying: Vec::new(),
            arrows: Vec::new(),
            popups: Vec::new(),
            banners: Vec::new(),
            particles: Vec::new(),
            shake_time: 0.0,
            shake_intensity: 0.0,
            time: 0.0,
        }
    }

    pub fn update(&mut self, dt: f32) {
        self.time += dt;
        self.flying.retain_mut(|f| {
            f.elapsed += dt;
            f.elapsed < f.duration
        });
        self.arrows.retain_mut(|a| {
            a.elapsed += dt;
            a.elapsed < a.duration
        });
        self.popups.retain_mut(|p| {
            p.elapsed += dt;
            p.pos.y -= 48.0 * dt;
            p.elapsed < p.duration
        });
        self.banners.retain_mut(|b| {
            b.elapsed += dt;
            b.elapsed < b.duration
        });
        self.particles.retain_mut(|pt| {
            pt.elapsed += dt;
            pt.pos += pt.vel * dt;
            pt.vel *= 0.94;
            pt.elapsed < pt.duration
        });
        if self.shake_time > 0.0 {
            self.shake_time = (self.shake_time - dt).max(0.0);
        }
    }

    pub fn has_active(&self) -> bool {
        !self.flying.is_empty()
            || !self.arrows.is_empty()
            || !self.popups.is_empty()
            || !self.banners.is_empty()
            || !self.particles.is_empty()
            || self.shake_time > 0.0
    }

    pub fn shake_offset(&self) -> Vec2 {
        if self.shake_time <= 0.0 {
            return Vec2::ZERO;
        }
        let s = self.shake_intensity * (self.shake_time * 4.0).min(1.0);
        Vec2::new((self.time * 91.0).sin() * s, (self.time * 73.0).cos() * s)
    }

    pub fn spawn_flight(&mut self, card_id: String, image: String, from: Pos2, to: Pos2, face_up: bool) {
        if from.distance(to) < 8.0 {
            return;
        }
        self.flying.push(FlyingCard {
            card_id,
            image,
            from,
            to,
            face_up,
            elapsed: 0.0,
            duration: 0.34,
        });
    }

    pub fn spawn_attack_arrow(&mut self, from: Pos2, to: Pos2) {
        self.arrows.push(AttackArrow {
            from,
            to,
            elapsed: 0.0,
            duration: 0.72,
        });
    }

    pub fn spawn_popup(&mut self, pos: Pos2, text: String, rgb: [u8; 3]) {
        self.popups.push(FloatingText {
            pos,
            text,
            color: Color32::from_rgb(rgb[0], rgb[1], rgb[2]),
            elapsed: 0.0,
            duration: 1.15,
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
    }

    pub fn spawn_burst(&mut self, center: Pos2, rgb: [u8; 3], count: usize, speed: f32) {
        let color = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
        for i in 0..count {
            let angle = (i as f32 / count as f32) * 2.0 * PI + (self.time * 3.1).sin() * 0.2;
            let spd = speed * (0.55 + ((i * 37) % 10) as f32 * 0.09);
            self.particles.push(Particle {
                pos: center,
                vel: Vec2::new(angle.cos() * spd, angle.sin() * spd),
                color,
                size: 3.0 + (i % 4) as f32 * 1.4,
                elapsed: 0.0,
                duration: 0.55 + (i % 3) as f32 * 0.14,
            });
        }
    }

    pub fn trigger_shake(&mut self, intensity: f32, duration: f32) {
        self.shake_intensity = intensity;
        self.shake_time = duration;
    }

    pub fn paint_overlays(&self, painter: &egui::Painter, viewport: Rect, textures: &mut crate::ui::textures::TextureCache, ctx: &egui::Context) {
        // Particles
        for pt in &self.particles {
            let t = pt.elapsed / pt.duration;
            let alpha = ((1.0 - t) * 255.0) as u8;
            let col = Color32::from_rgba_unmultiplied(pt.color.r(), pt.color.g(), pt.color.b(), alpha);
            painter.circle_filled(pt.pos, pt.size * (1.0 - t * 0.5), col);
        }

        // Attack arrows
        for a in &self.arrows {
            let t = (a.elapsed / a.duration).clamp(0.0, 1.0);
            let prog = (t * 2.2).min(1.0);
            let ease = 1.0 - (1.0 - prog).powi(3);
            let tip = a.from + (a.to - a.from) * ease;
            let alpha = ((1.0 - (t - 0.55).max(0.0) / 0.45) * 255.0).clamp(0.0, 255.0) as u8;
            let glow = Color32::from_rgba_unmultiplied(255, 110, 40, alpha / 2);
            let core = Color32::from_rgba_unmultiplied(255, 225, 110, alpha);
            painter.line_segment([a.from, tip], Stroke::new(14.0, glow));
            painter.line_segment([a.from, tip], Stroke::new(5.0, core));
            let dir = (a.to - a.from).normalized();
            let perp = Vec2::new(-dir.y, dir.x);
            let p1 = tip - dir * 24.0 + perp * 14.0;
            let p2 = tip - dir * 24.0 - perp * 14.0;
            painter.add(egui::Shape::convex_polygon(vec![tip, p1, p2], core, Stroke::NONE));
        }

        // Flying cards with arc & flip illusion
        for f in &self.flying {
            let t = (f.elapsed / f.duration).clamp(0.0, 1.0);
            let ease = 1.0 - (1.0 - t).powi(3);
            let mut pos = f.from + (f.to - f.from) * ease;
            pos.y -= (t * PI).sin() * 44.0;
            let scale_x = ((t * PI - PI * 0.5).sin().abs()).max(0.18);
            let w = 68.0 * if t > 0.35 && t < 0.65 { scale_x } else { 1.0 };
            let h = 96.0;
            let rect = Rect::from_center_size(pos, Vec2::new(w, h));
            painter.rect_filled(rect.translate(Vec2::new(4.0, 8.0)), 6.0, Color32::from_black_alpha(120));
            let tex = if f.face_up {
                textures.get_or_load(ctx, &f.card_id, &f.image)
            } else {
                textures.get_back(ctx)
            };
            if let Some(th) = tex {
                painter.image(th.id(), rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
            } else {
                painter.rect_filled(rect, 6.0, Color32::from_rgb(40, 58, 92));
            }
            painter.rect_stroke(rect, 6.0, Stroke::new(2.0, Color32::from_rgb(255, 220, 120)), egui::StrokeKind::Inside);
        }

        // Floating power / crit popups
        for p in &self.popups {
            let t = p.elapsed / p.duration;
            let alpha = ((1.0 - t.powi(2)) * 255.0).clamp(0.0, 255.0) as u8;
            let col = Color32::from_rgba_unmultiplied(p.color.r(), p.color.g(), p.color.b(), alpha);
            let shadow = Color32::from_rgba_unmultiplied(0, 0, 0, alpha);
            let font = egui::FontId::proportional(24.0);
            painter.text(p.pos + Vec2::new(2.0, 2.0), egui::Align2::CENTER_CENTER, &p.text, font.clone(), shadow);
            painter.text(p.pos, egui::Align2::CENTER_CENTER, &p.text, font, col);
        }

        // Cut-in Banner
        for b in &self.banners {
            let t = (b.elapsed / b.duration).clamp(0.0, 1.0);
            let enter = (t / 0.14).min(1.0);
            let exit = ((1.0 - t) / 0.18).min(1.0);
            let alpha = (enter.min(exit) * 240.0) as u8;
            let band_h = 92.0 * enter.min(1.0);
            let cy = viewport.center().y - 30.0;
            let band = Rect::from_center_size(Pos2::new(viewport.center().x, cy), Vec2::new(viewport.width(), band_h));
            painter.rect_filled(band, 0.0, Color32::from_rgba_unmultiplied(10, 14, 26, (alpha as f32 * 0.88) as u8));
            let line_col = Color32::from_rgba_unmultiplied(b.color.r(), b.color.g(), b.color.b(), alpha);
            painter.line_segment([band.left_top(), band.right_top()], Stroke::new(3.0, line_col));
            painter.line_segment([band.left_bottom(), band.right_bottom()], Stroke::new(3.0, line_col));
            if enter > 0.35 {
                let slide = (1.0 - enter) * 140.0;
                painter.text(
                    Pos2::new(viewport.center().x + slide, cy - 12.0),
                    egui::Align2::CENTER_CENTER,
                    &b.title,
                    egui::FontId::proportional(34.0),
                    line_col,
                );
                painter.text(
                    Pos2::new(viewport.center().x - slide * 0.5, cy + 22.0),
                    egui::Align2::CENTER_CENTER,
                    &b.subtitle,
                    egui::FontId::proportional(16.0),
                    Color32::from_rgba_unmultiplied(235, 240, 255, alpha),
                );
            }
        }
    }
}
