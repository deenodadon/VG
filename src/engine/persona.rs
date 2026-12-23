//! Persona Gauges, their skills and Arcana markers.
use super::protocol::AnimEvent;
use super::state::*;
use crate::cards::effects::{low, Cond};

/// The key in `PlayerState::marks` that holds the Arcana markers of the order zone.
pub const ARCANA: &str = "arcana";

impl GameState {
    /// Arcana a unit has: printed, and given by a [CONT].
    pub fn arcana_of(&self, uid: u64) -> Vec<String> {
        let Some(c) = self.cards.get(&uid) else { return vec![]; };
        let mut v = c.def.rules.arcana.clone();
        v.extend(self.readonly_cont_mods(uid).flags.iter().filter_map(|f| f.strip_prefix("arcana:").map(String::from)));
        v
    }

    pub fn arcana_count(&self, pidx: usize, name: Option<&str>) -> usize {
        self.players[pidx].marks.get(ARCANA).map(|v| v.iter().filter(|m| name.is_none_or(|n| m.as_str() == n)).count()).unwrap_or(0)
    }

    /// One marker of each name, or three with a card that allows it.
    pub fn put_arcana(&mut self, pidx: usize, name: &str) -> bool {
        let name = low(name);
        let most = if self.players[pidx].order.iter().any(|u| self.cards.get(u).is_some_and(|c| c.def.rules.three_arcana)) { 3 } else { 1 };
        if self.arcana_count(pidx, Some(&name)) >= most { self.log(format!("  No more Arcana markers {} can be put.", name.to_uppercase())); return false; }
        self.players[pidx].marks.entry(ARCANA.into()).or_default().push(name.clone());
        let (p, n) = (self.players[pidx].name.clone(), self.arcana_count(pidx, Some(&name)));
        self.log(format!("  {} puts the Arcana marker {} into the order zone ({}).", p, name.to_uppercase(), n));
        self.emit(EventData { name: "arcana_put".into(), player: Some(pidx), ..Default::default() });
        true
    }

    /// "put an Arcana marker that corresponds to that unit's Arcana"
    pub fn put_arcana_of(&mut self, pidx: usize, uid: u64) -> bool {
        let list = self.arcana_of(uid);
        let i = if list.len() > 1 { self.choose_text(pidx, "Choose the Arcana marker", &list.iter().map(|x| x.to_uppercase()).collect::<Vec<_>>(), Some(uid)).unwrap_or(0) } else { 0 };
        list.get(i).cloned().is_some_and(|n| self.put_arcana(pidx, &n))
    }

    pub fn put_persona(&mut self, host: u64, name: &str) -> bool {
        let Some(owner) = self.cards.get(&host).filter(|c| c.zone == "field").map(|c| c.owner) else { return false; };
        let Some(u) = self.create_pseudo(owner, name, "attached") else { return false; };
        if let Some(h) = self.cards.get_mut(&host) { h.attached.push(("persona".into(), u)); }
        self.emit(EventData { name: "persona_put".into(), card: Some(host), by_uid: Some(u), player: Some(owner), selfless: true, ..Default::default() });
        true
    }

    /// Runs the skill printed on `card` ("Sinastery") for the unit `host`.
    pub fn use_own_skill(&mut self, host: u64, card: u64, ev: &EventData) -> Result<(), EngineStop> {
        let Some((owner, a)) = self.cards.get(&card).and_then(|c| c.def.abilities.iter().find(|a| a.timing == "skill").cloned().map(|a| (c.owner, a))) else { return Ok(()); };
        if !a.needs.iter().all(|c: &Cond| c.holds(self, owner, host, &Default::default(), &Default::default())) || a.cost.as_ref().is_some_and(|c| !self.can_pay(owner, host, c)) {
            self.log("  Its skill cannot be used now.");
            return Ok(());
        }
        if !self.ask_yesno(owner, &a.text, Some(host))? { return Ok(()); }
        if let Some(c) = &a.cost { self.pay_cost(owner, host, c)?; }
        if let Some(crate::cards::AbilityEffect::Scripted(f)) = a.effect { f(&mut crate::engine::ctx::AbilityCtx::new(self, host, ev.clone())); }
        Ok(())
    }

