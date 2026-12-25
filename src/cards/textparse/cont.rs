//! [CONT] abilities: what holds for as long as the card is there.
//!
//! Every sentence is read on its own. One that cannot be read is left to the
//! player; the others still work.
use super::*;

/// "by your card's ability", "by the ability of your vanguard with ..."
fn by_whom(p: &mut P) -> Option<PastBy> {
    let at = p.s;
    let same = CardFilter { same_name_as_self: true, ..Default::default() };
    if p.is(r" (?:by|due to) (?:the )?(?:ability|effect)s? of your cards?\b") { return Some(PastBy::Mine); }
    if p.is(r" (?:by|due to) (?:the )?(?:ability|effect)s? of a card with the same card name as this (?:unit|card)\b") { return Some(PastBy::Card { filter: same, vg: false }); }
    if p.is(r" (?:by|due to) (?:the )?(?:ability|effect) of your ") {
        if let Some((filter, h)) = filter(p) { return Some(PastBy::Card { filter, vg: h == Head::Van }); }
        p.s = at;
        return None;
    }
    if p.is(r" (?:by|due to) your vanguard's (?:ability|effect)") { return Some(PastBy::MyVg); }
    if p.is(r" (?:by|due to) your cards?(?:'s?)? (?:abilit(?:y|ies)|effects?)") { return Some(PastBy::Mine); }
    if p.is(r" (?:by|due to) (?:an? )?(?:cards?(?:'s?)? )?(?:abilit(?:y|ies)|effects?)\b") { return Some(PastBy::Effect); }
    if cached(r"(?i)^ (?:by|due to) ").is_match(p.s) { return None; }
    Some(PastBy::Any)
}

/// "this turn", "during the battle phase this turn", "this battle"
fn when_past(p: &mut P, q: &mut PastQuery) -> Option<()> {
    if p.is(r" (?:during )?(?:this|that) battle\b") { q.battle = true; return Some(()); }
    if let Some(c) = p.m(r" during (?:the |your )?(battle|ride|main|end) phase\b") { q.phase = Some(match c[1].to_lowercase().as_str() { "battle" => "battle", "ride" => "ride", "main" => "main", _ => "end" }); }
    p.m(r" (?:during )?this turn\b").map(|_| ())
}

/// "two or more of your rear-guards were called by your card's ability this turn"
fn past_query(p: &mut P) -> Option<(PastQuery, usize, Cmp)> {
    let begin = p.s;
    let (mut n, mut cmp) = (1, Cmp::Ge);
    let mut none = false;
    p.is(r"a total of |total of ");
    if let Some(c) = p.m(&format!(r"{} or (more|less)(?: new)? (?:of )?", NUM)) { n = parse_num(&c[1])?; if c[2].eq_ignore_ascii_case("less") { cmp = Cmp::Le; } }
    let mut other = false;
    let this = n == 1 && p.is(r"this unit\b");
    let mut who = if this { Some(Side::Me) } else if n == 1 && p.is(r"no ") { none = true; None } else if n == 1 && p.is(r"none of your ") { none = true; Some(Side::Me) } else {
        match p.m(r"(your or your opponent's|your opponent's|any player's|your other|your|another|an?)(?: new)? ") { Some(c) => match c[1].to_lowercase().as_str() { "your opponent's" => Some(Side::Opp), "your" => Some(Side::Me), "your other" => { other = true; Some(Side::Me) }, "another" => { other = true; None }, _ => None }, None if n > 1 => None, None => return None }
    };
    let at = p.s;
    if let Some(c) = p.m(r"(drive check|damage check|drive check or damage check|damage check or drive check) revealed an? ") {
        let (f, _) = filter(p)?;
        let w = c[1].to_lowercase();
        let mut to = Vec::new();
        if w.contains("drive") { to.push("drive"); }
        if w.contains("damage") { to.push("damage"); }
        p.m(r" (?:during )?this turn\b")?;
        return Some((PastQuery { what: "revealed", who, filter: f, to, ..Default::default() }, n, cmp));
    }
    p.s = at;
    let (mut f, h) = if this { (CardFilter { is_self: true, ..Default::default() }, Head::Unit) } else { filter(p)? };
    f.other |= other;
    let mut q = PastQuery { what: "put", who, filter: f, ..Default::default() };
    if p.is(r" intercepted") { q.what = "intercept"; p.m(r" (?:during )?this turn\b")?; return Some((q, n, cmp)); }
    let seat = |h: Head| match h { Head::Rear => vec!["RC"], Head::Van => vec!["VC"], _ => vec![] };
    // what units did, and how often
    if n == 1 && !none {
        let times = format!(r"(?: (?:a total of )?{} or more times(?: in total)?)?", NUM);
        for (re, what) in [(r"(?: (did not))? attack(?:ed)?", "attack"), (r" was( not)? attacked", "attacked"), (r"()'s attack hit", "hit"), (r"(?: (did not))? boost(?:ed)?", "boost"), (r" was( not)? boosted", "boosted")] {
            let here = p.s;
            if let Some(c) = p.m(&format!("{}{}", re, times)) {
                if when_past(p, &mut q).is_some() {
                    (q.what, q.from) = (what, seat(h));
                    if !c[1].is_empty() { if !c[2].is_empty() { return None; } return Some((q, 0, Cmp::Eq)); }
                    return Some((q, if c[2].is_empty() { 1 } else { parse_num(&c[2])? }, Cmp::Ge));
                }
                p.s = here;
            }
        }
        if let Some(c) = p.m(r"(?: (did not))? \[?stand\]?|( was) \[?stand\]?") {
            q.by = by_whom(p)?;
            when_past(p, &mut q)?;
            (q.what, q.from) = ("stood", seat(h));
            return Some(if c[1].is_empty() { (q, 1, Cmp::Ge) } else { (q, 0, Cmp::Eq) });
        }
    }
    let no = !p.m(r" (?:was|were|is|are|has been|have been)( not)?")?[1].is_empty() || none;
    if no { if n > 1 || cmp != Cmp::Ge { return None; } (n, cmp) = (0, Cmp::Eq); }
    let new = p.is(r" newly");
    let home = |h: Head| match h { Head::Rear => vec!["RC"], Head::Van => vec!["VC"], Head::Unit => vec!["RC", "VC"], _ => vec![] };
    if p.is(r" returned to (?:their |your |the )?hand(?: from \(RC\))?") { q.from = home(h); q.to = vec!["hand"]; }
    else if let Some(c) = p.m(r" put (?:in|into) (any player's|your opponent's|your|their|the)(?: new)? damage(?: zone)?") {
        who = match c[1].to_lowercase().as_str() { "your opponent's" => Some(Side::Opp), "your" => Some(Side::Me), _ => None };
        q.who = who; q.to = vec!["damage"];
    }
    else if p.is(r" discarded(?: from (?:your )?hand)?") { q.from = vec!["hand"]; q.to = vec!["drop"]; }
    else if let Some(c) = p.m(r" (?:(put)|(bound)|(returned))(?: from (?:your |the )?(deck|drop|order zone|soul|hand|bind|damage|\(RC\)))?(?: (?:in|in ?to|to) (?:your |the )?(drop|soul|memory|order zone|bind|deck|hand)(?: zone)?)?(?: from (?:your |the )?(deck|drop|order zone|soul|hand|bind|\(RC\)))?") {
        let z = |s: &str| match s.to_lowercase().as_str() { "(rc)" => "RC", "order zone" => "order", "drop" => "drop", "soul" => "soul", "memory" => "memory", "bind" => "bind", "deck" => "deck", "hand" => "hand", "damage" => "damage", _ => "" };
        let to = if c[2].is_empty() { z(&c[5]) } else { "bind" };
        if to.is_empty() { return None; }
        q.to = vec![to];
        q.from = [z(&c[4]), z(&c[6])].into_iter().filter(|x| !x.is_empty()).collect();
        // a rear-guard put into the drop was on a circle
        if q.from.is_empty() { q.from = home(h); }
    }
    else if let Some(c) = p.m(r" (?:called|placed)(?: (?:on|to) (?:your )?\(RC\))?(?: from (?:your |the )?(deck|drop|order zone|soul|hand|bind|damage))?") {
        q.to = if h == Head::Van { vec!["VC"] } else { vec!["RC"] };
        if h == Head::Unit && !c[0].contains("(RC)") && !c[0].contains("(rc)") { q.to.push("VC"); }
        if !c[1].is_empty() { q.from = vec![match c[1].to_lowercase().as_str() { "order zone" => "order", "drop" => "drop", "soul" => "soul", "bind" => "bind", "deck" => "deck", "hand" => "hand", _ => "damage" }]; }
        else if h != Head::Van { q.not_from = Some("RC"); }
    }
    else if p.is(r" retired(?: from \(RC\))?") { q.what = "retired"; }
    else if p.is(r" played") { q.what = "played"; }
    else { return None; }
    if new { return None; }
    if p.is(r" other than from (?:your )?hand") { q.not_from = Some("hand"); }
    q.by = by_whom(p)?;
    if q.what == "played" && q.by != PastBy::Any { return None; }
    when_past(p, &mut q)?;
    // what the card itself remembers says it better: it may have left and come back
    let mut same = P { s: begin };
    if this && odd_conds(&mut same).is_some() && same.s.len() <= p.s.len() { return None; }
    Some((q, n, cmp))
}

