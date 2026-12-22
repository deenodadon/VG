use crate::cards::{CardType, Duration, StatMods};
use crate::engine::state::{is_front_circle, EventData, GameState};

pub struct AbilityCtx<'a> {
    pub game_mut: Option<&'a mut GameState>,
    pub game_ref: &'a GameState,
    pub card_uid: u64,
    pub me_idx: usize,
    pub opp_idx: usize,
    pub ev: EventData,
    pub ev_by: Option<String>,
    pub ev_from: Option<String>,
    pub ev_player: Option<usize>,
}

impl<'a> AbilityCtx<'a> {
    pub fn new(game: &'a mut GameState, card_uid: u64, ev: EventData) -> Self {
        let me_idx = game.cards.get(&card_uid).map(|c| c.owner).unwrap_or(0);
        let opp_idx = 1 - me_idx;
        let ev_by = ev.by.clone();
        let ev_from = ev.from.clone();
        let ev_player = ev.player;
        // Safety: we only ever access game_mut when constructed via new().
        // To stay 100% safe Rust without raw pointers, store None in game_ref via re-borrow helpers.
        let _ = game_ref_dummy();
        let ptr: *const GameState = game as *const GameState;
        AbilityCtx {
            game_mut: Some(game),
            game_ref: unsafe { &*ptr },
            card_uid,
            me_idx,
            opp_idx,
            ev,
            ev_by,
            ev_from,
            ev_player,
        }
    }

    pub fn readonly(game: &'a GameState, card_uid: u64, ev: EventData) -> Self {
        let me_idx = game.cards.get(&card_uid).map(|c| c.owner).unwrap_or(0);
        let ev_by = ev.by.clone();
        let ev_from = ev.from.clone();
        let ev_player = ev.player;
        AbilityCtx {
            game_mut: None,
            game_ref: game,
            card_uid,
            me_idx,
            opp_idx: 1 - me_idx,
            ev,
            ev_by,
            ev_from,
            ev_player,
        }
    }

    fn gs(&self) -> &GameState {
        if let Some(ref g) = self.game_mut {
            g
        } else {
            self.game_ref
        }
    }

