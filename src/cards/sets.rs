//! The list of sets (booster packs, trial decks …) behind the deck builder's set filter.
//! A copy ships with the game; the official site's product list keeps it up to date.

use regex::Regex;
use std::collections::BTreeMap;

const SHIPPED: &str = include_str!("sets.txt");
pub const SETS_PATH: &str = "data/cards/sets.txt";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetInfo {
    /// what the card numbers start with: "DZ-BT05"
    pub code: String,
    pub name: String,
    /// the official site's number for the product; empty if it has none
    pub site_id: String,
    /// "2024-11-08", or empty
    pub date: String,
    pub booster: bool,
}

/// "DZ-BT05" is number 5 of the "DZ-BT" sets.
pub fn split_code(code: &str) -> (&str, u32) {
    let fam = code.trim_end_matches(|c: char| c.is_ascii_digit());
    (fam, code[fam.len()..].parse().unwrap_or(0))
}

/// The set a card number belongs to. Cards saved from a site without card numbers have none.
pub fn code_of(card_id: &str) -> Option<&str> {
    card_id.split_once('/').map(|(c, _)| c).filter(|c| !c.is_empty())
}

/// A card's number, or the site that a card without one is from.
pub fn number_or_site(card_id: &str) -> &str {
    match card_id.split_once('-') {
        Some(("VCIO", _)) => "vanguardcard.io",
        Some(("WIKI", _)) => "Vanguard Wiki",
        _ => card_id,
    }
}

/// What a kind of set is called: "DZ-BT" is "DZ-BT  Booster Packs".
pub fn family_label(fam: &str) -> String {
    let kind = match fam.rsplit('-').next().unwrap_or(fam) {
        "BT" => "Booster Packs",
        "EB" => "Extra Boosters",
        "TB" => "Title Boosters",
        "TBP" => "Title Boosters Premium",
        "LBT" => "Lyrical Boosters",
        "CB" => "Clan Boosters",
        "CHB" => "Character Boosters",
        "TCB" => "Technical Boosters",
        "CMB" => "Comic Boosters",
        "RC" => "Revival Collections",
        "FC" => "Fighters Collections",
        "SS" => "Special Series",
        "VS" => "V Clan Collections",
        "TD" => "Trial Decks",
        "TTD" => "Title Trial Decks",
        "MT" => "Mega Trial Decks",
        "SD" => "Start Decks",
        "LD" => "Legend Decks",
        "PS" => "Premium Sets",
        "PR" | "TPR" => "Promo Cards",
        "MBT" => "Masked Rider Boosters",
        "MTD" => "Masked Rider Trial Decks",
        "SBT" => "Super Sentai Boosters",
        "STD" => "Super Sentai Trial Decks",
        "ATD" | "GTD" | "LTD" | "THD" => "Trial Decks",
        "MB" if fam != "MB" => "Mini Boosters",
        "CS" => "Collections",
        "PV" => "P & V Special Series",
        "BCS" | "BSF" | "BSFo" | "BSL" | "BRO" | "BWC" => "Event Promos",
        _ => "",
    };
    if kind.is_empty() { fam.to_string() } else { format!("{}  {}", fam, kind) }
}

/// Read the official product list. Buddyfight products are left out.
pub fn from_products(v: &serde_json::Value) -> Vec<SetInfo> {
    let code_re = Regex::new(r"^\s*\[(?:VGE-)?([A-Z0-9-]+?)(?:~(\d+))?\]\s*(.*)$").unwrap();
    let long = Regex::new(r"^(?:Cardfight!! Vanguard )?(?:(?:Title |Lyrical |Extra |[VP][ -])?(?:Booster(?: Pack)?(?: Premium)?|Special Series|Start Deck|Trial Deck) \d+:? ?)?").unwrap();
    let text = |it: &serde_json::Value, k: &str| match it.get(k) {
        Some(serde_json::Value::String(s)) => s.trim().replace(['\t', '\n'], " "),
        Some(serde_json::Value::Number(n)) => n.to_string(),
        _ => String::new(),
    };
    let mut out = Vec::new();
    for it in v.get("items").and_then(|i| i.as_array()).into_iter().flatten() {
        let full = text(it, "name");
        if full.contains("Buddyfight") { continue; }
        let Some(c) = code_re.captures(&full) else { continue };
        let short = long.replace(&c[3], "").trim().to_string();
        let name = if short.is_empty() { c[3].trim().to_string() } else { short };
        let (fam, first) = split_code(&c[1]);
        let last = c.get(2).and_then(|m| m.as_str().parse().ok()).unwrap_or(first).min(first + 20);
        for n in first..=last {
            out.push(SetInfo {
                code: format!("{}{:02}", fam, n),
                name: name.clone(),
                site_id: text(it, "id"),
                date: text(it, "release_date"),
                booster: text(it, "category_type") == "booster",
            });
        }
    }
    // promos are one product there, but have card numbers of their own
    for code in ["D-PR", "V-PR", "PR"] {
        out.push(SetInfo { code: code.into(), name: "Promo cards".into(), site_id: String::new(), date: String::new(), booster: false });
    }
    out
}

