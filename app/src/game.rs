//! The duel screen: board on the playmat, animated cards, highlights for every
//! card that can do something right now (orange = an effect you can use),
//! click-a-card menus, drag-to-circle placement, prompts, banners and the log.
use crate::assets::Assets;
use crate::engine::Engine;
use crate::model::*;
use crate::net::{self, Conn, NetEvent, NetMsg};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, epaint::Mesh, pos2, text::LayoutJob, vec2,
};
use std::collections::{HashMap, VecDeque};
use std::f32::consts::PI;

// one player's half uses the printed playmat's pixel layout (875 x 495)
const MAT_W: f32 = 875.0;
const MAT_H: f32 = 495.0;
const CW: f32 = 88.0;
const CH: f32 = 128.0;
const GAP: f32 = 34.0;
const Y0: f32 = 650.0;
const VX0: f32 = -180.0;
const VX1: f32 = 1055.0;
const VY0: f32 = 95.0;
const VY1: f32 = 1302.0;
const HAND_PY: f32 = 540.0;
const HAND_SCALE: f32 = 1.3;

fn zone_px(name: &str) -> (f32, f32) {
    match name {
        "VC" | "soul" => (437.0, 192.0),
        "FL" => (270.0, 192.0),
        "FR" => (604.0, 192.0),
        "BL" => (270.0, 385.0),
        "BC" => (437.0, 385.0),
        "BR" => (604.0, 385.0),
        "GC" => (437.0, 35.0),
        "A1" => (-75.0, 192.0),
        "A2" => (960.0, 192.0),
        "A3" => (-75.0, 385.0),
        "A4" => (960.0, 385.0),
        "order" => (120.0, 141.0),
        "damage" => (123.0, 347.0),
        "crest" => (123.0, 34.0),
        "trigger" => (755.0, 80.0),
        "deck" => (755.0, 202.0),
        "drop" => (755.0, 367.0),
        "ridedeck" => (849.0, 203.0),
        "bind" => (849.0, 367.0),
        "gzone" => (-75.0, 385.0),
        "gfaceup" => (-75.0, 60.0),
        _ => (437.0, 192.0),
    }
}

pub const HL_ACTION: Color32 = Color32::from_rgb(70, 230, 120);
pub const HL_EFFECT: Color32 = Color32::from_rgb(255, 150, 30);
pub const HL_SELECT: Color32 = Color32::from_rgb(80, 170, 255);
pub const HL_PICKED: Color32 = Color32::from_rgb(200, 90, 255);
pub const HL_SOURCE: Color32 = Color32::from_rgb(255, 220, 60);
const GOLD: Color32 = Color32::from_rgb(235, 200, 110);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Seat {
    Human,
    Bot,
    Remote,
}

#[derive(Clone, Copy)]
struct Anim {
    pos: Pos2,
    ang: f32,
    face: f32,
    scale: f32,
}

#[derive(Clone)]
struct Target {
    pos: Pos2,
    ang: f32,
    face: bool,
    z: i32,
    show: bool,
    scale: f32,
}

struct Banner {
    text: String,
    sub: String,
    color: Color32,
    t: f32,
    dur: f32,
}

struct Floater {
    uid: u32,
    text: String,
    color: Color32,
    t: f32,
}

pub enum Outcome {
    None,
    Leave,
}

pub struct Match {
    pub seats: [Seat; 2],
    engine_local: bool,
    conn: Option<Conn>,
    pub you: u8,
    hotseat: bool,
    pub names: [String; 2],
    pub state: State,
    started: bool,
    wait_t: f32,
    bot_t: f32,
    sent_seq: Option<u64>,
    log: Vec<(String, Color32)>,
    anims: HashMap<u32, Anim>,
    banners: VecDeque<Banner>,
    floaters: Vec<Floater>,
    flashes: HashMap<u32, f32>,
    last_power: HashMap<u32, i64>,
    picked: Vec<usize>,
    placing: Option<usize>,
    menu: Option<(u32, Pos2)>,
    hovered: Option<u32>,
    ui_hover: Option<u32>,
    info: Option<u32>,
    dragging: Option<u32>,
    view_side: u8,
    auto_flip: bool,
    reveal: bool,
    time: f32,
    status: String,
    chat: String,
    pub anim_speed: f32,
    pub bot_delay: f32,
    remote_deck: Option<(Deck, String)>,
    host_cfg: Option<(Deck, String, String)>,
    error: Option<String>,
    show_log: bool,
}

impl Match {
    fn blank(seats: [Seat; 2], engine_local: bool, you: u8, names: [String; 2]) -> Self {
        Self {
            seats,
            engine_local,
            conn: None,
            you,
            hotseat: seats == [Seat::Human, Seat::Human],
            names,
            state: State::default(),
            started: false,
            wait_t: 0.0,
            bot_t: 0.0,
            sent_seq: None,
            log: vec![],
            anims: HashMap::new(),
            banners: VecDeque::new(),
            floaters: vec![],
            flashes: HashMap::new(),
            last_power: HashMap::new(),
            picked: vec![],
            placing: None,
            menu: None,
            hovered: None,
            ui_hover: None,
            info: None,
            dragging: None,
            view_side: you,
            auto_flip: false,
            reveal: seats == [Seat::Human, Seat::Human],
            time: 0.0,
            status: String::new(),
            chat: String::new(),
            anim_speed: 1.0,
            bot_delay: 0.7,
            remote_deck: None,
            host_cfg: None,
            error: None,
            show_log: true,
        }
    }

    /// vs bot / hot-seat: the engine runs here and starts right away
    pub fn local(engine: &Engine, seats: [Seat; 2], decks: [&Deck; 2], names: [String; 2], format: &str, seed: u64) -> Self {
        let mut m = Self::blank(seats, true, 1, names.clone());
        match engine.start(format, seed, [(decks[0], &names[0]), (decks[1], &names[1])]) {
            Ok(s) => {
                m.started = true;
                m.apply(s);
            }
            Err(e) => m.error = Some(format!("{e:#}")),
        }
        m
    }

    /// host: waits for the guest's deck, then starts
    pub fn host(port: u16, deck: Deck, name: String, format: String) -> Self {
        let mut m = Self::blank([Seat::Human, Seat::Remote], true, 1, [name.clone(), "Opponent".into()]);
        m.conn = Some(net::host(port));
        m.host_cfg = Some((deck, name, format));
        m.status = format!("Opening port {port}…");
        m
    }

    /// guest: sends its deck, then mirrors the host's game
    pub fn join(addr: String, port: u16, deck: Deck, name: String, cards: Vec<CardDef>) -> Self {
        let mut m = Self::blank([Seat::Remote, Seat::Human], false, 2, ["Host".into(), name.clone()]);
        m.view_side = 2;
        let c = net::join(addr, port);
        c.send(NetMsg::Hello { name, deck, cards, version: env!("CARGO_PKG_VERSION").into() });
        m.conn = Some(c);
        m.status = "Connecting…".into();
        m
    }

    fn viewer(&self) -> u8 {
        if self.hotseat && self.auto_flip {
            if let Some(r) = &self.state.req {
                if r.kind != "wait" {
                    return r.player();
                }
            }
        }
        self.view_side
    }

    fn can_answer(&self) -> bool {
        let Some(r) = &self.state.req else { return false };
        if r.kind == "wait" || self.state.finished || r.options.is_empty() {
            return false;
        }
        if self.sent_seq == Some(self.state.seq) {
            return false;
        }
        let p = r.player();
        self.seats[(p as usize).saturating_sub(1).min(1)] == Seat::Human && (self.hotseat || p == self.you)
    }

    fn push_log(&mut self, s: impl Into<String>, c: Color32) {
        self.log.push((s.into(), c));
        if self.log.len() > 600 {
            self.log.drain(0..100);
        }
    }

    fn banner(&mut self, text: impl Into<String>, sub: impl Into<String>, color: Color32, dur: f32) {
        if self.banners.len() >= 3 {
            self.banners.pop_front();
        }
        self.banners.push_back(Banner { text: text.into(), sub: sub.into(), color, t: 0.0, dur });
    }

    fn name_of(&self, uid: Option<u32>, pool: &HashMap<String, CardDef>) -> String {
        uid.and_then(|u| self.state.view.card(u))
            .and_then(|c| c.def.as_ref().map(|d| d.name.clone()).or_else(|| pool.get(&c.id).map(|d| d.name.clone())))
            .unwrap_or_default()
    }

    fn me_word(&self, p: u8) -> String {
        if self.hotseat {
            self.names[(p as usize).saturating_sub(1).min(1)].clone()
        } else if p == self.you {
            "YOUR".into()
        } else {
            "OPPONENT'S".into()
        }
    }

    /// take a new engine state: animate its events, forward it to the guest
    fn apply(&mut self, s: State) {
        self.apply_with(s, &HashMap::new());
    }

