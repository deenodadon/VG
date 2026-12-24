//! Guarding. The bot works out what every way of guarding costs and what it leaves to chance:
//! how much shield stops the attack as it stands, how much more is needed if the drive checks
//! turn up one or two triggers, how likely that is, and what the rest of the turn will still ask.
use super::taste::taste;
use super::brings::Look;
use super::instinct::Table;
use super::worth::{attack_critical, attack_power, damage_cost, goes_off, hand_worth, odds, owes, price, steps, unit_worth, Odds};
use super::Choice;
use crate::cards::effects::Zone;
use crate::cards::{AbilityDef, AbilityKind, TriggerType};
use crate::engine::ctx::AbilityCtx;
use crate::engine::protocol::{DecisionOption, DecisionRequest};
use crate::engine::state::{EventData, GameState};

/// Losing right now is worse than losing later this turn, by more than any guard costs.
const NOW: f32 = 6.0;

/// An attack that may still come this turn.
#[derive(Debug, Clone, Copy)]
struct Later { need: i64, critical: usize }

/// What a card or unit can add to the guard. Of those of one `set` only one can be done: the same
/// card with or without its ability, or one of the G guardians.
#[derive(Debug, Clone, Copy)]
struct Piece { option: usize, uid: u64, set: u64, shield: i64, cost: f32 }

/// How the current attack stands.
pub struct Attack {
    pub power: i64,
    /// of the unit under attack, with what is on (GC) already
    pub defence: i64,
    pub critical: usize,
    pub vanguard: bool,
    /// drive checks still to come
    pub checks: usize,
    pub odds: Odds,
}

impl Attack {
    pub fn now(g: &GameState, me: usize) -> Option<(Attack, u64)> {
        let b = g.battle.as_ref()?;
        let &target = b.targets.first()?;
        let zone = |u| g.zone_of(u);
        let checks = if zone(b.attacker) == "VC" || g.has_flag(b.attacker, "drive_checks") { g.drive_of(b.attacker).max(0) as usize } else { 0 };
        let safe = b.cannot_be_hit(target) || g.has_flag(target, "no_hit");
        Some((Attack {
            power: if safe { 0 } else { g.power_of(b.attacker, false) },
            defence: if safe { i64::MAX / 4 } else { g.power_of(target, false) + g.guard_shield_for(target) },
            critical: g.critical_of(b.attacker).max(0) as usize,
            vanguard: zone(target) == "VC",
            checks,
            odds: if checks > 0 { odds(g, g.master(b.attacker), me) } else { Odds::default() },
        }, target))
    }

    /// Shield that has to be added so that the attack fails even with this many triggers on it.
    pub fn need(&self, triggers: usize) -> i64 { (self.power + triggers as i64 * self.odds.power + 1 - self.defence).max(0) }

    /// The chance that the attack hits when so much shield is added.
    pub fn hits(&self, shield: i64) -> f32 {
        let mut p = 0.0;
        for k in 0..=self.checks {
            if self.power + k as i64 * self.odds.power >= self.defence + shield { p += chance(self.checks, k, self.odds.trigger); }
        }
        // the over trigger goes through everything but a perfect guard
        if self.checks > 0 { p = p.max(self.odds.over * self.checks as f32); }
        p.min(1.0)
    }
}

/// k triggers in n checks
fn chance(n: usize, k: usize, p: f32) -> f32 {
    let mut c = 1.0;
    for i in 0..k { c = c * (n - i) as f32 / (i + 1) as f32; }
    c * p.powi(k as i32) * (1.0 - p).powi((n - k) as i32)
}

