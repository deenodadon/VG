//! Mechanics beyond the basic zones: locked and deleted cards, tokens,
//! tickets, crests, circle markers, attached cards (originalDress, gauges,
//! arms), imprisoning and Time Leap. Section numbers are from the
//! Comprehensive Rules.
use crate::cards::{AbilityDef, AbilityKind, CardDef, CardType, Duration, StatMods};
use crate::engine::ctx::AbilityCtx;
use crate::engine::protocol::{AnimEvent, DecisionKind, DecisionOption, DecisionRequest};
use crate::engine::state::{column_of, EngineStop, EventData, GameState};
use std::collections::HashMap;
use std::sync::OnceLock;

/// Tokens, tickets and crests as the official card list prints them.
fn tokens() -> &'static HashMap<(String, bool), CardDef> {
    static T: OnceLock<HashMap<(String, bool), CardDef>> = OnceLock::new();
    T.get_or_init(|| {
        let recs: Vec<crate::cards::CardDataRecord> = serde_json::from_str(include_str!("../cards/tokens.json")).unwrap_or_default();
        recs.into_iter()
            .map(|r| {
                let mut d = CardDef::from_record(r);
                let crest = d.card_type == CardType::Crest;
                d.pseudo = Some(if crest { "crest" } else if d.name.ends_with(" Shield") { "ticket" } else { "token" }.into());
                if d.is_unit() { d.shield = 0; }
                ((d.name.to_lowercase().replace('"', "'"), crest), d)
            })
            .collect()
    })
}

pub fn token_defs() -> impl Iterator<Item = &'static CardDef> { tokens().values() }

pub fn token_known(name: &str, crest: bool) -> bool { tokens().contains_key(&(crate::cards::effects::low(name), crest)) }

/// Where a pseudo-card may exist; anywhere else it is erased (15.2.4).
pub fn pseudo_may_be(kind: &str, zone: &str, circle: Option<&str>) -> bool {
    match kind {
        "token" => matches!(zone, "field" | "order" | "attached"),
        "ticket" => matches!(zone, "hand" | "order" | "trigger"),
        "crest" => zone == "crest",
        _ => zone == "hand" || (zone == "field" && circle == Some("GC")),
    }
}

impl GameState {
    /// Create a token, ticket or crest in a zone ("field" goes through `call_token`).
    pub fn create_pseudo(&mut self, pidx: usize, name: &str, zone: &str) -> Option<u64> {
        let def = tokens().get(&(crate::cards::effects::low(name), zone == "crest"))?.clone();
        self.hear(&def.abilities);
        let uid = self.new_card("TOKEN", pidx, zone);
        let shown = def.name.clone();
        if let Some(c) = self.cards.get_mut(&uid) { c.def = def.into(); c.face_up = true; }
        let p = self.players[pidx].name.clone();
        self.log(format!("  {} gets: {}.", p, shown));
        if zone == "crest" { self.rewrite_vanguards(pidx, uid); }
        Some(uid)
    }

    /// "All of your cards with the same card name as your vanguard become Grade 3/Power 13000/Critical 1 units with ...":
    /// such a crest also bars other names from (VC), so the cards it means stay the same.
    fn rewrite_vanguards(&mut self, pidx: usize, crest: u64) {
        let abs: Vec<crate::cards::AbilityDef> = self.cards[&crest].def.abilities.iter().filter(|a| a.zones.iter().any(|z| z.starts_with("become:")))
            .map(|a| { let mut a = a.clone(); a.zones = a.zones.iter().map(|z| z.trim_start_matches("become:").to_string()).collect(); a }).collect();
        if abs.is_empty() { return; }
        let Some(name) = self.vanguard(pidx).map(|v| self.cards[&v].def.name.clone()) else { return; };
        self.hear(&abs);
        for c in self.cards.values_mut().filter(|c| c.owner == pidx && c.def.name == name && c.def.is_unit()) {
            let d = &mut c.def;
            (d.grade, d.power, d.shield, d.critical, d.skill, d.persona) = (3, 13000, 0, 1, Some(crate::cards::SkillIcon::Twin), true);
            (d.trigger, d.sentinel) = (None, false);
            d.abilities = abs.clone();
            d.rules = Default::default();
            c.used.clear();
        }
        self.log(format!("  Every \"{}\" of theirs becomes a grade 3 with 13000 power, twin drive and persona ride.", name));
    }

    /// 15.4.6.1: the token is created on the circle it is called to.
    pub fn call_token(&mut self, pidx: usize, name: &str, rest: bool, spot: &Spot) -> Result<Option<u64>, EngineStop> {
        if !token_known(name, false) { return Ok(None); }
        let Some(circle) = self.pick_spot(pidx, name, None, spot)? else { return Ok(None); };
        let Some(uid) = self.create_pseudo(pidx, name, "removed") else { return Ok(None); };
        self.call_unit(pidx, uid, &circle, true);
        if rest { self.set_rest(uid, true); }
        Ok(Some(uid))
    }

