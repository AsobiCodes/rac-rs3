//! [PC] The graphics card is gone in the middle of play (engine viewer/gpu_lost.rs, no retail counterpart). The emulated machine does not need the card: the
//! console's memory, its GS memory and the sound all live in main memory, so a quick save works without it (only its picture is missing). This
//! file holds what is saved, what the player is told and the new start; the window's part is host/gone.rs.
//! The save gets the next free number, nothing that exists is lost: `quick.r3s`, which holds the newest one for F9, is kept under a number of its
//! own first when no numbered file holds the same. After an error of the drawing itself (`Gone::Errors`) the place may be what causes it: that save
//! gets only a file of its own, F9 keeps the one before. At the title nothing is written (states.rs `save_inner`).
use rac_engine::viewer::gpu_lost::Gone;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// For the new process: when the old one lost the card (seconds since 1970).
const AT_ENV: &str = "RAC3_LOST_AT";
/// Lost again this soon after such a start: no other one is offered.
const AGAIN: Duration = Duration::from_secs(60);

/// What became of the game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Saved {
	Yes(PathBuf),
	/// In a numbered file only, `quick.r3s` is as it was.
	Apart(PathBuf),
	No,
	/// No field had run: there was nothing to save.
	Nothing,
	/// It stood at the title: there was nothing to save, and it starts there.
	Title,
}

const WHY: [[&str; 5]; 4] = [
	["The graphics driver was reset.", "Le pilote graphique a \u{e9}t\u{e9} r\u{e9}initialis\u{e9}.", "Der Grafiktreiber wurde zur\u{fc}ckgesetzt.",
		"El controlador gr\u{e1}fico se ha reiniciado.", "Il driver grafico \u{e8} stato reimpostato."],
	["The graphics card ran out of memory.", "La carte graphique n'a plus de m\u{e9}moire.", "Der Speicher der Grafikkarte ist voll.",
		"La tarjeta gr\u{e1}fica se ha quedado sin memoria.", "La scheda grafica ha esaurito la memoria."],
	["The game's picture stopped because of a graphics error.", "L'image du jeu s'est arr\u{ea}t\u{e9}e \u{e0} cause d'une erreur graphique.",
		"Das Bild des Spiels ist durch einen Grafikfehler stehen geblieben.", "La imagen del juego se detuvo por un error gr\u{e1}fico.",
		"L'immagine del gioco si \u{e8} fermata per un errore grafico."],
	["Files of this planet are missing or damaged. Use Repair in the launcher.",
		"Des fichiers de cette plan\u{e8}te manquent ou sont endommag\u{e9}s. Utilisez Repair dans le lanceur.",
		"Dateien dieses Planeten fehlen oder sind besch\u{e4}digt. Benutze Repair im Launcher.",
		"Faltan archivos de este planeta o est\u{e1}n da\u{f1}ados. Usa Repair en el launcher.",
		"Mancano file di questo pianeta o sono danneggiati. Usa Repair nel launcher."],
];
const YES: [&str; 5] = ["Your game was saved.", "Votre partie a \u{e9}t\u{e9} sauvegard\u{e9}e.", "Dein Spiel wurde gespeichert.", "Tu partida se ha guardado.", "La partita \u{e8} stata salvata."];
const APART: [&str; 5] = [
	"Your game was saved in a file of its own. Your quick save before it (F9) is unchanged.",
	"Votre partie a \u{e9}t\u{e9} sauvegard\u{e9}e dans un fichier \u{e0} part. Votre sauvegarde rapide pr\u{e9}c\u{e9}dente (F9) est inchang\u{e9}e.",
	"Dein Spiel wurde in einer eigenen Datei gespeichert. Dein voriger Schnellspeicherstand (F9) ist unver\u{e4}ndert.",
	"Tu partida se ha guardado en un archivo aparte. Tu guardado r\u{e1}pido anterior (F9) no ha cambiado.",
	"La partita \u{e8} stata salvata in un file a parte. Il salvataggio rapido precedente (F9) \u{e8} invariato.",
];
const FROM_THERE: [&str; 5] = [
	"\"Start again\" goes on from the new one.",
	"\u{ab} Relancer \u{bb} reprend \u{e0} partir de la nouvelle.",
	"\u{201e}Neu starten\u{201c} macht mit dem neuen weiter.",
	"\u{ab}Reiniciar\u{bb} contin\u{fa}a desde la nueva.",
	"\u{ab}Riavvia\u{bb} riprende da quella nuova.",
];
const NO: [&str; 5] = [
	"Your game could NOT be saved. What you played since your last save is lost.",
	"Votre partie n'a PAS pu \u{ea}tre sauvegard\u{e9}e. Ce que vous avez jou\u{e9} depuis votre derni\u{e8}re sauvegarde est perdu.",
	"Dein Spiel konnte NICHT gespeichert werden. Was du seit dem letzten Speichern gespielt hast, ist verloren.",
	"Tu partida NO se ha podido guardar. Lo jugado desde el \u{fa}ltimo guardado se ha perdido.",
	"NON \u{e8} stato possibile salvare la partita. I progressi dall'ultimo salvataggio sono persi.",
];
const TWICE: [&str; 5] = [
	"It happened again right after the new start. Restart the PC, or update the graphics driver, before you play on.",
	"Cela s'est reproduit juste apr\u{e8}s le red\u{e9}marrage. Red\u{e9}marrez le PC ou mettez \u{e0} jour le pilote graphique avant de continuer.",
	"Es ist gleich nach dem neuen Start wieder passiert. Starte den PC neu oder aktualisiere den Grafiktreiber, bevor du weiterspielst.",
	"Ha vuelto a ocurrir justo despu\u{e9}s de reiniciar. Reinicia el PC o actualiza el controlador gr\u{e1}fico antes de seguir jugando.",
	"\u{c8} successo di nuovo subito dopo il riavvio. Riavvia il PC o aggiorna il driver grafico prima di continuare.",
];
pub(crate) const START: [&str; 5] = ["Start again", "Relancer", "Neu starten", "Reiniciar", "Riavvia"];
pub(crate) const CLOSE: [&str; 5] = ["Close", "Fermer", "Schlie\u{df}en", "Cerrar", "Chiudi"];

