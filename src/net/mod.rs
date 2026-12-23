use crate::cards::{CardDataRecord, CardDb, CardDef, Format, IMPORTED_JSON_PATH};
use crate::engine::decks::validate_deck;
use crate::engine::decks::DeckList;
use crate::engine::protocol::{
    AnimEvent, DecisionAnswer, DecisionRequest, EngineMessage, EngineSnapshot, GameMode,
};
use crate::engine::state::GameState;
use crate::engine::GameHandle;
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;

pub const DEFAULT_PORT: u16 = 7878;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum NetMessage {
    Hello {
        player_name: String,
        format: Format,
        deck: DeckList,
        /// definitions of the guest's downloaded cards, so the host knows them
        #[serde(default)]
        cards: Vec<CardDataRecord>,
    },
    Welcome {
        player_idx: usize,
        host_name: String,
        format: Format,
    },
    Update {
        snapshot: EngineSnapshot,
        req: Option<DecisionRequest>,
        anims: Vec<AnimEvent>,
    },
    Answer(DecisionAnswer),
    Error(String),
    Chat { from: String, text: String },
}

fn send_json(stream: &mut TcpStream, msg: &NetMessage) -> Result<(), String> {
    let mut line = serde_json::to_string(msg).map_err(|e| e.to_string())?;
    line.push('\n');
    stream.write_all(line.as_bytes()).map_err(|e| e.to_string())?;
    stream.flush().map_err(|e| e.to_string())
}

fn read_json(reader: &mut BufReader<TcpStream>) -> Result<NetMessage, String> {
    let mut line = String::new();
    let n = reader.read_line(&mut line).map_err(|e| e.to_string())?;
    if n == 0 {
        return Err("Disconnected".into());
    }
    serde_json::from_str(line.trim()).map_err(|e| e.to_string())
}

/// Mask opponent's private hand cards and face-down deck/ride/gzone info so neither player can peek.
pub fn filter_snapshot_for(mut snap: EngineSnapshot, viewer_idx: usize) -> EngineSnapshot {
    let opp = 1 - viewer_idx;
    // the watcher must not give away cards the viewer cannot see
    snap.effects.retain(|e| e.owner == viewer_idx || matches!(e.zone.as_str(), "VC" | "RC" | "GC" | "order" | "crest"));
    for c in &mut snap.players[opp].hand {
        c.name = "Hidden Card".into();
        c.id = "__back__".into();
        c.image = "back.png".into();
        c.text.clear();
        c.face_up = false;
        c.power = 0;
        c.base_power = 0;
        c.shield = 0;
        c.grade = 0;
        c.trigger = None;
    }
    for c in &mut snap.players[opp].gzone_down {
        c.name = "Face-down G Unit".into();
        c.id = "__back__".into();
        c.image = "back.png".into();
        c.text.clear();
    }
    for c in &mut snap.players[opp].ridedeck {
        if !c.face_up {
            c.name = "Face-down Ride".into();
            c.id = "__back__".into();
            c.image = "back.png".into();
            c.text.clear();
        }
    }
    snap
}

/// The same for what moves on the table: a card that the other player draws or puts back stays
/// face down, and only its owner is told which card in hand can be used.
pub fn filter_anims_for(mut anims: Vec<AnimEvent>, viewer_idx: usize) -> Vec<AnimEvent> {
    let secret = |zone: &str| matches!(zone, "deck" | "hand" | "ridedeck" | "gzone");
    anims.retain(|a| !matches!(a, AnimEvent::EffectReady { owner, circle: None, .. } if *owner != viewer_idx));
    for a in &mut anims {
        if let AnimEvent::CardMoved { card_id, image, owner, from_zone, to_zone, face_up, .. } = a {
            if *owner != viewer_idx && (!*face_up || secret(from_zone) && secret(to_zone)) {
                *card_id = "__back__".into();
                *image = "back.png".into();
                *face_up = false;
            }
        }
    }
    anims
}

/// Normalize address input: "25.12.34.56" -> "25.12.34.56:7878"
pub fn normalize_addr(input: &str) -> String {
    let t = input.trim();
    if t.contains(':') {
        t.to_string()
    } else {
        format!("{}:{}", t, DEFAULT_PORT)
    }
}

