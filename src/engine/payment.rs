//! One card pays for one part of a cost. All parts are paid at the same time (rules 11.7.1 and
//! 11.8.2.2), so the cards for every part are chosen first, and none of them moves before that.
//!
//! The Effect Watcher asks `missing` before an ability is offered; the payment chooses with the same
//! lists, and only among cards with which the rest of the cost can still be paid.

use std::collections::{BTreeMap, HashMap, HashSet};

use super::protocol::{DecisionKind, DecisionOption, DecisionRequest};
use super::state::{EngineStop, GameState};
use crate::cards::effects::{apart_by, pick, Cmp, Dest, Distinct, ExtraCost, Zone};
use crate::cards::Cost;

/// Counter-Blast, gauge, Soul-Blast, discard and retire, in the order they are paid; the
/// special parts (`cost.extra`) follow.
const COUNTED: [Zone; 5] = [Zone::Damage, Zone::Gauge, Zone::Soul, Zone::Hand, Zone::RC];

/// What a cost is paid for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum For {
    /// an ability of the card, which stays where it is until the cost moves it
    Ability,
    /// playing the card itself, an order: it leaves its place first. With Alchemagic the second order
    /// is bound first, so it is no longer in the drop zone, but it is one of the bound cards
    Order(Option<u64>),
}

/// How the cards for a part are asked for.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Way {
    /// as many as needed; for some of these a card may count as two
    Count(Option<&'static str>),
    /// "one or more", "with different names": up to so many
    Range(usize),
    /// until their grades add up
    Grades,
    /// every one of them
    All,
}

/// A part of a cost that takes cards.
#[derive(Debug)]
struct Part {
    slot: usize,
    way: Way,
    need: usize,
    /// each card, how much it counts, and what sets it apart; one that may count as several grades
    /// is there once for each of them
    cards: Vec<(u64, usize, String)>,
    /// "with different names", "with the same name"
    kinds: Option<Distinct>,
}

/// What is still missing for a part, and the cards that can make up for it.
struct Open<'a> { need: usize, cards: Vec<(u64, usize, &'a str)>, kinds: Option<Distinct> }

fn alike(d: Distinct) -> bool { matches!(d, Distinct::SameName | Distinct::SameGrade) }

impl Part {
    /// This part once `got` is chosen for it and `taken` for others: one for every way in which the
    /// chosen cards can count ("it may be discarded as a grade 3").
    fn open(&self, got: &[u64], taken: &[u64]) -> Vec<Open<'_>> {
        let clash = |had: &[&str], kind: &str| self.kinds.is_some_and(|d| if alike(d) { had.iter().any(|k| *k != kind) } else { had.contains(&kind) });
        let mut ways: Vec<(usize, Vec<&str>)> = vec![(0, Vec::new())];
        for u in got {
            let sides: Vec<&(u64, usize, String)> = self.cards.iter().filter(|c| c.0 == *u).collect();
            if sides.is_empty() { continue; }
            let mut next = Vec::new();
            for (worth, had) in &ways {
                for c in sides.iter().filter(|c| !clash(had, &c.2)) {
                    let mut kinds = had.clone();
                    if self.kinds.is_some() && !kinds.contains(&c.2.as_str()) { kinds.push(&c.2); kinds.sort_unstable(); }
                    next.push((worth + c.1, kinds));
                }
            }
            next.sort_unstable();
            next.dedup();
            ways = next;
        }
        ways.into_iter().map(|(worth, had)| Open {
            need: self.need.saturating_sub(worth),
            cards: self.cards.iter().filter(|c| !got.contains(&c.0) && !taken.contains(&c.0) && !clash(&had, &c.2)).map(|c| (c.0, c.1, c.2.as_str())).collect(),
            kinds: self.kinds,
        }).collect()
    }
    /// The same before anything is chosen for it.
    fn fresh(&self, taken: &[u64]) -> Open<'_> { self.open(&[], taken).remove(0) }
}

