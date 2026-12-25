use crate::cards::{AbilityDef, AbilityEffect, AbilityKind, CardType, Duration, Format, GiftType, OrderSubtype, StatMods, TriggerType};
use crate::engine::bot::Stage;
use crate::engine::ctx::AbilityCtx;
use crate::engine::payment::For;
use crate::engine::protocol::{AnimEvent, DecisionKind, DecisionOption, DecisionRequest};
use crate::engine::watcher;
use crate::engine::state::{back_of, circle_name, is_front_circle, BattleState, EngineStop, EventData, GameState, GiftMarker};
use rand::Rng;

/// "Guard +15000: Let's go, Take-Mikazuchi!": the shield stands in front, where no button cuts it off.
fn guard_label(what: &str, shield: i64, name: &str) -> String { format!("{what} +{shield}: {name}") }

/// What has to be paid so that a card can [Stride].
enum StrideCost {
    Nothing,
    /// cards whose grades add up to this
    Grades(i32),
    /// one card like this
    Card(crate::cards::effects::CardFilter),
}

impl StrideCost {
    fn words(&self) -> String {
        match self {
            StrideCost::Nothing => "no cost".into(),
            StrideCost::Grades(n) => format!("discard cards, total grade {}+", n),
            StrideCost::Card(f) => format!("discard a {}", f.describe()),
        }
    }
}

/// The words for "you may have the cards you discard get grade +3. If you do, bind those cards".
fn bind_words(cost: &StrideCost, n: i32) -> String { format!("{}: each card gets grade +{} and is bound", cost.words(), n) }

/// The words of another way to pay for a [Stride].
fn way_words(cost: &crate::cards::Cost) -> String {
    let words = cost.display_text();
    if words == crate::cards::Cost::default().display_text() { "no cost".into() } else { words }
}

/// Nations that count as the same one (supplement B): the name of today, and the one of the older cards.
const NATIONS: &[(&str, &str)] = &[("keter sanctuary", "united sanctuary"), ("dragon empire", "dragon empire"), ("brandt gate", "star gate"), ("dark states", "dark zone"),
    ("stoicheia", "zoo"), ("stoicheia", "magallanica"), ("lyrical monasterio", "magallanica")];

impl GameState {
    pub fn run(&mut self) -> Result<(), EngineStop> {
        self.setup()?;
        loop {
            self.take_turn()?;
        }
    }

    pub fn setup(&mut self) -> Result<(), EngineStop> {
        self.phase = "setup".into();
        for p in 0..2 {
            let src = if !self.players[p].ridedeck.is_empty() {
                self.players[p].ridedeck.clone()
            } else {
                self.players[p].deck.clone()
            };
            let mut zeros: Vec<u64> = src
                .into_iter()
                .filter(|&u| self.cards.get(&u).map(|c| c.def.grade == 0 && c.def.is_unit()).unwrap_or(false))
                .collect();
            // every card once, and the usual first vanguards before the triggers
            let mut seen = std::collections::HashSet::new();
            zeros.retain(|u| seen.insert(self.cards[u].def.id.clone()));
            zeros.sort_by_key(|u| self.cards[u].def.trigger.is_some());
            // an unfinished deck without a grade 0 still starts with something
            let zeros = if zeros.is_empty() {
                let mut all = self.players[p].deck.clone();
                all.sort_by_key(|u| self.cards.get(u).map(|c| (!c.def.is_unit(), c.def.grade)));
                all.truncate(1);
                all
            } else { zeros };
            if zeros.is_empty() { return Err(EngineStop::Quit); }
            let starter = self.players[p].starter.as_ref().and_then(|id| zeros.iter().copied().find(|u| self.cards[u].def.id == *id));
            let fv = if let Some(u) = starter {
                u
            } else if zeros.len() == 1 || !self.players[p].ridedeck.is_empty() {
                zeros[0]
            } else {
                self.choose_one(p, "Choose your first vanguard", &zeros)?.unwrap_or(zeros[0])
            };
            self.move_card(fv, "field", Some("VC"), Some(false), false, false, false);
            for u in self.players[p].ridedeck.clone() {
                if let Some(c) = self.cards.get_mut(&u) { c.face_up = false; }
            }
            for u in self.players[p].gzone.clone() {
                if let Some(c) = self.cards.get_mut(&u) { c.face_up = false; }
            }
            self.shuffle(p);
            if self.format == Format::Standard {
                let crest = self.new_card("ENERGY_GENERATOR", p, "crest");
                if let Some(c) = self.cards.get_mut(&crest) { c.face_up = true; }
            }
        }

        let coin = self.rng.gen_range(0..2);
        let (ans, _) = self.ask(DecisionRequest {
            seq: 0,
            kind: DecisionKind::Select,
            player: coin,
            phase: "setup".into(),
            prompt: "You won the coin toss! Go first or second?".into(),
            options: vec![
                DecisionOption { value: 1, ..DecisionOption::simple("select", "Go first") },
                DecisionOption { value: 2, ..DecisionOption::simple("select", "Go second") },
            ],
            min: 1,
            max: 1,
            standby: false,
            source_uid: None,
            is_circle_choice: false,
            error: None,
        })?;
        let first_p = if ans.first().copied() == Some(0) { coin } else { 1 - coin };
        self.turn_player = first_p;
        self.first_player = first_p;
        self.players[first_p].went_first = true;
        let fname = self.players[first_p].name.clone();
        self.log(format!("{} goes first!", fname));

        for p in 0..2 {
            self.draw(p, 5);
        }
        self.wait_brief(280);

        for p in [first_p, 1 - first_p] {
            let hand = self.players[p].hand.clone();
            let back = self.choose_cards(p, "Mulligan: choose cards to return to bottom of deck", &hand, 0, hand.len())?;
            if !back.is_empty() {
                let k = back.len();
                for u in back {
                    self.move_card(u, "deck", None, Some(false), true, false, false);
                }
                self.draw(p, k);
                self.shuffle(p);
                let pname = self.players[p].name.clone();
                self.log(format!("{} redraws {}.", pname, k));
            }
        }

        for p in 0..2 {
            if let Some(vg) = self.vanguard(p) {
                let name = if let Some(c) = self.cards.get_mut(&vg) {
                    c.face_up = true;
                    c.def.name.clone()
                } else {
                    String::new()
                };
                let pname = self.players[p].name.clone();
                self.log(format!("{} stands up with {}!", pname, name));
            }
        }
        self.push_anim(AnimEvent::Banner {
            title: "STAND UP, VANGUARD!".into(),
            subtitle: format!("{} goes first ({})", fname, self.format.label()),
            color: [255, 200, 60],
            duration: 1.8,
        });
        self.wait_brief(550);

        self.emit(EventData { name: "game_start".into(), ..Default::default() });
        self.check_timing()?;
        self.flush(None);
        Ok(())
    }

    pub fn take_turn(&mut self) -> Result<(), EngineStop> { self.go_on(Stage::Start) }

    /// The turn from this point on. At each of these points the table alone says how it goes on,
    /// so that the bot can play a turn to its end on a copy.
    pub fn go_on(&mut self, from: Stage) -> Result<(), EngineStop> {
        let p = self.turn_player;
        let pname = self.players[p].name.clone();
        if from == Stage::Start { self.begin_turn(p)?; }
        let (no_ride, no_main) = self.extra.as_ref().map_or((false, false), |t| (t.no_ride_phase, t.no_main_phase));
        if from <= Stage::Ride && !no_ride { self.ride_step(p)?; }
        if from <= Stage::Stride && !no_ride { self.stride_step(p)?; }
        if from < Stage::Main && !no_main {
            self.phase = "main".into();
            self.emit(EventData { name: "main_phase".into(), player: Some(p), ..Default::default() });
            // "at the beginning of the main phase, [Stride] this card on your (VC)"
            if let Some(u) = self.extra.as_mut().and_then(|t| t.stride.take()) {
                if self.players[p].gzone.contains(&u) && self.may_stride(p, u) { self.stride_on(p, u); }
            }
            self.check_timing()?;
        }
        if from <= Stage::Main && !no_main { self.main_step(p, &pname)?; }
        if from < Stage::Battle { self.phase = "battle".into(); }
        if self.turn > 1 { self.battle_step(p, from == Stage::Battle)?; } else { self.log("First player cannot attack on turn 1."); }
        // "you perform an additional battle phase after this turn's original battle phase"
        while self.players[p].fight_used.remove("turn:battle_phase") {
            self.log(format!("{} has an additional battle phase.", pname));
            self.battle_step(p, false)?;
        }

        // END PHASE
        self.phase = "end".into();
        self.end_phase(p)?;
        self.last_turn[p] = std::sync::Arc::new(std::mem::take(&mut self.past));
        // additional turns come right after this one, the last one added first, and then the usual one (18.2)
        if self.extra.is_none() { self.usual_next = 1 - p; }
        self.extra = self.extra_turns.pop();
        self.turn_player = self.extra.as_ref().map_or(self.usual_next, |t| t.who);
        Ok(())
    }

    /// Stand, draw and G Assist, up to the ride step.
    pub fn begin_turn(&mut self, p: usize) -> Result<(), EngineStop> {
        self.mark(Stage::Start);
        self.turn += 1;
        self.battles = 0;
        self.act_uses.clear();
        self.past.clear();
        self.chosen_by.clear();
        self.players[p].orders_played = 0;
        self.players[p].persona_ride = false;
        self.players[p].rode_this_turn = false;
        self.players[p].strode = false;
        self.players[p].vg_grade_at_start = self.vanguard(p).map(|u| self.grade_of(u)).unwrap_or(0);
        let pname = self.players[p].name.clone();
        let more = self.extra.is_some();
        self.log(format!("=== Turn {}: {}{} ===", self.turn, pname, if more { " (additional turn)" } else { "" }));
        if let Some(t) = &self.extra {
            let (gets, no_ride) = (t.gets.clone(), t.no_ride);
            if let Some((u, mods)) = gets { if self.zone_of(u) == "VC" || self.zone_of(u) == "RC" { self.add_mods(u, &mods, Duration::Turn); } }
            if no_ride { self.players[p].no_ride.push((Default::default(), Duration::Turn)); }
        }

        // STAND PHASE
        self.phase = "stand".into();
        self.push_anim(AnimEvent::Banner {
            title: format!("TURN {} — {}", self.turn, pname.to_uppercase()),
            subtitle: if more { "Additional turn".into() } else { "Stand & Draw Phase".into() },
            color: if p == 0 { [80, 190, 255] } else { [255, 110, 110] },
            duration: 1.1,
        });
        self.emit(EventData { name: "turn_start".into(), player: Some(p), ..Default::default() });
        self.check_timing()?;
        self.stand_all(p);
        for u in self.players[p].order.clone() {
            if let Some(c) = self.cards.get_mut(&u) { c.rest = false; }
        }
        self.check_timing()?;

        // DRAW PHASE
        self.phase = "draw".into();
        self.emit(EventData { name: "draw_phase".into(), player: Some(p), ..Default::default() });
        self.check_timing()?;
        self.draw(p, 1);
        self.wait_brief(250);
        self.check_timing()?;
        if self.players[p].ridedeck.is_empty() && self.format == Format::Premium {
            self.g_assist(p)?;
        }
        if self.extra.as_ref().is_some_and(|t| t.no_ride_phase) { return Ok(()); }

        // RIDE PHASE
        self.phase = "ride".into();
        self.emit(EventData { name: "ride_phase".into(), player: Some(p), ..Default::default() });
        self.check_timing()
    }

    fn ride_step(&mut self, p: usize) -> Result<(), EngineStop> {
        if !self.ride_options(p).is_empty() {
            let (opt, _) = self.ask_action(p, "Ride Step: ride a unit", |g| {
                let mut r = g.ride_options(p);
                r.push(DecisionOption::simple("skip", "Don't ride"));
                r
            }, "ride")?;
            if opt.kind == "rideDeck" {
                let card = opt.card_uid.unwrap();
                let hand = self.spare_hand(p);
                let name = self.cards.get(&card).map(|c| crate::cards::effects::low(&c.def.name)).unwrap_or_default();
                let pay = if self.side_flag(p, &format!("@free_ride:{}", name)) { 0 } else { 1 };
                // "you can ride with [Soul-Blast 1] instead"
                let mut paid = pay == 0;
                let ways = if paid { Vec::new() } else { self.ride_pays(p, card) };
                let last = ways.len();
                for (i, (src, cost)) in ways.into_iter().enumerate() {
                    if paid || !self.can_pay(p, src, &cost) { continue; }
                    let must = hand.is_empty() && i + 1 == last;
                    if must || self.ask_yesno(p, &format!("Ride deck cost: {} instead of discarding a card?", cost.display_text()), Some(src))? {
                        self.pay_cost(p, src, &cost)?;
                        paid = true;
                    }
                }
                let disc = if paid || hand.is_empty() { Vec::new() } else { self.choose_cards(p, "Ride deck cost: discard 1 card", &hand, 1, 1)? };
                for u in disc {
                    self.discard_for(u, "ride", Some(card));
                }
                self.ride_unit(p, card, false)?;
                self.players[p].rode_this_turn = true;
            } else if opt.kind == "ride" {
                let card = opt.card_uid.unwrap();
                self.ride_unit(p, card, false)?;
                self.players[p].rode_this_turn = true;
            }
            self.check_timing()?;
        }
        Ok(())
    }

