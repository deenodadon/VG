//! Does the bot understand the game?
use super::think::Effort;
use super::*;
use crate::cards::{CardDb, CardDef, Format};
use crate::engine::decks::{preset_decks, DeckList};
use crate::engine::protocol::GameMode;
use std::sync::Arc;

const PERFECT: &str = "[AUTO]:When this unit is put on (GC), choose one of your units, and it cannot be hit until end of that battle. If your hand has two or more cards, choose a card from your hand, and discard it.";

fn card(id: &str, grade: i32, power: i64, shield: i64, more: serde_json::Value) -> CardDef {
    let mut r = serde_json::json!({ "id": id, "name": format!("Card {id}"), "card_type": "unit", "grade": grade, "power": power, "shield": shield, "nation": "Keter Sanctuary", "text_rev": 1 });
    for (k, v) in more.as_object().unwrap() { r[k] = v.clone(); }
    CardDef::from_record(serde_json::from_value(r).unwrap())
}

/// Two grade 3 vanguards with power 13000 in the middle of a match: player 1 is at turn. Both
/// decks hold 16 triggers in 40 cards, and nothing else is on the table.
fn table() -> GameState {
    let mut db = CardDb::load();
    let mut cards = vec![
        card("VG", 3, 13000, 0, serde_json::json!({ "skill": "twin" })),
        card("BLANK", 3, 13000, 0, serde_json::json!({})),
        card("CRIT", 0, 5000, 15000, serde_json::json!({ "trigger": "crit" })),
        card("PG", 1, 6000, 0, serde_json::json!({ "sentinel": true, "text": PERFECT })),
        card("BOOST", 1, 8000, 5000, serde_json::json!({ "skill": "boost" })),
    ];
    for s in [5, 10, 15, 20] { cards.push(card(&format!("S{s}"), 1, 8000, s * 1000, serde_json::json!({}))); }
    for p in [8, 13, 18, 23, 28, 33] { cards.push(card(&format!("R{p}"), 2, p * 1000, 5000, serde_json::json!({}))); }
    for c in cards { db.cards.insert(c.id.clone(), c); }
    let main = (0..40).map(|i| if i % 5 < 2 { "CRIT" } else { "BLANK" }.to_string()).collect();
    let deck = DeckList { name: "t".into(), format: Format::Standard, main, ride: vec![], g: vec![], starter: None };
    let mut g = GameState::new(db, Format::Standard, GameMode::VsBot, 5, [deck.clone(), deck], None, None);
    g.turn = 6;
    g.turn_player = 1;
    g.phase = "battle".into();
    for p in 0..2 { put(&mut g, p, "VG", "VC"); }
    g
}

fn put(g: &mut GameState, p: usize, id: &str, circle: &str) -> u64 {
    let u = g.new_card(id, p, "hand");
    g.move_card(u, "field", Some(circle), Some(true), false, false, false);
    u
}

fn give(g: &mut GameState, p: usize, zone: &str, ids: &[&str]) { for id in ids { g.new_card(id, p, zone); } }

/// The bot is attacked: what it guards with, and the damage it is at afterwards.
fn guards(attacker: &str, damage: usize, hand: &[&str]) -> (Vec<String>, usize) {
    let mut g = table();
    let a = if attacker == "VG" { g.vanguard(1).unwrap() } else { put(&mut g, 1, attacker, "FL") };
    give(&mut g, 0, "damage", &vec!["BLANK"; damage]);
    give(&mut g, 0, "hand", hand);
    let _ = g.do_battle(1, a);
    let mut used: Vec<String> = g.players[0].drop.iter().map(|u| g.cards[u].def.id.clone()).collect();
    used.sort();
    (used, g.players[0].damage.len())
}

/// The shield of the cards the bot used is what stops the attack, and not a card more.
#[test]
fn guards_with_the_shield_it_needs() {
    let shield = |v: &[String]| v.iter().map(|s| s[1..].parse::<i64>().unwrap() * 1000).sum::<i64>();
    // the attacker, the hand, the shield that has to come out of it (0: it cannot be stopped, or need not be)
    for (attacker, hand, want) in [
        ("R8", vec!["S5", "S10", "S15"], 0),
        ("R13", vec!["S5", "S10", "S15"], 5000),
        ("R13", vec!["S15", "S10"], 10000),
        ("R18", vec!["S5", "S10", "S15"], 10000),
        ("R18", vec!["S5", "S15"], 15000),
        ("R18", vec!["S5", "S5"], 10000),
        ("R23", vec!["S5", "S10", "S15", "S20"], 15000),
        ("R28", vec!["S5", "S10", "S10"], 20000),
        ("R33", vec!["S10", "S20", "S5", "S5"], 25000),
        ("R33", vec!["S5", "S5", "S10"], 0),
    ] {
        let (used, damage) = guards(attacker, 5, &hand);
        assert_eq!(shield(&used), want, "{attacker} against {hand:?}: {used:?}");
        assert_eq!(damage, if want > 0 || attacker == "R8" { 5 } else { 6 }, "{attacker} against {hand:?}");
    }
}

/// Early damage is not worth many cards; the vanguard of the other side can still turn up two
/// triggers, so against it the guard has to be bigger, or perfect.
#[test]
fn guards_when_it_matters() {
    assert_eq!(guards("R23", 0, &["S5", "S10", "S15"]), (vec![], 1));
    assert_eq!(guards("VG", 0, &["S5", "S10", "S15"]).0, Vec::<String>::new());
    let all = |hand: &[&str]| guards("VG", 5, hand).0.iter().map(|s| s[1..].parse::<i64>().unwrap()).sum::<i64>();
    assert_eq!(all(&["S5", "S10", "S15", "S20"]), 25, "two triggers of 10000 are not enough then");
    assert!(guards("VG", 5, &["PG", "S5", "S5", "S5"]).0.contains(&"PG".to_string()));
    // against a small attack without drive checks a small card will do
    assert_eq!(guards("R13", 5, &["PG", "S5", "S5"]).0, ["S5"]);
}