impl Open<'_> {
    /// How much these cards count together; `heads`: every card that helps as one.
    fn most(&self, heads: bool) -> usize {
        let one = |c: &(u64, usize, &str)| if heads { c.1.min(1) } else { c.1 };
        let Some(d) = self.kinds else { return self.cards.iter().map(one).sum(); };
        if !alike(d) && self.cards.iter().enumerate().any(|(i, c)| self.cards[i + 1..].iter().any(|x| x.0 == c.0)) { return self.apart(); }
        let mut kinds: HashMap<&str, usize> = HashMap::new();
        for c in &self.cards {
            let n = kinds.entry(c.2).or_default();
            *n = if alike(d) { *n + one(c) } else { (*n).max(one(c)) };
        }
        if alike(d) { kinds.into_values().max().unwrap_or(0) } else { kinds.into_values().sum() }
    }

    /// How many different kinds these cards can stand for at once, each card for one of its own.
    fn apart(&self) -> usize {
        fn seat<'a>(card: u64, cards: &[(u64, usize, &'a str)], tried: &mut Vec<&'a str>, by: &mut HashMap<&'a str, u64>) -> bool {
            for c in cards.iter().filter(|c| c.0 == card && c.1 > 0) {
                if tried.contains(&c.2) { continue; }
                tried.push(c.2);
                let free = match by.get(c.2).copied() { None => true, Some(other) => seat(other, cards, tried, by) };
                if free { by.insert(c.2, card); return true; }
            }
            false
        }
        let mut by = HashMap::new();
        let mut all: Vec<u64> = self.cards.iter().map(|c| c.0).collect();
        all.sort_unstable();
        all.dedup();
        all.into_iter().filter(|u| seat(*u, &self.cards, &mut Vec::new(), &mut by)).count()
    }
}

/// Can all of these be paid, each with cards of its own?
fn together(parts: &[Open]) -> bool {
    let parts: Vec<&Open> = parts.iter().filter(|p| p.need > 0).collect();
    if parts.iter().any(|p| p.most(false) < p.need) { return false; }
    // every card with the parts it could pay for: part, how much, which kind
    let mut cards: BTreeMap<(&str, u64), Vec<(usize, usize, u128)>> = BTreeMap::new();
    let mut name: HashMap<u64, &str> = HashMap::new();
    for (i, p) in parts.iter().enumerate() {
        let mut kinds: Vec<&str> = Vec::new();
        for &(u, worth, kind) in &p.cards {
            let k = kinds.iter().position(|x| *x == kind).unwrap_or_else(|| { kinds.push(kind); kinds.len() - 1 });
            // cards of one kind lie side by side, so that a kind can be forgotten soon
            let first = *name.entry(u).or_insert(kind);
            cards.entry((first, u)).or_default().push((i, worth, 1 << k.min(127)));
        }
    }
    // nobody wants the same card
    if cards.values().all(|v| v.len() == 1) { return true; }
    // card by card: what may still be missing for each part, and which kinds it has had
    let mut now: HashSet<Vec<(usize, u128)>> = HashSet::from([parts.iter().map(|p| (p.need, 0)).collect()]);
    let mut to_come: Vec<Vec<u128>> = vec![vec![0; parts.len()]];
    for v in cards.values().rev() {
        let mut m = to_come[to_come.len() - 1].clone();
        for &(i, _, bit) in v { m[i] |= bit; }
        to_come.push(m);
    }
    to_come.pop();
    for v in cards.values() {
        let mut next = now.clone();
        for s in &now {
            for &(i, worth, bit) in v.iter().filter(|x| x.1 > 0) {
                let (need, had) = s[i];
                let barred = match parts[i].kinds { None => false, Some(d) if alike(d) => had != 0 && had != bit, Some(_) => had & bit != 0 };
                if need == 0 || barred { continue; }
                let mut t = s.clone();
                t[i] = (need.saturating_sub(worth), if parts[i].kinds.is_some() { had | bit } else { 0 });
                if t.iter().all(|x| x.0 == 0) { return true; }
                next.insert(t);
            }
        }
        let later = to_come.pop().unwrap_or_default();
        now = next.into_iter().map(|mut s| {
            for (i, x) in s.iter_mut().enumerate() { if parts[i].kinds.is_some_and(|d| !alike(d)) { x.1 &= later[i]; } }
            s
        }).collect();
    }
    false
}