    /// Premium only.
    fn stride_step(&mut self, p: usize) -> Result<(), EngineStop> {
        if !self.stride_options(p).is_empty() {
            let (opt, _) = self.ask_action(p, "Stride Step: Stride a G unit", |g| {
                let mut r = g.stride_options(p);
                r.push(DecisionOption::simple("skip", "Don't stride"));
                r
            }, "stride")?;
            if opt.kind == "stride" {
                self.do_stride(p, opt.card_uid.unwrap())?;
                self.check_timing()?;
            }
        }
        Ok(())
    }

    fn main_step(&mut self, p: usize, pname: &str) -> Result<(), EngineStop> {
        let mut steps = 0;
        loop {
            steps += 1;
            #[cfg(test)]
            if steps > 250 { panic!("main phase never ends: {:#?}", self.log_lines.iter().rev().take(6).collect::<Vec<_>>()); }
            // a bot that keeps going in circles moves on
            let (opt, hint) = if steps > 300 && self.is_bot(p) { break } else { self.ask_action(p, "Main Phase", |g| g.main_options(p), "main")? };
            match opt.kind.as_str() {
                "end" => break,
                "call" => {
                    let c_uid = opt.card_uid.unwrap();
                    let circle = self.pick_circle(p, &opt, hint)?;
                    if let Some(Some(k)) = self.cards.get(&c_uid).and_then(|c| c.def.rules.call_cost.clone()) { self.pay_cost(p, c_uid, &k)?; }
                    self.call_unit(p, c_uid, &circle, false);
                }
                "move" => {
                    if let Some((a, b)) = opt.cols {
                        let ua = self.players[p].circles.remove(&a);
                        let ub = self.players[p].circles.remove(&b);
                        if let Some(u) = ub {
                            self.players[p].circles.insert(a.clone(), u);
                            if let Some(c) = self.cards.get_mut(&u) { c.circle = Some(a.clone()); }
                        }
                        if let Some(u) = ua {
                            self.players[p].circles.insert(b.clone(), u);
                            if let Some(c) = self.cards.get_mut(&u) { c.circle = Some(b.clone()); }
                        }
                        self.log(format!("{} swaps {} <-> {}.", pname, a, b));
                    }
                }
                "dress" => self.do_dress(p, opt.card_uid.unwrap())?,
                "order" => {
                    let u = opt.card_uid.unwrap();
                    if self.can_play_order(p, u, false) { self.play_order(p, u)?; }
                }
                "act" => {
                    self.activate_ability(p, opt.card_uid.unwrap(), opt.ai_idx.unwrap_or(0))?;
                }
                _ => {}
            }
            self.check_timing()?;
        }
        self.play_timing = None;
        Ok(())
    }

    /// `resumed`: this is a copy of the match that goes on with the choice of the next attacker.
    fn battle_step(&mut self, p: usize, resumed: bool) -> Result<(), EngineStop> {
        if !resumed {
            self.emit(EventData { name: "battle_phase".into(), player: Some(p), ..Default::default() });
            self.check_timing()?;
        }
        let attackers = |g: &GameState| g.attack_options(p).iter().filter_map(|o| o.card_uid).collect::<Vec<u64>>();
        loop {
            // where no attack is possible, there is no attack step (10.3.2)
            let could = attackers(self);
            if could.is_empty() { return Ok(()); }
            let (opt, _) = self.ask_action(p, "Battle Phase: choose an attacker", |g| {
                let mut r = g.attack_options(p);
                r.push(DecisionOption::simple("end", "End Battle Phase"));
                r
            }, "battle")?;
            if opt.kind == "end" { return Ok(()); }
            let mut attacker = opt.card_uid.unwrap();
            // the attack step begins with the decision to attack, and the unit is chosen after what
            // happens at its beginning (10.3.1.4, 10.4.1.2, 10.4.1.3)
            self.emit(EventData { name: "attack_step".into(), player: Some(p), ..Default::default() });
            if !self.pending.is_empty() {
                self.check_timing()?;
                let can = attackers(self);
                if can.is_empty() { return Ok(()); }
                if can != could {
                    let (opt, _) = self.ask_action(p, "Attack Step: choose the attacking unit", |g| {
                        let mut r = g.attack_options(p);
                        // (a player may have moved the last one by hand)
                        if r.is_empty() { r.push(DecisionOption::simple("end", "End Battle Phase")); }
                        r
                    }, "attack")?;
                    let Some(u) = opt.card_uid else { return Ok(()); };
                    attacker = u;
                }
            }
            self.do_battle(p, attacker)?;
        }
    }

    fn ask_action<F>(&mut self, pidx: usize, prompt: &str, build_opts: F, phase: &str) -> Result<(DecisionOption, Option<String>), EngineStop>
    where
        F: Fn(&GameState) -> Vec<DecisionOption>,
    {
        loop {
            if let Some(stage) = Stage::of(phase) { self.mark(stage); }
            // the main phase and the guard step are where abilities and orders can be used (9.9.2, 10.5.1.2)
            self.play_timing = match phase { "main" => Some((pidx, "main")), "guard" => Some((pidx, "guard")), _ => None };
            let opts = build_opts(self);
            let (idxs, circle) = self.ask(DecisionRequest {
                seq: 0,
                kind: DecisionKind::Action,
                player: pidx,
                phase: phase.into(),
                prompt: prompt.into(),
                options: opts.clone(),
                min: 1,
                max: 1,
                standby: false,
                source_uid: None,
                is_circle_choice: false,
                error: None,
            })?;
            if let Some(&i) = idxs.first() {
                if i == usize::MAX {
                    // something was done by hand: what that sets off comes before the next choice (11.6.2.1)
                    self.play_timing = None;
                    self.check_timing()?;
                    continue;
                }
                // an ability or an order is checked once more when it starts, and the timing ends there
                if !matches!(opts[i].kind.as_str(), "act" | "order" | "blitz") { self.play_timing = None; }
                return Ok((opts[i].clone(), circle));
            }
        }
    }

    fn pick_circle(&mut self, pidx: usize, opt: &DecisionOption, hint: Option<String>) -> Result<String, EngineStop> {
        if let Some(h) = hint {
            if opt.circles.contains(&h) {
                return Ok(h);
            }
        }
        if opt.circles.len() == 1 {
            return Ok(opt.circles[0].clone());
        }
        let items = self.circle_items(pidx, &opt.circles);
        let cname = opt.card_uid.and_then(|u| self.cards.get(&u)).map(|c| c.def.name.clone()).unwrap_or_default();
        let (idxs, _) = self.ask(DecisionRequest {
            seq: 0,
            kind: DecisionKind::Select,
            player: pidx,
            phase: self.phase.clone(),
            prompt: format!("Call {} to which circle?", cname),
            options: items.clone(),
            min: 1,
            max: 1,
            standby: false,
            source_uid: opt.card_uid,
            is_circle_choice: true,
            error: None,
        })?;
        Ok(items[idxs[0]].circle.clone().unwrap_or_else(|| "FL".into()))
    }

    pub fn call_unit(&mut self, pidx: usize, uid: u64, circle: &str, superior: bool) {
        if self.zone_of(uid) == crate::engine::state::GONE { return; }
        let mut over = None;
        if let Some(occ) = self.players[pidx].circles.get(circle).copied() {
            let token = self.cards.get(&occ).filter(|c| c.def.pseudo.as_deref() == Some("token")).map(|c| crate::cards::effects::low(&c.def.name));
            over = Some(crate::engine::state::Over { uid: occ, token, power: self.power_of(occ, true) });
            self.retire_unit(occ);
        }
        let from = self.zone_tag(uid);
        self.did_now(pidx, "called");
        self.move_card(uid, "field", Some(circle), Some(true), false, false, false);
        let pname = self.players[pidx].name.clone();
        let cname = self.cards.get(&uid).map(|c| c.def.name.clone()).unwrap_or_default();
        self.log(format!("{} calls {} to {}.", pname, cname, circle_name(circle)));
        self.emit(EventData { name: "placed".into(), card: Some(uid), by: Some("call".into()), from: Some(from.clone()), over: over.clone(), ..Default::default() });
        if over.is_some() { self.emit(EventData { name: "covered".into(), card: Some(uid), by: Some("call".into()), from: Some(from.clone()), over, ..Default::default() }); }
        self.emit(EventData { name: "called".into(), card: Some(uid), from: Some(from), ..Default::default() });
        let _ = superior;
    }

    pub fn ride_unit(&mut self, pidx: usize, uid: u64, superior: bool) -> Result<(), EngineStop> {
        let prev = self.players[pidx].circles.get("VC").copied();
        let from_zone = self.cards.get(&uid).map(|c| c.zone.clone()).unwrap_or_default();
        let persona = if !superior && !self.players[pidx].fight_used.contains("turn:no_persona") {
            if let (Some(pu), Some(cu)) = (prev.and_then(|x| self.cards.get(&x)), self.cards.get(&uid)) {
                from_zone == "hand" && cu.def.persona && (pu.def.persona && cu.def.name == pu.def.name || self.also_called(pu.uid, &cu.def.name))
                    || cu.def.rules.persona_from.iter().any(|f| f.matches(self, uid, prev.unwrap_or(0)))
                    || from_zone == "hand" && pu.def.rules.persona_by.iter().any(|f| f.matches(self, pu.uid, uid))
            } else {
                false
            }
        } else {
            false
        };

        self.players[pidx].heart_mate = None;
        let by_was = prev.map(|u| self.traces(u)).unwrap_or_default();
        // riding over a Legion puts both units into the soul
        if let Some(m) = self.players[pidx].mate {
            self.move_card(m, "soul", None, Some(true), false, false, false);
        }
        let hearts = self.players[pidx].hearts.clone();
        for h in hearts {
            if let Some(c) = self.cards.get_mut(&h) { c.heart = false; }
            self.move_card(h, "soul", None, Some(true), false, false, false);
        }
        if let Some(p_uid) = prev {
            self.players[pidx].circles.remove("VC");
            let is_g = self.cards.get(&p_uid).map(|c| c.def.card_type == CardType::G).unwrap_or(false);
            if is_g {
                self.move_card(p_uid, "gzone", None, Some(true), false, false, false);
            } else {
                self.move_card(p_uid, "soul", None, Some(true), false, false, false);
            }
        }
        self.move_card(uid, "field", Some("VC"), Some(true), false, false, false);
        let (cname, gift) = self.cards.get(&uid).map(|c| (c.def.name.clone(), c.def.gift)).unwrap_or_default();
        if self.grade_of(uid) >= 3 { self.players[pidx].rode_grade3 = true; }
        self.did_now(pidx, "ride");
        if !superior { self.did_now(pidx, "normal ride"); }
        let pname = self.players[pidx].name.clone();
        self.log(format!("{} rides {}!", pname, cname));
        self.push_anim(AnimEvent::Banner {
            title: "RIDE!".into(),
            subtitle: format!("{} rides {}", pname, cname),
            color: [90, 200, 255],
            duration: 1.3,
        });
        if let Some(p_uid) = prev {
            self.note_past("rode over", p_uid, "", &uid.to_string());
            self.emit(EventData { name: "rode_upon".into(), card: Some(p_uid), by_uid: Some(uid), ..Default::default() });
        }
        self.emit(EventData { name: "ride".into(), card: Some(uid), from: Some(from_zone.clone()), ..Default::default() });
        self.emit(EventData { name: "placed".into(), card: Some(uid), by: Some("ride".into()), by_uid: prev, by_was, from: Some(from_zone), ..Default::default() });

        if persona {
            self.persona_bonus(pidx, uid);
        }
        if let Some(gt) = gift {
            self.resolve_gift(pidx, gt)?;
        }
        self.wait_brief(320);
        Ok(())
    }

