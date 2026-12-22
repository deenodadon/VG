use crate::cards::{
    AbilityDef, AbilityEffect, AbilityKind, CardDb, CardDef, CardType, Duration, Format, GiftType,
    SkillIcon, StatMods,
};
use crate::engine::bot;
use crate::engine::watcher;
use crate::engine::ctx::AbilityCtx;
use crate::engine::decks::DeckList;
use crate::engine::protocol::{
    AnimEvent, BattleSnap, CardSnap, DecisionAnswer, DecisionKind, DecisionOption,
    DecisionRequest, EngineMessage, EngineSnapshot, GameMode, GiftMarkerSnap, ManualCmd,
    PlayerSnap,
};
use rand::rngs::StdRng;
use rand::seq::SliceRandom;
use rand::SeedableRng;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::mpsc::{Receiver, Sender};

pub const BASE_CIRCLES: &[&str] = &["FL", "VC", "FR", "BL", "BC", "BR"];

pub fn circle_info(c: &str) -> (&'static str, i32, i32) {
    match c {
        "FL" => ("Front row LEFT", 1, 1),
        "VC" => ("Vanguard", 1, 2),
        "FR" => ("Front row RIGHT", 1, 3),
        "BL" => ("Back row LEFT", 2, 1),
        "BC" => ("Back row CENTER", 2, 2),
        "BR" => ("Back row RIGHT", 2, 3),
        "GC" => ("Guardian circle", 0, 2),
        "A1" => ("Accel 1 (L)", 1, 0),
        "A2" => ("Accel 2 (R)", 1, 4),
        "A3" => ("Accel 3 (L2)", 2, 0),
        "A4" => ("Accel 4 (R2)", 2, 4),
        _ => ("Circle", 9, 9),
    }
}

pub fn circle_name(c: &str) -> String {
    format!("{} ({})", circle_info(c).0, c)
}

pub fn back_of(circle: &str) -> Option<&'static str> {
    match circle {
        "FL" => Some("BL"),
        "VC" => Some("BC"),
        "FR" => Some("BR"),
        _ => None,
    }
}

pub fn is_front_circle(circle: &str) -> bool {
    matches!(circle, "FL" | "VC" | "FR") || circle.starts_with('A')
}

#[derive(Debug, Clone)]
pub struct ActiveMod {
    pub mods: StatMods,
    pub dur: Duration,
}

#[derive(Debug, Clone)]
pub struct GiftMarker {
    pub clan: GiftType,
    pub tier: u8,
}

#[derive(Clone)]
pub struct CardInstance {
    pub uid: u64,
    pub def: CardDef,
    pub owner: usize,
    pub zone: String,
    pub circle: Option<String>,
    pub face_up: bool,
    pub rest: bool,
    pub heart: bool,
    /// has sought its mate: a card can do so once per game
    pub legioned: bool,
    pub mods: Vec<ActiveMod>,
    pub flags: HashSet<String>,
    pub used: HashSet<usize>,
}

#[derive(Clone)]
pub struct PlayerState {
    pub idx: usize,
    pub name: String,
    pub deck_name: String,
    pub deck: Vec<u64>,
    pub hand: Vec<u64>,
    pub drop: Vec<u64>,
    pub damage: Vec<u64>,
    pub soul: Vec<u64>,
    pub ridedeck: Vec<u64>,
    pub gzone: Vec<u64>,
    pub trigger: Vec<u64>,
    pub order: Vec<u64>,
    pub removed: Vec<u64>,
    pub bind: Vec<u64>,
    pub crest: Vec<u64>,
    pub gc: Vec<u64>,
    pub hearts: Vec<u64>,
    /// second vanguard on (VC) while in Legion
    pub mate: Option<u64>,
    /// the mate waiting among the heart cards under a G unit
    pub heart_mate: Option<u64>,
    pub circles: BTreeMap<String, u64>,
    pub circle_list: Vec<String>,
    pub accel_count: usize,
    pub markers: BTreeMap<String, Vec<GiftMarker>>,
    pub gift_type: HashMap<GiftType, u8>,
    pub gift_clan: Option<GiftType>,
    pub energy: usize,
    pub energy_max: usize,
    pub order_limit: usize,
    pub orders_played: usize,
    pub went_first: bool,
    pub persona_ride: bool,
    pub rode_this_turn: bool,
    pub strode: bool,
    pub vg_grade_at_start: i32,
    pub rode_grade3: bool,
    /// "if you Counter-Charged this turn" and the like
    pub did: HashSet<&'static str>,
}

impl PlayerState {
    pub fn new(idx: usize, name: String, deck_name: String) -> Self {
        PlayerState {
            idx,
            name,
            deck_name,
            deck: Vec::new(),
            hand: Vec::new(),
            drop: Vec::new(),
            damage: Vec::new(),
            soul: Vec::new(),
            ridedeck: Vec::new(),
            gzone: Vec::new(),
            trigger: Vec::new(),
            order: Vec::new(),
            removed: Vec::new(),
            bind: Vec::new(),
            crest: Vec::new(),
            gc: Vec::new(),
            hearts: Vec::new(),
            mate: None,
            heart_mate: None,
            circles: BTreeMap::new(),
            circle_list: BASE_CIRCLES.iter().map(|s| s.to_string()).collect(),
            accel_count: 0,
            markers: BTreeMap::new(),
            gift_type: HashMap::new(),
            gift_clan: None,
            energy: 0,
            energy_max: 10,
            order_limit: 1,
            orders_played: 0,
            went_first: false,
            persona_ride: false,
            rode_this_turn: false,
            strode: false,
            vg_grade_at_start: 0,
            rode_grade3: false,
            did: HashSet::new(),
        }
    }

    pub fn zone_vec_mut(&mut self, zone: &str) -> Option<&mut Vec<u64>> {
        match zone {
            "deck" => Some(&mut self.deck),
            "hand" => Some(&mut self.hand),
            "drop" => Some(&mut self.drop),
            "damage" => Some(&mut self.damage),
            "soul" => Some(&mut self.soul),
            "ridedeck" => Some(&mut self.ridedeck),
            "gzone" => Some(&mut self.gzone),
            "trigger" => Some(&mut self.trigger),
            "order" => Some(&mut self.order),
            "removed" => Some(&mut self.removed),
            "bind" => Some(&mut self.bind),
            "crest" => Some(&mut self.crest),
            "gc" => Some(&mut self.gc),
            "hearts" => Some(&mut self.hearts),
            _ => None,
        }
    }

