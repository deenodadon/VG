use crate::cards::index::name_key;
use crate::cards::{CardDb, CardDef, CardType, Format, Series, TriggerType};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

pub const DECKS_DIR: &str = "data/decks";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeckList {
    pub name: String,
    pub format: Format,
    #[serde(default)]
    pub ride: Vec<String>,
    #[serde(default)]
    pub main: Vec<String>,
    #[serde(default)]
    pub g: Vec<String>,
    /// Premium: the grade 0 of the main deck that every game with this deck starts with.
    /// See `starter()`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub starter: Option<String>,
}

impl DeckList {
    pub fn empty(format: Format) -> Self {
        DeckList { name: "New Deck".into(), format, ride: Vec::new(), main: Vec::new(), g: Vec::new(), starter: None }
    }

    pub fn is_empty(&self) -> bool {
        self.ride.is_empty() && self.main.is_empty() && self.g.is_empty()
    }

    /// Is this the same deck, whatever cards it has now? Decks of one name in Standard and in
    /// Premium are two decks.
    pub fn is(&self, other: &DeckList) -> bool {
        (&self.name, self.format) == (&other.name, other.format)
    }

    /// Premium is played without a ride deck: the first vanguard comes out of the main deck.
    pub fn has_ride_deck(&self) -> bool {
        self.format != Format::Premium
    }

    /// Decks from before the game knew that: their ride cards are cards of the main deck, and
    /// the grade 0 among them still is the first vanguard. The Energy Generator that deck lists
    /// name is left out: the game gives every player one by itself.
    pub fn tidy(mut self, db: &CardDb) -> Self {
        for list in [&mut self.ride, &mut self.main, &mut self.g] { list.retain(|id| db.get(id).is_none_or(|d| d.card_type != CardType::Crest)); }
        // a few cards were listed as G units and are none, or the other way round
        let is_g = |id: &String| db.get(id).map(|d| d.card_type == CardType::G);
        let (units, g): (Vec<String>, Vec<String>) = self.g.into_iter().partition(|id| is_g(id) == Some(false));
        let (strides, main): (Vec<String>, Vec<String>) = self.main.into_iter().partition(|id| is_g(id) == Some(true));
        (self.main, self.g) = (main, g);
        self.main.extend(units);
        self.g.extend(strides);
        if !self.has_ride_deck() && !self.ride.is_empty() {
            let first = self.ride.iter().find(|id| db.get(id).is_some_and(CardDef::can_start)).cloned();
            self.starter = self.starter.take().or(first);
            self.main.append(&mut self.ride);
        }
        self
    }

    /// The first vanguard the player has chosen for this deck. Without one, the game asks.
    pub fn starter(&self) -> Option<&String> {
        self.starter.as_ref().filter(|id| !self.has_ride_deck() && self.main.contains(id))
    }
}

fn expand(entries: &[(&str, usize)]) -> Vec<String> {
    let mut out = Vec::new();
    for &(id, n) in entries {
        for _ in 0..n {
            out.push(id.to_string());
        }
    }
    out
}