    fn apply_with(&mut self, s: State, pool: &HashMap<String, CardDef>) {
        if let Some(c) = &self.conn {
            if self.engine_local {
                let you = if self.seats[0] == Seat::Remote { 1 } else { 2 };
                c.send(NetMsg::State { state: net::filter_state(&s, you) });
            }
        }
        let old_view = std::mem::take(&mut self.state.view);
        self.state = State { view: old_view, ..s.clone() };
        for ev in &s.events {
            self.on_event(ev, &s, pool);
        }
        self.state = s;
        self.picked.clear();
        self.placing = None;
        self.menu = None;
        self.wait_t = 0.0;
        self.bot_t = 0.0;
        if let Some(e) = &self.state.error {
            self.error = Some(e.clone());
        }
        // power changes float above the unit
        let mut changes = vec![];
        for c in self.state.view.cards.values() {
            if let Some(p) = c.power {
                if let Some(old) = self.last_power.get(&c.uid) {
                    if *old != p && c.zone == "field" {
                        changes.push((c.uid, p - old));
                    }
                }
                self.last_power.insert(c.uid, p);
            } else {
                self.last_power.remove(&c.uid);
            }
        }
        for (uid, d) in changes {
            let (t, col) = if d > 0 { (format!("+{d}"), Color32::from_rgb(120, 255, 140)) } else { (format!("{d}"), Color32::from_rgb(255, 110, 110)) };
            self.floaters.push(Floater { uid, text: t, color: col, t: 0.0 });
        }
    }

    fn on_event(&mut self, ev: &Event, s: &State, pool: &HashMap<String, CardDef>) {
        let player_n = |v: &Option<serde_json::Value>| v.as_ref().and_then(|x| x.as_u64()).map(|x| x as u8);
        match ev.kind.as_str() {
            "log" => {
                if let Some(t) = &ev.text {
                    let col = if t.contains("Not automated") || t.contains("by hand") { HL_EFFECT } else { Color32::from_gray(200) };
                    self.push_log(t.clone(), col);
                }
            }
            "trigger" => {
                let t = ev.trigger.clone().unwrap_or_default();
                let (name, col) = match t.as_str() {
                    "crit" => ("CRITICAL TRIGGER!", Color32::from_rgb(255, 210, 40)),
                    "draw" => ("DRAW TRIGGER!", Color32::from_rgb(90, 200, 255)),
                    "heal" => ("HEAL TRIGGER!", Color32::from_rgb(90, 255, 140)),
                    "front" => ("FRONT TRIGGER!", Color32::from_rgb(255, 90, 90)),
                    "stand" => ("STAND TRIGGER!", Color32::from_rgb(80, 255, 230)),
                    "over" => ("OVER TRIGGER!!", Color32::from_rgb(230, 120, 255)),
                    _ => ("TRIGGER!", Color32::WHITE),
                };
                let n = self.name_of(ev.card, pool);
                self.banner(name, n, col, 1.4);
                if let Some(u) = ev.card {
                    self.flashes.insert(u, 1.2);
                }
            }
            "ability" => {
                if let Some(u) = ev.card {
                    self.flashes.insert(u, 1.0);
                    let n = self.name_of(Some(u), pool);
                    let t = ev.atype.clone().unwrap_or_default();
                    self.push_log(format!("⚡ {t} effect: {n}"), HL_EFFECT);
                }
            }
            "manual" => {
                let t = ev.text.clone().unwrap_or_default();
                let n = self.name_of(ev.card, pool);
                self.push_log(format!("✋ {n}: finish by agreement — {t}"), HL_EFFECT);
                self.banner("RESOLVE BY HAND", format!("{n}: {t}"), HL_EFFECT, 2.5);
            }
            "gameover" => {
                self.push_log(ev.text.clone().unwrap_or_else(|| "Game over".into()), GOLD);
            }
            "event" => {
                let name = ev.name.clone().unwrap_or_default();
                let n = self.name_of(ev.card, pool);
                match name.as_str() {
                    "attack" => {
                        let t = self.name_of(ev.target, pool);
                        self.banner("ATTACK!", format!("{n} → {t}"), Color32::from_rgb(255, 80, 60), 0.9);
                    }
                    "hit" => self.banner("HIT!", String::new(), Color32::from_rgb(255, 60, 60), 0.8),
                    "not_hit" => self.banner("GUARDED", String::new(), Color32::from_rgb(120, 200, 255), 0.8),
                    "drive_check" => self.banner("DRIVE CHECK", n, Color32::from_rgb(255, 230, 150), 0.9),
                    "damage_check" => self.banner("DAMAGE CHECK", n, Color32::from_rgb(255, 140, 140), 0.9),
                    "ride" => {
                        if ev.persona == Some(true) {
                            self.banner("PERSONA RIDE!!", n, Color32::from_rgb(255, 120, 230), 1.5);
                        } else {
                            self.banner("RIDE!", n, GOLD, 1.0);
                        }
                    }
                    "stride" => self.banner("STRIDE GENERATION!!", n, Color32::from_rgb(120, 220, 255), 1.5),
                    "intercept" => self.banner("INTERCEPT", n, Color32::from_rgb(120, 200, 255), 0.8),
                    "healed" => self.banner("HEAL", "1 damage healed".to_string(), Color32::from_rgb(90, 255, 140), 0.9),
                    "turn_start" => {
                        let p = player_n(&ev.player).unwrap_or(1);
                        let w = self.me_word(p);
                        let turn = s.view.turn;
                        let txt = if self.hotseat { format!("{w}'S TURN") } else { format!("{w} TURN") };
                        self.banner(txt, format!("Turn {turn}"), if p == self.you || self.hotseat { GOLD } else { Color32::from_rgb(255, 120, 120) }, 1.2);
                        self.push_log(format!("── Turn {turn}: {} ──", self.names[(p as usize).saturating_sub(1).min(1)]), GOLD);
                    }
                    _ => {}
                }
                if let Some(u) = ev.card {
                    if matches!(name.as_str(), "placed" | "ride" | "stride" | "retired") {
                        self.flashes.insert(u, 0.5);
                    }
                }
            }
            _ => {}
        }
    }

    fn send_answer(&mut self, engine: &Engine, a: Answer, pool: &HashMap<String, CardDef>) {
        self.menu = None;
        self.placing = None;
        if self.engine_local {
            match engine.step(Some(&a)) {
                Ok(s) => self.apply_with(s, pool),
                Err(e) => self.error = Some(format!("{e:#}")),
            }
        } else if let Some(c) = &self.conn {
            c.send(NetMsg::Answer { seq: self.state.seq, ans: a });
            self.sent_seq = Some(self.state.seq);
        }
    }

