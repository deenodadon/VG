//! The bot's first impression: every answer it could give, with a mark. The best mark is what it
//! plays when there is no time to think, and in its head it plays both sides this way.
use super::brings::{by_circle, part, Look};
use super::taste::taste;
use super::worth::*;
use super::{guard, Choice};
use crate::engine::watcher;
use crate::cards::effects::{Dest, Step, Zone};
use crate::cards::{AbilityDef, AbilityKind, CardType, Format, GiftType, SkillIcon};
use crate::engine::protocol::{DecisionKind, DecisionOption, DecisionRequest};
use crate::engine::ctx::AbilityCtx;
use crate::engine::state::{back_of, is_front_circle, EventData, GameState};
use std::cell::{Cell, OnceCell};

/// What an effect is going to do with the cards it asks a player to choose.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Aim { #[default] Unknown, Power(i64), Critical, Stand, Good, Bad, Safe, Call, Ride, Go(Dest) }

/// What an effect that is being carried out is about, so that a choice is not made blindly.
#[derive(Clone, Default)]
pub struct Hint {
    /// what it will do with the cards it lets a player choose
    pub aim: Aim,
    /// what of it only comes if something is chosen, or the right thing
    pub hangs: Vec<Step>,
    /// the cards chosen so far
    pub chosen: Vec<u64>,
    /// the card of the event that set it off
    pub event: Option<u64>,
}

fn one(i: usize, score: f32) -> Choice { Choice { pick: vec![i], score, ..Default::default() } }

/// The other side as a target.
pub struct Foe { vanguard: Option<u64>, against: i64, loss: [f32; 6], shields: f32, rears: Vec<(u64, i64, f32)> }

impl Foe {
    pub fn new(g: &GameState, opp: usize) -> Foe {
        let vanguard = g.vanguard(opp);
        let (d, most) = (g.players[opp].damage.len(), limit(g, opp));
        let now = damage_done(most, d);
        let rears: Vec<(u64, i64, f32)> = g.units_in(opp, "frontRC").into_iter().map(|u| (u, g.power_of(u, false), unit_worth(g, u))).collect();
        let cutters = rears.iter().filter(|r| g.has_intercept(r.0)).count();
        Foe {
            vanguard,
            against: vanguard.map_or(0, |v| g.power_of(v, false)),
            loss: std::array::from_fn(|c| damage_done(most, d + c) - now),
            shields: g.players[opp].hand.len() as f32 + taste().cutter * cutters as f32,
            rears,
        }
    }
    fn way_out(&self, loss: f32, steps: i64) -> f32 {
        if steps == 0 { return 0.0; }
        let cost = guard_cost(steps);
        let k = taste();
        if self.shields * k.afford < cost { loss } else { loss.min(cost) + 0.04 * cost + if loss > 9.0 { k.press } else { 0.0 } }
    }
    /// An attack on the vanguard.
    pub fn front(&self, power: i64, critical: i32) -> f32 { self.way_out(self.loss[critical.clamp(0, 5) as usize], steps(power, self.against)) }
    fn rear(&self, power: i64, r: &(u64, i64, f32)) -> f32 { self.way_out(r.2 * taste().rear, steps(power, r.1)) }
    /// The best use of an attack.
    pub(super) fn worth(&self, power: i64, critical: i32) -> f32 {
        self.rears.iter().map(|r| self.rear(power, r)).fold(self.front(power, critical), f32::max)
    }
    /// The same while a trigger may still come to its help.
    fn hope(&self, power: i64, critical: i32) -> f32 {
        let w = self.worth(power, critical);
        w.max(taste().hope * self.worth(power + 10000, critical))
    }
}

/// Power a card would have on this circle, as far as the table shows.
fn power_on(g: &GameState, p: usize, uid: u64, circle: &str) -> i64 {
    let mut w = g.cards[&uid].def.power;
    let me = &g.players[p];
    for m in me.markers.get(circle).into_iter().flatten() {
        w += match (m.clan, m.tier) { (GiftType::Force, 1) | (GiftType::Accel, 1) => 10000, (GiftType::Accel, 2) => 5000, _ => 0 };
    }
    if me.persona_ride && is_front_circle(circle) { w += 10000; }
    w
}

/// Power and critical that its own [CONT]s give a card, as if it were on (RC) already.
fn own_conts(g: &GameState, uid: u64) -> (i64, i32) {
    if g.cards[&uid].zone == "field" { return (0, 0); }
    let ctx = AbilityCtx::readonly(g, uid, EventData::default());
    let on_rc = |a: &&AbilityDef| a.kind == AbilityKind::Cont && (a.zones.is_empty() || a.zones.iter().any(|z| z == "RC" || z == "field"));
    g.cards[&uid].def.abilities.iter().filter(on_rc).filter(|a| a.condition.as_ref().is_none_or(|f| f(&ctx))).filter_map(|a| a.cont_aura.as_ref()?(&ctx, uid)).fold((0, 0), |s, m| (s.0 + m.power, s.1 + m.critical))
}

/// The front circle of a column.
fn front_of(circle: &str) -> &str { match circle { "BL" => "FL", "BC" => "VC", "BR" => "FR", c => c } }

fn boosts(g: &GameState, uid: u64) -> bool { g.cards[&uid].def.skill == Some(SkillIcon::Boost) || g.cards[&uid].zone == "field" && g.has_boost(uid) }

/// A unit as its column sees it: the power and critical it attacks with, whether it boosts, and
/// the power it adds from behind.
#[derive(Clone, Copy)]
struct Body { uid: u64, power: i64, critical: i32, boosts: bool, behind: i64 }

impl Body {
    fn of(g: &GameState, uid: u64, power: i64, critical: i32, boosts: bool) -> Body {
        let (p, c) = surge(g, uid, false);
        Body { uid, power: power + p, critical: critical + c, boosts, behind: power + if boosts { surge(g, uid, true).0 } else { 0 } }
    }
}

/// The units of a column with their power, as they stand or would stand.
struct Column { front: Option<(i64, i32)>, back: Option<i64> }

impl Column {
    fn worth(&self, foe: &Foe) -> f32 {
        match self.front { Some((p, c)) => foe.hope(p + self.back.unwrap_or(0), c), None => 0.0 }
    }
}

/// An ability of a unit on the table that can still be used this turn: which one, the blasts it
/// asks for, and what it brings before they are paid.
struct Rival { uid: u64, at: usize, cb: usize, sb: usize, eb: usize, gain: f32 }

/// All a player's columns, worked out once for a decision, when they are asked for.
/// `spent`: seen as it will be when all units but this one have attacked. `tired`: this unit will
/// be resting when the ability goes off that is looked at.
pub struct Table<'a> { pub g: &'a GameState, pub me: usize, foe: OnceCell<Foe>, units: OnceCell<Vec<Body>>, rivals: OnceCell<Vec<Rival>>, music: OnceCell<f32>, pub alone: Cell<bool>, pub spent: Cell<Option<u64>>, pub tired: Cell<Option<u64>> }

