pub mod online;

use crate::cards::{CardDataRecord, CardDb, CardType, GiftType, OrderSubtype, SkillIcon, TriggerType};
use regex::Regex;
use std::fs;
use std::io::Read;
use std::path::Path;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;
use url::Url;

const BASE_URL: &str = "https://en.cf-vanguard.com";
const IMAGES_DIR: &str = "data/cache/images";

#[derive(Debug, Clone)]
pub enum ScrapeEvent {
    Status(String),
    CardScraped {
        current: usize,
        total: usize,
        record: CardDataRecord,
        parse_status: String,
    },
    Error(String),
    Done {
        total_saved: usize,
    },
}

pub enum ScrapeJob {
    CardList(Vec<String>),
    SearchUrl { url: String, max_pages: usize },
}

pub fn safe_filename(cardno: &str) -> String {
    cardno
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect()
}

pub fn extract_cardnos_from_text(input: &str) -> Vec<String> {
    // also "G-CHB02/Re:02EN", "DZ-BT06/SER＋01EN", "D-BT11/EX01EN-S", "DZ-TD01/001EN_16"
    let re = Regex::new(r"[A-Za-z0-9]+(?:-[A-Za-z0-9]+)*/(?:[A-Za-z]+[:+＋])?[A-Za-z0-9]+(?:[-_][A-Za-z0-9]+)*(?: (?:SGR|WSP|SP|PR|RLR|Parallel)\b)?").unwrap();
    let mut out = Vec::new();
    for m in re.find_iter(input) {
        let s = m.as_str().replace('+', "＋");
        if !out.contains(&s) {
            out.push(s);
        }
    }
    out
}

pub fn start_scrape(job: ScrapeJob, download_images: bool, delay_ms: u64) -> Receiver<ScrapeEvent> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let agent = ureq::AgentBuilder::new()
            .timeout(Duration::from_secs(30))
            .user_agent("Mozilla/5.0 (VanguardRS personal deck builder)")
            .build();

        // card numbers to look up one by one, or whole records from a search
        let (cardnos, found): (Vec<String>, Vec<CardDataRecord>) = match job {
            ScrapeJob::CardList(list) => (list, Vec::new()),
            ScrapeJob::SearchUrl { url, max_pages } => {
                let _ = tx.send(ScrapeEvent::Status(format!("Searching: {}", url)));
                match scrape_search(&agent, &url, max_pages, delay_ms, &tx) {
                    Ok(v) => (Vec::new(), v),
                    Err(e) => {
                        let _ = tx.send(ScrapeEvent::Error(format!("Search failed: {}", e)));
                        let _ = tx.send(ScrapeEvent::Done { total_saved: 0 });
                        return;
                    }
                }
            }
        };

        if cardnos.is_empty() && found.is_empty() {
            let _ = tx.send(ScrapeEvent::Error("No card numbers found.".into()));
            let _ = tx.send(ScrapeEvent::Done { total_saved: 0 });
            return;
        }

        let total = cardnos.len().max(found.len());
        let mut records = Vec::new();
        for i in 0..total {
            let rec = if let Some(cardno) = cardnos.get(i) {
                let _ = tx.send(ScrapeEvent::Status(format!("[{}/{}] Fetching {}...", i + 1, total, cardno)));
                match fetch_card(&agent, cardno) {
                    Ok(r) => r,
                    Err(e) => {
                        let _ = tx.send(ScrapeEvent::Error(format!("{}: {}", cardno, e)));
                        if delay_ms > 0 && i + 1 < total {
                            thread::sleep(Duration::from_millis(delay_ms));
                        }
                        continue;
                    }
                }
            } else {
                found[i].clone()
            };
            let mut rec = rec;
            if download_images && !rec.image.is_empty() {
                match download_image(&agent, &rec.image, &rec.id) {
                    Ok(local_path) => rec.image = local_path,
                    Err(e) => {
                        let _ = tx.send(ScrapeEvent::Error(format!("{}: picture download failed ({})", rec.id, e)));
                    }
                }
            }
            let (_, report) = crate::cards::textparse::compile(&rec.text);
            let status = report.status_label().to_string();
            let _ = tx.send(ScrapeEvent::CardScraped {
                current: i + 1,
                total,
                record: rec.clone(),
                parse_status: status,
            });
            records.push(rec);
            // a long import may be cut short: the game is closed
            if records.len() % 25 == 0 { let _ = CardDb::save_imported_records(&records[records.len() - 25..]); }
            // be gentle with the official site between requests
            let fetched = !cardnos.is_empty() || download_images;
            if fetched && delay_ms > 0 && i + 1 < total {
                thread::sleep(Duration::from_millis(delay_ms));
            }
        }

        if !records.is_empty() {
            if let Err(e) = CardDb::save_imported_records(&records) {
                let _ = tx.send(ScrapeEvent::Error(format!("Failed saving imported.json: {}", e)));
            }
        }
        let _ = tx.send(ScrapeEvent::Done { total_saved: records.len() });
    });
    rx
}

