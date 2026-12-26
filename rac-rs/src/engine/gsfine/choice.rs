//! What the finer picture is asked for: how fine (the player's row "PS2 picture (F1)", key `ps2pic=1|2|4`; no key = by the graphics card's
//! memory) and in which fields. A game that never calls `init` / `want` keeps the software GS at 1x, and nothing of this is ever made.
use crate::pcopts::PcOptions;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};

/// The options-file key and the row's id.
pub const KEY: &str = "ps2pic";
/// Samples per PS2 pixel by the row's value.
pub const STEPS: [u8; 3] = [1, 2, 4];

static SCALE: AtomicU8 = AtomicU8::new(1);

const N: usize = 64;
/// By field: the player looks at the console's whole picture of it.
static WANT: [AtomicU64; N] = [const { AtomicU64::new(0) }; N];
static CLOSING: AtomicBool = AtomicBool::new(false);

/// Game thread, every field before its picture is produced (pictures are numbered from 1).
pub fn want(pic: u64, on: bool) {
	WANT[pic as usize % N].store(if on { pic } else { 0 }, Ordering::Release);
}

pub(super) fn wanted(pic: u64) -> bool {
	pic != 0 && WANT[pic as usize % N].load(Ordering::Acquire) == pic
}

/// The program ends: no further pipeline is begun.
pub fn close() {
	CLOSING.store(true, Ordering::Release);
}

pub(super) fn closing() -> bool {
	CLOSING.load(Ordering::Acquire)
}

/// The row's value for a card with `bytes` of its own memory (None: not known). Cards call themselves a little smaller than on the box.
fn by_card(bytes: Option<u64>) -> usize {
	match bytes.map(|b| b as f64 / 1e9) {
		Some(gb) if gb < 5.6 => 0,
		_ => 1,
	}
}

/// The value a player who never touched the row has.
pub fn first() -> i32 {
	static CARD: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
	*CARD.get_or_init(|| by_card(crate::vram::size())) as i32
}

/// The row's value in the options file.
pub fn from_opts(o: &PcOptions) -> i32 {
	let own = o.extra_get(KEY).and_then(|v| STEPS.iter().position(|s| v.trim() == s.to_string()));
	own.map_or_else(first, |i| i as i32)
}

/// At the start and after every change of the options: in force from the next field.
pub fn init(o: &PcOptions) {
	SCALE.store(STEPS[from_opts(o) as usize], Ordering::Relaxed);
}

pub fn write(o: &mut PcOptions, v: i32) {
	o.extra_set(KEY, Some(STEPS[v.clamp(0, 2) as usize].to_string()));
}

/// Samples per PS2 pixel in force; RAC_TUNE ps2_scale = 1 to 4 wins (tests), 0 = the row's.
pub(super) fn scale() -> u32 {
	match crate::devtune::f32("ps2_scale", 0.0) as u32 {
		0 => SCALE.load(Ordering::Relaxed) as u32,
		n => n.min(4),
	}
}

/// `n`, or less when that little is left of what Windows gives this program on the card: the level's own pictures come first.
pub(super) fn fit(n: u32) -> u32 {
	let Some(c) = crate::vram::now() else { return n };
	let free = c.budget.saturating_sub(c.used) / 1_000_000;
	// Measured: 330 MB at 4x, 120 at 2x, more for a moment.
	let fits = if free >= 700 { 4 } else if free >= 400 { 2 } else { 1 };
	if fits < n {
		eprintln!("ps2 fine: only {free} MB free on the card, x{fits} instead of x{n}");
	}
	n.min(fits)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_card_decides_until_the_player_does() {
		assert_eq!([None, Some(4 << 30), Some(6_200_000_000), Some(8_100_000_000), Some(8 << 30), Some(16 << 30)].map(by_card), [1, 0, 1, 1, 1, 1]);
		let mut o = PcOptions::parse("");
		assert_eq!(from_opts(&o), first());
		for v in [0, 1, 2] {
			write(&mut o, v);
			assert_eq!(from_opts(&PcOptions::parse(&o.to_text())), v);
		}
		assert_eq!(from_opts(&PcOptions::parse("ps2pic=7\n")), first());
	}

	#[test]
	fn a_field_is_wanted_by_its_own_number() {
		want(70, true);
		assert!(wanted(70) && !wanted(6) && !wanted(134) && !wanted(0));
		want(134, false);
		assert!(!wanted(70) && !wanted(134));
	}
}
