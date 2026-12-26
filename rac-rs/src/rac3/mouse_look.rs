//! [PC] Mouse look for R&C3. R&C2's Modern camera binds a 48-word follow-camera code template that R&C3's level code does
//! not have (best match 8 of 48 words, `notes\tools\night\our own tool`). While the game's follow camera draws the
//! picture the mouse turns and tilts it directly (`mouse_turn.rs`, no speed limit; up / down is a PC extra, the retail stick
//! barely pitches). While another camera is up the mouse goes the way a pad does: the raw mouse counts of a field become a
//! right stick deflection for that field. There the game's own camera speed is the limit: what a fast flick asks beyond a
//! full deflection is owed and paid in the next fields (at most `CAP` of them), the rest is dropped.
//!
//! Stick bytes [I: R&C1's pad update, `decomp\notes\our notes`; R&C3 runs the same engine]: d = |byte -
//! 0x7f|, 0 up to 0x2f (the dead zone), then (d - 0x30) / 0x4c up to 1. `byte` writes the inverse, so the turn rate is linear
//! in the mouse speed from the first count on. R&C3's dead zone lies between 0x28 and 0x33 [C: runs dz_a7, dz_b2].
//!
//! The window grabs the cursor while it has the focus (`Grab`); F2 switches the mouse look off and on (the cursor is free
//! while off). `RAC3_MOUSE=<percent>` = sensitivity (default 100, 0 = off), `RAC3_MOUSE_Y=invert` flips up / down (the game's
//! own Options also hold the camera's up / down rule). Scripted sticks (`RAC3_PAD`) win over the mouse; a hidden test window
//! never grabs, so test runs get mouse counts only from `RAC3_MOUSE_FEED="from-to:dx,dy;.."` (fields and counts per field,
//! decimal).
use rac_engine::input::kbm;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use winit::window::{CursorGrabMode, Window};

/// Largest direct camera turn per field and axis (rad): a fast flick is ~0.3 rad a field; a backlog after a movie is cut here.
pub const DIRECT_CAP: f32 = 1.0;
/// Mouse counts x 256 since the game thread last took them (`Look::field`).
static DX: AtomicI64 = AtomicI64::new(0);
static DY: AtomicI64 = AtomicI64::new(0);
/// F2: the mouse look is switched off.
static OFF: AtomicBool = AtomicBool::new(false);
/// The window holds the cursor: raw motion counts.
static HELD: AtomicBool = AtomicBool::new(false);

/// Mouse counts in one field that give a full deflection at 100 %. Level 1, state l1_2640: full right stick x turns the
/// follow camera 2.559 rad in 50 fields = 2.93 degrees a field [C: runs cy_r1 / cy_l1], so a count is 0.115 degrees, the
/// direct turn's `mouse_turn::RAD`. The dead zone: no turn at d = 0x28, a slow one at d = 0x33 [C: runs dz_a7 / dz_b2].
const FULL: f32 = 25.6;
/// The most fields of full deflection that may be owed.
const CAP: f32 = 10.0;
/// Below this share of a full deflection the field stays centred and the counts are kept for the next one.
const MIN: f32 = 0.04;
/// The dead zone's edge and the travel behind it, in stick steps (module doc).
const DEAD: f32 = 48.0;
const SPAN: f32 = 76.0;
/// A pad axis within this of the centre leaves the axis to the mouse.
const PAD_FREE: i32 = 0x10;

/// The sensitivity (1.0 = 100 %): the Mouse speed row, `RAC3_MOUSE` wins (pc_mouse.rs); 0 = no mouse look.
fn gain() -> f32 {
	crate::pc_mouse::gain()
}

fn y_sign() -> f32 {
	crate::pc_mouse::y_sign()
}

/// The row "Mouse smoothing" (0 = off). [b159 CONTROLS2]
fn smoothing() -> u8 {
	kbm::opts::get(kbm::opts::Opt::Smooth)
}

