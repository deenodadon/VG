use crate::cards::{CardDataRecord, CardDb, CardDef, Format, IMPORTED_JSON_PATH};
use crate::engine::decks::validate_deck;
use crate::engine::decks::DeckList;
use crate::engine::protocol::{
    AnimEvent, CardSnap, DecisionAnswer, DecisionRequest, EngineMessage, EngineSnapshot, GameMode,
};
use crate::engine::state::GameState;
use crate::engine::GameHandle;
use crate::updater::CURRENT_VERSION;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream, ToSocketAddrs, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::Duration;

pub const DEFAULT_PORT: u16 = 7878;

/// How long to try to reach the host.
const REACH: Duration = Duration::from_secs(8);
/// How long the host may take for its first message: it may be greeting somebody else.
const GREET: Duration = Duration::from_secs(15);
/// A guest speaks first, and at once.
const HELLO: Duration = Duration::from_secs(6);
/// Both sides send a sign of life this often. After a minute of silence the line is dead.
const BEAT: Duration = Duration::from_secs(5);
const SILENCE: Duration = Duration::from_secs(60);
/// Longer than any message of the game.
const LONGEST: u64 = 32 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum NetMessage {
    Hello {
        player_name: String,
        format: Format,
        deck: DeckList,
        /// definitions of the guest's downloaded cards, so the host knows them
        #[serde(default)]
        cards: Vec<CardDataRecord>,
        /// empty before 0.2.22
        #[serde(default)]
        version: String,
    },
    Welcome {
        player_idx: usize,
        host_name: String,
        format: Format,
        #[serde(default)]
        version: String,
    },
    Update {
        snapshot: EngineSnapshot,
        req: Option<DecisionRequest>,
        anims: Vec<AnimEvent>,
    },
    Answer(DecisionAnswer),
    Error(String),
    Chat { from: String, text: String },
    /// "still here"; only for games that have told their version, older ones do not know it
    Ping,
}

fn send_json(stream: &mut TcpStream, msg: &NetMessage) -> Result<(), String> {
    let mut line = serde_json::to_string(msg).map_err(|e| e.to_string())?;
    line.push('\n');
    stream.write_all(line.as_bytes()).map_err(|e| e.to_string())?;
    stream.flush().map_err(|e| e.to_string())
}

/// What comes over the line.
enum Heard {
    Said(NetMessage),
    /// something this version does not understand
    Strange,
    /// nothing for longer than the line may be silent
    Silent,
    Gone,
}

fn hear(reader: &mut BufReader<TcpStream>) -> Heard {
    let mut line = Vec::new();
    match reader.by_ref().take(LONGEST).read_until(b'\n', &mut line) {
        Ok(_) if line.last() != Some(&b'\n') => Heard::Gone,
        Ok(_) => serde_json::from_slice(&line).map_or(Heard::Strange, Heard::Said),
        Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => Heard::Silent,
        Err(_) => Heard::Gone,
    }
}

/// A card whose face the viewer may not see.
fn hide(c: &mut CardSnap, name: &str) {
    *c = CardSnap {
        uid: c.uid,
        owner: c.owner,
        zone: std::mem::take(&mut c.zone),
        circle: c.circle.take(),
        rest: c.rest,
        heart: c.heart,
        is_boosting: c.is_boosting,
        is_attacking: c.is_attacking,
        is_target: c.is_target,
        id: "__back__".into(),
        name: name.into(),
        card_type: crate::cards::CardType::Unit,
        face_up: false,
        grade: 0,
        base_power: 0,
        power: 0,
        shield: 0,
        critical: 0,
        drive: 0,
        trigger: None,
        image: "back.png".into(),
        text: String::new(),
        notes: Vec::new(),
        under: std::mem::take(&mut c.under),
    };
}

/// Zones whose face-down cards everyone may look at (names as in `PlayerSnap::other_zones`).
const PUBLIC: [&str; 3] = ["Order Zone", "Prison", "Removed"];

