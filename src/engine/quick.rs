//! The tables the engine looks things up in all the time, made for that: the cards of a match by
//! their number, the units on the circles of a player, and sets of short words such as flags.
use crate::engine::state::{place_of, CardInstance};
use std::collections::HashSet;
use std::hash::{BuildHasherDefault, Hasher};

/// All cards of a match. Their numbers count up from 1 and none is ever taken out.
#[derive(Clone, Default)]
pub struct Cards(Vec<CardInstance>);

impl Cards {
    fn at(uid: u64) -> usize { (uid as usize).wrapping_sub(1) }
    pub fn get(&self, uid: &u64) -> Option<&CardInstance> { self.0.get(Self::at(*uid)) }
    pub fn get_mut(&mut self, uid: &u64) -> Option<&mut CardInstance> { self.0.get_mut(Self::at(*uid)) }
    pub fn contains_key(&self, uid: &u64) -> bool { Self::at(*uid) < self.0.len() }
    /// The next card.
    pub fn insert(&mut self, uid: u64, card: CardInstance) {
        assert_eq!(Self::at(uid), self.0.len(), "cards are numbered one after the other");
        self.0.push(card);
    }
    pub fn values(&self) -> std::slice::Iter<'_, CardInstance> { self.0.iter() }
    pub fn values_mut(&mut self) -> std::slice::IterMut<'_, CardInstance> { self.0.iter_mut() }
}

impl std::ops::Index<&u64> for Cards {
    type Output = CardInstance;
    fn index(&self, uid: &u64) -> &CardInstance { &self.0[Self::at(*uid)] }
}

/// The unit on each circle of a player, in the order in which the circles are counted.
#[derive(Clone, Default)]
pub struct Circles(Vec<(String, i32, u64)>);

impl Circles {
    fn at(&self, circle: &str) -> Option<usize> { let n = place_of(circle); self.0.iter().position(|x| x.1 == n && x.0 == circle) }
    pub fn get(&self, circle: &str) -> Option<&u64> { self.at(circle).map(|i| &self.0[i].2) }
    pub fn contains_key(&self, circle: &str) -> bool { self.at(circle).is_some() }
    /// Puts a unit there and returns the one that was there.
    pub fn insert(&mut self, circle: String, uid: u64) -> Option<u64> {
        if let Some(i) = self.at(&circle) { return Some(std::mem::replace(&mut self.0[i].2, uid)); }
        let n = place_of(&circle);
        let i = self.0.iter().take_while(|x| x.1 <= n).count();
        self.0.insert(i, (circle, n, uid));
        None
    }
    pub fn remove(&mut self, circle: &str) -> Option<u64> { self.at(circle).map(|i| self.0.remove(i).2) }
    pub fn iter(&self) -> impl Iterator<Item = (&String, &u64)> { self.0.iter().map(|x| (&x.0, &x.2)) }
    pub fn values(&self) -> impl Iterator<Item = &u64> { self.0.iter().map(|x| &x.2) }
    pub fn len(&self) -> usize { self.0.len() }
}

impl<'a> IntoIterator for &'a Circles {
    type Item = (&'a String, &'a u64);
    type IntoIter = std::iter::Map<std::slice::Iter<'a, (String, i32, u64)>, fn(&'a (String, i32, u64)) -> (&'a String, &'a u64)>;
    fn into_iter(self) -> Self::IntoIter { self.0.iter().map(|x| (&x.0, &x.2)) }
}

impl std::ops::Index<&str> for Circles {
    type Output = u64;
    fn index(&self, circle: &str) -> &u64 { self.get(circle).expect("a unit on this circle") }
}

impl std::fmt::Debug for Circles {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.debug_map().entries(self.iter()).finish() }
}

pub type Words = HashSet<String, BuildHasherDefault<Quick>>;

/// Spreads words over a set. They all come from the game itself, so nobody chooses them to
/// make it slow.
#[derive(Default)]
pub struct Quick(u64);

impl Quick {
    fn mix(&mut self, x: u64) { self.0 = (self.0.rotate_left(5) ^ x).wrapping_mul(0x517c_c1b7_2722_0a95); }
}

impl Hasher for Quick {
    fn write(&mut self, bytes: &[u8]) {
        let mut parts = bytes.chunks_exact(8);
        for p in &mut parts { self.mix(u64::from_le_bytes([p[0], p[1], p[2], p[3], p[4], p[5], p[6], p[7]])); }
        let mut last = [0; 8];
        let rest = parts.remainder();
        last[..rest.len()].copy_from_slice(rest);
        self.mix(u64::from_le_bytes(last) ^ (rest.len() as u64) << 56);
    }
    fn write_u8(&mut self, x: u8) { self.mix(x as u64); }
    fn finish(&self) -> u64 { self.0 ^ self.0 >> 29 }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The circles come in the order in which the table counts them, whichever was filled first,
    /// and a circle holds one unit.
    #[test]
    fn circles_keep_their_order() {
        let order = |c: &Circles| c.iter().map(|(n, u)| (n.clone(), *u)).collect::<Vec<_>>();
        let names = ["VC", "FL", "FR", "BL", "BC", "BR", "A1", "A2"];
        let mut want: Vec<(String, u64)> = names.iter().enumerate().map(|(i, n)| (n.to_string(), i as u64 + 1)).collect();
        want.sort_by_key(|x| place_of(&x.0));
        for turn in 0..names.len() {
            let mut c = Circles::default();
            for i in 0..names.len() { let k = (i * 3 + turn) % names.len(); assert_eq!(c.insert(names[k].into(), k as u64 + 1), None); }
            assert_eq!(order(&c), want);
            assert_eq!(c.insert("FR".into(), 99), Some(3), "the unit that was there");
            assert_eq!((c.get("FR"), c["FR"], c.len()), (Some(&99), 99, names.len()));
            assert_eq!((c.remove("FR"), c.remove("FR"), c.contains_key("FR"), c.get("A3")), (Some(99), None, false, None));
            let mut rest = want.clone();
            rest.retain(|x| x.0 != "FR");
            assert_eq!(order(&c), rest);
        }
    }
}
