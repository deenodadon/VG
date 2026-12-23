pub mod demo;
pub mod effects;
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
        let Ok(raw) = fs::read_to_string(path) else {
            return 0;
        };
        let Ok(mut records) = serde_json::from_str::<Vec<CardDataRecord>>(&raw) else {
            return 0;
        };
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
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut existing: BTreeMap<String, CardDataRecord> = fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str::<Vec<CardDataRecord>>(&s).ok())
            .map(|v| v.into_iter().map(|r| (r.id.clone(), r)).collect())
            .unwrap_or_default();

        for r in records {
            existing.insert(r.id.clone(), r.clone());
        }
        // drop empty entries saved by older versions when a card was not found
        existing.retain(|_, r| !is_blank_record(r));
        let list: Vec<CardDataRecord> = existing.into_values().collect();
        let json = serde_json::to_string_pretty(&list).map_err(|e| e.to_string())?;
        fs::write(path, json).map_err(|e| e.to_string())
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