/// Mask opponent's private hand cards and face-down deck/ride/gzone info so neither player can peek.
pub fn filter_snapshot_for(mut snap: EngineSnapshot, viewer_idx: usize) -> EngineSnapshot {
    let opp = 1 - viewer_idx;
    let p = &mut snap.players[opp];
    for c in &mut p.hand { hide(c, "Hidden Card"); }
    for c in &mut p.gzone_down { hide(c, "Face-down G Unit"); }
    for c in p.ridedeck.iter_mut().filter(|c| !c.face_up) { hide(c, "Face-down Ride"); }
    // the first vanguard before "Stand up", and what an effect has bound face down or put under
    // a unit. The other zones are public, whichever way a card lies there: damage (4.11.2.1),
    // circles with a locked card (4.9.3.1), order zone (4.17.2), removed (7.19.2).
    let mut secret = HashSet::new();
    let mut hide_down = |c: &mut CardSnap| if !c.face_up && c.owner == opp {
        secret.insert(c.uid);
        hide(c, "Face-down card");
    };
    for c in p.circles.values_mut() {
        hide_down(c);
        c.under.iter_mut().for_each(&mut hide_down);
    }
    for p in &mut snap.players {
        for (_, zone) in p.other_zones.iter_mut().filter(|z| !PUBLIC.contains(&z.0.as_str())) { zone.iter_mut().for_each(&mut hide_down); }
    }
    // the watcher must not give away cards the viewer cannot see
    snap.effects.retain(|e| e.owner == viewer_idx || !secret.contains(&e.uid) && matches!(e.zone.as_str(), "VC" | "RC" | "GC" | "order" | "crest"));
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

/// The engine speaks to seat 0: "VICTORY!" is the host's. The guest hears it the other way round.
fn result_for_guest(anims: &mut [AnimEvent], snap: &EngineSnapshot) {
    let Some(winner) = snap.winner.filter(|_| snap.over) else { return };
    let name = format!("{} WINS!", snap.players[winner].name.to_uppercase());
    for a in anims {
        if let AnimEvent::Banner { title, color, .. } = a {
            if *title != "VICTORY!" && *title != name { continue; }
            (*title, *color) = if winner == 1 { ("VICTORY!".into(), [255, 215, 70]) } else { (name.clone(), [255, 95, 95]) };
        }
    }
}

/// Normalize address input: "25.12.34.56" -> "25.12.34.56:7878"
pub fn normalize_addr(input: &str) -> String {
    let t: String = input.chars().filter(|c| !c.is_whitespace()).collect();
    if t.contains(':') {
        t
    } else {
        format!("{}:{}", t, DEFAULT_PORT)
    }
}

/// Best-effort detection of Hamachi (25.x.x.x) and LAN IPv4 addresses.
pub fn detect_local_ips() -> (Option<String>, Option<String>) {
    let mut ask = std::process::Command::new(if cfg!(windows) { "ipconfig" } else { "ip" });
    if !cfg!(windows) { ask.args(["-4", "addr", "show"]); }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        ask.creation_flags(0x0800_0000); // no console window
    }
    let list = ask.output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    // the address this computer reaches others with
    let main = UdpSocket::bind("0.0.0.0:0").and_then(|s| s.connect("8.8.8.8:80").and_then(|_| s.local_addr())).map(|a| a.ip().to_string());
    pick_addresses(&list, main.ok())
}

/// The Hamachi address and the one of the local network. The list of the system also names
/// networks of virtual machines, often first: those are only taken if there is nothing better.
fn pick_addresses(list: &str, main: Option<String>) -> (Option<String>, Option<String>) {
    let ours = |a: &&str| a.split('.').count() == 4 && a.split('.').all(|p| p.parse::<u8>().is_ok()) && !["127.", "0.", "255.", "169.254."].iter().any(|n| a.starts_with(n)) && !a.ends_with(".255");
    let all: Vec<&str> = main.as_deref().into_iter().chain(list.split(|c: char| !(c.is_ascii_digit() || c == '.'))).filter(ours).collect();
    let hamachi = all.iter().find(|a| a.starts_with("25."));
    let lan = all.iter().find(|a| ["192.168.", "10.", "172."].iter().any(|n| a.starts_with(n)))
        .or(all.first().filter(|a| main.as_deref() == Some(**a) && !a.starts_with("25.")));
    (hamachi.map(|a| a.to_string()), lan.map(|a| a.to_string()))
}

