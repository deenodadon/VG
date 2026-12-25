//! Rarer things an effect does: the opponent's part of it, choices between two
//! actions, guarding rules, comparisons with the card just handled.
use super::*;
use crate::engine::special::Spot;

/// what an effect did with cards, as it is said about them afterwards
const WAS: &str = r"(?:that (?:was|were) )?(chosen|retired|called|revealed|discarded|bound|returned(?: to (?:your |the )?hand)?|drawn|locked|unlocked|soul-charged?|imprisoned|put (?:in)?to (?:your |the )?(?:hand|soul|drop|bind|damage|deck)|put on (?:the )?(?:deck|bottom of (?:your|the) deck)|put|\[?soul-blast(?:ed)?\]?(?: \d+)?|\[stand\]|\[rest\]|removed)(?: with your cost| (?:with|by|for|due to|as) (?:this|that|the)(?: unit's)? (?:effect|cost|ability|way)(?: of this (?:ability|unit))?| (?:this|that) way)?";

/// the word this effect notes such cards under
pub(super) fn was(c: &str) -> Option<&'static str> {
    let l = c.trim().to_lowercase();
    let l = l.trim_start_matches("that was ").trim_start_matches("that were ");
    if l.contains("cost") { return Some(paid_word(l)); }
    if l.contains("blast") { return Some("blasted"); }
    let w = l.split(' ').next()?;
    Some(match w {
        "chosen" => "last", "retired" => "retired", "called" => "called", "revealed" => "revealed", "discarded" => "discarded", "bound" => "bound", "returned" => "returned",
        "drawn" => "drew", "locked" => "locked", "unlocked" => "unlocked", "imprisoned" => "imprisoned", "[stand]" => "stood",
        "soul-charge" | "soul-charged" => "soul-charged",
        "put" => {
            for (z, k) in [("hand", "to hand"), ("soul", "to soul"), ("drop", "to drop"), ("bind", "to bind"), ("damage", "to damage"), ("deck", "returned")] { if l.contains(&format!("{} ", z)) || l.ends_with(z) { return Some(k); } }
            "put"
        }
        _ => return None,
    })
}

/// "that card", "the unit retired by this effect", "the card discarded for this cost"
pub(super) fn which(p: &mut P) -> Option<&'static str> {
    let at = p.s;
    if let Some(c) = p.m(&format!(r"(?:the|that|those|these) (?:cards?|units?|rear-guards?) ({})", WAS)) { if let Some(w) = was(&c[1]) { return Some(w); } p.s = at; }
    if let Some(c) = p.m(r"(?:the|that|those) (chosen|retired|called|revealed|discarded|bound|returned|soul-charged?|bind)(?: rear-guard| unit| card)?s?\b") { if let Some(w) = was(&c[1]) { return Some(w); } p.s = at; }
    if p.is(r"(?:it|that (?:card|unit|rear-guard)|those (?:cards|units))\b") { return Some("last"); }
    None
}

/// "6 or less", "less than or equal to the number of cards in your damage", "equal to the total grade of the cards bound for this cost"
fn together(p: &mut P) -> Option<(Cmp, Box<Per>)> {
    if let Some(c) = p.m(&format!(r"{} or (less|greater|more)\b", NUM)) { return Some((if c[2].eq_ignore_ascii_case("less") { Cmp::Le } else { Cmp::Ge }, Box::new(Per::just(parse_num(&c[1])? as i64)))); }
    let c = p.m(r"(less than or equal to|equal to or less than|less than|equal to) ")?;
    let w = c[1].to_lowercase();
    let mut per = if p.is(r"the number of ") { amount_of(p)? } else if p.is(r"the (?:original grade|total grade|sum of the grades) of (?:all )?") { Per { what: Counted::Grades(which(p)?), ..Per::just(0) } } else if p.is(r"your vanguard(?:'s(?: grade)?)?\b") { Per { what: Counted::VgGrade(Side::Me), ..Per::just(0) } } else { return None; };
    if !w.contains("equal") { per.plus -= 1; }
    Some((if w.contains("less") { Cmp::Le } else { Cmp::Eq }, Box::new(per)))
}

