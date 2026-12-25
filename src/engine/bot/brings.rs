//! What an effect brings, worked out from its steps on the table as it is: how much stronger the
//! attacks get, which unit of the other side goes, which card comes. Counted in cards, like
//! everything in `worth`. What is not known before the effect starts is taken as given.
use super::instinct::{body, Table};
use super::taste::taste;
use super::guard::{help, softer};
use super::worth::{adds, damage_cost, damage_done, goes_off, hand_worth, limit, owes, price, promise, unit_worth};
use crate::cards::effects::{list, Act, CardFilter, Cond, Counted, Dest, Env, Per, Side, Step, Target, Zone, SAME};
use crate::cards::{AbilityDef, AbilityKind, Duration, StatMods};
use crate::engine::state::{is_front_circle, AttackAt, EventData, GameState};
use std::cell::Cell;

/// The cards an effect is about at the moment.
#[derive(Clone)]
enum Sel {
    /// so many of these
    These(Vec<u64>, usize),
    /// so many cards nobody has seen yet
    Unseen(f32),
}

/// `to`: where a card that is still in hand is going. `less`: cards the effect has taken out of
/// the player's own damage zone so far. `event`, `nth`: the unit whose attack the effect waits for,
/// and which battle of the turn that will be. `same`: what "the same number" stands for. `lent`:
/// units of the other side fight for the player now, with so much more power. `aid`: what the
/// effect has done for the defence so far, if that is to be read (`defence`): so much more power or
/// shield, and whether the attack cannot hit any more.
pub struct Look<'a> { g: &'a GameState, t: &'a Table<'a>, me: usize, src: u64, to: Zone, at: Option<&'a str>, less: Cell<usize>, event: Option<u64>, nth: usize, same: Cell<f32>, lent: Cell<Option<i64>>, aid: Cell<Option<(bool, i64)>> }

/// Does it ask for a certain circle?
pub fn by_circle(c: &Cond) -> bool { matches!(c, Cond::SelfMatches(f) if f.circle.is_some() || f.front.is_some()) }

/// Can this be so when the effect gets there? `to`: where a card that is still in hand is going.
pub fn may(g: &GameState, me: usize, src: u64, to: Zone, c: &Cond) -> bool {
    let holds = |c: &Cond| c.holds(g, me, src, &EventData::default(), &Env::default());
    match c {
        Cond::All(v) => v.iter().all(|c| may(g, me, src, to, c)),
        Cond::Any(v) => v.iter().any(|c| may(g, me, src, to, c)),
        Cond::Not(x) => !known(x) || !holds(x),
        Cond::SelfOn(z) if g.cards.get(&src).is_some_and(|c| c.zone != "field") => z.contains(&to) || z.contains(&Zone::Field),
        // these are open only as long as nobody attacks
        Cond::AttackerCrit { .. } | Cond::AttackerTimes(_) | Cond::AttackerIs { .. } | Cond::AttackedIs { .. } | Cond::AttackingVanguard if g.battle.is_some() => holds(c),
        _ => !known(c) || holds(c),
    }
}

/// What follows if the attack of this unit hits, for its player.
pub fn on_hit(g: &GameState, attacker: u64) -> f32 {
    let Some(c) = g.cards.get(&attacker).filter(|c| c.def.abilities.iter().any(|a| goes_off(a, "hit"))) else { return 0.0; };
    let t = Table::new(g, c.owner);
    Look::new(&t, attacker).when("hit").min(3.0)
}

impl<'a> Look<'a> {
    /// What the abilities bring that go off when this unit does that: "attack", "hit". The power
    /// it gives itself for nothing is part of `attack_power` already.
    pub fn when(&self, what: &str) -> f32 {
        let (g, me, c) = (self.g, self.me, &self.g.cards[&self.src]);
        c.def.abilities.iter().enumerate().filter(|(i, a)| goes_off(a, what) && !(a.once && c.used.contains(i)) && g.ability_zone_ok(self.src, a) && self.open(a)).map(|(_, a)| match &a.cost {
            Some(k) => if g.can_pay(me, self.src, k) { self.gain(a).max(0.0) } else { 0.0 },
            None => { let x = if what == "attack" { adds(g, self.src, a) } else { (0, 0) }; self.gain(a) - if x == (0, 0) { 0.0 } else { self.t.stronger(self.src, x.0, x.1) } }
        }.max(0.0)).sum()
    }

