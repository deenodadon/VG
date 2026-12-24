//! What is printed on a card but missing from the official card list: order types and
//! character icons, collected from the Vanguard wiki into facts.json, and what the list has
//! wrong about a card, in corrections.tsv.

use super::types::{CardDataRecord, CardType, OrderSubtype, Series, SkillIcon};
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

/// Put right what a site has wrong about a card or leaves out.
pub fn correct(r: &mut CardDataRecord) {
    apply_list(r);
    // printed cards only: the tokens of the game and the cards of the tests say what they mean
    if !r.id.contains('/') && !r.id.starts_with("WIKI-") && !r.id.starts_with("VCIO-") { return; }
    // a text that speaks of a persona ride does not make one
    r.persona &= r.grade >= 3;
    if r.skill.is_none() { r.skill = usual_skill(r); }
}

/// What the official list has wrong.
fn apply_list(r: &mut CardDataRecord) {
    static C: OnceLock<HashMap<&str, &str>> = OnceLock::new();
    let list = C.get_or_init(|| include_str!("corrections.tsv").lines().filter(|l| !l.starts_with('#')).filter_map(|l| l.split_once('\t')).collect());
    let Some(fields) = list.get(r.id.as_str()) else { return };
    /// None for "none"
    fn word<T: serde::de::DeserializeOwned>(v: &str) -> Option<T> { serde_json::from_value(v.into()).ok() }
    let number = |v: &str| v.parse::<i64>().unwrap_or(0);
    let text = |v: &str| if v == "none" { String::new() } else { v.to_string() };
    for (key, v) in fields.split('\t').filter_map(|f| f.split_once('=')) {
        match key {
            "type" => {
                (r.card_type, r.subtype) = match v {
                    "g" | "gguard" => (CardType::G, None),
                    "order" => (CardType::Order, Some(OrderSubtype::Normal)),
                    "blitz" => (CardType::Order, Some(OrderSubtype::Blitz)),
                    "set" => (CardType::Order, Some(OrderSubtype::Set)),
                    "token" => (CardType::Crest, None),
                    _ => (CardType::Unit, None),
                };
                r.gguardian = v == "gguard";
                if r.card_type == CardType::Order { (r.power, r.shield, r.skill) = (0, 0, None); }
            }
            "grade" => r.grade = number(v) as i32,
            "power" => r.power = number(v),
            "shield" => r.shield = number(v),
            "skill" => r.skill = word(v),
            "gift" => r.gift = word(v),
            "persona" => r.persona = v == "yes",
            "trigger" => {
                let (kind, power) = v.split_once(' ').unwrap_or((v, "10000"));
                (r.trigger, r.trigger_power) = (word(kind), number(power));
            }
            "nation" => r.nation = text(v),
            "clan" => r.clan = text(v),
            "race" => r.race = text(v),
            "regulation" => r.regulation = text(v),
            _ => debug_assert!(false, "corrections.tsv: {key}"),
        }
    }
}

/// The icon every unit of a grade has, for the ones a site gives none.
fn usual_skill(r: &CardDataRecord) -> Option<SkillIcon> {
    match (r.card_type, r.grade) {
        (CardType::G, _) => (!r.gguardian).then_some(SkillIcon::Triple),
        (CardType::Unit, 0 | 1) => Some(SkillIcon::Boost),
        (CardType::Unit, 2) => Some(SkillIcon::Intercept),
        (CardType::Unit, 4) if Series::of(&r.regulation, &r.id) == Some(Series::D) => Some(SkillIcon::Triple),
        // the giant of grade 5 drives by what its text says
        (CardType::Unit, g) if g != 5 => Some(SkillIcon::Twin),
        _ => None,
    }
}

/// "Music", "Strategy" ... of an order card
pub fn order_type(name: &str) -> Option<&'static str> { facts().orders.get(&plain(name)).map(String::as_str) }

