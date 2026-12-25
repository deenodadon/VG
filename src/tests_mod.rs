#[cfg(test)]
mod tests {
    use crate::cards::{textparse, CardDb, CardType, Format, TriggerType};
    use crate::engine::decks::{preset_decks, validate_deck, DeckList};
    use crate::engine::protocol::{AnimEvent, DecisionAnswer, DecisionRequest, EngineMessage, EngineSnapshot, GameMode, ManualCmd};
    use crate::engine::state::{EngineStop, GameState};
    use crate::net::{start_guest, start_host, HostStatus};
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
        assert!(abs[2].cont_aura.is_some());
    }

    #[test]
    fn card_numbers_found_in_text() {
        for n in ["D-BT11/EX01EN-S", "G-CHB02/Re:02EN", "DZ-BT06/SER＋01EN", "DZ-TD01/001EN_16", "BCS2022/V-GM-01EN"] {
            assert_eq!(extract_cardnos_from_text(&format!("4x {} some name", n)), [n]);
        }
        assert_eq!(extract_cardnos_from_text("DZ-BT06/SER+01EN, BT01/001EN."), ["DZ-BT06/SER＋01EN", "BT01/001EN"]);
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

    type Table = (crate::engine::GameHandle, crate::net::NetSide);

    /// What `look` finds in the messages that arrive in the next seconds.
    fn wait<M, T>(rx: &std::sync::mpsc::Receiver<M>, secs: u64, mut look: impl FnMut(M) -> Option<T>) -> Option<T> {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(secs);
        while let Ok(m) = rx.recv_timeout(end.saturating_duration_since(std::time::Instant::now())) {
            if let Some(x) = look(m) { return Some(x); }
        }
        None
    }

    fn update(m: EngineMessage) -> Option<(EngineSnapshot, Option<DecisionRequest>, Vec<AnimEvent>)> {
        match m { EngineMessage::Update { snapshot, req, anims } => Some((snapshot, req, anims)), _ => None }
    }

    fn host(port: u16, deck: &DeckList, seed: u64) -> Table {
        let table = start_host(port, CardDb::load(), deck.format, "Host".into(), deck.clone(), seed);
        assert_eq!(wait(&table.1.status, 5, |s| match s { HostStatus::Listening(p) => Some(Ok(p)), HostStatus::Error(e) => Some(Err(e)), _ => None }), Some(Ok(port)));
        table
    }

    fn guest(port: u16, deck: &DeckList) -> Table {
        start_guest(format!("127.0.0.1:{}", port), "Guest".into(), deck.format, deck.clone())
    }

    fn standard_decks() -> Vec<DeckList> {
        preset_decks().into_iter().filter(|d| d.format == Format::Standard).collect()
    }

    fn error(s: HostStatus) -> Option<String> {
        match s { HostStatus::Error(e) => Some(e), _ => None }
    }

    fn gone(s: HostStatus) -> Option<String> {
        match s { HostStatus::Disconnected(e) => Some(e), _ => None }
    }

    #[test]
    fn online_both_see_the_table_and_can_chat() {
        let decks = standard_decks();
        let (host, host_net) = host(17878, &decks[0], 42);
        let (guest, guest_net) = guest(17878, &decks[1]);
        let (hsnap, ..) = wait(&host.rx, 5, update).expect("Host received no snapshot");
        let (gsnap, ..) = wait(&guest.rx, 5, update).expect("Guest received no snapshot");
        for s in [&hsnap, &gsnap] { assert_eq!([&s.players[0].name, &s.players[1].name], ["Host", "Guest"]); }
        // Hidden info: guest must not see host's hand card faces
        for c in &gsnap.players[0].hand {
            assert!(!c.face_up);
            assert_eq!(c.id, "__back__");
        }
        let chat = |s: HostStatus| match s { HostStatus::Chat(l) => Some(l), HostStatus::Note(n) => panic!("{}", n), _ => None };
        guest_net.chat.send("gl hf".into()).unwrap();
        assert_eq!(wait(&host_net.status, 3, chat).unwrap(), "Guest: gl hf");
        host_net.chat.send("you too".into()).unwrap();
        assert_eq!(wait(&guest_net.status, 3, chat).unwrap(), "Host: you too");
    }

    /// Online, both decks start with their starter, also the one that comes from the guest.
    /// Until "Stand up" each player only knows their own.
    #[test]
    fn starters_work_online() {
        let premium = |i: usize, starter: &str| {
            let d = preset_decks().into_iter().filter(|d| d.format == Format::Premium).nth(i).unwrap();
            DeckList { starter: Some(starter.into()), ..d }
        };
        let (host, _h) = host(17881, &premium(0, "SF-012"), 7);
        let (guest, _g) = guest(17881, &premium(1, "MT-001"));
        let mut seen = [Vec::new(), Vec::new()];
        let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while std::time::Instant::now() < end && seen.iter().any(|v| v.last() != Some(&["SF-012".to_string(), "MT-001".to_string()])) {
            for (me, h) in [&host, &guest].into_iter().enumerate() {
                let Ok(m) = h.rx.recv_timeout(std::time::Duration::from_millis(20)) else { continue };
                let Some((snap, req, _)) = update(m) else { continue };
                let now = [0, 1].map(|p| snap.players[p].circles.get("VC").map(|c| c.id.clone()).unwrap_or_default());
                if now.iter().all(|id| !id.is_empty()) && seen[me].last() != Some(&now) { seen[me].push(now); }
                if let Some(r) = req {
                    if seen[me].len() < 2 { assert!(["coin toss", "hand", "Hand", "Mulligan"].iter().any(|w| r.prompt.contains(w)), "{}", r.prompt); }
                    let _ = h.tx.send(DecisionAnswer::Indices { seq: r.seq, indices: (0..r.min).collect(), circle: None });
                }
            }
        }
        let ids = |a: &str, b: &str| [a.to_string(), b.to_string()];
        assert_eq!(seen[0], [ids("SF-012", "__back__"), ids("SF-012", "MT-001")]);
        assert_eq!(seen[1], [ids("__back__", "MT-001"), ids("SF-012", "MT-001")]);
    }

    /// Neither player is told which cards the other one draws, only the cards that are shown.
    #[test]
    fn draws_stay_secret_online() {
        let decks = standard_decks();
        let (host, _h) = host(17882, &decks[0], 11);
        let (guest, _g) = guest(17882, &decks[1]);
        let secret = |z: &str| matches!(z, "deck" | "hand" | "ridedeck" | "gzone");
        let (mut mine, mut theirs, mut shown, mut turn) = ([0; 2], [0; 2], [0; 2], 0);
        let end = std::time::Instant::now() + std::time::Duration::from_secs(40);
        while turn < 7 && std::time::Instant::now() < end {
            for (me, h) in [&host, &guest].into_iter().enumerate() {
                while let Some((snapshot, req, anims)) = h.rx.recv_timeout(std::time::Duration::from_millis(5)).ok().and_then(update) {
                    turn = snapshot.turn;
                    for a in anims {
                        match a {
                            AnimEvent::CardMoved { card_id, image, owner, from_zone, to_zone, face_up, .. } => {
                                if owner == me {
                                    if from_zone == "deck" && to_zone == "hand" { mine[me] += 1; assert!(card_id != "__back__" && face_up); }
                                } else if secret(&from_zone) && secret(&to_zone) {
                                    theirs[me] += 1;
                                    assert_eq!((card_id.as_str(), image.as_str(), face_up), ("__back__", "back.png", false), "{} to {}", from_zone, to_zone);
                                } else if face_up {
                                    shown[me] += 1;
                                    assert_ne!(card_id, "__back__", "{} to {}", from_zone, to_zone);
                                }
                            }
                            AnimEvent::EffectReady { owner, circle, card_name } => assert!(owner == me || circle.is_some(), "{}", card_name),
                            _ => {}
                        }
                    }
                    // ride and attack when possible, otherwise go on
                    if let Some(r) = req {
                        let of = |k: &str| r.options.iter().position(|o| o.kind == k);
                        let pick = of("ride").or(of("rideDeck")).or(of("attack")).or(of("end")).or(of("skip"));
                        let indices = match pick { Some(i) => vec![i], None => (0..r.min).collect() };
                        let _ = h.tx.send(DecisionAnswer::Indices { seq: r.seq, indices, circle: None });
                    }
                }
            }
        }
        assert!(turn >= 7, "turn {}", turn);
        for me in 0..2 { assert!(mine[me] >= 8 && theirs[me] >= 8 && shown[me] >= 6, "{}: {:?} {:?} {:?}", me, mine, theirs, shown); }
    }

    /// What is clicked in the "By hand" window happens to the cards of the player who clicks,
    /// whoever is asked at the moment, and also while the bot plays.
    #[test]
    fn by_hand_is_for_the_player_who_clicks() {
        let decks = standard_decks();
        let hands = |s: &EngineSnapshot| [0, 1].map(|p| s.players[p].hand.len() as i32);
        let (host, _h) = host(17883, &decks[0], 5);
        let (guest, _g) = guest(17883, &decks[1]);
        let before = wait(&guest.rx, 5, update).map(|u| hands(&u.0)).unwrap();
        // one of the two is asked now (who goes first?), and it does not matter which
        guest.tx.send(DecisionAnswer::ManualFor(1, ManualCmd::Draw)).unwrap();
        let after = wait(&guest.rx, 5, |m| update(m).map(|u| hands(&u.0)).filter(|h| *h != before)).unwrap();
        assert_eq!(after, [before[0], before[1] + 1]);
        host.tx.send(DecisionAnswer::ManualFor(0, ManualCmd::Draw)).unwrap();
        let last = wait(&guest.rx, 5, |m| update(m).map(|u| hands(&u.0)).filter(|h| *h != after)).unwrap();
        assert_eq!(last, [after[0] + 1, after[1]]);

        crate::engine::BOT_DELAY_MS.store(0, std::sync::atomic::Ordering::Relaxed);
        let bot = crate::engine::start_game(CardDb::load(), Format::Standard, GameMode::VsBot, [decks[0].clone(), decks[1].clone()], 9);
        let mut drawn = None;
        let done = wait(&bot.rx, 30, |m| {
            let (snap, req, _) = update(m)?;
            // the log says who did what
            if drawn.is_some() && snap.log_lines.iter().any(|l| l.contains("[Manual] ") && l.contains(&snap.players[0].name) && l.contains("draws 1")) { return Some(true); }
            if snap.over { return Some(false); }
            if drawn.is_none() && snap.turn_player == 1 && snap.phase == "main" {
                drawn = Some(());
                bot.tx.send(DecisionAnswer::ManualFor(0, ManualCmd::Draw)).unwrap();
            }
            if let Some(r) = req {
                let end = r.options.iter().position(|o| matches!(o.kind.as_str(), "end" | "skip"));
                let indices = match end { Some(i) => vec![i], None => (0..r.min).collect() };
                let _ = bot.tx.send(DecisionAnswer::Indices { seq: r.seq, indices, circle: None });
            }
            None
        });
        assert_eq!(done, Some(true), "clicked: {:?}", drawn);
    }

    /// A guest who cannot play is told why, and can come again: the host goes on waiting.
    #[test]
    fn a_refused_guest_can_come_back() {
        let decks = standard_decks();
        let (host, host_net) = host(17879, &decks[0], 1);
        // somebody who is no game at all
        { use std::io::Write; std::net::TcpStream::connect("127.0.0.1:17879").unwrap().write_all(b"GET / HTTP/1.1\r\n\r\n").unwrap(); }
        let refused = |s: HostStatus| match s { HostStatus::Refused(why) => Some(why), HostStatus::Connected(c) => panic!("{}", c), _ => None };
        assert!(wait(&host_net.status, 5, refused).unwrap().contains("does not understand"));
        let mut bad = decks[1].clone();
        bad.main.truncate(10);
        let (tried, tried_net) = guest(17879, &bad);
        let told = wait(&tried_net.status, 5, error).unwrap();
        assert_eq!(told, "Guest's deck is not legal: Main deck must be exactly 50 cards (has 10). Must have exactly 16 triggers (has 0).");
        assert_eq!(wait(&host_net.status, 5, refused).unwrap(), told);
        assert!(tried.rx.recv_timeout(std::time::Duration::from_millis(300)).is_err(), "there is no table for them");
        let premium = preset_decks().into_iter().find(|d| d.format == Format::Premium).unwrap();
        assert!(wait(&guest(17879, &premium).1.status, 5, error).unwrap().contains("This match is Standard, and the deck is for Premium."));
        let (joined, _net) = guest(17879, &decks[1]);
        assert!(wait(&joined.rx, 5, update).is_some() && wait(&host.rx, 5, update).is_some(), "the match starts");
    }

    /// Whoever leaves, the other one is told; and the port can be used again at once.
    #[test]
    fn leaving_is_noticed_online() {
        let decks = standard_decks();
        // nobody has come yet, and the host does not want to wait any more
        drop(host(17880, &decks[0], 1));
        // the guest leaves: the host has won
        let (h, host_net) = host(17880, &decks[0], 2);
        let g = guest(17880, &decks[1]);
        assert!(wait(&g.0.rx, 5, update).is_some());
        drop(g);
        assert_eq!(wait(&host_net.status, 5, gone).unwrap(), "Guest has left.");
        let over = wait(&h.rx, 5, |m| update(m).map(|u| u.0).filter(|s| s.over)).expect("the match ends");
        assert_eq!(over.winner, Some(0));
        drop((h, host_net));
        // the host leaves
        let h = host(17880, &decks[0], 3);
        let (g, guest_net) = guest(17880, &decks[1]);
        assert!(wait(&g.rx, 5, update).is_some());
        drop(h);
        assert_eq!(wait(&guest_net.status, 5, gone).unwrap(), "Host has left the match.");
        // two copies of the game cannot host on one port
        let _first = host(17880, &decks[0], 4);
        let second = start_host(17880, CardDb::load(), Format::Standard, "Second".into(), decks[0].clone(), 5);
        assert!(wait(&second.1.status, 6, error).unwrap().contains("Port 17880 is already in use"));
    }

    /// A wrong address is told in words, and never holds up the window.
    #[test]
    fn a_wrong_address_is_told() {
        let begin = std::time::Instant::now();
        let deck = standard_decks().remove(0);
        let join = |addr: &str| start_guest(addr.into(), "Guest".into(), Format::Standard, deck.clone());
        // 192.0.2.0/24 is for documentation: nobody ever answers there
        let (nobody, nonsense, far) = (join("127.0.0.1:17877"), join("my friend"), join("192.0.2.1"));
        let empty = join(" ");
        assert!(begin.elapsed().as_millis() < 500);
        assert!(wait(&nobody.1.status, 5, error).unwrap().contains("nobody hosts a match there"));
        for t in [nonsense, empty] { assert!(wait(&t.1.status, 10, error).unwrap().contains("is not an address")); }
        assert!(wait(&far.1.status, 12, error).is_some());
    }

    #[test]
    fn bot_vs_bot_plays_to_the_end_and_stops_when_window_leaves() {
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
                Ok(EngineMessage::Stopped(why)) => panic!("{}", why),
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

    // ───────────── effects are only usable when the card says so ─────────────
    use crate::cards::{CardDataRecord, CardDef, TextReport};
    use crate::engine::watcher::{self, WatchState};

    const THING_SAVER: &str = "[ACT](VC):[Legion 20000]\"Blaster Blade Seeker\"(If your opponent's vanguard is grade 3 or greater, this unit may return four cards from your drop zone into your deck once, search your deck for the specified card, and Legion)\n[AUTO](VC):[Counter-Blast 2 & Soul-Blast 3 & Choose two cards from your hand, and discard them] At the end of the battle that this unit attacked a vanguard, if this unit is [Legion], you may pay the cost. If you do, search your deck for up to one card named \"Seeker, Thing Saver Dragon\", ride it as [Stand], shuffle your deck, choose a card named \"Blaster Blade Seeker\" from your soul, and [Legion].\n[AUTO](VC):When this unit attacks a vanguard, this unit gets [Power] +2000 until end of that battle.";
    const YOUTHFUL: &str = "[ACT](VC/RC):[Counter Blast 1] This unit gets [Power] +1000 until end of turn.";
    const BLASTER: &str = "[AUTO]:[Counter-Blast 1] When this unit is placed on (RC), if you have a vanguard with \"Seeker\" in its card name, you may pay the cost. If you do, choose one of your opponent's grade 2 or greater rear-guards, and retire it.";

    fn rec(id: &str, name: &str, grade: i32, power: i64, text: &str) -> CardDataRecord {
        serde_json::from_value(serde_json::json!({
            "id": id, "name": name, "card_type": "unit", "grade": grade, "power": power, "shield": 5000,
            "clan": "Royal Paladin", "text": text, "text_rev": 1
        })).unwrap()
    }

    /// A Premium game with the user's cards, stopped in player 0's main phase.
    fn seeker_table() -> GameState {
        let mut db = CardDb::load();
        for r in [
            rec("T-TS", "Seeker, Thing Saver Dragon", 3, 11000, THING_SAVER),
            rec("T-YM", "Seeker, Youthful Mage", 1, 7000, YOUTHFUL),
            rec("T-BB", "Blaster Blade Seeker", 2, 9000, BLASTER),
            rec("T-G2", "Plain Two", 2, 9000, ""),
            rec("T-G3", "Plain Three", 3, 11000, ""),
        ] {
            db.cards.insert(r.id.clone(), CardDef::from_record(r));
        }
        let deck = DeckList { name: "t".into(), format: Format::Premium, main: vec!["T-G2".into(); 20], ride: vec![], g: vec![], starter: None };
        let mut g = GameState::new(db, Format::Premium, GameMode::VsBot, 5, [deck.clone(), deck], None, None);
        g.turn = 5;
        g.at_phase("main");
        put(&mut g, 1, "T-G2", "VC");
        put(&mut g, 0, "T-TS", "VC");
        // these tests are about the rules: both players use every ability they can
        g.mind.skill = [crate::engine::bot::Skill::Old; 2];
        g
    }
    fn put(g: &mut GameState, p: usize, id: &str, circle: &str) -> u64 {
        let u = g.new_card(id, p, "hand");
        g.move_card(u, "field", Some(circle), Some(true), false, false, false);
        u
    }
    fn acts(g: &GameState, uid: u64) -> usize {
        g.act_abilities(0, "main").iter().filter(|o| o.card_uid == Some(uid)).count()
    }

    /// Premium: the starter of the deck is the first vanguard of every game. Without one, the
    /// game asks, with every grade 0 once.
    #[test]
    fn premium_starts_with_the_chosen_starter() {
        let db = CardDb::load();
        let preset = preset_decks().into_iter().find(|d| d.format == Format::Premium).unwrap();
        // (is it asked, and with how many cards; the first vanguard; the cards left in the deck)
        let start = |deck: &DeckList| {
            let (tx, msgs) = std::sync::mpsc::channel();
            let (answers, rx) = std::sync::mpsc::channel();
            let mut g = GameState::new(db.clone(), Format::Premium, GameMode::VsBot, 3, [deck.clone(), deck.clone()], Some(tx), Some(rx));
            assert_eq!((g.players[0].deck.len(), g.players[0].ridedeck.len()), (50, 0));
            drop(answers);
            let _ = g.setup();
            let asked = msgs.try_iter().filter_map(update).find_map(|(_, req, _)| req.filter(|r| r.prompt.contains("first vanguard"))).map(|r| r.options.len());
            (asked, g.vanguard(0).map(|u| g.cards[&u].def.id.clone()), g.players[0].deck.len())
        };
        let id = |x: &str| Some(x.to_string());
        assert_eq!(start(&preset), (None, id("SF-001"), 49));
        assert_eq!(start(&DeckList { starter: id("SF-012"), ..preset.clone() }), (None, id("SF-012"), 49), "any grade 0 can be it");
        let open = DeckList { starter: None, ..preset.clone() };
        assert_eq!(start(&open), (Some(5), None, 50));
        assert_eq!(start(&DeckList { starter: id("SF-002"), ..preset.clone() }), (Some(5), None, 50), "a grade 1 cannot");
        assert_eq!(start(&DeckList { starter: id("BT01/003EN"), ..preset.clone() }), (Some(5), None, 50), "it is not in the deck");
        // a deck of an old version, with a ride deck: its grade 0
        let mut old = open.clone();
        old.ride = vec![old.main.remove(5), old.main.remove(0)];
        assert_eq!(start(&old), (None, id("SF-001"), 49));
        // a bot takes the usual first vanguard, not a trigger
        for seed in 0..8 {
            let mut g = GameState::new(db.clone(), Format::Premium, GameMode::BotVsBot, seed, [open.clone(), open.clone()], None, None);
            let _ = g.setup();
            assert_eq!([0, 1].map(|p| g.cards[&g.vanguard(p).unwrap()].def.id.clone()), ["SF-001", "SF-001"]);
        }
    }

    #[test]
    fn counter_blast_needs_face_up_damage() {
        let mut g = seeker_table();
        let ym = put(&mut g, 0, "T-YM", "BL");
        assert_eq!(acts(&g, ym), 0, "no damage: must not be offered");
        let w = watcher::scan(&g, 0).into_iter().find(|e| e.uid == ym).unwrap();
        assert_eq!(w.state, WatchState::Blocked);
        assert!(w.reasons[0].contains("Counter-Blast 1") && w.reasons[0].contains("you have 0"), "{:?}", w.reasons);
        // even a forced activation does nothing
        let _ = g.activate_ability(0, ym, 0);
        assert_eq!(g.power_of(ym, true), 7000);

        g.new_card("T-G2", 0, "damage");
        assert_eq!(acts(&g, ym), 1);
        let _ = g.activate_ability(0, ym, 0);
        assert_eq!(g.power_of(ym, true), 8000);
        assert_eq!(acts(&g, ym), 0, "the damage is face down now");
    }

    #[test]
    fn legion_needs_grade_3_opponent_and_places_the_mate() {
        let mut g = seeker_table();
        let ts = g.vanguard(0).unwrap();
        for _ in 0..4 { g.new_card("T-G2", 0, "drop"); }
        assert_eq!(acts(&g, ts), 0, "opponent is grade 2");
        let w = watcher::scan(&g, 0).into_iter().find(|e| e.uid == ts && e.ability == Some(0)).unwrap();
        assert!(w.reasons.iter().any(|r| r.contains("grade 3") && r.contains("now grade 2")), "{:?}", w.reasons);

        let old = g.vanguard(1).unwrap();
        g.move_card(old, "soul", None, Some(true), false, false, false);
        put(&mut g, 1, "T-G3", "VC");
        assert_eq!(acts(&g, ts), 1);
        let bb = g.new_card("T-BB", 0, "deck");
        // only three in the drop zone is not enough
        let d = g.players[0].drop[0];
        g.move_card(d, "bind", None, Some(true), false, false, false);
        assert_eq!(acts(&g, ts), 0);
        g.move_card(d, "drop", None, Some(true), false, false, false);

        let _ = g.activate_ability(0, ts, 0);
        assert_eq!(g.players[0].mate, Some(bb), "the mate stands on (VC)");
        assert_eq!(g.vanguard(0), Some(ts), "the leader stays the vanguard");
        assert!(g.players[0].drop.is_empty());
        assert_eq!(g.units_in(0, "VC"), vec![ts, bb]);
        assert_eq!(acts(&g, ts), 0, "once per game");
        // it attacks as one unit with both powers
        assert_eq!(g.attack_options(0).len(), 1);
        g.battle = Some(crate::engine::state::BattleState { attacker: ts, targets: vec![], booster: None, left: Default::default(), no_hit: Default::default(), guard_min: 1, checked: vec![], guard_ban: vec![], guard_for: Default::default(), guard_grade_limit: None, no_sentinels: false, no_intercept: false, hit: None, drives: 0 });
        assert_eq!(g.power_of(ts, false), 20000);
        g.battle = None;
        g.set_rest(ts, true);
        assert!(g.cards[&bb].rest);
        // riding puts both into the soul
        let next = g.new_card("T-G3", 0, "hand");
        let _ = g.ride_unit(0, next, false);
        assert!(g.players[0].mate.is_none());
        assert!(g.players[0].soul.contains(&ts) && g.players[0].soul.contains(&bb));
    }

    const SUM: &str = "[Stride]-Stride Step-[COST][Choose one or more cards with the sum of their grades being 3 or greater from your hand, and discard them] [Stride] this card on your (VC) from face down.";
    const ULTIMA: &str = "[Ultimate Stride](Released when the number of face up cards in your G zone is three or more! When it returns to the G zone, remove your G zone!)-Stride Step-[Choose a card with the same card name as your vanguard from your hand, and discard it] [Stride] this card on your (VC) from face down.";

    /// Player 0's stride step with one face down G unit; the vanguard has this name and text.
    fn stride_table(stride: &str, vanguard: (&str, &str)) -> (GameState, u64) {
        let mut g = seeker_table();
        for v in g.units_in(0, "VC") { g.move_card(v, "removed", None, Some(true), false, false, false); }
        for (id, name, grade, text) in [("T-V", vanguard.0, 3, vanguard.1), ("T-GU", "Test Dragon", 4, stride)] {
            let mut r = rec(id, name, grade, 11000, text);
            r.nation = "United Sanctuary".into();
            if grade == 4 { r.card_type = CardType::G; }
            g.cards_db().insert(id.into(), CardDef::from_record(r));
        }
        put(&mut g, 0, "T-V", "VC");
        g.players[0].vg_grade_at_start = 3;
        g.at_phase("stride");
        let u = g.new_card("T-GU", 0, "gzone");
        (g, u)
    }
    /// A card with this name, grade and text.
    fn extra(g: &mut GameState, name: &str, grade: i32, text: &str, zone: &str) -> u64 {
        let id = format!("T-X {name}{grade}");
        g.cards_db().insert(id.clone(), CardDef::from_record(rec(&id, name, grade, 5000, text)));
        g.new_card(&id, 0, zone)
    }
    fn open_damage(g: &GameState) -> usize { g.players[0].damage.iter().filter(|u| g.cards[u].face_up).count() }
    fn strides(g: &GameState) -> Vec<String> { g.stride_options(0).into_iter().map(|o| o.label).collect() }

    /// "I discard any card for stride even if it's not a grade3": what is printed on the G unit decides.
    #[test]
    fn a_stride_costs_what_is_printed() {
        // D-SS03/017EN: a grade 3 "Chronojet", and nothing else
        let nextage = "[Stride]-Stride Step-[COST][Discard a grade 3 card with \"Chronojet\" in its card name from hand], and [Stride] this card on your (VC) from face down. (When you stride, your original vanguard becomes a heart card, and this unit gets that card's [Power] and card name. At the end of the turn, return this unit face up)";
        let (mut g, u) = stride_table(nextage, ("Chronojet Dragon", ""));
        for (name, grade) in [("Plain Three", 3), ("Chronojet Kid", 1), ("Plain Two", 2)] { extra(&mut g, name, grade, "", "hand"); }
        assert!(strides(&g).is_empty(), "{:?}", strides(&g));
        let right = extra(&mut g, "Chronojet Dragon Z", 3, "", "hand");
        assert_eq!(strides(&g), ["Stride Test Dragon (discard a grade 3 card with \"Chronojet\" in its name)"]);
        let _ = g.do_stride(0, u);
        assert_eq!((g.vanguard(0), g.players[0].drop.clone(), g.players[0].hand.len()), (Some(u), vec![right], 3));
        // with two of them the player chooses, and sees nothing else
        let (mut g, u) = stride_table(nextage, ("Chronojet Dragon", ""));
        extra(&mut g, "Plain Three", 3, "", "hand");
        let right = [0, 1].map(|_| Some(extra(&mut g, "Chronojet Dragon", 3, "", "hand")));
        let seen = at_the_window(&mut g, vec![], |g| g.do_stride(0, u));
        assert_eq!(seen[0].0.options.iter().map(|o| o.card_uid).collect::<Vec<_>>(), right, "{}", seen[0].0.prompt);

        // V-SS01/004EN: the name of a card on (VC)
        let (mut g, u) = stride_table("[Stride]-Stride Step-[COST][Discard a card with the same card name as a card on your (VC)] [Stride] this card on your (VC) from face down.", ("Dragfall, Luard", ""));
        for _ in 0..2 { extra(&mut g, "Plain Three", 3, "", "hand"); }
        assert!(strides(&g).is_empty());
        let right = extra(&mut g, "Dragfall, Luard", 3, "", "hand");
        assert_eq!(strides(&g).len(), 1);
        let _ = g.do_stride(0, u);
        assert_eq!((g.vanguard(0), g.players[0].drop.clone()), (Some(u), vec![right]));

        // everything else goes by the sum of the grades: 1 and 2 are enough, 1 and 1 are not
        for (hand, enough) in [(vec![1, 2], true), (vec![1, 1], false), (vec![0, 0, 3], true), (vec![], false)] {
            let (mut g, u) = stride_table(SUM, ("Plain Three", ""));
            for (i, n) in hand.iter().enumerate() { extra(&mut g, &format!("Card {i}"), *n, "", "hand"); }
            assert_eq!(!strides(&g).is_empty(), enough, "{hand:?}");
            if !enough { continue; }
            assert_eq!(strides(&g), ["Stride Test Dragon (discard cards, total grade 3+)"]);
            // grade 0 and grade 0 do not pay, and nothing is discarded for them
            if hand == [0, 0, 3] {
                let answers = vec![DecisionAnswer::Indices { seq: g.seq + 1, indices: vec![0, 1], circle: None }];
                let seen = at_the_window(&mut g, answers, |g| g.do_stride(0, u));
                assert_eq!(seen.iter().map(|x| x.0.error.as_deref()).collect::<Vec<_>>(), [None, Some("These add up to 0 only")]);
                assert_eq!(seen[1].0.prompt, "Stride cost: discard cards with grades adding up to 3 or more");
                assert!(g.players[0].drop.is_empty() && g.vanguard(0) != Some(u));
            }
            // four copies of it are one choice
            for _ in 0..3 { g.new_card("T-GU", 0, "gzone"); }
            assert_eq!(strides(&g).len(), 1);
            let _ = g.do_stride(0, u);
            assert_eq!(g.vanguard(0), Some(u));
            assert!(g.players[0].drop.iter().map(|x| g.cards[x].def.grade).sum::<i32>() >= 3, "{hand:?}");
        }
    }

    /// Cards that count for more while a [Stride] is paid, also those that ask for a certain vanguard.
    #[test]
    fn cards_that_help_to_pay_for_a_stride() {
        // D-PV01/125EN and G-BT12/041EN
        const PLUS: &str = "[CONT](Hand):While you are paying the cost for [Stride], this card gets grade +2.";
        const ERADICATOR: &str = "[CONT](Hand):While you are paying the cost for [Stride], if you have a vanguard with \"Eradicator\" in its card name, this card gets grade +2.";
        for (text, grade, vanguard, enough) in [
            (PLUS, 1, "Plain Three", true), (PLUS, 0, "Plain Three", false),
            (ERADICATOR, 1, "Eradicator, Test", true), (ERADICATOR, 1, "Plain Three", false),
            // G-EB02/047EN and G-CB06/027EN
            ("[CONT](Hand):If you have a vanguard with \"Machining\" in its card name, this card may be discarded as a grade 3 while you are paying the cost for [Stride].", 0, "Machining Test", true),
            ("[CONT](Hand):If you have a vanguard with \"Star-vader\" in its card name, while you are paying the cost of a G unit with \"Star-vader\" in its card name for [Stride], this unit may be discarded as a grade 3.", 0, "Star-vader, Test", false),
            ("[CONT](Hand):If you have a vanguard with \"Star-vader\" in its card name, while you are paying the cost of a G unit with \"Dragon\" in its card name for [Stride], this unit may be discarded as a grade 3.", 0, "Star-vader, Test", true),
        ] {
            let (mut g, u) = stride_table(SUM, (vanguard, ""));
            let help = extra(&mut g, "Helper", grade, text, "hand");
            assert_eq!(!strides(&g).is_empty(), enough, "grade {grade} under {vanguard}: {text}");
            if enough { let _ = g.do_stride(0, u); assert_eq!((g.vanguard(0), g.zone_of(help)), (Some(u), "drop"), "{text}"); }
        }
    }

    /// Abilities that change what the next [Stride] of the turn costs.
    #[test]
    fn the_next_stride_can_cost_something_else() {
        // G-BT13/073EN, G-BT09/037EN and G-CHB01/040EN: free, for certain G units
        let free = |after: &str| format!("[AUTO](RC):[Retire this unit] At the beginning of your ride phase, you may pay the cost. If you do, until end of turn, {after}.");
        let overlord = free("you may [Stride] without paying the cost the next time you [Stride] a G unit with \"Overlord\" in its card name");
        let dudley = free("if you [Stride] a G unit with \"Dragon\" in its card name, you may [Stride] without paying the cost the next time you [Stride]");
        let musketeer = free("if you would [Stride] a G unit with \"Dragon\" in its card name, you may [Stride] without paying the cost the next time you [Stride]");
        // G-BT13/066EN: with a "Liberator" that lies in the damage zone face up
        let liberator = "[AUTO](RC):[Put this unit on the bottom of your deck] At the beginning of your ride phase, if you have a vanguard with \"Liberator\" in its card name, you may pay the cost. If you do, until end of turn, you may pay the cost for your next [Stride] with \"[Counter-Blast 1]\u{2010}card with \"Liberator\" in its card name\".";
        for (text, damage, words) in [(overlord.as_str(), "", None), (&dudley, "", Some("no cost")), (&musketeer, "", Some("no cost")),
            (liberator, "Test Liberator", Some("Counter-Blast 1 card with \"Liberator\" in its name")), (liberator, "Another", None)] {
            let (mut g, u) = stride_table(SUM, ("Liberator, Test", ""));
            let helper = extra(&mut g, "Helper", 1, text, "hand");
            g.move_card(helper, "field", Some("BL"), Some(true), false, false, false);
            if !damage.is_empty() { extra(&mut g, damage, 1, "", "damage"); }
            g.at_phase("ride");
            g.emit(EventData { name: "ride_phase".into(), player: Some(0), ..Default::default() });
            let _ = g.check_timing();
            assert_ne!(g.zone_of(helper), "field", "{text}: {:#?}", g.log_lines);
            g.at_phase("stride");
            assert_eq!(strides(&g).len(), usize::from(words.is_some()), "{text}: {:?}", strides(&g));
            if words.is_none() { continue; }
            assert!(strides(&g)[0].to_lowercase().contains(&words.unwrap().to_lowercase()), "{:?}", strides(&g));
            let _ = g.do_stride(0, u);
            assert_eq!((g.vanguard(0), open_damage(&g)), (Some(u), 0));
            // only the next one
            assert!(!g.players[0].fight_used.iter().any(|f| f.contains("stride")), "{:?}", g.players[0].fight_used);
        }
    }

    /// An [Ultimate Stride] (6.6.3) waits for three face up cards in the G zone and a vanguard of its
    /// nation, and takes the whole G zone with it when it goes back.
    #[test]
    fn an_ultimate_stride_has_its_own_rules() {
        // G-BT14/002EN
        let (mut g, u) = stride_table(ULTIMA, ("Plain Three", ""));
        let same = extra(&mut g, "Plain Three", 3, "", "hand");
        extra(&mut g, "Another Three", 3, "", "hand");
        for n in 0..3 {
            assert!(strides(&g).is_empty(), "{n} face up cards");
            let up = g.new_card("T-GU", 0, "gzone");
            g.cards.get_mut(&up).unwrap().face_up = true;
        }
        assert_eq!(strides(&g), ["Stride Test Dragon (discard a card with the same name as your vanguard)"]);
        // "without paying the cost the next time you [Stride]" is not for it
        g.players[0].fight_used.insert("turn:free_stride".into());
        assert_eq!(strides(&g).len(), 1);
        assert!(!strides(&g)[0].contains("no cost"));
        // the nation: Keter Sanctuary is United Sanctuary, Dragon Empire is not, and no nation is none
        let vg = g.vanguard(0).unwrap();
        for (nation, open) in [("Keter Sanctuary", true), ("Dragon Empire", false), ("", false), ("United Sanctuary", true)] {
            g.cards.get_mut(&vg).unwrap().def.nation = nation.into();
            assert_eq!(!strides(&g).is_empty(), open, "{nation}");
        }
        g.new_card("T-GU", 0, "gzone");
        let _ = g.do_stride(0, u);
        assert_eq!((g.vanguard(0), g.players[0].drop.clone(), g.players[0].gzone.len()), (Some(u), vec![same], 4));
        let _ = g.end_phase(0);
        assert_eq!(g.vanguard(0), Some(vg));
        assert_eq!((g.players[0].gzone.len(), g.players[0].removed.contains(&u)), (0, true), "{:#?}", g.log_lines);
        // an ordinary one comes back alone
        let (mut g, u) = stride_table(SUM, ("Plain Three", ""));
        extra(&mut g, "Plain Three", 3, "", "hand");
        g.new_card("T-GU", 0, "gzone");
        let _ = g.do_stride(0, u);
        let _ = g.end_phase(0);
        assert_eq!((g.players[0].gzone.len(), g.cards[&u].face_up), (2, true));
    }

    #[test]
    fn a_stride_can_be_paid_another_way() {
        // G-BT12/066EN: [Counter-Blast 1] and one of the two on (RC)
        const ESPADA: &str = "[CONT](RC):While you are paying the cost for [Stride], if you have a vanguard with \"Claret Sword Dragon\" in its card name, you may pay with \"[Counter-Blast 1 & Choose a \"Blue Espada Dragon\" from your (RC), and retire it\".";
        for (vanguard, damage, open) in [("Claret Sword Dragon", 1, true), ("Claret Sword Dragon", 0, false), ("Plain Three", 1, false)] {
            let (mut g, u) = stride_table(SUM, (vanguard, ""));
            let help = extra(&mut g, "Blue Espada Dragon", 1, ESPADA, "hand");
            g.move_card(help, "field", Some("BL"), Some(true), false, false, false);
            for _ in 0..damage { g.new_card("T-G2", 0, "damage"); }
            assert_eq!(!strides(&g).is_empty(), open, "{vanguard} {damage}");
            if !open { continue; }
            let _ = g.do_stride(0, u);
            assert_eq!((g.vanguard(0), g.zone_of(help), open_damage(&g)), (Some(u), "drop", 0));
        }
        // with enough cards in the hand the player is asked
        let (mut g, u) = stride_table(SUM, ("Claret Sword Dragon", ""));
        let help = extra(&mut g, "Blue Espada Dragon", 1, ESPADA, "hand");
        g.move_card(help, "field", Some("BL"), Some(true), false, false, false);
        g.new_card("T-G2", 0, "damage");
        let three = extra(&mut g, "Plain Three", 3, "", "hand");
        let answers = vec![pick(g.seq + 1, 1)];
        let seen = at_the_window(&mut g, answers, |g| { g.do_stride(0, u)?; g.go_on(crate::engine::bot::Stage::Main) });
        assert_eq!(seen[0].0.options.len(), 2, "{:?}", seen[0].0.options.iter().map(|o| o.label.clone()).collect::<Vec<_>>());
        assert_eq!((g.vanguard(0), g.zone_of(help), g.zone_of(three)), (Some(u), "drop", "hand"));

        // G-BT14/008EN: the more grade 1 cards in the drop zone, the cheaper, and for [Ultimate Stride] too
        let luard = "[CONT](VC)Ritual \u{ff38}:You may pay \"[Counter-Blast 4 & Choose a normal unit from your drop zone, and put it on the bottom of your deck. This cost is reduced by [Counter-Blast 1] for each grade 1 card in your drop zone\" as the cost for [Stride] and [Ultimate Stride].";
        for (stride, ones, damage, open) in [(SUM, 3, 1, true), (SUM, 3, 0, false), (SUM, 4, 0, true), (SUM, 0, 4, false), (ULTIMA, 4, 0, true)] {
            let (mut g, u) = stride_table(stride, ("Dragfall, Luard", luard));
            for i in 0..ones { extra(&mut g, &format!("One {i}"), 1, "", "drop"); }
            for _ in 0..damage { g.new_card("T-G2", 0, "damage"); }
            for _ in 0..3 { let up = g.new_card("T-GU", 0, "gzone"); g.cards.get_mut(&up).unwrap().face_up = true; }
            assert_eq!(!strides(&g).is_empty(), open, "{ones} grade 1 cards, {damage} damage: {:?}", strides(&g));
            if open { let _ = g.do_stride(0, u); assert_eq!((g.vanguard(0), g.players[0].drop.len(), open_damage(&g)), (Some(u), ones - 1, 0)); }
        }
        // G-CB05/S17EN: free, with one rear-guard or less; asked, the bot does not throw a card away
        let tirua = "[CONT](VC)[Generation Break 1]:During your ride phase, if the number of your rear-guards is one or less, you may [Stride] without paying the [Stride] cost.";
        for (rears, up, open) in [(1, 1, true), (2, 1, false), (0, 0, false)] {
            let (mut g, u) = stride_table(SUM, ("Chouchou Debut Stage, Tirua", tirua));
            for i in 0..rears { put(&mut g, 0, "T-G2", ["BL", "BR"][i]); }
            for _ in 0..up { let x = g.new_card("T-GU", 0, "gzone"); g.cards.get_mut(&x).unwrap().face_up = true; }
            assert_eq!(strides(&g), if open { vec!["Stride Test Dragon (no cost)"] } else { vec![] }, "{rears} rear-guards, {up} face up");
            let three = extra(&mut g, "Plain Three", 3, "", "hand");
            let _ = g.do_stride(0, u);
            assert_eq!((g.vanguard(0), g.zone_of(three)), (Some(u), if open { "hand" } else { "drop" }));
        }
        // G-EB03/019EN pays nothing, if its conditions are met
        let deletor = format!("{SUM}\n[CONT]:If you have a vanguard with \"Deletor\" in its card name, and the number of cards in your hand is one or less, this card may [Stride] without paying the [Stride] cost.");
        for (vanguard, hand, open) in [("Star-vader, Deletor", 1, true), ("Star-vader, Deletor", 2, false), ("Plain Three", 1, false)] {
            let (mut g, _) = stride_table(&deletor, (vanguard, ""));
            for i in 0..hand { extra(&mut g, &format!("Zero {i}"), 0, "", "hand"); }
            assert_eq!(strides(&g), if open { vec!["Stride Test Dragon (no cost)"] } else { vec![] }, "{vanguard} {hand}");
        }
    }

    /// The first vanguards of a Seeker deck (BT16/032EN, BT16/067EN): the ride brings them to (RC),
    /// and the Legion asks for their ability.
    #[test]
    fn seeker_starters_answer_the_legion() {
        const FILE: &str = "[AUTO]:Forerunner (When a unit of the same clan rides this unit, you may call this unit to (RC))\n[AUTO](RC):[Put this unit into your soul] When your vanguard [Legion], you may pay the cost. If you do, search your deck for up to one card named \"Blaster Blade Seeker\", call it to (RC), and shuffle your deck.";
        const HARTMY: &str = "[AUTO]:Forerunner (When a unit of the same clan rides this unit, you may call this unit to (RC))\n[AUTO](RC):When your vanguard [Legion], this unit gets [Power] +5000 until end of turn.";
        let table = |name: &str, text: &str| {
            let mut g = seeker_table();
            g.cards_db().insert("T-0".into(), CardDef::from_record(rec("T-0", name, 0, 5000, text)));
            for v in g.units_in(0, "VC") { g.move_card(v, "removed", None, Some(true), false, false, false); }
            let u = put(&mut g, 0, "T-0", "VC");
            let one = g.new_card("T-YM", 0, "hand");
            g.at_phase("ride");
            let _ = g.ride_unit(0, one, false);
            let _ = g.check_timing();
            assert_eq!(g.zone_tag(u), "RC", "{name}: {:#?}", g.log_lines);
            let vg = g.new_card("T-TS", 0, "hand");
            let _ = g.ride_unit(0, vg, false);
            let _ = g.check_timing();
            for v in g.units_in(1, "VC") { g.move_card(v, "removed", None, Some(true), false, false, false); }
            put(&mut g, 1, "T-G3", "VC");
            for _ in 0..2 { g.new_card("T-BB", 0, "deck"); }
            for _ in 0..4 { g.new_card("T-G2", 0, "drop"); }
            g.pending.clear();
            g.at_phase("main");
            (g, u)
        };
        // the bot's way through it
        let (mut g, u) = table("Advance Party Seeker, File", FILE);
        let legion = |g: &GameState| g.main_options(0).iter().position(|o| o.kind == "act" && o.label.contains("Legion")).expect("Legion is offered");
        let o = g.main_options(0)[legion(&g)].clone();
        let _ = g.activate_ability(0, o.card_uid.unwrap(), o.ai_idx.unwrap());
        let _ = g.check_timing();
        assert_eq!(g.zone_of(u), "soul", "{:#?}", g.log_lines);
        assert!(g.units_in(0, "RC").iter().any(|x| g.cards[x].def.name == "Blaster Blade Seeker"), "{:#?}", g.log_lines);
        let (mut g, u) = table("Seeker, Hartmy", HARTMY);
        let had = g.power_of(u, true);
        let o = g.main_options(0)[legion(&g)].clone();
        let _ = g.activate_ability(0, o.card_uid.unwrap(), o.ai_idx.unwrap());
        let _ = g.check_timing();
        assert_eq!(g.power_of(u, true), had + 5000, "{:#?}", g.log_lines);
        // a player is asked, and sees which card asks
        let (mut g, u) = table("Advance Party Seeker, File", FILE);
        let answers = vec![pick(g.seq + 1, legion(&g))];
        let seen = at_the_window(&mut g, answers, |g| g.go_on(crate::engine::bot::Stage::Main));
        let (ask, now, _) = seen.last().unwrap();
        assert!(ask.standby && ask.source_uid == Some(u) && ask.prompt.starts_with("Use Advance Party Seeker, File's ability?"), "{}", ask.prompt);
        assert!(now.effects.iter().any(|e| e.uid == u && e.state == WatchState::Armed && e.reasons.is_empty()), "the panel says the same: {:#?}", now.effects);
    }

    /// Rulings Q10949 and Q10950: a G unit has the card name and the Power of its heart as well (6.5.1.3).
    #[test]
    fn a_g_unit_is_named_like_its_heart() {
        let (mut g, u) = stride_table(SUM, ("Chronojet Dragon", ""));
        g.create_pseudo(0, "Chronojet Dragon", "crest");
        let vg = g.vanguard(0).unwrap();
        let rg = put(&mut g, 0, "T-G2", "FL");
        let plain = g.power_of(rg, true);
        assert_eq!(g.power_of(vg, true), 13000, "the crest changes the original Power");
        extra(&mut g, "Plain Three", 3, "", "hand");
        let _ = g.do_stride(0, u);
        let _ = g.check_timing();
        assert_eq!(g.vanguard(0), Some(u));
        assert_eq!(g.power_of(u, true), 11000 + 13000, "the changed original Power of the heart counts");
        let has = |name: &str| crate::cards::effects::CardFilter { name_has: vec![name.into()], ..Default::default() }.matches(&g, u, u);
        assert!(has("test dragon") && has("chronojet"));
        // "if you have a grade 3 or greater vanguard with "Chronojet" in its card name, all of your front row units get [Power] +5000 for each face up card in your G zone"
        let up = g.new_card("T-GU", 0, "gzone");
        g.cards.get_mut(&up).unwrap().face_up = true;
        assert_eq!((g.power_of(rg, true), g.power_of(u, true)), (plain + 5000, 11000 + 13000 + 5000));
    }

    /// 6.5.4.1: when the G unit leaves in the middle of a turn, its heart stands or rests like it did,
    /// and a G unit that was strode over is the vanguard first.
    #[test]
    fn a_heart_comes_back_as_its_g_unit_stood() {
        for rest in [true, false] {
            let (mut g, u) = stride_table(SUM, ("Chronojet Dragon", ""));
            let vg = g.vanguard(0).unwrap();
            extra(&mut g, "Plain Three", 3, "", "hand");
            let _ = g.do_stride(0, u);
            let over = g.new_card("T-GU", 0, "gzone");
            g.stride_on(0, over);
            assert_eq!((g.vanguard(0), g.players[0].hearts.clone()), (Some(over), vec![vg, u]));
            g.set_rest(over, rest);
            g.move_card(over, "gzone", None, Some(true), false, false, false);
            assert_eq!((g.vanguard(0), g.players[0].hearts.clone(), g.cards[&u].rest), (Some(u), vec![vg], rest));
            assert_eq!(g.power_of(u, true), 11000 + 11000);
            g.move_card(u, "gzone", None, Some(true), false, false, false);
            assert_eq!((g.vanguard(0), g.players[0].hearts.len(), g.cards[&vg].rest, g.cards[&vg].heart), (Some(vg), 0, rest, false));
        }
        // at the end of the turn all of them go (9.11.1)
        let (mut g, u) = stride_table(SUM, ("Chronojet Dragon", ""));
        let vg = g.vanguard(0).unwrap();
        extra(&mut g, "Plain Three", 3, "", "hand");
        let _ = g.do_stride(0, u);
        let over = g.new_card("T-GU", 0, "gzone");
        g.stride_on(0, over);
        g.set_rest(over, true);
        let _ = g.end_phase(0);
        assert_eq!((g.vanguard(0), g.cards[&vg].rest, g.players[0].gzone.len()), (Some(vg), true, 2));
    }

    /// Ruling Q11202: a G unit has the name of its heart, so what armed the vanguard stays with it.
    #[test]
    fn arms_stay_through_a_stride() {
        let (mut g, u) = stride_table(SUM, ("Test Knight", ""));
        let vg = g.vanguard(0).unwrap();
        g.cards_db().insert("T-ARM".into(), CardDef::from_record(CardDataRecord { card_type: CardType::Order, ..rec("T-ARM", "Test Blade", 1, 0, "Left Deity Arms - \"Test Knight\"\n[CONT](VC):The unit armed with this card gets [Power]+5000.") }));
        let arm = g.new_card("T-ARM", 0, "hand");
        assert!(g.can_arm(vg, arm), "{:?}", g.cards[&arm].def.rules);
        g.attach(vg, arm, "arms");
        extra(&mut g, "Plain Three", 3, "", "hand");
        let _ = g.do_stride(0, u);
        let _ = g.check_timing();
        assert_eq!((g.vanguard(0), g.attached(u, "arms"), g.attached(vg, "arms").len()), (Some(u), vec![arm], 0));
        let _ = g.end_phase(0);
        let _ = g.check_timing();
        assert_eq!((g.vanguard(0), g.attached(vg, "arms")), (Some(vg), vec![arm]));
    }

    /// "Until the end of your opponent's next turn, you get "..."" (DZ-SS15/LG12EN, D-SS12/045EN and others)
    /// is over when that turn is over.
    #[test]
    fn what_a_player_gets_ends_with_the_opponents_next_turn() {
        let (mut g, u) = with_card("[AUTO]:When this unit is placed on (RC), until the end of your opponent's next turn, you get \"All of your front row units get [Power]+5000.\".", "FL");
        g.emit(EventData { name: "placed".into(), card: Some(u), ..Default::default() });
        let _ = g.check_timing();
        let mut seen = Vec::new();
        for p in [0, 1, 0] {
            g.turn_player = p;
            seen.push(g.power_of(u, true));
            let _ = g.end_phase(p);
        }
        assert_eq!(seen, [14000, 14000, 9000], "its turn, the opponent's turn, and the turn after that");
    }

    #[test]
    fn legion_comes_back_after_a_stride() {
        let mut g = seeker_table();
        let ts = g.vanguard(0).unwrap();
        let bb = g.new_card("T-BB", 0, "deck");
        assert!(g.legion(0, ts, bb));
        let gu = g.db.cards.values().find(|c| c.card_type == CardType::G && !c.gguardian).map(|c| c.id.clone()).unwrap();
        let gu = g.new_card(&gu, 0, "gzone");
        for _ in 0..3 { g.new_card("T-G3", 0, "hand"); }
        let _ = g.do_stride(0, gu);
        assert_eq!(g.vanguard(0), Some(gu));
        assert!(g.players[0].mate.is_none());
        assert_eq!(g.players[0].hearts.len(), 2);
        let _ = g.end_phase(0);
        assert_eq!(g.vanguard(0), Some(ts));
        assert_eq!(g.players[0].mate, Some(bb));
    }

    #[test]
    fn on_place_ability_checks_vanguard_cost_and_target() {
        // (counter-blast available, vanguard, is the grade 2 rear-guard retired?)
        for (dmg, vg, hit) in [(1, "T-TS", true), (0, "T-TS", false), (1, "T-G3", false)] {
            let mut g = seeker_table();
            let old = g.vanguard(0).unwrap();
            g.move_card(old, "bind", None, Some(true), false, false, false);
            put(&mut g, 0, vg, "VC");
            for _ in 0..dmg { g.new_card("T-G2", 0, "damage"); }
            let g1 = put(&mut g, 1, "T-YM", "FL");
            let g2 = put(&mut g, 1, "T-G2", "FR");
            for z in 0..3 { let u = g.new_card("T-G2", z % 2, "soul"); let _ = u; }
            let bb = g.new_card("T-BB", 0, "hand");
            g.call_unit(0, bb, "FL", false);
            let _ = g.check_timing();
            assert_eq!(g.cards[&g2].zone == "drop", hit, "damage {} vanguard {}", dmg, vg);
            assert_eq!(g.cards[&g1].zone, "field", "grade 1 is never a legal target");
        }
    }

    #[test]
    fn unknown_text_is_never_offered() {
        let (abs, rep) = textparse::compile("[ACT](VC):[COST][Counter-Blast 1], if the moon is full, draw two cards.\n[ACT](RC):[COST][Sing a song], draw a card.");
        assert!(abs.is_empty(), "{:?}", abs);
        assert_eq!(rep.none, 2);
        // known requirements, unknown ending: the known part runs and the rest is named
        let (abs, rep) = textparse::compile("[ACT](VC):[COST][Counter-Blast 1], draw a card. Then dance.");
        assert_eq!((abs.len(), rep.partial), (1, 1));
    }

    /// put a unit with this text on the table and return the game and its uid
    fn with_card(text: &str, circle: &str) -> (GameState, u64) {
        let mut g = seeker_table();
        g.cards_db().insert("T-X".into(), CardDef::from_record(rec("T-X", "Test Knight", 2, 9000, text)));
        let u = put(&mut g, 0, "T-X", circle);
        (g, u)
    }
    fn auto_hit(g: &mut GameState, name: &str, card: u64, target: u64) {
        g.emit(EventData { name: name.into(), card: Some(card), target: Some(target), ..Default::default() });
        let _ = g.check_timing();
    }
    use crate::engine::state::EventData;

    /// How often the ability of a card called Test Knight has resolved.
    fn fired(g: &GameState) -> usize { g.log_lines.iter().filter(|l| l.contains("[AUTO] Test Knight")).count() }
    /// Each case: the timing, the circle of the card, what happens, and how often it must answer.
    fn play_out(cases: &[(&str, &str, &dyn Fn(&mut GameState, u64), usize)]) {
        for (when, circle, act, want) in cases {
            let (mut g, u) = with_card(&format!("[AUTO]:{}, look at the top card of your deck, and put it on the top of your deck.", when), circle);
            assert_eq!(g.cards[&u].def.abilities.len(), 1, "{}", when);
            assert!(g.cards[&u].def.abilities[0].manual_note.is_none(), "{}", when);
            g.hears.clear();
            let abs = g.cards[&u].def.abilities.clone();
            g.hear(&abs);
            let _ = g.check_timing();
            let before = fired(&g);
            act(&mut g, u);
            let _ = g.check_timing();
            assert_eq!(fired(&g) - before, *want, "{}\n{:#?}", when, g.log_lines);
        }
    }

    #[test]
    fn discards_know_what_they_paid_for() {
        const RIDE: &str = "When this card is discarded from hand while riding a grade 3 card from the ride deck or paying the cost for [Stride]";
        const PHASE: &str = "When this card is discarded from hand during your ride phase or main phase";
        fn drop_for(why: &'static str, id: &'static str) -> impl Fn(&mut GameState, u64) {
            move |g, u| { let v = g.new_card(id, 0, "ridedeck"); g.move_card(u, "hand", None, Some(true), false, false, false); g.discard_for(u, why, Some(v)); }
        }
        play_out(&[
            (RIDE, "FL", &drop_for("ride", "T-G3"), 1),
            (RIDE, "FL", &drop_for("ride", "T-G2"), 0),
            (RIDE, "FL", &drop_for("stride", "T-G2"), 1),
            (RIDE, "FL", &drop_for("cost", "T-G3"), 0),
            (PHASE, "FL", &drop_for("cost", "T-G3"), 1),
            (PHASE, "FL", &|g, u| { g.at_phase("battle"); drop_for("cost", "T-G3")(g, u) }, 0),
        ]);
    }

    #[test]
    fn a_cost_is_part_of_the_ability_but_not_of_its_effect() {
        let pay = |g: &mut GameState, u: u64| { let _ = g.pay_cost(0, u, &crate::cards::Cost { retire_self: true, ..Default::default() }); };
        let by = |g: &mut GameState, u: u64| { let other = put(g, 0, "T-YM", "BL"); g.acting = Some(other); g.retire_unit(u); g.acting = None; };
        let plain = |g: &mut GameState, u: u64| g.retire_unit(u);
        play_out(&[
            ("When this unit is retired from (RC) for the cost of your card", "FL", &pay, 1),
            ("When this unit is retired from (RC) for the cost of your card", "FL", &by, 0),
            ("When this unit is retired from (RC) for the effect or cost of your card", "FL", &pay, 1),
            ("When this unit is retired from (RC) for the effect or cost of your card", "FL", &by, 1),
            ("When this unit is retired from (RC) for the effect or cost of your card with \"Nobody\" in its card name", "FL", &by, 0),
            ("When this unit is retired from (RC) by your card's ability", "FL", &pay, 1),
            ("When this unit is retired from (RC) by your card's effect", "FL", &pay, 0),
            ("When this unit is retired from (RC) by your card's ability", "FL", &plain, 0),
            ("When this unit is retired from (RC) during your opponent's turn", "FL", &plain, 0),
            ("When this unit is retired from (RC) during your opponent's turn", "FL", &|g, u| { g.turn_player = 1; g.retire_unit(u) }, 1),
            ("When this unit is retired from a front row (RC)", "FL", &plain, 1),
            ("When this unit is retired from a front row (RC)", "BL", &plain, 0),
        ]);
    }

    #[test]
    fn calls_know_which_unit_made_room() {
        let over = |g: &mut GameState, _: u64| { let c = g.new_card("T-YM", 0, "hand"); g.call_unit(0, c, "FL", false); };
        let beside = |g: &mut GameState, _: u64| { let c = g.new_card("T-YM", 0, "hand"); g.call_unit(0, c, "BL", false); };
        let from_drop = |g: &mut GameState, u: u64| { put(g, 0, "T-YM", "FR"); g.move_card(u, "drop", None, Some(true), false, false, false); g.call_unit(0, u, "FR", false); };
        play_out(&[
            ("When your other unit is placed on the (RC) this unit is on", "FL", &over, 1),
            ("When your other unit is placed on the (RC) this unit is on", "FL", &beside, 0),
            ("When your other rear-guard is placed in the same column as this unit from hand", "FL", &beside, 1),
            ("When this card is placed on (RC) with your other grade 1 or less rear-guard", "FL", &from_drop, 1),
            ("When this card is placed on (RC) with your other grade 0 or less rear-guard", "FL", &from_drop, 0),
            ("When this unit is placed on a (RC) with a token unit", "FL", &from_drop, 0),
            ("When this unit is placed on a front row (RC) from drop", "FL", &from_drop, 1),
            ("When this unit is placed on a back row (RC)", "FL", &from_drop, 0),
        ]);
    }

    #[test]
    fn battle_timings_name_both_sides() {
        // the opponent attacks my vanguard with their vanguard or a rear-guard
        fn guard(from: &'static str, at: &'static str) -> impl Fn(&mut GameState, u64) {
            move |g, u| {
                g.turn_player = 1;
                g.at_phase("guard");
                let a = if from == "VC" { g.vanguard(1).unwrap() } else { put(g, 1, "T-G2", from) };
                let t = if at == "VC" { g.vanguard(0).unwrap() } else { put(g, 0, "T-G2", at) };
                g.battle = Some(crate::engine::state::BattleState { attacker: a, targets: vec![t], booster: None, left: Default::default(), no_hit: Default::default(), guard_min: 1, checked: vec![], guard_ban: vec![], guard_for: Default::default(), guard_grade_limit: None, no_sentinels: false, no_intercept: false, hit: None, drives: 0 });
                g.move_card(u, "hand", None, Some(true), false, false, false);
                g.call_to_gc(0, u, false);
            }
        }
        const G: &str = "When this unit is placed on (GC) during the battle your vanguard was attacked by your opponent's vanguard";
        play_out(&[
            (G, "FL", &guard("VC", "VC"), 1),
            (G, "FL", &guard("FL", "VC"), 0),
            (G, "FL", &guard("VC", "FR"), 0),
            ("When this unit is placed on (GC) during the battle your opponent's vanguard attacked", "FL", &guard("VC", "FR"), 1),
            ("When your vanguard attacks or is attacked", "FL", &|g, _| { let v = g.vanguard(0).unwrap(); auto_hit(g, "attack", v, v); auto_hit(g, "attacked", v, v); }, 2),
            ("When your vanguard with \"Nobody\" in its card name attacks or is attacked", "FL", &|g, _| { let v = g.vanguard(0).unwrap(); auto_hit(g, "attack", v, v); }, 0),
            ("When your other rear-guard attacks from the back row", "FL", &|g, _| { let b = put(g, 0, "T-YM", "BL"); auto_hit(g, "attack", b, b); }, 1),
            ("When your other rear-guard attacks from the back row", "FL", &|g, _| { let b = put(g, 0, "T-YM", "FR"); auto_hit(g, "attack", b, b); }, 0),
        ]);
    }

    #[test]
    fn each_half_of_a_joint_timing_is_heard_where_it_happens() {
        const H: &str = "At the end of the battle this card attacked during your turn or when this card was discarded from hand during your turn";
        const R: &str = "When this unit attacks from (VC) or is rode upon";
        let ride = |g: &mut GameState, u: u64| { g.move_card(u, "soul", None, Some(true), false, false, false); let v = g.vanguard(0).unwrap(); g.emit(EventData { name: "rode_upon".into(), card: Some(u), by_uid: Some(v), ..Default::default() }); };
        play_out(&[
            (H, "FL", &|g, u| auto_hit(g, "battle_end", u, u), 1),
            (H, "FL", &|g, u| { g.move_card(u, "hand", None, Some(true), false, false, false); g.discard_card(u); }, 1),
            (H, "FL", &|g, u| { g.turn_player = 1; g.move_card(u, "hand", None, Some(true), false, false, false); g.discard_card(u); }, 0),
            (R, "FL", &|g, u| auto_hit(g, "attack", u, u), 0),
            (R, "FL", &ride, 1),
        ]);
    }

    #[test]
    fn a_unit_that_moves_itself_is_not_the_one_that_intercepted() {
        let (mut g, u) = with_card("[AUTO](RC):When your unit intercepts from another (RC) in the same column as this unit, move this unit to (GC), and this unit gets Shield+5000 until end of that battle.", "BL");
        assert_eq!(g.cards[&u].def.abilities.len(), 1);
        let other = put(&mut g, 0, "T-G2", "FL");
        g.turn_player = 1;
        let (a, v) = (g.vanguard(1).unwrap(), g.vanguard(0).unwrap());
        g.battle = Some(crate::engine::state::BattleState { attacker: a, targets: vec![v], booster: None, left: Default::default(), no_hit: Default::default(), guard_min: 1, checked: vec![], guard_ban: vec![], guard_for: Default::default(), guard_grade_limit: None, no_sentinels: false, no_intercept: false, hit: None, drives: 0 });
        let abs = g.cards[&u].def.abilities.clone();
        g.hear(&abs);
        let was = g.traces(other);
        g.emit(EventData { name: "intercept".into(), card: Some(other), from: Some("RC".into()), was, ..Default::default() });
        let _ = g.check_timing();
        assert_eq!(g.cards[&other].circle.as_deref(), Some("FL"));
        assert_eq!(g.cards[&u].circle.as_deref(), Some("GC"), "{:#?}", g.log_lines);
        // the bonus lands on the unit that moved
        assert!(g.cards[&u].mods.iter().any(|m| m.mods.shield == 5000));
    }

    #[test]
    fn an_original_dress_answers_when_it_is_covered() {
        let mut g = seeker_table();
        g.cards_db().insert("T-D".into(), CardDef::from_record(rec("T-D", "Dressed", 2, 10000, "[overDress] - \"Base\" (You may overDress this unit over the specified card.)")));
        g.cards_db().insert("T-B".into(), CardDef::from_record(rec("T-B", "Base", 1, 8000, "[AUTO]:When this card becomes an originalDress, Soul-charge 1.")));
        let d = g.new_card("T-D", 0, "hand");
        let b = put(&mut g, 0, "T-B", "FL");
        let abs = g.cards[&b].def.abilities.clone();
        g.hear(&abs);
        let soul = g.players[0].soul.len();
        let _ = g.do_dress(0, d);
        let _ = g.check_timing();
        assert_eq!(g.attached(d, "dress"), vec![b]);
        assert_eq!(g.players[0].soul.len(), soul + 1, "{:#?}", g.log_lines);
    }

    #[test]
    fn draws_harmony_and_joint_timings() {
        let harmony = |g: &mut GameState, u: u64| for id in ["T-YM", "T-G2"] {
            let m = put(g, 0, id, if id == "T-YM" { "BL" } else { "BR" });
            crate::cards::effects::run(g, 0, u, &EventData::default(), &mut crate::cards::effects::Env { sel: vec![m], ..Default::default() }, &[crate::cards::effects::Step::Do(crate::cards::effects::Target::Chosen, crate::cards::effects::Act::Harmony)]);
        };
        play_out(&[
            ("When you draw a card", "FL", &|g, _| { g.draw(0, 2); }, 2),
            ("When you draw a card", "FL", &|g, _| { g.draw(1, 2); }, 0),
            ("When this unit becomes in harmony", "FL", &harmony, 1),
            ("When any player's unit is retired or [Stand] by the ability of your vanguard with \"Thing Saver\" in its card name", "FL", &|g, _| { let b = put(g, 1, "T-YM", "BL"); g.retire_unit(b); }, 0),
            ("When any player's unit is retired or [Stand] by the ability of your vanguard with \"Thing Saver\" in its card name", "FL", &|g, _| { let b = put(g, 1, "T-YM", "BL"); g.acting = g.vanguard(0); g.retire_unit(b); g.acting = None; }, 1),
            ("When this unit is placed on (RC) from hand or on (GC) from hand", "FL", &|g, u| { g.move_card(u, "drop", None, Some(true), false, false, false); g.call_unit(0, u, "FL", false); }, 0),
            ("When this unit is placed on (RC) from hand or on (GC) from hand", "FL", &|g, u| { g.move_card(u, "hand", None, Some(true), false, false, false); g.call_unit(0, u, "FL", false); }, 1),
        ]);
    }

    #[test]
    fn bullets_keep_the_condition_above_them() {
        let t = "[CONT]:If your vanguard is \"Somebody Else\", this card gets all of the following.\n・[ACT](RC):Draw a card.\n・[ACT](RC):Soul-Charge 1.";
        let (g, u) = with_card(t, "FL");
        assert_eq!(g.cards[&u].def.abilities.len(), 2);
        assert_eq!(acts(&g, u), 0);
        let (g, u) = with_card(&t.replace("Somebody Else", "Seeker, Thing Saver Dragon"), "FL");
        assert_eq!(acts(&g, u), 2);
        // a heading nobody understands takes its lines with it
        let (g, u) = with_card(&t.replace("your vanguard is \"Somebody Else\"", "the moon is full"), "FL");
        assert_eq!(acts(&g, u), 0);
    }

    #[test]
    fn attack_hits_is_not_the_same_as_attacks() {
        let (mut g, u) = with_card("[AUTO](RC):When this unit's attack hits a vanguard, draw a card.", "FL");
        let vg = g.vanguard(1).unwrap();
        let rg = put(&mut g, 1, "T-G2", "FL");
        let n = g.players[0].hand.len();
        auto_hit(&mut g, "attack", u, vg);
        auto_hit(&mut g, "hit", u, rg);
        assert_eq!(g.players[0].hand.len(), n);
        auto_hit(&mut g, "hit", u, vg);
        assert_eq!(g.players[0].hand.len(), n + 1);
    }

    #[test]
    fn filtered_costs_need_the_right_cards() {
        let (mut g, u) = with_card("[ACT](RC):COST [Soul-Blast 1 grade 3], and draw a card.", "FL");
        g.new_card("T-G2", 0, "soul");
        assert_eq!(acts(&g, u), 0, "a grade 2 in the soul does not pay for it");
        let g3 = g.new_card("T-G3", 0, "soul");
        assert_eq!(acts(&g, u), 1);
        let _ = g.activate_ability(0, u, 0);
        assert_eq!(g.cards[&g3].zone, "drop");
    }

    #[test]
    fn who_retired_it_matters() {
        let (mut g, u) = with_card("[AUTO]:When this unit is retired from (RC) by your card's ability, draw a card.", "FL");
        let n = g.players[0].hand.len();
        g.acting = g.vanguard(1);
        g.retire_unit(u);
        g.acting = None;
        let _ = g.check_timing();
        assert_eq!(g.players[0].hand.len(), n, "the opponent did it");
        let u = put(&mut g, 0, "T-X", "FL");
        g.acting = g.vanguard(0);
        g.retire_unit(u);
        g.acting = None;
        let _ = g.check_timing();
        assert_eq!(g.players[0].hand.len(), n + 1);
    }

    #[test]
    fn a_granted_ability_ends_with_the_turn() {
        let (mut g, u) = with_card("[ACT](RC)[1/Turn]:This unit gets Power+5000 and \"[AUTO](RC):When this unit's attack hits, draw a card.\" until end of turn.", "FL");
        assert_eq!(g.cards[&u].def.abilities.len(), 1, "the quoted ability is not the card's own");
        let _ = g.activate_ability(0, u, 0);
        assert_eq!(g.cards[&u].def.abilities.len(), 2);
        assert_eq!(g.power_of(u, true), 14000);
        let _ = g.end_phase(0);
        assert_eq!(g.cards[&u].def.abilities.len(), 1);
    }

    #[test]
    fn two_timings_in_one_ability() {
        let (mut g, u) = with_card("[AUTO]:When this unit is placed on (RC) from hand or retired from (RC), draw a card.", "FL");
        let n = g.players[0].hand.len();
        g.retire_unit(u);
        let _ = g.check_timing();
        assert_eq!(g.players[0].hand.len(), n + 1);
        g.discard_card(u);
        let _ = g.check_timing();
        assert_eq!(g.players[0].hand.len(), n + 1, "being discarded is neither");
    }

    #[test]
    fn riding_restrictions_and_other_names() {
        let r = crate::cards::textparse::card_rules("[CONT]:This card can only be ridden from \"Blaster Blade\".\n[CONT]:This card is also regarded as \"Alfred\".\n[CONT]:You may have up to eight \"Test Knight\" in a deck.");
        assert!(r.ride_from.is_some());
        assert_eq!(r.aliases, vec!["alfred".to_string()]);
        assert_eq!(r.max_copies, Some(8));
    }

    #[test]
    fn clan_names_survive_the_import() {
        let t = crate::scraper::clean_text("[AUTO]:When another <Royal Paladin> rides this unit, you may call this card to (RC).<br><font color=\"red\">x</font> &ltNarukami&gt");
        assert!(t.contains("<Royal Paladin>") && t.contains("<Narukami>") && !t.contains("font"), "{}", t);
    }

    /// How much of the official card list the parser understands (needs the corpus file).
    /// give player 0 an order card with this text; is it offered in the main phase?
    /// What the players see of an ability is what the game allows: one thing missing after the
    /// other, until it is ready. (The cases of an earlier rule checker, see 724eda5.)
    #[test]
    fn an_effect_is_ready_only_when_nothing_is_missing() {
        use watcher::WatchState as W;
        let (mut g, u) = with_card("[ACT](RC)[1/Turn]:[COST][Counter-Blast 1], and if your opponent has a grade 1 or less rear-guard, draw a card.", "FL");
        g.players[0].damage.clear();
        let now = |g: &GameState| {
            let w = watcher::scan(g, 0).into_iter().find(|w| w.uid == u).unwrap();
            // the engine asks for these in the main phase only
            if g.phase == "main" { assert_eq!(acts(g, u), usize::from(w.state == W::Ready), "shown as {:?}", w.state); }
            (w.state, w.reasons.join("; "))
        };
        let (state, why) = now(&g);
        assert!(state == W::Blocked && why.contains("Counter-Blast 1") && why.contains("grade 1 or less"), "{state:?} {why}");
        // a card that lies face down does not pay
        put(&mut g, 1, "T-YM", "BL");
        let d = g.new_card("T-G2", 0, "damage");
        g.cards.get_mut(&d).unwrap().face_up = false;
        let (state, why) = now(&g);
        assert!(state == W::Blocked && why.contains("Counter-Blast 1") && !why.contains("grade 1"), "{state:?} {why}");
        g.cards.get_mut(&d).unwrap().face_up = true;
        assert_eq!(now(&g), (W::Ready, String::new()));
        // everything is there, but it is not the time
        g.at_phase("battle");
        assert_eq!(now(&g).0, W::Armed);
        g.at_phase("main");
        g.cards.get_mut(&u).unwrap().used.insert(0);
        assert_eq!(now(&g).0, W::Used);
        g.cards.get_mut(&u).unwrap().used.clear();
        assert!(g.lock(u, false));
        assert!(acts(&g, u) == 0 && watcher::scan(&g, 0).iter().all(|w| w.uid != u || w.state != W::Ready), "locked");
    }

    #[test]
    fn watcher_enforces_the_normal_activation_window() {
        let (mut g, u) = with_card("[ACT](RC):This unit gets [Power]+1000 until end of turn.", "FL");
        let ready = |g: &GameState| watcher::scan(g, 0).iter().any(|w| w.uid == u && w.state == WatchState::Ready);
        let base = g.power_of(u, true);
        assert!(ready(&g));
        for phase in ["ride", "battle", "guard", "drive", "damage", "end"] {
            g.at_phase(phase);
            assert!(!ready(&g), "{phase}");
            assert_eq!(acts(&g, u), 0, "{phase}");
            let _ = g.activate_ability(0, u, 0);
            assert_eq!(g.power_of(u, true), base, "{phase}");
        }
        g.turn_player = 1;
        g.at_phase("main");
        assert!(!ready(&g));
        assert!(!watcher::check(&g, 0, u, 0, &EventData::default()).is_empty());
        // An effect explicitly activating an ACT at another timing still
        // uses the cost-free path; wrong source zones are never legal.
        assert!(watcher::check_free(&g, 0, u, 0, &EventData::default()).is_empty());
        g.turn_player = 0;
        g.at_phase("main");
        assert!(!watcher::check(&g, 1, u, 0, &EventData::default()).is_empty());
        g.move_card(u, "drop", None, Some(true), false, false, false);
        assert!(!watcher::check(&g, 0, u, 0, &EventData::default()).is_empty());
        assert!(!watcher::check_free(&g, 0, u, 0, &EventData::default()).is_empty());
    }

    #[test]
    fn watcher_uses_the_pending_event_and_turn_player_priority() {
        use crate::cards::effects::Cond;
        let (mut g, u) = with_card("[AUTO](RC):When this unit attacks, draw a card.", "FL");
        let v = put(&mut g, 1, "T-X", "FL");
        let hand = g.players[0].hand.len();
        let _ = g.activate_ability(0, u, 0);
        assert_eq!(g.players[0].hand.len(), hand, "AUTO cannot be used directly");
        // Exercise an event-dependent requirement without depending on the
        // text parser's decision to represent it as a filter or a condition.
        for card in [u, v] {
            g.cards.get_mut(&card).unwrap().def.abilities[0].needs.push(Cond::EvSelf);
        }
        let status = |g: &GameState, p, uid| {
            watcher::scan(g, p).into_iter().find(|w| w.uid == uid && w.ability == Some(0)).map(|w| w.state)
        };
        assert_ne!(status(&g, 0, u), Some(WatchState::Ready));
        g.cards.get_mut(&u).unwrap().def.abilities[0].cost = Some(crate::cards::Cost { cb: 1, ..Default::default() });
        g.players[0].damage.clear();
        let target0 = g.vanguard(1);
        let target1 = g.vanguard(0);
        g.emit(EventData { name: "attack".into(), card: Some(u), target: target0, ..Default::default() });
        g.emit(EventData { name: "attack".into(), card: Some(v), target: target1, ..Default::default() });
        assert_eq!(status(&g, 0, u), Some(WatchState::Blocked));
        assert_eq!(status(&g, 1, v), Some(WatchState::Ready));
        g.new_card("T-G2", 0, "damage");
        assert_eq!(status(&g, 0, u), Some(WatchState::Ready));
        assert_eq!(status(&g, 1, v), Some(WatchState::Armed));
        // A triggered ability retains the event even if its card changes zone.
        g.move_card(u, "drop", None, Some(true), false, false, false);
        assert_eq!(status(&g, 0, u), Some(WatchState::Ready));
        g.pending.retain(|e| e.card_uid != u);
        assert_eq!(status(&g, 1, v), Some(WatchState::Ready));
        g.pending.clear();
        assert_ne!(status(&g, 1, v), Some(WatchState::Ready));
    }

    #[test]
    fn watcher_shows_orders_from_permitted_zones_only_at_play_timing() {
        let mut g = seeker_table();
        let (u, ok) = order_offered(&mut g, "This card can be played from drop!\nDraw a card.");
        assert!(ok);
        g.move_card(u, "drop", None, Some(true), false, false, false);
        let status = |g: &GameState| watcher::scan(g, 0).into_iter().find(|w| w.uid == u && w.ability.is_none()).map(|w| w.state);
        assert_eq!(status(&g), Some(WatchState::Ready));
        assert!(g.can_play_order(0, u, false));
        g.at_phase("battle");
        assert_eq!(status(&g), Some(WatchState::Armed));
        assert!(!g.can_play_order(0, u, false));
        g.turn_player = 1;
        g.at_phase("main");
        assert_eq!(status(&g), Some(WatchState::Armed));
        assert!(!g.can_play_order(0, u, false));
        g.turn_player = 0;
        g.at_phase("main");
        g.move_card(u, "bind", None, Some(true), false, false, false);
        assert!(!g.can_play_order(0, u, false));
        assert_ne!(status(&g), Some(WatchState::Ready));
    }

    #[test]
    fn watcher_guard_abilities_and_blitz_orders_share_the_guard_window() {
        let (mut g, u) = with_card("[ACT](RC):This unit gets [Power]+1000 until end of turn.", "FL");
        g.cards.get_mut(&u).unwrap().def.abilities[0].timing = "guard".into();
        let q = g.create_pseudo(0, "Quick Shield", "hand").unwrap();
        let status = |g: &GameState, uid| watcher::scan(g, 0).into_iter().find(|w| w.uid == uid).map(|w| w.state);
        assert_eq!(status(&g, u), Some(WatchState::Armed));
        assert_eq!(status(&g, q), Some(WatchState::Armed));
        g.turn_player = 1;
        let (a, v) = (g.vanguard(1).unwrap(), g.vanguard(0).unwrap());
        fight(&mut g, a, v);
        g.at_phase("guard");
        assert_eq!(status(&g, u), Some(WatchState::Ready));
        assert_eq!(status(&g, q), Some(WatchState::Ready));
        assert!(g.guard_options(0).iter().any(|o| o.card_uid == Some(u) && o.kind == "act"));
        assert!(g.can_play_order(0, q, true));
        g.players[0].status.insert("ban:blitz".into(), crate::cards::Duration::Turn);
        assert_eq!(status(&g, q), Some(WatchState::Blocked));
        assert!(!g.can_play_order(0, q, true));
        g.at_phase("drive");
        assert_eq!(status(&g, u), Some(WatchState::Armed));
        assert!(!g.can_play_order(0, q, true));
    }

    /// Player 0 plays this in the window, with answers given beforehand. Every question comes back
    /// with the panel and the announcements of that moment. The match stops when no answer is left.
    fn at_the_window(g: &mut GameState, answers: Vec<DecisionAnswer>, run: impl FnOnce(&mut GameState) -> Result<(), EngineStop>) -> Vec<(DecisionRequest, EngineSnapshot, Vec<AnimEvent>)> {
        let ((tx, msgs), (hand_in, rx)) = (std::sync::mpsc::channel(), std::sync::mpsc::channel());
        for a in answers { hand_in.send(a).unwrap(); }
        drop(hand_in);
        (g.tx, g.rx) = (Some(tx), Some(rx));
        assert!(run(g).is_err(), "it stops at a question");
        (g.tx, g.rx) = (None, None);
        msgs.try_iter().filter_map(update).filter_map(|(s, req, a)| Some((req?, s, a))).collect()
    }
    fn pick(seq: u64, i: usize) -> DecisionAnswer { DecisionAnswer::Indices { seq, indices: vec![i], circle: None } }

    /// The play timing (11.6.2): who has chosen something can use nothing else until all of that is
    /// done, and the panel says so. What becomes usable again after it is no news.
    #[test]
    fn nothing_is_ready_while_a_choice_is_carried_out() {
        use crate::engine::bot::Stage;
        let (mut g, u) = with_card("[ACT](RC):This unit gets [Power]+1000 until end of turn.", "FL");
        let c = g.new_card("T-G2", 0, "hand");
        let all = g.main_options(0);
        let call = all.iter().position(|o| o.kind == "call" && o.card_uid == Some(c)).unwrap();
        let circle = all[call].circles.iter().position(|x| x == "BC").unwrap();
        // the card, then its circle
        let answers = vec![pick(g.seq + 1, call), pick(g.seq + 2, circle)];
        let seen = at_the_window(&mut g, answers, |g| g.go_on(Stage::Main));
        let row = |s: &EngineSnapshot| s.effects.iter().find(|e| e.uid == u).unwrap().state;
        let asked: Vec<_> = seen.iter().map(|(r, s, _)| (r.is_circle_choice, r.options.iter().any(|o| o.card_uid == Some(u) && o.kind == "act"), row(s))).collect();
        assert_eq!(asked, [(false, true, WatchState::Ready), (true, false, WatchState::Armed), (false, true, WatchState::Ready)]);
        let news = |seen: &[(DecisionRequest, EngineSnapshot, Vec<AnimEvent>)]| seen.iter().map(|x| x.2.iter().filter(|a| matches!(a, AnimEvent::EffectReady { card_name, .. } if card_name == "Test Knight")).count()).collect::<Vec<_>>();
        assert_eq!(news(&seen), [1, 0, 0], "told once");
        // nor can anything be started from there, whatever asks for it
        assert_eq!(g.play_timing, Some((0, "main")));
        let base = g.power_of(u, true);
        g.busy(|g| { assert_eq!(acts(g, u), 0); let _ = g.activate_ability(0, u, 0); });
        assert_eq!((g.power_of(u, true), acts(&g, u)), (base, 1));
        // the next turn is another matter
        g.turn += 2;
        g.ui_gone = false;
        assert_eq!(news(&at_the_window(&mut g, vec![], |g| g.go_on(Stage::Main))), [1]);
    }

    /// What is done by hand can set something off. That is dealt with before the player goes on
    /// (11.6.2.1): waiting any longer, it would keep every ability and order from being used.
    #[test]
    fn abilities_can_be_used_after_something_is_done_by_hand() {
        use crate::engine::bot::Stage;
        let (mut g, u) = with_card("[ACT](RC):This unit gets [Power]+1000 until end of turn.", "FL");
        let c = CardDef::from_record(rec("T-RET", "Last Word", 1, 7000, "[AUTO]:When this unit is put into the drop zone from (RC), draw a card."));
        g.hear(&c.abilities);
        g.cards_db().insert("T-RET".into(), c);
        let gone = put(&mut g, 0, "T-RET", "BL");
        let hand = g.players[0].hand.len();
        let seen = at_the_window(&mut g, vec![DecisionAnswer::Manual(ManualCmd::Retire(gone))], |g| g.go_on(Stage::Main));
        assert_eq!(seen.len(), 2);
        assert_eq!((g.zone_of(gone), g.players[0].hand.len(), g.pending.len()), ("drop".into(), hand + 1, 0));
        for (r, s, _) in &seen {
            assert!(r.options.iter().any(|o| o.card_uid == Some(u) && o.kind == "act"));
            assert_eq!(s.effects.iter().find(|e| e.uid == u).unwrap().state, WatchState::Ready);
        }
    }

    /// An effect can ask for an attack in any turn. The defending player guards (10.5.1.2), and
    /// that is the opponent of who attacks, not of the turn player.
    #[test]
    fn the_defending_player_guards_in_the_own_turn_too() {
        for ban in [false, true] {
            // (in the back row, so that the vanguard is the only one to attack)
            let (mut g, u) = with_card("[ACT](RC):This unit gets [Power]+1000 until end of turn.", "BL");
            g.cards.get_mut(&u).unwrap().def.abilities[0].timing = "guard".into();
            let q = g.create_pseudo(0, "Quick Shield", "hand").unwrap();
            let a = put(&mut g, 1, "T-G2", "FL");
            if ban { g.players[0].status.insert("ban:blitz".into(), crate::cards::Duration::Turn); }
            assert_eq!(g.turn_player, 0);
            let seen = at_the_window(&mut g, vec![], |g| g.do_battle(1, a));
            let (r, s, _) = seen.last().unwrap();
            assert_eq!((r.phase.as_str(), r.player, g.defender()), ("guard", 0, Some(0)));
            let kind = |uid| r.options.iter().find(|o| o.card_uid == Some(uid)).map(|o| o.kind.as_str());
            let row = |uid| s.effects.iter().find(|e| e.uid == uid).unwrap().state;
            assert_eq!((kind(u), row(u)), (Some("act"), WatchState::Ready));
            assert_eq!((kind(q), row(q)), if ban { (None, WatchState::Blocked) } else { (Some("blitz"), WatchState::Ready) });
        }
    }

    #[test]
    fn an_order_does_not_pay_with_itself() {
        let mut g = seeker_table();
        g.players[0].hand.clear();
        let (o, ok) = order_offered(&mut g, "Play this with [COST][Discard a card from your hand]!\nDraw two cards.");
        assert!(!ok, "the order is the only card in hand");
        g.new_card("T-G2", 0, "hand");
        assert!(g.can_play_order(0, o, false));
        g.players[0].orders_played = g.players[0].order_limit;
        assert!(!g.can_play_order(0, o, false), "one order in a turn");
    }

    #[test]
    fn one_card_does_not_pay_for_two_parts_of_a_cost() {
        // V-TB01/023EN and D-TB04/002EN
        let crit = "[AUTO](RC):When your vanguard attacks, [COST][discard a card from your hand & reveal a Critical trigger from your hand], and draw a card.";
        let same = "[AUTO](VC):At the end of the battle this unit attacked, [COST][discard a card from hand & put a card with the same card name as this unit from (RC) or hand into your soul], and draw a card.";
        for (text, circle, on_field) in [(crit, "FL", false), (same, "VC", false), (same, "VC", true)] {
            let (mut g, u) = with_card(text, circle);
            let mut r = rec("T-CT", "A Critical", 0, 5000, "");
            r.trigger = Some(crate::cards::TriggerType::Crit);
            g.cards_db().insert("T-CT".into(), CardDef::from_record(r));
            let id = if circle == "VC" { g.cards[&u].def.id.clone() } else { "T-CT".to_string() };
            for x in g.players[0].hand.clone() { g.move_card(x, "drop", None, None, false, false, false); }
            let k = g.cards[&u].def.abilities[0].cost.clone().unwrap();
            assert!(!k.extra.is_empty(), "{k:?}");
            let only = g.new_card(&id, 0, "hand");
            assert!(!g.can_pay(0, u, &k), "one card for both: {text}");
            // with another card in hand, or a unit of that name on the field, there are two
            let more = if on_field { put(&mut g, 0, &id, "FL") } else { g.new_card("T-G2", 0, "hand") };
            assert!(g.can_pay(0, u, &k), "{:?}", watcher::missing_cost(&g, 0, u, &k));
            let _ = g.pay_cost(0, u, &k);
            let zones = (g.cards[&only].zone.as_str(), g.cards[&more].zone.as_str());
            assert_eq!(zones, if circle == "FL" { ("hand", "drop") } else if on_field { ("drop", "soul") } else { ("soul", "drop") }, "{text}");
        }
    }

    fn cost_of(g: &GameState, u: u64) -> crate::cards::Cost { g.cards[&u].def.abilities.iter().find_map(|a| a.cost.clone()).unwrap() }
    fn zones(g: &GameState, v: &[u64]) -> Vec<String> { v.iter().map(|u| g.cards[u].zone.clone()).collect() }
    /// A person pays: the cards of the first question, or none when nothing had to be asked.
    fn first_choice(g: &mut GameState, u: u64, k: &crate::cards::Cost) -> Vec<u64> {
        let ((tx, msgs), (_, rx)) = (std::sync::mpsc::channel(), std::sync::mpsc::channel());
        (g.tx, g.rx) = (Some(tx), Some(rx));
        let _ = g.pay_cost(0, u, k);
        (g.tx, g.rx) = (None, None);
        let ask = msgs.try_iter().filter_map(update).find_map(|x| x.1);
        ask.map(|r| r.options.iter().filter_map(|o| o.card_uid).collect()).unwrap_or_default()
    }

    /// All parts of a cost are paid at the same time (rules 11.7.1 and 11.8.2.2): what has just
    /// been soul-blasted does not lie in the drop zone to be bound for the same cost.
    #[test]
    fn a_card_just_paid_does_not_pay_again() {
        // D-BT02/110EN
        let (mut g, u) = with_card("[ACT]Drop[1/turn]:[COST][Soul-Blast 1 & Bind an order card from your drop], and call this card to an open (RC).", "FL");
        g.move_card(u, "drop", None, Some(true), false, false, false);
        g.players[0].soul.clear();
        let mut order = rec("T-OR", "Some Order", 1, 0, "Draw a card.");
        order.card_type = CardType::Order;
        g.cards_db().insert("T-OR".into(), CardDef::from_record(order));
        let (k, below) = (cost_of(&g, u), g.new_card("T-OR", 0, "soul"));
        assert_eq!(watcher::missing_cost(&g, 0, u, &k).len(), 1, "no order lies in the drop zone yet: {:?}", watcher::missing_cost(&g, 0, u, &k));
        let old = g.new_card("T-OR", 0, "drop");
        assert_eq!(first_choice(&mut g, u, &k), [0; 0], "there is nothing to choose");
        assert_eq!(zones(&g, &[below, old]), ["drop", "bind"]);
    }

    /// DZ-BT05/025EN: a card that is bound for its own ability is not soul-blasted for it as well.
    #[test]
    fn a_card_that_pays_with_itself_pays_for_nothing_else() {
        let (mut g, u) = with_card("[ACT](Soul):If you have a grade 3 or greater vanguard with \"Greedon\" in its card name, [COST][Soul-Blast 1 & bind this card], choose one of your opponent's rear-guards, and put it into soul.", "FL");
        g.players[0].soul.clear();
        g.move_card(u, "soul", None, Some(true), false, false, false);
        let k = cost_of(&g, u);
        assert_eq!(watcher::missing_cost(&g, 0, u, &k), ["Soul-Blast 1: needs 1 card(s) in soul (you have 0)"]);
        let other = g.new_card("T-G2", 0, "soul");
        assert_eq!(first_choice(&mut g, u, &k), [0; 0], "only the other one can be blasted");
        assert_eq!(zones(&g, &[u, other]), ["bind", "drop"]);
    }

    /// A Soul-Blast takes any card of the soul (rule 7.25.1), the one whose ability it is for as
    /// well: "when this unit is rode upon" can be paid with that unit when nothing else is there.
    #[test]
    fn a_card_in_the_soul_can_pay_for_its_own_ability() {
        // D-LBT01/079EN
        let (mut g, u) = as_vanguard("[AUTO]:When this unit is rode upon, [COST][Soul-Blast 1], choose up to one <Ghost> from your drop, and put it into your hand.");
        g.mind.skill = [crate::engine::bot::Skill::Old; 2];
        g.players[0].soul.clear();
        let next = g.new_card("T-G3", 0, "hand");
        let _ = g.ride_unit(0, next, false);
        assert_eq!((zones(&g, &[u]), g.players[0].soul.len()), (vec!["soul".to_string()], 1));
        let _ = g.check_timing();
        assert_eq!((zones(&g, &[u]), fired(&g)), (vec!["drop".to_string()], 1), "{:#?}", g.log_lines);
    }

    /// "Choose one or more cards with the sum of their grades being 3 or greater": a person marks
    /// them all together, is told when they are too few, and may give more than needed (14.12.3.1).
    #[test]
    fn cards_for_a_sum_of_grades_are_marked_together() {
        let ids = ["T-YM", "T-G2", "T-G0", "T-G3"];
        let run = |answers: Vec<Vec<usize>>| {
            let mut g = seeker_table();
            g.cards_db().insert("T-G0".into(), CardDef::from_record(rec("T-G0", "Plain Zero", 0, 5000, "")));
            g.players[0].hand.clear();
            let hand: Vec<u64> = ids.iter().map(|id| g.new_card(id, 0, "hand")).collect();
            let grades: Vec<(u64, i32)> = hand.iter().map(|&u| (u, g.grade_of(u))).collect();
            let ((tx, msgs), (hand_in, rx)) = (std::sync::mpsc::channel(), std::sync::mpsc::channel());
            for (i, indices) in answers.into_iter().enumerate() { hand_in.send(DecisionAnswer::Indices { seq: g.seq + 1 + i as u64, indices, circle: None }).unwrap(); }
            drop(hand_in);
            (g.tx, g.rx) = (Some(tx), Some(rx));
            let got = g.choose_sum(0, "Which ones?", &grades, 3).unwrap_or_default();
            let asked: Vec<DecisionRequest> = msgs.try_iter().filter_map(update).filter_map(|x| x.1).collect();
            (got.iter().map(|u| hand.iter().position(|h| h == u).unwrap()).collect::<Vec<usize>>(), asked)
        };
        // too little: a grade 0, then a grade 1 and a grade 0; at last the grades 1 and 2
        let (got, asked) = run(vec![vec![2], vec![0, 2], vec![0, 1]]);
        assert_eq!(got, [0, 1]);
        assert_eq!(asked.iter().map(|r| r.error.as_deref()).collect::<Vec<_>>(), [None, Some("These add up to 0 only"), Some("These add up to 1 only")]);
        assert!(asked.iter().all(|r| r.min == 1 && r.max == 4 && r.options.len() == 4 && r.prompt == "Which ones?"));
        // one grade 3 is enough, and more than that is allowed
        assert_eq!(run(vec![vec![3]]).0, [3]);
        assert_eq!(run(vec![vec![2, 3]]).0, [2, 3]);
    }

    /// BT05/002EN: two special parts want the same unit, for it is both of the two that are named.
    #[test]
    fn a_choice_never_spoils_the_rest_of_the_cost() {
        let (mut g, u) = as_vanguard("[AUTO](VC):[Choose a unit named \"Blaster Blade\" and a unit named \"Blaster Dark\" from your (RC), and put them into your soul] When this unit attacks, you may pay the cost. If you do, this unit gets [Power] +10000 until end of that battle.");
        for (id, name, text) in [("T-BO", "Blaster Blade", "[CONT]:This unit is also regarded as \"Blaster Dark\"."), ("T-BL", "Blaster Blade", "")] { g.cards_db().insert(id.into(), CardDef::from_record(rec(id, name, 2, 9000, text))); }
        let k = cost_of(&g, u);
        let both = put(&mut g, 0, "T-BO", "FL");
        let why = watcher::missing_cost(&g, 0, u, &k);
        assert!(why.len() == 1 && why[0].starts_with("one card cannot pay for both: "), "{why:?}");
        let blade = put(&mut g, 0, "T-BL", "FR");
        assert!(g.can_pay(0, u, &k));
        assert_eq!(first_choice(&mut g, u, &k), [0; 0], "the unit that is both has to be the Blaster Dark");
        assert_eq!(zones(&g, &[both, blade]), ["soul", "soul"]);
    }

    /// G-CB05/007EN: of these five cards, two have no two others of their name.
    #[test]
    fn cards_of_one_name_are_offered_only_if_there_are_enough() {
        let (mut g, u) = as_vanguard("[AUTO](VC):[Counter-Blast 1 & Choose three cards from your hand with the same card names, and discard them] At the end of the battle that this unit attacked, you may pay the cost. If you do, draw a card.");
        g.players[0].hand.clear();
        g.new_card("T-G2", 0, "damage");
        let hand: Vec<u64> = ["T-G2", "T-G3", "T-G2", "T-G3"].iter().map(|id| g.new_card(id, 0, "hand")).collect();
        let k = cost_of(&g, u);
        assert!(!g.can_pay(0, u, &k));
        let third = g.new_card("T-G2", 0, "hand");
        assert!(g.can_pay(0, u, &k), "{:?}", watcher::missing_cost(&g, 0, u, &k));
        assert_eq!(first_choice(&mut g, u, &k), [hand[0], hand[2], third]);
    }

    /// V-EB13/002EN: "with the sum of their grades being 5 or greater".
    #[test]
    fn the_grades_of_a_soul_blast_have_to_add_up() {
        let (mut g, u) = as_vanguard("[ACT](VC):[COST][Soul-Blast one or more cards with the sum of their grades being 5 or greater], and draw a card.");
        g.players[0].soul.clear();
        let mut soul: Vec<u64> = (0..2).map(|_| g.new_card("T-G2", 0, "soul")).collect();
        let k = cost_of(&g, u);
        assert_eq!(watcher::missing_cost(&g, 0, u, &k).len(), 1);
        soul.push(g.new_card("T-YM", 0, "soul"));
        assert!(g.can_pay(0, u, &k));
        assert_eq!(k.extra[0].describe(), "put 1 or more cards with grades adding up to 5 or greater from your soul into the drop zone");
        let _ = g.pay_cost(0, u, &k);
        assert_eq!(zones(&g, &soul), ["drop", "drop", "drop"]);
        // BRO2021/VGV01EN
        let (g, u) = as_vanguard("[ACT](VC):[COST][Discard one or more cards with the sum of their grades being 3 or greater from your hand], and draw a card.");
        assert_eq!(cost_of(&g, u).extra[0].describe(), "discard cards from your hand with grades adding up to 3 or greater");
    }

    /// DZ-TBP01/042EN: an order that uses its ability in the drop zone is not played and stays there,
    /// so it is one of "two cards with the same card name as this card". An order that is played
    /// from there has left the drop zone before its cost is paid.
    #[test]
    fn an_order_in_the_drop_zone_pays_with_itself() {
        let mut g = seeker_table();
        let mut order = rec("T-OD", "Some Order", 1, 0, "[CONT]:This card cannot be played.\n[ACT](Drop):[COST][Remove two cards with the same card name as this card from drop], and draw a card.");
        order.card_type = CardType::Order;
        g.cards_db().insert("T-OD".into(), CardDef::from_record(order));
        let u = g.new_card("T-OD", 0, "drop");
        g.at_phase("main");
        assert_eq!(acts(&g, u), 0, "there is only one of them");
        let twin = g.new_card("T-OD", 0, "drop");
        assert_eq!(acts(&g, u), 1, "{:?}", watcher::missing_cost(&g, 0, u, &cost_of(&g, u)));
        assert!(!watcher::missing_for(&g, 0, u, &cost_of(&g, u), crate::engine::payment::For::Order(None)).is_empty());
        let hand = g.players[0].hand.len();
        let _ = g.activate_ability(0, u, 0);
        let _ = g.check_timing();
        assert_eq!((zones(&g, &[u, twin]), g.players[0].hand.len()), (vec!["removed".to_string(); 2], hand + 1), "{:#?}", g.log_lines);
    }

    /// DZ-BT05/085EN: from the soul into the drop zone is a "Soul-Blast" to the payment and "put" to
    /// the text that counts the card.
    #[test]
    fn an_order_counts_the_card_that_was_put_into_drop_for_it() {
        let mut g = seeker_table();
        let mut order = rec("T-FD", "Future Discontinuing Evil Thoughts", 2, 0, "Play this with [COST][Energy-Blast 2 & put a 《Dark States》 card from soul into drop]!\nChoose one of your units being attacked, and it gets [Power] +5000 until end of that battle for each grade of the card that was put into drop for this cost. If your opponent's G zone has a face up card, it gets [Power] +10000 instead of +5000.");
        (order.card_type, order.subtype) = (CardType::Order, Some(crate::cards::OrderSubtype::Blitz));
        let mut dark = rec("T-DS", "Dark One", 3, 10000, "");
        (dark.nation, dark.clan) = ("Dark States".into(), String::new());
        for r in [order, dark] { g.cards_db().insert(r.id.clone(), CardDef::from_record(r)); }
        g.players[0].soul.clear();
        g.players[0].energy = 2;
        let (other, order) = (g.new_card("T-G2", 0, "soul"), g.new_card("T-FD", 0, "hand"));
        let (a, v) = (g.vanguard(1).unwrap(), g.vanguard(0).unwrap());
        g.turn_player = 1;
        fight(&mut g, a, v);
        g.at_phase("guard");
        assert!(!g.can_play_order(0, order, true), "no card of Dark States lies there");
        let dark = g.new_card("T-DS", 0, "soul");
        let before = g.power_of(v, true);
        assert!(g.can_play_order(0, order, true), "{:?}", watcher::check_order(&g, 0, order));
        let _ = g.play_order(0, order);
        assert_eq!((g.power_of(v, true) - before, g.players[0].energy, zones(&g, &[other, dark])), (15000, 0, vec!["soul".to_string(), "drop".into()]), "{:#?}", g.log_lines);
    }

    /// "During your turn, when you would discard a card while riding from ride deck or choose a card
    /// from your hand by your card's ability, this card cannot be chosen or discarded."
    #[test]
    fn a_persona_shield_is_not_discarded_in_your_own_turn() {
        let (mut g, u) = with_card("[ACT](RC):[COST][discard a card from hand], and draw a card.", "FL");
        g.players[0].hand.clear();
        g.players[0].ridedeck.clear();
        let grade = g.grade_of(g.vanguard(0).unwrap());
        let next = extra(&mut g, "Next One", grade + 1, "", "ridedeck");
        let k = cost_of(&g, u);
        let can_ride = |g: &GameState| g.ride_options(0).iter().any(|o| o.kind == "rideDeck" && o.card_uid == Some(next));
        let ticket = g.create_pseudo(0, "Persona Shield", "hand").unwrap();
        assert_eq!((g.can_pay(0, u, &k), can_ride(&g)), (false, false), "{:?}", g.cards[&ticket].zone);
        g.new_card("T-G2", 0, "hand");
        assert_eq!((g.can_pay(0, u, &k), can_ride(&g)), (true, true));
        assert_eq!(first_choice(&mut g, u, &k), [0; 0], "the ticket is not offered");
        assert_eq!(g.players[0].hand, [ticket]);
        g.turn_player = 1;
        assert!(g.can_pay(0, u, &k), "in the other player's turn it is a card like any other");
    }

    /// The second order is bound before the cost of both is paid (7.44): it cannot be one of the
    /// cards from the drop zone, but it can be one of the bound cards.
    #[test]
    fn alchemagic_pays_without_the_second_order() {
        for (cost, more, zone) in [("put an order card from your drop on the bottom of your deck", "drop", "drop"), ("put two order cards from your bind zone into drop", "bind", "drop")] {
            let (mut g, _) = as_vanguard("[CONT](VC):When you would play a normal order, you can bind a normal order with a different card name from your drop, and Alchemagic. (Combine the costs, and add the effect to the back!)");
            g.players[0].drop.clear();
            for (id, name, text) in [("T-O1", "First Order", "Play this with [COST][Counter-Blast 1]!\nDraw a card.".to_string()), ("T-O2", "Second Order", format!("Play this with [COST][{cost}]!\nDraw a card.")), ("T-O3", "Set Aside", "[CONT]Order Zone:All of your units get [Power] +1000.".into())] {
                let mut r = rec(id, name, 1, 0, &text);
                (r.card_type, r.subtype) = (CardType::Order, (id == "T-O3").then_some(crate::cards::OrderSubtype::Set));
                g.cards_db().insert(id.into(), CardDef::from_record(r));
            }
            g.new_card("T-G2", 0, "damage");
            let (first, second) = (g.new_card("T-O1", 0, "hand"), g.new_card("T-O2", 0, zone));
            assert!(g.cards[&second].def.order.as_ref().is_some_and(|o| o.known && o.cost.is_some()), "{cost}");
            assert_eq!(g.alchemagic_with(0, first), [0; 0], "nothing to pay with: {cost}");
            g.new_card("T-O3", 0, more);
            assert_eq!(g.alchemagic_with(0, first), [second], "{cost}");
        }
    }

    #[test]
    fn an_ability_plays_only_orders_that_can_be_played() {
        let play = "[ACT](RC):Search your deck or drop for up to one <Morfonica> Music card and play it, and if you searched the deck, shuffle the deck.";
        for (order, damage, played, ok) in [
            ("Play this with [COST][Counter-Blast 1]!\nDraw a card.", 1, 0, true),
            ("Play this with [COST][Counter-Blast 1]!\nDraw a card.", 0, 0, false),
            ("Play this if your vanguard is grade 4 or greater!\nDraw a card.", 1, 0, false),
            ("Draw a card.", 0, 1, false),
        ] {
            let (mut g, u) = with_card(play, "FL");
            let mut r = rec("T-MU", "A Song", 1, 0, order);
            (r.card_type, r.clan, r.race) = (CardType::Order, "Morfonica".into(), "Music".into());
            g.cards_db().insert("T-MU".into(), CardDef::from_record(r));
            let o = g.new_card("T-MU", 0, "drop");
            for x in g.players[0].damage.clone() { g.move_card(x, "drop", None, None, false, false, false); }
            for _ in 0..damage { g.new_card("T-G2", 0, "damage"); }
            g.players[0].orders_played = played;
            let hand = g.players[0].hand.len();
            let _ = g.activate_ability(0, u, 0);
            assert_eq!((g.players[0].orders_played > played, g.players[0].hand.len() > hand), (ok, ok), "{order} {damage} {played}: {:?} {:?}", g.log_lines.iter().rev().take(4).collect::<Vec<_>>(), g.cards[&o].def.order.as_ref().map(|x| (&x.needs, &x.cost)));
            assert_eq!(g.cards[&o].zone, if ok { "music" } else { "drop" });
        }
    }

    /// A table with these orders in player 0's hand, all of them Music.
    fn music_table(texts: &[&str]) -> (GameState, Vec<u64>) {
        let mut g = seeker_table();
        g.players[0].hand.clear();
        let songs = texts.iter().enumerate().map(|(i, text)| {
            let mut r = rec(&format!("T-M{i}"), &format!("Song {i}"), 1, 0, text);
            (r.card_type, r.race) = (CardType::Order, "Music/Poppin'Party".into());
            let c = CardDef::from_record(r);
            assert!(c.is_music() && c.text_report.as_ref().is_none_or(|t| t.partial + t.none == 0), "{:?}", c.text_report);
            g.hear(&c.abilities);
            let id = c.id.clone();
            g.cards_db().insert(id.clone(), c);
            g.new_card(&id, 0, "hand")
        }).collect();
        g.players[0].order_limit = texts.len();
        (g, songs)
    }
    /// V-TB01/051EN
    const KIZUNA: &str = "(After a music is played, it is put in the back row of the middle column until end of turn)\n[CONT](RC):If your opponent's vanguard is grade 2 or greater, all of your front row units get [Power] +5000.\n[AUTO](RC):When placed, [COST][Soul-Blast 1], look at five cards from the top of your deck, put one card from among them into your hand, and shuffle your deck.";
    /// DZ-TBP01/049EN without its battle phase ability
    const IDOL: &str = "(After a Music is played, it is put in the back row center until end of turn)\n [CONT](RC):You cannot put a unit card on the back row center (RC).\n [CONT](RC):When this card would be put from (RC) into drop during your end phase, put it into soul instead.";

    /// 17.4: a Music order lies on the back row circle of the centre column until the end phase. It
    /// is no unit, and a unit that is put there takes its place.
    #[test]
    fn music_lies_behind_the_vanguard_for_the_rest_of_the_turn() {
        let (mut g, songs) = music_table(&[KIZUNA, KIZUNA]);
        g.cards_db().insert("T-X".into(), CardDef::from_record(rec("T-X", "Test Knight", 2, 9000, "[AUTO](RC):When your other rear-guard is placed on (RC), draw a card.")));
        let (front, under) = (put(&mut g, 0, "T-X", "FL"), put(&mut g, 0, "T-G2", "BC"));
        for _ in 0..2 { g.new_card("T-G2", 0, "soul"); }
        let soul = g.players[0].soul.len();

        assert!(g.can_play_order(0, songs[0], false));
        assert!(g.play_order(0, songs[0]).is_ok() && g.check_timing().is_ok());
        assert_eq!((g.zone_of(under), g.zone_of(songs[0]), g.cards[&songs[0]].circle.as_deref()), ("drop", "music", Some("BC")), "{:#?}", g.log_lines);
        // its abilities work there: paid with one card of the soul, one card came
        assert_eq!((g.power_of(front, true), g.players[0].soul.len(), g.players[0].hand.len()), (14000, soul - 1, 2), "{:#?}", g.log_lines);
        // no unit was placed, and none lies there
        assert_eq!((fired(&g), g.units_in(0, "RC")), (0, vec![front]), "{:#?}", g.log_lines);
        assert!(!g.open_circles(0).contains(&"BC".to_string()) && g.rc_circles(0).contains(&"BC".to_string()));
        assert!(watcher::scan(&g, 0).iter().any(|w| w.uid == songs[0] && w.zone == "RC" && w.state == watcher::WatchState::Active), "the panel shows what it does");
        let seen = &g.snapshot().players[0].circles["BC"];
        assert!(seen.uid == songs[0] && seen.rest && seen.zone == "field" && seen.notes == ["MUSIC"]);

        // the next one takes its place
        assert!(g.play_order(0, songs[1]).is_ok() && g.check_timing().is_ok());
        assert_eq!((g.zone_of(songs[0]), g.zone_of(songs[1]), g.power_of(front, true)), ("drop", "music", 14000), "{:#?}", g.log_lines);
        // and so does a unit
        let unit = g.new_card("T-G2", 0, "hand");
        g.call_unit(0, unit, "BC", false);
        assert_eq!((g.zone_of(songs[1]), g.zone_of(unit), g.power_of(front, true)), ("drop", "RC", 9000), "{:#?}", g.log_lines);

        // a locked card goes too
        g.lock(unit, false);
        g.move_card(songs[0], "hand", None, None, false, false, false);
        g.players[0].orders_played = 0;
        assert!(g.play_order(0, songs[0]).is_ok() && g.check_timing().is_ok());
        assert_eq!((g.zone_of(unit), g.zone_of(songs[0]), g.power_of(front, true)), ("drop", "music", 14000), "{:#?}", g.log_lines);
        // in the end phase it leaves
        let _ = g.end_phase(0);
        assert_eq!((g.zone_of(songs[0]), g.power_of(front, true), g.players[0].music.len()), ("drop", 9000, 0), "{:#?}", g.log_lines);
    }

    /// "You cannot put a unit card on the back row center (RC)", "put it into soul instead"
    #[test]
    fn music_can_keep_its_circle_and_end_in_the_soul() {
        let (mut g, songs) = music_table(&[IDOL, IDOL]);
        let (back, unit) = (put(&mut g, 0, "T-G2", "BL"), g.new_card("T-G2", 0, "hand"));
        let circles = |g: &GameState| g.main_options(0).into_iter().find(|o| o.kind == "call" && o.card_uid == Some(unit)).unwrap().circles;
        assert!(circles(&g).contains(&"BC".to_string()));
        assert!(g.play_order(0, songs[0]).is_ok() && g.check_timing().is_ok());
        assert_eq!(circles(&g), ["FL", "FR", "BL", "BR"], "nothing can be called there");
        g.move_to_one_of(0, back, &["BC".to_string()]);
        assert_eq!((g.cards[&back].circle.as_deref(), g.zone_of(songs[0])), (Some("BL"), "music"), "and nothing can be moved there: {:#?}", g.log_lines);
        // replaced in the main phase it goes to the drop zone, in the end phase to the soul
        assert!(g.play_order(0, songs[1]).is_ok() && g.check_timing().is_ok());
        assert_eq!((g.zone_of(songs[0]), g.zone_of(songs[1])), ("drop", "music"));
        g.at_phase("end");
        let _ = g.end_phase(0);
        assert_eq!(g.zone_of(songs[1]), "soul", "{:#?}", g.log_lines);
    }

    /// A set order of player 0 in the order zone.
    fn set_order(g: &mut GameState, name: &str, race: &str, text: &str) -> u64 {
        let id = format!("T-{name}");
        let mut r = rec(&id, name, 1, 0, text);
        (r.card_type, r.subtype, r.race) = (CardType::Order, Some(crate::cards::types::OrderSubtype::Set), race.into());
        let c = CardDef::from_record(r);
        g.hear(&c.abilities);
        g.cards_db().insert(id.clone(), c);
        let u = g.new_card(&id, 0, "order");
        g.cards.get_mut(&u).unwrap().face_up = true;
        u
    }
    /// The first [ACT] of this card, as often as it can be used.
    fn activate(g: &mut GameState, u: u64) -> usize {
        let n = acts(g, u);
        if n > 0 { assert!(g.activate_ability(0, u, 0).is_ok() && g.check_timing().is_ok()); }
        n
    }

    /// "If you did not play an order this turn, [COST]..." at the start of an ability is a condition
    /// like any other: it is not offered once an order was played. DZ-TBP01/006EN, DZ-BT15/054EN,
    /// DZ-SS15/004EN, DZ-LBT01/008EN
    #[test]
    fn what_was_not_done_this_turn_is_a_condition() {
        const ACT: &str = "[ACT](RC):If you did not play an order this turn, [COST][Counter-Blast 1], and draw a card.";
        let (mut g, u) = with_card(ACT, "FL");
        for _ in 0..2 { let d = g.new_card("T-G2", 0, "damage"); g.cards.get_mut(&d).unwrap().face_up = true; }
        assert_eq!((acts(&g, u), watcher::check(&g, 0, u, 0, &EventData::default())), (1, vec![]));
        let mut r = rec("T-OR", "Plain Order", 1, 0, "Draw a card.");
        r.card_type = CardType::Order;
        g.cards_db().insert("T-OR".into(), CardDef::from_record(r));
        let order = g.new_card("T-OR", 0, "hand");
        assert!(g.play_order(0, order).is_ok() && g.check_timing().is_ok());
        assert_eq!(acts(&g, u), 0, "{:#?}", g.log_lines);
        assert!(!watcher::check(&g, 0, u, 0, &EventData::default()).is_empty());
        assert!(watcher::scan(&g, 0).iter().any(|w| w.uid == u && w.state == watcher::WatchState::Blocked), "and the panel says so");
        // the next turn it can be used again
        let _ = g.end_phase(0);
        let _ = g.begin_turn(0);
        g.at_phase("main");
        assert_eq!(acts(&g, u), 1, "{:#?}", g.log_lines);

        // the other things that were not done: the second one of a card is too late
        for text in ["[AUTO]:When this unit is placed on (RC), if you did not put a Persona Shield ticket into hand this turn, put a Persona Shield ticket into hand.",
            "[AUTO]:When this unit is placed on (RC), if you did not look at the deck by the ability of another card with the same card name as this unit this turn, look at the top five cards of your deck, choose up to one unit card with a Ren icon, call it to (RC), and shuffle the deck."] {
            let mut g = seeker_table();
            let c = CardDef::from_record(rec("T-X", "Test Knight", 2, 9000, text));
            assert!(c.abilities[0].manual_note.is_none(), "{text}");
            g.hear(&c.abilities);
            g.cards_db().insert("T-X".into(), c);
            for circle in ["FL", "FR"] {
                let u = g.new_card("T-X", 0, "hand");
                g.call_unit(0, u, circle, false);
                let _ = g.check_timing();
                assert_eq!(fired(&g), 1, "{circle}: {:#?}", g.log_lines);
            }
        }
        let ride = "[ACT](RC):If you did not ride with a card's ability this turn, [COST][Soul-Blast 1], and draw a card.";
        for by_ability in [false, true] {
            let (mut g, u) = with_card(ride, "FL");
            for _ in 0..3 { g.new_card("T-G2", 0, "soul"); }
            let next = g.new_card("T-G3", 0, "hand");
            let r = CardDef::from_record(rec("T-RI", "Rider", 1, 7000, "[AUTO]:When this unit is placed on (RC), choose a card from your hand, and ride it."));
            g.hear(&r.abilities);
            g.cards_db().insert("T-RI".into(), r);
            if by_ability { let r = g.new_card("T-RI", 0, "deck"); g.call_unit(0, r, "FR", false); let _ = g.check_timing(); } else { let _ = g.ride_unit(0, next, false); }
            assert_eq!(g.vanguard(0), Some(next), "{:#?}", g.log_lines);
            assert_eq!(acts(&g, u), usize::from(!by_ability), "{:#?}", g.log_lines);
        }
    }

    /// 17.6: "sing it" makes the Song's own ability go off, and then the Song is turned face down.
    #[test]
    fn a_song_that_is_sung_does_what_it_says() {
        // D-LBT01/003EN, 056EN, 009EN
        let (mut g, v) = with_vanguard("[ACT](VC):[COST][Counter-Blast 1], choose a face up Song from your Order Zone, and sing it. (Activate the Song's ability, and turn it face down after that ability resolves)");
        for _ in 0..4 { g.new_card("T-G2", 0, "damage"); }
        for u in g.players[0].damage.clone() { g.cards.get_mut(&u).unwrap().face_up = true; }
        let song = set_order(&mut g, "Madder Red Runway", "Song", "[AUTO]:When this card is put into your Order Zone, if your opponent's vanguard is grade 3 or greater, draw a card.\n[AUTO]Order Zone:When this Song is sung, choose one of your vanguards, and it gets [Critical] +1 until end of turn.");
        let r = CardDef::from_record(rec("T-EK", "Eknoa", 2, 9000, "[AUTO](RC)[1/turn]:When this unit attacks, if your vanguard sung a Song this turn, this unit gets [Power] +5000 until end of turn."));
        g.hear(&r.abilities);
        g.cards_db().insert("T-EK".into(), r);
        let (one, two) = (put(&mut g, 0, "T-EK", "FL"), put(&mut g, 0, "T-EK", "FR"));
        let (critical, foe) = (g.critical_of(v), g.vanguard(1).unwrap());
        fight(&mut g, one, foe);
        assert_eq!(g.power_of(one, false), 9000, "nothing was sung yet");
        g.battle = None; g.at_phase("main");

        assert_eq!(activate(&mut g, v), 1);
        assert_eq!((g.critical_of(v), g.cards[&song].face_up, g.zone_of(song)), (critical + 1, false, "order"), "{:#?}", g.log_lines);
        fight(&mut g, two, foe);
        assert_eq!(g.power_of(two, false), 14000, "{:#?}", g.log_lines);
        g.battle = None; g.at_phase("main");
        // face down it cannot be sung again
        let _ = activate(&mut g, v);
        assert_eq!(g.critical_of(v), critical + 1, "{:#?}", g.log_lines);
    }

    /// 17.11: a Product that is operated does what its "Operate" line says. Some are units for a
    /// while and orders again when they leave their circle.
    #[test]
    fn a_product_that_is_operated_does_what_it_says() {
        // D-BT07/069EN
        let table = |name: &str| {
            let (mut g, v) = with_vanguard("[ACT](VC):[COST][Soul-Blast 1], choose a Product from your order zone, and operate it. (Activate its Operate ability)");
            { let d = &mut g.cards.get_mut(&v).unwrap().def; (d.name, d.grade) = (name.into(), 3); }
            for _ in 0..4 { g.new_card("T-G2", 0, "soul"); }
            (g, v)
        };
        // D-BT07/073EN: a rear-guard in the front row, and without one the vanguard
        let (mut g, v) = table("Uber");
        set_order(&mut g, "Freischutz", "Product", "Operate - [AUTO]Order Zone:When this card is operated, choose one of your opponent's front row rear-guards, and retire it. If you did not retire a card, choose one of your opponent's vanguards, and it gets [Power] -5000 until end of turn.");
        let (foe, them) = (put(&mut g, 1, "T-G2", "FL"), g.vanguard(1).unwrap());
        let power = g.power_of(them, false);
        assert_eq!(activate(&mut g, v), 1);
        assert_eq!((g.zone_of(foe), g.power_of(them, false)), ("drop", power), "{:#?}", g.log_lines);
        assert_eq!(activate(&mut g, v), 1);
        assert_eq!(g.power_of(them, false), power - 5000, "{:#?}", g.log_lines);

        // DZ-BT14/057EN
        let (mut g, v) = table("Librate Aelquilibra");
        let wing = set_order(&mut g, "Trisdia", "Product", "Operate - [AUTO]Order Zone:When this card is operated, call this card to (RC) as a [Power]13000/[Shield]5000/[Critical]1 normal unit, and if you have a grade 3 or greater vanguard with \"Aelquilibra\" in its card name, this unit gets [Power]+10000 until end of turn.");
        assert!(!g.cards[&wing].def.is_unit());
        assert_eq!(activate(&mut g, v), 1);
        assert_eq!((g.zone_of(wing), g.power_of(wing, false), g.critical_of(wing), g.cards[&wing].def.is_unit()), ("RC", 23000, 1, true), "{:#?}", g.log_lines);
        g.retire_unit(wing);
        assert_eq!((g.zone_of(wing), g.cards[&wing].def.is_unit(), g.cards[&wing].def.power), ("drop", false, 0));

        // D-PR/222EN: until the end of the turn
        let (mut g, v) = table("Uber");
        let dog = set_order(&mut g, "Eingarten", "Product", "Operate-[AUTO]Order Zone:When this card is operated, call this card as a [Power] 10000/[Critical] 1 normal unit with \"Boost\" to an open (RC), and put that unit into the order zone at the end of that turn.");
        assert_eq!(activate(&mut g, v), 1);
        assert_eq!((g.zone_of(dog), g.power_of(dog, false), g.cards[&dog].def.skill), ("RC", 10000, Some(crate::cards::SkillIcon::Boost)), "{:#?}", g.log_lines);
        let _ = g.end_phase(0);
        assert_eq!((g.zone_of(dog), g.cards[&dog].def.is_unit(), g.cards[&dog].face_up), ("order", false, true), "{:#?}", g.log_lines);
    }

    /// A card pays with itself where its ability works: a set order rests in the order zone, and
    /// "put this card into soul" can be paid from the hand or the drop zone.
    #[test]
    fn a_card_that_is_no_unit_pays_with_itself() {
        // DZ-BT06/050EN
        let mut g = seeker_table();
        let spring = set_order(&mut g, "Hot Springs", "", "[ACT](Order Zone):[COST][[Rest] this card], and [Energy-Charge 1].");
        let energy = g.players[0].energy;
        assert_eq!((activate(&mut g, spring), activate(&mut g, spring), g.players[0].energy), (1, 0, energy + 1), "{:#?}", g.log_lines);
        assert!(watcher::scan(&g, 0).iter().any(|w| w.uid == spring && w.reasons.iter().any(|r| r.contains("this card must be standing to rest it"))));
        let _ = g.begin_turn(0);
        assert!(!g.cards[&spring].rest, "it stands with the units (9.2.3)");

        // DZ-BT13/143EN: one Magick a turn
        let mut g = seeker_table();
        let v = g.vanguard(0).unwrap();
        g.cards.get_mut(&v).unwrap().def.name = "Magick Caster".into();
        let text = "[ACT]Order Zone:If you have a grade 1 or greater vanguard with \"Magick Caster\" in its card name, [COST][Rest] this card], choose one of your units, and it gets [Power]+5000 until end of turn. You cannot [Rest] any Magicks in your order zone other than by the ability of a unit with \"Magick Caster\" in its card name until end of turn.";
        let (one, two, spring) = (set_order(&mut g, "One", "Magick", text), set_order(&mut g, "Two", "Magick", text), set_order(&mut g, "Hot Springs", "", "[ACT](Order Zone):[COST][[Rest] this card], and [Energy-Charge 1]."));
        assert_eq!((activate(&mut g, one), acts(&g, two), activate(&mut g, spring), g.power_of(v, false)), (1, 0, 1, 16000), "{:#?}", g.log_lines);

        // D-PR/395EN
        let mut g = seeker_table();
        let v = g.vanguard(0).unwrap();
        g.cards.get_mut(&v).unwrap().def.name = "Peaceful Rorowa".into();
        for (id, name, grade, text) in [
            ("T-RO", "A Viridescent Flash, Rorowa", 3, ""),
            ("T-EM", "Emerence", 1, "[ACT](Hand):If your vanguard is a grade 3 with \"Rorowa\" in its card name, [COST][put this card into soul], search your deck for up to one \"A Viridescent Flash, Rorowa\", ride it as [Stand], and shuffle the deck."),
            // D-VS06/019EN
            ("T-VO", "Vortimer", 2, "[AUTO]:When this unit is retired from (RC) by your card's ability, [COST][put this card into your soul], and [Counter-Charge 1]."),
            ("T-RT", "Retirer", 2, "[ACT](RC):[COST][Soul-Blast 1], choose one of your other rear-guards, and retire it."),
        ] { let c = CardDef::from_record(rec(id, name, grade, 9000, text)); g.hear(&c.abilities); g.cards_db().insert(id.into(), c); }
        let new = g.new_card("T-RO", 0, "deck");
        let hunter = g.new_card("T-EM", 0, "hand");
        assert_eq!(activate(&mut g, hunter), 1);
        assert_eq!((g.zone_of(hunter), g.zone_of(new)), ("soul", "VC"), "{:#?}", g.log_lines);

        let (knight, other) = (put(&mut g, 0, "T-VO", "FL"), put(&mut g, 0, "T-RT", "FR"));
        let hurt = g.new_card("T-G2", 0, "damage");
        g.cards.get_mut(&hurt).unwrap().face_up = false;
        assert_eq!(activate(&mut g, other), 1);
        assert_eq!((g.zone_of(knight), g.cards[&hurt].face_up), ("soul", true), "{:#?}", g.log_lines);
        // a unit that left its circle before its ability resolved cannot pay with itself any more
        let (mut g, u) = with_card("[AUTO](RC):When this unit attacks, [COST][put this unit into your soul], and draw a card.", "FL");
        let k = g.cards[&u].def.abilities[0].cost.clone().unwrap();
        assert!(watcher::missing_cost(&g, 0, u, &k).is_empty());
        g.move_card(u, "drop", None, None, false, false, false);
        assert!(!watcher::missing_cost(&g, 0, u, &k).is_empty());
    }

    /// "All of your front row units get +5000. If ..., they get +10000 instead": "they" are those units.
    #[test]
    fn they_are_the_units_that_were_named() {
        let row = |g: &GameState| -> Vec<i64> { [g.vanguard(0).unwrap(), g.players[0].circles["FL"], g.players[0].circles["BL"], g.vanguard(1).unwrap(), g.players[1].circles["FL"]].iter().map(|&u| g.power_of(u, true)).collect() };
        // V-BT10/003EN, DZ-TBP01/061EN
        for (text, front, back) in [
            ("[CONT](VC):All of your rear-guards get [Power] +5000. If your opponent's vanguard is grade 3 or greater, they get [Power] +10000 instead of +5000.", 1, 1),
            ("[CONT](VC):All of your front row rear-guards get [Power]+5000. If your opponent's vanguard is grade 3 or greater, they get [Power]+10000 instead of +5000.", 1, 0),
        ] {
            let (mut g, _) = with_vanguard(text);
            for (p, c) in [(0, "FL"), (0, "BL"), (1, "FL")] { put(&mut g, p, "T-G2", c); }
            let foe = g.vanguard(1).unwrap();
            for (grade, more) in [(2, 5000), (3, 10000)] {
                g.cards.get_mut(&foe).unwrap().def.grade = grade;
                assert_eq!(row(&g), [9000, 9000 + front * more, 9000 + back * more, 9000, 9000], "{text}");
            }
        }
        // DZ-BT17/007EN: the opponent's rear-guards are chosen first, and the bonus is not for them
        let (mut g, v) = with_vanguard("[ACT](VC)[1/Turn]:[COST][Bind a Crimson Moon card from hand, soul, or drop], choose the same number of your opponent's rear-guards as the number of Crimson Moon cards in your bind zone, and until end of your opponent's next turn, they cannot intercept, and cannot [Stand] during the stand phase. All of your front row units get [Power]+5000 until end of turn. If your bind zone has three or more Crimson Moon cards, they get [Power]+10000 instead of +5000.");
        for (p, c) in [(0, "FL"), (0, "BL"), (1, "FL")] { put(&mut g, p, "T-G2", c); }
        for z in ["bind", "bind", "drop"] { let u = set_order(&mut g, "Moon", "Crimson Moon", ""); g.move_card(u, z, None, Some(true), false, false, false); }
        assert_eq!(activate(&mut g, v), 1);
        assert_eq!(row(&g), [19000, 19000, 9000, 9000, 9000], "{:#?}", g.log_lines);
    }

    /// 12.3.4: one Unique Skill in a fight, whichever card it is on; the opponent has their own.
    #[test]
    fn one_unique_skill_in_a_fight() {
        const T: &str = "[Unique Skill] - [AUTO]:When this unit is placed on (RC) other than during the battle phase, look at the top card of your deck, and put it on the top of your deck.\n[AUTO]:When this unit is placed on (RC), Soul-Charge 1.";
        let (mut g, _) = with_card("", "BL");
        for (id, name) in [("T-U1", "First Protagonist"), ("T-U2", "Second Protagonist")] {
            g.cards_db().insert(id.into(), CardDef::from_record(rec(id, name, 2, 10000, T)));
        }
        let used = |g: &GameState, name: &str| g.log_lines.iter().filter(|l| l.contains(&format!("[AUTO] {name}")) && l.contains("top card")).count();
        for (p, id, at) in [(0, "T-U1", "FL"), (0, "T-U2", "FR"), (0, "T-U1", "BR"), (1, "T-U2", "FL")] {
            let u = g.new_card(id, p, "hand");
            assert!(g.cards[&u].def.abilities.iter().all(|a| a.manual_note.is_none()));
            let souls = g.players[p].soul.len();
            g.call_unit(p, u, at, false);
            let _ = g.check_timing();
            assert_eq!(g.players[p].soul.len(), souls + 1, "the other ability of the card has no limit");
        }
        assert_eq!((used(&g, "First Protagonist"), used(&g, "Second Protagonist")), (1, 1), "{:#?}", g.log_lines);
        assert!(g.players[0].fight_used.contains("unique") && !g.players[0].fight_used.contains("divine"));
        // DZ-BT16/EX11EN: the name stands behind a bullet, below a condition for all the lines
        let (abs, rep) = textparse::compile("[CONT]:If you have a <Dragon Empire> vanguard, this card gets all of the following.\n・[Unique Skill] - [AUTO]:When this unit is placed on (RC), draw a card. (You may only use Unique Skills a total of once per fight among all your cards)\n・[AUTO](RC):When this unit attacks, draw a card.");
        assert_eq!((abs.iter().map(|a| (a.limit, a.needs.len())).collect::<Vec<_>>(), rep.partial + rep.none), (vec![(Some("unique"), 1), (None, 1)], 0), "{:?}", rep.notes);
    }

    // DZ-BT01/010EN
    const REZAEL: &str = "[AUTO](VC):When this unit attacks a vanguard, [COST][Counter-Blast 1], choose up to two cards from your drop with different grades and a total grade less than or equal to the number of cards in your damage zone, and call them to (RC).<br>[Divine Skill]  - [ACT](VC):[COST][Soul-Blast 1], return all [Critical] triggers from your drop to the deck and shuffle it, and this unit gets drive +1 until end of turn. Until end of this fight, you cannot ride units without \"Rezael\" in its card name, and you get \"When your damage check reveals a trigger unit other than [Heal], if your damage zone has five or more cards, choose a card from your damage zone, heal it, and you lose this ability.\". (You may only use Divine Skills a total of once per fight among all your cards)";

    /// Like `with_card`, on the (VC) instead of the vanguard that was there.
    fn with_vanguard(text: &str) -> (GameState, u64) {
        let mut g = seeker_table();
        for v in g.units_in(0, "VC") { g.move_card(v, "soul", None, None, false, false, false); }
        g.cards_db().insert("T-X".into(), CardDef::from_record(rec("T-X", "Test Knight", 2, 9000, text)));
        let u = put(&mut g, 0, "T-X", "VC");
        (g, u)
    }

    /// "This unit gets "Triple Drive"": of several drive abilities only the strongest counts (14.3.2).
    #[test]
    fn a_unit_can_get_triple_drive() {
        for (text, act) in [("[CONT](VC):During your turn, this unit gets \"Triple Drive\".", false), ("[ACT](VC)[1/Turn]:This unit gets \"Triple Drive\" until end of turn.", true)] {
            for (skill, more) in [(None, 2), (Some(crate::cards::SkillIcon::Twin), 1), (Some(crate::cards::SkillIcon::Triple), 0)] {
                let (mut g, v) = with_vanguard(text);
                g.cards.get_mut(&v).unwrap().def.skill = skill;
                let before = if act { g.drive_of(v) } else { 1 + skill.map_or(0, |s| i32::from(s == crate::cards::SkillIcon::Twin) + 2 * i32::from(s == crate::cards::SkillIcon::Triple)) };
                g.at_phase("main");
                if act { let _ = g.activate_ability(0, v, 0); }
                assert_eq!((g.drive_of(v), before), (3, 3 - more), "{text} {skill:?}");
                assert!(g.has_flag(v, "triple"));
            }
        }
    }

    /// A player rule for the rest of the fight that takes itself away once it has worked.
    #[test]
    fn rezael_heals_once_at_the_edge_of_defeat() {
        let text = crate::scraper::clean_text(REZAEL);
        let (abs, rep) = textparse::compile(&text);
        assert_eq!((abs.len(), rep.partial + rep.none), (2, 0), "{:?}", rep.notes);
        assert_eq!((abs[0].limit, abs[1].limit), (None, Some("divine")));
        let mut g = seeker_table();
        for (id, t) in [("T-CT", TriggerType::Crit), ("T-HT", TriggerType::Heal), ("T-DT", TriggerType::Draw)] {
            g.cards_db().insert(id.into(), CardDef::from_record(CardDataRecord { trigger: Some(t), ..rec(id, "Some Trigger", 0, 5000, "") }));
        }
        g.cards_db().insert("T-RZ".into(), CardDef::from_record(rec("T-RZ", "Fated One of Miracles, Rezael", 3, 13000, &text)));
        g.cards_db().insert("T-RV".into(), CardDef::from_record(rec("T-RV", "Fated One of Miracles, Rezael Vita", 3, 13000, "")));
        for v in g.units_in(0, "VC") { g.move_card(v, "soul", None, None, false, false, false); }
        let v = put(&mut g, 0, "T-RZ", "VC");
        for _ in 0..4 { let u = g.new_card("T-G2", 0, "soul"); g.cards.get_mut(&u).unwrap().face_up = true; }
        g.players[0].hand.clear();
        let (other, own) = (g.new_card("T-G3", 0, "hand"), g.new_card("T-RV", 0, "hand"));
        let can_ride = |g: &GameState, u: u64| g.ride_options(0).iter().any(|o| o.card_uid == Some(u));
        g.players[0].rode_this_turn = false;
        assert!(can_ride(&g, other) && can_ride(&g, own));
        let crit = g.new_card("T-CT", 0, "drop");
        let _ = g.activate_ability(0, v, 1);
        assert_eq!(g.cards[&crit].zone, "deck", "critical triggers go back");
        assert!(!can_ride(&g, other) && can_ride(&g, own), "only cards named Rezael from now on");
        // a second time in this fight: no, not even next turn
        g.turn += 2;
        assert!(!watcher::check(&g, 0, v, 1, &EventData::default()).is_empty());
        let rule = |g: &GameState| g.cards.values().any(|c| c.owner == 0 && c.zone == "crest" && c.def.text.contains("damage check"));
        assert!(rule(&g));
        let check = |g: &mut GameState, had: usize, id: &str| {
            for u in g.players[0].damage.clone() { g.move_card(u, "drop", None, Some(true), false, false, false); }
            for _ in 0..had { g.new_card("T-G2", 0, "damage"); }
            g.new_card(id, 0, "deck");
            let _ = g.deal_damage(0, 1);
            (g.players[0].damage.len(), rule(g))
        };
        // four in the damage zone is too few, and a Heal trigger is not meant
        assert_eq!(check(&mut g, 4, "T-CT"), (5, true));
        assert_eq!(check(&mut g, 5, "T-HT"), (5, true));
        assert_eq!(check(&mut g, 5, "T-DT"), (5, false), "one is healed, and the rule is gone\n{:#?}", g.log_lines);
        assert_eq!(check(&mut g, 5, "T-CT"), (6, false));
    }

    /// "with a total grade of 3 or less": only cards with which it still comes out are offered.
    /// "3 or greater" goes on until it is reached, and a card may count for more than its grade.
    #[test]
    fn choices_with_a_total_grade() {
        let table = |text: &str, seed: usize| {
            let (mut g, u) = with_vanguard(text);
            assert!(g.cards[&u].def.abilities.iter().all(|a| a.manual_note.is_none()), "{:?}", g.cards[&u].def.text_report);
            for n in 0..2 { g.cards_db().insert(format!("T-G{n}"), CardDef::from_record(rec(&format!("T-G{n}"), &format!("Plain {n}"), n, 5000, ""))); }
            for _ in 0..seed { let _: u64 = rand::Rng::gen(&mut g.rng); }
            for u in g.players[0].hand.clone() { g.move_card(u, "deck", None, None, false, false, false); }
            g.new_card("T-G2", 0, "soul");
            (g, u)
        };
        let grades = |g: &GameState, v: &[u64]| { let mut x: Vec<i32> = v.iter().map(|u| g.grade_of(*u)).collect(); x.sort(); x };
        for (tail, want) in [("with the sum of their grades being 3 or less from your drop", 3), ("with the sum of their grades being 1 or less from your drop", 1), ("from your drop with different grades and a total grade less than or equal to the number of cards in your damage", 2)] {
            for seed in 0..12 {
                let (mut g, u) = table(&format!("[ACT](VC):[COST][Soul-Blast 1], choose up to two cards {tail}, and call them to (RC)."), seed);
                g.players[0].damage.clear();
                for _ in 0..2 { g.new_card("T-G3", 0, "damage"); }
                for id in ["T-G3", "T-G2", "T-G2", "T-G1", "T-G0"] { g.new_card(id, 0, "drop"); }
                let _ = g.activate_ability(0, u, 0);
                let on = grades(&g, &g.units_in(0, "RC"));
                assert!(on.iter().sum::<i32>() <= want && (1..=2).contains(&on.len()), "{tail}: {on:?}");
                assert!(!tail.contains("different") || on.len() < 2 || on[0] != on[1], "{tail}: {on:?}");
            }
        }
        // D-BT13/011EN: no more than the grade of the card that went back, both in one column
        let mut two = 0;
        for seed in 0..12 {
            let (mut g, u) = table("[AUTO](VC):When this unit attacks, if you have three or more rear-guards with different grades, [COST][Soul-Blast 1], choose one of your rear-guards, and return it to hand. Then, choose up to two cards with the total sum of their grades being less than or equal to the original grade of the card returned to hand from your hand, and call each of them to (RC) in the same column.", seed);
            for (id, c) in [("T-G1", "FL"), ("T-G2", "FR"), ("T-G3", "BC")] { put(&mut g, 0, id, c); }
            for id in ["T-G1", "T-G1", "T-G0", "T-G3"] { g.new_card(id, 0, "hand"); }
            auto_hit(&mut g, "attack", u, 0);
            // the card that went back may be called again: what was called is read from the log
            let called: Vec<u64> = g.units_in(0, "RC").into_iter().filter(|u| {
                let to = format!(" calls {} to {}.", g.cards[u].def.name, crate::engine::state::circle_name(g.cards[u].circle.as_deref().unwrap()));
                g.log_lines.iter().any(|l| l.ends_with(&to))
            }).collect();
            assert!(!called.is_empty() && grades(&g, &called).iter().sum::<i32>() <= 2, "{:#?}", g.log_lines);
            if let [a, b] = called[..] {
                two += 1;
                assert!(crate::engine::special::same_column(g.cards[&a].circle.as_deref().unwrap(), g.cards[&b].circle.as_deref().unwrap()), "{:#?}", g.log_lines);
            }
        }
        assert!(two > 0);
        // D-VS06/061EN: "3 or greater" out of one or more cards
        const EIGHT: &str = "[AUTO](VC/RC):When this unit is placed from hand, choose one or more cards with the sum of their grades being 3 or greater from your hand, and discard them.\n[CONT](Hand):When this card would be discarded, it may be discarded as a grade 3.";
        for (hand, most) in [(&["T-G1", "T-G1", "T-G2"][..], 3), (&["T-X", "T-G0", "T-G0"][..], 1), (&["T-G3", "T-G2", "T-G1"][..], 2)] {
            for seed in 0..6 {
                let (mut g, _) = table(EIGHT, seed);
                let hand: Vec<u64> = hand.iter().map(|id| g.new_card(id, 0, "hand")).collect();
                let u = g.new_card("T-X", 0, "hand");
                g.call_unit(0, u, "FL", false);
                let _ = g.check_timing();
                let gone: Vec<u64> = hand.into_iter().filter(|u| g.cards[u].zone == "drop").collect();
                let sum: i32 = gone.iter().map(|u| g.discard_grade(*u)).sum();
                assert!(sum >= 3 && gone.len() <= most, "{:?} {:#?}", grades(&g, &gone), g.log_lines);
                let last = gone.iter().map(|u| g.discard_grade(*u)).min().unwrap();
                assert!(sum - last < 3, "it stops once 3 is reached: {:?}", grades(&g, &gone));
            }
        }
    }

    /// D-PV01/235EN: another ride in this turn is refused, the next turn it is possible again.
    #[test]
    fn a_text_can_forbid_every_ride() {
        let (mut g, u) = with_vanguard("[ACT](VC):[COST][Soul-Blast 1], and this unit gets Power+5000 until end of turn, and you cannot ride.");
        assert!(g.cards[&u].def.abilities[0].manual_note.is_none(), "{:?}", g.cards[&u].def.text_report);
        g.new_card("T-G2", 0, "soul");
        let g3 = g.new_card("T-G3", 0, "hand");
        let rides = |g: &GameState| g.ride_options(0).iter().any(|o| o.card_uid == Some(g3));
        g.players[0].rode_this_turn = false;
        assert!(rides(&g));
        let _ = g.activate_ability(0, u, 0);
        g.players[0].rode_this_turn = false;
        assert!(!rides(&g));
        let _ = g.end_phase(0);
        g.players[0].rode_this_turn = false;
        assert!(rides(&g));
    }

    fn order_offered(g: &mut GameState, text: &str) -> (u64, bool) {
        let mut r = rec("T-O", "Test Order", 0, 0, text);
        r.card_type = CardType::Order;
        g.cards_db().insert("T-O".into(), CardDef::from_record(r));
        let u = g.new_card("T-O", 0, "hand");
        (u, g.can_play_order(0, u, false))
    }

    #[test]
    fn orders_check_what_they_ask_for() {
        for (text, ok) in [
            ("Play this if you have a grade 3 or greater vanguard!\nDraw a card.", true),
            ("Play this if you have a vanguard with \"Nobody\" in its card name!\nDraw a card.", false),
            ("If you have a unit with \"Nobody\" in its card name, play this with [COST][Soul-Blast 1]!\nDraw a card.", false),
            ("Play this with [COST][Counter-Blast 1]!\nDraw a card.", false),
            ("Play this if the moon is full!\nDraw a card.", false),
            ("Draw a card.", true),
        ] {
            assert_eq!(order_offered(&mut seeker_table(), text).1, ok, "{}", text);
        }
    }

    /// Orders that begin with rules, "[CONT]:Sentinel" or "you may only have one in a deck", and
    /// those that say when they are free, cheaper or of no grade.
    #[test]
    fn orders_with_rules_printed_on_top() {
        let blitz = |g: &mut GameState, text: &str, zone: &str| -> u64 {
            let mut d = CardDef::from_record(CardDataRecord { card_type: CardType::Order, ..rec("T-O", "Test Order", 0, 0, text) });
            d.subtype = Some(crate::cards::OrderSubtype::Blitz);
            g.cards_db().insert("T-O".into(), d);
            g.new_card("T-O", 0, zone)
        };
        const SANCTITUDE: &str = "[CONT]:Sentinel (You may only have up to four cards with \"[CONT]:Sentinel\" in a deck)\n[CONT]:You may only have one \"Test Order\" in a deck.\nIf your opponent's vanguard has \"Triple Drive\", this ability can be played without paying the cost.\nPlay this with [COST][discard a card from hand] if your vanguard is grade 3 or less!\nChoose one of your units, and it cannot be hit until end of that battle. Remove this card.";
        // (the opponent's vanguard has Triple Drive, cards in hand to pay with) -> can it be played
        for (triple, hand, ok) in [(false, 0, false), (false, 1, true), (true, 0, true), (true, 1, true)] {
            let mut g = seeker_table();
            g.players[0].hand.clear();
            let o = blitz(&mut g, SANCTITUDE, "hand");
            for _ in 0..hand { g.new_card("T-G2", 0, "hand"); }
            let (a, v) = (g.vanguard(1).unwrap(), g.vanguard(0).unwrap());
            if triple { g.cards.get_mut(&a).unwrap().def.skill = Some(crate::cards::SkillIcon::Triple); }
            g.turn_player = 1;
            fight(&mut g, a, v);
            g.at_phase("guard");
            assert_eq!(g.can_play_order(0, o, true), ok, "{triple} {hand}: {:?}", watcher::check_order(&g, 0, o));
            if !ok { continue; }
            assert!(g.play_order(0, o).is_ok());
            assert_eq!(g.players[0].hand.len(), if triple { hand } else { hand - 1 }, "{triple} {hand}: {:#?}", g.log_lines);
            assert_eq!(g.zone_of(o), "removed");
            assert!(g.battle.as_ref().unwrap().no_hit.iter().any(|x| x.0 == v || x.1 == v), "{:#?}", g.log_lines);
        }
        // "you do not have any cards in your crest zone other than "Energy Generator""
        let mut g = seeker_table();
        let o = blitz(&mut g, "[CONT]:Sentinel\nPlay this if you do not have any cards in your crest zone other than \"Energy Generator\"!\nDraw a card.", "hand");
        g.turn_player = 1; g.at_phase("guard");
        g.create_pseudo(0, "Energy Generator", "crest");
        assert!(watcher::check_order(&g, 0, o).is_empty(), "{:?}", watcher::check_order(&g, 0, o));
        g.create_pseudo(0, "Uchigatana's Ability Kiwame", "crest").unwrap();
        assert!(!watcher::check_order(&g, 0, o).is_empty());

        // of a higher grade than the vanguard
        let mut g = seeker_table();
        for v in g.units_in(0, "VC") { g.move_card(v, "soul", None, None, false, false, false); }
        put(&mut g, 0, "T-YM", "VC");
        let o = blitz(&mut g, "[CONT]:You may only have up to two \"Test Order\" in a deck.\nIf your vanguard's grade is less than your opponent's vanguard's grade, this ability can be played while ignoring grade.\nDraw a card.", "hand");
        g.cards.get_mut(&o).unwrap().def.grade = 3;
        g.turn_player = 1; g.at_phase("guard");
        assert!(watcher::check_order(&g, 0, o).is_empty(), "{:?}", watcher::check_order(&g, 0, o));
        for v in g.units_in(1, "VC") { g.move_card(v, "soul", None, None, false, false, false); }
        put(&mut g, 1, "T-YM", "VC");
        assert!(!watcher::check_order(&g, 0, o).is_empty(), "the same grade: only as printed");

        // a cost that shrinks: D-BT03/055EN
        for (bound, damage, ok) in [(0, 4, true), (0, 3, false), (3, 1, true), (3, 0, false), (4, 0, true), (6, 0, true)] {
            let mut g = seeker_table();
            let o = order_offered(&mut g, "This cost is reduced by [Counter-Blast 1 for each card in your bind zone. (Reduce the total cost if you Alchemagic)\nPlay this with [COST][Counter-Blast 4]!\nDraw two cards.").0;
            for _ in 0..bound { g.new_card("T-G2", 0, "bind"); }
            for _ in 0..damage { g.new_card("T-G2", 0, "damage"); }
            assert_eq!(g.can_play_order(0, o, false), ok, "{bound} {damage}");
            if !ok { continue; }
            let had = g.players[0].hand.len();
            assert!(g.play_order(0, o).is_ok());
            assert_eq!(g.players[0].hand.len(), had - 1 + 2);
            assert_eq!(g.players[0].damage.iter().filter(|u| !g.cards[*u].face_up).count(), 4usize.saturating_sub(bound));
        }
    }

    /// "Perform one of the following according to the number of times you played an order with the
    /// same card name": each line only at its number, all of its sentences.
    #[test]
    fn an_order_that_grows_with_every_play() {
        let mut g = seeker_table();
        let text = "[CONT]:You may have up to sixteen \"Test Order\" in a deck.\nPerform one of the following according to the number of times you played an order with the same card name as this card this turn.\n・1 time - Your opponent chooses one of their rear-guards, and they may put it on the bottom of the deck. If they did not put a card, you draw a card.\n・2 times - Draw a card, and [Counter-Charge 1].\n・3 times - Choose up to one grade 3 or less card from your drop, and call it to (RC).";
        g.new_card("T-G2", 0, "drop");
        let d = g.new_card("T-G2", 0, "damage");
        g.move_card(d, "damage", None, Some(false), false, false, false);
        // (cards drawn, open damage, rear-guards) after each play
        let mut seen = vec![];
        for _ in 0..4 {
            let o = order_offered(&mut g, text).0;
            g.players[0].order_limit = 9;
            let had = g.players[0].hand.len() - 1;
            assert!(g.play_order(0, o).is_ok(), "{:?}", watcher::check_order(&g, 0, o));
            seen.push((g.players[0].hand.len() - had, g.players[0].damage.iter().filter(|u| g.cards[*u].face_up).count(), g.units_in(0, "RC").len()));
        }
        assert_eq!(seen, [(1, 0, 0), (1, 1, 0), (0, 1, 1), (0, 1, 1)], "{:#?}", g.log_lines);
    }

    /// Slips of the official list: a tag without its bracket, "Addtional Effect", a cost bracket closed too early.
    #[test]
    fn misprinted_cards_are_read() {
        let def = |text: &str| CardDef::from_record(CardDataRecord { trigger: text.contains("tional Effect").then_some(TriggerType::Over), ..rec("T-X", "Test Knight", 2, 9000, &crate::scraper::clean_text(text)) });
        for (text, n) in [
            ("AUTO](RC):When this unit attacks, this unit gets [Power]+5000 until end of that battle.\n[CONT](RC):During your turn, this unit gets [Power]+2000.", 2),
            ("[AUTO](RC):When this unit attacks, draw a card.\nACT](RC)[1/turn]:[COST][Soul-Blast 1], and draw a card.", 2),
            ("CONT1(RC):During your turn, this unit gets [Power]+2000.", 1),
            ("[ACT](RC)[1/turn]:This unit gets \"AUTO](RC):When this unit attacks, draw a card.\" until end of turn.", 1),
            ("[AUTO](RC):When this unit attacks, [COST][Counter-Blast 1 & Soul-Blast 1] grade 3], and [Stand] this unit.", 1),
            ("[AUTO](RC):When this unit attacks, [COST][Counter-Blast 1] ], and [Stand] this unit.", 1),
        ] {
            let d = def(text);
            let rep = d.text_report.clone().unwrap();
            assert_eq!((d.abilities.len(), rep.partial + rep.none), (n, 0), "{text}: {:?}", rep.notes);
        }
        assert_eq!(def("[AUTO](RC):When this unit attacks, [COST][Counter-Blast 1 & Soul-Blast 1] grade 3], and [Stand] this unit.").abilities[0].cost.as_ref().map(|c| c.cb), Some(1));
        let over = "[Over] (You may only have one [Over] in a deck.)\nAddtional Effect - Draw two cards.";
        assert!(def(over).over_effect.is_some());
        // Arms without a reminder: its heading is no rule left for the player
        let arms = CardDef::from_record(CardDataRecord { card_type: CardType::Order, ..rec("T-A", "Blade", 1, 0, "Right Deity Arms - \"Test Knight\"\n[CONT](VC):This Armed unit gets [Power]+2000.") });
        assert_eq!(arms.rules.arms, ["test knight"]);
        assert!(arms.order.as_ref().is_some_and(|o| o.known), "{:?}", arms.text_report);
    }

    /// Brackets the official list leaves out or sets in the wrong place.
    #[test]
    fn brackets_the_official_list_leaves_out() {
        let whole = |text: &str| { let d = CardDef::from_record(rec("T-X", "Test Knight", 2, 9000, text)); assert!(!d.abilities.is_empty() && d.abilities.iter().all(|a| a.manual_note.is_none()), "{text}: {:?}", d.text_report); d };
        // V-BT11/062EN, Cutting Jair: this unit and another one rest
        const JAIR: &str = "[AUTO](RC):When placed, [COST][Soul-Blast 1 & Rest] this unit and another rear-guard], and draw a card.";
        whole(JAIR);
        for other in [true, false] {
            let (mut g, u) = with_card(JAIR, "FL");
            let o = other.then(|| put(&mut g, 0, "T-G2", "FR"));
            g.new_card("T-G2", 0, "soul");
            let had = g.players[0].hand.len();
            auto_hit(&mut g, "placed", u, u);
            assert_eq!((g.cards[&u].rest, o.is_some_and(|o| g.cards[&o].rest), g.players[0].hand.len() - had), (other, other, other as usize), "{:#?}", g.log_lines);
        }
        // D-VS05/075EN, Kelpie Rider, Denis: another one rests, not this unit
        let (mut g, u) = with_card("[ACT](VC/RC):[COST][Rest] another rear-guard], look at the top card of your deck, and call it to (RC). This ability may only be used by a card with the same card name once a turn.", "FL");
        assert_eq!(acts(&g, u), 0, "there is no other rear-guard");
        let o = put(&mut g, 0, "T-G2", "FR");
        g.new_card("T-YM", 0, "deck");
        let _ = g.activate_ability(0, u, 0);
        assert_eq!((g.cards[&u].rest, g.cards[&o].rest, g.units_in(0, "RC").len()), (false, true, 3), "{:#?}", g.log_lines);
        // D-TB01/006EN, Kasen Kanesada Kiwame: +5000 for each unit that rests for it
        let (mut g, v) = as_vanguard("[ACT](VC)[1/turn]:[COST][Soul-Blast 1 & Rest] any number of your rear-guards], and this unit gets [Power] +5000 until end of turn for each unit [Rest] for this cost.");
        for c in ["FL", "FR", "BC"] { put(&mut g, 0, "T-G2", c); }
        g.new_card("T-G2", 0, "soul");
        let had = g.power_of(v, true);
        let _ = g.activate_ability(0, v, 0);
        let rested = g.units_in(0, "RC").iter().filter(|u| g.cards[*u].rest).count() as i64;
        assert!(rested > 0 && !g.cards[&v].rest, "{:#?}", g.log_lines);
        assert_eq!(g.power_of(v, true), had + 5000 * rested, "{:#?}", g.log_lines);
        // DZ-BT17/053EN, Philology Mage, Glousary: the price is a normal unit, the trigger unit is called
        let (mut g, u) = with_card("[ACT](RC)[1/Turn]:[COST][Soul-Blast 1] normal unit], choose a trigger unit from your soul, and call it to (RC). At the end of that turn, put that called unit into soul.", "FL");
        g.cards_db().insert("T-TR".into(), CardDef::from_record(CardDataRecord { trigger: Some(TriggerType::Draw), ..rec("T-TR", "Drawer", 0, 5000, "") }));
        let trigger = g.new_card("T-TR", 0, "soul");
        assert_eq!(acts(&g, u), 0, "a trigger unit does not pay");
        let normal = g.new_card("T-G2", 0, "soul");
        let _ = g.activate_ability(0, u, 0);
        assert_eq!((g.zone_of(normal), g.zone_of(trigger)), ("drop", "RC"), "{:#?}", g.log_lines);
        // V-BT02/019EN, Demon Eater: "[Soul-Blast 1]0]" is Soul-Blast 10
        let d = whole("[AUTO](VC/RC):When it attacks, [COST][Counter-Blast 1 & put one other rear-guard into your soul], draw a card, until end of that battle, it gets [Power] +10000, then [COST][Soul-Blast 1]0], and your opponent cannot call sentinels from his or her hand.");
        assert!(d.abilities[0].text.contains("[Soul-Blast 10]"), "{:?}", d.abilities[0]);
        // D-TB01/003EN, Juzumaru Tsunetsugu and D-BT03/007EN, Heavenly Shock of Distinction, Lagrele
        whole("[ACT](RC)[1/turn]:[COST][Counter-Blast 1 & Rest] this unit and one of your other rear-guards], choose one of your opponent's units, and it gets [Power] -5000 until end of turn. If you persona rode this turn, [Stand] all of your rear-guards.");
        whole("[AUTO](RC):When this unit attacks a vanguard, [COST][Counter-Blast 2 & Rest] any number of your other rear-guards], and until end of that battle, this unit performs drive checks, and gets [Power] +5000. At the end of that battle, if you [Rest] three or less units for this cost, choose three cards from your hand, discard them, and if you [Rest] one or less units for this cost, choose two cards from your hand, and discard them.");
    }

    /// The same with costs that ask for certain cards: those pay, and nothing else.
    #[test]
    fn costs_with_a_wrong_bracket_take_the_cards_they_name() {
        fn named(g: &mut GameState, id: &str, name: &str, grade: i32) -> String { g.cards_db().insert(id.into(), CardDef::from_record(rec(id, name, grade, 8000, ""))); id.into() }
        // D-PR/052EN, Blaze Maiden, Elba: three rear-guards of different names, and she may be one of them
        let (mut g, u) = with_card("[ACT](RC)[1/turn]:[COST][Counter-Blast 1 & Rest] three rear-guards with \"Blaze Maiden\" in their different card names], draw a card, choose one of your vanguards, and it gets \"[CONT](VC):All of your front row units get [Power] +10000.\" until end of turn.", "FL");
        g.new_card("T-G2", 0, "damage");
        let ids = ["Rino", "Rino", "Tonya", "Parama"].map(|n| named(&mut g, &format!("T-{n}"), &format!("Blaze Maiden, {n}"), 1));
        let mut maids: Vec<u64> = ids[..3].iter().zip(["FR", "BL", "BC"]).map(|(id, c)| put(&mut g, 0, id, c)).collect();
        assert_eq!(acts(&g, u), 0, "two of them have the same name");
        maids.push(put(&mut g, 0, &ids[3], "BR"));
        let (v, hand) = (g.vanguard(0).unwrap(), g.players[0].hand.len());
        let had = [v, u, maids[1]].map(|x| g.power_of(x, true));
        let _ = g.activate_ability(0, u, 0);
        let rested: Vec<&u64> = maids.iter().filter(|x| g.cards[*x].rest).collect();
        assert_eq!((rested.len(), g.cards[&u].rest, g.players[0].hand.len() - hand), (3, false, 1), "{:#?}", g.log_lines);
        assert!(rested.contains(&&maids[2]) && rested.contains(&&maids[3]));
        assert_eq!([v, u, maids[1]].map(|x| g.power_of(x, true)), [had[0] + 10000, had[1] + 10000, had[2]], "the front row only");

        // V-SS06/001EN, Sanctuary Guard Dragon: three grade 1 rear-guards of the back row
        let (mut g, v) = as_vanguard("[AUTO](VC)[1/turn]:At the end of the battle it attacked while not boosted, [COST][Counter-Blast 1 & Rest] three of your back row grade 1 rear-guards & discard a card from your hand], [Stand] this unit, and all of your front row units get [Power] +10000 until end of turn.");
        g.new_card("T-G2", 0, "damage");
        g.players[0].hand.clear();
        let (card, front) = (g.new_card("T-G2", 0, "hand"), put(&mut g, 0, "T-YM", "FL"));
        let back: Vec<u64> = ["BL", "BC"].iter().map(|c| put(&mut g, 0, "T-YM", c)).collect();
        let (them, had) = (g.vanguard(1).unwrap(), g.power_of(v, true));
        let attack = |g: &mut GameState| { g.cards.get_mut(&v).unwrap().rest = true; fight(g, v, them); auto_hit(g, "battle_end", v, them); };
        attack(&mut g);
        assert!(g.cards[&v].rest && !g.cards[&back[0]].rest && g.zone_of(card) == "hand", "the third one stands in front: {:#?}", g.log_lines);
        let third = put(&mut g, 0, "T-YM", "BR");
        attack(&mut g);
        assert!(back.iter().chain([&third]).all(|x| g.cards[x].rest) && !g.cards[&front].rest && !g.cards[&v].rest, "{:#?}", g.log_lines);
        assert_eq!((g.zone_of(card), g.power_of(v, true)), ("drop", had + 10000));

        // BT16/005EN, Brawler, Big Bang Knuckle Dragon: only cards named "Brawler" are turned face down
        let (mut g, v) = as_vanguard("[ACT](VC):[Counter-Blast 2]-card with \"Brawler\" in its card name] If this unit is [Legion], until end of turn, this unit gets [Power] +5000 and \"[CONT](VC):This unit battles all of your opponent's units in the front row in one attack.\".");
        let id = named(&mut g, "T-BR", "Brawler, Test", 1);
        for x in ["T-G2", "T-G2", &id] { g.new_card(x, 0, "damage"); }
        let mate = g.new_card("T-BB", 0, "deck");
        assert!(g.legion(0, v, mate));
        assert_eq!(acts(&g, v), 0, "only one of the three pays");
        g.new_card(&id, 0, "damage");
        let had = g.power_of(v, true);
        assert_eq!(acts(&g, v), 1, "{:?}", watcher::missing_cost(&g, 0, v, &cost_of(&g, v)));
        let _ = g.activate_ability(0, v, 0);
        assert_eq!(g.players[0].damage.iter().map(|u| g.cards[u].face_up).collect::<Vec<_>>(), [true, true, false, false]);
        assert_eq!(g.power_of(v, true), had + 5000);
        assert!(g.has_flag(v, "battle_front"), "{:#?}", g.log_lines);
    }

    /// "If you discarded a grade 1 card for this cost" is not about the card that was soul-blasted for it.
    #[test]
    fn each_part_of_a_cost_is_counted_by_itself() {
        // V-EB12/004EN, Morion Spear Dragon
        const MORION: &str = "[ACT](VC/RC)[1/turn]:[COST][Soul-Blast 1 & discard a card from your hand], draw a card, and this unit gets [Power] +5000 until end of turn. If you discarded a grade 1 for this cost, it gets [Power] +10000 instead of +5000.";
        for (soul, hand, more) in [("T-YM", "T-G2", 5000), ("T-G2", "T-YM", 10000)] {
            let (g, u) = used(MORION, "FL", |g, _| {
                for p in 0..2 { g.players[p].soul.clear(); g.players[p].hand.clear(); }
                g.new_card(soul, 0, "soul");
                g.new_card(hand, 0, "hand");
            });
            assert_eq!(g.power_of(u, true), 9000 + more, "{hand}: {:#?}", g.log_lines);
        }
        // DZ-BT12/011EN, Draganger, Ogma: as many as were retired, and the soul-blasted card is none of them
        const FIVE: &str = "[ACT](VC)[1/Turn]:[COST][Soul-Blast 1 & retire up to five rear-guards with different card names], your opponent chooses the same number of their rear-guards as the number of your units retired for this cost, and retires them. If three or more units were retired for this cost, you draw a card.";
        let (mut g, v) = as_vanguard(FIVE);
        for (id, c) in [("T-G2", "FL"), ("T-YM", "FR")] { put(&mut g, 0, id, c); }
        for c in ["FL", "FR", "BL", "BC", "BR"] { put(&mut g, 1, "T-G2", c); }
        g.new_card("T-G2", 0, "soul");
        let had = g.players[0].hand.len();
        let _ = g.activate_ability(0, v, 0);
        let gone = 2 - g.units_in(0, "RC").len();
        assert!(gone > 0, "{:#?}", g.log_lines);
        assert_eq!((5 - g.units_in(1, "RC").len(), g.players[0].hand.len()), (gone, had), "{:#?}", g.log_lines);
        // D-VS04/059EN, Steam Maiden, Ilul: once the soul-blasted card is a trigger unit, once the bound one
        const BOUND: &str = "[ACT](VC)[1/turn]:[COST][Soul-Blast 1 & Bind a grade 2 or less card from your hand], and draw a card. If you bound a trigger unit for this cost, draw a card.";
        for (soul, hand, draws) in [("T-TR", "T-G2", 1), ("T-G2", "T-TR", 2)] {
            let (mut g, v) = as_vanguard(BOUND);
            g.cards_db().insert("T-TR".into(), CardDef::from_record(CardDataRecord { trigger: Some(TriggerType::Draw), ..rec("T-TR", "Drawer", 0, 5000, "") }));
            for p in 0..2 { g.players[p].soul.clear(); g.players[p].hand.clear(); }
            g.new_card(soul, 0, "soul");
            g.new_card(hand, 0, "hand");
            let _ = g.activate_ability(0, v, 0);
            assert_eq!(g.players[0].hand.len(), draws, "{hand}: {:#?}", g.log_lines);
        }
        // V-SS08/043EN: the units put into the soul count, not the vanguard chosen since
        let (mut g, v) = as_vanguard("[ACT](VC)[1/turn]:[COST][Counter-Blast 1 & Put one or more rear-guards into your soul], choose one of your opponent's vanguards, until end of turn, it gets [Power] -10000, if your opponent's vanguard is grade 3 or greater, and \"Devourer of Planets, Zeal\" is in your soul, this unit gets drive+1 for every two cards put into your soul for this cost.");
        for v in g.units_in(1, "VC") { g.move_card(v, "removed", None, Some(true), false, false, false); }
        put(&mut g, 1, "T-G3", "VC");
        for c in ["FL", "FR", "BL", "BR"] { put(&mut g, 0, "T-G2", c); }
        g.cards_db().insert("T-Z".into(), CardDef::from_record(rec("T-Z", "Devourer of Planets, Zeal", 3, 11000, "")));
        g.new_card("T-Z", 0, "soul");
        g.new_card("T-G2", 0, "damage");
        let had = g.drive_of(v);
        // the player puts all four
        let ((tx, _msgs), (hand_in, rx)) = (std::sync::mpsc::channel(), std::sync::mpsc::channel());
        hand_in.send(DecisionAnswer::Indices { seq: g.seq + 1, indices: vec![0, 1, 2, 3], circle: None }).unwrap();
        (g.tx, g.rx) = (Some(tx), Some(rx));
        let _ = g.activate_ability(0, v, 0);
        (g.tx, g.rx) = (None, None);
        assert_eq!((g.units_in(0, "RC").len(), g.drive_of(v) - had), (0, 2), "{:#?}", g.log_lines);
        // G-FC04/006EN, Goddess of Settlement, Pallas Athena: a Soul-Blast that is the effect itself
        let (mut g, v) = as_vanguard("[AUTO](VC):When this unit attacks a vanguard, [Soul-Blast] any number of cards, and all of your rear-guards get [Power] +2000 until end of turn for each card [Soul-Blast]. If you [Soul-Blast] three or more cards, this unit gets [Power] +10000/[Critical] +1 until end of turn.");
        assert!(g.cards[&v].def.abilities[0].manual_note.is_none());
        let rear = put(&mut g, 0, "T-G2", "FL");
        g.players[0].soul.clear();
        for _ in 0..4 { g.new_card("T-G2", 0, "soul"); }
        let ((tx, _msgs), (hand_in, rx)) = (std::sync::mpsc::channel(), std::sync::mpsc::channel());
        hand_in.send(DecisionAnswer::Indices { seq: g.seq + 1, indices: vec![0, 1, 2, 3], circle: None }).unwrap();
        (g.tx, g.rx) = (Some(tx), Some(rx));
        let them = g.vanguard(1).unwrap();
        fight(&mut g, v, them);
        (g.tx, g.rx) = (None, None);
        assert_eq!((g.power_of(rear, true), g.power_of(v, true), g.critical_of(v)), (17000, 19000, 2), "{:#?}", g.log_lines);
        // D-VS03/022EN: "if you put a card" is about the effect
        let (mut g, v) = as_vanguard("[AUTO](VC):When your drive check reveals a normal unit, [COST][Counter-Blast 1], and put that card on your (RC) as a locked card. If you put a card, this unit gets [Power] +10000/drive +1 until end of that battle.");
        g.new_card("T-G2", 0, "damage");
        let them = g.vanguard(1).unwrap();
        fight(&mut g, v, them);
        let shown = g.new_card("T-G2", 0, "trigger");
        g.emit(EventData { name: "revealed".into(), card: Some(shown), player: Some(0), by: Some("drive".into()), ..Default::default() });
        let _ = g.check_timing();
        assert_eq!((g.zone_of(shown), g.power_of(v, true)), ("locked", 19000), "{:#?}", g.log_lines);
    }

    /// A card that is named in a text is found: with brackets in its name, and when the text misspells it.
    #[test]
    fn card_names_in_texts_find_their_card() {
        let card = |g: &mut GameState, id: &str, name: &str, zone: &str| { g.cards_db().insert(id.into(), CardDef::from_record(rec(id, name, 3, 13000, ""))); g.new_card(id, 0, zone) };
        // DZ-SS05/016EN, Dekka-kun in a Tent (Upper Body)
        let (mut g, u) = with_card("[AUTO]:When this unit is placed on a front row (RC), if you have a vanguard with \"Dekka-kun\" in its card name or <CoroCoro>  , [COST][Energy-Blast 2], search your deck or drop for up to one \"Dekka-kun in a Tent (Lower Body)\", and call it to a back row (RC) in the same column as this unit. If you searched the deck, shuffle the deck.", "FL");
        let vg = card(&mut g, "T-DK", "Dekka-kun, the Driver", "hand");
        for v in g.units_in(0, "VC") { g.move_card(v, "soul", None, Some(true), false, false, false); }
        g.move_card(vg, "field", Some("VC"), Some(true), false, false, false);
        let lower = card(&mut g, "T-DL", "Dekka-kun in a Tent (Lower Body)", "deck");
        g.players[0].energy = 2;
        auto_hit(&mut g, "placed", u, u);
        assert_eq!(g.players[0].circles.get("BL"), Some(&lower), "{:#?}", g.log_lines);
        // DZ-TBP02/121EN, P5 Protagonist (Joker): The Phantom Thieves of Hearts
        let mut g = seeker_table();
        g.cards_db().insert("T-J".into(), CardDef::from_record(rec("T-J", "P5 Protagonist (Joker): The Phantom Thieves of Hearts", 3, 10000, "[AUTO]:When this unit is placed by riding from \"P5 Protagonist: Prisoner of Fate\", [COST][reveal a \"P5 Protagonist (Joker): Take Your Heart\" from ride deck], draw a card.")));
        for v in g.units_in(0, "VC") { g.move_card(v, "removed", None, Some(true), false, false, false); }
        let first = card(&mut g, "T-P", "P5 Protagonist: Prisoner of Fate", "hand");
        g.move_card(first, "field", Some("VC"), Some(true), false, false, false);
        card(&mut g, "T-H", "P5 Protagonist (Joker): Take Your Heart", "ridedeck");
        let joker = g.new_card("T-J", 0, "hand");
        let had = g.players[0].hand.len();
        g.at_phase("ride");
        let _ = g.ride_unit(0, joker, false);
        let _ = g.check_timing();
        assert_eq!((g.vanguard(0), g.players[0].hand.len()), (Some(joker), had), "the ride takes a card from the hand, the ability brings one: {:#?}", g.log_lines);
        // V-SS07/038EN, Thunder Valet Dragon: the card is called Vermillion
        let (mut g, u) = with_card("[AUTO](VC/RC):When placed, look at five cards from the top of your deck, reveal up to one \"Dragonic Kaiser Vermilion\" or \"Spark Arrow Dragon\" from among them and put it into your hand, shuffle your deck, and if you put a card, discard a card from your hand.", "FL");
        let kaiser = card(&mut g, "T-V", "Dragonic Kaiser Vermillion", "deck");
        auto_hit(&mut g, "placed", u, u);
        assert!(g.log_lines.iter().any(|l| l.contains("Vermillion")) && g.zone_of(kaiser) != "deck", "{:#?}", g.log_lines);
        // G-BT02/040EN, G-BT02/042EN, G-BT06/019EN, D-TB02/057EN and others
        for (text, name) in [
            ("search your deck for up to one card named \"Knight of Transcience, Marehope\", call it to (RC), and shuffle your deck.", "Knight of Transience, Marehope"),
            ("search your deck for up to one card named \"Extreme Battler, Gachibatall\", call it to (RC), and shuffle your deck.", "Extreme Battler, Headstrong-battle"),
            ("search your deck for up to one \"Trick&Treat!\", reveal it and put it into your hand, and shuffle your deck.", "Trick & Treat!"),
        ] {
            let (mut g, u) = with_card(&format!("[ACT](RC)[1/turn]:{text}"), "FL");
            let it = card(&mut g, "T-N", name, "deck");
            let _ = g.activate_ability(0, u, 0);
            assert_ne!(g.zone_of(it), "deck", "{text}: {:#?}", g.log_lines);
        }
    }

    /// "Friend" is a state of two units in a column, no card of that name (D-LBT02/061EN, Earnest Stare, Ivetta).
    #[test]
    fn a_friend_stands_in_the_same_column() {
        const IVETTA: &str = "Friend\u{ff0d} [CONT](RC):If you have another unit in the same column as this unit, that unit and this unit become \"Friends\".\n[CONT](RC):If you have another \"Friend\", this unit gets [Power] +2000.";
        for (place, more) in [("BL", 2000), ("BC", 0)] {
            let (mut g, u) = with_card(IVETTA, "FL");
            assert_eq!(g.power_of(u, true), 9000);
            put(&mut g, 0, "T-G2", place);
            assert_eq!(g.power_of(u, true), 9000 + more, "{place}");
        }
    }

    /// An ability a card gives, with a keyword in front of it ("Time Leap-[AUTO]..."), belongs to the
    /// unit that gets it, and not to the card that gives it.
    #[test]
    fn a_given_ability_with_a_keyword_in_front() {
        // G-TD06/002EN, Classicgun Dragon (the list leaves out the last quote)
        let (mut g, u) = with_card("[AUTO][Generation Break 1](This ability is active if you have one or more face up G units in total on your (VC) or G zone):When this unit is placed on (VC) or (RC), choose up to one of your units, and until end of turn, it gets \"Time Leap-[AUTO](VC/RC):When this unit's attack hits a vanguard, choose up to one of your other rear-guards, and time leap it. (Bind it, call a grade +1 card from your deck, and shuffle your deck. At the end of the turn, put the called unit on the bottom of your deck, and call the bound card)", "FL");
        assert_eq!(g.cards[&u].def.abilities.len(), 1, "{:?}", g.cards[&u].def.abilities);
        let on = extra(&mut g, "Chronodragon", 4, "", "gzone");
        g.cards.get_mut(&on).unwrap().face_up = true;
        let count = |g: &GameState| g.units_in(0, "field").iter().map(|u| g.cards[u].def.abilities.iter().filter(|a| a.on.as_deref() == Some("hit")).count()).sum::<usize>();
        let had = count(&g);
        auto_hit(&mut g, "placed", u, u);
        assert_eq!(count(&g), had + 1, "{:#?}", g.log_lines);
        let _ = g.end_phase(0);
        assert_eq!(count(&g), had, "until end of turn");
        // D-LBT02/066EN, Fluent Style, Marijn
        let (mut g, u) = with_card("[ACT](RC)[1/turn]:[COST][Soul-Blast]1], and this unit gets \"Powerful\u{ff0d}[CONT](RC):If your soul has no cards, this unit gets [Power] +2000.\" until end of turn.", "FL");
        assert_eq!(g.cards[&u].def.abilities.len(), 1, "{:?}", g.cards[&u].def.abilities);
        g.players[0].soul.clear();
        assert_eq!(g.power_of(u, true), 9000);
        g.new_card("T-G2", 0, "soul");
        let _ = g.activate_ability(0, u, 0);
        assert_eq!(g.power_of(u, true), 11000, "{:#?}", g.log_lines);
        let _ = g.end_phase(0);
        assert_eq!(g.cards[&u].def.abilities.len(), 1);
    }

    /// Dragonic Overlord (TD02/001EN): it stands after its attack hits a rear-guard, not a vanguard,
    /// and has no Twin Drive any more.
    #[test]
    fn dragonic_overlord_stands_after_a_rear_guard() {
        for text in [
            "[ACT](VC/RC):[Counter-Blast 3] Until end of turn, this unit gets [Power] +5000, gets \"Own(VC/RC):When this unit's attack hits an opponent's rear-guard, [Stand] this unit\", and loses \"Twin Drive!!\".",
            "[ACT](VC/RC):[Counter-Blast 3] Until end of turn, this unit gets [Power] +5000, gets \"Own(VC/RC):When this unit's attack hits an opponent's rear-guard, [Stand] this unit,\" and loses \"Twin Drive!!\".",
            "[ACT](VC/RC):[Counter-Blast 3] Until end of turn, this unit gets [Power] +5000, gets \"[AUTO](VC/RC):When this unit's attack hits an opponent's rear-guard, [Stand] this unit.\", and loses \"Twin Drive!!\"[Twin Drive!!].",
        ] {
            let mut g = seeker_table();
            g.cards_db().insert("T-DO".into(), CardDef::from_record(CardDataRecord { skill: Some(crate::cards::SkillIcon::Twin), ..rec("T-DO", "Dragonic Overlord", 3, 11000, text) }));
            for v in g.units_in(0, "VC") { g.move_card(v, "soul", None, Some(true), false, false, false); }
            let u = put(&mut g, 0, "T-DO", "VC");
            assert_eq!((g.cards[&u].def.abilities.len(), g.drive_of(u)), (1, 2), "{text}");
            for _ in 0..3 { g.new_card("T-G2", 0, "damage"); }
            let _ = g.activate_ability(0, u, 0);
            assert_eq!((g.power_of(u, true), g.drive_of(u), open_damage(&g)), (16000, 1, 0), "{:#?}", g.log_lines);
            let rear = put(&mut g, 1, "T-G2", "FL");
            for (target, stands) in [(g.vanguard(1).unwrap(), false), (rear, true)] {
                g.set_rest(u, true);
                fight(&mut g, u, target);
                auto_hit(&mut g, "hit", u, target);
                assert_eq!(!g.cards[&u].rest, stands, "{:#?}", g.log_lines);
            }
            let _ = g.end_phase(0);
            assert_eq!((g.cards[&u].def.abilities.len(), g.drive_of(u)), (1, 2), "until end of turn");
        }
    }

    /// A rear-guard means no vanguard, in every timing (BT15/004EN, Dauntless Drive Dragon; V-EB04/016EN, Monoculus Tiger).
    #[test]
    fn who_attacked_a_rear_guard_did_not_attack_the_vanguard() {
        let (mut g, u) = as_vanguard("[AUTO](VC):[Counter-Blast 1 & Choose a card from your hand, and discard it] At the end of the battle that this unit attacked a rear-guard, you may pay the cost. If you do, [Stand] this unit. This ability cannot be used for the rest of that turn.");
        g.new_card("T-G2", 0, "damage");
        g.new_card("T-G2", 0, "hand");
        let rear = put(&mut g, 1, "T-G2", "FL");
        for (target, stands) in [(g.vanguard(1).unwrap(), false), (rear, true)] {
            g.set_rest(u, true);
            fight(&mut g, u, target);
            auto_hit(&mut g, "battle_end", u, target);
            assert_eq!(!g.cards[&u].rest, stands, "{:#?}", g.log_lines);
        }
        // "attacks or boosts a rear-guard": the rear-guard is the unit it boosts
        let (mut g, u) = with_card("[AUTO](VC/RC):When it attacks or boosts a rear-guard, [COST][Soul-Blast 1], put the top card of your deck into your drop zone, and perform one of the effects below depending on that card's type.\n\u{30fb}Normal Unit - Your opponent cannot call sentinels from his or her hand until end of that battle.\n\u{30fb}Trigger Unit - Your opponent can only call trigger units from his or her hand until end of that battle.", "BL");
        for _ in 0..3 { g.new_card("T-G2", 0, "soul"); }
        let (front, vg, them) = (put(&mut g, 0, "T-G2", "FL"), g.vanguard(0).unwrap(), g.vanguard(1).unwrap());
        let had = g.players[0].soul.len();
        fight(&mut g, u, them);
        assert_eq!(had - g.players[0].soul.len(), 1, "it attacks the vanguard: {:#?}", g.log_lines);
        for (boosted, used) in [(vg, 1), (front, 2)] {
            g.emit(EventData { name: "boost".into(), card: Some(u), boosted: Some(boosted), ..Default::default() });
            let _ = g.check_timing();
            assert_eq!(had - g.players[0].soul.len(), used, "{:#?}", g.log_lines);
        }
    }

    /// V-EB02/011EN, Commander Laurel, and D-BT02/100EN, Knight of Heavenly Destruction, Kapald.
    #[test]
    fn double_its_power_and_a_card_that_is_no_order() {
        let (mut g, u) = with_card("[ACT](RC)[1/turn]:[COST][Counter-Blast 1 & Rest] four of your rear-guards], choose one of your units, and until end of turn, double its [Power] , and it gets [Critical] +1. (Increase by its [Power] when chosen)", "FL");
        for c in ["FR", "BL", "BC", "BR"] { put(&mut g, 0, "T-G2", c); }
        g.new_card("T-G2", 0, "damage");
        let had: Vec<(u64, i64, i32)> = g.units_in(0, "field").iter().map(|u| (*u, g.power_of(*u, true), g.critical_of(*u))).collect();
        let _ = g.activate_ability(0, u, 0);
        assert_eq!(g.units_in(0, "RC").iter().filter(|u| g.cards[*u].rest).count(), 4, "{:#?}", g.log_lines);
        let now: Vec<(u64, i64, i32)> = had.iter().map(|(u, _, _)| (*u, g.power_of(*u, true), g.critical_of(*u))).collect();
        let changed: Vec<_> = had.iter().zip(&now).filter(|(a, b)| a != b).collect();
        assert_eq!(changed.len(), 1, "{changed:?}");
        assert_eq!((changed[0].1.1, changed[0].1.2), (changed[0].0.1 * 2, changed[0].0.2 + 1));

        // V-BT03/036EN, Stealth Fiend, Oboro Cart: only the grade 3 in its own column
        const CART: &str = "[AUTO](RC):When placed, [COST][discard a card from your hand], and double the [Power] of one of your grade 3 or greater units in the same column as this unit until end of turn. (Increase by its [Power] at that time)";
        for (circle, times) in [("BC", 2), ("BL", 1)] {
            let (mut g, u) = with_card(CART, circle);
            g.new_card("T-G2", 0, "hand");
            let (v, side) = (g.vanguard(0).unwrap(), put(&mut g, 0, "T-G2", "FL"));
            let had = (g.power_of(v, true), g.power_of(side, true));
            g.emit(EventData { name: "placed".into(), card: Some(u), from: Some("hand".into()), ..Default::default() });
            let _ = g.check_timing();
            assert_eq!((g.power_of(v, true), g.power_of(side, true)), (had.0 * times, had.1), "{circle}: {:#?}", g.log_lines);
        }

        const KAPALD: &str = "[AUTO]:When this unit is placed on (RC) from hand, [COST][Counter-Blast 1 & Rest] one of your other rear-guards], reveal the top card of your deck, put it into your hand if it is an order card or grade 3 card, and call it to (RC) if it isn't.";
        for (id, zone) in [("T-G2", "RC"), ("T-G3", "hand"), ("T-O", "hand")] {
            let (mut g, u) = with_card(KAPALD, "FL");
            g.cards_db().insert("T-O".into(), CardDef::from_record(CardDataRecord { card_type: CardType::Order, ..rec("T-O", "An Order", 1, 0, "Draw a card.") }));
            g.new_card("T-G2", 0, "damage");
            let other = put(&mut g, 0, "T-G2", "FR");
            let top = g.new_card(id, 0, "deck");
            g.emit(EventData { name: "placed".into(), card: Some(u), from: Some("hand".into()), ..Default::default() });
            let _ = g.check_timing();
            assert_eq!((g.cards[&other].rest, g.cards[&u].rest, g.zone_of(top)), (true, false, zone), "{id}: {:#?}", g.log_lines);
        }
    }

    #[test]
    fn orders_playable_from_the_drop_zone() {
        let mut g = seeker_table();
        let (u, _) = order_offered(&mut g, "This card can be played from drop!\nDraw a card.");
        g.move_card(u, "drop", None, Some(true), false, false, false);
        assert_eq!(g.orders_elsewhere(0), vec![u]);
        assert!(g.main_options(0).iter().any(|o| o.card_uid == Some(u)));
        let (v, _) = order_offered(&mut g, "Draw a card.");
        g.move_card(v, "drop", None, Some(true), false, false, false);
        assert_eq!(g.orders_elsewhere(0), vec![u], "other orders stay in the drop zone");
    }

    #[test]
    fn locked_cards_hold_their_circle_and_come_back() {
        let mut g = seeker_table();
        let u = put(&mut g, 1, "T-G2", "FL");
        assert!(g.lock(u, false));
        assert!(g.units_in(1, "field").iter().all(|x| *x != u));
        assert!(!g.rc_circles(1).contains(&"FL".to_string()), "nothing can be called there");
        let s = g.snapshot();
        assert_eq!(s.players[1].locked["FL"].notes, vec!["LOCKED"]);
        g.unlock_for_turn_end(1);
        assert_eq!(g.players[1].circles.get("FL"), Some(&u));
        // an omega locked card stays for one more of its owner's turns
        assert!(g.lock(u, true));
        g.unlock_for_turn_end(1);
        assert_eq!(g.locked_on(1, "FL"), Some(u));
        g.unlock_for_turn_end(1);
        assert_eq!(g.locked_on(1, "FL"), None);
    }

    #[test]
    fn overdress_needs_its_original_and_keeps_it_under_the_unit() {
        let mut g = seeker_table();
        g.cards_db().insert("T-D".into(), CardDef::from_record(rec("T-D", "Dressed", 2, 10000, "[overDress] - \"Base\" (You may overDress this unit over the specified card.)")));
        g.cards_db().insert("T-B".into(), CardDef::from_record(rec("T-B", "Base", 1, 8000, "")));
        let d = g.new_card("T-D", 0, "hand");
        assert!(g.dress_options(0).is_empty(), "no Base on the table");
        let b = put(&mut g, 0, "T-B", "FL");
        assert_eq!(g.dress_options(0).len(), 1);
        let _ = g.do_dress(0, d);
        assert_eq!(g.players[0].circles.get("FL"), Some(&d));
        assert_eq!(g.attached(d, "dress"), vec![b]);
        let s = g.snapshot();
        assert_eq!((s.players[0].circles["FL"].notes[0].as_str(), s.players[0].circles["FL"].under.len()), ("OVERDRESS", 1));
        g.move_card(d, "drop", None, Some(true), false, false, false);
        assert_eq!(g.cards[&b].zone, "drop", "the cards under it leave with it");
    }

    #[test]
    fn tokens_vanish_when_they_leave_the_table() {
        let (abs, _) = textparse::compile("[ACT](RC)[1/Turn]:Call a Shadow Army token to (RC).");
        assert_eq!(abs.len(), 1);
        let (mut g, u) = with_card("[ACT](RC)[1/Turn]:Call a Shadow Army token to (RC).", "FL");
        let _ = g.activate_ability(0, u, 0);
        let t = *g.units_in(0, "RC").iter().find(|x| **x != u).expect("a token was called");
        g.move_card(t, "hand", None, Some(true), false, false, false);
        assert!(!g.players[0].hand.contains(&t) && !g.players[0].drop.contains(&t));
    }

    #[test]
    fn an_opponents_unit_moves_on_its_own_side() {
        let mut g = seeker_table();
        let mine = put(&mut g, 0, "T-G2", "BL");
        let u = put(&mut g, 1, "T-G2", "FL");
        g.move_to_one_of(0, u, &["BL".into()]);
        assert_eq!(g.players[1].circles.get("BL"), Some(&u));
        assert_eq!(g.players[0].circles.get("BL"), Some(&mine), "my side is untouched");
        assert_eq!(g.cards[&u].owner, 1);
    }

    #[test]
    fn guard_from_hand_with_two_or_more() {
        let (mut g, u) = with_card("[AUTO](RC):When this unit attacks, until end of that battle, when your opponent would call cards from hand to (GC), they must call two or more at the same time.", "FL");
        let vc = g.vanguard(1).unwrap();
        g.new_card("T-G2", 1, "hand");
        g.battle = Some(crate::engine::state::BattleState { attacker: u, targets: vec![vc], booster: None, left: Default::default(), no_hit: Default::default(), guard_min: 1, checked: vec![], guard_ban: vec![], guard_for: Default::default(), guard_grade_limit: None, no_sentinels: false, no_intercept: false, hit: None, drives: 0 });
        assert_eq!(g.guard_least(), 1);
        auto_hit(&mut g, "attack", u, vc);
        assert_eq!(g.guard_least(), 2);
        assert!(!g.guard_options(1).iter().any(|o| o.kind == "guard"), "one card is not enough");
        g.new_card("T-G2", 1, "hand");
        assert!(g.guard_options(1).iter().any(|o| o.kind == "guard"));
    }

    /// While a player is asked whether to use an [AUTO], that ability is being carried out: the
    /// watcher and the panel take it from there that nothing else can be used.
    #[test]
    fn the_question_belongs_to_the_ability() {
        let placed = |g: &mut GameState, u: u64| {
            let paid = g.new_card("T-G2", 0, "damage");
            g.cards.get_mut(&paid).unwrap().face_up = true;
            g.emit(EventData { name: "placed".into(), card: Some(u), player: Some(0), ..Default::default() });
            g.check_timing()
        };
        let text = "[AUTO]:When this unit is placed on (RC), COST [Counter-Blast 1], and draw a card.";
        // the player closes the game at the question
        let (mut g, u) = with_card(text, "FL");
        let (answers, rx) = std::sync::mpsc::channel();
        drop(answers);
        g.rx = Some(rx);
        assert_eq!((g.kind_now, g.pending.len()), (None, 0));
        assert!(placed(&mut g, u).is_err(), "asked: {:?}", g.log_lines.last());
        assert_eq!((g.kind_now, g.pending.len()), (Some(crate::cards::AbilityKind::Auto), 0));
        // and once it is done, the table is open again
        let (mut g, u) = with_card(text, "FL");
        let hand = g.players[0].hand.len();
        assert!(placed(&mut g, u).is_ok());
        assert_eq!((g.kind_now, g.players[0].hand.len()), (None, hand + 1));
    }

    /// A narrow button cuts off what comes last, and the shield is what a player looks for.
    #[test]
    fn guard_buttons_begin_with_the_shield() {
        let mut g = seeker_table();
        for (id, name, shield) in [("T-HE", "Healer", 15000), ("T-PG", "Old Perfect Guard", 0)] {
            g.cards_db().insert(id.into(), CardDef::from_record(CardDataRecord { shield, sentinel: shield == 0, ..rec(id, name, 0, 5000, "") }));
            g.new_card(id, 1, "hand");
        }
        g.cards_db().insert("T-IN".into(), CardDef::from_record(CardDataRecord { shield: 5000, skill: Some(crate::cards::SkillIcon::Intercept), ..rec("T-IN", "Interceptor", 2, 9000, "") }));
        put(&mut g, 1, "T-IN", "FL");
        let (a, v) = (g.vanguard(0).unwrap(), g.vanguard(1).unwrap());
        fight(&mut g, a, v);
        let labels: Vec<String> = g.guard_options(1).into_iter().filter(|o| o.kind != "end").map(|o| o.label).collect();
        assert_eq!(labels, ["Guard +15000: Healer", "Guard +0: Old Perfect Guard", "Intercept +5000: Interceptor"]);
    }

    #[test]
    fn half_a_continuous_ability_still_works() {
        let (g, u) = with_card("[CONT](RC):This unit gets [Power]+5000. When the moon is blue, this unit gets [Power]+90000.", "FL");
        assert_eq!(g.power_of(u, false), g.cards[&u].def.power + 5000);
        assert!(g.cards[&u].def.abilities[0].manual_note.as_deref().is_some_and(|n| n.contains("moon")), "the rest is told to the player");
    }

    #[test]
    fn a_greater_bonus_counts_the_same_things() {
        let (mut g, u) = with_card("[CONT](VC/RC):This unit gets [Power]+5000 for every two cards in your soul. If your soul has four or more cards, it gets [Power]+10000 instead of +5000.", "FL");
        let base = g.cards[&u].def.power;
        g.players[0].soul.clear();
        for _ in 0..2 { g.new_card("T-G2", 0, "soul"); }
        assert_eq!(g.power_of(u, false), base + 5000);
        for _ in 0..4 { g.new_card("T-G2", 0, "soul"); }
        assert_eq!(g.power_of(u, false), base + 30000);
    }

    #[test]
    fn shield_for_all_units_reaches_the_guardians() {
        let (mut g, _) = with_card("[CONT](RC):All of your units get [Shield]+5000.", "FL");
        let mine = g.new_card("T-G2", 0, "hand");
        g.move_card(mine, "field", Some("GC"), Some(true), false, false, false);
        let theirs = g.new_card("T-G2", 1, "hand");
        g.move_card(theirs, "field", Some("GC"), Some(true), false, false, false);
        assert_eq!(g.shield_of(mine), g.cards[&mine].def.shield + 5000);
        assert_eq!(g.shield_of(theirs), g.cards[&theirs].def.shield);
    }

    #[test]
    fn conditions_about_earlier_this_turn() {
        let (mut g, u) = with_card("[CONT](RC):If your other rear-guard was retired this turn, this unit gets [Power]+5000.", "FL");
        let base = g.cards[&u].def.power;
        let other = put(&mut g, 0, "T-G2", "BL");
        assert_eq!(g.power_of(u, false), base);
        g.retire_unit(other);
        assert_eq!(g.power_of(u, false), base + 5000);
        g.past.clear();
        assert_eq!(g.power_of(u, false), base, "only for that turn");
    }

    /// A battle of `a` against `t`, as far as conditions look at it.
    fn fight(g: &mut GameState, a: u64, t: u64) {
        g.battles += 1;
        g.battle = Some(crate::engine::state::BattleState { attacker: a, targets: vec![t], booster: None, left: Default::default(), no_hit: Default::default(), guard_min: 1, checked: vec![], guard_ban: vec![], guard_for: Default::default(), guard_grade_limit: None, no_sentinels: false, no_intercept: false, hit: None, drives: 0 });
        g.at_phase("battle");
        auto_hit(g, "attack", a, t);
    }

    #[test]
    fn conditions_about_battles_and_attacks() {
        let nth = |n: usize| move |g: &mut GameState, u: u64| { g.battles = n - 1; let v = g.vanguard(1).unwrap(); fight(g, u, v) };
        let boosted_power = |p: i64| move |g: &mut GameState, u: u64| {
            let (a, v) = (g.vanguard(1).unwrap(), g.vanguard(0).unwrap());
            g.turn_player = 1;
            g.add_mods(a, &crate::cards::StatMods { power: p, ..Default::default() }, crate::cards::Duration::Turn);
            fight(g, a, v);
            g.move_card(u, "hand", None, Some(true), false, false, false);
            g.call_to_gc(0, u, false);
        };
        const FIRST: &str = "When this unit attacks, if it is the first or second battle of this turn";
        const FOURTH: &str = "When this unit attacks, if it is the fourth battle or more of this turn";
        const POWER: &str = "When this unit is put on (GC), if your opponent's attacking unit's [Power] is 20000 or greater";
        const TWICE: &str = "When this unit is put on (GC), if your opponent's attacking unit has attacked two or more times this turn";
        const STOOD: &str = "When this unit attacks, if your rear-guard did not [Stand] this battle phase";
        play_out(&[
            (FIRST, "FL", &nth(1), 1),
            (FIRST, "FL", &nth(2), 1),
            (FIRST, "FL", &nth(3), 0),
            (FOURTH, "FL", &nth(3), 0),
            (FOURTH, "FL", &nth(5), 1),
            (POWER, "FL", &boosted_power(0), 0),
            (POWER, "FL", &boosted_power(20000), 1),
            (TWICE, "FL", &boosted_power(0), 0),
            (TWICE, "FL", &|g, u| { let (a, v) = (g.vanguard(1).unwrap(), g.vanguard(0).unwrap()); g.turn_player = 1; fight(g, a, v); boosted_power(0)(g, u) }, 1),
            (STOOD, "FL", &nth(1), 1),
            (STOOD, "FL", &|g, u| { let b = put(g, 0, "T-YM", "BL"); g.at_phase("battle"); g.emit(EventData { name: "stood".into(), card: Some(b), ..Default::default() }); nth(1)(g, u) }, 0),
            // a stand in the main phase does not count for "this battle phase"
            (STOOD, "FL", &|g, u| { let b = put(g, 0, "T-YM", "BL"); g.emit(EventData { name: "stood".into(), card: Some(b), ..Default::default() }); nth(1)(g, u) }, 1),
        ]);
    }

    #[test]
    fn conditions_about_the_guard() {
        // `guard`: which cards go to (GC), from hand or by intercepting
        let end = |hand: bool, rear: bool| move |g: &mut GameState, u: u64| {
            let v = g.vanguard(1).unwrap();
            fight(g, u, v);
            if hand { let c = g.new_card("T-YM", 1, "hand"); g.call_to_gc(1, c, false); }
            if rear { let c = put(g, 1, "T-YM", "FL"); g.move_card(c, "field", Some("GC"), Some(true), false, false, false); }
            auto_hit(g, "battle_end", u, v);
        };
        const NONE: &str = "At the end of the battle this unit attacked, if no cards were put on (GC) for that battle";
        const CALLED: &str = "At the end of the battle this unit attacked, if no guardians were called for that battle";
        play_out(&[
            (NONE, "FL", &end(false, false), 1),
            (NONE, "FL", &end(true, false), 0),
            (NONE, "FL", &end(false, true), 0),
            (CALLED, "FL", &end(true, false), 0),
            (CALLED, "FL", &end(false, true), 1),
        ]);
    }

    #[test]
    fn conditions_about_cards_and_places() {
        let soul = |ids: &'static [&'static str]| move |g: &mut GameState, u: u64| { g.players[0].soul.clear(); for i in ids { g.new_card(i, 0, "soul"); } let v = g.vanguard(1).unwrap(); fight(g, u, v) };
        const GRADES: &str = "When this unit attacks, if there are cards of three or more different grades in your soul";
        const NAMED: &str = "When this unit attacks, if \"Plain Two\" is in your soul";
        const RESTED: &str = "When this unit attacks, if all of your units are [Rest]";
        const EITHER: &str = "When this unit attacks, if you have a \"Plain Three\" on your (VC) or in your soul";
        play_out(&[
            (GRADES, "FL", &soul(&["T-YM", "T-G2", "T-G3"]), 1),
            (GRADES, "FL", &soul(&["T-YM", "T-G2", "T-G2"]), 0),
            (NAMED, "FL", &soul(&["T-YM", "T-G2"]), 1),
            (NAMED, "FL", &soul(&["T-YM"]), 0),
            (EITHER, "FL", &soul(&["T-G3"]), 1),
            (EITHER, "FL", &soul(&["T-G2"]), 0),
            (RESTED, "FL", &|g, u| { for p in [u, g.vanguard(0).unwrap()] { g.set_rest(p, true); } soul(&[])(g, u) }, 1),
            (RESTED, "FL", &|g, u| { g.set_rest(u, true); soul(&[])(g, u) }, 0),
        ]);
    }

    /// Run the first ability of a unit with this text on that circle; `before` sets the table.
    fn used(text: &str, circle: &str, before: impl Fn(&mut GameState, u64)) -> (GameState, u64) {
        let (mut g, u) = with_card(text, circle);
        assert_eq!(g.cards[&u].def.abilities.len(), 1, "{}", text);
        assert!(g.cards[&u].def.abilities[0].manual_note.is_none(), "{}: {:?}", text, g.cards[&u].def.abilities[0].manual_note);
        before(&mut g, u);
        let _ = g.activate_ability(0, u, 0);
        let _ = g.check_timing();
        (g, u)
    }

    #[test]
    fn one_way_or_the_other() {
        const T: &str = "[ACT](RC):Reveal the top card of your deck. If the revealed card is a grade 1 or less unit card, call it to (RC), and if it is not, put it into your hand.";
        for (id, zone) in [("T-YM", "field"), ("T-G3", "hand")] {
            let top = std::cell::Cell::new(0);
            let (g, _) = used(T, "FL", |g, _| top.set(g.new_card(id, 0, "deck")));
            assert_eq!(g.cards[&top.get()].zone, zone, "{:#?}", g.log_lines);
        }
        // the sentence in front of a list is no choice of its own
        let (abs, _) = textparse::compile("[ACT](RC):[COST][Counter-Blast 1], and perform one of the following. This unit gets [Power]+5000 until end of turn.\n・Draw a card.\n・Counter-Charge 1.");
        assert!(abs[0].manual_note.is_none());
    }

    #[test]
    fn to_the_hand_instead_of_the_field() {
        const T: &str = "[ACT](RC):Choose a grade 1 or less unit card from your drop, and call it to (RC). If you have a vanguard with \"Seeker\" in its card name, reveal it and put it into hand instead of calling it.";
        for (vg, zone) in [("T-TS", "hand"), ("T-G3", "field")] {
            let it = std::cell::Cell::new(0);
            let (g, _) = used(T, "FL", |g, _| { let v = g.vanguard(0).unwrap(); g.move_card(v, "bind", None, Some(true), false, false, false); put(g, 0, vg, "VC"); it.set(g.new_card("T-YM", 0, "drop")); });
            assert_eq!(g.cards[&it.get()].zone, zone);
        }
    }

    #[test]
    fn a_cradle_marker_takes_everything() {
        let their = std::cell::Cell::new(0);
        let (mut g, _) = used("[ACT](RC):Choose one of your opponent's rear-guards without a Cradle marker, and put a Cradle marker on it.", "FL", |g, _| their.set(put(g, 1, "T-YM", "FL")));
        let t = their.get();
        assert_eq!(g.power_of(t, false), 0);
        assert!(!g.has_boost(t));
        assert!(!watcher::check(&g, 1, t, 0, &EventData::default()).is_empty(), "its ACT ability is gone");
        // when it is retired, the player who put the marker searches for its grade
        let one = g.new_card("T-YM", 0, "deck");
        g.retire_unit(t);
        let left = g.players[0].deck.contains(&one);
        assert!(left || g.players[0].hand.contains(&one));
        assert!(g.log_lines.iter().any(|l| l.contains("Cradle")) || left);
    }

    #[test]
    fn what_a_player_cannot_do_for_a_turn() {
        let (mut g, _) = used("[ACT](RC):Draw a card, and you cannot normal ride during that ride phase.", "FL", |_, _| {});
        g.new_card("T-G3", 0, "hand");
        assert!(g.ride_options(0).is_empty());
        g.players[0].fight_used.retain(|k| !k.starts_with("turn:"));
        g.players[0].rode_this_turn = false;
        assert!(!g.ride_options(0).is_empty());
        // Soul-Charge by a card's ability, one more
        let (mut g, u) = used("[ACT](RC):Until end of turn, when you would [Soul-Charge] by your card's ability, increase that number by ①.", "FL", |_, _| {});
        assert!(g.players[0].fight_used.contains("turn:soul+1"));
        let n = g.players[0].soul.len();
        g.cards.get_mut(&u).unwrap().def = CardDef::from_record(rec("T-Y", "Other", 1, 5000, "[ACT](RC):[Soul-Charge 2].")).into();
        let _ = g.activate_ability(0, u, 0);
        assert_eq!(g.players[0].soul.len(), n + 3);
    }

    #[test]
    fn declared_cards_are_compared() {
        for (id, more) in [("T-G2", 1), ("T-G3", 0)] {
            let (g, _) = used("[ACT](RC):Declare a card name, and reveal the top card of your deck. If the revealed card is the card you declared, Soul-Charge 1.", "FL", |g, _| { g.players[0].deck.clear(); for _ in 0..4 { g.new_card("T-G2", 0, "deck"); } g.new_card(id, 0, "deck"); });
            let names = g.declared == g.db.cards[id].name;
            assert_eq!(g.players[0].soul.len(), usize::from(names), "{} {} {}", id, g.declared, more);
        }
    }

    #[test]
    fn cards_from_outside_the_decks_hear_their_timing() {
        // no other card of this match asks for the beginning of the main phase
        let (mut g, _) = with_card("", "FL");
        g.turn_player = 0;
        let u = g.create_pseudo(0, "Gripho Eschatologui", "order").unwrap();
        g.emit(EventData { name: "main_phase".into(), player: Some(0), ..Default::default() });
        assert!(g.pending.iter().any(|x| x.card_uid == u), "{:?}", g.cards[&u].def.abilities);
    }

    #[test]
    fn where_attacks_may_go() {
        let back = |t: &str| { let (mut g, u) = with_card(t, "BL"); put(&mut g, 1, "T-YM", "FL"); g.hears.insert("cont:@".into()); let v = g.vanguard(1).unwrap(); let x = g.attack_targets(0, u); (x.contains(&v), x.len()) };
        assert_eq!(back("[CONT](RC):This unit can attack from the back row."), (true, 2));
        assert_eq!(back("[CONT](RC):This unit can attack your opponent's front row rear-guards from the back row."), (false, 1));
        let (mut g, u) = with_card("[CONT](RC):This unit cannot be attacked by your opponent's rear-guards.", "FL");
        let rear = put(&mut g, 1, "T-YM", "FL");
        let vg = g.vanguard(1).unwrap();
        assert!(!g.attack_targets(1, rear).contains(&u) && g.attack_targets(1, vg).contains(&u));
    }

    #[test]
    fn tickets_and_tokens_of_the_card_list() {
        let (g, _) = used("[ACT](RC):Put a Persona Shield ticket into hand.", "FL", |_, _| {});
        let t = *g.players[0].hand.last().unwrap();
        assert_eq!((g.cards[&t].def.name.as_str(), g.cards[&t].def.pseudo.as_deref()), ("Persona Shield", Some("ticket")));
        assert!(crate::cards::effects::list(&g, 0, crate::cards::effects::Zone::Hand, &Default::default(), t).iter().all(|u| *u != t), "it is not discarded in its own turn");
        let (g, _) = used("[ACT](RC):Call an Evil Decoy token to (RC).", "FL", |_, _| {});
        let d = g.units_in(0, "RC").into_iter().find(|u| g.cards[u].def.name == "Evil Decoy").expect("called");
        assert!(g.has_flag(d, "no_attack") && g.has_flag(d, "back_intercept"));
    }

    #[test]
    fn over_triggers_do_their_own_effect_too() {
        let t = "[Over Trigger]\nAdditional Effect - Draw two cards.";
        assert!(CardDef::from_record(CardDataRecord { trigger: None, ..rec("T-O", "Over", 0, 5000, t) }).over_effect.is_some());
    }

    /// The additional effects of over triggers, revealed by the vanguard's drive check.
    #[test]
    fn over_triggers_finish_their_work() {
        const RULES: &str = "(You may only have one [Over] in a deck. When revealed as a trigger, remove that card, draw a card, choose one of your units, and it gets [Power] +100 Million until end of turn! If revealed during drive check, activate its additional effect!)<br>Additional Effect - ";
        let table = |effect: &str| {
            let text = crate::scraper::clean_text(&format!("{RULES}{effect}"));
            let mut g = seeker_table();
            let card = CardDef::from_record(CardDataRecord { trigger: Some(TriggerType::Over), ..rec("T-O", "Over", 0, 5000, &text) });
            let rep = card.text_report.clone().unwrap();
            assert_eq!(rep.partial + rep.none, 0, "{effect}: {:?}", rep.notes);
            g.cards_db().insert("T-O".into(), card);
            for id in ["T-G2", "T-G3"] { g.cards_db().get_mut(id).unwrap().race = "Human/Noble".into(); }
            g.at_phase("battle");
            for (p, id, c) in [(0, "T-G2", "FL"), (0, "T-BB", "FR"), (1, "T-G2", "FL")] { put(&mut g, p, id, c); }
            g.new_card("T-O", 0, "deck");
            g
        };
        let drives = |g: &GameState| g.log_lines.iter().filter(|l| l.contains("drive check:")).count();
        // DZ-BT07/023EN: rear-guards check, too, until the end of the turn
        let mut g = table("Until end of turn, you also perform drive checks for the battles your rear-guards attack!");
        let (v, r) = (g.vanguard(0).unwrap(), g.players[0].circles["FL"]);
        let _ = g.do_battle(0, r);
        assert_eq!(drives(&g), 0);
        g.set_rest(r, false);
        let _ = g.do_battle(0, v);
        let n = drives(&g);
        assert_eq!(n as i32, g.drive_of(v));
        let _ = g.do_battle(0, r);
        assert_eq!(drives(&g), n + 1, "{:#?}", g.log_lines);
        let _ = g.end_phase(0);
        assert!(!g.has_flag(r, "drive_checks"));
        // DZ-BT07/026EN: four open (RC) and the (GC) make two cards, and nobody is left
        let mut g = table("Draw up to one card for every two of your opponent's open circles in total of their (RC) and (GC). Retire all of your opponent's rear-guards and guardians.");
        let had = g.players[0].hand.len();
        let _ = g.drive_check(0);
        assert_eq!(g.players[0].hand.len(), had + 1 + 2, "with the over trigger's own card: {:#?}", g.log_lines);
        assert!(g.units_in(1, "RC").is_empty());
        // DZ-BT09/EX33EN: five of the vanguard's race with different names
        let mut g = table("Choose five normal units from your drop with the same race as your vanguard and different card names, and put them into hand.");
        for v in g.units_in(0, "VC") { g.move_card(v, "soul", None, None, false, false, false); }
        put(&mut g, 0, "T-G3", "VC");
        for n in 0..7 {
            let mut c = CardDef::from_record(rec(&format!("T-N{n}"), &format!("Number {}", n.min(5)), 1, 5000, ""));
            c.race = if n == 0 { "Elf".into() } else { "Noble".into() };
            g.cards_db().insert(c.id.clone(), c);
            g.new_card(&format!("T-N{n}"), 0, "drop");
        }
        let had = g.players[0].hand.len();
        let _ = g.drive_check(0);
        let got: Vec<String> = g.players[0].hand[had..].iter().map(|u| g.cards[u].def.name.clone()).filter(|n| n.starts_with("Number")).collect();
        assert!(got.len() == 5 && !got.contains(&"Number 0".to_string()), "{got:?} {:#?}", g.log_lines);
        // D-SD01/010EN and D-PR/168EN are printed with a slip
        for t in ["[Power] Trigger +100 Million", "Power@+100 Million"] {
            let mut g = table(&format!("Choose one of your units, and it gets {t} until end of turn!"));
            let _ = g.drive_check(0);
            let sum: i64 = g.units_in(0, "field").iter().map(|u| g.power_of(*u, false)).sum();
            assert!(sum > 200_000_000, "{sum}");
        }
    }

    /// An attack on several units is one on each of them, whichever was chosen first. Effects can
    /// keep a unit out of it, the rules about rows cannot (10.4.1.8).
    #[test]
    fn an_attack_on_several_units() {
        const ALL: &str = "[CONT](RC):This unit can attack your opponent's front row rear-guards from the back row.\n[CONT](RC):This unit battles all of your opponent's front row units in one attack.\n[AUTO](RC):When this unit attacks a vanguard, draw a card.";
        for (more, reached) in [("", true), ("\n[CONT](RC):This unit cannot attack vanguards.", false)] {
            let mut g = seeker_table();
            let c = CardDef::from_record(rec("T-ALL", "Test Unit", 2, 40000, &format!("{ALL}{more}")));
            assert!(c.abilities.iter().all(|a| a.manual_note.is_none()), "{:?}", c.abilities);
            g.hear(&c.abilities);
            g.cards_db().insert("T-ALL".into(), c);
            let a = put(&mut g, 0, "T-ALL", "BL");
            let r = put(&mut g, 1, "T-G2", "FL");
            g.players[1].hand.clear();
            g.at_phase("battle");
            let (hand, damage) = (g.players[0].hand.len(), g.players[1].damage.len());
            let _ = g.do_battle(0, a);
            assert_eq!(g.zone_of(r), "drop", "{:#?}", g.log_lines);
            assert_eq!((g.players[0].hand.len() - hand, g.players[1].damage.len() - damage), if reached { (1, 1) } else { (0, 0) }, "{more}: {:#?}", g.log_lines);
        }
    }

    /// All attacked units are compared before the damage check (10.7.1.2): the power of a trigger
    /// that is revealed there comes too late for them. And a unit that has left does not take the
    /// guard step from the others.
    #[test]
    fn attacked_units_are_compared_at_once() {
        const ALL: &str = "[CONT](RC):This unit battles all of your opponent's front row units in one attack.";
        let mut g = seeker_table();
        g.cards_db().insert("T-DT".into(), CardDef::from_record(CardDataRecord { trigger: Some(TriggerType::Draw), ..rec("T-DT", "Draw Trigger", 0, 5000, "") }));
        let c = CardDef::from_record(rec("T-ALL", "Test Unit", 2, 13000, ALL));
        g.hear(&c.abilities);
        g.cards_db().insert("T-ALL".into(), c);
        let a = put(&mut g, 1, "T-ALL", "FL");
        let r = put(&mut g, 0, "T-G2", "FL");
        g.players[0].hand.clear();
        g.new_card("T-DT", 0, "deck");
        g.turn_player = 1; g.at_phase("battle");
        // player 0 has nothing to guard with, and gives the power of the trigger to the rear-guard
        let (tx, rx) = std::sync::mpsc::channel();
        let which = g.units_in(0, "field").iter().position(|u| *u == r).unwrap();
        for (seq, i) in (g.seq..g.seq + 10).flat_map(|s| [(s, which), (s, 0)]) { tx.send(crate::engine::protocol::DecisionAnswer::Indices { seq, indices: vec![i], circle: None }).unwrap(); }
        g.rx = Some(rx);
        assert!(g.do_battle(1, a).is_ok());
        assert!(g.power_of(r, false) == 9000 && g.log_lines.iter().any(|l| l.contains("Plain Two gets power +10000")), "{:#?}", g.log_lines);
        assert_eq!((g.players[0].damage.len(), g.zone_of(r)), (1, "drop"), "{:#?}", g.log_lines);

        let mut g = seeker_table();
        let c = CardDef::from_record(rec("T-ALL", "Test Unit", 2, 13000, &format!("{ALL}\n[AUTO](RC):When this unit attacks, choose one of your opponent's rear-guards, and retire it.")));
        g.hear(&c.abilities);
        g.cards_db().insert("T-ALL".into(), c);
        let a = put(&mut g, 1, "T-ALL", "FL");
        for cn in ["FL", "FR"] { put(&mut g, 0, "T-G2", cn); }
        g.turn_player = 1; g.at_phase("battle");
        // the vanguard would come first, so it is taken out of the row
        let v = g.vanguard(0).unwrap();
        g.add_mods(v, &crate::cards::StatMods { flags: vec!["no_target".into()], ..Default::default() }, crate::cards::Duration::Turn);
        // nobody answers for player 0: the game stops at the first question to that player
        let (tx, rx) = std::sync::mpsc::channel();
        drop(tx);
        g.rx = Some(rx);
        assert!(g.do_battle(1, a).is_err());
        assert!(g.log_lines.iter().any(|l| l.contains("Plain Two is retired")), "{:#?}", g.log_lines);
        assert_eq!((g.phase.as_str(), g.main_target()), ("guard", g.units_in(0, "RC").first().copied()), "the other one can be guarded");
    }

    /// A unit attacks, boosts and is attacked only as long as it stays on its circle (7.47.1.2,
    /// 10.4.1.5.1, 10.4.1.9). Without one of the two there is no hit (10.7.1.2.1).
    #[test]
    fn who_leaves_the_circle_leaves_the_battle() {
        const DRAW: &str = "\n[AUTO]:When this unit's attack hits, draw a card.";
        for (text, at_vanguard, hits) in [
            ("[AUTO](RC):When this unit attacks, draw a card.", true, true),
            ("[AUTO](RC):When this unit attacks, retire this unit.", true, false),
            ("[AUTO](RC):When this unit attacks, return this unit to your hand.", true, false),
            ("[AUTO](RC):When this unit attacks, move this unit to an open (RC).", true, false),
            ("[AUTO](RC):When this unit attacks, draw a card.", false, true),
            ("[AUTO](RC):When this unit attacks, choose one of your opponent's rear-guards, and retire it.", false, false),
            ("[AUTO](RC):When this unit attacks, choose one of your opponent's rear-guards, and move it to an open (RC).", false, false),
        ] {
            let mut g = seeker_table();
            let c = CardDef::from_record(rec("T-AT", "Attacker", 2, 20000, &format!("{text}{DRAW}")));
            assert!(c.abilities.iter().all(|a| a.manual_note.is_none()), "{:?}", c.abilities);
            g.hear(&c.abilities);
            g.cards_db().insert("T-AT".into(), c);
            let a = put(&mut g, 0, "T-AT", "FL");
            let r = if at_vanguard { None } else { Some(put(&mut g, 1, "T-G2", "FL")) };
            // the vanguard is no choice when the rear-guard is to be attacked
            if !at_vanguard { let v = g.vanguard(1).unwrap(); g.add_mods(v, &crate::cards::StatMods { flags: vec!["no_target".into()], ..Default::default() }, crate::cards::Duration::Turn); }
            g.players[1].hand.clear();
            g.at_phase("battle");
            let _ = g.do_battle(0, a);
            let drew = g.log_lines.iter().filter(|l| l.contains("this unit's attack hits")).count();
            assert_eq!((g.log_lines.iter().any(|l| l.contains("HIT!")), drew > 0, g.players[1].damage.len()), (hits, hits, usize::from(hits && at_vanguard)), "{text}: {:#?}", g.log_lines);
            assert_eq!(g.log_lines.iter().any(|l| l.contains("no longer in this battle")), !hits, "{text}: {:#?}", g.log_lines);
            // one that only moved away is not retired
            if let Some(r) = r { assert_eq!(g.zone_of(r), if text.contains("move it") { "RC" } else { "drop" }, "{text}: {:#?}", g.log_lines); }
        }

        // the booster goes back to the hand and comes again: it stands, and boosts no more (G-CB07/025EN)
        let mut g = seeker_table();
        let friend = CardDef::from_record(CardDataRecord { skill: Some(crate::cards::SkillIcon::Boost), ..rec("T-RF", "Friend", 1, 7000, "[AUTO](RC): When your vanguard with \"Seeker\" in its card name attacks, you may return this unit to your hand. If you do, call this unit to (RC).") });
        g.hear(&friend.abilities);
        g.cards_db().insert("T-RF".into(), friend);
        let f = put(&mut g, 0, "T-RF", "BC");
        g.players[1].hand.clear();
        g.at_phase("battle");
        let v = g.vanguard(0).unwrap();
        let _ = g.do_battle(0, v);
        assert!(g.log_lines.iter().any(|l| l.contains("Friend boosts (+7000)")), "{:#?}", g.log_lines);
        assert!(g.zone_of(f) == "RC" && !g.cards[&f].rest, "{:#?}", g.log_lines);
        let fight = g.log_lines.iter().find(|l| l.contains(" vs ")).cloned().unwrap_or_default();
        // (11000 and 2000 of its own ability)
        assert!(fight.contains("Seeker, Thing Saver Dragon (13000)"), "{fight}: {:#?}", g.log_lines);
    }

    /// "Even if the unit being attacked is removed, drive checks and abilities that activate at the
    /// end of battle are performed" (D-LBT01/069EN): the battle goes on, but nothing is hit and
    /// nothing is left to guard (13.4.1).
    #[test]
    fn the_attacked_unit_goes_back_to_the_hand() {
        let mut g = seeker_table();
        let c = CardDef::from_record(rec("T-EG", "Guard", 1, 8000, "[AUTO]:When this unit is put on (GC), choose up to one of your rear-guards with \"Earnescorrect\" in its card name, and return it to your hand."));
        g.hear(&c.abilities);
        g.cards_db().insert("T-EG".into(), c);
        g.cards_db().insert("T-EC".into(), CardDef::from_record(rec("T-EC", "Earnescorrect Member", 2, 10000, "")));
        for _ in 0..5 { g.new_card("T-G2", 1, "deck"); }
        let r = put(&mut g, 0, "T-EC", "FL");
        g.players[0].hand.clear();
        let guard = g.new_card("T-EG", 0, "hand");
        g.turn_player = 1; g.at_phase("battle");
        let own = g.vanguard(0).unwrap();
        g.add_mods(own, &crate::cards::StatMods { flags: vec!["no_target".into()], ..Default::default() }, crate::cards::Duration::Turn);
        // player 0 always takes the first answer: guards, and takes the attacked unit back
        let (tx, rx) = std::sync::mpsc::channel();
        for seq in g.seq..g.seq + 10 { tx.send(crate::engine::protocol::DecisionAnswer::Indices { seq, indices: vec![0], circle: None }).unwrap(); }
        g.rx = Some(rx);
        let v = g.vanguard(1).unwrap();
        assert!(g.do_battle(1, v).is_ok(), "{:#?}", g.log_lines);
        assert_eq!((g.zone_of(r), g.zone_of(guard)), ("hand", "drop"), "{:#?}", g.log_lines);
        let l = |x: &str| g.log_lines.iter().any(|l| l.contains(x));
        assert!(l("is no longer in this battle") && l("drive check") && !l("HIT!"), "{:#?}", g.log_lines);

        // guardians go to the drop zone as soon as no unit is attacked any more, not before
        let mut g = seeker_table();
        g.turn_player = 1; g.at_phase("battle");
        let (a, b, v) = (put(&mut g, 0, "T-G2", "FL"), put(&mut g, 0, "T-G2", "FR"), g.vanguard(1).unwrap());
        g.battle = Some(crate::engine::state::BattleState { attacker: v, targets: vec![a, b], booster: None, left: Default::default(), no_hit: Default::default(), guard_min: 1, checked: vec![], guard_ban: vec![], guard_for: Default::default(), guard_grade_limit: None, no_sentinels: false, no_intercept: false, hit: None, drives: 0 });
        let guard = g.new_card("T-G2", 0, "hand");
        g.call_to_gc(0, guard, true);
        for (gone, zone) in [(None, "GC"), (Some(a), "GC"), (Some(b), "drop")] {
            if let Some(u) = gone { g.move_card(u, "hand", None, Some(true), false, false, false); }
            assert!(g.check_timing().is_ok());
            assert_eq!(g.zone_of(guard), zone, "{gone:?}: {:#?}", g.log_lines);
        }
    }

    /// The attack step begins with the decision to attack: without a possible attack its abilities
    /// do nothing (10.3.2), and a unit that they bring can be the one that attacks (10.4.1.3).
    #[test]
    fn the_attack_step_begins_with_an_attack() {
        use crate::engine::bot::think::Stage;
        let table = |text: &str, zone: &str| -> (GameState, u64) {
            let mut g = seeker_table();
            let c = CardDef::from_record(rec("T-AS", "Early Bird", 1, 20000, text));
            assert!(c.abilities.iter().all(|a| a.manual_note.is_none()), "{:?}", c.abilities);
            g.hear(&c.abilities);
            g.cards_db().insert("T-AS".into(), c);
            let u = if zone == "soul" { g.new_card("T-AS", 0, "soul") } else { put(&mut g, 0, "T-AS", zone) };
            for _ in 0..2 { g.new_card("T-G2", 0, "damage"); }
            g.players[1].hand.clear();
            g.at_phase("battle");
            (g, u)
        };
        // G-CHB02/033EN
        let text = "[AUTO](RC):[Put this unit into your soul] At the beginning of your attack step, you may pay the cost. If you do, [Counter-Charge 1].";
        for attack in [false, true] {
            let (mut g, u) = table(text, "BL");
            let d = g.players[0].damage[0];
            g.cards.get_mut(&d).unwrap().face_up = false;
            let v = g.vanguard(0).unwrap();
            g.set_rest(v, !attack);
            let _ = g.go_on(Stage::Battle);
            assert_eq!((g.zone_of(u), g.cards[&d].face_up), if attack { ("soul", true) } else { ("RC", false) }, "{attack}: {:#?}", g.log_lines);
        }
        // like D-PV01/199EN: it comes out of the soul and is chosen as the attacking unit
        let (mut g, u) = table("[AUTO](Soul)[1/turn]:At the beginning of your attack step, you may call this card to (RC).", "soul");
        // player 0 always takes the first answer: attacks, calls the unit to the front row, chooses it
        let first_answers = |g: &mut GameState, n: u64| {
            let (tx, rx) = std::sync::mpsc::channel();
            for seq in g.seq + 1..=g.seq + n { tx.send(crate::engine::protocol::DecisionAnswer::Indices { seq, indices: vec![0], circle: None }).unwrap(); }
            g.rx = Some(rx);
        };
        first_answers(&mut g, 4);
        let _ = g.go_on(Stage::Battle);
        assert_eq!(g.zone_of(u), "RC", "{:#?}", g.log_lines);
        let first = g.log_lines.iter().find(|l| l.contains(" attacks ")).cloned().unwrap_or_default();
        assert!(first.contains("Early Bird attacks"), "{first}: {:#?}", g.log_lines);
        // where nothing has changed, the unit is not asked for again
        let (mut g, _) = table(text, "BL");
        let v = g.vanguard(0).unwrap();
        first_answers(&mut g, 2);
        let _ = g.go_on(Stage::Battle);
        assert!(g.log_lines.iter().any(|l| l.contains("attacks ")) && g.cards[&v].rest, "{:#?}", g.log_lines);
    }

    /// Every ability that waits for the end of a battle or a turn goes off once, also that of a unit
    /// that comes only then (10.8.1.3, 9.11.10). Locked cards are back before that (9.11.3).
    #[test]
    fn late_comers_hear_the_end() {
        let table = |first: &str, second: &str| -> (GameState, u64, u64) {
            let mut g = seeker_table();
            for (id, name, text) in [("T-1ST", "First", first), ("T-2ND", "Second", second)] {
                let c = CardDef::from_record(rec(id, name, 2, 20000, text));
                assert!(c.abilities.iter().all(|a| a.manual_note.is_none()), "{:?}", c.abilities);
                g.hear(&c.abilities);
                g.cards_db().insert(id.into(), c);
            }
            for p in 0..2 { g.players[p].hand.clear(); }
            let a = put(&mut g, 0, "T-1ST", "FL");
            let b = g.new_card("T-2ND", 0, "hand");
            (g, a, b)
        };
        let times = |g: &GameState, name: &str| g.log_lines.iter().filter(|l| l.starts_with(&format!("[AUTO] {name}:"))).count();
        let (mut g, a, b) = table("[AUTO](RC):At the end of the battle that this unit attacked, choose a card from your hand, and call it to (RC).", "[AUTO](RC):At the end of the battle that your other rear-guard attacked, draw a card.");
        g.at_phase("battle");
        let _ = g.do_battle(0, a);
        assert_eq!((g.zone_of(b), times(&g, "First"), times(&g, "Second"), g.players[0].hand.len()), ("RC", 1, 1, 1), "{:#?}", g.log_lines);

        let (mut g, _, b) = table("[AUTO](RC):At the end of your turn, choose a card from your hand, and call it to (RC).", "[AUTO](RC):At the end of your turn, draw a card.");
        let _ = g.end_phase(0);
        assert_eq!((g.zone_of(b), times(&g, "First"), times(&g, "Second"), g.players[0].hand.len()), ("RC", 1, 1, 1), "{:#?}", g.log_lines);

        let (mut g, a, _) = table("[AUTO](RC):At the end of your turn, draw a card.", "");
        g.lock(a, false);
        assert_eq!(g.zone_of(a), "locked");
        let _ = g.end_phase(0);
        assert_eq!((g.zone_of(a), times(&g, "First")), ("RC", 1), "{:#?}", g.log_lines);
    }

    /// Another unit is attacked instead (10.1.5): DZ-BT01/EX01EN and BT15/032EN.
    #[test]
    fn the_attack_goes_to_another_unit() {
        let table = |vg: CardDataRecord, others: Vec<CardDataRecord>| -> (GameState, u64) {
            let mut g = seeker_table();
            let old = g.vanguard(1).unwrap();
            g.move_card(old, "soul", None, None, false, false, false);
            for r in std::iter::once(&vg).chain(&others) {
                let c = CardDef::from_record(r.clone());
                assert!(c.abilities.iter().all(|a| a.manual_note.is_none()) && c.text_report.as_ref().is_none_or(|t| t.partial + t.none == 0), "{:?}", c.text_report);
                g.hear(&c.abilities);
                g.cards_db().insert(r.id.clone(), c);
            }
            put(&mut g, 1, &vg.id, "VC");
            g.players[1].hand.clear();
            g.cards_db().insert("T-AT".into(), CardDef::from_record(rec("T-AT", "Attacker", 2, 15000, "")));
            let a = put(&mut g, 0, "T-AT", "FL");
            g.at_phase("battle");
            (g, a)
        };
        let mashiro = "[AUTO](VC)[1/turn]:When this unit is attacked by your opponent's rear-guard, [COST][discard a grade 3 card from hand with \"Mashiro Kurata\" in its card name], choose one of your other <Morfonica>  rear-guards, and change the unit being attacked to that unit.";
        let band = |id: &str, text: &str| CardDataRecord { race: "Morfonica".into(), ..rec(id, "Mashiro Kurata", 3, 13000, text) };
        let (mut g, a) = table(band("T-MA", mashiro), vec![band("T-MB", "")]);
        let friend = put(&mut g, 1, "T-MB", "BL");
        let paid = g.new_card("T-MB", 1, "hand");
        let _ = g.do_battle(0, a);
        assert_eq!((g.zone_of(paid), g.zone_of(friend), g.players[1].damage.len()), ("drop", "drop", 0), "{:#?}", g.log_lines);

        let rubidium = "[AUTO]:[Retire this unit] When this unit is placed on (GC), if you have a card named \"Star-vader, \"Omega\" Glendios\" on your (VC), you may pay the cost. If you do, choose one of your rear-guards with \"Я\" in its card name, the unit that is being attacked during that battle changes to that unit, and all of your guardians guard that unit.";
        let (mut g, a) = table(rec("T-OM", "Star-vader, \"Omega\" Glendios", 3, 11000, ""), vec![rec("T-RU", "Taboo Star-vader, Rubidium", 2, 9000, rubidium), rec("T-RV", "Star-vader, \"Reverse\" Я", 3, 11000, "")]);
        let friend = put(&mut g, 1, "T-RV", "BL");
        let guard = g.new_card("T-RU", 1, "hand");
        for _ in 0..5 { g.new_card("T-G2", 1, "damage"); }
        let _ = g.do_battle(0, a);
        assert!(g.log_lines.iter().any(|l| l.contains("is attacked instead")), "{:#?}", g.log_lines);
        assert_eq!((g.zone_of(guard), g.zone_of(friend), g.players[1].damage.len()), ("drop", "drop", 5), "{:#?}", g.log_lines);
    }

    /// The number of drive checks is compared with the drive after every check (10.6.1.3).
    #[test]
    fn more_drive_during_the_drive_checks() {
        // V-BT07/024EN
        let mut g = seeker_table();
        let monk = CardDef::from_record(rec("T-MO", "Monk", 1, 7000, "[AUTO](RC):When your drive check reveals a normal unit, if your vanguard is \"Plain Three\", [COST][Counter-Blast 1 & retire this unit], and your vanguard gets drive +1 until end of that battle."));
        assert!(monk.abilities.iter().all(|a| a.manual_note.is_none()), "{:?}", monk.abilities);
        g.hear(&monk.abilities);
        g.cards_db().insert("T-MO".into(), monk);
        let old = g.vanguard(0).unwrap();
        g.move_card(old, "soul", None, None, false, false, false);
        let v = put(&mut g, 0, "T-G3", "VC");
        let m = put(&mut g, 0, "T-MO", "BL");
        for _ in 0..2 { g.new_card("T-G2", 0, "damage"); }
        for _ in 0..5 { g.new_card("T-G2", 0, "deck"); }
        g.at_phase("battle");
        let drive = g.drive_of(v) as usize;
        let _ = g.do_battle(0, v);
        assert_eq!(g.zone_of(m), "drop", "{:#?}", g.log_lines);
        assert_eq!(g.log_lines.iter().filter(|l| l.contains(" drive check: ")).count(), drive + 1, "{:#?}", g.log_lines);
    }

    /// 17.16.13: orders that are called to (GC) as trigger units, with the texts of DZ-TBP02.
    #[test]
    fn trigger_orders_guard_as_trigger_units() {
        // a player at five damage is attacked by a vanguard with 23000 power, and holds nothing but the order
        let table = |shield: i64, gets: &str| -> (GameState, u64) {
            let call = "[CONT]:During your opponent's turn's guard step, this card can be called to (GC) as a trigger unit,";
            let text = if gets.is_empty() { format!("{call} and becomes a Grade 0/[Shield]{shield} guardian.") } else { format!("{call} becomes a Grade 0/[Shield]{shield} guardian, and gets \"{gets}\".") };
            let mut g = seeker_table();
            g.mind.skill[1] = crate::engine::bot::Skill::Instinct;
            let order = CardDef::from_record(CardDataRecord { card_type: CardType::Order, subtype: Some(crate::cards::OrderSubtype::Normal), trigger: Some(TriggerType::Crit), shield: 0, ..rec("T-TO", "Go for it, Hermes!", 0, 0, &text) });
            let rep = order.text_report.clone().unwrap();
            assert_eq!(rep.partial + rep.none, 0, "{gets}: {:?}", rep.notes);
            g.hear(&order.abilities);
            g.cards_db().insert("T-TO".into(), order);
            g.cards_db().insert("T-P3".into(), CardDef::from_record(CardDataRecord { race: "P3/SEES".into(), ..rec("T-P3", "Persona User", 3, 13000, "") }));
            for v in g.units_in(1, "VC") { g.move_card(v, "soul", None, None, false, false, false); }
            put(&mut g, 1, "T-P3", "VC");
            for _ in 0..5 { g.new_card("T-G2", 1, "damage"); }
            g.players[1].hand.clear();
            let o = g.new_card("T-TO", 1, "hand");
            let v = g.vanguard(0).unwrap();
            g.at_phase("battle");
            g.add_mods(v, &crate::cards::StatMods { power: 23000 - g.power_of(v, false), ..Default::default() }, crate::cards::Duration::Turn);
            (g, o)
        };
        // how much the vanguard had in the end
        let attack = |g: &mut GameState| -> i64 {
            let v = g.vanguard(0).unwrap();
            g.set_rest(v, false);
            let _ = g.do_battle(0, v);
            let l = g.log_lines.iter().rev().find(|l| l.contains(" vs ")).cloned().unwrap_or_default();
            l.rsplit_once('(').and_then(|x| x.1.split(')').next()?.parse().ok()).unwrap_or(0)
        };
        let (mut g, o) = table(15000, "");
        assert!(g.cards[&o].def.is_order() && g.cards[&o].def.shield == 15000);
        g.turn_player = 1; g.at_phase("main");
        assert!(!g.main_options(1).iter().any(|x| x.card_uid == Some(o) && x.kind == "call"), "never a rear-guard");
        assert!(g.main_options(1).iter().any(|x| x.card_uid == Some(o) && x.label.contains("does nothing")), "a player has to know");
        // and is not told that it is READY
        let shown = |g: &GameState| watcher::scan(g, 1).into_iter().filter(|w| w.uid == o).map(|w| (w.state, w.timing)).collect::<Vec<_>>();
        let guard = "Guard with it in your opponent's guard step".to_string();
        assert_eq!(shown(&g), [(WatchState::Armed, guard.clone())]);
        g.turn_player = 0; g.at_phase("guard");
        assert_eq!(shown(&g), [(WatchState::Active, guard)]);
        g.at_phase("battle");
        assert_eq!(attack(&mut g), 28000, "{:#?}", g.log_lines);
        assert!(!g.over && g.zone_of(o) == "drop" && g.cards[&o].def.is_order(), "{:#?}", g.log_lines);
        g.move_card(o, "field", Some("GC"), Some(true), false, true, false);
        assert!(g.cards[&o].def.is_unit() && !g.cards[&o].def.is_order(), "a unit while it guards");

        let pay = "[AUTO]:When this unit is put on (GC), if you have a <P3> vanguard, [COST][Soul-Blast 1] or [Energy-Blast 2], and this unit gets [Shield]+10000 until end of that battle. If your vanguard's grade is less than your opponent's vanguard's grade, or your opponent's vanguard is grade 3 or greater, this unit gets [Shield]+15000 instead of +10000.";
        let (mut g, _) = table(5000, pay);
        assert_eq!((g.players[1].soul.len(), attack(&mut g), g.players[1].soul.len()), (1, 33000, 0), "{:#?}", g.log_lines);
        let (mut g, _) = table(5000, pay);
        g.players[1].soul.clear();
        attack(&mut g);
        assert!(g.over, "5000 are not enough: {:#?}", g.log_lines);

        let (mut g, o) = table(15000, "[AUTO]:When this unit is retired from (GC), if you have a <P3> vanguard, you may put this card into soul.");
        attack(&mut g);
        assert!(g.zone_of(o) == "soul" && g.cards[&o].def.is_order(), "{:#?}", g.log_lines);

        // an extra critical counts when it does not come from a trigger
        let crit = "[AUTO]:When this unit is put on (GC), if you have a <P3> vanguard, the attacking unit's [Critical] is 2 or greater, and its [Critical] was increased by abilities other than trigger effects or its original [Critical] is 2 or greater, this unit gets [Shield]+15000 until end of that battle.";
        for (n, flags, want) in [(0, vec![], 28000), (1, vec![], 43000), (1, vec!["by trigger".to_string()], 28000)] {
            let (mut g, _) = table(15000, crit);
            let v = g.vanguard(0).unwrap();
            if n > 0 { g.add_mods(v, &crate::cards::StatMods { critical: n, flags: flags.clone(), ..Default::default() }, crate::cards::Duration::Turn); }
            assert_eq!(attack(&mut g), want, "{n} {flags:?}: {:#?}", g.log_lines);
        }
        // the second attack of the same unit in a turn
        let (mut g, _) = table(15000, "[AUTO]:When this unit is put on (GC), if you have a <P3> vanguard, and your opponent's attacking unit attacked two or more times this turn, this unit gets [Shield]+15000 until end of that battle. (Active if this battle is its second attack this turn or more)");
        assert_eq!(attack(&mut g), 28000, "{:#?}", g.log_lines);
        let o = g.new_card("T-TO", 1, "hand");
        assert_eq!(attack(&mut g), 43000, "{:#?}", g.log_lines);
        assert_eq!(g.zone_of(o), "drop");

        let (mut g, _) = table(15000, "[CONT]:If you have a <P3> vanguard, and your opponent's vanguard is grade 3 or greater, this unit gets [Shield]+5000.");
        assert_eq!(attack(&mut g), 33000, "{:#?}", g.log_lines);
        // the additional effect of an over trigger ends before the line about guarding
        let text = crate::scraper::clean_text("Additional Effect - Choose one of your [Stand] rear-guards, and it gets \"[AUTO](RC)[1/Turn]:At the end of the battle this unit attacked, [Stand] this unit.\" until end of turn. If you did not choose a card, draw a card, choose up to one unit card from your hand, and call it to (RC).<br><br>[CONT]:During your opponent's turn's guard step, this card can be called to (GC) as a trigger unit, and becomes a Grade 0/[Shield]50000 guardian.");
        let d = CardDef::from_record(CardDataRecord { card_type: CardType::Order, trigger: Some(TriggerType::Over), ..rec("T-OO", "Orpheus!", 0, 0, &text) });
        let rep = d.text_report.clone().unwrap();
        assert_eq!((d.shield, d.over_effect.is_some(), rep.partial + rep.none), (50000, true, 0), "{:?}", rep.notes);
    }

    #[test]
    fn rules_given_to_a_player_end_in_time() {
        let (mut g, u) = used("[ACT](RC):You get \"All of your front row units get [Power]+5000.\" until end of turn.", "FL", |_, _| {});
        assert_eq!(g.power_of(u, false), 14000, "{:#?}", g.log_lines);
        let _ = g.end_phase(0);
        assert_eq!(g.power_of(u, false), 9000);
        assert!(g.players[0].crest.is_empty());
    }

    /// Nothing boosts an attack that an effect asked for (7.36.1.2).
    #[test]
    fn no_boost_for_an_attack_by_an_effect() {
        for by_effect in [false, true] {
            let mut g = seeker_table();
            g.cards_db().insert("T-BO".into(), CardDef::from_record(CardDataRecord { skill: Some(crate::cards::SkillIcon::Boost), ..rec("T-BO", "Booster", 1, 8000, "") }));
            let a = put(&mut g, 0, "T-G2", "FL");
            put(&mut g, 0, "T-BO", "BL");
            g.at_phase("battle");
            let _ = if by_effect { g.forced_battle(0, a, crate::engine::state::AttackAt::Vanguard) } else { g.do_battle(0, a) };
            assert_eq!(g.log_lines.iter().any(|l| l.contains("Booster boosts")), !by_effect, "{:#?}", g.log_lines);
            assert!(g.log_lines.iter().any(|l| l.contains("Plain Two attacks")));
        }
    }

    /// What keeps a unit from attacking also holds when an effect tells it to attack (7.36.1.1).
    #[test]
    fn no_effect_makes_a_restrained_unit_attack() {
        let cases = [
            ("", 1),
            ("[CONT](VC/RC):Restraint (This unit cannot attack)", 0),
            ("[CONT](VC/RC):Lord (If you have a unit without a same clan as this unit, this unit cannot attack)", 0),
            ("[CONT](RC):This unit cannot attack.", 0),
        ];
        for (text, attacks) in cases {
            let mut g = seeker_table();
            g.cards_db().insert("T-RS".into(), CardDef::from_record(CardDataRecord { clan: "Kagero".into(), ..rec("T-RS", "Held Back", 1, 15000, text) }));
            // my opponent's rear-guard, dominated, is to attack its own vanguard
            let t = put(&mut g, 1, "T-RS", "FL");
            let before = g.battles;
            let _ = g.forced_battle(0, t, crate::engine::state::AttackAt::Vanguard);
            assert_eq!(g.battles - before, attacks, "{text}");
        }
    }

    #[test]
    fn restraint_and_what_frees_from_it() {
        let (mut g, u) = with_card("[CONT](VC/RC):Restraint\n[ACT](RC):This unit loses \"Restraint\" until end of turn.", "FL");
        let can = |g: &GameState| g.attack_options(0).iter().any(|o| o.card_uid == Some(u));
        g.at_phase("battle");
        assert!(!can(&g));
        let i = g.cards[&u].def.abilities.iter().position(|a| a.kind == crate::cards::AbilityKind::Act).unwrap();
        let _ = g.activate_ability(0, u, i);
        assert!(!can(&g), "a normal ACT cannot lift Restraint during the battle phase");
        // Use the ACT during its legal play timing, then confirm that it
        // removes the attack restriction for the following battle phase.
        g.at_phase("main");
        let _ = g.activate_ability(0, u, i);
        g.at_phase("battle");
        assert!(can(&g));
    }

    #[test]
    fn conditions_about_this_turn() {
        let t = "[ACT](RC):If this unit was placed on (RC) from drop this turn, draw a card.";
        let (mut g, u) = with_card(t, "FL");
        assert_eq!(acts(&g, u), 0);
        g.move_card(u, "drop", None, Some(true), false, false, false);
        g.call_unit(0, u, "FL", false);
        assert_eq!(acts(&g, u), 1);
        g.turn += 2;
        for p in 0..2 { g.players[p].turn_log.clear(); }
        g.past.clear();
        assert_eq!(acts(&g, u), 0);
    }

    #[test]
    fn a_unit_knows_what_placed_it() {
        const BY: &str = "When this unit attacks, if this unit was placed on (RC) by the ability of your vanguard with \"Thing Saver\" in its card name this turn";
        let call = |by_vg: bool| move |g: &mut GameState, u: u64| {
            g.move_card(u, "drop", None, Some(true), false, false, false);
            g.acting = if by_vg { g.vanguard(0) } else { Some(put(g, 0, "T-YM", "BL")) };
            g.call_unit(0, u, "FL", false);
            g.acting = None;
            let v = g.vanguard(1).unwrap();
            fight(g, u, v);
        };
        play_out(&[(BY, "FL", &call(true), 1), (BY, "FL", &call(false), 0), (BY, "FL", &|g, u| { call(true)(g, u); g.turn += 2; let v = g.vanguard(1).unwrap(); fight(g, u, v) }, 1)]);
    }

    #[test]
    fn costs_in_rarer_wordings() {
        // what the cost paid with
        let (mut g, u) = with_card("[ACT](RC):[COST][Retire two of your other rear-guards], and this unit gets [Power]+5000 until end of turn. If you retired two or more units, this unit gets [Critical]+1 until end of turn.", "FL");
        assert!(g.cards[&u].def.abilities[0].manual_note.is_none());
        let base = (g.power_of(u, false), g.critical_of(u));
        for c in ["BL", "FR"] { put(&mut g, 0, "T-YM", c); }
        let _ = g.activate_ability(0, u, 0);
        assert_eq!((g.power_of(u, false), g.critical_of(u)), (base.0 + 5000, base.1 + 1), "{:#?}", g.log_lines);

        // no use while neither condition holds, and each part only with its own
        let (mut g, u) = with_card("[ACT](RC):[COST][Counter-Blast 1], and if your soul has two or more cards, this unit gets [Power]+5000 until end of turn. If your soul has four or more cards, this unit gets [Critical]+1 until end of turn.", "FL");
        g.players[0].soul.clear();
        g.new_card("T-G2", 0, "damage");
        assert_eq!(acts(&g, u), 0);
        for _ in 0..3 { g.new_card("T-G2", 0, "soul"); }
        assert_eq!(acts(&g, u), 1);
        let base = (g.power_of(u, false), g.critical_of(u));
        let _ = g.activate_ability(0, u, 0);
        assert_eq!((g.power_of(u, false), g.critical_of(u)), (base.0 + 5000, base.1));
    }

    #[test]
    fn riding_over_a_vanguard_that_paid_the_cost() {
        let (mut g, u) = with_card("[ACT](Hand):[COST][Bind a grade 3 vanguard], ride this card as [Stand], and this unit gets [Power]+5000 until end of turn.", "FL");
        assert!(g.cards[&u].def.abilities[0].manual_note.is_none());
        g.move_card(u, "hand", None, Some(true), false, false, false);
        let old = g.vanguard(0).unwrap();
        assert_eq!(acts(&g, u), 1);
        let _ = g.activate_ability(0, u, 0);
        assert_eq!(g.vanguard(0), Some(u), "{:#?}", g.log_lines);
        assert!(g.players[0].bind.contains(&old) && !g.over);
        assert_eq!(g.power_of(u, false), 14000);
    }

    #[test]
    fn a_condition_can_raise_the_number_chosen() {
        for (souls, want) in [(0, 1), (3, 2)] {
            let (mut g, u) = with_card("[ACT](RC):Choose one of your opponent's rear-guards, and retire it. If your soul has three or more cards, choose two rear-guards instead of one.", "FL");
            assert!(g.cards[&u].def.abilities[0].manual_note.is_none());
            g.players[0].soul.clear();
            for _ in 0..souls { g.new_card("T-G2", 0, "soul"); }
            for c in ["FL", "FR", "BC"] { put(&mut g, 1, "T-YM", c); }
            let _ = g.activate_ability(0, u, 0);
            assert_eq!(3 - g.units_in(1, "RC").len(), want, "{:#?}", g.log_lines);
        }
    }

    #[test]
    fn a_guard_rule_for_the_turn_holds_in_its_battles() {
        for text in ["[ACT](RC)[1/Turn]:Until end of turn, when your opponent would call cards from hand to (GC) for the battle this unit attacked, they must call two or more at the same time.",
                     "[CONT](RC):During the battle this unit attacked, when your opponent would call cards from their hand to (GC), they must call two or more at the same time."] {
            let (mut g, u) = with_card(text, "FL");
            if text.starts_with("[ACT]") { let _ = g.activate_ability(0, u, 0); }
            let vc = g.vanguard(1).unwrap();
            let other = put(&mut g, 0, "T-G2", "FR");
            let battle = |a| crate::engine::state::BattleState { attacker: a, targets: vec![vc], booster: None, left: Default::default(), no_hit: Default::default(), guard_min: 1, checked: vec![], guard_ban: vec![], guard_for: Default::default(), guard_grade_limit: None, no_sentinels: false, no_intercept: false, hit: None, drives: 0 };
            g.battle = Some(battle(u));
            assert_eq!(g.guard_least(), 2, "{text}");
            g.battle = Some(battle(other));
            assert_eq!(g.guard_least(), 1, "{text}");
        }
    }

    #[test]
    fn a_name_that_comes_with_a_condition() {
        let (mut g, u) = with_card("[CONT]:If your soul has a \"Plain Two\", this card is also regarded as \"Blaster Blade\".", "FL");
        let f = crate::cards::effects::CardFilter { names: vec!["blaster blade".into()], ..Default::default() };
        g.players[0].soul.clear();
        let named = |g: &GameState| f.matches(g, u, u);
        assert!(!named(&g));
        g.new_card("T-G2", 0, "soul");
        assert!(named(&g));
    }

    #[test]
    fn stray_garden_is_a_world_of_its_own() {
        let (g, _) = with_card("[CONT](RC):Your World becomes Stray Garden.", "FL");
        assert_eq!(g.world(0), "stray garden");
        assert_eq!(g.world(1), "");
    }

    #[test]
    fn a_continuous_grant_ends_with_its_condition() {
        let (mut g, u) = with_card("[CONT](RC):If you have three or more cards in your drop zone, this unit gets [Power] +5000.", "FL");
        assert_eq!(g.power_of(u, false), 9000);
        for _ in 0..3 { g.new_card("T-G2", 0, "drop"); }
        assert_eq!(g.power_of(u, false), 14000);
        let d = g.players[0].drop[0];
        g.move_card(d, "bind", None, Some(true), false, false, false);
        assert_eq!(g.power_of(u, false), 9000);
        assert!(g.snapshot().players[0].other_zones.iter().any(|z| z.0 == "Bind Zone" && z.1.len() == 1));
    }

    /// The ability of a card on FL, used once; it has to be fully automatic.
    fn use_it(text: &str, set: &dyn Fn(&mut GameState, u64)) -> (GameState, u64) {
        let (mut g, u) = with_card(&format!("[ACT](RC)[1/Turn]:{}", text), "FL");
        assert!(g.cards[&u].def.abilities[0].manual_note.is_none(), "{}", text);
        for p in 0..2 { g.players[p].soul.clear(); }
        set(&mut g, u);
        let _ = g.activate_ability(0, u, 0);
        let _ = g.check_timing();
        (g, u)
    }
    /// Puts cards on the top of player 0's deck, the first one uppermost.
    fn stack(g: &mut GameState, ids: &[&str]) -> Vec<u64> {
        let mut v: Vec<u64> = ids.iter().rev().map(|i| { let u = g.new_card(i, 0, "hand"); g.move_card(u, "deck", None, Some(false), false, false, false); u }).collect();
        v.reverse();
        assert_eq!(g.players[0].deck.last(), v.first(), "the last card of the list is the top of the deck");
        v
    }

    #[test]
    fn a_revealed_card_goes_where_its_kind_belongs() {
        for (rest, text) in [
            ("drop", "Reveal the top card of your deck, call it to (RC) if it is a grade 2 card, and put it into your drop if it isn't."),
            ("hand", "Reveal the top card of your deck, call it to (RC) if it is a grade 2 card, and put it into your hand if it is a grade 3 card."),
        ] {
            for (id, want) in [("T-G2", "field"), ("T-G3", rest)] {
                let (mut g, u) = with_card(&format!("[ACT](RC):{}", text), "FL");
                assert!(g.cards[&u].def.abilities[0].manual_note.is_none(), "{}", text);
                let c = stack(&mut g, &[id])[0];
                let _ = g.activate_ability(0, u, 0);
                assert_eq!(g.cards[&c].zone, want, "{} {:#?}", text, g.log_lines);
            }
        }
        // the unit that was called must not be discarded as well
        let (mut g, u) = with_card("[ACT](RC):Reveal the top card of your deck, call it to (RC) if it is a unit card, and discard it if not.", "FL");
        let c = stack(&mut g, &["T-G2"])[0];
        let _ = g.activate_ability(0, u, 0);
        assert_eq!(g.cards[&c].zone, "field", "{:#?}", g.log_lines);
    }

    #[test]
    fn it_knows_where_the_card_came_from() {
        for (zone, hand) in [("drop", 0), ("damage", 0)] {
            let (g, _) = use_it("Choose a \"Plain Two\" from your drop or face up damage cards, and put it into soul. If you put a card from the damage, put the top card of your deck into your damage.", &|g, _| { g.new_card("T-G2", 0, zone); });
            let p = &g.players[0];
            assert_eq!((p.soul.len(), p.drop.len(), p.damage.len(), p.hand.len()), (1, 0, (zone == "damage") as usize, hand), "{zone} {:#?}", g.log_lines);
        }
    }

    #[test]
    fn as_many_as_the_grade_of_their_vanguard() {
        let (g, _) = use_it("Choose the same number of your opponent's rear-guards as your opponent's vanguard's grade, and retire them.", &|g, _| for c in ["FL", "FR", "BC"] { put(g, 1, "T-YM", c); });
        assert_eq!(g.units_in(1, "RC").len(), 1, "{:#?}", g.log_lines);
    }

    #[test]
    fn plant_tokens_and_unit_counts() {
        let (g, _) = use_it("Call a plant token to (RC).", &|_, _| {});
        assert_eq!(g.units_in(0, "RC").len(), 2, "{:#?}", g.log_lines);
        for (theirs, want) in [(0, 5000), (1, 0)] {
            let (g, u) = use_it("If the number of units you have is more than your opponent's, this unit gets [Power]+5000 until end of turn.", &|g, _| for _ in 0..theirs { put(g, 1, "T-G2", "FL"); });
            assert_eq!(g.power_of(u, false), 9000 + want, "{:#?}", g.log_lines);
        }
    }

    #[test]
    fn also_gets_means_the_same_unit_for_as_long() {
        let (mut g, u) = use_it("Choose one of your vanguards, and it gets [Power]+5000 until end of turn. If your soul has two or more cards, it also gets [Critical]+1.", &|g, _| for _ in 0..2 { g.new_card("T-G2", 0, "soul"); });
        let v = g.vanguard(0).unwrap();
        assert_eq!((g.power_of(v, false), g.critical_of(v), g.critical_of(u)), (16000, 2, 1), "{:#?}", g.log_lines);
        let _ = g.end_phase(0);
        assert_eq!((g.power_of(v, false), g.critical_of(v)), (11000, 1));
    }

    #[test]
    fn effects_that_reach_the_opponent_use_their_own_places() {
        // each player's cards go into that player's soul
        let (g, _) = use_it("Choose one of your opponent's rear-guards, and your opponent puts it into their soul.", &|g, _| { put(g, 1, "T-YM", "FL"); });
        assert_eq!((g.players[0].soul.len(), g.players[1].soul.len(), g.units_in(1, "RC").len()), (0, 1, 0), "{:#?}", g.log_lines);
    }

    #[test]
    fn a_cheaper_cost_ends_with_its_use_or_the_turn() {
        // "the next ... cost" is one use, "the cost ... is reduced" is every use of the turn
        for (text, after) in [
            ("Choose one of your grade 2 or greater vanguards, and reduce the next [Counter-Blast] cost of that unit's original ACT ability by 1; until end of turn.", [2, 1]),
            ("Choose one of your vanguards, and until end of turn, the cost of that unit's original ACT ability is reduced by [Counter-Blast 1].", [2, 2]),
        ] {
            let (mut g, _) = use_it(text, &|g, _| {
                g.cards_db().insert("T-P".into(), CardDef::from_record(rec("T-P", "Payer", 3, 11000, "[ACT](VC):[COST][Counter-Blast 1], and draw a card.")));
                let old = g.vanguard(0).unwrap();
                g.move_card(old, "drop", None, Some(true), false, false, false);
                put(g, 0, "T-P", "VC");
                for _ in 0..2 { g.new_card("T-G2", 0, "damage"); }
            });
            let v = g.vanguard(0).unwrap();
            let open = |g: &GameState| g.players[0].damage.iter().filter(|d| g.cards[d].face_up).count();
            for want in after { let _ = g.activate_ability(0, v, 0); assert_eq!(open(&g), want, "{text} {:#?}", g.log_lines); }
            // the full price again next turn
            let _ = g.end_phase(0);
            let before = open(&g);
            let _ = g.activate_ability(0, v, 0);
            assert_eq!(open(&g), before - 1, "{text}");
        }
    }

    #[test]
    fn new_effects_do_what_they_say() {
        // the whole of a pick from the looked-at cards, and the rest under the deck
        let (g, _) = use_it("Look at the top three cards of your deck, choose a card from among them, put it into hand, and put the rest into your drop.", &|g, _| { stack(g, &["T-G2", "T-G3", "T-YM"]); });
        assert_eq!((g.players[0].hand.len(), g.players[0].drop.len()), (1, 2), "{:#?}", g.log_lines);
        // the same number of times
        let (g, _) = use_it("Soul-charge the same number of times as the number of cards in your drop.", &|g, _| for _ in 0..3 { g.new_card("T-G2", 0, "drop"); });
        assert_eq!(g.players[0].soul.len(), 3, "{:#?}", g.log_lines);
        // what stood up is counted
        for (n, want) in [(1, 1), (2, 2)] {
            let (g, u) = use_it("[Stand] all of your other rear-guards. If two or more units [Stand] this way, this unit gets [Critical]+1 until end of turn.", &|g, _| for c in ["FR", "BC"].iter().take(n) { let v = put(g, 0, "T-YM", c); g.cards.get_mut(&v).unwrap().rest = true; });
            assert_eq!(g.critical_of(u), want, "{:#?}", g.log_lines);
        }
    }

    /// The card with this text is the vanguard.
    fn as_vanguard(text: &str) -> (GameState, u64) {
        let (mut g, u) = with_card(text, "FL");
        let old = g.vanguard(0).unwrap();
        g.move_card(old, "drop", None, Some(true), false, false, false);
        g.move_card(u, "field", Some("VC"), Some(true), false, false, false);
        (g, u)
    }

    /// A perfect guard.
    fn ace() -> CardDef {
        let mut r = rec("T-DA", "Diamond Ace", 1, 6000, "[CONT]:Sentinel\n[AUTO]:When this unit is placed on (GC), [COST][discard a card from hand], and one of your units cannot be hit until end of that battle.");
        (r.sentinel, r.shield) = (true, 0);
        CardDef::from_record(r)
    }

    /// The Daikaiser of the first series, from the ride to the hit: with what it gives the new
    /// vanguard, a drive check beats a perfect guard.
    #[test]
    fn daikaiser_beats_a_perfect_guard() {
        const DAIKAISER: &str = "[AUTO][Limit-Break 4](This ability is active if you have four or more damage):[Counter-Blast 1] When a <Dimension Police> rides this unit, you may pay the cost. If you do, choose your vanguard, and until end of turn, that unit gets [Power] +10000/[Critical] +1, and \"[AUTO](VC):When this unit's drive check reveals a grade 3 <Dimension Police>, choose one of your opponent's guardians, retire it, and that unit's effects with \"cannot be hit\" is nullified.\".\n[AUTO](VC):When this unit is boosted([Boost]) by a <Dimension Police>, this unit gets [Power] +2000 until end of that battle.\n[CONT](VC/RC):Lord (If you have a unit without a same clan as this unit, this unit cannot attack)";
        // (does the drive check find a grade 3 of the clan, does the attack hit?)
        for (find, hit) in [(false, false), (true, true)] {
            let (mut g, dk) = as_vanguard(DAIKAISER);
            assert!(g.cards[&dk].def.text_report.as_ref().is_some_and(|r| r.partial + r.none == 0), "all of it is automatic");
            let mut robo = rec("T-DY", "Super Dimensional Robo, Daiyusha", 3, 11000, "");
            robo.clan = "Dimension Police".into();
            g.cards_db().insert("T-DY".into(), CardDef::from_record(robo));
            for _ in 0..4 { g.new_card("T-G2", 0, "damage"); }
            let abs = g.cards[&dk].def.abilities.clone();
            g.hear(&abs);
            let vg = g.new_card("T-DY", 0, "hand");
            let _ = g.ride_unit(0, vg, false);
            let _ = g.check_timing();
            assert_eq!((g.power_of(vg, false), g.critical_of(vg)), (21000, 2), "{:#?}", g.log_lines);
            // the other player has five damage, a perfect guard and three more cards
            g.cards_db().insert("T-DA".into(), ace());
            for id in ["T-DA", "T-G2", "T-G2", "T-G2"] { g.new_card(id, 1, "hand"); }
            for _ in 0..5 { g.new_card("T-G2", 1, "damage"); }
            if find { g.new_card("T-DY", 0, "deck"); }
            g.at_phase("battle");
            let _ = g.do_battle(0, vg);
            assert_eq!(g.log_lines.iter().any(|l| l.contains("HIT!")), hit, "{find} {:#?}", g.log_lines);
            assert_eq!(g.log_lines.iter().any(|l| l.contains("is nullified!")), find);
            assert_eq!(g.players[1].hand.len(), 2, "one card is the cost, and nothing more is needed: {:#?}", g.log_lines);
        }
    }

    #[test]
    fn only_the_chosen_guardian_loses_its_effect() {
        const LINKA: &str = "[AUTO](VC):[Soul-Blast 1] When your drive check reveals a grade 3 card, you may pay the cost. If you do, choose a sentinel on your opponent's (GC), and that unit's effects with \"cannot be hit\" are nullified.";
        for (aces, left) in [(1, 0), (2, 1)] {
            let (mut g, vg) = as_vanguard(LINKA);
            g.cards_db().insert("T-DY".into(), CardDef::from_record(rec("T-DY", "Daiyusha", 3, 11000, "")));
            g.cards_db().insert("T-DA".into(), ace());
            g.new_card("T-G2", 0, "soul");
            let abs = g.cards[&vg].def.abilities.clone();
            g.hear(&abs);
            let t = g.vanguard(1).unwrap();
            g.battle = Some(crate::engine::state::BattleState { attacker: vg, targets: vec![t], booster: None, left: Default::default(), no_hit: Default::default(), guard_min: 1, checked: vec![], guard_ban: vec![], guard_for: Default::default(), guard_grade_limit: None, no_sentinels: false, no_intercept: false, hit: None, drives: 0 });
            for _ in 0..aces {
                let a = g.new_card("T-DA", 1, "hand");
                g.new_card("T-G2", 1, "hand");
                g.call_to_gc(1, a, false);
                let _ = g.check_timing();
            }
            assert_eq!(g.battle.as_ref().unwrap().no_hit.len(), aces, "{:#?}", g.log_lines);
            g.new_card("T-DY", 0, "deck");
            let _ = g.drive_check(0);
            let b = g.battle.as_ref().unwrap();
            assert_eq!((b.no_hit.len(), b.cannot_be_hit(t)), (left, left > 0), "{:#?}", g.log_lines);
            assert_eq!(g.cards.values().filter(|c| c.circle.as_deref() == Some("GC")).count(), aces, "they stay on (GC)");
        }
    }

    /// Whether "that unit" and "it" mean the card the sentence is about.
    #[test]
    fn that_unit_is_the_one_that_attacked() {
        let (mut g, _) = with_card("[AUTO](RC):At the end of the battle your other rear-guard attacked, [Stand] that unit, and it gets [Power]+10000 until end of turn.", "FL");
        let abs = g.cards.values().find(|c| c.def.name == "Test Knight").unwrap().def.abilities.clone();
        g.hear(&abs);
        let a = put(&mut g, 0, "T-G2", "FR");
        g.set_rest(a, true);
        let v = g.vanguard(1).unwrap();
        auto_hit(&mut g, "battle_end", a, v);
        assert!(!g.cards[&a].rest, "{:#?}", g.log_lines);
        assert_eq!(g.power_of(a, false), 19000);

        let (mut g, u) = with_card("[AUTO](RC):At the end of the battle your vanguard attacked, [Stand] this unit, and it gets [Power]+5000 until end of turn.", "FL");
        let abs = g.cards[&u].def.abilities.clone();
        g.hear(&abs);
        g.set_rest(u, true);
        let (a, v) = (g.vanguard(0).unwrap(), g.vanguard(1).unwrap());
        let was = g.power_of(a, false);
        auto_hit(&mut g, "battle_end", a, v);
        assert!(!g.cards[&u].rest);
        assert_eq!((g.power_of(u, false), g.power_of(a, false)), (14000, was));
    }

    #[test]
    fn an_effect_can_make_units_attack() {
        // one of theirs, taken over for one attack
        let theirs = std::cell::Cell::new(0);
        let (g, _) = use_it("Choose one of your opponent's rear-guards, [Stand] and dominate it, and it attacks your opponent's vanguard.", &|g, _| {
            let t = put(g, 1, "T-G3", "FL");
            g.set_rest(t, true);
            theirs.set(t);
            for _ in 0..3 { g.new_card("T-G2", 1, "deck"); }
        });
        let t = theirs.get();
        assert!(g.log_lines.iter().any(|l| l.contains("An effect makes this unit attack")), "{:#?}", g.log_lines);
        assert!(g.cards[&t].rest && !g.is_dominated(t) && g.master(t) == 1, "it goes back to its owner after the attack");
        assert_eq!((g.phase.as_str(), g.battle.is_none()), ("main", true));
        assert_eq!(g.players[1].damage.len(), 1, "11000 against 9000 hits: {:#?}", g.log_lines);
        // a unit of mine, and what follows a missed attack
        let (g, u) = use_it("This unit attacks your opponent's vanguard. At the end of that battle, if that attack hit, this unit gets [Critical]+1 until end of turn. At the end of that battle, if that attack did not hit, [Stand] this unit.", &|g, _| for _ in 0..3 { g.new_card("T-G2", 1, "deck"); });
        assert_eq!((g.critical_of(u), g.cards[&u].rest), if g.players[1].damage.is_empty() { (1, false) } else { (2, true) }, "{:#?}", g.log_lines);
    }

    #[test]
    fn a_card_can_count_as_two_for_a_cost() {
        let (mut g, u) = with_card("[ACT](RC):[COST][Retire two of your rear-guards], and draw a card.", "FL");
        g.cards_db().insert("T-W".into(), CardDef::from_record(rec("T-W", "Worth Two", 1, 7000, "[CONT](RC):When this unit would be retired for your card's cost, it may be regarded as retiring two rear-guards.")));
        for c in g.units_in(0, "RC") { if c != u { g.retire_unit(c); } }
        let cost = |g: &GameState| g.cards[&u].def.abilities[0].cost.clone().unwrap();
        let c = cost(&g);
        assert!(g.units_in(0, "RC").iter().map(|&x| g.worth(x, "retire", u)).sum::<usize>() < 2);
        let two = put(&mut g, 0, "T-W", "FR");
        assert_eq!((g.worth(two, "retire", u), g.worth(two, "discard", u)), (2, 1));
        assert!(g.can_pay(0, u, &c));
        let _ = g.pay_cost(0, u, &c);
        assert_eq!(g.cards[&two].zone, "drop");
        assert_eq!(g.cards[&u].zone, "field", "one card was enough");
    }

    #[test]
    fn a_vanguard_can_lose_at_seven() {
        for (text, over) in [("[CONT](VC):The number of cards in your damage for you to lose becomes seven.", false), ("", true)] {
            let (mut g, _) = as_vanguard(text);
            g.hears.insert("cont:@".into());
            for _ in 0..6 { g.new_card("T-G2", 0, "damage"); }
            let _ = g.check_timing();
            assert_eq!(g.over, over, "{text}");
            g.new_card("T-G2", 0, "damage");
            let _ = g.check_timing();
            assert!(g.over);
        }
    }

    #[test]
    fn riding_can_be_paid_another_way() {
        let (mut g, u) = as_vanguard("[CONT](VC):When you would ride from your ride deck, you may \"[Soul-Blast 1]\" instead of \"Choose a card from your hand, and discard it\".");
        g.hears.insert("cont:@".into());
        let next = g.new_card("T-G3", 0, "hand");
        g.players[0].soul.clear();
        assert!(g.ride_pays(0, next).is_empty(), "no soul to pay with");
        g.new_card("T-G2", 0, "soul");
        let w = g.ride_pays(0, next);
        assert_eq!((w.len(), w[0].0, w[0].1.sb), (1, u, 1));
    }

    #[test]
    fn persona_ride_by_another_name() {
        for (text, want) in [("[CONT]:The normal ride from hand on this unit by a unit with a different card name is regarded as persona ride too.", true), ("", false)] {
            let (mut g, _) = as_vanguard(text);
            let new = g.new_card("T-G3", 0, "hand");
            let _ = g.ride_unit(0, new, false);
            assert_eq!(g.players[0].persona_ride, want, "{text} {:?} {:#?}", g.cards.values().find(|c| c.def.name == "Test Knight").map(|c| c.def.rules.persona_by.clone()), g.log_lines);
        }
    }

    #[test]
    fn rules_for_single_units() {
        let flag = |text: &str, f: &str| { let (g, u) = with_card(text, "FL"); assert!(g.cards[&u].def.abilities[0].manual_note.is_none(), "{text}"); assert!(g.has_flag(u, f), "{text}: {f}"); };
        flag("[CONT](RC):This unit cannot boost a rear-guard.", "no_boost_rg");
        flag("[CONT](RC):This unit cannot boost grade 2 or less units.", "no_boost_low");
        flag("[CONT](RC):This unit cannot be put into soul by card effects.", "no_soul");
        flag("[CONT](RC):This unit can attack your opponent's back row rear-guards.", "reach_back");
        // only its own battle of the turn
        let (mut g, u) = with_card("[CONT](VC/RC):This unit can only attack on the fourth battle of each turn.", "FL");
        g.at_phase("battle");
        let can = |g: &GameState| g.attack_options(0).iter().any(|o| o.card_uid == Some(u));
        assert!(!can(&g));
        g.battles = 3;
        assert!(can(&g));
        // the back row can be reached
        let (mut g, u) = with_card("[CONT](RC):This unit can attack your opponent's back row rear-guards.", "FL");
        let back = put(&mut g, 1, "T-YM", "BL");
        assert!(g.attack_targets(0, u).contains(&back));
        // other names in the row
        let (mut g, u) = with_card("[CONT](RC):If all other rear-guards in the same row as this unit have different card names from this unit, this unit gets [Power]+5000.", "FL");
        put(&mut g, 0, "T-G2", "FR");
        put(&mut g, 0, "T-X", "BL");
        assert_eq!(g.power_of(u, false), 14000);
        put(&mut g, 0, "T-X", "FR");
        assert_eq!(g.power_of(u, false), 9000);
    }

    #[test]
    fn orders_that_may_not_be_played_and_orders_from_the_drop() {
        let order = |g: &mut GameState, id: &str| { let mut r = rec(id, id, 1, 0, "Draw a card."); r.card_type = CardType::Order; let mut d = CardDef::from_record(r); d.subtype = Some(crate::cards::types::OrderSubtype::Normal); g.cards_db().insert(id.into(), d); };
        let (mut g, _) = with_card("[CONT](RC):You cannot play orders.", "FL");
        g.hears.insert("cont:@".into());
        order(&mut g, "T-ORD");
        let o = g.new_card("T-ORD", 0, "hand");
        assert!(watcher::check_order(&g, 0, o).iter().any(|r| r.contains("does not let you play")), "{:?}", watcher::check_order(&g, 0, o));

        let drop = std::cell::Cell::new(0);
        let (mut g, _) = use_it("Choose a normal order from your drop, and it can be played from drop and leaves to the bottom until end of turn.", &|g, _| { order(g, "T-ORD"); drop.set(g.new_card("T-ORD", 0, "drop")); g.new_card("T-ORD", 0, "deck"); });
        let o = drop.get();
        assert_eq!(g.orders_elsewhere(0), vec![o], "{:?} {:?} {:?} {:#?}", g.cards[&o].zone, g.cards[&o].def.card_type, g.cards[&o].def.subtype, g.log_lines);
        let _ = g.play_order(0, o);
        assert_eq!(g.cards[&o].zone, "deck", "{:#?}", g.log_lines);
        assert_eq!(g.players[0].deck.first(), Some(&o), "on the bottom");
    }

    #[test]
    fn units_that_stay_down_or_stay_put() {
        let who = std::cell::Cell::new(0);
        let (mut g, u) = use_it("This unit cannot move to other (RC) until end of turn. This unit does not [Stand] during your next stand phase.", &|g, u| { g.set_rest(u, true); who.set(u); });
        assert!(g.has_flag(u, "no_move") && g.has_flag(u, "skip_stand"));
        g.stand_all(0);
        assert!(g.cards[&u].rest, "{:#?}", g.log_lines);
        g.stand_all(0);
        assert!(!g.cards[&u].rest, "only the next one");
    }

    #[test]
    fn what_a_unit_got_and_what_it_becomes() {
        // the bonus of this effect, not the whole power
        for (n, want) in [(4, 1), (5, 2)] {
            let (g, u) = use_it("This unit gets [Power]+2000 until end of turn for each card in your soul. If it got [Power]+10000 or more, this unit gets [Critical]+1 until end of turn.", &|g, _| for _ in 0..n { g.new_card("T-G2", 0, "soul"); });
            assert_eq!(g.critical_of(u), want, "{n}: {:#?}", g.log_lines);
        }
        // a name on top of its own
        let (g, u) = use_it("Choose one of your vanguards, and this unit also gets the card name of that unit until end of turn.", &|_, _| {});
        let f = crate::cards::effects::CardFilter { names: vec!["seeker, thing saver dragon".into()], ..Default::default() };
        assert!(f.matches(&g, u, u), "{:#?}", g.log_lines);
        // a call from hand as the cost
        let (mut g, u) = with_card("[ACT](RC)[1/turn]:[COST][call a grade 2 or less card from hand to (RC)], and draw a card.", "FL");
        assert_eq!(acts(&g, u), 0);
        g.new_card("T-G3", 0, "hand");
        assert_eq!(acts(&g, u), 0, "grade 3 does not pay it");
        let c = g.new_card("T-YM", 0, "hand");
        assert_eq!(acts(&g, u), 1);
        let _ = g.activate_ability(0, u, 0);
        assert_eq!(g.cards[&c].zone, "field");
    }

    #[test]
    fn a_crest_rewrites_the_vanguards_name() {
        let (mut g, _) = with_card("", "FL");
        let old = g.vanguard(0).unwrap();
        g.move_card(old, "drop", None, Some(true), false, false, false);
        let v = put(&mut g, 0, "T-G2", "VC");
        let inhand = g.new_card("T-G2", 0, "hand");
        g.create_pseudo(0, "Uchigatana's Ability Kiwame", "crest").expect("the crest is known");
        for u in [v, inhand] {
            let d = &g.cards[&u].def;
            assert_eq!((d.grade, d.power, d.persona, d.abilities.len()), (3, 13000, true, 2), "{:#?}", g.log_lines);
            assert!(d.abilities.iter().all(|a| a.zones == ["VC"]));
        }
        assert_eq!(g.cards[&g.vanguard(1).unwrap()].def.power, 9000, "not theirs");
    }

    #[test]
    fn lists_that_follow_a_number_or_a_place() {
        // each line with its own condition
        let (abs, _) = textparse::compile("[AUTO](RC):When this unit attacks, perform all of the following according to the number of cards in your soul.\n・Five or more - This unit gets [Power]+5000 until end of that battle.\n・Ten or more - This unit gets [Critical]+1 until end of that battle.");
        assert!(abs[0].manual_note.is_none(), "{:?}", abs[0].manual_note);
        // a vanguard and a rear-guard, each in its own place
        let (mut g, u) = with_card("[ACT](RC):If you have a vanguard with \"Seeker\" in its card name and a rear-guard with \"Youthful\" in its card name, draw a card.", "FL");
        assert_eq!(acts(&g, u), 0);
        put(&mut g, 0, "T-YM", "BL");
        assert_eq!(acts(&g, u), 1);
    }

    // ---- found by reading all files and all card texts again

    /// The answers of a unit's ability, given that this unit was just put on its circle.
    fn placed(g: &mut GameState, u: u64, from: &str) {
        g.emit(EventData { name: "placed".into(), card: Some(u), by: Some("call".into()), from: Some(from.into()), ..Default::default() });
        let _ = g.check_timing();
    }
    /// A card on FL with this text whose abilities listen from now on.
    fn listening(text: &str, circle: &str) -> (GameState, u64) {
        let (mut g, u) = with_card(text, circle);
        let abs = g.cards[&u].def.abilities.clone();
        assert!(!abs.is_empty() && abs.iter().all(|a| a.manual_note.is_none()), "{text}: {:?}", abs.iter().map(|a| a.manual_note.clone()).collect::<Vec<_>>());
        g.hear(&abs);
        let _ = g.check_timing();
        (g, u)
    }

    #[test]
    fn each_other_unit_is_not_the_unit_itself() {
        let (mut g, u) = with_card("[CONT](RC):This unit gets [Power]+1000 for each of your other rear-guards.", "FL");
        assert_eq!(g.power_of(u, false), 9000);
        put(&mut g, 0, "T-G2", "BL");
        assert_eq!(g.power_of(u, false), 10000);
        // without "other" it counts
        let (g, u) = with_card("[CONT](RC):This unit gets [Power]+1000 for each of your rear-guards.", "FL");
        assert_eq!(g.power_of(u, false), 10000);
    }

    #[test]
    fn a_unit_may_retire_itself_for_a_cost() {
        let (mut g, u) = with_card("[ACT](RC):[COST][Retire a rear-guard], and draw a card.", "FL");
        assert_eq!(acts(&g, u), 1, "it is the only rear-guard, and it is one");
        let n = g.players[0].hand.len();
        let _ = g.activate_ability(0, u, 0);
        assert_eq!((g.cards[&u].zone.as_str(), g.players[0].hand.len()), ("drop", n + 1), "{:#?}", g.log_lines);
        // with another unit there the bot gives that one
        let (mut g, u) = with_card("[ACT](RC):[COST][Retire a rear-guard], and draw a card.", "FL");
        let o = put(&mut g, 0, "T-G3", "FR");
        let _ = g.activate_ability(0, u, 0);
        assert_eq!((g.cards[&u].zone.as_str(), g.cards[&o].zone.as_str()), ("field", "drop"));
        for text in ["[ACT](RC):[COST][Retire one of your other rear-guards], and draw a card.", "[ACT](RC):[COST][Put this unit into your soul & retire a rear-guard], and draw a card."] {
            let (mut g, u) = with_card(text, "FL");
            assert_eq!(acts(&g, u), 0, "{text}");
            put(&mut g, 0, "T-G2", "FR");
            assert_eq!(acts(&g, u), 1, "{text}");
        }
    }

    #[test]
    fn another_circle_is_not_the_units_own() {
        let (mut g, u) = listening("[AUTO](RC):When your unit is placed on another (RC) in the same column as this unit, draw a card.", "FL");
        let n = g.players[0].hand.len();
        placed(&mut g, u, "hand");
        assert_eq!(g.players[0].hand.len(), n, "this unit itself: {:#?}", g.log_lines);
        let b = put(&mut g, 0, "T-G2", "BR");
        placed(&mut g, b, "hand");
        assert_eq!(g.players[0].hand.len(), n, "another column");
        let b = put(&mut g, 0, "T-G2", "BL");
        placed(&mut g, b, "hand");
        assert_eq!(g.players[0].hand.len(), n + 1, "{:#?}", g.log_lines);
        // called next to the unit it follows, never over it
        let (mut g, u) = listening("[AUTO](Drop):When your \"Plain Two\" is placed on (RC), call this card to another (RC) in the same column as that unit.", "FL");
        g.move_card(u, "drop", None, Some(true), false, false, false);
        let b = put(&mut g, 0, "T-G2", "FR");
        placed(&mut g, b, "hand");
        assert_eq!((g.cards[&u].circle.as_deref(), g.cards[&b].zone.as_str()), (Some("BR"), "field"), "{:#?}", g.log_lines);
    }

    /// "that unit" of a condition or a cost is the unit the ability answers to.
    #[test]
    fn that_unit_is_known_before_anything_is_chosen() {
        let (mut g, u) = listening("[AUTO](RC):When your rear-guard is placed, if you have another unit with the same card name as that unit, this unit gets [Power]+3000 until end of turn.", "FL");
        let a = put(&mut g, 0, "T-G2", "BL");
        placed(&mut g, a, "hand");
        assert_eq!(g.power_of(u, false), 9000, "that unit is not another one: {:#?}", g.log_lines);
        let b = put(&mut g, 0, "T-G2", "BR");
        placed(&mut g, b, "hand");
        assert_eq!(g.power_of(u, false), 12000, "{:#?}", g.log_lines);
        // the cost asks for the same name
        for (id, want) in [("T-G3", 9000), ("T-G2", 19000)] {
            let (mut g, _) = listening("[AUTO](RC):When your rear-guard is placed, [COST][discard a card with the same card name as that unit from hand], and that unit gets [Power]+10000 until end of turn.", "FL");
            g.players[0].hand.clear();
            let h = g.new_card(id, 0, "hand");
            let a = put(&mut g, 0, "T-G2", "BL");
            placed(&mut g, a, "deck");
            assert_eq!((g.power_of(a, false), g.cards[&h].zone.as_str()), (want, if want > 9000 { "drop" } else { "hand" }), "{id}: {:#?}", g.log_lines);
        }
        // one with the same grade from the deck
        let (mut g, _) = listening("[AUTO](RC)[1/turn]:When your other unit is placed on (RC), search your deck for up to one card with the same grade as that unit, put it into your hand, and shuffle your deck.", "FL");
        let a = put(&mut g, 0, "T-YM", "BL");
        let one = g.new_card("T-YM", 0, "deck");
        placed(&mut g, a, "hand");
        assert_eq!(g.cards[&one].zone, "hand", "{:#?}", g.log_lines);
    }

    #[test]
    fn another_unit_with_the_name_of_the_called_one() {
        for (more, want) in [(false, 0), (true, 1)] {
            let (g, _) = use_it("Choose a card from your drop, and call it to (RC). If you have another unit with the same card name as that called unit, draw a card.", &|g, _| {
                g.players[0].drop.clear();
                g.players[0].hand.clear();
                g.new_card("T-G2", 0, "drop");
                if more { put(g, 0, "T-G2", "BR"); }
            });
            assert_eq!(g.players[0].hand.len(), want, "{more}: {:#?}", g.log_lines);
        }
    }

    #[test]
    fn calls_of_this_turn_know_their_zone() {
        const T: &str = "[CONT](RC):If you called one or more cards from your soul this turn, this unit gets [Power]+5000.";
        for (zone, want) in [("hand", 9000), ("soul", 14000)] {
            let (mut g, u) = with_card(T, "FL");
            let c = g.new_card("T-G2", 0, zone);
            g.call_to_one_of(0, c, &["BL".into()], false);
            let _ = g.check_timing();
            assert_eq!(g.power_of(u, false), want, "{zone}");
        }
        // guards are no rear-guards
        let (mut g, u) = with_card("[CONT](RC):If you called a rear-guard this turn, this unit gets [Power]+5000.", "FL");
        g.past.clear(); // the unit itself was called, too
        let c = g.new_card("T-G2", 0, "hand");
        g.call_to_gc(0, c, false);
        let _ = g.check_timing();
        assert_eq!(g.power_of(u, false), 9000);
        let c = g.new_card("T-G2", 0, "hand");
        g.call_to_one_of(0, c, &["BL".into()], false);
        let _ = g.check_timing();
        assert_eq!(g.power_of(u, false), 14000);
    }

    #[test]
    fn rides_and_reveals_of_this_turn_count() {
        let (mut g, u) = with_card("[CONT](RC):If you rode a grade 3 or greater unit this turn, this unit gets [Power]+5000.", "FL");
        assert_eq!(g.power_of(u, false), 9000);
        let v = g.new_card("T-G3", 0, "hand");
        let _ = g.ride_unit(0, v, false);
        let _ = g.check_timing();
        assert_eq!(g.power_of(u, false), 14000, "{:#?}", g.log_lines);
        const T: &str = "[ACT](RC):[COST][Reveal a \"Plain Two\" from hand], and look at the top card of your deck, and put it on the top of your deck.\n[CONT](RC):If you revealed a \"Plain Two\" from hand this turn, this unit gets [Power]+5000.";
        let (mut g, u) = with_card(T, "FL");
        g.new_card("T-G2", 0, "hand");
        assert_eq!(g.power_of(u, false), 9000);
        let _ = g.activate_ability(0, u, 0);
        assert_eq!(g.power_of(u, false), 14000, "{:#?}", g.log_lines);
    }

    #[test]
    fn a_draw_that_asks_where_the_card_came_from() {
        for (zone, want) in [("drop", 0), ("hand", 1)] {
            let (g, _) = use_it("Choose up to one \"Plain Two\" from your hand or drop, and call it to (RC). If you called a card from hand, draw a card.", &|g, _| {
                g.players[0].hand.clear();
                g.new_card("T-G2", 0, zone);
            });
            assert_eq!(g.players[0].hand.len(), want, "{zone}: {:#?}", g.log_lines);
        }
        // returning the unit to the hand is not the bottom of the deck
        let (g, _) = use_it("Draw a card. Choose a card from your hand, and put it into your soul. If you put a card on the bottom of your deck, draw two cards.", &|g, _| g.players[0].hand.clear());
        assert_eq!(g.players[0].hand.len(), 0, "{:#?}", g.log_lines);
    }

    #[test]
    fn states_and_markers_others_ask_for_are_reached() {
        // a Cradle marker lies on the unit, not on the circle
        let (mut g, u) = with_card("[CONT](RC):If your opponent has a rear-guard with a Cradle marker, this unit gets [Power]+5000.", "FL");
        let t = put(&mut g, 1, "T-G2", "FL");
        assert_eq!(g.power_of(u, false), 9000);
        g.put_cradle(t);
        assert_eq!(g.power_of(u, false), 14000);
        // any marker will do
        let (mut g, u) = with_card("[CONT](RC):If this unit is on a (RC) with a marker, this unit gets [Power]+5000.", "FL");
        assert_eq!(g.power_of(u, false), 9000);
        g.put_mark(0, "FL", "Infinity Eyes");
        assert_eq!(g.power_of(u, false), 14000);
        // [Deal] for a turn
        let who = std::cell::Cell::new(0);
        let (mut g, _) = use_it("Choose one of your other rear-guards, and until end of turn, it becomes [Deal] state, and gets [Power]+5000.", &|g, _| who.set(put(g, 0, "T-G2", "BL")));
        assert!(g.has_flag(who.get(), "deal"));
        assert_eq!(g.power_of(who.get(), false), 14000);
        let _ = g.end_phase(0);
        assert!(!g.has_flag(who.get(), "deal"));
    }

    /// UnisonDress goes from one vanguard to the next, for the rest of the fight.
    #[test]
    fn a_state_is_handed_on_by_riding() {
        const T: &str = "[AUTO]:When this unit is placed by riding from a unit in the UnisonDress state or a unit with \"Plain\" in its different card name from this unit, draw a card, and this unit is in the UnisonDress state until end of this fight.";
        let (mut g, u) = with_card(T, "FL");
        g.move_card(u, "drop", None, Some(true), false, false, false);
        let ride = |g: &mut GameState, id: &str| { let v = g.new_card(id, 0, "hand"); let _ = g.ride_unit(0, v, false); let _ = g.check_timing(); v };
        let v = ride(&mut g, "T-X");
        assert!(!g.has_flag(v, "unisondress"), "the unit below has another name");
        ride(&mut g, "T-G3");
        let v = ride(&mut g, "T-X");
        assert!(g.has_flag(v, "unisondress"), "{:#?}", g.log_lines);
        let _ = g.end_phase(0);
        assert!(g.has_flag(v, "unisondress"), "for the whole fight");
        let v = ride(&mut g, "T-X");
        assert!(g.has_flag(v, "unisondress"), "the one below was in that state: {:#?}", g.log_lines);
    }

    /// "Back Row (RC)/Hand": the row is asked only of the card on the field.
    #[test]
    fn a_row_is_not_asked_of_a_card_in_hand() {
        const T: &str = "[ACT]Back Row (RC)/Hand:[COST][put this card into drop], and draw a card.";
        for (place, want) in [("FL", 0), ("BL", 1), ("hand", 1)] {
            let (mut g, u) = with_card(T, if place == "hand" { "FL" } else { place });
            if place == "hand" { g.move_card(u, "hand", None, Some(true), false, false, false); }
            assert!(g.cards[&u].def.abilities[0].manual_note.is_none());
            assert_eq!(usize::from(watcher::check(&g, 0, u, 0, &EventData::default()).is_empty()), want, "{place}: {:?}", watcher::check(&g, 0, u, 0, &EventData::default()));
        }
    }

    #[test]
    fn interceptors_answer_to_put_on_gc() {
        const T: &str = "[AUTO]:When this unit is placed on (RC) or put on (GC), draw a card.";
        let (mut g, u) = listening(T, "FL");
        let n = g.players[0].hand.len();
        g.move_card(u, "field", Some("GC"), Some(true), false, false, false);
        g.emit(EventData { name: "intercept".into(), card: Some(u), ..Default::default() });
        let _ = g.check_timing();
        assert_eq!(g.players[0].hand.len(), n + 1, "{:#?}", g.log_lines);
    }

    /// 14.43: face-down cards in the bind zone count as not there.
    #[test]
    fn wings_look_at_face_up_cards_only() {
        const T: &str = "White Wings - [CONT](VC):This unit gets [Power]+5000.\nBlack Wings - [CONT](VC):This unit gets [Critical]+1.";
        let (mut g, _) = with_card("", "FL");
        g.cards_db().insert("T-AL".into(), CardDef::from_record(rec("T-AL", "Bright Alestiel", 3, 13000, T)));
        let old = g.vanguard(0).unwrap();
        g.move_card(old, "drop", None, Some(true), false, false, false);
        let v = put(&mut g, 0, "T-AL", "VC");
        let now = |g: &GameState| (g.power_of(v, false), g.critical_of(v));
        assert_eq!(now(&g), (13000, 1), "nothing is bound");
        let b = g.new_card("T-G2", 0, "bind");
        assert_eq!(now(&g), (13000, 2), "only even grades");
        let a = g.new_card("T-G3", 0, "bind");
        assert_eq!(now(&g), (13000, 1), "both");
        g.cards.get_mut(&b).unwrap().face_up = false;
        assert_eq!(now(&g), (18000, 1), "the even one lies face down");
        g.cards.get_mut(&a).unwrap().face_up = false;
        assert_eq!(now(&g), (13000, 1));
    }

    /// "<Dragon> in its race" is a Flame Dragon, too: no card is only a Dragon.
    #[test]
    fn a_word_in_the_race_is_enough() {
        const T: &str = "[CONT](RC):If your drop has two or more cards with <Dragon> in their races, this unit gets [Power]+5000.";
        let (mut g, u) = with_card(T, "FL");
        let power = g.power_of(u, false);
        for (id, race) in [("T-R1", "Flame Dragon"), ("T-R2", "Human"), ("T-R3", "Elf/Unison Dragon")] {
            let mut r = rec(id, id, 1, 8000, "");
            r.race = race.into();
            g.cards_db().insert(id.into(), CardDef::from_record(r));
        }
        g.players[0].drop.clear();
        for (id, more) in [("T-R1", 0), ("T-R2", 0), ("T-R3", 5000)] {
            g.new_card(id, 0, "drop");
            assert_eq!(g.power_of(u, false), power + more, "{id}");
        }
    }

    #[test]
    fn so_many_for_every_two_grades_of_their_vanguard() {
        let (g, _) = use_it("Choose one of your opponent's vanguards, and choose one of your opponent's rear-guards for every two grades of that unit. Retire all of those chosen rear-guards.", &|g, _| for c in ["FL", "FR"] { put(g, 1, "T-YM", c); });
        assert_eq!(g.units_in(1, "RC").len(), 1, "a vanguard of grade 2: {:#?}", g.log_lines);
        assert!(g.vanguard(1).is_some());
    }

    #[test]
    fn some_damage_cannot_be_turned_up() {
        let (mut g, _) = with_card("", "FL");
        g.cards_db().insert("T-DN".into(), CardDef::from_record(rec("T-DN", "Stays Down", 1, 7000, "[CONT]Damage:This card cannot be turned face up by abilities.")));
        g.players[0].damage.clear();
        for id in ["T-DN", "T-G2"] { let u = g.new_card(id, 0, "damage"); g.cards.get_mut(&u).unwrap().face_up = false; }
        assert_eq!(g.can_flip_up(0).len(), 1);
    }

    /// Rules 4.9.1.2: my left column is the right one of the opponent, and the Accel circles of
    /// both face each other crosswise (16.3.1.5.1.2.1).
    #[test]
    fn columns_run_across_the_table() {
        use crate::engine::state::{circle_info, column_of, is_front_circle};
        for (mine, theirs) in [("FL", "FR"), ("BL", "BR"), ("VC", "BC"), ("FR", "BL"), ("A1", "A2"), ("A2", "A1"), ("A3", "A4"), ("A5", "A6")] {
            assert_eq!(column_of(0, mine), column_of(1, theirs), "{mine} {theirs}");
        }
        let of_one = ["FL", "VC", "FR", "A1", "A2", "A3", "A4", "A5", "A6"].map(|c| column_of(0, c).unwrap());
        assert_eq!(of_one.iter().collect::<std::collections::HashSet<_>>().len(), 9, "each its own: {of_one:?}");
        assert!(["A1", "A2", "A3", "A4", "A9"].iter().all(|c| is_front_circle(c) && circle_info(c).1 == 1), "all in the front row");
        assert_eq!(column_of(0, "GC"), None);

        // where: on which circles of theirs the card can reach a unit from FL
        let hit = |text: &str, theirs: &[&str]| -> Vec<bool> {
            let (mut g, u) = with_card(&format!("[ACT](RC):{}", text), "FL");
            assert!(g.cards[&u].def.abilities[0].manual_note.is_none(), "{text}");
            let v: Vec<u64> = theirs.iter().map(|c| put(&mut g, 1, "T-G2", c)).collect();
            let _ = g.activate_ability(0, u, 0);
            let _ = g.check_timing();
            v.iter().map(|u| g.cards[u].zone != "field").collect()
        };
        assert_eq!(hit("Retire all of your opponent's rear-guards in the same column as this unit.", &["FL", "BL", "FR", "BR", "BC"]), [false, false, true, true, false]);
        assert_eq!(hit("Choose one of your opponent's rear-guards in the same column as this unit, and retire it.", &["FL", "BR"]), [false, true]);
        assert_eq!(hit("Choose one of your opponent's rear-guards, and retire all of your opponent's rear-guards in the same column as that unit.", &["FL", "BL"]), [true, true]);
        // the column picked by name is the one this player sees there: the bot takes one of three
        let v = hit("Choose a column, and retire all of your opponent's rear-guards in that column.", &["FL", "BL", "BC", "FR", "BR"]);
        assert!(v[0] == v[1] && v[3] == v[4] && v.iter().filter(|x| **x).count() <= 2 && !(v[0] && v[3]), "{v:?}");
        let (mut g, u) = with_card("[ACT](RC):Choose one of your opponent's front row rear-guards, bind it, and if it was bound, two of your units in the same column as that unit get [Power]+5000 until end of turn.", "FL");
        let b = put(&mut g, 0, "T-G2", "BL");
        let far = put(&mut g, 0, "T-G2", "FR");
        put(&mut g, 1, "T-G2", "FR");
        let _ = g.activate_ability(0, u, 0);
        assert_eq!([u, b, far].map(|x| g.power_of(x, false)), [14000, 14000, 9000], "{:#?}", g.log_lines);
        // and what left the table was in the column of this unit
        const T: &str = "[AUTO](RC):When your opponent's rear-guard in the same column as this unit is put into drop, draw a card.";
        for (circle, want) in [("BL", 0), ("BR", 1)] {
            let (mut g, _) = listening(T, "FL");
            let t = put(&mut g, 1, "T-G2", circle);
            let n = g.players[0].hand.len();
            g.retire_unit(t);
            let _ = g.check_timing();
            assert_eq!(g.players[0].hand.len() - n, want, "{circle}: {:#?}", g.log_lines);
        }
        // the same for its row, its state, and a way back to the hand
        for (text, circle, state, home, want) in [
            ("When your opponent's back row rear-guard is retired", "BC", "", false, 1),
            ("When your opponent's back row rear-guard is retired", "FL", "", false, 0),
            ("When your other front row rear-guard is returned to hand", "FR", "", true, 1),
            ("When your other front row rear-guard is returned to hand", "BR", "", true, 0),
            ("When your successful unit is retired from (RC)", "FR", "successful", false, 1),
            ("When your successful unit is retired from (RC)", "FR", "", false, 0),
        ] {
            let (mut g, _) = listening(&format!("[AUTO](RC):{}, draw a card.", text), "FL");
            let t = put(&mut g, if text.contains("opponent") { 1 } else { 0 }, "T-G2", circle);
            if !state.is_empty() { g.set_state(t, state, crate::cards::Duration::Turn); }
            let n = g.players[0].deck.len();
            if home { g.move_card(t, "hand", None, Some(true), false, false, false); } else { g.retire_unit(t); }
            let _ = g.check_timing();
            assert_eq!(n - g.players[0].deck.len(), want, "{text} {circle} {state}: {:#?}", g.log_lines);
        }
    }

    /// Every Accel gift brings one more circle in the front row; its unit gets the bonus and
    /// attacks from there, and a unit of the bot that boosts does not end up on it.
    #[test]
    fn accel_circles_are_front_row_circles() {
        let (mut g, _) = with_card("", "FL");
        for k in 1..=5 {
            let _ = g.resolve_gift(0, crate::cards::GiftType::Accel);
            assert_eq!(g.players[0].circle_list.last().unwrap(), &format!("A{k}"));
            let a = put(&mut g, 0, "T-G2", &format!("A{k}"));
            assert!(g.units_in(0, "frontRC").contains(&a), "A{k}");
            assert!(g.power_of(a, false) >= 14000, "A{k}: {}", g.power_of(a, false));
        }
        g.at_phase("battle");
        assert_eq!(g.attack_options(0).iter().filter(|o| o.card_uid.is_some_and(|u| g.cards[&u].circle.as_deref().is_some_and(|c| c.starts_with('A')))).count(), 5);
    }

    /// Any number of Accel circles: no circle lies on another one or on a pile, and both players
    /// share their columns.
    #[test]
    fn accel_circles_find_room_on_the_table() {
        use crate::ui::board::Layout;
        let mut g = seeker_table();
        for n in 0..=8usize {
            if n > 0 { let _ = g.resolve_gift(0, crate::cards::GiftType::Accel); }
            let snap = g.snapshot();
            assert_eq!(snap.players[0].circle_list.len(), 6 + n);
            let t = Layout::of(&snap);
            let mut row: Vec<f32> = snap.players[0].circle_list.iter().filter(|c| c.starts_with(['F', 'V', 'A'])).map(|c| t.pos(0, "field", Some(c)).x).collect();
            assert!(snap.players[0].circle_list.iter().filter(|c| c.starts_with('A')).all(|c| t.pos(0, "field", Some(c)).z == t.pos(0, "field", Some("VC")).z), "front row");
            let (damage, deck) = (t.pos(0, "damage", None).x, t.pos(0, "deck", None).x);
            row.extend([damage, deck]);
            row.sort_by(f32::total_cmp);
            assert!(row[0] == damage && *row.last().unwrap() == deck, "{n}: {row:?}");
            assert!(row.windows(2).all(|w| w[1] - w[0] > 0.6), "{n}: {row:?}");
            for (mine, theirs) in [("FL", "FR"), ("BR", "BL"), ("A1", "A2"), ("A4", "A3")] { assert_eq!(t.pos(0, "field", Some(mine)).x, t.pos(1, "field", Some(theirs)).x); }
        }
    }

    /// Each Protect II marker gives a unit that intercepts from there 10000 shield.
    #[test]
    fn protect_markers_add_up() {
        for n in 0..=2 {
            let mut g = seeker_table();
            let u = put(&mut g, 0, "T-G2", "FL");
            for _ in 0..n { g.players[0].markers.entry("FL".into()).or_default().push(crate::engine::state::GiftMarker { clan: crate::cards::GiftType::Protect, tier: 2 }); }
            g.turn_player = 1;
            let (a, v) = (g.vanguard(1).unwrap(), g.vanguard(0).unwrap());
            fight(&mut g, a, v);
            let _ = g.intercept(0, u);
            assert_eq!(g.cards[&u].circle.as_deref(), Some("GC"));
            assert_eq!(g.shield_of(u), g.cards[&u].def.shield + 10000 * n as i64);
        }
    }

    /// Conditions that no random game ever met: each in a situation where it has to hold.
    #[test]
    fn rare_conditions_can_be_met() {
        use crate::cards::Duration;
        type Do<'a> = &'a dyn Fn(&mut GameState, u64);
        fn step(g: &mut GameState, src: u64, text: &str) {
            let mut r = rec("T-DO", "The Doer", 1, 7000, &format!("[ACT](RC):{}", text));
            r.clan = "Royal Paladin".into();
            g.cards_db().insert("T-DO".into(), CardDef::from_record(r));
            let _ = src;
            let u = put(g, 0, "T-DO", "BR");
            assert!(g.cards[&u].def.abilities[0].manual_note.is_none(), "{text}");
            let _ = g.activate_ability(0, u, 0);
            let _ = g.check_timing();
            g.move_card(u, "drop", None, None, false, false, false);
            let _ = g.check_timing();
        }
        let cases: &[(&str, Do)] = &[
            ("If this unit is charging", &|g, u| g.set_state(u, "charging", Duration::Turn)),
            ("If this unit is engorged", &|g, u| g.set_state(u, "engorged", Duration::Turn)),
            ("If you played a normal order this turn", &|g, _| {
                let mut r = rec("T-ORD", "An Order", 0, 0, "Draw a card."); r.card_type = CardType::Order;
                g.cards_db().insert("T-ORD".into(), CardDef::from_record(r));
                let o = g.new_card("T-ORD", 0, "hand");
                let _ = g.play_order(0, o);
                let _ = g.check_timing();
            }),
            ("If your opponent's drive check or damage check revealed a trigger unit this turn", &|g, _| {
                let mut r = rec("T-CR", "A Critical", 0, 5000, ""); r.trigger = Some(crate::cards::TriggerType::Crit);
                g.cards_db().insert("T-CR".into(), CardDef::from_record(r));
                for _ in 0..2 { let t = g.new_card("T-CR", 1, "hand"); g.move_card(t, "deck", None, Some(false), false, false, false); }
                let _ = g.deal_damage(1, 1);
                let _ = g.check_timing();
            }),
            ("If your unit [Stand] by a card's ability this turn", &|g, u| { let o = put(g, 0, "T-G2", "FR"); g.set_rest(o, true); step(g, u, "Choose one of your other rear-guards, and [Stand] it."); for x in g.units_in(0, "RC") { g.set_rest(x, true); } step(g, u, "[Stand] all of your rear-guards."); }),
            ("If you Soul-charge this turn", &|g, u| step(g, u, "Soul-charge 1.")),
            ("If your other unit was placed on (RC) from deck this turn", &|g, u| { stack(g, &["T-G2"]); step(g, u, "Look at the top card of your deck, choose up to one card from among them, call it to (RC), and shuffle your deck."); if g.units_in(0, "RC").len() < 3 { let c = g.new_card("T-G2", 0, "deck"); g.call_to_one_of(0, c, &["BL".into()], false); let _ = g.check_timing(); } }),
            ("If a rear-guard was placed from your deck this turn", &|g, _| { let c = g.new_card("T-G2", 0, "deck"); g.call_to_one_of(0, c, &["BL".into()], false); let _ = g.check_timing(); }),
            ("If you called two or more cards from your deck this turn", &|g, _| { for k in ["BL", "FR"] { let c = g.new_card("T-G2", 0, "deck"); g.call_to_one_of(0, c, &[k.into()], false); } let _ = g.check_timing(); }),
            ("During your turn, if any player's rear-guard was put on the bottom of their deck this turn", &|g, _| { let o = put(g, 1, "T-G2", "FR"); g.move_card(o, "deck", None, Some(false), true, false, false); let _ = g.check_timing(); }),
            ("If a new card was put into your damage this turn", &|g, _| { let _ = g.deal_damage(0, 1); let _ = g.check_timing(); }),
            ("If your vanguard attacked two or more times this turn", &|g, _| { let (a, v) = (g.vanguard(0).unwrap(), g.vanguard(1).unwrap()); fight(g, a, v); fight(g, a, v); }),
            ("If your opponent has three or less rear-guards and you have two or more rear-guards", &|g, _| { put(g, 0, "T-G2", "BL"); }),
        ];
        for (when, act) in cases {
            let (mut g, u) = with_card(&format!("[CONT](RC):{}, this unit gets [Power]+10000.", when), "FL");
            assert!(!g.cards[&u].def.abilities.is_empty() && g.cards[&u].def.abilities[0].manual_note.is_none(), "{when}: not read");
            let abs = g.cards[&u].def.abilities.clone();
            g.hear(&abs);
            assert_eq!(g.power_of(u, false), 9000, "{when}: before");
            act(&mut g, u);
            assert!(g.power_of(u, false) >= 19000, "{when}: {} {:#?}", g.power_of(u, false), g.log_lines);
        }
        // an amount of its own Power gives something else
        let (mut g, u) = with_card("[CONT](RC):If this unit's [Power] is 20000 or greater, this unit gets [Critical]+1.", "FL");
        assert_eq!(g.critical_of(u), 1);
        g.add_mods(u, &crate::cards::StatMods { power: 11000, ..Default::default() }, Duration::Turn);
        assert_eq!(g.critical_of(u), 2);
        // three or less, with itself
        let (mut g, u) = with_card("[CONT](RC):If you have three or less rear-guards, this unit gets [Power]+3000, and \"Boost\".", "FL");
        assert_eq!(g.power_of(u, false), 12000);
        for c in ["FR", "BL", "BR"] { put(&mut g, 0, "T-G2", c); }
        assert_eq!(g.power_of(u, false), 9000);
        // events of the other side
        play_out(&[
            ("When your opponent's card is put into their hand from their bind", "FL", &|g, _| { let c = g.new_card("T-G2", 1, "bind"); g.move_card(c, "hand", None, Some(false), false, false, false); }, 1),
            ("When a dominated unit attacks during your turn", "FL", &|g, _| { let t = put(g, 1, "T-G2", "FR"); g.set_state(t, "dominated", Duration::Turn); let v = g.vanguard(1).unwrap(); fight(g, t, v); }, 1),
        ]);
    }

    /// A token goes to the drop zone and is gone at once, but it was a unit that was retired.
    #[test]
    fn a_retired_token_is_noticed() {
        fn tok(g: &mut GameState, p: usize, circle: &str) -> u64 {
            let u = g.create_pseudo(p, "shadow army", "hand").unwrap();
            g.move_card(u, "field", Some(circle), Some(true), false, false, false);
            u
        }
        for (when, p) in [("When your Shadow Army token is retired from (RC) during your turn", 0), ("When your rear-guard is retired", 0), ("When your opponent's rear-guard is retired", 1), ("When your opponent's rear-guard is put into drop", 1), ("When your other unit is retired", 0)] {
            for real in [false, true] {
                if real && when.contains("token") { continue; }
                let (mut g, u) = with_card(&format!("[AUTO](RC):{}, draw a card.", when), "FL");
                let abs = g.cards[&u].def.abilities.clone();
                g.hear(&abs);
                let t = if real { put(&mut g, p, "T-G2", "FR") } else { tok(&mut g, p, "FR") };
                let hand = g.players[0].hand.len();
                g.retire_unit(t);
                let _ = g.check_timing();
                assert_eq!(g.players[0].hand.len() - hand, 1, "{when} (a card: {real})");
            }
        }
        for (when, p) in [("If your opponent's rear-guard was retired this turn", 1), ("If your rear-guard was retired this turn", 0), ("If two or more of any player's units were retired this turn", 0), ("If one or more of your Shadow Army tokens were retired this turn", 0)] {
            let (mut g, u) = with_card(&format!("[CONT](RC):{}, this unit gets [Power]+10000.", when), "FL");
            let abs = g.cards[&u].def.abilities.clone();
            g.hear(&abs);
            assert_eq!(g.power_of(u, false), 9000, "{when}: before");
            for c in ["FR", "BR"] { let t = tok(&mut g, p, c); g.retire_unit(t); }
            let _ = g.check_timing();
            assert_eq!(g.power_of(u, false), 19000, "{when}");
        }
        // it is nowhere, and nothing can bring it back
        let (mut g, _) = with_card("[CONT](RC):This unit gets [Power]+1000.", "FL");
        let t = tok(&mut g, 0, "FR");
        g.retire_unit(t);
        assert!(!g.there(t) && !g.players[0].drop.contains(&t));
        g.move_card(t, "hand", None, Some(true), false, false, false);
        g.call_unit(0, t, "FR", true);
        assert!(!g.players[0].hand.contains(&t) && g.players[0].circles.get("FR").is_none(), "{:?}", g.log_lines);
    }

    /// "it gets [AUTO]:When this unit is retired from (RC), ...": the unit loses what it was given
    /// when it leaves, but this still answers.
    #[test]
    fn given_abilities_see_their_unit_leave() {
        for (to, zone, more) in [("put this card into hand", "hand", 1), ("put this card into soul", "soul", 0), ("you may put this card into soul", "soul", 0), ("call this card to (RC)", "field", 0), ("draw a card", "drop", 1)] {
            let (mut g, u) = with_card(&format!("[ACT](RC):Choose one of your other rear-guards, and it gets \"[AUTO]:When this unit is retired from (RC), {}.\" until end of turn.", to), "FL");
            let (o, other) = (put(&mut g, 0, "T-G2", "FR"), put(&mut g, 0, "T-G2", "BR"));
            g.move_card(other, "hand", None, None, false, false, false);
            let _ = g.activate_ability(0, u, 0);
            let _ = g.check_timing();
            assert_eq!(g.cards[&o].def.abilities.len(), 1, "{to}");
            let hand = g.players[0].hand.len();
            g.retire_unit(o);
            let _ = g.check_timing();
            assert_eq!((g.cards[&o].zone.as_str(), g.players[0].hand.len() - hand), (zone, more), "{to}");
            assert!(g.cards[&o].def.abilities.is_empty() && g.parting.is_empty(), "{to}: it had it for one departure");
            // without the ability nothing happens
            let _ = g.call_unit(0, other, "BR", true);
            g.retire_unit(other);
            let _ = g.check_timing();
            assert_eq!(g.cards[&other].zone, "drop");
        }
        // for a guardian: until end of that battle
        let (mut g, u) = with_card("[AUTO]:When this unit is put on (GC), until end of that battle, this unit gets \"[AUTO]:When this unit is retired from (GC), you may put this card into soul.\", and [Shield]+5000.", "hand");
        let abs = g.cards[&u].def.abilities.clone();
        g.hear(&abs);
        let (a, v) = (g.vanguard(1).unwrap(), g.vanguard(0).unwrap());
        g.turn_player = 1;
        fight(&mut g, a, v);
        g.move_card(u, "hand", None, Some(true), false, false, false);
        g.call_to_gc(0, u, false);
        let _ = g.check_timing();
        assert_eq!(g.cards[&u].def.abilities.len(), 2, "{:#?}", g.log_lines);
        g.retire_unit(u);
        let _ = g.check_timing();
        assert_eq!(g.cards[&u].zone, "soul", "{:#?}", g.log_lines);
    }

    #[test]
    #[ignore]
    fn corpus_coverage() {
        let path = std::env::var("VG_CORPUS").expect("set VG_CORPUS");
        let list: Vec<serde_json::Value> = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        type Part = (TextReport, [usize; 4], Vec<String>);
        let work = |part: &[serde_json::Value]| -> Part {
            let mut sum = TextReport::default();
            let mut n = [0usize; 4]; // cards full, orders, known, full
            let mut bad = Vec::new();
            for c in part {
                let r = crate::scraper::record_from_api(c);
                let is_order = r.card_type == CardType::Order;
                let raw = r.text.clone();
                let d = CardDef::from_record(r);
                if is_order {
                    n[1] += 1;
                    // the abilities it has besides what it does when it is played
                    let rep = d.text_report.as_ref();
                    let quiet = rep.is_none_or(|t| t.partial + t.none == 0);
                    bad.extend(rep.into_iter().flat_map(|t| &t.notes).map(|x| format!("A{} || {} {}", c["regulation"].as_str().unwrap_or(""), d.id, x)));
                    if !d.order.as_ref().unwrap().known { bad.push(format!("U || {}", raw)); }
                    if d.order.as_ref().unwrap().known { n[2] += 1; if textparse::order_is_full(&raw) { n[3] += usize::from(quiet); } else { bad.push(format!("O{} || [ORDER] @{}@: {}", c["regulation"].as_str().unwrap_or(""), textparse::order_stuck(), raw)); } }
                    continue;
                }
                let rep = d.text_report.unwrap();
                sum.full += rep.full; sum.partial += rep.partial; sum.none += rep.none;
                if rep.partial + rep.none == 0 { n[0] += 1; }
                bad.extend(rep.notes.iter().map(|x| format!("{} || {}", c["regulation"].as_str().unwrap_or(""), x)));
            }
            (sum, n, bad)
        };
        let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
        let parts: Vec<Part> = std::thread::scope(|s| {
            let h: Vec<_> = list.chunks(list.len() / threads + 1).map(|p| s.spawn(|| work(p))).collect();
            h.into_iter().map(|x| x.join().unwrap()).collect()
        });
        let mut sum = TextReport::default();
        let (mut cards_full, mut orders, mut orders_known, mut orders_full) = (0, 0, 0, 0);
        let mut bad: Vec<String> = Vec::new();
        for (r, n, b) in parts {
            sum.full += r.full; sum.partial += r.partial; sum.none += r.none;
            cards_full += n[0]; orders += n[1]; orders_known += n[2]; orders_full += n[3];
            bad.extend(b);
        }
        let tot = sum.full + sum.partial + sum.none;
        println!("abilities {} full {} ({}%) partial {} none {} | cards fully automatic {} of {} | orders {} known {} full {}", tot, sum.full, sum.full * 100 / tot, sum.partial, sum.none, cards_full, list.len() - orders, orders, orders_known, orders_full);
        std::fs::write(std::env::temp_dir().join("vg_unparsed.txt"), bad.join("\n@@")).unwrap();
    }

    /// Prints what the parser made of random abilities, to compare with their text.
    #[test]
    #[ignore]
    fn show_readings() {
        use rand::{rngs::StdRng, seq::SliceRandom, SeedableRng};
        let list: Vec<serde_json::Value> = serde_json::from_str(&std::fs::read_to_string(std::env::var("VG_CORPUS").expect("set VG_CORPUS")).unwrap()).unwrap();
        // VG_OUT=file: everything, as [card number, text, reading], to compare with a script
        if let Ok(out) = std::env::var("VG_OUT") {
            let read = |part: &[serde_json::Value]| -> Vec<(String, String, String)> {
                part.iter().flat_map(|c| {
                    textparse::READ.with(|r| r.borrow_mut().clear());
                    let d = CardDef::from_record(crate::scraper::record_from_api(c));
                    let mut v = textparse::READ.with(|r| r.borrow().iter().map(|(t, x)| (d.id.clone(), t.clone(), x.clone())).collect::<Vec<_>>());
                    if let Some(o) = &d.order { v.push((d.id.clone(), format!("ORDER {}", o.text), format!("known={} if={:?} ease={:?}\n    DO {:?}\n    PAID {:?}", o.known, o.needs, o.ease, o.does, o.cost))); }
                    v
                }).collect()
            };
            let all: Vec<_> = std::thread::scope(|s| {
                let h: Vec<_> = list.chunks(list.len() / 4 + 1).map(|p| s.spawn(move || read(p))).collect();
                h.into_iter().flat_map(|x| x.join().unwrap()).collect()
            });
            std::fs::write(out, serde_json::to_string(&all).unwrap()).unwrap();
            return;
        }
        let mut rng = StdRng::seed_from_u64(std::env::var("VG_SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(0));
        let only = std::env::var("VG_WORDS").ok().map(|w| regex::Regex::new(&w).unwrap());
        for c in list.choose_multiple(&mut rng, list.len()).take(if only.is_some() { list.len() } else { 60 }) { CardDef::from_record(crate::scraper::record_from_api(c)); }
        let mut all = textparse::READ.with(|r| r.borrow().clone());
        all.retain(|x| only.as_ref().is_none_or(|o| o.is_match(&x.0) || o.is_match(&x.1)));
        let short = regex::Regex::new(r#"(?:, )?\w+: (?:false|None|\[\]|0|0\.0|StatMods \{ \})"#).unwrap();
        for (t, r) in all.choose_multiple(&mut rng, std::env::var("VG_N").ok().and_then(|s| s.parse().ok()).unwrap_or(45)) { println!("■ {}\n    {}", t.replace('\n', " / "), short.replace_all(r, "")); }
    }

    /// Bots play each other with decks of random real cards. Looks for crashes,
    /// games that never end and cards that get lost or doubled.
    #[test]
    #[ignore]
    fn random_real_decks() {
        use rand::{rngs::StdRng, seq::SliceRandom, SeedableRng};
        let path = std::env::var("VG_CORPUS").expect("set VG_CORPUS");
        let games: u64 = std::env::var("VG_GAMES").ok().and_then(|s| s.parse().ok()).unwrap_or(400);
        let first: u64 = std::env::var("VG_SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(0);
        let list: Vec<serde_json::Value> = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let list: Vec<CardDataRecord> = std::thread::scope(|s| {
            let h: Vec<_> = list.chunks(list.len() / 4 + 1).map(|p| s.spawn(move || p.iter().map(crate::scraper::record_from_api).collect::<Vec<_>>())).collect();
            h.into_iter().flat_map(|x| x.join().unwrap()).collect()
        });
        // stop starting new games after this many seconds
        let secs: u64 = std::env::var("VG_SECS").ok().and_then(|s| s.parse().ok()).unwrap_or(3600);
        // VG_THINK=48: both sides think ahead as in a real match, with so many futures for a question
        let think: Option<usize> = std::env::var("VG_THINK").ok().and_then(|s| s.parse().ok());
        let begin = std::time::Instant::now();
        let played = std::sync::atomic::AtomicU64::new(0);
        let threads = 4u64;
        // VG_TALLY=file: which conditions were asked how often, and how often they were true
        let sums = std::env::var("VG_TALLY").ok();
        let all = std::sync::Mutex::new(crate::cards::effects::tally::Sums::new());
        let done = std::sync::Mutex::new(crate::cards::effects::tally::Sums::new());
        let bad: Vec<String> = std::thread::scope(|s| {
            let h: Vec<_> = (0..threads).map(|t| { let (list, played, all, done, tally) = (&list, &played, &all, &done, sums.is_some()); s.spawn(move || {
                let mut bad: Vec<String> = Vec::new();
                crate::cards::effects::tally::ON.with(|o| o.set(tally));
                for seed in (first..first + games).filter(|x| x % threads == t) {
                    if begin.elapsed().as_secs() >= secs { break; }
                    let before = bad.len();
                    let mut rng = StdRng::seed_from_u64(seed);
                    // two clans or nations, about 40 cards of each
                    let mut db = CardDb::load();
                    let mut decks = Vec::new();
                    for side in 0..2 {
                        let any = list.choose(&mut rng).unwrap().clone();
                        let group = |r: &CardDataRecord| if any.clan.is_empty() { r.nation == any.nation } else { r.clan == any.clan };
                        let mut pool: Vec<CardDef> = Vec::new();
                        for _ in 0..900 {
                            let r = list.choose(&mut rng).unwrap().clone();
                            if group(&r) && pool.len() < 45 { pool.push(CardDef::from_record(r)); }
                        }
                        let mut main = Vec::new();
                        let mut g = Vec::new();
                        for (gr, n) in [(0, 17), (1, 14), (2, 11), (3, 8)] {
                            let c: Vec<&CardDef> = pool.iter().filter(|c| c.card_type != CardType::G && c.grade == gr).collect();
                            for k in 0..n { main.push(if c.is_empty() { format!("T-F{}", gr) } else { c[k % c.len()].id.clone() }); }
                        }
                        for c in pool.iter().filter(|c| c.card_type == CardType::G).take(8) { g.push(c.id.clone()); }
                        for c in pool { db.cards.insert(c.id.clone(), c); }
                        decks.push(DeckList { name: format!("r{}", side), format: Format::Premium, main, ride: vec![], g, starter: None });
                    }
                    for gr in 0..4 { let mut r = rec(&format!("T-F{}", gr), "Filler", gr, 5000 + 2000 * gr as i64, ""); r.clan.clear(); db.cards.insert(r.id.clone(), CardDef::from_record(r)); }
                    let start = std::time::Instant::now();
                    let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        let mut g = GameState::new(db, Format::Premium, GameMode::VsBot, seed, [decks[0].clone(), decks[1].clone()], None, None);
                        if let Some(n) = think { g.mind.skill = [crate::engine::bot::Skill::Thinker(crate::engine::bot::think::Effort { width: 8, futures: n, turns: 2 }); 2]; }
                        let ended = matches!(g.run(), Err(EngineStop::GameOver));
                        // every card is in exactly one place
                        let mut seen = std::collections::HashMap::new();
                        for p in &g.players {
                            for u in p.hand.iter().chain(&p.deck).chain(&p.drop).chain(&p.damage).chain(&p.soul).chain(&p.bind).chain(&p.gzone).chain(&p.order).chain(&p.crest).chain(&p.music).chain(&p.trigger).chain(&p.gc).chain(&p.hearts).chain(&p.removed).chain(p.circles.values()).chain(&p.mate).chain(&p.ridedeck).chain(&p.locked).chain(&p.attached).chain(&p.prison).chain(&p.gauge).chain(&p.memory) {
                                *seen.entry(*u).or_insert(0) += 1;
                            }
                        }
                        // an erased token is nowhere
                        let lost: Vec<String> = g.cards.values().filter(|c| seen.get(&c.uid).copied().unwrap_or(0) != i32::from(c.zone != crate::engine::state::GONE)).map(|c| format!("{} in {} x{}", c.def.id, c.zone, seen.get(&c.uid).copied().unwrap_or(0))).collect();
                        (ended, lost)
                    }));
                    match out {
                        Err(e) => bad.push(format!("seed {} crashed: {:?}", seed, e.downcast_ref::<String>())),
                        Ok((false, _)) => bad.push(format!("seed {} did not end", seed)),
                        Ok((_, lost)) if !lost.is_empty() => bad.push(format!("seed {}: {:?}", seed, &lost[..lost.len().min(4)])),
                        _ => {}
                    }
                    let took = start.elapsed().as_secs_f32();
                    if took > 5.0 && think.is_none() { bad.push(format!("seed {} took {:.1}s", seed, took)); }
                    for b in &bad[before..] { println!("  {}", b); }
                    played.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if tally { crate::cards::effects::tally::close(); }
                }
                let mut all = all.lock().unwrap();
                for (k, (n, y, c)) in crate::cards::effects::tally::take() { let e = all.entry(k).or_insert((0, 0, c)); e.0 += n; e.1 += y; }
                let mut done = done.lock().unwrap();
                for (k, (n, y, c)) in crate::cards::effects::tally::take_done() { let e = done.entry(k).or_insert((0, 0, c)); e.0 += n; e.1 += y; }
                bad
            }) }).collect();
            h.into_iter().flat_map(|x| x.join().unwrap()).collect()
        });
        if let Some(p) = &sums { std::fs::write(p, serde_json::to_string(&*all.lock().unwrap()).unwrap()).unwrap(); std::fs::write(format!("{p}.done"), serde_json::to_string(&*done.lock().unwrap()).unwrap()).unwrap(); }
        println!("{} games in {:.0}s, {} problems", played.into_inner(), begin.elapsed().as_secs_f32(), bad.len());
        assert!(bad.is_empty());
    }

    /// Rainbow Jeweled Beast, Olpirais: only cards that were in the ride deck pay for it, from the
    /// soul and the drop zone together, and it does something else on each circle.
    #[test]
    fn cards_of_the_ride_deck_pay() {
        const TEXT: &str = "[AUTO]:When this unit is placed on (RC) or put on (GC), [COST][put a total of two cards from soul or drop that were in the ride deck into ride deck face up], and perform one of the following according to the circle this unit is on.<br>・(RC) ‐ Choose a card with the same card name as your vanguard from your soul or drop, and put it into hand.<br>・(GC) ‐ This unit gets [Shield] +15000 until end of that battle.";
        for (riders, circle) in [(2, "FL"), (1, "FL"), (2, "GC"), (1, "GC")] {
            let mut g = seeker_table();
            g.cards_db().insert("T-OL".into(), CardDef::from_record(rec("T-OL", "Olpirais", 1, 8000, TEXT)));
            let rode: Vec<u64> = (0..riders).map(|i| { let u = g.new_card("T-G2", 0, "ridedeck"); g.move_card(u, ["soul", "drop"][i], None, None, false, false, false); u }).collect();
            g.new_card("T-G2", 0, "drop");
            let same = g.new_card("T-TS", 0, "drop");
            if circle == "GC" { let (a, v) = (g.vanguard(1).unwrap(), g.vanguard(0).unwrap()); g.turn_player = 1; fight(&mut g, a, v); }
            let u = g.new_card("T-OL", 0, "hand");
            let abs = g.cards[&u].def.abilities.clone();
            g.hear(&abs);
            if circle == "GC" { g.call_to_gc(0, u, false); } else { g.call_unit(0, u, circle, false); }
            let _ = g.check_timing();
            let paid = riders == 2;
            for r in rode { let c = &g.cards[&r]; assert_eq!(c.zone == "ridedeck" && c.face_up, paid, "{riders} {circle}: {:#?}", g.log_lines); }
            assert_eq!(g.players[0].ridedeck.len(), if paid { 2 } else { 0 });
            assert_eq!(g.players[0].hand.contains(&same), paid && circle == "FL", "{riders} {circle}: {:#?}", g.log_lines);
            if circle == "GC" { assert_eq!(g.shield_of(u), if paid { 20000 } else { 5000 }, "{:#?}", g.log_lines); }
        }
    }

    /// The panel says what an attack is missing, not just that it must be "card".
    #[test]
    fn says_what_the_attacked_unit_must_be() {
        for (text, want) in [
            ("[AUTO](VC/RC):When this unit attacks a vanguard, if the battle opponent's [Power] is 8000 or less, draw a card.", "power 8000 or less"),
            ("[AUTO](RC):When this unit attacks a vanguard, if the battle opponent's [Power] is 12000 or greater, draw a card.", "power 12000 or greater"),
            ("[AUTO](RC):When this unit intercepts, if your vanguard is being attacked, draw a card.", "only while your vanguard is being attacked"),
        ] {
            let (g, u) = with_card(text, "FL");
            let w = watcher::scan(&g, 0).into_iter().find(|w| w.uid == u).unwrap();
            assert!(w.reasons.iter().any(|r| r.contains(want)), "{text}: {:?} {:?}", w.state, w.reasons);
        }
    }

    /// The reasons name everything a condition asks for, and say it is the vanguard they look at.
    #[test]
    fn reasons_say_what_is_missing() {
        for (text, want) in [
            ("[ACT](RC):If your vanguard is grade 4 or greater, [COST][Soul-Blast 1], and draw a card.", "your vanguard must be grade 4 or greater (now grade 3)"),
            ("[ACT](RC):If you have a grade 4 vanguard, [COST][Soul-Blast 1], and draw a card.", "your vanguard must be grade 4 (now grade 3)"),
            ("[ACT](RC):If your vanguard is \"Blaster Blade\", [COST][Soul-Blast 1], and draw a card.", "you must have a vanguard \"Blaster Blade\""),
            ("[ACT](RC):If your opponent has three or more rear-guards, [COST][Soul-Blast 1], and draw a card.", "your opponent must have 3 or more cards as rear-guard (now 0)"),
            ("[ACT](RC):If you have two or more units in the [overDress] state, [COST][Soul-Blast 1], and draw a card.", "you must have 2 or more Overdress cards on the field (now 0)"),
            ("[AUTO](RC):When this unit attacks a grade 3 or greater unit, if your (VC) has two or more Arms, this unit gets [Power] +10000 until end of that battle.", "you must have a vanguard with 2 or more Arms"),
            ("[AUTO](RC):When this unit attacks, if you have a vanguard with only one clan, this unit gets [Power] +5000 until end of that battle.", "you must have a vanguard with only one clan"),
            ("[AUTO](RC):When this unit attacks, if your vanguard is [Legion], this unit gets [Power] +3000 until end of that battle.", "your vanguard must be in Legion"),
        ] {
            let (mut g, u) = with_card(text, "FL");
            // of two clans
            let v = g.vanguard(0).unwrap();
            g.cards.get_mut(&v).unwrap().def.clan = "Royal Paladin/Shadow Paladin".into();
            let w = watcher::scan(&g, 0).into_iter().find(|w| w.uid == u).unwrap();
            assert!(w.reasons.iter().any(|r| r.contains(want)), "{text}: {:?} {:?}", w.state, w.reasons);
        }
    }

    /// Both players read the log. It does not name a card that only one of them can see, and it
    /// says the same thing once.
    #[test]
    fn the_log_does_not_tell_what_is_in_a_hand() {
        let ability = |zone: &str| format!("[AUTO]({zone}):At the end of the battle your \"Plain Two\" attacked a vanguard, if your vanguard is \"Chakrabarthi Divine Dragon, Nirvana\", [COST][Soul-Blast 2], draw a card.");
        for (zone, told) in [("Hand", 0), ("RC", 1)] {
            let (mut g, u) = with_card(&ability(zone), "BL");
            let abs = g.cards[&u].def.abilities.clone();
            assert_eq!(abs.len(), 1);
            g.hear(&abs);
            if zone == "Hand" { g.move_card(u, "hand", None, None, false, false, false); g.new_card("T-X", 0, "hand"); } else { put(&mut g, 0, "T-X", "BR"); }
            let (a, v) = (put(&mut g, 0, "T-G2", "FL"), g.vanguard(1).unwrap());
            fight(&mut g, a, v);
            auto_hit(&mut g, "battle_end", a, v);
            assert_eq!(g.log_lines.iter().filter(|l| l.contains("Test Knight") && l.contains("does not activate")).count(), told, "{zone}: {:#?}", g.log_lines);
        }
    }

    #[test]
    fn a_quick_shield_adds_power() {
        let mut g = seeker_table();
        let q = g.create_pseudo(0, "Quick Shield", "hand").unwrap();
        g.turn_player = 1;
        let (a, v) = (g.vanguard(1).unwrap(), g.vanguard(0).unwrap());
        fight(&mut g, a, v);
        g.at_phase("guard");
        let before = g.power_of(v, false);
        assert!(g.play_order(0, q).is_ok());
        assert_eq!(g.power_of(v, false) - before, 5000, "{:?}", g.log_lines);
    }

    #[test]
    fn guarding_rules_last_the_whole_turn() {
        // used in the main phase, long before there is a battle
        for (text, kind) in [("until end of turn, your opponent cannot intercept.", "intercept"), ("until end of turn, your opponent cannot call grade 2 or greater cards from hand to (GC).", "guard")] {
            for used in [false, true] {
                let (mut g, u) = with_card(&format!("[ACT](RC):[COST][Soul-Blast 1], and {text}"), "FL");
                let mut r = rec("T-INT", "Interceptor", 2, 9000, ""); r.skill = Some(crate::cards::SkillIcon::Intercept);
                g.cards_db().insert("T-INT".into(), CardDef::from_record(r));
                put(&mut g, 1, "T-INT", "FL");
                g.players[1].hand.clear();
                g.new_card("T-INT", 1, "hand");
                g.new_card("T-INT", 0, "soul");
                g.at_phase("main");
                if used { assert!(g.activate_ability(0, u, 0).is_ok()); }
                let v = g.vanguard(1).unwrap();
                fight(&mut g, u, v);
                g.at_phase("guard");
                let n = g.guard_options(1).iter().filter(|o| o.kind == kind).count();
                assert_eq!(n, usize::from(!used), "{text} used {used}: {:?}", g.log_lines);
                // the next turn it is over
                if used {
                    g.battle = None;
                    g.expire(crate::cards::Duration::Turn);
                    fight(&mut g, u, v);
                    assert_eq!(g.guard_options(1).iter().filter(|o| o.kind == kind).count(), 1, "{text} still there the next turn");
                }
            }
        }
    }

    #[test]
    fn many_grade_effects_stay_fast() {
        let mut g = seeker_table();
        let aura = |n: usize| format!("[CONT](RC):All of your grade {} or less units get [Power]+1000.\n[CONT](RC):If you have three or more grade {} or greater units, this unit gets [Power]+2000.", n % 4, n % 3);
        for (n, c) in ["FL", "FR", "BL", "BC", "BR"].into_iter().enumerate() {
            for p in 0..2 {
                let id = format!("T-A{p}{n}");
                let mut r = rec(&id, &id, 1, 7000, &if n == 0 { "[CONT](RC):This unit gets grade+1.".to_string() } else { aura(n + p) });
                r.clan = "Royal Paladin".into();
                g.cards_db().insert(id.clone(), CardDef::from_record(r));
                put(&mut g, p, &id, c);
            }
        }
        g.hears.insert("cont:grade".into());
        let changed = g.players[0].circles["FL"];
        assert_eq!(g.grade_of(changed), 2);
        let start = std::time::Instant::now();
        for _ in 0..20 { g.snapshot(); }
        assert!(start.elapsed().as_secs_f32() < 2.0, "20 looks at the table took {:?}", start.elapsed());
    }

    /// Effects that were carried out and still changed nothing on the table.
    #[test]
    fn effects_that_used_to_do_nothing() {
        let table = |text: &str, at: &str| -> (GameState, u64) {
            let mut g = seeker_table();
            for (i, name, gr, t) in [("T-X", "Tested", 2, text), ("T-A", "One", 1, ""), ("T-B", "Two", 2, "")] {
                let mut r = rec(i, name, gr, 5000 + 2000 * gr as i64, t);
                r.clan.clear();
                g.cards_db().insert(i.into(), CardDef::from_record(r));
            }
            for p in 0..2 { for (z, n) in [("damage", 3), ("soul", 3), ("drop", 3), ("gzone", 1)] { for _ in 0..n { let u = g.new_card("T-B", p, z); g.cards.get_mut(&u).unwrap().face_up = true; } } g.players[p].energy = 5; }
            let u = if at.len() == 2 && at != "GC" { put(&mut g, 0, "T-X", at) } else { g.new_card("T-X", 0, if at == "GC" { "hand" } else { at }) };
            (g, u)
        };
        let act = |g: &mut GameState, u: u64| {
            assert_eq!(acts(g, u), 1, "{}", g.cards[&u].def.text);
            let _ = g.activate_ability(0, u, 0);
            let _ = g.check_timing();
        };
        // a card that is face up already cannot be turned face up
        let (mut g, u) = table("[ACT](RC):[COST][Soul-Blast 1], choose a card from your damage, and turn it face up.", "FL");
        let d = *g.players[0].damage.last().unwrap();
        g.cards.get_mut(&d).unwrap().face_up = false;
        act(&mut g, u);
        assert!(g.cards[&d].face_up);
        // "this unit" is retired for the cost: its column still counts (11.13)
        let (mut g, _) = table("[AUTO](RC):[Retire this unit] When your opponent's unit in the same column as this unit is retired during your turn, you may pay the cost. If you do, retire all of your opponent's rear-guards in the same column as this unit.", "FL");
        let foes: Vec<u64> = ["FR", "BR", "FL"].iter().map(|c| put(&mut g, 1, "T-A", c)).collect();
        g.retire_unit(foes[0]);
        let _ = g.check_timing();
        assert_eq!(foes.iter().map(|u| g.cards[u].zone.as_str()).collect::<Vec<_>>(), ["drop", "drop", "field"]);
        // a unit does not change places with itself
        let (mut g, u) = table("[ACT](RC):[COST][Counter-Blast 1], choose one of your rear-guards, and swap that unit's position with this unit.", "BL");
        put(&mut g, 0, "T-A", "FR");
        act(&mut g, u);
        assert_eq!(g.cards[&u].circle.as_deref(), Some("FR"));
        // the card that was put into the drop zone, the card that was discarded
        let (mut g, _) = table("[AUTO](RC):When your card is put into the drop from your damage, [COST][Counter-Blast 1], and call the card that was put into the drop to (RC) in the same column as this unit.", "FL");
        let d = g.players[0].damage[0];
        g.move_card(d, "drop", None, None, false, false, false);
        let _ = g.check_timing();
        assert_eq!(g.cards[&d].circle.as_deref(), Some("BL"));
        let (mut g, _) = table("[AUTO](RC):When your other card is discarded from hand during your turn, [COST][Counter-Blast 1], choose one of the discarded cards, and put it into hand.", "FL");
        let h = g.new_card("T-A", 0, "hand");
        g.discard_card(h);
        let _ = g.check_timing();
        assert_eq!(g.cards[&h].zone, "hand");
        // the name of this group has a comma in it
        let (mut g, u) = table("[ACT](RC):[COST][Counter-Blast 1], choose one of your <Hello, Happy World!> rear-guards, and it gets [Power]+5000 until end of turn.", "FL");
        let mut r = rec("T-H", "Drummer", 1, 7000, "");
        r.race = "Music/Hello, Happy World!".into();
        g.cards_db().insert("T-H".into(), CardDef::from_record(r));
        put(&mut g, 0, "T-A", "FR");
        let h = put(&mut g, 0, "T-H", "BL");
        act(&mut g, u);
        assert_eq!(g.power_of(h, false), 12000);
        // abilities of a card in the gauge
        let (mut g, u) = table("[ACT]:If this card is in your gauge, [COST][Soul-Blast 1], and call this card to a back row center (RC).", "gauge");
        act(&mut g, u);
        assert_eq!(g.cards[&u].circle.as_deref(), Some("BC"));
        // guardians: one goes to an open rear-guard circle, a dominated unit guards for me
        let guard = |text: &str| -> (GameState, u64) {
            let (mut g, u) = table(text, "GC");
            for c in ["FL", "FR", "BL", "BC"] { put(&mut g, 0, "T-A", c); }
            put(&mut g, 1, "T-A", "BL");
            g.turn_player = 1;
            let (a, v) = (g.vanguard(1).unwrap(), g.vanguard(0).unwrap());
            fight(&mut g, a, v);
            g.call_to_gc(0, u, false);
            let _ = g.check_timing();
            (g, u)
        };
        let (mut g, u) = guard("[AUTO](GC):When an attack does not hit, [COST][Counter-Blast 1], and move this unit to an open (RC).");
        let (a, v) = (g.vanguard(1).unwrap(), g.vanguard(0).unwrap());
        g.emit(EventData { name: "not_hit".into(), card: Some(a), target: Some(v), player: Some(1), ..Default::default() });
        let _ = g.check_timing();
        assert_eq!((g.cards[&u].circle.as_deref(), g.players[0].gc.len()), (Some("BR"), 0));
        let (g, _) = guard("[AUTO]:When this unit is placed on (GC), [COST][Counter-Blast 1], choose one of your opponent's grade 1 rear-guards in their back row, dominate it, and move it to your (GC).");
        assert_eq!((g.players[1].gc.len(), g.guard_shield_for(g.vanguard(0).unwrap())), (1, 10000));
    }

    /// Every rear-guard is locked when the vanguard with the Protect II gift is ridden.
    #[test]
    fn a_gift_finds_a_circle_with_all_units_locked() {
        let mut g = seeker_table();
        for c in ["FL", "FR", "BL", "BC", "BR"] { let u = put(&mut g, 0, "T-G2", c); g.lock(u, false); }
        g.players[0].gift_type.insert(crate::cards::GiftType::Protect, 2);
        let mut d = g.db.cards["T-G3"].clone();
        (d.id, d.gift) = ("T-PT".into(), Some(crate::cards::GiftType::Protect));
        g.cards_db().insert("T-PT".into(), d);
        let u = g.new_card("T-PT", 0, "drop");
        let _ = g.ride_unit(0, u, true);
        assert_eq!(g.players[0].markers.values().map(|v| v.len()).sum::<usize>(), 1);
    }

    /// A table full of the names, clans and kinds of cards that a card's text speaks of.
    /// `way` 0: this unit's battle on its player's turn, 1: main phase, 2: a battle on the other player's turn.
    /// `sort` 0: everything full, 1: open circles, the unit rests, 2: few cards, 3: tokens and locked cards.
    fn training_room(def: &CardDef, ab: &crate::cards::AbilityDef, way: usize, sort: usize, base: &CardDb) -> (GameState, u64, EventData) {
        use crate::cards::{types::OrderSubtype, SkillIcon, TriggerType};
        let text = textparse::normalize(&def.text);
        let all = |re: &str| -> Vec<String> {
            let mut v: Vec<String> = Vec::new();
            for c in regex::Regex::new(re).unwrap().captures_iter(&text) { let x = c[1].trim().trim_matches(',').trim().to_string(); if !v.contains(&x) { v.push(x); } }
            v
        };
        let names: Vec<String> = all(r#""([^"\[\]]{2,60})""#).into_iter().filter(|n| !matches!(n.as_str(), "Boost" | "Intercept" | "Twin Drive" | "Triple Drive" | "Resist")).take(7).collect();
        let mut kinds = all(r"<([^<>]{2,40})>");
        kinds.extend(all(r"\b([A-Z][A-Za-z'\-]+(?: [A-Z][A-Za-z'\-]+)*)"));
        kinds.push(def.race.clone());
        let race = kinds.join("/");
        let mut db = base.clone();
        db.cards.insert(def.id.clone(), def.clone());
        let mut n = 0;
        let mut make = |db: &mut CardDb, name: &str, grade: i32, f: &dyn Fn(&mut CardDataRecord)| -> String {
            n += 1;
            let id = format!("R{n}");
            let mut r = rec(&id, name, grade, 5000 + 3000 * grade as i64, "");
            r.clan = def.clan.clone(); r.nation = def.nation.clone(); r.race = race.clone();
            if grade == 1 || grade == 0 { r.skill = Some(SkillIcon::Boost); } else if grade == 2 { r.skill = Some(SkillIcon::Intercept); }
            f(&mut r);
            // "with the ... ability" looks for the word in the text
            let mut d = CardDef::from_record(r);
            if !name.starts_with("Plain") { d.text = text.clone(); }
            db.cards.insert(id.clone(), d);
            id
        };
        let (mut units, mut orders, mut g_units) = (Vec::new(), Vec::new(), vec![def.id.clone()]);
        for name in &names {
            for gr in [3, 2, 1, 0] { units.push(make(&mut db, name, gr, &|_| {})); }
            orders.push(make(&mut db, name, 1, &|r| { r.card_type = CardType::Order; r.subtype = Some(OrderSubtype::Set); }));
            g_units.push(make(&mut db, name, 4, &|r| r.card_type = CardType::G));
        }
        for gr in [3, 2, 1, 0] { for x in ["Any One", "Any Two", "Any Three"] { units.push(make(&mut db, &format!("{x} {gr}"), gr, &|_| {})); } }
        for (x, t) in [("Crit", TriggerType::Crit), ("Draw", TriggerType::Draw), ("Heal", TriggerType::Heal), ("Front", TriggerType::Front), ("Stand", TriggerType::Stand)] { units.push(make(&mut db, x, 0, &|r| r.trigger = Some(t))); }
        units.push(make(&mut db, "Any Four", 4, &|_| {}));
        units.push(make(&mut db, "Sentinel", 1, &|r| { r.sentinel = true; r.shield = 0; }));
        units.push(make(&mut db, "Rider", 3, &|r| r.persona = true));
        for (x, s) in [("Normal Order", OrderSubtype::Normal), ("Blitz Order", OrderSubtype::Blitz), ("Set Order", OrderSubtype::Set)] { for gr in [0, 3] { orders.push(make(&mut db, x, gr, &|r| { r.card_type = CardType::Order; r.subtype = Some(s); })); } }
        g_units.push(make(&mut db, "Some G Unit", 4, &|r| r.card_type = CardType::G));
        // one that answers to every name at once
        let star = make(&mut db, &if names.is_empty() { "The Star".to_string() } else { names.join(" ") }, 3, &|r| r.persona = true);
        let plain: Vec<String> = (0..4).map(|gr| make(&mut db, &format!("Plain {gr}"), gr, &|r| { r.race.clear(); r.skill = None; })).collect();
        let deck = DeckList { name: "t".into(), format: Format::Premium, main: vec![plain[1].clone(); 5], ride: vec![], g: vec![], starter: None };
        orders.push(make(&mut db, "A Prison", 0, &|r| { r.card_type = CardType::Order; r.subtype = Some(OrderSubtype::Set); r.race = "Prison".into(); }));
        let seed = sort as u64;
        let mut g = GameState::new(db, if sort % 2 == 0 { Format::Premium } else { Format::Standard }, GameMode::VsBot, seed, [deck.clone(), deck], None, None);
        // they use whatever they may, worth it or not
        g.mind.skill = [crate::engine::bot::Skill::Old; 2];
        g.turn = 6;
        for p in 0..2 {
            for (z, k) in if sort == 2 { [("deck", 1), ("hand", 20), ("drop", 20), ("soul", 30), ("bind", 20)] } else { [("deck", 1), ("hand", if sort == 0 { 1 } else { 5 }), ("drop", 1), ("soul", 1), ("bind", 1)] } {
                for (i, id) in units.iter().chain(&orders).enumerate() { if (i + sort) % k == 0 { let u = g.new_card(id, p, z); g.cards.get_mut(&u).unwrap().face_up = z != "deck" && !(z == "bind" && i % 7 == 6); } }
                if def.card_type != CardType::G { g.new_card(&def.id, p, z); }
            }
            for i in 0..if sort == 2 { 2 } else { 5 } { let u = g.new_card(&units[(i * 5 + sort) % units.len()], p, "damage"); g.cards.get_mut(&u).unwrap().face_up = i % 2 == 0; }
            for (i, id) in orders.iter().chain(units.iter().step_by(3)).enumerate() { let u = g.new_card(id, p, "order"); g.cards.get_mut(&u).unwrap().face_up = i % 5 != 4; }
            if sort == 1 { let u = g.players[p].damage[0]; g.move_card(u, "drop", None, None, false, false, false); let u = g.new_card(&orders[0], p, "damage"); g.cards.get_mut(&u).unwrap().face_up = true; }
            for (i, id) in g_units.iter().chain(&g_units).enumerate() { let u = g.new_card(id, p, "gzone"); g.cards.get_mut(&u).unwrap().face_up = i % 2 == 1; }
            for id in units.iter().step_by(4).chain([&star]) { g.new_card(id, p, "ridedeck"); }
            for id in plain.iter().take(3) { g.new_card(id, p, "prison"); }
            g.players[p].energy = 6;
            g.players[p].energy_max = 10;
        }
        g.turn_player = usize::from(way == 2);
        g.at_phase("main");
        let zone = ab.zones.iter().find(|z| z.as_str() != "VC" || way != 1).or(ab.zones.first()).map_or("RC", |z| z.as_str()).to_string();
        let mut src = 0;
        if zone != "VC" { put(&mut g, 0, &star, "VC"); } else { src = put(&mut g, 0, &def.id, "VC"); }
        let theirs = put(&mut g, 1, &plain[3], "VC");
        for (c, i) in [("FL", 0), ("FR", 2), ("BL", 3), ("BC", 9), ("BR", 14)] {
            if zone == "RC" && c == "FL" { src = put(&mut g, 0, &def.id, "FL"); continue; }
            if sort == 1 && matches!(c, "BC" | "BR" | "FR") { continue; }
            let u = put(&mut g, 0, &units[(i + sort) % units.len()], c);
            if c == "BC" || c == "FR" && sort == 0 { g.cards.get_mut(&u).unwrap().rest = true; }
        }
        if sort == 1 && src != 0 { g.cards.get_mut(&src).unwrap().rest = true; }
        for (c, i) in [("FL", 1), ("FR", 2), ("BL", 0), ("BC", 1), ("BR", 3)] {
            if sort == 1 && matches!(c, "FR" | "BR") { continue; }
            let u = put(&mut g, 1, &if sort % 2 == 0 { plain[i].clone() } else { units[(i * 3) % units.len()].clone() }, c);
            if c == "FR" || sort == 3 { g.cards.get_mut(&u).unwrap().rest = true; }
        }
        for p in 0..2 {
            g.players[p].markers.entry("BL".into()).or_default().push(crate::engine::state::GiftMarker { clan: crate::cards::GiftType::Force, tier: 1 });
            for m in all(r"\b([A-Z][a-z]+)(?: [Mm]arker)").into_iter().chain(["Cradle".to_string()]) { for c in ["VC", "FL", "BL", "BC"] { g.put_mark(p, c, &m); } }
            if sort % 2 == 1 {
                g.players[p].persona_ride = true;
                for u in g.units_in(p, "RC").into_iter().take(4) { g.players[p].turn_log.push(("called", u)); g.note_past("called", u, "hand", "RC"); }
                for u in g.units_in(p, "field") { g.add_mods(u, &crate::cards::StatMods { power: 60000, critical: 3, ..Default::default() }, crate::cards::Duration::Turn); }
                for u in g.units_in(p, "field") { for st in ["harmony", "engorged", "blazing", "hollowed", "charging", "successful", "deal", "zombie", "xoverdress", "overdress", "malwyrm", "unisondress", "sweetlink", "mental pollution", "friends", "brave", "darkness"] { g.set_state(u, st, crate::cards::Duration::Turn); } }
            }
        }
        if sort == 3 {
            g.battles = 3;
            for (p, c) in [(0, "BR"), (0, "FR"), (1, "BR"), (1, "BC")] { let u = g.players[p].circles[c]; g.lock(u, false); }
            let u = g.players[0].circles["BC"];
            g.move_card(u, "drop", None, None, false, false, false);
            let token = crate::engine::special::token_defs().find(|d| text.contains(&d.name) && d.pseudo.as_deref() == Some("token")).map_or("Plant".to_string(), |d| d.name.clone());
            let _ = g.call_token(0, &token, false, &crate::cards::effects::CallSpot::default().spot);
        }
        let friend = g.players[0].circles.get("BL").copied().unwrap_or(0);
        if way != 1 {
            let mine = if g.zone_tag(src) == "VC" || g.zone_tag(src) == "RC" { src } else { g.vanguard(0).unwrap() };
            // a rear-guard attacks now and then
            let mine = if sort == 3 && mine != src { friend } else { mine };
            let foe = if sort % 2 == 1 { g.players[1].circles["FL"] } else { theirs };
            let (a, t) = if way == 0 { (mine, theirs) } else { (foe, g.vanguard(0).unwrap()) };
            fight(&mut g, a, t);
            if let Some(b) = g.battle.as_mut() { b.hit = Some(way == 0); b.booster = Some(friend).filter(|_| way == 0); }
        }
        if way != 1 { let p = if way == 0 { 1 } else { 0 }; for i in [0, 2, 5] { let u = g.new_card(&units[i % units.len()], p, "hand"); g.call_to_gc(p, u, false); } }
        if zone == "GC" { src = g.new_card(&def.id, 0, "hand"); if way == 2 { g.call_to_gc(0, src, false); } else { g.move_card(src, "field", Some("GC"), Some(true), false, false, false); } }
        if src == 0 { src = g.new_card(&def.id, 0, &zone); g.cards.get_mut(&src).unwrap().face_up = true; }
        let on = ab.on.clone().unwrap_or_default().split('|').next().unwrap_or("").to_string();
        // the card the event is about lies where such a card would lie
        let gone = matches!(on.as_str(), "retired" | "put" | "discarded" | "drop") && sort > 0;
        let about = if on == "revealed" { g.new_card(&units[0], 0, "trigger") } else if gone { g.new_card(&units[sort], 0, "drop") } else if way == 1 { friend } else { src };
        if on == "rode_upon" { g.move_card(src, "soul", None, None, false, false, false); put(&mut g, 0, &star, "VC"); }
        let ev = EventData { name: on, card: Some(about), target: Some(theirs), player: Some(0), from: Some("hand".into()), by_uid: Some(friend), boosted: Some(src), ..Default::default() };
        g.pending.clear();
        (g, src, ev)
    }

    /// The training room: every automatic ability in VG_CORPUS runs a few times on a table made
    /// for it. VG_OUT gets those that never changed anything, with what the game said, and those
    /// whose cost or conditions were not met on any of the tables, with the reasons.
    #[test]
    #[ignore]
    fn every_ability_does_something() {
        let list: Vec<serde_json::Value> = serde_json::from_str(&std::fs::read_to_string(std::env::var("VG_CORPUS").unwrap()).unwrap()).unwrap();
        let base = CardDb::load();
        let seen = std::sync::Mutex::new(std::collections::HashSet::new());
        let (runs, idle, bad, dear, shut) = (std::sync::atomic::AtomicUsize::new(0), std::sync::Mutex::new(Vec::new()), std::sync::Mutex::new(Vec::new()), std::sync::Mutex::new(Vec::new()), std::sync::Mutex::new(Vec::new()));
        if std::env::var("VG_LOUD").is_err() { std::panic::set_hook(Box::new(|_| {})); }
        std::thread::scope(|s| for t in 0..4 {
            let (list, base, seen, runs, idle, bad, dear, shut) = (&list, &base, &seen, &runs, &idle, &bad, &dear, &shut);
            // `look` answers only where this is on
            s.spawn(move || { crate::cards::effects::tally::ON.with(|o| o.set(true)); for v in list.iter().skip(t).step_by(4) {
                let def = CardDef::from_record(crate::scraper::record_from_api(v));
                for (ai, ab) in def.abilities.iter().enumerate().filter(|(_, a)| a.kind != crate::cards::AbilityKind::Cont && a.manual_note.is_none()) {
                    let Some(crate::cards::AbilityEffect::Scripted(func)) = &ab.effect else { continue; };
                    if !seen.lock().unwrap().insert(ab.text.clone()) { continue; }
                    runs.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let mut said = Vec::new();
                    for (cost, out) in [(true, &dear), (false, &shut)] {
                        let mut why = Vec::new();
                        let fine = (0..12).any(|k| {
                            let (g, src, ev) = training_room(&def, ab, k % 3, k / 3 % 4, base);
                            let no = if cost { ab.cost.as_ref().map(|c| crate::engine::watcher::missing_cost(&g, 0, src, c)).unwrap_or_default() } else { crate::engine::watcher::check_free(&g, 0, src, ai, &ev) };
                            for n in &no { if !why.contains(n) { why.push(n.clone()); } }
                            no.is_empty()
                        });
                        if !fine { out.lock().unwrap().push(serde_json::json!([def.id, ab.text, ab.zones, why])); }
                    }
                    let changed = (0..24).any(|k| {
                        let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            let (mut g, src, ev) = training_room(&def, ab, k % 3, k / 3 % 4, base);
                            for _ in 0..k { rand::Rng::gen_range(&mut g.rng, 0..9); }
                            if let Some(c) = &ab.cost { if crate::engine::watcher::missing_cost(&g, 0, src, c).is_empty() { let _ = g.pay_cost(0, src, c); } }
                            let (before, from) = (g.look(), g.log_lines.len());
                            func(&mut crate::engine::ctx::AbilityCtx::new(&mut g, src, ev));
                            let after = g.look();
                            (before.0 != after.0 || before.1 != after.1 && !ab.text.to_lowercase().contains("shuffle") || g.over, g.log_lines[from.min(g.log_lines.len())..].join(" // "))
                        }));
                        match out {
                            Ok((yes, log)) => { if !yes && !said.contains(&log) { said.push(log); } yes }
                            Err(e) => { bad.lock().unwrap().push(serde_json::json!([def.id, ab.text, e.downcast_ref::<String>().cloned().or(e.downcast_ref::<&str>().map(|x| x.to_string()))])); true }
                        }
                    });
                    if !changed { idle.lock().unwrap().push(serde_json::json!([def.id, ab.text, said])); }
                }
            } });
        });
        let _ = std::panic::take_hook();
        let (idle, bad, dear, shut) = (idle.into_inner().unwrap(), bad.into_inner().unwrap(), dear.into_inner().unwrap(), shut.into_inner().unwrap());
        println!("{} abilities, {} never changed anything, {} stopped the game, {} could not be paid, {} never met their conditions", runs.into_inner(), idle.len(), bad.len(), dear.len(), shut.len());
        std::fs::write(std::env::var("VG_OUT").unwrap(), serde_json::to_string(&serde_json::json!({"idle": idle, "bad": bad, "dear": dear, "shut": shut})).unwrap()).unwrap();
    }

    /// The game can draw every sign in the names and texts of its cards, and no Japanese is left
    /// in the texts.
    #[test]
    fn every_sign_can_be_drawn() {
        use crate::ui::card_inspector::drawable;
        let ctx = eframe::egui::Context::default();
        crate::ui::theme::install(&ctx);
        let _ = ctx.run(Default::default(), |_| {});
        let shown = drawable("FL∀MMe-Glam ✽ Battler⁺ UP↑↑ Slow Kiss ―♡→ Spiny∧Spiky Astesice△Live Grave゠Zorga ReVaMP Ⅶ-03 ①⓪ ・《Brave》「Я」☆♪ ＋１ Fantôme");
        for font in [crate::ui::theme::display(20.0), eframe::egui::FontId::proportional(15.0)] {
            let missing: String = shown.chars().filter(|c| !ctx.fonts(|f| f.has_glyph(&font, *c))).collect();
            assert!(missing.is_empty(), "{missing}");
        }
        for (text, parts) in [
            ("[CONT](VC/RC):During your turn, if you have a card named \"Myth Guard, Sirius\" in your soul, このユニットの[Power] +3000.", 1),
            ("[AUTO][Generation Break 1]:[あなたの他のリアガードを１枚選び、呪縛する] When this unit is placed on (VC) or (RC), you may pay the cost. If you do, 相手のリアガードを１枚選び、呪縛する。", 1),
            ("自@(RC):When this unit attacks, [COST][Counter-Blast 1], and draw a card.", 1),
        ] {
            let d = CardDef::from_record(crate::scraper::record_from_api(&serde_json::json!({"card_number": "X", "card_name": "X", "card_kind": "1", "grade": "1", "tribe": "無", "text": text})));
            assert!(d.text.is_ascii() && d.race.is_empty(), "{}", d.text);
            assert_eq!((d.abilities.len(), d.text_report.as_ref().map(|r| r.status_label())), (parts, Some("FULL")), "{}: {:?}", d.text, d.text_report);
        }
    }

    /// What is missing is told in whole words: "4 cards ... in their names", "1 card ... in its name".
    #[test]
    fn amounts_are_told_in_the_plural() {
        for (many, told) in [("four", "put 4 cards with \"Dimensional Robo\" in their names from the field into your soul"), ("one", "put 1 card with \"Dimensional Robo\" in its name from the field into your soul")] {
            let text = format!("[ACT](RC):[Choose {many} of your rear-guards with \"Dimensional Robo\" in {} card name, and put {} into your soul] Draw a card.", if many == "one" { "its" } else { "their" }, if many == "one" { "it" } else { "them" });
            let (g, u) = with_card(&text, "FL");
            let cost = g.cards[&u].def.abilities[0].cost.clone().unwrap();
            assert_eq!(watcher::missing_cost(&g, 0, u, &cost), [format!("cannot pay: {told}")]);
        }
    }

    /// "[CONT](Trigger zone): ... gets grade +2", "[CONT](Deck): ... is also regarded as": only there.
    /// And a name that counts in one zone does not count while a deck is built (2.1.2).
    #[test]
    fn a_rule_counts_only_in_the_zone_printed_in_front_of_it() {
        let mut g = seeker_table();
        let sister = "[CONT](Trigger zone):If you have a vanguard with \"Seeker\" in its card name, this card gets grade +2.\n[CONT](RC):During your turn, this unit gets [Power] +2000.";
        for (zone, grade) in [("hand", 1), ("deck", 1), ("drop", 1), ("trigger", 3)] {
            let u = extra(&mut g, "Dash", 1, sister, zone);
            assert_eq!(g.grade_of(u), grade, "{zone}");
        }
        for (zone, grade) in [("hand", 1), ("trigger", 1), ("deck", 2)] {
            let u = extra(&mut g, "Driller", 1, "[CONT](Deck):This card gets grade +1.", zone);
            assert_eq!(g.grade_of(u), grade, "{zone}");
        }
        let weepl = CardDef::from_record(rec("T-W", "Weepl Fegen", 2, 9000, "[CONT](Deck):This card is also regarded as \"Weepl\"."));
        assert!(weepl.rules.more_names.is_empty());
        g.cards_db().insert("T-W".into(), weepl);
        for (zone, named) in [("deck", true), ("hand", false)] {
            let u = g.new_card("T-W", 0, zone);
            assert_eq!(crate::cards::effects::CardFilter { names: vec!["weepl".into()], ..Default::default() }.matches(&g, u, u), named, "{zone}");
        }
    }

    /// "When this card would be discarded, it may be discarded as a grade 3": for every cost and
    /// not just for [Stride]. "... as a grade 4 or 3 or 2 or 0": as the one that is asked for.
    #[test]
    fn a_card_pays_as_the_grade_it_may_be_discarded_as() {
        let price = |cost: &str, hand: &[(&str, i32, &str)]| {
            let (mut g, u) = with_card(&format!("[ACT](RC):[COST][{cost}], and draw a card."), "FL");
            for c in g.players[0].hand.clone() { g.move_card(c, "removed", None, Some(true), false, false, false); }
            for (name, grade, text) in hand { extra(&mut g, name, *grade, text, "hand"); }
            acts(&g, u)
        };
        const THREE: &str = "[CONT](Hand):When this card would be discarded, it may be discarded as a grade 3.";
        const MANY: &str = "[CONT](Hand):When this card would be discarded, it may be discarded as a grade 4 or 3 or 2 or 0.";
        let one = "discard a grade 3 card from hand";
        assert_eq!((price(one, &[("Plain", 2, "")]), price(one, &[("Scara", 2, THREE)]), price(one, &[("Curio", 1, MANY)])), (0, 1, 1));
        let alike = "discard two cards with the same grade from hand";
        assert_eq!((price(alike, &[("Plain", 1, ""), ("Knight", 3, "")]), price(alike, &[("Scara", 2, THREE), ("Knight", 3, "")]), price(alike, &[("Curio", 1, MANY), ("Early", 0, "")])), (0, 1, 1));
        // it is still what it is
        assert_eq!((price("discard a grade 2 card from hand", &[("Scara", 2, THREE)]), price("discard a grade 1 card from hand", &[("Curio", 1, MANY)])), (1, 1));
    }
}
