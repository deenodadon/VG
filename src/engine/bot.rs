//! The computer opponent.
//!
//! It answers every question the game asks. `instinct` marks the possible answers with what it
//! knows about the game: magic numbers, shield, damage, what a text promises. `think` then takes
//! the best of them, plays each one on from here on a copy of the table with the real rules, for
//! both sides, and keeps the one that wins most often. It never looks at cards it could not know:
//! before each try, the other hand and both decks are dealt anew from the cards it has not seen.
mod brings;
mod guard;
mod instinct;
#[cfg(test)]
pub mod arena;
#[cfg(test)]
mod sparring;
#[cfg(test)]
mod tests;
mod taste;
pub mod think;
mod value;
mod worth;

pub use instinct::Aim;
pub use think::Stage;

use crate::engine::protocol::{DecisionAnswer, DecisionRequest};
use crate::engine::state::{GameState, Still};

/// One way to answer a question.
#[derive(Debug, Clone, Default)]
pub struct Choice {
    pub pick: Vec<usize>,
    /// the circle, when a card is called
    pub circle: Option<String>,
    /// cards that go to (GC) after this one
    pub then: Vec<u64>,
    pub score: f32,
}

/// How well a seat plays.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Skill {
    /// it thinks when it is a bot's seat in a real match, and trusts its instinct otherwise
    #[default]
    Auto,
    #[cfg(test)]
    Old,
    #[cfg(test)]
    Instinct,
    /// instinct, but so many answers out of a hundred are any of the possible ones: matches to
    /// learn from have to show what odd moves lead to
    #[cfg(test)]
    Loose(u32),
    /// it thinks ahead with this much work
    #[cfg(test)]
    Thinker(think::Effort),
    /// instinct, but once in so many questions it plays the match to the end in its head
    #[cfg(test)]
    Prophet(u32),
}