    /// network, waits, the bot. Returns true when the card pool changed.
    pub fn tick(&mut self, engine: &Engine, pool: &mut HashMap<String, CardDef>, dt: f32) -> bool {
        self.time += dt;
        let mut pool_changed = false;
        let mut msgs = vec![];
        if let Some(c) = &self.conn {
            while let Ok(e) = c.rx.try_recv() {
                msgs.push(e);
            }
        }
        for e in msgs {
            match e {
                NetEvent::Listening(s) => self.status = s,
                NetEvent::Connected => {
                    self.status = "Connected.".into();
                    self.push_log("Opponent connected.", GOLD);
                }
                NetEvent::Closed(s) => {
                    self.status = format!("Disconnected: {s}");
                    self.push_log(self.status.clone(), Color32::from_rgb(255, 120, 120));
                }
                NetEvent::Msg(m) => match m {
                    NetMsg::Hello { name, deck, cards, .. } if self.engine_local && !self.started => {
                        if !cards.is_empty() {
                            let _ = engine.add_cards(&cards);
                            pool_changed = true;
                            for d in cards {
                                pool.insert(d.id.clone(), d);
                            }
                        }
                        let Some((my_deck, my_name, format)) = self.host_cfg.clone() else { continue };
                        let problems = engine.validate(&deck, &format);
                        if !problems.is_empty() {
                            if let Some(c) = &self.conn {
                                c.send(NetMsg::Bye { reason: format!("Your deck is not legal for {format}: {}", problems.join(" ")) });
                            }
                            self.status = format!("{name}'s deck was not legal: {}", problems.join(" "));
                            continue;
                        }
                        self.names = [my_name.clone(), name.clone()];
                        if let Some(c) = &self.conn {
                            c.send(NetMsg::Start { you: 2, format: format.clone(), names: self.names.clone() });
                        }
                        let seed = (self.time.to_bits() as u64) ^ std::process::id() as u64 ^ rand::random::<u32>() as u64;
                        match engine.start(&format, seed, [(&my_deck, &my_name), (&deck, &name)]) {
                            Ok(s) => {
                                self.started = true;
                                self.remote_deck = Some((deck, name));
                                self.apply_with(s, pool);
                            }
                            Err(e) => self.error = Some(format!("{e:#}")),
                        }
                    }
                    NetMsg::Start { you, names, .. } if !self.engine_local => {
                        self.you = you;
                        self.view_side = you;
                        self.names = names;
                        self.started = true;
                        self.status = "Game started.".into();
                    }
                    NetMsg::State { state } if !self.engine_local => {
                        for c in state.view.cards.values() {
                            if let Some(d) = &c.def {
                                if !pool.contains_key(&d.id) {
                                    pool.insert(d.id.clone(), d.clone());
                                }
                            }
                        }
                        self.sent_seq = None;
                        self.apply_with(state, pool);
                    }
                    NetMsg::Answer { seq, ans } if self.engine_local => {
                        let remote_turn = self.state.req.as_ref().is_some_and(|r| self.seats[(r.player() as usize).saturating_sub(1).min(1)] == Seat::Remote);
                        if seq == self.state.seq && remote_turn {
                            match engine.step(Some(&ans)) {
                                Ok(s) => self.apply_with(s, pool),
                                Err(e) => self.error = Some(format!("{e:#}")),
                            }
                        }
                    }
                    NetMsg::Chat { from, text } => self.push_log(format!("💬 {from}: {text}"), Color32::from_rgb(150, 220, 255)),
                    NetMsg::Bye { reason } => {
                        self.status = reason.clone();
                        self.push_log(reason, Color32::from_rgb(255, 120, 120));
                    }
                    _ => {}
                },
            }
        }
        if !self.engine_local || !self.started || self.state.finished {
            return pool_changed;
        }
        let Some(r) = self.state.req.clone() else { return pool_changed };
        let speed = self.anim_speed.max(0.2);
        if r.kind == "wait" {
            self.wait_t += dt;
            if self.wait_t >= r.time.unwrap_or(0.5) as f32 / speed {
                match engine.step(None) {
                    Ok(s) => self.apply_with(s, pool),
                    Err(e) => self.error = Some(format!("{e:#}")),
                }
            }
        } else if self.seats[(r.player() as usize).saturating_sub(1).min(1)] == Seat::Bot {
            self.bot_t += dt;
            if self.bot_t >= self.bot_delay / speed {
                let a = engine.bot_answer();
                match engine.step(a.as_ref()) {
                    Ok(s) => self.apply_with(s, pool),
                    Err(e) => self.error = Some(format!("{e:#}")),
                }
            }
        }
        pool_changed
    }

    // ------------------------------------------------------------------
    // layout
    // ------------------------------------------------------------------
    fn at(&self, owner: u8, (px, py): (f32, f32)) -> Pos2 {
        if owner == self.viewer() { pos2(px, Y0 + GAP + py) } else { pos2(MAT_W - px, Y0 - GAP - py) }
    }

    fn base_ang(&self, owner: u8) -> f32 {
        if owner == self.viewer() { 0.0 } else { PI }
    }

    fn shows_face(&self, c: &CardView) -> bool {
        if c.id.is_empty() {
            return false;
        }
        let v = self.viewer();
        if self.reveal && c.zone != "deck" {
            return true;
        }
        net::visible(c, v, self.state.req.as_ref().filter(|_| self.can_answer()))
    }

    fn targets(&self) -> HashMap<u32, Target> {
        let mut out = HashMap::new();
        let view = &self.state.view;
        for pv in &view.players {
            let o = pv.idx;
            let base = self.base_ang(o);
            let mut put = |uid: u32, pos: Pos2, rested: bool, z: i32, show: bool, scale: f32, this: &Self| {
                if let Some(c) = view.card(uid) {
                    let ang = base + if rested || c.rest { PI / 2.0 } else { 0.0 };
                    out.insert(uid, Target { pos, ang, face: this.shows_face(c), z, show, scale });
                }
            };
            let mut on_circle = std::collections::HashSet::new();
            for (name, uid) in &pv.circles {
                on_circle.insert(*uid);
                put(*uid, self.at(o, zone_px(name)), false, 10, true, 1.0, self);
            }
            let vc = self.at(o, zone_px("VC"));
            let sign = if o == self.viewer() { 1.0 } else { -1.0 };
            for c in view.cards.values() {
                if c.owner == o && c.zone == "field" && !on_circle.contains(&c.uid) && c.circle.as_deref() != Some("GC") {
                    put(c.uid, vc + vec2(10.0, 14.0) * sign, false, 9, true, 1.0, self);
                }
            }
            for uid in &pv.soul {
                put(*uid, vc, false, 5, false, 1.0, self);
            }
            let n = pv.gc.len() as f32;
            for (i, uid) in pv.gc.iter().enumerate() {
                let (x, y) = zone_px("GC");
                put(*uid, self.at(o, (x + (i as f32 - (n - 1.0) / 2.0) * 72.0, y)), false, 12, true, 1.0, self);
            }
            let n = pv.hand.len() as f32;
            let sp = (820.0 / n.max(1.0)).min(118.0);
            for (i, uid) in pv.hand.iter().enumerate() {
                let x = 437.0 + (i as f32 - (n - 1.0) / 2.0) * sp;
                put(*uid, self.at(o, (x, HAND_PY)), false, 20 + i as i32, true, HAND_SCALE, self);
            }
            let deck = self.at(o, zone_px("deck"));
            for (i, uid) in pv.deck.iter().enumerate() {
                put(*uid, deck, false, 1, i == 0, 1.0, self);
            }
            let drop = self.at(o, zone_px("drop"));
            let nd = pv.drop.len();
            for (i, uid) in pv.drop.iter().enumerate() {
                put(*uid, drop, false, 1 + i as i32 / 8, i + 1 == nd, 1.0, self);
            }
            for (i, uid) in pv.damage.iter().enumerate() {
                let (x, y) = zone_px("damage");
                put(*uid, self.at(o, (x, y - 70.0 + i as f32 * 28.0)), true, 2 + i as i32, true, 1.0, self);
            }
            let rd = self.at(o, zone_px("ridedeck"));
            for (i, uid) in pv.ridedeck.iter().enumerate() {
                put(*uid, rd + vec2(0.0, i as f32 * 4.0) * sign, false, 1 + i as i32, true, 1.0, self);
            }
            let mut fu = 0;
            let gz = self.at(o, zone_px("gzone"));
            for uid in &pv.gzone {
                let up = view.card(*uid).is_some_and(|c| c.face_up);
                if up {
                    let (x, y) = zone_px("gfaceup");
                    put(*uid, self.at(o, (x, y + fu as f32 * 22.0)), false, 3 + fu, true, 1.0, self);
                    fu += 1;
                } else {
                    put(*uid, gz, false, 1, true, 1.0, self);
                }
            }
            for (i, uid) in pv.trigger.iter().enumerate() {
                let (x, y) = zone_px("trigger");
                put(*uid, self.at(o, (x - i as f32 * 20.0, y)), false, 40 + i as i32, true, 1.15, self);
            }
            for (i, uid) in pv.order.iter().enumerate() {
                let (x, y) = zone_px("order");
                put(*uid, self.at(o, (x + i as f32 * 24.0, y)), false, 3 + i as i32, true, 1.0, self);
            }
            let bind = self.at(o, zone_px("bind"));
            let nb = pv.bind.len();
            for (i, uid) in pv.bind.iter().enumerate() {
                put(*uid, bind, false, 1, i + 1 == nb, 1.0, self);
            }
            for (i, uid) in pv.crest.iter().enumerate() {
                let (x, y) = zone_px("crest");
                put(*uid, self.at(o, (x + i as f32 * 30.0, y)), true, 2, true, 0.55, self);
            }
        }
        out
    }

    // ------------------------------------------------------------------
    // drawing
    // ------------------------------------------------------------------
    pub fn ui(&mut self, ui: &mut egui::Ui, engine: &Engine, pool: &mut HashMap<String, CardDef>, assets: &mut Assets) -> Outcome {
        let dt = ui.input(|i| i.stable_dt).min(0.1);
        let ctx = ui.ctx().clone();
        if self.tick(engine, pool, dt) {
            // new cards from the guest
        }
        ctx.request_repaint();
        let mut out = Outcome::None;
        let mut answer: Option<Answer> = None;

        egui::Panel::left("info").resizable(true).default_size(300.0).min_size(240.0).show(ui, |ui| {
            self.info_panel(ui, pool, assets);
        });
        egui::Panel::right("prompt").resizable(true).default_size(330.0).min_size(260.0).show(ui, |ui| {
            if let Some(a) = self.prompt_panel(ui, &mut out) {
                answer = Some(a);
            }
        });
        egui::CentralPanel::no_frame().show(ui, |ui| {
            if let Some(a) = self.board(ui, pool, assets, dt) {
                answer = Some(a);
            }
        });
        if let Some(a) = answer {
            self.send_answer(engine, a, pool);
        }
        out
    }