/// More words behind a kind of card.
pub(super) fn rare_tail(p: &mut P, f: &mut CardFilter) -> bool {
    let at = p.s;
    if persona::tail(p, f) || odd::tail(p, f) || own::tail(p, f) { return true; }
    if p.is(r"\s+(?:that (?:is|are) )?not being attacked\b") { f.not_attacked = true; return true; }
    if p.is(r"\s+in the same row as this (?:unit|card)\b") { f.same_row = true; return true; }
    if p.is(r"\s+(?:that (?:is|are) )?in the same column as ") { if let Some(w) = which(p) { f.like = Some((w, Like::Column)); return true; } p.s = at; }
    if let Some(c) = p.m(r"\s+other than \[(heal|over|critical|draw|front)\](?:(?: and|,|, and| or) \[(heal|over|critical|draw|front)\])?") {
        for w in c[1..].iter().filter(|w| !w.is_empty()) { f.not_triggers.push(match w.to_lowercase().as_str() { "heal" => TriggerType::Heal, "over" => TriggerType::Over, "critical" => TriggerType::Crit, "draw" => TriggerType::Draw, _ => TriggerType::Front }); }
        return true;
    }
    if p.is(r"\s+with the lowest power\b") { f.lowest = Some(true); return true; }
    if p.is(r"\s+with the highest power\b") { f.lowest = Some(false); return true; }
    if p.is(r"\s+with the same card name as your or your opponent's other units?\b") { f.name_on_field = true; return true; }
    if p.is(r"\s+(?:and|with) (?:a )?different card names? from this (?:card|unit)\b") { f.other_name = true; return true; }
    if p.is(r"\s+and without sentinels?\b") { f.not_sentinel = true; return true; }
    if p.is(r"\s+with the same race as your vanguard\b") { f.race_of_vg = true; return true; }
    if p.is(r"\s+and without \[?regalis piece\]?") { f.not_words.push("regalis piece".into()); return true; }
    if let Some(c) = p.m(r"\s+with an? (clan|aichi|kai|ren|chrono|shinemon) icon\b") { f.icon = Some(c[1].to_lowercase()); return true; }
    if p.is(r"\s+that is attacking\b") { f.attacking = true; return true; }
    if let Some(c) = p.m(r"\s+(?:with|and) the (?:\[|<)?(legion|limit-break|dressboost|dangerous skill|wave|brave|ritual|friend|overcharge|magia|revelation|success|darkness|white wings|black wings|explosive growth|revoldress|unisondress|xoverdress|overdress|thunderstrike|engorge|hollow|shadowstitch|rescue)(?:\]|>)? ability\b") { f.words.push(c[1].to_lowercase()); return true; }
    if let Some(c) = p.m(r"\s+without (?:an?|any) (?-i:([A-Z]\w+(?: [A-Z]\w+)*)) markers?\b") { f.no_marker = Some(c[1].to_lowercase()); return true; }
    if p.is(r"\s+with the same (?:card )?names? as (?:(?:a|any of your|another of your) (?:other )?(?:rear-guards?|units?)|one of your units|a unit on your \(VC/RC\))(?: on your \((?:RC|VC/RC)\))?") {
        if p.s.starts_with(" with") { p.s = at; return false; }
        f.name_in = Some(Zone::Field);
        return true;
    }
    if p.is(r"\s+with the same (?:card )?names? as an?(?: face up)? cards? in your damage\b") { f.name_in = Some(Zone::Damage); return true; }
    // the grades of all the chosen cards together
    if p.is(r"\s+(?:with|and) (?:the |a )?(?:(?:total )?sum of their grades being|total grade)\s+") {
        f.total = together(p);
        if f.total.is_none() { p.s = at; }
        return f.total.is_some();
    }
    // grades
    if let Some(c) = p.m(r"\s+(?:with|and|of) (?:a |the )?(same grade as|grade (?:less than or equal to|equal to or less than|equal to|less than)|grade \+(\d) (?:of|than|to)) ") {
        let w = c[1].to_lowercase();
        let less = w.contains("less than");
        let eq = !less || w.contains("equal");
        let plus: i32 = c[2].parse().unwrap_or(0);
        let who = if p.is(r"your opponent's vanguard(?:'s(?: grade)?)?\b") { Some(Side::Opp) } else if p.is(r"your vanguard(?:'s(?: grade)?)?\b") { Some(Side::Me) } else { None };
        let more = |p: &mut P| p.m(r" ?\+(\d)").and_then(|c| c[1].parse::<i32>().ok());
        if let Some(who) = who {
            let mut per = Per { parts: vec![], what: Counted::VgGrade(who), div: 1, plus: plus as i64, max: None };
            if !eq { per.plus -= 1; }
            if let Some(k) = more(p) { per.plus += k as i64; }
            f.grade_by = Some((if less { Cmp::Le } else { Cmp::Eq }, Box::new(per)));
            return true;
        }
        if p.is(r"(?:the )?(?:total grade|sum of the grades) of (?:all )?") {
            if let Some(v) = which(p) { if !less { f.like = Some((v, Like::GradeSum)); return true; }
                f.grade_by = Some((Cmp::Le, Box::new(Per { parts: vec![], what: Counted::Grades(v), div: 1, plus: if eq { 0 } else { -1 }, max: None }))); return true; }
            p.s = at;
            return false;
        }
        if p.is(r"the number of ") {
            if let Some(mut per) = amount_of(p) { if !eq { per.plus -= 1; } f.grade_by = Some((if less { Cmp::Le } else { Cmp::Eq }, Box::new(per))); return true; }
            p.s = at;
            return false;
        }
        if let Some(v) = which(p) {
            p.is(r"'s(?: grade)?\b");
            let k = plus + more(p).unwrap_or(0);
            f.like = Some((v, match (less, eq) { (true, true) if k == 0 => Like::LessEqGrade, (true, false) if k == 0 => Like::LessGrade, (false, _) if k == 0 => Like::Grade, (false, _) => Like::GradePlus(k), _ => { p.s = at; return false; } }));
            return true;
        }
        p.s = at;
        return false;
    }
    if let Some(c) = p.m(r"\s+with (?:the same|(?:an? )?(different)) (?:card )?names? (?:as|from) ") {
        if let Some(v) = which(p) { f.like = Some((v, if c[1].is_empty() { Like::Name } else { Like::OtherName })); return true; }
        p.s = at;
        return false;
    }
    if let Some(c) = p.m(r"\s+with (?:a )?power (less|greater) than (or equal to )?(this unit|it|that unit|the chosen unit)(?:'s (original )?power)?") {
        if c[2].is_empty() { p.s = at; return false; }
        f.power_by = Some((if c[1].eq_ignore_ascii_case("less") { Cmp::Le } else { Cmp::Ge }, if c[3].to_lowercase().starts_with("this") { "self" } else { "last" }, !c[4].is_empty()));
        return true;
    }
    false
}

