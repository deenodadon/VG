//! Preferences remembered between launches (data/settings.json).

use crate::cards::Format;
use serde::{Deserialize, Serialize};

pub const SETTINGS_PATH: &str = "data/settings.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub player_name: String,
    pub host_port: String,
    pub join_addr: String,
    /// how long the bot waits before each decision
    pub bot_delay_ms: u64,
    /// check GitHub for a newer release every launch and install it
    pub auto_update: bool,
    /// the format that was last chosen in the lobby
    pub format: Format,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            player_name: "Fighter".into(),
            host_port: crate::net::DEFAULT_PORT.to_string(),
            join_addr: format!("25.0.0.1:{}", crate::net::DEFAULT_PORT),
            bot_delay_ms: 320,
            auto_update: true,
            format: Format::Standard,
        }
    }
}

impl Settings {
    pub fn load() -> Self {
        std::fs::read_to_string(SETTINGS_PATH)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let _ = std::fs::create_dir_all("data");
        if let Ok(s) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(SETTINGS_PATH, s);
        }
    }
}