/// The cheapest pieces that give this much shield together. Pieces of one set stand side by side.
fn cheapest(pieces: &[Piece], need: i64) -> Option<(f32, Vec<usize>)> {
    const UNIT: i64 = 1000;
    if need <= 0 { return Some((0.0, vec![])); }
    let cap = ((need + UNIT - 1) / UNIT) as usize;
    if cap > 400 { return None; }
    let crowd = taste().crowd;
    // best[s]: the least cost for s units of shield or more, and the pieces used (as bits)
    let mut best: Vec<(f32, u64)> = vec![(f32::MAX, 0); cap + 1];
    best[0] = (0.0, 0);
    let mut at = 0;
    for set in pieces.chunk_by(|a, b| a.set == b.set) {
        if at + set.len() > 64 { break; }
        for have in (0..=cap).rev() {
            if best[have].0 == f32::MAX { continue; }
            for (i, p) in set.iter().enumerate() {
                let to = (have + (p.shield / UNIT) as usize).min(cap);
                // every further card is one less for later
                let c = best[have].0 + p.cost + if have > 0 { crowd } else { 0.0 };
                if to > have && c < best[to].0 { best[to] = (c, best[have].1 | 1 << (at + i)); }
            }
        }
        at += set.len();
    }
    let (c, bits) = best[cap];
    (c < f32::MAX).then(|| (c, (0..at).filter(|i| bits >> i & 1 == 1).collect()))
}

/// The attacks the other side has left after this one, and what it may turn up meanwhile: how
/// likely it is that so many triggers make one of them stronger.
struct Rest { limit: usize, attacks: Vec<Later>, triggers: Vec<f32>, power: i64 }

fn later(g: &GameState, me: usize, target: u64) -> Rest {
    let opp = 1 - me;
    let mut rest = Rest { limit: super::worth::limit(g, me), attacks: vec![], triggers: vec![1.0], power: 0 };
    let Some(vg) = g.vanguard(me) else { return rest; };
    let now = g.battle.as_ref().map(|b| b.attacker);
    let mine = g.power_of(vg, false);
    let leader = g.vanguard(opp).filter(|v| Some(*v) != now && !g.cards[v].rest && !g.has_flag(*v, "no_attack"));
    // the drive checks of this attack or of one that follows
    if let Some(v) = now.filter(|u| g.zone_of(*u) == "VC").or(leader) {
        let (o, checks) = (odds(g, opp, me), g.drive_of(v).max(0) as usize);
        rest.triggers = (0..=checks).map(|k| chance(checks, k, o.trigger)).collect();
        rest.power = o.power;
    }
    let mut v = Vec::new();
    for u in g.units_in(opp, "front") {
        if Some(u) == now || u == target || g.cards[&u].rest || g.players[opp].mate == Some(u) || g.has_flag(u, "no_attack") { continue; }
        v.push(Later { need: attack_power(g, u, false) + 1 - mine, critical: attack_critical(g, u).max(0) as usize });
    }
    v.sort_by_key(|l| l.need);
    rest.attacks = v;
    rest
}

/// The shield it takes to live through the next turn of the other side, if it attacks with all
/// it has now and turns up a trigger; perfect guards stop the biggest attacks.
pub fn threat(g: &GameState, me: usize, perfect: usize) -> i64 {
    let opp = 1 - me;
    let Some(vg) = g.vanguard(me) else { return 0; };
    let (mine, left) = (g.power_of(vg, false), super::worth::limit(g, me).saturating_sub(g.players[me].damage.len()));
    let mut v: Vec<(i64, usize)> = g.units_in(opp, "front").into_iter().filter(|u| g.players[opp].mate != Some(*u)).map(|u| (attack_power(g, u, true) + 1 - mine, attack_critical(g, u).max(0) as usize)).collect();
    if let Some(m) = v.iter_mut().max() { m.0 += 10_000; }
    v.retain(|x| x.0 > 0 && x.1 > 0);
    v.sort();
    v.truncate(v.len() - perfect.min(v.len()));
    // the cheapest are stopped first, until what is left does not kill
    let mut coming: usize = v.iter().map(|x| x.1).sum();
    let mut shield = 0;
    for (need, critical) in v {
        if coming < left { break; }
        shield += (need + 4999) / 5000 * 5000;
        coming -= critical;
    }
    shield
}