/// One more card for this match, with one ability that works without the player's help.
fn know(g: &mut GameState, c: CardDef) {
    assert!(c.abilities.len() == 1 && c.abilities[0].manual_note.is_none(), "{:?}", c.abilities);
    g.hear(&c.abilities);
    Arc::make_mut(&mut g.db).cards.insert(c.id.clone(), c);
}

/// Damage that can be used for Counter-Blasts.
fn hurt(g: &mut GameState, p: usize, id: &str, n: usize) {
    for _ in 0..n { let u = g.new_card(id, p, "damage"); g.cards.get_mut(&u).unwrap().face_up = true; }
}

/// The bot is attacked by this unit and has no card to guard with. Does it use the ability of its
/// unit on `circle` (None: of a card in its soul), and at what damage is it afterwards?
fn saves(text: &str, circle: Option<&str>, attacker: &str, damage: usize) -> (bool, usize) {
    let mut g = table();
    know(&mut g, card("HELP", 1, 6000, 5000, serde_json::json!({ "text": text })));
    let u = match circle { Some(c) => put(&mut g, 0, "HELP", c), None => g.new_card("HELP", 0, "soul") };
    let a = put(&mut g, 1, attacker, "FL");
    hurt(&mut g, 0, "CRIT", damage);
    let _ = g.do_battle(1, a);
    (!matches!(g.cards[&u].zone.as_str(), "field" | "soul"), g.players[0].damage.len())
}

/// An ability can stop an attack as well as a card from the hand: with a guardian from the damage
/// zone, or with power. It is used when it is enough, and kept when it is not.
#[test]
fn stops_attacks_with_abilities() {
    let angel = "[AUTO](RC):When your vanguard is attacked, [COST][Counter-Blast 1 & retire this unit], choose a face up card in your damage zone, call it to (GC), and put the top card of your deck into your damage zone face up.";
    // a shield of 15000 for a vanguard with power 13000
    assert_eq!(saves(angel, Some("BL"), "R23", 5), (true, 5));
    assert!(!saves(angel, Some("BL"), "R28", 5).0, "15000 are not enough");
    assert!(!saves(angel, Some("BL"), "R8", 5).0, "this attack does not hit");
    let power = "[AUTO](Soul):When your vanguard is attacked, [COST][bind this card], and that unit gets [Power]+10000 until end of that battle.";
    assert_eq!(saves(power, None, "R18", 5), (true, 5));
    assert!(!saves(power, None, "R23", 5).0, "a tie hits");
}

/// Shield is not only what is printed on a card: abilities add to it, for nothing or for a cost, an
/// order can make the attack weaker, and a perfect guard that cannot be paid for stops nothing.
#[test]
fn counts_what_abilities_add_to_the_guard() {
    // X: this card is in the hand, and what else is there; `open`: the damage can pay for Counter-Blasts
    let used = |x: CardDef, attacker: &str, open: bool, hand: &[&str]| {
        let mut g = table();
        g.hear(&x.abilities);
        assert!(x.abilities.iter().all(|a| a.manual_note.is_none()), "{:?}", x.abilities);
        Arc::make_mut(&mut g.db).cards.insert("X".into(), x);
        let a = put(&mut g, 1, attacker, "FL");
        for _ in 0..5 { let u = g.new_card("BLANK", 0, "damage"); g.cards.get_mut(&u).unwrap().face_up = open; }
        give(&mut g, 0, "hand", hand);
        let _ = g.do_battle(1, a);
        let mut v: Vec<String> = g.players[0].drop.iter().map(|u| g.cards[u].def.id.clone()).collect();
        v.sort();
        (v.join(" "), g.players[0].damage.len())
    };
    let unit = |shield: i64, text: &str| card("X", 1, 8000, shield, serde_json::json!({ "text": text }));
    // R18 is stopped by 10000, R23 by 15000
    let always = unit(5000, "[CONT](GC):If your opponent's vanguard is grade 3 or greater, this unit gets [Shield] +5000.");
    assert_eq!(used(always.clone(), "R18", true, &["S5", "X", "S20"]), ("X".into(), 5));
    assert_eq!(used(always.clone(), "R23", true, &["S5", "X"]), ("S5 X".into(), 5));
    assert_eq!(used(always, "R23", true, &["S5", "X", "S20"]), ("S20".into(), 5), "one card is cheaper than two");
    let paid = unit(5000, "[AUTO]:When this unit is put on (GC), [COST][Counter-Blast 1], and this unit gets [Shield] +5000 until end of that battle.");
    assert_eq!(used(paid.clone(), "R18", true, &["X", "S20"]), ("X".into(), 5));
    assert_eq!(used(paid, "R18", false, &["X", "S20"]), ("S20".into(), 5), "nothing is left for the Counter-Blast");
    let perfect = unit(0, "[AUTO]:[Choose a card from your hand, and discard it] When this unit is placed on (GC), you may pay the cost. If you do, choose one of your units that is being attacked, and that unit cannot be hit until end of that battle.");
    assert_eq!(used(perfect.clone(), "R33", true, &["X", "S5"]), ("S5 X".into(), 5));
    assert_eq!(used(perfect, "R33", true, &["X"]).1, 6, "there is no card to pay with");
    let weaker = unit(5000, "[AUTO]:When this unit is put on (GC), [COST][Counter-Blast 1], choose one of your opponent's attacking units, and it gets [Power]-10000 until end of that battle.");
    assert_eq!(used(weaker, "R23", true, &["S5", "X", "S20"]), ("X".into(), 5));
    let mut blitz = card("X", 1, 0, 0, serde_json::json!({ "card_type": "order", "subtype": "blitz", "text": "Choose one of your opponent's attacking units, and it gets [Power] -10000 until end of that battle." }));
    blitz.shield = 0;
    assert_eq!(used(blitz.clone(), "R18", true, &["X", "S5"]), ("X".into(), 5));
    assert_eq!(used(blitz.clone(), "R23", true, &["X", "S5"]), ("S5 X".into(), 5), "a tie hits");
    assert_eq!(used(blitz, "R33", true, &["X", "S5"]).1, 6);
}

