//! The deck builder's filter bar: nation or clan, grade, series and a range of sets.

use crate::cards::index::{fold, CardKey};
use crate::cards::sets::{self, SetInfo};
use crate::cards::{CardDb, CardDef, CardType, Series};
use crate::engine::decks::DeckList;
use egui::{Color32, Rect, RichText, Sense, Stroke, Ui, Vec2};
use std::collections::{BTreeSet, HashMap};
use std::sync::mpsc::Receiver;

/// Nations and the clans that belong to them, in the columns of the nation box. The clans
/// moved to other nations with the D series, so the old and the new name stand together.
const GROUPS: [&[(&[&str], &[&str])]; 6] = [
    &[
        (&["Dragon Empire"], &["Kagero", "Nubatama", "Tachikaze", "Murakumo", "Narukami"]),
        (&["Lyrical Monasterio"], &["Bermuda Triangle"]),
    ],
    &[(&["Keter Sanctuary", "United Sanctuary"], &["Royal Paladin", "Oracle Think Tank", "Angel Feather", "Shadow Paladin", "Gold Paladin", "Genesis"])],
    &[
        (&["Dark States", "Dark Zone"], &["Spike Brothers", "Dark Irregulars", "Pale Moon", "Gear Chronicle"]),
        (&["Animation", "Game", "Live Action", "The Mask Collection"], &[]),
    ],
    &[
        (&["Brandt Gate", "Star Gate"], &["Nova Grappler", "Dimension Police", "Link Joker"]),
        (&["Cray Elemental", "Etranger", OTHERS], &[]),
    ],
    &[(&["Stoicheia", "Zoo", "Magallanica"], &["Megacolony", "Great Nature", "Neo Nectar", "Granblue", "Aqua Force"])],
    &[(
        &[
            "BanG Dream!", "CoroCoro", "Inazuma Eleven", "Monster Strike", "Persona Series", "Record of Ragnarok", "SHAMAN KING", "Super Sentai",
            "Touken Ranbu", "VSPO!", "When They Cry",
        ],
        &[],
    )],
];

/// Cards without a nation or clan, or with one that is in no column.
const OTHERS: &str = "All others";

/// The nation a clan had before the D series, for cards that only say their clan.
const OLD_NATION: [(&str, &[&str]); 6] = [
    ("United Sanctuary", &["Royal Paladin", "Oracle Think Tank", "Angel Feather", "Shadow Paladin", "Gold Paladin", "Genesis"]),
    ("Dragon Empire", &["Kagero", "Nubatama", "Tachikaze", "Murakumo", "Narukami"]),
    ("Star Gate", &["Nova Grappler", "Dimension Police", "Link Joker"]),
    ("Dark Zone", &["Spike Brothers", "Dark Irregulars", "Pale Moon", "Gear Chronicle"]),
    ("Magallanica", &["Granblue", "Bermuda Triangle", "Aqua Force"]),
    ("Zoo", &["Megacolony", "Great Nature", "Neo Nectar"]),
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
    /// a nation or a clan
    pub group: Option<String>,
    /// TOP_GRADE stands for that grade and above
    pub grade: Option<i32>,
    pub series: Option<Series>,
    pub kind: SetKind,
    pub from: String,
    pub to: String,
    /// sets of the card index
    pub index_codes: Vec<String>,
    sets: Vec<SetInfo>,
    news: Option<Receiver<Vec<SetInfo>>>,
    asked: bool,
}

/// Everything a card counts as: "Dragon Empire / Stoicheia" is two nations, and a card that
/// only says its clan belongs to the nation the clan had. (The official site lists those
/// under every nation.)
fn places(nation: &str, clan: &str) -> Vec<String> {
    let split = |s: &str| s.split(['/', ',']).map(fold).filter(|p| !p.is_empty() && p != "-").collect::<Vec<_>>();
    let (mut all, clans) = (split(nation), split(clan));
    if all.is_empty() {
        all.extend(OLD_NATION.iter().filter(|(_, own)| own.iter().any(|x| clans.contains(&fold(x)))).map(|(n, _)| fold(n)));
    }
    all.extend(clans);
    all
}

fn belongs(nation: &str, clan: &str, group: &str) -> bool {
    static LISTED: std::sync::LazyLock<BTreeSet<String>> =
        std::sync::LazyLock::new(|| GROUPS.iter().flat_map(|c| c.iter()).flat_map(|(n, c)| n.iter().chain(*c)).map(|g| fold(g)).collect());
    let places = places(nation, clan);
    if group == OTHERS { return !places.iter().any(|p| LISTED.contains(p)); }
    places.contains(&fold(group))
}

