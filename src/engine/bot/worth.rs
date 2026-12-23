//! What things are worth to the bot, counted in cards: 1.0 is an ordinary card in hand.
use super::brings::may;
use super::taste::taste;
use crate::cards::effects::{Act, Cond, CostAct, Dest, Env, ExtraCost, Step, Target, Zone};
use crate::cards::{AbilityDef, AbilityKind, CardType, Cost, TriggerType};
use crate::engine::state::{back_of, is_front_circle, GameState};

/// How much damage loses the game for this player.
pub fn limit(g: &GameState, p: usize) -> usize { g.side_number(p, "@lose_at").unwrap_or(6).max(6) as usize }

/// What it costs to be at so much damage. The first points hurt little and pay for Counter-Blasts,
/// the last one is the game.
pub fn damage_cost(limit: usize, damage: usize) -> f32 {
    let k = taste();
    match limit.saturating_sub(damage) { 0 => 16.0, 1 => k.left1, 2 => k.left2, 3 => k.left3, 4 => k.left4, 5 => k.left5, _ => 0.0 }
}

/// The same for the other side, which is glad about its Counter-Blasts too.
pub fn damage_done(limit: usize, damage: usize) -> f32 {
    let k = taste();
    match limit.saturating_sub(damage) { 0 => 16.0, 1 => k.hit1, 2 => k.hit2, 3 => k.hit3, 4 => k.hit4, 5 => k.hit5, _ => 0.0 }
}

pub fn vg_grade(g: &GameState, p: usize) -> i32 { g.vanguard(p).map(|u| g.grade_of(u)).unwrap_or(0) }

/// Can this card in hand still be ridden to good use?
fn ride_need(g: &GameState, p: usize, uid: u64) -> f32 {
    let (me, d) = (&g.players[p], &g.cards[&uid].def);
    if !d.is_unit() || d.card_type == CardType::G || d.pseudo.is_some() { return 0.0; }
    let vg = vg_grade(g, p);
    let more = me.hand.iter().filter(|&&u| u != uid && { let o = &g.cards[&u].def; o.is_unit() && o.grade == d.grade && o.trigger.is_none() && (o.name == d.name || !d.persona) }).count();
    let k = taste();
    let first = |x: f32| if more == 0 { x } else { x * k.ride_spare };
    if d.grade > vg && d.grade <= 3 && d.trigger.is_none() && !me.ridedeck.iter().any(|u| g.cards[u].def.grade == d.grade) {
        return first(if d.grade == vg + 1 { k.ride_next } else { k.ride_later });
    }
    // the next Persona Ride
    if d.persona && d.grade >= 3 {
        let name = g.vanguard(p).map(|u| g.cards[&u].def.name.clone()).unwrap_or_default();
        let coming = me.ridedeck.iter().any(|u| g.cards[u].def.name == d.name);
        if name == d.name || coming { return first(k.ride_again); }
    }
    0.0
}

/// A part of this ability is left to the player, and it asks something of the player. The bot does
/// not do such parts: it may miss out on something that way, but it must not get away with it.
pub fn owes(ab: &AbilityDef) -> bool {
    static DUTY: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    ab.manual_note.as_ref().is_some_and(|t| DUTY.get_or_init(|| regex::Regex::new(r"(?i)you cannot|cannot be used|cannot use|\bskip\b|\bloses?\b|discard|at the end of|drive-|(retire|bind|lock|delete|rest|return|put) (this (unit|card)|it|them|all of your|that unit|those units|your)\b|damage to (you|yourself)|your opponent (may|draws|chooses up|gets|puts)|until end of (this |the )?(fight|game)|cost").unwrap()).is_match(t))
}

/// A card in the hand of its player.
pub fn hand_worth(g: &GameState, p: usize, uid: u64) -> f32 {
    let Some(c) = g.cards.get(&uid) else { return 0.0; };
    let (d, me) = (&c.def, &g.players[p]);
    let (k, hurt) = (taste(), me.damage.len() as f32);
    let mut w = k.card + d.shield as f32 / 10000.0 * (k.shield + k.danger * hurt);
    if d.sentinel { w += k.sentinel + k.sentinel_danger * hurt; } else if d.trigger.is_some() { w += k.trigger; } else if d.shield <= 0 && d.is_unit() { w += k.blank; }
    if c.zone == "hand" {
        let n = me.hand.len() as f32;
        w += if n < 5.0 { k.few * (5.0 - n) / 5.0 } else { k.many * (n - 5.0).min(5.0) / 5.0 };
    }
    if d.is_order() {
        w += k.order;
    } else if d.trigger.is_none() && d.pseudo.is_none() {
        // a body to attack or boost with
        w += if d.grade <= vg_grade(g, p).max(1) + 1 { k.body + d.power as f32 / 10000.0 * k.body_power } else { 0.12 };
        w += d.abilities.len().min(3) as f32 * k.body_text;
    }
    if d.trigger == Some(TriggerType::Heal) && me.gzone.iter().any(|u| { let g = &g.cards[u]; g.def.gguardian && !g.face_up }) { w += k.heal; }
    if !me.gzone.is_empty() && d.grade >= 3 && d.card_type != CardType::G { w += k.stride; }
    w + ride_need(g, p, uid)
}