pub enum HostStatus {
    /// the port is open
    Listening(u16),
    /// somebody came, but cannot play; the port stays open
    Refused(String),
    Connected(String),
    /// for the chat: something to know that changes nothing
    Note(String),
    /// the match cannot start or go on
    Error(String),
    Chat(String),
    /// the other player is gone
    Disconnected(String),
}

/// The connection of a match. When the table is left it is closed: the threads of the match
/// end, the port is free again, and the other player's game notices.
#[derive(Default)]
struct Link {
    closed: AtomicBool,
    stream: Mutex<Option<TcpStream>>,
}

impl Link {
    fn is_open(&self) -> bool {
        !self.closed.load(Ordering::SeqCst)
    }

    /// The connection to close. False if the table was left in the meantime.
    fn hold(&self, stream: &TcpStream) -> bool {
        *self.stream.lock().unwrap_or_else(|e| e.into_inner()) = stream.try_clone().ok();
        if !self.is_open() { self.close(); }
        self.is_open()
    }

    fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
        if let Some(s) = self.stream.lock().unwrap_or_else(|e| e.into_inner()).take() { let _ = s.shutdown(Shutdown::Both); }
    }
}

/// The network side of a match: connection news and chat in, chat out. Dropping it hangs up.
pub struct NetSide {
    pub status: mpsc::Receiver<HostStatus>,
    pub chat: mpsc::Sender<String>,
    link: Arc<Link>,
}

impl Drop for NetSide {
    fn drop(&mut self) {
        self.link.close();
    }
}

type Writer = Arc<Mutex<TcpStream>>;

fn send_locked(w: &Writer, msg: &NetMessage) -> Result<(), String> {
    let mut s = w.lock().map_err(|_| "lock".to_string())?;
    send_json(&mut s, msg)
}

/// chat typed locally -> the other player
fn spawn_chat_writer(w: Writer, name: String, rx: mpsc::Receiver<String>) {
    thread::spawn(move || {
        while let Ok(text) = rx.recv() {
            if send_locked(&w, &NetMessage::Chat { from: name.clone(), text }).is_err() {
                break;
            }
        }
    });
}

/// The two games look after each other, so that neither waits forever for one that has lost
/// its connection. Only if the other one says its version: an older game sends no sign of life.
fn keep_alive(w: &Writer, reader: &BufReader<TcpStream>, link: &Arc<Link>, version: &str) {
    let _ = reader.get_ref().set_read_timeout(if version.is_empty() { None } else { Some(SILENCE) });
    if version.is_empty() { return; }
    let (w, link) = (w.clone(), link.clone());
    thread::spawn(move || {
        while link.is_open() && send_locked(&w, &NetMessage::Ping).is_ok() { thread::sleep(BEAT); }
    });
}

/// Both games should be the same version.
fn versions_differ(name: &str, theirs: &str) -> Option<HostStatus> {
    let v = if theirs.is_empty() { "an older version" } else { theirs };
    (theirs != CURRENT_VERSION).then(|| HostStatus::Note(format!("{} plays with {}, you have {}. Start both games again so they update: different versions can go wrong together.", name, v, CURRENT_VERSION)))
}

/// records of the downloaded cards used in a deck (sent to the host on join)
pub fn imported_records_for(deck: &DeckList) -> Vec<CardDataRecord> {
    let ids: HashSet<&String> = deck.ride.iter().chain(&deck.main).chain(&deck.g).collect();
    crate::cards::saved_records(IMPORTED_JSON_PATH).into_iter().filter(|r| ids.contains(&r.id)).collect()
}

/// Why this deck cannot be played in this match.
pub fn deck_problems(deck: &DeckList, format: Format, db: &CardDb) -> Vec<String> {
    if deck.format != format {
        return vec![format!("This match is {}, and the deck is for {}.", format.label(), deck.format.label())];
    }
    validate_deck(deck, db)
}

/// Someone who has connected and may play.
struct Guest {
    name: String,
    deck: DeckList,
    version: String,
    writer: Writer,
    reader: BufReader<TcpStream>,
}

