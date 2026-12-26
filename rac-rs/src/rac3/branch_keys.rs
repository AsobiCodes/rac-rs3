//! Q and E follow the arrows above the Modern pause pages. The root and
//! local map read L1/R1, but switching a retail child page takes L2/R2.
//! Translate the keyboard sample before controller merging. Quick Select
//! reserves L1/R1 for slots, which are still reachable on Z and X.

use rac_engine::input::kbm::{Input, MenuCtx};
use std::sync::atomic::{AtomicU8, Ordering};
use winit::keyboard::KeyCode::{KeyE, KeyQ, KeyX, KeyZ};

static CONTEXT: AtomicU8 = AtomicU8::new(0);
const PAGE: u8 = 1;
const QUICK: u8 = 2;

pub fn publish(page: bool, quick: bool) {
	CONTEXT.store(if !page { 0 } else if quick { QUICK } else { PAGE }, Ordering::Relaxed);
}

pub fn active() -> bool {
	CONTEXT.load(Ordering::Relaxed) != 0
}

pub fn sample(menu: Option<MenuCtx>, b: &mut u16, held: impl Fn(Input) -> bool) {
	if menu.is_none_or(|m| m.sticks) { return; }
	route(CONTEXT.load(Ordering::Relaxed), b, held);
}

fn route(context: u8, b: &mut u16, held: impl Fn(Input) -> bool) {
	if context == 0 { return; }
	for (key, bit) in [(KeyQ, 4), (KeyE, 8)] {
		if *b & bit != 0 && held(Input::Key(key)) {
			*b = (*b & !bit) | (bit >> 2);
		}
	}
	if context == QUICK && *b & 3 == 0 {
		if held(Input::Key(KeyZ)) { *b |= 4; }
		if held(Input::Key(KeyX)) { *b |= 8; }
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use rac_engine::input::kbm::{self, Binds, Ctx};
	use winit::keyboard::KeyCode::Enter;

	#[test]
	fn page_keys_reach_the_retail_neighbour_bits_only_in_branches() {
		let table = &crate::kbm_table::TABLE;
		let binds = Binds::defaults(table);
		let sample = |context, key| {
			let down = |i| i == Input::Key(key);
			let mut b = kbm::eval(table, &binds, &down, &Ctx { menu: Some(crate::menu_keys::RETAIL), play: kbm::Play::default(), layout: kbm::Layout::Modern }).buttons;
			route(context, &mut b, down);
			b
		};
		for (key, bit) in [(KeyQ, 1), (KeyE, 2)] {
			assert_eq!(sample(0, key), bit << 2);
			assert_eq!(sample(PAGE, key), bit);
			assert_eq!(sample(QUICK, key), bit);
		}
		assert_eq!(sample(QUICK, KeyZ), 4);
		assert_eq!(sample(QUICK, KeyX), 8);
		assert_eq!(sample(PAGE, KeyZ), 0);
		assert_eq!(sample(PAGE, Enter), 0x40);
		let mut b = 0x4004;
		route(PAGE, &mut b, |_| false);
		assert_eq!(b, 0x4004);
	}
}
