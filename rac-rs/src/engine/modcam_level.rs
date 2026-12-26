//! Which way is up for the player's camera when the hero's body leans.
//!
//! Only a surface that turns the game's gravity (magnet boots, a round
//! planet) may roll the view. A body that leans while gravity still points
//! straight down (a dive, a ride, a fall) leaves the horizon level.
use crate::modcam_pose::{add3, cross3, dot3, len3, scale3, sub, V3, PIVOT};
use crate::fmath::Fm;

const FLAT: V3 = [0., 0., 1.];
/// A turn per field up to this (radians) is the body's own and is taken as it is.
const OWN: f32 = 0.15;
/// The way back to level: the share of the rest per field, and how much faster than in the field before.
const EASE: f32 = 0.14;
const START: f32 = 0.01;
/// The metres per field by which the middle of the body may move against the feet.
const SWAY: f32 = 0.06;

#[derive(Default)]
pub struct Level {
	up: Option<V3>,
	step: f32,
	lean: Option<V3>,
}

impl Level {
	/// The camera starts afresh (a cut, a film, another level).
	pub fn cut(&mut self) {
		*self = Self::default();
	}

	/// The camera's up. `body`: the up on a surface that turns gravity (None: gravity points straight down).
	pub fn up(&mut self, body: Option<V3>) -> V3 {
		let goal = body.unwrap_or(FLAT);
		let Some(was) = self.up else {
			self.up = Some(goal);
			return goal;
		};
		let gap = len3(cross3(was, goal)).fatan2(dot3(was, goal));
		if gap < 0.002 || (body.is_some() && gap <= OWN) {
			self.step = gap;
			self.up = Some(goal);
			return goal;
		}
		self.step = (gap * EASE).max(0.002).min(self.step + START).min(OWN);
		let up = turned(was, goal, self.step);
		self.up = Some(up);
		up
	}

	/// The feet moved so that the camera's point, `PIVOT` along `up`, is the middle of the leaning body.
	pub fn feet(&mut self, feet: V3, body: V3, up: V3) -> V3 {
		let goal = scale3(sub(body, up), PIVOT);
		let was = self.lean.unwrap_or(goal);
		let d = sub(goal, was);
		let l = len3(d);
		let now = if l > SWAY { add3(was, scale3(d, SWAY / l)) } else { goal };
		self.lean = Some(now);
		if now == [0.; 3] { feet } else { add3(feet, now) }
	}
}

/// `a` turned by `by` radians towards `b`.
fn turned(a: V3, b: V3, by: f32) -> V3 {
	let mut side = sub(b, scale3(a, dot3(a, b)));
	if len3(side) < 1e-3 {
		// Upside down: any way round is as short.
		let t = if a[0].abs() < 0.9 { [1., 0., 0.] } else { [0., 1., 0.] };
		side = sub(t, scale3(a, dot3(a, t)));
	}
	let side = scale3(side, 1. / len3(side));
	let v = add3(scale3(a, by.fcos()), scale3(side, by.fsin()));
	scale3(v, 1. / len3(v))
}