fn grade_fits(grade: i32, wanted: i32) -> bool {
    if wanted >= TOP_GRADE { grade >= TOP_GRADE } else { grade == wanted }
}

impl DeckFilter {
    pub fn is_empty(&self) -> bool {
        self.group.is_none() && self.grade.is_none() && self.series.is_none() && self.kind == SetKind::Any
    }

    pub fn clear(&mut self) {
        self.group = None;
        self.grade = None;
        self.series = None;
        self.kind = SetKind::Any;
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

    fn codes<'a>(&'a self, db: &'a CardDb) -> impl Iterator<Item = &'a str> {
        saved_codes(db).chain(self.index_codes.iter().map(String::as_str))
    }

    /// The sets to choose from for the chosen kind, in order.
    pub fn choices(&self, db: &CardDb) -> Vec<SetInfo> {
        let mut out: Vec<SetInfo> = match &self.kind {
            SetKind::Any => return Vec::new(),
            SetKind::Boosters => self.sets.iter().filter(|s| s.booster).cloned().collect(),
            SetKind::Family(f) => {
                let mut v: Vec<SetInfo> = self.sets.iter().filter(|s| sets::split_code(&s.code).0 == f).cloned().collect();
                // sets I have cards of that the list does not know
                for code in self.codes(db) {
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

    pub fn fits(&self, id: &str, nation: &str, clan: &str, grade: i32, series: Option<Series>, codes: Option<&BTreeSet<String>>) -> bool {
        self.group.as_ref().is_none_or(|g| belongs(nation, clan, g))
            && self.grade.is_none_or(|w| grade_fits(grade, w))
            && self.series.is_none_or(|w| series == Some(w))
            && codes.is_none_or(|r| sets::code_of(id).is_some_and(|x| r.contains(x)))
    }

    pub fn bar(&mut self, ui: &mut Ui, db: &CardDb) {
        self.keep_sets_fresh();
        // as high as the boxes, or each one sits lower than the last
        ui.spacing_mut().interact_size.y = BAR_H;
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Filters:").strong().color(crate::ui::theme::CYAN_SOFT));

            let shown = self.group.clone().unwrap_or("All nations and clans".into());
            egui::ComboBox::from_id_salt("f_group").width(190.0).height(520.0).selected_text(shown).show_ui(ui, |ui| self.group_box(ui));

            let grade_name = |g: i32| if g >= TOP_GRADE { format!("Grade {}+", g) } else { format!("Grade {}", g) };
            egui::ComboBox::from_id_salt("f_grade").width(88.0).selected_text(self.grade.map(grade_name).unwrap_or("All grades".into())).show_ui(ui, |ui| {
                ui.selectable_value(&mut self.grade, None, "All grades");
                for g in 0..=TOP_GRADE { ui.selectable_value(&mut self.grade, Some(g), grade_name(g)); }
            });

            egui::ComboBox::from_id_salt("f_series").width(88.0).selected_text(self.series.map_or("All series", Series::label)).show_ui(ui, |ui| {
                ui.selectable_value(&mut self.series, None, "All series");
                for (s, hint) in [(Series::Og, "Before the V series, the G era included"), (Series::V, "With a V at the bottom left"), (Series::D, "With a D at the bottom left; the only ones for Standard")] {
                    ui.selectable_value(&mut self.series, Some(s), s.label()).on_hover_text(hint);
                }
            });

            self.set_range(ui, db);

            if !self.is_empty() && ui.button("Clear filters").clicked() {
                self.clear();
            }
        });
    }

    /// Every nation with its clans under it.
    fn group_box(&mut self, ui: &mut Ui) {
        ui.selectable_value(&mut self.group, None, "All nations and clans");
        ui.separator();
        ui.horizontal_top(|ui| {
            for column in GROUPS {
                ui.vertical(|ui| {
                    ui.set_width(136.0);
                    for (nations, clans) in column {
                        for n in *nations {
                            ui.selectable_value(&mut self.group, Some(n.to_string()), RichText::new(*n).strong().color(Color32::from_rgb(255, 215, 100)));
                        }
                        for c in *clans {
                            ui.horizontal(|ui| {
                                ui.add_space(10.0);
                                ui.selectable_value(&mut self.group, Some(c.to_string()), *c);
                            });
                        }
                        ui.add_space(8.0);
                    }
                });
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
        let mut f: Vec<String> = self.sets.iter().map(|s| s.code.as_str()).chain(self.codes(db)).map(|c| sets::split_code(c).0.to_string()).filter(|f| !f.is_empty()).collect();
        f.sort_by_key(|f| {
            let known = f.split_once('-').map(|(s, _)| s);
            let series = ["DZ", "D", "V", "G"].iter().position(|s| known == Some(s)).unwrap_or(4);
            let kind = f.rsplit('-').next().unwrap_or(f);
            // promos of tournaments ("BCS2024") go last
            let label = sets::family_label(f);
            let named = label.len() > f.len() && !label.ends_with("Event Promos");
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

// ------------------------------------------------------------------ counting

/// How many copies of every card are in the deck, and of every printing.
#[derive(Default)]
pub struct Copies {
    cards: HashMap<CardKey, usize>,
    printings: HashMap<String, usize>,
}

impl Copies {
    pub fn add(&mut self, id: &str, card: CardKey, n: usize) {
        *self.cards.entry(card).or_insert(0) += n;
        *self.printings.entry(id.into()).or_insert(0) += n;
    }

    /// Of the card in any of its printings.
    pub fn of_card(&self, card: &CardKey) -> usize {
        self.cards.get(card).copied().unwrap_or(0)
    }

    pub fn of_printing(&self, id: &str) -> usize {
        self.printings.get(id).copied().unwrap_or(0)
    }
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

    p.rect_filled(rect, 3.0, Color32::from_rgb(5, 20, 30));
    p.rect_filled(cell(0, 0).union(cell(0, 6)), 0.0, Color32::from_rgb(12, 52, 68));
    p.rect_filled(cell(1, 6).union(cell(rows.len(), 6)), 0.0, Color32::from_rgb(10, 36, 48));

    write(0, 0, "Grade", 14.5, Color32::WHITE);
    write(0, 6, "All", 14.5, Color32::WHITE);
    for (g, color) in GRADE_COLORS.into_iter().enumerate() {
        write(0, g + 1, if g == 4 { "4+".to_string() } else { g.to_string() }.as_str(), 16.5, color);
    }
    for (r, (name, ids)) in rows.iter().enumerate() {
        write(r + 1, 0, name, 14.5, Color32::from_rgb(198, 224, 236));
        let counts = by_grade(ids, db);
        let peak = counts.into_iter().max().unwrap_or(1).max(1) as f32;
        for (g, n) in counts.into_iter().enumerate() {
            if n > 0 {
                let c = cell(r + 1, g + 1);
                let frac = (n as f32 / peak).clamp(0.15, 1.0);
                let bh = (c.height() - 4.0) * frac;
                let bar = Rect::from_min_max(egui::pos2(c.left() + 2.0, c.bottom() - 2.0 - bh), egui::pos2(c.right() - 2.0, c.bottom() - 2.0));
                p.rect_filled(bar, 1.5, crate::ui::theme::a(GRADE_COLORS[g], 55));
            }
            write(r + 1, g + 1, &n.to_string(), 16.5, if n == 0 { Color32::from_rgb(76, 100, 114) } else { Color32::WHITE });
        }
        write(r + 1, 6, &ids.len().to_string(), 16.5, Color32::from_rgb(255, 218, 92));
    }

    for r in 1..=rows.len() {
        p.hline(rect.x_range(), rect.top() + ROW_H * r as f32, if r == 1 { edge } else { line });
    }
    for col in 1..=6 {
        // the names and the totals stand apart from the grades
        p.vline(left(col), rect.y_range(), if col == 1 || col == 6 { edge } else { line });
    }
    p.rect_stroke(rect, 3.0, edge, egui::StrokeKind::Inside);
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
            card("BCS2030/VGS01", "Prize", "Dark States", "", 0),
            card("VCIO-877", "Blaster Dark", "", "Shadow Paladin", 2),
            card("WIKI-X", "Overlord", "Dragon Empire", "Kagerō", 3),
        ] {
            db.cards.insert(c.id.clone(), c);
        }
        db
    }

    fn found(f: &DeckFilter, db: &CardDb) -> Vec<String> {
        let codes = f.range_codes(db);
        db.cards.values().filter(|c| f.fits(&c.id, &c.nation, &c.clan, c.grade, c.series, codes.as_ref())).map(|c| c.name.clone()).collect()
    }

    #[test]
    fn nation_clan_and_grade() {
        let db = db();
        let mut f = DeckFilter::with_sets(sets::load());
        assert_eq!(found(&f, &db).len(), 8);
        let mut only = |g: &str| {
            f.group = Some(g.into());
            found(&f, &db)
        };
        assert_eq!(only("Stoicheia"), ["Both"], "either nation of a card with two");
        assert_eq!(only("United Sanctuary"), ["Old King", "Blaster Dark"], "a card saved with its clan only");
        assert_eq!(only("Kagero"), ["Overlord"]);
        assert_eq!(only("Royal Paladin"), ["Old King", "Knight"], "a clan in both of its nations");
        assert_eq!(only(OTHERS), ["Tree"]);
        assert_eq!(only("Keter Sanctuary"), ["Knight"]);
        f.group = Some("Royal Paladin".into());
        f.grade = Some(2);
        assert_eq!(found(&f, &db), ["Knight"]);
        f.group = None;
        f.grade = Some(TOP_GRADE);
        assert_eq!(found(&f, &db), ["Tree"]);
        f.clear();
        f.series = Some(Series::Og);
        assert_eq!(found(&f, &db), ["Old King", "Old Beast"]);
        f.series = Some(Series::D);
        assert_eq!(found(&f, &db), ["Prize", "Knight", "Both", "Tree"]);
        assert!(!f.is_empty());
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

    /// What a player reported: a promo without a nation came up for every nation, and a
    /// long range of sets stopped after 26 cards.
    #[test]
    fn every_official_card_is_found() {
        let ix = crate::cards::index::shipped_index();
        let none = CardDb { cards: Default::default() };
        let mut f = DeckFilter::with_sets(sets::load());
        let ids = |f: &DeckFilter| {
            let codes = f.range_codes(&none);
            ix.cards.iter().filter(|c| { let r = &c.record; f.fits(&r.id, &r.nation, &r.clan, r.grade, c.series, codes.as_ref()) }).map(|c| c.record.id.clone()).collect::<BTreeSet<_>>()
        };
        let all = ids(&f).len();
        f.group = Some("Keter Sanctuary".into());
        assert!(!ids(&f).contains("BRO2021/VGV01EN"), "Chronojet Dragon");
        f.group = Some("Gear Chronicle".into());
        assert!(ids(&f).contains("BRO2021/VGV01EN"));
        f.group = Some("Monster Strike".into());
        assert!(ids(&f).len() > 150, "cards that only the other sites have");
        f.group = Some("Royal Paladin".into());
        f.grade = Some(3);
        f.kind = SetKind::Boosters;
        (f.from, f.to) = ("BT01".into(), "G-BT06".into());
        assert_eq!(ids(&f).len(), 47, "30 different cards in 39 sets");
        assert!(ids(&f).contains("BT01/001EN") && ids(&f).iter().any(|i| i.starts_with("G-BT06/")));
        // nor of the series box
        f.clear();
        let mut by_series = 0;
        for s in [Series::Og, Series::V, Series::D] {
            f.series = Some(s);
            by_series += ids(&f).len();
        }
        assert_eq!(by_series, all);
        // no card is out of reach of the nation box
        f.clear();
        let mut reached = BTreeSet::new();
        for (nations, clans) in GROUPS.iter().flat_map(|c| c.iter()) {
            for g in nations.iter().chain(*clans) {
                f.group = Some(g.to_string());
                let found = ids(&f);
                assert!(!found.is_empty(), "nothing for {}", g);
                reached.extend(found);
            }
        }
        assert_eq!(reached.len(), all);
    }

    #[test]
    fn counts_by_grade() {
        let db = db();
        let ids = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let deck = DeckList {
            name: "x".into(),
            format: crate::cards::Format::Standard,
            ride: ids(&["D-BT05/005EN"]),
            main: ids(&["D-BT05/005EN", "VCIO-877", "BT01/001EN", "DZ-SS15/001EN", "BCS2030/VGS01"]),
            g: Vec::new(),
            starter: None,
        };
        assert_eq!(by_grade(&deck.main, &db), [1, 0, 2, 1, 1]);
        assert_eq!(by_grade(&deck.ride, &db), [0, 0, 1, 0, 0]);
    }

    /// What a player reported: with one Daidragon in the deck, all six of them were marked
    /// as four copies. They are three cards, each printed twice.
    #[test]
    fn counts_every_version_for_itself() {
        let ix = crate::cards::index::shipped_index();
        let key = |id: &str| ix.card_key(id, "", None);
        let mut have = Copies::default();
        have.add("TD12/005EN", key("TD12/005EN"), 3);
        have.add("V-EB02/005EN", key("V-EB02/005EN"), 1);
        let count = |id: &str| (have.of_printing(id), have.of_card(&key(id)));
        assert_eq!(count("TD12/005EN"), (3, 3));
        assert_eq!(count("BT08/010EN"), (0, 3), "the same card in another set");
        assert_eq!(count("V-EB02/005EN"), (1, 1));
        assert_eq!(count("D-VS03/046EN"), (0, 1));
        assert_eq!(count("DZ-BT03/069EN"), (0, 0), "the D series card is not in the deck");
        assert_eq!(count("DZ-BT03/FR24EN"), (0, 0));
    }
}
