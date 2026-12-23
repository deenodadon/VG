//! Find cards by name on three sites and turn them into card records:
//! - the official card list (en.cf-vanguard.com), through its JSON feed
//! - vanguardcard.io, through its card search API
//! - the Cardfight!! Vanguard Wiki (cardfight.fandom.com), through the
//!   MediaWiki API and the wiki's CardTable template

use crate::cards::sets::{self, SetInfo};
use super::{api_get, clean_text, record_from_api};
use crate::cards::{CardDataRecord, CardType, GiftType, OrderSubtype, SkillIcon, TriggerType};
use regex::Regex;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Official,
    VanguardCardIo,
    Wiki,
}

impl Source {
    pub const ALL: [Source; 3] = [Source::Official, Source::VanguardCardIo, Source::Wiki];

    pub fn label(self) -> &'static str {
        match self {
            Source::Official => "Official site",
            Source::VanguardCardIo => "vanguardcard.io",
            Source::Wiki => "Vanguard Wiki",
        }
    }
}

/// One search result: a complete card record plus what to show about it.
#[derive(Debug, Clone)]
pub struct OnlineHit {
    pub source: Source,
    /// era or format: D, V, G, Premium …
    pub era: String,
    /// set or page it came from
    pub detail: String,
    pub record: CardDataRecord,
}

/// What to look for. Everything but the name is filtered by the official site only.
#[derive(Debug, Clone, Default)]
pub struct OnlineQuery {
    pub name: String,
    pub nation: String,
    pub clan: String,
    pub grades: Vec<i32>,
    pub sets: Option<Vec<SetInfo>>,
}

impl OnlineQuery {
    pub fn is_empty(&self) -> bool {
        self.name.is_empty() && self.nation.is_empty() && self.clan.is_empty() && self.grades.is_empty() && self.sets.is_none()
    }
}

/// Where the next cards of a long official search start.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Cursor {
    set: usize,
    /// pages already read
    page: usize,
}

pub enum OnlineEvent {
    /// cards, problems, and where to go on if there are more
    Results(Vec<OnlineHit>, Vec<String>, Option<Cursor>),
    Imported { record: CardDataRecord, add_to_deck: bool },
    Failed(String),
}

const MAX_RESULTS: usize = 60;
/// Cards shown before "Load more".
const BATCH: usize = 120;
/// Requests for one batch: a narrow filter over many sets finds little per request.
const MAX_REQUESTS: usize = 20;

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
        .map_err(|e| format!("no answer ({})", e))?
        .into_string()
        .map_err(|e| e.to_string())?;
    serde_json::from_str(&body).map_err(|_| "unexpected answer".to_string())
}

/// Search the chosen sites in the background.
pub fn start_search(sources: Vec<Source>, query: OnlineQuery, from: Cursor) -> Receiver<OnlineEvent> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let agent = agent();
        let mut hits = Vec::new();
        let mut problems = Vec::new();
        let mut more = None;
        for s in sources {
            if s == Source::Official {
                let (mut h, next, problem) = search_official(&agent, &query, from);
                hits.append(&mut h);
                more = next;
                problems.extend(problem.map(|e| format!("{}: {}", s.label(), e)));
                continue;
            }
            match search(&agent, s, &query.name) {
                Ok(mut h) => hits.append(&mut h),
                Err(e) => problems.push(format!("{}: {}", s.label(), e)),
            }
        }
        let _ = tx.send(OnlineEvent::Results(hits, problems, more));
    });
    rx
}

pub fn search(agent: &ureq::Agent, source: Source, name: &str) -> Result<Vec<OnlineHit>, String> {
    let name = name.trim();
    if name.is_empty() {
        return Ok(Vec::new());
    }
    match source {
        Source::Official => {
            let (hits, _, problem) = search_official(agent, &OnlineQuery { name: name.into(), ..Default::default() }, Cursor::default());
            problem.map_or(Ok(hits), Err)
        }
        Source::VanguardCardIo => search_vcio(agent, name),
        Source::Wiki => search_wiki(agent, name),
    }
}