impl Rest {
    /// What the rest of the turn will cost with this much shield left in hand.
    fn cost(&self, damage: usize, shield: i64, rate: f32, perfect: usize) -> f32 {
        if self.attacks.is_empty() { return damage_cost(self.limit, damage); }
        self.triggers.iter().enumerate().map(|(k, p)| {
            // the unit that profits most from the triggers is the one that hits hardest already
            let last = self.attacks.len() - 1;
            let mut v: Vec<Later> = self.attacks.iter().enumerate().map(|(i, l)| Later { need: l.need + if i == last { k as i64 * self.power } else { 0 }, ..*l }).filter(|l| l.need > 0).collect();
            v.sort_by_key(|l| l.need / l.critical.max(1) as i64);
            p * self.cost_of(&v, damage, shield, rate, perfect)
        }).sum()
    }
    fn cost_of(&self, later: &[Later], damage: usize, shield: i64, rate: f32, perfect: usize) -> f32 {
        let mut best = f32::MAX;
        for block in 0..=later.len() {
            // stop the ones that are cheapest to stop; perfect guards take the hardest of them
            let mut needs: Vec<i64> = later[..block].iter().map(|l| l.need).collect();
            needs.sort();
            let pg = perfect.min(needs.iter().filter(|n| **n > 15000).count());
            needs.truncate(needs.len() - pg);
            let sum: i64 = needs.iter().map(|n| (n + 4999) / 5000 * 5000).sum();
            if sum > shield { continue; }
            let taken: usize = later[block..].iter().map(|l| l.critical).sum();
            best = best.min(damage_cost(self.limit, damage + taken) + sum as f32 * rate + pg as f32 * taste().perfect);
        }
        best
    }
}

/// What a card does for the guard: the shield it adds (or power for the unit under attack), whether
/// the attack cannot hit any more then, and what that costs besides the card itself.
#[derive(Debug, Clone, Copy)]
struct Way { shield: i64, wall: bool, cost: f32 }

/// Adds what an ability does that goes off on (GC), for nothing or for its cost.
fn with(all: &mut Vec<Way>, look: &Look, g: &GameState, me: usize, src: u64, a: &AbilityDef) {
    let Some(v) = a.does.as_ref().filter(|_| !owes(a)) else { return };
    let (wall, more, rest) = look.defence(v);
    let on_top = |k: f32| move |w: &Way| Way { shield: w.shield + more, wall: w.wall || wall, cost: w.cost + k - rest };
    match &a.cost {
        None => for w in all.iter_mut() { *w = on_top(0.0)(w); },
        Some(k) => { let k = price(g, me, src, k); if wall || more > 0 || rest > k { all.extend(all.clone().iter().map(on_top(k))); } }
    }
}

/// Every way this card can guard: with its shield, with what [CONT]s add there, its own and those of
/// others, and with abilities that go off when it is put on (GC), for nothing or for a cost.
/// `helped`: something on the table gives shield to other cards.
fn ways(t: &Table, target: u64, o: &DecisionOption, helped: bool) -> Vec<Way> {
    let (g, me, u) = (t.g, t.me, o.card_uid.unwrap_or(0));
    let d = &g.cards[&u].def;
    let there = || d.abilities.iter().filter(|a| a.zones.iter().any(|z| z == "GC"));
    let mut all = vec![Way { shield: if o.kind == "intercept" { shown_shield(&o.label) } else { d.shield }, wall: false, cost: 0.0 }];
    if !helped && there().next().is_none() { return all; }
    // how many cards are in the hand counts without this one
    let few = g.players[me].hand.len() < 4;
    if helped || o.kind == "intercept" || there().any(|a| (few || a.kind == AbilityKind::Cont) && a.text.contains("hand")) { return on_a_copy(g, me, target, u, &o.kind); }
    let look = Look::new(t, u).to(Zone::GC).event(Some(u));
    for a in there() {
        if a.kind == AbilityKind::Cont {
            let ctx = AbilityCtx::readonly(g, u, EventData::default());
            if a.condition.as_ref().is_some_and(|f| !f(&ctx)) { continue; }
            all[0].shield += a.cont_self.as_ref().map_or(0, |m| m.shield) + a.cont_aura.as_ref().and_then(|f| f(&ctx, u)).map_or(0, |m| m.shield + m.base_shield.map_or(0, |b| b - d.shield));
        }
    }
    for a in there().filter(|a| goes_off(a, "placed") && look.open(a) && a.cost.as_ref().is_none_or(|k| g.can_pay(me, u, k))) { with(&mut all, &look, g, me, u, a); }
    all
}