pub fn preset_decks() -> Vec<DeckList> {
    vec![
        DeckList {
            name: "Flame Empire (Force)".into(),
            format: Format::Standard,
            ride: vec!["FE-001", "FE-002", "FE-003", "FE-004"]
                .into_iter()
                .map(String::from)
                .collect(),
            main: expand(&[
                ("FE-004", 3), ("FE-010", 4), ("FE-003", 3), ("FE-005", 4), ("FE-006", 4),
                ("FE-002", 3), ("FE-007", 4), ("FE-008", 4), ("FE-009", 4),
                ("FE-011", 4), ("FE-012", 4), ("FE-013", 4), ("FE-014", 3), ("FE-015", 1), ("FE-001", 1),
            ]),
            g: Vec::new(),
            starter: None,
        },
        DeckList {
            name: "Radiant Sanctuary (Protect)".into(),
            format: Format::Standard,
            ride: vec!["RS-001", "RS-002", "RS-003", "RS-004"]
                .into_iter()
                .map(String::from)
                .collect(),
            main: expand(&[
                ("RS-004", 3), ("RS-009", 4), ("RS-003", 3), ("RS-005", 4), ("RS-010", 4),
                ("RS-002", 3), ("RS-006", 4), ("RS-007", 4), ("RS-008", 4),
                ("RS-011", 4), ("RS-012", 4), ("RS-013", 4), ("RS-014", 3), ("RS-015", 1), ("RS-001", 1),
            ]),
            g: Vec::new(),
            starter: None,
        },
        DeckList {
            name: "Stormfang (Stride)".into(),
            format: Format::Premium,
            ride: Vec::new(),
            main: expand(&[
                ("SF-001", 4), ("SF-002", 4), ("SF-007", 4), ("SF-003", 4), ("SF-009", 2),
                ("SF-004", 4), ("SF-005", 4), ("SF-006", 4), ("SF-008", 4),
                ("SF-011", 4), ("SF-012", 4), ("SF-013", 4), ("SF-014", 4),
            ]),
            g: expand(&[("SF-G01", 4), ("SF-G02", 4), ("SF-G03", 4)]),
            starter: Some("SF-001".into()),
        },
        DeckList {
            name: "Moonlit Troupe (Stride)".into(),
            format: Format::Premium,
            ride: Vec::new(),
            main: expand(&[
                ("MT-001", 4), ("MT-002", 4), ("MT-007", 4), ("MT-003", 4), ("MT-009", 2),
                ("MT-004", 4), ("MT-005", 4), ("MT-006", 4), ("MT-008", 4),
                ("MT-011", 4), ("MT-012", 4), ("MT-013", 4), ("MT-014", 4),
            ]),
            g: expand(&[("MT-G01", 4), ("MT-G02", 4), ("MT-G03", 4)]),
            starter: Some("MT-001".into()),
        },
    ]
}

/// The saved decks and their files.
fn deck_files(dir: &Path) -> Vec<(PathBuf, DeckList)> {
    let Ok(entries) = fs::read_dir(dir) else { return Vec::new() };
    let mut files: Vec<PathBuf> = entries.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "json")).collect();
    files.sort();
    files.into_iter().filter_map(|p| Some((serde_json::from_str(&fs::read_to_string(&p).ok()?).ok()?, p))).map(|(d, p)| (p, d)).collect()
}

pub fn load_custom_decks(db: &CardDb) -> Vec<DeckList> {
    let mut decks: Vec<DeckList> = deck_files(Path::new(DECKS_DIR)).into_iter().map(|(_, d)| d.tidy(db)).collect();
    decks.sort_by_key(|d| (d.name.to_lowercase(), d.name.clone(), d.format != Format::Standard));
    decks
}

/// A file name for a deck that has none yet. Different names can come to the same file name
/// ("A!" and "A?", on Windows also "a" and "A"), and Windows keeps some names for itself.
fn free_file(dir: &Path, name: &str) -> PathBuf {
    let mut file: String = name.chars().map(|c| if c.is_alphanumeric() || c == '-' { c } else { '_' }).take(50).collect();
    let low = file.to_lowercase();
    let device = ["con", "prn", "aux", "nul"].contains(&low.as_str()) || low.len() == 4 && (low.starts_with("com") || low.starts_with("lpt"));
    if file.is_empty() || device { file.insert_str(0, "deck_"); }
    let mut path = dir.join(format!("{}.json", file));
    let mut n = 2;
    while path.exists() {
        path = dir.join(format!("{}_{}.json", file, n));
        n += 1;
    }
    path
}

/// Save a deck in its own file. A deck of the same name and format is replaced, no other one.
pub fn save_deck(deck: &DeckList) -> Result<String, String> {
    save_deck_in(Path::new(DECKS_DIR), deck)
}

fn save_deck_in(dir: &Path, deck: &DeckList) -> Result<String, String> {
    let own = deck_files(dir).into_iter().find(|(_, d)| d.is(deck)).map(|(p, _)| p);
    let path = own.unwrap_or_else(|| free_file(dir, &deck.name));
    let json = serde_json::to_string_pretty(deck).map_err(|e| e.to_string())?;
    crate::files::write_whole(&path, &json)?;
    Ok(path.to_string_lossy().to_string())
}

pub fn delete_deck(deck: &DeckList) -> Result<(), String> {
    delete_deck_in(Path::new(DECKS_DIR), deck)
}

fn delete_deck_in(dir: &Path, deck: &DeckList) -> Result<(), String> {
    match deck_files(dir).into_iter().find(|(_, d)| d.is(deck)) {
        Some((path, _)) => fs::remove_file(path).map_err(|e| e.to_string()),
        None => Ok(()),
    }
}

