//! [R3] b75 TD: the PS2's tie triangle drop, as an engine rule a pack switches on (default off: R&C1 / R&C2 unchanged).
//!
//! [C] R&C3's tie VU1 program has no CLIP and no guard
//! band: it projects every vertex with `DIV Q, vf00w, vfNw` / `MULq` / `FTOI4` and never tests the result. Its only per-triangle
//! reject is the backface pass L_1de8..L_1fe0: per range of the list at VU 30 / 31 it takes the screen winding of each strip
//! triangle (`ITOF4` of the full 32-bit FTOI4 x / y words, cross product z by OPMULA / OPMSUB, MAC flags `FMAND vi03, 0x22` = z
//! sign / zero against the strip parity) and sets ADC (`SQ.w` +0x8000) on the third vertex of a back-facing one.
//! A vertex behind the eye has w < 0, so Q < 0 mirrors its x / y through the screen centre: a triangle with one (or three)
//! vertices behind flips its winding and the backface pass drops the WHOLE triangle
//! [I] a triangle
//! with two vertices behind keeps its winding and the PS2 draws it mirrored (garbage, usually off screen); the rule drops it too.
//!
//! The rule: a tie vertex at clip w <= 0 (`MODE_BEHIND`) marks its colour alpha far below -2 in `vs` (viewer.rs `tie_dropped`),
//! so the existing hidden-tie discard (`i.c.a < -2.0005`) of `fs_tie`, `fs_tie_lt64`, the tie / world depth pre-passes drops
//! every triangle that has such a vertex (the interpolated alpha is below -2.0005 wherever the vertex weighs more than ~1e-9).
//! `MODE_GUARD` (test only) also drops a vertex whose PS2 screen position leaves the GS's 4096-pixel space (|ndc y| > 2048 / 224,
//! |ndc x| > 2048 / 256 after the aspect factor): there the PS2 draws a wrapped (garbage) triangle, not nothing.
//! The value reaches the shader in `u.detail.w` (no shader reads that lane otherwise): 0 off, 1 behind, 2 + k behind + guard with
//! k = window aspect / (4 / 3) (the native ndc x times k = the PS2 ndc x, [I] same vertical field of view).

use std::sync::atomic::{AtomicU8, Ordering};

pub const MODE_OFF: u8 = 0;
pub const MODE_BEHIND: u8 = 1;
pub const MODE_GUARD: u8 = 2;

static MODE: AtomicU8 = AtomicU8::new(MODE_OFF);

/// Set by the pack (R&C3: `rac3\tie_drop.rs`). Unknown values are off.
pub fn set(mode: u8) {
	MODE.store(if mode <= MODE_GUARD { mode } else { MODE_OFF }, Ordering::Relaxed);
}

pub fn mode() -> u8 {
	MODE.load(Ordering::Relaxed)
}

/// The `u.detail.w` lane for a `w` x `h` picture.
pub fn lane(w: u32, h: u32) -> f32 {
	lane_of(mode(), w, h)
}

fn lane_of(mode: u8, w: u32, h: u32) -> f32 {
	match mode {
		MODE_BEHIND => 1.0,
		MODE_GUARD => 2.0 + (w.max(1) as f32 / h.max(1) as f32) / (4.0 / 3.0),
		_ => 0.0,
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn off_is_zero_and_modes_encode() {
		assert_eq!(lane_of(MODE_OFF, 1920, 1080), 0.0);
		assert_eq!(lane_of(MODE_BEHIND, 1920, 1080), 1.0);
		assert!((lane_of(MODE_GUARD, 1600, 1200) - 3.0).abs() < 1e-6);
		assert_eq!(lane_of(9, 1920, 1080), 0.0);
	}

	#[test]
	fn the_shader_reads_the_lane_in_vs() {
		let s = crate::viewer::SHADER;
		assert!(s.contains("fn tie_dropped(") && s.contains("tie_dropped(o.pos)"), "vs lost the tie drop (viewer.rs)");
		assert!(s.contains("if (i.c.a < -2.0005) { discard; }"), "the tie discard the rule relies on moved");
	}
}
