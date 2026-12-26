//! SCES-52456, 0227. At 37b7b8 the shield uses the family progress byte,
//! even after the player changes weapons. At 37c110 the zero-based grade
//! selects 37d640 (0,1) or 37ceb8 (2..7). Keep both additive passes.
use super::{WfxPoint, hits};

pub(super) fn dye(version: u8) -> Option<[f32; 3]> {
	let (first, second): (u32, u32) = match version {
		1..=2 => (0x8fff0032, 0x8f20207f), // 37d814, 37dad8
		3..=8 => (0x4fff4020, 0x3fff2040), // 37d08c, 37d154
		_ => return None,
	};
	let (a, b) = (first.to_le_bytes(), second.to_le_bytes());
	let energy: [f32; 3] = std::array::from_fn(|i| f32::from(a[i]) + f32::from(b[i]));
	let peak = energy.into_iter().fold(0.0_f32, f32::max);
	Some(energy.map(|v| v / peak))
}

pub(super) fn sample(ram: &[u8], rec: u32, field: u64, p: &mut WfxPoint) -> Option<()> {
	let (_, version) = crate::arsenal::current(ram, 0x67)?;
	let [face, width, height] = super::mob::rows(ram, rec)?;
	if ![face, width, height].into_iter().all(super::tracks::valid) {
		return None;
	}
	let len = |v: [f32; 3]| v.iter().map(|x| x * x).sum::<f32>().sqrt();
	let (d, r, h) = (face[0].hypot(face[1]), len(width), len(height));
	if d < 0.01 || !(0.001..=6.).contains(&r) || !(0.001..=4.).contains(&h) {
		return None;
	}
	p.normal = Some([face[0] * r / d, face[1] * r / d, h]);
	p.rgb = Some(dye(version)?);
	// The field's optional endpoint is reserved for a verified PAL
	// interception on this very allocation and field. No proximity guess.
	if hits::log() {
		eprintln!(
			"[wfx field] {field} 186d id {} rec {rec:08x} V{version} centre {:.4?} width {:.4?} height {:.4?} half {r:.4} {h:.4} intercept {:.4?}",
			p.id, p.pos, width, height, p.to
		);
	}
	Some(())
}

#[cfg(test)]
mod tests {
	#[test]
	fn retail_draw_groups() {
		use super::dye;
		for v in 1..=8 {
			let expected = if v <= 2 { [177. / 287., 32. / 287., 1.] } else { [96. / 510., 96. / 510., 1.] };
			assert_eq!(dye(v), Some(expected));
		}
		assert!(dye(0).is_none() && dye(9).is_none());
	}
}
