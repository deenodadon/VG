//! What card text means to the engine: card filters, conditions, costs and
//! effect steps, plus the code that checks and performs them.
//! `textparse` turns printed text into these.
use crate::cards::types::*;
use crate::engine::state::{is_front_circle, Delayed, EventData, GameState};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Side { Me, Opp }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Zone {
    #[default]
    Field,
    VC,
    RC,
    GC,
    Hand,
    Drop,
    Soul,
    Damage,
    Bind,
    GZone,
    Order,
    RideDeck,
    Deck,
    Heart,
    Crest,
}

impl Zone {
    pub fn key(self) -> &'static str {
        match self {
            Zone::Hand => "hand",
            Zone::Drop => "drop",
            Zone::Soul => "soul",
            Zone::Damage => "damage",
            Zone::Bind => "bind",
            Zone::GZone => "gzone",
            Zone::Order => "order",
            Zone::RideDeck => "ridedeck",
            Zone::Deck => "deck",
            Zone::Heart => "hearts",
            Zone::Crest => "crest",
            Zone::GC => "gc",
            Zone::Field | Zone::VC | Zone::RC => "field",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Zone::Hand => "your hand",
            Zone::Drop => "your drop zone",
            Zone::Soul => "your soul",
            Zone::Damage => "your damage zone",
            Zone::Bind => "your bind zone",
            Zone::GZone => "your G zone",
            Zone::RideDeck => "your ride deck",
            Zone::Order => "your order zone",
            _ => "the field",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind { Unit, NormalUnit, TriggerUnit, Order, NormalOrder, SetOrder, Sentinel, GUnit, GGuardian }

/// "grade 2 or greater <Royal Paladin> with "Seeker" in its card name"
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CardFilter {
    pub names: Vec<String>,
    pub name_has: Vec<String>,
    pub groups: Vec<String>,
    /// `with "X" in its card name or <Y>`: either is enough
    pub name_or_group: bool,
    pub grade_min: Option<i32>,
    pub grade_max: Option<i32>,
    pub kind: Option<Kind>,
    pub trigger: Option<TriggerType>,
    pub other: bool,
    pub same_name_as_self: bool,
    pub front: Option<bool>,
    pub same_column: bool,
    pub circle: Option<String>,
    pub middle_column: bool,
    pub not_groups: Vec<String>,
    pub not_names: Vec<String>,
    pub not_sentinel: bool,
    pub same_name_as_vg: bool,
    pub other_name: bool,
    pub grade_le_vg: bool,
    pub booster: bool,
    pub in_legion: bool,
    pub one_clan: bool,
    /// compared with the cards chosen just before
    pub same_name_as_chosen: bool,
    pub same_grade_as_chosen: bool,
    pub rest: Option<bool>,
    pub face_up: Option<bool>,
    pub attacked: bool,
}

impl CardFilter {
    pub fn matches(&self, g: &GameState, src: u64, uid: u64) -> bool {
        let Some(c) = g.cards.get(&uid) else { return false; };
        let name = c.def.name.to_lowercase();
        let in_group = |x: &String| {
            c.def.rules.all_clans && !c.def.race.to_lowercase().contains(x.as_str()) && (c.def.race.is_empty() || KNOWN_CLANS.contains(&x.as_str()))
                || [&c.def.clan, &c.def.nation, &c.def.race]
                .iter()
                .any(|f| f.to_lowercase().split(['/', ',']).any(|p| p.trim() == x))
        };
        let called = |f: &dyn Fn(&str) -> bool| f(&name) || c.def.rules.aliases.iter().any(|a| f(a));
        if !self.names.is_empty() && !self.names.iter().any(|n| called(&|x| x == n)) { return false; }
        let has = self.name_has.iter().any(|n| called(&|x| x.contains(n.as_str())));
        if self.not_groups.iter().any(in_group) || self.not_names.iter().any(|n| called(&|x| x == n)) { return false; }
        if self.not_sentinel && c.def.sentinel { return false; }
        let grp = self.groups.iter().any(in_group);
        if self.name_or_group {
            if !has && !grp { return false; }
        } else if (!self.name_has.is_empty() && !has) || (!self.groups.is_empty() && !grp) {
            return false;
        }
        let grade = g.grade_of(uid);
        if self.grade_min.is_some_and(|m| grade < m) || self.grade_max.is_some_and(|m| grade > m) { return false; }
        if let Some(k) = self.kind {
            let ok = match k {
                Kind::Unit => c.def.is_unit(),
                Kind::NormalUnit => c.def.is_unit() && c.def.trigger.is_none() && c.def.card_type != CardType::G,
                Kind::TriggerUnit => c.def.trigger.is_some(),
                Kind::Order => c.def.is_order(),
                Kind::NormalOrder => c.def.is_order() && !matches!(c.def.subtype, Some(OrderSubtype::Blitz) | Some(OrderSubtype::Set)),
                Kind::SetOrder => c.def.subtype == Some(OrderSubtype::Set),
                Kind::Sentinel => c.def.sentinel,
                Kind::GUnit => c.def.card_type == CardType::G,
                Kind::GGuardian => c.def.gguardian,
            };
            if !ok { return false; }
        }
        if self.trigger.is_some() && c.def.trigger != self.trigger { return false; }
        if self.other && uid == src { return false; }
        let vg = g.vanguard(c.owner);
        if self.grade_le_vg && vg.is_none_or(|v| grade > g.grade_of(v)) { return false; }
        if self.same_name_as_vg && !g.units_in(c.owner, "VC").iter().any(|v| g.cards[v].def.name.to_lowercase() == name) { return false; }
        if self.other_name && g.cards.get(&src).is_some_and(|s| s.def.name.to_lowercase() == name) { return false; }
        if self.one_clan && (c.def.clan.is_empty() || c.def.clan.contains('/') || c.def.rules.all_clans) { return false; }
        if self.in_legion && !g.in_legion(uid) { return false; }
        if self.circle.is_some() && self.circle != c.circle { return false; }
        if self.middle_column && c.circle.as_deref().map(column) != Some(2) { return false; }
        if self.booster && !g.battle.as_ref().is_some_and(|b| b.booster == Some(uid)) { return false; }
        if self.same_name_as_self && g.cards.get(&src).map(|s| s.def.name.to_lowercase()) != Some(name) { return false; }
        if let Some(f) = self.front {
            if c.circle.as_deref().map(is_front_circle) != Some(f) { return false; }
        }
        if self.same_column {
            let mine = g.cards.get(&src).and_then(|s| s.circle.as_deref()).map(column);
            if mine.is_none() || c.circle.as_deref().map(column) != mine { return false; }
        }
        if self.rest.is_some_and(|r| r != c.rest) { return false; }
        if self.face_up.is_some_and(|f| f != c.face_up) { return false; }
        if self.attacked && !g.battle.as_ref().is_some_and(|b| b.targets.contains(&uid)) { return false; }
        true
    }

    /// Fill in "the same name as that card" once the card is known.
    fn bind(&self, g: &GameState, env: &Env) -> CardFilter {
        let mut f = self.clone();
        if f.same_name_as_chosen {
            f.names = env.sel.iter().filter_map(|u| g.cards.get(u)).map(|c| c.def.name.to_lowercase()).collect();
            if f.names.is_empty() { f.names.push("?".into()); }
        }
        if f.same_grade_as_chosen {
            let gr = env.sel.first().map(|u| g.grade_of(*u)).unwrap_or(-99);
            f.grade_min = Some(gr);
            f.grade_max = Some(gr);
        }
        f
    }

    /// short description for prompts
    pub fn describe(&self) -> String {
        let mut s = String::new();
        match (self.grade_min, self.grade_max) {
            (Some(a), Some(b)) if a == b => s.push_str(&format!("grade {} ", a)),
            (Some(a), _) => s.push_str(&format!("grade {}+ ", a)),
            (_, Some(b)) => s.push_str(&format!("grade {} or less ", b)),
            _ => {}
        }
        if !self.groups.is_empty() { s.push_str(&format!("<{}> ", titled(&self.groups, "> or <"))); }
        s.push_str(match self.kind {
            Some(Kind::Order) | Some(Kind::NormalOrder) | Some(Kind::SetOrder) => "order",
            Some(Kind::TriggerUnit) => "trigger unit",
            Some(Kind::NormalUnit) => "normal unit",
            Some(Kind::Sentinel) => "sentinel",
            _ => "card",
        });
        if !self.names.is_empty() { s.push_str(&format!(" \"{}\"", titled(&self.names, "\" or \""))); }
        if !self.name_has.is_empty() { s.push_str(&format!(" with \"{}\" in its name", titled(&self.name_has, "\" or \""))); }
        if self.same_name_as_vg { s.push_str(" with the same name as your vanguard"); }
        if self.same_name_as_self { s.push_str(" with the same name as this card"); }
        s
    }
}

/// names are compared in lower case; show them with capitals again
fn titled(names: &[String], sep: &str) -> String {
    let up = |w: &str| if matches!(w, "of" | "the" | "and" | "from" | "to" | "in" | "with") { w.to_string() } else { w.chars().take(1).flat_map(char::to_uppercase).chain(w.chars().skip(1)).collect::<String>() };
    names.iter().map(|n| n.split(' ').map(up).collect::<Vec<_>>().join(" ")).collect::<Vec<_>>().join(sep)
}

const KNOWN_CLANS: &[&str] = &[
    "royal paladin", "oracle think tank", "shadow paladin", "gold paladin", "angel feather", "genesis", "kagero", "nubatama", "tachikaze",
    "murakumo", "narukami", "nova grappler", "dimension police", "link joker", "etranger", "dark irregulars", "spike brothers", "pale moon",
    "gear chronicle", "granblue", "bermuda triangle", "aqua force", "megacolony", "great nature", "neo nectar",
];

fn column(c: &str) -> u8 {
    match c { "FL" | "BL" => 1, "VC" | "BC" => 2, "FR" | "BR" => 3, "A1" => 4, "A2" => 5, "A3" => 6, _ => 7 }
}

/// All cards a player has in a zone that match a filter.
pub fn list(g: &GameState, who: usize, zone: Zone, f: &CardFilter, src: u64) -> Vec<u64> {
    let all: Vec<u64> = match zone {
        Zone::Field => g.units_in(who, "field"),
        Zone::VC => g.units_in(who, "VC"),
        Zone::RC => g.units_in(who, "RC"),
        z => g.players[who].zone_vec(z.key()).cloned().unwrap_or_default(),
    };
    all.into_iter().filter(|&u| f.matches(g, src, u)).collect()
}

fn side(me: usize, s: Side) -> usize { if s == Side::Me { me } else { 1 - me } }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cmp { Ge, Le, Eq }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Versus { More, MoreEq, Less, LessEq, Same }

impl Versus {
    fn test(self, a: usize, b: usize) -> bool {
        match self { Versus::More => a > b, Versus::MoreEq => a >= b, Versus::Less => a < b, Versus::LessEq => a <= b, Versus::Same => a == b }
    }
}

#[derive(Debug, Clone)]
pub enum Cond {
    MyTurn,
    OppTurn,
    LimitBreak(usize),
    GenerationBreak(usize),
    Count { who: Side, zone: Zone, filter: CardFilter, cmp: Cmp, n: usize },
    MoreRearsThanOpp,
    Energy(usize),
    SelfBoosted,
    /// this unit is attacking / boosting in the current battle
    InBattle { boosting: bool },
    BattleNo { n: usize, or_more: bool },
    AttackHit(bool),
    SelfPower(i64),
    VgPower(i64),
    /// my count compared with the opponent's
    Versus { zone: Zone, cmp: Versus },
    /// my vanguard's grade compared with the opponent's
    VgGrade(Versus),
    RodeGrade3(bool),
    /// something that happened to this player this turn
    TurnDid(&'static str, bool),
    All(Vec<Cond>),
    SelfOn(Vec<Zone>),
    SelfMatches(CardFilter),
    SelfLegion,
    /// this vanguard may Seek Mate now
    CanLegion,
    VgLegion(Side),
    PersonaRode,
    Rode(bool),
    Strode,
    PlayedOrder(bool),
    WentSecond,
    Phase(&'static str, bool),
    AttackingVanguard,
    // about the event that triggered the ability
    EvMine(Side),
    EvCard(CardFilter),
    EvCardOn(Vec<Zone>),
    EvTarget { vg_only: bool, filter: CardFilter },
    EvBoosted { vg_only: bool, filter: CardFilter },
    EvBy(CardFilter),
    EvFrom(Vec<Zone>),
    EvByWord(&'static str),
    EvFromTag(&'static str),
    /// caused by the ability of a card; `None`: either player's
    EvCause(Option<Side>, CardFilter),
    /// ... and that card is the vanguard
    EvCauseVg,
    /// true if any of the named events with its own conditions fits
    EvIs(&'static str),
    // about what this effect has done so far
    Did(bool),
    DidVerb(&'static str, bool),
    Any(Vec<Cond>),
}

impl Cond {
    pub fn holds(&self, g: &GameState, me: usize, src: u64, ev: &EventData, env: &Env) -> bool {
        let opp = 1 - me;
        match self {
            Cond::MyTurn => g.turn_player == me,
            Cond::OppTurn => g.turn_player != me,
            Cond::LimitBreak(n) => g.players[me].damage.len() >= *n,
            Cond::GenerationBreak(n) => g.gb_count(me) >= *n,
            Cond::Count { who, zone, filter, cmp, n } => {
                let c = list(g, side(me, *who), *zone, filter, src).len();
                match cmp { Cmp::Ge => c >= *n, Cmp::Le => c <= *n, Cmp::Eq => c == *n }
            }
            Cond::MoreRearsThanOpp => g.units_in(me, "RC").len() > g.units_in(opp, "RC").len(),
            Cond::Energy(n) => g.players[me].energy >= *n,
            Cond::SelfBoosted => g.battle.as_ref().is_some_and(|b| b.attacker == src && b.booster.is_some()),
            Cond::InBattle { boosting } => g.battle.as_ref().is_some_and(|b| if *boosting { b.booster == Some(src) } else { b.attacker == src }),
            Cond::BattleNo { n, or_more } => g.battle.is_some() && if *or_more { g.battles >= *n } else { g.battles == *n },
            Cond::AttackHit(b) => g.battle.as_ref().is_some_and(|x| x.hit == Some(*b)),
            Cond::SelfPower(n) => g.power_of(src, false) >= *n,
            Cond::VgPower(n) => g.vanguard(me).is_some_and(|v| g.power_of(v, false) >= *n),
            Cond::Versus { zone, cmp } => {
                let f = CardFilter::default();
                let (a, b) = (list(g, me, *zone, &f, src).len(), list(g, opp, *zone, &f, src).len());
                cmp.test(a, b)
            }
            Cond::VgGrade(v) => match (g.vanguard(me), g.vanguard(opp)) {
                (Some(a), Some(b)) => v.test(g.grade_of(a) as usize, g.grade_of(b) as usize),
                _ => false,
            },
            Cond::RodeGrade3(b) => g.players[me].rode_grade3 == *b,
            Cond::TurnDid(w, b) => g.players[me].did.contains(w) == *b,
            Cond::All(v) => v.iter().all(|c| c.holds(g, me, src, ev, env)),
            Cond::SelfOn(z) => z.iter().any(|z| on_zone(g, src, *z)),
            Cond::SelfMatches(f) => f.matches(g, src, src),
            Cond::SelfLegion => g.in_legion(src),
            Cond::CanLegion => g.can_legion(me, src).is_empty(),
            Cond::VgLegion(s) => g.players[side(me, *s)].mate.is_some(),
            Cond::PersonaRode => g.players[me].persona_ride,
            Cond::Rode(b) => g.players[me].rode_this_turn == *b,
            Cond::Strode => g.players[me].strode,
            Cond::PlayedOrder(b) => (g.players[me].orders_played > 0) == *b,
            Cond::WentSecond => !g.players[me].went_first,
            Cond::Phase(p, yes) => {
                let now = if matches!(g.phase.as_str(), "guard" | "drive" | "damage" | "close") { "battle" } else { g.phase.as_str() };
                (now == *p) == *yes
            }
            Cond::AttackingVanguard => g.battle.as_ref().is_some_and(|b| b.targets.iter().any(|t| on_zone(g, *t, Zone::VC))),
            Cond::EvMine(s) => match ev.card.and_then(|u| g.cards.get(&u)) {
                Some(c) => c.owner == side(me, *s),
                None => ev.player == Some(side(me, *s)),
            },
            Cond::EvCard(f) => ev.card.is_some_and(|u| f.matches(g, src, u)),
            Cond::EvCardOn(z) => ev.card.is_some_and(|u| z.iter().any(|z| on_zone(g, u, *z))),
            Cond::EvTarget { vg_only, filter } => {
                let t = ev.target.or_else(|| g.battle.as_ref().and_then(|b| b.targets.first().copied()));
                // a rear-guard already retired by the hit was not a vanguard
                t.is_some_and(|u| (!*vg_only || on_zone(g, u, Zone::VC)) && filter.matches(g, src, u))
            }
            Cond::EvBoosted { vg_only, filter } => ev.boosted.is_some_and(|u| (!*vg_only || on_zone(g, u, Zone::VC)) && filter.matches(g, src, u)),
            Cond::EvBy(f) => ev.by_uid.is_some_and(|u| f.matches(g, src, u)),
            Cond::EvFrom(z) => z.iter().any(|z| ev.from.as_deref() == Some(z.key()) || (*z == Zone::RC && ev.from.as_deref() == Some("RC"))),
            Cond::EvCause(who, f) => ev.cause.is_some_and(|u| {
                who.is_none_or(|w| g.cards.get(&u).is_some_and(|c| c.owner == side(me, w))) && f.matches(g, src, u)
            }),
            Cond::EvCauseVg => ev.cause.is_some_and(|u| g.cards.get(&u).is_some_and(|c| c.circle.as_deref() == Some("VC"))),
            Cond::EvIs(n) => ev.name == *n,
            Cond::EvFromTag(w) => ev.from.as_deref() == Some(*w),
            Cond::EvByWord(w) => ev.by.as_deref() == Some(*w),
            Cond::Did(b) => env.did == *b,
            Cond::DidVerb(v, b) => env.done.contains(v) == *b,
            Cond::Any(v) => v.iter().any(|c| c.holds(g, me, src, ev, env)),
        }
    }

    /// Conditions that read a unit's power would loop inside a [CONT]; none do
    /// today, but event-based ones make no sense there either.
    pub fn ok_for_cont(&self) -> bool {
        match self {
            Cond::Any(v) | Cond::All(v) => v.iter().all(|c| c.ok_for_cont()),
            Cond::EvMine(_) | Cond::EvCard(_) | Cond::EvCardOn(_) | Cond::EvTarget { .. } | Cond::EvBoosted { .. }
            | Cond::EvBy(_) | Cond::EvFrom(_) | Cond::EvByWord(_) | Cond::EvFromTag(_) | Cond::EvCause(..) | Cond::EvIs(_) | Cond::EvCauseVg | Cond::Did(_) | Cond::DidVerb(..) | Cond::SelfPower(_) | Cond::VgPower(_) => false,
            _ => true,
        }
    }
}

fn on_zone(g: &GameState, uid: u64, z: Zone) -> bool {
    let tag = g.zone_tag(uid);
    match z {
        Zone::VC => tag == "VC",
        Zone::RC => tag == "RC",
        Zone::GC => tag == "GC",
        Zone::Field => tag == "VC" || tag == "RC",
        z => tag == z.key(),
    }
}

/// Where a cost sends cards.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Dest { Drop, Soul, Bind, Hand, DeckTop, DeckBottom, Removed, Reveal, FaceUp, FaceDown, Damage }

/// Costs beyond the counted blasts: "discard a <Royal Paladin> from your hand",
/// "turn a card in your G zone face up", "bind this card"...
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ExtraCost {
    Move { from: Zone, filter: CardFilter, n: usize, to: Dest },
    SelfTo(Dest),
    Mill(usize),
}

impl ExtraCost {
    fn candidates(&self, g: &GameState, me: usize, src: u64) -> Vec<u64> {
        match self {
            ExtraCost::Move { from, filter, .. } => {
                let mut f = filter.clone();
                if *from != Zone::Field { f.other = f.other || *from == Zone::Hand; }
                list(g, me, *from, &f, src)
            }
            _ => Vec::new(),
        }
    }
    pub fn payable(&self, g: &GameState, me: usize, src: u64) -> bool {
        match self {
            ExtraCost::Move { n, .. } => self.candidates(g, me, src).len() >= *n,
            ExtraCost::SelfTo(_) => g.cards.contains_key(&src),
            ExtraCost::Mill(n) => g.players[me].deck.len() > *n,
        }
    }
    pub fn pay(&self, g: &mut GameState, me: usize, src: u64) -> Result<(), crate::engine::state::EngineStop> {
        match self {
            ExtraCost::Move { from, n, to, .. } => {
                let cand = self.candidates(g, me, src);
                let picked = g.choose_cards(me, &format!("Cost: {}", self.describe()), &cand, *n, *n)?;
                for u in picked { send(g, u, *to, *from == Zone::Hand); }
            }
            ExtraCost::SelfTo(d) => send(g, src, *d, false),
            ExtraCost::Mill(n) => for _ in 0..*n {
                if let Some(&t) = g.players[me].deck.last() { g.move_card(t, "drop", None, Some(true), false, false, false); }
            },
        }
        Ok(())
    }
    pub fn describe(&self) -> String {
        let verb = |d: Dest| match d {
            Dest::Drop => ("put", "into the drop zone"),
            Dest::Soul => ("put", "into your soul"),
            Dest::Bind => ("bind", ""),
            Dest::Hand => ("return", "to your hand"),
            Dest::DeckTop => ("put", "on top of your deck"),
            Dest::DeckBottom => ("put", "on the bottom of your deck"),
            Dest::Removed => ("remove", ""),
            Dest::Reveal => ("reveal", ""),
            Dest::FaceUp => ("turn", "face up"),
            Dest::FaceDown => ("Counter-Blast", ""),
            Dest::Damage => ("put", "into your damage zone"),
        };
        match self {
            ExtraCost::Move { from: Zone::Hand, filter, n, to: Dest::Drop } => format!("discard {} {}", n, filter.describe()),
            ExtraCost::Move { from, filter, n, to } => {
                let (a, b) = verb(*to);
                format!("{} {} {} from {} {}", a, n, filter.describe(), from.label(), b).trim_end().to_string()
            }
            ExtraCost::SelfTo(d) => { let (a, b) = verb(*d); format!("{} this card {}", a, b).trim_end().to_string() }
            ExtraCost::Mill(n) => format!("put the top {} card(s) of your deck into the drop zone", n),
        }
    }
}

fn send(g: &mut GameState, uid: u64, to: Dest, from_hand: bool) {
    let name = g.cards.get(&uid).map(|c| c.def.name.clone()).unwrap_or_default();
    match to {
        Dest::Drop if from_hand => g.discard_card(uid),
        Dest::Drop => {
            if g.cards.get(&uid).is_some_and(|c| c.zone == "field") { g.retire_unit(uid) } else { g.move_card(uid, "drop", None, Some(true), false, false, false) }
        }
        Dest::Soul => g.move_card(uid, "soul", None, Some(true), false, false, false),
        Dest::Bind => g.move_card(uid, "bind", None, Some(true), false, false, false),
        Dest::Hand => g.move_card(uid, "hand", None, Some(true), false, false, false),
        Dest::DeckTop => g.move_card(uid, "deck", None, Some(false), false, false, false),
        Dest::DeckBottom => g.move_card(uid, "deck", None, Some(false), true, false, false),
        Dest::Removed => g.move_card(uid, "removed", None, Some(true), false, false, false),
        Dest::Reveal => g.log(format!("  Revealed: {}.", name)),
        Dest::FaceUp | Dest::FaceDown => if let Some(c) = g.cards.get_mut(&uid) { c.face_up = to == Dest::FaceUp; },
        Dest::Damage => g.move_card(uid, "damage", None, Some(true), false, false, false),
    }
}

/// Which cards a step acts on.
#[derive(Debug, Clone)]
pub enum Target {
    This,
    Chosen,
    ChosenAndThis,
    /// the unit the triggering event is about
    EventCard,
    Boosted,
    Group { who: Side, zone: Zone, filter: CardFilter },
}

#[derive(Debug, Clone)]
pub enum Act {
    Stats { mods: StatMods, dur: Duration, per: Option<(Side, Zone, CardFilter)>, grant: Vec<AbilityDef> },
    Retire,
    To(Dest),
    ShuffleIn,
    Call { rest: bool, open: bool, back: bool },
    Ride { rest: bool },
    Legion,
    Stand,
    Rest,
    Heal,
    FaceUp(bool),
    CannotBeHit,
}

#[derive(Debug, Clone)]
pub enum Step {
    Draw(usize),
    SoulCharge(usize),
    CounterCharge(usize),
    EnergyCharge(usize),
    Mill(usize),
    Choose { who: Side, zone: Zone, filter: CardFilter, min: usize, max: usize },
    /// the opponent picks from their own cards
    OppChoose { zone: Zone, filter: CardFilter, n: usize },
    Look(usize),
    FromLooked { filter: CardFilter, max: usize },
    RestOfLooked(Dest),
    Search { filter: CardFilter, max: usize, zones: Vec<Zone> },
    /// the top cards of the deck go to the damage zone, without a check
    DamageTop(usize),
    /// do one of these
    OneOf(Vec<(String, Vec<Step>)>),
    Revealed,
    Shuffle,
    Do(Target, Act),
    NoGuardFromGrade(i32),
    NoSentinels,
    NoIntercept,
    If(Vec<Cond>, Vec<Step>),
    May(String, Vec<Step>),
    Pay(Cost, String, Vec<Step>),
    Later { battle: bool, steps: Vec<Step> },
    ByHand(String),
}

#[derive(Clone, Default)]
pub struct Env {
    pub sel: Vec<u64>,
    pub looked: Vec<u64>,
    pub did: bool,
    /// verbs carried out so far, for "if you drew a card"
    pub done: Vec<&'static str>,
}

/// Run effect steps for the ability of card `src`, controlled by `me`.
pub fn run(g: &mut GameState, me: usize, src: u64, ev: &EventData, env: &mut Env, steps: &[Step]) {
    // so that "retired by your vanguard's ability" can be told apart
    let before = g.acting.replace(src);
    run_steps(g, me, src, ev, env, steps);
    g.acting = before;
}

fn run_steps(g: &mut GameState, me: usize, src: u64, ev: &EventData, env: &mut Env, steps: &[Step]) {
    let opp = 1 - me;
    for st in steps {
        if g.over { return; }
        match st {
            Step::Draw(n) => { env.did = !g.draw(me, *n).is_empty(); if env.did { env.done.push("drew"); } }
            Step::SoulCharge(n) => {
                for _ in 0..*n {
                    if let Some(&t) = g.players[me].deck.last() { g.move_card(t, "soul", None, Some(true), false, false, false); }
                }
                let p = g.players[me].name.clone();
                g.log(format!("{} Soul-Charges {}.", p, n));
                env.did = true;
            }
            Step::CounterCharge(n) => {
                let down = list(g, me, Zone::Damage, &CardFilter { face_up: Some(false), ..Default::default() }, src);
                let k = (*n).min(down.len());
                let picked = g.choose_cards(me, "Counter-Charge: choose face-down damage", &down, k, k).unwrap_or_default();
                env.did = !picked.is_empty();
                for u in picked { if let Some(c) = g.cards.get_mut(&u) { c.face_up = true; } }
                if env.did { g.players[me].did.insert("counter-charge"); }
            }
            Step::EnergyCharge(n) => {
                let p = &mut g.players[me];
                p.energy = (p.energy + n).min(p.energy_max);
                let (name, en) = (p.name.clone(), p.energy);
                g.log(format!("{} Energy-Charges {} (energy {}).", name, n, en));
                env.did = true;
            }
            Step::Mill(n) => {
                env.sel.clear();
                for _ in 0..*n {
                    if let Some(&t) = g.players[me].deck.last() {
                        g.move_card(t, "drop", None, Some(true), false, false, false);
                        env.sel.push(t);
                    }
                }
                env.looked = env.sel.clone();
                env.did = !env.sel.is_empty();
            }
            Step::DamageTop(n) => {
                env.sel.clear();
                for _ in 0..*n {
                    if let Some(&t) = g.players[me].deck.last() { send(g, t, Dest::Damage, false); env.sel.push(t); }
                }
            }
            Step::Revealed => {
                let names: Vec<String> = env.looked.iter().filter_map(|u| g.cards.get(u)).map(|c| c.def.name.clone()).collect();
                g.log(format!("  Revealed: {}.", names.join(", ")));
            }
            Step::OneOf(opts) => {
                let labels: Vec<String> = opts.iter().map(|o| o.0.clone()).collect();
                let i = g.choose_text(me, "Choose one", &labels, Some(src)).unwrap_or(0);
                if let Some(o) = opts.get(i) { run(g, me, src, ev, env, &o.1); }
            }
            Step::Choose { who, zone, filter, min, max } => {
                let mut cand = list(g, side(me, *who), *zone, &filter.bind(g, env), src);
                if *who == Side::Opp { cand.retain(|&u| !g.has_flag(u, "resist")); }
                let prompt = format!("Choose {}{} ({})", if *min < *max { "up to " } else { "" }, max, if matches!(zone, Zone::Field | Zone::VC | Zone::RC | Zone::GC) { if *who == Side::Opp { "opponent's units" } else { "your units" } } else { zone.label() });
                env.sel = g.choose_cards(me, &prompt, &cand, *min, *max).unwrap_or_default();
                env.did = !env.sel.is_empty();
            }
            Step::OppChoose { zone, filter, n } => {
                let cand = list(g, opp, *zone, filter, src);
                let what = if *zone == Zone::Hand { "cards from your hand" } else { "of your units" };
                env.sel = g.choose_cards(opp, &format!("Your opponent's effect: choose {} {}", n, what), &cand, *n, *n).unwrap_or_default();
                env.did = !env.sel.is_empty();
            }
            Step::Look(n) => {
                env.looked = g.players[me].deck.iter().rev().take(*n).copied().collect();
                env.sel.clear();
            }
            Step::FromLooked { filter, max } => {
                let filter = filter.bind(g, env);
                let cand: Vec<u64> = env.looked.iter().copied().filter(|&u| filter.matches(g, src, u)).collect();
                let names: Vec<String> = env.looked.iter().filter_map(|u| g.cards.get(u)).map(|c| c.def.name.clone()).collect();
                if cand.is_empty() {
                    let nm = g.players[me].name.clone();
                    g.log(format!("  {} finds no matching card.", nm));
                }
                env.sel = g.choose_cards(me, &format!("Looked at: {}. Choose up to {}", names.join(", "), max), &cand, 0, *max).unwrap_or_default();
                env.did = !env.sel.is_empty();
            }
            Step::RestOfLooked(d) => {
                let left: Vec<u64> = env.looked.drain(..).filter(|u| g.cards.get(u).is_some_and(|c| c.zone == "deck")).collect();
                for u in left { send(g, u, *d, false); }
            }
            Step::Search { filter, max, zones } => {
                let cand: Vec<u64> = zones.iter().flat_map(|z| list(g, me, *z, &filter.bind(g, env), src)).collect();
                env.sel = g.choose_cards(me, &format!("Search your deck: choose up to {} {}", max, filter.describe()), &cand, 0, *max).unwrap_or_default();
                env.did = !env.sel.is_empty();
                if env.sel.is_empty() {
                    let nm = g.players[me].name.clone();
                    g.log(format!("  {} takes nothing from the deck.", nm));
                }
            }
            Step::Shuffle => { env.looked.clear(); g.shuffle(me); }
            Step::Do(t, act) => {
                let units: Vec<u64> = match t {
                    Target::This => vec![src],
                    Target::Chosen => env.sel.clone(),
                    Target::ChosenAndThis => { let mut v = env.sel.clone(); if !v.contains(&src) { v.push(src); } v }
                    Target::EventCard => ev.card.into_iter().collect(),
                    Target::Boosted => ev.boosted.or_else(|| g.battle.as_ref().map(|b| b.attacker)).into_iter().collect(),
                    Target::Group { who, zone, filter } => list(g, side(me, *who), *zone, filter, src),
                };
                env.did = !units.is_empty();
                if env.did { env.done.extend(verb_of(act)); }
                perform(g, me, src, env, &units, act);
            }
            Step::NoGuardFromGrade(n) => {
                if let Some(b) = g.battle.as_mut() { b.guard_grade_limit = Some(*n); }
                g.log(format!("  Grade {} or greater cards cannot be called to (GC) from hand this battle!", n));
            }
            Step::NoSentinels => {
                if let Some(b) = g.battle.as_mut() { b.no_sentinels = true; }
                g.log("  Sentinels cannot be called from hand this battle!");
            }
            Step::NoIntercept => {
                if let Some(b) = g.battle.as_mut() { b.no_intercept = true; }
                g.log("  The opponent cannot intercept this battle!");
            }
            Step::If(conds, inner) => {
                if conds.iter().all(|c| c.holds(g, me, src, ev, env)) {
                    run(g, me, src, ev, env, inner);
                } else {
                    env.did = false;
                }
            }
            Step::May(text, inner) => {
                let yes = g.ask_yesno(me, &format!("You may: {}", text), Some(src)).unwrap_or(false);
                env.did = yes;
                if yes { run(g, me, src, ev, env, inner); }
            }
            Step::Pay(cost, text, inner) => {
                env.did = g.can_pay(me, src, cost)
                    && g.ask_yesno(me, &format!("Pay the cost?\nCost: {}\n{}", cost.display_text(), text), Some(src)).unwrap_or(false)
                    && g.pay_cost(me, src, cost).is_ok();
                if env.did { run(g, me, src, ev, env, inner); }
            }
            Step::Later { battle, steps } => g.delayed.push(Delayed {
                battle: *battle,
                me,
                src,
                sel: env.sel.clone(),
                ev: ev.clone(),
                steps: Arc::new(steps.clone()),
            }),
            Step::ByHand(t) => {
                g.push_anim(crate::engine::protocol::AnimEvent::Banner {
                    title: "FINISH BY HAND".into(),
                    subtitle: t.chars().take(110).collect(),
                    color: [255, 190, 70],
                    duration: 3.0,
                });
                g.log(format!("  >> Not automated, finish with the Manual panel: {}", t));
            }
        }
    }
}

/// "call a card from your hand" has only happened if a card was there
fn verb_of(a: &Act) -> &'static [&'static str] {
    match a {
        Act::Retire => &["retired"],
        Act::Call { .. } => &["called"],
        Act::To(Dest::Drop) => &["discarded", "put"],
        Act::To(Dest::Bind) => &["bound"],
        Act::To(Dest::Reveal) => &["revealed"],
        Act::To(Dest::Hand | Dest::DeckTop | Dest::DeckBottom) | Act::ShuffleIn => &["returned", "put"],
        Act::To(_) => &["put"],
        _ => &[],
    }
}

fn perform(g: &mut GameState, me: usize, src: u64, env: &mut Env, units: &[u64], act: &Act) {
    match act {
        Act::Stats { mods, dur, per, grant } => {
            for &u in units {
                for a in grant {
                    let mut a = a.clone();
                    a.granted = Some(*dur);
                    let name = g.cards.get(&u).map(|c| c.def.name.clone()).unwrap_or_default();
                    g.log(format!("  {} gets: {}", name, a.text));
                    if let Some(c) = g.cards.get_mut(&u) { c.def.abilities.push(a); }
                }
            }
            let k = per.as_ref().map(|(w, z, f)| list(g, side(me, *w), *z, f, src).len() as i64).unwrap_or(1);
            if k == 0 { return; }
            let m = scale(mods, k);
            for &u in units { g.add_mods(u, &m, *dur); }
        }
        Act::Retire => for &u in units { g.retire_unit(u); },
        Act::To(d) => for &u in units {
            let hand = g.cards.get(&u).is_some_and(|c| c.zone == "hand");
            send(g, u, *d, hand && *d == Dest::Drop);
        },
        Act::ShuffleIn => for &u in units { send(g, u, Dest::DeckTop, false); },
        Act::Call { rest, open, back } => for &u in units {
            if g.cards.get(&u).is_some_and(|c| c.def.is_unit() && c.zone != "field") { let _ = g.superior_call_to(me, u, *rest, *open, *back); }
        },
        Act::Ride { rest } => if let Some(&u) = units.first() {
            if g.cards.get(&u).is_some_and(|c| c.def.is_unit()) && g.ride_unit(me, u, true).is_ok() && *rest { g.set_rest(u, true); }
        },
        Act::Legion => if let (Some(&m), Some(vg)) = (units.first(), g.vanguard(me)) { env.did = g.legion(me, vg, m); },
        Act::Stand => for &u in units { g.set_rest(u, false); },
        Act::Rest => for &u in units { g.set_rest(u, true); },
        Act::Heal => for &u in units {
            if g.cards.get(&u).is_some_and(|c| c.zone == "damage") {
                g.move_card(u, "drop", None, Some(true), false, false, false);
                g.log("  Healed 1 damage!");
            }
        },
        Act::FaceUp(b) => for &u in units { if let Some(c) = g.cards.get_mut(&u) { c.face_up = *b; } },
        Act::CannotBeHit => for &u in units {
            let name = g.cards.get(&u).map(|c| c.def.name.clone()).unwrap_or_default();
            if let Some(b) = g.battle.as_mut() { b.no_hit.insert(u); }
            g.log(format!("  {} cannot be hit this battle!", name));
        },
    }
}

pub fn scale(m: &StatMods, k: i64) -> StatMods {
    StatMods {
        power: m.power * k,
        critical: m.critical * k as i32,
        shield: m.shield * k,
        drive: m.drive * k as i32,
        grade: m.grade * k as i32,
        flags: m.flags.clone(),
    }
}

/// One "[CONT] if ..., X gets ..." clause.
#[derive(Debug, Clone)]
pub struct ContPart {
    pub conds: Vec<Cond>,
    pub target: Target,
    pub mods: StatMods,
    pub per: Option<(Side, Zone, CardFilter)>,
}

impl ContPart {
    pub fn mods_for(&self, g: &GameState, me: usize, src: u64, uid: u64) -> Option<StatMods> {
        let hit = match &self.target {
            Target::This => uid == src,
            Target::Group { who, zone, filter } => list(g, side(me, *who), *zone, filter, src).contains(&uid),
            _ => false,
        };
        if !hit || !self.conds.iter().all(|c| c.holds(g, me, src, &EventData::default(), &Env::default())) { return None; }
        let k = self.per.as_ref().map(|(w, z, f)| list(g, side(me, *w), *z, f, src).len() as i64).unwrap_or(1);
        (k > 0).then(|| scale(&self.mods, k))
    }
}