pub fn parse_deck_text(name: &str, format: Format, text: &str, db: &CardDb) -> (DeckList, Vec<String>) {
    let mut deck = DeckList {
        name: name.to_string(),
        format,
        ride: Vec::new(),
        main: Vec::new(),
        g: Vec::new(),
        starter: None,
    };
    // the copies of the starter that the list does not count as cards of its main deck
    let mut apart = 0;
    let mut in_main = false;
    let mut section = "main";
    let mut errs = Vec::new();
    for line in text.lines() {
        let l = line.trim();
        let low = l.to_lowercase();
        if l.is_empty() || low.starts_with("--") || low.starts_with('#') {
            continue;
        }
        // the name of a card can look like a heading, or start with a number
        let whole = db.find_by_name_or_id(l, format);
        let heading = |words: &[&str]| whole.is_none() && words.iter().any(|w| low.starts_with(w));
        if heading(&["ride"]) {
            section = "ride";
        } else if heading(&["starter vanguard", "starting vanguard", "first vanguard"]) {
            section = "starter";
            in_main = low.contains("of the main deck");
        } else if heading(&["main"]) {
            section = "main";
        } else if heading(&["g deck", "gdeck", "g zone"]) {
            section = "g";
        } else {
            // nobody means a million copies
            let number = l.split_once(char::is_whitespace).filter(|_| whole.is_none());
            let number = number.and_then(|(first, tail)| Some((first.trim_end_matches(['x', 'X']).parse::<usize>().ok()?.min(60), tail.trim())));
            let (count, rest) = number.unwrap_or((1, l));
            if let Some(id) = db.find_by_name_or_id(rest, format) {
                if section == "starter" {
                    // it is one card: what follows without another heading is the main deck
                    section = "main";
                    if db.get(&id).is_some_and(CardDef::can_start) {
                        deck.starter = Some(id);
                        apart = if in_main { 0 } else { count };
                        continue;
                    }
                    errs.push(format!("{} is not a grade 0 unit, so it cannot be the starter vanguard", rest));
                }
                for _ in 0..count {
                    match section {
                        "ride" => deck.ride.push(id.clone()),
                        "g" => deck.g.push(id.clone()),
                        _ => deck.main.push(id.clone()),
                    }
                }
            } else {
                errs.push(format!("Unknown card: {}", rest));
            }
        }
    }
    let mut deck = deck.tidy(db);
    if let Some(id) = deck.starter.clone() {
        let ride = deck.has_ride_deck();
        let listed = deck.main.contains(&id) || deck.ride.contains(&id);
        let copies = if !listed { apart.max(1) } else if ride { 0 } else { apart };
        let list = if ride { &mut deck.ride } else { &mut deck.main };
        list.splice(0..0, std::iter::repeat_n(id, copies));
        if ride { deck.starter = None; }
    }
    (deck, errs)
}

pub fn export_deck_text(deck: &DeckList) -> String {
    let mut out = Vec::new();
    let write_section = |title: &str, ids: &[String], out: &mut Vec<String>| {
        if ids.is_empty() {
            return;
        }
        out.push(title.to_string());
        let mut counts: Vec<(String, usize)> = Vec::new();
        for id in ids {
            if let Some(entry) = counts.iter_mut().find(|(k, _)| k == id) {
                entry.1 += 1;
            } else {
                counts.push((id.clone(), 1));
            }
        }
        for (id, n) in counts {
            out.push(format!("{} {}", n, id));
        }
        out.push(String::new());
    };
    write_section("Starter Vanguard (one of the main deck)", &deck.starter().cloned().into_iter().collect::<Vec<_>>(), &mut out);
    write_section("Ride Deck", &deck.ride, &mut out);
    write_section("Main Deck", &deck.main, &mut out);
    write_section("G Deck", &deck.g, &mut out);
    out.join("\n")
}