impl<'a> Table<'a> {
    /// The worth of an attack with so much power: on the vanguard, or on the best target.
    pub fn attack(&self, power: i64, critical: i32, vanguard: bool) -> f32 { if vanguard { self.foe().front(power, critical) } else { self.foe().worth(power, critical) } }

    pub fn new(g: &'a GameState, me: usize) -> Self {
        Table { g, me, foe: OnceCell::new(), units: OnceCell::new(), rivals: OnceCell::new(), music: OnceCell::new(), alone: Cell::new(false), spent: Cell::new(None), tired: Cell::new(None) }
    }
    fn foe(&self) -> &Foe { self.foe.get_or_init(|| Foe::new(self.g, 1 - self.me)) }
    fn units(&self) -> &[Body] {
        let g = self.g;
        self.units.get_or_init(|| g.units_in(self.me, "field").into_iter().map(|u| Body::of(g, u, g.power_of(u, true), g.critical_of(u), g.has_boost(u))).collect())
    }
    fn rests(&self, uid: u64) -> bool { self.g.cards[&uid].rest || self.spent.get().is_some_and(|u| u != uid) }
    /// The abilities that ask for blasts and can still come up this turn. None while they are being
    /// worked out (`alone`): one of them can give an ability with a price, which would ask for them again.
    fn rivals(&self) -> &[Rival] {
        if let Some(v) = self.rivals.get() { return v; }
        if self.alone.replace(true) { return &[]; }
        let v = self.find_rivals();
        self.rivals.get_or_init(|| v)
    }
    fn find_rivals(&self) -> Vec<Rival> {
        let (g, me) = (self.g, self.me);
        let mut v = Vec::new();
        if g.turn_player != me || g.turn == 1 { return v; }
        for Body { uid, .. } in self.units() {
            let c = &g.cards[uid];
            for (at, a) in c.def.abilities.iter().enumerate() {
                let Some(k) = a.cost.as_ref().filter(|k| k.cb + k.sb + k.eb > 0 && k.or.is_empty()) else { continue };
                let open = match a.kind {
                    AbilityKind::Auto => !c.rest && a.on.as_deref().is_some_and(|o| o.split('|').any(|n| matches!(n, "attack" | "hit" | "battle_end" | "boost" | "boost_end"))),
                    AbilityKind::Act => g.phase == "main" && a.timing == "main",
                    AbilityKind::Cont => false,
                };
                if !open || a.once && c.used.contains(&at) || owes(a) || !g.ability_zone_ok(*uid, a) { continue; }
                let look = Look::new(self, *uid);
                if !look.open(a) { continue; }
                let gain = look.brings(a) - price(g, me, *uid, &crate::cards::Cost { cb: 0, sb: 0, eb: 0, ..k.clone() });
                if gain > 0.0 { v.push(Rival { uid: *uid, at, cb: k.cb, sb: k.sb, eb: k.eb, gain }); }
            }
        }
        v
    }
    /// What these blasts take away from a better ability that could be used later this turn.
    pub fn in_the_way(&self, uid: u64, ab: &AbilityDef, cost: &crate::cards::Cost) -> f32 {
        if cost.cb + cost.sb + cost.eb == 0 || !cost.or.is_empty() { return 0.0; }
        let (g, p, k) = (self.g, &self.g.players[self.me], taste());
        let (cb, sb, eb) = (p.damage.iter().filter(|u| g.cards[u].face_up).count(), p.soul.len(), p.energy);
        self.rivals().iter()
            .filter(|r| r.uid != uid || !std::ptr::eq(ab, &g.cards[&uid].def.abilities[r.at]))
            .filter(|r| r.cb <= cb && r.sb <= sb && r.eb <= eb && (r.cb + cost.cb > cb || r.sb + cost.sb > sb || r.eb + cost.eb > eb))
            .map(|r| r.gain - r.cb as f32 * k.cb - r.sb as f32 * k.sb - r.eb as f32 * k.eb).fold(0.0, f32::max)
    }
    fn unit(&self, circle: &str) -> Option<Body> {
        let u = *self.g.players[self.me].circles.get(circle)?;
        self.units().iter().find(|x| x.uid == u).copied()
    }
    /// The column of `front`, with this card put on `on` if there is one. `now`: only what can
    /// still attack and boost this turn.
    fn column(&self, front: &str, put: Option<(u64, &str)>, now: bool) -> Column {
        let there = |cn: &str| match put {
            Some((u, on)) if on == cn => {
                let (p, c) = own_conts(self.g, u);
                Some(Body::of(self.g, u, power_on(self.g, self.me, u, cn) + p, self.g.cards[&u].def.critical + c, boosts(self.g, u)))
            }
            _ => self.unit(cn).filter(|x| !now || !self.g.cards[&x.uid].rest),
        };
        let mate = if front == "VC" { self.g.players[self.me].mate.map_or(0, |m| self.g.power_of(m, true)) } else { 0 };
        Column { front: there(front).map(|x| (x.power + mate, x.critical)), back: back_of(front).and_then(there).filter(|x| x.boosts).map(|x| x.behind) }
    }
    /// What the abilities of a card bring when it is called.
    fn arrives(&self, uid: u64) -> f32 {
        let look = Look::new(self, uid);
        self.g.cards[&uid].def.abilities.iter().filter(|a| on_arrival(a)).map(|a| look.arrives(a)).sum::<f32>() * taste().on_place
    }
    /// How good it is to call this card there. `placed`: what its abilities bring then.
    fn call(&self, uid: u64, circle: &str, placed: f32) -> f32 {
        let (g, me, k) = (self.g, self.me, taste());
        let front = front_of(circle);
        let old = self.unit(circle);
        // alone a unit in front may do little, but another card in hand can join it
        let booster = if front == circle && back_of(front).is_some_and(|b| self.unit(b).is_none()) { self.fighters().filter(|&u| u != uid && g.cards[&u].def.skill == Some(SkillIcon::Boost)).map(|u| g.cards[&u].def.power).max() } else { None };
        let worth = |put: Option<(u64, &str)>, now: bool| {
            let mut col = self.column(front, put, now);
            let alone = col.worth(self.foe());
            if booster.is_none() || col.front.is_none() { return alone; }
            col.back = booster;
            alone.max(col.worth(self.foe()) * k.joined - 0.1)
        };
        // what the column gains, this turn or in a later one
        let more = |now: bool| worth(Some((uid, circle)), now) - worth(None, now);
        // nobody attacks in the first turn; what is called then is only a target
        let gain = if g.turn_player != me { 0.5 * more(false) } else if g.turn == 1 { k.wait * more(false) } else { more(true) + k.later * more(false) };
        let d = &g.cards[&uid].def;
        // a unit that boosts is wasted in front, one that cannot is wasted behind
        let place = if (front == circle) == boosts(g, uid) { -k.wrong_row } else { 0.0 };
        // in front it can still guard with its shield, as long as it lives
        let guards = if front == circle && d.skill == Some(SkillIcon::Intercept) { k.interceptor * d.shield as f32 / 10000.0 * (k.shield + k.danger * g.players[me].damage.len() as f32) } else { 0.0 };
        let alone = if front != circle && self.unit(front).is_none() { k.lonely } else { 0.0 } + if g.turn == 1 { k.first_turn } else { 0.0 };
        // the unit that is attacking right now, or boosting: its attack would come to nothing
        let busy = if old.is_some_and(|o| g.battle.as_ref().is_some_and(|b| b.attacker == o.uid || b.booster == Some(o.uid)) && g.in_battle(o.uid)) { 1.5 } else { 0.0 };
        let missing = if old.is_none() { 3usize.saturating_sub(g.players[me].circles.len() - 1) as f32 * k.few_units } else { 0.0 };
        gain + k.on_table + placed + self.suits(uid, circle) + place + guards + alone + missing - busy - old.map_or(0.0, |o| k.replace * unit_worth(g, o.uid)) - if circle == MUSIC { self.music() } else { 0.0 }
    }
    /// What the abilities bring that ask for a certain circle, on this one.
    fn suits(&self, uid: u64, circle: &str) -> f32 {
        let k = taste();
        let of_place = |a: &&AbilityDef| a.needs.iter().any(by_circle);
        self.g.cards[&uid].def.abilities.iter().filter(of_place).map(|a| {
            let look = Look::new(self, uid).at(circle);
            if !look.open(a) { 0.0 } else if a.kind == AbilityKind::Cont { promise(&a.text) * 0.5 } else { look.arrives(a).min(1.5) * if on_arrival(a) { k.on_place } else { 1.0 } }
        }).sum::<f32>() * k.suits
    }
    /// What a unit called behind the vanguard takes away: the Music order that lies there leaves
    /// at once, and one that is still to be played retires the unit.
    fn music(&self) -> f32 {
        *self.music.get_or_init(|| {
            let (g, p) = (self.g, &self.g.players[self.me]);
            let next = p.hand.iter().filter(|u| g.cards[u].def.is_music() && g.phase == "main" && g.turn_player == self.me && watcher::order_requirements(g, self.me, **u).is_empty()).map(|&u| self.song(u) - hand_worth(g, self.me, u) * 0.6);
            next.chain(g.music_on(self.me, MUSIC).map(|u| self.song(u))).fold(0.0, f32::max)
        })
    }
    /// What the player gives up when a Music order is put on its circle.
    pub fn stage(&self) -> f32 {
        let (g, k) = (self.g, taste());
        let unit = self.unit(MUSIC).map_or(0.0, |x| {
            let boost = |now: bool| { let c = self.column("VC", None, now); c.worth(self.foe()) - Column { back: None, ..c }.worth(self.foe()) };
            unit_worth(g, x.uid) + if g.turn > 1 { boost(true) + k.later * boost(false) } else { 0.0 }
        });
        unit + g.music_on(self.me, MUSIC).map_or(0.0, |u| self.song(u))
    }
    /// What a Music order brings until the end of the turn; one that lies there already: what it
    /// still brings.
    pub fn song(&self, uid: u64) -> f32 {
        let (g, me) = (self.g, self.me);
        let Some(c) = g.cards.get(&uid) else { return 0.0; };
        let lies = c.zone == "music";
        let units = g.units_in(me, "field");
        c.def.abilities.iter().enumerate().map(|(i, a)| {
            let look = Look::new(self, uid);
            if a.once && c.used.contains(&i) { return 0.0; }
            if on_arrival(a) { return if lies { 0.0 } else { look.arrives(a) }; }
            // it goes on from the order zone
            if a.zones.iter().all(|z| z == "order") { return look.arrives(a) * 0.5; }
            // nobody attacks in the first turn
            if g.turn == 1 || g.turn_player != me || g.phase == "end" { return 0.0; }
            if a.kind == AbilityKind::Cont {
                let ctx = AbilityCtx::readonly(g, uid, EventData::default());
                if a.condition.as_ref().is_some_and(|f| !f(&ctx)) { return 0.0; }
                let given = units.iter().filter_map(|&u| Some((u, a.cont_aura.as_ref()?(&ctx, u)?)));
                return given.map(|(u, m)| self.stronger(u, m.power, m.critical) + taste().drive * m.drive as f32).sum::<f32>() + if a.text.contains("+") { 0.0 } else { 0.2 };
            }
            // who will set it off
            let foe = self.foe().vanguard;
            let fits = |by: &Option<u64>| a.on.as_deref().is_some_and(|on| on.split('|').any(|n| {
                let ev = EventData { name: n.into(), card: *by, player: Some(me), target: foe, ..Default::default() };
                a.filter.as_ref().is_none_or(|f| f(&AbilityCtx::readonly(g, uid, ev)))
            }));
            let Some(by) = std::iter::once(None).chain(units.iter().chain(&g.players[me].locked).map(|u| Some(*u))).find(fits) else { return 0.0 };
            // the others have attacked by then
            self.spent.set(by.filter(|_| a.any));
            let w = look.event(by).arrives(a);
            self.spent.set(None);
            w
        }).sum()
    }
    /// Cards in hand that can be called to attack or boost, without the ones that are needed to guard.
    fn fighters(&self) -> impl Iterator<Item = u64> + '_ {
        let vg = vg_grade(self.g, self.me);
        self.g.players[self.me].hand.iter().copied().filter(move |u| { let d = &self.g.cards[u].def; d.is_unit() && d.grade <= vg && !d.sentinel && d.trigger.is_none() })
    }
    /// The best circle for a card that is called, and how good that is.
    fn best_call(&self, uid: u64, circles: &[String]) -> Vec<(String, f32)> {
        let placed = self.arrives(uid);
        let mut v: Vec<(String, f32)> = circles.iter().map(|c| (c.clone(), self.call(uid, c, placed))).collect();
        v.sort_by(|a, b| b.1.total_cmp(&a.1));
        v
    }
    /// What more power or critical on a circle in front adds to every attack from there. An
    /// ordinary unit will come to an empty one.
    fn marked(&self, circle: &str, power: i64, critical: i32) -> f32 {
        if circle != "VC" && !is_front_circle(circle) { return 0.0; }
        let col = self.column(circle, None, false);
        let ((p, c), back) = (col.front.unwrap_or((9000, 1)), col.back.unwrap_or(0));
        self.foe().worth(p + back + power, c + critical) - self.foe().worth(p + back, c)
    }
    /// What more power, critical or both would add to the attacks of this unit.
    pub fn stronger(&self, uid: u64, power: i64, critical: i32) -> f32 {
        let g = self.g;
        let Some(c) = g.cards.get(&uid) else { return 0.0; };
        let circle = c.circle.clone().unwrap_or_default();
        // in battle right now
        if let Some(b) = &g.battle {
            let target = g.main_target().unwrap_or(0);
            if b.attacker == uid || b.booster == Some(uid) {
                let (now, def) = (g.power_of(b.attacker, false), g.power_of(target, false) + g.guard_shield_for(target));
                let vc = g.zone_of(target) == "VC";
                let safe = b.cannot_be_hit(target) || g.has_flag(target, "no_hit");
                let crit = g.critical_of(b.attacker);
                let hit = |p: i64, c: i32| if p < def || safe { 0.0 } else if vc { self.foe().loss[c.clamp(0, 5) as usize] } else { unit_worth(g, target) * 0.8 };
                let guarded = g.phase == "drive" || g.phase == "damage";
                if guarded { return hit(now + power, crit + critical) - hit(now, crit); }
                return self.foe().front(now + power, crit + critical) - self.foe().front(now, crit) + 0.05;
            }
            // the unit that is being attacked
            if target == uid && power > 0 { return guard::help(g, self.me, Some(power)); }
        }
        if g.turn_player != self.me { return if circle == "VC" { 0.25 + power as f32 / 40000.0 } else { 0.02 }; }
        let front = front_of(&circle);
        let ready = g.players[self.me].circles.get(front).is_some_and(|u| !self.rests(*u) && !g.has_flag(*u, "no_attack"));
        if !ready || self.rests(uid) || matches!(g.phase.as_str(), "end") { return 0.01; }
        let col = self.column(front, None, true);
        let Some((p, k)) = col.front else { return 0.01; };
        if front != circle && col.back.is_none() { return 0.0; }
        let t = p + col.back.unwrap_or(0);
        let k2 = if front == circle { k + critical } else { k };
        self.foe().worth(t + power, k2) - self.foe().worth(t, k) + 0.02
    }
    /// What it brings if this unit can boost now, with so much more power.
    pub fn boosting(&self, uid: u64, power: i64) -> f32 {
        let Some(c) = self.g.cards.get(&uid).filter(|c| !c.rest && self.g.turn_player == self.me) else { return 0.0; };
        let circle = c.circle.clone().unwrap_or_default();
        let front = front_of(&circle);
        let col = self.column(front, None, true);
        if front == circle || col.front.is_none() || col.back.is_some() { return 0.0; }
        Column { front: col.front, back: Some(self.g.power_of(uid, true) + surge(self.g, uid, true).0 + power) }.worth(self.foe()) - col.worth(self.foe())
    }
    /// What standing this unit up brings.
    pub fn stand(&self, uid: u64) -> f32 {
        let g = self.g;
        let Some(c) = g.cards.get(&uid).filter(|_| self.rests(uid) || self.tired.get() == Some(uid)) else { return -0.1; };
        if g.turn_player != self.me { return 0.05; }
        if c.circle.as_deref() == Some("VC") { return 2.5; }
        if !c.circle.as_deref().is_some_and(is_front_circle) { return 0.1; }
        self.foe().worth(attack_power(g, uid, false), attack_critical(g, uid)) + 0.05
    }
}

