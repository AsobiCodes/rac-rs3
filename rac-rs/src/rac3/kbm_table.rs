//! [PC] R&C3's keyboard + mouse table. [b159 CONTROLS2] The rows are what the player DOES, each with the situations it works in
//! (`sits`: on foot, Turboslider, Hovership, turret, Giant Clank, Clank) and its keys in the three layouts (Modern, Classic PC,
//! Left-handed). The engine (`engine/input/kbm`) finds the PS2 button at the last step.
//!
//! - Turboslider: Cross held = accelerate, Square held = brake / reverse, left stick sideways = steer, L1 = power slide / boost, Circle or
//!   R1 = fire, Triangle = get out. It has no jump and no second weapon: no such rows.
//! - Hovership: left stick = move, right stick = aim, L1 (or Cross) = up, L2 (or Square) = down, Circle or R1 = fire, Triangle = get out.
//! - Turret: both sticks aim, Circle = fire, L1 = zoom, Triangle = get out.
//! - On foot (the game's own help texts): Cross jump, Square wrench, Circle fire, Triangle quick select, R1 crouch (tapped twice = Charge
//!   Boots), L2 / R2 strafe, L1 first-person look. L3 / R3 / Select have no text.
//!
//! Classic PC = exactly the keys until build 158: Space jump, F wrench, left button / G fire, T / middle button Quick Select, C look, WASD,
//! X / Z / E / Q camera, arrows d-pad, Esc / Enter pause, M select, 1..8 / wheel / Tab weapons, right button R2.
//!
//! The Menu layer: arrows / WASD step, Enter / Space confirm, Esc / Backspace / right button back, Q / E = L1 / R1, left button
//! confirms, the wheel steps. The engine adds F = confirm, R = Square, G = Circle, except in Classic PC, where Square / Circle stay on F / G.
//! A key held while a menu opens or closes counts again after its release.
use rac_engine::input::kbm::rows::{self, k, m, wh};
use rac_engine::input::kbm::sit::{CLANK, DRIVE, FLY, TURRET};
use rac_engine::input::kbm::{ActionDef, Axis, AxisMap, AxisOut, Input, MenuKey, MenuOut, Mouse, Output, Sits, Table, Wheel};
use winit::keyboard::KeyCode as K;

const fn mk(input: Input, out: MenuOut, unless_sticks: bool, stick_shadow: bool) -> MenuKey {
	MenuKey { input, out, unless_sticks, stick_shadow }
}
const fn key(k: K) -> Input {
	Input::Key(k)
}

pub static MENU: [MenuKey; 18] = [
	mk(key(K::Space), MenuOut::Confirm, false, false),
	mk(key(K::Enter), MenuOut::Confirm, false, false),
	mk(key(K::Escape), MenuOut::Back, false, false),
	mk(key(K::Backspace), MenuOut::Back, false, false),
	mk(key(K::KeyQ), MenuOut::Pad(4), false, true),
	mk(key(K::KeyE), MenuOut::Pad(8), false, true),
	mk(key(K::ArrowUp), MenuOut::Pad(0x1000), false, false),
	mk(key(K::ArrowDown), MenuOut::Pad(0x4000), false, false),
	mk(key(K::ArrowLeft), MenuOut::Pad(0x8000), false, false),
	mk(key(K::ArrowRight), MenuOut::Pad(0x2000), false, false),
	mk(key(K::KeyW), MenuOut::Pad(0x1000), true, false),
	mk(key(K::KeyS), MenuOut::Pad(0x4000), true, false),
	mk(key(K::KeyA), MenuOut::Pad(0x8000), true, false),
	mk(key(K::KeyD), MenuOut::Pad(0x2000), true, false),
	mk(Input::Mouse(Mouse::Left), MenuOut::Alt, false, false),
	mk(Input::Mouse(Mouse::Right), MenuOut::Back, false, false),
	mk(Input::Wheel(Wheel::Up), MenuOut::Pad(0x1000), false, false),
	mk(Input::Wheel(Wheel::Down), MenuOut::Pad(0x4000), false, false),
];

/// Ratchet, Giant Clank and Clank walk with the same buttons.
const WALK: Sits = rows::LEGS;
const N: Option<Input> = None;