    /// Circles a card may be called to under the wording of an effect.
    pub fn spots(&self, pidx: usize, spot: &Spot) -> Vec<String> {
        let mut v = self.rc_circles(pidx);
        let taken = |c: &String| self.players[pidx].circles.contains_key(c);
        if spot.open { v = self.open_circles(pidx); }
        if let Some(f) = spot.front { v.retain(|c| crate::engine::state::is_front_circle(c) == f); }
        if spot.center { v.retain(|c| c == "BC"); }
        if let Some(l) = spot.left { v.retain(|c| matches!((c.as_str(), l), ("FL" | "BL", true) | ("FR" | "BR", false))); }
        if spot.taken { v.retain(taken); }
        if spot.extra { v.retain(|c| c.starts_with('A')); }
        if let Some(m) = &spot.mark { v.retain(|c| self.marks_on(pidx, c, m) > 0); }
        if let Some(cs) = &spot.columns { v.retain(|c| column_of(pidx, c).is_some_and(|x| cs.contains(&x))); }
        if let Some(cn) = &spot.not { v.retain(|c| c != cn); }
        v
    }

    pub fn pick_spot(&mut self, pidx: usize, name: &str, uid: Option<u64>, spot: &Spot) -> Result<Option<String>, EngineStop> {
        let mut circles = self.spots(pidx, spot);
        if let Some(u) = uid { circles = self.call_circles(pidx, u, circles, false); }
        if circles.is_empty() {
            self.log("  There is no rear-guard circle for it.");
            return Ok(None);
        }
        if circles.len() == 1 { return Ok(circles.into_iter().next()); }
        let items = self.circle_items(pidx, &circles);
        let (idx, _) = self.ask(DecisionRequest {
            seq: 0,
            kind: DecisionKind::Select,
            player: pidx,
            phase: self.phase.clone(),
            prompt: format!("Call {} to which circle?", name),
            options: items.clone(),
            min: 1,
            max: 1,
            standby: false,
            source_uid: uid,
            is_circle_choice: true,
            error: None,
        })?;
        Ok(idx.first().and_then(|&i| items.get(i)).and_then(|o| o.circle.clone()))
    }

    // ── lock (7.30, 7.31) ──

    pub fn locked_on(&self, pidx: usize, circle: &str) -> Option<u64> {
        self.players[pidx].locked.iter().copied().find(|u| self.cards.get(u).is_some_and(|c| c.circle.as_deref() == Some(circle)))
    }

    pub fn lock(&mut self, uid: u64, omega: bool) -> bool {
        let Some(c) = self.cards.get(&uid) else { return false; };
        let (owner, circle, name) = (c.owner, c.circle.clone(), c.def.name.clone());
        if self.zone_of(uid) != "RC" { return false; }
        let (pseudo, is_g) = (c.def.pseudo.is_some(), c.def.card_type == CardType::G);
        self.log(format!("  {} is locked!", name));
        if pseudo || is_g { self.move_card(uid, "drop", None, None, false, false, false); return true; }
        self.drop_attached(uid);
        self.detach(uid);
        self.part(uid);
        self.clear_card(uid);
        if let Some(c) = self.cards.get_mut(&uid) {
            c.zone = "locked".into();
            c.circle = circle;
            c.face_up = false;
            c.rest = false;
            if omega { c.flags.insert("omega".into()); }
        }
        self.players[owner].locked.push(uid);
        self.emit(EventData { name: "locked".into(), card: Some(uid), ..Default::default() });
        true
    }

    /// a card from another zone goes to a circle face down, as a locked card
    pub fn put_locked(&mut self, uid: u64, spot: &Spot) -> bool {
        let Some(owner) = self.cards.get(&uid).map(|c| c.owner) else { return false; };
        let spots = self.spots(owner, spot);
        if spots.is_empty() { return false; }
        // not a call: nothing sees it being placed
        let items = self.circle_items(owner, &spots);
        let labels: Vec<String> = items.iter().map(|i| i.label.clone()).collect();
        let i = if spots.len() > 1 { self.choose_text(owner, "Put the locked card on which circle?", &labels, Some(uid)).unwrap_or(0) } else { 0 };
        let Some(circle) = spots.get(i).cloned() else { return false; };
        if let Some(old) = self.players[owner].circles.get(&circle).copied() { self.retire_unit(old); }
        self.move_card(uid, "locked", None, Some(false), false, false, false);
        if let Some(c) = self.cards.get_mut(&uid) { c.circle = Some(circle); }
        if !self.players[owner].locked.contains(&uid) { self.players[owner].locked.push(uid); }
        let at = self.cards[&uid].circle.clone().unwrap_or_default();
        self.cover_music(owner, &at);
        self.log("  A card is put down as a locked card!");
        self.emit(EventData { name: "locked".into(), card: Some(uid), ..Default::default() });
        true
    }

    pub fn unlock(&mut self, uid: u64) -> bool {
        let Some((owner, Some(circle), name)) = self.cards.get(&uid).filter(|c| c.zone == "locked").map(|c| (c.owner, c.circle.clone(), c.def.name.clone())) else { return false; };
        self.players[owner].locked.retain(|&u| u != uid);
        if let Some(c) = self.cards.get_mut(&uid) {
            c.zone = "field".into();
            c.face_up = true;
            c.rest = false;
            c.flags.clear();
        }
        self.players[owner].circles.insert(circle, uid);
        self.log(format!("  {} is unlocked.", name));
        self.emit(EventData { name: "unlocked".into(), card: Some(uid), ..Default::default() });
        true
    }

