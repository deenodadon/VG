//! Costs beyond the plain blasts, discards and retires.

use super::*;

const ZP: &str = r"(hand|drop|soul|damage|bind|g zone|order zone|ride deck|gauge|memory|prison|\((?:VC|RC|VC/RC)\)|rear-guards?)";

struct Places { zones: Vec<Zone>, circle: Option<&'static str>, each: bool }

/// "from your hand, soul, or drop", "on (RC)", "from the front row left (RC)"
fn places(p: &mut P) -> Option<Places> {
    let at = p.s;
    if let Some(c) = p.m(r"\s+(?:from|on) (?:your |the )?(front|back) row (left|right|center) \(RC\)") {
        let n = match (c[1].to_lowercase().as_str(), c[2].to_lowercase().as_str()) { ("front", "left") => "FL", ("front", "right") => "FR", ("back", "left") => "BL", ("back", "right") => "BR", ("back", _) => "BC", _ => { p.s = at; return None; } };
        return Some(Places { zones: vec![Zone::RC], circle: Some(n), each: false });
    }
    p.m(r"\s+(?:from|in|on) (?:among )?")?;
    let mut out = Places { zones: Vec::new(), circle: None, each: false };
    loop {
        p.is(r"(?:your|the|an?) ");
        let Some(c) = p.m(ZP) else { p.s = at; return None; };
        out.zones.push(if c[1].to_lowercase().starts_with("rear") { Zone::RC } else { zone_word(&c[1])? });
        let more = p.s;
        if let Some(k) = p.m(r",? (and/or|or|and) |, ") {
            // "bind" is a place and a verb
            if !cached(&format!(r"(?i)^bind {}\b", IT)).is_match(p.s) && cached(&format!(r"(?i)^(?:your |the |an? )?{}(?:\s|,|$|\.)", ZP)).is_match(p.s) { out.each |= k[1].eq_ignore_ascii_case("and"); continue; }
            p.s = more;
        }
        return Some(out);
    }
}

fn whole(from: Vec<Zone>, filter: CardFilter, min: usize, max: usize, act: CostAct) -> ExtraCost { ExtraCost::Many { from, filter, min, max, act } }

pub(super) fn more_costs(p: &mut P, cost: &mut Cost) -> Option<()> {
    if let Some(c) = p.m(&format!(r"pay {} (?:of your )?gauges?$", NUM)) { cost.gauge += parse_num(&c[1])?; return Some(()); }
    if p.is(r"return this (?:card|unit) to (?:your |the )?deck$") { cost.extra.push(ExtraCost::SelfIn); return Some(()); }
    if p.is(r"lock this unit$") { cost.extra.push(ExtraCost::SelfLock); return Some(()); }
    if let Some(c) = p.m(r"\[?rest\]? this unit, and (lock it|put it into (?:your )?soul)$") {
        cost.rest = true;
        if c[1].to_lowercase().starts_with("lock") { cost.extra.push(ExtraCost::SelfLock) } else { cost.soul_self = true }
        return Some(());
    }
    if let Some(c) = p.m(r"(?:put this (?:card|unit) (?:into|in|on) (?:your )?(damage)( face down)?|(bind) this (?:card|unit) (?:face down)|turn this (?:face up )?card (face down))$") {
        cost.extra.push(ExtraCost::SelfTo(if !c[3].is_empty() { Dest::BindDown } else if !c[4].is_empty() { Dest::FaceDown } else if c[2].is_empty() { Dest::Damage } else { Dest::DamageDown }));
        return Some(());
    }
    if p.is(r"put this card that was in the ride deck into (?:the |your )?ride deck face up$") {
        cost.when.push(Cond::SelfMatches(CardFilter { from_ride: true, ..Default::default() }));
        cost.extra.push(ExtraCost::SelfTo(Dest::RideDeck));
        return Some(());
    }
    if p.is(r"reveal this card(?: to your opponent)?, and put it on (?:the )?bottom of (?:your |the )?deck$") { cost.extra.extend([ExtraCost::SelfTo(Dest::Reveal), ExtraCost::SelfTo(Dest::DeckBottom)]); return Some(()); }
    if p.is(r"put this (?:card|unit) into (?:your |the )?order zone$") { cost.extra.push(ExtraCost::SelfTo(Dest::Order)); return Some(()); }
    if p.is(r"put this card into (?:your )?drop from face up$") { cost.when.push(Cond::SelfMatches(CardFilter { face_up: Some(true), ..Default::default() })); cost.extra.push(ExtraCost::SelfTo(Dest::Drop)); return Some(()); }
    if p.is(r"reveal this card(?: to your opponent)?, and put it on (?:the )?top of (?:your |the )?deck$") { cost.extra.extend([ExtraCost::SelfTo(Dest::Reveal), ExtraCost::SelfTo(Dest::DeckTop)]); return Some(()); }
    if let Some(c) = p.m(&format!(r"bind (?:the top {} cards?|{} cards? from the top|the top card) of (?:your|the) deck(?: face up)?$", NUM, NUM)) { cost.extra.push(ExtraCost::BindTop(if c[1].is_empty() && c[2].is_empty() { 1 } else { parse_num(if c[1].is_empty() { &c[2] } else { &c[1] })? })); return Some(()); }
    if let Some(c) = p.m(&format!(r"(?:put|discard) (?:{n} cards? from the top|the top (?:{n} )?cards?) of (?:your|the) deck(?: (?:in)?to (?:your |the )?drop)?$", n = NUM)) {
        if c[0].to_lowercase().starts_with("put") && !c[0].to_lowercase().ends_with("drop") { return None; }
        cost.extra.push(ExtraCost::Mill(if c[1].is_empty() && c[2].is_empty() { 1 } else { parse_num(if c[1].is_empty() { &c[2] } else { &c[1] })? }));
        return Some(());
    }
    // "your hand has one or more cards, and discard all of the cards in your hand"
    if let Some(c) = p.m(r"your (soul|hand) has one or more cards, and (?:\[?soul-blast\]? all of your (soul)|discard all (?:of )?(?:the )?cards in your (hand))$") {
        let z = zone_word(&c[1])?;
        if z == Zone::Soul && c[2].is_empty() || z == Zone::Hand && c[3].is_empty() { return None; }
        cost.extra.push(ExtraCost::All { from: vec![z], filter: Default::default(), act: CostAct::To(Dest::Drop), some: true });
        return Some(());
    }
    if let Some(c) = p.m(r"call an? (grade \d(?: or less)?(?: [^\n]*?)?) from (?:your )?hand to \(RC\)$") {
        let words = c[1].to_string();
        let mut q = P::new(&words);
        let (f, _) = filter(&mut q)?;
        if !q.done() { return None; }
        cost.extra.push(whole(vec![Zone::Hand], f, 1, 1, CostAct::Call));
        return Some(());
    }
    if p.is(r"choose the same number of cards from your hand as the number of your opponent's rear-guards, and discard them$") { cost.extra.push(ExtraCost::DiscardPerRear); return Some(()); }
    if let Some(c) = p.m(&format!(r"\[?(soul|counter)-blast\]? (?:up to {n}|{n}(?: or (more))?)\]? ", n = NUM)) {
        let (mut f, _) = filter(p)?;
        if !p.done() && !p.s.trim_matches([']', ' ', '.']).is_empty() { return None; }
        let (min, max) = if !c[2].is_empty() { (0, parse_num(&c[2])?) } else { let n = parse_num(&c[3])?; (n, if c[4].is_empty() { n } else { 99 }) };
        cost.extra.push(if c[1].eq_ignore_ascii_case("soul") { whole(vec![Zone::Soul], f, min, max, CostAct::To(Dest::Drop)) } else { f.face_up = Some(true); whole(vec![Zone::Damage], f, min, max, CostAct::To(Dest::FaceDown)) });
        return Some(());
    }
    if let Some(c) = p.m(r"(?:discard|choose) one or more cards with (?:the )?(?:sum|total) of their (?:original )?grades (?:being |is |equal to )?(\d+) or (?:greater|more) from your hand(?:,? (?:and )?discard them)?$") {
        cost.extra.push(ExtraCost::GradeSum { from: vec![Zone::Hand], filter: Default::default(), sum: c[1].parse().ok()?, act: CostAct::To(Dest::Drop) });
        return Some(());
    }
    if p.is(r"put this (?:card|unit) on (?:the )?bottom of (?:your |the )?deck$") { cost.extra.push(ExtraCost::SelfTo(Dest::DeckBottom)); return Some(()); }
    // "that unit" and "that boosted unit" are the unit attacking in the battle these abilities wait for
    if let Some(c) = p.m(r"(bind that unit|put that boosted unit into your soul)$") {
        cost.extra.push(whole(vec![Zone::RC], CardFilter { attacking: true, ..Default::default() }, 1, 1, CostAct::To(if c[1].to_lowercase().starts_with("bind") { Dest::Bind } else { Dest::Soul })));
        return Some(());
    }

    let v = p.m(r"(discard|retire|reveal|bind|return|put|choose|turn|lock|\[?rest\]?|remove) ")?;
    let word = v[1].to_lowercase().trim_matches(['[', ']']).to_string();
    // "put a card each from your rear-guards, hand, and drop into your soul"
    if p.is(r"a card each\b") {
        let at = places(p)?;
        let d = dest(p)?;
        if word != "put" || !p.done() { return None; }
        cost.extra.extend(at.zones.into_iter().map(|z| whole(vec![z], Default::default(), 1, 1, CostAct::To(d))));
        return Some(());
    }
    p.is(r"a total of ");
    let another = p.is(r"another ");
    let mut every = false;
    let (min, max) = if another { (1, 1) }
        else if p.is(r"all (?:of )?(?:the )?") { every = true; (0, 99) }
        else if p.is(r"any number of ") { (0, 99) }
        else if let Some(c) = p.m(&format!(r"up to {} ", NUM)) { (0, parse_num(&c[1])?) }
        else if let Some(c) = p.m(&format!(r"{n} or more, up to (?:a total of )?{n} ", n = NUM)) { (parse_num(&c[1])?, parse_num(&c[2])?) }
        else if let Some(c) = p.m(&format!(r"{}( or more)? ", NUM)) { let n = parse_num(&c[1])?; (n, if c[2].is_empty() { n } else { 99 }) }
        else if p.s.starts_with('"') { (1, 1) } else { return None; };
    let its = p.is(r"(?:of )?this unit's equip gauges?$");
    if its || p.is(r"equip gauges?\b") {
        let from = vec![if its { Zone::EquipGauge } else { Zone::AnyEquip }];
        let act = match word.as_str() { "discard" => CostAct::To(Dest::Drop), "put" => CostAct::To(dest(p)?), _ => return None };
        if !p.done() { return None; }
        cost.extra.push(if every { ExtraCost::All { from, filter: Default::default(), act, some: false } } else { whole(from, Default::default(), min, max, act) });
        return Some(());
    }
    let of_other = p.is(r"of your other |other of your |your other ");
    let own = of_other || p.is(r"of your |your ");
    let other = p.is(r"other ") || another || of_other;
    let front = p.m(r"(front|back) row \(RC\) ").map(|c| c[1].eq_ignore_ascii_case("front"));
    let (mut f, h) = filter(p)?;
    f.other = f.other || other;
    if front.is_some() { f.front = front; }
    // "a unit named A and a unit named B from your (RC), and put them into your soul"
    let second = { let at = p.s; if min == 1 && max == 1 && p.is(r" and an? ") { match filter(p) { Some((g, _)) => Some(g), None => { p.s = at; None } } } else { None } };
    let at = places(p);
    let mut circle = at.as_ref().and_then(|a| a.circle);
    let mut each = at.as_ref().is_some_and(|a| a.each);
    let mut from: Option<Vec<Zone>> = at.map(|a| a.zones).or_else(|| front.map(|_| vec![Zone::RC]));
    // what else is said about the cards after the place
    if p.is(r" that (?:was|were) in the ride deck") { f.from_ride = true; }
    if let Some(c) = p.m(&format!(r" with {} in (?:its|their) card names?", NAMES)) { if !f.name_has.is_empty() { return None; } f.name_has = quoted(&c[1]); }
    if p.is(r" that does not have the same name as face up cards in your bind") { f.name_not_in = Some(Zone::Bind); }
    let sum = p.m(r",? (?:with|so that|such that) (?:the )?(?:sum|total) of their (?:original )?grades (?:being|is|equal to|are|equals?)? ?(\d+) or (?:greater|more)");
    if from.is_none() && (own || matches!(h, Head::Rear | Head::Van)) { from = field_zone(h).map(|z| vec![z]); }
    if from.is_none() && h == Head::Unit && (matches!(word.as_str(), "lock" | "retire") || f.same_column || f.other_column) { from = Some(vec![Zone::RC]); }
    let with_self = p.is(r" and this unit into (?:your )?soul$");
    let mut act = |p: &mut P, w: &str, f: &mut CardFilter| -> Option<CostAct> {
        Some(match w {
            "discard" => { from.get_or_insert(vec![Zone::Hand]); CostAct::To(Dest::Drop) }
            "retire" => { from.get_or_insert(vec![Zone::RC]); CostAct::To(Dest::Drop) }
            "reveal" => {
                let at = p.s;
                if p.is(&format!(r",? and (?:put|return) {}", IT)) { if p.is(r" (?:in)?to (?:your |the )?deck\b") { CostAct::ShowIn } else { p.s = at; p.m(&format!(r",? and (?:put|return) {}", IT))?; CostAct::Show(dest(p)?) } } else { CostAct::To(Dest::Reveal) }
            }
            "bind" => if p.is(r"\s+face down") { CostAct::To(Dest::BindDown) } else { p.is(r"\s+face up"); CostAct::To(Dest::Bind) },
            "remove" => { p.is(r"\s+from the (?:game|fight)"); CostAct::To(Dest::Removed) }
            "lock" => { from.get_or_insert(vec![Zone::RC]); CostAct::Lock }
            "rest" => CostAct::Rest,
            "turn" => { p.m(r"\s+face up")?; f.face_up = Some(false); CostAct::FlipUp }
            "return" | "put" => if p.is(r"\s+(?:in)?to (?:your |the )?deck\b") { CostAct::ShuffleIn }
                else if p.is(r"\s+into (?:your |the )?damage face down") { CostAct::To(Dest::DamageDown) }
                else { CostAct::To(dest(p)?) },
            _ => return None,
        })
    };
    let mut way2 = None;
    let a = if with_self { if word != "put" { return None; } cost.soul_self = true; f.other = true; CostAct::To(Dest::Soul) }
        else if word == "choose" {
            p.is(r"(?:,? and |, )");
            let w = p.m(r"(discard|retire|reveal|bind|return|put|turn|lock|\[?rest\]?|remove) ")?[1].to_lowercase().trim_matches(['[', ']']).to_string();
            p.m(IT)?;
            if w == "put" && p.is(r" on the top or bottom of (?:your |the )?deck(?: in any order)?$") { way2 = Some(CostAct::To(Dest::DeckBottom)); CostAct::To(Dest::DeckTop) }
            else {
                let a = act(p, &w, &mut f)?;
                if p.is(&format!(r",? or bind {}$", IT)) { way2 = Some(CostAct::To(Dest::Bind)); }
                a
            }
        } else { act(p, &word, &mut f)? };
    // "return two cards with ... to the deck from drop"
    if from.is_none() { let at = places(p)?; circle = at.circle; each = at.each; from = Some(at.zones); }
    if !p.done() { return None; }
    let from = from?;
    f.circle = f.circle.or(circle.map(String::from));
    if a == CostAct::Lock && from != [Zone::RC] { return None; }
    if a == CostAct::Rest && !from.iter().all(|z| matches!(z, Zone::RC | Zone::VC | Zone::Field | Zone::Order)) { return None; }
    if let Some(s) = sum { cost.extra.push(ExtraCost::GradeSum { from, filter: f, sum: s[1].parse().ok()?, act: a }); return Some(()); }
    if every { cost.extra.push(ExtraCost::All { from, filter: f, act: a, some: false }); return Some(()); }
    if let Some(g) = second { cost.extra.extend([whole(from.clone(), f, 1, 1, a), whole(from, g, 1, 1, a)]); return Some(()); }
    // "a card from your drop and soul, and return them": one from each
    if each && from.len() > 1 && word == "choose" && max == 1 { cost.extra.extend(from.into_iter().map(|z| whole(vec![z], f.clone(), 1, 1, a))); return Some(()); }
    let one = whole(from.clone(), f.clone(), min, max, a);
    cost.extra.push(match way2 { Some(b) => ExtraCost::Either(vec![one, whole(from, f, min, max, b)]), None => one });
    Some(())
}

/// "[A or B]": the first " or " that leaves a cost on both sides; the verb may be said only once.
pub(super) fn split_ways(s: &str) -> Option<Vec<Cost>> {
    let verb = s.split(' ').next().unwrap_or("").to_string();
    for m in cached(r"(?i),? or ").find_iter(s) {
        let (a, b) = (&s[..m.start()], &s[m.end()..]);
        let Some(x) = parse_cost_str(a) else { continue; };
        let rest = |t: &str| parse_cost_str(t).map(|c| vec![c]).or_else(|| split_ways(t));
        if let Some(mut y) = rest(b).or_else(|| if cached(r"(?i)^(?:discard|retire|bind|put|return|reveal)$").is_match(&verb) { rest(&format!("{} {}", verb, b)) } else { None }) {
            y.insert(0, x);
            return Some(y);
        }
    }
    None
}

/// "If you retired two or more units": when nothing in the effect did that before, the cost did.
pub(super) fn paid_words(steps: &mut [Step], seen: &mut Vec<&'static str>) {
    for s in steps {
        match s {
            Step::Do(_, a) => seen.extend(verb_of(a)),
            Step::Draw(_) | Step::Choose { .. } | Step::ChooseFrom { .. } | Step::Amount(_) | Step::Shuffle | Step::SoulCharge(_) | Step::CounterCharge(_) => {}
            Step::If(conds, v) => {
                for c in conds { if let Cond::DidCards { verb, .. } = c { if verb.is_some_and(|w| matches!(w, "retired" | "bound" | "put" | "discarded" | "returned") && !seen.contains(&w) && !seen.contains(&"?")) { *verb = verb.map(paid_word); } } }
                paid_words(v, seen);
            }
            Step::May(_, v) | Step::Opp(v) => paid_words(v, seen),
            Step::RestOfLooked(d) => seen.extend(verb_of(&Act::To(*d))),
            Step::Divine { .. } => seen.push("put"),
            Step::Sort { to, .. } => for d in to { seen.extend(verb_of(&Act::To(*d))); },
            Step::Ban { .. } | Step::Match { .. } | Step::SetTo { .. } | Step::FromMoved { .. } | Step::Take(_) | Step::Gift { .. } | Step::Column | Step::Win | Step::Random { .. } | Step::SwitchRows | Step::StrideSelf | Step::PersonaRide | Step::Declare(..) | Step::TurnFlag(..) | Step::Cradle(..) | Step::SomeOf(..) | Step::AlchemagicLess { .. } | Step::Double { .. } | Step::PlayerRule(..) | Step::Attack(..) | Step::Redirect(..) | Step::Dominate(..) | Step::NoRide(..) | Step::Persona(_) | Step::Bar(_) | Step::Activate(_) | Step::ForceTo(_) => {}
            Step::Mute(_, v) | Step::Repeat(_, v) => paid_words(v, seen),
            Step::Also(_) => {}
            _ => seen.push("?"),
        }
    }
}
