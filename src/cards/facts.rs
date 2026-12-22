//! What is printed on a card but missing from the official card list:
//! order types and character icons. Collected from the Vanguard wiki into facts.json.

use std::collections::HashMap;
use std::sync::OnceLock;

#[derive(serde::Deserialize)]
struct Facts {
    /// character icon -> names of its cards
    icons: HashMap<String, Vec<String>>,
    /// the products whose printings carry those icons
    icon_sets: Vec<String>,
    /// order name -> its type
    orders: HashMap<String, String>,
}

fn facts() -> &'static Facts {
    static F: OnceLock<Facts> = OnceLock::new();
    F.get_or_init(|| serde_json::from_str(include_str!("facts.json")).expect("facts.json"))
}

fn plain(name: &str) -> String { name.to_lowercase().chars().filter(|c| c.is_ascii_alphanumeric()).collect() }

/// "Music", "Strategy" ... of an order card
pub fn order_type(name: &str) -> Option<&'static str> { facts().orders.get(&plain(name)).map(String::as_str) }

/// "aichi", "kai" ...: older printings of the same card have no icon
pub fn icon(id: &str, name: &str) -> Option<&'static str> {
    if !facts().icon_sets.iter().any(|s| id.starts_with(s.as_str())) { return None; }
    let name = plain(name);
    facts().icons.iter().find(|(_, v)| v.contains(&name)).map(|(k, _)| k.as_str())
}
