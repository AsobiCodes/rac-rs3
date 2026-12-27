//! [PC] [b20 K] The keyboard's Menu layer in R&C3's retail screens (R&C1 `retail/menu_keys.rs`, R&C2 `pc_input::menu_ctx`): while
//! the game shows a frozen retail screen (the pause pages, a vendor: `Frame::frozen`) and no PC page is up, Enter / Space confirm
//! (Cross), Esc / Backspace / the right mouse button go back (Triangle), arrows / WASD / the wheel move the selection (d-pad), Q / E
//! change tabs (branch_keys.rs), a left click is Cross (`kbm_table::MENU`). Outside them the keys are the play keys again.
//!
//! Retail [C, runs m16_* (`our notes`: hint bar "X SELECT" / "Triangle BACK") and k20_p1 (Start opens the pause root,
//! Triangle at field 60 closes it: play again by field 87)]: Cross confirms and Triangle goes back on every pause page, also on the
//! root, so one context serves them all. The vendor [I]: Cross buys, Triangle leaves (R&C2's). The left stick is not handed the
//! WASD keys in a menu (`sticks: false`: they press the d-pad). A menu screen the host or the modern menus draw passes its own
//! context (`input::poll_std`'s `menu`), which wins.
//!
//! [b22 K] The emulated picture (`-Picture gs`, F1) never sets the frozen flag (game.rs `grab` is only handed to overlay fields:
//! b21 F item 3), so the layer also follows the game's own pause page stack (`pause_stack.rs`: its top slot is not 0 from the
//! opener to the closer [C b21 M]), read once per field by the game thread (`field`). Vendors still need the frozen flag.
use rac_engine::input::kbm::{Binds, Input, Layout, MenuCtx, Table};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use winit::keyboard::KeyCode;

/// A pause page is on the game's page stack (newest field).
static PAUSED: AtomicBool = AtomicBool::new(false);
/// [0.6.2 J] The game's shop is open or a box of the game waits for an answer, whoever draws it. Without this the menu keys were there only
/// while our own page or a frozen picture was up: a shop page of the game's got the play keys, Esc was Start and nothing left it.
static ASKS: AtomicBool = AtomicBool::new(false);
/// The shop is open or a box waits for an answer.
pub fn asks() -> bool { ASKS.load(Ordering::Relaxed) }
static STACK: Mutex<Option<crate::pause_root::stack::Finder>> = Mutex::new(None);

/// Game thread, once per field (weapon_keys.rs `step`): is a pause page on the stack?
pub fn field(ram: &[u8], field: u64) {
	let mut g = STACK.lock().unwrap_or_else(|e| e.into_inner());
	let top = g.get_or_insert_with(Default::default).top(ram, field, crate::modern_open::code_gen());
	PAUSED.store(top.is_some_and(|t| t != 0), Ordering::Relaxed);
	let shop = crate::vendor_native::current().is_some_and(|s| crate::vendor_native::open(ram, s));
	ASKS.store(shop || crate::p2k_box::up(), Ordering::Relaxed);
}

/// The game shows a pause page (the page stack, any picture mode).
pub fn paused() -> bool {
	PAUSED.load(Ordering::Relaxed) || crate::comic_pause::active() || crate::story_menu::active() || crate::story_menu::card::title()
}

pub const CROSS: u16 = 0x40;
pub const TRIANGLE: u16 = 0x10;

/// The context of a frozen retail screen.
pub const RETAIL: MenuCtx = MenuCtx { confirm: CROSS, back: TRIANGLE, alt: CROSS, sticks: false };
// Local map reads both analog sticks and opens Missions with Square.
// Q/E remain the menu shoulders, even when the sticks are enabled.
const MAP: MenuCtx = MenuCtx { confirm: 0x80, alt: 0x80, sticks: true, ..RETAIL };

/// The Menu layer's context this poll: the caller's, else the retail one while `frozen` and no PC page (`ui::is_open`) or the
/// retail Options page with the PC door (`modern_open::options_up`, the door reads its own keys) is up.
pub fn ctx(given: Option<MenuCtx>, frozen: bool) -> Option<MenuCtx> {
	given.or_else(|| {
		let door = crate::modern_open::options_up() && !crate::branch_keys::active();
		let page = retail(frozen || paused() || ASKS.load(Ordering::Relaxed), rac_engine::ui::is_open() || door)?;
		if let Some(card) = crate::story_menu::card::bindings() { return Some(card); }
		Some(if crate::story_menu::map_active() { MAP } else { page })
	})
}

/// The native title and slot pages (nm1_native.rs `is_up`) have no Menu layer: Space, the arrows and the controller reach them as in play.
/// Enter confirms and Esc goes back there too (as play keys they are Start, which those pages do not read). The button `i` presses there;
/// None = `i` is another input, or the player has given it to an action of their own (not the layout's): then that action counts.
/// `swapped`: game.rs swaps Cross and Circle after the keyboard was read (`button_swap.rs`).
pub fn title(i: Input, t: &Table, binds: &Binds, layout: Layout, swapped: bool) -> Option<u16> {
	let i = i.norm();
	let bit = match i {
		Input::Key(KeyCode::Enter) => crate::button_swap::swap(CROSS, swapped),
		Input::Key(KeyCode::Escape) => TRIANGLE,
		_ => return None,
	};
	let default = Binds::of(t, layout);
	let own = binds.0.iter().zip(&default.0).any(|(now, was)| now.contains(&Some(i)) && !was.contains(&Some(i)));
	(!own).then_some(bit)
}

/// `ctx` without the globals.
pub fn retail(frozen: bool, pc_page: bool) -> Option<MenuCtx> {
	(frozen && !pc_page).then_some(RETAIL)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn local_map_bindings_pan_and_zoom_without_stealing_shoulders() {
		use rac_engine::input::kbm::{Binds, Ctx, Input, Layout, Play, eval};
		use winit::keyboard::KeyCode::*;
		let table = &crate::kbm_table::TABLE;
		let keys = |k| eval(table, &Binds::defaults(table), &|i| i==Input::Key(k), &Ctx { menu:Some(MAP), play:Play::default(), layout:Layout::Modern });
		for (key,bit) in [(KeyQ,4),(KeyE,8),(Enter,0x80),(KeyR,0x80),(Escape,0x10)] {
			let out = keys(key);
			assert_eq!((out.buttons,out.sticks),(bit,[0x80;4]));
		}
		assert_eq!(keys(KeyW).buttons,0);
		assert!(keys(KeyW).sticks[3]<128 && keys(KeyD).sticks[2]>128);
		assert!(keys(KeyX).sticks[1]<128 && keys(KeyZ).sticks[1]>128);
	}

	#[test]
	fn the_layer_is_on_in_frozen_retail_screens_only() {
		assert_eq!(retail(true, false), Some(RETAIL));
		assert_eq!(retail(false, false), None, "play");
		assert_eq!(retail(true, true), None, "a PC page reads its own keys");
		let mine = MenuCtx { confirm: 1, back: 2, alt: 3, sticks: true };
		assert_eq!(ctx(Some(mine), false), Some(mine), "a caller's context wins");
	}
}
