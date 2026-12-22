//! Wordings only a few cards use.
use super::*;

/// Every unit of that player there.
fn everyone(who: Side, zone: Zone) -> Target { Target::Group { who, zone, filter: CardFilter::default() } }

/// Text that has to be brought into one of the usual shapes before it is split into abilities.
pub(super) fn reshape(t: &str) -> String {
    let mut s = t.to_string();
    for (re, to) in [
        // two rules in one sentence
        (r"(?i)(\[CONT\]\s*:?\s*)this card cannot be ridden, and (cannot|can) ", "${1}This card cannot be ridden.\n[CONT]:This card $2 "),
        (r"(?i)(\[CONT\]\s*:?\s*)this card cannot be ridden, and if ", "${1}This card cannot be ridden.\n[CONT]:If "),
        // a rule for the player, given without a tag
        (r#"(?i)\byou get "((?:when|at the) [^\[«»\n]+?)\.?"( until end of (?:this fight|turn|your opponent's next turn))?([.!]|$)"#, "you get \"[AUTO]:$1.\"$2$3"),
        (r#"(?i)\byou get "((?:all|during|if|your|you cannot|the) [^\[«»\n]+?)\.?"( until end of (?:this fight|turn|your opponent's next turn))?([.!]|$)"#, "you get \"[CONT]:$1.\"$2$3"),
        (r"(?m)^\s*Sinastery - ", "[AUTO]«skill Sinastery»:When this unit attacks, "),
        (r"(?i)turn a card from G zone with the same card name as this unit face up", "turn a card with the same card name as this unit from G zone face up"),
        // slips of the pen in front of an ability
        (r"\?(Genesis)\?", "<$1>"),
        (r"(\[(?:AUTO|ACT|CONT)\]\s*)[{(]\s*(VC|RC|GC|VC/RC|Drop|Hand|Soul)\s*[})]", "$1($2)"),
        (r"(\[(?:AUTO|ACT|CONT)\]\s*)\[\((VC|RC)\)\]", "$1($2)"),
        (r"(\[(?:AUTO|ACT|CONT)\]\s*)\(VC/\(RC\)", "$1(VC/RC)"),
        (r"(\((?:VC|RC|VC/RC)\)(?:\[[^\]\n]{1,25}\])*)\]:", "$1:"),
        (r"(:\s*\[(?:Counter|Soul)-Blast \d+\])\] When", "$1 When"),
        (r"\battackｓ\b|\batttacks\b", "attacks"),
        (r"\bWen this unit", "When this unit"),
        (r#"\bwih ""#, "with \""),
        (r"\b(?:is locked) ue to\b", "is locked due to"),
        (r"(?i)\bopponent's opponent's\b", "opponent's"),
        // a name printed on a line of its own
        (r"with\s*\n\s*([A-Z]\w+)\s*\n\s*in its card name", "with \"$1\" in its card name"),
        (r"(?i)\bloses\s*\n\s*(Restraint)\s*\n\s*", "loses \"$1\" "),
        // the same thing said another way
        (r"(?i)\b(is|are) at \[rest\]", "$1 [Rest]"),
        (r"(?i)\bvanguards and rear-guards are \[rest\]", "vanguard and rear-guards are [Rest]"),
        (r"(?i)\ball units of all fighters are in \[rest\]", "all of fighters' units are [Rest]"),
        (r"(?i)\bthis unit is at \[stand\]", "this unit is [Stand]"),
        (r"(?i)\b(when (?:this unit|it) attacks(?: a (?:grade \d or greater )?vanguard)?),? (?:while|and is) boosted by (an? [^,\n]+),", "$1, if this unit is boosted by $2,"),
        (r"(?i)\b(when (?:this unit|it) attacks(?: a (?:grade \d or greater )?vanguard)?),? (?:while not boosted|and is not boosted|without being boosted)\b", "$1, if this unit is not boosted"),
        (r"(?i)\bwhen this unit's attack boosted by (an? [^,\n]+?) hits( a vanguard)?,", "When this unit's attack hits$2, if this unit is boosted by $1,"),
        (r"(?i)\bwhen this unit's attack hits while being boosted by (an? [^,\n]+?),", "When this unit's attack hits, if this unit is boosted by $1,"),
        (r"(?i)\bthe number of (?:other )?(grade \d )?(<[^<>\n]+>) vanguards and(?:/or)? rear-guards you have is", "the number of ${1}$2 units you have is"),
        (r"(?i)\bif the number of ([^.,\n]{3,60}?) you have is (\w+) or (more|less)\b", "if you have $2 or $3 $1"),
        (r"(?i)\bif the number of ([^.,\n]{3,60}?) your opponent has is (\w+) or (more|less)\b", "if your opponent has $2 or $3 $1"),
        (r"(?i)\bif the number of ([^.,\n]{3,60}?) you called this turn is (\w+) or more\b", "if you called $2 or more $1 this turn"),
        (r#"(?i)\bcards with ("[^"\n]+") in (?:its|their) card names? on your \(VC\)"#, "vanguards with $1 in their card names"),
        (r"(?i)\byour order zone ha(?:s|ve) (\w+) or more different set orders", "your order zone has $1 or more set orders with different card names"),
        (r"(?i)\bthe attack of your vanguard hit this turn", "your vanguard's attack hit this turn"),
        (r"(?i)\b(at the end of the battle (?:this unit|your [^,.\n]{4,50}?))'s attack did not hit,", "$1 attacked, if the attack did not hit,"),
        (r"(?i)\b(at the end of the battle (?:this unit|your [^,.\n]{4,50}?))'s attack hit( a [^,.\n]{5,40})?,", "$1 attacked$2, if the attack hit,"),
        (r"(?i)\bdue to the effect of (?:this unit's|your) (magia|time leap|rescue|revelation) ability", "due to the effect of a card with the $1 ability"),
        (r"(?i)\bif you have a grade 3 or greater vanguard, and if\b", "if you have a grade 3 or greater vanguard, and"),
        (r"(?i)\bpower ?\+(\d+) million\b", "Power+${1}000000"),
        (r"(?i)\bthat card's card type\b", "that card's type"),
        (r"(?i)\bduring this fight, you get\b", "until end of this fight, you get"),
        (r"(?i)\bwhen your opponent would call(?: cards)?(?: from hand to \(GC\)| to \(GC\) from hand), they can only call grade 0 cards", "your opponent cannot call grade 1 or greater cards from hand to (GC)"),
        (r"(?i)\bsearch your deck for (up to one [^.\n]{3,60}?) from your deck\b", "search your deck for $1"),
        (r"(?i)\bif it isn't,", "if it is not,"),
        (r"\buntiil\b", "until"),
        (r#"(?i)\b(cards?|units?) from your (soul|drop|hand|deck) ((?:not named|other than cards named) "[^"\n]+"|with only <[^<>\n]+> for its clan|with the [\[<]?[A-Za-z ]+[\]>]? ability)"#, "$1 $3 from your $2"),
        (r"(?i)\b(one|two|three|four|five) units in your front row\b", "$1 of your front row units"),
        (r#"(?i)\b(one|two|three|four|five) of your ("[^"\n]+") on \(RC\)"#, "$1 of your rear-guards named $2"),
        (r#"(?i)\bchoose (?:one of|a|an) (?:your )?("[^"\n]+") on (?:your )?\(VC\)([,.])"#, "choose one of your vanguards named $1$2"),
        (r"(?i)\b(one|up to one) ((?:<[^<>\n]+> )?)music(,| and| from)", "$1 ${2}Music card$3"),
        (r"(?i)\bevil decoys?( tokens?)", "Evil Decoy$1"),
        (r"(?i)\bas as \[", "as ["),
        (r"(?i)\bpower ?([+-])(\d)k\b", "Power$1${2}000"),
        (r"(?i)\bsearch for (up to \w+ cards?) from your deck\b", "search your deck for $1"),
        (r"(?i)\bif this unit is hit, it does not retire\b", "this unit does not retire when hit"),
        (r"(?i)(\[cont\][^\n]*?)\bwhen this unit would attack, (?:it|this unit) battles\b", "${1}this unit battles"),
        (r"(?i)\bbattles all of your opponent's (?:units in the front row|front row units)(?: in one attack)?", "battles all of your opponent's front row units"),
        (r"(?i)\bbattles the unit you attacked and all of your opponent's units in that same column in one attack\b", "battles all of your opponent's units in a column"),
        (r"(?-i:\bmusic card)", "Music card"),
        (r#"(?i)\b(cards?|orders?|units?|ability) from your (soul|drop|hand|deck) other than ("[^"\n]+")"#, "$1 other than $3 from your $2"),
        (r"(?i)\b(cards?|orders?|units?) from your (soul|drop|hand|deck) (with (?:a )?different (?:card names?|grades?)(?: from (?:this unit|your vanguard))?)(,| and)", "$1 $3 from your $2$4"),
        (r"(?i)\b(cards?|units?) from among them (with (?:a )?different [^,.\n]+?),", "$1 $2 from among them,"),
        (r"(?i)([,.] (?:if you do, )?)((?:bind|retire) this unit|put this unit into (?:your )?soul) at the end of that (battle|turn)\b", "${1}at the end of that $3, $2"),
        (r"(?i)\bput (?:the )?top card of your deck (?:into|in) your damage face up\b", "put the top card of your deck into your damage"),
        (r"(?i)\btwo rear-guards in your front row\b", "two of your front row rear-guards"),
        (r"(?i)\b(a card) (?:on|in) your damage with the same card name as (?:a unit|the card|a card) on your \(VC\)", "$1 in your damage with the same card name as your vanguard"),
        (r"(?i)\bif you have a face up card in your damage with the same card name as (?:your vanguard|(?:a unit|the card|a card) on your \(VC\))", "if there is a face up card with the same card name as your vanguard in your damage"),
        (r"(?i)\bchoose (?:one of )?your opponent's rear-guards? not attacking or boosting\b", "choose one of your opponent's rear-guards that is not attacking or boosting"),
        (r"(?i)\b(this unit gets [^,.\n]+? for each )unit \[Stand\] by this effect\b", "${1}unit that was [Stand]"),
        (r"(?i)\bput an? orpheus token\b", "put an Orpheus (Male) token"),
        // the mark of a kind of card
        (r"(?im)^\s*\[happy toys\]\s*(?:\([^)\n]*\))?\s*$", ""),
        (r"(?i)\[happy toys\]", "<Happy Toys>"),
    ] { s = sub(&s, re, to); }
    s
}

/// "Additional Effect - ..." of an over trigger, and the text without it.
pub(super) fn additional(t: &str) -> (Option<String>, String) {
    let Some(m) = cached(r"(?im)^\s*additional effect\s*-\s*").find(t) else { return (None, t.to_string()); };
    let rest = &t[m.end()..];
    let end = cached(r"(?im)\n\s*(?:play effect\b|\[(?:auto|act|cont)\])").find(rest).map(|x| x.start()).unwrap_or(rest.len());
    let left = format!("{}{}", &t[..m.start()], &rest[end..]);
    let left = sub(&left, r"(?im)^\s*play effect\s*(?:\([^)\n]*\))?\s*-\s*", "");
    (Some(rest[..end].trim().replace('!', ".")), left)
}

pub(super) fn step(p: &mut P, fx: &mut Fx) -> Option<Step> {
    let start = p.s;
    macro_rules! back { () => {{ p.s = start; return None; }} }
    let stats = |t: Target, flag: &str, dur| Step::Do(t, Act::Stats { mods: StatMods { flags: vec![flag.into()], ..Default::default() }, dur, per: None, grant: vec![] });
    if p.is(r"(?:you )?activate persona ride\b") { return Some(Step::PersonaRide); }
    if p.is(r"(?:until end of turn, )?the next time you would alchemagic an order and play it(?: this turn)?, ") {
        if let Some(c) = p.m(r"reduce that cost by \[counter-blast (\d+)\]") { return Some(Step::AlchemagicLess { cb: c[1].parse().ok()?, free_sb: false }); }
        if p.is(r"you may choose not to pay all of that cost's \[soul-blast\]") { return Some(Step::AlchemagicLess { cb: 0, free_sb: true }); }
        back!();
    }
    // a declared name, grade or kind of card
    if p.is(r"declare a card name\b") { return Some(Step::Declare("name", 0, 0)); }
    if let Some(c) = p.m(r"(?:choose|declare) a grade(?: from (\d) to (\d)(?:,(?: and)? declare it)?|(?:,| and) declare it)\b") {
        let (a, b) = if c[1].is_empty() { (0, 5) } else { (c[1].parse().ok()?, c[2].parse().ok()?) };
        return Some(Step::Declare("grade", a, b));
    }
    if p.is(r"declare either normal unit or trigger unit\b") { return Some(Step::Declare("kind", 0, 0)); }
    // what a player cannot do for the rest of the turn
    if let Some(c) = p.m(r"you cannot (persona ride|activate persona ride with other card effects|ride by card effects|normal ride)(?: until end of turn| during (?:that|this) ride phase)?") {
        if !ends(p) { back!(); }
        return Some(Step::TurnFlag(match c[1].to_lowercase().as_str() { "ride by card effects" => "turn:no_effect_ride", "normal ride" => "turn:no_normal_ride", _ => "turn:no_persona" }));
    }
    if p.is(r"(?:until end of turn, )?when you would soul-charge by your card's ability, increase that number by (?:1|①|one)") { return Some(Step::TurnFlag("turn:soul+1")); }
    // damage without a check
    if p.is(r"put the top card of your deck (?:in|into) (?:your|the) damage face down\b") { return Some(Step::If(vec![], vec![Step::TakeTop(1), Step::Do(Target::Chosen, Act::To(Dest::DamageDown))])); }
    if let Some(c) = p.m(&format!(r"choose (up to )?(?:an?|{}) cards?(?: in total)? (?:on|from) your (?:circles?) (?:or|and)(?: in)?(?: your)? damage\b", NUM)) {
        let max = if c[2].is_empty() { 1 } else { parse_num(&c[2])? };
        fx.chosen = true;
        return Some(Step::ChooseFrom { from: vec![(Side::Me, Zone::Damage), (Side::Me, Zone::Field)], filter: CardFilter { face_up: Some(false), ..Default::default() }, min: if c[1].is_empty() { max } else { 0 }, max, add: false });
    }
    if let Some(c) = p.m(r"choose (up to one|a|one) (?:of any player's )?locked cards?\b") {
        if !cached(r"(?i)^,? and (?:unlock|you may unlock)\b").is_match(p.s) { back!(); }
        fx.chosen = true;
        return Some(Step::ChooseFrom { from: vec![(Side::Me, Zone::Locked), (Side::Opp, Zone::Locked)], filter: Default::default(), min: usize::from(!c[1].to_lowercase().starts_with("up")), max: 1, add: false });
    }
    // the unit this card is under
    if p.is(r"choose one of this (?:card|unit)'s outerdress units\b") { fx.chosen = true; return Some(Step::Take(Target::Host)); }
    // the unit this one boosted
    if p.is(r"choose one of (?:the|those) boosted (?:rear-guards|units)\b") && fx.event { fx.chosen = true; return Some(Step::Take(Target::EventCard)); }
    if p.is(r"put a cradle marker on (?:it|each of them|them|that unit)\b") { return Some(Step::Cradle(it_target(fx))); }
    if p.is(r"you may reveal (?:it|them|that card)\b") { return Some(Step::May("Reveal it?".into(), vec![Step::Do(it_target(fx), Act::To(Dest::Reveal))])); }
    if let Some(c) = p.m(r"double the power( and critical)? of ") {
        let t = subject(p, fx)?;
        let Some(dur) = late(p).or(fx.dur) else { back!() };
        return Some(Step::Double { of: t, critical: !c[1].is_empty(), dur });
    }
    if let Some(c) = p.m(r"(?:you )?get «(\d+)»|you (?:also )?get «(\d+)»") {
        let n: usize = c.get(1).or(c.get(2))?.as_str().parse().ok()?;
        let text = QUOTED.with(|q| q.borrow().get(n).cloned())?;
        let at = p.s;
        let dur = if p.is(r" until end of this fight\b") { Duration::Always } else { p.s = at; if fx.fight { Duration::Always } else { match late(p).or(fx.dur) { Some(d) => d, None => back!() } } };
        let (kind, body) = (if text.to_lowercase().starts_with("[auto]") { AbilityKind::Auto } else if text.to_lowercase().starts_with("[cont]") { AbilityKind::Cont } else { back!() }, text[text.find(']')? + 1..].trim().to_string());
        let Ok(Some(mut ab)) = block(kind, &body) else { back!() };
        if ab.manual_note.is_some() { back!() }
        ab.zones = vec!["crest".into()];
        return Some(Step::PlayerRule(Box::new(ab), dur));
    }
    if let Some(c) = p.m(r"use (this unit|that card|that unit)'s sinastery\b") {
        return Some(Step::Persona(PersonaDo::Own(if c[1].to_lowercase().starts_with("this") { Target::This } else { Target::Moved("soul-blasted") })));
    }
    if p.is(r"you also perform drive checks for the battles your rear-guards attack\b") {
        let Some(d) = late(p).or(fx.dur) else { back!() };
        return Some(stats(everyone(Side::Me, Zone::RC), "drive_checks", d));
    }
    if let Some(c) = p.m(r"put (up to one|a) card from your soul face down as a divine gauge for ") {
        let t = if p.is(r"(?:each of )?(?:it|them|that unit|those units)\b") { it_target(fx) } else if p.is(r"this unit\b") { Target::This } else { back!() };
        return Some(Step::Divine { to: t, may: c[1].to_lowercase().starts_with("up") });
    }
    if let Some(c) = p.m(r"you cannot ride (?:units|cards) without ") {
        let _ = c;
        let q = p.m(&format!(r"{} in (?:its|their) card names?\b", NAMES))?;
        let f = CardFilter { not_has: quoted(&q[1]), ..Default::default() };
        let Some(d) = until(p, fx) else { back!() };
        return Some(Step::NoRide(f, d));
    }
    if p.is(r"you cannot ride ") {
        if let Some((f, _)) = filter(p) { if let Some(d) = until(p, fx) { return Some(Step::NoRide(f, d)); } }
        p.s = start;
        if p.is(r"you cannot (?:normal )?ride\b(?: until end of turn\b)?") && ends(p) { return Some(Step::NoRide(CardFilter::default(), Duration::Turn)); }
        back!();
    }
    // subject first
    if let Some(t) = subject(p, fx) {
        if let Some(c) = p.m(r" battles all of your opponent's (front row )?units(?: for that battle)?\b") {
            if ends(p) { return Some(stats(t, if c[1].is_empty() { "battle_all" } else { "battle_front" }, late(p).or(fx.dur).unwrap_or(Duration::Battle))); }
            back!();
        }
        if p.is(r" battles all of your opponent's units in a column\b") { return Some(stats(t, "battle_column", late(p).or(fx.dur).unwrap_or(Duration::Battle))); }
        if let Some(c) = p.m(r" (?:becomes?|(?:are|is) in the) (?:the )?\[?(deal|zombie)\]?(?: state)\b") { let Some(d) = late(p).or(fx.dur) else { back!() }; return Some(stats(t, if c[1].eq_ignore_ascii_case("deal") { "deal" } else { "zombie" }, d)); }
        if let Some(c) = p.m(r#" (?:also )?loses? "(restraint|twin drive!*|triple drive!*)"(?:\(\[twin drive!*\]\))?"#) {
            let Some(d) = late(p).or(fx.dur).or(ends(p).then_some(Duration::Turn)) else { back!() };
            if c[1].eq_ignore_ascii_case("restraint") { return Some(stats(t, "free_restraint", d)); }
            return Some(Step::SetTo { to: t, critical: None, drive: Some(1), dur: d });
        }
        if p.is(r" gets? this unit's power\b") { let Some(d) = late(p).or(fx.dur) else { back!() }; return Some(Step::AddPower { to: t, of: Target::This, original: false, dur: d }); }
        if p.is(r" becomes? (?:in )?(?:the )?\[mental pollution\](?: state)?\b") { let Some(d) = late(p).or(fx.dur) else { back!() }; return Some(stats(t, "mental pollution", d)); }
    }
    p.s = start;
    None
}

/// "Perform one of the following." with the lines after it, how many of them, and when it is more.
pub(super) fn perform(p: &mut P, fx: &Fx, after: &str) -> Option<Step> {
    let start = p.s;
    let r = perform_inner(p, fx, after);
    if r.is_none() { p.s = start; }
    r
}

fn perform_inner(p: &mut P, fx: &Fx, after: &str) -> Option<Step> {
    const WHAT: &str = r"(?:the )?(?:following effects|following abilities|following|effects below|abilities below)(?: effects)?";
    let c = p.m(&format!(r#"(?:perform|choose|do|activate) (one|two|three|all|either|both) of {WHAT}(?: and perform (?:it|them))?(?: (?:according to|depending on|based on) (your vanguard's card name|(?:the grade of )?your vanguard(?: with "[^"]+" in its card name)?(?:'s grade)?))?(, and shuffle (?:the|your) deck)?\s*[.:]?\s*$"#))?;
    let (pre, list) = after.split_once('・')?;
    let by_label = !c[2].is_empty();
    let by_name = c[2].to_lowercase().ends_with("card name") && !c[2].contains('"');
    let mut opts: Vec<(String, Vec<Step>)> = Vec::new();
    let mut keys: Vec<Cond> = Vec::new();
    for o in list.split('・').map(str::trim).filter(|o| !o.is_empty()) {
        let mut body = o;
        if by_label {
            let m = cached(if by_name { r#"(?s)^"([^"]+)"()\s*[-－]\s*(.+)$"# } else { r"(?is)^grade (\d+)(?: or (less|greater))?\s*[-－]\s*(.+)$" }).captures(o)?;
            let mut f = CardFilter::default();
            if by_name { f.names = vec![m[1].to_lowercase()]; } else { grade_words(&mut f, &m[1], m.get(2).map_or("", |x| x.as_str())); }
            keys.push(count(Side::Me, Zone::VC, f, Cmp::Ge, 1));
            body = m.get(3)?.as_str();
        }
        let mut f2 = Fx { chosen: fx.chosen, event: fx.event, ..Default::default() };
        let (mut st, left) = effect(body, &mut f2);
        if let Some(l) = left { stuck(o); st.push(Step::ByHand(l)); }
        if st.is_empty() { return None; }
        opts.push((o.to_string(), st));
    }
    if opts.len() < 2 { return None; }
    let shuffle = |s: Step| if c[3].is_empty() { s } else { Step::If(vec![], vec![s, Step::Shuffle]) };
    if by_label { return pre.trim().is_empty().then(|| shuffle(Step::Branch(keys.into_iter().zip(opts).map(|(k, o)| (vec![k], o.1)).collect()))); }
    let so_many = |w: &str| -> Option<Step> { Some(match w.to_lowercase().as_str() {
        "one" | "either" => Step::OneOf(opts.clone()),
        "all" | "both" => Step::If(vec![], opts.iter().flat_map(|o| o.1.clone()).collect()),
        w => { let n = parse_num(w)?; if n >= opts.len() { Step::If(vec![], opts.iter().flat_map(|o| o.1.clone()).collect()) } else { Step::SomeOf(n, opts.clone()) } }
    }) };
    let mut out = so_many(&c[1])?;
    // "If ..., perform all of the following instead."
    let mut q = P::new(pre);
    let mut first = Vec::new();
    while !q.done() {
        // a sentence of its own before the list is done in any case
        if !cached(r"(?i)\binstead\b").is_match(q.s) {
            let (st, left) = effect(q.s.trim(), &mut Fx { event: fx.event, ..Default::default() });
            if left.is_some() || st.is_empty() { return None; }
            first = st;
            break;
        }
        q.m(r"[\s,]*(?:and )?if ")?;
        let k = conds(&mut q)?;
        let m = q.m(&format!(r"\s*,\s*(?:you )?perform (two|three|all|both)(?: of (?:{WHAT}|them|these))? instead(?: of (?:one|two))?\s*\.?\s*"))?;
        out = Step::Either(k, Box::new(so_many(&m[1])?), Box::new(out));
    }
    if !first.is_empty() { first.push(out); out = Step::If(vec![], first); }
    Some(shuffle(out))
}

/// "If ..., reveal it and put it into hand instead of calling it.": the call before, or the hand.
pub(super) fn hand_instead(s: &str, steps: &mut [Step]) -> bool {
    let mut p = P::new(s);
    if !p.is(r"\s*(?:then, )?if ") { return false; }
    let Some(c) = conds(&mut p) else { return false; };
    let Some(m) = p.m(r"\s*,\s*(?:you may )?(?:reveal it,? and )?(?:put|return) (?:it|that card) (?:in)?to (?:your )?hand instead(?: of (?:calling it|(?:in)?to (?:your )?(?:the )?soul))?\s*\.?\s*$") else { return false; };
    let _ = m;
    fn last(steps: &mut [Step]) -> Option<&mut Step> {
        for s in steps.iter_mut().rev() {
            match s {
                Step::Do(Target::Chosen, Act::Call(_)) | Step::Do(Target::Chosen, Act::To(Dest::Soul)) => return Some(s),
                Step::If(_, v) | Step::May(_, v) | Step::Pay(_, _, v) => if let Some(x) = last(v) { return Some(x); },
                _ => {}
            }
        }
        None
    }
    let Some(x) = last(steps) else { return false; };
    let was = x.clone();
    *x = Step::Either(c, Box::new(Step::Do(Target::Chosen, Act::To(Dest::Hand))), Box::new(was));
    true
}

/// "until end of this fight", here or in front.
fn until(p: &mut P, fx: &Fx) -> Option<Duration> {
    if p.is(r" until end of this fight\b") { return Some(Duration::Always); }
    if fx.fight { return Some(Duration::Always); }
    late(p).or(fx.dur)
}

/// Timings of only a few cards.
pub(super) fn timing(p: &mut P) -> Option<Trigger> {
    let mut t = Trigger::default();
    let end = |p: &mut P, t: Trigger| p.is(r"\s*,\s*").then_some(t);
    if p.is(r"when you look at your deck (?:by an effect|due to (?:an )?effects?|by (?:your|a) card's (?:effect|ability))(?: during your turn)?\b") {
        t.on = vec!["looked"];
        t.any = true;
        t.when = vec![Cond::EvMine(Side::Me), Cond::MyTurn];
        return end(p, t);
    }
    if p.is(r"when this unit's power is increased\b") {
        t.on = vec!["powered"];
        if p.is(r" due to an effect from one of your cards") { t.when.push(Cond::EvCause(Some(Side::Me), Default::default())); } else { cause(p, &mut t)?; }
        if t.when.is_empty() { return None; }
        phase_word(p, &mut t);
        return end(p, t);
    }
    if let Some(c) = p.m(r"when you operate (an?) ") {
        let _ = c;
        let (f, _) = filter(p)?;
        t.on = vec!["operated"];
        t.any = true;
        t.when = vec![Cond::EvMine(Side::Me), Cond::EvCard(f)];
        return end(p, t);
    }
    if p.is(r"when you play an order with alchemagic\b") {
        t.on = vec!["played"];
        t.any = true;
        t.when = vec![Cond::EvMine(Side::Me), Cond::Alchemagic];
        return end(p, t);
    }
    None
}

pub(super) fn cond(p: &mut P) -> Option<Cond> {
    let start = p.s;
    let not = |c: Cond| Cond::Not(Box::new(c));
    let num = |parts: Vec<(Side, Zone, CardFilter)>, what, cmp, n: usize| Cond::Num { per: Per { parts, what, div: 1, plus: 0, max: None }, cmp, n: n as i64 };
    let myself = |f: CardFilter| Cond::SelfMatches(f);
    if p.is(r"(?:this unit|it) is boosted by an? ") {
        if let Some((f, _)) = filter(p) { return Some(count(Side::Me, Zone::Field, CardFilter { booster: true, ..f }, Cmp::Ge, 1)); }
        p.s = start;
    }
    if let Some(c) = p.m(r"this unit is (not )?boosted\b") { return Some(if c[1].is_empty() { Cond::SelfBoosted } else { not(Cond::SelfBoosted) }); }
    if let Some(c) = p.m(r"this unit is in (?:the |your )?(front|back) row\b") { return Some(myself(CardFilter { front: Some(c[1].eq_ignore_ascii_case("front")), ..Default::default() })); }
    if let Some(c) = p.m(r"the boosted unit's power is ([\d,]+) or greater\b") { return Some(Cond::EvBoosted { vg_only: false, filter: CardFilter { power_min: c[1].replace(',', "").parse().ok(), ..Default::default() } }); }
    if p.is(r"there is a locked card\b") { return Some(num([Side::Me, Side::Opp].map(|s| (s, Zone::Locked, CardFilter::default())).to_vec(), Counted::Cards, Cmp::Ge, 1)); }
    if let Some(c) = p.m(&format!(r"the number of locked cards is {} or more\b", NUM)) { return Some(num([Side::Me, Side::Opp].map(|s| (s, Zone::Locked, CardFilter::default())).to_vec(), Counted::Cards, Cmp::Ge, parse_num(&c[1])?)); }
    if let Some(c) = p.m(&format!(r"your vanguard is \[?armed\]?(?: with {} or more cards)?", NUM)) {
        return Some(count(Side::Me, Zone::VC, CardFilter { under: Some(("arms".into(), if c[1].is_empty() { 1 } else { parse_num(&c[1])? })), ..Default::default() }, Cmp::Ge, 1));
    }
    if let Some(c) = p.m(r"the battle opponent's power is ([\d,]+) or (less|greater)\b") {
        let n = c[1].replace(',', "").parse().ok();
        let f = if c[2].eq_ignore_ascii_case("less") { CardFilter { power_max: n, ..Default::default() } } else { CardFilter { power_min: n, ..Default::default() } };
        return Some(Cond::Any(vec![Cond::All(vec![Cond::InBattle { boosting: false }, Cond::AttackedIs { who: Side::Opp, filter: f.clone() }]), Cond::All(vec![Cond::AttackedIs { who: Side::Me, filter: CardFilter { is_self: true, ..Default::default() } }, Cond::AttackerIs { who: Side::Opp, filter: f }])]));
    }
    if let Some(c) = p.m(r"your \((?:RC|VC/RC)\) has an? (?-i:([A-Z]\w+(?: [A-Z]\w+)*)) marker\b") { return Some(num(vec![], Counted::Marks(Side::Me, c[1].to_lowercase()), Cmp::Ge, 1)); }
    if p.is(r"it (?:is )?\[?overdress\]?") && cached(r"^\s*,").is_match(p.s) { return Some(myself(CardFilter { states: vec!["overdress".into()], ..Default::default() })); }
    p.s = start;
    if p.is(r"all of your \(RC\) have rear-guards\b") { return Some(num(vec![], Counted::OpenOf(Side::Me, None), Cmp::Eq, 0)); }
    if p.is(r"(?:the attacking unit|your opponent's attacking unit) is not boosted\b") { return Some(Cond::Not(Box::new(count(Side::Opp, Zone::Field, CardFilter { booster: true, ..Default::default() }, Cmp::Ge, 1)))); }
    if p.is(r"you looked at your deck by (?:your|a) card's (?:ability|effects?)(?: this turn)?\b") { return Some(Cond::TurnDid("looked", true)); }
    if p.is(r"that unit is \[?stand\]?|that boosted unit is \[?stand\]?|the unit it boosted is \[?stand\]?") && ends(p) { return Some(Cond::EvCard(CardFilter { rest: Some(false), ..Default::default() })); }
    p.s = start;
    if p.is(r"(?:the revealed card|it|that card) is (?:the card you declared|the declared card|the card declared|a card of the declared (?:kind|type)|the declared type of unit)\b") { return Some(Cond::Declared); }
    if p.is(r"it was placed by your card's ability\b") && ends(p) { return Some(Cond::PlacedBy(Some(CardFilter::default()))); }
    p.s = start;
    if p.is(r"all of the cards in your bind have different card names from this (?:unit|card)\b") { return Some(count(Side::Me, Zone::Bind, CardFilter { same_name_as_self: true, ..Default::default() }, Cmp::Eq, 0)); }
    if p.is(r"you put an? card (?:on (?:the )?(?:top|bottom) of your deck|into (?:your )?soul)\b") && ends(p) { return Some(Cond::DidVerb("put", true)); }
    p.s = start;
    if p.is(r"an attack hit your vanguard ?(?:with )?") {
        p.s = &start[start.len() - p.s.len() - usize::from(start[..start.len() - p.s.len()].ends_with(' ')) - if start[..start.len() - p.s.len()].ends_with("with ") { 5 } else { 0 }..];
        let hit = Cond::TurnDid("vg hit", true);
        if p.is(r" this turn\b") { return Some(hit); }
        if let Some(c) = p.m(&format!(r"\s*with {} in (?:its|their) card names? this turn\b", NAMES)) {
            return Some(Cond::All(vec![hit, count(Side::Me, Zone::VC, CardFilter { name_has: quoted(&c[1]), ..Default::default() }, Cmp::Ge, 1)]));
        }
        p.s = start;
    }
    if p.is(r"this unit is in the center column\b") { return Some(Cond::SelfMatches(CardFilter { middle_column: true, ..Default::default() })); }
    if p.is(r"this unit is in the \[mental pollution\] state\b") { return Some(Cond::SelfMatches(CardFilter { states: vec!["mental pollution".into()], ..Default::default() })); }
    if p.is(r"you did not use an? \[?divine skill\]? (?:during )?this fight\b") { return Some(Cond::Not(Box::new(Cond::UsedDivine))); }
    if p.is(r"you persona rode (?:during )?this fight\b") { return Some(Cond::PersonaThisFight); }
    None
}

pub(super) fn tail(p: &mut P, f: &mut CardFilter) -> bool {
    if let Some(c) = p.m(r"\s+in (?:the )?\[?(zombie|deal)\]? state\b") { f.states.push(c[1].to_lowercase()); return true; }
    if let Some(c) = p.m(r"\s+with(out)? (?:an?|any) cradle markers?\b") { if c[1].is_empty() { f.states.push("cradle".into()); } else { f.not_states.push("cradle".into()); } return true; }
    if p.is(r"\s+with the (?:declared grade|same grade as the (?:declared grade|grade (?:you )?declared(?: for this (?:effect|ability))?))\b") { f.declared = true; return true; }
    if p.is(r"\s+in (?:the )?\[mental pollution\] state\b") { f.states.push("mental pollution".into()); return true; }
    if p.is(r"\s+with the \[?retry\]? ability\b") { f.states.push("retry".into()); return true; }
    false
}

/// More of what a card says about itself.
pub(super) fn own_rule(p: &mut P, stride: bool) -> Option<SelfWhat> {
    let start = p.s;
    let r = own_rule_inner(p, stride);
    if r.is_none() { p.s = start; }
    r
}

fn own_rule_inner(p: &mut P, stride: bool) -> Option<SelfWhat> {
    const ME: &str = r"(?:(?:this (?:card|unit)|it) )?";
    if stride {
        if let Some(c) = p.m(&format!(r"{}gets grade ?\+(\d+)", ME)) { return Some(SelfWhat::StrideGrade(c[1].parse().ok()?)); }
        if let Some(c) = p.m(&format!(r"{}may be discarded as (?:an? )?grade (\d+)", ME)) { return Some(SelfWhat::StrideAs(c[1].parse().ok()?)); }
        return None;
    }
    if p.is(&format!(r"{}cannot be ridden\b", ME)) && ends(p) { return Some(SelfWhat::NoRide); }
    if p.is(&format!(r"{}can only be called to (?:the |your )?back row center \(RC\)", ME)) { return Some(SelfWhat::OnlyOn { center: true, mark: None, token: false, effects: true }); }
    if let Some(c) = p.m(&format!(r"{}cannot be normal called to (?:an? )?\(RC\) without (?:any |a )?(\w+) markers?", ME)) { return Some(SelfWhat::OnlyOn { center: false, mark: Some(c[1].to_lowercase()), token: false, effects: false }); }
    if p.is(&format!(r"{}cannot be normal called to (?:an? )?\(RC\) without a token unit", ME)) { return Some(SelfWhat::OnlyOn { center: false, mark: None, token: true, effects: false }); }
    if p.is(&format!(r"{}cannot be normal called to (?:an? )?\(RC\)(?: from hand)?", ME)) && ends(p) { return Some(SelfWhat::NoNormalCall); }
    None
}
