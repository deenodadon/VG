//! Looking ahead. The match leaves a trail: a copy of the table at the last crossroads of the
//! turn, and every answer given since. To see what an answer leads to, the bot takes a copy, gives
//! the same answers again until it stands at the present question, and plays on from there.
use super::{instinct, settle, value, worth, Choice, Skill};
use crate::cards::{CardDef, CardType, Format, SharedDef, TriggerType};
use crate::engine::protocol::{DecisionKind, DecisionRequest};
use crate::engine::state::{EngineStop, GameState};
use rand::rngs::StdRng;
use rand::seq::SliceRandom;
use rand::{Rng, SeedableRng};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Points of a turn from which it can be played on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Stage { Start, Ride, Stride, Main, Battle }

impl Stage {
    pub fn of(phase: &str) -> Option<Stage> {
        Some(match phase { "ride" => Stage::Ride, "stride" => Stage::Stride, "main" => Stage::Main, "battle" => Stage::Battle, _ => return None })
    }
}

/// A question and what was answered.
#[derive(Debug, Clone)]
pub struct Answer { player: usize, prompt: String, options: usize, pick: Vec<usize>, circle: Option<String> }

impl Answer {
    fn to(req: &DecisionRequest, pick: Vec<usize>, circle: Option<String>) -> Answer { Answer { player: req.player, prompt: req.prompt.clone(), options: req.options.len(), pick, circle } }
    fn fits(&self, req: &DecisionRequest) -> bool { self.player == req.player && self.options == req.options.len() && self.prompt == req.prompt }
}

pub struct Trail { from: GameState, stage: Stage, answers: Vec<Answer> }

/// How much work goes into a question.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Effort {
    /// answers looked at
    pub width: usize,
    /// futures played for all of them together, at most
    pub futures: usize,
    /// turns played after the present one. The net then says who is ahead: to play on to the end
    /// would be right more often, but with all the luck of a whole match in it
    pub turns: usize,
}

/// A table that exists only in the bot's head.
pub struct Dream {
    script: Arc<Vec<Answer>>, at: usize, first: Option<Choice>, now: Answer, keep: Vec<u64>, seed: u64, asked: usize, lost: bool,
    /// no card is dealt anew, and luck is that of the match: this thought has to come true
    #[cfg(test)]
    exact: Option<StdRng>,
}

/// More questions than any turn needs: something goes round in circles.
const ENOUGH: usize = 600;

impl GameState {
    /// A crossroads: from here a copy of the table can play the turn on.
    pub fn mark(&mut self, stage: Stage) {
        let thinks = self.mind.dream.is_none() && (0..2).any(|p| match self.mind.skill[p] {
            Skill::Auto => self.tx.is_some() && self.is_bot(p),
            #[cfg(test)]
            Skill::Thinker(_) | Skill::Prophet(_) => true,
            #[cfg(test)]
            _ => false,
        });
        if thinks { self.mind.trail = Some(Box::new(Trail { from: self.fork(), stage, answers: Vec::new() })); }
    }

    /// An answer that was given, by whomever.
    pub fn leave_trail(&mut self, req: &DecisionRequest, pick: &[usize], circle: &Option<String>) {
        if let Some(t) = &mut self.mind.trail { t.answers.push(Answer::to(req, pick.to_vec(), circle.clone())); }
    }
}

/// A question asked in a dream.
pub fn dream(g: &mut GameState, req: &DecisionRequest) -> Result<(Vec<usize>, Option<String>), EngineStop> {
    let Some(mut d) = g.mind.dream.take() else { return Err(EngineStop::Quit) };
    d.asked += 1;
    let mut stop = false;
    let mut out = None;
    if let Some(a) = d.script.get(d.at) {
        d.at += 1;
        if a.fits(req) { out = Some((a.pick.clone(), a.circle.clone())); } else { d.lost = true; stop = true; }
    } else if let Some(c) = d.first.take() {
        if d.now.fits(req) {
            let mut rng = StdRng::seed_from_u64(d.seed);
            #[cfg(test)]
            let real = d.exact.take();
            #[cfg(not(test))]
            let real: Option<StdRng> = None;
            if let Some(r) = real { rng = r; } else { deal(g, req.player, &d.keep, &mut rng); }
            g.rng = rng;
            g.mind.plan = Default::default();
            settle(g, req, &c);
            out = Some((c.pick, c.circle));
        } else { d.lost = true; stop = true; }
    } else if d.asked > ENOUGH { stop = true; }
    g.mind.dream = Some(d);
    if stop { g.ui_gone = true; return Err(EngineStop::Quit); }
    Ok(out.unwrap_or_else(|| {
        let c = instinct(g, req);
        settle(g, req, &c);
        (c.pick, c.circle)
    }))
}