/// agent for the official feed
#[allow(dead_code)]
pub(crate) fn feed_agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(30))
        .user_agent("Mozilla/5.0 (VanguardRS personal deck builder)")
        .build()
}

const API_BASE: &str = "https://en.cf-vanguard.com/manage/en-api";
/// the most cards the search feed returns per page
const PER_PAGE: usize = 60;

/// Why a site could not be read, in a few words. The error's own text has the whole address.
pub(crate) fn reason(e: &ureq::Error) -> String {
    match e {
        ureq::Error::Status(code, _) => format!("error {}", code),
        ureq::Error::Transport(_) => "no connection".into(),
    }
}

/// The card pages on the official site are filled in by JavaScript from a JSON
/// feed (`/manage/en-api`); the page HTML itself holds no card. This reads the
/// same feed the site's own script uses.
pub(crate) fn api_get(agent: &ureq::Agent, path: &str, query: &[(String, String)]) -> Result<serde_json::Value, String> {
    let mut url = Url::parse(&format!("{}/{}", API_BASE, path)).map_err(|e| e.to_string())?;
    {
        let mut q = url.query_pairs_mut();
        for (k, v) in query {
            q.append_pair(k, v);
        }
    }
    let resp = agent.get(url.as_str()).call().map_err(|e| match e {
        ureq::Error::Status(404, _) => "not found".to_string(),
        e => format!("the official site did not answer ({})", reason(&e)),
    })?;
    let body = resp.into_string().map_err(|e| e.to_string())?;
    serde_json::from_str(&body).map_err(|_| "not found".to_string())
}

fn fetch_one(agent: &ureq::Agent, cardno: &str) -> Result<CardDataRecord, String> {
    let v = api_get(agent, "card", &[("cardno".into(), cardno.into())])?;
    let card = v.get("card").filter(|c| c.is_object()).ok_or("not found")?;
    let rec = record_from_api(card);
    if rec.name.is_empty() {
        return Err("not found".into());
    }
    Ok(rec)
}

/// Fetch one card. English card numbers end in "EN" (D-BT05/005EN); when a
/// number without it finds nothing, the EN number is tried too.
/// Fetch the texts of cards saved by an older version again. Their clan names
/// were lost, so their effects cannot be read. Pictures on disk are kept.
pub fn refresh_old_texts() -> Receiver<Vec<CardDataRecord>> {
    let (tx, rx) = mpsc::channel();
    let old: Vec<CardDataRecord> = crate::cards::saved_records(crate::cards::IMPORTED_JSON_PATH)
        .into_iter()
        .filter(|r| r.text_rev < crate::cards::TEXT_REV && r.id.contains('/') && !crate::cards::is_blank_record(r))
        .collect();
    if old.is_empty() { return rx; }
    thread::spawn(move || {
        let agent = ureq::AgentBuilder::new()
            .timeout(Duration::from_secs(20))
            .user_agent("Mozilla/5.0 (VanguardRS personal deck builder)")
            .build();
        for chunk in old.chunks(10) {
            let mut fresh = Vec::new();
            for r in chunk {
                if let Ok(mut n) = fetch_card(&agent, &r.id) {
                    // decks refer to cards by this id
                    n.id = r.id.clone();
                    if !r.image.is_empty() { n.image = r.image.clone(); }
                    fresh.push(n);
                }
                thread::sleep(Duration::from_millis(200));
            }
            if !fresh.is_empty() && tx.send(fresh).is_err() { return; }
        }
    });
    rx
}

