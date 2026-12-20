pub mod anim;
pub mod board;
pub mod card_inspector;
pub mod deck_builder;
pub mod render3d;
pub mod textures;

use crate::cards::{CardDb, Format};
use crate::engine::decks::{load_custom_decks, preset_decks, validate_deck, DeckList};
use crate::engine::protocol::{EngineMessage, GameMode};
use crate::engine::{start_game, GameHandle};
use crate::ui::board::{render_board, BoardUiState};
use crate::ui::deck_builder::{render_deck_builder, DeckBuilderState};
use crate::ui::textures::TextureCache;
use egui::{Color32, RichText, Vec2};
use rand::Rng;

#[derive(PartialEq, Eq)]
enum Screen {
    Lobby,
    Game,
    DeckBuilder,
}

pub struct VanguardApp {
    screen: Screen,
    db: CardDb,
    custom_decks: Vec<DeckList>,
    format: Format,
    mode: GameMode,
    p1_deck_idx: usize,
    p2_deck_idx: usize,
    game_handle: Option<GameHandle>,
    board: BoardUiState,
    builder: DeckBuilderState,
    textures: TextureCache,
    lobby_msg: String,
}

impl VanguardApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = Color32::from_rgb(14, 18, 32);
        visuals.window_fill = Color32::from_rgb(18, 23, 40);
        cc.egui_ctx.set_visuals(visuals);

        let db = CardDb::load();
        let custom_decks = load_custom_decks();
        let initial_deck = preset_decks().into_iter().next().unwrap();
        VanguardApp {
            screen: Screen::Lobby,
            db,
            custom_decks,
            format: Format::Standard,
            mode: GameMode::VsBot,
            p1_deck_idx: 0,
            p2_deck_idx: 1,
            game_handle: None,
            board: BoardUiState::new(),
            builder: DeckBuilderState::new(initial_deck),
            textures: TextureCache::new(),
            lobby_msg: String::new(),
        }
    }

    fn available_decks(&self) -> Vec<DeckList> {
        let mut list: Vec<DeckList> = preset_decks()
            .into_iter()
            .filter(|d| d.format == self.format)
            .collect();
        for cd in &self.custom_decks {
            if cd.format == self.format {
                list.push(cd.clone());
            }
        }
        list
    }

    fn launch_match(&mut self) {
        let decks = self.available_decks();
        if decks.is_empty() {
            self.lobby_msg = "No decks available for this format!".into();
            return;
        }
        let d1 = decks[self.p1_deck_idx.min(decks.len() - 1)].clone();
        let d2 = decks[self.p2_deck_idx.min(decks.len() - 1)].clone();
        let errs1 = validate_deck(&d1, &self.db);
        if !errs1.is_empty() {
            self.lobby_msg = format!("P1 Deck warning: {}", errs1.join(" "));
        } else {
            self.lobby_msg.clear();
        }
        let seed: u64 = rand::thread_rng().gen();
        self.board = BoardUiState::new();
        self.game_handle = Some(start_game(self.db.clone(), self.format, self.mode, [d1, d2], seed));
        self.screen = Screen::Game;
    }

    fn poll_engine(&mut self) {
        if let Some(ref handle) = self.game_handle {
            while let Ok(msg) = handle.rx.try_recv() {
                match msg {
                    EngineMessage::Update { snapshot, req, anims } => {
                        self.board.snapshot = Some(snapshot);
                        self.board.req = req;
                        self.board.ingest_anims(anims);
                    }
                }
            }
        }
    }
}

impl eframe::App for VanguardApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        match self.screen {
            Screen::Lobby => {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE.fill(Color32::from_rgb(10, 14, 26)).inner_margin(24.0))
                    .show(ctx, |ui| {
                        ui.vertical_centered(|ui| {
                            ui.add_space(28.0);
                            ui.heading(RichText::new("CARDFIGHT!! VANGUARD").strong().size(38.0).color(Color32::from_rgb(255, 210, 75)));
                            ui.label(RichText::new("Automated Simulator • Standard & Premium • Deck Builder & Official Scraper").size(15.0).color(Color32::from_rgb(160, 195, 240)));
                            ui.add_space(26.0);

                            egui::Frame::NONE
                                .fill(Color32::from_rgb(18, 24, 44))
                                .stroke(egui::Stroke::new(1.5, Color32::from_rgb(70, 125, 220)))
                                .corner_radius(10.0)
                                .inner_margin(22.0)
                                .show(ui, |ui| {
                                    ui.set_width(540.0);
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new("Format:").strong().size(15.0));
                                        if ui.selectable_label(self.format == Format::Standard, RichText::new("Standard (Ride Deck / Energy)").size(14.0)).clicked() {
                                            self.format = Format::Standard;
                                            self.p1_deck_idx = 0;
                                            self.p2_deck_idx = 1;
                                        }
                                        if ui.selectable_label(self.format == Format::Premium, RichText::new("Premium (G Zone / Stride)").size(14.0)).clicked() {
                                            self.format = Format::Premium;
                                            self.p1_deck_idx = 0;
                                            self.p2_deck_idx = 1;
                                        }
                                    });
                                    ui.add_space(10.0);
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new("Mode:").strong().size(15.0));
                                        ui.selectable_value(&mut self.mode, GameMode::VsBot, GameMode::VsBot.label());
                                        ui.selectable_value(&mut self.mode, GameMode::Solo, GameMode::Solo.label());
                                    });
                                    ui.add_space(12.0);