/// An attack from the back row on a rear-guard that battles the whole front row: it is the
/// vanguard that has to be guarded.
#[test]
fn guards_the_vanguard_among_several() {
    let mut g = table();
    let all = card("ALL", 2, 23000, 5000, serde_json::json!({ "text": "[CONT](RC):This unit can attack your opponent's front row rear-guards from the back row.\n[CONT](RC):This unit battles all of your opponent's front row units in one attack." }));
    assert!(all.abilities.len() == 2 && all.abilities.iter().all(|a| a.manual_note.is_none()), "{:?}", all.abilities);
    g.hear(&all.abilities);
    Arc::make_mut(&mut g.db).cards.insert("ALL".into(), all);
    let a = put(&mut g, 1, "ALL", "BL");
    let r = put(&mut g, 0, "R8", "FL");
    hurt(&mut g, 0, "BLANK", 5);
    give(&mut g, 0, "hand", &["S5", "S15"]);
    let _ = g.do_battle(1, a);
    let used: Vec<&str> = g.players[0].drop.iter().map(|u| g.cards[u].def.id.as_str()).collect();
    assert!(g.log_lines.iter().any(|l| l.contains("Card ALL attacks Card R8")), "{:#?}", g.log_lines);
    assert_eq!((used, g.players[0].damage.len(), g.zone_of(r)), (vec!["S15", "R8"], 5, "drop"), "{:#?}", g.log_lines);
}

/// "They must call two or more at the same time": then one card is not a guard.
#[test]
fn guards_with_two_cards_when_it_has_to() {
    for (hand, want) in [(["S15", "S5", "S10"], "S10 S5"), (["S20", "S20", "S5"], "S20 S5")] {
        let mut g = table();
        know(&mut g, card("TWO", 2, 18000, 5000, serde_json::json!({ "text": "[CONT](RC):During the battle that this unit attacks, when your opponent would call cards from hand to (GC), they must call two or more at the same time." })));
        let a = put(&mut g, 1, "TWO", "FL");
        hurt(&mut g, 0, "BLANK", 5);
        give(&mut g, 0, "hand", &hand);
        let _ = g.do_battle(1, a);
        let mut v: Vec<&str> = g.players[0].drop.iter().map(|u| g.cards[u].def.id.as_str()).collect();
        v.sort();
        assert_eq!((v.join(" ").as_str(), g.players[0].damage.len()), (want, 5), "{hand:?}");
    }
}

/// An order that can only guard is no order to play in the main phase.
#[test]
fn keeps_what_only_guards() {
    let mut g = table();
    let text = "[CONT]:During your opponent's turn's guard step, this card can be called to (GC) as a trigger unit, and becomes a Grade 0/[Shield]15000 guardian.";
    let c = card("X", 0, 0, 0, serde_json::json!({ "card_type": "order", "trigger": "crit", "text": text }));
    Arc::make_mut(&mut g.db).cards.insert("X".into(), c);
    g.phase = "main".into();
    give(&mut g, 1, "hand", &["X", "S10"]);
    let _ = g.go_on(Stage::Main);
    assert_eq!(g.players[1].orders_played, 0, "{:#?}", g.log_lines);
}

/// Two units that are alike do not change places, and one that hits harder goes in front.
#[test]
fn changes_places_only_for_a_reason() {
    for (front, back, wants) in [("BOOST", "BOOST", false), ("S5", "S10", false), ("BOOST", "R13", true)] {
        let mut g = table();
        g.phase = "main".into();
        put(&mut g, 1, front, "FL");
        put(&mut g, 1, back, "BL");
        let _ = g.go_on(Stage::Main);
        assert_eq!(g.log_lines.iter().any(|l| l.contains("swaps FL")), wants, "{front} before {back}: {:#?}", g.log_lines);
    }
}

/// Whoever has no cards left in the deck loses: no effect and no drive check is worth that.
#[test]
fn leaves_a_card_in_the_deck() {
    for (cards, wants) in [(40, true), (2, false)] {
        let mut g = table();
        know(&mut g, card("DRAW", 1, 6000, 5000, serde_json::json!({ "text": "[ACT](RC)[1/turn]:[COST][Soul-Blast 1], and draw two cards." })));
        g.phase = "main".into();
        g.players[1].deck.truncate(cards);
        put(&mut g, 1, "DRAW", "BL");
        give(&mut g, 1, "soul", &["BLANK"; 3]);
        give(&mut g, 0, "hand", &["S10"; 5]);
        let _ = g.go_on(Stage::Main);
        assert_eq!(g.log_lines.iter().any(|l| l.contains("Card DRAW") && l.contains("ACT")), wants, "{cards} cards left: {:#?}", g.log_lines);
        assert_eq!(g.log_lines.iter().any(|l| l.contains("Card VG attacks")), wants, "{cards} cards left: {:#?}", g.log_lines);
        assert!(!g.over, "{:#?}", g.log_lines);
    }
}

