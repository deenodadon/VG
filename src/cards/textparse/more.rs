//! Wordings beyond the everyday ones: counted amounts, card groups with
//! different names, tokens, markers, locks, attached cards, statuses.
use super::*;

const VERB: &str = r"(drew|draw|revealed|reveal|retired|retire|called|call|discarded|discard|bound|bind|returned|return|put|chose|choose|imprisoned|imprison|locked|lock|unlocked|unlock|rode|ride|stood|\[stand\]|healed|heal|soul-charged?|armed|arm|played|play)";

pub(super) fn verb_word(s: &str) -> Option<&'static str> {
    let l = s.to_lowercase();
    if let Some(v) = verb(&l) { return Some(v); }
    Some(match l.as_str() {
        "put" => "put", "chose" | "choose" => "chose", "imprisoned" | "imprison" => "imprisoned", "locked" | "lock" => "locked",
        "unlocked" | "unlock" => "unlocked", "rode" | "ride" => "rode", "stood" | "[stand]" => "stood", "healed" | "heal" => "healed",
        "soul-charged" | "soul-charge" => "soul-charged", "armed" | "arm" => "armed", "played" | "play" => "played", _ => return None,
    })
}

fn plain_per(what: Counted) -> Per { Per { parts: vec![], what, div: 1, plus: 0, max: None } }
pub(super) fn ends(p: &P) -> bool { cached(r"(?i)^\s*(?:,|\.|!|$|and\b)").is_match(p.s) }

fn compare(p: &mut P) -> Option<(i64, Cmp)> {
    let c = p.m(&format!(r"\s+(?:is|are|was|were) (?:at )?{}(?: or (more|less|greater|higher))?\b", NUM))?;
    Some((parse_num(&c[1])? as i64, match c[2].to_lowercase().as_str() { "less" => Cmp::Le, "" => Cmp::Eq, _ => Cmp::Ge }))
}