    fn info_panel(&mut self, ui: &mut egui::Ui, pool: &HashMap<String, CardDef>, assets: &mut Assets) {
        ui.add_space(6.0);
        let shown = self.hovered.or(self.ui_hover).or(self.info);
        let ctx = ui.ctx().clone();
        let card = shown.and_then(|u| self.state.view.card(u)).cloned();
        let def = card.as_ref().filter(|c| self.shows_face(c)).and_then(|c| c.def.clone().or_else(|| pool.get(&c.id).cloned()));
        let w = ui.available_width() - 8.0;
        let h = (w * 1.457).min(ui.available_height() * 0.55);
        let w = h / 1.457;
        let tex = match &def {
            Some(d) => assets.card(&ctx, d),
            None => assets.back(&ctx),
        };
        ui.vertical_centered(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
            if let Some(t) = tex {
                ui.painter().image(t.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            } else {
                ui.painter().rect_filled(r, 8.0, Color32::from_rgb(40, 40, 60));
                if let Some(d) = &def {
                    ui.painter().text(r.center(), Align2::CENTER_CENTER, &d.name, FontId::proportional(16.0), Color32::WHITE);
                }
            }
        });
        ui.add_space(6.0);
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            match (&def, &card) {
                (Some(d), Some(c)) => card_text(ui, d, Some(c)),
                (Some(d), None) => card_text(ui, d, None),
                (None, Some(_)) => {
                    ui.heading("Face-down card");
                }
                (None, None) => {
                    ui.label(egui::RichText::new("Hover a card to read it.").italics().color(Color32::GRAY));
                }
            }
        });
    }

    fn prompt_panel(&mut self, ui: &mut egui::Ui, out: &mut Outcome) -> Option<Answer> {
        let mut answer = None;
        self.ui_hover = None;
        let view = self.state.view.clone();
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.button("⏏ Leave").clicked() {
                *out = Outcome::Leave;
            }
            if self.hotseat {
                if ui.button("⇅ Flip board").clicked() {
                    self.view_side = 3 - self.view_side;
                }
                ui.checkbox(&mut self.auto_flip, "Auto");
                ui.checkbox(&mut self.reveal, "Show hands");
            }
        });
        if !self.status.is_empty() {
            ui.label(egui::RichText::new(&self.status).color(Color32::from_rgb(150, 220, 255)));
        }
        ui.separator();
        // turn and phase
        let tp = view.turn_player.unwrap_or(1);
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(format!("Turn {}", view.turn)).strong().size(18.0).color(GOLD));
            ui.label(egui::RichText::new(self.names[(tp as usize).saturating_sub(1).min(1)].clone()).size(16.0));
            if let Some(f) = &view.format {
                ui.label(egui::RichText::new(f.to_uppercase()).small().color(Color32::GRAY));
            }
        });
        let phase = self.state.req.as_ref().and_then(|r| r.phase.clone()).or(view.phase.clone()).unwrap_or_default().to_lowercase();
        ui.horizontal(|ui| {
            for p in ["stand", "draw", "ride", "main", "battle", "end"] {
                let on = phase.contains(p);
                let (r, _) = ui.allocate_exact_size(vec2(44.0, 22.0), Sense::hover());
                let pulse = 0.6 + 0.4 * (self.time * 4.0).sin().abs();
                let fill = if on { Color32::from_rgb((200.0 * pulse) as u8 + 40, (150.0 * pulse) as u8 + 30, 30) } else { Color32::from_rgb(40, 40, 52) };
                ui.painter().rect_filled(r, 5.0, fill);
                ui.painter().text(r.center(), Align2::CENTER_CENTER, &p[..1].to_uppercase().to_string().chars().chain(p[1..].chars()).collect::<String>(), FontId::proportional(11.0), if on { Color32::BLACK } else { Color32::GRAY });
            }
        });
        ui.separator();
        if let Some(e) = &self.error {
            ui.colored_label(Color32::from_rgb(255, 90, 90), format!("Engine error:\n{e}"));
        }
        if self.state.finished || view.over == Some(true) {
            let w = view.winner.unwrap_or(0);
            let txt = if self.hotseat { format!("{} wins!", self.names[(w as usize).saturating_sub(1).min(1)]) } else if w == self.you { "VICTORY".into() } else { "DEFEAT".into() };
            ui.label(egui::RichText::new(txt).size(28.0).strong().color(GOLD));
            if ui.button("Back to menu").clicked() {
                *out = Outcome::Leave;
            }
        }
        if let Some(r) = self.state.req.clone() {
            let mine = self.can_answer();
            let who = self.names[(r.player() as usize).saturating_sub(1).min(1)].clone();
            if r.kind == "wait" {
                ui.label(egui::RichText::new(r.prompt.clone().unwrap_or_default()).italics());
            } else if !mine {
                let what = if self.seats[(r.player() as usize).saturating_sub(1).min(1)] == Seat::Bot { "Bot is thinking…" } else { "Waiting for opponent…" };
                ui.label(egui::RichText::new(format!("{what}\n({who})")).italics().color(Color32::GRAY));
                if let Some(p) = &r.prompt {
                    if r.private != Some(true) {
                        ui.label(egui::RichText::new(p).small().color(Color32::GRAY));
                    }
                }
            } else {
                if self.hotseat {
                    ui.label(egui::RichText::new(format!("{who} decides:")).color(GOLD));
                }
                ui.label(egui::RichText::new(r.prompt.clone().unwrap_or_default()).size(15.0).strong());
                if let Some(e) = &r.error {
                    ui.colored_label(Color32::from_rgb(255, 90, 90), e);
                }
                if r.source.is_some() && r.kind == "yesno" {
                    ui.label(egui::RichText::new("⚡ The glowing card's effect can be used.").color(HL_EFFECT));
                }
                ui.add_space(4.0);
                let effects: Vec<usize> = (0..r.options.len()).filter(|i| r.options[*i].is_effect() || (r.is_standby() && r.options[*i].card.is_some())).collect();
                let multi = r.max() > 1 || r.min() == 0 && r.kind == "select";
                egui::ScrollArea::vertical().max_height(ui.available_height() * 0.55).id_salt("opts").show(ui, |ui| {
                    if !effects.is_empty() {
                        let what = if r.is_standby() { "⚡ AUTO effects waiting — choose which resolves first" } else { "⚡ Effects you can use now" };
                        ui.label(egui::RichText::new(what).color(HL_EFFECT).strong());
                        for &i in &effects {
                            let o = &r.options[i];
                            let b = egui::Button::new(egui::RichText::new(format!("⚡ {}", o.label)).color(Color32::BLACK).strong()).fill(HL_EFFECT).min_size(vec2(ui.available_width(), 28.0));
                            let resp = ui.add(b);
                            if resp.hovered() {
                                self.ui_hover = o.card;
                            }
                            if resp.clicked() {
                                answer = self.choose(&r, i);
                            }
                        }
                        ui.separator();
                    }
                    for (i, o) in r.options.iter().enumerate() {
                        if effects.contains(&i) {
                            continue;
                        }
                        let picked = self.picked.contains(&i);
                        let label = if multi { format!("{} {}", if picked { "☑" } else { "☐" }, o.label) } else { o.label.clone() };
                        let is_end = matches!(o.kind.as_deref(), Some("end") | Some("skip"));
                        let fill = if picked {
                            HL_PICKED.gamma_multiply(0.6)
                        } else if is_end {
                            Color32::from_rgb(60, 60, 90)
                        } else if r.kind == "yesno" && i == 0 {
                            Color32::from_rgb(40, 110, 60)
                        } else {
                            Color32::from_rgb(45, 50, 62)
                        };
                        let b = egui::Button::new(egui::RichText::new(label).color(Color32::WHITE)).fill(fill).min_size(vec2(ui.available_width(), 26.0)).wrap();
                        let resp = ui.add(b);
                        if resp.hovered() && o.card.is_some() {
                            self.ui_hover = o.card;
                        }
                        if resp.clicked() {
                            if multi {
                                if picked {
                                    self.picked.retain(|x| *x != i);
                                } else if self.picked.len() < r.max() {
                                    self.picked.push(i);
                                }
                            } else {
                                answer = self.choose(&r, i);
                            }
                        }
                    }
                });
                if multi {
                    let n = self.picked.len();
                    let ok = n >= r.min() && n <= r.max();
                    let txt = format!("Confirm ({n} chosen, {}–{})", r.min(), r.max());
                    if ui.add_enabled(ok, egui::Button::new(egui::RichText::new(txt).strong()).min_size(vec2(ui.available_width(), 30.0))).clicked() {
                        let mut v = self.picked.clone();
                        v.iter_mut().for_each(|x| *x += 1);
                        answer = Some(Answer { ans: v, circle: None });
                    }
                }
                if let Some(i) = self.placing {
                    ui.label(egui::RichText::new(format!("Click a glowing circle for: {}", r.options.get(i).map(|o| o.label.clone()).unwrap_or_default())).color(HL_ACTION));
                    if ui.button("Cancel").clicked() {
                        self.placing = None;
                    }
                }
            }
        }
        ui.separator();
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.show_log, "Log");
            ui.add(egui::Slider::new(&mut self.anim_speed, 0.3..=3.0).text("speed"));
        });
        if self.conn.is_some() {
            ui.horizontal(|ui| {
                let r = ui.add(egui::TextEdit::singleline(&mut self.chat).hint_text("Chat…").desired_width(ui.available_width() - 50.0));
                if (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) || ui.button("Send").clicked() {
                    if !self.chat.trim().is_empty() {
                        let me = self.names[(self.you as usize).saturating_sub(1).min(1)].clone();
                        if let Some(c) = &self.conn {
                            c.send(NetMsg::Chat { from: me.clone(), text: self.chat.clone() });
                        }
                        self.push_log(format!("💬 {me}: {}", self.chat), Color32::from_rgb(150, 220, 255));
                        self.chat.clear();
                    }
                }
            });
        }
        if self.show_log {
            egui::ScrollArea::vertical().stick_to_bottom(true).auto_shrink([false, false]).id_salt("log").show(ui, |ui| {
                for (t, c) in &self.log {
                    ui.label(egui::RichText::new(t).color(*c).size(12.0));
                }
            });
        }
        answer
    }

    /// pick option i of request r (circle placement starts if needed)
    fn choose(&mut self, r: &Req, i: usize) -> Option<Answer> {
        let o = r.options.get(i)?;
        if o.circles.len() > 1 {
            self.placing = Some(i);
            self.menu = None;
            return None;
        }
        Some(Answer { ans: vec![i + 1], circle: o.circles.first().cloned() })
    }

    fn board(&mut self, ui: &mut egui::Ui, pool: &HashMap<String, CardDef>, assets: &mut Assets, dt: f32) -> Option<Answer> {
        let ctx = ui.ctx().clone();
        let full = ui.available_rect_before_wrap();
        let resp = ui.allocate_rect(full, Sense::click_and_drag());
        let painter = ui.painter_at(full);
        // background
        painter.rect_filled(full, 0.0, Color32::from_rgb(14, 16, 26));
        let s = ((full.width() - 10.0) / (VX1 - VX0)).min((full.height() - 10.0) / (VY1 - VY0));
        let origin = full.center() - vec2((VX1 - VX0) * s / 2.0, (VY1 - VY0) * s / 2.0);
        let xf = |v: Pos2| origin + (v - pos2(VX0, VY0)) * s;
        let viewer = self.viewer();
        // the two playmats
        let mat = assets.named(&ctx, "mat_player");
        for o in [viewer, 3 - viewer] {
            let a = self.at(o, (0.0, 0.0));
            let b = self.at(o, (MAT_W, MAT_H));
            let r = Rect::from_two_pos(xf(a), xf(b));
            if let Some(t) = &mat {
                let uv = if o == viewer { Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)) } else { Rect::from_min_max(pos2(1.0, 1.0), pos2(0.0, 0.0)) };
                let mut mesh = Mesh::with_texture(t.id());
                mesh.add_rect_with_uv(r, uv, Color32::from_gray(150));
                painter.add(Shape::mesh(mesh));
            } else {
                painter.rect_filled(r, 12.0 * s, Color32::from_rgb(28, 34, 58));
            }
            painter.rect_stroke(r, 12.0 * s, Stroke::new(2.0, Color32::from_rgb(70, 80, 120)), StrokeKind::Inside);
        }
        // centre line glow
        let cl = xf(pos2(VX0, Y0)).y;
        painter.line_segment([pos2(full.left(), cl), pos2(full.right(), cl)], Stroke::new(1.0, Color32::from_rgba_unmultiplied(235, 200, 110, 60)));

        // what can be clicked right now
        let can = self.can_answer();
        let req = self.state.req.clone().filter(|_| can);
        let mut card_opts: HashMap<u32, Vec<usize>> = HashMap::new();
        let mut circle_opts: Vec<(usize, String, u8)> = vec![];
        if let Some(r) = &req {
            for (i, o) in r.options.iter().enumerate() {
                if let Some(u) = o.card {
                    card_opts.entry(u).or_default().push(i);
                } else if let Some(c) = &o.circle {
                    circle_opts.push((i, c.clone(), r.player()));
                }
            }
            if let Some(i) = self.placing {
                if let Some(o) = r.options.get(i) {
                    for c in &o.circles {
                        circle_opts.push((i, c.clone(), r.player()));
                    }
                }
            }
        }

        // animate toward the layout
        let targets = self.targets();
        let k = 1.0 - (-dt * 11.0 * self.anim_speed.max(0.2)).exp();
        let deck_of = |o: u8, this: &Self| this.at(o, zone_px("deck"));
        for (uid, t) in &targets {
            let c = self.state.view.card(*uid);
            let start = match c {
                Some(c) if c.zone == "hand" => Anim { pos: deck_of(c.owner, self), ang: self.base_ang(c.owner), face: 0.0, scale: 1.0 },
                _ => Anim { pos: t.pos, ang: t.ang, face: if t.face { 1.0 } else { 0.0 }, scale: t.scale },
            };
            let a = self.anims.entry(*uid).or_insert(start);
            a.pos += (t.pos - a.pos) * k;
            let mut d = t.ang - a.ang;
            while d > PI {
                d -= 2.0 * PI;
            }
            while d < -PI {
                d += 2.0 * PI;
            }
            a.ang += d * k;
            let fd = if t.face { 1.0 } else { 0.0 };
            a.face += (fd - a.face) * (k * 0.8);
            a.scale += (t.scale - a.scale) * k;
        }
        self.anims.retain(|u, _| targets.contains_key(u));

        // draw order: low z first, moving cards on top
        let mut order: Vec<(i32, u32)> = targets
            .iter()
            .filter_map(|(u, t)| {
                let a = self.anims.get(u)?;
                let moving = (a.pos - t.pos).length() > 6.0;
                if !t.show && !moving {
                    return None;
                }
                Some((t.z + if moving { 100 } else { 0 }, *u))
            })
            .collect();
        order.sort();

        let pointer = ui.input(|i| i.pointer.hover_pos());
        let pulse = 0.55 + 0.45 * (self.time * 5.0).sin();
        let mut hovered: Option<u32> = None;
        let mut hit_rects: Vec<(u32, [Pos2; 4])> = vec![];
        let back = assets.back(&ctx);
        for (_, uid) in &order {
            let Some(c) = self.state.view.card(*uid).cloned() else { continue };
            let a = self.anims[uid];
            let mut center = xf(a.pos);
            let mut sc = a.scale;
            let in_hand = c.zone == "hand" && c.owner == viewer;
            if in_hand && (self.hovered == Some(*uid) || self.ui_hover == Some(*uid)) {
                center.y -= 28.0 * s;
                sc *= 1.25;
            }
            if self.dragging == Some(*uid) {
                if let Some(p) = pointer {
                    center = p;
                }
            }
            let w = CW * s * sc;
            let h = CH * s * sc;
            let face_amt = (a.face * 2.0 - 1.0).abs().max(0.05);
            let show_face = a.face > 0.5;
            let def = if show_face { c.def.clone().or_else(|| pool.get(&c.id).cloned()) } else { None };
            let tex = match &def {
                Some(d) => assets.card(&ctx, d),
                None => back.clone(),
            };
            let pts = quad(center, w * face_amt, h, a.ang);
            // highlight glow
            let mut hl: Option<(Color32, &str)> = None;
            if let Some(r) = &req {
                if let Some(is) = card_opts.get(uid) {
                    let effect = is.iter().any(|i| r.options[*i].is_effect()) || r.is_standby();
                    hl = Some(if is.iter().any(|i| self.picked.contains(i)) {
                        (HL_PICKED, "")
                    } else if effect {
                        (HL_EFFECT, if r.is_standby() { "AUTO" } else { "EFFECT" })
                    } else if r.kind == "action" {
                        (HL_ACTION, "")
                    } else {
                        (HL_SELECT, "")
                    });
                }
                if r.source == Some(*uid) && hl.is_none() {
                    hl = Some((HL_SOURCE, "USE?"));
                }
            }
            if let Some((col, _)) = hl {
                for (wd, al) in [(13.0, 0.22), (7.0, 0.45), (3.0, 1.0)] {
                    let g = quad(center, w * face_amt + wd * s * 2.0, h + wd * s * 2.0, a.ang);
                    painter.add(Shape::closed_line(g.to_vec(), Stroke::new(wd * s * 0.9, col.gamma_multiply(al * pulse))));
                }
            }
            if let Some(f) = self.flashes.get(uid) {
                let g = quad(center, w + 26.0 * s * (1.2 - f), h + 26.0 * s * (1.2 - f), a.ang);
                painter.add(Shape::closed_line(g.to_vec(), Stroke::new(4.0 * s, Color32::from_rgb(255, 240, 180).gamma_multiply(f.min(1.0)))));
            }
            paint_quad(&painter, tex.as_ref(), pts, Color32::WHITE);
            if tex.is_none() {
                let txt = def.as_ref().map(|d| d.name.clone()).unwrap_or_default();
                painter.text(center, Align2::CENTER_CENTER, wrap_name(&txt), FontId::proportional((10.0 * s * sc).max(7.0)), Color32::WHITE);
            }
            if let Some((col, badge)) = hl {
                if !badge.is_empty() {
                    let bp = center + vec2(0.0, -h * 0.42);
                    let r = Rect::from_center_size(bp, vec2(52.0 * s.max(0.6), 15.0 * s.max(0.6)));
                    painter.rect_filled(r, 4.0, col.gamma_multiply(0.6 + 0.4 * pulse));
                    painter.text(r.center(), Align2::CENTER_CENTER, format!("⚡{badge}"), FontId::proportional((10.0 * s).max(8.0)), Color32::BLACK);
                }
            }
            // power / shield read-outs on units
            if c.zone == "field" && !c.heart {
                if let Some(p) = c.power {
                    let base = def.as_ref().and_then(|d| d.power).unwrap_or(p);
                    let col = if p > base { Color32::from_rgb(120, 255, 140) } else if p < base { Color32::from_rgb(255, 120, 120) } else { Color32::WHITE };
                    let crit = c.critical.unwrap_or(1);
                    let txt = if c.circle.as_deref() == Some("GC") { format!("🛡{}", c.shield.unwrap_or(0)) } else if crit != 1 { format!("{p}  ★{crit}") } else { format!("{p}") };
                    let below = if c.owner == viewer { h * 0.5 + 9.0 * s } else { -h * 0.5 - 9.0 * s };
                    let tp = center + vec2(0.0, if c.rest { below * 0.72 } else { below });
                    let font = FontId::proportional((13.0 * s).max(9.0));
                    let g = painter.layout_no_wrap(txt, font, col);
                    let r = Rect::from_center_size(tp, g.size() + vec2(8.0, 2.0));
                    painter.rect_filled(r, 4.0, Color32::from_black_alpha(200));
                    painter.galley(r.center() - g.size() / 2.0, g, col);
                }
            }
            hit_rects.push((*uid, pts));
        }
        if let Some(p) = pointer {
            if full.contains(p) {
                for (uid, q) in hit_rects.iter().rev() {
                    if inside(*q, p) {
                        hovered = Some(*uid);
                        break;
                    }
                }
            }
        }

        // pile counters and zone labels
        let font = FontId::proportional((12.0 * s).max(9.0));
        for pv in self.state.view.players.clone() {
            let o = pv.idx;
            let sign = if o == viewer { 1.0 } else { -1.0 };
            let lab = |name: &str, n: usize, label: &str| {
                let p = xf(self.at(o, zone_px(name)) + vec2(0.0, (CH / 2.0 + 10.0) * sign));
                if n > 0 || name == "deck" {
                    let g = painter.layout_no_wrap(format!("{label} {n}"), font.clone(), Color32::WHITE);
                    let r = Rect::from_center_size(p, g.size() + vec2(8.0, 2.0));
                    painter.rect_filled(r, 4.0, Color32::from_black_alpha(170));
                    painter.galley(r.center() - g.size() / 2.0, g, Color32::WHITE);
                }
            };
            lab("deck", pv.deck.len(), "Deck");
            lab("drop", pv.drop.len(), "Drop");
            lab("ridedeck", pv.ridedeck.len(), "Ride");
            lab("gzone", pv.gzone.len(), "G");
            lab("bind", pv.bind.len(), "Bind");
            // vanguard: soul and damage
            let vc = xf(self.at(o, zone_px("VC")) + vec2(-CW / 2.0 - 4.0, -CH / 2.0 + 10.0) * sign);
            if !pv.soul.is_empty() {
                let g = painter.layout_no_wrap(format!("Soul {}", pv.soul.len()), font.clone(), Color32::from_rgb(220, 200, 255));
                let r = Rect::from_center_size(vc - vec2(g.size().x / 2.0, 0.0) * sign, g.size() + vec2(8.0, 2.0));
                painter.rect_filled(r, 4.0, Color32::from_black_alpha(190));
                painter.galley(r.center() - g.size() / 2.0, g, Color32::WHITE);
            }
            let dmg = xf(self.at(o, (123.0, 222.0)));
            let col = if pv.damage.len() >= 5 { Color32::from_rgb(255, 90, 90) } else { Color32::WHITE };
            let mut txt = format!("Damage {}/6", pv.damage.len());
            if let Some(e) = pv.energy {
                txt.push_str(&format!("   Energy {e}"));
            }
            if pv.gb.unwrap_or(0) > 0 {
                txt.push_str(&format!("   GB{}", pv.gb.unwrap_or(0)));
            }
            let g = painter.layout_no_wrap(txt, font.clone(), col);
            let r = Rect::from_center_size(dmg, g.size() + vec2(8.0, 2.0));
            painter.rect_filled(r, 4.0, Color32::from_black_alpha(190));
            painter.galley(r.center() - g.size() / 2.0, g, col);
            // player name plate
            let np = xf(self.at(o, (MAT_W - 60.0, MAT_H - 18.0)));
            let turn = self.state.view.turn_player == Some(o);
            let nm = format!("{}{}", if turn { "▶ " } else { "" }, self.names[(o as usize).saturating_sub(1).min(1)]);
            painter.text(np, Align2::CENTER_CENTER, nm, FontId::proportional((15.0 * s).max(10.0)), if turn { GOLD } else { Color32::LIGHT_GRAY });
        }

        // circles that can be chosen (calls, moves, placements)
        let mut ring_hit: Option<(usize, String)> = None;
        let drag_opts: Vec<(usize, Vec<String>)> = self
            .dragging
            .and_then(|u| card_opts.get(&u))
            .map(|is| is.iter().filter_map(|i| req.as_ref().map(|r| (*i, r.options[*i].circles.clone()))).filter(|(_, c)| !c.is_empty()).collect())
            .unwrap_or_default();
        let mut rings: Vec<(usize, String, u8)> = circle_opts.clone();
        if let Some(r) = &req {
            for (i, cs) in &drag_opts {
                for c in cs {
                    rings.push((*i, c.clone(), r.player()));
                }
            }
        }
        for (i, name, owner) in &rings {
            let c = xf(self.at(*owner, zone_px(name)));
            let r = Rect::from_center_size(c, vec2(CW * s + 14.0 * s, CH * s + 14.0 * s));
            let over = pointer.is_some_and(|p| r.contains(p));
            let col = if over { Color32::WHITE } else { HL_ACTION.gamma_multiply(0.5 + 0.5 * pulse) };
            painter.rect_stroke(r, 10.0 * s, Stroke::new(3.0 * s.max(0.7), col), StrokeKind::Outside);
            let short = req.as_ref().and_then(|q| q.options.get(*i)).and_then(|o| o.short.clone()).unwrap_or_else(|| name.clone());
            painter.text(r.center_bottom() + vec2(0.0, 2.0), Align2::CENTER_TOP, if self.placing.is_some() || !drag_opts.is_empty() { name.clone() } else { short }, FontId::proportional((11.0 * s).max(9.0)), col);
            if over {
                ring_hit = Some((*i, name.clone()));
            }
        }

        // battle: arrow from the attacker, totals on each side
        if let Some(b) = self.state.view.battle.clone() {
            if let Some(att) = b.attacker.and_then(|u| self.anims.get(&u)).map(|a| xf(a.pos)) {
                for g in &b.defence {
                    if let Some(tp) = self.anims.get(&g.target).map(|a| xf(a.pos)) {
                        arrow(&painter, att, tp, s, self.time);
                        let total = g.power + g.shield;
                        let hit = b.attack >= total;
                        let txt = format!("⚔ {}   vs   🛡 {}{}", b.attack, g.power, if g.shield > 0 { format!(" + {} = {}", g.shield, total) } else { String::new() });
                        let mid = pos2((att.x + tp.x) / 2.0, cl);
                        let font = FontId::proportional((17.0 * s).max(12.0));
                        let col = if hit { Color32::from_rgb(255, 120, 100) } else { Color32::from_rgb(120, 200, 255) };
                        let g2 = painter.layout_no_wrap(txt, font, col);
                        let r = Rect::from_center_size(mid + vec2(0.0, -30.0 * s), g2.size() + vec2(16.0, 8.0));
                        painter.rect_filled(r, 6.0, Color32::from_black_alpha(220));
                        painter.rect_stroke(r, 6.0, Stroke::new(1.5, col), StrokeKind::Inside);
                        painter.galley(r.center() - g2.size() / 2.0, g2, col);
                        let verdict = if hit { "WILL HIT" } else { "GUARDED" };
                        painter.text(r.center_bottom() + vec2(0.0, 3.0), Align2::CENTER_TOP, verdict, FontId::proportional((12.0 * s).max(9.0)), col);
                    }
                }
            }
        }

        // floating power changes
        for f in &mut self.floaters {
            f.t += dt;
        }
        self.floaters.retain(|f| f.t < 1.4);
        for f in &self.floaters {
            if let Some(a) = self.anims.get(&f.uid) {
                let p = xf(a.pos) + vec2(0.0, -CH * s * 0.3 - f.t * 40.0 * s);
                let al = (1.4 - f.t).min(1.0);
                painter.text(p, Align2::CENTER_CENTER, &f.text, FontId::proportional((22.0 * s).max(14.0)), f.color.gamma_multiply(al));
            }
        }
        for v in self.flashes.values_mut() {
            *v -= dt * 1.6;
        }
        self.flashes.retain(|_, v| *v > 0.0);

        // banner
        if let Some(b) = self.banners.front_mut() {
            b.t += dt * self.anim_speed.max(0.3);
            let p = (b.t / b.dur).min(1.0);
            let scale = if p < 0.15 { 0.6 + p / 0.15 * 0.4 } else { 1.0 };
            let alpha = if p > 0.8 { (1.0 - p) / 0.2 } else { 1.0 };
            let c = pos2(full.center().x, cl);
            let band = Rect::from_center_size(c, vec2(full.width(), 86.0 * scale.max(0.7)));
            painter.rect_filled(band, 0.0, Color32::from_black_alpha((170.0 * alpha) as u8));
            painter.line_segment([band.left_top(), band.right_top()], Stroke::new(2.0, b.color.gamma_multiply(alpha)));
            painter.line_segment([band.left_bottom(), band.right_bottom()], Stroke::new(2.0, b.color.gamma_multiply(alpha)));
            painter.text(c + vec2(0.0, -10.0), Align2::CENTER_CENTER, &b.text, FontId::proportional(40.0 * scale), b.color.gamma_multiply(alpha));
            if !b.sub.is_empty() {
                painter.text(c + vec2(0.0, 24.0), Align2::CENTER_CENTER, &b.sub, FontId::proportional(16.0), Color32::WHITE.gamma_multiply(alpha));
            }
            if b.t >= b.dur {
                self.banners.pop_front();
            }
        }

        // game over overlay
        if self.state.finished || self.state.view.over == Some(true) {
            let w = self.state.view.winner.unwrap_or(0);
            let (txt, col) = if self.hotseat {
                (format!("{} WINS", self.names[(w as usize).saturating_sub(1).min(1)]), GOLD)
            } else if w == self.you {
                ("VICTORY".to_string(), GOLD)
            } else {
                ("DEFEAT".to_string(), Color32::from_rgb(255, 100, 100))
            };
            let band = Rect::from_center_size(full.center(), vec2(full.width(), 120.0));
            painter.rect_filled(band, 0.0, Color32::from_black_alpha(200));
            painter.text(full.center(), Align2::CENTER_CENTER, txt, FontId::proportional(64.0), col.gamma_multiply(0.7 + 0.3 * pulse));
        }

        // input
        self.hovered = hovered.or(if self.dragging.is_none() { None } else { self.hovered });
        if let Some(h) = hovered {
            self.info = Some(h);
        }
        let mut answer = None;
        let clicked = resp.clicked();
        // drag a card from hand onto a circle
        if resp.drag_started() {
            if let Some(h) = hovered {
                if card_opts.get(&h).is_some_and(|is| is.iter().any(|i| req.as_ref().is_some_and(|r| !r.options[*i].circles.is_empty()))) {
                    self.dragging = Some(h);
                }
            }
        }
        if resp.drag_stopped() {
            if let (Some(_), Some((i, circle))) = (self.dragging, &ring_hit) {
                answer = Some(Answer { ans: vec![i + 1], circle: Some(circle.clone()) });
            }
            self.dragging = None;
        }
        if clicked && answer.is_none() {
            if let Some((i, circle)) = &ring_hit {
                answer = Some(Answer { ans: vec![i + 1], circle: Some(circle.clone()) });
            } else if let (Some(h), Some(r)) = (hovered, &req) {
                if let Some(is) = card_opts.get(&h) {
                    let multi = r.max() > 1 || (r.min() == 0 && r.kind == "select");
                    if multi {
                        let i = is[0];
                        if self.picked.contains(&i) {
                            self.picked.retain(|x| *x != i);
                        } else if self.picked.len() < r.max() {
                            self.picked.push(i);
                        }
                    } else if r.kind == "action" || is.len() > 1 {
                        self.menu = Some((h, pointer.unwrap_or_default()));
                    } else {
                        answer = self.choose(r, is[0]);
                    }
                } else {
                    self.menu = None;
                }
            } else {
                self.menu = None;
                self.placing = None;
            }
        }
        if resp.secondary_clicked() {
            self.menu = None;
            self.placing = None;
        }
        // the click-a-card menu
        if let (Some((uid, at)), Some(r)) = (self.menu, &req) {
            let mut close = false;
            let low = at.y > full.center().y;
            let pivot = if low { Align2::LEFT_BOTTOM } else { Align2::LEFT_TOP };
            egui::Area::new(egui::Id::unique("cardmenu")).order(egui::Order::Foreground).pivot(pivot).fixed_pos(at + vec2(12.0, 0.0)).constrain(true).show(&ctx, |ui| {
                egui::Frame::popup(ui.style()).fill(Color32::from_rgb(24, 26, 38)).show(ui, |ui| {
                    ui.set_min_width(220.0);
                    let name = self.name_of(Some(uid), pool);
                    ui.label(egui::RichText::new(name).strong().color(GOLD));
                    ui.separator();
                    for i in card_opts.get(&uid).cloned().unwrap_or_default() {
                        let o = &r.options[i];
                        let (txt, fill, fg) = if o.is_effect() {
                            (format!("⚡ ACTIVATE — {}", o.label.trim_start_matches("Activate ")), HL_EFFECT, Color32::BLACK)
                        } else if r.is_standby() {
                            (format!("⚡ RESOLVE — {}", o.label), HL_EFFECT, Color32::BLACK)
                        } else {
                            (o.label.clone(), Color32::from_rgb(50, 70, 60), Color32::WHITE)
                        };
                        if ui.add(egui::Button::new(egui::RichText::new(txt).color(fg).strong()).fill(fill).min_size(vec2(220.0, 28.0)).wrap()).clicked() {
                            answer = self.choose(r, i);
                            close = true;
                        }
                    }
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                });
            });
            if close {
                self.menu = None;
            }
        }
        answer
    }
}

