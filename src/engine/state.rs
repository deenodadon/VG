use crate::cards::{
    AbilityDef, AbilityEffect, AbilityKind, CardDb, CardDef, CardType, Duration, Format, GiftType,
    SharedDef, SkillIcon, StatMods,
};
use crate::engine::bot;
use crate::engine::watcher;
use crate::engine::ctx::AbilityCtx;
use crate::engine::decks::DeckList;
use crate::engine::quick::{Cards, Circles, Words};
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
use std::sync::Arc;

/// zones whose [CONT] abilities are only looked at when some card in the fight has one
pub const FAR_ZONES: &[&str] = &["soul", "gzone", "drop", "bind", "damage", "gauge"];
/// stands among the flags a [CONT] can give for "changes the grade"
pub const GRADE: &str = "#grade";
/// how the rules for a whole side of the table begin that are kept among the flags
const RULE: &str = "@";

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
        // all in the front row, to the left and to the right in turn (rules 16.3.1.5.1)
        _ => match accel_no(c) {
            Some(n) => (ACCEL_NAMES.get(n as usize - 1).copied().unwrap_or("Accel circle"), 1, 2 + side_col(n)),
            None => ("Circle", 9, 9),
        },
    }
}

const ACCEL_NAMES: &[&str] = &["Accel 1 (left)", "Accel 2 (right)", "Accel 3 (far left)", "Accel 4 (far right)", "Accel 5 (left)", "Accel 6 (right)", "Accel 7 (left)", "Accel 8 (right)"];

/// Where a circle stands in `circle_list`: the six of every player, then the Accel circles.
pub fn place_of(circle: &str) -> i32 {
    match circle { "FL" => 0, "VC" => 1, "FR" => 2, "BL" => 3, "BC" => 4, "BR" => 5, a => 5 + accel_no(a).unwrap_or(99) }
}

fn accel_no(circle: &str) -> Option<i32> { circle.strip_prefix('A')?.parse().ok().filter(|n| *n > 0) }

/// The first Accel circle is left of everything, the second right of everything, and so on.
fn side_col(n: i32) -> i32 { if n % 2 == 1 { -(n + 3) / 2 } else { n / 2 + 1 } }

/// The column of a circle for the whole table: 0 is that of the vanguards, further out lie the
/// Accel circles. What is left for one player is right for the other (rules 4.9.1.2).
pub fn column_of(owner: usize, circle: &str) -> Option<i32> {
    let col = match circle {
        "FL" | "BL" => -1,
        "VC" | "BC" => 0,
        "FR" | "BR" => 1,
        a => side_col(accel_no(a)?),
    };
    Some(if owner == 0 { col } else { -col })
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
    /// shared with the copies of the table the bot thinks with; every card has its own
    pub def: SharedDef,
    pub owner: usize,
    pub zone: String,
    pub circle: Option<String>,
    pub face_up: bool,
    pub rest: bool,
    pub heart: bool,
    /// has been in the ride deck
    pub rider: bool,
    /// has sought its mate: a card can do so once per game
    pub legioned: bool,
    pub mods: Vec<ActiveMod>,
    pub flags: Words,
    pub used: HashSet<usize>,
    /// in a hand, and the other player saw it go there
    pub shown: bool,
    /// cards under or beside this unit: ("dress" | "gauge" | "arms", card)
    pub attached: Vec<(String, u64)>,
    /// how it was placed: turn, zone, and the card whose ability did it
    pub came: Option<(u32, String, Option<u64>)>,
}

#[derive(Clone)]
pub struct PlayerState {
    pub idx: usize,
    pub name: String,
    pub deck_name: String,
    /// the card that was chosen as the first vanguard when the deck was built
    pub starter: Option<String>,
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
    /// face-down cards that keep their circle
    pub locked: Vec<u64>,
    /// a Music order that was played: it lies on a circle, but is neither a unit nor a rear-guard (17.4)
    pub music: Vec<u64>,
    pub attached: Vec<u64>,
    pub prison: Vec<u64>,
    pub gauge: Vec<u64>,
    pub memory: Vec<u64>,
    /// named markers on circles, such as Dragontree
    pub marks: BTreeMap<String, Vec<String>>,
    /// "you are in Final Rush" and the like
    pub status: BTreeMap<String, Duration>,
    pub regalis_used: bool,
    /// [1/Fight] abilities already used
    pub fight_used: HashSet<String>,
    pub loose_arms: Vec<u64>,
    /// second vanguard on (VC) while in Legion
    pub mate: Option<u64>,
    /// the mate waiting among the heart cards under a G unit
    pub heart_mate: Option<u64>,
    pub circles: Circles,
    pub circle_list: Vec<String>,
    pub accel_count: usize,
    pub markers: BTreeMap<String, Vec<GiftMarker>>,
    pub gift_type: HashMap<GiftType, u8>,
    pub gift_clan: Option<GiftType>,
    pub energy: usize,
    pub energy_max: usize,
    pub order_limit: usize,
    pub order_bonus: i32,
    /// what was done to which cards this turn
    pub turn_log: Vec<(&'static str, u64)>,
    pub orders_played: usize,
    pub went_first: bool,
    pub persona_ride: bool,
    /// "reduce that cost by [Counter-Blast N]", "you may choose not to pay the [Soul-Blast]" for the next Alchemagic
    pub alchemagic_less: (usize, bool),
    /// cards this player cannot ride, and for how long
    pub no_ride: Vec<(crate::cards::effects::CardFilter, Duration)>,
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
            starter: None,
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
            locked: Vec::new(),
            music: Vec::new(),
            attached: Vec::new(),
            prison: Vec::new(),
            gauge: Vec::new(),
            memory: Vec::new(),
            marks: BTreeMap::new(),
            status: BTreeMap::new(),
            regalis_used: false,
            fight_used: HashSet::new(),
            loose_arms: Vec::new(),
            mate: None,
            heart_mate: None,
            circles: Circles::default(),
            circle_list: BASE_CIRCLES.iter().map(|s| s.to_string()).collect(),
            accel_count: 0,
            markers: BTreeMap::new(),
            gift_type: HashMap::new(),
            gift_clan: None,
            energy: 0,
            energy_max: 10,
            order_limit: 1,
            order_bonus: 0,
            turn_log: Vec::new(),
            orders_played: 0,
            went_first: false,
            persona_ride: false,
            alchemagic_less: (0, false),
            no_ride: Vec::new(),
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
            "locked" => Some(&mut self.locked),
            "music" => Some(&mut self.music),
            "attached" => Some(&mut self.attached),
            "prison" => Some(&mut self.prison),
            "gauge" => Some(&mut self.gauge),
            "memory" => Some(&mut self.memory),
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
            "locked" => Some(&self.locked),
            "music" => Some(&self.music),
            "attached" => Some(&self.attached),
            "prison" => Some(&self.prison),
            "gauge" => Some(&self.gauge),
            "memory" => Some(&self.memory),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct BattleState {
    pub attacker: u64,
    pub targets: Vec<u64>,
    pub booster: Option<u64>,
    /// units that have left their circle since the battle began
    pub left: HashSet<u64>,
    /// units that cannot be hit, each with the card whose effect says so
    pub no_hit: HashSet<(u64, u64)>,
    pub guard_for: HashMap<u64, u64>,
    pub guard_grade_limit: Option<i32>,
    pub no_sentinels: bool,
    pub no_intercept: bool,
    /// cards revealed by this battle's drive checks
    pub checked: Vec<u64>,
    /// grades that cannot be called to (GC) from hand
    pub guard_ban: Vec<(i32, i32)>,
    /// cards from hand must be called this many at a time
    pub guard_min: usize,
    /// set once the damage step has decided it
    pub hit: Option<bool>,
    pub drives: usize,
}

impl BattleState {
    pub fn cannot_be_hit(&self, uid: u64) -> bool {
        self.no_hit.iter().any(|x| x.0 == uid)
    }
}

/// What an effect lets a unit attack.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AttackAt { Vanguard, Other, BackRear, Rear, AllRear }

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
    /// the card whose effect made this happen
    pub cause: Option<u64>,
    /// the card whose cost was paid with it
    pub cost: Option<u64>,
    /// how the card stood before it left: its states, "rest", "front", "c:FL" ...
    pub was: Vec<String>,
    /// the same for the unit that was ridden upon
    pub by_was: Vec<String>,
    /// the unit that made room on the circle
    pub over: Option<Over>,
}

/// A unit that was replaced by a newly called one.
#[derive(Debug, Clone, Default)]
pub struct Over { pub uid: u64, pub token: Option<String>, pub power: i64 }

/// A card move that is announced at the next check timing.
#[derive(Debug, Clone)]
pub struct Moved { pub uid: u64, pub from: String, pub to: String, pub cause: Option<u64>, pub cost: Option<u64>, pub was: Vec<String> }

/// The zone of a token, ticket or marker that was erased: in no list, but still known by its number.
pub const GONE: &str = "gone";

#[derive(Clone)]
pub struct PendingAbility {
    pub card_uid: u64,
    pub ab_idx: usize,
    pub player: usize,
    pub ev: EventData,
    /// An ability given to the unit: the unit loses it when it leaves, but what triggered still resolves.
    pub given: Option<Box<AbilityDef>>,
}

impl PendingAbility {
    /// The ability itself, and its number on the card if it is still there.
    pub(super) fn ability<'a>(&'a self, g: &'a GameState) -> Option<(&'a AbilityDef, Option<usize>)> {
        let list = &g.cards.get(&self.card_uid)?.def.abilities;
        match &self.given {
            Some(a) => Some((a, list.iter().position(|x| x.granted.is_some() && x.text == a.text))),
            None => Some((list.get(self.ab_idx)?, Some(self.ab_idx))),
        }
    }
    pub(super) fn unmet(&self, g: &GameState) -> Vec<String> {
        match self.ability(g) { Some((ab, at)) => watcher::check_ability(g, self.player, self.card_uid, ab, at, &self.ev), None => vec!["the card is gone".into()] }
    }
}