/// A unit on the table.
pub fn unit_worth(g: &GameState, uid: u64) -> f32 {
    let Some(c) = g.cards.get(&uid) else { return 0.0; };
    let power = g.power_of(uid, true).min(40000) as f32;
    let front = c.circle.as_deref().is_some_and(is_front_circle);
    let lasting = c.def.abilities.iter().filter(|a| a.kind != AbilityKind::Auto || !a.on.as_deref().is_some_and(|o| o == "placed")).count();
    let k = taste();
    let mut w = k.unit + power / 10000.0 * if front { k.unit_front } else { k.unit_back } + lasting.min(3) as f32 * k.unit_text;
    if front && g.critical_of(uid) > 1 { w += k.unit_critical; }
    if c.def.pseudo.is_some() { w -= 0.15; }
    if c.circle.as_deref() == Some("VC") { w += 3.0; }
    w
}

/// Does this ability go off when its own unit does that: "attack", "boost", "hit"?
pub fn goes_off(a: &AbilityDef, what: &str) -> bool { !a.any && a.on.as_deref().is_some_and(|o| o.split('|').any(|n| n == what)) }

/// Power and critical an attack gets from abilities of this unit that go off when it attacks, or
/// boosts, and ask for nothing. A card in hand is seen as the rear-guard it would be.
pub fn surge(g: &GameState, uid: u64, boosting: bool) -> (i64, i32) {
    let Some(c) = g.cards.get(&uid) else { return (0, 0); };
    let what = if boosting { "boost" } else { "attack" };
    c.def.abilities.iter().enumerate().filter(|(i, a)| a.cost.is_none() && goes_off(a, what) && !(a.once && c.used.contains(i)))
        .fold((0, 0), |sum, (_, a)| { let x = adds(g, uid, a); (sum.0 + x.0, sum.1 + x.1) })
}

/// The part of that which comes from one of these abilities.
pub fn adds(g: &GameState, uid: u64, a: &AbilityDef) -> (i64, i32) {
    let (Some(c), Some(steps)) = (g.cards.get(&uid), a.does.as_ref()) else { return (0, 0); };
    let on = if c.circle.as_deref() == Some("VC") { "VC" } else { "RC" };
    if !a.zones.is_empty() && !a.zones.iter().any(|z| z == "field" || z == on) { return (0, 0); }
    // as it will be when the unit attacks
    let holds = |k: &Cond| match k {
        Cond::MyTurn => true,
        Cond::OppTurn => false,
        Cond::BattleNo { n, or_more } => g.turn_player != c.owner || g.phase != "battle" || if *or_more { g.battles + 1 >= *n } else { g.battles + 1 == *n },
        Cond::SelfBoosted => booster_of(g, uid, true).is_some(),
        _ => may(g, c.owner, uid, Zone::RC, k),
    };
    if !a.needs.iter().all(holds) { return (0, 0); }
    fn walk(g: &GameState, me: usize, uid: u64, steps: &[Step], holds: &dyn Fn(&Cond) -> bool) -> (i64, i32) {
        steps.iter().map(|s| match s {
            Step::Do(Target::This | Target::Host | Target::Boosted | Target::Attacker | Target::EventCard, Act::Stats { mods, per, .. }) => {
                let n = per.as_ref().map_or(1, |p| if p.of_env() { 1 } else { p.value(g, me, uid, &Env::default()) });
                (mods.power * n, mods.critical * n as i32)
            }
            Step::If(c, v) if c.iter().all(holds) => walk(g, me, uid, v, holds),
            Step::May(_, v) | Step::Mute(_, v) | Step::Apart(v) => walk(g, me, uid, v, holds),
            Step::Also(s) => walk(g, me, uid, std::slice::from_ref(s), holds),
            _ => (0, 0),
        }).fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1))
    }
    walk(g, c.owner, uid, steps, &holds)
}

