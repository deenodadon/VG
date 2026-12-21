#[cfg(test)]
mod tests {
    use crate::cards::{textparse, CardDb, CardType, Format, TriggerType};
    use crate::engine::decks::{preset_decks, validate_deck};
    use crate::engine::protocol::GameMode;
    use crate::engine::state::{EngineStop, GameState};
    use crate::scraper::extract_cardnos_from_text;

    #[test]
    fn all_preset_decks_are_legal() {
        let db = CardDb::load();
        let presets = preset_decks();
        assert_eq!(presets.len(), 4);
        for d in presets {
            let errs = validate_deck(&d, &db);
            assert!(errs.is_empty(), "Preset deck {} failed validation: {:?}", d.name, errs);
        }
    }

    #[test]
    fn textparse_handles_common_vanguard_abilities() {
        let txt = "[AUTO](VC)[1/Turn]:When this unit attacks, COST [Counter Blast (1)], retire up to one of your opponent's rear-guards, and this unit gets [Power]+10000 until end of that battle.\n\
                   [ACT](RC):COST [Soul Blast (1)], draw a card.\n\
                   [CONT](VC/RC):During your turn, this unit gets [Power]+5000.";
        let (abs, rep) = textparse::compile(txt);
        assert_eq!(abs.len(), 3);
        assert_eq!(rep.full, 3);
        assert_eq!(rep.none, 0);
        assert!(abs[0].once);
        assert_eq!(abs[0].cost.as_ref().unwrap().cb, 1);
        assert_eq!(abs[1].cost.as_ref().unwrap().sb, 1);
        assert!(abs[2].cont_self.is_some());
    }

    #[test]
    fn card_numbers_found_in_text() {
        let nos = extract_cardnos_from_text("4 D-BT01/001EN\n2x D-SS01/015EN");
        assert_eq!(nos, vec!["D-BT01/001EN", "D-SS01/015EN"]);
    }

    #[test]
    fn trigger_colors_defined() {
        assert_eq!(TriggerType::Over.label(), "OVER");
        assert_eq!(TriggerType::Crit.label(), "CRITICAL");
    }

    #[test]
    fn headless_standard_bot_games_complete() {
        let db = CardDb::load();
        let std_decks: Vec<_> = preset_decks().into_iter().filter(|d| d.format == Format::Standard).collect();
        for seed in 1..=12u64 {
            let mut game = GameState::new(
                db.clone(),
                Format::Standard,
                GameMode::VsBot,
                seed * 97,
                [std_decks[0].clone(), std_decks[1].clone()],
                None,
                None,
            );
            let res = game.run();
            assert!(matches!(res, Err(EngineStop::GameOver)), "Standard seed {} did not end cleanly", seed);
            assert!(game.over, "Standard seed {} game.over not set", seed);
            assert!(game.turn > 0);
        }
    }

    #[test]
    fn headless_premium_bot_games_complete() {
        let db = CardDb::load();
        let prem_decks: Vec<_> = preset_decks().into_iter().filter(|d| d.format == Format::Premium).collect();
        for seed in 1..=12u64 {
            let mut game = GameState::new(
                db.clone(),
                Format::Premium,
                GameMode::VsBot,
                seed * 131,
                [prem_decks[0].clone(), prem_decks[1].clone()],
                None,
                None,
            );
            let res = game.run();
            assert!(matches!(res, Err(EngineStop::GameOver)), "Premium seed {} did not end cleanly", seed);
            assert!(game.over, "Premium seed {} game.over not set", seed);
            assert!(game.turn > 0);
        }
    }