/// Greet somebody who connects. Err: why they cannot play, if it was a game that called.
fn greet(stream: TcpStream, link: &Link, db: &mut CardDb, format: Format) -> Result<Guest, Option<String>> {
    // on Windows it takes this over from the listener
    stream.set_nonblocking(false).map_err(|_| None)?;
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(HELLO));
    let _ = stream.set_write_timeout(Some(SILENCE));
    if !link.hold(&stream) { return Err(None); }
    let mut reader = BufReader::new(stream.try_clone().map_err(|_| None)?);
    let writer: Writer = Arc::new(Mutex::new(stream));
    let (player_name, deck, mut cards, version) = match hear(&mut reader) {
        Heard::Said(NetMessage::Hello { player_name, deck, cards, version, .. }) => (player_name, deck, cards, version),
        Heard::Said(_) | Heard::Strange => {
            let _ = send_locked(&writer, &NetMessage::Error("The two games do not understand each other. Start both again so they update, then join again.".into()));
            return Err(Some("Somebody tried to join with a game that this one does not understand. Start both games again so they update.".into()));
        }
        _ => return Err(None),
    };
    let name = if player_name.trim().is_empty() { "Your friend".to_string() } else { player_name };

    // cards the guest downloaded from the official site but the host does not have
    crate::cards::index::add_marks(&mut cards);
    for rec in cards {
        if !db.cards.contains_key(&rec.id) {
            let def = CardDef::from_record(rec);
            db.cards.insert(def.id.clone(), def);
        }
    }
    let deck = deck.tidy(db);
    // the guest's deck must be legal for the host's format
    let problems = deck_problems(&deck, format, db);
    if !problems.is_empty() {
        let msg = format!("{}'s deck is not legal: {}", name, problems.join(" "));
        let _ = send_locked(&writer, &NetMessage::Error(msg.clone()));
        return Err(Some(msg));
    }
    Ok(Guest { name, deck, version, writer, reader })
}

/// Open the port. The table left a moment ago may still be closing it.
fn open_port(port: u16, link: &Link) -> Result<TcpListener, String> {
    let mut tries = 0;
    loop {
        match TcpListener::bind(("0.0.0.0", port)).and_then(|l| l.set_nonblocking(true).map(|_| l)) {
            Ok(l) => return Ok(l),
            Err(_) if tries < 15 && link.is_open() => { tries += 1; thread::sleep(Duration::from_millis(150)); }
            Err(e) if e.kind() == ErrorKind::AddrInUse => return Err(format!("Port {} is already in use, perhaps by another copy of the game that is still open. Close it or choose another port.", port)),
            Err(e) => return Err(format!("Port {} could not be opened: {}", port, e)),
        }
    }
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
    let link = Arc::new(Link::default());
    let side = NetSide { status: status_rx, chat: chat_tx, link: link.clone() };

    thread::spawn(move || {
        let listener = match open_port(port, &link) {
            Ok(l) => l,
            Err(e) => {
                let _ = status_tx.send(HostStatus::Error(e));
                return;
            }
        };
        let _ = status_tx.send(HostStatus::Listening(port));

        // until someone comes who can play, or the host leaves
        let (Guest { name: guest_name, deck: guest_deck, version, writer, mut reader }, db) = loop {
            if !link.is_open() { return; }
            let Ok((stream, _)) = listener.accept() else {
                thread::sleep(Duration::from_millis(100));
                continue;
            };
            let mut known = db.clone();
            match greet(stream, &link, &mut known, format) {
                Ok(guest) => break (guest, known),
                Err(Some(why)) => { let _ = status_tx.send(HostStatus::Refused(why)); }
                Err(None) => {}
            }
        };
        drop(listener);

        let _ = send_locked(
            &writer,
            &NetMessage::Welcome {
                player_idx: 1,
                host_name: host_name.clone(),
                format,
                version: CURRENT_VERSION.into(),
            },
        );
        let _ = status_tx.send(HostStatus::Connected(format!("You play against {}.", guest_name)));
        if let Some(note) = versions_differ(&guest_name, &version) { let _ = status_tx.send(note); }
        keep_alive(&writer, &reader, &link, &version);
        spawn_chat_writer(writer.clone(), host_name.clone(), chat_rx);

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
        let gname = guest_name.clone();
        thread::spawn(move || loop {
            match hear(&mut reader) {
                Heard::Said(NetMessage::Answer(ans)) => {
                    // a guest may only answer for seat 1
                    let _ = eng_ans_tx_guest.send(match ans {
                        DecisionAnswer::Concede(_) | DecisionAnswer::Quit => DecisionAnswer::Concede(1),
                        DecisionAnswer::Manual(cmd) => DecisionAnswer::ManualFor(1, cmd),
                        a => a,
                    });
                }
                Heard::Said(NetMessage::Chat { from, text }) => {
                    let _ = status_tx.send(HostStatus::Chat(format!("{}: {}", from, text)));
                }
                Heard::Said(_) | Heard::Strange => {}
                gone => {
                    let _ = eng_ans_tx_guest.send(DecisionAnswer::Left(1));
                    let _ = status_tx.send(HostStatus::Disconnected(if matches!(gone, Heard::Silent) { format!("The connection to {} is lost.", gname) } else { format!("{} has left.", gname) }));
                    break;
                }
            }
        });

        // Spawn authoritative game engine thread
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
            game.players[0].name = host_name;
            game.players[1].name = guest_name;
            crate::engine::play(game);
        });

        // Relay engine updates to BOTH Host (seat 0) and Guest (seat 1) with hidden-info filtering
        while let Ok(news) = eng_msg_rx.recv() {
            let to_guest = match news {
                EngineMessage::Update { snapshot, req, anims } => {
                    let req_for_host = req.clone().filter(|r| r.player == 0);
                    let req_for_guest = req.filter(|r| r.player == 1);
                    let _ = ui_msg_tx.send(EngineMessage::Update {
                        snapshot: filter_snapshot_for(snapshot.clone(), 0),
                        req: req_for_host,
                        anims: filter_anims_for(anims.clone(), 0),
                    });
                    let mut anims = filter_anims_for(anims, 1);
                    result_for_guest(&mut anims, &snapshot);
                    NetMessage::Update { snapshot: filter_snapshot_for(snapshot, 1), req: req_for_guest, anims }
                }
                EngineMessage::Stopped(why) => {
                    let _ = ui_msg_tx.send(EngineMessage::Stopped(why.clone()));
                    NetMessage::Error("The game on the host's side ran into an error and cannot go on.".into())
                }
            };
            // a guest who is gone is noticed by the thread that listens to them; the host
            // still has to see how the match ends
            let _ = send_locked(&writer, &to_guest);
        }
    });

    (GameHandle { rx: ui_msg_rx, tx: ui_ans_tx }, side)
}

