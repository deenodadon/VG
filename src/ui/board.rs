use crate::cards::{CardType, Format, GiftType};
use crate::engine::protocol::{
    AnimEvent, CardSnap, DecisionAnswer, DecisionKind, DecisionOption, DecisionRequest,
    EngineSnapshot, ManualCmd,
};
use crate::ui::anim::AnimManager;
use crate::ui::card_inspector::draw_card_inspector_snap;
use crate::ui::render3d::{
    draw_card_slab_3d, draw_holo_ring_3d, draw_hologram_standee_3d, draw_light_pillar_3d,
    draw_quad_3d, poly_bounds, Camera3D, CameraPreset, Vec3,
};
use crate::ui::textures::TextureCache;
use egui::{Color32, Pos2, Rect, RichText, ScrollArea, Stroke, Vec2};
use std::collections::{HashMap, HashSet};
use std::f32::consts::PI;
use std::sync::mpsc::Sender;

const COL_ACTION: Color32 = Color32::from_rgb(55, 255, 110);   // Green: legal play
const COL_EFFECT: Color32 = Color32::from_rgb(255, 145, 20);   // Orange: EFFECT READY
const COL_STANDBY: Color32 = Color32::from_rgb(255, 220, 50);  // Gold: AUTO / yes-no
const COL_SELECT: Color32 = Color32::from_rgb(65, 210, 255);   // Cyan: pick target
const COL_PICKED: Color32 = Color32::from_rgb(245, 70, 225);   // Magenta: selected

pub struct BoardUiState {
    pub snapshot: Option<EngineSnapshot>,
    pub req: Option<DecisionRequest>,
    pub picked: HashSet<usize>,
    pub hover_card: Option<CardSnap>,
    pub hover_effect_ready: bool,
    pub card_menu_uid: Option<u64>,
    pub viewer: Option<(String, Vec<CardSnap>)>,
    pub manual_open: bool,
    pub anims: AnimManager,
    pub cam_preset: CameraPreset,
    pub cam_yaw: f32,
    pub show_holograms: bool,
    pub local_player: usize,
    /// hand card being dragged onto a circle, and the circle under the pointer
    pub drag_uid: Option<u64>,
    pub drag_hover: Option<(usize, String)>,
    /// Solo / hot-seat: turn the table toward whoever must decide
    pub solo: bool,
    pub auto_flip: bool,
    /// online: status line, chat log and the line being typed
    pub net_status: String,
    pub chat_log: Vec<String>,
    pub chat_input: String,
    pub chat_out: Option<String>,
}

impl BoardUiState {
    pub fn new() -> Self {
        BoardUiState {
            snapshot: None,
            req: None,
            picked: HashSet::new(),
            hover_card: None,
            hover_effect_ready: false,
            card_menu_uid: None,
            viewer: None,
            manual_open: false,
            anims: AnimManager::new(),
            cam_preset: CameraPreset::Arena3D,
            cam_yaw: 0.0,
            show_holograms: true,
            local_player: 0,
            drag_uid: None,
            drag_hover: None,
            solo: false,
            auto_flip: true,
            net_status: String::new(),
            chat_log: Vec::new(),
            chat_input: String::new(),
            chat_out: None,
        }
    }

    pub fn ingest_anims(&mut self, events: Vec<AnimEvent>) {
        for ev in events {
            match ev {
                AnimEvent::CardMoved { card_id, image, owner, from_zone, from_circle, to_zone, to_circle, face_up, .. } => {
                    let from = world_pos_for(owner, &from_zone, from_circle.as_deref());
                    let to = world_pos_for(owner, &to_zone, to_circle.as_deref());
                    self.anims.spawn_flight(card_id, image, from, to, face_up);
                    if to_zone == "field" {
                        let col = if to_circle.as_deref() == Some("VC") { [255, 210, 70] } else { [80, 200, 255] };
                        self.anims.spawn_shockwave(to, col, 1.55, 0.55);
                    }
                }
                AnimEvent::AttackLunge { attacker_owner, attacker_circle, target_owner, target_circle } => {
                    let from = world_pos_for(attacker_owner, "field", Some(&attacker_circle));
                    let to = world_pos_for(target_owner, "field", Some(&target_circle));
                    self.anims.spawn_attack_beam(from, to);
                    self.anims.spawn_shockwave(to, [255, 110, 45], 1.85, 0.6);
                }
                AnimEvent::TriggerReveal { player, trigger, .. } => {
                    let center = world_pos_for(player, "trigger", None);
                    self.anims.spawn_burst(center, trigger.color(), 28, 3.8);
                    self.anims.spawn_shockwave(center, trigger.color(), 2.6, 0.78);
                    if trigger == crate::cards::TriggerType::Over {
                        self.anims.trigger_shake(12.0, 0.5);
                    }
                }
                AnimEvent::PowerPopup { owner, circle, text, color } => {
                    let mut pos = world_pos_for(owner, "field", Some(&circle));
                    pos.y += 1.4;
                    self.anims.spawn_popup(pos, text, color);
                }
                AnimEvent::Banner { title, subtitle, color, duration } => {
                    let is_stride = title.contains("STRIDE");
                    self.anims.spawn_banner(title, subtitle, color, duration);
                    if is_stride {
                        self.anims.spawn_shockwave(world_pos_for(0, "field", Some("VC")), [255, 170, 50], 3.8, 1.0);
                    }
                }
                AnimEvent::EffectActivated { owner, circle, .. } => {
                    let pos = world_pos_for(owner, "field", circle.as_deref());
                    self.anims.spawn_burst(pos, [255, 155, 35], 20, 3.1);
                    self.anims.spawn_shockwave(pos, [255, 145, 20], 2.1, 0.65);
                }
                AnimEvent::DamageImpact { owner } => {
                    let pos = world_pos_for(owner, "field", Some("VC"));
                    self.anims.spawn_burst(pos, [255, 70, 50], 30, 4.2);
                    self.anims.spawn_shockwave(pos, [255, 70, 50], 2.8, 0.68);
                    self.anims.trigger_shake(10.0, 0.42);
                }
            }
        }
    }
}

