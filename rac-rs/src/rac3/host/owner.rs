//! A page can keep its layout between redraws. Only the page that painted
//! the latest frame may use that layout for pointer input. Some draw paths
//! return early, so probing every previous page for live hits is unsafe.
use std::cell::Cell;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Owner {
	Other, Card, Story, Comic, Battle, Grid, Vendor, Missions, Title, Special, List,
}

thread_local! { static CURRENT: Cell<Owner> = const { Cell::new(Owner::Other) }; }

pub(crate) fn current() -> Owner { CURRENT.get() }

impl Owner {
	/// Mark before drawing because a page can dispatch its test feed on commit.
	/// A rejected candidate must leave the following root or game frame clear.
	pub(crate) fn draw(self, render: impl FnOnce() -> bool) -> bool {
		CURRENT.set(self);
		let drawn = render();
		if !drawn { CURRENT.set(Self::Other); }
		drawn
	}

	pub(crate) fn captures_pointer(self) -> bool { self != Self::Other }
}