    pub fn zone_vec(&self, zone: &str) -> Option<&Vec<u64>> {
        match zone {
            "deck" => Some(&self.deck),
            "hand" => Some(&self.hand),
            "drop" => Some(&self.drop),
            "damage" => Some(&self.damage),
            "soul" => Some(&self.soul),
            "ridedeck" => Some(&self.ridedeck),
            "gzone" => Some(&self.gzone),
            "trigger" => Some(&self.trigger),
            "order" => Some(&self.order),
            "removed" => Some(&self.removed),
            "bind" => Some(&self.bind),
            "crest" => Some(&self.crest),
            "gc" => Some(&self.gc),
            "hearts" => Some(&self.hearts),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct BattleState {
    pub attacker: u64,
    pub targets: Vec<u64>,
    pub booster: Option<u64>,
    pub no_hit: HashSet<u64>,
    pub guard_for: HashMap<u64, u64>,
    pub guard_grade_limit: Option<i32>,
    pub no_sentinels: bool,
    pub no_intercept: bool,
    /// set once the damage step has decided it
    pub hit: Option<bool>,
    pub drives: usize,
}

#[derive(Debug, Clone, Default)]
pub struct EventData {
    pub name: String,
    pub card: Option<u64>,
    pub target: Option<u64>,
    pub boosted: Option<u64>,
    pub by: Option<String>,
    pub by_uid: Option<u64>,
    pub from: Option<String>,
    pub player: Option<usize>,
    pub selfless: bool,
    /// the card whose ability made this happen
    pub cause: Option<u64>,
}

#[derive(Clone)]
pub struct PendingAbility {
    pub card_uid: u64,
    pub ab_idx: usize,
    pub player: usize,
    pub ev: EventData,
}

/// "At the end of that battle/turn, ..." waiting for its moment.
#[derive(Clone)]
pub struct Delayed {
    pub battle: bool,
    pub me: usize,
    pub src: u64,
    pub sel: Vec<u64>,
    pub ev: EventData,
    pub steps: std::sync::Arc<Vec<crate::cards::effects::Step>>,
}

pub enum EngineStop {
    GameOver,
    Quit,
}

pub struct GameState {
    pub db: CardDb,
    pub format: Format,
    pub mode: GameMode,
    pub rng: StdRng,
    pub next_uid: u64,
    pub seq: u64,
    /// set once the window stops listening to this match
    pub ui_gone: bool,
    pub cards: HashMap<u64, CardInstance>,
    pub players: [PlayerState; 2],
    pub turn: usize,
    pub turn_player: usize,
    pub first_player: usize,
    pub phase: String,
    pub battle: Option<BattleState>,
    pub pending: Vec<PendingAbility>,
    pub delayed: Vec<Delayed>,
    /// the card whose ability is resolving now
    pub acting: Option<u64>,
    /// how often each ACT ability was used this turn (the bot stops after a few)
    pub act_uses: std::collections::HashMap<(u64, usize), usize>,
    /// battles so far this turn, counting the current one
    pub battles: usize,
    /// abilities the watcher last reported as usable, to announce new ones once
    pub ready_seen: HashSet<(u64, Option<usize>)>,
    pub log_lines: Vec<String>,
    pub over: bool,
    pub winner: Option<usize>,
    pub in_trigger_check: bool,
    pub anims: Vec<AnimEvent>,
    pub tx: Option<Sender<EngineMessage>>,
    pub rx: Option<Receiver<DecisionAnswer>>,
    /// the unit currently declaring an attack (lets the bot pick a sensible target)
    pub pending_attacker: Option<u64>,
}

impl GameState {
    pub fn new(
        db: CardDb,
        format: Format,
        mode: GameMode,
        seed: u64,
        decks: [DeckList; 2],
        tx: Option<Sender<EngineMessage>>,
        rx: Option<Receiver<DecisionAnswer>>,
    ) -> Self {
        let (p0_name, p1_name) = match mode {
            GameMode::VsBot => ("Player 1".to_string(), "AI Bot".to_string()),
            GameMode::BotVsBot => ("Bot A".to_string(), "Bot B".to_string()),
            _ => ("Player 1".to_string(), "Player 2".to_string()),
        };
        let p0 = PlayerState::new(0, p0_name, decks[0].name.clone());
        let p1 = PlayerState::new(1, p1_name, decks[1].name.clone());
        let mut g = GameState {
            db,
            format,
            mode,
            rng: StdRng::seed_from_u64(seed),
            next_uid: 1,
            seq: 1,
            ui_gone: false,
            cards: HashMap::new(),
            players: [p0, p1],
            turn: 0,
            turn_player: 0,
            first_player: 0,
            phase: "setup".into(),
            battle: None,
            pending: Vec::new(),
            delayed: Vec::new(),
            battles: 0,
            act_uses: Default::default(),
            acting: None,
            ready_seen: HashSet::new(),
            log_lines: Vec::new(),
            pending_attacker: None,
            over: false,
            winner: None,
            in_trigger_check: false,
            anims: Vec::new(),
            tx,
            rx,
        };
        for i in 0..2 {
            let main = decks[i].main.clone();
            let ride = decks[i].ride.clone();
            let gdeck = decks[i].g.clone();
            for id in main { g.new_card(&id, i, "deck"); }
            for id in ride { g.new_card(&id, i, "ridedeck"); }
            for id in gdeck { g.new_card(&id, i, "gzone"); }
        }
        g
    }

    pub fn new_card(&mut self, id: &str, owner: usize, zone: &str) -> u64 {
        let def = self.db.get(id).cloned().unwrap_or_else(|| {
            CardDef::from_record(crate::cards::CardDataRecord {
                id: id.into(),
                name: id.into(),
                card_type: CardType::Unit,
                subtype: None,
                grade: 0,
                power: 5000,
                shield: 5000,
                critical: 1,
                skill: Some(SkillIcon::Boost),
                trigger: None,
                trigger_power: 10000,
                gift: None,
                persona: false,
                sentinel: false,
                gguardian: false,
                stride_cost: 3,
                nation: String::new(),
                clan: String::new(),
                race: String::new(),
                text: String::new(),
                image: String::new(),
                text_rev: crate::cards::TEXT_REV,
            })
        });
        let uid = self.next_uid;
        self.next_uid += 1;
        let inst = CardInstance {
            uid,
            def,
            owner,
            zone: zone.into(),
            circle: None,
            face_up: !matches!(zone, "deck" | "ridedeck" | "gzone"),
            rest: false,
            heart: false,
            legioned: false,
            mods: Vec::new(),
            flags: HashSet::new(),
            used: HashSet::new(),
        };
        self.cards.insert(uid, inst);
        if let Some(v) = self.players[owner].zone_vec_mut(zone) {
            v.push(uid);
        }
        uid
    }

    pub fn log(&mut self, msg: impl Into<String>) {
        let m = msg.into();
        self.log_lines.push(m);
        if self.log_lines.len() > 250 {
            self.log_lines.remove(0);
        }
    }

    pub fn push_anim(&mut self, anim: AnimEvent) {
        self.anims.push(anim);
    }

    pub fn flush(&mut self, req: Option<DecisionRequest>) {
        if let Some(ref tx) = self.tx {
            // the snapshot carries the watcher's reading of the board
            let snapshot = self.snapshot();
            let ready: Vec<&watcher::EffectWatch> = snapshot.effects.iter().filter(|e| e.state == watcher::WatchState::Ready).collect();
            for e in &ready {
                if !self.ready_seen.contains(&(e.uid, e.ability)) && e.zone != "crest" {
                    let circle = self.cards.get(&e.uid).and_then(|c| c.circle.clone());
                    self.anims.push(AnimEvent::EffectReady { owner: e.owner, circle, card_name: e.name.clone() });
                }
            }
            self.ready_seen = ready.iter().map(|e| (e.uid, e.ability)).collect();
            let anims = std::mem::take(&mut self.anims);
            if tx.send(EngineMessage::Update { snapshot, req, anims }).is_err() {
                // the window left this match: let bot-only games stop too
                self.ui_gone = true;
            }
        } else {
            self.anims.clear();
        }
    }

    pub fn wait_brief(&mut self, ms: u64) {
        self.flush(None);
        if self.tx.is_some() && ms > 0 {
            std::thread::sleep(std::time::Duration::from_millis(ms));
        }
    }

    pub fn zone_tag(&self, uid: u64) -> String {
        let Some(c) = self.cards.get(&uid) else { return "none".into(); };
        if c.zone == "field" {
            if c.heart { return "heart".into(); }
            match c.circle.as_deref() {
                Some("VC") => "VC".into(),
                Some("GC") => "GC".into(),
                _ => "RC".into(),
            }
        } else {
            c.zone.clone()
        }
    }

    pub fn detach(&mut self, uid: u64) {
        let (owner, zone, circle, heart) = match self.cards.get(&uid) {
            Some(c) => (c.owner, c.zone.clone(), c.circle.clone(), c.heart),
            None => return,
        };
        let p = &mut self.players[owner];
        if zone == "field" {
            if heart {
                p.hearts.retain(|&u| u != uid);
                if let Some(c) = self.cards.get_mut(&uid) { c.heart = false; }
            } else if circle.as_deref() == Some("GC") {
                p.gc.retain(|&u| u != uid);
            } else if p.mate == Some(uid) {
                p.mate = None;
            } else if let Some(ref cn) = circle {
                if p.circles.get(cn).copied() == Some(uid) {
                    p.circles.remove(cn);
                }
            }
        } else if let Some(vec) = p.zone_vec_mut(&zone) {
            vec.retain(|&u| u != uid);
        }
    }

    pub fn move_card(&mut self, uid: u64, to_zone: &str, circle: Option<&str>, face_up: Option<bool>, bottom: bool, rest: bool, keep_mods: bool) {
        let Some((owner, from_zone, from_circle, was_heart, is_pseudo, is_g, card_id, image)) = self.cards.get(&uid).map(|c| {
            (c.owner, c.zone.clone(), c.circle.clone(), c.heart, c.def.pseudo.is_some(), c.def.card_type == CardType::G, c.def.id.clone(), c.def.image.clone())
        }) else { return; };

        let was_field = from_zone == "field";

        // Erase pseudo-cards outside their effective zones
        if is_pseudo && !(to_zone == "hand" || (to_zone == "field" && circle == Some("GC"))) {
            self.detach(uid);
            self.cards.remove(&uid);
            return;
        }

        // G units leaving VC free hearts
        if was_field && from_circle.as_deref() == Some("VC") && !was_heart && !self.players[owner].hearts.is_empty() && to_zone != "field" {
            self.detach(uid);
            self.place_heart_as_vg(owner);
        } else {
            self.detach(uid);
        }
        // the Legion ends when either unit leaves; the one left is the vanguard
        if !self.players[owner].circles.contains_key("VC") {
            if let Some(m) = self.players[owner].mate.take() {
                self.players[owner].circles.insert("VC".into(), m);
            }
        }

        // G units always return to G zone face up
        let (final_zone, final_face_up) = if is_g && to_zone != "field" && to_zone != "gzone" {
            ("gzone", Some(true))
        } else {
            (to_zone, face_up)
        };

        let fu = final_face_up.unwrap_or_else(|| !matches!(final_zone, "deck" | "ridedeck" | "gzone"));

        if let Some(c) = self.cards.get_mut(&uid) {
            c.zone = final_zone.into();
            if final_zone == "field" {
                c.circle = circle.map(|s| s.to_string());
                c.face_up = true;
                c.rest = rest;
            } else {
                c.circle = None;
                c.rest = false;
                c.face_up = fu;
            }
            if !(was_field && final_zone == "field" && keep_mods) {
                c.mods.clear();
                c.flags.clear();
                c.def.abilities.retain(|a| a.granted.is_none());
            }
        }

        if final_zone == "field" {
            if let Some(cn) = circle {
                if cn == "GC" {
                    self.players[owner].gc.push(uid);
                } else {
                    self.players[owner].circles.insert(cn.to_string(), uid);
                }
            }
        } else if let Some(vec) = self.players[owner].zone_vec_mut(final_zone) {
            if bottom {
                vec.insert(0, uid);
            } else {
                vec.push(uid);
            }
        }

        self.push_anim(AnimEvent::CardMoved {
            uid,
            card_id,
            image,
            owner,
            from_zone,
            from_circle,
            to_zone: final_zone.into(),
            to_circle: circle.map(|s| s.to_string()),
            face_up: fu,
        });
    }

    pub fn place_heart_as_vg(&mut self, owner: usize) {
        let mate = self.players[owner].heart_mate.take();
        for h_uid in std::mem::take(&mut self.players[owner].hearts) {
            if let Some(c) = self.cards.get_mut(&h_uid) {
                c.heart = false;
            }
            if mate == Some(h_uid) && self.players[owner].circles.contains_key("VC") {
                // the Legion comes back together
                self.players[owner].mate = Some(h_uid);
                if let Some(c) = self.cards.get_mut(&h_uid) {
                    c.zone = "field".into();
                    c.circle = Some("VC".into());
                }
            } else if !self.players[owner].circles.contains_key("VC") {
                self.players[owner].circles.insert("VC".into(), h_uid);
                if let Some(c) = self.cards.get_mut(&h_uid) {
                    c.zone = "field".into();
                    c.circle = Some("VC".into());
                }
            } else {
                self.move_card(h_uid, "soul", None, None, false, false, false);
            }
        }
    }

    pub fn shuffle(&mut self, pidx: usize) {
        self.players[pidx].deck.shuffle(&mut self.rng);
        let name = self.players[pidx].name.clone();
        self.log(format!("{} shuffles their deck.", name));
    }

    pub fn draw(&mut self, pidx: usize, n: usize) -> Vec<u64> {
        let mut drawn = Vec::new();
        for _ in 0..n {
            if let Some(&top) = self.players[pidx].deck.last() {
                self.move_card(top, "hand", None, Some(true), false, false, false);
                drawn.push(top);
            } else {
                break;
            }
        }
        if !drawn.is_empty() {
            let name = self.players[pidx].name.clone();
            self.log(format!("{} draws {} card{}.", name, drawn.len(), if drawn.len() > 1 { "s" } else { "" }));
        }
        drawn
    }

    pub fn vanguard(&self, pidx: usize) -> Option<u64> {
        self.players[pidx].circles.get("VC").copied()
    }

    pub fn units_in(&self, pidx: usize, where_tag: &str) -> Vec<u64> {
        let p = &self.players[pidx];
        let mut r = Vec::new();
        for cn in &p.circle_list {
            if let Some(&uid) = p.circles.get(cn) {
                let ok = match where_tag {
                    "VC" => cn == "VC",
                    "RC" => cn != "VC",
                    "front" => is_front_circle(cn),
                    "frontRC" => is_front_circle(cn) && cn != "VC",
                    "back" => !is_front_circle(cn),
                    _ => true,
                };
                if ok {
                    r.push(uid);
                    if cn == "VC" {
                        r.extend(p.mate);
                    }
                }
            }
        }
        r
    }

    pub fn rc_circles(&self, pidx: usize) -> Vec<String> {
        self.players[pidx]
            .circle_list
            .iter()
            .filter(|c| c.as_str() != "VC")
            .cloned()
            .collect()
    }

    pub fn grade_of(&self, uid: u64) -> i32 {
        let Some(c) = self.cards.get(&uid) else { return -1; };
        let mut g = c.def.grade;
        for m in &c.mods { g += m.mods.grade; }
        g
    }

    pub fn gb_count(&self, pidx: usize) -> usize {
        let p = &self.players[pidx];
        let mut n = p.gzone.iter().filter(|&&u| self.cards.get(&u).map(|c| c.face_up).unwrap_or(false)).count();
        if let Some(&vg) = p.circles.get("VC") {
            if self.cards.get(&vg).map(|c| c.def.card_type == CardType::G).unwrap_or(false) {
                n += 1;
            }
        }
        n
    }

    pub fn ability_zone_ok(&self, uid: u64, ab: &AbilityDef) -> bool {
        let tag = self.zone_tag(uid);
        if ab.zones.is_empty() {
            return tag == "VC" || tag == "RC";
        }
        ab.zones.iter().any(|z| z == &tag || (z == "field" && (tag == "VC" || tag == "RC")))
    }

    pub fn marker_power(&self, uid: u64) -> i64 {
        let Some(c) = self.cards.get(&uid) else { return 0; };
        if c.zone != "field" || self.turn_player != c.owner {
            return 0;
        }
        let Some(ref cn) = c.circle else { return 0; };
        let Some(list) = self.players[c.owner].markers.get(cn) else { return 0; };
        let mut pw = 0i64;
        for m in list {
            match (m.clan, m.tier) {
                (GiftType::Force, 1) => pw += 10000,
                (GiftType::Accel, 1) => pw += 10000,
                (GiftType::Accel, 2) => pw += 5000,
                _ => {}
            }
        }
        pw
    }

    pub fn base_power(&self, uid: u64) -> i64 {
        let Some(c) = self.cards.get(&uid) else { return 0; };
        let mut pw = c.def.power;
        if c.zone == "field" && c.circle.as_deref() == Some("VC") && c.def.card_type == CardType::G {
            if let Some(&h_uid) = self.players[c.owner].hearts.first() {
                if let Some(h) = self.cards.get(&h_uid) {
                    pw += h.def.power;
                }
            }
        }
        pw
    }

    pub fn power_of(&self, uid: u64, no_boost: bool) -> i64 {
        let Some(c) = self.cards.get(&uid) else { return 0; };
        let mut pw = self.base_power(uid);
        for m in &c.mods { pw += m.mods.power; }
        if c.zone == "field" {
            pw += self.marker_power(uid);
            // Compute cont mods safely via cloned readonly check
            let cont = self.readonly_cont_mods(uid);
            pw += cont.power;
            let p = &self.players[c.owner];
            if p.persona_ride && self.turn_player == c.owner {
                if let Some(ref cn) = c.circle {
                    if is_front_circle(cn) { pw += 10000; }
                }
            }
            if !no_boost {
                if let Some(ref b) = self.battle {
                    if b.attacker == uid {
                        // Legion attacks with both powers
                        if c.circle.as_deref() == Some("VC") {
                            if let Some(m) = p.mate { pw += self.power_of(m, true); }
                        }
                        if let Some(bu) = b.booster {
                            if self.cards.get(&bu).map(|x| x.zone == "field").unwrap_or(false) {
                                pw += self.power_of(bu, true);
                            }
                        }
                    }
                }
            }
        }
        pw.max(0)
    }

    pub fn readonly_cont_mods(&self, target_uid: u64) -> StatMods {
        let mut total = StatMods::default();
        for p in 0..2 {
            let mut sources = self.units_in(p, "field");
            sources.extend(self.players[p].gc.iter().copied());
            sources.extend(self.players[p].order.iter().copied());
            sources.extend(self.players[p].crest.iter().copied());
            for src in sources {
                let Some(c) = self.cards.get(&src) else { continue; };
                for ab in &c.def.abilities {
                    if ab.kind == AbilityKind::Cont && self.ability_zone_ok(src, ab) {
                        let ctx = AbilityCtx::readonly(self, src, EventData::default());
                        if let Some(ref cond) = ab.condition {
                            if !cond(&ctx) { continue; }
                        }
                        if src == target_uid {
                            if let Some(ref sm) = ab.cont_self {
                                total.add(sm);
                            }
                        }
                        if let Some(ref aura) = ab.cont_aura {
                            if let Some(sm) = aura(&ctx, target_uid) {
                                total.add(&sm);
                            }
                        }
                    }
                }
            }
        }
        total
    }

    pub fn shield_of(&self, uid: u64) -> i64 {
        let Some(c) = self.cards.get(&uid) else { return 0; };
        let mut s = c.def.shield;
        for m in &c.mods { s += m.mods.shield; }
        if c.zone == "field" {
            s += self.readonly_cont_mods(uid).shield;
        }
        s.max(0)
    }

    pub fn critical_of(&self, uid: u64) -> i32 {
        let Some(c) = self.cards.get(&uid) else { return 1; };
        let mut cr = c.def.critical;
        if c.zone == "field" {
            if let Some(ref cn) = c.circle {
                if let Some(list) = self.players[c.owner].markers.get(cn) {
                    if list.iter().any(|m| m.clan == GiftType::Force && m.tier == 2) {
                        cr = 2;
                    }
                }
            }
            cr += self.readonly_cont_mods(uid).critical;
        }
        for m in &c.mods { cr += m.mods.critical; }
        cr.max(0)
    }

    pub fn drive_of(&self, uid: u64) -> i32 {
        let Some(c) = self.cards.get(&uid) else { return 1; };
        let mut d = match c.def.skill {
            Some(SkillIcon::Twin) => 2,
            Some(SkillIcon::Triple) => 3,
            _ => 1,
        };
        for m in &c.mods { d += m.mods.drive; }
        d += self.readonly_cont_mods(uid).drive;
        d.max(0)
    }

    /// An ability this card has beyond its printed icons, from any source.
    pub fn has_flag(&self, uid: u64, flag: &str) -> bool {
        let Some(c) = self.cards.get(&uid) else { return false; };
        c.flags.contains(flag)
            || c.mods.iter().any(|m| m.mods.flags.iter().any(|f| f == flag))
            || (c.zone == "field" && self.readonly_cont_mods(uid).flags.iter().any(|f| f == flag))
    }

    pub fn has_boost(&self, uid: u64) -> bool {
        let Some(c) = self.cards.get(&uid) else { return false; };
        c.def.skill == Some(SkillIcon::Boost) || self.has_flag(uid, "boost")
    }

    pub fn has_intercept(&self, uid: u64) -> bool {
        let Some(c) = self.cards.get(&uid) else { return false; };
        (c.def.skill == Some(SkillIcon::Intercept) || self.has_flag(uid, "intercept")) && !self.has_flag(uid, "no_intercept")
    }

    pub fn guard_shield_for(&self, target_uid: u64) -> i64 {
        let Some(ref b) = self.battle else { return 0; };
        let Some(owner) = self.cards.get(&target_uid).map(|c| c.owner) else { return 0; };
        let mut s = 0;
        for &g_uid in &self.players[owner].gc {
            if b.guard_for.get(&g_uid).copied() == Some(target_uid) {
                s += self.shield_of(g_uid);
            }
        }
        s
    }

    pub fn add_mods(&mut self, uid: u64, mods: &StatMods, dur: Duration) {
        if let Some(c) = self.cards.get_mut(&uid) {
            if c.zone == "field" {
                let name = c.def.name.clone();
                let owner = c.owner;
                let circle = c.circle.clone();
                c.mods.push(ActiveMod { mods: mods.clone(), dur });
                for f in &mods.flags { self.log(format!("  {} gets \"{}\"", name, f)); }
                if mods.power != 0 {
                    let sign = if mods.power > 0 { "+" } else { "" };
                    let color = if mods.power > 0 { [110, 255, 130] } else { [255, 100, 100] };
                    self.log(format!("  {} gets power {}{}", name, sign, mods.power));
                    if let Some(cn) = circle.clone() {
                        self.push_anim(AnimEvent::PowerPopup { owner, circle: cn, text: format!("{}{}", sign, mods.power), color });
                    }
                }
                if mods.critical != 0 {
                    let sign = if mods.critical > 0 { "+" } else { "" };
                    self.log(format!("  {} gets critical {}{}", name, sign, mods.critical));
                    if let Some(cn) = circle {
                        self.push_anim(AnimEvent::PowerPopup { owner, circle: cn, text: format!("CRIT {}{}", sign, mods.critical), color: [255, 220, 60] });
                    }
                }
            }
        }
    }

    pub fn expire(&mut self, dur: Duration) {
        for c in self.cards.values_mut() {
            let mut keep = Vec::new();
            for m in c.mods.drain(..) {
                if m.dur == Duration::NextTurn && dur == Duration::Turn {
                    keep.push(ActiveMod { mods: m.mods, dur: Duration::Turn });
                } else if m.dur != dur {
                    keep.push(m);
                }
            }
            c.mods = keep;
            // abilities given for a time are always at the end of the list
            c.def.abilities.retain(|a| a.granted != Some(dur));
            if dur == Duration::Turn {
                for a in &mut c.def.abilities {
                    if a.granted == Some(Duration::NextTurn) { a.granted = Some(Duration::Turn); }
                }
            }
            if dur == Duration::Turn {
                c.used.clear();
                c.flags.remove("noDrive");
            }
        }
        if dur == Duration::Turn {
            for p in &mut self.players {
                p.persona_ride = false;
                p.rode_this_turn = false;
                p.strode = false;
                p.did.clear();
            }
        }
    }

    pub fn can_pay(&self, pidx: usize, card_uid: u64, cost: &crate::cards::Cost) -> bool {
        watcher::missing_cost(self, pidx, card_uid, cost).is_empty()
    }

    pub fn pay_cost(&mut self, pidx: usize, card_uid: u64, cost: &crate::cards::Cost) -> Result<(), EngineStop> {
        // nothing is paid unless everything can be
        if !self.can_pay(pidx, card_uid, cost) {
            return Ok(());
        }
        if !cost.or.is_empty() {
            let mut first = cost.clone();
            let mut ways = std::mem::take(&mut first.or);
            ways.insert(0, first);
            ways.retain(|w| self.can_pay(pidx, card_uid, w));
            let labels: Vec<String> = ways.iter().map(|w| w.display_text()).collect();
            let i = if ways.len() > 1 { self.choose_text(pidx, "Choose how to pay", &labels, Some(card_uid))? } else { 0 };
            return match ways.get(i) { Some(w) => self.pay_cost(pidx, card_uid, &w.clone()), None => Ok(()) };
        }
        if cost.cb > 0 {
            let list: Vec<u64> = self.players[pidx]
                .damage
                .iter()
                .copied()
                .filter(|&u| self.cards.get(&u).map(|c| c.face_up).unwrap_or(false))
                .collect();
            let picked = self.choose_cards(pidx, &format!("Counter-Blast {}: choose face-up damage", cost.cb), &list, cost.cb, cost.cb)?;
            for u in picked {
                if let Some(c) = self.cards.get_mut(&u) { c.face_up = false; }
            }
            let pname = self.players[pidx].name.clone();
            self.log(format!("{} Counter-Blasts {}.", pname, cost.cb));
        }
        if cost.sb > 0 {
            let list = self.players[pidx].soul.clone();
            let picked = self.choose_cards(pidx, &format!("Soul-Blast {}: choose cards from soul", cost.sb), &list, cost.sb, cost.sb)?;
            for u in picked {
                self.move_card(u, "drop", None, Some(true), false, false, false);
            }
            let pname = self.players[pidx].name.clone();
            self.log(format!("{} Soul-Blasts {}.", pname, cost.sb));
        }
        if cost.eb > 0 {
            self.players[pidx].energy = self.players[pidx].energy.saturating_sub(cost.eb);
            let pname = self.players[pidx].name.clone();
            let en = self.players[pidx].energy;
            self.log(format!("{} pays [Energy-Blast {}]: spends {} energy from the Energy Generator ({} left).", pname, cost.eb, cost.eb, en));
        }
        if cost.discard > 0 {
            let list: Vec<u64> = self.players[pidx].hand.iter().copied().filter(|&u| u != card_uid).collect();
            let picked = self.choose_cards(pidx, &format!("Cost: discard {} card(s)", cost.discard), &list, cost.discard, cost.discard)?;
            for u in picked {
                self.discard_card(u);
            }
        }
        if cost.retire > 0 {
            let list: Vec<u64> = self.units_in(pidx, "RC").into_iter().filter(|&u| u != card_uid).collect();
            let picked = self.choose_cards(pidx, &format!("Cost: retire {} rear-guard(s)", cost.retire), &list, cost.retire, cost.retire)?;
            for u in picked {
                self.retire_unit(u);
            }
        }
        for e in &cost.extra {
            e.pay(self, pidx, card_uid)?;
        }
        // the unit itself goes last: the other parts were counted without it
        if cost.rest { self.set_rest(card_uid, true); }
        if cost.soul_self { self.move_card(card_uid, "soul", None, Some(true), false, false, false); }
        if cost.retire_self { self.retire_unit(card_uid); }
        Ok(())
    }

    /// Stand or rest a unit; both vanguards of a Legion turn together.
    pub fn set_rest(&mut self, uid: u64, rest: bool) {
        let both = if self.in_legion(uid) { self.units_in(self.cards[&uid].owner, "VC") } else { vec![uid] };
        for u in both {
            if let Some(c) = self.cards.get_mut(&u) {
                if c.zone == "field" { c.rest = rest; }
            }
        }
    }

    /// Pick one of several texts; returns its index.
    pub fn choose_text(&mut self, pidx: usize, prompt: &str, labels: &[String], source_uid: Option<u64>) -> Result<usize, EngineStop> {
        let (idx, _) = self.ask(DecisionRequest {
            seq: 0,
            kind: DecisionKind::Select,
            player: pidx,
            phase: self.phase.clone(),
            prompt: prompt.into(),
            options: labels.iter().map(|l| DecisionOption::simple("select", l.clone())).collect(),
            min: 1,
            max: 1,
            standby: false,
            source_uid,
            is_circle_choice: false,
            error: None,
        })?;
        Ok(idx.first().copied().unwrap_or(0))
    }

    pub fn discard_card(&mut self, uid: u64) {
        self.discard_for(uid, "cost");
    }

    /// `why`: "ride", "stride", "gguard" or "cost" - some abilities ask.
    pub fn discard_for(&mut self, uid: u64, why: &str) {
        self.move_card(uid, "drop", None, Some(true), false, false, false);
        self.emit(EventData { name: "discarded".into(), card: Some(uid), by: Some(why.into()), from: Some("hand".into()), ..Default::default() });
    }

    pub fn in_legion(&self, uid: u64) -> bool {
        self.cards.get(&uid).is_some_and(|c| {
            let p = &self.players[c.owner];
            p.mate.is_some() && (p.mate == Some(uid) || p.circles.get("VC") == Some(&uid))
        })
    }

    /// Rules 14.11.2 (Seek Mate): why this vanguard cannot Legion now; empty means it can.
    pub fn can_legion(&self, pidx: usize, uid: u64) -> Vec<String> {
        let mut out = Vec::new();
        if self.vanguard(pidx) != Some(uid) { out.push("only your vanguard can Legion".into()); }
        if self.players[pidx].mate.is_some() { out.push("your vanguard is already in Legion".into()); }
        if self.cards.get(&uid).is_some_and(|c| c.legioned) { out.push("Legion can only be used once per game".into()); }
        let g = self.vanguard(1 - pidx).map(|u| self.grade_of(u)).unwrap_or(0);
        if g < 3 { out.push(format!("your opponent's vanguard must be grade 3 or greater (now grade {})", g)); }
        let n = self.players[pidx].drop.len();
        if n < 4 { out.push(format!("needs 4 cards in your drop zone to return to the deck (you have {})", n)); }
        out
    }

    /// Return four cards from the drop zone, search for the mate and Legion.
    pub fn seek_mate(&mut self, pidx: usize, uid: u64, mate: &crate::cards::effects::CardFilter) -> Result<(), EngineStop> {
        if !self.can_legion(pidx, uid).is_empty() { return Ok(()); }
        let drop = self.players[pidx].drop.clone();
        let back = self.choose_cards(pidx, "Legion: choose four cards from your drop zone to return to your deck", &drop, 4, 4)?;
        for u in back { self.move_card(u, "deck", None, Some(false), false, false, false); }
        if let Some(c) = self.cards.get_mut(&uid) { c.legioned = true; }
        let found = crate::cards::effects::list(self, pidx, crate::cards::effects::Zone::Deck, mate, uid);
        let mut found = found;
        found.dedup_by_key(|u| self.cards[u].def.id.clone());
        // copies of one card: nothing to choose
        let pick = if found.len() == 1 { found } else { self.choose_cards(pidx, &format!("Legion: search your deck for {}", mate.describe()), &found, 0, 1)? };
        match pick.first() {
            Some(&m) => { self.legion(pidx, uid, m); }
            None => self.log("  No mate was found in the deck."),
        }
        self.shuffle(pidx);
        Ok(())
    }

    /// Place `mate` on (VC) beside the vanguard. This is not a ride.
    pub fn legion(&mut self, pidx: usize, leader: u64, mate: u64) -> bool {
        if self.players[pidx].mate.is_some() || self.vanguard(pidx) != Some(leader) || leader == mate { return false; }
        let rest = self.cards.get(&leader).map(|c| c.rest).unwrap_or(false);
        self.move_card(mate, "field", Some("VC"), Some(true), false, rest, false);
        self.players[pidx].circles.insert("VC".into(), leader);
        self.players[pidx].mate = Some(mate);
        if let Some(c) = self.cards.get_mut(&leader) { c.legioned = true; }
        let n = |u: u64| self.cards.get(&u).map(|c| c.def.name.clone()).unwrap_or_default();
        let (a, b) = (n(leader), n(mate));
        let total = self.power_of(leader, true) + self.power_of(mate, true);
        let pname = self.players[pidx].name.clone();
        self.log(format!("{} LEGIONS! {} and {} (combined power {}).", pname, a, b, total));
        self.push_anim(AnimEvent::Banner { title: "LEGION!".into(), subtitle: format!("{} & {} - {} power", a, b, total), color: [120, 220, 255], duration: 2.0 });
        self.emit(EventData { name: "legion".into(), card: Some(leader), by_uid: Some(mate), ..Default::default() });
        true
    }

    /// Call a card to a rear-guard circle by an effect.
    pub fn superior_call(&mut self, pidx: usize, uid: u64, rest: bool, open: bool) -> Result<(), EngineStop> {
        self.superior_call_to(pidx, uid, rest, open, false)
    }

    pub fn superior_call_to(&mut self, pidx: usize, uid: u64, rest: bool, open: bool, back: bool) -> Result<(), EngineStop> {
        let mut circles = self.rc_circles(pidx);
        if back { circles.retain(|c| !is_front_circle(c)); }
        if open { circles.retain(|c| !self.players[pidx].circles.contains_key(c)); }
        if circles.is_empty() {
            self.log("  There is no open rear-guard circle.");
            return Ok(());
        }
        let items = self.circle_items(pidx, &circles);
        let cname = self.cards.get(&uid).map(|c| c.def.name.clone()).unwrap_or_default();
        let (idx, _) = self.ask(DecisionRequest {
            seq: 0,
            kind: DecisionKind::Select,
            player: pidx,
            phase: self.phase.clone(),
            prompt: format!("Call {} to which circle?", cname),
            options: items.clone(),
            min: 1,
            max: 1,
            standby: false,
            source_uid: Some(uid),
            is_circle_choice: true,
            error: None,
        })?;
        if let Some(cn) = idx.first().and_then(|&i| items.get(i)).and_then(|o| o.circle.clone()) {
            self.call_unit(pidx, uid, &cn, true);
            if rest { self.set_rest(uid, true); }
        }
        Ok(())
    }

    /// Carry out "at the end of that battle/turn" effects.
    pub fn run_delayed(&mut self, battle: bool) {
        let (now, later) = std::mem::take(&mut self.delayed).into_iter().partition(|d| d.battle == battle);
        self.delayed = later;
        for d in now {
            let mut env = crate::cards::effects::Env { sel: d.sel, did: true, ..Default::default() };
            crate::cards::effects::run(self, d.me, d.src, &d.ev, &mut env, &d.steps);
        }
    }

    pub fn retire_unit(&mut self, uid: u64) {
        let Some((zone, name)) = self.cards.get(&uid).map(|c| (c.zone.clone(), c.def.name.clone())) else { return; };
        if zone != "field" { return; }
        let from = self.zone_tag(uid);
        self.move_card(uid, "drop", None, Some(true), false, false, false);
        self.log(format!("  {} is retired.", name));
        self.emit(EventData { name: "retired".into(), card: Some(uid), from: Some(from), ..Default::default() });
    }

    pub fn emit(&mut self, mut ev: EventData) {
        ev.cause = ev.cause.or(self.acting);
        for p in 0..2 {
            let mut scan = self.units_in(p, "field");
            scan.extend(self.players[p].gc.iter().copied());
            for z in ["hand", "soul", "drop", "damage", "gzone", "order", "crest", "trigger", "bind"] {
                if let Some(vec) = self.players[p].zone_vec(z) {
                    scan.extend(vec.iter().copied());
                }
            }
            for uid in scan {
                let (abilities, used_set) = match self.cards.get(&uid) {
                    Some(c) => (c.def.abilities.clone(), c.used.clone()),
                    None => continue,
                };
                for (ai, ab) in abilities.iter().enumerate() {
                    if ab.kind != AbilityKind::Auto { continue; }
                    if !ab.on.as_deref().is_some_and(|o| o.split('|').any(|n| n == ev.name)) { continue; }
                    if ab.once && used_set.contains(&ai) { continue; }
                    let zone_ok = self.ability_zone_ok(uid, ab) || (ev.name == "rode_upon" && ev.card == Some(uid));
                    if !zone_ok { continue; }
                    let self_ok = ab.any || ev.selfless || ev.card.is_none() || ev.card == Some(uid);
                    if !self_ok { continue; }
                    let ctx = AbilityCtx::readonly(self, uid, ev.clone());
                    if let Some(ref f) = ab.filter {
                        if !f(&ctx) { continue; }
                    }
                    // "if" conditions and costs are checked when it resolves
                    self.pending.push(PendingAbility {
                        card_uid: uid,
                        ab_idx: ai,
                        player: p,
                        ev: ev.clone(),
                    });
                }
            }
        }
    }

    pub fn check_timing(&mut self) -> Result<(), EngineStop> {
        for _ in 0..400 {
            if self.rule_actions()? {
                continue;
            }
            let mut resolved = false;
            for pidx in [self.turn_player, 1 - self.turn_player] {
                let idxs: Vec<usize> = self
                    .pending
                    .iter()
                    .enumerate()
                    .filter(|(_, x)| x.player == pidx && watcher::check(self, x.player, x.card_uid, x.ab_idx, &x.ev).is_empty())
                    .map(|(i, _)| i)
                    .collect();
                if !idxs.is_empty() {
                    let pick_pos = if idxs.len() == 1 {
                        idxs[0]
                    } else {
                        let opts: Vec<DecisionOption> = idxs
                            .iter()
                            .map(|&pi| {
                                let e = &self.pending[pi];
                                let (name, text) = self
                                    .cards
                                    .get(&e.card_uid)
                                    .map(|c| {
                                        let ab_t = c.def.abilities.get(e.ab_idx).map(|a| a.text.clone()).unwrap_or_default();
                                        (c.def.name.clone(), ab_t)
                                    })
                                    .unwrap_or_default();
                                let mut o = DecisionOption::simple("select", format!("{}: {}", name, text));
                                o.card_uid = Some(e.card_uid);
                                o
                            })
                            .collect();
                        let ans = self.ask(DecisionRequest {
                            seq: 0,
                            kind: DecisionKind::Select,
                            player: pidx,
                            phase: self.phase.clone(),
                            prompt: "Choose an automatic ability to resolve".into(),
                            options: opts,
                            min: 1,
                            max: 1,
                            standby: true,
                            source_uid: None,
                            is_circle_choice: false,
                            error: None,
                        })?;
                        idxs[ans.0.first().copied().unwrap_or(0)]
                    };
                    let entry = self.pending.remove(pick_pos);
                    self.resolve_pending(entry)?;
                    resolved = true;
                    break;
                }
            }
            if !resolved {
                // whatever is left cannot meet its condition or cost: its chance passes
                for x in std::mem::take(&mut self.pending) {
                    let why = watcher::check(self, x.player, x.card_uid, x.ab_idx, &x.ev);
                    let name = self.cards.get(&x.card_uid).map(|c| c.def.name.clone()).unwrap_or_default();
                    if !why.is_empty() { self.log(format!("  ({}'s ability does not activate: {})", name, why.join("; "))); }
                }
                return Ok(());
            }
        }
        Ok(())
    }

    fn resolve_pending(&mut self, entry: PendingAbility) -> Result<(), EngineStop> {
        let Some((name, owner, circle, ab, already_used)) = self.cards.get(&entry.card_uid).and_then(|c| {
            c.def.abilities.get(entry.ab_idx).cloned().map(|a| (c.def.name.clone(), c.owner, c.circle.clone(), a, c.used.contains(&entry.ab_idx)))
        }) else { return Ok(()); };

        if already_used && ab.once || !watcher::check(self, entry.player, entry.card_uid, entry.ab_idx, &entry.ev).is_empty() {
            return Ok(());
        }
        if let Some(ref cost) = ab.cost {
            let prompt = format!("Use {}'s ability?\nCost: {}\n{}", name, cost.display_text(), ab.text);
            if !self.ask_yesno(entry.player, &prompt, Some(entry.card_uid))? {
                return Ok(());
            }
            if ab.once {
                if let Some(c) = self.cards.get_mut(&entry.card_uid) { c.used.insert(entry.ab_idx); }
            }
            self.pay_cost(entry.player, entry.card_uid, cost)?;
        } else if ab.optional {
            let prompt = format!("Use {}'s ability?\n{}", name, ab.text);
            if !self.ask_yesno(entry.player, &prompt, Some(entry.card_uid))? {
                return Ok(());
            }
            if ab.once {
                if let Some(c) = self.cards.get_mut(&entry.card_uid) { c.used.insert(entry.ab_idx); }
            }
        } else if ab.once {
            if let Some(c) = self.cards.get_mut(&entry.card_uid) { c.used.insert(entry.ab_idx); }
        }

        self.log(format!("[AUTO] {}: {}", name, ab.text));
        self.push_anim(AnimEvent::EffectActivated { owner, circle, card_name: name });
        if let Some(AbilityEffect::Scripted(func)) = ab.effect {
            let mut ctx = AbilityCtx::new(self, entry.card_uid, entry.ev);
            func(&mut ctx);
        }
        Ok(())
    }

    pub fn rule_actions(&mut self) -> Result<bool, EngineStop> {
        let mut lose: [Option<String>; 2] = [None, None];
        for i in 0..2 {
            let p = &self.players[i];
            if p.damage.len() >= 6 {
                lose[i] = Some(format!("{} has 6 damage!", p.name));
            }
            if p.deck.is_empty() {
                lose[i] = Some(format!("{} has no cards left in deck!", p.name));
            }
            if !p.circles.contains_key("VC") && p.soul.is_empty() && p.hearts.is_empty() {
                lose[i] = Some(format!("{} has no vanguard!", p.name));
            }
        }
        match (&lose[0], &lose[1]) {
            (Some(_), Some(_)) => {
                self.finish_game(None, "Both players lose — Draw Game!".into());
                return Err(EngineStop::GameOver);
            }
            (Some(msg), None) => {
                let win = self.players[1].name.clone();
                self.finish_game(Some(1), format!("{} {} wins!", msg, win));
                return Err(EngineStop::GameOver);
            }
            (None, Some(msg)) => {
                let win = self.players[0].name.clone();
                self.finish_game(Some(0), format!("{} {} wins!", msg, win));
                return Err(EngineStop::GameOver);
            }
            (None, None) => {}
        }

        let mut acted = false;
        for i in 0..2 {
            if !self.in_trigger_check && !self.players[i].trigger.is_empty() {
                let ts = self.players[i].trigger.clone();
                for u in ts { self.move_card(u, "drop", None, Some(true), false, false, false); }
                acted = true;
            }
            if self.battle.is_none() && !self.players[i].gc.is_empty() {
                let gs = self.players[i].gc.clone();
                for u in gs { self.move_card(u, "drop", None, Some(true), false, false, false); }
                acted = true;
            }
            if !self.players[i].circles.contains_key("VC") && self.players[i].hearts.is_empty() && !self.players[i].soul.is_empty() {
                let units: Vec<u64> = self.players[i]
                    .soul
                    .iter()
                    .copied()
                    .filter(|&u| self.cards.get(&u).map(|c| c.def.is_unit()).unwrap_or(false))
                    .collect();
                let pick = if let Some(&first) = units.first() {
                    self.choose_one(i, "No vanguard: choose a card from soul to ride", &units)?.unwrap_or(first)
                } else {
                    self.players[i].soul[self.players[i].soul.len() - 1]
                };
                self.move_card(pick, "field", Some("VC"), Some(true), false, false, false);
                acted = true;
            }
            if self.players[i].energy > self.players[i].energy_max {
                self.players[i].energy = self.players[i].energy_max;
            }
        }
        Ok(acted)
    }

    pub fn finish_game(&mut self, winner: Option<usize>, reason: String) {
        self.over = true;
        self.winner = winner;
        self.log(reason.clone());
        self.push_anim(AnimEvent::Banner {
            title: match winner {
                Some(0) => "VICTORY!".into(),
                Some(_) => format!("{} WINS!", self.players[1].name.to_uppercase()),
                None => "DRAW GAME".into(),
            },
            subtitle: reason,
            color: match winner {
                Some(0) => [255, 215, 70],
                Some(_) => [255, 95, 95],
                None => [180, 190, 220],
            },
            duration: 5.0,
        });
        self.flush(None);
    }

    pub fn describe(&self, uid: u64) -> String {
        let Some(c) = self.cards.get(&uid) else { return "?".into(); };
        let mut s = c.def.name.clone();
        if c.zone == "field" || c.zone == "hand" {
            if c.def.is_unit() {
                let pw = if c.zone == "field" { self.power_of(uid, true) } else { c.def.power };
                s.push_str(&format!(" (G{}, {})", c.def.grade, pw));
            } else {
                s.push_str(&format!(" (G{})", c.def.grade));
            }
        }
        if c.zone == "field" {
            if let Some(ref cn) = c.circle {
                s.push_str(&format!(" [{}]", cn));
            }
        }
        s
    }

    pub fn circle_items(&self, pidx: usize, circles: &[String]) -> Vec<DecisionOption> {
        let mut sorted = circles.to_vec();
        sorted.sort_by_key(|c| {
            let (_, r, col) = circle_info(c);
            r * 100 + col
        });
        sorted
            .into_iter()
            .map(|cn| {
                let (short, row, col) = circle_info(&cn);
                let detail = match self.players[pidx].circles.get(&cn).copied().and_then(|u| self.cards.get(&u)) {
                    Some(u) => format!("replace {}", u.def.name),
                    None => "empty".into(),
                };
                DecisionOption {
                    kind: "circle".into(),
                    label: format!("{} - {}", circle_name(&cn), detail),
                    card_uid: None,
                    circles: Vec::new(),
                    circle: Some(cn),
                    cols: None,
                    short: short.into(),
                    detail,
                    row,
                    col,
                    value: 0,
                    ai_idx: None,
                }
            })
            .collect()
    }

    pub fn ask(&mut self, mut req: DecisionRequest) -> Result<(Vec<usize>, Option<String>), EngineStop> {
        // a match that has ended or been left asks nothing more, also from
        // inside an effect that is still running
        if self.over || self.ui_gone {
            return Err(EngineStop::Quit);
        }
        if req.options.is_empty() {
            return Ok((Vec::new(), None));
        }
        if req.max > req.options.len() { req.max = req.options.len(); }
        if req.min > req.max { req.min = req.max; }
        self.seq += 1;
        req.seq = self.seq;

        let is_bot = (self.mode == GameMode::VsBot && req.player == 1) || self.mode == GameMode::BotVsBot;
        if is_bot {
            self.flush(None);
            if self.tx.is_some() {
                if self.ui_gone {
                    return Err(EngineStop::Quit);
                }
                std::thread::sleep(std::time::Duration::from_millis(crate::engine::bot_delay_ms()));
                // a Quit/Concede sent while watching bots
                if let Some(rx) = self.rx.as_ref() {
                    match rx.try_recv() {
                        Ok(DecisionAnswer::Quit) | Err(std::sync::mpsc::TryRecvError::Disconnected) => return Err(EngineStop::Quit),
                        Ok(DecisionAnswer::Concede(pidx)) => {
                            let other = 1 - pidx;
                            let name = self.players[pidx].name.clone();
                            let wname = self.players[other].name.clone();
                            self.finish_game(Some(other), format!("{} concedes. {} wins!", name, wname));
                            return Err(EngineStop::GameOver);
                        }
                        _ => {}
                    }
                }
            }
            let ans = bot::decide(self, &req);
            if let DecisionAnswer::Indices { indices, circle, .. } = ans {
                return Ok((indices, circle));
            }
        }

        if self.rx.is_none() {
            // Headless test mode fallback
            let ans = bot::decide(self, &req);
            if let DecisionAnswer::Indices { indices, circle, .. } = ans {
                return Ok((indices, circle));
            }
        }

        loop {
            self.flush(Some(req.clone()));
            let ans = {
                let rx = self.rx.as_ref().unwrap();
                match rx.recv() {
                    Ok(a) => a,
                    Err(_) => DecisionAnswer::Quit,
                }
            };
            match ans {
                DecisionAnswer::Quit => {
                    self.ui_gone = true;
                    return Err(EngineStop::Quit);
                }
                DecisionAnswer::Concede(pidx) => {
                    let other = 1 - pidx;
                    let name = self.players[pidx].name.clone();
                    let wname = self.players[other].name.clone();
                    self.finish_game(Some(other), format!("{} concedes. {} wins!", name, wname));
                    return Err(EngineStop::GameOver);
                }
                DecisionAnswer::Manual(cmd) => {
                    self.apply_manual(req.player, cmd);
                    if req.kind == DecisionKind::Action {
                        return Ok((vec![usize::MAX], None)); // signal refresh
                    }
                }
                DecisionAnswer::Indices { seq, indices, circle } => {
                    if seq != req.seq {
                        continue;
                    }
                    let unique: HashSet<usize> = indices.iter().copied().collect();
                    let valid = indices.len() >= req.min
                        && indices.len() <= req.max
                        && unique.len() == indices.len()
                        && indices.iter().all(|&i| i < req.options.len());
                    if valid {
                        return Ok((indices, circle));
                    }
                    req.error = Some("Invalid choice — try again.".into());
                }
            }
        }
    }

    pub fn choose_cards(&mut self, pidx: usize, prompt: &str, items: &[u64], min: usize, max: usize) -> Result<Vec<u64>, EngineStop> {
        if items.is_empty() || max == 0 {
            return Ok(Vec::new());
        }
        let max_c = max.min(items.len());
        let min_c = min.min(max_c);
        if min_c == items.len() && max_c == items.len() && !prompt.contains("Mulligan") {
            return Ok(items.to_vec());
        }
        let opts: Vec<DecisionOption> = items
            .iter()
            .map(|&uid| {
                let mut o = DecisionOption::simple("select", self.describe(uid));
                o.card_uid = Some(uid);
                o
            })
            .collect();
        let (indices, _) = self.ask(DecisionRequest {
            seq: 0,
            kind: DecisionKind::Select,
            player: pidx,
            phase: self.phase.clone(),
            prompt: prompt.into(),
            options: opts,
            min: min_c,
            max: max_c,
            standby: false,
            source_uid: None,
            is_circle_choice: false,
            error: None,
        })?;
        Ok(indices.into_iter().filter_map(|i| items.get(i).copied()).collect())
    }

    pub fn choose_one(&mut self, pidx: usize, prompt: &str, items: &[u64]) -> Result<Option<u64>, EngineStop> {
        Ok(self.choose_cards(pidx, prompt, items, 1, 1)?.into_iter().next())
    }

    pub fn ask_yesno(&mut self, pidx: usize, prompt: &str, source_uid: Option<u64>) -> Result<bool, EngineStop> {
        let (indices, _) = self.ask(DecisionRequest {
            seq: 0,
            kind: DecisionKind::YesNo,
            player: pidx,
            phase: self.phase.clone(),
            prompt: prompt.into(),
            options: vec![
                DecisionOption::simple("yes", "Yes"),
                DecisionOption::simple("no", "No"),
            ],
            min: 1,
            max: 1,
            standby: source_uid.is_some(),
            source_uid,
            is_circle_choice: false,
            error: None,
        })?;
        Ok(indices.first().copied() == Some(0))
    }

    pub fn apply_manual(&mut self, pidx: usize, cmd: ManualCmd) {
        let pname = self.players[pidx].name.clone();
        match cmd {
            ManualCmd::Draw => {
                self.draw(pidx, 1);
                self.log(format!("[Manual] {} draws 1.", pname));
            }
            ManualCmd::SoulCharge => {
                if let Some(&t) = self.players[pidx].deck.last() {
                    self.move_card(t, "soul", None, Some(true), false, false, false);
                    self.log(format!("[Manual] {} Soul-Charges 1.", pname));
                }
            }
            ManualCmd::CounterBlast => {
                let target = self.players[pidx].damage.iter().copied().find(|&u| self.cards.get(&u).map(|c| c.face_up).unwrap_or(false));
                if let Some(u) = target {
                    if let Some(c) = self.cards.get_mut(&u) { c.face_up = false; }
                    self.log(format!("[Manual] {} Counter-Blasts 1.", pname));
                }
            }
            ManualCmd::CounterCharge => {
                let target = self.players[pidx].damage.iter().copied().find(|&u| self.cards.get(&u).map(|c| !c.face_up).unwrap_or(false));
                if let Some(u) = target {
                    if let Some(c) = self.cards.get_mut(&u) { c.face_up = true; }
                    self.log(format!("[Manual] {} Counter-Charges 1.", pname));
                }
            }
            ManualCmd::EnergyAdd => {
                let en = {
                    let p = &mut self.players[pidx];
                    p.energy = (p.energy + 1).min(p.energy_max);
                    p.energy
                };
                self.log(format!("[Manual] {} energy +1 ({}).", pname, en));
            }
            ManualCmd::EnergySub => {
                let en = {
                    let p = &mut self.players[pidx];
                    p.energy = p.energy.saturating_sub(1);
                    p.energy
                };
                self.log(format!("[Manual] {} energy -1 ({}).", pname, en));
            }
            ManualCmd::Shuffle => {
                self.shuffle(pidx);
                self.log(format!("[Manual] {} shuffles deck.", pname));
            }
            ManualCmd::PowerMod(uid, delta) => {
                self.add_mods(uid, &StatMods { power: delta, ..Default::default() }, Duration::Turn);
                self.log(format!("[Manual] {} adjusts power by {}.", pname, delta));
            }
            ManualCmd::CritAdd(uid, delta) => {
                self.add_mods(uid, &StatMods { critical: delta, ..Default::default() }, Duration::Turn);
                self.log(format!("[Manual] {} adjusts critical by +{}.", pname, delta));
            }
            ManualCmd::ToggleRest(uid) => {
                let info = self.cards.get(&uid).map(|c| (!c.rest, c.def.name.clone()));
                if let Some((rest, cname)) = info {
                    self.set_rest(uid, rest);
                    self.log(format!("[Manual] {} {}s {}.", pname, if rest { "rest" } else { "stand" }, cname));
                }
            }
            ManualCmd::Retire(uid) => {
                self.retire_unit(uid);
                self.log(format!("[Manual] {} retired a unit.", pname));
            }
            ManualCmd::Call(uid) => {
                let circles = self.rc_circles(pidx);
                let target = circles.iter().find(|c| !self.players[pidx].circles.contains_key(*c)).or_else(|| circles.first()).cloned();
                if let Some(cn) = target {
                    if let Some(occ) = self.players[pidx].circles.get(&cn).copied() {
                        self.retire_unit(occ);
                    }
                    self.move_card(uid, "field", Some(&cn), Some(true), false, false, false);
                    self.log(format!("[Manual] {} calls to {}.", pname, cn));
                }
            }
            ManualCmd::SearchDeck | ManualCmd::LookTop(_) => {
                let whole = matches!(cmd, ManualCmd::SearchDeck);
                let n = if let ManualCmd::LookTop(n) = cmd { n } else { usize::MAX };
                let cards: Vec<u64> = self.players[pidx].deck.iter().rev().take(n).copied().collect();
                self.log(format!("[Manual] {} looks at {}.", pname, if whole { "the deck".to_string() } else { format!("the top {} cards", cards.len()) }));
                let Ok(pick) = self.choose_cards(pidx, "By hand: take up to one card", &cards, 0, 1) else { return; };
                if let Some(&u) = pick.first() {
                    let places = ["Into your hand", "Call it", "Into the soul", "Into the drop zone", "Bottom of the deck"].map(String::from);
                    let Ok(i) = self.choose_text(pidx, "Where does it go?", &places, None) else { return; };
                    match i {
                        0 => self.move_card(u, "hand", None, Some(true), false, false, false),
                        1 => { let _ = self.superior_call(pidx, u, false, false); }
                        2 => self.move_card(u, "soul", None, Some(true), false, false, false),
                        3 => self.move_card(u, "drop", None, Some(true), false, false, false),
                        _ => self.move_card(u, "deck", None, Some(false), true, false, false),
                    }
                }
                if whole { self.shuffle(pidx); }
            }
            ManualCmd::MoveToZone(uid, z) => {
                self.move_card(uid, &z, None, Some(true), z == "deck", false, false);
                self.log(format!("[Manual] {} moved card to {}.", pname, z));
            }
        }
    }

    fn card_snap(&self, uid: u64) -> Option<CardSnap> {
        let c = self.cards.get(&uid)?;
        let (is_atk, is_boost, is_tgt) = match self.battle {
            Some(ref b) => (b.attacker == uid, b.booster == Some(uid), b.targets.contains(&uid)),
            None => (false, false, false),
        };
        Some(CardSnap {
            uid: c.uid,
            id: c.def.id.clone(),
            name: c.def.name.clone(),
            card_type: c.def.card_type,
            owner: c.owner,
            zone: c.zone.clone(),
            circle: c.circle.clone(),
            face_up: c.face_up,
            rest: c.rest,
            heart: c.heart,
            grade: self.grade_of(uid),
            base_power: self.base_power(uid),
            power: self.power_of(uid, !is_atk),
            shield: self.shield_of(uid),
            critical: self.critical_of(uid),
            drive: self.drive_of(uid),
            trigger: c.def.trigger,
            image: c.def.image.clone(),
            text: c.def.text.clone(),
            is_boosting: is_boost,
            is_attacking: is_atk,
            is_target: is_tgt,
        })
    }

    fn player_snap(&self, idx: usize) -> PlayerSnap {
        let p = &self.players[idx];
        let map_vec = |v: &[u64]| -> Vec<CardSnap> { v.iter().filter_map(|&u| self.card_snap(u)).collect() };
        let gzone_down: Vec<CardSnap> = p.gzone.iter().copied().filter(|&u| self.cards.get(&u).map(|c| !c.face_up).unwrap_or(false)).filter_map(|u| self.card_snap(u)).collect();
        let gzone_up: Vec<CardSnap> = p.gzone.iter().copied().filter(|&u| self.cards.get(&u).map(|c| c.face_up).unwrap_or(false)).filter_map(|u| self.card_snap(u)).collect();
        let mut circles = BTreeMap::new();
        for (k, &u) in &p.circles {
            if let Some(s) = self.card_snap(u) { circles.insert(k.clone(), s); }
        }
        let mut markers = BTreeMap::new();
        for (k, list) in &p.markers {
            markers.insert(k.clone(), list.iter().map(|m| GiftMarkerSnap { clan: m.clan, tier: m.tier }).collect());
        }
        PlayerSnap {
            idx,
            name: p.name.clone(),
            deck_name: p.deck_name.clone(),
            deck_count: p.deck.len(),
            hand: map_vec(&p.hand),
            drop: map_vec(&p.drop),
            damage: map_vec(&p.damage),
            soul: map_vec(&p.soul),
            ridedeck: map_vec(&p.ridedeck),
            gzone_down,
            gzone_up,
            trigger: map_vec(&p.trigger),
            order: map_vec(&p.order),
            crest: map_vec(&p.crest),
            removed: map_vec(&p.removed),
            gc: map_vec(&p.gc),
            hearts: map_vec(&p.hearts),
            mate: p.mate.and_then(|u| self.card_snap(u)),
            circles,
            circle_list: p.circle_list.clone(),
            markers,
            energy: p.energy,
            energy_max: p.energy_max,
            gb_count: self.gb_count(idx),
            persona_ride: p.persona_ride,
        }
    }

    pub fn snapshot(&self) -> EngineSnapshot {
        let battle = self.battle.as_ref().and_then(|b| {
            let &t_uid = b.targets.first()?;
            let atk_c = self.cards.get(&b.attacker)?;
            let tgt_c = self.cards.get(&t_uid)?;
            let (b_name, b_pw) = match b.booster.and_then(|u| self.cards.get(&u)) {
                Some(bc) => (Some(bc.def.name.clone()), self.power_of(bc.uid, true)),
                None => (None, 0),
            };
            let mut g_break = Vec::new();
            for &g_uid in &self.players[tgt_c.owner].gc {
                if b.guard_for.get(&g_uid).copied() == Some(t_uid) {
                    if let Some(gc) = self.cards.get(&g_uid) {
                        g_break.push((gc.def.name.clone(), self.shield_of(g_uid)));
                    }
                }
            }
            Some(BattleSnap {
                attacker_uid: b.attacker,
                attacker_name: atk_c.def.name.clone(),
                attacker_circle: atk_c.circle.clone(),
                attacker_power: self.power_of(b.attacker, false),
                attacker_unit_power: self.power_of(b.attacker, true) + if self.in_legion(b.attacker) { self.players[atk_c.owner].mate.map(|m| self.power_of(m, true)).unwrap_or(0) } else { 0 },
                attacker_crit: self.critical_of(b.attacker),
                attacker_drive: self.drive_of(b.attacker),
                booster_uid: b.booster,
                booster_name: b_name,
                booster_power: b_pw,
                target_uid: t_uid,
                target_name: tgt_c.def.name.clone(),
                target_circle: tgt_c.circle.clone(),
                target_power: self.power_of(t_uid, false),
                guard_shield: self.guard_shield_for(t_uid),
                no_hit: b.no_hit.contains(&t_uid),
                guardian_breakdown: g_break,
            })
        });
        let p0_pend = self.pending.iter().filter(|x| x.player == 0).count();
        let p1_pend = self.pending.iter().filter(|x| x.player == 1).count();
        EngineSnapshot {
            format: self.format,
            mode: self.mode,
            turn: self.turn,
            turn_player: self.turn_player,
            phase: self.phase.clone(),
            over: self.over,
            winner: self.winner,
            players: [self.player_snap(0), self.player_snap(1)],
            battle,
            log_lines: self.log_lines.clone(),
            pending_count: [p0_pend, p1_pend],
            effects: (0..2).flat_map(|p| watcher::scan(self, p)).collect(),
        }
    }
}
