//! Reuse only a settled set of ties. Membership, transforms and collision
//! have different lifetimes: moving a platform need not change its routes
//! or which walls are absent from its original location.
use super::{Arc, HashMap, HashSet, Scene, Taken, IDENTITY};

#[derive(Default)]
pub(super) struct Route {
    hidden: Vec<bool>,
    floors: Vec<(usize, u32)>,
    moving: Vec<(usize, [f64; 12])>,
    settled: bool,
    pub(super) walls: Option<Arc<HashSet<u32>>>,
}

impl Route {
    // Comparing in source iteration order can cause an extra miss after a
    // rehash. No hash, generation number or allocation address proves a hit.
    pub(super) fn same_members(&self, s: &Scene) -> bool {
        self.settled && self.hidden == s.tie_hid
            && self.floors.iter().copied().eq(s.tie_stand.iter().map(|(&i, f)| (i, f.0)))
            && self.moving.iter().map(|m| m.0).eq(s.tie_home.keys().copied())
    }

    pub(super) fn stationary(&self, s: &Scene) -> bool {
        self.moving.iter().map(|(i, a)| (i, a)).eq(s.tie_home.iter().map(|(i, h)| (i, &h.want)))
    }

    pub(super) fn remember(&mut self, s: &Scene, old: &HashMap<usize, Taken>,
                           low: &HashMap<usize, f64>, same_members: bool) {
        if !same_members {
            // Every as-yet unmeasured floor has just been measured. A tie
            // taken solely for that measurement must go home next time.
            self.settled = !old.is_empty() && old.keys().all(|i|
                s.tie_hid.get(*i) == Some(&true) || s.tie_home.contains_key(i) || low.contains_key(i));
            if !self.settled { return; }
            self.hidden.clone_from(&s.tie_hid);
            self.floors.clear();
            self.floors.extend(s.tie_stand.iter().map(|(&i, f)| (i, f.0)));
        }
        self.moving.clear();
        self.moving.extend(s.tie_home.iter().map(|(&i, h)| (i, h.want)));
    }
}

impl Taken {
    // A few centimetres of floor correction do not remove a wall.
    pub(super) fn gone(&self) -> bool {
        self.now.is_some_and(|n| n.0 || n.1.is_some_and(|a|
            (0..12).any(|k| (a[k] - IDENTITY[k]).abs() > if k < 9 { 0.01 } else { 0.1 })))
    }
}