    pub fn resolve_gift(&mut self, pidx: usize, clan: GiftType) -> Result<(), EngineStop> {
        if let Some(existing) = self.players[pidx].gift_clan {
            if existing != clan {
                return Ok(());
            }
        }
        self.players[pidx].gift_clan = Some(clan);
        let tier = match self.players[pidx].gift_type.get(&clan).copied() {
            Some(t) => t,
            None => {
                let (ans, _) = self.ask(DecisionRequest {
                    seq: 0,
                    kind: DecisionKind::Select,
                    player: pidx,
                    phase: self.phase.clone(),
                    prompt: format!("Imaginary Gift: {} — choose I or II", clan.label()),
                    options: vec![
                        DecisionOption::simple("select", format!("{} I", clan.label())),
                        DecisionOption::simple("select", format!("{} II", clan.label())),
                    ],
                    min: 1,
                    max: 1,
                    standby: false,
                    source_uid: None,
                    is_circle_choice: false,
                    error: None,
                })?;
                let t = if ans.first().copied() == Some(1) { 2 } else { 1 };
                self.players[pidx].gift_type.insert(clan, t);
                t
            }
        };
        let label = format!("{} {}", clan.label(), if tier == 1 { "I" } else { "II" });
        let pname = self.players[pidx].name.clone();
        self.push_anim(AnimEvent::Banner {
            title: "IMAGINARY GIFT!".into(),
            subtitle: format!("{} acquires {}", pname, label),
            color: match clan {
                GiftType::Force => [70, 170, 255],
                GiftType::Accel => [80, 235, 130],
                GiftType::Protect => [255, 220, 90],
            },
            duration: 1.5,
        });
        match clan {
            GiftType::Force if self.gift_at.is_some() => {
                let cn = self.gift_at.take().unwrap_or_else(|| "VC".into());
                self.players[pidx].markers.entry(cn.clone()).or_default().push(GiftMarker { clan, tier });
                self.log(format!("{} places {} marker on {}.", pname, label, cn));
            }
            GiftType::Force => {
                let circles = self.players[pidx].circle_list.clone();
                let items = self.marker_items(pidx, &circles);
                let (ans, _) = self.ask(DecisionRequest {
                    seq: 0,
                    kind: DecisionKind::Select,
                    player: pidx,
                    phase: self.phase.clone(),
                    prompt: format!("Imaginary Gift {}: choose a circle", label),
                    options: items.clone(),
                    min: 1,
                    max: 1,
                    standby: false,
                    source_uid: None,
                    is_circle_choice: true,
                    error: None,
                })?;
                let cn = items[ans[0]].circle.clone().unwrap_or_else(|| "VC".into());
                self.players[pidx].markers.entry(cn.clone()).or_default().push(GiftMarker { clan, tier });
                self.log(format!("{} places {} marker on {}.", pname, label, cn));
            }
            GiftType::Accel => {
                self.players[pidx].accel_count += 1;
                let cn = format!("A{}", self.players[pidx].accel_count);
                self.players[pidx].circle_list.push(cn.clone());
                self.players[pidx].markers.entry(cn.clone()).or_default().push(GiftMarker { clan, tier });
                self.log(format!("{} gains Accel circle {} ({}).", pname, cn, label));
                if tier == 2 {
                    self.draw(pidx, 1);
                }
            }
            GiftType::Protect => {
                if tier == 1 {
                    let uid = self.new_card("PROTECT", pidx, "hand");
                    if let Some(c) = self.cards.get_mut(&uid) { c.face_up = true; }
                    self.log(format!("{} gains a Protect pseudo-card in hand.", pname));
                } else {
                    // a circle with a locked card is one too
                    let rcs: Vec<String> = self.players[pidx].circle_list.iter().filter(|c| *c != "VC").cloned().collect();
                    let items = self.marker_items(pidx, &rcs);
                    let (ans, _) = self.ask(DecisionRequest {
                        seq: 0,
                        kind: DecisionKind::Select,
                        player: pidx,
                        phase: self.phase.clone(),
                        prompt: "Imaginary Gift PROTECT II: choose a rear-guard circle".into(),
                        options: items.clone(),
                        min: 1,
                        max: 1,
                        standby: false,
                        source_uid: None,
                        is_circle_choice: true,
                        error: None,
                    })?;
                    let cn = items[ans[0]].circle.clone().unwrap_or_else(|| "FL".into());
                    self.players[pidx].markers.entry(cn.clone()).or_default().push(GiftMarker { clan, tier });
                    self.log(format!("{} places PROTECT II marker on {}.", pname, cn));
                }
            }
        }
        Ok(())
    }

    /// Is this vanguard also regarded as that card name when it is ridden over?
    fn also_called(&self, uid: u64, name: &str) -> bool {
        use crate::cards::types::SelfWhat;
        let n = crate::cards::effects::low(name);
        self.cards.get(&uid).is_some_and(|c| c.def.rules.aliases.contains(&n)) || self.self_rules(uid).iter().any(|r| matches!(r, SelfWhat::Alias(a) | SelfWhat::AliasUnderRide(a) if *a == n))
    }

    /// Circles left by "can only be called to the back row center (RC)" and the like.
    pub fn call_circles(&self, pidx: usize, uid: u64, mut v: Vec<String>, normal: bool) -> Vec<String> {
        for r in self.self_rules(uid) {
            if let crate::cards::types::SelfWhat::OnlyOn { center, mark, token, effects } = r {
                if !normal && !effects { continue; }
                v.retain(|c| (!center || c == "BC") && mark.as_ref().is_none_or(|m| self.marks_on(pidx, c, m) > 0)
                    && (!token || self.players[pidx].circles.get(c).and_then(|u| self.cards.get(u)).is_some_and(|c| c.def.pseudo.is_some())));
            }
        }
        v
    }

    /// The grades a card may count for when it pays for [Stride], its own first.
    pub fn stride_grades(&self, uid: u64, g_uid: Option<u64>) -> Vec<i32> {
        use crate::cards::types::SelfWhat;
        let Some(c) = self.cards.get(&uid) else { return vec![0]; };
        // no matter which G unit: any of them stands for all
        let g_uid = g_uid.or_else(|| self.players[c.owner].gzone.first().copied());
        let mut v = vec![self.grade_of(uid)];
        v.extend(c.def.rules.stride_as);
        let mut more = g_uid.map_or(0, |x| self.stride_plus(c.owner, x));
        for r in self.self_rules(uid) {
            match r {
                SelfWhat::StrideAs(n) => v.push(*n),
                SelfWhat::StrideGrade(n) => more += n,
                SelfWhat::StrideAsFor(n, f) if g_uid.is_some_and(|x| f.matches(self, uid, x)) => v.push(*n),
                _ => {}
            }
        }
        v.extend(self.pays_as(uid, crate::cards::effects::Zone::Hand, crate::cards::effects::Dest::Drop, g_uid.unwrap_or(0)));
        v.into_iter().map(|g| g + more).collect()
    }
    /// The most a card counts for when it pays for [Stride].
    pub fn stride_grade(&self, uid: u64, g_uid: Option<u64>) -> i32 { self.stride_grades(uid, g_uid).into_iter().max().unwrap_or(0) }

    /// "While you are paying the cost for [Stride], (if the G unit you [Stride] has "X" in its card
    /// name,) the cards in your hand get grade +3."
    fn stride_plus(&self, pidx: usize, g_uid: u64) -> i32 {
        const KEY: &str = "@stride_plus:";
        if !self.known_rule(KEY) { return 0; }
        let name = self.cards.get(&g_uid).map(|c| crate::cards::effects::low(&c.def.name)).unwrap_or_default();
        self.side_flags(pidx).iter().filter_map(|f| f.strip_prefix(KEY)?.split_once('|')).filter(|(_, of)| name.contains(of)).filter_map(|(n, _)| n.parse::<i32>().ok()).sum()
    }

    /// The most a card counts for when grades of discarded cards are added up.
    pub fn discard_grade(&self, uid: u64) -> i32 { self.pays_as(uid, crate::cards::effects::Zone::Hand, crate::cards::effects::Dest::Drop, 0).into_iter().max().unwrap_or(0).max(self.grade_of(uid)).max(0) }

    /// "This card can only be ridden from ..."
    fn may_ride(&self, pidx: usize, uid: u64) -> bool {
        let Some(c) = self.cards.get(&uid) else { return false; };
        if self.self_rules(uid).contains(&&crate::cards::types::SelfWhat::NoRide) || self.players[pidx].no_ride.iter().any(|x| x.0.matches(self, uid, uid)) { return false; }
        if let Some(v) = self.vanguard(pidx) {
            let (mine, now) = (crate::cards::effects::low(&c.def.name), crate::cards::effects::low(&self.cards[&v].def.name));
            for f in self.side_flags(pidx) {
                if f == "@ride_same" && mine != now { return false; }
                if f.strip_prefix("@ride_g3_has:").is_some_and(|n| c.def.grade >= 3 && !mine.contains(n)) { return false; }
                if f.strip_prefix("@ride_group:").is_some_and(|n| ![&c.def.clan, &c.def.race, &c.def.nation].iter().any(|x| crate::cards::effects::in_list(x, n))) { return false; }
            }
        }
        !c.def.rules.no_ride && c.def.rules.ride_from.as_ref().is_none_or(|f| self.vanguard(pidx).is_some_and(|v| f.matches(self, uid, v)))
    }

    pub fn ride_options(&self, pidx: usize) -> Vec<DecisionOption> {
        let mut r = Vec::new();
        let p = &self.players[pidx];
        if p.rode_this_turn || p.fight_used.contains("turn:no_normal_ride") { return r; }
        let g = self.vanguard(pidx).map(|u| self.grade_of(u)).unwrap_or(-1);
        for &uid in &p.hand {
            if let Some(c) = self.cards.get(&uid) {
                if !self.may_ride(pidx, uid) { continue; }
                if c.def.is_unit() && c.def.card_type != CardType::G && c.def.pseudo.is_none() && (c.def.grade == g || c.def.grade == g + 1) {
                    let mut o = DecisionOption::simple("ride", format!("Ride {} from hand", c.def.name));
                    o.card_uid = Some(uid);
                    o.circles = vec!["VC".into()];
                    r.push(o);
                }
            }
        }
        let free: Vec<String> = self.side_flags(pidx).iter().filter_map(|f| f.strip_prefix("@free_ride:").map(String::from)).collect();
        {
            for &uid in &p.ridedeck {
                if let Some(c) = self.cards.get(&uid) {
                    let gratis = free.contains(&crate::cards::effects::low(&c.def.name));
                    if self.spare_hand(pidx).is_empty() && !gratis && self.ride_pays(pidx, uid).is_empty() { continue; }
                    if c.def.grade == g + 1 && self.may_ride(pidx, uid) {
                        let mut o = DecisionOption::simple("rideDeck", format!("Ride {} from ride deck ({})", c.def.name, if gratis { "no discard" } else { "discard 1" }));
                        o.card_uid = Some(uid);
                        o.circles = vec!["VC".into()];
                        r.push(o);
                    }
                }
            }
        }
        r
    }

    /// The stand phase: every unit of this player that may stand up does.
    pub fn stand_all(&mut self, p: usize) {
        for u in self.units_in(p, "field") {
            if self.has_flag(u, "no_stand") || self.has_flag(u, "no_stand_ever") { continue; }
            // once only
            if self.has_flag(u, "skip_stand") { if let Some(c) = self.cards.get_mut(&u) { c.mods.retain(|m| !m.mods.flags.iter().any(|f| f == "skip_stand")); } continue; }
            if let Some(c) = self.cards.get_mut(&u) { c.rest = false; }
        }
    }

    /// Other ways to pay for riding this card from the ride deck, and who offers them.
    pub fn ride_pays(&self, pidx: usize, card: u64) -> Vec<(u64, crate::cards::Cost)> {
        if !self.hears.contains("cont:@") { return Vec::new(); }
        let p = &self.players[pidx];
        let from = self.units_in(pidx, "field").into_iter().chain(p.order.iter().chain(&p.crest).copied());
        from.flat_map(|u| self.readonly_cont_mods(u).flags.into_iter().filter_map(move |f| Some((u, crate::cards::textparse::ride_pay(&f)?))))
            .filter(|(u, (cost, f))| f.matches(self, *u, card) && self.can_pay(pidx, *u, cost)).map(|(u, (c, _))| (u, c)).collect()
    }

    pub fn stride_options(&self, pidx: usize) -> Vec<DecisionOption> {
        let mut r = Vec::new();
        if self.players[pidx].strode || self.format != Format::Premium && !self.side_flag(pidx, "@stride") { return r; }
        let my_g = self.vanguard(pidx).map(|u| self.grade_of(u)).unwrap_or(0);
        let opp_g = self.vanguard(1 - pidx).map(|u| self.grade_of(u)).unwrap_or(0);
        if !((my_g >= 3 && opp_g >= 3) || self.players[pidx].vg_grade_at_start >= 3) {
            return r;
        }
        for &uid in &self.players[pidx].gzone {
            // one of several copies is as good as the other
            let same = |o: &DecisionOption| o.card_uid.is_some_and(|x| (&self.cards[&x].def.id, self.cards[&x].face_up) == (&self.cards[&uid].def.id, self.cards[&uid].face_up));
            if r.iter().any(same) { continue; }
            let Some(cost) = self.stride_price(pidx, uid) else { continue; };
            let words = if matches!(cost, StrideCost::Nothing) || !self.stride_payers(pidx, uid, &cost, 0).is_empty() { cost.words() }
                else if let Some(n) = self.stride_bind(pidx, uid, &cost) { bind_words(&cost, n) }
                else if let Some((_, way)) = self.stride_ways(pidx, uid).first() { way_words(way) }
                else { continue; };
            let mut o = DecisionOption::simple("stride", format!("Stride {} ({})", self.cards[&uid].def.name, words));
            o.card_uid = Some(uid);
            o.circles = vec!["VC".into()];
            r.push(o);
        }
        r
    }

    /// "This card can only be [Stride] if ...", and "you cannot [Stride]" during an additional turn.
    pub fn may_stride(&self, pidx: usize, uid: u64) -> bool {
        !(self.turn_player == pidx && self.extra.as_ref().is_some_and(|t| t.no_stride)) && !self.self_rules(uid).contains(&&crate::cards::types::SelfWhat::NoStride)
    }

