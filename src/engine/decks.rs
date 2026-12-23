use crate::cards::index::name_key;
use crate::cards::{CardDb, CardDef, CardType, Format, Series, TriggerType};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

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

    /// Premium is played without a ride deck: the first vanguard comes out of the main deck.
    pub fn has_ride_deck(&self) -> bool {
        self.format != Format::Premium
    }

    /// Decks from before the game knew that: their ride cards are cards of the main deck, and
    /// the grade 0 among them still is the first vanguard.
    pub fn tidy(mut self, db: &CardDb) -> Self {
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

pub fn load_custom_decks(db: &CardDb) -> Vec<DeckList> {
    let dir = Path::new(DECKS_DIR);
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut decks = Vec::new();
    for entry in entries.flatten() {
        let p = entry.path();
        if p.extension().and_then(|s| s.to_str()) == Some("json") {
            if let Ok(raw) = fs::read_to_string(&p) {
                if let Ok(d) = serde_json::from_str::<DeckList>(&raw) {
                    decks.push(d.tidy(db));
                }
            }
        }
    }
    decks.sort_by(|a, b| a.name.cmp(&b.name));
    decks
}

pub fn save_deck(deck: &DeckList) -> Result<String, String> {
    let dir = Path::new(DECKS_DIR);
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let safe_name: String = deck
        .name
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    let filename = if safe_name.is_empty() {
        "custom_deck.json".to_string()
    } else {
        format!("{}.json", safe_name)
    };
    let path = dir.join(&filename);
    let json = serde_json::to_string_pretty(deck).map_err(|e| e.to_string())?;
    fs::write(&path, json).map_err(|e| e.to_string())?;
    Ok(path.to_string_lossy().to_string())
}

pub fn delete_deck(name: &str) -> Result<(), String> {
    let dir = Path::new(DECKS_DIR);
    let Ok(entries) = fs::read_dir(dir) else {
        return Ok(());
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if let Ok(raw) = fs::read_to_string(&p) {
            if let Ok(d) = serde_json::from_str::<DeckList>(&raw) {
                if d.name == name {
                    let _ = fs::remove_file(&p);
                }
            }
        }
    }
    Ok(())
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
        } else if low.starts_with("ride") {
            section = "ride";
        } else if ["starter vanguard", "starting vanguard", "first vanguard"].iter().any(|t| low.starts_with(t)) {
            section = "starter";
            in_main = low.contains("of the main deck");
        } else if low.starts_with("main") {
            section = "main";
        } else if low.starts_with("g deck") || low.starts_with("gdeck") || low.starts_with("g zone") {
            section = "g";
        } else {
            let (count, rest) = if let Some((first, tail)) = l.split_once(char::is_whitespace) {
                let n_str = first.trim_end_matches(['x', 'X']);
                if let Ok(n) = n_str.parse::<usize>() {
                    (n, tail.trim())
                } else {
                    (1, l)
                }
            } else {
                (1, l)
            };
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

    for id in deck.main.iter().chain(deck.ride.iter()) {
        if let Some(d) = db.get(id) {
            names.entry(name_key(&d.name)).or_default().push(d);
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
        } else {
            errs.push(format!("Missing card definition: {}", id));
        }
    }

    for cards in names.values() {
        let max = cards.iter().map(|d| d.rules.max_copies.unwrap_or(4).max(1)).max().unwrap_or(4);
        if cards.len() > max { errs.push(too_many(cards, max, "")); }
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

    let mut g_names: BTreeMap<String, Vec<&CardDef>> = BTreeMap::new();
    for id in &deck.g {
        if let Some(d) = db.get(id) {
            if d.card_type != CardType::G {
                errs.push(format!("{} is not a G unit.", d.name));
            }
            g_names.entry(name_key(&d.name)).or_default().push(d);
        }
    }
    for cards in g_names.values().filter(|c| c.len() > 4) { errs.push(too_many(cards, 4, " in the G deck")); }

    errs
}

/// The rules count by name alone (8.1.5.1: "even if the rest of the information is
/// different"), so the OG and the V card of one name share the limit. Say so if that is why.
fn too_many(cards: &[&CardDef], max: usize, place: &str) -> String {
    let mut series: BTreeMap<Option<Series>, usize> = BTreeMap::new();
    for d in cards { *series.entry(d.series).or_insert(0) += 1; }
    if series.len() < 2 { return format!("More than {} copies of {}{} ({}).", max, cards[0].name, place, cards.len()); }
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