    pub fn new(t: &'a Table<'a>, src: u64) -> Look<'a> { Look { g: t.g, t, me: t.me, src, to: Zone::RC, at: None, less: Cell::new(0), event: None, nth: 0, same: Cell::new(1.5), lent: Cell::new(None), aid: Cell::new(None) } }
    pub fn to(mut self, z: Zone) -> Self { self.to = z; self }
    /// The circle where the card will be.
    pub fn at(mut self, circle: &'a str) -> Self { self.at = Some(circle); self }
    pub fn battle(mut self, attacker: u64, nth: usize) -> Self { (self.event, self.nth) = (Some(attacker), nth); self }
    /// The card that sets it off.
    pub fn event(mut self, u: Option<u64>) -> Self { self.event = u; self }

    /// Is it worth using this ability? Its cost is taken off.
    pub fn gain(&self, ab: &AbilityDef) -> f32 {
        if owes(ab) { return -1.0; }
        self.brings(ab) - ab.cost.as_ref().map_or(0.0, |k| price(self.g, self.me, self.src, k) + self.t.in_the_way(self.src, ab, k))
    }
    /// Can its conditions be met, as far as the table shows?
    pub fn open(&self, ab: &AbilityDef) -> bool { ab.needs.iter().all(|c| self.may(c)) }

    /// The same for a card that is still to be called or ridden: will the ability work there?
    pub fn arrives(&self, ab: &AbilityDef) -> f32 {
        if owes(ab) || !ab.needs.iter().all(|c| self.may(c)) || !ab.cost.as_ref().is_none_or(|k| self.g.can_pay(self.me, self.src, k)) { return 0.0; }
        self.gain(ab).max(0.0)
    }

    pub fn brings(&self, ab: &AbilityDef) -> f32 {
        let Some(v) = &ab.does else { return promise(&ab.text) };
        // a unit that attacks or boosts has rested by then: it can be stood
        let before = self.t.tired.get();
        if ["attack", "hit", "not_hit", "battle_end", "boost", "boost_end"].iter().any(|e| goes_off(ab, e)) { self.t.tired.set(Some(self.src)); }
        let w = self.steps(v);
        self.t.tired.set(before);
        w
    }

    pub fn steps(&self, v: &[Step]) -> f32 {
        self.less.set(0);
        self.lent.set(None);
        (self.walk(v, &mut Sel::These(vec![self.src], 1)) - self.last_cards(v)).clamp(-6.0, 6.0)
    }

    /// What these steps do for the unit under attack: the attack cannot hit any more, or so much
    /// more power or shield; and what else they bring.
    pub fn defence(&self, v: &[Step]) -> (bool, i64, f32) {
        self.aid.set(Some((false, 0)));
        let rest = self.steps(v);
        let (wall, more) = self.aid.take().unwrap_or_default();
        (wall, more, rest)
    }

    /// The part that doing this to that card has in it.
    fn defends(&self, act: &Act, u: u64) -> (bool, i64) {
        let (g, me) = (self.g, self.me);
        let Some(b) = g.battle.as_ref().filter(|_| g.turn_player != me) else { return (false, 0); };
        // of several units the first one is what the guard is about
        let main = g.main_target();
        let hit = main == Some(u);
        match act {
            Act::Stats { mods, per, .. } => {
                // it guards, or is about to
                let guards = u == self.src && self.to == Zone::GC || b.guard_for.get(&u).is_some_and(|t| main == Some(*t));
                (hit && mods.flags.iter().any(|f| f == "no_hit"), self.times(per) * if hit { mods.power } else if b.attacker == u { -mods.power } else if guards { mods.shield } else { 0 })
            }
            Act::CannotBeHit => (hit, 0),
            Act::Call(c) if c.gc => (false, g.cards.get(&u).map_or(0, |c| c.def.shield)),
            // nobody is left to hit, or to be hit
            Act::Retire | Act::Lock { .. } | Act::ShuffleIn => (b.attacker == u && g.zone_of(u) == "RC", 0),
            Act::To(d) => (g.zone_of(u) == "RC" && if hit { *d == Dest::Hand } else { b.attacker == u && *d != Dest::Reveal }, 0),
            _ => (false, 0),
        }
    }
    /// The same counted in cards.
    fn aid(&self, act: &Act, u: u64) -> f32 {
        if self.aid.get().is_some() { return 0.0; }
        match self.defends(act, u) { (true, _) => taste().wall * help(self.g, self.me, None), (_, 0) => 0.0, (_, more) => help(self.g, self.me, Some(more)) }
    }

    /// The best of these things to do, so many of them.
    fn best_of(&self, n: usize, ways: &[(String, Vec<Step>)], sel: &Sel) -> f32 {
        let start = self.aid.get();
        let (wall, more) = start.unwrap_or_default();
        let mut v: Vec<(bool, i64, f32)> = ways.iter().map(|x| {
            self.aid.set(start);
            let w = self.walk(&x.1, &mut sel.clone());
            let now = self.aid.get().unwrap_or_default();
            (now.0 && !wall, now.1 - more, w)
        }).collect();
        v.sort_by(|a, b| (b.0, b.1).cmp(&(a.0, a.1)).then(b.2.total_cmp(&a.2)));
        v.truncate(n);
        self.aid.set(start.map(|_| (wall || v.iter().any(|x| x.0), more + v.iter().map(|x| x.1).sum::<i64>())));
        v.iter().map(|x| x.2).sum()
    }

    /// The same for steps of the effect that is being carried out: it is about cards already.
    pub fn next(&self, v: &[Step]) -> f32 {
        let on = &self.g.hint.chosen;
        if on.is_empty() { return self.steps(v); }
        self.less.set(0);
        (self.walk(v, &mut Sel::These(on.clone(), on.len())) - self.last_cards(v)).clamp(-6.0, 6.0)
    }

    /// What hangs on a choice of this player, if these cards are chosen; None: if nothing is.
    pub fn hangs(&self, pick: Option<&[u64]>) -> f32 {
        let g = self.g;
        if g.hint.hangs.is_empty() || g.cards.get(&self.src).is_none_or(|c| c.owner != self.me) { return 0.0; }
        let cards = pick.unwrap_or(&[]);
        let mut sel = Sel::These(cards.to_vec(), cards.len());
        self.less.set(0);
        g.hint.hangs.iter().map(|s| match s {
            Step::If(c, v) => if self.holds(c, pick) { self.walk(v, &mut sel) } else { 0.0 },
            Step::Either(c, a, b) => self.walk(std::slice::from_ref(if self.holds(c, pick) { &**a } else { &**b }), &mut sel),
            Step::Branch(ways) => ways.iter().find(|w| self.holds(&w.0, pick)).map_or(0.0, |w| self.walk(&w.1, &mut sel)),
            _ => 0.0,
        }).sum()
    }
    fn holds(&self, all: &[Cond], pick: Option<&[u64]>) -> bool {
        all.iter().all(|c| match c {
            Cond::Did(b) => *b == pick.is_some(),
            Cond::Picked(f) => pick.is_some_and(|v| v.is_empty() || v.iter().any(|u| f.matches(self.g, self.src, *u))),
            Cond::Not(x) if matches!(**x, Cond::Picked(_)) => pick.is_some_and(|v| v.is_empty()) || !self.holds(std::slice::from_ref(x), pick),
            c => self.may(c),
        })
    }

    /// Does this unit still make drive checks this turn, before anything stands it up again?
    fn drives(&self, u: u64) -> bool {
        let g = self.g;
        g.turn_player == self.me && (g.zone_of(u) == "VC" || g.has_flag(u, "drive_checks"))
            && (!g.cards[&u].rest || g.battle.as_ref().is_some_and(|b| b.attacker == u) && !matches!(g.phase.as_str(), "drive" | "damage" | "close"))
    }
    /// So many drive checks more. Of several drive abilities only the strongest counts.
    fn more_drive(&self, u: u64, mods: &crate::cards::StatMods, n: i64) -> i32 {
        let best = |has: &dyn Fn(&str) -> bool| if has("triple") { 2 } else if has("twin") { 1 } else { 0 };
        mods.drive * n as i32 + (best(&|f| mods.flags.iter().any(|x| x == f)) - best(&|f| self.g.has_flag(u, f))).max(0)
    }

    /// Who has no card left in the deck loses: what the cards that this takes from it are worth then.
    fn last_cards(&self, v: &[Step]) -> f32 {
        let (g, deck) = (self.g, self.g.players[self.me].deck.len());
        if deck > 20 { return 0.0; }
        // the drive checks of this turn come first
        let checks = g.vanguard(self.me).map_or(Checks::None, |v| self.checks(v, 0));
        fear(deck.saturating_sub(taken(v, self.same.get().round() as usize)), checks) - fear(deck, checks)
    }
    /// The drive checks this unit still makes this turn, if it gets so many more.
    fn checks(&self, u: u64, more: i32) -> Checks {
        let n = (self.g.drive_of(u) + more).max(0) as usize;
        if !self.drives(u) { Checks::None } else if self.g.cards[&u].rest { Checks::Sure(n) } else { Checks::Open(n) }
    }

    /// What an ability brings that can still go off this turn: with an attack of its unit, before or
    /// after the others have attacked, whatever is better, or by itself.
    fn due(&self, a: &AbilityDef) -> f32 {
        let g = self.g;
        if a.cost.as_ref().is_some_and(|k| !g.can_pay(self.me, self.src, k)) { return 0.0; }
        let own = |what: &str| goes_off(a, what);
        let brings = |l: &Look| if l.open(a) { l.gain(a) } else { 0.0 };
        let Some(chance) = (if own("hit") { Some(taste().hit_too) } else if own("attack") || own("battle_end") { Some(1.0) } else { None }) else {
            return brings(self).clamp(0.0, 4.0) * if a.kind == AbilityKind::Act || !a.any || a.on.as_deref().is_some_and(|o| o.ends_with("_phase")) { 1.0 } else { 0.4 };
        };
        // the power it gives itself for nothing is part of its attack already
        let x = if own("attack") && a.cost.is_none() { adds(g, self.src, a) } else { (0, 0) };
        let less = if x == (0, 0) { 0.0 } else { self.t.stronger(self.src, x.0, x.1) };
        let others = g.units_in(self.me, "front").iter().filter(|u| **u != self.src && !g.cards[u].rest).count().min(4);
        let before = self.t.spent.get();
        let best = (1..=others + 1).map(|nth| {
            self.t.spent.set(if nth > 1 { Some(self.src) } else { before });
            brings(&Look::new(self.t, self.src).to(self.to).battle(self.src, nth))
        }).fold(0.0, f32::max);
        self.t.spent.set(before);
        (best - less).clamp(0.0, 4.0) * chance
    }

    /// "the same number as ...", as far as it is known already.
    fn amount(&self, per: &Per, sel: &Sel) -> f32 {
        let n = match &per.what {
            Counted::Chosen | Counted::Moved(_) => match sel { Sel::These(v, n) => v.len().min(*n) as f32, Sel::Unseen(n) => *n },
            Counted::Times(k, p) => *k as f32 * self.amount(p, sel),
            _ if per.of_env() => 1.5,
            _ => return self.count(per) as f32,
        };
        (n / per.div.max(1) as f32 + per.plus as f32).clamp(0.0, per.max.map_or(99.0, |m| m as f32))
    }
    /// An amount that can be counted now.
    fn count(&self, per: &Per) -> i64 {
        let of = |p: &Per| p.value(self.g, self.me, self.src, &Env::default());
        // the player's own units will have attacked by then
        if self.t.spent.get().is_none() || !per.parts.iter().any(|x| x.0 == Side::Me && x.2.rest == Some(true)) { return of(per); }
        let mut p = per.clone();
        for x in &mut p.parts { if x.0 == Side::Me && x.2.rest == Some(true) { x.2.rest = None; } }
        of(&p)
    }

    /// An ability that this unit gets from an effect.
    fn given(&self, u: u64, a: &AbilityDef) -> f32 {
        if a.kind == AbilityKind::Cont || a.does.is_none() { return 0.3; }
        Look::new(self.t, u).to(self.to).due(a)
    }

    /// Attacks that an effect lets these units make: those of the other side as well.
    fn strike(&self, sel: &Sel, vanguard: bool) -> f32 {
        let (g, more) = (self.g, self.lent.get().unwrap_or(0));
        match sel {
            Sel::These(v, n) => { let mut w: Vec<f32> = v.iter().filter(|u| !g.held_back(**u)).map(|u| self.t.attack(g.power_of(*u, true) + more, g.critical_of(*u), vanguard)).collect(); w.sort_by(|a, b| b.total_cmp(a)); w.iter().take(*n).sum() }
            Sel::Unseen(n) => n * self.t.attack(8000 + more, 1, vanguard),
        }
    }

    fn may(&self, c: &Cond) -> bool {
        match c {
            Cond::BattleNo { n, or_more } if self.nth > 0 => self.nth == *n || *or_more && self.nth > *n,
            Cond::All(v) => v.iter().all(|c| self.may(c)),
            Cond::Any(v) => v.iter().any(|c| self.may(c)),
            Cond::SelfMatches(f) if self.at.is_some() && by_circle(c) => {
                let at = self.at.unwrap_or("");
                let mut f = f.clone();
                f.circle.take().is_none_or(|c| c == at || c == "RC" && at != "VC") && f.front.take().is_none_or(|x| x == is_front_circle(at)) && f.rest.take() != Some(true) && f.matches(self.g, self.src, self.src)
            }
            _ => may(self.g, self.me, self.src, self.to, c),
        }
    }
    fn side(&self, s: Side) -> usize { if s == Side::Me { self.me } else { 1 - self.me } }
    fn all(&self, who: Side, zone: Zone, f: &CardFilter) -> Vec<u64> {
        let mut f = f.bind(self.g, self.me, self.src, &Env::default());
        // they will have attacked by then
        if who == Side::Me && self.t.spent.get().is_some() && f.rest == Some(true) { f.rest = None; }
        list(self.g, self.side(who), zone, &f, self.src)
    }
    fn times(&self, per: &Option<Per>) -> i64 { per.as_ref().map_or(1, |p| if p.of_env() { 1 } else { self.count(p) }) }

    fn walk(&self, steps: &[Step], sel: &mut Sel) -> f32 {
        let (g, me, k) = (self.g, self.me, taste());
        let num = |n: usize| if n == SAME { self.same.get() } else { n as f32 };
        let mut w = 0.0;
        // was the last offer taken?
        let mut did = None;
        for (at, s) in steps.iter().enumerate() {
            w += match s {
                Step::Draw(n) => { *sel = Sel::Unseen(num(*n)); k.draw * num(*n) }
                Step::SoulCharge(n) => k.soul * num(*n).min(5.0),
                Step::CounterCharge(n) => k.charge * num(*n).min(g.players[me].damage.iter().filter(|u| !g.cards[u].face_up).count() as f32),
                Step::EnergyCharge(n) => k.eb * num(*n).min(10usize.saturating_sub(g.players[me].energy) as f32),
                Step::Either(c, a, b) => self.walk(std::slice::from_ref(if c.iter().all(|c| self.may(c)) { a } else { b }), sel),
                Step::If(c, _) if did.is_some_and(|d| c.iter().any(|c| matches!(c, Cond::Did(b) if *b != d))) => 0.0,
                Step::If(c, v) => if c.iter().all(|c| self.may(c)) { self.walk(v, sel) } else { 0.0 },
                Step::Branch(ways) => ways.iter().find(|x| x.0.iter().all(|c| self.may(c))).map_or(0.0, |x| self.walk(&x.1, sel)),
                // "you may ...; if you do, ...": both together have to be worth it
                Step::May(_, v) => {
                    let start = self.aid.get();
                    let x = self.walk(v, sel);
                    let (less, aid) = (self.less.get(), self.aid.get());
                    let then: f32 = steps[at + 1..].iter().take_while(|s| !matches!(s, Step::May(..))).map(|s| match s { Step::If(c, v) if c.iter().any(|c| matches!(c, Cond::Did(true))) => self.walk(v, &mut sel.clone()), _ => 0.0 }).sum();
                    self.less.set(less);
                    let yes = x + then > 0.0 || self.aid.get() != start;
                    self.aid.set(if yes { aid } else { start });
                    did = Some(yes);
                    if yes { x } else { 0.0 }
                }
                Step::Pay(cost, _, v) => if g.can_pay(me, self.src, cost) {
                    let start = self.aid.get();
                    let x = self.walk(v, sel) - price(g, me, self.src, cost);
                    if self.aid.get() != start { x } else { x.max(0.0) }
                } else { 0.0 },
                Step::Also(s) => { let old = sel.clone(); let x = self.walk(std::slice::from_ref(s), sel); if let (Sel::These(a, n), Sel::These(b, m)) = (&old, &mut *sel) { for u in a { if !b.contains(u) { b.push(*u); } } *m += n; } x }
                Step::Mute(_, v) | Step::Apart(v) => self.walk(v, sel),
                Step::Later { steps, .. } => self.walk(steps, sel) * 0.8,
                Step::Repeat(per, v) => self.walk(v, sel) * self.times(&Some(per.clone())).min(4) as f32,
                Step::OneOf(v) => self.best_of(1, v, sel).max(if self.aid.get().is_some() { f32::MIN } else { 0.0 }),
                Step::SomeOf(n, v) => self.best_of(*n, v, sel),
                Step::Opp(v) => {
                    // the other side chooses the cards that the rest is about
                    if let Some(n) = v.iter().find_map(|s| match s { Step::Choose { max, .. } | Step::ChooseFrom { max, .. } => Some(num(*max)), _ => None }) { *sel = Sel::Unseen(n.min(3.0)); }
                    let t = Table::new(g, 1 - me);
                    t.alone.set(true);
                    -0.8 * Look::new(&t, self.src).steps(v)
                }

                // what is chosen
                Step::Choose { who, zone, filter, max, .. } => { *sel = self.pick(&[(*who, *zone)], filter, *max); 0.0 }
                Step::ChooseFrom { from, filter, max, add, .. } => {
                    let old = std::mem::replace(sel, self.pick(from, filter, *max));
                    if let (true, Sel::These(a, n), Sel::These(b, m)) = (*add, old, &mut *sel) { for u in a { if !b.contains(&u) { b.push(u); } } *m += n; }
                    0.0
                }
                Step::OppChoose { zone, filter, n } => { *sel = self.pick(&[(Side::Opp, *zone)], filter, *n); 0.0 }
                Step::Random { who, n } => { *sel = Sel::These(g.players[self.side(*who)].hand.clone(), *n); 0.0 }
                Step::Search { max, .. } => { *sel = Sel::Unseen(num(*max).min(3.0) * 0.9); 0.0 }
                Step::Look(_) => { *sel = Sel::Unseen(1.0); 0.08 }
                Step::FromLooked { max, .. } => { *sel = Sel::Unseen(num(*max).min(3.0) * 0.75); 0.0 }
                Step::FromMoved { max, .. } => { if let Sel::Unseen(n) = sel { *n = n.min(num(*max)); } 0.0 }
                Step::TakeTop(n) | Step::RevealUntil { n, .. } => { *sel = Sel::Unseen(num(*n)); 0.0 }
                Step::Take(t) => { *sel = self.about(t, sel); 0.0 }

                Step::Do(t, act) => self.done(act, &self.about(t, sel)),
                Step::AddPower { to, of, .. } | Step::Match { to, of, .. } => {
                    let more = self.about(of, sel).first().map_or(8000, |u| g.power_of(u, true));
                    self.about(to, sel).first().map_or(0.0, |u| self.t.stronger(u, more, 0))
                }
                Step::Double { of, critical, .. } => self.about(of, sel).first().map_or(0.0, |u| self.t.stronger(u, g.power_of(u, true), if *critical { g.critical_of(u) } else { 0 })),
                Step::SetTo { to, critical, drive, .. } => self.about(to, sel).first().map_or(0.0, |u| critical.map_or(0.0, |c| self.t.stronger(u, 0, c - g.critical_of(u))) + drive.map_or(0.0, |d| k.drive * (d - g.drive_of(u)) as f32)),

                Step::CallToken { n, .. } => k.call * 0.8 * num(*n).min(self.room()),
                Step::DealDamage { who, n } => match who { Some(Side::Me) => -self.hurt(me, *n), _ => self.hurt(1 - me, *n) },
                Step::DamageTop(n) => -self.hurt(me, *n) * 0.8,
                Step::OppDraw(n) => -0.8 * k.draw * *n as f32,
                Step::Win => 6.0,
                Step::ExtraTurn => 5.0,
                Step::InExtra(_) => 0.0,
                Step::GainAutos { n, .. } => 0.5 * *n as f32,
                Step::PersonaRide => 2.0,
                Step::StrideSelf => 1.5,
                Step::Dominate(t, _) => { *sel = self.about(t, sel); self.lent.set(Some(self.lent.get().unwrap_or(0))); 0.0 }
                Step::Attack(t, at) => self.strike(&self.about(t, sel), *at == AttackAt::Vanguard),
                Step::Redirect(..) => g.battle.as_ref().map_or(0.0, |b| self.hurt(me, g.critical_of(b.attacker).max(0) as usize) - 1.0),
                Step::NoGuardGrade(..) | Step::NoGuardFromGrade(_) | Step::NoSentinels | Step::GuardAtLeast(_) => k.hard_to_guard,
                Step::Ban { of, .. } => if of.is_none() || g.turn_player == me { k.hard_to_guard } else { 0.1 },
                Step::NoIntercept => 0.3 * g.units_in(1 - me, "frontRC").len() as f32,
                Step::Crest(_) | Step::PlayerRule(..) | Step::Gift { .. } | Step::Persona(_) => 0.6,
                Step::Ticket { n, .. } | Step::SetOrderToken { n, .. } | Step::Marker { n, .. } => 0.45 * num(*n).min(3.0),
                Step::Status(..) | Step::Equip { .. } | Step::Divine { .. } | Step::Activate(_) | Step::OrderLimit(_) => 0.4,
                Step::Cradle(_) | Step::NoRide(..) | Step::ForceTo(_) | Step::SwitchRows | Step::SwapZones(..) | Step::AlchemagicLess { .. } => 0.2,
                Step::Bar("free_stride") | Step::NextStride(_) => 0.6,
                Step::Bar(_) => -0.05,
                Step::ByHand(_) => 0.0,
                Step::Mill(_) | Step::RestOfLooked(_) | Step::Sort { .. } => 0.03,
                Step::Amount(per) => { self.same.set(self.amount(per, sel)); 0.0 }
                Step::Column | Step::Forget | Step::ShuffleOpp | Step::Revealed | Step::Shuffle | Step::Declare(..) | Step::TurnFlag(_) => 0.0,
            };
        }
        w
    }

    /// The cards that can be chosen; those in a deck are not known.
    fn pick(&self, from: &[(Side, Zone)], f: &CardFilter, max: usize) -> Sel {
        if from.iter().any(|x| x.1 == Zone::Deck) { return Sel::Unseen(max.min(3) as f32 * 0.9); }
        let mut v: Vec<u64> = from.iter().flat_map(|(who, zone)| self.all(*who, *zone, f)).collect();
        if let Some((crate::cards::effects::Cmp::Le, most)) = &f.total { let most = most.value(self.g, self.me, self.src, &Env::default()); v.retain(|u| self.g.grade_of(*u) as i64 <= most); }
        Sel::These(v, if max == SAME { self.same.get().round() as usize } else { max })
    }

    /// The cards a target stands for.
    fn about(&self, t: &Target, sel: &Sel) -> Sel {
        let one = |u: Option<u64>| Sel::These(u.into_iter().collect(), 1);
        match t {
            Target::This | Target::Host => one(Some(self.src)),
            Target::Chosen | Target::Moved(_) => sel.clone(),
            Target::ChosenAndThis => match sel { Sel::These(v, n) => { let mut v = v.clone(); v.retain(|u| *u != self.src); v.push(self.src); Sel::These(v, n + 1) } _ => one(Some(self.src)) },
            // the unit under attack, for the player who is attacked
            Target::EventCard if self.event.is_some() => one(self.event),
            Target::EventCard if self.g.acting == Some(self.src) && self.g.hint.event.is_some() => one(self.g.hint.event),
            Target::EventCard if self.g.turn_player != self.me && self.g.battle.is_some() => one(self.g.main_target()),
            Target::EventCard | Target::Attacker => one(self.g.battle.as_ref().map(|b| b.attacker).or(Some(self.src))),
            Target::Boosted => one(self.g.battle.as_ref().map(|b| b.attacker)),
            Target::Both(a, b) => match (self.about(a, sel), self.about(b, sel)) {
                (Sel::These(mut a, n), Sel::These(b, m)) => { for u in b { if !a.contains(&u) { a.push(u); } } Sel::These(a, n + m) }
                (a, _) => a,
            },
            Target::Group { who, zone: Zone::Deck, .. } => { let _ = who; Sel::Unseen(1.0) }
            Target::Group { who, zone, filter } => { let v = self.all(*who, *zone, filter); let n = v.len(); Sel::These(v, n) }
            Target::Rest(_) | Target::Looked => Sel::Unseen(0.0),
            Target::Unpicked => { let v = self.g.players[self.me].hand.clone(); let n = v.len().saturating_sub(1); Sel::These(v, n) }
        }
    }

    fn done(&self, act: &Act, on: &Sel) -> f32 {
        match on {
            Sel::Unseen(n) => {
                // cards nobody has seen come to the defence
                if let (Some((wall, more)), true) = (self.aid.get(), matches!(act, Act::Call(c) if c.gc)) { self.aid.set(Some((wall, more + (n * 5000.0) as i64))); return 0.0; }
                n * self.unseen(act)
            }
            Sel::These(v, n) => {
                let aid = self.aid.get();
                let part = |u: u64| if aid.is_some() { self.defends(act, u) } else { (false, 0) };
                let mut w: Vec<(f32, u64, (bool, i64))> = v.iter().map(|u| (self.act(act, *u), *u, part(*u))).collect();
                w.sort_by(|a, b| b.2.cmp(&a.2).then(b.0.total_cmp(&a.0)));
                w.truncate(*n);
                if let Some((wall, more)) = aid { self.aid.set(Some((wall || w.iter().any(|x| x.2.0), more + w.iter().map(|x| x.2.1).sum::<i64>()))); }
                // cards that leave the player's damage zone this way
                if matches!(act, Act::Call(_) | Act::ShuffleIn | Act::Heal | Act::PutLocked(_) | Act::To(_)) && !matches!(act, Act::To(Dest::FaceDown | Dest::FaceUp | Dest::Reveal)) {
                    let gone = w.iter().filter(|x| self.g.cards.get(&x.1).is_some_and(|c| c.owner == self.me && c.zone == "damage")).count();
                    self.less.set(self.less.get() + gone);
                }
                w.iter().map(|x| x.0).sum()
            }
        }
    }

    /// An order from the deck or the drop zone: the player knows which Music orders are left.
    fn best_song(&self) -> f32 {
        let (g, p) = (self.g, &self.g.players[self.me]);
        let mut seen: Vec<&str> = Vec::new();
        let mut best: Option<f32> = None;
        for u in p.deck.iter().chain(&p.drop) {
            let d = &g.cards[u].def;
            if !d.is_music() || seen.contains(&d.name.as_str()) { continue; }
            seen.push(&d.name);
            best = Some(best.map_or(f32::MIN, |b| b).max(self.t.song(*u)));
        }
        best.map_or(0.6, |b| b - self.t.stage())
    }

    /// To do this to a card that is not known yet.
    fn unseen(&self, act: &Act) -> f32 {
        let k = taste();
        match act {
            Act::To(Dest::Hand) => k.fetch,
            Act::To(Dest::Soul | Dest::DeckTop | Dest::RideDeck) => k.soul,
            Act::Call(_) | Act::MoveTo(_) | Act::PutLocked(_) => k.call * if self.room() > 0.0 { 1.0 } else { 0.5 },
            Act::Ride { .. } => 1.2,
            Act::PlayOrder => self.best_song(),
            Act::Stats { mods, .. } => k.power * mods.power as f32 / 10000.0,
            Act::Retire | Act::Lock { .. } | Act::Rest => -0.4,
            _ => 0.05,
        }
    }

    /// To do this to that card.
    fn act(&self, act: &Act, u: u64) -> f32 {
        let (g, me, k) = (self.g, self.me, taste());
        let Some(c) = g.cards.get(&u) else { return 0.0; };
        let (mine, place) = (c.owner == me, c.zone.as_str());
        let field = place == "field" && c.circle.as_deref() != Some("GC");
        // a card revealed in a drive check is on its way to the hand
        let held = place == "hand" || place == "trigger" && g.turn_player == c.owner;
        // what losing it means for the side it belongs to
        let lost = match place { "field" if !field => 0.5, "field" => unit_worth(g, u), _ if held && mine => hand_worth(g, me, u), _ if held => 0.6, _ => 0.0 };
        let gone = if mine { -lost } else { lost * k.remove };
        let under_attack = g.battle.as_ref().is_some_and(|b| b.targets.contains(&u));
        // the unit that is attacking this player right now
        let attacker = !mine && g.turn_player != me && g.battle.as_ref().is_some_and(|b| b.attacker == u);
        match act {
            Act::Stats { mods, per, grant, dur } => {
                let n = self.times(per);
                let (power, critical) = (mods.power * n, mods.critical * n as i32);
                // it fights for this player now
                if let (false, Some(x)) = (mine, self.lent.get()) { self.lent.set(Some(x.max(power))); return 0.0; }
                if !mine {
                    // every attack on it gets that much stronger
                    let hits = g.units_in(me, "front").iter().filter(|u| g.turn_player == me && !g.cards[u].rest).count().min(3) as f32;
                    if attacker { return self.aid(act, u) + if critical < 0 { softer(g, me, -critical as usize) } else { 0.0 }; }
                    return k.power * (-power).clamp(-30_000, 30_000) as f32 / 10000.0 * if c.circle.as_deref() == Some("VC") { hits * 0.7 } else { 0.3 } + 0.15 * mods.flags.len() as f32;
                }
                // a guardian: only the battle that is on counts
                if !field { return if place == "field" { self.aid(act, u) } else { k.power * (power as f32 / 10000.0 + critical as f32) } }
                let mut w = if under_attack { self.aid(act, u) } else if power != 0 || critical != 0 { self.t.stronger(u, power, critical) } else { 0.0 };
                // it also helps against the attacks of the next turn
                if *dur == Duration::NextTurn && c.circle.as_deref() == Some("VC") { w += power as f32 / 10000.0 * 0.6; }
                let checks = self.more_drive(u, mods, n);
                if checks != 0 && self.drives(u) {
                    let deck = g.players[me].deck.len();
                    w += k.drive * checks as f32 - (fear(deck, self.checks(u, checks)) - fear(deck, self.checks(u, 0))).max(0.0);
                }
                for f in &mods.flags {
                    w += match f.as_str() {
                        "no_hit" => if under_attack { 0.0 } else { 0.2 },
                        "boost" if !g.has_boost(u) => self.t.boosting(u, power),
                        "no_attack" | "no_boost" | "no_stand" => -0.5,
                        "triple" | "twin" => 0.0,
                        _ => 0.15,
                    };
                }
                w + grant.iter().map(|a| self.given(u, a)).sum::<f32>()
            }
            Act::Stand => if mine { self.t.stand(u) } else { -0.6 },
            Act::Rest => if c.rest || !field { 0.0 } else if mine { -0.5 } else { 0.6 },
            _ if attacker && self.defends(act, u).0 => gone + self.aid(act, u),
            Act::Retire | Act::Lock { .. } => gone,
            Act::ShuffleIn => if field || held { gone } else if place == "damage" { self.healed(c.owner) } else { 0.05 },
            Act::To(d) => match (d, place) {
                (Dest::Reveal, _) => 0.0,
                (Dest::Hand, "field") => if mine { hand_worth(g, me, u) - lost } else { gone * 0.6 },
                (Dest::Hand, _) if held => 0.0,
                (Dest::Hand, _) => if mine { hand_worth(g, me, u).max(k.fetch * 0.5) } else { -0.6 },
                (Dest::FaceDown, "damage") => if mine { -k.cb } else { k.cb * 0.5 },
                (Dest::FaceUp, "damage") => if mine { k.charge } else { -k.charge },
                (Dest::FaceUp | Dest::GZoneUp, _) => 0.1,
                _ if held || place == "field" => gone + if mine && *d == Dest::Soul { k.soul } else { 0.0 },
                (_, "damage") => self.healed(c.owner),
                (Dest::Soul | Dest::DeckTop | Dest::RideDeck | Dest::Gauge | Dest::GaugeUp, _) => if mine { k.soul } else { 0.0 },
                (Dest::Damage | Dest::DamageDown, _) => if mine { -self.hurt(me, 1) } else { self.hurt(1 - me, 1) },
                _ => 0.03,
            },
            // a guardian
            Act::Call(c) if c.gc => if !mine { -0.3 } else { self.aid(act, u) + if place == "damage" { self.healed(me) * 0.8 } else { 0.0 } - if held { lost } else { 0.0 } },
            Act::Call(_) | Act::PutLocked(_) => if !mine { -0.3 } else { body(self.t, u, false) * if self.room() > 0.0 { 1.0 } else { 0.5 } - if held { lost } else { 0.0 } },
            Act::Ride { .. } => 1.2,
            Act::Heal => self.healed(c.owner),
            Act::FaceUp(up) => match (place, *up == c.face_up) { (_, true) => 0.0, ("damage", _) => if *up == mine { k.charge } else { -k.charge }, _ => 0.1 },
            Act::CannotBeHit => if under_attack { self.aid(act, u) } else { 0.2 },
            Act::Delete => 1.2,
            Act::LoseAbilities { .. } => if mine { -0.5 } else { 0.4 },
            Act::AsHeart => 0.5,
            Act::Legion => 1.5,
            Act::Unlock => if mine { 0.5 } else { -0.5 },
            Act::KeepLocked | Act::NullifyCannotBeHit | Act::Cheaper { .. } => 0.35,
            Act::PlayOrder if g.cards[&u].def.is_music() => self.t.song(u) - self.t.stage(),
            Act::TimeLeap | Act::PlayOrder => 0.6,
            Act::SetPower(n) | Act::PowerTo(n) if mine => self.t.stronger(u, *n - g.power_of(u, true), 0),
            // every attack on it gets that much stronger
            Act::SetPower(n) | Act::PowerTo(n) => self.act(&Act::Stats { mods: StatMods { power: *n - g.power_of(u, true), ..Default::default() }, dur: Duration::Turn, per: None, grant: vec![] }, u),
            Act::CritTo(n) => if mine { self.t.stronger(u, 0, *n - g.critical_of(u)) } else { 0.3 },
            Act::GradeTo(_) | Act::Become(_) | Act::Perform(_) | Act::Arm | Act::Attach(_) | Act::Harmony => 0.3,
            Act::MoveTo(_) | Act::Swap => 0.1,
        }
    }

    /// So much more damage for this player.
    fn hurt(&self, p: usize, n: usize) -> f32 {
        let (d, most) = (self.g.players[p].damage.len().saturating_sub(if p == self.me { self.less.get() } else { 0 }), limit(self.g, p));
        let cost = if p == self.me { damage_cost } else { damage_done };
        cost(most, d + n) - cost(most, d)
    }
    fn healed(&self, p: usize) -> f32 {
        let (d, most) = (self.g.players[p].damage.len().saturating_sub(if p == self.me { self.less.get() } else { 0 }), limit(self.g, p));
        let cost = if p == self.me { damage_cost } else { damage_done };
        let w = cost(most, d) - cost(most, d.saturating_sub(1));
        if p == self.me { w } else { -w }
    }
    /// Empty circles, those in front first of all.
    fn room(&self) -> f32 { self.g.open_circles(self.me).iter().map(|c| if is_front_circle(c) { 1.0 } else { 0.7 }).sum() }
}

/// The drive checks of a vanguard that has not attacked yet, or of one that is attacking.
#[derive(Clone, Copy)]
enum Checks { None, Open(usize), Sure(usize) }

/// Who has no card left in the deck loses: how much a player with so many of them, who still has
/// these drive checks to make this turn, has to be afraid of that. A round takes a draw, drive
/// checks and damage.
fn fear(left: usize, checks: Checks) -> f32 {
    let soon = |left: usize| match left { 0..=2 => 5.0, 3..=6 => 1.5, _ => 0.0 };
    // without a card it is over at once; with too few of them the vanguard cannot attack any more
    match checks {
        _ if left == 0 => 30.0,
        Checks::Sure(n) if left <= n => 30.0,
        Checks::Open(n) if left <= n => soon(left) + 2.0,
        Checks::Sure(n) | Checks::Open(n) => soon(left - n),
        Checks::None => soon(left),
    }
}

/// Cards these steps take from the deck of the player who uses them; `same` where the text says
/// "the same number".
fn taken(v: &[Step], same: usize) -> usize {
    let taken = |v: &[Step]| taken(v, same);
    v.iter().map(|s| match s {
        Step::Draw(n) | Step::SoulCharge(n) | Step::Mill(n) | Step::TakeTop(n) | Step::Search { max: n, .. } | Step::FromLooked { max: n, .. } => if *n == SAME { same } else { *n },
        Step::If(_, v) | Step::May(_, v) | Step::Pay(_, _, v) | Step::Repeat(_, v) | Step::Mute(_, v) | Step::Apart(v) => taken(v),
        Step::Branch(ways) => ways.iter().map(|x| taken(&x.1)).max().unwrap_or(0),
        Step::OneOf(v) | Step::SomeOf(_, v) => v.iter().map(|x| taken(&x.1)).max().unwrap_or(0),
        Step::Either(_, a, b) => taken(std::slice::from_ref(a)).max(taken(std::slice::from_ref(b))),
        Step::Also(s) => taken(std::slice::from_ref(s)),
        _ => 0,
    }).sum()
}

/// The part of an effect that a question is about, by the words on it.
pub fn part<'s>(steps: &'s [Step], words: &str) -> Option<&'s [Step]> {
    steps.iter().find_map(|s| match s {
        Step::May(t, v) | Step::Pay(_, t, v) => if t == words { Some(v.as_slice()) } else { part(v, words) },
        Step::OneOf(v) | Step::SomeOf(_, v) => v.iter().find(|x| x.0 == words).map(|x| x.1.as_slice()).or_else(|| v.iter().find_map(|x| part(&x.1, words))),
        Step::If(_, v) | Step::Opp(v) | Step::Repeat(_, v) | Step::Mute(_, v) | Step::Apart(v) | Step::Later { steps: v, .. } => part(v, words),
        Step::Branch(ways) => ways.iter().find_map(|x| part(&x.1, words)),
        Step::Either(_, a, b) => part(std::slice::from_ref(a), words).or_else(|| part(std::slice::from_ref(b), words)),
        Step::Also(s) => part(std::slice::from_ref(s), words),
        _ => None,
    })
}