/// Where Music orders lie (17.4.2).
const MUSIC: &str = "BC";

/// Does it answer to being put on its circle?
fn on_arrival(a: &AbilityDef) -> bool { a.on.as_deref().is_some_and(|o| o.split('|').any(|n| n == "placed" || n == "called")) }

/// Every answer to a request, with a mark each.
pub fn weigh(g: &GameState, req: &DecisionRequest) -> Vec<Choice> {
    match req.kind {
        DecisionKind::YesNo => yes_no(g, req),
        DecisionKind::Action => match req.phase.as_str() {
            "guard" => guard::plans(g, req),
            "ride" | "stride" => ride(g, req),
            "battle" | "attack" => battle(g, req),
            _ => main(g, req),
        },
        DecisionKind::Select => select(g, req),
    }
}

fn yes_no(g: &GameState, req: &DecisionRequest) -> Vec<Choice> {
    let me = req.player;
    let mut yes = 0.5;
    if let Some(src) = req.source_uid.filter(|u| g.cards.contains_key(u)) {
        let c = &g.cards[&src];
        let t = Table::new(g, me);
        let look = Look::new(&t, src);
        let on = &g.hint.chosen;
        // what follows in the effect, by its words
        let then = |words: &str| said(g, src, words).map_or_else(|| promise(words), |v| look.next(v));
        if let Some(a) = c.def.abilities.iter().find(|a| req.prompt.starts_with("Use ") && req.prompt.ends_with(&a.text)) {
            yes = look.gain(a);
            // giving up the only rear-guard, itself, is worth it only to call others
            if req.prompt.contains("retire 1 rear-guard(s)") && !a.text.to_lowercase().contains("call") && g.units_in(me, "RC") == [src] { yes -= 0.6; }
        } else if let Some((cost, text)) = req.prompt.strip_prefix("Pay the cost?\nCost: ").and_then(|x| x.split_once('\n')) {
            yes = then(text) + look.hangs(Some(on)) - look.hangs(None) - cost.matches("discard").count() as f32 * 0.6 - cost.matches("retire").count() as f32 * 0.6 - cost.matches("Blast").count() as f32 * 0.25;
        } else if let Some(t) = req.prompt.strip_prefix("You may: ") {
            yes = then(t) + look.hangs(Some(on)) - look.hangs(None);
        }
    } else if req.prompt.starts_with("G Assist") {
        yes = 2.0;
    }
    vec![one(0, yes + taste().use_it), one(1, 0.0)]
}

