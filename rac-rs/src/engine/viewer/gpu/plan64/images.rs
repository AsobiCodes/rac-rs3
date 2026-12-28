//! A snapshot shares every image. Repainting replaces one handle.
use rac_formats::level::Texture;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

type Table = HashMap<u32, Arc<Texture>>;

#[derive(Default)]
pub struct Images {
    map: Arc<Table>,
    base: Option<Arc<Table>>,
    fed: OnceLock<()>,
}

impl Clone for Images {
    fn clone(&self) -> Self {
        Self { map: self.map.clone(), base: self.base.clone(), fed: OnceLock::new() }
    }
}

pub trait TextureSet: Sync {
    /// Only after the renderer has consumed its first set of slots.
    fn slots_fed(&self) {}
    fn get(&self, k: &u32) -> Option<&Texture>;
    fn contains_key(&self, k: &u32) -> bool {
        self.get(k).is_some()
    }
    fn ensure(&mut self, k: u32, t: Texture);
}

impl TextureSet for HashMap<u32, Texture> {
    fn get(&self, k: &u32) -> Option<&Texture> {
        HashMap::get(self, k)
    }
    fn ensure(&mut self, k: u32, t: Texture) {
        self.entry(k).or_insert(t);
    }
}

impl TextureSet for Images {
    fn slots_fed(&self) {
        if self.base.is_none() {
            self.fed.get_or_init(|| ());
        }
    }
    fn get(&self, k: &u32) -> Option<&Texture> {
        Images::get(self, k)
    }
    fn ensure(&mut self, k: u32, t: Texture) {
        self.ensure_with(k, || t);
    }
}

impl Images {
    pub fn snapshot(&self) -> Self {
        Self {
            map: self.map.clone(),
            base: Some(self.map.clone()),
            fed: OnceLock::new(),
        }
    }

    pub fn current(&self, live: &Self) -> bool {
        self.base.as_ref().is_none_or(|b| Arc::ptr_eq(b, &live.map))
    }

    pub fn resident(&self, k: &u32) -> bool {
        self.base
            .as_ref()
            .and_then(|b| b.get(k))
            .zip(self.map.get(k))
            .is_some_and(|(a, b)| Arc::ptr_eq(a, b))
    }

    // Only keys read by this recipe must still name their original versions.
    pub fn rebase(&mut self, live: &Self, used: &Self) -> bool {
        if self.current(live) {
            return true;
        }
        let Some(base) = self.base.as_ref() else {
            return false;
        };
        if used.map.keys().any(|k| match (base.get(k), live.map.get(k)) {
            (Some(a), Some(b)) => !Arc::ptr_eq(a, b),
            (None, None) => false,
            _ => true,
        }) {
            return false;
        }
        if Arc::ptr_eq(base, &self.map) {
            self.map = live.map.clone();
        } else {
            let next = Arc::make_mut(&mut self.map);
            for (key, t) in live.map.iter() {
                if let Some(old) = next.get_mut(key) {
                    if !Arc::ptr_eq(old, t) {
                        *old = t.clone();
                    }
                } else {
                    return false;
                }
            }
        }
        self.base = Some(live.map.clone());
        true
    }

    pub fn publish(&mut self) {
        self.base = None;
        self.slots_fed();
    }

    pub fn subset(&self, keys: impl IntoIterator<Item = u32>) -> Option<Self> {
        let mut map = Table::new();
        for k in keys {
            map.insert(k, self.map.get(&k)?.clone());
        }
        Some(Self {
            map: Arc::new(map),
            base: self.base.clone(),
            fed: OnceLock::new(),
        })
    }

    pub fn handle(&self, k: &u32) -> Option<Arc<Texture>> {
        self.map.get(k).cloned()
    }
    pub fn capacity(&self) -> usize {
        self.map.capacity()
    }
    pub fn contains_key(&self, k: &u32) -> bool {
        self.map.contains_key(k)
    }
    pub fn get(&self, k: &u32) -> Option<&Texture> {
        self.map.get(k).map(Arc::as_ref)
    }
    pub fn values(&self) -> impl Iterator<Item = &Texture> {
        self.map.values().map(Arc::as_ref)
    }
    pub fn insert(&mut self, k: u32, t: Texture) {
        self.share(k, Arc::new(t));
    }
    pub fn share(&mut self, k: u32, t: Arc<Texture>) {
        if self.base.is_none() && self.fed.get().is_some() {
            crate::viewer::gpu::slot_pixels::ahead::offer(&t);
        }
        Arc::make_mut(&mut self.map).insert(k, t);
    }
    pub fn ensure_with(&mut self, k: u32, make: impl FnOnce() -> Texture) {
        if !self.contains_key(&k) {
            self.insert(k, make());
        }
    }
}
impl std::ops::Index<&u32> for Images {
    type Output = Texture;
    fn index(&self, k: &u32) -> &Texture {
        &self.map[k]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unrelated_animation_survives_a_late_exchange() {
        let t = |v| Texture {
            w: 1,
            h: 1,
            rgba: vec![[v; 4]],
        };
        let mut live = Images::default();
        live.insert(1, t(1));
        live.insert(2, t(2));
        let mut draft = live.snapshot();
        draft.insert(3, t(3));
        let chosen = draft.subset([1, 3]).unwrap();
        live.insert(2, t(4));
        assert!(draft.rebase(&live, &chosen));
        assert!(std::ptr::eq(&draft[&2], &live[&2]));
        live.insert(1, t(5));
        assert!(!draft.rebase(&live, &chosen));
    }
    #[test]
    fn repaint_keeps_the_snapshot_and_invalidates_publication() {
        let t = |v| Texture {
            w: 2048,
            h: 2048,
            rgba: vec![[v; 4]; 2048 * 2048],
        };
        let mut live = Images::default();
        live.insert(3, t(1));
        let snapshot = live.snapshot();
        let subset = snapshot.subset([3]).unwrap();
        assert!(subset.resident(&3));
        assert!(std::ptr::eq(&live[&3], &subset[&3]));
        live.insert(3, t(2));
        assert!(!snapshot.current(&live));
        assert_eq!(subset[&3].rgba[0], [1; 4]);
        assert_eq!(live[&3].rgba[0], [2; 4]);
    }
}
