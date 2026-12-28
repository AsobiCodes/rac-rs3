//! Private renderer state. Extend Lease and Batch here, keeping renderer internals
//! out of the game pack and the presenter.

mod materials;
mod model;
pub use model::Model;
mod native;
mod record;
mod snapshot;

use super::{Charge, Copies, Epoch, HOST, Layout, Source, Stale};
use crate::viewer::Gpu;
use crate::viewer::gpu::plan64::why as trace;
#[cfg(feature = "scene-winner")]
use crate::viewer::studio::winner::pages::early::{CastLease, CastSwap};
pub(in crate::viewer) use record::Recorder;
pub(in crate::viewer::gpu) use snapshot::{available, legacy_capacity, legacy_changed, note_write};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering},
};
use std::time::{Duration, Instant};

static WORST_NS: AtomicU64 = AtomicU64::new(0);

/// Enable only with private construction and atomic installation implemented.
pub(super) const WIRED: bool = true;

/// Immutable resources and exclusive unpublished destinations for one builder.
/// This never borrows the pack's scene or its frame lease.
pub struct Lease {
    pub(super) base: Layout,
    pub(super) slots: usize,
    device: wgpu::Device,
    native: native::Base,
    materials: materials::Materials,
    #[cfg(feature = "scene-winner")]
    cast: CastLease,
    _memory: Charge,
}

impl Lease {
    pub fn open(&self) -> bool {
        #[cfg(feature = "scene-winner")]
        if !self.cast.open() {
            return false;
        }
        self.base.epoch.live()
    }
}

struct Install {
    native: native::Native,
    materials: materials::Materials,
    #[cfg(feature = "scene-winner")]
    cast: CastSwap,
    _memory: Charge,
    storage: record::Storage,
    device: wgpu::Device,
}

/// Worker result. Keep reservations, staging and old handles until safe retirement.
pub struct Batch {
    pub(super) base: Layout,
    pub(super) copies: Copies,
    pub(super) publish: Duration,
    /// Filled at commit. Old resources stay here until their last draw finishes.
    pub(super) readers: Option<Arc<AtomicBool>>,
    install: Option<Install>,
}

impl Batch {
    pub(super) fn reserved(&self) -> Result<(), Stale> {
        let p = self.install.as_ref().ok_or_else(|| trace::stale("no_install"))?;
        snapshot::with_window(&p.native.base.tail, || ())
    }
    pub(super) fn submitted(&self) {
        if let Some(p) = &self.install {
            p.native.base.tail.submitted.store(true, Ordering::Release);
        }
    }
    pub(super) fn more(&self) -> bool {
        self.install.as_ref().is_some_and(|p| p.storage.more())
    }

    /// Builder only. Recycle staging once its last submission has finished.
    pub fn refill(&mut self) -> Result<(), Stale> {
        let p = self
            .install
            .as_mut()
            .ok_or_else(|| trace::stale("install_refill"))?;
        p.storage
            .refill(&p.device, &self.base.epoch, &mut self.copies, p.native.vertices())
    }
    /// Wait off-window for both abandoned copies and draws using replaced resources.
    pub fn in_flight(&self) -> bool {
        self.copies.in_flight() || self.readers.as_ref().is_some_and(|r| !r.load(Ordering::Acquire))
    }
}

/// A cancelled upload can still own the unused tail.
pub fn lease_busy() -> bool {
    snapshot::busy()
}

/// Window, before work starts. None leaves every live slot with the old path.
pub fn lease(g: &Gpu, base: &Layout) -> Option<Lease> {
    if !super::enabled() || !base.epoch.live() || g.level != base.epoch.level as usize {
        return trace::none("install_lease");
    }
    base.epoch.attempt(|| capture(g, base)).ok().flatten()
}

fn capture(g: &Gpu, base: &Layout) -> Option<Lease> {
    let scene = g.scene.as_ref().or_else(|| trace::none("lease_scene"))?;
    let slots = scene.props_class.len();
    if slots != scene.props_ranges.len() || slots != scene.slot_runs.len() {
        return trace::none("install_capture");
    }
    let bytes = 32768
        + slots * 256
        + (scene.bind_groups.len() + scene.tex_slots.len() + scene.old_slots.len() + scene.live_tex.len())
            * 384;
    let memory = HOST.reserve(bytes).or_else(|| trace::none("lease_host"))?;
    let native = native::Base::capture(scene, base)?;
    let materials = materials::Materials::capture(g, scene)?;
    #[cfg(feature = "scene-winner")]
    let cast = CastLease::capture(g)?;
    Some(Lease {
        base: base.clone(),
        slots,
        device: g.device.clone(),
        native,
        materials,
        #[cfg(feature = "scene-winner")]
        cast,
        _memory: memory,
    })
}