    pub fn lb(&self, n: usize) -> bool {
        self.gs().players[self.me_idx].damage.len() >= n
    }
    pub fn gb(&self, n: usize) -> bool {
        self.gs().gb_count(self.me_idx) >= n
    }
    pub fn my_turn(&self) -> bool {
        self.gs().turn_player == self.me_idx
    }
    pub fn opp_turn(&self) -> bool {
        self.gs().turn_player != self.me_idx
    }
    pub fn went_second(&self) -> bool {
        !self.gs().players[self.me_idx].went_first
    }
    pub fn vg_grade(&self, pidx: usize) -> i32 {
        self.gs().vanguard(pidx).map(|u| self.gs().grade_of(u)).unwrap_or(-1)
    }
    pub fn vg_id_is(&self, id: &str) -> bool {
        self.gs()
            .vanguard(self.me_idx)
            .and_then(|u| self.gs().cards.get(&u))
            .map(|c| c.def.id == id)
            .unwrap_or(false)
    }
    pub fn vg_is_g_unit(&self) -> bool {
        self.gs()
            .vanguard(self.me_idx)
            .and_then(|u| self.gs().cards.get(&u))
            .map(|c| c.def.card_type == CardType::G)
            .unwrap_or(false)
    }
    pub fn owner_of(&self, uid: u64) -> usize {
        self.gs().cards.get(&uid).map(|c| c.owner).unwrap_or(0)
    }
    pub fn zone_of(&self, uid: u64) -> Option<String> {
        self.gs().cards.get(&uid).map(|c| c.zone.clone())
    }
    pub fn circle_of(&self, uid: u64) -> Option<String> {
        self.gs().cards.get(&uid).and_then(|c| c.circle.clone())
    }
    pub fn is_on_field(&self, uid: u64) -> bool {
        self.gs().cards.get(&uid).map(|c| c.zone == "field").unwrap_or(false)
    }
    pub fn is_front(&self, uid: u64) -> bool {
        self.gs()
            .cards
            .get(&uid)
            .and_then(|c| c.circle.as_deref())
            .map(is_front_circle)
            .unwrap_or(false)
    }
    pub fn vanguard_uid(&self, pidx: usize) -> Option<u64> {
        self.gs().vanguard(pidx)
    }
    pub fn units(&self, pidx: usize, where_tag: &str) -> Vec<u64> {
        self.gs().units_in(pidx, where_tag)
    }
    pub fn battle_targets(&self) -> Vec<u64> {
        self.gs().battle.as_ref().map(|b| b.targets.clone()).unwrap_or_default()
    }
    pub fn boosted_uid(&self) -> Option<u64> {
        self.ev.boosted.or_else(|| self.gs().battle.as_ref().map(|b| b.attacker))
    }
    pub fn attacking_vanguard(&self) -> bool {
        self.gs()
            .battle
            .as_ref()
            .map(|b| {
                b.targets.iter().any(|&t| {
                    self.gs().cards.get(&t).and_then(|c| c.circle.as_deref()) == Some("VC")
                })
            })
            .unwrap_or(false)
    }
    pub fn ev_target_is_my_vg(&self) -> bool {
        self.ev
            .card
            .and_then(|u| self.gs().cards.get(&u))
            .map(|c| c.owner == self.me_idx && c.circle.as_deref() == Some("VC"))
            .unwrap_or(false)
    }
    pub fn ev_by_same_clan(&self) -> bool {
        let my_clan = self.gs().cards.get(&self.card_uid).map(|c| c.def.clan.as_str()).unwrap_or("");
        let by_clan = self.ev.by_uid.and_then(|u| self.gs().cards.get(&u)).map(|c| c.def.clan.as_str()).unwrap_or("");
        !my_clan.is_empty() && my_clan == by_clan
    }
    pub fn has_opp_rg_grade_lte(&self, max_g: i32) -> bool {
        let g = self.gs();
        g.units_in(self.opp_idx, "RC").into_iter().any(|u| g.grade_of(u) <= max_g)
    }
    pub fn has_faceup_gguard(&self) -> bool {
        let g = self.gs();
        g.players[self.me_idx]
            .gzone
            .iter()
            .any(|&u| g.cards.get(&u).map(|c| c.face_up && c.def.gguardian).unwrap_or(false))
    }
    pub fn hand_len(&self, pidx: usize) -> usize {
        self.gs().players[pidx].hand.len()
    }
    pub fn soul_len(&self, pidx: usize) -> usize {
        self.gs().players[pidx].soul.len()
    }
    pub fn drop_len(&self, pidx: usize) -> usize {
        self.gs().players[pidx].drop.len()
    }
    pub fn order_len(&self, pidx: usize) -> usize {
        self.gs().players[pidx].order.len()
    }
    pub fn bind_len(&self, pidx: usize) -> usize {
        self.gs().players[pidx].bind.len()
    }
    pub fn damage_len(&self, pidx: usize) -> usize {
        self.gs().players[pidx].damage.len()
    }
    pub fn ritual_count(&self, pidx: usize) -> usize {
        let g = self.gs();
        g.players[pidx]
            .drop
            .iter()
            .filter(|&&u| g.cards.get(&u).map(|c| c.def.grade == 1).unwrap_or(false))
            .count()
    }
    pub fn called_this_turn(&self, pidx: usize) -> usize {
        self.gs().players[pidx].called_this_turn
    }
    pub fn darkness_active(&self, pidx: usize) -> bool {
        self.gs().players[pidx].soul_put_non_ride_this_turn
    }
    pub fn dark_device_active(&self) -> bool {
        let g = self.gs();
        let opp_circle = match g.cards.get(&self.card_uid).and_then(|c| c.circle.as_deref()) {
            Some("FL") | Some("BL") => ("FR", "BR"),
            Some("FR") | Some("BR") => ("FL", "BL"),
            Some("VC") | Some("BC") => ("VC", "BC"),
            _ => return false,
        };
        let opp = &g.players[self.opp_idx];
        for cn in [opp_circle.0, opp_circle.1] {
            if let Some(&u) = opp.circles.get(cn) {
                if g.cards.get(&u).map(|c| !c.rest && !c.locked).unwrap_or(false) {
                    return false;
                }
            }
        }
        true
    }
    pub fn persona_rode_this_turn(&self, pidx: usize) -> bool {
        self.gs().players[pidx].persona_ride
    }
    pub fn rode_this_turn(&self, pidx: usize) -> bool {
        self.gs().players[pidx].rode_this_turn
    }
    pub fn strode_this_turn(&self, pidx: usize) -> bool {
        self.gs().players[pidx].strode
    }
    pub fn vg_name_has(&self, pidx: usize, needle_low: &str) -> bool {
        self.gs()
            .vanguard(pidx)
            .and_then(|u| self.gs().cards.get(&u))
            .map(|c| c.def.name.to_lowercase().contains(needle_low))
            .unwrap_or(false)
    }
    pub fn vg_name_is(&self, pidx: usize, exact_low: &str) -> bool {
        self.gs()
            .vanguard(pidx)
            .and_then(|u| self.gs().cards.get(&u))
            .map(|c| c.def.name.to_lowercase() == exact_low)
            .unwrap_or(false)
    }
    pub fn rg_name_has(&self, pidx: usize, needle_low: &str) -> bool {
        let g = self.gs();
        g.units_in(pidx, "RC")
            .into_iter()
            .any(|u| g.cards.get(&u).map(|c| c.def.name.to_lowercase().contains(needle_low)).unwrap_or(false))
    }
    pub fn is_in_back_row(&self, uid: u64) -> bool {
        self.gs()
            .cards
            .get(&uid)
            .and_then(|c| c.circle.as_deref())
            .map(|cn| !is_front_circle(cn) && cn != "GC")
            .unwrap_or(false)
    }
    pub fn is_boosted(&self, uid: u64) -> bool {
        self.gs()
            .battle
            .as_ref()
            .map(|b| b.attacker == uid && b.booster.is_some())
            .unwrap_or(false)
    }

