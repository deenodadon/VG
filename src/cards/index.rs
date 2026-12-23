//! Every card: number, name, stats, nation, clan and picture address, so the deck builder
//! can search, filter and sort all of them at once. A copy ships with the game:
//! - every card of the official site. Their texts are not in it: they are read from the
//!   site when a card is looked at. Cards released later are read from there too, and kept
//!   beside it.
//! - the cards that only the Cardfight!! Vanguard Wiki and vanguardcard.io have, mostly
//!   Japanese and Thai ones, with their texts, and the names under which those two sites
//!   list cards the official site calls something else.

use super::sets::{self, SetInfo};
use super::{CardDataRecord, CardType};
use crate::scraper::{online, record_from_api};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Read;
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::time::Duration;

const SHIPPED: &[u8] = include_bytes!("cardlist.tsv.gz");
const OTHER_SITES: &[u8] = include_bytes!("othersites.json.gz");
const NEWER_PATH: &str = "data/cards/cardlist.tsv";
const COLUMNS: [&str; 16] = [
    "card_number", "card_name", "card_kind", "grade", "power", "shield", "critical", "country", "country2", "clan", "tribe",
    "skill_icon", "card_trigger", "regulation", "expansion", "picture",
];
/// The site lists a set before all its cards are there.
const NEW_FOR_DAYS: i64 = 150;

pub struct IndexCard {
    /// name in small letters without accents, to search and sort by
    pub key: String,
    /// what other sites call it
    pub other_names: Vec<String>,
    /// the text is there too
    pub complete: bool,
    pub record: CardDataRecord,
}

impl IndexCard {
    pub fn new(record: CardDataRecord, complete: bool) -> Self {
        IndexCard { key: fold(&record.name), other_names: Vec::new(), complete, record }
    }

    /// Whether every word is in the name or number, or in one of its other names.
    pub fn is_called(&self, words: &[&str]) -> bool {
        let id = self.record.id.to_lowercase();
        words.iter().all(|w| self.key.contains(w) || id.contains(w)) || self.other_names.iter().any(|n| words.iter().all(|w| fold(n).contains(w)))
    }
}

#[derive(Default)]
pub struct CardIndex {
    /// in order of name, then number
    pub cards: Vec<IndexCard>,
    pub by_id: HashMap<String, usize>,
    /// the sets the cards belong to
    pub codes: Vec<String>,
    /// all names, and those of pages that are no card of a deck
    known: HashSet<String>,
}

impl CardIndex {
    pub fn knows(&self, name: &str) -> bool {
        self.known.contains(&loose(name)) || self.known.contains(&loose(without_note(name)))
    }
}

/// What the other sites add.
#[derive(serde::Serialize, serde::Deserialize, Default)]
struct OtherSites {
    cards: Vec<CardDataRecord>,
    /// (name there, name here); nothing here for what is no card of a deck
    names: Vec<(String, String)>,
}

impl OtherSites {
    fn shipped() -> OtherSites {
        serde_json::from_reader(flate2::read::GzDecoder::new(OTHER_SITES)).unwrap_or_default()
    }
}

/// How names are compared between sites, which differ in signs and spaces.
fn loose(name: &str) -> String {
    fold(name).chars().filter(|c| c.is_alphanumeric()).collect()
}

/// "Blaster Blade (V Series)" is "Blaster Blade".
fn without_note(name: &str) -> &str {
    name.strip_suffix(')').and_then(|n| n.rsplit_once('(')).map_or(name, |(n, _)| n.trim_end())
}

/// Small letters, no accents, one kind of apostrophe: "Fantôme" is found as "fantome", and
/// "PR♥ISM" as "prism".
pub fn fold(s: &str) -> String {
    s.trim()
        .chars()
        .filter(|c| *c != '♥')
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'à' | 'á' | 'â' | 'ä' | 'ã' => 'a',
            'è' | 'é' | 'ê' | 'ë' => 'e',
            'ì' | 'í' | 'î' | 'ï' => 'i',
            'ò' | 'ó' | 'ô' | 'ö' | 'ō' => 'o',
            'ù' | 'ú' | 'û' | 'ü' | 'ū' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            '∀' => 'a',
            'я' => 'r',
            '’' | '‘' => '\'',
            '“' | '”' => '"',
            c => c,
        })
        .collect()
}

/// What to sort a name by: quotes and signs at its start do not count.
pub fn sort_key(folded: &str) -> &str {
    folded.trim_start_matches(|c: char| !c.is_alphanumeric())
}

