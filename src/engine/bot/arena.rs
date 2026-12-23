//! Matches between two kinds of bot, to see which one plays better.
//! VG_ARENA names a file with decks and the raw records of their cards.
use super::think::Effort;
use super::taste::{of, Taste, KNOBS};
use super::{value, Skill};
use crate::cards::{CardDb, CardDef, Format};
use crate::engine::decks::DeckList;
use crate::engine::protocol::GameMode;
use crate::engine::state::{EngineStop, GameState};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// VG_THOUGHTS=file: every question the bot thought about, with the mark of each answer and how
/// its futures went.
pub fn note(g: &GameState, req: &crate::engine::protocol::DecisionRequest, list: &[&super::Choice], seen: &[Vec<f32>]) {
    let Ok(path) = std::env::var("VG_THOUGHTS") else { return };
    use std::io::Write;
    let mut t = format!("T{} P{} {} | {}\n", g.turn, req.player, req.phase, req.prompt.replace('\n', " / ").chars().take(110).collect::<String>());
    for (c, v) in list.iter().zip(seen) {
        let n = v.len() as f32;
        // against the first answer, future by future
        let d: Vec<f32> = v.iter().zip(&seen[0]).map(|(a, b)| a - b).collect();
        let md = d.iter().sum::<f32>() / d.len().max(1) as f32;
        let sd = (d.iter().map(|x| (x - md) * (x - md)).sum::<f32>() / d.len().max(2) as f32).sqrt();
        let what: Vec<String> = c.pick.iter().map(|i| req.options[*i].label.chars().take(60).collect()).collect();
        t += &format!("   mark {:+.2} | {:.3} ({:+.3} +-{:.3}, n {}) | {}{} {}\n", c.score, v.iter().sum::<f32>() / n, md, sd / (d.len().max(1) as f32).sqrt(), n, what.join(" & "), if what.is_empty() { "nothing" } else { "" }, c.circle.clone().unwrap_or_default());
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) { let _ = f.write_all(t.as_bytes()); }
}

/// Futures that did not find the way back to their question.
pub static LOST: AtomicUsize = AtomicUsize::new(0);

impl Skill {
    /// "old", "instinct", "loose:<percent>" or "think:<answers>:<futures>:<turns>"
    pub fn named(s: &str) -> Skill {
        let v: Vec<&str> = s.split(':').collect();
        let n = |i: usize, d: usize| v.get(i).and_then(|x| x.parse().ok()).unwrap_or(d);
        match v[0] { "old" => Skill::Old, "loose" => Skill::Loose(n(1, 4) as u32), "think" => Skill::Thinker(Effort { width: n(1, 12), futures: n(2, 400), turns: n(3, 2) }), _ => Skill::Instinct }
    }
}

pub fn decks() -> (Arc<CardDb>, Vec<DeckList>) {
    let raw: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(std::env::var("VG_ARENA").expect("set VG_ARENA")).unwrap()).unwrap();
    let ids = |v: &serde_json::Value| v.as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect::<Vec<_>>();
    // VG_EVERY=n: only every n-th deck
    let list: Vec<DeckList> = raw["decks"].as_array().unwrap().iter().step_by(env("VG_EVERY", 1)).map(|d| DeckList {
        name: d["name"].as_str().unwrap().into(),
        format: if d["format"] == "Standard" { Format::Standard } else { Format::Premium },
        ride: ids(&d["ride"]), main: ids(&d["main"]), g: ids(&d["g"]), starter: None,
    }).collect();
    let used: std::collections::HashSet<&String> = list.iter().flat_map(|d| d.ride.iter().chain(&d.main).chain(&d.g)).collect();
    let mut db = CardDb::load();
    let cards: Vec<&serde_json::Value> = raw["cards"].as_array().unwrap().iter().collect();
    let read: Vec<CardDef> = std::thread::scope(|s| {
        let h: Vec<_> = cards.chunks(cards.len() / 4 + 1).map(|p| { let used = &used; s.spawn(move || p.iter().map(|c| crate::scraper::record_from_api(c)).filter(|r| used.contains(&r.id)).map(CardDef::from_record).collect::<Vec<_>>()) }).collect();
        h.into_iter().flat_map(|x| x.join().unwrap()).collect()
    });
    for d in read { db.cards.insert(d.id.clone(), d); }
    (Arc::new(db), list)
}