/// Best-effort detection of Hamachi (25.x.x.x) and LAN IPv4 addresses.
pub fn detect_local_ips() -> (Option<String>, Option<String>) {
    let mut hamachi = None;
    let mut lan = None;

    // Cross-platform quick probe via OS command output (no extra crates needed)
    let output = if cfg!(target_os = "windows") {
        std::process::Command::new("ipconfig").output().ok()
    } else {
        std::process::Command::new("ip")
            .args(["-4", "addr", "show"])
            .output()
            .ok()
    };

    if let Some(out) = output {
        let text = String::from_utf8_lossy(&out.stdout);
        for token in text.split(|c: char| !(c.is_ascii_digit() || c == '.')) {
            if token.split('.').count() == 4
                && token.split('.').all(|p| p.parse::<u8>().is_ok())
                && !token.starts_with("127.")
                && !token.starts_with("0.")
                && !token.ends_with(".255")
            {
                if token.starts_with("25.") && hamachi.is_none() {
                    hamachi = Some(token.to_string());
                } else if lan.is_none() && (token.starts_with("192.168.") || token.starts_with("10.") || token.starts_with("172.")) {
                    lan = Some(token.to_string());
                }
            }
        }
    }

    if lan.is_none() {
        if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
            let _ = sock.connect("8.8.8.8:80");
            if let Ok(addr) = sock.local_addr() {
                let ip = addr.ip().to_string();
                if ip.starts_with("25.") {
                    hamachi = Some(ip);
                } else {
                    lan = Some(ip);
                }
            }
        }
    }

    (hamachi, lan)
}

pub enum HostStatus {
    Listening(String),
    Connected(String),
    Error(String),
    Chat(String),
    Disconnected(String),
}

/// The network side of a match: connection news and chat in, chat out.
pub struct NetSide {
    pub status: mpsc::Receiver<HostStatus>,
    pub chat: mpsc::Sender<String>,
}

type Writer = Arc<Mutex<TcpStream>>;

fn send_locked(w: &Writer, msg: &NetMessage) -> Result<(), String> {
    let mut s = w.lock().map_err(|_| "lock".to_string())?;
    send_json(&mut s, msg)
}

/// chat typed locally -> the other player
fn spawn_chat_writer(w: Writer, name: String) -> mpsc::Sender<String> {
    let (tx, rx) = mpsc::channel::<String>();
    thread::spawn(move || {
        while let Ok(text) = rx.recv() {
            if send_locked(&w, &NetMessage::Chat { from: name.clone(), text }).is_err() {
                break;
            }
        }
    });
    tx
}

/// records of the downloaded cards used in a deck (sent to the host on join)
pub fn imported_records_for(deck: &DeckList) -> Vec<CardDataRecord> {
    let ids: std::collections::HashSet<&String> = deck.ride.iter().chain(&deck.main).chain(&deck.g).collect();
    std::fs::read_to_string(IMPORTED_JSON_PATH)
        .ok()
        .and_then(|s| serde_json::from_str::<Vec<CardDataRecord>>(&s).ok())
        .unwrap_or_default()
        .into_iter()
        .filter(|r| ids.contains(&r.id))
        .collect()
}