// ----------------------------------------------------------------------
// drawing helpers
// ----------------------------------------------------------------------
fn quad(c: Pos2, w: f32, h: f32, ang: f32) -> [Pos2; 4] {
    let (s, co) = ang.sin_cos();
    let hw = w / 2.0;
    let hh = h / 2.0;
    [(-hw, -hh), (hw, -hh), (hw, hh), (-hw, hh)].map(|(x, y)| c + vec2(x * co - y * s, x * s + y * co))
}

fn inside(q: [Pos2; 4], p: Pos2) -> bool {
    let mut sign = 0.0f32;
    for i in 0..4 {
        let a = q[i];
        let b = q[(i + 1) % 4];
        let cross = (b - a).x * (p - a).y - (b - a).y * (p - a).x;
        if cross.abs() < 1e-6 {
            continue;
        }
        if sign == 0.0 {
            sign = cross.signum();
        } else if cross.signum() != sign {
            return false;
        }
    }
    true
}

fn paint_quad(p: &egui::Painter, tex: Option<&egui::TextureHandle>, q: [Pos2; 4], tint: Color32) {
    match tex {
        Some(t) => {
            let mut m = Mesh::with_texture(t.id());
            let uv = [pos2(0.0, 0.0), pos2(1.0, 0.0), pos2(1.0, 1.0), pos2(0.0, 1.0)];
            for i in 0..4 {
                m.vertices.push(egui::epaint::Vertex { pos: q[i], uv: uv[i], color: tint });
            }
            m.add_triangle(0, 1, 2);
            m.add_triangle(0, 2, 3);
            p.add(Shape::mesh(m));
            p.add(Shape::closed_line(q.to_vec(), Stroke::new(1.0, Color32::from_black_alpha(160))));
        }
        None => {
            p.add(Shape::convex_polygon(q.to_vec(), Color32::from_rgb(36, 40, 70), Stroke::new(1.5, GOLD)));
        }
    }
}

