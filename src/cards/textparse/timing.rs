//! Timings read in parts: who it is about, what happens, then any number of
//! details ("from hand", "by your card's ability", "during your battle phase").
//! Everything up to the comma must be understood, or the timing is not read.

use super::*;
use super::more::{from_tags, ZLIST};

/// The card an event is about.
#[derive(Clone, Default)]
struct Who { any: bool, me: Option<Side>, f: CardFilter, van: bool, rear: bool, guard: bool, or_self: bool, own_state: Vec<String> }

pub(super) fn legion_turn(own: bool) -> Cond {
    Cond::Past { q: PastQuery { what: "legion", who: Some(Side::Me), filter: CardFilter { is_self: own, ..Default::default() }, ..Default::default() }, cmp: Cmp::Ge, n: 1 }
}

/// "By the ability of" also covers the cost of that ability (11.1.1.2.2); "by the effect of" does not.
pub(super) fn made_by(who: Option<Side>, f: CardFilter, ability: bool) -> Cond {
    let effect = Cond::EvCause(who, f.clone());
    if ability { Cond::Any(vec![effect, Cond::EvCost(who, f, false)]) } else { effect }
}

fn cap<'a>(p: &mut P<'a>, re: &str) -> Option<Vec<String>> { p.m(re).map(|c| c.iter().map(|x| x.to_lowercase()).collect()) }

fn on_vc(mut f: CardFilter, h: Head) -> Option<CardFilter> {
    match h { Head::Van => f.circle = Some("VC".into()), Head::Guard => return None, _ => {} }
    Some(f)
}

/// The end of a timing: a comma, or a semicolon that stands for one.
fn stop(p: &mut P) -> bool {
    if p.is(r"\s*,\s*and (?:if|when)\b") { p.s = "?"; return false; }
    p.is(r"\s*,\s*") || p.is(r"\s*;\s*")
}

pub(super) fn events(p: &mut P) -> Option<Trigger> {
    let start = p.s;
    let and_if = |s: &str| cached(r"(?i)^\s*,\s*and if\b").find(s).map(|m| m.end() - 2);
    let mut t = timing(p)?;
    loop {
        if let Some(n) = and_if(p.s) { p.s = &p.s[n..]; return Some(t); }
        // "..., or when your rear-guard ...", "... or placed on (RC)"
        let save = p.s;
        // "is retired or [Stand] by the ability of ...": the details belong to both
        let read = start[..start.len() - save.len()].to_lowercase();
        let bare = ["retired", "[stand]", "[rest]", "discarded", "bound"].iter().any(|w| read.ends_with(w));
        if p.is(r",? or ") {
            if bare { return None; }
            let tb = more_of(p, start)?;
            t = one_of(t, tb);
            continue;
        }
        p.s = save;
        return stop(p).then_some(t);
    }
}

/// What follows an "or": a whole timing, or one that keeps the subject.
fn more_of(p: &mut P, start: &str) -> Option<Trigger> {
    if cached(r"(?i)^(?:when |at the )").is_match(p.s) { return timing(p); }
    let mut q = P::new(start);
    q.m(r"when ")?;
    let mut best: Option<(usize, Trigger)> = None;
    let mut keep = |left: usize, t: Trigger| if best.as_ref().is_none_or(|b| left < b.0) { best = Some((left, t)); };
    if let Some(w) = who(&mut q) {
        let mut a = P { s: p.s };
        if let Some(t) = happens(&mut a, &w) { keep(a.s.len(), t); }
        // "placed on (RC) from hand or on (GC) from hand"
        if p.s.starts_with("on ") || p.s.starts_with('(') {
            let on = if p.s.starts_with('(') { "on " } else { "" };
            let text = format!("placed {}{}", on, p.s);
            let mut b = P { s: &text };
            if let Some(t) = happens(&mut b, &w) { keep(b.s.len(), t); }
        }
    }
    let text = format!("when {}", p.s);
    let mut c = P { s: &text };
    if let Some(t) = timing(&mut c) { keep(c.s.len(), t); }
    let (left, t) = best?;
    p.s = &p.s[p.s.len() - left..];
    Some(t)
}

fn timing(p: &mut P) -> Option<Trigger> {
    if let Some(t) = longest(p, battle_ends, guard_step) { return Some(t); }
    if p.is(r"at the (?:beginning|start) of (?:each|every) turn's battle phase\b") { return Some(Trigger { on: vec!["battle_phase"], any: true, ..Default::default() }); }
    p.m(r"when ")?;
    longest(p, special, |p| { let w = who(p)?; happens(p, &w) })
}