/// The rows of a list, and how many cards the site had for each set.
#[derive(Default, Clone)]
struct Rows {
    /// by card number
    cards: BTreeMap<String, String>,
    totals: BTreeMap<String, usize>,
}

impl Rows {
    fn read(&mut self, text: &str) {
        for l in text.lines() {
            let mut p = l.split('\t');
            match p.next() {
                Some("#") => {
                    if let (Some(k), Some(Ok(n))) = (p.next(), p.next().map(str::parse)) { self.totals.insert(k.into(), n); }
                }
                Some(id) if l.matches('\t').count() == COLUMNS.len() - 1 => { self.cards.insert(id.into(), l.into()); }
                _ => {}
            }
        }
    }

    fn shipped() -> Rows {
        let mut text = String::new();
        let _ = flate2::read::GzDecoder::new(SHIPPED).read_to_string(&mut text);
        let mut r = Rows::default();
        r.read(&text);
        r
    }

    /// `shipped`: the list as it came with the game, which `others` was compared with.
    fn index(&self, shipped: &Rows, others: OtherSites) -> CardIndex {
        let mut cards: Vec<IndexCard> = self.cards.values().filter_map(|l| card_of(l)).map(|r| IndexCard::new(r, false)).collect();
        // a card of another site leaves when the official site has it: under the same
        // number, or under the same name since
        let official: HashMap<&str, &CardDataRecord> = cards.iter().map(|c| (c.record.id.as_str(), &c.record)).collect();
        let since: HashSet<String> = official.iter().filter(|(id, _)| !shipped.cards.contains_key(**id)).map(|(_, r)| loose(&r.name)).collect();
        let mut names = others.names;
        let mut more = Vec::new();
        for r in others.cards {
            let same = official.get(format!("{}EN", r.id).as_str()).filter(|o| (o.grade, o.power) == (r.grade, r.power) && o.nation == r.nation);
            match same {
                Some(o) => names.push((r.name, o.name.clone())),
                None if since.contains(&loose(&r.name)) => {}
                None => more.push(IndexCard::new(r, true)),
            }
        }
        cards.extend(more);
        cards.sort_by(|a, b| (sort_key(&a.key), &a.record.id).cmp(&(sort_key(&b.key), &b.record.id)));

        let mut by_name: HashMap<String, Vec<usize>> = HashMap::new();
        for (i, c) in cards.iter().enumerate() { by_name.entry(loose(&c.record.name)).or_default().push(i); }
        for (there, here) in &names {
            for i in by_name.get(&loose(here)).into_iter().flatten() { cards[*i].other_names.push(there.clone()); }
        }
        let known = by_name.into_keys().chain(names.iter().map(|n| loose(&n.0))).collect();
        let by_id = cards.iter().enumerate().map(|(i, c)| (c.record.id.clone(), i)).collect();
        let mut codes: Vec<String> = cards.iter().filter_map(|c| sets::code_of(&c.record.id)).map(String::from).collect();
        codes.sort();
        codes.dedup();
        CardIndex { cards, by_id, codes, known }
    }
}

fn row_of(it: &serde_json::Value) -> String {
    let field = |k: &&str| match it.get(k) {
        Some(serde_json::Value::String(s)) => s.split_whitespace().collect::<Vec<_>>().join(" "),
        Some(serde_json::Value::Number(n)) => n.to_string(),
        _ => String::new(),
    };
    COLUMNS.iter().map(field).collect::<Vec<_>>().join("\t")
}

/// The title boosters of another game, Buddyfight. A few of their cards name no nation.
const BUDDYFIGHT: [&str; 2] = ["DZ-TB01", "DZ-TB03"];

/// None for what is no card of a deck: tokens, markers, crests. Buddyfight is left out.
fn card_of(line: &str) -> Option<CardDataRecord> {
    let parts: Vec<&str> = line.split('\t').collect();
    if matches!(parts[2], "4" | "9") || parts[7] == "Buddyfight" || parts[8] == "Buddyfight" { return None; }
    if sets::code_of(parts[0]).is_some_and(|c| BUDDYFIGHT.contains(&c)) { return None; }
    let v = COLUMNS.iter().zip(&parts).map(|(k, x)| (k.to_string(), serde_json::Value::from(*x))).collect();
    let record = record_from_api(&serde_json::Value::Object(v));
    (!record.name.is_empty() && record.card_type != CardType::Crest).then_some(record)
}

