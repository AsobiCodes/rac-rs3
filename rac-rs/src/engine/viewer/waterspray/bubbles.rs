//! Bubbles under the water, with the thrown water (waterspray.rs): air that goes in with a dive or a blast, and the game's own bubbles by
//! their place, push and size. They slow down, rise wobbling and burst at the surface; seen from under and through clear water.
use super::{Kind, Part, Throw, WaterSpray, RINGS_A_PICTURE};

/// `RAC_TUNE=water_bubbles=1`: the engine's bubbles stand in for the game's.
pub fn on() -> bool {
	crate::devtune::f32("water_bubbles", 0.0) > 0.5 && super::on()
}

/// How fast a bubble of this half size rises (m/s): small ones slowly.
fn climb(half: f32) -> f32 {
	(5.5 * half.sqrt()).clamp(0.2, 0.85)
}

/// One bubble moves on; false = it is through.
pub(super) fn rise(p: &mut Part, dt: f32, fell: &mut Vec<[f32; 3]>) -> bool {
	let k = (-3.2 * dt).exp();
	let up = climb(p.half);
	let turn = p.seed * 40.0 + p.age * (7.0 + 5.0 * p.seed);
	let sway = 0.22 * (p.age * 2.0).min(1.0) * up;
	p.v = [p.v[0] * k, p.v[1] * k, up + (p.v[2] - up) * k];
	p.p = [p.p[0] + (p.v[0] + turn.sin() * sway) * dt, p.p[1] + (p.v[1] + (turn * 0.83).cos() * sway) * dt, p.p[2] + p.v[2] * dt];
	if p.p[2] >= p.plane - p.half {
		if p.half > 0.016 && fell.len() < RINGS_A_PICTURE {
			fell.push([p.p[0], p.p[1], p.plane]);
		}
		return false;
	}
	p.age < p.life
}

impl WaterSpray {
	fn bubble(&mut self, p: [f32; 3], v: [f32; 3], half: f32, late: f32, plane: f32) {
		let (life, seed) = (self.between(3.0, 7.0), self.r());
		self.push(Part { p, v, half, age: -late, life, mist: false, air: true, seed, strength: 1.0, plane, ring: false, from: [p[0], p[1], plane, 0.0], tilt: None });
	}

	/// A bubble of the game: itself and two smaller ones beside it.
	pub(super) fn air(&mut self, t: Throw) {
		let Some(plane) = self.surface(t.at).filter(|z| on() && t.at[2] < *z) else { return };
		let half = if t.size.is_finite() { t.size.clamp(0.006, 0.03) } else { 0.012 };
		for k in [1.0, 0.6, 0.4] {
			let j: [f32; 3] = std::array::from_fn(|_| self.between(-0.07, 0.07) * (1.4 - k));
			self.bubble(std::array::from_fn(|i| t.at[i] + j[i]), std::array::from_fn(|i| t.vel[i] * 0.6 + j[i] * 4.0), half * k, 0.0, plane);
		}
	}

	/// What comes down into the water takes a cloud of air with it.
	pub(super) fn plunge(&mut self, at: [f32; 3], vel: [f32; 3], s: f32) {
		if !on() {
			return;
		}
		for _ in 0..(90.0 * s) as usize {
			let (sin, cos) = (self.r() * std::f32::consts::TAU).sin_cos();
			let (from, deep, q) = (self.between(0.05, 0.5) * s, self.between(0.08, 0.5) * s, self.r());
			let v = [cos * 0.5 + vel[0] * 0.2, sin * 0.5 + vel[1] * 0.2, -self.between(0.5, 3.4) * s.sqrt()];
			let late = self.between(0.0, 0.18);
			self.bubble([at[0] + cos * from, at[1] + sin * from, at[2] - deep], v, 0.004 + 0.018 * q * q * q, late, at[2]);
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_bubble_rises_and_bursts_at_the_surface() {
		let mut p = Part { p: [0.0, 0.0, -1.0], v: [0.0, 0.0, -2.0], half: 0.02, age: 0.0, life: 9.0, mist: false, air: true, seed: 0.3, strength: 1.0, plane: 0.0, ring: false, from: [0.0; 4], tilt: None };
		let mut fell = Vec::new();
		let mut n = 0;
		while rise(&mut p, 0.02, &mut fell) && n < 400 {
			n += 1;
		}
		assert!((60..300).contains(&n) && fell.len() == 1 && Kind::Air != Kind::Drop);
	}
}
