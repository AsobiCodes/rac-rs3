//! Cull only samples guaranteed to fail fs_actor_depth. Neither the
//! regular opaque list nor the two front passes are changed here.
use super::{Draw, Scene, live_kind};
use crate::viewer::gpuskin::PropInst;

// vs_props_pose assigns a single alpha code on either side of the tint
// interval. The fragment discards negatives and positive fractions > .0005
// measured from floor(a + .5). Stay inside the normal encoding, away from
// both rounding boundaries. Never classify an interpolated tint boundary.
fn rejected(a: f32) -> bool {
    (-2.5..=-1.5).contains(&a) ||
        ((0.0..8.0).contains(&a) && (0.0015..0.49).contains(&a.fract()))
}

fn constant_rejection(i: &PropInst, ids: &[u32], len: usize) -> bool {
    let end = i.k[0] >> 16;
    let alpha = |j| {
        if j >= i.k[1] && (end == 0 || j < end) { i.tint[3] } else { i.a[1] }
    };
    let Some(&first) = ids.first() else { return false };
    let code = alpha(first);
    // Most mixed slots start a group with an ordinary opaque vertex.
    // Avoid walking the rest of that group unless removal is possible.
    rejected(code) && ids.iter().all(|&j| (j as usize) < len && alpha(j) == code)
}

// Both the run and its class indices must describe the actual submitted
// draw. Replacements update class_faces and runs together. Masked clip
// triangles contain three zero indices and therefore cannot add coverage.
fn cuts(scene: &Scene, draws: &[Draw]) -> Vec<(u32, u32)> {
    let mut cut = Vec::new();
    if scene.props_inst.len() != scene.slot_runs.len() { return cut; }
    for (s, i) in scene.props_inst.iter().enumerate() {
        if !live_kind(i.k[0]) || (!rejected(i.a[1]) && (i.k[1] == u32::MAX || !rejected(i.tint[3]))) {
            continue;
        }
        let Some(range) = scene.props_ranges.get(s) else { continue };
        let Some(class) = scene.props_class.get(s).and_then(|id| scene.class_faces.get(id)) else { continue };
        let runs = &scene.slot_runs[s];
        if runs.len() != class.groups.len() { continue; }
        for (g, &(di, start, count)) in runs.iter().enumerate() {
            if count == 0 || count % 3 != 0 { continue; }
            let Some(end) = start.checked_add(count) else { continue };
            let at = draws.partition_point(|d| d.start <= start);
            let Some(d) = at.checked_sub(1).map(|p| &draws[p]) else { continue };
            if end > d.start.saturating_add(d.count) || (start - d.start) % 3 != 0 ||
                scene.tie_alpha.bound(d.texture).1 <= 250 { continue; }
            let Some(src) = scene.props.draws.get(di as usize) else { continue };
            let (key, ids) = &class.groups[g];
            if src.texture != d.texture || src.cull != d.cull || src.inst != d.inst ||
                start < src.start || end > src.start.saturating_add(src.count) ||
                ids.len() != count as usize ||
                scene.tex_slots.get(&(*key & crate::mobies::SLOT_MASK)) != Some(&d.texture) {
                continue;
            }
            if constant_rejection(i, ids, range.len()) {
                cut.push((start, end));
            }
        }
    }
    cut.sort_unstable();
    cut
}

impl Scene {
    pub(in crate::viewer::gpu) fn actor_depth_draws(&self, draws: &[Draw]) -> Option<Vec<Draw>> {
        if !draws.is_sorted_by_key(|d| d.start) { return None; }
        let cut = cuts(self, draws);
        let mut next = 0;
        let mut out = Vec::with_capacity(draws.len());
        let mut texture = 0u64;
        let mut vertex = 0u64;
        for d in draws {
            // The shader requires floor(sample.a*128 + .5) >= 128.
            // Bounds cover all mips, with 255 for unknown data. As in
            // blend_only, 250/255 leaves room for filtering and rounding.
            if self.tie_alpha.bound(d.texture).1 <= 250 {
                texture += d.count as u64;
                continue;
            }
            let mut first = d.start;
            let end = first.checked_add(d.count)?;
            while let Some(&(lo, hi)) = cut.get(next) {
                if lo >= end { break; }
                if lo < first || hi > end { return None; }
                if lo > first { out.push(Draw { start: first, count: lo - first, ..*d }); }
                vertex += (hi - lo) as u64;
                first = hi;
                next += 1;
            }
            if first < end { out.push(Draw { start: first, count: end - first, ..*d }); }
        }
        if crate::devtune::f32("winner_report", 0.) > 0.5 {
            report(draws, texture, vertex);
        }
        (texture + vertex != 0).then_some(out)
    }
}

fn report(draws: &[Draw], texture: u64, vertex: u64) {
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    static LAST: AtomicU64 = AtomicU64::new(0);
    let stamp = super::report_stamp();
    if stamp.saturating_sub(LAST.load(Relaxed)) < 1_000_000_000 { return; }
    LAST.store(stamp, Relaxed);
    let total: u64 = draws.iter().map(|d| d.count as u64 / 3).sum();
    eprintln!("actor depth: {total} triangles, skipped {} by texture, {} by vertex alpha", texture / 3, vertex / 3);
}