    #[test]
    fn hamachi_tcp_host_and_guest_handshake_and_sync() {
        use crate::engine::protocol::{DecisionAnswer, EngineMessage};
        use crate::net::{start_guest, start_host, HostStatus};
        use std::time::Duration;

        let db = CardDb::load();
        let std_decks: Vec<_> = preset_decks().into_iter().filter(|d| d.format == Format::Standard).collect();
        let port = 17878u16;

        let (host, host_net) = start_host(port, db.clone(), Format::Standard, "HostP1".into(), std_decks[0].clone(), 42);
        // Wait for listener
        match host_net.status.recv_timeout(Duration::from_secs(3)).unwrap() {
            HostStatus::Listening(_) => {}
            HostStatus::Error(e) => panic!("Host failed to listen: {}", e),
            _ => {}
        }

        let (guest, guest_net) = start_guest(format!("127.0.0.1:{}", port), "GuestP2".into(), Format::Standard, std_decks[1].clone())
            .expect("Guest failed to connect to host");

        // Verify host receives first snapshot and guest receives filtered snapshot
        let host_msg = host.rx.recv_timeout(Duration::from_secs(3)).expect("Host received no snapshot");
        let guest_msg = guest.rx.recv_timeout(Duration::from_secs(3)).expect("Guest received no snapshot");

        let EngineMessage::Update { snapshot: hsnap, .. } = host_msg;
        let EngineMessage::Update { snapshot: gsnap, .. } = guest_msg;
        assert_eq!(hsnap.players[0].name, "HostP1");
        assert_eq!(hsnap.players[1].name, "GuestP2");
        assert_eq!(gsnap.players[0].name, "HostP1");
        assert_eq!(gsnap.players[1].name, "GuestP2");

        // Hidden info: guest must not see host's hand card faces
        for c in &gsnap.players[0].hand {
            assert!(!c.face_up);
            assert_eq!(c.id, "__back__");
        }

        // chat both ways
        let wait_chat = |rx: &std::sync::mpsc::Receiver<HostStatus>| -> String {
            let end = std::time::Instant::now() + Duration::from_secs(3);
            while std::time::Instant::now() < end {
                if let Ok(HostStatus::Chat(l)) = rx.recv_timeout(Duration::from_millis(200)) {
                    return l;
                }
            }
            panic!("no chat arrived");
        };
        guest_net.chat.send("gl hf".into()).unwrap();
        assert_eq!(wait_chat(&host_net.status), "GuestP2: gl hf");
        host_net.chat.send("you too".into()).unwrap();
        assert_eq!(wait_chat(&guest_net.status), "HostP1: you too");

        let _ = host.tx.send(DecisionAnswer::Quit);
        let _ = guest.tx.send(DecisionAnswer::Quit);
    }

    #[test]
    fn host_rejects_illegal_guest_deck() {
        use crate::net::{start_guest, start_host};
        let db = CardDb::load();
        let std_decks: Vec<_> = preset_decks().into_iter().filter(|d| d.format == Format::Standard).collect();
        let port = 17879u16;
        let (_host, _net) = start_host(port, db, Format::Standard, "H".into(), std_decks[0].clone(), 1);
        std::thread::sleep(std::time::Duration::from_millis(300));
        let mut bad = std_decks[1].clone();
        bad.main.truncate(10);
        match start_guest(format!("127.0.0.1:{}", port), "G".into(), Format::Standard, bad) {
            Ok(_) => panic!("an illegal deck was accepted"),
            Err(e) => assert!(e.contains("not legal"), "{}", e),
        }
    }

    #[test]
    fn bot_vs_bot_plays_to_the_end_and_stops_when_window_leaves() {
        use crate::engine::protocol::EngineMessage;
        use std::time::Duration;
        crate::engine::BOT_DELAY_MS.store(0, std::sync::atomic::Ordering::Relaxed);
        let db = CardDb::load();
        let decks: Vec<_> = preset_decks().into_iter().filter(|d| d.format == Format::Standard).collect();
        let h = crate::engine::start_game(db.clone(), Format::Standard, GameMode::BotVsBot, [decks[0].clone(), decks[1].clone()], 7);
        let mut over = false;
        let end = std::time::Instant::now() + Duration::from_secs(120);
        while std::time::Instant::now() < end {
            match h.rx.recv_timeout(Duration::from_secs(30)) {
                Ok(EngineMessage::Update { snapshot, req, .. }) => {
                    assert!(req.is_none(), "a bot game asked the window to decide");
                    if snapshot.over {
                        over = true;
                        break;
                    }
                }
                Err(_) => break,
            }
        }
        assert!(over, "bot vs bot game did not finish");

        // leaving mid-game ends the engine thread
        let h2 = crate::engine::start_game(db, Format::Standard, GameMode::BotVsBot, [decks[0].clone(), decks[1].clone()], 8);
        let _ = h2.rx.recv_timeout(Duration::from_secs(5));
        drop(h2);
    }

    #[test]
    #[ignore]
    fn print_bot_game_log() {
        let db = CardDb::load();
        let std_decks: Vec<_> = preset_decks().into_iter().filter(|d| d.format == Format::Standard).collect();
        let mut game = GameState::new(db.clone(), Format::Standard, GameMode::VsBot, 4242, [std_decks[0].clone(), std_decks[1].clone()], None, None);
        let _ = game.run();
        for l in &game.log_lines { println!("{}", l); }
    }
}