pub(crate) fn fetch_card(agent: &ureq::Agent, cardno: &str) -> Result<CardDataRecord, String> {
    match fetch_one(agent, cardno) {
        Ok(r) => Ok(r),
        Err(e) if e != "not found" => Err(e),
        Err(_) => {
            if !cardno.to_uppercase().ends_with("EN") {
                let en = format!("{}EN", cardno);
                match fetch_one(agent, &en) {
                    Ok(r) => return Ok(r),
                    Err(e) if e != "not found" => return Err(e),
                    Err(_) => {
                        return Err(format!("no card with this number on the official site (also tried {}).", en));
                    }
                }
            }
            Err("no card with this number on the official site.".into())
        }
    }
}

fn jstr(v: &serde_json::Value, key: &str) -> String {
    match v.get(key) {
        Some(serde_json::Value::String(s)) => s.trim().to_string(),
        Some(serde_json::Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

/// first number in a field such as "15000+", "+100,000,000" or "-"
pub(crate) fn first_number(s: &str) -> Option<i64> {
    let mut digits = String::new();
    for c in s.chars() {
        if c.is_ascii_digit() {
            digits.push(c);
        } else if c == ',' && !digits.is_empty() {
        } else if !digits.is_empty() {
            break;
        }
    }
    digits.parse().ok()
}

/// effect text from the feed: <br> line breaks and HTML entities
pub fn clean_text(s: &str) -> String {
    use std::sync::LazyLock;
    static BR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)</?br\s*/?>").unwrap());
    static LT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"&lt;?").unwrap());
    static GT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"&gt;?").unwrap());
    static TAGS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)</?(?:font|i|b|u|em|strong|span|p|div|a|img|ruby|rt|sup|sub)(?:\s[^>]*)?/?>").unwrap());
    let t = BR.replace_all(s, "\n");
    // a bracket the list leaves out: "[Counter-Blast 1 & Rest] a rear-guard]", and a picture in its
    // place that is not closed: "<img src='../jsp-material/img/Rest] this unit]"
    static BARE_REST: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)(?:<img [^>\n\]]*/|(& ?))Rest\]").unwrap());
    let t = BARE_REST.replace_all(&t, |c: &regex::Captures| c.get(1).map_or("[[Rest]".to_string(), |and| format!("{}[Rest]", and.as_str())));
    let t = TAGS.replace_all(&t, "");
    // names such as <Royal Paladin> are part of the text, not HTML; the feed
    // also writes them as "&ltRoyal Paladin&gt" without the semicolons, as
    // "&laquo;Shadow Paladin&raquo;", and at times with one sign too many
    let t = LT.replace_all(&t, "<").replace("&laquo;", "<").replace("&raquo;", ">");
    let t = GT.replace_all(&t, ">");
    static TWICE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(<)<+|(>)>+").unwrap());
    let t = TWICE.replace_all(&t, "$1$2");
    static SIGN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"&(hearts|#9829|#x2665|#x266[Bb]);?").unwrap());
    let t = SIGN.replace_all(&t, |c: &regex::Captures| if c[1].starts_with("#x266") && !c[1].ends_with('5') { "♫" } else { "♥" });
    // other signs by their number: "&#91;" is "[" (the feed also has "&91;")
    static CODE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"&(?:#(\d{2,6})|(91|93));").unwrap());
    let t = CODE.replace_all(&t, |c: &regex::Captures| {
        let n = c.get(1).or(c.get(2)).and_then(|n| n.as_str().parse().ok());
        n.and_then(char::from_u32).filter(|c| !c.is_control()).map(String::from).unwrap_or_default()
    });
    let t = t
        .replace("&quot;", "\"")
        .replace("&nbsp;", " ")
        .replace("&amp;", "&");
    // full-width punctuation the game font cannot draw
    let t: String = t
        .chars()
        .map(|c| match c {
            '－' | '−' | '‐' => '-',
            '：' => ':',
            '（' => '(',
            '）' => ')',
            '［' => '[',
            '］' => ']',
            '、' => ',',
            '　' => ' ',
            c => c,
        })
        .collect();
    let t = t.trim();
    if t == "-" { String::new() } else { t.to_string() }
}