/// Find the host. Err: what is wrong, for the player.
fn reach(addr: &str) -> Result<TcpStream, String> {
    let target = normalize_addr(addr);
    let found = if target.starts_with(':') { Vec::new() } else { target.to_socket_addrs().map(|a| a.collect()).unwrap_or_default() };
    if found.is_empty() { return Err(format!("\"{}\" is not an address. Type what your friend sees after pressing Host Online, for example 25.12.34.56:{}.", addr.trim(), DEFAULT_PORT)); }
    let mut nobody = false;
    for a in &found {
        match TcpStream::connect_timeout(a, REACH) {
            Ok(s) => return Ok(s),
            Err(e) => nobody |= e.kind() == ErrorKind::ConnectionRefused,
        }
    }
    Err(if nobody {
        format!("The computer at {} answers, but nobody hosts a match there. Your friend has to press HOST MATCH first, and the port must be the same.", target)
    } else {
        format!("No answer from {}. Check the address, that both of you are in the same Hamachi network, and that your friend's firewall lets the game through.", target)
    })
}

/// Say hello to the host. Err: why there is no match.
fn knock(addr: &str, link: &Link, hello: &NetMessage) -> Result<(String, String, Writer, BufReader<TcpStream>), String> {
    let mut stream = reach(addr)?;
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(GREET));
    let _ = stream.set_write_timeout(Some(SILENCE));
    if !link.hold(&stream) { return Err("You have left the table.".into()); }
    let mut reader = BufReader::new(stream.try_clone().map_err(|e| e.to_string())?);
    let sent = send_json(&mut stream, hello);
    match hear(&mut reader) {
        Heard::Said(NetMessage::Welcome { host_name, version, .. }) => Ok((host_name, version, Arc::new(Mutex::new(stream)), reader)),
        Heard::Said(NetMessage::Error(e)) => Err(e),
        Heard::Silent => Err("Your friend's game does not answer. It may be playing with someone else already.".into()),
        Heard::Gone => Err("Your friend's game closed the connection. Ask them to press HOST MATCH again.".into()),
        _ => Err(sent.err().unwrap_or_else(|| "That is not a game of Cardfight!! Vanguard, or a very different version of it.".into())),
    }
}

