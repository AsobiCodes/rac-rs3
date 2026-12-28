//! Ownership is fixed when the window takes a GS picture.

mod inputs;
mod warm;

pub(crate) use inputs::Producer;

use super::super::residual_at;
use super::cancel;
use super::{Charge, Epoch, Picture};
use crate::native::NativeState;
use crate::shared::Shared;
use rac_engine::viewer::gpu::plan64::HOST;
use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::Ordering;

/// Enable only with the game offers, window pin and lifecycle hooks in place.
pub(super) const WIRED: bool = true;

/// Only the game starts work. The window can revoke it before a scene swap.
#[derive(Default)]
pub(crate) struct World {
    epoch: Option<Epoch>,
    replacement: Option<Epoch>,
    unsafe_through: Option<u64>,
    stopped: bool,
}

impl World {
    pub(crate) fn reset(&mut self) {
        self.unsafe_through = None;
        self.replacement = None;
        if let Some(epoch) = self.epoch.take() {
            cancel(&epoch);
        }
    }

    // The game supplies the next token. No work uses it before installation.
    pub(crate) fn install(&mut self, key: Option<(u32, u32)>, reader: u64) {
        let next = self.replacement.take();
        self.reset();
        self.epoch = next.filter(|e| key.is_some_and(|(l, c)| e.matches(l, c, reader)));
    }

    pub(crate) fn begin(&mut self, key: (u32, u32), reader: u64) -> Option<Epoch> {
        if self.stopped {
            return None;
        }
        self.replacement
            .get_or_insert_with(|| Epoch::new(key.0, key.1, reader));
        let epoch = self.epoch.get_or_insert_with(|| Epoch::new(key.0, key.1, reader));
        // A panic leaves the cancelled token in place until the scene resets.
        epoch.matches(key.0, key.1, reader).then(|| epoch.clone())
    }

    pub(crate) fn uncertain(&mut self, field: u64) {
        self.reset();
        self.unsafe_through = Some(field);
    }

    fn accepts(&self, sample: u64) -> bool {
        self.unsafe_through.is_none_or(|last| sample > last)
    }
}

pub(crate) fn ending(sh: &Shared) -> bool {
    sh.quit.load(Ordering::Acquire)
        || sh.quit_req.load(Ordering::Acquire)
        || sh.no_picture.load(Ordering::Acquire)
        || sh.over.load(Ordering::Acquire)
        || rac_engine::viewer::gpu_lost::gone().is_some()
}

/// Also used before changing switches. Never gate cleanup on the new switches.
pub(crate) fn stop(sh: &Shared, permanent: bool) {
    let mut s = sh.native.lock().unwrap_or_else(|e| e.into_inner());
    s.bodies.stopped |= permanent;
    s.bodies.reset();
}

pub(crate) fn restart(sh: &Shared) -> bool {
    stop(sh, true);
    let ok = crate::states::restart_into_quick(&sh.field);
    if !ok && let Ok(mut s) = sh.native.lock() {
        s.bodies.stopped = false;
    }
    ok
}

pub(crate) struct Run<'a>(pub(crate) &'a Shared);

impl Drop for Run<'_> {
    fn drop(&mut self) {
        stop(self.0, true);
    }
}

thread_local! {
    static SHOWN: RefCell<Option<Arc<Picture>>> = const { RefCell::new(None) };
}

/// Window, once per received picture. Use the same fallback and weapon history
/// as frame_inner. Only actual display submissions can suppress native colour.
pub(crate) fn route(
    s: &NativeState,
    epoch: &Epoch,
    key: (u32, u32),
    packet: u64,
    overlay: bool,
    memory: Charge,
) -> Option<Picture> {
    if !s.world_ok || !epoch.matches(key.0, key.1, s.moby_level) {
        return None;
    }
    let wanted = packet.saturating_sub(crate::field_lag::mobies());
    select(s, epoch, packet, wanted, memory, |field| {
        if overlay {
            rac_engine::gsfull::orphan::submitted_at(field)
        } else {
            None
        }
    })
}

fn select(
    s: &NativeState,
    epoch: &Epoch,
    packet: u64,
    wanted: u64,
    memory: Charge,
    submitted: impl FnOnce(u64) -> Option<Arc<[u64]>>,
) -> Option<Picture> {
    let (sample, _) = s
        .mobies
        .iter()
        .rev()
        .find(|m| m.0 <= wanted)
        .or(s.mobies.front())?;
    if !s.bodies.accepts(*sample) {
        return rac_engine::viewer::gpu::plan64::why::none("pin_uncertain");
    }
    let (_, classes, records) = s.mobies_at(wanted)?;
    Some(Picture {
        epoch: epoch.clone(),
        packet,
        wanted,
        sample: *sample,
        classes,
        records,
        residual: residual_at(s, packet, submitted),
        memory,
    })
}