fn who(p: &mut P) -> Option<Who> {
    let mut w = Who::default();
    if cached(r"(?i)^(?:(?:is |are )?(?:placed|put|discarded|retired|bound|revealed|ridden|rode upon|attacked|\[rest\]|\[stand\]))\b").is_match(p.s) || cached(r"(?i)^\[(?:rest|stand)\]").is_match(p.s) { return Some(w); }
    if p.is(r"it\b") || p.is(r"its\b") { return Some(w); }
    if let Some(c) = cap(p, r"this (?:(hollowed|charging|blazing) )?(?:units?|card)\b") {
        if !c[1].is_empty() { w.own_state.push(c[1].clone()); }
        if let Some(c) = cap(p, r" in (?:the )?\[(overdress|xoverdress|malwyrm|unisondress|rest)\](?: state)?") { w.own_state.push(c[1].clone()); }
        if p.is(r" with equip gauges?") { w.own_state.push("equip gauge".into()); }
        p.is(r"'s\b");
        let save = p.s;
        if p.is(r" or (?:your )") {
            p.s = &save[" or ".len()..];
            if let Some(mut o) = who(p).filter(|o| o.any && w.own_state.is_empty()) { o.or_self = true; return Some(o); }
            p.s = save;
        }
        return Some(w);
    }
    w.any = true;
    // "the "X" on your (VC)"
    if let Some(c) = p.m(&format!(r"(?:the |your |an? )?{} on (your|your opponent's) \((VC|RC)\)", NAMES)) {
        w.f.names = quoted(&c[1]);
        let n = c.len();
        w.me = Some(whose(&c[n - 2]));
        if c[n - 1].eq_ignore_ascii_case("vc") { w.van = true; } else { w.rear = true; }
        p.is(r"'s\b");
        return Some(w);
    }
    let c = cap(p, r"(any (?:player|fighter)(?:'s|s'|s)?|(?:one|another) of your opponent's|(?:one|another) of your|your opponent's|your other|your|the|another|an?) (?:(locked) )?").or_else(|| p.s.starts_with('"').then(|| vec![String::new(); 3]))?;
    let word = c[1].as_str();
    w.me = if word.contains("opponent") { Some(Side::Opp) } else if word.contains("your") { Some(Side::Me) } else { None };
    let (f, h) = filter(p)?;
    w.f = f;
    if word.contains("other") { w.f.other = true; }
    if word == "the" && w.f.names.is_empty() && !w.f.attacking { return None; }
    match h { Head::Van => w.van = true, Head::Rear => w.rear = true, Head::Guard => w.guard = true, _ => {} }
    if p.is(r" dominated by you\b") { w.f.states.push("dominated".into()); }
    if let Some(c) = cap(p, r" on (your|your opponent's|a) (?:circle|\((RC|VC|VC/RC)\))(?: with (?:an? )?(\w+(?: \w+)?) marker\b)?") {
        if c[1] != "a" { let s = whose(&c[1]); if w.me.is_some_and(|m| m != s) { return None; } w.me = Some(s); }
        match c[2].as_str() { "rc" => w.rear = true, "vc" => w.van = true, _ => {} }
        if !c[3].is_empty() { w.f.marker = Some(c[3].clone()); }
    } else if p.is(r" on (?:your|your opponent's|a) (?:circle|\()") { return None; }
    p.is(r"'s\b");
    Some(w)
}

/// When the card is looked at: still on its circle, or already gone.
#[derive(Clone, Copy, PartialEq)]
enum Look { There, Placed, Gone }

fn about(w: &Who, look: Look) -> Option<Vec<Cond>> {
    let mut v = Vec::new();
    if !w.any {
        for s in &w.own_state {
            let s = if s == "rest" && look == Look::There { return None } else { s.clone() };
            v.push(if look == Look::Gone { Cond::EvWas(s) } else if s == "equip gauge" { Cond::SelfMatches(CardFilter { under: Some(("gauge".into(), 1)), ..Default::default() }) } else { Cond::SelfMatches(CardFilter { states: vec![s], ..Default::default() }) });
        }
        return Some(v);
    }
    let mut f = w.f.clone();
    if look == Look::Gone {
        // what the card was like must be asked of its traces
        if f.side.is_some() || f.circle.is_some() || f.middle_column || f.marker.is_some() || f.no_marker.is_some() || f.armed.is_some() || f.power_min.is_some() || f.power_max.is_some() || f.critical_min.is_some() || f.in_legion || f.placed.is_some() || f.twin_name || !f.not_states.is_empty() || f.attacked || f.attacking || f.booster { return None; }
        for s in std::mem::take(&mut f.states) { v.push(Cond::EvWas(s)); }
        if let Some(r) = f.rest.take() { let c = Cond::EvWas("rest".into()); v.push(if r { c } else { Cond::Not(Box::new(c)) }); }
        if let Some(r) = f.front.take() { v.push(Cond::EvWas(if r { "front" } else { "back" }.into())); }
        if let Some((k, _)) = f.under.take() { if k != "gauge" { return None; } v.push(Cond::EvWas("equip gauge".into())); }
        if std::mem::take(&mut f.same_column) { v.push(Cond::EvWasColumn); }
        if w.van { v.push(Cond::EvFromTag("VC")); }
        if w.guard { v.push(Cond::EvFromTag("GC")); }
        if w.rear { v.push(Cond::EvFromTag("RC")); }
    } else {
        if w.van { v.push(Cond::EvCardOn(vec![Zone::VC])); }
        if w.rear { v.push(Cond::EvCardOn(vec![Zone::RC])); }
        if w.guard { v.push(Cond::EvCardOn(vec![Zone::GC])); }
    }
    if let Some(s) = w.me { v.push(Cond::EvMine(s)); }
    v.push(Cond::EvCard(f));
    if w.or_self { v = vec![Cond::Any(vec![Cond::EvSelf, Cond::All(v)])]; }
    Some(v)
}