/// Does the card pay with itself, or leave its place to be played, so that it pays for nothing else?
pub fn spent_itself(cost: &Cost, what: For) -> bool { cost.pays_itself() || matches!(what, For::Order(_)) }

/// The parts of a cost that take cards. `all`: the counted ones as well when no special part
/// takes from the same place.
fn parts(g: &GameState, me: usize, src: u64, cost: &Cost, all: bool, what: For) -> Vec<Part> {
    let spent = spent_itself(cost, what);
    let from = |e: &ExtraCost| -> Vec<Zone> {
        match e {
            ExtraCost::Move { from, .. } => vec![*from],
            ExtraCost::Many { from, .. } | ExtraCost::GradeSum { from, .. } | ExtraCost::All { from, .. } => from.clone(),
            ExtraCost::DiscardPerRear => vec![Zone::Hand],
            _ => Vec::new(),
        }
    };
    let place = |z: Zone| if matches!(z, Zone::VC | Zone::Field) { Zone::RC } else { z };
    let asked: Vec<Zone> = cost.extra.iter().flat_map(from).map(place).collect();
    let mut out = Vec::new();
    for (slot, zone) in COUNTED.into_iter().enumerate() {
        let need = [cost.cb, cost.gauge, cost.sb, cost.discard, cost.retire][slot];
        if need == 0 || !all && !asked.contains(&zone) { continue; }
        let p = &g.players[me];
        let (cards, how) = match zone {
            Zone::Damage => (p.damage.iter().copied().filter(|u| g.cards.get(u).is_some_and(|c| c.face_up)).collect(), None),
            Zone::Gauge => (p.gauge.clone(), None),
            Zone::Soul => (p.soul.clone(), Some("blast")),
            Zone::Hand => (g.spare_hand(me).into_iter().filter(|u| *u != src).collect(), Some("discard")),
            _ => (g.units_in(me, "RC").into_iter().filter(|u| *u != src || cost.may_retire_self()).collect::<Vec<u64>>(), Some("retire")),
        };
        let cards = cards.into_iter().filter(|u| *u != src || !spent).map(|u| (u, how.map_or(1, |h| g.worth(u, h, src)), String::new())).collect();
        out.push(Part { slot, way: Way::Count(how), need, cards, kinds: None });
    }
    for (i, e) in cost.extra.iter().enumerate() {
        let (need, way, kinds) = match e {
            ExtraCost::Move { n, .. } => (*n, Way::Count(None), None),
            ExtraCost::Many { min, max, filter, .. } => match (&filter.total, e.how()) {
                // "one or more cards with the sum of their grades being 5 or greater"
                (Some((Cmp::Ge, sum)), _) if filter.distinct.is_none() && sum.parts.is_empty() => (sum.plus.max(0) as usize, Way::Grades, None),
                (None, Some(h)) if filter.distinct.is_none() && min == max => (*min, Way::Count(Some(h)), None),
                _ => (*min, Way::Range(*max), filter.distinct),
            },
            ExtraCost::GradeSum { sum, .. } => ((*sum).max(0) as usize, Way::Grades, None),
            ExtraCost::All { some, .. } => (usize::from(*some), Way::All, None),
            ExtraCost::DiscardPerRear => (g.units_in(1 - me, "RC").len(), Way::Count(None), None),
            _ => continue,
        };
        let mut list = e.candidates(g, me, src);
        if let For::Order(Some(u)) = what {
            list.retain(|x| *x != u);
            if from(e).contains(&Zone::Bind) && e.asks_for(g, src, u) { list.push(u); }
        }
        let cards = list.into_iter().filter(|u| *u != src || !spent).flat_map(|u| {
            let by_grade = way == Way::Grades || matches!(kinds, Some(Distinct::Grades | Distinct::SameGrade));
            let other = if by_grade { grades_given(g, src, e, u) } else { Vec::new() };
            let worth = match way {
                Way::Count(Some(h)) => g.worth(u, h, src),
                Way::Grades => other.iter().copied().max().unwrap_or(0).max(g.grade_of(u)).max(0) as usize,
                _ => 1,
            };
            let mut as_what = vec![kinds.map_or_else(String::new, |d| apart_by(g, u, d))];
            if kinds.is_some() { for n in other.iter().map(|n| n.to_string()) { if !as_what.contains(&n) { as_what.push(n); } } }
            as_what.into_iter().map(move |k| (u, worth, k))
        }).filter(|c| c.1 > 0 || way == Way::Grades).collect();
        out.push(Part { slot: COUNTED.len() + i, way, need, cards, kinds });
    }
    out
}