    /// At the end of a player's turn their locked cards unlock and deleted units recover.
    pub fn unlock_for_turn_end(&mut self, pidx: usize) {
        for u in self.players[pidx].locked.clone() {
            let omega = self.cards.get_mut(&u).is_some_and(|c| c.flags.remove("omega"));
            if !omega { self.unlock(u); }
        }
        for u in self.units_in(pidx, "field") {
            if let Some(c) = self.cards.get_mut(&u) { c.flags.remove("deleted"); }
        }
    }

    /// Forget everything that was given to a card, as when it changes zones.
    pub fn clear_card(&mut self, uid: u64) {
        if let Some(c) = self.cards.get_mut(&uid) {
            c.mods.clear();
            c.flags.clear();
        }
        self.drop_abilities(uid, |a| a.granted.is_some());
    }

    /// Remove abilities, keeping "used this turn" on the right ones.
    pub fn drop_abilities(&mut self, uid: u64, gone: impl Fn(&AbilityDef) -> bool) {
        let Some(c) = self.cards.get_mut(&uid) else { return; };
        if !c.def.abilities.iter().any(&gone) { return; }
        let (mut used, mut kept) = (std::collections::HashSet::new(), Vec::new());
        for (i, a) in std::mem::take(&mut c.def.abilities).into_iter().enumerate() {
            if gone(&a) { continue; }
            if c.used.contains(&i) { used.insert(kept.len()); }
            kept.push(a);
        }
        c.def.abilities = kept;
        c.used = used;
    }

    /// "That unit loses all of its abilities": it counts as not having them (7.14.2), those it was
    /// given before included; [Boost] and [Intercept] are abilities, too (14.4.1, 14.5.1).
    /// `barred`: "and cannot gain them".
    pub fn lose_abilities(&mut self, uid: u64, kinds: &[&str], barred: bool, dur: Duration) {
        let Some(name) = self.cards.get(&uid).filter(|c| c.zone == "field").map(|c| c.def.name.clone()) else { return; };
        let kind = |a: &AbilityDef| match a.kind { AbilityKind::Auto => "auto", AbilityKind::Act => "act", _ => "cont" };
        self.drop_abilities(uid, |a| a.granted.is_some() && a.from_cont.is_none() && kinds.contains(&kind(a)));
        let mut flags: Vec<String> = kinds.iter().map(|k| format!("lose_{}", k)).collect();
        flags.extend(kinds.iter().map(|k| format!("lose_given_{}", k)));
        if kinds.contains(&"cont") { flags.extend(["no_boosting", "no_intercept"].map(String::from)); }
        if barred { flags.push("no_gain".into()); }
        self.hears.insert("cont:lose_auto".into());
        self.add_mods(uid, &StatMods { flags, ..Default::default() }, dur);
        let all = kinds.len() == 3;
        self.log(format!("  {} loses all of its {}abilities.", name, if all { String::new() } else { format!("{} ", kinds.iter().map(|k| format!("[{}]", k.to_uppercase())).collect::<Vec<_>>().join(" and ")) }));
        self.sync_grants();
    }

    /// Puts this card onto (VC) as a heart under the G unit there (6.5.2).
    pub fn place_as_heart(&mut self, uid: u64) -> bool {
        let Some((owner, id, image)) = self.cards.get(&uid).filter(|c| c.def.is_unit() && c.def.card_type != CardType::G && c.zone != "field").map(|c| (c.owner, c.def.id.clone(), c.def.image.clone())) else { return false; };
        if !self.players[owner].circles.get("VC").and_then(|v| self.cards.get(v)).is_some_and(|v| v.def.card_type == CardType::G) { return false; }
        let (from, from_zone) = (self.zone_tag(uid), self.cards[&uid].zone.clone());
        self.detach(uid);
        if let Some(c) = self.cards.get_mut(&uid) {
            c.mods.clear();
            c.flags.clear();
            c.used.clear();
            (c.zone, c.circle, c.heart, c.rest, c.face_up) = ("field".into(), Some("VC".into()), true, false, true);
        }
        self.players[owner].hearts.push(uid);
        self.note_past("put", uid, &from, "heart");
        self.push_anim(AnimEvent::CardMoved { uid, card_id: id, image, owner, from_zone, from_circle: None, to_zone: "field".into(), to_circle: Some("VC".into()), face_up: true });
        let name = self.describe(uid);
        self.log(format!("  {} is placed on (VC) as a heart.", name));
        true
    }

    // ── cards attached to a unit ──

    pub fn attach(&mut self, host: u64, uid: u64, kind: &str) {
        if !self.cards.get(&host).is_some_and(|c| c.zone == "field") { return; }
        self.move_card(uid, "attached", None, Some(kind != "gauge"), false, false, false);
        if let Some(h) = self.cards.get_mut(&host) { h.attached.push((kind.to_string(), uid)); }
    }

    pub fn host_of(&self, uid: u64) -> Option<u64> {
        let c = self.cards.get(&uid)?;
        if c.zone != "attached" { return None; }
        self.units_in(c.owner, "field").into_iter().find(|h| self.cards[h].attached.iter().any(|a| a.1 == uid))
    }

    pub fn attached(&self, host: u64, kind: &str) -> Vec<u64> {
        self.cards.get(&host).map(|c| c.attached.iter().filter(|a| a.0 == kind).map(|a| a.1).collect()).unwrap_or_default()
    }