pub(super) fn more_conds(p: &mut P) -> Option<Cond> {
    let start = p.s;
    // "you retired two or more units with this effect", "you put a grade 3 into your hand"
    if let Some(c) = p.m(&format!(r"you (did not |have )?{} ", VERB)) {
        let not = c[1].to_lowercase().starts_with("did");
        if let Some(v) = verb_word(&c[2]) {
            let c = p.m(&format!(r"{}( or (?:more|less))? ", NUM));
            let (n, cmp, named) = match &c {
                Some(c) => (parse_num(&c[1])?, if c[2].is_empty() && parse_num(&c[1])? > 1 { Cmp::Eq } else if c[2].to_lowercase().contains("less") { Cmp::Le } else { Cmp::Ge }, true),
                None => (1, Cmp::Ge, p.is(r"any (?:of )?")),
            };
            if named || p.s.starts_with('"') {
                let _ = p.is(r"of your opponent's ") || p.is(r"of your ");
                if let Some((mut f, h)) = filter(p) {
                    if h == Head::Van { p.s = start; return None; }
                    if v == "called" && f.kind.is_some() { f.kind = Some(Kind::Unit); }
                    let place = p.m(r" (into|to|from|on|in) (?:your |the )?(hand|soul|drop|bind|deck|\((?:RC|GC)\)|damage|order zone|ride deck)");
                    let this_turn = p.is(r" (?:this|that) turn\b");
                    let paid = !this_turn && p.is(r" for (?:this|the) cost\b");
                    if !this_turn && !paid { p.is(r" (?:with|by|for|due to|in|as) (?:this|that|the) (?:effect|cost|ability|way)(?: of this ability)?"); }
                    let v = if paid { paid_word(v) } else { v };
                    if ends(p) && !((paid || v == "retired") && f.of_place()) {
                        // calls to (RC) are not guards, and an intercept is no call
                        let (mut from, mut to): (Vec<&'static str>, Vec<&'static str>) = (vec![], if h == Head::Rear { vec!["RC"] } else { vec!["RC", "GC"] });
                        if let Some(z) = &place { match (z[1].to_lowercase().as_str(), z[2].to_uppercase().as_str()) { (_, "(RC)") => to = vec!["RC"], (_, "(GC)") => to = vec!["GC"], ("from", _) => from = vec![zone_word(&z[2])?.key()], _ => {} } }
                        let k = match (this_turn, v) {
                            (true, "called") if place.is_some() || h == Head::Rear => Cond::Past { q: PastQuery { what: "put", who: Some(Side::Me), filter: f, from, not_from: Some("RC"), to, ..Default::default() }, cmp, n },
                            (true, "revealed") => Cond::Past { q: PastQuery { what: "revealed", who: Some(Side::Me), filter: f, from, ..Default::default() }, cmp, n },
                            // read further down, from the rides of this turn
                            (true, "rode") => { p.s = start; return None; }
                            (true, _) => Cond::TurnCards { verb: v, filter: f, n, cmp },
                            _ => Cond::DidCards { verb: Some(v), filter: f, n, cmp },
                        };
                        return Some(if not { Cond::Not(Box::new(k)) } else { k });
                    }
                }
            }
        }
        p.s = start;
    }
    if let Some(c) = p.m(&format!(r"{} or more (?:cards|units) were {}(?: (?:with|by|for|due to) (?:this|that|the) (effect|cost|ability))?", NUM, VERB)) {
        if ends(p) { return Some(Cond::DidCards { verb: if c[3].eq_ignore_ascii_case("cost") { Some(paid_word(&c[2])) } else { verb_word(&c[2]) }, filter: Default::default(), n: parse_num(&c[1])?, cmp: Cmp::Ge }); }
        p.s = start;
    }
    if let Some(c) = p.m(&format!(r"(?:it|that card|that unit|the card|the unit|the (?:revealed|discarded|called|chosen|retired|bound) (?:card|unit)|(?:any of )?those cards|the (?:revealed|discarded|called|chosen|retired|bound) cards) (?:is|was|are|were) (not )?")) {
        p.is(r"an? ");
        let k = if let Some(g) = p.m(r"grade (\d+)(?: or (greater|less))?\b") {
            let mut f = CardFilter::default();
            grade_words(&mut f, &g[1], &g[2]);
            if cached(r"^ [a-z<\[]").is_match(p.s) && !ends(p) { let (f2, _) = { p.is(" "); filter(p)? }; f = CardFilter { grade_min: f.grade_min, grade_max: f.grade_max, ..f2 }; }
            Some(f)
        } else if p.is(r"\[rest\]") { Some(CardFilter { rest: Some(true), ..Default::default() })
        } else if p.is(r"\[stand\]") { Some(CardFilter { rest: Some(false), ..Default::default() })
        } else { filter(p).map(|x| x.0) };
        if let Some(f) = k { if ends(p) || p.is(r" or (?:greater|less)\b") { let k = Cond::Picked(f); return Some(if c[1].is_empty() { k } else { Cond::Not(Box::new(k)) }); } }
        p.s = start;
    }
    if let Some(c) = p.m(r#"you are (not )?in (?:your )?["\[]?(final rush|final burst|dark states?|burst|rush)["\]]?"#) { let k = Cond::Status(c[2].to_lowercase()); return Some(if c[1].is_empty() { k } else { Cond::Not(Box::new(k)) }); }
    if let Some(c) = p.m(r#"(?:your World is|the World is|you are in) "?(abyssal dark night|dark night)"?(?: or "?(abyssal dark night|dark night)"?)?"#) {
        let w = |s: &str| if s.is_empty() { None } else if s.to_lowercase().starts_with("abyssal") { Some("abyssal dark night") } else { Some("dark night") };
        return Some(Cond::World(w(&c[1]).into_iter().chain(w(&c[2])).collect()));
    }
    if p.is(r"you (?:searched|looked at) (?:the|your) deck") && ends(p) { return Some(Cond::All(vec![])); }
    if let Some(c) = p.m(r"this (?:unit|card) was placed(?: from (?:your )?(hand|drop|soul|deck|bind|ride deck|g zone)| by (your vanguard's|your card's|a card's|the) (?:ability|effect)(?: of your card)?)?( this turn)?") {
        if ends(p) && c[0].len() > 21 { return Some(Cond::SelfPlaced { from: zone_word(&c[1]), by: match c[2].to_lowercase().as_str() { "" => 0, "your vanguard's" => 2, _ => 1 } }); }
        p.s = start;
    }
    if p.is(r"(?:this unit|it) is on an additional \(RC\)") { return Some(Cond::OnExtra); }
    if let Some(c) = p.m(r#"(?:this unit|it) is on (?:a|your|an) (?:\((?:RC|VC|VC/RC)\)|circle) with(out)? (?:an? |any )?(?:"?)(?-i:([A-Za-z]+(?: [A-Z]\w+)*))"? markers?"#) {
        let m = c[2].to_lowercase();
        let m = Some(match m.strip_prefix("your ").unwrap_or(&m) { "a" | "an" | "any" => "*".to_string(), x => x.to_string() });
        return Some(Cond::SelfMatches(if c[1].is_empty() { CardFilter { marker: m, ..Default::default() } } else { CardFilter { no_marker: m, ..Default::default() } }));
    }
    if let Some(c) = p.m(r"(your opponent's|any player's|any players'|your|a) (front row |back row )?(rear-guards?|units?|cards?|vanguard) (?:was|were) (retired|bound|locked|put on the bottom of (?:their|the|your) deck)(?: or (retired|bound|locked))?(?: (?:by|due to) (?:your cards?(?:'s?)?|the) (?:effects?|abilit(?:y|ies))(?: of your cards?)?)? (this turn|this battle|that battle|during this turn)") {
        let who = match c[1].to_lowercase().as_str() { "your opponent's" => Some(Side::Opp), "your" => Some(Side::Me), _ => None };
        if !c[2].is_empty() { p.s = start; return None; }
        let rears = if c[3].to_lowercase().starts_with("rear") { vec!["RC"] } else { vec![] };
        let (battle, by) = (c[6].to_lowercase().contains("battle"), if c[0].to_lowercase().contains("your card") { PastBy::Mine } else { PastBy::Any });
        let mut v = Vec::new();
        for w in [&c[4], &c[5]] {
            if w.is_empty() { continue; }
            let (what, from, to) = match w.to_lowercase().as_str() { "retired" => ("retired", vec![], vec![]), "bound" => ("put", rears.clone(), vec!["bind"]), "locked" => ("locked", vec![], vec![]), _ => ("put under", rears.clone(), vec!["deck"]) };
            v.push(Cond::Past { q: PastQuery { what, who, from, to, by: by.clone(), battle, ..Default::default() }, cmp: Cmp::Ge, n: 1 });
        }
        return Some(if v.len() == 1 { v.remove(0) } else { Cond::Any(v) });
    }
    if p.is(r"you (?:have )?\[?(?:d-)?legion(?:ed)?\]? (?:this|that) turn") { return Some(Cond::Past { q: PastQuery { what: "legion", who: Some(Side::Me), ..Default::default() }, cmp: Cmp::Ge, n: 1 }); }
    if let Some(c) = p.m(r"(?:your and your opponent's vanguards? (?:are|is)|both fighters' vanguards are|both players' vanguards are) grade (\d+) or greater") {
        let f = CardFilter { grade_min: c[1].parse().ok(), ..Default::default() };
        return Some(Cond::All(vec![count(Side::Me, Zone::VC, f.clone(), Cmp::Ge, 1), count(Side::Opp, Zone::VC, f, Cmp::Ge, 1)]));
    }
    if let Some(c) = p.m(r"all (?:of )?your (other )?rear-guards have different card names from this (?:card|unit)") {
        return Some(count(Side::Me, Zone::RC, CardFilter { same_name_as_self: true, other: !c[1].is_empty(), ..Default::default() }, Cmp::Eq, 0));
    }
    if let Some(c) = p.m(&format!(r"(your opponent has|you have) {} or more open (?:(front|back) row )?\(RC\)", NUM)) {
        return Some(Cond::Num { per: plain_per(Counted::OpenOf(whose(&c[1]), (!c[3].is_empty()).then(|| c[3].eq_ignore_ascii_case("front")))), cmp: Cmp::Ge, n: parse_num(&c[2])? as i64 });
    }
    if let Some(c) = p.m(r"this unit was chosen by the (?:ability|effect) of your ") {
        let _ = c;
        if let Some((mut f, h)) = filter(p) { if h == Head::Van { f.kind = f.kind.or(Some(Kind::Unit)); } if p.is(r" (?:this|that) turn") { return Some(Cond::ChosenBy(f)); } }
        p.s = start;
    }
    if p.is(r"you \[?soul-blast 4\]? or more(?: cards)? at the same time for the cost of your ") {
        if let Some((f, _)) = filter(p) { if p.is(r"'s abilit(?:y|ies)(?: this turn)?") { return Some(Cond::BigSoulBlast(f)); } }
        p.s = start;
    }
    if let Some(c) = p.m(r"(?:your|an?) (?-i:([A-Z]\w+(?: [A-Z]\w+)*)) marker is in the same column as this unit") { return Some(Cond::MarkColumn(c[1].to_lowercase())); }
    if let Some(c) = p.m(&format!(r"there are {} or more of your (?-i:([A-Z]\w+(?: [A-Z]\w+)*)) markers", NUM)) { return Some(Cond::Num { per: plain_per(Counted::Marks(Side::Me, c[2].to_lowercase())), cmp: Cmp::Ge, n: parse_num(&c[1])? as i64 }); }
    if let Some(c) = p.m(&format!(r"(?:your \(VC\)|this unit) (?:has|is armed with) {}(?: or more)? arms", NUM)) {
        let f = CardFilter { under: Some(("arms".into(), parse_num(&c[1])?)), ..Default::default() };
        return Some(if c[0].starts_with("your") { count(Side::Me, Zone::VC, f, Cmp::Ge, 1) } else { Cond::SelfMatches(f) });
    }
    // "a trigger unit was discarded", "a normal unit was Soul-charged"
    if p.is(r"an? ") {
        if let Some((f, _)) = filter(p) {
            if let Some(c) = p.m(r" was (soul-charged?|discarded|retired|revealed|bound|called|drawn|returned|put into (?:the |your )?(?:soul|drop|deck|bind))\b(?: (?:with|by|for|due to) this (effect|ability|cost))?") {
                if ends(p) && !f.of_place() { if let Some(v) = if c[2].eq_ignore_ascii_case("cost") { Some(paid_word(&c[1])) } else if c[1].to_lowercase().starts_with("put") { Some("put") } else { verb_word(&c[1]) } { return Some(Cond::DidCards { verb: Some(v), filter: f, n: 1, cmp: Cmp::Ge }); } }
            }
        }
        p.s = start;
    }
    if p.is(r"any player has (?:a|one or more) locked cards?") { return Some(Cond::Any(vec![count(Side::Me, Zone::Locked, Default::default(), Cmp::Ge, 1), count(Side::Opp, Zone::Locked, Default::default(), Cmp::Ge, 1)])); }
    if let Some(c) = p.m(&format!(r"{} or more of your opponent's cards are imprisoned(?: in your prison)?", NUM)) { return Some(count(Side::Opp, Zone::Prison, Default::default(), Cmp::Ge, parse_num(&c[1])?)); }
    if let Some(c) = p.m(r"your (opponent's )?(front|back) row has ") {
        if let Some((n, cmp)) = quantity(p) { if let Some((mut f, h)) = filter(p) { f.front = Some(c[2].eq_ignore_ascii_case("front")); if let Some(z) = field_zone(h) { return Some(count(if c[1].is_empty() { Side::Me } else { Side::Opp }, z, f, cmp, n)); } } }
        p.s = start;
    }
    if p.is(r"all (?:of )?(?:the )?") {
        if let Some((f, _)) = filter(p) {
            if let Some(c) = p.m(r"(?: you)?(?: (?:revealed|chosen|called|retired|discarded|bound))?(?: (?:with|by|for) this (?:effect|ability|cost))? have different (card names|grades)(?: from each other)?") {
                let d = Some(if c[1].to_lowercase().contains("grade") { Distinct::Grades } else { Distinct::Names });
                let per = |f: CardFilter| Per { parts: vec![(Side::Me, Zone::Field, f)], ..plain_per(Counted::Chosen) };
                return Some(Cond::Nums { a: per(f.clone()), cmp: Versus::Same, b: per(CardFilter { distinct: d, ..f }) });
            }
        }
        p.s = start;
    }
    if let Some(c) = p.m(r"(?:you )?put (?:it|that card) on (?:the )?(top|bottom) of (?:your |the )?deck") {
        if ends(p) { return Some(Cond::DidCards { verb: Some(if c[1].eq_ignore_ascii_case("top") { "top" } else { "bottom" }), filter: Default::default(), n: 1, cmp: Cmp::Ge }); }
        p.s = start;
    }
    if p.is(r"(?:this unit|it) is \[?d-legion\]?") { return Some(Cond::SelfLegion); }
    if let Some(c) = p.m(&format!(r"(?:an? |your )?(?:cards? named )?{} is on your \((VC|RC|VC/RC)\)", NAMES)) { return Some(count(Side::Me, match c[2].as_str() { "VC" => Zone::VC, "RC" => Zone::RC, _ => Zone::Field }, CardFilter { names: quoted(&c[1]), ..Default::default() }, Cmp::Ge, 1)); }
    if p.is(r"(?:all of )?your rear-guards(?: all)? have different (?:card )?names(?: from each other)?") {
        return Some(Cond::Nums { a: Per::cards(Side::Me, Zone::RC, Default::default()), cmp: Versus::Same, b: Per::cards(Side::Me, Zone::RC, CardFilter { distinct: Some(Distinct::Names), ..Default::default() }) });
    }
    if let Some(c) = p.m(r"all (?:of )?(?:the )?(cards in your soul|cards in your drop|cards in your bind|(?:of )?your rear-guards|units on your \(RC\)|your units) (?:are|have) ") {
        let w = c[1].to_lowercase();
        let zone = if w.contains("soul") { Zone::Soul } else if w.contains("drop") { Zone::Drop } else if w.contains("bind") { Zone::Bind } else if w.ends_with("your units") { Zone::Field } else { Zone::RC };
        if let Some((f, _)) = filter(p) { if ends(p) { return Some(Cond::AllAre { zone, filter: f }); } }
        p.s = start;
    }
    if let Some(c) = p.m(&format!(r"the (?:sum|total) of (?:the |their )?(?:original )?grades? of (?:all )?")) {
        let _ = c;
        if let Some(mut per) = amount_of(p) { if per.what == Counted::Cards { per.what = Counted::GradeSum; if let Some((n, cmp)) = compare(p) { return Some(Cond::Num { per, cmp, n }); } } }
        p.s = start;
    }
    if let Some(c) = p.m(r"(this unit|your vanguard)'s (?:original )?(critical|drive) is (\d+) or (?:greater|more)") {
        if c[1].to_lowercase().starts_with("your") { return Some(Cond::Num { per: plain_per(if c[2].eq_ignore_ascii_case("critical") { Counted::VgCritical } else { Counted::VgDrive }), cmp: Cmp::Ge, n: c[3].parse().ok()? }); }
        p.s = start;
    }
    if let Some(c) = p.m(r"(?:this unit is|it is|you are) (?:in )?(?:the )?\[?(overdress|xoverdress|unisondress|malwyrm|harmony|sweetlink|friends?|blazing|hollowed|charging|engorged|successful|dominated|armed)\]?(?: state)?\b\]?") {
        let s = c[1].to_lowercase();
        if !cached(r"(?i)^ (?:with|by|and)\b").is_match(p.s) {
            return Some(Cond::SelfMatches(CardFilter { states: vec![if s.starts_with("friend") { "friends".into() } else { s }], ..Default::default() }));
        }
        p.s = start;
    }
    if let Some(c) = p.m(r"(you have|your opponent has) ") {
        let who = whose(&c[1]);
        if let Some((n, cmp)) = quantity(p) {
            if p.is(r"locked cards?(?: on (?:your|their) \(RC\))?") { return Some(count(who, Zone::Locked, Default::default(), cmp, n)); }
            if p.is(r"(?:cards? in your |your )?gauges?\b") && who == Side::Me { return Some(count(who, Zone::Gauge, Default::default(), cmp, n)); }
            if p.is(r"(?:cards? in your )?memory\b") && who == Side::Me { return Some(count(who, Zone::Memory, Default::default(), cmp, n)); }
            if p.is(r"open \(RC\)") && who == Side::Me { return Some(Cond::Num { per: plain_per(Counted::OpenCircles), cmp, n: n as i64 }); }
            if p.is(r"imprisoned cards?|cards? imprisoned in your prison|cards? in your prison") && who == Side::Me { return Some(count(Side::Opp, Zone::Prison, Default::default(), cmp, n)); }
            if let Some(c) = p.m(r"(?-i:([A-Z]\w+(?: [A-Z]\w+)*)) markers?(?: on your (?:\((?:RC|VC/RC|VC)\)|field))?") {
                return Some(Cond::Num { per: plain_per(Counted::Marks(who, c[1].to_lowercase())), cmp, n: n as i64 });
            }
            // "a card with X in your soul and another in your drop" and other tails stay unread
            if let Some((f, h)) = filter(p) {
                let zones = p.m(&format!(r"\s+in (?:your|their) {z}(?:(?:, or|,| or| and) (?:your )?{z})?(?:(?:, or| or|, and| and) (?:your )?{z})?", z = ZW));
                if let Some(z) = zones {
                    let parts: Option<Vec<_>> = z[1..].iter().filter(|x| !x.is_empty()).map(|x| zone_word(x).map(|k| (who, k, f.clone()))).collect();
                    if ends(p) { return Some(Cond::Num { per: Per { parts: parts?, ..plain_per(Counted::Cards) }, cmp, n: n as i64 }); }
                } else if f.token.is_some() || !f.states.is_empty() || f.distinct.is_some() || f.marker.is_some() {
                    if let Some(z) = field_zone(h) { p.is(r" on your \((?:RC|VC/RC)\)"); if ends(p) { return Some(count(who, z, f, cmp, n)); } }
                }
            }
        }
        p.s = start;
    }
    if let Some(c) = p.m(r"there (?:is|are) ") {
        let _ = c;
        if let Some((n, cmp)) = quantity(p) {
            if let Some(per) = amount_of(p) { if ends(p) && per.parts.iter().all(|x| x.1 != Zone::Field) { return Some(Cond::Num { per, cmp, n: n as i64 }); } }
        }
        p.s = start;
    }
    if p.is(r"the (?:total )?number of ") {
        if let Some(per) = amount_of(p) {
            if let Some((n, cmp)) = compare(p) { return Some(Cond::Num { per, cmp, n }); }
            if let Some(c) = p.m(r"\s+is (more|greater|less|fewer) than (?:or equal to )?(?:the number of )?") {
                let more = matches!(c[1].to_lowercase().as_str(), "more" | "greater");
                let eq = c[0].to_lowercase().contains("equal");
                if let Some(b) = amount_of(p) { if ends(p) { return Some(Cond::Nums { a: per, cmp: match (more, eq) { (true, false) => Versus::More, (true, true) => Versus::MoreEq, (false, true) => Versus::LessEq, _ => Versus::Less }, b }); } }
            }
        }
        p.s = start;
    }
    if let Some(c) = p.m(r"(?:your|the) attacking unit is (?:an? )?") {
        let _ = c;
        if let Some((f, _)) = filter(p) { if ends(p) { return Some(Cond::AttackerIs { who: Side::Me, filter: f }); } }
        p.s = start;
    }
    if p.is(r"(?:you are attacking|this unit is attacking|this unit attacked|the attacked unit is|it attacked) an? vanguard\b") && ends(p) { return Some(Cond::AttackingVanguard); }
    p.s = start;
    if let Some(c) = p.m(r"your (?:opponent's )?vanguard is ") {
        let _ = c;
        p.s = start;
    }
    if p.is(r"your opponent's vanguard is \[(?:rest)\]") { return Some(count(Side::Opp, Zone::VC, CardFilter { rest: Some(true), ..Default::default() }, Cmp::Ge, 1)); }
    // "your vanguard with X in its card name is [Stand]", "your ... is in the front row"
    if p.is(r"your ") {
        if let Some((mut f, h)) = filter(p) {
            if h == Head::Van {
                let ok = if let Some(c) = p.m(r" is \[?(stand|rest)\]?(?:ing|ed)?") { f.rest = Some(c[1].eq_ignore_ascii_case("rest")); true }
                    else if p.is(r" is in (?:the )?\[?legion\]?(?: state)?") { f.in_legion = true; true }
                    else if let Some(c) = p.m(r" is grade (\d+)(?: or (greater|less))?") { grade_words(&mut f, &c[1], &c[2]); true }
                    else { false };
                if ok && ends(p) { return Some(count(Side::Me, Zone::VC, f, Cmp::Ge, 1)); }
            }
        }
        p.s = start;
    }
    None
}

pub(super) fn more_subjects(p: &mut P, fx: &Fx) -> Option<Target> {
    let save = p.s;
    if p.is(r"the unit (?:(?:with |that is )?armed with this card|with this card as its persona gauge)\b") { return Some(Target::Host); }
    // "that called unit and this unit", "the units called with this effect and this unit"
    {
        let one = |p: &mut P| -> Option<Target> {
            if p.is(r"this unit\b") { return Some(Target::This); }
            if let Some(c) = p.m(r"(?:the|all (?:of )?(?:the )?|that|those) (called|retired|bound|revealed|discarded|unlocked) (?:units?|cards?)\b") { return Some(Target::Moved(verb_word(&c[1])?)); }
            if let Some(c) = p.m(r"(?:the|all (?:of )?(?:the )?)(?:units?|cards?) (called|unlocked|that \[stand\]) (?:with|by|due to) this (?:effect|ability)\b") { return Some(Target::Moved(verb_word(&c[1])?)); }
            None
        };
        if let Some(a) = one(p) { if p.is(r" and ") { if let Some(b) = one(p) { if cached(r"(?i)^ (?:gets?|cannot|can)\b").is_match(p.s) { return Some(Target::Both(Box::new(a), Box::new(b))); } } } }
        p.s = save;
    }
    if p.is(r"(?:the|that) (?:attacking (?:unit|rear-guard)|(?:unit|rear-guard) that (?:is attacking|attacked))\b") { return Some(Target::Attacker); }
    if p.is(r"(?:the|that) (?:newly )?placed (?:unit|rear-guard)\b") { if fx.event { return Some(Target::EventCard); } p.s = save; }
    if let Some(c) = p.m(r"(?:the|all (?:of )?(?:the )?|that|those) (called|rode|retired|bound|revealed|discarded|unlocked) (?:units?|cards?)\b") { return Some(Target::Moved(verb_word(if c[1].eq_ignore_ascii_case("rode") { "rode" } else { &c[1] })?)); }
    if let Some(c) = p.m(r"(?:the|all (?:of )?(?:the )?|any )(?:units?|cards?) (?:you )?(called|rode|ridden|stood|that \[stand\]|unlocked|revealed|bound|chosen) (?:with|by|due to) this (?:effect|ability)\b") {
        return Some(match c[1].to_lowercase().as_str() { "chosen" => Target::Chosen, "that [stand]" => Target::Moved("stood"), "ridden" => Target::Moved("rode"), w => Target::Moved(verb_word(w)?) });
    }
    // "this unit and your vanguard get", "that unit and all of your units in the same column"
    let one = |p: &mut P| -> Option<Target> {
        if p.is(r"this unit\b") { return Some(Target::This); }
        if p.is(&format!(r"{}\b", IT)) { return Some(it_target(fx)); }
        if p.is(r"(?:your |all (?:of )?your )") { let (f, h) = filter(p)?; return Some(Target::Group { who: Side::Me, zone: field_zone(h)?, filter: f }); }
        None
    };
    if let Some(a) = one(p) {
        if p.is(r" and ") { if let Some(b) = one(p) { if cached(r"(?i)^ (?:gets?|cannot|can)\b").is_match(p.s) { return Some(Target::Both(Box::new(a), Box::new(b))); } } }
    }
    p.s = save;
    // "each of your rear-guards", "your front row units", "units in the same column as this unit"
    if let Some(c) = p.m(r"(?:each of |all (?:of )?)?(?:the )?(your opponent's|your) (other )?") {
        if let Some((mut f, h)) = filter(p) {
            f.other = f.other || !c[2].is_empty();
            let zone = if p.is(r"(?: and|/| or) (?:your )?rear-guards?\b") && h == Head::Van { Zone::Field } else { field_zone(h).or((h == Head::Card && !f.names.is_empty()).then_some(Zone::Field))? };
            if cached(r"(?i)^ (?:gets?|cannot|can|becomes?)\b").is_match(p.s) && (h != Head::Unit || f.kind.is_some() || f.token.is_some()) {
                return Some(Target::Group { who: whose(&c[1]), zone, filter: f });
            }
        }
        p.s = save;
    }
    None
}

/// "a front row rear-guard or ..." places to choose from, of either player
fn places(p: &mut P) -> Option<Vec<(Side, Zone)>> {
    let at = p.s;
    let c = p.m(&format!(r"\s+(?:from|in) (?:(your opponent's|your) )?{z}(?:, (?:your )?{z})?(?:,? (?:or|and|and/or) (?:your )?{z})", z = ZC))?;
    // "from your drop, and bind it": there it is no place
    if c[0].to_lowercase().ends_with("bind") && cached(&format!(r"(?i)^ {}\b", IT)).is_match(p.s) { p.s = at; return None; }
    let who = whose(&c[1]);
    let v: Option<Vec<_>> = c[2..].iter().filter(|x| !x.is_empty()).map(|x| zone_word(x).map(|z| (who, z))).collect();
    v
}

/// SAME filled in: "the same number of ..." sets it first
fn amount_then(per: Per, steps: Vec<Step>) -> Step { let mut v = vec![Step::Amount(per)]; v.extend(steps); Step::If(vec![], v) }

pub(super) fn up_to(n: usize, text: &str, make: impl Fn(usize) -> Step) -> Step {
    let mut o: Vec<(String, Vec<Step>)> = (1..=n).rev().map(|k| (format!("{} ({})", text, k), vec![make(k)])).collect();
    o.push(("None".into(), vec![]));
    Step::OneOf(o)
}

pub(super) fn more_steps(p: &mut P, fx: &mut Fx) -> Option<Step> {
    let start = p.s;
    if let Some(c) = p.m(&format!(r#"call (up to )?(?:{}|(the same number of)) (?-i:"?([A-Z][\w'’]+(?: [A-Z][\w'’]+)*)"?) tokens?\b"#, NUM)) {
        let name = c[4].to_string();
        if token_ok(&name, false) {
            let stats = p.m(r#"(?: that is|,? with)? grade 0/power ([\d,]+)/shield ([\d,]+)/critical 1,? (?:and have|and has|with) "boost" and "intercept"\.?"#).and_then(|c| Some((c[1].replace(',', "").parse().ok()?, c[2].replace(',', "").parse().ok()?)));
            if let Some(how) = call_dest(p).or((ends(p) || stats.is_some()).then(CallSpot::default)) {
                let sub_as = if c[3].is_empty() { None } else { Some(as_many_as(p)?) };
                fx.chosen = true;
                if let Some(per) = sub_as { return Some(amount_then(per, vec![Step::CallToken { name, n: SAME, how, stats: None }])); }
                let n = parse_num(&c[2])?;
                if c[1].is_empty() { return Some(Step::CallToken { name, n, how, stats }); }
                return Some(up_to(n, &format!("Call {} token", name), |k| Step::CallToken { name: name.clone(), n: k, how: how.clone(), stats }));
            }
        }
        p.s = start;
    }
    if let Some(c) = p.m(&format!(r#"(?:put|get|add) {} "?(quick shield|persona shield|guardian shield)"?(?: tickets?)?(?: cards?)?(?: (?:in)?to (?:your )?hand)?"#, NUM)) { return Some(Step::Ticket { name: c[2].to_string(), n: parse_num(&c[1])? }); }
    if let Some(c) = p.m(&format!(r#"(?:put|get|gain) (?:an?|one) {}(?: crest)?(?: crest)? (?:in|on)to your crest zone|(?:you )?get (?:an?|one) {}(?:-| )crest"#, NAMES, NAMES)) {
        let name = quoted(if c[1].is_empty() { &c[2] } else { &c[1] }).first()?.clone();
        if token_ok(&name, true) { return Some(Step::Crest(name)); }
        p.s = start;
    }
    if let Some(c) = p.m(&format!(r"put {} (?-i:([A-Z]\w+(?: [A-Z]\w+)*)) markers? on ", NUM)) {
        let (n, name) = (parse_num(&c[1])?, c[2].to_lowercase());
        let known = matches!(name.as_str(), "dragontree" | "infinity eyes" | "infinity lens" | "x-ceed net" | "treasures" | "astral plane");
        let circle = if p.is(r"your \(VC\)") { Some(Some("VC")) }
            else if p.is(r"(?:this unit's circle|the circle this unit is on|the \(RC\) this unit is on)") { Some(Some("SELF")) }
            else if p.is(&format!(r"(?:{} of )?your \(RC\) without (?:an?|any) (?-i:[A-Z][\w ]+?) markers?\b", NUM)) { Some(Some("NEW")) }
            else if p.is(&format!(r"(?:{}(?: of)? )?your \(RC\)", NUM)) || p.is(r"(?:an? )?\(RC\)") { Some(None) } else { None };
        if let (true, Some(circle)) = (known, circle) { return Some(Step::Marker { name, n, circle }); }
        p.s = start;
    }
    if let Some(c) = p.m(&format!(r"deal {} damage(?: to (your opponent's vanguard|(?:one of )?your vanguards?|the chosen (?:unit|vanguard)|that (?:unit|vanguard)|it|them))?\b", NUM)) {
        let w = c[2].to_lowercase();
        let who = if w.is_empty() { if fx.chosen { None } else { p.s = start; return None; } } else if w.contains("opponent") { Some(Side::Opp) } else if w.contains("your") { Some(Side::Me) } else { None };
        return Some(Step::DealDamage { who, n: parse_num(&c[1])? });
    }
    if let Some(c) = p.m(&format!(r#"put {} "?(?-i:([A-Z][\wôé'!-]+(?: [A-Z][\wôé'!-]+)*))"? tokens? (?:in|into) (?:your|the) order zone"#, NUM)) {
        if token_ok(&c[2], false) { return Some(Step::SetOrderToken { name: c[2].to_string(), n: parse_num(&c[1])? }); }
        p.s = start;
    }
    if let Some(c) = p.m(r"choose (?:one of )?your (\((?:RC|VC)\) or )?\(?(?:RC|VC/RC|VC or RC)\)( without (?:an?|any) (?-i:([A-Z][\w-]+(?: [A-Z]\w+)*)) markers?)?,? and put (?:an?|one) (?-i:([A-Z][\w-]+(?: [A-Z]\w+)*)) marker(?: on (?:it|that circle))?") {
        let (a, b) = (c[3].to_lowercase().replace("treasure", "treasures").replace("ss", "s"), c[4].to_lowercase());
        if (a.is_empty() || a == b) && matches!(b.as_str(), "dragontree" | "infinity eyes" | "infinity lens" | "x-ceed net" | "treasures") { return Some(Step::Marker { name: b.clone(), n: 1, circle: if b == "treasures" { Some("ANY") } else if a.is_empty() { None } else { Some("NEW") } }); }
        p.s = start;
    }
    if let Some(c) = p.m(&format!(r"call {} cards from the top of your deck to \(GC\)(?: (?:at|as) \[(rest|stand)\])?", NUM)) {
        fx.chosen = true;
        return Some(Step::If(vec![], vec![Step::TakeTop(parse_num(&c[1])?), Step::Do(Target::Chosen, Act::Call(CallSpot { gc: true, rest: c[2].eq_ignore_ascii_case("rest"), ..Default::default() }))]));
    }
    if let Some(d) = { let at = p.s; let d = duration(p); if d.is_some() { p.is(r",\s*"); } else { p.s = at; } Some(d) } {
        if let Some(c) = p.m(r"increase or decrease (.{4,60}?)'s? (power|grade) to ([\d,]+)").or_else(|| p.m(r"increase or decrease (its|their) (power|grade) to ([\d,]+)")) {
            let who = c[1].to_lowercase();
            let t = match who.as_str() { "its" | "their" | "that unit" | "those unit" | "the chosen unit" => Some(it_target(fx)), "this unit" => Some(Target::This), _ => None };
            let late = { let at = p.s; p.is(r"\s+"); let l = duration(p); if l.is_none() { p.s = at; } l };
            if let (Some(t), Some(Duration::Turn)) = (t, late.or(d).or(fx.dur)) {
                let n: i64 = c[3].replace(',', "").parse().ok()?;
                return Some(Step::Do(t, if c[2].eq_ignore_ascii_case("grade") { Act::GradeTo(n as i32) } else { Act::PowerTo(n) }));
            }
        }
        if let Some(c) = p.m(r"increase (this unit's|its|that unit's) power by (?:the sum of )?(?:the )?(?:(original )?power of )?") {
            let to = if c[1].to_lowercase().starts_with("this") { Target::This } else { it_target(fx) };
            let mut orig = !c[2].is_empty();
            let named = c[0].to_lowercase().trim_end().ends_with("of");
            let of = if named {
                if let Some(c) = p.m(r"(?:the|all (?:of )?(?:the )?)? ?(?:units?|cards?) (called|revealed|retired|chosen|put into (?:the |your )?\w+|discarded|bound) (?:with|by|for|due to) this (?:effect|ability|cost)") {
                    let w = c[1].to_lowercase();
                    Some(if w == "chosen" { Target::Chosen } else { Target::Moved(verb_word(w.split(' ').next().unwrap_or(""))?) })
                } else if p.is(&format!(r"{}\b", IT)) || p.is(r"the (?:revealed|retired|called|discarded) (?:card|unit)\b") { Some(it_target(fx)) } else { None }
            } else if let Some(c) = p.m(r"(?:that|the chosen|the called|the retired|the revealed) (?:unit|card)'s (original )?power") { orig = orig || !c[1].is_empty(); Some(it_target(fx)) } else { None };
            let late = { let at = p.s; p.is(r"\s+"); let l = duration(p); if l.is_none() { p.s = at; } l };
            if let (Some(of), Some(dur)) = (of, late.or(d).or(fx.dur)) { return Some(Step::AddPower { to, of, original: orig, dur }); }
        }
        p.s = start;
    }
    if let Some(c) = p.m(r"increase or decrease (its|this unit's|that unit's) critical to (\d)") {
        return Some(Step::Do(if c[1].to_lowercase().starts_with("this") { Target::This } else { it_target(fx) }, Act::CritTo(c[2].parse().ok()?)));
    }
    if let Some(c) = p.m(r#"(?:until end of turn, )?you "?\[?(final rush|final burst)\]?"?"#) { return Some(Step::Status(c[1].to_lowercase(), Duration::Turn)); }
    if let Some(c) = p.m(r"(?:until end of (?:that|the) battle, )?your opponent cannot call grade (\d+)( or less)? (?:cards|units)(?: from (?:their )?hand)? to \(GC\)(?: from (?:their )?hand)?(?: until end of (?:that|the) battle)?") {
        let n: i32 = c[1].parse().ok()?;
        return Some(Step::NoGuardGrade(if c[2].is_empty() { n } else { 0 }, n));
    }
    // "for each of your ..., this unit gets Power+5000"
    if cached(r"(?i)^for (?:each|every) ").is_match(p.s) {
        if let Some(per) = lead_each(p) {
            {
                if let Some(Step::Do(t, Act::Stats { mods, dur, per: None, grant })) = step_inner(p, fx) { return Some(Step::Do(t, Act::Stats { mods, dur, per: Some(per), grant })); }
            }
        }
        p.s = start;
    }
    if let Some(c) = p.m(&format!(r"(choose|unlock) (up to )?(?:(all|any number)|{})(?: of)? (your opponent's|your|any player's) locked cards?\b", NUM)) {
        let n = if c[3].is_empty() { parse_num(&c[4])? } else { 99 };
        let from = if c[5].to_lowercase().starts_with("any") { vec![(Side::Me, Zone::Locked), (Side::Opp, Zone::Locked)] } else { vec![(whose(&c[5]), Zone::Locked)] };
        fx.chosen = true;
        let ch = Step::ChooseFrom { from, filter: Default::default(), min: if c[2].is_empty() && !c[3].to_lowercase().starts_with("any") { n } else { 0 }, max: n, add: false };
        return Some(if c[1].eq_ignore_ascii_case("choose") { ch } else { Step::If(vec![], vec![ch, Step::Do(Target::Chosen, Act::Unlock)]) });
    }
    if let Some(c) = p.m(&format!(r"put (?:the top card|(?:the )?(?:top )?{n} cards?(?: from the top)?) of your deck(?: face down)? as (?:an )?equip gauges? for (each of )?(one of )?", n = NUM)) {
        let n = if c[1].is_empty() { 1 } else { parse_num(&c[1])? };
        if !c[3].is_empty() {
            if p.is(r"your ") { if let Some((f, h)) = filter(p) { fx.chosen = true; return Some(Step::If(vec![], vec![Step::Choose { who: Side::Me, zone: field_zone(h)?, filter: f, min: 1, max: 1 }, Step::Equip { to: Target::Chosen, n }])); } }
        } else if p.is(r"this unit\b") { return Some(Step::Equip { to: Target::This, n });
        } else if p.is(&format!(r"{}\b", IT)) || p.is(r"the (?:called|chosen) units?\b") { return Some(Step::Equip { to: it_target(fx), n }); }
        p.s = start;
    }
    // "you get "All of your front row units get Power+5000.""
    if let Some(c) = p.m(r#"you get "((?:all of )?your [^"]+)""#) {
        let late = { let at = p.s; p.is(r"\s+"); let l = duration(p); if l.is_none() { p.s = at; } l };
        if let (Some(dur), Ok(Some(ab))) = (late.or(fx.dur), block(AbilityKind::Cont, &format!("(VC):{}", &c[1]))) {
            return Some(Step::Do(Target::Group { who: Side::Me, zone: Zone::VC, filter: Default::default() }, Act::Stats { mods: Default::default(), dur, per: None, grant: vec![ab] }));
        }
        p.s = start;
    }
    if let Some(c) = p.m(r"choose (?:an?|one of the) (unit|vanguard|rear-guard)s? (?:that is )?being attacked\b") {
        let z = match c[1].to_lowercase().as_str() { "unit" => Zone::Field, "vanguard" => Zone::VC, _ => Zone::RC };
        fx.chosen = true;
        return Some(Step::ChooseFrom { from: vec![(Side::Me, z), (Side::Opp, z)], filter: CardFilter { attacked: true, ..Default::default() }, min: 1, max: 1, add: false });
    }
    if p.is(r"harmonize it") { return Some(Step::Do(Target::EventCard, Act::Harmony)); }
    if let Some(c) = p.m(r"(?:and )?(call it to (?:an )?(open )?\(RC\)|put it into your hand) or (call it to (?:an )?(open )?\(RC\)|put it into your hand)") {
        let one = |s: &str| if s.to_lowercase().starts_with("call") { ("Call it".to_string(), Act::Call(CallSpot { spot: crate::engine::special::Spot { open: s.to_lowercase().contains("open"), ..Default::default() }, ..Default::default() })) } else { ("Into your hand".to_string(), Act::To(Dest::Hand)) };
        let t = it_target(fx);
        return Some(Step::OneOf([one(&c[1]), one(&c[3])].into_iter().map(|(l, a)| (l, vec![Step::Do(t.clone(), a)])).collect()));
    }
    if let Some(c) = p.m(r#"(?:you )?(?:become|enter|are in) "?\[?(final rush|final burst)\]?"?(?: until (?:the )?end of (?:turn|that turn))?"#) { return Some(Step::Status(c[1].to_lowercase(), Duration::Turn)); }
    if let Some(c) = p.m(r"reveal (?:the )?cards from the top of your deck until (?:you reveal )?(?:an? )?") {
        let _ = c;
        if let Some((f, _)) = filter(p) { p.is(r" (?:is|are) revealed"); if ends(p) || p.done() { fx.chosen = true; return Some(Step::RevealUntil { filter: f, n: 1 }); } }
        p.s = start;
    }
    if let Some(c) = p.m(&format!(r"your opponent draws? {} cards?\b", NUM)) { return Some(Step::OppDraw(parse_num(&c[1])?)); }
    if let Some(c) = p.m(&format!(r"(?:you may play {} additional orders?|you can play (?:up to )?{} (?:more|additional) orders?) (?:this|that) turn", NUM, NUM)) { return Some(Step::OrderLimit(parse_num(if c[1].is_empty() { &c[2] } else { &c[1] })? as i32)); }
    if let Some(c) = p.m(&format!(r"(?:until end of (?:that|the) battle, )?(?:when|if) your opponent would call (?:cards?|units?|(?:a )?guardians?) (?:from (?:their )?hand(?: to \(GC\))?|to \(GC\) from (?:their )?hand)( (?:for|during) the battles? (?:this unit|it) (?:attacks|attacked))?,? (?:they |he or she )?must (?:call )?{} or more(?: cards| units)?(?: at the same time)?(?: until end of (?:that|the) battle)?", NUM)) {
        let n = parse_num(&c[2])?;
        let late = { let at = p.s; p.is(r"\s+"); let l = duration(p); if l.is_none() { p.s = at; } l };
        return match late.or(fx.dur) {
            // for the rest of the turn it is this unit's own battles
            Some(Duration::Turn) if n == 2 && !c[1].is_empty() => Some(Step::Do(Target::This, Act::Stats { mods: StatMods { flags: vec!["guard_two".into()], ..Default::default() }, dur: Duration::Turn, per: None, grant: vec![] })),
            Some(Duration::Battle) | None => Some(Step::GuardAtLeast(n)),
            _ => { p.s = start; None }
        };
    }
    // "draw a card for each of your units ...", "draw as many cards as ..."
    if let Some(c) = p.m(r"(?:you )?(draw|soul-charge|counter-charge|energy-charge|deal)(?: (?:an?|one) cards?| the same number of (?:cards|damage)| 1| (?:one|a) damage)\b") {
        let same = c[0].to_lowercase().contains("same number");
        let per = if same { as_many_as(p) } else { per_each(p).flatten() };
        if let Some(per) = per {
            let s = match c[1].to_lowercase().as_str() { "draw" => Step::Draw(SAME), "soul-charge" => Step::SoulCharge(SAME), "counter-charge" => Step::CounterCharge(SAME), "energy-charge" => Step::EnergyCharge(SAME), _ => { p.s = start; return None; } };
            return Some(amount_then(per, vec![s]));
        }
        p.s = start;
    }
    // "retire the same number of your opponent's rear-guards as ...", "choose a card from your hand or drop"
    if let Some(c) = p.m(&format!(r"(choose|retire|discard|\[?stand\]?|\[?rest\]?|bind|lock|unlock|delete|call|put|return|reveal|imprison|time leap|play|arm) (up to )?(?:(the same number of|any number of|all)|{}( or more)?)(?: of)? ", NUM)) {
        let word = c[1].to_lowercase().trim_matches(['[', ']']).to_string();
        let same = c[3].to_lowercase().starts_with("the same");
        let n = if same { SAME } else if !c[3].is_empty() { 99 } else { parse_num(&c[4])? };
        let least = if c[2].is_empty() && !c[3].to_lowercase().starts_with("any") { n } else { 0 };
        let n = if c[5].is_empty() { n } else { 99 };
        let mine = p.m(r"(your opponent's |your |the )?(other )?")?;
        if let Some((mut f, h)) = filter(p) {
            f.other = f.other || !mine[2].is_empty();
            let mut from = places(p);
            if from.is_none() {
                from = p.m(&format!(r"\s+(?:from|in) (?:(your opponent's|your|their) )?{}\b", ZW)).and_then(|z| zone_word(&z[2]).map(|k| vec![(if z[1].to_lowercase().starts_with("their") { whose(&mine[1]) } else { whose(&z[1]) }, k)]));
            }
            if from.is_none() && (word == "unlock" || f.names.is_empty() && p.is(r" locked cards?")) { from = Some(vec![(whose(&mine[1]), Zone::Locked)]); }
            if from.is_none() && p.is(r" (?:on|from) your \(RC\)") { from = Some(vec![(Side::Me, Zone::RC)]); }
            if from.is_none() && word == "imprison" && mine[1].to_lowercase().contains("opponent") { from = field_zone(h).map(|z| vec![(Side::Opp, z)]); }
            let from = from.or_else(|| if mine[1].trim().is_empty() || mine[1].eq_ignore_ascii_case("the ") { (word == "discard").then(|| vec![(Side::Me, Zone::Hand)]) } else { field_zone(h).map(|z| vec![(whose(&mine[1]), z)]) });
            // "all other cards from your soul" are those that were not chosen
            if !mine[2].is_empty() && fx.chosen && h == Head::Card { p.s = start; return None; }
            // "two or more ..., up to a total of three"
            let n = if c[5].is_empty() { n } else if let Some(m) = p.m(&format!(r",? up to (?:a total of )?{}\b", NUM)) { parse_num(&m[1])? } else { n };
            if let Some(from) = from {
                let act = match word.as_str() {
                    "choose" => None,
                    "retire" => Some(Act::Retire), "discard" => Some(Act::To(Dest::Drop)), "stand" => Some(Act::Stand), "rest" => Some(Act::Rest),
                    "bind" => { p.is(r"\s+face up"); Some(Act::To(Dest::Bind)) } "lock" => Some(Act::Lock { omega: false }), "unlock" => Some(Act::Unlock), "delete" => Some(Act::Delete),
                    "reveal" => Some(Act::To(Dest::Reveal)), "time leap" => Some(Act::TimeLeap), "play" => Some(Act::PlayOrder),
                    "imprison" => { p.is(r" in(?:to)? your prison"); Some(Act::To(Dest::Prison)) }
                    "arm" => { p.is(r" to (?:this unit|(?:one of )?your vanguards?|a vanguard)"); Some(Act::Arm) }
                    "call" => { f.kind = f.kind.or(Some(Kind::Unit)); Some(Act::Call(call_dest(p).or_else(|| { p.s = start; None })?)) }
                    _ => match if p.is(r"\s+(?:in)?to (?:your |the |their )?deck\b") { Some(Act::ShuffleIn) } else { dest(p).map(Act::To) } { Some(a) => Some(a), None => { p.s = start; return None; } },
                };
                let per = if same { match as_many_as(p) { Some(x) => Some(x), None => { p.s = start; return None; } } } else { None };
                fx.chosen = true;
                let mut steps = vec![Step::ChooseFrom { from, filter: f, min: least, max: n, add: false }];
                // "and up to one ... from your drop": a second group joins the choice
                loop {
                    let at = p.s;
                    if act.is_some() { break; }
                    let Some(c) = p.m(&format!(r"(?:,| and|, and) (?:choose )?(up to )?{} (of )?(your opponent's |your )?(other )?", NUM)) else { break; };
                    let Some((mut f, h)) = filter(p) else { p.s = at; break; };
                    f.other = f.other || !c[5].is_empty();
                    let from = places(p).or_else(|| p.m(&format!(r"\s+(?:from|in) (?:(your opponent's|your) )?{}\b", ZW)).and_then(|z| zone_word(&z[2]).map(|k| vec![(whose(&z[1]), k)]))).or_else(|| if c[4].is_empty() { None } else { field_zone(h).map(|z| vec![(whose(&c[4]), z)]) });
                    let Some(from) = from else { p.s = at; break; };
                    let n = parse_num(&c[2])?;
                    steps.push(Step::ChooseFrom { from, filter: f, min: if c[1].is_empty() { n } else { 0 }, max: n, add: true });
                }
                if let Some(a) = act { steps.push(Step::Do(Target::Chosen, a)); }
                return Some(match per { Some(per) => amount_then(per, steps), None if steps.len() == 1 => steps.remove(0), None => Step::If(vec![], steps) });
            }
        }
        p.s = start;
    }
    // "it becomes hollowed until end of turn", "this unit becomes "blazing""
    if let Some(t) = subject(p, fx) {
        if let Some(c) = p.m(r#" becomes? "?\[?(hollowed|charging|blazing|engorged|successful|dominated)\]?"?(?: until (?:the )?end of (?:turn|that turn))?"#) { return Some(Step::Do(t, Act::Become(c[1].to_lowercase()))); }
        if let Some(s) = own::set_power(p, fx, t.clone()) { return Some(s); }
        if p.is(r" (?:does not|cannot|do not) \[?stand\]? (?:during|in) (?:your opponent's|their|the) next stand phase") { return Some(Step::Do(t, Act::Stats { mods: StatMods { flags: vec!["no_stand".into()], ..Default::default() }, dur: Duration::NextTurn, per: None, grant: vec![] })); }
        p.s = start;
    }
    None
}

pub(super) fn token_ok(name: &str, crest: bool) -> bool {
    // the token list is itself read with this parser: look only at the names
    static N: std::sync::OnceLock<Vec<(String, bool)>> = std::sync::OnceLock::new();
    N.get_or_init(|| {
        serde_json::from_str::<Vec<CardDataRecord>>(include_str!("../tokens.json")).unwrap_or_default().into_iter().map(|r| (r.name.to_lowercase(), r.card_type == CardType::Crest)).collect()
    }).iter().any(|(n, c)| n.replace('"', "'") == name.to_lowercase().replace('"', "'") && *c == crest)
}

/// The line in front of the next ability, when it is a name and not a sentence.
pub(super) fn trailing_label(body: &str) -> &str {
    let line = body.rsplit('\n').next().unwrap_or("");
    let t = line.trim();
    // on one line with the text it is only taken when it ends in a dash
    let cut = if body.contains('\n') { t } else { match t.rfind(". ") { Some(i) if t.ends_with('-') => t[i + 2..].trim(), _ => return "" } };
    let first = cut.chars().next();
    if cut.is_empty() || cut.len() > 46 || cut.ends_with(['.', ')', '"', '・', ',', ';', ':', '»']) || first.is_none_or(|c| !(c.is_uppercase() || c == '[' || c == '<' || c == '"')) || cut.starts_with('・') { return ""; }
    if cached(r"(?i)^\[?(?:cost|call cost)|\b(?:until|gets?|and|your|this|opponent)\b").is_match(cut) { return ""; }
    let at = body.rfind(cut).unwrap_or(body.len());
    &body[at..]
}

/// Glitter - "name": everything in its frame needs that vanguard (14.47.3).
pub(super) fn label_frame(l: &str) -> Vec<Cond> {
    let Some(c) = cached(r"(?i)^\[?glitter\]?\s*-\s*([\w' ]+)").captures(l) else { return vec![]; };
    vec![count(Side::Me, Zone::VC, CardFilter { name_has: vec![c[1].trim().to_lowercase()], words: vec!["glitter".into()], ..Default::default() }, Cmp::Ge, 1)]
}

pub(super) fn label_conds(l: &str) -> Vec<Cond> {
    if !cached(r"(?i)^\[?(?:white wings|black wings|darkness|unite|brave|oracle|dark device)\b").is_match(l) { return vec![]; }
    let t = l.trim_end_matches(['-', ' ']).to_string();
    keyword(&mut P { s: &t }).unwrap_or_default()
}

/// Lines that only name a rule the engine always applies.
pub(super) fn quiet_rule(kind: AbilityKind, body: &str) -> bool {
    let b = body.trim_start_matches(':').trim();
    kind == AbilityKind::Cont && [
        r"^\(hand\)?:\s*while you are paying the cost for \[stride\], this card may be discarded as a grade 3\.?$",
        r"^(?:you may have up to (?:ten|\d+) energy)\.?$",
        r"^(?:\(\w+\)\s*:?\s*)?this unit is considered to be (?:in )?.*\bnever\b$",
        r#"^(?:deck/drop|drop/deck|all zones)?:?\s*this card is (?:also )?regarded as ".+?"\.?$"#,
        r"^this card cannot be ridden, and cannot be normal called(?: to \(RC\))?(?: from hand)?\.?$",
        r"^(?:you cannot play this card|this card cannot be played)\.?$",
        // worlds: what the game itself knows about them
        r"^(?:order zone:)?\s*if your order zone only has world cards, the following effects are active according to the number of cards in your order zone\.\s*[・•]1 card ?[-‐] ?your world becomes dark night\.\s*[・•]2 or more cards ?[-‐] ?your world becomes abyssal dark night\.?$",
        r"^(?:the )?normal ride of this card from [^.]* also becomes a persona ride[.!]?$",
        r"^(?:the )?normal ride from [^.]* persona ride(?: too)?[.!]?$",
        r"^\[?dressup\]?\s*-\s*.+$",
        r"^\[?regalis piece\]?\.?$",
        r"^this card has <[^<>]+> as an additional race\.?$",
    ].iter().any(|r| cached(&format!("(?i){}", r)).is_match(b)) && (!b.to_lowercase().contains("persona ride") || persona_from(b).is_some() || persona_by(b).is_some())
}

/// "The normal ride of this card from a grade 3 with ... also becomes a persona ride."
pub(super) fn persona_from(line: &str) -> Option<CardFilter> {
    let mut p = P::new(line);
    p.m(r"(?:the )?normal ride of this card from (?:an? )?")?;
    let (f, _) = filter(&mut p)?;
    p.is(r" also becomes a persona ride[.!]?") .then_some(f)
}

/// "The normal ride from hand on this unit by a unit with a different card name is regarded as persona ride too."
pub(super) fn persona_by(line: &str) -> Option<CardFilter> {
    let mut p = P::new(line);
    p.m(r"(?:the )?normal ride from (?:hand on this unit by|hand of|this card by, or by this card on,) (?:an? )?")?;
    let mut f = if p.is(r"(?:unit|card) with a different card name\b") { CardFilter::default() } else { filter(&mut p)?.0 };
    if !p.is(r"(?: from this unit)?(?: on this unit)?(?: is regarded as persona ride too| also becomes a persona ride)[.!]?\s*$") { return None; }
    f.other_name = true;
    Some(f)
}

/// One-word abilities, written out as the rules define them (14.x).
pub(super) fn spell_out(body: &str) -> Option<String> {
    let mut p = P::new(body);
    let mut zones = String::new();
    while let Some(c) = p.m(r":?\s*(\((?:VC/RC|VC|RC|GC)\)|\[1/turn\])\s*") { zones.push_str(&c[1]); }
    p.is(r"[:\s]*");
    let c = p.m(r"(hollow|harmony|engorge|charge|blaze|afterimage|revelation\s*-?\s*(\((?:VC|RC|GC|VC/RC)\)))\s*\.?\s*$")?;
    Some(format!("{}:{}", zones, match c[1].to_lowercase().split([' ', '-']).next()? {
        "hollow" => "When this unit is placed on (RC), you may this unit becomes hollowed until end of turn, and at the end of that turn, retire this unit.".to_string(),
        "harmony" => "When your other unit is placed in the same column as this unit, harmonize it.".into(),
        "engorge" => "When this unit attacks, choose any number of your other rear-guards, and retire them. If you retired a unit, this unit becomes engorged until end of turn.".into(),
        "charge" => "When this unit is placed on (RC) by a card effect, you may this unit becomes charging until end of turn.".into(),
        "blaze" => "At the beginning of your attack step, if you have more rear-guards than your opponent, your vanguard becomes blazing until end of turn.".into(),
        "afterimage" => "When your opponent's card is put into their hand from their bind, if you have six or less cards in your hand, you may return this unit to your hand.".into(),
        _ => format!("When this unit is placed on {}, look at the top card of your deck, and you may put it into your soul. If you do, choose one of your [Stand] rear-guards, and [Rest] it.", c[2].trim()),
    }))
}

pub(super) const ZLIST: &str = r"(hand|deck|drop|soul|damage|bind|g zone|order zone|ride deck|crest zone|gauge|\((?:VC|RC|GC|VC/RC)\))";

pub(super) fn from_tags(s: &str) -> Vec<Zone> {
    match s.to_uppercase().as_str() { "(VC/RC)" => vec![Zone::VC, Zone::RC], _ => if s.eq_ignore_ascii_case("crest zone") { vec![Zone::Crest] } else { zone_word(s).into_iter().collect() } }
}

/// Timings beyond placing, attacking and hitting.
pub(super) fn more_triggers(p: &mut P) -> Option<Trigger> {
    let mut t = Trigger::default();
    let end = |p: &mut P, t: Trigger| p.is(r"\s*,\s*").then_some(t);
    if let Some(c) = p.m(r"at the (beginning|start|end) of (your|your opponent's|each|the)(?: player's)? (turn|end phase|attack step|main phase|battle phase|ride phase|stand phase)s?") {
        t.on = vec![match (c[1].eq_ignore_ascii_case("end"), c[3].to_lowercase().as_str()) { (true, "turn") | (false, "end phase") => "end_phase", (false, "turn" | "stand phase") => "turn_start", (false, "main phase") => "main_phase", (false, "battle phase") => "battle_phase", (false, "ride phase") => "ride_phase", (false, "attack step") => "attack_step", _ => return None }];
        t.any = true;
        if !matches!(c[2].to_lowercase().as_str(), "each" | "the") { t.when.push(Cond::EvMine(whose(&c[2]))); }
        return end(p, t);
    }
    if let Some(c) = p.m(r"at the (?:beginning|start) of the guard step of the battle (?:that )?(this unit|your vanguard|your unit|your )") {
        t.on = vec!["guard_step"];
        t.any = !c[1].to_lowercase().starts_with("this");
        if t.any { t.when.push(Cond::EvMine(Side::Me)); }
        if c[1].eq_ignore_ascii_case("your vanguard") { t.when.push(Cond::EvCardOn(vec![Zone::VC])); if p.is(" with ") { return None; } }
        if c[1].eq_ignore_ascii_case("your ") { let (f, h) = filter(p)?; t.when.push(Cond::EvCard(f)); if h == Head::Van { t.when.push(Cond::EvCardOn(vec![Zone::VC])); } }
        t.about_other = t.any;
        p.m(r" (?:was|is) attacked")?;
        return end(p, t);
    }
    if let Some(c) = p.m(r"at the end of the battle (?:when|that|in which) (?:your drive check|this unit's drive check) revealed (an?|two or more|one or more) ") {
        let n = if c[1].to_lowercase().starts_with("two") { 2 } else { 1 };
        let (f, _) = filter(p)?;
        t.on = vec!["battle_end"];
        t.any = true;
        t.when.extend([Cond::EvMine(Side::Me), Cond::BattleReveal { filter: f, n }]);
        return end(p, t);
    }
    if let Some(c) = p.m(r"at the end of the battle (?:that )?(?:this unit|it) (attacked|boosted)") {
        t.on = vec![if c[1].eq_ignore_ascii_case("attacked") { "battle_end" } else { "boost_end" }];
        if c[1].eq_ignore_ascii_case("attacked") { attacked(p, &mut t)?; }
        else { p.m(r" (?:an? |your )")?; let (f, h) = filter(p)?; t.when.push(Cond::EvBoosted { vg_only: h == Head::Van, filter: f }); }
        return end(p, t);
    }
    if let Some(c) = p.m(r"at the end of the battle (?:that )?(this unit|your vanguard) (?:was|is) attacked( by (?:an? |your opponent's )?)?") {
        t.on = vec!["battle_end"];
        t.any = true;
        t.when.push(Cond::EvMine(Side::Opp));
        t.when.push(Cond::AttackedIs { who: Side::Me, filter: if c[1].to_lowercase().starts_with("this") { CardFilter { is_self: true, ..Default::default() } } else { Default::default() } });
        if !c[1].to_lowercase().starts_with("this") { t.when.push(Cond::AttackingVanguard); }
        if !c[2].is_empty() { let (f, h) = filter(p)?; t.when.push(Cond::EvCard(f)); if h == Head::Van { t.when.push(Cond::EvCardOn(vec![Zone::VC])); } if h == Head::Rear { t.when.push(Cond::EvCardOn(vec![Zone::RC])); } }
        return end(p, t);
    }
    if p.is(r"when the unit armed with this card ") {
        t.any = true;
        t.about_other = true;
        t.when.push(Cond::EvHost);
        if p.is(r"attacks") { t.on = vec!["attack"]; } else if p.is(r"attack hits") { t.on = vec!["hit"]; } else { return None; }
        attacked(p, &mut t)?;
        return end(p, t);
    }
    p.m(r"when ")?;
    if p.is(r"you persona ride\b") { t.on = vec!["persona_ride"]; t.any = true; t.when.push(Cond::EvMine(Side::Me)); return end(p, t); }
    if p.is(r"you ride\b") && p.s.starts_with(',') { t.on = vec!["ride"]; t.any = true; t.when.push(Cond::EvMine(Side::Me)); return end(p, t); }
    if let Some(c) = p.m(r"(you|your opponent) plays? (?:an? )?") {
        t.on = vec!["played"];
        t.any = true;
        t.about_other = true;
        t.when.push(Cond::EvMine(whose(&c[1])));
        if !p.is(r"order(?: card)?\b") { let (f, _) = filter(p)?; t.when.push(Cond::EvCard(f)); }
        phase_word(p, &mut t);
        return end(p, t);
    }
    if p.is(r"(?:you are dealt damage|you take damage|a card is put into your damage)\b") { t.on = vec!["damaged"]; t.any = true; t.when.push(Cond::EvMine(Side::Me)); return end(p, t); }
    if let Some(c) = p.m(r"(?:an|the|your unit's|your rear-guard's) attack (hits|does not hit)( a vanguard| your vanguard)?(?: during your turn)?") {
        t.on = vec![if c[1].eq_ignore_ascii_case("hits") { "hit" } else { "not_hit" }];
        t.any = true;
        if c[0].to_lowercase().contains("your unit") { t.when.push(Cond::EvMine(Side::Me)); }
        if c[0].to_lowercase().contains("your rear") { t.when.extend([Cond::EvMine(Side::Me), Cond::EvCardOn(vec![Zone::RC])]); }
        if c[0].to_lowercase().contains("your vanguard") { t.when.push(Cond::EvMine(Side::Opp)); }
        if c[0].to_lowercase().contains("your turn") { t.when.push(Cond::MyTurn); }
        if !c[2].is_empty() { t.when.push(Cond::EvTarget { vg_only: true, filter: Default::default() }); }
        return end(p, t);
    }
    let mut who = Side::Me;
    let mut rear = false;
    if p.is(r"(?:this unit|this card|it)\b") {
    } else if let Some(c) = p.m(r"(?:(?:one|another) (?:or more )?of )?(your opponent's|your other|your|a|one or more)\s+") {
        t.any = true;
        t.about_other = true;
        let w = c[1].to_lowercase();
        who = whose(&w);
        let (mut f, h) = filter(p)?;
        if w.contains("other") || c[0].to_lowercase().contains("another") { f.other = true; }
        if w != "a" && !w.starts_with("one") { t.when.push(Cond::EvMine(who)); }
        t.when.push(Cond::EvCard(f));
        rear = h == Head::Rear;
        if h == Head::Van { t.when.push(Cond::EvCardOn(vec![Zone::VC])); }
        if h == Head::Guard { return None; }
    } else { return None; }
    p.is(r"\s+");
    if let Some(c) = p.m(r"is (operated|sung)\b") {
        t.on = vec![if c[1].eq_ignore_ascii_case("sung") { "sung" } else { "operated" }];
        if !t.any { t.zones = vec!["order"]; }
    } else if let Some(c) = p.m(r"(?:is |are |becomes? )?\[(stand|rest)\]") {
        t.on = vec![if c[1].eq_ignore_ascii_case("stand") { "stood" } else { "rested" }];
        if rear { t.when.push(Cond::EvCardOn(vec![Zone::RC])); }
    } else if let Some(c) = p.m(r"(?:is |are )(locked|unlocked|armed|bound)\b") {
        t.on = vec![match c[1].to_lowercase().as_str() { "locked" => "locked", "unlocked" => "unlocked", "armed" => "armed", _ => "put" }];
        if t.on[0] == "armed" { p.is(r" (?:to|with) (?:your vanguard|a vanguard|this unit)"); if !t.any { t.zones = vec!["VC"]; } }
        if t.on[0] == "put" { t.when.push(Cond::EvTo(vec![Zone::Bind])); if !t.any { t.zones = vec!["bind"]; } from_words(p, &mut t, rear)?; }
        if t.on[0] == "locked" && !t.any { t.zones = vec!["locked"]; }
    } else if let Some(c) = p.m(r#"becomes? "?\[?(engorged|hollowed|charging|blazing|successful)\]?"?"#) {
        t.on = vec!["became"];
        t.when.push(Cond::EvByWord(match c[1].to_lowercase().as_str() { "engorged" => "engorged", "hollowed" => "hollowed", "charging" => "charging", "blazing" => "blazing", _ => "successful" }));
    } else if let Some(c) = p.m(r"(?:is |are )(discarded|returned|put|placed)( face up)?\b") {
        let word = c[1].to_lowercase();
        t.on = vec!["put"];
        from_words(p, &mut t, rear && word != "discarded")?;
        let to = p.m(&format!(r" (?:in|on|to|into|onto)(?:to)? (?:your |their |the )?{}", ZLIST));
        from_words(p, &mut t, false)?;
        match (&to, word.as_str()) {
            (Some(z), _) => { let z = from_tags(&z[1]); if z.is_empty() || z.iter().any(|z| matches!(z, Zone::VC | Zone::RC | Zone::GC)) { return None; } if !t.any { t.zones = z.iter().map(|z| z.key()).collect(); } t.when.push(Cond::EvTo(z)); }
            (None, "discarded") => { if !t.any { t.zones = vec!["drop"]; } t.when.push(Cond::EvTo(vec![Zone::Drop])); if !t.when.iter().any(|c| matches!(c, Cond::EvFrom(_))) { return None; } if p.is(r" while paying the cost (?:for|of) \[stride\]") { t.on = vec!["discarded"]; t.when.retain(|c| !matches!(c, Cond::EvTo(_))); t.when.push(Cond::EvByWord("stride")); } }
            (None, "put") if p.is(r" on (?:the )?(?:top|bottom) of (?:your|the) deck") => return None,
            _ => return None,
        }
    } else if p.is(r"is placed (?:on \(RC\) )?in the same column as this unit\b") {
        t.on = vec!["placed"];
        t.when.push(Cond::EvCard(CardFilter { same_column: true, ..Default::default() }));
        t.when.push(Cond::EvCardOn(vec![Zone::VC, Zone::RC]));
    } else if p.is(r"is retired\b") {
        t.on = vec!["retired"];
        if !t.any { t.zones = vec!["drop"]; }
        if rear { t.when.push(Cond::EvFromTag("RC")); }
    } else { return None; }
    // "due to an effect from one of your cards", "by the effect of your card"
    if p.is(r" (?:due to|by) (?:an effect from one of your cards|(?:the |an )?(?:effects?|abilit(?:y|ies)) of (?:your cards?|one of your cards)|this unit's (?:effect|ability))") { t.when.push(Cond::EvCause(Some(Side::Me), Default::default())); }
    else if p.is(r" (?:due to|by) (?:an effect from one of your opponent's cards|(?:the |an )?(?:effects?|abilit(?:y|ies)) of your opponent's cards?)") { t.when.push(Cond::EvCause(Some(Side::Opp), Default::default())); }
    else { cause(p, &mut t)?; }
    phase_word(p, &mut t);
    if p.is(r" during your opponent's turn") { t.when.push(Cond::OppTurn); }
    let _ = who;
    end(p, t)
}

fn from_words(p: &mut P, t: &mut Trigger, rear: bool) -> Option<()> {
    if let Some(c) = p.m(&format!(r" from (?:your |their |the )?{}(?: or (?:your )?{})?", ZLIST, ZLIST)) {
        let mut v = from_tags(&c[1]);
        if !c[2].is_empty() { v.extend(from_tags(&c[2])); }
        t.when.push(Cond::EvFrom(v));
    } else if rear { t.when.push(Cond::EvFrom(vec![Zone::RC])); }
    Some(())
}

/// V-series activation words in front of an ability (rules 14.2).
pub(super) fn keyword(p: &mut P) -> Option<Vec<Cond>> {
    let c = p.m(r"\[?(brave|oracle|ritual(?: ?[xＸ]\b)?|unite|thunderstrike|darkness|dark device|white wings|black wings|powerful|shinken hissatsu)\]?(?:\s*-\s*|\s+)?(?:(\d+)|\((\d+)\)|(first|second|third|fourth|fifth)( or more)?(?: battle)?)?\s*(?::|(?:\s*$)|(?:,\s*))?")?;
    let n = || c[2].parse::<usize>().or(c[3].parse::<usize>()).ok();
    let g1 = CardFilter { grade_min: Some(1), grade_max: Some(1), ..Default::default() };
    // cards lying there face down count as not there
    let bound = |odd: bool| CardFilter { odd_grade: Some(odd), face_up: Some(true), ..Default::default() };
    let wings = |odd: bool| vec![count(Side::Me, Zone::VC, CardFilter { name_has: vec!["alestiel".into()], ..Default::default() }, Cmp::Ge, 1), count(Side::Me, Zone::Bind, bound(odd), Cmp::Ge, 1), count(Side::Me, Zone::Bind, bound(!odd), Cmp::Eq, 0)];
    if c[1].to_lowercase().ends_with(['x', 'ｘ']) { return Some(vec![]); }
    Some(match c[1].to_lowercase().as_str() {
        "brave" => vec![count(Side::Me, Zone::Hand, Default::default(), Cmp::Le, 3)],
        "oracle" => vec![count(Side::Me, Zone::Hand, Default::default(), Cmp::Ge, 5)],
        "ritual" => vec![count(Side::Me, Zone::Drop, g1, Cmp::Ge, n()?)],
        "unite" => vec![Cond::TurnCards { verb: "called", filter: Default::default(), n: 2, cmp: Cmp::Ge }],
        "thunderstrike" => vec![count(Side::Opp, Zone::Bind, Default::default(), Cmp::Ge, n()?)],
        "darkness" => vec![Cond::TurnDid("soul", true)],
        "dark device" => vec![count(Side::Opp, Zone::Field, CardFilter { rest: Some(false), same_column: true, ..Default::default() }, Cmp::Eq, 0)],
        "shinken hissatsu" => vec![count(Side::Me, Zone::Damage, Default::default(), Cmp::Ge, 3)],
        "powerful" => vec![count(Side::Me, Zone::Soul, Default::default(), Cmp::Eq, 0)],
        "white wings" => wings(true),
        "black wings" => wings(false),
        _ => return None,
    })
}

/// "Perform all of the effects below according to the number of X": "・3 or more - ..."
pub(super) fn ladder(p: &mut P, after: &str) -> Option<(Per, Vec<(i64, String)>)> {
    let start = p.s;
    let mut go = || {
        p.m(r"(?:perform|activate) (?:all of )?(?:the )?(?:following|effects below|following effects)(?: effects)? (?:according to|depending on|based on|for) (?:the number of )?")?;
        let per = amount_of(p)?;
        if !p.done() { return None; }
        let mut v = Vec::new();
        for o in after.split(['・', '•']).map(str::trim).filter(|o| !o.is_empty()) {
            let c = cached(&format!(r"(?is)^{}(?: cards?| units?)? or (?:more|greater)(?: cards?| units?| attacks?| times?)?\s*[-:,]?\s*(.+)$", NUM)).captures(o)?;
            v.push((parse_num(&c[1])? as i64, c[2].to_string()));
        }
        (!v.is_empty()).then_some((per, v))
    };
    let r = go();
    if r.is_none() { p.s = start; }
    r
}

/// overDress - "Trickstar"; XoverDress - One "Trickstar" and two or more <Prayer Dragon> with ...
pub(super) fn dress_rule(s: &str) -> Option<Vec<(CardFilter, usize)>> {
    let mut p = P { s };
    let mut v = Vec::new();
    loop {
        let n = p.m(&format!(r"{}(?: or more)? ", NUM)).and_then(|c| parse_num(&c[1])).unwrap_or(1);
        let (f, _) = filter(&mut p)?;
        v.push((f, n));
        if p.is(r"\s+and ") { continue; }
        p.is(r"\s*\(.*$");
        return p.done().then_some(v);
    }
}