/// The other grades this card may count for when it pays this part ("it may be discarded as a grade 3").
fn grades_given(g: &GameState, src: u64, e: &ExtraCost, u: u64) -> Vec<i32> { e.given(g, u).map_or_else(Vec::new, |(from, to)| g.pays_as(u, from, to, src)) }

fn label(cost: &Cost, slot: usize) -> String {
    match slot {
        0 => format!("Counter-Blast {}", cost.cb),
        1 => format!("pay {} gauge", cost.gauge),
        2 => format!("Soul-Blast {}", cost.sb),
        3 => format!("discard {}", cost.discard),
        4 => format!("retire {}", cost.retire),
        i => cost.extra[i - COUNTED.len()].describe(),
    }
}

/// "Put it on the top or bottom of your deck": the cost for each of the ways, with its name.
pub fn ways(cost: &Cost) -> Option<Vec<(String, Cost)>> {
    let i = cost.extra.iter().position(|e| matches!(e, ExtraCost::Either(_)))?;
    let ExtraCost::Either(v) = &cost.extra[i] else { return None; };
    Some(v.iter().map(|e| { let mut c = cost.clone(); c.extra[i] = e.clone(); (e.describe(), c) }).collect())
}

/// What keeps the special parts of a cost from being paid, or all parts from being paid with
/// different cards.
pub fn missing(g: &GameState, me: usize, src: u64, cost: &Cost, what: For) -> Vec<String> {
    if cost.extra.is_empty() { return Vec::new(); }
    if let Some(ways) = ways(cost) {
        let why: Vec<Vec<String>> = ways.iter().map(|w| missing(g, me, src, &w.1, what)).collect();
        if why.iter().any(|w| w.is_empty()) { return Vec::new(); }
        // what is missing for all of them, or else the choice itself
        let common: Vec<String> = why[0].iter().filter(|x| why.iter().all(|w| w.contains(x))).cloned().collect();
        return if common.is_empty() { vec![format!("cannot pay: {}", ways.iter().map(|w| w.0.as_str()).collect::<Vec<_>>().join(" or "))] } else { common };
    }
    let parts = parts(g, me, src, cost, false, what);
    let open: Vec<Open> = parts.iter().map(|p| p.fresh(&[])).collect();
    let short = |i: usize| open[i].most(false) < open[i].need;
    let out: Vec<String> = cost.extra.iter().enumerate()
        .filter(|(i, e)| parts.iter().position(|p| p.slot == COUNTED.len() + i).map_or_else(|| !e.payable(g, me, src), short))
        .map(|(_, e)| format!("cannot pay: {}", e.describe())).collect();
    // the watcher itself says how much is missing for a counted part
    if !out.is_empty() || (0..parts.len()).any(short) || together(&open) { return out; }
    for (i, a) in parts.iter().enumerate() {
        for b in &parts[i + 1..] {
            if !together(&[a.fresh(&[]), b.fresh(&[])]) { return vec![format!("one card cannot pay for both: {} and {}", label(cost, a.slot), label(cost, b.slot))]; }
        }
    }
    vec![format!("each needs cards of its own: {}", parts.iter().map(|p| label(cost, p.slot)).collect::<Vec<_>>().join(", "))]
}

