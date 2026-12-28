//! Pack side of private body preparation. Keep live RAM and mutable Props here.

pub(crate) mod body_jobs;
pub(crate) mod field_owner;

use super::{MOBY_PROG, MobyRec, RamClass, Texture, texreq, texreq_mips};
use rac_engine::viewer::gpu::plan64::{self, Charge, Epoch};
use std::sync::Arc;

/// The single gate for every pack hook. A partial merge always uses the old path.
pub(crate) fn enabled() -> bool {
    field_owner::WIRED && body_jobs::WIRED && plan64::enabled()
}

/// Highest priority last. Never evict a visible request for speculation.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum Priority {
    Ahead,
    Visible,
    PlayerOrWeapon,
}

/// One immutable texture reading. Missing data can warm a model but cannot certify it.
pub(crate) struct Image {
    /// Original GS texture word, in class slot order.
    pub word: u64,
    /// Pixels and version read together.
    pub base: Option<(Arc<Texture>, u32)>,
    /// TEX1 and both mip base registers.
    pub regs: Option<texreq_mips::Regs>,
    /// Authored levels above zero.
    pub lower: Option<Arc<Vec<Texture>>>,
}

impl Image {
    fn read(word: u64) -> Self {
        Self {
            word,
            base: texreq::get_versioned(word),
            regs: texreq_mips::regs(word),
            lower: texreq_mips::chain(word),
        }
    }

    fn same(&self, other: &Self) -> bool {
        self.word == other.word
            && self.regs == other.regs
            && match (&self.base, &other.base) {
                (Some((a, av)), Some((b, bv))) => av == bv && Arc::ptr_eq(a, b),
                (None, None) => true,
                _ => false,
            }
            && match (&self.lower, &other.lower) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                (None, None) => true,
                _ => false,
            }
    }

    // The base and mip registers live under separate locks.
    fn current(&self) -> bool {
        let Some((base, version)) = &self.base else {
            return false;
        };
        self.same(&Self::read(self.word))
            && texreq::get_versioned(self.word).is_some_and(|(t, v)| v == *version && Arc::ptr_eq(&t, base))
    }
}

/// One requested instance in record order. Do not retain the joint matrices.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Instance {
    /// Record address within the field.
    pub record: u32,
    /// Raw joint count before wardrobe changes.
    pub palette: Option<usize>,
    /// Raw colour word, before checking the selected mesh's tail.
    pub tint: Option<u32>,
    /// Opacity after the game's distance fade.
    pub alpha: u8,
    /// Additive blend route.
    pub additive: bool,
    /// Rigid instance requiring the CPU stretch path.
    pub stretched: bool,
}

/// One game-thread offer. A file class pins its LevelTex through RamClass.
pub(crate) struct Offer {
    /// Identity of this load.
    pub epoch: Epoch,
    /// Producer field, for scheduling only.
    pub field: u64,
    /// Unit with decoded mesh, model, revision, texture words and file data.
    pub class: Arc<RamClass>,
    /// Repeated instances, or empty for a speculative class.
    pub instances: Vec<Instance>,
    /// Visible work precedes speculative warmup.
    pub priority: Priority,
    /// Versioned GS inputs in the same order as RamClass::tex0.
    pub images: Vec<Image>,
    /// Held until the last consumer releases the source.
    pub memory: Charge,
}

