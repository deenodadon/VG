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
use crate::engine::decks::{load_custom_decks, preset_decks, DeckList};
use crate::engine::protocol::{EngineMessage, GameMode};
use crate::engine::{start_game, GameHandle};
use crate::net::{deck_problems, detect_local_ips, start_guest, start_host, HostStatus, NetSide, DEFAULT_PORT};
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
    /// the window was asked to close, but a deck has changes that are not saved
    closing: bool,
    close_anyway: bool,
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
            closing: false,
            close_anyway: false,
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

    fn online(&self) -> bool {
        matches!(self.mode, GameMode::HostNet | GameMode::JoinNet)
    }

    /// The port to host on. Nothing typed means the usual one.
    fn port(&self) -> Option<u16> {
        let typed = self.host_port.trim();
        if typed.is_empty() { Some(DEFAULT_PORT) } else { typed.parse().ok().filter(|p| *p > 0) }
    }

    /// The address the friend has to type.
    fn address(&self, port: u16) -> Option<String> {
        self.hamachi_ip.as_ref().or(self.lan_ip.as_ref()).map(|ip| format!("{}:{}", ip, port))
    }

    fn launch_match(&mut self) {
        let decks = self.available_decks();
        if decks.is_empty() {
            self.lobby_msg = "No decks available for this format!".into();
            return;
        }
        let d1 = decks[self.p1_deck_idx.min(decks.len() - 1)].clone();
        let d2 = decks[self.p2_deck_idx.min(decks.len() - 1)].clone();
        // alone or against the bot an unfinished deck can be tried out, but not against a friend
        if self.online() && !deck_problems(&d1, self.format, &self.db).is_empty() {
            self.lobby_msg = format!("\"{}\" cannot be played against others yet, see above. Change it in the deck builder or choose another deck.", d1.name);
            return;
        }
        if let Some(empty) = [&d1, &d2].into_iter().take(if self.online() { 1 } else { 2 }).find(|d| d.main.is_empty()) {
            self.lobby_msg = format!("\"{}\" has no cards in its main deck.", empty.name);
            return;
        }
        let Some(port) = self.port().or((self.mode != GameMode::HostNet).then_some(0)) else {
            self.lobby_msg = format!("\"{}\" is not a port. It is a number from 1 to 65535, usually {}.", self.host_port.trim(), DEFAULT_PORT);
            return;
        };
        self.lobby_msg.clear();
        let seed: u64 = rand::thread_rng().gen();
        self.board = BoardUiState::new();
        self.net = None;
        self.remember_settings();
        let name = Some(self.player_name.trim()).filter(|n| !n.is_empty()).map(String::from);
        self.screen = Screen::Game;
        match self.mode {
            GameMode::HostNet => {
                let (handle, net) = start_host(port, self.db.clone(), self.format, name.unwrap_or("Player 1".into()), d1, seed);
                self.board.local_player = 0;
                self.game_handle = Some(handle);
                self.net = Some(net);
                self.board.net_status = "Opening the port…".into();
            }
            GameMode::JoinNet => {
                let (handle, net) = start_guest(self.join_addr.clone(), name.unwrap_or("Player 2".into()), self.format, d1);
                self.board.local_player = 1;
                self.game_handle = Some(handle);
                self.net = Some(net);
                self.board.net_status = format!("Connecting to {}…", self.join_addr.trim());
            }
            _ => {
                self.board.local_player = 0;
                self.board.solo = self.mode == GameMode::Solo;
                self.game_handle = Some(start_game(self.db.clone(), self.format, self.mode, [d1, d2], seed));
            }
        }
    }

    /// Back to the lobby. An online match is hung up, so the friend's game notices.
    fn leave_table(&mut self, why: String) {
        self.game_handle = None;
        self.net = None;
        self.lobby_msg = why;
        self.screen = Screen::Lobby;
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
        if let Some(ref handle) = self.game_handle {
            while let Ok(msg) = handle.rx.try_recv() {
                match msg {
                    EngineMessage::Update { snapshot, req, anims } => self.board.show(snapshot, req, anims),
                    EngineMessage::Stopped(why) => self.board.end(why),
                }
            }
        }
        let news: Vec<HostStatus> = self.net.iter().flat_map(|n| n.status.try_iter()).collect();
        for st in news {
            match st {
                HostStatus::Listening(port) => {
                    let at = self.address(port).map(|a| format!("Your address: {}", a)).unwrap_or(format!("Port: {}", port));
                    self.board.net_status = format!("Waiting for your friend to join.\n{}", at);
                }
                HostStatus::Refused(why) => self.board.net_status = format!("{}\nWaiting for another try.", why),
                HostStatus::Connected(info) => self.board.net_status = info,
                HostStatus::Note(text) => self.board.chat_log.push(format!("— {}", text)),
                HostStatus::Chat(line) => self.board.chat_log.push(line),
                // there is no table yet: the lobby says what is wrong
                HostStatus::Error(e) | HostStatus::Disconnected(e) if self.board.snapshot.is_none() => return self.leave_table(e),
                HostStatus::Error(e) => self.board.end(e),
                HostStatus::Disconnected(e) => {
                    self.board.net_status = e.clone();
                    // the host's game goes on to its end by itself
                    if self.board.local_player == 1 { self.board.end(e); }
                }
            }
        }
        if let Some(text) = self.board.chat_out.take() {
            if let Some(net) = &self.net {
                let _ = net.chat.send(text.clone());
                self.board.chat_log.push(format!("{}: {}", self.player_name, text));
            }
        }
    }
}