/// Worker. Record private native and optional Winner data without queue access.
pub(super) fn cook(src: &Source, lease: Lease) -> Result<Batch, Stale> {
    if !src.base.accepts(&lease.base) {
        return Err(trace::stale("install_cook"));
    }
    let mut copies = Copies::new();
    let mut storage = record::Storage::default();
    let mut rec = Recorder {
        device: &lease.device,
        epoch: &lease.base.epoch,
        memory: &mut storage,
        copies: &mut copies,
    };
    let mut materials = lease.materials;
    let native = native::Native::cook(src, lease.native, &mut materials, &mut rec)?;
    rec.check()?;
    materials.prepare(src, &mut rec)?;
    rec.check()?;
    #[cfg(feature = "scene-winner")]
    let cast = lease.cast.cook(src, &mut rec)?;
    rec.check()?;
    let measured = materials.measure().max(Duration::from_micros(20));
    let install = Install {
        native,
        materials,
        #[cfg(feature = "scene-winner")]
        cast,
        _memory: lease._memory,
        storage,
        device: lease.device,
    };
    let publish = measured.max(Duration::from_nanos(WORST_NS.load(Ordering::Relaxed)));
    Ok(Batch {
        base: lease.base,
        copies,
        publish,
        readers: None,
        install: Some(install),
    })
}

/// Window. Reject before mutation or swap the entire prepared renderer state.
pub(super) fn commit(g: &mut Gpu, batch: &mut Batch) -> Result<(), Stale> {
    let start = Instant::now();
    let epoch = &batch.base.epoch;
    let _panic = CancelOnPanic(epoch);
    if !super::enabled()
        || !epoch.live()
        || g.level != epoch.level as usize
        || batch.readers.is_some()
        || batch.more()
        || !batch.copies.complete()?
    {
        return Err(trace::stale("install_commit"));
    }
    let p = batch
        .install
        .as_mut()
        .ok_or_else(|| trace::stale("install_commit"))?;
    epoch.attempt(|| {
        let scene = g.scene.as_ref().ok_or_else(|| trace::stale("install_commit"))?;
        if !p.native.base.valid(scene) {
            return Err(trace::stale("native_changed"));
        }
        if !p
            .materials
            .valid(scene, g.metalenv.studio.level, &p.native.base.tail)
        {
            return Err(trace::stale("bindings_changed"));
        }
        #[cfg(feature = "scene-winner")]
        if !p.cast.valid(g) {
            return Err(Stale);
        }
        Ok(())
    })??;
    let tail = p.native.base.tail.clone();
    snapshot::with_window(&tail, || {
        if !epoch.live() {
            return Err(trace::stale("install_commit"));
        }
        #[cfg(feature = "scene-winner")]
        p.cast.install(g);
        let scene = g.scene.as_mut().unwrap();
        p.materials.install(scene);
        p.native.install(scene);
        tail.release();
        Ok(())
    })??;
    let elapsed = start.elapsed();
    if elapsed < super::FRAME_TIME {
        WORST_NS.fetch_max(elapsed.as_nanos() as u64, Ordering::Relaxed);
    }
    batch.publish = elapsed;
    Ok(())
}

struct CancelOnPanic<'a>(&'a Epoch);

impl Drop for CancelOnPanic<'_> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.0.cancel();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lease_and_retirement_cross_the_builder_boundary() {
        fn send<T: Send>() {}
        send::<Lease>();
        send::<Batch>();
    }

    #[test]
    fn publication_panic_invalidates_the_epoch() {
        let epoch = Epoch::new(1, 2, 3);
        let _ = std::panic::catch_unwind(|| {
            let _guard = CancelOnPanic(&epoch);
            panic!("interrupted publication");
        });
        assert!(!epoch.live());
    }

    #[test]
    fn finished_copies_do_not_retire_an_older_draw() {
        let readers = Arc::new(AtomicBool::new(false));
        let batch = Batch {
            base: Layout::new(crate::viewer::gpu::plan64::Epoch::new(1, 2, 3)),
            copies: Copies::new(),
            publish: Duration::ZERO,
            readers: Some(readers.clone()),
            install: None,
        };
        assert!(batch.in_flight());
        readers.store(true, Ordering::Release);
        assert!(!batch.in_flight());
    }
}