/// Two Counter-Blasts and two abilities that ask for them: they are kept for the vanguard's.
#[test]
fn keeps_blasts_for_the_better_ability() {
    for (damage, first) in [(2, false), (4, true)] {
        let mut g = table();
        know(&mut g, card("VG+", 3, 13000, 0, serde_json::json!({ "skill": "twin", "text": "[AUTO](VC):When this unit attacks, [COST][Counter-Blast 2], and draw three cards." })));
        know(&mut g, card("ONE", 1, 6000, 5000, serde_json::json!({ "text": "[ACT](RC)[1/turn]:[COST][Counter-Blast 1], and draw a card." })));
        g.phase = "main".into();
        let old = g.vanguard(1).unwrap();
        g.move_card(old, "soul", None, Some(true), false, false, false);
        put(&mut g, 1, "VG+", "VC");
        put(&mut g, 1, "ONE", "BL");
        hurt(&mut g, 1, "BLANK", damage);
        let _ = g.go_on(Stage::Main);
        let used = |who: &str| g.log_lines.iter().any(|l| l.contains(who) && (l.contains("ACT") || l.contains("AUTO")));
        assert_eq!((used("Card ONE"), used("Card VG+")), (first, true), "{damage} damage: {:#?}", g.log_lines);
    }
}

/// A unit that boosts stands in front while a stronger one waits in the hand: the two of them
/// belong the other way round.
#[test]
fn makes_room_for_a_stronger_unit_in_front() {
    let mut g = table();
    g.phase = "main".into();
    put(&mut g, 1, "BOOST", "FL");
    give(&mut g, 1, "hand", &["R13"]);
    give(&mut g, 0, "damage", &["BLANK"; 3]);
    give(&mut g, 0, "hand", &["S10"; 4]);
    let _ = g.go_on(Stage::Main);
    let at = |c: &str| g.players[1].circles.get(c).map(|u| g.cards[u].def.id.as_str());
    assert_eq!((at("FL"), at("BL")), (Some("R13"), Some("BOOST")), "{:#?}", g.log_lines);
}

/// A Music order is worth what it brings until the end of the turn, less the unit behind the
/// vanguard that has to go for it (17.4): the bot plays the one that helps, finds it in its deck,
/// and leaves its booster where it stands for one that brings nothing.
#[test]
fn plays_the_music_that_helps() {
    let music = |id: &str, foe: i32| card(id, 1, 0, 0, serde_json::json!({ "card_type": "order", "race": "Music/Poppin'Party",
        "text": format!("[CONT](RC):If your opponent's vanguard is grade {foe} or greater, all of your front row units get [Power] +5000.") }));
    // (cards in hand; behind the vanguard; the Music that lies there afterwards)
    for (hand, behind, wants) in [(vec!["QUIET", "LOUD"], None, Some("LOUD")), (vec!["QUIET"], Some("BOOST"), None), (vec!["FINDER"], None, Some("LOUD"))] {
        let mut g = table();
        know(&mut g, music("LOUD", 2));
        know(&mut g, music("QUIET", 4));
        know(&mut g, card("FINDER", 1, 6000, 5000, serde_json::json!({ "text": "[AUTO]:When this unit is placed on (RC), search your deck or drop for up to one <Poppin'Party> Music card and play it, and if you searched the deck, shuffle the deck." })));
        g.phase = "main".into();
        put(&mut g, 1, "R13", "FL");
        put(&mut g, 1, "R13", "FR");
        if let Some(b) = behind { put(&mut g, 1, b, "BC"); }
        give(&mut g, 1, "hand", &hand);
        give(&mut g, 1, "deck", &["QUIET", "LOUD", "QUIET"]);
        give(&mut g, 0, "damage", &["BLANK"; 3]);
        give(&mut g, 0, "hand", &["S10"; 5]);
        let _ = g.go_on(Stage::Main);
        let played: Vec<&str> = g.log_lines.iter().filter_map(|l| l.trim().strip_prefix("Card ")?.strip_suffix(" lies on Back row CENTER (BC) until the end of the turn.")).collect();
        assert_eq!(played, wants.into_iter().collect::<Vec<_>>(), "{hand:?}: {:#?}", g.log_lines);
        assert_eq!(behind.is_some(), g.units_in(1, "field").iter().any(|u| g.cards[u].def.id == "BOOST"), "{hand:?}: {:#?}", g.log_lines);
    }
}

/// An ability that asks for a certain circle: the card goes there.
#[test]
fn puts_a_card_where_its_ability_works() {
    for (place, circle) in [("Front Row Left", "FL"), ("Front Row Right", "FR")] {
        let mut g = table();
        know(&mut g, card("SIDE", 2, 13000, 5000, serde_json::json!({ "text": format!("[AUTO]{place} (RC)[1/Turn]:When this unit attacks, [COST][Soul-Blast 1], and draw a card.") })));
        g.phase = "main".into();
        give(&mut g, 1, "hand", &["SIDE"]);
        give(&mut g, 1, "soul", &["BLANK"; 3]);
        give(&mut g, 0, "damage", &["BLANK"; 3]);
        let _ = g.go_on(Stage::Main);
        assert!(g.log_lines.iter().any(|l| l.starts_with("[AUTO] Card SIDE")), "{place}: {:#?}", g.log_lines);
        assert_eq!(g.players[1].circles.get(circle).map(|u| g.cards[u].def.id.as_str()), Some("SIDE"), "{place}: {:#?}", g.log_lines);
    }
}

