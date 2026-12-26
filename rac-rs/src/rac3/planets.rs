//! [PC] [b24 P4] R&C3's planet table: level word (`CUR_LEVEL` 0x1d545c) -> planet / area name, kind, sun and liquid. Facts and their
//! tags are in our notes (names are [I] from pictures and mission texts; the sun kinds are planet_sun.rs, not repeated).
//! Used by the debug warp list (pc_debug.rs) and later pages (Galactic Map, per-planet fits).

use crate::planet_sun::{self, Kind};

/// What fills the low ground of a level (our notes "water / lava" column).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Liquid {
	None,
	Water,
	Lava,
	Sludge,
}

/// Levels the debug warp offers: every playable level (the NoLevel records 15, 25, 37..40 are left out).
pub struct Planet {
	pub level: u32,
	pub name: &'static str,
	pub liquid: Liquid,
}

const fn p(level: u32, name: &'static str, liquid: Liquid) -> Planet {
	Planet { level, name, liquid }
}

use Liquid::{Lava, None as No, Sludge, Water};

/// The 34 playable levels in level order.
pub static PLANETS: [Planet; 34] = [
	p(1, "Veldin", No),
	p(2, "Florana", Water),
	p(3, "Starship Phoenix", No),
	p(4, "Marcadia", No),
	p(5, "Daxx", Water),
	p(6, "Annihilation Nation arena", No),
	p(7, "Lava halls", Lava),
	p(8, "Blue alien interior", No),
	p(9, "Orange desert planet", No),
	p(10, "Industrial hall", No),
	p(11, "Blue tower city", No),
	p(12, "Space battle", No),
	p(13, "Orange desert base", No),
	p(14, "Domed storm city", Water),
	p(16, "Blue pillar hub", Water),
	p(17, "Airship town", No),
	p(18, "Desert battle area", No),
	p(19, "Green swamp ruin", Water),
	p(20, "Nefarious lair", No),
	p(21, "Neon club", No),
	p(22, "Night city", No),
	p(23, "Cockpit and lab", No),
	p(24, "White bunker", No),
	p(26, "Metropolis", No),
	p(27, "Spaceship lab", No),
	p(28, "Sludge sewer", Sludge),
	p(29, "Kavu island", Water),
	p(30, "Vid-comic: cave", Water),
	p(31, "Vid-comic: web factory", No),
	p(32, "Vid-comic: garden", No),
	p(33, "Vid-comic: sea floor", Water),
	p(34, "Vid-comic: foundry", Lava),
	p(35, "Vid-comic: ice cave", Water),
	p(36, "Vid-comic: web factory 2", No),
];

/// The table row of `level` (None = no playable level there).
pub fn get(level: u32) -> Option<&'static Planet> {
	PLANETS.iter().find(|p| p.level == level)
}

/// The name of `level`.
pub fn name(level: u32) -> Option<&'static str> {
	get(level).map(|p| p.name)
}

/// Sunlit outdoor (a sun or dusk level, planet_sun.rs).
pub fn sun(level: u32) -> bool {
	planet_sun::sun_level(level as usize)
}

/// The next playable level after `level` in `dir` (+1 / -1), wrapping.
pub fn step(level: u32, dir: i32) -> u32 {
	let i = PLANETS.iter().position(|p| p.level == level).unwrap_or(0) as i32;
	PLANETS[(i + dir).rem_euclid(PLANETS.len() as i32) as usize].level
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn table_matches_the_level_kinds() {
		for p in &PLANETS {
			assert!(planet_sun::kind(p.level as usize) != Kind::NoLevel, "level {} has no level", p.level);
		}
		let playable = (0..41).filter(|&l| planet_sun::kind(l) != Kind::NoLevel).count();
		assert_eq!(playable, PLANETS.len());
		assert!(PLANETS.windows(2).all(|w| w[0].level < w[1].level));
	}

	#[test]
	fn names_flags_and_stepping() {
		assert_eq!(name(1), Some("Veldin"));
		assert_eq!(name(15), None);
		assert!(sun(1) && !sun(3));
		assert_eq!(get(28).map(|p| p.liquid), Some(Liquid::Sludge));
		assert_eq!(step(14, 1), 16);
		assert_eq!(step(36, 1), 1);
		assert_eq!(step(1, -1), 36);
	}
}
