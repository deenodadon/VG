use crate::cards::{CardDb, CardDef, CardType, Format, TriggerType};
use crate::engine::decks::{delete_deck, export_deck_text, parse_deck_text, save_deck, validate_deck, DeckList};
use crate::scraper::online::{start_import, start_search, Cursor, OnlineEvent, OnlineHit, OnlineQuery, Source};
use crate::scraper::{extract_cardnos_from_text, start_scrape, ScrapeEvent, ScrapeJob};
use crate::ui::card_inspector::{draw_card_inspector_def, drawable};
use crate::ui::deck_filter::{copies, grade_table, most_copies, DeckFilter, BAR_H, GRADE_COLORS};
use crate::ui::textures::TextureCache;
use egui::{Color32, RichText, ScrollArea, Ui, Vec2};
use std::collections::BTreeMap;
use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, Sender};

pub struct DeckBuilderState {
    pub current: DeckList,
    pub selected_card_id: Option<String>,
    pub search_query: String,
    pub filter: DeckFilter,
    pub only_triggers: bool,
    pub only_g_units: bool,
    pub status_msg: String,
    pub target_section: usize, // 0 = Main, 1 = Ride, 2 = G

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

    /// which cards the library shows: 0 your downloaded cards, 1 the cards in
    /// this deck (opening a preset deck shows its built-in cards this way)
    pub library_view: usize,

    // Find cards online by name
    pub online_open: bool,
    pub online_query: String,
    pub online_source: usize, // 0 official, 1 vanguardcard.io, 2 wiki, 3 all
    pub online_rx: Option<Receiver<OnlineEvent>>,
    pub online_hits: Vec<OnlineHit>,
    /// the search the results came from, and where it goes on
    online_asked: (Vec<Source>, OnlineQuery),
    online_more: Option<Cursor>,
    pub online_msg: String,
    pub import_rxs: Vec<Receiver<OnlineEvent>>,
    /// a search result being hovered, shown in the inspector
    pub preview: Option<crate::cards::CardDef>,
    /// pictures of search results, downloaded when first hovered
    pub preview_pics: HashMap<String, Option<String>>,
    pic_tx: Sender<(String, Option<String>)>,
    pic_rx: Receiver<(String, Option<String>)>,
}

impl DeckBuilderState {
    pub fn new(initial: DeckList) -> Self {
        let (pic_tx, pic_rx) = mpsc::channel();
        DeckBuilderState {
            current: initial,
            selected_card_id: None,
            search_query: String::new(),
            filter: DeckFilter::default(),
            only_triggers: false,
            only_g_units: false,
            status_msg: String::new(),
            target_section: 0,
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
            library_view: 0,
            online_open: false,
            online_query: String::new(),
            online_source: 0,
            online_rx: None,
            online_hits: Vec::new(),
            online_asked: Default::default(),
            online_more: None,
            online_msg: String::new(),
            import_rxs: Vec::new(),
            preview: None,
            preview_pics: HashMap::new(),
            pic_tx,
            pic_rx,
        }
    }

    /// Download a search result's picture in the background (once).
    fn want_picture(&mut self, id: &str, url: &str) {
        if url.is_empty() || self.preview_pics.contains_key(id) {
            return;
        }
        self.preview_pics.insert(id.to_string(), None);
        let (id, url, tx) = (id.to_string(), url.to_string(), self.pic_tx.clone());
        std::thread::spawn(move || {
            let agent = crate::scraper::online::agent();
            let path = crate::scraper::download_image(&agent, &url, &id).ok();
            let _ = tx.send((id, path));
        });
    }

    /// Start an empty deck in the current format.
    pub fn new_deck(&mut self) {
        self.current = DeckList {
            name: "New Deck".into(),
            format: self.current.format,
            ride: Vec::new(),
            main: Vec::new(),
            g: Vec::new(),
        };
        self.target_section = if self.current.format == Format::Standard { 1 } else { 0 };
        self.library_view = 0;
        self.status_msg = "New empty deck — add cards from the library or find them online.".into();
    }

