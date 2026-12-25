pub mod demo;
pub mod effects;
pub mod entries;
pub mod facts;
pub mod index;
pub mod sets;
pub mod textparse;
pub mod types;

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
pub use types::*;

pub const IMPORTED_JSON_PATH: &str = "data/cards/imported.json";

#[derive(Clone)]
pub struct CardDb {
    pub cards: BTreeMap<String, CardDef>,
}

/// A saved card with no name, effect or picture: what older versions stored
/// when the official site returned nothing.
pub fn is_blank_record(r: &CardDataRecord) -> bool {
    (r.name.is_empty() || r.name == r.id) && r.text.trim().is_empty() && r.image.is_empty()
}

/// The cards saved on this computer.
pub fn saved_records(path: &str) -> Vec<CardDataRecord> {
    fs::read_to_string(path).map(|raw| read_records(&raw).0).unwrap_or_default()
}

/// The records of a file, and whether that is all of it: one that cannot be read must not
/// hide the others.
fn read_records(raw: &str) -> (Vec<CardDataRecord>, bool) {
    if raw.trim().is_empty() { return (Vec::new(), true); }
    if let Ok(all) = serde_json::from_str(raw) { return (all, true); }
    let list: Vec<serde_json::Value> = serde_json::from_str(raw).unwrap_or_default();
    (list.into_iter().filter_map(|r| serde_json::from_value(r).ok()).collect(), false)
}

impl CardDb {
    pub fn load() -> Self {
        let mut cards = BTreeMap::new();
        for c in demo::all_demo_cards() {
            cards.insert(c.id.clone(), c);
        }
        let mut db = CardDb { cards };
        db.load_imported_from(IMPORTED_JSON_PATH);
        db
    }

    pub fn load_imported_from(&mut self, path: &str) -> usize {
        let mut records = saved_records(path);
        if index::add_marks(&mut records) && path == IMPORTED_JSON_PATH {
            let _ = Self::save_imported_records(&records);
        }
        let mut added = 0;
        for rec in records {
            if is_blank_record(&rec) {
                continue;
            }
            let def = CardDef::from_record(rec);
            self.cards.insert(def.id.clone(), def);
            added += 1;
        }
        added
    }

    pub fn save_imported_records(records: &[CardDataRecord]) -> Result<(), String> {
        // several cards can be saved at the same time, each from its own thread
        static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let path = Path::new(IMPORTED_JSON_PATH);
        let before = fs::read_to_string(path).unwrap_or_default();
        let (saved, all) = read_records(&before);
        // what cannot be read stays on the disk
        if !all { crate::files::set_aside(path); }
        let mut existing: BTreeMap<String, CardDataRecord> = saved.into_iter().map(|r| (r.id.clone(), r)).collect();

        for r in records {
            existing.insert(r.id.clone(), r.clone());
        }
        // drop empty entries saved by older versions when a card was not found
        existing.retain(|_, r| !is_blank_record(r));
        let list: Vec<CardDataRecord> = existing.into_values().collect();
        let json = serde_json::to_string_pretty(&list).map_err(|e| e.to_string())?;
        crate::files::write_whole(path, &json)
    }

    pub fn get(&self, id: &str) -> Option<&CardDef> {
        self.cards.get(id)
    }

    /// A card by its number or name. If several cards have the name, one that the format
    /// allows comes first.
    pub fn find_by_name_or_id(&self, query: &str, format: Format) -> Option<String> {
        if self.cards.contains_key(query) {
            return Some(query.to_string());
        }
        let low = query.to_lowercase();
        self.cards
            .values()
            .filter(|c| c.name.to_lowercase() == low)
            .min_by_key(|c| c.series.is_some_and(|s| !s.allowed_in(format)))
            .map(|c| c.id.clone())
    }

    pub fn all_deckable(&self) -> Vec<&CardDef> {
        self.cards
            .values()
            .filter(|c| c.pseudo.is_none() && c.card_type != CardType::Crest)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_bad_record_does_not_hide_the_others() {
        let good = r#"{"id":"A","name":"a"}"#;
        assert_eq!(read_records(&format!("[{}]", good)).0.len(), 1);
        assert!(read_records("").1);
        let (some, all) = read_records(&format!(r#"[{}, {{"id":"B","name":"b","trigger":"critical"}}, {}]"#, good, good.replace('A', "C")));
        assert_eq!((some.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), all), (vec!["A", "C"], false));
        assert_eq!((read_records("[{\"id\":").0.len(), read_records("[{\"id\":").1), (0, false));
    }

    #[test]
    fn old_perfect_guards_are_sentinels() {
        let card = |id: &str, grade: i32, shield: i64, text: &str| CardDef::from_record(serde_json::from_value(serde_json::json!({"id": id, "name": id, "grade": grade, "power": 6000, "shield": shield, "text": text})).unwrap());
        let old = "[AUTO]:[Choose a <Dimension Police> from your hand, and discard it] When this unit is placed on (GC), you may pay the cost. If you do, choose one of your <Dimension Police> that is being attacked, and that unit cannot be hit until end of that battle.";
        let c = card("BT04/014EN", 1, 0, old);
        assert_eq!((c.sentinel, c.shield), (true, 0));
        // Miss Mist only stops a grade 2 vanguard: 5000 shield, no sentinel
        let c = card("EB01/007EN", 1, 5000, "[AUTO]:When this unit is placed on (GC), if it is during the battle in which your opponent's grade 2 or less vanguard attacked, choose one of your <Oracle Think Tank> that is being attacked, and that unit cannot be hit until end of that battle.");
        assert_eq!((c.sentinel, c.shield), (false, 5000));
        // the shield of a card whose source leaves it out is that of its kind
        assert_eq!([("PR/0258EN", 1), ("D-PR/118EN", 1), ("V-BT01/072EN", 1), ("V-BT03/078EN", 2)].map(|(id, g)| card(id, g, 0, "").shield), [5000, 5000, 10000, 5000]);
    }
}