/// What a player did this turn.
fn player_past(p: &mut P) -> Option<Cond> {
    let turn = |p: &mut P| p.is(r" (?:during )?this turn\b");
    let not = |k: Cond, no: bool| if no { Cond::Not(Box::new(k)) } else { k };
    let start = p.s;
    if let Some(c) = p.m(r"(you|your opponent) (did not |have not )?play(?:ed)? (another|an?) ") {
        if let Some((mut f, _)) = filter(p) {
            f.other |= c[3].eq_ignore_ascii_case("another");
            if turn(p) { return Some(not(Cond::Past { q: PastQuery { what: "played", who: Some(if c[1].eq_ignore_ascii_case("you") { Side::Me } else { Side::Opp }), filter: f, ..Default::default() }, cmp: Cmp::Ge, n: 1 }, !c[2].is_empty())); }
        }
        p.s = start;
    }
    if p.is(r"no orders have been played this turn\b") { return Some(Cond::Past { q: PastQuery { what: "played", ..Default::default() }, cmp: Cmp::Eq, n: 0 }); }
    if p.is(r"your vanguard (?:sung|sang) a song this turn\b") { return Some(Cond::Past { q: PastQuery { what: "sung", who: Some(Side::Me), by: PastBy::MyVg, ..Default::default() }, cmp: Cmp::Ge, n: 1 }); }
    if let Some(c) = p.m(r"you (did not )?operated? an? ") {
        if let Some((f, _)) = filter(p) { if turn(p) { return Some(not(Cond::Past { q: PastQuery { what: "operated", who: Some(Side::Me), filter: f, ..Default::default() }, cmp: Cmp::Ge, n: 1 }, !c[1].is_empty())); } }
        p.s = start;
    }
    if let Some(c) = p.m(r"you (did not )?(?:did )?alchemagic(?: an order)? this turn\b") { return Some(Cond::TurnDid("alchemagic", c[1].is_empty())); }
    if p.is(r"(?:during alchemagic|this is part of alchemagic|it was alchemagic)\b") { return Some(Cond::Alchemagic); }
    if p.is(r"you did not normal ride or persona ride this turn\b") { return Some(Cond::TurnDid("normal ride", false)); }
    if p.is(r"you did not ride this turn\b") { return Some(Cond::TurnDid("ride", false)); }
    if p.is(r"you did not persona ride this turn\b") { return Some(Cond::Not(Box::new(Cond::PersonaRode))); }
    if let Some(c) = p.m(&format!(r"you (did not )?\[?soul-charged?\]?(?: (?:a total of )?{} or more cards)? this turn\b", NUM)) {
        return Some(not(Cond::Past { q: PastQuery { what: "put", who: Some(Side::Me), from: vec!["deck"], to: vec!["soul"], ..Default::default() }, cmp: Cmp::Ge, n: if c[2].is_empty() { 1 } else { parse_num(&c[2])? } }, !c[1].is_empty()));
    }
    None
}

fn place(s: &str) -> Option<Zone> {
    match s.to_uppercase().as_str() { "(GC)" => Some(Zone::GC), "(RC)" => Some(Zone::RC), "(VC)" => Some(Zone::VC), "(VC/RC)" | "(RC/VC)" => Some(Zone::Field), "CREST ZONE" => Some(Zone::Crest), _ => zone_word(s) }
}

/// "damage and rear-guards", "(GC) and front row (RC)": places taken together
fn pool(p: &mut P) -> Option<Vec<(Zone, Option<bool>)>> {
    const ONE: &str = r"(?:your |the )?(?:cards in your )?(units|rear-guards|front row \((?:RC|VC/RC)\)|\((?:VC|RC|GC|VC/RC)\)|hand|drop|soul|damage|bind|order zone)";
    let c = p.m(&format!(r"{ONE} and {ONE}\b|{ONE} and {ONE}"))?;
    let v: Vec<&String> = c[1..].iter().filter(|x| !x.is_empty()).collect();
    v.into_iter().map(|w| { let l = w.to_lowercase(); Some(match l.as_str() { "units" => (Zone::Field, None), "rear-guards" => (Zone::RC, None), x if x.starts_with("front row") => (if x.contains("vc") { Zone::Field } else { Zone::RC }, Some(true)), _ => (place(w)?, None) }) }).collect()
}
fn pool_parts(z: Vec<(Zone, Option<bool>)>, who: Side, f: &CardFilter) -> Vec<(Side, Zone, CardFilter)> { z.into_iter().map(|(z, front)| (who, z, CardFilter { front: front.or(f.front), ..f.clone() })).collect() }
/// "... in total from your (RC) and drop"
pub(super) fn pooled(p: &mut P, who: Side, f: &CardFilter) -> Option<Vec<(Side, Zone, CardFilter)>> {
    let at = p.s;
    if p.is(r"(?: in total)? (?:from|among|in) (?:your )?") { if let Some(z) = pool(p) { return Some(pool_parts(z, who, f)); } }
    p.s = at;
    None
}

/// "If ..., this card gets all of the following (according to the number of ...)": the conditions
/// for the lines below, what they are counted by, and what else the sentence says.
#[allow(clippy::type_complexity)]
pub(super) fn heading(body: &str) -> Option<(Vec<Cond>, Option<Per>, Option<String>)> {
    let m = cached(r"(?i)all of the (?:following|effects below)(?: abilities(?: are active)?)?").find(body)?;
    let (pre, post) = (&body[..m.start()], body[m.end()..].trim());
    let mut p = P::new(pre);
    let zone = p.m(r":?\s*(\((?:VC|RC|GC|VC/RC)\)):?\s*").map(|c| c[1].to_string());
    let mut cs = Vec::new();
    if let Some(z) = &zone { cs.push(Cond::SelfOn(vec![place(z)?])); }
    p.is(r":\s*");
    let list = sentences(p.s);
    let (first, last) = (list[..list.len() - 1].concat(), *list.last()?);
    let mut q = P::new(last);
    if q.is(r"then, ") { let mut b = P::new(list.get(list.len().checked_sub(2)?)?); if !leading_conds(&mut b, &mut cs) { return None; } }
    let at = q.s;
    if !leading_conds(&mut q, &mut cs) { return None; }
    let when = at[..at.len() - q.s.len()].to_string();
    let mut own = String::new();
    let mut rest = post.to_string();
    let per = if let Some(c) = cached(r"(?i)^(?:according to|depending on|based on) the (?:total )?number of ").find(post) {
        let mut r = P::new(&post[c.end()..]);
        let k = amount_of(&mut r)?;
        if !k.steady() || !r.done() { return None; }
        rest.clear();
        Some(k)
    } else { None };
    const GETS: &str = r"(?i)^(?:this (?:card|unit) (?:also )?gets|it (?:also )?gets)?\s*$";
    if !cached(GETS).is_match(q.s) {
        // "this unit gets Power+5000, and (if ..., it) gets"
        let c = cached(r"(?i)^(.+?)(?:, and |, | and )(if .+, )?(?:(?:it |this (?:card|unit) )?(?:also )?gets )?\s*$").captures(q.s)?;
        own = c[1].to_string();
        if let Some(k) = c.get(2) { let mut r = P::new(k.as_str()); if !leading_conds(&mut r, &mut cs) || !r.s.trim().is_empty() { return None; } }
        if cached(r"(?i)\bif\b").is_match(&own) { return None; }
    }
    if let Some(c) = cached(r"(?i)^,? and ").find(&rest) { own = if own.is_empty() { format!("this unit gets {}", &rest[c.end()..]) } else { format!("{}, and {}", own, &rest[c.end()..]) }; rest.clear(); }
    if !matches!(rest.trim(), "" | "." | ":") { return None; }
    if !cs.iter().all(|c| c.ok_for_cont()) { return None; }
    let z = zone.map(|z| format!("{}:", z)).unwrap_or_default();
    let extra = [first, if own.is_empty() { own } else { format!("{}{}.", when, own.trim_end_matches('.')) }].concat();
    Some((cs, per, (!extra.trim().is_empty()).then(|| format!("{}{}", z, extra.trim()))))
}


/// One or two counted places as a condition.
fn in_places(who: Side, zones: Vec<Zone>, f: CardFilter, cmp: Cmp, n: usize) -> Cond {
    if zones.len() == 1 { return count(who, zones[0], f, cmp, n); }
    Cond::Num { per: Per { parts: zones.into_iter().map(|z| (who, z, f.clone())).collect(), what: Counted::Cards, div: 1, plus: 0, max: None }, cmp, n: n as i64 }
}

