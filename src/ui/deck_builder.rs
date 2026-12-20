use crate::cards::{CardDb, CardType, Format, TriggerType};
use crate::engine::decks::{delete_deck, export_deck_text, parse_deck_text, save_deck, validate_deck, DeckList};
use crate::scraper::{extract_cardnos_from_text, start_scrape, ScrapeEvent, ScrapeJob};
use crate::ui::card_inspector::draw_card_inspector_def;
use crate::ui::textures::TextureCache;
use egui::{Color32, RichText, ScrollArea, Ui, Vec2};
use std::collections::BTreeMap;
use std::sync::mpsc::Receiver;

pub struct DeckBuilderState {
    pub current: DeckList,
    pub selected_card_id: Option<String>,
    pub search_query: String,
    pub grade_filter: Option<i32>,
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
}

impl DeckBuilderState {
    pub fn new(initial: DeckList) -> Self {
        DeckBuilderState {
            current: initial,
            selected_card_id: None,
            search_query: String::new(),
            grade_filter: None,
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

    // Top bar
    ui.horizontal(|ui| {
        if ui.button(RichText::new("← Back to Lobby").strong()).clicked() {
            *go_back = true;
        }
        ui.separator();
        ui.heading(RichText::new("DECK BUILDER").color(Color32::from_rgb(255, 215, 95)));
        ui.separator();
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
        if ui.button("📋 Text Import/Export").clicked() {
            state.text_io_open = !state.text_io_open;
            if state.text_io_open {
                state.text_io_buf = export_deck_text(&state.current);
            }
        }
        let scraper_label = if state.scrape_rx.is_some() { "🌐 Scraping..." } else { "🌐 Scrape Official Site" };
        if ui.button(RichText::new(scraper_label).color(Color32::from_rgb(120, 215, 255))).clicked() {
            state.scraper_open = !state.scraper_open;
        }
        if !state.status_msg.is_empty() {
            ui.label(RichText::new(&state.status_msg).small().color(Color32::from_rgb(255, 225, 130)));
        }
    });
    ui.separator();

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
            if let Some(ref id) = state.selected_card_id.clone() {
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
                    }
                }
                for cd in custom_decks.clone() {
                    ui.horizontal(|ui| {
                        if ui.selectable_label(state.current.name == cd.name, format!("★ {}", cd.name)).clicked() {
                            state.current = cd.clone();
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
                egui::ComboBox::from_id_salt("grade_f")
                    .selected_text(match state.grade_filter {
                        Some(g) => format!("G{}", g),
                        None => "All Grades".into(),
                    })
                    .width(95.0)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut state.grade_filter, None, "All Grades");
                        for g in 0..=4 {
                            ui.selectable_value(&mut state.grade_filter, Some(g), format!("Grade {}", g));
                        }
                    });
                ui.checkbox(&mut state.only_triggers, "Triggers");
                ui.checkbox(&mut state.only_g_units, "G Units");
            });
            ui.horizontal(|ui| {
                ui.label(RichText::new("Add to:").small());
                ui.radio_value(&mut state.target_section, 0, "Main Deck");
                ui.radio_value(&mut state.target_section, 1, "Ride Deck");
                ui.radio_value(&mut state.target_section, 2, "G Deck");
            });
            ui.separator();

