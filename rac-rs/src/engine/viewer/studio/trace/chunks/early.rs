//! S08. Compare this pose with the last submission and stage the same dirty
//! input ranges during the outstanding surface request. Never publish BLAS,
//! TLAS or previous-pose state until the normal record path accepts the frame.
use super::{GatedQueue, Trace};
use std::sync::OnceLock;

pub(in crate::viewer) fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("RAC_S08_STAGE_AS").as_deref() == Ok("1"))
}

impl Trace {
    #[cfg(feature = "scene-winner")]
    pub(in crate::viewer) fn stage_chunks(&mut self, queue: &GatedQueue) -> Option<(u64, u64)> {
        self.finish_bodies();
        let ranges = crate::devtune::f32("ray_stage", 0.) > 0.5;
        if self.tri.is_empty() || self.meter.is_some() || (!ranges && !enabled()) { return None; }
        let c = self.chunks.as_mut()?;
        let extensions = ranges && crate::devtune::f32("ray_expand", 0.) > 0.5;
        if c.uncommitted || c.errors != crate::viewer::gpu_errors::count()
            || c.spans.is_empty() || c.spans.len() > u64::BITS as usize
            || !extensions && c.spans.iter().enumerate().any(|(i,s)|
                c.blocks.get(i).is_none_or(|b| b.capacity < s.faces.len()))
            || ["r5_join_as", "r10_rebase", "r5_direct_as", "r5_overlap"].iter()
                .any(|&key| crate::devtune::f32(key, 0.) > 0.5)
        { return None; }
        let (old_v, old_i) = self.previous.preview()?;
        if ranges {
            let _span = crate::viewer::profile::span("as_stage_ranges");
            let prior = self.previous.known(&self.slots, &self.bodies);
            if crate::devtune::f32("ray_ranges", 0.) > 0.5 {
                let clean = if self.visible && self.bodies.prep && crate::devtune::f32("ray_known", 1.) > 0.5 {
                    self.bodies.clean_faces(self.previous.bodies().0)
                } else { Vec::new() };
                let masks = super::ranges::stage(c, prior.as_ref(), self.visible && self.bodies.streaming(), clean,
                    (&self.pos, &self.tri), (old_v, old_i), queue, (&self.vertex, &self.index));
                c.uncommitted = masks != (0, 0);
                return Some(masks);
            }
            let dst = queue.direct_batch();
            let positions = bytemuck::cast_slice(&self.pos);
            let indices = bytemuck::cast_slice(&self.tri);
            let split = self.visible && self.bodies.streaming();
            let mut masks = (0u64, 0u64);
            for (i, span) in c.spans.iter().enumerate() {
                // Chunks::block gives a new or enlarged BLAS an empty
                // span. Stage its inputs now, with exactly those comparisons.
                // Keep the old BLAS alive until the image is accepted.
                let empty = super::Span::default();
                let old = c.blocks.get(i).filter(|b| b.capacity >= span.faces.len())
                    .map_or(&empty, |b| &b.span);
                let (send, open, changed, indexed) = super::stream::differences(old, span, prior.as_ref(),
                    false, &self.pos, &self.tri, Some((old_v, old_i)));
                if changed {
                    let before = (split && old.points == span.points).then(|| bytemuck::cast_slice(old_v));
                    for r in send {
                        super::stream::write(&dst, &self.vertex, positions, before, &mut (0..0), false, r);
                    }
                    masks.0 |= 1 << i;
                }
                if indexed {
                    if !open.is_empty() {
                        let before = (split && old.faces == span.faces).then(|| bytemuck::cast_slice(old_i));
                        super::stream::write(&dst, &self.index, indices, before, &mut (0..0), false, open);
                    }
                    masks.1 |= 1 << i;
                }
            }
            // No encoder or acceleration structure has been touched. The
            // existing missed-image path retries every range on the next view.
            c.uncommitted = masks != (0, 0);
            return Some(masks);
        }
        let _span = crate::viewer::profile::span("s08_as_stage");
        // sync observes N-1's gate and drains all earlier writes in order.
        // Only Trace owns these two inputs. The intervening fur pass uses
        // separate buffers. This is staging, never a queue submission.
        let q = queue.sync();
        let mut masks = (0u64, 0u64);
        for (i, span) in c.spans.iter().enumerate() {
            let block = &c.blocks[i].span;
            let xyz = bytemuck::cast_slice::<_,u8>(&self.pos[span.points.clone()]);
            let faces = &self.tri[span.faces.clone()];
            if block.points != span.points ||
                old_v.get(span.points.clone()).map(bytemuck::cast_slice::<_,u8>) != Some(xyz) {
                q.write_buffer(&self.vertex, (span.points.start * 12) as u64, xyz);
                masks.0 |= 1 << i;
            }
            if block.faces != span.faces || old_i.get(span.faces.clone()) != Some(faces) {
                q.write_buffer(&self.index, (span.faces.start * 12) as u64, bytemuck::cast_slice(faces));
                masks.1 |= 1 << i;
            }
        }
        // Masks are local to frame_target. Abandoning an image discards
        // those masks; record_chunks must then refresh *every* input range.
        c.uncommitted = masks != (0, 0);
        Some(masks)
    }
}