    /// What is printed as the cost of this card's [Stride], whether or not it can be paid.
    /// `None`: it cannot [Stride] now.
    fn stride_price(&self, pidx: usize, uid: u64) -> Option<StrideCost> {
        let c = self.cards.get(&uid).filter(|c| !c.def.gguardian)?;
        if !self.may_stride(pidx, uid) { return None; }
        let rules = &c.def.rules;
        if rules.ultimate && !self.ultimate_open(pidx, uid) { return None; }
        if c.face_up { return rules.free_stride.then_some(StrideCost::Nothing); }
        // what makes a [Stride] cheaper does nothing for an [Ultimate Stride] (6.6.3.4)
        let free = self.players[pidx].fight_used.contains("turn:free_stride") || self.self_rules(uid).contains(&&crate::cards::types::SelfWhat::FreeStride);
        if free && !rules.ultimate { return Some(StrideCost::Nothing); }
        Some(rules.stride_card.clone().map_or(StrideCost::Grades(c.def.stride_cost), StrideCost::Card))
    }

    /// An [Ultimate Stride] needs three face up cards in the G zone, and a vanguard of the same nation (6.6.3).
    fn ultimate_open(&self, pidx: usize, uid: u64) -> bool {
        let up = self.players[pidx].gzone.iter().filter(|u| self.cards.get(u).is_some_and(|c| c.face_up)).count();
        let Some((g, v)) = self.cards.get(&uid).zip(self.vanguard(pidx).and_then(|v| self.cards.get(&v))) else { return false; };
        let home = |d: &crate::cards::CardDef| -> Vec<&'static str> { NATIONS.iter().filter(|(new, old)| d.rules.all_clans || [new, old].iter().any(|n| crate::cards::effects::in_list(&d.nation, n))).map(|x| x.1).collect() };
        let there = home(&v.def);
        up >= 3 && home(&g.def).iter().any(|n| there.contains(n))
    }

    /// The cards in the hand that can be discarded for it; none if they are not enough.
    /// `more`: so much is added to the grade of each.
    fn stride_payers(&self, pidx: usize, g_uid: u64, cost: &StrideCost, more: i32) -> Vec<u64> {
        let hand = &self.players[pidx].hand;
        match cost {
            StrideCost::Nothing => Vec::new(),
            StrideCost::Grades(n) => if hand.iter().map(|&u| self.stride_grade(u, Some(g_uid)) + more).sum::<i32>() >= *n { hand.clone() } else { Vec::new() },
            StrideCost::Card(f) => hand.iter().copied().filter(|&u| {
                let grades: Vec<i32> = self.stride_grades(u, Some(g_uid)).iter().map(|n| n + more).collect();
                f.matches_graded(self, g_uid, u, &grades)
            }).collect(),
        }
    }

    /// "You may have the cards you discard from hand get grade +3. If you do, bind those cards face
    /// up": by how much, if this [Stride] can be paid that way.
    fn stride_bind(&self, pidx: usize, g_uid: u64, cost: &StrideCost) -> Option<i32> {
        self.side_number(pidx, "@stride_bind").map(|n| n as i32).filter(|n| !self.stride_payers(pidx, g_uid, cost, *n).is_empty())
    }

    /// Other ways to pay for this [Stride] that are open now, and the card that offers each.
    pub fn stride_ways(&self, pidx: usize, uid: u64) -> Vec<(u64, crate::cards::Cost)> {
        let p = &self.players[pidx];
        let ultimate = self.cards.get(&uid).is_some_and(|c| c.def.rules.ultimate);
        let mut found: Vec<(u64, &str)> = p.fight_used.iter().filter_map(|f| Some((uid, f.strip_prefix("turn:stride_way:")?))).collect();
        found.sort_unstable();
        let field = self.units_in(pidx, "field");
        for u in field.into_iter().chain(p.hand.iter().chain(&p.order).chain(&p.crest).chain(&p.drop).copied()).chain([uid]) {
            found.extend(self.self_rules(u).into_iter().filter_map(|r| match r { crate::cards::types::SelfWhat::StrideWay(w) => Some((u, w.as_str())), _ => None }));
        }
        // a second copy in the same place offers the same
        let copy = |a: u64, b: u64| self.cards.get(&a).zip(self.cards.get(&b)).is_some_and(|(a, b)| a.zone != "field" && a.zone == b.zone && a.def.name == b.def.name);
        let mut seen: Vec<(u64, &str)> = Vec::new();
        found.retain(|x| { let again = seen.iter().any(|s| s.1 == x.1 && copy(s.0, x.0)); seen.push(*x); !again });
        let named = || self.cards.get(&uid).is_none_or(|c| c.def.rules.stride_card.as_ref().is_some_and(|f| f.names_a_card()));
        found.into_iter().filter_map(|(u, words)| {
            let way = crate::cards::textparse::stride_way(words)?;
            if ultimate && !way.ultimate || way.nameless && named() || !way.of.matches(self, u, uid) { return None; }
            let mut cost = way.cost;
            if let Some(per) = way.less { cost.cb = cost.cb.saturating_sub(per.value(self, pidx, u, &Default::default()).max(0) as usize); }
            self.can_pay(pidx, u, &cost).then_some((u, cost))
        }).collect()
    }

    pub fn do_stride(&mut self, pidx: usize, g_uid: u64) -> Result<(), EngineStop> {
        let cost = self.stride_price(pidx, g_uid).unwrap_or(StrideCost::Nothing);
        self.pay_stride(pidx, g_uid, cost)?;
        self.stride_on(pidx, g_uid);
        Ok(())
    }

    fn pay_stride(&mut self, pidx: usize, g_uid: u64, cost: StrideCost) -> Result<(), EngineStop> {
        if matches!(cost, StrideCost::Nothing) { return Ok(()); }
        let usual = !self.stride_payers(pidx, g_uid, &cost, 0).is_empty();
        let bind = self.stride_bind(pidx, g_uid, &cost);
        let ways = self.stride_ways(pidx, g_uid);
        let words: Vec<String> = usual.then(|| cost.words()).into_iter().chain(bind.map(|n| bind_words(&cost, n))).chain(ways.iter().map(|w| way_words(&w.1))).collect();
        let i = if words.len() > 1 { self.choose_text(pidx, "How do you pay for the [Stride]?", &words, Some(g_uid))? } else { 0 };
        let first = usize::from(usual) + usize::from(bind.is_some());
        if let Some((src, way)) = i.checked_sub(first).and_then(|i| ways.get(i)) { return self.pay_cost(pidx, *src, way); }
        let more = bind.filter(|_| i == usize::from(usual)).unwrap_or(0);
        let mut chosen = Vec::new();
        match &cost {
            StrideCost::Grades(need) => {
                let hand: Vec<(u64, i32)> = self.players[pidx].hand.iter().map(|&u| (u, self.stride_grade(u, Some(g_uid)) + more)).collect();
                chosen = self.choose_sum(pidx, &format!("Stride cost: discard cards with grades adding up to {} or more", need), &hand, *need)?;
            }
            _ => {
                let list = self.stride_payers(pidx, g_uid, &cost, more);
                chosen.extend(self.choose_one(pidx, &format!("Stride cost: {}", cost.words()), &list)?);
            }
        }
        for &u in &chosen { self.discard_for(u, "stride", None); }
        // "If you do, bind those cards face up"
        if more > 0 { for u in chosen { crate::cards::effects::send(self, u, crate::cards::effects::Dest::Bind, false); } }
        Ok(())
    }

    /// The G unit comes onto the vanguard, which becomes its heart.
    pub fn stride_on(&mut self, pidx: usize, g_uid: u64) {
        self.players[pidx].fight_used.retain(|f| f != "turn:free_stride" && !f.starts_with("turn:stride_way:"));
        if let Some(vg) = self.players[pidx].circles.remove("VC") {
            let vg_rest = self.cards.get(&vg).map(|c| c.rest).unwrap_or(false);
            let mut arms = Vec::new();
            if let Some(c) = self.cards.get_mut(&vg) {
                // a heart lies there in [Stand] (6.5.2.1)
                (c.heart, c.rest) = (true, false);
                c.zone = "field".into();
                c.circle = Some("VC".into());
                (arms, c.attached) = std::mem::take(&mut c.attached).into_iter().partition(|a| a.0 == "arms");
            }
            self.players[pidx].hearts.push(vg);
            if let Some(m) = self.players[pidx].mate.take() {
                if let Some(c) = self.cards.get_mut(&m) { (c.heart, c.rest) = (true, false); }
                self.players[pidx].hearts.push(m);
                self.players[pidx].heart_mate = Some(m);
            }
            self.move_card(g_uid, "field", Some("VC"), Some(true), false, vg_rest, false);
            // the G unit has the name of its heart, so it stays armed (17.7.7, Q11202)
            if let Some(c) = self.cards.get_mut(&g_uid) { c.attached.extend(arms); }
        } else {
            self.move_card(g_uid, "field", Some("VC"), Some(true), false, false, false);
        }
        self.players[pidx].strode = true;
        if let Some(c) = self.cards.get_mut(&g_uid) { if c.def.rules.ultimate { c.flags.insert("ultimate".into()); } }
        let pname = self.players[pidx].name.clone();
        let gname = self.cards.get(&g_uid).map(|c| c.def.name.clone()).unwrap_or_default();
        self.log(format!("{} STRIDES {}!", pname, gname));
        self.push_anim(AnimEvent::Banner {
            title: "STRIDE GENERATION!".into(),
            subtitle: format!("{} strides {}!", pname, gname),
            color: [255, 165, 45],
            duration: 2.0,
        });
        self.emit(EventData { name: "stride".into(), card: Some(g_uid), ..Default::default() });
        self.emit(EventData { name: "placed".into(), card: Some(g_uid), by: Some("stride".into()), from: Some("gzone".into()), ..Default::default() });
        self.wait_brief(450);
    }

    pub fn act_abilities(&self, pidx: usize, timing: &str) -> Vec<DecisionOption> {
        let mut r = Vec::new();
        let mut scan = self.units_in(pidx, "field");
        scan.extend(self.players[pidx].gc.iter().copied());
        for z in ["hand", "soul", "drop", "damage", "gzone", "order", "crest", "music", "bind", "gauge"] {
            if let Some(vec) = self.players[pidx].zone_vec(z) {
                scan.extend(vec.iter().copied());
            }
        }
        for uid in scan {
            let Some(c) = self.cards.get(&uid) else { continue; };
            if c.flags.contains("deleted") { continue; }
            for (ai, ab) in c.def.abilities.iter().enumerate() {
                if ab.kind != AbilityKind::Act || ab.timing != timing || !self.ability_zone_ok(uid, ab) {
                    continue;
                }
                if !watcher::check(self, pidx, uid, ai, &EventData::default()).is_empty() { continue; }
                let cost_str = ab.cost.as_ref().map(|co| co.display_text()).filter(|t| !t.is_empty() && !ab.text.contains(t.as_str())).map(|t| format!(" [{}]", t)).unwrap_or_default();
                let mut o = DecisionOption::simple("act", if self.mind.dream.is_some() { String::new() } else { format!("ACTIVATE {}: {}{}", c.def.name, ab.text, cost_str) });
                o.card_uid = Some(uid);
                o.ai_idx = Some(ai);
                r.push(o);
            }
        }
        r
    }

    pub fn activate_ability(&mut self, pidx: usize, uid: u64, ai: usize) -> Result<(), EngineStop> {
        *self.act_uses.entry((uid, ai)).or_insert(0) += 1;
        let Some((name, owner, circle, ab)) = self.cards.get(&uid).and_then(|c| {
            c.def.abilities.get(ai).cloned().map(|a| (c.def.name.clone(), c.owner, c.circle.clone(), a))
        }) else { return Ok(()); };
        let why = watcher::check(self, pidx, uid, ai, &EventData::default());
        if !why.is_empty() {
            self.log(format!("  {} cannot be used: {}.", name, why.join("; ")));
            return Ok(());
        }
        self.busy(|g| g.carry_out_act(pidx, uid, ai, ab, (name, owner, circle)))
    }

    fn carry_out_act(&mut self, pidx: usize, uid: u64, ai: usize, ab: AbilityDef, (name, owner, circle): (String, usize, Option<String>)) -> Result<(), EngineStop> {
        if ab.once {
            if let Some(c) = self.cards.get_mut(&uid) { c.used.insert(ai); }
        }
        if let Some(k) = watcher::limit_key(&ab, uid) { self.players[pidx].fight_used.insert(k); }
        if ab.limit == Some("divine") { self.note_past("divine", uid, "", ""); }
        if let Some(ref cost) = ab.cost {
            let (cost, once) = self.cheaper(uid, Some(ab.kind), cost);
            self.pay_cost(pidx, uid, &cost)?;
            self.used_discount(uid, &once);
        }
        self.log(format!("[ACT] {}: {}", name, ab.text));
        self.push_anim(AnimEvent::EffectActivated { owner, circle, card_name: name });
        if let Some(AbilityEffect::Scripted(func)) = ab.effect {
            let was = self.kind_now.replace(ab.kind);
            #[cfg(test)]
            let before = self.look();
            func(&mut AbilityCtx::new(self, uid, EventData::default()));
            #[cfg(test)]
            crate::cards::effects::tally::did(self, uid, &ab.text, ab.manual_note.is_some(), before);
            self.kind_now = was;
        }
        Ok(())
    }