/// picture address, as the site's own script builds it
pub fn picture_url(picture: &str) -> String {
    let p = picture.trim();
    if p.is_empty() || p == "-" {
        return String::new();
    }
    if p.starts_with("http://") || p.starts_with("https://") {
        return p.to_string();
    }
    if p.starts_with('/') {
        return format!("{}{}", BASE_URL, p);
    }
    let path: Vec<String> = p.split('/').map(|s| urlencoding::encode(s).into_owned()).collect();
    format!("{}/wordpress/wp-content/images/cardlist/{}", BASE_URL, path.join("/"))
}

/// One card from the official feed.
///
/// card_kind: 1 normal unit, 2 trigger unit, 3 G unit, 4 other (markers),
/// 5 normal order, 6 blitz order, 7 set order, 8 trigger order, 9 ride deck crest.
/// What cannot be put in a deck (tokens, tickets, markers) becomes a crest.
pub fn record_from_api(c: &serde_json::Value) -> CardDataRecord {
    let id = jstr(c, "card_number");
    let name = clean_text(&jstr(c, "card_name"));
    // some tokens and tickets are listed as units and orders: D-BT13/T01EN, DZ-PS01/TI01EN
    let ticket = matches!(name.as_str(), "Energy" | "Quick Shield" | "Guardian Shield" | "Persona Shield")
        || id.split_once('/').and_then(|(_, n)| n.strip_prefix("TI").or(n.strip_prefix('T'))).is_some_and(|n| n.trim_start_matches(['+', '＋']).starts_with(|c: char| c.is_ascii_digit()));
    let kind = if ticket { "4".into() } else { jstr(c, "card_kind") };
    let text = clean_text(&jstr(c, "text"));
    let low_text = text.to_lowercase();
    // a few rows are left in Japanese
    let skill_raw = jstr(c, "skill_icon").replace("ブースト", "Boost").replace("インターセプト", "Intercept").replace("ツインドライブ", "Twin").to_lowercase();
    // whole sets have triggers on cards that are none
    let trig_raw = if matches!(kind.as_str(), "2" | "8" | "") { jstr(c, "card_trigger").to_lowercase() } else { String::new() };
    let grade = first_number(&jstr(c, "grade")).unwrap_or(0) as i32;

    let card_type = match kind.as_str() {
        "3" => CardType::G,
        "5" | "6" | "7" | "8" => CardType::Order,
        "4" | "9" => CardType::Crest,
        _ => CardType::Unit,
    };
    let order = card_type == CardType::Order;
    let subtype = match kind.as_str() {
        "6" => Some(OrderSubtype::Blitz),
        "7" => Some(OrderSubtype::Set),
        "5" | "8" => Some(OrderSubtype::Normal),
        _ => None,
    };
    let trigger = if trig_raw.contains("over") {
        Some(TriggerType::Over)
    } else if trig_raw.contains("crit") {
        Some(TriggerType::Crit)
    } else if trig_raw.contains("draw") {
        Some(TriggerType::Draw)
    } else if trig_raw.contains("heal") {
        Some(TriggerType::Heal)
    } else if trig_raw.contains("front") {
        Some(TriggerType::Front)
    } else if trig_raw.contains("stand") {
        Some(TriggerType::Stand)
    } else {
        None
    };
    let trigger_power = match trigger {
        Some(TriggerType::Over) => 100_000_000,
        Some(_) => first_number(&trig_raw).unwrap_or(10000),
        None => 10000,
    };
    let skill = if skill_raw.contains("triple") {
        Some(SkillIcon::Triple)
    } else if skill_raw.contains("twin") {
        Some(SkillIcon::Twin)
    } else if skill_raw.contains("intercept") {
        Some(SkillIcon::Intercept)
    } else if skill_raw.contains("boost") {
        Some(SkillIcon::Boost)
    } else {
        None
    };
    let gift = if skill_raw.contains("force") {
        Some(GiftType::Force)
    } else if skill_raw.contains("accel") {
        Some(GiftType::Accel)
    } else if skill_raw.contains("protect") {
        Some(GiftType::Protect)
    } else {
        None
    };
    let amount = |field: &str| if order { 0 } else { first_number(&jstr(c, field)).unwrap_or(0) };
    let shield = amount("shield");
    let gguardian = card_type == CardType::G && (low_text.contains("g guardian") || shield > 0);
    let nation = {
        let a = jstr(c, "country");
        let b = jstr(c, "country2");
        if b.is_empty() || b == "-" { a } else { format!("{} / {}", a, b) }
    };
    let clean = |s: String| if s == "-" { String::new() } else { s };

    let mut rec = CardDataRecord {
        text_rev: crate::cards::TEXT_REV,
        id,
        name,
        card_type,
        subtype,
        grade,
        power: amount("power"),
        shield,
        critical: first_number(&jstr(c, "critical")).unwrap_or(1) as i32,
        skill,
        trigger,
        trigger_power,
        gift,
        persona: grade >= 3 && skill_raw.contains("persona ride"),
        sentinel: low_text.contains("sentinel") && (low_text.contains("[cont]:sentinel") || low_text.contains("[cont]: sentinel") || low_text.starts_with("sentinel")),
        gguardian,
        stride_cost: 3,
        nation: clean(nation),
        clan: clean(jstr(c, "clan")),
        race: clean(jstr(c, "tribe")),
        text,
        image: picture_url(&jstr(c, "picture")),
        regulation: jstr(c, "regulation"),
    };
    crate::cards::facts::correct(&mut rec);
    rec
}

