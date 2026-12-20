use crate::cards::{CardDataRecord, CardDb, CardType, GiftType, OrderSubtype, SkillIcon, TriggerType};
use regex::Regex;
use scraper::{Html, Selector};
use std::fs;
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
    let re = Regex::new(r"([A-Za-z0-9]+(?:-[A-Za-z0-9]+)*/[A-Za-z0-9]+)").unwrap();
    let mut out = Vec::new();
    for m in re.find_iter(input) {
        let s = m.as_str().to_string();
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
            .timeout(Duration::from_secs(20))
            .user_agent("Mozilla/5.0 (VanguardRS personal deck builder)")
            .build();

        let cardnos = match job {
            ScrapeJob::CardList(list) => list,
            ScrapeJob::SearchUrl { url, max_pages } => {
                let _ = tx.send(ScrapeEvent::Status(format!("Scanning search URL: {}", url)));
                match scrape_search_urls(&agent, &url, max_pages, delay_ms, &tx) {
                    Ok(v) => v,
                    Err(e) => {
                        let _ = tx.send(ScrapeEvent::Error(format!("Search failed: {}", e)));
                        let _ = tx.send(ScrapeEvent::Done { total_saved: 0 });
                        return;
                    }
                }
            }
        };

        if cardnos.is_empty() {
            let _ = tx.send(ScrapeEvent::Error("No card numbers found.".into()));
            let _ = tx.send(ScrapeEvent::Done { total_saved: 0 });
            return;
        }

        let total = cardnos.len();
        let mut records = Vec::new();
        for (i, cardno) in cardnos.iter().enumerate() {
            let encoded = urlencoding::encode(cardno).replace("%2F", "/");
            let detail_url = format!("{}/cardlist/?cardno={}", BASE_URL, encoded);
            let _ = tx.send(ScrapeEvent::Status(format!("[{}/{}] Fetching {}...", i + 1, total, cardno)));
            match agent.get(&detail_url).call() {
                Ok(resp) => match resp.into_string() {
                    Ok(html) => {
                        let mut rec = parse_detail_html(&html, cardno);
                        if download_images && !rec.image.is_empty() {
                            if let Ok(local_path) = download_image(&agent, &rec.image, &rec.id) {
                                rec.image = local_path;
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
                    }
                    Err(e) => {
                        let _ = tx.send(ScrapeEvent::Error(format!("{} read error: {}", cardno, e)));
                    }
                },
                Err(e) => {
                    let _ = tx.send(ScrapeEvent::Error(format!("{} HTTP error: {}", cardno, e)));
                }
            }
            if delay_ms > 0 && i + 1 < total {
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

fn scrape_search_urls(
    agent: &ureq::Agent,
    base_url: &str,
    max_pages: usize,
    delay_ms: u64,
    tx: &mpsc::Sender<ScrapeEvent>,
) -> Result<Vec<String>, String> {
    let re = Regex::new(r"cardno=([A-Za-z0-9\-/%]+)").unwrap();
    let mut found = Vec::new();
    for page in 1..=max_pages {
        let sep = if base_url.contains('?') { '&' } else { '?' };
        let url = if page == 1 {
            base_url.to_string()
        } else {
            format!("{}{}page={}", base_url, sep, page)
        };
        let _ = tx.send(ScrapeEvent::Status(format!("Scanning page {}...", page)));
        let html = agent
            .get(&url)
            .call()
            .map_err(|e| e.to_string())?
            .into_string()
            .map_err(|e| e.to_string())?;
        let mut added = 0;
        for caps in re.captures_iter(&html) {
            let decoded = urlencoding::decode(&caps[1])
                .map(|c| c.into_owned())
                .unwrap_or_else(|_| caps[1].to_string());
            if !found.contains(&decoded) {
                found.push(decoded);
                added += 1;
            }
        }
        if added == 0 {
            break;
        }
        if delay_ms > 0 {
            thread::sleep(Duration::from_millis(delay_ms));
        }
    }
    Ok(found)
}

fn download_image(agent: &ureq::Agent, img_url: &str, cardno: &str) -> Result<String, String> {
    fs::create_dir_all(IMAGES_DIR).map_err(|e| e.to_string())?;
    let ext = if img_url.to_lowercase().contains(".jpg") || img_url.to_lowercase().contains(".jpeg") {
        "jpg"
    } else if img_url.to_lowercase().contains(".webp") {
        "webp"
    } else {
        "png"
    };
    let filename = format!("{}.{}", safe_filename(cardno), ext);
    let path = Path::new(IMAGES_DIR).join(&filename);
    if path.exists() {
        return Ok(path.to_string_lossy().to_string());
    }
    let resp = agent.get(img_url).call().map_err(|e| e.to_string())?;
    let mut reader = resp.into_reader();
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(&mut reader, &mut bytes).map_err(|e| e.to_string())?;
    fs::write(&path, &bytes).map_err(|e| e.to_string())?;
    Ok(path.to_string_lossy().to_string())
}

fn select_text(doc: &Html, selectors: &[&str]) -> String {
    for s in selectors {
        if let Ok(sel) = Selector::parse(s) {
            if let Some(el) = doc.select(&sel).next() {
                let txt = el.text().collect::<Vec<_>>().join(" ").trim().to_string();
                if !txt.is_empty() {
                    return txt;
                }
            }
        }
    }
    String::new()
}

pub fn parse_detail_html(html: &str, cardno: &str) -> CardDataRecord {
    let doc = Html::parse_document(html);
    let full_text = doc.root_element().text().collect::<Vec<_>>().join("\n");

    let name = {
        let n = select_text(&doc, &[".cardlist_detail .name", ".cardlist-detail .name", ".name", ".card-name", "h1"]);
        n.lines().next().unwrap_or(cardno).trim().to_string()
    };
    let effect_text = select_text(&doc, &[".cardlist_detail .effect", ".cardlist-detail .effect", ".effect", ".card-text", ".text"]);
    let raw_type = select_text(&doc, &[".type", ".card-type"]).to_lowercase();
    let nation = select_text(&doc, &[".nation"]);
    let clan = select_text(&doc, &[".clan"]);
    let race = select_text(&doc, &[".race"]);
    let raw_skill = select_text(&doc, &[".skill"]).to_lowercase();
    let raw_gift = select_text(&doc, &[".gift"]).to_lowercase();
    let raw_trigger = select_text(&doc, &[".trigger"]).to_lowercase();

    let grade = Regex::new(r"(?i)grade\s*(\d+)")
        .unwrap()
        .captures(&full_text)
        .and_then(|c| c[1].parse::<i32>().ok())
        .unwrap_or(0);
    let power = Regex::new(r"(?i)power\s*([\d,]+)")
        .unwrap()
        .captures(&full_text)
        .and_then(|c| c[1].replace(',', "").parse::<i64>().ok())
        .unwrap_or(0);
    let critical = Regex::new(r"(?i)critical\s*(\d+)")
        .unwrap()
        .captures(&full_text)
        .and_then(|c| c[1].parse::<i32>().ok())
        .unwrap_or(1);
    let shield = Regex::new(r"(?i)shield\s*([\d,]+)")
        .unwrap()
        .captures(&full_text)
        .and_then(|c| c[1].replace(',', "").parse::<i64>().ok())
        .unwrap_or(0);

    let gguardian = raw_type.contains("g guardian") || effect_text.to_lowercase().contains("g guardian");
    let card_type = if raw_type.contains("g unit") || gguardian || grade >= 4 && full_text.to_lowercase().contains("g unit") {
        CardType::G
    } else if raw_type.contains("order") {
        CardType::Order
    } else {
        CardType::Unit
    };
    let subtype = if card_type == CardType::Order {
        if raw_type.contains("blitz") {
            Some(OrderSubtype::Blitz)
        } else if raw_type.contains("set") {
            Some(OrderSubtype::Set)
        } else {
            Some(OrderSubtype::Normal)
        }
    } else {
        None
    };

    let skill = if raw_skill.contains("triple") {
        Some(SkillIcon::Triple)
    } else if raw_skill.contains("twin") {
        Some(SkillIcon::Twin)
    } else if raw_skill.contains("intercept") {
        Some(SkillIcon::Intercept)
    } else if raw_skill.contains("boost") {
        Some(SkillIcon::Boost)
    } else if grade <= 1 && card_type == CardType::Unit {
        Some(SkillIcon::Boost)
    } else if grade == 2 && card_type == CardType::Unit {
        Some(SkillIcon::Intercept)
    } else if grade == 3 && card_type == CardType::Unit {
        Some(SkillIcon::Twin)
    } else if card_type == CardType::G && !gguardian {
        Some(SkillIcon::Triple)
    } else {
        None
    };

    let trig_str = if raw_trigger.is_empty() {
        full_text.to_lowercase()
    } else {
        raw_trigger
    };
    let trigger = if trig_str.contains("over trigger") || trig_str.contains("overtrigger") {
        Some(TriggerType::Over)
    } else if trig_str.contains("critical trigger") || trig_str == "critical" {
        Some(TriggerType::Crit)
    } else if trig_str.contains("front trigger") || trig_str == "front" {
        Some(TriggerType::Front)
    } else if trig_str.contains("heal trigger") || trig_str == "heal" {
        Some(TriggerType::Heal)
    } else if trig_str.contains("draw trigger") || trig_str == "draw" {
        Some(TriggerType::Draw)
    } else if trig_str.contains("stand trigger") || trig_str == "stand" {
        Some(TriggerType::Stand)
    } else {
        None
    };
    let trigger_power = if trigger == Some(TriggerType::Over) {
        100_000_000
    } else {
        10000
    };

    let gift = if raw_gift.contains("force") {
        Some(GiftType::Force)
    } else if raw_gift.contains("accel") {
        Some(GiftType::Accel)
    } else if raw_gift.contains("protect") {
        Some(GiftType::Protect)
    } else {
        None
    };

    let persona = full_text.to_lowercase().contains("persona ride");
    let sentinel = effect_text.to_lowercase().contains("sentinel") || full_text.to_lowercase().contains("sentinel.");

    let mut image = String::new();
    for sel_str in &[".cardlist_detail .image img", ".cardlist-detail .image img", ".image img", "img[src*='cardlist']"] {
        if let Ok(sel) = Selector::parse(sel_str) {
            if let Some(el) = doc.select(&sel).next() {
                if let Some(src) = el.value().attr("src") {
                    if let Ok(base) = Url::parse(BASE_URL) {
                        if let Ok(joined) = base.join(src) {
                            image = joined.to_string();
                            break;
                        }
                    }
                }
            }
        }
    }

    CardDataRecord {
        id: cardno.to_string(),
        name: if name.is_empty() { cardno.to_string() } else { name },
        card_type,
        subtype,
        grade,
        power,
        shield,
        critical,
        skill,
        trigger,
        trigger_power,
        gift,
        persona,
        sentinel,
        gguardian,
        stride_cost: 3,
        nation,
        clan,
        race,
        text: effect_text,
        image,
    }
}