    /// "you get "..."": a rule kept as a card of its own in the crest zone.
    pub fn give_player_rule(&mut self, pidx: usize, src: u64, ab: &crate::cards::AbilityDef, dur: crate::cards::Duration) {
        let uid = self.new_card("TOKEN", pidx, "crest");
        let from = self.cards.get(&src).map(|c| (c.def.name.clone(), c.def.id.clone(), c.def.image.clone())).unwrap_or_default();
        if let Some(c) = self.cards.get_mut(&uid) {
            c.face_up = true;
            let def = std::sync::Arc::make_mut(&mut c.def);
            def.name = format!("Effect of {}", from.0);
            def.id = from.1;
            def.image = from.2;
            def.card_type = crate::cards::CardType::Crest;
            def.pseudo = Some("crest".into());
            def.text = ab.text.clone();
            def.abilities = vec![ab.clone()];
            match dur { crate::cards::Duration::Turn => { c.flags.insert("ends:turn".into()); } crate::cards::Duration::NextTurn => { c.flags.insert("ends:next".into()); } crate::cards::Duration::Battle => { c.flags.insert("ends:battle".into()); } _ => {} }
        }
        self.hear(std::slice::from_ref(ab));
        let p = self.players[pidx].name.clone();
        self.log(format!("  {} gets: {}", p, ab.text));
    }

    /// Draw a card, and the front row gets +10000 this turn.
    pub fn persona_bonus(&mut self, pidx: usize, uid: u64) {
        let pname = self.players[pidx].name.clone();
        self.log(format!("PERSONA RIDE! {} draws 1, front row gets +10000!", pname));
        self.push_anim(AnimEvent::Banner {
            title: "PERSONA RIDE!".into(),
            subtitle: "Draw 1 • Front row +10,000 Power!".into(),
            color: [255, 225, 70],
            duration: 2.0,
        });
        self.draw(pidx, 1);
        self.players[pidx].persona_ride = true;
        self.players[pidx].fight_used.insert("persona rode".into());
        self.emit(EventData { name: "persona_ride".into(), card: Some(uid), player: Some(pidx), ..Default::default() });
    }

    /// The gauge a gauge of this unit can still become.
    pub fn next_persona(&self, host: u64) -> Option<(u64, String)> {
        let have: Vec<String> = self.attached(host, "persona").iter().map(|u| low(&self.cards[u].def.name)).collect();
        self.attached(host, "persona").into_iter().find_map(|u| { let n = self.cards[&u].def.rules.becomes.clone()?; (!have.contains(&n)).then_some((u, n)) })
    }

    /// Awaken, transfigure or transform. The last two need three markers of the unit's Arcana.
    pub fn raise_persona(&mut self, host: u64, need_arcana: bool) -> bool {
        let Some((from, to)) = self.next_persona(host) else { return false; };
        let owner = self.cards[&host].owner;
        if need_arcana && !self.arcana_of(host).iter().any(|a| self.arcana_count(owner, Some(a)) >= 3) { return false; }
        let was = low(&self.cards[&from].def.name);
        self.players[owner].fight_used.insert(format!("woke:{}", was));
        self.put_persona(host, &to)
    }

    /// Skills of this unit's Persona Gauges that can be used now: (gauge, ability).
    pub fn persona_skills(&self, host: u64) -> Vec<(u64, usize)> {
        let owner = self.cards.get(&host).map(|c| c.owner).unwrap_or(0);
        let mut v = Vec::new();
        for u in self.attached(host, "persona") {
            for (i, a) in self.cards[&u].def.abilities.iter().enumerate() {
                if a.timing != "skill" { continue; }
                let ok = a.needs.iter().all(|c: &Cond| c.holds(self, owner, host, &Default::default(), &Default::default()));
                if ok && a.cost.as_ref().is_none_or(|c| self.can_pay(owner, host, c)) { v.push((u, i)); }
            }
        }
        v
    }

    pub fn use_persona_skill(&mut self, host: u64, ev: &EventData) -> Result<(), EngineStop> {
        let list = self.persona_skills(host);
        let Some(owner) = self.cards.get(&host).map(|c| c.owner) else { return Ok(()); };
        if list.is_empty() { self.log("  No Persona skill can be used."); return Ok(()); }
        let mut labels: Vec<String> = list.iter().map(|(u, i)| self.cards[u].def.abilities[*i].text.clone()).collect();
        labels.push("Use no skill".into());
        let n = self.choose_text(owner, "Choose a skill of this unit's Persona Gauge", &labels, Some(host))?;
        let Some(&(u, i)) = list.get(n) else { return Ok(()); };
        let a = self.cards[&u].def.abilities[i].clone();
        self.log(format!("  {}", a.text));
        if let Some(c) = &a.cost { self.pay_cost(owner, host, c)?; }
        if let Some(crate::cards::AbilityEffect::Scripted(f)) = a.effect {
            let mut cx = crate::engine::ctx::AbilityCtx::new(self, host, ev.clone());
            f(&mut cx);
        }
        Ok(())
    }}
