//! Native front end. The title menu column doubles as the slot page navigation.
use crate::modern2_optlist_page::word;
use crate::qm_ask::dialog;
use crate::modern2_pause::Look;
use crate::modern2_title::Facts;
use rac_engine::ui::kit::page::PageScreen;
use rac_engine::ui::T5;

pub const ROWS: [T5; 5] = [
	["New game", "Nouvelle partie", "Neues Spiel", "Nueva partida", "Nuova partita"],
	["Load game", "Charger", "Laden", "Cargar", "Carica"],
	["Options", "Options", "Optionen", "Opciones", "Opzioni"],
	["PC Options", "PC Options", "PC Options", "PC Options", "PC Options"],
	["Quit", "Quitter", "Beenden", "Salir", "Esci"],
];
pub const QUIT_ASK: T5 = [
	"Quit the game?",
	"Quitter le jeu ?",
	"Das Spiel beenden?",
	"\u{bf}Salir del juego?",
	"Uscire dal gioco?",
];

pub fn column(look: Look, sel: usize, live: bool) -> PageScreen {
	let mut rows = ROWS;
	if !crate::nm1_slots::safe_new_game() {
		rows[0] = ["Play", "Jouer", "Spielen", "Jugar", "Gioca"];
	}
	look.title(rows.iter().map(|t| word(t, look.lang)), sel, live)
}

pub fn page(f: &Facts, look: Look) -> PageScreen {
	let mut page = column(look, f.sel, !f.ask);
	page.hints.truncate(1); // No Back action on the title root.
	page.dialog = f.ask.then(|| dialog(look.lang, &QUIT_ASK));
	page
}
