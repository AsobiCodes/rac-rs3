//! [PC] [b25 P1b] The Modern 2.0 Save / Load page, pure builder (modern2_save.rs `Facts`; R&C2's `modern_load_page.rs` cards): the
//! pause shell with the Options tab selected, four slot cards (planet, saved, play time, bolts), the overwrite question and the
//! card-access message as the kit's dialog.
//! [b72 X2] `challenge`: the same cards and boxes for the Challenge Save screen after the end of the game (no pause root under it:
//! its own header with no tabs).
use crate::modern2_optlist_page::{dialog, word, OPTIONS_ID, ROWS as OPT_ROWS};
use crate::modern2_pause::{self, Look};
use crate::modern2_save::{Facts, Mode};
use crate::pause_root::Facts as Root;
use rac_engine::ui::kit::page::{Dialog, PageRow, PageScreen, Panel, Stat};
use rac_engine::ui::kit::roots::header;
use rac_engine::ui::kit::shell::Shell;
use rac_engine::ui::T5;

/// [b72 X2] Retail's caption is "CHALLENGE SAVE" [C picture q268, English]; the other languages are ours [I].
pub const CHALLENGE: T5 = ["Challenge Save", "Sauvegarde du d\u{e9}fi", "Herausforderung speichern", "Guardar desaf\u{ed}o", "Salva sfida"];
pub const EMPTY: T5 = ["Empty", "Vide", "Leer", "Vac\u{ed}o", "Vuoto"];
pub const BOLTS: T5 = ["Bolts", "Boulons", "Bolzen", "Tornillos", "Bulloni"];
pub const SAVED: T5 = ["Saved", "Sauvegard\u{e9}", "Gespeichert", "Guardado", "Salvato"];
pub const PLAY_TIME: T5 = ["Play time", "Temps de jeu", "Spielzeit", "Tiempo de juego", "Tempo di gioco"];
pub const OVERWRITE: T5 = [
	"This slot already holds a saved game. Save over it?",
	"Cet emplacement contient d\u{e9}j\u{e0} une partie. La remplacer ?",
	"Hier liegt schon ein Spielstand. Dar\u{fc}ber speichern?",
	"Este espacio ya tiene una partida. \u{bf}Guardar encima?",
	"Questo spazio contiene gi\u{e0} una partita. Salvare sopra?",
];
/// The four slot cards, the cursor slot selected.
pub fn cards(f: &Facts, lang: usize) -> Vec<PageRow> {
	let st = |l: &T5, v: &str| Stat { label: word(l, lang), value: v.to_string() };
	f.slots
		.iter()
		.enumerate()
		.map(|(i, s)| {
			if s.empty {
				PageRow { label: format!("{}  {}", i + 1, word(&EMPTY, lang)), selected: i == f.cur, dim: true, ..Default::default() }
			} else {
				PageRow { label: format!("{}  {}", i + 1, s.name), stats: vec![st(&BOLTS, &s.bolts), st(&PLAY_TIME, &s.time), st(&SAVED, &s.date)], selected: i == f.cur, ..Default::default() }
			}
		})
		.collect()
}

/// The box over the cards, if any.
pub fn box_for(f: &Facts, lang: usize) -> Option<Dialog> {
	match f.mode {
		Mode::None => None,
		Mode::Ask => {
			let mut d = dialog(lang, &OVERWRITE);
			d.buttons[0].symbol = rac_engine::ui::prim::Symbol::Circle;
			Some(d)
		}
		Mode::Busy | Mode::Checking => None,
	}
}

pub fn page(root: &Root, f: &Facts, look: Look) -> PageScreen {
	let lang = look.lang;
	let idle = f.mode == Mode::None;
	let screen = modern2_pause::branch(root, look, OPTIONS_ID, idle);
	let caption = word(&OPT_ROWS[if f.kind.saves() { 0 } else { 1 }], lang);
	let panel = Panel::Cards { caption, side: String::new(), cards: cards(f, lang), extra: None };
	PageScreen { panel, dialog: box_for(f, lang), ..screen }
}

/// [b72 X2] The Challenge Save page: no pause root under it, so its own header (caption, bolts, no tabs) over the same slot cards
/// and the same overwrite / saving boxes as the pause Save page.
pub fn challenge(f: &Facts, bolts: u32, look: Look) -> PageScreen {
	let lang = look.lang;
	let caption = word(&CHALLENGE, lang);
	let shell = Shell { label: caption.clone(), ..header(lang, String::new(), bolts) };
	let screen = look.pause(Vec::new(), shell);
	let panel = Panel::Cards { caption, side: String::new(), cards: cards(f, lang), extra: None };
	PageScreen { panel, dialog: box_for(f, lang), ..screen }
}