    fn run_online_search(&mut self, db: &CardDb) {
        let q = self.filter.online_query(&self.online_query, db);
        if q.is_empty() || self.online_rx.is_some() {
            return;
        }
        let sources = match self.online_source {
            0 => vec![Source::Official],
            1 => vec![Source::VanguardCardIo],
            2 => vec![Source::Wiki],
            _ => Source::ALL.to_vec(),
        };
        if q.name.is_empty() && !sources.contains(&Source::Official) {
            self.online_msg = "Type a name, or choose the official site to look cards up by filters alone.".into();
            return;
        }
        self.online_msg = "Searching…".into();
        self.online_hits.clear();
        self.online_more = None;
        self.online_asked = (sources.clone(), q.clone());
        self.online_rx = Some(start_search(sources, q, Cursor::default()));
    }

    fn load_more(&mut self) {
        let Some(from) = self.online_more.take() else { return };
        self.online_rx = Some(start_search(vec![Source::Official], self.online_asked.1.clone(), from));
    }

    pub fn poll_online(&mut self, db: &mut CardDb) {
        while let Ok((id, path)) = self.pic_rx.try_recv() {
            // keep a failed download as "no picture" so it is not retried every frame
            self.preview_pics.insert(id, Some(path.unwrap_or_default()));
        }
        if let Some(rx) = &self.online_rx {
            if let Ok(OnlineEvent::Results(mut hits, problems, more)) = rx.try_recv() {
                // the other sites search by name only; they do not say which set a card is from
                let q = &self.online_asked.1;
                let f = DeckFilter::of(q);
                hits.retain(|h| h.source == Source::Official || q.sets.is_none() && f.fits_parts(&h.record.nation, &h.record.clan, h.record.grade));
                let mut all = std::mem::take(&mut self.online_hits);
                for h in hits {
                    if !all.iter().any(|x| x.record.id == h.record.id) { all.push(h); }
                }
                let hits = all;
                self.online_more = more;
                self.online_msg = if hits.is_empty() && more.is_some() {
                    "Nothing yet, but there are more cards to look through.".to_string()
                } else if hits.is_empty() {
                    "No cards found.".to_string()
                } else {
                    format!("{} card(s) found{} — hover for details", hits.len(), if more.is_some() { " so far" } else { "" })
                };
                if q.sets.is_some() && self.online_asked.0 != [Source::Official] {
                    self.online_msg.push_str("  (only the official site can be searched by set)");
                }
                if !problems.is_empty() {
                    self.online_msg.push_str(&format!("  ({})", problems.join("; ")));
                }
                self.online_hits = hits;
                self.online_rx = None;
            }
        }
        let mut still = Vec::new();
        for rx in std::mem::take(&mut self.import_rxs) {
            let mut finished = false;
            while let Ok(ev) = rx.try_recv() {
                match ev {
                    OnlineEvent::Imported { record, add_to_deck } => {
                        let id = record.id.clone();
                        let name = record.name.clone();
                        let def = crate::cards::CardDef::from_record(record);
                        db.cards.insert(def.id.clone(), def);
                        if add_to_deck {
                            self.add_card(&id, db);
                            self.status_msg = format!("Added {} to the deck.", name);
                        } else {
                            self.status_msg = format!("Saved {} to your library.", name);
                        }
                        finished = true;
                    }
                    OnlineEvent::Failed(e) => {
                        self.status_msg = e;
                    }
                    OnlineEvent::Results(..) => {}
                }
            }
            if !finished {
                still.push(rx);
            }
        }
        self.import_rxs = still;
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

    pub fn add_card(&mut self, id: &str, db: &CardDb) {
        let Some(def) = db.get(id) else { return; };
        if def.card_type == CardType::G {
            if self.current.g.len() < 16 {
                self.current.g.push(id.into());
            }
            return;
        }
        match self.target_section {
            1 => self.current.ride.push(id.into()),
            2 => {
                if self.current.g.len() < 16 {
                    self.current.g.push(id.into());
                }
            }
            _ => {
                if self.current.main.len() < 60 {
                    self.current.main.push(id.into());
                }
            }
        }
    }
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
    state.poll_online(db);
    state.preview = None;
    if state.online_rx.is_some() || !state.import_rxs.is_empty() || state.preview_pics.values().any(|p| p.is_none()) {
        ctx.request_repaint_after(std::time::Duration::from_millis(150));
    }

    // Top bar; in a small window it takes two lines
    let line_h = std::mem::replace(&mut ui.spacing_mut().interact_size.y, BAR_H);
    ui.horizontal_wrapped(|ui| {
        if ui.button(RichText::new("Back to Lobby").strong()).clicked() {
            *go_back = true;
        }
        ui.separator();
        ui.heading(RichText::new("DECK BUILDER").color(crate::ui::theme::ICE));
        ui.separator();
        if ui.button(RichText::new("+ New Deck").strong().color(Color32::from_rgb(255, 225, 130))).on_hover_text("Start an empty deck from scratch").clicked() {
            state.new_deck();
        }
        ui.label("Deck Name:");
        ui.add(egui::TextEdit::singleline(&mut state.current.name).desired_width(180.0));
        egui::ComboBox::from_id_salt("db_fmt")
            .selected_text(state.current.format.label())
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut state.current.format, Format::Standard, "Standard");
                ui.selectable_value(&mut state.current.format, Format::Premium, "Premium");
            });
        if ui.button(RichText::new("💾 Save").color(Color32::from_rgb(130, 255, 160))).clicked() {
            match save_deck(&state.current) {
                Ok(p) => {
                    state.status_msg = format!("Saved to {}", p);
                    *custom_decks = crate::engine::decks::load_custom_decks();
                }
                Err(e) => state.status_msg = format!("Save error: {}", e),
            }
        }
        if ui.button("📋 Import / Export").clicked() {
            state.text_io_open = !state.text_io_open;
            if state.text_io_open {
                state.text_io_buf = export_deck_text(&state.current);
            }
        }
        if ui.button(RichText::new("🔎 Find Cards Online").color(Color32::from_rgb(150, 235, 180))).on_hover_text("Search the official site, vanguardcard.io or the Vanguard Wiki by card name").clicked() {
            state.online_open = !state.online_open;
        }
        let scraper_label = if state.scrape_rx.is_some() { "🌐 Scraping..." } else { "🌐 Import a Set" };
        if ui.button(RichText::new(scraper_label).color(Color32::from_rgb(120, 215, 255))).clicked() {
            state.scraper_open = !state.scraper_open;
        }
        if !state.status_msg.is_empty() {
            ui.label(RichText::new(&state.status_msg).small().color(Color32::from_rgb(255, 225, 130)));
        }
    });
    ui.spacing_mut().interact_size.y = line_h;
    ui.separator();
    ui.scope(|ui| state.filter.bar(ui, db));
    ui.separator();

    // Find cards online by name and by the filters above
    if state.online_open {
        egui::Frame::NONE
            .fill(Color32::from_rgb(16, 30, 30))
            .stroke(egui::Stroke::new(1.5, Color32::from_rgb(90, 210, 150)))
            .corner_radius(6.0)
            .inner_margin(10.0)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Find cards online").strong().color(Color32::from_rgb(150, 235, 180)));
                    let r = ui.add(egui::TextEdit::singleline(&mut state.online_query).desired_width(260.0).hint_text(if state.filter.is_empty() { "Name, e.g. Blaster Blade" } else { "Name (or leave empty)" }));
                    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    let labels = ["Official site", "vanguardcard.io", "Vanguard Wiki", "All three"];
                    egui::ComboBox::from_id_salt("online_src")
                        .selected_text(labels[state.online_source.min(3)])
                        .show_ui(ui, |ui| {
                            for (i, l) in labels.iter().enumerate() {
                                ui.selectable_value(&mut state.online_source, i, *l);
                            }
                        });
                    let busy = state.online_rx.is_some();
                    if (ui.add_enabled(!busy, egui::Button::new(RichText::new("Search").strong())).clicked() || enter) && !busy {
                        state.run_online_search(db);
                    }
                    if busy {
                        ui.spinner();
                    } else if state.online_more.is_some() && ui.button("Load more").clicked() {
                        state.load_more();
                    }
                    if !state.filter.is_empty() {
                        ui.label(RichText::new("uses the filters above").small().color(crate::ui::theme::CYAN_SOFT));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Close").clicked() {
                            state.online_open = false;
                        }
                    });
                });
                if !state.online_msg.is_empty() {
                    ui.label(RichText::new(&state.online_msg).small().color(Color32::from_rgb(190, 215, 200)));
                }
                if !state.online_hits.is_empty() {
                    ui.label(RichText::new(format!("\"Add to deck\" puts one copy in the {} — choose the section under the search box below.", ["Main Deck", "Ride Deck", "G Deck"][state.target_section.min(2)])).small().weak());
                    let mut action: Option<(usize, bool)> = None;
                    let mut hovered: Option<(usize, egui::Rect)> = None;
                    ScrollArea::vertical().id_salt("online_hits").max_height(230.0).show(ui, |ui| {
                        let have = copies(&state.current, db);
                        for (i, h) in state.online_hits.iter().enumerate() {
                            let r = &h.record;
                            let owned = db.get(&r.id).is_some();
                            let row = ui.horizontal(|ui| {
                                if ui.small_button("+ Add to deck").clicked() {
                                    action = Some((i, true));
                                }
                                if !owned && ui.small_button("Save").on_hover_text("Save to your library without adding it").clicked() {
                                    action = Some((i, false));
                                }
                                if !h.era.is_empty() {
                                    ui.label(RichText::new(&h.era).small().color(Color32::from_rgb(255, 205, 110)));
                                }
                                ui.label(RichText::new(&r.name).strong().color(Color32::WHITE));
                                let trig = r.trigger.map(|t| format!(" • {}", t.label())).unwrap_or_default();
                                ui.label(RichText::new(format!("G{} • {} • {}{}", r.grade, r.power, if r.clan.is_empty() { &r.nation } else { &r.clan }, trig)).small().color(Color32::from_rgb(160, 195, 235)));
                                ui.label(RichText::new(format!("{} · {}", r.id, h.source.label())).small().weak());
                                if let Some(n) = have.get(&r.name) {
                                    ui.label(RichText::new(format!("{}x in deck", n)).small().strong().color(Color32::from_rgb(255, 215, 100)));
                                }
                                if owned {
                                    ui.label(RichText::new("in library").small().color(Color32::from_rgb(130, 255, 160)));
                                }
                            });
                            if ui.rect_contains_pointer(row.response.rect) {
                                hovered = Some((i, row.response.rect));
                            }
                        }
                    });
                    // card panel beside the hovered result: picture and effect
                    if let Some((i, row_rect)) = hovered {
                        let rec = state.online_hits[i].record.clone();
                        let owned_pic = db.get(&rec.id).map(|d| d.image.clone()).filter(|p| !p.is_empty() && !p.starts_with("http"));
                        if owned_pic.is_none() {
                            state.want_picture(&rec.id, &rec.image);
                        }
                        let pic = owned_pic.or_else(|| state.preview_pics.get(&rec.id).cloned().flatten());
                        let loading = pic.is_none() && !rec.image.is_empty();
                        let mut def = crate::cards::CardDef::from_record(rec);
                        def.image = pic.unwrap_or_default();
                        state.preview = Some(def.clone());

                        let screen = ctx.screen_rect();
                        let pointer = ctx.pointer_hover_pos().unwrap_or(row_rect.center());
                        let w = 620.0;
                        let h = 380.0;
                        let x = if pointer.x + 40.0 + w < screen.right() { pointer.x + 40.0 } else { (pointer.x - 40.0 - w).max(screen.left()) };
                        let y = (pointer.y + 24.0).min(screen.bottom() - h).max(screen.top() + 4.0);
                        egui::Area::new(egui::Id::new("online_card_panel"))
                            .order(egui::Order::Tooltip)
                            .fixed_pos(egui::pos2(x, y))
                            .interactable(false)
                            .show(ctx, |ui| {
                                egui::Frame::NONE
                                    .fill(Color32::from_rgb(14, 18, 32))
                                    .stroke(egui::Stroke::new(1.5, Color32::from_rgb(90, 210, 150)))
                                    .corner_radius(8.0)
                                    .inner_margin(10.0)
                                    .show(ui, |ui| {
                                        crate::ui::card_inspector::draw_card_popup(ui, &def, textures, ctx, loading);
                                    });
                            });
                    }
                    if let Some((i, add)) = action {
                        let hit = state.online_hits[i].clone();
                        if db.get(&hit.record.id).is_some() && add {
                            let id = hit.record.id.clone();
                            state.add_card(&id, db);
                            state.status_msg = format!("Added {} to the deck.", hit.record.name);
                        } else {
                            state.status_msg = format!("Downloading {}…", hit.record.name);
                            state.import_rxs.push(start_import(hit, add));
                        }
                    }
                }
            });
        ui.add_space(6.0);
    }

    // Scraper drawer
    if state.scraper_open {
        egui::Frame::NONE
            .fill(Color32::from_rgb(18, 26, 44))
            .stroke(egui::Stroke::new(1.5, Color32::from_rgb(80, 175, 255)))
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
            .fill(Color32::from_rgb(20, 22, 36))
            .stroke(egui::Stroke::new(1.0, Color32::from_rgb(130, 140, 190)))
            .corner_radius(6.0)
            .inner_margin(8.0)
            .show(ui, |ui| {
                ui.add(egui::TextEdit::multiline(&mut state.text_io_buf).desired_rows(5).desired_width(f32::INFINITY));
                ui.horizontal(|ui| {
                    if ui.button("Apply Text to Deck").clicked() {
                        let (parsed, errs) = parse_deck_text(&state.current.name, state.current.format, &state.text_io_buf, db);
                        state.current = parsed;
                        state.status_msg = if errs.is_empty() { "Deck imported!".into() } else { errs.join("; ") };
                    }
                    if ui.button("Close").clicked() {
                        state.text_io_open = false;
                    }
                });
            });
        ui.add_space(6.0);
    }

    // Main 3-column layout: Inspector | Card Library | Deck Lists
    let total_h = ui.available_height();
    ui.horizontal_top(|ui| {
        // Left: Card Inspector + Saved Decks
        ui.allocate_ui_with_layout(Vec2::new(240.0, total_h), egui::Layout::top_down(egui::Align::Min), |ui| {
            if let Some(def) = state.preview.clone() {
                draw_card_inspector_def(ui, &def, textures, ctx);
            } else if let Some(ref id) = state.selected_card_id.clone() {
                if let Some(def) = db.get(id) {
                    draw_card_inspector_def(ui, def, textures, ctx);
                }
            } else {
                ui.label(RichText::new("Select or hover a card to inspect its artwork and effects.").weak());
            }
            ui.separator();
            ui.label(RichText::new("Saved & Preset Decks").strong());
            ScrollArea::vertical().id_salt("saved_decks").max_height(180.0).show(ui, |ui| {
                for pr in crate::engine::decks::preset_decks() {
                    if ui.selectable_label(state.current.name == pr.name, format!("[{}] {}", pr.format.label(), pr.name)).clicked() {
                        state.current = pr;
                        state.library_view = 1;
                    }
                }
                for cd in custom_decks.clone() {
                    ui.horizontal(|ui| {
                        if ui.selectable_label(state.current.name == cd.name, format!("* {}", cd.name)).clicked() {
                            state.current = cd.clone();
                            state.library_view = 1;
                        }
                        if ui.small_button("🗑").clicked() {
                            let _ = delete_deck(&cd.name);
                            *custom_decks = crate::engine::decks::load_custom_decks();
                        }
                    });
                }
            });
        });

        ui.separator();

        // Middle: Card Library Search
        let mid_w = (ui.available_width() - 310.0).max(260.0);
        ui.allocate_ui_with_layout(Vec2::new(mid_w, total_h), egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.horizontal(|ui| {
                ui.label("Search:");
                ui.add(egui::TextEdit::singleline(&mut state.search_query).desired_width(160.0).hint_text("Name, id, nation, text..."));
                ui.checkbox(&mut state.only_triggers, "Triggers");
                ui.checkbox(&mut state.only_g_units, "G Units");
            });
            ui.horizontal(|ui| {
                ui.label(RichText::new("Show:").small());
                ui.radio_value(&mut state.library_view, 0, "My cards").on_hover_text("Cards you downloaded");
                ui.radio_value(&mut state.library_view, 1, "This deck").on_hover_text("The cards in the deck you are editing");
            });
            ui.horizontal(|ui| {
                ui.label(RichText::new("Add to:").small());
                ui.radio_value(&mut state.target_section, 0, "Main Deck");
                ui.radio_value(&mut state.target_section, 1, "Ride Deck");
                ui.radio_value(&mut state.target_section, 2, "G Deck");
            });
            ui.separator();

            let q = state.search_query.to_lowercase();
            let codes = state.filter.range_codes(db);
            let mut no_set = 0;
            let filtered: Vec<_> = db
                .all_deckable()
                .into_iter()
                .filter(|c| {
                    match state.library_view {
                        0 if !c.imported => return false,
                        1 if !(state.current.main.contains(&c.id) || state.current.ride.contains(&c.id) || state.current.g.contains(&c.id)) => return false,
                        _ => {}
                    }
                    if !state.filter.fits(c, codes.as_ref()) {
                        no_set += usize::from(codes.is_some() && crate::cards::sets::code_of(&c.id).is_none() && state.filter.fits(c, None));
                        return false;
                    }
                    if state.only_triggers && c.trigger.is_none() { return false; }
                    if state.only_g_units && c.card_type != CardType::G { return false; }
                    if !q.is_empty() {
                        let hay = format!("{} {} {} {} {}", c.name, c.id, c.nation, c.clan, c.text).to_lowercase();
                        if !hay.contains(&q) { return false; }
                    }
                    true
                })
                .map(|c| c.id.clone())
                .collect();

            if filtered.is_empty() && state.library_view == 0 && state.search_query.is_empty() && state.filter.is_empty() && !state.only_triggers && !state.only_g_units {
                ui.add_space(20.0);
                ui.label(RichText::new("No cards yet.").strong().color(Color32::from_rgb(255, 225, 130)));
                ui.label("Use Find Cards Online (top bar) to look cards up by name and add them, or open a preset deck on the left to see its cards.");
            } else {
                let mut line = format!("{} card{} found — click to add", filtered.len(), if filtered.len() == 1 { "" } else { "s" });
                if no_set > 0 { line.push_str(&format!(" ({} more without a set number)", no_set)); }
                ui.label(RichText::new(line).small().weak());
                if filtered.is_empty() && state.library_view == 0 && !state.filter.is_empty() {
                    ui.add_space(12.0);
                    ui.label("None of your saved cards match. The official site may have some:");
                    if ui.button(RichText::new("Search online with these filters").strong()).clicked() && state.online_rx.is_none() {
                        state.online_open = true;
                        state.online_source = 0;
                        state.online_query = state.search_query.clone();
                        state.run_online_search(db);
                    }
                }
            }
            // only the rows in view are drawn, so a big library stays quick
            let have = copies(&state.current, db);
            let cols = (((ui.available_width() - 6.0) / (TILE.x + 8.0)).floor() as usize).max(1);
            ui.spacing_mut().item_spacing = Vec2::splat(8.0);
            ScrollArea::vertical().id_salt("card_lib_scroll").auto_shrink(false).show_rows(ui, TILE.y, filtered.len().div_ceil(cols), |ui, rows| {
                for row in rows {
                    ui.horizontal(|ui| {
                        for id in filtered.iter().skip(row * cols).take(cols) {
                            let Some(def) = db.get(id) else { continue };
                            let picked = state.selected_card_id.as_deref() == Some(id.as_str());
                            let resp = card_tile(ui, ctx, textures, def, have.get(&def.name).copied().unwrap_or(0), picked);
                            if resp.hovered() {
                                state.selected_card_id = Some(id.clone());
                            }
                            if resp.clicked() {
                                state.add_card(id, db);
                            }
                        }
                    });
                }
            });
        });

        ui.separator();

        // Right: Current Deck + Validation
        ui.allocate_ui_with_layout(Vec2::new(280.0, total_h), egui::Layout::top_down(egui::Align::Min), |ui| {
            let errs = validate_deck(&state.current, db);
            if errs.is_empty() {
                egui::Frame::NONE
                    .fill(Color32::from_rgb(20, 68, 38))
                    .corner_radius(5.0)
                    .inner_margin(6.0)
                    .show(ui, |ui| {
                        ui.label(RichText::new("Deck is LEGAL for ".to_string() + state.current.format.label()).strong().color(Color32::from_rgb(130, 255, 160)));
                    });
            } else {
                egui::Frame::NONE
                    .fill(Color32::from_rgb(72, 32, 22))
                    .corner_radius(5.0)
                    .inner_margin(6.0)
                    .show(ui, |ui| {
                        for e in &errs {
                            ui.label(RichText::new(format!("• {}", e)).small().color(Color32::from_rgb(255, 190, 130)));
                        }
                    });
            }
            ui.add_space(6.0);

            grade_table(ui, &state.current, db);
            ui.add_space(6.0);

            ScrollArea::vertical().id_salt("deck_list_scroll").auto_shrink(false).show(ui, |ui| {
                let mut hovered = None;
                draw_section(ui, "Ride Deck", &mut state.current.ride, db, &mut hovered);
                draw_section(ui, "Main Deck", &mut state.current.main, db, &mut hovered);
                draw_section(ui, "G Deck", &mut state.current.g, db, &mut hovered);
                if hovered.is_some() {
                    state.selected_card_id = hovered;
                }
            });
        });
    });
}