/// Download the picture and save the card to the library, in the background.
pub fn start_import(hit: OnlineHit, add_to_deck: bool) -> Receiver<OnlineEvent> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let agent = agent();
        let mut rec = hit.record;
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
        let _ = tx.send(OnlineEvent::Imported { record: rec, add_to_deck });
    });
    rx
}

// ---------------------------------------------------------------- official

/// Read the official card list until a batch is full. What was found stays when a
/// later page fails.
fn search_official(agent: &ureq::Agent, q: &OnlineQuery, from: Cursor) -> (Vec<OnlineHit>, Option<Cursor>, Option<String>) {
    let mut hits = Vec::new();
    let mut at = from;
    let rounds = q.sets.as_ref().map_or(1, |s| s.len());
    for n in 0..MAX_REQUESTS {
        if at.set >= rounds { return (hits, None, None); }
        if hits.len() >= BATCH { break; }
        if n > 0 { thread::sleep(Duration::from_millis(150)); }
        let set = q.sets.as_ref().map(|s| &s[at.set]);
        let v = match api_get(agent, "cards", &official_params(q, set, at.page + 1)) {
            Ok(v) => v,
            Err(e) => return (hits, Some(at), Some(e)),
        };
        let items = v.get("items").and_then(|i| i.as_array()).cloned().unwrap_or_default();
        let total = v.get("total").and_then(|t| t.as_u64().or_else(|| t.as_str()?.parse().ok())).unwrap_or(0) as usize;
        hits.extend(items.iter().filter(|it| wanted(it, set)).map(official_hit).filter(|h| !h.record.id.is_empty() && !h.record.name.is_empty()));
        at.page += 1;
        if items.is_empty() || at.page * MAX_RESULTS >= total {
            at = Cursor { set: at.set + 1, page: 0 };
        }
    }
    (hits, (at.set < rounds).then_some(at), None)
}

fn official_params(q: &OnlineQuery, set: Option<&SetInfo>, page: usize) -> Vec<(String, String)> {
    let mut p: Vec<(&str, String)> = vec![("per_page", MAX_RESULTS.to_string()), ("page", page.to_string())];
    let mut keyword = q.name.clone();
    if !keyword.is_empty() { p.push(("keyword_type", "name".into())); }
    if let Some(s) = set {
        if !s.site_id.is_empty() {
            p.push(("expansion", s.site_id.clone()));
        } else if keyword.is_empty() {
            // promos: by the start of their card numbers
            keyword = format!("{}/", s.code);
        }
        if s.code == "PR" { p.push(("regulation", "G".into())); }
    }
    if !keyword.is_empty() { p.push(("keyword", keyword)); }
    if !q.nation.is_empty() { p.push(("nation", q.nation.clone())); }
    if !q.clan.is_empty() { p.push(("clan", q.clan.clone())); }
    for g in &q.grades { p.push(("grade[]", g.to_string())); }
    p.into_iter().map(|(k, v)| (k.to_string(), v)).collect()
}

/// A product can hold sets with codes of their own, and promos have no product.
fn wanted(it: &serde_json::Value, set: Option<&SetInfo>) -> bool {
    let Some(s) = set else { return true };
    let id = it.get("card_number").and_then(|n| n.as_str()).unwrap_or("");
    let code = sets::code_of(id).unwrap_or("");
    code == s.code || !s.site_id.is_empty() && sets::split_code(code).0 != sets::split_code(&s.code).0
}

fn official_hit(it: &serde_json::Value) -> OnlineHit {
    OnlineHit {
        source: Source::Official,
        era: era_label(it.get("regulation").and_then(|r| r.as_str()).unwrap_or("")),
        detail: it.get("expansion_name").and_then(|r| r.as_str()).unwrap_or("").to_string(),
        record: record_from_api(it),
    }
}