fn arrow(p: &egui::Painter, a: Pos2, b: Pos2, s: f32, t: f32) {
    let d = b - a;
    let len = d.length();
    if len < 10.0 {
        return;
    }
    let n = d / len;
    let col = Color32::from_rgb(255, 70, 50);
    let end = b - n * 40.0 * s;
    p.line_segment([a, end], Stroke::new(8.0 * s.max(0.6), col.gamma_multiply(0.35)));
    // moving dashes
    let step = 26.0 * s.max(0.5);
    let off = (t * 80.0 * s) % step;
    let mut x = off;
    while x < (end - a).length() - 4.0 {
        let p0 = a + n * x;
        let p1 = a + n * (x + step * 0.5).min((end - a).length());
        p.line_segment([p0, p1], Stroke::new(4.0 * s.max(0.6), col));
        x += step;
    }
    let perp = vec2(-n.y, n.x);
    let tip = b - n * 18.0 * s;
    p.add(Shape::convex_polygon(vec![tip, end + perp * 16.0 * s, end - perp * 16.0 * s], col, Stroke::NONE));
}

fn wrap_name(n: &str) -> String {
    let mut out = String::new();
    let mut line = 0;
    for w in n.split_whitespace() {
        if line + w.len() > 12 && line > 0 {
            out.push('\n');
            line = 0;
        } else if line > 0 {
            out.push(' ');
            line += 1;
        }
        out.push_str(w);
        line += w.len();
    }
    out
}

