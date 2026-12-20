//! Cardfight!! Vanguard duel simulator (fan-made, practice/testing only).
//! Rust + egui front end around the project's Lua rules engine.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod assets;
mod deckbuilder;
mod engine;
mod game;
mod model;
mod net;
mod scrape;
mod storage;

use assets::Assets;
use deckbuilder::{DbOut, DeckBuilder};
use eframe::egui::{self, Color32, RichText, vec2};
use engine::Engine;
use game::{Match, Outcome, Seat};
use model::{CardDef, Deck};
use std::collections::HashMap;

enum Screen {
    Menu,
    Builder,
    Duel(Box<Match>),
}

struct App {
    engine: Engine,
    pool: HashMap<String, CardDef>,
    assets: Assets,
    settings: storage::Settings,
    screen: Screen,
    builder: DeckBuilder,
    decks: Vec<Deck>,
    my_deck: usize,
    bot_deck: usize,
    format_note: String,
    join_addr: String,
    error: Option<String>,
}

fn all_decks(engine: &Engine) -> Vec<Deck> {
    let mut v: Vec<Deck> = engine
        .presets()
        .unwrap_or_default()
        .into_iter()
        .map(|p| Deck { name: format!("★ {}", p.name), format: p.format, main: p.main, ride: p.ride, g: p.g })
        .collect();
    v.extend(storage::list_decks());
    v
}

impl App {
    fn new(cc: &eframe::CreationContext) -> Self {
        style(&cc.egui_ctx);
        let engine = Engine::new().expect("rules engine failed to load");
        let scraped = storage::load_scraped();
        let _ = engine.add_cards(&scraped);
        let mut pool = HashMap::new();
        for mut c in engine.cards().unwrap_or_default() {
            c.scraped = scraped.iter().any(|s| s.id == c.id);
            pool.insert(c.id.clone(), c);
        }
        let settings = storage::load_settings();
        let decks = all_decks(&engine);
        let mut app = Self {
            join_addr: settings.last_host.clone(),
            engine,
            pool,
            assets: Assets::new(),
            settings,
            screen: Screen::Menu,
            builder: DeckBuilder::new(),
            bot_deck: if decks.len() > 1 { 1 } else { 0 },
            decks,
            my_deck: 0,
            format_note: String::new(),
            error: None,
        };
        // VANGUARD_START=bot|hotseat|botbot|builder opens a screen directly (handy for testing)
        match std::env::var("VANGUARD_START").as_deref() {
            Ok("builder") => app.screen = Screen::Builder,
            Ok(mode @ ("bot" | "hotseat" | "botbot")) => {
                let (a, b) = (app.decks[0].clone(), app.decks[1.min(app.decks.len() - 1)].clone());
                let seats = match mode {
                    "bot" => [Seat::Human, Seat::Bot],
                    "hotseat" => [Seat::Human, Seat::Human],
                    _ => [Seat::Bot, Seat::Bot],
                };
                let seed = std::env::var("VANGUARD_SEED").ok().and_then(|s| s.parse().ok()).unwrap_or_else(rand::random);
                let m = Match::local(&app.engine, seats, [&a, &b], [app.settings.player_name.clone(), "Opponent".into()], &a.format, seed);
                app.start(m);
            }
            _ => {}
        }
        app
    }

    fn scraped_for(&self, d: &Deck) -> Vec<CardDef> {
        d.main.iter().chain(&d.ride).chain(&d.g).filter_map(|id| self.pool.get(id)).filter(|c| c.scraped).cloned().collect::<Vec<_>>()
    }

