//! The deck builder's filter bar: nation, clan, grade and a range of sets. It narrows
//! both the saved cards and the online search.

use crate::cards::sets::{self, SetInfo};
use crate::cards::{CardDb, CardDef, CardType};
use crate::engine::decks::DeckList;
use crate::scraper::online::OnlineQuery;
use egui::{Color32, Rect, RichText, Sense, Stroke, Ui, Vec2};
use std::collections::{BTreeSet, HashMap};
use std::sync::mpsc::Receiver;

const NATIONS: [&str; 18] = [
    "Dragon Empire", "Dark States", "Brandt Gate", "Keter Sanctuary", "Stoicheia", "Lyrical Monasterio",
    "United Sanctuary", "Star Gate", "Dark Zone", "Magallanica", "Zoo", "Cray Elemental",
    "Touken Ranbu", "Record of Ragnarok", "SHAMAN KING", "BanG Dream!", "CoroCoro", "Persona Series",
];

/// The clans, under the nation they belonged to before the D series.
const CLANS: [(&str, &[&str]); 7] = [
    ("United Sanctuary", &["Royal Paladin", "Oracle Think Tank", "Angel Feather", "Shadow Paladin", "Gold Paladin", "Genesis"]),
    ("Dragon Empire", &["Kagero", "Nubatama", "Tachikaze", "Murakumo", "Narukami"]),
    ("Star Gate", &["Nova Grappler", "Dimension Police", "Link Joker"]),
    ("Dark Zone", &["Spike Brothers", "Dark Irregulars", "Pale Moon", "Gear Chronicle"]),
    ("Magallanica", &["Granblue", "Bermuda Triangle", "Aqua Force"]),
    ("Zoo", &["Megacolony", "Great Nature", "Neo Nectar"]),
    ("", &["Cray Elemental", "Etranger", "Touken Ranbu", "BanG Dream!"]),
];

pub const TOP_GRADE: i32 = 5;
/// Height of a line of boxes and buttons.
pub const BAR_H: f32 = 26.0;

/// Which kind of sets the range runs over.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum SetKind {
    #[default]
    Any,
    /// every booster pack, oldest first
    Boosters,
    /// the sets with this code: "DZ-BT"
    Family(String),
}

#[derive(Default)]
pub struct DeckFilter {
    pub nation: Option<String>,
    pub clan: Option<String>,
    /// TOP_GRADE stands for that grade and above
    pub grade: Option<i32>,
    pub kind: SetKind,
    pub from: String,
    pub to: String,
    sets: Vec<SetInfo>,
    news: Option<Receiver<Vec<SetInfo>>>,
    asked: bool,
}

/// Same letters whatever the site: the wiki writes "Kagerō".
fn fold(s: &str) -> String {
    s.trim()
        .to_lowercase()
        .chars()
        .map(|c| match c {
            'ō' | 'ô' | 'ö' => 'o',
            'ū' | 'û' | 'ü' => 'u',
            'é' | 'è' => 'e',
            c => c,
        })
        .collect()
}

/// A card can have two nations: "Dragon Empire / Stoicheia".
fn one_of(field: &str, wanted: &str) -> bool {
    let w = fold(wanted);
    field.split(['/', ',']).any(|p| fold(p) == w)
}

fn nation_of_clan(clan: &str) -> Option<&'static str> {
    CLANS.iter().find(|(n, c)| !n.is_empty() && c.iter().any(|x| one_of(clan, x))).map(|(n, _)| *n)
}

fn grade_fits(grade: i32, wanted: i32) -> bool {
    if wanted >= TOP_GRADE { grade >= TOP_GRADE } else { grade == wanted }
}

impl DeckFilter {
    pub fn is_empty(&self) -> bool {
        self.nation.is_none() && self.clan.is_none() && self.grade.is_none() && self.kind == SetKind::Any
    }

    pub fn clear(&mut self) {
        self.nation = None;
        self.clan = None;
        self.grade = None;
        self.kind = SetKind::Any;
    }