/// The part of an effect of this card that these words stand for.
fn said<'g>(g: &'g GameState, src: u64, words: &str) -> Option<&'g [crate::cards::effects::Step]> {
    let d = &g.cards.get(&src)?.def;
    d.abilities.iter().filter_map(|a| a.does.as_ref()).chain(d.order.iter().filter_map(|o| o.does.as_ref())).find_map(|v| part(v, words))
}

fn ride(g: &GameState, req: &DecisionRequest) -> Vec<Choice> {
    let me = req.player;
    let t = Table::new(g, me);
    let now = vg_grade(g, me);
    let held = g.vanguard(me).map(|v| &g.cards[&v].def);
    // to stay behind in grade loses matches: no strong units, no drive checks, no abilities
    let up = req.phase == "ride" && req.options.iter().any(|o| o.card_uid.and_then(|u| g.cards.get(&u)).is_some_and(|c| c.def.grade > now));
    req.options.iter().enumerate().map(|(i, o)| {
        let Some(c) = o.card_uid.and_then(|u| g.cards.get(&u)) else { return one(i, if up { -9.0 } else { 0.0 }) };
        let d = &c.def;
        let look = Look::new(&t, c.uid).to(Zone::VC);
        let able = d.abilities.iter().filter(|a| a.zones.iter().any(|z| z == "VC"));
        let fit = d.power as f32 / 10000.0 * 0.25 + able.map(|a| 0.2 + look.arrives(a).min(2.0) * 0.2).sum::<f32>() - if d.sentinel { 0.4 } else { 0.0 } - if d.trigger.is_some() { 0.4 } else { 0.0 };
        one(i, match o.kind.as_str() {
            // a third drive check takes one more card from the deck: near its end that loses the match
            "stride" => taste().stride_now + fit - if (3..10).contains(&g.players[me].deck.len()) { taste().last_stride } else { 0.0 },
            "rideDeck" => 3.4 + fit,
            _ if d.grade > now => 2.6 + fit,
            // a Persona Ride draws a card, and who has none left loses
            _ if g.players[me].deck.len() < 2 => -3.0,
            // the same grade again: the vanguard that is there now is worth something too
            _ if d.persona && held.is_some_and(|h| h.name == d.name) => taste().persona + fit,
            _ => fit + if d.gift.is_some() { taste().new_gift } else { taste().again }
                - taste().old_vanguard * held.map_or(0.0, |h| h.power as f32 / 10000.0 * 0.25 + h.abilities.iter().filter(|a| a.zones.iter().any(|z| z == "VC")).count() as f32 * 0.25),
        })
    }).collect()
}

