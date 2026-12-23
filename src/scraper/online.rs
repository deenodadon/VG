//! Cards from the web:
//! - the official card list (en.cf-vanguard.com), through its JSON feed: single cards for
//!   the deck builder, and lists of cards for the card index
//! - vanguardcard.io, through its card search API, and the Cardfight!! Vanguard Wiki
//!   (cardfight.fandom.com), through the MediaWiki API: by name, for cards the card index
//!   does not have yet

use super::{api_get, clean_text};
use crate::cards::index::CardIndex;
use crate::cards::sets::{self, SetInfo};
use crate::cards::{CardDataRecord, CardType, GiftType, OrderSubtype, SkillIcon, TriggerType};
use regex::Regex;
use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, LazyLock};
use std::thread;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    VanguardCardIo,
    Wiki,
}

impl Source {
    pub const ALL: [Source; 2] = [Source::VanguardCardIo, Source::Wiki];

    pub fn label(self) -> &'static str {
        match self {
            Source::VanguardCardIo => "vanguardcard.io",
            Source::Wiki => "Vanguard Wiki",
        }
    }
}

pub enum OnlineEvent {
    /// cards, and the sites that did not answer: "vanguardcard.io (no connection)"
    Results(Vec<CardDataRecord>, Vec<String>),
    Imported(CardDataRecord),
    Failed(String),
}

const MAX_RESULTS: usize = 60;

pub fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(30))
        .user_agent("Mozilla/5.0 (VanguardRS personal deck builder)")
        .build()
}

fn get_json(agent: &ureq::Agent, url: &str) -> Result<serde_json::Value, String> {
    let body = agent
        .get(url)
        .call()
        .map_err(|e| super::reason(&e))?
        .into_string()
        .map_err(|e| e.to_string())?;
    serde_json::from_str(&body).map_err(|_| "unexpected answer".to_string())
}

/// Look on the other sites, in the background, for cards of this name that the index does
/// not have.
pub fn start_search(name: String, index: Arc<CardIndex>) -> Receiver<OnlineEvent> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let agent = agent();
        let mut hits = Vec::new();
        let mut problems = Vec::new();
        for s in Source::ALL {
            match search(&agent, s, &name, &|n| index.knows(n)) {
                Ok(mut h) => hits.append(&mut h),
                Err(e) => problems.push(format!("{} ({})", s.label(), e)),
            }
        }
        let _ = tx.send(OnlineEvent::Results(hits, problems));
    });
    rx
}

/// Cards of one site by name, without those whose name is `known`.
fn search(agent: &ureq::Agent, source: Source, name: &str, known: &dyn Fn(&str) -> bool) -> Result<Vec<CardDataRecord>, String> {
    let name = name.trim();
    if name.is_empty() {
        return Ok(Vec::new());
    }
    match source {
        Source::VanguardCardIo => search_vcio(agent, name, known),
        Source::Wiki => search_wiki(agent, name, known),
    }
}

/// Everything the official site says about one card, in the background.
pub fn read_card(id: String) -> Receiver<Option<CardDataRecord>> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let _ = tx.send(super::fetch_card(&agent(), &id).ok());
    });
    rx
}

/// Download the picture and save the card to the library, in the background. A record
/// from the card index has no text yet (`complete` is false): the card is read first.
pub fn start_import(rec: CardDataRecord, complete: bool) -> Receiver<OnlineEvent> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let agent = agent();
        let mut rec = rec;
        if !complete {
            match super::fetch_card(&agent, &rec.id) {
                // decks refer to the card by the number it was found under
                Ok(full) => rec = CardDataRecord { id: rec.id, ..full },
                Err(e) => {
                    let _ = tx.send(OnlineEvent::Failed(format!("{} could not be added: {}", rec.name, e)));
                    return;
                }
            }
        }
        if !rec.image.is_empty() && rec.image.starts_with("http") {
            match super::download_image(&agent, &rec.image, &rec.id) {
                Ok(p) => rec.image = p,
                Err(e) => {
                    let _ = tx.send(OnlineEvent::Failed(format!("{}: picture download failed ({}); card saved without it", rec.name, e)));
                    rec.image = String::new();
                }
            }
        }
        if let Err(e) = crate::cards::CardDb::save_imported_records(std::slice::from_ref(&rec)) {
            let _ = tx.send(OnlineEvent::Failed(format!("Could not save {}: {}", rec.name, e)));
            return;
        }
        let _ = tx.send(OnlineEvent::Imported(rec));
    });
    rx
}