/// The engine's standard rows (`kbm::rows`) with R&C3's buttons. The ids that existed until build 158 stay ("r1" = crouch, "strafe" = aim,
/// "select" = map: the `kbm=` / `gamepad=` files).
pub static ACTIONS: [ActionDef; 58] = [
	// ---- on two legs
	rows::FORWARD.on(WALK | TURRET | FLY),
	rows::BACKWARD.on(WALK | TURRET | FLY),
	rows::LEFT.on(WALK | TURRET | FLY),
	rows::RIGHT.on(WALK | TURRET | FLY),
	rows::JUMP.pad(0),
	rows::CROUCH.id("r1").pad(5),
	rows::DASH,
	rows::INTERACT,
	rows::WRENCH.pad(2),
	rows::MAP.id("select").pad(7),
	rows::PAUSE.pad(6),
	rows::FIRE.pad(1),
	rows::AIM.id("strafe").on(WALK).out(Output::Pad(2)),
	rows::QUICK_SELECT.pad(3),
	rows::LAST_WEAPON.classic(k(K::Tab), N),
	rows::NEXT_WEAPON.classic(wh(Wheel::Down), N),
	rows::PREV_WEAPON.classic(wh(Wheel::Up), N),
	rows::WEAPON[0].classic(k(K::Digit1), N),
	rows::WEAPON[1].classic(k(K::Digit2), N),
	rows::WEAPON[2].classic(k(K::Digit3), N),
	rows::WEAPON[3].classic(k(K::Digit4), N),
	rows::WEAPON[4].classic(k(K::Digit5), N),
	rows::WEAPON[5].classic(k(K::Digit6), N),
	rows::WEAPON[6].classic(k(K::Digit7), N),
	rows::WEAPON[7].classic(k(K::Digit8), N),
	rows::LOOK.pad(4),
	// The arrows are the d-pad here (the talks with the Tyhrranoids ask for it), so the camera keys are X / Z.
	rows::CAMERA_UP.modern(k(K::KeyX), N).left(k(K::KeyW), N),
	rows::CAMERA_DOWN.modern(k(K::KeyZ), N).left(k(K::KeyS), N),
	rows::CAMERA_LEFT.modern(N, N).left(k(K::KeyA), N),
	rows::CAMERA_RIGHT.modern(N, N).left(k(K::KeyD), N),
	rows::DPAD_UP.modern(k(K::ArrowUp), N).left(k(K::KeyI), N),
	rows::DPAD_DOWN.modern(k(K::ArrowDown), N).left(k(K::KeyK), N),
	rows::DPAD_LEFT.modern(k(K::ArrowLeft), N).left(k(K::KeyJ), N),
	rows::DPAD_RIGHT.modern(k(K::ArrowRight), N).left(k(K::KeyL), N),
	rows::row("l2", rows::G_OTHER, WALK, Output::Pad(1), ["Strafe (L2)", "Pas latéral (L2)", "Seitwärts (L2)", "Lateral (L2)", "Laterale (L2)"], N, N).classic(k(K::KeyV), N).pad(14),
	rows::row("r2", rows::G_OTHER, WALK, Output::Pad(2), ["Strafe (R2)", "Pas latéral (R2)", "Seitwärts (R2)", "Lateral (R2)", "Laterale (R2)"], N, N).classic(k(K::KeyB), N).pad(15),
	rows::L3,
	rows::R3,
	// ---- Turboslider: L1 with the gas = power slide and boost
	rows::DRIVE_ACCEL,
	rows::DRIVE_BRAKE,
	rows::DRIVE_LEFT,
	rows::DRIVE_RIGHT,
	rows::DRIVE_DRIFT.modern(k(K::ControlLeft), k(K::ShiftLeft)).left(k(K::ControlRight), N),
	rows::DRIVE_FIRE,
	rows::DRIVE_LEAVE,
	// ---- Hovership
	rows::FLY_UP,
	rows::FLY_DOWN.left(k(K::ControlRight), N),
	rows::FLY_FIRE.out(Output::Pad(0x20)),
	rows::FLY_LEAVE,
	// ---- turret
	rows::TURRET_FIRE,
	rows::row("turret_zoom", rows::G_CAMERA, TURRET, Output::Pad(4), ["Zoom", "Zoom", "Zoom", "Zoom", "Zoom"], m(Mouse::Right), k(K::KeyV)).left(m(Mouse::Right), N),
	rows::TURRET_LEAVE,
	// ---- Giant Clank, Clank: Square, Circle and Triangle by the rows of the other games [I: their names here]
	rows::GIANT_PUNCH,
	rows::GIANT_MISSILES,
	rows::GIANT_BOMB,
	rows::CLANK_ATTACK,
	rows::row("clank_circle", rows::G_WEAPON, CLANK, Output::Pad(0x20), ["Second action", "Deuxième action", "Zweite Aktion", "Segunda acción", "Seconda azione"], k(K::KeyR), N).left(k(K::Numpad3), N),
	rows::CLANK_ORDERS,
];