    /// The nation, clan and grade a search asked for.
    pub fn of(q: &OnlineQuery) -> Self {
        DeckFilter {
            nation: Some(q.nation.clone()).filter(|s| !s.is_empty()),
            clan: Some(q.clan.clone()).filter(|s| !s.is_empty()),
            grade: q.grades.first().copied(),
            ..Default::default()
        }
    }

    #[cfg(test)]
    fn with_sets(sets: Vec<SetInfo>) -> Self {
        DeckFilter { sets, ..Default::default() }
    }

    /// Load the list of sets, and look once for new ones on the official site.
    fn keep_sets_fresh(&mut self) {
        if !self.asked {
            self.asked = true;
            self.sets = sets::load();
            self.news = Some(crate::scraper::online::fetch_sets());
        }
        if let Some(new) = self.news.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.sets = sets::merge(std::mem::take(&mut self.sets), new);
            self.news = None;
        }
    }

    /// The sets to choose from for the chosen kind, in order.
    pub fn choices(&self, db: &CardDb) -> Vec<SetInfo> {
        let mut out: Vec<SetInfo> = match &self.kind {
            SetKind::Any => return Vec::new(),
            SetKind::Boosters => self.sets.iter().filter(|s| s.booster).cloned().collect(),
            SetKind::Family(f) => {
                let mut v: Vec<SetInfo> = self.sets.iter().filter(|s| sets::split_code(&s.code).0 == f).cloned().collect();
                // sets I have cards of that the list does not know
                for code in saved_codes(db) {
                    if sets::split_code(code).0 == f && !v.iter().any(|s| s.code == code) {
                        v.push(SetInfo { code: code.into(), name: String::new(), site_id: String::new(), date: String::new(), booster: false });
                    }
                }
                v
            }
        };
        if self.kind == SetKind::Boosters {
            // the site has some of the first sets out of order (BT01 after BT02), so a
            // set counts as no later than the ones numbered after it
            let when = |s: &SetInfo| {
                let (fam, n) = sets::split_code(&s.code);
                out.iter().filter(|o| { let (f, m) = sets::split_code(&o.code); f == fam && m >= n }).map(|o| o.date.clone()).min().unwrap_or_default()
            };
            let mut dated: Vec<(String, SetInfo)> = out.iter().map(|s| (when(s), s.clone())).collect();
            dated.sort_by(|a, b| (&a.0, &a.1.code).cmp(&(&b.0, &b.1.code)));
            out = dated.into_iter().map(|(_, s)| s).collect();
        } else {
            out.sort_by_key(|s| sets::split_code(&s.code).1);
        }
        out
    }

    /// The sets inside the chosen range; None if any set will do.
    pub fn range(&self, db: &CardDb) -> Option<Vec<SetInfo>> {
        if self.kind == SetKind::Any { return None; }
        let all = self.choices(db);
        let at = |code: &str| all.iter().position(|s| s.code == code);
        let a = at(&self.from).unwrap_or(0);
        let b = at(&self.to).unwrap_or(all.len().saturating_sub(1));
        Some(all.into_iter().skip(a.min(b)).take(a.abs_diff(b) + 1).collect())
    }

    /// `range` as set codes, to test many cards.
    pub fn range_codes(&self, db: &CardDb) -> Option<BTreeSet<String>> {
        self.range(db).map(|v| v.into_iter().map(|s| s.code).collect())
    }

    pub fn fits(&self, c: &CardDef, codes: Option<&BTreeSet<String>>) -> bool {
        self.fits_parts(&c.nation, &c.clan, c.grade) && codes.is_none_or(|r| sets::code_of(&c.id).is_some_and(|x| r.contains(x)))
    }

    pub fn fits_parts(&self, nation: &str, clan: &str, grade: i32) -> bool {
        if let Some(n) = &self.nation {
            // some sites give only the clan of an older card
            let known = !matches!(nation.trim(), "" | "-");
            let ok = if known { one_of(nation, n) } else { nation_of_clan(clan).is_some_and(|x| x == n) };
            if !ok { return false; }
        }
        if self.clan.as_ref().is_some_and(|w| !one_of(clan, w)) { return false; }
        self.grade.is_none_or(|w| grade_fits(grade, w))
    }

    pub fn online_query(&self, name: &str, db: &CardDb) -> OnlineQuery {
        OnlineQuery {
            name: name.trim().to_string(),
            nation: self.nation.clone().unwrap_or_default(),
            clan: self.clan.clone().unwrap_or_default(),
            grades: match self.grade {
                None => Vec::new(),
                Some(g) if g >= TOP_GRADE => (TOP_GRADE..=13).collect(),
                Some(g) => vec![g],
            },
            sets: self.range(db),
        }
    }

    pub fn bar(&mut self, ui: &mut Ui, db: &CardDb) {
        self.keep_sets_fresh();
        // as high as the boxes, or each one sits lower than the last
        ui.spacing_mut().interact_size.y = BAR_H;
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Filters:").strong().color(crate::ui::theme::CYAN_SOFT));

            let mut nations: Vec<String> = NATIONS.iter().map(|s| s.to_string()).collect();
            let mut clans: Vec<String> = CLANS.iter().filter(|(n, _)| self.nation.as_deref().is_none_or(|x| x == *n)).flat_map(|(_, c)| c.iter().map(|s| s.to_string())).collect();
            if clans.is_empty() {
                clans = CLANS.iter().flat_map(|(_, c)| c.iter().map(|s| s.to_string())).collect();
            }
            for c in db.cards.values().filter(|c| c.imported) {
                for n in c.nation.split('/').map(str::trim).filter(|n| n.len() > 1) {
                    if !nations.iter().any(|x| fold(x) == fold(n)) { nations.push(n.to_string()); }
                }
            }
            pick(ui, "f_nation", 140.0, "All nations", &mut self.nation, &nations);
            if self.clan.as_ref().is_some_and(|c| self.nation.is_some() && !clans.contains(c)) {
                self.clan = None;
            }
            pick(ui, "f_clan", 130.0, "All clans", &mut self.clan, &clans);

            let grade_name = |g: i32| if g >= TOP_GRADE { format!("Grade {}+", g) } else { format!("Grade {}", g) };
            egui::ComboBox::from_id_salt("f_grade").width(88.0).selected_text(self.grade.map(grade_name).unwrap_or("All grades".into())).show_ui(ui, |ui| {
                ui.selectable_value(&mut self.grade, None, "All grades");
                for g in 0..=TOP_GRADE { ui.selectable_value(&mut self.grade, Some(g), grade_name(g)); }
            });

            self.set_range(ui, db);

            if !self.is_empty() && ui.button("Clear filters").clicked() {
                self.clear();
            }
        });
    }

    fn set_range(&mut self, ui: &mut Ui, db: &CardDb) {
        let kind_name = |k: &SetKind| match k {
            SetKind::Any => "All sets".to_string(),
            SetKind::Boosters => "All Booster Packs".to_string(),
            SetKind::Family(f) => sets::family_label(f),
        };
        let before = self.kind.clone();
        egui::ComboBox::from_id_salt("f_kind").width(165.0).height(420.0).selected_text(kind_name(&self.kind)).show_ui(ui, |ui| {
            ui.selectable_value(&mut self.kind, SetKind::Any, "All sets");
            ui.selectable_value(&mut self.kind, SetKind::Boosters, "All Booster Packs");
            for f in self.families(db) {
                let k = SetKind::Family(f);
                let label = kind_name(&k);
                ui.selectable_value(&mut self.kind, k, label);
            }
        });
        if self.kind == SetKind::Any { return; }
        let all = self.choices(db);
        if self.kind != before || !all.iter().any(|s| s.code == self.from) || !all.iter().any(|s| s.code == self.to) {
            self.from = all.first().map(|s| s.code.clone()).unwrap_or_default();
            self.to = all.last().map(|s| s.code.clone()).unwrap_or_default();
        }
        if all.len() < 2 { return; }
        let old = (self.from.clone(), self.to.clone());
        for (id, word, value) in [("f_from", "from", &mut self.from), ("f_to", "to", &mut self.to)] {
            ui.label(word);
            egui::ComboBox::from_id_salt(id).width(92.0).height(420.0).selected_text(value.as_str()).show_ui(ui, |ui| {
                ui.set_min_width(300.0);
                for s in &all {
                    let name: String = s.name.chars().take(44).collect();
                    ui.selectable_value(value, s.code.clone(), format!("{}  {}", s.code, name));
                }
            });
        }
        // the end I just moved takes the other one along
        let at = |code: &str| all.iter().position(|s| s.code == code).unwrap_or(0);
        if at(&self.from) > at(&self.to) {
            if self.from != old.0 { self.to = self.from.clone(); } else { self.from = self.to.clone(); }
        }
    }

    /// Kinds of sets, the newest series first and its booster packs on top.
    fn families(&self, db: &CardDb) -> Vec<String> {
        let mut f: Vec<String> = self.sets.iter().map(|s| s.code.as_str()).chain(saved_codes(db)).map(|c| sets::split_code(c).0.to_string()).filter(|f| !f.is_empty()).collect();
        f.sort_by_key(|f| {
            let known = f.split_once('-').map(|(s, _)| s);
            let series = ["DZ", "D", "V", "G"].iter().position(|s| known == Some(s)).unwrap_or(4);
            let kind = f.rsplit('-').next().unwrap_or(f);
            // promos of tournaments ("BCS2024") go last
            let named = sets::family_label(f).len() > f.len();
            let order = ["BT", "EB", "LBT", "TB", "SS", "TD", "PR"].iter().position(|k| *k == kind).unwrap_or(5);
            (series == 4 && !named, series, order, f.clone())
        });
        f.dedup();
        f
    }
}

