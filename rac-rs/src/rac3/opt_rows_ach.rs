//! [PC] [b25 A] The Game tab's "Achievements" row (default On; key `achievements=off` in pc_options.txt, extra key, read live).
use crate::opt_rows::{row, OFF, ON, TOG};
use rac_engine::pcopts::PcOptions;
use rac_engine::ui::{Cost, UiRow, T5};

pub const KEY: &str = "achievements";

pub static ROWS: [UiRow; 1] = [row(
	KEY,
	TOG,
	["Achievements", "Succ\u{e8}s", "Erfolge", "Logros", "Obiettivi"],
	[
		"Unlock list with a pop-up at each unlock (F6 in the pause menu shows the list). Off stops detection and the pop-ups.",
		"Liste de succ\u{e8}s avec une alerte \u{e0} chaque d\u{e9}blocage (F6 dans le menu pause). Non arr\u{ea}te la d\u{e9}tection.",
		"Erfolgsliste mit Hinweis bei jedem Freischalten (F6 im Pausenmen\u{fc}). Aus stoppt die Erkennung.",
		"Lista de logros con aviso en cada desbloqueo (F6 en el men\u{fa} de pausa). No detiene la detecci\u{f3}n.",
		"Elenco obiettivi con avviso a ogni sblocco (F6 nel menu pausa). No ferma il rilevamento.",
	],
	&[OFF, ON],
	1,
	Cost::None,
	None,
)];

pub const S_ACH: T5 = ["Achievements", "Succ\u{e8}s", "Erfolge", "Logros", "Obiettivi"];

/// Achievements are on (no key = on).
pub fn on(o: &PcOptions) -> bool {
	!o.extra_get(KEY).is_some_and(|v| v.trim().eq_ignore_ascii_case("off"))
}

/// `opt_rows::value` hook: None = not this row.
pub fn value(o: &PcOptions, id: &str) -> Option<i32> {
	(id == KEY).then(|| on(o) as i32)
}

/// `opt_rows::apply` hook: false = not this row.
pub fn apply(o: &mut PcOptions, id: &str, v: i32) -> bool {
	if id != KEY {
		return false;
	}
	o.extra_set(id, (v == 0).then(|| "off".to_string()));
	true
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn default_on_round_trip() {
		let mut o = PcOptions::parse("");
		assert!(on(&o) && value(&o, "achievements") == Some(1) && value(&o, "x").is_none());
		assert!(apply(&mut o, "achievements", 0) && !on(&o));
		assert!(apply(&mut o, "achievements", 1) && on(&o));
		assert!(!apply(&mut o, "debug", 1));
	}
}
