//! Alchemagic: a second normal order adds its cost and its effect to the one being played.
use super::payment::For;
use super::state::*;
use super::watcher;
use crate::cards::types::{Cost, OrderSubtype};
use crate::cards::AbilityEffect;
use crate::engine::ctx::AbilityCtx;

impl Cost {
    /// Both costs at once, with every way to pay them.
    pub fn with(&self, b: &Cost) -> Cost {
        let ways = |c: &Cost| { let mut first = c.clone(); let more = std::mem::take(&mut first.or); let mut v = vec![first]; v.extend(more); v };
        let mut all: Vec<Cost> = Vec::new();
        for x in ways(self) {
            for y in ways(b) {
                all.push(Cost {
                    cb: x.cb + y.cb, sb: x.sb + y.sb, eb: x.eb + y.eb, gauge: x.gauge + y.gauge, discard: x.discard + y.discard, retire: x.retire + y.retire, retire_other: x.retire_other || y.retire_other,
                    rest: x.rest || y.rest, soul_self: x.soul_self || y.soul_self, retire_self: x.retire_self || y.retire_self,
                    when: x.when.iter().chain(&y.when).cloned().collect(), extra: x.extra.iter().chain(&y.extra).cloned().collect(), or: vec![],
                });
            }
        }
        let mut first = all.remove(0);
        first.or = all;
        first
    }
}

impl GameState {
    fn is_normal_order(&self, uid: u64) -> bool {
        self.cards.get(&uid).is_some_and(|c| c.def.is_order() && c.def.rules.arms.is_empty() && (c.def.subtype.is_none() || c.def.subtype == Some(OrderSubtype::Normal)))
    }

    /// The cost of both, after "reduce that cost by ...".
    fn combined_cost(&self, pidx: usize, a: u64, b: u64) -> Cost {
        let cost = |u: u64| self.order_price(pidx, u).unwrap_or_default();
        let mut c = cost(a).with(&cost(b));
        let (cb, free) = self.players[pidx].alchemagic_less;
        let cb = cb + self.order_less(pidx, a) + self.order_less(pidx, b);
        let less = |c: &mut Cost| { c.cb = c.cb.saturating_sub(cb); if free { c.sb = 0; } };
        less(&mut c);
        c.or.iter_mut().for_each(less);
        c
    }

    /// Orders that can be combined with the one being played.
    pub fn alchemagic_with(&self, pidx: usize, uid: u64) -> Vec<u64> {
        if !self.is_normal_order(uid) { return Vec::new(); }
        let Some(name) = self.cards.get(&uid).map(|c| c.def.name.clone()) else { return Vec::new(); };
        let mut out = Vec::new();
        for f in self.side_flags(pidx) {
            let Some((zone, names)) = f.strip_prefix("@alchemagic:").and_then(|x| x.split_once(':')) else { continue; };
            let p = &self.players[pidx];
            for &u in if zone == "bind" { &p.bind } else { &p.drop } {
                if u == uid || out.contains(&u) || !self.is_normal_order(u) { continue; }
                let c = &self.cards[&u];
                if match names { "same" => c.def.name != name, "different" => c.def.name == name, _ => false } { continue; }
                let Some(o) = &c.def.order else { continue; };
                if !o.known || !o.needs.iter().all(|k| k.holds(self, pidx, u, &EventData::default(), &Default::default())) { continue; }
                if watcher::missing_for(self, pidx, uid, &self.combined_cost(pidx, uid, u), For::Order(Some(u))).is_empty() { out.push(u); }
            }
        }
        out
    }

    /// Asks for the second order, binds it, and gives the cost of both.
    pub fn begin_alchemagic(&mut self, pidx: usize, uid: u64) -> Result<Option<(u64, Cost)>, EngineStop> {
        self.alchemagic = false;
        let list = self.alchemagic_with(pidx, uid);
        let name = self.describe(uid);
        let Some(&second) = self.choose_cards(pidx, &format!("Alchemagic: choose an order to add to {}", name), &list, 0, 1)?.first() else { return Ok(None); };
        let cost = self.combined_cost(pidx, uid, second);
        if self.cards.get(&second).is_some_and(|c| c.zone != "bind") { self.move_card(second, "bind", None, Some(true), false, false, false); }
        self.players[pidx].alchemagic_less = (0, false);
        self.alchemagic = true;
        self.did_now(pidx, "alchemagic");
        let msg = format!("ALCHEMAGIC! {} adds its cost and effect to {}.", self.describe(second), name);
        self.log(msg);
        Ok(Some((second, cost)))
    }

    /// The effect of the second order, after the first.
    pub fn end_alchemagic(&mut self, second: Option<u64>) {
        self.alchemagic = second.is_some();
        let Some(u) = second else { return; };
        if let Some(AbilityEffect::Scripted(f)) = self.cards.get(&u).and_then(|c| c.def.order.as_ref()).and_then(|o| o.effect.clone()) {
            f(&mut AbilityCtx::new(self, u, EventData::default()));
        }
        self.alchemagic = true;
    }
}
