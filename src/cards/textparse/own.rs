//! Wordings of single cards: additional turns, lost abilities, abilities taken from other cards,
//! cards placed as a heart. The entries in `cards/entries.txt` are written in these words, too.
use super::*;

/// More words behind a kind of card.
pub(super) fn tail(p: &mut P, f: &mut CardFilter) -> bool {
    let at = p.s;
    if let Some(c) = p.m(r"\s+with (?:an? )?original power ([\d,]+)\b") {
        if let (Ok(n), false) = (c[1].replace(',', "").parse(), cached(r"(?i)^ or (?:less|greater|more)\b").is_match(p.s)) {
            (f.printed_min, f.printed_max) = (Some(n), Some(n));
            return true;
        }
        p.s = at;
    }
    // "with grade -1 than that unit"
    if let Some(c) = p.m(r"\s+with (?:a )?grade ?-(\d) (?:than|of|to|from) ") {
        if let (Ok(n), Some(v)) = (c[1].parse::<i32>(), which(p)) { f.like = Some((v, Like::GradePlus(-n))); return true; }
        p.s = at;
    }
    // "with grade 1 or 3" (neighbours, like 1 or 2, are a range)
    if let Some(c) = p.m(r"\s+with grade (\d) or (?:grade )?(\d)\b") {
        if let (Ok(a), Ok(b), true, false) = (c[1].parse::<i32>(), c[2].parse::<i32>(), f.any_of.is_empty(), cached(r"(?i)^ or\b").is_match(p.s)) {
            f.any_of = [a, b].iter().map(|n| CardFilter { grade_min: Some(*n), grade_max: Some(*n), ..Default::default() }).collect();
            return true;
        }
        p.s = at;
    }
    false
}

/// More conditions.
pub(super) fn cond(p: &mut P) -> Option<Cond> {
    let start = p.s;
    let r = own_cond(p);
    if r.is_none() { p.s = start; }
    r
}

