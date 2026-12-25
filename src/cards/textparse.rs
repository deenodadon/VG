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
use std::sync::{Arc, Mutex};

mod conds;
mod cont;
mod costs;
mod ends;
mod ways;
mod more;
mod persona;
mod odd;
mod own;
mod timing;
use conds::*;
use cont::*;
use costs::*;
use ends::*;
use ways::*;
use more::*;

const NUM: &str = r"(a|an|one|two|three|four|five|six|seven|eight|nine|ten|eleven|twelve|thirteen|fourteen|fifteen|sixteen|twenty|thirty|\d+)";
const NAMES: &str = r#"((?:cards? )?"[^"]+"(?:(?:, or |, | or )"[^"]+")*)"#;
const GROUPS: &str = r"(<[^<>]+>(?:(?:, or |, | or )<[^<>]+>)*)";
thread_local! {
    /// abilities in quotes, cut out of the text while it is parsed
    static QUOTED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    /// the shortest rest of the text a rule could not read (for measuring)
    static STUCK: RefCell<String> = const { RefCell::new(String::new()) };
    /// an ability given by this one is partly left to the player
    static HALF: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn stuck(rest: &str) {
    let rest = &stuck_at(rest)[..];
    let rest = rest.split('⟪').next_back().unwrap_or(rest);
    STUCK.with(|s| {
        let mut s = s.borrow_mut();
        if s.is_empty() || rest.len() < s.len() { *s = rest.to_string(); }
    });
}

/// Replace every quoted ability, such as "[AUTO](VC):When ...", with a mark,
/// so its words are not mistaken for this card's own ability.
fn cut_quoted(s: &str) -> String {
    // it gets "[AUTO]...", "<Overcharge> - [CONT]...", "Time Leap-[AUTO]..."
    let open = cached(r#"(?i)" *(?:<[\w ]+> *- *)?\[(?:auto|act|cont)\]|"(?-i:[A-Z])[\w .']{2,40}? ?- ?\[(?:auto|act|cont)\]"#);
    // the quote that closes it: those of the names in it come in pairs
    let closes = |line: &str| {
        let (mut deep, mut before) = (0, '"');
        for (i, c) in line.char_indices() {
            if c == '"' {
                let after = line[i + 1..].chars().next();
                if (before.is_whitespace() || "([/".contains(before)) && after.is_some_and(|n| !n.is_whitespace() && !",.;)]".contains(n)) { deep += 1; }
                else if deep == 0 { return Some(i); }
                else { deep -= 1; }
            }
            before = c;
        }
        None
    };
    let (mut out, mut rest) = (String::new(), s);
    while let Some(m) = open.find(rest) {
        let inner = &rest[m.start() + 1..];
        // the quote behind a name, with an ability right after it: "[Legion 20000] "Military Brawler, Lisei"[AUTO]..."
        let before = rest[..m.start()].rsplit('\n').next().unwrap_or("");
        if before.matches('"').count() % 2 == 1 && !before.ends_with(char::is_whitespace) {
            out.push_str(&rest[..=m.start()]);
            rest = inner;
            continue;
        }
        let line = inner.find('\n').unwrap_or(inner.len());
        let end = closes(&inner[..line])
            .or_else(|| inner.find(".\"").map(|i| i + 1))
            .or_else(|| cached(r#"" until|"\.?\s*(?:\n|$)"#).find(inner).map(|x| x.start()))
            // it is never closed: it goes on to the end of its line
            .unwrap_or(line);
        // a quote that closes, with an ability behind it
        let Some(from) = inner[..end].find('[') else {
            out.push_str(&rest[..=m.start()]);
            rest = inner;
            continue;
        };
        out.push_str(&rest[..m.start()]);
        QUOTED.with(|q| {
            let mut q = q.borrow_mut();
            out.push_str(&format!("«{}»", q.len()));
            q.push(inner[from..end].to_string());
        });
        rest = inner[end..].strip_prefix('"').unwrap_or(&inner[end..]);
    }
    out.push_str(rest);
    out
}

fn put_back(s: &str) -> String {
    cached(r"«(\d+)»").replace_all(s, |c: &regex::Captures| QUOTED.with(|q| format!("\"{}\"", q.borrow().get(c[1].parse::<usize>().unwrap_or(0)).cloned().unwrap_or_default()))).into_owned()
}

const IT: &str = r"(?:it|them|that (?:unit|card|rear-guard|vanguard)|those (?:units|cards)|the chosen (?:unit|card)s?|that called unit|those called units)";

fn parse_num(s: &str) -> Option<usize> {
    if let Ok(n) = s.trim().parse::<usize>() { return Some(n); }
    match s.trim().to_lowercase().as_str() { "sixteen" => return Some(16), "twenty" => return Some(20), "thirty" => return Some(30), _ => {} }
    const W: [&str; 16] = ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "thirteen", "fourteen", "fifteen"];
    let l = s.trim().to_lowercase();
    if l == "a" || l == "an" { return Some(1); }
    W.iter().position(|w| *w == l)
}

/// The patterns one thread works with. They take about 100 MB, so a thread that ends hands them
/// on to the next one that reads card texts.
#[derive(Default)]
struct Patterns(HashMap<String, &'static Regex>);
static SPARE: Mutex<Vec<Patterns>> = Mutex::new(Vec::new());

impl Drop for Patterns {
    fn drop(&mut self) {
        if !self.0.is_empty() { SPARE.lock().unwrap_or_else(|e| e.into_inner()).push(Patterns(std::mem::take(&mut self.0))); }
    }
}

/// The patterns are a fixed set, so each is compiled once and kept. (Cloning a
/// `Regex` instead would drop its working memory every time.)
fn cached(re: &str) -> &'static Regex {
    thread_local!(static C: RefCell<Patterns> = RefCell::new(SPARE.lock().unwrap_or_else(|e| e.into_inner()).pop().unwrap_or_default()));
    C.with(|c| {
        let mut c = c.borrow_mut();
        if let Some(r) = c.0.get(re) { return *r; }
        let r: &'static Regex = Box::leak(Box::new(Regex::new(re).unwrap()));
        c.0.insert(re.to_string(), r);
        r
    })
}

fn sub(s: &str, re: &str, to: &str) -> String { cached(re).replace_all(s, to).into_owned() }

/// "this unit gets A, and if ..., it gets B": the same unit twice, as long as no other
/// unit was named in between.
fn same_unit(s: &str) -> String {
    let mut s = s.to_string();
    for _ in 0..4 {
        let new = cached(r"(?i)(this unit (?:also )?gets [^.;:]*?\bif [^.,;:]*, (?:and )?)it (also )?gets\b").replace_all(&s, |c: &regex::Captures| {
            let other = cached(r"(?i)\b(?:choose|call|search|look|stand|that|one of|units|vanguard gets)\b").is_match(c[1].get(9..).unwrap_or(""));
            if other { c[0].to_string() } else { format!("{}this unit {}gets", &c[1], c.get(2).map_or("", |m| m.as_str())) }
        }).into_owned();
        if new == s { break; }
        s = new;
    }
    s
}

/// The cost and the kind of card in "@ride_pay:<cost>|<card>".
pub fn ride_pay(flag: &str) -> Option<(Cost, CardFilter)> {
    let (cost, card) = flag.strip_prefix("@ride_pay:")?.split_once('|')?;
    let filter = if card.is_empty() { CardFilter::default() } else { let mut p = P::new(card); let f = filter(&mut p)?.0; if !p.done() { return None; } f };
    Some((parse_cost_str(cost)?, filter))
}

/// Another way to pay for [Stride].
pub struct StrideWay {
    pub cost: Cost,
    /// the G units it is for
    pub of: CardFilter,
    /// "This cost is reduced by [Counter-Blast 1] for each ..."
    pub less: Option<Per>,
    /// also for an [Ultimate Stride]
    pub ultimate: bool,
    /// only in place of a cost that asks for no card by its name
    pub nameless: bool,
}

/// "<cost>|<G units>|<what makes it cheaper>|<u, n>"; no cost at all: "without paying the cost".
pub fn stride_way(words: &str) -> Option<StrideWay> {
    let part: Vec<&str> = words.split('|').collect();
    let &[cost, of, less, ultimate] = part.as_slice() else { return None; };
    let of = if of.is_empty() { CardFilter::default() } else { let mut p = P::new(of); let f = filter(&mut p)?.0; if !p.done() { return None; } f };
    let mut ease = Ease::default();
    if !less.is_empty() { let line = format!("{}.", less.trim_end_matches('.')); if !eased(&mut P::new(&line), &mut ease) { return None; } }
    Some(StrideWay { cost: if cost.is_empty() { Cost::default() } else { parse_cost_str(cost)? }, of, less: ease.less, ultimate: ultimate.contains('u'), nameless: ultimate.contains('n') })
}

/// Names that hold quotes themselves: ""Me in 3 Minutes", Chrono". The inner ones become ', as `low` has them.
fn nested_names(t: &str) -> String {
    // you get "All of your units with "X" in their card names get ..."
    let opens_rule = |before: &[char], after: &[char]| {
        before.ends_with(&[' ', 'g', 'e', 't', ' ']) && cached(r"^(?:All of|Your|The original|When|During|If|At the|This unit)\b").is_match(&after.iter().take(20).collect::<String>())
            || cached(r"^[A-Z][\w .']{2,40}?\s?-\s?\[(?:AUTO|ACT|CONT)\]").is_match(&after.iter().take(50).collect::<String>())
    };
    let line = |l: &str| -> Option<String> {
        if l.matches('"').count() < 4 { return None; }
        let ch: Vec<char> = l.chars().collect();
        let mut out = ch.clone();
        // for every open quote: is it an ability, or a name?
        let mut open: Vec<bool> = Vec::new();
        let mut opened_at = usize::MAX;
        for i in 0..ch.len() {
            if ch[i] != '"' { continue; }
            let before = i.checked_sub(1).map(|j| ch[j]);
            let next = ch.get(i + 1).copied();
            let starts = before.is_none_or(|b| b.is_whitespace() || "([/-:+&".contains(b) || b == '"' && opened_at == i - 1) && next.is_some_and(|n| !n.is_whitespace() && !",.)]".contains(n));
            let in_name = open.last() == Some(&false);
            if starts {
                if in_name { out[i] = '\''; }
                if open.len() > 2 { return None; }
                open.push(next == Some('[') || opens_rule(&ch[..i], &ch[i + 1..]) || in_name && *open.first()? && open.len() == 1);
                opened_at = i;
            } else {
                open.pop()?;
                if open.last() == Some(&false) { out[i] = '\''; }
            }
        }
        open.is_empty().then(|| out.into_iter().collect())
    };
    t.split('\n').map(|l| line(l).unwrap_or_else(|| l.to_string())).collect::<Vec<_>>().join("\n")
}

/// One spelling for the many ways the same thing is printed.
pub fn normalize(t: &str) -> String {
    let mut s: String = t
        .chars()
        .map(|c| match c {
            '【' | '［' => '[', '】' | '］' => ']', '：' => ':', '（' => '(', '）' => ')', '＋' => '+',
            '０'..='９' => char::from(b'0' + (c as u32 - '０' as u32) as u8),
            '－' | '−' | '‐' | '–' => '-', '“' | '”' => '"', '’' | '‘' => '\'', '\u{a0}' | '\u{3000}' | '\t' => ' ', '，' => ',', '≪' | '＜' => '<', '≫' | '＞' => '>', '。' => '.', 'Ｉ' => 'I', c => c,
        })
        .collect();
    // an ability it gets, printed without the quote that opens it
    s = sub(&s, r"\b(this unit gets|it gets) \[(AUTO|ACT|CONT)\]\(", "$1 \"[$2](");
    s = nested_names(&s);
    s = sub(&s, r"(?i)&lt;?", "<");
    s = sub(&s, r"(?i)&gt;?", ">");
    s = sub(&s, r"&laquo;|<;", "<");
    s = sub(&s, r"&raquo;|>;", ">");
    s = sub(&s, r"<<+", "<");
    s = sub(&s, r"&hearts;?|&#9829;?", "♥");
    s = sub(&s, r"(?i)\b(\d+) ?-(cards?\b)", "$1 $2");
    s = sub(&s, r"(?i)\block lock\b", "lock");
    s = sub(&s, r"(?i)\[(soul-charge \d+), (choose)\b", "[$1], $2");
    s = sub(&s, r#"(?i)\bwith"([A-Z])"#, "with \"$1");
    s = sub(&s, r"(?i)\bin it its card name", "in its card name");
    s = sub(&s, r"(?i)\b(and|if) you opponent (has|does)\b", "$1 your opponent $2");
    s = sub(&s, r"(?i)\bif your have\b", "if you have");
    s = sub(&s, r"(?i)\byou have grade (\d)", "you have a grade $1");
    s = sub(&s, r#"(?i)\bwith card name ""#, "named \"");
    s = sub(&s, r"(?i)\[(rest|stand) <", "[$1] <");
    s = sub(&s, r"(?i)\bhas zero cards\b", "has no cards");
    s = sub(&s, r"(?i)\bof your set orders\b", "set orders");
    s = sub(&s, r"(?i)(your opponent's vanguard is [^,.]*?) and they have\b", "$1 and your opponent has");
    // "it" is the unit just named, whatever the ability waited for
    s = sub(&s, r"(?i)((?:\[stand\]|call|ride|move) this (?:unit|card)(?: (?:to|on|as) [^.,<:\n]*)?), and it gets\b", "$1, and this unit gets");
    s = same_unit(&s);
    s = sub(&s, r"(?i)\[stand\] your vanguard, and it gets\b", "choose one of your vanguards, [Stand] it, and it gets");
    s = sub(&s, r"(?i)\[stand\] your vanguard([.,])", "choose one of your vanguards, [Stand] it$1");
    s = sub(&s, r"(?i)\bto your deck and shuffle it\b", "to your deck, and shuffle your deck");
    s = sub(&s, r#"(?i)\[(soul|counter)-blast (\d+)\] ("[^"\n]+")\]"#, "[$1-Blast $2 $3]");
    s = sub(&s, r#"(?i)"(boost|intercept|twin drive|triple drive) ""#, "\"$1\"");
    s = sub(&s, r"upる", "up");
    s = sub(&s, r#"(?i)\b(your hand)"\]"#, "$1]");
    s = sub(&s, r"(?i)\b(your hand)\. and\b", "$1, and");
    s = sub(&s, r#"(?i)(>|(?:named|with|an?) "[A-Z][^"\n]*")(from|in)\b"#, "$1 $2");
    s = sub(&s, r"(?i)\[(energy-blast)\]<[^<>\d]*(\d+)@?>\]", "[$1 $2]");
    s = sub(&s, r"(?i)\[(energy-blast \d+);\]", "[$1]");
    s = sub(&s, r"(?i)\[((?:soul|counter)-blast)\] (up to|one or more)\b", "[$1 $2");
    s = sub(&s, r"(?i)& ((?:soul|counter)-blast)\] (up to|one or more)\b", "& $1 $2");
    s = sub(&s, r"(?i)& \[((?:soul|counter)-blast (?:up to|one or more)\b)", "& $1");
    s = sub(&s, r"(?i)(\(VC\)|\(RC\)):(\[1/turn\])", "$1$2");
    s = sub(&s, r"(?i)(\(VC\)|\(RC\))(\[(?:counter|soul)-blast \d)", "$1:$2");
    s = sub(&s, r#"(?i)\bwith the same card name from your hand as a unit on your \(VC\)"#, "with the same card name as a unit on your (VC) from your hand");
    // "Star-vader, "Omega" Glendios": a name with a quoted word in the middle
    s = sub(&s, r#""([A-Z][^"\n]*, )"([^"\n]+)" ([A-Z][^"\n]*)""#, "\"$1'$2' $3\"");
    s = sub(&s, r">>+", ">");
    s = sub(&s, r"(?i)\bCOST\s*\[", "[COST][");
    s = sub(&s, r"(?i)\[\[COST\]", "[COST]");
    s = sub(&s, r"(?i)\[COST\]\s*\[", "[COST][");
    s = sub(&s, r"(?i)\b(counter|soul|energy)[ -](blast|charge)\s*\(?(\d+)\)?", "$1-$2 $3");
    s = sub(&s, r"(?i)\b(counter|soul|energy)[ -](blast|charge)\b", "$1-$2");
    // [Soul-Charge 1] is an instruction, not a cost
    // brackets closed too early in the official feed: "[Counter-Blast 1] & retire this unit]"
    s = sub(&s, r"(?i)\[(counter|soul|energy)-blast\](\s*\d+)", "[$1-blast$2");
    // "[discard a card from hand & [Counter-Blast 1], [Stand] this unit": a bracket is missing
    s = sub(&s, r"(?i)\[COST\]\[([^\[\]\n]+) & \[((?:counter|soul|energy)-blast \d+)\], \[stand\]", "[COST][$1 & $2], [Stand]");
    s = sub(&s, r"(?i)\[((?:counter|soul|energy)-blast \d+)\]\s*-?\s*((?:&|cards?\b|grade\b|or\b)[^\[\]]*(?:\[[^\[\]]*\][^\[\]]*)?\])", "[$1 $2");
    s = sub(&s, r"(?i)\[(counter|soul|energy)-charge\s*(\d*)\]", "$1-charge $2");
    s = sub(&s, r"(?i)\[\[((?:counter|soul)-blast \d+ cards? )", "[$1");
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
    // the many ways to say the same about [Stride]; its step is a part of the ride phase
    s = sub(&s, r"(?i)\b(?:this card is discarded from (?:your )?hand as the cost (?:for|of)|this (?:unit|card) is put into (?:the |your )?drop from (?:your )?hand for the cost of) \[stride\]", "this card is discarded from hand for the cost of [Stride]");
    s = sub(&s, r"(?i)\bduring your ride phase, (if [^.\n]+, you may \[stride\] without paying)", "$1");
    s = sub(&s, r"(?i)\bif the number of cards in your soul with the (\w+) ability is (\w+) or more, this card gets grade", "if you have $2 or more cards with the $1 ability in your soul, this card gets grade");
    s = sub(&s, r"(?i)\bif you (?:would )?\[stride\] (an? G unit [^,\n]+), (you may \[stride\] without paying the cost the next time you \[stride\])", "$2 $1");
    s = sub(&s, r"(?i)\bthe battle that (this|your|it)\b", "the battle $1");
    s = sub(&s, r"(?i)\bhave (this unit|it|that unit) get\b", "$1 gets");
    // what they do after that is theirs as well
    s = sub(&s, r#"(?i)\byour opponent ((?:puts|returns|binds) (?:that|it|them|those)\b[^.\n"]*?), (searches|shuffles|calls|draws|discards|chooses|retires|looks)\b"#, "your opponent $1, your opponent $2");
    s = sub(&s, r"(?i)\byour opponent (puts|returns|binds) (that|it|them|those)\b", "you $1 $2");
    s = sub(&s, r"(?i)\byou (put|return|bind)s (that|it|them|those)\b", "$1 $2");
    s = sub(&s, r"(?i)\bat the end of battle\b", "at the end of the battle");
    s = sub(&s, r"(?i)\bend of battle\b", "end of that battle");
    s = sub(&s, r"(?i)\bopponents'", "opponent's");
    s = sub(&s, r"(?i)\b(?:of|by) the effects? of your opponent's cards\b", "by your opponent's card effects");
    s = sub(&s, r"(?i)\bnamed\s*\n\s*([^\n]{2,60}?)\s*\n\s*", "named \"$1\" ");
    // "[AUTO] abilities" is not an ability
    for k in ["AUTO", "ACT", "CONT"] { s = sub(&s, &format!(r"(?i)\[{}\](\s*(?:(?:,? and|,? or|,|/)\s*\[?(?:auto|act|cont)\]?\s*)*(?:ability|abilities)\b)", k), &format!("{}$1", k)); }
    s = sub(&s, r"(?i)\b(the rest of )the revealed cards", "the rest");
    s = sub(&s, r"(?i)\bfrom (?:among )?(?:the|those) (?:revealed )?cards\b", "from among them");
    s = sub(&s, r"(?i)\bdiscard the rest of the cards\b", "discard the rest");
    // "cards in your soul with "X" in their card names" -> the usual order of words
    s = sub(&s, r#"(?i)\b(cards?) in (your opponent's|your) (soul|drop|bind|damage|hand|order zone|g zone|memory)( with (?:different )?"[^"]+"(?:,? or "[^"]+")* in (?:its|their)(?: different)? card names?)"#, "$1$4 in $2 $3");
    s = sub(&s, r"(?i)\bthe attack it boosted hits\b", "the attack this unit boosted hits");
    s = sub(&s, r"(?i)\bnot (?:put|been put)\b", "not put");
    s = sub(&s, r"(?i)\breveal (it|them) to your opponent\b", "reveal $1");
    s = sub(&s, r"[《«]([A-Za-z][^》»\n]*)[》»]", "<$1>");
    s = sub(&s, r"(?i)\b(revealed an? \w+|persona rode this turn),? or have an?\b", "$1, or you have a");
    s = sub(&s, r"(?i)\bis an? unit with\b", "is a card with");
    // names that hold quotes themselves: "Demon Stealth Dragon, Shiranui "Oboro""
    s = sub(&s, r#""([A-Z][^"\n]*?)"([A-Z][^"\n]*)"""#, "\"$1'$2'\"");
    s = sub(&s, r#"""([A-Z][^"\n]*)" ([A-Z][^"\n]*)""#, "\"'$1' $2\"");
    s = sub(&s, r#"""(\w[^"\n]*)"""#, "\"$1\"");
    s = sub(&s, r#"(?i)(\[(?:legion \d+|d-legion)\]\s*"[^"\n]+")\s*\["#, "$1\n[");
    s = sub(&s, r#""([A-Z][^"\n]*? )"([^"\n]+)"(, [A-Z][^"\n]*)""#, "\"$1'$2'$3\"");
    s = sub(&s, r"(?i)\bvaunguard\b", "vanguard");
    s = sub(&s, r#"(?i), you may pay ("[^"]+") for this ability's cost\."#, ", this cost may be paid with $1.");
    s = sub(&s, r"(?i)\bin ithe\b", "in the");
    s = sub(&s, r"(?i)\bduring you turn\b", "during your turn");
    s = sub(&s, r"〈([A-Za-z][^〉\n]*)〉", "<$1>");
    s = sub(&s, r#""(\w+) in its card name"([, ])"#, "\"$1\" in its card name$2");
    s = sub(&s, r"(?i)\ban opponent's\b", "your opponent's");
    s = sub(&s, r"(?i)\bwhen (?:it is )?(retired|discarded) from\b", "when this card is $1 from");
    s = sub(&s, r"(?i)\bcards? in total from\b", "cards from");
    s = sub(&s, r"(?i)\b(counter|soul|energy|cunter)-?blast\]?(\d)", "$1-Blast $2");
    s = sub(&s, r"(?i)\bblast\](\d+)\]?", "Blast $1]");
    s = sub(&s, r"(?i)\buntil end of ((?:(?:that|the|this) )?(?:turn|battle))!", "until end of $1.");
    s = sub(&s, r"(?i)\bgrade (?:lower|smaller) than\b", "grade less than");
    s = sub(&s, r"(?i)\bin your (\w+) and (\w+) in total\b", "in your $1 and $2");
    s = sub(&s, r"(?i)\btrigger cards?\b", "trigger unit");
    // the keyword on a line of its own is read with the card's rules
    s = sub(&s, r"(?i)\s*(?:^|\n)\s*\[glitter\]\s*(?:\([^)]*\))?\s*$", "");
    s = sub(&s, r"(?i)\b(your|their) attacked units\b", "$1 units being attacked");
    s = sub(&s, r"(?i)\byour opponent's attacking units\b", "your opponent's units that is attacking");
    // "[Counter-Blast 1 &[Soul-Blast 1], draw": the feed forgets a bracket
    s = sub(&s, r"(?i)\[((?:counter|soul|energy)-blast \d+)\s*&\s*\[((?:counter|soul|energy)-blast \d+)\](\s*,)", "[$1 & $2]$3");
    s = sub(&s, r"(?i)\]\[(?:([a-z ]+ \d+)) & \[", "][$1 & [");
    // "a card from your G zone with the same card name as this unit" -> card first, then where from
    s = sub(&s, r#"(?i)\b(cards?) (from your (?:g zone|hand|drop|bind|soul|damage|ride deck|order zone)) (with (?:the same card names?(?: as this (?:unit|card))?|"[^"]+" in (?:its|their)(?: different)? card names?))"#, "$1 $3 $2");
    s = misprints(&mend_brackets(&s));
    // reminder text; circles such as (RC) stay, and so does what stands in brackets in a card's name:
    // "Dekka-kun in a Tent (Lower Body)", "P5 Protagonist (Joker): Take Your Heart", "(Brave Knights)"
    s = sub(&s, r#""((?:[A-Z0-9'][^"\[\]().\n]*)?)\(([A-Z0-9][\w'-]*(?: [A-Z0-9][\w'-]*)*)\)((?:[^"\[\]()\n]*[^"\[\]()\n ,.])?)""#, "\"$1⦅$2⦆$3\"");
    // no mere reminder: "... become 13000. (Including heart cards)"
    s = sub(&s, r"(?i)\b(becomes? [\d,]+)\.? \((including heart cards)\)", "$1 $2.");
    s = tidy(&strip_reminders(&s).replace('⦅', "(").replace('⦆', ")"));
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
                    const PLACE: &str = r"(?:vc|rc|gc|soul|drop|hand|bind|damage|crest|deck|ride deck|(?:g|order|trigger|gauge) zone)";
                    if cached(&format!(r"^{PLACE}(?:\s*/\s*{PLACE})*$")).is_match(&inner) {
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

#[cfg(test)]
thread_local! { pub static READ: std::cell::RefCell<Vec<(String, String)>> = Default::default(); }

#[cfg(test)]
thread_local! { static FAR: std::cell::RefCell<std::collections::HashMap<usize, usize>> = Default::default(); }

/// Test help: the unread text with ⟪ at the furthest point any reading got to.
fn stuck_at(s: &str) -> String {
    #[cfg(test)]
    {
        let (a, e) = (s.as_ptr() as usize, s.as_ptr() as usize + s.len());
        let k = FAR.with(|f| f.borrow().get(&e).copied().unwrap_or(0)).saturating_sub(a);
        if k > 0 && k <= s.len() && s.is_char_boundary(k) { return format!("{}⟪{}", &s[..k], &s[k..]); }
    }
    s.to_string()
}

impl<'a> P<'a> {
    fn new(s: &'a str) -> Self { P { s: s.trim() } }
    /// match at the current position and move past it
    fn m(&mut self, re: &str) -> Option<Vec<String>> {
        let r = cached(&format!("(?i)^(?:{})", re));
        let c = r.captures(self.s)?;
        let v = (0..c.len()).map(|i| c.get(i).map(|x| x.as_str().to_string()).unwrap_or_default()).collect();
        self.s = &self.s[c.get(0).unwrap().end()..];
        #[cfg(test)]
        FAR.with(|f| { let e = self.s.as_ptr() as usize + self.s.len(); let mut f = f.borrow_mut(); let at = f.entry(e).or_insert(0); *at = (*at).max(self.s.as_ptr() as usize); });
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
/// "<Dragon> in its race"
fn raced(s: &str) -> Vec<String> { grouped(s).into_iter().map(|g| format!("~{g}")).collect() }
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
    let (mut f, mut h) = r?;
    // "Friends" is a state, not a card; one of them is a "Friend"
    if f.names == ["friends"] || f.names == ["friend"] { f.names.clear(); f.states.push("friends".into()); h = Head::Unit; }
    // "a vanguard with "X" in its card name or only <Clan> for its clan"
    if let Some(c) = p.m(r" or (?:with )?only (<[^<>]+>) for (?:its|their) clans?\b") {
        let other = CardFilter { name_has: vec![], names: vec![], groups: grouped(&c[1]), ..f.clone() };
        return Some((CardFilter { any_of: vec![f, other], ..Default::default() }, h));
    }
    // "a card with "X" in its name or an order card without ...": either kind
    let save = p.s;
    if p.is(r",? or (?:up to )?(?:an? |one )?") {
        if let Some((f2, h2)) = filter_inner(p) {
            let loose = |h: Head| matches!(h, Head::Card | Head::Unit);
            if h == h2 || (loose(h) && loose(h2)) {
                let d = f.distinct.or(f2.distinct);
                return Some((CardFilter { any_of: vec![CardFilter { distinct: None, ..f }, CardFilter { distinct: None, ..f2 }], distinct: d, ..Default::default() }, if h == h2 { h } else { Head::Card }));
            }
        }
        p.s = save;
    }
    Some((f, h))
}

fn filter_inner(p: &mut P) -> Option<(CardFilter, Head)> {
    let mut f = CardFilter::default();
    // where the last <Clan> or "grade N" ended, for "a <Clan> from" and "a grade 3 with"
    let mut end = p.s;
    let all = p.s;
    loop {
        if p.is(r"non-token\s+") { f.token = Some(false); continue; }
        if p.is(r"original\s+") { continue; }
        if let Some(c) = p.m(r"non-grade (\d+)\s+") { f.not_grade = c[1].parse().ok(); continue; }
        if p.is(r"non-sentinel\s+") { f.not_sentinel = true; continue; }
        if let Some(c) = p.m(&format!(r"non-{}\s*", GROUPS)) { f.not_groups = grouped(&c[1]); end = p.s; continue; }
        if p.is(r"(?:an)?other\s+") { f.other = true; continue; }
        if p.is(r"face[- ]?up\s+") { f.face_up = Some(true); continue; }
        if p.is(r"face[- ]?down\s+") { f.face_up = Some(false); continue; }
        if p.is(r"(?:\[rest\]|rested)\s+") { f.rest = Some(true); continue; }
        if p.is(r"(?:\[stand\]|standing)\s+") { f.rest = Some(false); continue; }
        if let Some(c) = p.m(r"(charging|hollowed|engorged|blazing|dominated|successful)\s+") { f.states.push(c[1].to_lowercase()); continue; }
        if let Some(c) = p.m(r"power (\d+)(?: or (less|greater|more))?\s+") {
            let n = c[1].parse().ok()?;
            if !c[2].eq_ignore_ascii_case("less") { f.power_min = Some(n); }
            if c[2].is_empty() || c[2].eq_ignore_ascii_case("less") { f.power_max = Some(n); }
            continue;
        }
        if p.is(r"attacking\s+") { f.attacking = true; continue; }
        if p.is(r"front row\s+") { f.front = Some(true); continue; }
        if p.is(r"back row\s+") { f.front = Some(false); continue; }
        if let Some(c) = p.m(r"grade (\d+) or (greater|higher|more|less|lower)(?:\s+|\b)") { grade_words(&mut f, &c[1], &c[2]); end = &all[all.len() - p.s.len() - usize::from(all[..all.len() - p.s.len()].ends_with(" "))..]; continue; }
        if let Some(c) = p.m(r"grade (\d+)(?:\s+|\b)") { grade_words(&mut f, &c[1], ""); end = &all[all.len() - p.s.len() - usize::from(all[..all.len() - p.s.len()].ends_with(" "))..]; continue; }
        if f.groups.is_empty() {
            if let Some(c) = p.m(GROUPS) { f.groups = grouped(&c[1]); end = p.s; p.is(r"\s+"); continue; }
        } else if f.any_of.is_empty() {
            // "<Kagero> <Flame Dragon>": both
            if let Some(c) = p.m(GROUPS) { f.any_of = vec![CardFilter { groups: grouped(&c[1]), ..Default::default() }]; end = p.s; p.is(r"\s+"); continue; }
        }
        break;
    }
    let head = if let Some(c) = p.m(r"(?-i:([A-Z][\w'’]+(?: [A-Z][\w'’]+)*)) tokens?\b") { f.names = vec![c[1].to_lowercase()]; f.token = Some(true); Head::Unit }
    else if p.is(r"plant tokens?\b") { f.names = vec!["plant".into()]; f.token = Some(true); Head::Unit }
    else if p.is(r"token units?\b|tokens?\b") { f.token = Some(true); Head::Unit }
    else if let Some(c) = p.m(r"(?-i:(Arms|Strategy|Arena|Blue Storm Armada|Calamity|Meteorite|Sound System|Gran Magick|Magick|Queen's Order|Smithy|Lunarite|Horohoro|World|Music|Event|Magazine|Fox Arts?|Crimson Moon|Research|Prison|Gem|Song|Base|Persona Gauge|Tiding|Sound System|Product|Cannonball|Codex|Cursed Play|Ultimate Skill|Grimoire|Secret Art|Weapon|Rune|Album|Costume|Meteorite|Ice Pillar|Trinket|Relic|Blessing|Pinching Attack|Hitting Attack|Throwing Attack))(?: set orders?| orders?| cards?| music)\b") {
        f.types = vec![c[1].to_lowercase().trim_end_matches("arts").to_string()];
        if c[1] == "Fox Arts" { f.types = vec!["fox art".into()]; }
        if c[1] == "Arms" { f.types = vec!["arms".into()]; }
        Head::Card
    }
    else if let Some(c) = p.m(r"(?-i:(Queen's Order|Strategy|Gran Magick|Magick|Smithy|Grimoires?|Music|Prison|Arms|Songs?|Fox Arts?|Products?|Research|Bases?|Arenas?|Sound Systems?|Meteorites?|Tidings?|Blue Storm Armadas?))\b") { f.types = vec![match c[1].as_ref() { "Fox Arts" | "Fox Art" => "fox art".into(), w => w.to_lowercase().trim_end_matches('s').to_string() }]; if c[1] == *"Arms" { f.types = vec!["arms".into()]; } Head::Card }
    else if let Some(c) = p.m(r"\[?(critical|draw|heal|stand|front|over)\]? triggers?(?: units?)?\b") {
        f.kind = Some(Kind::TriggerUnit);
        f.trigger = Some(match c[1].to_lowercase().as_str() {
            "critical" => TriggerType::Crit, "draw" => TriggerType::Draw, "heal" => TriggerType::Heal,
            "stand" => TriggerType::Stand, "front" => TriggerType::Front, _ => TriggerType::Over,
        });
        Head::Card
    } else if let Some(c) = p.m(r"\[(critical|draw|heal|front|over)\]") {
        f.kind = Some(Kind::TriggerUnit);
        f.trigger = Some(match c[1].to_lowercase().as_str() { "critical" => TriggerType::Crit, "draw" => TriggerType::Draw, "heal" => TriggerType::Heal, "front" => TriggerType::Front, _ => TriggerType::Over });
        Head::Card
    } else if p.is(r"\[glitter\](?: units?\b| cards?\b)?") { f.glitter = true; Head::Unit
    } else if p.is(r"trigger units?\b") { f.kind = Some(Kind::TriggerUnit); Head::Unit }
    else if p.is(r"normal unit rear-guards?\b") { f.kind = Some(Kind::NormalUnit); Head::Rear }
    else if p.is(r"normal units?\b") { f.kind = Some(Kind::NormalUnit); Head::Unit }
    else if p.is(r"unit cards?\b") { f.kind = Some(Kind::Unit); Head::Card }
    else if p.is(r"g[- ]units?\b") { f.kind = Some(Kind::GUnit); Head::Card }
    else if p.is(r"rear-guards?\b") { Head::Rear }
    else if p.is(r"vanguards? or rear-guards?\b") { Head::Unit }
    else if p.is(r"vanguards?\b") { Head::Van }
    else if p.is(r"guardians?\b") { Head::Guard }
    else if p.is(r"units?\b") { Head::Unit }
    else if p.is(r"normal orders?(?: cards?)?\b") { f.kind = Some(Kind::NormalOrder); Head::Card }
    else if p.is(r"blitz orders?(?: cards?)?\b") { f.kind = Some(Kind::BlitzOrder); Head::Card }
    else if p.is(r"set orders?(?: cards?)?\b") { f.kind = Some(Kind::SetOrder); Head::Card }
    else if p.is(r"orders?(?: cards?)?\b") { f.kind = Some(Kind::Order); Head::Card }
    else if p.is(r"sentinels?\b") { f.kind = Some(Kind::Sentinel); Head::Card }
    else if p.is(r"cards?\b") { Head::Card }
    else if let Some(c) = p.m(NAMES) { f.names = quoted(&c[1]); if p.is(r"\s+rear-guards?\b") { Head::Rear } else if p.is(r"\s+vanguards?\b") { Head::Van } else { p.is(r"\s+(?:units?|cards?)\b"); Head::Card } }
    else if p.is(r"\[?g[- ]guardians?\]?(?: cards?| units?)?") { f.kind = Some(Kind::GGuardian); Head::Card }
    else if !f.groups.is_empty() || !f.not_groups.is_empty() { p.s = end; Head::Unit }
    else if (f.grade_min.is_some() || f.grade_max.is_some()) && cached(r"(?i)^(?:with|and|from|in|other|or|placed|rides|was|is)\b|^$|^[,.]").is_match(p.s) { p.s = end; Head::Card }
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
        if p.is(r"\s+with the same card name as (?:your vanguard|a (?:unit|card) on your \(VC\)|any of your vanguards)") { f.same_name_as_vg = true; continue; }
        if f.name_has.is_empty() {
            if let Some(c) = p.m(&format!(r"\s+with {} in (?:its|their) different card names? from this (?:unit|card)", NAMES)) { f.name_has = quoted(&c[1]); f.other_name = true; continue; }
        }
        if p.is(r"\s+with the same card name as another of your units\b") { f.twin_name = true; continue; }
        if let Some(k) = p.m(r"\s+(?:that (?:was|were) )?placed(?: by (your cards?(?:'s?)?|a cards?(?:'s?)?|an?) ?(?:abilit(?:y|ies)|effects?)?)? this turn\b") { f.placed = Some(if k[1].is_empty() { 0 } else { 1 }); continue; }
        if p.is(r"\s+(?:that (?:is|are) )?armed with (?:an? )?") { let (g, _) = filter(p)?; f.armed = Some(Box::new(g)); continue; }
        if let Some(c) = p.m(&format!(r"\s+with (?:{} or more )?(equip|divine) gauges?\b", NUM)) { f.under = Some((if c[2].eq_ignore_ascii_case("equip") { "gauge" } else { "divine" }.into(), parse_num(&c[1]).unwrap_or(1))); continue; }
        if p.is(r"\s+with (?:a )?different card names? (?:from|as) this (?:unit|card)\b") { f.other_name = true; continue; }
        if p.is(r"\s+(?:with|and|of) (?:a )?grade (?:less than or equal to|equal to or less than) your vanguard(?:'s(?: grade)?)?") { f.grade_le_vg = true; continue; }
        if p.is(r"\s+(?:with|and|of) (?:a )?grade (?:greater than or equal to|equal to or greater than) your vanguard(?:'s(?: grade)?)?") { f.grade_ge_vg = true; continue; }
        if let Some(c) = p.m(&format!(r"\s+with {} in (?:its|their) races?", GROUPS)) { f.groups = raced(&c[1]); continue; }
        if let Some(c) = p.m(&format!(r"\s+(?:not named|other than(?: an?| cards? named| units? named| a card named| a unit named)?) {}", NAMES)) { f.not_names = quoted(&c[1]); continue; }
        if p.is(r"\s+other than (?:a )?sentinels?\b") { f.not_sentinel = true; continue; }
        if p.is(r"\s+with the same (?:card )?names? as (?:that|the chosen|the revealed|the retired|the discarded) (?:card|unit)\b") { f.same_name_as_chosen = true; continue; }
        if p.is(r"\s+with the same grade as (?:that|the chosen|the revealed|the retired|the discarded) (?:card|unit)\b") { f.same_grade_as_chosen = true; continue; }
        { let at = p.s; if p.is(r"\s+with the same grade as ") { if let Some(w) = which(p) { f.like = Some((w, Like::Grade)); continue; } p.s = at; } }
        if let Some(c) = p.m(r"\s+with critical ?(\d) or (?:greater|more)\b") { f.critical_min = Some(c[1].parse().ok()?); continue; }
        if f.not_groups.is_empty() { let here = p.s; if let Some(c) = p.m(&format!(r"\s+other than {}", GROUPS)) {
            // "<Heal Trigger> and <Over Trigger>" are no groups, and two of them are not one
            if c[1].to_lowercase().contains("trigger>") || cached(r"^\s+and <").is_match(p.s) { p.s = here; break; }
            f.not_groups = grouped(&c[1]); continue;
        } }
        if p.is(r"\s+and \[divine skill\]") { f.words.push("divine skill".into()); continue; }
        if p.is(r"\s+with only one clan\b") { f.one_clan = true; continue; }
        if p.is(r"\s+in (?:your|the) middle column\b") { f.middle_column = true; continue; }
        if let Some(c) = p.m(r"\s+and grade (\d+)(?: or (greater|less))?\b") { grade_words(&mut f, &c[1], &c[2]); continue; }
        if let Some(c) = p.m(&format!(r"\s+with only {} for its clan", GROUPS)) { f.groups = grouped(&c[1]); continue; }
        // "with grade 1 or 3" is read as a whole further down
        { let at = p.s; if let Some(c) = p.m(r"\s+(?:with|of) grade (\d+)(?: or (greater|less))?\b") { if !cached(r"(?i)^ or (?:grade )?\d\b").is_match(p.s) { grade_words(&mut f, &c[1], &c[2]); continue; } p.s = at; } }
        if p.is(r"\s+in the same column as this (?:unit|card)\b") { f.same_column = true; continue; }
        if p.is(r"\s+in another column\b") { f.other_column = true; continue; }
        if p.is(r"\s+that (?:was|were) in the ride deck\b") { f.from_ride = true; continue; }
        if p.is(r"\s+that this unit boosted\b") { f.boosted_by_me = true; continue; }
        if let Some(c) = p.m(r"\s+with the \[(dangerous skill)\](?: ability)?") { f.words.push(c[1].to_lowercase()); continue; }
        if !f.name_has.is_empty() && f.groups.is_empty() {
            if let Some(c) = p.m(r"\s+and only <([^<>]+)> for (?:its|their) clans?\b") { f.groups = vec![c[1].trim().to_lowercase()]; f.one_clan = true; continue; }
        }
        if p.is(r"\s+with the same card names? as any of your units\b") {
            f.name_in = Some(Zone::Field);
            if f.name_has.is_empty() { if let Some(c) = p.m(&format!(r"\s+and {} in (?:its|their) card names?", NAMES)) { f.name_has = quoted(&c[1]); } }
            continue;
        }
        if p.is(r"\s+in your opponent's front row and back row\b") { continue; }
        if p.is(r"\s+in (?:your|the|their) front row\b") { f.front = Some(true); continue; }
        if p.is(r"\s+in (?:your|the|their|your opponent's) back row\b") { f.front = Some(false); continue; }
        if p.is(r"\s+(?:that (?:is|are) )?being attacked\b") { f.attacked = true; continue; }
        if p.is(r"\s+that (?:is|are) attacking\b") { f.attacking = true; continue; }
        if p.is(r"\s+with originaldress\b") { f.under = Some(("dress".into(), 1)); continue; }
        if p.is(r"\s+other than this (?:unit|card)\b") { f.other = true; continue; }
        if p.is(r"\s+other than (?:that|those|the chosen|the called)(?: called| chosen| unlocked)? (?:units?|cards?)\b") { f.not_chosen = true; continue; }
        if p.is(r"\s+with (?:the )?different card names? from each other\b|\s+with different card names\b(?: from (?:each other|one another))?") { f.distinct = Some(Distinct::Names); continue; }
        if f.name_has.is_empty() {
            if let Some(c) = p.m(&format!(r"\s+with {} in (?:their|its) different card names?\b", NAMES)) { f.name_has = quoted(&c[1]); f.distinct = Some(Distinct::Names); continue; }
        }
        if let Some(c) = p.m(r"\s+(?:with|and|and with) different (card names?|grades)\b") { if !p.s.starts_with(" from") || cached(r"(?i)^ from (?:among|your|their|each)\b").is_match(p.s) { p.is(r" from (?:each other|one another)\b"); f.distinct = Some(if c[1].to_lowercase().starts_with('g') { Distinct::Grades } else { Distinct::Names }); continue; } return None; }
        if p.is(r"\s+with different grades\b") { f.distinct = Some(Distinct::Grades); continue; }
        if !cached(r"(?i)^\s+with the same card names? as (?:an?|any|one|the|that|this|your)\b").is_match(p.s) && p.is(r"\s+with the same card names?(?: as each other)?\b") && !p.s.trim_start().starts_with("as ") { f.distinct = Some(Distinct::SameName); continue; }
        if p.is(r"\s+with the same grade\b") && !p.s.trim_start().starts_with("as ") { f.distinct = Some(Distinct::SameGrade); continue; }
        if p.is(r"\s+without (?:the )?\[?regalis piece\]?\b\]?") { f.not_words.push("regalis piece".into()); continue; }
        if p.is(r"\s+without \[?sentinel\]?") { f.not_sentinel = true; continue; }
        if let Some(c) = p.m(r"\s+with(?:out)? the (?:\[|<)?(homare|shinken hissatsu|retry|unmoor|sentinel|brave|oracle|glitter|melody|magia|charge|hollow|harmony|unite|thunderstrike|overdress|xoverdress|powerful|boost|friend|darkness|time leap|engorge|success|rescue|wave|shadowstitch|dark device|resonance|afterimage|revelation|ritual|blaze|bloom|burst|rush|divine skill|dressup|overcharge|shadow dive|dominate|limit-break 4)(?:\]|>)? ability") {
            let w = c[1].to_lowercase();
            if c[0].to_lowercase().contains("without") { f.not_words.push(w) } else { f.words.push(w) }
            continue;
        }
        if let Some(c) = p.m(r"\s+with(out)? \[(glitter|melody|overdress|xoverdress)\]") { if c[1].is_empty() { f.words.push(c[2].to_lowercase()) } else { f.not_words.push(c[2].to_lowercase()) } continue; }
        if let Some(c) = p.m(r"\s+(?:that (?:is|are) )?in (?:the |a )?\[?(rest|stand|overdress|xoverdress|unisondress|malwyrm|legion|harmony|sweetlink)\]?(?: state)?\b\]?") {
            match c[1].to_lowercase().as_str() { "rest" => f.rest = Some(true), "stand" => f.rest = Some(false), "legion" => f.in_legion = true, s => f.states.push(s.into()) }
            continue;
        }
        if let Some(c) = p.m(r"\s+with (?:a )?different card names? (?:from|as|than) (?:any |the )?(?:unit |other )?(?:cards?|units?) (?:in|on) your (hand|drop|soul|damage|bind|order zone|ride deck|\(VC\)|\(RC\)|\(VC/RC\))") { f.name_not_in = zone_word(&c[1]); continue; }
        if let Some(c) = p.m(r"\s+with (?:a )?different card (names?) (?:from|as|than) (?:each of |all of )?your (units|rear-guards)\b") {
            f.name_not_in = Some(if c[2].eq_ignore_ascii_case("units") { Zone::Field } else { Zone::RC });
            if c[1].eq_ignore_ascii_case("names") { f.distinct = Some(Distinct::Names); }
            continue;
        }
        if p.is(r"\s+with (?:a )?different card names? (?:from|as|than) (?:each of )?your vanguards?\b") { f.name_not_in = Some(Zone::VC); continue; }
        if let Some(c) = p.m(r"\s+with the same (?:card )?names? as (?:an?|any|one of the) (?:unit |other )?(?:cards?|units?) (?:in|on) your (hand|drop|soul|damage|bind|order zone|ride deck|\(VC\)|\(RC\)|\(VC/RC\))") { f.name_in = zone_word(&c[1]); continue; }
        if let Some(c) = p.m(r"\s+with only <([^<>]+)> for (?:its|their) clans?\b") { f.groups.push(c[1].trim().to_lowercase()); f.one_clan = true; continue; }
        if let Some(c) = p.m(&format!(r"\s+without {} in (?:its|their) card names?\b", NAMES)) { f.not_has.extend(quoted(&c[1])); continue; }
        if let Some(c) = p.m(&format!(r"\s+with {} or more originaldress\b", NUM)) { f.under = Some(("dress".into(), parse_num(&c[1])?)); continue; }
        if let Some(c) = p.m(r"\s+with (?:an? )?((?-i:[A-Z]\w+)|force|accel|protect) markers?\b") { if c[1].eq_ignore_ascii_case("cradle") { f.states.push("cradle".into()); } else { f.marker = Some(c[1].to_lowercase()); } continue; }
        if p.is(r"\s+with \[?persona ride\]?") { f.persona = true; continue; }
        if p.is(r"\s+with \[?limit-break 4\]?") { f.words.push("limit-break 4".into()); continue; }
        if p.is(r#"\s+with "\[Heal\] Heal""#) { f.trigger = Some(TriggerType::Heal); continue; }
        if p.is(r"\s+(?:that (?:is|are) |in |at )\[rest\]") { f.rest = Some(true); continue; }
        if p.is(r"\s+(?:that (?:is|are) |in |at )\[stand\]") { f.rest = Some(false); continue; }
        if let Some(c) = p.m(r"\s+with original power ([\d,]+) or (less|greater|more)\b") {
            let n = c[1].replace(',', "").parse().ok()?;
            if c[2].eq_ignore_ascii_case("less") { f.printed_max = Some(n) } else { f.printed_min = Some(n) }
            continue;
        }
        if let Some(c) = p.m(r"\s+(?:with|whose) power (?:is )?([\d,]+) or (less|greater|more)") {
            let n = c[1].replace(',', "").parse().ok()?;
            if c[2].eq_ignore_ascii_case("less") { f.power_max = Some(n) } else { f.power_min = Some(n) }
            continue;
        }
        if p.is(r"\s+(?:that (?:is|are) )?in (?:the same|that) column(?: as (?:that|those|it|the chosen|the called|each other)(?: units?| rear-guards?| cards?)?)?\b") { f.column_of_chosen = true; continue; }
        if p.is(r"\s+in (?:your |the )?back row center(?: \(RC\))?") { f.circle = Some("BC".into()); continue; }
        if let Some(c) = p.m(r"\s+(?:that (?:is|are) )?on (?:a|an|your|their) \((?:RC|VC|VC/RC)\) with(out)? (?:an?|any) (?-i:([A-Z][\w]+(?: [A-Z]\w+)*)) markers?\b") {
            if c[1].is_empty() { f.marker = Some(c[2].to_lowercase()) } else { f.no_marker = Some(c[2].to_lowercase()) }
            continue;
        }
        if let Some(c) = p.m(r"\s+with (?:a )?(?:grade (?:greater|higher) by one than|grade one (?:greater|higher) than|a grade \+(\d) (?:of|than)) (?:that|the chosen|the bound|the retired) (?:card|unit)(?:'s grade)?") { f.grade_plus_of_chosen = Some(c[1].parse().unwrap_or(1)); continue; }
        if let Some(c) = p.m(r"\s+(?:with|of) (?:an )?(odd|even) grades?\b") { f.odd_grade = Some(c[1].eq_ignore_ascii_case("odd")); continue; }
        if f.name_has.is_empty() && f.groups.is_empty() {
            if let Some(c) = p.m(&format!(r"\s+(?:with|and|of) {}", GROUPS)) { f.groups = grouped(&c[1]); continue; }
        }
        if rare_tail(p, &mut f) { continue; }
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
        "locked" => Zone::Locked, "gauge" => Zone::Gauge, "memory" => Zone::Memory, "prison" => Zone::Prison, "trigger" | "trigger zone" => Zone::Trigger,
        "(vc)" => Zone::VC, "(rc)" => Zone::RC, "(vc/rc)" => Zone::Field, "(gc)" => Zone::GC, "crest" => Zone::Crest, _ => return None,
    })
}
const ZC: &str = r"(hand|drop|soul|damage|bind|g zone|order zone|ride deck|gauge|memory|prison|\((?:VC|RC|VC/RC)\))";
const ZW: &str = r"(hand|drop|soul|damage|bind|g zone|order zone|ride deck|gauge|memory|prison)";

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
    let r = longest(p, |p| longest(p, |p| longest(p, rare_conds, |p| longest(p, odd_ends, own::cond)), |p| longest(p, persona::cond, odd::cond)), |p| longest(p, |p| longest(p, |p| longest(p, |p| cond_inner(p), more_conds), turn_conds), odd_conds));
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
    if p.is(r"your and your opponent's vanguards? have the same grade\b|your vanguard's grade is the same as your opponent's(?: vanguard(?:'s grade)?)?") { return Some(Cond::VgGrade(Versus::Same)); }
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
    // "your grade 3 or greater vanguard is a <Valkyrie>"
    if p.is(r"(?:your opponent's|your) ") {
        let who = whose(&start[..start.len() - p.s.len()]);
        if let Some((f, Head::Van)) = filter(p) {
            if f.any_of.is_empty() && p.is(r" is (?:an? )?(?:card )?") {
                if let Some((b, _)) = { let t = if p.s.starts_with("with ") { format!("card {}", p.s) } else { p.s.to_string() }; let mut q = P { s: &t }; filter(&mut q).map(|x| { p.s = &p.s[p.s.len() - q.s.len()..]; x }) } {
                    let f = CardFilter { any_of: vec![b], ..f };
                    if cached(r"^\s*(?:,|$| and| or)").is_match(p.s) { return Some(count(who, Zone::VC, f, Cmp::Ge, 1)); }
                }
            }
        }
        undo!();
    }
    if p.is(r"you do not have ") {
        let other = p.is(r"another (?:of your )?");
        if !other { p.is(r"(?:any|an?) "); }
        let (mut f, h) = filter(p)?;
        f.other = f.other || other;
        // "a unit named X or a unit named Y"
        if p.is(r" or (?:an? )?") { let (b, _) = filter(p)?; f = CardFilter { any_of: vec![f, b], ..Default::default() }; }
        if let Some(c) = p.m(r"\s+on your (\((?:VC|RC|VC/RC)\))") { return Some(count(Side::Me, zone_word(&c[1])?, f, Cmp::Eq, 0)); }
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
            None if h == Head::Card && f.names.is_empty() && f.front.is_none() && !f.middle_column => return None,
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
    if let Some(c) = p.m(r"this (?:unit|card) is (?:on )?(?:your |an? )?(\((?:VC|RC|GC|VC/RC)\))(?: or (?:on )?(?:your )?(\((?:VC|RC|GC)\)))?") {
        let mut on = vec![zone_word(&c[1])?];
        if !c[2].is_empty() { on.push(zone_word(&c[2])?); }
        return Some(Cond::SelfOn(on));
    }
    if p.is(r"this unit is in the (?:front row)\b") { return Some(Cond::SelfMatches(CardFilter { front: Some(true), ..Default::default() })); }
    if p.is(r"this unit is in the (?:back row)\b") { return Some(Cond::SelfMatches(CardFilter { front: Some(false), ..Default::default() })); }
    if p.is(r"this unit is \[?rest(?:ed)?\]?") { return Some(Cond::SelfMatches(CardFilter { rest: Some(true), ..Default::default() })); }
    if p.is(r"this unit is \[?stand(?:ing)?\]?") { return Some(Cond::SelfMatches(CardFilter { rest: Some(false), ..Default::default() })); }
    if p.is(r"you persona rode (?:this|that) turn\b") { return Some(Cond::PersonaRode); }
    if p.is(r"you did not ride (?:this|that) turn\b") { return Some(Cond::Rode(false)); }
    if p.is(r"you rode (?:this|that) turn\b") { return Some(Cond::Rode(true)); }
    if p.is(r"you \[?(?:strode|stride)\]? (?:this|that) turn\b") { return Some(Cond::Strode); }
    if p.is(r"you (?:have )?played an order (?:card )?(?:this|that) turn\b") { return Some(Cond::PlayedOrder(true)); }
    if let Some(c) = p.m(r"it is (not )?(?:your |the |during )*(battle|main|ride) phase\b") { return Some(Cond::Phase(match c[2].to_lowercase().as_str() { "battle" => "battle", "main" => "main", _ => "ride" }, c[1].is_empty())); }
    if p.is(r"an order was not played (?:this|that) turn\b") { return Some(Cond::PlayedOrder(false)); }
    if let Some(c) = p.m(&format!(r"your {} does not have ", ZW)) {
        p.is(r"(?:an?|any) ");
        let (f, _) = filter(p)?;
        return Some(count(Side::Me, zone_word(&c[1])?, f, Cmp::Eq, 0));
    }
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
    // "A, B, and C": the whole row, or only the first
    let (at, mut row, mut whole) = (p.s, vec![], false);
    while !whole && p.is(r",\s+(?:if )?") {
        whole = p.is(r"and (?:if )?");
        match cond(p) {
            // (it is two conditions in one, with the "and" between them)
            Some(c @ Cond::AttackerCrit { own: true, .. }) => { row.push(c); v.append(&mut row); return Some(v); }
            Some(c) => row.push(c),
            None => { row.clear(); break; }
        }
    }
    if whole && row.len() > 1 { v.extend(row); } else { p.s = at; }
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
    match c { Cond::Count { filter, .. } if filter.like.is_some() || filter.column_of_chosen || filter.grade_by.as_ref().is_some_and(|g| g.1.of_env()) => true, Cond::MovedFrom { .. } | Cond::DidCards { .. } | Cond::Picked(_) => true, Cond::Num { per, .. } => per.of_env(), Cond::Nums { a, b, .. } => a.of_env() || b.of_env(), Cond::Not(c) => needs_env(c), Cond::Did(_) | Cond::DidVerb(..) => true, Cond::Any(v) | Cond::All(v) => v.iter().any(needs_env), _ => false }
}

/// leading "During your turn, if A, and B, "
fn leading_conds(p: &mut P, out: &mut Vec<Cond>) -> bool {
    loop {
        let mut did = false;
        if p.is(r"during your turn,\s*") { out.push(Cond::MyTurn); continue; }
        if p.is(r"during your opponent's turn,\s*") { out.push(Cond::OppTurn); continue; }
        if let Some(c) = p.m(r"during (?:the|a) battle (?:that )?(?:this unit|it) (attacked|attacks|is attacking|boosted|boosts|is boosting)( a vanguard)?,\s*") { out.push(Cond::InBattle { boosting: c[1].to_lowercase().contains("boost") }); if !c[2].is_empty() { out.push(Cond::AttackingVanguard); } continue; }
        let save = p.s;
        if p.is(r"during (?:the|a) battle (?:that )?(?:this unit|it) is boosted,\s*") { out.extend([Cond::InBattle { boosting: false }, Cond::SelfBoosted]); continue; }
        if p.is(r"during (?:the|a) battle (?:that )?(?:this unit|it) (?:is|was) boosted by (?:an? )?") {
            if let Some((f, _)) = filter(p) { if p.is(r",\s*") { out.extend([Cond::InBattle { boosting: false }, count(Side::Me, Zone::Field, CardFilter { booster: true, ..f }, Cmp::Ge, 1)]); continue; } }
            p.s = save;
        }
        if p.is(r"during (?:the|a) battle (?:that )?(?:this unit|it) (?:boosted|boosts) (?:an? )?") {
            if let Some((f, _)) = filter(p) { if p.is(r",\s*") { out.extend([Cond::InBattle { boosting: true }, Cond::AttackerIs { who: Side::Me, filter: f }]); continue; } }
            p.s = save;
        }
        // "during the battle your vanguard with "X" in its card name attacked, ..."
        if p.is(r"during (?:the|a) battle (?:that )?your ") {
            if let Some((mut f, h)) = Some(()).filter(|_| !p.s.starts_with("opponent")).and_then(|_| filter(p)) {
                if p.is(r"\s+(?:attacked|attacks|is attacking),\s*") {
                    if h == Head::Van { f.circle = Some("VC".into()); }
                    out.push(Cond::AttackerIs { who: Side::Me, filter: f });
                    continue;
                }
            }
            p.s = save;
        }
        if p.is(r"during (?:the|a) battle (?:that )?(?:this unit|it) attacked or boosted,\s*") { out.push(Cond::Any(vec![Cond::InBattle { boosting: false }, Cond::InBattle { boosting: true }])); continue; }
        if p.is(r"during (?:the|a) battle (?:that )?(?:this unit|it) (?:attacked|attacks) (?:an? )") {
            if let Some((f, h)) = filter(p) { if p.is(r",\s*") { out.extend([Cond::InBattle { boosting: false }, Cond::AttackedIs { who: Side::Opp, filter: f }]); if h == Head::Van { out.push(Cond::AttackingVanguard); } continue; } }
            p.s = save;
        }
        // "If you do, ..." and "If you did not call a card, ..." speak of the effect; "if you did not play an order this turn, ..." does not
        if p.is(r"(?:and )?if you (?:do|did)\b") { let more = cached(r"(?i)^ (?:not have\b|[^,.]+ this (?:turn|fight)\s*,)").is_match(p.s); p.s = save; if !more { return true; } did = true; }
        if p.is(r"(?:and )?if ") {
            match conds(p) {
                // what an effect did cannot be known before it starts
                Some(v) if !v.iter().any(needs_env) && p.is(r"\s*,\s*(?:and )?") => { out.extend(v); continue; }
                _ => { p.s = save; return did; }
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
            if f.distinct.is_none() && p.s.trim_matches([']', ' ', '.']).is_empty() {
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
    if p.is(r"\[?\[?rest\]?(?: this (?:unit|card))?\]?$") { cost.rest = true; return Some(()); }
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
        if let Some(c) = p.m(r"\s+with different (grades|card names)\b") { f.distinct = Some(if c[1].eq_ignore_ascii_case("grades") { Distinct::Grades } else { Distinct::Names }); }
        let mut from = from.or(field);
        let to = match verb.as_str() {
            "discard" => { from = Some(from.unwrap_or(Zone::Hand)); Dest::Drop }
            "retire" => { from = Some(from.unwrap_or(Zone::RC)); Dest::Drop }
            "reveal" => { from = Some(from?); Dest::Reveal }
            "turn" if p.is(r"\s+face down") => { f.face_up = Some(true); Dest::FaceDown }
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
                else if p.is(&format!(r"turn {} face down", IT)) { f.face_up = Some(true); Dest::FaceDown }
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
        if to == Dest::Drop && from == Zone::RC && (plain || (f.other && serde_json::to_string(&CardFilter { other: false, ..f.clone() }).ok() == serde_json::to_string(&CardFilter::default()).ok())) { cost.retire += n; cost.retire_other |= f.other; return Some(()); }
        cost.extra.push(if f.distinct.is_some() { ExtraCost::Many { from: vec![from], filter: f, min: n, max: n, act: CostAct::To(to) } } else { ExtraCost::Move { from, filter: f, n, to } });
        return Some(());
    }
    None
}

fn dest(p: &mut P) -> Option<Dest> {
    let up = cached(r"(?i)^\s*face up\b").is_match(p.s);
    let c = p.m(r"\s*(?:face up )?(?:in|into|to|on|at|onto|as) (?:the )?(?:a )?(?:your |their |its owner's )?(soul|drop|hand|bind|damage|order zone|ride deck|gauge|memory|crest zone|g zone face up|top of (?:the|your|their)? ?deck|bottom of (?:the|your|their)? ?deck)(?: face up| in any order)?")?;
    Some(match c[1].to_lowercase().as_str() {
        "soul" => Dest::Soul, "drop" => Dest::Drop, "hand" => Dest::Hand, "bind" => Dest::Bind, "damage" => Dest::Damage,
        "order zone" => Dest::Order, "ride deck" => Dest::RideDeck, "gauge" => if up { Dest::GaugeUp } else { Dest::Gauge }, "memory" => Dest::Memory, "crest zone" => Dest::Crest, "g zone face up" => Dest::GZoneUp,
        z if z.starts_with("top") => Dest::DeckTop, _ => Dest::DeckBottom,
    })
}

/// "[A]", "[A] or [B]", "[A or B]" at the current position
fn read_cost(p: &mut P) -> Option<Cost> {
    let first = p.bracket()?;
    let mut ways: Vec<Cost> = match parse_cost_str(first) {
        Some(c) => vec![c],
        None => split_ways(first)?,
    };
    while p.is(r"\s+or\s+(?:\[cost\])?") {
        ways.push(parse_cost_str(p.bracket()?)?);
    }
    let mut main = ways.remove(0);
    main.or = ways;
    Some(main)
}

pub fn parse_cost_str(s: &str) -> Option<Cost> {
    let s = sub(&normalize(s), r"(?i),\s+(?:and )?choose ", " & choose ");
    let try_split = |seps: &str| -> Option<Cost> {
        let mut cost = Cost::default();
        for item in cached(seps).split(&s) {
            let item = item.trim().trim_matches('.').trim();
            if item.is_empty() { continue; }
            let mut one = cost.clone();
            if cost_item(&mut P::new(item), &mut one).is_none() {
                one = cost.clone();
                if more_costs(&mut P::new(item), &mut one).is_none() { stuck(item); return None; }
            }
            cost = one;
        }
        (!cost.is_empty()).then_some(cost)
    };
    try_split(r"\s*&\s*").or_else(|| try_split(r"\s*(?:&|, and |,| and )\s*"))
}

// ───────────── effects ─────────────

#[derive(Clone, Default)]
struct Fx { dur: Option<Duration>, last_dur: Option<Duration>, last: Option<Target>, chosen: bool, event: bool, subject: Option<Target>, opp: bool, column: bool, /// "until end of this fight" stands in front
    fight: bool }

/// "If your drop has ten or more cards, ... If it has twenty or more cards": say again what "it" is.
fn name_again(s: &str) -> String {
    let Some(c) = cached(r"(?i)\bif (your (?:drop|soul|hand|bind|order zone|damage|g zone)) has ").captures(s) else { return s.into(); };
    let (who, end) = (c[1].to_string(), c.get(0).unwrap().end());
    let again = cached(&format!(r"(?i)([.] |, and )if it has ({} or (?:more|less) (?:cards|normal|trigger|unit|grade))", NUM));
    let tail = again.replace_all(&s[end..], |c: &regex::Captures| format!("{}{}if {} has {}", &c[1], if c[1].starts_with('.') { "Also, " } else { "" }, who, &c[2]));
    format!("{}{}", &s[..end], tail)
}

fn duration(p: &mut P) -> Option<Duration> {
    let c = p.m(r"until (?:the )?end of (that battle|the battle|this battle|turn|that turn|this turn|the turn|your opponent's next turn)")?;
    Some(if c[1].contains("battle") { Duration::Battle } else if c[1].contains("next") { Duration::NextTurn } else { Duration::Turn })
}

/// Does this step name other units, so that "they also get" no longer speaks of those before?
fn picks(s: &Step) -> bool {
    let field = |z: &Zone| matches!(z, Zone::Field | Zone::RC | Zone::VC | Zone::GC);
    match s {
        Step::Choose { zone, .. } | Step::OppChoose { zone, .. } => field(zone),
        Step::ChooseFrom { from, .. } => from.iter().any(|x| field(&x.1)),
        Step::CallToken { .. } | Step::Take(_) | Step::Do(Target::Chosen, Act::Call(_)) => true,
        Step::Also(s) => picks(s),
        Step::If(_, v) | Step::May(_, v) | Step::Pay(_, _, v) | Step::Opp(v) | Step::Mute(_, v) | Step::Repeat(_, v) => v.iter().any(picks),
        _ => false,
    }
}
/// "All of your front row units get ... If ..., they get ... instead": the units just named.
fn they_target(fx: &Fx) -> Target { fx.last.clone().filter(|t| !matches!(t, Target::This)).unwrap_or_else(|| it_target(fx)) }

fn it_target(fx: &Fx) -> Target { if fx.chosen { Target::Chosen } else if fx.event { Target::EventCard } else { Target::This } }

fn subject(p: &mut P, fx: &Fx) -> Option<Target> {
    let save = p.s;
    if let Some(t) = more_subjects(p, fx) { return Some(t); }
    p.s = save;
    if p.is(r"both of those units\b") { return Some(it_target(fx)); }
    if p.is(r"(?:that unit and this unit|this unit and that unit|those units and this unit)\b") { return Some(Target::ChosenAndThis); }
    if p.is(r"this (?:unit|card)\b") { return Some(Target::This); }
    if p.is(r"(?:the|that) (?:boosted unit|unit (?:this unit|it) (?:boosted|is boosting))\b") { return Some(Target::Boosted); }
    if p.is(r"(?:they|those units)\b") { return Some(they_target(fx)); }
    if p.is(&format!(r"{}\b", IT)) { return Some(it_target(fx)); }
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
        if let Some(c) = p.m(r"(power|critical|shield|drive|grade) ?([+-])([\d,]*\d)") {
            let v: i64 = c[3].replace(',', "").parse().ok()?;
            let v = if &c[2] == "-" { -v } else { v };
            match c[1].to_lowercase().as_str() { "power" => m.power += v, "critical" => m.critical += v as i32, "shield" => m.shield += v, "grade" => m.grade += v as i32, _ => m.drive += v as i32 }
        } else if let Some(c) = p.m(r"«(\d+)»") {
            let text = QUOTED.with(|q| q.borrow().get(c[1].parse::<usize>().ok()?).cloned())?;
            let tag = cached(r"(?i)^\[(auto|act|cont)\]").captures(&text)?[1].to_lowercase();
            let kind = match tag.as_str() { "auto" => AbilityKind::Auto, "act" => AbilityKind::Act, _ => AbilityKind::Cont };
            let ab = block(kind, text[text.find(']')? + 1..].trim()).ok()??;
            // a continuous rule read only in part would go unnoticed: leave all of it to the player
            if ab.manual_note.is_some() { if kind == AbilityKind::Cont { return None; } HALF.with(|h| h.set(true)); }
            grants.push(ab);
        } else if let Some(c) = p.m(r#"(?:"|\[)(boost|intercept|resist)(?:"|\])"#) {
            m.flags.push(c[1].to_lowercase());
        } else if p.is(r#"(?:"|\[)twin drive!*(?:"|\])"#) { m.flags.push("twin".into());
        } else if p.is(r#"(?:"|\[)triple drive!*(?:"|\])"#) { m.flags.push("triple".into());
        } else { break; }
        any = true;
        let save = p.s;
        if p.is(r"\s*(?:/|, and |, | and )\s*") {
            if cached(r#"(?i)^(?:(?:power|critical|shield|drive|grade) ?[+-]\d|«|(?:"|\[)(?:boost|intercept|resist|(?:twin|triple) drive!*)(?:"|\]))"#).is_match(p.s) { continue; }
            p.s = save;
        }
        break;
    }
    any.then_some((m, grants))
}

fn per_each(p: &mut P) -> Option<Option<Per>> {
    let save = p.s;
    let mut div = 1;
    if let Some(c) = p.m(&format!(r",?\s+for every {} (?:of )?", NUM)) { div = parse_num(&c[1])?; }
    else if !p.is(r",?\s+for each (?:of )?") { p.s = save; return Some(None); }
    let mut per = amount_of(p)?;
    per.div = div;
    Some(Some(per))
}

const DONE: &str = r"(?:that (?:was|were|is|are) |you )?(?:retired|returned|put(?: into (?:your |the )?\w+| on the bottom of (?:your|the) deck)?|discarded|bound|revealed|chosen|called|locked|unlocked|paid|soul-blast(?:ed)?|soul-charged?|counter-blast(?:ed)?|removed|imprisoned|chose)(?: face up)? (?:with|by|for|due to|as) (?:this|that|the)(?: unit's)? (?:effect|cost|ability)(?: of this (?:ability|unit))?";

/// What was "retired for this cost" are the cards the cost took, whatever the effect has done since.
fn done_so(said: &str) -> Counted { if cached(r"(?i)\bcost\b").is_match(said) { Counted::Moved(paid_word(said)) } else { Counted::Chosen } }

/// what comes after "the number of" or "for each"
/// "For each of your ..., this unit gets": the amount comes first.
fn lead_each(p: &mut P) -> Option<Per> {
    let at = p.s;
    let mut div = 1;
    if let Some(c) = p.m(&format!(r"for every {} (?:of )?", NUM)) { div = parse_num(&c[1])?; } else { p.m(r"for each (?:of )?")?; }
    let Some(mut per) = amount_of(p) else { p.s = at; return None; };
    per.div = div;
    if p.is(r"\s*,\s*") { Some(per) } else { p.s = at; None }
}
fn amount_of(p: &mut P) -> Option<Per> {
    let r = longest(p, |p| longest(p, amount_inner, rare_amount), |p| longest(p, persona::amount, own::amount));
    if r.is_none() { stuck(p.s); }
    r
}

fn amount_inner(p: &mut P) -> Option<Per> {
    let plain = |what: Counted| Per { parts: vec![], what, div: 1, plus: 0, max: None };
    if let Some(c) = p.m(&format!(r"(?:cards?|units?|rear-guards?) {}", DONE)) { return Some(plain(done_so(&c[0]))); }
    if let Some(c) = p.m(r"(your opponent's|your|any player's) locked cards?\b") {
        let sides = if c[1].to_lowercase().starts_with("any") { vec![Side::Me, Side::Opp] } else { vec![whose(&c[1])] };
        return Some(Per { parts: sides.into_iter().map(|w| (w, Zone::Locked, CardFilter::default())).collect(), ..plain(Counted::Cards) });
    }
    if let Some(c) = p.m(r"(your opponent's|your) open (?:(front|back) row )?\(RC\)") { return Some(plain(Counted::OpenOf(whose(&c[1]), (!c[2].is_empty()).then(|| c[2].eq_ignore_ascii_case("front"))))); }
    if p.is(r#"(?:of )?(?:your )?other "friends""#) { return Some(Per::cards(Side::Me, Zone::Field, CardFilter { other: true, states: vec!["friends".into()], ..Default::default() })); }
    if p.is(r"(?:attacks you made|battles) this turn\b") { return Some(plain(Counted::Battles)); }
    if p.is(r"cards you put with this effect\b") { return Some(Per { parts: vec![], what: Counted::Moved("put"), div: 1, plus: 0, max: None }); }
    if p.is(r"your equip gauges?\b") { return Some(Per::cards(Side::Me, Zone::AnyEquip, CardFilter::default())); }
    if p.is(r"(?:of )?this unit's equip gauges?\b") { return Some(Per::cards(Side::Me, Zone::EquipGauge, CardFilter::default())); }
    if p.is(r"grade of your ") { let (f, h) = filter(p)?; if h != Head::Van { return None; } return Some(Per { parts: vec![(Side::Me, Zone::VC, f)], ..plain(Counted::GradeSum) }); }
    if p.is(r"your opponent's cards imprisoned in your prison\b") { return Some(Per::cards(Side::Opp, Zone::Prison, CardFilter::default())); }
    if p.is(r"rear-guards? you called this turn\b") { return Some(plain(Counted::ThisTurn("called"))); }
    if p.is(r"time your ") { let (f, _) = filter(p)?; p.m(r" (?:is|was) placed this turn")?; return Some(plain(Counted::Past(Box::new(PastQuery { what: "put", who: Some(Side::Me), filter: f, to: vec!["RC", "VC"], not_from: Some("RC"), ..Default::default() })))); }
    if p.is(r"different grade among (?:the )?face up cards in your bind\b") { return Some(Per::cards(Side::Me, Zone::Bind, CardFilter { face_up: Some(true), distinct: Some(Distinct::Grades), ..Default::default() })); }
    if let Some(c) = p.m(r"time you played an? (?-i:([A-Z]\w+)) orders? this turn") { return Some(plain(Counted::Past(Box::new(PastQuery { what: "played", who: Some(Side::Me), filter: CardFilter { types: vec![c[1].to_lowercase()], ..Default::default() }, ..Default::default() })))); }
    if let Some(c) = p.m(r"(force|accel|protect) markers? on your circles?\b") { return Some(plain(Counted::Marks(Side::Me, c[1].to_lowercase()))); }
    if let Some(c) = p.m(r"your (force|accel|protect) markers?\b") { return Some(plain(Counted::Marks(Side::Me, c[1].to_lowercase()))); }
    if let Some(c) = p.m(r"(?:your )?(engorged|harmony|charging|hollowed|overdress) units?\b") { return Some(Per::cards(Side::Me, Zone::Field, CardFilter { states: vec![c[1].to_lowercase()], ..Default::default() })); }
    if p.is(r"grade of the attacking unit") { return Some(plain(Counted::AttackerGrade)); }
    if p.is(r"open \(RC\)(?: you have| on your field)?|your open \(RC\)") { return Some(plain(Counted::OpenCircles)); }
    if let Some(c) = p.m(r"(?:(your opponent's|your) \(RC\) with )?(?:an? |your )?(?-i:([A-Z]\w+(?: [A-Z]\w+)*)) markers?(?: on (your opponent's|your) (?:\((?:RC|VC/RC)\)|field))?") {
        return Some(plain(Counted::Marks(whose(if c[1].is_empty() { &c[3] } else { &c[1] }), c[2].to_lowercase())));
    }
    if let Some(c) = p.m(r"your (vanguard|unit)'s (critical|drive)|(critical|drive) of your vanguard") { return Some(plain(if c[0].to_lowercase().contains("critical") { Counted::VgCritical } else { Counted::VgDrive })); }
    let mut who = if p.is(r"your opponent's (?:units' )?") { Side::Opp } else { p.is(r"your "); Side::Me };
    let differ = p.is(r"different ");
    let (mut f, h) = filter(p)?;
    if differ { f.distinct = f.distinct.or(Some(Distinct::Names)); }
    // "each rear-guard you have with X in its card name"
    let at = p.s;
    if p.is(r" you have with ") {
        let text = format!("card with {}", p.s);
        let mut q = P { s: &text };
        match filter(&mut q) {
            Some((g, _)) if f.name_has.is_empty() && f.groups.is_empty() => { f.name_has = g.name_has; f.groups = g.groups; f.words.extend(g.words); f.distinct = f.distinct.or(g.distinct); p.s = &p.s[p.s.len() - q.s.len()..]; }
            _ => p.s = at,
        }
    }
    if h == Head::Card || h == Head::Unit { if let Some(c) = p.m(&format!(r"\s+{}", DONE)) { return (!f.of_place()).then(|| Per { parts: vec![(Side::Me, Zone::Field, f)], ..plain(done_so(&c[0])) }); } }
    p.is(r" (?:you have|cards)\b");
    p.is(r" face up\b");
    if let Some(parts) = pooled(p, who, &f) { return Some(Per { parts, ..plain(Counted::Cards) }); }
    if p.is(r" on your \(VC\) and (?:in (?:your )?)?G zone\b") { return Some(Per { parts: vec![(who, Zone::VC, f.clone()), (who, Zone::GZone, f)], ..plain(Counted::Cards) }); }
    let zone = match p.m(&format!(r"\s+in (your opponent's|your|their) {z}(?:(?:,| and|, and| or) (?:your )?{z})?", z = ZW)) {
        Some(c) => {
            if whose(&c[1]) == Side::Opp { who = Side::Opp; }
            let mut parts = vec![(who, zone_word(&c[2])?, f.clone())];
            if !c[3].is_empty() { parts.push((who, zone_word(&c[3])?, f)); }
            return Some(Per { parts, ..plain(Counted::Cards) });
        }
        None if p.is(r"\s+(?:you have )?on your \((?:RC|VC/RC)\)") => field_zone(h)?,
        None if h == Head::Card && f.names.is_empty() && f.name_has.is_empty() => return None,
        None => field_zone(h)?,
    };
    Some(Per::cards(who, zone, f))
}

/// "the same number of X as the number of Y": how many Y there are
fn as_many_as(p: &mut P) -> Option<Per> {
    if let Some(c) = p.m(r"\s+(?:as|equal to) (?:the grade of )?(your opponent's|your) vanguard(?:'s grade)?\b") {
        if c[0].to_lowercase().contains("grade") { return Some(Per { parts: vec![], what: Counted::VgGrade(whose(&c[1])), div: 1, plus: 0, max: None }); }
        return None;
    }
    if p.is(r"\s+as (?:the grade of that (?:card|unit)|that (?:card|unit)'s grade)\b") { return Some(Per { parts: vec![], what: Counted::Grades("last"), div: 1, plus: 0, max: None }); }
    p.m(r"\s+(?:as|equal to) (?:the (?:total )?number of )?")?;
    let mut per = if p.is(r"your (?:grade \d+ or greater )?vanguard's grade|the grade of your vanguard") { Per { parts: vec![], what: Counted::VgGrade(Side::Me), div: 1, plus: 0, max: None } } else { amount_of(p)? };
    if let Some(c) = p.m(r"\s*\+(\d+)") { per.plus = c[1].parse().ok()?; }
    Some(per)
}

/// " to an open (RC) in the same column as this unit as [Rest]"
fn call_dest(p: &mut P) -> Option<CallSpot> {
    let c = p.m(r"\s+to (?:(?:an?|your|the) )?(open|separate open|separate|different|other|another|additional )?\s?(?:(?:an?|your) )?(?:(front|back) row )?(center |left |right )?(?:open )?\((RC|GC)\)")?;
    let w = c[1].to_lowercase();
    let mut s = CallSpot { separate: w.contains("separate") || w.contains("different"), gc: c[4].eq_ignore_ascii_case("GC"), ..Default::default() };
    s.spot.open = c[0].to_lowercase().contains("open");
    s.another = w == "another" || w == "other";
    s.spot.extra = w.contains("additional");
    if !c[2].is_empty() { s.spot.front = Some(c[2].eq_ignore_ascii_case("front")); }
    match c[3].trim().to_lowercase().as_str() { "" => {} "center" => s.spot.center = true, w => { if s.spot.front.is_none() { return None; } s.spot.left = Some(w == "left"); } }
    loop {
        if p.is(r"\s+(?:that (?:is|are) )?in (?:the )?same column as this unit\b") { s.column_self = true; continue; }
        { let at = p.s; if p.is(r"\s+in the same column as (?:an? |your |one of your |another of your )") { if let Some((f, h)) = filter(p) { if h != Head::Guard { s.column_of = Some(f); continue; } } p.s = at; } }
        if p.is(r"\s+(?:that (?:is|are) )?in (?:the )?same column as (?:that|the chosen|the placed|it)(?: placed| chosen| called)?(?: unit)?\b") { s.column_chosen = true; continue; }
        if let Some(c) = p.m(r"\s+(?:as|at|in) \[?(rest(?:ed)?|stand)\]?") { s.rest = !c[1].eq_ignore_ascii_case("stand"); continue; }
        if p.is(r"\s+in the same column\b") { if cached(r"(?i)^ as\b").is_match(p.s) { return None; } s.one_column = true; continue; }
        if p.is(r"\s+in different rows\b") { s.other_rows = true; continue; }
        if let Some(c) = p.m(r"\s+with (?:an? )?(?-i:([A-Z]\w+)) markers?\b") { s.spot.mark = Some(c[1].to_lowercase()); continue; }
        if p.is(r"\s+with (?:an? )?(?:rear-guards?|units?)(?: on (?:it|them))?\b") { s.spot.taken = true; continue; }
        if p.is(r"\s+without any unit\b") { s.spot.open = true; continue; }
        break;
    }
    if cached(r"(?i)^\s*(?:in|on|if|other|that|without|with)\b").is_match(p.s) && !cached(r"(?i)^\s*if (?:it|that card) (?:is|isn't)\b").is_match(p.s) { return None; }
    Some(s)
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
    let at = p.s;
    if p.is(&format!(r"call (?:each of )?{}\b(?: each)?", it)) {
        if let Some(how) = call_dest(p) { return Some(Act::Call(how)); }
        p.s = at;
    }
    if p.is(&format!(r"lock {}\b", it)) { return Some(Act::Lock { omega: false }); }
    if p.is(&format!(r"omega[- ]lock {}\b", it)) { return Some(Act::Lock { omega: true }); }
    if p.is(&format!(r"unlock {}\b", it)) { return Some(Act::Unlock); }
    if p.is(&format!(r"delete {}\b", it)) { return Some(Act::Delete); }
    if p.is(&format!(r"time leap {}\b", it)) { return Some(Act::TimeLeap); }
    if p.is(&format!(r"imprison {}(?: in(?:to)? your prison)?", it)) { return Some(Act::To(Dest::Prison)); }
    if p.is(&format!(r"play {}\b", it)) { return Some(Act::PlayOrder); }
    if p.is(&format!(r"arm {}\b(?: to (?:this unit|(?:one of )?your vanguards?|a vanguard))?", it)) { return Some(Act::Arm); }
    if p.is(&format!(r"put {}\b(?: face down)? as an equip gauge for this unit", it)) { return Some(Act::Attach("gauge")); }
    if p.is(r"swap (?:their|the) positions|swap the positions of (?:them|those units)|exchange their positions") { return Some(Act::Swap); }
    if p.is(&format!(r"move {}\b", it)) {
        if let Some(how) = call_dest(p) { return Some(Act::MoveTo(how)); }
        p.s = at;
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
    if p.is(r"cannot be hit(?: until end of (?:that|the) battle| for that battle| during that battle)?") { return Some(Step::Do(t, Act::CannotBeHit)); }
    if let Some(c) = p.m(r"(also )?gets? (?:an additional |(also ))?") {
        let also = !c[0].is_empty() && !(c[1].is_empty() && c[2].is_empty());
        let (mut mods, grant) = stat_mods(p)?;
        let mut dur = None;
        let per = per_each(p)?;
        let s = p.s;
        p.is(r"\s+");
        match duration(p) { Some(d) => dur = Some(d), None => p.s = s }
        // "+10000 instead of +5000": the +5000 was already given
        if let Some(c) = p.m(r"\s+instead of (power|drive)?([+-])?([\d,]+)") {
            if mods.critical != 0 || !grant.is_empty() { return None; }
            let was = c[3].replace(',', "").parse::<i64>().ok()? * if &c[2] == "-" { -1 } else { 1 };
            if c[1].eq_ignore_ascii_case("drive") || c[1].is_empty() && mods.drive != 0 && mods.power == 0 { mods.drive -= was as i32; }
            else if mods.power == 0 && mods.shield != 0 { mods.shield -= was; } else { mods.power -= was; }
            dur = dur.or(fx.last_dur);
        }
        let per = if per.is_none() { per_each(p)? } else { per };
        if cached(r"(?i)^\s*(?:instead|for )").is_match(p.s) { return None; }
        // "it also gets Critical+1" lasts as long as what it got before; with no time named, for this turn
        let dur = dur.or(fx.dur).or(if also || ends(p) { fx.last_dur } else { None }).or(ends(p).then_some(Duration::Turn))?;
        fx.last_dur = Some(dur);
        fx.last = Some(t.clone());
        return Some(Step::Do(t, Act::Stats { mods, dur, per, grant }));
    }
    if let Some(s) = more_powers(p, fx, &t) { fx.last = Some(t); return Some(s); }
    let flag = if p.is(r"cannot attack\b") { "no_attack" }
        else if p.is(r"cannot intercept\b") { "no_intercept" }
        else if p.is(r"cannot be attacked by (?:your opponent's )?rear-guards?\b") { "no_target_rg" }
        else if p.is(r"cannot be attacked\b") { "no_target" }
        else if p.is(r"cannot be chosen by your opponent's (?:cards?(?:'s?)? )?(?:effects?|abilit(?:y|ies))\b") { "resist" }
        else if p.is(r"can (?:also )?attack (?:a vanguard )?from the back row\b") { "back_attack" }
        else if p.is(r"can (?:also )?intercept from the back row\b") { "back_intercept" }
        else if p.is(r"cannot be boosted\b") { "no_boost" }
        else if p.is(r"cannot be retired by (?:your opponent's )?card(?:'s|s')? (?:effects?|abilit(?:y|ies))\b") { "no_retire" }
        else if p.is(r"does not \[?stand\]? (?:during|in) your next stand phase\b") { "no_stand" }
        else { return None; };
    let s = p.s;
    p.is(r"\s+");
    let d = duration(p);
    if d.is_none() { p.s = s; }
    fx.last = Some(t.clone());
    Some(Step::Do(t, Act::Stats { mods: StatMods { flags: vec![flag.into()], ..Default::default() }, dur: d.or(fx.dur)?, per: None, grant: vec![] }))
}

fn choose_zone(p: &mut P, h: Head) -> Option<(Zone, bool)> {
    if let Some(c) = p.m(&format!(r"\s+(?:from|in) (?:your )?{}\b", ZW)) { return Some((zone_word(&c[1])?, true)); }
    if p.is(r"\s+from among (?:them|those cards)\b") { return Some((Zone::Deck, false)); }
    if let Some(c) = p.m(r"\s+from your opponent's (drop|bind|soul|damage)\b") { return Some((zone_word(&c[1])?, false)); }
    if p.is(r"\s+on your opponent's \(GC\)") { return Some((Zone::GC, false)); }
    let _ = h;
    None
}

/// "put it on the top or bottom of your deck", "put it into your soul or discard it"
fn either(p: &mut P, fx: &Fx) -> Option<Step> {
    let save = p.s;
    if let Some(c) = p.m(&format!(r"call {i} to \(RC\) if (?:it|that card) is a unit(?: card)?,? (?:and |or )?(discard {i}|put {i} into (?:your )?(?:hand|soul|drop))(?: if (?:not|it isn't|it is not|it is an order card|it is an order))?", i = IT)).filter(|_| ends(p)) {
        let w = c[1].to_lowercase();
        let d = if w.ends_with("hand") { Dest::Hand } else if w.ends_with("soul") { Dest::Soul } else { Dest::Drop };
        let k = Cond::Picked(CardFilter { kind: Some(Kind::Unit), ..Default::default() });
        return Some(Step::Branch(vec![(vec![k.clone()], vec![Step::Do(it_target(fx), Act::Call(CallSpot::default()))]), (vec![Cond::Not(Box::new(k))], vec![Step::Do(it_target(fx), Act::To(d))])]));
    }
    p.s = save;
    let two = |t: &Target, a: Act, b: Act, la: &str, lb: &str| Step::OneOf(vec![(la.into(), vec![Step::Do(t.clone(), a)]), (lb.into(), vec![Step::Do(t.clone(), b)])]);
    let t = it_target(fx);
    if p.is(&format!(r"(?:put|return) {} on (?:the )?(?:top or (?:the )?bottom of (?:your|the) deck|top of (?:your|the) deck or (?:on )?(?:the )?bottom(?: of (?:your|the) deck)?)", IT)) {
        return Some(two(&t, Act::To(Dest::DeckTop), Act::To(Dest::DeckBottom), "Top of the deck", "Bottom of the deck"));
    }
    if p.is(&format!(r"put {} on (?:the )?top of (?:your|the) deck or into (?:your )?soul", IT)) { return Some(two(&t, Act::To(Dest::DeckTop), Act::To(Dest::Soul), "Top of the deck", "Into the soul")); }
    if p.is(&format!(r"put {i} into (?:your )?soul or discard {i}|put {i} into (?:your )?soul or (?:your )?drop", i = IT)) { return Some(two(&t, Act::To(Dest::Soul), Act::To(Dest::Drop), "Into the soul", "Drop zone")); }
    if p.is(&format!(r"put {i} into (?:your )?hand or call {i} to \(RC\)|call {i} to \(RC\) or put {i} into (?:your )?hand", i = IT)) { return Some(two(&t, Act::To(Dest::Hand), Act::Call(CallSpot::default()), "Into your hand", "Call it")); }
    p.s = save;
    None
}

/// Two strict readings of the same words: the one that understands more wins.
fn longest<'a, T>(p: &mut P<'a>, a: impl Fn(&mut P<'a>) -> Option<T>, b: impl Fn(&mut P<'a>) -> Option<T>) -> Option<T> {
    let start = p.s;
    let ra = a(p);
    let ea = p.s;
    p.s = start;
    let rb = b(p);
    if rb.is_none() || (ra.is_some() && ea.len() <= p.s.len()) { p.s = if ra.is_some() { ea } else { start }; return ra; }
    rb
}

fn step(p: &mut P, fx: &mut Fx) -> Option<Step> {
    let start = p.s;
    let mut fx2 = fx.clone();
    let ra = step_inner(p, fx);
    let ea = p.s;
    p.s = start;
    let mut rb = more_steps(p, &mut fx2);
    let (eb, mut fx3) = (p.s, fx.clone());
    p.s = start;
    let rc = rare_steps(p, &mut fx3);
    if rc.is_some() && (rb.is_none() || p.s.len() < eb.len()) { rb = rc; fx2 = fx3; } else { p.s = eb; }
    if ra.is_none() && rb.is_none() && cached(r"(?i)^until (?:the )?end of (?:this |that )?turn, when your opponent would call").is_match(start) {
        p.s = start;
        fx2 = fx.clone();
        fx2.dur = duration(p);
        p.is(r",\s*");
        rb = more_steps(p, &mut fx2);
    }
    let r = if rb.is_none() || (ra.is_some() && ea.len() <= p.s.len()) { p.s = if ra.is_some() { ea } else { start }; ra } else { *fx = fx2; rb };
    if r.as_ref().is_some_and(picks) { fx.last = None; }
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
    if cached(r"(?i)^(?:(?:also )?gets? |cannot |can attack |can intercept )").is_match(p.s) {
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
                    "call" => call_dest(p).map(Act::Call),
                    _ if p.is(r"\s+to (?:your |the )?deck\b") => Some(Act::ShuffleIn),
                    _ => dest(p).map(Act::To),
                };
                if let Some(a) = act {
                    if matches!(a, Act::Call(_)) && f.kind.is_none() { f.kind = Some(Kind::Unit); }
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
        fx.chosen = true;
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
    if let Some(c) = p.m(&format!(r"(put|bind) (?:the top card|(?:the )?(?:top )?{n} cards?(?: from the top)?) of your deck( face down| face up)?( into (?:your )?(?:damage|gauge)(?: zone)?| as (?:an )?equip gauges? for this unit)?( face down)?", n = NUM)) {
        let n = if c[2].is_empty() { 1 } else { parse_num(&c[2])? };
        let bind = c[1].eq_ignore_ascii_case("bind");
        let down = c[0].to_lowercase().contains("face down");
        let act = match c[4].to_lowercase() { z if z.contains("damage") && !bind => Some(Dest::Damage), z if z.contains("into") && z.contains("gauge") && !bind => Some(Dest::Gauge), z if z.is_empty() && bind && !down => Some(Dest::Bind), z if z.contains("equip") && !bind => None, _ => { p.s = save; return None; } };
        fx.chosen = true;
        let mut v = vec![Step::TakeTop(n), Step::Do(Target::Chosen, act.map(Act::To).unwrap_or(Act::Attach("gauge")))];
        if down && act.is_some_and(|a| a != Dest::Gauge) { v.push(Step::Do(Target::Chosen, Act::FaceUp(false))); }
        return Some(Step::If(vec![], v));
    }
    if p.is(r"look at the same number of cards from the top of your deck") {
        let per = as_many_as(p)?;
        fx.chosen = true;
        return Some(Step::If(vec![], vec![Step::Amount(per), Step::Look(SAME)]));
    }
    if p.is(r"put (?:the rest|the remaining cards)\b") { return Some(Step::RestOfLooked(dest(p)?)); }
    if p.is(r"discard the rest\b") { return Some(Step::RestOfLooked(Dest::Drop)); }
    if let Some(z) = p.m(r"search your deck((?:, |, or |, and | or | and )(?:hand|soul|drop|deck|bind)(?:(?:, |, or |, and | or | and )(?:hand|soul|drop|bind))*)? for ") {
        let mut zones = vec![Zone::Deck];
        for (w, k) in [("soul", Zone::Soul), ("drop", Zone::Drop), ("hand", Zone::Hand), ("bind", Zone::Bind)] { if z[1].to_lowercase().contains(w) { zones.push(k); } }
        p.is(r"up to ");
        if p.is(r"the same number of ") {
            let (f, _) = filter(p)?;
            let per = as_many_as(p)?;
            fx.chosen = true;
            return Some(Step::If(vec![], vec![Step::Amount(per), Step::Search { filter: f, max: SAME, zones }]));
        }
        let n = p.m(&format!(r"{} ", NUM)).and_then(|c| parse_num(&c[1])).or_else(|| p.s.starts_with('"').then_some(1))?;
        let (f, _) = filter(p)?;
        // "up to one grade 2, grade 1 and grade 0 card" is one of each
        if cached(r"(?i)^\s*,\s*(?:and )?grade \d").is_match(p.s) { return None; }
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
                    let how = call_dest(p)?;
                    return Some(Step::If(vec![], vec![pick, Step::Do(Target::Chosen, Act::Call(how))]));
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
                if c[5].to_lowercase().contains("another") || !c[7].is_empty() { f.other = true; f.not_chosen |= fx.chosen && n == 99 && verb != "choose"; }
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
    // "retire the unit called with this effect"
    if let Some(c) = p.m(&format!(r"((?:retire|bind|put|return|reveal|\[?stand\]?|\[?rest\]?|lock|discard) )(?:the |all (?:of )?(?:the )?)?(?:units?|cards?) (?:you )?(called|retired|chosen|bound|revealed|discarded|locked|rode) (?:with|by|due to|for) this (?:unit's )?(?:effect|ability)")) {
        let text = format!("{}it{}", c[1], p.s);
        let mut q = P { s: &text };
        if let Some(mut a) = act_on_it(&mut q) {
            if matches!(a, Act::Retire) && c[1].to_lowercase().starts_with("discard") { a = Act::To(Dest::Drop); }
            p.s = &p.s[p.s.len() - q.s.len()..];
            return Some(Step::Do(if c[2].eq_ignore_ascii_case("chosen") { Target::Chosen } else { Target::Moved(verb_word(&c[2])?) }, a));
        }
        p.s = save;
    }
    if p.is(r#"(?:all (?:of )?)?(?:that unit's|those units'|its|their) effects with "cannot be hit" (?:is|are) nullified"#) { return Some(Step::Do(it_target(fx), Act::NullifyCannotBeHit)); }
    let self_word = cached(r"(?i)^(?:retire|discard|bind|remove|reveal|\[?stand\]?|\[?rest\]?|call|ride|return|put|heal|turn|move|lock|unlock|play|arm|delete|imprison) this (?:unit|card)\b").is_match(p.s);
    let at = p.s;
    if let Some(mut a) = act_on_it(p) {
        if matches!(a, Act::Retire) && at.to_lowercase().starts_with("discard") { a = Act::To(Dest::Drop); }
        return Some(Step::Do(if self_word { Target::This } else { it_target(fx) }, a));
    }
    if p.is(r"\[legion\]") { return if fx.chosen { Some(Step::Do(Target::Chosen, Act::Legion)) } else { p.s = save; None }; }
    if let Some(c) = p.m(r"(?:until end of that battle, )?your opponent cannot call (?:grade (\d+) or greater (?:cards|units)|(sentinels)) (?:from (?:their )?hand )?to \(GC\)|(?:until end of that battle, )?your opponent cannot call (?:grade (\d+) or greater (?:cards|units)|(sentinels)) from (?:their )?hand") {
        p.is(r"\s+from (?:their )?hand");
        let battle = p.is(r"\s+until end of (?:that|the) battle") || c[0].to_lowercase().starts_with("until end of that battle");
        let g = if c[1].is_empty() { &c[3] } else { &c[1] };
        let least: Option<i32> = if g.is_empty() { None } else { Some(g.parse().ok()?) };
        if !battle && fx.dur == Some(Duration::Turn) { return Some(Step::Ban { what: least.map_or(Ban::Sentinel, |n| Ban::Grades(n, 99)), dur: Duration::Turn, of: None }); }
        return Some(least.map_or(Step::NoSentinels, Step::NoGuardFromGrade));
    }
    if let Some(c) = p.m(r"your opponent cannot intercept( until end of that battle)?") {
        // "until end of turn, your opponent cannot intercept": also when no battle is running yet
        return Some(if c[1].is_empty() && fx.dur == Some(Duration::Turn) { Step::Ban { what: Ban::Intercept, dur: Duration::Turn, of: None } } else { Step::NoIntercept });
    }
    // "all of your units get ... they also get ...": the units just named
    if let Some(t) = fx.last.clone() {
        let at = p.s;
        if p.is(r"(?:it|they|that unit|those units) also gets?\b") { p.s = &at[at.to_lowercase().find("also ").unwrap_or(0)..]; if let Some(r) = on_subject(p, fx, t.clone()) { return Some(r); } }
        p.s = at;
        // "it gets +10000 instead of +5000": what got the +5000
        if p.is(r"(?:it|they|that unit|those units) gets? [^.]*? instead of [+-]?\d") { p.s = &at[at.to_lowercase().find("get").unwrap_or(0)..]; if let Some(r) = on_subject(p, fx, t) { return Some(r); } }
        p.s = at;
    }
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
        Step::If(_, v) | Step::May(_, v) | Step::Pay(_, _, v) | Step::Opp(v) | Step::Later { steps: v, .. } | Step::Mute(_, v) | Step::Repeat(_, v) | Step::Apart(v) => by_hand(v),
        Step::Also(s) => by_hand(std::slice::from_ref(s)),
        Step::OneOf(o) | Step::SomeOf(_, o) => o.iter().find_map(|x| by_hand(&x.1)),
        Step::Branch(o) => o.iter().find_map(|x| by_hand(&x.1)),
        _ => None,
    })
}

/// The whole effect. Returns the steps understood and the text that was not.
/// "if it is a trigger unit, draw, and if it is a normal unit, ...": side by side, not one in the other
fn split_pair(v: &mut Vec<Step>) {
    let about = |c: &[Cond]| c.len() == 1 && matches!(c[0], Cond::Picked(_) | Cond::DidCards { .. });
    let mut i = 0;
    while i < v.len() {
        let mut out = None;
        if let Step::If(c, inner) = &mut v[i] {
            if about(c) && inner.len() > 1 && matches!(inner.last(), Some(Step::If(c2, _)) if about(c2) && matches!(c2[0], Cond::Picked(_))) { out = inner.pop(); }
        }
        if let (Some(Step::If(mut c2, s)), Step::If(c, _)) = (out, &v[i]) {
            // the same cards as in the first part
            if let (Cond::Picked(f), Cond::DidCards { verb, n, cmp, .. }) = (&c2[0], &c[0]) { c2 = vec![Cond::DidCards { verb: *verb, filter: f.clone(), n: *n, cmp: *cmp }]; }
            v.insert(i + 1, Step::If(c2, s));
        }
        i += 1;
    }
}

fn effect(body: &str, fx: &mut Fx) -> (Vec<Step>, Option<String>) {
    let sents = sentences(body);
    let mut steps = Vec::new();
    let mut before = 0;
    for (i, s) in sents.iter().enumerate() {
        // said about the call just made
        if let (Some(who), true) = (silent_call(s), steps.len() > before) { let v = steps.split_off(before); steps.push(Step::Mute(who, v)); continue; }
        if look_more(s, &mut steps, fx) { continue; }
        before = steps.len();
        let rest = || sents[i + 1..].concat();
        if i > 0 && s.contains("instead of") && other_number(s, &mut steps) { continue; }
        fx.dur = None;
        fx.subject = None;
        fx.fight = cached(r"(?i)\b(?:until (?:the )?end of|during) this fight\b").is_match(s);
        // a duration given once covers the whole sentence
        if let Some(m) = cached(r"(?i)until (?:the )?end of (?:that battle|the battle|this battle|turn|that turn|this turn|the turn|your opponent's next turn)").find(s) {
            fx.dur = duration(&mut P { s: m.as_str() });
        }
        let mut p = P::new(s);
        // "If it is not, ...": the other side of the sentence before
        if matches!(steps.last(), Some(Step::If(c, _)) if !c.is_empty()) && p.is(r"\s*(?:if (?:it is )?not|otherwise), ") {
            if let Some((v, took_rest)) = sentence(&mut p, fx, &rest()) {
                if let Some(Step::If(c, a)) = steps.pop() { steps.push(Step::Either(c, Box::new(Step::If(vec![], a)), Box::new(Step::If(vec![], v)))); }
                if took_rest { return (steps, None); }
                continue;
            }
            p = P::new(s);
        }
        match sentence(&mut p, fx, &rest()) {
            Some((mut v, took_rest)) => {
                // "at the end of turn, bind it. If a card was bound, ...": that comes then, too
                if v.len() == 1 && matches!(&v[0], Step::If(c, _) if c.iter().any(needs_env)) {
                    if let Some(Step::Later { steps: l, .. }) = steps.last_mut() { l.append(&mut v); }
                }
                split_pair(&mut v);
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

/// "If your vanguard's Power is 30000 or greater, X. If it is 35000 or greater, Y": parts with
/// a condition of the same kind each. The ability has a use when one of them holds.
/// `None` when the first condition stands over everything.
fn either_part(steps: &[Step], left: Option<&str>, text: &str) -> Option<Vec<Cond>> {
    fn kind(v: &[Cond]) -> Option<String> {
        let c = v.first()?;
        if needs_env(c) { return None; }
        Some(match c {
            Cond::Count { who, zone, .. } => format!("{:?} {:?}", who, zone),
            Cond::Num { per, .. } => format!("{:?} {:?}", per.what, per.parts.iter().map(|x| (x.0, x.1)).collect::<Vec<_>>()),
            c => format!("{:?}", c).chars().take_while(|c| c.is_alphanumeric()).collect(),
        })
    }
    let first = match steps.first()? { Step::If(v, _) => kind(v)?, _ => return None };
    let own: Vec<_> = steps.iter().filter_map(|s| match s { Step::If(v, _) if kind(v).as_ref() == Some(&first) => Some(v.clone()), _ => None }).collect();
    // the other part may be one for the players: "If you have one heart card, and it ..."
    let open: String = text.to_lowercase().split(' ').take(3).collect::<Vec<_>>().join(" ");
    let loose = steps.iter().any(|s| matches!(s, Step::ByHand(t) if t.to_lowercase().starts_with(&open))) || left.is_some_and(|l| l.to_lowercase().starts_with(&open));
    if own.len() + usize::from(loose) < 2 { return None; }
    Some(if loose { vec![] } else { vec![Cond::Any(own.into_iter().map(|mut v| if v.len() == 1 { v.remove(0) } else { Cond::All(v) }).collect())] })
}

/// "If C, choose up to two units instead of one.": the choice made before, with another number.
fn other_number(s: &str, steps: &mut Vec<Step>) -> bool {
    if odd::hand_instead(s, steps) || odd::act_instead(s, steps) { return true; }
    let read = |steps: &mut Vec<Step>| -> Option<()> {
        let mut p = P::new(s);
        p.m(r"\s*if ")?;
        let v = conds(&mut p)?;
        if v.iter().any(needs_env) || format!("{:?}", v).contains("Did") { return None; }
        let c = p.m(&format!(r"\s*,\s*(?:you may )?(choose|search for|call|\[stand\]|reveal|look at|lock|retire|bind) (?:a total of )?(up to )?(?:a total of )?(?:the top )?{n}((?: of (?:your|them))?(?: (?:cards?|units?|rear-guards?|\w+ tokens?|tokens?))?)( (?:each )?with different card names)?(?: from the top of your deck)? instead of (?:the top )?{n}(?: (?:cards?|units?|rear-guards?))?\s*\.?\s*$", n = NUM))?;
        let look = matches!(c[1].to_lowercase().as_str(), "look at" | "reveal");
        let (n, was) = (parse_num(&c[3])?, parse_num(&c[6])?);
        fn picks(steps: &mut [Step], was: usize, look: bool, out: &mut usize, f: &mut dyn FnMut(&mut Step)) {
            for s in steps {
                match s {
                    Step::If(_, v) | Step::May(_, v) | Step::Pay(_, _, v) => picks(v, was, look, out, f),
                    Step::Look(m) if look && *m == was => { *out += 1; f(s); }
                    Step::CallToken { n: m, .. } if !look && *m == was => { *out += 1; f(s); }
                    Step::Choose { max, .. } | Step::ChooseFrom { max, .. } | Step::FromLooked { max, .. } | Step::Search { max, .. } if !look && *max == was => { *out += 1; f(s); }
                    _ => {}
                }
            }
        }
        let mut found = 0;
        picks(steps, was, look, &mut found, &mut |_| {});
        if found != 1 { return None; }
        let names = !c[5].is_empty();
        let upto = !c[2].is_empty();
        picks(steps, was, look, &mut found, &mut |s| {
            let mut more = s.clone();
            match &mut more {
                Step::Look(m) | Step::CallToken { n: m, .. } => *m = n,
                Step::Choose { max, min, filter, .. } | Step::ChooseFrom { max, min, filter, .. } => { *max = n; *min = if upto { 0 } else { n }; if names { filter.distinct = Some(Distinct::Names); } }
                Step::FromLooked { max, filter } | Step::Search { max, filter, .. } => { *max = n; if names { filter.distinct = Some(Distinct::Names); } }
                _ => {}
            }
            *s = Step::Either(v.clone(), Box::new(more), Box::new(s.clone()));
        });
        Some(())
    };
    read(steps).is_some()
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
        if p.is(r"if you (?:do|did|called|retired|bound|returned|called an? (?:card|unit)|called it to \(RC\)|returned it|put an? card into your hand|(?:retired|bound) an? (?:card|unit)),\s*and (?:if )?") {
            let mut v = vec![Cond::Did(true)];
            v.extend(conds(p)?);
            p.m(r"\s*,\s*(?:then )?")?;
            steps.push(Step::If(v, sentence(p, fx, "")?.0));
            return Some((steps, false));
        }
        if p.is(r"if you (?:do|did|called|retired|bound|called an? (?:card|unit)|called it to \(RC\)|put an? card into your hand|retired an? (?:card|unit)),\s*") { steps.push(Step::If(vec![Cond::Did(true)], sentence(p, fx, "")?.0)); return Some((steps, false)); }
        if p.is(r"if ") {
            let v = conds(p)?;
            p.m(r"\s*,\s*(?:then )?")?;
            // "if it is a unit card, ..., and if it is not, ..."
            if let (false, Some(m)) = (v.is_empty(), cached(r"(?i)\s*,? (?:and )?(?:if (?:it is )?not|otherwise), ").find(p.s)) {
                let (yes, no) = (&p.s[..m.start()], &p.s[m.end()..]);
                if !cached(r"(?i)\bif ").is_match(yes) {
                    let (mut f1, mut f2) = (fx.clone(), fx.clone());
                    if let (Some((a, _)), Some((b, took))) = (sentence(&mut P { s: yes }, &mut f1, ""), sentence(&mut P { s: no }, &mut f2, after)) {
                        *fx = f1;
                        steps.push(Step::Either(v, Box::new(Step::If(vec![], a)), Box::new(Step::If(vec![], b))));
                        return Some((steps, took));
                    }
                }
            }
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
        if let Some(words) = by_battle(p, after) {
            let mut ways = Vec::new();
            for (c, o) in words {
                let mut f2 = fx.clone();
                let (mut st, left) = effect(&o, &mut f2);
                if let Some(l) = left { stuck(&o); st.push(Step::ByHand(l)); }
                ways.push((c, st));
            }
            steps.push(Step::Branch(ways));
            return Some((steps, true));
        }
        if let Some((per, words)) = ladder(p, after) {
            let mut ways = Vec::new();
            for (n, o) in words {
                let mut f2 = fx.clone();
                let (mut st, left) = effect(&o, &mut f2);
                if let Some(l) = left { stuck(&o); st.push(Step::ByHand(l)); }
                ways.push((vec![Cond::Num { per: per.clone(), cmp: Cmp::Ge, n }], st));
            }
            steps.push(Step::Branch(ways));
            return Some((steps, true));
        }
        if let Some(c) = p.m(r"(?:perform|activate) (?:one of )?(?:the )?(?:following|effects below|following effects|either of the following actions|effect below)(?: effects)? (?:according to|depending on|based on) (the circle this unit is on|the circle|that card's type|the type of (?:that|the revealed) card|the card type)\s*[.:]?\s*$") {
            let by_circle = c[1].to_lowercase().contains("circle");
            let mut ways = Vec::new();
            for o in after.split('・').map(str::trim).filter(|o| !o.is_empty()) {
                let m = cached(r"(?is)^(\((?:VC|RC|GC)\)|normal units?|trigger units?|units?|(?:normal |set )?orders?|non-trigger units?)(?: cards?)?\s*[-:]\s*(.+)$").captures(o)?;
                let k = m[1].to_lowercase();
                let c = if by_circle { Cond::SelfOn(vec![zone_word(&k)?]) } else {
                    Cond::Picked(CardFilter { kind: Some(match k.trim_end_matches('s') { "normal unit" | "non-trigger unit" => Kind::NormalUnit, "trigger unit" => Kind::TriggerUnit, "unit" => Kind::Unit, "normal order" => Kind::NormalOrder, "set order" => Kind::SetOrder, "order" => Kind::Order, _ => return None }), ..Default::default() })
                };
                let mut f2 = fx.clone();
                let (mut st, left) = effect(&m[2], &mut f2);
                if let Some(l) = left { stuck(o); st.push(Step::ByHand(l)); }
                ways.push((vec![c], st));
            }
            if ways.is_empty() { return None; }
            steps.push(Step::Branch(ways));
            return Some((steps, true));
        }
        if let Some(c) = p.m(r"at the (?:end|beginning|start) of (?:the (?:end phase|end) of )?(?:(?:that|the|this|your) )?(turn|battle|end phase),\s*") {
            let (inner, _) = sentence(p, fx, "")?;
            steps.push(Step::Later { battle: c[1].eq_ignore_ascii_case("battle"), steps: inner });
            return Some((steps, false));
        }
        if let Some(s) = odd::perform(p, fx, after) { steps.push(s); return Some((steps, true)); }
        if let Some(s) = again_and_again(p, fx) { steps.push(s); return Some((steps, false)); }
        if let Some(who) = silent_call(p.s) { if let Some(s) = steps.pop() { steps.push(Step::Mute(who, vec![s])); return Some((steps, false)); } }
        let at = p.s;
        let was = fx.clone();
        match step(p, fx) {
            Some(s) => { let s = for_each_tail(p, s); let s = or_else(p, fx, &was, at, s); let s = if_it_is(p, fx, s); if matches!(s, Step::Do(Target::This, Act::Call(_))) { fx.chosen = false; fx.event = false; } steps.push(s) }
            // the start is done by the game, the rest is named for the player
            None => {
                steps.push(Step::ByHand(put_back(format!("{}{}", at, after).trim())));
                return Some((steps, true));
            }
        }
        if p.done() { return Some((steps, false)); }
        // ("..., then, [COST][Counter-Blast 1], ...")
        p.m(r"\s*(?:,\s*(?:(?:and|then|also)\b\s*(?:,\s*)?)*|(?:and|then)\b\s*(?:then\s+)?)")?;
    }
}

// ───────────── timing ─────────────

#[derive(Default)]
struct Trigger { on: Vec<&'static str>, any: bool, when: Vec<Cond>, zones: Vec<&'static str>, about_other: bool }

fn trigger(p: &mut P) -> Option<Trigger> {
    let start = p.s;
    let mut pre = Vec::new();
    if let Some(c) = p.m(r"during (your|your opponent's) (turn|main phase|battle phase|ride phase|end phase), (?:when|at)") {
        pre.push(if c[1].eq_ignore_ascii_case("your") { Cond::MyTurn } else { Cond::OppTurn });
        match c[2].to_lowercase().as_str() { "main phase" => pre.push(Cond::Phase("main", true)), "battle phase" => pre.push(Cond::Phase("battle", true)), "ride phase" => pre.push(Cond::Phase("ride", true)), "end phase" => pre.push(Cond::Phase("end", true)), _ => {} }
        p.s = &start[start.len() - p.s.len() - if c[0].to_lowercase().ends_with("when") { 4 } else { 2 }..];
    }
    // "During the turn that your vanguard [Legion], when ..."
    if let Some(c) = p.m(r"during the turn (?:that|when) (your vanguard|this unit) \[legion\], (?:when|at)") {
        pre.push(timing::legion_turn(c[1].to_lowercase().starts_with("this")));
        p.s = &start[start.len() - p.s.len() - if c[0].to_lowercase().ends_with("when") { 4 } else { 2 }..];
    }
    let mut t = one_timing(p).or_else(|| two_timings(p));
    if let Some(t) = t.as_mut() { t.when.extend(pre); } else { p.s = start; }
    t
}

fn one_timing(p: &mut P) -> Option<Trigger> { longest(p, |p| longest(p, trigger_inner, more_triggers), |p| longest(p, |p| longest(p, timing::events, persona::timing), odd::timing)) }

/// "When this unit is placed, or at the beginning of your turn, ": both parts are full timings.
fn two_timings(p: &mut P) -> Option<Trigger> {
    let start = p.s;
    for m in cached(r",? or (?:when |(?:at the ))").find_iter(start) {
        let a = format!("{}, ", start[..m.start()].trim_end_matches(','));
        let mut qa = P { s: &a };
        let Some(ta) = one_timing(&mut qa).filter(|_| qa.done()) else { continue; };
        let w = m.as_str().trim_start_matches(',').trim_start();
        p.s = &start[m.end() - (w.len() - 3)..];
        let Some(tb) = one_timing(p) else { p.s = start; continue; };
        return Some(one_of(ta, tb));
    }
    None
}

/// One ability that waits for two things; each keeps its own terms.
/// Where a card hears either of two timings; no zone given means (VC/RC).
fn joint_zones(a: &[&'static str], b: &[&'static str]) -> Vec<&'static str> {
    if a.is_empty() && b.is_empty() { return vec![]; }
    let mut v: Vec<&'static str> = vec![];
    for x in [a, b] { for z in if x.is_empty() { &["VC", "RC"][..] } else { x } { if !v.contains(z) { v.push(z); } } }
    v
}

fn one_of(ta: Trigger, tb: Trigger) -> Trigger {
        let any = ta.any || tb.any;
        let part = |x: &Trigger| {
            let mut v = vec![Cond::Any(x.on.iter().map(|n| Cond::EvIs(n)).collect()), Cond::All(x.when.clone())];
            if any && !x.any { v.push(Cond::EvSelf); }
            Cond::All(v)
        };
        let when = vec![Cond::Any(vec![part(&ta), part(&tb)])];
        let mut on = ta.on.clone();
        on.extend(tb.on.iter().filter(|o| !ta.on.contains(o)));
        let zones = joint_zones(&ta.zones, &tb.zones);
        Trigger { on, any, when, zones, about_other: ta.about_other && tb.about_other }
}

fn trigger_inner(p: &mut P) -> Option<Trigger> {
    let mut t = Trigger::default();
    if p.is(r"during your turn, ") { t.when.push(Cond::MyTurn); }
    if p.is(r"during your main phase, ") { t.when.extend([Cond::MyTurn, Cond::Phase("main", true)]); }
    // the attack this unit is boosting
    if let Some(c) = p.m(r"when (?:the attack (?:that )?(?:this unit|it) boosted hits|an attack hits(?: a vanguard)? during the battle (?:that )?this unit (?:boosted|boosts))( a vanguard)?") {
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
        t.about_other = true;
        let (f, _) = filter(p)?;
        t.when.push(Cond::EvCard(f));
        return p.is(r"\s*,\s*").then_some(t);
    }
    if let Some(c) = p.m(r"when this (?:unit's drive check reveals an? |card is revealed for an? (drive|damage) check)") {
        if c[1].is_empty() {
            t.on = vec!["revealed"];
            t.any = true;
            t.about_other = true;
            let (f, _) = filter(p)?;
            t.when.extend([Cond::EvMine(Side::Me), Cond::EvByWord("drive"), Cond::InBattle { boosting: false }, Cond::EvCard(f)]);
            return p.is(r"\s*,\s*").then_some(t);
        }
        t.on = vec!["revealed"];
        t.zones = vec!["trigger"];
        t.when.push(Cond::EvByWord(if c[1].eq_ignore_ascii_case("drive") { "drive" } else { "damage" }));
        return p.is(r"\s*,\s*").then_some(t);
    }
    if p.is(r"at the end of the battle (?:that )?your drive check revealed an? ") {
        t.on = vec!["battle_end"];
        t.any = true;
        let (f, _) = filter(p)?;
        t.when.extend([Cond::EvMine(Side::Me), Cond::Past { q: PastQuery { what: "revealed", who: Some(Side::Me), filter: f, to: vec!["drive"], battle: true, ..Default::default() }, cmp: Cmp::Ge, n: 1 }]);
        return p.is(r"\s*,\s*").then_some(t);
    }
    if p.is(r"at the (?:beginning|start) of the guard step of (?:the|a) battle (?:that |in which )?your ") {
        t.on = vec!["guard_step"];
        t.any = true;
        t.about_other = true;
        let (f, h) = filter(p)?;
        t.when.extend([Cond::EvMine(Side::Me), Cond::EvCard(f)]);
        if h == Head::Van { t.when.push(Cond::EvCardOn(vec![Zone::VC])); }
        if h == Head::Rear { t.when.push(Cond::EvCardOn(vec![Zone::RC])); }
        p.m(r" (?:is|was) attacked\b")?;
        return p.is(r"\s*,\s*").then_some(t);
    }
    if p.is(r"when you \[?soul-blast 4\]? or more(?: cards)? at the same time for the cost of your ") {
        t.on = vec!["soul_blast4"];
        t.any = true;
        t.about_other = true;
        let (f, h) = filter(p)?;
        p.m(r"'s abilit(?:y|ies)\b")?;
        t.when.extend([Cond::EvMine(Side::Me), Cond::EvCard(f)]);
        if h == Head::Van { t.when.push(Cond::EvCardOn(vec![Zone::VC])); }
        return p.is(r"\s*,\s*").then_some(t);
    }
    if p.is(r"when any locked card is unlocked\b") { t.on = vec!["unlocked"]; t.any = true; return p.is(r"\s*,\s*").then_some(t); }
    if p.is(r"at the end of the battle your ") {
        t.on = vec!["battle_end"];
        t.any = true;
        t.about_other = true;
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
    if p.is(r"at the (?:end of your turn|(?:beginning|start) of your end phase)\s*,\s*") {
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
    // "When this unit's attack or the attack this unit boosted hits a vanguard"
    if p.is(r"when (?:this unit's|its) attack or the attack (?:this unit|it) boost(?:ed|s) hits\b") {
        t.on = vec!["hit"];
        t.any = true;
        attacked(p, &mut t)?;
        t.when.push(Cond::Any(vec![Cond::EvSelf, Cond::InBattle { boosting: true }]));
        return p.is(r"\s*,\s*").then_some(t);
    }
    // "When the attack of your vanguard with X in its card name hits a vanguard"
    if p.is(r"when the attack of your ") {
        let (f, h) = filter(p)?;
        t.any = true;
        t.when.extend([Cond::EvMine(Side::Me), Cond::EvCard(f)]);
        if h == Head::Van { t.when.push(Cond::EvCardOn(vec![Zone::VC])); }
        if h == Head::Rear { t.when.push(Cond::EvCardOn(vec![Zone::RC])); }
        if p.is(r" (?:does|did) not hit\b") { t.on = vec!["not_hit"]; } else { p.m(r" hits\b")?; t.on = vec!["hit"]; }
        attacked(p, &mut t)?;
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
            if (c[1].eq_ignore_ascii_case("put") || c[2].to_lowercase().contains("put on (gc)")) && zs.contains(&Zone::GC) { t.on.extend(["intercept", "to_guard"]); }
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
        if let Some(c) = p.m(r" on (?:a|the|your) (?:(front|back) row )?(left|right|center) \(RC\)") {
            let mut f = CardFilter { front: if c[1].is_empty() { None } else { Some(c[1].eq_ignore_ascii_case("front")) }, ..Default::default() };
            match c[2].to_lowercase().as_str() { "left" => f.side = Some('L'), "right" => f.side = Some('R'), _ => f.circle = Some("BC".into()) }
            t.when.push(Cond::EvCard(f));
        }
        if let Some(c) = p.m(r" on an? \(RC\) with an? (?-i:([A-Z]\w+(?: [A-Z]\w+)*)) marker\b") { t.when.push(Cond::EvCard(CardFilter { marker: Some(c[1].to_lowercase()), ..Default::default() })); if !t.any { t.zones = vec!["RC"]; } }
        if p.is(r" other than from (?:your |their )?hand\b") { t.when.push(Cond::Not(Box::new(Cond::EvFrom(vec![Zone::Hand])))); }
        // "on (RC) from your soul" and "from your soul on (RC)" both occur
        if let Some(c) = p.m(r" on (?:your |the )?\((RC|VC|VC/RC)\)") { t.when.push(Cond::EvCardOn(vec![match c[1].to_uppercase().as_str() { "RC" => Zone::RC, "VC" => Zone::VC, _ => Zone::Field }])); }
        if p.is(r" other than by (?:an? |your )?(?:unit )?card(?:'s|s') (?:ability|effect)") { t.when.push(Cond::Not(Box::new(Cond::EvCause(None, CardFilter { kind: Some(Kind::Unit), ..Default::default() })))); }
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
        // "attacks or boosts a rear-guard": the rear-guard is the unit it boosts, whatever it attacks itself
        if !c[1].is_empty() && p.is(r" a rear-guard\b") {
            t.when.push(Cond::Any(vec![Cond::EvIs("attack"), Cond::Not(Box::new(Cond::EvBoosted { vg_only: true, filter: Default::default() }))]));
        } else { attacked(p, &mut t)?; }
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
    } else if p.is(r"is chosen by (?:the ability of )?(?:your )") {
        t.on.push("chosen");
        let (f, _) = filter(p)?;
        p.is(r"'s (?:ability|effect)");
        t.when.push(Cond::EvCause(Some(Side::Me), f));
    } else if p.is(r"\[legion\]") { t.on.push("legion");
    } else if p.is(r"\[strides?\]") { t.on.push("stride"); phase_word(p, &mut t);
    } else if p.is(r"is retired\b") {
        t.on.push("retired");
        if !t.any { t.zones = vec!["drop"]; }
        if let Some(c) = p.m(r" from (?:your )?\((RC|GC|VC/RC)\)") { t.when.push(Cond::EvFromTag(if c[1].eq_ignore_ascii_case("GC") { "GC" } else { "RC" })); }
        cause(p, &mut t)?;
        phase_word(p, &mut t);
    } else if p.is(r"is discarded from (?:your )?hand\b") { t.on.push("discarded"); if !t.any { t.zones = vec!["drop"]; } if p.is(r" (?:while riding(?: from the ride deck)?|for the cost of riding|while paying the cost (?:of|for) riding)") { t.when.push(Cond::EvByWord("ride")); } else if p.is(r" (?:for|while paying) the cost (?:of|for) \[stride\]") { t.when.push(Cond::EvByWord("stride")); } cause(p, &mut t)?; phase_word(p, &mut t);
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
        t.zones = joint_zones(&t.zones, &other.zones);
        return Some(t);
    }
    p.is(r"\s*,\s*").then_some(t)
}

fn phase_word(p: &mut P, t: &mut Trigger) {
    phase_word_once(p, t);
    // "on (RC) from soul in the same column as this unit during your turn"
    if p.is(r" in the same column as this unit\b") { if t.any { t.when.push(Cond::EvCard(CardFilter { same_column: true, ..Default::default() })); phase_word_once(p, t); } else { p.s = "?"; } }
    if t.any && p.is(r" on the (?:\(RC\)|circle) this unit is on\b") { p.s = "?"; }
}
fn phase_word_once(p: &mut P, t: &mut Trigger) {
    let at = p.s;
    if p.is(r" during the battle your ") {
        let ok = filter(p).filter(|x| x.1 == Head::Van).and_then(|(f, _)| p.is(r" (?:was|is) attacked\b").then_some(f)).is_some_and(|f| {
            t.when.push(Cond::AttackedIs { who: Side::Me, filter: f });
            t.when.push(Cond::Any(vec![Cond::AttackingVanguard]));
            true
        });
        if !ok { p.s = at; }
    }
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
    let at = p.s;
    let whole = |a: &str, b: &str| a[..a.len() - b.len()].to_lowercase().contains("abilit");
    if p.is(r" (?:by|due to) (?:an?|any|either)(?: player's| card's|'s)? ?(?:card'?s?)?(?:'s)? ?(?:abilit(?:y|ies)|effects?)\b") {
        t.when.push(timing::made_by(None, Default::default(), whole(at, p.s)));
    } else if let Some(c) = p.m(r" (?:by|due to) (your opponent's|your) card(?:'s|s'|s)? (?:abilit(?:y|ies)|effects?)\b") {
        t.when.push(timing::made_by(Some(whose(&c[1])), Default::default(), whole(at, p.s)));
    } else if let Some(c) = p.m(r" (?:by|due to) the (?:ability|effect) of (your |an? )?") {
        let (f, _) = filter(p)?;
        t.when.push(timing::made_by(c[1].to_lowercase().starts_with("your").then_some(Side::Me), f, whole(at, p.s)));
    } else if p.is(r" (?:by|due to) your vanguard's (?:ability|effect)\b") {
        t.when.push(timing::made_by(Some(Side::Me), CardFilter { circle: Some("VC".into()), ..Default::default() }, whole(at, p.s)));
    } else {
        let save = p.s;
        if p.is(r" (?:by|due to) your ") {
            match filter(p) { Some((f, _)) if p.is(r"'s (?:ability|effect)\b") => t.when.push(timing::made_by(Some(Side::Me), f, whole(at, p.s))), _ => p.s = save }
        }
    }
    Some(())
}

fn attacked(p: &mut P, t: &mut Trigger) -> Option<()> {
    attacked_what(p, t)?;
    if let Some(c) = p.m(r" while (not )?boosted\b") {
        if p.is(r" by (?:an? |your )?") {
            let (mut f, _) = filter(p)?;
            if !c[1].is_empty() { return None; }
            f.booster = true;
            t.when.push(count(Side::Me, Zone::Field, f, Cmp::Ge, 1));
        }
        t.when.push(if c[1].is_empty() { Cond::SelfBoosted } else { Cond::Not(Box::new(Cond::SelfBoosted)) });
    }
    Some(())
}

fn attacked_what(p: &mut P, t: &mut Trigger) -> Option<()> {
    if p.is(r" (?:a |your opponent's )vanguard\b(?: with)?") {
        if p.s.starts_with(' ') { return None; }
        t.when.push(Cond::EvTarget { vg_only: true, filter: Default::default() });
    } else if p.is(r" (?:an? |your opponent's )") {
        let (f, h) = filter(p)?;
        t.when.push(Cond::EvTarget { vg_only: h == Head::Van, filter: f });
        if h == Head::Rear { t.when.push(Cond::Not(Box::new(Cond::EvTarget { vg_only: true, filter: Default::default() }))); }
    }
    Some(())
}

// ───────────── abilities ─────────────

struct Header { zones: Vec<String>, once: bool, fight: bool, homare: bool, conds: Vec<Cond> }

/// "(VC)[1/turn][Generation Break 2]:"
fn header(p: &mut P) -> Option<Header> {
    let mut h = Header { zones: vec![], once: false, fight: false, homare: false, conds: vec![] };
    loop {
        p.is(r"\s+");
        if p.is(r":\s*") {
            if !cached(r"(?i)^(?:\((?:VC|RC|GC)|:)").is_match(p.s) { return Some(h); }
            continue;
        }
        if let Some(c) = p.m(r"(front|back) row(?: (left|center|right))?(?: or additional)?\s*") {
            let front = c[1].eq_ignore_ascii_case("front");
            h.conds.push(Cond::SelfMatches(CardFilter { front: Some(front), circle: match (front, c[2].to_lowercase().as_str()) { (_, "") => None, (true, "left") => Some("FL".into()), (true, "right") => Some("FR".into()), (false, "left") => Some("BL".into()), (false, "center") => Some("BC".into()), (false, "right") => Some("BR".into()), _ => return None }, ..Default::default() }));
            continue;
        }
        if let Some(c) = p.m(r"(left|right) column\s*") { h.conds.push(Cond::SelfMatches(CardFilter { side: Some(if c[1].eq_ignore_ascii_case("left") { 'L' } else { 'R' }), ..Default::default() })); continue; }
        if let Some(c) = p.m(r"\(((?:VC|RC|GC)(?:\s*/\s*(?:VC|RC|GC))*)\)(?:\s*(?:/|or\b)\s*)?") {
            for z in c[1].split('/') { h.zones.push(z.trim().to_uppercase()); }
            continue;
        }
        if let Some(c) = p.m(r"[(\[]?(soul|drop|hand|bind|damage|g zone|order zone|ride deck|crest(?: zone)?|locked|deck|trigger zone|gauge(?: zone)?)[)\]]?(?: or )?") {
            h.zones.push(match c[1].to_lowercase().as_str() { "g zone" => "gzone".into(), "order zone" => "order".into(), "ride deck" => "ridedeck".into(), "crest zone" => "crest".into(), "trigger zone" => "trigger".into(), "gauge zone" => "gauge".into(), z => z.to_string() });
            continue;
        }
        if p.is(r"\[?1/fight\]?") { h.fight = true; continue; }
        if p.is(r"/") { continue; }
        if let Some(c) = p.m(r"(VC|RC|GC)\b\s*(?:/\s*)?") { h.zones.push(c[1].to_uppercase()); continue; }
        if let Some(c) = p.m(r"wave-(\d)(?:st|nd|rd|th)(?: (or|to) (\d)(?:st|nd|rd|th))? time( only| or more)?\s*") {
            let a: usize = c[1].parse().ok()?;
            h.conds.push(match (c[3].parse::<usize>().ok(), c[4].trim()) {
                (Some(b), "") if c[2].eq_ignore_ascii_case("or") => Cond::Any(vec![Cond::BattleNo { n: a, or_more: false }, Cond::BattleNo { n: b, or_more: false }]),
                (Some(b), "") => Cond::Any((a..=b).map(|n| Cond::BattleNo { n, or_more: false }).collect()),
                (None, w) => Cond::BattleNo { n: a, or_more: w.eq_ignore_ascii_case("or more") },
                _ => return None,
            });
            continue;
        }
        if p.is(r"homare\s*") { h.homare = true; continue; }
        if p.is(r"in (?:the|your) (?:center|middle) column\s*") { h.conds.push(Cond::SelfMatches(CardFilter { middle_column: true, ..Default::default() })); continue; }
        let at = p.s;
        if let Some(c) = keyword(p) {
            h.conds.extend(c);
            if at[..at.len() - p.s.len()].trim_end().ends_with(':') { p.is(r"\s+"); return Some(h); }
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
    Some(Arc::new(move |c: &AbilityCtx| { let env = Env::about(&c.ev); v.iter().all(|x| x.holds(c.gs(), c.me_idx, c.card_uid, &c.ev, &env)) }))
}

pub fn scripted(steps: Arc<Vec<Step>>) -> AbilityEffect {
    AbilityEffect::Scripted(Arc::new(move |ctx: &mut AbilityCtx| {
        let (me, src, ev) = (ctx.me_idx, ctx.card_uid, ctx.ev.clone());
        if let Some(ref mut g) = ctx.game_mut {
            let mut env = Env { did: true, ..Default::default() };
            env.paid(std::mem::take(&mut g.paid));
            run(g, me, src, &ev, &mut env, &steps);
        }
    }))
}

fn blank(kind: AbilityKind, text: &str) -> AbilityDef {
    AbilityDef {
        kind, on: None, zones: vec![], timing: "main".into(), once: false, any: false, optional: false, cost: None,
        text: text.trim().to_string(), manual_note: None, needs: vec![], limit: None, granted: None, gives: vec![], can_flag: None, from_cont: None, does: None, filter: None, condition: None, cont_self: None, cont_aura: None, effect: None,
    }
}

fn first_only(steps: &[Step]) -> bool { matches!(steps, [Step::May(..)]) }

/// What playing an order does.
pub fn order_steps(text: &str) -> Option<Arc<Vec<Step>>> {
    let body = order_body(text)?.body;
    let (mut steps, left) = effect(&body, &mut Fx { dur: None, last_dur: None, last: None, chosen: false, event: false, subject: None, opp: false, column: false, fight: false });
    if let Some(l) = left { steps.push(Step::ByHand(l)); }
    (!steps.is_empty()).then(|| Arc::new(steps))
}

#[cfg(test)]
pub fn order_stuck() -> String { STUCK.with(|s| s.borrow().clone()).split('⟪').next_back().unwrap_or("").chars().take(90).collect() }

/// Did the parser understand every word of an order's effect?
#[cfg(test)]
pub fn order_is_full(text: &str) -> bool {
    STUCK.with(|s| s.borrow_mut().clear());
    FAR.with(|f| f.borrow_mut().clear());
    order_body(text).is_some_and(|b| b.body.trim().is_empty() || { let (s, l) = effect(&b.body, &mut Fx { dur: None, last_dur: None, last: None, chosen: false, event: false, subject: None, opp: false, column: false, fight: false }); l.is_none() && by_hand(&s).is_none() })
}

/// Cost and conditions for playing an order: "Play this with [COST][...] if ...!"
/// None: the requirements are not understood, so the game must not offer it.
pub fn order_requirements(text: &str) -> Option<(Option<Cost>, Vec<Cond>, Ease)> {
    let b = order_body(text)?;
    Some((b.cost, b.needs, b.ease))
}

struct OrderText { cost: Option<Cost>, needs: Vec<Cond>, ease: Ease, body: String }

/// The text of an order behind the abilities printed above it: rules for decks and names,
/// "[CONT]:Sentinel". Those are read on their own.
fn below_rules(t: &str) -> &str {
    let mut s = t.trim_start();
    while s.starts_with("[CONT]") {
        // (with the lines that belong to it)
        let Some(next) = s.split_inclusive('\n').skip(1).position(|l| !l.trim().is_empty() && !l.trim_start().starts_with(['・', '•', '('])) else { return ""; };
        s = &s[s.split_inclusive('\n').take(next + 1).map(str::len).sum::<usize>()..];
        s = s.trim_start();
    }
    s
}

/// "If ..., this ability can be played without paying the cost", "... while ignoring grade", "This cost is reduced by ..."
fn eased(p: &mut P, e: &mut Ease) -> bool {
    let at = p.s;
    if p.is(r"\s*if ") {
        if let Some(v) = conds(p) {
            if p.is(r"\s*,\s*this (?:ability|card) can be played without paying the cost\s*[.!]\s*") { e.free = v; return true; }
            if p.is(r"\s*,\s*this (?:ability|card) can be played while ignoring grade\s*[.!]\s*") { e.any_grade = v; return true; }
        }
        p.s = at;
    }
    if p.is(r"\s*this cost is reduced by \[?counter-blast 1\]?") {
        if let Some(Some(per)) = per_each(p) { if p.is(r"\s*[.!]\s*") { e.less = Some(per); return true; } }
    }
    p.s = at;
    false
}

fn order_body(text: &str) -> Option<OrderText> {
    let norm = cut_quoted(&odd::reshape(&odd::additional(&normalize(text)).1));
    let whole = below_rules(&norm);
    let untagged = whole.split("[AUTO]").next().unwrap_or("").split("[ACT]").next().unwrap_or("").split("[CONT]").next().unwrap_or("");
    // "Operate - [AUTO]...": the name of that ability
    let untagged = match untagged.rfind('\n') { Some(i) if untagged.len() < whole.len() => &untagged[..i], None if whole.len() < norm.trim_start().len() && untagged.len() < whole.len() => "", _ => untagged }.trim();
    let mut p = P::new(untagged);
    let (mut cost, mut cs, mut ease) = (None, Vec::new(), Ease::default());
    // headings that are read elsewhere: worlds, Regalis Piece, Arms
    loop {
        if p.is(r"\s*<(?:dragon|magic|danger|darkness dragon|hero|ancient|star dragon|legend|dungeon|katana) world>\s*") { continue; }
        if p.is(r"\s*regalis piece\s*(?:[/\n]\s*)*") { continue; }
        if p.is(r"\s*(?:right |left )?(?:deity )?arms - [^\n]*?\s*(?:\n|(?-i:P)lay this |$)") {
            if p.s.is_empty() || !untagged[..untagged.len() - p.s.len()].ends_with("lay this ") { continue; }
            p.s = &untagged[untagged.len() - p.s.len() - "Play this ".len()..];
            continue;
        }
        if p.is(r"\s*(?:normal|blitz|set) order\s*:?\s*") { continue; }
        if let Some(c) = p.m(r"\s*ritual (\d+)\s*:?\s*") { cs.push(count(Side::Me, Zone::Drop, CardFilter { grade_min: Some(1), grade_max: Some(1), ..Default::default() }, Cmp::Ge, c[1].parse().ok()?)); continue; }
        if eased(&mut p, &mut ease) { continue; }
        // where from is read with the card's rules
        if p.is(r"\s*this card can be played from (?:the |your )?(?:drop|soul|bind)(?:,? and |\s*[!.]\s*)") { continue; }
        break;
    }
    // "If you have a unit with X in its card name, play this with [COST]..."
    let at = p.s;
    if p.is(r"if ") { match conds(&mut p) { Some(v) if p.is(r"\s*,\s*play this\b") => { cs.extend(v); p.s = &untagged[untagged.len() - p.s.len() - "play this".len()..]; } _ => p.s = at } }
    if p.is(r"play this (?:card )?with ") {
        if p.is(r"\[cost\]") { cost = Some(read_cost(&mut p)?); }
        if p.is(r"\s*if ") { cs.extend(conds(&mut p)?); }
        p.m(r"\s*[!.]\s*")?;
    } else if p.is(r"play this (?:card )?if ") {
        cs.extend(conds(&mut p)?);
        while p.is(r"\s*,\s*") { cs.extend(conds(&mut p)?); }
        p.m(r"\s*[!.]\s*")?;
    } else if p.is(r"\[cost\]") {
        cost = Some(read_cost(&mut p)?);
        p.is(r"\s*[,.!:]?\s*(?:and )?");
    }
    while eased(&mut p, &mut ease) {}
    // a demand that was not read: the game must not offer the card
    if cs.iter().chain(&ease.free).chain(&ease.any_grade).any(needs_env) || cached(r"(?i)\bplay this\b|\bthis cost is\b|\bonly play\b|without paying|ignoring grade").is_match(p.s) { return None; }
    Some(OrderText { cost, needs: cs, ease, body: p.s.to_string() })
}

/// "[Stride]-Stride Step-[Discard a grade 3 card with "X" in its card name from hand] [Stride] this card on ..."
fn stride_rule(n: &str, r: &mut CardRules) {
    let Some(c) = cached(r"(?im)^\W*((?:ultimate |u)?\W?stride)\b.*?-\s*stride step\s*-\s*(?:\[cost\]\s*)?\[([^\]]+)\]").captures(n) else { return; };
    r.ultimate = c[1].to_lowercase().starts_with('u');
    // the usual one, whatever the order of its words
    if cached(r"(?i)\bsum of their grades\b").is_match(&c[2]) { return; }
    let what = cached(r"(?i)^(?:discard|choose) an? (.+?)(?: from (?:your )?hand)?(?:, and discard it)?$").captures(c[2].trim()).map(|x| x[1].to_string());
    // a cost that was not read is not dropped: no card fits it then
    r.stride_card = what.and_then(|w| { let mut p = P::new(&w); filter(&mut p).filter(|_| p.done()).map(|x| x.0) }).or_else(|| Some(CardFilter { names: vec!["?".into()], ..Default::default() }));
}

/// Rules that change how a card is ridden, named or put in a deck.
pub fn card_rules(text: &str) -> CardRules {
    let mut r = CardRules::default();
    let n = cut_quoted(&normalize(text));
    let low = n.to_lowercase();
    persona::printed(&n, &mut r);
    for c in cached(r"(?i)\[cont\]\s*:?\s*this card has <([^<>]+)> as an additional race\b").captures_iter(&n) { r.more_groups.push(c[1].trim().to_lowercase()); }
    if let Some(c) = cached(r#"(?im)^\s*\[?dressup\]?\s*-\s*"(.+?)"\s*(?:\(|$)"#).captures(&n) { r.aliases.push(c[1].to_lowercase().replace('"', "'")); }
    if let Some(c) = cached(r#"(?i)^[\w ]*\barms\s*-\s*("[^\n]+?")\s*(?:\n|play this|$)"#).captures(n.trim_start()) { r.arms = quoted(&c[1]); }
    if let Some(c) = cached(r"(?i)\bsuccess (\d+)\b\s*(?:\n|\[|\(|$)").captures(&n) { r.success = c[1].parse().ok(); }
    if cached(r"(?i)(?:^|\n)\s*\[?regalis piece\]?\s*(?:\(|\n|$)").is_match(&n) { r.regalis = true; }
    if cached(r"(?i)(?:^|\n)\s*\[?ace unit\]?\s*(?:\(|\n|$)").is_match(&n) { r.ace = true; }
    if cached(r"while (?:you are )?paying the cost for \[stride\], this card may be discarded as a grade 3").is_match(&low) { r.stride_as = Some(3); }
    if let Some((what, _)) = own::takes(&n) { r.when.push(SelfRule { conds: vec![], what }); }
    if cached(r"\bhand\)?:you may discard this card as a \[heal\] for the cost of calling a \[g guardian\]").is_match(&low) { r.as_heal = true; }
    if let Some(c) = cached(r"(?i)\bthis card can be played from (?:the |your )?(drop|soul|bind)\b").captures(&cached(r"\[(?:AUTO|ACT)\]").split(&n).next().unwrap_or("").replace("[CONT]", "")) { r.play_from = Some(c[1].to_lowercase()); }
    if let Some(c) = cached(r"(?i)\bthis card can be called to \(GC\) as a trigger unit, (?:and )?becomes a grade 0/shield ?(\d+) guardian").captures(&n) { r.guards = c[1].parse().ok(); }
    r.glitter = cached(r"(?i)(?:^|\n|<br>)\s*\[glitter\]\s*(?:\([^)]*\))?\s*(?:$|\n|<br>)").is_match(text);
    r.free_stride = low.contains("if this card is face up, you can [stride] without paying the [stride] cost");
    stride_rule(&n, &mut r);
    r.keeps_circle = low.contains("you cannot put a unit card on the back row center (rc)");
    if let Some(c) = cached(&format!("(?i){}", ends::AS_UNIT)).captures(&n) {
        let skill = c.get(4).map(|s| if s.as_str().eq_ignore_ascii_case("boost") { SkillIcon::Boost } else { SkillIcon::Intercept });
        r.as_unit = Some((c[1].parse().unwrap_or(0), c.get(2).map_or(0, |s| s.as_str().parse().unwrap_or(0)), c[3].parse().unwrap_or(1), skill));
    }
    r.ends_in_soul = low.contains("when this card would be put from (rc) into drop during your end phase, put it into soul instead");
    r.no_flip = low.contains("this card cannot be turned face up by abilities");
    r.no_call = cached(r"(?i)\[cont\]:?\s*(?:you cannot play this card|this card cannot be ridden, and cannot be normal called|this card cannot be ridden or called)").is_match(&n);
    if let Some(at) = cached(r"(?i)[\[<]call cost[\]>]\s*").find(&n) {
        let mut p = P { s: &n[at.end()..] };
        r.call_cost = Some(p.bracket().and_then(parse_cost_str));
    }
    if let Some(c) = cached(r"(?im)^\s*(?:\[cont\]:?)?\s*\[?x?overdress\]?\s*-\s*(.+)$").captures(&n) { r.dress = dress_rule(&c[1]).unwrap_or_default(); }
    for line in n.split("[CONT]").skip(1) {
        let whole = cached(r"(?i)\n|\[(?:auto|act)\]").split(line).next().unwrap_or("");
        // "[Stride]" is part of what these say, every other bracket ends them
        let line = if cached(r"(?i)\[(?:stride|soul-blast)\]").is_match(whole) { whole } else { whole.split('[').next().unwrap_or("") }.trim_start_matches(':').trim().to_string();
        if let Some(c) = cached(r#"(?i)^(?:\(VC\):)?this (?:card|unit) is (?:also )?regarded as "(.+?)"\."#).captures(&line) {
            let name = c[1].to_lowercase().replace('"', "'");
            if !line.starts_with("(VC)") { r.more_names.push(name.clone()); }
            r.aliases.push(name);
        }
        if cached(r"(?i)^this card is from all clans and nations").is_match(&line) { r.all_clans = true; }
        if cached(r"(?i)^this card cannot be ridden(?:\.|,| or called)").is_match(&line) { r.no_ride = true; }
        if let Some(c) = cached(r"(?i)^you may (?:have|include|only have) (?:up to )?(\w+) .* in (?:a|your|the) (?:G )?deck").captures(&line) { r.max_copies = parse_num(&c[1]); }
        let own = if line.to_lowercase().contains("all of the ") { heading(&line).and_then(|h| h.2) } else { None };
        if let Some(v) = self_rules(own.as_deref().unwrap_or(&line)) { r.when.extend(v); }
        if let Some(f) = persona_from(&line) { r.persona_from.push(f); }
        if let Some(f) = persona_by(&line) { r.persona_by.push(f); }
        let mut p = P::new(&line);
        if let Some(c) = cached(r"(?i)^(this card can only be ridden from (?:an? )?)(.+), and the normal ride from (?:that card|among them) also becomes a persona ride\.?$").captures(&line) {
            let words = c[2].to_string();
            let mut q = P::new(&words);
            let f = filter(&mut q).filter(|_| q.done()).map(|x| x.0).unwrap_or(CardFilter { names: vec!["?".into()], ..Default::default() });
            r.persona_from.push(f.clone());
            r.ride_from = Some(f);
        } else if p.is(r"this card can only be ridden from (?:an? )?") {
            // an unread restriction is not dropped: it then fits no vanguard
            let f = filter(&mut p).filter(|_| p.done()).map(|x| x.0);
            r.ride_from = Some(f.unwrap_or(CardFilter { names: vec!["?".into()], ..Default::default() }));
        }
    }
    r
}

fn is_rule(kind: AbilityKind, body: &str) -> bool {
    let b = body.trim_start_matches(':').trim();
    cached(r"(?i)^sentinel\b").is_match(b)
        || cached(r"(?i)^you may only have (?:up to )?\w+ [^.]* in (?:a|your|the) (?:G )?deck\.?$").is_match(b)
        || kind == AbilityKind::Cont
            && [
                r#"^(?:\(VC\):)?this (?:card|unit) is (?:also )?regarded as ".+?"\.?$"#, r"^this card is from all clans and nations\.?$", r"^g zone\s*:\s*this card cannot be turned face up by abilities\. if this card is face up, you can \[stride\] without paying the \[stride\] cost\.?$", r"^this card cannot be ridden\.?$",
                r"^\(?hand\)?:\s*(?:while (?:you are )?paying the cost for \[stride\], this card may be discarded as a grade 3|when this card would be discarded, it may be discarded as a grade 3|you may discard this card as a \[heal\] for the cost of calling a \[g guardian\])\.?$",
                r"^during your opponent's turn's guard step, this card can be called to \(GC\) as a trigger unit, and becomes a grade 0/shield ?\d+ guardian\.?$",
                r"^\(RC\):\s*you cannot put a unit card on the back row center \(RC\)\.?$", r"^\(RC\):\s*when this card would be put from \(RC\) into drop during your end phase, put it into soul instead\.?$",
                r#"^you may (?:have|include) (?:up to )?\w+ (?:[^".]*|"[^"]*")* in (?:a|your) deck\.?$"#, r"^\(?hand\)?:\s*while you are paying the cost for \[stride\], this card gets grade ?\+\d\.?$",
            ].iter().any(|r| cached(&format!("(?i){}", r)).is_match(b))
        || kind == AbilityKind::Cont && {
            let mut p = P::new(b);
            p.is(r"this card can only be ridden from (?:an? )?") && filter(&mut p).is_some() && { p.is(r", and the normal ride from (?:that card|among them) also becomes a persona ride"); p.done() }
        }
}

/// The words between a bullet and the ability right behind it.
fn bullet_tag(before: &str) -> Option<&str> {
    let line = before.rsplit('\n').find(|l| !l.trim().is_empty())?;
    let at = line.rfind('・')?;
    let t = line[at + '・'.len_utf8()..].trim();
    // "・[Unique Skill] - [AUTO]...": a printed name, not something that is counted
    if cached(r"(?i)^\[(?:unique|divine) skill\]\s*-$").is_match(t) { return Some(""); }
    (t.len() < 40 && !t.contains(['.', ']', '»'])).then_some(t)
}

pub fn compile(text: &str) -> (Vec<AbilityDef>, TextReport) {
    QUOTED.with(|q| q.borrow_mut().clear());
    let norm = cut_quoted(&odd::reshape(&odd::additional(&persona::skills(&normalize(text))).1));
    let norm = own::takes(&norm).map_or(norm, |x| x.1);
    let mut marks: Vec<(usize, usize, AbilityKind)> = Vec::new();
    for m in cached(r"(?i)\[(auto|act|cont)\]").find_iter(&norm) {
        let kind = match m.as_str().to_lowercase().as_str() { "[auto]" => AbilityKind::Auto, "[act]" => AbilityKind::Act, _ => AbilityKind::Cont };
        marks.push((m.start(), m.end(), kind));
    }
    let mut abilities = Vec::new();
    let mut report = TextReport::default();
    // "If ..., this card gets all of the following. ・[AUTO]...": the "if" covers every line
    let mut outer: Option<Option<(Vec<Cond>, Option<Per>)>> = None;
    // the lines below are for other cards: "All of your cards with the same card name as your vanguard become ..."
    let mut becoming = false;
    // printed name in front of an ability: "Time Leap-", "[Divine Skill] -", "White Wings -"
    // (a line of its own, also when it is the very first one)
    let mut label = trailing_label(&format!("\n{}", &norm[..marks.first().map(|m| m.0).unwrap_or(0)])).to_string();
    let mut frame: Vec<Cond> = Vec::new();
    for (i, &(st, e, kind)) in marks.iter().enumerate() {
        let stop = marks.get(i + 1).map(|x| x.0).unwrap_or(norm.len());
        // "・Six or more-[AUTO]...": what stands between the bullet and the ability
        let tag = bullet_tag(&norm[..st]);
        let bullet = tag.is_some();
        let mut body = norm[e..stop].trim();
        let this_label = std::mem::take(&mut label);
        if marks.get(i + 1).is_some() && bullet_tag(&norm[..stop]).is_none() { let l = trailing_label(body); label = l.to_string(); body = body[..body.len() - l.len()].trim_end(); }
        frame.extend(label_frame(&this_label));
        HALF.with(|h| h.set(false));
        STUCK.with(|s| s.borrow_mut().clear());
        #[cfg(test)]
        FAR.with(|f| f.borrow_mut().clear());
        if !bullet { outer = None; }
        let next_is_bullet = marks.get(i + 1).is_some() && bullet_tag(&norm[..stop]).is_some();
        if next_is_bullet { body = body[..body.rfind('・').unwrap_or(body.len())].trim_end(); }
        let fail = |report: &mut TextReport, why: &str| {
            report.none += 1;
            let at = STUCK.with(|s| s.borrow().clone());
            let at = if at.is_empty() { stuck_at(body) } else { at };
            let at = if cfg!(test) { format!(" @{}@", at.chars().skip_while(|c| at.contains('⟪') && *c != '⟪').take(90).collect::<String>().replace('\n', " ")) } else { String::new() };
            report.notes.push(format!("[{}] not automated ({}){}: {}", kind.tag(), why, at, put_back(body)));
        };
        if !bullet && next_is_bullet {
            becoming = kind == AbilityKind::Cont && cached(BECOMES).is_match(body);
            if becoming { outer = Some(Some((Vec::new(), None))); report.full += 1; continue; }
            // a heading for the lines below it
            if kind == AbilityKind::Cont { if let Some((cs, per, own)) = heading(body) {
                outer = Some(Some((cs, per)));
                report.full += 1;
                if let Some(own) = own {
                    match block(kind, &own) {
                        Ok(Some(mut ab)) => { ab.text = put_back(&ab.text); if let Some(n) = &ab.manual_note { report.full -= 1; report.partial += 1; report.notes.push(format!("[{}] by hand: {}", kind.tag(), n)); } abilities.push(ab); }
                        Ok(None) => {}
                        Err(why) => { report.full -= 1; report.partial += 1; report.notes.push(format!("[{}] not automated ({}): {}", kind.tag(), why, put_back(&own))); }
                    }
                }
                continue;
            } }
            let mut p = P::new(body);
            p.is(r":\s*");
            let mut cs = Vec::new();
            let zones = p.m(r"\((VC|RC|VC/RC)\):?\s*");
            if let Some(z) = zones { cs.push(Cond::SelfOn(vec![match z[1].to_uppercase().as_str() { "VC" => Zone::VC, "RC" => Zone::RC, _ => Zone::Field }])); }
            let mut per = None;
            let ok = kind == AbilityKind::Cont && leading_conds(&mut p, &mut cs) && p.is(r"this (?:card|unit) gets all of the (?:following|effects below)(?: abilities)?") && {
                if p.is(r" (?:according to|depending on|based on) the number of ") { per = amount_of(&mut p); per.as_ref().is_some_and(|x| x.steady()) } else { true }
            } && p.done() && cs.iter().all(|c| c.ok_for_cont());
            outer = Some(ok.then_some((cs, per)));
            if ok { report.full += 1; } else { fail(&mut report, "heading"); }
            continue;
        }
        let mut above: Option<Vec<Cond>> = None;
        if let Some(Some((cs, per))) = &outer {
            let t = tag.unwrap_or("").trim().trim_end_matches(['-', ':']).trim();
            above = match (per, cached(&format!(r"(?i)^{}(?: cards?)? or (?:more|greater)$", NUM)).captures(t).and_then(|c| parse_num(&c[1]))) {
                (None, None) if t.is_empty() => Some(cs.clone()),
                (Some(per), Some(n)) => Some(cs.iter().cloned().chain([Cond::Num { per: per.clone(), cmp: Cmp::Ge, n: n as i64 }]).collect()),
                _ => None,
            };
        }
        let result = match &outer {
            Some(None) => Err("its heading"),
            Some(_) if above.is_none() => Err("its bullet"),
            // a bullet with nothing above it that explains it
            None if bullet && !tag.unwrap_or("").trim().is_empty() => Err("its bullet"),
            _ => match persona::skill_name(body) {
                Some((name, rest)) => block(kind, rest).map(|o| o.map(|mut a| {
                    a.on = None;
                    a.timing = "skill".into();
                    a.zones = vec!["skill".into()];
                    a.text = format!("[Skill] {} - {}", name, a.text.trim_start_matches(":When this unit attacks, ").trim_start_matches("When this unit attacks, "));
                    a
                })),
                None => block(kind, body),
            },
        };
        match result {
            Ok(Some(mut ab)) => {
                let name = if bullet { norm[..st].rsplit('・').next().unwrap_or("") } else { &this_label }.to_lowercase();
                ab.limit = if name.contains("divine skill") { Some("divine") } else if name.contains("unique skill") { Some("unique") } else { ab.limit };
                #[cfg(test)]
                if let (true, Some(l)) = (name.contains(" skill"), ab.limit) { READ.with(|r| if let Some(x) = r.borrow_mut().last_mut() { x.1 += &format!("     LIMIT {l}"); }); }
                let extra: Vec<Cond> = frame.iter().cloned().chain(label_conds(&this_label)).collect();
                if !extra.is_empty() {
                    #[cfg(test)]
                    READ.with(|r| if let Some(l) = r.borrow_mut().last_mut() { l.1 += &format!("     LABEL {:?}", extra); });
                    let (own, more) = (ab.condition.take(), all_hold(extra.clone()));
                    ab.needs = extra.into_iter().chain(ab.needs).collect();
                    ab.condition = Some(Arc::new(move |c: &AbilityCtx| own.as_ref().is_none_or(|f| f(c)) && more.as_ref().is_none_or(|f| f(c))));
                }
                if let Some(cs) = &above {
                    let all: Vec<Cond> = cs.iter().chain(&ab.needs).cloned().collect();
                    let (own, extra) = (ab.condition.take(), all_hold(cs.clone()));
                    ab.needs = all;
                    ab.condition = Some(Arc::new(move |c: &AbilityCtx| own.as_ref().is_none_or(|f| f(c)) && extra.as_ref().is_none_or(|f| f(c))));
                }
                ab.text = put_back(&ab.text);
                match ab.manual_note.clone() {
                    Some(n) => {
                        let at = STUCK.with(|s| s.borrow().clone());
                        let at = if cfg!(test) { format!(" @{}@", at.chars().skip_while(|c| at.contains('⟪') && *c != '⟪').take(90).collect::<String>().replace('\n', " ")) } else { String::new() };
                        report.partial += 1;
                        report.notes.push(format!("[{}] by hand{}: {}", kind.tag(), at, put_back(&n)));
                    }
                    None if HALF.with(|h| h.get()) => report.partial += 1,
                    None => report.full += 1,
                }
                if bullet && becoming { ab.zones = ab.zones.iter().map(|z| format!("become:{}", z)).collect(); }
                abilities.push(ab);
            }
            Ok(None) => report.full += 1, // deck-building rules and the like
            Err(why) => fail(&mut report, why),
        }
    }
    if let Some(e) = odd::additional(&normalize(text)).0 {
        let (steps, left) = over_steps(&e);
        match left { None if !steps.is_empty() => report.full += 1, left => { report.partial += 1; report.notes.push(format!("[OVER] by hand @{}@: {}", STUCK.with(|s| s.borrow().clone()), left.unwrap_or(e))); } }
    }
    (abilities, report)
}

const BECOMES: &str = r#"(?i)^:?\s*all of your cards with the same card name as your vanguard become grade 3/power 13000/critical 1 units with "twin drive", "persona ride", and all of the following\."#;

fn over_steps(e: &str) -> (Vec<Step>, Option<String>) {
    let text = cut_quoted(&odd::reshape(e));
    let (mut steps, left) = effect(&text, &mut Fx::default());
    if let Some(l) = &left { steps.push(Step::ByHand(put_back(l))); }
    let left = by_hand(&steps);
    (steps, left)
}

/// What an over trigger does when a drive check reveals it.
pub fn compile_over_effect(text: &str) -> Option<AbilityEffect> {
    let (steps, _) = over_steps(&odd::additional(&normalize(text)).0?);
    (!steps.is_empty()).then(|| scripted(Arc::new(steps)))
}

fn block(kind: AbilityKind, body: &str) -> Result<Option<AbilityDef>, &'static str> {
    // the engine watches for Success by itself
    if cached(r"(?i)^:?\s*(?:\((?:VC|RC|VC/RC)\)\s*:?\s*)?success \d+\.?\s*$").is_match(body) { return Ok(None); }
    if is_rule(kind, body) || quiet_rule(kind, body) || kind == AbilityKind::Cont && self_rules(body).is_some() { return Ok(None); }
    // Friends is a state the engine works out by itself (14.46)
    let friends = cached(r#"(?i)if you have another unit in the same column as this unit, that unit and this unit become "friends"(?:\.|, and )"#);
    let spelled = spell_out(body).or_else(|| friends.is_match(body).then(|| friends.replace(body, "").into_owned()));
    if spelled.as_ref().is_some_and(|s| s.rsplit(':').next().is_some_and(|x| x.trim().is_empty())) { return Ok(None); }
    let body = spelled.as_deref().unwrap_or(body);
    let named = Some(name_again(body)).filter(|n| n != body);
    let body = named.as_deref().unwrap_or(body);
    if cached(r"(?i)^:?\s*forerunner\.?\s*$").is_match(body) { return Ok(Some(crate::cards::demo::forerunner_ability())); }
    let mut p = P::new(body);
    let mut h = header(&mut p).ok_or("zone or keyword")?;
    // "Back Row (RC)/Hand": the row counts only for the circle
    if h.zones.iter().any(|z| z != "RC") {
        for c in &mut h.conds {
            if matches!(c, Cond::SelfMatches(f) if f.front.is_some() || f.circle.is_some() || f.side.is_some()) { *c = Cond::Any(vec![Cond::Not(Box::new(Cond::SelfOn(vec![Zone::RC]))), c.clone()]); }
        }
    }
    // "... If you have no face up cards in your damage, you may pay "[Soul-Blast 1]" for this cost.": said first
    let said_first;
    if let Some(c) = cached(r#"(?i)\bif ([^.\n]+?), you may pay "(\[[^"\n]+\])" for this (?:ability's )?cost\.\s*"#).captures(p.s) {
        let at = c.get(0).map_or(0..0, |m| m.range());
        said_first = format!("If {}, this cost may be paid with \"{}\". {}{}", &c[1], &c[2], &p.s[..at.start], &p.s[at.end..]);
        p.s = &said_first;
    }
    let mut ab = blank(kind, body);
    ab.once = h.once;
    ab.limit = if h.homare { Some("homare") } else { h.fight.then_some("fight") };
    ab.zones = h.zones.clone();
    if kind == AbilityKind::Cont { return cont(&mut p, h, ab).map(Some).ok_or("continuous effect"); }

    if kind == AbilityKind::Act {
        if let Some(l) = legion(&mut p, &h, body) { return l.map(Some); }
    }

    let mut cs = h.conds;
    let mut cost: Option<Cost> = None;
    // "If you persona rode this turn, this cost may be paid with "[Counter-Blast 1]"."
    let mut other_way: Option<Cost> = None;
    if cached(r"(?i)^if [^.]*, this (?:ability's )?cost (?:can|may) (?:also )?be paid with").is_match(p.s) {
        let read = (|| {
            p.m(r"if ")?;
            let v = conds(&mut p)?;
            if v.iter().any(needs_env) { return None; }
            p.m(r#"\s*,\s*this (?:ability's )?cost (?:can|may) (?:also )?be paid with "?"#)?;
            let mut c = if p.s.starts_with('[') { read_cost(&mut p)? } else { parse_cost_str(&p.m(r#"[^"\n]+"#)?[0])? };
            p.is(r#"\s*"?\s*\.?\s*"?\s*"#);
            c.when = v;
            Some(c)
        })();
        other_way = Some(read.ok_or("cost wording")?);
    }
    // "If you persona rode this turn, this cost is reduced by [Soul-Blast 1]."
    let mut cheaper: Option<(Vec<Cond>, String, usize)> = None;
    if cached(r"(?i)^if [^.]*, this cost is reduced by \[").is_match(p.s) {
        let read = (|| {
            p.m(r"if ")?;
            let v = conds(&mut p)?;
            if v.iter().any(needs_env) { return None; }
            let c = p.m(r"\s*,\s*this cost is reduced by \[(counter|soul|energy)-blast (\d+)\]\.\s*")?;
            Some((v, c[1].to_lowercase(), c[2].parse().ok()?))
        })();
        cheaper = Some(read.ok_or("cost wording")?);
    }
    let mut fx = Fx { dur: None, last_dur: None, last: None, chosen: false, event: false, subject: None, opp: false, column: false, fight: false };
    // old wording puts the cost first: "[Counter-Blast 1] When ..., you may pay the cost."
    let mut old_cost = false;
    if p.s.starts_with('[') && !cached(r"(?i)^\[(?:cost|stand|rest|legion|stride)\]").is_match(p.s) {
        cost = Some(read_cost(&mut p).ok_or("cost")?);
        old_cost = true;
        p.is(r"\s*[:,]?\s*");
    }
    #[cfg(test)]
    let mut when = String::new();
    if kind == AbilityKind::Auto {
        let t = trigger(&mut p).ok_or("timing")?;
        ab.on = Some(t.on.join("|"));
        ab.any = t.any;
        fx.event = t.about_other;
        if ab.zones.is_empty() { ab.zones = t.zones.iter().map(|s| s.to_string()).collect(); }
        #[cfg(test)]
        { when = format!("{:?}", t.when); }
        ab.filter = all_hold(t.when);
    }
    let (mut after, mut had) = (p.s, cs.len());
    if !leading_conds(&mut p, &mut cs) { return Err("condition"); }
    let mut split = old_cost && kind == AbilityKind::Act;
    if cost.is_none() && p.is(r"\[cost\]") {
        cost = Some(read_cost(&mut p).ok_or("cost")?);
        p.is(r"\s*,?\s*(?:and )?");
        (after, had, split) = (p.s, cs.len(), true);
        if !leading_conds(&mut p, &mut cs) { return Err("condition"); }
    }
    // "[cost], if A, do X. If B, do Y": A alone is not needed for all of it
    let split = split && cs.len() > had && cached(r"(?i)\. ?\n?(?:also, )?if ").is_match(p.s);
    let pays = p.is(r"you may pay the cost(?:[.,]?\.\s*if you do,?|,? and if you do,?|,? if you do,?|\.?)\s*");
    // an old-style cost on an AUTO without "you may pay the cost" is worded in a way we don't know
    if old_cost && kind == AbilityKind::Auto && !pays { return Err("cost wording"); }

    // "This ability cannot be used for the rest of that turn."
    let mut text = p.s.to_string();
    if let Some(m) = cached(r"(?i)\.?\s*this ability may only be used by a card with the same card name once a turn\.?").find(&text) {
        text.replace_range(m.range(), ".");
        ab.limit = Some("name");
    }
    if let Some(m) = cached(r"(?i)\.?\s*this ability is lost until end of this fight\.?\s*$").find(&text) {
        text.truncate(m.start());
        text.push('.');
        ab.limit = Some("fight");
    }
    if let Some(m) = cached(r"(?i)\.?\s*this ability cannot be used for the rest of (?:that|the) turn\.?\s*$").find(&text) {
        text.truncate(m.start());
        text.push('.');
        ab.once = true;
    }
    let fx_was = fx.clone();
    let (mut steps, mut left) = effect(&text, &mut fx);
    if split {
        let mut fx2 = fx_was;
        let (mut st, l) = effect(after, &mut fx2);
        if let Some(gate) = either_part(&st, l.as_deref(), after) {
            cs.truncate(had);
            cs.extend(gate);
            if let Some(i) = st.iter().position(|s| matches!(s, Step::ByHand(_))) { st.truncate(i + 1); }
            (steps, left) = (st, l);
        }
    }
    if left.as_ref().is_some_and(|l| !l.chars().any(char::is_alphabetic)) { left = None; }
    if steps.is_empty() && left.is_none() { return Err("effect"); }
    if let Some(ref l) = left { steps.push(Step::ByHand(put_back(l))); }
    if cost.is_some() { paid_words(&mut steps, &mut Vec::new()); }
    let left = by_hand(&steps);
    ab.optional = cost.is_some() && !first_only(&steps);
    if let Some(o) = other_way { match cost.as_mut() { Some(c) => c.or.push(o), None => return Err("cost wording") } }
    if let Some((v, kind, n)) = cheaper {
        let c = cost.as_mut().ok_or("cost wording")?;
        let mut less = c.clone();
        less.when = v;
        let part = match kind.as_str() { "counter" => &mut less.cb, "soul" => &mut less.sb, _ => &mut less.eb };
        if *part == 0 || !c.or.is_empty() { return Err("cost wording"); }
        *part = part.saturating_sub(n);
        c.or.push(less);
    }
    ab.cost = cost;
    ab.manual_note = left;
    ab.needs = cs.clone();
    ab.condition = all_hold(cs);
    if ab.zones.is_empty() {
        // "if this card is in your gauge, ..." only works there
        let there = ab.needs.iter().any(|c| matches!(c, Cond::SelfOn(v) if v[..] == [Zone::Gauge]));
        ab.zones = if there { vec!["gauge".into()] } else { vec!["VC".into(), "RC".into()] };
    }
    #[cfg(test)]
    READ.with(|r| r.borrow_mut().push((ab.text.clone(), format!("on={:?} when={when} any={} zones={:?} once={} limit={:?} cost={} if={:?}\n    DO {:?}\n    PAID {:?}", ab.on, ab.any, ab.zones, ab.once, ab.limit, ab.cost.as_ref().map(|c| c.display_text()).unwrap_or_default(), ab.needs, steps, ab.cost))));
    // a Song is turned face down when its ability has resolved (17.6.3)
    if !ab.any && ab.on.as_deref() == Some("sung") { steps.push(Step::Do(Target::This, Act::FaceUp(false))); }
    let steps = Arc::new(steps);
    ab.does = Some(steps.clone());
    ab.effect = Some(scripted(steps));
    Ok(Some(ab))
}

/// Seek Mate: [Legion 20000]"Blaster Blade Seeker" (rules 14.11).
fn legion(p: &mut P, h: &Header, body: &str) -> Option<Result<AbilityDef, &'static str>> {
    let d = p.is(r"\[d-legion\]\s*");
    if !d { p.m(r"\[legion\s*(\d+)\]\s*")?; }
    let Some(c) = p.m(NAMES) else { return Some(Err("legion mate")); };
    if !p.done() { return Some(Err("legion wording")); }
    let mate = CardFilter { names: quoted(&c[1]), ..Default::default() };
    let mut ab = blank(AbilityKind::Act, body);
    ab.zones = if h.zones.is_empty() { vec!["VC".into()] } else { h.zones.clone() };
    ab.text = format!("Legion with {}: return four cards from your drop zone to your deck, then search your deck for it.", c[1]);
    ab.needs = vec![Cond::CanLegion];
    if d {
        ab.text = format!("D-Legion with {}: return four cards from your drop zone (up to two trigger units) to your deck, then search your deck for it.", c[1]);
        let non = CardFilter { any_of: vec![CardFilter { kind: Some(Kind::NormalUnit), ..Default::default() }, CardFilter { kind: Some(Kind::Order), ..Default::default() }], ..Default::default() };
        let trig = |t| CardFilter { trigger: Some(t), ..Default::default() };
        let any = CardFilter { any_of: vec![non.any_of[0].clone(), non.any_of[1].clone(), trig(TriggerType::Crit), trig(TriggerType::Draw), trig(TriggerType::Front), trig(TriggerType::Stand)], ..Default::default() };
        ab.needs.push(count(Side::Me, Zone::Drop, non, Cmp::Ge, 2));
        ab.needs.push(count(Side::Me, Zone::Drop, any, Cmp::Ge, 4));
    }
    ab.condition = all_hold(ab.needs.clone());
    ab.effect = Some(AbilityEffect::Scripted(Arc::new(move |ctx: &mut AbilityCtx| {
        let (me, src) = (ctx.me_idx, ctx.card_uid);
        if let Some(ref mut g) = ctx.game_mut { let _ = g.seek_mate(me, src, &mate, d); }
    })));
    Some(Ok(ab))
}


fn body_is_lord(t: &str) -> bool { cached(r"(?i)\blord\b").is_match(t) }

#[cfg(test)]
mod tests {
    /// Every thread that read cards used to leave its patterns behind, about 100 MB: each import
    /// of cards and each online match one hosts is a thread of its own.
    #[test]
    fn a_thread_hands_its_patterns_on() {
        let seen: std::collections::HashSet<usize> = (0..40).map(|_| std::thread::spawn(|| super::cached("handed on") as *const _ as usize).join().unwrap()).collect();
        assert!(seen.len() < 40, "one set for every thread");
    }
}
