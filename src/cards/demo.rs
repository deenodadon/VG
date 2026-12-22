use crate::cards::types::*;
use crate::engine::ctx::AbilityCtx;
use std::sync::Arc;

pub fn perfect_guard_ability() -> AbilityDef {
    AbilityDef {
        kind: AbilityKind::Auto,
        on: Some("placed".into()),
        zones: vec!["GC".into()],
        timing: "main".into(),
        once: false,
        once_per_game: false,
        divine_skill: false,
        unique_skill: false,
        any: false,
        optional: true,
        cost: Some(Cost {
            discard: 1,
            ..Default::default()
        }),
        text: "When placed, COST [discard a card from your hand], choose one of your units, and it cannot be hit until end of that battle.".into(),
        condition_label: None,
        unparsed_condition: None,
        manual_note: None,
        filter: Some(Arc::new(|ctx| ctx.ev_by.as_deref() == Some("guard"))),
        condition: None,
        cont_self: None,
        cont_aura: None,
        effect: Some(AbilityEffect::Scripted(Arc::new(|ctx: &mut AbilityCtx| {
            let targets = ctx.battle_targets();
            let list = if targets.is_empty() {
                ctx.units(ctx.me_idx, "field")
            } else {
                targets
            };
            if let Some(u) = ctx.choose_one(&list, "Choose a unit that cannot be hit") {
                ctx.cannot_be_hit(u);
            }
        }))),
    }
}

pub fn starter_draw_ability() -> AbilityDef {
    AbilityDef {
        kind: AbilityKind::Auto,
        on: Some("rode_upon".into()),
        zones: vec!["soul".into()],
        timing: "main".into(),
        once: false,
        once_per_game: false,
        divine_skill: false,
        unique_skill: false,
        any: false,
        optional: false,
        cost: None,
        text: "When this unit is rode upon, if you went second, draw a card.".into(),
        condition_label: Some("Went second".into()),
        unparsed_condition: None,
        manual_note: None,
        filter: None,
        condition: Some(Arc::new(|ctx| ctx.went_second())),
        cont_self: None,
        cont_aura: None,
        effect: Some(AbilityEffect::Scripted(Arc::new(|ctx: &mut AbilityCtx| {
            ctx.draw(1);
        }))),
    }
}

pub fn ride_call_ability() -> AbilityDef {
    AbilityDef {
        kind: AbilityKind::Auto,
        on: Some("rode_upon".into()),
        zones: vec!["soul".into()],
        timing: "main".into(),
        once: false,
        once_per_game: false,
        divine_skill: false,
        unique_skill: false,
        any: false,
        optional: true,
        cost: None,
        text: "When this unit is rode upon, you may call this card to a rear-guard circle.".into(),
        condition_label: None,
        unparsed_condition: None,
        manual_note: None,
        filter: None,
        condition: None,
        cont_self: None,
        cont_aura: None,
        effect: Some(AbilityEffect::Scripted(Arc::new(|ctx: &mut AbilityCtx| {
            let uid = ctx.card_uid;
            if ctx.zone_of(uid).as_deref() == Some("soul") {
                ctx.superior_call(uid, false);
            }
        }))),
    }
}

pub fn forerunner_ability() -> AbilityDef {
    AbilityDef {
        kind: AbilityKind::Auto,
        on: Some("rode_upon".into()),
        zones: vec!["soul".into()],
        timing: "main".into(),
        once: false,
        once_per_game: false,
        divine_skill: false,
        unique_skill: false,
        any: false,
        optional: true,
        cost: None,
        text: "Forerunner (When a unit of the same clan rides this unit, you may call this unit to a rear-guard circle).".into(),
        condition_label: None,
        unparsed_condition: None,
        manual_note: None,
        filter: Some(Arc::new(|ctx| ctx.ev_by_same_clan())),
        condition: None,
        cont_self: None,
        cont_aura: None,
        effect: Some(AbilityEffect::Scripted(Arc::new(|ctx: &mut AbilityCtx| {
            let uid = ctx.card_uid;
            if ctx.zone_of(uid).as_deref() == Some("soul") {
                ctx.superior_call(uid, false);
            }
        }))),
    }
}

fn base(id: &str, name: &str, grade: i32, power: i64) -> CardDef {
    let shield = if grade >= 3 {
        0
    } else if grade == 2 {
        5000
    } else {
        10000
    };
    CardDef {
        id: id.into(),
        name: name.into(),
        card_type: CardType::Unit,
        subtype: None,
        pseudo: None,
        grade,
        power,
        shield,
        critical: 1,
        skill: None,
        trigger: None,
        trigger_power: 10000,
        gift: None,
        persona: false,
        sentinel: false,
        gguardian: false,
        gguard_cost: None,
        stride_cost: 3,
        nation: String::new(),
        clan: String::new(),
        race: String::new(),
        text: String::new(),
        image: format!("{}.png", id),
        abilities: Vec::new(),
        order: None,
        over_effect: None,
        text_report: Some(TextReport {
            full: 1,
            ..Default::default()
        }),
        imported: false,
    }
}

fn trig(id: &str, name: &str, t: TriggerType, shield: i64, trig_pw: i64, nation: &str, clan: &str) -> CardDef {
    let mut d = base(id, name, 0, 5000);
    d.trigger = Some(t);
    d.trigger_power = trig_pw;
    d.shield = shield;
    d.skill = Some(SkillIcon::Boost);
    d.nation = nation.into();
    d.clan = clan.into();
    d
}

