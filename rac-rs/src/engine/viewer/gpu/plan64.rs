//! Private body builds. The pack owns field selection and the CPU half of each install.
//! Only the window may publish a finished batch, before the first reader of the frame.

mod budget;
mod images;
pub mod why;
pub use images::{Images, TextureSet};
pub(in crate::viewer) mod transfer;

pub mod body_install;
pub mod upload_limit;

use crate::viewer::Gpu;
use rac_formats::{level::Texture, mobies::MobyClass};
use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

pub use body_install::{Batch, Lease, lease};
pub use budget::{CHUNK_BYTES, Charge, DEVICE, FRAME_BYTES, FRAME_TIME, HOST, Limit, Redraw};
pub(in crate::viewer) use transfer::{Copies, Submission};

/// Pack entry points also check both pack modules are connected.
pub fn enabled() -> bool {
    cfg!(panic = "unwind")
        && crate::devtune::f32("body_ready", 0.) > 0.5
        && crate::devtune::f32("field_owner", 1.) > 0.5
        && crate::devtune::f32("body_jobs", 1.) > 0.5
        && crate::devtune::f32("body_install", 1.) > 0.5
        && crate::devtune::f32("upload_limit", 1.) > 0.5
        && body_install::WIRED
        && upload_limit::WIRED
}

/// One world incarnation. Clones share cancellation even on a same-map restore.
#[derive(Clone, Debug)]
pub struct Epoch {
    run: u64,
    level: u32,
    core: u32,
    reader: u64,
    cancelled: Arc<AtomicBool>,
}

/// Discard the private result. No part of it may become visible.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Stale;

impl Epoch {
    /// Create once on entry, before publishing any requests for this world.
    pub fn new(level: u32, core: u32, reader: u64) -> Self {
        Self {
            run: crate::serve::generation(),
            level,
            core,
            reader,
            cancelled: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Check the level, core address and pack's class generation together.
    pub fn matches(&self, level: u32, core: u32, reader: u64) -> bool {
        (self.level, self.core, self.reader) == (level, core, reader) && self.live()
    }

    /// Identify the same load, even during cleanup after cancellation.
    pub fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.cancelled, &other.cancelled)
    }

    pub fn live(&self) -> bool {
        !self.cancelled.load(Ordering::Acquire)
            && self.run == crate::serve::generation()
            && !crate::viewer::metalpipe::boot::groups::stopped()
    }

    /// Invalidate outstanding leases without waiting for any consumer.
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
    }

    /// Run private work outside locks. An unwind disables this incarnation.
    pub fn attempt<T>(&self, work: impl FnOnce() -> T) -> Result<T, Stale> {
        if !self.live() {
            return Err(Stale);
        }
        let value = catch_unwind(AssertUnwindSafe(work)).map_err(|_| {
            self.cancel();
            Stale
        })?;
        self.live().then_some(value).ok_or(Stale)
    }
}

/// Version of the window's slots, bindings and reserved ranges.
#[derive(Clone, Debug)]
pub struct Layout {
    /// World that owns every referenced resource.
    pub epoch: Epoch,
    revision: u64,
}

impl Layout {
    /// Start with the installed scene and a fresh epoch.
    pub fn new(epoch: Epoch) -> Self {
        Self { epoch, revision: 0 }
    }

    /// Invalidate outstanding recipes after any structural change, including legacy growth.
    pub fn changed(&mut self) {
        match self.revision.checked_add(1) {
            Some(next) => self.revision = next,
            None => self.epoch.cancel(),
        }
    }

    /// A frame-pool borrow alone does not change the layout.
    pub fn accepts(&self, base: &Self) -> bool {
        self.revision == base.revision && self.epoch.same(&base.epoch) && self.epoch.live()
    }
}

/// Stable inputs to a native and Winner bind. Pose values stay per redraw.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct Key {
    /// Original drawing unit, including any detached part bits.
    pub unit: u32,
    /// Contents generation under this header.
    pub model: u32,
    /// Decode revision, including moved texture words.
    pub rev: u32,
    /// Actual selected class, including aliases and glass.
    pub class_id: u32,
    /// Visual identity before replacement.
    pub id: u64,
    /// Wardrobe fingerprint.
    pub costume_crc: u32,
    /// Winner part number, zero for the base.
    pub part: u32,
    /// Palette length. A rigid object differs from a one-joint pose.
    pub palette: Option<usize>,
    /// Effective tail colour after the class tint test.
    pub tint: Option<u32>,
    /// Detailed alias selection.
    pub detailed: bool,
    /// Retail opacity.
    pub alpha: u8,
    /// Additive material route.
    pub additive: bool,
    /// Requires CPU stretch.
    pub stretched: bool,
    /// Pack-assigned revision of the exact images, mip chains and page choices.
    pub materials: u64,
}

/// One changed slot. Repeated instances have distinct indices.
pub struct Slot {
    /// Final position in the pack's slot vector.
    pub index: usize,
    /// None releases the slot. Keep the pack's vacant class in the vector.
    pub body: Option<(Key, Arc<MobyClass>)>,
}

/// Worker-owned, fully resolved input. The pack retains it beside its private CPU changes.
pub struct Source {
    /// Layout used to plan the changes.
    pub base: Layout,
    /// Final prop classes in slot order.
    pub classes: Vec<u32>,
    /// Changed slots in increasing order, including appended and returned slots.
    pub changes: Vec<Slot>,
    /// Final keyed pixels used by the changed classes, including private pages.
    pub textures: Images,
    /// Authored levels by texture key, starting at level zero.
    pub chains: HashMap<u32, Vec<Texture>>,
}