/// A redraw without an arrival keeps its previous selection.
pub(crate) fn arrive(sh: &Shared, packet: u64, supported: bool, overlay: bool) {
    let _time = rac_engine::viewer::profile::span("body_pin");
    let picture = supported
        .then(|| {
            let s = sh
                .native
                .try_lock()
                .ok()
                .or_else(|| rac_engine::viewer::gpu::plan64::why::none("pin_busy"))?;
            let epoch = s.bodies.epoch.as_ref()?;
            let key = s.resident?;
            epoch
                .attempt(|| {
                    let memory = inputs::pin_memory(&s, packet)?;
                    route(&s, epoch, key, packet, overlay, memory)
                })
                .ok()
                .flatten()
        })
        .flatten();
    pin(picture);
}

/// Window, after releasing the native lock. Clear on every unsupported picture or reset.
pub(crate) fn pin(picture: Option<Picture>) {
    SHOWN.with_borrow_mut(|shown| *shown = picture.map(Arc::new));
}

/// Window, before each redraw. A missing or cancelled pin selects the old path.
pub(crate) fn current() -> Option<Arc<Picture>> {
    SHOWN.with_borrow(|shown| shown.as_ref().filter(|p| p.epoch.live()).cloned())
}

#[cfg(test)]
pub(crate) mod cases;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actual_pose_and_residual_packet_have_different_clocks() {
        let epoch = Epoch::new(1, 2, 3);
        let mut s = NativeState::default();
        s.mobies.push_back((8, Arc::new(Vec::new())));
        s.mobies.push_back((11, Arc::new(Vec::new())));
        s.residual.push_back((10, Arc::new(vec![(7, vec![5])])));
        let get = |wanted| {
            select(&s, &epoch, 10, wanted, HOST.reserve(256).unwrap(), |f| {
                assert_eq!(f, 10);
                Some(Arc::from([5u64]))
            })
            .unwrap()
        };
        assert_eq!(get(1).sample, 8);
        let p = get(9);
        assert_eq!((p.packet, p.wanted, p.sample), (10, 9, 8));
        assert_eq!(p.residual.as_deref(), Some([7u32].as_slice()));
        pin(Some(p));
        assert!(Arc::ptr_eq(&current().unwrap(), &current().unwrap()));
        epoch.cancel();
        assert!(current().is_none());
        pin(None);
    }

    #[test]
    fn cancellation_outlives_the_pin_and_same_key_reload_is_distinct() {
        let sh = Shared::default();
        let key = (9, 0x300000);
        let epoch = {
            let mut s = sh.native.lock().unwrap();
            s.world_ok = true;
            s.resident = Some(key);
            s.moby_level = 5;
            s.mobies.push_back((0, Arc::new(Vec::new())));
            s.bodies.begin(key, 5).unwrap()
        };
        arrive(&sh, 0, true, false);
        let old = current().unwrap();
        assert_eq!((old.wanted, old.sample), (0, 0));
        assert!(old.epoch.same(&epoch));
        stop(&sh, false);
        assert!(current().is_none() && !old.epoch.live());
        let next = sh.native.lock().unwrap().bodies.begin(key, 5).unwrap();
        assert!(!next.same(&old.epoch));
        arrive(&sh, 0, true, false);
        assert!(current().unwrap().epoch.same(&next));
        arrive(&sh, 1, false, false);
        assert!(current().is_none());
        stop(&sh, true);
        assert!(sh.native.lock().unwrap().bodies.begin(key, 5).is_none());
    }

    #[test]
    fn reload_at_an_earlier_field_clears_the_previous_unsafe_sample() {
        let mut w = World::default();
        w.uncertain(92);
        assert!(!w.accepts(1));
        w.reset();
        assert!(w.accepts(1));
    }

    #[test]
    fn rebind_replaces_the_token_before_the_next_game_field() {
        let mut world = World::default();
        let key = (9, 0x300000);
        let old = world.begin(key, 5).unwrap();
        world.install(Some(key), 5);
        assert!(!old.live());
        let installed = world.epoch.clone().unwrap();
        assert!(!installed.same(&old));
        assert!(world.begin(key, 5).unwrap().same(&installed));
        world.install(Some(key), 6);
        assert!(!installed.live() && world.epoch.is_none());
    }

    #[test]
    fn pending_change_revokes_old_work_and_skipped_fields_cannot_restore_it() {
        let mut s = NativeState::default();
        let old = s.bodies.begin((1, 2), 3).unwrap();
        let mut reader = Producer::default();
        reader.begin(Some(old.clone()));
        reader.invalidate();
        assert!(reader.uncertain() && !old.live());
        s.bodies.uncertain(8);
        let next = s.bodies.begin((1, 2), 3).unwrap();
        s.mobies.push_back((8, Arc::new(Vec::new())));
        s.mobies.push_back((11, Arc::new(Vec::new())));
        let get = |wanted| select(&s, &next, 12, wanted, HOST.reserve(256).unwrap(), |_| None);
        assert!(get(10).is_none());
        assert_eq!(get(11).unwrap().sample, 11);
        next.cancel();
        assert!(s.bodies.begin((1, 2), 3).is_none());
    }
}
