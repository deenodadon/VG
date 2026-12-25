//! The cards with an entry (src/cards/entries.txt) on the table: that they are offered when all is
//! met and only then, and that they do what is printed on them. The values of a card come from the
//! card list of the game, its text from the entry.
// Unfinished and not part of the build yet: "mod entries;" at the end of src/tests_mod.rs switches it on.
use super::*;
use crate::engine::bot::Stage;
use crate::engine::protocol::DecisionKind;
use serde_json::json;

type Answer<'a> = (&'a str, &'a dyn Fn(&DecisionRequest) -> Vec<usize>);

/// A card by its number, or one made before.
fn known(g: &mut GameState, id: &str) -> String {
    if !g.db.cards.contains_key(id) {
        let ix = crate::cards::index::shipped_index();
        assert!(crate::cards::entries::of(id).is_some(), "{id} has no entry");
        g.cards_db().insert(id.into(), CardDef::from_record(ix.cards[ix.by_id[id]].record.clone()));
    }
    let abs = g.db.cards[id].abilities.clone();
    g.hear(&abs);
    id.into()
}
/// A card made for the test: a grade 2 unit without a text, unless told otherwise.
fn made(g: &mut GameState, id: &str, more: serde_json::Value) {
    let mut v = json!({"id": id, "name": format!("Plain {id}"), "card_type": "unit", "grade": 2, "power": 10000, "shield": 5000, "clan": "Gear Chronicle", "text_rev": 1});
    v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    g.cards_db().insert(id.into(), CardDef::from_record(serde_json::from_value(v).unwrap()));
}
fn into(g: &mut GameState, p: usize, id: &str, zone: &str) -> u64 { let id = known(g, id); g.new_card(&id, p, zone) }
fn on(g: &mut GameState, p: usize, id: &str, circle: &str) -> u64 { let id = known(g, id); put(g, p, &id, circle) }
/// The first of the list is the top card.
fn top(g: &mut GameState, p: usize, ids: &[&str]) -> Vec<u64> { let mut v: Vec<u64> = ids.iter().rev().map(|n| into(g, p, n, "deck")).collect(); v.reverse(); v }
fn dmg(g: &mut GameState, p: usize, up: usize, down: usize) { for i in 0..up + down { let u = g.new_card("g2", p, "damage"); g.cards.get_mut(&u).unwrap().face_up = i < up; } }
/// Cards in the G zone, face up or face down.
fn gz(g: &mut GameState, id: &str, up: bool, n: usize) -> Vec<u64> { (0..n).map(|_| { let u = into(g, 0, id, "gzone"); g.cards.get_mut(&u).unwrap().face_up = up; u }).collect() }
fn vg(g: &mut GameState, p: usize, id: &str) -> u64 {
    if let Some(old) = g.vanguard(p) { g.move_card(old, "removed", None, Some(true), false, false, false); }
    let u = on(g, p, id, "VC");
    let _ = g.check_timing();
    u
}
/// A Premium match in the main phase of player 0. Nothing is in hand, soul, damage or drop; the
/// decks hold grade 0 fillers. "g0" to "g3" are cards without a text, "gu" is a G unit.
fn table(a: &str, b: &str) -> (GameState, u64, u64) {
    let mut g = seeker_table();
    for (grade, power) in [(0, 5000), (1, 8000), (2, 10000), (3, 12000)] { made(&mut g, &format!("g{grade}"), json!({"grade": grade, "power": power})); }
    made(&mut g, "f", json!({"name": "Filler", "grade": 0, "power": 4000, "clan": "Kagero"}));
    made(&mut g, "gu", json!({"grade": 4, "power": 15000, "card_type": "g"}));
    let (x, y) = (vg(&mut g, 0, a), vg(&mut g, 1, b));
    for p in 0..2 {
        let s = &mut g.players[p];
        s.hand.clear(); s.soul.clear(); s.damage.clear(); s.drop.clear(); s.deck.clear(); s.gzone.clear();
        for _ in 0..12 { g.new_card("f", p, "deck"); }
    }
    g.log_lines.clear();
    g.at_phase("main");
    (g, x, y)
}
/// Yes, the first cards, and "end" where a phase can be ended.
fn easy(r: &DecisionRequest) -> Vec<usize> {
    match r.kind {
        DecisionKind::YesNo => vec![0],
        DecisionKind::Action => vec![r.options.iter().position(|o| o.kind == "end").unwrap_or(0)],
        DecisionKind::Select => (0..r.min.max(1).min(r.max).min(r.options.len())).collect(),
    }
}
fn card(r: &DecisionRequest, u: u64) -> Vec<usize> { r.options.iter().position(|o| o.card_uid == Some(u)).map_or_else(|| easy(r), |i| vec![i]) }
fn no(_: &DecisionRequest) -> Vec<usize> { vec![1] }
fn none(_: &DecisionRequest) -> Vec<usize> { vec![] }
/// As many as may be chosen.
fn most(r: &DecisionRequest) -> Vec<usize> { (0..r.max.min(r.options.len())).collect() }
/// The option with these words.
fn say(words: &'static str) -> impl Fn(&DecisionRequest) -> Vec<usize> { move |r| r.options.iter().position(|o| o.label.contains(words)).map_or_else(|| easy(r), |i| vec![i]) }

/// Plays it as a person: a question is answered by the first rule whose words are in it, else by `easy`.
/// Returns all questions.
fn played(g: &mut GameState, rules: &[Answer], run: impl FnOnce(&mut GameState) -> Result<(), EngineStop> + Send) -> Vec<DecisionRequest> {
    let ((tx, msgs), (hand_in, rx)) = (std::sync::mpsc::channel(), std::sync::mpsc::channel());
    let mode = std::mem::replace(&mut g.mode, GameMode::Solo);
    (g.tx, g.rx) = (Some(tx), Some(rx));
    let mut asked: Vec<DecisionRequest> = Vec::new();
    std::thread::scope(|s| {
        let h = s.spawn(move || { let r = run(g); (g.tx, g.rx) = (None, None); g.mode = mode; r });
        while let Ok(m) = msgs.recv() {
            let Some((_, Some(req), _)) = update(m) else { continue };
            // an answer that is not taken, or no end in sight: leave the match, and say so
            if asked.len() > 200 || req.error.is_some() { asked.push(req); let _ = hand_in.send(DecisionAnswer::Quit); break; }
            let i = rules.iter().find(|r| req.prompt.contains(r.0)).map(|r| (r.1)(&req)).unwrap_or_else(|| easy(&req));
            asked.push(req.clone());
            let _ = hand_in.send(DecisionAnswer::Indices { seq: req.seq, indices: i, circle: None });
        }
        assert!(h.join().expect("no panic in the game").is_ok(), "stopped at {:?}", asked.last().map(|r| (&r.prompt, &r.error, r.options.iter().map(|o| &o.label).collect::<Vec<_>>())));
    });
    asked
}
/// What happened, and what was asked: for the message of a failed test.
fn told(g: &GameState, asked: &[DecisionRequest]) -> String {
    let mut s: String = g.log_lines.iter().map(|l| format!("\n      {l}")).collect();
    for r in asked { s += &format!("\n   ? {} {:?} {}-{}", r.prompt, r.options.iter().map(|o| o.label.as_str()).collect::<Vec<_>>(), r.min, r.max); }
    s
}
/// How many [ACT] abilities of this card the game offers.
fn offered(g: &GameState, u: u64) -> usize { g.act_abilities(0, "main").iter().filter(|o| o.card_uid == Some(u)).count() }
/// Uses the n-th [ACT] ability offered for this card.
fn act_n(g: &mut GameState, u: u64, n: usize, rules: &[Answer]) -> Vec<DecisionRequest> {
    let o = g.act_abilities(0, "main").into_iter().filter(|o| o.card_uid == Some(u)).nth(n).expect("offered");
    played(g, rules, |g| { g.activate_ability(0, u, o.ai_idx.unwrap())?; g.check_timing() })
}
fn act(g: &mut GameState, u: u64, rules: &[Answer]) -> Vec<DecisionRequest> { act_n(g, u, 0, rules) }
fn call(g: &mut GameState, u: u64, circle: &str, rules: &[Answer]) -> Vec<DecisionRequest> { let c = circle.to_string(); played(g, rules, move |g| { g.call_unit(0, u, &c, false); g.check_timing() }) }
fn ride(g: &mut GameState, p: usize, u: u64, rules: &[Answer]) -> Vec<DecisionRequest> { played(g, rules, |g| { g.ride_unit(p, u, false)?; g.check_timing() }) }
/// Attacks the vanguard of the other player.
fn battle(g: &mut GameState, u: u64, rules: &[Answer]) -> Vec<DecisionRequest> {
    let p = g.master(u);
    let v = g.vanguard(1 - p).unwrap();
    g.turn_player = p;
    g.at_phase("battle");
    let aim = |r: &DecisionRequest| card(r, v);
    let mut all: Vec<Answer> = rules.to_vec();
    all.push(("unit to attack", &aim));
    played(g, &all, |g| { g.emit(EventData { name: "attack_step".into(), player: Some(p), ..Default::default() }); g.check_timing()?; g.do_battle(p, u)?; g.check_timing() })
}
/// The whole turn of the player whose turn is next; a unit is ridden if there is one in hand.
fn turn(g: &mut GameState, rules: &[Answer]) -> Vec<DecisionRequest> { played(g, rules, |g| g.go_on(Stage::Start)) }
/// The Power of the attack, as the defending player reads it.
fn atk(asked: &[DecisionRequest]) -> i64 { asked.iter().find_map(|r| r.prompt.strip_prefix("Guard Step: ATK ")?.split(' ').next()?.parse().ok()).unwrap_or(-1) }
fn pow(g: &GameState, u: u64) -> i64 { g.power_of(u, true) }
/// Puts this G unit on the vanguard, without a cost.
fn stride(g: &mut GameState, id: &str, rules: &[Answer]) -> (u64, Vec<DecisionRequest>) {
    let u = into(g, 0, id, "gzone");
    let asked = played(g, rules, |g| { g.stride_on(0, u); g.check_timing() });
    (u, asked)
}
fn has_hand(g: &GameState, p: usize) -> usize { g.players[p].hand.len() }

#[test]
fn livarot() {
    // open damage, soul, from where: does it search, and which cost is left
    for (up, soul, from, comes) in [(1, 0, "hand", true), (0, 1, "hand", true), (1, 1, "hand", true), (0, 0, "hand", false), (1, 1, "drop", false)] {
        let (mut g, _, _) = table("g3", "g3");
        dmg(&mut g, 0, up, 1);
        for _ in 0..soul { into(&mut g, 0, "g1", "soul"); }
        let (one, two) = (top(&mut g, 0, &["g1"])[0], top(&mut g, 0, &["g2"])[0]);
        for c in ["FR", "BL", "BR"] { on(&mut g, 0, "g0", c); }
        let u = into(&mut g, 0, "V-TD11/003EN", from);
        let a = call(&mut g, u, "FL", &[]);
        let paid = if up > 0 { (0, soul) } else { (0, 0) };
        assert_eq!((g.zone_of(two), g.zone_of(one)), (if comes { "RC" } else { "deck" }, "deck"), "{from} {up} {soul} {}", told(&g, &a));
        if comes { assert_eq!((open_damage(&g), g.players[0].soul.len()), paid, "{}", told(&g, &a)); assert_eq!(g.cards[&two].circle.as_deref(), Some("BC"), "the only open circle {}", told(&g, &a)); }
        else { assert_eq!((open_damage(&g), g.players[0].soul.len()), (up, soul)); }
    }
    // ridden, too
    let (mut g, _, _) = table("g1", "g3");
    dmg(&mut g, 0, 1, 0);
    let (two, u) = (top(&mut g, 0, &["g2"])[0], into(&mut g, 0, "V-TD11/003EN", "hand"));
    let a = ride(&mut g, 0, u, &[]);
    assert_eq!(g.zone_of(two), "RC", "{}", told(&g, &a));
}

#[test]
fn twitterun() {
    // grade of the vanguard, face up cards in the G zone, did the opponent ride: is it offered
    for (v, up, rode, ok) in [("g3", 0, false, true), ("g2", 0, false, false), ("g3", 1, false, false), ("g3", 0, true, false)] {
        let (mut g, _, _) = table(v, "g2");
        if rode { into(&mut g, 1, "g3", "hand"); }
        g.turn_player = 1;
        turn(&mut g, &[]);
        g.turn_player = 0;
        let u = on(&mut g, 0, "G-BT06/104EN", "FL");
        gz(&mut g, "gu", true, up);
        let mut seen = 9;
        let a = played(&mut g, &[("Ride Step", &say("Don't ride"))], |g| { g.begin_turn(0)?; g.at_phase("main"); seen = offered(g, u); Ok(()) });
        assert_eq!(seen, ok as usize, "{v} {up} {rode} {}", told(&g, &a));
        if !ok { continue; }
        made(&mut g, "gb", json!({"text": "[CONT](RC)[Generation Break 1]:This unit gets [Power] +1000."}));
        let gb = on(&mut g, 0, "gb", "BL");
        let had = has_hand(&g, 0);
        assert_eq!(pow(&g, gb), 10000);
        act(&mut g, u, &[]);
        assert_eq!((g.zone_of(u), g.cards[&u].face_up, has_hand(&g, 0), pow(&g, gb)), ("gzone", true, had + 1, 11000), "it counts as a face up G unit {}", told(&g, &[]));
        // it goes when the opponent gets to grade 3, not before
        for (next, zone) in [("g2", "gzone"), ("g3", "drop")] {
            let n = into(&mut g, 1, next, "hand");
            g.turn_player = 1; g.at_phase("ride");
            ride(&mut g, 1, n, &[]);
            assert_eq!(g.zone_of(u), zone, "{next} {}", told(&g, &[]));
        }
    }
}

#[test]
fn sebreeze() {
    for (v, theirs, up, rode, open, hand, ok) in [("g3", "g2", 0, false, 2, 1, true), ("g2", "g2", 0, false, 2, 1, false), ("g3", "g3", 0, false, 2, 1, false), ("g3", "g2", 1, false, 2, 1, false), ("g3", "g1", 0, true, 2, 1, false), ("g3", "g2", 0, false, 1, 1, false), ("g3", "g2", 0, false, 2, 0, false)] {
        let (mut g, old, _) = table(v, theirs);
        if rode { into(&mut g, 1, "g2", "hand"); }
        g.turn_player = 1;
        turn(&mut g, &[]);
        g.turn_player = 0;
        let u = gz(&mut g, "G-FC03/049EN", false, 1)[0];
        gz(&mut g, "gu", true, up);
        dmg(&mut g, 0, open, 0);
        let mut seen = 9;
        played(&mut g, &[], |g| { g.begin_turn(0)?; g.at_phase("main"); Ok(()) });
        g.players[0].hand.clear();
        for _ in 0..hand { into(&mut g, 0, "g0", "hand"); }
        seen = offered(&g, u).min(seen);
        assert_eq!(seen, ok as usize, "{v} {theirs} {up} {rode} {open} {hand}");
        if !ok { continue; }
        let a = act(&mut g, u, &[]);
        assert_eq!((g.vanguard(0), g.players[0].hearts.clone(), open_damage(&g), has_hand(&g, 0)), (Some(u), vec![old], 0, 0), "{}", told(&g, &a));
    }
}

#[test]
fn bradblack() {
    // all three of the front row, or as many as there are
    for n in [3, 2] {
        let (mut g, v, _) = table("V-BT08/012EN", "g3");
        dmg(&mut g, 0, 2, 0);
        let front: Vec<u64> = ["FL", "FR"][..n - 1].iter().map(|c| on(&mut g, 0, "g2", c)).chain([v]).collect();
        let back = on(&mut g, 0, "g2", "BC");
        act(&mut g, v, &[]);
        assert_eq!((front.iter().map(|u| pow(&g, *u)).collect::<Vec<_>>(), pow(&g, back)), ([vec![20000; n - 1], vec![23000]].concat(), 10000), "{}", told(&g, &[]));
        assert_eq!(offered(&g, v), 0, "once a turn");
    }
    // the ride after the battle: (their grade, cards in hand)
    for (theirs, hand, rides) in [("g3", 2, true), ("g2", 2, false), ("g3", 0, false)] {
        let (mut g, v, _) = table("V-BT08/012EN", theirs);
        for _ in 0..hand { into(&mut g, 0, "g1", "hand"); }
        let three = top(&mut g, 0, &["f", "f", "f", "f", "f", "f", "g3"])[6];
        let a = battle(&mut g, v, &[("discard", &|r| most(r).into_iter().filter(|i| r.options[*i].card_uid != Some(three)).take(2).collect())]);
        assert_eq!(g.vanguard(0) == Some(three), rides, "{theirs} {hand} {}", told(&g, &a));
        if rides { assert_eq!((pow(&g, three), g.cards[&three].rest, g.drive_of(three), has_hand(&g, 0), g.zone_of(v)), (22000, false, 1, 0, "soul"), "{}", told(&g, &a)); }
        else { assert_eq!((g.vanguard(0), g.zone_of(three)), (Some(v), "hand"), "found all the same {}", told(&g, &a)); }
    }
    // not another copy of itself
    let (mut g, v, _) = table("V-BT08/012EN", "g3");
    for _ in 0..3 { into(&mut g, 0, "V-BT08/012EN", "hand"); }
    let a = battle(&mut g, v, &[]);
    assert_eq!(g.vanguard(0), Some(v), "{}", told(&g, &a));
}

#[test]
fn fides() {
    for (brave, hand, retired) in [(true, 1, true), (false, 1, true), (true, 5, false)] {
        let (mut g, _, _) = table("g3", "g3");
        let (u, _) = stride(&mut g, "G-BT08/003EN", &[]);
        assert_eq!(offered(&g, u), 0, "nothing to turn or to discard");
        let own = gz(&mut g, "G-BT08/003EN", false, 1)[0];
        gz(&mut g, "gu", true, 1);
        for _ in 0..hand { into(&mut g, 0, "g0", "hand"); }
        made(&mut g, "br", json!({"text": if brave { "[AUTO](RC)Brave:When this unit attacks, this unit gets [Power] +2000 until end of that battle." } else { "" }}));
        let two = top(&mut g, 0, &["br"])[0];
        let foe = on(&mut g, 1, "g2", "FL");
        assert_eq!(offered(&g, u), 1);
        let a = act(&mut g, u, &[]);
        assert_eq!((g.zone_of(two), g.cards[&own].face_up, has_hand(&g, 0), offered(&g, u)), ("RC", true, hand - 1 + brave as usize, 0), "{}", told(&g, &a));
        let a = battle(&mut g, u, &[("Choose up to 2", &most)]);
        assert_eq!((g.zone_of(foe) == "drop", pow(&g, two)), (retired, if retired { 15000 } else { 10000 }), "brave: three cards in hand or less {hand} {}", told(&g, &a));
    }
}
