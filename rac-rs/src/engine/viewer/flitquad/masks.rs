//! A bit for every light that might read each map. Only a whole quad
//! with no such light in any of its four cells can omit the shared read.
use super::{QUAD_CALL, once};
use crate::viewer::flit::{MAPN, SHAPE};

const _: () = assert!(MAPN == 4 && SHAPE == 64);

fn enabled() -> bool {
	crate::devtune::f32("flit_mask", 0.0) > 0.5
		&& std::env::var_os("RAC_WGSL_DIR").is_none()
		&& std::env::var_os("RAC_E28_TAP").is_none()
}

/// Decode the final uploaded values exactly as flit_light and flit_fire_vis
/// do. This includes origin fallback, quantized blend shares and classes.
/// flitlist::grid never sets a bit above the last actual light. The caller
/// reserves the last two rows only with fewer than 32 lights.
pub(in crate::viewer) fn pack(rows: &mut [[f32; 4]; SHAPE], count: usize, cls: f32, wq: f32) {
	if !super::on() || !enabled() || count >= SHAPE / 2 { return; }
	let mut required = [0u32; MAPN];
	let weights = wq as u32;
	let class = |m: usize| (cls as u32 >> (2 * m)) & 3;
	for k in 0..count {
		let raw = rows[2 * k + 1][3];
		if !raw.is_finite() || raw < 0.0 { return; }
		let code = (raw / 8.0).floor() as u32;
		let slot = code % 5;
		if slot == 0 { continue; }
		let j = (slot - 1) as usize;
		let bit = 1u32 << k;
		// The primary map is read even if its own mean weight is zero.
		required[j] |= bit;
		if weights != 0 {
			for (m, mask) in required.iter_mut().enumerate() {
				if ((weights >> (6 * m)) & 63) > 1 && class(m) == class(j) {
					*mask |= bit;
				}
			}
		} else {
			let second = (code / 5) % 5;
			if second > 0 && code / 25 > 0 { required[(second - 1) as usize] |= bit; }
		}
	}
	if required == [0; MAPN] { return; }
	// All halves and the sentinel are exactly representable. A real light's
	// radius + slot code is nonnegative, as is an unused zeroed row.
	rows[62] = required.map(|mask| (mask & 0xffff) as f32);
	rows[63] = required.map(|mask| (mask >> 16) as f32);
	rows[63][3] = -(rows[63][3] + 1.0);
}

/// Change the lookup alone. All swaps, ballots, four broadcasts, lane-ID
/// checks and the incomplete-quad fallback stay in the original function.
pub(super) fn source(quad: &str) -> Option<(String, String)> {
	if !enabled() { return None; }
	let quad = once(quad, "has_n: bool, m: u32) -> vec4<f32>",
		"has_n: bool, m: u32, flq_lo: vec4<f32>, flq_hi: vec4<f32>) -> vec4<f32>")?;
	let quad = once(&quad, "flit_shadow(q, ws, nu, hs)", "flq_read(q, ws, nu, hs, mq, flq_lo, flq_hi)")?;
	let call = once(QUAD_CALL, ", m);", ", m, u.flit[62u], u.flit[63u]);")?;
	Some((format!("{}\n{quad}", include_str!("masks.wgsl")), call))
}