impl Offer {
    /// Game thread, outside the native lock. Preserve the moby draw program filter.
    pub(crate) fn capture(
        epoch: &Epoch,
        field: u64,
        class: Arc<RamClass>,
        records: &[MobyRec],
        priority: Priority,
        memory: Charge,
    ) -> Option<Self> {
        if !enabled() || !epoch.live() {
            return None;
        }
        let instances: Vec<_> = records
            .iter()
            .filter(|m| m.class == class.hdr)
            .map(|m| Instance {
                record: m.addr,
                palette: m.pose.as_ref().map(|p| p.len()),
                tint: m.tint,
                alpha: m.alpha,
                additive: m.additive,
                stretched: class.class.joints == 0
                    && m.pose.is_none()
                    && !crate::prop_stretch::live()
                    && crate::prop_stretch::factors(m.rows).is_some(),
            })
            .collect();
        if priority != Priority::Ahead && instances.is_empty() {
            return None;
        }
        let mut images: Vec<_> = class
            .tex0
            .iter()
            .map(|&word| {
                if priority != Priority::Ahead {
                    texreq::want_prog(word, MOBY_PROG);
                }
                Image::read(word)
            })
            .collect();
        // Local outfits have independent maps even before the first GS read.
        if class.class.mesh.name.starts_with("costume/") && images.iter().any(|i| i.base.is_none()) {
            images.clear();
        }
        Some(Self {
            epoch: epoch.clone(),
            field,
            class,
            instances,
            priority,
            images,
            memory,
        })
    }

    /// Check again after cooking and immediately before the swap.
    /// Pack replacements and final material choices need their own revision check.
    pub(crate) fn current(&self, picture: &Picture) -> bool {
        self.epoch.same(&picture.epoch)
            && self.epoch.live()
            && picture.classes.iter().any(|c| {
                let old = &self.class;
                (c.hdr, c.model, c.rev) == (old.hdr, old.model, old.rev)
                    && (Arc::ptr_eq(c, old)
                        || (c.file
                            && old.file
                            && Arc::ptr_eq(&c.class, &old.class)
                            && c.level_tex
                                .as_ref()
                                .zip(old.level_tex.as_ref())
                                .is_some_and(|(a, b)| Arc::ptr_eq(a, b))))
            })
            && self.images.iter().all(Image::current)
    }
}

/// Window snapshot retained across redraws. Camera, blend and poses remain live.
pub(crate) struct Picture {
    /// The installed world, independent of the frame lease generation.
    pub epoch: Epoch,
    /// GS packet field.
    pub packet: u64,
    /// Requested pose field, used by smoothing and shadow sampling.
    pub wanted: u64,
    /// Actual mobies_at entry, possibly older or the oldest available.
    pub sample: u64,
    /// Classes selected by the game's weapon history for sample.
    pub classes: Vec<Arc<RamClass>>,
    /// Raw records before smoothing, alias selection and visor insertion.
    pub records: Arc<Vec<MobyRec>>,
    /// Original units already drawn by this field's display-target packets.
    pub residual: Option<Vec<u32>>,
    /// Accounts for the snapshot while pinned.
    pub memory: Charge,
}

/// Game or window. Stop publication first, then release queued inputs.
pub(crate) fn cancel(epoch: &Epoch) {
    epoch.cancel();
    body_jobs::discard(epoch);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_registers_and_lower_levels_are_independent() {
        let texture = || {
            Arc::new(Texture {
                w: 1,
                h: 1,
                rgba: vec![[0; 4]],
            })
        };
        let base = texture();
        let lower = Arc::new(Vec::new());
        let make = || Image {
            word: 8,
            base: Some((base.clone(), 9)),
            regs: Some([1, 2, 3]),
            lower: Some(lower.clone()),
        };
        let a = make();
        assert!(a.same(&make()));
        assert!(!a.same(&Image { base: None, ..make() }));
        assert!(!a.same(&Image {
            base: Some((texture(), 9)),
            ..make()
        }));
        assert!(!a.same(&Image {
            base: Some((base.clone(), 10)),
            ..make()
        }));
        assert!(!a.same(&Image {
            regs: Some([1, 3, 3]),
            ..make()
        }));
        assert!(!a.same(&Image {
            lower: Some(Arc::new(vec![])),
            ..make()
        }));
        assert!(!a.same(&Image { word: 7, ..make() }));
    }

    #[test]
    fn offers_only_contain_owned_thread_safe_values() {
        fn owned<T: Send + Sync + 'static>() {}
        owned::<Offer>();
        owned::<Picture>();
    }
}