impl Source {
    /// Reject duplicate destinations, mismatched aliases and missing appended slots.
    pub fn valid(&self, previous: usize) -> bool {
        let mut next = previous;
        let mut last = None;
        for slot in &self.changes {
            let i = slot.index;
            let Some(&class) = self.classes.get(i) else {
                return false;
            };
            if last.is_some_and(|p| p >= i) || i > next {
                return false;
            }
            if let Some((key, _)) = &slot.body {
                if key.class_id != class || key.palette == Some(0) {
                    return false;
                }
            } else if i >= previous {
                return false;
            }
            if i == next {
                next += 1;
            }
            last = Some(i);
        }
        next == self.classes.len()
            && self.textures.values().all(valid_texture)
            && self.chains.iter().all(|(key, levels)| {
                let Some((base, first)) = self.textures.get(key).zip(levels.first()) else {
                    return false;
                };
                levels.iter().all(valid_texture)
                    && (base.w, base.h) == (first.w, first.h)
                    && base.rgba == first.rgba
            })
    }
}

fn valid_texture(t: &Texture) -> bool {
    t.w != 0 && t.h != 0 && t.w.checked_mul(t.h) == Some(t.rgba.len())
}

/// Builder only. A stale recipe or panic leaves the live scene untouched.
pub fn cook(src: &Source, lease: Lease) -> Result<Batch, Stale> {
    if !src.base.accepts(&lease.base) || !src.valid(lease.slots) {
        return Err(why::stale("source"));
    }
    src.base.epoch.attempt(|| body_install::cook(src, lease))?
}

/// Window only. True once the last private copy has completed on the device.
pub fn uploads(g: &Gpu, batch: &mut Batch, current: &Layout, frame: &mut Redraw) -> Result<bool, Stale> {
    if !current.accepts(&batch.base) {
        return Err(Stale);
    }
    current.epoch.attempt(|| {
        batch.reserved()?;
        let allowed = frame.fits(upload_limit::handoff_cost());
        let before = frame.remaining();
        let done = batch.copies.advance(&current.epoch, frame, allowed, |part| {
            upload_limit::submit(g, part)
        })?;
        if before != frame.remaining() {
            batch.submitted();
        }
        Ok(done && !batch.more())
    })?
}

/// Window only, after validating pack inputs. On success swap the CPU half immediately.
/// Include the pack's worst swap and cleanup cost. False keeps the batch private.
pub fn admit(
    g: &mut Gpu,
    batch: &mut Batch,
    current: &mut Layout,
    frame: &Redraw,
    pack_cost: Duration,
) -> Result<bool, Stale> {
    if !current.accepts(&batch.base) {
        return Err(Stale);
    }
    let total = pack_cost.saturating_add(batch.publish);
    if total >= FRAME_TIME {
        return Err(why::stale("swap_time"));
    }
    if batch.more()
        || !batch.copies.complete()?
        || pack_cost.is_zero()
        || batch.publish.is_zero()
        || !frame.fits(total)
    {
        return Ok(false);
    }
    let Some(readers) = current.epoch.attempt(|| upload_limit::last_use(g))? else {
        why::note("reader_fence", line!());
        return Ok(false);
    };
    if !frame.fits(total) {
        return Ok(false);
    }
    body_install::commit(g, batch)?;
    batch.readers = Some(readers);
    current.changed();
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reloading_and_reusing_slots_invalidate_work() {
        let e = Epoch::new(1, 2, 3);
        assert!(e.matches(1, 2, 3));
        assert!(!e.matches(1, 4, 3));
        assert!(!e.matches(1, 2, 4));
        let mut live = Layout::new(e.clone());
        let old = live.clone();
        assert!(live.accepts(&old));
        assert!(!live.accepts(&Layout::new(Epoch::new(1, 2, 3))));
        live.changed();
        assert!(!live.accepts(&old));
        assert_eq!(e.attempt(|| old.epoch.cancel()), Err(Stale));
        assert!(live.epoch.same(&old.epoch));
        assert!(!live.accepts(&live));
        assert_eq!(e.attempt::<()>(|| unreachable!()), Err(Stale));
    }

    #[cfg(panic = "unwind")]
    #[test]
    fn panic_disables_only_the_failed_world() {
        let e = Epoch::new(1, 2, 3);
        assert_eq!(e.attempt::<()>(|| panic!("builder")), Err(Stale));
        assert!(!e.live());
        assert!(Epoch::new(1, 2, 3).live());
    }

    #[test]
    fn rejected_layouts_never_reach_the_builder() {
        let mut src = Source {
            base: Layout::new(Epoch::new(0, 0, 0)),
            classes: vec![4, 5],
            changes: vec![Slot { index: 1, body: None }],
            textures: Images::default(),
            chains: HashMap::new(),
        };
        assert!(src.valid(2));
        let pixel = |v| Texture {
            w: 1,
            h: 1,
            rgba: vec![[v; 4]],
        };
        src.textures.insert(4, pixel(2));
        src.chains.insert(4, vec![pixel(3)]);
        assert!(!src.valid(2));
        src.chains.insert(4, vec![pixel(2)]);
        assert!(src.valid(2));
        assert!(!valid_texture(&Texture {
            w: usize::MAX,
            h: 2,
            rgba: vec![]
        }));
        assert!(!src.valid(1));
        assert!(!src.valid(3));
        src.changes.push(Slot { index: 1, body: None });
        assert!(!src.valid(2));
        src.changes[1].index = 0;
        assert!(!src.valid(2));
        src.changes[1].index = 2;
        assert!(!src.valid(2));
    }

    #[test]
    fn private_values_can_cross_the_worker_boundary() {
        fn owned<T: Send + 'static>() {}
        owned::<Source>();
        owned::<Lease>();
        owned::<Batch>();
    }
}