/// Power that comes with the attack counts: a unit that is too weak as it stands attacks with it,
/// and nobody takes it for harmless.
#[test]
fn counts_power_that_comes_with_the_attack() {
    let mut g = table();
    know(&mut g, card("SURGE", 2, 8000, 5000, serde_json::json!({ "text": "[AUTO](RC):When this unit attacks a vanguard, this unit gets [Power] +5000 until end of that battle." })));
    let (surge, plain) = (put(&mut g, 1, "SURGE", "FL"), put(&mut g, 1, "R8", "FR"));
    assert_eq!((worth::attack_power(&g, surge, false), worth::attack_power(&g, plain, false)), (13000, 8000));
    let v = g.vanguard(1).unwrap();
    g.cards.get_mut(&v).unwrap().rest = true;
    let _ = g.go_on(Stage::Battle);
    let attacks = |who: &str| g.log_lines.iter().any(|l| l.contains(&format!("{who} attacks")));
    assert!(attacks("Card SURGE") && !attacks("Card R8"), "{:#?}", g.log_lines);
    assert_eq!(g.players[0].damage.len(), 1, "{:#?}", g.log_lines);
}

/// The order of attacks. The vanguard stands a rear-guard when it attacks: one has to have attacked
/// by then. A unit that asks for the third battle of the turn waits for it.
#[test]
fn attacks_in_the_right_order() {
    let attacks = |vanguard: &str, rears: &[&str]| {
        let mut g = table();
        for (id, text) in [("CHIEF", "[AUTO](VC):When this unit attacks, [COST][Counter-Blast 1], choose one of your rear-guards, and [Stand] it."), ("THIRD", "[AUTO](RC):When this unit attacks, if it is the third battle of this turn or more, draw a card.")] {
            know(&mut g, card(id, 3, 13000, 0, serde_json::json!({ "skill": "twin", "text": text })));
        }
        let old = g.vanguard(1).unwrap();
        g.move_card(old, "soul", None, Some(true), false, false, false);
        put(&mut g, 1, vanguard, "VC");
        for (id, circle) in rears.iter().zip(["FL", "FR"]) { put(&mut g, 1, id, circle); }
        hurt(&mut g, 1, "BLANK", 2);
        let _ = g.go_on(Stage::Battle);
        g.log_lines.iter().filter_map(|l| l.split("Card ").nth(1).filter(|_| l.contains(" attacks "))).map(|l| l.split(' ').next().unwrap().to_string()).collect::<Vec<_>>()
    };
    assert_eq!(attacks("CHIEF", &["R13"]), ["R13", "CHIEF", "R13"]);
    for rears in [["THIRD", "R13"], ["R13", "THIRD"]] { assert_eq!(attacks("VG", &rears).last().map(|s| s.as_str()), Some("THIRD")); }
}

/// All circles are taken, and the weakest unit is the one that attacks right now: a card called in
/// the middle of its attack takes the place of another one.
#[test]
fn does_not_call_over_the_attacking_unit() {
    let mut g = table();
    know(&mut g, card("CALLER", 2, 8000, 5000, serde_json::json!({ "text": "[AUTO](RC):When this unit attacks a vanguard, choose a card from your hand, and call it to (RC)." })));
    let caller = put(&mut g, 1, "CALLER", "FL");
    for (id, circle) in [("BOOST", "BL"), ("R13", "FR"), ("R13", "BR"), ("R13", "BC")] { put(&mut g, 1, id, circle); }
    give(&mut g, 1, "hand", &["R18"]);
    let _ = g.do_battle(1, caller);
    assert!(g.players[1].hand.is_empty(), "{:#?}", g.log_lines);
    assert_eq!(g.zone_of(caller), "RC", "{:#?}", g.log_lines);
    assert_eq!(g.players[0].damage.len(), 1, "{:#?}", g.log_lines);
}

/// Power for the vanguard, a card with every circle, a perfect guard: the better half of each gift.
#[test]
fn takes_the_better_gift() {
    use crate::cards::GiftType::*;
    let mut g = table();
    for (gift, best) in [(Force, 1), (Accel, 2), (Protect, 1)] {
        g.players[1].gift_clan = None;
        let _ = g.resolve_gift(1, gift);
        assert_eq!(g.players[1].gift_type.get(&gift), Some(&best), "{gift:?}");
    }
}

/// "If you called a card, draw two", "put it into hand if it is a grade 3", "you may ... If you do":
/// what hangs on a choice is a reason to make it.
#[test]
fn sees_what_hangs_on_a_choice() {
    let play = |text: &str, circle: &str, hand: &[&str]| {
        let mut g = table();
        know(&mut g, card("X", 3, 13000, 0, serde_json::json!({ "text": text })));
        g.phase = "main".into();
        if circle == "VC" { let old = g.vanguard(1).unwrap(); g.move_card(old, "soul", None, Some(true), false, false, false); }
        give(&mut g, 1, "soul", &["BLANK"; 2]);
        hurt(&mut g, 1, "BLANK", 3);
        for c in ["FL", "FR", "BL", "BC", "BR"].iter().filter(|c| **c != circle) { put(&mut g, 1, "R13", c); }
        give(&mut g, 1, "hand", hand);
        if circle == "VC" {
            put(&mut g, 1, "X", circle);
            let _ = g.go_on(Stage::Main);
        } else {
            let u = g.new_card("X", 1, "hand");
            g.call_unit(1, u, circle, false);
            let _ = g.check_timing();
        }
        g.log_lines
    };
    // the call itself is worth nothing: all circles are taken by better units
    let log = play("[ACT](VC)[1/turn]:[COST][Counter-Blast 1 & Soul-Blast 1], choose up to one grade 3 or less card from your hand, and call it to (RC). If you called a card, draw two cards.", "VC", &["S5"]);
    assert!(log.iter().any(|l| l.contains("draws 2 cards")), "{log:#?}");
    let log = play("[AUTO]:When this unit is placed on (RC), you may put this unit into your soul. If you do, draw a card, and [Counter-Charge 1].", "BL", &[]);
    assert!(log.iter().any(|l| l.contains("draws")), "{log:#?}");
    let log = play("[AUTO]:When this unit is placed on (RC), look at the top seven cards of your deck, choose up to one card from among them, reveal it, put it into hand if it is a grade 3 card, and discard it if it is not. Shuffle the deck.", "BL", &[]);
    assert!(log.iter().any(|l| l.contains("Revealed: Card BLANK")), "{log:#?}");
}

