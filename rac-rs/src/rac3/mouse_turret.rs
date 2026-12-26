//! [PC] The mouse in a turret (class 0x1ad5) turns the gun directly, as the first-person look (`mouse_fp.rs`). Retail [C: turret update
//! 0x3be858, level 26, save 0255]: the stick feeds two turn rates (private data +0xc0 / +0xc4) that grow while it is held, and the
//! rates turn the gun's yaw (object +0xf8) and pitch (private data +0xa0, held in -30 .. 30 degrees, + = up); the view has the
//! same two angles and its eye stays put [C: run RF_t1]. So a mouse through the stick starts late, is 3 to 20 times too slow, and up / down was the wrong way round [C: run RF_t1]. The angles are plain words
//! the update adds to, so the mouse adds to them before the field; the stick stays centred and both rates 0.
//! `RAC_TUNE turret_mouse=0` = through the stick as before.
use crate::late_look::{Field, Pivot};
use crate::mouse_turn::rd32;
use ee_oracle::mem::Mem;
use rac_engine::camera_turn::first_person::{pitch_after, pitch_room};

const RIDE: usize = 0x1a_65c0;
const TURRET: u32 = 0x1ad5;
const YAW: usize = 0xf8;
const PRIVATE: usize = 0x68;
const PITCH: usize = 0xa0;
/// [C] The stops the update holds the pitch in (30 degrees, 0x3f060a92).
const STOP: f32 = 0.523_598_8;

/// The gun the player holds: (address of its yaw, address of its pitch).
pub fn gun(ram: &[u8]) -> Option<(usize, usize)> {
	if rac_engine::devtune::f32("turret_mouse", 1.0) == 0.0 || !crate::camera_mode::mounted_aim(ram) {
		return None;
	}
	let fine = |p: &u32| (0x10_0000..0x200_0000).contains(p) && p & 15 == 0;
	let m = rd32(ram, RIDE).filter(fine)? as usize;
	if rd32(ram, m + 0xa8)? >> 16 != TURRET {
		return None;
	}
	let at = (m + YAW, rd32(ram, m + PRIVATE).filter(fine)? as usize + PITCH);
	let (y, p) = (rf(ram, at.0)?, rf(ram, at.1)?);
	(y.abs() < 7.0 && p.abs() <= STOP + 0.01).then_some(at)
}

fn rf(ram: &[u8], a: usize) -> Option<f32> {
	rd32(ram, a).map(f32::from_bits).filter(|v| v.is_finite())
}

/// Turns the gun by `yaw` (+ = right) and `pitch` (+ = the view down); what the late look needs.
pub fn turn(mem: &mut Mem, (ya, pa): (usize, usize), yaw: f32, pitch: f32) -> Option<Field> {
	let (y, p) = (rf(&mem.ram, ya)?, rf(&mem.ram, pa)?);
	if yaw != 0.0 {
		let pi = std::f32::consts::PI;
		mem.wr32(ya as u32, ((y - yaw + pi).rem_euclid(2.0 * pi) - pi).to_bits());
	}
	// Down is + in `pitch_after`, up is + in the gun.
	let down = if pitch != 0.0 { pitch_after(-p, pitch, (-STOP, STOP)) } else { -p };
	if down != -p {
		mem.wr32(pa as u32, (-down).to_bits());
	}
	Some(Field { yaw: -yaw, pitch: down + p, k: crate::mouse_look::per_count(), room: pitch_room(down, (-STOP, STOP)), pivot: Pivot::Eye })
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn mouse_right_and_down_turn_the_gun_right_and_down_inside_its_stops() {
		let mut mem = Mem::new();
		let (m, pv) = (0x1d5_4ec0u32, 0x1dc_3570u32);
		for (a, v) in [(0x1a_71a4, 0x31), (RIDE as u32, m), (m + 0xa8, TURRET << 16), (m + 0x68, pv), (m + 0xf8, 2.4f32.to_bits()), (pv + 0xa0, (-0.0952f32).to_bits())] {
			mem.wr32(a, v);
		}
		let g = gun(&mem.ram).unwrap();
		let f = turn(&mut mem, g, 0.2, 0.1).unwrap();
		assert!((rf(&mem.ram, g.0).unwrap() - 2.2).abs() < 1e-5 && (rf(&mem.ram, g.1).unwrap() + 0.1952).abs() < 1e-5);
		assert!((f.yaw + 0.2).abs() < 1e-6 && (f.pitch - 0.1).abs() < 1e-5);
		turn(&mut mem, g, 0.0, -9.0);
		assert_eq!(rf(&mem.ram, g.1), Some(STOP));
		mem.wr32(0x1a_71a4, 0);
		assert!(gun(&mem.ram).is_none());
	}
}