/// Search filters to send to the card feed, taken from a card search URL
/// (…/cardlist/cardsearch/?expansion=184). A product page
/// (…/products/dbt05/) is read for the card search link it holds.
fn search_query_from_url(agent: &ureq::Agent, input: &str) -> Result<Vec<(String, String)>, String> {
    let url = Url::parse(input.trim()).map_err(|_| "That is not a web address.".to_string())?;
    let keep = |k: &str| !matches!(k, "page" | "per_page" | "cardno" | "id" | "view");
    let q: Vec<(String, String)> = url
        .query_pairs()
        .filter(|(k, v)| keep(k) && !v.is_empty())
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    if !q.is_empty() {
        return Ok(q);
    }
    let html = agent
        .get(url.as_str())
        .call()
        .map_err(|e| format!("the page could not be read ({})", reason(&e)))?
        .into_string()
        .map_err(|e| e.to_string())?;
    let re = Regex::new(r#"cardsearch/\?([^"'\s<>]+)"#).unwrap();
    if let Some(c) = re.captures(&html) {
        let qs = c[1].replace("&amp;", "&");
        let inner = Url::parse(&format!("{}/cardlist/cardsearch/?{}", BASE_URL, qs)).map_err(|e| e.to_string())?;
        let q: Vec<(String, String)> = inner
            .query_pairs()
            .filter(|(k, v)| keep(k) && !v.is_empty())
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();
        if !q.is_empty() {
            return Ok(q);
        }
    }
    Err("No card search found on that page. Open the set's card list on the official site and paste that address.".into())
}

/// every card a search matches, read straight from the feed
fn scrape_search(
    agent: &ureq::Agent,
    input: &str,
    max_pages: usize,
    delay_ms: u64,
    tx: &mpsc::Sender<ScrapeEvent>,
) -> Result<Vec<CardDataRecord>, String> {
    let query = search_query_from_url(agent, input)?;
    let mut out: Vec<CardDataRecord> = Vec::new();
    for page in 1..=max_pages {
        let mut q = query.clone();
        q.push(("page".into(), page.to_string()));
        q.push(("per_page".into(), PER_PAGE.to_string()));
        let v = api_get(agent, "cards", &q)?;
        let total = v.get("total").and_then(|t| t.as_u64().or_else(|| t.as_str().and_then(|s| s.parse().ok()))).unwrap_or(0) as usize;
        let items = v.get("items").and_then(|i| i.as_array()).cloned().unwrap_or_default();
        if items.is_empty() {
            break;
        }
        for it in &items {
            let rec = record_from_api(it);
            if !rec.id.is_empty() && !rec.name.is_empty() && !out.iter().any(|r| r.id == rec.id) {
                out.push(rec);
            }
        }
        let _ = tx.send(ScrapeEvent::Status(format!("Found {} of {} cards…", out.len(), total)));
        if out.len() >= total {
            break;
        }
        if delay_ms > 0 {
            thread::sleep(Duration::from_millis(delay_ms));
        }
    }
    if out.is_empty() {
        return Err("The search found no cards.".into());
    }
    Ok(out)
}

pub(crate) fn download_image(agent: &ureq::Agent, img_url: &str, cardno: &str) -> Result<String, String> {
    fs::create_dir_all(IMAGES_DIR).map_err(|e| e.to_string())?;
    let low = img_url.to_lowercase();
    let ext = if low.contains(".jpg") || low.contains(".jpeg") {
        "jpg"
    } else if low.contains(".webp") {
        "webp"
    } else {
        "png"
    };
    // written the same way on Windows: the card goes to the other player's computer with it
    let path = format!("{}/{}.{}", IMAGES_DIR, safe_filename(cardno), ext);
    if !Path::new(&path).exists() {
        let bytes = picture_bytes(agent, img_url)?;
        // a page that says something else would be taken for the picture from now on
        if image::guess_format(&bytes).is_err() { return Err("the site sent no picture".into()); }
        crate::files::write_whole(Path::new(&path), &bytes)?;
    }
    Ok(path)
}

pub(crate) fn picture_bytes(agent: &ureq::Agent, url: &str) -> Result<Vec<u8>, String> {
    let first = (|| -> Result<Vec<u8>, String> {
        let resp = agent.get(url).call().map_err(|e| reason(&e))?;
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut resp.into_reader().take(40 * 1024 * 1024), &mut bytes).map_err(|e| e.to_string())?;
        Ok(bytes)
    })();
    // some picture servers (the wiki's) refuse this HTTP client but serve
    // curl, which comes with Linux and with Windows 10 and later
    first.or_else(|e| {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        fs::create_dir_all(IMAGES_DIR).map_err(|e| e.to_string())?;
        let part = Path::new(IMAGES_DIR).join(format!("curl{}.part", NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        download_with_curl(url, &part).map_err(|e2| format!("{}; curl: {}", e, e2))?;
        let bytes = fs::read(&part).map_err(|e| e.to_string());
        let _ = fs::remove_file(&part);
        bytes
    })
}

fn download_with_curl(url: &str, path: &Path) -> Result<(), String> {
    let mut cmd = std::process::Command::new("curl");
    cmd.args(["-sSfL", "--max-time", "60", "-o"]).arg(path).arg(url);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // no console window
    }
    let out = cmd.output().map_err(|e| format!("not available ({})", e))?;
    if out.status.success() && path.exists() {
        Ok(())
    } else {
        let _ = fs::remove_file(path);
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn errors_are_told_in_a_few_words() {
        let e = ureq::Error::Status(500, ureq::Response::new(500, "Oops", "").unwrap());
        assert_eq!(reason(&e), "error 500");
    }

    #[test]
    fn reads_official_feed_records() {
        // shapes as returned by en.cf-vanguard.com/manage/en-api
        let blaster = json!({"card_number":"D-BT05/005EN","card_name":"Blaster Blade","card_kind":"1",
            "tribe":"Human","country":"Keter Sanctuary","country2":"","clan":"Royal Paladin","grade":"2",
            "power":"10000","shield":"5000","critical":"1","skill_icon":"Intercept","card_trigger":"",
            "text":"[AUTO]:When this unit is placed on (VC), [COST][Counter-Blast 1], choose one of your opponent&#039;s rear-guards, and retire it.<br>[AUTO]:When this unit is placed on (RC), retire it.",
            "picture":"dbt05/dbt05_005.png"});
        let r = record_from_api(&blaster);
        assert_eq!(r.id, "D-BT05/005EN");
        assert_eq!(r.name, "Blaster Blade");
        assert_eq!((r.grade, r.power, r.shield, r.critical), (2, 10000, 5000, 1));
        assert_eq!(r.card_type, CardType::Unit);
        assert_eq!(r.skill, Some(SkillIcon::Intercept));
        assert_eq!(r.nation, "Keter Sanctuary");
        assert_eq!(r.race, "Human");
        assert!(r.text.contains("opponent's rear-guards") && r.text.contains("\n[AUTO]"), "{}", r.text);
        assert_eq!(clean_text("[overDress]－\"Trickstar\"（x）"), "[overDress]-\"Trickstar\"(x)");
        // signs the list writes as codes: G-BT06/104EN, V-BT11/011EN, DZ-BT03/014EN, BT01/002EN, BT01/020EN
        for (raw, shown) in [
            ("[ACT](RC):&#91;[Rest] this unit&#93; It&#039;s", "[ACT](RC):[[Rest] this unit] It's"),
            ("[COST]&91;[Rest] a rear-guard], Liael & Amorta &amp; co", "[COST][[Rest] a rear-guard], Liael & Amorta & co"),
            ("only &laquo;Shadow Paladin&raquo; for its clan", "only <Shadow Paladin> for its clan"),
            ("a <Royal Paladin>&gt vanguard or <&ltSpike Brothers>", "a <Royal Paladin> vanguard or <Spike Brothers>"),
            // V-BT11/062EN and others leave out a bracket, G-CB05/055EN has the pieces of a picture
            ("[COST][Soul-Blast 1 & Rest] this unit and another rear-guard], and", "[COST][Soul-Blast 1 & [Rest] this unit and another rear-guard], and"),
            ("[ACT](RC):<img src='../jsp-material/img/Rest] this unit] Choose one", "[ACT](RC):[[Rest] this unit] Choose one"),
            ("[COST][Counter-Blast 1 & [Rest] this unit], and", "[COST][Counter-Blast 1 & [Rest] this unit], and"),
        ] {
            assert_eq!(clean_text(raw), shown);
            // the same for a card that was saved with them
            let saved = CardDataRecord { text: raw.into(), ..record_from_api(&blaster) };
            assert_eq!(crate::cards::CardDef::from_record(saved).text, shown);
        }
        assert_eq!(r.image, "https://en.cf-vanguard.com/wordpress/wp-content/images/cardlist/dbt05/dbt05_005.png");

        let heal = json!({"card_number":"D-BT05/022EN","card_name":"Stealth Fiend, Amaviera","card_kind":"2",
            "grade":"0","power":"5000","shield":"10000","critical":"1","skill_icon":"Boost","card_trigger":"Heal +10000","text":"-","picture":"x/y.png"});
        let r = record_from_api(&heal);
        assert_eq!(r.trigger, Some(TriggerType::Heal));
        assert_eq!(r.trigger_power, 10000);
        assert!(r.text.is_empty());

        let crit = json!({"card_number":"V-EB01/030EN","card_name":"C","card_kind":"2","grade":"0","power":"5000","shield":"15000","critical":"1","skill_icon":"Boost","card_trigger":"Critical Trigger +5000","text":"","picture":""});
        let r = record_from_api(&crit);
        assert_eq!((r.trigger, r.trigger_power), (Some(TriggerType::Crit), 5000));

        let over = json!({"card_number":"D-PR/044EN","card_name":"O","card_kind":"8","grade":"0","power":"","shield":"","critical":"","skill_icon":"","card_trigger":"Over +100,000,000","text":"","picture":""});
        let r = record_from_api(&over);
        assert_eq!(r.card_type, CardType::Order);
        assert_eq!((r.trigger, r.trigger_power), (Some(TriggerType::Over), 100_000_000));

        let force = json!({"card_number":"V-BT01/001EN","card_name":"King of Knights, Alfred","card_kind":"1","grade":"3","power":"13000","shield":"-","critical":"1","skill_icon":"Twin Drive!!, Force","card_trigger":"-","text":"","picture":"vbt01/VBT01_001EN.png"});
        let r = record_from_api(&force);
        assert_eq!((r.skill, r.gift, r.shield, r.trigger), (Some(SkillIcon::Twin), Some(GiftType::Force), 0, None));

        let persona = json!({"card_number":"D-BT05/001EN","card_name":"D","card_kind":"1","grade":"3","power":"13000","shield":"","critical":"1","skill_icon":"Twin Drive, Persona Ride","card_trigger":"","text":"","picture":""});
        assert!(record_from_api(&persona).persona);

        let g = json!({"card_number":"G-BT01/001EN","card_name":"G","card_kind":"3","grade":"4","power":"15000+","shield":"-","critical":"1","skill_icon":"Triple Drive!!!","card_trigger":"-","text":"[Stride]-Stride Step-","picture":""});
        let r = record_from_api(&g);
        assert_eq!((r.card_type, r.power, r.skill, r.gguardian), (CardType::G, 15000, Some(SkillIcon::Triple), false));

        let sentinel = json!({"card_number":"BCS2526/VGS01","card_name":"M","card_kind":"1","grade":"1","power":"1","shield":"0","critical":"1","skill_icon":"Boost","card_trigger":"","text":"[CONT]:Sentinel<br>[AUTO]:When this unit is put on (GC), it gets shield.","picture":""});
        assert!(record_from_api(&sentinel).sentinel);
        assert!(!record_from_api(&blaster).sentinel);
    }

    /// Talks to the real site: cargo test -- --ignored live_official_site
    #[test]
    #[ignore]
    fn live_official_site() {
        let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(30)).build();
        // a number typed without EN still finds the card
        let r = fetch_card(&agent, "D-BT05/005").unwrap();
        assert_eq!((r.id.as_str(), r.name.as_str()), ("D-BT05/005EN", "Blaster Blade"));
        assert!(r.text.contains("Counter-Blast"));
        assert!(fetch_card(&agent, "D-BT05/999EN").is_err());
        let (tx, _rx) = mpsc::channel();
        let set = scrape_search(&agent, "https://en.cf-vanguard.com/products/dbt05/", 10, 200, &tx).unwrap();
        assert!(set.len() > 150, "{}", set.len());
        assert!(set.iter().any(|c| c.trigger == Some(TriggerType::Heal)));
        let resp = agent.get(&r.image).call().unwrap();
        assert!(resp.content_type().starts_with("image/"));
    }
}
