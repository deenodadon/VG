use crate::cards::{Format, GiftType};
use crate::engine::protocol::{
    AnimEvent, CardSnap, DecisionAnswer, DecisionKind, DecisionOption, DecisionRequest,
    EngineSnapshot, ManualCmd,
};
use crate::ui::anim::AnimManager;
use crate::ui::card_inspector::draw_card_inspector_snap;
use crate::ui::textures::TextureCache;
use egui::{Color32, Pos2, Rect, RichText, ScrollArea, Stroke, Ui, Vec2};
use std::collections::{HashMap, HashSet};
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
    pub circle_rects: HashMap<(usize, String), Rect>,
    pub zone_centers: HashMap<(usize, String), Pos2>,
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
            circle_rects: HashMap::new(),
            zone_centers: HashMap::new(),
        }
    }

    pub fn ingest_anims(&mut self, events: Vec<AnimEvent>) {
        for ev in events {
            match ev {
                AnimEvent::CardMoved { card_id, image, owner, from_zone, from_circle, to_zone, to_circle, face_up, .. } => {
                    let from = self.pos_for(owner, &from_zone, from_circle.as_deref());
                    let to = self.pos_for(owner, &to_zone, to_circle.as_deref());
                    self.anims.spawn_flight(card_id, image, from, to, face_up);
                }
                AnimEvent::AttackLunge { attacker_owner, attacker_circle, target_owner, target_circle } => {
                    let from = self.pos_for(attacker_owner, "field", Some(&attacker_circle));
                    let to = self.pos_for(target_owner, "field", Some(&target_circle));
                    self.anims.spawn_attack_arrow(from, to);
                }
                AnimEvent::TriggerReveal { player, trigger, .. } => {
                    let center = self.pos_for(player, "trigger", None);
                    self.anims.spawn_burst(center, trigger.color(), 24, 210.0);
                    if trigger == crate::cards::TriggerType::Over {
                        self.anims.trigger_shake(10.0, 0.45);
                    }
                }
                AnimEvent::PowerPopup { owner, circle, text, color } => {
                    let pos = self.pos_for(owner, "field", Some(&circle));
                    self.anims.spawn_popup(pos, text, color);
                }
                AnimEvent::Banner { title, subtitle, color, duration } => {
                    self.anims.spawn_banner(title, subtitle, color, duration);
                }
                AnimEvent::EffectActivated { owner, circle, .. } => {
                    let pos = self.pos_for(owner, "field", circle.as_deref());
                    self.anims.spawn_burst(pos, [255, 160, 40], 18, 150.0);
                }
                AnimEvent::DamageImpact { owner } => {
                    let pos = self.pos_for(owner, "field", Some("VC"));
                    self.anims.spawn_burst(pos, [255, 75, 60], 26, 230.0);
                    self.anims.trigger_shake(8.0, 0.35);
                }
            }
        }
    }

    fn pos_for(&self, owner: usize, zone: &str, circle: Option<&str>) -> Pos2 {
        if zone == "field" {
            if let Some(cn) = circle {
                if let Some(r) = self.circle_rects.get(&(owner, cn.to_string())) {
                    return r.center();
                }
            }
        }
        self.zone_centers
            .get(&(owner, zone.to_string()))
            .copied()
            .unwrap_or_else(|| Pos2::new(640.0, if owner == 0 { 520.0 } else { 180.0 }))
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
    if state.anims.has_active() || state.req.is_some() {
        ctx.request_repaint();
    }

    let Some(snap) = state.snapshot.clone() else {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.centered_and_justified(|ui| {
                ui.heading("Starting Vanguard Engine...");
            });
        });
        return;
    };

    // Build quick lookup maps for highlights / EFFECT READY badges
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

    let mut send_answer: Option<DecisionAnswer> = None;
    let mut clicked_card_uid: Option<u64> = None;

    // Top Status Bar
    egui::TopBottomPanel::top("vg_top_bar").exact_height(48.0).show(ctx, |ui| {
        ui.horizontal_centered(|ui| {
            if ui.button("← Lobby").clicked() {
                let _ = tx.send(DecisionAnswer::Quit);
                *return_to_lobby = true;
            }
            ui.separator();
            let tp_name = &snap.players[snap.turn_player].name;
            ui.label(
                RichText::new(format!("TURN {}  •  {}  •  {} PHASE", snap.turn, tp_name.to_uppercase(), snap.phase.to_uppercase()))
                    .strong()
                    .size(15.0)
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
                    send_answer = Some(DecisionAnswer::Concede(0));
                }
                if ui.button(RichText::new("Manual").color(Color32::from_rgb(120, 215, 255))).clicked() {
                    state.manual_open = !state.manual_open;
                }
            });
        });
    });

    // Left Panel: Dueling Nexus Card Inspector + Action Log
    egui::SidePanel::left("vg_left_panel").exact_width(250.0).show(ctx, |ui| {
        ui.label(RichText::new("CARD INSPECTOR").strong().size(12.0).color(Color32::from_rgb(160, 185, 225)));
        ui.separator();
        if let Some(ref c) = state.hover_card {
            draw_card_inspector_snap(ui, c, state.hover_effect_ready, textures, ctx);
        } else {
            ui.label(RichText::new("Hover any card to view artwork, live stats, and highlighted effects.").small().weak());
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
    egui::SidePanel::right("vg_right_panel").exact_width(290.0).show(ctx, |ui| {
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
                        ui.label(RichText::new("Orange cards have activatable effects right now!").size(11.0).color(Color32::from_rgb(255, 235, 195)));
                    });
                ui.add_space(6.0);
            }

            let title_col = if req.standby { COL_STANDBY } else { Color32::from_rgb(255, 230, 120) };
            ui.label(RichText::new(&req.prompt).strong().size(14.0).color(title_col));
            if let Some(ref err) = req.error {
                ui.label(RichText::new(err).small().color(Color32::from_rgb(255, 110, 110)));
            }
            if req.kind == DecisionKind::Select && req.max > 1 {
                ui.label(RichText::new(format!("Pick {}–{} (selected {})", req.min, req.max, state.picked.len())).small().weak());
            }
            ui.separator();

            // Render options (ACT abilities first!)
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
                    let btn = egui::Button::new(RichText::new(&o.label).size(12.5).color(Color32::WHITE))
                        .fill(fill)
                        .min_size(Vec2::new(ui.available_width() - 4.0, 32.0));
                    if ui.add(btn).clicked() {
                        if req.kind == DecisionKind::Select && req.max > 1 {
                            if !state.picked.insert(i) {
                                state.picked.remove(&i);
                            }
                        } else {
                            send_answer = Some(DecisionAnswer::Indices {
                                seq: req.seq,
                                indices: vec![i],
                                circle: o.circle.clone(),
                            });
                            state.picked.clear();
                            state.card_menu_uid = None;
                        }
                    }
                    ui.add_space(2.0);
                }
            });

            if req.kind == DecisionKind::Select && req.max > 1 {
                ui.add_space(6.0);
                if ui.button(RichText::new("✓ Confirm Selection").strong().color(Color32::from_rgb(130, 255, 160))).clicked() {
                    let mut idxs: Vec<usize> = state.picked.iter().copied().collect();
                    idxs.sort();
                    send_answer = Some(DecisionAnswer::Indices { seq: req.seq, indices: idxs, circle: None });
                    state.picked.clear();
                }
            } else if req.kind == DecisionKind::Select && req.min == 0 {
                ui.add_space(6.0);
                if ui.button("Choose None").clicked() {
                    send_answer = Some(DecisionAnswer::Indices { seq: req.seq, indices: vec![], circle: None });
                }
            }
        } else if snap.over {
            ui.heading(RichText::new("GAME OVER").color(Color32::from_rgb(255, 215, 70)));
            if let Some(last) = snap.log_lines.last() {
                ui.label(last);
            }
            if ui.button("Return to Lobby").clicked() {
                *return_to_lobby = true;
            }
        } else {
            ui.label(RichText::new("Resolving actions & animations...").weak());
        }

        ui.separator();
        ui.label(RichText::new("INSPECT ZONES").strong().size(11.0).color(Color32::from_rgb(160, 185, 225)));
        ui.horizontal_wrapped(|ui| {
            let p0 = &snap.players[0];
            let p1 = &snap.players[1];
            if ui.small_button(format!("My Soul ({})", p0.soul.len())).clicked() { state.viewer = Some(("My Soul".into(), p0.soul.clone())); }
            if ui.small_button(format!("My Drop ({})", p0.drop.len())).clicked() { state.viewer = Some(("My Drop".into(), p0.drop.clone())); }
            if ui.small_button(format!("My G Zone ({})", p0.gzone_up.len() + p0.gzone_down.len())).clicked() {
                let mut g = p0.gzone_up.clone();
                g.extend(p0.gzone_down.clone());
                state.viewer = Some(("My G Zone".into(), g));
            }
            if ui.small_button(format!("Opp Drop ({})", p1.drop.len())).clicked() { state.viewer = Some(("Opponent Drop".into(), p1.drop.clone())); }
            if ui.small_button(format!("My Damage ({})", p0.damage.len())).clicked() { state.viewer = Some(("My Damage".into(), p0.damage.clone())); }
        });
    });

    // Center Arena
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE.fill(Color32::from_rgb(11, 15, 28)))
        .show(ctx, |ui| {
            let full_rect = ui.available_rect_before_wrap();
            let shake = state.anims.shake_offset();
            let painter = ui.painter().clone();

            // Subtle arena grid background
            painter.rect_filled(full_rect, 0.0, Color32::from_rgb(12, 17, 32));
            let center_y = full_rect.center().y - 30.0 + shake.y;
            painter.line_segment(
                [Pos2::new(full_rect.left() + 20.0, center_y), Pos2::new(full_rect.right() - 20.0, center_y)],
                Stroke::new(2.0, Color32::from_rgba_unmultiplied(70, 140, 255, 70)),
            );

            // Battle Math Banner
            if let Some(ref b) = snap.battle {
                let def_tot = b.target_power + b.guard_shield;
                let verdict = if b.no_hit {
                    "PROTECTED (cannot be hit)".to_string()
                } else if b.attacker_power >= def_tot {
                    let need = ((b.attacker_power - def_tot + 1) as f64 / 5000.0).ceil() as i64 * 5000;
                    format!("HIT! Need +{} shield", fmt_power(need))
                } else {
                    format!("GUARDED (+{} safe)", fmt_power(def_tot - b.attacker_power))
                };
                let bar = Rect::from_center_size(Pos2::new(full_rect.center().x, full_rect.top() + 24.0), Vec2::new((full_rect.width() - 40.0).min(680.0), 34.0));
                painter.rect_filled(bar, 6.0, Color32::from_rgba_unmultiplied(28, 12, 18, 225));
                painter.rect_stroke(bar, 6.0, Stroke::new(1.5, Color32::from_rgb(255, 110, 80)), egui::StrokeKind::Inside);
                let txt = format!("ATK {} (C{})  vs  DEF {} (+{} shd)   •   {}", fmt_power(b.attacker_power), b.attacker_crit, fmt_power(b.target_power), fmt_power(b.guard_shield), verdict);
                painter.text(bar.center(), egui::Align2::CENTER_CENTER, txt, egui::FontId::proportional(13.5), Color32::from_rgb(255, 225, 195));
            }

            let card_w = (full_rect.width() / 11.5).clamp(58.0, 92.0);
            let card_h = card_w * 1.38;
            let gap_x = card_w * 1.24;
            let gap_y = card_h * 1.14;
            let cx = full_rect.center().x + shake.x;

            let pulse = (state.anims.time * 5.0).sin() * 0.5 + 0.5;

            // Draw both halves: player 1 (top, mirrored), player 0 (bottom)
            for pidx in [1usize, 0usize] {
                let p = &snap.players[pidx];
                let row_dir = if pidx == 0 { 1.0 } else { -1.0 };
                let front_y = center_y + row_dir * (card_h * 0.88);
                let back_y = front_y + row_dir * gap_y;

                // Zone coordinates for animations
                state.zone_centers.insert((pidx, "deck".into()), Pos2::new(cx + gap_x * 2.5, front_y));
                state.zone_centers.insert((pidx, "drop".into()), Pos2::new(cx + gap_x * 2.5, back_y));
                state.zone_centers.insert((pidx, "damage".into()), Pos2::new(cx - gap_x * 2.5, front_y));
                state.zone_centers.insert((pidx, "trigger".into()), Pos2::new(cx + gap_x * 3.55, front_y));
                state.zone_centers.insert((pidx, "hand".into()), Pos2::new(cx, if pidx == 0 { full_rect.bottom() - 56.0 } else { full_rect.top() + 36.0 }));

                let circle_pos = |cn: &str| -> Pos2 {
                    match cn {
                        "FL" => Pos2::new(cx - gap_x, front_y),
                        "VC" => Pos2::new(cx, front_y),
                        "FR" => Pos2::new(cx + gap_x, front_y),
                        "BL" => Pos2::new(cx - gap_x, back_y),
                        "BC" => Pos2::new(cx, back_y),
                        "BR" => Pos2::new(cx + gap_x, back_y),
                        "A1" => Pos2::new(cx - gap_x * 2.0, front_y),
                        "A2" => Pos2::new(cx + gap_x * 2.0, front_y),
                        "A3" => Pos2::new(cx - gap_x * 2.0, back_y),
                        "A4" => Pos2::new(cx + gap_x * 2.0, back_y),
                        _ => Pos2::new(cx, center_y),
                    }
                };

                for cn in &p.circle_list {
                    let pos = circle_pos(cn);
                    let rect = Rect::from_center_size(pos, Vec2::new(card_w, card_h));
                    state.circle_rects.insert((pidx, cn.clone()), rect);

                    // Draw circle base ring
                    let ring_col = if cn == "VC" {
                        Color32::from_rgb(255, 195, 70)
                    } else if cn.starts_with('A') {
                        Color32::from_rgb(80, 235, 130)
                    } else {
                        Color32::from_rgb(70, 120, 200)
                    };
                    painter.rect_filled(rect, 6.0, Color32::from_rgba_unmultiplied(20, 28, 52, 165));
                    painter.rect_stroke(rect, 6.0, Stroke::new(1.5, ring_col.linear_multiply(0.55)), egui::StrokeKind::Inside);
                    painter.text(rect.center(), egui::Align2::CENTER_CENTER, cn, egui::FontId::proportional(14.0), ring_col.linear_multiply(0.4));

                    // Gift marker badges
                    if let Some(ms) = p.markers.get(cn) {
                        if let Some(first) = ms.first() {
                            let badge = format!("{}×{}", first.clan.label().chars().next().unwrap_or('G'), ms.len());
                            let bcol = match first.clan {
                                GiftType::Force => Color32::from_rgb(70, 175, 255),
                                GiftType::Accel => Color32::from_rgb(80, 235, 130),
                                GiftType::Protect => Color32::from_rgb(255, 220, 80),
                            };
                            painter.rect_filled(Rect::from_min_size(rect.left_top() + Vec2::new(2.0, 2.0), Vec2::new(34.0, 15.0)), 3.0, bcol);
                            painter.text(rect.left_top() + Vec2::new(19.0, 9.5), egui::Align2::CENTER_CENTER, badge, egui::FontId::proportional(9.5), Color32::BLACK);
                        }
                    }

                    // Highlight circle if target choice
                    if circle_hl.contains(&(pidx, cn.clone())) {
                        let glow = COL_SELECT.linear_multiply(0.65 + 0.35 * pulse);
                        painter.rect_stroke(rect.expand(4.0), 8.0, Stroke::new(3.5, glow), egui::StrokeKind::Outside);
                        let resp = ui.interact(rect, egui::Id::new(("circ", pidx, cn)), egui::Sense::click());
                        if resp.clicked() {
                            if let Some(ref req) = state.req {
                                if let Some(idx) = req.options.iter().position(|o| o.circle.as_deref() == Some(cn.as_str())) {
                                    send_answer = Some(DecisionAnswer::Indices { seq: req.seq, indices: vec![idx], circle: Some(cn.clone()) });
                                }
                            }
                        }
                    }

                    // Draw unit card on circle
                    if let Some(card) = p.circles.get(cn) {
                        let is_act = effect_ready.contains(&card.uid);
                        let is_click = clickable.contains_key(&card.uid);
                        let is_ask = asking_uid == Some(card.uid);
                        let hl = if is_act {
                            Some(COL_EFFECT)
                        } else if is_ask {
                            Some(COL_STANDBY)
                        } else if is_click {
                            Some(if state.req.as_ref().map(|r| r.kind == DecisionKind::Select).unwrap_or(false) { COL_SELECT } else { COL_ACTION })
                        } else {
                            None
                        };
                        let resp = draw_card_on_board(ui, &painter, rect, card, hl, is_act, pulse, textures, ctx);
                        if resp.hovered() {
                            state.hover_card = Some(card.clone());
                            state.hover_effect_ready = is_act;
                        }
                        if resp.clicked() && is_click {
                            clicked_card_uid = Some(card.uid);
                        }
                    }
                }

                // Draw Zone Piles (Deck, Drop, Damage, Trigger, Ride/G)
                draw_zone_box(&painter, Pos2::new(cx + gap_x * 2.5, front_y), card_w * 0.78, card_h * 0.72, "DECK", &p.deck_count.to_string(), Color32::from_rgb(70, 120, 210));
                draw_zone_box(&painter, Pos2::new(cx + gap_x * 2.5, back_y), card_w * 0.78, card_h * 0.72, "DROP", &p.drop.len().to_string(), Color32::from_rgb(130, 100, 155));
                let dmg_fu = p.damage.iter().filter(|c| c.face_up).count();
                draw_zone_box(&painter, Pos2::new(cx - gap_x * 2.5, front_y), card_w * 0.78, card_h * 0.72, "DAMAGE", &format!("{} ({}▲)", p.damage.len(), dmg_fu), Color32::from_rgb(205, 85, 80));
                if snap.format == Format::Premium {
                    draw_zone_box(&painter, Pos2::new(cx - gap_x * 2.5, back_y), card_w * 0.78, card_h * 0.72, "G ZONE", &format!("{}▲/{}▼", p.gzone_up.len(), p.gzone_down.len()), Color32::from_rgb(210, 155, 55));
                } else {
                    draw_zone_box(&painter, Pos2::new(cx - gap_x * 2.5, back_y), card_w * 0.78, card_h * 0.72, "RIDE", &p.ridedeck.len().to_string(), Color32::from_rgb(90, 180, 165));
                }

                // Trigger check card display
                if let Some(tc) = p.trigger.last() {
                    let trect = Rect::from_center_size(Pos2::new(cx + gap_x * 3.55, front_y), Vec2::new(card_w * 0.92, card_h * 0.92));
                    let resp = draw_card_on_board(ui, &painter, trect, tc, Some(COL_STANDBY), false, pulse, textures, ctx);
                    if resp.hovered() {
                        state.hover_card = Some(tc.clone());
                        state.hover_effect_ready = false;
                    }
                }
            }

            // Guardian Circle (center)
            let gc_cards: Vec<&CardSnap> = snap.players[0].gc.iter().chain(snap.players[1].gc.iter()).collect();
            for (i, gc) in gc_cards.iter().enumerate() {
                let off = (i as f32 - (gc_cards.len() as f32 - 1.0) * 0.5) * (card_w * 0.92);
                let grect = Rect::from_center_size(Pos2::new(cx + off, center_y), Vec2::new(card_w * 0.85, card_h * 0.85));
                let resp = draw_card_on_board(ui, &painter, grect, gc, Some(COL_SELECT), false, pulse, textures, ctx);
                if resp.hovered() {
                    state.hover_card = Some((*gc).clone());
                    state.hover_effect_ready = false;
                }
            }

            // Player 0 Hand Fan along bottom
            let hand = &snap.players[0].hand;
            if !hand.is_empty() {
                let hw = (card_w * 1.02).min((full_rect.width() - 60.0) / hand.len().max(1) as f32 - 6.0);
                let hh = hw * 1.38;
                let total_hw = hand.len() as f32 * (hw + 6.0);
                let start_x = cx - total_hw * 0.5 + hw * 0.5;
                let hy = full_rect.bottom() - hh * 0.55 - 6.0;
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
                    let rect = Rect::from_center_size(Pos2::new(start_x + i as f32 * (hw + 6.0), hy - if is_picked { 12.0 } else { 0.0 }), Vec2::new(hw, hh));
                    let resp = draw_card_on_board(ui, &painter, rect, hc, hl, is_act, pulse, textures, ctx);
                    if resp.hovered() {
                        state.hover_card = Some(hc.clone());
                        state.hover_effect_ready = is_act;
                    }
                    if resp.clicked() && is_click {
                        clicked_card_uid = Some(hc.uid);
                    }
                }
            }

            // Paint animations overlay (flights, arrows, popups, banners, particles)
            state.anims.paint_overlays(&painter, full_rect, textures, ctx);
        });

    // Handle clicking a card on the board or hand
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

    // Per-card Action Menu modal (for EFFECT READY or multi-option cards)
    if let (Some(uid), Some(ref req)) = (state.card_menu_uid, state.req.clone()) {
        let matching: Vec<(usize, &DecisionOption)> = req.options.iter().enumerate().filter(|(_, o)| o.card_uid == Some(uid)).collect();
        if !matching.is_empty() {
            egui::Window::new("Card Actions")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    for (i, o) in matching {
                        let fill = if o.kind == "act" { Color32::from_rgb(185, 85, 0) } else { Color32::from_rgb(45, 70, 105) };
                        if ui.add(egui::Button::new(RichText::new(&o.label).color(Color32::WHITE)).fill(fill).min_size(Vec2::new(300.0, 34.0))).clicked() {
                            send_answer = Some(DecisionAnswer::Indices { seq: req.seq, indices: vec![i], circle: None });
                            state.card_menu_uid = None;
                        }
                    }
                    if ui.button("Cancel").clicked() {
                        state.card_menu_uid = None;
                    }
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
            ui.label(RichText::new("For partially-automated scraped cards (all actions logged):").small().weak());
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
                for u in snap.players[0].circles.values() {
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

fn draw_zone_box(painter: &egui::Painter, center: Pos2, w: f32, h: f32, title: &str, count: &str, color: Color32) {
    let rect = Rect::from_center_size(center, Vec2::new(w, h));
    painter.rect_filled(rect, 5.0, Color32::from_rgba_unmultiplied(18, 22, 38, 220));
    painter.rect_stroke(rect, 5.0, Stroke::new(1.5, color), egui::StrokeKind::Inside);
    painter.text(center - Vec2::new(0.0, 10.0), egui::Align2::CENTER_CENTER, title, egui::FontId::proportional(10.0), color);
    painter.text(center + Vec2::new(0.0, 8.0), egui::Align2::CENTER_CENTER, count, egui::FontId::proportional(13.0), Color32::WHITE);
}

#[allow(clippy::too_many_arguments)]
fn draw_card_on_board(
    ui: &mut Ui,
    painter: &egui::Painter,
    rect: Rect,
    card: &CardSnap,
    highlight: Option<Color32>,
    effect_ready: bool,
    pulse: f32,
    textures: &mut TextureCache,
    ctx: &egui::Context,
) -> egui::Response {
    let draw_rect = if card.rest {
        Rect::from_center_size(rect.center(), Vec2::new(rect.height() * 0.84, rect.width() * 0.84))
    } else {
        rect
    };

    if let Some(hl) = highlight {
        let alpha = 0.55 + 0.45 * pulse;
        painter.rect_stroke(draw_rect.expand(4.0), 8.0, Stroke::new(4.0, hl.linear_multiply(alpha)), egui::StrokeKind::Outside);
    }

    let tex = if card.face_up {
        textures.get_or_load(ctx, &card.id, &card.image)
    } else {
        textures.get_back(ctx)
    };
    if let Some(th) = tex {
        painter.image(th.id(), draw_rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
    } else {
        painter.rect_filled(draw_rect, 5.0, Color32::from_rgb(38, 52, 82));
        if card.face_up {
            painter.text(draw_rect.center(), egui::Align2::CENTER_CENTER, format!("G{}\n{}", card.grade, card.name.chars().take(10).collect::<String>()), egui::FontId::proportional(10.0), Color32::WHITE);
        }
    }

    // Live power pill on field units
    if card.zone == "field" && card.face_up {
        let (lbl, bg, fg) = if card.circle.as_deref() == Some("GC") {
            (format!("SHD {}", fmt_power(card.shield)), Color32::from_rgba_unmultiplied(15, 35, 65, 225), Color32::from_rgb(170, 230, 255))
        } else {
            let mut s = fmt_power(card.power);
            if card.critical > 1 { s.push_str(&format!(" C{}", card.critical)); }
            let fg_c = if card.is_attacking {
                Color32::from_rgb(255, 130, 110)
            } else if card.power > card.base_power {
                Color32::from_rgb(110, 255, 130)
            } else {
                Color32::WHITE
            };
            (s, Color32::from_rgba_unmultiplied(10, 12, 22, 225), fg_c)
        };
        let pill = Rect::from_center_size(Pos2::new(draw_rect.center().x, draw_rect.bottom() - 9.0), Vec2::new(draw_rect.width() - 4.0, 17.0));
        painter.rect_filled(pill, 4.0, bg);
        painter.text(pill.center(), egui::Align2::CENTER_CENTER, lbl, egui::FontId::proportional(10.5), fg);
    }

    // Pulsing EFFECT READY badge
    if effect_ready {
        let badge = Rect::from_center_size(Pos2::new(draw_rect.center().x, draw_rect.top() + 9.0), Vec2::new(draw_rect.width() - 2.0, 15.0));
        painter.rect_filled(badge, 3.0, Color32::from_rgba_unmultiplied(255, 125, 10, (195.0 + 60.0 * pulse) as u8));
        painter.text(badge.center(), egui::Align2::CENTER_CENTER, "EFFECT READY", egui::FontId::proportional(8.8), Color32::BLACK);
    }

    ui.interact(draw_rect, egui::Id::new(("card", card.uid)), egui::Sense::click())
}
