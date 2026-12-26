//! [link25 R2] Host inputs of the PC Metal port (metal.wgsl): a per page slot metal code and the level's sky.
//! Both live in the frame uniform after the flash bins (`OFFSET`): 256 words of 4-bit codes (2048 slots), then 4 vec4.
//! Everything defaults to zero: no page takes the metal branch and the picture is unchanged.
use crate::Renderer;

pub(crate) const OFFSET: usize = crate::flashes::WORDS;
pub(crate) const CODES: usize = 256;
const SKY: usize = crate::frame_words::METAL_SKY.at();
pub(crate) const WORDS: usize = CODES + crate::frame_words::WORDS; // `mk` and `space`: who owns which word = frame_words.rs

impl Renderer {
    /// True once any slot has a metal code: record then runs the metal entry points (lightingMetal / actorLightMetal);
    /// otherwise the link24 entry points, whose compiled code does not contain the metal branch.
    pub(crate) fn metal_any(&self) -> bool {
        self.params[OFFSET..OFFSET + CODES].iter().any(|v| v.to_bits() != 0)
    }
    /// Metal kind of a static or actor page slot (< 2048): 0 none, 1 polished, 2 mirror, 3 brushed, 4 painted
    /// (= the engine's `pack::METAL_*` + 1, from METAL_TEXTURES by `metalfx::texture_hash` of the slot's original texture).
    /// `subdued` = the engine's SUBDUED_FLAG (metal_subdued_textures). Call before record; persists until changed.
    pub fn set_page_metal(&mut self, slot: u32, kind: u32, subdued: bool) -> bool {
        if slot >= 2048 || kind > 4 || slot as u64 * 32 >= self.pages.size() {
            return false;
        }
        let code = if kind == 0 { 0 } else { kind | if subdued { 8 } else { 0 } };
        let word = OFFSET + (slot as usize >> 3);
        let shift = (slot & 7) * 4;
        let old = self.params[word].to_bits();
        let new = (old & !(15u32 << shift)) | (code << shift);
        if new != old {
            self.params[word] = f32::from_bits(new);
            self.reset_history();
        }
        true
    }
    /// The level sky the metal reflects, linear RGB: zenith and horizon (the engine's captured metalenv cube: the retail sky
    /// shells), ground = engine `metal_ground()` squared; `reflect` = the player's Metal reflections slider / 100 (0..1).
    /// Invalid values leave the last valid sky unchanged.
    pub fn set_metal_sky(&mut self, zenith: [f32; 3], horizon: [f32; 3], ground: [f32; 3], reflect: f32) -> bool {
        let all = zenith.iter().chain(&horizon).chain(&ground);
        if !all.clone().all(|v| v.is_finite() && (0.0..=64.0).contains(v)) || !(0.0..=1.0).contains(&reflect) {
            return false;
        }
        let mut s = [0f32; 12];
        s[..3].copy_from_slice(&zenith);
        s[3] = 1.;
        s[4..7].copy_from_slice(&horizon);
        s[7] = reflect;
        s[8..11].copy_from_slice(&ground);
        if self.params[SKY..SKY + 12] != s {
            self.params[SKY..SKY + 12].copy_from_slice(&s);
            self.reset_history();
        }
        true
    }
}