/// "At the end of that battle/turn, ..." waiting for its moment.
#[derive(Clone)]
pub struct Delayed {
    pub battle: bool,
    pub me: usize,
    pub src: u64,
    pub sel: Vec<u64>,
    /// what the effect had done by then
    pub done: Vec<(&'static str, Vec<u64>)>,
    pub ev: EventData,
    pub steps: std::sync::Arc<Vec<crate::cards::effects::Step>>,
}

pub enum EngineStop {
    GameOver,
    Quit,
}

/// "You get an additional turn" (18.2), and what is different in it.
#[derive(Debug, Clone, Default)]
pub struct ExtraTurn {
    pub who: usize,
    /// "skip the ride phase": no ride and no [Stride] step; "skip the main phase"
    pub no_ride_phase: bool,
    pub no_main_phase: bool,
    /// "you cannot [Stride]", "you cannot ride" in it, whatever asks for it
    pub no_stride: bool,
    pub no_ride: bool,
    /// this card comes onto (VC) with [Stride] at the beginning of the main phase
    pub stride: Option<u64>,
    /// "during that additional turn, this unit gets drive -1"
    pub gets: Option<(u64, StatMods)>,
}

pub struct GameState {
    pub db: Arc<CardDb>,
    pub format: Format,
    pub mode: GameMode,
    pub rng: StdRng,
    pub next_uid: u64,
    pub seq: u64,
    /// set once the window stops listening to this match
    pub ui_gone: bool,
    pub cards: Cards,
    pub players: [PlayerState; 2],
    pub turn: usize,
    pub turn_player: usize,
    pub first_player: usize,
    pub phase: String,
    /// The play timing (11.6.2): the player who may act right now, and where ("main" or "guard").
    /// `ask_action` gives it together with its question. Whoever is still choosing a circle, paying
    /// a cost or carrying out an ability is in the same phase, but may not start anything else.
    pub play_timing: Option<(usize, &'static str)>,
    pub battle: Option<BattleState>,
    pub pending: Vec<PendingAbility>,
    pub delayed: Vec<Delayed>,
    /// attacks that effects have asked for: who attacks with it, the unit, what it attacks
    pub forced: Vec<(usize, u64, AttackAt)>,
    /// the card whose ability is resolving now
    pub acting: Option<u64>,
    /// the order played last had a second one added to it
    pub alchemagic: bool,
    /// what a player declared last: a card name, "Grade 2" or "Trigger unit"
    pub declared: String,
    /// what kind of ability is being carried out
    pub kind_now: Option<AbilityKind>,
    /// the AUTO abilities of this player's cards do not hear about calls now
    pub mute_calls: Option<usize>,
    /// the card whose cost is being paid right now
    pub paying: Option<u64>,
    /// "soul-charge", "time leap": some abilities ask how a card got there
    pub how: &'static str,
    /// cards the current cost was paid with
    pub paid: Vec<(&'static str, Vec<u64>)>,
    /// cards among them that may count as other grades than the printed one
    pub paid_as: Vec<(u64, Vec<i32>)>,
    pub hears: Words,
    /// the zones off the field from which some [CONT] works
    pub far: Vec<&'static str>,
    /// every flag that some [CONT] of these cards can give; None if one of them does not say
    can_give: Option<Words>,
    /// AUTO abilities that had been given to units which just left: they still see that
    pub parting: Vec<(u64, AbilityDef)>,
    /// the circle each card that is no longer on the field was on
    pub left_from: HashMap<u64, String>,
    /// every move and notable event of this turn, for "if ... this turn"
    pub past: Vec<Past>,
    /// the same for the last turn each player has finished: "during your opponent's preceding turn"
    pub last_turn: [Arc<Vec<Past>>; 2],
    /// additional turns still to come, the last one added at the end: it is the first to be taken
    pub extra_turns: Vec<ExtraTurn>,
    /// this turn, if it is one of those
    pub extra: Option<ExtraTurn>,
    /// whose usual turn comes once there are no additional ones left
    pub usual_next: usize,
    /// (chosen card, card whose ability chose it) this turn
    pub chosen_by: Vec<(u64, u64)>,
    /// card moves not yet announced
    pub moves: Vec<Moved>,
    /// how often each ACT ability was used this turn (the bot stops after a few)
    pub act_uses: std::collections::HashMap<(u64, usize), usize>,
    /// battles so far this turn, counting the current one
    pub battles: usize,
    /// abilities the watcher reported as usable in this phase, to announce new ones once
    pub ready_seen: HashSet<(u64, Option<usize>)>,
    /// the turn and the phase that is about
    pub ready_in: (usize, String),
    pub log_lines: Vec<String>,
    pub over: bool,
    pub winner: Option<usize>,
    /// where the next Force marker has to go
    pub gift_at: Option<String>,
    pub in_trigger_check: bool,
    pub anims: Vec<AnimEvent>,
    pub tx: Option<Sender<EngineMessage>>,
    pub rx: Option<Receiver<DecisionAnswer>>,
    /// the unit currently declaring an attack (lets the bot pick a sensible target)
    pub pending_attacker: Option<u64>,
    /// clicks in the "By hand" window that wait until the bot has chosen: whose, and what
    pub by_hand: Vec<(usize, ManualCmd)>,
    /// the effect that is being carried out, as the bot sees it
    pub hint: bot::Hint,
    pub mind: bot::Mind,
}

thread_local! { static CONT_BUSY: std::cell::RefCell<Vec<*const AbilityDef>> = const { std::cell::RefCell::new(Vec::new()) }; }

/// Marks a [CONT] as being worked out. Conditions may read values that other
/// [CONT]s change; without this, two of them could ask each other forever.
struct ContBusy;

/// Something that happened this turn.
#[derive(Debug, Clone)]
pub struct Past {
    /// "put" for a move, otherwise the name of the event
    pub what: &'static str,
    pub uid: u64,
    pub battle: usize,
    /// the card whose ability or cost did it, its owner, and if it was a vanguard then
    pub by: Option<u64>,
    pub by_owner: Option<usize>,
    pub by_vg: bool,
    pub from: String,
    pub to: String,
    pub phase: &'static str,
    /// how much of it: the cards of a Soul-Blast, the Power of an attacking unit
    pub n: i64,
}

/// As long as this lives, the table does not change (whoever makes it holds on to the table), so
/// what the [CONT]s do to a card has to be worked out only once. The bot looks at the same units
/// again and again for every question.
pub struct Still<'a>(std::marker::PhantomData<&'a GameState>);

thread_local! { static STILL: std::cell::RefCell<(usize, Vec<(u64, StatMods)>)> = const { std::cell::RefCell::new((0, Vec::new())) }; }

impl<'a> Still<'a> {
    pub fn new(g: &'a GameState) -> Still<'a> { STILL.with_borrow_mut(|s| { s.0 = g as *const GameState as usize; s.1.clear(); }); Still(std::marker::PhantomData) }
    /// Only for this very table, and not in the middle of working out another [CONT]: that one
    /// is left out then.
    fn valid(g: &GameState, table: usize) -> bool { table == g as *const GameState as usize && CONT_BUSY.with_borrow(|b| b.is_empty()) }
    fn recall(g: &GameState, uid: u64) -> Option<StatMods> { STILL.with_borrow(|s| if Self::valid(g, s.0) { s.1.iter().find(|x| x.0 == uid).map(|x| x.1.clone()) } else { None }) }
    fn keep(g: &GameState, uid: u64, mods: &StatMods) { STILL.with_borrow_mut(|s| if Self::valid(g, s.0) { s.1.push((uid, mods.clone())); }); }
}

impl Drop for Still<'_> { fn drop(&mut self) { STILL.with_borrow_mut(|s| s.0 = 0); } }

impl ContBusy {
    fn enter(ab: &AbilityDef) -> Option<ContBusy> { Self::enter_at(ab as *const AbilityDef) }
    fn enter_at(p: *const AbilityDef) -> Option<ContBusy> {
        CONT_BUSY.with_borrow_mut(|v| {
            if v.len() >= 4 || v.contains(&p) { return None; }
            v.push(p);
            Some(ContBusy)
        })
    }
}

impl Drop for ContBusy {
    fn drop(&mut self) { CONT_BUSY.with_borrow_mut(|v| { v.pop(); }); }
}

impl GameState {
    pub fn new(
        db: impl Into<Arc<CardDb>>,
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
            db: db.into(),
            format,
            mode,
            rng: StdRng::seed_from_u64(seed),
            next_uid: 1,
            seq: 1,
            ui_gone: false,
            cards: Cards::default(),
            players: [p0, p1],
            turn: 0,
            turn_player: 0,
            first_player: 0,
            phase: "setup".into(),
            play_timing: None,
            battle: None,
            pending: Vec::new(),
            delayed: Vec::new(),
            forced: Vec::new(),
            battles: 0,
            act_uses: Default::default(),
            acting: None,
            alchemagic: false,
            declared: String::new(),
            kind_now: None,
            mute_calls: None,
            paying: None,
            how: "",
            paid: Vec::new(),
            paid_as: Vec::new(),
            hears: Words::default(),
            far: Vec::new(),
            can_give: Some(Words::default()),
            parting: Vec::new(),
            left_from: HashMap::new(),
            past: Vec::new(),
            last_turn: Default::default(),
            extra_turns: Vec::new(),
            extra: None,
            usual_next: 0,
            chosen_by: Vec::new(),
            moves: Vec::new(),
            ready_seen: HashSet::new(),
            ready_in: Default::default(),
            log_lines: Vec::new(),
            pending_attacker: None,
            by_hand: Vec::new(),
            over: false,
            winner: None,
            gift_at: None,
            in_trigger_check: false,
            anims: Vec::new(),
            hint: Default::default(),
            mind: Default::default(),
            tx,
            rx,
        };
        for (i, deck) in decks.into_iter().enumerate() {
            let deck = DeckList { format, ..deck }.tidy(&g.db);
            g.players[i].starter = deck.starter().cloned();
            for id in deck.main { g.new_card(&id, i, "deck"); }
            for id in deck.ride { g.new_card(&id, i, "ridedeck"); }
            for id in deck.g { g.new_card(&id, i, "gzone"); }
        }
        g
    }