impl Sel {
    fn first(&self) -> Option<u64> { match self { Sel::These(v, _) => v.first().copied(), Sel::Unseen(_) => None } }
}

/// Can this be told from the table alone, before the effect starts?
fn known(c: &Cond) -> bool {
    match c {
        Cond::All(v) | Cond::Any(v) => v.iter().all(known),
        Cond::Not(c) => known(c),
        Cond::Num { per, .. } => !per.of_env(),
        Cond::Nums { a, b, .. } => !a.of_env() && !b.of_env(),
        Cond::MyTurn | Cond::OppTurn | Cond::LimitBreak(_) | Cond::GenerationBreak(_) | Cond::Count { .. } | Cond::MoreRearsThanOpp | Cond::Energy(_) | Cond::Status(_) | Cond::World(_) | Cond::PersonaThisFight | Cond::NoGift
        | Cond::TurnCards { .. } | Cond::AllAre { .. } | Cond::Marks { .. } | Cond::SelfPower(_) | Cond::VgPower(_) | Cond::Versus { .. } | Cond::VgGrade(_) | Cond::TurnDid(..) | Cond::SelfOn(_) | Cond::SelfMatches(_) | Cond::SelfLegion
        | Cond::VgLegion(_) | Cond::PersonaRode | Cond::Rode(_) | Cond::RodeGrade3(_) | Cond::Strode | Cond::PlayedOrder(_) | Cond::WentSecond | Cond::OnExtra | Cond::MarkColumn(_) | Cond::UsedDivine | Cond::GotTicket(_) | Cond::Past { .. } => true,
        _ => false,
    }
}
