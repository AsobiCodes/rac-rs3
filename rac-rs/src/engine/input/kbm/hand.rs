//! [b159 CONTROLS2] The memory between the keys and the pad: hold or toggle, the steering ramp, the interaction key and the keys held
//! while the situation changes. One `Hand` per stream of inputs (the window; scripted keys), one call per poll.
//!
//! - Toggle: a press switches the action on, the next one off (per option, `opts.rs`). A change of situation, a menu or a lost focus lets
//!   go of all; the throttle also lets go when the player presses the move-back key.
//! - Ramp: a steering key moves the stick over a short time instead of at once, so a vehicle does not twitch.
//! - Interact: a press takes what the game offers now, or offers within `REACH` s after the press; the button then stays down as long as the
//!   key (a held interaction works), whatever the prompt does. A key held from earlier never takes an offer that appears later.
//!   With the option Hold the key must be down for `HOLD` s first.
//! - A key held across a change of situation (or a menu opening / closing) whose meaning changes counts again after its release; a key that
//!   moves or steers in the new situation goes on. The Classic PC layout has one meaning per key, so there nothing waits; its menus keep the
//!   packs' own latch.

use super::binds::Binds;
use super::eval::{self, Ctx, Downs, Out};
use super::opts::{self, Opt};
use super::sit::{Axis, AxisOut, Offer, Sit, AXES};
use super::types::*;

/// Seconds after the press in which an offer still counts.
const REACH: f32 = 0.3;
/// Seconds the key must be down with the option Hold.
const HOLD: f32 = 0.35;

pub struct Hand {
	last: Option<(Sit, bool)>,
	stale: Vec<Input>,
	/// Per action: the key was down last poll / the toggle is on.
	prev: Downs,
	on: Downs,
	ramp: [f32; AXES],
	/// The interaction key: seconds since its press, the button taken.
	since: Option<f32>,
	bit: u16,
}

impl Default for Hand {
	fn default() -> Self {
		Hand::new()
	}
}

/// What an input does in a context: the rows it drives and the menu key it is.
fn meaning(t: &Table, b: &Binds, i: Input, ctx: &Ctx) -> (Vec<usize>, bool, bool) {
	let menu = ctx.menu.is_some() && eval::menu_keys(t, ctx.layout).any(|m| m.input.norm() == i);
	let rows: Vec<usize> = (0..t.actions.len().min(MAX_ACTIONS)).filter(|&a| b.0[a].contains(&Some(i)) && eval::active(&t.actions[a], ctx).0 && !menu).collect();
	let moves = rows.iter().any(|&a| matches!(t.actions[a].output, Output::Stick(..) | Output::Axis(..)));
	(rows, menu, moves)
}

fn toggled(k: Toggle) -> bool {
	match k {
		Toggle::None => false,
		Toggle::Aim => opts::get(Opt::HoldAim) == 1,
		Toggle::Crouch => opts::get(Opt::HoldCrouch) == 1,
		Toggle::Wheel => opts::get(Opt::HoldWheel) == 1,
		Toggle::Accel => opts::get(Opt::HoldAccel) == 1,
	}
}

/// One step of a ramp: `v` towards `to` (-1, 0, 1) with `attack` / `back` per second (infinite = at once).
pub fn ramp(v: f32, to: f32, attack: f32, back: f32, dt: f32) -> f32 {
	// Turning the other way first goes back through the centre at the faster of the two.
	let rate = if to == 0.0 { back } else if v * to < 0.0 { attack.max(back) } else { attack };
	let step = rate * dt;
	if !step.is_finite() || (to - v).abs() <= step { to } else { v + (to - v).signum() * step }
}

impl Hand {
	pub const fn new() -> Hand {
		Hand { last: None, stale: Vec::new(), prev: [false; MAX_ACTIONS], on: [false; MAX_ACTIONS], ramp: [0.0; AXES], since: None, bit: 0 }
	}

	/// The window lost the focus, a capture began: everything is let go.
	pub fn clear(&mut self) {
		*self = Hand::new();
	}

	/// A key bound to an action with this toggle is on now (the caller's own actions: the Aim).
	pub fn latched(&self, a: usize) -> bool {
		self.on.get(a).is_some_and(|&v| v)
	}