/// More amounts: "each grade of that card", "each card put into your soul".
pub(super) fn rare_amount(p: &mut P) -> Option<Per> {
    let at = p.s;
    let per = |what| Per { parts: vec![], what, div: 1, plus: 0, max: None };
    if p.is(r"grades? of ") { if let Some(v) = which(p) { return Some(per(Counted::Grades(v))); } p.s = at; }
    if p.is(r"that (?:card|unit)'s grades?\b") { return Some(per(Counted::Grades("last"))); }
    if let Some(c) = p.m(r"grade of (your opponent's|your) vanguard\b") { return Some(per(Counted::VgGrade(whose(&c[1])))); }
    if p.is(r"this unit's critical\b") { return Some(per(Counted::SelfCritical)); }
    if p.is(r"this unit's originaldress\b") { return Some(per(Counted::SelfAttached("dress"))); }
    if let Some(c) = p.m(&format!(r"(?:cards?|units?|rear-guards?) ({})", WAS)) {
        if let Some(v) = was(&c[1]) { if ends(p) || cached(r"(?i)^ (?:until|\+|is|from|gets?)\b").is_match(p.s) { return Some(per(if v == "last" { Counted::Chosen } else { Counted::Moved(v) })); } }
        p.s = at;
    }
    if let Some((f, _)) = filter(p) {
        if let Some(c) = p.m(&format!(r" {}", WAS)) {
            if let Some(v) = was(&c[0]) { if !f.of_place() && ends(p) { return Some(Per { parts: vec![(Side::Me, Zone::Field, f)], ..per(Counted::Moved(v)) }); } }
        }
    }
    p.s = at;
    None
}

/// More conditions about what the effect has done so far.
pub(super) fn rare_conds(p: &mut P) -> Option<Cond> {
    let start = p.s;
    let did = |v: &'static str, n: usize, cmp| Cond::DidCards { verb: Some(v), filter: Default::default(), n, cmp };
    // "you put it into your hand", "you did not call it"
    if let Some(c) = p.m(r"you (did not )?(put|call|called|retired|retire|returned|return|bind|bound|discard|discarded|reveal|revealed|choose|chose|lock|locked|\[?stand\]?|ride|rode|heal|healed|draw|drew|play|played|soul-charged?|imprison|imprisoned)(?: (?:it|them|that (?:card|unit)|those (?:cards|units)|this (?:unit|card)|one|an?(?: card| unit)?|any(?: cards?| units?)?|from among them))?( (?:in)?to (?:your |the |its |their )?(?:hand|soul|drop|damage|bind|deck|\(RC\)))?(?: (?:with|by|due to) this (?:effect|ability)| this way)?") {
        if ends(p) && p.s.trim_start_matches([',', ' ']).len() < p.s.len() {
            let w = c[2].to_lowercase();
            let v = if w == "put" { was(&format!("put{}", c[3].to_lowercase())) } else { verb_word(&w) };
            if let Some(v) = v.filter(|v| *v != "last") {
                let k = did(v, 1, Cmp::Ge);
                return Some(if c[1].is_empty() { k } else { Cond::Not(Box::new(k)) });
            }
        }
        p.s = start;
    }
    if let Some(c) = p.m(r"(?:they|he or she|your opponent) (?:do|does|did)( not)?(?: (?:discard|retire|put|imprison|bind|choose|call|return|\[counter-blast \d+\])(?: (?:it|them|a card|a rear-guard|one|any)(?: (?:from|in)[a-z ]*)?)?)?") {
        if p.s.starts_with(',') { return Some(Cond::Did(c[1].is_empty())); }
        p.s = start;
    }
    if let Some(c) = p.m(r"(?:it|that (?:card|unit)) (?:was|is) (not )?(imprisoned|discarded|returned|retired|bound|called|locked)\b") {
        if ends(p) { let k = did(verb_word(&c[2])?, 1, Cmp::Ge); return Some(if c[1].is_empty() { k } else { Cond::Not(Box::new(k)) }); }
        p.s = start;
    }
    if let Some(c) = p.m(&format!(r"(no|{})( or (?:more|less))? (?:cards?|units?|rear-guards?) (?:was|were) ({})", &NUM[1..NUM.len() - 1], WAS)) {
        if let (true, Some(v)) = (ends(p), was(&c[3])) {
            let n = if c[1].eq_ignore_ascii_case("no") { 0 } else { parse_num(&c[1])? };
            return Some(did(if v == "last" { "chose" } else { v }, n, if n == 0 || c[2].contains("less") { Cmp::Le } else { Cmp::Ge }));
        }
        p.s = start;
    }
    if p.is(r"the boosting unit has ") {
        let text = format!("card with {}", p.s);
        let mut q = P { s: &text };
        if let Some((f, _)) = filter(&mut q) { if ends(&q) && q.s.len() < p.s.len() { p.s = &p.s[p.s.len() - q.s.len()..]; return Some(count(Side::Me, Zone::Field, CardFilter { booster: true, ..f }, Cmp::Ge, 1)); } }
        p.s = start;
    }
    // "the card put into your soul with this effect is grade 1 or greater"
    if let Some(v) = which(p).filter(|v| *v != "last") {
        if let Some(c) = p.m(r" (?:is|was|are) (not )?(?:an? )?") {
            let f = if let Some(g) = p.m(r"grade (\d+)(?: or (greater|less))?\b") { let mut f = CardFilter::default(); grade_words(&mut f, &g[1], &g[2]); Some(f) } else { filter(p).map(|x| x.0) };
            if let Some(f) = f { if ends(p) && !f.of_place() { let mut k = Cond::DidCards { verb: Some(v), filter: f.clone(), n: 1, cmp: Cmp::Ge };
                // revealed by the check that set this off
                if v == "revealed" { k = Cond::Any(vec![k, Cond::All(vec![Cond::EvIs("revealed"), Cond::DidVerb("revealed", false), Cond::EvCard(f)])]); }
                return Some(if c[1].is_empty() { k } else { Cond::Not(Box::new(k)) }); } }
        }
        if let Some(_c) = p.m(r" has ") {
            let text = format!("card with {}", p.s);
            let mut q = P { s: &text };
            if let Some((f, _)) = filter(&mut q) { if ends(&q) && q.s.len() < p.s.len() { p.s = &p.s[p.s.len() - q.s.len()..]; return Some(Cond::DidCards { verb: Some(v), filter: f, n: 1, cmp: Cmp::Ge }); } }
        }
    }
    p.s = start;
    // "all of the chosen units have different card names"
    if let Some(c) = p.m(&format!(r"(?:all (?:of )?)?(?:the |those )?(?:(chosen|revealed|called|returned|retired|discarded|bound|soul-charged?) (?:cards|units|rear-guards)|(?:cards|units|rear-guards) ({})) have (different|the same) (card names?|grades?)(?: (?:from|as) each other)?", WAS)) {
        let v = if c[1].is_empty() { was(&c[2])? } else { was(&c[1])? };
        if ends(p) {
            let per = |d| Per { parts: vec![(Side::Me, Zone::Field, CardFilter { distinct: d, ..Default::default() })], what: Counted::Moved(v), div: 1, plus: 0, max: None };
            let by_name = c[5].to_lowercase().starts_with("card");
            let d = match (c[4].eq_ignore_ascii_case("different"), by_name) { (true, true) => Distinct::Names, (true, false) => Distinct::Grades, (false, true) => Distinct::SameName, _ => Distinct::SameGrade };
            return Some(Cond::Nums { a: per(None), cmp: Versus::Same, b: per(Some(d)) });
        }
        p.s = start;
    }
    if let Some(c) = p.m(&format!(r"there are (?:(no)|{}( or (?:more|less))?) (rear-guards|units) in your opponent's (front|back) row\b", NUM)) {
        let n = if c[1].is_empty() { parse_num(&c[2])? } else { 0 };
        let zone = if c[4].to_lowercase().starts_with('r') { Zone::RC } else { Zone::Field };
        return Some(count(Side::Opp, zone, CardFilter { front: Some(c[5].eq_ignore_ascii_case("front")), ..Default::default() }, if n == 0 || c[3].contains("less") { Cmp::Le } else if c[3].is_empty() { Cmp::Eq } else { Cmp::Ge }, n));
    }
    if p.is(r"it is not the battle phase\b") { return Some(Cond::Not(Box::new(Cond::Phase("battle", true)))); }
    if p.is(r"it is (?:your |the )?battle phase\b") { return Some(Cond::Phase("battle", true)); }
    if p.is(r"you called it during your battle phase\b") { return Some(Cond::All(vec![did("called", 1, Cmp::Ge), Cond::MyTurn, Cond::Phase("battle", true)])); }
    None
}

