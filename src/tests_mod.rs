#[cfg(test)]
mod tests {
    use crate::cards::{textparse, CardDb, CardType, Format, TriggerType};
    use crate::engine::decks::{preset_decks, validate_deck};
    use crate::engine::protocol::GameMode;
    use crate::engine::state::{EngineStop, GameState};
    use crate::scraper::{extract_cardnos_from_text, parse_detail_html};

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
    fn scraper_parses_official_style_html() {
        let html = r#"
        <html><body>
          <div class="cardlist_detail">
            <div class="image"><img src="/wordpress/wp-content/images/cardlist/d/dbt01/dbt01_001.png"/></div>
            <div class="data">
              <div class="name">Chakrabarthi Divine Dragon, Nirvana</div>
              <div class="type">Normal Unit</div>
              <div class="nation">Dragon Empire</div>
              <div class="race">Flame Dragon</div>
              <div class="grade">Grade 3</div>
              <div class="power">Power 13000</div>
              <div class="critical">Critical 1</div>
              <div class="shield">-</div>
              <div class="skill">Twin Drive</div>
              <div class="effect">[ACT](VC)[1/Turn]:COST [Discard a card from your hand], choose a grade 0 card from your drop, and call it to (RC).</div>
            </div>
          </div>
        </body></html>"#;
        let rec = parse_detail_html(html, "D-BT01/001EN");
        assert_eq!(rec.name, "Chakrabarthi Divine Dragon, Nirvana");
        assert_eq!(rec.grade, 3);
        assert_eq!(rec.power, 13000);
        assert_eq!(rec.card_type, CardType::Unit);
        assert_eq!(rec.nation, "Dragon Empire");
        assert!(rec.image.starts_with("https://en.cf-vanguard.com/"));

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

        let (host, status_rx) = start_host(port, db.clone(), Format::Standard, "HostP1".into(), std_decks[0].clone(), 42);
        // Wait for listener
        match status_rx.recv_timeout(Duration::from_secs(3)).unwrap() {
            HostStatus::Listening(_) => {}
            HostStatus::Error(e) => panic!("Host failed to listen: {}", e),
            _ => {}
        }

        let guest = start_guest(format!("127.0.0.1:{}", port), "GuestP2".into(), Format::Standard, std_decks[1].clone())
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

        let _ = host.tx.send(DecisionAnswer::Quit);
        let _ = guest.tx.send(DecisionAnswer::Quit);
    }
}
