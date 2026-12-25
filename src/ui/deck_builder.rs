use crate::cards::index::{self, fold, sort_key, CardIndex, CardKey, IndexCard};
use crate::cards::sets::number_or_site;
use crate::cards::{CardDataRecord, CardDb, CardDef, CardType, Format, Series, TriggerType};
use crate::engine::decks::{delete_deck, export_deck_text, load_custom_decks, parse_deck_text, save_deck, validate_deck, DeckList};
use crate::scraper::online::{read_card, start_import, start_search, OnlineEvent};
use crate::scraper::{extract_cardnos_from_text, start_scrape, ScrapeEvent, ScrapeJob};
use crate::ui::card_inspector::{draw_card_inspector_def, drawable};
use crate::ui::deck_filter::{grade_table, most_copies, Copies, DeckFilter, BAR_H, GRADE_COLORS};
use crate::ui::textures::{find_file, TextureCache};
use crate::ui::theme::{series_pill, SERIES_PILL};
use crate::ui::thumbs::{browse_path, Look, Thumbs};
use egui::{Color32, RichText, ScrollArea, Ui, Vec2};
use std::collections::BTreeMap;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Which cards the grid shows.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum View {
    /// every card of the official site, vanguardcard.io and the wiki
    All,
    /// the cards saved on this computer
    Mine,
    /// the cards of the deck being edited (a preset deck shows its built-in cards this way)
    Deck,
}

/// One card of the grid.
#[derive(Clone)]
enum Found {
    /// a saved card
    Saved(String),
    /// a card of the index
    Index(usize),
    /// a card so new that only a search on the other sites found it
    New(usize),
}

const GOLD: Color32 = Color32::from_rgb(255, 215, 100);

/// Where the player goes from the open deck.
#[derive(Clone)]
enum Next {
    Stay,
    New,
    Open(DeckList),
}

/// What the player has to answer before cards or a saved deck are lost.
#[derive(Clone)]
enum Ask {
    /// another saved deck has the name of this one
    Replace(Next),
    /// the open deck has changes that are not saved
    Leave(Next),
    Delete(DeckList),
}

/// The main deck and the G deck take no more cards than this, so that a deck can be changed
/// around while it is built.
const MAIN_MOST: usize = 60;
const G_MOST: usize = 16;

/// The other sites are searched when the typing stops for this long.
const TYPING_PAUSE: Duration = Duration::from_millis(700);

pub struct DeckBuilderState {
    pub current: DeckList,
    pub selected_card_id: Option<String>,
    pub search_query: String,
    pub filter: DeckFilter,
    pub only_triggers: bool,
    pub only_g_units: bool,
    pub status_msg: String,
    pub target_section: usize, // 0 = Main, 1 = Ride, 2 = G, 3 = the starter vanguard
    /// decks with changes that are not saved, which wait while the lobby is in the other format
    aside: Vec<(DeckList, Option<DeckList>)>,
    /// the saved deck that the open one was read from or saved as: it is replaced without asking
    opened: Option<DeckList>,
    ask: Option<Ask>,
    /// the ride deck that a change to Premium put into the main deck
    was_ride: Vec<String>,

    // Scraper panel
    pub scraper_open: bool,
    pub scrape_mode: usize, // 0 = Card numbers, 1 = Search URL
    pub scrape_input: String,
    pub download_images: bool,
    pub scrape_delay_ms: u64,
    pub scrape_rx: Option<Receiver<ScrapeEvent>>,
    pub scrape_log: Vec<String>,
    pub scrape_progress: f32,

    // Import/export modal
    pub text_io_open: bool,
    pub text_io_buf: String,

    pub view: View,
    /// a deck was opened, so the grid shows its cards until something is searched
    deck_opened: bool,

    // every card
    index: Arc<CardIndex>,
    index_rx: Option<Receiver<Arc<CardIndex>>>,
    index_asked: bool,

    // the grid: what it shows, and what was asked for when that was worked out
    found: Vec<Found>,
    found_for: u64,
    /// cards that would fit but have no set number
    no_set: usize,
    last_search: u64,
    /// the search and view the grid was last scrolled for
    last_shown: u64,
    to_top: bool,
    thumbs: Thumbs,

    // cards of the other sites that the index does not have, by name
    new_cards: Vec<IndexCard>,
    sites_asked: std::collections::HashSet<String>,
    typed: (String, Instant),
    sites_rx: Option<Receiver<OnlineEvent>>,
    sites_problem: String,

    /// cards on their way into the library, with the part of the deck each copy goes to
    adding: HashMap<String, Vec<usize>>,
    import_rxs: Vec<(String, Receiver<OnlineEvent>)>,

    /// official cards read because the mouse was on them
    read: HashMap<String, CardDataRecord>,
    read_rx: Option<(String, Receiver<Option<CardDataRecord>>)>,
    read_failed: Option<(String, Instant)>,
    /// the card in the panel on the left, if it is not saved
    preview: Option<(String, bool, bool, CardDef)>,
}

impl DeckBuilderState {
    pub fn new(initial: DeckList) -> Self {
        let mut state = DeckBuilderState {
            current: initial,
            aside: Vec::new(),
            opened: None,
            ask: None,
            selected_card_id: None,
            search_query: String::new(),
            filter: DeckFilter::default(),
            only_triggers: false,
            only_g_units: false,
            status_msg: String::new(),
            target_section: 0,
            was_ride: Vec::new(),
            scraper_open: false,
            scrape_mode: 0,
            scrape_input: "D-BT01/001EN\nD-BT01/002EN".into(),
            download_images: true,
            scrape_delay_ms: 800,
            scrape_rx: None,
            scrape_log: Vec::new(),
            scrape_progress: 0.0,
            text_io_open: false,
            text_io_buf: String::new(),
            view: View::All,
            deck_opened: false,
            index: Default::default(),
            index_rx: None,
            index_asked: false,
            found: Vec::new(),
            found_for: 0,
            no_set: 0,
            last_search: 0,
            last_shown: 0,
            to_top: false,
            thumbs: Thumbs::new(),
            new_cards: Vec::new(),
            sites_asked: Default::default(),
            typed: (String::new(), Instant::now()),
            sites_rx: None,
            sites_problem: String::new(),
            adding: HashMap::new(),
            import_rxs: Vec::new(),
            read: HashMap::new(),
            read_rx: None,
            read_failed: None,
            preview: None,
        };
        if state.current.is_empty() { state.new_deck(); }
        state
    }

    /// Coming from the lobby: the format chosen there counts here too, so a player in Premium
    /// never meets a ride deck. The own deck chosen there is opened, unless the one that is open
    /// has changes that are not saved.
    pub fn enter(&mut self, format: Format, chosen: Option<DeckList>, saved: &[DeckList], db: &CardDb) {
        if self.current.format != format {
            if unsaved(&self.current, saved) { self.aside.push((self.current.clone(), self.opened.clone())); }
            match self.aside.iter().rposition(|d| d.0.format == format) {
                Some(i) => { let (deck, opened) = self.aside.remove(i); self.open_deck(deck, db); self.opened = opened; }
                None => { self.current.format = format; self.new_deck(); }
            }
        }
        let Some(deck) = chosen else { return };
        if !unsaved(&self.current, saved) {
            if deck != self.current { self.open_saved(deck, db); } else { self.opened = Some(deck); }
        } else if deck.name != self.current.name {
            self.status_msg = format!("\"{}\" is still open: it has changes that are not saved.", self.current.name);
        }
    }

    /// Would closing the game lose cards that were put into a deck?
    pub fn has_unsaved(&self, saved: &[DeckList]) -> bool {
        self.decks().any(|d| unsaved(d, saved))
    }

    /// The open deck, and those that wait in the other format.
    fn decks(&self) -> impl Iterator<Item = &DeckList> {
        [&self.current].into_iter().chain(self.aside.iter().map(|d| &d.0))
    }

    /// The deck that would be lost.
    pub fn unsaved_name(&self, saved: &[DeckList]) -> &str {
        self.decks().find(|d| unsaved(d, saved)).map_or("", |d| d.name.as_str())
    }

    /// Are cards on their way that a restart of the game would lose?
    pub fn is_loading(&self) -> bool {
        self.scrape_rx.is_some() || !self.import_rxs.is_empty()
    }

    /// Start an empty deck in the current format.
    pub fn new_deck(&mut self) {
        self.current = DeckList::empty(self.current.format);
        self.opened = None;
        self.adding.clear();
        self.target_section = usize::from(self.current.has_ride_deck());
        self.was_ride.clear();
        self.view = View::All;
        self.deck_opened = false;
        self.status_msg = "New empty deck — search or filter below and click cards to add them.".into();
    }

