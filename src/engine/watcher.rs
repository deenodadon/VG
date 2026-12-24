//! The effect watcher. It runs with every game: each time the board changes it
//! reads the whole board and works out, for every ability of every card, whether
//! it can be used right now, and if not, what is missing.
//!
//! `check` is the only place that decides this. The engine asks it before it
//! offers or starts any ability, and the "Effects" panel shows its answers, so
//! what a player sees and what the game allows cannot differ.
use crate::cards::effects::{CardFilter, Cmp, Cond, Env, ExtraCost, Side, Zone};
use crate::cards::{AbilityDef, AbilityKind, Cost, OrderSubtype};
use crate::engine::ctx::AbilityCtx;
use crate::engine::state::{EventData, GameState, PendingAbility};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum WatchState {
    /// can be used this moment
    Ready,
    /// conditions and cost are met; it starts by itself at its timing
    Armed,
    /// a continuous effect that is applying now
    Active,
    /// something is missing (see `reasons`)
    Blocked,
    /// already used this turn
    Used,
    /// the game cannot read this text: use the Manual panel
    Manual,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EffectWatch {
    pub uid: u64,
    /// which ability of the card; None for playing an order or unread text
    pub ability: Option<usize>,
    pub owner: usize,
    pub name: String,
    pub zone: String,
    pub kind: AbilityKind,
    pub state: WatchState,
    /// "When this unit attacks", or when a manual activation is possible
    pub timing: String,
    pub text: String,
    /// what is missing right now
    pub reasons: Vec<String>,
    /// the game starts it and pays for it, but this part is left to the player
    pub by_hand: Option<String>,
}

fn who(s: Side) -> &'static str { if s == Side::Me { "you" } else { "your opponent" } }

fn a(what: &str) -> String { format!("{} {}", if what.starts_with(['a', 'e', 'i', 'o', 'u']) { "an" } else { "a" }, what) }

fn grade_text(g: &GameState, p: usize) -> String {
    g.vanguard(p).map(|u| format!("grade {}", g.grade_of(u))).unwrap_or_else(|| "none".into())
}

/// Say what a condition asks for, with the current value.
pub fn explain(c: &Cond, g: &GameState, me: usize, src: u64) -> String {
    let opp = 1 - me;
    match c {
        Cond::MyTurn => "only during your turn".into(),
        Cond::OppTurn => "only during your opponent's turn".into(),
        Cond::LimitBreak(n) => format!("Limit Break {}: needs {} damage (you have {})", n, n, g.players[me].damage.len()),
        Cond::GenerationBreak(n) => format!("Generation Break {}: needs {} face-up G unit(s) (you have {})", n, n, g.gb_count(me)),
        Cond::Count { who: w, zone, filter, cmp, n } => {
            let p = if *w == Side::Me { me } else { opp };
            let filter = match filter.any_of.as_slice() { [only] if filter.describe() == only.describe() => only, _ => filter };
            if *zone == Zone::VC {
                let never = if matches!((cmp, n), (Cmp::Eq | Cmp::Le, 0)) { "not " } else { "" };
                let need = match (filter.grade_min, filter.grade_max) {
                    (Some(a), Some(b)) if a == b => format!("grade {}", a),
                    (Some(a), _) => format!("grade {} or greater", a),
                    (_, Some(b)) => format!("grade {} or less", b),
                    _ => "present".into(),
                };
                let whose = if *w == Side::Me { "your" } else { "your opponent's" };
                if *filter == (CardFilter { grade_min: filter.grade_min, grade_max: filter.grade_max, ..Default::default() }) { return format!("{} vanguard must {}be {} (now {})", whose, never, need, grade_text(g, p)); }
                let d = filter.describe();
                return format!("{} must {}have {}", who(*w), never, a(&if d.contains("card") { d.replacen("card", "vanguard", 1) } else { d + " as vanguard" }));
            }
            let have = crate::cards::effects::count_of(g, p, *zone, filter, src);
            let place = match zone {
                Zone::VC => "as vanguard".to_string(),
                Zone::RC => "as rear-guard".to_string(),
                Zone::Field => "on the field".to_string(),
                z => format!("in {}", z.label().replace("your", if *w == Side::Me { "your" } else { "their" })),
            };
            let amount = match cmp {
                Cmp::Ge => format!("{} or more", n),
                Cmp::Le => format!("{} or fewer", n),
                Cmp::Eq if *n == 0 => "no".into(),
                Cmp::Eq => format!("exactly {}", n),
            };
            format!("{} must have {} {} {} (now {})", who(*w), amount, filter.described(*n > 1), place, have)
        }
        Cond::MoreRearsThanOpp => format!("you need more rear-guards than your opponent ({} vs {})", g.units_in(me, "RC").len(), g.units_in(opp, "RC").len()),
        Cond::Energy(n) => format!("needs {} energy (you have {})", n, g.players[me].energy),
        Cond::Num { per, cmp, n } => format!("needs {} {} (now {})", match cmp { Cmp::Ge => "at least", Cmp::Le => "at most", Cmp::Eq => "exactly" }, n, per.value(g, me, src, &Env::default())),
        Cond::Nums { a, b, .. } => format!("compares two amounts (now {} and {})", a.value(g, me, src, &Env::default()), b.value(g, me, src, &Env::default())),
        Cond::Status(s) => format!("only while you are in {}", s),
        Cond::World(w) => format!("your World must be {}", w.join(" or ")),
        Cond::Marks { name, n } => format!("needs {} {} marker(s) (you have {})", n, name, g.marks_total(me, name)),
        Cond::BattleReveal { filter, n } => format!("the drive check must reveal {} {}", n, filter.described(*n > 1)),
        Cond::MarkColumn(m) => format!("your {} marker must be in this unit's column", m),
        Cond::ChosenBy(f) => format!("this unit must have been chosen by the ability of your {} this turn", f.describe()),
        Cond::BigSoulBlast(f) => format!("your {} must have soul-blasted 4 or more at once this turn", f.describe()),
        Cond::OnExtra => "this unit must be on an additional (RC)".into(),
        Cond::Past { q, cmp: Cmp::Eq, n: 0 } => format!("ruled out by something earlier this {} ({})", if q.battle { "battle" } else { "turn" }, match q.what { "put" => "a card that moved", w => w }),
        Cond::Past { q, n, .. } => format!("it depends on what happened this turn ({} of {} so far)", q.count(g, me, src), n),
        Cond::AttackedIs { who, filter } => {
            let mine = *who == Side::Me;
            let unit = if filter.circle.as_deref() == Some("VC") { "vanguard" } else { "unit" };
            match filter.describe().as_str() {
                _ if filter.is_self => "only while this unit is being attacked".into(),
                "other card" => format!("only while another {} of yours is being attacked", unit),
                "card" => format!("only while {} {} is being attacked", if mine { "your" } else { "your opponent's" }, unit),
                what => format!("the attacked unit must be {}", a(&what.replacen("card", unit, 1))),
            }
        }
        Cond::EvSelf => "it must happen to this card".into(),
        Cond::SelfPlaced { .. } => "depends on how this unit was placed this turn".into(),
        Cond::EvHost => "depends on the unit armed with it".into(),
        Cond::EvTo(_) => "depends on where the card goes".into(),
        Cond::TurnCards { verb, n, .. } => format!("needs {} card(s) {} this turn", n, verb),
        Cond::AttackerIs { .. } => "depends on the attacking unit".into(),
        Cond::AllAre { filter, zone } => format!("all cards in {} must be: {}", zone.label(), filter.describe()),
        Cond::Not(c) => format!("not while: {}", explain(c, g, me, src)),
        Cond::SelfBoosted => "this unit must be boosted".into(),
        Cond::InBattle { boosting } => format!("only during the battle this unit {}", if *boosting { "boosts" } else { "attacks" }),
        Cond::BattleNo { n, or_more } => format!("must be battle number {}{} this turn (now {})", n, if *or_more { " or later" } else { "" }, g.battles),
        Cond::AutoFirst => "the AUTO ability of a card with this name already resolved this turn".into(),
        Cond::Declared => "only if it is what was declared".into(),
        Cond::Alchemagic => "only as part of an Alchemagic".into(),
        Cond::PersonaThisFight => "you must have persona rode this fight".into(),
        Cond::NoGift => "you already got an Imaginary Gift this fight".into(),
        Cond::AttackerCrit { n, .. } => format!("needs an attacking unit with critical {} or greater", n),
        Cond::EnergyPaid { n, .. } => format!("needs an Energy-Blast of {} paid this turn", n),
        Cond::AttackHit(b) => format!("only if the attack {}", if *b { "hit" } else { "did not hit" }),
        Cond::SelfPower(n) => format!("this unit needs {} power (now {})", n, g.power_of(src, false)),
        Cond::VgPower(n) => format!("your vanguard needs {} power (now {})", n, g.vanguard(me).map(|v| g.power_of(v, false)).unwrap_or(0)),
        Cond::Versus { zone, cmp } => {
            let f = Default::default();
            let (a, b) = (crate::cards::effects::list(g, me, *zone, &f, src).len(), crate::cards::effects::list(g, opp, *zone, &f, src).len());
            let what = match zone { Zone::RC => "rear-guards", Zone::Damage => "damage", Zone::Hand => "cards in hand", _ => "cards" };
            let word = match cmp { crate::cards::effects::Versus::More => "more", crate::cards::effects::Versus::MoreEq => "as many or more", crate::cards::effects::Versus::Less => "fewer", crate::cards::effects::Versus::LessEq => "as many or fewer", crate::cards::effects::Versus::Same => "the same number of" };
            format!("you need {} {} than your opponent ({} vs {})", word, what, a, b)
        }
        Cond::RodeGrade3(b) => format!("only if you {} a grade 3 or greater unit", if *b { "have ridden" } else { "have not ridden" }),
        Cond::TurnDid(w, b) => format!("only if there {} \"{}\" for you this turn", if *b { "was" } else { "was no" }, w),
        Cond::All(v) => v.iter().filter(|c| !c.holds(g, me, src, &EventData::default(), &Env::default())).map(|c| explain(c, g, me, src)).collect::<Vec<_>>().join("; "),
        Cond::VgGrade(_) => format!("depends on both vanguards' grades (yours {}, theirs {})", grade_text(g, me), grade_text(g, opp)),
        Cond::SelfOn(_) => "this card is not on the right circle".into(),
        Cond::AttackerTimes(n) => format!("the attacking unit must have attacked {} or more times this turn", n),
        Cond::PlacedBy(_) | Cond::RodeFrom(_) => "depends on how this unit was placed this turn".into(),
        Cond::UsedDivine => "you must have used a Divine Skill this fight".into(),
        Cond::GotTicket(t) => format!("a card with this name must have given you a {} ticket this fight", t),
        Cond::SelfMatches(f) => match (f.front, f.rest) {
            _ if f.face_up.is_some() => format!("this card must be face {}", if f.face_up == Some(true) { "up" } else { "down" }),
            _ if !f.states.is_empty() => format!("this unit must be: {}", f.states.join(", ")),
            _ if f.marker.is_some() => format!("this unit's circle needs a {} marker", f.marker.as_deref().filter(|m| *m != "*").unwrap_or("")),
            _ if f.circle.as_deref().is_some_and(|c| c.len() == 2 && !matches!(c, "VC" | "RC" | "GC")) => format!("this unit must be on {}", crate::engine::state::circle_name(f.circle.as_deref().unwrap_or(""))),
            (Some(true), _) => "this unit must be in the front row".into(),
            (Some(false), _) => "this unit must be in the back row".into(),
            (_, Some(true)) => "this unit must be resting".into(),
            (_, Some(false)) => "this unit must be standing".into(),
            _ => "something about this unit itself does not fit yet".into(),
        },
        Cond::SelfLegion => "this unit must be in Legion".into(),
        Cond::CanLegion => g.can_legion(me, src).join("; "),
        Cond::VgLegion(s) => format!("{} vanguard must be in Legion", if *s == Side::Me { "your" } else { "your opponent's" }),
        Cond::PersonaRode => "you must have persona rode this turn".into(),
        Cond::Rode(true) => "you must have ridden this turn".into(),
        Cond::Rode(false) => "only if you did not ride this turn".into(),
        Cond::Strode => "you must have strode this turn".into(),
        Cond::PlayedOrder(true) => "you must have played an order this turn".into(),
        Cond::PlayedOrder(false) => "only if you have not played an order this turn".into(),
        Cond::RowUnique => "every other rear-guard in its row must have another card name".into(),
        Cond::WentSecond => "only if you went second".into(),
        Cond::Phase(p, yes) => format!("only {} the {} phase", if *yes { "during" } else { "outside" }, p),
        // "Back Row (RC)/Hand": it only stands in the way of a card on the field
        Cond::Any(v) if matches!(v.as_slice(), [Cond::Not(on), Cond::SelfMatches(_)] if matches!(**on, Cond::SelfOn(_))) => explain(&v[1], g, me, src),
        Cond::Any(v) => v.iter().map(|c| explain(c, g, me, src)).collect::<Vec<_>>().join(", or "),
        _ => "its timing has not come up".into(),
    }
}

/// Every part of a cost the player cannot pay right now. Rules 11.7: a cost is
/// paid all at once, so if any part is short the ability cannot be used.
pub fn missing_cost(g: &GameState, me: usize, src: u64, cost: &Cost) -> Vec<String> {
    if !cost.or.is_empty() {
        let mut first = cost.clone();
        let ways = std::mem::take(&mut first.or);
        let main = missing_cost(g, me, src, &first);
        if main.is_empty() || ways.iter().any(|w| missing_cost(g, me, src, w).is_empty()) { return Vec::new(); }
        let others: Vec<String> = ways.iter().map(|w| w.display_text()).collect();
        return vec![format!("{} (or {})", main.join("; "), others.join(" or "))];
    }
    let p = &g.players[me];
    let mut out = Vec::new();
    for c in &cost.when { if !c.holds(g, me, src, &Default::default(), &Default::default()) { out.push(explain(c, g, me, src)); } }
    let mut need = |label: String, want: usize, have: usize, what: &str| {
        if have < want { out.push(format!("{}: needs {} {} (you have {})", label, want, what, have)); }
    };
    let face_up = p.damage.iter().filter(|&&u| g.cards.get(&u).is_some_and(|c| c.face_up)).count();
    need(format!("Counter-Blast {}", cost.cb), cost.cb, face_up, "face-up damage");
    need(format!("Soul-Blast {}", cost.sb), cost.sb, p.soul.iter().filter(|&&u| u != src).map(|&u| g.worth(u, "blast", src)).sum(), "card(s) in soul");
    need(format!("Pay {} gauge", cost.gauge), cost.gauge, p.gauge.len(), "gauge");
    need(format!("Energy-Blast {}", cost.eb), cost.eb, p.energy, "energy");
    let from = |z: Zone| cost.extra.iter().map(|e| match e { ExtraCost::Move { from, n, .. } if *from == z => *n, _ => 0 }).sum::<usize>();
    let hand = p.hand.iter().filter(|&&u| u != src).map(|&u| g.worth(u, "discard", src)).sum();
    need("Discard".into(), cost.discard + from(Zone::Hand), hand, "other card(s) in hand");
    let own = cost.may_retire_self();
    let rears = g.units_in(me, "RC").into_iter().filter(|&u| u != src || own).map(|u| g.worth(u, "retire", src)).sum();
    need("Retire".into(), cost.retire, rears, if own { "rear-guard(s)" } else { "other rear-guard(s)" });
    if cost.sb > 0 && from(Zone::Soul) > 0 { need("Soul".into(), cost.sb + from(Zone::Soul), p.soul.len(), "card(s) in soul"); }
    for e in &cost.extra {
        if !e.payable(g, me, src) { out.push(format!("cannot pay: {}", e.describe())); }
    }
    // "discard a card & reveal a critical trigger from your hand": one card does not pay for both
    let rears = || g.units_in(me, "RC").into_iter().filter(|&u| u != src || own).collect::<Vec<u64>>();
    for (n, how, cards) in [(cost.discard, "discard", p.hand.clone()), (cost.sb, "blast", p.soul.clone()), (cost.retire, "retire", if cost.retire > 0 { rears() } else { Vec::new() })] {
        if n == 0 || cost.extra.is_empty() || !out.is_empty() { continue; }
        let cards: Vec<u64> = cards.into_iter().filter(|&u| u != src || how == "retire").collect();
        for e in &cost.extra {
            let (m, others) = e.takes(g, me, src);
            let (both, only): (Vec<u64>, Vec<u64>) = others.into_iter().partition(|u| cards.contains(u));
            let mut taken: Vec<usize> = both.iter().map(|&u| g.worth(u, how, src)).collect();
            taken.sort_unstable();
            let left = cards.iter().map(|&u| g.worth(u, how, src)).sum::<usize>() - taken.iter().take(m.saturating_sub(only.len())).sum::<usize>();
            if left < n { out.push(format!("one card cannot pay for both: {} and {}", if how == "blast" { "Soul-Blast" } else { how }, e.describe())); }
        }
    }
    // a card pays with itself where its ability works: "(Hand):[COST][put this card into soul]",
    // "Order Zone:[COST][[Rest] this card]"
    let at = g.zone_of(src);
    let on_field = g.cards.get(&src).is_some_and(|c| c.zone == "field");
    let works_here = on_field || g.cards.get(&src).is_some_and(|c| c.def.abilities.iter().any(|a| a.zones.iter().any(|z| z == at) && a.cost.as_ref().is_some_and(|k| k.soul_self)));
    // "You cannot [Rest] any Magicks in your order zone other than by the ability of a unit with "Magick Caster" in its card name"
    if cost.rest && at == "order" && g.players[me].fight_used.contains("turn:no_magick") && g.cards[&src].def.race.contains("Magick") { out.push("no other Magick can be rested this turn".into()); }
    if cost.rest && !((on_field || at == "order") && !g.cards[&src].rest) { out.push(format!("this {} must be standing to rest it", if at == "order" { "card" } else { "unit" })); }
    if cost.soul_self && !works_here || cost.retire_self && !on_field { out.push("this unit is no longer on the field".into()); }
    out
}

/// One Divine Skill and one Unique Skill per player per fight, whichever card it is on
/// (12.3.3, 12.3.4); [1/Fight] counts per card.
pub fn limit_key(ab: &AbilityDef, uid: u64) -> Option<String> {
    ab.limit.map(|l| if matches!(l, "divine" | "unique") { l.to_string() } else if l == "homare" { "turn:homare".into() } else if l == "name" { format!("turn:{}", ab.text) } else { format!("{}:{}", uid, ab.text) })
}

/// Why this ordinary ACT cannot be activated now; empty means it can.
/// Pending automatic abilities use `check_ability` with their stored event.
pub fn check(g: &GameState, me: usize, uid: u64, ai: usize, ev: &EventData) -> Vec<String> {
    let Some(c) = g.cards.get(&uid) else { return vec!["the card is gone".into()]; };
    let Some(ab) = c.def.abilities.get(ai) else { return vec!["no such ability".into()]; };
    if ab.kind != AbilityKind::Act { return vec!["only ACT abilities can be activated directly".into()]; }
    let mut out = check_ability(g, me, uid, ab, Some(ai), ev);
    out.extend(act_source(g, me, uid, ab));
    if !timing_open(g, me, &ab.timing) {
        out.push("its activation timing is not open".into());
    }
    out
}

/// The source of an ACT must be usable even if another effect waives its cost
/// or grants permission to activate it outside the normal phase.
fn act_source(g: &GameState, me: usize, uid: u64, ab: &AbilityDef) -> Vec<String> {
    let mut out = Vec::new();
    if !g.ability_zone_ok(uid, ab) { out.push("this card is not in the ability's zone".into()); }
    if g.master(uid) != me { out.push("this is not your ability to use".into()); }
    if g.cards[&uid].flags.contains("deleted") { out.push("this unit is deleted".into()); }
    out
}

/// `check` for an ability that may no longer be on its card (then it has no number there).
/// A triggered AUTO is checked at resolution, not against the card's current zone.
pub fn check_ability(g: &GameState, me: usize, uid: u64, ab: &AbilityDef, at: Option<usize>, ev: &EventData) -> Vec<String> {
    let mut out = free(g, me, uid, ab, at, ev);
    if let Some(cost) = &ab.cost { out.extend(missing_cost(g, me, uid, &g.cheaper(uid, Some(ab.kind), cost).0.bound(g, me, uid, &Env::about(ev)))); }
    out
}

/// The same, for an ability used without paying its cost.
pub fn check_free(g: &GameState, me: usize, uid: u64, ai: usize, ev: &EventData) -> Vec<String> {
    let Some(c) = g.cards.get(&uid) else { return vec!["the card is gone".into()]; };
    let Some(ab) = c.def.abilities.get(ai) else { return vec!["no such ability".into()]; };
    if ab.kind != AbilityKind::Act { return vec!["only ACT abilities can be activated directly".into()]; }
    let mut out = free(g, me, uid, ab, Some(ai), ev);
    out.extend(act_source(g, me, uid, ab));
    out
}

fn free(g: &GameState, me: usize, uid: u64, ab: &AbilityDef, at: Option<usize>, ev: &EventData) -> Vec<String> {
    let Some(c) = g.cards.get(&uid) else { return vec!["the card is gone".into()]; };
    let mut out = Vec::new();
    if ab.once && at.is_some_and(|i| c.used.contains(&i)) { out.push("already used this turn".into()); }
    if limit_key(ab, uid).is_some_and(|k| g.players[me].fight_used.contains(&k)) {
        out.push(if matches!(ab.limit, Some("name" | "homare")) { "already used this turn" } else { "already used this fight" }.into());
    }
    let bar = match ab.kind { AbilityKind::Act => "act", AbilityKind::Auto => "auto", _ => "" };
    if !bar.is_empty() && g.players[me].fight_used.contains(&crate::cards::effects::bar_key(bar, &c.def.name)) { out.push("cannot be used again this turn".into()); }
    out.extend(unmet(g, me, uid, ab, ev));
    out
}

fn unmet(g: &GameState, me: usize, uid: u64, ab: &AbilityDef, ev: &EventData) -> Vec<String> {
    let mut out: Vec<String> = { let env = Env::about(ev); ab.needs.iter().filter(|c| !c.holds(g, me, uid, ev, &env)).map(|c| explain(c, g, me, uid)).collect() };
    if ab.kind == AbilityKind::Act && ab.granted.is_none() && g.cards.get(&uid).is_some_and(|c| c.mods.iter().any(|m| m.mods.flags.iter().any(|f| f == "lose_act"))) { out.push("it has lost its abilities".into()); }
    if out.is_empty() {
        if let Some(cond) = &ab.condition {
            if !cond(&AbilityCtx::readonly(g, uid, ev.clone())) { out.push("its condition is not met".into()); }
        }
    }
    out
}

/// Why an order cannot be played now, including its play timing.
pub fn check_order(g: &GameState, me: usize, uid: u64) -> Vec<String> {
    let mut out = order_requirements(g, me, uid);
    if let Some(c) = g.cards.get(&uid) {
        let timing = if c.def.subtype == Some(OrderSubtype::Blitz) { "guard" } else { "main" };
        if !timing_open(g, me, timing) { out.push("its play timing is not open".into()); }
    }
    out
}

/// Requirements independent of whether the normal play window is open.
fn order_requirements(g: &GameState, me: usize, uid: u64) -> Vec<String> {
    let mut out = Vec::new();
    let Some(c) = g.cards.get(&uid) else { return vec!["the card is gone".into()]; };
    let p = &g.players[me];
    if !c.def.is_order() { out.push("this card is not an order".into()); }
    if c.owner != me || !(p.hand.contains(&uid) || g.orders_elsewhere(me).contains(&uid)) {
        out.push("this order is not in a zone you can play it from".into());
    }
    if c.def.subtype == Some(OrderSubtype::Blitz) && g.phase == "guard" && me != g.turn_player && g.guard_bans().iter().any(|b| b == "blitz") {
        out.push("an effect prohibits blitz orders during this battle".into());
    }
    let more = g.side_flags(me);
    let limit = p.order_limit.max(g.side_number(me, "@orders").unwrap_or(0) as usize);
    if more.iter().any(|f| f == "@orders_distinct") && p.turn_log.iter().any(|(v, u)| *v == "played" && g.cards.get(u).is_some_and(|x| x.def.name == c.def.name)) { out.push("you already played an order with this name this turn".into()); }
    if c.def.subtype == Some(crate::cards::types::OrderSubtype::Blitz) && g.side_flag(1 - me, "@no_blitz") { out.push("your opponent's units do not allow blitz orders now".into()); }
    {
        use crate::cards::types::OrderSubtype as O;
        let bar = more.iter().any(|f| match f.as_str() {
            "@no_orders" => true,
            "@no_set_orders" => c.def.subtype == Some(O::Set),
            "@no_blitz_orders" => c.def.subtype == Some(O::Blitz),
            _ => f.strip_prefix("@only_orders:").is_some_and(|n| crate::cards::effects::low(&c.def.name) != *n && !c.def.rules.regalis)
                || f.strip_prefix("@just_orders:").is_some_and(|n| crate::cards::effects::low(&c.def.name) != *n && !c.def.race.to_lowercase().contains(n)),
        });
        if bar { out.push("an effect does not let you play this order now".into()); }
    }
    let blitz_more = i32::from(c.def.subtype == Some(crate::cards::types::OrderSubtype::Blitz) && g.players[me].fight_used.contains("turn:blitz+1"));
    if p.orders_played as i32 >= limit as i32 + p.order_bonus + blitz_more { out.push("you already played an order this turn".into()); }
    let r = &c.def.rules;
    if r.regalis && p.regalis_used { out.push("you already used a Regalis Piece this fight".into()); }
    if r.no_call { out.push("this card cannot be played from your hand".into()); }
    if !r.arms.is_empty() && !g.vanguard(me).is_some_and(|v| g.can_arm(v, uid)) { out.push(format!("needs the vanguard {}", r.arms.join(" / "))); }
    let vg = g.vanguard(me).map(|u| g.grade_of(u)).unwrap_or(-1);
    if c.def.grade > vg && !g.order_any_grade(me, uid) { out.push(format!("needs a grade {} vanguard (now grade {})", c.def.grade, vg)); }
    if let Some(o) = &c.def.order {
        if !o.known { out.push("the game cannot read what this order requires".into()); }
        let ev = EventData::default();
        out.extend(o.needs.iter().filter(|n| !n.holds(g, me, uid, &ev, &Env::default())).map(|n| explain(n, g, me, uid)));
        if let Some(cost) = g.order_cost(me, uid) { out.extend(missing_cost(g, me, uid, &cost)); }
    }
    out
}

/// Is this player at the point where abilities of this timing can be activated?
fn timing_open(g: &GameState, me: usize, timing: &str) -> bool {
    if g.kind_now.is_some() || g.paying.is_some() || g.in_trigger_check || !g.pending.is_empty() { return false; }
    match timing {
        "guard" => g.phase == "guard" && g.turn_player != me,
        "main" => g.phase == "main" && g.turn_player == me,
        _ => false,
    }
}

/// "When this unit attacks a vanguard" out of the printed text.
fn when_text(ab: &AbilityDef) -> String {
    let t = &ab.text;
    let low = t.to_lowercase();
    let start = ["when ", "at the end ", "at the beginning ", "at the start "].iter().filter_map(|k| low.find(k)).min();
    match start.and_then(|i| t.get(i..)) {
        Some(s) => {
            let s = s.split(',').next().unwrap_or(s);
            let mut it = s.chars();
            it.next().map(|c| c.to_uppercase().collect::<String>() + it.as_str()).unwrap_or_default()
        }
        None => "Automatic".into(),
    }
}

/// The same ability identity used by the engine's pending queue. Granted
/// abilities may have disappeared from the card after they triggered.
fn pending_ability<'a>(g: &'a GameState, entry: &'a PendingAbility) -> Option<(&'a AbilityDef, Option<usize>)> {
    let list = &g.cards.get(&entry.card_uid)?.def.abilities;
    match &entry.given {
        Some(ab) => Some((ab.as_ref(), list.iter().position(|a| a.granted.is_some() && a.text == ab.text))),
        None => Some((list.get(entry.ab_idx)?, Some(entry.ab_idx))),
    }
}