// ---------------------------------------------------------------- official

/// One page of the official card list, and how many cards the whole answer has.
pub(crate) fn official_page(agent: &ureq::Agent, query: &[(String, String)], page: usize) -> Result<(Vec<serde_json::Value>, usize), String> {
    let mut q = query.to_vec();
    q.push(("per_page".into(), MAX_RESULTS.to_string()));
    q.push(("page".into(), page.to_string()));
    let v = api_get(agent, "cards", &q)?;
    let total = v.get("total").and_then(|t| t.as_u64().or_else(|| t.as_str()?.parse().ok())).ok_or("unexpected answer")? as usize;
    Ok((v.get("items").and_then(|i| i.as_array()).cloned().unwrap_or_default(), total))
}

/// An answer that lost most of its sets is not worth keeping.
pub(crate) fn fetch_sets_now(agent: &ureq::Agent) -> Option<Vec<SetInfo>> {
    let list = sets::from_products(&api_get(agent, "products", &[]).ok()?);
    (list.len() >= 200).then_some(list)
}

/// Look for sets newer than the ones the game knows, in the background, and keep them.
pub fn fetch_sets() -> Receiver<Vec<SetInfo>> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let Some(list) = fetch_sets_now(&agent()) else { return };
        let path = std::path::Path::new(sets::SETS_PATH);
        if let Some(dir) = path.parent() { let _ = std::fs::create_dir_all(dir); }
        let _ = std::fs::write(path, sets::to_lines(&list));
        let _ = tx.send(list);
    });
    rx
}

// --------------------------------------------------------- vanguardcard.io

fn search_vcio(agent: &ureq::Agent, name: &str, known: &dyn Fn(&str) -> bool) -> Result<Vec<CardDataRecord>, String> {
    let url = format!("https://vanguardcard.io/api/search.php?limit={}&n={}&sort=name", MAX_RESULTS, urlencoding::encode(name));
    let v = match agent.get(&url).call() {
        // that is how it says that there is none
        Err(ureq::Error::Status(400, _)) => return Ok(Vec::new()),
        _ => get_json(agent, &url)?,
    };
    let items = v.as_array().cloned().unwrap_or_default();
    Ok(items.iter().map(record_from_vcio).filter(|r| !r.name.is_empty() && !known(&r.name)).collect())
}