    /// When a unit leaves the field, the cards attached to it go to the drop zone.
    pub fn drop_attached(&mut self, host: u64) {
        let list = self.cards.get_mut(&host).map(|c| std::mem::take(&mut c.attached)).unwrap_or_default();
        for (_, u) in list { self.move_card(u, "drop", None, Some(true), false, false, false); }
    }

    // ── circle markers (15.8) ──

    pub fn put_mark(&mut self, pidx: usize, circle: &str, name: &str) {
        self.players[pidx].marks.entry(circle.to_string()).or_default().push(name.to_lowercase());
        let p = self.players[pidx].name.clone();
        self.log(format!("  {} puts a {} marker on {}.", p, name, crate::engine::state::circle_name(circle)));
    }

    pub fn marks_on(&self, pidx: usize, circle: &str, name: &str) -> usize {
        // any marker at all
        if name == "*" { return self.players[pidx].markers.get(circle).map(|v| v.len()).unwrap_or(0) + self.players[pidx].marks.get(circle).map(|v| v.len()).unwrap_or(0); }
        if matches!(name, "force" | "accel" | "protect") {
            let is = |g: &crate::engine::state::GiftMarker| g.clan.label().eq_ignore_ascii_case(name);
            return self.players[pidx].markers.get(circle).map(|v| v.iter().filter(|m| is(m)).count()).unwrap_or(0);
        }
        self.players[pidx].marks.get(circle).map(|v| v.iter().filter(|m| m.as_str() == name).count()).unwrap_or(0)
    }

    pub fn marks_total(&self, pidx: usize, name: &str) -> usize {
        if let Some(n) = name.strip_suffix("@vc") { return self.marks_on(pidx, "VC", n); }
        self.players[pidx].circle_list.iter().map(|c| self.marks_on(pidx, c, name)).sum()
    }

    // ── prison (17.5) ──

    /// Imprisoned cards belong to their owner but sit with the jailer's prison.
    pub fn imprison(&mut self, jailer: usize, uid: u64) -> bool {
        let is_prison = |u: &u64| self.cards.get(u).is_some_and(|c| c.def.race.to_lowercase().contains("prison") || c.def.text.to_lowercase().contains("imprison") || c.def.name.to_lowercase().contains("prison"));
        if !self.players[jailer].order.iter().any(is_prison) { return false; }
        let name = self.cards.get(&uid).map(|c| c.def.name.clone()).unwrap_or_default();
        self.move_card(uid, "prison", None, Some(true), false, false, false);
        self.log(format!("  {} is imprisoned!", name));
        true
    }

