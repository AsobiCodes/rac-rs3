//! [PC] Quick Select by mouse direction (R&C2's `pc_input.rs` Quick Select, R&C1's wheel mouse). Facts: `our notes`.
//!
//! [C: `tools\give\our notes` feeds, runs k2_qs1 / k2_qs2 / k2_qs3 on exe15, state l1_2640_w] Holding Triangle (0x10) puts the
//! 8-cell ring up; the LEFT STICK picks the cell (cell 0 up, clockwise: 0 `80,00`, 1 `ff,00`, 2 `ff,80` .. 7 `00,00`) and
//! releasing Triangle equips it, also when the stick came back to the centre two fields before (feed `20-70:10;35-68:10:..`).
//! The ring's hover is no RAM word that holds (qs2 = cell 2 and qs3 = cell 7 leave the same memory), and no boot word marks
//! the ring as open [C: byte diffs of 0x100000..0x1d5680 over 3 open and 7 closed runs: only the pad buffer 0x1cd0c0 and
//! sound records differ]. So the ring counts as open while Triangle is held, the game is not frozen behind a menu and the
//! follow camera is active [I: Triangle opens nothing else in play].
//!
//! While open the mouse moves a pointer from the ring's centre and its direction becomes a full left-stick push through the
//! pointed cell (the pad's own deflected left stick wins). The mouse turns no camera meanwhile. Nothing is written to the game:
//! the result is the pad only, so a run without mouse input is unchanged.

#[cfg(test)]
use crate::camera_mode::FLAGS as MODE;
/// The Triangle bit of the pad word.
pub const TRIANGLE: u16 = 0x10;
/// Pointer counts from the ring's centre: the reach and the dead middle.
const REACH: f32 = 120.0;
const DEAD: f32 = 30.0;
/// Fields after the ring opened that ignore the mouse (the jiggle of pressing the key).
const ARM: u32 = 3;
/// A pad axis within this of the centre leaves the left stick to the mouse.
const PAD_FREE: i32 = 0x10;

/// Is the Quick Select ring up this field (module doc)?
pub fn open(ram: &[u8], buttons: u16, frozen: bool) -> bool {
	buttons & TRIANGLE != 0 && !frozen && crate::camera_mode::walk(ram)
}

/// [b18 F3, RV16 C m3] The ring only counts as open when its Triangle press was SEEN in play: a rising edge (`was_down` = Triangle
/// in the last call) with the game not frozen and the follow camera. A Triangle held into a comic, a vehicle section or out of a
/// menu never opens it (the mouse would walk the hero). Once latched (`prev`) it stays open while Triangle is held and the camera
/// mode word is 1, also when the picture freezes (if R&C3's "Quick Select pause" freezes it, `open` alone was never true).
pub fn latch(prev: bool, was_down: bool, ram: &[u8], buttons: u16, frozen: bool) -> bool {
	let mode_ok = crate::camera_mode::walk(ram);
	if buttons & TRIANGLE == 0 || !mode_ok {
		return false;
	}
	prev || (!was_down && !frozen)
}

/// The full-length left-stick push (lx, ly) through cell `c` (0 up, clockwise).
pub fn cell_stick(c: u8) -> (u8, u8) {
	[(0x80, 0x00), (0xff, 0x00), (0xff, 0x80), (0xff, 0xff), (0x80, 0xff), (0x00, 0xff), (0x00, 0x80), (0x00, 0x00)][(c & 7) as usize]
}

/// The cell the pointer (x right, y down) points at, keeping `prev` within 30 degrees of its centre (no flicker on a boundary).
pub fn cell_of(x: f32, y: f32, prev: Option<u8>) -> u8 {
	let deg = x.atan2(-y).to_degrees().rem_euclid(360.0);
	if let Some(p) = prev {
		let d = (deg - p as f32 * 45.0 + 540.0).rem_euclid(360.0) - 180.0;
		if d.abs() <= 30.0 {
			return p;
		}
	}
	((deg + 22.5) / 45.0) as u8 & 7
}