/// Deal the cards this player cannot see anew: the other hand among the other deck, and the
/// order of both decks. What lies open or is being looked at stays.
pub fn deal(g: &mut GameState, me: usize, keep: &[u64], rng: &mut StdRng) {
    for p in 0..2 {
        let hidden = |u: &u64| !keep.contains(u) && g.cards.get(u).is_some_and(|c| c.def.pseudo.is_none());
        let mut places: Vec<u64> = if p == me { vec![] } else { g.players[p].hand.iter().copied().filter(|u| hidden(u) && !g.cards[u].shown).collect() };
        let held = places.len();
        places.extend(g.players[p].deck.iter().copied().filter(hidden));
        let mut defs: Vec<SharedDef> = places.iter().map(|u| g.cards[u].def.clone()).collect();
        // sorted first, so that not even the order they really lie in plays a part
        defs.sort_by(|a, b| a.id.cmp(&b.id));
        defs.shuffle(rng);
        if held > 0 {
            // the hand first: the more likely a card is held, the sooner its turn comes
            let mut soon: Vec<(f32, SharedDef)> = defs.into_iter().map(|d| (-(1.0 - rng.gen::<f32>()).ln() / kept(g, p, &d), d)).collect();
            soon.select_nth_unstable_by(held - 1, |a, b| a.0.total_cmp(&b.0));
            defs = soon.into_iter().map(|x| x.1).collect();
        }
        for (u, d) in places.into_iter().zip(defs) { if let Some(c) = g.cards.get_mut(&u) { c.def = d; } }
    }
}

/// How much more likely than an ordinary card this one is to be in the hand of a player who has
/// had their turn: what attacks is on the table by then, and what guards best is kept for later.
/// Counted in 12000 matches.
fn kept(g: &GameState, p: usize, d: &CardDef) -> f32 {
    let premium = g.format == Format::Premium;
    if d.sentinel { return 3.2; }
    if let Some(t) = d.trigger {
        // triggers are the first to go when this player is attacked
        let gone = if g.turn_player == p { 1.0 } else { 0.7f32.powi(g.battles.min(5) as i32) };
        return gone * match t { TriggerType::Over => 2.3, TriggerType::Heal if premium => 1.0, TriggerType::Heal | TriggerType::Crit | TriggerType::Front => 0.6, TriggerType::Stand => 0.4, TriggerType::Draw => 0.25 };
    }
    if d.card_type != CardType::Unit { return if premium { 2.2 } else { 1.0 }; }
    match (premium, d.grade - worth::vg_grade(g, p)) { (false, ..=-1) => 0.7, (false, 0) => 1.1, (false, _) => 1.4, (true, ..=0) => 0.6, (true, _) => 2.5 }
}

/// Play one future of this answer: the chance to win some turns later. None if the way back to
/// the question was lost.
fn play(from: &GameState, stage: Stage, dream: Dream, me: usize, turns: usize) -> Option<f32> {
    let mut g = from.fork();
    g.mind.dream = Some(Box::new(dream));
    let mut going = g.go_on(stage).is_ok();
    for _ in 0..turns {
        if !going || g.over { break; }
        if let Some(d) = g.mind.dream.as_mut() { d.asked = 0; }
        going = g.take_turn().is_ok();
    }
    let d = g.mind.dream.as_ref()?;
    if d.lost || d.first.is_some() { return None; }
    Some(value::chance(&g, me))
}

/// Questions whose answers hardly matter, or never change: of 3200 boosts, not to boost was better
/// no more often than luck alone makes it look.
fn minor(req: &DecisionRequest) -> bool {
    let p = req.prompt.as_str();
    p.starts_with("Boost ") || p.starts_with("Counter-Blast") || p.starts_with("Counter-Charge") || p.starts_with("Soul-Blast") || p.starts_with("Choose an automatic ability") || p.starts_with("HEAL trigger: choose damage")
        || p.starts_with("Mulligan") || p.contains("first vanguard") || p.contains("Go first or second")
}

