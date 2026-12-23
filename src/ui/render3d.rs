use egui::{Color32, Mesh, Painter, Pos2, Rect, Shape, Stroke, TextureId, Vec2};
use std::f32::consts::PI;

#[derive(Debug, Clone, Copy)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Vec3 { x, y, z }
    }
    pub fn add(self, o: Vec3) -> Vec3 {
        Vec3::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }
    pub fn sub(self, o: Vec3) -> Vec3 {
        Vec3::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }
    pub fn mul(self, s: f32) -> Vec3 {
        Vec3::new(self.x * s, self.y * s, self.z * s)
    }
    pub fn dot(self, o: Vec3) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }
    pub fn cross(self, o: Vec3) -> Vec3 {
        Vec3::new(
            self.y * o.z - self.z * o.y,
            self.z * o.x - self.x * o.z,
            self.x * o.y - self.y * o.x,
        )
    }
    pub fn len(self) -> f32 {
        self.dot(self).sqrt()
    }
    pub fn norm(self) -> Vec3 {
        let l = self.len().max(1e-6);
        self.mul(1.0 / l)
    }
    pub fn lerp(self, o: Vec3, t: f32) -> Vec3 {
        Vec3::new(
            self.x + (o.x - self.x) * t,
            self.y + (o.y - self.y) * t,
            self.z + (o.z - self.z) * t,
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CameraPreset {
    Arena3D,
    Dramatic,
    Tactical,
}

impl CameraPreset {
    pub fn label(self) -> &'static str {
        match self {
            CameraPreset::Arena3D => "3D Arena",
            CameraPreset::Dramatic => "Dramatic",
            CameraPreset::Tactical => "Tactical",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Camera3D {
    pub pos: Vec3,
    pub target: Vec3,
    pub up: Vec3,
    pub fov_y_rad: f32,
    pub viewport: Rect,
}

impl Camera3D {
    pub fn from_preset(viewport: Rect, preset: CameraPreset, yaw_offset: f32, zoom_punch: f32, shake: Vec2) -> Self {
        let (base_pos, base_tgt, fov_deg) = match preset {
            CameraPreset::Arena3D => (Vec3::new(0.0, 9.8, 12.2), Vec3::new(0.0, -0.4, -0.3), 42.0),
            CameraPreset::Dramatic => (Vec3::new(0.0, 7.6, 11.4), Vec3::new(0.0, 0.2, -0.8), 46.0),
            CameraPreset::Tactical => (Vec3::new(0.0, 14.5, 6.2), Vec3::new(0.0, -0.2, 0.1), 38.0),
        };
        let r = (base_pos.x * base_pos.x + base_pos.z * base_pos.z).sqrt();
        let px = r * yaw_offset.sin() + shake.x * 0.018;
        let pz = r * yaw_offset.cos();
        let py = (base_pos.y - zoom_punch * 1.4) + shake.y * 0.018;
        let p = Vec3::new(px, py.max(3.5), pz - zoom_punch * 1.2);
        Camera3D {
            pos: p,
            target: base_tgt,
            up: Vec3::new(0.0, 1.0, 0.0),
            fov_y_rad: fov_deg * PI / 180.0,
            viewport,
        }
    }

    pub fn basis(&self) -> (Vec3, Vec3, Vec3) {
        let fwd = self.target.sub(self.pos).norm();
        let right = fwd.cross(self.up).norm();
        let cam_up = right.cross(fwd).norm();
        (right, cam_up, fwd)
    }

    /// Project a 3D world point to 2D screen space + depth (z_cam).
    pub fn project(&self, p: Vec3) -> Option<(Pos2, f32)> {
        let (right, cam_up, fwd) = self.basis();
        let rel = p.sub(self.pos);
        let z_cam = rel.dot(fwd);
        if z_cam < 0.25 {
            return None;
        }
        let x_cam = rel.dot(right);
        let y_cam = rel.dot(cam_up);
        let f = 1.0 / (self.fov_y_rad * 0.5).tan();
        let half_h = self.viewport.height() * 0.5;
        let sx = self.viewport.center().x + (x_cam * f / z_cam) * half_h;
        let sy = self.viewport.center().y - (y_cam * f / z_cam) * half_h;
        Some((Pos2::new(sx, sy), z_cam))
    }

    pub fn project_quad(&self, corners: [Vec3; 4]) -> Option<[Pos2; 4]> {
        let p0 = self.project(corners[0])?.0;
        let p1 = self.project(corners[1])?.0;
        let p2 = self.project(corners[2])?.0;
        let p3 = self.project(corners[3])?.0;
        Some([p0, p1, p2, p3])
    }
}

/// Compute the 4 world-space corners of a card centered at `center` with
/// width `w`, height `h`, yaw around Y (`rest_angle`), pitch around X (`tilt_x`),
/// and roll/flip around local Z/Y (`flip_rad`).
pub fn card_corners(center: Vec3, w: f32, h: f32, yaw_rad: f32, tilt_x: f32, flip_rad: f32) -> ([Vec3; 4], Vec3) {
    let hw = w * 0.5;
    let hh = h * 0.5;
    // Local card lies in XZ plane facing +Y (top = -Z, bottom = +Z)
    let local = [
        Vec3::new(-hw, 0.0, -hh), // TL
        Vec3::new(hw, 0.0, -hh),  // TR
        Vec3::new(hw, 0.0, hh),   // BR
        Vec3::new(-hw, 0.0, hh),  // BL
    ];

    let rot = |v: Vec3| -> Vec3 {
        // Flip around local Z axis (card roll)
        let (sf, cf) = flip_rad.sin_cos();
        let v1 = Vec3::new(v.x * cf - v.y * sf, v.x * sf + v.y * cf, v.z);
        // Pitch around X axis (lift toward camera)
        let (st, ct) = tilt_x.sin_cos();
        let v2 = Vec3::new(v1.x, v1.y * ct - v1.z * st, v1.y * st + v1.z * ct);
        // Yaw around Y axis (rest / player facing)
        let (sy, cy) = yaw_rad.sin_cos();
        Vec3::new(v2.x * cy + v2.z * sy, v2.y, -v2.x * sy + v2.z * cy)
    };

    let n = rot(Vec3::new(0.0, 1.0, 0.0)).norm();
    let corners = [
        center.add(rot(local[0])),
        center.add(rot(local[1])),
        center.add(rot(local[2])),
        center.add(rot(local[3])),
    ];
    (corners, n)
}

/// Draw a subdivided perspective-correct textured quad (4×4 grid removes affine warping!).
pub fn draw_textured_quad_3d(
    painter: &Painter,
    cam: &Camera3D,
    corners: [Vec3; 4],
    tex_id: TextureId,
    tint: Color32,
) {
    let subs = 4usize;
    let mut mesh = Mesh::with_texture(tex_id);

    let bilerp = |u: f32, v: f32| -> Vec3 {
        let top = corners[0].lerp(corners[1], u);
        let bot = corners[3].lerp(corners[2], u);
        top.lerp(bot, v)
    };

    let stride = subs + 1;
    let mut ok = true;
    for iv in 0..=subs {
        let v = iv as f32 / subs as f32;
        for iu in 0..=subs {
            let u = iu as f32 / subs as f32;
            let wp = bilerp(u, v);
            if let Some((sp, _)) = cam.project(wp) {
                mesh.vertices.push(egui::epaint::Vertex {
                    pos: sp,
                    uv: Pos2::new(u, v),
                    color: tint,
                });
            } else {
                ok = false;
                break;
            }
        }
        if !ok {
            break;
        }
    }
    if !ok {
        return;
    }
    for iv in 0..subs {
        for iu in 0..subs {
            let i0 = (iv * stride + iu) as u32;
            let i1 = i0 + 1;
            let i2 = i0 + stride as u32 + 1;
            let i3 = i0 + stride as u32;
            mesh.indices.extend_from_slice(&[i0, i1, i2, i0, i2, i3]);
        }
    }
    painter.add(Shape::mesh(mesh));
}

/// Draw a solid colored 3D quad.
pub fn draw_quad_3d(painter: &Painter, cam: &Camera3D, corners: [Vec3; 4], fill: Color32, stroke: Stroke) {
    if let Some(pts) = cam.project_quad(corners) {
        painter.add(Shape::convex_polygon(pts.to_vec(), fill, stroke));
    }
}

/// Draw a 3D extruded card slab (shadow + metallic side edges + top face texture + border).
#[allow(clippy::too_many_arguments)]
pub fn draw_card_slab_3d(
    painter: &Painter,
    cam: &Camera3D,
    center: Vec3,
    w: f32,
    h: f32,
    thickness: f32,
    yaw_rad: f32,
    tilt_x: f32,
    flip_rad: f32,
    tex_id: Option<TextureId>,
    edge_col: Color32,
    border_col: Color32,
    tint: Color32,
    draw_shadow: bool,
) -> Option<[Pos2; 4]> {
    let (top_c, normal) = card_corners(center, w, h, yaw_rad, tilt_x, flip_rad);
    let offset = normal.mul(-thickness);
    let bot_c = [
        top_c[0].add(offset),
        top_c[1].add(offset),
        top_c[2].add(offset),
        top_c[3].add(offset),
    ];

    // Soft cast shadow projected onto y = 0.01
    if draw_shadow {
        let lift = center.y.max(0.0);
        let shadow_off = Vec3::new(0.10 + lift * 0.14, 0.0, 0.12 + lift * 0.16);
        let sh = [
            Vec3::new(top_c[0].x + shadow_off.x, 0.015, top_c[0].z + shadow_off.z),
            Vec3::new(top_c[1].x + shadow_off.x, 0.015, top_c[1].z + shadow_off.z),
            Vec3::new(top_c[2].x + shadow_off.x, 0.015, top_c[2].z + shadow_off.z),
            Vec3::new(top_c[3].x + shadow_off.x, 0.015, top_c[3].z + shadow_off.z),
        ];
        let sa = (135.0 - lift * 22.0).clamp(35.0, 135.0) as u8;
        draw_quad_3d(painter, cam, sh, Color32::from_black_alpha(sa), Stroke::NONE);
    }

    // Extruded thickness sides
    if thickness > 0.005 {
        let side_shade = [0.75, 0.85, 0.55, 0.65];
        for i in 0..4 {
            let j = (i + 1) % 4;
            let s = side_shade[i];
            let col = Color32::from_rgb(
                (edge_col.r() as f32 * s) as u8,
                (edge_col.g() as f32 * s) as u8,
                (edge_col.b() as f32 * s) as u8,
            );
            draw_quad_3d(painter, cam, [top_c[i], top_c[j], bot_c[j], bot_c[i]], col, Stroke::NONE);
        }
    }

    // Top face
    if let Some(tid) = tex_id {
        draw_textured_quad_3d(painter, cam, top_c, tid, tint);
    } else {
        draw_quad_3d(painter, cam, top_c, Color32::from_rgb(36, 52, 86), Stroke::NONE);
    }

    // Crisp glowing rim
    let pts = cam.project_quad(top_c)?;
    painter.add(Shape::closed_line(pts.to_vec(), Stroke::new(2.0_f32, border_col)));
    Some(pts)
}

/// Draw a rotating segmented 3D holographic Vanguard/Magic circle on the XZ plane.
#[allow(clippy::too_many_arguments)]
pub fn draw_holo_ring_3d(
    painter: &Painter,
    cam: &Camera3D,
    center: Vec3,
    radius: f32,
    rot_rad: f32,
    segments: usize,
    stroke_w: f32,
    color: Color32,
    dashed: bool,
) {
    let mut pts = Vec::with_capacity(segments + 1);
    for i in 0..=segments {
        let a = rot_rad + (i as f32 / segments as f32) * 2.0 * PI;
        let wp = Vec3::new(center.x + a.cos() * radius, center.y, center.z + a.sin() * radius);
        if let Some((sp, _)) = cam.project(wp) {
            pts.push(sp);
        }
    }
    if pts.len() < 3 {
        return;
    }
    if dashed {
        for i in (0..pts.len() - 1).step_by(2) {
            painter.line_segment([pts[i], pts[i + 1]], Stroke::new(stroke_w, color));
        }
    } else {
        painter.add(Shape::closed_line(pts, Stroke::new(stroke_w, color)));
    }
}

/// Draw a 3D vertical beam / summon light pillar around a circle.
pub fn draw_light_pillar_3d(
    painter: &Painter,
    cam: &Camera3D,
    center: Vec3,
    radius: f32,
    height: f32,
    color: Color32,
    alpha_base: u8,
) {
    let segs = 12usize;
    for i in 0..segs {
        let a0 = (i as f32 / segs as f32) * 2.0 * PI;
        let a1 = ((i + 1) as f32 / segs as f32) * 2.0 * PI;
        let p0 = Vec3::new(center.x + a0.cos() * radius, center.y, center.z + a0.sin() * radius);
        let p1 = Vec3::new(center.x + a1.cos() * radius, center.y, center.z + a1.sin() * radius);
        let p2 = Vec3::new(p1.x, center.y + height, p1.z);
        let p3 = Vec3::new(p0.x, center.y + height, p0.z);
        let (Some((s0, _)), Some((s1, _)), Some((s2, _)), Some((s3, _))) = (
            cam.project(p0), cam.project(p1), cam.project(p2), cam.project(p3)
        ) else { continue; };
        let c_bot = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha_base);
        let c_top = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 0);
        let mut mesh = Mesh::default();
        mesh.vertices.push(egui::epaint::Vertex { pos: s0, uv: Pos2::ZERO, color: c_bot });
        mesh.vertices.push(egui::epaint::Vertex { pos: s1, uv: Pos2::ZERO, color: c_bot });
        mesh.vertices.push(egui::epaint::Vertex { pos: s2, uv: Pos2::ZERO, color: c_top });
        mesh.vertices.push(egui::epaint::Vertex { pos: s3, uv: Pos2::ZERO, color: c_top });
        mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
        painter.add(Shape::mesh(mesh));
    }
}

/// Draw a glowing 3D holographic unit standee rising behind a card (Cardfight!! Online / Master Duel vibe).
#[allow(clippy::too_many_arguments)]
pub fn draw_hologram_standee_3d(
    painter: &Painter,
    cam: &Camera3D,
    base_center: Vec3,
    w: f32,
    h: f32,
    yaw_rad: f32,
    tex_id: Option<TextureId>,
    aura_col: Color32,
    bob: f32,
    alpha: u8,
) {
    let center = Vec3::new(base_center.x, base_center.y + h * 0.56 + bob, base_center.z - 0.18);
    // Upright tilted billboard facing the camera
    let (corners, _) = card_corners(center, w, h, yaw_rad * 0.25, -PI * 0.43, 0.0);

    // Aura backing glow
    let glow_c = Color32::from_rgba_unmultiplied(aura_col.r(), aura_col.g(), aura_col.b(), (alpha as f32 * 0.24) as u8);
    let (glow_corners, _) = card_corners(Vec3::new(center.x, center.y, center.z - 0.04), w * 1.18, h * 1.12, yaw_rad * 0.25, -PI * 0.43, 0.0);
    draw_quad_3d(painter, cam, glow_corners, glow_c, Stroke::NONE);

    if let Some(tid) = tex_id {
        let tint = Color32::from_rgba_unmultiplied(230, 245, 255, alpha);
        draw_textured_quad_3d(painter, cam, corners, tid, tint);
    }
    if let Some(pts) = cam.project_quad(corners) {
        let rim = Color32::from_rgba_unmultiplied(aura_col.r(), aura_col.g(), aura_col.b(), alpha);
        painter.add(Shape::closed_line(pts.to_vec(), Stroke::new(1.6_f32, rim)));
    }
}

/// Compute bounding screen rect of projected polygon for hit-testing / hovering.
pub fn poly_bounds(pts: &[Pos2; 4]) -> Rect {
    let mut min_x = pts[0].x;
    let mut max_x = pts[0].x;
    let mut min_y = pts[0].y;
    let mut max_y = pts[0].y;
    for p in pts.iter().skip(1) {
        min_x = min_x.min(p.x);
        max_x = max_x.max(p.x);
        min_y = min_y.min(p.y);
        max_y = max_y.max(p.y);
    }
    Rect::from_min_max(Pos2::new(min_x, min_y), Pos2::new(max_x, max_y))
}
