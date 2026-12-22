//! Printed card text -> abilities the engine can run.
//!
//! The parser never guesses. Timing, zone, every "if" and the whole cost must
//! be understood, or the ability is not offered at all (the player handles it
//! with the Manual panel). When only a later part of the effect is unknown the
//! known part runs and the rest is named in the battle log.
use crate::cards::effects::*;
use crate::cards::types::*;
use crate::engine::ctx::AbilityCtx;
use regex::Regex;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

const NUM: &str = r"(a|an|one|two|three|four|five|six|seven|eight|nine|ten|eleven|twelve|thirteen|fourteen|fifteen|\d+)";
const NAMES: &str = r#"((?:cards? )?"[^"]+"(?:(?:, or |, | or )"[^"]+")*)"#;
const GROUPS: &str = r"(<[^<>]+>(?:(?:, or |, | or )<[^<>]+>)*)";
thread_local! {
    /// abilities in quotes, cut out of the text while it is parsed
    static QUOTED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    /// the shortest rest of the text a rule could not read (for measuring)
    static STUCK: RefCell<String> = const { RefCell::new(String::new()) };
}

fn stuck(rest: &str) {
    STUCK.with(|s| {
        let mut s = s.borrow_mut();
        if s.is_empty() || rest.len() < s.len() { *s = rest.to_string(); }
    });
}

