use crate::cards::types::{AbilityDef, AbilityEffect, AbilityKind, Cost, Duration, StatMods, TextReport};
use crate::engine::ctx::AbilityCtx;
use regex::Regex;
use std::sync::Arc;

fn parse_num(s: &str) -> Option<usize> {
    if let Ok(n) = s.trim().parse::<usize>() {
        return Some(n);
    }
    match s.trim().to_lowercase().as_str() {
        "a" | "an" | "one" => Some(1),
        "two" => Some(2),
        "three" => Some(3),
        "four" => Some(4),
        "five" => Some(5),
        "six" => Some(6),
        "seven" => Some(7),
        "eight" => Some(8),
        "nine" => Some(9),
        "ten" => Some(10),
        "all" => Some(99),
        _ => None,
    }
}

pub fn normalize(t: &str) -> String {
    let mut s = t
        .replace('【', "[")
        .replace('】', "]")
        .replace('［', "[")
        .replace('］', "]")
        .replace('：', ":")
        .replace('（', "(")
        .replace('）', ")")
        .replace('＋', "+")
        .replace('－', "-")
        .replace('−', "-")
        .replace('“', "\"")
        .replace('”', "\"")
        .replace('’', "'")
        .replace('‘', "'")
        .replace("Counter-Blast", "Counter Blast")
        .replace("Soul-Blast", "Soul Blast")
        .replace("Energy-Blast", "Energy Blast")
        .replace("Counter-Charge", "Counter Charge")
        .replace("Soul-Charge", "Soul Charge")
        .replace("Energy-Charge", "Energy Charge")
        .replace("rear guard", "rear-guard")
        .replace("Rear Guard", "rear-guard")
        .replace("Rear-guard", "rear-guard")
        .replace("[1/turn]", "[1/Turn]")
        .replace("[[1/Turn]]", "[1/Turn]");
    while s.contains("  ") {
        s = s.replace("  ", " ");
    }
    s
}

pub fn parse_cost_str(s: &str) -> Option<Cost> {
    let mut cost = Cost::default();
    let lower = s.to_lowercase().replace(" and ", "&").replace(',', "&");
    for raw in lower.split('&') {
        let item = raw.trim().trim_matches('.').trim();
        if item.is_empty() {
            continue;
        }
        if let Some(caps) = Regex::new(r"^(?:counter blast\s*\(?(\w+)\)?|cb\s*(\d+))$")
            .unwrap()
            .captures(item)
        {
            let n = caps.get(1).or(caps.get(2))?.as_str();
            cost.cb += parse_num(n)?;
        } else if let Some(caps) = Regex::new(r"^(?:soul blast\s*\(?(\w+)\)?|sb\s*(\d+))$")
            .unwrap()
            .captures(item)
        {
            let n = caps.get(1).or(caps.get(2))?.as_str();
            cost.sb += parse_num(n)?;
        } else if let Some(caps) = Regex::new(r"^(?:energy blast\s*\(?(\w+)\)?|eb\s*(\d+))$")
            .unwrap()
            .captures(item)
        {
            let n = caps.get(1).or(caps.get(2))?.as_str();
            cost.eb += parse_num(n)?;
        } else if let Some(caps) = Regex::new(r"^discard (\w+) cards?(?: from your hand)?$")
            .unwrap()
            .captures(item)
        {
            cost.discard += parse_num(&caps[1])?;
        } else if let Some(caps) =
            Regex::new(r"^retire (\w+)(?: of your)?(?: other)? rear-guards?$")
                .unwrap()
                .captures(item)
        {
            cost.retire += parse_num(&caps[1])?;
        } else if item == "rest this unit" || item == "[rest] this unit" {
            cost.rest = true;
        } else if item == "put this unit into your soul" || item == "put this card into your soul" {
            cost.soul_self = true;
        } else if item == "retire this unit" {
            cost.retire_self = true;
        } else {
            return None;
        }
    }
    Some(cost)
}