/// F2: mouse look off / on; returns whether it is on now.
pub fn toggle() -> bool {
	!OFF.fetch_xor(true, Ordering::Relaxed)
}

/// Should the window hold the cursor? (`hidden` = a test window.)
pub fn wanted(focused: bool, hidden: bool) -> bool {
	focused && !hidden && !OFF.load(Ordering::Relaxed) && gain() > 0.0
}

/// [RV13 M3] May the mouse hold the camera's tilt? Not with F2 off, `RAC3_MOUSE=0`, a window that does not hold the cursor
/// (unless a scripted `RAC3_MOUSE_FEED` drives it), nor while the pad's right stick y is deflected.
pub fn may_hold(pad: [u8; 4]) -> bool {
	static FED: OnceLock<bool> = OnceLock::new();
	let fed = *FED.get_or_init(|| std::env::var_os("RAC3_MOUSE_FEED").is_some());
	!OFF.load(Ordering::Relaxed) && gain() > 0.0 && (HELD.load(Ordering::Relaxed) || fed) && (pad[1] as i32 - 0x80).abs() <= PAD_FREE
}

/// The scripted counts of `RAC3_MOUSE_FEED` for `field`.
fn feed(field: u64) -> (f32, f32) {
	static F: OnceLock<Vec<(u64, u64, f32, f32)>> = OnceLock::new();
	let field = rac_engine::serve::rel(field); // the open test game counts on
	let f = F.get_or_init(|| std::env::var("RAC3_MOUSE_FEED").map(|v| parse_feed(&v)).unwrap_or_default());
	f.iter().filter(|s| (s.0..=s.1).contains(&field)).fold((0.0, 0.0), |a, s| (a.0 + s.2, a.1 + s.3))
}

/// "from-to:dx,dy;..": (first field, last field, counts per field); a span that does not parse is left out.
fn parse_feed(v: &str) -> Vec<(u64, u64, f32, f32)> {
	let span = |s: &str| {
		let (r, c) = s.trim().split_once(':')?;
		let (a, b) = r.split_once('-')?;
		let (x, y) = c.split_once(',')?;
		Some((a.trim().parse().ok()?, b.trim().parse().ok()?, x.trim().parse().ok()?, y.trim().parse().ok()?))
	};
	v.split(';').filter_map(span).collect()
}

/// [b20 C] The counts the game thread has not taken yet (x, y; peeked, not taken): the late look shows their turn at once (late_look.rs).
pub fn pending() -> (f32, f32) {
	// Smoothed counts are paid over several fields: nothing to show ahead.
	if OFF.load(Ordering::Relaxed) || !HELD.load(Ordering::Relaxed) || smoothing() != 0 {
		return (0.0, 0.0);
	}
	(DX.load(Ordering::Relaxed) as f32 / 256.0, DY.load(Ordering::Relaxed) as f32 / 256.0)
}

/// [b20 C] The turn per raw count the direct camera gives this field: [yaw (+ = the view left) per x count, pitch (+ = the view
/// down) per y count] (late_look::Field::k). Mouse right turns the view right (`mouse_turn::Turn::turn`).
pub fn per_count() -> [f32; 2] {
	let r = gain() * crate::pc_mouse::cam_gain() * crate::mouse_turn::RAD;
	[-crate::pc_mouse::x_sign() * r, y_sign() * r]
}

pub(crate) fn clear_motion() {
	DX.store(0, Ordering::Relaxed);
	DY.store(0, Ordering::Relaxed);
}

/// Raw mouse motion of the window's device events.
pub fn motion(dx: f64, dy: f64) {
	if HELD.load(Ordering::Relaxed) {
		DX.fetch_add((dx * 256.0) as i64, Ordering::Relaxed);
		DY.fetch_add((dy * 256.0) as i64, Ordering::Relaxed);
	}
}

/// The window's cursor grab (the cursor hidden and kept inside the window while the mouse looks).
#[derive(Default)]
pub struct Grab(bool);

