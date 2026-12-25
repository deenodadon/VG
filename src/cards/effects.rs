//! What card text means to the engine: card filters, conditions, costs and
//! effect steps, plus the code that checks and performs them.
//! `textparse` turns printed text into these.
use crate::cards::types::*;
use crate::engine::bot::{Aim, Hint};
use crate::engine::state::{is_front_circle, Delayed, EventData, GameState};
use crate::engine::special::Spot;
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
    Locked,
    Prison,
    Gauge,
    Memory,
    /// the card a drive or damage check shows
    Trigger,
    /// cards attached to the source unit
    Dress,
    EquipGauge,
    /// the equip gauges of all of the player's units
    AnyEquip,
    ArmsZone,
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
            Zone::Locked => "locked",
            Zone::Prison => "prison",
            Zone::Gauge => "gauge",
            Zone::Memory => "memory",
            Zone::Trigger => "trigger",
            Zone::Dress | Zone::EquipGauge | Zone::AnyEquip | Zone::ArmsZone => "attached",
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
            Zone::Locked => "your locked cards",
            Zone::Prison => "the prison",
            Zone::Gauge => "your gauge",
            Zone::Memory => "your memory",
            Zone::Trigger => "the trigger zone",
            Zone::Dress => "its originalDress",
            Zone::EquipGauge => "its equip gauges",
            Zone::AnyEquip => "your equip gauges",
            Zone::ArmsZone => "its arms",
            Zone::Crest => "your crest zone",
            Zone::Deck => "your deck",
            Zone::Heart => "your heart",
            _ => "the field",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind { Unit, NormalUnit, TriggerUnit, Order, NormalOrder, SetOrder, BlitzOrder, Sentinel, GUnit, GGuardian }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Distinct { Names, Grades, SameName, SameGrade, /// kinds of trigger
    Triggers }