/// The game thread's side: the pointer while the ring is up.
#[derive(Default)]
pub struct Qs {
	/// Fields the ring has been up (0 = closed).
	up: u32,
	ptr: (f32, f32),
	cell: Option<u8>,
}

impl Qs {
	/// One field: `on` = the ring is up (`open`); `pad` = `[rx, ry, lx, ly]`; `dx`, `dy` = the field's mouse counts (x right,
	/// y down). Some(sticks) when the ring takes the mouse this field (the left stick through the pointed cell), None when closed.
	pub fn field(&mut self, on: bool, pad: [u8; 4], dx: f32, dy: f32) -> Option<[u8; 4]> {
		if !on {
			*self = Qs::default();
			return None;
		}
		self.up += 1;
		if self.up <= ARM {
			return Some(pad);
		}
		let (x, y) = (self.ptr.0 + dx, self.ptr.1 + dy);
		let len = x.hypot(y);
		self.ptr = if len > REACH { (x * REACH / len, y * REACH / len) } else { (x, y) };
		if len > DEAD {
			let c = cell_of(self.ptr.0, self.ptr.1, self.cell);
			if self.cell != Some(c) && std::env::var_os("RAC3_MOUSE_FEED").is_some() {
				eprintln!("rac3: mouse: quick select cell {c}");
			}
			self.cell = Some(c);
		}
		let free = |a: usize| (pad[a] as i32 - 0x80).abs() <= PAD_FREE;
		let mut out = pad;
		if let (Some(c), true) = (self.cell, free(2) && free(3)) {
			(out[2], out[3]) = cell_stick(c);
		}
		Some(out)
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn ram(mode: u32) -> Vec<u8> {
		let mut r = vec![0u8; MODE + 4];
		r[MODE..].copy_from_slice(&mode.to_le_bytes());
		r
	}

	#[test]
	fn the_ring_is_triangle_held_in_play_only() {
		assert!(open(&ram(1), 0x10, false));
		assert!(!open(&ram(1), 0x10, true));
		assert!(!open(&ram(1), 0x40, false));
		assert!(!open(&ram(0xb), 0x10, false));
	}

	#[test]
	fn the_cells_are_the_feeds_of_the_notes() {
		assert_eq!(cell_stick(0), (0x80, 0x00));
		assert_eq!(cell_stick(2), (0xff, 0x80));
		assert_eq!(cell_stick(7), (0x00, 0x00));
		assert_eq!(cell_of(0.0, -50.0, None), 0);
		assert_eq!(cell_of(50.0, 0.0, None), 2);
		assert_eq!(cell_of(0.0, 50.0, None), 4);
		assert_eq!(cell_of(-50.0, -50.0, None), 7);
		// Near a boundary the old cell holds.
		assert_eq!(cell_of(50.0, -25.0, None), 1);
		assert_eq!(cell_of(50.0, -25.0, Some(2)), 2);
	}

	#[test]
	fn the_pointer_picks_after_the_arm_fields_and_the_pad_wins() {
		let mut q = Qs::default();
		let c = [0x80; 4];
		for _ in 0..ARM {
			assert_eq!(q.field(true, c, 80.0, 0.0), Some(c));
		}
		// Inside the dead middle: no cell yet.
		assert_eq!(q.field(true, c, 20.0, 0.0), Some(c));
		assert_eq!(q.field(true, c, 20.0, 0.0), Some([0x80, 0x80, 0xff, 0x80]));
		// A deflected pad left stick wins.
		assert_eq!(q.field(true, [0x80, 0x80, 0x00, 0x80], 0.0, 0.0), Some([0x80, 0x80, 0x00, 0x80]));
		// Pointer swung round to the top left (cell 7); a closed ring forgets it.
		assert_eq!(q.field(true, c, -400.0, -400.0), Some([0x80, 0x80, 0x00, 0x00]));
		assert_eq!(q.field(false, c, 5.0, 5.0), None);
		assert_eq!(q.cell, None);
	}
}
