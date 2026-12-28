//! [PC] The Cheats tab: three separate skips (off by default), Ammo Max (ammo_max.rs) and Debug mode (p4.rs). section_skip.rs asks `on`.
//! Before 0.6.2 one key `skipminigames` held the comics and the Hacker puzzles: a file that still has it on counts as both on until a
//! row is changed; then the row's own key is written ("on" / "off"), so Off wins over the old key, which stays in the file.
pub(crate) mod saber;

use crate::opt_rows::{row, OFF, ON, TOG};
use rac_engine::pcopts::PcOptions;
use rac_engine::ui::{Cost, UiRow, T5};

pub const COMICS: &str = "skipcomics";
pub const HACKER: &str = "skiphacker";
pub const CLANK: &str = "skipclank";
const OLD: &str = "skipminigames";

pub const T_CHEATS: T5 = ["Cheats", "Triches", "Cheats", "Trucos", "Trucchi"];
pub const S_SKIPS: T5 = ["Skip parts of the game", "Passer des parties du jeu", "Spielteile überspringen", "Saltar partes del juego", "Salta parti del gioco"];
pub const S_HELP: T5 = ["Ammo and testing", "Munitions et tests", "Munition und Tests", "Munición y pruebas", "Munizioni e test"];

const fn skip(id: &'static str, label: T5, desc: T5) -> UiRow {
	row(id, TOG, label, desc, &[OFF, ON], 0, Cost::None, None)
}

pub static ROWS: [UiRow; 3] = [
	skip(COMICS,
		["Skip Qwark Comics", "Passer les vidéo-BD de Qwark", "Qwark-Comics überspringen", "Saltar los cómics de Qwark", "Salta i fumetti di Qwark"],
		[
			"A Qwark vid-comic ends as won as soon as it starts. The story goes on as usual.",
			"Une vidéo-BD de Qwark se termine en victoire dès son début. L'histoire continue normalement.",
			"Ein Qwark-Vid-Comic endet gleich nach dem Start als gewonnen. Die Geschichte geht normal weiter.",
			"Un videocómic de Qwark termina como ganado nada más empezar. La historia sigue con normalidad.",
			"Un videofumetto di Qwark finisce come vinto appena inizia. La storia prosegue normalmente.",
		]),
	skip(HACKER,
		["Skip Hacker Minigames", "Passer les piratages", "Hacker-Minispiele überspringen", "Saltar los minijuegos del Hacker", "Salta i minigiochi dell'Hacker"],
		[
			"The puzzles of the Hacker gadget solve themselves.",
			"Les puzzles du gadget Hacker se résolvent tout seuls.",
			"Die Rätsel des Hacker-Geräts lösen sich von selbst.",
			"Los puzles del artilugio Hacker se resuelven solos.",
			"I rompicapi del gadget Hacker si risolvono da soli.",
		]),
	skip(CLANK,
		["Skip Clank Sections", "Passer les phases de Clank", "Clank-Abschnitte überspringen", "Saltar las secciones de Clank", "Salta le sezioni di Clank"],
		[
			"Goes straight to the end of the parts you play as Clank or Giant Clank.",
			"Va directement à la fin des phases jouées avec Clank ou Clank géant.",
			"Springt direkt ans Ende der Teile, die du als Clank oder Riesen-Clank spielst.",
			"Va directamente al final de las partes en las que juegas con Clank o Clank gigante.",
			"Va subito alla fine delle parti in cui giochi con Clank o Clank gigante.",
		]),
];

/// The skip `id` is on: its own key, else the old common one.
pub fn on(o: &PcOptions, id: &str) -> bool {
	let is = |v: &str| v.trim().eq_ignore_ascii_case("on");
	match o.extra_get(id) {
		Some(v) => is(v),
		None => matches!(id, COMICS | HACKER) && o.extra_get(OLD).is_some_and(is),
	}
}

/// `opt_rows::value` hook: None = not this row.
pub fn value(o: &PcOptions, id: &str) -> Option<i32> {
	matches!(id, COMICS | HACKER | CLANK).then(|| on(o, id) as i32)
}

/// `opt_rows::apply` hook: false = not this row.
pub fn apply(o: &mut PcOptions, id: &str, v: i32) -> bool {
	if !matches!(id, COMICS | HACKER | CLANK) {
		return false;
	}
	o.extra_set(id, Some(if v != 0 { "on" } else { "off" }.to_string()));
	true
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_old_key_counts_for_both_until_a_row_is_changed() {
		assert!(ROWS.iter().all(|r| value(&PcOptions::parse(""), r.id) == Some(0)));
		let mut o = PcOptions::parse("skipminigames=on\n");
		assert_eq!([COMICS, HACKER, CLANK].map(|k| on(&o, k)), [true, true, false]);
		assert!(apply(&mut o, COMICS, 0));
		let o = PcOptions::parse(&o.to_text());
		assert_eq!([COMICS, HACKER, CLANK].map(|k| on(&o, k)), [false, true, false]);
	}
}