pub fn validate_deck(deck: &DeckList, db: &CardDb) -> Vec<String> {
    let mut errs = Vec::new();
    if deck.main.len() != 50 {
        errs.push(format!("Main deck must be exactly 50 cards (has {}).", deck.main.len()));
    }
    if deck.format == Format::Standard && deck.ride.len() < 4 {
        errs.push(format!("Standard requires a ride deck of 4+ cards (has {}).", deck.ride.len()));
    } else if deck.format == Format::Standard {
        // a few cards have a ride deck of their own kind
        let ride: Vec<&CardDef> = deck.ride.iter().filter_map(|id| db.get(id)).collect();
        let own_kind = ride.iter().any(|d| ["griphosid", "sephirosid", "trainingequipment", "gacharedora"].contains(&name_key(&d.name).as_str()) || d.nation.to_lowercase().contains("buddyfight"));
        let mut grades: Vec<String> = ride.iter().map(|d| if d.card_type == CardType::Unit { d.grade.to_string() } else { d.name.clone() }).collect();
        grades.sort();
        if !own_kind && ride.len() == deck.ride.len() && grades != ["0", "1", "2", "3"] {
            errs.push(format!("The ride deck is one unit each of grade 0, 1, 2 and 3 (has: {}).", grades.join(", ")));
        }
    }
    if !deck.has_ride_deck() && !deck.ride.is_empty() {
        errs.push("Premium is played without a ride deck.".into());
    }
    if deck.g.len() > 16 {
        errs.push(format!("G deck must be 16 cards or less (has {}).", deck.g.len()));
    }

    // the marks on the cards say which formats they are for
    let not_allowed: BTreeSet<String> = deck.main.iter().chain(&deck.ride).chain(&deck.g)
        .filter_map(|id| db.get(id))
        .filter_map(|d| d.series.filter(|s| !s.allowed_in(deck.format)).map(|s| format!("{} ({})", d.name, s.tag())))
        .collect();
    if !not_allowed.is_empty() {
        const SHOWN: usize = 4;
        let mut list = not_allowed.iter().take(SHOWN).cloned().collect::<Vec<_>>().join(", ");
        if not_allowed.len() > SHOWN { list.push_str(&format!(" and {} more", not_allowed.len() - SHOWN)); }
        errs.push(format!("{} is for cards of the D series only. Not allowed: {}.", deck.format.label(), list));
    }

    let mut names: BTreeMap<String, Vec<&CardDef>> = BTreeMap::new();
    let mut trig = 0usize;
    let mut heal = 0usize;
    let mut over = 0usize;
    let mut sent = 0usize;
    let (mut regalis, mut aces) = (0usize, 0usize);

    for id in deck.main.iter().chain(deck.ride.iter()) {
        if let Some(d) = db.get(id) {
            // one that is "also regarded as" another card counts as a copy of that one too
            let own: BTreeSet<String> = d.rules.more_names.iter().chain([&d.name]).map(|n| name_key(n)).collect();
            for name in own { names.entry(name).or_default().push(d); }
            regalis += usize::from(d.rules.regalis);
            aces += usize::from(d.rules.ace);
            if let Some(t) = d.trigger {
                trig += 1;
                if t == TriggerType::Heal {
                    heal += 1;
                }
                if t == TriggerType::Over {
                    over += 1;
                }
            }
            if d.sentinel {
                sent += 1;
            }
            if d.card_type == CardType::G {
                errs.push(format!("{} is a G unit and belongs in the G deck.", d.name));
            }
        }
    }
    let missing: BTreeSet<&String> = deck.main.iter().chain(&deck.ride).chain(&deck.g).filter(|id| db.get(id).is_none()).collect();
    for id in missing { errs.push(format!("The data of card {} is missing.", id)); }

    for (name, cards) in &names {
        let max = most(cards);
        if cards.len() > max { errs.push(too_many(name, cards, max, "")); }
    }
    if trig != 16 {
        errs.push(format!("Must have exactly 16 triggers (has {}).", trig));
    }
    if heal > 4 {
        errs.push(format!("At most 4 heal triggers (has {}).", heal));
    }
    if over > 1 {
        errs.push(format!("At most 1 over trigger (has {}).", over));
    }
    if sent > 4 {
        errs.push(format!("At most 4 sentinels (has {}).", sent));
    }
    if regalis > 1 {
        errs.push(format!("At most 1 Regalis Piece (has {}).", regalis));
    }
    if aces > 1 {
        errs.push(format!("At most 1 Ace Unit (has {}).", aces));
    }

    let mut g_names: BTreeMap<String, Vec<&CardDef>> = BTreeMap::new();
    for id in &deck.g {
        if let Some(d) = db.get(id) {
            if d.card_type != CardType::G {
                errs.push(format!("{} is not a G unit.", d.name));
            }
            g_names.entry(name_key(&d.name)).or_default().push(d);
        }
    }
    for (name, cards) in g_names.iter().filter(|c| c.1.len() > most(c.1)) { errs.push(too_many(name, cards, most(cards), " in the G deck")); }

    errs
}

