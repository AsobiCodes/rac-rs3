//! [PC] [062] The weapon wheel for a fast hand: the slot the pointer showed last before the release is the weapon that comes, however short
//! the press was. `RAC_TUNE wheel_fast` (0 = mouse_qs.rs alone, as before).
//!
//! Retail [C, disassembly of maps 1 and 8; level addresses of map 8]:
//! - Triangle down sets the tap timer 0x1a7460 to 17 fields; let go while it runs = the TAP: the weapon before comes (0x4e31a0, 0x4e3300),
//!   also when the ring was already up. So every pick within 0.34 s became the weapon before.
//! - The ring comes about 8 fields after the press (stage word 0x1d6a40 = 3, then game state 7, its step 1). A release before that opens nothing.
//! - It takes a slot only after it saw the stick centred once, else after 25 fields (update 0x400bc0: record +0x7b = 1 "takes", +0x74 the slot
//!   or -1). A stick already pushed, by the mouse, by a pad or by running, therefore picked nothing for half a second.
//! - An empty slot jumps to its neighbour.
//!
//! So: the pointer counts from the press on and is remembered; at the release the item of that slot goes to pick_item.rs, which gives it to the
//! game and sees to it that Ratchet gets it. The ring only shows. The tap timer is cleared at the release of a pick, a ring that is up gets the
//! same slot. No pointer, no slot: the pad goes through untouched and a tap is the game's own.
use crate::mouse_qs::{cell_of, cell_stick};
use crate::pause_root::rd;
use std::sync::atomic::{AtomicBool, Ordering};

const STAGE: u32 = 0x1d_6a40;
/// The option "Quick Select pauses the game".
const PAUSES: usize = 0x14_3a06;
const TAP: usize = 0x1a_7460;
/// 1 = the hero has another, smaller ring.
const OTHER_RING: usize = 0x1a_71c4;
const RINGS: [u32; 2] = [0x1d_4c60, 0x1d_4c80];
const R1: u16 = 8;
/// Pointer counts from the middle: reach and dead middle (mouse_qs.rs).
const REACH: f32 = 120.0;
const DEAD: f32 = 30.0;
/// A stick this far out points; one below `REST` is at rest.
const POINTS: f32 = 90.0;
const REST: f32 = 48.0;
/// Fields until the game itself takes a stick that was never centred.
const STALE: u32 = 25;
/// Fields of the game's tap; fields its timer is kept off after a pick.
const TAP_FIELDS: u32 = 17;
const QUIET: u8 = 3;

pub fn on() -> bool {
	rac_engine::devtune::f32("wheel_fast", 1.0) > 0.5
}

/// The left stick of this moment comes from the keys (they also run): window, scripted keys.
static KEYS: [AtomicBool; 2] = [const { AtomicBool::new(false) }; 2];
pub fn note_left(scripted: bool, keys: bool) {
	KEYS[scripted as usize].store(keys, Ordering::Relaxed);
}

/// The ring as the game holds it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct View {
	/// It is up; it takes a slot now; it is on its way out.
	pub up: bool,
	pub takes: bool,
	pub closing: bool,
	pub slot: Option<u8>,
}

/// None = no such ring here (unknown level, another hero).
pub fn view(ram: &[u8]) -> Option<View> {
	if ram.get(OTHER_RING) == Some(&1) {
		return None;
	}
	let (wheel, state) = crate::pause_root::draw::wheel_words(ram)?;
	let (seven, step) = (rd(ram, state)? == 7, rd(ram, state + 0x18)?);
	let up = rd(ram, STAGE)? == 3 && (ram.get(PAUSES) == Some(&0) || seven && step == 1);
	let slot = rd(ram, wheel + 0x74).filter(|&s| s < 8).map(|s| s as u8);
	Some(View { up, takes: up && ram.get(wheel as usize + 0x7b) == Some(&1), closing: seven && step > 1, slot })
}

/// A ring that is up takes this slot with it (it writes its own request some fields after Triangle went up).
fn set_slot(ram: &mut [u8], c: u8) {
	if !view(ram).is_some_and(|v| v.up) {
		return;
	}
	if let Some((wheel, _)) = crate::pause_root::draw::wheel_words(ram) {
		if let Some(b) = ram.get_mut(wheel as usize + 0x74..wheel as usize + 0x78) {
			b.copy_from_slice(&u32::from(c).to_le_bytes());
		}
	}
}