fn parse_stats_from_text(s: &str) -> Option<(StatMods, Duration)> {
    let mut mods = StatMods::default();
    let mut any = false;
    let re_p = Regex::new(r"(?i)(?:\[power\]|power)\s*([+\-])\s*(\d+)").unwrap();
    let re_c = Regex::new(r"(?i)(?:\[critical\]|critical)\s*([+\-])\s*(\d+)").unwrap();
    let re_d = Regex::new(r"(?i)(?:\[drive\]|drive)\s*([+\-])\s*(\d+)").unwrap();
    let re_s = Regex::new(r"(?i)(?:\[shield\]|shield)\s*([+\-])\s*(\d+)").unwrap();
    if let Some(c) = re_p.captures(s) {
        let sign = if &c[1] == "-" { -1 } else { 1 };
        mods.power += sign * c[2].parse::<i64>().unwrap_or(0);
        any = true;
    }
    if let Some(c) = re_c.captures(s) {
        let sign = if &c[1] == "-" { -1 } else { 1 };
        mods.critical += sign * c[2].parse::<i32>().unwrap_or(0);
        any = true;
    }
    if let Some(c) = re_d.captures(s) {
        let sign = if &c[1] == "-" { -1 } else { 1 };
        mods.drive += sign * c[2].parse::<i32>().unwrap_or(0);
        any = true;
    }
    if let Some(c) = re_s.captures(s) {
        let sign = if &c[1] == "-" { -1 } else { 1 };
        mods.shield += sign * c[2].parse::<i64>().unwrap_or(0);
        any = true;
    }
    if !any {
        return None;
    }
    let low = s.to_lowercase();
    let dur = if low.contains("until end of that battle") || low.contains("until end of the battle") || low.contains("for that battle") {
        Duration::Battle
    } else if low.contains("next turn") {
        Duration::NextTurn
    } else {
        Duration::Turn
    };
    Some((mods, dur))
}

#[derive(Clone)]
enum Step {
    Draw(usize),
    SoulCharge(usize),
    CounterCharge(usize),
    EnergyCharge(usize),
    SelfStats(StatMods, Duration),
    VgStats(StatMods, Duration),
    FrontRowStats(StatMods, Duration),
    AllRgsStats(StatMods, Duration),
    BoostedStats(StatMods, Duration),
    StandSelf,
    RetireSelf,
    SoulSelf,
    RetireOpp { max: usize, upto: bool, max_grade: Option<i32> },
    RestrictGuard(i32),
    LookTop { count: usize, max: usize, to_call: bool, max_grade: Option<i32> },
    Search { max: usize, to_call: bool, max_grade: Option<i32> },
    CallFromZone { zone: String, max: usize, upto: bool },
}

