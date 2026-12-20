//! Reads cards from the official card list (en.cf-vanguard.com): name, stats,
//! effect text and the card picture. Runs on a background thread and reports
//! progress through a channel. The page layout is read with CSS selectors
//! first and plain-text patterns as a fallback, so small site changes still
//! work; the URLs are editable in the deck builder.
use crate::model::CardDef;
use crate::storage;
use scraper::{Html, Selector};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

pub enum Msg {
    Status(String),
    Card(CardDef),
    Failed(String, String),
    Done(usize),
}

pub struct Job {
    pub rx: Receiver<Msg>,
}

const UA: &str = "Mozilla/5.0 (X11; Linux x86_64) VanguardSim/0.1 (personal deck builder)";

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(30)))
        .user_agent(UA)
        .tls_config(ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build())
        .build()
        .into()
}

fn get_text(a: &ureq::Agent, url: &str) -> anyhow::Result<String> {
    let mut r = a.get(url).call()?;
    Ok(r.body_mut().with_config().limit(20 * 1024 * 1024).read_to_string()?)
}

pub fn get_bytes(url: &str) -> anyhow::Result<Vec<u8>> {
    let a = agent();
    let mut r = a.get(url).call()?;
    Ok(r.body_mut().with_config().limit(30 * 1024 * 1024).read_to_vec()?)
}

fn url_encode(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_./".contains(&b) {
            o.push(b as char);
        } else {
            o.push_str(&format!("%{b:02X}"));
        }
    }
    o
}

fn url_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 3 <= b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

/// card numbers in free text ("4 D-BT01/001EN", urls with cardno=...)
pub fn find_cardnos(text: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    let push = |out: &mut Vec<String>, s: String| {
        if !out.contains(&s) {
            out.push(s)
        }
    };
    for part in text.split("cardno=").skip(1) {
        let end = part.find(|c: char| !(c.is_ascii_alphanumeric() || "-/%".contains(c))).unwrap_or(part.len());
        if end > 0 {
            push(&mut out, url_decode(&part[..end]));
        }
    }
    for tok in text.split(|c: char| c.is_whitespace() || c == ',' || c == ';' || c == '"' || c == '\'') {
        let t = tok.trim_matches(|c: char| !c.is_ascii_alphanumeric());
        // e.g. D-BT01/001EN, DZ-SS01/001EN, V-EB01/001EN, BT01/001EN
        if let Some((a, b)) = t.split_once('/') {
            if !a.is_empty() && !b.is_empty() && a.chars().any(|c| c.is_ascii_digit()) && b.chars().all(|c| c.is_ascii_alphanumeric()) {
                push(&mut out, t.to_string());
            }
        }
    }
    out
}

fn sel(s: &str) -> Selector {
    Selector::parse(s).unwrap()
}

fn text_of(root: scraper::ElementRef, classes: &[&str]) -> String {
    for c in classes {
        if let Some(el) = root.select(&sel(&format!(".{c}"))).next() {
            let t: Vec<String> = el.text().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
            if !t.is_empty() {
                return t.join("\n");
            }
        }
    }
    String::new()
}

fn num(s: &str) -> Option<i64> {
    let mut digits = String::new();
    let mut started = false;
    for c in s.chars() {
        if c.is_ascii_digit() {
            digits.push(c);
            started = true;
        } else if c == ',' && started {
        } else if started {
            break;
        }
    }
    digits.parse().ok()
}

fn after_label(full: &str, label: &str) -> Option<String> {
    let low = full.to_lowercase();
    let i = low.find(&label.to_lowercase())?;
    let rest = &full[i + label.len()..];
    let t = rest.trim_start_matches(|c: char| c == ':' || c.is_whitespace());
    Some(t.lines().next().unwrap_or("").trim().to_string())
}

