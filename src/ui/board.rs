use crate::cards::{AbilityKind, CardType, Format, GiftType};
use crate::engine::protocol::{
    AnimEvent, CardSnap, DecisionAnswer, DecisionKind, DecisionOption, DecisionRequest,
    EngineSnapshot, GameMode, PlayerSnap, ManualCmd,
};
use crate::ui::anim::AnimManager;
use crate::engine::watcher::{EffectWatch, WatchState};
use crate::ui::card_inspector::{draw_card_inspector_snap, drawable, state_look};
use crate::ui::render3d::{
    draw_card_slab_3d, draw_holo_ring_3d, draw_hologram_standee_3d, draw_light_pillar_3d,
    draw_quad_3d, poly_bounds, Camera3D, CameraPreset, Vec3,
};
use crate::ui::textures::TextureCache;
use crate::ui::theme;
use egui::{Color32, Pos2, Rect, RichText, ScrollArea, Stroke, Vec2};
use std::collections::{HashMap, HashSet};
use std::f32::consts::PI;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

const COL_ACTION: Color32 = Color32::from_rgb(55, 255, 110);   // Green: legal play
const COL_EFFECT: Color32 = Color32::from_rgb(255, 145, 20);   // Orange: EFFECT READY
const COL_STANDBY: Color32 = Color32::from_rgb(255, 220, 50);  // Gold: AUTO / yes-no
const COL_SELECT: Color32 = Color32::from_rgb(65, 210, 255);   // Cyan: pick target
const COL_PICKED: Color32 = Color32::from_rgb(245, 70, 225);   // Magenta: selected

/// A card whose picture is not there (yet) shows its name.
fn name_card(p: &egui::Painter, card: Rect, name: &str) {
    let font = theme::display((card.width() / 7.0).clamp(10.0, 17.0));
    let mut job = egui::text::LayoutJob::simple(drawable(name), font, Color32::WHITE, card.width() * 0.88);
    job.wrap.max_rows = 4;
    job.halign = egui::Align::Center;
    let text = p.layout_job(job);
    // between the power of a unit at the top and what is going on with it across the middle
    let top = (card.center().y - 12.0 - text.size().y).max(card.top() + 13.0);
    p.galley(Pos2::new(card.center().x, top), text, Color32::WHITE);
}

/// The pile next to the damage zone: the G zone in Premium, where nobody has a ride deck, and
/// the ride deck in Standard.
fn side_pile(format: Format, p: &PlayerSnap) -> (String, Vec<CardSnap>) {
    match format {
        Format::Premium => ("My G Zone".into(), p.gzone_up.iter().chain(&p.gzone_down).cloned().collect()),
        Format::Standard => ("My Ride Deck".into(), p.ridedeck.clone()),
    }
}

/// Find a card anywhere in the snapshot by uid.
fn find_card(snap: &EngineSnapshot, uid: u64) -> Option<CardSnap> {
    for p in &snap.players {
        let zones: [&Vec<CardSnap>; 6] = [&p.hand, &p.crest, &p.soul, &p.drop, &p.damage, &p.trigger];
        for z in zones {
            if let Some(c) = z.iter().find(|c| c.uid == uid) { return Some(c.clone()); }
        }
        if let Some(c) = p.circles.values().chain(&p.mate).chain(&p.order).chain(&p.gc).chain(&p.gzone_up).chain(&p.gzone_down).chain(p.locked.values()).chain(p.other_zones.iter().flat_map(|z| &z.1)).chain(p.circles.values().flat_map(|c| &c.under)).find(|c| c.uid == uid) { return Some(c.clone()); }
    }
    None
}

/// Whose unit is it? An effect can let a unit attack in the other player's turn.
fn side_of(snap: &EngineSnapshot, uid: u64) -> Option<usize> {
    snap.players.iter().position(|p| p.circles.values().chain(&p.mate).any(|c| c.uid == uid))
}

/// May the viewer see its face? Both players know the cards in the damage zone and the locked
/// ones (4.11.2.1, 4.9.3.1), and everyone their own.
fn is_known(c: &CardSnap, viewer: usize) -> bool {
    c.id != "__back__" && (c.face_up || c.owner == viewer || matches!(c.zone.as_str(), "damage" | "locked" | "order"))
}

/// Nobody reads a question and answers it this fast.
const TOO_EARLY: Duration = Duration::from_millis(350);

pub struct BoardUiState {
    pub snapshot: Option<EngineSnapshot>,
    pub req: Option<DecisionRequest>,
    /// when the question came up
    pub asked_at: Instant,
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
    /// why the match cannot go on, if it did not end by itself
    pub ended: String,
    /// online: status line, chat log and the line being typed
    pub net_status: String,
    pub chat_log: Vec<String>,
    pub chat_input: String,
    pub chat_out: Option<String>,
    pub menu_open: bool,
    pub show_log: bool,
    /// the effect watcher's list; shares its place with the log
    pub show_effects: bool,
    /// zone whose cards the by-hand panel lists
    pub manual_zone: usize,
    /// hand card lifted under the pointer last frame
    pub hand_hover: Option<u64>,
    /// card whose action button is under the pointer (its source glows)
    pub action_hover: Option<u64>,
    /// how the table is laid out right now
    pub table: Layout,
}

impl BoardUiState {
    pub fn new() -> Self {
        BoardUiState {
            snapshot: None,
            req: None,
            asked_at: Instant::now(),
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
            ended: String::new(),
            net_status: String::new(),
            chat_log: Vec::new(),
            chat_input: String::new(),
            chat_out: None,
            menu_open: false,
            show_log: false,
            show_effects: true,
            manual_zone: 0,
            hand_hover: None,
            action_hover: None,
            table: Layout::PLAIN,
        }
    }

    /// The game says how things stand, and what it wants to know.
    pub fn show(&mut self, mut snapshot: EngineSnapshot, mut req: Option<DecisionRequest>, anims: Vec<AnimEvent>) {
        // card names have signs that the game's fonts do not have
        let plain = |s: &mut String| if !s.is_ascii() { *s = drawable(s); };
        snapshot.log_lines.iter_mut().for_each(plain);
        for w in &mut snapshot.effects { plain(&mut w.name); w.reasons.iter_mut().for_each(plain); }
        if let Some(r) = &mut req {
            plain(&mut r.prompt);
            for o in &mut r.options { plain(&mut o.label); plain(&mut o.short); plain(&mut o.detail); }
        }
        // cards picked for one question do not answer the next one
        if req.as_ref().map(|r| r.seq) != self.req.as_ref().map(|r| r.seq) {
            self.picked.clear();
            self.card_menu_uid = None;
            self.asked_at = Instant::now();
        }
        if snapshot.over { self.ended.clear(); }
        self.snapshot = Some(snapshot);
        self.req = req;
        self.ingest_anims(anims);
    }

    /// Is this click meant for the question on the screen? The second click of a double-click on
    /// "OK" lands on the "No" of the next question, which has only just come up.
    fn meant(&self, answer: &DecisionAnswer) -> bool {
        !matches!(answer, DecisionAnswer::Indices { .. }) || self.asked_at.elapsed() >= TOO_EARLY
    }

    /// The match cannot go on: say why, and ask nothing more.
    pub fn end(&mut self, why: String) {
        self.req = None;
        if let Some(s) = self.snapshot.as_mut().filter(|s| !s.over) {
            s.over = true;
            s.winner = None;
            self.ended = why;
        }
    }

    pub fn ingest_anims(&mut self, events: Vec<AnimEvent>) {
        // alone at the table, both hands are mine
        let events = if self.solo { events } else { crate::net::filter_anims_for(events, self.local_player) };
        let at = self.snapshot.as_ref().map_or(Layout::PLAIN, Layout::of);
        for ev in events {
            match ev {
                AnimEvent::CardMoved { card_id, image, owner, from_zone, from_circle, to_zone, to_circle, face_up, .. } => {
                    let from = at.pos(owner, &from_zone, from_circle.as_deref());
                    let to = at.pos(owner, &to_zone, to_circle.as_deref());
                    self.anims.spawn_flight(card_id, image, from, to, face_up);
                    if to_zone == "field" {
                        let col = if to_circle.as_deref() == Some("VC") { [255, 210, 70] } else { [80, 200, 255] };
                        self.anims.spawn_shockwave(to, col, 1.55, 0.55);
                    }
                }
                AnimEvent::AttackLunge { attacker_owner, attacker_circle, target_owner, target_circle } => {
                    let from = at.pos(attacker_owner, "field", Some(&attacker_circle));
                    let to = at.pos(target_owner, "field", Some(&target_circle));
                    self.anims.spawn_attack_beam(from, to);
                    self.anims.spawn_shockwave(to, [255, 110, 45], 1.85, 0.6);
                }
                AnimEvent::TriggerReveal { player, trigger, .. } => {
                    let center = at.pos(player, "trigger", None);
                    self.anims.spawn_burst(center, trigger.color(), 28, 3.8);
                    self.anims.spawn_shockwave(center, trigger.color(), 2.6, 0.78);
                    if trigger == crate::cards::TriggerType::Over {
                        self.anims.trigger_shake(12.0, 0.5);
                    }
                }
                AnimEvent::PowerPopup { owner, circle, text, color } => {
                    let mut pos = at.pos(owner, "field", Some(&circle));
                    pos.y += 1.4;
                    self.anims.spawn_popup(pos, drawable(&text), color);
                }
                AnimEvent::Banner { title, subtitle, color, duration } => {
                    let is_stride = title.contains("STRIDE");
                    self.anims.spawn_banner(drawable(&title), drawable(&subtitle), color, duration);
                    if is_stride {
                        self.anims.spawn_shockwave(at.pos(0, "field", Some("VC")), [255, 170, 50], 3.8, 1.0);
                    }
                }
                AnimEvent::EffectActivated { owner, circle, .. } => {
                    let pos = at.pos(owner, "field", circle.as_deref());
                    self.anims.spawn_burst(pos, [255, 155, 35], 20, 3.1);
                    self.anims.spawn_shockwave(pos, [255, 145, 20], 2.1, 0.65);
                }
                AnimEvent::EffectReady { owner, circle, card_name } => {
                    // the watcher found a newly usable effect: point at the card
                    if owner == self.local_player {
                        let mut pos = at.pos(owner, if circle.is_some() { "field" } else { "hand" }, circle.as_deref());
                        self.anims.spawn_shockwave(pos, [120, 255, 160], 1.7, 0.7);
                        pos.y += 1.7;
                        self.anims.spawn_popup(pos, format!("EFFECT READY: {}", drawable(&card_name)), [140, 255, 170]);
                    }
                }
                AnimEvent::DamageImpact { owner } => {
                    let pos = at.pos(owner, "field", Some("VC"));
                    self.anims.spawn_burst(pos, [255, 70, 50], 30, 4.2);
                    self.anims.spawn_shockwave(pos, [255, 70, 50], 2.8, 0.68);
                    self.anims.trigger_shake(10.0, 0.42);
                }
            }
        }
    }
}

/// Where everything lies on the table: P0 at +Z near the camera, P1 mirrored at -Z. Accel circles
/// all belong to the front row, so the columns close up for them and the piles beside it stay free.
/// Both players share the columns.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layout {
    /// from the middle of one column to the next
    gap: f32,
    /// from the middle of the table to the piles beside it
    side: f32,
}

impl Layout {
    const PLAIN: Layout = Layout { gap: 1.95, side: 4.35 };

    pub fn of(snap: &EngineSnapshot) -> Self {
        let accel = snap.players.iter().map(|p| p.circle_list.iter().filter(|c| c.starts_with('A')).count()).max().unwrap_or(0);
        match accel.div_ceil(2) {
            0 => Self::PLAIN,
            n => Layout { gap: 3.8 / (1.44 + n as f32), side: 4.45 },
        }
    }

    /// Size of the circles and of the cards on them, against a table without Accel circles.
    fn ring(&self) -> f32 { (self.gap / Self::PLAIN.gap).powf(0.7) }
    fn card(&self) -> f32 { (self.gap / 1.386).min(1.0) }

    pub fn pos(&self, owner: usize, zone: &str, circle: Option<&str>) -> Vec3 {
        let s = if owner == 0 { 1.0f32 } else { -1.0f32 };
        let front_z = s * 2.15;
        let back_z = s * 4.45;
        let col = s * self.gap;
        let side = s * self.side;
        if zone == "field" {
            let cn = circle.unwrap_or("VC");
            // first left of the leftmost circle, second right of the rightmost, and so on
            if let Some(n) = cn.strip_prefix('A').and_then(|n| n.parse::<usize>().ok()).filter(|n| *n > 0) {
                let out = col * (1 + n.div_ceil(2)) as f32;
                return Vec3::new(if n % 2 == 1 { -out } else { out }, 0.08, front_z);
            }
            return match cn {
                "FL" => Vec3::new(-col, 0.08, front_z),
                "VC" => Vec3::new(0.0, 0.14, front_z),
                "FR" => Vec3::new(col, 0.08, front_z),
                "BL" => Vec3::new(-col, 0.08, back_z),
                "BC" => Vec3::new(0.0, 0.08, back_z),
                "BR" => Vec3::new(col, 0.08, back_z),
                "GC" => Vec3::new(0.0, 0.16, s * 0.45),
                _ => Vec3::new(0.0, 0.08, front_z),
            };
        }
        match zone {
            "deck" => Vec3::new(side, 0.12, front_z),
            "drop" => Vec3::new(side, 0.10, back_z),
            "damage" => Vec3::new(-side, 0.08, front_z + s * 0.8),
            "ridedeck" | "gzone" => Vec3::new(-side, 0.10, back_z),
            "trigger" => Vec3::new(s * 6.05, 0.55, front_z - s * 0.6),
            "hand" => Vec3::new(0.0, 0.65, s * 6.8),
            _ => Vec3::new(0.0, 0.1, front_z),
        }
    }
}

