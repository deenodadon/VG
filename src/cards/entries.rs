//! Cards with an entry of their own. The game reads what a card does from its printed text. Where
//! that does not work (a misprint, a wording of its own, a sentence that can be read in two ways),
//! the card has an entry in entries.txt: its effect once more, put into words the reader knows,
//! written and checked by hand. The game goes by the entry; what the player sees is still the
//! printed text.
//!
//! entries.txt: "= name | the numbers of all its printings", then one ability per line. Lines that
//! start with "#" are notes.
//! entries.lock: how the reader understands every entry. A change to the reader that alters a
//! finished card fails a test, so it is looked at before it goes out. If the new reading is right:
//! `BLESS=1 cargo test entries` writes the file anew.

use std::collections::HashMap;
use std::sync::OnceLock;

pub struct Entry {
    /// for those who read entries.txt, and for what the tests tell
    #[cfg_attr(not(test), allow(dead_code))]
    pub name: &'static str,
    pub numbers: Vec<&'static str>,
    pub text: String,
}

pub fn all() -> &'static [Entry] {
    static E: OnceLock<Vec<Entry>> = OnceLock::new();
    E.get_or_init(|| {
        let mut v: Vec<Entry> = Vec::new();
        for l in include_str!("entries.txt").lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
            if let Some((name, numbers)) = l.strip_prefix("= ").and_then(|h| h.rsplit_once(" | ")) {
                v.push(Entry { name, numbers: numbers.split_whitespace().collect(), text: String::new() });
            } else if let Some(e) = v.last_mut() {
                if !e.text.is_empty() { e.text.push('\n'); }
                e.text.push_str(l);
            }
        }
        v
    })
}

/// What the card with this number does, if it has an entry.
pub fn of(number: &str) -> Option<&'static str> {
    static BY_NUMBER: OnceLock<HashMap<&str, &str>> = OnceLock::new();
    BY_NUMBER.get_or_init(|| all().iter().flat_map(|e| e.numbers.iter().map(|n| (*n, e.text.as_str()))).collect()).get(number).copied()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cards::{textparse, CardDef};
    use std::collections::HashSet;

    /// Every printing of a card with an entry goes by it, and no other card does.
    #[test]
    fn entries_know_their_cards() {
        let ix = crate::cards::index::shipped_index();
        let mut seen = HashSet::new();
        for e in all() {
            let key = |n: &str| { assert!(ix.by_id.contains_key(n), "{}: {n} is not in the card list", e.name); ix.card_key(n, "", None) };
            let card = key(e.numbers[0]);
            for n in &e.numbers {
                assert_eq!(key(n), card, "{}: {n} is another card", e.name);
                assert!(seen.insert(*n), "{n} is there twice");
                assert_eq!(ix.cards[ix.by_id[*n]].record.name, e.name, "{n}");
            }
            let missing: Vec<&str> = ix.cards.iter().map(|c| c.record.id.as_str()).filter(|n| !e.numbers.contains(n) && key(n) == card).collect();
            assert!(missing.is_empty(), "{}: also printed as {}", e.name, missing.join(" "));
        }
    }

    /// Nothing in an entry is left to the player, and all are read the way they were checked.
    #[test]
    fn entries_are_understood() {
        let ix = crate::cards::index::shipped_index();
        let mut now = String::new();
        for e in all() {
            let mut r = ix.cards[ix.by_id[e.numbers[0]]].record.clone();
            r.text.clear();
            textparse::READ.with(|x| x.borrow_mut().clear());
            let d = CardDef::from_record(r);
            let report = d.text_report.clone().unwrap_or_default();
            assert!(report.partial + report.none == 0, "{}: {:#?}", e.name, report.notes);
            assert!(d.order.is_none() || textparse::order_is_full(&e.text), "{}: {}", e.name, textparse::order_stuck());
            now += &format!("= {} | {}\n", e.name, e.numbers[0]);
            for (_, read) in textparse::READ.with(|x| x.borrow().clone()) { now += &plain(&read); now.push('\n'); }
            let rules = plain(&format!("RULES {:?}", d.rules));
            if rules != "RULES CardRules { }" { now += &rules; now.push('\n'); }
            if let Some(o) = &d.order { now += &plain(&format!("ORDER cost={:?} if={:?} DO {:?}", o.cost, o.needs, o.does)); now.push('\n'); }
        }
        const LOCK: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/src/cards/entries.lock");
        if std::env::var("BLESS").is_ok() { std::fs::write(LOCK, &now).unwrap(); }
        let then = std::fs::read_to_string(LOCK).unwrap_or_default();
        let (mut a, mut b) = (then.lines(), now.lines());
        let mut card = "";
        loop {
            let (x, y) = (a.next(), b.next());
            if let Some(n) = y.filter(|y| y.starts_with("= ")) { card = n; }
            assert_eq!(x, y, "{card} is read differently now. If that is right: BLESS=1 cargo test entries");
            if x.is_none() { break; }
        }
    }

    /// A reading without what is not said: a new field somewhere must not change them all.
    fn plain(read: &str) -> String {
        let nothing = regex::Regex::new(r"\b\w+: (?:false|None|0|\[\]|StatMods \{ \}|CardFilter \{ \}|CallSpot \{ \})(?:, | \})").unwrap();
        let mut s = read.split_whitespace().collect::<Vec<_>>().join(" ");
        loop {
            let t = nothing.replace_all(&s, |c: &regex::Captures| if c[0].ends_with('}') { "}" } else { "" }).replace(", }", " }").replace("{ }", "{}").replace("{}", "{ }");
            if t == s { return s; }
            s = t;
        }
    }
}
