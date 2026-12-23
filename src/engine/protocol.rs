use crate::cards::{CardType, Format, GiftType, TriggerType};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GameMode {
    VsBot,
    Solo,
    HostNet,
    JoinNet,
    /// both seats played by the bot, for watching / testing
    BotVsBot,
}

impl GameMode {
    pub fn label(self) -> &'static str {
        match self {
            GameMode::VsBot => "Vs Bot (Practice)",
            GameMode::Solo => "Solo (Both Sides)",
            GameMode::HostNet => "Host (Hamachi / LAN)",
            GameMode::JoinNet => "Join (Hamachi / LAN)",
            GameMode::BotVsBot => "Bot vs Bot (Watch)",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DecisionKind {
    Action,
    Select,
    YesNo,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DecisionOption {
    pub kind: String, // "act" | "ride" | "rideDeck" | "stride" | "call" | "order" | "move" | "attack" | "guard" | "intercept" | "gguard" | "blitz" | "end" | "skip" | "select" | "circle"
    pub label: String,
    pub card_uid: Option<u64>,
    pub circles: Vec<String>,
    pub circle: Option<String>,
    pub cols: Option<(String, String)>,
    pub short: String,
    pub detail: String,
    pub row: i32,
    pub col: i32,
    pub value: i32,
    pub ai_idx: Option<usize>,
}

impl DecisionOption {
    pub fn simple(kind: &str, label: impl Into<String>) -> Self {
        DecisionOption {
            kind: kind.into(),
            label: label.into(),
            card_uid: None,
            circles: Vec::new(),
            circle: None,
            cols: None,
            short: String::new(),
            detail: String::new(),
            row: 0,
            col: 0,
            value: 0,
            ai_idx: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DecisionRequest {
    pub seq: u64,
    pub kind: DecisionKind,
    pub player: usize, // 0 or 1
    pub phase: String,
    pub prompt: String,
    pub options: Vec<DecisionOption>,
    pub min: usize,
    pub max: usize,
    pub standby: bool,
    pub source_uid: Option<u64>,
    pub is_circle_choice: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum DecisionAnswer {
    Indices {
        seq: u64,
        indices: Vec<usize>,
        circle: Option<String>,
    },
    /// by hand, from the player on the other end of the line
    Manual(ManualCmd),
    Concede(usize),
    Quit,
    /// by hand, from the player of this seat, whoever is being asked. The two below stay
    /// inside the program: older versions would not understand them.
    #[serde(skip)]
    ManualFor(usize, ManualCmd),
    /// the player of this seat is gone
    #[serde(skip)]
    Left(usize),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ManualCmd {
    Draw,
    SoulCharge,
    CounterBlast,
    CounterCharge,
    EnergyAdd,
    EnergySub,
    Shuffle,
    PowerMod(u64, i64),
    CritAdd(u64, i32),
    ToggleRest(u64),
    Retire(u64),
    Call(u64),
    MoveToZone(u64, String),
    /// look through the deck, take one card, shuffle
    SearchDeck,
    /// look at this many cards from the top and take one
    LookTop(usize),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GiftMarkerSnap {
    pub clan: GiftType,
    pub tier: u8, // 1 or 2
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CardSnap {
    pub uid: u64,
    pub id: String,
    pub name: String,
    pub card_type: CardType,
    pub owner: usize,
    pub zone: String,
    pub circle: Option<String>,
    pub face_up: bool,
    pub rest: bool,
    pub heart: bool,
    pub grade: i32,
    pub base_power: i64,
    pub power: i64,
    pub shield: i64,
    pub critical: i32,
    pub drive: i32,
    pub trigger: Option<TriggerType>,
    pub image: String,
    pub text: String,
    pub is_boosting: bool,
    pub is_attacking: bool,
    pub is_target: bool,
    /// short words for what has happened to the unit: "LOCKED", "overDress 2"
    #[serde(default)]
    pub notes: Vec<String>,
    /// cards under or beside the unit
    #[serde(default)]
    pub under: Vec<CardSnap>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlayerSnap {
    pub idx: usize,
    pub name: String,
    pub deck_name: String,
    pub deck_count: usize,
    pub hand: Vec<CardSnap>,
    pub drop: Vec<CardSnap>,
    pub damage: Vec<CardSnap>,
    pub soul: Vec<CardSnap>,
    pub ridedeck: Vec<CardSnap>,
    pub gzone_down: Vec<CardSnap>,
    pub gzone_up: Vec<CardSnap>,
    pub trigger: Vec<CardSnap>,
    pub order: Vec<CardSnap>,
    pub crest: Vec<CardSnap>,
    pub removed: Vec<CardSnap>,
    pub gc: Vec<CardSnap>,
    pub hearts: Vec<CardSnap>,
    /// second vanguard on (VC) while in Legion
    #[serde(default)]
    pub mate: Option<CardSnap>,
    pub circles: BTreeMap<String, CardSnap>,
    pub circle_list: Vec<String>,
    pub markers: BTreeMap<String, Vec<GiftMarkerSnap>>,
    /// face-down locked cards by circle
    #[serde(default)]
    pub locked: BTreeMap<String, CardSnap>,
    /// named circle markers such as Dragontree
    #[serde(default)]
    pub marks: BTreeMap<String, Vec<String>>,
    /// zones that only some decks use, with their names
    #[serde(default)]
    pub other_zones: Vec<(String, Vec<CardSnap>)>,
    /// "Final Rush", "Dark Night" and the like
    #[serde(default)]
    pub status: Vec<String>,
    pub energy: usize,
    pub energy_max: usize,
    pub gb_count: usize,
    pub persona_ride: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BattleSnap {
    pub attacker_uid: u64,
    pub attacker_name: String,
    pub attacker_circle: Option<String>,
    pub attacker_power: i64,
    pub attacker_unit_power: i64,
    pub attacker_crit: i32,
    pub attacker_drive: i32,
    pub booster_uid: Option<u64>,
    pub booster_name: Option<String>,
    pub booster_power: i64,
    pub target_uid: u64,
    pub target_name: String,
    pub target_circle: Option<String>,
    pub target_power: i64,
    pub guard_shield: i64,
    pub no_hit: bool,
    pub guardian_breakdown: Vec<(String, i64)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EngineSnapshot {
    pub format: Format,
    pub mode: GameMode,
    pub turn: usize,
    pub turn_player: usize,
    pub phase: String,
    pub over: bool,
    pub winner: Option<usize>, // None = draw/not over
    pub players: [PlayerSnap; 2],
    pub battle: Option<BattleSnap>,
    pub log_lines: Vec<String>,
    pub pending_count: [usize; 2],
    /// the effect watcher's reading of the board
    #[serde(default)]
    pub effects: Vec<crate::engine::watcher::EffectWatch>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum AnimEvent {
    CardMoved {
        uid: u64,
        card_id: String,
        image: String,
        owner: usize,
        from_zone: String,
        from_circle: Option<String>,
        to_zone: String,
        to_circle: Option<String>,
        face_up: bool,
    },
    AttackLunge {
        attacker_owner: usize,
        attacker_circle: String,
        target_owner: usize,
        target_circle: String,
    },
    TriggerReveal {
        player: usize,
        trigger: TriggerType,
        card_name: String,
        card_id: String,
        image: String,
    },
    PowerPopup {
        owner: usize,
        circle: String,
        text: String,
        color: [u8; 3],
    },
    Banner {
        title: String,
        subtitle: String,
        color: [u8; 3],
        duration: f32,
    },
    EffectActivated {
        owner: usize,
        circle: Option<String>,
        card_name: String,
    },
    /// the watcher found an effect that just became usable
    EffectReady {
        owner: usize,
        circle: Option<String>,
        card_name: String,
    },
    DamageImpact {
        owner: usize,
    },
}

#[derive(Debug, Clone)]
pub enum EngineMessage {
    Update {
        snapshot: EngineSnapshot,
        req: Option<DecisionRequest>,
        anims: Vec<AnimEvent>,
    },
    /// the game cannot go on, and why
    Stopped(String),
}