fn compile_steps(body: &str) -> (Vec<Step>, Option<String>) {
    let low = body.to_lowercase();
    let mut steps = Vec::new();
    let mut recognized = false;

    if let Some(c) = Regex::new(r"draw (\w+) cards?").unwrap().captures(&low) {
        if let Some(n) = parse_num(&c[1]) {
            steps.push(Step::Draw(n));
            recognized = true;
        }
    }
    if let Some(c) = Regex::new(r"soul charge\s*\(?(\w+)\)?").unwrap().captures(&low) {
        if let Some(n) = parse_num(&c[1]) {
            steps.push(Step::SoulCharge(n));
            recognized = true;
        }
    }
    if let Some(c) = Regex::new(r"counter charge\s*\(?(\w+)\)?").unwrap().captures(&low) {
        if let Some(n) = parse_num(&c[1]) {
            steps.push(Step::CounterCharge(n));
            recognized = true;
        }
    }
    if let Some(c) = Regex::new(r"energy charge\s*\(?(\w+)\)?").unwrap().captures(&low) {
        if let Some(n) = parse_num(&c[1]) {
            steps.push(Step::EnergyCharge(n));
            recognized = true;
        }
    }
    if low.contains("stand this unit") {
        steps.push(Step::StandSelf);
        recognized = true;
    }
    if low.contains("retire this unit") && !low.contains("cost") {
        steps.push(Step::RetireSelf);
        recognized = true;
    }
    if low.contains("put this unit into your soul") && !low.contains("cost") {
        steps.push(Step::SoulSelf);
        recognized = true;
    }
    if let Some(c) = Regex::new(r"opponent cannot call grade (\d+) or greater cards?").unwrap().captures(&low) {
        if let Ok(g) = c[1].parse::<i32>() {
            steps.push(Step::RestrictGuard(g));
            recognized = true;
        }
    }
    if let Some(c) = Regex::new(r"retire (up to )?(\w+) of your opponent's (?:grade (\d+) or less )?rear-guards?").unwrap().captures(&low) {
        if let Some(max) = parse_num(&c[2]) {
            let max_grade = c.get(3).and_then(|m| m.as_str().parse::<i32>().ok());
            steps.push(Step::RetireOpp {
                max,
                upto: c.get(1).is_some(),
                max_grade,
            });
            recognized = true;
        }
    } else if let Some(c) = Regex::new(r"choose (up to )?(\w+) of your opponent's (?:grade (\d+) or less )?rear-guards?,?\s*and retire").unwrap().captures(&low) {
        if let Some(max) = parse_num(&c[2]) {
            let max_grade = c.get(3).and_then(|m| m.as_str().parse::<i32>().ok());
            steps.push(Step::RetireOpp {
                max,
                upto: c.get(1).is_some(),
                max_grade,
            });
            recognized = true;
        }
    }
    if let Some(c) = Regex::new(r"look at (?:the top )?(\w+) cards? (?:of|from the top of) your deck").unwrap().captures(&low) {
        if let Some(count) = parse_num(&c[1]) {
            let to_call = low.contains("call it") || low.contains("call up to");
            let max_grade = Regex::new(r"grade (\d+) or less").unwrap().captures(&low).and_then(|m| m[1].parse::<i32>().ok());
            steps.push(Step::LookTop {
                count,
                max: 1,
                to_call,
                max_grade,
            });
            recognized = true;
        }
    } else if low.contains("search your deck for") {
        let to_call = low.contains("call it") || low.contains("call up to");
        let max_grade = Regex::new(r"grade (\d+) or less").unwrap().captures(&low).and_then(|m| m[1].parse::<i32>().ok());
        steps.push(Step::Search { max: 1, to_call, max_grade });
        recognized = true;
    }
    if let Some(c) = Regex::new(r"call (up to )?(\w+) .*from your (soul|drop|hand) to \(rc\)").unwrap().captures(&low) {
        if let Some(max) = parse_num(&c[2]) {
            steps.push(Step::CallFromZone {
                zone: c[3].to_string(),
                max,
                upto: c.get(1).is_some(),
            });
            recognized = true;
        }
    }

    if let Some((mods, dur)) = parse_stats_from_text(&low) {
        if low.contains("all of your front row units") || low.contains("your front row units") {
            steps.push(Step::FrontRowStats(mods, dur));
        } else if low.contains("all of your rear-guards") || low.contains("all your rear-guards") {
            steps.push(Step::AllRgsStats(mods, dur));
        } else if low.contains("the boosted unit") || low.contains("the unit this unit boosted") {
            steps.push(Step::BoostedStats(mods, dur));
        } else if low.contains("your vanguard gets") {
            steps.push(Step::VgStats(mods, dur));
        } else {
            steps.push(Step::SelfStats(mods, dur));
        }
        recognized = true;
    }

    let note = if !recognized {
        Some(body.trim().to_string())
    } else {
        None
    };
    (steps, note)
}