/// The same, seen on a copy of the table, where the card is put there.
fn on_a_copy(g: &GameState, me: usize, target: u64, u: u64, how: &str) -> Vec<Way> {
    let mut h = g.fork();
    let strength = |h: &GameState| h.power_of(target, false) + h.guard_shield_for(target) - h.battle.as_ref().map_or(0, |b| h.power_of(b.attacker, false));
    let before = strength(&h);
    let told = h.to_guard(u, target, how);
    h.pending.clear();
    h.emit(told);
    let mut all = vec![Way { shield: strength(&h) - before, wall: false, cost: 0.0 }];
    let t = Table::new(&h, me);
    for p in h.pending.iter().filter(|p| p.player == me && p.unmet(&h).is_empty()) {
        if let Some((a, _)) = p.ability(&h) { with(&mut all, &Look::new(&t, p.card_uid).to(Zone::GC).event(Some(u)), &h, me, p.card_uid, a); }
    }
    all
}

/// Every sensible way to answer this attack, best first: `then` lists what is still to be put
/// down after the first card.
pub fn plans(g: &GameState, req: &DecisionRequest) -> Vec<Choice> {
    let me = req.player;
    let end = req.options.len() - 1;
    let pass = |score| Choice { pick: vec![end], score, ..Default::default() };
    let Some((a, target)) = Attack::now(g, me) else { return vec![pass(0.0)]; };
    // it does not hit, whatever the drive checks bring
    if a.hits(0) <= a.odds.over * a.checks as f32 { return vec![pass(0.0)]; }

    // `walls` make the attack miss, `others` do something else
    let (mut pieces, mut walls, mut others): (Vec<Piece>, Vec<(usize, f32)>, Vec<(usize, f32)>) = Default::default();
    let heals = req.options.iter().filter(|o| o.card_uid.is_some_and(|u| g.cards[&u].def.trigger == Some(TriggerType::Heal))).count();
    let me_now = &g.players[me];
    let helped = me_now.circles.values().chain(&me_now.mate).chain(&me_now.order).chain(&me_now.crest).any(|u| g.cards[u].def.abilities.iter().any(|a| (a.any || a.kind == AbilityKind::Cont) && a.text.contains("hield")));
    let t = Table::new(g, me);
    for (i, o) in req.options.iter().enumerate() {
        let Some(u) = o.card_uid else { continue };
        let c = &g.cards[&u];
        // what is given up with the card, how often such a thing can be done in one guard, and what it does
        let (worth, set, does) = match o.kind.as_str() {
            "guard" => (hand_worth(g, me, u), u, ways(&t, target, o, helped)),
            "intercept" => (unit_worth(g, u) * taste().intercept, u, ways(&t, target, o, helped)),
            // one Heal trigger is discarded for each
            "gguard" => (0.75 + if heals == 0 { 0.3 } else { 0.0 }, 0, ways(&t, target, o, helped)),
            "blitz" => {
                let Some(v) = c.def.order.as_ref().and_then(|o| o.does.as_ref()) else { continue };
                let (wall, shield, rest) = Look::new(&t, u).defence(v);
                (if c.zone == "hand" { hand_worth(g, me, u) } else { 0.1 }, u, vec![Way { shield, wall, cost: g.order_cost(me, u).map_or(0.0, |k| price(g, me, u, &k)) - rest }])
            }
            "act" => {
                let at = o.ai_idx.unwrap_or(0);
                let Some(a) = c.def.abilities.get(at).filter(|a| !owes(a) && g.act_uses.get(&(u, at)).is_none_or(|n| *n < 4)) else { continue };
                let Some(v) = a.does.as_ref() else { continue };
                let (wall, shield, rest) = Look::new(&t, u).defence(v);
                (0.0, 1, vec![Way { shield, wall, cost: a.cost.as_ref().map_or(0.0, |k| price(g, me, u, k)) - rest }])
            }
            _ => continue,
        };
        for w in does {
            let cost = worth + w.cost;
            if w.wall { walls.push((i, cost.max(0.05))); }
            else if w.shield > 0 { pieces.push(Piece { option: i, uid: u, set, shield: w.shield, cost: cost.max(0.05) }); }
            else if cost < -0.05 { others.push((i, -cost)); }
        }
    }
    walls.sort_by(|a, b| a.1.total_cmp(&b.1));
    // the best rate first; the ways of one card stay together
    let rate_of = |p: &Piece| p.cost / p.shield as f32;
    pieces.sort_by(|a, b| rate_of(a).total_cmp(&rate_of(b)));
    let first: Vec<u64> = pieces.iter().fold(vec![], |mut v, p| { if !v.contains(&p.set) { v.push(p.set); } v });
    pieces.sort_by_key(|p| first.iter().position(|s| *s == p.set));

    let damage = me_now.damage.len();
    let later = later(g, me, target);
    // shield that is there for the whole turn
    let lasting = |p: &Piece| matches!(req.options[p.option].kind.as_str(), "guard" | "intercept");
    let (all, worth) = pieces.chunk_by(|a, b| a.set == b.set).map(|v| v[0]).filter(|p| lasting(p)).fold((0, 0.0), |x, p| (x.0 + p.shield, x.1 + p.cost));
    let rate = if all > 0 { worth / all as f32 } else { 0.0 };
    let perfect = walls.iter().filter(|w| req.options[w.0].kind == "guard").count();
    // what follows when so much shield is gone and the attack hits with that chance
    let after = |used: i64, perfect: usize, p: f32| -> f32 {
        let left = (all - used).max(0);
        let stopped = later.cost(damage, left, rate, perfect);
        if p <= 0.0 { return stopped; }
        let hit = if a.vanguard {
            // a critical trigger among the checks adds to the damage
            let more = a.checks as f32 * a.odds.critical;
            let hurt = |n: usize| {
                let d = damage + a.critical + n;
                // whatever may still come: as long as the match is not lost, it can be won
                if d >= later.limit { damage_cost(later.limit, d) + NOW } else { later.cost(d, left, rate, perfect) }
            };
            (1.0 - more).max(0.0) * hurt(0) + more.min(1.0) * hurt(1)
        } else { stopped + unit_worth(g, target) };
        p * hit + (1.0 - p) * stopped
    };
    let on_hit = g.battle.as_ref().map_or(0.0, |b| taste().on_hit * super::brings::on_hit(g, b.attacker) * if a.vanguard { 1.0 } else { 0.5 });
    // "they must call two or more at the same time"
    let least = g.guard_least();
    let company = |from: &[usize]| -> Vec<Piece> {
        let n = least.saturating_sub(from.iter().filter(|i| req.options[**i].kind == "guard").count());
        if n == 0 || !from.iter().any(|i| req.options[*i].kind == "guard") { return vec![]; }
        let mut v: Vec<Piece> = req.options.iter().enumerate().filter(|(i, o)| o.kind == "guard" && !from.contains(i)).filter_map(|(i, o)| { let u = o.card_uid?; Some(Piece { option: i, uid: u, set: u, shield: g.cards[&u].def.shield, cost: hand_worth(g, me, u) }) }).collect();
        v.sort_by(|a, b| a.cost.total_cmp(&b.cost));
        v.truncate(n);
        v
    };

    let mut out = vec![pass(taste().let_go - after(0, perfect, a.hits(0)) - on_hit * a.hits(0))];
    let mut seen: Vec<Vec<usize>> = Vec::new();
    for k in 0..=a.checks {
        let need = a.need(k);
        if need == 0 { continue; }
        let Some((mut cost, used)) = cheapest(&pieces, need) else { break };
        let mut opts: Vec<Piece> = used.iter().map(|&i| pieces[i]).collect();
        if opts.is_empty() || seen.contains(&used) { continue; }
        let more = company(&opts.iter().map(|p| p.option).collect::<Vec<_>>());
        cost += more.iter().map(|p| p.cost).sum::<f32>();
        opts.extend(more);
        // what is no guardian goes first, then the biggest: if something changes, less is wasted
        opts.sort_by_key(|p| (lasting(p), -p.shield));
        let shield: i64 = opts.iter().map(|p| p.shield).sum();
        let p = a.hits(shield);
        out.push(Choice { pick: vec![opts[0].option], then: opts[1..].iter().map(|p| p.uid).collect(), score: -cost - after(opts.iter().filter(|p| lasting(p)).map(|p| p.shield).sum(), perfect, p) - on_hit * p, ..Default::default() });
        seen.push(used);
    }
    if let Some(&(i, cost)) = walls.first() {
        let more = company(&[i]);
        let own = usize::from(req.options[i].kind == "guard");
        out.push(Choice { pick: vec![i], then: more.iter().map(|p| p.uid).collect(), score: -cost - more.iter().map(|p| p.cost).sum::<f32>() - after(more.iter().map(|p| p.shield).sum(), perfect - own, 0.0), ..Default::default() });
    }
    // it does not help against the attack, but it is worth more than it costs
    let best = out.iter().map(|c| c.score).fold(f32::MIN, f32::max);
    out.extend(others.into_iter().map(|(i, w)| Choice { pick: vec![i], score: best + w, ..Default::default() }));
    out.sort_by(|x, y| y.score.total_cmp(&x.score));
    out
}