	pub fn field(&mut self, t: &Table, b: &Binds, held: &dyn Fn(Input) -> bool, ctx: &Ctx, dt: f32) -> Out {
		self.switch(t, b, held, ctx);
		self.stale.retain(|&i| i.is_down(held));
		let stale = std::mem::take(&mut self.stale);
		let live = |i: Input| held(i) && !stale.contains(&i.norm());
		let raw = eval::downs(t, b, &live, ctx);
		let mut d = raw;
		self.toggles(t, b, &live, &mut d);
		let bit = self.interact(t, &raw, ctx, dt);
		let mut ax = eval::axes(t, &d, ctx, opts::get(Opt::SwapStrafe) == 1);
		if ctx.play.sit == Sit::Drive && !opts::steer_keys() && opts::available(t, Opt::SteerWith) {
			ax[Axis::Steer as usize] = 0.0;
		}
		self.ramps(t, ctx, &mut ax, dt);
		let o = eval::compose(t, &d, &live, ctx, &ax, bit);
		self.prev = raw;
		self.stale = stale;
		o
	}

	/// The situation or the menu changed: what is held and now means something else waits for its release.
	fn switch(&mut self, t: &Table, b: &Binds, held: &dyn Fn(Input) -> bool, ctx: &Ctx) {
		let now = (ctx.play.sit, ctx.menu.is_some());
		let Some(was) = self.last.replace(now).filter(|w| *w != now) else { return };
		(self.on, self.ramp, self.since, self.bit) = ([false; MAX_ACTIONS], [0.0; AXES], None, 0);
		if ctx.layout == Layout::Classic {
			return;
		}
		let mut before = *ctx;
		before.play.sit = was.0;
		before.menu = was.1.then(MenuCtx::default);
		let mut seen: Vec<Input> = b.0.iter().flatten().flatten().copied().chain(eval::menu_keys(t, ctx.layout).map(|m| m.input.norm())).collect();
		seen.sort_unstable_by_key(|i| format!("{i:?}"));
		seen.dedup();
		for i in seen.into_iter().filter(|i| i.is_down(held)) {
			let (old, new) = (meaning(t, b, i, &before), meaning(t, b, i, ctx));
			// The same keys of the menu layer stay the same between two screens; a move key moves on.
			if (old.0 != new.0 || old.1 != new.1) && !new.2 && !self.stale.contains(&i) {
				self.stale.push(i);
			}
		}
	}

	fn toggles(&mut self, t: &Table, b: &Binds, held: &dyn Fn(Input) -> bool, d: &mut Downs) {
		let back = t.index("back").is_some_and(|a| b.0[a].iter().flatten().any(|i| i.is_down(held)));
		for (a, def) in t.actions.iter().enumerate().take(MAX_ACTIONS) {
			if def.toggle == Toggle::None {
				continue;
			}
			if !toggled(def.toggle) {
				self.on[a] = false;
				continue;
			}
			if d[a] && !self.prev[a] {
				self.on[a] = !self.on[a];
			}
			if def.toggle == Toggle::Accel && back {
				self.on[a] = false;
			}
			d[a] = self.on[a];
		}
	}

	/// The button the Interact key holds down now (0 = none).
	pub fn interact_bit(&self) -> u16 {
		self.bit
	}

	fn interact(&mut self, t: &Table, raw: &Downs, ctx: &Ctx, dt: f32) -> u16 {
		let down = t.actions.iter().enumerate().take(MAX_ACTIONS).any(|(a, def)| def.output == Output::Interact && raw[a]);
		if !down {
			(self.since, self.bit) = (None, 0);
			return 0;
		}
		let s = self.since.map_or(0.0, |s| s + dt);
		self.since = Some(s);
		if self.bit == 0 {
			let hold = opts::get(Opt::InteractHold) == 1;
			if if hold { s >= HOLD } else { s <= REACH } {
				self.bit = eval::offered(t, ctx.play.offer);
			}
			if hold && self.bit == 0 && ctx.play.offer == Offer::Nothing && s > HOLD + REACH {
				// Nothing was there: the hold is over until the next press.
				self.since = Some(f32::MIN);
			}
		}
		self.bit
	}

	fn ramps(&mut self, t: &Table, ctx: &Ctx, ax: &mut [f32; AXES], dt: f32) {
		let (attack, back) = opts::ramp_rates();
		for x in [Axis::Steer, Axis::Climb] {
			let i = x as usize;
			if matches!(t.axis(ctx.play.sit, x), Some(AxisOut::Stick { .. } | AxisOut::Heading { .. })) {
				self.ramp[i] = ramp(self.ramp[i], ax[i], attack, back, dt.clamp(0.0, 0.1));
				ax[i] = self.ramp[i];
			}
		}
	}
}
