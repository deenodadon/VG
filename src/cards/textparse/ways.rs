//! "do this or do that", "call it if it is a unit card", and the misprints of the official feed.
use super::*;

/// Lines of the official list whose square brackets do not match: one of them is missing, stands too
/// early, or is one too many. Lines in order are left alone.
pub(super) fn mend_brackets(s: &str) -> String {
    let broken = |l: &str| {
        let (mut open, mut low) = (0i32, 0);
        for c in l.chars() { match c { '[' => open += 1, ']' => { open -= 1; low = low.min(open); } _ => {} } }
        open != 0 || low < 0
    };
    if !broken(s) && !s.contains('\n') { return s.to_string(); }
    s.split('\n').map(|l| {
        let mut l = l.to_string();
        for (re, to) in [
            // "[Soul-Blast 1]0], you and your opponent": ten
            (r"(?i)\[((?:counter|soul|energy)-blast \d)\](\d)\]", "[$1$2]"),
            // "[COST][Rest] another rear-guard], look"
            (r"(?i)\[COST\]\[Rest\] ([^\[\],.\n]+\])", "[COST][[Rest] $1"),
            // "[COST][Soul-Blast 1] Gem card]", "[Soul-Blast 3]-normal units]", "[Soul-Blast 1]"Purple Trapezist"]"
            (r#"(?i)\[((?:counter|soul|energy)-blast \d+)\] ?-? ?((?:\w+ (?:cards?|units?)|"[^"\n]+")(?: & [^\[\]\n]+)?\])"#, "[$1 $2"),
            // "[COST][Counter-Blast 1], retire this unit], and"
            (r"(?i)(\[COST\]\[[^\[\]\n]+)\], ([^\[\],.\n]+\])", "$1 & $2"),
            // "[COST][Counter-Blast 1]], search"
            (r"\]\],", "],"),
            // "reduced by [Counter-Blast 1 for each", "[Soul-Charge 1, choose"
            (r"(?i)\[((?:counter|soul|energy)-blast \d+) for each ", "[$1] for each "),
            (r"(?i)\[((?:counter|soul|energy)-charge \d+)(,|\.| and )", "$1$2"),
            // "and Counter-Charge 1]."
            (r"(?i)(\band |, )((?:counter|soul|energy)-charge \d+)\]", "$1$2"),
            // "one card named "Knight of Transcience, Maredream], call it"
            (r#"(?i)(\bnamed "[^"\[\]\n]+)\]"#, "$1\""),
        ] {
            if !broken(&l) { break; }
            l = cached(re).replace_all(&l, to).into_owned();
        }
        l
    }).collect::<Vec<_>>().join("\n")
}

/// One more round of spelling: slips that stand in the official card list.
pub(super) fn misprints(t: &str) -> String {
    let t = &sub(t, r"(?i)\bgrade (\d) or (\d) (card|unit)", "grade $1 or grade $2 $3");
    let mut s = t.to_string();
    for (re, to) in [
        (r"(?i)\b(this|that) units gets\b", "$1 unit gets"),
        (r"(?i)\b(this unit|that unit|it) (?:gts|gains) ((?:power|drive|critical|shield) ?[+-])", "$1 gets $2"),
        (r"(?i)\bbegg?ininn?g\b|\bbeginninng\b", "beginning"),
        (r"(?i)\bseperate\b", "separate"),
        (r"(?i)\bseparate RC\b", "separate (RC)"),
        (r"(?i)\b(power|critical|shield|drive) ?\*(\d)", "$1+$2"),
        (r"(?i)\bifyou\b", "if you"),
        (r"(?i)\bfrom amont them\b", "from among them"),
        (r"(?i)\bif you hand has\b", "if your hand has"),
        (r"(?i)\bup to to\b", "up to"),
        (r"(?i)\buntil end turn\b", "until end of turn"),
        (r"(?i)\buntil (?:the )?end of (?:the |your )opponent next turn\b", "until end of your opponent's next turn"),
        (r"(?i)\bif it it is\b", "if it is"),
        (r"(?i)\bput in into\b", "put it into"),
        (r"(?i)\byou have an? (<[^<>]+>) heart card\b", "your heart card is $1"),
        (r#"(?i)"(boost|intercept) ""#, "\"$1\""),
        (r"(?i)\bshuffle it\b", "shuffle your deck"),
        (r"(?i)\b(return this unit) to deck\b", "$1 to your deck"),
        // "Counter-charge 1/Soul-charge 1": both
        (r"(?i)\b((?:counter|soul|energy)-charge \d+) ?/ ?((?:counter|soul|energy)-charge \d+)\b", "$1, $2"),
        // "[COST][Counter-Blast 1] & [Soul-Blast 1], ..."
        (r"(?i)\[COST\]\[((?:counter|soul|energy)-blast \d+)\] ?& ?\[((?:counter|soul|energy)-blast \d+)\]", "[COST][$1 & $2]"),
        // "[COST][Rest] this unit], ...": an opening bracket is missing
        (r"(?i)(\[COST\]|\)(?:\[1/turn\])?:)\[rest\] (this (?:unit|card)(?:(?: &|, and) [^\[\]\n]+)?|(?:two|three) [^\[\]\n]+)\]", "$1[[Rest] $2]"),
        (r"(?i)(\[COST\]\[\[rest\] [^\[\]\n]+)\] ?& (discard a card from your hand\])", "$1 & $2"),
        // "choose a rear-guard in your opponent's front row"
        (&format!(r"(?i)\b(choose|retire|bind|and) (up to )?{} (rear-guard|unit)s? in your opponent's (front|back) row\b(?: and back row)?", NUM), "$1 $2${3} of your opponent's $5 row ${4}s"),
    ] {
        // a unit in each row is something else
        if re.contains("back row)?") && cached(r"(?i)in your opponent's front row and back row").is_match(&s) { continue; }
        s = cached(re).replace_all(&s, to).into_owned();
    }
    s
}

fn title(s: &str) -> String {
    let s = s.trim().trim_end_matches('.');
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// "Counter-charge 1 or Soul-charge 1": the player takes one of two whole actions.
pub(super) fn or_else(p: &mut P, fx: &mut Fx, was: &Fx, first: &str, a: Step) -> Step {
    let at = p.s;
    let words = &first[..first.len() - at.len()];
    let whole = |s: &str| if cached(r"(?i)\b(?:draw|charge|call|put|discard|retire|bind|return|deal|stand|rest)\b").is_match(s) { title(s) } else { String::new() };
    if !p.is(r"\s+or ") { return a; }
    let from = p.s;
    let mut f2 = if matches!(a, Step::Do(..)) { was.clone() } else { fx.clone() };
    f2.chosen = was.chosen;
    let b = step(p, &mut f2);
    if let Some(b) = b {
        // "... or draw a card, and": more than two ways, or words that belong to both, are not read here
        if ends(p) && !cached(r"(?i)^\s*,? or ").is_match(p.s) {
            let (la, lb) = (whole(words), whole(&from[..from.len() - p.s.len()]));
            if !la.is_empty() && !lb.is_empty() {
                fx.chosen = fx.chosen && f2.chosen;
                return Step::OneOf(vec![(la, vec![a]), (lb, vec![b])]);
            }
        }
    }
    p.s = at;
    a
}

/// "call it to (RC) if it is a unit card, and put it into your hand if it is a normal order"
pub(super) fn if_it_is(p: &mut P, fx: &mut Fx, a: Step) -> Step {
    let at = p.s;
    let on_it = |s: &Step| match s { Step::Do(Target::Chosen, _) | Step::OneOf(_) => true, _ => false };
    let kind = |p: &mut P| -> Option<Vec<Cond>> {
        let here = p.s;
        if p.is(r"\s+if (?:(?:it|that card) (?:isn't|is not)(?: (?:one|an? unit card))?|not)\b") { if ends(p) || p.done() { return Some(vec![]); } p.s = here; return None; }
        p.m(r"\s+if (?:it|that card) is (?:an? )?")?;
        let (f, _) = filter(p)?;
        (ends(p) && !f.of_place()).then(|| vec![Cond::Picked(f)])
    };
    if !on_it(&a) { return a; }
    if let Some(k) = kind(p).filter(|k| !k.is_empty()) {
        let here = p.s;
        if p.is(r"\s*,? (?:and|or) ") || p.is(r"\s*, ") {
            let mut f2 = fx.clone();
            if let Some(b) = step(p, &mut f2) {
                if let (true, Some(mut k2)) = (on_it(&b), kind(p)) {
                    // every way that holds is carried out, so "if it isn't" has to say so
                    if k2.is_empty() { k2 = k.iter().cloned().map(|c| Cond::Not(Box::new(c))).collect(); }
                    return Step::Branch(vec![(k, vec![a]), (k2, vec![b])]); }
            }
        }
        p.s = here;
        return Step::If(k, vec![a]);
    }
    p.s = at;
    a
}

/// "cannot be retired by your opponent's effects", "can attack from the back row": as a [CONT] says it, for a time.
pub(super) fn more_powers(p: &mut P, fx: &mut Fx, t: &Target) -> Option<Step> {
    let start = p.s;
    let give = |f: &str, dur| Some(Step::Do(t.clone(), Act::Stats { mods: StatMods { flags: vec![f.into()], ..Default::default() }, dur, per: None, grant: vec![] }));
    if p.is(r"performs drive checks\b") { if let Some(d) = late(p).or(fx.dur) { return give("drive_checks", d); } p.s = start; return None; }
    if p.is(r"cannot be unlocked during (?:your opponent's|their|the) next end phase\b") { return Some(Step::Do(t.clone(), Act::KeepLocked)); }
    if p.is(r"cannot be retired from \(RC\) by card effects\b") { if let Some(d) = late(p).or(fx.dur) { return give("no_retire_any", d); } { p.s = start; return None; } }
    if let Some(c) = p.m(r"battles (every unit in your opponent's front row|all of your opponent's units in the front row|all of your opponent's front row units|all of your opponent's units)(?: in one attack)?\b") {
        if p.s.starts_with(" in ") { p.s = start; return None; }
        if let Some(d) = late(p).or(fx.dur) { return give(if c[1].to_lowercase().contains("front") { "battle_front" } else { "battle_all" }, d); }
        { p.s = start; return None; }
    }
    let text = format!(" {}", p.s);
    let mut q = P { s: &text };
    // the end of the time may follow
    let cut = cached(r"(?i) until (?:the )?end of (?:(?:that|the) battle|(?:that |this |the )?turn|your opponent's next turn)").find(&text).map(|m| m.start());
    let short = cut.map(|e| text[..e].to_string());
    let mut m = powers(&mut q);
    if m.is_none() { if let Some(s) = &short { let mut q2 = P { s }; m = powers(&mut q2).filter(|_| q2.done()); if m.is_some() { q.s = &text[s.len()..]; } } }
    let Some(m) = m else { { p.s = start; return None; } };
    if m.base_power.is_some() || m.base_critical.is_some() { { p.s = start; return None; } }
    p.s = &p.s[p.s.len() - q.s.len()..];
    let Some(dur) = late(p).or(fx.dur) else { { p.s = start; return None; } };
    // "no_hit" is for the current battle
    Some(Step::Do(t.clone(), Act::Stats { mods: m, dur, per: None, grant: vec![] }))
}

/// A place cards are picked from: "your hand", "your rear-guards", "circle other than (VC)".
fn one_place(p: &mut P) -> Option<Zone> {
    if p.is(r"(?:your |the )?(?:rear-guards|\(RC\)|circles? other than \(VC\))") { return Some(Zone::RC); }
    if p.is(r"(?:your |the )?deck\b") { return Some(Zone::Deck); }
    let c = p.m(&format!(r"(?:your |the )?{}\b", ZW))?;
    zone_word(&c[1])
}

/// " each from your hand, drop, and soul"
fn each_place(p: &mut P) -> Option<Vec<Zone>> {
    let at = p.s;
    p.m(r"\s+each from ")?;
    let mut v = vec![];
    loop {
        let Some(z) = one_place(p) else { p.s = at; return None; };
        v.push(z);
        let here = p.s;
        if !p.is(r"(?:, and |, | and )") { break; }
        let mut q = P { s: p.s };
        if one_place(&mut q).is_none() { p.s = here; break; }
    }
    if v.len() < 2 { p.s = at; return None; }
    Some(v)
}

/// The same pick, so many times as many.
fn times(s: &mut Step, per: &Per) -> bool {
    let of = |n: usize| if n == 1 { per.clone() } else { Per { parts: vec![], what: Counted::Times(n, Box::new(per.clone())), div: 1, plus: 0, max: None } };
    let new = match s {
        Step::If(c, v) if c.is_empty() => { for x in v.iter_mut() { if matches!(x, Step::Choose { .. } | Step::ChooseFrom { .. } | Step::Search { .. } | Step::FromLooked { .. } | Step::FromMoved { .. } | Step::If(..)) { return times(x, per); } } return false; }
        Step::Choose { min, max, .. } | Step::ChooseFrom { min, max, .. } | Step::FromMoved { min, max, .. } => { if *max >= 50 { return false; } let n = *max; if *min == n { *min = SAME; } else if *min != 0 { return false; } *max = SAME; n }
        Step::Search { max, .. } | Step::FromLooked { max, .. } => { if *max >= 50 { return false; } let n = *max; *max = SAME; n }
        _ => return false,
    };
    let inner = s.clone();
    *s = Step::If(vec![], vec![Step::Amount(of(new)), inner]);
    true
}

/// "choose one of your rear-guards for each face up card in your G zone"
pub(super) fn for_each_tail(p: &mut P, s: Step) -> Step {
    let at = p.s;
    if !cached(r"(?i)^,?\s+for (?:each|every) ").is_match(p.s) { return s; }
    // after a comma it belongs to what comes next, if anything does
    let comma = p.s.starts_with(',');
    let mut more = s.clone();
    if let Some(Some(per)) = per_each(p) { if (if comma { p.done() || p.s.trim() == "." } else { ends(p) || p.done() }) && times(&mut more, &per) { return more; } }
    p.s = at;
    s
}

/// "For each card returned, choose a card from your hand, and discard it": all of it, again and again.
pub(super) fn again_and_again(p: &mut P, fx: &mut Fx) -> Option<Step> {
    let at = p.s;
    if !cached(r"(?i)^for (?:each|every) ").is_match(p.s) { return None; }
    let mut q = P { s: p.s };
    let mut f2 = fx.clone();
    let simple = step(&mut q, &mut f2);
    if matches!(simple, Some(Step::Do(..))) || simple.is_some() && (q.done() || q.s.trim() == ".") { return None; }
    let per = lead_each(p)?;
    let mut f2 = fx.clone();
    if let Some((v, false)) = sentence(p, &mut f2, "") {
        if !v.is_empty() && by_hand(&v).is_none() { *fx = f2; return Some(Step::Repeat(per, v)); }
    }
    p.s = at;
    None
}

/// The other player's cards stay silent when they are called: "... do not activate from this call".
pub(super) fn silent_call(s: &str) -> Option<Side> {
    let c = cached(r"(?i)^[\s,]*(?:and )?(your opponent's cards?'?s?|your cards?'?s?|their|its) AUTO abilities do not activate from this call\s*\.?\s*$").captures(s)?;
    Some(if c[1].to_lowercase().contains("opponent") { Side::Opp } else { Side::Me })
}

fn cheap(p: &mut P, fx: &mut Fx) -> Option<Step> {
    let start = p.s;
    let kind = |s: &str| match s.trim().to_lowercase().as_str() { "act" => Some(AbilityKind::Act), "auto" => Some(AbilityKind::Auto), _ => None };
    let digit = |s: &str| match s { "①" => Some(1), "②" => Some(2), s => s.parse::<usize>().ok().or(match s { "one" => Some(1), "two" => Some(2), _ => None }) };
    let d = { let d = duration(p); if d.is_some() { p.is(r",\s*"); } d };
    const WHOSE: &str = r"(that (?:unit|card)'s|that ability|this unit's)";
    let mut got = None;
    if let Some(c) = p.m(&format!(r"reduce the (?:(next) )?(?:\[?(counter|soul)-blast\]? )?costs? (?:you pay (?:for )?|of ){}(?: original)?(?: (auto|act))?(?: abilit(?:y|ies))? by (?:\[(counter|soul)-blast (\d)\]|(\d|①|②|one|two);?)", WHOSE)) {
        let w = if c[2].is_empty() { &c[5] } else { &c[2] };
        if !w.is_empty() && !c[3].to_lowercase().contains("ability") { got = Some((c[3].to_lowercase().starts_with("this"), w.to_lowercase(), !c[1].is_empty(), kind(&c[4]), digit(if c[6].is_empty() { &c[7] } else { &c[6] })?)); }
    } else if let Some(c) = p.m(r"the cost of (that (?:unit|product|card)'s|this unit's) original (act|auto|operate) abilit(?:y|ies) is reduced by \[(counter|soul)-blast (\d)\]") {
        if !c[2].eq_ignore_ascii_case("operate") { got = Some((c[1].to_lowercase().starts_with("this"), c[3].to_lowercase(), false, kind(&c[2]), digit(&c[4])?)); }
    }
    let Some((me, what, next, kind, n)) = got else { p.s = start; return None; };
    let dur = late(p).or(d).or(fx.dur)?;
    Some(Step::Do(if me { Target::This } else { it_target(fx) }, Act::Cheaper { what: if what.starts_with('c') { "cb" } else { "sb" }, n, next, kind, dur }))
}

/// Picks of more than one kind, in one breath.
pub(super) fn more_ways(p: &mut P, fx: &mut Fx) -> Option<Step> {
    let start = p.s;
    if let Some(s) = cheap(p, fx) { return Some(s); }
    if let Some(s) = rules_made(p, fx) { return Some(s); }
    if let Some(c) = p.m(&format!(r"choose (up to )?{} cards? (?:at random )?from your( opponent's)? hand( at random)?", NUM)) {
        if c[0].to_lowercase().contains("at random") { fx.chosen = true; return Some(Step::Random { who: if c[3].is_empty() { Side::Me } else { Side::Opp }, n: parse_num(&c[2])? }); }
        p.s = start;
    }
    if p.is(r"\[stride\] this card on your \(vc\) from face down\b") { return Some(Step::StrideSelf); }
    if p.is(r"(?:switch|swap) all of your opponent's rear-guards between the front and back rows\b") { return Some(Step::SwitchRows); }
    // "draw up to the same number of cards as ..."
    if p.is(r"(?:you )?draw up to the same number of cards") { let per = as_many_as(p)?; return Some(seq(vec![Step::Amount(per), Step::May("draw that many cards".into(), vec![Step::Draw(SAME)])])); }
    // "[Soul-Blast] all of the cards from your soul", "[Soul-Blast] any number of cards"
    if let Some(c) = p.m(r"\[?soul-blast\]? (all of the cards from your soul|any number of cards)\b") {
        fx.chosen = true;
        return Some(seq(vec![Step::Choose { who: Side::Me, zone: Zone::Soul, filter: Default::default(), min: if c[1].to_lowercase().starts_with("all") { 99 } else { 0 }, max: 99 }, Step::Do(Target::Chosen, Act::To(Dest::Drop))]));
    }
    // "you and your opponent reveal the top card": each does it
    if let Some(c) = p.m(r"(?:both )?(you and your opponent|all fighters)(?: each)? (choose|reveal|put|return|discard|retire|bind) ") {
        // "put them into soul": the cards just chosen, each to its owner's zone
        if cached(r"(?i)^(?:them|it|those cards)\b").is_match(p.s) {
            if !fx.chosen { p.s = start; return None; }
            let text = format!("{} {}", c[2], p.s);
            let mut q = P { s: &text };
            let s = step(&mut q, fx)?;
            p.s = &p.s[p.s.len() - q.s.len()..];
            return Some(s);
        }
        let rest = sub(p.s, r"(?i)\b(?:your and your opponent's|your own|their own|their|one of your own)\b", "your");
        let text = format!("{} {}", c[2], rest);
        // each part of the sentence is done by both, one player after the other
        let mut q = P { s: &text };
        let mut f2 = fx.clone();
        f2.chosen = false;
        if let Some((v, false)) = sentence(&mut q, &mut f2, "") {
            if by_hand(&v).is_none() && !v.is_empty() { p.s = ""; fx.chosen = true; return Some(seq(vec![Step::Apart(v.clone()), Step::Opp(vec![Step::Apart(v)])])); }
        }
        p.s = start;
        return None;
    }
    if cached(r"(?i)^choose (?:up to )?the same number of ").is_match(p.s) { return same_in_middle(p, fx); }
    let c = p.m(&format!(r"(choose|search your deck for|search for|return|call|put|reveal|bind|retire) (?:(up to )?{}|(any number of))(?: of)? ", NUM))?;
    let verb = c[1].to_lowercase();
    let n = if c[4].is_empty() { parse_num(&c[3])? } else { 99 };
    let upto = !c[2].is_empty() || verb.starts_with("search") || n == 99;
    let looked = |p: &mut P| p.is(r"\s+from among (?:them|those cards|the revealed cards)\b");
    let from_one = |p: &mut P| -> Option<Zone> { let at = p.s; p.m(r"\s+(?:from|in) ")?; let z = one_place(p); if z.is_none() { p.s = at; } z };
    let pick = |f: CardFilter, z: Option<Zone>, n: usize, upto: bool| -> Step {
        match z {
            None => Step::FromMoved { verb: "looked", filter: f, min: if upto { 0 } else { n }, max: n },
            Some(Zone::Deck) => Step::Search { filter: f, max: n, zones: vec![Zone::Deck] },
            Some(z) => Step::ChooseFrom { from: vec![(Side::Me, z)], filter: f, min: if upto { 0 } else { n }, max: n, add: false },
        }
    };
    // what is done with them when the sentence starts with that
    let finish = |p: &mut P, fx: &mut Fx, mut v: Vec<Step>| -> Option<Step> {
        fx.chosen = true;
        let act = match verb.as_str() {
            "call" => Some(Act::Call(call_dest(p)?)),
            "return" | "put" => Some(if p.is(r"\s+to (?:your |the )?deck\b") { Act::ShuffleIn } else { Act::To(dest(p)?) }),
            "reveal" => Some(Act::To(Dest::Reveal)), "bind" => Some(Act::To(Dest::Bind)), "retire" => Some(Act::Retire),
            _ => None,
        };
        v.extend(act.map(|a| Step::Do(Target::Chosen, a)));
        Some(if v.len() == 1 { v.remove(0) } else { seq(v) })
    };
    let here = p.s;
    // "from your drop or face up damage cards"
    if verb == "choose" || verb.starts_with("search") {
        if let Some((mut f, _)) = filter(p) {
            if let Some(c) = p.m(r"\s+from your (hand|drop|soul|bind) or face up (?:damage cards|cards in your damage)\b") {
                if f.face_up.is_none() && f.kind != Some(Kind::GUnit) {
                    let z = zone_word(&c[1])?;
                    if z == Zone::Drop || z == Zone::Soul {
                        f.face_up = Some(true);
                        fx.chosen = true;
                        return Some(Step::ChooseFrom { from: vec![(Side::Me, z), (Side::Me, Zone::Damage)], filter: f, min: if upto { 0 } else { n }, max: n, add: false });
                    }
                }
            }
        }
        p.s = here;
    }
    // "up to one grade 2, grade 1 and grade 0 card": one of each
    if let (1, true, Some(c)) = (n, upto, p.m(r"grade (\d)((?:(?:, and|,| and) (?:up to one )?grade \d)+)")) {
        let mut g: Vec<i32> = cached(r"\d").find_iter(&c[0]).filter_map(|m| m.as_str().parse().ok()).collect();
        g.sort_unstable();
        g.dedup();
        let k = g.len();
        if k as i32 == g[k - 1] - g[0] + 1 {
            let rest = p.s.trim_start();
            let plain = rest.starts_with(',') || cached(r"(?i)^from ").is_match(rest);
            let text = if plain { p.s.to_string() } else { rest.to_string() };
            let mut q = P { s: &text };
            let f = if plain { Some(CardFilter::default()) } else { filter(&mut q).map(|x| x.0) };
            if let Some(mut f) = f {
                p.s = &p.s[p.s.len() - q.s.len()..];
                f.grade_min = Some(g[0]);
                f.grade_max = Some(g[k - 1]);
                f.distinct = Some(Distinct::Grades);
                let z = if verb == "search your deck for" { Some(Some(Zone::Deck)) } else if looked(p) { Some(None) } else { from_one(p).map(Some) };
                if let Some(z) = z { return finish(p, fx, vec![pick(f, z, k, true)]); }
            }
        }
        p.s = here;
    }
    // "a rear-guard each from your front row and back row", "up to one each of your vanguards and rear-guards"
    if let (Some(c), "choose") = (p.m(r"(rear-guard|unit)s? (?:each )?from your( opponent's)? front row and (?:your )?back row\b"), verb.as_str()) {
        let who = if c[2].is_empty() { Side::Me } else { Side::Opp };
        let row = |f: bool| Step::Choose { who, zone: if c[1].to_lowercase().starts_with('r') { Zone::RC } else { Zone::Field }, filter: CardFilter { front: Some(f), ..Default::default() }, min: if upto { 0 } else { n }, max: n };
        fx.chosen = true;
        return Some(seq(vec![row(true), Step::Also(Box::new(row(false)))]));
    }
    // "one each of your units with "A", "B", "C" in their card names"
    if let (Some(c), "choose") = (p.m(r#"each of your (unit|rear-guard)s with ("[^"]+"(?:, (?:and )?"[^"]+"| and "[^"]+")+) in (?:its|their) card names?"#), verb.as_str()) {
        let zone = if c[1].eq_ignore_ascii_case("unit") { Zone::Field } else { Zone::RC };
        let mut all = quoted(&c[2]).into_iter().map(|w| Step::Choose { who: Side::Me, zone, filter: CardFilter { name_has: vec![w], ..Default::default() }, min: if upto { 0 } else { n }, max: n });
        let mut v: Vec<Step> = all.next().into_iter().collect();
        v.extend(all.map(|s| Step::Also(Box::new(s))));
        fx.chosen = true;
        return Some(seq(v));
    }
    if verb == "choose" && p.is(r"each of your vanguards and rear-guards\b") {
        let one = |z| Step::Choose { who: Side::Me, zone: z, filter: Default::default(), min: if upto { 0 } else { n }, max: n };
        fx.chosen = true;
        return Some(seq(vec![one(Zone::VC), Step::Also(Box::new(one(Zone::RC)))]));
    }
    p.s = here;
    let (f, _) = filter(p)?;
    // "two cards each from their rear-guards, hand, and drop"
    if let Some(z) = each_place(p) {
        let mut v = vec![pick(f.clone(), Some(z[0]), n, upto)];
        v.extend(z[1..].iter().map(|z| Step::Also(Box::new(pick(f.clone(), Some(*z), n, upto)))));
        return finish(p, fx, v);
    }
    // "a normal unit and a trigger unit from your drop", "up to one X or up to one Y from among them"
    let z1 = { let z = if looked(p) { Some(None) } else { from_one(p).map(Some) }; z };
    if let Some(c) = p.m(&format!(r"(?:,? (and|or) |,\s*)(?:choose )?(up to )?(?:{} )?", NUM)) {
        let or = c[1].eq_ignore_ascii_case("or");
        let k = if c[3].is_empty() { n } else { parse_num(&c[3])? };
        if let Some((f2, _)) = filter(p).filter(|x| format!("{:?}", x.0) != format!("{:?}", CardFilter::default())) {
            let each = p.is(r" each\b");
            let z2 = if verb == "search your deck for" { Some(Some(Zone::Deck)) } else if looked(p) { Some(None) } else { from_one(p).map(Some) };
            if let Some(z2) = z2 {
                let z1 = z1.unwrap_or(z2);
                if !(c[1].is_empty()) && f.distinct.is_none() && f2.distinct.is_none() {
                    if or && k == n && z1 == z2 && !each && n < 50 { return finish(p, fx, vec![pick(CardFilter { any_of: vec![f, f2], ..Default::default() }, z1, n, upto)]); }
                    if !or && n < 50 { return finish(p, fx, vec![pick(f, z1, n, upto), Step::Also(Box::new(pick(f2, z2, k, upto && (!c[2].is_empty() || c[3].is_empty())))) ]); }
                }
            }
        }
    }
    p.s = start;
    None
}

/// "up to the same number of X as Y from among them": the number stands in the middle
fn same_in_middle(p: &mut P, fx: &mut Fx) -> Option<Step> {
    let c = p.m(r"choose (up to )?the same number of ")?;
    let (f, _) = filter(p)?;
    let per = as_many_as(p)?;
    let z = if p.is(r"\s+from among (?:them|those cards|the revealed cards)\b") { None } else { p.m(r"\s+(?:from|in) ")?; Some(one_place(p)?) };
    fx.chosen = true;
    let pick = match z {
        None => Step::FromMoved { verb: "looked", filter: f, min: if c[1].is_empty() { SAME } else { 0 }, max: SAME },
        Some(Zone::Deck) => Step::Search { filter: f, max: SAME, zones: vec![Zone::Deck] },
        Some(z) => Step::ChooseFrom { from: vec![(Side::Me, z)], filter: f, min: if c[1].is_empty() { SAME } else { 0 }, max: SAME, add: false },
    };
    Some(seq(vec![Step::Amount(per), pick]))
}

/// Words put right once the reminder texts are gone.
pub(super) fn tidy(t: &str) -> String {
    let mut s = t.to_string();
    for (re, to) in [
        (r"(?i)if a card with the same card name as that gauge was awakened by this card's ability this fight, awaken that persona gauge", "awaken that persona gauge again"),
        (r"(?i)\byour unit with (<[^<>]+>) and (<[^<>]+>) is placed", "your $1 $2 is placed"),
        (r"(?i)\[cost\]\[say persona\], (?:and )?", ""),
        // (it would change places with itself)
        (r"(?i)\bchoose one of your (rear-guards(?: with [^.]*?)?(?: in the same column as this unit)?(?:\. If you chose a card, [^.]*?)?,? (?:and )?swap that unit's position with this unit)", "choose one of your other $1"),
        (r"(?i)(gets? all of the following)( according to the number of [^.\n]+)\.\s*$", "$1$2."),
        (r#"(?i)"(boost|intercept|resist) ""#, "\"$1\""),
        (r"(?i)\bhave (that unit and this unit|this unit and that unit|those units|these units|your units) get ", "$1 get "),
        (r"(?i)\bhave (the boosted unit|the attacking unit|your vanguard) get ", "$1 gets "),
        (r"(?i)\b(one|two|three) of the units in your front row gets? ", "choose $1 of your front row units, and they get "),
        (r"(?i)([,.] |^)one of your (vanguards?|rear-guards?|units?) gets ", "${1}choose one of your $2, and it gets "),
        (r"(?i)([,.] |^)one of your (vanguards|rear-guards|units) and this unit get ", "${1}choose one of your $2, and that unit and this unit get "),
        (r"(?i)\bhave this unit and one of your (vanguards|rear-guards|units) get ", "choose one of your $1, and that unit and this unit get "),
        (r"(?i)([,.] |^)a unit in the same column as this unit gets ", "${1}choose one of your units in the same column as this unit, and it gets "),
        (r"(?i)\bride it on (?:your )?\(VC\)", "ride it"),
        (r"(?i)\bput the top card of your deck into the (damage|drop)\b", "put the top card of your deck into your $1"),
        (r"(?i)\bdeal this unit (one|two|three) damage\b", "deal $1 damage to your vanguard"),
        (r"(?i)\bdeal (one|two|three) damage to this unit\b", "deal $1 damage to your vanguard"),
        (r#"(?i)\beach with ("[^"]+"(?: or "[^"]+")?) in their different card names\b"#, "with $1 in their card names and with different card names"),
        (r"(?i)\beach with different (card names|grades)\b", "with different $1"),
        (r"(?i)\bif your ((?:grade \d(?: or greater)? )?vanguard) has (an? \w+ icon)\b", "if you have a $1 with $2"),
        (r"\bplant (tokens?)\b", "Plant $1"),
        (r"(?i)(\((?:VC|RC)\)(?:\[1/turn\])?);\s*(when|at)\b", "$1:$2"),
        (r"(?i)\bif you called it,", "if you called a card,"),
        (r"(?i)\b(if (?:\w+ or more )(?:units|rear-guards|cards) (?:are |were )?(?:\[stand\]|retired|called)) this way\b", "$1 by this effect"),
        (r"(?i)\b(one grade \d) each from\b", "$1 card each from"),
        (r"(?i)\bchoose (up to )?(one|two|three) units in the same column as this unit", "choose $1$2 of your units in the same column as this unit"),
        (r"(?i)\bsoul-charge the same number of times as\b", "Soul-charge the same number of cards as"),
        (r"(?i)\bdiscarded a grade (\d) for this cost\b", "discarded a grade $1 card for this cost"),
        (r"(?i)\ba grade (\d) was (put|discarded|revealed)\b", "a grade $1 card was $2"),
        (r"(?i)\b(choose (?:up to )?(?:\w+|any number|the same number) of) (?:any player's|any players'|all fighters'|any fighters?'s?) (rear-guards)\b", "$1 your and your opponent's $2"),
        (r"(?i)\bcards in (?:any player's|any players') circles? other than \(VC\)", "of your and your opponent's rear-guards"),
        (r"(?i)\bcards in any of your circles other than \(VC\)", "of your rear-guards"),
        (r"(?i)\bchoose a unit on your \(VC\)", "choose one of your vanguards"),
        (r"(?i)\byou perform drive checks for the battles? this unit attacked\b", "this unit performs drive checks"),
        (r"(?i)\bone of your other normal units on \(RC\) to your hand\b", "one of your other normal unit rear-guards to your hand"),
        // "with grade less than or equal to your vanguard"
        (r"(?i)\b(grade less than or equal to your(?: opponent's)? vanguard)(?:'s)?( (?:from|and|or)\b|,)", "$1's grade$2"),
    ] { s = cached(re).replace_all(&s, to).into_owned(); }
    // "look at ... of your deck, search for up to one X, reveal it": it is from among them
    cached(r"(?i)(top of your deck|cards of your deck)(, search for up to )([^,.]+)(, (?:reveal|put|call) )").replace_all(&s, |c: &regex::Captures| {
        if c[3].contains("among") { c[0].to_string() } else { format!("{}{}{} from among them{}", &c[1], &c[2], &c[3], &c[4]) }
    }).into_owned()
}

/// Cards told by what happened to them: "that retired card", "the boosted unit", "the remaining revealed cards".
fn named(p: &mut P, fx: &Fx) -> Option<Target> {
    let at = p.s;
    if p.is(r"(?:the|that) (?:attacking (?:unit|rear-guard)|(?:unit|rear-guard) that (?:is attacking|attacked))\b") { return Some(Target::Attacker); }
    if p.is(r"(?:the|that) (?:boosted (?:unit|rear-guard)|(?:unit|rear-guard) this unit boosted)\b") { return Some(Target::Boosted); }
    if p.is(r"that guardian\b") { return Some(it_target(fx)); }
    if let Some(c) = p.m(r"the (rest|remaining (?:revealed )?cards?)(?: of (?:the |those )?(?:revealed )?cards)?( (?:that )?you looked at| looked at)?\b") {
        return Some(if !c[2].is_empty() { Target::Looked } else { Target::Rest(!c[1].eq_ignore_ascii_case("rest")) });
    }
    if let Some(c) = p.m(r"(?:that|the|those) (retired|revealed|discarded|called|bound|returned|soul-charged?) (?:cards?|units?|rear-guards?)\b") {
        return Some(Target::Moved(verb_word(&c[1])?));
    }
    if let Some(v) = which(p).filter(|v| *v != "last") { return Some(Target::Moved(v)); }
    p.s = at;
    None
}

fn on_named(p: &mut P, fx: &mut Fx) -> Option<Step> {
    let start = p.s;
    let c = p.m(r"(?:your opponent )?(puts?|returns?|calls?|retires?|binds?|discards?|locks?|rides?|\[stand\]) ")?;
    let theirs = c[0].to_lowercase().starts_with("your opp");
    let v = c[1].to_lowercase().trim_matches(['[', ']']).trim_end_matches('s').to_string();
    let t = match named(p, fx).filter(|t| !theirs || !matches!(t, Target::Rest(_) | Target::Looked)) { Some(t) => t, None => { p.s = start; return None; } };
    let act = match v.as_str() {
        "put" | "return" => if p.is(r"\s+to (?:your |the |their )?deck\b") { Some(Act::ShuffleIn) } else { dest(p).map(Act::To) },
        "call" => call_dest(p).map(Act::Call),
        "retire" => Some(Act::Retire),
        "discard" => Some(Act::To(Dest::Drop)),
        "bind" => Some(Act::To(if p.is(r"\s+face down\b") { Dest::BindDown } else { p.is(r"\s+face up\b"); Dest::Bind })),
        "stand" => Some(Act::Stand),
        "lock" => Some(Act::Lock { omega: false }),
        _ => None,
    };
    let Some(act) = act.filter(|_| ends(p)) else { p.s = start; return None; };
    fx.chosen = false;
    let s = Step::Do(t.clone(), act);
    // "it" is that card from now on
    let v = vec![Step::Take(t), Step::Do(Target::Chosen, match s { Step::Do(_, a) => a, _ => return None })];
    fx.chosen = true;
    Some(if theirs { Step::Opp(v) } else { seq(v) })
}

/// Bans and permissions for the rest of the turn, and other rules an effect makes.
pub(super) fn rules_made(p: &mut P, fx: &mut Fx) -> Option<Step> {
    let start = p.s;
    let turn = |p: &mut P, fx: &Fx| -> bool { let d = late(p).or(fx.dur); matches!(d, Some(Duration::Turn)) && ends(p) };
    if let Some(s) = on_named(p, fx) { return Some(s); }
    // keeps some, the others go
    if let Some(c) = p.m(&format!(r"your opponent chooses {} cards? from (?:their|his or her) hand,? (?:and )?(binds|discards) the rest( face down)?\b", NUM)) {
        let to = match (c[2].eq_ignore_ascii_case("binds"), !c[3].is_empty()) { (true, true) => Dest::BindDown, (true, _) => Dest::Bind, _ => Dest::Drop };
        let n = parse_num(&c[1])?;
        return Some(Step::Opp(vec![Step::Choose { who: Side::Me, zone: Zone::Hand, filter: Default::default(), min: n, max: n }, Step::Do(Target::Unpicked, Act::To(to))]));
    }
    if let Some(c) = p.m(r"you cannot bind cards with the same card name as this (?:card|unit)( from (?:your )?drop)?") {
        if turn(p, fx) { return Some(Step::Bar(if c[1].is_empty() { "bind_any" } else { "bind" })); }
        p.s = start; return None;
    }
    if let Some(c) = p.m(r"you cannot (?:activate|pay the cost of) (?:the )?(act|auto) abilities of (?:an? )?(?:cards?|units?) with the same card name as this (?:card|unit)") {
        let k = if c[1].eq_ignore_ascii_case("act") { "act" } else { "auto" };
        if turn(p, fx) { return Some(Step::Bar(k)); }
        p.s = start; return None;
    }
    // the next [Stride] of this turn, for certain G units or for something else
    let next = if let Some(c) = p.m(r"(?:until end of turn, )?you may \[stride\] without paying the cost the next time you \[stride\] an? ([^.\n]+)") { Some(odd::stride_words("", &c[1], false)) }
        else { p.m(r#"(?:until end of turn, )?you may pay the cost for your next \[stride\] with "([^\n]+)""#).map(|c| odd::stride_words(&c[1], "", false)) };
    if let Some(words) = next {
        let d = late(p).or(fx.dur);
        if matches!(d, Some(Duration::Turn)) && ends(p) && super::stride_way(&words).is_some() { return Some(Step::NextStride(words)); }
        p.s = start; return None;
    }
    if p.is(r"(?:until end of turn, )?you may \[stride\] without paying the cost the next time you \[stride\]") {
        let d = late(p).or(fx.dur);
        if matches!(d, Some(Duration::Turn)) && ends(p) { return Some(Step::Bar("free_stride")); }
        p.s = start; return None;
    }
    if fx.chosen && p.is(r"choose one of its original ACT abilities, and activate it without paying the cost\b") { return Some(Step::Activate(Target::Chosen)); }
    if let Some(c) = p.m(&format!(r"choose (up to )?{} of your opponent's cards imprisoned in your prison\b", NUM)) {
        let n = parse_num(&c[2])?;
        fx.chosen = true;
        return Some(Step::Choose { who: Side::Opp, zone: Zone::Prison, filter: Default::default(), min: if c[1].is_empty() { n } else { 0 }, max: n });
    }
    if p.is(r"move all (?:of )?your force markers to ") {
        let t = if p.is(r"this unit's circle\b") { Some(Target::This) } else if p.is(r"that unit's circle\b") { Some(it_target(fx)) } else if p.is(r"the boosted unit's circle\b") { Some(Target::Boosted) } else { None };
        if let Some(t) = t { return Some(Step::ForceTo(t)); }
        p.s = start; return None;
    }
    None
}

/// Conditions about what just happened, said the other way round.
pub(super) fn odd_ends(p: &mut P) -> Option<Cond> {
    let start = p.s;
    if p.is(r"you did not (?:resolve|activate) the (?:\[?auto\]? )?ability of (?:a|another) card with the same card name as this (?:unit|card) this turn\b") { return Some(Cond::AutoFirst); }
    if p.is(r"you did not get an imaginary gift this fight\b") { return Some(Cond::NoGift); }
    if let Some(c) = p.m(r"the attacking unit's critical is (\d) or (?:greater|more)\b") {
        let own = p.is(r",? and its critical (?:is increased by a non-trigger effect ability|was increased by abilities other than trigger effects) or its original critical is 2 or greater\b");
        return Some(Cond::AttackerCrit { n: c[1].parse().ok()?, own });
    }
    if let Some(c) = p.m(r"you \[energy-blast(?: (\d+))?\](?: or more)?( at the same time| in total)? for the costs? of (your cards?'s?|this unit's|the act abilities of your) ") {
        let mut by = None;
        match c[3].to_lowercase().as_str() {
            "this unit's" => by = Some(Box::new(CardFilter { is_self: true, ..Default::default() })),
            w if w.starts_with("your") => {}
            _ => { by = Some(Box::new(filter(p)?.0)); }
        }
        if by.as_ref().is_some_and(|f| !f.is_self) { if !p.is(r"(?:'s)? ?this turn\b") { p.s = start; return None; } }
        else if !p.is(r"abilit(?:y|ies) this turn\b") { p.s = start; return None; }
        return Some(Cond::EnergyPaid { n: c[1].parse().unwrap_or(1), total: c[2].contains("total"), by });
    }
    let did = |v: &'static str, filter: CardFilter, n: usize, cmp: Cmp| Cond::DidCards { verb: Some(v), filter, n, cmp };
    if let Some(c) = p.m(&format!(r"(?:they|he or she|your opponent|you) (?:could|did) not (bind|lock|put|retire|return|discard) (?:{}|any) cards?\b", NUM)) {
        let n = if c[2].is_empty() { 1 } else { parse_num(&c[2])? };
        if ends(p) { return Some(Cond::Not(Box::new(did(verb_word(&c[1])?, Default::default(), n, Cmp::Ge)))); }
        p.s = start;
    }
    if let Some(c) = p.m(&format!(r"{} cards could not be (bound|locked|put|retired|returned|discarded)\b", NUM)) {
        if ends(p) { return Some(Cond::Not(Box::new(did(verb_word(&c[2])?, Default::default(), parse_num(&c[1])?, Cmp::Ge)))); }
        p.s = start;
    }
    if let Some(c) = p.m(r"you (put|chose|revealed|bound|discarded|called) (?:(?:an?|one or more) (?:cards?|units?) )?from (?:your |the )?(hand|damage|soul|drop|bind|deck)\b") {
        if ends(p) { return Some(Cond::MovedFrom { verb: verb_word(&c[1])?, zone: zone_word(&c[2])? }); }
        p.s = start;
    }
    if p.is(r"you healed\b") { if ends(p) { return Some(did("healed", Default::default(), 1, Cmp::Ge)); } p.s = start; }
    if let Some(c) = p.m(&format!(r"{} or more (?:units|rear-guards) \[stand\] by this effect\b", NUM)) {
        return Some(Cond::DidCards { verb: Some("stood"), filter: Default::default(), n: parse_num(&c[1])?, cmp: Cmp::Ge });
    }
    if let Some(c) = p.m(&format!(r"you \[rest\] {} or (less|more) (?:units|rear-guards) for this cost\b", NUM)) {
        return Some(did(paid_word("[rest]"), Default::default(), parse_num(&c[1])?, if c[2].eq_ignore_ascii_case("less") { Cmp::Le } else { Cmp::Ge }));
    }
    if let Some(c) = p.m(&format!(r"{} or more were (retired|returned|bound|discarded|locked)\b", NUM)) {
        if ends(p) { return Some(did(verb_word(&c[2])?, Default::default(), parse_num(&c[1])?, Cmp::Ge)); }
        p.s = start;
    }
    // "a grade 3 card was [Soul-Blast] for this cost", "a grade 1 card was put"
    if p.is(r"an? ") {
        if let Some((f, _)) = filter(p) {
            if !f.of_place() {
                if p.is(r" was \[?soul-blast(?:ed)?\]? for this cost\b") && ends(p) { return Some(did(paid_word("soul-blast"), f, 1, Cmp::Ge)); }
                if p.is(r" was put\b") && ends(p) { return Some(did("put", f, 1, Cmp::Ge)); }
            }
        }
        p.s = start;
    }
    if let Some(c) = p.m(&format!(r"you \[soul-blast\] (?:an?|({} or more)) ", NUM)) {
        let n = if c[1].is_empty() { 1 } else { parse_num(&c[2])? };
        if p.is(r"cards?\b") {
            let v = if p.is(r" for this cost\b") { paid_word("soul-blast") } else { "blasted" };
            if ends(p) && n > 1 { return Some(did(v, Default::default(), n, Cmp::Ge)); }
        }
        p.s = start;
    }
    None
}

/// "perform the following depending on which battle of this turn it is": "・Fourth battle or more - ..."
pub(super) fn by_battle(p: &mut P, after: &str) -> Option<Vec<(Vec<Cond>, String)>> {
    let start = p.s;
    if !p.is(r"perform (?:one of )?the following (?:depending on|according to) which battle of this turn (?:it|this|that battle) (?:is|was)\s*[.:]?\s*$") { return None; }
    let mut v = Vec::new();
    for o in after.split('・').map(str::trim).filter(|o| !o.is_empty()) {
        let got = cached(r"(?is)^(\w+) battle( or more)?\s*[-:]\s*(.+)$").captures(o).and_then(|c| Some((vec![Cond::BattleNo { n: ordinal(&c[1])?, or_more: c.get(2).is_some() }], c[3].to_string())));
        match got { Some(x) => v.push(x), None => { p.s = start; return None; } }
    }
    (!v.is_empty()).then_some(v)
}

/// "When you would look at the deck by this ability, if X, look at all of the deck instead": said after the look.
pub(super) fn look_more(s: &str, steps: &mut Vec<Step>, fx: &Fx) -> bool {
    let Some(c) = cached(r"(?i)^\s*when you would look at the deck by this ability, if (.+), look at (all of the deck|(\w+) cards) instead of (?:the top )?\w+ cards\.?\s*$").captures(s) else { return false; };
    let n = if c.get(3).is_some() { match parse_num(&c[3]) { Some(n) => n, None => return false } } else { 99 };
    let text = c[1].to_string();
    let mut p = P { s: &text };
    let Some(k) = cond(&mut p).filter(|_| p.done()) else { return false; };
    let _ = fx;
    fn put(v: &mut Vec<Step>, k: &Cond, n: usize) -> bool {
        for i in 0..v.len() {
            match &mut v[i] {
                Step::Look(_) => { v.insert(i + 1, Step::If(vec![k.clone()], vec![Step::Look(n)])); return true; }
                Step::If(_, x) | Step::May(_, x) | Step::Pay(_, _, x) => if put(x, k, n) { return true; },
                _ => {}
            }
        }
        false
    }
    put(steps, &k, n)
}
