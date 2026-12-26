//! Observed arc allocations, never a search for potential victims.
//! The overlay moves. Decode its two address loads relative to the live
//! update function, and fail closed on an unfamiliar instruction sequence.
use super::{WfxPoint, mob, point, tracks::valid, u32_at};

pub(super) const CHAIN: u8 = 136;
fn pool(ram: &[u8], rec: u32, storm: bool) -> Option<(u32, u32)> {
	let update = u32_at(ram, rec + 0x64)? & 0x01ff_ffff;
	let call = u32_at(ram, update + if storm { 0x1f8 } else { 0x4a0 })?;
	if call >> 26 != 3 {
		return None;
	}
	let init = (call << 2) & 0x01ff_ffff;
	let hi = u32_at(ram, init + 4)?;
	let lo = u32_at(ram, init + if storm { 12 } else { 8 })?;
	let addr = (hi << 16).wrapping_add_signed(lo as i16 as i32);
	let (ptr, n) = match (storm, hi >> 16, lo >> 16) {
		(false, 0x3c08, 0x8d08) => (u32_at(ram, addr)? & 0x01ff_ffff, 12),
		(true, 0x3c02, 0x2448) => (addr, 30),
		_ => return None,
	};
	(ptr >= 0x100000 && ptr <= 0x0200_0000 - n * 0xa0 && ptr % 16 == 0).then_some((ptr, n))
}
fn arcs(ram: &[u8], rec: u32, storm: bool, p: &WfxPoint, out: &mut Vec<WfxPoint>) {
	let Some((pool, n)) = pool(ram, rec, storm) else { return };
	let mut ids = [0u32; 30];
	let mut used = 0;
	for i in 0..n {
		let row = pool + i * 0xa0;
		if u32_at(ram, row + 0x8c) != Some(rec) || !matches!(u32_at(ram, row + 0x88), Some(1..=17)) {
			continue;
		}
		let Some(target) = u32_at(ram, row + 0x90) else { continue };
		if target < 0x100000
			|| target >= 0x01ff_ff00
			|| (target ^ rec) & 255 != 0
			|| ids.contains(&target)
			|| ram[(target + mob::SLOT) as usize] >= 0xfd
		{
			continue;
		}
		let Some(q) = mob::position(ram, target).filter(|v| valid(*v)) else {
			continue;
		};
		let d = (0..3).map(|k| (p.pos[k] - q[k]).powi(2)).sum::<f32>();
		// Allow a moving owner or victim to finish a previously accepted arc.
		if !(0.0004..=1024.).contains(&d) {
			continue;
		}
		let mut link = point(CHAIN, rec.rotate_left(13) ^ target, q);
		link.to = Some(p.pos);
		out.push(link);
		ids[used] = target;
		used += 1;
		if used == ids.len() {
			break;
		}
	}
}

pub(super) fn publish(ram: &[u8], key: (u32, u32, u16), mut p: WfxPoint, out: &mut Vec<WfxPoint>) {
	let (rec, vars, class) = key;
	if matches!(class, 0x1862 | 0x1883) {
		super::scatter::publish(ram, vars, class, p, out);
		return;
	}
	if matches!(class, 0x1872 | 0x1893) {
		p.tag = super::EJECT;
	}
	if class == 0x1195 {
		// 1195 is shared by multiple weapons. Only a hand-owned Hydra is
		// admitted in Tracks. Its moby is the source, not the victim.
		let Some(end) = super::scatter::vec3(ram, vars + 0x30) else {
			return;
		};
		let d2 = (0..3).map(|k| (end[k] - p.pos[k]).powi(2)).sum::<f32>();
		if (0.0004..=96. * 96.).contains(&d2) && end != [0.; 3] {
			p.to = Some(p.pos);
			p.pos = end;
			out.push(p);
		}
		return;
	}
	if class == 0x186b && super::rift::enabled() { return super::rift::publish(ram, vars, p, out); } // g41
	if class == 0x186b {
		let scale = u32_at(ram, vars + 0x68)
			.map(f32::from_bits)
			.filter(|x| x.is_finite() && *x > 0.)
			.unwrap_or(1.);
		p.normal = Some([scale.min(1.), 0., 0.]);
	}
	if class == 0xece {
		p.normal = Some([0., 0., 0.]);
	}
	if !matches!(class, 0xa9b | 0x9a9) {
		out.push(p);
		return;
	}
	let storm = class == 0x9a9;
	let state = ram[(rec + mob::SLOT) as usize];
	let r = if storm {
		u32_at(ram, vars + 0x4c)
			.map(f32::from_bits)
			.filter(|x| x.is_finite())
			.unwrap_or(0.01)
			.clamp(0.01, 0.6)
	} else {
		super::COIL_RADIUS
	};
	// For this point kind the x component carries the actual query radius.
	p.normal = Some([r, 0., 0.]);
	arcs(ram, rec, storm, &p, out);
	if !storm && state == 2 {
		// The ball latches for twelve fields before the arc selection. Do
		// not fire a second impact when that allocation is finally freed.
		p.tag = if p.tag == super::STORM_FLIGHT {
			super::STORM_HIT
		} else {
			p.tag - 32 + super::hits::TAG
		};
		if !matches!(p.tag, super::STORM_HIT) {
			// State 2 may repeat with identical positions. The actor keeps its
			// incoming velocity at vars+0 even when the previous field is gone.
			let v = super::scatter::vec3(ram, vars).unwrap_or([0.; 3]);
			let len = v[0].hypot(v[1]);
			let [x, y] = if len.is_finite() && len > 0.001 { [-v[0]/len, -v[1]/len] } else { [1., 0.] };
			p.normal = Some([r, x, y]);
		} else {
			p.rgb = None;
		}
		p.to = None;
		out.push(p);
	} else if state < 2 || storm && state == 2 {
		if storm {
			if let Some(from) = p.to {
				let along = (0..3)
					.map(|k| (p.pos[k] - from[k]) * u32_at(ram, vars + k as u32 * 4).map(f32::from_bits).unwrap_or(0.))
					.sum::<f32>();
				if along < -0.001 {
					out.push(WfxPoint {
						tag: super::STORM_HIT,
						to: None,
						rgb: None,
						..p
					});
				}
			}
		}
		out.push(p);
	}
}
