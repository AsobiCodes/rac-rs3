//! Fire and matched smoke puffs. A new player has both on High (install_start.rs `FIRST`); a file without the smoke key keeps it Off.
use crate::opt_rows::{row, CH};
use crate::opt_rows_atmo::{LIGHT, Q4};
use rac_engine::pcopts::PcOptions;
use rac_engine::ui::{Cost, UiRow};

/// Fire default: High (R&C1 / R&C2).
pub const FIRE_DEFAULT: u8 = 3;

pub const FIRE: UiRow = row(
	"fire",
	CH,
	["Fire", "Feu", "Feuer", "Fuego", "Fuoco"],
	[
		"Realistic flames for weapons, effects and burning buildings. Off is the original fire.",
		"Flammes r\u{e9}alistes pour les armes, les effets et les b\u{e2}timents en feu. Avec Non, c'est le feu d'origine.",
		"Realistische Flammen f\u{fc}r Waffen, Effekte und brennende Geb\u{e4}ude. Aus ist das Originalfeuer.",
		"Llamas realistas para armas, efectos y edificios en llamas. Con No se mantiene el fuego original.",
		"Fiamme realistiche per armi, effetti ed edifici in fiamme. Con No resta il fuoco originale.",
	],
	Q4,
	FIRE_DEFAULT as i32,
	Cost::Low, // R&C1's measured level (rac1/modern_menu/costs.rs FIRE)
	LIGHT,
);

pub const SMOKE: UiRow = row(
	"smoke",
	CH,
	["Smoke", "Fum\u{e9}e", "Rauch", "Humo", "Fumo"],
	[
		"Volumetric smoke from fires and explosions. Off is the original smoke.",
		"Fum\u{e9}e volum\u{e9}trique des feux et des explosions. Avec Non, c'est la fum\u{e9}e d'origine.",
		"Volumetrischer Rauch von Feuern und Explosionen. Aus ist der Originalrauch.",
		"Humo volum\u{e9}trico de fuegos y explosiones. Con No se mantiene el humo original.",
		"Fumo volumetrico da fuochi ed esplosioni. Con No resta il fumo originale.",
	],
	Q4,
	3,
	// R&C1's measured level (rac1/modern_menu/costs.rs SMOKE).
	Cost::Medium,
	LIGHT,
);

pub static ROWS: [UiRow; 2] = [FIRE, SMOKE];

/// Presets: Low = Off, Medium = Medium, High = High (R&C1's presets).
pub const PRESET_LOW: (&str, i32) = ("fire", 0);
pub const PRESET_MEDIUM: (&str, i32) = ("fire", 2);
pub const PRESET_HIGH: (&str, i32) = ("fire", 3);

fn fire_level(o: &PcOptions) -> u8 {
	o.graphics_rows()[17]
}

/// The engine's live Fire level from the file (options.rs `apply`); smoke defaults to Off.
pub fn init(o: &PcOptions) {
	rac_engine::fire_option::set(fire_level(o));
	rac_engine::smoke_option::set(o.smoke.unwrap_or(0));
}

/// `get` of the row (opt_rows.rs); None = not this row.
pub fn value(o: &PcOptions, id: &str) -> Option<i32> {
	match id {
		"fire" => Some(fire_level(o) as i32),
		"smoke" => Some(o.smoke.unwrap_or(0) as i32),
		_ => None,
	}
}

/// `set` of the row (opt_rows.rs); false = not this row.
pub fn apply(o: &mut PcOptions, id: &str, v: i32) -> bool {
	if id == "smoke" { o.smoke = Some(v.clamp(0, 3) as u8); return true; }
	if id != "fire" {
		return false;
	}
	o.fire = Some(v.clamp(0, 3) as u8);
	true
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn fire_defaults_high_and_round_trips() {
		let mut o = PcOptions::parse("");
		assert_eq!(value(&o, "fire"), Some(3));
		assert!(apply(&mut o, "fire", 0));
		assert_eq!(value(&o, "fire"), Some(0));
		assert!(apply(&mut o, "fire", 9));
		assert_eq!(value(&o, "fire"), Some(3));
		assert_eq!(value(&o, "smoke"), Some(0));
		assert!(apply(&mut o, "smoke", 1));
		assert_eq!(value(&o, "smoke"), Some(1));
		assert_eq!((ROWS[0].id, PRESET_LOW.1, PRESET_HIGH.1), ("fire", 0, 3));
	}

	#[test]
	fn the_file_key_reaches_the_row() {
		let o = PcOptions::parse("fire=low\n");
		assert!(value(&o, "fire").unwrap() <= 1);
	}
}