    /// One of a card's abilities, without its cost.
    pub fn run_free(&mut self, pidx: usize, uid: u64, ai: usize) -> Result<(), EngineStop> {
        let Some((name, ab)) = self.cards.get(&uid).and_then(|c| c.def.abilities.get(ai).cloned().map(|a| (c.def.name.clone(), a))) else { return Ok(()); };
        if ab.once { if let Some(c) = self.cards.get_mut(&uid) { c.used.insert(ai); } }
        if let Some(k) = watcher::limit_key(&ab, uid) { self.players[pidx].fight_used.insert(k); }
        self.log(format!("[ACT] {} (no cost): {}", name, ab.text));
        if let Some(AbilityEffect::Scripted(func)) = ab.effect {
            let was = self.kind_now.replace(ab.kind);
            #[cfg(test)]
            let before = self.look();
            func(&mut AbilityCtx::new(self, uid, EventData::default()));
            #[cfg(test)]
            crate::cards::effects::tally::did(self, uid, &ab.text, ab.manual_note.is_some(), before);
            self.kind_now = was;
        }
        Ok(())
    }

    /// Orders that say they can be played from the drop zone, soul or bind zone.
    pub fn orders_elsewhere(&self, pidx: usize) -> Vec<u64> {
        let p = &self.players[pidx];
        p.drop.iter().chain(&p.soul).chain(&p.bind).copied().filter(|u| self.cards.get(u).is_some_and(|c| c.def.is_order() && (c.def.rules.play_from.as_deref() == Some(c.zone.as_str()) || c.mods.iter().flat_map(|m| &m.mods.flags).any(|f| f.strip_prefix("play_from:").is_some_and(|z| z.split(':').next() == Some(c.zone.as_str())))))).collect()
    }

    pub fn can_play_order(&self, pidx: usize, uid: u64, blitz: bool) -> bool {
        let Some(c) = self.cards.get(&uid) else { return false; };
        if !c.def.is_order() { return false; }
        let is_blitz = c.def.subtype == Some(OrderSubtype::Blitz);
        is_blitz == blitz && watcher::check_order(self, pidx, uid).is_empty()
    }

    /// What playing this order costs right now: nothing if a text on it says so.
    pub fn order_cost(&self, pidx: usize, uid: u64) -> Option<crate::cards::Cost> {
        let mut c = self.order_price(pidx, uid)?;
        let less = self.order_less(pidx, uid);
        for c in std::iter::once(&mut c.cb).chain(c.or.iter_mut().map(|c| &mut c.cb)) { *c = c.saturating_sub(less); }
        Some(c)
    }

    /// The same before "this cost is reduced by ...".
    pub fn order_price(&self, pidx: usize, uid: u64) -> Option<crate::cards::Cost> {
        let o = self.cards.get(&uid)?.def.order.as_ref()?;
        if self.all_so(pidx, uid, &o.ease.free) { return None; }
        o.cost.clone()
    }

    pub fn order_less(&self, pidx: usize, uid: u64) -> usize {
        self.cards.get(&uid).and_then(|c| c.def.order.as_ref()?.ease.less.as_ref()).map_or(0, |p| p.value(self, pidx, uid, &Default::default()).max(0) as usize)
    }

    /// Can this order be played although the vanguard's grade is too low for it?
    pub fn order_any_grade(&self, pidx: usize, uid: u64) -> bool {
        self.cards.get(&uid).and_then(|c| c.def.order.as_ref()).is_some_and(|o| self.all_so(pidx, uid, &o.ease.any_grade))
    }

    /// There are such conditions, and they are met.
    fn all_so(&self, pidx: usize, uid: u64, v: &[crate::cards::effects::Cond]) -> bool {
        !v.is_empty() && v.iter().all(|n| n.holds(self, pidx, uid, &EventData::default(), &Default::default()))
    }

    /// Play an order because an ability says so ("search your deck for up to one Music card and
    /// play it"). Its conditions, its cost and the number of orders a turn count all the same
    /// (rule 11.8.2), only its grade does not. What cannot be played stays where it is.
    pub fn play_by_ability(&mut self, pidx: usize, uid: u64) -> Result<(), EngineStop> {
        let Some(c) = self.cards.get(&uid) else { return Ok(()); };
        let p = &self.players[pidx];
        let limit = p.order_limit.max(self.side_number(pidx, "@orders").unwrap_or(0) as usize) as i32 + p.order_bonus;
        let mut why: Vec<String> = Vec::new();
        if p.orders_played as i32 >= limit { why.push("you already played an order this turn".into()); }
        if let Some(o) = &c.def.order {
            why.extend(o.needs.iter().filter(|n| !n.holds(self, pidx, uid, &EventData::default(), &crate::cards::effects::Env::default())).map(|n| watcher::explain(n, self, pidx, uid)));
            if let Some(cost) = self.order_cost(pidx, uid) { why.extend(watcher::missing_for(self, pidx, uid, &cost, For::Order(None))); }
        }
        if why.is_empty() { return self.play_order(pidx, uid); }
        let line = format!("  {} cannot be played: {}.", c.def.name, why.join("; "));
        self.log(line);
        Ok(())
    }

    pub fn play_order(&mut self, pidx: usize, uid: u64) -> Result<(), EngineStop> { self.busy(|g| g.carry_out_order(pidx, uid)) }

    fn carry_out_order(&mut self, pidx: usize, uid: u64) -> Result<(), EngineStop> {
        let Some((name, is_set, order_opt)) = self.cards.get(&uid).map(|c| {
            (c.def.name.clone(), c.def.subtype == Some(OrderSubtype::Set), c.def.order.clone())
        }) else { return Ok(()); };
        let from = self.zone_tag(uid);
        let price = self.order_cost(pidx, uid);
        // "when it would be put into drop after being played, put it on the bottom of the deck instead"
        let after = self.cards.get(&uid).and_then(|c| c.mods.iter().flat_map(|m| &m.mods.flags).find_map(|f| f.strip_prefix("play_from:")?.split_once(':').map(|x| x.1.to_string())));
        self.move_card(uid, "trigger", None, Some(true), false, false, false);
        self.in_trigger_check = true;
        self.players[pidx].orders_played += 1;
        self.players[pidx].turn_log.push(("played", uid));
        self.note_past("played", uid, "", "");
        if self.cards.get(&uid).is_some_and(|c| c.def.subtype.is_none() || c.def.subtype == Some(OrderSubtype::Normal)) { self.players[pidx].did.insert("normal order"); }
        if let Some(ord) = order_opt {
            let second = self.begin_alchemagic(pidx, uid)?;
            if let Some((_, cost)) = &second {
                self.pay_cost(pidx, uid, cost)?;
            } else if let Some(cost) = &price {
                self.pay_cost(pidx, uid, cost)?;
            }
            let pname = self.players[pidx].name.clone();
            self.log(format!("{} plays order {}.", pname, name));
            if let Some(AbilityEffect::Scripted(func)) = ord.effect {
                #[cfg(test)]
                let (before, text) = (self.look(), format!("ORDER {}", self.cards[&uid].def.text));
                let mut ctx = AbilityCtx::new(self, uid, EventData::default());
                func(&mut ctx);
                #[cfg(test)]
                crate::cards::effects::tally::did(self, uid, &text, false, before);
            }
            self.end_alchemagic(second.map(|x| x.0));
        }
        self.in_trigger_check = false;
        self.emit(EventData { name: "played".into(), card: Some(uid), player: Some(pidx), from: Some(from.clone()), ..Default::default() });
        if self.cards.get(&uid).map(|c| c.zone == "trigger").unwrap_or(false) {
            let (arms, regalis) = self.cards.get(&uid).map(|c| (!c.def.rules.arms.is_empty(), c.def.rules.regalis)).unwrap_or_default();
            if regalis { self.players[pidx].regalis_used = true; }
            if let Some(v) = self.vanguard(pidx).filter(|v| arms && self.can_arm(*v, uid)) {
                self.attach(v, uid, "arms");
                self.log(format!("  {} is now armed with {}.", self.describe(v), name));
                self.emit(EventData { name: "armed".into(), card: Some(uid), by_uid: Some(v), ..Default::default() });
                return Ok(());
            }
            if !is_set && self.cards[&uid].def.is_music() { self.put_music(pidx, uid, from); return Ok(()); }
            let dest = if is_set { "order" } else { match after.as_deref() { Some("bottom") => "deck", Some("bind") => "bind", _ => "drop" } };
            self.move_card(uid, dest, None, Some(dest != "deck"), dest == "deck", false, false);
            if is_set { self.emit(EventData { name: "set_order".into(), card: Some(uid), player: Some(pidx), from: Some(from), ..Default::default() }); }
        }
        Ok(())
    }

    pub fn main_options(&self, pidx: usize) -> Vec<DecisionOption> {
        let mut r = Vec::new();
        let p = &self.players[pidx];
        let vg_g = self.vanguard(pidx).map(|u| self.grade_of(u)).unwrap_or(-1);
        for uid in p.hand.iter().copied().chain(self.orders_elsewhere(pidx)) {
            if let Some(c) = self.cards.get(&uid) {
                if c.def.is_unit() && c.def.pseudo.is_none() && c.def.card_type != CardType::G && (c.def.grade <= vg_g || self.self_rules(uid).iter().any(|r| matches!(r, crate::cards::types::SelfWhat::CallAs(n) if *n <= vg_g))) {
                    if self.self_rules(uid).iter().any(|r| matches!(r, crate::cards::types::SelfWhat::NoCall | crate::cards::types::SelfWhat::NoNormalCall)) { continue; }
                    if c.def.rules.no_call || c.def.rules.call_cost.as_ref().is_some_and(|k| k.as_ref().is_none_or(|k| !self.can_pay(pidx, uid, k))) { continue; }
                    let mut o = DecisionOption::simple("call", format!("Call {}", c.def.name));
                    o.card_uid = Some(uid);
                    o.circles = self.call_circles(pidx, uid, self.rc_circles(pidx), true);
                    if !o.circles.is_empty() { r.push(o); }
                } else if self.can_play_order(pidx, uid, false) {
                    let mut o = DecisionOption::simple("order", format!("Play order {}{}", c.def.name, if c.def.only_guards() { " (does nothing, it is for guarding)" } else { "" }));
                    o.card_uid = Some(uid);
                    r.push(o);
                }
            }
        }
        for (col, back) in [("FL", "BL"), ("FR", "BR")] {
            if (p.circles.contains_key(col) || p.circles.contains_key(back)) && self.locked_on(pidx, col).is_none() && self.locked_on(pidx, back).is_none()
                && ![col, back].iter().any(|c| p.circles.get(*c).is_some_and(|u| self.has_flag(*u, "no_move"))) {
                let mut o = DecisionOption::simple("move", format!("Swap {} <-> {}", col, back));
                o.card_uid = p.circles.get(col).or_else(|| p.circles.get(back)).copied();
                o.cols = Some((col.into(), back.into()));
                r.push(o);
            }
        }
        r.extend(self.dress_options(pidx));
        r.extend(self.act_abilities(pidx, "main"));
        r.push(DecisionOption::simple("end", "Go to Battle Phase"));
        r
    }

    pub fn attack_options(&self, pidx: usize) -> Vec<DecisionOption> {
        let mut r = Vec::new();
        if self.units_in(1 - pidx, "front").is_empty() { return r; }
        for u in self.units_in(pidx, "field") {
            // the mate attacks together with its leader, not on its own
            if self.players[pidx].mate == Some(u) { continue; }
            let Some(c) = self.cards.get(&u) else { continue; };
            let front = c.circle.as_deref().is_some_and(is_front_circle);
            if !front && !self.has_flag(u, "back_attack") && !self.only_vg_from_back(u, pidx) { continue; }
            if front && self.has_flag(u, "no_attack_front") { continue; }
            if (1..=6).any(|n| self.battles + 1 < n && self.has_flag(u, &format!("attack_from:{}", n))) { continue; }
            if (1..=9).any(|n| self.battles + 1 != n && self.has_flag(u, &format!("attack_only:{}", n))) { continue; }
            if self.attack_targets(pidx, u).is_empty() { continue; }
            if self.held_back(u) { continue; }
            if !c.rest {
                let mut o = DecisionOption::simple("attack", format!("Attack with {}", self.describe(u)));
                o.card_uid = Some(u);
                r.push(o);
            }
        }
        r
    }

    /// "can attack a grade 3 or greater vanguard from the back row"
    fn only_vg_from_back(&self, uid: u64, pidx: usize) -> bool {
        self.has_flag(uid, "back_attack_g3vg") && self.vanguard(1 - pidx).is_some_and(|v| self.grade_of(v) >= 3) || self.has_flag(uid, "back_attack_vg")
    }

    /// The units this one may attack.
    pub fn attack_targets(&self, pidx: usize, attacker: u64) -> Vec<u64> {
        let opp = 1 - pidx;
        // only the leader of a Legion can be attacked
        let mate = self.players[opp].mate;
        let front = self.cards.get(&attacker).and_then(|c| c.circle.as_deref()).is_some_and(is_front_circle);
        let only_vg = !front && !self.has_flag(attacker, "back_attack") && !self.has_flag(attacker, "back_attack_rg");
        let only_rg = !front && !self.has_flag(attacker, "back_attack") && !self.has_flag(attacker, "back_attack_vg") && !self.has_flag(attacker, "back_attack_g3vg");
        let (no_vg, no_rg) = (only_rg || self.has_flag(attacker, "no_attack_vg"), only_vg || self.has_flag(attacker, "no_attack_rg"));
        let by_rear = self.zone_of(attacker) == "RC";
        let from = if self.has_flag(attacker, "reach_back") { "field" } else { "front" };
        self.units_in(opp, from).into_iter().filter(|u| {
            let vc = self.zone_of(*u) == "VC";
            mate != Some(*u) && !(by_rear && self.has_flag(*u, "no_target_rg")) && !self.has_flag(*u, "no_target") && !(vc && no_vg) && !(!vc && no_rg)
        }).collect()
    }