    /// Show a deck's own cards until something is searched.
    fn open_deck(&mut self, deck: DeckList, db: &CardDb) {
        self.current = deck.tidy(db);
        self.opened = None;
        // cards still on their way were meant for the deck that was open
        self.adding.clear();
        self.status_msg.clear();
        self.check_target();
        self.was_ride.clear();
        self.view = View::Deck;
        self.deck_opened = true;
    }

    fn open_saved(&mut self, deck: DeckList, db: &CardDb) {
        self.open_deck(deck.clone(), db);
        self.opened = Some(deck);
    }

    fn go(&mut self, next: Next, saved: &[DeckList], db: &CardDb) {
        match next {
            Next::Stay => {}
            Next::New => self.new_deck(),
            Next::Open(deck) if saved.contains(&deck) => self.open_saved(deck, db),
            Next::Open(deck) => self.open_deck(deck, db),
        }
    }

    /// Go on to another deck, but do not throw away what is not saved.
    fn leave(&mut self, next: Next, saved: &[DeckList], db: &CardDb) {
        if unsaved(&self.current, saved) { self.ask = Some(Ask::Leave(next)); } else { self.go(next, saved, db); }
    }

    /// Save the open deck and go on to `next`. If its name belongs to another saved deck, that
    /// one is only replaced when the player is `sure`.
    fn save(&mut self, next: Next, sure: bool, saved: &mut Vec<DeckList>, db: &CardDb) {
        self.current.name = self.current.name.trim().to_string();
        if self.current.name.is_empty() {
            self.status_msg = "Give the deck a name first.".into();
            return;
        }
        let own = self.opened.as_ref().is_some_and(|d| d.is(&self.current));
        if !sure && !own && saved.iter().any(|d| d.is(&self.current)) {
            self.ask = Some(Ask::Replace(next));
            return;
        }
        match save_deck(&self.current) {
            Ok(p) => {
                self.status_msg = format!("Saved to {}", p);
                self.opened = Some(self.current.clone());
                *saved = load_custom_decks(db);
                self.go(next, saved, db);
            }
            Err(e) => self.status_msg = format!("The deck could not be saved: {}", e),
        }
    }

    /// A name like this one that no saved deck has.
    fn free_name(&self, saved: &[DeckList]) -> String {
        let mut deck = DeckList::empty(self.current.format);
        let mut n = 2;
        loop {
            deck.name = format!("{} {}", self.current.name, n);
            if !saved.iter().any(|d| d.is(&deck)) { return deck.name; }
            n += 1;
        }
    }

