//! [b159 CONTROLS2] The key a prompt names: the text says a PS2 button, the player needs the key that DOES it in the situation he is in. A
//! prompt that is the game's offer (`Offer`) names the Interact key.
use super::eval::{active, Ctx};
use super::names::short_name;
use super::sit::{self, Axis, AxisOut, Play, Sit};
use super::types::*;
use super::{live, Binds};
use std::sync::RwLock;

/// Pad bits whose job another button has too (`from`, `same as`): named when nothing is bound to `from` itself (the games crouch on R1 and
/// R2, look on L1 and L2).
static ALIAS: RwLock<&'static [(u16, u16)]> = RwLock::new(&[]);

pub fn set_alias(a: &'static [(u16, u16)]) {
	if let Ok(mut g) = ALIAS.write() {
		*g = a;
	}
}

/// Whether row `a` presses pad bit `bit` in situation `s`.
fn presses(t: &Table, a: &ActionDef, bit: u16, s: Sit) -> bool {
	match a.output {
		Output::Pad(p) => p == bit,
		Output::Axis(x, dir) => match t.axis(s, x) {
			Some(AxisOut::Buttons { neg, pos }) => bit == if dir > 0 { pos } else { neg },
			_ => false,
		},
		_ => false,
	}
}

fn first(b: &Binds, a: usize) -> Option<Input> {
	b.0.get(a)?.iter().flatten().next().copied()
}

/// The input that presses `bit` in situation `s` (pure).
pub fn key_of(t: &Table, b: &Binds, l: Layout, bit: u16, s: Sit, interaction: bool) -> Option<Input> {
	let n = t.actions.len().min(MAX_ACTIONS);
	if interaction {
		if let Some(i) = (0..n).filter(|&a| t.actions[a].output == Output::Interact).find_map(|a| first(b, a)) {
			return Some(i);
		}
	}
	let ctx = Ctx { menu: None, play: Play { sit: s, ..Default::default() }, layout: l };
	let one = |bit: u16| {
		let hit = |own: bool| (0..n).filter(|&a| presses(t, &t.actions[a], bit, s) && (active(&t.actions[a], &ctx) == (true, own))).find_map(|a| first(b, a));
		// The situation's own row, a row it shares with walking, else the key on foot.
		hit(true).or_else(|| hit(false)).or_else(|| (0..n).filter(|&a| t.actions[a].sits & sit::FOOT != 0 && t.actions[a].output == Output::Pad(bit)).find_map(|a| first(b, a)))
	};
	one(bit).or_else(|| {
		let alias = *ALIAS.read().unwrap_or_else(|e| e.into_inner());
		alias.iter().filter(|x| x.0 == bit).find_map(|x| one(x.1))
	})
}

/// The name of the key that presses pad bit `bit` in situation `s`; `interaction` = the text is the prompt of what the game offers now.
/// None = no key does it.
pub fn key_name(bit: u16, s: Sit, interaction: bool) -> Option<String> {
	key_of(live::table(), &live::binds(), live::layout(), bit, s, interaction).map(short_name)
}

/// The key of the engine's menu layer that presses pad bit `bit` in a menu (E for R1, R for Square ...); None in a menu that has none for it.
pub fn menu_key_name(bit: u16) -> Option<String> {
	super::eval::menu_keys(live::table(), live::layout()).find(|k| k.out == MenuOut::Pad(bit) && matches!(k.input, Input::Key(_))).map(|k| short_name(k.input))
}

/// The name of a stick in situation `s`: the four keys that move it ("WASD"), "Arrows", or "Mouse" for the steering of a ship.
pub fn stick_name_in(left: bool, s: Sit) -> String {
	let (t, b, l) = (live::table(), live::binds(), live::layout());
	stick_of(t, &b, l, left, s)
}

pub(super) fn stick_of(t: &Table, b: &Binds, l: Layout, left: bool, s: Sit) -> String {
	const NONE: &str = "None";
	let classic = l == Layout::Classic;
	if left && !classic {
		if s == Sit::Fly && t.axis(s, Axis::Steer).is_some() {
			return "Mouse".to_string();
		}
		if s == Sit::Drive && t.axis(s, Axis::Steer).is_some() {
			let two: Vec<String> = [-1i8, 1].iter().filter_map(|&d| t.actions.iter().position(|a| a.output == Output::Axis(Axis::Steer, d) && a.sits & sit::DRIVE != 0)).filter_map(|a| first(b, a)).map(short_name).collect();
			if two.len() == 2 {
				return two.join("/");
			}
		}
	}
	let ids = if left { ["forward", "strafe_left", "back", "strafe_right"] } else { ["camera_up", "camera_left", "camera_down", "camera_right"] };
	let acts: Vec<usize> = ids.iter().filter_map(|i| t.index(i)).collect();
	if acts.len() != 4 {
		return NONE.to_string();
	}
	use winit::keyboard::KeyCode as K;
	let arrows = [K::ArrowUp, K::ArrowLeft, K::ArrowDown, K::ArrowRight];
	if acts.iter().zip(arrows).all(|(&a, k)| first(b, a) == Some(Input::Key(k))) {
		return "Arrows".to_string();
	}
	let d = Binds::of(t, l);
	let default = acts.iter().all(|&a| b.0[a] == d.0[a]);
	let n = |i: usize| first(b, acts[i]).map_or_else(|| NONE.to_string(), short_name);
	match (default, left) {
		(true, true) => [0, 1, 2, 3].map(n).concat(),
		(true, false) if classic => [3, 1, 2, 0].map(n).join("/"),
		_ => [0, 1, 2, 3].map(n).join("/"),
	}
}
