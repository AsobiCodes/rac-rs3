//! [PC] How far the eye sees through the level's own air (the host's Draw distance row). The atmosphere rows of the light table hold the
//! air's density (1032.w), the distances its far veil runs between (1033.xy) and the lamps' share in it (1035.z). Every pass that
//! paints air (aerial, scenery, sea, the painted picture's correction in post.wgsl) reads these rows, so they are changed there, once.
use crate::Renderer;
use wgpu::{Buffer, Queue};

const DENSITY: usize = 1032 * 4 + 3;
const FAR_END: usize = 1033 * 4 + 1;
const LAMPS: usize = 1035 * 4 + 2;
/// Longest path the lamp scattering is summed over (light.wgsl `aerial`).
const PATH: f32 = 96.;

/// The level's own numbers, and the share of the air that is painted now.
pub(crate) struct Reach { own: [f32; 3], fixed: bool, share: f32 }

impl Reach {
    pub(crate) fn read(lights: &[u8]) -> Self {
        let at = |i: usize| lights.get(i * 4..i * 4 + 4).map_or(0., |b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        Self { own: [at(DENSITY), at(FAR_END), at(LAMPS)], fixed: at(1026 * 4 + 3) < 0., share: 1. }
    }
    /// Density, end of the far veil and lamp share when `share` of the air stays. The light round lamps keeps its strength.
    fn rows(&self, share: f32) -> [f32; 3] {
        let [density, end, lamps] = self.own;
        if share >= 1. { return self.own; }
        let mist = |w: f32| 1. - (-w * PATH).exp();
        let keep = if self.fixed || density <= 0. { 1. } else { mist(density) / mist(density * share).max(1e-6) };
        [density * share, end.max(37.) / (share * share), lamps * keep]
    }
}

fn put(q: &Queue, b: &Buffer, i: usize, v: f32) { q.write_buffer(b, i as u64 * 4, &v.to_le_bytes()); }

impl Renderer {
    /// `share` = how much of the level's air stays (1 = the level as it is).
    pub fn set_air_share(&mut self, q: &Queue, share: f32) {
        let share = share.clamp(0.05, 1.);
        if share == self.reach.share { return; }
        for (i, v) in [DENSITY, FAR_END, LAMPS].into_iter().zip(self.reach.rows(share)) { put(q, &self.diag_lamps, i, v); }
        self.reach.share = share;
        self.reset_history();
    }
}
