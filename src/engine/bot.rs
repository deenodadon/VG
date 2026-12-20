use crate::engine::protocol::{DecisionAnswer, DecisionKind, DecisionOption, DecisionRequest};
use crate::engine::state::GameState;
use rand::Rng;

fn option_score(opt: &DecisionOption, game: &GameState) -> i64 {
    match opt.kind.as_str() {
        "rideDeck" => 120,
        "ride" => {
            let g = opt.card_uid.and_then(|u| game.cards.get(&u)).map(|c| c.def.grade).unwrap_or(0);
            100 + g as i64
        }
        "stride" => 115,
        "call" => {
            let pw = opt.card_uid.and_then(|u| game.cards.get(&u)).map(|c| c.def.power).unwrap_or(0);
            55 + pw / 1000
        }
        "act" => 48,
        "order" => 42,
        "attack" => {
            let is_vc = opt
                .card_uid
                .and_then(|u| game.cards.get(&u))
                .and_then(|c| c.circle.as_deref())
                == Some("VC");
            if is_vc { 65 } else { 70 }
        }
        "move" => -5,
        "skip" => 0,
        _ => 1,
    }
}

pub fn decide(game: &mut GameState, req: &DecisionRequest) -> DecisionAnswer {
    let n = req.options.len();
    if n == 0 {
        return DecisionAnswer::Indices {
            seq: req.seq,
            indices: vec![],
            circle: None,
        };
    }

    match req.kind {
        DecisionKind::YesNo => DecisionAnswer::Indices {
            seq: req.seq,
            indices: vec![0],
            circle: None,
        },
        DecisionKind::Action => {
            if req.phase == "guard" {
                let p = &game.players[req.player];
                if let Some(ref b) = game.battle {
                    if let Some(&t_uid) = b.targets.first() {
                        let atk = game.power_of(b.attacker, false);
                        let def = game.power_of(t_uid, false) + game.guard_shield_for(t_uid);
                        let is_vc = game.cards.get(&t_uid).and_then(|c| c.circle.as_deref()) == Some("VC");
                        if atk >= def && is_vc && p.damage.len() >= 2 {
                            for (i, o) in req.options.iter().enumerate() {
                                if o.kind == "gguard" || o.kind == "guard" || o.kind == "intercept" {
                                    return DecisionAnswer::Indices {
                                        seq: req.seq,
                                        indices: vec![i],
                                        circle: Some("GC".into()),
                                    };
                                }
                            }
                        }
                    }
                }
                return DecisionAnswer::Indices {
                    seq: req.seq,
                    indices: vec![n - 1],
                    circle: None,
                };
            }

            let mut best = i64::MIN;
            let mut bi = n - 1;
            for (i, o) in req.options.iter().enumerate() {
                let mut s = option_score(o, game);
                if o.kind == "call" && req.phase == "main" {
                    let has_empty = o
                        .circles
                        .iter()
                        .any(|c| !game.players[req.player].circles.contains_key(c));
                    if !has_empty {
                        s = -10;
                    }
                }
                if s > best {
                    best = s;
                    bi = i;
                }
            }
            let circle = if req.options[bi].kind == "call" {
                req.options[bi]
                    .circles
                    .iter()
                    .find(|c| !game.players[req.player].circles.contains_key(*c))
                    .cloned()
            } else {
                None
            };
            DecisionAnswer::Indices {
                seq: req.seq,
                indices: vec![bi],
                circle,
            }
        }
        DecisionKind::Select => {
            if req.prompt.contains("Mulligan") {
                return DecisionAnswer::Indices {
                    seq: req.seq,
                    indices: vec![],
                    circle: None,
                };
            }
            let k = if req.min == 0 && req.max > 0 {
                req.max
            } else {
                req.min
            };
            if k == 0 {
                return DecisionAnswer::Indices {
                    seq: req.seq,
                    indices: vec![],
                    circle: None,
                };
            }
            if k == 1 && n > 1 {
                let idx = game.rng.gen_range(0..n);
                return DecisionAnswer::Indices {
                    seq: req.seq,
                    indices: vec![idx],
                    circle: None,
                };
            }
            let indices: Vec<usize> = (0..k.min(n)).collect();
            DecisionAnswer::Indices {
                seq: req.seq,
                indices,
                circle: None,
            }
        }
    }
}