fn make_effect(steps: Vec<Step>, manual_note: Option<String>) -> AbilityEffect {
    AbilityEffect::Scripted(Arc::new(move |ctx: &mut AbilityCtx| {
        for st in &steps {
            match st {
                Step::Draw(n) => {
                    ctx.draw(*n);
                }
                Step::SoulCharge(n) => {
                    ctx.soul_charge(*n);
                }
                Step::CounterCharge(n) => {
                    ctx.counter_charge(*n);
                }
                Step::EnergyCharge(n) => {
                    ctx.energy_charge(*n);
                }
                Step::SelfStats(mods, dur) => {
                    let uid = ctx.card_uid;
                    ctx.add_mods(&[uid], mods, *dur);
                }
                Step::VgStats(mods, dur) => {
                    if let Some(vg) = ctx.vanguard_uid(ctx.me_idx) {
                        ctx.add_mods(&[vg], mods, *dur);
                    }
                }
                Step::FrontRowStats(mods, dur) => {
                    let list = ctx.units(ctx.me_idx, "front");
                    ctx.add_mods(&list, mods, *dur);
                }
                Step::AllRgsStats(mods, dur) => {
                    let list = ctx.units(ctx.me_idx, "RC");
                    ctx.add_mods(&list, mods, *dur);
                }
                Step::BoostedStats(mods, dur) => {
                    if let Some(b_uid) = ctx.boosted_uid() {
                        ctx.add_mods(&[b_uid], mods, *dur);
                    }
                }
                Step::StandSelf => {
                    let uid = ctx.card_uid;
                    ctx.stand_unit(uid);
                }
                Step::RetireSelf => {
                    let uid = ctx.card_uid;
                    ctx.retire_unit(uid);
                }
                Step::SoulSelf => {
                    let uid = ctx.card_uid;
                    ctx.move_to_soul(uid);
                }
                Step::RetireOpp { max, upto, max_grade } => {
                    let mg = *max_grade;
                    let picked = ctx.choose_opp_units("RC", if *upto { 0 } else { 1 }, *max, "Choose opponent rear-guard(s) to retire", move |g, u| {
                        mg.map_or(true, |lim| g.grade_of(u) <= lim)
                    });
                    for u in picked {
                        ctx.retire_unit(u);
                    }
                }
                Step::RestrictGuard(g) => {
                    ctx.restrict_guard(*g);
                }
                Step::LookTop { count, max, to_call, max_grade } => {
                    ctx.look_top(*count, *max, *to_call, *max_grade);
                }
                Step::Search { max, to_call, max_grade } => {
                    ctx.search_deck(*max, *to_call, *max_grade);
                }
                Step::CallFromZone { zone, max, upto } => {
                    ctx.call_from_zone(zone, if *upto { 0 } else { 1 }, *max);
                }
            }
        }
        if let Some(ref note) = manual_note {
            ctx.log(format!("  >> Finish with Manual panel: {}", note));
        }
    }))
}

pub fn compile_order_effect(text: &str) -> Option<AbilityEffect> {
    let norm = normalize(text);
    let (steps, note) = compile_steps(&norm);
    if steps.is_empty() && note.is_some() {
        return None;
    }
    Some(make_effect(steps, note))
}

pub fn compile(text: &str) -> (Vec<AbilityDef>, TextReport) {
    let norm = normalize(text);
    let low = norm.to_lowercase();
    let re_tag = Regex::new(r"\[(auto|act|cont)\]").unwrap();
    let mut marks = Vec::new();
    for m in re_tag.find_iter(&low) {
        let kind = match &low[m.start()..m.end()] {
            "[auto]" => AbilityKind::Auto,
            "[act]" => AbilityKind::Act,
            _ => AbilityKind::Cont,
        };
        marks.push((m.start(), m.end(), kind));
    }

    let mut abilities = Vec::new();
    let mut report = TextReport::default();

    for (i, &(_s, e, kind)) in marks.iter().enumerate() {
        let stop = marks.get(i + 1).map(|x| x.0).unwrap_or(norm.len());
        let raw_body = norm[e..stop].trim();
        let (ab, status, note) = compile_block(kind, raw_body);
        match status {
            "full" => report.full += 1,
            "partial" => report.partial += 1,
            _ => report.none += 1,
        }
        if let Some(n) = note {
            report.notes.push(format!("[{}] {}", kind.tag(), n));
        }
        if let Some(a) = ab {
            abilities.push(a);
        }
    }

    (abilities, report)
}