/// An answer that lost most of its sets is not worth keeping.
fn fetch_sets_now(agent: &ureq::Agent) -> Option<Vec<SetInfo>> {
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

fn era_label(reg: &str) -> String {
    match reg.trim() {
        "D" => "D Series".into(),
        "V" => "V Series".into(),
        "G" => "G / Original".into(),
        "" => String::new(),
        r => r.to_string(),
    }
}

// --------------------------------------------------------- vanguardcard.io

fn search_vcio(agent: &ureq::Agent, name: &str) -> Result<Vec<OnlineHit>, String> {
    let url = format!(
        "https://vanguardcard.io/api/search.php?limit={}&n={}&sort=name",
        MAX_RESULTS,
        urlencoding::encode(name)
    );
    let v = get_json(agent, &url)?;
    let items = v.as_array().cloned().unwrap_or_default();
    Ok(items
        .iter()
        .map(|it| {
            let format = js(it, "format");
            let sets = it
                .get("card_sets")
                .and_then(|s| s.as_array())
                .map(|a| a.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join(", "))
                .unwrap_or_default();
            OnlineHit {
                source: Source::VanguardCardIo,
                era: match format.as_str() {
                    "D" => "D Series".into(),
                    "V" => "V Series".into(),
                    f => f.to_string(),
                },
                detail: sets,
                record: record_from_vcio(it),
            }
        })
        .filter(|h| !h.record.name.is_empty())
        .collect())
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
    };
    infer_missing(&mut rec);
    rec
}