/// Power this unit attacks with, its own abilities and a booster behind it included: one that
/// stands now, or any if this is about a later turn.
pub fn attack_power(g: &GameState, uid: u64, later: bool) -> i64 {
    let Some(c) = g.cards.get(&uid) else { return 0; };
    let mut p = g.power_of(uid, true) + surge(g, uid, false).0;
    if c.circle.as_deref() == Some("VC") { if let Some(m) = g.players[c.owner].mate { p += g.power_of(m, true); } }
    p + booster_of(g, uid, later).map_or(0, |b| g.power_of(b, true) + surge(g, b, true).0)
}
/// And its critical.
pub fn attack_critical(g: &GameState, uid: u64) -> i32 { g.critical_of(uid) + surge(g, uid, false).1 }

/// The unit that can boost this one.
pub fn booster_of(g: &GameState, uid: u64, later: bool) -> Option<u64> {
    let c = g.cards.get(&uid)?;
    let b = *g.players[c.owner].circles.get(back_of(c.circle.as_deref()?)?)?;
    ((later || !g.cards[&b].rest) && g.has_boost(b) && !g.has_flag(uid, "no_boost")).then_some(b)
}

/// How many 5000s of shield stop an attack; 0 if it does not hit anyway.
pub fn steps(power: i64, against: i64) -> i64 { if power < against { 0 } else { (power - against) / 5000 + 1 } }

/// What stopping such an attack costs the other side in cards.
pub fn guard_cost(steps: i64) -> f32 {
    let k = taste();
    match steps { i64::MIN..=0 => 0.0, 1 => k.stop1, 2 => k.stop2, 3 => k.stop3, 4 => k.stop4, 5 => k.stop5, 6 => k.stop6, _ => k.stop7 }
}

/// What the other side's cards still hide, from where `me` sits: the odds of one check.
#[derive(Debug, Clone, Copy, Default)]
pub struct Odds { pub trigger: f32, pub power: i64, pub critical: f32, pub over: f32 }

/// Odds of a card from the top of this player's deck. The other player does not know which of
/// the unseen cards are in the hand.
pub fn odds(g: &GameState, owner: usize, me: usize) -> Odds {
    let p = &g.players[owner];
    let (mut n, mut t, mut crit, mut over, mut sum) = (0, 0, 0, 0, 0i64);
    let hidden = p.hand.iter().filter(|u| owner != me && !g.cards[u].shown);
    for u in p.deck.iter().chain(hidden) {
        n += 1;
        let d = &g.cards[u].def;
        match d.trigger {
            Some(TriggerType::Over) => over += 1,
            Some(k) => { t += 1; sum += d.trigger_power; if k == TriggerType::Crit { crit += 1; } }
            None => {}
        }
    }
    let of = |k: i32| if n == 0 { 0.0 } else { k as f32 / n as f32 };
    Odds { trigger: of(t), power: if t == 0 { 0 } else { (sum / t as i64 + 2500) / 5000 * 5000 }, critical: of(crit), over: of(over) }
}

/// What paying costs, in cards.
pub fn price(g: &GameState, p: usize, src: u64, cost: &Cost) -> f32 {
    if !cost.or.is_empty() {
        let mut first = cost.clone();
        let mut ways = std::mem::take(&mut first.or);
        ways.push(first);
        return ways.iter().filter(|w| g.can_pay(p, src, w)).map(|w| price(g, p, src, w)).fold(f32::MAX, f32::min).min(3.0);
    }
    let me = &g.players[p];
    let k = taste();
    let mut w = cost.cb as f32 * k.cb + cost.sb as f32 * k.sb + cost.eb as f32 * k.eb + cost.gauge as f32 * k.cb;
    let least = |mut v: Vec<f32>, n: usize| { v.sort_by(f32::total_cmp); v.iter().take(n).sum::<f32>() };
    if cost.discard > 0 { w += least(me.hand.iter().filter(|u| **u != src).map(|&u| hand_worth(g, p, u)).collect(), cost.discard); }
    if cost.retire > 0 { w += least(g.units_in(p, "RC").into_iter().filter(|u| *u != src || cost.may_retire_self()).map(|u| unit_worth(g, u)).collect(), cost.retire); }
    if cost.rest { w += if g.zone_tag(src) == "RC" && g.turn > 1 { k.rest } else { 0.1 }; }
    if cost.soul_self || cost.retire_self { w += if g.zone_tag(src) == "RC" { unit_worth(g, src) } else { 0.4 }; }
    w + cost.extra.iter().map(|e| extra(g, p, src, e)).sum::<f32>()
}