/// Futures that look a little better are no reason to go against the instinct.
#[test]
fn changes_its_mind_only_for_a_clear_gain() {
    let futures = |gain: f32| vec![(0..200).map(|k| 0.3 + 0.002 * k as f32).collect::<Vec<f32>>(), (0..200).map(|k| 0.3 + 0.002 * k as f32 + gain).collect()];
    for (gain, wants) in [(0.0, 0), (0.005, 0), (0.05, 1), (-0.05, 0)] { assert_eq!(think::verdict(&futures(gain), &[0.0, 0.0], 1), wants, "{gain}"); }
}

/// The game does what it can of an ability, and the player does the rest by hand. The bot does no
/// such rest, so it leaves an ability alone whose rest is a price it would get away with.
#[test]
fn does_not_get_away_with_half_an_ability() {
    let read = |text: &str| { let c = card("X", 1, 6000, 5000, serde_json::json!({ "text": text })); assert_eq!(c.abilities.len(), 1, "{text}"); c.abilities[0].clone() };
    let mut debt = read("[ACT](RC)[1/turn]:[COST][Counter-Blast 1], and draw a card.");
    assert!(!worth::owes(&debt));
    debt.manual_note = Some("and at the end of this turn, retire all of your units".into());
    assert!(worth::owes(&debt));
    debt.manual_note = Some("and look at the top card of your opponent's deck".into());
    assert!(!worth::owes(&debt), "it only misses out on something");
}

/// What the bot thinks the other hand holds: every hidden card is somewhere, and the hand has more
/// of what players keep than chance alone would give it.
#[test]
fn deals_hidden_hands_like_real_ones() {
    use rand::SeedableRng;
    let mut g = table();
    Arc::make_mut(&mut g.db).cards.insert("DT".into(), card("DT", 0, 5000, 5000, serde_json::json!({ "trigger": "draw" })));
    give(&mut g, 0, "deck", &["PG", "PG", "PG", "PG", "DT", "DT", "DT", "DT"]);
    give(&mut g, 0, "hand", &["S10"; 5]);
    let all = |g: &GameState| { let mut v: Vec<String> = g.players[0].hand.iter().chain(&g.players[0].deck).map(|u| g.cards[u].def.id.clone()).collect(); v.sort(); v };
    let (before, mut perfect, mut draw) = (all(&g), 0, 0);
    let mut rng = rand::rngs::StdRng::seed_from_u64(1);
    for _ in 0..1000 {
        think::deal(&mut g, 1, &[], &mut rng);
        assert_eq!(all(&g), before);
        for u in &g.players[0].hand { match g.cards[u].def.id.as_str() { "PG" => perfect += 1, "DT" => draw += 1, _ => {} } }
    }
    // by chance alone there would be 5000 * 4 / 53 = 377 of each
    assert!(perfect > 600 && draw < 200, "{perfect} perfect guards, {draw} draw triggers");
}

/// The other side is one damage away from losing and has no cards: attack its vanguard, with the
/// booster behind.
#[test]
fn finishes_the_match() {
    let mut g = table();
    give(&mut g, 0, "damage", &["BLANK"; 5]);
    put(&mut g, 0, "R33", "FL");
    put(&mut g, 1, "R8", "FL");
    put(&mut g, 1, "BOOST", "BL");
    let v = g.vanguard(1).unwrap();
    g.cards.get_mut(&v).unwrap().rest = true;
    let _ = g.go_on(Stage::Battle);
    assert_eq!(g.winner, Some(1), "{:#?}", g.log_lines);
}

/// Nobody can attack in the first turn: what is called then is only a target.
#[test]
fn keeps_its_hand_in_the_first_turn() {
    for deck in preset_decks() {
        for seed in 0..4 {
            let mut g = GameState::new(CardDb::load(), deck.format, GameMode::VsBot, seed, [deck.clone(), deck.clone()], None, None);
            let _ = g.setup();
            let _ = g.take_turn();
            assert!(g.units_in(g.turn_player, "front").len() <= 1, "{}: {:#?}", deck.name, g.log_lines);
        }
    }
}

fn thinker() -> Skill { Skill::Thinker(Effort { width: 6, futures: 48, turns: 1 }) }