/// The answers to compare: the best by instinct, not too many ways to play the same card.
fn shortlist(all: &[Choice], req: &DecisionRequest, width: usize) -> Vec<usize> {
    let mut v: Vec<usize> = Vec::new();
    for (i, c) in all.iter().enumerate() {
        // the rest is out of the question
        if v.len() >= width || all[0].score - c.score > 8.0 { break; }
        let same = v.iter().filter(|j| all[**j].pick == c.pick).count();
        if req.kind == DecisionKind::Action && c.circle.is_some() && same >= 2 { continue; }
        v.push(i);
    }
    // doing nothing more is always one of them, but a grade that can be ridden is ridden
    if req.kind == DecisionKind::Action && !(req.phase == "ride" && all.first().is_some_and(|c| c.score > 2.0)) {
        let end = |c: &Choice| c.pick.first().is_some_and(|i| matches!(req.options[*i].kind.as_str(), "end" | "skip"));
        if !v.iter().any(|i| end(&all[*i])) { if let Some(i) = all.iter().position(end) { v.pop(); v.push(i); } }
    }
    v
}

/// How the match ends from here if both sides go on by instinct, played in the head with the real
/// cards and the real luck.
#[cfg(test)]
pub fn foretell(g: &GameState, req: &DecisionRequest, first: &Choice) -> Option<GameState> {
    let trail = g.mind.trail.as_ref()?;
    let mut t = trail.from.fork();
    t.mind.dream = Some(Box::new(Dream { script: Arc::new(trail.answers.clone()), at: 0, first: Some(first.clone()), now: Answer::to(req, vec![], None), keep: vec![], seed: 0, asked: 0, lost: false, exact: Some(g.rng.clone()) }));
    let mut going = t.go_on(trail.stage).is_ok();
    while going && !t.over && t.turn < 120 {
        if let Some(d) = t.mind.dream.as_mut() { d.asked = 0; }
        going = t.take_turn().is_ok();
    }
    Some(t)
}

/// The answer that turns out best, or None if there is nothing to think about.
pub fn best(g: &GameState, req: &DecisionRequest, all: &[Choice]) -> Option<Choice> {
    if all.len() < 2 || g.mind.dream.is_some() { return None; }
    let (effort, until, workers) = match g.mind.skill[req.player] {
        Skill::Auto if g.tx.is_some() && g.is_bot(req.player) => {
            // no time to think: then its instinct has to do
            let ms = match crate::engine::bot_delay_ms() { 0 => return None, n => n.clamp(100, 2000) };
            let cores = std::thread::available_parallelism().map_or(2, |n| n.get());
            (Effort { width: 12, futures: usize::MAX, turns: 2 }, Some(Instant::now() + Duration::from_millis(ms)), (cores - 1).clamp(1, 6))
        }
        #[cfg(test)]
        Skill::Thinker(e) => (e, None, 0),
        _ => return None,
    };
    if minor(req) { return None; }
    let trail = g.mind.trail.as_ref()?;
    let list = shortlist(all, req, effort.width);
    if list.len() < 2 { return None; }

    let script = Arc::new(trail.answers.clone());
    let keep: Vec<u64> = req.options.iter().filter_map(|o| o.card_uid).chain(req.source_uid).collect();
    let salt = g.seq.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ g.turn as u64;
    let me = req.player;
    let one = |from: &GameState, c: usize, k: usize| -> Option<f32> {
        let dream = Dream { script: script.clone(), at: 0, first: Some(all[list[c]].clone()), now: Answer::to(req, vec![], None), keep: keep.clone(), seed: salt.wrapping_add(k as u64 * 7919), asked: 0, lost: false, #[cfg(test)] exact: None };
        // a thought that goes wrong is left out
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| play(from, trail.stage, dream, me, effort.turns))).unwrap_or(None)
    };

    // how much worse than the first one the instinct thinks each answer is
    let behind: Vec<f32> = list.iter().map(|i| all[0].score - all[*i].score).collect();
    // seen[c][k]: how the k-th future went for answer c. The futures are the same for all of them.
    let mut seen: Vec<Vec<f32>> = vec![Vec::new(); list.len()];
    let mut alive: Vec<usize> = (0..list.len()).collect();
    let (mut done, mut left, mut lead) = (0, effort.futures, 0);
    while alive.len() > 1 && left >= alive.len() {
        let batch = if done == 0 { 8 } else { (48 / alive.len()).max(8) }.min(left / alive.len());
        let jobs: Vec<(usize, usize)> = (done..done + batch).flat_map(|k| alive.iter().map(move |c| (*c, k))).collect();
        left -= jobs.len();
        let mut results: Vec<(usize, usize, Option<f32>)> = if workers == 0 {
            jobs.iter().map(|&(c, k)| (c, k, one(&trail.from, c, k))).collect()
        } else {
            let next = AtomicUsize::new(0);
            std::thread::scope(|s| {
                let hands: Vec<_> = (0..workers).filter_map(|_| {
                    let (from, next, jobs, one) = (trail.from.fork(), &next, &jobs, &one);
                    std::thread::Builder::new().name(NAME.into()).stack_size(16 << 20).spawn_scoped(s, move || {
                        let mut v = Vec::new();
                        while let Some(&(c, k)) = jobs.get(next.fetch_add(1, Ordering::Relaxed)) {
                            if until.is_some_and(|t| Instant::now() > t) && done > 0 { break; }
                            v.push((c, k, one(&from, c, k)));
                        }
                        v
                    }).ok()
                }).collect();
                hands.into_iter().flat_map(|h| h.join().unwrap_or_default()).collect()
            })
        };
        // only futures that every answer went through can be compared, each with the same future
        // of the others: the threads do not hand them in one after the other
        let whole: Vec<usize> = (done..done + batch).filter(|k| results.iter().filter(|r| r.1 == *k && r.2.is_some()).count() == alive.len()).collect();
        results.sort_by_key(|r| (r.0, r.1));
        for (c, k, r) in results { if let (Some(x), true) = (r, whole.contains(&k)) { seen[c].push(x); } }
        done += batch;
        #[cfg(test)]
        if whole.len() < batch { super::arena::LOST.fetch_add(batch - whole.len(), Ordering::Relaxed); }
        if seen[alive[0]].is_empty() { return None; }
        lead = leader(&seen, &behind, &alive);
        // what always comes to the same needs no second look
        alive.retain(|c| *c == lead || seen[*c] != seen[lead] && { let (gain, off) = better(&seen, &behind, lead, *c); gain + 1.7 * off > 0.0 && off > 0.001 });
        if until.is_some_and(|t| Instant::now() > t) { break; }
    }
    #[cfg(test)]
    super::arena::note(g, req, &list.iter().map(|i| &all[*i]).collect::<Vec<_>>(), &seen);
    Some(all[list[verdict(&seen, &behind, lead)]].clone())
}

