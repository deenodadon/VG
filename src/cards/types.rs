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

/// The series a card was made for. Cards of two series are different cards, whatever they
/// are called: the first Daikaiser is not the one of the V series.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Series {
    /// everything before the V series, the G era included
    Og,
    V,
    D,
}

impl Series {
    /// `mark`: what is printed at the bottom left of the card, as the official site gives it
    /// ("P" is an old card printed again for Premium, "DV" a D card of a title booster).
    /// Without one the card's number tells. None for the cards that come with the game.
    pub fn of(mark: &str, id: &str) -> Option<Series> {
        match mark {
            "V" => return Some(Series::V),
            "G" | "P" => return Some(Series::Og),
            m if m.starts_with('D') => return Some(Series::D),
            _ => {}
        }
        let (set, no) = id.split_once('/').filter(|_| !id.starts_with("WIKI-"))?;
        let set_is = |starts: &[&str]| starts.iter().any(|s| set.starts_with(s));
        // prizes of tournaments say it in their number (VGP05 is for Premium, VGS05 for
        // Standard), and a few D sets are cards of the older series printed again
        Some(if no.starts_with("VGP") || set_is(&["DZ-PS", "D-PS", "D-PV"]) { Series::Og }
        else if no.starts_with("VGV") || set_is(&["D-VS", "V-"]) { Series::V }
        else if no.starts_with("VGD") || no.starts_with("VGS") || set_is(&["D-", "DZ-", "VL-"]) { Series::D }
        else { Series::Og })
    }