    /// The World of a player follows from the World cards in the order zone.
    pub fn world(&self, pidx: usize) -> &'static str {
        if self.side_flag(pidx, "@stray garden") { return "stray garden"; }
        let mut n = 0;
        for u in &self.players[pidx].order {
            let Some(c) = self.cards.get(u) else { continue; };
            if !c.def.race.to_lowercase().contains("world") { return ""; }
            n += 1;
        }
        match n { 0 => "", 1 => "dark night", _ => "abyssal dark night" }
    }

    /// Abilities that a [CONT] gives to units ("this unit gets "[AUTO]..."")
    /// come and go with its conditions.
    pub fn sync_grants(&mut self) {
        if !self.hears.contains("gives") { return; }
        let mut want: HashMap<u64, Vec<(String, AbilityDef)>> = HashMap::new();
        let mut any = false;
        for p in 0..2 {
            let mut sources = self.units_in(p, "field");
            for z in ["gc", "order", "crest", "music", "attached"] { sources.extend(self.players[p].zone_vec(z).into_iter().flatten()); }
            for z in &self.far { sources.extend(self.players[p].zone_vec(z).into_iter().flatten()); }
            for src in sources {
                let Some(c) = self.cards.get(&src) else { continue; };
                if c.flags.contains("deleted") { continue; }
                for (ai, ab) in c.def.abilities.iter().enumerate() {
                    if ab.gives.is_empty() || !self.ability_zone_ok(src, ab) { continue; }
                    any = true;
                    if ab.condition.as_ref().is_some_and(|f| !f(&AbilityCtx::readonly(self, src, EventData::default()))) { continue; }
                    for (pi, part) in ab.gives.iter().enumerate() {
                        let copied = part.copy.as_ref().map(|k| k.abilities(self, c.owner, src)).unwrap_or_default();
                        for u in part.targets(self, c.owner, src) {
                            // it lost what others gave it, too
                            let barred = |a: &AbilityDef| self.cards.get(&u).is_some_and(|c| c.mods.iter().any(|m| m.mods.flags.iter().any(|f| f == match a.kind { AbilityKind::Auto => "lose_given_auto", AbilityKind::Act => "lose_given_act", _ => "lose_given_cont" })));
                            for (from, i, a) in copied.iter().filter(|x| !barred(&x.2)) { want.entry(u).or_default().push((format!("{}.{}.{}.c{}.{}", src, ai, pi, from, i), a.clone())); }
                            for (gi, a) in part.grant.iter().enumerate().filter(|x| !barred(x.1)) {
                                want.entry(u).or_default().push((format!("{}.{}.{}.{}", src, ai, pi, gi), a.clone()));
                            }
                        }
                    }
                }
            }
        }
        let had: Vec<u64> = self.cards.values().filter(|c| c.def.abilities.iter().any(|a| a.from_cont.is_some())).map(|c| c.uid).collect();
        if !any && had.is_empty() { return; }
        for u in had {
            let keys: Vec<String> = want.get(&u).map(|v| v.iter().map(|x| x.0.clone()).collect()).unwrap_or_default();
            self.drop_abilities(u, |a| a.from_cont.as_ref().is_some_and(|k| !keys.contains(k)));
        }
        for (u, list) in want {
            let Some(c) = self.cards.get_mut(&u) else { continue; };
            let mut news = Vec::new();
            for (k, mut a) in list {
                if c.def.abilities.iter().any(|x| x.from_cont.as_ref() == Some(&k)) { continue; }
                a.from_cont = Some(k);
                a.granted = Some(Duration::Always);
                news.push(a.clone());
                c.def.abilities.push(a);
            }
            self.hear(&news);
        }
    }

    /// "becomes hollowed", "becomes blazing": a named state until end of turn.
    pub fn set_state(&mut self, uid: u64, state: &str, dur: Duration) {
        if self.has_flag(uid, state) { return; }
        self.add_mods(uid, &StatMods { flags: vec![state.to_string()], ..Default::default() }, dur);
    }

    /// Other units of the same player in this unit's column.
    pub fn column_mates(&self, uid: u64) -> Vec<u64> {
        let Some((owner, Some(cn))) = self.cards.get(&uid).map(|c| (c.owner, c.circle.clone())) else { return vec![]; };
        self.units_in(owner, "field").into_iter().filter(|u| *u != uid && self.cards[u].circle.as_deref().is_some_and(|c| same_column(c, &cn))).collect()
    }

    /// Is this card the one, or of the kind, a player just declared?
    pub fn is_declared(&self, uid: u64) -> bool {
        let Some(d) = self.cards.get(&uid).map(|c| &c.def) else { return false; };
        match self.declared.as_str() {
            "Normal unit" => d.is_unit() && d.trigger.is_none(),
            "Trigger unit" => d.is_unit() && d.trigger.is_some(),
            s => match s.strip_prefix("Grade ").and_then(|n| n.parse::<i32>().ok()) { Some(n) => d.grade == n, None => d.name == s },
        }
    }

    /// The unit loses its abilities and its printed Power, and cannot boost nor intercept.
    pub fn put_cradle(&mut self, uid: u64) {
        let Some(power) = self.cards.get(&uid).filter(|c| c.zone == "field").map(|c| c.def.power) else { return; };
        if self.has_flag(uid, "cradle") { return; }
        self.hears.insert("cont:lose_auto".into());
        self.add_mods(uid, &StatMods { power: -power, flags: ["cradle", "no_boosting", "no_intercept", "lose_auto", "lose_act", "lose_cont"].map(String::from).to_vec(), ..Default::default() }, Duration::Always);
    }

    /// The player who put the Cradle marker searches when that unit is retired.
    pub fn cradle_search(&mut self, pidx: usize, grade: i32) -> Result<(), EngineStop> {
        let list: Vec<u64> = self.players[pidx].deck.iter().copied().filter(|u| self.cards.get(u).is_some_and(|c| c.def.grade == grade)).collect();
        for u in self.choose_cards(pidx, &format!("Cradle: search your deck for up to one grade {} card", grade), &list, 0, 1)? {
            let n = self.describe(u);
            self.move_card(u, "hand", None, Some(true), false, false, false);
            self.log(format!("  Cradle: {} is put into hand.", n));
        }
        self.shuffle(pidx);
        Ok(())
    }

    /// A player looked at their deck because of an effect.
    pub fn looked_at_deck(&mut self, pidx: usize) {
        self.did_now(pidx, "looked");
        if self.hears.contains("looked") { self.emit(EventData { name: "looked".into(), card: self.acting, player: Some(pidx), cause: self.acting, ..Default::default() }); }
    }

    pub fn did_now(&mut self, pidx: usize, what: &'static str) { self.players[pidx].did.insert(what); }

    pub fn option_for(kind: &str, label: String, uid: u64) -> DecisionOption {
        let mut o = DecisionOption::simple(kind, label);
        o.card_uid = Some(uid);
        o
    }
}

/// "to an open (RC)", "to a back row (RC) in the same column as this unit"
#[derive(Debug, Clone, Default)]
pub struct Spot {
    pub open: bool,
    pub front: Option<bool>,
    pub center: bool,
    /// the left or right column
    pub left: Option<bool>,
    pub not: Option<String>,
    /// in one of these columns
    pub columns: Option<Vec<i32>>,
    /// with a unit on it, beyond the printed ones, or with a marker
    pub taken: bool,
    pub extra: bool,
    pub mark: Option<String>,
}

/// Two circles of the same player; for both players there is `column_of`.
pub fn same_column(a: &str, b: &str) -> bool { column_of(0, a).is_some_and(|x| column_of(0, b) == Some(x)) }

impl GameState {
    pub fn call_to_one_of(&mut self, pidx: usize, uid: u64, circles: &[String], rest: bool) -> Option<String> {
        if circles.is_empty() { self.log("  There is no rear-guard circle for it."); return None; }
        let name = self.cards.get(&uid).filter(|c| c.zone != crate::engine::state::GONE)?.def.name.clone();
        let circle = if circles.len() == 1 { circles[0].clone() } else {
            let items = self.circle_items(pidx, circles);
            let (idx, _) = self.ask(DecisionRequest {
                seq: 0, kind: DecisionKind::Select, player: pidx, phase: self.phase.clone(),
                prompt: format!("Call {} to which circle?", name), options: items.clone(), min: 1, max: 1,
                standby: false, source_uid: Some(uid), is_circle_choice: true, error: None,
            }).ok()?;
            items.get(*idx.first()?)?.circle.clone()?
        };
        // a card can be taken from the opponent's zones only by being its owner's
        self.call_unit(pidx, uid, &circle, true);
        if rest { self.set_rest(uid, true); }
        Some(circle)
    }