    fn menu(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        egui::CentralPanel::default().show(ui, |ui| {
            let full = ui.max_rect();
            if let Some(t) = self.assets.named(&ctx, "mat_player") {
                ui.painter().image(t.id(), full, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::from_gray(45));
            }
            ui.vertical_centered(|ui| {
                ui.add_space(30.0);
                ui.label(RichText::new("CARDFIGHT!! VANGUARD").size(46.0).strong().color(Color32::from_rgb(235, 200, 110)));
                ui.label(RichText::new("Automated Duel Simulator").size(20.0).color(Color32::from_gray(210)));
                ui.label(RichText::new("Standard & Premium · Comprehensive Rules v4.45 · fan-made, for practice").small().color(Color32::GRAY));
                ui.add_space(24.0);
            });
            let w = 520.0;
            ui.horizontal(|ui| {
                ui.add_space(((ui.available_width() - w) / 2.0).max(0.0));
                ui.vertical(|ui| {
                    ui.set_width(w);
                    egui::Frame::group(ui.style()).fill(Color32::from_rgba_unmultiplied(16, 18, 30, 235)).inner_margin(16.0).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label("Your name");
                            ui.text_edit_singleline(&mut self.settings.player_name);
                        });
                        let names: Vec<String> = self.decks.iter().map(|d| format!("{} ({})", d.name, d.format)).collect();
                        ui.horizontal(|ui| {
                            ui.label("Your deck  ");
                            egui::ComboBox::from_id_salt("mydeck").width(360.0).selected_text(names.get(self.my_deck).cloned().unwrap_or_default()).show_ui(ui, |ui| {
                                for (i, n) in names.iter().enumerate() {
                                    ui.selectable_value(&mut self.my_deck, i, n);
                                }
                            });
                        });
                        ui.horizontal(|ui| {
                            ui.label("Bot's deck ");
                            egui::ComboBox::from_id_salt("botdeck").width(360.0).selected_text(names.get(self.bot_deck).cloned().unwrap_or_default()).show_ui(ui, |ui| {
                                for (i, n) in names.iter().enumerate() {
                                    ui.selectable_value(&mut self.bot_deck, i, n);
                                }
                            });
                        });
                        ui.add_space(10.0);
                        let big = |t: &str| egui::Button::new(RichText::new(t).size(18.0).strong()).min_size(vec2(w - 32.0, 40.0));
                        let mine = self.decks.get(self.my_deck).cloned();
                        let theirs = self.decks.get(self.bot_deck).cloned();
                        let check = |s: &Self, d: &Deck| s.engine.validate(d, &d.format);
                        if ui.add(big("⚔  Play vs Bot")).clicked() {
                            if let (Some(a), Some(b)) = (mine.clone(), theirs.clone()) {
                                let p = check(self, &a);
                                if p.is_empty() {
                                    let m = Match::local(&self.engine, [Seat::Human, Seat::Bot], [&a, &b], [self.settings.player_name.clone(), "Bot".into()], &a.format, rand::random());
                                    self.start(m);
                                } else {
                                    self.error = Some(format!("Your deck is not legal: {}", p.join(" ")));
                                }
                            }
                        }
                        if ui.add(big("👥  Two players, one screen (hot-seat / solo test)")).clicked() {
                            if let (Some(a), Some(b)) = (mine.clone(), theirs.clone()) {
                                let m = Match::local(&self.engine, [Seat::Human, Seat::Human], [&a, &b], [self.settings.player_name.clone(), "Player 2".into()], &a.format, rand::random());
                                self.start(m);
                            }
                        }
                        if ui.add(big("🤖  Watch Bot vs Bot")).clicked() {
                            if let (Some(a), Some(b)) = (mine.clone(), theirs.clone()) {
                                let m = Match::local(&self.engine, [Seat::Bot, Seat::Bot], [&a, &b], ["Bot A".into(), "Bot B".into()], &a.format, rand::random());
                                self.start(m);
                            }
                        }
                        ui.add_space(8.0);
                        ui.separator();
                        ui.label(RichText::new("Online (you and a friend)").strong());
                        ui.horizontal(|ui| {
                            ui.label("Port");
                            ui.add(egui::DragValue::new(&mut self.settings.port).range(1024..=65535));
                            if ui.button(RichText::new("🏠 Host game").strong()).clicked() {
                                if let Some(a) = mine.clone() {
                                    let p = check(self, &a);
                                    if p.is_empty() {
                                        let m = Match::host(self.settings.port, a.clone(), self.settings.player_name.clone(), a.format.clone());
                                        self.start(m);
                                    } else {
                                        self.error = Some(format!("Your deck is not legal: {}", p.join(" ")));
                                    }
                                }
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.label("Host address");
                            ui.add(egui::TextEdit::singleline(&mut self.join_addr).desired_width(200.0));
                            if ui.button(RichText::new("🔗 Join").strong()).clicked() {
                                if let Some(a) = mine.clone() {
                                    self.settings.last_host = self.join_addr.clone();
                                    let cards = self.scraped_for(&a);
                                    let m = Match::join(self.join_addr.clone(), self.settings.port, a, self.settings.player_name.clone(), cards);
                                    self.start(m);
                                }
                            }
                        });
                        ui.label(RichText::new("The host plays their deck's format. Your friend needs your IP address and the port open (or a VPN such as Tailscale / ZeroTier).").small().color(Color32::GRAY));
                        ui.add_space(8.0);
                        ui.separator();
                        if ui.add(big("🃏  Deck Builder & Card Downloader")).clicked() {
                            if let Some(d) = mine {
                                if !d.name.starts_with('★') {
                                    self.builder.deck = d;
                                }
                            }
                            self.screen = Screen::Builder;
                        }
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label("Animation speed");
                            ui.add(egui::Slider::new(&mut self.settings.anim_speed, 0.3..=3.0));
                        });
                        ui.horizontal(|ui| {
                            ui.label("Bot think time");
                            ui.add(egui::Slider::new(&mut self.settings.bot_delay, 0.1..=2.0).suffix(" s"));
                        });
                        if let Some(e) = &self.error {
                            ui.colored_label(Color32::from_rgb(255, 120, 100), e);
                        }
                        if !self.format_note.is_empty() {
                            ui.label(&self.format_note);
                        }
                    });
                });
            });
        });
    }

    fn start(&mut self, mut m: Match) {
        m.anim_speed = self.settings.anim_speed;
        m.bot_delay = self.settings.bot_delay;
        storage::save_settings(&self.settings);
        self.error = None;
        self.screen = Screen::Duel(Box::new(m));
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.assets.poll(&ctx);
        let mut next: Option<Screen> = None;
        match &mut self.screen {
            Screen::Menu => self.menu(ui),
            Screen::Builder => {
                if let DbOut::Back = self.builder.ui(ui, &self.engine, &mut self.pool, &mut self.assets, &mut self.settings) {
                    self.decks = all_decks(&self.engine);
                    next = Some(Screen::Menu);
                }
            }
            Screen::Duel(m) => {
                if let Outcome::Leave = m.ui(ui, &self.engine, &mut self.pool, &mut self.assets) {
                    self.settings.anim_speed = m.anim_speed;
                    next = Some(Screen::Menu);
                }
            }
        }
        if let Some(s) = next {
            self.screen = s;
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        storage::save_settings(&self.settings);
    }
}

