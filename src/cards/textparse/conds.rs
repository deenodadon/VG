//! Conditions in rarer wordings: battles and attacks so far, how a unit was
//! placed, faces and markers, comparisons with the other player.

use super::*;

const NTH: &str = "(first|second|third|fourth|fifth|sixth)";
const TURN: &str = r" (?:during )?(?:this|that) turn\b";

fn num_of(per: Per, cmp: Cmp, n: usize) -> Cond { Cond::Num { per, cmp, n: n as i64 } }
fn plain(what: Counted) -> Per { Per { parts: vec![], what, div: 1, plus: 0, max: None } }
fn not(c: Cond) -> Cond { Cond::Not(Box::new(c)) }
fn on_vc() -> CardFilter { CardFilter { circle: Some("VC".into()), ..Default::default() } }
fn past(what: &'static str, who: Side, filter: CardFilter) -> PastQuery { PastQuery { what, who: Some(who), filter, ..Default::default() } }
fn once(q: PastQuery) -> Cond { Cond::Past { q, cmp: Cmp::Ge, n: 1 } }
fn never(q: PastQuery) -> Cond { Cond::Past { q, cmp: Cmp::Eq, n: 0 } }
fn power(n: &str, dir: &str) -> Option<CardFilter> {
    let n: i64 = n.replace(',', "").parse().ok()?;
    Some(if dir.eq_ignore_ascii_case("less") { CardFilter { power_max: Some(n), ..Default::default() } } else { CardFilter { power_min: Some(n), ..Default::default() } })
}
/// Cards put on (GC) in this battle.
fn guards(filter: CardFilter) -> PastQuery { PastQuery { what: "put", filter, to: vec!["GC"], battle: true, ..Default::default() } }

/// The same without those that moved there from (RC): moving is not calling.
fn called(filter: CardFilter) -> PastQuery { PastQuery { not_from: Some("RC"), ..guards(filter) } }

pub(super) fn odd_conds(p: &mut P) -> Option<Cond> {
    let start = p.s;
    macro_rules! back { () => { p.s = start; } }

    // ── battles and attacks so far ──
    if let Some(c) = p.m(&format!(r"it (?:is|was) the {n}(?: or {n})? battle( or (?:more|later|after))? (?:of )?(?:that|this|the) turn( or (?:more|later|after))?\b", n = NTH)) {
        let or_more = !c[3].is_empty() || !c[4].is_empty();
        let one = |w: &str| ordinal(w).map(|n| Cond::BattleNo { n, or_more });
        return if c[2].is_empty() { one(&c[1]) } else { Some(Cond::Any(vec![one(&c[1])?, one(&c[2])?])) };
    }
    if let Some(c) = p.m(&format!(r"(?:the total number of attacks this turn is {n} or more|you attacked {n} or more times this turn)\b", n = NUM)) {
        return Some(num_of(plain(Counted::Battles), Cmp::Ge, parse_num(if c[1].is_empty() { &c[2] } else { &c[1] })?));
    }
    if let Some(c) = p.m(&format!(r"your opponent's attacking unit has attacked {} or more times{}", NUM, TURN)) { return Some(Cond::AttackerTimes(parse_num(&c[1])?)); }
    if let Some(c) = p.m(&format!(r"your opponent's vanguard attacked {} or more times{}", NUM, TURN)) { return Some(Cond::Past { q: PastQuery { from: vec!["VC"], ..past("attack", Side::Opp, Default::default()) }, cmp: Cmp::Ge, n: parse_num(&c[1])? }); }
    if p.is(r"a vanguard was attacked\b") { return Some(Cond::AttackingVanguard); }
    if p.is(r"your opponent's rear-guard is attacking\b") { return Some(Cond::All(vec![Cond::AttackerIs { who: Side::Opp, filter: Default::default() }, not(Cond::AttackerIs { who: Side::Opp, filter: on_vc() })])); }
    if p.is(r"it is (?:during )?the battle your other unit is being attacked\b") { return Some(Cond::AttackedIs { who: Side::Me, filter: CardFilter { other: true, ..Default::default() } }); }
    if p.is(r"it is during the battle in which your opponent's ") {
        if let Some((f, h)) = filter(p) { if p.is(r" attacked\b") { return Some(Cond::AttackerIs { who: Side::Opp, filter: if h == Head::Van { CardFilter { circle: Some("VC".into()), ..f } } else { f } }); } }
        back!();
    }
    if p.is(r"your ") {
        if let Some((f, h)) = filter(p) {
            if p.is(&format!(r" attacked{}", TURN)) { return Some(once(PastQuery { from: match h { Head::Van => vec!["VC"], Head::Rear => vec!["RC"], _ => vec![] }, ..past("attack", Side::Me, f) })); }
            // "your rear-guard did not [Stand] this battle phase"
            if let Some(c) = p.m(r" (did not )?\[?stand\]?(?: by (?:(?:an?|your) card's|card) (ability|effect|abilities|effects))? (?:during )?(?:this battle phase|the battle phase this turn|this turn)\b") {
                let by = if c[2].is_empty() { PastBy::Any } else { PastBy::Effect };
                let phase = c[0].to_lowercase().contains("battle phase").then_some("battle");
                let q = PastQuery { phase, from: match h { Head::Van => vec!["VC"], Head::Rear => vec!["RC"], _ => vec![] }, by, ..past("stood", Side::Me, f) };
                return Some(if c[1].is_empty() { once(q) } else { never(q) });
            }
        }
        back!();
    }

    // ── what guarded and what was revealed in this battle ──
    if let Some(c) = p.m(r"(no guardians were called(?: to \(GC\))?|no cards were put on \(GC\)) (?:for|during|in)? ?(?:this|that) battle\b") { return Some(never(if c[1].to_lowercase().contains("called") { called(Default::default()) } else { guards(Default::default()) })); }
    if p.is(r"your opponent did not call ") {
        if let Some((f, _)) = filter(p) { if p.is(r"(?: from hand)?(?: to \(GC\))? (?:for|during|in) (?:this|that) battle\b") { return Some(never(PastQuery { who: Some(Side::Opp), ..called(f) })); } }
        back!();
    }
    if let Some(c) = p.m(&format!(r"your opponent called a total of {}( or more)? ", NUM)) {
        if let Some((f, _)) = filter(p) { if p.is(r" to \(GC\) (?:for|during|in) (?:this|that) battle\b") { return Some(Cond::Past { q: PastQuery { who: Some(Side::Opp), ..called(f) }, cmp: if c[2].is_empty() { Cmp::Eq } else { Cmp::Ge }, n: parse_num(&c[1])? }); } }
        back!();
    }
    if p.is(r"that was the first guardian put during the battle this unit attacked\b") { return Some(Cond::All(vec![Cond::InBattle { boosting: false }, Cond::Past { q: guards(Default::default()), cmp: Cmp::Eq, n: 1 }])); }
    if let Some(c) = p.m(r"(?:that battle's|your|this unit's) drive checks? (did not reveal|revealed) (?:an? |any )?") {
        if let Some((filter, _)) = filter(p) {
            let whole = p.is(TURN);
            if !whole { p.is(r" (?:for|during|in) (?:this|that) battle\b"); }
            if ends(p) {
                let no = c[1].to_lowercase().starts_with("did");
                let k = if whole { once(PastQuery { to: vec!["drive"], ..past("revealed", Side::Me, filter) }) } else { Cond::BattleReveal { filter, n: 1 } };
                return Some(if no { not(k) } else { k });
            }
        }
        back!();
    }

    // ── this card, that unit ──
    if let Some(c) = p.m(&format!(r"this unit attacked {} or more times{}", NUM, TURN)) { return Some(Cond::Past { q: past("attack", Side::Me, CardFilter { is_self: true, ..Default::default() }), cmp: Cmp::Ge, n: parse_num(&c[1])? }); }
    if p.is(r"your vanguard is being attacked\b") { return Some(Cond::AttackedIs { who: Side::Me, filter: on_vc() }); }
    if p.is(&format!(r"a unit dominated by you attacked{}", TURN)) { return Some(once(PastQuery { to: vec!["dominated"], what: "attack", ..Default::default() })); }
    if let Some(c) = p.m(r"this (?:card|unit) is face (up|down)\b") { return Some(Cond::SelfMatches(CardFilter { face_up: Some(c[1].eq_ignore_ascii_case("up")), ..Default::default() })); }
    if p.is(r"this unit was boosted\b") && ends(p) { return Some(Cond::SelfBoosted); }
    back!();
    if p.is(r"this unit is at \[?rest\]?") { return Some(Cond::SelfMatches(CardFilter { rest: Some(true), ..Default::default() })); }
    if p.is(r"this unit is on \(VC\) or an additional \(RC\)") { return Some(Cond::Any(vec![Cond::SelfOn(vec![Zone::VC]), Cond::OnExtra])); }
    if p.is(r"this card is in (?:your )?drop or is an originaldress\b") { return Some(Cond::SelfOn(vec![Zone::Drop, Zone::Dress])); }
    if p.is(r"this unit has an equip gauge\b") { return Some(Cond::SelfMatches(CardFilter { under: Some(("gauge".into(), 1)), ..Default::default() })); }
    if let Some(c) = p.m(&format!(r"this unit is armed with {} or more cards\b", NUM)) { return Some(Cond::SelfMatches(CardFilter { under: Some(("arms".into(), parse_num(&c[1])?)), ..Default::default() })); }
    if let Some(c) = p.m(r"this unit's original power is (\d[\d,]*\d)(?: or (less|greater|more))?") { return Some(Cond::SelfMatches(printed(&c[1], &c[2])?)); }
    if let Some(c) = p.m(r"this unit's battle opponent's power is ([\d,]+) or (less|greater|more)\b") {
        let f = power(&c[1], &c[2])?;
        return Some(Cond::Any(vec![Cond::All(vec![Cond::InBattle { boosting: false }, Cond::AttackedIs { who: Side::Opp, filter: f.clone() }]), Cond::All(vec![Cond::AttackedIs { who: Side::Me, filter: CardFilter { is_self: true, ..Default::default() } }, Cond::AttackerIs { who: Side::Opp, filter: f }])]));
    }
    if p.is(&format!(r"this unit was unlocked{}", TURN)) { return Some(once(past("unlocked", Side::Me, CardFilter { is_self: true, ..Default::default() }))); }
    if let Some(c) = p.m(&format!(r"(?:this unit was )?placed (?:on \(RC\) )?by (riding from|the ability of|an?|your vanguard's) ?(?:cards?'s? ability)?")) {
        let w = c[1].to_lowercase();
        if w == "a" || w == "an" { if c[0].to_lowercase().ends_with("ability") && p.is(TURN) { return Some(Cond::PlacedBy(None)); } }
        else if !w.starts_with("your") && !c[0].to_lowercase().ends_with("card's ability") {
            p.is(r"your |an? ");
            if let Some((f, h)) = filter(p) {
                let heart = h == Head::Card && p.is(r" heart\b");
                let turn = p.is(TURN);
                if !heart && (turn || ends(p)) { return Some(if w.starts_with("riding") { Cond::RodeFrom(f) } else { Cond::PlacedBy(Some(f)) }); }
            }
        }
        back!();
    }
    if p.is(r"this unit was chosen by your vanguard's ability") { if p.is(TURN) { return Some(Cond::ChosenBy(on_vc())); } back!(); }
    if let Some(c) = p.m(r"(that unit|your opponent's attacking unit|the attacking unit)'s power is ([\d,]+) or (less|greater|more)\b") {
        let f = power(&c[2], &c[3])?;
        let by = |who, filter| Cond::AttackerIs { who, filter };
        return Some(match &c[1].to_lowercase()[..4] { "that" => Cond::EvCard(f), "your" => by(Side::Opp, f), _ => Cond::Any(vec![by(Side::Me, f.clone()), by(Side::Opp, f)]) });
    }
    if let Some(c) = p.m(r"that unit's original critical is (\d+)\b") { return Some(Cond::EvCard(CardFilter { printed_critical: c[1].parse().ok(), ..Default::default() })); }
    if let Some(c) = p.m(r"that (?:unit|card)'s original grade is (\d+) or (less|greater|more)\b") { let mut f = CardFilter::default(); grade_words(&mut f, &c[1], &c[2]); if cached(r"(?i)\bif it is not\b").is_match(p.s) { back!(); return None; } return Some(Cond::EvCard(f)); }
    if let Some(c) = p.m(r"it was (not )?placed this turn\b") { let k = Cond::EvCard(CardFilter { placed: Some(0), ..Default::default() }); return Some(if c[1].is_empty() { k } else { not(k) }); }
    if p.is(r"it was placed other than during the battle phase\b") { return Some(Cond::Phase("battle", false)); }
    if p.is(r"it was an? \[?overdress\]?") { return Some(Cond::EvCard(CardFilter { states: vec!["overdress".into()], ..Default::default() })); }
    if let Some(c) = p.m(r"the boosted unit (?:is \[(stand|rest)\]|has )") {
        if !c[1].is_empty() { return Some(Cond::EvBoosted { vg_only: false, filter: CardFilter { rest: Some(c[1].eq_ignore_ascii_case("rest")), ..Default::default() } }); }
        if let Some(c) = p.m(&format!(r"{} in its card name", NAMES)) { return Some(Cond::EvBoosted { vg_only: false, filter: CardFilter { name_has: quoted(&c[1]), ..Default::default() } }); }
        back!();
    }

    // ── vanguards ──
    if let Some(c) = p.m(r"the power of your opponent's vanguard is ([\d,]+) or (less|greater|more)\b") { return Some(count(Side::Opp, Zone::VC, power(&c[1], &c[2])?, Cmp::Ge, 1)); }
    if p.is(r"your opponent's vanguard's current power is different from its original power\b") { return Some(count(Side::Opp, Zone::VC, CardFilter { power_changed: true, ..Default::default() }, Cmp::Ge, 1)); }
    if p.is(r"your vanguard's grade is (?:equal to or less|less than or equal|equal to or lower|the same as or less)(?: than| to)? your opponent's(?: vanguard(?:'s grade)?)?") { return Some(Cond::VgGrade(Versus::LessEq)); }
    if let Some(c) = p.m(r"your vanguard's clan is only <([^<>]+)>|your vanguard has only one clan\b") {
        return Some(count(Side::Me, Zone::VC, CardFilter { groups: if c[1].is_empty() { vec![] } else { vec![c[1].trim().to_lowercase()] }, one_clan: true, ..Default::default() }, Cmp::Ge, 1));
    }
    if p.is(r"your vanguard is \[?blazing\]?\b") { return Some(count(Side::Me, Zone::VC, CardFilter { states: vec!["blazing".into()], ..Default::default() }, Cmp::Ge, 1)); }
    if let Some(c) = p.m(r"your vanguard has the \[?(powerful|brave|glitter|boost|charge|hollow|harmony|wave|blaze)\]? ability\b") { return Some(count(Side::Me, Zone::VC, CardFilter { words: vec![c[1].to_lowercase()], ..Default::default() }, Cmp::Ge, 1)); }
    if p.is(r"your opponent's vanguard is deleted\b|your opponent has a deleted vanguard\b") { return Some(count(Side::Opp, Zone::VC, CardFilter { states: vec!["deleted".into()], ..Default::default() }, Cmp::Ge, 1)); }
    if p.is(r"your heart card is ") { if let Some((f, _)) = filter(p) { if ends(p) { return Some(count(Side::Me, Zone::Heart, f, Cmp::Ge, 1)); } } back!(); }
    if p.is(r"you have a heart card with original power ") {
        if let Some(c) = p.m(r"([\d,]+) or (less|greater|more)\b") { return Some(count(Side::Me, Zone::Heart, printed(&c[1], &c[2])?, Cmp::Ge, 1)); }
        back!();
    }
    if let Some(c) = p.m(&format!(r"you have {} heart cards\b", NUM)) { return Some(count(Side::Me, Zone::Heart, Default::default(), Cmp::Eq, parse_num(&c[1])?)); }

    // ── all units ──
    if let Some(c) = p.m(r"all (?:of )?(your opponent's vanguard and rear-guards|your units|(?:all )?fighters' units|your front row rear-guards) (?:are|is) \[(rest|stand)\]") {
        let bad = CardFilter { rest: Some(c[2].eq_ignore_ascii_case("stand")), ..Default::default() };
        let none = |w, z, f| count(w, z, f, Cmp::Eq, 0);
        return Some(match c[1].to_lowercase().as_str() {
            "your units" => none(Side::Me, Zone::Field, bad),
            "your front row rear-guards" => Cond::All(vec![count(Side::Me, Zone::RC, CardFilter { front: Some(true), ..Default::default() }, Cmp::Ge, 1), none(Side::Me, Zone::RC, CardFilter { front: Some(true), ..bad })]),
            w if w.starts_with("your opp") => none(Side::Opp, Zone::Field, bad),
            _ => Cond::All(vec![none(Side::Me, Zone::Field, bad.clone()), none(Side::Opp, Zone::Field, bad)]),
        });
    }
    if p.is(r"all of the \(RC\) in your front row have rear-guards\b") { return Some(num_of(plain(Counted::OpenOf(Side::Me, Some(true))), Cmp::Eq, 0)); }
    if let Some(c) = p.m(&format!(r"all of your units have {} in their different card names\b", NAMES)) {
        let f = CardFilter { name_has: quoted(&c[1]), ..Default::default() };
        return Some(Cond::All(vec![Cond::AllAre { zone: Zone::Field, filter: f }, Cond::Nums { a: Per::cards(Side::Me, Zone::Field, Default::default()), cmp: Versus::Same, b: Per::cards(Side::Me, Zone::Field, CardFilter { distinct: Some(Distinct::Names), ..Default::default() }) }]));
    }

    // ── markers ──
    if let Some(c) = p.m(&format!(r"you have {}(?: or more)? (force|accel|protect) markers?(?: on your circles?)?\b", NUM)) { return Some(num_of(plain(Counted::Marks(Side::Me, c[2].to_lowercase())), Cmp::Ge, parse_num(&c[1])?)); }
    if let Some(c) = p.m(r"this unit's circle has an? (force|accel|protect) marker\b") { return Some(Cond::SelfMatches(CardFilter { marker: Some(c[1].to_lowercase()), ..Default::default() })); }
    if let Some(c) = p.m(&format!(r"your \(RC\) has {} or more (?-i:([A-Z]\w+)) markers\b", NUM)) { return Some(num_of(plain(Counted::Marks(Side::Me, c[2].to_lowercase())), Cmp::Ge, parse_num(&c[1])?)); }
    if p.is(r"there is a marker on any player's circle or unit\b") { return Some(Cond::Any([Side::Me, Side::Opp].into_iter().map(|w| num_of(plain(Counted::Marks(w, "*".into())), Cmp::Ge, 1)).collect())); }

    // ── amounts ──
    if let Some(c) = p.m(&format!(r"(?:your deck has {n} or (less|more) cards|the number of cards in your deck is {n} or (less|more))\b", n = NUM)) {
        let (n, w) = if c[1].is_empty() { (&c[3], &c[4]) } else { (&c[1], &c[2]) };
        return Some(count(Side::Me, Zone::Deck, Default::default(), if w.eq_ignore_ascii_case("less") { Cmp::Le } else { Cmp::Ge }, parse_num(n)?));
    }
    if let Some(c) = p.m(&format!(r"there are cards of {} or more different grades in your (soul|drop|bind)\b", NUM)) { return Some(count(Side::Me, zone_word(&c[2])?, CardFilter { distinct: Some(Distinct::Grades), ..Default::default() }, Cmp::Ge, parse_num(&c[1])?)); }
    if let Some(c) = p.m(&format!(r"(?:there are {n} or more types of trigger icons in your (soul|drop|bind)|your (soul|drop|bind) has {n} or more types of trigger icons)\b", n = NUM)) {
        let (n, z) = if c[1].is_empty() { (&c[4], &c[3]) } else { (&c[1], &c[2]) };
        return Some(count(Side::Me, zone_word(z)?, CardFilter { kind: Some(Kind::TriggerUnit), distinct: Some(Distinct::Triggers), ..Default::default() }, Cmp::Ge, parse_num(n)?));
    }
    if let Some(c) = p.m(r"the number of units you have is (more|greater|less|fewer) than your opponent's\b") {
        let more = !c[1].to_lowercase().ends_with("ss") && !c[1].eq_ignore_ascii_case("fewer");
        return Some(Cond::Nums { a: Per::cards(Side::Me, Zone::Field, Default::default()), cmp: if more { Versus::More } else { Versus::Less }, b: Per::cards(Side::Opp, Zone::Field, Default::default()) });
    }
    if let Some(c) = p.m(r"your (damage|hand|soul) has (more|less|fewer) cards than your opponent's\b") { return Some(Cond::Versus { zone: zone_word(&c[1])?, cmp: if c[2].eq_ignore_ascii_case("more") { Versus::More } else { Versus::Less } }); }
    if let Some(c) = p.m(r"the number of cards in your (hand|damage|soul) is the same as or (less|more|greater) than your opponent's\b") { return Some(Cond::Versus { zone: zone_word(&c[1])?, cmp: if c[2].eq_ignore_ascii_case("less") { Versus::LessEq } else { Versus::MoreEq } }); }
    if let Some(c) = p.m(&format!(r"you have {} or more rear-guards more than cards in your hand\b", NUM)) {
        let mut hand = Per::cards(Side::Me, Zone::Hand, Default::default());
        hand.plus = parse_num(&c[1])? as i64;
        return Some(Cond::Nums { a: Per::cards(Side::Me, Zone::RC, Default::default()), cmp: Versus::MoreEq, b: hand });
    }
    if let Some(c) = p.m(r"the number of ").map(|_| ()) {
        let _ = c;
        if let Some((f, h)) = filter(p) {
            if p.is(r" your opponent has") { if let (Some(z), Some((n, cmp))) = (field_zone(h), amount_is(p)) { return Some(count(Side::Opp, z, f, cmp, n)); } }
            else if h != Head::Card || f.front.is_some() { if let (Some(z), Some((n, cmp))) = (field_zone(h), amount_is(p)) { return Some(count(Side::Me, z, f, cmp, n)); } }
        }
        back!();
    }

    // ── named cards in places ──
    if let Some(c) = p.m(&format!(r#"("[^"]+") is (not )?(?:on|in) your ({}|\((?:VC|RC|VC/RC)\))"#, ZW)) {
        return Some(count(Side::Me, zone_word(&c[3])?, CardFilter { names: quoted(&c[1]), ..Default::default() }, if c[2].is_empty() { Cmp::Ge } else { Cmp::Eq }, usize::from(c[2].is_empty())));
    }
    if p.is(r"you have ") {
        let at = p.s;
        let several = p.s.starts_with('"') || p.is(r"an? ");
        if several {
            if let Some((f, h)) = filter(p) {
                let place = |p: &mut P| p.m(&format!(r" (?:on|in) (?:your )?({}|\((?:VC|RC|VC/RC)\))", ZW)).and_then(|c| zone_word(&c[1]));
                // "a X on your (VC) or in your soul"
                if let Some(z) = place(p) {
                    if p.is(r" or") {
                        if let Some(y) = place(p) { if ends(p) { return Some(Cond::Any(vec![count(Side::Me, z, f.clone(), Cmp::Ge, 1), count(Side::Me, y, f, Cmp::Ge, 1)])); } }
                    } else if ends(p) { return Some(count(Side::Me, z, f, Cmp::Ge, 1)); }
                }
                // "a X and a Y on your (VC/RC)"
                if p.is(r" and (?:an? )?") {
                    if let Some((g, k)) = filter(p) {
                        let zs = place(p).map(|z| (z, z)).or_else(|| Some((field_zone(h).filter(|_| h != Head::Unit)?, field_zone(k)?)));
                        if let (Some((y, z)), true) = (zs, ends(p)) { return Some(Cond::All(vec![count(Side::Me, y, f, Cmp::Ge, 1), count(Side::Me, z, g, Cmp::Ge, 1)])); }
                    }
                }
            }
        }
        p.s = at;
        if let Some(c) = p.m(&format!(r"{} ", NUM)) {
            if let Some((f, h)) = filter(p) { if h == Head::Van && ends(p) { return Some(count(Side::Me, Zone::VC, f, Cmp::Ge, parse_num(&c[1])?)); } }
        }
        p.s = at;
        if let Some(c) = p.m(r"a card in your (soul|drop|bind|damage|hand) with the same card name as your vanguard\b") { return Some(count(Side::Me, zone_word(&c[1])?, CardFilter { same_name_as_vg: true, ..Default::default() }, Cmp::Ge, 1)); }
        back!();
    }
    if p.is(r"your opponent has a face down card in their \(VC\) or bind\b") {
        return Some(Cond::Any(vec![count(Side::Opp, Zone::Bind, CardFilter { face_up: Some(false), ..Default::default() }, Cmp::Ge, 1), count(Side::Opp, Zone::VC, CardFilter { states: vec!["deleted".into()], ..Default::default() }, Cmp::Ge, 1)]));
    }

    // ── earlier this turn ──
    if let Some(c) = p.m(r"you played a (blitz|normal|set) order (?:during )?(?:that|this) battle\b") {
        let kind = Some(match c[1].to_lowercase().as_str() { "blitz" => Kind::BlitzOrder, "set" => Kind::SetOrder, _ => Kind::NormalOrder });
        return Some(once(PastQuery { battle: true, ..past("played", Side::Me, CardFilter { kind, ..Default::default() }) }));
    }
    if let Some(c) = p.m(&format!(r#"you played ("[^"]+") and ("[^"]+"){}"#, TURN)) {
        let one = |s: &str| once(past("played", Side::Me, CardFilter { names: quoted(s), ..Default::default() }));
        return Some(Cond::All(vec![one(&c[1]), one(&c[2])]));
    }
    if let Some(c) = p.m(&format!(r"an? (<[^<>]+>) music has been played{}", TURN)) { return Some(once(PastQuery { what: "played", filter: CardFilter { groups: grouped(&c[1]), types: vec!["music".into()], ..Default::default() }, ..Default::default() })); }
    if let Some(c) = p.m(&format!(r"you rode a grade (\d)(?: or (less|greater|more))?{}", TURN)) {
        let mut f = CardFilter::default();
        grade_words(&mut f, &c[1], &c[2]);
        return Some(once(past("rode", Side::Me, f)));
    }
    if p.is(r"your opponent does not have (?:any |a )?rear-guards? in the same column as this unit\b") { return Some(count(Side::Opp, Zone::RC, CardFilter { same_column: true, ..Default::default() }, Cmp::Eq, 0)); }
    if p.is(r"you rode an? ") {
        if let Some((f, _)) = filter(p) { if p.is(TURN) { return Some(once(past("rode", Side::Me, f))); } }
        back!();
    }
    if p.is(&format!(r"your opponent did not unlock any locked cards{}", TURN)) { return Some(never(past("unlocked", Side::Opp, Default::default()))); }
    if p.is(&format!(r"your other unit's power was increased by trigger effects{}", TURN)) { return Some(once(past("trigger power", Side::Me, CardFilter { other: true, ..Default::default() }))); }
    if p.is(&format!(r"your opponent's card was imprisoned(?: in your prison)?{}", TURN)) { return Some(once(PastQuery { to: vec!["prison"], ..past("put", Side::Opp, Default::default()) })); }
    if p.is(r"you used (?:a|the) \[?divine skill\]?") {
        if p.is(r" this fight\b") { return Some(Cond::UsedDivine); }
        let f = if p.is(r" of (?:your |an? )") { filter(p).map(|x| x.0) } else { Some(Default::default()) };
        if let Some(f) = f {
            let battle = p.is(r" this battle\b");
            if battle || p.is(TURN) { return Some(once(PastQuery { battle, ..past("divine", Side::Me, f) })); }
        }
        back!();
    }
    None
}

/// "original Power 10000 or less"
fn printed(n: &str, dir: &str) -> Option<CardFilter> {
    let n: i64 = n.replace(',', "").parse().ok()?;
    let mut f = CardFilter::default();
    if !dir.eq_ignore_ascii_case("less") { f.printed_min = Some(n); }
    if dir.is_empty() || dir.eq_ignore_ascii_case("less") { f.printed_max = Some(n); }
    Some(f)
}

fn amount_is(p: &mut P) -> Option<(usize, Cmp)> {
    let c = p.m(&format!(r"\s+(?:is|are) {}(?: or (more|less|greater))?\b", NUM))?;
    Some((parse_num(&c[1])?, match c[2].to_lowercase().as_str() { "less" => Cmp::Le, "" => Cmp::Eq, _ => Cmp::Ge }))
}