    // Mutating effect helpers
    pub fn log(&mut self, msg: String) {
        if let Some(ref mut g) = self.game_mut { g.log(msg); }
    }
    pub fn draw(&mut self, n: usize) {
        if let Some(ref mut g) = self.game_mut { g.draw(self.me_idx, n); }
    }
    pub fn soul_charge(&mut self, n: usize) {
        if let Some(ref mut g) = self.game_mut {
            let mut moved = false;
            for _ in 0..n {
                if let Some(&t) = g.players[self.me_idx].deck.last() {
                    g.move_card(t, "soul", None, Some(true), false, false, false);
                    moved = true;
                }
            }
            if moved {
                g.players[self.me_idx].soul_put_non_ride_this_turn = true;
            }
            let pname = g.players[self.me_idx].name.clone();
            g.log(format!("{} Soul-Charges {}.", pname, n));
        }
    }
    pub fn counter_charge(&mut self, n: usize) {
        if let Some(ref mut g) = self.game_mut {
            let list: Vec<u64> = g.players[self.me_idx]
                .damage
                .iter()
                .copied()
                .filter(|&u| g.cards.get(&u).map(|c| !c.face_up).unwrap_or(false))
                .collect();
            let k = n.min(list.len());
            if let Ok(picked) = g.choose_cards(self.me_idx, "Counter-Charge: choose face-down damage", &list, k, k) {
                for u in picked {
                    if let Some(c) = g.cards.get_mut(&u) { c.face_up = true; }
                }
            }
        }
    }
    pub fn energy_charge(&mut self, n: usize) {
        if let Some(ref mut g) = self.game_mut {
            let p = &mut g.players[self.me_idx];
            p.energy = (p.energy + n).min(p.energy_max);
            let pname = p.name.clone();
            let en = p.energy;
            g.log(format!("{} Energy-Charges {} (energy {}).", pname, n, en));
        }
    }
    pub fn add_mods(&mut self, uids: &[u64], mods: &StatMods, dur: Duration) {
        if let Some(ref mut g) = self.game_mut {
            for &u in uids {
                g.add_mods(u, mods, dur);
            }
        }
    }
    pub fn stand_unit(&mut self, uid: u64) {
        if let Some(ref mut g) = self.game_mut {
            if let Some(c) = g.cards.get_mut(&uid) {
                if c.zone == "field" { c.rest = false; }
            }
        }
    }
    pub fn retire_unit(&mut self, uid: u64) {
        if let Some(ref mut g) = self.game_mut { g.retire_unit(uid); }
    }
    pub fn move_to_soul(&mut self, uid: u64) {
        if let Some(ref mut g) = self.game_mut {
            g.move_card(uid, "soul", None, Some(true), false, false, false);
            g.players[self.me_idx].soul_put_non_ride_this_turn = true;
        }
    }
    pub fn cannot_be_hit(&mut self, uid: u64) {
        if let Some(ref mut g) = self.game_mut {
            let name = g.cards.get(&uid).map(|c| c.def.name.clone()).unwrap_or_default();
            if let Some(ref mut b) = g.battle {
                b.no_hit.insert(uid);
            }
            g.log(format!("  {} cannot be hit this battle!", name));
        }
    }
    pub fn restrict_guard(&mut self, min_grade: i32) {
        if let Some(ref mut g) = self.game_mut {
            if let Some(ref mut b) = g.battle {
                b.guard_grade_limit = Some(min_grade);
            }
            g.log(format!("  Opponent cannot call grade {}+ from hand to (GC)!", min_grade));
        }
    }
    pub fn choose_one(&mut self, list: &[u64], prompt: &str) -> Option<u64> {
        if let Some(ref mut g) = self.game_mut {
            g.choose_one(self.me_idx, prompt, list).ok().flatten()
        } else {
            None
        }
    }
    pub fn choose_opp_units<F>(&mut self, where_tag: &str, min: usize, max: usize, prompt: &str, filter: F) -> Vec<u64>
    where
        F: Fn(&GameState, u64) -> bool,
    {
        if let Some(ref mut g) = self.game_mut {
            let list: Vec<u64> = g.units_in(self.opp_idx, where_tag).into_iter().filter(|&u| filter(g, u)).collect();
            g.choose_cards(self.me_idx, prompt, &list, min, max).unwrap_or_default()
        } else {
            Vec::new()
        }
    }
    pub fn superior_call(&mut self, card_uid: u64, rest: bool) {
        if let Some(ref mut g) = self.game_mut {
            let circles = g.rc_circles(self.me_idx);
            if circles.is_empty() { return; }
            let items = g.circle_items(self.me_idx, &circles);
            let cname = g.cards.get(&card_uid).map(|c| c.def.name.clone()).unwrap_or_default();
            let chosen = g.ask(crate::engine::protocol::DecisionRequest {
                seq: 0,
                kind: crate::engine::protocol::DecisionKind::Select,
                player: self.me_idx,
                phase: g.phase.clone(),
                prompt: format!("Call {} to which circle?", cname),
                options: items.clone(),
                min: 1,
                max: 1,
                standby: false,
                source_uid: Some(card_uid),
                is_circle_choice: true,
                error: None,
            });
            if let Ok((idxs, _)) = chosen {
                if let Some(&i) = idxs.first() {
                    if let Some(cn) = items.get(i).and_then(|o| o.circle.clone()) {
                        let from = g.zone_tag(card_uid);
                        if let Some(occ) = g.players[self.me_idx].circles.get(&cn).copied() {
                            g.retire_unit(occ);
                        }
                        g.move_card(card_uid, "field", Some(&cn), Some(true), false, rest, false);
                        let pname = g.players[self.me_idx].name.clone();
                        g.log(format!("{} calls {} to {}.", pname, cname, cn));
                        g.emit(EventData { name: "placed".into(), card: Some(card_uid), by: Some("call".into()), from: Some(from.clone()), ..Default::default() });
                        g.emit(EventData { name: "called".into(), card: Some(card_uid), from: Some(from), ..Default::default() });
                    }
                }
            }
        }
    }
    pub fn call_from_zone(&mut self, zone: &str, min: usize, max: usize) {
        if let Some(ref mut g) = self.game_mut {
            let list: Vec<u64> = g.players[self.me_idx]
                .zone_vec(zone)
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .filter(|&u| g.cards.get(&u).map(|c| c.def.is_unit()).unwrap_or(false))
                .collect();
            if let Ok(picked) = g.choose_cards(self.me_idx, &format!("Choose unit(s) to call from {}", zone), &list, min, max) {
                for u in picked {
                    let mut inner = AbilityCtx::new(g, u, EventData::default());
                    inner.superior_call(u, false);
                }
            }
        }
    }
    pub fn look_top(&mut self, count: usize, max: usize, to_call: bool, max_grade: Option<i32>) {
        if let Some(ref mut g) = self.game_mut {
            let deck = &g.players[self.me_idx].deck;
            let mut top = Vec::new();
            for i in 0..count {
                if deck.len() > i {
                    top.push(deck[deck.len() - 1 - i]);
                }
            }
            let eligible: Vec<u64> = top
                .iter()
                .copied()
                .filter(|&u| {
                    g.cards.get(&u).map(|c| {
                        let ok_t = !to_call || c.def.is_unit();
                        let ok_g = max_grade.map_or(true, |mg| c.def.grade <= mg);
                        ok_t && ok_g
                    }).unwrap_or(false)
                })
                .collect();
            let picked = g.choose_cards(self.me_idx, &format!("Look at top {} cards", count), &eligible, 0, max).unwrap_or_default();
            for u in picked {
                if to_call {
                    let mut inner = AbilityCtx::new(g, u, EventData::default());
                    inner.superior_call(u, false);
                } else {
                    g.move_card(u, "hand", None, Some(true), false, false, false);
                }
            }
            for u in top {
                if g.cards.get(&u).map(|c| c.zone == "deck").unwrap_or(false) {
                    g.move_card(u, "deck", None, Some(false), true, false, false);
                }
            }
        }
    }
    pub fn search_deck(&mut self, max: usize, to_call: bool, max_grade: Option<i32>) {
        if let Some(ref mut g) = self.game_mut {
            let eligible: Vec<u64> = g.players[self.me_idx]
                .deck
                .iter()
                .copied()
                .filter(|&u| {
                    g.cards.get(&u).map(|c| {
                        let ok_t = !to_call || c.def.is_unit();
                        let ok_g = max_grade.map_or(true, |mg| c.def.grade <= mg);
                        ok_t && ok_g
                    }).unwrap_or(false)
                })
                .collect();
            let picked = g.choose_cards(self.me_idx, "Search your deck", &eligible, 0, max).unwrap_or_default();
            for u in picked {
                if to_call {
                    let mut inner = AbilityCtx::new(g, u, EventData::default());
                    inner.superior_call(u, false);
                } else {
                    g.move_card(u, "hand", None, Some(true), false, false, false);
                }
            }
            g.shuffle(self.me_idx);
        }
    }
}

fn game_ref_dummy() {}