                                    let decks = self.available_decks();
                                    let p1_label = decks.get(self.p1_deck_idx).map(|d| d.name.as_str()).unwrap_or("None");
                                    let p2_label = decks.get(self.p2_deck_idx).map(|d| d.name.as_str()).unwrap_or("None");
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new("Player 1 Deck:").strong());
                                        egui::ComboBox::from_id_salt("p1_deck").selected_text(p1_label).width(320.0).show_ui(ui, |ui| {
                                            for (i, d) in decks.iter().enumerate() {
                                                ui.selectable_value(&mut self.p1_deck_idx, i, &d.name);
                                            }
                                        });
                                    });
                                    ui.add_space(6.0);
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new("Opponent Deck:").strong());
                                        egui::ComboBox::from_id_salt("p2_deck").selected_text(p2_label).width(320.0).show_ui(ui, |ui| {
                                            for (i, d) in decks.iter().enumerate() {
                                                ui.selectable_value(&mut self.p2_deck_idx, i, &d.name);
                                            }
                                        });
                                    });

                                    ui.add_space(18.0);
                                    ui.horizontal(|ui| {
                                        if ui.add(egui::Button::new(RichText::new("⚔  STAND UP! (START GAME)").strong().size(18.0).color(Color32::WHITE))
                                            .fill(Color32::from_rgb(35, 130, 70))
                                            .min_size(Vec2::new(280.0, 48.0))).clicked()
                                        {
                                            self.launch_match();
                                        }
                                        if ui.add(egui::Button::new(RichText::new("🛠 Deck Builder & Scraper").strong().size(15.0).color(Color32::WHITE))
                                            .fill(Color32::from_rgb(40, 82, 148))
                                            .min_size(Vec2::new(235.0, 48.0))).clicked()
                                        {
                                            self.screen = Screen::DeckBuilder;
                                        }
                                    });

                                    if !self.lobby_msg.is_empty() {
                                        ui.add_space(8.0);
                                        ui.label(RichText::new(&self.lobby_msg).small().color(Color32::from_rgb(255, 185, 110)));
                                    }
                                });

                            ui.add_space(22.0);
                            egui::Frame::NONE
                                .fill(Color32::from_rgb(16, 20, 34))
                                .corner_radius(8.0)
                                .inner_margin(14.0)
                                .show(ui, |ui| {
                                    ui.set_width(540.0);
                                    ui.label(RichText::new("EFFECT & ACTION INDICATOR LEGEND").strong().size(12.0).color(Color32::from_rgb(180, 200, 235)));
                                    ui.add_space(4.0);
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(RichText::new("● ORANGE / EFFECT READY").strong().color(Color32::from_rgb(255, 145, 20)));
                                        ui.label("•");
                                        ui.label(RichText::new("● GREEN Playable").color(Color32::from_rgb(55, 255, 110)));
                                        ui.label("•");
                                        ui.label(RichText::new("● GOLD AUTO Trigger").color(Color32::from_rgb(255, 220, 50)));
                                        ui.label("•");
                                        ui.label(RichText::new("● CYAN Target Choice").color(Color32::from_rgb(65, 210, 255)));
                                    });
                                    ui.label(RichText::new(format!("Card Library loaded: {} cards ({} custom decks)", self.db.cards.len(), self.custom_decks.len())).small().weak());
                                });
                        });
                    });
            }
            Screen::DeckBuilder => {
                let mut go_back = false;
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE.fill(Color32::from_rgb(12, 16, 28)).inner_margin(10.0))
                    .show(ctx, |ui| {
                        render_deck_builder(ui, ctx, &mut self.builder, &mut self.db, &mut self.custom_decks, &mut self.textures, &mut go_back);
                    });
                if self.builder.scrape_rx.is_some() {
                    ctx.request_repaint();
                }
                if go_back {
                    self.screen = Screen::Lobby;
                }
            }
            Screen::Game => {
                self.poll_engine();
                let mut return_to_lobby = false;
                if let Some(ref handle) = self.game_handle {
                    render_board(ctx, &mut self.board, &handle.tx, &mut self.textures, &mut return_to_lobby);
                }
                if return_to_lobby {
                    self.game_handle = None;
                    self.screen = Screen::Lobby;
                }
            }
        }
    }
}