fn js(v: &serde_json::Value, key: &str) -> String {
    match v.get(key) {
        Some(serde_json::Value::String(s)) => s.trim().trim_end_matches("}}").to_string(),
        Some(serde_json::Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

fn jnum(v: &serde_json::Value, key: &str) -> Option<i64> {
    match v.get(key) {
        Some(serde_json::Value::Number(n)) => n.as_i64(),
        Some(serde_json::Value::String(s)) => super::first_number(s),
        _ => None,
    }
}

/// Fill in what a site does not say, from the grade and the card text.
fn infer_missing(rec: &mut CardDataRecord) {
    let low = rec.text.to_lowercase();
    if rec.skill.is_none() && rec.card_type == CardType::Unit {
        rec.skill = match rec.grade {
            0 | 1 => Some(SkillIcon::Boost),
            2 => Some(SkillIcon::Intercept),
            3 => Some(SkillIcon::Twin),
            _ => None,
        };
    }
    if rec.skill.is_none() && rec.card_type == CardType::G {
        rec.skill = Some(SkillIcon::Triple);
    }
    if !rec.sentinel {
        rec.sentinel = low.starts_with("[cont]:sentinel") || low.contains("\n[cont]:sentinel") || low.starts_with("sentinel");
    }
    if !rec.persona {
        rec.persona = low.contains("persona ride");
    }
    if rec.card_type == CardType::G {
        rec.gguardian = low.contains("g guardian") || rec.shield > 0;
    }
}

pub fn record_from_vcio(it: &serde_json::Value) -> CardDataRecord {
    let kind = js(it, "type").to_lowercase();
    let trig = js(it, "card_trigger").to_lowercase();
    let text = clean_text(&js(it, "effect").replace("\r\n", "\n"));
    let card_type = if kind.contains("g unit") {
        CardType::G
    } else if kind.contains("order") {
        CardType::Order
    } else if kind.contains("crest") {
        CardType::Crest
    } else {
        CardType::Unit
    };
    let trigger = parse_trigger(&trig);
    let mut rec = CardDataRecord {
        text_rev: crate::cards::TEXT_REV,
        id: format!("VCIO-{}", js(it, "cardnumber")),
        name: clean_text(&js(it, "name")),
        card_type,
        subtype: order_subtype(card_type, &kind),
        grade: jnum(it, "grade").unwrap_or(0) as i32,
        power: jnum(it, "power").unwrap_or(0),
        shield: jnum(it, "shield").unwrap_or(0),
        critical: jnum(it, "critical").unwrap_or(1) as i32,
        skill: None,
        trigger,
        trigger_power: trigger_power(trigger, &trig),
        gift: parse_gift(&js(it, "skillicon").to_lowercase()),
        persona: false,
        sentinel: false,
        gguardian: false,
        stride_cost: 3,
        nation: js(it, "nation"),
        clan: js(it, "clan"),
        race: js(it, "race"),
        text,
        image: js(it, "image_url"),
        regulation: match js(it, "format").as_str() { "Premium" => "G".into(), mark => mark.to_string() },
    };
    infer_missing(&mut rec);
    rec
}

fn order_subtype(t: CardType, kind: &str) -> Option<OrderSubtype> {
    if t != CardType::Order {
        return None;
    }
    // "Blitz Order", or "BOrderX" on the wiki
    Some(if kind.contains("blitz") || kind.contains("border") {
        OrderSubtype::Blitz
    } else if kind.contains("set") || kind.contains("sorder") {
        OrderSubtype::Set
    } else {
        OrderSubtype::Normal
    })
}

fn parse_trigger(s: &str) -> Option<TriggerType> {
    let s = s.to_lowercase();
    if s.contains("over") {
        Some(TriggerType::Over)
    } else if s.contains("crit") {
        Some(TriggerType::Crit)
    } else if s.contains("draw") {
        Some(TriggerType::Draw)
    } else if s.contains("heal") {
        Some(TriggerType::Heal)
    } else if s.contains("front") {
        Some(TriggerType::Front)
    } else if s.contains("stand") {
        Some(TriggerType::Stand)
    } else {
        None
    }
}

fn trigger_power(t: Option<TriggerType>, raw: &str) -> i64 {
    match t {
        Some(TriggerType::Over) => 100_000_000,
        Some(_) => super::first_number(raw).unwrap_or(10000),
        None => 10000,
    }
}

fn parse_gift(s: &str) -> Option<GiftType> {
    if s.contains("force") {
        Some(GiftType::Force)
    } else if s.contains("accel") {
        Some(GiftType::Accel)
    } else if s.contains("protect") {
        Some(GiftType::Protect)
    } else {
        None
    }
}

// -------------------------------------------------------------------- wiki

const WIKI_API: &str = "https://cardfight.fandom.com/api.php";

fn search_wiki(agent: &ureq::Agent, name: &str, known: &dyn Fn(&str) -> bool) -> Result<Vec<CardDataRecord>, String> {
    // title prefix search first (closest names); Fandom's full-text search is
    // sometimes down, so its results are only added when it answers
    let mut titles: Vec<String> = Vec::new();
    let prefix = format!(
        "{}?action=query&list=prefixsearch&pssearch={}&psnamespace=0&pslimit=30&format=json",
        WIKI_API,
        urlencoding::encode(name)
    );
    let v = get_json(agent, &prefix)?;
    if let Some(a) = v.pointer("/query/prefixsearch").and_then(|s| s.as_array()) {
        titles.extend(a.iter().filter_map(|x| x.get("title").and_then(|t| t.as_str()).map(String::from)));
    }
    let full = format!(
        "{}?action=query&list=search&srsearch={}&srnamespace=0&srlimit=30&format=json",
        WIKI_API,
        urlencoding::encode(name)
    );
    if let Ok(v) = get_json(agent, &full) {
        if let Some(a) = v.pointer("/query/search").and_then(|s| s.as_array()) {
            for t in a.iter().filter_map(|x| x.get("title").and_then(|t| t.as_str())) {
                if !titles.iter().any(|x| x == t) {
                    titles.push(t.to_string());
                }
            }
        }
    }
    // the cards of the ZERO mobile game are another game
    titles.retain(|t| !t.contains(':') && !["(Character)", "(Archetype)", "ZERO)"].iter().any(|x| t.contains(x)) && !known(t));
    titles.truncate(40);
    let mut cards = Vec::new();
    for chunk in titles.chunks(20) {
        cards.extend(wiki_cards(agent, chunk)?);
    }
    Ok(cards)
}

/// Read card pages (up to 50 titles a request) and keep those with a card table.
fn wiki_cards(agent: &ureq::Agent, titles: &[String]) -> Result<Vec<CardDataRecord>, String> {
    if titles.is_empty() {
        return Ok(Vec::new());
    }
    let url = format!(
        "{}?action=query&prop=revisions&rvprop=content&rvslots=main&redirects=1&format=json&formatversion=2&titles={}",
        WIKI_API,
        urlencoding::encode(&titles.join("|"))
    );
    let v = get_json(agent, &url)?;
    let pages = v.pointer("/query/pages").and_then(|p| p.as_array()).cloned().unwrap_or_default();
    let mut found: Vec<(String, HashMap<String, String>)> = pages
        .iter()
        .filter_map(|p| {
            let content = p.pointer("/revisions/0/slots/main/content")?.as_str()?;
            Some((p.get("title")?.as_str()?.to_string(), wiki_fields(content)?))
        })
        .collect();
    // the wiki writes out the shorthand in its ability texts itself
    let texts: Vec<&str> = found.iter().map(|(_, f)| f.get("effect").map_or("", String::as_str)).collect();
    if let Some(full) = expand_templates(agent, &texts) {
        for ((_, f), text) in found.iter_mut().zip(full) { f.insert("effect".into(), text); }
    }
    let mut cards: Vec<CardDataRecord> = found.iter().filter_map(|(title, f)| record_from_wiki(title, f)).collect();
    // picture addresses for all of them in one request
    let files: Vec<String> = cards.iter().filter(|r| !r.image.is_empty()).map(|r| format!("File:{}", r.image)).collect();
    let urls = wiki_file_urls(agent, &files);
    for r in &mut cards {
        r.image = urls.get(&format!("File:{}", r.image)).cloned().unwrap_or_default();
    }
    Ok(cards)
}

/// None if the wiki does not answer: the texts are readable without this too.
fn expand_templates(agent: &ureq::Agent, texts: &[&str]) -> Option<Vec<String>> {
    const MARK: &str = "@@@@";
    let form = [("action", "expandtemplates"), ("prop", "wikitext"), ("format", "json"), ("formatversion", "2"), ("title", "Card"), ("text", &texts.join(&format!("\n{}\n", MARK)))];
    let body = agent.post(WIKI_API).send_form(&form).ok()?.into_string().ok()?;
    let v: serde_json::Value = serde_json::from_str(&body).ok()?;
    let out: Vec<String> = v.pointer("/expandtemplates/wikitext")?.as_str()?.split(MARK).map(|s| s.trim().to_string()).collect();
    (out.len() == texts.len()).then_some(out)
}

fn wiki_file_urls(agent: &ureq::Agent, files: &[String]) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for chunk in files.chunks(40) {
        let url = format!(
            "{}?action=query&prop=imageinfo&iiprop=url&format=json&formatversion=2&titles={}",
            WIKI_API,
            urlencoding::encode(&chunk.join("|"))
        );
        let Ok(v) = get_json(agent, &url) else { continue };
        // titles are normalised (underscores to spaces, first letter upper case)
        let mut from_to: HashMap<String, String> = HashMap::new();
        if let Some(n) = v.pointer("/query/normalized").and_then(|n| n.as_array()) {
            for x in n {
                if let (Some(f), Some(t)) = (x.get("from").and_then(|s| s.as_str()), x.get("to").and_then(|s| s.as_str())) {
                    from_to.insert(t.to_string(), f.replace('_', " "));
                }
            }
        }
        for p in v.pointer("/query/pages").and_then(|p| p.as_array()).cloned().unwrap_or_default() {
            let title = p.get("title").and_then(|t| t.as_str()).unwrap_or("").to_string();
            if let Some(u) = p.pointer("/imageinfo/0/url").and_then(|u| u.as_str()) {
                let key = from_to.get(&title).cloned().unwrap_or_else(|| title.clone());
                out.insert(key, u.to_string());
                out.insert(title, u.to_string());
            }
        }
    }
    out
}

/// Wiki markup in card text to plain text.
pub fn wiki_text(s: &str) -> String {
    static NAMED: LazyLock<Vec<(Regex, &str)>> = LazyLock::new(|| {
        [
            (r"(?s)<!--.*?(?:-->|$)", ""),
            (r"(?i)\[\[(?:Category|File|Image):[^\]]*\]\]", ""),
            (r"(?m)^-{4,}\s*$", ""),
            (r"</?nowiki>", ""),
            // versions of the text side by side: the first one
            (r"(?s)<tabber>[^=\n]*?\n?[^=\n]*=(.*?)(?:\|-\|.*?)?</tabber>", "$1"),
            (r"\[\[:Template:([^\]|]*)\]\]", "[$1]"),
            (r"(?m)^(\W{0,2})[\]{](AUTO|ACT|CONT)\]", "$1[$2]"),
            (r"(?m)^[・·] *", "•"),
            // the box that says how often an ability can be used
            (r"\[\[Restriction Icon\|(?:<[^>]*>)*([^<\]]*)(?:<[^>]*>)*\]\]", "[$1]"),
            (r"(?i)\{\{\s*once\s*\}\}", "[1/Turn]"),
            (r"(?i)\{\{\s*sentinel\s*\}\}", "[CONT]:Sentinel"),
            (r"(?i)\{\{\s*cost\s*\|([^{}]*)\}\}", "COST [$1]"),
            (r"(?i)\{\{\s*(?:icon|i)\s*\|([^{}|]*)(?:\|[^{}]*)?\}\}", "[$1]"),
        ]
        .map(|(p, r)| (Regex::new(p).unwrap(), r))
        .into()
    });
    static TEMPLATE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\{\{([^{}]*)\}\}").unwrap());
    static LINK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[\[(?:[^\]|]*\|)?((?:[^\]]|\][^\]])*)\]\]").unwrap());
    static LINES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s*\n\s*").unwrap());
    let mut t = s.to_string();
    for (pat, rep) in NAMED.iter() {
        t = pat.replace_all(&t, *rep).into_owned();
    }
    // other templates: keep their last argument, or their name
    for _ in 0..4 {
        let next = TEMPLATE
            .replace_all(&t, |c: &regex::Captures| {
                let parts: Vec<&str> = c[1].split('|').collect();
                let last = parts.last().unwrap_or(&"").trim();
                if parts.len() > 1 { last.to_string() } else { format!("[{}]", last) }
            })
            .into_owned();
        if next == t {
            break;
        }
        t = next;
    }
    t = LINK.replace_all(&t, "$1").into_owned();
    t = t.replace("'''", "").replace("''", "").replace('«', "<").replace('»', ">");
    LINES.replace_all(&clean_text(&t), "\n").into_owned()
}

