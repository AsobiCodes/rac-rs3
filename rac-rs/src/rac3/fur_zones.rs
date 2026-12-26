//! Where Ratchet's fur grows longer (`Looks::fur`, RAC_TUNE fur_len): places in the rest pose of his suits (metres, x ahead, z up).
use rac_engine::looks::{Fur, FurParts};

/// Materials of a suit's body: the hair itself; eyes, mouth, teeth and nose, round which it stays short; skin, which it may touch.
pub const PARTS: FurParts = FurParts { hair: 16, free: &[5, 13, 15, 17], skin: &[4, 16, 18] };

pub fn zone([x, y, z]: [f32; 3]) -> Fur {
	let a = y.abs();
	if z < 0.6 {
		// The tail; its tip is a thick brush.
		let tip = x < -0.44;
		let grow = 0.008 + 0.020 * ((-x - 0.42) / 0.08).clamp(0., 1.);
		return Fur { grow, comb: 0.68, lay: 0.8, settle: true, blades: if tip { 9 } else { 5 }, spread: if tip { 0.011 } else { 0.003 } };
	}
	let mut grow = 0.004;
	if z > 0.9 && z < 1.13 && x > -0.10 { grow += 0.016 * ((a - 0.07) / 0.05).clamp(0., 1.) } // cheeks, fuller to the outside
	if z > 1.08 && (a > 0.235 || (x < -0.13 && a > 0.2)) { grow = 0.024 } // ears
	if x > -0.02 && z > 1.10 && a < 0.15 { grow = 0.001 } // brows, forehead
	Fur { grow, comb: 0.35, lay: 0.2, settle: false, blades: if grow > 0.006 { 3 } else { 2 }, spread: 0.003 }
}
