//! [PC] [b20 U] R&C3's menu style (Options -> Display -> System -> Menu style; pc_options key `menustyle`), R&C2's
//! `modern_open::Style` for R&C3: Modern (no key, the default) = Modern 2.0: the pause root redrawn by the engine's pause shell
//! (pause_root.rs, modern2_pause.rs, host/screens.rs) and every engine page in the 2.0 skin; Original = the retail pause screens,
//! with a PC shortcut. Classic adds a selectable PC Options row to the gold pause menu.
//! The file word `modern1` selects the older Modern skin.
//! `RAC3_MENU_STYLE` wins over the file (tests, tours).
use rac_engine::pcopts::PcOptions;
use rac_engine::ui::{skin, Cost, UiRow, T5};
use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Style {
	#[default]
	Modern,
	Original,
	Classic,
	/// The modern screens in the Modern 1.0 look (file word `modern1`).
	Modern1,
	Modern3,
}

impl Style {
	/// The Menu style row's value (0 Modern, 1 Original, 2 Classic, 3 Modern 1.0, 4 Modern 3.0).
	pub fn index(self) -> i32 {
		match self {
			Style::Modern => 0,
			Style::Modern1 => 3,
			Style::Modern3 => 4,
			Style::Original => 1,
			Style::Classic => 2,
		}
	}
	/// The row value `i` (out of range = Modern).
	pub fn from_index(i: i32) -> Style {
		match i {
			1 => Style::Original,
			2 => Style::Classic,
			3 => Style::Modern1,
			4 => Style::Modern3,
			_ => Style::Modern,
		}
	}
	/// The options file's word (Modern = no key).
	pub fn key(self) -> Option<&'static str> {
		match self {
			Style::Modern => None,
			Style::Original => Some("original"),
			Style::Classic => Some("classic"),
			Style::Modern1 => Some("modern1"),
			Style::Modern3 => Some("modern3"),
		}
	}
	/// A file or env word (trimmed, any case; `modern2` = Modern); None for an unknown word.
	pub fn parse(v: &str) -> Option<Style> {
		let v = v.trim();
		if v.eq_ignore_ascii_case("modern2") {
			return Some(Style::Modern);
		}
		[Style::Modern, Style::Original, Style::Classic, Style::Modern1, Style::Modern3].into_iter().find(|s| v.eq_ignore_ascii_case(s.key().unwrap_or("modern")))
	}
	/// The pause root is redrawn (Modern 2.0 and Modern 1.0).
	pub fn modern(self) -> bool {
		matches!(self, Style::Modern | Style::Modern1 | Style::Modern3)
	}
	/// Original only displays a shortcut. Classic has its own vertical list.
	pub fn pc_row(self) -> bool {
		self == Self::Classic
	}
}

/// The style the options file `o` holds (what the row shows).
pub fn file_style(o: &PcOptions) -> Style {
	o.extra_get("menustyle").and_then(Style::parse).unwrap_or_default()
}

/// The style in force: `RAC3_MENU_STYLE` wins (an unknown word = Modern), else the options file.
pub fn style() -> Style {
	crate::ps2_view::style(chosen())
}

/// The style asked for, F1 or not (what the row shows).
fn chosen() -> Style {
	match std::env::var("RAC3_MENU_STYLE") {
		Ok(v) => Style::parse(&v).unwrap_or_default(),
		Err(_) => file_style(&crate::options::get()),
	}
}

/// The engine skin of style `s`: Modern 1.0 = V1, every other style V2 (Original and Classic keep the engine pages in 2.0).
pub fn skin_of(s: Style) -> skin::Skin {
	if s == Style::Modern1 { skin::Skin::V1 } else { skin::Skin::V2 }
}

/// The skin last set (0 = not yet, 1 = V1, 2 = V2, 3 = Orbit over the kit): `sync` sets the global skin only when it changes.
static SET: AtomicU8 = AtomicU8::new(0);
pub fn orbit() -> bool { SET.load(Ordering::Relaxed) == 3 }

/// Display frame: the engine skin follows the style (a row change or a file edit within a frame). Returns the style in force.
pub fn sync() -> Style {
	let s = style();
	let want = skin_of(s);
	let code = if s == Style::Modern3 { 3 } else if want == skin::Skin::V2 { 2 } else { 1 };
	if SET.swap(code, Ordering::Relaxed) != code {
		skin::set(want);
	}
	s
}