/// card text with keywords coloured like the official cards
pub fn rich_text(text: &str, size: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    let normal = egui::TextFormat { font_id: FontId::proportional(size), color: Color32::from_gray(225), ..Default::default() };
    let mut buf = String::new();
    let mut chars = text.chars().peekable();
    let flush = |job: &mut LayoutJob, buf: &mut String| {
        if !buf.is_empty() {
            job.append(buf, 0.0, normal.clone());
            buf.clear();
        }
    };
    while let Some(c) = chars.next() {
        if c == '[' || c == '(' || c == '【' {
            let close = match c {
                '[' => ']',
                '(' => ')',
                _ => '】',
            };
            let mut tag = String::from(c);
            let mut ok = false;
            let mut look = chars.clone();
            for _ in 0..40 {
                match look.next() {
                    Some(x) if x == close => {
                        tag.push(x);
                        ok = true;
                        break;
                    }
                    Some(x) => tag.push(x),
                    None => break,
                }
            }
            if ok {
                for _ in 1..tag.chars().count() {
                    chars.next();
                }
                flush(&mut job, &mut buf);
                let up = tag.to_uppercase();
                let col = if up.contains("AUTO") {
                    Color32::from_rgb(255, 170, 60)
                } else if up.contains("ACT") {
                    Color32::from_rgb(110, 190, 255)
                } else if up.contains("CONT") {
                    Color32::from_rgb(120, 230, 130)
                } else if up.contains("POWER") || up.contains("CRITICAL") || up.contains("SHIELD") {
                    Color32::from_rgb(255, 230, 120)
                } else if c == '(' && (up.contains("VC") || up.contains("RC") || up.contains("GC") || up.contains("DROP") || up.contains("SOUL") || up.contains("HAND")) {
                    Color32::from_rgb(200, 160, 255)
                } else if up.contains("COUNTER") || up.contains("SOUL BLAST") || up.contains("COST") || up.contains("ENERGY") {
                    Color32::from_rgb(255, 130, 130)
                } else {
                    Color32::from_rgb(235, 210, 150)
                };
                job.append(&tag, 0.0, egui::TextFormat { font_id: FontId::proportional(size), color: col, ..Default::default() });
                continue;
            }
        }
        buf.push(c);
    }
    flush(&mut job, &mut buf);
    job
}

