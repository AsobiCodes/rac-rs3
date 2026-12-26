//! [b159 CONTROLS2] The mouse as a stick (vehicles and ships), mouse smoothing and the Dash key. All of it runs on the game thread, once per
//! game field, on live input only.

/// Decay of the virtual stick per field (20 ms): it is back in the centre about half a second after the mouse stopped.
const DECAY: f32 = 0.85;
/// Deflection per mouse count.
pub const GAIN: f32 = 0.016;

/// A leaky virtual stick: x right positive, y down positive.
#[derive(Clone, Copy, Debug, Default)]
pub struct MouseStick(f32, f32);

impl MouseStick {
	/// One field with `dx`, `dy` mouse counts (already scaled by the speed options). Without movement it falls back to exactly 0.
	pub fn field(&mut self, dx: f32, dy: f32) -> (f32, f32) {
		let one = |v: f32, d: f32| {
			let v = v * DECAY + if d.is_finite() { d * GAIN } else { 0.0 };
			if v.abs() < 0.004 { 0.0 } else { v.clamp(-1.0, 1.0) }
		};
		(self.0, self.1) = (one(self.0, dx), one(self.1, dy));
		(self.0, self.1)
	}

	pub fn clear(&mut self) {
		*self = MouseStick::default();
	}
}

/// Adds a virtual stick `v` (-1..1, + = byte up) to a stick byte. A key or a controller stick that is well off the centre wins; 0 leaves the
/// byte alone. `dead` = the bytes the game ignores round the centre.
pub fn onto(byte: u8, v: f32, dead: u8) -> u8 {
	if (byte as i32 - 0x80).abs() > 8 {
		return byte;
	}
	match super::eval::stick_offset(v, dead) {
		0 => byte,
		o => (0x80 + o).clamp(0, 0xff) as u8,
	}
}

/// Mouse smoothing: the movement comes out spread over the next fields, nothing of it is lost.
#[derive(Clone, Copy, Debug, Default)]
pub struct Smooth {
	left: (f32, f32),
	/// The part of a count not handed out yet (`counts`).
	carry: (f32, f32),
}

impl Smooth {
	/// `level` = the option (0 off, 1 low, 2 high).
	pub fn field(&mut self, dx: f32, dy: f32, level: u8) -> (f32, f32) {
		let keep = [0.0, 0.45, 0.72][level as usize % 3];
		let (x, y) = (self.left.0 + dx, self.left.1 + dy);
		self.left = (x * keep, y * keep);
		if self.left.0.abs() < 0.05 && self.left.1.abs() < 0.05 {
			self.left = (0.0, 0.0);
			return (x, y);
		}
		(x - self.left.0, y - self.left.1)
	}

	/// The same for whole counts, with a factor.
	pub fn counts(&mut self, d: [i16; 2], factor: f32, level: u8) -> [i16; 2] {
		if factor == 1.0 && level == 0 && self.left == (0.0, 0.0) {
			self.carry = (0.0, 0.0);
			return d;
		}
		let (x, y) = self.field(d[0] as f32 * factor, d[1] as f32 * factor, level);
		let (x, y) = (x + self.carry.0, y + self.carry.1);
		self.carry = (x - x.trunc(), y - y.trunc());
		[x.trunc().clamp(-32768.0, 32767.0) as i16, y.trunc().clamp(-32768.0, 32767.0) as i16]
	}
}

/// Mouse movement waiting for the next game field while smoothing is on, and the smoother.
static INTAKE: std::sync::Mutex<((f32, f32), Smooth)> = std::sync::Mutex::new(((0.0, 0.0), Smooth { left: (0.0, 0.0), carry: (0.0, 0.0) }));

