//! Data exchanged with the Lua rules engine (app/lua/bridge.lua) and over the
//! network. Everything is plain JSON so host and client speak the same thing.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CardDef {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grade: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub power: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shield: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub critical: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skill: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none", rename = "triggerPower")]
    pub trigger_power: Option<i64>,
    #[serde(default, rename = "type", skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clan: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub race: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gift: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub persona: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sentinel: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gguardian: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unscripted: Option<bool>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
    /// set (Rust side only) for cards that came from the official site
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub scraped: bool,
}

impl CardDef {
    pub fn type_name(&self) -> &str {
        match self.kind.as_deref() {
            Some("order") => "Order",
            Some("g") => "G Unit",
            _ => {
                if self.trigger.is_some() {
                    "Trigger Unit"
                } else {
                    "Normal Unit"
                }
            }
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Deck {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub format: String,
    #[serde(default)]
    pub main: Vec<String>,
    #[serde(default)]
    pub ride: Vec<String>,
    #[serde(default)]
    pub g: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Preset {
    pub key: String,
    pub name: String,
    #[serde(default)]
    pub format: String,
    #[serde(default)]
    pub main: Vec<String>,
    #[serde(default)]
    pub ride: Vec<String>,
    #[serde(default)]
    pub g: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Opt {
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub card: Option<u32>,
    #[serde(default)]
    pub circle: Option<String>,
    #[serde(default)]
    pub row: Option<i64>,
    #[serde(default)]
    pub col: Option<i64>,
    #[serde(default)]
    pub short: Option<String>,
    #[serde(default)]
    pub detail: Option<String>,
    #[serde(default)]
    pub circles: Vec<String>,
}

impl Opt {
    pub fn is_effect(&self) -> bool {
        self.kind.as_deref() == Some("act")
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Req {
    #[serde(default)]
    pub seq: u64,
    pub kind: String,
    #[serde(default)]
    pub player: Option<u8>,
    #[serde(default)]
    pub prompt: Option<String>,
    #[serde(default)]
    pub min: Option<usize>,
    #[serde(default)]
    pub max: Option<usize>,
    #[serde(default)]
    pub phase: Option<String>,
    #[serde(default)]
    pub standby: Option<bool>,
    #[serde(default)]
    pub private: Option<bool>,
    #[serde(default)]
    pub source: Option<u32>,
    #[serde(default)]
    pub time: Option<f64>,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub options: Vec<Opt>,
}

impl Req {
    pub fn min(&self) -> usize {
        self.min.unwrap_or(1)
    }
    pub fn max(&self) -> usize {
        self.max.unwrap_or(1)
    }
    pub fn player(&self) -> u8 {
        self.player.unwrap_or(1)
    }
    pub fn is_standby(&self) -> bool {
        self.standby.unwrap_or(false)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PlayerView {
    #[serde(default)]
    pub idx: u8,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub energy: Option<i64>,
    #[serde(default, rename = "wentFirst")]
    pub went_first: Option<bool>,
    #[serde(default)]
    pub hand: Vec<u32>,
    #[serde(default)]
    pub deck: Vec<u32>,
    #[serde(default)]
    pub drop: Vec<u32>,
    #[serde(default)]
    pub damage: Vec<u32>,
    #[serde(default)]
    pub soul: Vec<u32>,
    #[serde(default)]
    pub ridedeck: Vec<u32>,
    #[serde(default)]
    pub gzone: Vec<u32>,
    #[serde(default)]
    pub trigger: Vec<u32>,
    #[serde(default)]
    pub order: Vec<u32>,
    #[serde(default)]
    pub gc: Vec<u32>,
    #[serde(default)]
    pub bind: Vec<u32>,
    #[serde(default)]
    pub crest: Vec<u32>,
    #[serde(default, deserialize_with = "map_or_empty")]
    pub circles: BTreeMap<String, u32>,
    #[serde(default, rename = "circleList")]
    pub circle_list: Vec<String>,
    #[serde(default)]
    pub gb: Option<i64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CardView {
    pub uid: u32,
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub owner: u8,
    #[serde(default)]
    pub zone: String,
    #[serde(default)]
    pub circle: Option<String>,
    #[serde(default, rename = "faceUp")]
    pub face_up: bool,
    #[serde(default)]
    pub rest: bool,
    #[serde(default)]
    pub heart: bool,
    #[serde(default)]
    pub power: Option<i64>,
    #[serde(default)]
    pub critical: Option<i64>,
    #[serde(default)]
    pub shield: Option<i64>,
    #[serde(default)]
    pub drive: Option<i64>,
    #[serde(default)]
    pub def: Option<CardDef>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Guard {
    pub target: u32,
    #[serde(default)]
    pub power: i64,
    #[serde(default)]
    pub shield: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Battle {
    #[serde(default)]
    pub attacker: Option<u32>,
    #[serde(default)]
    pub booster: Option<u32>,
    #[serde(default)]
    pub targets: Vec<u32>,
    #[serde(default)]
    pub attack: i64,
    #[serde(default)]
    pub defence: Vec<Guard>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct View {
    #[serde(default)]
    pub turn: i64,
    #[serde(default, rename = "turnPlayer")]
    pub turn_player: Option<u8>,
    #[serde(default)]
    pub phase: Option<String>,
    #[serde(default)]
    pub format: Option<String>,
    #[serde(default)]
    pub over: Option<bool>,
    #[serde(default)]
    pub winner: Option<u8>,
    #[serde(default)]
    pub battle: Option<Battle>,
    #[serde(default)]
    pub players: Vec<PlayerView>,
    #[serde(default, deserialize_with = "map_or_empty")]
    pub cards: BTreeMap<String, CardView>,
}

impl View {
    pub fn card(&self, uid: u32) -> Option<&CardView> {
        self.cards.get(&uid.to_string())
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Event {
    pub kind: String,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub player: Option<serde_json::Value>,
    #[serde(default)]
    pub card: Option<u32>,
    #[serde(default)]
    pub target: Option<u32>,
    #[serde(default)]
    pub boosted: Option<u32>,
    #[serde(default)]
    pub trigger: Option<String>,
    #[serde(default)]
    pub winner: Option<u8>,
    #[serde(default)]
    pub atype: Option<String>,
    #[serde(default)]
    pub circle: Option<String>,
    #[serde(default)]
    pub persona: Option<bool>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct State {
    #[serde(default)]
    pub seq: u64,
    #[serde(default)]
    pub req: Option<Req>,
    #[serde(default)]
    pub view: View,
    #[serde(default)]
    pub events: Vec<Event>,
    #[serde(default)]
    pub finished: bool,
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Answer {
    pub ans: Vec<usize>,
    #[serde(default)]
    pub circle: Option<String>,
}

/// The Lua encoder writes an empty table as `[]`; accept that for maps.
fn map_or_empty<'de, D, V>(d: D) -> Result<BTreeMap<String, V>, D::Error>
where
    D: serde::Deserializer<'de>,
    V: Deserialize<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Either<V> {
        Map(BTreeMap<String, V>),
        List(#[allow(dead_code)] Vec<serde_json::Value>),
    }
    Ok(match Either::<V>::deserialize(d)? {
        Either::Map(m) => m,
        Either::List(_) => BTreeMap::new(),
    })
}
