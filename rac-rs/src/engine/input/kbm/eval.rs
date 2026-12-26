//! Evaluation: held inputs -> pad buttons, sticks and PC actions. Two steps: which actions are down (`downs`: situation, layout, menu
//! keys), then what they give (`compose`). `Hand` (hand.rs) puts its memory (toggles, ramps, interact) between the two; `eval` is both
//! steps without memory.
//!
//! Which rows work [b159 CONTROLS2]: Modern / Left-handed: the rows of the situation. Classic PC: the rows on foot in EVERY situation
//! (the keys mean PS2 buttons there, as until build 158) plus the situation's own rows, which take their keys first.

use super::binds::Binds;
use super::sit::{self, Axis, AxisOut, Offer, Play, Sit, AXES};
use super::types::*;
use winit::keyboard::KeyCode as K;

/// What is active this field.
#[derive(Clone, Copy, Default, Debug)]
pub struct Ctx {
	/// A menu screen is up: the Menu layer is on.
	pub menu: Option<MenuCtx>,
	pub play: Play,
	pub layout: Layout,
}

impl Ctx {
	/// The state of play and the layout in force now.
	pub fn live(menu: Option<MenuCtx>) -> Ctx {
		Ctx { menu, play: sit::play(), layout: super::live::layout() }
	}

	/// The keys as they were until build 158 (tests, the movies' own small poll).
	pub fn classic(menu: Option<MenuCtx>) -> Ctx {
		Ctx { menu, play: Play::default(), layout: Layout::Classic }
	}

	/// The situation whose rows work (a menu over a vehicle uses the rows on foot, as every menu).
	pub fn sit(&self) -> Sit {
		if self.menu.is_some() { Sit::Foot } else { self.play.sit }
	}
}

/// The result: pad buttons, sticks `[rx, ry, lx, ly]` and the bits of the PC actions held (bit `1 << id`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Out {
	pub buttons: u16,
	pub sticks: [u8; 4],
	pub pc: u32,
}

/// Which actions are down.
pub type Downs = [bool; MAX_ACTIONS];

/// The menu keys the engine adds to a pack's layer in the Modern and Left-handed layouts: F confirms (it is the interaction key), R and G are
/// Square and Circle (their keys on foot mean other things in a menu), Tab presses nothing unless the pack gave it a job.
const EXTRA: [(K, MenuOut); 4] = [(K::KeyF, MenuOut::Confirm), (K::KeyR, MenuOut::Pad(0x80)), (K::KeyG, MenuOut::Pad(0x20)), (K::Tab, MenuOut::None)];

/// The menu layer in force.
pub(super) fn menu_keys<'a>(t: &'a Table, layout: Layout) -> impl Iterator<Item = MenuKey> + 'a {
	let extra = EXTRA.iter().filter(move |e| layout != Layout::Classic && !t.menu.iter().any(|m| m.input == Input::Key(e.0)));
	t.menu.iter().copied().chain(extra.map(|e| MenuKey { input: Input::Key(e.0), out: e.1, unless_sticks: false, stick_shadow: false }))
}

/// Whether row `a` works in this context, and whether it is one of the situation's own rows.
pub(super) fn active(a: &ActionDef, ctx: &Ctx) -> (bool, bool) {
	let here = a.sits & ctx.sit().bit() != 0;
	let foot = a.sits & sit::FOOT != 0;
	(here || (ctx.layout == Layout::Classic && foot), here && !foot)
}

/// The actions whose key is down.
pub fn downs(t: &Table, binds: &Binds, held: &dyn Fn(Input) -> bool, ctx: &Ctx) -> Downs {
	let n = t.actions.len().min(MAX_ACTIONS);
	let bound = |a: usize| binds.0[a].iter().flatten().copied();
	// Shadows: the inputs the menu (or, in the Classic layout, the situation's own rows) takes. `stick_shadow` is the smaller set for the sticks.
	let (mut shadow, mut stick_shadow): (Vec<Input>, Vec<Input>) = (Vec::new(), Vec::new());
	if ctx.menu.is_some() {
		for m in menu_keys(t, ctx.layout) {
			shadow.push(m.input.norm());
			if m.stick_shadow {
				stick_shadow.push(m.input.norm());
			}
		}
	} else if ctx.layout == Layout::Classic {
		for a in (0..n).filter(|&a| active(&t.actions[a], ctx).1) {
			shadow.extend(bound(a));
		}
		stick_shadow.clone_from(&shadow);
	}
	let mut d = [false; MAX_ACTIONS];
	for a in 0..n {
		let def = &t.actions[a];
		let (on, own) = active(def, ctx);
		let stick = matches!(def.output, Output::Stick(..));
		// The stick keys of a menu that is not steered by the stick, the axes and the interaction do nothing there.
		if !on || ctx.menu.is_some_and(|m| (stick && !m.sticks) || matches!(def.output, Output::Axis(..) | Output::Interact)) {
			continue;
		}
		let sh = if stick { &stick_shadow } else { &shadow };
		// A menu that is steered by the sticks (the galactic maps) has fixed stick keys: WASD and Z / X, whatever the layout.
		let fixed = stick && ctx.menu.is_some() && ctx.layout != Layout::Classic;
		// A wheel notch on a weapon action is counted by `weapons::notch`, once per notch: its tap must not press the action again.
		let notch = matches!(def.output, Output::Pc(id) if pc::W_BITS >> (id & 31) & 1 != 0);
		let hit = |i: Input| (own || !sh.contains(&i)) && !(notch && matches!(i, Input::Wheel(_))) && i.is_down(held);
		d[a] = if fixed { def.keys[Layout::Classic as usize].into_iter().flatten().any(hit) } else { bound(a).any(hit) };
	}
	d
}