/// The message in language `l`; `again` = a new start is offered.
pub(crate) fn text(why: Gone, saved: &Saved, again: bool, l: usize) -> String {
	let l = l.min(4);
	let mut s = WHY[why as usize][l].to_string();
	match saved {
		Saved::Yes(_) => s = format!("{s} {}", YES[l]),
		Saved::No => s = format!("{s}\n\n{}", NO[l]),
		Saved::Apart(_) if again => s = format!("{s}\n\n{} {}", APART[l], FROM_THERE[l]),
		Saved::Apart(_) => s = format!("{s}\n\n{}", APART[l]),
		Saved::Nothing | Saved::Title => {}
	}
	if !again {
		s = format!("{s}\n\n{}", TWICE[l]);
	}
	s
}

fn now() -> u64 {
	SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn offer_at(last: Option<&str>, now: u64) -> bool {
	last.and_then(|v| v.trim().parse::<u64>().ok()).is_none_or(|t| now.saturating_sub(t) >= AGAIN.as_secs())
}

/// A new start may be offered: this one is not itself the start after a loss of the last minute.
pub(crate) fn offer() -> bool {
	offer_at(std::env::var(AT_ENV).ok().as_deref(), now())
}

/// Game thread, before the save. False: what `quick.r3s` holds could not be kept, so nothing may be written over it.
pub(crate) fn before_save() -> bool {
	match crate::quick_keep::keep_newest(&crate::states::quick_file()) {
		Ok(()) => true,
		Err(e) => {
			eprintln!("rac3-play: the quick save before could not be kept ({e}): nothing is saved");
			false
		}
	}
}

/// Window, before the save is asked for.
pub(crate) fn ask(why: Gone) {
	crate::quick_keep::forget_last();
	crate::states::mark_rescue(why == Gone::Errors);
}

/// After it: the file (`quick.r3s` itself when a full disk had no room for the numbered copy), None = there is none.
pub(crate) fn after_save() -> Option<PathBuf> {
	crate::quick_keep::last()
}

/// What `after_save` found, for the message and the new start.
pub(crate) fn outcome(file: Option<PathBuf>, title: bool, quick: &std::path::Path, why: Gone) -> Saved {
	match file {
		// An F5 of the player that was on its way already went into `quick.r3s`: a numbered copy of that looks the same and is as good.
		Some(p) if why == Gone::Errors && p != quick => Saved::Apart(p),
		Some(p) => Saved::Yes(p),
		None if title => Saved::Title,
		None => Saved::No,
	}
}

/// This exe again, as F9 does it: with the save, or from the start of this run when nothing was played, or from the title.
pub(crate) fn start_again(saved: &Saved) -> bool {
	let Ok(exe) = std::env::current_exe() else { return false };
	let mut c = std::process::Command::new(exe);
	c.args(std::env::args().skip(1)).env(crate::states::PARENT_ENV, std::process::id().to_string()).env(AT_ENV, now().to_string());
	for k in ["RAC3_QLOAD_AT", "RAC3_QSAVE_AT", "RAC3_TRAVEL"] {
		c.env_remove(k);
	}
	match saved {
		Saved::Yes(p) | Saved::Apart(p) => drop(c.env("RAC3_STATE", p)),
		Saved::No | Saved::Title => drop(c.env_remove("RAC3_STATE")),
		Saved::Nothing => {}
	}
	match c.spawn() {
		Ok(_) => {
			eprintln!("rac3-play: graphics card lost: starting again ({saved:?})");
			rac_engine::closing::hand_over();
			true
		}
		Err(e) => {
			eprintln!("rac3-play: graphics card lost: no new start: {e}");
			false
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_message_says_what_happened_to_the_game() {
		let yes = Saved::Yes("quick_0007.r3s".into());
		assert_eq!(text(Gone::Reset, &yes, true, 0), "The graphics driver was reset. Your game was saved.");
		assert_eq!(text(Gone::Reset, &Saved::Nothing, true, 0), "The graphics driver was reset.");
		assert!(text(Gone::Memory, &Saved::No, true, 0).contains("could NOT be saved"));
		for l in 0..5 {
			assert!(text(Gone::Errors, &yes, false, l).ends_with(TWICE[l]));
			assert!(!text(Gone::Errors, &Saved::No, true, l).contains(YES[l]));
		}
	}

	#[test]
	fn what_became_of_the_save() {
		let (q, n) = (std::path::Path::new("p/quick.r3s"), PathBuf::from("p/quicksaves/quick_0088.r3s"));
		assert_eq!(outcome(Some(n.clone()), false, q, Gone::Reset), Saved::Yes(n.clone()));
		assert_eq!(outcome(Some(q.into()), false, q, Gone::Reset), Saved::Yes(q.into()), "no room for the numbered copy");
		assert_eq!(outcome(Some(n.clone()), false, q, Gone::Errors), Saved::Apart(n.clone()));
		assert_eq!(outcome(None, true, q, Gone::Errors), Saved::Title);
		assert_eq!(outcome(None, false, q, Gone::Memory), Saved::No);
		assert_eq!(text(Gone::Reset, &Saved::Title, true, 0), "The graphics driver was reset.");
		for l in 0..5 {
			let (a, b) = (text(Gone::Errors, &Saved::Apart(n.clone()), true, l), text(Gone::Errors, &Saved::Apart(n.clone()), false, l));
			assert!(a.contains("F9") && a.contains(START[l]) && !b.contains(FROM_THERE[l]) && b.ends_with(TWICE[l]));
		}
	}

	#[test]
	fn no_second_start_within_a_minute() {
		assert!(offer_at(None, 5000));
		assert!(!offer_at(Some("4990"), 5000));
		assert!(!offer_at(Some("5003"), 5000), "a clock that was set back");
		assert!(offer_at(Some("4940"), 5000));
		assert!(offer_at(Some("x"), 5000));
	}
}