/// Window: raw mouse movement on its way to the camera -> what counts at once, scaled by the speed option of the situation (`aiming` on
/// foot). With smoothing on it waits here for `mouse_field`.
pub fn mouse_in(dx: f32, dy: f32, aiming: bool) -> (f32, f32) {
	use super::opts::{self, Opt};
	let k = opts::mouse_scale(super::sit::play().sit, aiming);
	let (dx, dy) = (dx * k, dy * k);
	if opts::get(Opt::Smooth) == 0 {
		return (dx, dy);
	}
	if let Ok(mut m) = INTAKE.lock() {
		m.0 .0 += dx;
		m.0 .1 += dy;
	}
	(0.0, 0.0)
}

/// Once per game field: the smoothed movement to add to the camera's (0, 0 while smoothing is off and nothing waits).
pub fn mouse_field() -> (f32, f32) {
	let Ok(mut m) = INTAKE.lock() else { return (0.0, 0.0) };
	let (x, y) = std::mem::take(&mut m.0);
	if (x, y) == (0.0, 0.0) && m.1.left == (0.0, 0.0) {
		return (0.0, 0.0);
	}
	m.1.field(x, y, super::opts::get(super::opts::Opt::Smooth))
}

/// The window lost the focus: what waits is dropped.
pub fn mouse_clear() {
	if let Ok(mut m) = INTAKE.lock() {
		*m = Default::default();
	}
}

/// Dash: one key plays the game's double tap and then holds the button as long as the key is down.
#[derive(Clone, Copy, Debug, Default)]
pub struct Dash {
	t: u32,
	down: bool,
}

/// Fields down, up; then held.
const TAP: u32 = 3;

impl Dash {
	/// One field: `held` = the key; `bit` = the button of the double tap. The button counts as this key's alone while it runs.
	pub fn field(&mut self, held: bool, bit: u16, pb: &mut u16) {
		if !held && (!self.down || self.t >= 3 * TAP) {
			*self = Dash::default();
			return;
		}
		if !self.down {
			*self = Dash { t: 0, down: true };
		}
		// A tap of the key still plays the whole double tap.
		if self.t < TAP || self.t >= 2 * TAP {
			*pb |= bit;
		} else {
			*pb &= !bit;
		}
		self.t += 1;
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_mouse_stick_leaves_a_resting_pad_alone_and_comes_back() {
		let mut m = MouseStick::default();
		assert_eq!(m.field(0.0, 0.0), (0.0, 0.0));
		assert_eq!(onto(0x80, 0.0, 47), 0x80);
		let (x, y) = m.field(10.0, -5.0);
		assert!(x > 0.0 && y < 0.0);
		assert!(onto(0x80, x, 47) >= 0x80 + 47, "past the dead bytes");
		assert_eq!(onto(0xff, -1.0, 47), 0xff, "a key wins");
		for _ in 0..60 {
			m.field(0.0, 0.0);
		}
		assert_eq!(m.field(0.0, 0.0), (0.0, 0.0));
	}

	#[test]
	fn smoothing_loses_nothing() {
		let mut s = Smooth::default();
		let mut sum = 0;
		for i in 0..80 {
			sum += s.counts([if i < 5 { 7 } else { 0 }, 0], 1.0, 2)[0] as i32;
		}
		assert!((34..=35).contains(&sum), "{sum}");
		assert_eq!(Smooth::default().counts([9, -9], 1.0, 0), [9, -9], "off = untouched");
	}

	#[test]
	fn dash_is_two_taps_and_a_hold() {
		let mut d = Dash::default();
		let mut seen = String::new();
		for f in 0..14 {
			let mut b = 0;
			d.field(f < 10, 8, &mut b);
			seen.push(if b == 8 { '1' } else { '0' });
		}
		assert_eq!(seen, "11100011110000");
		let mut d = Dash::default();
		let mut seen = String::new();
		for f in 0..10 {
			let mut b = 0;
			d.field(f < 1, 8, &mut b);
			seen.push(if b == 8 { '1' } else { '0' });
		}
		assert_eq!(seen, "1110001110", "a short tap is the whole double tap");
	}
}