fn saved_codes(db: &CardDb) -> impl Iterator<Item = &str> {
    let mut last = "";
    // the cards are in order of their number, so equal codes follow each other
    db.cards.values().filter(|c| c.imported).filter_map(|c| sets::code_of(&c.id)).filter(move |c| std::mem::replace(&mut last, c) != *c)
}

fn pick(ui: &mut Ui, id: &str, width: f32, all: &str, value: &mut Option<String>, options: &[String]) {
    egui::ComboBox::from_id_salt(id).width(width).height(420.0).selected_text(value.as_deref().unwrap_or(all)).show_ui(ui, |ui| {
        ui.selectable_value(value, None, all);
        for o in options { ui.selectable_value(value, Some(o.clone()), o); }
    });
}

// ------------------------------------------------------------------ counting

/// How many copies of each card (by name, whatever the printing) are in the deck.
pub fn copies(deck: &DeckList, db: &CardDb) -> HashMap<String, usize> {
    let mut n = HashMap::new();
    for id in deck.main.iter().chain(&deck.ride).chain(&deck.g) {
        if let Some(d) = db.get(id) { *n.entry(d.name.clone()).or_insert(0) += 1; }
    }
    n
}

/// Cards of grade 0, 1, 2, 3, 4 and above.
pub fn by_grade(ids: &[String], db: &CardDb) -> [usize; 5] {
    let mut n = [0; 5];
    for d in ids.iter().filter_map(|id| db.get(id)) { n[d.grade.clamp(0, 4) as usize] += 1; }
    n
}

