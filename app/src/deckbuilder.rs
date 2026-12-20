//! Deck builder: browse/search every card the engine knows (built-in and
//! scraped from the official site), build ride / main / G decks, check them
//! against the construction rules, save, load, import and export lists.
use crate::assets::Assets;
use crate::engine::Engine;
use crate::game::card_text;
use crate::model::*;
use crate::scrape;
use crate::storage::{self, Settings};
use eframe::egui::{self, Color32, Rect, Sense, pos2, vec2};
use std::collections::HashMap;

#[derive(PartialEq, Clone, Copy)]
enum Section {
    Main,
    Ride,
    G,
}

pub struct DeckBuilder {
    pub deck: Deck,
    search: String,
    grade: Option<i64>,
    kind: usize,
    nation: String,
    only_scraped: bool,
    section: Section,
    problems: Vec<String>,
    dirty: bool,
    saved: Vec<Deck>,
    hover: Option<String>,
    text: String,
    show_text: bool,
    msg: String,
    scrape_input: String,
    scrape_log: Vec<String>,
    job: Option<scrape::Job>,
    show_scrape: bool,
}

pub enum DbOut {
    None,
    Back,
}

impl DeckBuilder {
    pub fn new() -> Self {
        Self {
            deck: Deck { name: "New deck".into(), format: "standard".into(), ..Default::default() },
            search: String::new(),
            grade: None,
            kind: 0,
            nation: String::new(),
            only_scraped: false,
            section: Section::Main,
            problems: vec![],
            dirty: true,
            saved: storage::list_decks(),
            hover: None,
            text: String::new(),
            show_text: false,
            msg: String::new(),
            scrape_input: String::new(),
            scrape_log: vec![],
            job: None,
            show_scrape: false,
        }
    }

    fn list_mut(&mut self) -> &mut Vec<String> {
        match self.section {
            Section::Main => &mut self.deck.main,
            Section::Ride => &mut self.deck.ride,
            Section::G => &mut self.deck.g,
        }
    }

