//! A live slot owns its vertices. Large deferred uploads can temporarily
//! retain the same allocation. Recolouring or rebasing cannot mutate bytes
//! pinned by any pending, handed-over or currently draining write.
use crate::viewer::GatedQueue;
use std::ops::{Deref, DerefMut};
use std::sync::Arc;

type Vertex = [f32; 16];
const MIN_VERTICES: usize = 4096; // 256 KiB

#[derive(Clone)]
pub(super) enum Resident {
    Owned(Vec<Vertex>),
    Shared(Arc<Vec<Vertex>>),
}

impl From<Vec<Vertex>> for Resident {
    fn from(v: Vec<Vertex>) -> Self { Self::Owned(v) }
}

impl Deref for Resident {
    type Target = [Vertex];
    fn deref(&self) -> &[Vertex] {
        match self {
            Self::Owned(v) => v,
            Self::Shared(v) => v.as_slice(),
        }
    }
}

impl DerefMut for Resident {
    fn deref_mut(&mut self) -> &mut [Vertex] {
        match self {
            Self::Owned(v) => v,
            Self::Shared(v) => Arc::make_mut(v).as_mut_slice(),
        }
    }
}

impl Resident {
    pub(super) fn capacity(&self) -> usize {
        match self {
            Self::Owned(v) => v.capacity(),
            Self::Shared(v) => v.capacity(),
        }
    }

    /// Repacking may borrow the old slot's allocation only if no other
    /// owner can read it. Never clone the old contents just to recycle it.
    pub(super) fn take_unique(&mut self) -> Option<Vec<Vertex>> {
        let v = match self {
            Self::Owned(v) => v,
            Self::Shared(v) => Arc::get_mut(v)?,
        };
        Some(std::mem::take(v))
    }

    #[track_caller]
    pub(super) fn upload(&mut self, q: &GatedQueue, skin: &wgpu::Buffer, start: u32) {
        let offset = u64::from(start) * 64;
        if self.len() >= MIN_VERTICES && q.defers_writes() && !q.stages_batch()
            && crate::devtune::f32("cast_share", 0.) > 0.5
        {
            if let Self::Owned(v) = self {
                *self = Self::Shared(Arc::new(std::mem::take(v)));
            }
            if let Self::Shared(v) = self {
                q.write_shared(skin, offset, v);
                return;
            }
        }
        q.write_buffer(skin, offset, bytemuck::cast_slice(&self[..]));
    }
}
