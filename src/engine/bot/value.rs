//! How likely is a win from here? Worked out from many matches the bot played against itself.
use super::guard::threat;
use super::worth::{attack_power, guard_cost, hand_worth, limit, steps, unit_worth, vg_grade};
use crate::cards::Format;
use crate::engine::state::{is_front_circle, GameState};

/// What counts on one side of the table.
pub const PARTS: usize = 33;

/// One side of the table in numbers of about the size of 1.
pub fn side(g: &GameState, p: usize) -> [f32; PARTS] {
    let me = &g.players[p];
    let mut f = [0.0; PARTS];
    let left = limit(g, p).saturating_sub(me.damage.len());
    // damage, each step on its own
    for (i, k) in [5, 4, 3, 2, 1].into_iter().enumerate() { if left <= k { f[i] = 1.0; } }
    let (mut shield, mut guards, mut again) = (0, 0, false);
    let grade = vg_grade(g, p);
    // a grade that is still missing, and nothing to ride
    let mut stuck = grade < 3 && !me.ridedeck.iter().any(|u| g.cards[u].def.grade == grade + 1);
    let vg = g.vanguard(p);
    let name = vg.map(|v| g.cards[&v].def.name.as_str()).unwrap_or_default();
    for u in &me.hand {
        let d = &g.cards[u].def;
        shield += d.shield;
        guards += usize::from(d.sentinel);
        again |= d.persona && d.name == name;
        stuck &= d.grade != grade + 1;
        f[22] += hand_worth(g, p, *u) / 5.0;
    }
    let n = me.hand.len() as f32;
    f[5] = n.min(12.0) / 5.0;
    f[6] = (n.min(12.0) / 5.0).sqrt();
    f[7] = shield.min(120_000) as f32 / 50_000.0;
    f[8] = guards.min(3) as f32;
    // the same when it matters most
    f[9] = if left <= 2 { shield.min(120_000) as f32 / 50_000.0 } else { 0.0 };
    f[10] = if left <= 2 { guards.min(3) as f32 } else { 0.0 };
    let against = g.vanguard(1 - p).map_or(0, |v| g.power_of(v, false));
    for (cn, u) in &me.circles {
        if is_front_circle(cn) {
            // what it will take to stop this column
            let s = steps(attack_power(g, *u, true), against);
            f[24] += guard_cost(s) / 3.0;
            f[25] += if s > 0 { 1.0 / 3.0 } else { 0.0 };
        }
        if cn == "VC" { continue; }
        f[23] += unit_worth(g, *u) / 3.0;
        let pw = g.power_of(*u, true).clamp(0, 40_000) as f32 / 10_000.0;
        if is_front_circle(cn) { f[11] += 1.0; f[12] += pw; } else { f[13] += 1.0; f[14] += pw; }
    }
    f[15] = grade.min(3) as f32;
    f[16] = me.damage.iter().filter(|u| g.cards[u].face_up).count() as f32;
    f[17] = me.soul.len().min(10) as f32 / 5.0;
    f[18] = me.energy.min(10) as f32 / 5.0;
    f[19] = me.markers.values().map(|m| m.len()).sum::<usize>().min(5) as f32;
    f[20] = me.gzone.iter().filter(|u| !g.cards[u].face_up).count().min(8) as f32 / 4.0 * if grade >= 3 { 1.0 } else { 0.5 };
    f[21] = if me.deck.len() < 8 { (8 - me.deck.len()) as f32 / 8.0 } else { 0.0 };
    // is there enough shield to live through the next attack?
    let spare = (shield - threat(g, p, guards)).clamp(-40_000, 40_000) as f32 / 20_000.0;
    f[26] = spare;
    f[27] = if spare < 0.0 { 1.0 } else { 0.0 };
    f[28] = f32::from(again);
    f[29] = vg.map_or(0, |v| g.power_of(v, false)).min(30_000) as f32 / 10_000.0;
    // Generation Break
    f[30] = me.gzone.iter().filter(|u| g.cards[u].face_up).count().min(4) as f32 / 2.0;
    f[31] = me.order.len().min(6) as f32 / 3.0;
    f[32] = f32::from(stuck);
    f
}

/// The chance that this player wins, from 0 to 1.
pub fn chance(g: &GameState, me: usize) -> f32 {
    if g.over { return match g.winner { Some(w) if w == me => 1.0, Some(_) => 0.0, None => 0.5 }; }
    // the side that is next comes first
    let next = 1 - g.turn_player;
    let p = Net::of(g.format).ask(&side(g, next), &side(g, 1 - next));
    if me == next { p } else { 1.0 - p }
}

/// How many things about the table the net keeps in mind at once.
const CELLS: usize = 32;

/// A small neural net: every cell weighs up both sides of the table, and the cells together say
/// who is ahead. Its numbers were learned from matches (`arena::tests::learn`).
struct Net { cells: Vec<([f32; 2 * PARTS], f32)>, says: Vec<f32>, base: f32 }

impl Net {
    fn of(f: Format) -> &'static Net {
        static NETS: std::sync::OnceLock<[Net; 2]> = std::sync::OnceLock::new();
        let nets = NETS.get_or_init(|| [Net::read(include_str!("standard.net")), Net::read(include_str!("premium.net"))]);
        match f { Format::Standard => &nets[0], Format::Premium => &nets[1] }
    }
    /// One line for each cell: its weights, where it starts, and what it says in the end; then
    /// where the sum starts.
    fn read(text: &str) -> Net {
        let mut net = Net { cells: Vec::new(), says: Vec::new(), base: 0.0 };
        for l in text.lines() {
            let v: Vec<f32> = l.split_whitespace().filter_map(|x| x.parse().ok()).collect();
            if v.len() == 1 { net.base = v[0]; continue; }
            let mut w = [0.0; 2 * PARTS];
            w.copy_from_slice(&v[..2 * PARTS]);
            net.cells.push((w, v[2 * PARTS]));
            net.says.push(v[2 * PARTS + 1]);
        }
        net
    }
    fn ask(&self, next: &[f32; PARTS], other: &[f32; PARTS]) -> f32 {
        let mut x = self.base;
        for ((w, start), says) in self.cells.iter().zip(&self.says) {
            let mut sum = *start;
            for i in 0..PARTS { sum += w[i] * next[i] + w[PARTS + i] * other[i]; }
            x += says * sum.tanh();
        }
        1.0 / (1.0 + (-x).exp())
    }
}

#[cfg(test)]
#[test]
fn the_nets_are_whole() {
    for f in [Format::Standard, Format::Premium] {
        let n = Net::of(f);
        assert_eq!((n.cells.len(), n.says.len()), (CELLS, CELLS));
        // a side that is ahead in cards and damage is ahead
        let (mut good, mut bad) = ([0.0; PARTS], [0.0; PARTS]);
        for (i, v) in [(5, 1.4), (6, 1.2), (7, 1.0), (15, 3.0), (22, 1.0), (25, 1.0), (26, 1.0), (29, 1.3)] { good[i] = v; }
        for (i, v) in [(0, 1.0), (1, 1.0), (2, 1.0), (3, 1.0), (4, 1.0), (15, 3.0), (26, -1.0), (27, 1.0), (29, 1.3)] { bad[i] = v; }
        assert!(n.ask(&good, &bad) > 0.65 && n.ask(&bad, &good) < 0.35, "{f:?}: {} {}", n.ask(&good, &bad), n.ask(&bad, &good));
    }
}