    fn export(&self, pool: &HashMap<String, CardDef>) -> String {
        let mut s = format!("# {}\n", self.deck.name);
        for (title, list) in [("Ride Deck", &self.deck.ride), ("Main Deck", &self.deck.main), ("G Deck", &self.deck.g)] {
            if list.is_empty() {
                continue;
            }
            s.push_str(title);
            s.push('\n');
            let mut seen: Vec<(String, usize)> = vec![];
            for id in list {
                if let Some(x) = seen.iter_mut().find(|x| &x.0 == id) {
                    x.1 += 1;
                } else {
                    seen.push((id.clone(), 1));
                }
            }
            for (id, n) in seen {
                let name = pool.get(&id).map(|d| d.name.as_str()).unwrap_or("");
                s.push_str(&format!("{n} {id}    -- {name}\n"));
            }
        }
        s
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, engine: &Engine, pool: &mut HashMap<String, CardDef>, assets: &mut Assets, settings: &mut Settings) -> DbOut {
        let mut out = DbOut::None;
        let ctx = ui.ctx().clone();
        // scraper progress
        let mut new_cards = vec![];
        if let Some(job) = &self.job {
            while let Ok(m) = job.rx.try_recv() {
                match m {
                    scrape::Msg::Status(s) => self.msg = s,
                    scrape::Msg::Card(d) => {
                        self.scrape_log.push(format!("✔ {} {}", d.id, d.name));
                        new_cards.push(d);
                    }
                    scrape::Msg::Failed(no, e) => self.scrape_log.push(format!("✘ {no}: {e}")),
                    scrape::Msg::Done(n) => {
                        self.msg = format!("Done: {n} cards read from the official site.");
                        self.scrape_log.push(self.msg.clone());
                    }
                }
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
        if !new_cards.is_empty() {
            let _ = engine.add_cards(&new_cards);
            let mut all = storage::load_scraped();
            for d in new_cards {
                all.retain(|x| x.id != d.id);
                all.push(d.clone());
            }
            let _ = storage::save_scraped(&all);
            if let Ok(cards) = engine.cards() {
                for mut c in cards {
                    c.scraped = all.iter().any(|x| x.id == c.id);
                    pool.insert(c.id.clone(), c);
                }
            }
            self.dirty = true;
        }
        if self.dirty {
            self.problems = engine.validate(&self.deck, &self.deck.format);
            self.dirty = false;
        }

        // left: card preview
        egui::Panel::left("db_info").resizable(true).default_size(290.0).show(ui, |ui| {
            ui.add_space(6.0);
            if ui.button("⬅ Back to menu").clicked() {
                out = DbOut::Back;
            }
            ui.separator();
            if let Some(d) = self.hover.as_ref().and_then(|id| pool.get(id)).cloned() {
                let w = ui.available_width() - 8.0;
                let h = (w * 1.457).min(ui.available_height() * 0.5);
                let w = h / 1.457;
                ui.vertical_centered(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
                    if let Some(t) = assets.card(&ctx, &d) {
                        ui.painter().image(t.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                    } else {
                        ui.painter().rect_filled(r, 8.0, Color32::from_rgb(40, 40, 60));
                    }
                });
                egui::ScrollArea::vertical().show(ui, |ui| card_text(ui, &d, None));
            } else {
                ui.label(egui::RichText::new("Hover a card to read it.\nLeft-click adds it, right-click removes it.").italics().color(Color32::GRAY));
            }
        });

        // right: the deck
        egui::Panel::right("db_deck").resizable(true).default_size(360.0).show(ui, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label("Name");
                if ui.text_edit_singleline(&mut self.deck.name).changed() {
                    self.dirty = true;
                }
            });
            ui.horizontal(|ui| {
                ui.label("Format");
                for f in ["standard", "premium"] {
                    if ui.selectable_label(self.deck.format == f, f).clicked() {
                        self.deck.format = f.into();
                        self.dirty = true;
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                if ui.button("💾 Save").clicked() {
                    match storage::save_deck(&self.deck) {
                        Ok(_) => self.msg = format!("Saved \"{}\".", self.deck.name),
                        Err(e) => self.msg = format!("Could not save: {e}"),
                    }
                    self.saved = storage::list_decks();
                }
                if ui.button("🆕 New").clicked() {
                    self.deck = Deck { name: "New deck".into(), format: self.deck.format.clone(), ..Default::default() };
                    self.dirty = true;
                }
                if ui.button("📋 Import / export text").clicked() {
                    self.show_text = !self.show_text;
                    self.text = self.export(pool);
                }
                if ui.button("🌐 Official site").clicked() {
                    self.show_scrape = !self.show_scrape;
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.menu_button("📂 Load", |ui| {
                    if let Ok(ps) = engine.presets() {
                        ui.label(egui::RichText::new("Starter decks").strong());
                        for p in ps {
                            if ui.button(&p.name).clicked() {
                                self.deck = Deck { name: p.name.clone(), format: p.format.clone(), main: p.main, ride: p.ride, g: p.g };
                                self.dirty = true;
                                ui.close();
                            }
                        }
                    }
                    ui.separator();
                    ui.label(egui::RichText::new("Your decks").strong());
                    for d in self.saved.clone() {
                        ui.horizontal(|ui| {
                            if ui.button(&d.name).clicked() {
                                self.deck = d.clone();
                                self.dirty = true;
                                ui.close();
                            }
                            if ui.small_button("🗑").on_hover_text("Delete").clicked() {
                                storage::delete_deck(&d);
                                self.saved = storage::list_decks();
                            }
                        });
                    }
                });
            });
            if !self.msg.is_empty() {
                ui.label(egui::RichText::new(&self.msg).color(Color32::from_rgb(150, 220, 255)));
            }
            ui.separator();
            if self.problems.is_empty() {
                ui.label(egui::RichText::new(format!("✔ Legal {} deck", self.deck.format)).color(Color32::from_rgb(120, 255, 140)));
            } else {
                for p in &self.problems {
                    ui.label(egui::RichText::new(format!("• {p}")).color(Color32::from_rgb(255, 150, 120)).small());
                }
            }
            ui.separator();
            ui.horizontal(|ui| {
                for (s, label, n) in [(Section::Ride, "Ride", self.deck.ride.len()), (Section::Main, "Main", self.deck.main.len()), (Section::G, "G", self.deck.g.len())] {
                    if ui.selectable_label(self.section == s, format!("{label} ({n})")).clicked() {
                        self.section = s;
                    }
                }
            });
            ui.label(egui::RichText::new("Clicking a card in the pool adds it to the selected part.").small().color(Color32::GRAY));
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                for (title, sec) in [("Ride deck", Section::Ride), ("Main deck", Section::Main), ("G deck", Section::G)] {
                    let list = match sec {
                        Section::Main => self.deck.main.clone(),
                        Section::Ride => self.deck.ride.clone(),
                        Section::G => self.deck.g.clone(),
                    };
                    if list.is_empty() {
                        continue;
                    }
                    ui.label(egui::RichText::new(title).strong().color(crate::game::HL_SOURCE));
                    let mut groups: Vec<(String, usize)> = vec![];
                    for id in &list {
                        if let Some(x) = groups.iter_mut().find(|x| &x.0 == id) {
                            x.1 += 1;
                        } else {
                            groups.push((id.clone(), 1));
                        }
                    }
                    groups.sort_by_key(|(id, _)| (pool.get(id).and_then(|d| d.grade).map(|g| -g).unwrap_or(0), id.clone()));
                    for (id, n) in groups {
                        let d = pool.get(&id);
                        let name = d.map(|d| d.name.clone()).unwrap_or_else(|| id.clone());
                        let g = d.and_then(|d| d.grade).unwrap_or(0);
                        let trig = d.and_then(|d| d.trigger.clone()).map(|t| format!(" [{t}]")).unwrap_or_default();
                        ui.horizontal(|ui| {
                            if ui.small_button("−").clicked() {
                                let l = match sec {
                                    Section::Main => &mut self.deck.main,
                                    Section::Ride => &mut self.deck.ride,
                                    Section::G => &mut self.deck.g,
                                };
                                if let Some(p) = l.iter().position(|x| x == &id) {
                                    l.remove(p);
                                }
                                self.dirty = true;
                            }
                            if ui.small_button("+").clicked() {
                                let l = match sec {
                                    Section::Main => &mut self.deck.main,
                                    Section::Ride => &mut self.deck.ride,
                                    Section::G => &mut self.deck.g,
                                };
                                l.push(id.clone());
                                self.dirty = true;
                            }
                            let r = ui.label(format!("{n}×  G{g}  {name}{trig}"));
                            if r.hovered() {
                                self.hover = Some(id.clone());
                            }
                        });
                    }
                    ui.add_space(6.0);
                }
            });
        });

        egui::CentralPanel::default().show(ui, |ui| {
            if self.show_text {
                ui.label("Deck list (\"4 D-BT01/001EN\" or \"4x Card Name\"; sections: Ride Deck / Main Deck / G Deck)");
                ui.add(egui::TextEdit::multiline(&mut self.text).desired_rows(12).desired_width(f32::INFINITY).code_editor());
                ui.horizontal(|ui| {
                    if ui.button("Import this list").clicked() {
                        match engine.parse(&self.text) {
                            Ok((d, errs)) => {
                                self.deck.main = d.main;
                                self.deck.ride = d.ride;
                                self.deck.g = d.g;
                                self.msg = if errs.is_empty() { "Imported.".into() } else { format!("Imported with problems: {}", errs.join("; ")) };
                                self.dirty = true;
                            }
                            Err(e) => self.msg = e.to_string(),
                        }
                    }
                    if ui.button("Copy to clipboard").clicked() {
                        ui.ctx().copy_text(self.text.clone());
                    }
                    if ui.button("Close").clicked() {
                        self.show_text = false;
                    }
                });
                ui.separator();
            }
            if self.show_scrape {
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.label(egui::RichText::new("Get cards from the official card list (en.cf-vanguard.com)").strong());
                    ui.label(egui::RichText::new("Paste card numbers (one per line, a deck list works too) or a card-list search URL. Pictures and effect text are downloaded and the effects are automated from the text.").small());
                    ui.add(egui::TextEdit::multiline(&mut self.scrape_input).hint_text("D-BT01/001EN\nD-BT01/002EN\nor https://en.cf-vanguard.com/cardlist/cardsearch/?expansion=...").desired_rows(4).desired_width(f32::INFINITY));
                    ui.horizontal(|ui| {
                        ui.label("Card page URL");
                        ui.add(egui::TextEdit::singleline(&mut settings.detail_url).desired_width(360.0));
                        ui.label("delay");
                        ui.add(egui::DragValue::new(&mut settings.scrape_delay).range(0.2..=5.0).speed(0.05).suffix(" s"));
                    });
                    ui.horizontal(|ui| {
                        let busy = self.job.is_some() && !self.msg.starts_with("Done");
                        if ui.add_enabled(!busy, egui::Button::new("⬇ Download cards")).clicked() {
                            let urls: Vec<String> = self.scrape_input.lines().map(str::trim).filter(|l| l.starts_with("http") && !l.contains("cardno=")).map(str::to_string).collect();
                            let nos = scrape::find_cardnos(&self.scrape_input);
                            if urls.is_empty() && nos.is_empty() {
                                self.msg = "No card numbers or URLs found.".into();
                            } else {
                                storage::save_settings(settings);
                                self.scrape_log.clear();
                                self.job = Some(scrape::start(scrape::Request { cardnos: nos, search_urls: urls, detail_url: settings.detail_url.clone(), delay: settings.scrape_delay }));
                            }
                        }
                        if ui.button("Show downloaded cards").on_hover_text("Filter the pool to cards you downloaded").clicked() {
                            self.only_scraped = true;
                        }
                    });
                    egui::ScrollArea::vertical().max_height(110.0).stick_to_bottom(true).id_salt("scrapelog").show(ui, |ui| {
                        for l in &self.scrape_log {
                            ui.label(egui::RichText::new(l).small());
                        }
                    });
                });
                ui.separator();
            }
            // filters
            ui.horizontal_wrapped(|ui| {
                ui.label("🔍");
                ui.add(egui::TextEdit::singleline(&mut self.search).hint_text("name, number or text").desired_width(200.0));
                ui.label("Grade");
                for g in [None, Some(0), Some(1), Some(2), Some(3), Some(4)] {
                    let l = g.map(|x| x.to_string()).unwrap_or_else(|| "all".into());
                    if ui.selectable_label(self.grade == g, l).clicked() {
                        self.grade = g;
                    }
                }
                egui::ComboBox::from_id_salt("kind").selected_text(["Any type", "Normal units", "Triggers", "Orders", "G units", "Sentinels"][self.kind]).show_ui(ui, |ui| {
                    for (i, l) in ["Any type", "Normal units", "Triggers", "Orders", "G units", "Sentinels"].iter().enumerate() {
                        ui.selectable_value(&mut self.kind, i, *l);
                    }
                });
                let mut nations: Vec<String> = pool.values().filter_map(|d| d.nation.clone().or(d.clan.clone())).collect();
                nations.sort();
                nations.dedup();
                egui::ComboBox::from_id_salt("nation").selected_text(if self.nation.is_empty() { "Any nation/clan".to_string() } else { self.nation.clone() }).show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.nation, String::new(), "Any nation/clan");
                    for n in nations {
                        ui.selectable_value(&mut self.nation, n.clone(), n);
                    }
                });
                ui.checkbox(&mut self.only_scraped, "Downloaded only");
            });
            let q = self.search.to_lowercase();
            let mut cards: Vec<&CardDef> = pool
                .values()
                .filter(|d| {
                    (q.is_empty() || d.name.to_lowercase().contains(&q) || d.id.to_lowercase().contains(&q) || d.text.as_deref().unwrap_or("").to_lowercase().contains(&q))
                        && self.grade.is_none_or(|g| d.grade == Some(g))
                        && match self.kind {
                            1 => d.trigger.is_none() && d.kind.as_deref().unwrap_or("unit") == "unit",
                            2 => d.trigger.is_some(),
                            3 => d.kind.as_deref() == Some("order"),
                            4 => d.kind.as_deref() == Some("g"),
                            5 => d.sentinel == Some(true),
                            _ => true,
                        }
                        && (self.nation.is_empty() || d.nation.as_deref() == Some(&self.nation) || d.clan.as_deref() == Some(&self.nation))
                        && (!self.only_scraped || d.scraped)
                })
                .collect();
            cards.sort_by(|a, b| a.id.cmp(&b.id));
            ui.label(egui::RichText::new(format!("{} cards", cards.len())).small().color(Color32::GRAY));
            let cw = 112.0;
            let ch = cw * 1.457;
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                    for d in cards {
                        let (r, resp) = ui.allocate_exact_size(vec2(cw, ch), Sense::click());
                        if !ui.is_rect_visible(r) {
                            continue;
                        }
                        let tex = assets.card(&ctx, d);
                        let p = ui.painter();
                        if let Some(t) = tex {
                            p.image(t.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                        } else {
                            p.rect_filled(r, 6.0, Color32::from_rgb(36, 40, 70));
                            p.text(r.center(), egui::Align2::CENTER_CENTER, &d.name, egui::FontId::proportional(11.0), Color32::WHITE);
                        }
                        let count = self.deck.main.iter().chain(&self.deck.ride).chain(&self.deck.g).filter(|x| **x == d.id).count();
                        if count > 0 {
                            let b = Rect::from_min_size(r.right_top() - vec2(26.0, -4.0), vec2(22.0, 18.0));
                            p.rect_filled(b, 4.0, Color32::from_rgb(235, 200, 110));
                            p.text(b.center(), egui::Align2::CENTER_CENTER, count.to_string(), egui::FontId::proportional(12.0), Color32::BLACK);
                        }
                        if d.unscripted == Some(true) {
                            p.text(r.left_bottom() + vec2(4.0, -4.0), egui::Align2::LEFT_BOTTOM, "✋", egui::FontId::proportional(13.0), Color32::from_rgb(255, 170, 60));
                        }
                        if resp.hovered() {
                            self.hover = Some(d.id.clone());
                            p.rect_stroke(r, 4.0, egui::Stroke::new(2.0, Color32::WHITE), egui::StrokeKind::Outside);
                        }
                        if resp.clicked() {
                            let id = d.id.clone();
                            let is_g = d.kind.as_deref() == Some("g");
                            if is_g {
                                self.deck.g.push(id);
                            } else {
                                self.list_mut().push(id);
                            }
                            self.dirty = true;
                        }
                        if resp.secondary_clicked() {
                            let id = d.id.clone();
                            for l in [&mut self.deck.main, &mut self.deck.ride, &mut self.deck.g] {
                                if let Some(p) = l.iter().rposition(|x| *x == id) {
                                    l.remove(p);
                                    break;
                                }
                            }
                            self.dirty = true;
                        }
                    }
                });
            });
        });
        out
    }
}