            let q = state.search_query.to_lowercase();
            let filtered: Vec<_> = db
                .all_deckable()
                .into_iter()
                .filter(|c| {
                    if let Some(g) = state.grade_filter {
                        if c.grade != g { return false; }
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

            ui.label(RichText::new(format!("{} cards found — click to add", filtered.len())).small().weak());
            ScrollArea::vertical().id_salt("card_lib_scroll").show(ui, |ui| {
                let cols = ((mid_w / 106.0).floor() as usize).max(2);
                egui::Grid::new("lib_grid").spacing([8.0, 8.0]).show(ui, |ui| {
                    for (i, id) in filtered.iter().enumerate() {
                        if let Some(def) = db.get(id) {
                            let is_sel = state.selected_card_id.as_deref() == Some(id.as_str());
                            let frame = egui::Frame::NONE
                                .fill(Color32::from_rgb(20, 26, 44))
                                .stroke(egui::Stroke::new(if is_sel { 2.0 } else { 1.0 }, if is_sel { Color32::from_rgb(255, 200, 70) } else { Color32::from_rgb(55, 70, 105) }))
                                .corner_radius(5.0)
                                .inner_margin(4.0);
                            let resp = frame.show(ui, |ui| {
                                ui.set_width(92.0);
                                ui.vertical_centered(|ui| {
                                    if let Some(tex) = textures.get_or_load(ctx, &def.id, &def.image) {
                                        ui.image((tex.id(), Vec2::new(82.0, 114.0)));
                                    } else {
                                        let (r, _) = ui.allocate_exact_size(Vec2::new(82.0, 114.0), egui::Sense::hover());
                                        ui.painter().rect_filled(r, 4.0, Color32::from_rgb(35, 45, 72));
                                        ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, format!("G{}", def.grade), egui::FontId::proportional(20.0), Color32::WHITE);
                                    }
                                    ui.label(RichText::new(&def.name).small().color(Color32::WHITE));
                                    let tag = match def.trigger {
                                        Some(TriggerType::Crit) => "CRIT",
                                        Some(TriggerType::Draw) => "DRAW",
                                        Some(TriggerType::Heal) => "HEAL",
                                        Some(TriggerType::Front) => "FRONT",
                                        Some(TriggerType::Stand) => "STAND",
                                        Some(TriggerType::Over) => "OVER",
                                        None => def.format_badge(),
                                    };
                                    ui.label(RichText::new(format!("G{} • {}", def.grade, tag)).size(10.0).color(Color32::from_rgb(160, 195, 235)));
                                });
                            }).response.interact(egui::Sense::click());
                            if resp.hovered() {
                                state.selected_card_id = Some(id.clone());
                            }
                            if resp.clicked() {
                                state.add_card(id, db);
                            }
                        }
                        if (i + 1) % cols == 0 {
                            ui.end_row();
                        }
                    }
                });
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
                        ui.label(RichText::new("✓ Deck is LEGAL for ".to_string() + state.current.format.label()).strong().color(Color32::from_rgb(130, 255, 160)));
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

            ScrollArea::vertical().id_salt("deck_list_scroll").show(ui, |ui| {
                let mut draw_section = |title: &str, list: &mut Vec<String>, db: &CardDb| {
                    ui.label(RichText::new(format!("{} ({})", title, list.len())).strong().color(Color32::from_rgb(255, 215, 100)));
                    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
                    for id in list.iter() { *counts.entry(id.clone()).or_insert(0) += 1; }
                    let mut remove_one: Option<String> = None;
                    for (id, n) in counts {
                        let name = db.get(&id).map(|d| d.name.clone()).unwrap_or_else(|| id.clone());
                        let g = db.get(&id).map(|d| d.grade).unwrap_or(0);
                        ui.horizontal(|ui| {
                            if ui.small_button("−").clicked() {
                                remove_one = Some(id.clone());
                            }
                            let resp = ui.selectable_label(false, format!("{}x [G{}] {}", n, g, name));
                            if resp.hovered() {
                                state.selected_card_id = Some(id.clone());
                            }
                        });
                    }
                    if let Some(rm_id) = remove_one {
                        if let Some(pos) = list.iter().position(|x| x == &rm_id) {
                            list.remove(pos);
                        }
                    }
                    ui.add_space(6.0);
                };

                draw_section("Ride Deck", &mut state.current.ride, db);
                draw_section("Main Deck", &mut state.current.main, db);
                draw_section("G Deck", &mut state.current.g, db);
            });
        });
    });
}