/// turn one card detail page into a card definition
pub fn parse_detail(html: &str, cardno: &str, base: &str) -> Option<CardDef> {
    let doc = Html::parse_document(html);
    let root = doc
        .select(&sel(".cardlist_detail"))
        .next()
        .or_else(|| doc.select(&sel(".cardlist-detail")).next())
        .unwrap_or_else(|| doc.root_element());
    let data = root.select(&sel(".data")).next().unwrap_or(root);
    let full: String = data.text().map(str::trim).filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n");
    let mut name = text_of(data, &["name", "card-name", "cardname"]).lines().next().unwrap_or("").to_string();
    if name.is_empty() {
        name = doc.select(&sel("h1")).next().map(|h| h.text().collect::<String>().trim().to_string()).unwrap_or_default();
    }
    if name.is_empty() {
        return None;
    }
    let field = |k: &str| {
        let t = text_of(data, &[k]);
        if t.is_empty() { after_label(&full, k).unwrap_or_default() } else { t }
    };
    let mut d = CardDef { id: cardno.to_string(), name, scraped: true, ..Default::default() };
    let typ = field("type").to_lowercase();
    if typ.contains("order") {
        d.kind = Some("order".into());
    } else if typ.contains("g unit") || typ.contains("g guardian") {
        d.kind = Some("g".into());
    }
    d.grade = num(&field("grade")).or(Some(0));
    d.power = num(&field("power"));
    d.critical = num(&field("critical"));
    d.shield = num(&field("shield"));
    let trig = field("trigger").to_lowercase();
    for (k, v) in [("crit", "crit"), ("draw", "draw"), ("heal", "heal"), ("front", "front"), ("over", "over"), ("stand", "stand")] {
        if trig.contains(k) {
            d.trigger = Some(v.into());
            d.trigger_power = Some(if v == "over" { 100_000_000 } else { num(&trig).unwrap_or(10000) });
            break;
        }
    }
    if d.trigger.is_none() {
        let low = full.to_lowercase();
        for (k, v) in [("critical trigger", "crit"), ("draw trigger", "draw"), ("heal trigger", "heal"), ("front trigger", "front"), ("over trigger", "over"), ("stand trigger", "stand")] {
            if low.contains(k) {
                d.trigger = Some(v.into());
                d.trigger_power = Some(if v == "over" { 100_000_000 } else { 10000 });
                break;
            }
        }
    }
    let sk = field("skill").to_lowercase();
    d.skill = if sk.contains("triple") {
        Some("triple".into())
    } else if sk.contains("twin") {
        Some("twin".into())
    } else if sk.contains("intercept") {
        Some("intercept".into())
    } else if sk.contains("boost") {
        Some("boost".into())
    } else {
        None
    };
    let text = text_of(data, &["effect", "text", "card-text"]);
    let gift = format!("{} {}", field("gift"), text).to_lowercase().replace(' ', "");
    for g in ["force", "accel", "protect"] {
        if gift.contains(&format!("imaginarygift:{g}")) || field("gift").to_lowercase().contains(g) {
            d.gift = Some(g.into());
            break;
        }
    }
    let tl = text.to_lowercase();
    if tl.contains("persona ride") || sk.contains("persona") {
        d.persona = Some(true);
    }
    if tl.split(|c: char| !c.is_alphanumeric()).any(|w| w == "sentinel") {
        d.sentinel = Some(true);
    }
    for (k, slot) in [("nation", &mut d.nation), ("clan", &mut d.clan), ("race", &mut d.race)] {
        let v = text_of(data, &[k]);
        if !v.is_empty() {
            *slot = Some(v.lines().next().unwrap_or("").to_string());
        }
    }
    if !text.is_empty() {
        d.text = Some(text);
    }
    let img = root
        .select(&sel(".image img"))
        .next()
        .or_else(|| doc.select(&sel("img[src*='cardlist']")).next())
        .and_then(|i| i.value().attr("src").or(i.value().attr("data-src")).map(str::to_string));
    if let Some(src) = img {
        d.image = Some(if src.starts_with("http") {
            src
        } else if src.starts_with("//") {
            format!("https:{src}")
        } else {
            format!("{}/{}", base.trim_end_matches('/'), src.trim_start_matches('/'))
        });
    }
    Some(d)
}

fn site_base(url: &str) -> String {
    let parts: Vec<&str> = url.splitn(4, '/').collect();
    if parts.len() >= 3 { format!("{}//{}", parts[0], parts[2]) } else { "https://en.cf-vanguard.com".into() }
}

/// download the picture next to the scraped data; image becomes a file: path
fn cache_image(d: &mut CardDef) {
    let Some(url) = d.image.clone() else { return };
    if !url.starts_with("http") {
        return;
    }
    let ext = if url.to_lowercase().contains(".jpg") || url.to_lowercase().contains(".jpeg") { "jpg" } else { "png" };
    let path = storage::image_dir().join(format!("{}.{ext}", storage::safe_name(&d.id)));
    if !path.exists() {
        if let Ok(bytes) = get_bytes(&url) {
            let _ = std::fs::write(&path, bytes);
        }
    }
    if path.exists() {
        d.image = Some(format!("file:{}", path.display()));
    }
}

pub struct Request {
    pub cardnos: Vec<String>,
    pub search_urls: Vec<String>,
    pub detail_url: String,
    pub delay: f32,
}

pub fn start(req: Request) -> Job {
    let (tx, rx) = channel();
    std::thread::spawn(move || run(req, tx));
    Job { rx }
}