fn main(g: &GameState, req: &DecisionRequest) -> Vec<Choice> {
    let me = req.player;
    let t = Table::new(g, me);
    let mut v = Vec::new();
    for (i, o) in req.options.iter().enumerate() {
        let card = o.card_uid.and_then(|u| g.cards.get(&u));
        let score = match (o.kind.as_str(), card) {
            ("call", Some(c)) => {
                let w = hand_worth(g, me, c.uid);
                for (cn, s) in t.best_call(c.uid, &o.circles) { v.push(Choice { pick: vec![i], circle: Some(cn), score: s - w, ..Default::default() }); }
                continue;
            }
            ("act", Some(c)) => {
                let ai = o.ai_idx.unwrap_or(0);
                match c.def.abilities.get(ai) {
                    // used often enough: it may never end
                    _ if g.act_uses.get(&(c.uid, ai)).is_some_and(|n| *n >= 4) => -1.0,
                    // its own unit is too much to pay, unless another one takes its place
                    Some(a) if a.cost.as_ref().is_some_and(|k| k.may_retire_self() && k.retire > 0 && g.units_in(me, "RC").iter().filter(|&&u| u != c.uid).count() < k.retire) && !a.text.to_lowercase().contains("call ") => -1.0,
                    Some(a) => Look::new(&t, c.uid).gain(a) + 0.1 + taste().use_it,
                    None => -1.0,
                }
            }
            ("order", Some(c)) => {
                // it does something at once, or it stays and has abilities; one that only guards is wasted here
                let brings = match c.def.order.as_ref().and_then(|o| o.does.as_ref()) {
                    _ if c.def.is_music() => t.song(c.uid) - t.stage(),
                    Some(v) => Look::new(&t, c.uid).steps(v),
                    None if c.def.abilities.iter().any(|a| !a.zones.iter().all(|z| z == "GC")) => promise(&c.def.text),
                    None => -9.0,
                };
                brings - hand_worth(g, me, c.uid) * 0.6 - g.order_cost(me, c.uid).map_or(0.0, |k| price(g, me, c.uid, &k)) + 0.3
            }
            ("dress", _) => 0.8,
            ("move", _) => match &o.cols { Some((a, b)) => swap(&t, a, b), None => -1.0 },
            ("end" | "skip", _) => 0.0,
            _ => 0.01,
        };
        v.push(one(i, score));
    }
    v
}

/// Changing the two units of a column.
fn swap(t: &Table, front: &str, back: &str) -> f32 {
    let k = taste();
    let (f, b) = (t.unit(front), t.unit(back));
    // what a column brings this turn and later; one that has turned already does nothing more this turn
    let both = |now: Column, later: Column| if t.g.turn == 1 { k.wait * later.worth(t.foe()) } else { now.worth(t.foe()) + k.later * later.worth(t.foe()) };
    let up = |x: Option<Body>| x.filter(|x| !t.g.cards[&x.uid].rest);
    let pair = |f: Option<Body>, b: Option<Body>| Column { front: f.map(|x| (x.power, x.critical)), back: b.filter(|x| x.boosts).map(|x| x.behind) };
    let now = both(pair(up(f), up(b)), pair(f, b));
    let mut then = both(pair(up(b), up(f)), pair(b, f));
    // a unit that boosts belongs behind, any other one in front
    then += [f, b].iter().flatten().map(|x| if x.boosts == (Some(x.uid) == f.map(|f| f.uid)) { k.wrong_row } else { -k.wrong_row }).sum::<f32>();
    // the unit in front can make room for a stronger one from the hand, and boost it
    if let (None, Some(f)) = (b, f.filter(|x| x.boosts)) {
        for u in t.fighters() {
            let it = Some(Body::of(t.g, u, power_on(t.g, t.me, u, front), t.g.cards[&u].def.critical, false));
            then = then.max(both(pair(it, up(Some(f))), pair(it, Some(f))) + k.on_table - hand_worth(t.g, t.me, u));
        }
    }
    // two units that do the same in either place stay where they are
    if then - now < 0.001 { then - now - 0.02 } else { then - now - k.swap }
}

fn battle(g: &GameState, req: &DecisionRequest) -> Vec<Choice> {
    let me = req.player;
    let t = Table::new(g, me);
    let foe = t.foe();
    let units: Vec<(usize, u64, i64, i32, bool)> = req.options.iter().enumerate().filter(|(_, o)| o.kind == "attack").filter_map(|(i, o)| {
        let u = o.card_uid?;
        Some((i, u, attack_power(g, u, false), attack_critical(g, u), g.zone_of(u) == "VC"))
    }).collect();
    let k = taste();
    // what each of them would gain by waiting for the others
    let wait: Vec<f32> = units.iter().map(|u| if units.len() > 1 { k.patience * patience(&t, u.1, units.len()) } else { 0.0 }).collect();
    let leader = units.iter().any(|u| u.4);
    let stands = units.iter().zip(&wait).any(|(u, w)| u.4 && *w > 0.0);
    let mut hitters: Vec<(bool, i64, usize)> = units.iter().zip(&wait).filter(|(u, _)| !u.4 && steps(u.2, foe.against) > 0).map(|(u, w)| (*w > 0.0, u.2, u.0)).collect();
    hitters.sort();
    let first = hitters.first().filter(|_| leader && (hitters.len() > 1 || stands) && g.battles == 0).map(|h| h.2);
    req.options.iter().enumerate().map(|(i, o)| {
        let Some((u, wait)) = units.iter().zip(&wait).find(|u| u.0.0 == i) else { return one(i, if o.kind == "end" { 0.0 } else { 0.01 }) };
        let look = Look::new(&t, u.1).battle(u.1, g.battles + 1);
        let hit = foe.worth(u.2, u.3);
        let w = hit + look.when("attack") + if hit > 0.05 { k.hit_too * look.when("hit").min(3.0) } else { 0.0 } - wait;
        // the drive checks must not take the last card of the deck
        one(i, if u.4 && g.drive_of(u.1).max(0) as usize >= g.players[me].deck.len() { -3.0 } else if u.4 { k.leader + w } else if first == Some(i) { k.opening } else if w < 0.05 && !stirs(g, me, u.1) { k.idle } else if w < 0.05 { k.feint + if leader { 0.15 } else { 0.0 } } else { k.strike + w * k.strike_worth })
    }).collect()
}