pub struct Result { pub winner: Option<usize>, pub first: usize, pub turns: usize, pub asks: u64, pub ended: bool, pub log: Vec<String> }

/// One match; `each` sees the table at the start of every turn.
pub fn fight(db: &Arc<CardDb>, decks: [&DeckList; 2], seed: u64, skill: [Skill; 2], taste: [Option<&'static Taste>; 2], mut each: impl FnMut(&GameState)) -> Result {
    let mut g = GameState::new(db.clone(), decks[0].format, GameMode::BotVsBot, seed, [decks[0].clone(), decks[1].clone()], None, None);
    g.mind.skill = skill;
    g.mind.taste = taste;
    let mut ended = false;
    if g.setup().is_ok() {
        while g.turn < 120 {
            each(&g);
            if let Err(e) = g.take_turn() { ended = matches!(e, EngineStop::GameOver) || g.over; break; }
        }
    }
    Result { winner: g.winner, first: g.first_player, turns: g.turn, asks: g.seq, ended, log: g.log_lines.clone() }
}

fn env(name: &str, d: usize) -> usize { std::env::var(name).ok().and_then(|x| x.parse().ok()).unwrap_or(d) }

/// Run jobs on several threads with room for deep thoughts.
fn share<T: Send>(jobs: usize, work: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let (next, out) = (AtomicUsize::new(0), Mutex::new(Vec::new()));
    std::thread::scope(|s| for _ in 0..env("VG_THREADS", 4) {
        std::thread::Builder::new().stack_size(32 << 20).spawn_scoped(s, || loop {
            let i = next.fetch_add(1, Ordering::Relaxed);
            if i >= jobs { break; }
            let r = work(i);
            out.lock().unwrap().push((i, r));
        }).unwrap();
    });
    let mut v = out.into_inner().unwrap();
    v.sort_by_key(|x| x.0);
    v.into_iter().map(|x| x.1).collect()
}

mod tests {
    use super::*;

    /// VG_A against VG_B, each match played twice with the seats changed.
    #[test]
    #[ignore]
    fn which_is_better() {
        let (db, decks) = decks();
        let (a, b) = (Skill::named(&std::env::var("VG_A").unwrap_or("instinct".into())), Skill::named(&std::env::var("VG_B").unwrap_or("old".into())));
        let begin = std::time::Instant::now();
        for f in [Format::Standard, Format::Premium] {
            if std::env::var("VG_FORMAT").is_ok_and(|x| x != format!("{:?}", f)) { continue; }
            let list: Vec<&DeckList> = decks.iter().filter(|d| d.format == f).collect();
            let (time, empty) = (AtomicU64::new(0), AtomicUsize::new(0));
            let games = env("VG_GAMES", 200) / 2;
            let results = share(games * 2, |i| {
                let (k, turned) = (i / 2 + env("VG_SEED", 0), i % 2 == 1);
                let two = [list[k * 7 % list.len()], list[(k * 7 + 1 + k * 3 % (list.len() - 1)) % list.len()]];
                let t = std::time::Instant::now();
                let r = fight(&db, two, k as u64 + 1, if turned { [b, a] } else { [a, b] }, [None; 2], |_| {});
                time.fetch_add(t.elapsed().as_micros() as u64, Ordering::Relaxed);
                if !r.ended { println!("  no end: {} against {}, seed {}: {:?}", two[0].name, two[1].name, k + 1, r.log.iter().rev().take(5).collect::<Vec<_>>()); }
                if r.log.iter().rev().take(4).any(|l| l.contains("no cards left in deck")) { empty.fetch_add(1, Ordering::Relaxed); }
                (r.winner.map(|w| (w == 0) != turned), (r.first == 0) != turned, r.turns, r.asks)
            });
            let n = results.len() as f64;
            let rate = |v: &[&(Option<bool>, bool, usize, u64)]| if v.is_empty() { 0.0 } else { v.iter().map(|r| match r.0 { Some(true) => 1.0, Some(false) => 0.0, None => 0.5 }).sum::<f64>() / v.len() as f64 };
            let all: Vec<_> = results.iter().collect();
            let (first, second): (Vec<_>, Vec<_>) = results.iter().partition(|r| r.1);
            let p = rate(&all);
            println!("{:?}: A wins {:.1}% (+-{:.1}) of {} | going first {:.1}%, second {:.1}% | {:.1} turns, {:.0} questions, {:.1} ms a game | {:.1}% end with an empty deck | {} futures lost", f, p * 100.0, 196.0 * (p * (1.0 - p) / n).sqrt(), results.len(), rate(&first) * 100.0, rate(&second) * 100.0,
                results.iter().map(|r| r.2).sum::<usize>() as f64 / n, results.iter().map(|r| r.3).sum::<u64>() as f64 / n, time.into_inner() as f64 / 1000.0 / n, empty.into_inner() as f64 * 100.0 / n, LOST.swap(0, Ordering::Relaxed));
        }
        println!("{:.0} s", begin.elapsed().as_secs_f64());
    }

    /// What it is worth to play a single turn by VG_A instead of VG_B: both start from the same
    /// table, and matches played on by instinct tell how good the tables are that come out.
    /// Needs far less time than whole matches. VG_JUDGE: how many of them; VG_SECS: time to spend.
    #[test]
    #[ignore]
    fn one_turn() {
        use rand::{seq::SliceRandom, SeedableRng};
        let (db, decks) = decks();
        let decks: Vec<&DeckList> = decks.iter().filter(|d| !std::env::var("VG_FORMAT").is_ok_and(|x| x != format!("{:?}", d.format))).collect();
        let (a, b) = (Skill::named(&std::env::var("VG_A").unwrap_or("instinct".into())), Skill::named(&std::env::var("VG_B").unwrap_or("instinct".into())));
        let judge = env("VG_JUDGE", 200);
        let end = std::time::Instant::now() + std::time::Duration::from_secs(env("VG_SECS", 60) as u64);
        let v = share(env("VG_GAMES", 100_000), |i| {
            if std::time::Instant::now() > end { return None; }
            let k = i + env("VG_SEED", 0);
            let d = decks[k * 7 % decks.len()];
            let same: Vec<&&DeckList> = decks.iter().filter(|x| x.format == d.format).collect();
            let e = same[(k * 11 + k / decks.len()) % same.len()];
            let mut g = GameState::new(db.clone(), d.format, GameMode::BotVsBot, k as u64 + 7_000_000, [d.clone(), (*e).clone()], None, None);
            g.mind.skill = [Skill::Instinct; 2];
            g.setup().ok()?;
            for _ in 0..1 + k % 9 { g.take_turn().ok()?; }
            let p = k / 9 % 2;
            let play = |s: Skill| {
                let mut x = g.fork();
                x.mind.skill = [Skill::Instinct; 2];
                x.mind.skill[p] = s;
                let _ = x.take_turn();
                x
            };
            let worth = |x: &GameState| (0..judge).map(|n| {
                let mut y = x.fork();
                y.mind.skill = [Skill::Instinct; 2];
                y.rng = rand::rngs::StdRng::seed_from_u64(n as u64);
                for q in 0..2 { let mut r = rand::rngs::StdRng::seed_from_u64((n * 2 + q) as u64); y.players[q].deck.shuffle(&mut r); }
                while !y.over && y.turn < 120 && y.take_turn().is_ok() {}
                match y.winner { Some(w) if w == p => 1.0, Some(_) => 0.0, None => 0.5 }
            }).sum::<f64>() / judge as f64;
            let (x, y) = (worth(&play(a)), worth(&play(b)));
            Some((d.format, g.turn_player == p, x - y))
        });
        for f in [Format::Standard, Format::Premium] {
            for own in [true, false] {
                let d: Vec<f64> = v.iter().flatten().filter(|r| r.0 == f && r.1 == own).map(|r| r.2).collect();
                if d.len() < 2 { continue; }
                let (n, m) = (d.len() as f64, d.iter().sum::<f64>() / d.len() as f64);
                let s = (d.iter().map(|x| (x - m) * (x - m)).sum::<f64>() / n).sqrt();
                println!("{f:?}, {}: {:+.2}% (+-{:.2}) a turn, of {} turns; {:.0}% went the same way, spread {:.1}%", if own { "own turn " } else { "defending" }, m * 100.0, 196.0 * s / n.sqrt(), d.len(), d.iter().filter(|x| **x == 0.0).count() as f64 / n * 100.0, s * 100.0);
            }
        }
    }

    /// A number for everything that happens in many matches: a change that is only meant to make
    /// the game faster must leave it as it is.
    #[test]
    #[ignore]
    fn fingerprint() {
        use std::hash::{Hash, Hasher};
        let (db, decks) = decks();
        let v = share(env("VG_GAMES", 1000), |i| {
            let k = i + env("VG_SEED", 0);
            let d = &decks[k * 7 % decks.len()];
            let same: Vec<&DeckList> = decks.iter().filter(|x| x.format == d.format).collect();
            let e = same[(k * 11 + k / decks.len()) % same.len()];
            let mut h = std::collections::hash_map::DefaultHasher::new();
            let r = fight(&db, [d, e], k as u64, [Skill::Loose(3); 2], [None; 2], |g| g.log_lines.hash(&mut h));
            (r.log, r.asks, r.winner, r.turns).hash(&mut h);
            h.finish()
        });
        for (i, part) in v.chunks(100).enumerate() { println!("matches {}: {:016x}", i * 100, part.iter().fold(0u64, |a, x| a.rotate_left(7) ^ x)); }
    }

    /// How long it takes to play on for so many turns, on one thread.
    #[test]
    #[ignore]
    fn speed() {
        let (db, decks) = decks();
        for f in [Format::Standard, Format::Premium] {
            let list: Vec<&DeckList> = decks.iter().filter(|d| d.format == f).collect();
            let mut took = [(0.0, 0usize); 5];
            for k in 0..env("VG_GAMES", 60) {
                let two = [list[k * 7 % list.len()], list[(k * 7 + 1 + k * 3 % (list.len() - 1)) % list.len()]];
                let mut g = GameState::new(db.clone(), f, GameMode::BotVsBot, k as u64, [two[0].clone(), two[1].clone()], None, None);
                g.mind.skill = [Skill::Instinct; 2];
                if g.setup().is_err() { continue; }
                while !g.over {
                    for (i, turns) in [0, 1, 2, 3, 100].into_iter().enumerate() {
                        let t = std::time::Instant::now();
                        for _ in 0..3 { let mut x = g.fork(); x.mind.skill = [Skill::Instinct; 2]; for _ in 0..turns { if x.take_turn().is_err() { break; } } }
                        took[i].0 += t.elapsed().as_secs_f64() * 1000.0; took[i].1 += 3;
                    }
                    if g.take_turn().is_err() { break; }
                }
            }
            println!("{f:?}: {}", took.iter().zip(["copy", "1 turn", "2 turns", "3 turns", "to the end"]).map(|(t, n)| format!("{n} {:.3} ms", t.0 / t.1 as f64)).collect::<Vec<_>>().join(", "));
        }
    }

    /// `thoughts_come_true` with the decks of the arena.
    #[test]
    #[ignore]
    fn prophets() {
        let (db, decks) = decks();
        let wrong = Mutex::new(Vec::new());
        let n = share(env("VG_GAMES", 200), |i| {
            let k = i + env("VG_SEED", 0);
            let d = &decks[k * 7 % decks.len()];
            let same: Vec<&DeckList> = decks.iter().filter(|x| x.format == d.format).collect();
            let e = same[(k * 11 + k / decks.len()) % same.len()];
            let mut g = GameState::new(db.clone(), d.format, GameMode::BotVsBot, k as u64, [d.clone(), e.clone()], None, None);
            g.mind.skill = [Skill::Prophet(env("VG_ONE_OF", 7) as u32); 2];
            let _ = g.run();
            let end = super::super::tests::end_of(&g);
            for (when, t) in &g.mind.foretold {
                if super::super::tests::end_of(t) != end { wrong.lock().unwrap().push(format!("{:?} match {k}, {} against {}: {when}", d.format, d.name, e.name)); }
            }
            g.mind.foretold.len()
        });
        let wrong = wrong.into_inner().unwrap();
        println!("{} thoughts, {} went another way than the match", n.iter().sum::<usize>(), wrong.len());
        for w in wrong.iter().take(40) { println!("{}", w.replace('\n', " / ").chars().take(300).collect::<String>()); }
    }

    /// The instinct against itself with one number changed; what wins more matches is kept.
    /// VG_KNOBS: only these; VG_STEP: change in percent; VG_SECS: time to spend.
    #[test]
    #[ignore]
    fn tune() {
        let (db, decks) = decks();
        let games = env("VG_GAMES", 8000) / 2;
        let end = std::time::Instant::now() + std::time::Duration::from_secs(env("VG_SECS", 60) as u64);
        let only = std::env::var("VG_KNOBS").unwrap_or_default();
        let lists: Vec<Vec<&DeckList>> = [Format::Standard, Format::Premium].iter().filter(|f| !std::env::var("VG_FORMAT").is_ok_and(|x| x != format!("{:?}", f))).map(|f| decks.iter().filter(|d| d.format == *f).collect()).collect();
        // the share of matches won, and how far that is from a half in standard deviations
        let duel = |a: &'static Taste, b: &'static Taste, seed: usize| -> (f64, f64) {
            let v = share(games, |i| {
                let (k, list) = (seed + i, &lists[i % lists.len()]);
                let two = [list[k * 7 % list.len()], list[(k * 7 + 1 + k * 3 % (list.len() - 1)) % list.len()]];
                (0..2).map(|turn| { let r = fight(&db, two, k as u64 + 1, [Skill::Instinct; 2], if turn == 1 { [Some(b), Some(a)] } else { [Some(a), Some(b)] }, |_| {}); match r.winner { Some(w) if w == turn => 0.5, Some(_) => 0.0, None => 0.25 } }).sum::<f64>()
            });
            let n = v.len() as f64;
            let m = v.iter().sum::<f64>() / n;
            let s = (v.iter().map(|x| (x - m) * (x - m)).sum::<f64>() / n / n).sqrt();
            (m, if s > 0.0 { (m - 0.5) / s } else { 0.0 })
        };
        let start = of(if std::env::var("VG_FORMAT").is_ok_and(|x| x == "Premium") { Format::Premium } else { Format::Standard });
        let (mut best, mut seed) = (start, env("VG_SEED", 0));
        let step = 1.0 + env("VG_STEP", 30) as f32 / 100.0;
        for (name, knob) in KNOBS.iter().filter(|k| only.is_empty() || only.split(',').any(|x| x == k.0)) {
            for up in [true, false] {
                let mut kept = false;
                for _ in 0..4 {
                    if std::time::Instant::now() > end { break; }
                    let mut t = best.clone();
                    let v = knob(&mut t);
                    let old = *v;
                    *v = if old.abs() < 0.02 { old + if up { 0.08 } else { -0.08 } } else if up { old * step } else { old / step };
                    let new = *v;
                    let t: &'static Taste = Box::leak(Box::new(t));
                    let (p, z) = duel(t, best, seed);
                    seed += games;
                    // twice, so that luck alone does not decide
                    let (q, y) = if z > 1.0 { duel(t, best, seed) } else { (0.0, 0.0) };
                    if z > 1.0 { seed += games; }
                    let good = z > 1.0 && z + y > 2.6;
                    println!("{name} {old:.3} -> {new:.3}: {:.2}% (z {z:.1}) {}{}", p * 100.0, if z > 1.0 { format!("then {:.2}% (z {y:.1}) ", q * 100.0) } else { String::new() }, if good { "KEPT" } else { "" });
                    if !good { break; }
                    best = t;
                    kept = true;
                }
                if kept { break; }
            }
        }
        let mut last = best.clone();
        for (name, knob) in KNOBS { let (v, was) = (*knob(&mut last), *knob(&mut start.clone())); if v != was { println!("SET {name} = {v:.3} (was {was})"); } }
        let (p, z) = duel(best, start, seed);
        println!("all changes together: {:.2}% (z {z:.1}) after {} matches", p * 100.0, seed * 2);
    }

    /// The instinct with some of its numbers changed, against itself: VG_SET=name=value,...
    #[test]
    #[ignore]
    fn compare() {
        let (db, decks) = decks();
        for f in [Format::Standard, Format::Premium] {
            if std::env::var("VG_FORMAT").is_ok_and(|x| x != format!("{:?}", f)) { continue; }
            let mut t = of(f).clone();
            for (name, v) in std::env::var("VG_SET").expect("set VG_SET").split(',').filter_map(|x| x.split_once('=')) { *KNOBS.iter().find(|k| k.0 == name).unwrap().1(&mut t) = v.parse().unwrap(); }
            let t: &'static Taste = Box::leak(Box::new(t));
            let list: Vec<&DeckList> = decks.iter().filter(|d| d.format == f).collect();
            let v = share(env("VG_GAMES", 8000) / 2, |i| {
                let k = env("VG_SEED", 0) + i;
                let two = [list[k * 7 % list.len()], list[(k * 7 + 1 + k * 3 % (list.len() - 1)) % list.len()]];
                (0..2).map(|turn| { let r = fight(&db, two, k as u64 + 1, [Skill::Instinct; 2], if turn == 1 { [None, Some(t)] } else { [Some(t), None] }, |_| {}); match r.winner { Some(w) if w == turn => 0.5, Some(_) => 0.0, None => 0.25 } }).sum::<f64>()
            });
            let (n, m) = (v.len() as f64, v.iter().sum::<f64>() / v.len() as f64);
            println!("{f:?}: {:.2}% (+-{:.2}) of {} matches", m * 100.0, 196.0 * (v.iter().map(|x| (x - m) * (x - m)).sum::<f64>() / n / n).sqrt(), v.len() * 2);
        }
    }

    /// What the bot thinks each ability brings, in the middle of a match: VG_FORMAT, VG_SEED.
    #[test]
    #[ignore]
    fn opinions() {
        let (db, decks) = decks();
        let f = if std::env::var("VG_FORMAT").is_ok_and(|x| x == "Premium") { Format::Premium } else { Format::Standard };
        let list: Vec<&DeckList> = decks.iter().filter(|d| d.format == f).collect();
        let mut seen = std::collections::HashSet::new();
        for k in env("VG_SEED", 1)..env("VG_SEED", 1) + env("VG_GAMES", 5) {
            let mut g = GameState::new(db.clone(), f, GameMode::BotVsBot, k as u64, [list[k * 7 % list.len()].clone(), list[(k * 5 + 1) % list.len()].clone()], None, None);
            g.mind.skill = [Skill::Instinct; 2];
            let _ = g.setup();
            while !g.over && g.turn < 7 { let _ = g.take_turn(); }
            let (me, mut cards) = (g.turn_player, g.players[0].hand.clone());
            cards.extend(g.players[me].hand.iter().chain(g.players[me].circles.values()));
            for p in 0..2 {
                let t = super::super::instinct::Table::new(&g, p);
                for u in cards.iter().filter(|u| g.cards[u].owner == p) {
                    let look = super::super::brings::Look::new(&t, *u);
                    for a in &g.cards[u].def.abilities {
                        if a.kind == crate::cards::AbilityKind::Cont || !seen.insert(a.text.clone()) { continue; }
                        println!("{:+.2} (by its words {:+.2}), costs {:.2} | {} [{}] {}", look.brings(a), super::super::worth::promise(&a.text), a.cost.as_ref().map_or(0.0, |c| super::super::worth::price(&g, p, *u, c)), g.cards[u].def.name, g.zone_tag(*u), a.text.replace('\n', " / "));
                    }
                }
            }
        }
    }

    /// One match to read: VG_SEED, VG_FORMAT, VG_A against VG_B.
    #[test]
    #[ignore]
    fn show_one() {
        let (db, decks) = decks();
        let f = if std::env::var("VG_FORMAT").is_ok_and(|x| x == "Premium") { Format::Premium } else { Format::Standard };
        let list: Vec<&DeckList> = decks.iter().filter(|d| d.format == f).collect();
        let k = env("VG_SEED", 1);
        let skill = ["VG_A", "VG_B"].map(|v| Skill::named(&std::env::var(v).unwrap_or("instinct".into())));
        let mut out = String::new();
        std::thread::scope(|s| { std::thread::Builder::new().stack_size(64 << 20).spawn_scoped(s, || {
            let mut g = GameState::new(db.clone(), f, GameMode::BotVsBot, k as u64, [list[k * 7 % list.len()].clone(), list[(k * 5 + 1) % list.len()].clone()], None, None);
            g.mind.skill = skill;
            let _ = g.setup();
            while !g.over && g.turn < 60 {
                out += &std::mem::take(&mut g.log_lines).join("\n");
                for p in 0..2 {
                    let on: Vec<String> = g.units_in(p, "field").iter().map(|u| format!("{}{}", g.describe(*u), if g.cards[u].rest { " resting" } else { "" })).collect();
                    let hand: Vec<String> = g.players[p].hand.iter().map(|u| format!("{} G{} {}/{}", g.cards[u].def.name, g.cards[u].def.grade, g.cards[u].def.power / 1000, g.cards[u].def.shield / 1000)).collect();
                    out += &format!("\n   {} | damage {} | {} | hand: {}", g.players[p].name, g.players[p].damage.len(), on.join(", "), hand.join(", "));
                }
                out += &format!("\n   chance of Bot A: {:.2}\n", value::chance(&g, 0));
                let _ = g.take_turn();
            }
            out += &g.log_lines.join("\n");
        }).unwrap(); });
        println!("{out}");
    }

    /// Tables at the start of a turn and who won in the end, for `value`. VG_OUT gets rows of
    /// 32-bit numbers: the match, 1 for Premium, the turn, who starts it, 1 if player 0 won, the
    /// numbers of both decks, and both sides of the table.
    #[test]
    #[ignore]
    fn learn() {
        use std::io::Write;
        let (db, decks) = decks();
        let skill = Skill::named(&std::env::var("VG_A").unwrap_or("loose:7".into()));
        let out = Mutex::new(std::io::BufWriter::new(std::fs::File::create(std::env::var("VG_OUT").expect("set VG_OUT")).unwrap()));
        share(env("VG_GAMES", 1000), |i| {
            let k = i + env("VG_SEED", 0);
            let d = k * 7 % decks.len();
            let same: Vec<usize> = (0..decks.len()).filter(|x| decks[*x].format == decks[d].format).collect();
            let e = same[(k * 11 + k / decks.len()) % same.len()];
            let mut rows = Vec::new();
            let r = fight(&db, [&decks[d], &decks[e]], k as u64 + 50_000, [skill; 2], [None; 2], |g| if g.turn > 0 { rows.push((g.turn, g.turn_player, value::side(g, 0), value::side(g, 1))) });
            let Some(w) = r.winner else { return };
            let premium = f32::from(u8::from(decks[d].format == Format::Premium));
            let bytes: Vec<u8> = rows.iter().flat_map(|(t, p, a, b)| [i as f32, premium, *t as f32, *p as f32, f32::from(u8::from(w == 0)), d as f32, e as f32].into_iter().chain(*a).chain(*b).flat_map(f32::to_le_bytes).collect::<Vec<u8>>()).collect();
            out.lock().unwrap().write_all(&bytes).unwrap();
        });
    }
}