/// The answer the instinct likes best, unless another one is clearly better. Of 850 answers that
/// were played on to the end of the match, those that promised less than one percent more to win
/// were worth nothing, and they often looked odd.
pub fn verdict(seen: &[Vec<f32>], behind: &[f32], lead: usize) -> usize {
    if better(seen, behind, 0, lead).0 < 0.01 { 0 } else { lead }
}

/// The name of the threads that think: what goes wrong there does not end the match.
pub const NAME: &str = "thinking";

/// What the mark of an answer says before any future was played, when the instinct likes it so much
/// less than its first one: how much worse it usually turns out to be, and how far from that it
/// may lie, squared. Taken from 2800 questions whose answers were played on a hundred times each.
fn guess(behind: f32) -> (f32, f32) {
    let d = behind.clamp(0.0, 5.0);
    (-0.05 * d, (0.035 + 0.03 * d + 0.004 * d * d).powi(2) - 0.0006)
}

/// How much better answer `b` is than answer `a`, and how far off that may be. What the instinct
/// says and what the futures say both count, each as much as it can be trusted.
fn better(seen: &[Vec<f32>], behind: &[f32], a: usize, b: usize) -> (f32, f32) {
    // the usual difference in luck between two futures, squared
    const USUAL: f32 = 0.02;
    let n = seen[a].len().min(seen[b].len()) as f32;
    let gap = || seen[b].iter().zip(&seen[a]).map(|(x, y)| x - y);
    let mean = gap().sum::<f32>() / n;
    // a few futures that go the same way do not prove that all of them will
    let luck = (gap().map(|x| (x - mean).powi(2)).sum::<f32>() + 3.0 * USUAL) / (n + 2.0) / n;
    let ((ma, ra), (mb, rb)) = (guess(behind[a]), guess(behind[b]));
    let (before, room) = (mb - ma, ra + rb);
    (before + (mean - before) * room / (room + luck), (room * luck / (room + luck)).sqrt())
}

/// The answer that no other one is likely to be better than.
fn leader(seen: &[Vec<f32>], behind: &[f32], alive: &[usize]) -> usize {
    let mut lead = alive[0];
    for _ in 0..alive.len() {
        let Some((c, x)) = alive.iter().filter(|c| **c != lead).map(|c| (*c, better(seen, behind, lead, *c).0)).max_by(|a, b| a.1.total_cmp(&b.1)) else { break };
        if x <= 0.0 { break; }
        lead = c;
    }
    lead
}