/// Load the list in the background, then look for cards released since. The list comes
/// again if there were any.
pub fn load() -> Receiver<Arc<CardIndex>> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let shipped = Rows::shipped();
        let mut all = shipped.clone();
        let newer = std::fs::read_to_string(NEWER_PATH).unwrap_or_default();
        all.read(&newer);
        if tx.send(Arc::new(all.index(&shipped, OtherSites::shipped()))).is_err() { return; }

        // once a day is enough
        let fresh = std::fs::metadata(NEWER_PATH).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|e| e < Duration::from_secs(20 * 3600)));
        if fresh { return; }
        let had = all.cards.clone();
        let known = sets::merge(sets::load(), online::fetch_sets_now(&online::agent()).unwrap_or_default());
        let read = add_new_cards(&mut all, known, today());
        if all.cards != had { let _ = tx.send(Arc::new(all.index(&shipped, OtherSites::shipped()))); }
        if read {
            let mut out: String = all.totals.iter().filter(|(k, n)| shipped.totals.get(*k) != Some(n)).map(|(k, n)| format!("#\t{}\t{}\n", k, n)).collect();
            for (id, l) in &all.cards {
                if shipped.cards.get(id) != Some(l) { out.push_str(l); out.push('\n'); }
            }
            let _ = std::fs::create_dir_all("data/cards");
            let _ = std::fs::write(NEWER_PATH, out);
        }
    });
    rx
}

/// Days since 1970 of "2026-12-11".
fn day_number(date: &str) -> Option<i64> {
    let mut p = date.split('-').map(|x| x.parse::<i64>().ok());
    let (y, m, d) = (p.next()??, p.next()??, p.next()??);
    let (y, m) = if m <= 2 { (y - 1, m + 9) } else { (y, m - 3) };
    let (era, yoe) = (y.div_euclid(400), y.rem_euclid(400));
    Some(era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + (153 * m + 2) / 5 + d - 1 - 719_468)
}

fn today() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64 / 86_400)
}

/// Sets that may have cards the list does not: unknown ones and recent ones.
fn to_check(rows: &Rows, sets: &[SetInfo], today: i64) -> Vec<SetInfo> {
    let mut seen = std::collections::BTreeSet::new();
    sets.iter()
        .filter(|s| !s.site_id.is_empty() && (!rows.totals.contains_key(&s.site_id) || day_number(&s.date).is_some_and(|d| today - d < NEW_FOR_DAYS)))
        .filter(|s| seen.insert(s.site_id.clone()))
        .cloned()
        .collect()
}