pub fn to_lines(sets: &[SetInfo]) -> String {
    sets.iter().map(|s| format!("{}\t{}\t{}\t{}\t{}\n", s.code, s.site_id, s.date, if s.booster { "b" } else { "-" }, s.name)).collect()
}

pub fn from_lines(text: &str) -> Vec<SetInfo> {
    text.lines()
        .filter_map(|l| {
            let mut p = l.splitn(5, '\t').map(str::to_string);
            let (code, site_id, date, b, name) = (p.next()?, p.next()?, p.next()?, p.next()?, p.next()?);
            (!code.is_empty()).then_some(SetInfo { code, name, site_id, date, booster: b == "b" })
        })
        .collect()
}

/// The sets that ship with the game, with what was read from the official site since.
pub fn load() -> Vec<SetInfo> {
    let newer = std::fs::read_to_string(SETS_PATH).unwrap_or_default();
    merge(from_lines(SHIPPED), from_lines(&newer))
}

pub fn merge(old: Vec<SetInfo>, newer: Vec<SetInfo>) -> Vec<SetInfo> {
    let mut all: BTreeMap<String, SetInfo> = BTreeMap::new();
    for s in old.into_iter().chain(newer) {
        all.insert(s.code.clone(), s);
    }
    all.into_values().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn product_names_become_sets() {
        let v = serde_json::json!({"items": [
            {"id": "255", "name": "[VGE-DZ-BT14] Cardfight!! Vanguard Booster Pack 14: Envoys of Dawn", "category_type": "booster", "release_date": "2026-06-26"},
            {"id": "219", "name": "[VGE-DZ-TD01~06] Cardfight!! Vanguard Start Up Trial Decks", "category_type": "trial", "release_date": "2024-04-19"},
            {"id": "87", "name": "[G-TTD1] Touken Ranbu -ONLINE-", "category_type": "trial", "release_date": "2017-02-03"},
            {"id": "5", "name": "[BT01]Descent of the King of Knights", "category_type": "booster", "release_date": "2011-12-10"},
            {"id": "260", "name": "[VGE-DZ-TB03] Cardfight!! Vanguard Title Booster 03: Future Card Buddyfight", "category_type": "booster", "release_date": "2026-11-20"},
            {"id": "0", "name": "PR cards", "category_type": "pr"}
        ]});
        let s = from_products(&v);
        let codes: Vec<&str> = s.iter().map(|x| x.code.as_str()).collect();
        assert_eq!(codes, ["DZ-BT14", "DZ-TD01", "DZ-TD02", "DZ-TD03", "DZ-TD04", "DZ-TD05", "DZ-TD06", "G-TTD01", "BT01", "D-PR", "V-PR", "PR"]);
        assert_eq!(s[0].name, "Envoys of Dawn");
        assert!(s[0].booster && !s[1].booster);
        assert_eq!(s[8].name, "Descent of the King of Knights");
        assert_eq!(from_lines(&to_lines(&s)), s, "saving and loading keeps everything");
    }

    #[test]
    fn shipped_list_is_complete() {
        let s = from_lines(SHIPPED);
        assert!(s.len() > 250, "{}", s.len());
        for c in ["BT01", "BT17", "G-BT14", "V-BT12", "D-BT13", "DZ-BT05", "D-PR"] {
            assert!(s.iter().any(|x| x.code == c), "{} is missing", c);
        }
        assert!(s.iter().all(|x| !x.name.is_empty() && !x.name.contains("Buddyfight")));
        assert_eq!(split_code("DZ-BT05"), ("DZ-BT", 5));
        assert_eq!(split_code("D-PR"), ("D-PR", 0));
        assert_eq!(code_of("DZ-BT05/001EN"), Some("DZ-BT05"));
        assert_eq!(code_of("VCIO-877"), None);
        assert_eq!((number_or_site("VCIO-877"), number_or_site("BT01/001EN")), ("vanguardcard.io", "BT01/001EN"));
    }
}