    pub fn tag(self) -> &'static str {
        match self {
            Series::Og => "OG",
            Series::V => "V",
            Series::D => "D",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Series::Og => "OG series",
            Series::V => "V series",
            Series::D => "D series",
        }
    }

    pub fn allowed_in(self, format: Format) -> bool {
        format == Format::Premium || self == Series::D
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
    /// as long as the [CONT] that gives it applies
    Always,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct StatMods {
    pub power: i64,
    pub critical: i32,
    pub shield: i64,
    pub drive: i32,
    pub grade: i32,
    /// abilities given on top of numbers: "boost", "intercept", "resist", "no_attack"...
    #[serde(default)]
    pub flags: Vec<String>,
    /// "original Power becomes 18000"
    #[serde(default)]
    pub base_power: Option<i64>,
    #[serde(default)]
    pub base_critical: Option<i32>,
    #[serde(default)]
    pub base_shield: Option<i64>,
}

impl StatMods {
    pub fn add(&mut self, o: &StatMods) {
        self.power += o.power;
        self.critical += o.critical;
        self.shield += o.shield;
        self.drive += o.drive;
        self.grade += o.grade;
        self.base_power = o.base_power.or(self.base_power);
        self.base_critical = o.base_critical.or(self.base_critical);
        self.base_shield = o.base_shield.or(self.base_shield);
        self.flags.extend(o.flags.iter().cloned());
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Cost {
    pub cb: usize,
    pub sb: usize,
    pub eb: usize,
    /// Buddyfight gauge
    #[serde(default)]
    pub gauge: usize,
    /// this way of paying is open only then: "if you persona rode this turn, this cost may be paid with ..."
    #[serde(skip)]
    pub when: Vec<crate::cards::effects::Cond>,
    pub discard: usize,
    pub retire: usize,
    /// "one of your other rear-guards": not the unit whose cost this is
    #[serde(default)]
    pub retire_other: bool,
    pub rest: bool,
    pub soul_self: bool,
    pub retire_self: bool,
    /// costs with their own restrictions, such as discarding a certain card
    #[serde(default)]
    pub extra: Vec<crate::cards::effects::ExtraCost>,
    /// "[Counter-Blast 1] or [Energy-Blast 3]": other ways to pay
    #[serde(default)]
    pub or: Vec<Cost>,
}

impl Cost {
    pub fn is_empty(&self) -> bool {
        self.cb == 0
            && self.sb == 0
            && self.eb == 0
            && self.gauge == 0
            && self.discard == 0
            && self.retire == 0
            && !self.rest
            && !self.soul_self
            && !self.retire_self
            && self.extra.is_empty()
    }

    /// May the unit whose cost this is be one of the rear-guards to retire? Not when another
    /// part of the cost moves it away already.
    pub fn may_retire_self(&self) -> bool { !self.retire_other && !self.pays_itself() }

    /// "[Rest] this unit", "put this card into your soul": the card pays for that part.
    pub fn pays_itself(&self) -> bool {
        use crate::cards::effects::ExtraCost as E;
        self.rest || self.soul_self || self.retire_self || self.extra.iter().any(|e| matches!(e, E::SelfTo(_) | E::SelfLock | E::SelfIn))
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
        if self.gauge > 0 {
            parts.push(format!("pay {} gauge", self.gauge));
        }
        if self.discard > 0 {
            parts.push(format!("discard {}", self.discard));
        }
        if self.retire > 0 {
            parts.push(format!("retire {} {}rear-guard(s)", self.retire, if self.retire_other { "other " } else { "" }));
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
        parts.extend(self.extra.iter().map(|e| e.describe()));
        if parts.is_empty() {
            "none".to_string()
        } else {
            let mut s = parts.join(", ");
            for o in &self.or { s.push_str(&format!(" or {}", o.display_text())); }
            s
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
    /// the mark of its series, as the official site gives it: see `Series::of`
    #[serde(default)]
    pub regulation: String,
    /// TEXT_REV when this record was saved; older texts lost clan names
    #[serde(default)]
    pub text_rev: u32,
}

/// Raise when the way card texts are saved changes, so saved cards refresh.
pub const TEXT_REV: u32 = 1;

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
    /// [1/Fight], [Divine Skill] and [Unique Skill]: used up for the rest of the fight
    pub limit: Option<&'static str>,
    pub any: bool,
    pub optional: bool,
    pub cost: Option<Cost>,
    pub text: String,
    pub manual_note: Option<String>,
    /// the printed "if" conditions, readable by the effect watcher
    pub needs: Vec<crate::cards::effects::Cond>,
    /// given by an effect until then, not printed on the card
    pub granted: Option<Duration>,
    /// abilities this [CONT] gives to units
    pub gives: Vec<crate::cards::effects::Give>,
    /// every flag this [CONT] can give, if known: lets `has_flag` skip the others
    pub can_flag: Option<Vec<String>>,
    /// which [CONT] gave this ability
    pub from_cont: Option<String>,
    /// what the effect does, step by step: the bot reads it
    pub does: Option<Arc<Vec<crate::cards::effects::Step>>>,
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
    /// false: the game could not read what playing it requires
    pub known: bool,
    pub needs: Vec<crate::cards::effects::Cond>,
    pub cost: Option<Cost>,
    pub text: String,
    pub effect: Option<AbilityEffect>,
    pub does: Option<Arc<Vec<crate::cards::effects::Step>>>,
    pub ease: Ease,
}

/// What makes an order easier to play.
#[derive(Debug, Clone, Default)]
pub struct Ease {
    /// "If ..., this can be played without paying the cost"
    pub free: Vec<crate::cards::effects::Cond>,
    /// "If ..., this can be played while ignoring grade"
    pub any_grade: Vec<crate::cards::effects::Cond>,
    /// "This cost is reduced by [Counter-Blast 1] for each ..."
    pub less: Option<crate::cards::effects::Per>,
}

/// The data of a card, as a card in a match holds it. Copies of a match (the bot thinks with them)
/// share it, and whoever changes it gets a copy of its own first, so it is used like a `CardDef`.
#[derive(Clone)]
pub struct SharedDef(std::sync::Arc<CardDef>);

impl From<CardDef> for SharedDef { fn from(d: CardDef) -> Self { SharedDef(std::sync::Arc::new(d)) } }
impl std::ops::Deref for SharedDef {
    type Target = CardDef;
    fn deref(&self) -> &CardDef { &self.0 }
}
impl std::ops::DerefMut for SharedDef { fn deref_mut(&mut self) -> &mut CardDef { std::sync::Arc::make_mut(&mut self.0) } }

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
    /// character icon: "aichi", "kai" ...
    pub icon: String,
    pub text: String,
    pub image: String,
    /// None for the cards that come with the game, which fit every format
    pub series: Option<Series>,
    pub abilities: Vec<AbilityDef>,
    pub order: Option<OrderDef>,
    pub over_effect: Option<AbilityEffect>,
    pub text_report: Option<TextReport>,
    pub imported: bool,
    pub rules: CardRules,
}

/// Rules printed on a card that are not abilities to use.
#[derive(Debug, Clone, Default)]
pub struct CardRules {
    /// "This card is also regarded as ..." (lower case)
    pub aliases: Vec<String>,
    /// those of them that count while a deck is built too (8.1.5.2)
    pub more_names: Vec<String>,
    pub all_clans: bool,
    /// "This card has <X> as an additional race"
    pub more_groups: Vec<String>,
    /// "This card can only be ridden from ..."
    pub ride_from: Option<crate::cards::effects::CardFilter>,
    pub no_ride: bool,
    /// "You may have up to eight ... in a deck", "You may only have one ... in a deck"
    pub max_copies: Option<usize>,
    /// [Ace Unit]: only one of all of them in a deck
    pub ace: bool,
    /// "may be discarded as a grade 3" while paying for Stride
    pub stride_as: Option<i32>,
    /// Persona cards: their Arcana, and the gauge this one turns into
    pub arcana: Vec<String>,
    pub becomes: Option<String>,
    pub three_arcana: bool,
    /// may be discarded as a heal trigger to call a G Guardian
    pub as_heal: bool,
    pub regalis: bool,
    /// "call this card as a Power 10000/Shield 5000/Critical 1 normal unit with "Boost"": what an order is while it is a unit
    pub as_unit: Option<(i64, i64, i32, Option<SkillIcon>)>,
    /// an order that can be called to (GC) as a trigger unit with this Shield (17.16.13)
    pub guards: Option<i64>,
    /// "Success 20000"
    pub success: Option<i64>,
    /// Buddyfight [Call Cost]; `None` inside means it could not be read
    pub call_cost: Option<Option<Cost>>,
    /// "cannot be normal called", "You cannot play this card"
    pub no_call: bool,
    /// other cards whose normal ride with this one counts as a Persona Ride
    pub persona_from: Vec<crate::cards::effects::CardFilter>,
    /// "the normal ride on this unit by ... is regarded as persona ride too"
    pub persona_by: Vec<crate::cards::effects::CardFilter>,
    /// what this card may be placed on with overDress / XoverDress
    pub dress: Vec<(crate::cards::effects::CardFilter, usize)>,
    pub arms: Vec<String>,
    pub energy_max: Option<usize>,
    /// "This card can be played from drop"
    pub play_from: Option<String>,
    /// carries the [Glitter] keyword
    pub glitter: bool,
    /// "If this card is face up, you can [Stride] without paying the cost"
    pub free_stride: bool,
    /// the card to discard for this unit's [Stride], if it does not go by the sum of the grades:
    /// "a grade 3 card with "Chronojet" in its card name"
    pub stride_card: Option<crate::cards::effects::CardFilter>,
    /// [Ultimate Stride] (14.13)
    pub ultimate: bool,
    /// "cannot be turned face up by abilities"
    pub no_flip: bool,
    /// what a card says about itself while its conditions hold
    pub when: Vec<SelfRule>,
    /// Music orders: no unit can be put on the circle this one lies on
    pub keeps_circle: bool,
    /// and it goes to the soul, not to the drop zone, in its player's end phase
    pub ends_in_soul: bool,
}

#[derive(Debug, Clone)]
pub struct SelfRule { pub conds: Vec<crate::cards::effects::Cond>, pub what: SelfWhat }

#[derive(Debug, Clone, PartialEq)]
pub enum SelfWhat {
    /// "You may pay "..." as the cost for [Stride]" (see `textparse::stride_way`)
    StrideWay(String),
    /// "This card may [Stride] without paying the cost"
    FreeStride,
    /// "may be discarded as a grade 3" for the [Stride] of certain G units
    StrideAsFor(i32, Box<crate::cards::effects::CardFilter>),
    /// also regarded as this card name
    Alias(String),
    /// also of this clan, nation or race
    Group(String),
    /// "is only from <X>"
    Only(String),
    Grade(i32),
    GradeIs(i32),
    /// "It can be called as a grade 1"
    CallAs(i32),
    /// cannot be called to (RC) by hand / to (GC)
    NoNormalCall,
    NoGuard,
    /// regarded as this name when another card is ridden over it
    AliasUnderRide(String),
    /// cannot be called to (RC)
    NoCall,
    /// may only be called to such a circle; `effects`: by effects, too
    OnlyOn { center: bool, mark: Option<String>, token: bool, effects: bool },
    /// while it pays for [Stride]
    StrideGrade(i32),
    StrideAs(i32),
    /// "it may be regarded as retiring two": worth so many cards when a cost is paid that way
    /// (`how`: "retire", "soul", "discard", "blast"); `by`: whose ability asks for it
    Counts { how: &'static str, n: usize, vg: bool, by: Option<crate::cards::effects::CardFilter> },
    /// cannot be ridden by the ride of the turn
    NoRide,
    /// cannot [Stride]: "This card can only be [Stride] if ..." the other way round
    NoStride,
    /// "This card is regarded as a G unit"
    GUnit,
    /// "it may be discarded as a grade 3": while it pays, this card may count as one of these grades.
    /// `from`: where it is given from; `to`: how, any way at all if it is not said
    PaysAs { from: crate::cards::effects::Zone, to: Option<crate::cards::effects::Dest>, by: Payee, grades: Vec<i32> },
    /// "you may [Soul-Blast] cards with "X" in their card names from your soul as any grade from 0
    /// to 4": the same for the cards that pay for this one's ability
    TakesAs { from: crate::cards::effects::Zone, to: Option<crate::cards::effects::Dest>, cards: Box<crate::cards::effects::CardFilter>, grades: Vec<i32> },
}

/// Whose ability asks for the cost: any card's, "your vanguard's", or "your G unit's" ([Stride], too).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Payee { Any, Vanguard, GUnit }

impl CardDataRecord {
    fn imported_gap(&self) -> bool {
        self.text.contains("  ")
    }

    /// The first perfect guards are older than the word Sentinel. They are sentinels all the
    /// same, and the 0 on them is their shield, not a gap in the data.
    fn old_perfect_guard(&self) -> bool {
        let t = self.text.to_lowercase();
        self.card_type == CardType::Unit && self.shield == 0 && t.contains("placed on (gc)") && t.contains("discard") && t.contains("cannot be hit until end of that battle")
    }

    /// What nearly every unit of its kind has, for the cards whose shield a site leaves out.
    fn usual_shield(&self, series: Option<Series>) -> i64 {
        match (self.trigger, self.grade, series) {
            (Some(TriggerType::Over), ..) => 50000,
            (Some(TriggerType::Draw), ..) => 5000,
            (Some(TriggerType::Stand), ..) => 10000,
            (Some(_), _, Some(Series::Og)) if self.regulation != "P" => 10000,
            (Some(_), ..) => 15000,
            (None, 0, Some(Series::D)) | (None, 1, Some(Series::Og | Series::D)) | (None, 2, _) => 5000,
            _ => 10000,
        }
    }
}

impl CardDef {
    pub fn is_unit(&self) -> bool {
        matches!(self.card_type, CardType::Unit | CardType::G) || self.pseudo.as_deref() == Some("protect")
    }

    pub fn is_order(&self) -> bool {
        self.card_type == CardType::Order
    }

    /// A Music order lies on a circle for the rest of the turn it is played in (17.4).
    pub fn is_music(&self) -> bool { self.is_order() && self.race.split('/').any(|r| r.trim().eq_ignore_ascii_case("music")) }

    /// An order that is there to guard with: played as an order it does nothing.
    pub fn only_guards(&self) -> bool {
        let about_guarding = |a: &AbilityDef| a.zones.iter().all(|z| z == "GC") || a.on.as_deref() == Some("retired");
        self.is_order() && self.rules.guards.is_some() && self.order.as_ref().is_none_or(|o| o.does.is_none()) && self.abilities.iter().all(about_guarding)
    }

    /// May it be the first vanguard?
    pub fn can_start(&self) -> bool {
        self.card_type == CardType::Unit && self.grade == 0
    }

    pub fn from_record(mut rec: CardDataRecord) -> Self {
        // cards saved by an older version, or sent by one
        crate::cards::facts::correct(&mut rec);
        // what is left of the Japanese text in the official English one
        for (from, to) in [
            ("クリティカルトリガー@ triggers", "critical triggers"),
            ("このユニットの[Power] +3000", "this unit gets [Power] +3000"),
            ("あなたの他のリアガードを１枚選び,呪縛する", "Choose another of your rear-guards, and lock it"),
            ("相手のリアガードを１枚選び,呪縛する。", "choose one of your opponent's rear-guards, and lock it."),
            ("turn it face upる", "turn it face up"),
            ("自@", "[AUTO]"),
            // "自" once more, put into English as a word
            ("gets \"Own(VC/RC):", "gets \"[AUTO](VC/RC):"),
            // other cards' names that the texts misspell, some of them on the printed card, too
            ("Knight of Transcience", "Knight of Transience"),
            ("Dragonic Kaiser Vermilion", "Dragonic Kaiser Vermillion"),
            ("Witch Doctor of Langour", "Witch Doctor of Languor"),
            ("Extreme Battler, Gachibatall", "Extreme Battler, Headstrong-battle"),
            ("Acquainted with the \"Strongest\", Guan Yu", "Familiar with the \"Strongest\", Guan Yu"),
            ("Trick&Treat!", "Trick & Treat!"),
            ("your other \"Jewel Knight\" rear-guards", "your other rear-guards with \"Jewel Knight\" in their card names"),
        ] {
            if rec.text.contains(from) { rec.text = rec.text.replace(from, to); }
        }
        if ["&", "<<", ">>", "<br", "<img"].iter().any(|x| rec.text.contains(x)) { rec.text = crate::scraper::clean_text(&rec.text); }
        // tags the list prints without their brackets: "AUTO(VC/RC):When ...", "AUTO2:When ...", "it gets "AUTO](VC):..."
        static BARE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r#"(?m)(^\s*|")(AUTO|ACT|CONT)(?:\]|\d)?([:(\[])"#).unwrap());
        if ["AUTO", "ACT", "CONT"].iter().any(|t| rec.text.contains(t)) && BARE.is_match(&rec.text) { rec.text = BARE.replace_all(&rec.text, "$1[$2]$3").into_owned(); }
        // names as the card texts print them
        for (code, sign) in [("&hearts;", "♥"), ("&hearts", "♥"), ("&#9829;", "♥"), ("&#9829", "♥"), ("&#x266B;", "♫"), ("&#x266B", "♫")] {
            if rec.name.contains(code) { rec.name = rec.name.replace(code, sign); }
        }
        // the same race: card texts say <Unison Dragon>
        rec.race = rec.race.replace("Drago-Unison", "Unison Dragon");
        // "none"
        if rec.race.trim_matches(['-', 'ー', '無', ' ']).is_empty() { rec.race.clear(); }
        if let (CardType::Order, Some(t)) = (rec.card_type, crate::cards::facts::order_type(&rec.name)) {
            if !rec.race.to_lowercase().contains(&t.to_lowercase()) { rec.race = if rec.race.is_empty() { t.to_string() } else { format!("{}/{}", t, rec.race) }; }
        }
        let icon = crate::cards::facts::icon(&rec.id, &rec.name).unwrap_or_default().to_string();
        let series = Series::of(&rec.regulation, &rec.id);
        rec.sentinel |= rec.old_perfect_guard();
        let mut shield = rec.shield;
        if shield == 0 && rec.card_type == CardType::Unit && !rec.sentinel && rec.grade <= 2 {
            shield = rec.usual_shield(series);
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
        // texts saved by older versions lost their <clan> names and left a gap:
        // mark the gap so the restriction is not silently ignored
        let text = if let Some(own) = crate::cards::entries::of(&rec.id) {
            own.to_string()
        } else if rec.text_rev == 0 && rec.imported_gap() {
            regex::Regex::new(r"([A-Za-z])  ([a-z])").unwrap().replace_all(&rec.text, "$1 <unknown> $2").into_owned()
        } else {
            rec.text.clone()
        };
        let (abilities, report) = crate::cards::textparse::compile(&text);
        let rules = crate::cards::textparse::card_rules(&text);
        if let (CardType::Order, Some(n)) = (rec.card_type, rules.guards) { shield = n; }
        let order = if rec.card_type == CardType::Order {
            let req = crate::cards::textparse::order_requirements(&text);
            let known = req.is_some();
            let (cost, needs, ease) = req.unwrap_or_default();
            let does = crate::cards::textparse::order_steps(&text);
            Some(OrderDef {
                known,
                needs,
                cost,
                text: rec.text.clone(),
                effect: does.clone().map(crate::cards::textparse::scripted),
                does,
                ease,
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
            // 0 is printed on the spirits of SHAMAN KING
            critical: rec.critical.max(0),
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
            icon,
            text: rec.text,
            image: rec.image,
            series,
            abilities,
            order,
            over_effect: crate::cards::textparse::compile_over_effect(&text),
            text_report: Some(report),
            imported: true,
            rules,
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
