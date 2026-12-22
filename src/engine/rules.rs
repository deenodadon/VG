use crate::cards::{AbilityKind, Cost, OrderSubtype};
use crate::engine::ctx::AbilityCtx;
use crate::engine::protocol::{AbilityStatusSnap, CardAbilitySummary, EffectStatus, RuleCheckSnap};
use crate::engine::state::{EventData, GameState};

/// Check a single Cost against Comprehensive Rules Section 7 & 11.7.
/// Correctly excludes `card_uid` from discard count when the source card itself is in hand (Rule 11.8.2.2),
/// excludes `card_uid` from other rear-guards when retiring, and checks face-up damage for CB (Rule 4.11.3 / 7.24).
pub fn evaluate_cost(game: &GameState, pidx: usize, card_uid: u64, cost: &Cost) -> Vec<RuleCheckSnap> {
    let p = &game.players[pidx];
    let mut checks = Vec::new();
    let in_hand = game.cards.get(&card_uid).map(|c| c.zone == "hand").unwrap_or(false);

    if cost.cb > 0 {
        let face_up = p
            .damage
            .iter()
            .filter(|&&u| game.cards.get(&u).map(|c| c.face_up).unwrap_or(false))
            .count();
        checks.push(RuleCheckSnap {
            passed: face_up >= cost.cb,
            detail: format!("Counter-Blast {} ({} face-up dmg)", cost.cb, face_up),
        });
    }
    if cost.sb > 0 {
        let soul = p.soul.len();
        checks.push(RuleCheckSnap {
            passed: soul >= cost.sb,
            detail: format!("Soul-Blast {} ({} in soul)", cost.sb, soul),
        });
    }
    if cost.eb > 0 {
        let en = p.energy;
        checks.push(RuleCheckSnap {
            passed: en >= cost.eb,
            detail: format!("Energy-Blast {} ({} energy)", cost.eb, en),
        });
    }
    if cost.discard > 0 {
        let available = if in_hand {
            p.hand.len().saturating_sub(1)
        } else {
            p.hand.len()
        };
        checks.push(RuleCheckSnap {
            passed: available >= cost.discard,
            detail: format!("Discard {} ({} available in hand)", cost.discard, available),
        });
    }
    if cost.retire > 0 {
        let other_rgs = game
            .units_in(pidx, "RC")
            .into_iter()
            .filter(|&u| u != card_uid)
            .count();
        checks.push(RuleCheckSnap {
            passed: other_rgs >= cost.retire,
            detail: format!("Retire {} other RG ({} available)", cost.retire, other_rgs),
        });
    }
    if cost.rest {
        let ok = game
            .cards
            .get(&card_uid)
            .map(|c| c.zone == "field" && !c.rest && !c.locked)
            .unwrap_or(false);
        checks.push(RuleCheckSnap {
            passed: ok,
            detail: if ok {
                "Rest this unit (standing)".into()
            } else {
                "Rest this unit (already rested / not on field)".into()
            },
        });
    }
    if cost.soul_self || cost.retire_self {
        let ok = game
            .cards
            .get(&card_uid)
            .map(|c| c.zone == "field" && !c.locked)
            .unwrap_or(false);
        checks.push(RuleCheckSnap {
            passed: ok,
            detail: if cost.soul_self {
                "Put this unit into soul (on field)".into()
            } else {
                "Retire this unit (on field)".into()
            },
        });
    }
    checks
}