impl Grab {
	pub(crate) fn active(&self) -> bool { self.0 }

	/// Once per redraw: takes or frees the cursor when `want` changed. A grab the system refuses is tried again.
	pub fn update(&mut self, w: &Window, want: bool) {
		if want == self.0 {
			return;
		}
		if want {
			if w.set_cursor_grab(CursorGrabMode::Confined).or_else(|_| w.set_cursor_grab(CursorGrabMode::Locked)).is_err() {
				return;
			}
			w.set_cursor_visible(false);
		} else {
			let _ = w.set_cursor_grab(CursorGrabMode::None);
			w.set_cursor_visible(true);
			DX.store(0, Ordering::Relaxed);
			DY.store(0, Ordering::Relaxed);
		}
		self.0 = want;
		HELD.store(want, Ordering::Relaxed);
	}
}

/// The stick byte of deflection `v` (-1..=1 of the travel behind the dead zone; 0 = centred).
fn byte(v: f32) -> u8 {
	if v == 0.0 {
		return 0x80;
	}
	let d = (DEAD + (v.abs().min(1.0) * SPAN).round()) as i32;
	(0x7f + if v < 0.0 { -d } else { d }).clamp(0, 255) as u8
}

/// One axis, one field: `got` (in fields of full deflection) joins what is `owed`; the field's share leaves it.
fn step(owed: &mut f32, got: f32) -> u8 {
	*owed = (*owed + got).clamp(-CAP, CAP);
	let v = owed.clamp(-1.0, 1.0);
	if v.abs() < MIN {
		return 0x80;
	}
	*owed -= v;
	byte(v)
}

fn stick_axes([x,y]: [f32;2], aim: bool) -> [f32;2] {
	if aim { [x,-y] } else { [-x,y] }
}

/// The game thread's side: what the mouse still owes per axis.
#[derive(Default)]
pub struct Look {
	fraction: [f32; 2],
	owed: [f32; 2],
	mounted: bool,
	mount_blocked: bool,
	/// [b159 CONTROLS2] The mouse as a steering wheel; the row "Mouse smoothing".
	wheel: kbm::steer::MouseStick,
	soft: kbm::steer::Smooth,
	/// [b16 K2] The Quick Select ring is up this field (`context`; taken by `field`).
	qs_on: bool,
	/// [b18 F3] The ring was opened by a Triangle press seen in play; Triangle was down at the last `context`.
	qs_latch: bool,
	tri_down: bool,
	qs: crate::mouse_qs::Qs,
	/// [062] The wheel for a fast hand.
	pub pick: crate::quick_pick::Pick,
	/// [062] The press that uses something is not the wheel's.
	used: crate::wheel_use::Use,
	/// [b20 C] The last `field` gave the mouse to the Quick Select ring (no camera turn for the late look).
	pub qs_took: bool,
}

impl Look {
	/// The sticks of this field: the pad's `[rx, ry, lx, ly]` with the mouse's turn on every right stick axis the pad leaves
	/// centred (a deflected pad axis wins and clears what the mouse owed there). `direct`: the follow camera takes the counts
	/// itself (`mouse_turn.rs`); they are returned as radians `[yaw, pitch]` (0 on an axis the pad deflects) and stay off the
	/// stick. Pitch + = the camera up (the view down) for mouse down; `RAC3_MOUSE_Y=invert` flips it
	pub fn field(&mut self, pad: [u8; 4], direct: bool, field: u64) -> ([u8; 4], [f32; 2]) {
		self.sample(pad, direct, field, false)
	}

	pub fn smooth(&mut self, pad: [u8; 4], field: u64) -> ([u8; 4], [i16; 2]) {
		let (st, raw) = self.sample(pad, true, field, true);
		if self.qs_took {
			self.fraction = [0.0; 2];
			return (st, [0; 2]);
		}
		let counts = [0, 1].map(|i| {
			let v = raw[i] + self.fraction[i];
			let n = v.round().clamp(-32000.0, 32000.0);
			self.fraction[i] = v - n;
			n as i16
		});
		(st, counts)
	}

