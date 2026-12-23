pub mod anim;
pub mod board;
pub mod card_inspector;
pub mod theme;
pub mod deck_builder;
pub mod deck_filter;
pub mod render3d;
pub mod textures;
pub mod thumbs;

use crate::cards::{CardDb, Format};
use crate::engine::decks::{load_custom_decks, preset_decks, validate_deck, DeckList};
use crate::engine::protocol::{EngineMessage, GameMode};
use crate::engine::{start_game, GameHandle};
use crate::net::{detect_local_ips, start_guest, start_host, HostStatus, NetSide, DEFAULT_PORT};
use crate::settings::Settings;
use crate::updater::{self, UpdateStatus};
use crate::ui::board::{render_board, BoardUiState};
use crate::ui::deck_builder::{render_deck_builder, unsaved, DeckBuilderState};
use crate::ui::textures::TextureCache;
use egui::{Color32, Pos2, RichText, Vec2};
use rand::Rng;
use std::path::PathBuf;
use std::sync::mpsc::Receiver;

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
    /// the names of those two decks when the deck builder was opened
    lobby_decks: [String; 2],
    game_handle: Option<GameHandle>,
    board: BoardUiState,
    builder: DeckBuilderState,
    textures: TextureCache,
    lobby_msg: String,

    // Hamachi / LAN networking
    player_name: String,
    host_port: String,
    join_addr: String,
    hamachi_ip: Option<String>,
    lan_ip: Option<String>,
    net: Option<NetSide>,

    settings: Settings,
    show_settings: bool,
    update_rx: Option<Receiver<UpdateStatus>>,
    update_msg: String,
    update_installed: bool,
    launch_exe: Option<PathBuf>,
    texts_rx: Receiver<Vec<crate::cards::CardDataRecord>>,
}