    /// Units this attack hits as well, where the text says "battles all of ...": rows do not matter
    /// for them, but effects that forbid the attack do (10.4.1.8). The vanguard comes first: it is
    /// the one the players look at.
    pub(super) fn also_battles(&self, attacker: u64, mut tgts: Vec<u64>, more: Vec<u64>) -> Vec<u64> {
        let (opp, by_rear) = (1 - self.master(attacker), self.zone_of(attacker) == "RC");
        for u in more {
            let bar = if self.zone_of(u) == "VC" { "no_attack_vg" } else { "no_attack_rg" };
            if tgts.contains(&u) || self.players[opp].mate == Some(u) || self.has_flag(u, "no_target") || by_rear && self.has_flag(u, "no_target_rg") || self.has_flag(attacker, bar) { continue; }
            tgts.push(u);
        }
        tgts.sort_by_key(|u| self.zone_of(*u) != "VC");
        tgts
    }

    /// Units that can be given a trigger's power or critical.
    fn trigger_units(&self, pidx: usize) -> Vec<u64> {
        let all = self.units_in(pidx, "field");
        if !self.hears.contains("cont:@") { return all; }
        all.into_iter().filter(|u| !self.has_flag(*u, "no_trigger")).collect()
    }

    /// Is this unit kept from attacking? Then no effect can make it attack either (7.36.1.1, 14.6.2, 14.9.2).
    pub fn held_back(&self, uid: u64) -> bool {
        let is = |f: &str| self.has_flag(uid, f);
        is("no_attack") || is("restraint") && !is("free_restraint") || is("lord") && self.mixed_clans(uid)
    }

    /// Lord: is there a unit without this unit's clan next to it?
    fn mixed_clans(&self, uid: u64) -> bool {
        let Some(c) = self.cards.get(&uid) else { return false };
        self.units_in(c.owner, "field").iter().any(|u| self.cards.get(u).is_some_and(|x| !x.def.clan.split('/').any(|n| n == c.def.clan)))
    }

    /// Does this unit still attack, boost or get attacked in this battle? Only as long as it stays on
    /// the circle it was on (7.47.1.2, 10.4.1.5.1, 10.4.1.9), even if it comes back later.
    pub fn in_battle(&self, uid: u64) -> bool {
        self.battle.as_ref().is_some_and(|b| !b.left.contains(&uid)) && self.cards.get(&uid).is_some_and(|c| c.zone == "field")
    }
    pub(super) fn leaves_battle(&mut self, uid: u64) {
        if let Some(b) = self.battle.as_mut() { b.left.insert(uid); }
    }
    /// The unit that boosts the attacking unit.
    pub fn booster(&self) -> Option<u64> {
        let b = self.battle.as_ref()?;
        b.booster.filter(|u| self.in_battle(*u) && self.in_battle(b.attacker))
    }
    /// The unit under attack that the players look at: the first one that is still there.
    pub fn main_target(&self) -> Option<u64> {
        let b = self.battle.as_ref()?;
        b.targets.iter().find(|u| self.in_battle(**u)).or(b.targets.first()).copied()
    }

    /// This unit is attacked instead of the one that was (10.1.5).
    pub fn redirect_attack(&mut self, to: u64, guards: bool) -> bool {
        let there = matches!(self.zone_of(to), "VC" | "RC");
        let Some(b) = self.battle.as_mut().filter(|_| there) else { return false; };
        b.left.remove(&to);
        b.targets = vec![to];
        if guards { for t in b.guard_for.values_mut() { *t = to; } }
        let name = self.cards[&to].def.name.clone();
        self.log(format!("  {name} is attacked instead."));
        true
    }

    /// An attack that an effect asked for. It has its own battle, wherever the turn is.
    pub fn forced_battle(&mut self, pidx: usize, attacker: u64, at: crate::engine::state::AttackAt) -> Result<(), EngineStop> {
        let (phase, outer) = (self.phase.clone(), self.battle.take());
        let ready = self.cards.get(&attacker).is_some_and(|c| c.zone == "field" && !c.rest) && !self.held_back(attacker);
        let before = self.battles;
        if ready {
            self.log("  An effect makes this unit attack.".to_string());
            self.phase = "battle".into();
            self.do_battle_at(pidx, attacker, Some(at))?;
        }
        if self.battles == before {
            // no battle, so nothing that waits for its end can happen
            self.delayed.retain(|d| !d.battle);
            self.expire(Duration::Battle);
        }
        if let Some(c) = self.cards.get_mut(&attacker) { c.mods.retain(|m| !m.mods.flags.iter().any(|f| f == "dominated")); }
        self.phase = phase;
        self.battle = outer;
        Ok(())
    }

    /// What a unit can attack when an effect tells it to.
    fn forced_targets(&self, pidx: usize, attacker: u64, at: crate::engine::state::AttackAt) -> Vec<u64> {
        let opp = 1 - pidx;
        let mate = self.players[opp].mate;
        let from = if matches!(at, crate::engine::state::AttackAt::BackRear | crate::engine::state::AttackAt::AllRear) { "field" } else { "front" };
        self.units_in(opp, from).into_iter().filter(|u| {
            let vc = self.zone_of(*u) == "VC";
            let back = !self.cards[u].circle.as_deref().is_some_and(is_front_circle);
            *u != attacker && mate != Some(*u) && !self.has_flag(*u, "no_target") && match at {
                crate::engine::state::AttackAt::Vanguard => vc, crate::engine::state::AttackAt::Other => true, crate::engine::state::AttackAt::BackRear => !vc && back, crate::engine::state::AttackAt::Rear | crate::engine::state::AttackAt::AllRear => !vc,
            }
        }).collect()
    }

    pub fn do_battle(&mut self, pidx: usize, attacker: u64) -> Result<(), EngineStop> { self.do_battle_at(pidx, attacker, None) }

    fn do_battle_at(&mut self, pidx: usize, attacker: u64, at: Option<crate::engine::state::AttackAt>) -> Result<(), EngineStop> {
        let opp = 1 - pidx;
        let atk_circle = self.cards.get(&attacker).and_then(|c| c.circle.clone()).unwrap_or_else(|| "VC".into());
        let targets = match at { Some(a) => self.forced_targets(pidx, attacker, a), None => self.attack_targets(pidx, attacker) };
        if at.is_some() && targets.is_empty() { return Ok(()); }
        self.set_rest(attacker, true);
        self.pending_attacker = Some(attacker);
        let chosen = if targets.len() == 1 {
            Some(targets[0])
        } else if at == Some(crate::engine::state::AttackAt::AllRear) {
            targets.first().copied()
        } else {
            self.choose_one(pidx, "Choose the unit to attack", &targets)?
        };
        self.pending_attacker = None;
        let Some(tgt) = chosen else { return Ok(()); };
        // "battles all of your opponent's front row units in one attack"
        let col = self.cards.get(&tgt).and_then(|c| c.circle.clone()).unwrap_or_default();
        let mut tgts = vec![tgt];
        if at == Some(crate::engine::state::AttackAt::AllRear) { tgts = targets.clone(); }
        for (flag, zone) in [("battle_front", "front"), ("battle_all", "field"), ("battle_column", "field")] {
            if !self.has_flag(attacker, flag) { continue; }
            let more = self.units_in(opp, zone).into_iter().filter(|u| flag != "battle_column" || self.cards[u].circle.as_deref().is_some_and(|c| super::special::same_column(c, &col))).collect();
            tgts = self.also_battles(attacker, tgts, more);
        }
        if self.has_flag(attacker, "battle_column_rg") && self.zone_of(tgt) == "RC" {
            let more = self.units_in(opp, "field").into_iter().filter(|u| self.cards[u].circle.as_deref().is_some_and(|c| super::special::same_column(c, &col))).collect();
            tgts = self.also_battles(attacker, tgts, more);
        }
        if self.zone_of(tgt) == "VC" {
            for (flag, n, zone) in [("battle_pick:1", 1, "field"), ("battle_pick:2", 2, "field"), ("battle_pick_front:1", 1, "front")] {
                if !self.has_flag(attacker, flag) { continue; }
                let pool = self.also_battles(attacker, vec![], self.units_in(opp, zone).into_iter().filter(|u| self.zone_of(*u) == "RC" && !tgts.contains(u)).collect());
                if !pool.is_empty() { let more = self.choose_cards(pidx, "Choose the circles this unit also battles", &pool, 0, n.min(pool.len()))?; tgts.extend(more); }
            }
        }

        let tgt_circle = self.cards.get(&tgt).and_then(|c| c.circle.clone()).unwrap_or_else(|| "VC".into());
        self.battles += 1;
        self.battle = Some(BattleState {
            attacker,
            targets: tgts.clone(),
            booster: None,
            left: Default::default(),
            no_hit: Default::default(),
            guard_for: Default::default(),
            guard_grade_limit: None,
            no_sentinels: false,
            no_intercept: false,
            checked: Vec::new(),
            guard_ban: Vec::new(),
            guard_min: 1,
            hit: None,
            drives: 0,
        });

        let pname = self.players[pidx].name.clone();
        let aname = self.cards.get(&attacker).map(|c| c.def.name.clone()).unwrap_or_default();
        let tname = self.cards.get(&tgt).map(|c| c.def.name.clone()).unwrap_or_default();
        self.log(format!("{}: {} attacks {}!", pname, aname, tname));

        // Boost step (not for an attack that an effect asked for: 7.36.1.2)
        let taken = self.is_dominated(attacker);
        if let Some(back_cn) = back_of(&atk_circle).filter(|_| !taken && at.is_none()) {
            if let Some(&bu) = self.players[pidx].circles.get(back_cn) {
                let can_boost = self.cards.get(&bu).map(|c| !c.rest).unwrap_or(false) && self.has_boost(bu) && !self.has_flag(attacker, "no_boost")
                    && !(self.zone_of(attacker) == "RC" && self.has_flag(bu, "no_boost_rg")) && !(self.grade_of(attacker) <= 2 && self.has_flag(bu, "no_boost_low"));
                if can_boost {
                    let bname = self.cards.get(&bu).map(|c| c.def.name.clone()).unwrap_or_default();
                    let bpw = self.power_of(bu, true);
                    if self.ask_yesno(pidx, &format!("Boost {} with {} (+{})?", aname, bname, bpw), Some(bu))? {
                        if let Some(c) = self.cards.get_mut(&bu) { c.rest = true; }
                        if let Some(ref mut b) = self.battle { b.booster = Some(bu); }
                        self.log(format!("  {} boosts (+{}).", bname, bpw));
                    }
                }
            }
        }

        self.push_anim(AnimEvent::AttackLunge {
            attacker_owner: if taken { opp } else { pidx },
            attacker_circle: atk_circle.clone(),
            target_owner: opp,
            target_circle: tgt_circle,
        });
        self.emit(EventData { name: "attack".into(), card: Some(attacker), target: Some(tgt), ..Default::default() });
        for &t in &tgts { self.emit(EventData { name: "attacked".into(), card: Some(t), by_uid: Some(attacker), ..Default::default() }); }
        if let Some(bu) = self.battle.as_ref().and_then(|b| b.booster) {
            self.emit(EventData { name: "boost".into(), card: Some(bu), boosted: Some(attacker), ..Default::default() });
            self.emit(EventData { name: "boosted".into(), card: Some(attacker), by_uid: Some(bu), ..Default::default() });
        }
        self.check_timing()?;

        // an effect may have changed which unit is attacked (10.1.5)
        let first = |g: &GameState| g.battle.as_ref().and_then(|b| b.targets.first().copied()).unwrap_or(tgt);

        // GUARD STEP
        self.phase = "guard".into();
        let tgt = first(self);
        self.emit(EventData { name: "guard_step".into(), card: Some(tgt), by_uid: Some(attacker), player: Some(opp), ..Default::default() });
        self.check_timing()?;
        if self.still_attacked(attacker) { self.guard_step(opp)?; }

        // DRIVE STEP
        self.phase = "drive".into();
        let tgt = first(self);
        self.emit(EventData { name: "drive_step".into(), card: Some(tgt), by_uid: Some(attacker), player: Some(opp), ..Default::default() });
        self.check_timing()?;
        let is_vc = self.cards.get(&attacker).and_then(|c| c.circle.as_deref()) == Some("VC");
        let no_drive = self.cards.get(&attacker).map(|c| c.flags.contains("noDrive")).unwrap_or(false);
        if (is_vc || self.has_flag(attacker, "drive_checks")
            || self.has_flag(attacker, "drive_checks_first") && self.past.iter().filter(|x| x.what == "attack" && x.uid == attacker).count() == 1) && !no_drive {
            // what a check reveals can change the drive, and with it how many are still to come (10.6.1.3)
            let mut done = 0;
            while self.in_battle(attacker) && done < self.drive_of(attacker) {
                self.drive_check(pidx)?;
                done += 1;
            }
        }

        // DAMAGE STEP
        let tgts = self.battle.as_ref().map(|b| b.targets.clone()).unwrap_or(tgts);
        self.phase = "damage".into();
        self.emit(EventData { name: "damage_step".into(), card: Some(tgt), by_uid: Some(attacker), player: Some(opp), ..Default::default() });
        self.check_timing()?;
        // first all are compared (10.7.1.2): the triggers of the damage checks come too late to save a unit
        let mut results = Vec::new();
        for &tgt in &tgts {
            if !self.in_battle(attacker) || !self.in_battle(tgt) { continue; }
            let tname = self.cards.get(&tgt).map(|c| c.def.name.clone()).unwrap_or_default();
            let ap = self.power_of(attacker, false);
            let dp = self.power_of(tgt, false) + self.guard_shield_for(tgt);
            let no_hit = self.battle.as_ref().is_some_and(|b| b.cannot_be_hit(tgt)) || self.has_flag(tgt, "no_hit");
            let hit = ap >= dp && !no_hit;
            self.log(format!("  {} ({}) vs {} ({}): {}", aname, ap, tname, dp, if hit { "HIT!" } else { "GUARDED" }));
            results.push((tgt, hit));
        }
        if results.is_empty() {
            // a unit that is gone, or on another circle, neither hits nor is hit (10.7.1.2.1)
            let gone = if self.in_battle(attacker) { self.cards[&tgt].def.name.clone() } else { aname.clone() };
            self.log(format!("  {gone} is no longer in this battle: the attack does not hit."));
            results.push((tgt, false));
        }
        if let Some(b) = self.battle.as_mut() { b.hit = Some(results.iter().any(|r| r.1)); }
        let mut beaten = Vec::new();
        for (tgt, hit) in results {
            if hit {
                beaten.push(tgt);
                let tgt_is_vc = self.cards.get(&tgt).and_then(|c| c.circle.as_deref()) == Some("VC");
                if tgt_is_vc {
                    self.did_now(opp, "vg hit");
                    let crit = self.critical_of(attacker);
                    self.push_anim(AnimEvent::DamageImpact { owner: opp });
                    self.wait_brief(320);
                    self.deal_damage(opp, crit.max(0) as usize)?;
                }
                self.emit(EventData { name: "hit".into(), card: Some(attacker), target: Some(tgt), ..Default::default() });
            } else {
                self.emit(EventData { name: "not_hit".into(), card: Some(attacker), target: Some(tgt), ..Default::default() });
                if self.has_flag(attacker, "hits_anyway") { self.emit(EventData { name: "hit".into(), card: Some(attacker), target: Some(tgt), by: Some("anyway".into()), ..Default::default() }); }
            }
        }
        self.check_timing()?;

        let gcs: Vec<u64> = [opp, pidx].iter().flat_map(|p| self.players[*p].gc.clone()).collect();
        for g in gcs { self.retire_unit(g); }
        for tgt in beaten {
            if self.cards.get(&tgt).map(|c| c.zone == "field" && c.circle.as_deref() != Some("VC")).unwrap_or(false) && !self.has_flag(tgt, "stays_when_hit") { self.retire_unit(tgt); }
        }
        self.check_timing()?;

        // CLOSE STEP
        self.phase = "close".into();
        let mut ends = vec![EventData { name: "battle_end".into(), card: Some(attacker), target: Some(tgt), ..Default::default() }];
        if let Some(bu) = self.battle.as_ref().and_then(|b| b.booster) {
            ends.push(EventData { name: "boost_end".into(), card: Some(bu), boosted: Some(attacker), ..Default::default() });
        }
        self.until_all_ended(ends, true)?;
        let mut fought = vec![attacker];
        fought.extend(self.battle.as_ref().and_then(|b| b.booster));
        for u in fought {
            // Charge (14.31.2)
            if self.has_flag(u, "charging") && self.zone_of(u) == "RC" { self.move_card(u, "deck", None, Some(false), true, false, false); }
        }
        self.expire(Duration::Battle);
        self.battle = None;
        self.phase = "battle".into();
        Ok(())
    }