	fn sample(&mut self, pad: [u8; 4], direct: bool, field: u64, raw: bool) -> ([u8; 4], [f32; 2]) {
		let f = feed(field);
		let (rx, ry) = (DX.swap(0, Ordering::Relaxed) as f32 / 256.0 + f.0, DY.swap(0, Ordering::Relaxed) as f32 / 256.0 + f.1);
		let moved = (rx, ry);
		let (rx, ry) = self.soft.field(rx, ry, smoothing());
		// [b16 K2] While the Quick Select ring is up the mouse's direction picks the cell (mouse_qs.rs) and turns no camera.
		let on = std::mem::take(&mut self.qs_on) && gain() > 0.0 && !OFF.load(Ordering::Relaxed);
		self.qs_took = false;
		let k = if OFF.load(Ordering::Relaxed) { 0.0 } else { gain() };
		if let Some((st, takes)) = self.pick.sticks(pad, moved.0 * k, moved.1 * k) {
			if takes {
				self.owed = [0.0; 2];
				self.qs_took = true;
				return (st, [0.0; 2]);
			}
		} else if let Some(st) = self.qs.field(on, pad, rx * gain(), ry * gain()) {
			self.owed = [0.0; 2];
			self.qs_took = true;
			return (st, [0.0; 2]);
		}
		// [b159 CONTROLS2] The Turboslider steers with the left stick: mouse left / right steers it (row "Steer with": Mouse / Both) and
		// turns no camera. The keys' own steering is already in `pad`.
		if kbm::play().sit == kbm::Sit::Drive && kbm::opts::steer_mouse() && !OFF.load(Ordering::Relaxed) {
			let (x, _) = self.wheel.field(rx * gain(), ry * gain());
			let mut out = pad;
			out[2] = kbm::steer::onto(pad[2], x, crate::kbm_table::STICK_DEAD);
			self.owed = [0.0; 2];
			return (out, [0.0; 2]);
		}
		if self.mount_blocked {
			self.owed = [0.0; 2];
			return (pad, [0.0; 2]);
		}
		if raw { self.owed = [0.0; 2]; return (pad, [rx, ry]); }
		let (x, y) = (rx * crate::pc_mouse::x_sign(), ry);
		let k = gain() * crate::pc_mouse::cam_gain() / FULL;
		if !direct {
			// Aiming and following use opposite default directions on both
			// axes. Change only the mouse, before mixing in physical sticks.
			let aim = self.mounted || crate::mouse_fp::stick_look();
			let up = if kbm::play().sit == kbm::Sit::Fly { crate::pc_mouse::fly_y_sign() } else { y_sign() };
			let axes = stick_axes([x*k,y*k*up],aim);
			return (self.mix(pad, axes), [0.0; 2]);
		}
		let free = |a: usize| (pad[a] as i32 - 0x80).abs() <= PAD_FREE;
		self.owed = [0.0; 2];
		let r = gain() * crate::pc_mouse::cam_gain() * crate::mouse_turn::RAD;
		// [RV14 n2] At most DIRECT_CAP rad an axis per field: counts piled up while the game thread waited (a movie) are not paid in one field.
		let cap = |v: f32| v.clamp(-DIRECT_CAP, DIRECT_CAP);
		(pad, [if free(0) { cap(x * r) } else { 0.0 }, if free(1) { cap(y * r * y_sign()) } else { 0.0 }])
	}

