//! Guarding. The bot works out what every way of guarding costs and what it leaves to chance:
//! how much shield stops the attack as it stands, how much more is needed if the drive checks
//! turn up one or two triggers, how likely that is, and what the rest of the turn will still ask.
use super::taste::taste;
use super::worth::{attack_critical, attack_power, damage_cost, hand_worth, odds, steps, unit_worth, Odds};
use super::Choice;
use crate::cards::TriggerType;
use crate::engine::protocol::DecisionRequest;
use crate::engine::state::GameState;

/// Losing right now is worse than losing later this turn, by more than any guard costs.
const NOW: f32 = 6.0;

/// An attack that may still come this turn.
#[derive(Debug, Clone, Copy)]
struct Later { need: i64, critical: usize }

/// What a card or unit can add to the guard.
#[derive(Debug, Clone, Copy)]
struct Piece { option: usize, uid: u64, shield: i64, cost: f32 }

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
        let zone = |u| g.zone_tag(u);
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

/// The cheapest pieces that give this much shield together.
fn cheapest(pieces: &[Piece], need: i64) -> Option<(f32, Vec<usize>)> {
    const UNIT: i64 = 1000;
    if need <= 0 { return Some((0.0, vec![])); }
    let cap = ((need + UNIT - 1) / UNIT) as usize;
    if cap > 400 { return None; }
    let crowd = taste().crowd;
    // best[s]: the least cost for s units of shield or more, and the pieces used (as bits)
    let mut best: Vec<(f32, u32)> = vec![(f32::MAX, 0); cap + 1];
    best[0] = (0.0, 0);
    for (i, p) in pieces.iter().enumerate().take(32) {
        let s = (p.shield / UNIT) as usize;
        for have in (0..=cap).rev() {
            if best[have].0 == f32::MAX { continue; }
            let to = (have + s).min(cap);
            // every further card is one less for later
            let c = best[have].0 + p.cost + if have > 0 { crowd } else { 0.0 };
            if to > have && c < best[to].0 { best[to] = (c, best[have].1 | 1 << i); }
        }
    }
    let (c, bits) = best[cap];
    (c < f32::MAX).then(|| (c, (0..pieces.len().min(32)).filter(|i| bits >> i & 1 == 1).collect()))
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
    if let Some(v) = now.filter(|u| g.zone_tag(*u) == "VC").or(leader) {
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

/// Every sensible way to answer this attack, best first: `then` lists what is still to be put
/// down after the first card.
pub fn plans(g: &GameState, req: &DecisionRequest) -> Vec<Choice> {
    let me = req.player;
    let end = req.options.len() - 1;
    let pass = |score| Choice { pick: vec![end], score, ..Default::default() };
    let Some((a, target)) = Attack::now(g, me) else { return vec![pass(0.0)]; };
    // it does not hit, whatever the drive checks bring
    if a.hits(0) <= a.odds.over * a.checks as f32 { return vec![pass(0.0)]; }

    let (mut pieces, mut sentinels, mut extra) = (Vec::new(), Vec::new(), Vec::new());
    let heals = req.options.iter().filter(|o| o.card_uid.is_some_and(|u| g.cards[&u].def.trigger == Some(TriggerType::Heal))).count();
    for (i, o) in req.options.iter().enumerate() {
        let Some(u) = o.card_uid else { continue };
        let d = &g.cards[&u].def;
        match o.kind.as_str() {
            "guard" if d.sentinel => sentinels.push((i, hand_worth(g, me, u))),
            "guard" => pieces.push(Piece { option: i, uid: u, shield: d.shield, cost: hand_worth(g, me, u) }),
            "intercept" => pieces.push(Piece { option: i, uid: u, shield: g.shield_of(u) + if o.label.contains("SHIELD") { shown_shield(&o.label).max(g.shield_of(u)) - g.shield_of(u) } else { 0 }, cost: unit_worth(g, u) * taste().intercept }),
            "gguard" => extra.push((i, d.shield.max(15000), 0.75)),
            "blitz" | "act" => extra.push((i, 0, 0.6)),
            _ => {}
        }
    }
    pieces.retain(|p| p.shield > 0);
    pieces.sort_by(|a, b| (a.cost / a.shield as f32).total_cmp(&(b.cost / b.shield as f32)));
    let least = |not: usize| pieces.iter().filter(|p| p.option != not && g.cards[&p.uid].zone == "hand").map(|p| p.cost).fold(f32::MAX, f32::min);

    let damage = g.players[me].damage.len();
    let later = later(g, me, target);
    let all: i64 = pieces.iter().map(|p| p.shield).sum();
    let rate = if all > 0 { pieces.iter().map(|p| p.cost).sum::<f32>() / all as f32 } else { 0.0 };
    // what follows when so much shield is gone and the attack hits with that chance
    let after = |used: i64, perfect: usize, p: f32| -> f32 {
        let left = all - used;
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

    let mut out = vec![pass(taste().let_go - after(0, sentinels.len(), a.hits(0)) - on_hit * a.hits(0))];
    let mut seen: Vec<Vec<usize>> = Vec::new();
    for k in 0..=a.checks {
        let need = a.need(k);
        if need == 0 { continue; }
        let Some((cost, used)) = cheapest(&pieces, need) else { break };
        let mut opts: Vec<Piece> = used.iter().map(|&i| pieces[i]).collect();
        if opts.is_empty() || seen.contains(&used) { continue; }
        // the biggest first: if something changes, less is wasted
        opts.sort_by_key(|p| -p.shield);
        let shield: i64 = opts.iter().map(|p| p.shield).sum();
        let p = a.hits(shield);
        out.push(Choice { pick: vec![opts[0].option], then: opts[1..].iter().map(|p| p.uid).collect(), score: -cost - after(shield, sentinels.len(), p) - on_hit * p, ..Default::default() });
        seen.push(used);
    }
    for (i, cost) in &sentinels {
        // most of them ask for another card
        let more = least(*i);
        out.push(Choice { pick: vec![*i], score: -cost - if more < f32::MAX && g.players[me].hand.len() > 2 { more } else { 0.0 } - after(0, sentinels.len() - 1, 0.0), ..Default::default() });
        break;
    }
    for (i, shield, cost) in extra {
        let cost = if req.options[i].kind == "gguard" && heals == 0 { cost + 0.3 } else { cost };
        let p = if shield > 0 { a.hits(shield) } else { a.hits(0) * 0.7 };
        out.push(Choice { pick: vec![i], score: -cost - after(0, sentinels.len(), p) - on_hit * p, ..Default::default() });
    }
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
    let (shield, cost) = g.players[me].hand.iter().filter(|u| g.cards[u].def.shield > 0 && !g.cards[u].def.sentinel).fold((0, 0.0), |x, u| (x.0 + g.cards[u].def.shield, x.1 + hand_worth(g, me, *u)));
    // the cheapest way to live with the attack: let it through, or guard as far as the hand allows
    let least = |more: i64| (0..=a.checks).map(|k| (a.need(k) - more).max(0)).filter(|n| *n <= shield).map(|n| (n + 4999) / 5000 * 5000)
        .map(|n| a.hits(more + n) * loss + if n > 0 { n as f32 * cost / shield as f32 } else { 0.0 }).fold(a.hits(more) * loss, f32::min);
    least(0) - more.map_or(0.0, least)
}

/// The number a player reads in "Intercept X (SHIELD 15000)".
fn shown_shield(label: &str) -> i64 {
    label.rsplit_once("SHIELD ").and_then(|x| x.1.trim_end_matches(')').parse().ok()).unwrap_or(0)
}

/// Steps of 5000 the current attack needs.
pub fn steps_now(g: &GameState, me: usize) -> i64 { Attack::now(g, me).map_or(0, |(a, _)| steps(a.power, a.defence)) }

/// Can drive checks still make the attack stronger?
pub fn more_to_come(g: &GameState, me: usize) -> bool { Attack::now(g, me).is_some_and(|(a, _)| a.hits(0) > a.odds.over * a.checks as f32) }