fn order_subtype(t: CardType, kind: &str) -> Option<OrderSubtype> {
    if t != CardType::Order {
        return None;
    }
    Some(if kind.contains("blitz") {
        OrderSubtype::Blitz
    } else if kind.contains("set") {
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

fn search_wiki(agent: &ureq::Agent, name: &str) -> Result<Vec<OnlineHit>, String> {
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
    titles.retain(|t| !t.contains(':') && !t.contains("(Character)") && !t.contains("(Archetype)"));
    titles.truncate(40);
    let mut hits = Vec::new();
    for chunk in titles.chunks(20) {
        hits.extend(wiki_cards(agent, chunk)?);
    }
    // the closest names first
    let low = name.to_lowercase();
    hits.sort_by_key(|h| {
        let n = h.record.name.to_lowercase();
        (if n == low { 0 } else if n.starts_with(&low) { 1 } else { 2 }, n)
    });
    Ok(hits)
}

/// Read card pages (up to 50 titles a request) and keep those with a card table.
fn wiki_cards(agent: &ureq::Agent, titles: &[String]) -> Result<Vec<OnlineHit>, String> {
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
    let mut hits = Vec::new();
    for p in pages {
        let title = p.get("title").and_then(|t| t.as_str()).unwrap_or("").to_string();
        let content = p.pointer("/revisions/0/slots/main/content").and_then(|c| c.as_str()).unwrap_or("");
        if let Some((rec, era)) = record_from_wiki(&title, content) {
            hits.push(OnlineHit { source: Source::Wiki, era, detail: title, record: rec });
        }
    }
    // picture addresses for all of them in one request
    let files: Vec<String> = hits.iter().filter(|h| !h.record.image.is_empty()).map(|h| format!("File:{}", h.record.image)).collect();
    let urls = wiki_file_urls(agent, &files);
    for h in &mut hits {
        let key = format!("File:{}", h.record.image).replace('_', " ");
        h.record.image = urls.get(&key).cloned().unwrap_or_default();
    }
    Ok(hits)
}

fn wiki_file_urls(agent: &ureq::Agent, files: &[String]) -> std::collections::HashMap<String, String> {
    let mut out = std::collections::HashMap::new();
    for chunk in files.chunks(40) {
        let url = format!(
            "{}?action=query&prop=imageinfo&iiprop=url&format=json&formatversion=2&titles={}",
            WIKI_API,
            urlencoding::encode(&chunk.join("|"))
        );
        let Ok(v) = get_json(agent, &url) else { continue };
        // titles are normalised (underscores to spaces, first letter upper case)
        let mut from_to: std::collections::HashMap<String, String> = std::collections::HashMap::new();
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
    let mut t = s.to_string();
    let named = [
        (r"(?i)\{\{\s*sentinel\s*\}\}", "[CONT]:Sentinel"),
        (r"(?i)\{\{\s*cost\s*\|([^{}]*)\}\}", "COST [$1]"),
        (r"(?i)\{\{\s*(?:icon|i)\s*\|([^{}|]*)(?:\|[^{}]*)?\}\}", "[$1]"),
    ];
    for (pat, rep) in named {
        t = Regex::new(pat).unwrap().replace_all(&t, rep).into_owned();
    }
    // other templates: keep their last argument, or their name
    let tpl = Regex::new(r"\{\{([^{}]*)\}\}").unwrap();
    for _ in 0..4 {
        let next = tpl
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
    let link = Regex::new(r"\[\[(?:[^\]|]*\|)?([^\]]*)\]\]").unwrap();
    t = link.replace_all(&t, "$1").into_owned();
    t = t.replace("'''", "").replace("''", "").replace('«', "").replace('»', "");
    clean_text(&t)
}

fn table_field(table: &str, key: &str) -> String {
    let re = Regex::new(&format!(r"(?m)^\|\s*{}\s*=\s*(.*)$", regex::escape(key))).unwrap();
    re.captures(table).map(|c| c[1].trim().to_string()).unwrap_or_default()
}

/// The first English card number among the page's set lines, used as the id.
fn wiki_card_number(table: &str) -> Option<String> {
    let re = Regex::new(r"([A-Za-z0-9]+(?:-[A-Za-z0-9]+)*/[A-Za-z0-9]+EN)\b").unwrap();
    for i in 1..=40 {
        let line = table_field(table, &format!("set{}", i));
        if let Some(m) = re.find_iter(&line).next() {
            return Some(m.as_str().to_string());
        }
    }
    None
}

pub fn record_from_wiki(title: &str, content: &str) -> Option<(CardDataRecord, String)> {
    let start = content.find("{{CardTable")?;
    let body = &content[start..];
    let end = body.find("\n}}").unwrap_or(body.len());
    let table = &body[..end];

    let name = {
        let n = table_field(table, "name");
        if n.is_empty() {
            // "Blaster Blade (V Series)" is the V version of "Blaster Blade"
            Regex::new(r"\s*\([^)]*\)$").unwrap().replace(title, "").into_owned()
        } else {
            wiki_text(&n)
        }
    };
    let grade_raw = table_field(table, "grade");
    let kind = format!("{} {}", table_field(table, "type"), table_field(table, "cardtype")).to_lowercase();
    let effect = wiki_text(&table_field(table, "effect"));
    let card_type = if kind.contains("g unit") || grade_raw.contains('4') && title.contains("(G Unit)") {
        CardType::G
    } else if kind.contains("order") || title.contains("(Order)") {
        CardType::Order
    } else if kind.contains("crest") || title.contains("(Crest)") {
        CardType::Crest
    } else {
        CardType::Unit
    };
    let trig_raw = format!("{} {}", table_field(table, "trig"), table_field(table, "trigger"));
    let trigger = parse_trigger(&trig_raw);
    let series = table_field(table, "series");
    let era = match series.trim() {
        "V" => "V Series".to_string(),
        "D" => "D Series".to_string(),
        "" => {
            if title.contains("(D Series)") { "D Series".into() } else if title.contains("(ZERO)") { "ZERO".into() } else { "Original / G".into() }
        }
        s => s.to_string(),
    };
    let id = wiki_card_number(table).unwrap_or_else(|| format!("WIKI-{}", title.replace(' ', "_")));
    let image = {
        let f = table_field(table, "enimage");
        if f.is_empty() { table_field(table, "image") } else { f }
    };
    let mut rec = CardDataRecord {
        text_rev: crate::cards::TEXT_REV,
        id,
        name,
        card_type,
        subtype: order_subtype(card_type, &kind),
        grade: super::first_number(&grade_raw).unwrap_or(0) as i32,
        power: super::first_number(&table_field(table, "power")).unwrap_or(0),
        shield: super::first_number(&table_field(table, "shield")).unwrap_or(0),
        critical: super::first_number(&table_field(table, "critical")).unwrap_or(1) as i32,
        skill: None,
        trigger,
        trigger_power: trigger_power(trigger, &trig_raw),
        gift: parse_gift(&format!("{} {}", table_field(table, "gift"), table_field(table, "imaginary")).to_lowercase()),
        persona: false,
        sentinel: false,
        gguardian: false,
        stride_cost: 3,
        nation: wiki_text(&table_field(table, "nation")),
        clan: wiki_text(&table_field(table, "clan")),
        race: wiki_text(&table_field(table, "race")),
        text: effect,
        image: image.replace('_', " "),
    };
    if rec.name.is_empty() {
        return None;
    }
    infer_missing(&mut rec);
    Some((rec, era))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wiki_page_to_card() {
        let page = "{{CardTab|card=Future Knight, Llew}}\n{{CardTable\n|kanji = 未来の騎士 リュー\n|enimage = BT01-012EN RR.jpg\n|trig = Critical\n|grade = 0\n|power = 4000\n|shield = 10000\n|clan = Royal Paladin\n|race = Human\n|set1 = BT01/012 (RR)<br>BT01/012KR (RR)<br>BT01/012EN (RR)\n|effect = [ACT](RC):{{Cost|Counter Blast (1)}} Choose a unit named \"[[Barcgal]]\" from your «[[Royal Paladin|Royal Paladins]]».\n}}";
        let (r, era) = record_from_wiki("Future Knight, Llew", page).unwrap();
        assert_eq!(r.id, "BT01/012EN");
        assert_eq!(r.name, "Future Knight, Llew");
        assert_eq!((r.grade, r.power, r.shield), (0, 4000, 10000));
        assert_eq!(r.trigger, Some(TriggerType::Crit));
        assert_eq!(r.skill, Some(SkillIcon::Boost));
        assert_eq!(r.clan, "Royal Paladin");
        assert_eq!(r.image, "BT01-012EN RR.jpg");
        assert_eq!(era, "Original / G");
        assert_eq!(r.text, "[ACT](RC):COST [Counter Blast (1)] Choose a unit named \"Barcgal\" from your Royal Paladins.");

        let v = "{{CardTable\n|name = Blaster Blade\n|grade = 2\n|power = 10000\n|series = V\n|set1 = V-TD01/004 - V-TD01/005<br>V-TD01/004EN - V-TD01/005EN\n|effect = {{Sentinel}}<br>[AUTO]:x\n}}";
        let (r, era) = record_from_wiki("Blaster Blade (V Series)", v).unwrap();
        assert_eq!((r.name.as_str(), r.id.as_str(), era.as_str()), ("Blaster Blade", "V-TD01/004EN", "V Series"));
        assert!(r.sentinel);
        assert_eq!(r.skill, Some(SkillIcon::Intercept));
        assert!(record_from_wiki("Blaster", "Blaster is a name.").is_none());
    }

    #[test]
    fn vanguardcard_io_to_card() {
        let it = serde_json::json!({"cardnumber": 99559, "name": "Blaster Blade", "type": null, "power": 10000, "shield": 5000,
            "nation": "Keter Sanctuary", "clan": "Royal Paladin", "grade": 2, "race": "Human",
            "effect": "[AUTO]:When this unit is placed on (VC), COST  [Counter Blast (1)], retire it.\r\n[AUTO]:x", "skillicon": null,
            "critical": null, "card_trigger": null, "format": "D", "image_url": "https://images.vanguardcard.io/images/cards/99559-en.jpg"});
        let r = record_from_vcio(&it);
        assert_eq!((r.id.as_str(), r.name.as_str()), ("VCIO-99559", "Blaster Blade"));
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
        let hits = search(&a, Source::Wiki, "Wingal").unwrap();
        let h = hits.iter().find(|h| h.record.id == "TD01/009EN").unwrap();
        let p = super::super::download_image(&a, &h.record.image, "TEST_wiki_pic").unwrap();
        let img = image::ImageReader::open(&p).unwrap().with_guessed_format().unwrap().decode().unwrap();
        assert!(img.width() > 100);
        let _ = std::fs::remove_file(&p);

        // vanguardcard.io pictures
        let hits = search(&a, Source::VanguardCardIo, "Blaster Blade").unwrap();
        let p = super::super::download_image(&a, &hits[0].record.image, "TEST_vcio_pic").unwrap();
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
            let hits = search(&a, s, "Blaster Blade").unwrap_or_else(|e| panic!("{}: {}", s.label(), e));
            assert!(hits.iter().any(|h| h.record.name == "Blaster Blade"), "{}: {:?}", s.label(), hits.iter().map(|h| &h.record.name).collect::<Vec<_>>());
            let bb = hits.iter().find(|h| h.record.name == "Blaster Blade").unwrap();
            assert!(!bb.record.text.is_empty(), "{} no text", s.label());
            assert!(bb.record.image.starts_with("https://"), "{} image {:?}", s.label(), bb.record.image);
            println!("{}: {} hits, e.g. {} {} [{}] {}", s.label(), hits.len(), bb.record.id, bb.record.name, bb.era, bb.record.image);
        }
    }

    /// Asks the official site: run with `--ignored`.
    #[test]
    #[ignore]
    fn official_filters() {
        let agent = agent();
        let all = sets::load();
        let set = |c: &str| all.iter().find(|s| s.code == c).unwrap().clone();
        let run = |q: OnlineQuery| {
            let (h, more, problem) = search_official(&agent, &q, Cursor::default());
            assert_eq!(problem, None);
            (h, more)
        };
        let codes = |h: &[OnlineHit]| h.iter().map(|x| sets::code_of(&x.record.id).unwrap().to_string()).collect::<std::collections::BTreeSet<_>>();

        let (h, more) = run(OnlineQuery { nation: "Zoo".into(), clan: "Neo Nectar".into(), grades: vec![2], sets: Some(vec![set("BT05"), set("BT08"), set("BT14")]), ..Default::default() });
        assert!(more.is_none() && codes(&h).len() == 3 && h.iter().all(|x| x.record.grade == 2 && x.record.clan == "Neo Nectar"));
        let (h, _) = run(OnlineQuery { name: "blaster".into(), sets: Some(vec![set("D-BT05")]), ..Default::default() });
        assert!(h.len() >= 5 && h.iter().all(|x| x.record.name.contains("Blaster")));
        let (h, _) = run(OnlineQuery { grades: (5..=13).collect(), ..Default::default() });
        assert!(h.len() >= 19 && h.iter().all(|x| x.record.grade >= 5));
        let (h, _) = run(OnlineQuery { sets: Some(vec![set("DZ-TD03")]), ..Default::default() });
        assert_eq!(codes(&h).into_iter().collect::<Vec<_>>(), ["DZ-TD03"]);
        let (h, _) = run(OnlineQuery { nation: "Stoicheia".into(), sets: Some(vec![set("D-PR")]), ..Default::default() });
        assert_eq!(codes(&h).into_iter().collect::<Vec<_>>(), ["D-PR"]);

        // a long search goes on where it stopped, with no card twice or left out
        let q = OnlineQuery { sets: Some(vec![set("D-BT05"), set("D-BT06")]), ..Default::default() };
        let (mut ids, mut at) = (Vec::new(), Some(Cursor::default()));
        while let Some(from) = at {
            let (h, next, _) = search_official(&agent, &q, from);
            ids.extend(h.into_iter().map(|x| x.record.id));
            at = next;
        }
        let n = ids.len();
        ids.sort();
        ids.dedup();
        assert!(n > 350 && ids.len() == n, "{} cards, {} different", n, ids.len());

        let list = fetch_sets_now(&agent).unwrap();
        assert!(list.len() >= 262);
    }
}