impl GameState {
    /// "One or more cards with the sum of their grades being 3 or greater": each card and what it
    /// counts for. A person marks them all together and may give more than needed. The bot takes
    /// one after the other until it is enough.
    pub fn choose_sum(&mut self, pidx: usize, prompt: &str, cards: &[(u64, i32)], need: i32) -> Result<Vec<u64>, EngineStop> {
        let sum = |v: &[u64]| cards.iter().filter(|c| v.contains(&c.0)).map(|c| c.1).sum::<i32>();
        if self.is_bot(pidx) || self.rx.is_none() {
            let mut got = Vec::new();
            while sum(&got) < need {
                // a card that counts for nothing does not help to pay
                let left: Vec<u64> = cards.iter().filter(|c| c.1 > 0 && !got.contains(&c.0)).map(|c| c.0).collect();
                let Some(u) = self.choose_one(pidx, &format!("{} (so far {})", prompt, sum(&got)), &left)? else { break; };
                got.push(u);
            }
            return Ok(got);
        }
        let all: Vec<u64> = cards.iter().map(|c| c.0).collect();
        // nothing to choose if it takes every one of them
        if cards.iter().all(|c| sum(&all) - c.1 < need) { return Ok(all); }
        let mut error = None;
        loop {
            let options = cards.iter().map(|&(u, n)| {
                let as_printed = self.cards.get(&u).is_some_and(|c| c.def.grade == n);
                let mut o = DecisionOption::simple("select", if as_printed { self.describe(u) } else { format!("{}: counts as grade {}", self.describe(u), n) });
                o.card_uid = Some(u);
                o
            }).collect();
            let (picked, _) = self.ask(DecisionRequest {
                seq: 0,
                kind: DecisionKind::Select,
                player: pidx,
                phase: self.phase.clone(),
                prompt: prompt.to_string(),
                options,
                min: 1,
                max: cards.len(),
                standby: false,
                source_uid: None,
                is_circle_choice: false,
                error: error.take(),
            })?;
            let got: Vec<u64> = picked.into_iter().filter_map(|i| all.get(i).copied()).collect();
            if sum(&got) >= need { return Ok(got); }
            error = Some(format!("These add up to {} only", sum(&got)));
        }
    }

    /// The cards for every part of a cost, in the order of payment: five counted parts, then `extra`.
    pub fn choose_payment(&mut self, me: usize, src: u64, cost: &Cost) -> Result<Vec<Vec<u64>>, EngineStop> {
        // an order that is played has left its place by now
        let parts = parts(self, me, src, cost, true, For::Ability);
        let mut turn: Vec<&Part> = parts.iter().collect();
        // "any number of" and "all" get what the other parts leave
        turn.sort_by_key(|p| match p.way { Way::All => 2, Way::Range(max) if max > p.need => 1, _ => 0 });
        let (mut out, mut taken) = (vec![Vec::new(); COUNTED.len() + cost.extra.len()], Vec::new());
        for (i, part) in turn.iter().enumerate() {
            let got = self.choose_part(me, src, cost, part, &turn[i + 1..], &taken)?;
            taken.extend(&got);
            out[part.slot] = got;
        }
        self.paid_as = parts.iter().flat_map(|p| out[p.slot].iter().map(move |u| (p, *u))).map(|(p, u)| (u, match p.slot {
            2 => self.pays_as(u, Zone::Soul, Dest::Drop, src),
            3 => self.pays_as(u, Zone::Hand, Dest::Drop, src),
            i => i.checked_sub(COUNTED.len()).map_or_else(Vec::new, |i| grades_given(self, src, &cost.extra[i], u)),
        })).filter(|x| !x.1.is_empty()).collect();
        #[cfg(test)]
        for p in &parts {
            assert!(p.open(&out[p.slot], &[]).iter().any(|o| o.need == 0), "underpaid: {} of {:?}", label(cost, p.slot), cost);
            assert!(out[p.slot].iter().all(|u| taken.iter().filter(|x| *x == u).count() == 1), "a card pays twice: {:?}", cost);
        }
        Ok(out)
    }

