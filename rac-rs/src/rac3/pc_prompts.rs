//! [PC] R&C3's button-glyph style row (build 16 item 9, part): pc_options key `glyphs=playstation|letters|switch` (R&C2's name and
//! values).
use crate::pc_controls::row;
use rac_engine::ui::{Cost, RowKind, UiRow, T5};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

pub const NAMES: [&str; 3] = ["playstation", "letters", "switch"];
static STYLE: AtomicU8 = AtomicU8::new(0);
static DIRTY: AtomicBool = AtomicBool::new(false);

pub const S_GLYPHS: T5 = ["Button glyphs", "Pictogrammes", "Tastensymbole", "Iconos de botones", "Icone dei pulsanti"];
const VALUES: &[T5] = &[
	["PlayStation", "PlayStation", "PlayStation", "PlayStation", "PlayStation"],
	["Letters", "Lettres", "Buchstaben", "Letras", "Lettere"],
	["Switch", "Switch", "Switch", "Switch", "Switch"],
];
pub static ROWS: [UiRow; 1] = [row(
	"glyph_style",
	RowKind::Choice,
	["Button glyphs", "Pictogrammes", "Tastensymbole", "Iconos de botones", "Icone dei pulsanti"],
	[
		"Which pictures name the controller buttons in the game's texts: PlayStation, Letters (A B X Y) or the Switch layout.",
		"Les images des boutons de la manette dans les textes du jeu : PlayStation, lettres (A B X Y) ou disposition Switch.",
		"Welche Bilder die Controllerkn\u{f6}pfe in den Spieltexten bezeichnen: PlayStation, Buchstaben (A B X Y) oder Switch-Layout.",
		"Qu\u{e9} im\u{e1}genes nombran los botones del mando en los textos: PlayStation, letras (A B X Y) o disposici\u{f3}n Switch.",
		"Quali immagini indicano i pulsanti del controller nei testi: PlayStation, lettere (A B X Y) o layout Switch.",
	],
	VALUES,
	0,
	Cost::None,
	None,
)];

/// 0 PlayStation, 1 Letters, 2 Switch.
pub fn style() -> u8 {
	STYLE.load(Ordering::Relaxed)
}

pub fn load(get: &dyn Fn(&str) -> Option<String>) {
	let v = get("glyphs").and_then(|s| NAMES.iter().position(|n| n.eq_ignore_ascii_case(s.trim()))).unwrap_or(0);
	STYLE.store(v as u8, Ordering::Relaxed);
	DIRTY.store(false, Ordering::Relaxed);
}

pub fn value(id: &str) -> Option<i32> {
	(id == "glyph_style").then(|| style() as i32)
}

pub fn set(id: &str, v: i32) -> bool {
	if id != "glyph_style" {
		return false;
	}
	STYLE.store(v.clamp(0, 2) as u8, Ordering::Relaxed);
	DIRTY.store(true, Ordering::Relaxed);
	true
}

pub fn take_changes() -> Vec<(&'static str, Option<String>)> {
	if !DIRTY.swap(false, Ordering::Relaxed) {
		return Vec::new();
	}
	vec![("glyphs", (style() != 0).then(|| NAMES[style() as usize].to_string()))]
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_style_loads_sets_and_writes_only_non_default() {
		load(&|_| Some("Switch".to_string()));
		assert_eq!(style(), 2);
		assert!(take_changes().is_empty());
		assert!(set("glyph_style", 1));
		assert_eq!(take_changes(), vec![("glyphs", Some("letters".to_string()))]);
		set("glyph_style", 0);
		assert_eq!(take_changes(), vec![("glyphs", None)]);
		assert!(!set("x", 1));
		load(&|_| None);
	}
}