/// "grade 2 or greater <Royal Paladin> with "Seeker" in its card name"
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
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
    /// has Persona Ride
    pub persona: bool,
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
    pub not_attacked: bool,
    pub columns: Option<Vec<i32>>,
    /// "with different card names", between the counted or chosen cards
    pub distinct: Option<Distinct>,
    /// printed ability words: "with the brave ability", "with [Glitter]"
    pub words: Vec<String>,
    pub not_words: Vec<String>,
    /// order types: World, Music, Arms ...
    pub types: Vec<String>,
    /// character icon, or "clan" for a card with a clan icon
    pub icon: Option<String>,
    /// states: overDress, hollowed, charging ...
    pub states: Vec<String>,
    pub not_states: Vec<String>,
    /// stands on a circle with this marker
    pub marker: Option<String>,
    pub no_marker: Option<String>,
    pub token: Option<bool>,
    pub power_min: Option<i64>,
    pub power_max: Option<i64>,
    pub critical_min: Option<i32>,
    pub odd_grade: Option<bool>,
    /// either of these is enough
    pub any_of: Vec<CardFilter>,
    pub not_chosen: bool,
    pub column_of_chosen: bool,
    pub grade_plus_of_chosen: Option<i32>,
    pub in_soul_name: bool,
    /// shares its name with a card there / with none of them
    pub is_self: bool,
    pub glitter: bool,
    pub grade_ge_vg: bool,
    pub attacking: bool,
    /// 'L' or 'R': on that side of the field
    pub side: Option<char>,
    pub not_has: Vec<String>,
    /// so many cards of a kind under it: ("dress", 2)
    pub under: Option<(String, usize)>,
    pub under_max: Option<usize>,
    /// without a gauge of that name
    pub no_persona: Option<String>,
    /// of the grade, name or kind the player declared
    pub declared: bool,
    pub name_in: Option<Zone>,
    pub name_not_in: Option<Zone>,
    /// put on its circle this turn: 0 in any way, 1 by the ability of a card of mine
    pub placed: Option<u8>,
    /// ... from this zone
    pub placed_from: Option<Zone>,
    /// attacked, and the attacking unit is a rear-guard
    pub attacker_rg: bool,
    /// not named like the vanguard
    pub not_vg_name: bool,
    /// true: belongs to the opponent
    pub theirs: Option<bool>,
    /// named like one of the units that fit this
    pub name_of: Option<Box<CardFilter>>,
    /// a card of this kind is attached to it
    pub armed: Option<Box<CardFilter>>,
    /// another unit of the same player has its name
    pub twin_name: bool,
    pub not_grade: Option<i32>,
    /// on a circle in a column other than the source's
    pub other_column: bool,
    /// it was in the ride deck before
    pub from_ride: bool,
    /// the Power printed on it
    pub printed_min: Option<i64>,
    pub printed_max: Option<i64>,
    pub printed_critical: Option<i32>,
    /// its Power now is not the printed one
    pub power_changed: bool,
    /// the source boosted it in this battle
    pub boosted_by_me: bool,
    /// front row or back row, like the source
    pub same_row: bool,
    /// compared with the cards this effect moved that way: ("paid", Like::Grade)
    #[serde(skip)]
    pub like: Option<(&'static str, Like)>,
    /// grade against an amount: "less than or equal to your opponent's vanguard"
    #[serde(skip)]
    pub grade_by: Option<(Cmp, Box<Per>)>,
    /// the grades of the chosen cards added up: "with the sum of their grades being 6 or less"
    #[serde(skip)]
    pub total: Option<(Cmp, Box<Per>)>,
    /// "with the same race as your vanguard"
    #[serde(skip)]
    pub race_of_vg: bool,
    /// Power against the source ("self") or the card just chosen ("last"); printed Power or not
    #[serde(skip)]
    pub power_by: Option<(Cmp, &'static str, bool)>,
    /// the lowest (`true`) or highest Power among those it is chosen from
    pub lowest: Option<bool>,
    /// another unit on either side of the field has its name
    pub name_on_field: bool,
    /// "other than [Over]"
    pub not_triggers: Vec<TriggerType>,
    /// these cards are left out: the ones it is compared with, or those chosen before
    #[serde(skip)]
    pub not_uids: Vec<u64>,
}

/// What two cards have to share.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Like { Name, OtherName, Grade, GradeSum, GradePlus(i32), LessGrade, LessEqGrade, Column }

/// Something to look for among the events of this turn.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PastQuery {
    pub what: &'static str,
    pub who: Option<Side>,
    pub filter: CardFilter,
    pub from: Vec<&'static str>,
    pub not_from: Option<&'static str>,
    pub to: Vec<&'static str>,
    pub by: PastBy,
    /// only in the current battle
    pub battle: bool,
    /// only in this phase
    pub phase: Option<&'static str>,
    /// how much of it altogether ("three or more cards in total"), not how often
    pub sum: bool,
    /// in the last turn of that player, not in this one
    pub turn: Option<Side>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum PastBy { #[default] Any, /// an ability of either player
    Effect, Mine, MyVg, Card { filter: CardFilter, vg: bool } }

impl PastQuery {
    pub fn count(&self, g: &GameState, me: usize, src: u64) -> usize {
        if self.battle && g.battle.is_none() { return 0; }
        // "the number of different ...": every name once
        let mut seen = std::collections::HashSet::new();
        let events: &[crate::engine::state::Past] = match self.turn { None => &g.past, Some(w) => &g.last_turn[side(me, w)] };
        let found = events.iter().filter(|x| x.what == self.what && (!self.battle || x.battle == g.battles) && self.phase.is_none_or(|p| x.phase == p)
            && (self.from.is_empty() || self.from.contains(&x.from.as_str())) && self.not_from.is_none_or(|z| x.from != z)
            && (self.to.is_empty() || self.to.contains(&x.to.as_str()))
            && match &self.by {
                PastBy::Any => true,
                PastBy::Effect => x.by.is_some(),
                PastBy::Mine => x.by_owner == Some(me),
                PastBy::MyVg => x.by_owner == Some(me) && x.by_vg,
                PastBy::Card { filter, vg } => x.by_owner == Some(me) && (!vg || x.by_vg) && x.by.is_some_and(|b| filter.matches(g, src, b)),
            }
            && g.cards.get(&x.uid).is_some_and(|c| self.who.is_none_or(|w| c.owner == side(me, w)))
            && self.filter.matches(g, src, x.uid)).filter(|x| self.filter.distinct != Some(Distinct::Names) || seen.insert(low(&g.cards[&x.uid].def.name)));
        if self.sum { found.map(|x| x.n.max(0) as usize).sum() } else { found.count() }
    }
}

/// Is `x` one of the names in "Kagero / Narukami"? (`Hello, Happy World!` is one name.)
pub fn in_list(field: &str, x: &str) -> bool {
    let f = field.to_lowercase();
    f.split('/').any(|p| p.trim() == x || p.split(',').any(|q| q.trim() == x))
}

impl CardFilter {
    /// `matches` for a unit that has left: how and where it stood is what was written down then
    /// (`GameState::traces`).
    fn fitted(&self, g: &GameState, src: u64, uid: u64, was: &[String]) -> bool {
        let mut f = self.clone();
        let (states, any) = (std::mem::take(&mut f.states), std::mem::take(&mut f.any_of));
        let had = |s: &str| was.iter().any(|w| w == s);
        if !states.iter().all(|s| had(s) || g.has_flag(uid, s)) || std::mem::take(&mut f.not_states).iter().any(|s| had(s)) { return false; }
        if f.front.take().is_some_and(|front| !had(if front { "front" } else { "back" })) || f.rest.take().is_some_and(|rest| had("rest") != rest) { return false; }
        let (same, other, middle) = (std::mem::take(&mut f.same_column), std::mem::take(&mut f.other_column), std::mem::take(&mut f.middle_column));
        if same || other || middle {
            let (mine, its) = (g.last_column(src), was.iter().find_map(|w| w.strip_prefix("c:")?.parse::<i32>().ok()));
            if its.is_none() || middle && its != Some(0) || (same || other) && (mine.is_none() || (mine == its) != same) { return false; }
        }
        f.matches(g, src, uid) && (any.is_empty() || any.iter().any(|x| x.fitted(g, src, uid, was)))
    }
    /// The rest of what is asked for, if a card of this grade can be meant.
    fn as_grade(&self, n: i32) -> Option<CardFilter> {
        let mut f = self.clone();
        if f.grade_min.take().is_some_and(|m| n < m) || f.grade_max.take().is_some_and(|m| n > m) || f.not_grade.take() == Some(n) || f.odd_grade.take().is_some_and(|o| (n % 2 != 0) != o) { return None; }
        if !f.any_of.is_empty() {
            f.any_of = f.any_of.iter().filter_map(|x| x.as_grade(n)).collect();
            if f.any_of.is_empty() { return None; }
        }
        Some(f)
    }
    /// The same for a card that counts as one of these grades, whatever is printed on it.
    pub fn matches_graded(&self, g: &GameState, src: u64, uid: u64, grades: &[i32]) -> bool {
        grades.iter().any(|n| self.as_grade(*n).is_some_and(|f| f.matches(g, src, uid)))
    }
    /// ... or as it is.
    pub fn matches_as(&self, g: &GameState, src: u64, uid: u64, grades: &[i32]) -> bool { self.matches(g, src, uid) || self.matches_graded(g, src, uid, grades) }
    /// It asks for a card name.
    pub fn names_a_card(&self) -> bool { !self.names.is_empty() || !self.name_has.is_empty() || self.any_of.iter().any(|f| f.names_a_card()) }
    /// It asks where or how the card stands: unknown once the card has left.
    pub fn of_place(&self) -> bool {
        self.same_row || self.not_attacked || self.no_persona.is_some() || self.columns.is_some() || self.under.is_some() || self.front.is_some() || self.circle.is_some() || self.same_column || self.other_column || self.middle_column || self.marker.is_some() || self.no_marker.is_some()
            || self.rest.is_some() || !self.states.is_empty() || !self.not_states.is_empty() || self.armed.is_some() || self.any_of.iter().any(|f| f.of_place())
    }
    pub fn matches(&self, g: &GameState, src: u64, uid: u64) -> bool {
        let Some(c) = g.cards.get(&uid) else { return false; };
        if !self.any_of.is_empty() && !self.any_of.iter().any(|f| f.matches(g, src, uid)) { return false; }
        let name = low(&c.def.name);
        let own = g.self_rules(uid);
        let only = own.iter().find_map(|r| if let SelfWhat::Only(x) = r { Some(x) } else { None });
        let in_group = |x: &String| {
            // "<Dragon> in its race": a Flame Dragon, too
            if let Some(part) = x.strip_prefix('~') { return c.def.race.to_lowercase().contains(part); }
            if own.iter().any(|r| matches!(r, SelfWhat::Group(g) if g == x)) { return true; }
            if let Some(o) = only { return o == x || [&c.def.nation, &c.def.race].iter().any(|f| in_list(f, x)); }
            c.def.rules.more_groups.contains(x) ||
            c.def.rules.all_clans && !c.def.race.to_lowercase().contains(x.as_str()) && (c.def.race.is_empty() || KNOWN_CLANS.contains(&x.as_str()))
                || [&c.def.clan, &c.def.nation, &c.def.race].iter().any(|f| in_list(f, x))
        };
        let called = |f: &dyn Fn(&str) -> bool| f(&name) || c.def.rules.aliases.iter().any(|a| f(a)) || own.iter().any(|r| matches!(r, SelfWhat::Alias(a) if f(a))) || c.mods.iter().flat_map(|m| &m.mods.flags).any(|x| x.strip_prefix("named:").is_some_and(f))
            || g.heart_of(uid).is_some_and(|h| g.called(h, f));
        if !self.names.is_empty() && !self.names.iter().any(|n| called(&|x| x == n)) { return false; }
        let has = self.name_has.iter().any(|n| called(&|x| x.contains(n.as_str())));
        if self.not_groups.iter().any(in_group) || self.not_names.iter().any(|n| called(&|x| x == n)) { return false; }
        if self.not_sentinel && c.def.sentinel { return false; }
        if c.def.trigger.is_some_and(|t| self.not_triggers.contains(&t)) { return false; }
        let grp = self.groups.iter().any(in_group);
        if self.name_or_group {
            if !has && !grp { return false; }
        } else if (!self.name_has.is_empty() && !has) || (!self.groups.is_empty() && !grp) {
            return false;
        }
        // working out a grade can mean asking every [CONT] on the table: only where it counts
        let by_grade = self.not_grade.is_some() || self.grade_min.is_some() || self.grade_max.is_some() || self.grade_le_vg || self.odd_grade.is_some();
        let grade = if by_grade { g.grade_of(uid) } else { c.def.grade };
        if self.not_grade == Some(grade) || self.from_ride && !c.rider { return false; }
        if self.printed_min.is_some_and(|m| c.def.power < m) || self.printed_max.is_some_and(|m| c.def.power > m) || self.printed_critical.is_some_and(|k| c.def.critical as i32 != k) { return false; }
        if self.power_changed && g.power_of(uid, false) == g.base_power(uid) { return false; }
        if self.boosted_by_me && !g.battle.as_ref().is_some_and(|b| g.booster() == Some(src) && b.attacker == uid) { return false; }
        if self.grade_min.is_some_and(|m| grade < m) || self.grade_max.is_some_and(|m| grade > m) { return false; }
        if let Some(k) = self.kind {
            let ok = match k {
                Kind::Unit => c.def.is_unit(),
                Kind::NormalUnit => c.def.is_unit() && c.def.trigger.is_none() && c.def.card_type != CardType::G,
                Kind::TriggerUnit => c.def.trigger.is_some(),
                Kind::Order => c.def.is_order(),
                Kind::NormalOrder => c.def.is_order() && !matches!(c.def.subtype, Some(OrderSubtype::Blitz) | Some(OrderSubtype::Set)),
                Kind::BlitzOrder => c.def.subtype == Some(OrderSubtype::Blitz),
                Kind::SetOrder => c.def.subtype == Some(OrderSubtype::Set),
                Kind::Sentinel => c.def.sentinel,
                Kind::GUnit => c.def.card_type == CardType::G || own.contains(&&SelfWhat::GUnit),
                Kind::GGuardian => c.def.gguardian,
            };
            if !ok { return false; }
        }
        if self.attacking && !g.battle.as_ref().is_some_and(|b| b.attacker == uid && g.in_battle(uid)) { return false; }
        if self.glitter && !c.def.rules.glitter { return false; }
        if self.grade_ge_vg && g.vanguard(c.owner).is_none_or(|v| g.grade_of(uid) < g.grade_of(v)) { return false; }
        if self.persona && !c.def.persona { return false; }
        if self.side.is_some_and(|s| !c.circle.as_deref().is_some_and(|x| x.len() == 2 && x.ends_with(s) && x != "VC")) { return false; }
        if self.not_has.iter().any(|n| called(&|x| x.contains(n.as_str()))) { return false; }
        if self.under.as_ref().is_some_and(|(k, _)| self.under_max.is_some_and(|m| c.attached.iter().filter(|a| a.0 == *k).count() > m)) { return false; }
        if self.no_persona.as_ref().is_some_and(|n| c.attached.iter().any(|a| g.cards.get(&a.1).is_some_and(|x| low(&x.def.name) == *n))) { return false; }
        if self.under.as_ref().is_some_and(|(k, n)| c.attached.iter().filter(|a| a.0 == *k).count() < *n) { return false; }
        if self.trigger.is_some() && c.def.trigger != self.trigger { return false; }
        if self.other && uid == src || self.is_self && uid != src || self.not_uids.contains(&uid) { return false; }
        let vg = g.vanguard(c.owner);
        if self.grade_le_vg && vg.is_none_or(|v| grade > g.grade_of(v)) { return false; }
        if self.theirs.is_some_and(|t| t != g.cards.get(&src).is_some_and(|s| s.owner != c.owner)) { return false; }
        if self.not_vg_name && g.units_in(c.owner, "VC").iter().any(|v| g.same_name(*v, uid)) { return false; }
        if self.name_of.as_ref().is_some_and(|f| !g.units_in(c.owner, "field").iter().any(|v| *v != uid && g.same_name(*v, uid) && f.matches(g, src, *v))) { return false; }
        if self.same_name_as_vg && !g.units_in(c.owner, "VC").iter().any(|v| g.same_name(*v, uid)) { return false; }
        if self.other_name && g.same_name(src, uid) { return false; }
        if self.one_clan && only.is_none() && (c.def.clan.is_empty() || c.def.clan.contains('/') || c.def.rules.all_clans) { return false; }
        if self.in_legion && !g.in_legion(uid) { return false; }
        if self.circle.is_some() && self.circle != c.circle { return false; }
        if self.middle_column && g.column(uid) != Some(0) { return false; }
        if self.booster && g.booster() != Some(uid) { return false; }
        if self.same_name_as_self && !g.same_name(src, uid) { return false; }
        if let Some(f) = self.front {
            if c.circle.as_deref().map(is_front_circle) != Some(f) { return false; }
        }
        if self.columns.as_ref().is_some_and(|v| !g.column(uid).is_some_and(|x| v.contains(&x))) { return false; }
        if self.same_row {
            let mine = g.last_circle(src).map(is_front_circle);
            if mine.is_none() || c.circle.as_deref().map(is_front_circle) != mine { return false; }
        }
        if self.name_on_field && !(0..2).any(|p| g.units_in(p, "field").iter().any(|u| *u != uid && g.same_name(*u, uid))) { return false; }
        if self.same_column {
            let mine = g.last_column(src);
            if mine.is_none() || g.column(uid) != mine { return false; }
        }
        if self.other_column {
            let (mine, its) = (g.last_column(src), g.column(uid));
            if mine.is_none() || its.is_none() || its == mine { return false; }
        }
        for (z, want) in [(self.name_in, true), (self.name_not_in, false)] {
            let Some(z) = z else { continue; };
            let me = g.cards.get(&src).map(|s| s.owner).unwrap_or(c.owner);
            // a face-down card has no name to compare
            if list(g, me, z, &CardFilter { face_up: (z == Zone::Bind).then_some(true), ..Default::default() }, src).iter().any(|u| *u != uid && g.same_name(*u, uid)) != want { return false; }
        }
        if self.rest.is_some_and(|r| r != c.rest) { return false; }
        if self.face_up.is_some_and(|f| f != c.face_up) { return false; }
        let text = || c.def.text.to_lowercase();
        if self.words.iter().any(|w| !text().contains(w.as_str())) || self.not_words.iter().any(|w| text().contains(w.as_str())) { return false; }
        if !self.types.is_empty() {
            let race = c.def.race.to_lowercase();
            if !self.types.iter().any(|t| race.contains(t.as_str()) || (race.trim_matches('-').is_empty() && c.def.is_order() && (name.contains(t.as_str()) || text().contains(&format!("({}", t))))) { return false; }
        }
        if self.icon.as_ref().is_some_and(|i| if i == "clan" { c.def.clan.trim_matches('-').is_empty() } else { c.def.icon != *i }) { return false; }
        if self.declared && !g.is_declared(uid) { return false; }
        if self.states.iter().any(|s| !g.has_flag(uid, s)) || self.not_states.iter().any(|s| g.has_flag(uid, s)) { return false; }
        let on_mark = |m: &String| c.circle.as_deref().is_some_and(|cn| g.marks_on(c.owner, cn, m) > 0);
        if self.marker.as_ref().is_some_and(|m| !on_mark(m)) || self.no_marker.as_ref().is_some_and(on_mark) { return false; }
        if self.token.is_some_and(|t| t != (c.def.pseudo.as_deref() == Some("token"))) { return false; }
        if self.power_min.is_some() || self.power_max.is_some() {
            let pw = if c.zone == "field" { g.power_of(uid, true) } else { c.def.power };
            if self.power_min.is_some_and(|m| pw < m) || self.power_max.is_some_and(|m| pw > m) { return false; }
        }
        if self.critical_min.is_some_and(|m| (g.critical_of(uid) as i64) < m as i64) { return false; }
        if self.odd_grade.is_some_and(|o| (grade % 2 != 0) != o) { return false; }
        if self.in_soul_name && !g.players[c.owner].soul.iter().any(|s| g.same_name(*s, uid)) { return false; }
        if let Some(by) = self.placed {
            let now = c.came.as_ref().is_some_and(|(turn, _, cause)| *turn == g.turn as u32 && (by == 0 || cause.and_then(|u| g.cards.get(&u)).is_some_and(|k| g.cards.get(&src).is_some_and(|s| s.owner == k.owner))));
            if !now || self.placed_from.is_some_and(|z| !c.came.as_ref().is_some_and(|x| x.1.eq_ignore_ascii_case(z.key()))) { return false; }
        }
        if self.attacker_rg && !g.battle.as_ref().is_some_and(|b| g.zone_of(b.attacker) == "RC") { return false; }
        if self.armed.as_ref().is_some_and(|f| !c.attached.iter().any(|a| f.matches(g, src, a.1))) { return false; }
        if self.twin_name && !g.units_in(c.owner, "field").iter().any(|u| *u != uid && g.same_name(*u, uid)) { return false; }
        if self.not_attacked || self.attacked {
            let under_attack = g.battle.as_ref().is_some_and(|b| b.targets.contains(&uid)) && g.in_battle(uid);
            if under_attack != self.attacked { return false; }
        }
        true
    }

    /// Fill in "the same name as that card" once the card is known.
    pub fn bind(&self, g: &GameState, me: usize, src: u64, env: &Env) -> CardFilter {
        let mut f = self.clone();
        for x in &mut f.any_of { *x = x.bind(g, me, src, env); }
        // "other than the chosen unit"
        if f.not_chosen { f.not_uids.extend(env.that()); }
        // "another unit with the same card name as that unit": other than that one, not than this card
        let twin = f.other && (f.same_name_as_chosen || matches!(f.like, Some((_, Like::Name))));
        if twin { f.other = false; }
        if f.column_of_chosen {
            // the column named, or that of the last unit chosen, or of the unit this is about
            let from = env.sel.iter().chain(env.event.iter().map(|e| &e.1)).find_map(|u| env.places.get(u).copied().or_else(|| g.column(*u)));
            f.columns = Some(env.column.or(from).into_iter().collect());
        }
        if let Some((verb, like)) = f.like.take() {
            let v = env.of_or_event(verb);
            if twin { f.not_uids.extend(&v); }
            let grades: Vec<i32> = v.iter().map(|u| g.grade_of(*u)).collect();
            let names: Vec<String> = v.iter().flat_map(|u| g.names_of(*u)).collect();
            let mut exact = |n: i32| { f.grade_min = Some(n); f.grade_max = Some(n); };
            match (like, v.is_empty()) {
                (Like::OtherName, _) => f.not_names.extend(names),
                (_, true) => f.names = vec!["?".into()],
                (Like::Name, _) => f.names = names,
                (Like::GradeSum, _) => exact(grades.iter().sum()),
                (Like::GradePlus(k), _) => exact(grades[0] + k),
                (Like::Grade, _) => if grades.iter().all(|x| *x == grades[0]) { exact(grades[0]) } else { f.any_of = grades.iter().map(|n| CardFilter { grade_min: Some(*n), grade_max: Some(*n), ..Default::default() }).collect() },
                (Like::LessGrade, _) => f.grade_max = grades.iter().max().map(|x| x - 1),
                (Like::LessEqGrade, _) => f.grade_max = grades.iter().max().copied(),
                (Like::Column, _) => f.columns = Some(v.iter().filter_map(|u| env.places.get(u).copied().or_else(|| g.column(*u))).collect()),
            }
        }
        if let Some((cmp, per)) = f.grade_by.take() {
            let n = per.value(g, me, src, env) as i32;
            if cmp != Cmp::Ge { f.grade_max = Some(f.grade_max.map_or(n, |m| m.min(n))); }
            if cmp != Cmp::Le { f.grade_min = Some(f.grade_min.map_or(n, |m| m.max(n))); }
        }
        if std::mem::take(&mut f.race_of_vg) {
            let of = g.vanguard(me).map(|v| low(&g.cards[&v].def.race)).unwrap_or_default();
            f.groups = of.split('/').map(|r| r.trim().to_string()).filter(|r| !r.is_empty()).collect();
            if f.groups.is_empty() { f.names = vec!["?".into()]; }
        }
        if let Some((_, per)) = &mut f.total { **per = Per::just(per.value(g, me, src, env)); }
        if let Some((cmp, what, printed)) = f.power_by.take() {
            let u = if what == "self" { Some(src) } else { env.last().first().copied() };
            let n = u.map(|u| if printed { g.cards.get(&u).map_or(0, |c| c.def.power) } else { g.power_now(u) }).unwrap_or(0);
            if cmp != Cmp::Ge { f.power_max = Some(n); }
            if cmp != Cmp::Le { f.power_min = Some(n); }
        }
        if f.same_name_as_chosen {
            f.names = env.that().iter().flat_map(|u| g.names_of(*u)).collect();
            if f.names.is_empty() { f.names.push("?".into()); }
            if twin { f.not_uids.extend(env.that()); }
        }
        if f.same_grade_as_chosen {
            let gr = env.that().first().map(|u| g.grade_of(*u)).unwrap_or(-99);
            f.grade_min = Some(gr);
            f.grade_max = Some(gr);
        }
        if let Some(k) = f.grade_plus_of_chosen {
            let gr = env.that().first().map(|u| g.grade_of(*u)).unwrap_or(-99) + k;
            f.grade_min = Some(gr);
            f.grade_max = Some(gr);
        }
        f
    }

    /// short description for prompts

    /// In words, for reasons, costs and questions.
    pub fn describe(&self) -> String { self.described(false) }
    /// The same for more than one: "cards with "Dimensional Robo" in their names".
    pub fn described(&self, many: bool) -> String {
        let quoted = |names: &[String]| format!("\"{}\"", titled(names, "\" or \""));
        let (its_name, is_not) = if many { ("their names", "that are not") } else { ("its name", "that is not") };
        let grades = |a: Option<i32>, b: Option<i32>| match (a, b) {
            (Some(a), Some(b)) if a == b => format!("grade {} ", a),
            (Some(a), _) => format!("grade {}+ ", a),
            (_, Some(b)) => format!("grade {} or less ", b),
            _ => String::new(),
        };
        let mut s: String = [
            (self.other, "other "), (self.theirs == Some(true), "opposing "), (self.rest == Some(true), "resting "), (self.rest == Some(false), "standing "),
            (self.front == Some(true), "front-row "), (self.front == Some(false), "back-row "), (self.glitter, "[Glitter] "), (self.token == Some(true), "token "),
        ].iter().filter(|x| x.0).map(|x| x.1).collect();
        if !self.states.is_empty() { s.push_str(&format!("{} ", titled(&self.states, " "))); }
        s.push_str(&grades(self.grade_min, self.grade_max));
        if let Some(odd) = self.odd_grade { s.push_str(if odd { "odd grade " } else { "even grade " }); }
        if let Some(up) = self.face_up { s.push_str(if up { "face-up " } else { "face-down " }); }
        if !self.groups.is_empty() { s.push_str(&format!("<{}> ", titled(&self.groups, "> or <"))); }
        if let Some(t) = self.trigger { s.push_str(&format!("{} trigger ", t.label().to_lowercase())); }
        s.push_str(match self.kind {
            Some(Kind::Order) | Some(Kind::NormalOrder) | Some(Kind::SetOrder) | Some(Kind::BlitzOrder) => "order",
            Some(Kind::TriggerUnit) if self.trigger.is_none() => "trigger unit",
            Some(Kind::NormalUnit) => "normal unit",
            Some(Kind::Sentinel) => "sentinel",
            Some(Kind::GUnit) => "G unit",
            Some(Kind::GGuardian) => "G guardian",
            _ => "card",
        });
        if many { s.push('s'); }
        if let Some(i) = &self.icon { s.push_str(&format!(" with the {} icon", titled(std::slice::from_ref(i), ""))); }
        if !self.types.is_empty() { s = s.replacen("card", &format!("{} card", titled(&self.types, " or ")), 1); }
        if !self.words.is_empty() { s.push_str(&format!(" with {}", self.words.join(", "))); }
        let any: Vec<String> = self.any_of.iter().map(|a| a.described(many)).collect();
        if matches!(s.as_str(), "card" | "cards") && !any.is_empty() { s = any.join(" or "); } else { for a in any { s.push_str(&format!(" / {}", a)); } }
        match self.distinct { Some(Distinct::Names) => s.push_str(" with different names"), Some(Distinct::Grades) => s.push_str(" with different grades"), Some(Distinct::SameName) => s.push_str(" with the same name"), _ => {} }
        if !self.names.is_empty() { s.push_str(&format!(" {}", quoted(&self.names))); }
        if !self.name_has.is_empty() { s.push_str(&format!(" with {} in {}", quoted(&self.name_has), its_name)); }
        if self.same_name_as_vg { s.push_str(" with the same name as your vanguard"); }
        if self.same_name_as_self { s.push_str(" with the same name as this card"); }
        let mut add = |text: String| { s.push(' '); s.push_str(&text); };
        if let Some(n) = self.power_min { add(format!("with power {} or greater", n)); }
        if let Some(n) = self.power_max { add(format!("with power {} or less", n)); }
        if let Some(n) = self.critical_min { add(format!("with critical {} or greater", n)); }
        if let Some(n) = self.printed_min { add(format!("with original power {} or greater", n)); }
        if let Some(n) = self.printed_max { add(format!("with original power {} or less", n)); }
        if let Some(n) = self.printed_critical { add(format!("with original critical {}", n)); }
        if let Some((what, n)) = &self.under {
            let what = match what.as_str() { "dress" => "originalDress", "arms" => "Arms", "persona" => "Persona Gauges", "gauge" => "gauges", w => w };
            add(match self.under_max { Some(m) if *n == 0 => format!("with {} or fewer {}", m, what), Some(m) if m == *n => format!("with exactly {} {}", n, what), _ => format!("with {} or more {}", n, what) });
        }
        if let Some((cmp, n)) = self.total.as_ref().filter(|t| t.1.parts.is_empty() && t.1.what == Counted::Cards).map(|t| (t.0, t.1.plus)) {
            add(format!("with grades adding up to {}{}", n, match cmp { Cmp::Ge => " or greater", Cmp::Le => " or less", _ => "" }));
        }
        if let Some(n) = self.not_grade { add(format!("{} grade {}", is_not, n)); }
        if !self.not_groups.is_empty() { add(format!("{} <{}>", is_not, titled(&self.not_groups, "> or <"))); }
        if !self.not_names.is_empty() { add(format!("other than {}", quoted(&self.not_names))); }
        if !self.not_has.is_empty() { add(format!("without {} in {}", quoted(&self.not_has), its_name)); }
        if !self.not_words.is_empty() { add(format!("without {}", self.not_words.join(", "))); }
        if !self.not_states.is_empty() { add(format!("{} {}", is_not, titled(&self.not_states, " or "))); }
        if let Some(m) = self.marker.as_ref().filter(|m| *m != "*") { add(format!("on a circle with a {} marker", titled(std::slice::from_ref(m), ""))); }
        if let Some(m) = &self.no_marker { add(format!("on a circle without a {} marker", titled(std::slice::from_ref(m), ""))); }
        if let Some(f) = &self.armed { add(format!("armed with a {}", f.describe())); }
        if let Some(z) = self.name_in { add(format!("with the name of a card in {}", z.label())); }
        if let Some(z) = self.name_not_in { add(format!("without the name of a card in {}", z.label())); }
        for (on, text) in [
            (self.one_clan, "with only one clan"), (self.in_legion, "in Legion"), (self.persona, "with Persona Ride"), (self.not_sentinel, "that is not a sentinel"), (self.token == Some(false), "that is not a token"),
            (self.power_changed, "whose power is not its original power"), (self.same_column, "in the same column"), (self.other_column, "in another column"), (self.same_row, "in the same row"),
            (self.middle_column, "in the middle column"), (self.side == Some('L'), "on the left"), (self.side == Some('R'), "on the right"), (self.other_name, "with another name than this card"),
            (self.not_vg_name, "with another name than your vanguard"), (self.grade_le_vg, "of your vanguard's grade or less"), (self.grade_ge_vg, "of your vanguard's grade or greater"),
            (self.in_soul_name, "with the name of a card in your soul"), (self.name_on_field, "with the name of another unit on the field"), (self.twin_name, "with the name of another unit of yours"),
            (self.booster, "that is boosting"), (self.boosted_by_me, "boosted by this unit"), (self.attacking, "that is attacking"), (self.attacked, "that is being attacked"), (self.not_attacked, "that is not being attacked"),
            (self.from_ride, "from the ride deck"), (self.placed.is_some(), "placed this turn"), (self.marker.as_deref() == Some("*"), "on a circle with a marker"), (self.declared, "of what was declared"),
            (self.lowest == Some(true), "with the lowest power"), (self.lowest == Some(false), "with the highest power"),
        ] { if on { add(text.into()); } }
        s
    }
}

/// names are compared in lower case; show them with capitals again
fn titled(names: &[String], sep: &str) -> String {
    let up = |w: &str| if matches!(w, "of" | "the" | "and" | "from" | "to" | "in" | "with") { w.to_string() } else { w.chars().take(1).flat_map(char::to_uppercase).chain(w.chars().skip(1)).collect::<String>() };
    names.iter().map(|n| n.trim_start_matches('~').split(' ').map(up).collect::<Vec<_>>().join(" ")).collect::<Vec<_>>().join(sep)
}

const KNOWN_CLANS: &[&str] = &[
    "royal paladin", "oracle think tank", "shadow paladin", "gold paladin", "angel feather", "genesis", "kagero", "nubatama", "tachikaze",
    "murakumo", "narukami", "nova grappler", "dimension police", "link joker", "etranger", "dark irregulars", "spike brothers", "pale moon",
    "gear chronicle", "granblue", "bermuda triangle", "aqua force", "megacolony", "great nature", "neo nectar",
];

/// All cards a player has in a zone that match a filter.
fn members(g: &GameState, who: usize, zone: Zone, src: u64) -> Vec<u64> {
    match zone {
        Zone::Field => g.units_in(who, "field"),
        Zone::VC => g.units_in(who, "VC"),
        Zone::RC => g.units_in(who, "RC"),
        Zone::AnyEquip => g.units_in(who, "field").into_iter().flat_map(|u| g.attached(u, "gauge")).collect(),
        Zone::Dress | Zone::EquipGauge | Zone::ArmsZone => g.attached(src, match zone { Zone::Dress => "dress", Zone::ArmsZone => "arms", _ => "gauge" }),
        Zone::Hand => g.spare_hand(who),
        z => g.players[who].zone_vec(z.key()).cloned().unwrap_or_default(),
    }
}

/// Is this card one of `list`? Looks at no other card if it can.
fn listed(g: &GameState, who: usize, zone: Zone, f: &CardFilter, src: u64, uid: u64) -> bool {
    if f.lowest.is_some() { return list(g, who, zone, f, src).contains(&uid); }
    members(g, who, zone, src).contains(&uid) && f.matches(g, src, uid)
}

pub fn list(g: &GameState, who: usize, zone: Zone, f: &CardFilter, src: u64) -> Vec<u64> {
    let mut all: Vec<u64> = members(g, who, zone, src).into_iter().filter(|&u| f.matches(g, src, u)).collect();
    if let Some(low) = f.lowest {
        let best = all.iter().map(|u| g.power_now(*u)).reduce(|a, b| if low { a.min(b) } else { a.max(b) });
        all.retain(|u| Some(g.power_now(*u)) == best);
    }
    all
}

/// How many cards count once "with different names" and the like is respected.
pub fn amount(g: &GameState, v: &[u64], d: Option<Distinct>) -> usize {
    let mut groups: std::collections::HashMap<String, usize> = Default::default();
    for u in v {
        let k = match d { Some(Distinct::Grades | Distinct::SameGrade) => g.grade_of(*u).to_string(), Some(Distinct::Triggers) => format!("{:?}", g.cards[u].def.trigger), _ => g.cards[u].def.name.to_lowercase() };
        *groups.entry(k).or_default() += 1;
    }
    match d { None => v.len(), Some(Distinct::Names | Distinct::Grades | Distinct::Triggers) => groups.len(), _ => groups.values().copied().max().unwrap_or(0) }
}

pub fn count_of(g: &GameState, who: usize, zone: Zone, f: &CardFilter, src: u64) -> usize { amount(g, &list(g, who, zone, f, src), f.distinct) }

/// An amount that is counted when the effect gets there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Per { pub parts: Vec<(Side, Zone, CardFilter)>, pub what: Counted, pub div: usize, pub plus: i64, pub max: Option<usize> }

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Counted { Cards, /// cards just chosen, retired, revealed ...
    Chosen, Marks(Side, String), GradeSum, OpenCircles, VgGrade(Side), VgCritical, VgDrive, Battles, Energy,
    /// empty (RC) of either player, in both rows or one
    OpenOf(Side, Option<bool>), AttackerGrade,
    /// empty (RC), and the (GC) if nothing is there
    OpenAll(Side),
    /// cards this effect moved that way ("last": the ones just chosen or moved), and the sum of their grades
    Moved(&'static str), Grades(&'static str),
    /// the Power printed on cards this effect moved that way, in thousands
    Printed(&'static str),
    /// Power this unit got from this effect, and its Shield; both in thousands
    Gained, SelfShield,
    Arcana(Option<String>), SelfCritical, SelfAttached(&'static str),
    /// so many times another amount
    Times(usize, Box<Per>),
    /// cards of mine something happened to this turn
    ThisTurn(&'static str),
    /// how often something happened this turn
    Past(Box<PastQuery>) }

impl Per {
    /// a fixed number
    pub fn just(n: i64) -> Per { Per { parts: vec![], what: Counted::Cards, div: 1, plus: n, max: None } }
    pub fn cards(who: Side, zone: Zone, f: CardFilter) -> Per { Per { parts: vec![(who, zone, f)], what: Counted::Cards, div: 1, plus: 0, max: None } }
    pub fn value(&self, g: &GameState, me: usize, src: u64, env: &Env) -> i64 {
        let all = || self.parts.iter().flat_map(|(w, z, f)| list(g, side(me, *w), *z, &f.bind(g, me, src, env), src)).collect::<Vec<u64>>();
        let n = match &self.what {
            Counted::Cards => self.parts.iter().map(|(w, z, f)| count_of(g, side(me, *w), *z, &f.bind(g, me, src, env), src)).sum(),
            Counted::Chosen => match self.parts.first() { Some((_, _, f)) => amount(g, &env.last().iter().copied().filter(|u| f.matches(g, src, *u)).collect::<Vec<_>>(), f.distinct), None => env.last().len() },
            Counted::Marks(w, m) => g.marks_total(side(me, *w), m),
            Counted::GradeSum => all().iter().map(|u| g.grade_of(*u).max(0) as usize).sum(),
            Counted::OpenCircles => g.open_circles(me).len(),
            Counted::VgGrade(w) => g.vanguard(side(me, *w)).map(|v| g.grade_of(v).max(0) as usize).unwrap_or(0),
            Counted::VgCritical => g.vanguard(me).map(|v| g.critical_of(v).max(0) as usize).unwrap_or(0),
            Counted::VgDrive => g.vanguard(me).map(|v| g.drive_of(v).max(0) as usize).unwrap_or(0),
            Counted::Battles => g.battles,
            Counted::Energy => g.players[me].energy,
            Counted::Arcana(n) => g.arcana_count(me, n.as_deref()),
            Counted::OpenOf(w, row) => g.open_circles(side(me, *w)).iter().filter(|c| row.is_none_or(|r| is_front_circle(c) == r)).count(),
            Counted::OpenAll(w) => { let p = side(me, *w); g.open_circles(p).len() + usize::from(g.players[p].gc.is_empty()) }
            Counted::Past(q) => q.count(g, me, src),
            Counted::Moved(v) => { let f = self.parts.first().map(|p| p.2.clone()).unwrap_or_default(); amount(g, &env.of(v).into_iter().filter(|u| f.matches(g, src, *u)).collect::<Vec<_>>(), f.distinct) }
            Counted::Grades(v) => env.of(v).iter().map(|u| g.paid_grades(v, *u).iter().copied().max().unwrap_or(0).max(g.grade_of(*u)).max(0) as usize).sum(),
            Counted::Printed(v) => env.of(v).iter().filter_map(|u| g.cards.get(u)).map(|c| (c.def.power.max(0) / 1000) as usize).sum(),
            Counted::ThisTurn(v) => g.players[me].turn_log.iter().filter(|x| x.0 == *v).count(),
            Counted::Times(k, p) => k * p.value(g, me, src, env).max(0) as usize,
            Counted::Gained => (env.gained.max(0) / 1000) as usize,
            Counted::SelfShield => (g.shield_of(src).max(0) / 1000) as usize,
            Counted::SelfCritical => g.critical_of(src).max(0) as usize,
            Counted::SelfAttached(k) => g.attached(src, k).len(),
            Counted::AttackerGrade => g.battle.as_ref().map(|b| g.grade_of(b.attacker).max(0) as usize).unwrap_or(0),
        };
        let n = (n / self.div.max(1)) as i64 + self.plus;
        n.clamp(0, self.max.unwrap_or(99) as i64)
    }
    /// can be watched all the time by a [CONT]
    /// about cards this effect has handled: unknown before it starts
    pub fn of_env(&self) -> bool { matches!(self.what, Counted::Chosen | Counted::Moved(_) | Counted::Grades(_) | Counted::Printed(_) | Counted::Gained) }
    pub fn steady(&self) -> bool { !self.of_env() && self.what != Counted::SelfCritical && self.what != Counted::SelfShield && self.what != Counted::VgCritical && self.what != Counted::VgDrive && self.parts.iter().all(|p| p.2.power_min.is_none() && p.2.power_max.is_none()) }
}

/// Stands for "the same number", worked out by `Step::Amount` just before.
pub const SAME: usize = 7777;

/// Card names for comparing: small letters, and inner quotes as in the texts.
fn ticket_key(ticket: &str, from: &str) -> String { format!("ticket:{}:{}", low(ticket), low(from)) }

pub fn low(name: &str) -> String { name.to_lowercase().replace('"', "'") }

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
    /// a counted amount compared with a number
    Num { per: Per, cmp: Cmp, n: i64 },
    /// a counted amount compared with another
    Nums { a: Per, cmp: Versus, b: Per },
    Status(String),
    World(Vec<&'static str>),
    /// "if you put a card with ... into your hand"
    DidCards { verb: Option<&'static str>, filter: CardFilter, n: usize, cmp: Cmp },
    /// "if you called a ... this turn"
    /// the drive checks of this battle revealed such cards
    BattleReveal { filter: CardFilter, n: usize },
    /// the event moved the card to this zone
    EvTo(Vec<Zone>),
    PersonaThisFight,
    /// the card revealed is the one, or of the kind, the player declared
    Declared,
    /// this order is part of an Alchemagic
    Alchemagic,
    /// no AUTO ability of a card with this card's name has resolved this turn
    AutoFirst,
    /// "you did not get an Imaginary Gift this fight"
    NoGift,
    /// the attacking unit has that much critical, and not only from triggers
    AttackerCrit { n: i32, own: bool },
    /// Energy-Blast paid this turn: for one cost, or for all costs of this unit
    EnergyPaid { n: usize, total: bool, by: Option<Box<CardFilter>> },
    /// one of the cards this effect moved that way came from that zone
    MovedFrom { verb: &'static str, zone: Zone },
    TurnCards { verb: &'static str, filter: CardFilter, n: usize, cmp: Cmp },
    /// about the card just revealed or chosen
    Picked(CardFilter),
    AttackerIs { who: Side, filter: CardFilter },
    AllAre { zone: Zone, filter: CardFilter },
    Not(Box<Cond>),
    Marks { name: String, n: usize },
    SelfDid(&'static str, bool),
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
    /// every other rear-guard in this unit's row has another card name than it
    RowUnique,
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
    /// "if this unit was placed from drop this turn"
    /// `by`: 0 anything, 1 the ability of a card of mine, 2 of my vanguard
    SelfPlaced { from: Option<Zone>, by: u8 },
    /// this unit stands on a circle beyond the six printed ones
    OnExtra,
    /// my marker of that name lies in this unit's column
    MarkColumn(String),
    /// this unit was chosen by the ability of such a card this turn
    ChosenBy(CardFilter),
    /// the ability of such a card soul-blasted four or more at once this turn
    BigSoulBlast(CardFilter),
    /// the attacking unit has attacked so often this turn
    AttackerTimes(usize),
    /// put on its circle this turn by the ability of such a card of mine, or of any card
    PlacedBy(Option<CardFilter>),
    /// it rode such a unit this turn
    RodeFrom(CardFilter),
    /// a card named like this one put such a ticket into my hand in this fight
    GotTicket(String),
    /// a [Divine Skill] was used in this fight
    UsedDivine,
    /// so many times this turn
    Past { q: PastQuery, cmp: Cmp, n: usize },
    /// the unit attacked in this battle
    AttackedIs { who: Side, filter: CardFilter },
    /// done to pay the cost of such a card, or (`true`) of the vanguard
    EvCost(Option<Side>, CardFilter, bool),
    /// what the card was like before it left, or how it was put there
    EvWas(String),
    /// it left a circle in this unit's column
    EvWasColumn,
    /// it took the place of a token (with a name, with so much power)
    EvOverToken(Option<String>, i64),
    /// it took the place of such a unit of mine
    EvOver(CardFilter),
    /// it happened to this very card
    EvSelf,
    /// it happened to the unit this card is attached to
    EvHost,
    EvIs(&'static str),
    // about what this effect has done so far
    Did(bool),
    DidVerb(&'static str, bool),
    Any(Vec<Cond>),
}

impl Cond {
    pub fn holds(&self, g: &GameState, me: usize, src: u64, ev: &EventData, env: &Env) -> bool {
        let yes = self.is_so(g, me, src, ev, env);
        #[cfg(test)]
        tally::note(self, g, src, ev, yes);
        yes
    }

    fn is_so(&self, g: &GameState, me: usize, src: u64, ev: &EventData, env: &Env) -> bool {
        let opp = 1 - me;
        match self {
            Cond::MyTurn => g.turn_player == me,
            Cond::OppTurn => g.turn_player != me,
            Cond::LimitBreak(n) => g.players[me].damage.len() >= *n || g.has_flag(src, "lb_free"),
            Cond::GenerationBreak(n) => g.gb_count(me) >= *n,
            Cond::Count { who, zone, filter, cmp, n } => {
                let c = count_of(g, side(me, *who), *zone, &filter.bind(g, me, src, env), src);
                match cmp { Cmp::Ge => c >= *n, Cmp::Le => c <= *n, Cmp::Eq => c == *n }
            }
            Cond::MoreRearsThanOpp => g.units_in(me, "RC").len() > g.units_in(opp, "RC").len(),
            Cond::Energy(n) => g.players[me].energy >= *n,
            Cond::Num { per, cmp, n } => { let v = per.value(g, me, src, env); match cmp { Cmp::Ge => v >= *n, Cmp::Le => v <= *n, Cmp::Eq => v == *n } }
            Cond::Nums { a, cmp, b } => cmp.test(a.value(g, me, src, env) as usize, b.value(g, me, src, env) as usize),
            Cond::Status(s) => g.players[me].status.contains_key(s),
            Cond::World(w) => w.contains(&g.world(me)),
            Cond::DidCards { verb, filter, n, cmp } => {
                let cards: Vec<u64> = match verb { Some(v) => env.moved(v), None => env.last() }.into_iter().filter(|u| filter.matches_as(g, src, *u, verb.map_or(&[], |v| g.paid_grades(v, *u)))).collect();
                let c = amount(g, &cards, filter.distinct);
                match cmp { Cmp::Ge => c >= *n, Cmp::Le => c <= *n, Cmp::Eq => c == *n }
            }
            Cond::BattleReveal { filter, n } => g.battle.as_ref().is_some_and(|b| b.checked.iter().filter(|u| filter.matches(g, src, **u)).count() >= *n),
            Cond::EvTo(z) => ev.by.as_deref().is_some_and(|b| z.iter().any(|z| z.key() == b)),
            Cond::AutoFirst => { let name = |u: &u64| g.cards.get(u).map(|c| low(&c.def.name)); !g.players[me].turn_log.iter().any(|x| x.0 == "auto" && name(&x.1) == name(&src)) }
            Cond::Declared => { let v = env.of("revealed"); let v = if v.is_empty() { env.last().to_vec() } else { v }; v.first().is_some_and(|u| g.is_declared(*u)) }
            Cond::Alchemagic => g.alchemagic,
            Cond::PersonaThisFight => g.players[me].fight_used.contains("persona rode"),
            Cond::NoGift => g.players[me].gift_clan.is_none(),
            Cond::AttackerCrit { n, own } => g.battle.as_ref().is_some_and(|b| {
                let Some(c) = g.cards.get(&b.attacker) else { return false; };
                let by_trigger: i32 = c.mods.iter().filter(|m| m.mods.flags.iter().any(|f| f == "by trigger")).map(|m| m.mods.critical).sum();
                let now = g.critical_of(b.attacker);
                now >= *n && (!own || c.def.critical >= 2 || now - by_trigger > c.def.critical)
            }),
            Cond::EnergyPaid { n, total, by } => {
                let paid: Vec<usize> = g.past.iter().filter(|x| x.what == "energy" && g.cards.get(&x.uid).is_some_and(|c| c.owner == me) && match by { None => true, Some(f) => f.matches(g, src, x.uid) }).filter_map(|x| x.to.parse().ok()).collect();
                if *total { paid.iter().sum::<usize>() >= *n } else { paid.iter().any(|p| p >= n) }
            }
            Cond::MovedFrom { verb, zone } => env.of(verb).iter().any(|u| env.was_in.get(u).is_some_and(|z| z == zone.key())),
            Cond::TurnCards { verb, filter, n, cmp } => {
                let v: Vec<u64> = g.players[me].turn_log.iter().filter(|x| x.0 == *verb && filter.matches(g, src, x.1)).map(|x| x.1).collect();
                let c = amount(g, &v, filter.distinct);
                match cmp { Cmp::Ge => c >= *n, Cmp::Le => c <= *n, Cmp::Eq => c == *n }
            }
            Cond::Picked(f) => { let mut v = env.last(); if v.is_empty() && env.done.is_empty() { v.extend(ev.card); } !v.is_empty() && v.iter().any(|u| f.matches(g, src, *u)) }
            Cond::AttackerIs { who, filter } => g.battle.as_ref().is_some_and(|b| g.cards.get(&b.attacker).is_some_and(|c| c.owner == side(me, *who)) && filter.matches(g, src, b.attacker)),
            Cond::AllAre { zone, filter } => { let v = list(g, me, *zone, &CardFilter::default(), src); !v.is_empty() && v.iter().all(|u| filter.matches(g, src, *u)) }
            Cond::Not(c) => !c.holds(g, me, src, ev, env),
            Cond::Marks { name, n } => g.marks_total(me, name) >= *n,
            Cond::SelfDid(w, b) => g.cards.get(&src).is_some_and(|c| c.flags.contains(*w)) == *b,
            Cond::SelfBoosted => g.battle.as_ref().is_some_and(|b| b.attacker == src) && g.booster().is_some(),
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
            Cond::RowUnique => g.cards.get(&src).and_then(|c| c.circle.clone()).is_some_and(|cn| {
                let front = is_front_circle(&cn);
                g.units_in(me, "RC").into_iter().filter(|u| *u != src && g.cards[u].circle.as_deref().is_some_and(|c| is_front_circle(c) == front)).all(|u| !g.same_name(u, src))
            }),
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
            // a unit that has left the field is asked how it stood there
            Cond::EvCard(f) => ev.card.is_some_and(|u| if !ev.was.is_empty() && g.cards.get(&u).is_some_and(|c| c.zone != "field") { f.fitted(g, src, u, &ev.was) } else { f.matches(g, src, u) }),
            // "when your rear-guard is retired": one that has left was there until then
            Cond::EvCardOn(z) => ev.card.is_some_and(|u| {
                let left = ev.from.as_deref().filter(|_| g.cards.get(&u).is_some_and(|c| c.zone != "field"));
                z.iter().any(|z| on_zone(g, u, *z) || match z { Zone::VC => left == Some("VC"), Zone::RC => left == Some("RC"), Zone::GC => left == Some("GC"), Zone::Field => matches!(left, Some("VC" | "RC")), _ => false })
            }),
            Cond::EvTarget { vg_only, filter } => {
                // a rear-guard already retired by the hit was not a vanguard
                let one = |u: &u64| (!*vg_only || on_zone(g, *u, Zone::VC)) && filter.matches(g, src, *u);
                let all: &[u64] = g.battle.as_ref().map_or(&[], |b| &b.targets);
                match &ev.target {
                    // an attack on several units is one on each of them; hits come one by one
                    Some(t) if all.len() < 2 || !all.contains(t) || matches!(ev.name.as_str(), "hit" | "not_hit") => one(t),
                    _ => all.iter().any(one),
                }
            }
            Cond::EvBoosted { vg_only, filter } => ev.boosted.is_some_and(|u| (!*vg_only || on_zone(g, u, Zone::VC)) && filter.matches(g, src, u)),
            Cond::EvBy(f) => ev.by_uid.is_some_and(|u| f.fitted(g, src, u, &ev.by_was)),
            Cond::EvFrom(z) => z.iter().any(|z| ev.from.as_deref().is_some_and(|f| f.eq_ignore_ascii_case(z.key())) || (*z == Zone::RC && ev.from.as_deref() == Some("RC"))),
            Cond::EvCause(who, f) => ev.cause.is_some_and(|u| {
                who.is_none_or(|w| g.cards.get(&u).is_some_and(|c| c.owner == side(me, w))) && f.matches(g, src, u)
            }),
            Cond::EvCost(who, f, vg) => ev.cost.is_some_and(|u| {
                g.cards.get(&u).is_some_and(|c| who.is_none_or(|w| c.owner == side(me, w)) && (!vg || c.circle.as_deref() == Some("VC"))) && f.matches(g, src, u)
            }),
            Cond::EvWas(w) => ev.was.iter().any(|x| x == w),
            Cond::EvWasColumn => ev.was.iter().find_map(|x| x.strip_prefix("c:")?.parse().ok()).zip(g.last_column(src)).is_some_and(|(a, b): (i32, i32)| a == b),
            Cond::EvOverToken(name, min) => ev.over.as_ref().is_some_and(|o| o.power >= *min && o.token.as_ref().is_some_and(|t| name.as_ref().is_none_or(|n| t == n || t.strip_suffix(" token") == Some(n)))),
            Cond::EvOver(f) => ev.over.as_ref().is_some_and(|o| g.cards.get(&o.uid).is_some_and(|c| c.owner == me) && f.matches(g, src, o.uid)),
            Cond::EvCauseVg => ev.cause.is_some_and(|u| g.cards.get(&u).is_some_and(|c| c.circle.as_deref() == Some("VC"))),
            Cond::MarkColumn(m) => g.cards.get(&src).and_then(|c| c.circle.clone()).is_some_and(|cn| g.rc_circles(me).iter().any(|c| crate::engine::special::same_column(c, &cn) && g.marks_on(me, c, m) > 0) || cn == "VC" && g.marks_on(me, "VC", m) > 0),
            Cond::ChosenBy(f) => g.chosen_by.iter().any(|(u, by)| *u == src && f.matches(g, src, *by)),
            Cond::BigSoulBlast(f) => g.past.iter().any(|x| x.what == "soul-blast 4" && g.cards.get(&x.uid).is_some_and(|c| c.owner == me) && f.matches(g, src, x.uid)),
            Cond::AttackerTimes(n) => g.battle.as_ref().is_some_and(|b| g.past.iter().filter(|x| x.what == "attack" && x.uid == b.attacker).count() >= *n),
            Cond::PlacedBy(f) => g.cards.get(&src).and_then(|c| c.came.as_ref()).is_some_and(|(turn, _, by)| *turn == g.turn as u32 && by.is_some_and(|u| f.as_ref().is_none_or(|f| g.cards.get(&u).is_some_and(|c| c.owner == me) && f.matches(g, src, u)))),
            Cond::RodeFrom(f) => g.past.iter().any(|x| x.what == "rode over" && x.to == src.to_string() && f.matches(g, src, x.uid)),
            Cond::UsedDivine => g.players[me].fight_used.contains("divine"),
            Cond::GotTicket(t) => g.cards.get(&src).is_some_and(|c| g.players[me].fight_used.contains(&ticket_key(t, &c.def.name))),
            Cond::OnExtra => g.cards.get(&src).and_then(|c| c.circle.as_deref()).is_some_and(|c| !crate::engine::state::BASE_CIRCLES.contains(&c)),
            Cond::Past { q, cmp, n } => { let k = q.count(g, me, src); match cmp { Cmp::Ge => k >= *n, Cmp::Le => k <= *n, Cmp::Eq => k == *n } }
            Cond::AttackedIs { who, filter } => g.battle.as_ref().is_some_and(|b| b.targets.iter().any(|t| g.cards.get(t).is_some_and(|c| c.owner == side(me, *who)) && filter.matches(g, src, *t))),
            Cond::EvSelf => ev.card == Some(src),
            Cond::SelfPlaced { from, by } => g.cards.get(&src).and_then(|c| c.came.as_ref()).is_some_and(|(turn, f, cause)| {
                *turn == g.turn as u32 && from.is_none_or(|z| f.eq_ignore_ascii_case(z.key())) && match by { 0 => true, 1 => cause.is_some_and(|c| g.cards.get(&c).is_some_and(|c| c.owner == me)), _ => cause.is_some() && *cause == g.vanguard(me) }
            }),
            Cond::EvHost => ev.card.is_some() && ev.card == g.host_of(src),
            Cond::EvIs(n) => ev.name == *n,
            Cond::EvFromTag(w) => ev.from.as_deref() == Some(*w),
            Cond::EvByWord(w) => ev.by.as_deref() == Some(*w),
            Cond::Did(b) => env.did == *b,
            Cond::DidVerb(v, b) => env.done.iter().any(|d| d.0 == *v) == *b,
            Cond::Any(v) => v.iter().any(|c| c.holds(g, me, src, ev, env)),
        }
    }

    /// Conditions that read a unit's power would loop inside a [CONT]; none do
    /// today, but event-based ones make no sense there either.
    pub fn ok_for_cont(&self) -> bool {
        match self {
            Cond::Any(v) | Cond::All(v) => v.iter().all(|c| c.ok_for_cont()),
            Cond::Not(c) => c.ok_for_cont(),
            Cond::Num { per, .. } => per.steady(),
            Cond::Nums { a, b, .. } => a.steady() && b.steady(),
            Cond::DidCards { .. } | Cond::Picked(_) | Cond::EvTo(_) | Cond::EvSelf | Cond::EvHost => false,
            Cond::EvMine(_) | Cond::EvCard(_) | Cond::EvCardOn(_) | Cond::EvTarget { .. } | Cond::EvBoosted { .. }
            | Cond::EvBy(_) | Cond::EvFrom(_) | Cond::EvByWord(_) | Cond::EvFromTag(_) | Cond::EvCost(..) | Cond::EvWas(_) | Cond::EvWasColumn | Cond::EvOverToken(..) | Cond::EvOver(_) | Cond::EvCause(..) | Cond::EvIs(_) | Cond::EvCauseVg | Cond::Did(_) | Cond::DidVerb(..) => false,
            _ => true,
        }
    }
}

/// Test help: how often each condition of the cards was asked, and how often it was true.
/// One that never is, over thousands of games, is most likely looked up in the wrong place.
#[cfg(test)]
pub mod tally {
    use super::*;
    use std::cell::{Cell, RefCell};
    use std::collections::HashMap;
    /// (asked, true, the card it was first asked for)
    pub type Sums = HashMap<String, (u32, u32, String)>;
    thread_local! {
        pub static ON: Cell<bool> = const { Cell::new(false) };
        static SEEN: RefCell<HashMap<(usize, String), (u32, u32, String)>> = Default::default();
        static ALL: RefCell<Sums> = Default::default();
        static DONE: RefCell<Sums> = Default::default();
    }
    /// An ability has resolved: did anything change?
    pub fn did(g: &GameState, src: u64, text: &str, by_hand: bool, before: (u64, u64)) {
        if !ON.with(|o| o.get()) { return; }
        let now = g.look();
        let yes = now.0 != before.0 || now.1 != before.1 && !text.to_lowercase().contains("shuffle");
        DONE.with(|d| {
            let mut d = d.borrow_mut();
            let e = d.entry(format!("{}{}", if by_hand { "(partly by hand) " } else { "" }, text)).or_insert_with(|| (0, 0, g.cards.get(&src).map(|c| c.def.id.clone()).unwrap_or_default()));
            e.0 += 1;
            e.1 += yes as u32;
        });
    }
    pub fn take_done() -> Sums { DONE.with(|a| std::mem::take(&mut *a.borrow_mut())) }
    pub fn note(c: &Cond, g: &GameState, src: u64, ev: &EventData, yes: bool) {
        if !ON.with(|o| o.get()) { return; }
        SEEN.with(|s| {
            let mut s = s.borrow_mut();
            let e = s.entry((c as *const Cond as usize, ev.name.clone())).or_insert_with(|| (0, 0, format!("{}\u{1}{:?}", g.cards.get(&src).map(|c| c.def.id.clone()).unwrap_or_default(), c)));
            e.0 += 1;
            e.1 += yes as u32;
        });
    }
    /// After every game: the addresses of its conditions are used again.
    pub fn close() {
        let short = regex::Regex::new(r#"(?:, )?\w+: (?:false|None|\[\]|0|0\.0|StatMods \{ \})"#).unwrap();
        let names = regex::Regex::new(r#"\b(names|name_has|groups|not_names|not_groups|more_groups): \[[^\]]*\]"#).unwrap();
        SEEN.with(|s| for ((_, on), (n, y, what)) in s.borrow_mut().drain() {
            let (card, c) = what.split_once('\u{1}').unwrap();
            let key = format!("{} | {}", on, names.replace_all(&short.replace_all(c, ""), "$1: [..]"));
            ALL.with(|a| { let mut a = a.borrow_mut(); let e = a.entry(key).or_insert((0, 0, card.to_string())); e.0 += n; e.1 += y; });
        });
    }
    pub fn take() -> Sums { ALL.with(|a| std::mem::take(&mut *a.borrow_mut())) }
}

fn on_zone(g: &GameState, uid: u64, z: Zone) -> bool {
    let tag = g.zone_of(uid);
    match z {
        Zone::VC => tag == "VC",
        // a Music order is on (RC) too
        Zone::RC => tag == "RC" || tag == "music",
        Zone::GC => tag == "GC",
        Zone::Field => tag == "VC" || tag == "RC",
        z => tag == z.key(),
    }
}

/// Where a cost sends cards.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Dest { Drop, Soul, Bind, Hand, DeckTop, DeckBottom, Removed, Reveal, FaceUp, FaceDown, BindDown, DamageDown, Damage, Order, RideDeck, Gauge, GaugeUp, Memory, Prison, GZoneUp, Crest }

/// Costs beyond the counted blasts: "discard a <Royal Paladin> from your hand",
/// "turn a card in your G zone face up", "bind this card"...
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ExtraCost {
    Move { from: Zone, filter: CardFilter, n: usize, to: Dest },
    /// one or more zones, a range of amounts
    Many { from: Vec<Zone>, filter: CardFilter, min: usize, max: usize, act: CostAct },
    /// cards whose grades add up
    GradeSum { from: Vec<Zone>, filter: CardFilter, sum: i32, act: CostAct },
    SelfTo(Dest),
    SelfLock,
    /// this card back into the deck, shuffled
    SelfIn,
    Mill(usize),
    BindTop(usize),
    /// every such card; `some`: there must be at least one
    All { from: Vec<Zone>, filter: CardFilter, act: CostAct, some: bool },
    /// one of these, as the player likes
    Either(Vec<ExtraCost>),
    /// as many cards from hand as the opponent has rear-guards
    DiscardPerRear,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CostAct { To(Dest), Lock, Rest, ShuffleIn, FlipUp, /// reveal, then move
    Show(Dest), ShowIn, /// call to (RC)
    Call }

impl CostAct {
    /// Where the card is given to, as far as "it may be discarded as a grade 3" and the like ask.
    pub fn given(self) -> Dest { match self { CostAct::To(d) => d, CostAct::Show(_) | CostAct::ShowIn => Dest::Reveal, CostAct::ShuffleIn => Dest::DeckBottom, CostAct::FlipUp => Dest::FaceUp, _ => Dest::FaceDown } }
}

/// The cards from this place that can pay, those among them that may count as another grade, too.
fn payers(g: &GameState, me: usize, zone: Zone, to: Dest, f: &CardFilter, src: u64) -> Vec<u64> {
    let mut v = list(g, me, zone, f, src);
    if !matches!(zone, Zone::Hand | Zone::Soul | Zone::Drop) { return v; }
    let more: Vec<u64> = members(g, me, zone, src).into_iter().filter(|u| !v.contains(u) && f.matches_graded(g, src, *u, &g.pays_as(*u, zone, to, src))).collect();
    v.extend(more);
    v
}

impl crate::cards::Cost {
    /// "a card with the same card name as that unit": which name is known now
    pub fn bound(&self, g: &GameState, me: usize, src: u64, env: &Env) -> crate::cards::Cost {
        let mut c = self.clone();
        for e in &mut c.extra { *e = e.bound(g, me, src, env); }
        for w in &mut c.or { *w = w.bound(g, me, src, env); }
        c
    }
}

impl ExtraCost {
    fn bound(&self, g: &GameState, me: usize, src: u64, env: &Env) -> ExtraCost {
        let mut e = self.clone();
        match &mut e {
            ExtraCost::Move { filter, .. } | ExtraCost::Many { filter, .. } | ExtraCost::GradeSum { filter, .. } | ExtraCost::All { filter, .. } => *filter = filter.bind(g, me, src, env),
            ExtraCost::Either(v) => for x in v { *x = x.bound(g, me, src, env); },
            _ => {}
        }
        e
    }
    /// what this does to the cards that pay it, for cards that count as two
    pub fn how(&self) -> Option<&'static str> {
        let ExtraCost::Many { from, act: CostAct::To(d), .. } = self else { return None; };
        let field = from.iter().all(|z| matches!(z, Zone::RC | Zone::Field));
        Some(match d { Dest::Drop if field => "retire", Dest::Soul if field => "soul", Dest::Drop if *from == [Zone::Hand] => "discard", Dest::Drop if *from == [Zone::Soul] => "blast", _ => return None })
    }
    /// The place the cards are taken from (one of them, if there are several) and where they go.
    pub fn given(&self, g: &GameState, uid: u64) -> Option<(Zone, Dest)> {
        let (from, to): (&[Zone], Dest) = match self {
            ExtraCost::Move { from, to, .. } => (std::slice::from_ref(from), *to),
            ExtraCost::Many { from, act, .. } | ExtraCost::GradeSum { from, act, .. } | ExtraCost::All { from, act, .. } => (from, act.given()),
            ExtraCost::DiscardPerRear => (&[Zone::Hand], Dest::Drop),
            _ => return None,
        };
        from.iter().find(|z| from.len() == 1 || on_zone(g, uid, **z)).map(|z| (*z, to))
    }
    /// Would this part take the card, wherever it is?
    pub fn asks_for(&self, g: &GameState, src: u64, uid: u64) -> bool {
        match self { ExtraCost::Move { filter, .. } | ExtraCost::Many { filter, .. } | ExtraCost::GradeSum { filter, .. } | ExtraCost::All { filter, .. } => filter.matches(g, src, uid), _ => false }
    }
    pub fn candidates(&self, g: &GameState, me: usize, src: u64) -> Vec<u64> {
        match self {
            ExtraCost::Move { from, filter, to, .. } => {
                let mut f = filter.clone();
                if *from != Zone::Field { f.other = f.other || *from == Zone::Hand; }
                payers(g, me, *from, *to, &f, src)
            }
            ExtraCost::Many { from, filter, act, .. } | ExtraCost::GradeSum { from, filter, act, .. } | ExtraCost::All { from, filter, act, .. } => {
                let mut v = Vec::new();
                for z in from {
                    let mut f = filter.clone();
                    f.other = f.other || *z == Zone::Hand;
                    if *act == CostAct::Rest { f.rest = Some(false); }
                    if *act == CostAct::FlipUp { f.face_up = Some(false); }
                    v.extend(payers(g, me, *z, act.given(), &f, src).into_iter().filter(|u| *act != CostAct::FlipUp || !g.cards[u].def.rules.no_flip));
                }
                v
            }
            ExtraCost::DiscardPerRear => g.spare_hand(me).into_iter().filter(|u| *u != src).collect(),
            _ => Vec::new(),
        }
    }
    /// The parts that take no cards of the player's choice; `payment` looks after the others.
    pub fn payable(&self, g: &GameState, me: usize, src: u64) -> bool {
        match self {
            ExtraCost::SelfLock => g.zone_of(src) == "RC",
            ExtraCost::SelfTo(Dest::FaceDown) => g.cards.get(&src).is_some_and(|c| c.face_up),
            ExtraCost::SelfTo(Dest::Bind | Dest::BindDown) => g.there(src) && !bind_barred(g, src),
            ExtraCost::SelfTo(_) | ExtraCost::SelfIn => g.there(src),
            ExtraCost::Mill(n) | ExtraCost::BindTop(n) => g.players[me].deck.len() > *n,
            _ => true,
        }
    }
    /// Pays this part with the cards chosen for it.
    pub fn pay(&self, g: &mut GameState, me: usize, src: u64, picked: Vec<u64>) -> Result<(), crate::engine::state::EngineStop> {
        match self {
            ExtraCost::Move { from, to, .. } => {
                g.paid.push((paid_how(*from, CostAct::To(*to)), picked.clone()));
                blasted(g, me, src, *from, *to, picked.len());
                for u in picked { send(g, u, *to, *from == Zone::Hand); }
            }
            ExtraCost::Many { from, act, .. } => {
                if let (CostAct::To(d), [z]) = (act, from.as_slice()) { blasted(g, me, src, *z, *d, picked.len()); }
                pay_with(g, me, from, picked, *act)?;
            }
            ExtraCost::GradeSum { from, act, .. } | ExtraCost::All { from, act, .. } => pay_with(g, me, from, picked, *act)?,
            ExtraCost::SelfLock => { g.lock(src, false); }
            ExtraCost::SelfIn => { send(g, src, Dest::DeckTop, false); g.shuffle(me); }
            ExtraCost::BindTop(n) => for _ in 0..*n {
                if let Some(&t) = g.players[me].deck.last() { g.move_card(t, "bind", None, Some(true), false, false, false); g.paid.push(("paid: bind", vec![t])); }
            },
            ExtraCost::SelfTo(d) => { let hand = g.cards.get(&src).is_some_and(|c| c.zone == "hand"); send(g, src, *d, hand) }
            // one of the ways was taken before (`payment::ways`)
            ExtraCost::Either(_) => {}
            ExtraCost::DiscardPerRear => pay_with(g, me, &[Zone::Hand], picked, CostAct::To(Dest::Drop))?,
            ExtraCost::Mill(n) => for _ in 0..*n {
                if let Some(&t) = g.players[me].deck.last() { g.move_card(t, "drop", None, Some(true), false, false, false); g.paid.push(("paid: put", vec![t])); }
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
            Dest::BindDown => ("bind", "face down"),
            Dest::DamageDown => ("put", "into your damage zone face down"),
            Dest::Damage => ("put", "into your damage zone"),
            Dest::Order => ("put", "into your order zone"),
            Dest::RideDeck => ("put", "into your ride deck face up"),
            Dest::Gauge | Dest::GaugeUp => ("put", "into your gauge"),
            Dest::Crest => ("put", "into your crest zone"),
            Dest::Memory => ("put", "into your memory"),
            Dest::Prison => ("imprison", ""),
            Dest::GZoneUp => ("put", "into your G zone face up"),
        };
        let how = |from: &[Zone], act: &CostAct| match act { CostAct::To(Dest::Drop) if from.contains(&Zone::Hand) => ("discard", ""), CostAct::To(Dest::Drop) if from.contains(&Zone::RC) => ("retire", ""), CostAct::To(d) => verb(*d), CostAct::Show(d) => ("reveal and put", verb(*d).1), CostAct::ShowIn => ("reveal and return", "to your deck"), CostAct::Lock => ("lock", ""), CostAct::Call => ("call", "to (RC)"), CostAct::Rest => ("rest", ""), CostAct::ShuffleIn => ("return", "to your deck"), CostAct::FlipUp => ("turn", "face up") };
        match self {
            ExtraCost::Move { from: Zone::Hand, filter, n, to: Dest::Drop } => format!("discard {} {}", n, filter.described(*n > 1)),
            ExtraCost::Move { from, filter, n, to } => {
                let (a, b) = if *to == Dest::FaceDown && *from != Zone::Damage { ("turn", "face down") } else { verb(*to) };
                // a Counter-Blast turns face-up cards down anyway
                let what = filter.described(*n > 1);
                let what = if *to == Dest::FaceDown { what.replacen("face-up ", "", 1) } else { what };
                format!("{} {} {} from {} {}", a, n, what, from.label(), b).trim_end().to_string()
            }
            ExtraCost::SelfTo(Dest::FaceDown) => "turn this card face down".into(),
            ExtraCost::SelfTo(d) => { let (a, b) = verb(*d); format!("{} this card {}", a, b).trim_end().to_string() }
            ExtraCost::Either(v) => v.iter().map(|e| e.describe()).collect::<Vec<_>>().join(" or "),
            ExtraCost::DiscardPerRear => "discard as many cards as your opponent has rear-guards".into(),
            ExtraCost::Many { from, filter, act, .. } | ExtraCost::All { from, filter, act, .. } => {
                let (min, max) = match self { ExtraCost::Many { min, max, .. } => (min, max), _ => (&0, &99) };
                let (a, b) = how(from, act);
                let n = if matches!(self, ExtraCost::All { .. }) { "every".into() } else if *min == 0 && *max >= 50 { "any number of".into() } else if *min == 0 { format!("up to {}", max) } else if min == max { min.to_string() } else if *max >= 50 { format!("{} or more", min) } else { format!("{} to {}", min, max) };
                format!("{} {} {} from {} {}", a, n, filter.described(*max > 1 && n != "every"), from.iter().map(|z| z.label()).collect::<Vec<_>>().join(" / "), b).trim_end().to_string()
            }
            ExtraCost::GradeSum { from, filter, sum, act } => {
                let (a, b) = how(from, act);
                format!("{} {} from {} {}", a, filter.described(true), from.iter().map(|z| z.label()).collect::<Vec<_>>().join(" / "), b).trim_end().to_string() + &format!(" with grades adding up to {} or greater", sum)
            }
            ExtraCost::SelfLock => "lock this unit".into(),
            ExtraCost::SelfIn => "return this card to your deck".into(),
            ExtraCost::BindTop(n) => format!("bind the top {} card(s) of your deck", n),
            ExtraCost::Mill(n) => format!("put the top {} card(s) of your deck into the drop zone", n),
        }
    }
}

/// Paying with cards from soul or damage is a Soul-Blast or Counter-Blast too when the cost names the cards.
fn blasted(g: &mut GameState, me: usize, src: u64, from: Zone, to: Dest, n: usize) {
    if n == 0 { return; }
    if from == Zone::Soul && to == Dest::Drop {
        g.note_amount("soul-blast", src, "", "", n as i64);
        if n >= 4 {
            g.note_past("soul-blast 4", src, "", "");
            g.emit(EventData { name: "soul_blast4".into(), card: Some(src), player: Some(me), ..Default::default() });
        }
    }
    if from == Zone::Damage && to == Dest::FaceDown { g.emit(EventData { name: "counter_blast".into(), card: Some(src), player: Some(me), ..Default::default() }); }
}

/// How the cards of a cost are named afterwards: "each unit [Rest] for this cost", "if you discarded
/// a trigger unit for this cost". A Soul-Blast in the same cost is neither.
pub fn paid_word(said: &str) -> &'static str {
    let l = said.to_lowercase();
    [("blast", "paid: blast"), ("discard", "paid: discard"), ("retire", "paid: retire"), ("bound", "paid: bind"), ("reveal", "paid: reveal"), ("rest]", "paid: rest"), ("put", "paid: put"), ("return", "paid: put")]
        .iter().find(|x| l.contains(x.0)).map_or("paid", |x| x.1)
}
/// The same word for a card from this zone that pays this way.
fn paid_how(from: Zone, act: CostAct) -> &'static str {
    match act {
        CostAct::Rest => "paid: rest",
        CostAct::To(Dest::Drop) => match from { Zone::Hand => "paid: discard", Zone::Soul => "paid: blast", Zone::RC | Zone::VC | Zone::Field => "paid: retire", _ => "paid: put" },
        CostAct::To(Dest::Bind | Dest::BindDown) => "paid: bind",
        CostAct::To(Dest::Reveal) | CostAct::Show(_) => "paid: reveal",
        CostAct::To(Dest::FaceUp | Dest::FaceDown) => "paid: turn",
        _ => "paid: put",
    }
}

fn pay_with(g: &mut GameState, me: usize, from: &[Zone], picked: Vec<u64>, act: CostAct) -> Result<(), crate::engine::state::EngineStop> {
    // "any number" can be none: that is noted, too
    let mut left = picked.clone();
    for z in from {
        let (these, others) = left.into_iter().partition(|u| from.len() == 1 || on_zone(g, *u, *z));
        left = others;
        g.paid.push((paid_how(*z, act), these));
    }
    if !left.is_empty() { g.paid.push(("paid: put", left)); }
    for u in picked {
        let hand = g.cards.get(&u).is_some_and(|c| c.zone == "hand");
        match act {
            CostAct::To(d) => send(g, u, d, hand),
            CostAct::Lock => { g.lock(u, false); }
            CostAct::Call => g.superior_call(me, u, false, false)?,
            CostAct::Rest => { g.set_rest(u, true); g.emit(EventData { name: "rested".into(), card: Some(u), ..Default::default() }); }
            CostAct::ShuffleIn => send(g, u, Dest::DeckTop, false),
            CostAct::Show(d) => { send(g, u, Dest::Reveal, false); send(g, u, d, false); }
            CostAct::ShowIn => { send(g, u, Dest::Reveal, false); send(g, u, Dest::DeckTop, false); }
            CostAct::FlipUp => if let Some(c) = g.cards.get_mut(&u) { c.face_up = true; },
        }
    }
    if matches!(act, CostAct::ShuffleIn | CostAct::ShowIn) { g.shuffle(me); }
    Ok(())
}

/// Choose cards; with "different names" the choice is made one by one.
pub fn pick(g: &mut GameState, who: usize, prompt: &str, cand: &[u64], min: usize, max: usize, f: &CardFilter) -> Result<Vec<u64>, crate::engine::state::EngineStop> {
    if let Some((cmp, per)) = &f.total { return pick_total(g, who, prompt, cand, (min, max), f.distinct, (*cmp, per.plus as i32)); }
    let Some(d) = f.distinct else { return g.choose_cards(who, prompt, cand, min.min(cand.len()), max.min(cand.len())); };
    let key = |g: &GameState, u: u64| apart_by(g, u, d);
    let (mut left, mut out) = (cand.to_vec(), Vec::new());
    while out.len() < max && !left.is_empty() {
        let need = usize::from(out.len() < min);
        let got = g.choose_cards(who, &format!("{} ({} chosen)", prompt, out.len()), &left, need, 1)?;
        let Some(&u) = got.first() else { break; };
        let k = key(g, u);
        out.push(u);
        let same = matches!(d, Distinct::SameName | Distinct::SameGrade);
        left.retain(|x| *x != u && (key(g, *x) == k) == same);
    }
    Ok(out)
}

/// What makes two cards different: "with different names".
pub fn apart_by(g: &GameState, u: u64, d: Distinct) -> String {
    match d { Distinct::Grades | Distinct::SameGrade => g.grade_of(u).to_string(), Distinct::Triggers => format!("{:?}", g.cards[&u].def.trigger), _ => g.cards[&u].def.name.to_lowercase() }
}

/// "up to two cards with different grades and a total grade less than or equal to the number of cards in your damage zone":
/// one after the other, so that only cards are offered with which it still comes out.
fn pick_total(g: &mut GameState, who: usize, prompt: &str, cand: &[u64], (min, max): (usize, usize), d: Option<Distinct>, (cmp, n): (Cmp, i32)) -> Result<Vec<u64>, crate::engine::state::EngineStop> {
    // whether some of `rest`, at most `k` of them, bring the grades from `sum` to where they have to be
    fn comes_out(rest: &[(u64, i32, String)], sum: i32, k: usize, d: Option<Distinct>, cmp: Cmp, n: i32) -> bool {
        if match cmp { Cmp::Le => sum <= n, Cmp::Ge => sum >= n, _ => sum == n } { return true; }
        // the highest grades decide (a big hand has far too many combinations to try)
        if cmp == Cmp::Ge && d.is_none() {
            let mut v: Vec<i32> = rest.iter().map(|x| x.1).collect();
            v.sort_unstable_by(|a, b| b.cmp(a));
            return sum + v.iter().take(k).sum::<i32>() >= n;
        }
        k > 0 && sum < n && (0..rest.len()).any(|i| comes_out(&fits(&rest[i + 1..], &rest[i], d), sum + rest[i].1, k - 1, d, cmp, n))
    }
    fn fits(rest: &[(u64, i32, String)], with: &(u64, i32, String), d: Option<Distinct>) -> Vec<(u64, i32, String)> {
        let same = matches!(d, Some(Distinct::SameName | Distinct::SameGrade));
        rest.iter().filter(|x| x.0 != with.0 && (d.is_none() || (x.2 == with.2) == same)).cloned().collect()
    }
    // cards from hand that have to come to so much are given up
    let grade = |g: &GameState, u: u64| if cmp == Cmp::Ge && g.cards.get(&u).is_some_and(|c| c.zone == "hand") { g.discard_grade(u) } else { g.grade_of(u).max(0) };
    let mut left: Vec<(u64, i32, String)> = cand.iter().map(|&u| (u, grade(g, u), d.map(|d| apart_by(g, u, d)).unwrap_or_default())).collect();
    let (mut out, mut sum) = (Vec::new(), 0);
    while out.len() < max {
        let more = max - out.len() - 1;
        let open: Vec<u64> = left.iter().filter(|x| comes_out(&fits(&left, x, d), sum + x.1, more.min(6), d, cmp, n)).map(|x| x.0).collect();
        let done = !out.is_empty() && comes_out(&[], sum, 0, d, cmp, n);
        // "3 or greater" is reached: nobody wants to give more
        if open.is_empty() || done && cmp == Cmp::Ge { break; }
        let need = usize::from(out.len() < min || !out.is_empty() && !done);
        let what = format!("{} (grades must add up to {}{}, so far {})", prompt, n, match cmp { Cmp::Ge => " or greater", Cmp::Le => " or less", _ => "" }, sum);
        let Some(u) = g.choose_cards(who, &what, &open, need, 1)?.first().copied() else { break; };
        let Some(x) = left.iter().find(|x| x.0 == u).cloned() else { break; };
        sum += x.1;
        left = fits(&left, &x, d);
        out.push(u);
    }
    Ok(out)
}

/// What `Step::Bar` is remembered as; "turn:" entries go when the turn ends.
pub fn bar_key(what: &str, name: &str) -> String { format!("turn:bar:{}:{}", what, low(name)) }

/// "You cannot bind cards with the same card name as this card from drop"
fn bind_barred(g: &GameState, uid: u64) -> bool {
    g.cards.get(&uid).is_some_and(|c| c.zone == "drop" && g.players[c.owner].fight_used.contains(&bar_key("bind", &c.def.name))) || g.cards.get(&uid).is_some_and(|c| g.players[c.owner].fight_used.contains(&bar_key("bind_any", &c.def.name)))
}

pub(crate) fn send(g: &mut GameState, uid: u64, to: Dest, from_hand: bool) {
    if !g.there(uid) { return; }
    let name = g.cards.get(&uid).map(|c| c.def.name.clone()).unwrap_or_default();
    if matches!(to, Dest::Bind | Dest::BindDown) && bind_barred(g, uid) { g.log(format!("  {} cannot be bound this turn.", name)); return; }
    match to {
        Dest::Drop if from_hand => g.discard_card(uid),
        Dest::Drop => {
            if g.cards.get(&uid).is_some_and(|c| c.zone == "field") { g.retire_unit(uid) } else { g.move_card(uid, "drop", None, Some(true), false, false, false) }
        }
        Dest::Soul => { g.move_card(uid, "soul", None, Some(true), false, false, false); if let Some(o) = g.cards.get(&uid).map(|c| c.owner) { g.did_now(o, "soul"); } }
        Dest::Bind => { g.move_card(uid, "bind", None, Some(true), false, false, false); for p in 0..2 { g.did_now(p, "bound"); } g.emit(EventData { name: "bound".into(), card: Some(uid), ..Default::default() }); }
        Dest::BindDown => { g.move_card(uid, "bind", None, Some(false), false, false, false); for p in 0..2 { g.did_now(p, "bound"); } g.emit(EventData { name: "bound".into(), card: Some(uid), ..Default::default() }); }
        Dest::DamageDown => g.move_card(uid, "damage", None, Some(false), false, false, false),
        Dest::Hand => g.move_card(uid, "hand", None, Some(true), false, false, false),
        Dest::DeckTop => g.move_card(uid, "deck", None, Some(false), false, false, false),
        Dest::DeckBottom => g.move_card(uid, "deck", None, Some(false), true, false, false),
        Dest::Removed => g.move_card(uid, "removed", None, Some(true), false, false, false),
        Dest::Reveal => {
            let from = g.zone_tag(uid);
            g.note_past("revealed", uid, &from, "effect");
            g.log(format!("  Revealed: {}.", name));
        }
        Dest::FaceUp | Dest::FaceDown => if let Some(c) = g.cards.get_mut(&uid) { c.face_up = to == Dest::FaceUp; },
        Dest::Damage => g.move_card(uid, "damage", None, Some(true), false, false, false),
        Dest::Order => { g.move_card(uid, "order", None, Some(true), false, false, false); g.emit(EventData { name: "put_order".into(), card: Some(uid), ..Default::default() }); }
        Dest::RideDeck => g.move_card(uid, "ridedeck", None, Some(true), false, false, false),
        Dest::Crest => g.move_card(uid, "crest", None, Some(true), false, false, false),
        Dest::Gauge | Dest::GaugeUp => g.move_card(uid, "gauge", None, Some(to == Dest::GaugeUp), false, false, false),
        Dest::Memory => g.move_card(uid, "memory", None, Some(true), false, false, false),
        Dest::Prison => { let jailer = g.cards.get(&uid).map(|c| 1 - c.owner).unwrap_or(0); g.imprison(jailer, uid); }
        Dest::GZoneUp => g.move_card(uid, "gzone", None, Some(true), false, false, false),
    }
}

#[derive(Debug, Clone)]
pub enum PersonaDo {
    /// use a skill of this unit's gauges
    Skill,
    /// the skill printed on that card itself
    Own(Target),
    Gauge { on: Target, name: String },
    Marker(String),
    MarkerOf(Target),
    Raise { of: Target, arcana: bool },
    /// raise the gauge just put, if one of its name was raised before
    Again,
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
    /// the unit attacking in this battle
    Attacker,
    /// the unit this card is attached to
    Host,
    /// the cards looked at or chosen together that were not picked; true: only those chosen together
    Rest(bool),
    /// all the cards looked at that are still in the deck
    Looked,
    /// the cards in hand that were not chosen
    Unpicked,
    Both(Box<Target>, Box<Target>),
    /// the cards moved by an earlier part: "the unit called with this effect"
    Moved(&'static str),
    Group { who: Side, zone: Zone, filter: CardFilter },
}

#[derive(Debug, Clone, Default)]
pub struct CallSpot {
    pub rest: bool,
    pub spot: Spot,
    /// "in the same column as this unit" / "as that unit"
    pub column_self: bool,
    pub column_chosen: bool,
    /// in the same column as such a card of mine
    pub column_of: Option<CardFilter>,
    /// "call each of them to (RC) in the same column" / "in different rows"
    pub one_column: bool,
    pub other_rows: bool,
    /// "to separate (RC)": not over each other
    pub separate: bool,
    /// "to another (RC) in the same column as that unit": not over it
    pub another: bool,
    pub gc: bool,
}

#[derive(Debug, Clone)]
pub enum Act {
    Stats { mods: StatMods, dur: Duration, per: Option<Per>, grant: Vec<AbilityDef> },
    /// change the original power or critical
    SetPower(i64),
    /// "operate it", "sing it": the card's own ability waits for that ("operated", "sung")
    Perform(&'static str),
    /// "increase or decrease its Power to 1"
    PowerTo(i64),
    GradeTo(i32),
    CritTo(i32),
    Become(String),
    Lock { omega: bool },
    /// from another zone, face down as a locked card
    PutLocked(CallSpot),
    Unlock,
    /// a locked card stays so through its owner's next end phase
    KeepLocked,
    /// Counter-Blast ("cb") or Soul-Blast ("sb") costs of its abilities: less, for the next one or all of them
    Cheaper { what: &'static str, n: usize, next: bool, kind: Option<AbilityKind>, dur: Duration },
    Delete,
    /// "loses all of its abilities": "auto", "act", "cont"; `barred`: "and cannot gain them"
    LoseAbilities { kinds: Vec<&'static str>, barred: bool, dur: Duration },
    /// onto (VC), under the G unit, as a heart
    AsHeart,
    TimeLeap,
    Arm,
    Attach(&'static str),
    /// original power added to this unit
    MoveTo(CallSpot),
    Swap,
    Harmony,
    PlayOrder,
    Retire,
    To(Dest),
    ShuffleIn,
    Call(CallSpot),
    Ride { rest: bool },
    Legion,
    Stand,
    Rest,
    Heal,
    FaceUp(bool),
    CannotBeHit,
    /// what these cards' own effects said cannot be hit, can be hit again
    NullifyCannotBeHit,
}

#[derive(Debug, Clone)]
pub enum Step {
    Draw(usize),
    SoulCharge(usize),
    CounterCharge(usize),
    EnergyCharge(usize),
    Mill(usize),
    /// the first step if all of this holds, else the second
    Either(Vec<Cond>, Box<Step>, Box<Step>),
    Choose { who: Side, zone: Zone, filter: CardFilter, min: usize, max: usize },
    /// from several places, of either player
    ChooseFrom { from: Vec<(Side, Zone)>, filter: CardFilter, min: usize, max: usize, add: bool },
    /// "the same number as ...": fixes SAME for the steps after it
    Amount(Per),
    CallToken { name: String, n: usize, how: CallSpot, stats: Option<(i64, i64)> },
    /// the top cards of the deck become the chosen ones
    TakeTop(usize),
    /// the top cards of the deck go face down under each of these units
    Equip { to: Target, n: usize },
    /// "increase this unit's Power by that unit's original Power"
    AddPower { to: Target, of: Target, original: bool, dur: Duration },
    /// cards from hand of these grades stay out of (GC) this battle
    NoGuardGrade(i32, i32),
    Ticket { name: String, n: usize },
    Crest(String),
    SetOrderToken { name: String, n: usize },
    Marker { name: String, n: usize, circle: Option<&'static str> },
    /// `on`: the marker goes to the circle of that unit
    Gift { kind: Option<GiftType>, on: Option<Target> },
    Win,
    /// "you get an additional turn", and what the text says about it
    ExtraTurn,
    InExtra(InExtra),
    /// "choose an AUTO ability each from two ... in your G zone, and this unit gets the chosen abilities"
    GainAutos { zone: Zone, filter: CardFilter, n: usize, dur: Duration },
    /// the cards this is about become the chosen ones
    Take(Target),
    /// choose among the cards looked at ("looked") or moved that way before
    FromMoved { verb: &'static str, filter: CardFilter, min: usize, max: usize },
    /// the player names a column
    Column,
    /// Critical or drive becomes this number
    SetTo { to: Target, critical: Option<i32>, drive: Option<i32>, dur: Duration },
    DealDamage { who: Option<Side>, n: usize },
    Status(String, Duration),
    RevealUntil { filter: CardFilter, n: usize },
    /// "when they would call cards to (GC), they must call two or more"
    GuardAtLeast(usize),
    OrderLimit(i32),
    Forget,
    ShuffleOpp,
    OppDraw(usize),
    /// extra steps when the option the player picks fits several
    Branch(Vec<(Vec<Cond>, Vec<Step>)>),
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
    /// "perform two of the following"
    SomeOf(usize, Vec<(String, Vec<Step>)>),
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
    /// the opponent does this: their cards, their choices
    Opp(Vec<Step>),
    /// the cards this picks are added to those chosen before
    Also(Box<Step>),
    /// all of this, so many times
    Repeat(Per, Vec<Step>),
    /// cards from a hand, picked blindly
    Random { who: Side, n: usize },
    /// the AUTO abilities of that player's cards do not see the calls made here
    Mute(Side, Vec<Step>),
    /// this does not touch what was chosen before
    Apart(Vec<Step>),
    /// the opponent's rear-guards change between front and back row
    SwitchRows,
    /// the next Alchemagic of this turn costs that much less
    AlchemagicLess { cb: usize, free_sb: bool },
    /// the player names a card, a grade or a kind of unit
    Declare(&'static str, i32, i32),
    /// kept in `fight_used`; "turn:..." until end of turn
    TurnFlag(&'static str),
    /// a Cradle marker on each of these units
    Cradle(Target),
    /// the bonus of a persona ride, without riding
    PersonaRide,
    Double { of: Target, critical: bool, dur: Duration },
    /// a rule for this player, kept in the crest zone
    PlayerRule(Box<AbilityDef>, Duration),
    /// these units attack once the effect is done
    Attack(Target, crate::engine::state::AttackAt),
    /// this unit is attacked instead; true: all guardians guard it as well
    Redirect(Target, bool),
    /// use the opponent's unit for its next attack; true: [Stand] it first
    Dominate(Target, bool),
    /// a card from the soul goes face down under each of these units
    Divine { to: Target, may: bool },
    /// such cards cannot be ridden by this player
    NoRide(CardFilter, Duration),
    /// Persona Gauges and Arcana markers
    Persona(PersonaDo),
    /// [Stride] this card from the G zone, its cost already paid
    StrideSelf,
    /// for the rest of the turn: "bind" (cards named like this one, from the drop), "act" / "auto"
    /// (abilities of cards named like this one), or "free_stride"
    Bar(&'static str),
    /// the next [Stride] of this turn can be paid another way (`textparse::stride_way`)
    NextStride(String),
    /// one of its ACT abilities, without the cost
    Activate(Target),
    /// all Force markers go to that unit's circle
    ForceTo(Target),
    /// each of these cards goes to one of these places, as the player likes
    Sort { rest: bool, to: Vec<Dest> },
    /// a card from the hand and one from there change places
    SwapZones(CardFilter, Zone),
    /// "this unit's Power becomes that unit's": Power, Shield, Critical
    Match { to: Target, of: Target, what: Vec<&'static str>, dur: Duration },
    /// guarding rules for the opponent: for a time, or in the battles of a unit
    Ban { what: Ban, dur: Duration, of: Option<Target> },
}

/// "During that additional turn, ..."
#[derive(Debug, Clone)]
pub enum InExtra {
    NoRidePhase, NoMainPhase, NoStride, NoRide,
    /// this card comes onto (VC) with [Stride] at the beginning of the main phase
    StrideSelf,
    /// "this unit gets drive -1"
    Gets(StatMods),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Ban { Grades(i32, i32), Sentinel, Normal, Trigger, All, Blitz, Intercept, AtLeast(usize), GradeLike(&'static str) }

impl Ban {
    pub fn say(&self) -> String {
        match self {
            Ban::Grades(a, b) if *b > 50 => format!("Grade {} or greater cards cannot be called to (GC) from hand", a),
            Ban::Grades(a, b) if a == b => format!("Grade {} cards cannot be called to (GC) from hand", a),
            Ban::Grades(_, b) => format!("Grade {} or less cards cannot be called to (GC) from hand", b),
            Ban::Sentinel => "Sentinels cannot be called to (GC) from hand".into(),
            Ban::Normal => "Normal units cannot be called to (GC) from hand".into(),
            Ban::Trigger => "Trigger units cannot be called to (GC) from hand".into(),
            Ban::All => "Cards cannot be called to (GC) from hand".into(),
            Ban::Blitz => "Blitz orders cannot be played".into(),
            Ban::Intercept => "Units cannot intercept".into(),
            Ban::AtLeast(n) => format!("Cards from hand must be called to (GC) {} or more at a time", n),
            Ban::GradeLike(_) => String::new(),
        }
    }
    /// the word the guard step looks for
    fn keys(&self, g: &GameState, env: &Env) -> Vec<(String, String)> {
        let one = |k: String| vec![(k, self.say())];
        match self {
            Ban::Grades(a, b) => one(format!("{}-{}", a, b)),
            Ban::Sentinel => one("sentinel".into()), Ban::Normal => one("normal".into()), Ban::Trigger => one("trigger".into()), Ban::All => one("all".into()),
            Ban::Blitz => one("blitz".into()), Ban::Intercept => one("intercept".into()), Ban::AtLeast(n) => one(format!("least:{}", n)),
            Ban::GradeLike(v) => env.of_or_event(v).iter().map(|u| g.grade_of(*u)).flat_map(|n| Ban::Grades(n, n).keys(g, env)).collect(),
        }
    }
}

#[derive(Clone, Default)]
pub struct Env {
    pub sel: Vec<u64>,
    pub looked: Vec<u64>,
    pub did: bool,
    /// what was carried out so far and on which cards, for "if you drew a card"
    pub done: Vec<(&'static str, Vec<u64>)>,
    pub n: usize,
    /// the last cards touched
    pub touched: Vec<u64>,
    /// the column the player named
    pub column: Option<i32>,
    /// cards chosen together, for "one of them"; empty once they were all dealt with
    pub group: Vec<u64>,
    /// "them" are those cards, even when none was chosen
    pub open: bool,
    /// the columns units were last seen in
    pub places: std::collections::HashMap<u64, i32>,
    /// where those cards were before this effect moved them
    pub was_in: std::collections::HashMap<u64, String>,
    /// what set this off, and on which card
    pub event: Option<(String, u64)>,
    /// Power the unit itself got from this effect
    pub gained: i64,
}

impl Env {
    /// nothing done yet: only the event is known
    pub fn about(ev: &EventData) -> Env { Env { event: ev.card.map(|u| (ev.name.clone(), u)), ..Default::default() } }
    /// "that card", "that unit": the ones chosen last; before any choice the card of the event
    fn that(&self) -> Vec<u64> {
        if !self.sel.is_empty() || !self.looked.is_empty() || self.done.iter().any(|d| matches!(d.0, "chose" | "revealed" | "called")) { return self.sel.clone(); }
        self.event.iter().map(|e| e.1).collect()
    }
    /// remember where these units stand, before they are moved
    fn see(&mut self, g: &GameState, ev: &EventData) {
        if self.event.is_none() { self.event = ev.card.map(|u| (ev.name.clone(), u)); }
        for u in self.sel.iter().chain(self.event.iter().map(|e| &e.1)) {
            if let Some(c) = g.column(*u) { self.places.insert(*u, c); }
            if let Some(c) = g.cards.get(u) { self.was_in.entry(*u).or_insert_with(|| c.zone.clone()); }
        }
    }
    /// the cards "them" are: those chosen together, else those looked at
    fn them(&self) -> Vec<u64> {
        if self.open || !self.group.is_empty() { self.group.clone() } else if !self.looked.is_empty() { self.looked.clone() } else if !self.last().is_empty() { self.last() } else { self.event.iter().map(|e| e.1).collect() }
    }
    fn took(&mut self, max: usize, whole: bool) {
        let sel = self.sel.clone();
        if whole || !self.open && self.group.is_empty() { self.group = if max > 1 { sel } else { vec![] }; self.open = max > 1; } else { self.group.retain(|u| !sel.contains(u)); }
    }
    /// like `of`; the card of the event when it was moved that way
    fn of_or_event(&self, verb: &str) -> Vec<u64> {
        let v = self.of(verb);
        if !v.is_empty() { return v; }
        self.event.iter().filter(|(n, _)| n == verb || n == "put" && (matches!(verb, "returned" | "bound") || verb.starts_with("to ")) || n == "placed" && verb == "called" || verb == "last").map(|e| e.1).collect()
    }
    fn note(&mut self, verb: &'static str, cards: &[u64]) {
        if cards.is_empty() { return; }
        self.done.push((verb, cards.to_vec()));
        self.touched = cards.to_vec();
    }
    /// the cards moved that way by this effect; "last": the ones it is about right now
    pub fn of(&self, verb: &str) -> Vec<u64> { if verb == "last" { self.last() } else { self.moved(verb) } }
    pub fn moved(&self, verb: &str) -> Vec<u64> {
        let has = |v: &str| self.done.iter().any(|d| d.0 == v);
        let verb = match verb {
            // "[Soul-Blast] any number of cards" can be the effect itself
            "blasted" if has("to drop") => "to drop",
            "blasted" => return self.moved("paid: blast"),
            // a text can use another word than its cost: then it means all that was paid
            v if v.starts_with("paid: ") && !has(v) => "paid",
            v => v,
        };
        self.done.iter().filter(|d| d.0 == verb).flat_map(|d| d.1.iter().copied()).collect()
    }
    /// What the cost took: all of it together, and by what was done with the cards.
    pub fn paid(&mut self, parts: Vec<(&'static str, Vec<u64>)>) {
        let all: Vec<u64> = parts.iter().flat_map(|p| p.1.iter().copied()).collect();
        if all.is_empty() { return; }
        self.note("paid", &all);
        self.done.extend(parts);
    }
    pub fn last(&self) -> Vec<u64> { if self.sel.is_empty() { self.touched.clone() } else { self.sel.clone() } }
    fn num(&self, n: usize) -> usize { if n == SAME { self.n } else { n } }
}

/// Run effect steps for the ability of card `src`, controlled by `me`.
pub fn run(g: &mut GameState, me: usize, src: u64, ev: &EventData, env: &mut Env, steps: &[Step]) {
    // so that "retired by your vanguard's ability" can be told apart
    let before = g.acting.replace(src);
    let hint = std::mem::take(&mut g.hint);
    run_steps(g, me, src, ev, env, steps);
    g.hint = hint;
    g.acting = before;
}

fn run_steps(g: &mut GameState, me: usize, src: u64, ev: &EventData, env: &mut Env, steps: &[Step]) {
    let opp = 1 - me;
    let outer = std::mem::take(&mut g.hint);
    for (at, st) in steps.iter().enumerate() {
        if g.over { return; }
        env.see(g, ev);
        g.hint = Hint { aim: aim_of(&steps[at + 1..]).unwrap_or(outer.aim), hangs: hangs(&steps[at + 1..]), chosen: env.sel.clone(), event: ev.card };
        if g.hint.hangs.is_empty() { g.hint.hangs.clone_from(&outer.hangs); }
        match st {
            Step::Draw(n) => { let v = g.draw(me, env.num(*n)); env.did = !v.is_empty(); env.done.extend(env.did.then_some(("drew", v))); }
            Step::SoulCharge(n) => {
                let n = env.num(*n);
                let n = n + usize::from(n > 0 && g.players[me].fight_used.contains("turn:soul+1"));
                let mut v = Vec::new();
                for _ in 0..n {
                    if let Some(&t) = g.players[me].deck.last() {
                        send(g, t, Dest::Soul, false);
                        g.tag_move(t, "soul-charge");
                        v.push(t);
                    }
                }
                env.done.extend([("soul-charged", v.clone()), ("to soul", v.clone())]);
                env.touched = v;
                let p = g.players[me].name.clone();
                g.log(format!("{} Soul-Charges {}.", p, n));
                env.did = true;
            }
            Step::CounterCharge(n) => {
                let down = g.can_flip_up(me);
                let k = env.num(*n).min(down.len());
                let picked = g.choose_cards(me, "Counter-Charge: choose face-down damage", &down, k, k).unwrap_or_default();
                env.did = !picked.is_empty();
                for u in picked { if let Some(c) = g.cards.get_mut(&u) { c.face_up = true; } }
                if env.did { g.players[me].did.insert("counter-charge"); g.note_past("counter-charged", src, "", ""); }
            }
            Step::EnergyCharge(n) => {
                let n = env.num(*n);
                let p = &mut g.players[me];
                p.energy = (p.energy + n).min(p.energy_max);
                let (name, en) = (p.name.clone(), p.energy);
                g.log(format!("{} Energy-Charges {} (energy {}).", name, n, en));
                env.did = true;
            }
            Step::Mill(n) => {
                env.sel.clear();
                for _ in 0..env.num(*n) {
                    if let Some(&t) = g.players[me].deck.last() {
                        g.move_card(t, "drop", None, Some(true), false, false, false);
                        env.sel.push(t);
                    }
                }
                env.looked = env.sel.clone();
                env.done.push(("discarded", env.sel.clone()));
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
                env.sel = env.looked.clone();
                env.done.push(("revealed", env.looked.clone()));
            }
            Step::SomeOf(n, opts) => {
                let mut left: Vec<&(String, Vec<Step>)> = opts.iter().collect();
                for k in 0..*n {
                    if left.is_empty() { break; }
                    let labels: Vec<String> = left.iter().map(|o| o.0.clone()).collect();
                    let i = g.choose_text(me, &format!("Choose one ({} of {})", k + 1, n), &labels, Some(src)).unwrap_or(0).min(left.len() - 1);
                    run(g, me, src, ev, env, &left.remove(i).1);
                }
            }
            Step::OneOf(opts) => {
                let labels: Vec<String> = opts.iter().map(|o| o.0.clone()).collect();
                let i = g.choose_text(me, "Choose one", &labels, Some(src)).unwrap_or(0);
                if let Some(o) = opts.get(i) { run(g, me, src, ev, env, &o.1); }
            }
            Step::Choose { who, zone, filter, min, max } => {
                let (min, max) = (&env.num(*min), &env.num(*max));
                let not: Vec<u64> = if filter.not_chosen { env.sel.clone() } else { vec![] };
                let filter = &filter.bind(g, me, src, env);
                let mut cand = list(g, side(me, *who), *zone, filter, src);
                cand.retain(|u| !not.contains(u));
                // "... and turn it face up": a card that already lies that way is no use
                if let Some(Step::Do(Target::Chosen, Act::FaceUp(up))) = steps.get(at + 1) { cand.retain(|u| g.cards.get(u).is_some_and(|c| c.face_up != *up)); }
                // "all of them" is not choosing
                let all = min >= &99;
                if *who == Side::Opp && !all { cand.retain(|&u| !g.has_flag(u, "resist")); }
                let prompt = format!("Choose {}{} ({})", if *min < *max { "up to " } else { "" }, max, if matches!(zone, Zone::Field | Zone::VC | Zone::RC | Zone::GC) { if *who == Side::Opp { "opponent's units" } else { "your units" } } else { zone.label() });
                env.sel = pick(g, me, &prompt, &cand, *min, *max, filter).unwrap_or_default();
                env.did = !env.sel.is_empty();
                env.done.push(("chose", env.sel.clone()));
                env.took(*max, true);
                if all && *who == Side::Opp { continue; }
                for u in env.sel.clone() { g.chosen_by.push((u, src)); g.emit(EventData { name: "chosen".into(), card: Some(u), cause: Some(src), ..Default::default() }); }
                if *who == Side::Me { for u in env.sel.clone() { if let Some(c) = g.cards.get_mut(&u) { if c.zone == "field" && g.acting.is_some_and(|a| a != u) { c.flags.insert("chosen".into()); } } } }
            }
            Step::ChooseFrom { from, filter, min, max, add } => {
                let f = filter.bind(g, me, src, env);
                let mut cand = Vec::new();
                for (w, z) in from { cand.extend(list(g, side(me, *w), *z, &f, src).into_iter().filter(|&u| *w == Side::Me || *min >= 99 || !g.has_flag(u, "resist"))); }
                if *add || f.not_chosen { cand.retain(|u| !env.sel.contains(u)); }
                let max = env.num(*max);
                let zones: Vec<&str> = from.iter().map(|z| z.1.label()).collect();
                let got = pick(g, me, &format!("Choose {}{} {} ({})", if *min < max { "up to " } else { "" }, max.min(cand.len()), f.described(max.min(cand.len()) > 1), zones.join(" / ")), &cand, env.num(*min), max, &f).unwrap_or_default();
                env.did = !got.is_empty();
                env.done.push(("chose", got.clone()));
                if *add { env.sel.extend(got); env.group = env.sel.clone(); env.open = true; } else { env.sel = got; env.took(max, true); }
            }
            Step::Amount(p) => env.n = p.value(g, me, src, env).max(0) as usize,
            Step::TakeTop(n) => {
                env.sel = g.players[me].deck.iter().rev().take(env.num(*n)).copied().collect();
                env.looked = env.sel.clone();
                env.did = !env.sel.is_empty();
            }
            Step::CallToken { name, n, how, stats } => {
                let mut v = Vec::new();
                for _ in 0..env.num(*n) {
                    let mut how = how.clone();
                    fix_spot(g, src, env, &mut how);
                    if let Ok(Some(u)) = g.call_token(me, name, how.rest, &how.spot) {
                        if let (Some((pw, sh)), Some(c)) = (stats, g.cards.get_mut(&u)) { c.def.power = *pw; c.def.shield = *sh; c.flags.insert("intercept".into()); }
                        v.push(u);
                    }
                }
                env.did = !v.is_empty();
                env.sel = v.clone();
                env.note("called", &v);
            }
            Step::Ticket { name, n } => {
                for _ in 0..env.num(*n) { if let Some(u) = g.create_pseudo(me, name, "hand") { g.note_past("put", u, "", "hand"); } }
                if let Some(k) = g.cards.get(&src).map(|c| ticket_key(name, &c.def.name)) { g.players[me].fight_used.insert(k); }
            }
            Step::Crest(name) => { if !g.players[me].crest.iter().any(|u| g.cards[u].def.name.replace('"', "'").eq_ignore_ascii_case(name)) { g.create_pseudo(me, name, "crest"); } }
            Step::SetOrderToken { name, n } => for _ in 0..env.num(*n) { g.create_pseudo(me, name, "order"); },
            Step::Marker { name, n, circle } => for _ in 0..env.num(*n) {
                let spots: Vec<String> = match circle {
                    Some("VC") => vec!["VC".into()],
                    Some("ANY") => g.players[me].circle_list.iter().filter(|c| g.marks_on(me, c, name) == 0).cloned().collect(),
                    Some("SELF") => g.cards.get(&src).and_then(|c| c.circle.clone()).into_iter().collect(),
                    Some("NEW") => g.players[me].circle_list.iter().filter(|c| c.as_str() != "VC" && g.marks_on(me, c, name) == 0).cloned().collect(),
                    _ => g.players[me].circle_list.iter().filter(|c| c.as_str() != "VC").cloned().collect(),
                };
                let items = g.circle_items(me, &spots);
                let labels: Vec<String> = items.iter().map(|i| i.label.clone()).collect();
                let i = if spots.len() > 1 { g.choose_text(me, &format!("Put a {} marker on which circle?", name), &labels, Some(src)).unwrap_or(0) } else { 0 };
                if let Some(c) = spots.get(i) { g.put_mark(me, c, name); env.did = true; if name == "infinity lens" { g.draw(me, 1); } }
            },
            Step::Gift { kind, on } => {
                g.gift_at = on.as_ref().and_then(|t| units_of(g, me, src, ev, env, t).first().and_then(|u| g.cards.get(u)).and_then(|c| c.circle.clone()));
                let k = match kind { Some(k) => *k, None => {
                    let all = [GiftType::Force, GiftType::Accel, GiftType::Protect];
                    let i = g.choose_text(me, "Get which Imaginary Gift?", &all.iter().map(|x| x.label().to_string()).collect::<Vec<_>>(), Some(src)).unwrap_or(0);
                    all[i.min(2)]
                } };
                let _ = g.resolve_gift(me, k);
                g.gift_at = None;
                g.players[me].did.insert("gift");
            }
            Step::DealDamage { who, n } => {
                let p = who.map(|w| side(me, w)).or_else(|| env.sel.first().and_then(|u| g.cards.get(u)).map(|c| c.owner)).unwrap_or(opp);
                let (tc, n) = (g.in_trigger_check, env.num(*n));
                g.in_trigger_check = false;
                let _ = g.deal_damage(p, n);
                g.in_trigger_check = tc;
            }
            Step::Status(s, d) => { let nm = g.players[me].name.clone(); g.log(format!("  {} is in {}!", nm, titled(&[s.clone()], ""))); g.players[me].status.insert(s.clone(), *d); }
            Step::RevealUntil { filter, n } => {
                env.looked.clear();
                env.sel.clear();
                for u in g.players[me].deck.iter().rev().copied().collect::<Vec<_>>() {
                    env.looked.push(u);
                    if filter.matches(g, src, u) { env.sel.push(u); }
                    if env.sel.len() >= *n { break; }
                }
                let names: Vec<String> = env.looked.iter().map(|u| g.cards[u].def.name.clone()).collect();
                g.log(format!("  Revealed: {}.", names.join(", ")));
                env.did = !env.sel.is_empty();
                env.note("revealed", &env.sel.clone());
            }
            Step::GuardAtLeast(n) => { if let Some(b) = g.battle.as_mut() { b.guard_min = b.guard_min.max(*n); } g.log(format!("  Cards from hand must be called to (GC) {} or more at a time this battle!", n)); }
            Step::OrderLimit(n) => g.players[me].order_bonus += n,
            Step::Forget => { env.sel.clear(); }
            Step::ShuffleOpp => g.shuffle(opp),
            Step::OppDraw(n) => { g.draw(opp, *n); }
            Step::Branch(ways) => for (c, s) in ways {
                let keep = env.sel.clone();
                if c.iter().all(|c| c.holds(g, me, src, ev, env)) { run(g, me, src, ev, env, s); }
                env.sel = keep;
            },
            Step::OppChoose { zone, filter, n } => {
                let cand = list(g, opp, *zone, filter, src);
                let what = if *zone == Zone::Hand { "cards from your hand" } else { "of your units" };
                env.sel = g.choose_cards(opp, &format!("Your opponent's effect: choose {} {}", n, what), &cand, *n, *n).unwrap_or_default();
                env.did = !env.sel.is_empty();
            }
            Step::Look(n) => {
                g.looked_at_deck(me);
                g.note_past("looked", src, "deck", "");
                let n = env.num(*n);
                env.looked = g.players[me].deck.iter().rev().take(n).copied().collect();
                env.group.clear();
                env.open = false;
                // "look at the top card, and put it ..."
                env.sel = if env.looked.len() == 1 { env.looked.clone() } else { vec![] };
            }
            Step::FromLooked { filter, max } => {
                let filter = filter.bind(g, me, src, env);
                let them = env.them();
                let cand: Vec<u64> = them.iter().copied().filter(|&u| filter.matches(g, src, u)).collect();
                let names: Vec<String> = them.iter().filter_map(|u| g.cards.get(u)).map(|c| c.def.name.clone()).collect();
                if cand.is_empty() {
                    let nm = g.players[me].name.clone();
                    g.log(format!("  {} finds no matching card.", nm));
                }
                let max = env.num(*max);
                env.sel = pick(g, me, &format!("Looked at: {}. Choose up to {}", names.join(", "), max), &cand, 0, max, &filter).unwrap_or_default();
                env.done.push(("chose", env.sel.clone()));
                env.did = !env.sel.is_empty();
                env.took(max, false);
            }
            Step::RestOfLooked(d) => {
                // what is left of the cards chosen first; the others looked at go along unless the deck is shuffled
                let mut left: Vec<u64> = Vec::new();
                let some = env.open && (env.group != env.sel || env.group.is_empty());
                if some { left = std::mem::take(&mut env.group).into_iter().filter(|u| !env.sel.contains(u)).collect(); env.open = false; }
                if !some || !steps.iter().any(|s| matches!(s, Step::Shuffle)) && left.iter().all(|u| env.looked.contains(u)) {
                    let more: Vec<u64> = env.looked.drain(..).filter(|u| g.cards.get(u).is_some_and(|c| c.zone == "deck") && !left.contains(u) && !(some && env.sel.contains(u))).collect();
                    left.extend(more);
                }
                for &u in &left { send(g, u, *d, false); }
                for v in verb_of(&Act::To(*d)) { if !left.is_empty() { env.done.push((v, left.clone())); } }
            }
            Step::Search { filter, max, zones } => {
                if zones.contains(&Zone::Deck) { g.looked_at_deck(me); }
                let bound = filter.bind(g, me, src, env);
                let cand: Vec<u64> = zones.iter().flat_map(|z| list(g, me, *z, &bound, src)).collect();
                let max = env.num(*max);
                env.sel = pick(g, me, &format!("Search: choose up to {} {}", max, filter.described(max > 1)), &cand, 0, max, &bound).unwrap_or_default();
                if env.sel.iter().any(|u| g.cards[u].zone == "deck") { env.done.push(("searched deck", env.sel.clone())); }
                env.done.push(("chose", env.sel.clone()));
                env.did = !env.sel.is_empty();
                if env.sel.is_empty() {
                    let nm = g.players[me].name.clone();
                    g.log(format!("  {} takes nothing from the deck.", nm));
                }
            }
            Step::ExtraTurn => {
                g.extra_turns.push(crate::engine::state::ExtraTurn { who: me, ..Default::default() });
                env.done.push(("extra turn", vec![src]));
                let n = g.players[me].name.clone();
                g.log(format!("{} gets an additional turn after this one!", n));
                g.push_anim(crate::engine::protocol::AnimEvent::Banner { title: "ADDITIONAL TURN!".into(), subtitle: format!("{} takes another turn after this one", n), color: [190, 130, 255], duration: 2.0 });
            }
            Step::InExtra(what) => if env.done.iter().any(|d| d.0 == "extra turn") {
                if let Some(t) = g.extra_turns.last_mut() {
                    match what {
                        InExtra::NoRidePhase => t.no_ride_phase = true,
                        InExtra::NoMainPhase => t.no_main_phase = true,
                        InExtra::NoStride => t.no_stride = true,
                        InExtra::NoRide => t.no_ride = true,
                        InExtra::StrideSelf => t.stride = Some(src),
                        InExtra::Gets(m) => t.gets = Some((src, m.clone())),
                    }
                }
            },
            Step::GainAutos { zone, filter, n, dur } => {
                let own = |g: &GameState, u: u64| -> Vec<AbilityDef> { g.cards.get(&u).into_iter().flat_map(|c| &c.def.abilities).filter(|a| a.kind == AbilityKind::Auto && a.granted.is_none()).cloned().collect() };
                let f = filter.bind(g, me, src, env);
                let cand: Vec<u64> = list(g, me, *zone, &f, src).into_iter().filter(|u| !own(g, *u).is_empty()).collect();
                let got = pick(g, me, &format!("Choose {} cards: this unit gets an [AUTO] ability of each", n), &cand, *n, *n, &f).unwrap_or_default();
                env.did = !got.is_empty();
                for u in got {
                    let mut list = own(g, u);
                    let texts: Vec<String> = list.iter().map(|a| a.text.clone()).collect();
                    let i = if texts.len() > 1 { g.choose_text(me, "Which of its [AUTO] abilities?", &texts, Some(u)).unwrap_or(0).min(texts.len() - 1) } else { 0 };
                    let gained = Act::Stats { mods: StatMods::default(), dur: *dur, per: None, grant: vec![list.swap_remove(i)] };
                    perform(g, me, src, env, &[src], &gained);
                }
            }
            Step::Win => { let n = g.players[me].name.clone(); g.finish_game(Some(me), format!("{} wins the game by an effect!", n)); }
            Step::Take(t) => env.sel = units_of(g, me, src, ev, env, t),
            Step::Column => {
                // every column with a circle of either player, from left to right for this one
                let turned = if me == 0 { 1 } else { -1 };
                let mut cols: Vec<i32> = (0..2).flat_map(|p| g.players[p].circle_list.iter().filter_map(move |c| crate::engine::state::column_of(p, c))).map(|c| c * turned).collect();
                cols.sort_unstable();
                cols.dedup();
                let names: Vec<String> = cols.iter().map(|c| match c {
                    -1 => "Left column".into(),
                    0 => "Center column".into(),
                    1 => "Right column".into(),
                    c => format!("Accel column {} to the {}", c.abs() - 1, if *c < 0 { "left" } else { "right" }),
                }).collect();
                let i = g.choose_text(me, "Choose a column", &names, Some(src)).unwrap_or(cols.len() / 2);
                env.column = cols.get(i).map(|c| c * turned);
            }
            Step::FromMoved { verb, filter, min, max } => {
                let f = filter.bind(g, me, src, env);
                let from = if *verb == "looked" { env.them() } else { env.of_or_event(verb) };
                let cand: Vec<u64> = from.into_iter().filter(|&u| f.matches(g, src, u)).collect();
                let max = env.num(*max);
                env.sel = pick(g, me, &format!("Choose {}{} of these cards", if *min < max { "up to " } else { "" }, max.min(cand.len())), &cand, env.num(*min).min(cand.len()), max, &f).unwrap_or_default();
                env.done.push(("chose", env.sel.clone()));
                env.did = !env.sel.is_empty();
                env.took(max, false);
            }
            Step::SetTo { to, critical, drive, dur } => for u in units_of(g, me, src, ev, env, to) {
                let mut m = StatMods::default();
                if let Some(n) = critical { m.critical = n - g.critical_of(u); }
                if let Some(n) = drive { m.drive = n - g.drive_of(u); }
                g.add_mods(u, &m, *dur);
            },
            Step::Opp(v) => { run(g, opp, src, ev, env, v); }
            Step::Also(s) => {
                let mut had = std::mem::take(&mut env.sel);
                run(g, me, src, ev, env, std::slice::from_ref(s));
                for u in std::mem::take(&mut env.sel) { if !had.contains(&u) { had.push(u); } }
                env.sel = had;
                env.group = env.sel.clone();
                env.open = true;
                env.did = !env.sel.is_empty();
            }
            Step::Repeat(p, v) => for _ in 0..p.value(g, me, src, env).max(0) { run(g, me, src, ev, env, v); if g.over { return; } },
            Step::Random { who, n } => {
                let p = side(me, *who);
                let mut left = g.players[p].hand.clone();
                env.sel.clear();
                while env.sel.len() < *n && !left.is_empty() { let i = g.roll(left.len()); env.sel.push(left.remove(i)); }
                env.done.push(("chose", env.sel.clone()));
                env.did = !env.sel.is_empty();
            }
            Step::Mute(who, v) => {
                let had = g.mute_calls.replace(side(me, *who));
                run(g, me, src, ev, env, v);
                g.mute_calls = had;
            }
            Step::Apart(v) => { let mut e = Env::default(); run(g, me, src, ev, &mut e, v); env.done.extend(e.done); env.did = e.did; }
            Step::NextStride(words) => {
                g.players[me].fight_used.insert(format!("turn:stride_way:{}", words));
                g.log("  The next stride this turn can be paid another way.");
            }
            Step::Bar(k) => {
                let name = g.cards.get(&src).map(|c| c.def.name.clone()).unwrap_or_default();
                g.players[me].fight_used.insert(if *k == "free_stride" { "turn:free_stride".into() } else { bar_key(k, &name) });
                g.log(match *k { "free_stride" => "  The next stride this turn has no cost.".into(), "bind" => format!("  {} cannot be bound from the drop zone again this turn.", name), "bind_any" => format!("  {} cannot be bound again this turn.", name), k => format!("  [{}] abilities of {} cannot be used again this turn.", k.to_uppercase(), name) });
            }
            Step::Activate(t) => for u in units_of(g, me, src, ev, env, t) {
                let none = EventData::default();
                let Some(def) = g.cards.get(&u).map(|c| c.def.clone()) else { continue; };
                let can: Vec<usize> = (0..def.abilities.len()).filter(|&i| def.abilities[i].kind == AbilityKind::Act && crate::engine::watcher::check_free(g, me, u, i, &none).is_empty()).collect();
                if can.is_empty() { let n = g.describe(u); g.log(format!("  {} has no [ACT] ability that can be used now.", n)); continue; }
                let texts: Vec<String> = can.iter().map(|&i| def.abilities[i].text.clone()).collect();
                let i = if can.len() > 1 { can[g.choose_text(me, "Activate which ability, without paying its cost?", &texts, Some(u)).unwrap_or(0).min(can.len() - 1)] } else { can[0] };
                let _ = g.run_free(me, u, i);
            },
            Step::ForceTo(t) => if let Some(to) = units_of(g, me, src, ev, env, t).first().and_then(|u| g.cards.get(u)).and_then(|c| c.circle.clone()) { g.gather_force(me, &to); },
            Step::AlchemagicLess { cb, free_sb } => { let l = &mut g.players[me].alchemagic_less; l.0 += cb; l.1 |= free_sb; }
            Step::Declare(what, a, b) => {
                let labels: Vec<String> = match *what {
                    "grade" => (*a..=*b).map(|n| format!("Grade {}", n)).collect(),
                    "kind" => vec!["Normal unit".into(), "Trigger unit".into()],
                    _ => { let mut v: Vec<String> = g.players[me].deck.iter().filter_map(|u| g.cards.get(u)).map(|c| c.def.name.clone()).collect(); v.sort(); v.dedup(); v }
                };
                if !labels.is_empty() {
                    let i = g.choose_text(me, "Declare", &labels, Some(src)).unwrap_or(0).min(labels.len() - 1);
                    g.declared = labels[i].clone();
                    let who = g.players[me].name.clone();
                    g.log(format!("  {} declares: {}.", who, labels[i]));
                }
            }
            Step::TurnFlag(k) => { g.players[me].fight_used.insert(k.to_string()); }
            Step::Cradle(t) => for u in units_of(g, me, src, ev, env, t) { g.put_cradle(u); },
            Step::PersonaRide if g.players[me].fight_used.contains("turn:no_persona") => g.log("  There is no more Persona Ride this turn."),
            Step::PersonaRide => g.persona_bonus(me, g.vanguard(me).unwrap_or(src)),
            Step::Double { of, critical, dur } => for u in units_of(g, me, src, ev, env, of) {
                let m = StatMods { power: g.power_of(u, true), critical: if *critical { g.critical_of(u) } else { 0 }, ..Default::default() };
                g.add_mods(u, &m, *dur);
            },
            Step::PlayerRule(ab, dur) => g.give_player_rule(me, src, ab, *dur),
            Step::Attack(t, at) => {
                let v = units_of(g, me, src, ev, env, t);
                env.did = !v.is_empty();
                for u in v { g.forced.push((me, u, *at)); }
            }
            Step::Redirect(t, guards) => {
                let v = units_of(g, me, src, ev, env, t);
                env.did = v.first().is_some_and(|u| g.redirect_attack(*u, *guards));
            }
            Step::Dominate(t, stand) => {
                let v: Vec<u64> = units_of(g, me, src, ev, env, t).into_iter().filter(|u| g.cards.get(u).is_some_and(|c| c.owner != me && c.zone == "field")).collect();
                if *stand { run_steps(g, me, src, ev, env, &[Step::Do(t.clone(), Act::Stand)]); }
                for u in &v { g.add_mods(*u, &StatMods { flags: vec!["dominated".into()], ..Default::default() }, Duration::Turn); }
                env.did = !v.is_empty();
                env.sel = v;
            }
            Step::Divine { to, may } => for h in units_of(g, me, src, ev, env, to) {
                let soul = g.players[me].soul.clone();
                let name = g.describe(h);
                if let Ok(v) = g.choose_cards(me, &format!("Choose a card from your soul as a divine gauge for {}", name), &soul, usize::from(!*may), 1) { for u in v { g.attach(h, u, "divine"); env.note("put", &[u]); env.did = true; } }
            },
            Step::NoRide(f, dur) => { let f = f.bind(g, me, src, env); g.log(format!("  Cannot be ridden now: {}.", f.describe())); g.players[me].no_ride.push((f, *dur)); }
            Step::Persona(p) => match p {
                PersonaDo::Skill => { let _ = g.use_persona_skill(src, ev); }
                PersonaDo::Own(t) => for u in units_of(g, me, src, ev, env, t) { let _ = g.use_own_skill(src, u, ev); },
                PersonaDo::Gauge { on, name } => for u in units_of(g, me, src, ev, env, on) { g.put_persona(u, name); },
                PersonaDo::Marker(n) => { env.did = g.put_arcana(me, n); }
                PersonaDo::MarkerOf(t) => for u in units_of(g, me, src, ev, env, t) { env.did = g.put_arcana_of(me, u); },
                PersonaDo::Raise { of, arcana } => for u in units_of(g, me, src, ev, env, of) { env.did |= g.raise_persona(u, *arcana); },
                PersonaDo::Again => if let (Some(h), Some(u)) = (ev.card, ev.by_uid) {
                    let name = g.cards.get(&u).map(|c| low(&c.def.name)).unwrap_or_default();
                    if g.players[me].fight_used.contains(&format!("woke:{}", name)) { g.raise_persona(h, false); }
                },
            },
            Step::StrideSelf => { g.stride_on(me, src); let _ = g.check_timing(); }
            Step::SwitchRows => for (a, b) in [("FL", "BL"), ("FR", "BR")] {
                let at = |g: &GameState, c: &str| g.players[opp].circles.get(c).copied();
                match (at(g, a), at(g, b)) {
                    (Some(x), Some(y)) => g.swap_units(x, y),
                    (Some(x), None) => g.move_to_one_of(opp, x, &[b.to_string()]),
                    (None, Some(y)) => g.move_to_one_of(opp, y, &[a.to_string()]),
                    _ => {}
                }
            },
            Step::Sort { rest, to } => {
                let cards: Vec<u64> = if *rest { env.looked.drain(..).filter(|u| g.cards.get(u).is_some_and(|c| c.zone == "deck")).collect() } else { env.sel.clone() };
                let places: Vec<String> = to.iter().map(|d| match d { Dest::DeckTop => "Top of the deck", Dest::DeckBottom => "Bottom of the deck", Dest::Soul => "Into the soul", Dest::Drop => "Drop zone", Dest::Bind => "Bind it", _ => "Into your hand" }.to_string()).collect();
                for u in cards {
                    let name = g.cards.get(&u).map(|c| c.def.name.clone()).unwrap_or_default();
                    let i = g.choose_text(me, &format!("Where does {} go?", name), &places, Some(u)).unwrap_or(0);
                    if let Some(d) = to.get(i) { send(g, u, *d, false); for v in verb_of(&Act::To(*d)) { env.note(v, &[u]); } }
                }
            }
            Step::SwapZones(f, z) => {
                let mine = list(g, me, Zone::Hand, f, src);
                let there = list(g, me, *z, &CardFilter::default(), src);
                env.did = false;
                if !mine.is_empty() && !there.is_empty() {
                    let a = g.choose_cards(me, "Swap which card from your hand?", &mine, 1, 1).unwrap_or_default();
                    let b = g.choose_cards(me, &format!("Swap it with which card ({})?", z.label()), &there, 1, 1).unwrap_or_default();
                    if let (Some(&a), Some(&b)) = (a.first(), b.first()) {
                        send(g, b, Dest::Hand, false);
                        send(g, a, match z { Zone::Damage => Dest::Damage, Zone::Drop => Dest::Drop, Zone::Bind => Dest::Bind, _ => Dest::Soul }, false);
                        env.note("put", &[a]);
                        env.sel = vec![a];
                        env.did = true;
                    }
                }
            }
            Step::Match { to, of, what, dur } => {
                if let Some(&o) = units_of(g, me, src, ev, env, of).first() {
                    let (pw, sh, cr) = (g.power_now(o), g.shield_of(o), g.critical_of(o));
                    for u in units_of(g, me, src, ev, env, to) {
                        if u == o { continue; }
                        let mut m = StatMods::default();
                        if what.contains(&"name") { let n = low(&g.cards[&o].def.name); m.flags.push(format!("named:{}", n)); }
                        if what.contains(&"power") { m.power = pw - g.power_now(u); }
                        if what.contains(&"shield") { m.shield = sh - g.shield_of(u); }
                        if what.contains(&"critical") { m.critical = cr - g.critical_of(u); }
                        g.add_mods(u, &m, *dur);
                    }
                }
            }
            Step::Ban { what, dur, of } => for (key, say) in what.keys(g, env) {
                match of {
                    Some(t) => for u in units_of(g, me, src, ev, env, t) {
                        g.log(format!("  In the battles of {}: {}.", g.describe(u), say));
                        g.add_mods(u, &StatMods { flags: vec![format!("ban:{}", key)], ..Default::default() }, *dur);
                    },
                    None => { g.log(format!("  {} {}.", say, match dur { Duration::Battle => "this battle", Duration::Turn => "this turn", _ => "until the end of the next turn" })); g.players[opp].status.insert(format!("ban:{}", key), *dur); }
                }
            },
            Step::Shuffle => { env.looked.clear(); g.shuffle(me); }
            Step::Do(t, act) => {
                let units: Vec<u64> = match t {
                    Target::This => vec![src],
                    Target::Chosen => env.sel.clone(),
                    Target::ChosenAndThis => { let mut v = env.sel.clone(); if !v.contains(&src) { v.push(src); } v }
                    Target::EventCard => ev.card.into_iter().collect(),
                    Target::Attacker => g.battle.as_ref().map(|b| b.attacker).into_iter().collect(),
                    Target::Both(..) | Target::Moved(_) | Target::Host | Target::Rest(_) | Target::Looked | Target::Unpicked => units_of(g, me, src, ev, env, t),
                    Target::Boosted => ev.boosted.or_else(|| g.battle.as_ref().map(|b| b.attacker)).into_iter().collect(),
                    Target::Group { who, zone, filter } => list(g, side(me, *who), *zone, &filter.bind(g, me, src, env), src),
                };
                env.did = !units.is_empty();
                perform(g, me, src, env, &units, act);
                if matches!(t, Target::Chosen) && units == env.group && !matches!(act, Act::To(Dest::Reveal) | Act::Stats { .. } | Act::Stand | Act::Rest) { env.group.clear(); env.open = false; }
                if env.did { for v in verb_of(act) { env.note(v, &units); } }
            }
            Step::Equip { to, n } => for h in units_of(g, me, src, ev, env, to) {
                for _ in 0..*n { if let Some(u) = g.players[me].deck.last().copied() { g.attach(h, u, "gauge"); } }
                let name = g.describe(h);
                g.log(format!("  {} equip gauge for {}.", n, name));
            },
            Step::AddPower { to, of, original, dur } => {
                let n: i64 = units_of(g, me, src, ev, env, of).iter().map(|u| if *original || g.cards[u].zone != "field" { g.cards[u].def.power } else { g.power_of(*u, true) }).sum();
                for u in units_of(g, me, src, ev, env, to) { g.add_mods(u, &StatMods { power: n, ..Default::default() }, *dur); }
            }
            Step::NoGuardGrade(a, b) => {
                if let Some(x) = g.battle.as_mut() { x.guard_ban.push((*a, *b)); }
                g.log(format!("  Grade {} cards cannot be called to (GC) from hand this battle!", if a == b { a.to_string() } else { format!("{} or less", b) }));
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
            Step::Either(conds, yes, no) => {
                let s = if conds.iter().all(|c| c.holds(g, me, src, ev, env)) { yes } else { no };
                run(g, me, src, ev, env, std::slice::from_ref(&**s));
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
                let (cost, once) = g.cheaper(src, g.kind_now, cost);
                let cost = &cost.bound(g, me, src, env);
                let ok = g.can_pay(me, src, cost)
                    && g.ask_yesno(me, &format!("Pay the cost?\nCost: {}\n{}", cost.display_text(), text), Some(src)).unwrap_or(false)
                    && g.pay_cost(me, src, cost).is_ok();
                env.did = ok;
                if ok { g.used_discount(src, &once); }
                if ok { let v = std::mem::take(&mut g.paid); env.paid(v); }
                if ok { run(g, me, src, ev, env, inner); }
            }
            Step::Later { battle, steps } => g.delayed.push(Delayed {
                battle: *battle,
                me,
                src,
                sel: env.sel.clone(),
                done: env.done.clone(),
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
    g.hint = outer;
}

/// Is this about the choice before it: "if you do", "if it is a grade 3"?
fn on_choice(c: &Cond) -> bool {
    match c { Cond::Did(_) | Cond::Picked(_) => true, Cond::Not(c) => on_choice(c), _ => false }
}

/// The steps to come that hang on the choice before them, for the bot.
fn hangs(steps: &[Step]) -> Vec<Step> {
    steps.iter().take_while(|s| !matches!(s, Step::Choose { .. } | Step::ChooseFrom { .. } | Step::Search { .. } | Step::FromLooked { .. } | Step::FromMoved { .. } | Step::OppChoose { .. } | Step::May(..) | Step::Pay(..)))
        .filter(|s| match s { Step::If(c, _) | Step::Either(c, _, _) => c.iter().any(on_choice), Step::Branch(ways) => ways.iter().any(|w| w.0.iter().any(on_choice)), _ => false }).cloned().collect()
}

/// What the steps to come do with the cards that are chosen before them, for the bot.
fn aim_of(steps: &[Step]) -> Option<Aim> {
    for s in steps {
        let found = match s {
            // shown first: what becomes of it comes after that
            Step::Do(_, Act::To(Dest::Reveal)) => None,
            Step::If(c, _) | Step::Either(c, _, _) if c.iter().any(on_choice) => None,
            Step::Branch(ways) if ways.iter().any(|w| w.0.iter().any(on_choice)) => None,
            Step::Do(Target::Chosen | Target::ChosenAndThis, act) => Some(match act {
                Act::Stats { mods, grant, .. } => {
                    if mods.power > 0 { Aim::Power(mods.power) } else if mods.critical > 0 || mods.drive > 0 { Aim::Critical }
                    else if mods.power < 0 || mods.critical < 0 || mods.shield < 0 { Aim::Bad }
                    else if mods.flags.iter().any(|f| matches!(f.as_str(), "no_hit" | "no_retire" | "no_retire_any")) { Aim::Safe }
                    else if mods.shield > 0 || !grant.is_empty() { Aim::Good } else { Aim::Unknown }
                }
                Act::CannotBeHit => Aim::Safe,
                Act::Retire | Act::Lock { .. } | Act::Rest | Act::Delete => Aim::Bad,
                Act::Stand => Aim::Stand,
                Act::Call(_) => Aim::Call,
                Act::Ride { .. } | Act::Legion => Aim::Ride,
                Act::To(d) => Aim::Go(*d),
                Act::ShuffleIn => Aim::Go(Dest::DeckBottom),
                Act::Unlock | Act::Heal | Act::TimeLeap | Act::MoveTo(_) | Act::Harmony | Act::Arm | Act::Attach(_) | Act::PlayOrder => Aim::Good,
                _ => Aim::Unknown,
            }),
            Step::Double { of: Target::Chosen, .. } => Some(Aim::Power(10000)),
            Step::AddPower { to: Target::Chosen, .. } => Some(Aim::Power(10000)),
            Step::Attack(Target::Chosen, _) => Some(Aim::Good),
            Step::Dominate(Target::Chosen, _) | Step::Redirect(Target::Chosen, _) => Some(Aim::Bad),
            Step::If(_, v) | Step::May(_, v) | Step::Pay(_, _, v) | Step::Repeat(_, v) | Step::Mute(_, v) | Step::Opp(v) => aim_of(v),
            Step::Either(_, a, b) => aim_of(std::slice::from_ref(a)).or_else(|| aim_of(std::slice::from_ref(b))),
            Step::Branch(ways) => ways.iter().find_map(|w| aim_of(&w.1)),
            // another choice: what was chosen before was not for this
            Step::Choose { .. } | Step::ChooseFrom { add: false, .. } | Step::Search { .. } | Step::FromLooked { .. } | Step::FromMoved { .. } | Step::OppChoose { .. } => return None,
            _ => None,
        };
        if found.is_some() { return found; }
    }
    None
}

fn units_of(g: &GameState, me: usize, src: u64, ev: &EventData, env: &Env, t: &Target) -> Vec<u64> {
    match t {
        Target::This => vec![src],
        Target::Chosen => env.sel.clone(),
        Target::ChosenAndThis => { let mut v = env.sel.clone(); if !v.contains(&src) { v.push(src); } v }
        Target::EventCard => ev.card.into_iter().collect(),
        Target::Attacker => g.battle.as_ref().map(|b| b.attacker).into_iter().collect(),
        Target::Boosted => ev.boosted.or_else(|| g.battle.as_ref().map(|b| b.attacker)).into_iter().collect(),
        Target::Moved(v) => env.of_or_event(v),
        Target::Looked => env.looked.iter().copied().filter(|u| g.cards.get(u).is_some_and(|c| c.zone == "deck") && !env.sel.contains(u)).collect(),
        Target::Host => g.host_of(src).into_iter().collect(),
        Target::Unpicked => list(g, me, Zone::Hand, &CardFilter::default(), 0).into_iter().filter(|u| !env.sel.contains(u)).collect(),
        Target::Rest(true) if env.open => env.group.iter().copied().filter(|u| !env.sel.contains(u)).collect(),
        Target::Rest(_) => if env.open && !env.group.is_empty() && env.group != env.sel { env.group.iter().copied().filter(|u| !env.sel.contains(u)).collect() } else { env.looked.iter().copied().filter(|u| g.cards.get(u).is_some_and(|c| c.zone == "deck") && !env.sel.contains(u)).collect() },
        Target::Both(a, b) => { let mut v = units_of(g, me, src, ev, env, a); for u in units_of(g, me, src, ev, env, b) { if !v.contains(&u) { v.push(u); } } v }
        Target::Group { who, zone, filter } => list(g, side(me, *who), *zone, &filter.bind(g, me, src, env), src),
    }
}

/// "in the same column as this unit": known only when it is carried out
fn fix_spot(g: &GameState, src: u64, env: &Env, how: &mut CallSpot) {
    let of = |u: u64| g.cards.get(&u).and_then(|c| c.circle.clone());
    if let Some(f) = &how.column_of {
        let me = g.cards.get(&src).map(|c| c.owner).unwrap_or(0);
        how.spot.columns = Some([Zone::Field, Zone::Locked].iter().flat_map(|z| list(g, me, *z, f, src)).filter_map(|u| g.column(u)).collect());
    }
    // (no column at all, and there is no circle for the card)
    if how.column_self { how.spot.columns = Some(g.last_column(src).into_iter().collect()); how.spot.not = of(src); }
    if how.column_chosen {
        let at = |u: &u64| g.column(*u).or_else(|| env.places.get(u).copied());
        let that = env.moved("chose").iter().rev().copied().find(|u| at(u).is_some()).or_else(|| env.event.as_ref().map(|e| e.1).filter(|u| at(u).is_some()));
        how.spot.columns = Some(that.and_then(|u| at(&u)).into_iter().collect());
        if how.another { how.spot.not = that.and_then(of); }
    }
}

/// "call a card from your hand" has only happened if a card was there
pub fn verb_of(a: &Act) -> &'static [&'static str] {
    match a {
        Act::Retire => &["retired"],
        Act::Call { .. } => &["called"],
        Act::To(Dest::Drop) => &["discarded", "put", "to drop"],
        Act::To(Dest::Bind | Dest::BindDown) => &["bound", "to bind"],
        Act::To(Dest::Reveal) => &["revealed"],
        Act::To(Dest::DeckTop) => &["returned", "put", "top"],
        Act::To(Dest::DeckBottom) => &["returned", "put", "bottom"],
        Act::To(Dest::Hand) => &["returned", "put", "to hand"],
        Act::ShuffleIn => &["returned", "put", "to deck"],
        Act::To(Dest::Soul) => &["put", "to soul"],
        Act::To(Dest::Damage | Dest::DamageDown) => &["put", "to damage"],
        Act::To(Dest::Order) => &["put", "to order"],
        Act::Perform("sung") => &["sung"],
        Act::Perform(_) => &["operated"],
        Act::To(Dest::Prison) => &["imprisoned"],
        Act::To(_) => &["put"],
        Act::Lock { .. } => &["locked"],
        Act::PutLocked(_) => &["locked", "put"],
        Act::Unlock => &["unlocked"],
        Act::Ride { .. } => &["rode"],
        Act::Stand => &["stood"],
        Act::Rest => &["rested"],
        Act::Heal => &["healed"],
        Act::Arm => &["armed"],
        Act::PlayOrder => &["played"],
        Act::FaceUp(_) => &["turned"],
        Act::TimeLeap => &["called", "leaped"],
        _ => &[],
    }
}

fn perform(g: &mut GameState, me: usize, src: u64, env: &mut Env, units: &[u64], act: &Act) {
    match act {
        Act::Stats { mods, dur, per, grant } => {
            for &u in units {
                for a in grant {
                    if g.has_flag(u, "no_gain") { let n = g.describe(u); g.log(format!("  {} cannot gain abilities.", n)); break; }
                    let mut a = a.clone();
                    a.granted = Some(*dur);
                    let name = g.cards.get(&u).map(|c| c.def.name.clone()).unwrap_or_default();
                    g.log(format!("  {} gets: {}", name, a.text));
                    g.hear(std::slice::from_ref(&a));
                    if let Some(c) = g.cards.get_mut(&u) { c.def.abilities.push(a); }
                }
            }
            let k = per.as_ref().map(|p| p.value(g, me, src, env)).unwrap_or(1);
            if k == 0 { return; }
            let m = scale(mods, k);
            if units.contains(&src) { env.gained += m.power; }
            for &u in units { g.add_mods(u, &m, *dur); }
        }
        Act::Retire => for &u in units {
            if g.cards.get(&u).is_some_and(|c| c.owner != g.cards.get(&src).map_or(me, |s| s.owner)) && g.has_flag(u, "no_retire") || g.has_flag(u, "no_retire_any") { let n = g.describe(u); g.log(format!("  {} cannot be retired by card effects!", n)); continue; }
            g.retire_unit(u);
        },
        Act::To(d) => for &u in units {
            let kept = match d { Dest::Soul => "no_soul", Dest::DeckTop | Dest::DeckBottom => "no_deck", _ => "" };
            if !kept.is_empty() && g.cards.get(&u).is_some_and(|c| c.zone == "field") && g.has_flag(u, kept) { let n = g.describe(u); g.log(format!("  {} stays where it is.", n)); continue; }
            let hand = g.cards.get(&u).is_some_and(|c| c.zone == "hand");
            send(g, u, *d, hand && *d == Dest::Drop);
        },
        Act::ShuffleIn => for &u in units { send(g, u, Dest::DeckTop, false); },
        Act::Call(how) => {
            let mut how = how.clone();
            fix_spot(g, src, env, &mut how);
            let mut used: Vec<String> = Vec::new();
            for &u in units {
                if !g.cards.get(&u).is_some_and(|c| (c.def.is_unit() || c.def.rules.as_unit.is_some()) && c.zone != "field") { continue; }
                // a card is called to its owner's circles, by its owner
                let me = g.cards[&u].owner;
                if how.gc { g.call_to_gc(me, u, how.rest); g.choose_guarded(u); continue; }
                if g.self_rules(u).contains(&&SelfWhat::NoCall) { let n = g.describe(u); g.log(format!("  {} cannot be called to (RC).", n)); continue; }
                let mut spots = g.spots(me, &how.spot);
                if how.separate || how.one_column || how.other_rows { spots.retain(|c| !used.contains(c)); }
                if let Some(first) = used.first().cloned() {
                    if how.one_column { spots.retain(|c| crate::engine::special::same_column(c, &first)); }
                    if how.other_rows { spots.retain(|c| is_front_circle(c) != is_front_circle(&first)); }
                } else if how.one_column && units.len() > 1 {
                    // the first one leaves room for the second
                    spots = spots.iter().filter(|c| spots.iter().any(|d| d != *c && crate::engine::special::same_column(c, d))).cloned().collect();
                }
                if let Some(c) = g.call_to_one_of(me, u, &spots, how.rest) { used.push(c); }
            }
        }
        Act::PowerTo(p) => for &u in units { let now = g.power_of(u, true); g.add_mods(u, &StatMods { power: p - now, ..Default::default() }, Duration::Turn); },
        Act::CritTo(n) => for &u in units { let now = g.critical_of(u); g.add_mods(u, &StatMods { critical: n - now, ..Default::default() }, Duration::Turn); },
        Act::GradeTo(n) => for &u in units { let now = g.grade_of(u); g.add_mods(u, &StatMods { grade: n - now, ..Default::default() }, Duration::Turn); },
        Act::Perform(what) => for &u in units { let n = g.describe(u); g.log(format!("  {} is {}.", n, what)); g.emit(EventData { name: what.to_string(), card: Some(u), player: Some(me), ..Default::default() }); },
        Act::SetPower(p) => for &u in units { g.add_mods(u, &StatMods { base_power: Some(*p), ..Default::default() }, Duration::Turn); },
        Act::Become(s) => for &u in units { g.set_state(u, s, Duration::Turn); g.emit(EventData { name: "became".into(), card: Some(u), by: Some(s.clone()), ..Default::default() }); },
        Act::Lock { omega } => for &u in units { if g.has_flag(u, "no_lock") { let n = g.describe(u); g.log(format!("  {} cannot be locked!", n)); } else { g.lock(u, *omega); } },
        Act::PutLocked(how) => {
            let mut how = how.clone();
            fix_spot(g, src, env, &mut how);
            for &u in units { g.put_locked(u, &how.spot); }
        }
        Act::Unlock => for &u in units { g.unlock(u); },
        Act::Cheaper { what, n, next, kind, dur } => for &u in units {
            let k = match kind { Some(AbilityKind::Act) => "act", Some(AbilityKind::Auto) => "auto", _ => "any" };
            g.add_mods(u, &StatMods { flags: vec![format!("cheap:{}:{}:{}:{}", what, n, if *next { "next" } else { "all" }, k)], ..Default::default() }, *dur);
            let name = g.describe(u);
            g.log(format!("  {}: {} costs {} less!", name, if *what == "cb" { "Counter-Blast" } else { "Soul-Blast" }, n));
        },
        Act::KeepLocked => for &u in units { if g.players.iter().any(|p| p.locked.contains(&u)) { if let Some(c) = g.cards.get_mut(&u) { c.flags.insert("omega".into()); } } },
        Act::Delete => for &u in units {
            let name = g.cards.get(&u).map(|c| c.def.name.clone()).unwrap_or_default();
            let new = g.cards.get_mut(&u).is_some_and(|c| c.flags.insert("deleted".into()));
            if new { g.emit(EventData { name: "deleted".into(), card: Some(u), ..Default::default() }); }
            g.log(format!("  {} is deleted: no text, power 0!", name));
        },
        Act::LoseAbilities { kinds, barred, dur } => for &u in units { g.lose_abilities(u, kinds, *barred, *dur); },
        Act::AsHeart => for &u in units { env.did = g.place_as_heart(u); },
        Act::TimeLeap => for &u in units { g.time_leap(me, src, u); },
        Act::Arm => for &u in units { if let Some(v) = g.vanguard(me) { if g.can_arm(v, u) { g.attach(v, u, "arms"); g.emit(EventData { name: "armed".into(), card: Some(v), by_uid: Some(u), ..Default::default() }); } } },
        Act::Attach(kind) => for &u in units { g.attach(src, u, kind); },
        Act::MoveTo(how) => for &u in units {
            if how.gc { g.move_to_gc(u); g.choose_guarded(u); continue; }
            if g.has_flag(u, "no_move") { continue; }
            let mut how = how.clone();
            fix_spot(g, src, env, &mut how);
            let owner = g.cards.get(&u).map(|c| c.owner).unwrap_or(me);
            let spots = g.spots(owner, &how.spot);
            g.move_to_one_of(me, u, &spots);
        },
        Act::Swap => if let ([a, b], false) = (units, units.iter().any(|u| g.has_flag(*u, "no_move"))) { g.swap_units(*a, *b); },
        Act::PlayOrder => for &u in units { let _ = g.play_by_ability(me, u); },
        Act::Ride { .. } if g.players[me].fight_used.contains("turn:no_effect_ride") => g.log("  Cannot ride by card effects this turn."),
        Act::Ride { rest } => if let Some(&u) = units.first() {
            if g.cards.get(&u).is_some_and(|c| c.def.is_unit()) && g.ride_unit(me, u, true).is_ok() { env.did = true; if *rest { g.set_rest(u, true); } }
        },
        Act::Legion => if let (Some(&m), Some(vg)) = (units.first(), g.vanguard(me)) { env.did = g.legion(me, vg, m); },
        Act::Stand | Act::Rest => {
            let rest = matches!(act, Act::Rest);
            let turned: Vec<u64> = units.iter().copied().filter(|u| g.cards.get(u).is_some_and(|c| c.zone == "field" && c.rest != rest)).filter(|u| rest || !g.has_flag(*u, "no_stand_ever")).collect();
            for &u in &turned { g.set_rest(u, rest); }
            for u in turned { g.emit(EventData { name: if rest { "rested" } else { "stood" }.into(), card: Some(u), ..Default::default() }); }
        }
        Act::Harmony => for &u in units { for (a, b) in [(u, src), (src, u)] {
            // a unit that already is in harmony does not become it again (14.36.1.3.1)
            if !g.has_flag(a, "harmony") { g.emit(EventData { name: "became".into(), card: Some(a), by: Some("harmony".into()), ..Default::default() }); } if let Some(c) = g.cards.get_mut(&a) { c.flags.insert(format!("harmony:{}", b)); } } },
        Act::Heal => for &u in units {
            if g.cards.get(&u).is_some_and(|c| c.zone == "damage") {
                g.move_card(u, "drop", None, Some(true), false, false, false);
                g.log("  Healed 1 damage!");
            }
        },
        Act::FaceUp(b) => for &u in units { if let Some(c) = g.cards.get_mut(&u) { c.face_up = *b; } },
        Act::CannotBeHit => for &u in units {
            let name = g.cards.get(&u).map(|c| c.def.name.clone()).unwrap_or_default();
            if let Some(b) = g.battle.as_mut() { b.no_hit.insert((u, src)); }
            g.log(format!("  {} cannot be hit this battle!", name));
        },
        Act::NullifyCannotBeHit => for &u in units {
            let Some(b) = g.battle.as_mut() else { continue };
            let had = b.no_hit.len();
            b.no_hit.retain(|x| x.1 != u);
            if b.no_hit.len() < had { let name = g.describe(u); g.log(format!("  {}: its \"cannot be hit\" is nullified!", name)); }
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
        base_power: m.base_power,
        base_critical: m.base_critical,
        base_shield: m.base_shield,
    }
}

/// One "[CONT] if ..., X gets ..." clause.
#[derive(Debug, Clone)]
pub struct ContPart {
    pub conds: Vec<Cond>,
    pub target: Target,
    pub mods: StatMods,
    pub per: Option<Per>,
}

/// "[CONT] if ..., X gets "[AUTO]...""
#[derive(Debug, Clone)]
pub struct Give { pub conds: Vec<Cond>, pub target: Target, pub grant: Vec<AbilityDef>, pub copy: Option<CopyFrom> }

/// "gets all of that card's ACT abilities": from such cards, abilities of these kinds
#[derive(Debug, Clone)]
pub struct CopyFrom { pub from: Vec<(Side, Zone, CardFilter)>, pub kinds: Vec<AbilityKind>, pub divine: bool }

impl CopyFrom {
    pub fn abilities(&self, g: &GameState, me: usize, src: u64) -> Vec<(u64, usize, AbilityDef)> {
        let mut v = Vec::new();
        for (w, z, f) in &self.from {
            for u in list(g, side(me, *w), *z, f, src) {
                for (i, a) in g.cards[&u].def.abilities.iter().enumerate() {
                    if a.granted.is_some() || a.from_cont.is_some() || a.gives.iter().any(|x| x.copy.is_some()) { continue; }
                    if self.kinds.contains(&a.kind) || self.divine && a.limit == Some("divine") { v.push((u, i, a.clone())); }
                }
            }
        }
        v
    }
}

impl Give {
    pub fn targets(&self, g: &GameState, me: usize, src: u64) -> Vec<u64> {
        if !self.conds.iter().all(|c| c.holds(g, me, src, &EventData::default(), &Env::default())) { return Vec::new(); }
        units_of(g, me, src, &EventData::default(), &Env::default(), &self.target)
    }
}

impl ContPart {
    pub fn mods_for(&self, g: &GameState, me: usize, src: u64, uid: u64) -> Option<StatMods> {
        let hit = match &self.target {
            Target::This => uid == src,
            Target::Group { who, zone, filter } => listed(g, side(me, *who), *zone, filter, src, uid),
            t => units_of(g, me, src, &EventData::default(), &Env::default(), t).contains(&uid),
        };
        if !hit || !self.conds.iter().all(|c| c.holds(g, me, src, &EventData::default(), &Env::default())) { return None; }
        let k = self.per.as_ref().map(|p| p.value(g, me, src, &Env::default())).unwrap_or(1);
        (k > 0).then(|| scale(&self.mods, k))
    }
}