/// The bytes round the centre the game ignores (mouse_look.rs `DEAD`: measured on the right stick [C], the left one taken as equal [I]).
pub const STICK_DEAD: u8 = 48;

static AXES: [AxisMap; 3] = [
	AxisMap { sits: DRIVE, axis: Axis::Throttle, out: AxisOut::Buttons { neg: 0x80, pos: 0x40 } },
	AxisMap { sits: DRIVE, axis: Axis::Steer, out: AxisOut::Stick { index: 2, sign: 1, dead: STICK_DEAD } },
	// L1 / L2 and not Cross / Square: the same climb [C], and Cross <-> Circle (button_swap.rs) cannot turn it into fire.
	AxisMap { sits: FLY, axis: Axis::Climb, out: AxisOut::Buttons { neg: 1, pos: 4 } },
];

/// R&C3's table (`pack_bind.rs` `kbm`). Every known interaction but the talks is Triangle, so that is the fallback.
pub static TABLE: Table = Table { actions: &ACTIONS, menu: &MENU, axes: &AXES, interact_fallback: 0x10 };

/// The menu latch of the Classic PC layout; in the others the engine's `Hand` does it.
pub(crate) type Latch = rac_engine::input::kbm::menu_latch::KeyLatch<true>;

#[cfg(test)]
mod tests {
	use super::*;
	use rac_engine::input::kbm::{eval, Binds, Ctx, Layout, MenuCtx, Offer, Out, Play, Sit};

	fn run(held: &[Input], menu: Option<MenuCtx>, sit: Sit, offer: Offer) -> Out {
		let ctx = Ctx { menu, play: Play { sit, offer, steer_ad: false }, layout: Layout::Modern };
		eval(&TABLE, &Binds::defaults(&TABLE), &|i| held.contains(&i), &ctx)
	}

	fn buttons(k: K, sit: Sit) -> u16 {
		run(&[key(k)], None, sit, Offer::Nothing).buttons
	}

	const PAUSE: MenuCtx = MenuCtx { confirm: 0x40, back: 0x10, alt: 0x40, sticks: false };

	#[test]
	fn the_ids_are_unique_and_the_old_ones_are_all_there() {
		let mut ids: Vec<_> = ACTIONS.iter().map(|a| a.id).collect();
		for id in ["jump", "wrench", "fire", "quick_select", "look", "r1", "l2", "r2", "l3", "r3", "pause", "select", "up", "down", "left", "right", "forward", "back",
			"strafe_left", "strafe_right", "camera_up", "camera_down", "camera_left", "camera_right", "next_weapon", "prev_weapon", "last_weapon", "strafe"] {
			assert!(ids.contains(&id), "{id}");
		}
		ids.sort();
		ids.dedup();
		assert_eq!(ids.len(), ACTIONS.len());
		assert_eq!(ACTIONS.iter().filter(|a| a.keep_one).map(|a| a.id).collect::<Vec<_>>(), ["pause"]);
		// Every PS2 button has a controller row: the pad layout is the PS2 one.
		for bit in [0x40u16, 0x80, 0x20, 0x10, 4, 8, 1, 2, 0x200, 0x400, 0x800, 0x100, 0x1000, 0x4000, 0x8000, 0x2000] {
			assert_eq!(ACTIONS.iter().filter(|a| a.pad_ok && a.output == Output::Pad(bit)).count(), 1, "pad bit {bit:#x}");
		}
	}

	#[test]
	fn no_key_does_two_things_in_one_situation() {
		for layout in [0, 2] {
			for sit in rac_engine::input::kbm::sit::ORDER {
				let mut seen: Vec<(Input, &str)> = vec![];
				for a in ACTIONS.iter().filter(|a| a.sits & sit.bit() != 0) {
					for i in a.keys[layout].into_iter().flatten() {
						assert!(!seen.iter().any(|x| x.0 == i), "layout {layout}, {sit:?}: {i:?} on {} and {:?}", a.id, seen.iter().find(|x| x.0 == i));
						seen.push((i, a.id));
					}
				}
			}
		}
	}