/// Join a Host's game over Hamachi / LAN TCP. Connecting takes a while if the address is
/// wrong, so it is done in the background; a problem comes as `HostStatus::Error`.
pub fn start_guest(
    addr: String,
    player_name: String,
    format: Format,
    deck: DeckList,
) -> (GameHandle, NetSide) {
    let (msg_tx, msg_rx) = mpsc::channel();
    let (ans_tx, ans_rx) = mpsc::channel::<DecisionAnswer>();
    let (status_tx, status_rx) = mpsc::channel();
    let (chat_tx, chat_rx) = mpsc::channel::<String>();
    let link = Arc::new(Link::default());
    let side = NetSide { status: status_rx, chat: chat_tx, link: link.clone() };

    thread::spawn(move || {
        let cards = imported_records_for(&deck);
        let hello = NetMessage::Hello { player_name: player_name.clone(), format, deck, cards, version: CURRENT_VERSION.into() };
        let (host_name, version, writer, mut reader) = match knock(&addr, &link, &hello) {
            Ok(x) => x,
            Err(e) => {
                let _ = status_tx.send(HostStatus::Error(e));
                return;
            }
        };
        let _ = status_tx.send(HostStatus::Connected(format!("You play against {}.", host_name)));
        if let Some(note) = versions_differ(&host_name, &version) { let _ = status_tx.send(note); }
        keep_alive(&writer, &reader, &link, &version);
        spawn_chat_writer(writer.clone(), player_name, chat_rx);

        // Guest UI -> Host
        thread::spawn(move || {
            while let Ok(ans) = ans_rx.recv() {
                let ans = if let DecisionAnswer::ManualFor(_, cmd) = ans { DecisionAnswer::Manual(cmd) } else { ans };
                if send_locked(&writer, &NetMessage::Answer(ans)).is_err() {
                    break;
                }
            }
        });

        // Host -> Guest UI
        loop {
            let _ = match hear(&mut reader) {
                Heard::Said(NetMessage::Update { snapshot, req, anims }) => {
                    let _ = msg_tx.send(EngineMessage::Update { snapshot, req, anims });
                    continue;
                }
                Heard::Said(NetMessage::Chat { from, text }) => status_tx.send(HostStatus::Chat(format!("{}: {}", from, text))),
                Heard::Said(NetMessage::Error(e)) => status_tx.send(HostStatus::Error(e)),
                Heard::Said(_) | Heard::Strange => continue,
                Heard::Silent => { let _ = status_tx.send(HostStatus::Disconnected(format!("The connection to {} is lost.", host_name))); break; }
                Heard::Gone => { let _ = status_tx.send(HostStatus::Disconnected(format!("{} has left the match.", host_name))); break; }
            };
        }
    });

    (GameHandle { rx: msg_rx, tx: ans_tx }, side)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_right_address() {
        let list = "Ethernet adapter vEthernet (Default Switch):\r\n   IPv4 Address. . . . : 172.28.160.1\r\n   Subnet Mask . . . : 255.255.240.0\r\n\r\nEthernet adapter Hamachi:\r\n   IPv4 Address: 25.12.34.56\r\n   Default Gateway: 25.0.0.1\r\n\r\nWireless LAN adapter Wi-Fi:\r\n   IPv4 Address: 192.168.1.20\r\n   Default Gateway: 192.168.1.1\r\n";
        let some = |a: &str| Some(a.to_string());
        assert_eq!(pick_addresses(list, some("192.168.1.20")), (some("25.12.34.56"), some("192.168.1.20")), "not the one of the virtual switch");
        assert_eq!(pick_addresses(list, None), (some("25.12.34.56"), some("172.28.160.1")));
        // only Hamachi leads out of here
        assert_eq!(pick_addresses(list, some("25.12.34.56")).0, some("25.12.34.56"));
        assert_eq!(pick_addresses("", some("81.2.69.142")), (None, some("81.2.69.142")));
        assert_eq!(pick_addresses("inet 127.0.0.1/8 inet 169.254.3.4/16", None), (None, None));
    }
}