/// Replace every quoted ability, such as "[AUTO](VC):When ...", with a mark,
/// so its words are not mistaken for this card's own ability.
fn cut_quoted(s: &str) -> String {
    let open = cached(r#"(?i)"\[(?:auto|act|cont)\]"#);
    let (mut out, mut rest) = (String::new(), s);
    while let Some(m) = open.find(rest) {
        let inner = &rest[m.start() + 1..];
        let Some(end) = inner.find(".\"").map(|i| i + 1).or_else(|| cached(r#"" until|"\.?\s*(?:\n|$)"#).find(inner).map(|x| x.start())) else { break };
        out.push_str(&rest[..m.start()]);
        QUOTED.with(|q| {
            let mut q = q.borrow_mut();
            out.push_str(&format!("«{}»", q.len()));
            q.push(inner[..end].to_string());
        });
        rest = &inner[end + 1..];
    }
    out.push_str(rest);
    out
}

fn put_back(s: &str) -> String {
    cached(r"«(\d+)»").replace_all(s, |c: &regex::Captures| QUOTED.with(|q| format!("\"{}\"", q.borrow().get(c[1].parse::<usize>().unwrap_or(0)).cloned().unwrap_or_default()))).into_owned()
}

const IT: &str = r"(?:it|them|that (?:unit|card)|those (?:units|cards)|the chosen (?:unit|card)s?|that called unit|those called units)";

fn parse_num(s: &str) -> Option<usize> {
    if let Ok(n) = s.trim().parse::<usize>() { return Some(n); }
    const W: [&str; 16] = ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "thirteen", "fourteen", "fifteen"];
    let l = s.trim().to_lowercase();
    if l == "a" || l == "an" { return Some(1); }
    W.iter().position(|w| *w == l)
}

/// The patterns are a fixed set, so each is compiled once and kept. (Cloning a
/// `Regex` instead would drop its working memory every time.)
fn cached(re: &str) -> &'static Regex {
    thread_local!(static C: RefCell<HashMap<String, &'static Regex>> = RefCell::new(HashMap::new()));
    C.with(|c| {
        let mut c = c.borrow_mut();
        if let Some(r) = c.get(re) { return *r; }
        let r: &'static Regex = Box::leak(Box::new(Regex::new(re).unwrap()));
        c.insert(re.to_string(), r);
        r
    })
}

fn sub(s: &str, re: &str, to: &str) -> String { cached(re).replace_all(s, to).into_owned() }

/// One spelling for the many ways the same thing is printed.
pub fn normalize(t: &str) -> String {
    let mut s: String = t
        .chars()
        .map(|c| match c {
            '【' | '［' => '[', '】' | '］' => ']', '：' => ':', '（' => '(', '）' => ')', '＋' => '+',
            '－' | '−' | '‐' | '–' => '-', '“' | '”' => '"', '’' | '‘' => '\'', '\u{a0}' | '\u{3000}' | '\t' => ' ', '，' => ',', '≪' => '<', '≫' => '>', c => c,
        })
        .collect();
    s = sub(&s, r"(?i)&lt;?", "<");
    s = sub(&s, r"(?i)&gt;?", ">");
    s = sub(&s, r"<<+", "<");
    s = sub(&s, r">>+", ">");
    s = sub(&s, r"(?i)\bCOST\s*\[", "[COST][");
    s = sub(&s, r"(?i)\[\[COST\]", "[COST]");
    s = sub(&s, r"(?i)\[COST\]\s*\[", "[COST][");
    s = sub(&s, r"(?i)\b(counter|soul|energy)[ -](blast|charge)\s*\(?(\d+)\)?", "$1-$2 $3");
    s = sub(&s, r"(?i)\b(counter|soul|energy)[ -](blast|charge)\b", "$1-$2");
    // [Soul-Charge 1] is an instruction, not a cost
    // brackets closed too early in the official feed: "[Counter-Blast 1] & retire this unit]"
    s = sub(&s, r"(?i)\[(counter|soul|energy)-blast\](\s*\d+)", "[$1-blast$2");
    s = sub(&s, r"(?i)\[((?:counter|soul|energy)-blast \d+)\]\s*-?\s*((?:&|cards?\b|grade\b|or\b)[^\[\]]*(?:\[[^\[\]]*\][^\[\]]*)?\])", "[$1 $2");
    s = sub(&s, r"(?i)\[(counter|soul|energy)-charge\s*(\d*)\]", "$1-charge $2");
    s = sub(&s, r"(?i)\b(limit|generation)[ -]break\b", "$1-break");
    s = sub(&s, r"(?i)\brear ?guard", "rear-guard");
    s = sub(&s, r"(?i)\b(drop|damage|bind) zone\b", "$1");
    s = sub(&s, r"(?i)\[(power|critical|shield|drive)\]", "$1");
    s = sub(&s, r"(?i)\b(power|critical|shield|drive)\s*([+-])\s*(\d)", "$1$2$3");
    s = sub(&s, r"(?i)\bnamed /([^/\n]+)/", "named \"$1\"");
    s = sub(&s, r"(?i)&#91;", "[");
    s = sub(&s, r"(?i)&#93;", "]");
    s = sub(&s, r"(?i)\bhis or her\b", "their");
    s = sub(&s, r"(?i)\boriginal card name", "card name");
    s = sub(&s, r"(?i)\bG units? \[stride\]", "G unit [Stride]");
    s = sub(&s, r"(?i)\bthe battle that (this|your|it)\b", "the battle $1");
    s = sub(&s, r"(?i)\bhave (this unit|it|that unit) get\b", "$1 gets");
    s = sub(&s, r"(?i)\byour opponent (puts|returns|binds) (that|it|them|those)\b", "you $1 $2");
    s = sub(&s, r"(?i)\byou (put|return|bind)s (that|it|them|those)\b", "$1 $2");
    s = sub(&s, r"(?i)\bat the end of battle\b", "at the end of the battle");
    s = sub(&s, r"(?i)\bend of battle\b", "end of that battle");
    s = sub(&s, r"(?i)\bopponents'", "opponent's");
    s = sub(&s, r"(?i)\b(?:of|by) the effects? of your opponent's cards\b", "by your opponent's card effects");
    // reminder text; circles such as (RC) stay
    s = strip_reminders(&s);
    s = sub(&s, r"(?i)\(VC\)\s*(?:/|or|and)\s*\(RC\)", "(VC/RC)");
    s = sub(&s, r"(?i)\(RC\)\s*(?:/|or)\s*\(VC\)", "(VC/RC)");
    s = sub(&s, r"[ ]{2,}", " ");
    s = sub(&s, r" ([,.])", "$1");
    s
}

fn strip_reminders(s: &str) -> String {
    let mut out = String::new();
    let (mut depth, mut buf) = (0usize, String::new());
    for c in s.chars() {
        match c {
            '(' => { depth += 1; buf.push(c); }
            ')' if depth > 0 => {
                buf.push(c);
                depth -= 1;
                if depth == 0 {
                    let inner = buf[1..buf.len() - 1].trim().to_lowercase();
                    if cached(r"^(?:vc|rc|gc)(?:\s*/\s*(?:vc|rc|gc))*$").is_match(&inner) || cached(r"^(?:soul|drop|hand|bind|damage|crest|g zone|order zone)$").is_match(&inner) {
                        out.push_str(&buf);
                    }
                    buf.clear();
                }
            }
            c if depth > 0 => buf.push(c),
            c => out.push(c),
        }
    }
    out.push_str(&buf); // never closed: keep it, so it is not silently lost
    out
}

struct P<'a> { s: &'a str }

impl<'a> P<'a> {
    fn new(s: &'a str) -> Self { P { s: s.trim() } }
    /// match at the current position and move past it
    fn m(&mut self, re: &str) -> Option<Vec<String>> {
        let r = cached(&format!("(?i)^(?:{})", re));
        let c = r.captures(self.s)?;
        let v = (0..c.len()).map(|i| c.get(i).map(|x| x.as_str().to_string()).unwrap_or_default()).collect();
        self.s = &self.s[c.get(0).unwrap().end()..];
        Some(v)
    }
    fn is(&mut self, re: &str) -> bool { self.m(re).is_some() }
    fn done(&self) -> bool { self.s.trim_matches([' ', '.', ',', '\n']).is_empty() }
    /// contents of a balanced [...] starting here
    fn bracket(&mut self) -> Option<&'a str> {
        if !self.s.starts_with('[') { return None; }
        let mut d = 0;
        for (i, c) in self.s.char_indices() {
            if c == '[' { d += 1; }
            if c == ']' {
                d -= 1;
                if d == 0 {
                    let r = &self.s[1..i];
                    self.s = &self.s[i + 1..];
                    return Some(r);
                }
            }
        }
        None
    }
}

fn quoted(s: &str) -> Vec<String> { cached(r#""([^"]+)""#).captures_iter(s).map(|c| c[1].trim().to_lowercase()).collect() }
fn grouped(s: &str) -> Vec<String> { cached(r"<([^<>]+)>").captures_iter(s).map(|c| c[1].trim().to_lowercase()).collect() }

#[derive(Clone, Copy, PartialEq, Debug)]
enum Head { Unit, Card, Rear, Van, Guard }

fn grade_words(f: &mut CardFilter, n: &str, dir: &str) {
    let n = n.parse::<i32>().ok();
    match dir.to_lowercase().as_str() {
        "greater" | "higher" | "more" => f.grade_min = n,
        "less" | "lower" => f.grade_max = n,
        _ => { f.grade_min = n; f.grade_max = n; }
    }
}

fn filter(p: &mut P) -> Option<(CardFilter, Head)> {
    let r = filter_inner(p);
    if r.is_none() { stuck(p.s); }
    r
}

fn filter_inner(p: &mut P) -> Option<(CardFilter, Head)> {
    let mut f = CardFilter::default();
    // where the last <Clan> or "grade N" ended, for "a <Clan> from" and "a grade 3 with"
    let mut end = p.s;
    let all = p.s;
    loop {
        if p.is(r"non-sentinel\s+") { f.not_sentinel = true; continue; }
        if let Some(c) = p.m(&format!(r"non-{}\s*", GROUPS)) { f.not_groups = grouped(&c[1]); end = p.s; continue; }
        if p.is(r"(?:an)?other\s+") { f.other = true; continue; }
        if p.is(r"face[- ]?up\s+") { f.face_up = Some(true); continue; }
        if p.is(r"face[- ]?down\s+") { f.face_up = Some(false); continue; }
        if p.is(r"(?:\[rest\]|rested)\s+") { f.rest = Some(true); continue; }
        if p.is(r"(?:\[stand\]|standing)\s+") { f.rest = Some(false); continue; }
        if p.is(r"front row\s+") { f.front = Some(true); continue; }
        if p.is(r"back row\s+") { f.front = Some(false); continue; }
        if let Some(c) = p.m(r"grade (\d+) or (greater|higher|more|less|lower)(?:\s+|\b)") { grade_words(&mut f, &c[1], &c[2]); end = &all[all.len() - p.s.len() - usize::from(all[..all.len() - p.s.len()].ends_with(" "))..]; continue; }
        if let Some(c) = p.m(r"grade (\d+)(?:\s+|\b)") { grade_words(&mut f, &c[1], ""); end = &all[all.len() - p.s.len() - usize::from(all[..all.len() - p.s.len()].ends_with(" "))..]; continue; }
        if f.groups.is_empty() {
            if let Some(c) = p.m(GROUPS) { f.groups = grouped(&c[1]); end = p.s; p.is(r"\s+"); continue; }
        }
        break;
    }
    let head = if let Some(c) = p.m(r"\[?(critical|draw|heal|stand|front|over)\]? triggers?(?: units?)?\b") {
        f.kind = Some(Kind::TriggerUnit);
        f.trigger = Some(match c[1].to_lowercase().as_str() {
            "critical" => TriggerType::Crit, "draw" => TriggerType::Draw, "heal" => TriggerType::Heal,
            "stand" => TriggerType::Stand, "front" => TriggerType::Front, _ => TriggerType::Over,
        });
        Head::Card
    } else if p.is(r"trigger units?\b") { f.kind = Some(Kind::TriggerUnit); Head::Unit }
    else if p.is(r"normal units?\b") { f.kind = Some(Kind::NormalUnit); Head::Unit }
    else if p.is(r"unit cards?\b") { f.kind = Some(Kind::Unit); Head::Card }
    else if p.is(r"g[- ]units?\b") { f.kind = Some(Kind::GUnit); Head::Card }
    else if p.is(r"rear-guards?\b") { Head::Rear }
    else if p.is(r"vanguards?\b") { Head::Van }
    else if p.is(r"guardians?\b") { Head::Guard }
    else if p.is(r"units?\b") { Head::Unit }
    else if p.is(r"normal orders?(?: cards?)?\b") { f.kind = Some(Kind::NormalOrder); Head::Card }
    else if p.is(r"set orders?(?: cards?)?\b") { f.kind = Some(Kind::SetOrder); Head::Card }
    else if p.is(r"orders?(?: cards?)?\b") { f.kind = Some(Kind::Order); Head::Card }
    else if p.is(r"sentinels?\b") { f.kind = Some(Kind::Sentinel); Head::Card }
    else if p.is(r"cards?\b") { Head::Card }
    else if let Some(c) = p.m(NAMES) { f.names = quoted(&c[1]); if p.is(r"\s+rear-guards?\b") { Head::Rear } else if p.is(r"\s+vanguards?\b") { Head::Van } else { p.is(r"\s+(?:units?|cards?)\b"); Head::Card } }
    else if p.is(r"\[?g[- ]guardians?\]?(?: cards?| units?)?") { f.kind = Some(Kind::GGuardian); Head::Card }
    else if !f.groups.is_empty() || !f.not_groups.is_empty() { p.s = end; Head::Unit }
    else if (f.grade_min.is_some() || f.grade_max.is_some()) && cached(r"(?i)^(?:with|and|from|in|other|or|placed|rides)\b|^$|^[,.]").is_match(p.s) { p.s = end; Head::Card }
    else { return None; };
    loop {
        if f.names.is_empty() {
            if let Some(c) = p.m(&format!(r"\s+(?:that (?:is|are) )?named {}", NAMES)) { f.names = quoted(&c[1]); continue; }
        }
        if f.name_has.is_empty() {
            if let Some(c) = p.m(&format!(r"\s+with {} in (?:its|their|the) card names?(?:(?:,)? or {}|(?: and| that (?:is|are)(?: an?)?) {})?", NAMES, GROUPS, GROUPS)) {
                f.name_has = quoted(&c[1]);
                if !c[2].is_empty() { f.groups = grouped(&c[2]); f.name_or_group = true; }
                if !c[3].is_empty() { f.groups = grouped(&c[3]); }
                continue;
            }
        }
        if p.is(r"\s+with the same (?:card )?name as (?:this (?:unit|card))\b") { f.same_name_as_self = true; continue; }
        if p.is(r"\s+with the same card name as (?:your vanguard|a unit on your \(VC\)|any of your vanguards)") { f.same_name_as_vg = true; continue; }
        if f.name_has.is_empty() {
            if let Some(c) = p.m(&format!(r"\s+with {} in (?:its|their) different card names? from this (?:unit|card)", NAMES)) { f.name_has = quoted(&c[1]); f.other_name = true; continue; }
        }
        if p.is(r"\s+with (?:a )?different card names? from this (?:unit|card)\b") { f.other_name = true; continue; }
        if p.is(r"\s+(?:with|and|of) (?:a )?grade (?:less than or equal to|equal to or less than) your vanguard(?:'s(?: grade)?)?") { f.grade_le_vg = true; continue; }
        if let Some(c) = p.m(&format!(r"\s+with {} in (?:its|their) races?", GROUPS)) { f.groups = grouped(&c[1]); continue; }
        if let Some(c) = p.m(&format!(r"\s+other than (?:an? |cards? named |units? named |a card named |a unit named )?{}", NAMES)) { f.not_names = quoted(&c[1]); continue; }
        if p.is(r"\s+other than (?:a )?sentinels?\b") { f.not_sentinel = true; continue; }
        if p.is(r"\s+with the same (?:card )?names? as (?:that|the chosen|the revealed|the retired|the discarded) (?:card|unit)\b") { f.same_name_as_chosen = true; continue; }
        if p.is(r"\s+with the same grade as (?:that|the chosen|the revealed|the retired|the discarded) (?:card|unit)\b") { f.same_grade_as_chosen = true; continue; }
        if p.is(r"\s+with only one clan\b") { f.one_clan = true; continue; }
        if p.is(r"\s+in (?:your|the) middle column\b") { f.middle_column = true; continue; }
        if let Some(c) = p.m(r"\s+and grade (\d+)(?: or (greater|less))?\b") { grade_words(&mut f, &c[1], &c[2]); continue; }
        if let Some(c) = p.m(&format!(r"\s+with only {} for its clan", GROUPS)) { f.groups = grouped(&c[1]); continue; }
        if let Some(c) = p.m(r"\s+(?:with|of) grade (\d+)(?: or (greater|less))?\b") { grade_words(&mut f, &c[1], &c[2]); continue; }
        if p.is(r"\s+in the same column as this (?:unit|card)\b") { f.same_column = true; continue; }
        if p.is(r"\s+in (?:your|the|their) front row\b") { f.front = Some(true); continue; }
        if p.is(r"\s+in (?:your|the|their) back row\b") { f.front = Some(false); continue; }
        if p.is(r"\s+(?:that (?:is|are) )?being attacked\b") { f.attacked = true; continue; }
        if p.is(r"\s+other than this (?:unit|card)\b") { f.other = true; continue; }
        break;
    }
    // "vanguard with ..." wording left over would change who qualifies
    if cached(r"(?i)^\s+(?:with|without|whose|that|other than|and grade|or grade|or <|without)\b").is_match(p.s) { return None; }
    Some((f, head))
}

fn zone_word(w: &str) -> Option<Zone> {
    Some(match w.to_lowercase().trim() {
        "hand" => Zone::Hand, "drop" => Zone::Drop, "soul" => Zone::Soul, "damage" => Zone::Damage, "bind" => Zone::Bind,
        "g zone" => Zone::GZone, "order zone" => Zone::Order, "ride deck" => Zone::RideDeck, "deck" => Zone::Deck,
        "(vc)" => Zone::VC, "(rc)" => Zone::RC, "(vc/rc)" => Zone::Field, "(gc)" => Zone::GC, "crest" => Zone::Crest, _ => return None,
    })
}
const ZW: &str = r"(hand|drop|soul|damage|bind|g zone|order zone|ride deck)";

fn field_zone(h: Head) -> Option<Zone> {
    Some(match h { Head::Rear => Zone::RC, Head::Van => Zone::VC, Head::Unit | Head::Card => Zone::Field, Head::Guard => Zone::GC })
}

// ───────────── conditions ─────────────

fn count(who: Side, zone: Zone, filter: CardFilter, cmp: Cmp, n: usize) -> Cond { Cond::Count { who, zone, filter, cmp, n } }

fn whose(s: &str) -> Side { if s.to_lowercase().contains("opponent") { Side::Opp } else { Side::Me } }

const ORD: &str = r"(first|second|third|fourth|fifth|sixth|seventh|eighth|ninth|tenth|\d+(?:st|nd|rd|th))";
fn ordinal(s: &str) -> Option<usize> {
    const W: [&str; 11] = ["", "first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth", "ninth", "tenth"];
    let l = s.to_lowercase();
    W.iter().position(|w| *w == l).or_else(|| l.trim_end_matches(char::is_alphabetic).parse().ok())
}

fn verb(s: &str) -> Option<&'static str> {
    Some(match s.to_lowercase().as_str() {
        "drew" | "draw" => "drew", "revealed" | "reveal" => "revealed", "retired" | "retire" => "retired", "called" | "call" => "called",
        "discarded" | "discard" => "discarded", "bound" | "bind" => "bound", "returned" | "return" => "returned", _ => return None,
    })
}

fn cond(p: &mut P) -> Option<Cond> {
    let r = cond_inner(p);
    if r.is_none() { stuck(p.s); }
    r
}

/// one condition, without the word "if"
fn cond_inner(p: &mut P) -> Option<Cond> {
    let start = p.s;
    if let Some(c) = p.m(r"you (did not )?(drew|draw|revealed|reveal|retired|retire|called|call|discarded|discard|bound|bind|returned|return) (?:an?|one or more|any) (?:cards?|units?|rear-guards?)\b") {
        if !cached(r"^\s*(?:,|$)").is_match(p.s) { p.s = start; return None; }
        return Some(Cond::DidVerb(verb(&c[2])?, c[1].is_empty()));
    }
    if let Some(c) = p.m(&format!(r"it is the {} battle (?:of )?(?:that|this|the) turn( or (?:more|later|after))?", ORD)) {
        return Some(Cond::BattleNo { n: ordinal(&c[1])?, or_more: !c[2].is_empty() });
    }
    if let Some(c) = p.m(r"(?:the|that|this unit's|its) attack (hit|did not hit)(?: during that battle)?\b") {
        if !cached(r"^\s*(?:,|$| and)").is_match(p.s) { p.s = start; return None; }
        return Some(Cond::AttackHit(c[1].eq_ignore_ascii_case("hit")));
    }
    if let Some(c) = p.m(r"(this unit|your vanguard)'s power is ([\d,]+) or (?:greater|more)") {
        let n = c[2].replace(',', "").parse().ok()?;
        return Some(if c[1].to_lowercase().starts_with("this") { Cond::SelfPower(n) } else { Cond::VgPower(n) });
    }
    if p.is(r"your vanguard's grade is (?:less|lower) than your opponent's(?: vanguard(?:'s grade)?)?") { return Some(Cond::VgGrade(Versus::Less)); }
    if p.is(r"your vanguard's grade is less than or equal to your opponent's(?: vanguard(?:'s grade)?)?") { return Some(Cond::VgGrade(Versus::LessEq)); }
    if p.is(r"your vanguard's grade is (?:greater|higher) than your opponent's(?: vanguard(?:'s grade)?)?") { return Some(Cond::VgGrade(Versus::More)); }
    if let Some(c) = p.m(r"you (did not ride|rode|have ridden) a grade 3 or greater unit this fight\b") { return Some(Cond::RodeGrade3(!c[1].to_lowercase().starts_with("did"))); }
    if let Some(c) = p.m(r"you (did not )?counter-charged? (?:this|that) turn\b") { return Some(Cond::TurnDid("counter-charge", c[1].is_empty())); }
    if p.is(r"a (?:new )?card was put into your damage (?:this|that) turn\b") { return Some(Cond::TurnDid("damaged", true)); }
    if p.is(r"you (?:have )?played a normal order (?:card )?(?:this|that) turn\b") { return Some(Cond::TurnDid("normal order", true)); }
    if p.is(r"all other cards in your soul, drop,? and bind have different card names from this card\b") {
        let f = CardFilter { same_name_as_self: true, other: true, ..Default::default() };
        return Some(Cond::All([Zone::Soul, Zone::Drop, Zone::Bind].iter().map(|z| count(Side::Me, *z, f.clone(), Cmp::Eq, 0)).collect()));
    }
    if p.is(r"you put (?:an?|one or more) cards? into (?:your |the )?(?:soul|hand|drop)\b") && cached(r"^\s*(?:,|$)").is_match(p.s) { return Some(Cond::DidVerb("put", true)); }
    p.s = start;
    const VS: &str = r"(more than or equal to|greater than or equal to|equal to or greater than|equal to or more than|less than or equal to|equal to or less than|more than|greater than|less than|fewer than|equal to|the same as)";
    if let Some(c) = p.m(&format!(r"the number of (cards in your damage|cards in your hand|cards in your soul|your rear-guards|rear-guards you have) is {} (?:the number of )?(?:cards in )?your opponent's(?: rear-guards| damage| hand| soul)?", VS)) {
        let w = c[1].to_lowercase();
        let zone = if w.contains("damage") { Zone::Damage } else if w.contains("hand") { Zone::Hand } else if w.contains("soul") { Zone::Soul } else { Zone::RC };
        let k = c[2].to_lowercase();
        let eq = k.contains("equal") || k.contains("same");
        let cmp = if k.contains("more") || k.contains("greater") { if eq { Versus::MoreEq } else { Versus::More } } else if k.contains("less") || k.contains("fewer") { if eq { Versus::LessEq } else { Versus::Less } } else { Versus::Same };
        return Some(Cond::Versus { zone, cmp });
    }
    if let Some(c) = p.m(r"you have (more|less|fewer) (rear-guards|damage|cards in your hand) than your opponent\b") {
        let zone = match c[2].to_lowercase().as_str() { "rear-guards" => Zone::RC, "damage" => Zone::Damage, _ => Zone::Hand };
        return Some(Cond::Versus { zone, cmp: if c[1].eq_ignore_ascii_case("more") { Versus::More } else { Versus::Less } });
    }
    if let Some(c) = p.m(r"your (grade \d+(?: or greater)? )?vanguard is \[(stand|rest)\]") {
        let mut f = CardFilter { rest: Some(c[2].eq_ignore_ascii_case("rest")), ..Default::default() };
        if let Some(g) = cached(r"(?i)grade (\d+)( or greater)?").captures(&c[1]) { grade_words(&mut f, &g[1], if g.get(2).is_some() { "greater" } else { "" }); }
        return Some(count(Side::Me, Zone::VC, f, Cmp::Ge, 1));
    }
    if let Some(c) = p.m(&format!(r"your vanguard with {} in its card name is \[legion\]", NAMES)) {
        return Some(count(Side::Me, Zone::VC, CardFilter { name_has: quoted(&c[1]), in_legion: true, ..Default::default() }, Cmp::Ge, 1));
    }
    macro_rules! undo { () => { p.s = start; } }
    if p.is(r"you do not have ") {
        p.is(r"(?:any|an?) ");
        let (f, h) = filter(p)?;
        let z = p.m(&format!(r"\s+in your {}\b", ZW)).and_then(|c| zone_word(&c[1])).or(field_zone(h))?;
        return Some(count(Side::Me, z, f, Cmp::Eq, 0));
    }
    if p.is(r"you have more rear-guards than your opponent\b") || p.is(r"the number of (?:your rear-guards|rear-guards you have) is (?:more|greater) than your opponent's\b") { return Some(Cond::MoreRearsThanOpp); }
    if let Some(c) = p.m(r"(you have|your opponent has) (no |an? |another (?:of your )?)?") {
        let who = whose(&c[1]);
        let q = c[2].to_lowercase();
        let (mut n, mut cmp) = (1, Cmp::Ge);
        if q == "no " { n = 0; cmp = Cmp::Eq; }
        else if q.is_empty() {
            let c = p.m(&format!(r"{} or (more|less) ", NUM))?;
            n = parse_num(&c[1])?;
            cmp = if c[2].eq_ignore_ascii_case("more") { Cmp::Ge } else { Cmp::Le };
        }
        if p.is(r"damage\b") { return Some(count(who, Zone::Damage, CardFilter::default(), cmp, n)); }
        if p.is(r"energy\b") && cmp == Cmp::Ge && who == Side::Me { return Some(Cond::Energy(n)); }
        if let Some(c) = p.m(&format!(r"heart cards?(?: with {} in (?:its|their) card names?)?", NAMES)) {
            return Some(count(who, Zone::Heart, CardFilter { name_has: quoted(&c[1]), ..Default::default() }, cmp, n));
        }
        if let Some(c) = p.m(&format!(r"{} crest", NAMES)) { return Some(count(who, Zone::Crest, CardFilter { names: quoted(&c[1]), ..Default::default() }, cmp, n)); }
        let (mut f, h) = filter(p)?;
        if q.starts_with("another") { f.other = true; }
        let z = match p.m(&format!(r"\s+in (?:your|their) {}\b", ZW)) {
            Some(c) => zone_word(&c[1])?,
            None if p.is(r"\s+on your \(RC\)") => Zone::RC,
            None if p.is(r"\s+on your \((?:VC/RC|VC)\)") => return None,
            // "a card" on its own is not a unit on the field
            None if h == Head::Card && f.names.is_empty() => return None,
            None if h == Head::Van && p.is(r"\s+or rear-guards?\b") => Zone::Field,
            None => field_zone(h)?,
        };
        // "a vanguard" with its restriction missing (older saved cards)
        if h == Head::Van && z == Zone::VC && !f.same_name_as_self && !f.one_clan && f.not_groups.is_empty() && f.names.is_empty() && f.name_has.is_empty() && f.groups.is_empty() && f.grade_min.is_none() && f.grade_max.is_none() { return None; }
        return Some(count(who, z, f, cmp, n));
    }
    if let Some(c) = p.m(r"(your opponent's|your) vanguard is (?:an? )?(?:in )?") {
        let who = whose(&c[1]);
        if p.is(r"\[?legion\]?\b\]?") { return Some(Cond::VgLegion(who)); }
        if let Some(c) = p.m(r"grade (\d+)(?: or (greater|less))?\b") {
            let mut f = CardFilter::default();
            grade_words(&mut f, &c[1], &c[2]);
            return Some(count(who, Zone::VC, f, Cmp::Ge, 1));
        }
        let (f, _) = filter(p)?;
        return Some(count(who, Zone::VC, f, Cmp::Ge, 1));
    }
    if let Some(c) = p.m(&format!(r"(?:the number of|there (?:is|are)) ")) {
        if c[0].to_lowercase().starts_with("the number") {
            let mut who = Side::Me;
            if p.is(r"your opponent's ") { who = Side::Opp; } else { p.is(r"your "); }
            let (f, h) = filter(p)?;
            p.is(r"\s+you have\b");
            let z = match p.m(&format!(r"\s+in (your opponent's|your|their) {}\b", ZW)) {
                Some(c) => { if whose(&c[1]) == Side::Opp { who = Side::Opp; } zone_word(&c[2])? }
                None if h == Head::Card => return None,
                None => field_zone(h)?,
            };
            let c = p.m(&format!(r"\s+(?:is|are) {}(?: or (more|less|greater))?\b", NUM))?;
            let cmp = match c[2].to_lowercase().as_str() { "less" => Cmp::Le, "" => Cmp::Eq, _ => Cmp::Ge };
            return Some(count(who, z, f, cmp, parse_num(&c[1])?));
        }
        let (n, cmp) = quantity(p)?;
        let (f, _) = filter(p)?;
        let c = p.m(&format!(r"\s+in (your opponent's|your) {}\b", ZW))?;
        return Some(count(whose(&c[1]), zone_word(&c[2])?, f, cmp, n));
    }
    if let Some(c) = p.m(&format!(r"(your opponent's|your) {} has ", ZW)) {
        let (n, cmp) = quantity(p)?;
        let (f, _) = filter(p)?;
        return Some(count(whose(&c[1]), zone_word(&c[2])?, f, cmp, n));
    }
    if p.is(r"(?:this unit|it) is (?:in )?\[?legion\]?") { return Some(Cond::SelfLegion); }
    if p.is(r"(?:this unit|it) is boosted\b") {
        if p.is(r"\s+by\b") { undo!(); return None; }
        return Some(Cond::SelfBoosted);
    }
    if let Some(c) = p.m(r"this (?:unit|card) is (?:on )?(?:your )?(\((?:VC|RC|GC|VC/RC)\))") { return Some(Cond::SelfOn(vec![zone_word(&c[1])?])); }
    if p.is(r"this unit is in the (?:front row)\b") { return Some(Cond::SelfMatches(CardFilter { front: Some(true), ..Default::default() })); }
    if p.is(r"this unit is in the (?:back row)\b") { return Some(Cond::SelfMatches(CardFilter { front: Some(false), ..Default::default() })); }
    if p.is(r"this unit is \[?rest(?:ed)?\]?") { return Some(Cond::SelfMatches(CardFilter { rest: Some(true), ..Default::default() })); }
    if p.is(r"this unit is \[?stand(?:ing)?\]?") { return Some(Cond::SelfMatches(CardFilter { rest: Some(false), ..Default::default() })); }
    if p.is(r"you persona rode (?:this|that) turn\b") { return Some(Cond::PersonaRode); }
    if p.is(r"you did not ride (?:this|that) turn\b") { return Some(Cond::Rode(false)); }
    if p.is(r"you rode (?:this|that) turn\b") { return Some(Cond::Rode(true)); }
    if p.is(r"you \[?(?:strode|stride)\]? (?:this|that) turn\b") { return Some(Cond::Strode); }
    if p.is(r"you (?:have )?played an order (?:card )?(?:this|that) turn\b") { return Some(Cond::PlayedOrder(true)); }
    if p.is(r"you did not play an order (?:card )?(?:this|that) turn\b") { return Some(Cond::PlayedOrder(false)); }
    if p.is(r"you went second\b") { return Some(Cond::WentSecond); }
    if p.is(r"(?:it is|during) your turn\b") { return Some(Cond::MyTurn); }
    if p.is(r"(?:it is|during) your opponent's turn\b") { return Some(Cond::OppTurn); }
    undo!();
    None
}

fn quantity(p: &mut P) -> Option<(usize, Cmp)> {
    if p.is(r"no ") { return Some((0, Cmp::Eq)); }
    let c = p.m(&format!(r"{}(?: or (more|less|greater))? ", NUM)).or_else(|| if p.s.starts_with('"') { Some(vec!["".into(), "1".into(), "more".into()]) } else { None })?;
    Some((parse_num(&c[1])?, if c[2].eq_ignore_ascii_case("less") { Cmp::Le } else { Cmp::Ge }))
}

/// "A", "A and B", "A or if B" up to the comma that ends the condition
fn conds(p: &mut P) -> Option<Vec<Cond>> {
    let mut v = vec![cond(p)?];
    loop {
        if p.is(r",?\s+or (?:if )?") {
            let c = cond(p)?;
            let last = v.pop().unwrap();
            v.push(match last { Cond::Any(mut a) => { a.push(c); Cond::Any(a) } l => Cond::Any(vec![l, c]) });
            continue;
        }
        let save = p.s;
        if p.is(r",?\s+and (?:if )?") {
            match cond(p) { Some(c) => { v.push(c); continue; } None => p.s = save }
        }
        break;
    }
    Some(v)
}

fn needs_env(c: &Cond) -> bool {
    match c { Cond::Did(_) | Cond::DidVerb(..) => true, Cond::Any(v) | Cond::All(v) => v.iter().any(needs_env), _ => false }
}

/// leading "During your turn, if A, and B, "
fn leading_conds(p: &mut P, out: &mut Vec<Cond>) -> bool {
    loop {
        if p.is(r"during your turn,\s*") { out.push(Cond::MyTurn); continue; }
        if p.is(r"during your opponent's turn,\s*") { out.push(Cond::OppTurn); continue; }
        if let Some(c) = p.m(r"during (?:the|a) battle (?:that )?(?:this unit|it) (attacked|attacks|is attacking|boosted|boosts|is boosting),\s*") { out.push(Cond::InBattle { boosting: c[1].to_lowercase().contains("boost") }); continue; }
        let save = p.s;
        if p.is(r"(?:and )?if you (?:do|did)\b") { p.s = save; return true; }
        if p.is(r"(?:and )?if ") {
            match conds(p) {
                // what an effect did cannot be known before it starts
                Some(v) if !v.iter().any(needs_env) && p.is(r"\s*,\s*(?:and )?") => { out.extend(v); continue; }
                _ => { p.s = save; return false; }
            }
        }
        return true;
    }
}

// ───────────── costs ─────────────

fn cost_item(p: &mut P, cost: &mut Cost) -> Option<()> {
    // "Counter-Blast 1 card with "Seeker" in its card name", "Soul-Blast 2 grade 1 cards"
    let start = p.s;
    if let Some(c) = p.m(&format!(r"\[?(counter|soul)-blast {}\]?\s+", NUM)) {
        let n = parse_num(&c[2])?;
        if let Some((mut f, _)) = filter(p) {
            if p.s.trim_matches([']', ' ', '.']).is_empty() {
                let cb = c[1].eq_ignore_ascii_case("counter");
                if cb { f.face_up = Some(true); }
                cost.extra.push(ExtraCost::Move { from: if cb { Zone::Damage } else { Zone::Soul }, filter: f, n, to: if cb { Dest::FaceDown } else { Dest::Drop } });
                return Some(());
            }
        }
        p.s = start;
    }
    if let Some(c) = p.m(&format!(r"\[?(?:counter-blast|cb)\s*\(?{}\)?\]?$", NUM)) { cost.cb += parse_num(&c[1])?; return Some(()); }
    if let Some(c) = p.m(&format!(r"\[?(?:soul-blast|sb)\s*\(?{}\)?\]?$", NUM)) { cost.sb += parse_num(&c[1])?; return Some(()); }
    if let Some(c) = p.m(&format!(r"\[?(?:energy-blast|eb)\s*\(?{}\)?\]?$", NUM)) { cost.eb += parse_num(&c[1])?; return Some(()); }
    if p.is(r"\[?\[?rest\]?(?: this unit)?\]?$") { cost.rest = true; return Some(()); }
    if p.is(r"retire this unit$") { cost.retire_self = true; return Some(()); }
    if let Some(c) = p.m(r"(?:put|return|bind|remove|discard|reveal) this (?:unit|card)(?: face up)?(?: (?:in|into|on|to) (?:the )?(?:your )?(soul|drop|hand|bind|top of (?:the|your) deck|bottom of (?:the|your) deck))?$") {
        let first = c[0].to_lowercase();
        let d = match c[1].to_lowercase().as_str() {
            "soul" => { cost.soul_self = true; return Some(()); }
            "drop" => Dest::Drop, "hand" => Dest::Hand, "bind" => Dest::Bind,
            z if z.starts_with("top") => Dest::DeckTop, z if z.starts_with("bottom") => Dest::DeckBottom,
            _ if first.starts_with("bind") => Dest::Bind, _ if first.starts_with("remove") => Dest::Removed,
            _ if first.starts_with("discard") => Dest::Drop, _ if first.starts_with("reveal") => Dest::Reveal, _ => return None,
        };
        cost.extra.push(ExtraCost::SelfTo(d));
        return Some(());
    }
    if let Some(c) = p.m(&format!(r"put (?:the top )?{} cards? (?:from the top of|of) your deck (?:in)?to (?:your )?drop$", NUM)) { cost.extra.push(ExtraCost::Mill(parse_num(&c[1])?)); return Some(()); }
    // "turn a card from your G zone face up"
    if let Some(v) = p.m(r"(discard|retire|reveal|bind|return|put|choose|turn) ") {
        let verb = v[1].to_lowercase();
        let n = p.m(&format!(r"{} ", NUM)).and_then(|c| parse_num(&c[1])).or_else(|| p.s.starts_with('"').then_some(1))?;
        let own = p.is(r"of your ");
        let (mut f, h) = filter(p)?;
        let from = p.m(&format!(r"\s+from (?:your )?{}\b", ZW)).and_then(|c| zone_word(&c[1]));
        let field = (own || h == Head::Rear).then(|| field_zone(h)).flatten();
        let mut from = from.or(field);
        let to = match verb.as_str() {
            "discard" => { from = Some(from.unwrap_or(Zone::Hand)); Dest::Drop }
            "retire" => { from = Some(from.unwrap_or(Zone::RC)); Dest::Drop }
            "reveal" => { from = Some(from?); Dest::Reveal }
            "turn" => { p.is(r"\s+face up"); f.face_up = Some(false); Dest::FaceUp }
            "bind" => { p.is(r"\s+face up"); Dest::Bind }
            "return" => { let c = p.m(r"\s+to (?:your )?(hand|deck)")?; if c[1].eq_ignore_ascii_case("hand") { Dest::Hand } else { return None; } }
            "put" => dest(p)?,
            _ => {
                p.is(r",?\s+and ");
                p.is(r", ");
                if p.is(&format!(r"discard {}", IT)) { from = Some(from.unwrap_or(Zone::Hand)); Dest::Drop }
                else if p.is(&format!(r"retire {}", IT)) { Dest::Drop }
                else if p.is(&format!(r"reveal {}", IT)) { Dest::Reveal }
                else if p.is(&format!(r"bind {}(?: face up)?", IT)) { Dest::Bind }
                else if p.is(&format!(r"turn {} face up", IT)) { f.face_up = Some(false); Dest::FaceUp }
                else if p.is(&format!(r"return {} to your hand", IT)) { Dest::Hand }
                else if p.is(&format!(r"put {}", IT)) { dest(p)? }
                else { return None; }
            }
        };
        let from = from?;
        if !p.done() { return None; }
        if verb == "discard" && from != Zone::Hand { return None; }
        // plain counts keep their simple form
        let plain = serde_json::to_string(&f).ok() == serde_json::to_string(&CardFilter::default()).ok();
        if to == Dest::Drop && from == Zone::Hand && plain { cost.discard += n; return Some(()); }
        if to == Dest::Drop && from == Zone::RC && (plain || (f.other && serde_json::to_string(&CardFilter { other: false, ..f.clone() }).ok() == serde_json::to_string(&CardFilter::default()).ok())) { cost.retire += n; return Some(()); }
        cost.extra.push(ExtraCost::Move { from, filter: f, n, to });
        return Some(());
    }
    None
}

fn dest(p: &mut P) -> Option<Dest> {
    let c = p.m(r"\s*(?:face up )?(?:in|into|to|on|at|onto) (?:the )?(?:your |their |its owner's )?(soul|drop|hand|bind|damage|top of (?:the|your|their)? ?deck|bottom of (?:the|your|their)? ?deck)(?: face up| in any order)?")?;
    Some(match c[1].to_lowercase().as_str() {
        "soul" => Dest::Soul, "drop" => Dest::Drop, "hand" => Dest::Hand, "bind" => Dest::Bind, "damage" => Dest::Damage,
        z if z.starts_with("top") => Dest::DeckTop, _ => Dest::DeckBottom,
    })
}

/// "[A]", "[A] or [B]", "[A or B]" at the current position
fn read_cost(p: &mut P) -> Option<Cost> {
    let first = p.bracket()?;
    let mut ways: Vec<Cost> = match parse_cost_str(first) {
        Some(c) => vec![c],
        None => cached(r"(?i)\s+or\s+").split(first).map(parse_cost_str).collect::<Option<Vec<_>>>()?,
    };
    while p.is(r"\s+or\s+(?:\[cost\])?") {
        ways.push(parse_cost_str(p.bracket()?)?);
    }
    let mut main = ways.remove(0);
    main.or = ways;
    Some(main)
}

pub fn parse_cost_str(s: &str) -> Option<Cost> {
    let s = normalize(s);
    let try_split = |seps: &str| -> Option<Cost> {
        let mut cost = Cost::default();
        for item in cached(seps).split(&s) {
            let item = item.trim().trim_matches('.').trim();
            if item.is_empty() { continue; }
            cost_item(&mut P::new(item), &mut cost)?;
        }
        (!cost.is_empty()).then_some(cost)
    };
    try_split(r"\s*&\s*").or_else(|| try_split(r"\s*(?:&|, and |,| and )\s*"))
}

// ───────────── effects ─────────────

struct Fx { dur: Option<Duration>, last_dur: Option<Duration>, chosen: bool, event: bool, subject: Option<Target> }

fn duration(p: &mut P) -> Option<Duration> {
    let c = p.m(r"until (?:the )?end of (that battle|the battle|this battle|turn|that turn|this turn|the turn|your opponent's next turn)")?;
    Some(if c[1].contains("battle") { Duration::Battle } else if c[1].contains("next") { Duration::NextTurn } else { Duration::Turn })
}

fn it_target(fx: &Fx) -> Target { if fx.chosen { Target::Chosen } else if fx.event { Target::EventCard } else { Target::This } }

fn subject(p: &mut P, fx: &Fx) -> Option<Target> {
    let save = p.s;
    if p.is(r"both of those units\b") { return Some(it_target(fx)); }
    if p.is(r"(?:that unit and this unit|this unit and that unit|those units and this unit)\b") { return Some(Target::ChosenAndThis); }
    if p.is(r"this (?:unit|card)\b") { return Some(Target::This); }
    if p.is(r"(?:the|that) (?:boosted unit|unit (?:this unit|it) (?:boosted|is boosting))\b") { return Some(Target::Boosted); }
    if p.is(&format!(r"{}\b", IT)) || p.is(r"they\b") { return Some(it_target(fx)); }
    if let Some(c) = p.m(r"all (?:of )?(?:the )?(units in your (?:front|back) row|your opponent's|your) ?") {
        let w = c[1].to_lowercase();
        if w.starts_with("units") {
            return Some(Target::Group { who: Side::Me, zone: Zone::Field, filter: CardFilter { front: Some(w.contains("front")), ..Default::default() } });
        }
        if let Some((f, h)) = filter(p) { return Some(Target::Group { who: whose(&w), zone: field_zone(h)?, filter: f }); }
        p.s = save;
        return None;
    }
    if p.is(r"your ") {
        if let Some((f, Head::Van)) = filter(p) { return Some(Target::Group { who: Side::Me, zone: Zone::VC, filter: f }); }
        p.s = save;
    }
    None
}

fn stat_mods(p: &mut P) -> Option<(StatMods, Vec<AbilityDef>)> {
    let mut m = StatMods::default();
    let mut grants = Vec::new();
    let mut any = false;
    loop {
        if let Some(c) = p.m(r"(power|critical|shield|drive)([+-])([\d,]*\d)") {
            let v: i64 = c[3].replace(',', "").parse().ok()?;
            let v = if &c[2] == "-" { -v } else { v };
            match c[1].to_lowercase().as_str() { "power" => m.power += v, "critical" => m.critical += v as i32, "shield" => m.shield += v, _ => m.drive += v as i32 }
        } else if let Some(c) = p.m(r"«(\d+)»") {
            let text = QUOTED.with(|q| q.borrow().get(c[1].parse::<usize>().ok()?).cloned())?;
            let tag = cached(r"(?i)^\[(auto|act|cont)\]").captures(&text)?[1].to_lowercase();
            let kind = match tag.as_str() { "auto" => AbilityKind::Auto, "act" => AbilityKind::Act, _ => AbilityKind::Cont };
            let ab = block(kind, text[text.find(']')? + 1..].trim()).ok()??;
            if ab.manual_note.is_some() { return None; }
            grants.push(ab);
        } else if let Some(c) = p.m(r#"(?:"|\[)(boost|intercept)(?:"|\])"#) {
            m.flags.push(c[1].to_lowercase());
        } else { break; }
        any = true;
        let save = p.s;
        if p.is(r"\s*(?:/|, and |, | and )\s*") {
            if cached(r#"(?i)^(?:(?:power|critical|shield|drive)[+-]\d|«|(?:"|\[)(?:boost|intercept)(?:"|\]))"#).is_match(p.s) { continue; }
            p.s = save;
        }
        break;
    }
    any.then_some((m, grants))
}

fn per_each(p: &mut P) -> Option<Option<(Side, Zone, CardFilter)>> {
    if !p.is(r"\s+for each (?:of )?") { return Some(None); }
    let who = if p.is(r"your opponent's ") { Side::Opp } else { p.is(r"your "); Side::Me };
    let (f, h) = filter(p)?;
    let z = match p.m(&format!(r"\s+in your {}\b", ZW)) { Some(c) => zone_word(&c[1])?, None if p.is(r"\s+on your \((?:RC|VC/RC)\)") => field_zone(h)?, None if h == Head::Card && f.names.is_empty() => return None, None => field_zone(h)? };
    Some(Some((who, z, f)))
}

/// something done to already-picked cards: "retire it", "call it to (RC)"
fn act_on_it(p: &mut P) -> Option<Act> {
    let it = format!(r"(?:{}|this unit|this card)", IT);
    if p.is(&format!(r"(?:retire|discard) {}\b", it)) { return Some(Act::Retire); }
    if p.is(&format!(r"bind {}\b(?: face up)?", it)) { return Some(Act::To(Dest::Bind)); }
    if p.is(&format!(r"remove {}\b", it)) { return Some(Act::To(Dest::Removed)); }
    if p.is(&format!(r"reveal {}\b(?: to your opponent)?", it)) { return Some(Act::To(Dest::Reveal)); }
    if p.is(&format!(r"heal {}\b", it)) { return Some(Act::Heal); }
    if let Some(c) = p.m(&format!(r"turn {} face (up|down)", it)) { return Some(Act::FaceUp(c[1].eq_ignore_ascii_case("up"))); }
    if p.is(&format!(r"\[?stand\]? {}\b", it)) { return Some(Act::Stand); }
    if p.is(&format!(r"\[?rest\]? {}\b", it)) { return Some(Act::Rest); }
    if let Some(c) = p.m(&format!(r"call {} to (?:(an open|separate|separate open|open|a back row) )?\(RC\)(?: as (\[?rest(?:ed)?\]?|\[?stand\]?))?", it)) {
        if cached(r"(?i)^\s*(?:in|on|if|other|that|without)\b").is_match(p.s) { return None; }
        return Some(Act::Call { rest: c[2].to_lowercase().contains("rest"), open: c[1].to_lowercase().contains("open"), back: c[1].to_lowercase().contains("back") });
    }
    if let Some(c) = p.m(&format!(r"ride {}(?: as (\[?rest\]?|\[?stand\]?))?", it)) { return Some(Act::Ride { rest: c[1].to_lowercase().contains("rest") }); }
    if p.is(&format!(r"return {} (?:in)?to (?:your|the|their|its owner's) deck", it)) { return Some(Act::ShuffleIn); }
    let save = p.s;
    if p.is(&format!(r"(?:put|return) {}\b", it)) {
        if let Some(d) = dest(p) { return Some(Act::To(d)); }
        p.s = save;
    }
    None
}

/// "gets Power+5000 until end of turn", "cannot be hit", "can attack from the back row"
fn on_subject(p: &mut P, fx: &mut Fx, t: Target) -> Option<Step> {
    fx.subject = Some(t.clone());
    if p.is(r"cannot be hit(?: until end of (?:that|the) battle)?") { return Some(Step::Do(t, Act::CannotBeHit)); }
    if p.is(r"gets? ") {
        let (mut mods, grant) = stat_mods(p)?;
        let mut dur = None;
        let per = per_each(p)?;
        let s = p.s;
        p.is(r"\s+");
        match duration(p) { Some(d) => dur = Some(d), None => p.s = s }
        // "+10000 instead of +5000": the +5000 was already given
        if let Some(c) = p.m(r"\s+instead of (?:power)?\+?([\d,]+)") {
            if mods.critical != 0 || !grant.is_empty() { return None; }
            mods.power -= c[1].replace(',', "").parse::<i64>().ok()?;
            dur = dur.or(fx.last_dur);
        }
        let per = if per.is_none() { per_each(p)? } else { per };
        if cached(r"(?i)^\s*(?:instead|for )").is_match(p.s) { return None; }
        let dur = dur.or(fx.dur)?;
        fx.last_dur = Some(dur);
        return Some(Step::Do(t, Act::Stats { mods, dur, per, grant }));
    }
    let flag = if p.is(r"cannot attack\b") { "no_attack" }
        else if p.is(r"cannot intercept\b") { "no_intercept" }
        else if p.is(r"cannot be attacked\b") { "no_target" }
        else if p.is(r"cannot be chosen by your opponent's (?:card )?effects\b") { "resist" }
        else if p.is(r"can (?:also )?attack (?:a vanguard )?from the back row\b") { "back_attack" }
        else { return None; };
    let s = p.s;
    p.is(r"\s+");
    let d = duration(p);
    if d.is_none() { p.s = s; }
    Some(Step::Do(t, Act::Stats { mods: StatMods { flags: vec![flag.into()], ..Default::default() }, dur: d.or(fx.dur)?, per: None, grant: vec![] }))
}

fn choose_zone(p: &mut P, h: Head) -> Option<(Zone, bool)> {
    if let Some(c) = p.m(&format!(r"\s+(?:from|in) (?:your )?{}\b", ZW)) { return Some((zone_word(&c[1])?, true)); }
    if p.is(r"\s+from among (?:them|those cards)\b") { return Some((Zone::Deck, false)); }
    if let Some(c) = p.m(r"\s+from your opponent's (drop|bind|soul|damage)\b") { return Some((zone_word(&c[1])?, false)); }
    let _ = h;
    None
}

/// "put it on the top or bottom of your deck", "put it into your soul or discard it"
fn either(p: &mut P, fx: &Fx) -> Option<Step> {
    let save = p.s;
    let two = |t: &Target, a: Act, b: Act, la: &str, lb: &str| Step::OneOf(vec![(la.into(), vec![Step::Do(t.clone(), a)]), (lb.into(), vec![Step::Do(t.clone(), b)])]);
    let t = it_target(fx);
    if p.is(&format!(r"(?:put|return) {} on (?:the )?(?:top or (?:the )?bottom of (?:your|the) deck|top of (?:your|the) deck or (?:on )?(?:the )?bottom(?: of (?:your|the) deck)?)", IT)) {
        return Some(two(&t, Act::To(Dest::DeckTop), Act::To(Dest::DeckBottom), "Top of the deck", "Bottom of the deck"));
    }
    if p.is(&format!(r"put {} on (?:the )?top of (?:your|the) deck or into (?:your )?soul", IT)) { return Some(two(&t, Act::To(Dest::DeckTop), Act::To(Dest::Soul), "Top of the deck", "Into the soul")); }
    if p.is(&format!(r"put {i} into (?:your )?soul or discard {i}|put {i} into (?:your )?soul or (?:your )?drop", i = IT)) { return Some(two(&t, Act::To(Dest::Soul), Act::To(Dest::Drop), "Into the soul", "Drop zone")); }
    if p.is(&format!(r"put {i} into (?:your )?hand or call {i} to \(RC\)|call {i} to \(RC\) or put {i} into (?:your )?hand", i = IT)) { return Some(two(&t, Act::To(Dest::Hand), Act::Call { rest: false, open: false, back: false }, "Into your hand", "Call it")); }
    p.s = save;
    None
}

fn step(p: &mut P, fx: &mut Fx) -> Option<Step> {
    let start = p.s;
    let r = step_inner(p, fx);
    if r.is_none() { stuck(start); }
    r
}

fn step_inner(p: &mut P, fx: &mut Fx) -> Option<Step> {
    if let Some(s) = either(p, fx) { return Some(s); }
    let s0 = p.s;
    // "one of your vanguards gets Power+5000", "one of your units cannot be hit"
    if let Some(c) = p.m(r"(one|another) of (your opponent's|your) (other )?") {
        if let Some((mut f, h)) = filter(p) {
            if cached(r"(?i)^\s+(?:gets?|cannot)\b").is_match(p.s) {
                f.other = f.other || !c[3].is_empty() || c[1].eq_ignore_ascii_case("another");
                let had = fx.chosen;
                fx.chosen = true;
                let text = format!("it{}", p.s);
                let mut q = P { s: &text };
                if let Some(s) = step_inner(&mut q, fx) {
                    p.s = &p.s[p.s.len() - q.s.len()..];
                    return Some(Step::If(vec![], vec![Step::Choose { who: whose(&c[2]), zone: field_zone(h)?, filter: f, min: 1, max: 1 }, s]));
                }
                fx.chosen = had;
            }
        }
        p.s = s0;
    }
    // "this unit gets Power+5000, and can attack from the back row": same unit again
    if cached(r"(?i)^(?:gets? |cannot |can attack )").is_match(p.s) {
        if let Some(t) = fx.subject.clone() { return on_subject(p, fx, t); }
    }
    // "call a card from your hand to (RC)", "put a grade 3 from your drop into your hand"
    if let Some(c) = p.m(&format!(r"(call|put|return|reveal|bind) (up to )?(?:{}|(any number of)) ", NUM)) {
        let n = if c[4].is_empty() { parse_num(&c[3])? } else { 99 };
        if let Some((mut f, h)) = filter(p) {
            if let Some(z) = p.m(&format!(r"\s+from (?:your )?{}\b", ZW)).and_then(|z| zone_word(&z[1])) {
                let _ = h;
                let act = match c[1].to_lowercase().as_str() {
                    "reveal" => Some(Act::To(Dest::Reveal)),
                    "bind" => { p.is(r"\s+face up"); Some(Act::To(Dest::Bind)) }
                    "call" => p.m(r"\s+to (?:(an open|open|a back row) )?\(RC\)(?: as (\[?rest\]?|\[?stand\]?))?").filter(|_| !cached(r"(?i)^\s*(?:in|on|other|without)\b").is_match(p.s)).map(|c| Act::Call { rest: c[2].to_lowercase().contains("rest"), open: c[1].to_lowercase().contains("open"), back: c[1].to_lowercase().contains("back") }),
                    _ if p.is(r"\s+to (?:your |the )?deck\b") => Some(Act::ShuffleIn),
                    _ => dest(p).map(Act::To),
                };
                if let Some(a) = act {
                    if matches!(a, Act::Call { .. }) && f.kind.is_none() { f.kind = Some(Kind::Unit); }
                    fx.chosen = true;
                    return Some(Step::If(vec![], vec![Step::Choose { who: Side::Me, zone: z, filter: f, min: if c[2].is_empty() && c[4].is_empty() { n } else { 0 }, max: n }, Step::Do(Target::Chosen, a)]));
                }
            }
        }
        p.s = s0;
    }
    let save = p.s;
    if let Some(d) = duration(p) { fx.dur = Some(d); p.is(r",?\s*(?:and )?"); }
    if let Some(c) = p.m(&format!(r"(?:you )?draws? {} cards?\b", NUM)) { return Some(Step::Draw(parse_num(&c[1])?)); }
    if let Some(c) = p.m(r"(soul|counter|energy)-charge (\d+)") {
        let n = parse_num(&c[2])?;
        return Some(match c[1].to_lowercase().as_str() { "soul" => Step::SoulCharge(n), "counter" => Step::CounterCharge(n), _ => Step::EnergyCharge(n) });
    }
    if let Some(c) = p.m(&format!(r"put the top (?:{} )?cards? of your deck into (?:your )?damage", NUM)) { fx.chosen = true; return Some(Step::DamageTop(if c[1].is_empty() { 1 } else { parse_num(&c[1])? })); }
    if let Some(c) = p.m(&format!(r"discard the top (?:{} )?cards? of your deck", NUM)) { fx.chosen = true; return Some(Step::Mill(if c[1].is_empty() { 1 } else { parse_num(&c[1])? })); }
    if let Some(c) = p.m(&format!(r"reveal (?:the top {n} cards?|the top card|{n} cards? from the top) of (?:your|the) deck\b", n = NUM)) {
        let n = if c[1].is_empty() && c[2].is_empty() { 1 } else { parse_num(if c[1].is_empty() { &c[2] } else { &c[1] })? };
        return Some(Step::If(vec![], vec![Step::Look(n), Step::Revealed]));
    }
    if p.is(r"shuffle (?:your|the|that) deck\b") { return Some(Step::Shuffle); }
    if let Some(c) = p.m(&format!(r"look at (?:up to )?(?:the top {n} cards?|the top card|{n} cards? from the top) (?:of|from) (?:your|the) deck\b", n = NUM)) {
        fx.chosen = true;
        return Some(Step::Look(if c[1].is_empty() && c[2].is_empty() { 1 } else { parse_num(if c[1].is_empty() { &c[2] } else { &c[1] })? }));
    }
    if let Some(c) = p.m(&format!(r"put (?:the top {n} cards? of|the top card of|{n} cards? from the top of) your deck into (?:your )?(drop|soul)\b", n = NUM)) {
        let n = if c[1].is_empty() && c[2].is_empty() { 1 } else { parse_num(if c[1].is_empty() { &c[2] } else { &c[1] })? };
        return Some(if c[3].eq_ignore_ascii_case("soul") { Step::SoulCharge(n) } else { fx.chosen = true; Step::Mill(n) });
    }
    if p.is(r"put (?:the rest|the remaining cards)\b") { return Some(Step::RestOfLooked(dest(p)?)); }
    if p.is(r"discard the rest\b") { return Some(Step::RestOfLooked(Dest::Drop)); }
    if let Some(z) = p.m(r"search your deck((?:, |, or |, and | or | and )(?:hand|soul|drop|deck|bind)(?:(?:, |, or |, and | or | and )(?:hand|soul|drop|bind))*)? for ") {
        let mut zones = vec![Zone::Deck];
        for (w, k) in [("soul", Zone::Soul), ("drop", Zone::Drop), ("hand", Zone::Hand), ("bind", Zone::Bind)] { if z[1].to_lowercase().contains(w) { zones.push(k); } }
        p.is(r"up to ");
        let n = p.m(&format!(r"{} ", NUM)).and_then(|c| parse_num(&c[1])).or_else(|| p.s.starts_with('"').then_some(1))?;
        let (f, _) = filter(p)?;
        fx.chosen = true;
        return Some(Step::Search { filter: f, max: n, zones });
    }
    if let Some(c) = p.m(&format!(r"(?:search for|reveal|choose|put|call) (up to )?{} ", NUM)) {
        // only the "from among them" forms belong here
        let w = c[0].to_lowercase();
        let n = parse_num(&c[2])?;
        if let Some((f, _)) = filter(p) {
            if p.is(r"\s+from among (?:them|those cards)\b") && (w.starts_with("choose") || w.starts_with("search") || w.starts_with("reveal") || cached(r"(?i)^\s+(?:into|on|to)\b").is_match(p.s)) {
                if c[1].is_empty() && !w.starts_with("search") && f.kind.is_some() { p.s = save; return None; }
                fx.chosen = true;
                let pick = Step::FromLooked { filter: f, max: n };
                if w.starts_with("put") { return Some(Step::If(vec![], vec![pick, Step::Do(Target::Chosen, Act::To(dest(p)?))])); }
                if w.starts_with("call") {
                    p.m(r"\s+to \(RC\)")?;
                    return Some(Step::If(vec![], vec![pick, Step::Do(Target::Chosen, Act::Call { rest: false, open: false, back: false })]));
                }
                if w.starts_with("reveal") { return Some(Step::If(vec![], vec![pick, Step::Do(Target::Chosen, Act::To(Dest::Reveal))])); }
                return Some(pick);
            }
        }
        p.s = save;
        if let Some(d) = duration(p) { fx.dur = Some(d); p.is(r",?\s*(?:and )?"); }
    }
    // the opponent picks
    if let Some(c) = p.m(&format!(r"your opponent chooses {} (of their )?", NUM)) {
        let n = parse_num(&c[1])?;
        let (f, h) = filter(p)?;
        let z = if !c[2].is_empty() { field_zone(h)? } else { zone_word(&p.m(r"\s+from their (hand)\b")?[1])? };
        p.m(&format!(r",?\s+(?:and )?(?:retires|discards) {}\b", IT))?;
        return Some(Step::If(vec![], vec![Step::OppChoose { zone: z, filter: f, n }, Step::Do(Target::Chosen, if z == Zone::Hand { Act::To(Dest::Drop) } else { Act::Retire })]));
    }
    // "retire up to one of your opponent's grade 1 or less rear-guards", "discard a card from your hand"
    if let Some(c) = p.m(&format!(r"(choose|retire|discard|\[?stand\]?|\[?rest\]?|bind) (up to )?(?:{} |(all|any number) )?(?:(of|another of) )?(your opponent's |your )?(other )?", NUM)) {
        let verb = c[1].to_lowercase().trim_matches(['[', ']']).to_string();
        let has_n = !c[3].is_empty();
        if verb == "choose" || has_n || !c[4].is_empty() {
            let any_number = c[4].to_lowercase().starts_with("any");
            let n = if !c[4].is_empty() { 99 } else if has_n { parse_num(&c[3])? } else { 1 };
            let mut who = whose(&c[6]);
            if let Some((mut f, h)) = filter(p) {
                if c[5].to_lowercase().contains("another") || !c[7].is_empty() { f.other = true; }
                let z = match choose_zone(p, h) {
                    Some((Zone::Deck, _)) => { p.s = save; return None; }
                    Some((z, mine)) => { if !mine { who = Side::Opp; } z }
                    None if c[6].is_empty() && verb == "discard" => Zone::Hand,
                    None if c[6].is_empty() => { p.s = save; return None; }
                    None => field_zone(h)?,
                };
                fx.chosen = true;
                // a battle target is not optional, so "up to" matters
                let choose = Step::Choose { who, zone: z, filter: f, min: if c[2].is_empty() && !any_number { n } else { 0 }, max: n };
                let act = match verb.as_str() {
                    "choose" => return Some(choose),
                    "retire" => Act::Retire,
                    "discard" => Act::To(Dest::Drop),
                    "stand" => Act::Stand,
                    "rest" => Act::Rest,
                    _ => Act::To(Dest::Bind),
                };
                return Some(Step::If(vec![], vec![choose, Step::Do(Target::Chosen, act)]));
            }
        }
        p.s = save;
        if let Some(d) = duration(p) { fx.dur = Some(d); p.is(r",?\s*(?:and )?"); }
    }
    let self_word = cached(r"(?i)^(?:retire|discard|bind|remove|reveal|\[?stand\]?|\[?rest\]?|call|ride|return|put|heal|turn) this (?:unit|card)\b").is_match(p.s);
    let at = p.s;
    if let Some(mut a) = act_on_it(p) {
        if matches!(a, Act::Retire) && at.to_lowercase().starts_with("discard") { a = Act::To(Dest::Drop); }
        return Some(Step::Do(if self_word { Target::This } else { it_target(fx) }, a));
    }
    if p.is(r"\[legion\]") { return if fx.chosen { Some(Step::Do(Target::Chosen, Act::Legion)) } else { p.s = save; None }; }
    if let Some(c) = p.m(r"(?:until end of that battle, )?your opponent cannot call (?:grade (\d+) or greater (?:cards|units)|(sentinels)) (?:from (?:their )?hand )?to \(GC\)|(?:until end of that battle, )?your opponent cannot call (?:grade (\d+) or greater (?:cards|units)|(sentinels)) from (?:their )?hand") {
        p.is(r"\s+from (?:their )?hand");
        p.is(r"\s+until end of (?:that|the) battle");
        let g = if c[1].is_empty() { &c[3] } else { &c[1] };
        return Some(if g.is_empty() { Step::NoSentinels } else { Step::NoGuardFromGrade(g.parse().ok()?) });
    }
    if p.is(r"your opponent cannot intercept(?: until end of that battle)?") { return Some(Step::NoIntercept); }
    if let Some(t) = subject(p, fx) {
        p.is(r"\s+");
        if let Some(r) = on_subject(p, fx, t) { return Some(r); }
    }
    p.s = save;
    None
}

/// Split at ". " outside quotes and brackets.
fn sentences(s: &str) -> Vec<&str> {
    let (mut out, mut start, mut q, mut d) = (Vec::new(), 0, false, 0i32);
    let b = s.as_bytes();
    for i in 0..b.len() {
        match b[i] {
            b'"' => q = !q,
            b'[' => d += 1,
            b']' => d -= 1,
            b'.' if !q && d <= 0 && b.get(i + 1).is_none_or(|c| c.is_ascii_whitespace() || *c == b'"') => { out.push(&s[start..=i]); start = i + 1; }
            _ => {}
        }
    }
    if !s[start..].trim().is_empty() { out.push(&s[start..]); }
    out
}

/// The part of the steps left for the player, if any.
fn by_hand(steps: &[Step]) -> Option<String> {
    steps.iter().find_map(|s| match s {
        Step::ByHand(t) => Some(t.clone()),
        Step::If(_, v) | Step::May(_, v) | Step::Pay(_, _, v) | Step::Later { steps: v, .. } => by_hand(v),
        Step::OneOf(o) => o.iter().find_map(|x| by_hand(&x.1)),
        _ => None,
    })
}

/// The whole effect. Returns the steps understood and the text that was not.
fn effect(body: &str, fx: &mut Fx) -> (Vec<Step>, Option<String>) {
    let sents = sentences(body);
    let mut steps = Vec::new();
    for (i, s) in sents.iter().enumerate() {
        let rest = || sents[i + 1..].concat();
        fx.dur = None;
        fx.subject = None;
        // a duration given once covers the whole sentence
        if let Some(m) = cached(r"(?i)until (?:the )?end of (?:that battle|the battle|this battle|turn|that turn|this turn|the turn|your opponent's next turn)").find(s) {
            fx.dur = duration(&mut P { s: m.as_str() });
        }
        let mut p = P::new(s);
        match sentence(&mut p, fx, &rest()) {
            Some((v, took_rest)) => {
                steps.extend(v);
                if took_rest { return (steps, None); }
            }
            None => {
                let left = sents[i..].concat().trim().to_string();
                if !left.trim_matches(['.', ' ', '\n']).is_empty() { return (steps, Some(left)); }
            }
        }
    }
    (steps, None)
}

/// One sentence; `after` is the text behind it, which a mid-text cost covers too.
fn sentence(p: &mut P, fx: &mut Fx, after: &str) -> Option<(Vec<Step>, bool)> {
    p.is(r"[\s,・]*(?:(?:then|also|and|after that)\b,?\s*)?");
    let mut steps = Vec::new();
    loop {
        if p.done() { return Some((steps, false)); }
        // a cost in the middle covers everything that follows
        if p.is(r"\[cost\]") {
            let cost = read_cost(p)?;
            p.is(r"\s*,?\s*(?:and )?");
            let text = format!("{}{}", p.s, after);
            let (inner, left) = effect(&text, fx);
            let mut inner = inner;
            if let Some(l) = left { inner.push(Step::ByHand(l)); }
            steps.push(Step::Pay(cost, text.trim().to_string(), inner));
            return Some((steps, true));
        }
        if p.is(r"if you (?:do|did) not,\s*") { steps.push(Step::If(vec![Cond::Did(false)], sentence(p, fx, "")?.0)); return Some((steps, false)); }
        if p.is(r"if you (?:do|did|called an? (?:card|unit)|put an? card into your hand|retired an? (?:card|unit)),\s*") { steps.push(Step::If(vec![Cond::Did(true)], sentence(p, fx, "")?.0)); return Some((steps, false)); }
        if p.is(r"if ") {
            let v = conds(p)?;
            p.m(r"\s*,\s*(?:then )?")?;
            let (inner, took) = sentence(p, fx, after)?;
            steps.push(Step::If(v, inner));
            return Some((steps, took));
        }
        if p.is(r"you may ") {
            let text = p.s.trim().to_string();
            let (inner, took) = sentence(p, fx, "")?;
            steps.push(Step::May(text, inner));
            return Some((steps, took));
        }
        if let Some(c) = p.m(r"at the end of (?:that|the) (turn|battle),\s*") {
            let (inner, _) = sentence(p, fx, "")?;
            steps.push(Step::Later { battle: c[1].eq_ignore_ascii_case("battle"), steps: inner });
            return Some((steps, false));
        }
        if let Some(c) = p.m(r"(?:perform|choose|do) (one|all) of the following(?: and perform it)?\s*[.:]?\s*$") {
            let mut opts = Vec::new();
            for o in after.split('・').map(str::trim).filter(|o| !o.is_empty()) {
                let mut f2 = Fx { dur: None, last_dur: None, chosen: fx.chosen, event: fx.event, subject: None };
                let (st, left) = effect(o, &mut f2);
                if left.is_some() || st.is_empty() || by_hand(&st).is_some() { stuck(o); return None; }
                opts.push((o.to_string(), st));
            }
            if opts.len() < 2 { return None; }
            steps.push(if c[1].eq_ignore_ascii_case("one") { Step::OneOf(opts) } else { Step::If(vec![], opts.into_iter().flat_map(|o| o.1).collect()) });
            return Some((steps, true));
        }
        let at = p.s;
        match step(p, fx) {
            Some(s) => steps.push(s),
            // the start is done by the game, the rest is named for the player
            None => {
                steps.push(Step::ByHand(put_back(format!("{}{}", at, after).trim())));
                return Some((steps, true));
            }
        }
        if p.done() { return Some((steps, false)); }
        p.m(r"\s*(?:,\s*(?:(?:and|then|also)\b\s*)*|(?:and|then)\b\s*(?:then\s+)?)")?;
    }
}

// ───────────── timing ─────────────

#[derive(Default)]
struct Trigger { on: Vec<&'static str>, any: bool, when: Vec<Cond>, zones: Vec<&'static str>, about_other: bool }

fn trigger(p: &mut P) -> Option<Trigger> {
    let mut t = Trigger::default();
    if p.is(r"during your turn, ") { t.when.push(Cond::MyTurn); }
    if p.is(r"during your main phase, ") { t.when.extend([Cond::MyTurn, Cond::Phase("main", true)]); }
    // the attack this unit is boosting
    if let Some(c) = p.m(r"when (?:the attack this unit boosted hits|an attack hits(?: a vanguard)? during the battle (?:that )?this unit (?:boosted|boosts))( a vanguard)?") {
        t.on = vec!["hit"];
        t.any = true;
        t.when.push(Cond::InBattle { boosting: true });
        if c[0].to_lowercase().contains("a vanguard") { t.when.push(Cond::EvTarget { vg_only: true, filter: Default::default() }); }
        if p.is(r" (?:an? |your )") { let (f, h) = filter(p)?; if h == Head::Van { t.when.push(Cond::EvCardOn(vec![Zone::VC])); } t.when.push(Cond::EvCard(f)); }
        return p.is(r"\s*,\s*").then_some(t);
    }
    if let Some(c) = p.m(r"when your (?:vanguard's )?(drive|damage) check reveals an? ") {
        t.on = vec!["revealed"];
        t.any = true;
        t.when.extend([Cond::EvMine(Side::Me), Cond::EvByWord(if c[1].eq_ignore_ascii_case("drive") { "drive" } else { "damage" })]);
        let (f, _) = filter(p)?;
        t.when.push(Cond::EvCard(f));
        return p.is(r"\s*,\s*").then_some(t);
    }
    if let Some(c) = p.m(r"when this (?:unit's drive check reveals an? |card is revealed for an? (drive|damage) check)") {
        if c[1].is_empty() {
            t.on = vec!["revealed"];
            t.any = true;
            let (f, _) = filter(p)?;
            t.when.extend([Cond::EvMine(Side::Me), Cond::EvByWord("drive"), Cond::InBattle { boosting: false }, Cond::EvCard(f)]);
            return p.is(r"\s*,\s*").then_some(t);
        }
        t.on = vec!["revealed"];
        t.zones = vec!["trigger"];
        t.when.push(Cond::EvByWord(if c[1].eq_ignore_ascii_case("drive") { "drive" } else { "damage" }));
        return p.is(r"\s*,\s*").then_some(t);
    }
    if p.is(r"at the end of the battle your ") {
        t.on = vec!["battle_end"];
        t.any = true;
        let (f, h) = filter(p)?;
        t.when.extend([Cond::EvMine(Side::Me), Cond::EvCard(f)]);
        if h == Head::Van { t.when.push(Cond::EvCardOn(vec![Zone::VC])); }
        if h == Head::Rear { t.when.push(Cond::EvCardOn(vec![Zone::RC])); }
        p.m(r"\s+attacked( a vanguard)?").map(|c| if !c[1].is_empty() { t.when.push(Cond::AttackingVanguard) })?;
        return p.is(r"\s*,\s*").then_some(t);
    }
    if let Some(c) = p.m(r"at the (?:beginning|start) of your (main phase|battle phase|ride phase|turn)") {
        t.on = vec![match c[1].to_lowercase().as_str() { "main phase" => "main_phase", "battle phase" => "battle_phase", "ride phase" => "ride_phase", _ => "turn_start" }];
        t.any = true;
        t.when.push(Cond::EvMine(Side::Me));
        return p.is(r"\s*,\s*").then_some(t);
    }
    if p.is(r"at the end of your turn\s*,\s*") {
        t.on = vec!["end_phase"];
        t.any = true;
        t.when.push(Cond::EvMine(Side::Me));
        return Some(t);
    }
    let all = p.s;
    if let Some(c) = p.m(r"at the end of the battle(?: that| in which)? (?:this unit|it) (attacked or boosted|attacked|boosted)( a vanguard)?") {
        let w = c[1].to_lowercase();
        // "boosted a vanguard with X in its card name"
        if w == "boosted" && !c[2].is_empty() && !p.s.starts_with(',') {
            p.s = &all[all.len() - p.s.len() - "vanguard".len()..];
            let (f, _) = filter(p)?;
            t.on.push("boost_end");
            t.when.push(Cond::EvBoosted { vg_only: true, filter: f });
            return p.is(r"\s*,\s*").then_some(t);
        }
        if w.contains("attacked") { t.on.push("battle_end"); }
        if w.contains("boosted") { t.on.push("boost_end"); }
        if !c[2].is_empty() {
            if w == "boosted" { t.when.push(Cond::EvBoosted { vg_only: true, filter: Default::default() }); } else { t.when.push(Cond::AttackingVanguard); }
        } else if w == "boosted" && p.is(r" your vanguard") { t.when.push(Cond::EvBoosted { vg_only: true, filter: Default::default() }); }
        if w == "attacked" { p.is(r" while boosted").then(|| t.when.push(Cond::SelfBoosted)); }
        return p.is(r"\s*,\s*").then_some(t);
    }
    p.m(r"when ")?;
    // who the event is about
    if p.is(r"(?:this unit|this card|it|its)('s)?\b") {
    } else if cached(r"(?i)^(?:placed|rode upon|put on)\b").is_match(p.s) {
    } else if let Some(c) = p.m(r"(another of your|your opponent's|your other|your)\s+") {
        t.any = true;
        t.about_other = true;
        let w = c[1].to_lowercase();
        t.when.push(Cond::EvMine(whose(&w)));
        let (mut f, h) = filter(p)?;
        if w.contains("other") { f.other = true; }
        t.when.push(Cond::EvCard(f));
        match h { Head::Van => t.when.push(Cond::EvCardOn(vec![Zone::VC])), Head::Rear => t.when.push(Cond::EvCardOn(vec![Zone::RC])), Head::Guard => return None, _ => {} }
        p.is(r"'s\b");
    } else if let Some(c) = p.m(&format!(r"an?(other)? {} rides this unit", GROUPS)) {
        t.on = vec!["rode_upon"];
        t.zones = vec!["soul"];
        t.when.push(Cond::EvBy(CardFilter { groups: grouped(&c[2]), ..Default::default() }));
        return p.is(r"\s*,\s*").then_some(t);
    } else { return None; }
    p.is(r"\s+");
    if let Some(c) = p.m(r"(?:is |are )?(placed|put)(?: on (?:your |the )?(\((?:VC|RC|GC|VC/RC|RC/GC|GC/RC|VC/RC/GC)\)(?: or (?:placed on |put on )?\((?:VC|RC|GC)\))?))?") {
        t.on.push("placed");
        if !c[2].is_empty() {
            let z = c[2].to_uppercase();
            let mut zs = Vec::new();
            for (k, zz) in [("VC", Zone::VC), ("RC", Zone::RC), ("GC", Zone::GC)] { if z.contains(k) { zs.push(zz); } }
            // "put on (GC)" also covers intercepting
            if c[1].eq_ignore_ascii_case("put") && zs.contains(&Zone::GC) { t.on.push("intercept"); }
            if !t.any { t.zones = zs.iter().map(|z| match z { Zone::VC => "VC", Zone::RC => "RC", _ => "GC" }).collect(); }
            t.when.push(Cond::EvCardOn(zs));
        }
        if let Some(c) = p.m(r" from (?:your )?(hand|deck|drop|soul|bind|g zone|ride deck)(?: or (hand|deck|drop|soul))?(?: by card effects?)?") {
            let mut v = vec![zone_word(&c[1])?];
            if !c[2].is_empty() { v.push(zone_word(&c[2])?); }
            t.when.push(Cond::EvFrom(v));
        }
        if p.is(r" by riding(?: (?:from|on) (?:an? )?)?") {
            t.when.push(Cond::EvByWord("ride"));
            if !cached(r"^(?:,| during)").is_match(p.s) { let (f, _) = filter(p)?; t.when.push(Cond::EvBy(f)); }
        }
        cause(p, &mut t)?;
        phase_word(p, &mut t);
    } else if p.is(r"attack hits\b") {
        t.on.push("hit");
        attacked(p, &mut t)?;
    } else if p.is(r"attack (?:does|did) not hit\b") {
        t.on.push("not_hit");
        attacked(p, &mut t)?;
    } else if let Some(c) = p.m(r"attacks?\b( or boosts)?") {
        t.on.push("attack");
        if !c[1].is_empty() { t.on.push("boost"); }
        attacked(p, &mut t)?;
    } else if p.is(r"boosts\b") {
        t.on.push("boost");
        let save = p.s;
        if p.is(r" (?:an? |your )") {
            let (f, h) = filter(p)?;
            t.when.push(Cond::EvBoosted { vg_only: h == Head::Van, filter: f });
        } else { p.s = save; }
    } else if p.is(r"is boosted\b") {
        t.on.push("boosted");
        if p.is(r" by (?:an? )?") { let (f, _) = filter(p)?; t.when.push(Cond::EvBy(f)); }
    } else if p.is(r"(?:is )?rode upon\b") {
        t.on.push("rode_upon");
        t.zones = vec!["soul"];
        if p.is(r" by (?:an? )?") { let (f, _) = filter(p)?; t.when.push(Cond::EvBy(f)); }
    } else if p.is(r"is attacked\b") { t.on.push("attacked");
    } else if p.is(r"intercepts\b") { t.on.push("intercept"); t.zones = vec!["GC"];
    } else if p.is(r"\[legion\]") { t.on.push("legion");
    } else if p.is(r"\[stride\]") { t.on.push("stride"); phase_word(p, &mut t);
    } else if p.is(r"is retired\b") {
        t.on.push("retired");
        if !t.any { t.zones = vec!["drop"]; }
        if let Some(c) = p.m(r" from (?:your )?\((RC|GC|VC/RC)\)") { t.when.push(Cond::EvFromTag(if c[1].eq_ignore_ascii_case("GC") { "GC" } else { "RC" })); }
        cause(p, &mut t)?;
        phase_word(p, &mut t);
    } else if p.is(r"is discarded from (?:your )?hand\b") { t.on.push("discarded"); if !t.any { t.zones = vec!["drop"]; } if p.is(r" (?:while riding(?: from the ride deck)?|for the cost of riding|while paying the cost (?:of|for) riding)") { t.when.push(Cond::EvByWord("ride")); } cause(p, &mut t)?; phase_word(p, &mut t);
    } else { return None; }
    // "placed on (RC) or discarded from hand": either event, each with its own terms
    if !t.any && p.is(r",? or (?:when )?(?:(?:this unit|this card|it) )?(?:is )?") {
        let text = format!("when this card is {}", p.s);
        let mut q = P { s: &text };
        let other = trigger(&mut q)?;
        if other.any { return None; }
        p.s = &p.s[p.s.len() - q.s.len()..];
        let all = |x: &Trigger| Cond::All(vec![Cond::Any(x.on.iter().map(|n| Cond::EvIs(n)).collect()), Cond::All(x.when.clone())]);
        t.when = vec![Cond::Any(vec![all(&t), all(&other)])];
        t.on.extend(other.on);
        // no zone given means anywhere
        if t.zones.is_empty() || other.zones.is_empty() { t.zones.clear(); } else { t.zones.extend(other.zones); }
        return Some(t);
    }
    p.is(r"\s*,\s*").then_some(t)
}

fn phase_word(p: &mut P, t: &mut Trigger) {
    if p.is(r" (?:during your turn)") { t.when.push(Cond::MyTurn); }
    if let Some(c) = p.m(r" (during|other than during) (?:your|the) (main|battle|ride) phase") {
        let yes = c[1].eq_ignore_ascii_case("during");
        let ph = match c[2].to_lowercase().as_str() { "main" => "main", "battle" => "battle", _ => "ride" };
        t.when.push(Cond::Phase(ph, yes));
        if yes { t.when.push(Cond::MyTurn); }
    }
}

/// " by your card's ability", " by the ability of your vanguard with ...", " by a card effect"
fn cause(p: &mut P, t: &mut Trigger) -> Option<()> {
    if p.is(r" (?:by|due to) (?:an?|any|either)(?: player's| card's|'s)? ?(?:card'?s?)?(?:'s)? ?(?:abilit(?:y|ies)|effects?)\b") {
        t.when.push(Cond::EvCause(None, Default::default()));
    } else if let Some(c) = p.m(r" (?:by|due to) (your opponent's|your) card(?:'s|s'|s)? (?:abilit(?:y|ies)|effects?)\b") {
        t.when.push(Cond::EvCause(Some(whose(&c[1])), Default::default()));
    } else if let Some(c) = p.m(r" (?:by|due to) the (?:ability|effect) of (your |an? )?") {
        let (f, _) = filter(p)?;
        t.when.push(Cond::EvCause(c[1].to_lowercase().starts_with("your").then_some(Side::Me), f));
    } else if p.is(r" (?:by|due to) your vanguard's (?:ability|effect)\b") {
        t.when.push(Cond::EvCause(Some(Side::Me), Default::default()));
        t.when.push(Cond::EvCauseVg);
    }
    Some(())
}

fn attacked(p: &mut P, t: &mut Trigger) -> Option<()> {
    if p.is(r" (?:a |your opponent's )vanguard\b(?: with)?") {
        if p.s.starts_with(' ') { return None; }
        t.when.push(Cond::EvTarget { vg_only: true, filter: Default::default() });
    } else if p.is(r" (?:an? |your opponent's )") {
        let (f, h) = filter(p)?;
        t.when.push(Cond::EvTarget { vg_only: h == Head::Van, filter: f });
    }
    Some(())
}

// ───────────── abilities ─────────────

struct Header { zones: Vec<String>, once: bool, conds: Vec<Cond> }

/// "(VC)[1/turn][Generation Break 2]:"
fn header(p: &mut P) -> Option<Header> {
    let mut h = Header { zones: vec![], once: false, conds: vec![] };
    loop {
        p.is(r"\s+");
        if p.is(r":\s*") {
            if !cached(r"(?i)^(?:\((?:VC|RC|GC)|:)").is_match(p.s) { return Some(h); }
            continue;
        }
        if let Some(c) = p.m(r"(front|back) row(?: (left|center|right))?\s*") {
            let front = c[1].eq_ignore_ascii_case("front");
            h.conds.push(Cond::SelfMatches(CardFilter { front: Some(front), circle: match (front, c[2].to_lowercase().as_str()) { (_, "") => None, (true, "left") => Some("FL".into()), (true, "right") => Some("FR".into()), (false, "left") => Some("BL".into()), (false, "center") => Some("BC".into()), (false, "right") => Some("BR".into()), _ => return None }, ..Default::default() }));
            continue;
        }
        if let Some(c) = p.m(r"\(((?:VC|RC|GC)(?:\s*/\s*(?:VC|RC|GC))*)\)(?:\s*(?:/|or)\s*)?") {
            for z in c[1].split('/') { h.zones.push(z.trim().to_uppercase()); }
            continue;
        }
        if let Some(c) = p.m(r"[(\[]?(soul|drop|hand|bind|damage|g zone|order zone|crest)[)\]]?") {
            h.zones.push(match c[1].to_lowercase().as_str() { "g zone" => "gzone".into(), "order zone" => "order".into(), z => z.to_string() });
            continue;
        }
        if p.is(r"\[?1/turn\]?") { h.once = true; continue; }
        if let Some(c) = p.m(r"\[?limit-break (\d+)\]?") { h.conds.push(Cond::LimitBreak(c[1].parse().ok()?)); continue; }
        if let Some(c) = p.m(r"\[?generation-break (\d+)\]?") { h.conds.push(Cond::GenerationBreak(c[1].parse().ok()?)); continue; }
        // "[ACT](RC) If ..." without a colon
        if cached(r"(?i)^(?:if|when|at|during|this|choose|all|you|\[cost\]|forerunner|sentinel|lord|restraint)\b|^\[cost\]").is_match(p.s) { return Some(h); }
        return None;
    }
}

fn all_hold(v: Vec<Cond>) -> Option<Arc<dyn Fn(&AbilityCtx) -> bool + Send + Sync>> {
    if v.is_empty() { return None; }
    Some(Arc::new(move |c: &AbilityCtx| v.iter().all(|x| x.holds(c.gs(), c.me_idx, c.card_uid, &c.ev, &Env::default()))))
}

fn scripted(steps: Vec<Step>) -> AbilityEffect {
    AbilityEffect::Scripted(Arc::new(move |ctx: &mut AbilityCtx| {
        let (me, src, ev) = (ctx.me_idx, ctx.card_uid, ctx.ev.clone());
        if let Some(ref mut g) = ctx.game_mut { run(g, me, src, &ev, &mut Env { did: true, ..Default::default() }, &steps); }
    }))
}

fn blank(kind: AbilityKind, text: &str) -> AbilityDef {
    AbilityDef {
        kind, on: None, zones: vec![], timing: "main".into(), once: false, any: false, optional: false, cost: None,
        text: text.trim().to_string(), manual_note: None, needs: vec![], granted: None, filter: None, condition: None, cont_self: None, cont_aura: None, effect: None,
    }
}

fn first_only(steps: &[Step]) -> bool { matches!(steps, [Step::May(..)]) }

pub fn compile_order_effect(text: &str) -> Option<AbilityEffect> {
    let body = order_body(text)?.2;
    let (mut steps, left) = effect(&body, &mut Fx { dur: None, last_dur: None, chosen: false, event: false, subject: None });
    if let Some(l) = left { steps.push(Step::ByHand(l)); }
    (!steps.is_empty()).then(|| scripted(steps))
}

/// Did the parser understand every word of an order's effect?
#[cfg(test)]
pub fn order_is_full(text: &str) -> bool {
    order_body(text).is_some_and(|b| b.2.trim().is_empty() || { let (s, l) = effect(&b.2, &mut Fx { dur: None, last_dur: None, chosen: false, event: false, subject: None }); l.is_none() && by_hand(&s).is_none() })
}

/// Cost and conditions for playing an order: "Play this with [COST][...] if ...!"
/// None: the requirements are not understood, so the game must not offer it.
pub fn order_requirements(text: &str) -> Option<(Option<Cost>, Vec<Cond>)> {
    let (cost, c, _) = order_body(text)?;
    Some((cost, c))
}

fn order_body(text: &str) -> Option<(Option<Cost>, Vec<Cond>, String)> {
    let norm = cut_quoted(&normalize(text));
    let untagged = norm.split("[AUTO]").next().unwrap_or("").split("[ACT]").next().unwrap_or("").split("[CONT]").next().unwrap_or("").trim();
    let mut p = P::new(untagged);
    let (mut cost, mut cs) = (None, Vec::new());
    p.is(r"(?:normal|blitz|set) order\s*:?\s*");
    if p.is(r"play this with ") {
        if p.is(r"\[cost\]") { cost = Some(read_cost(&mut p)?); }
        if p.is(r"\s*if ") { cs = conds(&mut p)?; }
        p.m(r"\s*[!.]\s*")?;
    } else if p.is(r"\[cost\]") {
        cost = Some(read_cost(&mut p)?);
        p.is(r"\s*[,.!:]?\s*(?:and )?");
    } else if p.is(r"you may only play this\b") { return None; }
    Some((cost, cs, p.s.to_string()))
}

/// Rules that change how a card is ridden, named or put in a deck.
pub fn card_rules(text: &str) -> CardRules {
    let mut r = CardRules::default();
    let n = cut_quoted(&normalize(text));
    for line in n.split("[CONT]").skip(1) {
        let line = line.split(['\n', '[']).next().unwrap_or("").trim_start_matches(':').trim().to_string();
        if let Some(c) = cached(r#"(?i)^(?:\(VC\):)?this (?:card|unit) is (?:also )?regarded as "(.+?)"\."#).captures(&line) { r.aliases.push(c[1].to_lowercase()); }
        if cached(r"(?i)^this card is from all clans and nations").is_match(&line) { r.all_clans = true; }
        if cached(r"(?i)^this card cannot be ridden\.").is_match(&line) { r.no_ride = true; }
        if let Some(c) = cached(r"(?i)^you may (?:have|include) (?:up to )?(\w+) .* in (?:a|your) deck").captures(&line) { r.max_copies = parse_num(&c[1]); }
        let mut p = P::new(&line);
        if p.is(r"this card can only be ridden from (?:an? )?") {
            // an unread restriction is not dropped: it then fits no vanguard
            let f = filter(&mut p).filter(|_| p.done()).map(|x| x.0);
            r.ride_from = Some(f.unwrap_or(CardFilter { names: vec!["?".into()], ..Default::default() }));
        }
    }
    if let Some(c) = cached(r"(?i)hand\)?:\s*while you are paying the cost for \[stride\], this card gets grade ?\+(\d)").captures(&n) { r.stride_grade = c[1].parse().unwrap_or(0); }
    r
}

fn is_rule(kind: AbilityKind, body: &str) -> bool {
    let b = body.trim_start_matches(':').trim();
    cached(r"(?i)^sentinel\b").is_match(b)
        || cached(r"(?i)^you may only have (?:up to )?\w+ [^.]* in (?:a|your) deck\.?$").is_match(b)
        || kind == AbilityKind::Cont
            && [
                r#"^(?:\(VC\):)?this (?:card|unit) is (?:also )?regarded as ".+?"\.?$"#, r"^this card is from all clans and nations\.?$", r"^this card cannot be ridden\.?$",
                r"^you may (?:have|include) (?:up to )?\w+ [^.]* in (?:a|your) deck\.?$", r"^\(?hand\)?:\s*while you are paying the cost for \[stride\], this card gets grade ?\+\d\.?$",
            ].iter().any(|r| cached(&format!("(?i){}", r)).is_match(b))
        || kind == AbilityKind::Cont && {
            let mut p = P::new(b);
            p.is(r"this card can only be ridden from (?:an? )?") && filter(&mut p).is_some() && p.done()
        }
}

pub fn compile(text: &str) -> (Vec<AbilityDef>, TextReport) {
    QUOTED.with(|q| q.borrow_mut().clear());
    let norm = cut_quoted(&normalize(text));
    let mut marks: Vec<(usize, usize, AbilityKind)> = Vec::new();
    for m in cached(r"(?i)\[(auto|act|cont)\]").find_iter(&norm) {
        let kind = match m.as_str().to_lowercase().as_str() { "[auto]" => AbilityKind::Auto, "[act]" => AbilityKind::Act, _ => AbilityKind::Cont };
        marks.push((m.start(), m.end(), kind));
    }
    let mut abilities = Vec::new();
    let mut report = TextReport::default();
    // "If ..., this card gets all of the following. ・[AUTO]...": the "if" covers every line
    let mut outer: Option<Option<Vec<Cond>>> = None;
    for (i, &(st, e, kind)) in marks.iter().enumerate() {
        let stop = marks.get(i + 1).map(|x| x.0).unwrap_or(norm.len());
        let bullet = norm[..st].trim_end().ends_with('・');
        let mut body = norm[e..stop].trim();
        STUCK.with(|s| s.borrow_mut().clear());
        if !bullet { outer = None; }
        let next_is_bullet = marks.get(i + 1).is_some() && body.ends_with('・');
        body = body.trim_end_matches('・').trim_end();
        let fail = |report: &mut TextReport, why: &str| {
            report.none += 1;
            let at = STUCK.with(|s| s.borrow().clone());
            let at = if cfg!(test) { format!(" @{}@", at.chars().take(90).collect::<String>().replace('\n', " ")) } else { String::new() };
            report.notes.push(format!("[{}] not automated ({}){}: {}", kind.tag(), why, at, put_back(body)));
        };
        if !bullet && next_is_bullet {
            // a heading for the lines below it
            let mut p = P::new(body);
            p.is(r":\s*");
            let mut cs = Vec::new();
            let ok = kind == AbilityKind::Cont && leading_conds(&mut p, &mut cs) && p.is(r"this (?:card|unit) gets all of the following\.?$");
            outer = Some(ok.then_some(cs));
            if ok { report.full += 1; } else { fail(&mut report, "heading"); }
            continue;
        }
        let result = match &outer {
            Some(None) => Err("its heading"),
            _ => block(kind, body),
        };
        match result {
            Ok(Some(mut ab)) => {
                if let Some(Some(cs)) = &outer {
                    let all: Vec<Cond> = cs.iter().chain(&ab.needs).cloned().collect();
                    let (own, extra) = (ab.condition.take(), all_hold(cs.clone()));
                    ab.needs = all;
                    ab.condition = Some(Arc::new(move |c: &AbilityCtx| own.as_ref().is_none_or(|f| f(c)) && extra.as_ref().is_none_or(|f| f(c))));
                }
                ab.text = put_back(&ab.text);
                match ab.manual_note.clone() {
                    Some(n) => {
                        let at = STUCK.with(|s| s.borrow().clone());
                        let at = if cfg!(test) { format!(" @{}@", at.chars().take(90).collect::<String>().replace('\n', " ")) } else { String::new() };
                        report.partial += 1;
                        report.notes.push(format!("[{}] by hand{}: {}", kind.tag(), at, put_back(&n)));
                    }
                    None => report.full += 1,
                }
                abilities.push(ab);
            }
            Ok(None) => report.full += 1, // deck-building rules and the like
            Err(why) => fail(&mut report, why),
        }
    }
    (abilities, report)
}

fn block(kind: AbilityKind, body: &str) -> Result<Option<AbilityDef>, &'static str> {
    if is_rule(kind, body) { return Ok(None); }
    if cached(r"(?i)^:?\s*forerunner\.?\s*$").is_match(body) { return Ok(Some(crate::cards::demo::forerunner_ability())); }
    let mut p = P::new(body);
    let h = header(&mut p).ok_or("zone or keyword")?;
    let mut ab = blank(kind, body);
    ab.once = h.once;
    ab.zones = h.zones.clone();
    if kind == AbilityKind::Cont { return cont(&mut p, h, ab).map(Some).ok_or("continuous effect"); }

    if kind == AbilityKind::Act {
        if let Some(l) = legion(&mut p, &h, body) { return l.map(Some); }
    }

    let mut cs = h.conds;
    let mut cost: Option<Cost> = None;
    let mut fx = Fx { dur: None, last_dur: None, chosen: false, event: false, subject: None };
    // old wording puts the cost first: "[Counter-Blast 1] When ..., you may pay the cost."
    let mut old_cost = false;
    if p.s.starts_with('[') && !cached(r"(?i)^\[(?:cost|stand|rest|legion|stride)\]").is_match(p.s) {
        cost = Some(read_cost(&mut p).ok_or("cost")?);
        old_cost = true;
        p.is(r"\s*[:,]?\s*");
    }
    if kind == AbilityKind::Auto {
        let t = trigger(&mut p).ok_or("timing")?;
        ab.on = Some(t.on.join("|"));
        ab.any = t.any;
        fx.event = t.about_other;
        if ab.zones.is_empty() { ab.zones = t.zones.iter().map(|s| s.to_string()).collect(); }
        ab.filter = all_hold(t.when);
    }
    if !leading_conds(&mut p, &mut cs) { return Err("condition"); }
    if cost.is_none() && p.is(r"\[cost\]") {
        cost = Some(read_cost(&mut p).ok_or("cost")?);
        p.is(r"\s*,?\s*(?:and )?");
        if !leading_conds(&mut p, &mut cs) { return Err("condition"); }
    }
    let pays = p.is(r"you may pay the cost(?:\.\s*if you do,?|,? and if you do,?|,? if you do,?|\.?)\s*");
    // an old-style cost on an AUTO without "you may pay the cost" is worded in a way we don't know
    if old_cost && kind == AbilityKind::Auto && !pays { return Err("cost wording"); }

    // "This ability cannot be used for the rest of that turn."
    let mut text = p.s.to_string();
    if let Some(m) = cached(r"(?i)\.?\s*this ability cannot be used for the rest of (?:that|the) turn\.?\s*$").find(&text) {
        text.truncate(m.start());
        text.push('.');
        ab.once = true;
    }
    let (mut steps, left) = effect(&text, &mut fx);
    if steps.is_empty() && left.is_none() { return Err("effect"); }
    if let Some(ref l) = left { steps.push(Step::ByHand(put_back(l))); }
    let left = by_hand(&steps);
    ab.optional = cost.is_some() && !first_only(&steps);
    ab.cost = cost;
    ab.manual_note = left;
    ab.needs = cs.clone();
    ab.condition = all_hold(cs);
    if ab.zones.is_empty() { ab.zones = vec!["VC".into(), "RC".into()]; }
    ab.effect = Some(scripted(steps));
    Ok(Some(ab))
}

/// Seek Mate: [Legion 20000]"Blaster Blade Seeker" (rules 14.11).
fn legion(p: &mut P, h: &Header, body: &str) -> Option<Result<AbilityDef, &'static str>> {
    p.m(r"\[legion\s*(\d+)\]\s*")?;
    let Some(c) = p.m(NAMES) else { return Some(Err("legion mate")); };
    if !p.done() { return Some(Err("legion wording")); }
    let mate = CardFilter { names: quoted(&c[1]), ..Default::default() };
    let mut ab = blank(AbilityKind::Act, body);
    ab.zones = if h.zones.is_empty() { vec!["VC".into()] } else { h.zones.clone() };
    ab.text = format!("Legion with {}: return four cards from your drop zone to your deck, then search your deck for it.", c[1]);
    ab.needs = vec![Cond::CanLegion];
    ab.condition = all_hold(ab.needs.clone());
    ab.effect = Some(AbilityEffect::Scripted(Arc::new(move |ctx: &mut AbilityCtx| {
        let (me, src) = (ctx.me_idx, ctx.card_uid);
        if let Some(ref mut g) = ctx.game_mut { let _ = g.seek_mate(me, src, &mate); }
    })));
    Some(Ok(ab))
}

fn cont(p: &mut P, h: Header, mut ab: AbilityDef) -> Option<AbilityDef> {
    // only these zones are watched for continuous effects
    if !h.zones.iter().all(|z| matches!(z.as_str(), "VC" | "RC" | "GC" | "order" | "crest")) { return None; }
    if ab.zones.is_empty() { ab.zones = vec!["VC".into(), "RC".into()]; }
    let mut parts: Vec<ContPart> = Vec::new();
    let flag = |f: &str| StatMods { flags: vec![f.to_string()], ..Default::default() };
    if p.is(r"(?:lord|restraint)\b") {
        if !p.done() { return None; }
        let lord = body_is_lord(&ab.text);
        let mods = flag(if lord { "lord" } else { "no_attack" });
        parts.push(ContPart { conds: h.conds.clone(), target: Target::This, mods, per: None });
    }
    for s in sentences(p.s) {
        let mut p = P::new(s);
        let mut cs = h.conds.clone();
        if !leading_conds(&mut p, &mut cs) { return None; }
        if !cs.iter().all(|c| c.ok_for_cont()) { return None; }
        let fx = Fx { dur: None, last_dur: None, chosen: false, event: false, subject: None };
        while !p.done() {
            if p.is(r"your opponent's intercept does not activate|your opponent cannot intercept") {
                parts.push(ContPart { conds: cs.clone(), target: Target::Group { who: Side::Opp, zone: Zone::RC, filter: Default::default() }, mods: flag("no_intercept"), per: None });
                if p.done() { break; }
                p.m(r"\s*(?:, and |, | and )")?;
                continue;
            }
            let target = subject(&mut p, &fx).or_else(|| {
                // "Your <Seeker> rear-guards get", "your vanguard with ... gets"
                let c = p.m(r"your (other )?")?;
                let (mut f, hd) = filter(&mut p)?;
                f.other = f.other || !c[1].is_empty();
                Some(Target::Group { who: Side::Me, zone: field_zone(hd)?, filter: f })
            })?;
            let (mods, per) = if p.is(r" gets? ") {
                let (m, g) = stat_mods(&mut p)?;
                if !g.is_empty() { return None; }
                (m, per_each(&mut p)?)
            } else if p.is(r" cannot attack\b") { if !(p.done() || p.s.starts_with(',')) { return None; } (flag("no_attack"), None)
            } else if p.is(r" can (?:also )?intercept from the back row\b") { (flag("back_intercept"), None)
            } else if p.is(r" can (?:also )?attack from the back row\b") { (flag("back_attack"), None)
            } else if p.is(r" cannot intercept\b") { (flag("no_intercept"), None)
            } else if p.is(r" cannot be chosen by your opponent's card effects\b") { (flag("resist"), None)
            } else { return None; };
            parts.push(ContPart { conds: cs.clone(), target, mods, per });
            if p.done() { break; }
            p.m(r"\s*(?:, and |, | and )")?;
        }
    }
    if parts.is_empty() { return None; }
    ab.needs = parts[0].conds.clone();
    ab.cont_aura = Some(Arc::new(move |ctx: &AbilityCtx, u: u64| {
        let mut sum: Option<StatMods> = None;
        for part in &parts {
            if let Some(m) = part.mods_for(ctx.gs(), ctx.me_idx, ctx.card_uid, u) { sum.get_or_insert_with(Default::default).add(&m); }
        }
        sum
    }));
    Some(ab)
}

fn body_is_lord(t: &str) -> bool { cached(r"(?i)\blord\b").is_match(t) }
