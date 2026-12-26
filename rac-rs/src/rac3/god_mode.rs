//! [PC] The row "Infinite health" (Cheats tab, beside Ammo Max; default Off, key `godmode=on` in pc_options.txt): before every field the
//! health is topped up to its maximum. It was the debug key F7. A fall or lava still
//! ends the life, as the game does that without the health. The first use latches the achievements cheat flag like Ammo Max.
//! RAM [C]: `debug_keys.rs` (health 0x1a7430, max health 0x142668).
use crate::debug_keys::{rd, wr, HEALTH, MAX_HEALTH};

pub const KEY: &str = "godmode";
/// The nanotech of a real game; Arsenal Mastery lifts it far over the game's own 100.
const SANE: std::ops::RangeInclusive<i32> = 1..=5000;

pub fn on(o: &rac_engine::pcopts::PcOptions) -> bool {
	o.extra_get(KEY).is_some_and(|v| v.trim().eq_ignore_ascii_case("on"))
}

/// The health to write: only a living, wounded hero.
fn wanted(hp: i32, max: i32) -> Option<i32> {
	(SANE.contains(&max) && hp > 0 && hp < max).then_some(max)
}

pub(crate) fn top_up(ram: &mut [u8]) -> bool {
	let Some(v) = wanted(rd(ram, HEALTH), rd(ram, MAX_HEALTH)) else { return false };
	wr(ram, HEALTH, v);
	true
}

/// Game thread, after a field.
pub fn field(ram: &mut [u8]) {
	if on(&crate::options::get()) && top_up(ram) {
		rac_engine::achievements::note_cheats_why(true, false, rac_engine::achievements::CheatCause::InfiniteHealth);
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn only_a_living_wounded_hero_is_healed() {
		assert_eq!(wanted(3, 10), Some(10));
		assert_eq!(wanted(90, 157), Some(157), "more than 100 with Arsenal Mastery");
		assert_eq!((wanted(0, 10), wanted(10, 10), wanted(5, 0), wanted(5, 70_000)), (None, None, None, None));
	}
}