fn own_cond(p: &mut P) -> Option<Cond> {
    let never = |q: PastQuery| Cond::Past { q, cmp: Cmp::Eq, n: 0 };
    if let Some(c) = p.m(r"this unit was not placed from (?:your )?(hand|drop|soul|deck|bind)\b") {
        return Some(Cond::Not(Box::new(Cond::SelfPlaced { from: Some(zone_word(&c[1]).or(c[1].eq_ignore_ascii_case("deck").then_some(Zone::Deck))?), by: 0 })));
    }
    if let Some(c) = p.m(&format!(r"you (?:have )?\[?soul-blast(?:ed)? ?{}\]? or more cards(?: in total)? this turn\b", NUM)) {
        return Some(Cond::Past { q: PastQuery { what: "soul-blast", who: Some(Side::Me), sum: true, ..Default::default() }, cmp: Cmp::Ge, n: parse_num(&c[1])? });
    }
    if let Some(c) = p.m(&format!(r"your legion mate's critical is {}(?: or (?:more|greater))?", NUM)) {
        let f = CardFilter { states: vec!["mate".into()], critical_min: Some(parse_num(&c[1])? as i32), ..Default::default() };
        return Some(count(Side::Me, Zone::VC, f, Cmp::Ge, 1));
    }
    if p.is(r"you did not attack with a (?:unit|card) without ") {
        let names = quoted(&p.m(NAMES)?[1]);
        p.m(r" in (?:its|their) card names?")?;
        p.m(r" (?:this|that) turn")?;
        return Some(never(PastQuery { what: "attack", who: Some(Side::Me), filter: CardFilter { not_has: names, ..Default::default() }, ..Default::default() }));
    }
    if p.is(r"you put (?:an? |one or more )") {
        let (f, _) = filter(p)?;
        p.m(r" on the bottom of (?:your|the|their) deck\b")?;
        return Some(Cond::DidCards { verb: Some("bottom"), filter: f, n: 1, cmp: Cmp::Ge });
    }
    // "your and your opponent's vanguard are grade 1"
    if let Some(c) = p.m(r"your and your opponent's vanguards? (?:are|is) grade (\d)\b") {
        if cached(r"(?i)^ or (?:greater|less|more)\b").is_match(p.s) { return None; }
        let f = CardFilter { grade_min: c[1].parse().ok(), grade_max: c[1].parse().ok(), ..Default::default() };
        return Some(Cond::All(vec![count(Side::Me, Zone::VC, f.clone(), Cmp::Ge, 1), count(Side::Opp, Zone::VC, f, Cmp::Ge, 1)]));
    }
    // "that unit has the wave ability", "the chosen unit has "X" in its card name"
    if p.is(r"(?:that|the chosen) (?:unit|card) has ") {
        let text = format!("card with {}", p.s);
        let mut q = P { s: &text };
        let (f, _) = filter(&mut q)?;
        if !ends(&q) || f.of_place() || q.s.len() >= p.s.len() { return None; }
        p.s = &p.s[p.s.len() - q.s.len()..];
        return Some(Cond::Picked(f));
    }
    if p.is(r"you placed (?:a|one or more) (?:heart )?cards?(?: as a heart)?\b") { return Some(Cond::Did(true)); }
    // "the revealed cards have four or more different grades"
    if let Some(c) = p.m(&format!(r"the revealed cards have {} or more different (grades|card names)\b", NUM)) {
        let d = if c[2].eq_ignore_ascii_case("grades") { Distinct::Grades } else { Distinct::Names };
        let per = Per { parts: vec![(Side::Me, Zone::Field, CardFilter { distinct: Some(d), ..Default::default() })], what: Counted::Moved("revealed"), div: 1, plus: 0, max: None };
        return Some(Cond::Num { per, cmp: Cmp::Ge, n: parse_num(&c[1])? as i64 });
    }
    if p.is(r"it is this unit's second battle this turn\b") {
        let mine = PastQuery { what: "attack", who: Some(Side::Me), filter: CardFilter { is_self: true, ..Default::default() }, ..Default::default() };
        return Some(Cond::All(vec![Cond::InBattle { boosting: false }, Cond::Past { q: mine, cmp: Cmp::Eq, n: 2 }]));
    }
    if let Some(c) = p.m(r"no unit was placed on your opponent's \(VC\) during the ride phase of your( opponent's)? preceding turn\b") {
        let turn = Some(if c[1].is_empty() { Side::Me } else { Side::Opp });
        return Some(never(PastQuery { what: "put", who: Some(Side::Opp), to: vec!["VC"], phase: Some("ride"), turn, ..Default::default() }));
    }
    None
}

/// More amounts.
pub(super) fn amount(p: &mut P) -> Option<Per> {
    let plain = |what: Counted| Per { parts: vec![], what, div: 1, plus: 0, max: None };
    if let Some(c) = p.m(r"(force|accel|protect) markers? on your \(VC\)") { return Some(plain(Counted::Marks(Side::Me, format!("{}@vc", c[1].to_lowercase())))); }
    if p.is(r"(?:of )?your heart cards?\b") { return Some(Per::cards(Side::Me, Zone::Heart, CardFilter::default())); }
    if p.is(r"(?:cards?|units?|rear-guards?) (?:that were )?time leaped (?:with|by) this effect\b") { return Some(plain(Counted::Moved("leaped"))); }
    None
}

/// What a card says about itself.
pub(super) fn rule(p: &mut P) -> Option<SelfWhat> {
    if p.is(r"this card is (?:also )?regarded as an? g[- ]unit\b") { return Some(SelfWhat::GUnit); }
    None
}

/// "a grade 4 or 3 or 2 or 0", "any grade from 0 to 3"
fn grades(p: &mut P) -> Option<Vec<i32>> {
    if let Some(c) = p.m(r"(?:any )?grades? (?:from )?(\d) ?(?:~|to|-) ?(\d)\b") { return Some((c[1].parse().ok()?..=c[2].parse().ok()?).collect()); }
    let c = p.m(r"(?:an? )?grade (\d(?:(?:,? or |, )\d)*)\b(?: card)?")?;
    Some(c[1].chars().filter_map(|x| x.to_digit(10)).map(|n| n as i32).collect())
}