/// The named axes of the actions down, -1 / 0 / 1 each. `swap`: strafe and steer change places (the option, in flight).
pub fn axes(t: &Table, d: &Downs, ctx: &Ctx, swap: bool) -> [f32; AXES] {
	let mut v = [0i32; AXES];
	for (_, def) in t.actions.iter().enumerate().take(MAX_ACTIONS).filter(|(a, _)| d[*a]) {
		if let Output::Axis(x, dir) = def.output {
			v[x as usize] += dir as i32;
		}
	}
	let (st, sf) = (Axis::Steer as usize, Axis::Strafe as usize);
	if ctx.play.steer_ad || (ctx.play.sit == Sit::Fly && t.axis(Sit::Fly, Axis::Strafe).is_none()) {
		v[st] += std::mem::take(&mut v[sf]);
	} else if swap && ctx.play.sit == Sit::Fly {
		v.swap(st, sf);
	}
	v.map(|x| x.clamp(-1, 1) as f32)
}

/// The byte offset of a stick pushed `v` (-1..1) past the `dead` bytes a game ignores.
pub fn stick_offset(v: f32, dead: u8) -> i32 {
	if v.abs() < 0.004 {
		return 0;
	}
	let off = dead as f32 + v.abs().min(1.0) * (127.0 - dead as f32);
	v.signum() as i32 * off.round() as i32
}

/// What the actions down give. `ax`: the axes (`axes`, after a ramp); `interact`: the button the interaction presses.
pub fn compose(t: &Table, d: &Downs, held: &dyn Fn(Input) -> bool, ctx: &Ctx, ax: &[f32; AXES], interact: u16) -> Out {
	let (mut buttons, mut pc, mut st) = (0u16, 0u32, [0i32; 4]);
	for (a, def) in t.actions.iter().enumerate().take(MAX_ACTIONS) {
		if !d[a] {
			continue;
		}
		match def.output {
			Output::Pad(bit) => buttons |= bit,
			Output::Stick(axis, dir) => st[axis as usize & 3] += dir as i32 * 0x7f,
			Output::Pc(id) => pc |= 1 << (id & 31),
			Output::Interact => buttons |= interact,
			Output::Axis(..) => {}
		}
	}
	if ctx.menu.is_none() {
		for m in t.axes.iter().filter(|m| m.sits & ctx.play.sit.bit() != 0) {
			let v = ax[m.axis as usize];
			if v == 0.0 {
				continue;
			}
			match m.out {
				AxisOut::Stick { index, sign, dead } => st[index as usize & 3] += sign as i32 * stick_offset(v, dead),
				AxisOut::Heading { dead } => {
					st[2] += stick_offset(v, dead);
					if st[3] == 0 {
						st[3] = -stick_offset((1.0 - v * v).max(0.0).sqrt(), dead);
					}
				}
				AxisOut::Buttons { neg, pos } => buttons |= if v > 0.5 { pos } else if v < -0.5 { neg } else { 0 },
			}
		}
	}
	if let Some(m) = ctx.menu {
		for k in menu_keys(t, ctx.layout) {
			if (k.unless_sticks && m.sticks) || !k.input.is_down(held) {
				continue;
			}
			buttons |= match k.out {
				MenuOut::None => 0,
				MenuOut::Pad(b) => b,
				MenuOut::Confirm => m.confirm,
				MenuOut::Back => m.back,
				MenuOut::Alt => m.alt,
			};
		}
	}
	Out { buttons, sticks: st.map(|d| (0x80 + d).clamp(0, 0xff) as u8), pc }
}

/// The button an interaction presses now.
pub(super) fn offered(t: &Table, o: Offer) -> u16 {
	match o {
		Offer::Unknown => t.interact_fallback,
		Offer::Nothing => 0,
		Offer::Button(b) => b,
	}
}

/// Evaluates `binds` under `table` without memory. `held` says whether an input is down (taps and mouse state are the host's business).
pub fn eval(t: &Table, binds: &Binds, held: &dyn Fn(Input) -> bool, ctx: &Ctx) -> Out {
	let d = downs(t, binds, held, ctx);
	let ax = axes(t, &d, ctx, false);
	compose(t, &d, held, ctx, &ax, offered(t, ctx.play.offer))
}