/// The fields of a page's card table. Cards of the D series have a table of their own.
fn wiki_fields(content: &str) -> Option<HashMap<String, String>> {
    static FIELD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^[ \t]*\|[ \t]*(\w+)[ \t]*=").unwrap());
    static NEXT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\|\s*\w+\s*=").unwrap());
    let new = content.find("{{DTable");
    let body = &content[new.or_else(|| content.find("{{CardTable"))?..];
    let body = &body[..wiki_table_end(body)];
    let starts: Vec<_> = FIELD.captures_iter(body).map(|c| (c.get(0).unwrap().start(), c.get(0).unwrap().end(), c[1].to_string())).collect();
    let mut out = HashMap::new();
    for (i, (_, from, key)) in starts.iter().enumerate() {
        let to = starts.get(i + 1).map_or(body.len(), |n| n.0);
        let mut v = body[*from..to].trim();
        // the end of the table on the line of its last field
        while v.ends_with("}}") && v.matches("}}").count() > v.matches("{{").count() { v = v[..v.len() - 2].trim_end(); }
        // two fields on one line
        if key != "effect" && !v.contains("{{") {
            if let Some(m) = NEXT.find(v) { v = v[..m.start()].trim_end(); }
        }
        out.entry(key.clone()).or_insert_with(|| v.to_string());
    }
    if new.is_some() && out.get("series").is_none_or(|s| s != "V") { out.insert("series".into(), "D".into()); }
    Some(out)
}