/// Read the sets whose number of cards changed. False if the site could not be read.
fn add_new_cards(rows: &mut Rows, sets: Vec<SetInfo>, today: i64) -> bool {
    let agent = online::agent();
    // promos are added all the time
    let mut checks = vec![("D-PR".to_string(), vec![("keyword".to_string(), "D-PR/".to_string())])];
    checks.extend(to_check(rows, &sets, today).into_iter().map(|s| (s.site_id.clone(), vec![("expansion".to_string(), s.site_id)])));
    for (key, query) in checks {
        let mut got = 0;
        for page in 1.. {
            let Ok((items, total)) = online::official_page(&agent, &query, page) else { return false };
            if rows.totals.get(&key) == Some(&total) { break; }
            got += items.len();
            for it in &items {
                let l = row_of(it);
                let id = l.split('\t').next().unwrap_or("").to_string();
                if !id.is_empty() { rows.cards.insert(id, l); }
            }
            if items.is_empty() || got >= total {
                rows.totals.insert(key.clone(), total);
                break;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    true
}

#[cfg(test)]
pub fn shipped_index() -> CardIndex {
    let r = Rows::shipped();
    r.index(&r, OtherSites::shipped())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shipped_cards() {
        let ix = shipped_index();
        assert!(ix.cards.len() > 25_000, "{}", ix.cards.len());
        let bb = &ix.cards[ix.by_id["D-BT05/005EN"]].record;
        assert_eq!((bb.name.as_str(), bb.grade, bb.power, bb.nation.as_str(), bb.clan.as_str()), ("Blaster Blade", 2, 10000, "Keter Sanctuary", "Royal Paladin"));
        assert!(bb.image.starts_with("https://en.cf-vanguard.com/"));
        assert!(!ix.cards.iter().any(|c| c.record.name.contains("&#") || c.record.name.contains("&hearts")), "signs, not their codes");
        assert!(ix.cards.iter().all(|c| !c.record.nation.contains("Buddyfight") && !c.record.id.starts_with("DZ-TB01")));
        assert!(ix.by_id.contains_key("DZ-SS05/CR01EN"), "a card of the Dragon Empire, whatever its name says");
        assert!(ix.cards.windows(2).all(|w| sort_key(&w[0].key) <= sort_key(&w[1].key)), "in order of name");
        assert!(ix.codes.iter().any(|c| c == "DZ-BT17"));
    }

    #[test]
    fn other_sites_join_in() {
        let ix = shipped_index();
        let called = |q: &str| {
            let words: Vec<&str> = q.split(' ').collect();
            ix.cards.iter().filter(|c| c.is_called(&words)).map(|c| c.record.name.as_str()).collect::<std::collections::BTreeSet<_>>()
        };
        // the name another site has for an official card
        assert_eq!(called("devil, codok").into_iter().collect::<Vec<_>>(), ["Desire Devil, Kodooku"]);
        assert!(called("prism image vert").contains("PR♥ISM-Image, Vert"), "{:?}", called("prism image"));
        // a Japanese card, with its text
        let c = &ix.cards[ix.by_id["D-TB06/017"]];
        assert!(c.complete && c.record.persona && c.record.nation == "Monster Strike" && c.record.text.starts_with("[ACT]"));
        assert!(ix.knows("Blaster Blade (V Series)") && ix.knows("Desire Devil, Codok") && ix.knows("\"spirit slayer\" basara") && !ix.knows("Nobody, Really"));

        // once the English version is out, the official card stands alone
        let shipped = Rows::shipped();
        let mut rows = shipped.clone();
        let r = &c.record;
        let line = |id: &str, name: &str| format!("{}\t{}\t1\t{}\t{}\t\t1\t{}\t\t\t\t\t\tD\t1\t", id, name, r.grade, r.power, r.nation);
        rows.cards.insert("D-TB06/017EN".into(), line("D-TB06/017EN", "Basara the Slayer"));
        let after = rows.index(&shipped, OtherSites::shipped());
        assert!(!after.by_id.contains_key("D-TB06/017"));
        assert_eq!(after.cards[after.by_id["D-TB06/017EN"]].other_names, [r.name.clone()]);
        rows.cards.remove("D-TB06/017EN");
        rows.cards.insert("XX/001EN".into(), line("XX/001EN", &r.name));
        assert!(!rows.index(&shipped, OtherSites::shipped()).by_id.contains_key("D-TB06/017"));
    }

    #[test]
    fn dates_and_new_sets() {
        assert_eq!(day_number("1970-01-01"), Some(0));
        assert_eq!(day_number("2024-02-29"), Some(19782));
        assert_eq!(day_number(""), None);
        let mut rows = Rows::default();
        rows.read("#\t5\t100\n#\t255\t254\nbad line\n");
        let set = |code: &str, id: &str, date: &str| SetInfo { code: code.into(), name: "x".into(), site_id: id.into(), date: date.into(), booster: true };
        let sets = [set("BT01", "5", "2012-01-01"), set("DZ-BT14", "255", "2026-06-26"), set("DZ-TD01", "300", "2020-01-01"), set("DZ-TD02", "300", "2020-01-01"), set("PR", "", "")];
        let codes = |day: &str| to_check(&rows, &sets, day_number(day).unwrap()).into_iter().map(|s| s.code).collect::<Vec<_>>();
        assert_eq!(codes("2026-08-01"), ["DZ-BT14", "DZ-TD01"], "recent, and unknown once");
        assert_eq!(codes("2027-08-01"), ["DZ-TD01"]);
    }

    /// Asks the official site: run with `--ignored`.
    #[test]
    #[ignore]
    fn finds_new_cards() {
        let mut rows = Rows::shipped();
        let sets = sets::load();
        let one = sets.iter().find(|s| s.code == "DZ-BT17").unwrap().clone();
        // forget a set, and find it again
        let before = rows.cards.len();
        rows.cards.retain(|id, _| !id.starts_with("DZ-BT17/"));
        rows.totals.remove(&one.site_id);
        let lost = before - rows.cards.len();
        assert!(lost > 200);
        assert!(add_new_cards(&mut rows, vec![one], today()));
        assert!(rows.cards.len() >= before, "{} of {}", rows.cards.len(), before);
        assert!(rows.index(&Rows::shipped(), OtherSites::default()).by_id.contains_key("DZ-BT17/001EN"));
    }
}