/// What the bot decides does not depend on cards it cannot see.
#[test]
fn never_peeks() {
    for seed in 0..4 {
        // the calls and the first attack, with other cards in the hand of player 0 and in both decks
        let play = |hidden: u64| {
            let mut g = table();
            g.mind.skill = [Skill::Instinct, thinker()];
            g.phase = "main".into();
            give(&mut g, 0, "damage", &["BLANK"; 3]);
            give(&mut g, 1, "damage", &["BLANK"; 4]);
            give(&mut g, 0, "hand", &["S5", "S10", "CRIT", "PG", "R13"]);
            give(&mut g, 1, "hand", if seed % 2 == 0 { &["R13", "BOOST", "S10", "PG"] } else { &["R18", "R8", "BOOST", "BOOST", "S15"] });
            put(&mut g, 0, "R13", "FR");
            g.seq = seed;
            think::deal(&mut g, 1, &[], &mut rand::SeedableRng::seed_from_u64(hidden));
            let hand: Vec<String> = g.players[0].hand.iter().map(|u| g.cards[u].def.id.clone()).collect();
            let _ = g.go_on(Stage::Main);
            let n = g.log_lines.iter().position(|l| l.contains(" attacks ")).unwrap_or(g.log_lines.len() - 1);
            (g.log_lines[..=n].to_vec(), hand)
        };
        let (a, b) = (play(1), play(2));
        assert_ne!(a.1, b.1);
        assert_eq!(a.0, b.0, "seed {seed}");
        assert!(a.0.iter().any(|l| l.contains(" calls ") || l.contains(" attacks ")), "{:?}", a.0);
    }
}

/// How many of these matches player A wins; each is played from both seats.
fn wins(format: Format, a: Skill, b: Skill, seeds: std::ops::Range<u64>) -> usize {
    let d: Vec<DeckList> = preset_decks().into_iter().filter(|d| d.format == format).collect();
    let db = Arc::new(CardDb::load());
    seeds.flat_map(|s| [(s, 0), (s, 1)]).filter(|&(s, seat)| {
        let mut g = GameState::new(db.clone(), format, GameMode::BotVsBot, s, [d[0].clone(), d[1].clone()], None, None);
        g.mind.skill = if seat == 0 { [a, b] } else { [b, a] };
        let _ = g.run();
        assert!(g.over, "seed {s}: {:#?}", g.log_lines.iter().rev().take(9).collect::<Vec<_>>());
        g.winner == Some(seat)
    }).count()
}

/// The bot of version 0.2.22 is the measure: it must not get that weak again.
#[test]
fn beats_the_old_bot() {
    for f in [Format::Standard, Format::Premium] {
        let won = wins(f, Skill::Instinct, Skill::Old, 0..20);
        assert!(won >= 26, "{f:?}: only {won} of 40");
    }
}

/// Every thought finds its way back to the question it is about, through whole matches.
#[test]
fn thoughts_find_their_way_back() {
    let lost = || arena::LOST.load(std::sync::atomic::Ordering::Relaxed);
    let before = lost();
    let skill = Skill::Thinker(Effort { width: 2, futures: 2, turns: 0 });
    for f in [Format::Standard, Format::Premium] { wins(f, skill, skill, 0..1); }
    assert_eq!(lost(), before);
}

/// A card that trips up the program only in the bot's head costs it that thought, not the match.
#[test]
fn a_bad_thought_does_no_harm() {
    let mut g = table();
    g.mind.skill = [Skill::Instinct, thinker()];
    g.phase = "main".into();
    give(&mut g, 1, "hand", &["R13", "BOOST", "S10"]);
    let trap = |ctx: &mut crate::engine::ctx::AbilityCtx| assert!(ctx.game_ref.mind.dream.is_none(), "tripped on purpose");
    let u = g.players[1].hand[0];
    let mut a = CardDb::load().cards.values().flat_map(|c| c.abilities.clone()).find(|a| a.on.as_deref() == Some("placed")).unwrap();
    a.effect = Some(crate::cards::AbilityEffect::Scripted(Arc::new(trap)));
    (a.condition, a.cost, a.filter, a.optional) = (None, None, None, false);
    g.hear(std::slice::from_ref(&a));
    g.cards.get_mut(&u).unwrap().def.abilities = vec![a];
    assert!(g.go_on(Stage::Main).is_ok());
    assert!(g.log_lines.iter().any(|l| l.contains(" attacks ")), "{:#?}", g.log_lines);
}

/// The way a match ended: who won and when, and every card in every zone.
pub fn end_of(g: &GameState) -> String {
    let zones = |p: usize| ["deck", "hand", "drop", "damage", "soul", "ridedeck", "gzone", "bind", "order", "removed"].iter().map(|z| format!("{z} {:?}", g.players[p].zone_vec(z).map(|v| v.iter().map(|u| g.cards[u].def.id.as_str()).collect::<Vec<_>>()))).collect::<Vec<_>>().join("; ");
    format!("winner {:?} in turn {} | {} | {}", g.winner, g.turn, zones(0), zones(1))
}

/// A thought in which no card is dealt anew goes exactly the way the match itself goes: nothing
/// that matters is missing on the copy of the table.
#[test]
fn thoughts_come_true() {
    let db = Arc::new(CardDb::load());
    for d in preset_decks() {
        for seed in 0..3 {
            let mut g = GameState::new(db.clone(), d.format, GameMode::BotVsBot, seed, [d.clone(), d.clone()], None, None);
            g.mind.skill = [Skill::Prophet(7); 2];
            let _ = g.run();
            assert!(g.mind.foretold.len() > 5);
            for (when, t) in &g.mind.foretold { assert_eq!(end_of(t), end_of(&g), "{}, seed {seed}, {when}", d.name); }
        }
    }
}