/// Evaluate a single ability (`[ACT]`, `[AUTO]`, or `[CONT]`) against Comprehensive Rules v4.45.
pub fn evaluate_ability(game: &GameState, uid: u64, ab_idx: usize) -> Option<AbilityStatusSnap> {
    let c = game.cards.get(&uid)?;
    let ab = c.def.abilities.get(ab_idx)?;
    let pidx = c.owner;
    let p = &game.players[pidx];
    let mut checks = Vec::new();
    let mut blocked = false;

    // 1. Card state checks (Locked Rule 7.30.1.2, Deleted Rule 7.32.2)
    if c.locked {
        checks.push(RuleCheckSnap {
            passed: false,
            detail: "Card is Locked — all abilities inactive (Rule 7.30.1.2)".into(),
        });
        blocked = true;
    }
    if c.deleted && c.zone == "field" && c.circle.as_deref() == Some("VC") {
        checks.push(RuleCheckSnap {
            passed: false,
            detail: "Unit is Deleted — printed text lost (Rule 7.32.2)".into(),
        });
        blocked = true;
    }

    // 2. Zone check (Rule 11.4.4)
    let cur_zone = game.zone_tag(uid);
    let zone_ok = game.ability_zone_ok(uid, ab);
    let req_zones = if ab.zones.is_empty() {
        "VC/RC".to_string()
    } else {
        ab.zones.join("/")
    };
    checks.push(RuleCheckSnap {
        passed: zone_ok,
        detail: if zone_ok {
            format!("Zone: {} (matches {})", cur_zone, req_zones)
        } else {
            format!("Zone: in {}, requires {}", cur_zone, req_zones)
        },
    });
    if !zone_ok {
        blocked = true;
    }

    // 3. Usage restriction checks (Rule 12.3)
    if ab.once {
        let used = c.used.contains(&ab_idx);
        checks.push(RuleCheckSnap {
            passed: !used,
            detail: if used {
                "Already used this turn [1/Turn] (Rule 12.3.2.1)".into()
            } else {
                "[1/Turn] available".into()
            },
        });
        if used {
            blocked = true;
        }
    }
    if ab.once_per_game {
        let used = c.used_game.contains(&ab_idx);
        checks.push(RuleCheckSnap {
            passed: !used,
            detail: if used {
                "Already used this game [1/Game] (Rule 12.3.2.2)".into()
            } else {
                "[1/Game] available".into()
            },
        });
        if used {
            blocked = true;
        }
    }
    if ab.divine_skill {
        checks.push(RuleCheckSnap {
            passed: !p.divine_skill_used,
            detail: if p.divine_skill_used {
                "Divine Skill already used this game (Rule 12.3.3.2)".into()
            } else {
                "Divine Skill available".into()
            },
        });
        if p.divine_skill_used {
            blocked = true;
        }
    }
    if ab.unique_skill {
        checks.push(RuleCheckSnap {
            passed: !p.unique_skill_used,
            detail: if p.unique_skill_used {
                "Unique Skill already used this game (Rule 12.3.4.2)".into()
            } else {
                "Unique Skill available".into()
            },
        });
        if p.unique_skill_used {
            blocked = true;
        }
    }

    // 4. Phase / Timing check (Rule 9.9.2.3 & 10.5.1.2)
    let is_standby = game.pending.iter().any(|pe| pe.card_uid == uid && pe.ab_idx == ab_idx);
    match ab.kind {
        AbilityKind::Act => {
            let phase_ok = if ab.timing == "guard" {
                game.phase == "guard" && game.turn_player != pidx
            } else {
                game.phase == "main" && game.turn_player == pidx
            };
            checks.push(RuleCheckSnap {
                passed: phase_ok,
                detail: if phase_ok {
                    format!("Timing: {} phase", game.phase)
                } else if ab.timing == "guard" {
                    format!("Timing: needs opponent's Guard Step (now {})", game.phase)
                } else {
                    format!(
                        "Timing: needs your Main Phase (now {} — {})",
                        game.phase,
                        if game.turn_player == pidx { "your turn" } else { "opponent's turn" }
                    )
                },
            });
            if !phase_ok {
                blocked = true;
            }
        }
        AbilityKind::Auto => {
            let trig_name = ab.on.as_deref().unwrap_or("event");
            checks.push(RuleCheckSnap {
                passed: is_standby,
                detail: if is_standby {
                    format!("Trigger '{}' met — ON STANDBY (Rule 11.9)", trig_name)
                } else {
                    format!("Waiting for trigger '{}'", trig_name)
                },
            });
            if !is_standby {
                blocked = true;
            }
        }
        AbilityKind::Cont => {}
    }

    // 5. Game Condition check (LB, GB, Brave, Oracle, Ritual, VG grade, etc.)
    if let Some(ref cond) = ab.condition {
        let ctx = AbilityCtx::readonly(game, uid, EventData::default());
        let ok = cond(&ctx);
        let desc = ab.condition_label.as_deref().unwrap_or("Condition");
        checks.push(RuleCheckSnap {
            passed: ok,
            detail: if ok {
                format!("Condition met: {}", desc)
            } else {
                format!("Condition NOT met: {}", desc)
            },
        });
        if !ok {
            blocked = true;
        }
    }

    // 6. Cost payability check (Rules Section 7 & 11.7)
    if let Some(ref cost) = ab.cost {
        let cost_checks = evaluate_cost(game, pidx, uid, cost);
        for cc in cost_checks {
            if !cc.passed {
                blocked = true;
            }
            checks.push(cc);
        }
    }

    // 7. Unparsed condition warning — prevents false-positive "EFFECT READY" glow!
    let has_unparsed = ab.unparsed_condition.is_some();
    if let Some(ref uc) = ab.unparsed_condition {
        checks.push(RuleCheckSnap {
            passed: false,
            detail: format!("Manual check needed: \"{}\"", uc),
        });
    }

    let status = match ab.kind {
        AbilityKind::Cont => {
            if blocked {
                EffectStatus::Blocked
            } else if has_unparsed {
                EffectStatus::Unverified
            } else {
                EffectStatus::Active
            }
        }
        AbilityKind::Auto => {
            if is_standby && !blocked {
                if has_unparsed {
                    EffectStatus::Unverified
                } else {
                    EffectStatus::Standby
                }
            } else {
                EffectStatus::Blocked
            }
        }
        AbilityKind::Act => {
            if blocked {
                EffectStatus::Blocked
            } else if has_unparsed {
                EffectStatus::Unverified
            } else {
                EffectStatus::Ready
            }
        }
    };

    Some(AbilityStatusSnap {
        ab_idx,
        kind: ab.kind.tag().to_string(),
        status,
        text: ab.text.clone(),
        checks,
    })
}

