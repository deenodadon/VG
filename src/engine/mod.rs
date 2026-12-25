pub mod bot;
pub mod ctx;
pub mod decks;
pub mod flow;
pub mod alchemagic;
pub mod payment;
pub mod persona;
pub mod protocol;
pub mod quick;
pub mod special;
pub mod state;
pub mod watcher;

use crate::cards::{CardDb, Format};
use crate::engine::decks::DeckList;
use crate::engine::protocol::{DecisionAnswer, EngineMessage, GameMode};
use crate::engine::state::GameState;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;

/// How long the bot "thinks" before each decision, in milliseconds (set from Settings).
pub static BOT_DELAY_MS: AtomicU64 = AtomicU64::new(320);

pub fn bot_delay_ms() -> u64 {
    BOT_DELAY_MS.load(Ordering::Relaxed)
}

pub struct GameHandle {
    pub rx: Receiver<EngineMessage>,
    pub tx: Sender<DecisionAnswer>,
}

pub fn start_game(
    db: CardDb,
    format: Format,
    mode: GameMode,
    decks: [DeckList; 2],
    seed: u64,
) -> GameHandle {
    let (msg_tx, msg_rx) = mpsc::channel();
    let (ans_tx, ans_rx) = mpsc::channel();

    thread::spawn(move || play(GameState::new(db, format, mode, seed, decks, Some(msg_tx), Some(ans_rx))));

    GameHandle {
        rx: msg_rx,
        tx: ans_tx,
    }
}

/// Run a match to its end. If the program trips over a card, the table says so instead of
/// standing still (the details are in data/error.txt, see `main`).
pub fn play(mut game: GameState) {
    let table = game.tx.clone();
    let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| { let _ = game.run(); }));
    if let (Err(_), Some(table)) = (run, table) {
        let _ = table.send(EngineMessage::Stopped("The game ran into an error and cannot go on. What happened is written down in data/error.txt.".into()));
    }
}
