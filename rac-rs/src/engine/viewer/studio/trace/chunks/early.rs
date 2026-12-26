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
    pub(in crate::viewer) fn stage_chunks(&mut self, queue: &GatedQueue) -> Option<(u32, u32)> {
        if self.tri.is_empty() || self.meter.is_some() || !enabled() { return None; }
        let c = self.chunks.as_mut()?;
        if c.uncommitted || c.errors != crate::viewer::gpu_errors::count()
            || c.spans.is_empty() || c.spans.len() > u32::BITS as usize
            || c.spans.iter().enumerate().any(|(i,s)|
                c.blocks.get(i).is_none_or(|b| b.capacity < s.faces.len()))
            || ["r5_join_as", "r10_rebase", "r5_direct_as", "r5_overlap"].iter()
                .any(|&key| crate::devtune::f32(key, 0.) > 0.5)
        { return None; }
        let (old_v, old_i) = self.previous.preview()?;
        let _span = crate::viewer::profile::span("s08_as_stage");
        // sync observes N-1's gate and drains all earlier writes in order.
        // Only Trace owns these two inputs. The intervening fur pass uses
        // separate buffers. This is staging, never a queue submission.
        let q = queue.sync();
        let mut masks = (0u32, 0u32);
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