/// What is lost if this unit, one of so many, attacks before the others do. An ability that waits
/// for its attack may stand units that have attacked already, give power to those that still will,
/// or count the battles of the turn.
fn patience(t: &Table, attacker: u64, of: usize) -> f32 {
    let (g, mut sum) = (t.g, 0.0);
    let behind = booster_of(g, attacker, false);
    for u in g.units_in(t.me, "field") {
        let c = &g.cards[&u];
        for (i, a) in c.def.abilities.iter().enumerate() {
            let Some(name) = a.on.as_deref().and_then(|o| o.split('|').find(|n| matches!(*n, "attack" | "hit" | "battle_end") || behind.is_some() && matches!(*n, "boost" | "boost_end"))) else { continue };
            let (card, boosted) = if name.starts_with("boost") { (behind, Some(attacker)) } else { (Some(attacker), None) };
            if !a.any && Some(u) != card || a.once && c.used.contains(&i) || !g.ability_zone_ok(u, a) || a.cost.as_ref().is_some_and(|k| !g.can_pay(t.me, u, k)) { continue; }
            let ev = EventData { name: name.into(), card, boosted, target: t.foe().vanguard, ..Default::default() };
            if a.filter.as_ref().is_some_and(|f| !f(&AbilityCtx::readonly(g, u, ev))) { continue; }
            let worth = |nth: usize| { let look = Look::new(t, u).battle(attacker, g.battles + nth); if look.open(a) { look.gain(a).max(0.0) } else { 0.0 } };
            let now = worth(1);
            t.spent.set(Some(attacker));
            sum += (worth(of) - now) * if name == "hit" { taste().hit_too } else { 1.0 };
            t.spent.set(None);
        }
    }
    sum
}

/// Can anything come of an attack that is too weak to hit? Yes, if an ability waits for attacks and
/// battles, or asks later how many there were.
fn stirs(g: &GameState, me: usize, attacker: u64) -> bool {
    const EVENTS: [&str; 10] = ["attack_step", "attack", "boost", "guard_step", "drive_step", "damage_step", "not_hit", "hit", "battle_end", "boost_end"];
    let behind = g.cards.get(&attacker).and_then(|c| c.circle.as_deref()).and_then(back_of).and_then(|b| g.players[me].circles.get(b)).copied();
    g.cards.values().filter(|c| c.owner == me && !matches!(c.zone.as_str(), "deck" | "removed")).any(|c| {
        let near = c.uid == attacker || Some(c.uid) == behind;
        c.def.abilities.iter().enumerate().any(|(i, a)| g.ability_zone_ok(c.uid, a) && !(a.once && c.used.contains(&i))
            && ((near || a.any) && a.on.as_deref().is_some_and(|o| o.split('|').any(|n| EVENTS.contains(&n))) || a.text.contains("attacked") && !a.text.contains("is attacked") || a.text.contains("battle of")))
    })
}

/// Which unit to attack.
fn target(g: &GameState, req: &DecisionRequest, attacker: u64) -> Vec<Choice> {
    let me = req.player;
    let foe = Foe::new(g, 1 - me);
    let (p, k) = (attack_power(g, attacker, false), attack_critical(g, attacker));
    let checks = if g.zone_of(attacker) == "VC" { g.drive_of(attacker).max(0) as f32 } else { 0.0 };
    let o = if checks > 0.0 { odds(g, me, me) } else { Odds::default() };
    let on_hit = g.cards[&attacker].def.abilities.iter().any(|a| a.on.as_deref().is_some_and(|o| o.split('|').any(|n| n == "hit")));
    req.options.iter().enumerate().map(|(i, x)| {
        let Some(u) = x.card_uid else { return one(i, 0.0) };
        let vc = foe.vanguard == Some(u);
        let at = |p: i64| if vc { foe.front(p, k) } else { foe.rears.iter().find(|r| r.0 == u).map_or(0.0, |r| foe.rear(p, r)) };
        let more = (checks * o.trigger).min(1.0);
        one(i, at(p) * (1.0 - more) + at(p + o.power) * more + if vc { taste().aim_vc + if on_hit { taste().aim_on_hit } else { 0.0 } } else { 0.0 })
    }).collect()
}

fn select(g: &GameState, req: &DecisionRequest) -> Vec<Choice> {
    let n = req.options.len();
    let ask = req.prompt.as_str();
    if ask.starts_with("Mulligan") { return mulligan(g, req); }
    if ask.contains("Go first or second") { return vec![one(0, if g.format == Format::Standard { 0.0 } else { 0.1 }), one(1, 0.05)]; }
    // the usual first vanguards come before the triggers
    if ask.contains("first vanguard") || ask.starts_with("Choose an automatic ability") { return (0..n).map(|i| one(i, 0.3 - 0.3 * i.min(3) as f32)).collect(); }
    if ask.starts_with("Choose the unit to attack") { if let Some(a) = g.pending_attacker { return target(g, req, a); } }
    let circles = req.options.iter().all(|o| o.circle.is_some());
    let t = Table::new(g, req.player);
    let marks: Vec<(usize, f32)> = if circles { circle_marks(&t, req) } else { req.options.iter().enumerate().map(|(i, o)| (i, mark(&t, req, o))).collect() };
    let with = |i: usize, s: f32| Choice { circle: if circles { req.options[i].circle.clone() } else { None }, ..one(i, s) };
    let mut out: Vec<Choice> = Vec::new();
    // what comes after it because of this choice
    let look = g.acting.filter(|u| !g.hint.hangs.is_empty() && !circles && g.cards.contains_key(u)).map(|u| Look::new(&t, u));
    let more = |mut c: Choice| {
        let cards: Vec<u64> = c.pick.iter().filter_map(|i| req.options[*i].card_uid).collect();
        if let Some(l) = &look { c.score += l.hangs(if cards.is_empty() { None } else { Some(&cards) }); }
        c
    };
    if req.max <= 1 {
        out.extend(marks.iter().map(|&(i, s)| more(with(i, s))));
        if req.min == 0 { out.push(more(Choice::default())); }
        return out;
    }
    // giving up so many cards: what the second one is worth shows when the first is gone
    if req.min == req.max && n > req.max && gives_up(ask) && req.options.iter().all(|o| o.card_uid.is_some_and(|u| g.cards.get(&u).is_some_and(|c| c.zone == "hand"))) { return one_by_one(g, req, marks).into_iter().map(more).collect(); }
    let mut v = marks;
    v.sort_by(|a, b| b.1.total_cmp(&a.1));
    let set = |ids: &[(usize, f32)]| Choice { pick: ids.iter().map(|x| x.0).collect(), score: ids.iter().map(|x| x.1).sum(), ..Default::default() };
    let good = v.iter().filter(|x| x.1 > 0.0).count().clamp(req.min, req.max.min(n));
    out.push(set(&v[..good]));
    // one of them changed for the next best
    for next in good..n.min(good + 3) {
        if good > 0 { let mut w = v[..good - 1].to_vec(); w.push(v[next]); out.push(set(&w)); }
    }
    if good > req.min { out.push(set(&v[..req.min])); }
    if good == 0 && look.is_some() && n > 0 { out.push(set(&v[..1])); }
    out.into_iter().map(more).collect()
}