/// Matches an EffectWatch row to the exact option in the active DecisionRequest:
/// - normal ACT / order / blitz during an Action request
/// - resolving AUTO choice during a standby Select request ("Choose an automatic ability to resolve")
fn matching_option(req: &DecisionRequest, w: &EffectWatch) -> Option<usize> {
    if req.kind == DecisionKind::Select && req.standby {
        if w.kind != AbilityKind::Auto { return None; }
        let want = drawable(&format!("{}: {}", w.name, w.text));
        return req.options.iter().position(|o| {
            o.kind == "select" && o.card_uid == Some(w.uid) && o.label == want
        });
    }
    if req.kind != DecisionKind::Select {
        return req.options.iter().position(|o| {
            o.card_uid == Some(w.uid) && match w.ability {
                Some(a) => o.kind == "act" && o.ai_idx == Some(a),
                None => o.kind == "order" || o.kind == "blitz",
            }
        });
    }
    None
}

/// True when the active standby Yes/No request is asking whether to resolve this exact AUTO ability.
fn asking_this_auto(req: &DecisionRequest, w: &EffectWatch) -> bool {
    if req.kind != DecisionKind::YesNo || !req.standby || req.source_uid != Some(w.uid) || w.kind != AbilityKind::Auto {
        return false;
    }
    let text = drawable(&w.text);
    !text.is_empty() && req.prompt.contains(&text)
}

/// Human-readable status note for a `WatchState::Used` ability, distinguishing fight vs turn limits.
fn used_note(reasons: &[String]) -> &'static str {
    if reasons.iter().any(|r| r.contains("this fight")) {
        "Already used this fight"
    } else {
        "Can be used again next turn"
    }
}