/// G Assist costs two cards: the same card twice looks like one too many, but only once.
#[test]
fn keeps_a_card_for_the_next_ride() {
    let mut g = table();
    let old = g.vanguard(1).unwrap();
    g.move_card(old, "soul", None, Some(true), false, false, false);
    put(&mut g, 1, "BOOST", "VC");
    for u in g.players[1].hand.clone() { g.move_card(u, "removed", None, None, false, false, false); }
    give(&mut g, 1, "hand", &["BLANK", "BLANK", "S5", "S15", "S20"]);
    give(&mut g, 1, "deck", &["R13"]);
    let _ = g.g_assist(1);
    let hand: Vec<&str> = g.players[1].hand.iter().map(|u| g.cards[u].def.id.as_str()).collect();
    assert!(hand.contains(&"R13") && hand.contains(&"BLANK") && hand.len() == 4, "{hand:?}");
}

/// Three drive checks are of no use to somebody who runs out of cards by them.
#[test]
fn does_not_stride_into_an_empty_deck() {
    let strides = |deck: usize| {
        let mut g = table();
        g.format = Format::Premium;
        g.cards_db().insert("BIG".into(), card("BIG", 4, 15000, 0, serde_json::json!({ "card_type": "g" })));
        g.new_card("BIG", 1, "gzone");
        give(&mut g, 1, "hand", &["BLANK"]);
        while g.players[1].deck.len() > deck { g.players[1].deck.pop(); }
        let _ = g.go_on(Stage::Stride);
        g.log_lines.iter().any(|l| l.contains("STRIDE"))
    };
    assert_eq!((strides(30), strides(5)), (true, false));
}

/// A card that is put down locked takes the place of the unit that is there.
#[test]
fn puts_a_locked_card_where_it_does_least_harm() {
    let mut g = table();
    for (id, c) in [("R23", "FL"), ("R18", "FR"), ("BOOST", "BL"), ("R8", "BC"), ("BOOST", "BR")] { put(&mut g, 0, id, c); }
    let best = g.players[0].circles["FL"];
    let u = g.new_card("BLANK", 0, "deck");
    assert!(g.put_locked(u, &Default::default()));
    assert_eq!(g.zone_of(best), "RC");
    assert!(["BC", "BL", "BR"].contains(&g.cards[&u].circle.as_deref().unwrap()), "{:?}", g.cards[&u].circle);
}

/// What an ability is worth is read from its exact steps: "the same number" is a number, and an
/// ability that a unit gets is worth what it does.
#[test]
fn reads_amounts_and_abilities_that_are_given() {
    let worth = |text: &str, hand: &[&str]| {
        let mut g = table();
        g.phase = "main".into();
        know(&mut g, card("X", 1, 8000, 5000, serde_json::json!({ "text": text })));
        assert!(g.db.cards["X"].abilities.iter().all(|a| a.manual_note.is_none() && a.does.is_some()), "{text}");
        let u = put(&mut g, 1, "X", "FL");
        give(&mut g, 1, "hand", hand);
        let ab = g.cards[&u].def.abilities[0].clone();
        let t = instinct::Table::new(&g, 1);
        brings::Look::new(&t, u).brings(&ab)
    };
    let given = |inner: &str| worth(&format!("[ACT](RC)[1/turn]:This unit gets \"[AUTO](RC):When this unit attacks, {inner}.\" until end of turn."), &[]);
    let (one, three) = (given("draw a card"), given("draw three cards"));
    assert!(one > 0.5 && three > one + 1.0, "{one} {three}");
}

/// An ability with a price gives one that has a price as well, as Dark Dragon, Spectral Blaster
/// "Diablo" does: what they are worth is worked out without going round in circles, and used.
#[test]
fn an_ability_can_give_one_with_a_price() {
    let mut g = table();
    know(&mut g, card("DIABLO", 3, 15000, 0, serde_json::json!({ "skill": "twin", "text": "[ACT](VC)[1/turn]:[Soul-Blast 1] Until end of turn, this unit gets \"[AUTO](VC)[1/turn]:[Counter-Blast 2] At the end of the battle that this unit attacked a vanguard, you may pay the cost. If you do, [Stand] this unit, and this unit gets drive -1 until end of turn.\"." })));
    g.phase = "main".into();
    let old = g.vanguard(1).unwrap();
    g.move_card(old, "soul", None, Some(true), false, false, false);
    put(&mut g, 1, "DIABLO", "VC");
    hurt(&mut g, 1, "BLANK", 2);
    let _ = g.go_on(Stage::Main);
    let attacks = g.log_lines.iter().filter(|l| l.contains("Card DIABLO") && l.contains("attacks")).count();
    assert_eq!(attacks, 2, "{:#?}", g.log_lines);
}

/// One more drive check is worth a card, also for the vanguard that is attacking and so at rest.
#[test]
fn wants_more_drive_checks() {
    // the ability of the vanguard when it attacks, with so many cards in the deck: is it used?
    let used = |text: &str, deck: usize| {
        let mut g = table();
        know(&mut g, card("VG+", 3, 13000, 0, serde_json::json!({ "skill": "twin", "text": format!("[AUTO](VC):When this unit attacks, [COST][Soul-Blast 1], and {text} until end of turn.") })));
        let old = g.vanguard(1).unwrap();
        g.move_card(old, "soul", None, Some(true), false, false, false);
        let v = put(&mut g, 1, "VG+", "VC");
        give(&mut g, 1, "soul", &["BLANK"; 4]);
        g.players[1].deck.truncate(deck);
        let _ = g.do_battle(1, v);
        g.log_lines.iter().filter(|l| l.contains("rive check")).count()
    };
    assert_eq!(used("this unit gets drive+1", 40), 3);
    assert_eq!(used("this unit gets \"Triple Drive\"", 40), 3);
    assert_eq!(used("this unit gets \"Twin Drive\"", 40), 2, "it has that already");
    // the third check would take the last card
    assert_eq!(used("this unit gets drive+1", 3), 2);
}