/// The player gives something up here.
fn gives_up(ask: &str) -> bool { ["Cost:", "Ride deck cost", "G Assist: remove", "Your opponent's effect", "G Guardian: discard"].iter().any(|w| ask.starts_with(w)) }

/// Cards from hand to give up, one after the other: the first, or the next best for it, and each
/// time what is worth least then. At the end some others in place of the last one.
fn one_by_one(g: &GameState, req: &DecisionRequest, marks: Vec<(usize, f32)>) -> Vec<Choice> {
    let mut out: Vec<Choice> = Vec::new();
    let mut first = marks;
    first.sort_by(|a, b| b.1.total_cmp(&a.1));
    for (k, start) in first.iter().take(2).enumerate() {
        let (mut h, mut pick, mut score) = (g.fork(), vec![start.0], start.1);
        loop {
            let gone = req.options[pick[pick.len() - 1]].card_uid.unwrap_or(0);
            h.players[req.player].hand.retain(|u| *u != gone);
            let t = Table::new(&h, req.player);
            let mut left: Vec<(usize, f32)> = req.options.iter().enumerate().filter(|(i, _)| !pick.contains(i)).map(|(i, o)| (i, mark(&t, req, o))).collect();
            left.sort_by(|a, b| b.1.total_cmp(&a.1));
            if pick.len() + 1 >= req.max {
                for x in left.iter().take(if k == 0 { 4 } else { 1 }) { let mut p = pick.clone(); p.push(x.0); out.push(Choice { pick: p, score: score + x.1, ..Default::default() }); }
                break;
            }
            let Some(x) = left.first() else { break; };
            pick.push(x.0);
            score += x.1;
        }
    }
    out
}

/// Marks for circles: where to call a card, or where to put a marker.
fn circle_marks(t: &Table, req: &DecisionRequest) -> Vec<(usize, f32)> {
    let (g, me) = (t.g, t.me);
    let at = |o: &DecisionOption| o.circle.clone().unwrap_or_default();
    let calls = |t: &Table, u: u64| req.options.iter().enumerate().map(|(i, o)| (i, t.call(u, &at(o), 0.0))).collect();
    let name = req.prompt.strip_prefix("Call ").and_then(|x| x.strip_suffix(" to which circle?"));
    match (name, req.source_uid.filter(|u| g.cards.contains_key(u))) {
        (Some(_), Some(u)) => calls(t, u),
        // a token is created on its circle: try it out on a copy of the table
        (Some(name), None) if crate::engine::special::token_known(name, false) => {
            let mut g = g.fork();
            let u = g.create_pseudo(me, name, "removed").unwrap_or_default();
            calls(&Table::new(&g, me), u)
        }
        _ => req.options.iter().enumerate().map(|(i, o)| {
            let c = at(o);
            let k = taste();
            // the critical is one more only once
            let twice = req.prompt.contains("FORCE II") && g.players[me].markers.get(&c).is_some_and(|v| v.iter().any(|m| (m.clan, m.tier) == (GiftType::Force, 2)));
            let more = if req.prompt.contains("FORCE II") { t.marked(&c, 0, 1) } else { t.marked(&c, if req.prompt.contains("PROTECT") { 5000 } else { 10000 }, 0) };
            // the vanguard is guarded against anyway: a strong rear-guard is one more attack to stop
            (i, if c == "VC" { 0.35 } else if is_front_circle(&c) { 0.45 } else { 0.0 } + k.marker * more - if twice { 1.0 } else { 0.0 })
        }).collect(),
    }
}

/// How much a card adds when it is called. `deep`: with what its abilities bring then.
pub fn body(t: &Table, uid: u64, deep: bool) -> f32 {
    let (d, k) = (&t.g.cards[&uid].def, taste());
    let able = if deep { t.arrives(uid) } else { 0.0 } + d.abilities.iter().filter(|a| !deep || !on_arrival(a)).count().min(3) as f32 * k.unit_text;
    k.free_body + d.power as f32 / 10000.0 * k.free_power + d.critical.saturating_sub(1) as f32 * 0.4 + able - if d.trigger.is_some() { 0.25 } else { 0.0 }
}