pub fn card_text(ui: &mut egui::Ui, d: &CardDef, c: Option<&CardView>) {
    ui.label(egui::RichText::new(&d.name).size(18.0).strong().color(GOLD));
    ui.label(egui::RichText::new(format!("{}   {}", d.id, d.type_name())).small().color(Color32::GRAY));
    let mut stats = vec![];
    if let Some(g) = d.grade {
        stats.push(format!("Grade {g}"));
    }
    if let Some(p) = d.power {
        stats.push(format!("Power {p}"));
    }
    if let Some(s) = d.shield {
        stats.push(format!("Shield {s}"));
    }
    if let Some(cr) = d.critical {
        stats.push(format!("Critical {cr}"));
    }
    ui.label(egui::RichText::new(stats.join("  ·  ")).strong());
    let mut more = vec![];
    if let Some(s) = &d.skill {
        more.push(match s.as_str() {
            "twin" => "Twin Drive".to_string(),
            "triple" => "Triple Drive".to_string(),
            "boost" => "Boost".to_string(),
            "intercept" => "Intercept".to_string(),
            x => x.to_string(),
        });
    }
    if let Some(t) = &d.trigger {
        more.push(format!("{} Trigger +{}", t.to_uppercase(), d.trigger_power.unwrap_or(10000).min(99999)));
    }
    if let Some(g) = &d.gift {
        more.push(format!("Imaginary Gift: {g}"));
    }
    if d.persona == Some(true) {
        more.push("Persona Ride".into());
    }
    if d.sentinel == Some(true) {
        more.push("Sentinel".into());
    }
    if !more.is_empty() {
        ui.label(egui::RichText::new(more.join("  ·  ")).color(Color32::from_rgb(180, 220, 255)));
    }
    let tribe: Vec<String> = [&d.nation, &d.clan, &d.race].iter().filter_map(|x| (*x).clone()).collect();
    if !tribe.is_empty() {
        ui.label(egui::RichText::new(tribe.join(" / ")).small().color(Color32::GRAY));
    }
    if let Some(c) = c {
        if c.zone == "field" {
            if let Some(p) = c.power {
                let mut line = format!("Now: Power {p}  Critical {}", c.critical.unwrap_or(1));
                if let Some(s) = c.shield {
                    line.push_str(&format!("  Shield {s}"));
                }
                if let Some(dr) = c.drive {
                    line.push_str(&format!("  Drive {dr}"));
                }
                if c.rest {
                    line.push_str("  (rest)");
                }
                ui.label(egui::RichText::new(line).color(Color32::from_rgb(120, 255, 140)));
            }
        }
    }
    ui.separator();
    if let Some(t) = &d.text {
        ui.label(rich_text(t, 13.5));
    } else {
        ui.label(egui::RichText::new("No card text.").italics().color(Color32::GRAY));
    }
    if d.unscripted == Some(true) || !d.notes.is_empty() {
        ui.add_space(6.0);
        ui.label(egui::RichText::new("Automation notes:").small().color(HL_EFFECT));
        for n in &d.notes {
            ui.label(egui::RichText::new(format!("• {n}")).small().color(Color32::from_rgb(255, 200, 150)));
        }
    }
}

#[allow(dead_code)]
fn _unused(_: CornerRadius) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_and_guest_play_over_the_network() {
        let he = Engine::new().unwrap();
        let ge = Engine::new().unwrap();
        let ps = he.presets().unwrap();
        let d = |i: usize| Deck { name: ps[i].name.clone(), format: ps[i].format.clone(), main: ps[i].main.clone(), ride: ps[i].ride.clone(), g: ps[i].g.clone() };
        let (mut hp, mut gp) = (HashMap::new(), HashMap::new());
        let mut host = Match::host(47_801, d(0), "Host".into(), "standard".into());
        std::thread::sleep(std::time::Duration::from_millis(200));
        let mut guest = Match::join("127.0.0.1".into(), 47_801, d(1), "Guest".into(), vec![]);
        let (mut checked, mut guest_answers) = (0, 0);
        for _ in 0..30000 {
            host.tick(&he, &mut hp, 0.05);
            guest.tick(&ge, &mut gp, 0.05);
            if host.state.finished && guest.state.finished {
                break;
            }
            if host.can_answer() {
                let a = he.bot_answer().unwrap();
                host.send_answer(&he, a, &hp);
            }
            if guest.can_answer() {
                let r = guest.state.req.clone().unwrap();
                // a plain strategy: the last option of an action menu ends the step
                let pick = if r.kind == "action" { r.options.len() } else { 1 };
                let n = r.min().max(1).min(r.options.len());
                let ans: Vec<usize> = if n > 1 { (1..=n).collect() } else { vec![pick] };
                guest.send_answer(&ge, Answer { ans, circle: None }, &gp);
                guest_answers += 1;
            }
            // the guest never learns the host's hand or deck
            if let Some(pv) = guest.state.view.players.first() {
                for u in pv.hand.iter().chain(&pv.deck) {
                    if let Some(c) = guest.state.view.card(*u) {
                        assert!(c.id.is_empty(), "host card {} visible to guest in {}", c.id, c.zone);
                        checked += 1;
                    }
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert!(host.error.is_none(), "{:?}", host.error);
        assert!(guest_answers > 5, "guest answered {guest_answers}");
        assert!(checked > 100);
        assert!(host.state.seq > 50);
        assert_eq!(guest.state.seq, host.state.seq);
        assert!(host.state.finished, "game did not finish");
        assert_eq!(guest.state.view.winner, host.state.view.winner);
    }
}