/// Start hosting an authoritative Cardfight!! Vanguard match over Hamachi / LAN TCP.
pub fn start_host(
    port: u16,
    db: CardDb,
    format: Format,
    host_name: String,
    host_deck: DeckList,
    seed: u64,
) -> (GameHandle, NetSide) {
    let (ui_msg_tx, ui_msg_rx) = mpsc::channel();
    let (ui_ans_tx, ui_ans_rx) = mpsc::channel::<DecisionAnswer>();
    let (status_tx, status_rx) = mpsc::channel();
    let (chat_tx, chat_rx) = mpsc::channel::<String>();

    thread::spawn(move || {
        let mut db = db;
        let bind_addr = format!("0.0.0.0:{}", port);
        let listener = match TcpListener::bind(&bind_addr) {
            Ok(l) => l,
            Err(e) => {
                let _ = status_tx.send(HostStatus::Error(format!("Failed to bind {}: {}", bind_addr, e)));
                return;
            }
        };
        let _ = status_tx.send(HostStatus::Listening(bind_addr));

        let (stream, peer_addr) = match listener.accept() {
            Ok(s) => s,
            Err(e) => {
                let _ = status_tx.send(HostStatus::Error(format!("Accept failed: {}", e)));
                return;
            }
        };
        let _ = stream.set_nodelay(true);
        let read_stream = match stream.try_clone() {
            Ok(s) => s,
            Err(e) => {
                let _ = status_tx.send(HostStatus::Error(e.to_string()));
                return;
            }
        };
        let writer: Writer = Arc::new(Mutex::new(stream));
        let mut reader = BufReader::new(read_stream);

        let (guest_name, guest_deck, mut guest_cards) = match read_json(&mut reader) {
            Ok(NetMessage::Hello { player_name, deck, cards, .. }) => (player_name, deck, cards),
            Ok(other) => {
                let _ = status_tx.send(HostStatus::Error(format!("Unexpected handshake: {:?}", other)));
                return;
            }
            Err(e) => {
                let _ = status_tx.send(HostStatus::Error(format!("Handshake error: {}", e)));
                return;
            }
        };

        // cards the guest downloaded from the official site but the host does not have
        crate::cards::index::add_marks(&mut guest_cards);
        for rec in guest_cards {
            if !db.cards.contains_key(&rec.id) {
                let def = CardDef::from_record(rec);
                db.cards.insert(def.id.clone(), def);
            }
        }
        let guest_deck = guest_deck.tidy(&db);
        // the guest's deck must be legal for the host's format
        let mut problems = Vec::new();
        if guest_deck.format != format {
            problems.push(format!("This match is {:?}; your deck is {:?}.", format, guest_deck.format));
        }
        for id in guest_deck.ride.iter().chain(&guest_deck.main).chain(&guest_deck.g) {
            if !db.cards.contains_key(id) {
                problems.push(format!("Unknown card {}.", id));
                break;
            }
        }
        if problems.is_empty() {
            problems = validate_deck(&guest_deck, &db);
        }
        if !problems.is_empty() {
            let msg = format!("{}'s deck is not legal: {}", guest_name, problems.join(" "));
            let _ = send_locked(&writer, &NetMessage::Error(msg.clone()));
            let _ = status_tx.send(HostStatus::Error(msg));
            return;
        }

        let _ = send_locked(
            &writer,
            &NetMessage::Welcome {
                player_idx: 1,
                host_name: host_name.clone(),
                format,
            },
        );
        let _ = status_tx.send(HostStatus::Connected(format!("{} ({})", guest_name, peer_addr)));

        // host chat -> guest
        {
            let w = writer.clone();
            let name = host_name.clone();
            thread::spawn(move || {
                while let Ok(text) = chat_rx.recv() {
                    if send_locked(&w, &NetMessage::Chat { from: name.clone(), text }).is_err() {
                        break;
                    }
                }
            });
        }

        // Internal engine channels
        let (eng_msg_tx, eng_msg_rx) = mpsc::channel::<EngineMessage>();
        let (eng_ans_tx, eng_ans_rx) = mpsc::channel::<DecisionAnswer>();

        // Forward local host answers -> engine
        let eng_ans_tx_host = eng_ans_tx.clone();
        thread::spawn(move || {
            while let Ok(ans) = ui_ans_rx.recv() {
                if eng_ans_tx_host.send(ans).is_err() {
                    break;
                }
            }
        });

        // Forward remote guest answers -> engine; chat -> host UI
        let eng_ans_tx_guest = eng_ans_tx;
        let st = status_tx.clone();
        let gname = guest_name.clone();
        thread::spawn(move || {
            loop {
                match read_json(&mut reader) {
                    Ok(NetMessage::Answer(ans)) => {
                        // a guest may only answer for seat 1
                        let ans = match ans {
                            DecisionAnswer::Concede(_) => DecisionAnswer::Concede(1),
                            DecisionAnswer::Quit => DecisionAnswer::Concede(1),
                            a => a,
                        };
                        if eng_ans_tx_guest.send(ans).is_err() {
                            break;
                        }
                    }
                    Ok(NetMessage::Chat { from, text }) => {
                        let _ = st.send(HostStatus::Chat(format!("{}: {}", from, text)));
                    }
                    Ok(_) => {}
                    Err(e) => {
                        let _ = st.send(HostStatus::Disconnected(format!("{} disconnected ({}).", gname, e)));
                        break;
                    }
                }
            }
        });

        // Spawn authoritative game engine thread
        let h_name = host_name.clone();
        let g_name = guest_name.clone();
        thread::spawn(move || {
            let mut game = GameState::new(
                db,
                format,
                GameMode::HostNet,
                seed,
                [host_deck, guest_deck],
                Some(eng_msg_tx),
                Some(eng_ans_rx),
            );
            game.players[0].name = h_name;
            game.players[1].name = g_name;
            let _ = game.run();
        });

        // Relay engine updates to BOTH Host (seat 0) and Guest (seat 1) with hidden-info filtering
        while let Ok(EngineMessage::Update { snapshot, req, anims }) = eng_msg_rx.recv() {
            let req_for_host = req.clone().filter(|r| r.player == 0);
            let req_for_guest = req.filter(|r| r.player == 1);

            let host_snap = filter_snapshot_for(snapshot.clone(), 0);
            let _ = ui_msg_tx.send(EngineMessage::Update {
                snapshot: host_snap,
                req: req_for_host,
                anims: filter_anims_for(anims.clone(), 0),
            });

            let guest_snap = filter_snapshot_for(snapshot, 1);
            if send_locked(
                &writer,
                &NetMessage::Update {
                    snapshot: guest_snap,
                    req: req_for_guest,
                    anims: filter_anims_for(anims, 1),
                },
            )
            .is_err()
            {
                break;
            }
        }
    });

    (
        GameHandle {
            rx: ui_msg_rx,
            tx: ui_ans_tx,
        },
        NetSide { status: status_rx, chat: chat_tx },
    )
}

