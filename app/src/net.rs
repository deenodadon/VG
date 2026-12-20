//! Two-player network play. The host runs the rules engine; the guest sends
//! its deck (and any scraped card data) and its answers. Messages are JSON,
//! one per line, over TCP. The host sends each player only what that player
//! may see (filter_state), like Dueling Nexus / YGOPro servers do.
use crate::model::*;
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{Receiver, Sender, channel};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "t")]
pub enum NetMsg {
    Hello { name: String, deck: Deck, cards: Vec<CardDef>, version: String },
    Start { you: u8, format: String, names: [String; 2] },
    State { state: State },
    Answer { seq: u64, ans: Answer },
    Chat { from: String, text: String },
    Bye { reason: String },
}

pub enum NetEvent {
    Listening(String),
    Connected,
    Msg(NetMsg),
    Closed(String),
}

pub struct Conn {
    pub rx: Receiver<NetEvent>,
    out: Sender<NetMsg>,
}

impl Conn {
    pub fn send(&self, m: NetMsg) {
        let _ = self.out.send(m);
    }
}

fn pump(stream: TcpStream, ev: Sender<NetEvent>, out_rx: Receiver<NetMsg>) {
    let _ = stream.set_nodelay(true);
    let mut w = match stream.try_clone() {
        Ok(w) => w,
        Err(e) => {
            let _ = ev.send(NetEvent::Closed(e.to_string()));
            return;
        }
    };
    let _ = ev.send(NetEvent::Connected);
    std::thread::spawn(move || {
        for m in out_rx {
            let mut line = match serde_json::to_string(&m) {
                Ok(l) => l,
                Err(_) => continue,
            };
            line.push('\n');
            if w.write_all(line.as_bytes()).is_err() {
                break;
            }
        }
    });
    let reader = BufReader::new(stream);
    for line in reader.lines() {
        match line {
            Ok(l) if l.trim().is_empty() => continue,
            Ok(l) => match serde_json::from_str::<NetMsg>(&l) {
                Ok(m) => {
                    if ev.send(NetEvent::Msg(m)).is_err() {
                        return;
                    }
                }
                Err(e) => {
                    let _ = ev.send(NetEvent::Closed(format!("bad message: {e}")));
                    return;
                }
            },
            Err(e) => {
                let _ = ev.send(NetEvent::Closed(e.to_string()));
                return;
            }
        }
    }
    let _ = ev.send(NetEvent::Closed("The other player left.".into()));
}

pub fn host(port: u16) -> Conn {
    let (ev_tx, ev_rx) = channel();
    let (out_tx, out_rx) = channel();
    std::thread::spawn(move || {
        let l = match TcpListener::bind(("0.0.0.0", port)) {
            Ok(l) => l,
            Err(e) => {
                let _ = ev_tx.send(NetEvent::Closed(format!("Cannot open port {port}: {e}")));
                return;
            }
        };
        let _ = ev_tx.send(NetEvent::Listening(format!("Waiting for your opponent on port {port}…")));
        match l.accept() {
            Ok((s, _)) => pump(s, ev_tx, out_rx),
            Err(e) => {
                let _ = ev_tx.send(NetEvent::Closed(e.to_string()));
            }
        }
    });
    Conn { rx: ev_rx, out: out_tx }
}

pub fn join(addr: String, port: u16) -> Conn {
    let (ev_tx, ev_rx) = channel();
    let (out_tx, out_rx) = channel();
    std::thread::spawn(move || {
        let target = if addr.contains(':') && !addr.starts_with('[') && addr.matches(':').count() == 1 { addr.clone() } else { format!("{addr}:{port}") };
        let _ = ev_tx.send(NetEvent::Listening(format!("Connecting to {target}…")));
        match TcpStream::connect(&target) {
            Ok(s) => pump(s, ev_tx, out_rx),
            Err(e) => {
                let _ = ev_tx.send(NetEvent::Closed(format!("Cannot connect to {target}: {e}")));
            }
        }
    });
    Conn { rx: ev_rx, out: out_tx }
}

/// may `viewer` see the face of this card?
pub fn visible(c: &CardView, viewer: u8, req: Option<&Req>) -> bool {
    // cards offered to this player in their current choice (searches, looks)
    if let Some(r) = req {
        if r.player() == viewer && r.kind != "wait" && r.options.iter().any(|o| o.card == Some(c.uid)) {
            return true;
        }
    }
    match c.zone.as_str() {
        // hidden zones: the hand and ride deck only to their owner, the deck to nobody
        "deck" => false,
        "hand" | "ridedeck" => c.owner == viewer,
        "gzone" => c.face_up || c.owner == viewer,
        _ => c.face_up || c.owner == viewer,
    }
}

/// the state as one player may see it: hidden cards lose their identity
pub fn filter_state(s: &State, viewer: u8) -> State {
    let mut out = s.clone();
    let req = s.req.as_ref();
    for c in out.view.cards.values_mut() {
        if !visible(c, viewer, req) {
            c.id = String::new();
            c.def = None;
        }
    }
    if let Some(r) = out.req.as_mut() {
        if r.player() != viewer && r.kind != "wait" {
            let hidden = r.private.unwrap_or(false);
            if hidden {
                r.options.clear();
                r.prompt = Some("Opponent is choosing…".into());
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hides_opponent_hand() {
        let mut s = State::default();
        s.view.cards.insert("1".into(), CardView { uid: 1, id: "FE-001".into(), owner: 1, zone: "hand".into(), face_up: true, ..Default::default() });
        s.view.cards.insert("3".into(), CardView { uid: 3, id: "FE-003".into(), owner: 1, zone: "deck".into(), ..Default::default() });
        s.view.cards.insert("2".into(), CardView { uid: 2, id: "FE-002".into(), owner: 1, zone: "field".into(), face_up: true, ..Default::default() });
        let f = filter_state(&s, 2);
        assert_eq!(f.view.cards["1"].id, "");
        assert_eq!(f.view.cards["2"].id, "FE-002");
        assert_eq!(f.view.cards["3"].id, "");
        assert_eq!(filter_state(&s, 1).view.cards["3"].id, "");
        assert_eq!(filter_state(&s, 1).view.cards["1"].id, "FE-001");
    }

    #[test]
    fn round_trip_over_tcp() {
        let h = host(47_999);
        std::thread::sleep(std::time::Duration::from_millis(200));
        let j = join("127.0.0.1".into(), 47_999);
        let wait = |c: &Conn| loop {
            match c.rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap() {
                NetEvent::Msg(m) => return m,
                NetEvent::Closed(e) => panic!("{e}"),
                _ => {}
            }
        };
        j.send(NetMsg::Chat { from: "a".into(), text: "hi".into() });
        match wait(&h) {
            NetMsg::Chat { text, .. } => assert_eq!(text, "hi"),
            _ => panic!(),
        }
        h.send(NetMsg::Answer { seq: 3, ans: Answer { ans: vec![1], circle: Some("FL".into()) } });
        match wait(&j) {
            NetMsg::Answer { seq, ans } => {
                assert_eq!(seq, 3);
                assert_eq!(ans.circle.as_deref(), Some("FL"));
            }
            _ => panic!(),
        }
    }
}
