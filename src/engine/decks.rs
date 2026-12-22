use crate::cards::{CardDb, CardType, Format, TriggerType};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::Path;

pub const DECKS_DIR: &str = "data/decks";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeckList {
    pub name: String,
    pub format: Format,
    #[serde(default)]
    pub ride: Vec<String>,
    #[serde(default)]
    pub main: Vec<String>,
    #[serde(default)]
    pub g: Vec<String>,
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
        },
    ]
}

pub fn load_custom_decks() -> Vec<DeckList> {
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
                    decks.push(d);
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
    };
    let mut section = "main";
    let mut errs = Vec::new();
    for line in text.lines() {
        let l = line.trim();
        let low = l.to_lowercase();
        if l.is_empty() || low.starts_with("--") || low.starts_with('#') {
            continue;
        } else if low.starts_with("ride") {
            section = "ride";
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
            if let Some(id) = db.find_by_name_or_id(rest) {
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
    if deck.g.len() > 16 {
        errs.push(format!("G deck must be 16 cards or less (has {}).", deck.g.len()));
    }

    let mut names: HashMap<String, usize> = HashMap::new();
    let mut most: HashMap<String, usize> = HashMap::new();
    let mut trig = 0usize;
    let mut heal = 0usize;
    let mut over = 0usize;
    let mut sent = 0usize;

    for id in deck.main.iter().chain(deck.ride.iter()) {
        if let Some(d) = db.get(id) {
            *names.entry(d.name.clone()).or_insert(0) += 1;
            most.insert(d.name.clone(), d.rules.max_copies.unwrap_or(4).max(1));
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

    for (name, c) in names {
        let max = most.get(&name).copied().unwrap_or(4);
        if c > max {
            errs.push(format!("More than {} copies of {} ({}).", max, name, c));
        }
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

    let mut g_names: HashMap<String, usize> = HashMap::new();
    for id in &deck.g {
        if let Some(d) = db.get(id) {
            if d.card_type != CardType::G {
                errs.push(format!("{} is not a G unit.", d.name));
            }
            *g_names.entry(d.name.clone()).or_insert(0) += 1;
        }
    }
    for (name, c) in g_names {
        if c > 4 {
            errs.push(format!("More than 4 copies of {} in G deck.", name));
        }
    }

    errs
}