fn style(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = Color32::from_rgb(18, 20, 30);
    v.window_fill = Color32::from_rgb(22, 24, 36);
    v.extreme_bg_color = Color32::from_rgb(10, 11, 18);
    v.selection.bg_fill = Color32::from_rgb(150, 110, 40);
    v.hyperlink_color = Color32::from_rgb(235, 200, 110);
    v.widgets.inactive.corner_radius = 6.0.into();
    v.widgets.hovered.corner_radius = 6.0.into();
    v.widgets.active.corner_radius = 6.0.into();
    ctx.set_visuals(v);
}

fn run(renderer: eframe::Renderer) -> eframe::Result {
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1600.0, 960.0]).with_min_inner_size([1100.0, 700.0]).with_title("Cardfight!! Vanguard — Automated Duel Simulator"),
        renderer,
        ..Default::default()
    };
    eframe::run_native("vanguard-sim", opts, Box::new(|cc| Ok(Box::new(App::new(cc)))))
}

fn main() -> eframe::Result {
    // GPU first (Vulkan / DirectX / Metal); plain OpenGL if that is not available.
    // VANGUARD_RENDERER=glow forces OpenGL.
    if std::env::var("VANGUARD_RENDERER").as_deref() == Ok("glow") {
        return run(eframe::Renderer::Glow);
    }
    match run(eframe::Renderer::Wgpu) {
        Err(e) => {
            eprintln!("GPU renderer failed ({e}); trying OpenGL");
            run(eframe::Renderer::Glow)
        }
        ok => ok,
    }
}
