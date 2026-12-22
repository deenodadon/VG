//! Persona Gauges and Arcana markers.
use super::*;

const MARKER: &str = r#""([^"]+)" arcana markers?"#;
const AWAKE: &str = r"(awaken|transfigure|transform)";

fn marks(name: Option<&str>) -> Per { Per { parts: vec![], what: Counted::Arcana(name.map(|n| low(n))), div: 1, plus: 0, max: None } }

/// "[Skill] Agi - ..." becomes an ability of its own, used through the unit.
pub(super) fn skills(t: &str) -> String {
    sub(t, r"(?m)^\s*\[Skill\] ([^\n]+?) - ", "[AUTO]«skill $1»:When this unit attacks, ")
}

/// The name of a skill, and its text without the mark.
pub(super) fn skill_name(body: &str) -> Option<(String, &str)> {
    let c = cached(r"^«skill ([^»]+)»").captures(body)?;
    Some((c[1].to_string(), &body[c[0].len()..]))
}

pub(super) fn amount(p: &mut P) -> Option<Per> {
    if let Some(c) = p.m(&format!(r"{} in your order zone\b", MARKER)) { return Some(marks(Some(&c[1]))); }
    if p.is(r"arcana markers? in your order zone\b") { return Some(marks(None)); }
    None
}

pub(super) fn cond(p: &mut P) -> Option<Cond> {
    let start = p.s;
    if let Some(c) = p.m(&format!(r"your order zone has {}(?: or (more|less))? ", NUM)) {
        if let Some(k) = p.m(MARKER) {
            let cmp = match c[2].to_lowercase().as_str() { "less" => Cmp::Le, "more" => Cmp::Ge, _ => Cmp::Ge };
            return Some(Cond::Num { per: marks(Some(&k[1])), cmp, n: parse_num(&c[1])? as i64 });
        }
        p.s = start;
    }
    if let Some(c) = p.m(&format!(r"(this unit|your vanguard) has {}(?: or more)? persona gauges?\b", NUM)) {
        let f = CardFilter { under: Some(("persona".into(), parse_num(&c[2])?)), ..Default::default() };
        return Some(if c[1].to_lowercase().starts_with("this") { Cond::SelfMatches(f) } else { count(Side::Me, Zone::VC, f, Cmp::Ge, 1) });
    }
    None
}

pub(super) fn tail(p: &mut P, f: &mut CardFilter) -> bool {
    if p.is(r"\s+with one persona gauge\b") { f.under = Some(("persona".into(), 1)); f.under_max = Some(1); return true; }
    if p.is(r"\s+with (?:a )?persona gauges?\b") { f.under = Some(("persona".into(), 1)); return true; }
    if let Some(c) = p.m(r#"(?:\s+and)?\s+without "([^"]+)" as its persona gauge\b"#) { f.no_persona = Some(low(&c[1])); return true; }
    false
}

pub(super) fn step(p: &mut P, fx: &mut Fx) -> Option<Step> {
    let start = p.s;
    if p.is(r"choose a \[?skill\]? from this unit's persona gauge, and use it\b") { return Some(Step::Persona(PersonaDo::Skill)); }
    if let Some(c) = p.m(r"put an? (.+?) token as (this unit|your vanguard)'s persona gauge\b") {
        if !token_ok(&c[1], false) { p.s = start; return None; }
        return Some(Step::Persona(PersonaDo::Gauge { on: if c[2].to_lowercase().starts_with("this") { Target::This } else { Target::Group { who: Side::Me, zone: Zone::VC, filter: Default::default() } }, name: low(&c[1]) }));
    }
    if let Some(c) = p.m(&format!(r"put an? {} in(?:to)? (?:your|the) order zone\b", MARKER)) { return Some(Step::Persona(PersonaDo::Marker(low(&c[1])))); }
    if p.is(r"put an arcana marker (?:that corresponds|corresponding) to that unit(?:'s arcana)? in(?:to)? (?:your|the) order zone\b") {
        return Some(Step::Persona(PersonaDo::MarkerOf(it_target(fx))));
    }
    if p.is(&format!(r"{} that unit's persona gauge\b", AWAKE)) { return Some(Step::Persona(PersonaDo::Raise { of: it_target(fx), arcana: false })); }
    if let Some(c) = p.m(&format!(r"{} all of your ", AWAKE)) {
        let (f, h) = filter(p)?;
        if h != Head::Unit || !p.is(&format!(r"(?:'s?)? persona gauges that can {}\b", AWAKE)) { p.s = start; return None; }
        return Some(Step::Persona(PersonaDo::Raise { of: Target::Group { who: Side::Me, zone: Zone::Field, filter: f }, arcana: !c[1].eq_ignore_ascii_case("awaken") }));
    }
    if p.is(r"awaken that persona gauge again\b") { return Some(Step::Persona(PersonaDo::Again)); }
    None
}

pub(super) fn timing(p: &mut P) -> Option<Trigger> {
    let start = p.s;
    let t = |on: Vec<&'static str>, when| Trigger { on, any: true, when, zones: vec!["order"], ..Default::default() };
    if p.is(r"when your persona gauge is put\b") { return Some(t(vec!["persona_put"], vec![Cond::EvMine(Side::Me)])); }
    if p.is(r"at the beginning of your turn, or when your arcana marker is put, or when your persona gauge is put\b") {
        return Some(t(vec!["turn_start", "arcana_put", "persona_put"], vec![Cond::EvMine(Side::Me)]));
    }
    if p.is(r"when your ") {
        let read = (|| {
            let (a, _) = filter(p)?;
            p.m(r" is placed on \(VC\), your ")?;
            let (b, _) = filter(p)?;
            p.m(r" is placed on \(RC\), or your ")?;
            let (c, _) = filter(p)?;
            p.m(r" is put on \(GC\)")?;
            let one = |f: CardFilter, z: Zone| Cond::All(vec![Cond::EvCard(f), Cond::EvCardOn(vec![z])]);
            Some(vec![Cond::EvMine(Side::Me), Cond::Any(vec![one(a, Zone::VC), one(b, Zone::RC), one(c, Zone::GC)])])
        })();
        if let Some(when) = read { return Some(Trigger { about_other: true, ..t(vec!["placed"], when) }); }
    }
    p.s = start;
    None
}

/// "Arcana: 0 The Fool/XX Judgement" and "Awaken: Isis" in front of the abilities.
pub(super) fn printed(n: &str, r: &mut CardRules) {
    if let Some(c) = cached(r"(?im)^\s*arcana: ([^\n]+)$").captures(n) { r.arcana = c[1].split('/').map(low).map(|x| x.trim().to_string()).collect(); }
    if let Some(c) = cached(r"(?im)^\s*(?:awaken|transfigure|transform): ([^\n(]+)").captures(n) { r.becomes = Some(low(c[1].trim())); }
    if cached(r"(?i)you can put up to three arcana markers with the same card name in your order zone").is_match(n) { r.three_arcana = true; }
}
