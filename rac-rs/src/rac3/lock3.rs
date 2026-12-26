//! PAL adapter for the follow camera's strafe assist. Never pass an object
//! pointer into the held-item loop. The original code owns hit detection.
use crate::addrs::u32_at;
use crate::modcam_pose::{Pose, Probe, V3};
use rac_engine::reticle;

fn address(ram: &[u8], at: u32) -> Option<u32> {
	let addr = u32_at(ram, at)? & 0x01ff_ffff;
	(addr >= 0x10_0000 && addr & 3 == 0).then_some(addr)
}

fn number(ram: &[u8], a: u32) -> Option<f32> {
	let v = f32::from_bits(u32_at(ram, a)?);
	v.is_finite().then_some(v)
}

// Live, visible, targetable, enemy class and a live health block. PAL
// Veldin 18a2 and Obani 1a1f. Neutral mission objects may set bit 5 too.
fn enemy(ram: &[u8], m: u32) -> Option<V3> {
	if *ram.get((m+0x20) as usize)? >= 0xfd || *ram.get((m+0x31) as usize)? == 0
		|| u32_at(ram, m+0x34)? & 0x20 == 0 { return None; }
	let class = address(ram, m+0x24)?;
	if u32_at(ram, class+0x44)? >> 16 != 5 { return None; }
	let hp = address(ram, address(ram, m+0x68)?)?;
	if number(ram, hp)? <= 0.0 { return None; }
	let lift = number(ram, hp+0x10)?;
	if lift.abs() > 25.0 { return None; }
	Some([number(ram, m+0x10)?, number(ram, m+0x14)?, number(ram, m+0x18)? + lift])
}

pub fn select(ram: &[u8], view: Pose, gun: V3, walls: &mut dyn Probe) -> Option<V3> {
	let o = crate::options::get();
	let pct = reticle::strength(o.lockon_mode(), crate::kbm_prompts::keyboard_in_use(), o.lockon_strength_pct())?;
	let (_, table) = crate::omni_dyn::table(ram)?;
	let targets = table.records().skip(1).filter_map(|m| enemy(ram, m));
	reticle::select(view, gun, pct, targets, walls)
}

// Resolve the same eligible record as select(), without changing aim or the firing ray.
pub(super) fn key_for(ram: &[u8], point: V3) -> Option<u32> {
	let (_, table) = crate::omni_dyn::table(ram)?;
	let mut hits = table.records().skip(1).filter(|&m| enemy(ram, m) == Some(point));
	let key = hits.next()?;
	hits.next().is_none().then_some(key)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn only_live_visible_enemies_are_eligible() {
		let mut r = vec![0u8; 0x11_0000];
		let put = |r: &mut [u8], a: usize, v: u32| r[a..a+4].copy_from_slice(&v.to_le_bytes());
		put(&mut r, 0x24, 0x10_0000);
		put(&mut r, 0x10_0044, 5 << 16);
		put(&mut r, 0x34, 0x20);
		put(&mut r, 0x68, 0x10_1000);
		put(&mut r, 0x10_1000, 0x10_1030);
		put(&mut r, 0x10_1030, 2f32.to_bits());
		put(&mut r, 0x10_1040, 1.5f32.to_bits());
		assert!(enemy(&r, 0).is_none());
		r[0x31] = 1;
		assert_eq!(enemy(&r, 0), Some([0.,0.,1.5]));
		for a in [0x24, 0x34, 0x68, 0x10_0044, 0x10_1000, 0x10_1030] {
			let old = u32_at(&r, a).unwrap();
			put(&mut r, a as usize, 0);
			assert!(enemy(&r, 0).is_none());
			put(&mut r, a as usize, old);
		}
		put(&mut r, 0x10_1040, f32::NAN.to_bits());
		assert!(enemy(&r, 0).is_none() && enemy(&r[..120], 0).is_none());
	}
}
