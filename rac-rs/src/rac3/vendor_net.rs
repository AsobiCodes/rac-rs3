//! [P83] A net under the vendor (R3-B77-VENDOR-HANG: twice "it froze as soon as the vendor opened"; the game ran on for 1,700 fields, the
//! shop took no key, a quick load of the same moment worked. So the game's memory was fine and something of the PC side kept the input; which
//! part was never seen). [P91] It acts only when that is certain: our shop page is up, somebody of the PC side holds its input, and neither a PC
//! page nor a mod's page is on the screen for it. After `DEAD` presses over `WAIT` fields that holder lets go. Nothing is ever taken away from
//! the player: a shop that gets its input is never touched, however often a key changes nothing (the older net counted that). The holder's next
//! claim, after this one ended, is as good as any. One log line, with who held the input: that line is what the search for the cause needs.
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

/// Presses that reached nobody, and the fields (50 a second) they have to be spread over.
const DEAD: u32 = 6;
const WAIT: u64 = 150;

/// Window thread: keys and mouse buttons that went down, before anybody takes them.
static PRESSES: AtomicU32 = AtomicU32::new(0);
/// The holder has let go, until its claim ends or the shop closes.
static FREE: AtomicBool = AtomicBool::new(false);

pub fn pressed() {
	PRESSES.fetch_add(1, Relaxed);
}

pub fn presses() -> u32 {
	PRESSES.load(Relaxed)
}

/// Are the PC owners of the input switched off?
pub fn free() -> bool {
	FREE.load(Relaxed)
}

#[derive(Default)]
struct Net {
	seen: u32,
	prev: u16,
	dead: u32,
	since: u64,
	free: bool,
}

impl Net {
	/// `open`: our shop page is up; `held`: somebody of the PC side claims its input; `page`: something is on the screen for that; `window`:
	/// `PRESSES`; `pad`: the field's buttons before any filter. True: now let go.
	fn field(&mut self, field: u64, open: bool, held: bool, page: bool, window: u32, pad: u16) -> bool {
		// A key arrives as a window press and as a pad edge: the larger of the two.
		let new = window.wrapping_sub(self.seen).max((pad & !self.prev).count_ones());
		(self.seen, self.prev) = (window, pad);
		self.free &= open && held;
		if !open || !held || page || self.free {
			self.dead = 0;
			return false;
		}
		if new > 0 {
			if self.dead == 0 {
				self.since = field;
			}
			self.dead = self.dead.saturating_add(new);
		}
		self.free = self.dead >= DEAD && field.saturating_sub(self.since) >= WAIT;
		self.free
	}
}

static NET: Mutex<Option<Net>> = Mutex::new(None);

/// Game thread, once per field before the shop reads its input. `owners`: who holds the input, for the log. True: let go of it now.
pub fn field(field: u64, open: bool, held: bool, page: bool, pad: u16, owners: impl Fn() -> String) -> bool {
	let mut g = NET.lock().unwrap_or_else(|e| e.into_inner());
	let n = g.get_or_insert_with(Net::default);
	let now = n.field(field, open, held, page, PRESSES.load(Relaxed), pad);
	if now {
		eprintln!("rac3: vendor net: field {field}: {DEAD} presses reached nobody, the input is given back ({})", owners());
	}
	FREE.store(n.free, Relaxed);
	now
}

#[cfg(test)]
mod tests {
	use super::*;

	/// Held without anything on the screen: one release; it lasts as long as the claim, and the next claim is a new one.
	#[test]
	fn a_shop_whose_input_is_held_gets_it_back() {
		let mut n = Net::default();
		let at: Vec<u64> = (0..800).filter(|&f| n.field(f, true, true, false, (f / 30) as u32, 0)).collect();
		assert_eq!(at, [180]);
		assert!(n.free);
		assert!(!n.field(800, true, false, false, 26, 0) && !n.free, "the claim ended");
		assert!(!n.field(801, true, true, true, 27, 0) && !n.free, "a mod's page, opened anew, keeps its input");
	}

	/// The healthy shop: any number of presses that change nothing, for as long as one likes.
	#[test]
	fn a_shop_that_gets_its_input_is_never_touched() {
		let mut n = Net::default();
		assert!((0..5000).all(|f| !n.field(f, true, false, false, (f / 3) as u32, 0) && !n.free));
	}

	#[test]
	fn a_page_on_the_screen_is_never_shut() {
		let mut n = Net::default();
		assert!((0..5000).all(|f| !n.field(f, true, true, true, (f / 3) as u32, 0) && !n.free));
		assert!((5000..9000).all(|f| !n.field(f, false, true, false, (f / 3) as u32, 0)), "no shop");
	}
}
