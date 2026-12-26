//! [PC] [b19 M] R&C3 Ratchet's fur textures: one row per armor body texture (`ROWS`), R&C1's colour rule (fur hue, pale tufts)
//! plus the cut rectangles read in each dumped texture. A body texture with no row gets no shells.
use rac_engine::furspec::{FurMask, FurRow};

/// One body-texture row: R&C1's / R&C2's colour rule, `cut` = the texel rectangles [x0, y0, x1, y1) that are no fur.
pub const fn row(hash: u64, cut: &'static [[u16; 4]]) -> FurRow {
	FurRow { hash, part: 0, mask: FurMask { hue: [20.0, 75.0], sat: 0.50, val: 0.06, pale: [45.0, 80.0, 0.20, 0.60], erode: 1, add: &[], cut, zones: &[] } }
}

// PAL suit 1 uses a different layout from the two later suits. Keep the
// buckles, collar, eyes and belt out of the yellow mask. The separate 128²
// plate draws and unrecognised replacement textures never receive shells.
const START: &[[u16; 4]] = &[
	[0, 0, 68, 61], [0, 55, 39, 78], [156, 104, 186, 136], [0, 160, 256, 256],
];
const SUIT: &[[u16; 4]] = &[
	[13, 0, 69, 56], [114, 0, 176, 128], [0, 130, 256, 256], [138, 88, 225, 130],
];

pub static ROWS: [FurRow; 3] = [
	row(0x65f3_de9d_fe2b_80c4, START), // default suit
	row(0x2ab5_1999_afc2_0822, SUIT),  // blue suit
	row(0x014b_894f_55ef_d98e, SUIT),  // brown suit
];

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn shell_masks_spare_gear() {
		let yellow = vec![[185, 140, 10, 255]; 256 * 256];
		for r in &ROWS {
			assert_eq!(ROWS.iter().filter(|other| other.hash == r.hash).count(), 1);
			let m = r.mask.texels(256, 256, &yellow);
			assert_ne!(m[256 * 26 + 88], 0);
			for (x, y) in [(34, 30), (163, 120), (42, 211), (208, 222)] {
				assert_eq!(m[256 * y + x], 0);
			}
		}
		for plate in [0x6901_a472_5e9b_9708, 0x50ae_f2ef_adc3_4179, 0xb033_5b89_65ba_5efb] {
			assert!(ROWS.iter().all(|r| r.hash != plate));
		}
	}
}