/// Conditions about this turn, places and states.
pub(super) fn turn_conds(p: &mut P) -> Option<Cond> {
    let start = p.s;
    macro_rules! back { () => { p.s = start; } }
    if let Some((q, n, cmp)) = past_query(p) { return Some(Cond::Past { q, cmp, n }); }
    back!();
    if let Some(c) = player_past(p) { return Some(c); }
    back!();
    if let Some(c) = p.m(&format!(r"you called (?:an?|{}(?: or (more|less))?) ", NUM)) {
        if let Some((f, _)) = filter(p) {
            let other = p.is(r" other than from (?:your )?hand");
            let by = by_whom(p)?;
            if p.is(r" (?:during )?this turn\b") {
                let n = if c[1].is_empty() { 1 } else { parse_num(&c[1])? };
                return Some(Cond::Past { q: PastQuery { what: "put", who: Some(Side::Me), filter: f, to: vec!["RC"], not_from: Some(if other { "hand" } else { "RC" }), by, ..Default::default() }, cmp: if c[2].eq_ignore_ascii_case("less") { Cmp::Le } else { Cmp::Ge }, n });
            }
        }
        back!();
    }
    if p.is(r"you soul-charged? (?:during )?this turn\b") { return Some(Cond::Past { q: PastQuery { what: "put", who: Some(Side::Me), from: vec!["deck"], to: vec!["soul"], ..Default::default() }, cmp: Cmp::Ge, n: 1 }); }
    if p.is(r"you \[?soul-blast(?:ed)?\]? (?:for the cost of your card )?(?:during )?this turn\b") { return Some(Cond::Past { q: PastQuery { what: "soul-blast", who: Some(Side::Me), ..Default::default() }, cmp: Cmp::Ge, n: 1 }); }
    if let Some(c) = p.m(&format!(r"you (?:have )?played {} or more orders (?:during )?this turn\b", NUM)) { return Some(Cond::Past { q: PastQuery { what: "played", who: Some(Side::Me), ..Default::default() }, cmp: Cmp::Ge, n: parse_num(&c[1])? }); }
    // "a unit dominated by you" and "this unit's Critical" stay with the other readings
    if let Some(c) = p.m(r"(this unit|it|your vanguard)(?:'s|s) (power|critical) is ([\d,]+) or (?:greater|more)") {
        let n: i64 = c[3].replace(',', "").parse().ok()?;
        let vg = c[1].to_lowercase().starts_with("your");
        if c[2].eq_ignore_ascii_case("power") { return Some(if vg { Cond::VgPower(n) } else { Cond::SelfPower(n) }); }
        back!();
    }
    // "your drop or bind has ...", "your (RC) or soul has a ...", "your order zone has two or more Arenas"
    if let Some(c) = p.m(r"(your opponent's|your) (hand|drop|soul|damage|bind|g zone|order zone|ride deck|gauge|memory|crest zone|\((?:VC|RC|GC|VC/RC)\))(?: (?:or|and) (?:your )?(hand|drop|soul|damage|bind|g zone|order zone|\((?:VC|RC|GC|VC/RC)\)))? (?:has|have) ") {
        let who = whose(&c[1]);
        let zones: Option<Vec<Zone>> = c[2..].iter().filter(|x| !x.is_empty()).map(|x| place(x)).collect();
        let total = p.is(r"a total of ");
        if p.s.to_lowercase().starts_with("another ") {
            p.is("another ");
            if let (Some(z), Some((mut f, _))) = (zones.as_ref().map(|z| z[0]), filter(p)) { f.other = true; if ends(p) { return Some(count(who, z, f, Cmp::Ge, 1)); } }
            back!();
            return None;
        }
        if let (Some(zones), Some((n, cmp))) = (zones, quantity(p)) {
            if let Some((f, _)) = filter(p) {
                p.is(r" in total");
                // "a X and a Y": both of them
                if n == 1 && !total && cached(r#"(?i)^ and (?:an? )?(?:"|cards?\b)"#).is_match(p.s) {
                    p.is(r" and (?:an? )?");
                    let (g, _) = filter(p)?;
                    if ends(p) { return Some(Cond::All(vec![in_places(who, zones.clone(), f, cmp, n), in_places(who, zones, g, cmp, n)])); }
                } else if ends(p) || cached(r"^ or\b").is_match(p.s) { return Some(in_places(who, zones, f, cmp, n)); }
            }
        }
        back!();
    }
    // "you have a total of four or less cards in your hand and rear-guards" and friends
    if let Some(c) = p.m(&format!(r"you have (?:a )?{} and (?:an? )?{} in your (soul|drop|bind|hand)", NAMES, NAMES)) {
        let z = zone_word(&c[3])?;
        let one = |s: &str| count(Side::Me, z, CardFilter { names: quoted(s), ..Default::default() }, Cmp::Ge, 1);
        return Some(Cond::All(vec![one(&c[1]), one(&c[2])]));
    }
    if let Some(c) = p.m(&format!(r"you have (?:an? )?{} or more (?:regress|automod|plant)? ?gauges?\b", NUM)) { return Some(count(Side::Me, Zone::Gauge, CardFilter::default(), Cmp::Ge, parse_num(&c[1])?)); }
    // "you have a unit named X in the same column", "... on your (VC/RC)"
    if let Some(c) = p.m(r"you (do not )?have (an?(?:other)?|any|no) ") {
        if let Some((mut f, h)) = filter(p) {
            f.other = f.other || c[2].eq_ignore_ascii_case("another");
            let none = !c[1].is_empty() || c[2].eq_ignore_ascii_case("no");
            if p.is(r" or an? ") { if let Some((b, _)) = filter(p) { f = CardFilter { any_of: vec![f, b], ..Default::default() }; } else { back!(); return None; } }
            let z = if let Some(c) = p.m(r" on (?:your )?(\((?:VC|RC|GC|VC/RC)\))") { place(&c[1]) }
                else if h == Head::Van && p.is(r" or (?:rear-guards?|units?)\b") { Some(Zone::Field) }
                else if let Some(c) = p.m(r" in your (hand|drop|soul|damage|bind|g zone|order zone|gauge|memory)\b") { zone_word(&c[1]) }
                else if h == Head::Card { None } else { field_zone(h) };
            if p.is(r" in the same column as this unit\b") { f.same_column = true; }
            if let Some(z) = z { if ends(p) { return Some(count(Side::Me, z, f, if none { Cmp::Eq } else { Cmp::Ge }, if none { 0 } else { 1 })); } }
        }
        back!();
    }
    if let Some(c) = p.m(r"there is (?:an? )") {
        let _ = c;
        if let Some((f, _)) = filter(p) { if let Some(c) = p.m(r" on your (\((?:VC|RC|VC/RC)\))") { if ends(p) { return Some(count(Side::Me, place(&c[1])?, f, Cmp::Ge, 1)); } } }
        back!();
    }
    // face down cards of either player
    if let Some(c) = p.m(&format!(r"there (?:is|are) (?:an?|(?:a )?total of {} or more) face down cards? in any player's bind or circles?\b", NUM)) {
        let f = CardFilter { face_up: Some(false), ..Default::default() };
        let parts = [Side::Me, Side::Opp].iter().flat_map(|w| [(*w, Zone::Bind, f.clone()), (*w, Zone::Locked, CardFilter::default())]).collect();
        return Some(Cond::Num { per: Per { parts, what: Counted::Cards, div: 1, plus: 0, max: None }, cmp: Cmp::Ge, n: parse_num(&c[1]).unwrap_or(1) as i64 });
    }
    if p.is(r"there is a marker on this unit's circle") { return Some(Cond::SelfMatches(CardFilter { marker: Some("*".into()), ..Default::default() })); }
    if let Some(c) = p.m(r"(?:there is an? (?-i:([A-Z]\w+))|there is an?)? ?(?:marker on this unit's circle)\b").or_else(|| p.m(r"this unit's circle has an? (?-i:([A-Z]\w+(?: [A-Z]\w+)*)) marker\b")) {
        if c[1].is_empty() { back!(); return None; }
        return Some(Cond::SelfMatches(CardFilter { marker: Some(c[1].to_lowercase()), ..Default::default() }));
    }
    if let Some(c) = p.m(&format!(r"you have {} or more (force|accel|protect) markers? on your circles?\b", NUM)) {
        return Some(Cond::Num { per: Per { parts: vec![], what: Counted::Marks(Side::Me, c[2].to_lowercase()), div: 1, plus: 0, max: None }, cmp: Cmp::Ge, n: parse_num(&c[1])? as i64 });
    }
    // "this unit is a "Friend"", "this unit is armed with a <Weapon>"
    if p.is(r#"this unit is (?:an? )?["\[]?friends?["\]]?"#) && ends(p) { return Some(Cond::SelfMatches(CardFilter { states: vec!["friends".into()], ..Default::default() })); }
    back!();
    if p.is(r"this (?:unit|card) is armed with (?:an? )?") {
        if let Some((f, _)) = filter(p) { if ends(p) { return Some(Cond::SelfMatches(CardFilter { armed: Some(Box::new(f)), ..Default::default() })); } }
        back!();
    }
    if let Some(c) = p.m(&format!(r"(this unit|it) has {} or more equip gauges?\b", NUM)) { return Some(Cond::SelfMatches(CardFilter { under: Some(("gauge".into(), parse_num(&c[2])?)), ..Default::default() })); }
    if p.is(r"this unit was not placed this turn") { return Some(Cond::Not(Box::new(Cond::SelfMatches(CardFilter { placed: Some(0), ..Default::default() })))); }
    if let Some(c) = p.m(&format!(r"your (soul|drop|bind|memory|order zone) has (?:{n} or more )?(<[^<>]+>)(?: cards)? with (?:{n} or more )?different card names", n = NUM)) {
        let n = parse_num(if c[2].is_empty() { &c[4] } else { &c[2] })?;
        return Some(count(Side::Me, zone_word(&c[1])?, CardFilter { groups: grouped(&c[3]), distinct: Some(Distinct::Names), ..Default::default() }, Cmp::Ge, n));
    }
    if let Some(c) = p.m(&format!(r"you have a card named {} and a card named {} in your (soul|drop|bind)", NAMES, NAMES)) {
        let z = zone_word(&c[3])?;
        let one = |s: &str| count(Side::Me, z, CardFilter { names: quoted(s), ..Default::default() }, Cmp::Ge, 1);
        return Some(Cond::All(vec![one(&c[1]), one(&c[2])]));
    }
    if let Some(c) = p.m(r"your (front|back) row does not have (?:an?(other)? |any (other )?)") {
        if let Some((f, h)) = filter(p) { let f = CardFilter { front: Some(c[1].eq_ignore_ascii_case("front")), other: f.other || c[2].len() + c[3].len() > 0, ..f }; if let Some(z) = field_zone(h) { return Some(count(Side::Me, z, f, Cmp::Eq, 0)); } }
        back!();
    }
    if p.is(r"this card is \[?legion\]?") { return Some(Cond::SelfLegion); }
    if p.is(r"your vanguard is \[?d-legion\]?") { return Some(Cond::VgLegion(Side::Me)); }
    if let Some(c) = p.m(r"your vanguard is in (?:the )?\[?(overdress|xoverdress|unisondress|malwyrm)\]?(?: state)?\b") { return Some(count(Side::Me, Zone::VC, CardFilter { states: vec![c[1].to_lowercase()], ..Default::default() }, Cmp::Ge, 1)); }
    if let Some(c) = p.m(r"(?:this unit is|it is) in (?:the )?(?:\[|<)?(overdress|xoverdress|unisondress|malwyrm)(?:\]|>)?(?: state)\b") { return Some(Cond::SelfMatches(CardFilter { states: vec![c[1].to_lowercase()], ..Default::default() })); }
    if p.is(r"(?:this unit|it) is in the back row of the middle column") { return Some(Cond::SelfMatches(CardFilter { circle: Some("BC".into()), ..Default::default() })); }
    if p.is(r"(?:this unit|it) is in the same column as your vanguard") { return Some(Cond::SelfMatches(CardFilter { middle_column: true, ..Default::default() })); }
    if let Some(c) = p.m(r"it is in (?:the |your )?(front|back) row") { return Some(Cond::SelfMatches(CardFilter { front: Some(c[1].eq_ignore_ascii_case("front")), ..Default::default() })); }
    if let Some(c) = p.m(&format!(r"{} is in the same column as this unit", NAMES)) { return Some(count(Side::Me, Zone::Field, CardFilter { names: quoted(&c[1]), same_column: true, ..Default::default() }, Cmp::Ge, 1)); }
    if let Some(c) = p.m(&format!(r"{} is (?:on|in) your (?:\(GC\) or front row \(RC\)|front row)", NAMES)) {
        let f = CardFilter { names: quoted(&c[1]), ..Default::default() };
        let mut v = vec![count(Side::Me, Zone::Field, CardFilter { front: Some(true), ..f.clone() }, Cmp::Ge, 1)];
        if c[0].contains("(GC)") { v = vec![count(Side::Me, Zone::GC, f.clone(), Cmp::Ge, 1), count(Side::Me, Zone::RC, CardFilter { front: Some(true), ..f }, Cmp::Ge, 1)]; }
        return Some(Cond::Any(v));
    }
    // "you have one rear-guard each with "A", "B", "C" in their card names"
    if let Some(c) = p.m(r#"(?:you have )?one (?:of each )?rear-guard (?:each )?with ("[^"]+"(?:, (?:and )?"[^"]+"| and "[^"]+")*) in (?:its|their) card names?"#) {
        return Some(Cond::All(quoted(&c[1]).into_iter().map(|n| count(Side::Me, Zone::RC, CardFilter { name_has: vec![n], ..Default::default() }, Cmp::Ge, 1)).collect()));
    }
    if let Some(c) = p.m(&format!(r"you have {} rear-guards\b", NUM)) { if ends(p) { return Some(count(Side::Me, Zone::RC, CardFilter::default(), Cmp::Ge, parse_num(&c[1])?)); } back!(); }
    if let Some(c) = p.m(&format!(r"{} or more cards are imprisoned", NUM)) { return Some(count(Side::Opp, Zone::Prison, CardFilter::default(), Cmp::Ge, parse_num(&c[1])?)); }
    // "your hand and rear-guards have a total of four or less cards", "you have a total of three or more order cards in your drop and bind"
    if let Some(c) = p.m(r"(your opponent's |your )") {
        if let Some(z) = pool(p) {
            if let Some(c2) = p.m(&format!(r" have a total of {} or (more|less) ", NUM)) {
                if let Some((f, _)) = filter(p) { return Some(Cond::Num { per: Per { parts: pool_parts(z, whose(&c[1]), &f), what: Counted::Cards, div: 1, plus: 0, max: None }, cmp: if c2[2].eq_ignore_ascii_case("less") { Cmp::Le } else { Cmp::Ge }, n: parse_num(&c2[1])? as i64 }); }
            }
        }
        back!();
    }
    if let Some(c) = p.m(&format!(r"(?:you have|there (?:is|are)) (?:a )?(?:total of )?{} or (more|less) ", NUM)) {
        if let Some((f, _)) = filter(p) { if let Some(parts) = pooled(p, Side::Me, &f) { return Some(Cond::Num { per: Per { parts, what: Counted::Cards, div: 1, plus: 0, max: None }, cmp: if c[2].eq_ignore_ascii_case("less") { Cmp::Le } else { Cmp::Ge }, n: parse_num(&c[1])? as i64 }); } }
        back!();
    }
    if let Some(c) = p.m(r"your opponent has no ") {
        let _ = c;
        if let Some((f, h)) = filter(p) { p.is(r" on their \(VC/RC\)"); if let (Some(z), true) = (field_zone(h), ends(p)) { return Some(count(Side::Opp, z, f, Cmp::Eq, 0)); } }
        back!();
    }
    if p.is(r"this unit \[?legion\]?(?:ed)? this turn") { return Some(Cond::Past { q: PastQuery { what: "legion", filter: CardFilter { is_self: true, ..Default::default() }, ..Default::default() }, cmp: Cmp::Ge, n: 1 }); }
    if p.is(r"this unit was placed from the deck this turn") { return Some(Cond::SelfPlaced { from: Some(Zone::Deck), by: 0 }); }
    if p.is(r"all of your opponent's vanguards and rear-guards are \[rest\]") { return Some(count(Side::Opp, Zone::Field, CardFilter { rest: Some(false), ..Default::default() }, Cmp::Eq, 0)); }
    if p.is(r"you do not have any \[stand\] units") { return Some(count(Side::Me, Zone::Field, CardFilter { rest: Some(false), ..Default::default() }, Cmp::Eq, 0)); }
    if let Some(c) = p.m(&format!(r"{} or more of your other units are in \[(rest|stand)\]", NUM)) { return Some(count(Side::Me, Zone::Field, CardFilter { other: true, rest: Some(c[2].eq_ignore_ascii_case("rest")), ..Default::default() }, Cmp::Ge, parse_num(&c[1])?)); }
    if p.is(r"your opponent does not have (?:any |a )?rear-guards? in the front row of the same column as this unit") { return Some(count(Side::Opp, Zone::RC, CardFilter { front: Some(true), same_column: true, ..Default::default() }, Cmp::Eq, 0)); }
    if p.is(r"your opponent does not have (?:any |a )?rear-guards?\b|they have no rear-guards?\b") { return Some(count(Side::Opp, Zone::RC, CardFilter::default(), Cmp::Eq, 0)); }
    if p.is(r"they have a locked card\b") { return Some(count(Side::Opp, Zone::Locked, CardFilter::default(), Cmp::Ge, 1)); }
    if p.is(r"your opponent's cards? is imprisoned in your prison") { return Some(count(Side::Opp, Zone::Prison, CardFilter::default(), Cmp::Ge, 1)); }
    if p.is(r"your world is stray garden") { return Some(Cond::World(vec!["stray garden"])); }
    if p.is(r"you do not have other rear-guards\b") { return Some(count(Side::Me, Zone::RC, CardFilter { other: true, ..Default::default() }, Cmp::Eq, 0)); }
    if p.is(r"all (?:of )?your other rear-guards in the same row as this unit have different card names from this unit|all other rear-guards in the same row as this unit have different card names from this unit") { back!(); return None; }
    back!();
    None
}

/// Rules a player's cards set for everybody: "your opponent cannot call grade 0 cards to (GC) from hand".
pub(super) fn side_rule(p: &mut P) -> Option<(Vec<String>, Vec<Cond>)> {
    const WHILE: &str = r"(?: (?:for|during) the battle (?:that )?(?:this unit|it) (?:attacks|attacked|is attacking))?";
    let during = |s: &str| if s.to_lowercase().contains(" the battle ") { vec![Cond::InBattle { boosting: false }] } else { vec![] };
    let one = |s: &str| (vec![s.to_string()], vec![]);
    let start = p.s;
    if let Some(c) = p.m(&format!(r"your opponent cannot (?:normal )?call (?:(?:an? )?grade (\d+)(?: or (greater|less))?(?: cards?| units?)?|(trigger|normal) units?|(sentinel)s?(?: cards?| units?)?)(?: from (?:their )?hand)? to \(GC\)(?: from (?:their )?hand)?{}", WHILE)) {
        let k = if !c[3].is_empty() { c[3].to_lowercase() } else if !c[4].is_empty() { "sentinel".into() } else {
            match c[2].to_lowercase().as_str() { "greater" => format!("{}-99", c[1]), "less" => format!("0-{}", c[1]), _ => format!("{0}-{0}", c[1]) }
        };
        return Some((vec![format!("@no_guard:{}", k)], during(&c[0])));
    }
    if let Some(c) = p.m(&format!(r"your opponent can (?:normal call only|only (?:normal )?call) grade 0 (?:cards|units)(?: from (?:their )?hand)?(?: to \(GC\))?(?: from (?:their )?hand)?{}", WHILE)) { return Some((vec!["@no_guard:1-99".into()], during(&c[0]))); }
    if let Some(c) = p.m(&format!(r"when (?:your opponent|they) would call (?:cards? )?from (?:their )?hand to \(GC\), (?:they|he or she) must call {} or more(?: cards)?(?: at the same time)?", NUM)) { return Some(one(&format!("@guard_least:{}", parse_num(&c[1])?))); }
    if let Some(c) = p.m(r"(?:on each turn, )?you can play (two|three|four) orders(?: (?:each|per|on each|in a) turn)?\b") { return Some(one(&format!("@orders:{}", parse_num(&c[1])?))); }
    if let Some(c) = p.m(r#"this unit gets "arcana: ([^"]+)""#) { return Some((vec![format!("arcana:{}", low(&c[1]))], vec![])); }
    if let Some(c) = p.m(r"when you would play a normal order, you can (?:bind|choose) a normal order(?: with (a different|the same) card name)? from your (drop|bind)(?: zone)?, and alchemagic\b") {
        return Some(one(&format!("@alchemagic:{}:{}", c[2].to_lowercase(), if c[1].is_empty() { "any" } else if c[1].eq_ignore_ascii_case("the same") { "same" } else { "different" })));
    }
    if p.is(r"(?:the )?power of all of your opponent's units cannot be increased by trigger effects") { return Some(one("@no_trigger_power")); }
    if p.is(r"you can put up to three arcana markers with the same card name in your order zone") { return Some(one("@three_arcana")); }
    if p.is(r#"this unit's "when(?: this unit's)? attack hits" effects activate even if the attack (?:did|does) not hit"#) { return Some((vec!["hits_anyway".into()], vec![])); }
    if p.is(r"(?:the )?costs of this unit's AUTO abilities (?:are lost|become 0)") { return Some((vec!["free_auto".into(), "@free_auto".into()], vec![])); }
    if p.is(r"you cannot play an order with the same card name as an order you played this turn") { return Some(one("@orders_distinct")); }
    if p.is(r"your persona ride also increases the power of your back row units") { return Some(one("@persona_back")); }
    if p.is(r"the power increase of your persona ride becomes \+15000 instead of \+10000") { return Some(one("@persona_15000")); }
    if p.is(r"you can (?:perform )?\[stride\]") && !cached(r"^ (?:without|by|on)\b").is_match(p.s) { return Some(one("@stride")); }
    p.s = start;
    if p.is(r"you cannot ride a unit with a different card name from your vanguard") { return Some(one("@ride_same")); }
    if let Some(c) = p.m(r#"(?:you )?cannot ride grade 3 or greater cards without "([^"]+)" in their card names"#) { return Some(one(&format!("@ride_g3_has:{}", c[1].to_lowercase()))); }
    if let Some(c) = p.m(r"you cannot ride cards other than <([^<>]+)>") { return Some(one(&format!("@ride_group:{}", c[1].trim().to_lowercase()))); }
    if let Some(c) = p.m(r#"when you would ride (?:an? )?"([^"]+)" from (?:your|the) ride deck, you can ride without discarding(?: a card(?: from (?:your )?hand)?)?"#) { return Some(one(&format!("@free_ride:{}", c[1].to_lowercase()))); }
    if let Some(c) = p.m(r#"(?:you )?cannot play orders other than "([^"]+)" or \[?regalis pieces?\]?"#) { return Some(one(&format!("@only_orders:{}", low(&c[1])))); }
    if let Some(c) = p.m(r"(?:you )?cannot play orders other than (persona shield tickets|crimson moon orders)\b") { return Some(one(&format!("@just_orders:{}", c[1].to_lowercase().trim_end_matches(" tickets").trim_end_matches(" orders")))); }
    if let Some(c) = p.m(r"(?:you )?cannot play (set |blitz |normal )?orders(?: from hand)?\b") {
        if cached(r"^ (?:with|other|from|of)\b").is_match(p.s) || c[1].starts_with('n') { p.s = start; return None; }
        return Some(one(match c[1].to_lowercase().trim() { "set" => "@no_set_orders", "blitz" => "@no_blitz_orders", _ => "@no_orders" }));
    }
    if let Some(c) = p.m(&format!(r"the number of cards in your damage for you to lose becomes {}\b", NUM)) { return Some(one(&format!("@lose_at:{}", parse_num(&c[1])?))); }
    if let Some(c) = p.m(r#"when you would ride (?:an? ([^.\n]{3,80}?) )?from (?:your |the )?ride deck, you (?:can ride with|may) (?:"\s*([^"\n]+?)\s*"|(\[[^\]\n]+\])) instead of "[^"\n]+""#) {
        let cost = if c[2].is_empty() { &c[3] } else { &c[2] };
        let cost = cost.trim().trim_start_matches('[').trim_end_matches(']').trim();
        let flag = format!("@ride_pay:{}|{}", cost, &c[1]);
        if super::ride_pay(&flag).is_none() { p.s = start; return None; }
        return Some(one(&flag));
    }
    if p.is(r"your opponent cannot play blitz orders(?: from hand)?") { return Some(one("@no_blitz")); }
    if p.is(r"your opponent's intercept does not activate AUTO abilities") { return Some(one("@mute_intercept")); }
    if p.is(r"the power increase of trigger effects revealed for your drive check gets? \+5000") { return Some(one("@trigger_power:5000")); }
    if p.is(r"your world becomes stray garden") { return Some(one("@stray garden")); }
    if let Some(f) = own::pays_all(p) { return Some(one(&f)); }
    None
}

/// What a unit can or cannot do: the words after "this unit".
pub(super) fn powers(p: &mut P) -> Option<StatMods> {
    let flags = |f: &[&str]| StatMods { flags: f.iter().map(|x| x.to_string()).collect(), ..Default::default() };
    let start = p.s;
    let clean = |p: &P| p.done() || p.s.starts_with(',') || cached(r"(?i)^(?:,? and\b|, nor\b)").is_match(p.s.trim_start());
    let known: &[(&str, &[&str])] = &[
        (r" can (?:also )?attack (?:the |a )?grade 3 or greater vanguard from the back row", &["back_attack_g3vg"]),
        (r" can (?:also )?attack (?:the|a) vanguard from the back row", &["back_attack_vg"]),
        (r" can (?:also )?attack from the back row", &["back_attack"]),
        (r" can (?:also )?intercept from the back row", &["back_intercept"]),
        (r" can (?:also )?attack and intercept from the back row", &["back_attack", "back_intercept"]),
        (r" can (?:also )?attack your opponent's front row rear-guards from the back row", &["back_attack_rg"]),
        (r" can (?:also )?attack from the back row center column", &["back_attack"]),
        (r" can (?:also )?attack your opponent's back row rear-guards", &["reach_back"]),
        (r" cannot move to (?:other|another) \(RC\) nor boost", &["no_move", "no_boosting"]),
        (r" cannot move to (?:other|another) \(RC\)", &["no_move"]),
        (r" cannot be chosen by trigger effects", &["no_trigger", "@no_trigger"]),
        (r" cannot be attacked by (?:your opponent's )?rear-guards", &["no_target_rg"]),
        (r" does not retire when (?:it is )?hit", &["stays_when_hit"]),
        (r" cannot attack (?:a |the )?vanguards?", &["no_attack_vg"]),
        (r" cannot attack (?:a )?rear-guards?", &["no_attack_rg"]),
        (r" cannot attack from the front row", &["no_attack_front"]),
        (r" cannot attack (?:or|and) boost", &["no_attack", "no_boosting"]),
        (r" cannot attack and cannot boost", &["no_attack", "no_boosting"]),
        (r" cannot attack", &["no_attack"]),
        (r" cannot boost a rear-guard", &["no_boost_rg"]),
        (r" cannot boost grade 2 or less units", &["no_boost_low"]),
        (r"'s drive cannot become 0 or less", &["drive_min1"]),
        (r" cannot boost", &["no_boosting"]),
        (r" cannot be boosted", &["no_boost"]),
        (r" can (?:also )?attack your opponent's vanguard from the back row", &["back_attack_vg"]),
        (r" battles your opponent's vanguard and the units on one chosen \(RC\)", &["battle_pick:1"]),
        (r" battles your opponent's vanguard and the units on one chosen front row \(RC\)", &["battle_pick_front:1"]),
        (r" battles your opponent's vanguard and the units on two chosen \(RC\)", &["battle_pick:2"]),
        (r" battles all of your opponent's units in the same column as the rear-guard it attacks", &["battle_column_rg"]),
        (r" battles all of your opponent's units in a column", &["battle_column"]),
        (r" battles all of your opponent's front row units", &["battle_front"]),
        (r" battles all of your opponent's units", &["battle_all"]),
        (r" cannot be put into (?:your )?soul by card effects", &["no_soul"]),
        (r" cannot be put into (?:your )?deck by card effects", &["no_deck"]),
        (r" performs? drive checks for the battles? (?:it|this unit) attack(?:s|ed)", &["drive_checks"]),
        (r" performs? a drive check only for (?:its|the) first battle during this turn", &["drive_checks_first"]),
        (r" cannot \[?stand\]?", &["no_stand_ever"]),
        (r" cannot intercept", &["no_intercept"]),
        (r" cannot \[?stand\]? during (?:the|your) stand phase", &["no_stand"]),
        (r" cannot be (?:attacked|chosen as (?:the )?target of an attack)", &["no_target"]),
        (r" cannot be hit", &["no_hit"]),
        (r"'s drive cannot (?:decrease|be reduced|be decreased)(?: (?:from|by|due to) (?:card effects|the effects of your cards|this unit's effects?))?", &["drive_fixed"]),
        (r" loses? all (?:of )?(?:their|its) abilities", &["lose_auto", "lose_act", "lose_cont"]),
        (r" loses? all of (?:their|its) AUTO abilities", &["lose_auto"]),
        (r" loses? (?:their|its) AUTO abilities", &["lose_auto"]),
    ];
    for (re, f) in known {
        if p.is(re) { if clean(p) { return Some(flags(f)); } p.s = start; }
    }
    if let Some(c) = p.m(&format!(r" can only attack on the {} battle of (?:the|that|each) turn", ORD)) { if clean(p) { return Some(flags(&[&format!("attack_only:{}", ordinal(&c[1])?)])); } p.s = start; }
    if let Some(c) = p.m(&format!(r" can only attack on the {} battle of (?:the|that|each) turn or (?:more|later)", ORD)) { if clean(p) { return Some(flags(&[&format!("attack_from:{}", ordinal(&c[1])?)])); } p.s = start; }
    if let Some(c) = p.m(r" cannot be (chosen or retired|retired or chosen|chosen|retired|locked)(?: (?:by|due to) (?:(your opponent's|any player's|an opponent's) )?(?:cards?(?:'s?)? )?(?:effects?|abilit(?:y|ies)))?(\.s)?") {
        let whose = c[2].to_lowercase();
        let any = whose.is_empty() || whose.starts_with("any");
        let mut v = Vec::new();
        // "cannot be chosen" by anyone would also bind its own player: not known to the engine
        if c[1].to_lowercase().contains("chosen") { if any { p.s = start; return None; } v.push("resist"); }
        if c[1].to_lowercase().contains("retired") { v.push(if any { "no_retire_any" } else { "no_retire" }); }
        if c[1].eq_ignore_ascii_case("locked") { v.push("no_lock"); }
        if p.is(r" nor attacked") { v.push("no_target"); }
        if clean(p) { return Some(flags(&v)); }
        p.s = start;
    }
    if let Some(c) = p.m(r" (?:is|are) in the \[?(sweetlink|harmony|malwyrm|unisondress)\]? state") { if clean(p) { return Some(flags(&[&c[1].to_lowercase()])); } p.s = start; }
    if let Some(c) = p.m(r"(?:'s|s'|')? original (power|critical|shield) becomes? ([\d,]+|one|two|three)") {
        let n: i64 = c[2].replace(',', "").parse().ok().or(parse_num(&c[2]).map(|x| x as i64))?;
        return Some(match c[1].to_lowercase().as_str() { "power" => StatMods { base_power: Some(n), ..Default::default() }, "critical" => StatMods { base_critical: Some(n as i32), ..Default::default() }, _ => StatMods { base_shield: Some(n), ..Default::default() } });
    }
    None
}

/// Who a sentence is about; also tells if that is a group on two places.
fn about(p: &mut P, fx: &Fx) -> Option<Target> {
    let start = p.s;
    let follows = |p: &P| cached(r"(?i)^(?: also)? (?:gets?|cannot|can|loses?|becomes?)\b|^'s\b|^s?' |^ (?:is|are) in the\b").is_match(p.s);
    if let Some(t) = subject(p, fx) { if follows(p) { return Some(t); } }
    p.s = start;
    // "Your <Seeker> rear-guards get", "your vanguard with ... gets", "all <X> on your (RC) and (GC) get"
    let c = p.m(r"(all (?:of )?)?(?:the )?(your opponent's |your )?(other )?(all (?:of )?)?")?;
    if c[0].trim().is_empty() && !p.s.starts_with(['"', '<']) { return None; }
    let (mut f, h) = filter(p)?;
    f.other = f.other || !c[3].is_empty();
    let mut who = whose(&c[2]);
    let mut zones: Vec<Zone> = Vec::new();
    if let Some(k) = p.m(r" on (?:your |the )?(front|back) row \(RC\)") { f.front = Some(k[1].eq_ignore_ascii_case("front")); zones.push(Zone::RC); }
    if let Some(z) = p.m(r" on (?:(your opponent's|your) )?(\((?:VC|RC|GC|VC/RC)\))(?: (?:and|or) (?:your )?(\((?:RC|GC)\)))?(?: with (?:an? )?(?-i:([A-Z]\w+(?: [A-Z]\w+)*)) markers?)?( center column)?") {
        if !z[1].is_empty() { who = whose(&z[1]); }
        zones.extend(z[2..4].iter().filter(|x| !x.is_empty()).filter_map(|x| place(x)));
        if !z[4].is_empty() { f.marker = Some(z[4].to_lowercase()); }
        if !z[5].is_empty() { return None; }
    }
    for _ in 0..2 {
    if let Some(k) = p.m(r" (?:that (?:was|were) )?(?:newly )?placed(?: by (your cards?(?:'s?)?|a cards?(?:'s?)?|an?) ?(?:abilit(?:y|ies)|effects?)?)? this turn") { f.placed = Some(if k[1].is_empty() { 0 } else { 1 }); }
    if p.is(r" armed with (?:an? )?") { let (g, _) = filter(p)?; f.armed = Some(Box::new(g)); }
    if p.is(r" with the same card name as another of your units") { f.twin_name = true; }
    if p.is(r" in the same column as (?:this unit|it)") { f.same_column = true; }
    }
    if !follows(p) { return None; }
    if zones.is_empty() {
        // "all of your cards" is more than the field
        if h == Head::Card && f.names.is_empty() && f.name_has.is_empty() { return None; }
        zones.push(field_zone(h)?);
    }
    let one = |z: Zone| Target::Group { who, zone: z, filter: f.clone() };
    Some(if zones.len() == 2 { Target::Both(Box::new(one(zones[0])), Box::new(one(zones[1]))) } else { one(zones[0]) })
}

/// The cards "that card" and "their" speak of: what the last condition counted.
fn spoken_of(cs: &[Cond]) -> Option<Vec<(Side, Zone, CardFilter)>> {
    cs.iter().rev().find_map(|c| match c {
        Cond::Count { who, zone, filter, cmp: Cmp::Ge, .. } if *zone != Zone::VC => Some(vec![(*who, *zone, filter.clone())]),
        Cond::Num { per, cmp: Cmp::Ge, .. } if per.what == Counted::Cards => Some(per.parts.clone()),
        _ => None,
    })
}

/// "all of that card's AUTO abilities and ACT abilities"
fn copied(p: &mut P, cs: &[Cond]) -> Option<CopyFrom> {
    let start = p.s;
    let c = p.m(r"all of (?:that card's|those cards'|their)(?: original)? (\[?divine skill\]?|(?:AUTO|ACT|CONT)(?: abilities)?(?:,? (?:and|/) (?:all of (?:that card's|those cards'|their) )?(?:AUTO|ACT|CONT))?)(?: abilities)?")?;
    let w = c[1].to_uppercase();
    let kinds = [("AUTO", AbilityKind::Auto), ("ACT", AbilityKind::Act), ("CONT", AbilityKind::Cont)].into_iter().filter(|(k, _)| w.contains(k)).map(|x| x.1).collect();
    let Some(from) = spoken_of(cs) else { p.s = start; return None; };
    Some(CopyFrom { from, kinds, divine: w.contains("DIVINE") })
}

/// Say again what a sentence leaves out: "If it has three or more", "If you have five or more".
fn say_again(s: &str, before: &str) -> String {
    let mut t = s.to_string();
    // the amount named earlier in the same sentence, or in the one before
    let same = cached(&format!(r"(?i)\bfor each (?:of )?(?:your )?([^.,]+?), and if (?:you have|it has) {} or more,", NUM));
    if let Some(c) = same.captures(s) { t = same.replace(s, |k: &regex::Captures| format!("{}, and if the number of your {} is {} or more,", &k[0][..k[0].find(", and if").unwrap_or(0)], &c[1], &k[2])).into_owned(); }
    if let Some(c) = cached(r"(?i)\bif your (soul|drop|bind|order zone|hand|damage) has ").captures(before) { t = cached(r"(?i)\bif it has (?:a total of )?").replace(&t, format!("if your {} has ", &c[1])).into_owned(); }
    if let Some(c) = cached(&format!(r"(?i)\bif you have {} or more ([^.,]+?),", NUM)).captures(before) { t = cached(&format!(r"(?i)\bif (?:you have|there are) {} or more,", NUM)).replace(&t, |k: &regex::Captures| format!("if you have {} or more {},", &k[1], &c[2])).into_owned(); }
    if let Some(c) = cached(r"(?i)\bfor each (?:of )?(?:your )?([^.]+?)\.\s*$").captures(before) {
        let what = c[1].trim().to_string();
        let place = cached(r"(?i)^(.*?) in your (soul|drop|bind|order zone|hand|damage)$").captures(&what);
        if let Some(z) = &place { t = cached(r"(?i)\bif it has ").replace(&t, format!("if your {} has ", &z[2])).into_owned(); }
        let noun = match &place { Some(z) => format!("{} in your {}", &z[1], &z[2]), None => format!("your {}", what) };
        t = cached(&format!(r"(?i)\bif you have {} or more,", NUM)).replace(&t, |c: &regex::Captures| format!("if the number of {} is {} or more,", noun, &c[1])).into_owned();
    }
    t
}

fn tidy(s: &str) -> String {
    let mut s = s.replace("opopnent", "opponent").replace("unit unit", "unit").replace("effect.s", "effects").replace('。', ".");
    if s.ends_with("..") { s.pop(); }
    let s = cached(r#"(?i)"(boost|intercept) ""#).replace_all(&s, "\"$1\"");
    let s = cached(r"(?i)\bduring the turn this unit was placed from the deck, ").replace(&s, "if this unit was placed from the deck this turn, ").into_owned();
    let s = cached(r"(?i)\bduring the turn (?:where|that) this unit \[legion\], ").replace(&s, "if this unit [legion] this turn, ").into_owned();
    cached(r"(?i)\bother than during the turn it was placed, ").replace(&s, "if this unit was not placed this turn, ").into_owned()
}

/// Rules a card prints about itself, for wherever it is: "If ..., this card is only from <X>."
/// The words must be nothing else.
pub(super) fn self_rules(body: &str) -> Option<Vec<SelfRule>> {
    let mut out = Vec::new();
    let mut p = P::new(body);
    let h = header(&mut p)?;
    let mut base = h.conds;
    if !h.zones.is_empty() { base.push(Cond::SelfOn(h.zones.iter().map(|z| place(z).or(place(&format!("({})", z))).or(match z.as_str() { "gzone" => Some(Zone::GZone), "order" => Some(Zone::Order), "ridedeck" => Some(Zone::RideDeck), "crest" => Some(Zone::Crest), _ => None })).collect::<Option<_>>()?)); }
    for s in sentences(p.s) {
        let mut p = P::new(s);
        let mut cs = base.clone();
        if let Some(what) = own::pays(&mut p) {
            if !p.done() { return None; }
            // the rule itself says where the card is given from
            cs.retain(|c| !matches!(c, Cond::SelfOn(_)));
            out.push(SelfRule { conds: cs, what });
            continue;
        }
        if p.is(r"during this fight,\s*") {}
        let mut stride = p.is(r"while (?:you are )?paying the cost for \[stride\], ");
        if !leading_conds(&mut p, &mut cs) { return None; }
        if !stride && p.is(r"while (?:you are )?paying the cost for \[stride\], ") { stride = true; if !leading_conds(&mut p, &mut cs) { return None; } }
        loop {
            const ME: &str = r"(?:(?:this (?:card|unit)|it) )?";
            let what = if let Some(w) = odd::own_rule(&mut p, stride) { w } else if stride { return None; } else if let Some(c) = p.m(&format!(r#"{}is (?:also )?regarded as (?:an? )?"([^"]+)""#, ME)) { SelfWhat::Alias(low(&c[1])) }
                else if let Some(c) = p.m(&format!(r"{}is only from <([^<>]+)>", ME)) { SelfWhat::Only(c[1].trim().to_lowercase()) }
                else if let Some(c) = p.m(&format!(r"{}is also (?:from |an? )?<([^<>]+)>", ME)) { SelfWhat::Group(c[1].trim_matches([' ', ';']).to_lowercase()) }
                else if let Some(c) = p.m(&format!(r"{}has <([^<>]+)> as an additional race", ME)) { SelfWhat::Group(c[1].trim().to_lowercase()) }
                else if let Some(c) = p.m(&format!(r#"{}(?:gets|get) (?:Power ?\+\d+/)?(?:"boost",? and )?grade ?([+-]\d+)(?:/(?:Power|Shield) ?\+\d+)*"#, ME)) { SelfWhat::Grade(c[1].parse().ok()?) }
                else if let Some(c) = p.m(r"(?:it|this card) is regarded as grade (\d+)") { SelfWhat::GradeIs(c[1].parse().ok()?) }
                else if let Some(c) = p.m(&format!(r#"{}'s name is changed to "([^"]+)""#, r"this (?:card|unit)")) { SelfWhat::Alias(low(&c[1])) }
                else if let Some(c) = p.m(r"it can be called as a grade (\d+)") { SelfWhat::CallAs(c[1].parse().ok()?) }
                else if let Some(c) = p.m(r#"when this card would be rode upon, it is also regarded as "([^"]+)""#) { SelfWhat::AliasUnderRide(low(&c[1])) }
                else if p.is(r"you cannot call this card to \(GC\)") { SelfWhat::NoGuard }
                else if p.is(r"this card cannot be normal called to \(RC\)") { SelfWhat::NoNormalCall }
                else if p.is(r"this card cannot be ridden or called to \(RC\)|this card cannot be rode, called, nor moved to the front row") { out.push(SelfRule { conds: cs.clone(), what: SelfWhat::NoCall }); SelfWhat::NoRide }
                else if p.is(&format!(r"{}cannot be called to \(RC\)", ME)) { SelfWhat::NoCall }
                else if p.is(&format!(r"you cannot normal ride this card|{}cannot be ridden other than by (?:this card's ability|the ability of [^.]*)", ME)) { SelfWhat::NoRide }
                else if let Some(w) = own::rule(&mut p) { w }
                else if let Some(c) = p.m(r"this card can only be (ridden|\[stride\]) if ") {
                    let v = conds(&mut p)?;
                    if !p.done() || !v.iter().all(|c| c.ok_for_cont()) { return None; }
                    cs.push(Cond::Not(Box::new(Cond::All(v))));
                    if c[1].starts_with('[') { SelfWhat::NoStride } else { SelfWhat::NoRide }
                } else { return None; };
            if !cs.iter().all(|c| c.ok_for_cont()) { return None; }
            let field = h.zones.iter().any(|z| matches!(z.as_str(), "VC" | "RC" | "GC"));
            if field && cached(r#"(?i)\bgets? [^,.]*(?:power|shield|"boost")"#).is_match(s) { return None; }
            // on the field this is a number like any other
            out.push(SelfRule { conds: cs.clone(), what });
            if p.done() { break; }
            p.m(r"\s*(?:, and |, | and )")?;
        }
    }
    (!out.is_empty()).then_some(out)
}

pub(super) fn cont(p: &mut P, h: Header, mut ab: AbilityDef) -> Option<AbilityDef> {
    // only these zones are watched for continuous effects
    let far = |z: &String| crate::engine::state::FAR_ZONES.contains(&z.as_str());
    if !h.zones.iter().all(|z| matches!(z.as_str(), "VC" | "RC" | "GC" | "order" | "crest") || far(z)) { return None; }
    if ab.zones.is_empty() { ab.zones = vec!["VC".into(), "RC".into(), "crest".into()]; }
    let mut parts: Vec<ContPart> = Vec::new();
    let mut gives: Vec<Give> = Vec::new();
    let flag = |f: &str| StatMods { flags: vec![f.to_string()], ..Default::default() };
    let everyone = |who: Side, zone: Zone| Target::Group { who, zone, filter: Default::default() };
    if p.is(r"(?:lord|restraint)\b") {
        if !p.done() { return None; }
        parts.push(ContPart { conds: h.conds.clone(), target: Target::This, mods: flag(if body_is_lord(&ab.text) { "lord" } else { "restraint" }), per: None });
    }
    if p.is(r"\[?resist\]?\s*$") { parts.push(ContPart { conds: h.conds.clone(), target: Target::This, mods: flag("resist"), per: None }); }
    let mut before = h.conds.clone();
    // what could not be read is left to the player, sentence by sentence
    let (mut unread, mut lost) = (Vec::<String>::new(), false);
    let text = tidy(p.s);
    let list = sentences(&text);
    let list: Vec<String> = list.iter().enumerate().map(|(i, s)| if i == 0 { s.to_string() } else { say_again(s, list[i - 1]) }).collect();
    let fx = Fx { dur: None, last_dur: None, last: None, chosen: false, event: false, subject: None, opp: false, column: false, fight: false };
    for s in &list {
        // names and the like are read with the card's rules
        if self_rules(s).is_some() || cached(r"(?i)^\s*(?:and )?you (?:can )?have (?:(?:automod|regress|astral plane|undercover) )?gauges?\.?\s*$").is_match(s) { continue; }
        // "This is shared by all of your units with [Melody]."
        if let Some(c) = cached(r"(?i)^\s*this is shared by all of your units with \[(\w+)\]\.?\s*$").captures(s) {
            for x in parts.iter_mut().filter(|x| matches!(x.target, Target::This)) { x.target = Target::Group { who: Side::Me, zone: Zone::Field, filter: CardFilter { words: vec![c[1].to_lowercase()], ..Default::default() } }; }
            continue;
        }
        let mut safe = (parts.len(), gives.len(), s.as_str());
        // a sentence that adds to one we could not read cannot stand alone
        let gap = std::mem::take(&mut lost);
        let mut read = || -> Option<()> {
            let mut p = P::new(s);
            let then = p.is(r"(?:then|also),?\s*") || cached(r"(?i)\binstead of\b|\balso gets?\b").is_match(s);
            if then && gap { return None; }
            // "If ..., it gets +10000 instead of +5000": on top of the sentence before
            let mut cs = if then { before.clone() } else { h.conds.clone() };
            let mut each: Option<Per> = None;
            if !leading_conds(&mut p, &mut cs) || !cs.iter().all(|c| c.ok_for_cont()) { return None; }
            before = cs.clone();
            while !p.done() {
                // "..., and if you have six or more, it gets ...": needs both
                let l = p.s.to_lowercase();
                if l.starts_with("if ") || l.starts_with("during ") {
                    if !leading_conds(&mut p, &mut cs) || !cs.iter().all(|c| c.ok_for_cont()) { return None; }
                    before = cs.clone();
                }
                if l.starts_with("for each ") || l.starts_with("for every ") { each = Some(lead_each(&mut p)?); }
                let mut add = |cs: &[Cond], target: Target, mods: StatMods| parts.push(ContPart { conds: cs.to_vec(), target, mods, per: None });
                let done = if p.is(r#"(?:all of )?your vanguards?(?:'s|') "?\[limit-break 4\]"?(?: abilities)? (?:is|are|becomes?) active(?: even (?:when you have three or less damage|if your damage has three or less cards))?"#) {
                    add(&cs, everyone(Side::Me, Zone::VC), flag("lb_free")); true
                } else if let Some((flags, more)) = side_rule(&mut p) {
                    let k: Vec<Cond> = cs.iter().cloned().chain(more).collect();
                    add(&k, Target::This, StatMods { flags, ..Default::default() }); true
                } else if p.is(r"your opponent's intercept does not activate(?: AUTO)?\b|your opponent cannot intercept|your opponent's units cannot intercept") {
                    add(&cs, everyone(Side::Opp, Zone::RC), flag("no_intercept")); true
                } else if p.is(r"your units cannot boost this unit") {
                    add(&cs, Target::This, flag("no_boost")); true
                } else if let Some(c) = p.m(r"all of your opponent's units (?:that were )?put on \(GC\) from \(RC\) lose all of their (CONT and )?AUTO abilities") {
                    if !c[1].is_empty() { add(&cs, Target::This, flag("@mute_moved_guards")); }
                    add(&cs, Target::Group { who: Side::Opp, zone: Zone::GC, filter: CardFilter { states: vec!["from_rc".into()], ..Default::default() } }, flag("lose_auto")); true
                } else if p.is(r"this unit battles all of your opponent's units in a column(?: in one attack)?") {
                    add(&cs, Target::This, flag("battle_column")); true
                } else if p.is(r"this unit(?: also)? battles all of your opponent's front row units(?: for that battle)?") {
                    add(&cs, Target::This, flag("battle_front")); true
                } else if let Some(c) = p.m(r"when this unit (?:would attack|attacks), it (?:also )?battles all of (your opponent's front row units|your opponent's units in a column|your opponent's units|the units in one of your opponent's columns)(?: in one attack)?") {
                    let w = c[1].to_lowercase();
                    add(&cs, Target::This, flag(if w.contains("front") { "battle_front" } else if w.contains("column") { "battle_column" } else { "battle_all" })); true
                } else if let Some((f, true)) = { let at = p.s; let r = p.is(r"when your ").then(|| filter(&mut p)).flatten().filter(|x| x.1 == Head::Van).map(|x| (x.0, p.is(r" (?:would attack|attacks), it battles all of your opponent's units"))); if !matches!(r, Some((_, true))) { p.s = at; } r } {
                    add(&cs, Target::Group { who: Side::Me, zone: Zone::VC, filter: f }, flag("battle_all")); true
                } else if p.is(r"this unit can only attack if ") {
                    let v = conds(&mut p)?;
                    if !v.iter().all(|c| c.ok_for_cont()) { return None; }
                    let k: Vec<Cond> = cs.iter().cloned().chain([Cond::Not(Box::new(Cond::All(v)))]).collect();
                    add(&k, Target::This, flag("no_attack")); true
                } else if let Some(k) = { let at = p.s; p.is(r"the original power of ").then(|| at) } {
                    let _ = k;
                    let t = about_plain(&mut p, &fx)?;
                    let n = p.m(r" becomes? ([\d,]+)")?[1].replace(',', "").parse().ok()?;
                    let m = StatMods { base_power: Some(n), ..Default::default() };
                    if p.is(r" including heart cards\b") {
                        let Target::Group { who, zone: Zone::Field, filter } = &t else { return None; };
                        add(&cs, Target::Group { who: *who, zone: Zone::Heart, filter: filter.clone() }, m.clone());
                    }
                    add(&cs, t, m); true
                } else { false };
                if !done {
                    // "and can attack from the back row": the same unit again
                    let again = parts.last().map(|x| x.target.clone()).filter(|_| cached(r"(?i)^(?:(?:also )?gets? |cannot |can |its original )").is_match(p.s));
                    let own = cached(r"(?i)^its original ").is_match(p.s);
                    let target = match again { Some(t) => { if own { p.is("its"); } else { p.s = &s[s.len() - p.s.len() - 1..]; } t } None if parts.last().is_some_and(|x| matches!(x.target, Target::Host)) && p.is(r"(?:it|that unit)\b") => Target::Host,
                        // "All of your units get ... If ..., they get ... instead": the same units
                        // "If you have four or more <Afterglow> on your (RC), they ...": those counted
                        None => {
                            let counted = || match spoken_of(&cs).as_deref() {
                                Some([(who, zone @ (Zone::Field | Zone::RC), f)]) => Some(Target::Group { who: *who, zone: *zone, filter: CardFilter { distinct: None, ..f.clone() } }),
                                _ => None,
                            };
                            let named = parts.iter().rev().map(|x| &x.target).find(|t| !matches!(t, Target::This | Target::Host)).cloned().or_else(counted);
                            match named.filter(|_| p.is(r"(?:they|those units)\b")) { Some(t) => t, None => about(&mut p, &fx)? }
                        } };
                    let at = p.s;
                    if p.is(r" (?:also )?gets? ") {
                        let copy = copied(&mut p, &cs);
                        if copy.is_some() { gives.push(Give { conds: cs.clone(), target: target.clone(), grant: vec![], copy }); let at = p.s; if !p.done() && !(p.is(r"\s*(?:, and |, | and )(?:it (?:also )?gets )?") && cached(r#"(?i)^(?:power|critical|shield|drive|grade|"|«|\[)"#).is_match(p.s)) { p.s = at; } }
                        if gives.len() == safe.1 || !p.done() && cached(r#"(?i)^(?:power|critical|shield|drive|grade|"|«|\[)"#).is_match(p.s) {
                            let (mut m, g) = stat_mods(&mut p)?;
                            let mut per = per_each(&mut p)?;
                            if let Some(c) = p.m(r"\s+instead of (?:(power|critical|drive|shield))?\+?([\d,]+)") {
                                let n = c[2].replace(',', "").parse::<i64>().ok()?;
                                if !g.is_empty() { return None; }
                                // the greater number replaces the one given before
                                match c[1].to_lowercase().as_str() { "critical" => m.critical -= n as i32, "drive" => m.drive -= n as i32, "shield" => m.shield -= n, _ => { if m.power == 0 { return None; } m.power -= n } }
                                if per.is_none() { per = per_each(&mut p)?; }
                                // "for every six cards ... it gets +10000 instead of +5000": counted the same way
                                if per.is_none() && each.is_none() {
                                    let same = |x: &&ContPart| match c[1].to_lowercase().as_str() { "critical" => x.mods.critical as i64 == n, "drive" => x.mods.drive as i64 == n, "shield" => x.mods.shield == n, _ => x.mods.power == n };
                                    per = parts.iter().rev().find(same)?.per.clone();
                                }
                            }
                            if per.is_none() { per = each.take(); }
                            if per.as_ref().is_some_and(|x| !x.steady()) { return None; }
                            if !g.is_empty() {
                                // printed abilities given for as long as the conditions hold
                                if per.is_some() || g.iter().any(|a| a.kind == AbilityKind::Cont && !a.gives.is_empty()) { return None; }
                                gives.push(Give { conds: cs.clone(), target: target.clone(), grant: g, copy: None });
                            }
                            parts.push(ContPart { conds: cs.clone(), target, mods: m, per });
                        } else { parts.push(ContPart { conds: cs.clone(), target, mods: StatMods::default(), per: None }); }
                    } else {
                        p.s = at;
                        let mods = powers(&mut p)?;
                        parts.push(ContPart { conds: cs.clone(), target, mods, per: None });
                    }
                }
                if p.done() { break; }
                p.m(r"\s*(?:, and |, nor |, (?:then, )?| and )")?;
                safe = (parts.len(), gives.len(), &s[s.len() - p.s.len()..]);
            }
            Some(())
        };
        if read().is_none() {
            parts.truncate(safe.0);
            gives.truncate(safe.1);
            lost = true;
            unread.push(safe.2.trim().to_string());
        }
    }
    if parts.is_empty() { return None; }
    // "all of your units get Shield+5000": those on (GC) too
    let guards: Vec<ContPart> = parts.iter().filter(|x| x.mods.shield != 0).filter_map(|x| match &x.target {
        Target::Group { who, zone: Zone::Field, filter } if filter.front.is_none() && !filter.same_column => Some(ContPart { target: Target::Group { who: *who, zone: Zone::GC, filter: filter.clone() }, mods: StatMods { shield: x.mods.shield, ..Default::default() }, conds: x.conds.clone(), per: x.per.clone() }),
        _ => None,
    }).collect();
    parts.extend(guards);
    #[cfg(test)]
    READ.with(|r| r.borrow_mut().push((ab.text.clone(), format!("CONT zones={:?} {:?} gives={} left={:?}", ab.zones, parts, gives.len(), unread))));
    // a card outside the field can only change others
    if h.zones.iter().any(far) && parts.iter().any(|x| matches!(x.target, Target::This)) { return None; }
    ab.needs = parts[0].conds.clone();
    if !unread.is_empty() { ab.manual_note = Some(put_back(&unread.join(" "))); }
    ab.gives = gives;
    // what the engine has to look out for
    let has = |f: &dyn Fn(&StatMods) -> bool| parts.iter().any(|x| f(&x.mods));
    let hearts = parts.iter().any(|x| matches!(x.target, Target::Group { zone: Zone::Heart, .. }));
    let keys: Vec<&str> = [("cont:heart", hearts), ("cont:@", has(&|m| m.flags.iter().any(|f| f.starts_with('@')))), ("cont:grade", has(&|m| m.grade != 0)), ("cont:lose_auto", has(&|m| m.flags.iter().any(|f| f == "lose_auto")))].into_iter().filter(|x| x.1).map(|x| x.0).collect();
    if !keys.is_empty() { ab.on = Some(keys.join("|")); }
    ab.can_flag = Some(parts.iter().flat_map(|x| x.mods.flags.iter().cloned().chain((x.mods.grade != 0).then(|| crate::engine::state::GRADE.to_string()))).collect());
    ab.cont_aura = Some(Arc::new(move |ctx: &AbilityCtx, u: u64| {
        let mut sum: Option<StatMods> = None;
        for part in &parts {
            if let Some(m) = part.mods_for(ctx.gs(), ctx.me_idx, ctx.card_uid, u) { sum.get_or_insert_with(Default::default).add(&m); }
        }
        sum
    }));
    Some(ab)
}

/// "the original Power of" whom
fn about_plain(p: &mut P, fx: &Fx) -> Option<Target> {
    let at = p.s;
    if let Some(t) = subject(p, fx) { return Some(t); }
    p.s = at;
    p.is(r"(?:all (?:of )?)?your ");
    let (f, h) = filter(p)?;
    Some(Target::Group { who: Side::Me, zone: field_zone(h)?, filter: f })
}
