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
        .replace("[1/game]", "[1/Game]")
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

type CondFn = Arc<dyn Fn(&AbilityCtx) -> bool + Send + Sync>;

/// Parse all known Comprehensive Rules v4.45 conditions from an ability text block.
/// Returns `(combined_condition, human_readable_labels, unparsed_if_clause)`.
fn parse_conditions(orig: &str, low: &str) -> (Option<CondFn>, Option<String>, Option<String>) {
    let mut checks: Vec<CondFn> = Vec::new();
    let mut labels: Vec<String> = Vec::new();
    let mut covered_if_clauses: Vec<String> = Vec::new();

    // --- Activation condition keywords (Rules Section 14 & 17) ---
    if let Some(c) = Regex::new(r"limit break\s*(\d+)").unwrap().captures(low) {
        let n = c[1].parse::<usize>().unwrap_or(4);
        checks.push(Arc::new(move |ctx| ctx.lb(n)));
        labels.push(format!("LB{} ({}+ dmg)", n, n));
    }
    if let Some(c) = Regex::new(r"generation break\s*(\d+)").unwrap().captures(low) {
        let n = c[1].parse::<usize>().unwrap_or(1);
        checks.push(Arc::new(move |ctx| ctx.gb(n)));
        labels.push(format!("GB{} ({}+ face-up G)", n, n));
    }
    if Regex::new(r"\bbrave\b").unwrap().is_match(low) {
        checks.push(Arc::new(|ctx| ctx.hand_len(ctx.me_idx) <= 3));
        labels.push("Brave (≤3 hand)".into());
    }
    if Regex::new(r"\boracle\b").unwrap().is_match(low) {
        checks.push(Arc::new(|ctx| ctx.hand_len(ctx.me_idx) >= 5));
        labels.push("Oracle (≥5 hand)".into());
    }
    if let Some(c) = Regex::new(r"\britual\s*(\d+)").unwrap().captures(low) {
        let n = c[1].parse::<usize>().unwrap_or(3);
        checks.push(Arc::new(move |ctx| ctx.ritual_count(ctx.me_idx) >= n));
        labels.push(format!("Ritual {} ({}+ G1 in drop)", n, n));
    }
    if Regex::new(r"\bunite\b").unwrap().is_match(low) {
        checks.push(Arc::new(|ctx| ctx.called_this_turn(ctx.me_idx) >= 2));
        labels.push("Unite (called 2+ this turn)".into());
    }
    if Regex::new(r"\bdarkness\b").unwrap().is_match(low) {
        checks.push(Arc::new(|ctx| ctx.darkness_active(ctx.me_idx)));
        labels.push("Darkness (card put to soul this turn)".into());
    }
    if let Some(c) = Regex::new(r"\bthunderstrike\s*(\d+)").unwrap().captures(low) {
        let n = c[1].parse::<usize>().unwrap_or(1);
        checks.push(Arc::new(move |ctx| ctx.bind_len(ctx.opp_idx) >= n));
        labels.push(format!("Thunderstrike {} ({}+ opp bind)", n, n));
    }
    if low.contains("dark device") {
        checks.push(Arc::new(|ctx| ctx.dark_device_active()));
        labels.push("Dark Device (no standing opp in column)".into());
    }
    if Regex::new(r"\bpowerful\b").unwrap().is_match(low) {
        checks.push(Arc::new(|ctx| ctx.soul_len(ctx.me_idx) == 0));
        labels.push("Powerful (0 cards in soul)".into());
    }
    if low.contains("shinken hissatsu") {
        checks.push(Arc::new(|ctx| ctx.lb(3)));
        labels.push("Shinken Hissatsu (3+ dmg)".into());
    }
    if low.contains("version up") {
        checks.push(Arc::new(|ctx| ctx.persona_rode_this_turn(ctx.me_idx) || ctx.lb(4)));
        labels.push("Version Up (Persona Ride or 4+ dmg)".into());
    }

    // --- Turn / timing context ---
    if low.contains("during your turn") || low.contains("if it is your turn") {
        checks.push(Arc::new(|ctx| ctx.my_turn()));
        labels.push("During your turn".into());
        covered_if_clauses.push("if it is your turn".into());
    }
    if low.contains("during your opponent's turn") || low.contains("if it is your opponent's turn") {
        checks.push(Arc::new(|ctx| ctx.opp_turn()));
        labels.push("During opponent's turn".into());
        covered_if_clauses.push("if it is your opponent's turn".into());
    }
    if low.contains("if you went second") {
        checks.push(Arc::new(|ctx| ctx.went_second()));
        labels.push("Went second".into());
        covered_if_clauses.push("if you went second".into());
    }
    if low.contains("if you went first") {
        checks.push(Arc::new(|ctx| !ctx.went_second()));
        labels.push("Went first".into());
        covered_if_clauses.push("if you went first".into());
    }

    // --- Vanguard grade & name checks ---
    if let Some(c) = Regex::new(r"if your vanguard is a? ?grade (\d+) or greater").unwrap().captures(low) {
        let g = c[1].parse::<i32>().unwrap_or(3);
        checks.push(Arc::new(move |ctx| ctx.vg_grade(ctx.me_idx) >= g));
        labels.push(format!("Your VG is G{}+", g));
        covered_if_clauses.push(c[0].to_string());
    } else if let Some(c) = Regex::new(r"if your vanguard is a? ?grade (\d+)").unwrap().captures(low) {
        let g = c[1].parse::<i32>().unwrap_or(3);
        checks.push(Arc::new(move |ctx| ctx.vg_grade(ctx.me_idx) == g));
        labels.push(format!("Your VG is G{}", g));
        covered_if_clauses.push(c[0].to_string());
    }
    if let Some(c) = Regex::new(r"if your opponent's vanguard is a? ?grade (\d+) or greater").unwrap().captures(low) {
        let g = c[1].parse::<i32>().unwrap_or(3);
        checks.push(Arc::new(move |ctx| ctx.vg_grade(ctx.opp_idx) >= g));
        labels.push(format!("Opp VG is G{}+", g));
        covered_if_clauses.push(c[0].to_string());
    }
    if let Some(c) = Regex::new(r#"if (?:you have a vanguard with|your vanguard has) "([^"]+)" in its card name"#).unwrap().captures(orig) {
        let name = c[1].to_string();
        let name_cmp = name.to_lowercase();
        checks.push(Arc::new(move |ctx| ctx.vg_name_has(ctx.me_idx, &name_cmp)));
        labels.push(format!("VG name contains \"{}\"", name));
        covered_if_clauses.push(c[0].to_lowercase());
    } else if let Some(c) = Regex::new(r#"if your vanguard is "([^"]+)""#).unwrap().captures(orig) {
        let name = c[1].to_string();
        let name_cmp = name.to_lowercase();
        checks.push(Arc::new(move |ctx| ctx.vg_name_is(ctx.me_idx, &name_cmp)));
        labels.push(format!("VG is \"{}\"", name));
        covered_if_clauses.push(c[0].to_lowercase());
    }
    if let Some(c) = Regex::new(r#"if you have a rear-guard with "([^"]+)" in its card name"#).unwrap().captures(orig) {
        let name = c[1].to_string();
        let name_cmp = name.to_lowercase();
        checks.push(Arc::new(move |ctx| ctx.rg_name_has(ctx.me_idx, &name_cmp)));
        labels.push(format!("RG name contains \"{}\"", name));
        covered_if_clauses.push(c[0].to_lowercase());
    }

    // --- Resource / zone count checks ---
    if let Some(c) = Regex::new(r"if you have (\w+) or more damage").unwrap().captures(low) {
        if let Some(n) = parse_num(&c[1]) {
            checks.push(Arc::new(move |ctx| ctx.lb(n)));
            labels.push(format!("{}+ damage", n));
            covered_if_clauses.push(c[0].to_string());
        }
    }
    if let Some(c) = Regex::new(r"if your opponent has (\w+) or more damage").unwrap().captures(low) {
        if let Some(n) = parse_num(&c[1]) {
            checks.push(Arc::new(move |ctx| ctx.damage_len(ctx.opp_idx) >= n));
            labels.push(format!("Opp has {}+ damage", n));
            covered_if_clauses.push(c[0].to_string());
        }
    }
    if let Some(c) = Regex::new(r"if you have (\w+) or less damage").unwrap().captures(low) {
        if let Some(n) = parse_num(&c[1]) {
            checks.push(Arc::new(move |ctx| ctx.damage_len(ctx.me_idx) <= n));
            labels.push(format!("≤{} damage", n));
            covered_if_clauses.push(c[0].to_string());
        }
    }
    if let Some(c) = Regex::new(r"if you have (\w+) or more cards in your (soul|hand|drop|order zone|bind zone)").unwrap().captures(low) {
        if let Some(n) = parse_num(&c[1]) {
            let z = c[2].to_string();
            checks.push(Arc::new(move |ctx| match z.as_str() {
                "soul" => ctx.soul_len(ctx.me_idx) >= n,
                "hand" => ctx.hand_len(ctx.me_idx) >= n,
                "drop" => ctx.drop_len(ctx.me_idx) >= n,
                "order zone" => ctx.order_len(ctx.me_idx) >= n,
                "bind zone" => ctx.bind_len(ctx.me_idx) >= n,
                _ => false,
            }));
            labels.push(format!("{}+ in {}", n, &c[2]));
            covered_if_clauses.push(c[0].to_string());
        }
    }
    if low.contains("if you have no cards in your hand") {
        checks.push(Arc::new(|ctx| ctx.hand_len(ctx.me_idx) == 0));
        labels.push("0 cards in hand".into());
        covered_if_clauses.push("if you have no cards in your hand".into());
    }
    if let Some(c) = Regex::new(r"if you have (\w+) or more other rear-guards").unwrap().captures(low) {
        if let Some(n) = parse_num(&c[1]) {
            checks.push(Arc::new(move |ctx| ctx.units(ctx.me_idx, "RC").into_iter().filter(|&u| u != ctx.card_uid).count() >= n));
            labels.push(format!("{}+ other RGs", n));
            covered_if_clauses.push(c[0].to_string());
        }
    } else if let Some(c) = Regex::new(r"if you have (\w+) or more rear-guards").unwrap().captures(low) {
        if let Some(n) = parse_num(&c[1]) {
            checks.push(Arc::new(move |ctx| ctx.units(ctx.me_idx, "RC").len() >= n));
            labels.push(format!("{}+ RGs", n));
            covered_if_clauses.push(c[0].to_string());
        }
    }
    if let Some(c) = Regex::new(r"if your opponent has (\w+) or more rear-guards").unwrap().captures(low) {
        if let Some(n) = parse_num(&c[1]) {
            checks.push(Arc::new(move |ctx| ctx.units(ctx.opp_idx, "RC").len() >= n));
            labels.push(format!("Opp has {}+ RGs", n));
            covered_if_clauses.push(c[0].to_string());
        }
    }

    // --- Position / Battle / Turn-action checks ---
    if low.contains("if this unit is in the front row") {
        checks.push(Arc::new(|ctx| ctx.is_front(ctx.card_uid)));
        labels.push("In front row".into());
        covered_if_clauses.push("if this unit is in the front row".into());
    }
    if low.contains("if this unit is in the back row") {
        checks.push(Arc::new(|ctx| ctx.is_in_back_row(ctx.card_uid)));
        labels.push("In back row".into());
        covered_if_clauses.push("if this unit is in the back row".into());
    }
    if low.contains("if this unit is boosted") {
        checks.push(Arc::new(|ctx| ctx.is_boosted(ctx.card_uid)));
        labels.push("This unit is boosted".into());
        covered_if_clauses.push("if this unit is boosted".into());
    }
    if low.contains("if this unit is attacking a vanguard") || low.contains("if the attacked unit is a vanguard") {
        checks.push(Arc::new(|ctx| ctx.attacking_vanguard()));
        labels.push("Attacking a vanguard".into());
        covered_if_clauses.push("if this unit is attacking a vanguard".into());
        covered_if_clauses.push("if the attacked unit is a vanguard".into());
    }
    if low.contains("if you have a g unit on your vanguard circle") {
        checks.push(Arc::new(|ctx| ctx.vg_is_g_unit()));
        labels.push("G unit on (VC)".into());
        covered_if_clauses.push("if you have a g unit on your vanguard circle".into());
    }
    if low.contains("if you have a face up g guardian in your g zone") {
        checks.push(Arc::new(|ctx| ctx.has_faceup_gguard()));
        labels.push("Face-up G Guardian in G zone".into());
        covered_if_clauses.push("if you have a face up g guardian in your g zone".into());
    }
    if low.contains("if you persona rode this turn") {
        checks.push(Arc::new(|ctx| ctx.persona_rode_this_turn(ctx.me_idx)));
        labels.push("Persona rode this turn".into());
        covered_if_clauses.push("if you persona rode this turn".into());
    }
    if low.contains("if you rode this turn") {
        checks.push(Arc::new(|ctx| ctx.rode_this_turn(ctx.me_idx)));
        labels.push("Rode this turn".into());
        covered_if_clauses.push("if you rode this turn".into());
    }
    if low.contains("if you strode this turn") {
        checks.push(Arc::new(|ctx| ctx.strode_this_turn(ctx.me_idx)));
        labels.push("Strode this turn".into());
        covered_if_clauses.push("if you strode this turn".into());
    }
    if low.contains("if you have a set order in your order zone") {
        checks.push(Arc::new(|ctx| ctx.order_len(ctx.me_idx) > 0));
        labels.push("Set order in order zone".into());
        covered_if_clauses.push("if you have a set order in your order zone".into());
    }

    // --- Detect ANY remaining unrecognized `if <clause>,` ---
    // This prevents FALSE POSITIVES: if a card has a rule condition we don't model yet,
    // we flag it as `unparsed_condition` so the UI shows CHECK COND instead of falsely glowing!
    let mut unparsed: Option<String> = None;
    let re_if = Regex::new(r"(?i)\bif\s+[^,.;]+").unwrap();
    for m in re_if.find_iter(orig) {
        let clause_orig = m.as_str().trim();
        let clause_low = clause_orig.to_lowercase();
        // Skip effect-outcome forks like "if you do", "if it is", "if no card was"
        if clause_low.starts_with("if you do")
            || clause_low.starts_with("if it ")
            || clause_low.starts_with("if a card")
            || clause_low.starts_with("if you put")
            || clause_low.starts_with("if you chose")
            || clause_low.starts_with("if you called")
            || clause_low.starts_with("if you discarded")
            || clause_low.starts_with("if you retired")
            || clause_low.starts_with("if you searched")
            || clause_low.starts_with("if that ")
            || clause_low.starts_with("if they ")
            || clause_low.starts_with("if no ")
            || clause_low.starts_with("if this attack")
        {
            continue;
        }
        let is_covered = covered_if_clauses.iter().any(|cov| clause_low.starts_with(cov) || cov.starts_with(&clause_low));
        if !is_covered {
            unparsed = Some(clause_orig.to_string());
            break;
        }
    }

    let cond_fn: Option<CondFn> = if checks.is_empty() {
        None
    } else {
        Some(Arc::new(move |ctx: &AbilityCtx| checks.iter().all(|f| f(ctx))))
    };
    let cond_label = if labels.is_empty() {
        None
    } else {
        Some(labels.join(" • "))
    };
    (cond_fn, cond_label, unparsed)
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
                Step::Draw(n) => ctx.draw(*n),
                Step::SoulCharge(n) => ctx.soul_charge(*n),
                Step::CounterCharge(n) => ctx.counter_charge(*n),
                Step::EnergyCharge(n) => ctx.energy_charge(*n),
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
                Step::RestrictGuard(g) => ctx.restrict_guard(*g),
                Step::LookTop { count, max, to_call, max_grade } => ctx.look_top(*count, *max, *to_call, *max_grade),
                Step::Search { max, to_call, max_grade } => ctx.search_deck(*max, *to_call, *max_grade),
                Step::CallFromZone { zone, max, upto } => ctx.call_from_zone(zone, if *upto { 0 } else { 1 }, *max),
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

pub fn compile_order_conditions(text: &str) -> (Option<CondFn>, Option<String>, Option<String>) {
    let norm = normalize(text);
    parse_conditions(&norm, &norm.to_lowercase())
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
    let orig = body.trim();
    let mut low = orig.to_lowercase();
    let mut zones = Vec::new();
    let mut once = false;
    let mut once_per_game = false;
    let divine_skill = low.contains("divine skill");
    let unique_skill = low.contains("unique skill");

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
    if low.contains("[1/game]") {
        once_per_game = true;
        low = low.replace("[1/game]", "");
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

    // Parse ALL rule conditions + capture any unparsed `if ...` clause
    let (condition, condition_label, unparsed_condition) = parse_conditions(orig, &low);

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
                    once_per_game,
                    divine_skill,
                    unique_skill,
                    any: false,
                    optional: false,
                    cost: None,
                    text: body.to_string(),
                    condition_label,
                    unparsed_condition: unparsed_condition.clone(),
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
                    once_per_game,
                    divine_skill,
                    unique_skill,
                    any: false,
                    optional: false,
                    cost: None,
                    text: body.to_string(),
                    condition_label,
                    unparsed_condition: unparsed_condition.clone(),
                    manual_note: None,
                    filter: None,
                    condition,
                    cont_self: Some(mods),
                    cont_aura: None,
                    effect: None,
                }
            };
            if let Some(ref uc) = unparsed_condition {
                return (Some(ab), "partial", Some(format!("unverified condition: {}", uc)));
            }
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
    let partial = manual_note.is_some() || unparsed_condition.is_some();
    let effect = make_effect(steps, manual_note.clone());

    let ab = AbilityDef {
        kind,
        on,
        zones: if zones.is_empty() { vec!["VC".into(), "RC".into()] } else { zones },
        timing: "main".into(),
        once,
        once_per_game,
        divine_skill,
        unique_skill,
        any,
        optional: partial || cost.is_some(),
        cost,
        text: body.to_string(),
        condition_label,
        unparsed_condition: unparsed_condition.clone(),
        manual_note: manual_note.clone(),
        filter: None,
        condition,
        cont_self: None,
        cont_aura: None,
        effect: Some(effect),
    };

    if let Some(ref uc) = unparsed_condition {
        (Some(ab), "partial", Some(format!("unverified condition: {}", uc)))
    } else if partial {
        (Some(ab), "partial", manual_note.map(|m| format!("finish by hand: {}", m)))
    } else {
        (Some(ab), "full", None)
    }
}