fn compile_block(kind: AbilityKind, body: &str) -> (Option<AbilityDef>, &'static str, Option<String>) {
    let mut low = body.to_lowercase();
    let mut zones = Vec::new();
    let mut once = false;

    if let Some(caps) = Regex::new(r"^\((vc|rc|gc|soul|drop|hand|vc/rc|rc/vc|g zone|damage zone|bind zone|crest)\)").unwrap().captures(&low) {
        for part in caps[1].split('/') {
            match part.trim() {
                "vc" => zones.push("VC".to_string()),
                "rc" => zones.push("RC".to_string()),
                "gc" => zones.push("GC".to_string()),
                "soul" => zones.push("soul".to_string()),
                "drop" => zones.push("drop".to_string()),
                "hand" => zones.push("hand".to_string()),
                "g zone" => zones.push("gzone".to_string()),
                "damage zone" => zones.push("damage".to_string()),
                "bind zone" => zones.push("bind".to_string()),
                "crest" => zones.push("crest".to_string()),
                _ => {}
            }
        }
        low = low[caps[0].len()..].trim_start().to_string();
    }
    if low.contains("[1/turn]") {
        once = true;
        low = low.replace("[1/turn]", "");
    }

    // Special library patterns
    if low.contains("cannot be hit") && low.contains("discard") && (low.contains("(gc)") || low.contains("when placed")) {
        return (Some(crate::cards::demo::perfect_guard_ability()), "full", None);
    }
    if low.contains("rode upon") && low.contains("went second") && low.contains("draw") {
        return (Some(crate::cards::demo::starter_draw_ability()), "full", None);
    }
    if low.contains("forerunner") {
        return (Some(crate::cards::demo::forerunner_ability()), "full", None);
    }

    // Extract COST [...]
    let mut cost = None;
    let re_cost = Regex::new(r"cost\s*\[([^\]]+)\]").unwrap();
    if let Some(caps) = re_cost.captures(&low) {
        cost = parse_cost_str(&caps[1]);
        if cost.is_none() {
            return (None, "none", Some(format!("cost not understood: {}", &caps[0])));
        }
    }

    // Extract Limit Break / Generation Break / basic conditions
    let lb_n = Regex::new(r"limit break\s*(\d+)").unwrap().captures(&low).and_then(|c| c[1].parse::<usize>().ok());
    let gb_n = Regex::new(r"generation break\s*(\d+)").unwrap().captures(&low).and_then(|c| c[1].parse::<usize>().ok());
    let my_turn = low.contains("during your turn");
    let opp_turn = low.contains("during your opponent's turn");
    let vg_g3 = low.contains("if your vanguard is grade 3 or greater") || low.contains("if your vanguard is a grade 3 or greater");

    let condition: Option<Arc<dyn Fn(&AbilityCtx) -> bool + Send + Sync>> = if lb_n.is_some() || gb_n.is_some() || my_turn || opp_turn || vg_g3 {
        Some(Arc::new(move |ctx: &AbilityCtx| {
            if let Some(n) = lb_n {
                if !ctx.lb(n) {
                    return false;
                }
            }
            if let Some(n) = gb_n {
                if !ctx.gb(n) {
                    return false;
                }
            }
            if my_turn && !ctx.my_turn() {
                return false;
            }
            if opp_turn && !ctx.opp_turn() {
                return false;
            }
            if vg_g3 && ctx.vg_grade(ctx.me_idx) < 3 {
                return false;
            }
            true
        }))
    } else {
        None
    };

    if kind == AbilityKind::Cont {
        if let Some((mods, _)) = parse_stats_from_text(&low) {
            let is_front = low.contains("front row units get");
            let is_rc = low.contains("rear-guards get");
            let ab = if is_front || is_rc {
                AbilityDef {
                    kind,
                    on: None,
                    zones: if zones.is_empty() { vec!["VC".into(), "RC".into()] } else { zones },
                    timing: "main".into(),
                    once,
                    any: false,
                    optional: false,
                    cost: None,
                    text: body.to_string(),
                    manual_note: None,
                    filter: None,
                    condition,
                    cont_self: None,
                    cont_aura: Some(Arc::new(move |ctx, u| {
                        let me = ctx.me_idx;
                        if ctx.owner_of(u) != me || !ctx.is_on_field(u) {
                            return None;
                        }
                        if is_rc && ctx.circle_of(u).as_deref() == Some("VC") {
                            return None;
                        }
                        if is_front && !ctx.is_front(u) {
                            return None;
                        }
                        Some(mods.clone())
                    })),
                    effect: None,
                }
            } else {
                AbilityDef {
                    kind,
                    on: None,
                    zones: if zones.is_empty() { vec!["VC".into(), "RC".into()] } else { zones },
                    timing: "main".into(),
                    once,
                    any: false,
                    optional: false,
                    cost: None,
                    text: body.to_string(),
                    manual_note: None,
                    filter: None,
                    condition,
                    cont_self: Some(mods),
                    cont_aura: None,
                    effect: None,
                }
            };
            return (Some(ab), "full", None);
        }
        return (None, "none", Some("continuous effect not understood".into()));
    }

    let (on, any) = if kind == AbilityKind::Auto {
        let on_ev = if low.contains("when this unit is placed on (gc)") || low.contains("when placed on (gc)") {
            if zones.is_empty() { zones.push("GC".into()); }
            ("placed", false)
        } else if low.contains("when this unit is placed") || low.contains("when placed") {
            ("placed", false)
        } else if low.contains("when this unit is rode upon") || low.contains("when this card is rode upon") {
            if zones.is_empty() { zones.push("soul".into()); }
            ("rode_upon", false)
        } else if low.contains("when this unit attacks") {
            ("attack", false)
        } else if low.contains("when this unit boosts") {
            ("boost", false)
        } else if low.contains("when this unit is boosted") {
            ("boosted", false)
        } else if low.contains("when this unit's attack hits") {
            ("hit", false)
        } else if low.contains("when this unit's attack does not hit") {
            ("not_hit", false)
        } else if low.contains("when this unit intercepts") {
            if zones.is_empty() { zones.push("GC".into()); }
            ("intercept", false)
        } else if low.contains("at the end of the battle") {
            ("battle_end", false)
        } else if low.contains("when this unit is retired") {
            if zones.is_empty() { zones.push("drop".into()); }
            ("retired", false)
        } else if low.contains("at the beginning of your main phase") || low.contains("at the start of your main phase") {
            ("main_phase", false)
        } else if low.contains("at the beginning of your battle phase") || low.contains("at the start of your battle phase") {
            ("battle_phase", false)
        } else if low.contains("at the end of your turn") || low.contains("at the end of the turn") {
            ("end_phase", false)
        } else {
            return (None, "none", Some("timing not understood".into()));
        };
        (Some(on_ev.0.to_string()), on_ev.1)
    } else {
        (None, false)
    };

    let (steps, manual_note) = compile_steps(&low);
    let partial = manual_note.is_some();
    let effect = make_effect(steps, manual_note.clone());

    let ab = AbilityDef {
        kind,
        on,
        zones: if zones.is_empty() { vec!["VC".into(), "RC".into()] } else { zones },
        timing: "main".into(),
        once,
        any,
        optional: partial || cost.is_some(),
        cost,
        text: body.to_string(),
        manual_note: manual_note.clone(),
        filter: None,
        condition,
        cont_self: None,
        cont_aura: None,
        effect: Some(effect),
    };

    if partial {
        (Some(ab), "partial", manual_note.map(|m| format!("finish by hand: {}", m)))
    } else {
        (Some(ab), "full", None)
    }
}