    /// The question that waits for an answer, on top of everything else.
    fn ask_window(&mut self, ctx: &egui::Context, saved: &mut Vec<DeckList>, db: &CardDb) {
        let Some(ask) = self.ask.clone() else { return };
        let name = drawable(&self.current.name);
        let free = self.free_name(saved);
        let (text, answers): (String, Vec<String>) = match &ask {
            Ask::Replace(_) => (format!("Another {} deck with the name \"{}\" is saved already.", self.current.format.label(), name), vec!["Replace it".into(), format!("Save as \"{}\"", drawable(&free))]),
            Ask::Leave(_) => (format!("\"{}\" has changes that are not saved.", name), vec!["Save them".into(), "Don't save".into()]),
            Ask::Delete(deck) => (format!("Delete the deck \"{}\" for good?", drawable(&deck.name)), vec!["Delete it".into()]),
        };
        let mut answer = None;
        let window = egui::Modal::new(egui::Id::new("deck_question")).show(ctx, |ui| {
            ui.set_max_width(420.0);
            ui.label(RichText::new(text).size(17.0).color(Color32::WHITE));
            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                for (i, a) in answers.iter().enumerate() {
                    if ui.button(RichText::new(a).strong()).clicked() { answer = Some(i); }
                }
                if ui.button("Cancel").clicked() { self.ask = None; }
            });
        });
        if window.should_close() { self.ask = None; }
        let Some(answer) = answer else { return };
        self.ask = None;
        match (ask, answer) {
            (Ask::Replace(next), 0) => self.save(next, true, saved, db),
            (Ask::Replace(next), _) => {
                self.current.name = free;
                self.save(next, false, saved, db);
            }
            (Ask::Leave(next), 0) => self.save(next, false, saved, db),
            (Ask::Leave(next), _) => self.go(next, saved, db),
            (Ask::Delete(deck), _) => {
                self.status_msg = match delete_deck(&deck) {
                    Ok(()) => format!("\"{}\" is deleted.", deck.name),
                    Err(e) => format!("\"{}\" could not be deleted: {}", deck.name, e),
                };
                *saved = load_custom_decks(db);
            }
        }
    }

    /// The ride deck is for Standard, and Premium has a starter vanguard instead.
    fn check_target(&mut self) {
        let other = if self.current.has_ride_deck() { 3 } else { 1 };
        if self.target_section == other { self.target_section = 0; }
    }

    /// Premium has no ride deck: its cards move to the main deck, the grade 0 as the starter
    /// vanguard, and come back if the format is changed back.
    fn format_changed(&mut self, db: &CardDb) {
        self.check_target();
        if self.current.has_ride_deck() {
            if self.current.starter.as_ref().is_some_and(|id| self.was_ride.contains(id)) { self.current.starter = None; }
            for id in std::mem::take(&mut self.was_ride) {
                if let Some(at) = self.current.main.iter().rposition(|x| *x == id) { self.current.ride.push(self.current.main.remove(at)); }
            }
            self.status_msg.clear();
            return;
        }
        self.was_ride = self.current.ride.clone();
        self.current = std::mem::replace(&mut self.current, DeckList::empty(Format::Premium)).tidy(db);
        self.status_msg = if self.was_ride.is_empty() { "Premium has no ride deck. Choose a starter vanguard on the right." } else { "Premium has no ride deck: its cards are in the main deck now." }.into();
    }

    /// Every game with this deck starts with this grade 0. It is one of the cards of the main
    /// deck, so it goes in there if it is not.
    fn set_starter(&mut self, card: &CardDef) {
        if !self.current.main.contains(&card.id) { self.current.main.push(card.id.clone()); }
        self.current.starter = Some(card.id.clone());
        self.target_section = 0;
        self.status_msg = format!("{} is the starter vanguard of this deck.", card.name);
    }

    fn poll(&mut self, db: &mut CardDb) {
        if !self.index_asked {
            self.index_asked = true;
            self.index_rx = Some(index::load());
        }
        if let Some(rx) = &self.index_rx {
            match rx.try_recv() {
                Ok(ix) => {
                    self.filter.index_codes = ix.codes.clone();
                    self.index = ix;
                    self.found_for = 0;
                }
                Err(TryRecvError::Disconnected) => self.index_rx = None,
                Err(TryRecvError::Empty) => {}
            }
        }
        if let Some((id, rx)) = &self.read_rx {
            match rx.try_recv() {
                Ok(Some(r)) => {
                    self.read.insert(id.clone(), r);
                    self.read_rx = None;
                }
                Ok(None) | Err(TryRecvError::Disconnected) => {
                    self.read_failed = Some((id.clone(), Instant::now()));
                    self.read_rx = None;
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        if let Some(rx) = &self.sites_rx {
            match rx.try_recv() {
                Ok(OnlineEvent::Results(cards, problems)) => {
                    for r in cards {
                        if !self.new_cards.iter().any(|c| c.record.id == r.id || c.record.name == r.name) { self.new_cards.push(IndexCard::new(r, true)); }
                    }
                    self.sites_problem = problems.join(" and ");
                    self.sites_rx = None;
                    self.found_for = 0;
                }
                Ok(_) | Err(TryRecvError::Disconnected) => self.sites_rx = None,
                Err(TryRecvError::Empty) => {}
            }
        }
        for (id, rx) in std::mem::take(&mut self.import_rxs) {
            loop {
                match rx.try_recv() {
                    Ok(OnlineEvent::Imported(record)) => {
                        let name = record.name.clone();
                        let def = CardDef::from_record(record);
                        db.cards.insert(def.id.clone(), def);
                        let sections = self.adding.remove(&id).unwrap_or_default();
                        self.status_msg = if sections.is_empty() { format!("{} is one of your saved cards now.", name) } else { format!("Added {} to the deck.", name) };
                        for section in sections { self.add_card(&id, section, db); }
                    }
                    Ok(OnlineEvent::Failed(e)) => self.status_msg = e,
                    Ok(OnlineEvent::Results(..)) => {}
                    Err(TryRecvError::Empty) => {
                        self.import_rxs.push((id, rx));
                        break;
                    }
                    Err(TryRecvError::Disconnected) => {
                        self.adding.remove(&id);
                        break;
                    }
                }
            }
        }
    }

    /// Look for cards newer than the index on the other sites, once the typing stops.
    fn search_sites(&mut self) {
        let name = fold(&self.search_query);
        if name != self.typed.0 { self.typed = (name.clone(), Instant::now()); }
        if self.view != View::All || self.sites_rx.is_some() || self.index.cards.is_empty() || name.chars().count() < 3 { return; }
        if self.typed.1.elapsed() < TYPING_PAUSE || !self.sites_asked.insert(name.clone()) { return; }
        self.sites_rx = Some(start_search(name, self.index.clone()));
    }

    /// Work out what the grid shows, if anything it depends on has changed.
    fn update_found(&mut self, db: &CardDb) {
        let mut h = DefaultHasher::new();
        (&self.search_query, &self.filter.group, self.filter.grade, self.filter.series, format!("{:?}", self.filter.kind), &self.filter.from, &self.filter.to).hash(&mut h);
        (self.only_triggers, self.only_g_units).hash(&mut h);
        let search = h.finish();
        if self.last_search != 0 && search != self.last_search && self.view == View::Deck && self.deck_opened {
            // looking for something after opening a deck: search everything
            self.view = View::All;
        }
        self.last_search = search;
        self.view.hash(&mut h);
        let shown = h.finish();
        self.to_top |= std::mem::replace(&mut self.last_shown, shown) != shown;
        db.cards.len().hash(&mut h);
        if self.view == View::Deck { (&self.current.main, &self.current.ride, &self.current.g).hash(&mut h); }
        let now = h.finish().max(1);
        if now == self.found_for { return; }
        self.found_for = now;

        let query = fold(&self.search_query);
        let words: Vec<&str> = query.split_whitespace().collect();
        let codes = self.filter.range_codes(db);
        let mut no_set = 0;
        let mut fits = |id: &str, nation: &str, clan: &str, grade: i32, series: Option<Series>, trigger: bool, g: bool| {
            if self.only_triggers && !trigger || self.only_g_units && !g { return false; }
            if self.filter.fits(id, nation, clan, grade, series, codes.as_ref()) { return true; }
            no_set += usize::from(codes.is_some() && crate::cards::sets::code_of(id).is_none() && self.filter.fits(id, nation, clan, grade, series, None));
            false
        };
        let mut out: Vec<(String, Option<Series>, u8, String)> = Vec::new();
        match self.view {
            View::All => {
                let mut shown = |c: &IndexCard| {
                    let r = &c.record;
                    c.is_called(&words) && fits(&r.id, &r.nation, &r.clan, r.grade, c.series, r.trigger.is_some(), r.card_type == CardType::G)
                };
                // the index is in order already
                let mut found: Vec<Found> = (0..self.index.cards.len()).filter(|&i| shown(&self.index.cards[i])).map(Found::Index).collect();
                for (i, c) in self.new_cards.iter().enumerate().filter(|(_, c)| shown(c)) {
                    let at = found.partition_point(|f| self.listed(f).is_some_and(|x| x.order() <= c.order()));
                    found.insert(at, Found::New(i));
                }
                self.found = found;
                self.no_set = no_set;
                return;
            }
            View::Mine | View::Deck => {
                let deck: std::collections::HashSet<&String> = self.current.main.iter().chain(&self.current.ride).chain(&self.current.g).collect();
                for c in db.all_deckable() {
                    if if self.view == View::Mine { !c.imported } else { !deck.contains(&c.id) } { continue; }
                    let key = fold(&c.name);
                    let listed = self.index.by_id.get(&c.id).map(|i| &self.index.cards[*i]);
                    // the texts of saved cards can be searched too
                    let id = c.id.to_lowercase();
                    let named = words.iter().all(|w| key.contains(w) || id.contains(w)) || listed.is_some_and(|x| x.is_called(&words));
                    if !named && !(query.len() > 2 && fold(&c.text).contains(&query)) { continue; }
                    if fits(&c.id, &c.nation, &c.clan, c.grade, c.series, c.trigger.is_some(), c.card_type == CardType::G) {
                        out.push((key, c.series, listed.map_or(0, |x| x.version), c.id.clone()));
                    }
                }
            }
        }
        out.sort_by(|a, b| (sort_key(&a.0), a.1, a.2, &a.3).cmp(&(sort_key(&b.0), b.1, b.2, &b.3)));
        self.found = out.into_iter().map(|x| Found::Saved(x.3)).collect();
        self.no_set = no_set;
    }

    /// The list entry behind a card of the grid that is not saved.
    fn listed(&self, f: &Found) -> Option<&IndexCard> {
        match f {
            Found::Saved(_) => None,
            Found::Index(i) => self.index.cards.get(*i),
            Found::New(i) => self.new_cards.get(*i),
        }
    }

    /// Which card a printing is, to count its copies.
    fn card_key(&self, id: &str, db: &CardDb) -> CardKey {
        let new = || self.new_cards.iter().find(|c| c.record.id == id);
        match db.get(id) {
            Some(d) => self.index.card_key(id, &d.name, d.series),
            None => new().map_or_else(|| self.index.card_key(id, "", None), |c| self.index.card_key(id, &c.record.name, c.series)),
        }
    }

    /// The copies in the deck, with those that are still on their way.
    fn copies(&self, db: &CardDb) -> Copies {
        let mut n = Copies::default();
        let deck = &self.current;
        for id in deck.main.iter().chain(&deck.ride).chain(&deck.g) { n.add(id, self.card_key(id, db), 1); }
        for (id, waiting) in &self.adding { n.add(id, self.card_key(id, db), waiting.len()); }
        n
    }

    /// "4x TD12/005EN": the printings of this card that are in the deck.
    fn in_deck(&self, id: &str, db: &CardDb) -> String {
        let card = self.card_key(id, db);
        let deck = &self.current;
        let mut n: BTreeMap<&String, usize> = BTreeMap::new();
        for id in deck.main.iter().chain(&deck.ride).chain(&deck.g).filter(|id| self.card_key(id, db) == card) { *n.entry(id).or_insert(0) += 1; }
        n.iter().map(|(id, n)| format!("{}x {}", n, number_or_site(id))).collect::<Vec<_>>().join(", ")
    }

    /// Its record, and whether that has the text.
    fn record(&self, f: &Found) -> Option<(&CardDataRecord, bool)> {
        let c = self.listed(f)?;
        Some(self.read.get(&c.record.id).map_or((&c.record, c.complete), |full| (full, true)))
    }

    fn click(&mut self, f: &Found, db: &CardDb) {
        let id = match f {
            Found::Saved(id) => id.clone(),
            _ => match self.record(f) {
                Some((r, _)) => r.id.clone(),
                None => return,
            },
        };
        let section = self.target_section;
        if section == 3 {
            let listed = || self.record(f).map(|(r, _)| (r.name.clone(), r.card_type == CardType::Unit && r.grade == 0));
            if let Some((name, false)) = db.get(&id).map(|d| (d.name.clone(), d.can_start())).or_else(listed) {
                self.status_msg = format!("The starter vanguard is a grade 0 unit, and {} is not.", name);
                return;
            }
        }
        if db.get(&id).is_some() {
            self.add_card(&id, section, db);
            return;
        }
        // several clicks while it downloads are several copies
        let copies = self.adding.entry(id.clone()).or_default();
        copies.push(section);
        if copies.len() > 1 { return; }
        let Some((record, complete)) = self.record(f).map(|(r, c)| (r.clone(), c)) else { return };
        self.status_msg = format!("Downloading {}…", record.name);
        self.import_rxs.push((id, start_import(record, complete)));
    }

    /// The card the mouse was on last, for the panel on the left. The text of an official
    /// card is read from the site.
    fn update_preview(&mut self, db: &CardDb) {
        let Some(id) = self.selected_card_id.clone() else {
            self.preview = None;
            return;
        };
        if let Some(saved) = db.get(&id) {
            self.preview = None;
            // its picture could not be downloaded when it was saved, but the grid has one
            let pic = browse_path(&id);
            if find_file(&id, &saved.image).is_none() && pic.is_file() {
                let mut def = saved.clone();
                def.image = pic.to_string_lossy().into_owned();
                self.preview = Some((id, true, true, def));
            }
            return;
        }
        let f = match self.index.by_id.get(&id) {
            Some(i) => Found::Index(*i),
            None => match self.new_cards.iter().position(|c| c.record.id == id) {
                Some(i) => Found::New(i),
                None => return,
            },
        };
        let Some((record, complete)) = self.record(&f) else { return };
        let pic = browse_path(&id);
        let has_pic = pic.is_file();
        if !self.preview.as_ref().is_some_and(|p| p.0 == id && p.1 == complete && p.2 == has_pic) {
            let mut def = CardDef::from_record(record.clone());
            if !complete { def.text_report = None; }
            def.image = if has_pic { pic.to_string_lossy().into_owned() } else { String::new() };
            self.preview = Some((id.clone(), complete, has_pic, def));
        }
        let failed = self.read_failed.as_ref().is_some_and(|(x, at)| *x == id && at.elapsed() < Duration::from_secs(10));
        if !complete && !failed && self.read_rx.is_none() {
            self.read_rx = Some((id.clone(), read_card(id)));
        }
    }

    pub fn poll_scraper(&mut self, db: &mut CardDb) {
        let mut done = false;
        if let Some(ref rx) = self.scrape_rx {
            while let Ok(ev) = rx.try_recv() {
                match ev {
                    ScrapeEvent::Status(s) => {
                        self.scrape_log.push(s);
                    }
                    ScrapeEvent::CardScraped { current, total, record, parse_status } => {
                        self.scrape_progress = current as f32 / total.max(1) as f32;
                        self.scrape_log.push(format!("[{}/{}] {} — {} [{}]", current, total, record.id, record.name, parse_status));
                        let def = crate::cards::CardDef::from_record(record);
                        db.cards.insert(def.id.clone(), def);
                    }
                    ScrapeEvent::Error(e) => {
                        self.scrape_log.push(format!("ERROR: {}", e));
                    }
                    ScrapeEvent::Done { total_saved } => {
                        self.scrape_log.push(format!("Finished! Saved {} card(s) to data/cards/imported.json", total_saved));
                        self.status_msg = format!("Scraped & imported {} card(s)!", total_saved);
                        done = true;
                    }
                }
                if self.scrape_log.len() > 200 {
                    self.scrape_log.remove(0);
                }
            }
        }
        if done {
            self.scrape_rx = None;
            self.scrape_progress = 1.0;
        }
    }

    pub fn add_card(&mut self, id: &str, section: usize, db: &CardDb) {
        let Some(def) = db.get(id) else { return; };
        if section == 3 && def.can_start() && !self.current.has_ride_deck() {
            self.set_starter(def);
            return;
        }
        let deck = &mut self.current;
        let (list, most, name) = match section {
            _ if def.card_type == CardType::G => (&mut deck.g, G_MOST, "G deck"),
            1 if deck.has_ride_deck() => (&mut deck.ride, G_MOST, "ride deck"),
            2 => (&mut deck.g, G_MOST, "G deck"),
            _ => (&mut deck.main, MAIN_MOST, "main deck"),
        };
        if list.len() < most {
            list.push(id.into());
        } else {
            self.status_msg = format!("{} was not added: the {} has {} cards already.", def.name, name, most);
        }
    }
}

/// Does this deck hold cards that no saved or sample deck has in the same way?
pub fn unsaved(deck: &DeckList, saved: &[DeckList]) -> bool {
    !deck.is_empty() && !crate::engine::decks::preset_decks().iter().chain(saved).any(|d| d == deck)
}

pub fn render_deck_builder(
    ui: &mut Ui,
    ctx: &egui::Context,
    state: &mut DeckBuilderState,
    db: &mut CardDb,
    custom_decks: &mut Vec<DeckList>,
    textures: &mut TextureCache,
    go_back: &mut bool,
) {
    state.poll_scraper(db);
    state.poll(db);
    state.search_sites();
    if state.index_rx.is_some() || state.sites_rx.is_some() || state.read_rx.is_some() || !state.import_rxs.is_empty() || state.typed.1.elapsed() < 2 * TYPING_PAUSE {
        ctx.request_repaint_after(Duration::from_millis(150));
    }

    // Top bar: tuned to fit cleanly on a single row at 1024x680
    let line_h = std::mem::replace(&mut ui.spacing_mut().interact_size.y, BAR_H);
    egui::Frame::NONE
        .fill(crate::ui::theme::PANEL_BG)
        .stroke(egui::Stroke::new(1.2_f32, crate::ui::theme::a(crate::ui::theme::CYAN, 120)))
        .corner_radius(5.0)
        .inner_margin(egui::Margin::symmetric(8, 5))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if ui.button(RichText::new("← Lobby").strong()).clicked() {
                    *go_back = true;
                }
                ui.separator();
                ui.label(RichText::new("DECK BUILDER").font(crate::ui::theme::display(20.0)).color(crate::ui::theme::ICE));
                ui.separator();
                if ui.button(RichText::new("+ New").strong().color(Color32::from_rgb(255, 225, 130))).on_hover_text("Start an empty deck from scratch").clicked() {
                    state.leave(Next::New, custom_decks, db);
                }
                ui.label(RichText::new("Name:").small().color(crate::ui::theme::CYAN_SOFT));
                let name_w = if ui.available_width() > 700.0 { 165.0 } else { 130.0 };
                ui.add(egui::TextEdit::singleline(&mut state.current.name).desired_width(name_w));
                let format = state.current.format;
                egui::ComboBox::from_id_salt("db_fmt")
                    .selected_text(state.current.format.label())
                    .width(92.0)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut state.current.format, Format::Standard, "Standard");
                        ui.selectable_value(&mut state.current.format, Format::Premium, "Premium");
                    });
                if state.current.format != format { state.format_changed(db); }
                if ui.button(RichText::new("Save").strong().color(Color32::from_rgb(110, 245, 155))).clicked() {
                    state.save(Next::Stay, false, custom_decks, db);
                }
                if ui.button("Import / Export").clicked() {
                    state.text_io_open = !state.text_io_open;
                    if state.text_io_open {
                        state.text_io_buf = export_deck_text(&state.current);
                    }
                }
                let scraper_label = if state.scrape_rx.is_some() { "Scraping..." } else { "Import Set" };
                if ui.button(RichText::new(scraper_label).color(crate::ui::theme::CYAN)).clicked() {
                    state.scraper_open = !state.scraper_open;
                }
            });
            ui.add_space(3.0);
            ui.scope(|ui| state.filter.bar(ui, db));
        });
    ui.spacing_mut().interact_size.y = line_h;
    ui.add_space(6.0);

    // Scraper drawer
    if state.scraper_open {
        egui::Frame::NONE
            .fill(Color32::from_rgba_unmultiplied(6, 22, 34, 242))
            .stroke(egui::Stroke::new(1.5_f32, crate::ui::theme::CYAN))
            .corner_radius(6.0)
            .inner_margin(10.0)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Official Cardfight!! Vanguard Scraper (en.cf-vanguard.com)").strong().color(Color32::from_rgb(120, 215, 255)));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Close").clicked() {
                            state.scraper_open = false;
                        }
                    });
                });
                ui.horizontal(|ui| {
                    ui.radio_value(&mut state.scrape_mode, 0, "Card Numbers (e.g. D-BT01/001EN)");
                    ui.radio_value(&mut state.scrape_mode, 1, "Search URL (expansion/clan page)");
                    ui.checkbox(&mut state.download_images, "Download images");
                    ui.label("Delay (ms):");
                    ui.add(egui::DragValue::new(&mut state.scrape_delay_ms).range(200..=5000));
                });
                ui.add(
                    egui::TextEdit::multiline(&mut state.scrape_input)
                        .desired_rows(3)
                        .desired_width(f32::INFINITY)
                        .hint_text(if state.scrape_mode == 0 {
                            "Paste card numbers or deck list lines like:\n4 D-BT01/001EN\nD-SS01/002EN"
                        } else {
                            "https://en.cf-vanguard.com/cardlist/cardsearch/?expansion=..."
                        }),
                );
                ui.horizontal(|ui| {
                    let busy = state.scrape_rx.is_some();
                    if ui.add_enabled(!busy, egui::Button::new(RichText::new("Start Scrape").strong())).clicked() {
                        state.scrape_log.clear();
                        state.scrape_progress = 0.0;
                        let job = if state.scrape_mode == 0 {
                            ScrapeJob::CardList(extract_cardnos_from_text(&state.scrape_input))
                        } else {
                            ScrapeJob::SearchUrl {
                                url: state.scrape_input.trim().to_string(),
                                max_pages: 40,
                            }
                        };
                        state.scrape_rx = Some(start_scrape(job, state.download_images, state.scrape_delay_ms));
                    }
                    ui.add(egui::ProgressBar::new(state.scrape_progress).desired_width(220.0).show_percentage());
                });
                if !state.scrape_log.is_empty() {
                    ScrollArea::vertical().max_height(90.0).stick_to_bottom(true).show(ui, |ui| {
                        for line in &state.scrape_log {
                            ui.label(RichText::new(line).small().monospace());
                        }
                    });
                }
            });
        ui.add_space(6.0);
    }

    // Text Import/Export panel
    if state.text_io_open {
        egui::Frame::NONE
            .fill(Color32::from_rgba_unmultiplied(6, 22, 34, 242))
            .stroke(egui::Stroke::new(1.2_f32, crate::ui::theme::PANEL_BORDER))
            .corner_radius(6.0)
            .inner_margin(8.0)
            .show(ui, |ui| {
                ui.add(egui::TextEdit::multiline(&mut state.text_io_buf).desired_rows(5).desired_width(f32::INFINITY));
                ui.horizontal(|ui| {
                    if ui.button("Apply Text to Deck").clicked() {
                        let (parsed, errs) = parse_deck_text(&state.current.name, state.current.format, &state.text_io_buf, db);
                        // text without a single known card must not empty the deck
                        if !parsed.is_empty() {
                            state.current = parsed;
                            state.was_ride.clear();
                        }
                        state.status_msg = if errs.is_empty() { "Deck imported!".into() } else { errs.join("; ") };
                    }
                    if ui.button("Close").clicked() {
                        state.text_io_open = false;
                    }
                });
            });
        ui.add_space(6.0);
    }

    state.ask_window(ctx, custom_decks, db);

    // Main 3-column Dear Days-style glass layout: Inspector | Card Library | Deck Lists
    let total_h = ui.available_height();
    let total_w = ui.available_width();
    let left_w = if total_w >= 1200.0 { 246.0 } else { 222.0 };
    let right_w = if total_w >= 1200.0 { 286.0 } else { 256.0 };
    let mid_w = (total_w - left_w - right_w - 16.0).max(260.0);
    let col_frame = || {
        egui::Frame::NONE
            .fill(Color32::from_rgba_unmultiplied(5, 18, 28, 224))
            .stroke(egui::Stroke::new(1.0_f32, crate::ui::theme::a(crate::ui::theme::PANEL_BORDER, 130)))
            .corner_radius(5.0)
            .inner_margin(8.0)
    };
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;

        // Left: Card Inspector + Saved Decks
        col_frame().show(ui, |ui| {
            ui.set_width(left_w - 16.0);
            ui.set_min_height((total_h - 18.0).max(120.0));
            ui.set_max_height((total_h - 18.0).max(120.0));
            ui.vertical(|ui| {
                state.update_preview(db);
                if let Some((_, complete, _, def)) = &state.preview {
                    draw_card_inspector_def(ui, def, textures, ctx);
                    if !complete {
                        ui.label(RichText::new(if state.read_rx.is_some() { "Reading the card text…" } else { "The card text could not be read." }).weak());
                    }
                } else if let Some(def) = state.selected_card_id.as_ref().and_then(|id| db.get(id)) {
                    draw_card_inspector_def(ui, def, textures, ctx);
                } else {
                    ui.label(RichText::new("CARD INSPECTOR").font(crate::ui::theme::display(14.5)).color(crate::ui::theme::CYAN_SOFT));
                    ui.label(RichText::new("Select or hover a card to inspect its artwork and effects.").small().weak());
                }
                let listed = state.selected_card_id.as_ref().and_then(|id| state.index.by_id.get(id)).map(|i| &state.index.cards[*i]);
                if let Some(c) = listed.filter(|c| !c.other_names.is_empty()) {
                    ui.label(RichText::new(drawable(&format!("Also listed as {}", c.other_names.join(" / ")))).small().weak());
                }
                let in_deck = state.selected_card_id.as_ref().map(|id| state.in_deck(id, db)).unwrap_or_default();
                if !in_deck.is_empty() { ui.label(RichText::new(format!("In this deck: {}", in_deck)).small().color(Color32::from_rgb(255, 225, 130))); }
                ui.separator();
                ui.label(RichText::new("SAVED & PRESET DECKS").font(crate::ui::theme::display(14.5)).color(crate::ui::theme::CYAN_SOFT));
                ScrollArea::vertical().id_salt("saved_decks").max_height(ui.available_height().max(60.0)).show(ui, |ui| {
                    for pr in crate::engine::decks::preset_decks() {
                        if ui.selectable_label(state.current.is(&pr), format!("[{}] {}", pr.format.label(), pr.name)).clicked() {
                            state.leave(Next::Open(pr), custom_decks, db);
                        }
                    }
                    for cd in custom_decks.clone() {
                        ui.horizontal(|ui| {
                            if ui.small_button("🗑").on_hover_text("Delete this deck").clicked() {
                                state.ask = Some(Ask::Delete(cd.clone()));
                            }
                            // a long name must not run into the cards beside it
                            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                            if ui.selectable_label(state.current.is(&cd), format!("* [{}] {}", cd.format.label(), drawable(&cd.name))).clicked() {
                                state.leave(Next::Open(cd), custom_decks, db);
                            }
                        });
                    }
                });
            });
        });

        // Middle: Card Library Search
        col_frame().show(ui, |ui| {
            ui.set_width(mid_w - 16.0);
            ui.set_min_height((total_h - 18.0).max(120.0));
            ui.set_max_height((total_h - 18.0).max(120.0));
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Search:").color(crate::ui::theme::CYAN_SOFT));
                    ui.add(egui::TextEdit::singleline(&mut state.search_query).desired_width((ui.available_width() - 170.0).clamp(140.0, 340.0)).hint_text("Card name or number"));
                    ui.checkbox(&mut state.only_triggers, "Triggers");
                    ui.checkbox(&mut state.only_g_units, "G Units");
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Show:").small().color(crate::ui::theme::CYAN_SOFT));
                    for (view, name, hint) in [
                        (View::All, "All cards", "Every card of the official site, vanguardcard.io and the Vanguard Wiki"),
                        (View::Mine, "My cards", "Cards saved on this computer"),
                        (View::Deck, "This deck", "The cards in the deck you are editing"),
                    ] {
                        if ui.radio_value(&mut state.view, view, name).on_hover_text(hint).changed() {
                            state.deck_opened = false;
                        }
                    }
                    ui.separator();
                    ui.label(RichText::new("Add to:").small().color(crate::ui::theme::CYAN_SOFT));
                    ui.radio_value(&mut state.target_section, 0, "Main");
                    if state.current.has_ride_deck() { ui.radio_value(&mut state.target_section, 1, "Ride"); }
                    ui.radio_value(&mut state.target_section, 2, "G Deck");
                    if !state.current.has_ride_deck() {
                        ui.radio_value(&mut state.target_section, 3, "Starter").on_hover_text("Click a grade 0 below: every game with this deck starts with it as your vanguard");
                    }
                });
                if !state.status_msg.is_empty() {
                    ui.add(egui::Label::new(RichText::new(drawable(&state.status_msg)).small().color(Color32::from_rgb(255, 225, 130))).truncate());
                }
                ui.separator();

                state.update_found(db);
                let n = state.found.len();
                let mut line = format!("{} card{}, A to Z — click to add", n, if n == 1 { "" } else { "s" });
                if state.no_set > 0 { line.push_str(&format!(" ({} more without a set number)", state.no_set)); }
                if state.view == View::All {
                    if state.sites_rx.is_some() { line.push_str(". Looking for newer ones on vanguardcard.io and the Vanguard Wiki…"); }
                    else if !state.sites_problem.is_empty() { line.push_str(&format!(". Could not look for newer ones on {}", state.sites_problem)); }
                }
                ui.label(RichText::new(line).small().weak());
                let note = match state.view {
                    View::All if state.index.cards.is_empty() => "Loading the card list…",
                    View::Mine if n == 0 && db.cards.values().all(|c| !c.imported) => "No saved cards yet. A card is saved when you add it to a deck.",
                    _ if n == 0 && !state.filter.is_empty() => "No cards match the search and the filters above.",
                    _ if n == 0 => "No cards match.",
                    _ => "",
                };
                if !note.is_empty() { ui.label(note); }
                // only the rows in view are drawn, so a big library stays quick
                let have = state.copies(db);
                let starter = state.current.starter().cloned();
                let cols = (((ui.available_width() - 6.0) / (TILE.x + 8.0)).floor() as usize).max(1);
                ui.spacing_mut().item_spacing = Vec2::splat(8.0);
                let foot = 28.0;
                let mut area = ScrollArea::vertical().id_salt("card_lib_scroll").auto_shrink(false).max_height((ui.available_height() - foot).max(TILE.y));
                // another search starts at A again
                if std::mem::take(&mut state.to_top) { area = area.vertical_scroll_offset(0.0); }
                let grid = area.show_rows(ui, TILE.y, state.found.len().div_ceil(cols), |ui, rows| {
                    for row in rows {
                        ui.horizontal(|ui| {
                            for f in state.found.iter().skip(row * cols).take(cols).cloned().collect::<Vec<_>>() {
                                let tile = state.tile(&f, db);
                                let Some(tile) = tile else { continue };
                                let picked = state.selected_card_id.as_deref() == Some(tile.id.as_str());
                                let resp = card_tile(ui, &mut state.thumbs, &tile, have.of_printing(&tile.id), have.of_card(&tile.card), picked, starter.as_ref() == Some(&tile.id));
                                if resp.hovered() {
                                    state.selected_card_id = Some(tile.id.clone());
                                }
                                if resp.clicked() {
                                    state.click(&f, db);
                                }
                            }
                        });
                    }
                });
                // how far down the list this is, for everyone who does not see that it goes on
                let part = in_view(grid.state.offset.y, grid.inner_rect.height(), cols, state.found.len());
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    let goes_to = if part.end < n {
                        ui.button(RichText::new("Show more").strong()).on_hover_text("The next cards of the list. You can scroll with the mouse wheel as well").clicked().then_some(grid.state.offset.y + (part.len().div_ceil(cols).max(1) as f32) * (TILE.y + 8.0))
                    } else if part.start > 0 {
                        ui.button("Back to the top").clicked().then_some(0.0)
                    } else { None };
                    if n > 0 { ui.label(RichText::new(part_text(&part, n)).small().color(crate::ui::theme::CYAN_SOFT)); }
                    if let Some(y) = goes_to {
                        let mut to = grid.state;
                        to.offset.y = y.min((grid.content_size.y - grid.inner_rect.height()).max(0.0));
                        to.store(ui.ctx(), grid.id);
                    }
                });
                state.thumbs.end_frame(ctx);
            });
        });

        // Right: Current Deck + Validation
        col_frame().show(ui, |ui| {
            ui.set_width(right_w - 16.0);
            ui.set_min_height((total_h - 18.0).max(120.0));
            ui.set_max_height((total_h - 18.0).max(120.0));
            ui.vertical(|ui| {
                let errs = validate_deck(&state.current, db);
                if errs.is_empty() {
                    egui::Frame::NONE
                        .fill(Color32::from_rgba_unmultiplied(16, 72, 42, 235))
                        .stroke(egui::Stroke::new(1.2_f32, Color32::from_rgb(80, 235, 145)))
                        .corner_radius(4.0)
                        .inner_margin(egui::Margin::symmetric(8, 6))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(RichText::new("LEGAL  •  ".to_string() + state.current.format.label()).font(crate::ui::theme::display(15.0)).color(Color32::from_rgb(130, 255, 165)));
                        });
                } else {
                    egui::Frame::NONE
                        .fill(Color32::from_rgba_unmultiplied(68, 22, 24, 225))
                        .stroke(egui::Stroke::new(1.2_f32, Color32::from_rgb(225, 92, 78)))
                        .corner_radius(4.0)
                        .inner_margin(egui::Margin::symmetric(8, 6))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            for e in &errs {
                                ui.label(RichText::new(format!("• {}", e)).small().color(Color32::from_rgb(255, 198, 152)));
                            }
                        });
                }
                ui.add_space(6.0);

                grade_table(ui, &state.current, db);
                ui.add_space(6.0);

                ScrollArea::vertical().id_salt("deck_list_scroll").auto_shrink(false).show(ui, |ui| {
                    let mut hovered = None;
                    if state.current.has_ride_deck() {
                        draw_section(ui, "Ride Deck", &mut state.current.ride, db, None, &mut hovered);
                    } else {
                        draw_starter(ui, state, db, textures, &mut hovered);
                    }
                    let starter = state.current.starter().cloned();
                    draw_section(ui, "Main Deck", &mut state.current.main, db, starter.as_ref(), &mut hovered);
                    if starter.is_some() && state.current.starter().is_none() {
                        state.current.starter = None;
                        state.status_msg = "The starter vanguard is out of the deck. Choose another one on the right.".into();
                    }
                    draw_section(ui, "G Deck", &mut state.current.g, db, None, &mut hovered);
                    if hovered.is_some() {
                        state.selected_card_id = hovered;
                    }
                });
            });
        });
    });
}