pub const GRADE_COLORS: [Color32; 5] = [
    Color32::from_rgb(190, 205, 220),
    Color32::from_rgb(110, 225, 140),
    Color32::from_rgb(95, 200, 255),
    Color32::from_rgb(255, 165, 80),
    Color32::from_rgb(235, 120, 255),
];

/// A table: how many cards of each grade the parts of the deck hold. Every number has a
/// box of its own, under its grade.
pub fn grade_table(ui: &mut Ui, deck: &DeckList, db: &CardDb) {
    const NAME_W: f32 = 54.0;
    const ROW_H: f32 = 26.0;
    let rows: Vec<(&str, &Vec<String>)> = [("Main", &deck.main), ("Ride", &deck.ride), ("G", &deck.g)].into_iter().filter(|(n, ids)| *n == "Main" || !ids.is_empty()).collect();
    let width = ui.available_width().min(276.0);
    let cell_w = (width - NAME_W) / 6.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, ROW_H * (rows.len() + 1) as f32), Sense::hover());
    let p = ui.painter();
    let line = Stroke::new(1.0_f32, Color32::from_rgb(45, 105, 125));
    let edge = Stroke::new(1.5_f32, Color32::from_rgb(90, 190, 215));
    let left = |col: usize| if col == 0 { rect.left() } else { rect.left() + NAME_W + cell_w * (col - 1) as f32 };
    let cell = |row: usize, col: usize| Rect::from_min_max(egui::pos2(left(col), rect.top() + ROW_H * row as f32), egui::pos2(left(col + 1), rect.top() + ROW_H * (row + 1) as f32));
    let write = |row: usize, col: usize, text: &str, size: f32, color: Color32| {
        p.text(cell(row, col).center(), egui::Align2::CENTER_CENTER, text, crate::ui::theme::display(size), color);
    };

    p.rect_filled(rect, 0.0, Color32::from_rgb(8, 28, 38));
    p.rect_filled(cell(0, 0).union(cell(0, 6)), 0.0, Color32::from_rgb(14, 62, 78));
    p.rect_filled(cell(1, 6).union(cell(rows.len(), 6)), 0.0, Color32::from_rgb(12, 42, 54));

    write(0, 0, "Grade", 15.0, Color32::WHITE);
    write(0, 6, "All", 15.0, Color32::WHITE);
    for (g, color) in GRADE_COLORS.into_iter().enumerate() {
        write(0, g + 1, if g == 4 { "4+".to_string() } else { g.to_string() }.as_str(), 17.0, color);
    }
    for (r, (name, ids)) in rows.iter().enumerate() {
        write(r + 1, 0, name, 15.0, Color32::from_rgb(200, 220, 230));
        for (g, n) in by_grade(ids, db).into_iter().enumerate() {
            write(r + 1, g + 1, &n.to_string(), 17.0, if n == 0 { Color32::from_rgb(85, 105, 118) } else { Color32::WHITE });
        }
        write(r + 1, 6, &ids.len().to_string(), 17.0, Color32::from_rgb(255, 215, 100));
    }

    for r in 1..=rows.len() {
        p.hline(rect.x_range(), rect.top() + ROW_H * r as f32, if r == 1 { edge } else { line });
    }
    for col in 1..=6 {
        // the names and the totals stand apart from the grades
        p.vline(left(col), rect.y_range(), if col == 1 || col == 6 { edge } else { line });
    }
    p.rect_stroke(rect, 0.0, edge, egui::StrokeKind::Inside);
}