/// Where the table's braces close. Some pages close it by mistake after a field in the middle.
fn wiki_table_end(body: &str) -> usize {
    let mut depth = 0;
    let mut end = body.len();
    for (i, _) in body.match_indices(['{', '}']).filter(|(i, c)| body[i + 1..].starts_with(c)) {
        // every other brace of a run is the second one of a pair
        if body[..i].bytes().rev().take_while(|b| *b == body.as_bytes()[i]).count() % 2 == 1 { continue; }
        depth += if body.as_bytes()[i] == b'{' { 1 } else { -1 };
        if depth == 0 { end = i; break; }
    }
    if body[end..].trim_start_matches(['}', ' ', '\n']).starts_with('|') { end + body[end..].find("\n}}").unwrap_or(body.len() - end) } else { end }
}

/// The first English card number among the page's set lines, or the first of any language.
fn wiki_card_number(field: &dyn Fn(&str) -> String) -> Option<String> {
    static NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b[A-Z0-9]+(?:-[A-Z0-9]+)*/[A-Z]*[0-9]+[a-z]?(?:EN|TH|KR|IT)?\b").unwrap());
    let lines: Vec<String> = (1..=40).map(|i| field(&format!("set{}", i))).collect();
    let all: Vec<&str> = lines.iter().flat_map(|l| NUMBER.find_iter(l)).map(|m| m.as_str()).collect();
    all.iter().find(|n| n.ends_with("EN")).or(all.first()).map(|n| n.to_string())
}