	#[test]
	fn classic_pc_is_the_table_until_build_158() {
		let b = Binds::of(&TABLE, Layout::Classic);
		let ctx = |sit| Ctx { menu: None, play: Play { sit, offer: Offer::Nothing, steer_ad: false }, layout: Layout::Classic };
		// Driving too: the old keys work everywhere.
		for sit in [Sit::Foot, Sit::Drive, Sit::Fly, Sit::Turret, Sit::Clank, Sit::Giant] {
			for (key, bit) in [(K::Space, 0x40u16), (K::KeyF, 0x80), (K::KeyG, 0x20), (K::KeyT, 0x10), (K::KeyC, 4), (K::ControlLeft, 8), (K::KeyV, 1), (K::KeyB, 2),
				(K::ShiftLeft, 0x200), (K::KeyR, 0x400), (K::Escape, 0x800), (K::Enter, 0x800), (K::KeyM, 0x100), (K::ArrowUp, 0x1000), (K::ArrowLeft, 0x8000)] {
				assert_eq!(eval(&TABLE, &b, &|i| i == Input::Key(key), &ctx(sit)).buttons, bit, "{sit:?} {key:?}");
			}
			assert!(eval(&TABLE, &b, &|i| i == Input::Key(K::KeyW), &ctx(sit)).sticks[3] < 0x80);
			assert_eq!(eval(&TABLE, &b, &|i| i == Input::Mouse(Mouse::Right), &ctx(sit)).buttons, 2);
		}
	}

	#[test]
	fn on_foot() {
		assert_eq!(buttons(K::Space, Sit::Foot), 0x40);
		assert_eq!(buttons(K::KeyE, Sit::Foot), 0x80);
		assert_eq!(buttons(K::Tab, Sit::Foot), 0x10);
		assert_eq!(run(&[Input::Mouse(Mouse::Left)], None, Sit::Foot, Offer::Nothing).buttons, 0x20);
		assert_eq!(run(&[Input::Mouse(Mouse::Right)], None, Sit::Foot, Offer::Nothing).buttons, 2);
		assert_eq!(run(&[], None, Sit::Foot, Offer::Nothing).buttons, 0);
	}

	#[test]
	fn interact_presses_what_the_game_offers_and_never_opens_quick_select() {
		let f = [key(K::KeyF)];
		assert_eq!(run(&f, None, Sit::Foot, Offer::Nothing).buttons, 0);
		assert_eq!(run(&f, None, Sit::Foot, Offer::Button(0x10)).buttons, 0x10, "a vendor");
		assert_eq!(run(&f, None, Sit::Foot, Offer::Button(0x40)).buttons, 0x40, "a talk");
		for sit in [Sit::Drive, Sit::Fly, Sit::Turret] {
			assert_eq!(run(&f, None, sit, Offer::Nothing).buttons, 0x10, "get out");
		}
	}

	#[test]
	fn the_turboslider_drives_with_w_and_s_and_not_with_space() {
		assert_eq!(buttons(K::KeyW, Sit::Drive), 0x40);
		assert_eq!(buttons(K::KeyS, Sit::Drive), 0x80);
		assert_eq!(buttons(K::ControlLeft, Sit::Drive), 4);
		assert_eq!(buttons(K::Space, Sit::Drive), 0);
		assert!(run(&[key(K::KeyA)], None, Sit::Drive, Offer::Nothing).sticks[2] < 0x80);
		assert!(run(&[key(K::KeyD)], None, Sit::Drive, Offer::Nothing).sticks[2] > 0x80);
	}

	#[test]
	fn the_hovership_climbs_and_the_turret_zooms() {
		assert_eq!(buttons(K::Space, Sit::Fly), 4);
		assert_eq!(buttons(K::ControlLeft, Sit::Fly), 1);
		assert!(run(&[key(K::KeyW)], None, Sit::Fly, Offer::Nothing).sticks[3] < 0x80);
		assert_eq!(run(&[Input::Mouse(Mouse::Right)], None, Sit::Turret, Offer::Nothing).buttons, 4);
	}

	#[test]
	fn the_menu_layer() {
		let m = |i| run(&[i], Some(PAUSE), Sit::Foot, Offer::Nothing).buttons;
		assert_eq!(m(key(K::Enter)), 0x40);
		assert_eq!(m(key(K::Escape)), 0x10);
		assert_eq!(m(key(K::KeyW)), 0x1000);
		assert_eq!(m(key(K::KeyE)), 8, "a tab, not the wrench");
		assert_eq!(m(key(K::KeyR)), 0x80);
		assert_eq!(m(key(K::KeyG)), 0x20);
		assert_eq!(m(Input::Mouse(Mouse::Right)), 0x10);
		assert_eq!(m(Input::Wheel(Wheel::Down)), 0x4000);
	}
}