/// How gladly the player picks this option.
fn mark(t: &Table, req: &DecisionRequest, o: &DecisionOption) -> f32 {
    let (g, me) = (t.g, t.me);
    let ask = req.prompt.as_str();
    let Some(c) = o.card_uid.and_then(|u| g.cards.get(&u)) else { return words(t, req, o); };
    let u = c.uid;
    let mine = c.owner == me;
    // giving something up: the least useful first, and never the unit that asks for it if there is another
    let lose = |u: u64| -(match g.cards[&u].zone.as_str() { "field" => unit_worth(g, u), "hand" => hand_worth(g, me, u), _ => 0.2 }) - if g.paying == Some(u) { 6.0 } else { 0.0 };
    if ask.starts_with("Guard which unit") { return if g.zone_of(u) == "VC" { 5.0 } else { unit_worth(g, u) }; }
    if ask.starts_with("Stride cost") {
        // one card that is enough is better than two
        let need = ask.split(['+', ' ']).filter_map(|x| x.parse::<i32>().ok()).next().unwrap_or(3);
        return -hand_worth(g, me, u) / (g.stride_grade(u, None).clamp(0, need).max(1) as f32 / need as f32) - if g.stride_grade(u, None) == 0 { 3.0 } else { 0.0 };
    }
    if ask.starts_with("Cards must be called") {
        return if g.mind.plan[me].contains(&u) { 2.0 } else { 0.05 * c.def.shield as f32 / 5000.0 - hand_worth(g, me, u) };
    }
    if gives_up(ask) { return lose(u); }
    if ask.starts_with("Soul-Blast") { return -0.1 - c.def.abilities.iter().filter(|a| a.zones.iter().any(|z| z == "soul")).count() as f32 - if c.def.persona { 0.1 } else { 0.0 }; }
    if ask.starts_with("Counter-Blast") || ask.starts_with("Counter-Charge") || ask.starts_with("Pay ") { return 0.1; }
    if ask.starts_with("HEAL trigger: choose damage") { return if c.face_up { 0.5 } else { 1.0 }; }
    if let Some(what) = ["CRITICAL trigger", "DRAW trigger", "STAND trigger", "HEAL trigger", "OVER trigger", "Over trigger"].iter().find(|t| ask.starts_with(**t)) {
        if ask.contains("to stand") { return t.stand(u); }
        let power = ask.rsplit_once('+').map_or(0, |x| x.1.chars().filter(char::is_ascii_digit).collect::<String>().parse::<i64>().unwrap_or(0)).min(100_000_000);
        let crit = i32::from(what.starts_with("CRIT") && ask.contains("Crit +") || ask.contains("critical +"));
        return t.stronger(u, if crit > 0 { 0 } else { power }, crit) + if g.zone_of(u) == "VC" { 0.03 } else { 0.0 };
    }
    if ask.starts_with("No vanguard") { return c.def.grade as f32 + c.def.power as f32 / 20000.0; }
    if ask.starts_with("G Assist: pick") { return 1.0 + hand_worth(g, me, u); }
    if !mine {
        // face down: one is as good as the other
        if c.zone == "hand" && !c.shown { return 0.3; }
        if c.circle.as_deref() == Some("GC") {
            // the guardian that keeps the attack from hitting, else the biggest shield
            let keeps = g.battle.as_ref().is_some_and(|b| b.no_hit.iter().any(|x| x.1 == u));
            return c.def.shield as f32 / 10000.0 + if keeps { 10.0 } else { 0.1 };
        }
        return match g.hint.aim { Aim::Good | Aim::Stand | Aim::Safe | Aim::Power(1..) => -0.2, _ => if c.zone == "field" { unit_worth(g, u) } else { 0.3 + body(t, u, false) * 0.3 } };
    }
    let field = c.zone == "field";
    match g.hint.aim {
        Aim::Power(n) if n > 0 => t.stronger(u, n, 0) + 0.02,
        Aim::Critical => t.stronger(u, 0, 1) + 0.02,
        Aim::Stand => t.stand(u),
        // the unit that is under attack, else the best one
        Aim::Safe => unit_worth(g, u) + if g.battle.as_ref().is_some_and(|b| b.targets.contains(&u)) { 20.0 } else { 0.0 },
        Aim::Good if c.def.is_music() => t.song(u),
        Aim::Good => if field { unit_worth(g, u) * 0.3 + if c.rest { 0.0 } else { 0.2 } } else { body(t, u, true) },
        Aim::Bad | Aim::Power(_) => lose(u) + 0.02,
        Aim::Call | Aim::Ride => body(t, u, true) - if c.zone == "hand" { hand_worth(g, me, u) * 0.6 } else { 0.0 },
        Aim::Go(d) => match (d, c.zone.as_str()) {
            (Dest::Hand, "field") => hand_worth(g, me, u) - unit_worth(g, u),
            (Dest::Hand, _) => hand_worth(g, me, u),
            (Dest::Soul, z) if z != "hand" && z != "field" => 0.15,
            (Dest::DeckTop, "deck") => hand_worth(g, me, u),
            (_, "hand" | "field") => lose(u),
            (Dest::Drop | Dest::DeckBottom, "deck") => 0.1 - hand_worth(g, me, u) * 0.2,
            // back into the deck: the good ones
            (Dest::DeckBottom | Dest::DeckTop, _) => 0.1 + if c.def.trigger.is_some() { 0.4 } else { 0.0 },
            _ => 0.15,
        },
        Aim::Unknown if !g.hint.hangs.is_empty() => 0.0,
        Aim::Unknown => {
            let low = ask.to_lowercase();
            if ["discard", "retire", "bottom", "soul"].iter().any(|w| low.contains(w)) && (field || c.zone == "hand") { lose(u) }
            else if field { unit_worth(g, u) * 0.3 }
            else { hand_worth(g, me, u) * 0.5 + body(t, u, false) * 0.3 }
        }
    }
}

/// Choices that are only words.
fn words(t: &Table, req: &DecisionRequest, o: &DecisionOption) -> f32 {
    let l = o.label.as_str();
    if req.prompt.starts_with("Imaginary Gift:") {
        // power for every attack; a card on top of the circle; a perfect guard
        return if matches!(l, "FORCE I" | "ACCEL II" | "PROTECT I") { 0.7 } else { 0.4 };
    }
    if req.prompt.starts_with("Put the locked card") {
        // the unit there is retired, and the circle stays closed
        let c = l.split_once('(').and_then(|x| x.1.split_once(')')).map_or("", |x| x.0);
        return match t.g.players[t.me].circles.get(c) { Some(&u) => -unit_worth(t.g, u), None if is_front_circle(c) => -0.3, None => -0.1 };
    }
    if req.prompt.contains("which circle") || req.prompt.contains("which row") || req.prompt.contains("column") {
        return if l.contains("Vanguard") { 0.4 } else if l.contains("Front") { 0.35 } else { 0.1 } + if l.contains("empty") { 0.1 } else { 0.0 };
    }
    if req.prompt.starts_with("Choose how to pay") || req.prompt.starts_with("How do you pay") { return -(l.matches("discard").count() as f32 * 0.6 + l.matches("Counter-Blast").count() as f32 * 0.3 + l.matches("retire").count() as f32 * 0.6); }
    // one of several things an effect can do
    if let Some(v) = req.source_uid.and_then(|u| said(t.g, u, l)) { return Look::new(t, req.source_uid.unwrap_or(0)).next(v); }
    promise(l) * 0.5
}

/// Which cards go back at the start: without a ride deck one of each grade is needed, and in both
/// kinds of deck the triggers are better off in the deck.
fn mulligan(g: &GameState, req: &DecisionRequest) -> Vec<Choice> {
    let me = req.player;
    let rides = g.players[me].ridedeck.is_empty();
    let mut have = [0; 8];
    let mut order: Vec<(usize, f32)> = req.options.iter().enumerate().filter_map(|(i, o)| {
        let c = g.cards.get(&o.card_uid?)?;
        Some((i, hand_worth(g, me, c.uid) + c.def.power as f32 / 30000.0))
    }).collect();
    order.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut back = Vec::new();
    for (i, _) in order {
        let d = &g.cards[&req.options[i].card_uid.unwrap()].def;
        let k = d.grade.clamp(0, 7) as usize;
        let keep = if d.trigger.is_some() || d.grade == 0 { false } else if d.card_type != CardType::Unit { have[7] == 0 } else if rides {
            // one grade 3 will do, a second grade 1 or 2 can attack
            have[k] < if k == 3 { 1 } else { 2 }
        } else { match k { 3 => have[3] < 1, _ => have[k] < 3 } };
        if keep { have[if d.card_type == CardType::Unit { k } else { 7 }] += 1; } else { back.push(i); }
    }
    back.sort();
    back.truncate(req.max);
    vec![Choice { pick: back, score: 1.0, ..Default::default() }]
}
