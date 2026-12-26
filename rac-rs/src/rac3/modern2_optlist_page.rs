//! [PC] [b23 P1] The Modern 2.0 Options list page, pure builder (R&C2's `modern_optlist_page.rs`): the pause shell (the root's tab bar
//! with the Options tab selected), the five retail rows as a rows panel, the Quit box over it while asked.
use crate::modern2_optlist::Facts;
use crate::modern2_pause::{self, Look};
use crate::pause_root::Facts as Root;
use rac_engine::ui::keycaps::{self, Cap};
use rac_engine::ui::kit::page::{Dialog, DialogButton, PageRow, PageScreen, Panel};
use rac_engine::ui::prim::Symbol;
use rac_engine::ui::T5;

/// The retail Options list's rows [C our notes]: Save, Load, Controls / Camera, Audio / Visual, Quit Game.
pub const ROWS: [T5; 5] = [
	["Save", "Sauvegarder", "Speichern", "Guardar", "Salva"],
	["Load", "Charger", "Laden", "Cargar", "Carica"],
	["Controls / Camera", "Commandes / Cam\u{e9}ra", "Steuerung / Kamera", "Controles / C\u{e1}mara", "Comandi / Telecamera"],
	["Audio / Visual", "Audio / Vid\u{e9}o", "Audio / Video", "Audio / V\u{ed}deo", "Audio / Video"],
	["Quit Game", "Quitter le jeu", "Spiel beenden", "Salir del juego", "Esci dal gioco"],
];
/// The retail box's question [C picture p1_q1: "Are you sure you want to quit your current game?"].
pub const QUIT_ASK: T5 = [
	"Are you sure you want to quit your current game?",
	"Voulez-vous vraiment quitter la partie en cours ?",
	"M\u{f6}chtest du das aktuelle Spiel wirklich beenden?",
	"\u{bf}Seguro que quieres salir de la partida actual?",
	"Vuoi davvero uscire dalla partita in corso?",
];
pub const YES: T5 = ["Yes", "Oui", "Ja", "S\u{ed}", "S\u{ec}"];
pub const NO: T5 = ["No", "Non", "Nein", "No", "No"];
/// The root row text id of Options [C pause_root.rs].
pub const OPTIONS_ID: u32 = 0x107;

pub fn word(t: &T5, lang: usize) -> String {
	t[lang.min(4)].to_string()
}

/// The Yes / No box: Cross / Enter = Yes, Triangle / Esc = No.
pub fn dialog(lang: usize, line: &T5) -> Dialog {
	let b = |symbol, cap, t: &T5| DialogButton { symbol, key: keycaps::name(cap).to_string(), text: word(t, lang) };
	Dialog { lines: vec![word(line, lang)], buttons: vec![b(Symbol::Cross, Cap::Enter, &YES), b(Symbol::Triangle, Cap::Esc, &NO)] }
}

pub fn page(root: &Root, f: &Facts, look: Look) -> PageScreen {
	let lang = look.lang;
	let screen = modern2_pause::branch(root, look, OPTIONS_ID, !f.ask);
	let caption = screen.menu.iter().find(|m| m.selected).map(|m| m.text.clone()).unwrap_or_else(|| modern2_pause::pc_word(OPTIONS_ID, lang));
	let rows = ROWS.iter().enumerate().map(|(i, t)| PageRow { label: f.pal.as_ref().map_or_else(|| word(t, lang), |p| p.get(i).to_owned()), selected: i == f.cur, ..Default::default() }).collect();
	PageScreen { panel: Panel::Rows { caption, rows }, dialog: f.ask.then(|| dialog(lang, &QUIT_ASK)), ..screen }
}