/// 3D world coordinates for both players' arenas (P0 at +Z near camera, P1 mirrored at -Z).
pub fn world_pos_for(owner: usize, zone: &str, circle: Option<&str>) -> Vec3 {
    let s = if owner == 0 { 1.0f32 } else { -1.0f32 };
    let front_z = s * 2.15;
    let back_z = s * 4.45;
    if zone == "field" {
        return match circle.unwrap_or("VC") {
            "FL" => Vec3::new(-s * 1.95, 0.08, front_z),
            "VC" => Vec3::new(0.0, 0.14, front_z),
            "FR" => Vec3::new(s * 1.95, 0.08, front_z),
            "BL" => Vec3::new(-s * 1.95, 0.08, back_z),
            "BC" => Vec3::new(0.0, 0.08, back_z),
            "BR" => Vec3::new(s * 1.95, 0.08, back_z),
            "A1" => Vec3::new(-s * 3.75, 0.08, front_z),
            "A2" => Vec3::new(s * 3.75, 0.08, front_z),
            "A3" => Vec3::new(-s * 3.75, 0.08, back_z),
            "A4" => Vec3::new(s * 3.75, 0.08, back_z),
            "GC" => Vec3::new(0.0, 0.16, s * 0.45),
            _ => Vec3::new(0.0, 0.08, front_z),
        };
    }
    match zone {
        "deck" => Vec3::new(s * 4.35, 0.12, front_z),
        "drop" => Vec3::new(s * 4.35, 0.10, back_z),
        "damage" => Vec3::new(-s * 4.35, 0.08, front_z + s * 0.8),
        "ridedeck" | "gzone" => Vec3::new(-s * 4.35, 0.10, back_z),
        "trigger" => Vec3::new(s * 6.05, 0.55, front_z - s * 0.6),
        "hand" => Vec3::new(0.0, 0.65, s * 6.8),
        _ => Vec3::new(0.0, 0.1, front_z),
    }
}

fn fmt_power(n: i64) -> String {
    if n >= 100_000_000 {
        "100M+".into()
    } else if n >= 1000 && n % 1000 == 0 {
        format!("{}k", n / 1000)
    } else {
        n.to_string()
    }
}