/// "aichi", "kai" ...: older printings of the same card have no icon
pub fn icon(id: &str, name: &str) -> Option<&'static str> {
    if !facts().icon_sets.iter().any(|s| id.starts_with(s.as_str())) { return None; }
    let name = plain(name);
    facts().icons.iter().find(|(_, v)| v.contains(&name)).map(|(k, _)| k.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cards::{CardDef, GiftType, TriggerType};

    fn blank(id: &str) -> CardDataRecord { serde_json::from_value(serde_json::json!({"id": id, "name": id})).unwrap() }

    #[test]
    fn corrections_can_be_read() {
        let mut lines = 0;
        let mut seen = std::collections::HashSet::new();
        for l in include_str!("corrections.tsv").lines().filter(|l| !l.starts_with('#')) {
            let mut p = l.split('\t');
            let id = p.next().unwrap();
            assert!(seen.insert(id), "twice: {id}");
            let mut n = 0;
            for f in p {
                let (k, v) = f.split_once('=').unwrap_or_else(|| panic!("{l}"));
                let known = match k {
                    "type" => ["unit", "g", "gguard", "order", "blitz", "set", "token"].contains(&v),
                    "grade" | "power" | "shield" => v.parse::<i64>().is_ok_and(|n| (0..=100_000).contains(&n)),
                    "skill" => ["none", "boost", "intercept", "twin", "triple"].contains(&v),
                    "gift" => ["none", "force", "accel", "protect"].contains(&v),
                    "persona" => ["yes", "no"].contains(&v),
                    "trigger" => ["none", "crit 5000", "crit 10000", "draw 5000", "draw 10000", "heal 5000", "heal 10000", "front 10000", "stand 5000", "stand 10000", "over 100000000"].contains(&v),
                    "nation" | "clan" | "race" => !v.is_empty(),
                    "regulation" => ["D", "V", "G", "P"].contains(&v),
                    _ => false,
                };
                assert!(known, "{l}");
                n += 1;
            }
            assert!(n > 0, "{l}");
            correct(&mut blank(id));
            lines += 1;
        }
        assert!(lines > 1500, "{lines}");
    }

    #[test]
    fn the_list_is_put_right() {
        let ix = crate::cards::index::shipped_index();
        let at = |id: &str| &ix.cards[*ix.by_id.get(id).unwrap_or_else(|| panic!("{id} is missing"))].record;
        let gone = |id: &str| !ix.by_id.contains_key(id);
        // Imaginary Gifts the list leaves out
        for (id, gift) in [("V-BT08/005EN", GiftType::Force), ("D-PV01/254EN", GiftType::Force)] { assert_eq!(at(id).gift, Some(gift), "{id}"); }
        // a set whose columns moved: Blaster Dark has 10000 power, not 13000
        assert_eq!((at("DZ-BT15/034EN").grade, at("DZ-BT15/034EN").power), (2, 10000));
        // units of a joint set listed without their power
        for id in ["D-TB02/SP05EN", "D-TB02/SP06EN"] { assert_eq!((at(id).card_type, at(id).power), (CardType::Unit, 13000), "{id}"); }
        // triggers on cards that are none, and none on cards that are
        assert!(at("DZ-BT08/033EN").trigger.is_none());
        assert_eq!((at("V-EB08/041EN").trigger, at("V-EB08/041EN").trigger_power), (Some(TriggerType::Crit), 10000));
        assert_eq!((at("BT03/054EN").trigger, at("BT03/054EN").trigger_power), (Some(TriggerType::Draw), 5000));
        assert!(ix.cards.iter().all(|c| c.record.trigger.is_none() || c.record.card_type != CardType::G));
        // Persona Ride
        assert!(at("D-BT06/001EN").persona && !at("DZ-TBP02/001EN").persona);
        assert!(ix.cards.iter().all(|c| !c.record.persona || c.record.grade >= 3));
        // every unit has the icon of its grade, but the giant of grade 5 and G guardians
        assert_eq!(at("D-PR/181EN").skill, Some(SkillIcon::Boost));
        for c in &ix.cards {
            let r = &c.record;
            assert!(r.skill.is_some() || r.card_type == CardType::Order || r.gguardian || r.grade == 5, "{} {}", r.id, r.name);
            assert!(r.card_type != CardType::Order || (r.power, r.shield) == (0, 0), "{} {}", r.id, r.name);
        }
        // orders listed as units, a unit listed as a marker, and what cannot be put in a deck
        let song = CardDef::from_record(at("DZ-BT08/EX32EN").clone());
        assert!(song.card_type == CardType::Order && song.subtype == Some(OrderSubtype::Normal) && song.race.contains("Music"), "{}", song.race);
        assert!(CardDef::from_record(at("DZ-BT08/EX25EN").clone()).race.contains("Music"));
        assert_eq!((at("D-PR/1117EN").card_type, at("D-PR/1117EN").power, at("D-PR/1117EN").persona), (CardType::Unit, 13000, true));
        assert!(["DZ-BT08/T01EN", "D-BT01/T01EN", "DZ-BT14/T02EN", "DZ-PS01/TI01EN", "V-GM/0001EN", "DZ-BT15/T01EN"].iter().all(|id| gone(id)));
        // an old sentinel without a shield
        assert_eq!(at("G-TD03/012EN").shield, 0);
        // a nation is not a clan
        assert_eq!((at("G-BT14/002EN").nation.as_str(), at("G-BT14/002EN").clan.as_str()), ("United Sanctuary", ""));
        // SHAMAN KING: spirits deal no damage by themselves
        assert_eq!(CardDef::from_record(at("D-TB03/030EN").clone()).critical, 0);
        assert_eq!(CardDef::from_record(at("D-BT05/005EN").clone()).critical, 1);
        // <Unison Dragon> in the texts, Drago-Unison on the cards
        assert_eq!(CardDef::from_record(at("DZ-BT09/001EN").clone()).race, "Unison Dragon");
    }

    #[test]
    fn saved_cards_are_put_right() {
        // as the version before saved them
        let mut r = blank("V-BT08/005EN");
        (r.grade, r.power) = (3, 13000);
        assert_eq!(CardDef::from_record(r).gift, Some(GiftType::Force));
        let mut r = blank("DZ-BT08/033EN");
        (r.trigger, r.grade) = (Some(TriggerType::Crit), 2);
        assert_eq!(CardDef::from_record(r).trigger, None);
        let mut r = blank("DZ-PS01/TI01EN");
        r.card_type = CardType::Order;
        assert_eq!(CardDef::from_record(r).card_type, CardType::Crest, "a ticket cannot be put in a deck");
        // the same number in a deck of somebody else's making stays as it is
        assert_eq!(CardDef::from_record(blank("XX/001EN")).gift, None);
    }
}