/// The opponent's part of an effect, said about them: "your opponent chooses a card
/// from their hand, and discards it". It is read as if they were carrying it out.
fn theirs(p: &mut P, fx: &mut Fx) -> Option<Step> {
    const V: &str = r"(choose|discard|retire|bind|put|return|call|lock|reveal|move|turn|imprison|look|search|shuffle|draw|heal|ride|unlock|exchange|counter-charge|soul-charge|\[stand\]|\[rest\]|\[counter-blast \d+\])(?:es|s)?";
    let start = p.s;
    let c = p.m(&format!(r"(your opponent |he or she |they )?(may )?({})\b ?", V)).or_else(|| p.m(&format!(r"(your opponent |he or she |they )(may )?({})", V)))?;
    let third = c[3].to_lowercase().ends_with('s');
    if c[1].is_empty() && !(fx.opp && third) || c[4].starts_with('[') && c[1].is_empty() || c[1].to_lowercase().starts_with(['h', 't']) && !fx.opp { p.s = start; return None; }
    let rest = p.s;
    let mine = |s: &str| {
        let s = sub(s, r"(?i)\b(?:in|into) your prison\b", "into THE PRISON");
        let s = sub(&s, r"(?i)\byour opponent's\b", "THE OTHERS");
        let s = sub(&s, r"(?i)\byour\b", "your opponent's");
        let s = sub(&s, r"(?i)\btheir( (?:own )?(?:hand|drop|soul|deck|damage|bind|g zone|order zone|ride deck|rear-guards?|vanguards?|units?|open|front|back|other|\((?:RC|GC|VC|VC/RC)\)|grade \d|\[(?:rest|stand)\]|face|locked|cards?\b (?:in|on|from)))", "your$1");
        let s = sub(&s, r"your own ", "your ");
        sub(&sub(&s, "THE OTHERS", "your"), "THE PRISON", "your prison")
    };
    let b = rest.as_bytes();
    let (mut q, mut stops) = (false, vec![rest.len()]);
    for i in 0..rest.len() {
        if b[i] == b'"' { q = !q; }
        if !q && rest.is_char_boundary(i) && (b[i] == b',' || rest[i..].starts_with(" and ") || b[i] == b'.') { stops.push(i); }
    }
    stops.sort_unstable();
    stops.dedup();
    let word = c[4].to_lowercase();
    if word.starts_with("[counter") {
        p.s = rest;
        fx.opp = true;
        let cost = parse_cost_str(word.trim_matches(['[', ']']))?;
        return Some(Step::Opp(vec![Step::Pay(cost, String::new(), vec![])]));
    }
    for &e in stops.iter().rev() {
        let text = format!("{} {}", word, mine(&rest[..e]).trim());
        let mut q = P { s: text.trim() };
        let mut f2 = fx.clone();
        f2.opp = false;
        if let Some(s) = step(&mut q, &mut f2) {
            if q.done() {
                p.s = &rest[e..];
                fx.chosen = f2.chosen;
                fx.opp = true;
                return Some(Step::Opp(if c[2].is_empty() { vec![s] } else { vec![Step::May(text.clone(), vec![s])] }));
            }
        }
    }
    p.s = start;
    None
}

