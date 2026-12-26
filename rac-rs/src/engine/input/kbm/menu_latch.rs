//! Suppress a held input across a gameplay/menu transition until its release.
//! Keep one instance per independent stream. Polling a hidden window must
//! never clear the latch of a field-timed recording, or vice versa.
use super::Input;
use winit::keyboard::KeyCode as K;

#[derive(Debug)]
pub struct MenuLatch<T> {
	menu: bool,
	stale: Vec<T>,
}

impl<T: Copy + PartialEq> MenuLatch<T> {
	pub const fn new() -> Self {
		Self { menu: false, stale: Vec::new() }
	}

	/// The caller supplies only the physical inputs whose meaning switches.
	pub fn begin(&mut self, menu: bool, held: &dyn Fn(T) -> bool, switching: impl IntoIterator<Item = T>) {
		if menu != self.menu {
			self.menu = menu;
			self.stale.clear();
			self.stale.extend(switching.into_iter().filter(|&i| held(i)));
		}
		self.stale.retain(|&i| held(i));
	}

	pub fn counts(&self, input: T) -> bool {
		!self.stale.contains(&input)
	}
}

impl<T: Copy + PartialEq> Default for MenuLatch<T> {
	fn default() -> Self {
		Self::new()
	}
}

/// Standard WASD menu navigation. Packs supply the inputs polled by their
/// host. Wheel events can be taps rather than held inputs.
pub struct KeyLatch<const WHEEL: bool>(MenuLatch<Input>);

impl<const WHEEL: bool> KeyLatch<WHEEL> {
	pub const fn new() -> Self {
		Self(MenuLatch::new())
	}

	pub fn update(&mut self, menu: bool, held: &dyn Fn(Input) -> bool, all: &[Input]) {
		self.0.begin(menu, held, all.iter().copied().filter(|i| match i {
			Input::Key(k) => matches!(k, K::Space | K::Enter | K::NumpadEnter | K::Escape | K::Backspace
				| K::KeyQ | K::KeyE | K::KeyW | K::KeyA | K::KeyS | K::KeyD),
			Input::Mouse(_) => true,
			Input::Wheel(_) => WHEEL,
		}));
	}

	pub fn counts(&self, input: Input) -> bool {
		self.0.counts(input)
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::input::kbm::{Mouse, Wheel};

	#[test]
	fn independent_streams_and_candidate_sets() {
		let mut taps = KeyLatch::<false>::new();
		let mut held = KeyLatch::<true>::new();
		let wheel = Input::Wheel(Wheel::Down);
		let esc = Input::Key(K::Escape);
		let arrow = Input::Key(K::ArrowDown);
		let back = Input::Mouse(Mouse::Back);
		let all = [wheel, esc, arrow, back];
		taps.update(true, &|_| true, &all);
		held.update(true, &|_| true, &all);
		assert!(taps.counts(wheel) && !held.counts(wheel));
		assert!(taps.counts(arrow) && held.counts(arrow));
		assert!(!taps.counts(back) && !held.counts(back));
		held.update(true, &|i| i != esc, &all);
		assert!(held.counts(esc) && !taps.counts(esc));
		assert!(!held.counts(wheel));
	}
}
