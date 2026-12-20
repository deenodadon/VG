//! Files the app keeps between runs: decks, scraped cards, cached images,
//! settings. Linux: ~/.local/share/vanguard-sim, Windows: %APPDATA%\vanguard-sim.
use crate::model::{CardDef, Deck};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub fn data_dir() -> PathBuf {
    let d = directories::ProjectDirs::from("", "", "vanguard-sim")
        .map(|p| p.data_dir().to_path_buf())
        .unwrap_or_else(|| PathBuf::from("vanguard-data"));
    let _ = std::fs::create_dir_all(d.join("decks"));
    let _ = std::fs::create_dir_all(d.join("images"));
    d
}

pub fn image_dir() -> PathBuf {
    data_dir().join("images")
}

/// safe file name for a card number like "D-BT01/001EN"
pub fn safe_name(s: &str) -> String {
    s.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect()
}

pub fn load_scraped() -> Vec<CardDef> {
    std::fs::read_to_string(data_dir().join("cards.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_scraped(cards: &[CardDef]) -> Result<()> {
    std::fs::write(data_dir().join("cards.json"), serde_json::to_string_pretty(cards)?)?;
    Ok(())
}

pub fn list_decks() -> Vec<Deck> {
    let mut out = vec![];
    if let Ok(rd) = std::fs::read_dir(data_dir().join("decks")) {
        for e in rd.flatten() {
            if e.path().extension().is_some_and(|x| x == "json") {
                if let Some(d) = std::fs::read_to_string(e.path()).ok().and_then(|s| serde_json::from_str::<Deck>(&s).ok()) {
                    out.push(d);
                }
            }
        }
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

pub fn save_deck(d: &Deck) -> Result<()> {
    let name = if d.name.trim().is_empty() { "Untitled".to_string() } else { d.name.clone() };
    std::fs::write(data_dir().join("decks").join(format!("{}.json", safe_name(&name))), serde_json::to_string_pretty(d)?)?;
    Ok(())
}

pub fn delete_deck(d: &Deck) {
    let _ = std::fs::remove_file(data_dir().join("decks").join(format!("{}.json", safe_name(&d.name))));
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    pub player_name: String,
    pub last_host: String,
    pub port: u16,
    pub anim_speed: f32,
    pub bot_delay: f32,
    pub detail_url: String,
    pub search_url: String,
    pub scrape_delay: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            player_name: "Player".into(),
            last_host: "127.0.0.1".into(),
            port: 47_650,
            anim_speed: 1.0,
            bot_delay: 0.7,
            detail_url: "https://en.cf-vanguard.com/cardlist/?cardno={}".into(),
            search_url: "https://en.cf-vanguard.com/cardlist/cardsearch/?expansion={}".into(),
            scrape_delay: 0.8,
        }
    }
}

pub fn load_settings() -> Settings {
    std::fs::read_to_string(data_dir().join("settings.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_settings(s: &Settings) {
    if let Ok(t) = serde_json::to_string_pretty(s) {
        let _ = std::fs::write(data_dir().join("settings.json"), t);
    }
}
