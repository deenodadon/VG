use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Standard,
    Premium,
}

impl Format {
    pub fn label(self) -> &'static str {
        match self {
            Format::Standard => "Standard",
            Format::Premium => "Premium",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CardType {
    Unit,
    G,
    Order,
    Crest,
}

impl Default for CardType {
    fn default() -> Self {
        CardType::Unit
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OrderSubtype {
    Normal,
    Blitz,
    Set,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TriggerType {
    Crit,
    Draw,
    Stand,
    Heal,
    Front,
    Over,
}

impl TriggerType {
    pub fn label(self) -> &'static str {
        match self {
            TriggerType::Crit => "CRITICAL",
            TriggerType::Draw => "DRAW",
            TriggerType::Stand => "STAND",
            TriggerType::Heal => "HEAL",
            TriggerType::Front => "FRONT",
            TriggerType::Over => "OVER",
        }
    }

    pub fn color(self) -> [u8; 3] {
        match self {
            TriggerType::Crit => [255, 200, 40],
            TriggerType::Draw => [255, 85, 85],
            TriggerType::Stand => [90, 180, 255],
            TriggerType::Heal => [80, 235, 130],
            TriggerType::Front => [200, 110, 255],
            TriggerType::Over => [255, 120, 255],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SkillIcon {
    Boost,
    Intercept,
    Twin,
    Triple,
}

impl SkillIcon {
    pub fn label(self) -> &'static str {
        match self {
            SkillIcon::Boost => "Boost",
            SkillIcon::Intercept => "Intercept",
            SkillIcon::Twin => "Twin Drive",
            SkillIcon::Triple => "Triple Drive",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GiftType {
    Force,
    Accel,
    Protect,
}

impl GiftType {
    pub fn label(self) -> &'static str {
        match self {
            GiftType::Force => "FORCE",
            GiftType::Accel => "ACCEL",
            GiftType::Protect => "PROTECT",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AbilityKind {
    Auto,
    Act,
    Cont,
}

impl AbilityKind {
    pub fn tag(self) -> &'static str {
        match self {
            AbilityKind::Auto => "AUTO",
            AbilityKind::Act => "ACT",
            AbilityKind::Cont => "CONT",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Duration {
    Battle,
    Turn,
    NextTurn,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct StatMods {
    pub power: i64,
    pub critical: i32,
    pub shield: i64,
    pub drive: i32,
    pub grade: i32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Cost {
    pub cb: usize,
    pub sb: usize,
    pub eb: usize,
    pub discard: usize,
    pub retire: usize,
    pub rest: bool,
    pub soul_self: bool,
    pub retire_self: bool,
}

impl Cost {
    pub fn is_empty(&self) -> bool {
        self.cb == 0
            && self.sb == 0
            && self.eb == 0
            && self.discard == 0
            && self.retire == 0
            && !self.rest
            && !self.soul_self
            && !self.retire_self
    }

    pub fn display_text(&self) -> String {
        let mut parts = Vec::new();
        if self.cb > 0 {
            parts.push(format!("Counter-Blast {}", self.cb));
        }
        if self.sb > 0 {
            parts.push(format!("Soul-Blast {}", self.sb));
        }
        if self.eb > 0 {
            parts.push(format!("Energy-Blast {}", self.eb));
        }
        if self.discard > 0 {
            parts.push(format!("discard {}", self.discard));
        }
        if self.retire > 0 {
            parts.push(format!("retire {} rear-guard(s)", self.retire));
        }
        if self.rest {
            parts.push("rest this unit".to_string());
        }
        if self.soul_self {
            parts.push("put this unit into soul".to_string());
        }
        if self.retire_self {
            parts.push("retire this unit".to_string());
        }
        if parts.is_empty() {
            "none".to_string()
        } else {
            parts.join(", ")
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TextReport {
    pub full: usize,
    pub partial: usize,
    pub none: usize,
    pub notes: Vec<String>,
}

impl TextReport {
    pub fn status_label(&self) -> &'static str {
        if self.full > 0 && self.partial == 0 && self.none == 0 {
            "FULL"
        } else if self.full > 0 || self.partial > 0 {
            "PARTIAL"
        } else {
            "MANUAL"
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CardDataRecord {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub card_type: CardType,
    #[serde(default)]
    pub subtype: Option<OrderSubtype>,
    #[serde(default)]
    pub grade: i32,
    #[serde(default)]
    pub power: i64,
    #[serde(default)]
    pub shield: i64,
    #[serde(default = "default_crit")]
    pub critical: i32,
    #[serde(default)]
    pub skill: Option<SkillIcon>,
    #[serde(default)]
    pub trigger: Option<TriggerType>,
    #[serde(default = "default_trig_power")]
    pub trigger_power: i64,
    #[serde(default)]
    pub gift: Option<GiftType>,
    #[serde(default)]
    pub persona: bool,
    #[serde(default)]
    pub sentinel: bool,
    #[serde(default)]
    pub gguardian: bool,
    #[serde(default)]
    pub stride_cost: i32,
    #[serde(default)]
    pub nation: String,
    #[serde(default)]
    pub clan: String,
    #[serde(default)]
    pub race: String,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub image: String,
}

fn default_crit() -> i32 {
    1
}
fn default_trig_power() -> i64 {
    10000
}

#[derive(Clone)]
pub enum AbilityEffect {
    Scripted(Arc<dyn Fn(&mut crate::engine::ctx::AbilityCtx) + Send + Sync>),
}

#[derive(Clone)]
pub struct AbilityDef {
    pub kind: AbilityKind,
    pub on: Option<String>,
    pub zones: Vec<String>,
    pub timing: String, // "main" | "guard"
    pub once: bool,
    pub once_per_game: bool,
    pub divine_skill: bool,
    pub unique_skill: bool,
    pub any: bool,
    pub optional: bool,
    pub cost: Option<Cost>,
    pub text: String,
    pub condition_label: Option<String>,
    pub unparsed_condition: Option<String>,
    pub manual_note: Option<String>,
    pub filter: Option<Arc<dyn Fn(&crate::engine::ctx::AbilityCtx) -> bool + Send + Sync>>,
    pub condition: Option<Arc<dyn Fn(&crate::engine::ctx::AbilityCtx) -> bool + Send + Sync>>,
    pub cont_self: Option<StatMods>,
    pub cont_aura: Option<Arc<dyn Fn(&crate::engine::ctx::AbilityCtx, u64) -> Option<StatMods> + Send + Sync>>,
    pub effect: Option<AbilityEffect>,
}

impl std::fmt::Debug for AbilityDef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AbilityDef")
            .field("kind", &self.kind)
            .field("on", &self.on)
            .field("zones", &self.zones)
            .field("once", &self.once)
            .field("text", &self.text)
            .finish()
    }
}

#[derive(Clone)]
pub struct OrderDef {
    pub cost: Option<Cost>,
    pub text: String,
    pub condition_label: Option<String>,
    pub unparsed_condition: Option<String>,
    pub condition: Option<Arc<dyn Fn(&crate::engine::ctx::AbilityCtx) -> bool + Send + Sync>>,
    pub effect: Option<AbilityEffect>,
}

#[derive(Clone)]
pub struct CardDef {
    pub id: String,
    pub name: String,
    pub card_type: CardType,
    pub subtype: Option<OrderSubtype>,
    pub pseudo: Option<String>,
    pub grade: i32,
    pub power: i64,
    pub shield: i64,
    pub critical: i32,
    pub skill: Option<SkillIcon>,
    pub trigger: Option<TriggerType>,
    pub trigger_power: i64,
    pub gift: Option<GiftType>,
    pub persona: bool,
    pub sentinel: bool,
    pub gguardian: bool,
    pub gguard_cost: Option<Cost>,
    pub stride_cost: i32,
    pub nation: String,
    pub clan: String,
    pub race: String,
    pub text: String,
    pub image: String,
    pub abilities: Vec<AbilityDef>,
    pub order: Option<OrderDef>,
    pub over_effect: Option<AbilityEffect>,
    pub text_report: Option<TextReport>,
    pub imported: bool,
}

impl CardDef {
    pub fn is_unit(&self) -> bool {
        matches!(self.card_type, CardType::Unit | CardType::G) || self.pseudo.as_deref() == Some("protect")
    }

    pub fn is_order(&self) -> bool {
        self.card_type == CardType::Order
    }

    pub fn from_record(rec: CardDataRecord) -> Self {
        let mut shield = rec.shield;
        if shield == 0 && rec.card_type == CardType::Unit && !rec.sentinel && rec.grade <= 2 {
            shield = if rec.grade == 2 { 5000 } else { 10000 };
        }
        let gguard_cost = if rec.gguardian {
            Some(Cost {
                discard: 1,
                ..Default::default()
            })
        } else {
            None
        };
        let stride_cost = if rec.stride_cost > 0 { rec.stride_cost } else { 3 };
        let (abilities, report) = crate::cards::textparse::compile(&rec.text);
        let order = if rec.card_type == CardType::Order {
            let cost = parse_order_cost(&rec.text);
            let txt = rec.text.clone();
            let (cond, cond_label, unparsed_cond) = crate::cards::textparse::compile_order_conditions(&txt);
            let compiled = crate::cards::textparse::compile_order_effect(&txt);
            Some(OrderDef {
                cost,
                text: txt,
                condition_label: cond_label,
                unparsed_condition: unparsed_cond,
                condition: cond,
                effect: compiled,
            })
        } else {
            None
        };
        CardDef {
            id: rec.id,
            name: rec.name,
            card_type: rec.card_type,
            subtype: rec.subtype,
            pseudo: None,
            grade: rec.grade,
            power: rec.power,
            shield,
            critical: rec.critical.max(1),
            skill: rec.skill,
            trigger: rec.trigger,
            trigger_power: if rec.trigger_power > 0 { rec.trigger_power } else { 10000 },
            gift: rec.gift,
            persona: rec.persona,
            sentinel: rec.sentinel,
            gguardian: rec.gguardian,
            gguard_cost,
            stride_cost,
            nation: rec.nation,
            clan: rec.clan,
            race: rec.race,
            text: rec.text,
            image: rec.image,
            abilities,
            order,
            over_effect: None,
            text_report: Some(report),
            imported: true,
        }
    }

    pub fn build_text(&mut self) {
        if !self.text.is_empty() {
            return;
        }
        let mut parts = Vec::new();
        for ab in &self.abilities {
            let mut head = format!("[{}]", ab.kind.tag());
            if !ab.zones.is_empty() {
                head.push_str(&format!("({})", ab.zones.join("/")));
            }
            if ab.once {
                head.push_str("[1/Turn]");
            }
            parts.push(format!("{}: {}", head, ab.text));
        }
        if let Some(ord) = &self.order {
            parts.push(ord.text.clone());
        }
        self.text = parts.join("\n");
    }

    pub fn format_badge(&self) -> &'static str {
        if self.card_type == CardType::G {
            "PREMIUM"
        } else if self.persona || self.gift.is_some() {
            "STD/PREM"
        } else {
            "ALL"
        }
    }
}

fn parse_order_cost(text: &str) -> Option<Cost> {
    let re = regex::Regex::new(r"(?i)COST\s*\[([^\]]+)\]").ok()?;
    let caps = re.captures(text)?;
    crate::cards::textparse::parse_cost_str(caps.get(1)?.as_str())
}