    /// Call to the guardian circle by an effect: it guards the attacked unit.
    pub fn call_to_gc(&mut self, pidx: usize, uid: u64, rest: bool) {
        let Some(t) = self.main_target().filter(|_| self.defender() == Some(pidx)) else { return; };
        let from = self.zone_tag(uid);
        let name = self.cards.get(&uid).map(|c| c.def.name.clone()).unwrap_or_default();
        self.move_card(uid, "field", Some("GC"), Some(true), false, rest, false);
        if let Some(b) = self.battle.as_mut() { b.guard_for.insert(uid, t); }
        self.log(format!("  {} is called to (GC).", name));
        self.did_now(pidx, "called");
        self.emit(EventData { name: "placed".into(), card: Some(uid), by: Some("call".into()), from: Some(from), ..Default::default() });
    }

    /// Say how the card that just moved got there.
    pub fn tag_move(&mut self, uid: u64, how: &str) {
        if let Some(m) = self.moves.last_mut().filter(|m| m.uid == uid) { m.was.push(how.into()); }
    }

    /// A rear-guard becomes a guardian: that is no call, and it stays the same card (4.1.8, 7.34).
    pub fn move_to_gc(&mut self, uid: u64) {
        let Some(rest) = self.cards.get(&uid).filter(|_| self.zone_of(uid) == "RC").map(|c| c.rest) else { return; };
        // (a dominated unit of the attacking player can guard)
        let Some(t) = self.main_target().filter(|_| self.defender() == Some(self.master(uid))) else { return; };
        let was = self.traces(uid);
        self.move_card(uid, "field", Some("GC"), Some(true), false, rest, true);
        if let Some(b) = self.battle.as_mut() { b.guard_for.insert(uid, t); }
        let name = self.cards[&uid].def.name.clone();
        self.log(format!("  {} moves to (GC).", name));
        self.emit(EventData { name: "to_guard".into(), card: Some(uid), from: Some("RC".into()), was, ..Default::default() });
    }

    /// `pidx` decides; the unit stays on its owner's side of the table.
    pub fn move_to_one_of(&mut self, pidx: usize, uid: u64, circles: &[String]) {
        let Some(owner) = self.cards.get(&uid).map(|c| c.owner) else { return; };
        let Some(from) = self.cards.get(&uid).filter(|c| c.zone == "field").and_then(|c| c.circle.clone()) else { return; };
        let circles: Vec<String> = circles.iter().filter(|c| **c != from && !self.kept_free(owner, c)).cloned().collect();
        if circles.is_empty() || from == "VC" { return; }
        let items = self.circle_items(owner, &circles);
        let labels: Vec<String> = items.iter().map(|i| i.label.clone()).collect();
        let i = if circles.len() > 1 { self.choose_text(pidx, "Move it to which circle?", &labels, Some(uid)).unwrap_or(0) } else { 0 };
        let to = circles[i.min(circles.len() - 1)].clone();
        let other = self.players[owner].circles.get(&to).copied();
        if from == "GC" {
            // a guardian does not change places with the unit there (13.3.5)
            if let Some(o) = other { self.retire_unit(o); }
            let rest = self.cards[&uid].rest;
            self.move_card(uid, "field", Some(&to), Some(true), false, rest, true);
            self.log(format!("  {} moves to {}.", self.cards[&uid].def.name, crate::engine::state::circle_name(&to)));
            self.emit(EventData { name: "moved".into(), card: Some(uid), ..Default::default() });
            return;
        }
        self.place_quietly(owner, uid, &from, &to, other);
    }

    /// All of a player's Force markers go to one circle.
    pub fn gather_force(&mut self, pidx: usize, to: &str) {
        let p = &mut self.players[pidx];
        let mut all = Vec::new();
        for v in p.markers.values_mut() { let (f, k): (Vec<_>, Vec<_>) = v.drain(..).partition(|m| m.clan == crate::cards::GiftType::Force); *v = k; all.extend(f); }
        let n = all.len();
        p.markers.entry(to.to_string()).or_default().extend(all);
        self.log(format!("  {} Force marker(s) moved to {}.", n, crate::engine::state::circle_name(to)));
    }

    /// A number below `n`, for picks nobody makes.
    pub fn roll(&mut self, n: usize) -> usize { use rand::Rng; self.rng.gen_range(0..n.max(1)) }