/// The costs that are not blasts.
fn extra(g: &GameState, p: usize, src: u64, cost: &ExtraCost) -> f32 {
    let (me, k) = (&g.players[p], taste());
    let least = |mut v: Vec<f32>, n: usize| { v.sort_by(f32::total_cmp); v.iter().take(n).sum::<f32>() };
    // so many cards of a zone, for good
    let gone = |z: Zone, n: usize| match z {
        Zone::Hand => least(me.hand.iter().filter(|u| **u != src).map(|&u| hand_worth(g, p, u)).collect(), n),
        Zone::RC | Zone::Field => least(g.units_in(p, "RC").into_iter().map(|u| unit_worth(g, u)).collect(), n),
        Zone::Damage => k.cb * n as f32,
        Zone::Soul => k.sb * n as f32,
        Zone::GZone | Zone::RideDeck => 0.15 * n as f32,
        _ => 0.04 * n as f32,
    };
    let any = |z: &[Zone], n: usize| z.iter().map(|z| gone(*z, n)).fold(f32::MAX, f32::min).min(4.0);
    let own = || match g.cards.get(&src).map(|c| c.zone.as_str()) { Some("field") if g.zone_tag(src) != "VC" => unit_worth(g, src), Some("hand") => hand_worth(g, p, src), _ => 0.1 };
    match cost {
        // only shown
        ExtraCost::Move { to: Dest::Reveal, .. } | ExtraCost::Many { act: CostAct::To(Dest::Reveal) | CostAct::Show(_) | CostAct::ShowIn, .. } | ExtraCost::All { act: CostAct::To(Dest::Reveal), .. } => 0.03,
        ExtraCost::Move { from, n, .. } => gone(*from, *n),
        ExtraCost::Many { min, act: CostAct::Rest, .. } => 0.3 * *min as f32,
        ExtraCost::Many { act: CostAct::Call | CostAct::FlipUp, .. } => 0.1,
        ExtraCost::Many { from, min, .. } => any(from, *min),
        ExtraCost::GradeSum { from, .. } => any(from, 1),
        ExtraCost::All { from, some, .. } => if *some { any(from, 1) } else { 0.1 },
        ExtraCost::SelfTo(_) | ExtraCost::SelfIn | ExtraCost::SelfLock => own(),
        ExtraCost::Mill(_) | ExtraCost::BindTop(_) => 0.05,
        ExtraCost::Either(v) => v.iter().map(|e| extra(g, p, src, e)).fold(f32::MAX, f32::min).min(4.0),
        ExtraCost::DiscardPerRear => gone(Zone::Hand, g.units_in(1 - p, "RC").len()),
    }
}

/// A guess at what a text does for the player who uses it, for effects without steps to read.
pub fn promise(text: &str) -> f32 {
    let t = text.to_lowercase();
    // what comes after the cost
    let t = t.rsplit_once("[cost]").map_or(t.as_str(), |x| x.1);
    let has = |s: &str| t.contains(s);
    let (mut w, k) = (0.0f32, taste());
    if has("draw two") || has("draw 2") { w += k.draw * 1.9; } else if has("draw") { w += k.draw; }
    if has("to your hand") || has("into your hand") || has("into hand") || has("add it to hand") { w += k.fetch; }
    if has("opponent") && (has("retire") || has("bind it") || has("lock") || has("bottom of the") || has("into the soul")) { w += k.remove; }
    if has("[stand]") || has("stand this unit") || has("stand it") { w += k.stand; }
    if has("critical] +1") || has("critical+1") || has("critical]+1") { w += k.critical; }
    if has("drive +1") || has("drive] +1") || has("drive]+1") { w += k.drive; }
    if has("power") && has("+") { w += if has("+10000") || has("+15000") || has("+20000") { k.power * 1.25 } else { k.power * 0.75 }; }
    if has("call") && !has("cannot call") && !has("called to (gc)") { w += k.call; }
    if has("cannot be hit") { w += k.wall; }
    if has("(gc)") && has("cannot") { w += k.hard_to_guard; }
    if has("counter-charge") { w += k.charge; }
    if has("soul-charge") || has("energy-charge") { w += k.soul; }
    if has("heal") { w += 1.0; }
    if has("shield") { w += 0.3; }
    if w == 0.0 { k.nothing_known } else { w.min(2.6) }
}
