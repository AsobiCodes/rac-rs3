//! [PC] [b33 NM1] The native front end's Load game / New game slot page, pure builder: the title shell, P1b's slot cards
//! (modern2_save_page.rs `cards`: planet, bolts, play time, saved date) and its boxes (overwrite question, loading / saving), plus
//! our "Checking Memory Card" box while retail reads the card.
use crate::modern2_optlist_page::word;
use crate::modern2_pause::{Look, BACK, SELECT};
use crate::modern2_save_page::{box_for, cards};
use crate::modern2_title_page::{column, ROWS};
use crate::nm1_slots::{Phase, View, Want};
use rac_engine::ui::kit::data::{Hint, HintKind};
use rac_engine::ui::kit::page::{PageScreen, Panel};
use rac_engine::ui::T5;

pub const NEW_GAME: T5 = ["New game: choose a save slot", "Nouvelle partie : choisir un emplacement", "Neues Spiel: Speicherplatz w\u{e4}hlen", "Nueva partida: elige una ranura", "Nuova partita: scegli uno slot"];

pub fn page(v: &View, look: Look) -> PageScreen {
	let lang = look.lang;
	let f = v.facts();
	let caption = if v.want == Want::Load { word(&ROWS[1], lang) } else { word(&NEW_GAME, lang) };
	let title = column(look, usize::from(v.want == Want::Load), false);
    // The slot callback array becomes active before the four card labels.
    // Do not expose partial records or a removable-media prompt.
    let waiting = v.phase == Phase::Wait || (v.phase == Phase::Pick && v.slots.len() < 4);
	let hints = if v.phase == Phase::Pick && !waiting { vec![Hint { kind: HintKind::Change, text: word(&SELECT, lang) }, Hint { kind: HintKind::Back, text: word(&BACK, lang) }] } else { Vec::new() };
	let mut dialog = if waiting { None } else { box_for(&f, lang) };
	if v.want == Want::New && let Some(d) = dialog.as_mut() && crate::nm1_slots::safe_new_game() {
		// Say which slot and what will replace it even if the card was
		// unreadable when the game raised its own overwrite question.
		const REPLACE: T5 = [
			"Starting a new game will replace your save in slot #. Continue?",
			"Une nouvelle partie remplacera la sauvegarde de l'emplacement #. Continuer ?",
			"Ein neues Spiel ersetzt den Spielstand auf Platz #. Fortfahren?",
			"Una nueva partida sustituir\u{e1} la partida de la ranura #. \u{bf}Continuar?",
			"Una nuova partita sostituir\u{e0} il salvataggio nello slot #. Continuare?",
		];
		d.lines = vec![word(&REPLACE, lang).replace('#', &(v.cur + 1).to_string())];
		d.buttons[0].text = word(&["Overwrite", "\u{c9}craser", "\u{dc}berschreiben", "Sobrescribir", "Sovrascrivi"], lang);
		d.buttons[1].text = word(&["Cancel", "Annuler", "Abbrechen", "Cancelar", "Annulla"], lang);
	}
	let cards = if waiting { Vec::new() } else { cards(&f, lang) };
	PageScreen {
		panel: Panel::Cards { caption, side: String::new(), cards, extra: None },
		hints,
		dialog,
		..title
	}
}
