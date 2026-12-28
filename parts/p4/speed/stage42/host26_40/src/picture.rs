//! Materials for live actors with individual picture pages.
use super::{Renderer, actor_requires_host};

/// Numeric skin word 7 on picture pages. Split UV seams before packing.
/// Base UVs stay in words 8 and 9. Use the base page gain for pigment tint.
pub fn actor_picture_uv(uv: [f32; 2]) -> Option<f32> {
    if !uv.iter().all(|x| (0.0..=1.0).contains(x)) { return None; }
    let [u,v] = uv.map(|x| (x*4095.0).round() as u32);
    Some((1 + u + (v << 12)) as f32)
}

impl Renderer {
    /// Link36 subject lighting on a dedicated wardrobe page. No global lighting change.
    pub fn set_subject_page(&mut self, slot: u32, style: u32) -> bool {
        (1..=30).contains(&style) && self.set_page_flags(slot, 0x401080 | (style << 16))
    }

    /// Base descriptor info.w = -(first+1). The next three reserved descriptors
    /// start at first. They must be private to this material or identically animated.
    pub fn set_picture_page(&mut self, slot: u32, first: u32) -> bool {
        if first > 2045 || (first..=first+2).contains(&slot)
            || (first as u64 + 3)*32 > self.pages.size() { return false; }
        self.set_page_flags(slot, 0x301080)
    }
}

/// A terminal is eligible only when every required picture is resident and
/// ordered draws remain covered. The old conservative predicate is unchanged.
pub fn actor_requires_host_with_picture(source: u64, ready: bool) -> bool {
    actor_requires_host(source) && !(ready && source == 0xe38c_2629_5d0e_7905)
}