/// None for what is no card of a deck.
fn record_from_wiki(title: &str, fields: &HashMap<String, String>) -> Option<CardDataRecord> {
    static SUFFIX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s*\([^)]*\)$").unwrap());
    let field = |k: &str| fields.get(k).cloned().unwrap_or_default();
    let name = match wiki_text(&field("name")) {
        // "Blaster Blade (V Series)" is the V version of "Blaster Blade"
        n if n.is_empty() => SUFFIX.replace(title, "").into_owned(),
        n => n,
    };
    let kind = ["type", "cardtype", "unittype"].map(|k| field(k)).join(" ").to_lowercase();
    if ["token", "marker", "crest", "rock", "ticket"].iter().any(|x| kind.contains(x)) || field("grade").is_empty() || name.is_empty() {
        return None;
    }
    let card_type = if kind.contains("g unit") || kind.trim() == "g" {
        CardType::G
    } else if kind.contains("order") || title.contains("(Order)") {
        CardType::Order
    } else {
        CardType::Unit
    };
    let trig_raw = ["trig", "trigger", "trigpower"].map(|k| field(k)).join(" ").replace(',', "");
    let trigger = parse_trigger(&trig_raw);
    let both = |a: &str, b: &str| [a, b].iter().map(|k| wiki_text(&field(k))).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" / ");
    let number = |k: &str| super::first_number(&field(k));
    let picture = ["enimage", "image", "jpimage"].iter().map(|k| wiki_text(&field(k))).find(|s| s.contains('.')).unwrap_or_default();
    let mut rec = CardDataRecord {
        text_rev: crate::cards::TEXT_REV,
        id: wiki_card_number(&field).unwrap_or_else(|| format!("WIKI-{}", title.replace(' ', "_"))),
        name,
        card_type,
        subtype: order_subtype(card_type, &kind),
        grade: number("grade")? as i32,
        power: number("power").unwrap_or(0),
        shield: number("shield").unwrap_or(0),
        critical: number("critical").unwrap_or(1) as i32,
        skill: None,
        trigger,
        trigger_power: trigger_power(trigger, &trig_raw),
        gift: parse_gift(&format!("{} {}", field("gift"), field("imaginary")).to_lowercase()),
        persona: field("icon").contains("Persona Ride") || field("ride").contains("Persona"),
        sentinel: false,
        gguardian: false,
        stride_cost: 3,
        nation: both("nation", "nation2"),
        clan: both("clan", "clan2"),
        race: both("race", "race2"),
        text: wiki_text(&field("effect")),
        image: picture.replace('_', " "),
        // the first cards say nothing here, and a few pages something else
        regulation: Some(field("series")).filter(|s| matches!(s.as_str(), "V" | "D")).unwrap_or_default(),
    };
    infer_missing(&mut rec);
    Some(rec)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wiki_page_to_card() {
        let page = "{{CardTab|card=Future Knight, Llew}}\n{{CardTable\n|kanji = 未来の騎士 リュー\n|enimage = BT01-012EN RR.jpg\n|trig = Critical\n|grade = 0\n|power = 4000\n|shield = 10000\n|clan = Royal Paladin\n|race = Human\n|set1 = BT01/012 (RR)<br>BT01/012KR (RR)<br>BT01/012EN (RR)\n|effect = [ACT](RC):{{Cost|Counter Blast (1)}} Choose a unit named \"[[Barcgal]]\" from your «[[Royal Paladin|Royal Paladins]]».\n}}";
        let r = record_from_wiki("Future Knight, Llew", &wiki_fields(page).unwrap()).unwrap();
        assert_eq!(r.id, "BT01/012EN");
        assert_eq!(r.name, "Future Knight, Llew");
        assert_eq!((r.grade, r.power, r.shield), (0, 4000, 10000));
        assert_eq!(r.trigger, Some(TriggerType::Crit));
        assert_eq!(r.skill, Some(SkillIcon::Boost));
        assert_eq!(r.clan, "Royal Paladin");
        assert_eq!(r.image, "BT01-012EN RR.jpg");
        assert_eq!(r.text, "[ACT](RC):COST [Counter Blast (1)] Choose a unit named \"Barcgal\" from your <Royal Paladins>.");

        let v = "{{CardTable\n|name = Blaster Blade\n|grade = 2\n|power = 10000\n|series = V\n|set1 = V-TD01/004 - V-TD01/005<br>V-TD01/004EN - V-TD01/005EN\n|effect = {{Sentinel}}<br>[AUTO]:x\n}}";
        let r = record_from_wiki("Blaster Blade (V Series)", &wiki_fields(v).unwrap()).unwrap();
        assert_eq!((r.name.as_str(), r.id.as_str(), r.regulation.as_str()), ("Blaster Blade", "V-TD01/004EN", "V"));
        assert!(r.sentinel);
        assert_eq!(r.skill, Some(SkillIcon::Intercept));
        assert!(wiki_fields("Blaster is a name.").is_none());

        // the table of the D series, a Japanese card, an ability with lines of its own
        let d = "{{DTable\n|jpimage = DZ-SS23-043-RRR (Sample).png\n|grade = 2\n|power = 10000\n|shield = 5000\n|nation = Lyrical Monasterio|arch=Artisaria\n|nation2 = Dark States\n|race = Elf\n|set1 = DZ-SS23/043 (RRR) 2026\n|effect = ['''My Vanguard''']:\"[[Artisaria]]\"\n----\n[AUTO](RC)[[Restriction Icon|<font color=\"White\"><span>1/Turn</span></font>]]:<font><span>COST</span></font> [<u>Counter Blast (1)</u>], draw a card.[[Category:FV D]]\n}}\ntext";
        let r = record_from_wiki("AlternativePhaser, Ralte", &wiki_fields(d).unwrap()).unwrap();
        assert_eq!((r.id.as_str(), r.nation.as_str(), r.image.as_str()), ("DZ-SS23/043", "Lyrical Monasterio / Dark States", "DZ-SS23-043-RRR (Sample).png"));
        assert_eq!(r.regulation, "D");
        assert_eq!(r.text, "[My Vanguard]:\"Artisaria\"\n[AUTO](RC)[1/Turn]:COST [Counter Blast (1)], draw a card.");
        let order = "{{DTable\n|grade = 0\n|cardtype = TOrderX\n|trig = Front\n|set1 = DZ-BT15/EX80 (EXC) 2026\n|effect = x{{OrderGuard|15000}}}}";
        let r = record_from_wiki("Dark Mist", &wiki_fields(order).unwrap()).unwrap();
        assert_eq!((r.card_type, r.trigger, r.text.as_str()), (CardType::Order, Some(TriggerType::Front), "x15000"));
        let tabs = "<tabber>\nOriginal = [AUTO]:draw a card.\n|-|Italian = x\n</tabber>";
        assert_eq!(wiki_text(tabs), "[AUTO]:draw a card.");
        let last = "{{DTable\n|grade = 1\n|race = Elf\n|name = Stezza {{x|y}}}}\n{{DEFAULTSORT:Stezza}}";
        assert_eq!(wiki_fields(last).unwrap()["name"], "Stezza {{x|y}}");
        let early = "{{CardTable\n|grade = 1\n|shield = 5,000}}\n|clan = Game\n}}\nmore";
        let f = wiki_fields(early).unwrap();
        assert_eq!((f["shield"].as_str(), f["clan"].as_str()), ("5,000", "Game"));
        let token = "{{DTable\n|grade = 0\n|cardtype = Token\n}}";
        assert!(record_from_wiki("A Token", &wiki_fields(token).unwrap()).is_none());
    }

    #[test]
    fn vanguardcard_io_to_card() {
        let it = serde_json::json!({"cardnumber": 99559, "name": "Blaster Blade", "type": null, "power": 10000, "shield": 5000,
            "nation": "Keter Sanctuary", "clan": "Royal Paladin", "grade": 2, "race": "Human",
            "effect": "[AUTO]:When this unit is placed on (VC), COST  [Counter Blast (1)], retire it.\r\n[AUTO]:x", "skillicon": null,
            "critical": null, "card_trigger": null, "format": "D", "image_url": "https://images.vanguardcard.io/images/cards/99559-en.jpg"});
        let r = record_from_vcio(&it);
        assert_eq!((r.id.as_str(), r.name.as_str(), r.regulation.as_str()), ("VCIO-99559", "Blaster Blade", "D"));
        assert_eq!((r.grade, r.power, r.shield, r.critical), (2, 10000, 5000, 1));
        assert_eq!(r.skill, Some(SkillIcon::Intercept));
        assert!(r.text.contains("\n[AUTO]:x"));
        let t = serde_json::json!({"cardnumber": 5, "name": "T", "type": "Trigger Unit", "grade": 0, "power": 5000, "shield": 10000, "card_trigger": "Critical}}", "effect": ""});
        assert_eq!(record_from_vcio(&t).trigger, Some(TriggerType::Crit));
    }

    /// cargo test -- --ignored live_pictures
    #[test]
    #[ignore]
    fn live_pictures() {
        let a = agent();
        let hits = search(&a, Source::Wiki, "Wingal", &|_| false).unwrap();
        let h = hits.iter().find(|r| r.id == "TD01/009EN").unwrap();
        let p = super::super::download_image(&a, &h.image, "TEST_wiki_pic").unwrap();
        let img = image::ImageReader::open(&p).unwrap().with_guessed_format().unwrap().decode().unwrap();
        assert!(img.width() > 100);
        let _ = std::fs::remove_file(&p);

        // vanguardcard.io pictures
        let hits = search(&a, Source::VanguardCardIo, "Blaster Blade", &|_| false).unwrap();
        let p = super::super::download_image(&a, &hits[0].image, "TEST_vcio_pic").unwrap();
        let img = image::ImageReader::open(&p).unwrap().with_guessed_format().unwrap().decode().unwrap();
        assert!(img.width() > 100);
        let _ = std::fs::remove_file(&p);
    }

    /// cargo test -- --ignored live_online_search
    #[test]
    #[ignore]
    fn live_online_search() {
        let a = agent();
        for s in Source::ALL {
            let hits = search(&a, s, "Blaster Blade", &|_| false).unwrap_or_else(|e| panic!("{}: {}", s.label(), e));
            let bb = hits.iter().find(|r| r.name == "Blaster Blade").unwrap_or_else(|| panic!("{}", s.label()));
            assert!(!bb.text.is_empty() && !bb.text.contains("{{"), "{}: {}", s.label(), bb.text);
            assert!(bb.image.starts_with("https://"), "{} image {:?}", s.label(), bb.image);
            assert!(search(&a, s, "Blaster Blade", &|_| true).unwrap().is_empty(), "known cards are left out");
            assert!(search(&a, s, "Qwxzzk", &|_| false).unwrap().is_empty(), "no answer is no problem");
        }
    }

    /// Asks the official site: run with `--ignored`.
    #[test]
    #[ignore]
    fn official_site_answers() {
        assert!(fetch_sets_now(&agent()).unwrap().len() >= 262);
        let c = read_card("D-BT05/005EN".into()).recv().unwrap().unwrap();
        assert!(c.name == "Blaster Blade" && c.text.contains("[AUTO]"));
        // numbers with an odd end
        assert_eq!(read_card("BCS2526/VGS03a".into()).recv().unwrap().unwrap().name, "Elementaria Sanctitude");
    }
}