impl VanguardApp {
    /// Closing the window must not throw away a deck without a word.
    fn ask_before_closing(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) && !self.close_anyway && self.builder.has_unsaved(&self.custom_decks) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.closing = true;
        }
        if !self.closing { return; }
        let window = egui::Modal::new(egui::Id::new("closing")).show(ctx, |ui| {
            ui.set_max_width(420.0);
            ui.label(RichText::new(format!("\"{}\" has changes that are not saved.", card_inspector::drawable(self.builder.unsaved_name(&self.custom_decks)))).size(17.0).color(Color32::WHITE));
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.button(RichText::new("Keep the game open").strong()).clicked() { self.closing = false; }
                if ui.button("Close without saving").clicked() {
                    self.close_anyway = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
        });
        if window.should_close() { self.closing = false; }
    }
}

impl eframe::App for VanguardApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.ask_before_closing(ctx);
        self.poll_updater();
        self.poll_texts();
        if self.update_rx.is_some() && !self.update_installed {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
        if self.update_installed {
            let building = self.screen != Screen::Game && self.builder.has_unsaved(&self.custom_decks);
            if self.screen != Screen::Game && !building && !self.builder.is_loading() {
                // nothing in progress: restart straight into the new version
                if let Some(exe) = self.launch_exe.clone() {
                    self.remember_settings();
                    updater::restart(&exe);
                }
            } else {
                egui::TopBottomPanel::bottom("update_bar").show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        let when = if building { "It starts as soon as your deck is saved." } else if self.screen == Screen::Game { "It starts when the match is over." } else { "It starts as soon as the cards are here." };
                        ui.label(RichText::new(format!("A new version is installed. {}", when)).color(Color32::from_rgb(120, 235, 165)));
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

                        let compact = full.height() < 740.0;
                        let title_y = full.top() + if compact { 80.0 } else { 104.0 };
                        theme::title(ui.painter(), Pos2::new(full.center().x, title_y), t);
                        ui.painter().text(
                            Pos2::new(full.center().x, title_y + 56.0),
                            egui::Align2::CENTER_CENTER,
                            "AUTOMATED FIGHTS   •   STANDARD & PREMIUM   •   OFFICIAL CARD LIST",
                            theme::display(14.5),
                            theme::CYAN_SOFT,
                        );

                        egui::ScrollArea::vertical().show(ui, |ui| {
                            ui.vertical_centered(|ui| {
                                ui.add_space(if compact { 150.0 } else { 184.0 });
                                let card_w = (full.width() - 60.0).clamp(600.0, 680.0);

                                // Main beveled command card
                                let resp = egui::Frame::NONE
                                    .fill(theme::PANEL_BG)
                                    .stroke(egui::Stroke::new(1.4_f32, theme::a(theme::CYAN, 175)))
                                    .corner_radius(8.0)
                                    .inner_margin(egui::Margin::symmetric(22, 16))
                                    .show(ui, |ui| {
                                        ui.set_width(card_w - 44.0);
                                        ui.spacing_mut().item_spacing.y = 8.0;

                                        // FORMAT row
                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new("FORMAT").font(theme::display(14.5)).color(theme::CYAN_SOFT));
                                            ui.add_space(6.0);
                                            if theme::chevron_toggle(ui, "Standard  (Ride Deck / Energy)", self.format == Format::Standard, Color32::from_rgb(28, 152, 194)).clicked() {
                                                self.choose_format(Format::Standard);
                                            }
                                            if theme::chevron_toggle(ui, "Premium  (G Zone / Stride)", self.format == Format::Premium, Color32::from_rgb(196, 128, 32)).clicked() {
                                                self.choose_format(Format::Premium);
                                            }
                                        });

                                        // MODE row
                                        ui.horizontal_wrapped(|ui| {
                                            ui.label(RichText::new("MODE").font(theme::display(14.5)).color(theme::CYAN_SOFT));
                                            ui.add_space(18.0);
                                            for (m, label) in [
                                                (GameMode::VsBot, "Vs Bot"),
                                                (GameMode::Solo, "Solo"),
                                                (GameMode::HostNet, "Host Online"),
                                                (GameMode::JoinNet, "Join Online"),
                                                (GameMode::BotVsBot, "Watch Bots"),
                                            ] {
                                                if theme::chevron_toggle(ui, label, self.mode == m, Color32::from_rgb(30, 150, 190)).clicked() {
                                                    self.mode = m;
                                                }
                                            }
                                        });

                                        if matches!(self.mode, GameMode::HostNet | GameMode::JoinNet) {
                                            ui.add_space(2.0);
                                            egui::Frame::NONE
                                                .fill(Color32::from_rgba_unmultiplied(8, 34, 48, 224))
                                                .stroke(egui::Stroke::new(1.2_f32, theme::a(theme::CYAN, 175)))
                                                .corner_radius(5.0)
                                                .inner_margin(10.0)
                                                .show(ui, |ui| {
                                                    ui.horizontal(|ui| {
                                                        ui.label("Your name:");
                                                        ui.add(egui::TextEdit::singleline(&mut self.player_name).char_limit(24).desired_width(170.0));
                                                    });
                                                    if self.mode == GameMode::HostNet {
                                                        ui.horizontal(|ui| {
                                                            ui.label("Port:");
                                                            ui.add(egui::TextEdit::singleline(&mut self.host_port).desired_width(80.0).hint_text(DEFAULT_PORT.to_string()));
                                                            if ui.button("Refresh IPs").clicked() {
                                                                let (h, l) = detect_local_ips();
                                                                self.hamachi_ip = h;
                                                                self.lan_ip = l;
                                                            }
                                                        });
                                                        let address = self.port().map(|p| self.address(p));
                                                        ui.horizontal(|ui| match address {
                                                            None => { ui.label(RichText::new("The port must be a number from 1 to 65535.").color(Color32::from_rgb(255, 185, 110))); }
                                                            Some(None) => { ui.label(RichText::new("The address of this computer was not found.").color(Color32::from_rgb(255, 185, 110))); }
                                                            Some(Some(a)) => {
                                                                let label = if self.hamachi_ip.is_some() { "Hamachi IP:" } else { "LAN IP:" };
                                                                ui.label(RichText::new(format!("{} {}", label, a)).strong().color(Color32::from_rgb(120, 235, 165)));
                                                                if ui.small_button("Copy").clicked() { ctx.copy_text(a); }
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
                                        }

                                        // Deck matchup divider
                                        ui.add_space(2.0);
                                        let (div, _) = ui.allocate_exact_size(Vec2::new(card_w - 44.0, 1.0), egui::Sense::hover());
                                        ui.painter().hline(div.x_range(), div.center().y, egui::Stroke::new(1.0_f32, theme::a(theme::CYAN, 65)));
                                        ui.add_space(2.0);

                                        // Sleek VS Deck Matchup selectors
                                        let decks = self.available_decks();
                                        let p1_label = decks.get(self.p1_deck_idx).map(|d| d.name.as_str()).unwrap_or("None");
                                        let p2_label = decks.get(self.p2_deck_idx).map(|d| d.name.as_str()).unwrap_or("None");
                                        let inner_w = card_w - 44.0;
                                        let show_opp = !self.online();
                                        let vs_w = 38.0;
                                        let slot_w = if show_opp { (inner_w - vs_w - 16.0) * 0.5 } else { inner_w };
                                        let combo_w = (slot_w - 22.0).max(160.0);
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 8.0;
                                            // Player 1 deck card
                                            let p1_ok = decks.get(self.p1_deck_idx).is_some_and(|d| deck_problems(d, self.format, &self.db).is_empty());
                                            egui::Frame::NONE
                                                .fill(Color32::from_rgba_unmultiplied(46, 16, 22, 175))
                                                .stroke(egui::Stroke::new(1.2_f32, theme::a(theme::RED_TEAM, 195)))
                                                .corner_radius(5.0)
                                                .inner_margin(egui::Margin::symmetric(10, 8))
                                                .show(ui, |ui| {
                                                    ui.set_width(combo_w);
                                                    ui.vertical(|ui| {
                                                        ui.spacing_mut().item_spacing.y = 4.0;
                                                        ui.horizontal(|ui| {
                                                            ui.label(RichText::new(if self.mode == GameMode::BotVsBot { "BOT A DECK" } else { "YOUR DECK" }).font(theme::display(13.5)).color(Color32::from_rgb(255, 148, 142)));
                                                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                                let (tag, col) = if p1_ok { ("READY", Color32::from_rgb(90, 235, 145)) } else { ("CHECK", theme::GOLD) };
                                                                ui.label(RichText::new(tag).font(theme::display(12.0)).color(col));
                                                            });
                                                        });
                                                        egui::ComboBox::from_id_salt("p1_deck").selected_text(p1_label).width(combo_w).show_ui(ui, |ui| {
                                                            for (i, d) in decks.iter().enumerate() {
                                                                ui.selectable_value(&mut self.p1_deck_idx, i, &d.name);
                                                            }
                                                        });
                                                    });
                                                });

                                            if show_opp {
                                                // VS emblem
                                                let (vsr, _) = ui.allocate_exact_size(Vec2::new(vs_w - 8.0, 52.0), egui::Sense::hover());
                                                theme::outlined_text(ui.painter(), vsr.center(), egui::Align2::CENTER_CENTER, "VS", theme::display(22.0), theme::GOLD, Color32::from_rgb(20, 12, 0));

                                                // Opponent deck card
                                                let p2_ok = decks.get(self.p2_deck_idx).is_some_and(|d| deck_problems(d, self.format, &self.db).is_empty());
                                                egui::Frame::NONE
                                                    .fill(Color32::from_rgba_unmultiplied(10, 28, 52, 175))
                                                    .stroke(egui::Stroke::new(1.2_f32, theme::a(theme::BLUE_TEAM, 195)))
                                                    .corner_radius(5.0)
                                                    .inner_margin(egui::Margin::symmetric(10, 8))
                                                    .show(ui, |ui| {
                                                        ui.set_width(combo_w);
                                                        ui.vertical(|ui| {
                                                            ui.spacing_mut().item_spacing.y = 4.0;
                                                            ui.horizontal(|ui| {
                                                                ui.label(RichText::new(if self.mode == GameMode::BotVsBot { "BOT B DECK" } else { "OPPONENT DECK" }).font(theme::display(13.5)).color(Color32::from_rgb(138, 198, 255)));
                                                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                                    let (tag, col) = if p2_ok { ("READY", Color32::from_rgb(90, 235, 145)) } else { ("CHECK", theme::GOLD) };
                                                                    ui.label(RichText::new(tag).font(theme::display(12.0)).color(col));
                                                                });
                                                            });
                                                            egui::ComboBox::from_id_salt("p2_deck").selected_text(p2_label).width(combo_w).show_ui(ui, |ui| {
                                                                for (i, d) in decks.iter().enumerate() {
                                                                    ui.selectable_value(&mut self.p2_deck_idx, i, &d.name);
                                                                }
                                                            });
                                                        });
                                                    });
                                            }
                                        });

                                        let mut played = vec![self.p1_deck_idx];
                                        if !self.online() && self.p2_deck_idx != self.p1_deck_idx { played.push(self.p2_deck_idx); }
                                        for deck in played.into_iter().filter_map(|i| decks.get(i)) {
                                            let problems = deck_problems(deck, self.format, &self.db);
                                            if problems.is_empty() { continue; }
                                            let (what, color) = if self.online() { ("cannot be played against others yet", Color32::from_rgb(255, 130, 110)) } else { ("is not a legal deck yet", Color32::from_rgb(255, 205, 120)) };
                                            ui.label(RichText::new(card_inspector::drawable(&format!("\"{}\" {}: {}", deck.name, what, problems.join(" ")))).small().color(color));
                                        }

                                        ui.add_space(10.0);
                                        let start_lbl = match self.mode {
                                            GameMode::HostNet => "HOST MATCH",
                                            GameMode::JoinNet => "JOIN MATCH",
                                            GameMode::BotVsBot => "WATCH THE FIGHT",
                                            _ => "STAND UP!  START",
                                        };
                                        ui.horizontal(|ui| {
                                            let btn_total = card_w - 44.0;
                                            let start_w = btn_total * 0.58;
                                            let build_w = btn_total - start_w - 10.0;
                                            if theme::chevron_button(ui, start_lbl, Vec2::new(start_w, 54.0), Color32::from_rgb(255, 76, 68)).clicked() {
                                                self.launch_match();
                                            }
                                            ui.add_space(2.0);
                                            if theme::chevron_button(ui, "DECK BUILDER", Vec2::new(build_w, 54.0), Color32::from_rgb(56, 178, 255)).clicked() {
                                                self.open_builder();
                                            }
                                        });

                                        if !self.lobby_msg.is_empty() {
                                            ui.add_space(6.0);
                                            ui.label(RichText::new(&self.lobby_msg).color(Color32::from_rgb(255, 185, 110)));
                                        }
                                    });
                                let pr = resp.response.rect;
                                let cs = egui::Stroke::new(2.5_f32, theme::CYAN);
                                for (p0, p1) in [
                                    (pr.left_top(), pr.left_top() + Vec2::new(28.0, 0.0)),
                                    (pr.left_top(), pr.left_top() + Vec2::new(0.0, 22.0)),
                                    (pr.right_top(), pr.right_top() + Vec2::new(-28.0, 0.0)),
                                    (pr.right_top(), pr.right_top() + Vec2::new(0.0, 22.0)),
                                    (pr.left_bottom(), pr.left_bottom() + Vec2::new(28.0, 0.0)),
                                    (pr.left_bottom(), pr.left_bottom() + Vec2::new(0.0, -22.0)),
                                    (pr.right_bottom(), pr.right_bottom() + Vec2::new(-28.0, 0.0)),
                                    (pr.right_bottom(), pr.right_bottom() + Vec2::new(0.0, -22.0)),
                                ] {
                                    ui.painter().line_segment([p0, p1], cs);
                                }

                                ui.add_space(12.0);
                                // Compact footer strip with glowing status legend pills
                                egui::Frame::NONE
                                    .fill(Color32::from_rgba_unmultiplied(5, 18, 28, 220))
                                    .stroke(egui::Stroke::new(1.2_f32, theme::a(theme::PANEL_BORDER, 155)))
                                    .corner_radius(6.0)
                                    .inner_margin(egui::Margin::symmetric(16, 10))
                                    .show(ui, |ui| {
                                        ui.set_width(card_w - 32.0);
                                        ui.horizontal_wrapped(|ui| {
                                            ui.spacing_mut().item_spacing.x = 6.0;
                                            ui.label(RichText::new("SIGNALS").font(theme::display(13.0)).color(theme::CYAN_SOFT));
                                            theme::status_pill(ui, Color32::from_rgb(255, 145, 20), "Effect Ready");
                                            theme::status_pill(ui, Color32::from_rgb(55, 255, 110), "Can Play");
                                            theme::status_pill(ui, Color32::from_rgb(255, 220, 50), "Yes / No");
                                            theme::status_pill(ui, Color32::from_rgb(65, 210, 255), "Pick Target");
                                        });
                                        ui.add_space(6.0);
                                        ui.horizontal(|ui| {
                                            if ui.button(if self.show_settings { "Hide settings" } else { "Settings" }).clicked() {
                                                self.show_settings = !self.show_settings;
                                            }
                                            let msg = if self.update_msg.is_empty() { format!("v{}", updater::CURRENT_VERSION) } else { self.update_msg.clone() };
                                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                ui.label(RichText::new(format!("{} cards  •  {} saved decks", self.db.cards.len(), self.custom_decks.len())).small().color(Color32::from_rgb(142, 192, 212)));
                                                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                                    ui.add(egui::Label::new(RichText::new(msg).small().color(Color32::from_rgb(138, 186, 204))).wrap());
                                                });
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
                                ui.add_space(14.0);
                            });
                        });
                    });
            }
            Screen::DeckBuilder => {
                let mut go_back = false;
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE.fill(theme::TEAL_DEEP).inner_margin(8.0))
                    .show(ctx, |ui| {
                        let full = ctx.screen_rect();
                        theme::paint_backdrop(ui.painter(), full, 0.0);
                        ui.painter().rect_filled(full, 0.0, Color32::from_rgba_unmultiplied(2, 10, 18, 145));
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
                if return_to_lobby { self.leave_table(String::new()); }
            }
        }
    }
}