    /// A copy of the table to try things out on. Nobody watches it, and both seats are the bot's.
    pub fn fork(&self) -> GameState {
        GameState {
            db: self.db.clone(),
            format: self.format,
            mode: GameMode::BotVsBot,
            rng: self.rng.clone(),
            next_uid: self.next_uid,
            seq: self.seq,
            ui_gone: self.ui_gone,
            cards: self.cards.clone(),
            players: self.players.clone(),
            turn: self.turn,
            turn_player: self.turn_player,
            first_player: self.first_player,
            phase: self.phase.clone(),
            play_timing: self.play_timing,
            battle: self.battle.clone(),
            pending: self.pending.clone(),
            delayed: self.delayed.clone(),
            forced: self.forced.clone(),
            battles: self.battles,
            act_uses: self.act_uses.clone(),
            acting: self.acting,
            alchemagic: self.alchemagic,
            declared: self.declared.clone(),
            kind_now: self.kind_now,
            mute_calls: self.mute_calls,
            paying: self.paying,
            how: self.how,
            paid: self.paid.clone(),
            paid_as: self.paid_as.clone(),
            hears: self.hears.clone(),
            far: self.far.clone(),
            can_give: self.can_give.clone(),
            parting: self.parting.clone(),
            left_from: self.left_from.clone(),
            past: self.past.clone(),
            last_turn: self.last_turn.clone(),
            extra_turns: self.extra_turns.clone(),
            extra: self.extra.clone(),
            usual_next: self.usual_next,
            chosen_by: self.chosen_by.clone(),
            moves: self.moves.clone(),
            ready_seen: HashSet::new(),
            ready_in: Default::default(),
            log_lines: Vec::new(),
            pending_attacker: self.pending_attacker,
            by_hand: Vec::new(),
            over: self.over,
            winner: self.winner,
            gift_at: self.gift_at.clone(),
            in_trigger_check: self.in_trigger_check,
            anims: Vec::new(),
            hint: self.hint.clone(),
            mind: self.mind.copy(),
            tx: None,
            rx: None,
        }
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
                regulation: String::new(),
                text_rev: crate::cards::TEXT_REV,
            })
        });
        self.hear(&def.abilities);
        let uid = self.next_uid;
        self.next_uid += 1;
        let inst = CardInstance {
            uid,
            def: def.into(),
            owner,
            zone: zone.into(),
            circle: None,
            face_up: !matches!(zone, "deck" | "ridedeck" | "gzone"),
            rest: false,
            heart: false,
            rider: zone == "ridedeck",
            legioned: false,
            mods: Vec::new(),
            flags: Words::default(),
            used: HashSet::new(),
            shown: false,
            attached: Vec::new(),
            came: None,
        };
        self.cards.insert(uid, inst);
        if let Some(v) = self.players[owner].zone_vec_mut(zone) {
            v.push(uid);
        }
        uid
    }

    pub fn is_bot(&self, pidx: usize) -> bool {
        (self.mode == GameMode::VsBot && pidx == 1) || self.mode == GameMode::BotVsBot
    }

    pub fn log(&mut self, msg: impl Into<String>) {
        let m = msg.into();
        self.log_lines.push(m);
        if self.log_lines.len() > 250 {
            self.log_lines.remove(0);
        }
    }

    pub fn push_anim(&mut self, anim: AnimEvent) {
        if self.mind.dream.is_none() { self.anims.push(anim); }
    }

    pub fn flush(&mut self, req: Option<DecisionRequest>) {
        if let Some(ref tx) = self.tx {
            // the snapshot carries the watcher's reading of the board
            let snapshot = self.snapshot();
            if (self.ready_in.0, self.ready_in.1.as_str()) != (self.turn, self.phase.as_str()) {
                self.ready_in = (self.turn, self.phase.clone());
                self.ready_seen.clear();
            }
            for e in snapshot.effects.iter().filter(|e| e.state == watcher::WatchState::Ready) {
                if !self.ready_seen.contains(&(e.uid, e.ability)) && e.zone != "crest" {
                    let circle = self.cards.get(&e.uid).and_then(|c| c.circle.clone());
                    self.anims.push(AnimEvent::EffectReady { owner: e.owner, circle, card_name: e.name.clone() });
                }
            }
            // what only waits for the current action to end is no news once that is over
            self.ready_seen = snapshot.effects.iter().filter(|e| match e.state {
                watcher::WatchState::Ready => true,
                watcher::WatchState::Armed => e.kind == AbilityKind::Act && self.ready_seen.contains(&(e.uid, e.ability)),
                _ => false,
            }).map(|e| (e.uid, e.ability)).collect();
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

    pub fn zone_tag(&self, uid: u64) -> String { self.zone_of(uid).to_string() }
    pub fn zone_of(&self, uid: u64) -> &str {
        let Some(c) = self.cards.get(&uid) else { return "none"; };
        if c.zone == "field" {
            if c.heart { return "heart"; }
            match c.circle.as_deref() {
                Some("VC") => "VC",
                Some("GC") => "GC",
                _ => "RC",
            }
        } else {
            &c.zone
        }
    }

    pub fn detach(&mut self, uid: u64) {
        let (owner, zone, circle, heart) = match self.cards.get(&uid) {
            Some(c) => (c.owner, c.zone.clone(), c.circle.clone(), c.heart),
            None => return,
        };
        self.leaves_battle(uid);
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
            (c.owner, c.zone.clone(), c.circle.clone(), c.heart, c.def.pseudo.clone(), c.def.card_type == CardType::G, c.def.id.clone(), c.def.image.clone())
        }) else { return; };
        if from_zone == GONE { return; }

        let was_field = from_zone == "field";
        let was_down = self.cards.get(&uid).is_some_and(|c| !c.face_up) && !matches!(from_zone.as_str(), "deck" | "ridedeck" | "gzone");
        let ultimate = is_g && was_field && to_zone != "field" && self.cards.get(&uid).is_some_and(|c| c.flags.contains("ultimate"));
        let from_tag = self.zone_tag(uid);
        let was = if self.hears.contains("put") { self.traces(uid) } else { Vec::new() };

        // Erase pseudo-cards outside their effective zones
        let host_left = was_field && to_zone != "field";
        if is_pseudo.is_some_and(|k| to_zone != "removed" && !crate::engine::special::pseudo_may_be(&k, to_zone, circle) || to_zone == "removed" && from_zone == "field") {
            if host_left { self.drop_attached(uid); self.part(uid); }
            self.detach(uid);
            // it goes there and is erased at once (15.2.4.2.1): "was retired" still asks about it
            self.note_past("put", uid, &from_tag, to_zone);
            if to_zone != "field" { self.announce(uid, from_tag, to_zone, was); }
            self.clear_card(uid);
            if let Some(c) = self.cards.get_mut(&uid) { (c.zone, c.circle, c.rest) = (GONE.into(), None, false); }
            return;
        }
        if host_left { self.part(uid); } else if to_zone == "field" { self.parting.retain(|x| x.0 != uid); }
        match &from_circle {
            Some(c) if host_left && c != "GC" => { self.left_from.insert(uid, c.clone()); }
            _ if to_zone == "field" => { self.left_from.remove(&uid); }
            _ => {}
        }

        if host_left && self.cards.get(&uid).is_some_and(|c| !c.attached.is_empty()) {
            // arms stay with the vanguard circle, the rest is dropped
            if from_circle.as_deref() == Some("VC") {
                let arms: Vec<(String, u64)> = self.cards.get_mut(&uid).map(|c| { let (a, b) = std::mem::take(&mut c.attached).into_iter().partition(|x| x.0 == "arms"); c.attached = b; a }).unwrap_or_default();
                self.players[owner].loose_arms.extend(arms.into_iter().map(|a| a.1));
            }
            self.drop_attached(uid);
        }
        if from_zone == "attached" {
            for c in self.cards.values_mut() { c.attached.retain(|a| a.1 != uid); }
        }
        // G units leaving VC free hearts
        if was_field && from_circle.as_deref() == Some("VC") && !was_heart && !self.players[owner].hearts.is_empty() && to_zone != "field" {
            let rest = self.cards.get(&uid).is_some_and(|c| c.rest);
            self.detach(uid);
            self.place_heart_as_vg(owner, rest);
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
        let (final_zone, final_face_up) = if is_g && to_zone != "field" && to_zone != "gzone" && !(from_zone == "gzone" && to_zone == "removed") {
            ("gzone", Some(true))
        } else {
            (to_zone, face_up)
        };

        let fu = final_face_up.unwrap_or_else(|| !matches!(final_zone, "deck" | "ridedeck" | "gzone"));

        if let Some(c) = self.cards.get_mut(&uid) {
            c.zone = final_zone.into();
            c.shown = final_zone == "hand" && (c.shown || !matches!(from_zone.as_str(), "deck" | "hand" | "ridedeck"));
            c.rider |= final_zone == "ridedeck";
            if matches!(final_zone, "field" | "music") {
                c.circle = circle.map(|s| s.to_string());
                c.face_up = face_up.unwrap_or(true);
                c.rest = rest;
            } else {
                c.circle = None;
                c.rest = false;
                c.face_up = fu;
            }
            if !(was_field && final_zone == "field" && keep_mods) {
                c.mods.clear();
                c.flags.clear();
                if from_zone != final_zone { c.used.clear(); }
            }
            // a trigger order is a trigger unit as long as it guards
            if c.def.rules.guards.is_some() { c.def.card_type = if final_zone == "field" { CardType::Unit } else { CardType::Order }; }
            // and an order that is called as a normal unit is one as long as it is on its circle
            if let Some((power, shield, critical, skill)) = c.def.rules.as_unit {
                let up = final_zone == "field";
                c.def.card_type = if up { CardType::Unit } else { CardType::Order };
                (c.def.power, c.def.shield, c.def.critical, c.def.skill) = if up { (power, shield, critical, skill) } else { (0, 0, 0, None) };
            }
        }
        if !(was_field && final_zone == "field" && keep_mods) { self.drop_abilities(uid, |a| a.granted.is_some()); }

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

        let to_tag = if final_zone == "field" { circle.map(|c| if c == "VC" || c == "GC" { c } else { "RC" }).unwrap_or("RC") } else { final_zone };
        if from_tag != to_tag { self.note_past("put", uid, &from_tag, to_tag); }
        if bottom && final_zone == "deck" { self.note_past("put under", uid, &from_tag, to_tag); }
        if was_field && circle == Some("GC") && from_tag == "RC" { if let Some(c) = self.cards.get_mut(&uid) { c.flags.insert("from_rc".into()); } }
        if from_zone != final_zone && final_zone != "field" {
            if final_zone == "soul" && from_tag != "VC" { self.players[owner].did.insert("soul"); }
            self.announce(uid, from_tag, final_zone, was);
        }
        // on the table a Music order lies where the units lie
        let shown = |z: &str| if z == "music" { "field" } else { z }.to_string();
        self.push_anim(AnimEvent::CardMoved {
            uid,
            card_id,
            image,
            owner,
            from_zone: shown(&from_zone),
            from_circle,
            to_zone: shown(final_zone),
            to_circle: circle.map(|s| s.to_string()),
            // one that was bound face down goes back to the hand without being shown
            face_up: fu && !(was_down && matches!(final_zone, "hand" | "deck" | "ridedeck")),
        });
        if final_zone == "field" { if let Some(cn) = circle { self.cover_music(owner, cn); } }
        // back from an [Ultimate Stride], it takes the whole G zone with it (6.6.3.5)
        if ultimate {
            self.log(format!("  The Ultimate Stride is over: all cards in {}'s G zone are removed.", self.players[owner].name));
            for u in self.players[owner].gzone.clone() { self.move_card(u, "removed", None, Some(true), false, false, false); }
        }
    }

    /// Is it still in the game? A token that left its circle is not.
    pub fn there(&self, uid: u64) -> bool { self.cards.get(&uid).is_some_and(|c| c.zone != GONE) }

    /// Tell the cards about this move at the next check timing.
    fn announce(&mut self, uid: u64, from: String, to: &str, was: Vec<String>) {
        if !self.hears.contains("put") { return; }
        let (cause, cost) = if self.paying.is_some() { (None, self.paying) } else { (self.acting, None) };
        self.moves.push(Moved { uid, from, to: to.to_string(), cause, cost, was });
    }

    /// A unit leaves: "when this unit is retired" that was given to it still sees that.
    pub fn part(&mut self, uid: u64) {
        let given: Vec<_> = self.cards.get(&uid).into_iter().flat_map(|c| &c.def.abilities).filter(|a| a.kind == AbilityKind::Auto && a.granted.is_some() && !a.any).map(|a| (uid, a.clone())).collect();
        self.parting.retain(|x| x.0 != uid);
        self.parting.extend(given);
    }

    pub fn note_past(&mut self, what: &'static str, uid: u64, from: &str, to: &str) { self.note_amount(what, uid, from, to, 0) }
    pub fn note_amount(&mut self, what: &'static str, uid: u64, from: &str, to: &str, n: i64) {
        let by = self.acting.or(self.paying);
        let by_owner = by.and_then(|u| self.cards.get(&u)).map(|c| c.owner);
        let by_vg = by.is_some_and(|u| self.zone_of(u) == "VC");
        let phase = match self.phase.as_str() { "battle" | "guard" | "drive" | "damage" | "close" => "battle", "ride" => "ride", "main" => "main", "end" => "end", _ => "" };
        self.past.push(Past { phase, what, uid, battle: self.battles, by, by_owner, by_vg, from: from.into(), to: to.into(), n });
    }

    /// Does a rule this card prints about itself apply now?
    pub fn self_rules(&self, uid: u64) -> Vec<&crate::cards::types::SelfWhat> {
        let Some(c) = self.cards.get(&uid) else { return Vec::new(); };
        if c.def.rules.when.is_empty() { return Vec::new(); }
        c.def.rules.when.iter().filter(|r| {
            let Some(_busy) = ContBusy::enter_at(*r as *const _ as *const AbilityDef) else { return false; };
            r.conds.iter().all(|k| k.holds(self, c.owner, uid, &EventData::default(), &crate::cards::effects::Env::default()))
        }).map(|r| &r.what).collect()
    }

    /// Continuous rules a player's cards set for the whole field: "@orders:2", "@guard_least:2" ...
    pub fn side_flags(&self, pidx: usize) -> Vec<String> {
        if !self.hears.contains("cont:@") { return Vec::new(); }
        let p = &self.players[pidx];
        let units = self.units_in(pidx, "field").into_iter().chain(p.gc.iter().chain(&p.order).chain(&p.crest).chain(&p.music).copied());
        units.flat_map(|u| self.cont_mods_for(u, Some(RULE)).flags).filter(|f| f.starts_with(RULE)).collect()
    }
    /// "units put on (GC) from (RC) lose all of their CONT abilities"
    fn guards_muted(&self, owner: usize) -> bool {
        thread_local! { static BUSY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
        if BUSY.get() { return false; }
        BUSY.set(true);
        let r = self.side_flag(1 - owner, "@mute_moved_guards");
        BUSY.set(false);
        r
    }
    /// Can any card of this match set a rule that begins like this? Mostly not, and then nobody
    /// has to go through the table for it.
    pub(super) fn known_rule(&self, key: &str) -> bool { self.can_give.as_ref().is_none_or(|v| v.iter().any(|f| f.starts_with(key))) }
    pub fn side_flag(&self, pidx: usize, flag: &str) -> bool { self.known_rule(flag) && self.side_flags(pidx).iter().any(|f| f == flag) }
    /// the number behind "@orders:" and the like, the greatest if there are several
    pub fn side_number(&self, pidx: usize, key: &str) -> Option<i64> {
        if !self.known_rule(key) { return None; }
        self.side_flags(pidx).iter().filter_map(|f| f.strip_prefix(key)?.strip_prefix(':')?.parse().ok()).max()
    }

    /// The G unit has left: its heart is the vanguard again and stands or rests like the G unit did
    /// (6.5.4.1).
    pub fn place_heart_as_vg(&mut self, owner: usize, rest: bool) {
        // a G unit that was strode over comes first; the other hearts stay under it (6.5.4.1.1)
        if let Some(old) = self.players[owner].hearts.iter().rev().copied().find(|h| self.cards.get(h).is_some_and(|h| h.def.card_type == CardType::G)) {
            self.players[owner].hearts.retain(|h| *h != old);
            self.players[owner].circles.insert("VC".into(), old);
            if let Some(c) = self.cards.get_mut(&old) { (c.heart, c.zone, c.circle, c.rest) = (false, "field".into(), Some("VC".into()), rest); }
            return;
        }
        let mate = self.players[owner].heart_mate.take();
        for h_uid in std::mem::take(&mut self.players[owner].hearts) {
            if let Some(c) = self.cards.get_mut(&h_uid) {
                c.heart = false;
                c.rest = rest;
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
                if self.phase != "setup" { self.emit(EventData { name: "drew".into(), card: Some(top), player: Some(pidx), ..Default::default() }); }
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
        let fits: fn(&str) -> bool = match where_tag {
            "VC" => |c| c == "VC",
            "RC" => |c| c != "VC",
            "front" => is_front_circle,
            "frontRC" => |c| is_front_circle(c) && c != "VC",
            "back" => |c| !is_front_circle(c),
            _ => |_| true,
        };
        let mut r: Vec<u64> = Vec::with_capacity(p.circles.len() + 1);
        for (cn, &uid) in p.circles.iter().filter(|x| fits(x.0)) {
            r.push(uid);
            if cn == "VC" { r.extend(p.mate); }
        }
        r
    }

    /// The column a unit stands in, the same number for both players.
    pub fn column(&self, uid: u64) -> Option<i32> { self.cards.get(&uid).and_then(|c| column_of(c.owner, c.circle.as_deref()?)) }

    /// The circle of a unit; once it has left, the one it was on (11.13): "retire this unit"
    /// can be the cost of an effect on "the same column as this unit".
    pub fn last_circle(&self, uid: u64) -> Option<&str> { self.cards.get(&uid)?.circle.as_deref().or_else(|| self.left_from.get(&uid).map(String::as_str)) }
    pub fn last_column(&self, uid: u64) -> Option<i32> { column_of(self.cards.get(&uid)?.owner, self.last_circle(uid)?) }

    pub fn rc_circles(&self, pidx: usize) -> Vec<String> {
        self.players[pidx]
            .circle_list
            .iter()
            .filter(|c| c.as_str() != "VC" && self.locked_on(pidx, c).is_none() && !self.kept_free(pidx, c))
            .cloned()
            .collect()
    }
    /// The rear-guard circles nothing lies on.
    pub fn open_circles(&self, pidx: usize) -> Vec<String> {
        let p = &self.players[pidx];
        let mut v = self.rc_circles(pidx);
        v.retain(|c| !p.circles.contains_key(c) && self.music_on(pidx, c).is_none());
        v
    }

    pub fn grade_of(&self, uid: u64) -> i32 {
        let Some(c) = self.cards.get(&uid) else { return -1; };
        let mut g = c.def.grade;
        for m in &c.mods { g += m.mods.grade; }
        for r in self.self_rules(uid) { if let crate::cards::types::SelfWhat::Grade(n) = r { g += n; } else if let crate::cards::types::SelfWhat::GradeIs(n) = r { g = *n; } }
        if c.zone == "field" && self.hears.contains("cont:grade") { g += self.cont_mods_for(uid, Some(GRADE)).grade; }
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
        let mut tag = self.zone_of(uid);
        // arms sit on the vanguard circle with their unit
        if tag == "attached" && self.cards[&uid].def.is_order() { tag = "VC"; }
        // a Music order is on (RC) without being a rear-guard
        if tag == "music" { tag = "RC"; }
        if ab.zones.is_empty() {
            return tag == "VC" || tag == "RC";
        }
        ab.zones.iter().any(|z| z == tag || (z == "field" && (tag == "VC" || tag == "RC")))
    }

    pub fn marker_power(&self, uid: u64) -> i64 {
        let Some(c) = self.cards.get(&uid) else { return 0; };
        if c.zone != "field" || self.turn_player != c.owner {
            return 0;
        }
        let Some(ref cn) = c.circle else { return 0; };
        let mut pw = 0i64;
        // Dragontree marker (15.8)
        if self.marks_on(c.owner, cn, "dragontree") > 0 && self.vanguard(c.owner).is_some_and(|v| { let n = self.cards[&v].def.name.to_lowercase(); n.contains("dragontree") || n.contains("masques") }) { pw += 5000; }
        let Some(list) = self.players[c.owner].markers.get(cn) else { return pw; };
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

    /// The heart that a G unit on (VC) has the card name and the Power of (6.5.1.3).
    pub fn heart_of(&self, uid: u64) -> Option<u64> {
        let c = self.cards.get(&uid).filter(|c| c.def.card_type == CardType::G && c.zone == "field" && !c.heart && c.circle.as_deref() == Some("VC"))?;
        self.players[c.owner].hearts.iter().copied().find(|h| self.cards.get(h).is_some_and(|h| h.def.card_type != CardType::G))
    }

    /// Is one of the card names of this card like that (12.6.2)?
    pub fn called(&self, uid: u64, like: &dyn Fn(&str) -> bool) -> bool {
        use crate::cards::types::SelfWhat;
        let Some(c) = self.cards.get(&uid) else { return false; };
        like(&crate::cards::effects::low(&c.def.name)) || c.def.rules.aliases.iter().any(|a| like(a))
            || c.mods.iter().flat_map(|m| &m.mods.flags).any(|x| x.strip_prefix("named:").is_some_and(like))
            || self.self_rules(uid).iter().any(|r| matches!(r, SelfWhat::Alias(a) if like(a)))
            || self.heart_of(uid).is_some_and(|h| self.called(h, like))
    }

    /// Two cards have the same card name if one name is common to both (12.6.2.2).
    pub fn same_name(&self, a: u64, b: u64) -> bool { self.called(a, &|x| self.called(b, &|y| x == y)) }

    /// All card names of a card.
    pub fn names_of(&self, uid: u64) -> Vec<String> {
        let all = std::cell::RefCell::new(Vec::new());
        self.called(uid, &|x| { all.borrow_mut().push(x.to_string()); false });
        all.into_inner()
    }

    pub fn base_power(&self, uid: u64) -> i64 {
        let Some(c) = self.cards.get(&uid) else { return 0; };
        if c.flags.contains("deleted") { return 0; }
        c.def.power + self.heart_of(uid).map_or(0, |h| self.heart_power(h))
    }

    /// What a heart adds to the Power of its G unit. A crest can change that: "The original [Power]
    /// of your grade 3 cards with ... become 13000. (Including heart cards)".
    fn heart_power(&self, heart: u64) -> i64 {
        let changed = if self.hears.contains("cont:heart") { self.readonly_cont_mods(heart).base_power } else { None };
        changed.unwrap_or_else(|| self.cards.get(&heart).map_or(0, |h| h.def.power))
    }

    pub fn power_of(&self, uid: u64, no_boost: bool) -> i64 {
        let Some(c) = self.cards.get(&uid) else { return 0; };
        let mut pw = self.base_power(uid);
        let printed = pw;
        let mut set = None;
        for m in &c.mods { pw += m.mods.power; set = m.mods.base_power.or(set); }
        if c.zone == "field" {
            pw += self.marker_power(uid);
            // Compute cont mods safely via cloned readonly check
            let cont = self.readonly_cont_mods(uid);
            pw += cont.power;
            if let Some(b) = set.or(cont.base_power) { pw += b - printed; }
            let p = &self.players[c.owner];
            if p.persona_ride && self.turn_player == c.owner {
                if let Some(ref cn) = c.circle {
                    let more = self.side_flags(c.owner);
                    if is_front_circle(cn) || more.iter().any(|f| f == "@persona_back") { pw += if more.iter().any(|f| f == "@persona_15000") { 15000 } else { 10000 }; }
                }
            }
            if !no_boost {
                if let Some(ref b) = self.battle {
                    if b.attacker == uid {
                        // Legion attacks with both powers
                        if c.circle.as_deref() == Some("VC") {
                            if let Some(m) = p.mate { pw += self.power_of(m, true); }
                        }
                        if let Some(bu) = self.booster() { pw += self.power_of(bu, true); }
                    }
                }
            }
        }
        pw.max(0)
    }

    pub fn readonly_cont_mods(&self, target_uid: u64) -> StatMods { self.cont_mods_for(target_uid, None) }

    /// What the [CONT]s on the table do to this card; with `flag`, only those that can give that flag
    /// (or change the grade).
    fn cont_mods_for(&self, target_uid: u64, flag: Option<&str>) -> StatMods {
        if flag.is_none() { if let Some(known) = Still::recall(self, target_uid) { return known; } }
        let mut total = StatMods::default();
        let mut look = |src: u64| {
            let Some(c) = self.cards.get(&src) else { return; };
            if !c.def.abilities.iter().any(|a| a.kind == AbilityKind::Cont) || c.flags.contains("deleted") { return; }
            if c.flags.contains("from_rc") && self.hears.contains("cont:@") && self.guards_muted(c.owner) { return; }
            let mute = c.mods.iter().any(|m| m.mods.flags.iter().any(|f| f == "lose_cont"));
            for ab in c.def.abilities.iter().filter(|a| a.kind == AbilityKind::Cont) {
                if flag.is_some_and(|f| ab.can_flag.as_ref().is_some_and(|v| !v.iter().any(|x| x == f || f == RULE && x.starts_with(RULE)))) { continue; }
                // it works for this card alone, and this is another
                if ab.cont_aura.is_none() && src != target_uid { continue; }
                if !(mute && ab.granted.is_none()) && self.ability_zone_ok(src, ab) {
                    // an ability never counts towards its own condition
                    let Some(_busy) = ContBusy::enter(ab) else { continue; };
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
        };
        for p in &self.players {
            for (cn, u) in p.circles.iter() {
                look(*u);
                if let (Some(m), true) = (p.mate, cn == "VC") { look(m); }
            }
            for u in p.gc.iter().chain(&p.order).chain(&p.crest).chain(&p.music).chain(&p.attached) { look(*u); }
            for z in &self.far { for u in p.zone_vec(z).into_iter().flatten() { look(*u); } }
        }
        if flag.is_none() { Still::keep(self, target_uid, &total); }
        total
    }

    /// on the field with everything it got, elsewhere the printed one
    pub fn power_now(&self, uid: u64) -> i64 { if self.zone_of(uid).contains('C') { self.power_of(uid, true) } else { self.cards.get(&uid).map_or(0, |c| c.def.power) } }
    pub fn shield_of(&self, uid: u64) -> i64 {
        let Some(c) = self.cards.get(&uid) else { return 0; };
        let mut s = c.def.shield;
        if c.zone == "field" {
            let m = self.readonly_cont_mods(uid);
            s = m.base_shield.unwrap_or(s) + m.shield;
        }
        for m in &c.mods { s += m.mods.shield; }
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
            let m = self.readonly_cont_mods(uid);
            if let Some(b) = m.base_critical { cr += b - c.def.critical; }
            cr += m.critical;
        }
        for m in &c.mods { cr += m.mods.critical; }
        cr.max(0)
    }

    pub fn drive_of(&self, uid: u64) -> i32 {
        let Some(c) = self.cards.get(&uid) else { return 1; };
        let cont = self.readonly_cont_mods(uid);
        // of several drive abilities, printed or gained, only the strongest counts (14.3.2)
        let has = |f: &str| c.flags.contains(f) || c.mods.iter().flat_map(|m| &m.mods.flags).chain(&cont.flags).any(|x| x == f);
        let mut d = if c.def.skill == Some(SkillIcon::Triple) || has("triple") { 3 } else if c.def.skill == Some(SkillIcon::Twin) || has("twin") { 2 } else { 1 };
        // "this unit's drive cannot be reduced"
        let fixed = has("drive_fixed");
        for m in &c.mods { if !fixed || m.mods.drive > 0 { d += m.mods.drive; } }
        d += cont.drive;
        d.max(i32::from(cont.flags.iter().any(|f| f == "drive_min1")))
    }

    /// An ability this card has beyond its printed icons, from any source.
    pub fn has_flag(&self, uid: u64, flag: &str) -> bool {
        let Some(c) = self.cards.get(&uid) else { return false; };
        if flag == "friends" { return c.zone == "field" && self.column_mates(uid).iter().any(|u| c.def.text.contains("\"Friends\"") || self.cards[u].def.text.contains("\"Friends\"")); }
        if flag == "harmony" { return c.flags.iter().any(|f| f.strip_prefix("harmony:").and_then(|u| u.parse::<u64>().ok()).is_some_and(|u| self.cards.get(&u).is_some_and(|c| c.zone == "field"))); }
        if flag == "armed" { return c.attached.iter().any(|a| a.0 == "arms"); }
        c.flags.contains(flag) || flag == "triple" && c.def.skill == Some(SkillIcon::Triple) || flag == "twin" && c.def.skill == Some(SkillIcon::Twin)
            || c.mods.iter().any(|m| m.mods.flags.iter().any(|f| f == flag))
            || c.zone == "field" && {
                let known = self.can_give.as_ref().is_none_or(|v| v.contains(flag));
                debug_assert!(known || !self.cont_mods_for(uid, Some(flag)).flags.iter().any(|f| f == flag), "nobody said that a card can give {flag}");
                known && self.cont_mods_for(uid, Some(flag)).flags.iter().any(|f| f == flag)
            }
    }

    pub fn has_boost(&self, uid: u64) -> bool {
        let Some(c) = self.cards.get(&uid) else { return false; };
        (c.def.skill == Some(SkillIcon::Boost) || self.has_flag(uid, "boost")) && !self.has_flag(uid, "no_boosting")
    }

    pub fn has_intercept(&self, uid: u64) -> bool {
        let Some(c) = self.cards.get(&uid) else { return false; };
        (c.def.skill == Some(SkillIcon::Intercept) || self.has_flag(uid, "intercept")) && !self.has_flag(uid, "no_intercept")
    }

    pub fn guard_shield_for(&self, target_uid: u64) -> i64 {
        let Some(ref b) = self.battle else { return 0; };
        let mut s = 0;
        // (a dominated unit guards for the other side)
        for &g_uid in self.players.iter().flat_map(|p| &p.gc) {
            if b.guard_for.get(&g_uid).copied() == Some(target_uid) {
                s += self.shield_of(g_uid);
            }
        }
        s
    }

    pub fn add_mods(&mut self, uid: u64, mods: &StatMods, dur: Duration) {
        // "this unit battles all of your opponent's front row units for that battle", said during it
        if dur == Duration::Battle && self.battle.as_ref().is_some_and(|b| b.attacker == uid) && mods.flags.iter().any(|f| f == "battle_front" || f == "battle_all") {
            let more = self.units_in(1 - self.master(uid), if mods.flags.iter().any(|f| f == "battle_all") { "field" } else { "front" });
            let now = self.battle.as_ref().map(|b| b.targets.clone()).unwrap_or_default();
            let all = self.also_battles(uid, now.clone(), more);
            if let Some(b) = self.battle.as_mut() {
                b.left.retain(|u| now.contains(u) || !all.contains(u));
                b.targets = all;
            }
        }
        if mods.power > 0 && self.hears.contains("powered") && self.cards.get(&uid).is_some_and(|c| c.zone == "field") {
            let (cause, cost) = if self.paying.is_some() { (None, self.paying) } else { (self.acting, None) };
            if cause.is_some() || cost.is_some() { self.emit(EventData { name: "powered".into(), card: Some(uid), cause, cost, ..Default::default() }); }
        }
        // a card off the field can only get leave to be played from there
        if let Some(c) = self.cards.get_mut(&uid).filter(|c| c.zone != "field" && mods.flags.iter().any(|f| f.starts_with("play_from:"))) {
            c.mods.push(ActiveMod { mods: mods.clone(), dur });
        }
        if let Some(c) = self.cards.get_mut(&uid) {
            if c.zone == "field" {
                let name = c.def.name.clone();
                let owner = c.owner;
                let circle = c.circle.clone();
                c.mods.push(ActiveMod { mods: mods.clone(), dur });
                for f in mods.flags.iter().filter(|f| !f.contains(':')) { self.log(format!("  {} gets \"{}\"", name, f)); }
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
        // "until end of your opponent's next turn": an additional turn of the same player comes before that one
        let passes = dur == Duration::Turn && self.extra_turns.last().is_none_or(|t| t.who != self.turn_player);
        let ended: Vec<u64> = self.cards.values().filter(|c| c.def.abilities.iter().any(|a| a.granted == Some(dur))).map(|c| c.uid).collect();
        for u in ended { self.drop_abilities(u, |a| a.granted == Some(dur)); }
        for p in &mut self.players {
            p.status.retain(|_, d| *d != dur);
            if passes { for d in p.status.values_mut() { if *d == Duration::NextTurn { *d = Duration::Turn; } } }
        }
        for c in self.cards.values_mut() {
            let mut keep = Vec::new();
            for m in c.mods.drain(..) {
                if m.dur == Duration::NextTurn && passes {
                    keep.push(ActiveMod { mods: m.mods, dur: Duration::Turn });
                } else if m.dur != dur {
                    keep.push(m);
                }
            }
            c.mods = keep;
            if passes && c.def.abilities.iter().any(|a| a.granted == Some(Duration::NextTurn)) {
                for a in &mut c.def.abilities {
                    if a.granted == Some(Duration::NextTurn) { a.granted = Some(Duration::Turn); }
                }
            }
            if dur == Duration::Turn {
                c.used.clear();
                c.flags.remove("noDrive");
            }
        }
        for p in &mut self.players { p.no_ride.retain(|x| x.1 != dur); }
        let over: Vec<u64> = self.players.iter().flat_map(|p| p.crest.clone()).filter(|u| self.cards.get(u).is_some_and(|c| c.flags.contains(match dur { Duration::Turn => "ends:turn", Duration::NextTurn => "ends:next", _ => "ends:battle" }))).collect();
        for u in over { self.move_card(u, "removed", None, Some(true), false, false, false); }
        // rules for a player are kept as cards: those that go on through the next turn end with it
        if passes {
            for u in self.players.iter().flat_map(|p| p.crest.clone()).collect::<Vec<u64>>() {
                if let Some(c) = self.cards.get_mut(&u) { if c.flags.contains("ends:next") { c.flags.remove("ends:next"); c.flags.insert("ends:turn".into()); } }
            }
        }
        if dur == Duration::Turn {
            for p in &mut self.players {
                p.persona_ride = false;
                p.rode_this_turn = false;
                p.strode = false;
                p.did.clear();
                p.order_bonus = 0;
                p.alchemagic_less = (0, false);
                p.turn_log.clear();
                p.fight_used.retain(|k| !k.starts_with("turn:"));
            }
        }
    }

    /// The cards in hand a player may discard, or choose for their own abilities: during their own
    /// turn that is not a Persona Shield ticket.
    pub fn spare_hand(&self, pidx: usize) -> Vec<u64> {
        self.players[pidx].hand.iter().copied().filter(|u| pidx != self.turn_player || self.cards.get(u).is_none_or(|c| c.def.pseudo.is_none() || c.def.name != "Persona Shield")).collect()
    }

    pub fn can_pay(&self, pidx: usize, card_uid: u64, cost: &crate::cards::Cost) -> bool {
        watcher::missing_cost(self, pidx, card_uid, cost).is_empty()
    }

    pub fn pay_cost(&mut self, pidx: usize, card_uid: u64, cost: &crate::cards::Cost) -> Result<(), EngineStop> {
        let before = self.paying.replace(card_uid);
        let r = self.pay_parts(pidx, card_uid, cost);
        self.paying = before;
        r
    }

    /// What a unit on the field looked like, for abilities that ask once it is gone.
    pub fn traces(&self, uid: u64) -> Vec<String> {
        let Some(c) = self.cards.get(&uid).filter(|c| c.zone == "field") else { return Vec::new(); };
        let mut v: Vec<String> = c.flags.iter().cloned().collect();
        v.extend(c.mods.iter().flat_map(|m| m.mods.flags.iter().cloned()));
        v.extend(self.readonly_cont_mods(uid).flags);
        if self.has_flag(uid, "harmony") { v.push("harmony".into()); }
        if c.rest { v.push("rest".into()); }
        if let Some(cn) = c.circle.as_deref().filter(|c| *c != "GC") {
            if cn != "VC" { v.push(if is_front_circle(cn) { "front" } else { "back" }.into()); }
            if let Some(k) = column_of(c.owner, cn) { v.push(format!("c:{}", k)); }
        }
        if c.attached.iter().any(|a| a.0 == "gauge") { v.push("equip gauge".into()); }
        v
    }

    fn pay_parts(&mut self, pidx: usize, card_uid: u64, cost: &crate::cards::Cost) -> Result<(), EngineStop> {
        // nothing is paid unless everything can be
        if !self.can_pay(pidx, card_uid, cost) {
            return Ok(());
        }
        self.paid.clear();
        self.paid_as.clear();
        if !cost.or.is_empty() {
            let mut first = cost.clone();
            let mut ways = std::mem::take(&mut first.or);
            ways.insert(0, first);
            ways.retain(|w| self.can_pay(pidx, card_uid, w));
            let labels: Vec<String> = ways.iter().map(|w| w.display_text()).collect();
            let i = if ways.len() > 1 { self.choose_text(pidx, "Choose how to pay", &labels, Some(card_uid))? } else { 0 };
            return match ways.get(i) { Some(w) => self.pay_cost(pidx, card_uid, &w.clone()), None => Ok(()) };
        }
        // "on the top or bottom of your deck"
        if let Some(mut ways) = super::payment::ways(cost) {
            ways.retain(|w| self.can_pay(pidx, card_uid, &w.1));
            let labels: Vec<String> = ways.iter().map(|w| w.0.clone()).collect();
            let i = if ways.len() > 1 { self.choose_text(pidx, "Choose how to pay", &labels, Some(card_uid))? } else { 0 };
            return match ways.get(i) { Some(w) => self.pay_parts(pidx, card_uid, &w.1), None => Ok(()) };
        }
        // all parts are paid at the same time (11.7.1): the cards for each are chosen before any of them moves
        let mut chosen = self.choose_payment(pidx, card_uid, cost)?.into_iter();
        let mut next = || chosen.next().unwrap_or_default();
        let (blast, gauge, soul, discard, retire) = (next(), next(), next(), next(), next());
        if cost.cb > 0 {
            for u in blast {
                if let Some(c) = self.cards.get_mut(&u) { c.face_up = false; }
            }
            let pname = self.players[pidx].name.clone();
            self.log(format!("{} Counter-Blasts {}.", pname, cost.cb));
            self.emit(EventData { name: "counter_blast".into(), card: Some(card_uid), player: Some(pidx), ..Default::default() });
        }
        for u in gauge { self.move_card(u, "drop", None, Some(true), false, false, false); }
        if cost.sb > 0 {
            for &u in &soul { self.move_card(u, "drop", None, Some(true), false, false, false); }
            self.paid.push(("paid: blast", soul));
            self.note_amount("soul-blast", card_uid, "", "", cost.sb as i64);
            if cost.sb >= 4 {
                self.note_past("soul-blast 4", card_uid, "", "");
                self.emit(EventData { name: "soul_blast4".into(), card: Some(card_uid), player: Some(pidx), ..Default::default() });
            }
            let pname = self.players[pidx].name.clone();
            self.log(format!("{} Soul-Blasts {}.", pname, cost.sb));
        }
        if cost.eb > 0 {
            self.players[pidx].energy = self.players[pidx].energy.saturating_sub(cost.eb);
            self.note_past("energy", card_uid, "", &cost.eb.to_string());
            let pname = self.players[pidx].name.clone();
            let en = self.players[pidx].energy;
            self.log(format!("{} pays [Energy-Blast {}]: spends {} energy from the Energy Generator ({} left).", pname, cost.eb, cost.eb, en));
        }
        if cost.discard > 0 {
            for &u in &discard { self.discard_card(u); }
            self.paid.push(("paid: discard", discard));
        }
        if cost.retire > 0 {
            for &u in &retire { self.retire_unit(u); }
            self.paid.push(("paid: retire", retire));
        }
        for (e, picked) in cost.extra.iter().zip(chosen) {
            e.pay(self, pidx, card_uid, picked)?;
        }
        // the unit itself goes last: the other parts were counted without it
        if cost.rest { self.set_rest(card_uid, true); self.emit(EventData { name: "rested".into(), card: Some(card_uid), ..Default::default() }); }
        if cost.soul_self { self.move_card(card_uid, "soul", None, Some(true), false, false, false); }
        if cost.retire_self { self.retire_unit(card_uid); }
        Ok(())
    }

    /// The other grades a card may count for while it is given for something of `src`: "it may be
    /// discarded as a grade 3".
    pub fn pays_as(&self, uid: u64, from: crate::cards::effects::Zone, to: crate::cards::effects::Dest, src: u64) -> Vec<i32> {
        use crate::cards::types::{Payee, SelfWhat};
        let Some(c) = self.cards.get(&uid) else { return Vec::new(); };
        let asks = |by: Payee| match by { Payee::Any => true, Payee::Vanguard => self.zone_of(src) == "VC", Payee::GUnit => self.cards.get(&src).is_some_and(|s| s.def.card_type == CardType::G) };
        let here = |f: crate::cards::effects::Zone, t: Option<crate::cards::effects::Dest>| f == from && t.is_none_or(|t| t == to);
        let mut v = Vec::new();
        for r in self.self_rules(uid) { if let SelfWhat::PaysAs { from, to, by, grades } = r { if here(*from, *to) && asks(*by) { v.extend(grades); } } }
        for r in self.self_rules(src) { if let SelfWhat::TakesAs { from, to, cards, grades } = r { if here(*from, *to) && cards.matches(self, src, uid) { v.extend(grades); } } }
        if here(crate::cards::effects::Zone::Hand, Some(crate::cards::effects::Dest::Drop)) { v.extend(self.side_number(c.owner, "@discard_as").map(|n| n as i32)); }
        v
    }
    /// The same for a card that has just paid, for effects that ask what was given.
    pub fn paid_grades(&self, verb: &str, uid: u64) -> &[i32] {
        if verb.starts_with("paid") { self.paid_as.iter().find(|x| x.0 == uid).map_or(&[], |x| &x.1) } else { &[] }
    }

    /// How many cards this one is worth when `src` asks for it as a cost.
    pub fn worth(&self, uid: u64, how: &str, src: u64) -> usize {
        self.self_rules(uid).into_iter().filter_map(|r| match r {
            crate::cards::types::SelfWhat::Counts { how: h, n, vg, by } if *h == how && (!vg || self.zone_of(src) == "VC") && by.as_ref().is_none_or(|f| f.matches(self, uid, src)) => Some(*n),
            _ => None,
        }).max().unwrap_or(1)
    }

    /// Choose cards for a cost of `n`; a card may be worth more than one.
    pub fn choose_worth(&mut self, pidx: usize, prompt: &str, list: &[u64], n: usize, how: &str, src: u64) -> Result<Vec<u64>, EngineStop> {
        let mut left = list.to_vec();
        let mut out: Vec<u64> = Vec::new();
        let mut need = n;
        while need > 0 && !left.is_empty() {
            let mut w: Vec<usize> = left.iter().map(|&u| self.worth(u, how, src)).collect();
            w.sort_by(|a, b| b.cmp(a));
            let mut sum = 0;
            let least = w.iter().take_while(|x| { let go = sum < need; sum += **x; go }).count();
            let got = self.choose_cards(pidx, prompt, &left, least, need.min(left.len()))?;
            if got.is_empty() { break; }
            need = need.saturating_sub(got.iter().map(|&u| self.worth(u, how, src)).sum());
            left.retain(|u| !got.contains(u));
            out.extend(got);
        }
        Ok(out)
    }

    /// Stand or rest a unit; both vanguards of a Legion turn together.
    pub fn set_rest(&mut self, uid: u64, rest: bool) {
        let both = if self.in_legion(uid) { self.units_in(self.cards[&uid].owner, "VC") } else { vec![uid] };
        for u in both {
            if let Some(c) = self.cards.get_mut(&u) {
                if c.zone == "field" || c.zone == "order" { c.rest = rest; }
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

    /// Face-down damage a Counter-Charge may turn: a few cards cannot be turned up by abilities.
    pub fn can_flip_up(&self, pidx: usize) -> Vec<u64> {
        self.players[pidx].damage.iter().copied().filter(|u| self.cards.get(u).is_some_and(|c| !c.face_up && !c.def.rules.no_flip)).collect()
    }

    pub fn discard_card(&mut self, uid: u64) {
        self.discard_for(uid, "cost", None);
    }

    /// `why`: "ride", "stride", "gguard" or "cost" - some abilities ask.
    /// `whom`: the card ridden with it.
    pub fn discard_for(&mut self, uid: u64, why: &str, whom: Option<u64>) {
        self.move_card(uid, "drop", None, Some(true), false, false, false);
        self.emit(EventData { name: "discarded".into(), card: Some(uid), by: Some(why.into()), by_uid: whom, from: Some("hand".into()), ..Default::default() });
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

    /// Trigger units (without heal and over) and other cards for a D-Seek Mate.
    pub fn d_legion_cards(&self, pidx: usize) -> (Vec<u64>, Vec<u64>) {
        let t = |u: &u64| self.cards[u].def.trigger;
        let d = &self.players[pidx].drop;
        (d.iter().copied().filter(|u| t(u).is_some_and(|x| !matches!(x, crate::cards::TriggerType::Heal | crate::cards::TriggerType::Over))).collect(), d.iter().copied().filter(|u| t(u).is_none()).collect())
    }

    /// Return four cards from the drop zone, search for the mate and Legion.
    pub fn seek_mate(&mut self, pidx: usize, uid: u64, mate: &crate::cards::effects::CardFilter, d: bool) -> Result<(), EngineStop> {
        if !self.can_legion(pidx, uid).is_empty() { return Ok(()); }
        let back = if d {
            let (trig, other) = self.d_legion_cards(pidx);
            if other.len() + trig.len().min(2) < 4 { return Ok(()); }
            let mut t = self.choose_cards(pidx, "D-Legion: choose up to two trigger units to return to your deck", &trig, 4usize.saturating_sub(other.len()), trig.len().min(2))?;
            let n = 4 - t.len();
            t.extend(self.choose_cards(pidx, "D-Legion: choose cards other than trigger units to return to your deck", &other, n, n)?);
            t
        } else {
            let drop = self.players[pidx].drop.clone();
            self.choose_cards(pidx, "Legion: choose four cards from your drop zone to return to your deck", &drop, 4, 4)?
        };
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
        if open { circles = self.open_circles(pidx); if back { circles.retain(|c| !is_front_circle(c)); } }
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
    /// The player who uses a unit: a dominated one is used by the opponent of its owner.
    pub fn master(&self, uid: u64) -> usize {
        let owner = self.cards.get(&uid).map(|c| c.owner).unwrap_or(0);
        if self.is_dominated(uid) { 1 - owner } else { owner }
    }
    pub fn is_dominated(&self, uid: u64) -> bool { self.cards.get(&uid).is_some_and(|c| c.mods.iter().any(|m| m.mods.flags.iter().any(|f| f == "dominated"))) }

    pub fn run_delayed(&mut self, battle: bool) {
        let (now, later) = std::mem::take(&mut self.delayed).into_iter().partition(|d| d.battle == battle);
        self.delayed = later;
        for d in now {
            let mut env = crate::cards::effects::Env { sel: d.sel, done: d.done, did: true, ..Default::default() };
            crate::cards::effects::run(self, d.me, d.src, &d.ev, &mut env, &d.steps);
        }
    }

    pub fn retire_unit(&mut self, uid: u64) {
        let Some((zone, name)) = self.cards.get(&uid).map(|c| (c.zone.clone(), c.def.name.clone())) else { return; };
        if zone != "field" { return; }
        let cradled = self.has_flag(uid, "cradle").then(|| (1 - self.cards[&uid].owner, self.cards[&uid].def.grade));
        let (from, was) = (self.zone_tag(uid), self.traces(uid));
        self.move_card(uid, "drop", None, Some(true), false, false, false);
        self.log(format!("  {} is retired.", name));
        self.emit(EventData { name: "retired".into(), card: Some(uid), from: Some(from), was, ..Default::default() });
        if let Some((p, grade)) = cradled { let _ = self.cradle_search(p, grade); }
    }

    pub fn emit(&mut self, mut ev: EventData) {
        // a cost is part of the ability, but not of its effect
        if ev.cost.is_none() && ev.cause.is_none() { if self.paying.is_some() { ev.cost = self.paying; } else { ev.cause = self.acting; } }
        if !self.how.is_empty() { ev.was.push(self.how.to_string()); }
        self.sync_grants();
        if let Some(u) = ev.card {
            let owner = self.cards.get(&u).map(|c| c.owner).unwrap_or(0);
            let doer = ev.cause.or(ev.cost).and_then(|c| self.cards.get(&c)).map(|c| c.owner).unwrap_or(owner);
            match ev.name.as_str() {
                "placed" if { let turn = self.turn as u32; if let Some(c) = self.cards.get_mut(&u) { c.came = Some((turn, ev.from.clone().unwrap_or_default(), ev.cause)); } false } => {}
                "placed" if ev.by.as_deref() != Some("ride") && matches!(self.zone_of(u), "RC" | "GC") => self.players[owner].turn_log.push(("called", u)),
                "stood" | "placed" if ev.cause.is_none() => {}
                "hit" if ev.by.as_deref() == Some("anyway") => {}
                "retired" => self.players[doer].turn_log.push(("retired", u)),
                "discarded" => self.players[owner].turn_log.push(("discarded", u)),
                "locked" => self.players[doer].turn_log.push(("locked", u)),
                _ => {}
            }
        }
        if let Some(u) = ev.card {
            let what = match ev.name.as_str() { "hit" if ev.by.as_deref() == Some("anyway") => "", "retired" => "retired", "revealed" => "revealed", "attack" => "attack", "hit" => "hit", "intercept" => "intercept", "stood" => "stood", "legion" => "legion", "locked" => "locked", "attacked" => "attacked", "boost" => "boost", "boosted" => "boosted", "operated" => "operated", "sung" => "sung", "unlocked" => "unlocked", "ride" => "rode", "persona_ride" => "persona rode", _ => "" };
            let at = if matches!(what, "attack" | "attacked" | "boost" | "boosted" | "stood" | "hit") { self.zone_tag(u) } else { String::new() };
            if !what.is_empty() {
                let to = if what == "attack" && self.has_flag(u, "dominated") { "dominated" } else { ev.by.as_deref().unwrap_or("") };
                let n = if what == "attack" { self.power_of(u, false) } else { 0 };
                self.note_amount(what, u, &at, to, n);
            }
        }
        // "effects activate even if the attack did not hit"
        let as_if = ev.name == "hit" && ev.by.as_deref() == Some("anyway");
        if !self.hears.contains(&ev.name) { return; }
        // "your opponent's intercept does not activate AUTO abilities"
        if ev.name == "intercept" && ev.card.and_then(|u| self.cards.get(&u)).is_some_and(|c| self.side_flag(1 - c.owner, "@mute_intercept")) { return; }
        let mut found = Vec::new();
        // no unit is placed when a Music order is put on its circle: only the card itself speaks of that
        let own = ev.name == "placed" && ev.card.is_some_and(|u| self.zone_of(u) == "music");
        for p in 0..2 {
            if ev.name == "placed" && self.mute_calls == Some(p) { continue; }
            let mut scan = self.units_in(p, "field");
            scan.extend(self.players[p].gc.iter().copied());
            for z in ["hand", "soul", "drop", "damage", "gzone", "order", "crest", "music", "trigger", "bind", "locked", "attached", "gauge", "ridedeck"] {
                if let Some(vec) = self.players[p].zone_vec(z) {
                    scan.extend(vec.iter().copied());
                }
            }
            for uid in scan {
                if (as_if || own) && ev.card != Some(uid) { continue; }
                let Some(c) = self.cards.get(&uid) else { continue; };
                if c.flags.contains("deleted") { continue; }
                for (ai, ab) in c.def.abilities.iter().enumerate() {
                    if ab.kind != AbilityKind::Auto { continue; }
                    if !ab.on.as_deref().is_some_and(|o| o.split('|').any(|n| n == ev.name)) { continue; }
                    if ab.once && c.used.contains(&ai) { continue; }
                    // a unit that left the field still sees its own departure
                    let left = ev.name == "put" && ev.card == Some(uid) && ab.zones.iter().any(|z| Some(z.as_str()) == ev.from.as_deref());
                    let zone_ok = if ev.name == "covered" { ev.over.as_ref().is_some_and(|o| o.uid == uid) } else { left || self.ability_zone_ok(uid, ab) || (ev.name == "rode_upon" && ev.card == Some(uid)) };
                    if !zone_ok { continue; }
                    let self_ok = ab.any || ev.selfless || ev.card.is_none() || ev.card == Some(uid);
                    if !self_ok { continue; }
                    if ab.filter.as_ref().is_some_and(|f| !f(&AbilityCtx::readonly(self, uid, ev.clone()))) { continue; }
                    if self.hears.contains("cont:lose_auto") && ab.granted.is_none() && self.has_flag(uid, "lose_auto") { continue; }
                    // "if" conditions and costs are checked when it resolves
                    let given = ab.granted.is_some().then(|| Box::new(ab.clone()));
                    found.push(PendingAbility { card_uid: uid, ab_idx: ai, player: self.master(uid), ev: ev.clone(), given });
                }
            }
        }
        for (uid, ab) in self.parting.iter().filter(|x| Some(x.0) == ev.card) {
            let uid = *uid;
            let Some(c) = self.cards.get(&uid) else { continue; };
            if !ab.on.as_deref().is_some_and(|o| o.split('|').any(|n| n == ev.name)) { continue; }
            let there = if c.zone == GONE { matches!(ev.name.as_str(), "retired" | "put") } else { self.ability_zone_ok(uid, ab) };
            if !there && !(ev.name == "put" && ab.zones.iter().any(|z| Some(z.as_str()) == ev.from.as_deref())) { continue; }
            if ab.filter.as_ref().is_some_and(|f| !f(&AbilityCtx::readonly(self, uid, ev.clone()))) { continue; }
            found.push(PendingAbility { card_uid: uid, ab_idx: usize::MAX, player: self.master(uid), ev: ev.clone(), given: Some(Box::new(ab.clone())) });
        }
        self.pending.extend(found);
    }

    /// Test help: add cards to the list of this match.
    #[cfg(test)]
    pub fn cards_db(&mut self) -> &mut BTreeMap<String, CardDef> { &mut Arc::make_mut(&mut self.db).cards }

    /// Test help: a number for everything on the table that an effect can change (the order of
    /// the decks apart, as every shuffle changes that).
    #[cfg(test)]
    pub fn look(&self) -> (u64, u64) {
        use std::hash::{Hash, Hasher};
        // only the training room asks what an effect changed
        if !crate::cards::effects::tally::ON.with(|o| o.get()) { return (0, 0); }
        let (mut h, mut decks) = (std::collections::hash_map::DefaultHasher::new(), std::collections::hash_map::DefaultHasher::new());
        for p in &self.players {
            for z in [&p.hand, &p.drop, &p.damage, &p.soul, &p.ridedeck, &p.gzone, &p.trigger, &p.order, &p.removed, &p.bind, &p.crest, &p.gc, &p.hearts, &p.locked, &p.music, &p.attached, &p.prison, &p.gauge, &p.memory] { z.len().hash(&mut h); let mut z = z.clone(); z.sort(); z.hash(&mut h); }
            p.deck.hash(&mut decks);
            let mut did: Vec<_> = p.did.iter().collect();
            did.sort();
            format!("{} {:?} {:?} {:?} {:?} {} {:?} {} {} {:?} {:?} {} {} {}", p.deck.len(), p.marks, p.status, p.mate, p.circles, p.markers.iter().map(|(c, m)| format!("{c}{}", m.len())).collect::<String>(), p.circle_list, p.energy, p.order_limit, p.order_bonus, did, p.fight_used.len(), p.no_ride.len(), p.persona_ride).hash(&mut h);
            format!("{:?}", p.alchemagic_less).hash(&mut h);
        }
        let mut all: Vec<&CardInstance> = self.cards.values().collect();
        all.sort_by_key(|c| c.uid);
        for c in all { (c.uid, &c.zone, &c.circle, c.face_up, c.rest, c.mods.len(), c.flags.len(), &c.attached, c.def.abilities.len()).hash(&mut h); }
        self.delayed.len().hash(&mut h);
        self.forced.len().hash(&mut h);
        self.pending.len().hash(&mut h);
        if let Some(b) = &self.battle { (b.attacker, &b.targets, b.booster, b.guard_min, b.guard_ban.len(), b.guard_grade_limit, b.no_sentinels, b.no_intercept).hash(&mut h); format!("{:?}", b.no_hit.len()).hash(&mut h); }
        (h.finish(), decks.finish())
    }

    /// Test help: the turn is at this phase, and the player who acts there is asked what to do.
    #[cfg(test)]
    pub fn at_phase(&mut self, phase: &'static str) {
        self.phase = phase.into();
        self.play_timing = match phase { "main" => Some((self.turn_player, phase)), "guard" => Some((1 - self.turn_player, phase)), _ => None };
    }

    /// Test help: every unit on a circle is really there, once.
    #[cfg(test)]
    fn check_places(&self) {
        for (i, p) in self.players.iter().enumerate() {
            for (cn, u) in &p.circles {
                let c = &self.cards[u];
                if c.zone != "field" || c.circle.as_deref() != Some(cn) || p.circles.values().filter(|x| *x == u).count() != 1 {
                    panic!("P{} {} holds {} which is in {} {:?}; log: {:#?}", i, cn, c.def.name, c.zone, c.circle, self.log_lines.iter().rev().take(8).collect::<Vec<_>>());
                }
            }
        }
        for c in self.cards.values() {
            if c.zone == "field" && c.circle.as_deref() != Some("GC") && !self.players.iter().any(|p| p.hearts.contains(&c.uid) || p.circles.values().any(|u| *u == c.uid) || p.mate == Some(c.uid)) {
                panic!("{} is on no circle ({:?}); log: {:#?}", c.def.name, c.circle, self.log_lines.iter().rev().take(8).collect::<Vec<_>>());
            }
        }
    }

    /// Remember which events any card in the fight waits for.
    pub fn hear(&mut self, abs: &[AbilityDef]) {
        for a in abs {
            if !a.gives.is_empty() { self.hears.insert("gives".into()); }
            if a.kind != AbilityKind::Cont { continue; }
            for z in FAR_ZONES { if a.zones.iter().any(|x| x == z) && !self.far.contains(z) { self.far.push(z); } }
            match (&a.can_flag, &mut self.can_give) {
                (Some(v), Some(all)) => for f in v { if !all.contains(f) { all.insert(f.clone()); } },
                _ => self.can_give = None,
            }
        }
        for a in abs { for n in a.on.iter().flat_map(|o| o.split('|')) { if !self.hears.contains(n) { self.hears.insert(n.to_string()); } } }
    }

    /// Carries something out. A player who had the play timing gets it back when all of it is done
    /// (11.6.2.2.1); until then nothing else can be started.
    pub fn busy<T>(&mut self, what: impl FnOnce(&mut Self) -> T) -> T {
        let had = self.play_timing.take();
        let out = what(self);
        self.play_timing = had;
        out
    }

    pub fn check_timing(&mut self) -> Result<(), EngineStop> { self.busy(Self::settle_all) }

    /// Rule actions and [AUTO] abilities, until none is left (11.6.1).
    fn settle_all(&mut self) -> Result<(), EngineStop> {
        for _ in 0..400 {
            #[cfg(test)]
            if self.mind.dream.is_none() { self.check_places(); }
            for m in std::mem::take(&mut self.moves) {
                let mine = self.cards.get(&m.uid).map(|c| c.owner);
                self.emit(EventData { name: "put".into(), card: Some(m.uid), from: Some(m.from), by: Some(m.to), player: mine, cause: m.cause, cost: m.cost, was: m.was, ..Default::default() });
            }
            self.parting.clear();
            if self.rule_actions()? {
                continue;
            }
            let mut resolved = false;
            for pidx in [self.turn_player, 1 - self.turn_player] {
                let idxs: Vec<usize> = self
                    .pending
                    .iter()
                    .enumerate()
                    .filter(|(_, x)| x.player == pidx && x.unmet(self).is_empty())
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
                                        let ab_t = e.ability(self).map(|a| a.0.text.clone()).unwrap_or_default();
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
            if !resolved && self.pending.is_empty() && !self.forced.is_empty() && (self.battle.is_none() || self.phase == "close") {
                let (p, u, at) = self.forced.remove(0);
                self.forced_battle(p, u, at)?;
                continue;
            }
            if !resolved {
                // whatever is left cannot meet its condition or cost: its chance passes
                let mut told = Vec::new();
                for x in std::mem::take(&mut self.pending) {
                    let why = x.unmet(self);
                    // both players read this: nothing about cards only one of them can see
                    let Some(c) = self.cards.get(&x.card_uid).filter(|c| c.face_up && c.zone != "hand") else { continue; };
                    let line = format!("  ({}'s ability does not activate: {})", c.def.name, why.join("; "));
                    if !why.is_empty() && !told.contains(&line) { self.log(line.clone()); told.push(line); }
                }
                return Ok(());
            }
        }
        Ok(())
    }

    /// An [AUTO] is being carried out from the question whether to use it on: the player can use
    /// nothing else in the meantime.
    fn resolve_pending(&mut self, entry: PendingAbility) -> Result<(), EngineStop> {
        let was = self.kind_now.replace(AbilityKind::Auto);
        self.carry_out(entry)?;
        self.kind_now = was;
        Ok(())
    }

    fn carry_out(&mut self, entry: PendingAbility) -> Result<(), EngineStop> {
        let Some((name, owner, circle)) = self.cards.get(&entry.card_uid).map(|c| (c.def.name.clone(), c.owner, c.circle.clone())) else { return Ok(()); };
        let Some((ab, at)) = entry.ability(self).map(|(a, i)| (a.clone(), i)) else { return Ok(()); };
        if !entry.unmet(self).is_empty() { return Ok(()); }
        let use_up = |g: &mut Self| if let (true, Some(i), Some(c)) = (ab.once, at, g.cards.get_mut(&entry.card_uid)) { c.used.insert(i); };
        let (cheap, once) = match &ab.cost { Some(c) => { let (c, o) = self.cheaper(entry.card_uid, Some(ab.kind), c); (Some(c.bound(self, entry.player, entry.card_uid, &crate::cards::effects::Env::about(&entry.ev))), o) } None => (None, vec![]) };
        if let Some(ref cost) = cheap {
            let prompt = format!("Use {}'s ability?\nCost: {}\n{}", name, cost.display_text(), ab.text);
            if !self.ask_yesno(entry.player, &prompt, Some(entry.card_uid))? {
                return Ok(());
            }
            use_up(self);
            if let Some(k) = watcher::limit_key(&ab, entry.card_uid) { self.players[entry.player].fight_used.insert(k); }
            if ab.limit == Some("divine") { self.note_past("divine", entry.card_uid, "", ""); }
            self.pay_cost(entry.player, entry.card_uid, cost)?;
            self.used_discount(entry.card_uid, &once);
        } else if ab.optional || matches!(ab.limit, Some("fight" | "divine" | "unique")) {
            // 12.3.5: what can be used once in a fight may be saved for later
            let prompt = format!("Use {}'s ability?\n{}", name, ab.text);
            if !self.ask_yesno(entry.player, &prompt, Some(entry.card_uid))? {
                return Ok(());
            }
            use_up(self);
        } else {
            use_up(self);
        }

        if let Some(k) = watcher::limit_key(&ab, entry.card_uid) { self.players[entry.player].fight_used.insert(k); }
        self.log(format!("[AUTO] {}: {}", name, ab.text));
        self.players[entry.player].turn_log.push(("auto", entry.card_uid));
        self.push_anim(AnimEvent::EffectActivated { owner, circle, card_name: name });
        if let Some(AbilityEffect::Scripted(func)) = ab.effect {
            let was = self.kind_now.replace(ab.kind);
            #[cfg(test)]
            let before = self.look();
            func(&mut AbilityCtx::new(self, entry.card_uid, entry.ev));
            #[cfg(test)]
            crate::cards::effects::tally::did(self, entry.card_uid, &ab.text, ab.manual_note.is_some(), before);
            self.kind_now = was;
        }
        Ok(())
    }

    pub fn rule_actions(&mut self) -> Result<bool, EngineStop> {
        let mut lose: [Option<String>; 2] = [None, None];
        for i in 0..2 {
            let p = &self.players[i];
            let most = self.side_number(i, "@lose_at").unwrap_or(6).max(6) as usize;
            if p.damage.len() >= most {
                lose[i] = Some(format!("{} has {} damage!", p.name, most));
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

        self.sync_grants();
        let mut acted = false;
        for i in 0..2 {
            for u in std::mem::take(&mut self.players[i].loose_arms) {
                match self.vanguard(i) { Some(v) if self.can_arm(v, u) => self.attach(v, u, "arms"), _ => self.move_card(u, "drop", None, Some(true), false, false, false) }
                acted = true;
            }
            if self.turn_player == i {
                let best = || self.units_in(i, "RC").iter().map(|u| self.power_of(*u, true)).max().unwrap_or(0);
                for u in self.units_in(i, "field") {
                    let Some(n) = self.cards[&u].def.rules.success else { continue; };
                    if self.has_flag(u, "successful") || best() < n { continue; }
                    self.set_state(u, "successful", Duration::Turn);
                    self.emit(EventData { name: "became".into(), card: Some(u), by: Some("successful".into()), ..Default::default() });
                    acted = true;
                    break;
                }
            }
            if !self.in_trigger_check && !self.players[i].trigger.is_empty() {
                let ts = self.players[i].trigger.clone();
                for u in ts { self.move_card(u, "drop", None, Some(true), false, false, false); }
                acted = true;
            }
            // with no unit under attack there is nothing to guard (13.4.1)
            if !self.players[i].gc.is_empty() && !self.battle.as_ref().is_some_and(|b| b.targets.iter().any(|u| self.in_battle(*u))) {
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
        // alone at the table, or watching the bots, nobody has lost
        let both = matches!(self.mode, GameMode::Solo | GameMode::BotVsBot);
        self.push_anim(AnimEvent::Banner {
            title: match winner {
                Some(0) if !both => "VICTORY!".into(),
                Some(w) => format!("{} WINS!", self.players[w].name.to_uppercase()),
                None => "DRAW GAME".into(),
            },
            subtitle: reason,
            color: match winner {
                Some(w) if w == 0 || both => [255, 215, 70],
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

    /// Circles for a marker: the unit there stays, it is only named.
    pub fn marker_items(&self, pidx: usize, circles: &[String]) -> Vec<DecisionOption> {
        let mut v = self.circle_items(pidx, circles);
        for o in &mut v {
            if let Some(n) = o.detail.strip_prefix("replace ").map(String::from) { o.label = o.label.replacen(&o.detail, &n, 1); o.detail = n; }
        }
        v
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
        if self.mind.dream.is_some() { return bot::think::dream(self, &req); }
        let (pick, circle) = self.answer_to(&mut req)?;
        // (after something was done by hand the way here cannot be gone again)
        if pick == [usize::MAX] { self.mind.trail = None; } else { self.leave_trail(&req, &pick, &circle); }
        Ok((pick, circle))
    }

    fn answer_to(&mut self, req: &mut DecisionRequest) -> Result<(Vec<usize>, Option<String>), EngineStop> {
        let is_bot = self.is_bot(req.player);
        if is_bot {
            self.flush(None);
            if self.ui_gone { return Err(EngineStop::Quit); }
            let begun = std::time::Instant::now();
            let ans = bot::decide(self, req);
            if self.tx.is_some() {
                // a player has to be able to follow
                std::thread::sleep(std::time::Duration::from_millis(crate::engine::bot_delay_ms()).saturating_sub(begun.elapsed()));
                // the player may give up or do something by hand while the bot thinks
                while let Some(ans) = self.rx.as_ref().and_then(|rx| match rx.try_recv() {
                    Ok(a) => Some(a),
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => Some(DecisionAnswer::Quit),
                    Err(std::sync::mpsc::TryRecvError::Empty) => None,
                }) {
                    if let Some(stop) = self.stop_for(&ans) { return Err(stop); }
                    if let DecisionAnswer::ManualFor(seat, cmd) = ans { self.by_hand.push((seat, cmd)); }
                }
                // only between two plays, so nothing the bot is choosing from moves away
                if req.kind == DecisionKind::Action && self.do_by_hand() { return Ok((vec![usize::MAX], None)); }
            }
            if let DecisionAnswer::Indices { indices, circle, .. } = ans {
                return Ok((indices, circle));
            }
        }

        if self.rx.is_none() {
            // Headless test mode fallback
            let ans = bot::decide(self, req);
            if let DecisionAnswer::Indices { indices, circle, .. } = ans {
                return Ok((indices, circle));
            }
        }

        // what was done by hand while the bot was choosing
        if self.do_by_hand() {
            if self.over || self.ui_gone { return Err(EngineStop::Quit); }
            if req.kind == DecisionKind::Action { return Ok((vec![usize::MAX], None)); }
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
            if let Some(stop) = self.stop_for(&ans) { return Err(stop); }
            let ans = if let DecisionAnswer::Manual(cmd) = ans { DecisionAnswer::ManualFor(req.player, cmd) } else { ans };
            match ans {
                DecisionAnswer::ManualFor(seat, cmd) => {
                    self.apply_manual(seat, cmd);
                    self.mind.trail = None;
                    if req.kind == DecisionKind::Action {
                        return Ok((vec![usize::MAX], None)); // signal refresh
                    }
                    // looking through the deck asks too, and the match may have ended there
                    if self.over || self.ui_gone { return Err(EngineStop::Quit); }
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
                _ => {}
            }
        }
    }

    /// Does this answer end the match? Someone gives up or is gone, or the window is closed.
    fn stop_for(&mut self, ans: &DecisionAnswer) -> Option<EngineStop> {
        let (seat, did) = match ans {
            DecisionAnswer::Quit => {
                self.ui_gone = true;
                return Some(EngineStop::Quit);
            }
            DecisionAnswer::Concede(seat) => (*seat, "concedes"),
            DecisionAnswer::Left(seat) => (*seat, "has left the match"),
            _ => return None,
        };
        let (name, winner) = (self.players[seat].name.clone(), self.players[1 - seat].name.clone());
        self.finish_game(Some(1 - seat), format!("{} {}. {} wins!", name, did, winner));
        Some(EngineStop::GameOver)
    }

    /// Do what was clicked in the "By hand" window while the bot was choosing.
    fn do_by_hand(&mut self) -> bool {
        let cmds = std::mem::take(&mut self.by_hand);
        let any = !cmds.is_empty() && self.mode != GameMode::BotVsBot;
        for (seat, cmd) in cmds {
            if any && !self.over && !self.ui_gone { self.apply_manual(seat, cmd); self.mind.trail = None; }
        }
        any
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
                let mut o = DecisionOption::simple("select", if self.mind.dream.is_some() { String::new() } else { self.describe(uid) });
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
                let target = self.open_circles(pidx).first().or_else(|| circles.first()).cloned();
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
                self.move_card(uid, &z, None, Some(z != "deck"), z == "deck", false, false);
                self.log(format!("[Manual] {} moved card to {}.", pname, z));
            }
        }
    }

    fn card_snap(&self, uid: u64) -> Option<CardSnap> {
        let c = self.cards.get(&uid)?;
        let (is_atk, is_boost, is_tgt) = match self.battle {
            Some(ref b) => (b.attacker == uid && self.in_battle(uid), self.booster() == Some(uid), b.targets.contains(&uid) && self.in_battle(uid)),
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
            notes: self.unit_notes(uid),
            under: c.attached.iter().filter_map(|a| self.card_snap(a.1)).collect(),
        })
    }

    /// What has happened to a unit, in a few words for its label.
    fn unit_notes(&self, uid: u64) -> Vec<String> {
        let c = &self.cards[&uid];
        let mut v = Vec::new();
        if c.zone == "locked" { v.push(if c.flags.contains("omega") { "OMEGA LOCK" } else { "LOCKED" }.to_string()); }
        if c.zone == "music" { v.push("MUSIC".into()); }
        if c.zone != "field" { return v; }
        let count = |k: &str| c.attached.iter().filter(|a| a.0 == k).count();
        match count("dress") { 0 => {} 1 => v.push("OVERDRESS".into()), n => v.push(format!("XOVERDRESS {}", n)) }
        if count("arms") > 0 { v.push("ARMED".into()); }
        if count("gauge") > 0 { v.push(format!("GAUGE {}", count("gauge"))); }
        for (flag, word) in [("deleted", "DELETED"), ("harmony", "HARMONY"), ("friends", "FRIENDS"), ("no_attack", "CAN'T ATTACK"), ("mental pollution", "MENTAL POLLUTION"), ("no_stand", "WON'T STAND")] {
            if self.has_flag(uid, flag) { v.push(word.into()); }
        }
        v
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
        // a Music order is seen on its circle, sideways (17.4.2.1)
        for mut s in p.music.iter().filter_map(|&u| self.card_snap(u)) {
            (s.zone, s.rest) = ("field".into(), true);
            if let Some(k) = s.circle.clone() { circles.entry(k).or_insert(s); }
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
            locked: p.locked.iter().filter_map(|&u| self.card_snap(u)).filter_map(|s| Some((s.circle.clone()?, s))).collect(),
            marks: p.marks.clone(),
            other_zones: [("Order Zone", &p.order), ("Bind Zone", &p.bind), ("Gauge", &p.gauge), ("Prison", &p.prison), ("Memory", &p.memory), ("Removed", &p.removed)]
                .into_iter().filter(|z| !z.1.is_empty()).map(|(n, z)| (n.to_string(), map_vec(z))).collect(),
            status: p.status.keys().filter(|k| !k.contains(':')).cloned().chain(Some(self.world(idx).to_string())).filter(|s| !s.is_empty()).collect(),
            energy: p.energy,
            energy_max: p.energy_max,
            gb_count: self.gb_count(idx),
            persona_ride: p.persona_ride,
        }
    }

    pub fn snapshot(&self) -> EngineSnapshot {
        let battle = self.battle.as_ref().and_then(|b| {
            let t_uid = self.main_target()?;
            let atk_c = self.cards.get(&b.attacker)?;
            let tgt_c = self.cards.get(&t_uid)?;
            let booster = self.booster();
            let (b_name, b_pw) = match booster.and_then(|u| self.cards.get(&u)) {
                Some(bc) => (Some(bc.def.name.clone()), self.power_of(bc.uid, true)),
                None => (None, 0),
            };
            let mut g_break = Vec::new();
            for &g_uid in self.players.iter().flat_map(|p| &p.gc) {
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
                booster_uid: booster,
                booster_name: b_name,
                booster_power: b_pw,
                target_uid: t_uid,
                target_name: tgt_c.def.name.clone(),
                target_circle: tgt_c.circle.clone(),
                target_power: self.power_of(t_uid, false),
                guard_shield: self.guard_shield_for(t_uid),
                no_hit: b.cannot_be_hit(t_uid) || !self.in_battle(t_uid) || !self.in_battle(b.attacker),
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