const TILE: Vec2 = Vec2::new(100.0, 192.0);

/// Which of the `n` cards of the grid can be seen: rows that show at least half of themselves.
fn in_view(offset: f32, height: f32, cols: usize, n: usize) -> std::ops::Range<usize> {
    let row = TILE.y + 8.0;
    let first = ((offset + TILE.y * 0.5) / row).floor().max(0.0) as usize;
    let end = (((offset + height + TILE.y * 0.5) / row).floor().max(0.0) as usize).max(first + 1);
    (first * cols).min(n)..(end * cols).min(n)
}

fn part_text(part: &std::ops::Range<usize>, n: usize) -> String {
    if part.start == 0 && part.end == n { return "These are all.".into(); }
    let to = if part.start + 1 == part.end { String::new() } else { format!(" to {}", part.end) };
    format!("Card {}{} of {}{}", part.start + 1, to, n, if part.end == n { ", the end of the list" } else { "" })
}

/// What a card of the grid shows.
struct Tile {
    id: String,
    name: String,
    grade: i32,
    trigger: Option<TriggerType>,
    series: Option<Series>,
    /// a file or a web address
    image: String,
    most: usize,
    card: CardKey,
}

impl DeckBuilderState {
    fn tile(&self, f: &Found, db: &CardDb) -> Option<Tile> {
        let id = match f {
            Found::Saved(id) => id,
            _ => &self.record(f)?.0.id,
        };
        let card = self.card_key(id, db);
        let mut tile = match (db.get(id), self.record(f)) {
            (Some(d), _) => Tile { id: id.clone(), name: d.name.clone(), grade: d.grade, trigger: d.trigger, series: d.series, image: d.image.clone(), most: most_copies(d), card },
            (None, Some((r, _))) => Tile { id: id.clone(), name: r.name.clone(), grade: r.grade, trigger: r.trigger, series: Series::of(&r.regulation, id), image: r.image.clone(), most: 4, card },
            _ => return None,
        };
        // a saved card whose picture could not be downloaded then
        if tile.image.is_empty() {
            if let Some(i) = self.index.by_id.get(id) { tile.image = self.index.cards[*i].record.image.clone(); }
        }
        Some(tile)
    }
}