    /// The cost of a card's ability after what lowers it, and the one-time reductions that were used.
    pub fn cheaper(&self, uid: u64, kind: Option<crate::cards::AbilityKind>, cost: &crate::cards::Cost) -> (crate::cards::Cost, Vec<String>) {
        let mut out = cost.clone();
        let mut once = Vec::new();
        let Some(c) = self.cards.get(&uid) else { return (out, once); };
        if matches!(kind, Some(crate::cards::AbilityKind::Auto)) && self.hears.contains("cont:@") && self.has_flag(uid, "free_auto") { return (Default::default(), once); }
        let k = match kind { Some(crate::cards::AbilityKind::Act) => "act", Some(crate::cards::AbilityKind::Auto) => "auto", _ => "" };
        for f in c.mods.iter().flat_map(|m| m.mods.flags.iter()) {
            let v: Vec<&str> = f.split(':').collect();
            let ["cheap", what, n, next, of] = v[..] else { continue; };
            if of != "any" && of != k { continue; }
            let n: usize = n.parse().unwrap_or(0);
            let mut hit = false;
            // every way to pay gets cheaper
            for w in std::iter::once(&mut out).flat_map(|o| { let crate::cards::Cost { cb, sb, or, .. } = o; std::iter::once((cb, sb)).chain(or.iter_mut().map(|w| (&mut w.cb, &mut w.sb))) }) {
                let x = if what == "cb" { w.0 } else { w.1 };
                if *x > 0 { *x = x.saturating_sub(n); hit = true; }
            }
            if hit && next == "next" { once.push(f.clone()); }
        }
        (out, once)
    }

    /// "the next cost you pay": once paid, that reduction is gone.
    pub fn used_discount(&mut self, uid: u64, once: &[String]) {
        let Some(c) = self.cards.get_mut(&uid) else { return; };
        for f in once {
            if let Some(m) = c.mods.iter_mut().find(|m| m.mods.flags.contains(f)) {
                if let Some(i) = m.mods.flags.iter().position(|x| x == f) { m.mods.flags.remove(i); }
            }
        }
    }

    pub fn swap_units(&mut self, a: u64, b: u64) {
        let of = |g: &GameState, u: u64| g.cards.get(&u).filter(|c| c.zone == "field").and_then(|c| c.circle.clone().map(|x| (c.owner, x)));
        if let (Some((oa, ca)), Some((ob, cb))) = (of(self, a), of(self, b)) {
            if oa == ob && ca != "VC" && cb != "VC" { self.place_quietly(oa, a, &ca, &cb, Some(b)); }
        }
    }

    /// Units that change circles are not "placed" again.
    fn place_quietly(&mut self, pidx: usize, uid: u64, from: &str, to: &str, other: Option<u64>) {
        for u in [Some(uid), other].into_iter().flatten() { self.leaves_battle(u); }
        self.players[pidx].circles.remove(from);
        self.players[pidx].circles.insert(to.into(), uid);
        if let Some(c) = self.cards.get_mut(&uid) { c.circle = Some(to.into()); }
        if let Some(o) = other {
            self.players[pidx].circles.insert(from.into(), o);
            if let Some(c) = self.cards.get_mut(&o) { c.circle = Some(from.into()); }
        }
        let name = self.cards.get(&uid).map(|c| c.def.name.clone()).unwrap_or_default();
        self.log(format!("  {} moves to {}.", name, crate::engine::state::circle_name(to)));
        self.cover_music(pidx, to);
        self.emit(EventData { name: "moved".into(), card: Some(uid), ..Default::default() });
    }

    // ── Music orders (17.4) ──

    pub fn music_on(&self, pidx: usize, circle: &str) -> Option<u64> {
        self.players[pidx].music.iter().copied().find(|u| self.cards.get(u).is_some_and(|c| c.circle.as_deref() == Some(circle)))
    }

    /// "You cannot put a unit card on" the circle where this Music order lies.
    pub fn kept_free(&self, pidx: usize, circle: &str) -> bool { self.music_on(pidx, circle).is_some_and(|u| self.cards[&u].def.rules.keeps_circle) }

    /// A Music order that was played lies on the back row circle of the centre column. A unit or
    /// a locked card there makes room for it.
    pub fn put_music(&mut self, pidx: usize, uid: u64, from: String) {
        const AT: &str = "BC";
        if let Some(u) = self.players[pidx].circles.get(AT).copied() { self.retire_unit(u); }
        if let Some(u) = self.locked_on(pidx, AT) { self.move_card(u, "drop", None, Some(true), false, false, false); }
        let before = self.music_on(pidx, AT);
        self.move_card(uid, "music", Some(AT), Some(true), false, false, false);
        if let Some(u) = before { self.end_music(u); }
        self.log(format!("  {} lies on {} until the end of the turn.", self.cards[&uid].def.name, crate::engine::state::circle_name(AT)));
        self.emit(EventData { name: "placed".into(), card: Some(uid), by: Some("order".into()), from: Some(from), ..Default::default() });
    }

    /// Something else was put on this circle: a Music order there leaves it at once (17.4.4, 13.3.5).
    pub fn cover_music(&mut self, pidx: usize, circle: &str) {
        if self.players[pidx].music.is_empty() { return; }
        if let Some(u) = self.music_on(pidx, circle) { self.end_music(u); }
    }

    /// It goes to the drop zone, or where a text sends it instead.
    pub fn end_music(&mut self, uid: u64) {
        let Some(c) = self.cards.get(&uid).filter(|c| c.zone == "music") else { return; };
        let (name, own_end) = (c.def.name.clone(), self.phase == "end" && self.turn_player == c.owner);
        let to = if c.def.rules.ends_in_soul && own_end { "soul" } else { "drop" };
        self.move_card(uid, to, None, Some(true), false, false, false);
        self.log(format!("  {} goes to the {}.", name, if to == "drop" { "drop zone" } else { to }));
    }