/// What it brings the player under attack if the defence gets so much stronger without a card from
/// the hand. None: the attack cannot hit any more.
pub fn help(g: &GameState, me: usize, more: Option<i64>) -> f32 {
    let Some((a, target)) = Attack::now(g, me) else { return 0.0; };
    let (d, most) = (g.players[me].damage.len(), super::worth::limit(g, me));
    let loss = if a.vanguard { damage_cost(most, d + a.critical) - damage_cost(most, d) + if d + a.critical >= most { NOW } else { 0.0 } } else { unit_worth(g, target) };
    // what the shield in hand costs: a card that guards and nothing else
    // (when the guard step is over, nothing more can be put down)
    let open = !matches!(g.phase.as_str(), "drive" | "damage" | "close");
    let (shield, cost) = g.players[me].hand.iter().filter(|u| open && g.cards[u].def.shield > 0 && !g.cards[u].def.sentinel).fold((0, 0.0), |x, u| (x.0 + g.cards[u].def.shield, x.1 + hand_worth(g, me, *u)));
    // the cheapest way to live with the attack: let it through, or guard as far as the hand allows
    let least = |more: i64| (0..=a.checks).map(|k| (a.need(k) - more).max(0)).filter(|n| *n <= shield).map(|n| (n + 4999) / 5000 * 5000)
        .map(|n| a.hits(more + n) * loss + if n > 0 { n as f32 * cost / shield as f32 } else { 0.0 }).fold(a.hits(more) * loss, f32::min);
    least(0) - more.map_or(0.0, least)
}