/// Join a Host's game over Hamachi / LAN TCP.
pub fn start_guest(
    addr: String,
    player_name: String,
    format: Format,
    deck: DeckList,
) -> Result<(GameHandle, NetSide), String> {
    let target = normalize_addr(&addr);
    let mut stream = TcpStream::connect(&target)
        .map_err(|e| format!("Could not connect to {} ({}). Check Hamachi/VPN is running and the port is allowed.", target, e))?;
    let _ = stream.set_nodelay(true);

    let cards = imported_records_for(&deck);
    send_json(
        &mut stream,
        &NetMessage::Hello {
            player_name: player_name.clone(),
            format,
            deck,
            cards,
        },
    )?;

    let read_stream = stream.try_clone().map_err(|e| e.to_string())?;
    let mut reader = BufReader::new(read_stream);

    match read_json(&mut reader)? {
        NetMessage::Welcome { .. } => {}
        NetMessage::Error(e) => return Err(e),
        other => return Err(format!("Unexpected welcome: {:?}", other)),
    }

    let writer: Writer = Arc::new(Mutex::new(stream));
    let (msg_tx, msg_rx) = mpsc::channel();
    let (ans_tx, ans_rx) = mpsc::channel::<DecisionAnswer>();
    let (status_tx, status_rx) = mpsc::channel();
    let _ = status_tx.send(HostStatus::Connected(format!("Connected to {}", target)));

    // Reader thread: Host -> Guest UI
    thread::spawn(move || loop {
        match read_json(&mut reader) {
            Ok(NetMessage::Update { snapshot, req, anims }) => {
                if msg_tx.send(EngineMessage::Update { snapshot, req, anims }).is_err() {
                    break;
                }
            }
            Ok(NetMessage::Chat { from, text }) => {
                let _ = status_tx.send(HostStatus::Chat(format!("{}: {}", from, text)));
            }
            Ok(NetMessage::Error(e)) => {
                let _ = status_tx.send(HostStatus::Error(e));
            }
            Ok(_) => {}
            Err(e) => {
                let _ = status_tx.send(HostStatus::Disconnected(format!("Host disconnected ({}).", e)));
                break;
            }
        }
    });

    // Writer thread: Guest UI -> Host
    let w = writer.clone();
    thread::spawn(move || {
        while let Ok(ans) = ans_rx.recv() {
            if send_locked(&w, &NetMessage::Answer(ans)).is_err() {
                break;
            }
        }
    });
    let chat = spawn_chat_writer(writer, player_name);

    Ok((
        GameHandle {
            rx: msg_rx,
            tx: ans_tx,
        },
        NetSide { status: status_rx, chat },
    ))
}
