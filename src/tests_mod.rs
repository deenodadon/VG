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

    #[test]
    fn rule_evaluator_blocks_invalid_and_allows_only_when_all_pass() {
        use crate::engine::protocol::EffectStatus;
        use crate::engine::rules::evaluate_ability;

        let db = CardDb::load();
        let std_decks: Vec<_> = preset_decks().into_iter().filter(|d| d.format == Format::Standard).collect();
        let mut game = GameState::new(
            db,
            Format::Standard,
            GameMode::Solo,
            7,
            [std_decks[0].clone(), std_decks[1].clone()],
            None,
            None,
        );
        game.turn = 3;
        game.turn_player = 0;
        game.phase = "battle".into();

        // Place Pyre Knight (FE-006): [ACT](RC)[1/Turn] CB1 if opp has G1- RG
        let pyre = game.new_card("FE-006", 0, "field");
        game.move_card(pyre, "field", Some("FL"), Some(true), false, false, false);

        // 1. Blocked: wrong phase (battle), no CB1, no opp G1- RG
        let ev1 = evaluate_ability(&game, pyre, 0).unwrap();
        assert_eq!(ev1.status, EffectStatus::Blocked);
        assert!(ev1.checks.iter().any(|c| !c.passed && c.detail.contains("Main Phase")));
        assert!(ev1.checks.iter().any(|c| !c.passed && c.detail.contains("Counter-Blast 1")));
        assert!(ev1.checks.iter().any(|c| !c.passed && c.detail.contains("G1 or less")));

        // 2. Fix phase only -> still blocked (no CB1, no opp G1- RG)
        game.phase = "main".into();
        let ev2 = evaluate_ability(&game, pyre, 0).unwrap();
        assert_eq!(ev2.status, EffectStatus::Blocked);

        // 3. Add face-down damage (does NOT count for CB1! Rule 4.11.3 / 7.24)
        let dmg = game.new_card("FE-001", 0, "damage");
        game.cards.get_mut(&dmg).unwrap().face_up = false;
        let opp_g1 = game.new_card("RS-002", 1, "field");
        game.move_card(opp_g1, "field", Some("BL"), Some(true), false, false, false);
        let ev3 = evaluate_ability(&game, pyre, 0).unwrap();
        assert_eq!(ev3.status, EffectStatus::Blocked);

        // 4. Flip damage face-up -> NOW EVERY rule condition passes -> READY!
        game.cards.get_mut(&dmg).unwrap().face_up = true;
        let ev4 = evaluate_ability(&game, pyre, 0).unwrap();
        assert_eq!(ev4.status, EffectStatus::Ready, "Checks: {:?}", ev4.checks);

        // 5. Mark [1/Turn] used -> immediately BLOCKED!
        game.cards.get_mut(&pyre).unwrap().used.insert(0);
        let ev5 = evaluate_ability(&game, pyre, 0).unwrap();
        assert_eq!(ev5.status, EffectStatus::Blocked);
        assert!(ev5.checks.iter().any(|c| !c.passed && c.detail.contains("1/Turn")));

        // 6. Reset 1/Turn, lock the card (Rule 7.30.1.2) -> BLOCKED!
        game.cards.get_mut(&pyre).unwrap().used.clear();
        game.cards.get_mut(&pyre).unwrap().locked = true;
        let ev6 = evaluate_ability(&game, pyre, 0).unwrap();
        assert_eq!(ev6.status, EffectStatus::Blocked);
        assert!(ev6.checks.iter().any(|c| !c.passed && c.detail.contains("Locked")));
    }

    #[test]
    fn unparsed_condition_never_falsely_reports_ready() {
        use crate::cards::CardDataRecord;
        use crate::engine::protocol::EffectStatus;
        use crate::engine::rules::evaluate_ability;

        let mut db = CardDb::load();
        let rec = CardDataRecord {
            id: "TEST-001".into(),
            name: "Mystery Knight".into(),
            card_type: CardType::Unit,
            subtype: None,
            grade: 2,
            power: 10000,
            shield: 5000,
            critical: 1,
            skill: None,
            trigger: None,
            trigger_power: 10000,
            gift: None,
            persona: false,
            sentinel: false,
            gguardian: false,
            stride_cost: 3,
            nation: String::new(),
            clan: String::new(),
            race: String::new(),
            text: "[ACT](RC):If your opponent's crest zone has a moon symbol, this unit gets [Power]+5000 until end of turn.".into(),
            image: String::new(),
        };
        let def = crate::cards::CardDef::from_record(rec);
        db.cards.insert(def.id.clone(), def);

        let std_decks: Vec<_> = preset_decks().into_iter().filter(|d| d.format == Format::Standard).collect();
        let mut game = GameState::new(db, Format::Standard, GameMode::Solo, 9, [std_decks[0].clone(), std_decks[1].clone()], None, None);
        game.turn_player = 0;
        game.phase = "main".into();
        let uid = game.new_card("TEST-001", 0, "field");
        game.move_card(uid, "field", Some("FL"), Some(true), false, false, false);

        let ev = evaluate_ability(&game, uid, 0).unwrap();
        assert_eq!(ev.status, EffectStatus::Unverified);
        assert!(ev.checks.iter().any(|c| !c.passed && c.detail.contains("Manual check needed")));
    }

    #[test]
    fn self_discard_cost_excludes_card_itself_and_order_rules_apply() {
        use crate::cards::CardDataRecord;
        use crate::engine::protocol::EffectStatus;
        use crate::engine::rules::{evaluate_cost, evaluate_order};

        let mut db = CardDb::load();
        let rec = CardDataRecord {
            id: "ORD-001".into(),
            name: "Costly Draw".into(),
            card_type: CardType::Order,
            subtype: Some(crate::cards::OrderSubtype::Normal),
            grade: 2,
            power: 0,
            shield: 0,
            critical: 1,
            skill: None,
            trigger: None,
            trigger_power: 10000,
            gift: None,
            persona: false,
            sentinel: false,
            gguardian: false,
            stride_cost: 3,
            nation: String::new(),
            clan: String::new(),
            race: String::new(),
            text: "COST [discard 1 card from your hand] Draw 2 cards.".into(),
            image: String::new(),
        };
        let def = crate::cards::CardDef::from_record(rec);
        db.cards.insert(def.id.clone(), def);

        let std_decks: Vec<_> = preset_decks().into_iter().filter(|d| d.format == Format::Standard).collect();
        let mut game = GameState::new(db, Format::Standard, GameMode::Solo, 11, [std_decks[0].clone(), std_decks[1].clone()], None, None);
        game.turn_player = 0;
        game.phase = "main".into();
        let vg = game.new_card("FE-003", 0, "field"); // G2 VG
        game.move_card(vg, "field", Some("VC"), Some(true), false, false, false);
        let ord = game.new_card("ORD-001", 0, "hand");

        // Only the order itself is in hand -> CANNOT discard itself to pay discard 1!
        let cost = game.cards[&ord].def.order.as_ref().unwrap().cost.clone().unwrap();
        assert!(!evaluate_cost(&game, 0, ord, &cost).into_iter().all(|c| c.passed));
        assert_eq!(evaluate_order(&game, ord).unwrap().status, EffectStatus::Blocked);

        // Add another card to hand -> NOW payable & READY!
        game.new_card("FE-001", 0, "hand");
        assert_eq!(evaluate_order(&game, ord).unwrap().status, EffectStatus::Ready);

        // Reach order limit (1/1) -> BLOCKED!
        game.players[0].orders_played = 1;
        assert_eq!(evaluate_order(&game, ord).unwrap().status, EffectStatus::Blocked);
    }

    #[test]
    fn textparse_expanded_keywords_brave_ritual_unite_darkness_divine() {
        let txt = "[ACT](VC)[1/Game]:Divine Skill - Brave Ritual 3 Unite Darkness COST [Energy Blast (3)], draw a card.";
        let (abs, rep) = textparse::compile(txt);
        assert_eq!(abs.len(), 1);
        assert_eq!(rep.full, 1);
        assert!(abs[0].once_per_game);
        assert!(abs[0].divine_skill);
        let lbl = abs[0].condition_label.as_deref().unwrap_or("");
        assert!(lbl.contains("Brave"), "Missing Brave in {}", lbl);
        assert!(lbl.contains("Ritual 3"), "Missing Ritual 3 in {}", lbl);
        assert!(lbl.contains("Unite"), "Missing Unite in {}", lbl);
        assert!(lbl.contains("Darkness"), "Missing Darkness in {}", lbl);
    }
}
