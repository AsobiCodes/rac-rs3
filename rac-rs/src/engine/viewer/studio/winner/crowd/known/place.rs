//! Large immutable streams can live at the first successful palette base.
//! The cache and slot then own the same vertex allocation. Indices always
//! remain local in the cache. Scratch, upload and edit rules stay in Resident.
use super::{Arc, Bind, Cache};
use super::super::{residency, resident::Resident};

pub(in crate::viewer::studio::winner::crowd) struct Stored {
    pub(in crate::viewer::studio::winner::crowd) bind: Bind<Resident>,
    pub(in crate::viewer::studio::winner::crowd) first: usize,
}

impl Bind {
    pub(in crate::viewer::studio::winner::crowd) fn resident(self) -> Bind<Resident> {
        let Self { vertices, indices, patches, hair, used, worn, wet, split, asked } = self;
        Bind { vertices: vertices.into(), indices, patches, hair, used, worn, wet, split, asked }
    }
}

impl Stored {
    pub(super) fn new(bind: Bind) -> Arc<Self> {
        Arc::new(Self { bind: bind.resident(), first: 0 })
    }

    pub(super) fn bytes(&self) -> usize { self.bind.bytes() }

    // The slow path can see an earlier placement after a live switch change.
    pub(in crate::viewer::studio::winner::crowd) fn local(&self) -> Bind<Resident> {
        let mut bind = self.bind.clone();
        if self.first != 0 { residency::rebase(&mut bind.vertices, self.first, 0); }
        bind
    }
}

impl Cache {
    pub(in crate::viewer::studio::winner::crowd) fn anchor(
        &mut self, stream: Arc<Stored>, first: usize,
    ) -> Arc<Stored> {
        // Only a freshly saved stream can change basis. The lookup and
        // allocation are separate, so check identity before releasing it.
        // Local joint numbers are integers 0..255. Require an exact f32
        // round trip for every possible index, including fur vertices.
        if first > (1 << 24) - 256 || !matches!(&stream.bind.vertices, Resident::Owned(_)) {
            return stream;
        }
        let Some(last) = self.saved.back_mut().filter(|s| Arc::ptr_eq(&s.bind, &stream)) else {
            return stream;
        };
        drop(stream);
        if let Some(saved) = Arc::get_mut(&mut last.bind)
            && let Resident::Owned(vertices) = &mut saved.bind.vertices
        {
            let _span = crate::viewer::profile::span("cast_place");
            if first != 0 && vertices.len() >= 32768 && crate::viewer::bgpool::local_frame_threads() >= 2 {
                use rayon::prelude::*;
                vertices.par_chunks_mut(8192).for_each(|v| residency::rebase(v, 0, first));
            } else if first != 0 {
                residency::rebase(vertices, 0, first);
            }
            saved.first = first;
            saved.bind.vertices = Resident::Shared(Arc::new(std::mem::take(vertices)));
        }
        last.bind.clone()
    }
}