fn used_state(g: &GameState, me: usize, uid: u64, ab: &AbilityDef, at: Option<usize>) -> bool {
    (ab.once && at.is_some_and(|i| g.cards[&uid].used.contains(&i)))
        || (matches!(ab.limit, Some("name" | "homare")) && limit_key(ab, uid).is_some_and(|k| g.players[me].fight_used.contains(&k)))
}

/// Read the board for one player: every ability of every card they have that
/// matters where it is now, plus the orders and on-place abilities in hand.
pub fn scan(g: &GameState, me: usize) -> Vec<EffectWatch> {
    let mut out = Vec::new();
    let p = &g.players[me];
    let mut cards = g.units_in(me, "field");
    cards.extend(&p.music);
    cards.extend(p.gc.iter().chain(&p.hand).chain(&p.order).chain(&p.crest).chain(&p.soul).chain(&p.drop).chain(&p.bind).chain(&p.damage).chain(&p.gzone).chain(&p.gauge).copied());
    // Resolve the watcher's pending rows from their actual event, including
    // abilities whose source has moved out of its printed zone or lost a grant.
    let pending: Vec<_> = g.pending.iter().filter_map(|entry| {
        let (ab, at) = pending_ability(g, entry)?;
        let reasons = check_ability(g, entry.player, entry.card_uid, ab, at, &entry.ev);
        Some((entry, ab, at, reasons))
    }).collect();
    let turn_first = pending.iter().any(|(entry, _, _, why)| entry.player == g.turn_player && why.is_empty());
    for (entry, ab, at, reasons) in &pending {
        if entry.player != me { continue; }
        let c = &g.cards[&entry.card_uid];
        let state = if used_state(g, me, entry.card_uid, ab, *at) { WatchState::Used }
            else if !reasons.is_empty() { WatchState::Blocked }
            else if turn_first && me != g.turn_player { WatchState::Armed }
            else { WatchState::Ready };
        out.push(EffectWatch { uid: entry.card_uid, ability: *at, owner: me,
            name: c.def.name.clone(), zone: g.zone_tag(entry.card_uid), kind: AbilityKind::Auto,
            state, timing: when_text(ab), text: ab.text.clone(), reasons: reasons.clone(),
            by_hand: ab.manual_note.clone() });
    }
    // Attached orders can supply continuous abilities. Pending rows above
    // cover every event source, even cards absent from these ordinary zones.
    cards.extend(p.attached.iter().copied());
    let other_orders = g.orders_elsewhere(me);
    let none = EventData::default();
    for uid in cards {
        let Some(c) = g.cards.get(&uid) else { continue };
        let zone = g.zone_tag(uid);
        if c.flags.contains("deleted") { continue; }
        let visible = zone == "VC" || zone == "RC" || zone == "GC" || zone == "hand" || zone == "order";
        // a Music order that was played is on (RC)
        let (zone, visible) = if zone == "music" { ("RC".to_string(), true) } else { (zone, visible) };
        // nothing would come of playing it as an order: it is not one to be called READY for that
        if zone == "hand" && c.def.only_guards() {
            let state = if g.phase == "guard" && g.turn_player != me { WatchState::Active } else { WatchState::Armed };
            out.push(EffectWatch {
                uid, ability: None, owner: me, name: c.def.name.clone(), zone, kind: AbilityKind::Cont, state, reasons: Vec::new(), by_hand: None,
                timing: "Guard with it in your opponent's guard step".into(), text: c.def.text.clone(),
            });
            continue;
        }
        let base = |ability, kind, state, timing: String, text: &str, reasons| EffectWatch {
            uid, ability, owner: me, name: c.def.name.clone(), zone: zone.clone(), kind, state, timing, text: text.to_string(), reasons,
            by_hand: None::<String>,
        };
        if c.def.is_order() && (zone == "hand" || other_orders.contains(&uid)) {
            let blitz = c.def.subtype == Some(OrderSubtype::Blitz);
            let reasons = order_requirements(g, me, uid);
            let open = timing_open(g, me, if blitz { "guard" } else { "main" });
            let state = if c.def.order.as_ref().is_some_and(|o| !o.known) { WatchState::Manual } else if !reasons.is_empty() { WatchState::Blocked } else if open { WatchState::Ready } else { WatchState::Armed };
            let when = format!("Play from {} {}", zone, if blitz { "while guarding" } else { "in your main phase" });
            out.push(base(None, AbilityKind::Act, state, when, &c.def.text, reasons));
        }
        for (ai, ab) in c.def.abilities.iter().enumerate() {
            if ab.kind == AbilityKind::Auto && pending.iter().any(|(entry, _, at, _)| entry.card_uid == uid && *at == Some(ai)) { continue; }
            if ab.kind == AbilityKind::Act && zone == "attached" { continue; }
            // on-place abilities matter while the card is still in hand
            let from_hand = zone == "hand" && ab.kind == AbilityKind::Auto && !ab.any && ab.on.as_deref().is_some_and(|o| o.split('|').any(|x| x == "placed"));
            if !from_hand && !g.ability_zone_ok(uid, ab) { continue; }
            // waiting for a ride or for being retired is not news once it is in the soul or drop
            if !visible && ab.kind == AbilityKind::Auto && !ab.any { continue; }
            let mut reasons = check_ability(g, me, uid, ab, Some(ai), &none);
            if ab.kind == AbilityKind::Act { reasons.extend(act_source(g, me, uid, ab)); }
            if ab.kind == AbilityKind::Cont && ab.granted.is_none() && c.mods.iter().any(|m| m.mods.flags.iter().any(|f| f == "lose_cont")) {
                reasons.push("it has lost its continuous abilities".into());
            }
            let used = used_state(g, me, uid, ab, Some(ai));
            let (state, timing) = match ab.kind {
                AbilityKind::Act => {
                    let when = if ab.timing == "guard" { "Activate while guarding" } else { "Activate in your main phase" };
                    let s = if used { WatchState::Used } else if !reasons.is_empty() { WatchState::Blocked } else if timing_open(g, me, &ab.timing) { WatchState::Ready } else { WatchState::Armed };
                    (s, when.to_string())
                }
                AbilityKind::Auto => {
                    // No pending event exists for this row. It must never be READY.
                    let s = if used { WatchState::Used } else if !reasons.is_empty() { WatchState::Blocked } else { WatchState::Armed };
                    (s, when_text(ab))
                }
                AbilityKind::Cont => (if reasons.is_empty() { WatchState::Active } else { WatchState::Blocked }, "Continuous".to_string()),
            };
            let mut w = base(Some(ai), ab.kind, state, timing, &ab.text, reasons);
            w.by_hand = ab.manual_note.clone();
            // "when placed" has passed for a unit that already stands there
            let passed = ab.kind == AbilityKind::Auto && !ab.any && state != WatchState::Ready && zone != "hand"
                && ab.on.as_deref().is_some_and(|o| o.split('|').all(|x| matches!(x, "placed" | "stride" | "legion")));
            if !passed { out.push(w); }
        }
        if visible {
            for n in c.def.text_report.iter().flat_map(|r| &r.notes).filter(|n| n.contains("not automated")) {
                let kind = if n.starts_with("[ACT]") { AbilityKind::Act } else if n.starts_with("[CONT]") { AbilityKind::Cont } else { AbilityKind::Auto };
                out.push(base(None, kind, WatchState::Manual, "Do this by hand".into(), n.split_once(": ").map(|x| x.1).unwrap_or(n), vec![]));
            }
        }
    }
    out
}