/// The tap timer off: the release that follows is no tap.
fn no_tap(ram: &mut [u8]) {
	if let Some(t) = ram.get_mut(TAP..TAP + 2) {
		t.fill(0);
	}
}

/// Angle between two directions, degrees.
fn apart(a: f32, b: f32) -> f32 {
	((a - b + 540.0).rem_euclid(360.0) - 180.0).abs()
}

#[derive(Default)]
pub struct Pick {
	/// The player holds the ring key; fields of that; fields the ring has been up.
	held: bool,
	t: u32,
	up: u32,
	view: View,
	/// The slot shown = the slot that comes.
	cell: Option<u8>,
	/// The mouse's pointer, the slot it is in; it has chosen since the press.
	ptr: (f32, f32),
	mouse: Option<u8>,
	/// The direction the stick already had at the press (running) and the slot it points at since.
	run: Option<f32>,
	stick: Option<u8>,
	items: [u32; 8],
	/// Let go in this field: the pointer's last step is still to come.
	going: bool,
	/// The game saw the press.
	pressed: bool,
	dpad: (u16, u16),
	/// Fields the tap timer is still kept off.
	quiet: u8,
	/// Let go in this field over this slot.
	release: Option<u8>,
	/// `context` ran for this field.
	fresh: bool,
}

impl Pick {
	/// Before the sticks of a field. `latch` = the player holds the ring key (`mouse_qs::latch`).
	pub fn context(&mut self, ram: &[u8], buttons: u16, latch: bool) {
		self.fresh = true;
		if !latch && !self.held {
			return;
		}
		let foot = crate::situation::of(ram) == rac_engine::input::kbm::Sit::Foot;
		let Some(v) = (on() && foot).then(|| view(ram)).flatten() else {
			self.end();
			return;
		};
		self.view = v;
		self.up = if v.up { self.up + 1 } else { 0 };
		if latch {
			if !self.held {
				*self = Pick { held: true, view: v, up: self.up, fresh: true, run: Some(f32::NAN), ..Default::default() };
			}
			self.t += 1;
			let d = buttons & 0xf000;
			self.dpad = (d & !self.dpad.1, d);
			let ring = RINGS[(buttons & R1 != 0) as usize];
			self.items = std::array::from_fn(|i| rd(ram, ring + 4 * i as u32).unwrap_or(0));
			self.cell = self.cell.filter(|&c| self.items[c as usize] != 0);
			crate::orbit::point(self.shown());
			return;
		}
		self.going = true;
	}

	/// Let go: the slot under the pointer is the pick; the game's own d-pad step counts as one.
	fn let_go(&mut self) {
		if let Some(c) = self.shown() {
			self.release = Some(c);
			crate::pick_item::ask(self.items[c as usize]);
			self.quiet = QUIET;
		} else if self.mouse.is_some() || self.stick.is_some() {
			self.quiet = QUIET; // he pointed at an empty slot: nothing changes
		} else if self.pressed && self.t <= TAP_FIELDS {
			crate::pick_item::forget(); // the game's tap, newer than a pick that waits
		}
		if crate::pick_item::log_on() {
			eprintln!("rac3: weapon wheel: let go after {} fields: slot {:?}, ring {:?}", self.t, self.release, self.view);
		}
		self.end();
	}

	fn end(&mut self) {
		*self = Pick { quiet: self.quiet, fresh: self.fresh, release: self.release, ..Default::default() };
	}

	fn shown(&self) -> Option<u8> {
		self.cell.or(self.view.slot.filter(|_| self.view.takes))
	}

	fn choose(&mut self, c: u8) {
		if self.items[c as usize & 7] != 0 {
			self.cell = Some(c);
		}
	}

	fn mouse(&mut self, dx: f32, dy: f32) {
		if dx == 0.0 && dy == 0.0 {
			return;
		}
		let (x, y) = (self.ptr.0 + dx, self.ptr.1 + dy);
		let len = x.hypot(y);
		self.ptr = if len > REACH { (x * REACH / len, y * REACH / len) } else { (x, y) };
		if len > DEAD {
			let c = cell_of(self.ptr.0, self.ptr.1, self.mouse);
			self.mouse = Some(c);
			self.choose(c);
		}
	}