pub fn all_demo_cards() -> Vec<CardDef> {
    let mut v = Vec::new();

    // ---------------- CORE PSEUDO-CARDS ----------------
    let mut protect = base("PROTECT", "Imaginary Gift: Protect", 0, 0);
    protect.shield = 0;
    protect.pseudo = Some("protect".into());
    protect.sentinel = true;
    protect.image = "PROTECT.png".into();
    protect.abilities = vec![perfect_guard_ability()];
    protect.build_text();
    v.push(protect);

    let mut egen = base("ENERGY_GENERATOR", "Energy Generator", 0, 0);
    egen.card_type = CardType::Crest;
    egen.shield = 0;
    egen.image = String::new();
    egen.abilities = vec![
        AbilityDef {
            kind: AbilityKind::Auto,
            on: Some("ride_phase".into()),
            zones: vec!["crest".into()],
            timing: "main".into(),
            once: false,
            once_per_game: false,
            divine_skill: false,
            unique_skill: false,
            any: true,
            optional: false,
            cost: None,
            text: "At the beginning of your ride phase, Energy-Charge 3 (max 10).".into(),
            condition_label: None,
        unparsed_condition: None,
        manual_note: None,
            filter: Some(Arc::new(|ctx| ctx.ev_player == Some(ctx.me_idx))),
            condition: None,
            cont_self: None,
            cont_aura: None,
            effect: Some(AbilityEffect::Scripted(Arc::new(|ctx| ctx.energy_charge(3)))),
        },
        AbilityDef {
            kind: AbilityKind::Auto,
            on: Some("game_start".into()),
            zones: vec!["crest".into()],
            timing: "main".into(),
            once: false,
            once_per_game: false,
            divine_skill: false,
            unique_skill: false,
            any: true,
            optional: false,
            cost: None,
            text: "At the start of the game, if you went second, Energy-Charge 3.".into(),
            condition_label: Some("Went second".into()),
        unparsed_condition: None,
        manual_note: None,
            filter: None,
            condition: Some(Arc::new(|ctx| ctx.went_second())),
            cont_self: None,
            cont_aura: None,
            effect: Some(AbilityEffect::Scripted(Arc::new(|ctx| ctx.energy_charge(3)))),
        },
        AbilityDef {
            kind: AbilityKind::Act,
            on: None,
            zones: vec!["crest".into()],
            timing: "main".into(),
            once: true,
            once_per_game: false,
            divine_skill: false,
            unique_skill: false,
            any: false,
            optional: false,
            cost: Some(Cost { eb: 7, ..Default::default() }),
            text: "COST [Energy-Blast 7] Draw a card.".into(),
            condition_label: None,
        unparsed_condition: None,
        manual_note: None,
            filter: None,
            condition: None,
            cont_self: None,
            cont_aura: None,
            effect: Some(AbilityEffect::Scripted(Arc::new(|ctx| ctx.draw(1)))),
        },
    ];
    egen.build_text();
    v.push(egen);

    // ---------------- FLAME EMPIRE (Standard, Force) ----------------
    let mut fe1 = base("FE-001", "Ember Hatchling", 0, 6000);
    fe1.skill = Some(SkillIcon::Boost);
    fe1.nation = "Flame Empire".into();
    fe1.abilities = vec![starter_draw_ability()];
    fe1.build_text();
    v.push(fe1);

    let mut fe2 = base("FE-002", "Cinder Drake Scout", 1, 8000);
    fe2.skill = Some(SkillIcon::Boost);
    fe2.nation = "Flame Empire".into();
    fe2.abilities = vec![ride_call_ability()];
    fe2.build_text();
    v.push(fe2);

    let mut fe3 = base("FE-003", "Blazewing Lancer", 2, 10000);
    fe3.skill = Some(SkillIcon::Intercept);
    fe3.nation = "Flame Empire".into();
    fe3.abilities = vec![ride_call_ability()];
    fe3.build_text();
    v.push(fe3);

    let mut fe4 = base("FE-004", "Inferno Sovereign Dragon", 3, 13000);
    fe4.skill = Some(SkillIcon::Twin);
    fe4.persona = true;
    fe4.gift = Some(GiftType::Force);
    fe4.nation = "Flame Empire".into();
    fe4.abilities = vec![
        AbilityDef {
            kind: AbilityKind::Auto,
            on: Some("attack".into()),
            zones: vec!["VC".into()],
            timing: "main".into(),
            once: false,
            once_per_game: false,
            divine_skill: false,
            unique_skill: false,
            any: false,
            optional: true,
            cost: Some(Cost { cb: 1, ..Default::default() }),
            text: "When this unit attacks, COST [Counter-Blast 1], retire up to one of your opponent's rear-guards, and this unit gets Power +10000 until end of that battle.".into(),
            condition_label: None,
        unparsed_condition: None,
        manual_note: None,
            filter: None,
            condition: None,
            cont_self: None,
            cont_aura: None,
            effect: Some(AbilityEffect::Scripted(Arc::new(|ctx| {
                let picked = ctx.choose_opp_units("RC", 0, 1, "Retire up to 1 opponent rear-guard", |_, _| true);
                for u in picked { ctx.retire_unit(u); }
                let uid = ctx.card_uid;
                ctx.add_mods(&[uid], &StatMods { power: 10000, ..Default::default() }, Duration::Battle);
            }))),
        },
        AbilityDef {
            kind: AbilityKind::Auto,
            on: Some("battle_end".into()),
            zones: vec!["VC".into()],
            timing: "main".into(),
            once: true,
            once_per_game: false,
            divine_skill: false,
            unique_skill: false,
            any: false,
            optional: true,
            cost: Some(Cost { discard: 2, eb: 3, ..Default::default() }),
            text: "At the end of the battle this unit attacked, COST [discard 2 cards, Energy-Blast 3], Stand this unit, and it gets drive -1 until end of turn.".into(),
            condition_label: None,
        unparsed_condition: None,
        manual_note: None,
            filter: None,
            condition: None,
            cont_self: None,
            cont_aura: None,
            effect: Some(AbilityEffect::Scripted(Arc::new(|ctx| {
                let uid = ctx.card_uid;
                ctx.stand_unit(uid);
                ctx.add_mods(&[uid], &StatMods { drive: -1, ..Default::default() }, Duration::Turn);
                ctx.log("  Inferno Sovereign Dragon stands!".into());
            }))),
        },
    ];
    fe4.build_text();
    v.push(fe4);

    let mut fe5 = base("FE-005", "Ashblade Warrior", 2, 10000);
    fe5.skill = Some(SkillIcon::Intercept);
    fe5.nation = "Flame Empire".into();
    fe5.abilities = vec![AbilityDef {
        kind: AbilityKind::Auto,
        on: Some("attack".into()),
        zones: vec!["RC".into()],
        timing: "main".into(),
        once: false,
        once_per_game: false,
        divine_skill: false,
        unique_skill: false,
        any: false,
        optional: false,
        cost: None,
        text: "When this unit attacks, if your vanguard is grade 3 or greater, this unit gets Power +5000 until end of that battle.".into(),
        condition_label: Some("Your VG is G3+".into()),
        unparsed_condition: None,
        manual_note: None,
        filter: None,
        condition: Some(Arc::new(|ctx| ctx.vg_grade(ctx.me_idx) >= 3)),
        cont_self: None,
        cont_aura: None,
        effect: Some(AbilityEffect::Scripted(Arc::new(|ctx| {
            let uid = ctx.card_uid;
            ctx.add_mods(&[uid], &StatMods { power: 5000, ..Default::default() }, Duration::Battle);
        }))),
    }];
    fe5.build_text();
    v.push(fe5);

    let mut fe6 = base("FE-006", "Pyre Knight", 2, 10000);
    fe6.skill = Some(SkillIcon::Intercept);
    fe6.nation = "Flame Empire".into();
    fe6.abilities = vec![AbilityDef {
        kind: AbilityKind::Act,
        on: None,
        zones: vec!["RC".into()],
        timing: "main".into(),
        once: true,
        once_per_game: false,
        divine_skill: false,
        unique_skill: false,
        any: false,
        optional: false,
        cost: Some(Cost { cb: 1, ..Default::default() }),
        text: "COST [Counter-Blast 1] Retire one of your opponent's grade 1 or less rear-guards.".into(),
        condition_label: Some("Opponent has G1 or less RG".into()),
        unparsed_condition: None,
        manual_note: None,
        filter: None,
        condition: Some(Arc::new(|ctx| ctx.has_opp_rg_grade_lte(1))),
        cont_self: None,
        cont_aura: None,
        effect: Some(AbilityEffect::Scripted(Arc::new(|ctx| {
            let picked = ctx.choose_opp_units("RC", 1, 1, "Retire 1 grade 1 or less opponent rear-guard", |g, u| g.grade_of(u) <= 1);
            for u in picked { ctx.retire_unit(u); }
        }))),
    }];
    fe6.build_text();
    v.push(fe6);

    let mut fe7 = base("FE-007", "Flare Scout", 1, 8000);
    fe7.skill = Some(SkillIcon::Boost);
    fe7.nation = "Flame Empire".into();
    fe7.abilities = vec![AbilityDef {
        kind: AbilityKind::Auto,
        on: Some("boost".into()),
        zones: vec!["RC".into()],
        timing: "main".into(),
        once: false,
        once_per_game: false,
        divine_skill: false,
        unique_skill: false,
        any: false,
        optional: true,
        cost: Some(Cost { sb: 1, ..Default::default() }),
        text: "When this unit boosts, COST [Soul-Blast 1], the boosted unit gets Power +5000 until end of that battle.".into(),
        condition_label: None,
        unparsed_condition: None,
        manual_note: None,
        filter: None,
        condition: None,
        cont_self: None,
        cont_aura: None,
        effect: Some(AbilityEffect::Scripted(Arc::new(|ctx| {
            if let Some(b) = ctx.boosted_uid() {
                ctx.add_mods(&[b], &StatMods { power: 5000, ..Default::default() }, Duration::Battle);
            }
        }))),
    }];
    fe7.build_text();
    v.push(fe7);

    let mut fe8 = base("FE-008", "Kindling Squire", 1, 8000);
    fe8.skill = Some(SkillIcon::Boost);
    fe8.nation = "Flame Empire".into();
    fe8.abilities = vec![AbilityDef {
        kind: AbilityKind::Act,
        on: None,
        zones: vec!["RC".into()],
        timing: "main".into(),
        once: false,
        once_per_game: false,
        divine_skill: false,
        unique_skill: false,
        any: false,
        optional: false,
        cost: Some(Cost { soul_self: true, ..Default::default() }),
        text: "COST [Put this unit into your soul] Your vanguard gets Power +5000 until end of turn.".into(),
        condition_label: None,
        unparsed_condition: None,
        manual_note: None,
        filter: None,
        condition: None,
        cont_self: None,
        cont_aura: None,
        effect: Some(AbilityEffect::Scripted(Arc::new(|ctx| {
            if let Some(vg) = ctx.vanguard_uid(ctx.me_idx) {
                ctx.add_mods(&[vg], &StatMods { power: 5000, ..Default::default() }, Duration::Turn);
            }
        }))),
    }];
    fe8.build_text();
    v.push(fe8);

    let mut fe9 = base("FE-009", "Blazing Guardian Wyvern", 1, 6000);
    fe9.shield = 0;
    fe9.skill = Some(SkillIcon::Boost);
    fe9.sentinel = true;
    fe9.nation = "Flame Empire".into();
    fe9.abilities = vec![perfect_guard_ability()];
    fe9.build_text();
    v.push(fe9);

    let mut fe10 = base("FE-010", "Searing Monarch", 3, 13000);
    fe10.skill = Some(SkillIcon::Twin);
    fe10.nation = "Flame Empire".into();
    fe10.abilities = vec![AbilityDef {
        kind: AbilityKind::Cont,
        on: None,
        zones: vec!["RC".into(), "VC".into()],
        timing: "main".into(),
        once: false,
        once_per_game: false,
        divine_skill: false,
        unique_skill: false,
        any: false,
        optional: false,
        cost: None,
        text: "During your turn, if you have 4 or more damage, this unit gets Power +10000.".into(),
        condition_label: Some("During your turn • LB4 (4+ dmg)".into()),
        unparsed_condition: None,
        manual_note: None,
        filter: None,
        condition: Some(Arc::new(|ctx| ctx.my_turn() && ctx.lb(4))),
        cont_self: Some(StatMods { power: 10000, ..Default::default() }),
        cont_aura: None,
        effect: None,
    }];
    fe10.build_text();
    v.push(fe10);

    v.push(trig("FE-011", "Flame Critical Imp", TriggerType::Crit, 15000, 10000, "Flame Empire", ""));
    v.push(trig("FE-012", "Spark Front Lizard", TriggerType::Front, 15000, 10000, "Flame Empire", ""));
    v.push(trig("FE-013", "Healing Ember Fairy", TriggerType::Heal, 20000, 10000, "Flame Empire", ""));
    v.push(trig("FE-014", "Ashen Draw Salamander", TriggerType::Draw, 5000, 10000, "Flame Empire", ""));
    let mut fe15 = trig("FE-015", "Primordial Flame, Ultimus", TriggerType::Over, 50000, 100_000_000, "Flame Empire", "");
    fe15.text = "Over trigger: if drive checked, choose one of your units, it gets critical +1 until end of turn.".into();
    fe15.over_effect = Some(AbilityEffect::Scripted(Arc::new(|ctx| {
        let list = ctx.units(ctx.me_idx, "field");
        if let Some(u) = ctx.choose_one(&list, "Over trigger: choose a unit to get critical +1") {
            ctx.add_mods(&[u], &StatMods { critical: 1, ..Default::default() }, Duration::Turn);
        }
    })));
    v.push(fe15);

    // ---------------- RADIANT SANCTUARY (Standard, Protect) ----------------
    let mut rs1 = base("RS-001", "Dawn Squire", 0, 6000);
    rs1.skill = Some(SkillIcon::Boost);
    rs1.nation = "Radiant Sanctuary".into();
    rs1.abilities = vec![starter_draw_ability()];
    rs1.build_text();
    v.push(rs1);

    let mut rs2 = base("RS-002", "Lightbearer Page", 1, 8000);
    rs2.skill = Some(SkillIcon::Boost);
    rs2.nation = "Radiant Sanctuary".into();
    rs2.abilities = vec![ride_call_ability()];
    rs2.build_text();
    v.push(rs2);

    let mut rs3 = base("RS-003", "Shining Shield Knight", 2, 10000);
    rs3.skill = Some(SkillIcon::Intercept);
    rs3.nation = "Radiant Sanctuary".into();
    rs3.abilities = vec![ride_call_ability()];
    rs3.build_text();
    v.push(rs3);

    let mut rs4 = base("RS-004", "Radiant Paladin King, Aurelion", 3, 13000);
    rs4.skill = Some(SkillIcon::Twin);
    rs4.persona = true;
    rs4.gift = Some(GiftType::Protect);
    rs4.nation = "Radiant Sanctuary".into();
    rs4.abilities = vec![
        AbilityDef {
            kind: AbilityKind::Auto,
            on: Some("attack".into()),
            zones: vec!["VC".into()],
            timing: "main".into(),
            once: false,
            once_per_game: false,
            divine_skill: false,
            unique_skill: false,
            any: false,
            optional: true,
            cost: Some(Cost { cb: 1, ..Default::default() }),
            text: "When this unit attacks, COST [Counter-Blast 1], look at the top 5 cards of your deck, call up to one grade 2 or less unit from among them to a rear-guard circle, and put the rest on the bottom of your deck. Then, your front row rear-guards get Power +5000 until end of turn.".into(),
            condition_label: None,
        unparsed_condition: None,
        manual_note: None,
            filter: None,
            condition: None,
            cont_self: None,
            cont_aura: None,
            effect: Some(AbilityEffect::Scripted(Arc::new(|ctx| {
                ctx.look_top(5, 1, true, Some(2));
                let front_rgs = ctx.units(ctx.me_idx, "frontRC");
                ctx.add_mods(&front_rgs, &StatMods { power: 5000, ..Default::default() }, Duration::Turn);
            }))),
        },
        AbilityDef {
            kind: AbilityKind::Act,
            on: None,
            zones: vec!["VC".into()],
            timing: "main".into(),
            once: true,
            once_per_game: false,
            divine_skill: false,
            unique_skill: false,
            any: false,
            optional: false,
            cost: Some(Cost { eb: 3, ..Default::default() }),
            text: "COST [Energy-Blast 3] Choose one of your rear-guards, it gets Power +10000 until end of turn.".into(),
            condition_label: Some("You have 1+ rear-guard".into()),
        unparsed_condition: None,
        manual_note: None,
            filter: None,
            condition: Some(Arc::new(|ctx| !ctx.units(ctx.me_idx, "RC").is_empty())),
            cont_self: None,
            cont_aura: None,
            effect: Some(AbilityEffect::Scripted(Arc::new(|ctx| {
                let list = ctx.units(ctx.me_idx, "RC");
                if let Some(u) = ctx.choose_one(&list, "Choose 1 rear-guard to get +10000 power") {
                    ctx.add_mods(&[u], &StatMods { power: 10000, ..Default::default() }, Duration::Turn);
                }
            }))),
        },
    ];
    rs4.build_text();
    v.push(rs4);

    let mut rs5 = base("RS-005", "Halo Lancer", 2, 10000);
    rs5.skill = Some(SkillIcon::Intercept);
    rs5.nation = "Radiant Sanctuary".into();
    rs5.abilities = vec![AbilityDef {
        kind: AbilityKind::Auto,
        on: Some("attack".into()),
        zones: vec!["RC".into()],
        timing: "main".into(),
        once: false,
        once_per_game: false,
        divine_skill: false,
        unique_skill: false,
        any: false,
        optional: false,
        cost: None,
        text: "When this unit attacks, if you have three or more rear-guards, this unit gets Power +5000 until end of that battle.".into(),
        condition_label: Some("You have 3+ rear-guards".into()),
        unparsed_condition: None,
        manual_note: None,
        filter: None,
        condition: Some(Arc::new(|ctx| ctx.units(ctx.me_idx, "RC").len() >= 3)),
        cont_self: None,
        cont_aura: None,
        effect: Some(AbilityEffect::Scripted(Arc::new(|ctx| {
            let uid = ctx.card_uid;
            ctx.add_mods(&[uid], &StatMods { power: 5000, ..Default::default() }, Duration::Battle);
        }))),
    }];
    rs5.build_text();
    v.push(rs5);

    let mut rs6 = base("RS-006", "Sanctuary Healer Priest", 1, 8000);
    rs6.skill = Some(SkillIcon::Boost);
    rs6.nation = "Radiant Sanctuary".into();
    rs6.abilities = vec![AbilityDef {
        kind: AbilityKind::Auto,
        on: Some("called".into()),
        zones: vec!["RC".into()],
        timing: "main".into(),
        once: false,
        once_per_game: false,
        divine_skill: false,
        unique_skill: false,
        any: false,
        optional: true,
        cost: Some(Cost { sb: 1, ..Default::default() }),
        text: "When this unit is placed on (RC) from hand, COST [Soul-Blast 1], draw a card.".into(),
        condition_label: None,
        unparsed_condition: None,
        manual_note: None,
        filter: Some(Arc::new(|ctx| ctx.ev_from.as_deref() == Some("hand"))),
        condition: None,
        cont_self: None,
        cont_aura: None,
        effect: Some(AbilityEffect::Scripted(Arc::new(|ctx| ctx.draw(1)))),
    }];
    rs6.build_text();
    v.push(rs6);

    let mut rs7 = base("RS-007", "Gallant Shieldbearer", 1, 8000);
    rs7.skill = Some(SkillIcon::Boost);
    rs7.nation = "Radiant Sanctuary".into();
    rs7.abilities = vec![AbilityDef {
        kind: AbilityKind::Auto,
        on: Some("attacked".into()),
        zones: vec!["RC".into()],
        timing: "main".into(),
        once: true,
        once_per_game: false,
        divine_skill: false,
        unique_skill: false,
        any: true,
        optional: true,
        cost: Some(Cost { rest: true, ..Default::default() }),
        text: "When your vanguard is attacked, COST [Rest this unit], your vanguard gets Power +10000 until end of that battle.".into(),
        condition_label: None,
        unparsed_condition: None,
        manual_note: None,
        filter: Some(Arc::new(|ctx| ctx.ev_target_is_my_vg())),
        condition: None,
        cont_self: None,
        cont_aura: None,
        effect: Some(AbilityEffect::Scripted(Arc::new(|ctx| {
            if let Some(vg) = ctx.vanguard_uid(ctx.me_idx) {
                ctx.add_mods(&[vg], &StatMods { power: 10000, ..Default::default() }, Duration::Battle);
            }
        }))),
    }];
    rs7.build_text();
    v.push(rs7);

    let mut rs8 = base("RS-008", "Barrier Angel", 1, 6000);
    rs8.shield = 0;
    rs8.skill = Some(SkillIcon::Boost);
    rs8.sentinel = true;
    rs8.nation = "Radiant Sanctuary".into();
    rs8.abilities = vec![perfect_guard_ability()];
    rs8.build_text();
    v.push(rs8);

    let mut rs9 = base("RS-009", "Lumina Templar", 3, 13000);
    rs9.skill = Some(SkillIcon::Twin);
    rs9.nation = "Radiant Sanctuary".into();
    rs9.abilities = vec![AbilityDef {
        kind: AbilityKind::Cont,
        on: None,
        zones: vec!["RC".into()],
        timing: "main".into(),
        once: false,
        once_per_game: false,
        divine_skill: false,
        unique_skill: false,
        any: false,
        optional: false,
        cost: None,
        text: "If your vanguard is \"Radiant Paladin King, Aurelion\", this unit gets Power +5000.".into(),
        condition_label: Some("VG is Radiant Paladin King, Aurelion".into()),
        unparsed_condition: None,
        manual_note: None,
        filter: None,
        condition: Some(Arc::new(|ctx| ctx.vg_id_is("RS-004"))),
        cont_self: Some(StatMods { power: 5000, ..Default::default() }),
        cont_aura: None,
        effect: None,
    }];
    rs9.build_text();
    v.push(rs9);

    let mut rs10 = base("RS-010", "Blessing of Dawn", 1, 0);
    rs10.card_type = CardType::Order;
    rs10.subtype = Some(OrderSubtype::Normal);
    rs10.shield = 0;
    rs10.nation = "Radiant Sanctuary".into();
    rs10.order = Some(OrderDef {
        cost: Some(Cost { cb: 1, ..Default::default() }),
        text: "[Normal Order] COST [Counter-Blast 1] Draw two cards.".into(),
        condition_label: None,
        unparsed_condition: None,
        condition: None,
        effect: Some(AbilityEffect::Scripted(Arc::new(|ctx| ctx.draw(2)))),
    });
    rs10.build_text();
    v.push(rs10);

    v.push(trig("RS-011", "Radiant Critical Cherub", TriggerType::Crit, 15000, 10000, "Radiant Sanctuary", ""));
    v.push(trig("RS-012", "Vanguard Banner Page", TriggerType::Front, 15000, 10000, "Radiant Sanctuary", ""));
    v.push(trig("RS-013", "Mending Light Maiden", TriggerType::Heal, 20000, 10000, "Radiant Sanctuary", ""));
    v.push(trig("RS-014", "Lantern Draw Sprite", TriggerType::Draw, 5000, 10000, "Radiant Sanctuary", ""));
    let mut rs15 = trig("RS-015", "Sacred Light, Eternia", TriggerType::Over, 50000, 100_000_000, "Radiant Sanctuary", "");
    rs15.text = "Over trigger: if drive checked, draw a card.".into();
    rs15.over_effect = Some(AbilityEffect::Scripted(Arc::new(|ctx| ctx.draw(1))));
    v.push(rs15);

    // ---------------- STORMFANG (Premium, Stride) ----------------
    let mut sf1 = base("SF-001", "Stormfang Pup", 0, 5000);
    sf1.shield = 10000;
    sf1.skill = Some(SkillIcon::Boost);
    sf1.clan = "Stormfang".into();
    sf1.abilities = vec![forerunner_ability()];
    sf1.build_text();
    v.push(sf1);

    let mut sf2 = base("SF-002", "Stormfang Raptor", 1, 7000);
    sf2.shield = 5000;
    sf2.skill = Some(SkillIcon::Boost);
    sf2.clan = "Stormfang".into();
    sf2.abilities = vec![AbilityDef {
        kind: AbilityKind::Auto,
        on: Some("boost".into()),
        zones: vec!["RC".into()],
        timing: "main".into(),
        once: false,
        once_per_game: false,
        divine_skill: false,
        unique_skill: false,
        any: false,
        optional: false,
        cost: None,
        text: "When this unit boosts a vanguard, the boosted unit gets Power +3000 until end of that battle.".into(),
        condition_label: None,
        unparsed_condition: None,
        manual_note: None,
        filter: Some(Arc::new(|ctx| ctx.attacking_vanguard())),
        condition: None,
        cont_self: None,
        cont_aura: None,
        effect: Some(AbilityEffect::Scripted(Arc::new(|ctx| {
            if let Some(b) = ctx.boosted_uid() {
                ctx.add_mods(&[b], &StatMods { power: 3000, ..Default::default() }, Duration::Battle);
            }
        }))),
    }];
    sf2.build_text();
    v.push(sf2);

    let mut sf3 = base("SF-003", "Stormfang Shieldwing", 1, 6000);
    sf3.shield = 0;
    sf3.skill = Some(SkillIcon::Boost);
    sf3.sentinel = true;
    sf3.clan = "Stormfang".into();
    sf3.abilities = vec![perfect_guard_ability()];
    sf3.build_text();
    v.push(sf3);

    let mut sf4 = base("SF-004", "Stormfang Thunder Knight", 2, 9000);
    sf4.shield = 5000;
    sf4.skill = Some(SkillIcon::Intercept);
    sf4.clan = "Stormfang".into();
    sf4.abilities = vec![AbilityDef {
        kind: AbilityKind::Auto,
        on: Some("attack".into()),
        zones: vec!["RC".into()],
        timing: "main".into(),
        once: false,
        once_per_game: false,
        divine_skill: false,
        unique_skill: false,
        any: false,
        optional: true,
        cost: Some(Cost { cb: 1, ..Default::default() }),
        text: "Limit Break 4: When this unit attacks, COST [Counter-Blast 1], this unit gets Power +5000 and your opponent cannot call grade 1 or greater cards from hand to (GC) for that battle.".into(),
        condition_label: Some("LB4 (4+ damage)".into()),
        unparsed_condition: None,
        manual_note: None,
        filter: None,
        condition: Some(Arc::new(|ctx| ctx.lb(4))),
        cont_self: None,
        cont_aura: None,
        effect: Some(AbilityEffect::Scripted(Arc::new(|ctx| {
            let uid = ctx.card_uid;
            ctx.add_mods(&[uid], &StatMods { power: 5000, ..Default::default() }, Duration::Battle);
            ctx.restrict_guard(1);
        }))),
    }];
    sf4.build_text();
    v.push(sf4);

    let mut sf5 = base("SF-005", "Stormfang Lightning Wyvern", 2, 10000);
    sf5.shield = 5000;
    sf5.skill = Some(SkillIcon::Intercept);
    sf5.clan = "Stormfang".into();
    v.push(sf5);

    let mut sf6 = base("SF-006", "Stormfang Alpha Dragon", 3, 11000);
    sf6.skill = Some(SkillIcon::Twin);
    sf6.clan = "Stormfang".into();
    sf6.abilities = vec![
        AbilityDef {
            kind: AbilityKind::Auto,
            on: Some("attack".into()),
            zones: vec!["VC".into()],
            timing: "main".into(),
            once: false,
            once_per_game: false,
            divine_skill: false,
            unique_skill: false,
            any: false,
            optional: true,
            cost: Some(Cost { cb: 1, ..Default::default() }),
            text: "Limit Break 4: When this unit attacks, COST [Counter-Blast 1], retire one of your opponent's rear-guards, and this unit gets Power +10000 until end of that battle.".into(),
            condition_label: Some("LB4 (4+ damage)".into()),
        unparsed_condition: None,
        manual_note: None,
            filter: None,
            condition: Some(Arc::new(|ctx| ctx.lb(4))),
            cont_self: None,
            cont_aura: None,
            effect: Some(AbilityEffect::Scripted(Arc::new(|ctx| {
                let picked = ctx.choose_opp_units("RC", 0, 1, "Retire up to 1 opponent rear-guard", |_, _| true);
                for u in picked { ctx.retire_unit(u); }
                let uid = ctx.card_uid;
                ctx.add_mods(&[uid], &StatMods { power: 10000, ..Default::default() }, Duration::Battle);
            }))),
        },
        AbilityDef {
            kind: AbilityKind::Auto,
            on: Some("attack".into()),
            zones: vec!["RC".into()],
            timing: "main".into(),
            once: false,
            once_per_game: false,
            divine_skill: false,
            unique_skill: false,
            any: false,
            optional: false,
            cost: None,
            text: "Generation Break 1: When this unit attacks, if you have a G unit on your vanguard circle, this unit gets Power +5000 until end of that battle.".into(),
            condition_label: Some("GB1 & G unit on (VC)".into()),
        unparsed_condition: None,
        manual_note: None,
            filter: None,
            condition: Some(Arc::new(|ctx| ctx.gb(1) && ctx.vg_is_g_unit())),
            cont_self: None,
            cont_aura: None,
            effect: Some(AbilityEffect::Scripted(Arc::new(|ctx| {
                let uid = ctx.card_uid;
                ctx.add_mods(&[uid], &StatMods { power: 5000, ..Default::default() }, Duration::Battle);
            }))),
        },
    ];
    sf6.build_text();
    v.push(sf6);

    let mut sf7 = base("SF-007", "Stormfang Squire", 1, 7000);
    sf7.shield = 5000;
    sf7.skill = Some(SkillIcon::Boost);
    sf7.clan = "Stormfang".into();
    sf7.abilities = vec![AbilityDef {
        kind: AbilityKind::Act,
        on: None,
        zones: vec!["RC".into()],
        timing: "main".into(),
        once: false,
        once_per_game: false,
        divine_skill: false,
        unique_skill: false,
        any: false,
        optional: false,
        cost: Some(Cost { soul_self: true, ..Default::default() }),
        text: "COST [Put this unit into your soul] Your vanguard gets Power +5000 until end of turn.".into(),
        condition_label: None,
        unparsed_condition: None,
        manual_note: None,
        filter: None,
        condition: None,
        cont_self: None,
        cont_aura: None,
        effect: Some(AbilityEffect::Scripted(Arc::new(|ctx| {
            if let Some(vg) = ctx.vanguard_uid(ctx.me_idx) {
                ctx.add_mods(&[vg], &StatMods { power: 5000, ..Default::default() }, Duration::Turn);
            }
        }))),
    }];
    sf7.build_text();
    v.push(sf7);

    let mut sf8 = base("SF-008", "Stormfang Warlord", 3, 11000);
    sf8.skill = Some(SkillIcon::Twin);
    sf8.clan = "Stormfang".into();
    sf8.abilities = vec![AbilityDef {
        kind: AbilityKind::Cont,
        on: None,
        zones: vec!["VC".into(), "RC".into()],
        timing: "main".into(),
        once: false,
        once_per_game: false,
        divine_skill: false,
        unique_skill: false,
        any: false,
        optional: false,
        cost: None,
        text: "Limit Break 4: During your turn, this unit gets Power +3000.".into(),
        condition_label: Some("During your turn • LB4 (4+ dmg)".into()),
        unparsed_condition: None,
        manual_note: None,
        filter: None,
        condition: Some(Arc::new(|ctx| ctx.my_turn() && ctx.lb(4))),
        cont_self: Some(StatMods { power: 3000, ..Default::default() }),
        cont_aura: None,
        effect: None,
    }];
    sf8.build_text();
    v.push(sf8);

    let mut sf9 = base("SF-009", "Stormfang Bolt Hound", 1, 8000);
    sf9.shield = 5000;
    sf9.skill = Some(SkillIcon::Boost);
    sf9.clan = "Stormfang".into();
    v.push(sf9);

    v.push(trig("SF-011", "Stormfang Critical Hatchling", TriggerType::Crit, 10000, 5000, "", "Stormfang"));
    v.push(trig("SF-012", "Stormfang Rally Drake", TriggerType::Stand, 10000, 5000, "", "Stormfang"));
    v.push(trig("SF-013", "Stormfang Lore Drake", TriggerType::Draw, 5000, 5000, "", "Stormfang"));
    v.push(trig("SF-014", "Stormfang Medic", TriggerType::Heal, 10000, 5000, "", "Stormfang"));

    let mut sfg1 = base("SF-G01", "Tempest Overlord Dragon", 4, 15000);
    sfg1.card_type = CardType::G;
    sfg1.shield = 0;
    sfg1.skill = Some(SkillIcon::Triple);
    sfg1.clan = "Stormfang".into();
    sfg1.abilities = vec![AbilityDef {
        kind: AbilityKind::Auto,
        on: Some("attack".into()),
        zones: vec!["VC".into()],
        timing: "main".into(),
        once: false,
        once_per_game: false,
        divine_skill: false,
        unique_skill: false,
        any: false,
        optional: true,
        cost: Some(Cost { cb: 1, ..Default::default() }),
        text: "Generation Break 2: When this unit attacks, COST [Counter-Blast 1], retire up to two of your opponent's rear-guards.".into(),
        condition_label: Some("GB2 (2+ face-up G)".into()),
        unparsed_condition: None,
        manual_note: None,
        filter: None,
        condition: Some(Arc::new(|ctx| ctx.gb(2))),
        cont_self: None,
        cont_aura: None,
        effect: Some(AbilityEffect::Scripted(Arc::new(|ctx| {
            let picked = ctx.choose_opp_units("RC", 0, 2, "Retire up to 2 opponent rear-guards", |_, _| true);
            for u in picked { ctx.retire_unit(u); }
        }))),
    }];
    sfg1.build_text();
    v.push(sfg1);

    let mut sfg2 = base("SF-G02", "Gale Emperor Dragon", 4, 15000);
    sfg2.card_type = CardType::G;
    sfg2.shield = 0;
    sfg2.skill = Some(SkillIcon::Triple);
    sfg2.clan = "Stormfang".into();
    sfg2.abilities = vec![AbilityDef {
        kind: AbilityKind::Auto,
        on: Some("placed".into()),
        zones: vec!["VC".into()],
        timing: "main".into(),
        once: false,
        once_per_game: false,
        divine_skill: false,
        unique_skill: false,
        any: false,
        optional: false,
        cost: None,
        text: "When this unit is placed on (VC), draw a card.".into(),
        condition_label: None,
        unparsed_condition: None,
        manual_note: None,
        filter: Some(Arc::new(|ctx| ctx.ev_by.as_deref() == Some("stride"))),
        condition: None,
        cont_self: None,
        cont_aura: None,
        effect: Some(AbilityEffect::Scripted(Arc::new(|ctx| ctx.draw(1)))),
    }];
    sfg2.build_text();
    v.push(sfg2);

    let mut sfg3 = base("SF-G03", "Stormfang Aegis", 4, 15000);
    sfg3.card_type = CardType::G;
    sfg3.shield = 15000;
    sfg3.gguardian = true;
    sfg3.gguard_cost = Some(Cost { discard: 1, ..Default::default() });
    sfg3.clan = "Stormfang".into();
    sfg3.abilities = vec![AbilityDef {
        kind: AbilityKind::Auto,
        on: Some("placed".into()),
        zones: vec!["GC".into()],
        timing: "main".into(),
        once: false,
        once_per_game: false,
        divine_skill: false,
        unique_skill: false,
        any: false,
        optional: false,
        cost: None,
        text: "G Guardian. When placed on (GC), if you have a face up G Guardian in your G zone, this unit gets Shield +5000.".into(),
        condition_label: Some("Face-up G Guardian in G zone".into()),
        unparsed_condition: None,
        manual_note: None,
        filter: None,
        condition: Some(Arc::new(|ctx| ctx.has_faceup_gguard())),
        cont_self: None,
        cont_aura: None,
        effect: Some(AbilityEffect::Scripted(Arc::new(|ctx| {
            let uid = ctx.card_uid;
            ctx.add_mods(&[uid], &StatMods { shield: 5000, ..Default::default() }, Duration::Battle);
        }))),
    }];
    sfg3.build_text();
    v.push(sfg3);

    // ---------------- MOONLIT TROUPE (Premium, Stride) ----------------
    let mut mt1 = base("MT-001", "Moonlit Juggler", 0, 5000);
    mt1.shield = 10000;
    mt1.skill = Some(SkillIcon::Boost);
    mt1.clan = "Moonlit Troupe".into();
    mt1.abilities = vec![forerunner_ability()];
    mt1.build_text();
    v.push(mt1);

    let mut mt2 = base("MT-002", "Moonlit Acrobat", 1, 7000);
    mt2.shield = 5000;
    mt2.skill = Some(SkillIcon::Boost);
    mt2.clan = "Moonlit Troupe".into();
    mt2.abilities = vec![AbilityDef {
        kind: AbilityKind::Auto,
        on: Some("called".into()),
        zones: vec!["RC".into()],
        timing: "main".into(),
        once: true,
        once_per_game: false,
        divine_skill: false,
        unique_skill: false,
        any: false,
        optional: false,
        cost: None,
        text: "[1/Turn] When this unit is placed on (RC) from hand, Soul-Charge 1.".into(),
        condition_label: None,
        unparsed_condition: None,
        manual_note: None,
        filter: Some(Arc::new(|ctx| ctx.ev_from.as_deref() == Some("hand"))),
        condition: None,
        cont_self: None,
        cont_aura: None,
        effect: Some(AbilityEffect::Scripted(Arc::new(|ctx| ctx.soul_charge(1)))),
    }];
    mt2.build_text();
    v.push(mt2);

    let mut mt3 = base("MT-003", "Moonlit Barrier Clown", 1, 6000);
    mt3.shield = 0;
    mt3.skill = Some(SkillIcon::Boost);
    mt3.sentinel = true;
    mt3.clan = "Moonlit Troupe".into();
    mt3.abilities = vec![perfect_guard_ability()];
    mt3.build_text();
    v.push(mt3);

    let mut mt4 = base("MT-004", "Moonlit Ringmaster", 2, 9000);
    mt4.shield = 5000;
    mt4.skill = Some(SkillIcon::Intercept);
    mt4.clan = "Moonlit Troupe".into();
    mt4.abilities = vec![AbilityDef {
        kind: AbilityKind::Act,
        on: None,
        zones: vec!["RC".into()],
        timing: "main".into(),
        once: true,
        once_per_game: false,
        divine_skill: false,
        unique_skill: false,
        any: false,
        optional: false,
        cost: Some(Cost { sb: 1, ..Default::default() }),
        text: "COST [Soul-Blast 1] This unit gets Power +5000 until end of turn.".into(),
        condition_label: None,
        unparsed_condition: None,
        manual_note: None,
        filter: None,
        condition: None,
        cont_self: None,
        cont_aura: None,
        effect: Some(AbilityEffect::Scripted(Arc::new(|ctx| {
            let uid = ctx.card_uid;
            ctx.add_mods(&[uid], &StatMods { power: 5000, ..Default::default() }, Duration::Turn);
        }))),
    }];
    mt4.build_text();
    v.push(mt4);

    let mut mt5 = base("MT-005", "Moonlit Fire Eater", 2, 10000);
    mt5.shield = 5000;
    mt5.skill = Some(SkillIcon::Intercept);
    mt5.clan = "Moonlit Troupe".into();
    v.push(mt5);

    let mut mt6 = base("MT-006", "Moonlit Star, Selene", 3, 11000);
    mt6.skill = Some(SkillIcon::Twin);
    mt6.clan = "Moonlit Troupe".into();
    mt6.abilities = vec![AbilityDef {
        kind: AbilityKind::Act,
        on: None,
        zones: vec!["VC".into()],
        timing: "main".into(),
        once: true,
        once_per_game: false,
        divine_skill: false,
        unique_skill: false,
        any: false,
        optional: false,
        cost: Some(Cost { cb: 1, sb: 1, ..Default::default() }),
        text: "Limit Break 4: COST [Counter-Blast 1 & Soul-Blast 1] Call up to one unit card from your soul to (RC). All your rear-guards get Power +3000 until end of turn.".into(),
        condition_label: Some("LB4 (4+ damage)".into()),
        unparsed_condition: None,
        manual_note: None,
        filter: None,
        condition: Some(Arc::new(|ctx| ctx.lb(4))),
        cont_self: None,
        cont_aura: None,
        effect: Some(AbilityEffect::Scripted(Arc::new(|ctx| {
            ctx.call_from_zone("soul", 0, 1);
            let rgs = ctx.units(ctx.me_idx, "RC");
            ctx.add_mods(&rgs, &StatMods { power: 3000, ..Default::default() }, Duration::Turn);
        }))),
    }];
    mt6.build_text();
    v.push(mt6);

    let mut mt7 = base("MT-007", "Moonlit Tightrope Walker", 1, 7000);
    mt7.shield = 5000;
    mt7.skill = Some(SkillIcon::Boost);
    mt7.clan = "Moonlit Troupe".into();
    v.push(mt7);

    let mut mt8 = base("MT-008", "Moonlit Headliner", 3, 11000);
    mt8.skill = Some(SkillIcon::Twin);
    mt8.clan = "Moonlit Troupe".into();
    mt8.abilities = vec![AbilityDef {
        kind: AbilityKind::Auto,
        on: Some("attack".into()),
        zones: vec!["VC".into(), "RC".into()],
        timing: "main".into(),
        once: false,
        once_per_game: false,
        divine_skill: false,
        unique_skill: false,
        any: false,
        optional: true,
        cost: Some(Cost { sb: 1, ..Default::default() }),
        text: "When this unit attacks, COST [Soul-Blast 1], this unit gets Power +5000 until end of that battle.".into(),
        condition_label: None,
        unparsed_condition: None,
        manual_note: None,
        filter: None,
        condition: None,
        cont_self: None,
        cont_aura: None,
        effect: Some(AbilityEffect::Scripted(Arc::new(|ctx| {
            let uid = ctx.card_uid;
            ctx.add_mods(&[uid], &StatMods { power: 5000, ..Default::default() }, Duration::Battle);
        }))),
    }];
    mt8.build_text();
    v.push(mt8);

    let mut mt9 = base("MT-009", "Moonlit Knife Thrower", 2, 9000);
    mt9.shield = 5000;
    mt9.skill = Some(SkillIcon::Intercept);
    mt9.clan = "Moonlit Troupe".into();
    v.push(mt9);

    v.push(trig("MT-011", "Moonlit Critical Bunny", TriggerType::Crit, 10000, 5000, "", "Moonlit Troupe"));
    v.push(trig("MT-012", "Moonlit Encore Pup", TriggerType::Stand, 10000, 5000, "", "Moonlit Troupe"));
    v.push(trig("MT-013", "Moonlit Fortune Teller", TriggerType::Draw, 5000, 5000, "", "Moonlit Troupe"));
    v.push(trig("MT-014", "Moonlit Nurse", TriggerType::Heal, 10000, 5000, "", "Moonlit Troupe"));

    let mut mtg1 = base("MT-G01", "Grand Finale, Selene Luna", 4, 15000);
    mtg1.card_type = CardType::G;
    mtg1.shield = 0;
    mtg1.skill = Some(SkillIcon::Triple);
    mtg1.clan = "Moonlit Troupe".into();
    mtg1.abilities = vec![AbilityDef {
        kind: AbilityKind::Auto,
        on: Some("attack".into()),
        zones: vec!["VC".into()],
        timing: "main".into(),
        once: false,
        once_per_game: false,
        divine_skill: false,
        unique_skill: false,
        any: false,
        optional: true,
        cost: Some(Cost { cb: 1, ..Default::default() }),
        text: "Generation Break 2: When this unit attacks, COST [Counter-Blast 1], call up to two unit cards from your soul to (RC).".into(),
        condition_label: Some("GB2 (2+ face-up G)".into()),
        unparsed_condition: None,
        manual_note: None,
        filter: None,
        condition: Some(Arc::new(|ctx| ctx.gb(2))),
        cont_self: None,
        cont_aura: None,
        effect: Some(AbilityEffect::Scripted(Arc::new(|ctx| {
            ctx.call_from_zone("soul", 0, 2);
        }))),
    }];
    mtg1.build_text();
    v.push(mtg1);

    let mut mtg2 = base("MT-G02", "Encore Phantom", 4, 15000);
    mtg2.card_type = CardType::G;
    mtg2.shield = 0;
    mtg2.skill = Some(SkillIcon::Triple);
    mtg2.clan = "Moonlit Troupe".into();
    mtg2.abilities = vec![AbilityDef {
        kind: AbilityKind::Cont,
        on: None,
        zones: vec!["VC".into()],
        timing: "main".into(),
        once: false,
        once_per_game: false,
        divine_skill: false,
        unique_skill: false,
        any: false,
        optional: false,
        cost: None,
        text: "During your turn, all of your rear-guards get Power +5000.".into(),
        condition_label: Some("During your turn".into()),
        unparsed_condition: None,
        manual_note: None,
        filter: None,
        condition: Some(Arc::new(|ctx| ctx.my_turn())),
        cont_self: None,
        cont_aura: Some(Arc::new(|ctx, u| {
            if ctx.owner_of(u) == ctx.me_idx && ctx.circle_of(u).as_deref() != Some("VC") && ctx.is_on_field(u) {
                Some(StatMods { power: 5000, ..Default::default() })
            } else {
                None
            }
        })),
        effect: None,
    }];
    mtg2.build_text();
    v.push(mtg2);

    let mut mtg3 = base("MT-G03", "Moonlit Curtain Guard", 4, 15000);
    mtg3.card_type = CardType::G;
    mtg3.shield = 15000;
    mtg3.gguardian = true;
    mtg3.gguard_cost = Some(Cost { discard: 1, ..Default::default() });
    mtg3.clan = "Moonlit Troupe".into();
    mtg3.build_text();
    v.push(mtg3);

    v
}