fn run(req: Request, tx: Sender<Msg>) {
    let a = agent();
    let mut nos = req.cardnos.clone();
    for url in &req.search_urls {
        for page in 1..=60 {
            let u = if page == 1 { url.clone() } else { format!("{url}{}page={page}", if url.contains('?') { "&" } else { "?" }) };
            let _ = tx.send(Msg::Status(format!("Reading card list page {page}…")));
            match get_text(&a, &u) {
                Ok(html) => {
                    let found = find_cardnos(&html);
                    let before = nos.len();
                    for n in found {
                        if !nos.contains(&n) {
                            nos.push(n);
                        }
                    }
                    if nos.len() == before {
                        break;
                    }
                }
                Err(e) => {
                    let _ = tx.send(Msg::Failed(u, e.to_string()));
                    break;
                }
            }
            std::thread::sleep(Duration::from_secs_f32(req.delay));
        }
    }
    let base = site_base(&req.detail_url);
    let mut ok = 0;
    for (i, no) in nos.iter().enumerate() {
        let _ = tx.send(Msg::Status(format!("[{}/{}] {no}", i + 1, nos.len())));
        let url = req.detail_url.replace("{}", &url_encode(no));
        match get_text(&a, &url).map(|h| parse_detail(&h, no, &base)) {
            Ok(Some(mut d)) => {
                cache_image(&mut d);
                ok += 1;
                let _ = tx.send(Msg::Card(d));
            }
            Ok(None) => {
                let _ = tx.send(Msg::Failed(no.clone(), "no card found on the page".into()));
            }
            Err(e) => {
                let _ = tx.send(Msg::Failed(no.clone(), e.to_string()));
            }
        }
        std::thread::sleep(Duration::from_secs_f32(req.delay));
    }
    let _ = tx.send(Msg::Done(ok));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_detail_page() {
        let html = r#"<html><body><div class="cardlist_detail"><div class="image"><img src="/wordpress/wp-content/images/cardlist/dbt01/dbt01_001.png"></div>
        <div class="data"><div class="name">Chakrabarthi Divine Dragon, Nirvana</div><div class="type">Normal Unit</div>
        <div class="nation">Dragon Empire</div><div class="race">Flame Dragon</div><div class="grade">Grade 3</div>
        <div class="power">Power 13000</div><div class="critical">Critical 1</div><div class="shield">Shield -</div>
        <div class="skill">Twin Drive</div><div class="gift">Imaginary Gift:Force</div>
        <div class="effect">[AUTO](VC):When this unit attacks, this unit gets [Power]+10000 until end of that battle.</div></div></div></body></html>"#;
        let d = parse_detail(html, "D-BT01/001EN", "https://en.cf-vanguard.com").unwrap();
        assert_eq!(d.name, "Chakrabarthi Divine Dragon, Nirvana");
        assert_eq!(d.grade, Some(3));
        assert_eq!(d.power, Some(13000));
        assert_eq!(d.critical, Some(1));
        assert_eq!(d.shield, None);
        assert_eq!(d.skill.as_deref(), Some("twin"));
        assert_eq!(d.gift.as_deref(), Some("force"));
        assert_eq!(d.nation.as_deref(), Some("Dragon Empire"));
        assert_eq!(d.image.as_deref(), Some("https://en.cf-vanguard.com/wordpress/wp-content/images/cardlist/dbt01/dbt01_001.png"));
    }

    #[test]
    fn reads_plain_text_fallback() {
        let html = "<html><body><h1>Trickstar</h1><p>Grade 0</p><p>Power 5000</p><p>Shield 15000</p><p>Critical Trigger</p></body></html>";
        let d = parse_detail(html, "X/1", "https://x").unwrap();
        assert_eq!(d.name, "Trickstar");
        assert_eq!(d.power, Some(5000));
        assert_eq!(d.shield, Some(15000));
        assert_eq!(d.trigger.as_deref(), Some("crit"));
    }

    #[test]
    fn unreachable_site_reports_failure() {
        let job = start(Request { cardnos: vec!["D-BT01/001EN".into()], search_urls: vec![], detail_url: "http://127.0.0.1:9/?cardno={}".into(), delay: 0.0 });
        let mut failed = false;
        loop {
            match job.rx.recv_timeout(Duration::from_secs(40)).unwrap() {
                Msg::Failed(no, _) => failed = no == "D-BT01/001EN",
                Msg::Done(n) => {
                    assert_eq!(n, 0);
                    break;
                }
                _ => {}
            }
        }
        assert!(failed);
    }

    #[test]
    #[ignore = "needs internet"]
    fn downloads_over_https() {
        let b = get_bytes("https://raw.githubusercontent.com/deenodadon/VG/claude/optimistic-cerf-6rrf7z/assets/cards/back.png").unwrap();
        assert!(b.starts_with(b"\x89PNG"));
    }

    #[test]
    fn finds_card_numbers() {
        let v = find_cardnos("4 D-BT01/001EN\n<a href=\"?cardno=D-BT01%2F002EN\">x</a>, V-EB01/003EN");
        assert_eq!(v, vec!["D-BT01/002EN", "D-BT01/001EN", "V-EB01/003EN"]);
    }
}