/// One card of the grid: picture, name, series, grade, number, and how many copies the deck
/// holds: `here` of this printing, `have` of the card in any printing.
fn card_tile(ui: &mut Ui, thumbs: &mut Thumbs, tile: &Tile, here: usize, have: usize, picked: bool, starter: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(TILE, egui::Sense::click());
    let p = ui.painter();
    let hov = resp.hovered();
    let bg = if hov { Color32::from_rgb(12, 40, 56) } else { Color32::from_rgb(7, 26, 38) };
    let edge = if picked {
        (2.0, Color32::from_rgb(255, 208, 72))
    } else if hov {
        (1.6, crate::ui::theme::CYAN)
    } else {
        (1.0, Color32::from_rgb(38, 108, 134))
    };
    p.rect(rect, 5.0, bg, edge, egui::StrokeKind::Inside);
    let pic = egui::Rect::from_min_size(rect.min + Vec2::new(9.0, 5.0), Vec2::new(82.0, 119.0));
    match thumbs.get(&tile.id, &tile.image) {
        Look::Ready(tex) => {
            p.image(tex.id(), pic, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
        }
        look => {
            p.rect_filled(pic, 4.0, Color32::from_rgb(14, 42, 58));
            let text = if matches!(look, Look::Loading) { "…".to_string() } else { format!("G{}", tile.grade) };
            p.text(pic.center(), egui::Align2::CENTER_CENTER, text, crate::ui::theme::display(20.0), crate::ui::theme::CYAN_SOFT);
        }
    }
    let mut job = egui::text::LayoutJob::simple(drawable(&tile.name), egui::FontId::proportional(12.5), Color32::WHITE, TILE.x - 8.0);
    job.wrap.max_rows = 2;
    job.halign = egui::Align::Center;
    let name = p.layout_job(job);
    p.galley(egui::pos2(rect.center().x, pic.bottom() + 4.0), name, Color32::WHITE);
    let tag = match tile.trigger {
        Some(t) => format!("G{} • {}", tile.grade, t.label()),
        None => format!("G{}", tile.grade),
    };
    let tag = p.layout_no_wrap(tag, egui::FontId::proportional(12.0), GRADE_COLORS[tile.grade.clamp(0, 4) as usize]);
    let pill_w = if tile.series.is_some() { SERIES_PILL.x + 5.0 } else { 0.0 };
    let left = rect.center().x - (pill_w + tag.size().x) / 2.0;
    let mid = rect.bottom() - 24.5;
    if let Some(s) = tile.series { series_pill(p, egui::Rect::from_min_size(egui::pos2(left, mid - SERIES_PILL.y / 2.0), SERIES_PILL), s); }
    p.galley(egui::pos2(left + pill_w, mid - tag.size().y / 2.0), tag, Color32::WHITE);
    p.text(rect.center_bottom() - Vec2::new(0.0, 5.0), egui::Align2::CENTER_BOTTOM, number_or_site(&tile.id), egui::FontId::proportional(10.5), Color32::from_rgb(138, 184, 206));
    if have > 0 {
        let most = tile.most;
        let badge = egui::Rect::from_min_size(pic.right_top() + Vec2::new(-34.0, -1.0), Vec2::new(40.0, 22.0));
        let color = if have > most { Color32::from_rgb(198, 42, 46) } else if have == most { Color32::from_rgb(28, 142, 74) } else { Color32::from_rgb(22, 102, 152) };
        // hollow if the copies are another printing of the card
        let (fill, edge, text) = if here > 0 { (color, Color32::WHITE, Color32::WHITE) } else { (Color32::from_rgb(8, 24, 36), color, Color32::from_rgb(156, 186, 204)) };
        p.rect(badge, 6.0, fill, (1.0, edge), egui::StrokeKind::Inside);
        p.text(badge.center(), egui::Align2::CENTER_CENTER, format!("{}/{}", have, most), crate::ui::theme::display(16.0), text);
    }
    if starter {
        let band = egui::Rect::from_min_max(pic.left_bottom() - Vec2::new(0.0, 17.0), pic.right_bottom());
        p.rect_filled(band, 0.0, Color32::from_rgb(6, 22, 32));
        p.text(band.center(), egui::Align2::CENTER_CENTER, "STARTER", crate::ui::theme::display(14.0), GOLD);
    }
    resp
}

/// Premium: the grade 0 that every game with this deck starts with, and the list to choose it
/// from.
fn draw_starter(ui: &mut Ui, state: &mut DeckBuilderState, db: &CardDb, textures: &mut TextureCache, hovered: &mut Option<String>) {
    ui.label(RichText::new("Starter Vanguard").strong().color(GOLD));
    let now = state.current.starter().and_then(|id| db.get(id)).filter(|d| d.can_start());
    ui.horizontal(|ui| {
        let (slot, resp) = ui.allocate_exact_size(Vec2::new(48.0, 69.0), egui::Sense::hover());
        let pic = now.and_then(|d| textures.get_or_load(ui.ctx(), &d.id, &d.image)).map(|t| t.id());
        ui.painter().rect_filled(slot, 3.0, Color32::from_rgb(8, 26, 38));
        match pic {
            Some(t) => { ui.painter().image(t, slot, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE); }
            None => { ui.painter().text(slot.center(), egui::Align2::CENTER_CENTER, if now.is_some() { "G0" } else { "V" }, crate::ui::theme::display(24.0), Color32::from_rgb(72, 132, 162)); }
        }
        ui.painter().rect_stroke(slot, 3.0, egui::Stroke::new(1.5_f32, if now.is_some() { GOLD } else { Color32::from_rgb(48, 108, 134) }), egui::StrokeKind::Outside);
        if let Some(d) = now.filter(|_| resp.hovered()) { *hovered = Some(d.id.clone()); }
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 3.0;
            let (name, note) = match now {
                Some(d) => (drawable(&d.name), format!("Starts every game ({})", number_or_site(&d.id))),
                None => ("Not chosen".to_string(), "The game asks you every time.".to_string()),
            };
            ui.add(egui::Label::new(RichText::new(name).strong().color(Color32::WHITE)).truncate());
            ui.add(egui::Label::new(RichText::new(note).small().weak()).truncate());
            let mut cards: Vec<&CardDef> = state.current.main.iter().filter_map(|id| db.get(id)).filter(|d| d.can_start()).collect();
            cards.sort_by_key(|d| (d.trigger.is_some(), &d.name, &d.id));
            cards.dedup_by_key(|d| &d.id);
            let mut choice = None;
            egui::ComboBox::from_id_salt("starter").selected_text(if now.is_some() { "Change" } else { "Choose a grade 0" }).width(170.0).show_ui(ui, |ui| {
                if cards.is_empty() { ui.label("No grade 0 in the main deck yet.\nTick Starter above the cards and click one."); }
                for d in cards {
                    let kind = d.trigger.map(|t| format!(", {}", t.label())).unwrap_or_default();
                    let r = ui.selectable_label(now.is_some_and(|x| x.id == d.id), format!("{}  ({}{})", drawable(&d.name), number_or_site(&d.id), kind));
                    if r.hovered() { *hovered = Some(d.id.clone()); }
                    if r.clicked() { choice = Some(Some(d)); }
                }
                if now.is_some() && ui.selectable_label(false, "None: ask me every game").clicked() { choice = Some(None); }
            });
            match choice {
                Some(Some(d)) => state.set_starter(d),
                Some(None) => state.current.starter = None,
                None => {}
            }
        });
    });
    ui.add_space(6.0);
}

