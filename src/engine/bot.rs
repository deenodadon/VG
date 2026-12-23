//! Computer opponent. It plays by simple Vanguard heuristics with a little
//! randomness so games don't repeat: it attacks with units that can actually
//! hit, picks targets it can beat, guards based on its damage and keeps some
//! shield in hand, and replaces weak rear-guards with stronger ones.
use crate::engine::protocol::{DecisionAnswer, DecisionKind, DecisionOption, DecisionRequest};
use crate::engine::state::{back_of, is_front_circle, GameState};
use rand::Rng;

fn ans(req: &DecisionRequest, indices: Vec<usize>, circle: Option<String>) -> DecisionAnswer {
    DecisionAnswer::Indices { seq: req.seq, indices, circle }
}

fn circle_of(game: &GameState, uid: u64) -> Option<String> {
    game.cards.get(&uid).and_then(|c| c.circle.clone())
}

/// Power the unit will attack with, counting a standing booster behind it.
fn attack_power(game: &GameState, pidx: usize, uid: u64) -> i64 {
    let mut p = game.power_of(uid, false);
    if let Some(back) = circle_of(game, uid).as_deref().and_then(back_of) {
        if let Some(&bu) = game.players[pidx].circles.get(back) {
            if game.cards.get(&bu).map(|c| !c.rest).unwrap_or(false) && game.has_boost(bu) {
                p += game.power_of(bu, true);
            }
        }
    }
    p
}

fn weakest_hittable_rg(game: &GameState, opp: usize, power: i64) -> Option<(u64, i64)> {
    game.units_in(opp, "frontRC")
        .into_iter()
        .map(|u| (u, game.power_of(u, false)))
        .filter(|&(_, p)| power >= p)
        .max_by_key(|&(_, p)| p)
}

/// Pick a circle for a call: empty circles first (front row for strong units,
/// back row for boosters), otherwise replace a clearly weaker rear-guard.
fn call_circle(game: &GameState, pidx: usize, o: &DecisionOption) -> Option<(String, i64)> {
    let uid = o.card_uid?;
    let c = game.cards.get(&uid)?;
    let pw = c.def.power;
    let booster = game.has_boost(uid) && pw <= 8000;
    let p = &game.players[pidx];
    let mut best: Option<(String, i64)> = None;
    for cn in &o.circles {
        let front = is_front_circle(cn);
        let score = match p.circles.get(cn) {
            None => {
                if front != booster { 60 } else { 52 }
            }
            Some(&old) => {
                let old_pw = game.power_of(old, true);
                if pw >= old_pw + 5000 { 40 } else { -20 }
            }
        };
        if best.as_ref().map(|b| score > b.1).unwrap_or(true) {
            best = Some((cn.clone(), score));
        }
    }
    best
}

fn guard_value(game: &GameState, o: &DecisionOption) -> Option<i64> {
    let uid = o.card_uid?;
    match o.kind.as_str() {
        "intercept" => Some(game.shield_of(uid)),
        "guard" | "gguard" => game.cards.get(&uid).map(|c| if c.def.sentinel { 0 } else { c.def.shield }),
        _ => None,
    }
}

fn decide_guard(game: &mut GameState, req: &DecisionRequest) -> DecisionAnswer {
    let n = req.options.len();
    let pass = ans(req, vec![n - 1], None);
    let Some(b) = game.battle.clone() else { return pass; };
    let Some(&t_uid) = b.targets.first() else { return pass; };
    let atk = game.power_of(b.attacker, false);
    let def = game.power_of(t_uid, false) + game.guard_shield_for(t_uid);
    if atk < def || b.cannot_be_hit(t_uid) || game.has_flag(t_uid, "no_hit") {
        return pass;
    }
    let me = req.player;
    let damage = game.players[me].damage.len();
    let target_is_vc = circle_of(game, t_uid).as_deref() == Some("VC");
    let attacker_is_vc = circle_of(game, b.attacker).as_deref() == Some("VC");

    // How badly do we want to stop this hit?
    let want = if target_is_vc {
        match damage {
            5.. => 1.0,
            4 => 0.85,
            3 => 0.55,
            2 => 0.3,
            _ => 0.1,
        }
    } else if game.players[me].hand.len() >= 5 {
        0.15 // occasionally protect a rear-guard when the hand is big
    } else {
        0.0
    };
    let already = game.guard_shield_for(t_uid) > 0;
    if !already && !game.rng.gen_bool(want) {
        return pass;
    }
    // A vanguard attack still has drive checks to come: leave room for a trigger.
    let margin = if attacker_is_vc && target_is_vc && damage >= 3 { 10000 } else { 0 };
    let need = atk - def + 1 + margin;

    // Sentinel (perfect guard) when it really matters.
    if target_is_vc && damage >= 4 && need > 15000 {
        if let Some(i) = req.options.iter().position(|o| o.kind == "guard" && o.card_uid.and_then(|u| game.cards.get(&u)).map(|c| c.def.sentinel).unwrap_or(false)) {
            return ans(req, vec![i], Some("GC".into()));
        }
    }
    let mut cands: Vec<(usize, i64)> = req
        .options
        .iter()
        .enumerate()
        .filter_map(|(i, o)| guard_value(game, o).filter(|&v| v > 0).map(|v| (i, v)))
        .collect();
    if cands.is_empty() {
        // G guardians / blitz orders: use them only to survive
        if target_is_vc && damage >= 5 {
            if let Some(i) = req.options.iter().position(|o| o.kind == "gguard" || o.kind == "blitz") {
                return ans(req, vec![i], Some("GC".into()));
            }
        }
        return pass;
    }
    let total: i64 = cands.iter().map(|c| c.1).sum();
    if total < need && !(target_is_vc && damage >= 5) {
        return pass; // can't stop it anyway: keep the hand
    }
    cands.sort_by_key(|c| c.1);
    // smallest single card that covers the gap, else the biggest card (and guard again)
    let pick = cands.iter().find(|c| c.1 >= need).or(cands.last()).unwrap();
    ans(req, vec![pick.0], Some("GC".into()))
}

