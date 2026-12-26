//! Fast submission of native cast faces into the existing forward rounds.
//! Use original vs_props inputs and the existing host pipelines. No second
//! pigment, lighting model, additive picture sample or replacement depth.
use std::ops::Range;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Round { Opaque, BlendZ, BlendNoZ }
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Surface { Lit, BakedTail }
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Coverage(u8);

impl Coverage {
    pub const UNKNOWN: Self = Self(7);
    /// Min/max over ALL accessible texels and mip levels of the bound native
    /// texture, in doubled upload units. Include all intermediate alpha values
    /// because even a binary mask can produce either partial round when filtered.
    pub fn from_bounds(min: u8, max: u8) -> Self {
        if min > max { return Self::UNKNOWN; }
        let lo = (min as u32 * 128 + 127) / 255;
        let hi = (max as u32 * 128 + 127) / 255;
        Self((hi >= 128) as u8 | (((lo < 128 && hi >= 96) as u8) << 1)
            | (((lo < 96 && hi > 0) as u8) << 2))
    }
    pub fn contains(self, round: Round) -> bool {
        self.0 & (1 << round as u8) != 0
    }
}

#[derive(Clone, Debug)]
pub struct NativeRun {
    pub indices: Range<u32>,
    pub binding: u32,
    pub instance: u32,
    pub surface: Surface,
    pub coverage: Coverage,
}

/// One list per original scheduling group. A group must never cross a host
/// ordering boundary (e.g. volume, late walk, or a separately drawn prop).
#[derive(Default)]
pub struct PropPlan { runs: Vec<NativeRun> }
impl PropPlan {
    pub fn clear(&mut self) { self.runs.clear(); }
    pub fn runs(&self) -> &[NativeRun] { &self.runs }

    /// The caller supplies the original, three-index span and the
    /// three *source* indices used by vs_props_pose, not generated vertex IDs.
    /// Supports the non-additive, alpha-128 live records only. On false, reject
    /// the complete plan and preserve the original submission.
    pub fn push_face(&mut self, inst: &[u8;144], src: [u32;3], first: u32,
                     binding: u32, instance: u32, coverage: Coverage) -> bool {
        let word = |i: usize| u32::from_le_bytes(inst[4*i..4*i+4].try_into().unwrap());
        let kind = word(32);
        if !matches!(kind & 0x1ff, 1 | 2) || f32::from_bits(word(29)) != 0.
            || instance == u32::MAX || first > u32::MAX-3 { return false; }
        let end = kind >> 16;
        let tail = src.map(|j| j >= word(33) && (end == 0 || j < end));
        if tail[0] != tail[1] || tail[1] != tail[2] { return false; }
        let surface = if tail[0] {
            if f32::from_bits(word(23)) != -2. || !(f32::from_bits(word(19)) > -0.5) { return false; }
            Surface::BakedTail
        } else { Surface::Lit };
        if let Some(last) = self.runs.last_mut() {
            if last.indices.end == first && last.binding == binding && last.instance == instance
                && last.surface == surface && last.coverage == coverage {
                last.indices.end += 3;
                return true;
            }
        }
        self.runs.push(NativeRun {indices:first..first+3,binding,instance,surface,coverage});
        true
    }

    /// Call in the host's opaque, fs_moby_a and fs_moby_b rounds respectively.
    /// The callback selects the original sampler, texture, pipeline and cull
    /// state for this run. Preserve the instance word, including TEX1 flags.
    pub fn draw(&self, round: Round, pass: &mut wgpu::RenderPass<'_>,
                mut bind: impl FnMut(&mut wgpu::RenderPass<'_>, &NativeRun)) {
        for run in &self.runs {
            if !run.coverage.contains(round) { continue; }
            bind(pass, run);
            pass.draw_indexed(run.indices.clone(), 0, run.instance..run.instance+1);
        }
    }
}