fn begin(on: &[&'static str], w: &Who, look: Look) -> Option<Trigger> {
    Some(Trigger { on: on.to_vec(), any: w.any, about_other: w.any, when: about(w, look)?, zones: vec![] })
}

fn happens(p: &mut P, w: &Who) -> Option<Trigger> {
    p.is(r"\s+");
    let all = p.s;
    if let Some(t) = placed(p, w) { return Some(t); }
    p.s = all;
    if p.is(r"is retired or \[stand\]") {
        if !w.any || w.rear || w.van || !about(w, Look::Gone)?.iter().all(|c| matches!(c, Cond::EvMine(_) | Cond::EvCard(_))) { return None; }
        let mut t = begin(&["retired", "stood"], w, Look::There)?;
        details(p, &mut t, Look::There)?;
        return Some(t);
    }
    if let Some(t) = gone(p, w) { return Some(t); }
    p.s = all;
    if p.is(r"is moved (?:from \(RC\) to \(GC\)|to \(GC\) from \(RC\))") {
        let mut t = begin(&["intercept", "to_guard"], w, Look::There)?;
        if !w.any { t.zones = vec!["GC"]; }
        return Some(t);
    }
    if p.is(r"attack hits\b") { let mut t = begin(&["hit"], w, Look::There)?; hit_whom(p, &mut t, w)?; return Some(t); }
    if p.is(r"attack (?:does|did) not hit\b") { let mut t = begin(&["not_hit"], w, Look::There)?; hit_whom(p, &mut t, w)?; return Some(t); }
    if p.is(r"attacks?\b") {
        let mut t = begin(&["attack"], w, Look::There)?;
        if p.is(r" from \(vc\)") { t.when.push(Cond::EvCardOn(vec![Zone::VC])); }
        if let Some(c) = cap(p, r" from (?:a |the |your )?(front|back) row(?: (center))?(?: column)?(?: \(rc\))?") { t.when.push(Cond::EvCard(CardFilter { front: Some(c[1] == "front"), circle: (c[2] == "center").then(|| if c[1] == "back" { "BC".into() } else { "VC".into() }), ..Default::default() })); if c[1] == "front" && !c[2].is_empty() { return None; } }
        if let Some(c) = p.m(r" from an? \(RC\) with an? (?-i:([A-Z]\w+(?: [A-Z]\w+)*)) marker\b") { t.when.push(Cond::EvCard(CardFilter { marker: Some(c[1].to_lowercase()), ..Default::default() })); t.when.push(Cond::EvCardOn(vec![Zone::RC])); }
        hit_whom(p, &mut t, w)?;
        if p.is(r" and (?:does|did) not hit\b") { t.on = vec!["not_hit"]; }
        return Some(t);
    }
    if p.is(r"(?:(?:is|are) )?attacked\b") {
        let mut t = begin(&["attacked"], w, Look::There)?;
        if p.is(r" by (?:an? |your opponent's )") { let (f, h) = filter(p)?; if h == Head::Rear { t.when.push(Cond::Not(Box::new(Cond::EvBy(CardFilter { circle: Some("VC".into()), ..Default::default() })))); } t.when.push(Cond::EvBy(on_vc(f, h)?)); }
        details(p, &mut t, Look::There)?;
        return Some(t);
    }
    if p.is(r"boosts?\b") {
        let mut t = begin(&["boost"], w, Look::There)?;
        if let Some(c) = cap(p, r" in the \[(overdress|xoverdress|malwyrm)\] state") { if w.any { return None; } t.when.push(Cond::SelfMatches(CardFilter { states: vec![c[1].clone()], ..Default::default() })); }
        if p.is(r" a unit that attacked an? ") { let (f, h) = filter(p)?; t.when.push(Cond::AttackedIs { who: Side::Opp, filter: on_vc(f, h)? }); }
        if p.is(r" (?:an? |your )") { let (f, h) = filter(p)?; let g = h == Head::Rear; t.when.push(Cond::EvBoosted { vg_only: h == Head::Van, filter: f }); if g { t.when.push(Cond::Not(Box::new(Cond::EvBoosted { vg_only: true, filter: Default::default() }))); } }
        details(p, &mut t, Look::There)?;
        return Some(t);
    }
    if p.is(r"intercepts?\b") {
        // the unit stands on (GC) by now; its old place is in the traces
        let mut g = w.clone();
        (g.rear, g.f.front) = (false, None);
        let mut t = begin(&["intercept"], &g, Look::There)?;
        if let Some(b) = w.f.front { t.when.push(Cond::EvWas(if b { "front" } else { "back" }.into())); }
        if p.is(r" from another \(RC\) in the same column as this unit") { t.when.push(Cond::EvWasColumn); }
        if !w.any { t.zones = vec!["GC"]; }
        details(p, &mut t, Look::Gone)?;
        return Some(t);
    }
    if let Some(c) = cap(p, r"(?:(?:is|are|becomes?) )?(?:\[|@)(stand|rest)\b\]?") {
        let mut t = begin(&[if c[1] == "stand" { "stood" } else { "rested" }], w, Look::There)?;
        if let Some(c) = cap(p, r" in your (front|back) row\b") { t.when.push(Cond::EvCard(CardFilter { front: Some(c[1] == "front"), ..Default::default() })); }
        details(p, &mut t, Look::There)?;
        return Some(t);
    }
    if let Some(c) = cap(p, r"(?:is|are) (locked|unlocked|deleted)\b") {
        let mut g = w.clone();
        if c[1] == "locked" { g.rear = false; }
        let mut t = begin(&[match c[1].as_str() { "locked" => "locked", "unlocked" => "unlocked", _ => "deleted" }], &g, Look::There)?;
        if c[1] == "locked" && !w.any { t.zones = vec!["locked"]; }
        details(p, &mut t, Look::There)?;
        return Some(t);
    }
    if let Some(c) = cap(p, r#"becomes? (?:in )?"?\[?(harmony|engorged|hollowed|charging|blazing|successful|an originaldress)\]?"?"#) {
        if c[1].starts_with("an ") {
            if w.any { return None; }
            return Some(Trigger { on: vec!["put"], when: vec![Cond::EvByWord("attached"), Cond::EvWas("originaldress".into())], zones: vec!["attached"], ..Default::default() });
        }
        let mut t = begin(&["became"], w, Look::There)?;
        t.when.push(Cond::EvByWord(match c[1].as_str() { "harmony" => "harmony", "engorged" => "engorged", "hollowed" => "hollowed", "charging" => "charging", "blazing" => "blazing", _ => "successful" }));
        details(p, &mut t, Look::There)?;
        return Some(t);
    }
    if w.any && p.is(r"rides this unit\b") {
        if w.me == Some(Side::Opp) { return None; }
        return Some(Trigger { on: vec!["rode_upon"], zones: vec!["soul"], when: vec![Cond::EvBy(w.f.clone())], ..Default::default() });
    }
    if !w.any && p.is(r"(?:is )?rode upon\b") {
        let mut t = Trigger { on: vec!["rode_upon"], zones: vec!["soul"], ..Default::default() };
        if p.is(r" by (?:an? |your )") { let (f, _) = filter(p)?; t.when.push(Cond::EvBy(f)); }
        details(p, &mut t, Look::Gone)?;
        return Some(t);
    }
    if w.any && p.is(r"\[?strides?\]?") { let mut t = begin(&["stride"], w, Look::There)?; details(p, &mut t, Look::There)?; return Some(t); }
    if w.any && p.is(r"\[legion\]") { let mut t = begin(&["legion"], w, Look::There)?; details(p, &mut t, Look::There)?; return Some(t); }
    if p.is(r"is chosen (?:for|by) the (?:effect|ability) of your ") {
        let mut t = begin(&["chosen"], w, Look::There)?;
        let (f, h) = filter(p)?;
        t.when.push(Cond::EvCause(Some(Side::Me), on_vc(f, h)?));
        details(p, &mut t, Look::There)?;
        return Some(t);
    }
    if let Some(c) = cap(p, r"(?:is |are )?revealed (?:for|during) (?:an?|your) (drive|damage) check\b") {
        if c[0].contains(" for a") && w.any { return None; }
        let mut t = if w.any { let mut x = begin(&["revealed"], w, Look::There)?; x.when.push(Cond::EvMine(Side::Me)); x } else { Trigger { on: vec!["revealed"], zones: vec!["trigger"], ..Default::default() } };
        t.when.push(Cond::EvByWord(if c[1] == "drive" { "drive" } else { "damage" }));
        details(p, &mut t, Look::There)?;
        return Some(t);
    }
    None
}

fn hit_whom(p: &mut P, t: &mut Trigger, w: &Who) -> Option<()> {
    if p.is(r" (?:an? |your opponent's )") {
        let whose = p.s;
        let (f, h) = filter(p)?;
        let _ = whose;
        t.when.push(Cond::EvTarget { vg_only: h == Head::Van, filter: f });
        if h == Head::Rear { t.when.push(Cond::Not(Box::new(Cond::EvTarget { vg_only: true, filter: Default::default() }))); }
    }
    if let Some(c) = cap(p, r" while (?:(not|being) )?boosted\b") {
        if w.any || p.s.starts_with(" by") { return None; }
        t.when.push(if c[1] == "not" { Cond::Not(Box::new(Cond::SelfBoosted)) } else { Cond::SelfBoosted });
    }
    details(p, t, Look::There)
}

const CIRCLES: &str = r"\(((?:VC|RC|GC)(?:/(?:VC|RC|GC))*)\)";

/// "is placed on ...", "is put on (GC) ..."
fn placed(p: &mut P, w: &Who) -> Option<Trigger> {
    let mut t;
    if let Some(c) = cap(p, r"(?:is |are )?(placed|put|ridden from an?|called)\b") {
        t = begin(&["placed"], w, Look::There)?;
        if c[1].starts_with("ridden") { p.is(r"\s+"); let (f, _) = filter(p)?; t.when.extend([Cond::EvByWord("ride"), Cond::EvBy(f)]); }
        else if c[1] == "called" { t.when.push(Cond::Not(Box::new(Cond::EvByWord("ride")))); }
        if p.is(r" in the trigger zone\b") {
            if w.any { return None; }
            return Some(Trigger { on: vec!["revealed"], zones: vec!["trigger"], ..Default::default() });
        }
        let mut dest: Vec<Zone> = Vec::new();
        loop {
            if p.is(r" on (?:this unit's circle|the (?:\(RC\)|circle) this unit is on)\b") {
                if !w.any || t.on != ["placed"] { return None; }
                t.on = vec!["covered"];
                dest.push(Zone::RC);
                continue;
            }
            if let Some(c) = cap(p, &format!(r" on (?:(an?|an open|the|your|your opponent's|another) )?(?:(front|back) row )?(?:(left|right|center) )?{}(?: or {})?", CIRCLES, CIRCLES)) {
                if !dest.is_empty() { return None; }
                for z in c[4].split('/').chain(c[5].split('/')).filter(|z| !z.is_empty()) { dest.push(match z { "vc" => Zone::VC, "rc" => Zone::RC, _ => Zone::GC }); }
                if c[1].starts_with("your") { let s = whose(&c[1]); if w.any { if w.me.is_some_and(|m| m != s) { return None; } t.when.push(Cond::EvMine(s)); } else if s == Side::Opp { return None; } }
                // a circle without a player named is one of your own
                else if w.any && w.me.is_none() && !w.or_self { t.when.push(Cond::EvMine(Side::Me)); }
                // "another (RC) in the same column as this unit": not this unit's own
                if c[1] == "another" && w.any { t.when.push(Cond::EvCard(CardFilter { other: true, ..Default::default() })); }
                if !c[2].is_empty() || !c[3].is_empty() {
                    if dest != [Zone::RC] { return None; }
                    let front = if c[2].is_empty() { None } else { Some(c[2] == "front") };
                    let mut f = CardFilter { front, ..Default::default() };
                    match c[3].as_str() { "" => {} "left" => f.side = Some('L'), "right" => f.side = Some('R'), _ if front == Some(true) => return None, _ => f.circle = Some("BC".into()) }
                    t.when.push(Cond::EvCard(f));
                }
                if let Some(c) = p.m(r" with (?:an? )?(?:(?-i:([A-Z][\w']+(?: [A-Z][\w']+)*)) )?token(?: units?)?(?: that has power (\d+) or greater)?\b") {
                    t.when.push(Cond::EvOverToken(Some(c[1].to_lowercase()).filter(|n| !n.is_empty()), c[2].parse().unwrap_or(0)));
                } else if let Some(c) = p.m(r" with an? (?-i:([A-Z]\w+(?: [A-Z]\w+)*)) marker\b") {
                    t.when.push(Cond::EvCard(CardFilter { marker: Some(c[1].to_lowercase()), ..Default::default() }));
                } else if p.is(r" with your (?:other )?") {
                    let (f, h) = filter(p)?;
                    if h != Head::Rear || f.power_min.is_some() || !f.states.is_empty() || f.rest.is_some() { return None; }
                    t.when.push(Cond::EvOver(f));
                }
                continue;
            }
            if p.is(r" by riding\b") { t.when.push(Cond::EvByWord("ride")); if p.is(r" from (?:an? )?") { let (f, _) = filter(p)?; t.when.push(Cond::EvBy(f)); } continue; }
            if p.is(r" and rides an? ") { let (f, _) = filter(p)?; t.when.extend([Cond::EvByWord("ride"), Cond::EvBy(f)]); continue; }
            if let Some(c) = cap(p, r" by (?:the )?(?:\[|<)(overdress|xoverdress)(?:\]|>)(?: ability)?") { t.when.push(Cond::EvByWord(if c[1] == "overdress" { "overdress" } else { "xoverdress" })); continue; }
            if p.is(r" (?:due to|by) time leap\b") { t.when.push(Cond::EvWas("time leap".into())); continue; }
            if let Some(c) = cap(p, r" in (?:the (front|back) row of )?the same column as this unit\b") { if !w.any { return None; } t.when.push(Cond::EvCard(CardFilter { same_column: true, front: if c[1].is_empty() { None } else { Some(c[1] == "front") }, ..Default::default() })); continue; }
            let at = p.s;
            details(p, &mut t, Look::Placed)?;
            if p.s == at { break; }
        }
        // "put" without a circle is about another zone
        if dest.is_empty() && (c[1] == "put" || c[1] == "called") { return None; }
        if dest.contains(&Zone::GC) && c[1] == "put" { t.on.extend(["intercept", "to_guard"]); }
        if !dest.is_empty() {
            if !w.any { t.zones = dest.iter().map(|z| match z { Zone::VC => "VC", Zone::RC => "RC", _ => "GC" }).collect(); }
            t.when.push(Cond::EvCardOn(dest));
        }
        // "put into your drop" and the like read so far only as "placed"
        if cached(r"(?i)^ (?:in|on|to|into|onto|as|under)\b").is_match(p.s) { return None; }
        return Some(t);
    }
    None
}

/// Cards that left for another zone: retired, discarded, bound, put into the soul ...
fn gone(p: &mut P, w: &Who) -> Option<Trigger> {
    let c = cap(p, r"(?:is |are |was )?(retired|discarded|bound|put|placed|returned|\[soul-blast\])\b")?;
    let word = c[1].as_str();
    // cards that did not come from the field are looked at where they are now
    let look = if word == "retired" || (w.rear || !w.f.states.is_empty()) && word != "discarded" { Look::Gone } else { Look::There };
    let mut t = begin(&[match word { "retired" => "retired", "discarded" => "discarded", _ => "put" }], w, look)?;
    let own = |t: &mut Trigger, z: Vec<Zone>| if !w.any { t.zones = z.iter().map(|z| z.key()).collect(); };
    if word == "[soul-blast]" { t.when.extend([Cond::EvFrom(vec![Zone::Soul]), Cond::EvTo(vec![Zone::Drop])]); let n = t.when.len(); details(p, &mut t, Look::Gone)?; if t.when.len() == n { return None; } return Some(t); }
    if word == "retired" { own(&mut t, vec![Zone::Drop]); }
    if word == "discarded" { own(&mut t, vec![Zone::Drop]); if !cached(r"(?i)^ from (?:your )?hand\b").is_match(p.s) { return None; } }
    if word == "bound" { own(&mut t, vec![Zone::Bind]); t.when.push(Cond::EvTo(vec![Zone::Bind])); }
    let mut to = matches!(word, "retired" | "discarded" | "bound");
    loop {
        if !to {
            if let Some(c) = p.m(&format!(r" (?:face up )?(?:in|on|to|into|onto)(?:to)? (?:your |their |the )?(?:(?:top|bottom) of (?:your|their|the) )?{}(?: face up)?", ZLIST)) {
                let z = from_tags(&c[1]);
                if z.is_empty() || z.iter().any(|z| matches!(z, Zone::VC | Zone::RC | Zone::GC)) { return None; }
                // cards in a deck do nothing by themselves
                if !w.any && z.contains(&Zone::Deck) { return None; }
                own(&mut t, z.clone());
                t.when.push(Cond::EvTo(z));
                to = true;
                continue;
            }
        }
        if word == "discarded" {
            if p.is(r" for the cost of calling ") {
                let f = if p.is(r"an? \[g guardian\]") { None } else { let (f, _) = filter(p)?; p.is(r" from (?:the |your )?g zone"); Some(f) };
                t.when.push(Cond::EvByWord("gguard"));
                if let Some(f) = f { t.when.push(Cond::EvBy(f)); }
                continue;
            }
            if let Some(c) = cap(p, r" (?:while|for) (riding|the cost of riding|paying the cost (?:of|for) (?:riding|\[stride\])|the cost (?:of|for) \[stride\])") {
                let mut v = vec![];
                let mut one = |p: &mut P, c: &str| -> Option<()> {
                    let mut x = vec![Cond::EvByWord(if c.contains("stride") { "stride" } else { "ride" })];
                    if !c.contains("stride") { if p.is(r" an? ") { let (f, _) = filter(p)?; x.push(Cond::EvBy(f)); } p.is(r" from (?:the |your )?ride deck"); }
                    v.push(Cond::All(x));
                    Some(())
                };
                one(p, &c[1])?;
                if let Some(c) = cap(p, r" or (?:while )?(paying the cost (?:of|for) (?:riding|\[stride\])|riding)") { one(p, &c[1])?; }
                t.when.push(Cond::Any(v));
                continue;
            }
        }
        let at = p.s;
        details(p, &mut t, Look::Gone)?;
        if p.s == at { break; }
    }
    to.then_some(t)
}

/// Details that fit most events. Stops at the first thing it does not know.
fn details(p: &mut P, t: &mut Trigger, look: Look) -> Option<()> {
    loop {
        let at = p.s;
        if look != Look::There {
            if let Some(c) = cap(p, r" from (?:an? |the |your )?(front|back) row(?: \(RC\)| rear-guard circle)?(?: (in the same column as this unit))?") { t.when.push(Cond::EvWas(c[1].clone())); if !c[2].is_empty() { t.when.push(Cond::EvWasColumn); } continue; }
            if let Some(c) = p.m(&format!(r"( other than)? from (?:your |their |the |an? )?{}(?:(?: or|/) (?:from )?(?:your |their |the )?{})?", ZLIST, ZLIST)) {
                let mut v = from_tags(&c[2]);
                if !c[3].is_empty() { v.extend(from_tags(&c[3])); }
                if v.is_empty() { return None; }
                if p.is(r"(?: zone)? with\b") { return None; }
                let k = Cond::EvFrom(v);
                t.when.push(if c[1].is_empty() { k } else { Cond::Not(Box::new(k)) });
                continue;
            }
        }
        if made(p, t)? { continue; }
        if during(p, t)? { continue; }
        p.s = at;
        return Some(());
    }
}

/// " by the ability of your vanguard with ...", " for the effect or cost of your card"
fn made(p: &mut P, t: &mut Trigger) -> Option<bool> {
    let at = p.s;
    let parts = |word: &str, who: Option<Side>, f: CardFilter| {
        let mut v = Vec::new();
        if word.contains("effect") || word.contains("abilit") { v.push(Cond::EvCause(who, f.clone())); }
        if word.contains("cost") || word.contains("abilit") { v.push(Cond::EvCost(who, f, false)); }
        if v.len() == 1 { v.remove(0) } else { Cond::Any(v) }
    };
    const WHAT: &str = r"(effects? or costs?|costs? or effects?|abilit(?:y|ies)|effects?|costs?)";
    if p.is(r" by this unit(?:'s (?:ability|effect))?") {
        t.when.push(parts("ability", None, CardFilter { is_self: true, ..Default::default() }));
        return Some(true);
    }
    if p.is(r" for the cost of this unit's ability") { t.when.push(Cond::EvCost(None, CardFilter { is_self: true, ..Default::default() }, false)); return Some(true); }
    // Hollow retires its own unit at the end of the turn (14.35)
    if !t.any && p.is(r" due to the effect of the hollow ability") { t.when.extend([Cond::EvWas("hollowed".into()), Cond::EvCause(None, CardFilter { is_self: true, ..Default::default() }), Cond::Phase("end", true)]); return Some(true); }
    // "by a card effect", "due to card effects", "by a card's cost"
    if let Some(c) = cap(p, &format!(r" (?:by|due to|for) (?:an? |any |the |either player's )?(?:cards?(?:'s?)? )?{}(?: of (?:an? )?cards?)?(,|\b)", WHAT)) {
        if p.s.starts_with(" of ") || p.s.starts_with(" from ") { p.s = at; } else {
            if c[2] == "," { p.s = &at[at.len() - p.s.len() - 1..]; }
            t.when.push(parts(&c[1], None, Default::default()));
            return Some(true);
        }
    }
    if let Some(c) = cap(p, &format!(r" (?:by|due to|for) (?:the |an )?{} (?:of|from) (?:the ability of )?(one of your opponent's|one of your other|one of your|your opponent's|your other|your|an?|another|the) ", WHAT)) {
        let who = if c[2].contains("opponent") { Some(Side::Opp) } else if c[2].contains("your") { Some(Side::Me) } else { None };
        // "the hollow ability" is not a card
        if c[2] == "the" { p.s = at; return Some(false); }
        let (mut f, h) = filter(p)?;
        if c[2].contains("other") { f.other = true; }
        let f = on_vc(f, h)?;
        // "for the cost of your card's ability"
        let f2 = p.m(r"'s abilit(?:y|ies)\b").is_some();
        if p.is(r" in your order zone\b") { t.when.push(Cond::EvCause(None, CardFilter { kind: Some(Kind::Order), ..Default::default() })); }
        let _ = f2;
        t.when.push(parts(&c[1], who, f));
        return Some(true);
    }
    if let Some(c) = cap(p, r" (?:by|due to|for) (your opponent's|your other|your|an?|another) ") {
        let who = if c[1].contains("opponent") { Some(Side::Opp) } else if c[1].contains("your") { Some(Side::Me) } else { None };
        if let Some((mut f, h)) = filter(p) {
            if let Some(k) = cap(p, &format!(r"(?:'s?)? {}", WHAT)) {
                if c[1].contains("other") { f.other = true; }
                t.when.push(parts(&k[1], who, on_vc(f, h)?));
                return Some(true);
            }
        }
        p.s = at;
    }
    Some(false)
}

/// " during your battle phase", " during the battle your vanguard was attacked by ..."
fn during(p: &mut P, t: &mut Trigger) -> Option<bool> {
    let at = p.s;
    if let Some(c) = cap(p, r" during the turn (?:that|when) (your vanguard|this unit) \[legion\]") { t.when.push(legion_turn(c[1].starts_with("this"))); return Some(true); }
    if p.is(r" by soul-charge\b") { t.when.push(Cond::EvWas("soul-charge".into())); return Some(true); }
    if let Some(c) = cap(p, r"( other than)? during (?:(your|your opponent's|the|each|each player's|any player's) )?(?:turn's )?(turn|main phase|battle phase|ride phase|end phase)( or (?:your )?(?:main|battle|ride) phase)?\b") {
        let ph = |s: &str| if s.contains("main") { "main" } else if s.contains("battle") { "battle" } else if s.contains("ride") { "ride" } else { "end" };
        let mut v = Vec::new();
        let mine = if c[2] == "your" { Some(Cond::MyTurn) } else if c[2].contains("opponent") { Some(Cond::OppTurn) } else { None };
        // "during your turn's battle phase"
        let named = c[3] != "turn";
        if c[2].is_empty() && (!named || c[1].is_empty()) || !named && c[2] != "your" && c[2] != "your opponent's" { p.s = at; return Some(false); }
        v.extend(mine);
        if named {
            let a = Cond::Phase(ph(&c[3]), true);
            v.push(if c[4].is_empty() { a } else { Cond::Any(vec![a, Cond::Phase(ph(&c[4]), true)]) });
        }
        if c[1].is_empty() { t.when.extend(v); } else { t.when.push(Cond::Not(Box::new(Cond::All(v)))); }
        return Some(true);
    }
    if p.is(r" (?:during|for) (?:the|a) battle (?:that |in which |when )?") {
        if let Some(c) = cap(p, r"this unit (attacked or boosted|attacked|boosted)\b") {
            let (a, b) = (Cond::InBattle { boosting: false }, Cond::InBattle { boosting: true });
            t.when.push(match c[1].as_str() { "attacked" => a, "boosted" => b, _ => Cond::Any(vec![a, b]) });
            if p.is(r" (?:an? |your opponent's )") {
                let (f, h) = filter(p)?;
                // what a booster boosted is the attacker; what an attacker attacked is the target
                if c[1] == "attacked" { t.when.push(Cond::AttackedIs { who: Side::Opp, filter: on_vc(f, h)? }); } else if c[1] == "boosted" { t.when.push(Cond::AttackerIs { who: Side::Me, filter: on_vc(f, h)? }); } else { return None; }
            }
            return Some(true);
        }
        let c = cap(p, r"(your opponent's|your other|your) ")?;
        let side = whose(&c[1]);
        let (mut f, h) = filter(p)?;
        if c[1].contains("other") { f.other = true; }
        let f = on_vc(f, h)?;
        if p.is(r" (?:was|were|is) attacked\b") {
            t.when.push(Cond::AttackedIs { who: side, filter: f });
            if p.is(r" by (?:an? |your opponent's |your )") { let (f, h) = filter(p)?; t.when.push(Cond::AttackerIs { who: if side == Side::Me { Side::Opp } else { Side::Me }, filter: on_vc(f, h)? }); }
        } else {
            p.m(r" attack(?:ed|s)\b")?;
            t.when.push(Cond::AttackerIs { who: side, filter: f });
            if p.is(r" (?:an? |your )vanguard\b") { t.when.push(Cond::AttackingVanguard); }
        }
        return Some(true);
    }
    Some(false)
}

/// Timings that do not start with the card they are about.
fn special(p: &mut P) -> Option<Trigger> {
    let me = |on: &'static str| Trigger { on: vec![on], any: true, when: vec![Cond::EvMine(Side::Me)], ..Default::default() };
    let none = Who { any: true, ..Default::default() };
    if p.is(r"you draw a card\b") { let mut t = me("drew"); details(p, &mut t, Look::There)?; return Some(t); }
    if p.is(r"you \[counter-blast\]") { return Some(me("counter_blast")); }
    if p.is(r"a card is put into your trigger zone\b") { return Some(me("revealed")); }
    if p.is(r"your opponent intercepts\b") { return Some(Trigger { on: vec!["intercept"], any: true, about_other: true, when: vec![Cond::EvMine(Side::Opp)], ..Default::default() }); }
    if p.is(r"your opponent (?:put|puts|places|placed) a unit on (?:their |the )?\(GC\)") {
        let mut t = Trigger { on: vec!["placed", "intercept", "to_guard"], any: true, about_other: true, when: vec![Cond::EvMine(Side::Opp), Cond::EvCardOn(vec![Zone::GC])], ..Default::default() };
        details(p, &mut t, Look::There)?;
        return Some(t);
    }
    if p.is(r"you \[?soul-blast 4\]? or more(?: cards)? at the same time for the cost of ") {
        let mut t = me("soul_blast4");
        t.about_other = true;
        if p.is(r"the ability of your ") { let (f, h) = filter(p)?; t.when.push(Cond::EvCard(on_vc(f, h)?)); }
        else { p.m(r"your ")?; let (f, h) = filter(p)?; p.m(r"'s abilit(?:y|ies)\b")?; t.when.push(Cond::EvCard(on_vc(f, h)?)); }
        return Some(t);
    }
    if let Some(c) = cap(p, r"you play an? ") {
        let _ = c;
        let mut t = me("played");
        t.about_other = true;
        let (f, _) = filter(p)?;
        t.when.push(Cond::EvCard(f));
        details(p, &mut t, Look::There)?;
        return Some(t);
    }
    if p.is(r"(?:the|a|an) ") {
        let save = p.s;
        if let Some((f, _)) = filter(p) {
            if p.is(r" you played from (?:your )?hand is put into (?:your|the) order zone\b") {
                let mut t = me("set_order");
                t.about_other = true;
                t.when.extend([Cond::EvCard(f), Cond::EvFrom(vec![Zone::Hand])]);
                return Some(t);
            }
        }
        p.s = save;
        // "an attack hits a vanguard during the battle this unit attacked or boosted"
        if let Some(c) = cap(p, r"attack (hits|does not hit)\b") {
            let mut t = Trigger { on: vec![if c[1] == "hits" { "hit" } else { "not_hit" }], any: true, ..Default::default() };
            hit_whom(p, &mut t, &none)?;
            return Some(t);
        }
        // "the attack of your unit with ... hits", "the attack by a unit dominated by you hits"
        if p.is(r"attack (?:of|by) ") {
            let w = who(p).filter(|w| w.any)?;
            let c = cap(p, r" (hits|does not hit|did not hit)\b")?;
            let mut t = begin(&[if c[1] == "hits" { "hit" } else { "not_hit" }], &w, Look::There)?;
            hit_whom(p, &mut t, &w)?;
            return Some(t);
        }
        // "the rear-guard's attack this unit boosted hits", "the attack boosted by this unit hits"
        if let Some(c) = cap(p, r"(?:(vanguard|rear-guard)'s )?attack (?:that )?(?:this unit|it) boosted |attack boosted by this unit ") {
            let mut t = Trigger { on: vec!["hit"], any: true, about_other: false, when: vec![Cond::InBattle { boosting: true }], ..Default::default() };
            match c.get(1).map(String::as_str) { Some("vanguard") => t.when.push(Cond::EvCardOn(vec![Zone::VC])), Some("rear-guard") => t.when.push(Cond::EvCardOn(vec![Zone::RC])), _ => {} }
            if !p.s.starts_with("hits") {
                let w = who(p).filter(|w| w.any)?;
                t.when.extend(about(&w, Look::There)?);
                p.m(r" ")?;
            }
            p.m(r"hits\b")?;
            hit_whom(p, &mut t, &none)?;
            return Some(t);
        }
        return None;
    }
    if p.is(r"its attack or the attack (?:that )?it boosted hits\b") {
        let mut t = Trigger { on: vec!["hit"], any: true, when: vec![Cond::Any(vec![Cond::EvSelf, Cond::InBattle { boosting: true }])], ..Default::default() };
        hit_whom(p, &mut t, &none)?;
        return Some(t);
    }
    if let Some(c) = cap(p, r"(your|this unit's) (?:vanguard's )?(drive|damage) check reveals ") {
        let word = if c[2] == "drive" { "drive" } else { "damage" };
        if p.is(r"this card\b") {
            return Some(Trigger { on: vec!["revealed"], zones: vec!["trigger"], when: vec![Cond::EvByWord(word)], ..Default::default() });
        }
        let mut t = me("revealed");
        t.about_other = true;
        t.when.push(Cond::EvByWord(word));
        if c[1].starts_with("this") { t.when.push(Cond::InBattle { boosting: false }); }
        if let Some(c) = cap(p, r"an? \[(critical|draw|heal|front|over|stand)\]") {
            t.when.push(Cond::EvCard(CardFilter { trigger: Some(match c[1].as_str() { "critical" => TriggerType::Crit, "draw" => TriggerType::Draw, "heal" => TriggerType::Heal, "front" => TriggerType::Front, "stand" => TriggerType::Stand, _ => TriggerType::Over }), ..Default::default() }));
        } else {
            p.m(r"an? ")?;
            let (f, _) = filter(p)?;
            // the unit named must stand on the circle; an unnamed clause would change who qualifies
            t.when.push(Cond::EvCard(f));
        }
        details(p, &mut t, Look::There)?;
        return Some(t);
    }
    // "your "X" is played from hand and put in the order zone"
    if p.is(r"your ") {
        let (f, _) = filter(p)?;
        p.m(r" is played from hand and put in(?:to)? (?:your|the) order zone\b")?;
        let mut t = me("set_order");
        t.about_other = true;
        t.when.extend([Cond::EvCard(f), Cond::EvFrom(vec![Zone::Hand])]);
        return Some(t);
    }
    None
}

/// "At the end of the battle your ... attacked ..."
fn battle_ends(p: &mut P) -> Option<Trigger> {
    p.m(r"at the (?:end|beginning of the close step) of the battle (?:that |in which |when )?")?;
    let save = p.s;
    if p.is(r"an? ") {
        if let Some((f, _)) = filter(p) {
            if p.is(r" was revealed for your drive check\b") { return Some(Trigger { on: vec!["battle_end"], any: true, when: vec![Cond::EvMine(Side::Me), Cond::BattleReveal { filter: f, n: 1 }], ..Default::default() }); }
        }
        p.s = save;
    }
    let w = who(p)?;
    p.is(r"\s+");
    if let Some(c) = cap(p, r"(attacked or boosted|attacked|boosted)\b") {
        let on: &[&'static str] = match c[1].as_str() { "attacked" => &["battle_end"], "boosted" => &["boost_end"], _ => &["battle_end", "boost_end"] };
        let mut t = begin(on, &w, Look::There)?;
        if c[1] == "boosted" {
            if p.is(r" (?:an? |your )") || p.s.starts_with(" \"") {
                p.is(r" ");
                let (f, h) = filter(p)?;
                t.when.push(Cond::EvBoosted { vg_only: h == Head::Van, filter: f });
                if h == Head::Rear { t.when.push(Cond::Not(Box::new(Cond::EvBoosted { vg_only: true, filter: Default::default() }))); }
            }
            details(p, &mut t, Look::There)?;
        } else if c[1] == "attacked" { hit_whom(p, &mut t, &w)?; } else { details(p, &mut t, Look::There)?; }
        return Some(t);
    }
    if p.is(r"(?:was|is|were) attacked\b") {
        let mut f = w.f.clone();
        if !w.any { if !w.own_state.is_empty() { return None; } f.is_self = true; }
        if w.van { f.circle = Some("VC".into()); }
        if w.me == Some(Side::Opp) || w.or_self || w.guard || w.rear { return None; }
        let mut t = Trigger { on: vec!["battle_end"], any: true, when: vec![Cond::EvMine(Side::Opp), Cond::AttackedIs { who: Side::Me, filter: f }], ..Default::default() };
        if p.is(r" by (?:an? |your opponent's )") { let (f, h) = filter(p)?; t.when.push(Cond::EvCard(on_vc(f, h)?)); if h == Head::Rear { t.when.push(Cond::EvCardOn(vec![Zone::RC])); } }
        if p.is(r" and was not hit\b") { t.when.push(Cond::AttackHit(false)); }
        return Some(t);
    }
    if p.is(r"was boosted\b") {
        let mut t = begin(&["battle_end"], &w, Look::There)?;
        let mut f = CardFilter::default();
        if p.is(r" by (?:an? |your )") { f = filter(p)?.0; }
        f.booster = true;
        t.when.push(count(Side::Me, Zone::Field, f, Cmp::Ge, 1));
        return Some(t);
    }
    None
}

/// "At the beginning of the guard step (of the battle) that your ... is attacked"
fn guard_step(p: &mut P) -> Option<Trigger> {
    if p.is(r"at the (?:beginning|start) of your drive step\b") { return Some(Trigger { on: vec!["drive_step"], any: true, when: vec![Cond::InBattle { boosting: false }], ..Default::default() }); }
    let c = p.m(r"at the (?:beginning|start) of (?:the )?(guard|drive|damage) step (?:of (?:the|a) battle )?(?:that |in which |when )?")?;
    let on = match c[1].to_lowercase().as_str() { "guard" => "guard_step", "drive" => "drive_step", _ => "damage_step" };
    let w = who(p)?;
    p.is(r"\s+");
    if p.is(r"(?:is|was)(?: being)? attacked\b") {
        let mut t = begin(&[on], &w, Look::There)?;
        if p.is(r" by (?:an? |your opponent's )") { let (f, h) = filter(p)?; t.when.push(Cond::EvBy(on_vc(f, h)?)); }
        return Some(t);
    }
    if w.any || !w.own_state.is_empty() { return None; }
    p.m(r"attacked\b|attacks\b")?;
    let mut t = Trigger { on: vec![on], any: true, when: vec![Cond::InBattle { boosting: false }], ..Default::default() };
    if p.is(r" (?:an? |your opponent's )vanguard\b") { if p.s.starts_with(" with") { return None; } t.when.push(Cond::AttackingVanguard); }
    Some(t)
}