	fn stick(&mut self, lx: u8, ly: u8, keys: bool) {
		let (x, y) = (lx as f32 - 128.0, ly as f32 - 128.0);
		let len = x.hypot(y);
		if len < REST {
			(self.run, self.stick) = (None, None);
			return;
		}
		let deg = x.atan2(-y).to_degrees();
		if let Some(r) = self.run {
			// The way he was running at the press is no choice.
			if r.is_nan() {
				self.run = Some(deg);
				return;
			}
			let turned = apart(deg, r);
			let free = if keys { self.up > 0 && turned > 30.0 } else { self.up > STALE || turned > if self.up > 0 { 30.0 } else { 60.0 } };
			if !free {
				return;
			}
			self.run = None;
		}
		if len < POINTS || keys && self.mouse.is_some() {
			return;
		}
		let c = cell_of(x, y, self.stick);
		if self.stick != Some(c) {
			self.stick = Some(c);
			self.choose(c);
		}
	}

	/// The sticks `[rx, ry, lx, ly]` of this field and whether the wheel takes the mouse; None = the wheel is not ours (`context` decides).
	pub fn sticks(&mut self, pad: [u8; 4], dx: f32, dy: f32) -> Option<([u8; 4], bool)> {
		if !self.held {
			return None;
		}
		self.mouse(dx, dy);
		if self.going {
			self.let_go();
			return Some((pad, true));
		}
		let keys = KEYS.iter().any(|k| k.load(Ordering::Relaxed));
		self.stick(pad[2], pad[3], keys);
		if let Some(i) = [0x1000u16, 0x2000, 0x4000, 0x8000].iter().position(|b| self.dpad.0 & b != 0) {
			if self.view.takes {
				self.cell = None; // the ring's own step
			} else if self.cell.is_none() {
				self.choose(2 * i as u8);
			}
		}
		crate::orbit::point(self.shown());
		let mut out = pad;
		if self.view.up {
			(out[2], out[3]) = match self.cell {
				Some(c) if self.view.takes && self.view.slot != Some(c) => cell_stick(c),
				_ => (0x80, 0x80),
			};
		}
		Some((out, true))
	}

	/// The game's words of a release, before the field runs.
	pub fn pad(&mut self, ram: &mut [u8], pb: &mut u16) {
		if !std::mem::take(&mut self.fresh) {
			self.end(); // a field without the wheel's look at it (a menu, a scripted camera)
		}
		if self.going {
			self.let_go();
		}
		if self.held && self.view.closing {
			*pb &= !crate::mouse_qs::TRIANGLE; // the last ring is still going: the press counts once it is gone
		} else if self.held {
			self.pressed = true;
		}
		if let Some(c) = self.release.take() {
			set_slot(ram, c);
		}
		if self.quiet > 0 {
			self.quiet -= 1;
			no_tap(ram);
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn held() -> Pick {
		Pick { held: true, items: [1, 2, 3, 4, 5, 6, 0, 0], run: Some(f32::NAN), ..Default::default() }
	}

	#[test]
	fn a_flick_before_the_ring_is_remembered_and_pushed_after_the_centre() {
		let mut p = held();
		let c = [0x80, 0x80, 0x80, 0x00]; // running up
		assert_eq!(p.sticks(c, 80.0, 0.0), Some((c, true)));
		assert_eq!(p.cell, Some(2));
		p.view = View { up: true, ..Default::default() };
		assert_eq!(p.sticks(c, 0.0, 0.0), Some(([0x80; 4], true)));
		p.view.takes = true;
		assert_eq!(p.sticks(c, 0.0, 0.0), Some(([0x80, 0x80, 0xff, 0x80], true)));
		p.view.slot = Some(2);
		assert_eq!(p.sticks(c, 0.0, 0.0), Some(([0x80; 4], true)));
	}

	#[test]
	fn the_pointers_last_step_in_the_field_of_the_release_counts() {
		let mut p = held();
		p.sticks([0x80; 4], 80.0, 0.0);
		p.going = true;
		p.sticks([0x80; 4], -80.0, 100.0);
		assert_eq!((p.release, p.held, p.quiet), (Some(4), false, QUIET));
	}

	#[test]
	fn running_and_empty_slots_choose_nothing() {
		let mut p = held();
		p.stick(0x80, 0x00, true);
		p.stick(0xff, 0x00, true);
		assert_eq!(p.cell, None, "a run and a turn of it");
		p.stick(0x80, 0x80, true);
		p.stick(0xff, 0x80, true);
		assert_eq!(p.cell, Some(2), "a key pressed for it");
		p.mouse(-80.0, 0.0);
		assert_eq!(p.cell, Some(2), "slot 6 is empty");
		p.mouse(80.0, 90.0);
		assert_eq!(p.cell, Some(4));
	}
}
