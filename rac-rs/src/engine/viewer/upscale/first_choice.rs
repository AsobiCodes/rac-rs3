//! [PC] [P85] `upscaler=auto` / `upscale_q=auto` in the options file (a new player's first values, no retail counterpart): DLSS where it runs,
//! else FSR, else Off, at a quality that fits the card and the window. The menu shows what is in force; the first change of a row writes the
//! player's own value over the `auto`.
use super::choice::{DLSS_VALUE, FFX_VALUE};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

static KIND_AUTO: AtomicBool = AtomicBool::new(false);
static Q_AUTO: AtomicBool = AtomicBool::new(false);

/// Start-up, from the two file values.
pub(super) fn init(kind: Option<&str>, q: Option<&str>) {
	let auto = |v: Option<&str>| v.is_some_and(|v| v.trim().eq_ignore_ascii_case("auto"));
	KIND_AUTO.store(auto(kind), Ordering::Relaxed);
	Q_AUTO.store(auto(q), Ordering::Relaxed);
}

/// The player chose the upscaler (`true`) or its quality (`false`) in the menu.
pub(super) fn chosen(kind: bool) {
	if kind { &KIND_AUTO } else { &Q_AUTO }.store(false, Ordering::Relaxed);
}

/// The upscaler `auto` stands for, None = the player's own choice counts. `not_running`: choice.rs `NOT_RUNNING`.
pub(super) fn kind(not_running: u8) -> Option<u8> {
	KIND_AUTO.load(Ordering::Relaxed).then(|| best(not_running))
}

/// What the card and the window take, `auto` or not (choice.rs `card_known`).
static FITS: AtomicU8 = AtomicU8::new(u8::MAX);

/// The value a new player's `auto` gives a row on this PC: `true` the upscaler, `false` its quality (None: the card is not known yet).
pub(super) fn start(kind: bool, not_running: u8) -> Option<i32> {
	if kind { return Some(best(not_running) as i32); }
	Some(FITS.load(Ordering::Relaxed)).filter(|q| *q != u8::MAX).map(i32::from)
}

/// The row still stands on `auto`.
pub(super) fn is_auto(kind: bool) -> bool {
	if kind { &KIND_AUTO } else { &Q_AUTO }.load(Ordering::Relaxed)
}

fn best(not_running: u8) -> u8 {
	[DLSS_VALUE as u8, FFX_VALUE as u8].into_iter().find(|v| not_running & (1 << v) == 0).unwrap_or(0)
}

/// The quality for this card and window, when the file says `auto` (gpu/setup.rs, once the adapter is known).
pub(super) fn quality_for(card: &str, height: u32) -> Option<u8> {
	if !card.is_empty() { FITS.store(quality(card, height), Ordering::Relaxed); }
	Q_AUTO.load(Ordering::Relaxed).then(|| quality(card, height))
}

/// 1 Quality, 2 Balanced, 3 Performance. Measured: RTX 3060 Laptop, 1080p, High + Performance = 27 to 28 pictures a second, so
/// everything that is not known to be much faster takes Performance.
fn quality(card: &str, height: u32) -> u8 {
	let class = class(card);
	let step = match class {
		3 => 1,
		2 => 2,
		_ => 3,
	};
	// 4K: one step lower.
	if height > 1600 { (step + 1).min(3) } else { step }
}

/// 3 = about an RTX 4080 or faster, 2 = about an RTX 4070, 1 = the rest and every unknown or laptop card.
pub(crate) fn class(card: &str) -> u8 {
	let up = card.to_ascii_uppercase();
	if up.contains("LAPTOP") || up.contains("MOBILE") {
		return 1;
	}
	let ti = up.contains(" TI") || up.contains("SUPER") || up.contains(" XT");
	let number = up.split(|c: char| !c.is_ascii_digit()).filter(|s| s.len() == 4).find_map(|s| s.parse::<u32>().ok()).unwrap_or(0);
	if up.contains("RTX") {
		return match number {
			4080 | 4090 | 5080 | 5090 => 3,
			4070 | 5070 if ti => 3,
			3080 | 3090 | 4070 | 5070 => 2,
			_ => 1,
		};
	}
	if up.contains("RADEON") && matches!(number, 7900 | 9070) { 2 } else { 1 }
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn auto_takes_dlss_then_fsr_then_off() {
		assert_eq!((best(0), best(1 << 2), best(1 << 2 | 1 << 1)), (2, 1, 0));
	}

	#[test]
	fn the_quality_follows_card_and_window() {
		assert_eq!(quality("NVIDIA GeForce RTX 5070 Ti", 1440), 1);
		assert_eq!(quality("NVIDIA GeForce RTX 5070 Ti", 2160), 2);
		assert_eq!(quality("NVIDIA GeForce RTX 4070", 1440), 2);
		assert_eq!(quality("NVIDIA GeForce RTX 3060 Laptop GPU", 1080), 3);
		assert_eq!(quality("NVIDIA GeForce RTX 4090 Laptop GPU", 1440), 3);
		assert_eq!(quality("AMD Radeon RX 7900 XTX", 1440), 2);
		assert_eq!(quality("some new card", 1080), 3);
	}
}