/// "When this card would be discarded, it may be discarded as a grade 3": what it counts as while it pays.
pub(super) fn pays(p: &mut P) -> Option<SelfWhat> {
    let start = p.s;
    let (from, to, by) = if p.is(r"(?:when|if|while) this card would be discarded, (?:(?:it|this card) may be discarded|you may discard (?:it|this card)) as ") { (Zone::Hand, Some(Dest::Drop), Payee::Any) }
        else if p.is(r"when you would discard cards from (?:your )?hand for the cost of your G unit's ability, (?:(?:it|this card) may be discarded|you may discard (?:it|this card)) as ") { (Zone::Hand, Some(Dest::Drop), Payee::GUnit) }
        else if p.is(r"when this card would be \[?soul-blast(?:ed)?\]? for the cost of your vanguard's ability, (?:it|this card) may be \[?soul-blast(?:ed)?\]? as ") { (Zone::Soul, Some(Dest::Drop), Payee::Vanguard) }
        else if p.is(r"when an? grade \d card would be revealed from (?:your )?hand for the cost of your card's ability, (?:it|this card) may be revealed as ") { (Zone::Hand, Some(Dest::Reveal), Payee::Any) }
        else if p.is(r"while (?:you are )?choosing a card from your drop for the cost of your card's ability, (?:it|this card) may be chosen as ") { (Zone::Drop, None, Payee::Any) }
        else { return None; };
    let Some(grades) = grades(p).filter(|v| !v.is_empty()) else { p.s = start; return None; };
    Some(SelfWhat::PaysAs { from, to, by, grades })
}