/// What the bot keeps in its head during a match.
#[derive(Default)]
pub struct Mind {
    pub skill: [Skill; 2],
    /// cards each player has decided to put on (GC) next
    pub plan: [Vec<u64>; 2],
    /// columns that changed places, and in which turn: once is enough
    pub moved: Vec<(usize, String)>,
    /// how the match got from the last crossroads to here
    pub trail: Option<Box<think::Trail>>,
    /// this table is only a thought
    pub dream: Option<Box<think::Dream>>,
    #[cfg(test)]
    pub taste: [Option<&'static taste::Taste>; 2],
    /// what a `Prophet` saw: the question, and the table at the end of the match
    #[cfg(test)]
    pub foretold: Vec<(String, GameState)>,
}

impl Mind {
    /// For a copy of the table.
    pub fn copy(&self) -> Mind {
        Mind {
            plan: self.plan.clone(),
            moved: self.moved.clone(),
            #[cfg(test)]
            taste: self.taste,
            ..Default::default()
        }
    }
}

/// What has to be remembered about an answer.
fn settle(g: &mut GameState, req: &DecisionRequest, c: &Choice) {
    if req.phase == "guard" { g.mind.plan[req.player] = c.then.clone(); }
    remember(g, req, &c.pick);
}

/// A column that changes places does so once in a turn.
fn remember(g: &mut GameState, req: &DecisionRequest, pick: &[usize]) {
    if let Some((a, _)) = pick.first().and_then(|i| req.options.get(*i)).filter(|o| o.kind == "move").and_then(|o| o.cols.as_ref()) {
        g.mind.moved.retain(|m| m.0 == g.turn);
        g.mind.moved.push((g.turn, a.clone()));
    }
}

/// The answers worth a thought, best first. Copies of a card are one answer.
fn choices(g: &GameState, req: &DecisionRequest) -> Vec<Choice> {
    taste::wear(taste::of(g.format));
    #[cfg(test)]
    if let Some(t) = g.mind.taste[req.player] { taste::wear(t); }
    let _still = Still::new(g);
    let mut v = instinct::weigh(g, req);
    v.retain(|c| !c.pick.first().and_then(|i| req.options.get(*i)).and_then(|o| o.cols.as_ref()).is_some_and(|(a, _)| g.mind.moved.contains(&(g.turn, a.clone()))));
    v.retain(|c| c.pick.len() >= req.min && c.pick.len() <= req.max && c.pick.iter().all(|i| *i < req.options.len()));
    v.sort_by(|a, b| b.score.total_cmp(&a.score));
    let alike = |a: usize, b: usize| a == b || {
        let (x, y) = (&req.options[a], &req.options[b]);
        let card = |o: &crate::engine::protocol::DecisionOption| o.card_uid.and_then(|u| g.cards.get(&u)).filter(|k| k.zone != "field" && k.mods.is_empty());
        card(x).zip(card(y)).is_some_and(|(j, k)| x.kind == y.kind && j.def.id == k.def.id && j.zone == k.zone && j.face_up == k.face_up && x.ai_idx == y.ai_idx)
    };
    let name = |u: &u64| g.cards.get(u).map(|k| k.def.id.as_str());
    let same = |a: &Choice, b: &Choice| a.circle == b.circle && a.pick.len() == b.pick.len() && a.then.len() == b.then.len()
        && a.pick.iter().zip(&b.pick).all(|(i, j)| alike(*i, *j)) && a.then.iter().zip(&b.then).all(|(i, j)| name(i) == name(j));
    let mut kept: Vec<Choice> = Vec::with_capacity(v.len());
    for c in v { if !kept.iter().any(|k| same(k, &c)) { kept.push(c); } }
    kept
}

/// The answer to give without thinking ahead.
fn instinct(g: &mut GameState, req: &DecisionRequest) -> Choice {
    if let Some(c) = going_on(g, req) { return c; }
    choices(g, req).into_iter().next().unwrap_or_else(|| Choice { pick: (0..req.min).collect(), ..Default::default() })
}

/// The next card of a guard that was planned before.
fn going_on(g: &mut GameState, req: &DecisionRequest) -> Option<Choice> {
    if req.phase != "guard" || req.kind != crate::engine::protocol::DecisionKind::Action || g.battle.is_none() { return None; }
    let plan = std::mem::take(&mut g.mind.plan[req.player]);
    let (next, rest) = plan.split_first()?;
    let i = req.options.iter().position(|o| o.card_uid == Some(*next) && matches!(o.kind.as_str(), "guard" | "intercept"))?;
    // the attack was stopped some other way
    if guard::steps_now(g, req.player) == 0 && !guard::more_to_come(g, req.player) { return None; }
    Some(Choice { pick: vec![i], then: rest.to_vec(), ..Default::default() })
}

pub fn decide(g: &mut GameState, req: &DecisionRequest) -> DecisionAnswer {
    let out = |c: Choice| DecisionAnswer::Indices { seq: req.seq, indices: c.pick, circle: c.circle };
    if req.options.is_empty() { return out(Choice::default()); }
    #[cfg(test)]
    if g.mind.skill[req.player] == Skill::Old { return sparring::decide(g, req); }
    let c = match going_on(g, req) {
        Some(c) => c,
        None => {
            let all = choices(g, req);
            #[cfg(test)]
            if let (Skill::Loose(n), true) = (g.mind.skill[req.player], all.len() > 1) {
                use rand::Rng;
                if g.rng.gen_range(0..100) < n {
                    let c = all[g.rng.gen_range(0..all.len())].clone();
                    settle(g, req, &c);
                    return out(c);
                }
            }
            #[cfg(test)]
            if let (Skill::Prophet(n), true) = (g.mind.skill[req.player], all.len() > 1) {
                if g.seq % n as u64 == 0 {
                    if let Some(t) = think::foretell(g, req, &all[0]) { g.mind.foretold.push((format!("turn {}, {}: {}", g.turn, req.phase, req.prompt), t)); }
                }
            }
            match think::best(g, req, &all) {
                Some(c) => c,
                None => all.into_iter().next().unwrap_or_else(|| Choice { pick: (0..req.min).collect(), ..Default::default() }),
            }
        }
    };
    settle(g, req, &c);
    out(c)
}