impl VanguardApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::install(&cc.egui_ctx);

        let db = CardDb::load();
        let custom_decks = load_custom_decks(&db);
        let (hamachi_ip, lan_ip) = detect_local_ips();
        let settings = Settings::load();
        crate::engine::BOT_DELAY_MS.store(settings.bot_delay_ms, std::sync::atomic::Ordering::Relaxed);
        let launch_exe = updater::launch_path();
        let update_rx = updater::start(settings.auto_update);
        VanguardApp {
            screen: Screen::Lobby,
            db,
            custom_decks,
            format: settings.format,
            mode: GameMode::VsBot,
            p1_deck_idx: 0,
            p2_deck_idx: 1,
            lobby_decks: Default::default(),
            game_handle: None,
            board: BoardUiState::new(),
            builder: DeckBuilderState::new(DeckList::empty(settings.format)),
            textures: TextureCache::new(),
            lobby_msg: String::new(),
            player_name: settings.player_name.clone(),
            host_port: settings.host_port.clone(),
            join_addr: settings.join_addr.clone(),
            hamachi_ip,
            lan_ip,
            net: None,
            settings,
            show_settings: false,
            update_rx,
            update_msg: String::new(),
            update_installed: false,
            launch_exe,
            texts_rx: crate::scraper::refresh_old_texts(),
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

    /// The deck builder goes on with the format chosen here, and with the deck if it is an own one.
    fn open_builder(&mut self) {
        let decks = self.available_decks();
        self.lobby_decks = [self.p1_deck_idx, self.p2_deck_idx].map(|i| decks.get(i).map(|d| d.name.clone()).unwrap_or_default());
        let samples = preset_decks().iter().filter(|d| d.format == self.format).count();
        let own = decks.get(self.p1_deck_idx).filter(|_| self.p1_deck_idx >= samples).cloned();
        self.builder.enter(self.format, own, &self.custom_decks, &self.db);
        self.screen = Screen::DeckBuilder;
    }

    /// The lobby goes on with the format of the deck builder, and with the deck that was open
    /// there if it is saved.
    fn leave_builder(&mut self) {
        let open = &self.builder.current;
        self.format = open.format;
        let decks = self.available_decks();
        let at = |name: &str| decks.iter().rposition(|d| d.name == name);
        self.p1_deck_idx = at(&open.name).filter(|_| !open.is_empty()).or(at(&self.lobby_decks[0])).unwrap_or(0);
        self.p2_deck_idx = at(&self.lobby_decks[1]).unwrap_or(1);
        self.lobby_msg = if unsaved(open, &self.custom_decks) { format!("\"{}\" has changes that are not saved. Press Save in the deck builder to play with them.", open.name) } else { String::new() };
        self.remember_settings();
        self.screen = Screen::Lobby;
    }

    fn choose_format(&mut self, format: Format) {
        self.format = format;
        self.p1_deck_idx = 0;
        self.p2_deck_idx = 1;
        self.remember_settings();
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
        self.net = None;
        self.remember_settings();
        match self.mode {
            GameMode::HostNet => {
                let port: u16 = self.host_port.trim().parse().unwrap_or(DEFAULT_PORT);
                let (handle, net) = start_host(
                    port,
                    self.db.clone(),
                    self.format,
                    self.player_name.clone(),
                    d1,
                    seed,
                );
                self.board.local_player = 0;
                self.game_handle = Some(handle);
                self.net = Some(net);
                self.lobby_msg = format!("Hosting on port {} — waiting for friend to join via Hamachi...", port);
                self.board.net_status = format!("Hosting on port {} — waiting for your friend to join…", port);
                self.screen = Screen::Game;
            }
            GameMode::JoinNet => {
                match start_guest(self.join_addr.clone(), self.player_name.clone(), self.format, d1) {
                    Ok((handle, net)) => {
                        self.board.local_player = 1;
                        self.game_handle = Some(handle);
                        self.net = Some(net);
                        self.board.net_status = "Connected — waiting for the host's table…".into();
                        self.lobby_msg.clear();
                        self.screen = Screen::Game;
                    }
                    Err(e) => {
                        self.lobby_msg = e;
                    }
                }
            }
            _ => {
                self.board.local_player = 0;
                self.board.solo = self.mode == GameMode::Solo;
                self.game_handle = Some(start_game(self.db.clone(), self.format, self.mode, [d1, d2], seed));
                self.screen = Screen::Game;
            }
        }
    }

    fn remember_settings(&mut self) {
        self.settings.player_name = self.player_name.clone();
        self.settings.host_port = self.host_port.clone();
        self.settings.join_addr = self.join_addr.clone();
        self.settings.format = self.format;
        self.settings.save();
    }

    /// card texts that came back from the official site (see refresh_old_texts)
    fn poll_texts(&mut self) {
        while let Ok(records) = self.texts_rx.try_recv() {
            if CardDb::save_imported_records(&records).is_ok() {
                for r in records {
                    let def = crate::cards::CardDef::from_record(r);
                    self.db.cards.insert(def.id.clone(), def);
                }
            }
        }
    }

    fn poll_updater(&mut self) {
        let Some(rx) = self.update_rx.as_ref() else { return };
        while let Ok(st) = rx.try_recv() {
            self.update_msg = match st {
                UpdateStatus::Checking => "Checking for updates…".into(),
                UpdateStatus::UpToDate => format!("v{} — up to date", updater::CURRENT_VERSION),
                UpdateStatus::Downloading(v) => format!("Downloading update {}…", v),
                UpdateStatus::Installed(v) => {
                    self.update_installed = true;
                    format!("Update {} installed — restarting…", v)
                }
                UpdateStatus::Failed(e) => format!("v{} — update check failed: {}", updater::CURRENT_VERSION, e),
                UpdateStatus::Skipped(why) => format!("v{} — {}", updater::CURRENT_VERSION, why),
            };
        }
    }

    fn poll_engine(&mut self) {
        if let Some(ref net) = self.net {
            while let Ok(st) = net.status.try_recv() {
                match st {
                    HostStatus::Listening(addr) => {
                        self.lobby_msg = format!("Listening on {}", addr);
                        self.board.net_status = format!("Listening on {} — waiting for your friend to join…", addr);
                    }
                    HostStatus::Connected(info) => {
                        self.lobby_msg = format!("Opponent connected: {}", info);
                        self.board.net_status = format!("Online: {}", info);
                    }
                    HostStatus::Error(e) => {
                        self.lobby_msg = format!("Network error: {}", e);
                        self.board.net_status = format!("⚠ {}", e);
                    }
                    HostStatus::Disconnected(e) => {
                        self.board.net_status = format!("⚠ {}", e);
                        self.board.chat_log.push(format!("— {}", e));
                    }
                    HostStatus::Chat(line) => self.board.chat_log.push(line),
                }
            }
            if let Some(text) = self.board.chat_out.take() {
                let _ = net.chat.send(text.clone());
                self.board.chat_log.push(format!("{}: {}", self.player_name, text));
            }
        } else {
            self.board.chat_out = None;
        }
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
        self.poll_updater();
        self.poll_texts();
        if self.update_rx.is_some() && !self.update_installed {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
        if self.update_installed {
            let building = self.screen != Screen::Game && self.builder.has_unsaved(&self.custom_decks);
            if self.screen != Screen::Game && !building {
                // nothing in progress: restart straight into the new version
                if let Some(exe) = self.launch_exe.clone() {
                    self.remember_settings();
                    updater::restart(&exe);
                }
            } else {
                egui::TopBottomPanel::bottom("update_bar").show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(if building { "A new version is installed. It starts as soon as your deck is saved." } else { "A new version is installed. It starts when you restart." }).color(Color32::from_rgb(120, 235, 165)));
                        if let Some(exe) = self.launch_exe.clone() {
                            if ui.button("Restart now").clicked() {
                                self.remember_settings();
                                updater::restart(&exe);
                            }
                        }
                    });
                });
            }
        }
        match self.screen {
            Screen::Lobby => {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE.fill(theme::TEAL_DEEP))
                    .show(ctx, |ui| {
                        let full = ui.max_rect();
                        let t = ctx.input(|i| i.time) as f32;
                        theme::paint_backdrop(ui.painter(), full, t);
                        ctx.request_repaint_after(std::time::Duration::from_millis(33));
                        theme::title(ui.painter(), Pos2::new(full.center().x, full.top() + 108.0), t);
                        ui.painter().text(
                            Pos2::new(full.center().x, full.top() + 172.0),
                            egui::Align2::CENTER_CENTER,
                            "Automated fights  -  Standard & Premium  -  Deck builder with the official card list",
                            theme::display(17.0),
                            theme::CYAN_SOFT,
                        );
                        egui::ScrollArea::vertical().show(ui, |ui| {
                        ui.vertical_centered(|ui| {
                            ui.add_space(196.0);
                            theme::panel_frame().show(ui, |ui| {
                                ui.set_width(620.0);
                                ui.horizontal(|ui| ui.label(RichText::new("FORMAT").font(theme::display(15.0)).color(theme::CYAN_SOFT)));
                                ui.horizontal(|ui| {
                                    if theme::chevron_toggle(ui, "Standard  (Ride Deck / Energy)", self.format == Format::Standard, Color32::from_rgb(30, 150, 180)).clicked() {
                                        self.choose_format(Format::Standard);
                                    }
                                    if theme::chevron_toggle(ui, "Premium  (G Zone / Stride)", self.format == Format::Premium, Color32::from_rgb(30, 150, 180)).clicked() {
                                        self.choose_format(Format::Premium);
                                    }
                                });
                                ui.add_space(10.0);
                                ui.horizontal(|ui| ui.label(RichText::new("MODE").font(theme::display(15.0)).color(theme::CYAN_SOFT)));
                                ui.horizontal_wrapped(|ui| {
                                    for (m, label) in [
                                        (GameMode::VsBot, "Vs Bot"),
                                        (GameMode::Solo, "Solo"),
                                        (GameMode::HostNet, "Host Online"),
                                        (GameMode::JoinNet, "Join Online"),
                                        (GameMode::BotVsBot, "Watch Bots"),
                                    ] {
                                        if theme::chevron_toggle(ui, label, self.mode == m, Color32::from_rgb(30, 150, 180)).clicked() {
                                            self.mode = m;
                                        }
                                    }
                                });
                                ui.add_space(10.0);

                                if matches!(self.mode, GameMode::HostNet | GameMode::JoinNet) {
                                    egui::Frame::NONE
                                        .fill(Color32::from_rgba_unmultiplied(10, 44, 56, 220))
                                        .stroke(egui::Stroke::new(1.0, Color32::from_rgb(70, 190, 220)))
                                        .corner_radius(4.0)
                                        .inner_margin(10.0)
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.label("Your name:");
                                                ui.add(egui::TextEdit::singleline(&mut self.player_name).desired_width(170.0));
                                            });
                                            if self.mode == GameMode::HostNet {
                                                ui.horizontal(|ui| {
                                                    ui.label("Port:");
                                                    ui.add(egui::TextEdit::singleline(&mut self.host_port).desired_width(80.0));
                                                    if ui.button("Refresh IPs").clicked() {
                                                        let (h, l) = detect_local_ips();
                                                        self.hamachi_ip = h;
                                                        self.lan_ip = l;
                                                    }
                                                });
                                                let display_ip = self.hamachi_ip.as_deref().or(self.lan_ip.as_deref()).unwrap_or("Not detected");
                                                let addr_str = format!("{}:{}", display_ip, self.host_port.trim());
                                                ui.horizontal(|ui| {
                                                    let label = if self.hamachi_ip.is_some() { "Hamachi IP:" } else { "LAN IP:" };
                                                    ui.label(RichText::new(format!("{} {}", label, addr_str)).strong().color(Color32::from_rgb(120, 235, 165)));
                                                    if (self.hamachi_ip.is_some() || self.lan_ip.is_some()) && ui.small_button("Copy").clicked() {
                                                        ctx.copy_text(addr_str);
                                                    }
                                                });
                                                ui.label(RichText::new("Share this IP:Port with your friend in the same Hamachi network.").small().weak());
                                            } else {
                                                ui.horizontal(|ui| {
                                                    ui.label("Host IP:Port:");
                                                    ui.add(egui::TextEdit::singleline(&mut self.join_addr).desired_width(200.0));
                                                });
                                                ui.label(RichText::new("Example: 25.12.34.56:7878 (port 7878 if left out)").small().weak());
                                            }
                                        });
                                    ui.add_space(10.0);
                                }

                                let decks = self.available_decks();
                                let p1_label = decks.get(self.p1_deck_idx).map(|d| d.name.as_str()).unwrap_or("None");
                                let p2_label = decks.get(self.p2_deck_idx).map(|d| d.name.as_str()).unwrap_or("None");
                                egui::Grid::new("lobby_decks").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                                    ui.label(RichText::new(if self.mode == GameMode::BotVsBot { "BOT A DECK" } else { "YOUR DECK" }).font(theme::display(15.0)).color(theme::CYAN_SOFT));
                                    egui::ComboBox::from_id_salt("p1_deck").selected_text(p1_label).width(380.0).show_ui(ui, |ui| {
                                        for (i, d) in decks.iter().enumerate() {
                                            ui.selectable_value(&mut self.p1_deck_idx, i, &d.name);
                                        }
                                    });
                                    ui.end_row();
                                    ui.label(RichText::new(if self.mode == GameMode::BotVsBot { "BOT B DECK" } else { "OPPONENT DECK" }).font(theme::display(15.0)).color(theme::CYAN_SOFT));
                                    egui::ComboBox::from_id_salt("p2_deck").selected_text(p2_label).width(380.0).show_ui(ui, |ui| {
                                        for (i, d) in decks.iter().enumerate() {
                                            ui.selectable_value(&mut self.p2_deck_idx, i, &d.name);
                                        }
                                    });
                                    ui.end_row();
                                });

                                ui.add_space(18.0);
                                let start_lbl = match self.mode {
                                    GameMode::HostNet => "HOST MATCH",
                                    GameMode::JoinNet => "JOIN MATCH",
                                    GameMode::BotVsBot => "WATCH THE FIGHT",
                                    _ => "STAND UP!  START",
                                };
                                ui.horizontal(|ui| {
                                    if theme::chevron_button(ui, start_lbl, Vec2::new(330.0, 54.0), Color32::from_rgb(255, 80, 70)).clicked() {
                                        self.launch_match();
                                    }
                                    ui.add_space(8.0);
                                    if theme::chevron_button(ui, "DECK BUILDER", Vec2::new(250.0, 54.0), Color32::from_rgb(80, 170, 255)).clicked() {
                                        self.open_builder();
                                    }
                                });

                                if !self.lobby_msg.is_empty() {
                                    ui.add_space(8.0);
                                    ui.label(RichText::new(&self.lobby_msg).color(Color32::from_rgb(255, 185, 110)));
                                }
                            });

                            ui.add_space(14.0);
                            theme::panel_frame().inner_margin(12.0).show(ui, |ui| {
                                ui.set_width(620.0);
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(RichText::new("ON THE TABLE:").font(theme::display(14.0)).color(theme::CYAN_SOFT));
                                    ui.label(RichText::new("Orange = effect ready").color(Color32::from_rgb(255, 145, 20)));
                                    ui.label(RichText::new("Green = can play").color(Color32::from_rgb(55, 255, 110)));
                                    ui.label(RichText::new("Gold = yes / no").color(Color32::from_rgb(255, 220, 50)));
                                    ui.label(RichText::new("Cyan = pick").color(Color32::from_rgb(65, 210, 255)));
                                });
                                ui.horizontal(|ui| {
                                    if ui.button(if self.show_settings { "Hide settings" } else { "Settings" }).clicked() {
                                        self.show_settings = !self.show_settings;
                                    }
                                    let msg = if self.update_msg.is_empty() { format!("v{}", updater::CURRENT_VERSION) } else { self.update_msg.clone() };
                                    ui.label(RichText::new(msg).small().color(Color32::from_rgb(150, 200, 215)));
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        ui.label(RichText::new(format!("{} cards, {} saved decks", self.db.cards.len(), self.custom_decks.len())).small().weak());
                                    });
                                });
                                if self.show_settings {
                                    let mut changed = false;
                                    ui.add_space(6.0);
                                    ui.horizontal(|ui| {
                                        ui.label("Bot thinking time:");
                                        changed |= ui.add(egui::Slider::new(&mut self.settings.bot_delay_ms, 0..=2000).suffix(" ms")).changed();
                                    });
                                    changed |= ui.checkbox(&mut self.settings.auto_update, "Check for updates every launch and install them automatically").changed();
                                    if changed {
                                        crate::engine::BOT_DELAY_MS.store(self.settings.bot_delay_ms, std::sync::atomic::Ordering::Relaxed);
                                        self.remember_settings();
                                    }
                                }
                            });
                            ui.add_space(20.0);
                        });
                        });
                    });
            }
            Screen::DeckBuilder => {
                let mut go_back = false;
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE.fill(Color32::from_rgb(5, 22, 30)).inner_margin(10.0))
                    .show(ctx, |ui| {
                        let full = ctx.screen_rect();
                        theme::paint_backdrop(ui.painter(), full, 0.0);
                        ui.painter().rect_filled(full, 0.0, Color32::from_rgba_unmultiplied(2, 14, 20, 150));
                        render_deck_builder(ui, ctx, &mut self.builder, &mut self.db, &mut self.custom_decks, &mut self.textures, &mut go_back);
                    });
                if self.builder.scrape_rx.is_some() {
                    ctx.request_repaint();
                }
                if go_back { self.leave_builder(); }
            }
            Screen::Game => {
                self.poll_engine();
                let mut return_to_lobby = false;
                if let Some(ref handle) = self.game_handle {
                    render_board(ctx, &mut self.board, &handle.tx, &mut self.textures, &mut return_to_lobby);
                }
                if return_to_lobby {
                    self.game_handle = None;
                    self.net = None;
                    self.screen = Screen::Lobby;
                }
            }
        }
    }
}