const MODERN: T5 = ["Modern 2.0", "Moderne 2.0", "Modern 2.0", "Moderno 2.0", "Moderno 2.0"];
const MODERN1: T5 = ["Modern 1.0", "Moderne 1.0", "Modern 1.0", "Moderno 1.0", "Moderno 1.0"];
const ORIGINAL: T5 = ["Original", "Original", "Original", "Original", "Originale"];
const CLASSIC: T5 = ["Classic", "Classique", "Klassisch", "Cl\u{e1}sico", "Classico"];
pub const ID: &str = "menustyle";
const MODERN3: T5 = ["Modern 3.0", "Moderne 3.0", "Modern 3.0", "Moderno 3.0", "Moderno 3.0"];
pub static VALUES: [T5; 5] = [MODERN, ORIGINAL, CLASSIC, MODERN1, MODERN3];

/// The Menu style row (Display tab, System section).
pub static ROWS: [UiRow; 1] = [crate::opt_rows::row(
	ID,
	crate::opt_rows::CH,
	["Menu style", "Style des menus", "Men\u{fc}stil", "Estilo de men\u{fa}s", "Stile dei menu"],
	[
		"Modern 1.0, 2.0 and 3.0 change the PC menu design. In Original, open Options and press Square for PC settings. Classic adds PC Options to the pause menu.",
		"Moderne utilise les menus PC. Original conserve les menus du jeu avec un raccourci Options PC. Classique ajoute une ligne Options PC au menu de pause dor\u{e9}.",
		"Modern verwendet PC-Men\u{fc}s. Original zeigt die Spielmen\u{fc}s mit einer Taste f\u{fc}r PC-Optionen. Klassisch erg\u{e4}nzt das goldene Pausenmen\u{fc} um die Zeile PC-Optionen.",
		"Moderno usa men\u{fa}s de PC. Original conserva los men\u{fa}s del juego con un acceso directo a Opciones de PC. Cl\u{e1}sico a\u{f1}ade una fila Opciones de PC al men\u{fa} de pausa dorado.",
		"Moderno usa i menu per PC. Originale mantiene i menu del gioco con una scorciatoia per Opzioni PC. Classico aggiunge la voce Opzioni PC al menu di pausa dorato.",
	],
	&VALUES,
	4, // a new player's file says modern3 (install_start.rs `FIRST`); a file without the key stays Modern 2.0
	Cost::None,
	None,
)];

/// The row's value (None = not this row).
pub fn get(id: &str) -> Option<i32> {
	(id == ID).then(|| chosen().index())
}

/// Sets the row (saved at once). False = not this row.
pub fn set(id: &str, v: i32) -> bool {
	if id != ID {
		return false;
	}
	let cur = file_style(&crate::options::get());
	if cur.index() == v {
		return true;
	}
	crate::options::write_extras(vec![(ID, Style::from_index(v).key().map(str::to_string))]);
	true
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn words_round_trip_and_unknown_is_none() {
		for s in [Style::Modern, Style::Original, Style::Classic, Style::Modern1, Style::Modern3] {
			assert_eq!(Style::parse(s.key().unwrap_or("modern")), Some(s));
		}
		assert_eq!(Style::parse(" Modern2 "), Some(Style::Modern));
		assert_eq!(Style::parse("CLASSIC"), Some(Style::Classic));
		assert_eq!(Style::parse("bogus"), None);
		assert_eq!(file_style(&PcOptions::parse("")), Style::Modern, "no key = Modern 2.0");
		let mut o = PcOptions::parse("");
		o.extra_set(ID, Some("classic".into()));
		assert_eq!(file_style(&o), Style::Classic);
		o.extra_set(ID, Style::from_index(3).key().map(str::to_string));
		assert_eq!(file_style(&o), Style::Modern1);
		o.extra_set(ID, Some("junk".into()));
		assert_eq!(file_style(&o), Style::Modern);
	}

	#[test]
	fn index_values_and_doors() {
		for i in 0..5 {
			assert_eq!(Style::from_index(i).index(), i);
		}
		assert_eq!(Style::Modern1.index(), 3);
		assert!(Style::Modern.modern() && Style::Modern1.modern() && !Style::Original.modern() && !Style::Classic.modern());
		assert!(!Style::Original.pc_row() && !Style::Modern.pc_row() && Style::Classic.pc_row());
		assert_eq!(skin_of(Style::Modern), skin::Skin::V2);
		assert_eq!(skin_of(Style::Classic), skin::Skin::V2, "engine pages stay 2.0");
		assert_eq!(skin_of(Style::Modern1), skin::Skin::V1);
		assert_eq!(ROWS[0].values.len(), 5);
	}
}