pub fn decide(game: &mut GameState, req: &DecisionRequest) -> DecisionAnswer {
    let n = req.options.len();
    if n == 0 {
        return ans(req, vec![], None);
    }
    let me = req.player;
    let opp = 1 - me;

    match req.kind {
        DecisionKind::YesNo => {
            let by_hand = req.prompt.starts_with("Use ") && req.source_uid.and_then(|u| game.cards.get(&u)).is_some_and(|c| {
                c.def.abilities.iter().any(|a| a.manual_note.is_some() && req.prompt.ends_with(&a.text))
            });
            // giving up the only rear-guard, itself, is worth it only to call others
            let alone = req.prompt.starts_with("Use ") && req.prompt.contains("retire 1 rear-guard(s)") && !req.prompt.to_lowercase().contains("call")
                && req.source_uid.is_some_and(|u| game.units_in(me, "RC") == [u]);
            ans(req, vec![usize::from(by_hand || alone)], None)
        }
        DecisionKind::Action => {
            if req.phase == "guard" {
                return decide_guard(game, req);
            }
            let opp_vc_pw = game.vanguard(opp).map(|u| game.power_of(u, false)).unwrap_or(0);
            let hand_n = game.players[me].hand.len();
            let mut best = i64::MIN;
            let mut bi = n - 1;
            let mut best_circle = None;
            for (i, o) in req.options.iter().enumerate() {
                let jitter = game.rng.gen_range(0..10) as i64;
                let card = o.card_uid.and_then(|u| game.cards.get(&u));
                let mut circle = None;
                let s = match o.kind.as_str() {
                    "rideDeck" => 200,
                    "ride" | "stride" => 150 + card.map(|c| c.def.grade as i64).unwrap_or(0),
                    "call" => {
                        let shield = card.map(|c| c.def.shield).unwrap_or(0);
                        match call_circle(game, me, o) {
                            Some((cn, sc)) if sc > 0 => {
                                circle = Some(cn);
                                // hold back a guard or two when the hand is small
                                if hand_n <= 3 && shield >= 10000 && game.rng.gen_bool(0.6) {
                                    -5
                                } else {
                                    sc + card.map(|c| c.def.power / 2000).unwrap_or(0) + jitter
                                }
                            }
                            _ => -20,
                        }
                    }
                    // finishing an effect by hand is not something the bot can do
                    "act" if card.and_then(|c| c.def.abilities.get(o.ai_idx.unwrap_or(0))).is_some_and(|a| a.manual_note.is_some()) => -10,
                    "act" if o.card_uid.is_some_and(|u| game.act_uses.get(&(u, o.ai_idx.unwrap_or(0))).is_some_and(|n| *n >= 4)) => -10,
                    // its own unit is too much to pay, unless another one takes its place
                    "act" if card.is_some_and(|c| c.def.abilities.get(o.ai_idx.unwrap_or(0)).is_some_and(|a| a.cost.as_ref().is_some_and(|k| k.may_retire_self() && k.retire > 0 && game.units_in(me, "RC").iter().filter(|&&u| u != c.uid).count() < k.retire) && !a.text.to_lowercase().contains("call "))) => -10,
                    "act" => 55 + jitter,
                    "order" => 45 + jitter,
                    "dress" => 58 + jitter,
                    "attack" => {
                        let Some(u) = o.card_uid else { continue };
                        let ap = attack_power(game, me, u);
                        if circle_of(game, u).as_deref() == Some("VC") {
                            60 + jitter // drive checks are always worth it
                        } else if ap >= opp_vc_pw {
                            68 + jitter
                        } else if weakest_hittable_rg(game, opp, ap).is_some() {
                            50 + jitter
                        } else {
                            -5 // cannot hit anything
                        }
                    }
                    "move" => -10,
                    "skip" | "end" => 0,
                    _ => 1,
                };
                if s > best {
                    best = s;
                    bi = i;
                    best_circle = circle;
                }
            }
            ans(req, vec![bi], best_circle)
        }
        DecisionKind::Select => {
            if req.prompt.contains("Mulligan") {
                // send back extra grade 3s if we have no grade 1/2 to work with
                let hand: Vec<(usize, i32)> = req
                    .options
                    .iter()
                    .enumerate()
                    .filter_map(|(i, o)| o.card_uid.and_then(|u| game.cards.get(&u)).map(|c| (i, c.def.grade as i32)))
                    .collect();
                let g3: Vec<usize> = hand.iter().filter(|h| h.1 >= 3).map(|h| h.0).collect();
                let picks = if g3.len() >= 2 { g3[1..].to_vec() } else { vec![] };
                return ans(req, picks.into_iter().take(req.max).collect(), None);
            }
            // the usual first vanguards come before the triggers
            if req.prompt.contains("first vanguard") { return ans(req, vec![0], None); }
            let k = if req.min == 0 && req.max > 0 { req.max } else { req.min };
            if k == 0 {
                return ans(req, vec![], None);
            }

            // attack target
            if req.prompt.starts_with("Choose the unit to attack") {
                if let Some(att) = game.pending_attacker {
                    let ap = attack_power(game, me, att);
                    let mut best = None;
                    let mut best_s = i64::MIN;
                    for (i, o) in req.options.iter().enumerate() {
                        let Some(u) = o.card_uid else { continue };
                        let p = game.power_of(u, false);
                        let is_vc = circle_of(game, u).as_deref() == Some("VC");
                        let s = if ap >= p {
                            if is_vc { 100 } else { 60 + p / 1000 }
                        } else if is_vc {
                            30
                        } else {
                            0
                        } + game.rng.gen_range(0..15) as i64;
                        if s > best_s {
                            best_s = s;
                            best = Some(i);
                        }
                    }
                    if let Some(i) = best {
                        return ans(req, vec![i], None);
                    }
                }
            }

            // circle choices: prefer empty circles
            if req.options.iter().all(|o| o.circle.is_some()) {
                let empty: Vec<usize> = (0..n)
                    .filter(|&i| !game.players[me].circles.contains_key(req.options[i].circle.as_deref().unwrap_or("")))
                    .collect();
                let pool = if empty.is_empty() { (0..n).collect::<Vec<_>>() } else { empty };
                let i = pool[game.rng.gen_range(0..pool.len())];
                return ans(req, vec![i], req.options[i].circle.clone());
            }

            // card choices: rank the cards
            let lower = req.prompt.to_lowercase();
            let mut ranked: Vec<(usize, i64)> = (0..n)
                .map(|i| {
                    let o = &req.options[i];
                    let c = o.card_uid.and_then(|u| game.cards.get(&u));
                    let s = match c {
                        None => game.rng.gen_range(0..10),
                        Some(c) => {
                            let mine = c.owner == me;
                            let on_field = c.circle.is_some();
                            let pw = o.card_uid.map(|u| game.power_of(u, false)).unwrap_or(c.def.power);
                            if !mine && c.circle.as_deref() == Some("GC") {
                                // the guardian that keeps the attack from hitting, else the biggest shield
                                let keeps = game.battle.as_ref().is_some_and(|b| b.no_hit.iter().any(|x| x.1 == c.uid));
                                c.def.shield / 1000 + if keeps { 100 } else { 0 }
                            } else if !mine {
                                pw / 1000 // hit the opponent's strongest unit
                            } else if lower.contains("discard") || lower.contains("cost") || lower.contains("retire") || lower.contains("bottom") || lower.contains("soul") {
                                // give up the least useful card: low shield, high grade
                                // and never the unit that asks for it, if there is another
                                -(c.def.shield / 1000) + c.def.grade as i64 - if on_field { 5 } else { 0 } - if game.paying == Some(c.uid) { 60 } else { 0 }
                            } else if on_field {
                                let front = c.circle.as_deref().is_some_and(is_front_circle);
                                pw / 1000 + if front && !c.rest { 20 } else { 0 }
                            } else {
                                c.def.grade as i64 * 3 + c.def.shield / 5000
                            }
                        }
                    };
                    (i, s + game.rng.gen_range(0..3))
                })
                .collect();
            ranked.sort_by_key(|r| -r.1);
            let indices: Vec<usize> = ranked.into_iter().take(k.min(n)).map(|r| r.0).collect();
            ans(req, indices, None)
        }
    }
}