	/// [b16 K2] Before `field`: the field's pad buttons (scripted ones included) and whether a menu froze the game. Without
	/// this call (or with Triangle up) `field` never opens the Quick Select mouse.
	pub fn context(&mut self, ram: &[u8], buttons: u16, frozen: bool) {
		let mounted = crate::camera_mode::mounted_aim(ram);
		if self.mounted != mounted {
			self.owed = [0.0; 2];
			self.fraction = [0.0; 2];
			self.mounted = mounted;
		}
		self.mount_blocked = mounted && (frozen || crate::omni_bind::cutscene(ram));
		// [b18 F3, RV16 C m3] only a Triangle press seen in play opens the ring (mouse_qs::latch).
		self.qs_latch = crate::mouse_qs::latch(self.qs_latch, self.tri_down, ram, buttons, frozen);
		self.tri_down = buttons & crate::mouse_qs::TRIANGLE != 0;
		let used = self.used.field(ram, buttons); // every field, not only while latched
		self.qs_on = self.qs_latch && !used;
		crate::orbit::wheel_open(ram,self.qs_on,buttons & 0x8 != 0);
		self.pick.context(ram,buttons,self.qs_on);
	}

	fn mix(&mut self, pad: [u8; 4], got: [f32; 2]) -> [u8; 4] {
		let mut out = pad;
		for a in 0..2 {
			if (pad[a] as i32 - 0x80).abs() > PAD_FREE {
				self.owed[a] = 0.0;
				continue;
			}
			let m = step(&mut self.owed[a], got[a]);
			if m != 0x80 {
				out[a] = m;
			}
		}
		out
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	/// The game's reading of a stick byte (module doc).
	fn game(b: u8) -> f32 {
		let d = (b as i32 - 0x7f).abs();
		if d <= 0x2f {
			return 0.0;
		}
		let v = ((d - 0x30) as f32 / 76.0).min(1.0);
		if b < 0x7f { -v } else { v }
	}

	#[test]
	fn the_byte_is_the_inverse_of_the_games_dead_zone_curve() {
		assert_eq!(byte(0.0), 0x80);
		assert_eq!(game(byte(0.0)), 0.0);
		for v in [0.05f32, 0.25, 0.5, 1.0, -0.05, -0.5, -1.0] {
			assert!((game(byte(v)) - v).abs() < 0.01, "{v} -> {:#x} -> {}", byte(v), game(byte(v)));
		}
		assert_eq!(game(byte(3.0)), 1.0);
	}

	#[test]
	fn a_flick_is_paid_over_the_next_fields_up_to_the_cap() {
		let mut owed = 0.0;
		// 3.5 fields of full deflection at once: three full fields, then the half, then centred.
		assert_eq!(game(step(&mut owed, 3.5)), 1.0);
		assert_eq!(game(step(&mut owed, 0.0)), 1.0);
		assert_eq!(game(step(&mut owed, 0.0)), 1.0);
		assert!((game(step(&mut owed, 0.0)) - 0.5).abs() < 0.01);
		assert_eq!(step(&mut owed, 0.0), 0x80);
		// More than the cap is dropped.
		step(&mut owed, -100.0);
		assert!((owed + CAP - 1.0).abs() < 1e-4);
	}

	#[test]
	fn slow_motion_is_kept_until_it_is_worth_a_step() {
		let mut owed = 0.0;
		assert_eq!(step(&mut owed, 0.03), 0x80);
		let b = step(&mut owed, 0.03);
		assert!((game(b) - 0.06).abs() < 0.01, "{b:#x}");
		assert!(owed.abs() < 1e-6);
	}

	#[test]
	fn the_feed_is_counts_per_field_over_spans() {
		let f = parse_feed("40-60:25,0; 50-55:-5,3;bad;7-7:1");
		assert_eq!(f, vec![(40, 60, 25.0, 0.0), (50, 55, -5.0, 3.0)]);
	}

	#[test]
	fn a_direct_turn_keeps_left_right_off_the_stick() {
		let mut l = Look::default();
		l.owed = [3.0, -2.0];
		// No counts waiting: nothing to turn, the sticks stay the pad's, what the stick owed is dropped.
		let (st, turn) = l.field([0x80, 0x80, 1, 2], true, u64::MAX);
		assert_eq!((st, turn), ([0x80, 0x80, 1, 2], [0.0, 0.0]));
		assert_eq!(l.owed, [0.0, 0.0]);
	}

	#[test]
	fn a_deflected_pad_axis_wins_and_a_centred_one_takes_the_mouse() {
		let mut l = Look::default();
		let out = l.mix([0xff, 0x80, 0x20, 0x90], [5.0, -0.5]);
		assert_eq!(out[0], 0xff);
		assert_eq!(l.owed[0], 0.0);
		assert!((game(out[1]) + 0.5).abs() < 0.01);
		assert_eq!(&out[2..], &[0x20, 0x90]);
		// No mouse counts: the pad's bytes as they are.
		assert_eq!(Look::default().mix([0x84, 0x7c, 1, 2], [0.0, 0.0]), [0x84, 0x7c, 1, 2]);
	}

	#[test]
	fn mounted_axes_respect_both_mouse_preferences_and_physical_pad() {
		for x in [-0.5,0.5] {
			for y in [-0.25,0.25] {
				let aim = stick_axes([x,y],true);
				let follow = stick_axes([x,y],false);
				assert_eq!(aim,[x,-y]);
				assert_eq!(follow,[-x,y]);
				let pad = Look::default().mix([128,128,12,200],aim);
				assert!((game(pad[0])-x).abs()<0.01 && (game(pad[1])+y).abs()<0.01);
				assert_eq!(&pad[2..],&[12,200]);
				let p = [0xff,0x10,12,200];
				assert_eq!(Look::default().mix(p,aim),p);
			}
		}
	}

	#[test]
	fn mounting_pause_and_dismount_never_pay_an_old_flick() {
		let mut ram = vec![0u8;0x200100];
		ram[0x1a6200] = 1;
		ram[0x1a71a4] = 0x31;
		ram[0x1a65c2] = 0x20;
		ram[0x2000aa..0x2000ac].copy_from_slice(&0x1ad5u16.to_le_bytes());
		let mut l = Look::default();
		l.owed = [3.,-2.];
		l.context(&ram,crate::mouse_qs::TRIANGLE,false);
		assert!(l.mounted && !l.qs_on && !l.mount_blocked);
		assert_eq!(l.owed,[0.,0.]);
		l.owed = [3.,-2.];
		l.context(&ram,0,true);
		let p = [128,128,62,136];
		assert_eq!(l.field(p,false,u64::MAX).0,p);
		assert_eq!(l.owed,[0.,0.]);
		l.owed = [-1.,1.];
		ram[0x1a71a4] = 0;
		l.context(&ram,0,false);
		assert!(!l.mounted && !l.mount_blocked);
		assert_eq!(l.owed,[0.,0.]);
	}

	#[test]
	fn the_quick_select_ring_takes_the_mouse_for_one_field_per_context() {
		let mut ram = vec![0u8; 0x1a_6204];
		ram[0x1a_6200] = 1;
		let mut l = Look::default();
		l.owed = [3.0, 0.0];
		l.context(&ram, crate::mouse_qs::TRIANGLE, false);
		// Ring up: the pad as it is, no camera turn, the owed turn dropped.
		let (st, turn) = l.field([0x80, 0x80, 1, 2], true, u64::MAX);
		assert_eq!((st, turn), ([0x80, 0x80, 1, 2], [0.0; 2]));
		assert_eq!(l.owed, [0.0; 2]);
		assert!(!l.qs_on);
		// Once open the ring stays the mouse's while Triangle is held, even if the picture freezes.
		l.context(&ram, crate::mouse_qs::TRIANGLE, true);
		assert!(l.qs_on);
		l.context(&ram, 0, true);
		assert!(!l.qs_on);
		// Triangle held from behind a menu (frozen) never opens it; nor a Triangle already down (no press seen).
		l.context(&ram, crate::mouse_qs::TRIANGLE, true);
		assert!(!l.qs_on);
		l.context(&ram, crate::mouse_qs::TRIANGLE, false);
		assert!(!l.qs_on);
	}
}