pub fn render_board(
    ctx: &egui::Context,
    state: &mut BoardUiState,
    tx: &Sender<DecisionAnswer>,
    textures: &mut TextureCache,
    return_to_lobby: &mut bool,
) {
    let dt = ctx.input(|i| i.stable_dt.min(0.05));
    state.anims.update(dt);
    // Keep repainting so holographic rings rotate smoothly at 60fps!
    ctx.request_repaint();

    let Some(snap) = state.snapshot.clone() else {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(ui.available_height() * 0.35);
                ui.heading("Initializing 3D Vanguard Arena...");
                if !state.net_status.is_empty() {
                    ui.add_space(10.0);
                    ui.label(RichText::new(&state.net_status).size(15.0).color(Color32::from_rgb(120, 235, 165)));
                }
                ui.add_space(14.0);
                if ui.button("⟵ Back to Lobby").clicked() {
                    *return_to_lobby = true;
                }
            });
        });
        return;
    };

    if state.solo && state.auto_flip {
        if let Some(r) = &state.req {
            state.local_player = r.player;
        }
    }

    let mut clickable: HashMap<u64, Vec<usize>> = HashMap::new();
    let mut effect_ready: HashSet<u64> = HashSet::new();
    let mut circle_hl: HashSet<(usize, String)> = HashSet::new();
    let asking_uid = state.req.as_ref().and_then(|r| if r.kind == DecisionKind::YesNo { r.source_uid } else { None });

    if let Some(ref req) = state.req {
        for (i, o) in req.options.iter().enumerate() {
            if let Some(uid) = o.card_uid {
                clickable.entry(uid).or_default().push(i);
                if o.kind == "act" {
                    effect_ready.insert(uid);
                }
            }
            if req.is_circle_choice {
                if let Some(ref cn) = o.circle {
                    circle_hl.insert((req.player, cn.clone()));
                }
            }
        }
    }

    // circles the dragged hand card may go to (option index per circle)
    let mut drag_targets: HashMap<String, usize> = HashMap::new();
    if let (Some(du), Some(req)) = (state.drag_uid, state.req.as_ref()) {
        for (i, o) in req.options.iter().enumerate() {
            if o.card_uid == Some(du) {
                for c in &o.circles {
                    drag_targets.entry(c.clone()).or_insert(i);
                    circle_hl.insert((req.player, c.clone()));
                }
            }
        }
    }
    let pointer_pos = ctx.input(|i| i.pointer.hover_pos());
    state.drag_hover = None;

    let mut send_answer: Option<DecisionAnswer> = None;
    let mut clicked_card_uid: Option<u64> = None;

    // Top Status Bar + 3D Camera Controls
    egui::TopBottomPanel::top("vg_top_bar").exact_height(46.0).show(ctx, |ui| {
        ui.horizontal_centered(|ui| {
            if ui.button("← Lobby").clicked() {
                let _ = tx.send(DecisionAnswer::Quit);
                *return_to_lobby = true;
            }
            ui.separator();
            let tp_name = &snap.players[snap.turn_player].name;
            ui.label(
                RichText::new(format!("TURN {} • {} • {} PHASE", snap.turn, tp_name.to_uppercase(), snap.phase.to_uppercase()))
                    .strong()
                    .size(14.5)
                    .color(Color32::from_rgb(255, 220, 95)),
            );
            ui.separator();
            for p in &snap.players {
                let col = if p.idx == 0 { Color32::from_rgb(110, 200, 255) } else { Color32::from_rgb(255, 130, 130) };
                let extra = if snap.format == Format::Standard {
                    format!("EN {}/{}", p.energy, p.energy_max)
                } else {
                    format!("GB {}", p.gb_count)
                };
                ui.label(RichText::new(format!("{}: DMG {} | H {} | D {} | {}", p.name, p.damage.len(), p.hand.len(), p.deck_count, extra)).small().color(col));
                ui.separator();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(RichText::new("Concede").color(Color32::from_rgb(255, 120, 120))).clicked() {
                    send_answer = Some(DecisionAnswer::Concede(state.local_player));
                }
                if ui.button(RichText::new("Manual").color(Color32::from_rgb(120, 215, 255))).clicked() {
                    state.manual_open = !state.manual_open;
                }
                if state.solo {
                    ui.checkbox(&mut state.auto_flip, "Auto-flip");
                    if ui.button("Flip Side").on_hover_text("Look at the table from the other side").clicked() {
                        state.auto_flip = false;
                        state.local_player = 1 - state.local_player;
                    }
                }
                ui.checkbox(&mut state.show_holograms, "3D Units");
                egui::ComboBox::from_id_salt("cam_preset")
                    .selected_text(state.cam_preset.label())
                    .width(90.0)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut state.cam_preset, CameraPreset::Arena3D, "3D Arena");
                        ui.selectable_value(&mut state.cam_preset, CameraPreset::Dramatic, "Dramatic");
                        ui.selectable_value(&mut state.cam_preset, CameraPreset::Tactical, "Tactical");
                    });
            });
        });
    });

    // Left Panel: Card Inspector + Battle Log
    egui::SidePanel::left("vg_left_panel").exact_width(245.0).show(ctx, |ui| {
        ui.label(RichText::new("CARD INSPECTOR").strong().size(12.0).color(Color32::from_rgb(160, 185, 225)));
        ui.separator();
        if let Some(ref c) = state.hover_card {
            draw_card_inspector_snap(ui, c, state.hover_effect_ready, textures, ctx);
        } else {
            ui.label(RichText::new("Hover any 3D card on the field or hand to inspect artwork & highlighted effects.").small().weak());
        }
        ui.separator();
        ui.label(RichText::new("BATTLE LOG").strong().size(12.0).color(Color32::from_rgb(160, 185, 225)));
        ScrollArea::vertical().id_salt("vg_log").stick_to_bottom(true).show(ui, |ui| {
            for line in snap.log_lines.iter().rev().take(40).rev() {
                let col = if line.contains("TRIGGER") {
                    Color32::from_rgb(255, 220, 80)
                } else if line.contains("[ACT]") || line.contains("[AUTO]") {
                    Color32::from_rgb(255, 165, 75)
                } else if line.contains("HIT!") || line.contains("wins") {
                    Color32::from_rgb(255, 125, 115)
                } else {
                    Color32::from_rgb(205, 212, 228)
                };
                ui.label(RichText::new(line).size(11.0).color(col));
            }
        });
    });

    // Right Panel: Action Prompt + Effects Ready Tray
    egui::SidePanel::right("vg_right_panel").exact_width(280.0).show(ctx, |ui| {
        if let Some(ref req) = state.req.clone() {
            let n_act = req.options.iter().filter(|o| o.kind == "act").count();
            if n_act > 0 {
                egui::Frame::NONE
                    .fill(Color32::from_rgb(155, 68, 0))
                    .stroke(Stroke::new(2.0, COL_EFFECT))
                    .corner_radius(6.0)
                    .inner_margin(8.0)
                    .show(ui, |ui| {
                        ui.label(RichText::new(format!("⚡ EFFECTS READY: {}", n_act)).strong().size(14.0).color(Color32::WHITE));
                        ui.label(RichText::new("Orange glowing units can activate right now!").size(11.0).color(Color32::from_rgb(255, 235, 195)));
                    });
                ui.add_space(6.0);
            }
            let title_col = if req.standby { COL_STANDBY } else { Color32::from_rgb(255, 230, 120) };
            ui.label(RichText::new(&req.prompt).strong().size(13.5).color(title_col));
            if let Some(ref err) = req.error {
                ui.label(RichText::new(err).small().color(Color32::from_rgb(255, 110, 110)));
            }
            ui.separator();

            let mut order: Vec<usize> = (0..req.options.len()).filter(|&i| req.options[i].kind == "act").collect();
            order.extend((0..req.options.len()).filter(|&i| req.options[i].kind != "act"));

            ScrollArea::vertical().id_salt("vg_opts").max_height(460.0).show(ui, |ui| {
                for i in order {
                    let o = &req.options[i];
                    let is_picked = state.picked.contains(&i);
                    let fill = if is_picked {
                        Color32::from_rgb(130, 35, 120)
                    } else {
                        match o.kind.as_str() {
                            "act" => Color32::from_rgb(175, 82, 0),
                            "stride" | "ride" | "rideDeck" => Color32::from_rgb(38, 105, 65),
                            "attack" => Color32::from_rgb(135, 48, 42),
                            "end" | "skip" | "no" => Color32::from_rgb(75, 42, 46),
                            "yes" => Color32::from_rgb(35, 115, 62),
                            _ => Color32::from_rgb(42, 62, 92),
                        }
                    };
                    if ui.add(egui::Button::new(RichText::new(&o.label).size(12.0).color(Color32::WHITE)).fill(fill).min_size(Vec2::new(ui.available_width() - 4.0, 31.0))).clicked() {
                        if req.kind == DecisionKind::Select && req.max > 1 {
                            if !state.picked.insert(i) { state.picked.remove(&i); }
                        } else {
                            send_answer = Some(DecisionAnswer::Indices { seq: req.seq, indices: vec![i], circle: o.circle.clone() });
                            state.picked.clear();
                            state.card_menu_uid = None;
                        }
                    }
                    ui.add_space(2.0);
                }
            });

            if req.kind == DecisionKind::Select && req.max > 1 {
                if ui.button(RichText::new("✓ Confirm Selection").strong().color(Color32::from_rgb(130, 255, 160))).clicked() {
                    let mut idxs: Vec<usize> = state.picked.iter().copied().collect();
                    idxs.sort();
                    send_answer = Some(DecisionAnswer::Indices { seq: req.seq, indices: idxs, circle: None });
                    state.picked.clear();
                }
            } else if req.kind == DecisionKind::Select && req.min == 0 {
                if ui.button("Choose None").clicked() {
                    send_answer = Some(DecisionAnswer::Indices { seq: req.seq, indices: vec![], circle: None });
                }
            }
        } else if snap.over {
            ui.heading(RichText::new("GAME OVER").color(Color32::from_rgb(255, 215, 70)));
            if let Some(last) = snap.log_lines.last() { ui.label(last); }
            if ui.button("Return to Lobby").clicked() { *return_to_lobby = true; }
        } else {
            ui.label(RichText::new("Resolving 3D animations...").weak());
        }

        ui.separator();
        ui.label(RichText::new("INSPECT ZONES").strong().size(11.0).color(Color32::from_rgb(160, 185, 225)));
        ui.horizontal_wrapped(|ui| {
            let me = &snap.players[state.local_player];
            let opp = &snap.players[1 - state.local_player];
            if ui.small_button(format!("My Soul ({})", me.soul.len())).clicked() { state.viewer = Some(("My Soul".into(), me.soul.clone())); }
            if ui.small_button(format!("My Drop ({})", me.drop.len())).clicked() { state.viewer = Some(("My Drop".into(), me.drop.clone())); }
            if ui.small_button(format!("G Zone ({})", me.gzone_up.len() + me.gzone_down.len())).clicked() {
                let mut g = me.gzone_up.clone();
                g.extend(me.gzone_down.clone());
                state.viewer = Some(("My G Zone".into(), g));
            }
            if ui.small_button(format!("Opp Drop ({})", opp.drop.len())).clicked() { state.viewer = Some(("Opponent Drop".into(), opp.drop.clone())); }
            if ui.small_button(format!("Damage ({})", me.damage.len())).clicked() { state.viewer = Some(("My Damage".into(), me.damage.clone())); }
        });
        ui.add_space(4.0);
        ui.label(RichText::new("Tip: Right-drag the arena to orbit the 3D camera! Drag hand cards onto a glowing circle to play them there.").size(10.0).weak());
        if !state.net_status.is_empty() || !state.chat_log.is_empty() || state.chat_out.is_some() {
            ui.separator();
            if !state.net_status.is_empty() {
                ui.label(RichText::new(&state.net_status).small().color(Color32::from_rgb(120, 235, 165)));
            }
            ui.label(RichText::new("CHAT").strong().size(11.0).color(Color32::from_rgb(160, 185, 225)));
            ScrollArea::vertical().id_salt("vg_chat").max_height(120.0).stick_to_bottom(true).show(ui, |ui| {
                for l in &state.chat_log {
                    ui.label(RichText::new(l).small().color(Color32::from_rgb(150, 220, 255)));
                }
            });
            ui.horizontal(|ui| {
                let r = ui.add(egui::TextEdit::singleline(&mut state.chat_input).hint_text("Say something…").desired_width(190.0));
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if (ui.button("Send").clicked() || enter) && !state.chat_input.trim().is_empty() {
                    state.chat_out = Some(std::mem::take(&mut state.chat_input));
                }
            });
        }
    });

    // Center 3D Battle Arena
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE.fill(Color32::from_rgb(6, 9, 20)))
        .show(ctx, |ui| {
            let full_rect = ui.available_rect_before_wrap();
            let drag_resp = ui.interact(full_rect, egui::Id::new("cam_orbit_drag"), egui::Sense::drag());
            if drag_resp.dragged_by(egui::PointerButton::Secondary) {
                state.cam_yaw = (state.cam_yaw - drag_resp.drag_delta().x * 0.006).clamp(-0.65, 0.65);
            } else {
                // Gently relax back slightly? Keep user's angle!
            }

            let t = state.anims.time;
            let pulse = (t * 5.2).sin() * 0.5 + 0.5;
            let base_orbit = if state.local_player == 1 { PI } else { 0.0 };
            let breathe_yaw = base_orbit + state.cam_yaw + (t * 0.25).sin() * 0.025;
            let cam = Camera3D::from_preset(full_rect, state.cam_preset, breathe_yaw, state.anims.zoom_punch, state.anims.shake_offset());
            let painter = ui.painter().clone();

            // 1. Cyber Horizon Sky & Space Gradient
            painter.rect_filled(full_rect, 0.0, Color32::from_rgb(7, 11, 24));
            let horizon_y = full_rect.top() + full_rect.height() * 0.28;
            painter.rect_filled(
                Rect::from_min_max(full_rect.left_top(), Pos2::new(full_rect.right(), horizon_y)),
                0.0,
                Color32::from_rgb(12, 20, 46),
            );
            painter.line_segment(
                [Pos2::new(full_rect.left(), horizon_y), Pos2::new(full_rect.right(), horizon_y)],
                Stroke::new(2.0, Color32::from_rgba_unmultiplied(65, 165, 255, 120)),
            );

            // 2. 3D Perspective Grid Floor extending into the distance
            let grid_col = Color32::from_rgba_unmultiplied(50, 120, 235, 38);
            for ix in -8..=8 {
                let x = ix as f32 * 1.4;
                if let (Some((a, _)), Some((b, _))) = (cam.project(Vec3::new(x, -0.02, -16.0)), cam.project(Vec3::new(x, -0.02, 10.0))) {
                    painter.line_segment([a, b], Stroke::new(1.0, grid_col));
                }
            }
            for iz in -14..=8 {
                let z = iz as f32 * 1.4;
                if let (Some((a, _)), Some((b, _))) = (cam.project(Vec3::new(-11.2, -0.02, z)), cam.project(Vec3::new(11.2, -0.02, z))) {
                    painter.line_segment([a, b], Stroke::new(1.0, grid_col));
                }
            }

            // 3. Beveled 3D Playmat Table Slab
            let slab_c = [
                Vec3::new(-6.6, 0.0, -5.8),
                Vec3::new(6.6, 0.0, -5.8),
                Vec3::new(6.6, 0.0, 5.8),
                Vec3::new(-6.6, 0.0, 5.8),
            ];
            let slab_edge_front = [
                Vec3::new(-6.6, 0.0, 5.8),
                Vec3::new(6.6, 0.0, 5.8),
                Vec3::new(6.6, -0.35, 5.8),
                Vec3::new(-6.6, -0.35, 5.8),
            ];
            draw_quad_3d(&painter, &cam, slab_edge_front, Color32::from_rgb(20, 34, 64), Stroke::new(1.0, Color32::from_rgb(65, 130, 220)));
            draw_quad_3d(&painter, &cam, slab_c, Color32::from_rgba_unmultiplied(15, 24, 48, 232), Stroke::new(2.2, Color32::from_rgb(80, 175, 255)));

            // Central glowing arena divider
            if let (Some((a, _)), Some((b, _))) = (cam.project(Vec3::new(-6.5, 0.02, 0.0)), cam.project(Vec3::new(6.5, 0.02, 0.0))) {
                painter.line_segment([a, b], Stroke::new(6.0, Color32::from_rgba_unmultiplied(60, 180, 255, 70)));
                painter.line_segment([a, b], Stroke::new(2.0, Color32::from_rgb(130, 225, 255)));
            }

            // 4. Draw Circles & 3D Units (back-to-front: player 1 first, then player 0)
            for pidx in [1usize, 0usize] {
                let p = &snap.players[pidx];
                let yaw_base = if pidx == 0 { 0.0 } else { PI };

                // Draw rotating 3D holographic circles on the table
                for cn in &p.circle_list {
                    let wp = world_pos_for(pidx, "field", Some(cn));
                    let is_vc = cn == "VC";
                    let is_target = circle_hl.contains(&(pidx, cn.clone()));
                    let base_col = if is_target {
                        COL_SELECT
                    } else if is_vc {
                        Color32::from_rgb(255, 195, 70)
                    } else if cn.starts_with('A') {
                        Color32::from_rgb(80, 235, 130)
                    } else {
                        Color32::from_rgb(75, 165, 255)
                    };
                    let r_outer = if is_vc { 0.96 } else { 0.80 };
                    let spin = if pidx == 0 { t * 0.7 } else { -t * 0.7 };
                    draw_holo_ring_3d(&painter, &cam, Vec3::new(wp.x, 0.025, wp.z), r_outer, spin, 28, if is_target { 3.5 } else { 2.0 }, base_col.linear_multiply(0.75 + 0.25 * pulse), false);
                    draw_holo_ring_3d(&painter, &cam, Vec3::new(wp.x, 0.03, wp.z), r_outer * 0.76, -spin * 1.4, 24, 1.5, base_col.linear_multiply(0.55), true);

                    if is_target {
                        draw_light_pillar_3d(&painter, &cam, Vec3::new(wp.x, 0.03, wp.z), r_outer * 0.95, 2.2, COL_SELECT, (70.0 + 45.0 * pulse) as u8);
                        if let Some((sp, _)) = cam.project(wp) {
                            let hit = Rect::from_center_size(sp, Vec2::new(72.0, 72.0));
                            if drag_targets.contains_key(cn) && pointer_pos.is_some_and(|p| hit.expand(14.0).contains(p)) {
                                state.drag_hover = Some((pidx, cn.clone()));
                                painter.circle_stroke(sp, 46.0, Stroke::new(4.0, Color32::WHITE));
                            }
                            let resp = ui.interact(hit, egui::Id::new(("circ3d", pidx, cn)), egui::Sense::click());
                            if resp.clicked() {
                                if let Some(ref req) = state.req {
                                    if let Some(idx) = req.options.iter().position(|o| o.circle.as_deref() == Some(cn.as_str())) {
                                        send_answer = Some(DecisionAnswer::Indices { seq: req.seq, indices: vec![idx], circle: Some(cn.clone()) });
                                    }
                                }
                            }
                        }
                    }

                    // 3D Gift Marker discs
                    if let Some(ms) = p.markers.get(cn) {
                        for (mi, m) in ms.iter().enumerate() {
                            let mcol = match m.clan {
                                GiftType::Force => Color32::from_rgb(70, 175, 255),
                                GiftType::Accel => Color32::from_rgb(80, 235, 130),
                                GiftType::Protect => Color32::from_rgb(255, 220, 80),
                            };
                            draw_holo_ring_3d(&painter, &cam, Vec3::new(wp.x, 0.05 + mi as f32 * 0.07, wp.z), r_outer * 1.08, spin * 1.8, 12, 3.0, mcol, false);
                        }
                    }
                }

                // Draw 3D zone stacks (Deck, Drop, Damage, G/Ride)
                let deck_wp = world_pos_for(pidx, "deck", None);
                let drop_wp = world_pos_for(pidx, "drop", None);
                let dmg_wp = world_pos_for(pidx, "damage", None);
                let side_wp = world_pos_for(pidx, if snap.format == Format::Premium { "gzone" } else { "ridedeck" }, None);

                let deck_h = (p.deck_count as f32 * 0.012).clamp(0.05, 0.55);
                draw_card_slab_3d(&painter, &cam, Vec3::new(deck_wp.x, deck_h, deck_wp.z), 1.15, 1.62, deck_h, yaw_base, 0.0, 0.0, textures.get_back(ctx).map(|x| x.id()), Color32::from_rgb(65, 95, 155), Color32::from_rgb(100, 175, 255), Color32::WHITE, true);
                if let Some((sp, _)) = cam.project(Vec3::new(deck_wp.x, deck_h + 0.35, deck_wp.z)) {
                    draw_hud_pill(&painter, sp, &format!("DECK {}", p.deck_count), Color32::from_rgb(120, 195, 255));
                }

                let drop_h = (p.drop.len() as f32 * 0.014).clamp(0.04, 0.42);
                let drop_tex = p.drop.last().and_then(|c| textures.get_or_load(ctx, &c.id, &c.image)).map(|x| x.id());
                draw_card_slab_3d(&painter, &cam, Vec3::new(drop_wp.x, drop_h, drop_wp.z), 1.15, 1.62, drop_h, yaw_base, 0.0, 0.0, drop_tex, Color32::from_rgb(95, 75, 120), Color32::from_rgb(175, 130, 220), Color32::WHITE, true);
                if let Some((sp, _)) = cam.project(Vec3::new(drop_wp.x, drop_h + 0.35, drop_wp.z)) {
                    draw_hud_pill(&painter, sp, &format!("DROP {}", p.drop.len()), Color32::from_rgb(205, 165, 255));
                }

                // 3D fanned Damage Zone (clearly shows face-up vs face-down Counter-Blast!)
                for (di, dc) in p.damage.iter().enumerate() {
                    let dz = dmg_wp.z - (if pidx == 0 { 1.0 } else { -1.0 }) * di as f32 * 0.42;
                    let tex = if dc.face_up { textures.get_or_load(ctx, &dc.id, &dc.image) } else { textures.get_back(ctx) };
                    draw_card_slab_3d(&painter, &cam, Vec3::new(dmg_wp.x, 0.06 + di as f32 * 0.015, dz), 0.95, 1.32, 0.025, yaw_base + PI * 0.5, 0.0, 0.0, tex.map(|x| x.id()), Color32::from_rgb(165, 65, 65), if dc.face_up { Color32::from_rgb(255, 140, 110) } else { Color32::from_rgb(90, 90, 110) }, Color32::WHITE, false);
                }
                if let Some((sp, _)) = cam.project(Vec3::new(dmg_wp.x, 0.45, dmg_wp.z + (if pidx == 0 { 0.85 } else { -0.85 }))) {
                    let fu = p.damage.iter().filter(|c| c.face_up).count();
                    draw_hud_pill(&painter, sp, &format!("DMG {} ({}▲)", p.damage.len(), fu), Color32::from_rgb(255, 140, 130));
                }

                // G Zone / Ride Deck stack
                let side_count = if snap.format == Format::Premium { p.gzone_down.len() + p.gzone_up.len() } else { p.ridedeck.len() };
                if side_count > 0 {
                    let sh = (side_count as f32 * 0.02).clamp(0.05, 0.36);
                    let tex = if snap.format == Format::Premium {
                        if let Some(c) = p.gzone_up.last() {
                            textures.get_or_load(ctx, &c.id, &c.image)
                        } else {
                            textures.get_back(ctx)
                        }
                    } else {
                        textures.get_back(ctx)
                    };
                    draw_card_slab_3d(&painter, &cam, Vec3::new(side_wp.x, sh, side_wp.z), 1.12, 1.56, sh, yaw_base, 0.0, 0.0, tex.map(|x| x.id()), Color32::from_rgb(155, 125, 55), Color32::from_rgb(235, 190, 80), Color32::WHITE, true);
                    if let Some((sp, _)) = cam.project(Vec3::new(side_wp.x, sh + 0.35, side_wp.z)) {
                        let lbl = if snap.format == Format::Premium { format!("G-ZONE {}", side_count) } else { format!("RIDE {}", side_count) };
                        draw_hud_pill(&painter, sp, &lbl, Color32::from_rgb(255, 215, 110));
                    }
                }

                // Draw 3D Unit Cards + Hologram Standees on Circles
                for cn in &p.circle_list {
                    let Some(card) = p.circles.get(cn) else { continue; };
                    let mut wp = world_pos_for(pidx, "field", Some(cn));
                    let is_act = effect_ready.contains(&card.uid);
                    let is_click = clickable.contains_key(&card.uid);
                    let is_ask = asking_uid == Some(card.uid);
                    let is_vc = cn == "VC";

                    // Lift playable / effect-ready / attacking units dramatically off the board!
                    let lift = if card.is_attacking {
                        0.45
                    } else if is_act || is_ask {
                        0.28 + pulse * 0.14
                    } else if is_click {
                        0.16 + pulse * 0.08
                    } else {
                        0.0
                    };
                    wp.y += lift;

                    let hl = if is_act {
                        Some(COL_EFFECT)
                    } else if is_ask {
                        Some(COL_STANDBY)
                    } else if is_click {
                        Some(if state.req.as_ref().map(|r| r.kind == DecisionKind::Select).unwrap_or(false) { COL_SELECT } else { COL_ACTION })
                    } else {
                        None
                    };

                    if let Some(hc) = hl {
                        draw_light_pillar_3d(&painter, &cam, Vec3::new(wp.x, 0.03, wp.z), if is_vc { 0.94 } else { 0.78 }, if is_act { 2.5 } else { 1.4 }, hc, if is_act { (85.0 + 55.0 * pulse) as u8 } else { 52 });
                    }

                    let yaw = yaw_base + if card.rest { PI * 0.5 } else { 0.0 };
                    let cw = if is_vc { 1.38 } else { 1.18 };
                    let ch = cw * 1.40;
                    let tex = if card.face_up { textures.get_or_load(ctx, &card.id, &card.image) } else { textures.get_back(ctx) };
                    let border = hl.unwrap_or(if is_vc { Color32::from_rgb(255, 205, 80) } else { Color32::from_rgb(130, 175, 235) });
                    let edge = if is_vc { Color32::from_rgb(215, 165, 60) } else { Color32::from_rgb(90, 115, 165) };

                    if let Some(pts) = draw_card_slab_3d(&painter, &cam, wp, cw, ch, if is_vc { 0.07 } else { 0.045 }, yaw, -0.04, 0.0, tex.map(|x| x.id()), edge, border, Color32::WHITE, true) {
                        // Holographic 3D unit standee rising above Vanguard / G-Unit / attacking / effect-ready units!
                        if state.show_holograms && card.face_up && (is_vc || card.card_type == CardType::G || card.is_attacking || is_act) {
                            let h_aura = hl.unwrap_or(if card.card_type == CardType::G { Color32::from_rgb(255, 175, 55) } else { Color32::from_rgb(80, 195, 255) });
                            let h_alpha = if is_act || card.is_attacking { 185 } else if is_vc { 130 } else { 95 };
                            draw_hologram_standee_3d(&painter, &cam, wp, cw * 0.92, ch * 0.92, yaw_base, tex.map(|x| x.id()), h_aura, (t * 2.4 + card.uid as f32).sin() * 0.08, h_alpha);
                        }

                        // Screen-space hit test & HUD pills
                        let bounds = poly_bounds(&pts);
                        let resp = ui.interact(bounds, egui::Id::new(("unit3d", card.uid)), egui::Sense::click());
                        if resp.hovered() {
                            state.hover_card = Some(card.clone());
                            state.hover_effect_ready = is_act;
                        }
                        if resp.clicked() && is_click {
                            clicked_card_uid = Some(card.uid);
                        }

                        // Floating Power Pill
                        if card.face_up {
                            let mut pw_txt = fmt_power(card.power);
                            if card.critical > 1 { pw_txt.push_str(&format!(" C{}", card.critical)); }
                            let pcol = if card.is_attacking { Color32::from_rgb(255, 130, 110) } else if card.power > card.base_power { Color32::from_rgb(110, 255, 130) } else { Color32::WHITE };
                            draw_hud_pill(&painter, Pos2::new(bounds.center().x, bounds.bottom() + 2.0), &pw_txt, pcol);
                        }
                        if is_act {
                            let br = Rect::from_center_size(Pos2::new(bounds.center().x, bounds.top() - 8.0), Vec2::new(82.0, 16.0));
                            painter.rect_filled(br, 3.0, Color32::from_rgba_unmultiplied(255, 125, 10, (200.0 + 55.0 * pulse) as u8));
                            painter.text(br.center(), egui::Align2::CENTER_CENTER, "EFFECT READY", egui::FontId::proportional(9.0), Color32::BLACK);
                        }
                    }
                }

                // Trigger check floating 3D card
                if let Some(tc) = p.trigger.last() {
                    let twp = world_pos_for(pidx, "trigger", None);
                    let t_tex = textures.get_or_load(ctx, &tc.id, &tc.image);
                    draw_light_pillar_3d(&painter, &cam, Vec3::new(twp.x, 0.04, twp.z), 0.95, 2.8, COL_STANDBY, 95);
                    if let Some(pts) = draw_card_slab_3d(&painter, &cam, Vec3::new(twp.x, 0.85 + pulse * 0.1, twp.z), 1.38, 1.94, 0.06, 0.0, -0.45, 0.0, t_tex.map(|x| x.id()), COL_STANDBY, COL_STANDBY, Color32::WHITE, true) {
                        let bounds = poly_bounds(&pts);
                        let resp = ui.interact(bounds, egui::Id::new(("trig3d", tc.uid)), egui::Sense::hover());
                        if resp.hovered() { state.hover_card = Some(tc.clone()); state.hover_effect_ready = false; }
                    }
                }
            }

            // 5. Center 3D Guardian Circle Units
            let gcs: Vec<&CardSnap> = snap.players[0].gc.iter().chain(snap.players[1].gc.iter()).collect();
            for (gi, gc) in gcs.iter().enumerate() {
                let gx = (gi as f32 - (gcs.len() as f32 - 1.0) * 0.5) * 1.45;
                let gwp = Vec3::new(gx, 0.25, 0.3);
                let g_tex = textures.get_or_load(ctx, &gc.id, &gc.image);
                if let Some(pts) = draw_card_slab_3d(&painter, &cam, gwp, 1.15, 1.6, 0.05, PI * 0.5, -0.1, 0.0, g_tex.map(|x| x.id()), COL_SELECT, COL_SELECT, Color32::WHITE, true) {
                    let bounds = poly_bounds(&pts);
                    draw_hud_pill(&painter, Pos2::new(bounds.center().x, bounds.bottom()), &format!("SHD {}", fmt_power(gc.shield)), Color32::from_rgb(165, 230, 255));
                }
            }

            // 6. 3D Effects (Shockwaves, Attack Plasma Beams, Flying Cards, Particles, Popups)
            state.anims.paint_3d_effects(&painter, &cam, textures, ctx);

            // 7. Battle Math Bar (HUD overlay)
            if let Some(ref b) = snap.battle {
                let def_tot = b.target_power + b.guard_shield;
                let verdict = if b.no_hit {
                    "PROTECTED".to_string()
                } else if b.attacker_power >= def_tot {
                    let need = ((b.attacker_power - def_tot + 1) as f64 / 5000.0).ceil() as i64 * 5000;
                    format!("HIT! Need +{} shield", fmt_power(need))
                } else {
                    format!("GUARDED (+{} safe)", fmt_power(def_tot - b.attacker_power))
                };
                let bar = Rect::from_center_size(Pos2::new(full_rect.center().x, full_rect.top() + 26.0), Vec2::new((full_rect.width() - 36.0).min(640.0), 34.0));
                painter.rect_filled(bar, 6.0, Color32::from_rgba_unmultiplied(24, 10, 18, 228));
                painter.rect_stroke(bar, 6.0, Stroke::new(1.8, Color32::from_rgb(255, 115, 80)), egui::StrokeKind::Inside);
                painter.text(bar.center(), egui::Align2::CENTER_CENTER, format!("ATK {} (C{})  vs  DEF {} (+{} shd)  •  {}", fmt_power(b.attacker_power), b.attacker_crit, fmt_power(b.target_power), fmt_power(b.guard_shield), verdict), egui::FontId::proportional(13.0), Color32::from_rgb(255, 228, 200));
            }

            // 8. Interactive Hand Fan along bottom edge (local player's hand)
            let hand = &snap.players[state.local_player].hand;
            if !hand.is_empty() {
                let hw = 78.0f32.min((full_rect.width() - 48.0) / hand.len().max(1) as f32 - 6.0);
                let hh = hw * 1.38;
                let total_hw = hand.len() as f32 * (hw + 6.0);
                let start_x = full_rect.center().x - total_hw * 0.5 + hw * 0.5;
                let hy = full_rect.bottom() - hh * 0.52 - 6.0;
                for (i, hc) in hand.iter().enumerate() {
                    let is_act = effect_ready.contains(&hc.uid);
                    let is_click = clickable.contains_key(&hc.uid);
                    let is_picked = clickable.get(&hc.uid).map(|v| v.iter().any(|idx| state.picked.contains(idx))).unwrap_or(false);
                    let hl = if is_picked {
                        Some(COL_PICKED)
                    } else if is_act {
                        Some(COL_EFFECT)
                    } else if is_click {
                        Some(if state.req.as_ref().map(|r| r.kind == DecisionKind::Select).unwrap_or(false) { COL_SELECT } else { COL_ACTION })
                    } else {
                        None
                    };
                    let rect = Rect::from_center_size(Pos2::new(start_x + i as f32 * (hw + 6.0), hy - if is_picked { 14.0 } else { 0.0 }), Vec2::new(hw, hh));
                    if let Some(c) = hl {
                        painter.rect_stroke(rect.expand(3.0), 6.0, Stroke::new(3.5, c.linear_multiply(0.6 + 0.4 * pulse)), egui::StrokeKind::Outside);
                    }
                    if let Some(tex) = textures.get_or_load(ctx, &hc.id, &hc.image) {
                        painter.image(tex.id(), rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                    } else {
                        painter.rect_filled(rect, 5.0, Color32::from_rgb(38, 52, 82));
                    }
                    if is_act {
                        let br = Rect::from_center_size(Pos2::new(rect.center().x, rect.top() + 8.0), Vec2::new(rect.width() - 2.0, 14.0));
                        painter.rect_filled(br, 3.0, COL_EFFECT);
                        painter.text(br.center(), egui::Align2::CENTER_CENTER, "EFFECT READY", egui::FontId::proportional(8.2), Color32::BLACK);
                    }
                    let resp = ui.interact(rect, egui::Id::new(("hand3d", hc.uid)), egui::Sense::click_and_drag());
                    if resp.hovered() {
                        state.hover_card = Some(hc.clone());
                        state.hover_effect_ready = is_act;
                    }
                    if resp.clicked() && is_click {
                        clicked_card_uid = Some(hc.uid);
                    }
                    // drag a card onto a glowing circle to ride / call / guard with it there
                    let placeable = state.req.as_ref().is_some_and(|r| r.options.iter().any(|o| o.card_uid == Some(hc.uid) && !o.circles.is_empty()));
                    if resp.drag_started() && placeable {
                        state.drag_uid = Some(hc.uid);
                    }
                    if state.drag_uid == Some(hc.uid) {
                        if let Some(p) = pointer_pos {
                            let ghost = Rect::from_center_size(p, Vec2::new(hw, hh) * 1.15);
                            if let Some(tex) = textures.get_or_load(ctx, &hc.id, &hc.image) {
                                painter.image(tex.id(), ghost, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::from_white_alpha(225));
                            }
                            painter.rect_stroke(ghost, 6.0, Stroke::new(2.5, COL_ACTION), egui::StrokeKind::Outside);
                        }
                    }
                    if resp.drag_stopped() && state.drag_uid == Some(hc.uid) {
                        if let (Some((_, cn)), Some(req)) = (state.drag_hover.clone(), state.req.as_ref()) {
                            if let Some(&idx) = drag_targets.get(&cn) {
                                send_answer = Some(DecisionAnswer::Indices { seq: req.seq, indices: vec![idx], circle: Some(cn) });
                            }
                        }
                        state.drag_uid = None;
                    }
                }
            }

            // 9. Cut-in Banners on top of everything
            state.anims.paint_banners(&painter, full_rect);
        });

    // Clicking a card on board/hand
    if let (Some(uid), Some(ref req)) = (clicked_card_uid, state.req.clone()) {
        let matching: Vec<usize> = req.options.iter().enumerate().filter(|(_, o)| o.card_uid == Some(uid)).map(|(i, _)| i).collect();
        if matching.len() == 1 && req.options[matching[0]].kind != "act" {
            let i = matching[0];
            if req.kind == DecisionKind::Select && req.max > 1 {
                if !state.picked.insert(i) { state.picked.remove(&i); }
            } else {
                send_answer = Some(DecisionAnswer::Indices { seq: req.seq, indices: vec![i], circle: None });
                state.picked.clear();
            }
        } else if !matching.is_empty() {
            state.card_menu_uid = Some(uid);
        }
    }

    // Per-card Action Menu modal
    if let (Some(uid), Some(ref req)) = (state.card_menu_uid, state.req.clone()) {
        let matching: Vec<(usize, &DecisionOption)> = req.options.iter().enumerate().filter(|(_, o)| o.card_uid == Some(uid)).collect();
        if !matching.is_empty() {
            egui::Window::new("Card Actions").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
                for (i, o) in matching {
                    let fill = if o.kind == "act" { Color32::from_rgb(185, 85, 0) } else { Color32::from_rgb(45, 70, 105) };
                    if ui.add(egui::Button::new(RichText::new(&o.label).color(Color32::WHITE)).fill(fill).min_size(Vec2::new(300.0, 34.0))).clicked() {
                        send_answer = Some(DecisionAnswer::Indices { seq: req.seq, indices: vec![i], circle: None });
                        state.card_menu_uid = None;
                    }
                }
                if ui.button("Cancel").clicked() { state.card_menu_uid = None; }
            });
        } else {
            state.card_menu_uid = None;
        }
    }

    // Zone Viewer modal
    if let Some((title, cards)) = state.viewer.clone() {
        let mut close = false;
        egui::Window::new(title).collapsible(false).default_width(420.0).show(ctx, |ui| {
            if cards.is_empty() {
                ui.label("(empty)");
            } else {
                ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                    for c in &cards {
                        let label = if c.face_up { format!("{} (G{}, PWR {})", c.name, c.grade, c.power) } else { "Face-down card".into() };
                        if ui.selectable_label(false, label).hovered() && c.face_up {
                            state.hover_card = Some(c.clone());
                            state.hover_effect_ready = false;
                        }
                    }
                });
            }
            if ui.button("Close").clicked() { close = true; }
        });
        if close { state.viewer = None; }
    }

    // Manual Override drawer
    if state.manual_open {
        let mut open = state.manual_open;
        egui::Window::new("Manual Override Panel").open(&mut open).default_width(360.0).show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.small_button("Draw 1").clicked() { send_answer = Some(DecisionAnswer::Manual(ManualCmd::Draw)); }
                if ui.small_button("SC 1").clicked() { send_answer = Some(DecisionAnswer::Manual(ManualCmd::SoulCharge)); }
                if ui.small_button("CB 1").clicked() { send_answer = Some(DecisionAnswer::Manual(ManualCmd::CounterBlast)); }
                if ui.small_button("CC 1").clicked() { send_answer = Some(DecisionAnswer::Manual(ManualCmd::CounterCharge)); }
                if ui.small_button("EN +1").clicked() { send_answer = Some(DecisionAnswer::Manual(ManualCmd::EnergyAdd)); }
                if ui.small_button("EN -1").clicked() { send_answer = Some(DecisionAnswer::Manual(ManualCmd::EnergySub)); }
                if ui.small_button("Shuffle").clicked() { send_answer = Some(DecisionAnswer::Manual(ManualCmd::Shuffle)); }
            });
            ui.separator();
            ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                for u in snap.players[state.local_player].circles.values() {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&u.name).small());
                        if ui.small_button("+5k").clicked() { send_answer = Some(DecisionAnswer::Manual(ManualCmd::PowerMod(u.uid, 5000))); }
                        if ui.small_button("-5k").clicked() { send_answer = Some(DecisionAnswer::Manual(ManualCmd::PowerMod(u.uid, -5000))); }
                        if ui.small_button("+1C").clicked() { send_answer = Some(DecisionAnswer::Manual(ManualCmd::CritAdd(u.uid, 1))); }
                        if ui.small_button("Rest").clicked() { send_answer = Some(DecisionAnswer::Manual(ManualCmd::ToggleRest(u.uid))); }
                        if ui.small_button("Retire").clicked() { send_answer = Some(DecisionAnswer::Manual(ManualCmd::Retire(u.uid))); }
                    });
                }
            });
        });
        state.manual_open = open;
    }

    if let Some(ans) = send_answer {
        let _ = tx.send(ans);
    }
}

fn draw_hud_pill(painter: &egui::Painter, center: Pos2, text: &str, fg: Color32) {
    let w = (text.len() as f32 * 6.8 + 14.0).max(48.0);
    let r = Rect::from_center_size(center, Vec2::new(w, 17.0));
    painter.rect_filled(r, 4.0, Color32::from_rgba_unmultiplied(10, 14, 28, 225));
    painter.rect_stroke(r, 4.0, Stroke::new(1.0, fg.linear_multiply(0.55)), egui::StrokeKind::Inside);
    painter.text(r.center(), egui::Align2::CENTER_CENTER, text, egui::FontId::proportional(10.5), fg);
}