/// How many cards of one name a deck may have: four, or what is printed on them. "You may only
/// have one ..." goes before anything that allows more.
fn most(cards: &[&CardDef]) -> usize {
    let own = || cards.iter().map(|d| d.rules.max_copies.unwrap_or(4).max(1));
    own().min().filter(|n| *n < 4).or(own().max()).unwrap_or(4)
}

/// The rules count by name alone (8.1.5.1: "even if the rest of the information is
/// different"), so the OG and the V card of one name share the limit. Say so if that is why.
fn too_many(key: &str, cards: &[&CardDef], max: usize, place: &str) -> String {
    let (own, others): (Vec<&CardDef>, Vec<&CardDef>) = cards.iter().partition(|d| name_key(&d.name) == key);
    if !others.is_empty() {
        let as_name = own.first().map(|d| d.name.clone()).or_else(|| others[0].rules.more_names.iter().find(|n| name_key(n) == key).cloned()).unwrap_or_default();
        let names: BTreeSet<&str> = others.iter().map(|d| d.name.as_str()).collect();
        return format!("{} cards count as {}{}, because {} does too: the rules allow {}.", cards.len(), as_name, place, names.into_iter().collect::<Vec<_>>().join(" and "), max);
    }
    let mut series: BTreeMap<Option<Series>, usize> = BTreeMap::new();
    for d in cards { *series.entry(d.series).or_insert(0) += 1; }
    if series.len() < 2 { return format!("More than {} {} of {}{} ({}).", max, if max == 1 { "copy" } else { "copies" }, cards[0].name, place, cards.len()); }
    let parts: Vec<String> = series.iter().map(|(s, n)| format!("{} {}", n, s.map_or("other", Series::tag))).collect();
    format!("{} cards named {}{} ({}): the rules allow {} of one name, all series together.", cards.len(), cards[0].name, place, parts.join(" + "), max)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> CardDb {
        let mut cards: BTreeMap<String, CardDef> = crate::cards::demo::all_demo_cards().into_iter().map(|c| (c.id.clone(), c)).collect();
        for (id, name) in [("TD12/001EN", "Daikaiser"), ("D-VS01/043EN", "Daikaiser"), ("DZ-BT09/008EN", "Daikaiser"), ("BT01/001EN", "Old King"), ("D-BT05/001EN", "New King")] {
            let r = serde_json::from_value(serde_json::json!({"id": id, "name": name, "grade": 3, "power": 13000})).unwrap();
            cards.insert(id.into(), CardDef::from_record(r));
        }
        CardDb { cards }
    }

    /// One of the decks of the game, with other cards for some of its own.
    fn deck(format: Format, cards: &[(&str, usize)]) -> DeckList {
        let mut d = preset_decks().into_iter().find(|d| d.format == format).unwrap();
        let new = expand(cards);
        // the grade 3 and 2 units, so that the triggers stay
        let (from, _) = d.main.iter().enumerate().find(|(_, id)| matches!(id.as_str(), "FE-010" | "SF-002")).unwrap();
        for (i, id) in new.into_iter().enumerate() { d.main[from + i] = id; }
        d
    }

    #[test]
    fn names_count_over_all_series() {
        let db = db();
        let told = |d: &DeckList| validate_deck(d, &db).join(" ");
        assert_eq!(told(&deck(Format::Premium, &[("TD12/001EN", 4)])), "");
        assert_eq!(told(&deck(Format::Premium, &[("TD12/001EN", 5)])), "More than 4 copies of Daikaiser (5).");
        assert_eq!(told(&deck(Format::Premium, &[("TD12/001EN", 4), ("D-VS01/043EN", 2)])), "6 cards named Daikaiser (4 OG + 2 V): the rules allow 4 of one name, all series together.");
    }

    /// "This card is also regarded as X": it counts as an X as well (8.1.5.2). And there is
    /// one Regalis Piece in a deck.
    #[test]
    fn cards_with_two_names_count_for_both() {
        let mut db = db();
        for (id, name, text) in [
            ("DZ-BT09/009EN", "Christmas Daikaiser", "[CONT]:This card is also regarded as \"Daikaiser\".\n[CONT](VC):This unit is also regarded as \"New King\"."),
            ("DZ-BT09/010EN", "Big Wish", "[Regalis Piece] (You may only have one)\nDraw a card."),
        ] {
            db.cards.insert(id.into(), CardDef::from_record(serde_json::from_value(serde_json::json!({"id": id, "name": name, "grade": 3, "power": 13000, "text": text})).unwrap()));
        }
        let told = |cards: &[(&str, usize)]| validate_deck(&deck(Format::Standard, cards), &db).join(" ");
        assert_eq!(told(&[("DZ-BT09/008EN", 2), ("DZ-BT09/009EN", 2)]), "");
        assert_eq!(told(&[("DZ-BT09/008EN", 2), ("DZ-BT09/009EN", 3)]), "5 cards count as Daikaiser, because Christmas Daikaiser does too: the rules allow 4.");
        assert_eq!(told(&[("D-BT05/001EN", 4), ("DZ-BT09/009EN", 4)]), "", "only on the vanguard circle");
        assert_eq!((told(&[("DZ-BT09/010EN", 1)]), told(&[("DZ-BT09/010EN", 2)])), (String::new(), "At most 1 Regalis Piece (has 2).".into()));
    }

    /// "You may only have one ... in a deck", "... up to two ...", one [Ace Unit] of all, and one of
    /// a G unit in the G deck.
    #[test]
    fn printed_limits_count() {
        let mut db = db();
        for (id, name, grade, kind, text) in [
            ("T/1", "Sanctitude", 0, "unit", "[CONT]:Sentinel\n[CONT]:You may only have one \"Sanctitude\" in a deck."),
            ("T/2", "Dance, \"Sairei\"", 2, "unit", "[CONT]:You may only have up to two \"Dance, \"Sairei\"\" in a deck."),
            ("T/3", "Miqdard", 2, "unit", "[Ace Unit] (You may only have one Ace Unit in a deck)\n[CONT](RC):During your turn, this unit gets [Power] +5000."),
            ("T/4", "Valack", 3, "unit", "[Ace Unit] (You may only have one Ace Unit in a deck)"),
            ("T/5", "Harmonics", 4, "g", "[CONT]:You may only have one \"Harmonics\" G Unit in a G deck."),
            ("T/6", "Sailor", 1, "unit", "[CONT]:You may have up to sixteen cards named \"Sailor\" in your deck."),
        ] {
            db.cards.insert(id.into(), CardDef::from_record(serde_json::from_value(serde_json::json!({"id": id, "name": name, "grade": grade, "power": 9000, "card_type": kind, "text": text})).unwrap()));
        }
        let told = |cards: &[(&str, usize)]| validate_deck(&deck(Format::Premium, cards), &db).join(" ");
        assert_eq!((told(&[("T/1", 1)]), told(&[("T/1", 2)])), (String::new(), "More than 1 copy of Sanctitude (2).".into()));
        assert_eq!((told(&[("T/2", 2)]), told(&[("T/2", 3)])), (String::new(), "More than 2 copies of Dance, \"Sairei\" (3).".into()));
        assert_eq!((told(&[("T/3", 1)]), told(&[("T/3", 1), ("T/4", 1)])), (String::new(), "At most 1 Ace Unit (has 2).".into()));
        assert_eq!(told(&[("T/6", 8)]), "");
        let g_deck = |n| { let mut d = deck(Format::Premium, &[]); d.g = vec!["T/5".into(); n]; validate_deck(&d, &db).join(" ") };
        assert_eq!((g_deck(1), g_deck(2)), (String::new(), "More than 1 copy of Harmonics in the G deck (2).".into()));
    }

    /// Decks saved while the card list still had these cards wrong.
    #[test]
    fn cards_move_to_where_they_belong() {
        let mut db = db();
        for (id, kind) in [("D-TB02/SP05EN", "g"), ("BCS2022/VGP06EN", "unit"), ("DZ-PS01/TI01EN", "order"), ("G-BT01/001EN", "g")] {
            db.cards.insert(id.into(), CardDef::from_record(serde_json::from_value(serde_json::json!({"id": id, "name": id, "grade": 4, "power": 15000, "card_type": kind})).unwrap()));
        }
        let ids = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let d = DeckList { main: ids(&["FE-005", "BCS2022/VGP06EN", "DZ-PS01/TI01EN", "XX/404EN"]), g: ids(&["D-TB02/SP05EN", "G-BT01/001EN", "XX/405EN"]), ..DeckList::empty(Format::Premium) };
        let d = d.tidy(&db);
        assert_eq!(d.main, ["FE-005", "XX/404EN", "D-TB02/SP05EN"], "the ticket is no card of a deck; an unknown card stays");
        assert_eq!(d.g, ["G-BT01/001EN", "XX/405EN", "BCS2022/VGP06EN"]);
        assert_eq!(d.clone().tidy(&db), d);
    }

    #[test]
    fn a_ride_deck_has_one_unit_of_each_grade() {
        let mut db = db();
        for (id, name, kind) in [("D-BT09/097EN", "Griphosid", "unit"), ("BCS2425/VGS03", "Energy Generator", "crest")] {
            db.cards.insert(id.into(), CardDef::from_record(serde_json::from_value(serde_json::json!({"id": id, "name": name, "grade": 0, "power": 5000, "card_type": kind})).unwrap()));
        }
        let told = |ride: &[&str]| {
            let mut d = preset_decks().remove(0);
            d.main[0] = "FE-005".into();
            d.ride = ride.iter().map(|s| s.to_string()).collect();
            validate_deck(&d.tidy(&db), &db).into_iter().filter(|e| e.contains("ride deck")).collect::<Vec<_>>().join(" ")
        };
        assert_eq!(told(&["FE-001", "FE-002", "FE-003", "FE-004"]), "");
        assert_eq!(told(&["FE-004", "FE-003", "BCS2425/VGS03", "FE-002", "FE-001"]), "", "the game brings the Energy Generator itself");
        assert_eq!(told(&["FE-002", "FE-002", "FE-003", "FE-004"]), "The ride deck is one unit each of grade 0, 1, 2 and 3 (has: 1, 1, 2, 3).");
        assert_eq!(told(&["FE-001", "FE-002", "FE-003"]), "Standard requires a ride deck of 4+ cards (has 3).");
        assert_eq!(told(&["D-BT09/097EN", "FE-010", "FE-010", "FE-010", "FE-010"]), "", "it has a ride deck of its own kind");
    }

    /// Two decks never share a file, and saving or deleting one leaves the others alone.
    #[test]
    fn every_deck_has_its_own_file() {
        let dir = std::env::temp_dir().join(format!("vg_decks_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let new = |name: &str, format: Format, card: &str| DeckList { name: name.into(), main: vec![card.into()], ..DeckList::empty(format) };
        let mut all = Vec::new();
        for name in ["Daikaiser", "daikaiser", "Daikaiser!", "Daikaiser?", "CON", "com1", "", "カイザー", &"long ".repeat(80)] {
            for format in [Format::Standard, Format::Premium] {
                let d = new(name, format, "A");
                save_deck_in(&dir, &d).unwrap();
                all.push(d);
            }
        }
        let files = || { let mut v: Vec<String> = deck_files(&dir).iter().map(|f| f.0.file_name().unwrap().to_string_lossy().to_string()).collect(); v.sort(); v };
        assert_eq!((files().len(), deck_files(&dir).len()), (18, 18));
        // Windows makes no difference between "a.json" and "A.json", and has no file "con.json"
        let low: BTreeSet<String> = files().iter().map(|f| f.to_lowercase()).collect();
        assert!(!low.contains("con.json") && !low.contains("com1.json"), "{:?}", low);
        // the same deck with other cards: its file is written again
        save_deck_in(&dir, &new("Daikaiser", Format::Premium, "B")).unwrap();
        let cards = |d: &DeckList| deck_files(&dir).into_iter().filter(|(_, x)| x.is(d)).map(|(_, x)| x.main.join(" ")).collect::<Vec<_>>();
        assert_eq!((files().len(), cards(&all[0]), cards(&all[1]), cards(&all[2])), (18, vec!["A".to_string()], vec!["B".to_string()], vec!["A".to_string()]));
        delete_deck_in(&dir, &all[1]).unwrap();
        assert_eq!((files().len(), cards(&all[0]).len(), cards(&all[1]).len()), (17, 1, 0));
        assert!(delete_deck_in(&dir, &all[1]).is_ok(), "it is gone already");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn deck_text_with_odd_names_and_numbers() {
        let mut db = db();
        for name in ["Rider of Storms", "Main Battle Tank", "7 Seas Sailor"] {
            db.cards.insert(name.into(), CardDef::from_record(serde_json::from_value(serde_json::json!({"id": name, "name": name, "grade": 1})).unwrap()));
        }
        let (d, errs) = parse_deck_text("x", Format::Standard, "Ride Deck:\n1 FE-001\nMain Deck (50)\nRider of Storms\n2x Main Battle Tank\n7 Seas Sailor\n3 7 Seas Sailor\n99999999 FE-005\n1 Energy Generator\n", &db);
        assert_eq!(errs, Vec::<String>::new());
        let count = |id: &str| d.main.iter().filter(|x| *x == id).count();
        assert_eq!((d.ride.len(), count("Rider of Storms"), count("Main Battle Tank"), count("7 Seas Sailor"), count("FE-005"), d.main.len()), (1, 1, 2, 4, 60, 67));
    }

    #[test]
    fn standard_takes_d_cards_only() {
        let db = db();
        let told = |d: &DeckList| validate_deck(d, &db).join(" ");
        assert_eq!(told(&deck(Format::Standard, &[("DZ-BT09/008EN", 4)])), "");
        assert_eq!(told(&deck(Format::Standard, &[("D-VS01/043EN", 1), ("BT01/001EN", 1), ("D-BT05/001EN", 1)])), "Standard is for cards of the D series only. Not allowed: Daikaiser (V), Old King (OG).");
        assert_eq!(told(&deck(Format::Premium, &[("D-VS01/043EN", 1), ("BT01/001EN", 1), ("D-BT05/001EN", 1)])), "");
    }

    #[test]
    fn premium_decks_have_no_ride_deck() {
        let db = db();
        let text = "Ride Deck\n1 SF-001\nMain Deck\n4 Daikaiser\n";
        let (d, errs) = parse_deck_text("x", Format::Premium, text, &db);
        assert!(errs.is_empty() && d.ride.is_empty());
        assert_eq!(d.main.len(), 5);
        // in Standard, the name stands for the card that is allowed there
        let (d, _) = parse_deck_text("x", Format::Standard, text, &db);
        assert_eq!((d.ride.len(), d.main[0].as_str()), (1, "DZ-BT09/008EN"));
        let old = DeckList { format: Format::Premium, ..d };
        assert!(validate_deck(&old, &db).iter().any(|e| e == "Premium is played without a ride deck."));
        let old = old.tidy(&db);
        assert_eq!((old.ride.len(), old.main.len(), old.starter()), (0, 5, Some(&"SF-001".to_string())), "its grade 0 still starts");
    }

    #[test]
    fn a_premium_deck_keeps_its_starter() {
        let db = db();
        let ids = |d: &DeckList| (d.main.len(), d.starter().cloned());
        let sf = Some("SF-001".to_string());
        // out as text and back
        let deck = preset_decks().into_iter().find(|d| d.format == Format::Premium).unwrap();
        assert_eq!(ids(&deck), (50, sf.clone()));
        let text = export_deck_text(&deck);
        assert!(text.starts_with("Starter Vanguard (one of the main deck)\n1 SF-001\n\nMain Deck\n4 SF-001\n"), "{}", text);
        assert_eq!(ids(&parse_deck_text("x", Format::Premium, &text, &db).0), (50, sf.clone()));
        // lists of other sites name it apart from the main deck, maybe with more copies in there
        let read = |text: &str| { let (d, errs) = parse_deck_text("x", Format::Premium, text, &db); (d.main.len(), d.starter().cloned(), errs.len()) };
        assert_eq!(read("First Vanguard\nSF-001\nMain Deck\n4 Daikaiser\n"), (5, sf.clone(), 0));
        assert_eq!(read("Starting Vanguard:\n1 SF-001\n\n3 SF-001\n4 SF-002\n"), (8, sf.clone(), 0), "without a heading for the rest");
        assert_eq!(read("First Vanguard\n1 SF-002\nMain Deck\n4 SF-001\n"), (5, None, 1), "a grade 1 cannot be it, but is in the deck");
        let (standard, _) = parse_deck_text("x", Format::Standard, "First Vanguard\nFE-001\nMain Deck\n4 FE-005\n", &db);
        assert_eq!((standard.ride.len(), standard.main.len(), &standard.starter), (1, 4, &None), "in Standard it is in the ride deck");
        // saved, and a deck that was saved before there were starters
        let json = serde_json::to_string(&deck).unwrap();
        assert_eq!(serde_json::from_str::<DeckList>(&json).unwrap(), deck);
        let old: DeckList = serde_json::from_str(r#"{"name":"x","format":"premium","main":["SF-001"]}"#).unwrap();
        assert_eq!(ids(&old), (1, None));
        // without the card there is no starter
        assert_eq!(ids(&DeckList { starter: sf.clone(), main: vec!["SF-002".into()], ..old }), (1, None));
    }
}
