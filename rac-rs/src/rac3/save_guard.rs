//! [PC] The player's saves against a second game, a locked and a damaged file: the rules of R&C3 round engine/card_safe.rs, game_lock.rs and
//! omni/slot_keep.rs, and what the player is told. The language of the game is not known yet when a box is up: all five are in it.
use ee_oracle::mc;
use rac_engine::{card_safe, game_lock, gscap_guard};
use std::path::Path;
use std::time::Duration;

const RUNNING: &str = "Ratchet & Clank 3 is already running with this player folder. Close it first, or saves would be lost.\n\n\
Ratchet & Clank 3 est d\u{e9}j\u{e0} lanc\u{e9} avec ce dossier de joueur. Fermez-le d'abord, sinon des sauvegardes seraient perdues.\n\n\
Ratchet & Clank 3 l\u{e4}uft bereits mit diesem Spielerordner. Bitte zuerst beenden, sonst gehen Spielst\u{e4}nde verloren.\n\n\
Ratchet & Clank 3 ya se est\u{e1} ejecutando con esta carpeta de jugador. Ci\u{e9}rralo primero o se perder\u{ed}an partidas.\n\n\
Ratchet & Clank 3 \u{e8} gi\u{e0} in esecuzione con questa cartella giocatore. Chiudilo prima, o i salvataggi andrebbero persi.";
const LOCKED: &str = "The save file (card.mcd) is in use by another program and cannot be read. Close that program and try again. Your saves are not changed.\n\n\
Le fichier de sauvegarde (card.mcd) est utilis\u{e9} par un autre programme. Fermez ce programme et r\u{e9}essayez. Vos sauvegardes restent intactes.\n\n\
Die Speicherdatei (card.mcd) wird von einem anderen Programm benutzt. Bitte dieses schlie\u{df}en und erneut versuchen. Die Spielst\u{e4}nde bleiben unver\u{e4}ndert.\n\n\
Otro programa est\u{e1} usando el archivo de guardado (card.mcd). Ci\u{e9}rralo e int\u{e9}ntalo de nuevo. Tus partidas no han cambiado.\n\n\
Il file di salvataggio (card.mcd) \u{e8} usato da un altro programma. Chiudilo e riprova. I tuoi salvataggi non sono cambiati.";

/// Runs of ours without a window: no box, and a second one on the same test folder only says so.
fn hidden() -> bool {
	std::env::var_os("RAC_TEST_WINDOW").is_some_and(|v| v == "hidden")
}

/// Before the log and everything else of the player folder. `child`: the new process of a quick load; the old one may still wait for the driver.
pub fn lock(player: &Path, child: bool) -> Result<(), String> {
	let mut wait = Duration::from_secs(if child { 30 } else { 5 });
	while !game_lock::take(player, wait) {
		if hidden() {
			eprintln!("rac3-play: another game uses {}, a test run goes on", player.display());
			return Ok(());
		}
		if !gscap_guard::retry_box(RUNNING) {
			return Err(format!("another game uses {}", player.display()));
		}
		wait = Duration::from_secs(5);
	}
	Ok(())
}

/// The card, waited for as long as the player wants. Err: he gave up; the file was not touched.
fn read(path: &Path) -> Result<Option<Vec<u8>>, String> {
	loop {
		match card_safe::read(path, mc::persist_whole, Duration::from_secs(8)) {
			Err(e) if hidden() || !gscap_guard::retry_box(LOCKED) => return Err(format!("{}: {e}", path.display())),
			Err(_) => {}
			r => return r,
		}
	}
}

/// Once per start: the card can be read, a damaged one is put right, and copies of it and of our last one lie in `backup` (not for each quick load).
pub fn start(path: &Path, child: bool) -> Result<(), String> {
	if let Some(b) = read(path)?.filter(|_| !child) {
		card_safe::at_start(path, &b, mc::persist_whole, crate::card_slots::lost);
	}
	card_safe::tell_others(path);
	Ok(())
}

/// The card server asks here from now on.
pub fn card() {
	mc::set_guard(mc::Guard {
		read: |p| {
			read(Path::new(p)).unwrap_or_else(|e| {
				// An empty card in place of a locked one would be written over it later: the game ends instead.
				eprintln!("rac3-play: memory card: {e}");
				rac_engine::closing::end(1)
			})
		},
		before: |p, b| card_safe::before(Path::new(p), b),
		after: |p, b| card_safe::after(Path::new(p), b),
	});
}
