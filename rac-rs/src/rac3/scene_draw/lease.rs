//! A frame can return its models only to the scene that lent them.
use super::Props;
use std::sync::{Mutex, MutexGuard};

struct Slot {
    generation: u64,
    props: Option<Props>,
}

pub(super) struct Pool(Mutex<Slot>);

pub(super) struct Lease<'a> {
    pool: &'a Pool,
    generation: u64,
    locked: Option<MutexGuard<'a, Slot>>,
    taken: Option<Props>,
}

#[derive(Clone, Copy)]
pub(super) struct Stamp<'a> {
    pool: &'a Pool,
    generation: u64,
}

impl Stamp<'_> {
    pub(super) fn current(self) -> bool {
        self.pool.0.try_lock().is_ok_and(|s| s.generation == self.generation && s.props.is_none())
    }
}

impl Pool {
    pub(super) const fn new() -> Self {
        Self(Mutex::new(Slot {
            generation: 0,
            props: None,
        }))
    }

    pub(super) fn acquire(&self) -> Option<Lease<'_>> {
        let parallel = cfg!(panic = "unwind")
            && rac_engine::viewer::bgpool::local_frame_threads() >= 2
            && ["ray_side", "pose_grain", "tex_pair", "cover_batch", "page_batch", "refresh_batch", "slot_batch"]
                .iter()
                .any(|key| rac_engine::devtune::f32(key, 0.) > 0.5);
        self.borrow(parallel || super::body64::enabled())
    }

    fn borrow(&self, release: bool) -> Option<Lease<'_>> {
        let mut slot = self.0.lock().ok()?;
        slot.generation = slot.generation.wrapping_add(1);
        let generation = slot.generation;
        if release {
            let taken = slot.props.take();
            drop(slot);
            Some(Lease {
                pool: self,
                generation,
                locked: None,
                taken,
            })
        } else {
            Some(Lease {
                pool: self,
                generation,
                locked: Some(slot),
                taken: None,
            })
        }
    }

    pub(super) fn reset(&self) {
        if let Ok(mut slot) = self.0.lock() {
            slot.generation = slot.generation.wrapping_add(1);
            let old = slot.props.take();
            drop(slot);
            drop(old);
        }
    }
}

impl<'a> Lease<'a> {
    pub(super) fn stamp(&self) -> Stamp<'a> {
        Stamp { pool: self.pool, generation: self.generation }
    }

    pub(super) fn slot(&mut self) -> &mut Option<Props> {
        match &mut self.locked {
            Some(slot) => &mut slot.props,
            None => &mut self.taken,
        }
    }
}

impl Drop for Lease<'_> {
    fn drop(&mut self) {
        if self.locked.is_none()
            && let Ok(mut slot) = self.pool.0.lock()
            && slot.generation == self.generation
            && slot.props.is_none()
        {
            slot.props = self.taken.take();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reset_during_frame_discards_the_lease() {
        let pool = Pool::new();
        let mut frame = pool.borrow(true).unwrap();
        let stamp = frame.stamp();
        assert!(stamp.current());
        frame.slot().get_or_insert_with(Props::default).level = 7;
        assert!(pool.0.try_lock().unwrap().props.is_none());
        pool.reset();
        assert!(!stamp.current());
        drop(frame);
        assert!(pool.0.lock().unwrap().props.is_none());
    }

    #[test]
    fn returning_early_and_replacing_the_scene() {
        let pool = Pool::new();
        let mut first = pool.borrow(false).unwrap();
        assert!(pool.0.try_lock().is_err());
        first.slot().get_or_insert_with(Props::default).level = 3;
        drop(first);
        let mut frame = pool.borrow(true).unwrap();
        assert_eq!(frame.slot().as_ref().unwrap().level, 3);
        drop(frame);
        let old = pool.borrow(true).unwrap();
        let mut new = pool.borrow(true).unwrap();
        new.slot().get_or_insert_with(Props::default).level = 9;
        drop(new);
        drop(old);
        assert_eq!(pool.0.lock().unwrap().props.as_ref().unwrap().level, 9);
    }
}