/// What it brings the player under attack if the attack does so much less damage.
pub fn softer(g: &GameState, me: usize, less: usize) -> f32 {
    let Some((a, _)) = Attack::now(g, me).filter(|x| x.0.vanguard) else { return 0.0; };
    let (d, most) = (g.players[me].damage.len(), super::worth::limit(g, me));
    let hurt = |n: usize| damage_cost(most, d + n) + if d + n >= most { NOW } else { 0.0 };
    (a.hits(0) * (hurt(a.critical) - hurt(a.critical.saturating_sub(less)))).min(help(g, me, None))
}

/// The number a player reads in "Intercept X (SHIELD 15000)".
fn shown_shield(label: &str) -> i64 {
    label.rsplit_once("SHIELD ").and_then(|x| x.1.trim_end_matches(')').parse().ok()).unwrap_or(0)
}

/// Steps of 5000 the current attack needs.
pub fn steps_now(g: &GameState, me: usize) -> i64 { Attack::now(g, me).map_or(0, |(a, _)| steps(a.power, a.defence)) }

/// Can drive checks still make the attack stronger?
pub fn more_to_come(g: &GameState, me: usize) -> bool { Attack::now(g, me).is_some_and(|(a, _)| a.hits(0) > a.odds.over * a.checks as f32) }