/// One part of the deck: every card once, with its number of copies, lowest grade first.
fn draw_section(ui: &mut Ui, title: &str, list: &mut Vec<String>, db: &CardDb, starter: Option<&String>, hovered: &mut Option<String>) {
    ui.label(RichText::new(format!("{} ({})", title, list.len())).strong().color(GOLD));
    let mut counts: BTreeMap<(i32, String, Option<Series>, String), usize> = BTreeMap::new();
    for id in list.iter() {
        let (g, name, series) = db.get(id).map(|d| (d.grade, d.name.clone(), d.series)).unwrap_or((0, id.clone(), None));
        *counts.entry((g, name, series, id.clone())).or_insert(0) += 1;
    }
    let mut remove_one: Option<String> = None;
    for ((g, name, series, id), n) in counts {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if ui.small_button("-").on_hover_text("Take one copy out").clicked() {
                remove_one = Some(id.clone());
            }
            ui.label(RichText::new(format!("{}x", n)).size(16.0).strong().color(Color32::WHITE));
            if starter == Some(&id) {
                let (r, resp) = ui.allocate_exact_size(Vec2::splat(15.0), egui::Sense::hover());
                crate::ui::theme::star(ui.painter(), r.center(), 7.5, GOLD, Color32::from_rgb(90, 60, 0));
                resp.on_hover_text("The starter vanguard");
            }
            ui.label(RichText::new(format!("G{}", g)).strong().color(GRADE_COLORS[g.clamp(0, 4) as usize]));
            if let Some(s) = series {
                let (r, _) = ui.allocate_exact_size(SERIES_PILL, egui::Sense::hover());
                series_pill(ui.painter(), r, s);
            }
            let resp = ui.add(egui::Label::new(RichText::new(drawable(&name))).truncate().sense(egui::Sense::hover()));
            if resp.hovered() {
                *hovered = Some(id);
            }
        });
    }
    if let Some(pos) = remove_one.and_then(|rm| list.iter().position(|x| *x == rm)) {
        list.remove(pos);
    }
    ui.add_space(6.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// "Search result is capped at like 26 results": 28 tiles fit the window, and nothing said that
    /// the list went on.
    #[test]
    fn the_grid_says_how_far_the_list_goes() {
        let row = TILE.y + 8.0;
        let says = |offset: f32, height: f32, cols: usize, n: usize| { let p = in_view(offset, height, cols, n); (p.clone(), part_text(&p, n)) };
        assert_eq!(says(0.0, 620.0, 7, 71), (0..21, "Card 1 to 21 of 71".into()), "a sliver of the fourth row does not count");
        assert_eq!(says(row * 3.0, 620.0, 7, 71), (21..42, "Card 22 to 42 of 71".into()));
        assert_eq!(says(row * 11.0 - 620.0, 620.0, 7, 71).0.end, 71);
        assert_eq!(says(0.0, 620.0, 7, 21), (0..21, "These are all.".into()));
        assert_eq!(says(row * 10.0, 200.0, 7, 71), (70..71, "Card 71 of 71, the end of the list".into()));
        assert_eq!(says(0.0, 620.0, 7, 0).0, 0..0);
        // paging down never leaves a card out
        let (mut y, mut next) = (0.0, 0);
        while next < 71 {
            let p = in_view(y, 620.0, 7, 71);
            assert!(p.start <= next && p.end > next, "{p:?} after {next}");
            next = p.end;
            y = (y + p.len().div_ceil(7) as f32 * row).min(11.0 * row - 8.0 - 620.0);
        }
    }

    #[test]
    fn premium_has_no_ride_deck() {
        let ids = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let deck = DeckList { name: "x".into(), format: Format::Standard, ride: ids(&["FE-001", "FE-002"]), main: ids(&["FE-002", "FE-005"]), g: Vec::new(), starter: None };
        let db = CardDb { cards: crate::cards::demo::all_demo_cards().into_iter().map(|c| (c.id.clone(), c)).collect() };
        let mut s = DeckBuilderState::new(deck);
        s.target_section = 1;
        s.current.format = Format::Premium;
        s.format_changed(&db);
        assert_eq!((s.current.main.len(), s.current.ride.len(), s.target_section), (4, 0, 0));
        assert_eq!(s.current.starter().map(|x| x.as_str()), Some("FE-001"), "its grade 0 still is the first vanguard");
        s.add_card("FE-003", 1, &db);
        assert_eq!((s.current.main.len(), s.current.ride.len()), (5, 0));
        // back again: the same cards, and what was added stays where it was put
        s.current.format = Format::Standard;
        s.format_changed(&db);
        assert_eq!((&s.current.ride, &s.current.main), (&ids(&["FE-001", "FE-002"]), &ids(&["FE-002", "FE-005", "FE-003"])));
        // a deck saved when Premium decks still had one
        s.open_deck(DeckList { name: "old".into(), format: Format::Premium, ride: ids(&["FE-001"]), main: ids(&["FE-005"]), g: Vec::new(), starter: None }, &db);
        assert_eq!((s.current.main.len(), s.current.ride.len()), (2, 0));
        s.new_deck();
        assert_eq!((s.current.format, s.target_section), (Format::Premium, 0));
    }

    #[test]
    fn a_grade_0_can_be_the_starter() {
        let db = CardDb { cards: crate::cards::demo::all_demo_cards().into_iter().map(|c| (c.id.clone(), c)).collect() };
        let look = |s: &DeckBuilderState| (s.current.starter().cloned().unwrap_or_default(), s.current.main.join(" "), s.target_section);
        let is = |starter: &str, main: &str| (starter.to_string(), main.to_string(), 0);
        let mut s = DeckBuilderState::new(DeckList::empty(Format::Premium));
        assert_eq!(look(&s), is("", ""));
        // a click on a card puts it into the main deck, and the next click adds cards again
        s.target_section = 3;
        s.click(&Found::Saved("SF-001".into()), &db);
        assert_eq!(look(&s), is("SF-001", "SF-001"));
        s.click(&Found::Saved("SF-001".into()), &db);
        assert_eq!(look(&s), is("SF-001", "SF-001 SF-001"));
        // only a grade 0 unit can be it
        s.target_section = 3;
        for id in ["SF-004", "SF-G01"] {
            s.click(&Found::Saved(id.into()), &db);
            assert!(s.status_msg.contains("is a grade 0 unit, and"), "{}", s.status_msg);
        }
        assert_eq!((look(&s).1.as_str(), s.current.g.len(), s.target_section), ("SF-001 SF-001", 0, 3));
        // another one, from the list of those in the deck
        s.add_card("SF-012", 0, &db);
        s.set_starter(&db.cards["SF-012"]);
        assert_eq!(look(&s), is("SF-012", "SF-001 SF-001 SF-012"));
        // Standard has the ride deck for that; back in Premium it is there again
        s.target_section = 3;
        s.current.format = Format::Standard;
        s.format_changed(&db);
        assert_eq!(look(&s), is("", "SF-001 SF-001 SF-012"));
        s.current.format = Format::Premium;
        s.format_changed(&db);
        assert_eq!(look(&s), is("SF-012", "SF-001 SF-001 SF-012"));
        // it is part of the deck: changing it is a change to save
        let saved = s.current.clone();
        assert!(!unsaved(&s.current, std::slice::from_ref(&saved)));
        s.current.starter = None;
        assert!(unsaved(&s.current, &[saved]));
    }

    /// Cards that are not saved, and other saved decks, are only lost if the player says so.
    #[test]
    fn asks_before_a_deck_is_lost() {
        let db = CardDb { cards: crate::cards::demo::all_demo_cards().into_iter().map(|c| (c.id.clone(), c)).collect() };
        let deck = |name: &str, card: &str| DeckList { name: name.into(), main: vec![card.into()], ..DeckList::empty(Format::Standard) };
        let mut saved = vec![deck("A", "FE-005"), deck("B", "FE-006")];
        let mut s = DeckBuilderState::new(DeckList::empty(Format::Standard));
        s.enter(Format::Standard, Some(saved[0].clone()), &saved, &db);
        // nothing has changed: no question
        s.leave(Next::Open(saved[1].clone()), &saved, &db);
        assert!(s.ask.is_none() && s.current.name == "B" && s.opened.is_some());
        s.add_card("FE-007", 0, &db);
        s.leave(Next::New, &saved, &db);
        assert!(matches!(s.ask, Some(Ask::Leave(Next::New))) && s.current.main.len() == 2, "it is still open");
        s.go(Next::New, &saved, &db);
        assert!(s.current.is_empty() && s.opened.is_none());
        // a new deck with the name of a saved one, and one without a name
        s.add_card("FE-007", 0, &db);
        s.current.name = " A ".into();
        s.save(Next::Stay, false, &mut saved, &db);
        assert!(matches!(s.ask, Some(Ask::Replace(Next::Stay))) && saved.len() == 2);
        assert_eq!(s.free_name(&saved), "A 2");
        s.ask = None;
        s.current.name = "  ".into();
        s.save(Next::Stay, false, &mut saved, &db);
        assert!(s.ask.is_none() && s.status_msg.contains("name first"), "{}", s.status_msg);
        // the Premium deck of that name is another one
        s.current.name = "A".into();
        assert!(!DeckList { format: Format::Premium, ..s.current.clone() }.is(&saved[0]));
    }

    #[test]
    fn says_when_a_deck_is_full() {
        let db = CardDb { cards: crate::cards::demo::all_demo_cards().into_iter().map(|c| (c.id.clone(), c)).collect() };
        let mut s = DeckBuilderState::new(DeckList::empty(Format::Premium));
        for _ in 0..MAIN_MOST { s.add_card("SF-001", 0, &db); }
        s.status_msg.clear();
        s.add_card("SF-001", 0, &db);
        assert_eq!((s.current.main.len(), s.status_msg.ends_with("was not added: the main deck has 60 cards already.")), (60, true), "{}", s.status_msg);
        for _ in 0..G_MOST + 1 { s.add_card("SF-G01", 0, &db); }
        assert_eq!((s.current.g.len(), s.status_msg.ends_with("the G deck has 16 cards already.")), (16, true), "{}", s.status_msg);
    }

    #[test]
    fn opens_in_the_format_of_the_lobby() {
        let ids = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let db = CardDb { cards: crate::cards::demo::all_demo_cards().into_iter().map(|c| (c.id.clone(), c)).collect() };
        let look = |s: &DeckBuilderState| (s.current.name.clone(), s.current.format, s.current.ride.len(), s.current.main.len(), s.target_section);
        let new = |format, section| ("New Deck".to_string(), format, 0, 0, section);
        // the game starts with an empty deck, and Premium has no ride deck
        let mut s = DeckBuilderState::new(DeckList::empty(Format::Standard));
        assert_eq!(look(&s), new(Format::Standard, 1));
        s.enter(Format::Premium, None, &[], &db);
        assert_eq!(look(&s), new(Format::Premium, 0));
        // the same with a sample deck of the other format on the table
        s.open_deck(crate::engine::decks::preset_decks().remove(0), &db);
        assert_eq!(s.current.ride.len(), 4);
        s.enter(Format::Premium, None, &[], &db);
        assert_eq!(look(&s), new(Format::Premium, 0));
        // cards that are not saved wait for their format
        s.enter(Format::Standard, None, &[], &db);
        s.current.name = "Mine".into();
        s.add_card("FE-001", 1, &db);
        assert!(s.has_unsaved(&[]));
        let mine = s.current.clone();
        s.enter(Format::Premium, None, &[], &db);
        assert_eq!(look(&s), new(Format::Premium, 0));
        assert!(s.has_unsaved(&[]) && !s.has_unsaved(std::slice::from_ref(&mine)));
        s.enter(Format::Standard, None, &[], &db);
        assert_eq!((&s.current, s.aside.len()), (&mine, 0));
        // the own deck chosen in the lobby is opened, but not over cards that are not saved
        let other = DeckList { name: "Other".into(), format: Format::Standard, ride: ids(&["FE-001"]), main: ids(&["FE-005"]), g: Vec::new(), starter: None };
        s.enter(Format::Standard, Some(other.clone()), std::slice::from_ref(&other), &db);
        assert_eq!(s.current, mine);
        assert!(s.status_msg.contains("\"Mine\" is still open"), "{}", s.status_msg);
        s.enter(Format::Standard, Some(other.clone()), &[other.clone(), mine], &db);
        assert_eq!(s.current, other);
    }

    #[test]
    fn says_which_printing_is_in_the_deck() {
        let deck = DeckList { name: "x".into(), format: Format::Premium, ride: Vec::new(), main: vec!["TD12/005EN".into(); 3], g: Vec::new(), starter: None };
        let mut s = DeckBuilderState::new(deck);
        s.index = Arc::new(crate::cards::index::shipped_index());
        let db = CardDb { cards: Default::default() };
        assert_eq!(s.in_deck("TD12/005EN", &db), "3x TD12/005EN");
        assert_eq!(s.in_deck("BT08/010EN", &db), "3x TD12/005EN", "the same card in another set");
        assert_eq!(s.in_deck("V-EB02/005EN", &db), "", "another card of that name");
        // all printings of a card stand together, the first series first
        s.view = View::All;
        s.search_query = "daidragon".into();
        s.update_found(&db);
        let ids: Vec<&str> = s.found.iter().filter_map(|f| s.listed(f)).map(|c| c.record.id.as_str()).collect();
        assert_eq!(ids, ["BT08/010EN", "TD12/005EN", "D-VS03/046EN", "V-EB02/005EN", "DZ-BT03/069EN", "DZ-BT03/FR24EN"]);
    }
}