/// Evaluate playability of an Order card in hand (Rules 9.9.2.2.4, 10.5.1.2.5, 11.8.2.4).
pub fn evaluate_order(game: &GameState, uid: u64) -> Option<AbilityStatusSnap> {
    let c = game.cards.get(&uid)?;
    if !c.def.is_order() {
        return None;
    }
    let pidx = c.owner;
    let p = &game.players[pidx];
    let mut checks = Vec::new();
    let mut blocked = false;
    let is_blitz = c.def.subtype == Some(OrderSubtype::Blitz);

    // Zone must be hand
    let in_hand = c.zone == "hand";
    checks.push(RuleCheckSnap {
        passed: in_hand,
        detail: if in_hand { "In hand".into() } else { format!("Not in hand (in {})", c.zone) },
    });
    if !in_hand { blocked = true; }

    // Order limit (Rule 11.8.2.1.1)
    let lim_ok = p.orders_played < p.order_limit;
    checks.push(RuleCheckSnap {
        passed: lim_ok,
        detail: format!("Order limit: {}/{} played this turn", p.orders_played, p.order_limit),
    });
    if !lim_ok { blocked = true; }

    // Phase check
    let phase_ok = if is_blitz {
        game.phase == "guard" && game.turn_player != pidx
    } else {
        game.phase == "main" && game.turn_player == pidx
    };
    checks.push(RuleCheckSnap {
        passed: phase_ok,
        detail: if is_blitz {
            "Blitz Order: opponent's Guard Step".into()
        } else {
            "Order: your Main Phase".into()
        },
    });
    if !phase_ok { blocked = true; }

    // Grade check (Rule 9.9.2.2.4)
    let vg_g = game.vanguard(pidx).map(|u| game.grade_of(u)).unwrap_or(-1);
    let g_ok = c.def.grade <= vg_g;
    checks.push(RuleCheckSnap {
        passed: g_ok,
        detail: format!("Order G{} vs Vanguard G{}", c.def.grade, vg_g),
    });
    if !g_ok { blocked = true; }

    let mut has_unparsed = false;
    if let Some(ref ord) = c.def.order {
        if let Some(ref cond) = ord.condition {
            let ctx = AbilityCtx::readonly(game, uid, EventData::default());
            let ok = cond(&ctx);
            checks.push(RuleCheckSnap {
                passed: ok,
                detail: ord.condition_label.clone().unwrap_or_else(|| "Order condition".into()),
            });
            if !ok { blocked = true; }
        }
        if let Some(ref cost) = ord.cost {
            for cc in evaluate_cost(game, pidx, uid, cost) {
                if !cc.passed { blocked = true; }
                checks.push(cc);
            }
        }
        if let Some(ref uc) = ord.unparsed_condition {
            has_unparsed = true;
            checks.push(RuleCheckSnap {
                passed: false,
                detail: format!("Manual check needed: \"{}\"", uc),
            });
        }
    }

    let status = if blocked {
        EffectStatus::Blocked
    } else if has_unparsed {
        EffectStatus::Unverified
    } else {
        EffectStatus::Ready
    };

    Some(AbilityStatusSnap {
        ab_idx: 0,
        kind: if is_blitz { "BLITZ ORDER".into() } else { "ORDER".into() },
        status,
        text: c.def.order.as_ref().map(|o| o.text.clone()).unwrap_or_default(),
        checks,
    })
}

/// Build the full rule-verified ability status summary for a card.
pub fn summarize_card_abilities(game: &GameState, uid: u64) -> Option<CardAbilitySummary> {
    let c = game.cards.get(&uid)?;
    let mut abilities = Vec::new();
    if c.def.is_order() && c.zone == "hand" {
        if let Some(o) = evaluate_order(game, uid) {
            abilities.push(o);
        }
    }
    for ai in 0..c.def.abilities.len() {
        if let Some(s) = evaluate_ability(game, uid, ai) {
            abilities.push(s);
        }
    }
    if abilities.is_empty() {
        return None;
    }
    Some(CardAbilitySummary {
        uid,
        name: c.def.name.clone(),
        owner: c.owner,
        zone: game.zone_tag(uid),
        abilities,
    })
}

/// Return true if and only if an `[ACT]` ability on `uid` passes ALL verified rule conditions.
pub fn is_act_strictly_ready(game: &GameState, uid: u64, ai: usize) -> bool {
    evaluate_ability(game, uid, ai)
        .map(|s| s.status == EffectStatus::Ready)
        .unwrap_or(false)
}