/// One line of the Effects panel. A ready ACT/order or standby AUTO option starts when clicked.
#[allow(clippy::too_many_arguments)]
fn effect_row(ui: &mut egui::Ui, w: &EffectWatch, copies: usize, snap: &EngineSnapshot, state: &mut BoardUiState, send: &mut Option<DecisionAnswer>, col: Color32, pulse: f32, row_w: f32) {
    let option = state.req.as_ref().and_then(|r| matching_option(r, w));
    let asking = state.req.as_ref().is_some_and(|r| asking_this_auto(r, w));
    let usable = (w.state == WatchState::Ready && option.is_some())
        || (w.kind == AbilityKind::Auto && state.req.as_ref().is_some_and(|r| r.kind == DecisionKind::Select && r.standby) && option.is_some());
    let fill = if asking {
        Color32::from_rgba_unmultiplied(150, 122, 10, (95.0 + 60.0 * pulse) as u8)
    } else if usable {
        Color32::from_rgba_unmultiplied(185, 86, 6, (105.0 + 65.0 * pulse) as u8)
    } else {
        Color32::from_rgba_unmultiplied(255, 255, 255, 9)
    };
    let border = if asking {
        theme::a(COL_STANDBY, 225)
    } else if usable {
        theme::a(COL_EFFECT, 220)
    } else {
        theme::a(col, 65)
    };
    let note_col = if asking { COL_STANDBY } else if usable { COL_EFFECT } else { col };
    let resp = egui::Frame::NONE
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, border))
        .corner_radius(4.0)
        .inner_margin(egui::Margin::symmetric(6, 4))
        .show(ui, |ui| {
            ui.set_width((row_w - 14.0).max(120.0));
            ui.label(RichText::new(format!("{}{}  ({}, {})", w.name, if copies > 1 { format!(" x{}", copies) } else { String::new() }, w.kind.tag(), w.zone)).size(13.0).strong().color(Color32::WHITE));
            let line = if asking {
                "Resolving now — choose Yes or No".to_string()
            } else if usable && w.kind == AbilityKind::Auto {
                "Click to resolve this effect now".to_string()
            } else {
                match w.state {
                    WatchState::Blocked => w.reasons.join("; "),
                    WatchState::Ready if usable => "Click to use it now".to_string(),
                    WatchState::Ready => "Waiting for resolution".to_string(),
                    WatchState::Active => "Applying now".to_string(),
                    WatchState::Used => used_note(&w.reasons).to_string(),
                    WatchState::Armed | WatchState::Manual => w.timing.clone(),
                }
            };
            ui.label(RichText::new(line).size(12.0).color(note_col));
            if w.by_hand.is_some() {
                ui.label(RichText::new("Part of this effect is done by hand").size(11.5).color(state_look(WatchState::Manual).1));
            }
        })
        .response
        .interact(egui::Sense::click());
    if resp.hovered() {
        state.action_hover = Some(w.uid);
        if let Some(c) = find_card(snap, w.uid) {
            state.hover_card = Some(c);
            state.hover_effect_ready = usable;
        }
    }
    if resp.clicked() && usable {
        if let (Some(i), Some(r)) = (option, state.req.as_ref()) {
            *send = Some(DecisionAnswer::Indices { seq: r.seq, indices: vec![i], circle: None });
            state.picked.clear();
        }
    }
    ui.add_space(2.0);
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
    // Keep repainting so the table animates smoothly
    ctx.request_repaint();

    let Some(snap) = state.snapshot.clone() else {
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
            let r = ui.max_rect();
            theme::paint_backdrop(ui.painter(), r, state.anims.time);
            ui.vertical_centered(|ui| {
                ui.add_space(r.height() * 0.38);
                ui.label(RichText::new("PREPARING THE FIGHT...").font(theme::display(30.0)).color(theme::ICE));
                if !state.net_status.is_empty() {
                    ui.add_space(10.0);
                    ui.label(RichText::new(&state.net_status).size(16.0).color(Color32::from_rgb(120, 235, 165)));
                }
                ui.add_space(16.0);
                if theme::chevron_button(ui, "Back to Lobby", Vec2::new(200.0, 38.0), theme::CYAN).clicked() {
                    *return_to_lobby = true;
                }
            });
        });
        return;
    };

    // the columns slide together when an Accel circle comes
    let (want, k) = (Layout::of(&snap), (dt * 6.0).min(1.0));
    state.table.gap += (want.gap - state.table.gap) * k;
    state.table.side += (want.side - state.table.side) * k;

    if state.solo && state.auto_flip {
        if let Some(r) = &state.req {
            state.local_player = r.player;
        }
    }
    let me_idx = state.local_player;
    let opp_idx = 1 - me_idx;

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
    state.hover_card = None;
    state.hover_effect_ready = false;

    let screen = ctx.screen_rect();
    let t = state.anims.time;
    let pulse = (t * 5.2).sin() * 0.5 + 0.5;

    // ───────────────────────────── table ─────────────────────────────
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE.fill(theme::TEAL_DEEP))
        .show(ctx, |ui| {
            let full_rect = ui.max_rect();
            let drag_resp = ui.interact(full_rect, egui::Id::new("cam_orbit_drag"), egui::Sense::drag());
            if drag_resp.dragged_by(egui::PointerButton::Secondary) {
                state.cam_yaw = (state.cam_yaw - drag_resp.drag_delta().x * 0.006).clamp(-0.65, 0.65);
            }

            let base_orbit = if me_idx == 1 { PI } else { 0.0 };
            let breathe_yaw = base_orbit + state.cam_yaw + (t * 0.25).sin() * 0.015;
            // the hand covers the bottom of the screen, so aim the table a little higher
            let table_rect = Rect::from_min_max(full_rect.min, Pos2::new(full_rect.max.x, full_rect.max.y - full_rect.height() * 0.08));
            let cam = Camera3D::from_preset(table_rect, state.cam_preset, breathe_yaw, state.anims.zoom_punch, state.anims.shake_offset());
            let painter = ui.painter().clone();
            let at = state.table;
            let (ring_k, card_k) = (at.ring(), at.card());

            theme::paint_backdrop(&painter, full_rect, t);

            // Table surface with dual-team Dear Days / CFO arena edge glow
            let hw = 6.9f32;
            let hd = 6.0f32;
            let mat = [Vec3::new(-hw, 0.0, -hd), Vec3::new(hw, 0.0, -hd), Vec3::new(hw, 0.0, hd), Vec3::new(-hw, 0.0, hd)];
            let mat_edge = [Vec3::new(-hw, 0.0, hd), Vec3::new(hw, 0.0, hd), Vec3::new(hw, -0.32, hd), Vec3::new(-hw, -0.32, hd)];
            draw_quad_3d(&painter, &cam, mat_edge, Color32::from_rgb(8, 26, 38), Stroke::new(1.2_f32, theme::a(theme::RED_TEAM, 175)));
            draw_quad_3d(&painter, &cam, mat, Color32::from_rgba_unmultiplied(6, 38, 52, 222), Stroke::new(2.2_f32, Color32::from_rgb(78, 218, 242)));
            theme::table_grid(&painter, &cam, hw - 0.2, hd - 0.2, t);
            // team-colored outer energy rails (warm crimson near you, cool cobalt far side)
            for (z, col) in [(-hd + 0.26, theme::BLUE_TEAM), (hd - 0.26, theme::RED_TEAM)] {
                if let (Some((p0, _)), Some((p1, _))) = (cam.project(Vec3::new(-hw + 0.25, 0.015, z)), cam.project(Vec3::new(hw - 0.25, 0.015, z))) {
                    painter.line_segment([p0, p1], Stroke::new(5.5_f32, theme::a(col, 65)));
                    painter.line_segment([p0, p1], Stroke::new(1.8_f32, theme::a(col, 225)));
                }
            }
            // centre line with glowing aura & end nodes
            if let (Some((a, _)), Some((b, _))) = (cam.project(Vec3::new(-hw, 0.02, 0.0)), cam.project(Vec3::new(hw, 0.02, 0.0))) {
                painter.line_segment([a, b], Stroke::new(9.0_f32, Color32::from_rgba_unmultiplied(70, 220, 255, 42)));
                painter.line_segment([a, b], Stroke::new(1.8_f32, Color32::from_rgb(180, 245, 255)));
                painter.circle_filled(a, 3.5, theme::CYAN);
                painter.circle_filled(b, 3.5, theme::CYAN);
            }
            // guardian circle in the middle
            let g_target = drag_targets.contains_key("GC");
            let g_strong = snap.battle.is_some() || g_target;
            let g_col = if g_target { COL_SELECT.linear_multiply(0.8 + 0.2 * pulse) } else { Color32::from_rgb(80, 170, 255) };
            theme::circle_emblem(&painter, &cam, Vec3::new(0.0, 0.02, 0.0), 0.95, "G", g_col, t, g_strong);
            if g_target {
                draw_light_pillar_3d(&painter, &cam, Vec3::new(0.0, 0.03, 0.0), 0.9, 2.2, COL_SELECT, (70.0 + 45.0 * pulse) as u8);
                if let Some((sp, _)) = cam.project(Vec3::new(0.0, 0.02, 0.0)) {
                    let mut hit = Rect::from_center_size(sp, Vec2::new(60.0, 50.0));
                    for (dx, dz) in [(0.95, 0.0), (-0.95, 0.0), (0.0, 0.95), (0.0, -0.95)] {
                        if let Some((ep, _)) = cam.project(Vec3::new(dx, 0.02, dz)) {
                            hit.extend_with(ep);
                        }
                    }
                    if pointer_pos.is_some_and(|p| hit.expand(10.0).contains(p)) {
                        let gp = state.req.as_ref().map(|r| r.player).unwrap_or(me_idx);
                        state.drag_hover = Some((gp, "GC".to_string()));
                        painter.circle_stroke(sp, 50.0, Stroke::new(4.0_f32, Color32::WHITE));
                    }
                }
            }

            // what a pile is and how many cards it has, along its front edge
            let name_pile = |pts: &[Pos2; 4], name: &str, n: usize| {
                let mut front = *pts;
                front.sort_by(|a, b| b.y.total_cmp(&a.y));
                let at = front[0].lerp(front[1], 0.5) - Vec2::new(0.0, 3.0);
                theme::outlined_text(&painter, at, egui::Align2::CENTER_BOTTOM, &format!("{} {}", name, n), theme::display((poly_bounds(pts).width() * 0.14).clamp(11.0, 17.0)), theme::ICE, Color32::from_rgb(0, 22, 34));
            };

            // Zones, circles and units (far side first)
            for pidx in [opp_idx, me_idx] {
                let p = &snap.players[pidx];
                let yaw_base = if pidx == 0 { 0.0 } else { PI };
                let s = if pidx == 0 { 1.0f32 } else { -1.0 };

                // zone plates
                let deck_wp = at.pos(pidx, "deck", None);
                let drop_wp = at.pos(pidx, "drop", None);
                let dmg_wp = at.pos(pidx, "damage", None);
                let side_wp = at.pos(pidx, if snap.format == Format::Premium { "gzone" } else { "ridedeck" }, None);
                let plate = if pidx == me_idx { Color32::from_rgb(108, 218, 248) } else { Color32::from_rgb(92, 192, 242) };
                let dmg_plate = if pidx == me_idx { Color32::from_rgb(235, 118, 108) } else { Color32::from_rgb(110, 175, 248) };
                theme::zone_plate(&painter, &cam, Vec3::new(deck_wp.x, 0.01, deck_wp.z), 1.5, 1.95, "", plate);
                theme::zone_plate(&painter, &cam, Vec3::new(drop_wp.x, 0.01, drop_wp.z), 1.5, 1.95, if p.drop.is_empty() { "DROP ZONE" } else { "" }, plate);
                let dmg_cz = dmg_wp.z - s * 1.05;
                theme::zone_plate(&painter, &cam, Vec3::new(dmg_wp.x, 0.01, dmg_cz), 1.7, 3.3, if p.damage.is_empty() { "DAMAGE ZONE" } else { "" }, dmg_plate);
                // subtle 6-slot ticks inside the damage zone plate
                for slot in 1..6 {
                    let sz = dmg_cz - 1.65 + slot as f32 * (3.3 / 6.0);
                    if let (Some((l, _)), Some((r, _))) = (cam.project(Vec3::new(dmg_wp.x - 0.72, 0.012, sz)), cam.project(Vec3::new(dmg_wp.x + 0.72, 0.012, sz))) {
                        painter.line_segment([l, r], Stroke::new(1.0_f32, theme::a(dmg_plate, 75)));
                    }
                }
                let side_label = if snap.format == Format::Premium { "G ZONE" } else { "RIDE DECK" };
                let side_count = if snap.format == Format::Premium { p.gzone_down.len() + p.gzone_up.len() } else { p.ridedeck.len() };
                theme::zone_plate(&painter, &cam, Vec3::new(side_wp.x, 0.01, side_wp.z), 1.5, 1.95, if side_count == 0 { side_label } else { "" }, theme::GOLD);

                for cn in &p.circle_list {
                    let wp = at.pos(pidx, "field", Some(cn));
                    let is_vc = cn == "VC";
                    let is_target = circle_hl.contains(&(pidx, cn.clone()));
                    let col = if is_target { COL_SELECT } else if is_vc { theme::VC_BLUE } else { theme::RG_GREEN };
                    let r_outer = ring_k * if is_vc { 1.02 } else { 0.84 };
                    theme::circle_emblem(&painter, &cam, Vec3::new(wp.x, 0.02, wp.z), r_outer, if is_vc { "V" } else { "R" }, col.linear_multiply(if is_target { 0.8 + 0.2 * pulse } else { 1.0 }), if pidx == 0 { t } else { -t }, is_target);

                    if is_target {
                        draw_light_pillar_3d(&painter, &cam, Vec3::new(wp.x, 0.03, wp.z), r_outer * 0.95, 2.2, COL_SELECT, (70.0 + 45.0 * pulse) as u8);
                        if let Some((sp, _)) = cam.project(wp) {
                            let mut hit = Rect::from_center_size(sp, Vec2::new(60.0, 50.0));
                            for (dx, dz) in [(r_outer, 0.0), (-r_outer, 0.0), (0.0, r_outer), (0.0, -r_outer)] {
                                if let Some((ep, _)) = cam.project(Vec3::new(wp.x + dx, 0.02, wp.z + dz)) {
                                    hit.extend_with(ep);
                                }
                            }
                            if drag_targets.contains_key(cn) && pointer_pos.is_some_and(|p| hit.expand(10.0).contains(p)) {
                                state.drag_hover = Some((pidx, cn.clone()));
                                painter.circle_stroke(sp, 48.0, Stroke::new(4.0_f32, Color32::WHITE));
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

                    // gift markers
                    if let Some(ms) = p.markers.get(cn) {
                        for (mi, m) in ms.iter().enumerate() {
                            let mcol = match m.clan {
                                GiftType::Force => Color32::from_rgb(255, 90, 70),
                                GiftType::Accel => Color32::from_rgb(80, 235, 130),
                                GiftType::Protect => Color32::from_rgb(255, 220, 80),
                            };
                            draw_holo_ring_3d(&painter, &cam, Vec3::new(wp.x, 0.05 + mi as f32 * 0.07, wp.z), r_outer * 1.1, t * 1.2, 12, 3.0, mcol, false);
                        }
                    }
                }

                // named markers (Dragontree and the like): their name on the circle's edge
                for (cn, ms) in &p.marks {
                    if ms.is_empty() || !p.circle_list.contains(cn) { continue; }
                    let wp = at.pos(pidx, "field", Some(cn));
                    let r_outer = ring_k * if cn == "VC" { 1.22 } else { 1.02 };
                    let mcol = Color32::from_rgb(190, 130, 255);
                    draw_holo_ring_3d(&painter, &cam, Vec3::new(wp.x, 0.05, wp.z), r_outer, -t, 10, 3.0, mcol, false);
                    if let Some((sp, _)) = cam.project(Vec3::new(wp.x, 0.05, wp.z - s * r_outer)) {
                        let mut names = ms.clone();
                        names.dedup();
                        let txt = if ms.len() > names.len() { format!("{} x{}", names.join(", "), ms.len()) } else { names.join(", ") };
                        theme::outlined_text(&painter, sp, egui::Align2::CENTER_CENTER, &txt.to_uppercase(), theme::display(13.0), mcol, Color32::BLACK);
                    }
                }

                // Arcana markers lie in the order zone
                if let Some(ms) = p.marks.get("arcana").filter(|m| !m.is_empty()) {
                    let side = if pidx == 0 { 1.0f32 } else { -1.0 };
                    let wp = Vec3::new(-side * 6.05, 0.1, side * 2.15);
                    let mut lines: Vec<(String, usize)> = Vec::new();
                    for m in ms { match lines.iter_mut().find(|l| l.0 == *m) { Some(l) => l.1 += 1, None => lines.push((m.clone(), 1)) } }
                    if let Some((sp, _)) = cam.project(Vec3::new(wp.x, 0.05, wp.z)) {
                        for (i, (n, k)) in lines.iter().enumerate() {
                            let txt = if *k > 1 { format!("{} x{}", n, k) } else { n.clone() };
                            theme::outlined_text(&painter, sp + egui::vec2(0.0, i as f32 * 14.0), egui::Align2::CENTER_CENTER, &txt.to_uppercase(), theme::display(12.0), Color32::from_rgb(120, 200, 255), Color32::BLACK);
                        }
                    }
                }

                // locked cards stay face down on their circle
                for (cn, lc) in &p.locked {
                    let wp = at.pos(pidx, "field", Some(cn));
                    let red = Color32::from_rgb(255, 70, 90);
                    let is_click = clickable.contains_key(&lc.uid);
                    let back = textures.get_back(ctx).map(|x| x.id());
                    if let Some(pts) = draw_card_slab_3d(&painter, &cam, wp, 1.22 * card_k, 1.71 * card_k, 0.045, yaw_base, -0.04, 0.0, back, Color32::from_rgb(70, 10, 20), if is_click { COL_SELECT } else { red }, Color32::from_rgb(150, 110, 120), true) {
                        let bounds = poly_bounds(&pts);
                        let resp = ui.interact(bounds, egui::Id::new(("lock3d", lc.uid)), egui::Sense::click());
                        if resp.hovered() { state.hover_card = Some(lc.clone()); state.hover_effect_ready = false; }
                        if resp.clicked() && is_click { clicked_card_uid = Some(lc.uid); }
                        // a black ring as the card's own art has it, and the word
                        painter.circle_stroke(bounds.center(), bounds.width() * 0.32, Stroke::new(5.0_f32, Color32::from_rgb(20, 0, 8)));
                        painter.circle_stroke(bounds.center(), bounds.width() * 0.32, Stroke::new(2.0_f32, red));
                        theme::outlined_text(&painter, bounds.center(), egui::Align2::CENTER_CENTER, lc.notes.first().map(|x| x.as_str()).unwrap_or("LOCKED"), theme::display(17.0), Color32::WHITE, Color32::from_rgb(60, 0, 10));
                    }
                }

                // deck
                let deck_h = (p.deck_count as f32 * 0.012).clamp(0.05, 0.55);
                if let Some(pts) = draw_card_slab_3d(&painter, &cam, Vec3::new(deck_wp.x, deck_h, deck_wp.z), 1.15, 1.62, deck_h, yaw_base, 0.0, 0.0, textures.get_back(ctx).map(|x| x.id()), Color32::from_rgb(20, 60, 110), Color32::from_rgb(120, 210, 255), Color32::WHITE, true) {
                    name_pile(&pts, "DECK", p.deck_count);
                }

                // drop
                if !p.drop.is_empty() {
                    let drop_h = (p.drop.len() as f32 * 0.014).clamp(0.04, 0.42);
                    let drop_tex = p.drop.last().and_then(|c| textures.card(ctx, &c.id, &c.image)).map(|x| x.id());
                    if let Some(pts) = draw_card_slab_3d(&painter, &cam, Vec3::new(drop_wp.x, drop_h, drop_wp.z), 1.15, 1.62, drop_h, yaw_base, 0.0, 0.0, drop_tex, Color32::from_rgb(60, 50, 90), Color32::from_rgb(175, 150, 230), Color32::WHITE, true) {
                        name_pile(&pts, "DROP", p.drop.len());
                        let resp = ui.interact(poly_bounds(&pts), egui::Id::new(("drop3d", pidx)), egui::Sense::click());
                        if resp.hovered() {
                            state.hover_card = p.drop.last().cloned();
                        }
                        if resp.clicked() {
                            let title = if pidx == me_idx { "My Drop Zone" } else { "Opponent's Drop Zone" };
                            state.viewer = Some((title.into(), p.drop.clone()));
                        }
                    }
                }

                // damage zone (face-up cards can be used for Counter-Blast)
                for (di, dc) in p.damage.iter().enumerate() {
                    let dz = dmg_wp.z - s * di as f32 * 0.42;
                    let tex = if dc.face_up { textures.card(ctx, &dc.id, &dc.image) } else { textures.get_back(ctx) };
                    if let Some(pts) = draw_card_slab_3d(&painter, &cam, Vec3::new(dmg_wp.x, 0.06 + di as f32 * 0.015, dz), 0.95, 1.32, 0.025, yaw_base + PI * 0.5, 0.0, 0.0, tex.map(|x| x.id()), Color32::from_rgb(120, 40, 40), if dc.face_up { Color32::from_rgb(255, 150, 120) } else { Color32::from_rgb(90, 100, 120) }, Color32::WHITE, false) {
                        let resp = ui.interact(poly_bounds(&pts), egui::Id::new(("dmg3d", dc.uid)), egui::Sense::hover());
                        if resp.hovered() {
                            state.hover_card = Some(dc.clone());
                        }
                    }
                }

                // G zone / ride deck
                if side_count > 0 {
                    let sh = (side_count as f32 * 0.02).clamp(0.05, 0.36);
                    let tex = if snap.format == Format::Premium {
                        if let Some(c) = p.gzone_up.last() { textures.card(ctx, &c.id, &c.image) } else { textures.get_back(ctx) }
                    } else {
                        textures.get_back(ctx)
                    };
                    if let Some(pts) = draw_card_slab_3d(&painter, &cam, Vec3::new(side_wp.x, sh, side_wp.z), 1.12, 1.56, sh, yaw_base, 0.0, 0.0, tex.map(|x| x.id()), Color32::from_rgb(110, 90, 30), Color32::from_rgb(240, 200, 90), Color32::WHITE, true) {
                        name_pile(&pts, side_label, side_count);
                        let resp = ui.interact(poly_bounds(&pts), egui::Id::new(("side3d", pidx)), egui::Sense::click());
                        // a player may look through their own cards at any time
                        if resp.clicked() && pidx == me_idx { state.viewer = Some(side_pile(snap.format, p)); }
                    }
                }

                // units on circles, the farthest first: a label is not covered by the unit behind it
                let mut circles: Vec<&String> = p.circle_list.iter().collect();
                circles.sort_by_key(|cn| (at.pos(pidx, "field", Some(cn)).z * 100.0) as i32);
                for cn in circles {
                    let Some(card) = p.circles.get(cn) else { continue; };
                    let mut wp = at.pos(pidx, "field", Some(cn));
                    let is_act = effect_ready.contains(&card.uid);
                    let is_click = clickable.contains_key(&card.uid);
                    let is_ask = asking_uid == Some(card.uid);
                    let is_vc = cn == "VC";
                    let legion = if is_vc { p.mate.as_ref() } else { None };
                    let mut mate_at: Option<Rect> = None;
                    if let Some(m) = legion {
                        // Legion: the mate stands on the same circle, to the left of the leader
                        let mwp = Vec3::new(wp.x - s * 0.62 * card_k, wp.y - 0.02, wp.z);
                        wp.x += s * 0.6 * card_k;
                        let myaw = yaw_base + if m.rest { PI * 0.5 } else { 0.0 };
                        let gold = Color32::from_rgb(255, 205, 90);
                        let tex = textures.card(ctx, &m.id, &m.image).map(|x| x.id());
                        if let Some(pts) = draw_card_slab_3d(&painter, &cam, mwp, 1.18 * card_k, 1.65 * card_k, 0.05, myaw, -0.04, 0.0, tex, Color32::from_rgb(80, 60, 20), gold, Color32::WHITE, true) {
                            if state.show_holograms {
                                draw_hologram_standee_3d(&painter, &cam, mwp, 1.2 * card_k, 1.68 * card_k, yaw_base, tex, gold, (t * 2.4 + m.uid as f32).sin() * 0.08, 110);
                            }
                            let bounds = poly_bounds(&pts);
                            if tex.is_none() { name_card(&painter, bounds, &m.name); }
                            let resp = ui.interact(bounds, egui::Id::new(("mate3d", m.uid)), egui::Sense::click());
                            if resp.hovered() {
                                state.hover_card = Some(m.clone());
                                state.hover_effect_ready = effect_ready.contains(&m.uid);
                            }
                            if resp.clicked() && clickable.contains_key(&m.uid) { clicked_card_uid = Some(m.uid); }
                            mate_at = Some(bounds);
                        }
                    }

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
                        draw_light_pillar_3d(&painter, &cam, Vec3::new(wp.x, 0.03, wp.z), ring_k * if is_vc { 0.96 } else { 0.8 }, if is_act { 2.5 } else { 1.4 }, hc, if is_act { (85.0 + 55.0 * pulse) as u8 } else { 52 });
                    }

                    let yaw = yaw_base + if card.rest { PI * 0.5 } else { 0.0 };
                    let cw = card_k * if legion.is_some() { 1.22 } else if is_vc { 1.42 } else { 1.22 };
                    let ch = cw * 1.40;
                    // cards under the unit peek out behind it
                    for (k, u) in card.under.iter().take(4).enumerate() {
                        let off = 0.16 * (k + 1) as f32;
                        let tex = if u.face_up { textures.card(ctx, &u.id, &u.image) } else { textures.get_back(ctx) };
                        draw_card_slab_3d(&painter, &cam, Vec3::new(wp.x + s * off, wp.y - 0.012 * (k + 1) as f32, wp.z + s * off * 0.8), cw * 0.94, ch * 0.94, 0.02, yaw, -0.04, 0.0, tex.map(|x| x.id()), Color32::from_rgb(50, 40, 70), Color32::from_rgb(190, 150, 255), Color32::from_rgb(190, 190, 190), false);
                    }
                    let tex = if card.face_up { textures.card(ctx, &card.id, &card.image) } else { textures.get_back(ctx) }.map(|x| x.id());
                    let border = hl.unwrap_or(Color32::from_rgb(200, 240, 255));
                    let edge = Color32::from_rgb(30, 60, 80);

                    if let Some(pts) = draw_card_slab_3d(&painter, &cam, wp, cw, ch, if is_vc { 0.07 } else { 0.045 }, yaw, -0.04, 0.0, tex, edge, border, Color32::WHITE, true) {
                        if state.show_holograms && card.face_up && (is_vc || card.card_type == CardType::G || card.is_attacking || is_act) {
                            let h_aura = hl.unwrap_or(if card.card_type == CardType::G { Color32::from_rgb(255, 175, 55) } else { Color32::from_rgb(80, 220, 255) });
                            let h_alpha = if is_act || card.is_attacking { 185 } else if is_vc { 120 } else { 90 };
                            draw_hologram_standee_3d(&painter, &cam, wp, cw * 0.92, ch * 0.92, yaw_base, tex, h_aura, (t * 2.4 + card.uid as f32).sin() * 0.08, h_alpha);
                        }

                        let bounds = poly_bounds(&pts);
                        if tex.is_none() && card.face_up { name_card(&painter, bounds, &card.name); }
                        let resp = ui.interact(bounds, egui::Id::new(("unit3d", card.uid)), egui::Sense::click());
                        if resp.hovered() {
                            state.hover_card = Some(card.clone());
                            state.hover_effect_ready = is_act;
                        }
                        if resp.clicked() && is_click {
                            clicked_card_uid = Some(card.uid);
                        }

                        // over the middle of the circle, also when two cards share it
                        let mid = mate_at.map_or(bounds.center().x, |m| (m.center().x + bounds.center().x) * 0.5);
                        if let Some(m) = legion {
                            // towards the middle of the table: on the other side the unit behind covers it
                            let scale = (bounds.width() / 95.0).clamp(0.75, 1.25);
                            let (y, align) = if pidx == me_idx { (bounds.top() - 16.0 * scale, egui::Align2::CENTER_BOTTOM) } else { (bounds.bottom() + 1.0, egui::Align2::CENTER_TOP) };
                            theme::outlined_text(&painter, Pos2::new(mid, y), align, &format!("LEGION {}", if card.is_attacking { card.power } else { card.power + m.power }), theme::display(17.0 * scale), Color32::from_rgb(255, 205, 90), Color32::BLACK);
                        }
                        // stat label above the card: grade, critical, power (a Music order has none)
                        if card.face_up && card.card_type != CardType::Order {
                            let pcol = if card.power > card.base_power { Color32::from_rgb(140, 255, 120) } else if card.power < card.base_power { Color32::from_rgb(255, 140, 120) } else { theme::GOLD };
                            let scale = (bounds.width() / 95.0).clamp(0.75, 1.25).min(theme::world_scale(&cam, wp) * at.gap / 112.0);
                            theme::unit_label(&painter, Pos2::new(mid, bounds.top() - 4.0), card.grade, card.critical, &card.power.to_string(), pcol, scale);
                        }
                        for (ni, note) in card.notes.iter().take(3).enumerate() {
                            theme::outlined_text(&painter, Pos2::new(bounds.center().x, bounds.center().y + ni as f32 * 15.0), egui::Align2::CENTER_CENTER, note, theme::display(14.0), Color32::from_rgb(215, 180, 255), Color32::BLACK);
                        }
                        if state.action_hover == Some(card.uid) {
                            painter.rect_stroke(bounds.expand(5.0), 6.0, Stroke::new(3.5_f32, Color32::WHITE.linear_multiply(0.6 + 0.4 * pulse)), egui::StrokeKind::Outside);
                        }
                        if is_act {
                            let br = Rect::from_center_size(Pos2::new(bounds.center().x, bounds.bottom() - 10.0), Vec2::new(46.0, 20.0));
                            painter.add(egui::Shape::convex_polygon(theme::chevron_rect_points(br, 6.0), Color32::from_rgba_unmultiplied(255, 125, 10, (200.0 + 55.0 * pulse) as u8), Stroke::new(1.5_f32, Color32::WHITE)));
                            painter.text(br.center(), egui::Align2::CENTER_CENTER, "ACT", theme::display(15.0), Color32::WHITE);
                        }
                    }
                }

                // trigger check card
                if let Some(tc) = p.trigger.last() {
                    let twp = at.pos(pidx, "trigger", None);
                    let t_tex = textures.card(ctx, &tc.id, &tc.image).map(|x| x.id());
                    draw_light_pillar_3d(&painter, &cam, Vec3::new(twp.x, 0.04, twp.z), 0.95, 2.8, COL_STANDBY, 95);
                    if let Some(pts) = draw_card_slab_3d(&painter, &cam, Vec3::new(twp.x, 0.85 + pulse * 0.1, twp.z), 1.38, 1.94, 0.06, 0.0, -0.45, 0.0, t_tex, COL_STANDBY, COL_STANDBY, Color32::WHITE, true) {
                        if t_tex.is_none() { name_card(&painter, poly_bounds(&pts), &tc.name); }
                        let resp = ui.interact(poly_bounds(&pts), egui::Id::new(("trig3d", tc.uid)), egui::Sense::hover());
                        if resp.hovered() {
                            state.hover_card = Some(tc.clone());
                        }
                    }
                }
            }

            // guardians on the guardian circle
            let gcs: Vec<&CardSnap> = snap.players[0].gc.iter().chain(snap.players[1].gc.iter()).collect();
            for (gi, gc) in gcs.iter().enumerate() {
                let gx = (gi as f32 - (gcs.len() as f32 - 1.0) * 0.5) * 1.45;
                let gwp = Vec3::new(gx, 0.25, 0.0);
                let g_tex = textures.card(ctx, &gc.id, &gc.image).map(|x| x.id());
                if let Some(pts) = draw_card_slab_3d(&painter, &cam, gwp, 1.15, 1.6, 0.05, PI * 0.5, -0.1, 0.0, g_tex, COL_SELECT, COL_SELECT, Color32::WHITE, true) {
                    let bounds = poly_bounds(&pts);
                    if g_tex.is_none() { name_card(&painter, bounds, &gc.name); }
                    let resp = ui.interact(bounds, egui::Id::new(("gc3d", gc.uid)), egui::Sense::hover());
                    if resp.hovered() {
                        state.hover_card = Some((*gc).clone());
                    }
                    theme::outlined_text(&painter, Pos2::new(bounds.center().x, bounds.top() - 2.0), egui::Align2::CENTER_BOTTOM, &format!("+{}", gc.shield), theme::display(20.0), Color32::from_rgb(150, 220, 255), Color32::from_rgb(0, 20, 50));
                }
            }

            // attack arrow for the battle in progress
            if let Some(ref b) = snap.battle {
                if let (Some(ac), Some(tcn)) = (b.attacker_circle.as_deref(), b.target_circle.as_deref()) {
                    let from = at.pos(side_of(&snap, b.attacker_uid).unwrap_or(snap.turn_player), "field", Some(ac));
                    let to = at.pos(side_of(&snap, b.target_uid).unwrap_or(1 - snap.turn_player), "field", Some(tcn));
                    theme::chevron_arrow_3d(&painter, &cam, from, to, t, true);
                }
            }

            state.anims.paint_3d_effects(&painter, &cam, textures, ctx);
        });

    // ───────────────────────────── HUD ─────────────────────────────
    let hud = egui::Painter::new(ctx.clone(), egui::LayerId::new(egui::Order::Middle, egui::Id::new("vg_hud")), screen);
    let me = &snap.players[me_idx];
    let opp = &snap.players[opp_idx];
    let compact = screen.width() < 1180.0 || screen.height() < 740.0;
    let banner_h = 54.0;
    let half = screen.width() * 0.5;
    theme::player_banner(&hud, Rect::from_min_size(screen.min, Vec2::new(half - 34.0, banner_h)), theme::RED_TEAM, &me.name, true, snap.turn_player == me_idx, "YOU");
    theme::player_banner(&hud, Rect::from_min_size(Pos2::new(screen.left() + half + 34.0, screen.top()), Vec2::new(half - 34.0, banner_h)), theme::BLUE_TEAM, &opp.name, false, snap.turn_player == opp_idx, "OPPONENT");
    let vc_tex = |p: &crate::engine::protocol::PlayerSnap, textures: &mut TextureCache| {
        p.circles.get("VC").filter(|c| c.face_up).and_then(|c| textures.card(ctx, &c.id, &c.image)).map(|x| x.id())
    };
    let my_portrait = vc_tex(me, textures);
    let opp_portrait = vc_tex(opp, textures);
    theme::portrait_frame(&hud, Rect::from_min_size(Pos2::new(screen.left() + 6.0, screen.top() + 3.0), Vec2::new(62.0, 50.0)), Color32::from_rgb(255, 112, 104), my_portrait, t);
    theme::portrait_frame(&hud, Rect::from_min_size(Pos2::new(screen.right() - 68.0, screen.top() + 3.0), Vec2::new(62.0, 50.0)), Color32::from_rgb(108, 188, 255), opp_portrait, t);
    // centered octagonal turn dial nestled cleanly between the two banners
    let dial_col = if snap.turn_player == me_idx { Color32::from_rgb(255, 106, 86) } else { Color32::from_rgb(92, 182, 255) };
    theme::turn_dial(&hud, Pos2::new(screen.center().x, screen.top() + 28.0), 27.0, dial_col, "TURN", &snap.turn.to_string(), t);

    let extra = |p: &crate::engine::protocol::PlayerSnap| {
        if snap.format == Format::Standard { format!("EN {}/{}  •  SOUL {}", p.energy, p.energy_max, p.soul.len()) } else { format!("SOUL {}  •  GB {}", p.soul.len(), p.gb_count) }
    };
    let stat_w = if compact { 142.0 } else { 154.0 };
    let stat_h = 118.0;
    let my_stats = Rect::from_min_size(Pos2::new(screen.left() + 6.0, screen.top() + banner_h + 8.0), Vec2::new(stat_w, stat_h));
    let opp_stats = Rect::from_min_size(Pos2::new(screen.right() - stat_w - 6.0, screen.top() + banner_h + 8.0), Vec2::new(stat_w, stat_h));
    theme::stat_block(&hud, my_stats, theme::RED_TEAM, true, me.damage.len(), me.hand.len(), me.deck_count, me.drop.len(), &extra(me), t);
    theme::stat_block(&hud, opp_stats, theme::BLUE_TEAM, false, opp.damage.len(), opp.hand.len(), opp.deck_count, opp.drop.len(), &extra(opp), t);
    // states and small zones in a line under each block
    for (p, r, left) in [(me, my_stats, true), (opp, opp_stats, false)] {
        let mut words: Vec<String> = p.status.iter().map(|s| s.to_uppercase()).collect();
        words.extend(p.other_zones.iter().filter(|z| z.0 != "Removed").map(|z| format!("{} {}", z.0.trim_end_matches(" Zone"), z.1.len())));
        let (x, al) = if left { (r.right() + 68.0, egui::Align2::LEFT_BOTTOM) } else { (r.left() - 68.0, egui::Align2::RIGHT_BOTTOM) };
        for (i, w) in words.iter().take(3).enumerate() {
            theme::outlined_text(&hud, Pos2::new(x, r.bottom() - 28.0 + i as f32 * 16.0), al, w, theme::display(13.5), Color32::from_rgb(215, 180, 255), Color32::BLACK);
        }
    }
    // Energy Generator / crest next to each stat block, so effects it
    // activates have a visible source.
    for (pidx, stats, mine) in [(me_idx, my_stats, true), (opp_idx, opp_stats, false)] {
        let p = &snap.players[pidx];
        let Some(crest) = p.crest.first() else { continue; };
        let cw = 54.0;
        let chh = 74.0;
        let x = if mine { stats.right() + 6.0 } else { stats.left() - 6.0 - cw };
        let r = Rect::from_min_size(Pos2::new(x, stats.top() + 2.0), Vec2::new(cw, chh));
        let ready = effect_ready.contains(&crest.uid);
        let hot = state.action_hover == Some(crest.uid);
        let frame_col = if hot { Color32::WHITE } else if ready { COL_EFFECT } else { theme::GOLD };
        if ready || hot {
            hud.rect_stroke(r.expand(4.0), 6.0, Stroke::new(3.0_f32, frame_col.linear_multiply(0.55 + 0.45 * pulse)), egui::StrokeKind::Outside);
        }
        hud.add(egui::Shape::convex_polygon(theme::chamfer_rect_points(r, 5.0), Color32::from_rgba_unmultiplied(24, 18, 8, 232), Stroke::new(1.5_f32, frame_col)));
        if let Some(tex) = textures.card(ctx, &crest.id, &crest.image) {
            hud.image(tex.id(), r.shrink(2.5), Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
        } else {
            hud.text(Pos2::new(r.center().x, r.top() + 20.0), egui::Align2::CENTER_CENTER, "CREST", theme::display(10.5), theme::a(theme::GOLD, 195));
            hud.text(Pos2::new(r.center().x, r.top() + 34.0), egui::Align2::CENTER_CENTER, "E-GEN", theme::display(13.5), theme::GOLD);
        }
        let tag = Rect::from_center_size(Pos2::new(r.center().x, r.bottom() - 10.0), Vec2::new(cw - 6.0, 17.0));
        hud.rect_filled(tag, 3.0, Color32::from_rgba_unmultiplied(4, 12, 20, 224));
        hud.rect_stroke(tag, 3.0, Stroke::new(1.0_f32, theme::a(theme::GOLD, 140)), egui::StrokeKind::Inside);
        let tag_txt = if snap.format == Format::Standard { format!("EN {}", p.energy) } else { "CREST".to_string() };
        hud.text(tag.center(), egui::Align2::CENTER_CENTER, tag_txt, theme::display(12.0), theme::GOLD);
        if ready {
            let br = Rect::from_center_size(Pos2::new(r.center().x, r.top() - 2.0), Vec2::new(40.0, 16.0));
            hud.add(egui::Shape::convex_polygon(theme::chevron_rect_points(br, 5.0), Color32::from_rgba_unmultiplied(255, 125, 10, (205.0 + 50.0 * pulse) as u8), Stroke::new(1.4_f32, Color32::WHITE)));
            hud.text(br.center(), egui::Align2::CENTER_CENTER, "ACT", theme::display(13.0), Color32::WHITE);
        }
        let resp = egui::Area::new(egui::Id::new(("crest", pidx)))
            .order(egui::Order::Middle)
            .fixed_pos(r.min)
            .show(ctx, |ui| ui.allocate_exact_size(r.size(), egui::Sense::click()).1)
            .inner;
        if resp.hovered() {
            state.hover_card = Some(crest.clone());
            state.hover_effect_ready = ready;
        }
        if resp.clicked() && (ready || clickable.contains_key(&crest.uid)) {
            clicked_card_uid = Some(crest.uid);
        }
    }

    // prompt bar sizing calculated first so opponent hand fits cleanly beside it
    let prompt_w = (screen.width() - (stat_w + 150.0) * 2.0).clamp(280.0, 620.0);
    let prompt_c = Pos2::new(screen.center().x, screen.top() + banner_h + 34.0);

    {
        let p = opp;
        let stats = opp_stats;
        // beside the opponent's crest if there is one
        let crest_left = if p.crest.is_empty() { stats.left() } else { stats.left() - 6.0 - 54.0 };
        let n = p.hand.len();
        let bw = if compact { 26.0 } else { 32.0 };
        let bh = if compact { 37.0 } else { 45.0 };
        let right = crest_left - 8.0;
        let left_bound = prompt_c.x + prompt_w * 0.5 + 10.0;
        if n > 0 && right - left_bound >= bw {
            let room = right - left_bound;
            let step = if n > 1 { ((room - bw) / (n - 1) as f32).clamp(6.0, bw * 0.58) } else { 0.0 };
            let width = bw + step * n.saturating_sub(1) as f32;
            let left = right - width;
            let top = stats.top() + 4.0;
            let back = textures.get_back(ctx).map(|x| x.id());
            for k in 0..n {
                let cr = Rect::from_min_size(Pos2::new(left + step * k as f32, top), Vec2::new(bw, bh));
                hud.rect_filled(cr.translate(Vec2::new(2.0, 2.0)), 3.0, Color32::from_black_alpha(120));
                match back {
                    Some(id) => { hud.image(id, cr, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE); }
                    None => { hud.rect_filled(cr, 3.0, Color32::from_rgb(16, 46, 74)); }
                }
                hud.rect_stroke(cr, 3.0, Stroke::new(1.0_f32, Color32::from_rgb(112, 188, 255)), egui::StrokeKind::Inside);
            }
            theme::outlined_text(&hud, Pos2::new(left + width * 0.5, top + bh + 3.0), egui::Align2::CENTER_TOP, &format!("HAND {}", n), theme::display(13.0), Color32::from_rgb(148, 206, 255), Color32::BLACK);
        } else if right > stats.left() - 120.0 {
            theme::outlined_text(&hud, Pos2::new(crest_left - 8.0, stats.top() + 62.0), egui::Align2::RIGHT_TOP, &format!("HAND {}", n), theme::display(13.0), Color32::from_rgb(148, 206, 255), Color32::BLACK);
        }
    }

    let ladder_col = if snap.turn_player == me_idx { theme::RED_TEAM } else { theme::BLUE_TEAM };
    theme::phase_ladder(&hud, Pos2::new(screen.left() + 8.0, my_stats.bottom() + 10.0), snap.turn, &snap.phase, ladder_col);

    // prompt bar; the view of a card leaves a question free
    let mut card_view_top = screen.top() + banner_h + 8.0;
    if let Some(ref req) = state.req {
        let accent = if req.standby { COL_STANDBY } else { theme::CYAN };
        let bar = theme::prompt_bar(&hud, prompt_c, prompt_w, &req.prompt, accent, t);
        if req.kind != DecisionKind::Action { card_view_top = bar.bottom() + if req.error.is_some() { 32.0 } else { 8.0 }; }
        if let Some(ref err) = req.error {
            theme::outlined_text(&hud, Pos2::new(prompt_c.x, bar.bottom() + 11.0), egui::Align2::CENTER_TOP, err, theme::display(15.0), Color32::from_rgb(255, 120, 110), Color32::BLACK);
        }
    } else if snap.over {
        let txt = match snap.winner {
            Some(w) if w == me_idx && !state.solo && snap.mode != GameMode::BotVsBot => "YOU WIN!".to_string(),
            Some(w) => format!("{} WINS", snap.players[w].name.to_uppercase()),
            None if !state.ended.is_empty() => "NO WINNER".to_string(),
            None => "DRAW".to_string(),
        };
        theme::prompt_bar(&hud, prompt_c, prompt_w, &format!("GAME OVER  •  {}", txt), theme::GOLD, t);
    } else {
        let txt = if snap.mode == GameMode::BotVsBot {
            format!("{}: {} phase", snap.players[snap.turn_player].name, snap.phase.to_uppercase())
        } else {
            "Waiting for your opponent...".to_string()
        };
        theme::prompt_bar(&hud, prompt_c, prompt_w, &txt, Color32::from_rgb(84, 152, 184), t);
    }

    // battle clash badges & verdict pill
    if let Some(ref b) = snap.battle {
        let atk_left = side_of(&snap, b.attacker_uid).unwrap_or(snap.turn_player) == me_idx;
        let y = screen.top() + screen.height() * 0.45;
        let left_panel_w = if state.show_effects || state.show_log { if compact { 226.0 } else { 276.0 } } else { 100.0 };
        let right_panel_w = if state.req.is_some() { if compact { 252.0 } else { 286.0 } } else { 100.0 };
        let left = screen.left() + left_panel_w + 78.0;
        let right = screen.right() - right_panel_w - 78.0;
        let (px, sx) = if atk_left { (left, right) } else { (right, left) };
        let badge_r = if compact { 56.0 } else { 66.0 };
        let kind = |c: &Option<String>| if c.as_deref() == Some("VC") { "Vanguard" } else { "Rear-guard" };
        theme::battle_badge(&hud, Pos2::new(px, y), badge_r, "POWER", &b.attacker_power.to_string(), kind(&b.attacker_circle), theme::RED_TEAM, t);
        let def_tot = b.target_power + b.guard_shield;
        theme::battle_badge(&hud, Pos2::new(sx, y), badge_r, "SHIELD", &def_tot.to_string(), kind(&b.target_circle), theme::BLUE_TEAM, t);
        let (verdict, v_col) = if b.no_hit {
            ("CAN'T BE HIT".to_string(), theme::GOLD)
        } else if b.attacker_power >= def_tot {
            let need = ((b.attacker_power - def_tot + 1) as f64 / 5000.0).ceil() as i64 * 5000;
            (format!("HITS  •  NEEDS +{}", need), Color32::from_rgb(255, 108, 92))
        } else {
            (format!("GUARDED BY {}", def_tot - b.attacker_power), Color32::from_rgb(112, 224, 255))
        };
        let vg = hud.layout_no_wrap(verdict.clone(), theme::display(15.0), v_col);
        let vr = Rect::from_center_size(Pos2::new(sx, y + badge_r + 18.0), Vec2::new(vg.size().x + 24.0, 24.0));
        hud.add(egui::Shape::convex_polygon(theme::chevron_rect_points(vr, 7.0), Color32::from_rgba_unmultiplied(4, 14, 24, 232), Stroke::new(1.3_f32, v_col)));
        hud.galley(vr.center() - vg.size() * 0.5, vg, v_col);
        if b.attacker_crit > 1 {
            let cg = hud.layout_no_wrap(format!("CRITICAL ×{}", b.attacker_crit), theme::display(14.5), theme::GOLD);
            let cr = Rect::from_center_size(Pos2::new(px, y + badge_r + 18.0), Vec2::new(cg.size().x + 22.0, 24.0));
            hud.add(egui::Shape::convex_polygon(theme::chevron_rect_points(cr, 7.0), Color32::from_rgba_unmultiplied(28, 18, 4, 232), Stroke::new(1.3_f32, theme::GOLD)));
            hud.galley(cr.center() - cg.size() * 0.5, cg, theme::GOLD);
        }
    }

    // ───────────────────────────── hand ─────────────────────────────
    let hand = snap.players[me_idx].hand.clone();
    if !hand.is_empty() {
        let hand_painter = egui::Painter::new(ctx.clone(), egui::LayerId::new(egui::Order::Middle, egui::Id::new("vg_hand")), screen);
        let cw = (screen.height() * 0.19).clamp(88.0, 158.0);
        let chh = cw * 1.42;
        let side_reserve = if compact { 460.0 } else { 560.0 };
        let avail = (screen.width() - side_reserve).max(cw + 40.0);
        let step = (cw + 8.0).min((avail - cw) / (hand.len().max(2) - 1) as f32).max(28.0);
        let total = step * (hand.len() - 1) as f32 + cw;
        let x0 = screen.center().x - total * 0.5;
        let base_top = screen.bottom() - chh * 0.72;
        let mid_i = (hand.len().saturating_sub(1)) as f32 * 0.5;
        let arc_drop = |i: usize| -> f32 {
            if hand.len() <= 2 { return 0.0; }
            let u = (i as f32 - mid_i) / mid_i.max(1.0);
            u * u * 12.0
        };
        // which card is under the pointer (rightmost wins because it is drawn on top)
        let mut hovered_i: Option<usize> = None;
        if let Some(pp) = pointer_pos {
            for i in 0..hand.len() {
                let lifted = if state.hand_hover == Some(hand[i].uid) { chh * 0.3 } else { 0.0 };
                let ay = arc_drop(i);
                let r = Rect::from_min_size(Pos2::new(x0 + i as f32 * step, base_top + ay - 26.0 - lifted), Vec2::new(if i + 1 == hand.len() { cw } else { step }, chh + 30.0 + lifted));
                if r.contains(pp) && state.drag_uid.is_none() {
                    hovered_i = Some(i);
                }
            }
        }
        // keep the grabbed card lifted while it is being dragged
        if let Some(du) = state.drag_uid {
            hovered_i = hand.iter().position(|c| c.uid == du);
        }
        state.hand_hover = hovered_i.map(|i| hand[i].uid);
        let mut order: Vec<usize> = (0..hand.len()).collect();
        if let Some(h) = hovered_i {
            order.retain(|&i| i != h);
            order.push(h);
        }
        for i in order {
            let hc = &hand[i];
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
            let hov = hovered_i == Some(i);
            let ay = if hov { 0.0 } else { arc_drop(i) };
            let raise = if hov { chh * 0.3 } else if is_picked { 22.0 } else { 0.0 };
            let grow = if hov { 1.1 } else { 1.0 };
            let rect = Rect::from_min_size(Pos2::new(x0 + i as f32 * step - cw * (grow - 1.0) * 0.5, base_top + ay - raise), Vec2::new(cw * grow, chh * grow));
            hand_painter.rect_filled(rect.translate(Vec2::new(3.0, 6.0)), 6.0, Color32::from_black_alpha(135));
            if let Some(c) = hl {
                hand_painter.rect_stroke(rect.expand(4.5), 7.0, Stroke::new(5.5_f32, c.linear_multiply(0.28 + 0.25 * pulse)), egui::StrokeKind::Outside);
                hand_painter.rect_stroke(rect.expand(2.5), 6.0, Stroke::new(2.5_f32, c.linear_multiply(0.65 + 0.35 * pulse)), egui::StrokeKind::Outside);
            }
            if let Some(tex) = textures.card(ctx, &hc.id, &hc.image) {
                hand_painter.image(tex.id(), rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
            } else {
                hand_painter.rect_filled(rect, 6.0, Color32::from_rgb(12, 42, 60));
                name_card(&hand_painter, rect, &hc.name);
            }
            hand_painter.rect_stroke(rect, 6.0, Stroke::new(1.0_f32, Color32::from_white_alpha(80)), egui::StrokeKind::Inside);
            if is_act {
                let br = Rect::from_center_size(Pos2::new(rect.center().x, rect.top() + 14.0), Vec2::new(rect.width() * 0.76, 19.0));
                hand_painter.add(egui::Shape::convex_polygon(theme::chevron_rect_points(br, 6.0), COL_EFFECT, Stroke::new(1.4_f32, Color32::WHITE)));
                hand_painter.text(br.center(), egui::Align2::CENTER_CENTER, "EFFECT READY", theme::display(12.5), Color32::WHITE);
            }
            if hov {
                state.hover_card = Some(hc.clone());
                state.hover_effect_ready = is_act;
            }
        }
        // input for the hand lives in an Area so it sits above the table. It takes every click in
        // its rectangle, so it goes no higher than what is seen: the units behind start right there.
        let area_top = if hovered_i.is_some() { base_top - chh * 0.34 } else { base_top };
        egui::Area::new(egui::Id::new("vg_hand_input"))
            .order(egui::Order::Middle)
            .fixed_pos(Pos2::new(x0, area_top))
            .show(ctx, |ui| {
                ui.set_min_size(Vec2::new(total, screen.bottom() - area_top));
                for (i, hc) in hand.iter().enumerate() {
                    let w = if i + 1 == hand.len() { cw } else { step };
                    let hov_extra = if hovered_i == Some(i) { chh * 0.3 } else { 0.0 };
                    let ay = if hovered_i == Some(i) { 0.0 } else { arc_drop(i) };
                    let r = Rect::from_min_size(Pos2::new(x0 + i as f32 * step, base_top + ay - hov_extra), Vec2::new(w, chh + hov_extra));
                    let resp = ui.interact(r, egui::Id::new(("hand3d", hc.uid)), egui::Sense::click_and_drag());
                    let is_click = clickable.contains_key(&hc.uid);
                    if resp.clicked() && is_click {
                        clicked_card_uid = Some(hc.uid);
                    }
                    let placeable = state.req.as_ref().is_some_and(|r| r.options.iter().any(|o| o.card_uid == Some(hc.uid) && !o.circles.is_empty()));
                    if resp.drag_started() && placeable {
                        state.drag_uid = Some(hc.uid);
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
            });
        // dragged card follows the pointer
        if let (Some(du), Some(p)) = (state.drag_uid, pointer_pos) {
            if let Some(hc) = hand.iter().find(|c| c.uid == du) {
                let fg = egui::Painter::new(ctx.clone(), egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("vg_drag")), screen);
                let ghost = Rect::from_center_size(p, Vec2::new(cw, chh) * 0.8);
                if let Some(tex) = textures.card(ctx, &hc.id, &hc.image) {
                    fg.image(tex.id(), ghost, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::from_white_alpha(225));
                } else {
                    fg.rect_filled(ghost, 6.0, Color32::from_rgba_unmultiplied(12, 42, 60, 225));
                    name_card(&fg, ghost, &hc.name);
                }
                fg.rect_stroke(ghost, 6.0, Stroke::new(2.5_f32, COL_ACTION), egui::StrokeKind::Outside);
            }
        }
    }

    // ───────────────────────────── actions ─────────────────────────────
    if state.req.is_none() { state.action_hover = None; }
    if let Some(req) = state.req.clone() {
        let is_end = |k: &str| matches!(k, "end" | "skip" | "no");
        let mut list: Vec<usize> = (0..req.options.len()).filter(|&i| req.options[i].kind == "act").collect();
        list.extend((0..req.options.len()).filter(|&i| req.options[i].kind != "act" && !is_end(&req.options[i].kind)));
        let mut new_action_hover: Option<u64> = None;
        let ends: Vec<usize> = (0..req.options.len()).filter(|&i| is_end(&req.options[i].kind)).collect();
        let multi = req.kind == DecisionKind::Select && req.max > 1;

        if !list.is_empty() {
            let n_act = req.options.iter().filter(|o| o.kind == "act").count();
            let panel_w = if compact { 238.0 } else { 276.0 };
            let btn_w = panel_w - 22.0;
            egui::Area::new(egui::Id::new("vg_actions"))
                .order(egui::Order::Foreground)
                .fixed_pos(Pos2::new(screen.right() - panel_w - 10.0, opp_stats.bottom() + 10.0))
                .show(ctx, |ui| {
                    egui::Frame::NONE
                        .fill(theme::PANEL_BG)
                        .stroke(Stroke::new(1.4_f32, theme::a(theme::CYAN, 190)))
                        .corner_radius(6.0)
                        .inner_margin(8.0)
                        .show(ui, |ui| {
                            ui.set_width(panel_w - 16.0);
                            if n_act > 0 {
                                ui.label(RichText::new(format!("• EFFECTS READY: {}", n_act)).font(theme::display(15.5)).color(COL_EFFECT));
                            }
                            ui.label(RichText::new("ACTIONS").font(theme::display(14.5)).color(theme::CYAN_SOFT));
                            let max_h = (screen.height() * 0.44).max(180.0);
                            let btn_h = |label: &str| if label.len() > 54 { 62.0 } else if label.len() > 25 { 44.0 } else { 32.0 };
                            let est_h: f32 = list.iter().map(|&i| btn_h(&req.options[i].label) + 6.0).sum();
                            ScrollArea::vertical().id_salt(("vg_opts", req.seq)).max_height(max_h).min_scrolled_height(est_h.min(max_h)).auto_shrink([false, true]).show(ui, |ui| {
                                ui.set_width(btn_w);
                                for i in list {
                                    let o = &req.options[i];
                                    let picked = state.picked.contains(&i);
                                    let accent = if picked {
                                        COL_PICKED
                                    } else {
                                        match o.kind.as_str() {
                                            "act" => COL_EFFECT,
                                            "stride" | "ride" | "rideDeck" | "yes" => COL_ACTION,
                                            "attack" => Color32::from_rgb(255, 86, 70),
                                            _ => theme::CYAN,
                                        }
                                    };
                                    let label = if picked { format!("[*] {}", o.label) } else { o.label.clone() };
                                    let h = btn_h(&o.label);
                                    let resp = theme::chevron_button(ui, &label, Vec2::new(btn_w, h), accent);
                                    if resp.hovered() {
                                        if let Some(uid) = o.card_uid {
                                            new_action_hover = Some(uid);
                                            if let Some(c) = find_card(&snap, uid) {
                                                state.hover_card = Some(c);
                                                state.hover_effect_ready = o.kind == "act";
                                            }
                                        }
                                    }
                                    if resp.clicked() {
                                        if multi {
                                            if !state.picked.insert(i) {
                                                state.picked.remove(&i);
                                            }
                                        } else {
                                            send_answer = Some(DecisionAnswer::Indices { seq: req.seq, indices: vec![i], circle: o.circle.clone() });
                                            state.picked.clear();
                                            state.card_menu_uid = None;
                                        }
                                    }
                                    ui.add_space(3.0);
                                }
                            });
                        });
                });
        }

        state.action_hover = new_action_hover;
        // big buttons bottom-right (End Phase / Skip / No, OK, Choose None),
        // each in its own exactly-sized area so nothing invisible covers the hand
        let mut buttons: Vec<(String, Color32, Option<usize>)> = Vec::new();
        for &i in &ends {
            buttons.push((req.options[i].label.clone(), Color32::from_rgb(80, 150, 255), Some(i)));
        }
        if multi {
            buttons.push((format!("OK ({})", state.picked.len()), COL_ACTION, None));
        } else if req.kind == DecisionKind::Select && req.min == 0 && ends.is_empty() {
            buttons.push(("Choose None".to_string(), Color32::from_rgb(80, 150, 255), None));
        }
        for (k, (label, accent, opt)) in buttons.into_iter().enumerate() {
            egui::Area::new(egui::Id::new(("vg_end_button", k)))
                .order(egui::Order::Foreground)
                .anchor(egui::Align2::RIGHT_BOTTOM, Vec2::new(-16.0, -18.0 - k as f32 * 48.0))
                .show(ctx, |ui| {
                    if theme::chevron_button(ui, &label, Vec2::new(200.0, 40.0), accent).clicked() {
                        match opt {
                            Some(i) => {
                                send_answer = Some(DecisionAnswer::Indices { seq: req.seq, indices: vec![i], circle: req.options[i].circle.clone() });
                            }
                            None if multi => {
                                let mut idxs: Vec<usize> = state.picked.iter().copied().collect();
                                idxs.sort();
                                send_answer = Some(DecisionAnswer::Indices { seq: req.seq, indices: idxs, circle: None });
                            }
                            None => {
                                send_answer = Some(DecisionAnswer::Indices { seq: req.seq, indices: vec![], circle: None });
                            }
                        }
                        state.picked.clear();
                        state.card_menu_uid = None;
                    }
                });
        }
    } else if snap.over {
        egui::Area::new(egui::Id::new("vg_over"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::new(0.0, 40.0))
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    if !state.ended.is_empty() {
                        egui::Frame::NONE.fill(Color32::from_rgba_unmultiplied(4, 22, 32, 235)).stroke(Stroke::new(1.5_f32, theme::GOLD)).corner_radius(6.0).inner_margin(12.0).show(ui, |ui| {
                            ui.set_max_width(420.0);
                            ui.label(RichText::new(drawable(&state.ended)).size(17.0).color(Color32::WHITE));
                        });
                        ui.add_space(10.0);
                    }
                    if theme::chevron_button(ui, "Return to Lobby", Vec2::new(260.0, 48.0), theme::GOLD).clicked() {
                        *return_to_lobby = true;
                    }
                });
            });
    }

    // ───────────────────────────── menu ─────────────────────────────
    egui::Area::new(egui::Id::new("vg_menu_btn"))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::LEFT_BOTTOM, Vec2::new(12.0, -14.0))
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                if theme::chevron_button(ui, "Menu", Vec2::new(82.0, 40.0), theme::CYAN).clicked() {
                    state.menu_open = !state.menu_open;
                }
                if theme::chevron_button(ui, "Log", Vec2::new(62.0, 40.0), theme::CYAN).clicked() {
                    state.show_log = !state.show_log;
                    state.show_effects = false;
                }
                let ready = snap.effects.iter().filter(|w| w.owner == me_idx && w.state == WatchState::Ready).count();
                let label = if ready > 0 { format!("Effects {}", ready) } else { "Effects".to_string() };
                if theme::chevron_button(ui, &label, Vec2::new(108.0, 40.0), if ready > 0 { COL_EFFECT } else { theme::CYAN }).clicked() {
                    state.show_effects = !state.show_effects;
                    state.show_log = false;
                }
            });
        });
    if state.menu_open {
        egui::Area::new(egui::Id::new("vg_menu"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::LEFT_BOTTOM, Vec2::new(12.0, -64.0))
            .show(ctx, |ui| {
                egui::Frame::NONE
                    .fill(Color32::from_rgba_unmultiplied(4, 22, 32, 240))
                    .stroke(Stroke::new(1.5_f32, theme::CYAN))
                    .corner_radius(6.0)
                    .inner_margin(10.0)
                    .show(ui, |ui| {
                        ui.set_width(250.0);
                        ui.label(RichText::new("MENU").font(theme::display(18.0)).color(theme::ICE));
                        let bw = Vec2::new(240.0, 32.0);
                        if theme::chevron_button(ui, "Back to Lobby", bw, theme::CYAN).clicked() {
                            let _ = tx.send(DecisionAnswer::Quit);
                            *return_to_lobby = true;
                        }
                        if !snap.over && theme::chevron_button(ui, "Concede", bw, Color32::from_rgb(255, 100, 90)).clicked() {
                            send_answer = Some(DecisionAnswer::Concede(me_idx));
                            state.menu_open = false;
                        }
                        if theme::chevron_button(ui, "Do something by hand", bw, theme::CYAN).clicked() {
                            state.manual_open = !state.manual_open;
                        }
                        ui.add_space(4.0);
                        ui.label(RichText::new("Look at").color(theme::CYAN_SOFT));
                        ui.horizontal_wrapped(|ui| {
                            if ui.small_button(format!("My Soul ({})", me.soul.len())).clicked() { state.viewer = Some(("My Soul".into(), me.soul.clone())); }
                            if ui.small_button(format!("My Drop ({})", me.drop.len())).clicked() { state.viewer = Some(("My Drop Zone".into(), me.drop.clone())); }
                            if ui.small_button(format!("My Damage ({})", me.damage.len())).clicked() { state.viewer = Some(("My Damage Zone".into(), me.damage.clone())); }
                            let (pile, cards) = side_pile(snap.format, me);
                            if ui.small_button(format!("{} ({})", pile, cards.len())).clicked() { state.viewer = Some((pile, cards)); }
                            if ui.small_button(format!("Opp Drop ({})", opp.drop.len())).clicked() { state.viewer = Some(("Opponent's Drop Zone".into(), opp.drop.clone())); }
                            if ui.small_button(format!("Opp Damage ({})", opp.damage.len())).clicked() { state.viewer = Some(("Opponent's Damage Zone".into(), opp.damage.clone())); }
                            for (who, p) in [("My", me), ("Opp", opp)] {
                                for (z, cards) in &p.other_zones {
                                    if ui.small_button(format!("{} {} ({})", who, z, cards.len())).clicked() { state.viewer = Some((format!("{} {}", if who == "My" { "My" } else { "Opponent's" }, z), cards.clone())); }
                                }
                                let under: Vec<CardSnap> = p.circles.values().flat_map(|c| c.under.clone()).collect();
                                if !under.is_empty() && ui.small_button(format!("{} cards under units ({})", who, under.len())).clicked() { state.viewer = Some((format!("{} cards under units", if who == "My" { "My" } else { "Opponent's" }), under)); }
                            }
                        });
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.label("Camera");
                            egui::ComboBox::from_id_salt("cam_preset")
                                .selected_text(state.cam_preset.label())
                                .width(110.0)
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(&mut state.cam_preset, CameraPreset::Arena3D, "3D Arena");
                                    ui.selectable_value(&mut state.cam_preset, CameraPreset::Dramatic, "Dramatic");
                                    ui.selectable_value(&mut state.cam_preset, CameraPreset::Tactical, "Tactical");
                                });
                        });
                        ui.checkbox(&mut state.show_holograms, "Show units standing up");
                        if state.solo {
                            ui.checkbox(&mut state.auto_flip, "Turn the table to whoever plays");
                            if ui.button("Flip side now").clicked() {
                                state.auto_flip = false;
                                state.local_player = 1 - state.local_player;
                            }
                        }
                        ui.label(RichText::new("Right-drag the table to turn the camera. Drag a hand card onto a glowing circle to play it there.").small().weak());
                    });
            });
    }

    // unified tabbed left panel: Effects Watcher & Battle Log
    if (state.show_effects || state.show_log) && !state.menu_open {
        let top = my_stats.bottom() + 10.0 + 6.0 * 23.0 + 8.0;
        // the list; its frame and tabs need 44 more, and "Menu", "Log" and "Effects" stay free below
        let max_h = (screen.bottom() - top - 44.0 - 66.0).max(96.0);
        let panel_w = if compact { 214.0 } else { 262.0 };
        let inner_w = panel_w - 16.0;
        let row_w = inner_w - 14.0;
        egui::Area::new(egui::Id::new("vg_side_panel"))
            .order(egui::Order::Foreground)
            .fixed_pos(Pos2::new(screen.left() + 8.0, top))
            .show(ctx, |ui| {
                egui::Frame::NONE
                    .fill(theme::PANEL_BG)
                    .stroke(Stroke::new(1.2_f32, theme::a(theme::CYAN, 175)))
                    .corner_radius(6.0)
                    .inner_margin(8.0)
                    .show(ui, |ui| {
                        ui.set_width(inner_w);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            let fx_ready = snap.effects.iter().filter(|w| w.owner == me_idx && w.state == WatchState::Ready).count();
                            let fx_label = if fx_ready > 0 { format!("EFFECTS ({})", fx_ready) } else { "EFFECTS".to_string() };
                            let fx_on = state.show_effects;
                            let log_on = state.show_log && !state.show_effects;
                            if ui.selectable_label(fx_on, RichText::new(fx_label).font(theme::display(13.5)).color(if fx_ready > 0 { COL_EFFECT } else if fx_on { theme::ICE } else { theme::CYAN_SOFT })).clicked() {
                                state.show_effects = true;
                                state.show_log = false;
                            }
                            if ui.selectable_label(log_on, RichText::new("LOG").font(theme::display(13.5)).color(if log_on { theme::ICE } else { theme::CYAN_SOFT })).clicked() {
                                state.show_log = true;
                                state.show_effects = false;
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.small_button("×").on_hover_text("Hide panel").clicked() {
                                    state.show_effects = false;
                                    state.show_log = false;
                                }
                            });
                        });
                        ui.separator();
                        if state.show_effects {
                            let mut list: Vec<&EffectWatch> = snap.effects.iter().filter(|w| w.owner == me_idx).collect();
                            let place = |z: &str| ["VC", "RC", "GC", "hand", "order", "crest"].iter().position(|x| *x == z).unwrap_or(9);
                            // cards in the soul, drop and so on only matter once they can do something
                            list.retain(|w| {
                                place(&w.zone) < 9
                                    || matches!(w.state, WatchState::Ready | WatchState::Active)
                                    || (w.state == WatchState::Armed && w.kind == AbilityKind::Act)
                                    || state.req.as_ref().is_some_and(|r| {
                                        asking_this_auto(r, w)
                                            || (r.kind == DecisionKind::Select && r.standby && matching_option(r, w).is_some())
                                    })
                            });
                            list.sort_by_key(|w| (w.state, place(&w.zone), w.name.clone()));
                            if list.is_empty() {
                                ui.label(RichText::new("No effects on your cards right now.").size(12.5).weak());
                            }
                            ScrollArea::vertical().id_salt("vg_effects_list").max_height(max_h).show(ui, |ui| {
                                ui.set_width(inner_w - 6.0);
                                for st in [WatchState::Ready, WatchState::Armed, WatchState::Active, WatchState::Blocked, WatchState::Used, WatchState::Manual] {
                                    let part: Vec<&&EffectWatch> = list.iter().filter(|w| w.state == st).collect();
                                    if part.is_empty() { continue; }
                                    let (word, col) = if st == WatchState::Used {
                                        ("USED", state_look(st).1)
                                    } else {
                                        state_look(st)
                                    };
                                    egui::CollapsingHeader::new(RichText::new(format!("{} ({})", word, part.len())).font(theme::display(14.0)).color(col))
                                        .id_salt(("vg_fx", word))
                                        .default_open(matches!(st, WatchState::Ready | WatchState::Armed | WatchState::Blocked))
                                        .show(ui, |ui| {
                                            let asking: Vec<bool> = part.iter().map(|w| state.req.as_ref().is_some_and(|r| asking_this_auto(r, w))).collect();
                                            let same = |ia: usize, ib: usize| {
                                                let (a, b) = (part[ia], part[ib]);
                                                !asking[ia]
                                                    && !asking[ib]
                                                    && (&a.name, &a.zone, a.ability, &a.reasons, &a.text) == (&b.name, &b.zone, b.ability, &b.reasons, &b.text)
                                            };
                                            for (i, w) in part.iter().enumerate() {
                                                // copies of a card with the same answer share one line; ready or actively prompted ones stay apart
                                                let copies = if st == WatchState::Ready || asking[i] { 1 } else {
                                                    if (0..i).any(|j| same(j, i)) { continue; }
                                                    (0..part.len()).filter(|&j| same(j, i)).count()
                                                };
                                                effect_row(ui, w, copies, &snap, state, &mut send_answer, col, pulse, row_w);
                                            }
                                        });
                                }
                            });
                        } else {
                            ScrollArea::vertical().id_salt("vg_log").max_height(max_h).stick_to_bottom(true).show(ui, |ui| {
                                for line in snap.log_lines.iter().rev().take(60).rev() {
                                    let col = if line.contains("TRIGGER") {
                                        Color32::from_rgb(255, 220, 80)
                                    } else if line.contains("[ACT]") || line.contains("[AUTO]") {
                                        Color32::from_rgb(255, 165, 75)
                                    } else if line.contains("HIT!") || line.contains("wins") {
                                        Color32::from_rgb(255, 125, 115)
                                    } else {
                                        Color32::from_rgb(205, 225, 232)
                                    };
                                    ui.label(RichText::new(line).size(12.5).color(col));
                                }
                            });
                        }
                    });
            });
    }

    // online status and chat
    if !state.net_status.is_empty() || !state.chat_log.is_empty() || state.chat_out.is_some() {
        egui::Area::new(egui::Id::new("vg_chat"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::RIGHT_BOTTOM, Vec2::new(-16.0, -120.0))
            .show(ctx, |ui| {
                egui::Frame::NONE
                    .fill(Color32::from_rgba_unmultiplied(4, 18, 26, 215))
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(60, 170, 200)))
                    .corner_radius(6.0)
                    .inner_margin(8.0)
                    .show(ui, |ui| {
                        ui.set_width(250.0);
                        if !state.net_status.is_empty() {
                            ui.label(RichText::new(&state.net_status).small().color(Color32::from_rgb(120, 235, 165)));
                        }
                        ScrollArea::vertical().id_salt("vg_chat_log").max_height(110.0).stick_to_bottom(true).show(ui, |ui| {
                            for l in &state.chat_log {
                                ui.label(RichText::new(l).small().color(Color32::from_rgb(150, 220, 255)));
                            }
                        });
                        ui.horizontal(|ui| {
                            let r = ui.add(egui::TextEdit::singleline(&mut state.chat_input).hint_text("Say something...").desired_width(180.0));
                            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                            if (ui.button("Send").clicked() || enter) && !state.chat_input.trim().is_empty() {
                                state.chat_out = Some(std::mem::take(&mut state.chat_input));
                            }
                        });
                    });
            });
    }

    // banners (turn start, stride...) on top of the table
    let banner_painter = egui::Painter::new(ctx.clone(), egui::LayerId::new(egui::Order::Foreground, egui::Id::new("vg_banners")), screen);
    state.anims.paint_banners(&banner_painter, screen);

    // the cards of a zone in a list; before the card view, which shows the one under the mouse
    if let Some((title, cards)) = state.viewer.clone() {
        let mut close = false;
        egui::Window::new(title).collapsible(false).default_width(420.0).default_pos(Pos2::new(screen.left() + 310.0, screen.top() + 130.0)).show(ctx, |ui| {
            if cards.is_empty() {
                ui.label("(empty)");
            } else {
                ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                    for c in &cards {
                        let known = is_known(c, me_idx);
                        let side = match (c.zone.as_str(), c.face_up) { ("gzone", true) => ", face up", ("damage" | "bind" | "order", false) => ", face down", _ => "" };
                        let label = if known { format!("{} (G{}, PWR {}){}", drawable(&c.name), c.grade, c.power, side) } else { "Face-down card".into() };
                        if ui.selectable_label(false, label).hovered() && known {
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

    // card view while hovering a card
    if let Some(c) = state.hover_card.clone() {
        if state.drag_uid.is_none() && is_known(&c, me_idx) {
            let c = CardSnap { face_up: true, ..c };
            // on the side of the mouse with more room, clear of the action list and my hand
            let mouse = pointer_pos.unwrap_or(screen.center());
            let from_list = state.action_hover == Some(c.uid);
            let left_edge = screen.left() + 8.0;
            let right_edge = screen.right() - if state.req.is_some() { 308.0 } else { 8.0 };
            let stop_l = (mouse.x - 60.0).min(right_edge);
            let (room_l, room_r) = (stop_l - left_edge, right_edge - mouse.x - 60.0);
            let to_left = room_l >= room_r;
            let border = 24.0;
            let w = (room_l.max(room_r) - border).clamp(320.0, 680.0);
            let y = card_view_top;
            let h = (screen.bottom() - y - border - 150.0).max(300.0);
            let x = if to_left { (stop_l - w - border).max(left_edge).min(screen.left() + 150.0) } else { right_edge - w - border };
            egui::Area::new(egui::Id::new("vg_inspect"))
                .order(egui::Order::Tooltip)
                .fixed_pos(Pos2::new(x, y))
                .interactable(false)
                .show(ctx, |ui| {
                    egui::Frame::NONE
                        .fill(Color32::from_rgba_unmultiplied(4, 18, 28, 248))
                        .stroke(Stroke::new(1.5_f32, if state.hover_effect_ready { COL_EFFECT } else { theme::CYAN }))
                        .corner_radius(8.0)
                        .inner_margin(10.0)
                        .show(ui, |ui| {
                            ui.set_width(w);
                            let fx: Vec<&EffectWatch> = snap.effects.iter().filter(|w| w.uid == c.uid).collect();
                            draw_card_inspector_snap(ui, &c, state.hover_effect_ready, &fx, textures, ctx, Vec2::new(w, h), !from_list);
                        });
                });
        }
    }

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

    // Manual Override drawer
    let by_hand = |cmd| DecisionAnswer::ManualFor(me_idx, cmd);
    if state.manual_open {
        let mut open = state.manual_open;
        egui::Window::new("By hand").open(&mut open).default_width(400.0).default_pos(Pos2::new(screen.left() + 310.0, screen.top() + 130.0)).show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.small_button("Draw 1").clicked() { send_answer = Some(by_hand(ManualCmd::Draw)); }
                if ui.small_button("Soul-Charge 1").clicked() { send_answer = Some(by_hand(ManualCmd::SoulCharge)); }
                if ui.small_button("Counter-Blast 1").clicked() { send_answer = Some(by_hand(ManualCmd::CounterBlast)); }
                if ui.small_button("Counter-Charge 1").clicked() { send_answer = Some(by_hand(ManualCmd::CounterCharge)); }
                if ui.small_button("Energy +1").clicked() { send_answer = Some(by_hand(ManualCmd::EnergyAdd)); }
                if ui.small_button("Energy -1").clicked() { send_answer = Some(by_hand(ManualCmd::EnergySub)); }
                if ui.small_button("Shuffle").clicked() { send_answer = Some(by_hand(ManualCmd::Shuffle)); }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("Look at the top:");
                for n in [1, 3, 5, 7, 10] {
                    if ui.small_button(n.to_string()).clicked() { send_answer = Some(by_hand(ManualCmd::LookTop(n))); }
                }
                if ui.small_button("Search the deck").clicked() { send_answer = Some(by_hand(ManualCmd::SearchDeck)); }
            });
            ui.separator();
            const ZONES: [&str; 6] = ["My units", "Opponent's units", "My hand", "My drop", "My soul", "My damage"];
            ui.horizontal_wrapped(|ui| {
                for (i, z) in ZONES.iter().enumerate() {
                    ui.selectable_value(&mut state.manual_zone, i, *z);
                }
            });
            let (mine, theirs) = (&snap.players[me_idx], &snap.players[opp_idx]);
            let cards: Vec<CardSnap> = match state.manual_zone {
                0 => mine.circles.values().chain(&mine.mate).cloned().collect(),
                1 => theirs.circles.values().chain(&theirs.mate).cloned().collect(),
                2 => mine.hand.clone(),
                3 => mine.drop.clone(),
                4 => mine.soul.clone(),
                _ => mine.damage.clone(),
            };
            let units = state.manual_zone < 2;
            ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                for u in &cards {
                    let r = ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(if is_known(u, me_idx) { drawable(&u.name) } else { "Face-down card".into() }).small());
                        let mut cmd = None;
                        if units {
                            if ui.small_button("+5k").clicked() { cmd = Some(ManualCmd::PowerMod(u.uid, 5000)); }
                            if ui.small_button("-5k").clicked() { cmd = Some(ManualCmd::PowerMod(u.uid, -5000)); }
                            if ui.small_button("+1 critical").clicked() { cmd = Some(ManualCmd::CritAdd(u.uid, 1)); }
                            if ui.small_button(if u.rest { "Stand" } else { "Rest" }).clicked() { cmd = Some(ManualCmd::ToggleRest(u.uid)); }
                            if u.circle.as_deref() != Some("VC") && ui.small_button("Retire").clicked() { cmd = Some(ManualCmd::Retire(u.uid)); }
                        } else if ui.small_button("Call").clicked() { cmd = Some(ManualCmd::Call(u.uid)); }
                        if u.circle.as_deref() != Some("VC") {
                            for (z, label, here) in [("hand", "Hand", 2), ("drop", "Drop", 3), ("soul", "Soul", 4), ("deck", "Deck bottom", 9)] {
                                if state.manual_zone != here && ui.small_button(label).clicked() { cmd = Some(ManualCmd::MoveToZone(u.uid, z.into())); }
                            }
                        }
                        if let Some(c) = cmd { send_answer = Some(by_hand(c)); }
                    });
                    if r.response.hovered() { state.action_hover = Some(u.uid); }
                }
            });
        });
        state.manual_open = open;
    }

    if let Some(ans) = send_answer.filter(|a| state.meant(a)) {
        let _ = tx.send(ans);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::card_inspector::state_look_for;

    fn sample_watch(uid: u64, ability: Option<usize>, kind: AbilityKind, state: WatchState, name: &str, text: &str, reasons: Vec<&str>) -> EffectWatch {
        EffectWatch {
            uid,
            ability,
            owner: 0,
            name: name.into(),
            zone: "VC".into(),
            kind,
            state,
            timing: "When this unit attacks".into(),
            text: text.into(),
            reasons: reasons.into_iter().map(Into::into).collect(),
            by_hand: None,
        }
    }

    fn sample_req(kind: DecisionKind, standby: bool, source_uid: Option<u64>, prompt: &str, options: Vec<DecisionOption>) -> DecisionRequest {
        DecisionRequest {
            seq: 1,
            kind,
            player: 0,
            phase: "main".into(),
            prompt: prompt.into(),
            options,
            min: 1,
            max: 1,
            standby,
            source_uid,
            is_circle_choice: false,
            error: None,
        }
    }

    /// "My seeker starting vanguard didn't activate ability when I legioned": the second click of a
    /// double-click on "OK" was taken as the "No" to the question after it.
    #[test]
    fn a_double_click_does_not_answer_the_next_question() {
        let mut state = BoardUiState::new();
        let deck = crate::engine::decks::DeckList { name: "t".into(), format: Format::Premium, main: vec!["FE-002".into(); 10], ride: vec![], g: vec![], starter: None };
        let table = crate::engine::state::GameState::new(crate::cards::CardDb::load(), Format::Premium, crate::engine::protocol::GameMode::VsBot, 5, [deck.clone(), deck], None, None);
        let snap = || table.snapshot();
        let ask = |seq: u64| Some(DecisionRequest { seq, ..sample_req(DecisionKind::YesNo, true, None, "Use File's ability?", vec![]) });
        let no = |seq: u64| DecisionAnswer::Indices { seq, indices: vec![1], circle: None };
        let earlier = |s: &mut BoardUiState| s.asked_at = Instant::now().checked_sub(TOO_EARLY * 2).unwrap();
        state.show(snap(), ask(1), vec![]);
        assert!(!state.meant(&no(1)), "it has only just come up");
        assert!(state.meant(&DecisionAnswer::Quit), "leaving the match always works");
        earlier(&mut state);
        assert!(state.meant(&no(1)));
        // the same question again, with news from the table: no need to wait once more
        state.show(snap(), ask(1), vec![]);
        assert!(state.meant(&no(1)));
        state.show(snap(), ask(2), vec![]);
        assert!(!state.meant(&no(2)));
    }

    /// Draws the table of a match, without a window: a unit in the back row and seven cards in
    /// hand, all of them to choose from. The mouse goes to a place and may click there.
    fn at_the_table(size: (f32, f32), kind: DecisionKind, mouse: (f32, f32), click: bool) -> (BoardUiState, egui::Context, u64, Vec<u64>) {
        let (state, ctx, unit, hand, _) = asked_at_the_table(size, sample_req(kind, false, None, "Choose a card", vec![]), mouse, click);
        (state, ctx, unit, hand)
    }
    /// The same with a certain question, and every text on the screen with its place.
    fn asked_at_the_table(size: (f32, f32), mut req: DecisionRequest, mouse: (f32, f32), click: bool) -> (BoardUiState, egui::Context, u64, Vec<u64>, Vec<(String, Rect)>) {
        let deck = crate::engine::decks::DeckList { name: "t".into(), format: Format::Premium, main: vec!["FE-002".into(); 10], ride: vec![], g: vec![], starter: None };
        let mut g = crate::engine::state::GameState::new(crate::cards::CardDb::load(), Format::Premium, GameMode::VsBot, 5, [deck.clone(), deck], None, None);
        for (p, c) in [(0, "VC"), (1, "VC"), (0, "BC")] {
            let u = g.new_card("FE-002", p, "hand");
            g.move_card(u, "field", Some(c), Some(true), false, false, false);
        }
        let hand: Vec<u64> = (0..7).map(|_| g.new_card("FE-002", 0, "hand")).collect();
        let unit = g.units_in(0, "RC")[0];
        req.options = std::iter::once(&unit).chain(&hand).map(|u| { let mut o = DecisionOption::simple("act", "Use it"); o.card_uid = Some(*u); o }).collect();
        let (mut state, mut textures, ctx) = (BoardUiState::new(), TextureCache::offline(), egui::Context::default());
        let ((tx, _rx), at) = (std::sync::mpsc::channel(), Pos2::new(mouse.0, mouse.1));
        theme::install(&ctx);
        state.show(g.snapshot(), Some(req), vec![]);
        state.asked_at = Instant::now().checked_sub(TOO_EARLY * 2).unwrap();
        let button = |pressed: bool| if click { vec![egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() }] } else { vec![] };
        let mut texts = Vec::new();
        for events in [vec![], vec![egui::Event::PointerMoved(at)], vec![], button(true), button(false), vec![]] {
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(size.0, size.1))), events, ..Default::default() };
            let drawn = ctx.run(input, |ctx| render_board(ctx, &mut state, &tx, &mut textures, &mut false));
            texts = drawn.shapes.iter().filter_map(|s| match &s.shape { egui::Shape::Text(t) => Some((t.galley.text().to_string(), t.visual_bounding_rect())), _ => None }).collect();
        }
        (state, ctx, unit, hand, texts)
    }

    /// The "ACT" mark of a back-row unit lies right above the hand, whose area for the mouse
    /// reached higher than its cards and took the clicks that were meant for the unit.
    #[test]
    fn a_click_on_a_back_row_unit_is_not_taken_by_the_hand() {
        for (size, mark, card) in [((1360.0, 860.0), (672.0, 652.0), (672.0, 760.0)), ((1024.0, 680.0), (506.0, 508.0), (506.0, 600.0))] {
            let (state, _, unit, _) = at_the_table(size, DecisionKind::Action, mark, true);
            assert_eq!(state.card_menu_uid, Some(unit), "the lower end of the unit at {size:?}");
            let (state, _, _, hand) = at_the_table(size, DecisionKind::Action, card, true);
            assert!(state.card_menu_uid.is_some_and(|u| hand.contains(&u)), "a card of the hand at {size:?}");
        }
    }

    /// The view of the card under the mouse lay over the question that was being asked.
    #[test]
    fn a_question_is_not_covered_by_the_view_of_a_card() {
        for (size, unit) in [((1360.0, 860.0), (672.0, 600.0)), ((1024.0, 680.0), (506.0, 470.0))] {
            let view = |kind| at_the_table(size, kind, unit, false).1.memory(|m| m.area_rect(egui::Id::new("vg_inspect"))).expect("the card is shown");
            // one line of text: the bar is 38 high, around 34 below the banners
            assert!(view(DecisionKind::Select).top() >= 54.0 + 34.0 + 19.0, "{size:?}: {:?}", view(DecisionKind::Select));
            assert!(view(DecisionKind::Select).bottom() < size.1 && view(DecisionKind::Action).top() < 70.0);
        }
    }

    /// Why an answer was refused stands below the question, however long that is, and above the
    /// view of a card.
    #[test]
    fn a_refused_answer_is_explained_below_the_question() {
        const LONG: &str = "Cost: choose one or more cards with \"Blaster\" in their card names from your hand or your drop zone, with grades adding up to 5 or greater";
        for (size, unit) in [((1360.0, 860.0), (672.0, 600.0)), ((1024.0, 680.0), (506.0, 470.0))] {
            let mut req = sample_req(DecisionKind::Select, false, None, LONG, vec![]);
            req.error = Some("These add up to 2 only".into());
            let (_, ctx, _, _, texts) = asked_at_the_table(size, req, unit, false);
            let place = |what: &str| texts.iter().filter(|t| t.0 == what).map(|t| t.1).reduce(|a, b| a.union(b)).unwrap_or_else(|| panic!("{what}: {texts:?}"));
            let (question, why) = (place(LONG), place("These add up to 2 only"));
            assert!(question.height() > 40.0 && why.top() > question.bottom(), "{size:?}: {question:?} {why:?}");
            let view = ctx.memory(|m| m.area_rect(egui::Id::new("vg_inspect"))).expect("the card is shown");
            assert!(view.top() > why.bottom() && view.bottom() < size.1, "{size:?}: {why:?} {view:?}");
        }
    }

    #[test]
    fn matching_option_distinguishes_standby_auto_abilities_on_same_card() {
        let first = sample_watch(7, Some(0), AbilityKind::Auto, WatchState::Ready, "Alpha", "［Power］＋5000。", vec![]);
        let second = sample_watch(7, Some(1), AbilityKind::Auto, WatchState::Ready, "Alpha", "Draw a card.", vec![]);
        let act = sample_watch(7, Some(2), AbilityKind::Act, WatchState::Ready, "Alpha", "Draw a card.", vec![]);

        let mut o0 = DecisionOption::simple("select", drawable("Alpha: Draw a card."));
        o0.card_uid = Some(7);
        let mut o1 = DecisionOption::simple("select", drawable("Alpha: ［Power］＋5000。"));
        o1.card_uid = Some(7);
        let req = sample_req(DecisionKind::Select, true, None, "Choose an automatic ability to resolve", vec![o0, o1]);

        assert_eq!(matching_option(&req, &first), Some(1));
        assert_eq!(matching_option(&req, &second), Some(0));
        assert_eq!(matching_option(&req, &act), None);

        // Non-standby Select should not match ACT/order rows either.
        let plain_select = sample_req(DecisionKind::Select, false, None, "Choose a card", req.options.clone());
        assert_eq!(matching_option(&plain_select, &first), None);
    }

    #[test]
    fn matching_option_handles_action_act_order_and_blitz() {
        let act = sample_watch(10, Some(1), AbilityKind::Act, WatchState::Ready, "Knight", "Counter Blast 1.", vec![]);
        let order = sample_watch(11, None, AbilityKind::Cont, WatchState::Ready, "Order", "Draw 1.", vec![]);

        let mut o_act = DecisionOption::simple("act", "Use Knight");
        o_act.card_uid = Some(10);
        o_act.ai_idx = Some(1);
        let mut o_blitz = DecisionOption::simple("blitz", "Play Order");
        o_blitz.card_uid = Some(11);
        let req = sample_req(DecisionKind::Action, false, None, "Choose an action", vec![o_act, o_blitz]);

        assert_eq!(matching_option(&req, &act), Some(0));
        assert_eq!(matching_option(&req, &order), Some(1));
        let other_act = sample_watch(10, Some(0), AbilityKind::Act, WatchState::Ready, "Knight", "Other.", vec![]);
        assert_eq!(matching_option(&req, &other_act), None);
    }

    #[test]
    fn asking_this_auto_matches_exact_standby_yesno_prompt() {
        let w = sample_watch(5, Some(0), AbilityKind::Auto, WatchState::Armed, "Beta", "［Power］＋5000。", vec![]);
        let other_ab = sample_watch(5, Some(1), AbilityKind::Auto, WatchState::Armed, "Beta", "Draw a card.", vec![]);
        let empty = sample_watch(5, Some(2), AbilityKind::Auto, WatchState::Armed, "Beta", "", vec![]);

        let prompt = drawable("Use Beta's ability?\nCost: CB1\n［Power］＋5000。");
        let req = sample_req(DecisionKind::YesNo, true, Some(5), &prompt, vec![]);

        assert!(asking_this_auto(&req, &w));
        assert!(!asking_this_auto(&req, &other_ab));
        assert!(!asking_this_auto(&req, &empty));

        let non_standby = sample_req(DecisionKind::YesNo, false, Some(5), &prompt, vec![]);
        assert!(!asking_this_auto(&non_standby, &w));

        let other_uid = sample_req(DecisionKind::YesNo, true, Some(6), &prompt, vec![]);
        assert!(!asking_this_auto(&other_uid, &w));
    }

    #[test]
    fn used_labels_distinguish_fight_and_turn_limits() {
        let fight = sample_watch(1, Some(0), AbilityKind::Auto, WatchState::Used, "Divine", "Once per fight.", vec!["already used this fight"]);
        let turn = sample_watch(2, Some(0), AbilityKind::Act, WatchState::Used, "Opt", "1/Turn.", vec!["already used this turn"]);

        assert_eq!(used_note(&fight.reasons), "Already used this fight");
        assert_eq!(used_note(&turn.reasons), "Can be used again next turn");
        assert_eq!(state_look_for(&fight).0, "USED THIS FIGHT");
        assert_eq!(state_look_for(&turn).0, "USED THIS TURN");
    }
}
