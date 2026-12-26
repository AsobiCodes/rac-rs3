//! [PC] What the player is told about his saves, in the picture and in the game's language (engine omni/slot_keep.rs `Told`): the look of the
//! game's own pop-ups. A save is mostly made on a page that covers the picture, so a note waits for the world and runs its time there.
use rac_engine::omni::slot_keep::{told, Told};
use rac_engine::ui::popup::{paint, At, Popup};
use rac_engine::ui::retail_text::Span;
use rac_engine::viewer::Gpu;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const SHOWN: Duration = Duration::from_secs(12);
/// A longer gap between two pictures (a loading screen) does not count as shown.
const STEP: Duration = Duration::from_millis(100);

struct Note {
	words: [&'static str; 5],
	seen: Duration,
	last: Instant,
}
static NOTE: Mutex<Option<Note>> = Mutex::new(None);

fn words(t: Told) -> [&'static str; 5] {
	match t {
		Told::NoData => [
			"This quick save holds no mod progress. What you earn from here on is stored with your next save. To get the old progress back, load a save slot now.",
			"Cette sauvegarde rapide ne contient aucune progression du mod. Vos nouveaux gains seront enregistr\u{e9}s \u{e0} la prochaine sauvegarde. Pour retrouver l'ancienne progression, chargez une sauvegarde maintenant.",
			"Dieser Schnellspielstand enth\u{e4}lt keinen Mod-Fortschritt. Was du ab jetzt verdienst, wird beim n\u{e4}chsten Speichern gesichert. F\u{fc}r den alten Fortschritt lade jetzt einen Spielstand.",
			"Este guardado r\u{e1}pido no contiene progreso del mod. Lo que ganes desde ahora se guardar\u{e1} con tu pr\u{f3}xima partida. Para recuperar el progreso anterior, carga una partida ahora.",
			"Questo salvataggio rapido non contiene progressi della mod. Ci\u{f2} che ottieni da ora sar\u{e0} salvato al prossimo salvataggio. Per riavere i vecchi progressi, carica ora un salvataggio.",
		],
		Told::LeftAlone => [
			"Game saved. The mod progress in this slot was left as it was: nothing new has been earned since the quick load.",
			"Partie sauvegard\u{e9}e. La progression du mod de cet emplacement est inchang\u{e9}e : rien de nouveau depuis le chargement rapide.",
			"Spiel gespeichert. Der Mod-Fortschritt in diesem Platz blieb unver\u{e4}ndert: Seit dem Schnellladen wurde nichts Neues verdient.",
			"Partida guardada. El progreso del mod en este espacio no ha cambiado: no has ganado nada nuevo desde la carga r\u{e1}pida.",
			"Partita salvata. I progressi della mod in questo spazio non sono cambiati: nulla di nuovo dal caricamento rapido.",
		],
		Told::Stored => [
			"Your new mod progress is stored in this slot. The older progress it held is kept as a copy in the player folder (omni).",
			"Votre nouvelle progression du mod est enregistr\u{e9}e. L'ancienne est conserv\u{e9}e en copie dans le dossier du joueur (omni).",
			"Dein neuer Mod-Fortschritt ist gespeichert. Der \u{e4}ltere bleibt als Kopie im Spielerordner (omni).",
			"Tu nuevo progreso del mod est\u{e1} guardado. El anterior se conserva como copia en la carpeta del jugador (omni).",
			"I tuoi nuovi progressi della mod sono salvati. Quelli precedenti restano come copia nella cartella giocatore (omni).",
		],
		Told::NotStored => [
			"The mod progress was NOT stored in this slot, what it held before is untouched. Check the free disk space, then save again.",
			"La progression du mod n'a PAS \u{e9}t\u{e9} enregistr\u{e9}e : l'ancienne reste intacte. V\u{e9}rifiez l'espace disque, puis sauvegardez \u{e0} nouveau.",
			"Der Mod-Fortschritt wurde NICHT gespeichert, der \u{e4}ltere in diesem Platz ist unver\u{e4}ndert. Pr\u{fc}fe den freien Speicherplatz und speichere erneut.",
			"El progreso del mod NO se ha guardado; el anterior sigue intacto. Comprueba el espacio en disco y guarda de nuevo.",
			"I progressi della mod NON sono stati salvati; quelli precedenti sono intatti. Controlla lo spazio su disco e salva di nuovo.",
		],
		Told::Bare => [
			"The mod progress could NOT be stored in this quick save, so it has a file of its own. F9 still loads the one before. Check the free disk space, then save again.",
			"Sauvegarde rapide SANS la progression du mod, gard\u{e9}e \u{e0} part. F9 charge toujours la pr\u{e9}c\u{e9}dente. V\u{e9}rifiez l'espace disque, puis sauvegardez \u{e0} nouveau.",
			"Schnellspielstand OHNE den Mod-Fortschritt, als eigene Datei. F9 l\u{e4}dt weiter den davor. Pr\u{fc}fe den freien Speicherplatz und speichere erneut.",
			"Guardado r\u{e1}pido SIN el progreso del mod, en un archivo aparte. F9 sigue cargando el anterior. Comprueba el espacio en disco y guarda de nuevo.",
			"Salvataggio rapido SENZA i progressi della mod, in un file a parte. F9 carica ancora quello precedente. Controlla lo spazio su disco e salva di nuovo.",
		],
		Told::Unread => [
			"The mod progress of this save could not be read: another program uses the file. It is not lost. Load the save again.",
			"La progression du mod de cette sauvegarde n'a pas pu \u{ea}tre lue : un autre programme utilise le fichier. Rien n'est perdu. Rechargez la sauvegarde.",
			"Der Mod-Fortschritt dieses Spielstands konnte nicht gelesen werden: Ein anderes Programm benutzt die Datei. Nichts ist verloren. Lade den Spielstand erneut.",
			"No se pudo leer el progreso del mod de esta partida: otro programa usa el archivo. No se ha perdido nada. Vuelve a cargar la partida.",
			"Impossibile leggere i progressi della mod di questo salvataggio: un altro programma usa il file. Nulla \u{e8} perso. Ricarica il salvataggio.",
		],
	}
}

/// `card_other_<date>.mcd` was made (engine card_safe.rs).
const OTHER_CARD: [&str; 5] = [
	"Another copy of the game also saved into this player folder. No save is lost: the other saves are in a card_other file there. Play with one copy at a time.",
	"Une autre copie du jeu a aussi sauvegard\u{e9} dans ce dossier de joueur. Rien n'est perdu : ces sauvegardes sont dans un fichier card_other. N'ouvrez qu'une copie \u{e0} la fois.",
	"Eine andere Kopie des Spiels hat auch in diesen Spielerordner gespeichert. Nichts ist verloren: Diese Spielst\u{e4}nde liegen dort in einer card_other-Datei. Spiele immer nur mit einer Kopie.",
	"Otra copia del juego tambi\u{e9}n guard\u{f3} en esta carpeta de jugador. No se ha perdido nada: esas partidas est\u{e1}n en un archivo card_other. Usa solo una copia a la vez.",
	"Anche un'altra copia del gioco ha salvato in questa cartella giocatore. Nulla \u{e8} perso: quei salvataggi sono in un file card_other. Usa una sola copia alla volta.",
];

/// Every redraw, after the pages. `world`: the 3D world is the picture.
pub(crate) fn draw(g: &mut Gpu, world: bool) {
	let Ok(mut note) = NOTE.lock() else { return };
	// One after the other: the second waits in the engine until the first was read.
	if let Some(words) = told().map(words).or_else(|| (note.is_none() && rac_engine::card_safe::other_card()).then_some(OTHER_CARD)) {
		eprintln!("rac3-play: note: {}", words[0]);
		*note = Some(Note { words, seen: Duration::ZERO, last: Instant::now() });
	}
	let Some(n) = note.as_mut() else { return };
	let step = n.last.elapsed().min(STEP);
	n.last = Instant::now();
	if !world || crate::menu_keys::paused() || crate::pause_root::up() || rac_engine::ui::is_open() || crate::omni_pc::modal() {
		return;
	}
	n.seen += step;
	if n.seen > SHOWN {
		*note = None;
		return;
	}
	let left = (SHOWN - n.seen).as_secs_f32();
	let alpha = (n.seen.as_secs_f32() / 0.3).min(left / 0.5).clamp(0.02, 1.);
	let mut out = Vec::new();
	let p = Popup { rows: vec![vec![Span::Text(crate::l10n::word(&n.words))]], alpha, ..Popup::default() };
	let (w, h) = (g.config.width, g.config.height);
	paint(&mut out, &p, w, h, At::Below(116.));
	g.ui_gpu.append_world_hud(out);
}