/// "on the top of the deck or into your soul": two places a card may go
fn two_places(p: &mut P) -> Option<[Dest; 2]> {
    let at = p.s;
    if p.is(r"\s*on (?:the )?(?:top or (?:the )?bottom of (?:your|the|their|its owner's) deck|bottom or (?:the )?top of (?:your|the) deck|top of (?:your|the) deck or (?:on )?(?:the )?bottom(?: of (?:your|the) deck)?)(?: in any order)?") { return Some([Dest::DeckTop, Dest::DeckBottom]); }
    let a = dest(p);
    if let Some(a) = a {
        if p.is(r" or ") {
            if p.is(r"discard (?:it|them)") { return Some([a, Dest::Drop]); }
            let text = format!(" {}", p.s);
            let mut q = P { s: &text };
            if let Some(b) = dest(&mut q) { if b != a { p.s = &p.s[p.s.len() - q.s.len()..]; return Some([a, b]); } }
        }
    }
    p.s = at;
    None
}

pub(super) fn seq(v: Vec<Step>) -> Step { Step::If(vec![], v) }

/// "until end of turn," in front, or the same words behind.
pub(super) fn late(p: &mut P) -> Option<Duration> { let at = p.s; p.is(r"\s+"); let d = duration(p); if d.is_none() { p.s = at; } d }

/// "your opponent cannot call sentinels from hand to (GC) for the battle that unit attacked"
fn bans(p: &mut P, fx: &mut Fx) -> Option<Step> {
    let start = p.s;
    let mut of = None;
    let mut dur = None;
    let battle = |p: &mut P, fx: &Fx| -> Option<Target> {
        let at = p.s;
        let c = p.m(r"(?:for|during) the battles? (?:that |in which |where )?(this unit|it|that unit|that rear-guard|the chosen unit|your vanguard) (?:attacked|attacks)(?: (?:during )?(?:this|that) turn)?")?;
        if cached(r"(?i)^ (?:an?|your)\b").is_match(p.s) { p.s = at; return None; }
        Some(match c[1].to_lowercase().as_str() { "this unit" => Target::This, "your vanguard" => Target::Group { who: Side::Me, zone: Zone::VC, filter: Default::default() }, _ => it_target(fx) })
    };
    loop {
        if let Some(d) = duration(p) { dur = Some(d); p.is(r",?\s*(?:and )?"); continue; }
        if let Some(t) = battle(p, fx) { of = Some(t); p.is(r",?\s*"); continue; }
        break;
    }
    let what = if let Some(c) = p.m(&format!(r"(?:when|while|if) your opponent (?:would )?calls? (?:cards?|units?|(?:a )?guardians?)( from (?:their )?hand)?(?: to \(GC\))?( from (?:their )?hand)?(?: to \(GC\))?( (?:for|during) the battles? (?:that )?(?:this unit|that unit|it) (?:attacks|attacked)(?: (?:during )?(?:this|that) turn)?)?,? (?:they |he or she )?must (?:call )?{} or more(?: cards| units)?(?: at the same time)?", NUM)) {
        if c[1].is_empty() && c[2].is_empty() { p.s = start; return None; }
        if !c[3].is_empty() { of = Some(if c[3].to_lowercase().contains("this unit") { Target::This } else { it_target(fx) }); }
        vec![Ban::AtLeast(parse_num(&c[4])?)]
    } else if p.is(r"your opponent cannot ") {
        let mut v = Vec::new();
        loop {
            if p.is(r"(?:play blitz orders?|call or play blitz orders?)(?: cards?)?(?: from (?:their )?hand)?\b") { v.push(Ban::Blitz); }
            else if p.is(r"intercept\b") { v.push(Ban::Intercept); }
            else if p.is(r"call (?:or play )?") {
                loop {
                    if p.is(r"sentinels?(?: units?| cards?)?\b") { v.push(Ban::Sentinel); }
                    else if p.is(r"normal units?\b") { v.push(Ban::Normal); }
                    else if p.is(r"trigger units?\b") { v.push(Ban::Trigger); }
                    else if let Some(c) = p.m(r"grade (\d+)(?: or (greater|less))? (?:cards|units)\b") { let n = c[1].parse().ok()?; v.push(match c[2].to_lowercase().as_str() { "greater" => Ban::Grades(n, 99), "less" => Ban::Grades(0, n), _ => Ban::Grades(n, n) }); }
                    else {
                        let at = p.s;
                        // the grade may come before or after "from their hand"
                        if p.is(r"(?:cards?|units?)?(?: from (?:their )?hand)?(?: to \(GC\))? ?with the same grade as ") { match which(p) { Some(w) => v.push(Ban::GradeLike(w)), None => { p.s = start; return None; } } }
                        else if p.is(r"(?:cards?|units?)(?: from (?:their )?hand| to \(GC\))") { p.s = &at[at.find(' ')?..]; v.push(Ban::All); }
                        else { p.s = start; return None; }
                    }
                    if p.is(r" (?:nor|or|and) ") && !cached(r"(?i)^(?:intercept|play)\b").is_match(p.s) { continue; }
                    break;
                }
                p.is(r"(?: from (?:their )?hand)?(?: to \(GC\))?(?: from (?:their )?hand)?");
            } else { p.s = start; return None; }
            if p.is(r",? (?:nor|or|and cannot|or cannot) ") { continue; }
            if cached(r"(?i)^(?:intercept|play)\b").is_match(p.s) { continue; }
            break;
        }
        v
    } else { p.s = start; return None; };
    loop {
        if let Some(d) = late(p) { dur = Some(d); continue; }
        let at = p.s;
        p.is(r"\s+");
        if p.is(r"(?:for|during) that battle\b") { dur = Some(Duration::Battle); continue; }
        if let Some(t) = battle(p, fx) { of = Some(t); continue; }
        p.s = at;
        break;
    }
    if !(ends(p) || p.done()) { p.s = start; return None; }
    let dur = dur.or(fx.dur).unwrap_or(if of.is_some() { Duration::Turn } else { Duration::Battle });
    let mut v: Vec<Step> = what.into_iter().map(|w| Step::Ban { what: w, dur, of: of.clone() }).collect();
    Some(if v.len() == 1 { v.remove(0) } else { seq(v) })
}