/// How many copies of a card a deck may hold.
pub fn most_copies(c: &CardDef) -> usize {
    if c.card_type == CardType::G { 4 } else { c.rules.max_copies.unwrap_or(4).max(1) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(id: &str, name: &str, nation: &str, clan: &str, grade: i32) -> CardDef {
        let mut c = CardDef::from_record(serde_json::from_value(serde_json::json!({"id": id, "name": name, "nation": nation, "clan": clan, "grade": grade})).unwrap());
        c.imported = true;
        c
    }

    fn db() -> CardDb {
        let mut db = CardDb { cards: Default::default() };
        for c in [
            card("BT01/001EN", "Old King", "United Sanctuary", "Royal Paladin", 3),
            card("BT03/002EN", "Old Beast", "Zoo", "Megacolony", 1),
            card("D-BT05/005EN", "Knight", "Keter Sanctuary", "Royal Paladin", 2),
            card("D-BT07/001EN", "Both", "Dragon Empire / Stoicheia", "", 3),
            card("DZ-SS15/001EN", "Tree", "", "", 10),
            card("BCS2030/001", "Prize", "Dark States", "", 0),
            card("VCIO-877", "Blaster Dark", "", "Shadow Paladin", 2),
            card("WIKI-X", "Overlord", "Dragon Empire", "Kagerō", 3),
        ] {
            db.cards.insert(c.id.clone(), c);
        }
        db
    }

    fn found(f: &DeckFilter, db: &CardDb) -> Vec<String> {
        let codes = f.range_codes(db);
        db.cards.values().filter(|c| f.fits(c, codes.as_ref())).map(|c| c.name.clone()).collect()
    }

    #[test]
    fn nation_clan_and_grade() {
        let db = db();
        let mut f = DeckFilter::with_sets(sets::load());
        assert_eq!(found(&f, &db).len(), 8);
        f.nation = Some("Stoicheia".into());
        assert_eq!(found(&f, &db), ["Both"], "either nation of a card with two");
        f.nation = Some("United Sanctuary".into());
        assert_eq!(found(&f, &db), ["Old King", "Blaster Dark"], "a card saved with its clan only");
        f.nation = None;
        f.clan = Some("Kagero".into());
        assert_eq!(found(&f, &db), ["Overlord"]);
        f.clan = Some("Royal Paladin".into());
        f.grade = Some(2);
        assert_eq!(found(&f, &db), ["Knight"]);
        f.clan = None;
        f.grade = Some(TOP_GRADE);
        assert_eq!(found(&f, &db), ["Tree"]);
        f.clear();
        assert!(f.is_empty());
    }

    #[test]
    fn set_ranges() {
        let db = db();
        let mut f = DeckFilter::with_sets(sets::load());
        f.kind = SetKind::Family("D-BT".into());
        assert_eq!(found(&f, &db), ["Knight", "Both"]);
        (f.from, f.to) = ("D-BT05".into(), "D-BT06".into());
        assert_eq!(found(&f, &db), ["Knight"]);
        (f.from, f.to) = ("D-BT06".into(), "D-BT07".into());
        assert_eq!(found(&f, &db), ["Both"]);
        let q = f.online_query(" blaster ", &db);
        assert_eq!(q.sets.unwrap().iter().map(|s| s.code.as_str()).collect::<Vec<_>>(), ["D-BT06", "D-BT07"]);
        assert_eq!(q.name, "blaster");
        // every booster pack, by date
        f.kind = SetKind::Boosters;
        (f.from, f.to) = ("BT01".into(), "BT17".into());
        assert_eq!(found(&f, &db), ["Old King", "Old Beast"]);
        // a set only my cards know
        f.kind = SetKind::Family("BCS".into());
        assert_eq!(found(&f, &db), ["Prize"]);
        let fam = f.families(&db);
        assert_eq!(fam[0], "DZ-BT");
        assert_eq!(fam.last().unwrap(), "BCS");
        let mut once = fam.clone();
        once.sort();
        once.dedup();
        assert_eq!(once.len(), fam.len(), "each kind once");
    }

    #[test]
    fn counts_by_grade_and_name() {
        let mut db = db();
        let again = card("D-PR/900EN", "Knight", "Keter Sanctuary", "Royal Paladin", 2);
        db.cards.insert(again.id.clone(), again);
        let ids = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let deck = DeckList {
            name: "x".into(),
            format: crate::cards::Format::Standard,
            ride: ids(&["D-BT05/005EN"]),
            main: ids(&["D-BT05/005EN", "D-PR/900EN", "BT01/001EN", "DZ-SS15/001EN", "BCS2030/001"]),
            g: Vec::new(),
        };
        assert_eq!(by_grade(&deck.main, &db), [1, 0, 2, 1, 1]);
        assert_eq!(by_grade(&deck.ride, &db), [0, 0, 1, 0, 0]);
        assert_eq!(copies(&deck, &db)["Knight"], 3, "another printing is the same card");
    }
}