    fn choose_part(&mut self, me: usize, src: u64, cost: &Cost, part: &Part, later: &[&Part], taken: &[u64]) -> Result<Vec<u64>, EngineStop> {
        let mut ids: Vec<u64> = part.fresh(taken).cards.iter().map(|c| c.0).collect();
        ids.dedup();
        if part.way == Way::All { return Ok(ids); }
        let extra = part.slot.checked_sub(COUNTED.len()).map(|i| &cost.extra[i]);
        let ask = match (part.slot, extra) {
            (0, _) => format!("Counter-Blast {}: choose face-up damage", part.need),
            (1, _) => format!("Pay {} gauge", part.need),
            (2, _) => format!("Soul-Blast {}: choose cards from soul", part.need),
            (3, _) | (_, Some(ExtraCost::DiscardPerRear)) => format!("Cost: discard {} card(s)", part.need),
            (4, _) => format!("Cost: retire {} rear-guard(s)", part.need),
            (_, Some(e)) => format!("Cost: {}", e.describe()),
            _ => return Ok(Vec::new()),
        };
        if let Some(ExtraCost::Many { filter, min, max, .. }) = extra.filter(|_| part.way != Way::Grades) {
            if filter.total.is_some() { return pick(self, me, &ask, &ids, *min, *max, filter); }
        }
        let max = match part.way { Way::Range(max) => max, _ => part.need };
        // do others want these cards, too, and is there enough for all whatever is chosen here?
        let later: Vec<&Part> = if later.iter().any(|l| l.need > 0 && l.cards.iter().any(|c| ids.contains(&c.0))) { later.to_vec() } else { Vec::new() };
        let all: usize = max.saturating_add(later.iter().map(|l| l.need).sum());
        if part.kinds.is_none() && part.way != Way::Grades && later.iter().all(|l| l.need == 0 || l.fresh(taken).most(true) >= all) {
            return match part.way {
                Way::Count(Some(how)) => self.choose_worth(me, &ask, &ids, part.need, how, src),
                _ => self.choose_cards(me, &ask, &ids, part.need, max.min(ids.len())),
            };
        }
        if part.way == Way::Grades && later.is_empty() {
            let cards: Vec<(u64, i32)> = part.fresh(taken).cards.iter().map(|c| (c.0, c.1 as i32)).collect();
            return self.choose_sum(me, &ask, &cards, part.need as i32);
        }
        // one at a time, and only cards with which everything can still be paid
        let mut got: Vec<u64> = Vec::new();
        loop {
            let open = part.open(&got, taken);
            let need = open.iter().map(|o| o.need).min().unwrap_or(0);
            let more = if let Way::Range(max) = part.way { got.len() < max } else { need > 0 };
            if !more { return Ok(got); }
            let mut fit: Vec<u64> = Vec::new();
            for u in open.iter().flat_map(|o| &o.cards).filter(|c| c.1 > 0).map(|c| c.0) {
                if fit.contains(&u) { continue; }
                let (mine, gone) = ([&got[..], &[u]].concat(), [taken, &got[..], &[u]].concat());
                let works = part.open(&mine, taken).into_iter().any(|o| {
                    let rest: Vec<Open> = std::iter::once(o).chain(later.iter().map(|l| l.fresh(&gone))).collect();
                    together(&rest)
                });
                if works { fit.push(u); }
            }
            let text = match part.way {
                Way::Grades => format!("Cost: grades must add up to {} (so far {})", part.need, got.iter().map(|u| part.cards.iter().find(|c| c.0 == *u).map_or(0, |c| c.1)).sum::<usize>()),
                _ if max > 1 => format!("{} ({} chosen)", ask, got.len()),
                _ => ask.clone(),
            };
            let Some(u) = self.choose_cards(me, &text, &fit, usize::from(need > 0), 1)?.first().copied() else { return Ok(got); };
            got.push(u);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{together, Open};
    use crate::cards::effects::Distinct;

    fn part<'a>(need: usize, cards: &[(u64, usize, &'a str)], kinds: Option<Distinct>) -> Open<'a> { Open { need, cards: cards.to_vec(), kinds } }

    #[test]
    fn every_part_needs_cards_of_its_own() {
        let one = |need, v: &[u64]| part(need, &v.iter().map(|u| (*u, 1, "")).collect::<Vec<_>>(), None);
        // three parts, each two of the same three cards: that comes out, but only with all three
        assert!(together(&[one(1, &[1, 2]), one(1, &[2, 3]), one(1, &[1, 3])]));
        assert!(!together(&[one(1, &[1, 2]), one(1, &[1, 2]), one(1, &[1, 2])]));
        // who can only be one thing is left to that
        assert!(together(&[one(2, &[1, 2, 3]), one(1, &[3])]));
        assert!(!together(&[one(3, &[1, 2, 3]), one(1, &[3])]));
        // nothing is asked for, or nothing in common
        assert!(together(&[one(0, &[]), one(2, &[4, 5])]));
        assert!(!together(&[one(1, &[]), one(2, &[4, 5])]));
    }

    #[test]
    fn cards_that_count_twice_and_cards_of_a_kind() {
        // card 1 counts as two for the first part only
        let blast = [(1, 2, ""), (2, 1, ""), (3, 1, "")];
        assert!(together(&[part(2, &blast[..2], None), part(1, &[(1, 1, ""), (2, 1, "")], None)]));
        assert!(!together(&[part(2, &blast[..2], None), part(1, &[(1, 1, "")], None)]));
        assert!(together(&[part(2, &blast, None), part(1, &[(1, 1, "")], None)]));
        // different names: a, a, b and c
        let names = [(1, 1, "a"), (2, 1, "a"), (3, 1, "b"), (4, 1, "c")];
        let other = |u: u64| part(1, &[(u, 1, "")], None);
        assert!(together(&[part(3, &names, Some(Distinct::Names)), other(2)]));
        assert!(!together(&[part(3, &names, Some(Distinct::Names)), other(4)]));
        assert!(!together(&[part(4, &names, Some(Distinct::Names))]));
        // the same name: only the two a will do
        assert!(together(&[part(2, &names, Some(Distinct::SameName)), other(3)]));
        assert!(!together(&[part(2, &names, Some(Distinct::SameName)), other(2)]));
        assert!(!together(&[part(3, &names, Some(Distinct::SameName))]));
    }

    /// A full drop zone is no trouble: thirty cards of thirty names, wanted by two parts.
    #[test]
    fn many_names_are_looked_through_quickly() {
        let names: Vec<String> = (0..30).map(|i| format!("card {i}")).collect();
        let cards: Vec<(u64, usize, &str)> = names.iter().enumerate().map(|(i, n)| (i as u64, 1, n.as_str())).collect();
        let start = std::time::Instant::now();
        assert!(together(&[part(12, &cards, Some(Distinct::Names)), part(18, &cards, Some(Distinct::Names))]));
        assert!(!together(&[part(12, &cards, Some(Distinct::Names)), part(19, &cards, Some(Distinct::Names))]));
        assert!(start.elapsed().as_millis() < 500, "{:?}", start.elapsed());
    }
}