/// An order that becomes a unit: "call this card to (RC) as a Power 13000/Shield 5000/Critical 1 normal unit"
pub(super) const AS_UNIT: &str = r#"call this card(?: to \(RC\))? as an? Power ?(\d+)(?: ?/ ?Shield ?(\d+))? ?/ ?Critical ?(\d) normal unit(?: with "(boost|intercept)")?(?: to an open \(RC\))?"#;

pub(super) fn rare_steps(p: &mut P, fx: &mut Fx) -> Option<Step> {
    let start = p.s;
    if let Some(s) = persona::step(p, fx) { return Some(s); }
    if let Some(s) = odd::step(p, fx) { return Some(s); }
    if let Some(s) = own::step(p, fx) { return Some(s); }
    if let Some(s) = theirs(p, fx) { return Some(s); }
    if let Some(s) = bans(p, fx) { return Some(s); }
    if p.is(r"you win the game\b|you win the fight\b") { return Some(Step::Win); }
    if p.is(r"operate it\b") { return Some(Step::Do(it_target(fx), Act::Perform("operated"))); }
    if p.is(r"sing it\b") { return Some(Step::Do(it_target(fx), Act::Perform("sung"))); }
    // the numbers are read with the card's rules
    if let Some(c) = p.m(AS_UNIT) { return Some(Step::Do(Target::This, Act::Call(CallSpot { spot: Spot { open: c[0].to_lowercase().contains("open"), ..Default::default() }, ..Default::default() }))); }
    if let Some(c) = p.m(&format!(r"(?:you )?draw up to {} cards?\b", NUM)) { return Some(up_to(parse_num(&c[1])?, "Draw", Step::Draw)); }
    if p.is(r"(?:you )?draw (?:cards equal to|as many cards as) ") {
        p.is(r"the number of ");
        let per = amount_of(p)?;
        return Some(seq(vec![Step::Amount(per), Step::Draw(SAME)]));
    }
    if p.is(r"(?:you and your opponent(?: each)?|both players|all fighters|each player) (?:draws?) a card\b") { return Some(seq(vec![Step::Draw(1), Step::OppDraw(1)])); }
    if p.is(r"each (?:player|fighter) may draw a card\b") { return Some(seq(vec![Step::May("draw a card".into(), vec![Step::Draw(1)]), Step::Opp(vec![Step::May("draw a card".into(), vec![Step::Draw(1)])])])); }
    if p.is(r"you and your opponent counter-charge 1\b") { return Some(seq(vec![Step::CounterCharge(1), Step::Opp(vec![Step::CounterCharge(1)])])); }
    if let Some(c) = p.m(&format!(r"(?:you )?(?:get|acquire) {} imaginary gifts? ?:? ?(force|accel|protect)?\b", NUM)) {
        let kind = match c[2].to_lowercase().as_str() { "force" => Some(GiftType::Force), "accel" => Some(GiftType::Accel), "protect" => Some(GiftType::Protect), _ => None };
        let at = p.s;
        let spot = if p.is(r",? and put (?:that marker|it) on (?:your \(VC\)|the circle your vanguard is on)") { Some(Target::Group { who: Side::Me, zone: Zone::VC, filter: Default::default() }) }
            else if p.is(r",? and put (?:that marker|it) on the (?:\(RC\)|circle) (?:that unit|it) is on") { Some(it_target(fx)) }
            else if p.is(r",? and put (?:that marker|it) on the (?:\(RC\)|circle) this unit is on") { Some(Target::This) }
            else { None };
        if cached(r"(?i)^,? and put (?:that marker|it) on\b").is_match(p.s) { p.s = start; return None; }
        if spot.is_some() && kind != Some(GiftType::Force) { p.s = at; }
        let n = parse_num(&c[1])?;
        return Some(seq((0..n).map(|_| Step::Gift { kind, on: spot.clone() }).collect()));
    }
    // places a card may go, one of two
    if let Some(c) = p.m(r"(?:put|return) (each of )?(the rest|the remaining cards)\b") {
        if let Some(to) = two_places(p) {
            if !c[1].is_empty() { return Some(Step::Sort { rest: true, to: to.to_vec() }); }
            let name = |d: Dest| match d { Dest::DeckTop => "Top of the deck", Dest::DeckBottom => "Bottom of the deck", Dest::Soul => "Into the soul", Dest::Drop => "Drop zone", _ => "Into your hand" };
            return Some(Step::OneOf(to.iter().map(|d| (name(*d).to_string(), vec![Step::RestOfLooked(*d)])).collect()));
        }
        if !c[1].is_empty() { if let Some(d) = dest(p) { return Some(Step::RestOfLooked(d)); } }
        p.s = start;
    }
    if p.is(r"shuffle the rest(?: of the cards)?,? and put them on the bottom of your deck\b") { return Some(Step::RestOfLooked(Dest::DeckBottom)); }
    if p.is(r"bind the rest(?: face up)?\b") { return Some(Step::RestOfLooked(Dest::Bind)); }
    if let Some(_c) = p.m(&format!(r"(?:put|return) (?:each of )?{}\b", IT)) {
        if let Some(to) = two_places(p) { return Some(seq(vec![Step::Take(it_target(fx)), Step::Sort { rest: false, to: to.to_vec() }])); }
        p.s = start;
    }
    if p.is(&format!(r"bind {} face down\b", IT)) { return Some(Step::Do(it_target(fx), Act::To(Dest::BindDown))); }
    if p.is(&format!(r"(?:exchange|swap) (?:its |their |the )?positions? (?:with this unit|of {i} and this unit)|(?:exchange|swap) this unit's position with (?:{i})|(?:exchange|swap) (?:that unit|{i})(?:'s)? positions? with this unit", i = IT)) {
        return Some(seq(vec![Step::Take(it_target(fx)), Step::Do(Target::ChosenAndThis, Act::Swap)]));
    }
    // from among the cards looked at, or the ones handled before
    if let Some(c) = p.m(&format!(r"(choose|put|call|return|reveal|discard|bind|play) (up to )?(?:(any number of|all(?: of)?)|{})(?: of)?\b", NUM)) {
        let n = if c[3].is_empty() { parse_num(&c[4])? } else { 99 };
        let least = if c[2].is_empty() && !c[3].to_lowercase().starts_with("any") { n } else { 0 };
        let w = c[1].to_lowercase();
        let at = p.s;
        let mut from: Option<(&'static str, CardFilter)> = None;
        if let Some(c) = p.m(r" the (discarded|retired|returned|revealed|chosen|bound|called) (?:cards|units)\b|(?: of)? (?:them|those (?:retired |discarded |revealed )?cards|the revealed cards)\b") {
            let v = if c[1].is_empty() { "looked" } else { was(&c[1])? };
            from = Some((if v == "revealed" { "looked" } else { v }, Default::default()));
        } else if p.is(r" from among (?:them|those cards|the revealed cards)\b") && c[3].is_empty() { from = Some(("looked", Default::default()));
        } else if p.is(r" ") {
            if let Some((f, _)) = filter(p) {
                if p.is(r"\s+(?:from )?among (?:them|it|those cards)\b") { from = Some(("looked", f)); }
                else if w == "put" || w == "call" || w == "return" {
                    // "put any number of cards into your soul from among them"
                    let here = p.s;
                    let act = if w == "call" { call_dest(p).map(Act::Call) } else { dest(p).map(Act::To) };
                    if let (Some(a), true) = (act, p.is(r"\s+from among (?:them|it|those cards)\b")) { fx.chosen = true; return Some(seq(vec![Step::FromMoved { verb: "looked", filter: f, min: least, max: n }, Step::Do(Target::Chosen, a)])); }
                    p.s = here;
                }
            } else { p.s = at; }
        }
        if let Some((verb, filter)) = from {
            let pick = Step::FromMoved { verb, filter, min: least, max: n };
            let act = match w.as_str() {
                "choose" => { fx.chosen = true; return Some(pick); }
                "reveal" => Some(Act::To(Dest::Reveal)), "discard" => Some(Act::To(Dest::Drop)), "play" => Some(Act::PlayOrder),
                "bind" => { let down = p.is(r"\s+face down"); p.is(r"\s+face up"); Some(Act::To(if down { Dest::BindDown } else { Dest::Bind })) }
                "call" => call_dest(p).map(Act::Call),
                _ if p.is(r"\s+to (?:your |the )?deck\b") => Some(Act::ShuffleIn),
                _ => dest(p).map(Act::To),
            };
            if let Some(a) = act { fx.chosen = true; return Some(seq(vec![pick, Step::Do(Target::Chosen, a)])); }
        }
        p.s = start;
    }
    // units of either player
    if let Some(c) = p.m(&format!(r"(choose|retire|bind|return|lock|\[?stand\]?|\[?rest\]?|put) (up to )?(?:(any number of|all(?: of)?|the same number of)|{})(?: of)? (any (?:player|fighter)s?'s?|your or your opponent's|your and your opponent's|(?:the )?)? ?(other )?", NUM)) {
        let w = c[1].to_lowercase().trim_matches(['[', ']']).to_string();
        let same = c[3].to_lowercase().starts_with("the same");
        let n = if same { SAME } else if c[3].is_empty() { parse_num(&c[4])? } else { 99 };
        let least = if c[2].is_empty() && !c[3].to_lowercase().starts_with("any") { n } else { 0 };
        let both = !matches!(c[5].trim().to_lowercase().as_str(), "" | "the");
        if let Some((mut f, h)) = filter(p) {
            f.other = f.other || !c[6].is_empty();
            let fighters = p.is(r" of (?:all|both) fighters\b|(?: on)? any player's \(RC\)|(?: on) any player's \(RC\)");
            if p.is(r" in each fighter's (?:front|back) row\b") { f.front = Some(p.s.is_empty() || start.to_lowercase().contains("fighter's front")); } else if !both && !fighters && !p.is(r" on any player's \(RC\)") { p.s = start; }
            if p.s != start {
                if let Some(z) = field_zone(if start.to_lowercase().contains("(rc)") && h != Head::Van { Head::Rear } else { h }) {
                    let act = match w.as_str() { "choose" => None, "retire" => Some(Act::Retire), "bind" => Some(Act::To(Dest::Bind)), "lock" => Some(Act::Lock { omega: false }), "stand" => Some(Act::Stand), "rest" => Some(Act::Rest), _ => match dest(p) { Some(d) => Some(Act::To(d)), None => { p.s = start; return None; } } };
                    let per = if same { Some(as_many_as(p).or_else(|| { p.s = start; None })?) } else { None };
                    fx.chosen = true;
                    let mut v: Vec<Step> = per.map(Step::Amount).into_iter().collect();
                    v.push(Step::ChooseFrom { from: vec![(Side::Me, z), (Side::Opp, z)], filter: f, min: least, max: n, add: false });
                    v.extend(act.map(|a| Step::Do(Target::Chosen, a)));
                    return Some(if v.len() == 1 { v.remove(0) } else { seq(v) });
                }
            }
        }
        p.s = start;
    }
    // "three of your units get Power+5000", "this unit and one of your vanguards get ..."
    if let Some(c) = p.m(&format!(r"(this unit and )?{} (?:of )?(your opponent's |your )?(other )?", NUM)) {
        if let Some((mut f, h)) = filter(p) {
            f.other = f.other || !c[4].is_empty();
            if cached(r"(?i)^\s+(?:gets?|cannot|can)\b").is_match(p.s) && !(c[3].is_empty() && f.front.is_none()) {
                let had = fx.clone();
                fx.chosen = true;
                let text = format!("{}{}", if c[1].is_empty() { "it" } else { "that unit and this unit" }, p.s);
                let mut q = P { s: &text };
                let n = parse_num(&c[2])?;
                if let Some(s) = step(&mut q, fx) {
                    p.s = &p.s[p.s.len() - q.s.len()..];
                    return Some(seq(vec![Step::Choose { who: whose(&c[3]), zone: field_zone(h)?, filter: f, min: n, max: n }, s]));
                }
                *fx = had;
            }
        }
        p.s = start;
    }
    // the other unit's numbers
    {
        let d = { let at = p.s; let d = duration(p); if d.is_some() { p.is(r",\s*"); } else { p.s = at; } d };
        if let Some(c) = p.m(r"increase or decrease (this unit's|its|that unit's|their) (power|critical|shield)(?: and (power|critical|shield))? to match (this|that|that chosen|the chosen) unit(?:'s)?(?: (?:power|critical|shield)(?: and (?:power|critical|shield))?)?") {
            let me = |s: &str| s.to_lowercase().starts_with("this");
            if me(&c[1]) != me(&c[4]) {
                let w = |s: &str| match s.to_lowercase().as_str() { "power" => "power", "critical" => "critical", _ => "shield" };
                let mut what = vec![w(&c[2])];
                if !c[3].is_empty() { what.push(w(&c[3])); }
                let t = |x: bool| if x { Target::This } else { it_target(fx) };
                if let Some(dur) = late(p).or(d).or(fx.dur) { return Some(Step::Match { to: t(me(&c[1])), of: t(me(&c[4])), what, dur }); }
            }
        }
        if let Some(c) = p.m(r"(?:increase or decrease )?(its|this unit's|that unit's|their) (original )?(critical and drive|critical|drive) (?:to|becomes?) (\d|one|two)\b") {
            let t = if c[1].to_lowercase().starts_with("this") { Target::This } else { it_target(fx) };
            let n = parse_num(&c[4]).or(c[4].parse().ok())? as i32;
            if let Some(dur) = late(p).or(d).or(fx.dur) {
                let w = c[3].to_lowercase();
                if !c[2].is_empty() { if w != "critical" { p.s = start; return None; } return Some(Step::Do(t, Act::Stats { mods: StatMods { base_critical: Some(n), ..Default::default() }, dur, per: None, grant: vec![] })); }
                return Some(Step::SetTo { to: t, critical: w.starts_with("critical").then_some(n), drive: w.ends_with("drive").then_some(n), dur });
            }
        }
        // "this unit gets the original Power of that card"
        if let Some(t) = subject(p, fx) {
            if let Some(c) = p.m(r" gets? the (original )?power of ") {
                if let Some(v) = which(p) { if let Some(dur) = late(p).or(d).or(fx.dur) { return Some(Step::AddPower { to: t, of: if v == "last" { it_target(fx) } else { Target::Moved(v) }, original: !c[1].is_empty(), dur }); } }
            }
        }
        p.s = start;
    }
    if p.is(r"swap a unit card from your hand with (?:a card (?:in|from) your damage|it)\b") && start.to_lowercase().contains("damage") { return Some(Step::SwapZones(CardFilter { kind: Some(Kind::Unit), ..Default::default() }, Zone::Damage)); }
    if p.is(r"choose a column\b") { fx.column = true; return Some(Step::Column); }
    if let Some(c) = p.m(&format!(r"heal {} cards? from your damage\b", NUM)) { let n = parse_num(&c[1])?; fx.chosen = true; return Some(seq(vec![Step::Choose { who: Side::Me, zone: Zone::Damage, filter: Default::default(), min: n, max: n }, Step::Do(Target::Chosen, Act::Heal)])); }
    // what is done to the top of the other deck
    if let Some(c) = p.m(&format!(r"put (?:the top card|(?:the )?(?:top )?{} cards?(?: from the top)?) of your opponent's deck into the(?:ir)? drop\b", NUM)) { fx.chosen = true; return Some(Step::Opp(vec![Step::Mill(if c[1].is_empty() { 1 } else { parse_num(&c[1])? })])); }
    if let Some(c) = p.m(&format!(r"ride (up to )?{} ", NUM)) {
        let n = parse_num(&c[2])?;
        if let Some((mut f, _)) = filter(p) {
            if let Some(z) = p.m(&format!(r"\s+from (?:your )?{}(?: as \[?(stand|rest)\]?)?", ZW)) {
                f.kind = f.kind.or(Some(Kind::Unit));
                fx.chosen = true;
                return Some(seq(vec![Step::Choose { who: Side::Me, zone: zone_word(&z[1])?, filter: f, min: if c[1].is_empty() { n } else { 0 }, max: n }, Step::Do(Target::Chosen, Act::Ride { rest: z[2].eq_ignore_ascii_case("rest") })]));
            }
        }
        p.s = start;
    }
    if p.is(&format!(r"put {} on ", IT)) {
        let c = p.m(r"(?:an?|your|the) (open )?\(RC\) (?:face down )?as (?:a )?locked cards?\b").or_else(|| p.m(r"\(RC\) (?:face down )?as (?:a )?locked cards?\b").map(|_| vec![String::new(); 2]));
        if let Some(c) = c { return Some(Step::Do(it_target(fx), Act::PutLocked(CallSpot { spot: Spot { open: !c[1].is_empty(), ..Default::default() }, ..Default::default() }))); }
        p.s = start;
    }
    more_ways(p, fx)
}