/// The same for every card of a player.
pub(super) fn pays_all(p: &mut P) -> Option<String> {
    if let Some(c) = p.m(r"when you would discard a card from (?:your )?hand, (?:it may be discarded|you may discard it) as an? grade (\d)\b") { return Some(format!("@discard_as:{}", &c[1])); }
    let start = p.s;
    if p.is(r"while (?:you are )?paying the cost for \[stride\], ") {
        if let Some(c) = p.m(r"you may have the cards you discard from (?:your )?hand get grade ?\+(\d) and bind them face up") { return Some(format!("@stride_bind:{}", &c[1])); }
        let of = p.m(r#"if the G unit you \[stride\] has "([^"\n]+)" in its card name, "#).map(|c| low(&c[1])).unwrap_or_default();
        if let Some(c) = p.m(r"(?:all )?(?:of )?the cards in your hand get grade ?\+(\d)\b") { return Some(format!("@stride_plus:{}|{}", &c[1], of)); }
    }
    p.s = start;
    None
}

/// "While you are paying the cost for this ability, you may [Soul-Blast] cards with "X" in their card
/// names from your soul as any grade from 0 to 4": the rule, and the text without this sentence.
pub(super) fn takes(n: &str) -> Option<(SelfWhat, String)> {
    let c = cached(r"(?i)while (?:you are )?paying the cost for this ability, you may \[?soul-blast\]? (cards? [^.\n]+?) from your soul as ((?:any |an? )?grades? [^.\n]+)\.\s*").captures(n)?;
    let (mut who, mut what) = (P::new(&c[1]), P::new(&c[2]));
    let cards = Box::new(filter(&mut who).filter(|_| who.done())?.0);
    let grades = grades(&mut what).filter(|_| what.done())?;
    let at = c.get(0)?;
    Some((SelfWhat::TakesAs { from: Zone::Soul, to: Some(Dest::Drop), cards, grades }, format!("{}{}", &n[..at.start()], &n[at.end()..])))
}

/// "...'s original Power becomes 18000 until ...", behind the unit it is about.
pub(super) fn set_power(p: &mut P, fx: &Fx, t: Target) -> Option<Step> {
    let n = p.m(r"(?:'s|') original power becomes? ([\d,]+)\b")?[1].replace(',', "").parse().ok()?;
    power_is(p, fx, None, t, n)
}
fn power_is(p: &mut P, fx: &Fx, lead: Option<Duration>, t: Target, n: i64) -> Option<Step> {
    Some(Step::Do(t, match lead.or_else(|| late(p)).or(fx.dur).unwrap_or(Duration::Turn) {
        Duration::Turn => Act::SetPower(n),
        dur => Act::Stats { mods: StatMods { base_power: Some(n), ..Default::default() }, dur, per: None, grant: vec![] },
    }))
}

/// More steps.
pub(super) fn step(p: &mut P, fx: &mut Fx) -> Option<Step> {
    let (start, before) = (p.s, fx.clone());
    let r = own_step(p, fx);
    if r.is_none() { p.s = start; *fx = before; }
    r
}

fn own_step(p: &mut P, fx: &mut Fx) -> Option<Step> {
    if p.is(r"you (?:get|take) an (?:additional|extra) turn\b") { return Some(Step::ExtraTurn); }
    if let Some(s) = in_extra(p) { return Some(s); }
    let start = p.s;
    // "for each card put into the deck with this effect, your opponent calls the top card of ..."
    if let Some(per) = lead_each(p).filter(|x| x.of_env()) {
        if let Some(s) = super::step(p, fx) { return Some(Step::Repeat(per, vec![s])); }
    }
    p.s = start;
    let lead = duration(p);
    if lead.is_some() { p.is(r",?\s*(?:and )?"); }
    let time = |p: &mut P, fx: &Fx| lead.or_else(|| late(p)).or(fx.dur);
    if let Some(c) = p.m(r"you cannot ride(, and (?:you )?cannot (?:activate )?persona ride)?\b") {
        let d = time(p, fx).filter(|_| ends(p))?;
        let ride = Step::NoRide(CardFilter::default(), d);
        if c[1].is_empty() { return Some(ride); }
        return (d == Duration::Turn).then(|| seq(vec![ride, Step::TurnFlag("turn:no_persona")]));
    }
    let here = p.s;
    if let Some(c) = p.m(r"(?:its|their) original power becomes? ([\d,]+)\b") {
        let n = c[1].replace(',', "").parse().ok()?;
        return power_is(p, fx, lead, it_target(fx), n);
    }
    if let Some(t) = subject(p, fx) {
        if let Some(c) = p.m(r"(?:'s|') original power becomes? ([\d,]+)\b") {
            let n = c[1].replace(',', "").parse().ok()?;
            return power_is(p, fx, lead, t, n);
        }
    }
    p.s = here;
    // "increase or decrease all of your opponent's front row units' Power to 0"
    if p.is(r"increase or decrease ") {
        if let Some(t) = subject(p, fx) {
            if let Some(c) = p.m(r"(?:'s|')? power to ([\d,]+)\b") {
                let n = c[1].replace(',', "").parse().ok()?;
                return (time(p, fx)? == Duration::Turn).then_some(Step::Do(t, Act::PowerTo(n)));
            }
        }
        p.s = here;
    }
    let it = |s: &str| s.replace("{it}", IT);
    if p.is(&it(r"put {it} into your opponent's damage face down\b")) { return Some(Step::Do(it_target(fx), Act::To(Dest::DamageDown))); }
    if p.is(&it(r"place {it} on your \(VC\) as a heart\b")) { return Some(Step::Do(it_target(fx), Act::AsHeart)); }
    if let Some(c) = p.m(&format!(r"choose (up to )?{} heart cards?", NUM)) {
        let text = format!("card{}", p.s);
        let mut q = P { s: &text };
        let (f, _) = filter(&mut q)?;
        p.s = &p.s[p.s.len() - q.s.len()..];
        p.is(r" (?:from|on) your \(VC\)");
        let n = parse_num(&c[2])?;
        fx.chosen = true;
        return Some(Step::Choose { who: Side::Me, zone: Zone::Heart, filter: f, min: if c[1].is_empty() { n } else { 0 }, max: n });
    }
    if p.is(r"choose all (?:of )?(?:the )?units in your opponent's front row\b") {
        fx.chosen = true;
        // chosen one by one, so that [Resist] counts
        return Some(Step::Choose { who: Side::Opp, zone: Zone::Field, filter: CardFilter { front: Some(true), ..Default::default() }, min: 98, max: 98 });
    }
    if p.is(r"call the top card of (?:your|the) deck\b") {
        let how = call_dest(p)?;
        fx.chosen = true;
        return Some(seq(vec![Step::TakeTop(1), Step::Do(Target::Chosen, Act::Call(how))]));
    }
    if let Some(c) = p.m(&format!(r"choose an auto ability each from {} ", NUM)) {
        let n = parse_num(&c[1])?;
        let (f, _) = filter(p)?;
        let zone = zone_word(&p.m(&format!(r"\s+(?:in|from) (?:your )?{}\b", ZW))?[1])?;
        p.m(r",? and this unit gets (?:all of )?the chosen abilities")?;
        return Some(Step::GainAutos { zone, filter: f, n, dur: time(p, fx)? });
    }
    if p.is(r"reduce (?:those units'|that unit's|its|their) power by the original power of ") {
        let v = which(p)?;
        let per = Per { parts: vec![], what: Counted::Printed(v), div: 1, plus: 0, max: None };
        return Some(Step::Do(it_target(fx), Act::Stats { mods: StatMods { power: -1000, ..Default::default() }, dur: time(p, fx)?, per: Some(per), grant: vec![] }));
    }
    // "your opponent's vanguards and rear-guards lose all of their abilities, and their grade and Power become 1"
    let who = if p.is(r"your opponent's vanguards and rear-guards\b") { Some(Target::Group { who: Side::Opp, zone: Zone::Field, filter: CardFilter::default() }) } else { subject(p, fx) };
    if let Some(t) = who {
        if let Some(c) = p.m(r" loses? all (?:of )?(?:(?:its|their) )?((?:(?:cont|auto|act)(?:,? and |, | ))*)abilities(,? and cannot (?:gain|get) them)?") {
            let named = c[1].to_lowercase();
            let kinds: Vec<&'static str> = ["auto", "act", "cont"].into_iter().filter(|k| named.is_empty() || named.contains(k)).collect();
            let dur = time(p, fx)?;
            let mut v = vec![Step::Do(t.clone(), Act::LoseAbilities { kinds, barred: !c[2].is_empty(), dur })];
            if let Some(c) = p.m(r",? and (?:their|its) grade and power (?:increases? or decreases? to|becomes?) (\d+)\b") {
                let n: i32 = c[1].parse().ok()?;
                if dur != Duration::Turn { return None; }
                v.extend([Step::Do(t.clone(), Act::GradeTo(n)), Step::Do(t, Act::PowerTo(n as i64))]);
            }
            return Some(if v.len() == 1 { v.remove(0) } else { seq(v) });
        }
    }
    None
}

/// "During that additional turn, skip the ride phase, and you cannot [Stride]."
fn in_extra(p: &mut P) -> Option<Step> {
    const OF: &str = r"((?: of| during| in) that (?:additional |extra )?turn)?";
    let start = p.s;
    let mut about = p.is(r"(?:during|in) that (?:additional |extra )?turn, ");
    let (mut v, mut at) = (Vec::new(), p.s);
    loop {
        let said = if let Some(c) = p.m(&format!(r"(?:you )?skip (?:the|your) ride phase( and (?:the )?main phase)?{}", OF)) {
            v.push(InExtra::NoRidePhase);
            if !c[1].is_empty() { v.push(InExtra::NoMainPhase); }
            c[2].to_string()
        } else if let Some(c) = p.m(&format!(r"you cannot (ride|\[stride\]){}", OF)) {
            v.push(if c[1].eq_ignore_ascii_case("ride") { InExtra::NoRide } else { InExtra::NoStride });
            c[2].to_string()
        } else if p.is(r"at the beginning of the main phase, \[stride\] this card on your \(VC\)") {
            v.push(InExtra::StrideSelf);
            String::new()
        } else if about && p.is(r"this unit gets ") {
            let Some((m, given)) = stat_mods(p) else { p.s = start; return None; };
            if !given.is_empty() { p.s = start; return None; }
            v.push(InExtra::Gets(m));
            String::new()
        } else { p.s = at; break; };
        about |= !said.is_empty();
        at = p.s;
        if !p.is(r"(?:, and |, | and )") { break; }
    }
    if !about || v.is_empty() { p.s = start; return None; }
    Some(seq(v.into_iter().map(Step::InExtra).collect()))
}