    pub fn can_arm(&self, host: u64, arms: u64) -> bool {
        let Some(a) = self.cards.get(&arms) else { return false; };
        self.called(host, &|n| a.def.rules.arms.iter().any(|x| x == n)) && !self.attached(host, "arms").iter().any(|u| self.cards[u].def.name == a.def.name)
    }

    /// 7.33: bind it, call a unit one grade higher from the deck; at the end of
    /// the turn that unit goes under the deck and the bound card returns.
    pub fn time_leap(&mut self, pidx: usize, src: u64, uid: u64) {
        use crate::cards::effects::{Act, CallSpot, CardFilter, Dest, Kind, Step, Target};
        let g = self.grade_of(uid) + 1;
        self.move_card(uid, "bind", None, Some(true), false, false, false);
        let f = CardFilter { grade_min: Some(g), grade_max: Some(g), kind: Some(Kind::Unit), ..Default::default() };
        let cand = crate::cards::effects::list(self, pidx, crate::cards::effects::Zone::Deck, &f, src);
        let pick = self.choose_cards(pidx, &format!("Time Leap: call a grade {} card from your deck", g), &cand, 0, 1).unwrap_or_default();
        let circles = self.rc_circles(pidx);
        self.how = "time leap";
        for u in &pick { self.call_to_one_of(pidx, *u, &circles, false); }
        self.how = "";
        self.shuffle(pidx);
        let mut later = |sel: Vec<u64>, act: Act| self.delayed.push(crate::engine::state::Delayed {
            battle: false, me: pidx, src, sel, done: vec![], ev: EventData::default(), steps: std::sync::Arc::new(vec![Step::Do(Target::Chosen, act)]),
        });
        later(pick, Act::To(Dest::DeckBottom));
        later(vec![uid], Act::Call(CallSpot::default()));
    }

    /// overDress / XoverDress: which units a card in hand can be put over now.
    pub fn dress_options(&self, pidx: usize) -> Vec<DecisionOption> {
        let mut r = Vec::new();
        let vg = self.vanguard(pidx).map(|v| self.grade_of(v)).unwrap_or(-1);
        for &uid in &self.players[pidx].hand {
            let Some(c) = self.cards.get(&uid) else { continue; };
            if c.def.rules.dress.is_empty() || c.def.grade > vg { continue; }
            if self.dress_sets(pidx, uid).is_none() { continue; }
            r.push(Self::option_for("dress", format!("{} {}", if c.def.rules.dress.len() > 1 { "XoverDress" } else { "overDress" }, c.def.name), uid));
        }
        r
    }

    /// Candidates for every needed originalDress; None when any is missing.
    fn dress_sets(&self, pidx: usize, uid: u64) -> Option<Vec<(Vec<u64>, usize)>> {
        use crate::cards::effects::{amount, list, Zone};
        let v: Vec<(Vec<u64>, usize)> = self.cards.get(&uid)?.def.rules.dress.iter().map(|(f, n)| {
            let l = list(self, pidx, Zone::RC, f, uid);
            (if amount(self, &l, f.distinct) >= *n { l } else { vec![] }, *n)
        }).collect();
        let all: std::collections::HashSet<u64> = v.iter().flat_map(|x| x.0.iter().copied()).collect();
        (v.iter().all(|x| x.0.len() >= x.1) && all.len() >= v.iter().map(|x| x.1).sum()).then_some(v)
    }

    pub fn do_dress(&mut self, pidx: usize, uid: u64) -> Result<(), EngineStop> {
        let Some(sets) = self.dress_sets(pidx, uid) else { return Ok(()); };
        let rules = self.cards[&uid].def.rules.dress.clone();
        let mut under: Vec<u64> = Vec::new();
        for ((cand, n), (f, _)) in sets.into_iter().zip(&rules) {
            let left: Vec<u64> = cand.into_iter().filter(|u| !under.contains(u)).collect();
            under.extend(crate::cards::effects::pick(self, pidx, "Choose the unit(s) to place it on", &left, n, n, f)?);
        }
        let circles: Vec<String> = under.iter().filter_map(|u| self.cards.get(u)?.circle.clone()).collect();
        let Some(circle) = circles.first().cloned() else { return Ok(()); };
        // the new unit takes over the first unit's circle, standing as it did
        let rest = self.cards.get(&under[0]).is_some_and(|c| c.rest);
        let from = self.zone_tag(uid);
        for &u in &under {
            self.move_card(u, "attached", None, Some(true), false, false, false);
            self.tag_move(u, "originaldress");
        }
        self.move_card(uid, "field", Some(&circle), Some(true), false, rest && rules.len() == 1, false);
        let x = rules.len() > 1;
        if let Some(c) = self.cards.get_mut(&uid) {
            c.attached = under.iter().map(|u| ("dress".to_string(), *u)).collect();
            c.flags.insert(if x { "xoverdress" } else { "overdress" }.into());
        }
        let (p, n) = (self.players[pidx].name.clone(), self.cards[&uid].def.name.clone());
        self.log(format!("{} {} {}!", p, if x { "XoverDresses" } else { "overDresses" }, n));
        self.did_now(pidx, "called");
        self.emit(EventData { name: "placed".into(), card: Some(uid), by: Some(if x { "xoverdress" } else { "overdress" }.into()), from: Some(from), ..Default::default() });
        Ok(())
    }
}