const TILE: Vec2 = Vec2::new(100.0, 178.0);

/// One card of the library: picture, name, grade, and how many copies the deck holds.
fn card_tile(ui: &mut Ui, ctx: &egui::Context, textures: &mut TextureCache, def: &CardDef, have: usize, picked: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(TILE, egui::Sense::click());
    let p = ui.painter();
    let edge = if picked { (2.0, Color32::from_rgb(255, 200, 70)) } else { (1.0, Color32::from_rgb(55, 70, 105)) };
    p.rect(rect, 5.0, Color32::from_rgb(20, 26, 44), edge, egui::StrokeKind::Inside);
    let pic = egui::Rect::from_min_size(rect.min + Vec2::new(9.0, 5.0), Vec2::new(82.0, 114.0));
    if let Some(tex) = textures.get_or_load(ctx, &def.id, &def.image) {
        p.image(tex.id(), pic, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
    } else {
        p.rect_filled(pic, 4.0, Color32::from_rgb(35, 45, 72));
        p.text(pic.center(), egui::Align2::CENTER_CENTER, format!("G{}", def.grade), egui::FontId::proportional(20.0), Color32::WHITE);
    }
    let mut job = egui::text::LayoutJob::simple(drawable(&def.name), egui::FontId::proportional(12.5), Color32::WHITE, TILE.x - 8.0);
    job.wrap.max_rows = 2;
    job.halign = egui::Align::Center;
    let name = p.layout_job(job);
    p.galley(egui::pos2(rect.center().x, pic.bottom() + 5.0), name, Color32::WHITE);
    let tag = match def.trigger {
        Some(TriggerType::Crit) => "CRIT",
        Some(TriggerType::Draw) => "DRAW",
        Some(TriggerType::Heal) => "HEAL",
        Some(TriggerType::Front) => "FRONT",
        Some(TriggerType::Stand) => "STAND",
        Some(TriggerType::Over) => "OVER",
        None => def.format_badge(),
    };
    p.text(rect.center_bottom() - Vec2::new(0.0, 5.0), egui::Align2::CENTER_BOTTOM, format!("G{} • {}", def.grade, tag), egui::FontId::proportional(11.0), Color32::from_rgb(160, 195, 235));
    if have > 0 {
        let most = most_copies(def);
        let badge = egui::Rect::from_min_size(pic.right_top() + Vec2::new(-34.0, -1.0), Vec2::new(40.0, 22.0));
        let fill = if have > most { Color32::from_rgb(190, 40, 40) } else if have == most { Color32::from_rgb(30, 130, 65) } else { Color32::from_rgb(20, 85, 135) };
        p.rect(badge, 6.0, fill, (1.0, Color32::WHITE), egui::StrokeKind::Inside);
        p.text(badge.center(), egui::Align2::CENTER_CENTER, format!("{}/{}", have, most), crate::ui::theme::display(16.0), Color32::WHITE);
    }
    resp
}

/// One part of the deck: every card once, with its number of copies, lowest grade first.
fn draw_section(ui: &mut Ui, title: &str, list: &mut Vec<String>, db: &CardDb, hovered: &mut Option<String>) {
    ui.label(RichText::new(format!("{} ({})", title, list.len())).strong().color(Color32::from_rgb(255, 215, 100)));
    let mut counts: BTreeMap<(i32, String, String), usize> = BTreeMap::new();
    for id in list.iter() {
        let (g, name) = db.get(id).map(|d| (d.grade, d.name.clone())).unwrap_or((0, id.clone()));
        *counts.entry((g, name, id.clone())).or_insert(0) += 1;
    }
    let mut remove_one: Option<String> = None;
    for ((g, name, id), n) in counts {
        ui.horizontal(|ui| {
            if ui.small_button("-").on_hover_text("Take one copy out").clicked() {
                remove_one = Some(id.clone());
            }
            ui.label(RichText::new(format!("{}x", n)).size(16.0).strong().color(Color32::WHITE));
            ui.label(RichText::new(format!("G{}", g)).strong().color(GRADE_COLORS[g.clamp(0, 4) as usize]));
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