    /// The end of a battle or of a turn. Every ability that waits for it goes off once, also that of
    /// a unit that only one of the others has put there (9.11.8 to 9.11.10, 10.8.1.1 to 10.8.1.3).
    fn until_all_ended(&mut self, ends: Vec<EventData>, battle: bool) -> Result<(), EngineStop> {
        let mut heard = std::collections::HashMap::<(u64, String), usize>::new();
        // (nothing goes on for so long: this is only against going round in circles)
        for _ in 0..40 {
            let mut more = self.delayed.iter().any(|d| d.battle == battle);
            for ev in &ends {
                let from = self.pending.len();
                self.emit(ev.clone());
                let mut now = std::collections::HashMap::<(u64, String), usize>::new();
                for x in self.pending.split_off(from) {
                    // (a unit can have the same ability twice)
                    let key = (x.card_uid, format!("{} {}", ev.name, x.ability(self).map_or("", |a| a.0.text.as_str())));
                    let (n, before) = (now.entry(key.clone()).or_default(), heard.entry(key).or_default());
                    *n += 1;
                    if *n > *before { *before = *n; more = true; self.pending.push(x); }
                }
            }
            self.run_delayed(battle);
            self.check_timing()?;
            if !more { break; }
        }
        Ok(())
    }

    /// The designated defending player of the battle (10.1.6): the opponent of whoever attacks.
    /// That is not always the turn player, an effect can ask for an attack in any turn.
    pub fn defender(&self) -> Option<usize> { self.battle.as_ref().map(|b| 1 - self.master(b.attacker)) }

    /// "they must call two or more at the same time"
    pub fn guard_least(&self) -> usize {
        self.battle.as_ref().map(|b| b.guard_min.max(self.side_number(self.master(b.attacker), "@guard_least").unwrap_or(1) as usize).max(if self.has_flag(b.attacker, "guard_two") { 2 } else { 1 })).unwrap_or(1)
            .max(self.guard_bans().iter().filter_map(|b| b.strip_prefix("least:")?.parse().ok()).max().unwrap_or(1))
    }

    /// Guarding rules set by effects: for a time, or for the battles of the attacking unit.
    pub fn guard_bans(&self) -> Vec<String> {
        let Some(b) = self.battle.as_ref() else { return vec![]; };
        let given = self.cards.get(&b.attacker).into_iter().flat_map(|c| c.mods.iter().flat_map(|m| m.mods.flags.iter()));
        self.players[1 - self.master(b.attacker)].status.keys().chain(given).filter_map(|k| k.strip_prefix("ban:").map(String::from)).collect()
    }

    /// Cards in hand that may be called to (GC) in this battle.
    pub fn guard_cards(&self, opp: usize) -> Vec<u64> {
        let b = self.battle.as_ref();
        let limit = b.and_then(|b| b.guard_grade_limit);
        let bans: Vec<String> = self.side_flags(1 - opp).iter().filter_map(|f| f.strip_prefix("@no_guard:").map(String::from)).chain(self.guard_bans()).collect();
        let banned = |u: u64, c: &crate::engine::state::CardInstance| bans.iter().any(|b| match b.as_str() {
            "trigger" => c.def.trigger.is_some(),
            "normal" => c.def.trigger.is_none(),
            "sentinel" => c.def.sentinel,
            "all" => true,
            r => r.split_once('-').is_some_and(|(a, z)| (a.parse().unwrap_or(0)..=z.parse().unwrap_or(-1)).contains(&self.grade_of(u))),
        });
        self.players[opp].hand.iter().copied().filter(|u| self.cards.get(u).is_some_and(|c| {
            (c.def.is_unit() || c.def.rules.guards.is_some()) && c.def.card_type != CardType::G && !banned(*u, c) && !self.self_rules(*u).contains(&&crate::cards::types::SelfWhat::NoGuard) && !b.is_some_and(|b| b.guard_ban.iter().any(|(a, z)| (*a..=*z).contains(&c.def.grade))) && limit.is_none_or(|l| c.def.grade < l) && !(c.def.sentinel && b.is_some_and(|b| b.no_sentinels))
        })).collect()
    }

    /// With several units under attack the guardian protects one of them.
    fn guard_whom(&mut self, opp: usize) -> Result<u64, EngineStop> {
        let all = self.battle.as_ref().map(|b| b.targets.clone()).unwrap_or_default();
        let t: Vec<u64> = all.iter().copied().filter(|u| self.in_battle(*u)).collect();
        if t.len() < 2 { return Ok(t.first().or(all.first()).copied().unwrap_or(0)); }
        Ok(self.choose_one(opp, "Guard which unit?", &t)?.unwrap_or(t[0]))
    }
    /// The same for a card that an effect has put on (GC).
    pub fn choose_guarded(&mut self, uid: u64) {
        if self.battle.as_ref().is_none_or(|b| b.targets.len() < 2 || !b.guard_for.contains_key(&uid)) { return; }
        if let (Ok(t), Some(b)) = (self.guard_whom(self.master(uid)), self.battle.as_mut()) { b.guard_for.insert(uid, t); }
    }

    pub fn guard_options(&self, opp: usize) -> Vec<DecisionOption> {
        let mut r = Vec::new();
        let hand = self.guard_cards(opp);
        let enough = hand.len() >= self.guard_least();
        for uid in self.players[opp].hand.iter().copied().chain(self.orders_elsewhere(opp)) {
            if let Some(c) = self.cards.get(&uid) {
                if enough && hand.contains(&uid) {
                    let mut o = DecisionOption::simple("guard", guard_label("Guard", c.def.shield, &c.def.name));
                    o.card_uid = Some(uid);
                    o.circles = vec!["GC".into()];
                    r.push(o);
                } else if self.can_play_order(opp, uid, true) {
                    let mut o = DecisionOption::simple("blitz", format!("Blitz order {}", c.def.name));
                    o.card_uid = Some(uid);
                    r.push(o);
                }
            }
        }
        let can_intercept = !self.battle.as_ref().is_some_and(|b| b.no_intercept) && !self.guard_bans().iter().any(|b| b == "intercept");
        for u in self.units_in(opp, "RC").into_iter().filter(|_| can_intercept) {
            let front = self.cards.get(&u).and_then(|c| c.circle.as_deref()).is_some_and(is_front_circle);
            if !front && !self.has_flag(u, "back_intercept") { continue; }
            let is_tgt = self.battle.as_ref().is_some_and(|b| b.targets.contains(&u)) && self.in_battle(u);
            if !is_tgt && self.has_intercept(u) {
                let name = self.cards.get(&u).map(|c| c.def.name.clone()).unwrap_or_default();
                let mut o = DecisionOption::simple("intercept", guard_label("Intercept", self.shield_of(u) + self.intercept_bonus(u), &name));
                o.card_uid = Some(u);
                o.circles = vec!["GC".into()];
                r.push(o);
            }
        }
        if self.format == Format::Premium {
            let my_g = self.vanguard(opp).map(|u| self.grade_of(u)).unwrap_or(0);
            let their_g = self.vanguard(1 - opp).map(|u| self.grade_of(u)).unwrap_or(0);
            let faceup_gg = self.players[opp].gzone.iter().filter(|&&u| self.cards.get(&u).map(|c| c.face_up && c.def.gguardian).unwrap_or(false)).count();
            if my_g >= 3 && their_g >= 3 && faceup_gg <= 3 {
                for &uid in &self.players[opp].gzone {
                    if let Some(c) = self.cards.get(&uid) {
                        if !c.face_up && c.def.gguardian {
                            if !self.heals_in_hand(opp).is_empty() {
                                let mut o = DecisionOption::simple("gguard", format!("G Guardian {} [discard a Heal trigger from hand]", c.def.name));
                                o.card_uid = Some(uid);
                                o.circles = vec!["GC".into()];
                                r.push(o);
                            }
                        }
                    }
                }
            }
        }
        r.extend(self.act_abilities(opp, "guard"));
        r.push(DecisionOption::simple("end", "Done guarding"));
        r
    }

    /// What the Protect II markers under a unit add when it intercepts: each has the ability.
    pub fn intercept_bonus(&self, uid: u64) -> i64 {
        let Some((p, cn)) = self.cards.get(&uid).and_then(|c| Some((c.owner, c.circle.as_ref()?))) else { return 0 };
        self.players[p].markers.get(cn).map_or(0, |m| m.iter().filter(|x| x.clan == GiftType::Protect).count() as i64 * 10000)
    }

    pub fn intercept(&mut self, opp: usize, uid: u64) -> Result<(), EngineStop> {
        let t = self.guard_whom(opp)?;
        let told = self.to_guard(uid, t, "intercept");
        self.emit(told);
        Ok(())
    }

    /// Puts a card on (GC) for this unit: from the hand ("guard"), from the front row ("intercept")
    /// or from the G zone ("gguard"). What the abilities are to hear about it comes back: that has
    /// to wait until all cards that are called at the same time are there.
    pub(super) fn to_guard(&mut self, uid: u64, whom: u64, how: &str) -> EventData {
        let own = how == "intercept";
        let (shield, was) = if own { (self.intercept_bonus(uid), self.traces(uid)) } else { (0, vec![]) };
        self.move_card(uid, "field", Some("GC"), Some(true), false, true, own);
        if let Some(ref mut b) = self.battle { b.guard_for.insert(uid, whom); }
        if shield > 0 { self.add_mods(uid, &StatMods { shield, ..Default::default() }, Duration::Battle); }
        if own { return EventData { name: "intercept".into(), card: Some(uid), from: Some("RC".into()), was, ..Default::default() }; }
        EventData { name: "placed".into(), card: Some(uid), by: Some(how.into()), from: Some(if how == "gguard" { "gzone" } else { "hand" }.into()), ..Default::default() }
    }

    /// What may be discarded to call a G Guardian: heal triggers and cards that count as one.
    pub fn heals_in_hand(&self, pidx: usize) -> Vec<u64> {
        self.players[pidx].hand.iter().copied().filter(|u| self.cards.get(u).is_some_and(|c| c.def.trigger == Some(TriggerType::Heal) || c.def.rules.as_heal)).collect()
    }

    /// With the attacking unit gone, or no attacked unit left, there is nothing to guard (10.5.1.2.1.1).
    fn still_attacked(&self, attacker: u64) -> bool {
        self.in_battle(attacker) && self.battle.as_ref().is_some_and(|b| b.targets.iter().any(|u| self.in_battle(*u)))
    }

    pub fn guard_step(&mut self, opp: usize) -> Result<(), EngineStop> {
        loop {
            let prompt = if let (Some(b), Some(t)) = (&self.battle, self.main_target()) {
                if !self.still_attacked(b.attacker) { break; }
                let ap = self.power_of(b.attacker, false);
                let dp = self.power_of(t, false);
                let sh = self.guard_shield_for(t);
                let place = |u: u64| self.cards.get(&u).filter(|_| self.in_battle(u)).and_then(|c| c.circle.clone());
                let rest: String = b.targets.iter().filter(|u| **u != t).filter_map(|u| Some(format!(", {} {} (+{})", place(*u)?, self.power_of(*u, false), self.guard_shield_for(*u)))).collect();
                if rest.is_empty() { format!("Guard Step: ATK {} vs DEF {} (+{} shield)", ap, dp, sh) }
                else { format!("Guard Step: ATK {} vs {} {} (+{} shield){}", ap, place(t).unwrap_or_default(), dp, sh, rest) }
            } else {
                "Guard Step".into()
            };
            let (opt, _) = self.ask_action(opp, &prompt, |g| g.guard_options(opp), "guard")?;
            if opt.kind == "end" {
                break;
            }
            match opt.kind.as_str() {
                "guard" => {
                    let g_uid = opt.card_uid.unwrap();
                    let t = self.guard_whom(opp)?;
                    let mut group = vec![g_uid];
                    let need = self.guard_least();
                    if need > 1 {
                        let more: Vec<u64> = self.guard_cards(opp).into_iter().filter(|u| *u != g_uid).collect();
                        group.extend(self.choose_cards(opp, &format!("Cards must be called {} or more at a time: choose at least {} more", need, need - 1), &more, need - 1, more.len())?);
                    }
                    let told: Vec<EventData> = group.iter().map(|u| self.to_guard(*u, t, "guard")).collect();
                    for e in told { self.emit(e); }
                }
                "intercept" => self.intercept(opp, opt.card_uid.unwrap())?,
                "gguard" => {
                    let g_uid = opt.card_uid.unwrap();
                    let t = self.guard_whom(opp)?;
                    let heals = self.heals_in_hand(opp);
                    let Some(h) = self.choose_one(opp, "G Guardian: discard a Heal trigger from your hand", &heals)? else { continue; };
                    self.discard_for(h, "gguard", Some(g_uid));
                    let told = self.to_guard(g_uid, t, "gguard");
                    self.emit(told);
                }
                "blitz" => {
                    let u = opt.card_uid.unwrap();
                    if self.can_play_order(opp, u, true) { self.play_order(opp, u)?; }
                }
                "act" => {
                    self.activate_ability(opp, opt.card_uid.unwrap(), opt.ai_idx.unwrap_or(0))?;
                }
                _ => {}
            }
            self.check_timing()?;
        }
        self.play_timing = None;
        Ok(())
    }

    pub fn drive_check(&mut self, pidx: usize) -> Result<(), EngineStop> {
        let Some(&top) = self.players[pidx].deck.last() else { return Ok(()); };
        self.in_trigger_check = true;
        self.move_card(top, "trigger", None, Some(true), false, false, false);
        let cname = self.cards.get(&top).map(|c| c.def.name.clone()).unwrap_or_default();
        let pname = self.players[pidx].name.clone();
        self.log(format!("{} drive check: {}", pname, cname));
        if let Some(b) = self.battle.as_mut() { b.checked.push(top); }
        self.emit(EventData { name: "revealed".into(), card: Some(top), by: Some("drive".into()), player: Some(pidx), ..Default::default() });
        self.wait_brief(480);
        self.play_trigger(pidx, top, true)?;
        self.check_timing()?;
        if self.cards.get(&top).map(|c| c.zone == "trigger").unwrap_or(false) {
            self.move_card(top, "hand", None, Some(true), false, false, false);
        }
        self.in_trigger_check = false;
        self.check_timing()?;
        Ok(())
    }

    pub fn deal_damage(&mut self, pidx: usize, n: usize) -> Result<(), EngineStop> {
        for _ in 0..n {
            let Some(&top) = self.players[pidx].deck.last() else {
                self.check_timing()?;
                return Ok(());
            };
            self.in_trigger_check = true;
            self.move_card(top, "trigger", None, Some(true), false, false, false);
            let cname = self.cards.get(&top).map(|c| c.def.name.clone()).unwrap_or_default();
            let pname = self.players[pidx].name.clone();
            self.log(format!("{} damage check: {}", pname, cname));
            self.emit(EventData { name: "revealed".into(), card: Some(top), by: Some("damage".into()), player: Some(pidx), ..Default::default() });
            self.wait_brief(480);
            self.play_trigger(pidx, top, false)?;
            self.check_timing()?;
            if self.cards.get(&top).map(|c| c.zone == "trigger").unwrap_or(false) {
                self.move_card(top, "damage", None, Some(true), false, false, false);
            }
            self.in_trigger_check = false;
            self.players[pidx].did.insert("damaged");
            self.emit(EventData { name: "damaged".into(), card: Some(top), selfless: true, player: Some(pidx), ..Default::default() });
            self.check_timing()?;
        }
        Ok(())
    }

    /// The Power of a trigger goes to one unit.
    fn trigger_power(&mut self, pidx: usize, trigger: &str, pw: i64) -> Result<(), EngineStop> {
        if self.side_flag(1 - pidx, "@no_trigger_power") { return Ok(()); }
        let units = self.trigger_units(pidx);
        if let Some(u) = self.choose_one(pidx, &format!("{} trigger: choose a unit for Power +{}", trigger, pw), &units)? {
            self.note_past("trigger power", u, "", "");
            self.add_mods(u, &StatMods { power: pw, ..Default::default() }, Duration::Turn);
        }
        Ok(())
    }

    pub fn play_trigger(&mut self, pidx: usize, uid: u64, from_drive: bool) -> Result<(), EngineStop> {
        let Some((trig, pw, cname, cid, img, over_eff)) = self.cards.get(&uid).and_then(|c| {
            c.def.trigger.map(|t| (t, c.def.trigger_power, c.def.name.clone(), c.def.id.clone(), c.def.image.clone(), c.def.over_effect.clone()))
        }) else { return Ok(()); };

        let pw = if from_drive && pw < 100_000_000 { pw + self.side_number(pidx, "@trigger_power").unwrap_or(0) } else { pw };
        self.log(format!("★ {} TRIGGER! ({})", trig.label(), cname));
        self.push_anim(AnimEvent::TriggerReveal {
            player: pidx,
            trigger: trig,
            card_name: cname,
            card_id: cid,
            image: img,
        });
        // "The Power of all of your opponent's units cannot be increased by trigger effects."
        let barred = self.side_flag(1 - pidx, "@no_trigger_power");
        let pw_label = if pw >= 100_000_000 { "100M".to_string() } else { pw.to_string() };
        self.push_anim(AnimEvent::Banner {
            title: format!("{} TRIGGER!", trig.label()),
            subtitle: if barred { "no Power".into() } else { format!("Power +{}", pw_label) },
            color: trig.color(),
            duration: 1.4,
        });
        self.wait_brief(420);

        match trig {
            TriggerType::Crit => {
                let units = self.trigger_units(pidx);
                if let Some(u) = self.choose_one(pidx, "CRITICAL trigger: choose a unit for Crit +1", &units)? {
                    self.add_mods(u, &StatMods { critical: 1, flags: vec!["by trigger".into()], ..Default::default() }, Duration::Turn);
                }
                self.trigger_power(pidx, "CRITICAL", pw)?;
            }
            TriggerType::Draw => {
                self.draw(pidx, 1);
                self.trigger_power(pidx, "DRAW", pw)?;
            }
            TriggerType::Stand => {
                let rgs = self.units_in(pidx, "RC");
                if let Some(u) = self.choose_cards(pidx, "STAND trigger: choose a rear-guard to stand", &rgs, 0, 1)?.into_iter().next() {
                    if let Some(c) = self.cards.get_mut(&u) {
                        c.rest = false;
                        c.flags.insert("noDrive".into());
                    }
                    self.note_past("stood", u, "RC", "");
                }
                self.trigger_power(pidx, "STAND", pw)?;
            }
            TriggerType::Heal => {
                if self.players[pidx].damage.len() >= self.players[1 - pidx].damage.len() && !self.players[pidx].damage.is_empty() {
                    let dmg = self.players[pidx].damage.clone();
                    if let Some(d) = self.choose_one(pidx, "HEAL trigger: choose damage card to heal", &dmg)? {
                        self.move_card(d, "drop", None, Some(true), false, false, false);
                        self.log("  Healed 1 damage!");
                    }
                }
                self.trigger_power(pidx, "HEAL", pw)?;
            }
            TriggerType::Front => {
                for u in if barred { vec![] } else { self.units_in(pidx, "front") } {
                    self.note_past("trigger power", u, "", "");
                    self.add_mods(u, &StatMods { power: pw, ..Default::default() }, Duration::Turn);
                }
            }
            TriggerType::Over => {
                self.move_card(uid, "removed", None, Some(true), false, false, false);
                self.draw(pidx, 1);
                let units = if barred { vec![] } else { self.trigger_units(pidx) };
                if let Some(u) = self.choose_one(pidx, "OVER trigger: choose a unit for Power +100,000,000!", &units)? {
                    self.add_mods(u, &StatMods { power: 100_000_000, ..Default::default() }, Duration::Turn);
                }
                if from_drive {
                    if let Some(AbilityEffect::Scripted(func)) = over_eff {
                        let mut ctx = AbilityCtx::new(self, uid, EventData::default());
                        func(&mut ctx);
                    }
                }
            }
        }
        Ok(())
    }

    pub fn g_assist(&mut self, pidx: usize) -> Result<(), EngineStop> {
        let vg_g = self.vanguard(pidx).map(|u| self.grade_of(u)).unwrap_or(0);
        if vg_g >= 3 || self.players[pidx].hand.len() < 2 { return Ok(()); }
        let has_next = self.players[pidx].hand.iter().any(|&u| self.cards.get(&u).map(|c| c.def.is_unit() && c.def.grade == vg_g + 1).unwrap_or(false));
        if has_next { return Ok(()); }
        if !self.ask_yesno(pidx, &format!("G Assist: no grade {} in hand. Look at top 5?", vg_g + 1), None)? {
            return Ok(());
        }
        let deck = &self.players[pidx].deck;
        let mut top = Vec::new();
        for i in 0..5 {
            if deck.len() > i { top.push(deck[deck.len() - 1 - i]); }
        }
        let ok: Vec<u64> = top.into_iter().filter(|&u| self.cards.get(&u).map(|c| c.def.is_unit() && c.def.grade == vg_g + 1).unwrap_or(false)).collect();
        let picked = self.choose_cards(pidx, &format!("G Assist: pick a grade {}", vg_g + 1), &ok, 0, 1)?;
        if let Some(&u) = picked.first() {
            self.move_card(u, "hand", None, Some(true), false, false, false);
            let hand = self.players[pidx].hand.clone();
            let rm = self.choose_cards(pidx, "G Assist: remove 2 cards from hand", &hand, 2, 2)?;
            for r in rm {
                self.move_card(r, "removed", None, Some(true), false, false, false);
            }
        }
        self.shuffle(pidx);
        self.check_timing()?;
        Ok(())
    }

    pub fn end_phase(&mut self, pidx: usize) -> Result<(), EngineStop> {
        // again and again, as long as there are G units on the circles (9.11.1.1)
        for p in 0..2 {
            while let Some(u) = self.units_in(p, "field").into_iter().find(|u| self.cards.get(u).is_some_and(|c| c.def.card_type == CardType::G)) {
                self.move_card(u, "gzone", None, Some(true), false, false, false);
                if self.zone_of(u) == "VC" || self.zone_of(u) == "RC" { break; }
            }
        }
        // locked cards come back and Music orders leave before what happens "at the end of the turn" (9.11.3 to 9.11.8)
        self.unlock_for_turn_end(pidx);
        for u in [0, 1].map(|p| self.players[p].music.clone()).concat() { self.end_music(u); }
        self.check_timing()?;
        self.until_all_ended(vec![EventData { name: "end_phase".into(), player: Some(pidx), ..Default::default() }], false)?;
        self.expire(Duration::Turn);
        self.pending.clear();
        self.flush(None);
        Ok(())
    }
}
