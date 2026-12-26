//! [PC] [b30 LS] Game tab rows "Speedrun timer" (ls_timer.rs) and "Ammo Max" (ammo_max.rs); both default Off (keys `speedtimer=on`,
//! `ammomax=on` in pc_options.txt).
use crate::opt_rows::{row, OFF, ON, TOG};
use rac_engine::pcopts::PcOptions;
use rac_engine::ui::{Cost, UiRow, UiSection, T5};

pub const S_LS: T5 = ["Speedrun tools", "Outils de speedrun", "Speedrun-Werkzeuge", "Herramientas de speedrun", "Strumenti speedrun"];

pub static ROWS: [UiRow; 4] = [
	row(
		crate::ls_timer::KEY,
		TOG,
		["Speedrun timer", "Chrono de speedrun", "Speedrun-Timer", "Cron\u{f3}metro de speedrun", "Cronometro speedrun"],
		[
			"Shows real time and load-removed time in the bottom left corner, and the last 3 planet arrival splits (also written to rac3_splits.txt). F12 resets it; turning it Off resets it too.",
			"Affiche le temps r\u{e9}el et le temps sans chargements en bas \u{e0} gauche, avec les 3 derniers temps d'arriv\u{e9}e sur une plan\u{e8}te (aussi dans rac3_splits.txt). F12 le remet \u{e0} z\u{e9}ro, tout comme le d\u{e9}sactiver.",
			"Zeigt Echtzeit und Zeit ohne Ladezeiten unten links, dazu die letzten 3 Planeten-Ankunftszeiten (auch in rac3_splits.txt). F12 setzt zur\u{fc}ck, ebenso das Ausschalten.",
			"Muestra el tiempo real y el tiempo sin cargas abajo a la izquierda, con los \u{fa}ltimos 3 tiempos de llegada a planetas (tambi\u{e9}n en rac3_splits.txt). F12 lo reinicia, y desactivarlo tambi\u{e9}n.",
			"Mostra il tempo reale e il tempo senza caricamenti in basso a sinistra, con gli ultimi 3 tempi di arrivo sui pianeti (anche in rac3_splits.txt). F12 lo azzera, come anche disattivarlo.",
		],
		&[OFF, ON],
		0,
		Cost::None,
		None,
	),
	row(
		crate::god_mode::KEY,
		TOG,
		["Infinite health", "Sant\u{e9} infinie", "Unendliche Gesundheit", "Salud infinita", "Salute infinita"],
		[
			"Your health is always refilled. Falls and lava can still end a life. Counts as a cheat: achievements stop for the rest of the session.",
			"La sant\u{e9} est toujours remplie. Une chute ou la lave peut encore \u{ea}tre fatale. Compte comme triche : plus de succ\u{e8}s pour la session.",
			"Die Gesundheit wird st\u{e4}ndig aufgef\u{fc}llt. St\u{fc}rze und Lava k\u{f6}nnen trotzdem t\u{f6}dlich sein. Z\u{e4}hlt als Schummeln: keine Erfolge f\u{fc}r den Rest der Sitzung.",
			"La salud se rellena siempre. Una ca\u{ed}da o la lava a\u{fa}n pueden matarte. Cuenta como trampa: sin logros el resto de la sesi\u{f3}n.",
			"La salute viene sempre ripristinata. Cadute e lava possono ancora essere fatali. Conta come imbroglio: niente obiettivi per il resto della sessione.",
		],
		&[OFF, ON],
		0,
		Cost::None,
		None,
	),
	row(
		crate::ammo_max::KEY,
		TOG,
		["Ammo Max", "Munitions max", "Maximale Munition", "Munici\u{f3}n m\u{e1}xima", "Munizioni max"],
		[
			"Every weapon you own is kept at full ammo. Counts as a cheat: achievements stop for the rest of the session.",
			"Chaque arme poss\u{e9}d\u{e9}e reste au maximum de munitions. Compte comme triche : plus de succ\u{e8}s pour la session.",
			"Jede Waffe im Besitz bleibt voll geladen. Z\u{e4}hlt als Schummeln: keine Erfolge f\u{fc}r den Rest der Sitzung.",
			"Cada arma que tengas se mantiene con la munici\u{f3}n al m\u{e1}ximo. Cuenta como trampa: sin logros el resto de la sesi\u{f3}n.",
			"Ogni arma posseduta resta a munizioni piene. Conta come imbroglio: niente obiettivi per il resto della sessione.",
		],
		&[OFF, ON],
		0,
		Cost::None,
		None,
	),
	row(
		crate::strafe_lock::KEY,
		TOG,
		["Lock Strafe", "Strafe verrouill\u{e9}", "Strafe-Sperre", "Strafe fijo", "Strafe bloccato"],
		[
			"Strafing stays on without holding the strafe button (L2 / R2).",
			"Le d\u{e9}placement lat\u{e9}ral reste actif sans maintenir le bouton de strafe (L2 / R2).",
			"Das Seitw\u{e4}rtslaufen bleibt aktiv, ohne die Strafe-Taste (L2 / R2) zu halten.",
			"El desplazamiento lateral sigue activo sin mantener el bot\u{f3}n de strafe (L2 / R2).",
			"Lo spostamento laterale resta attivo senza tenere premuto il tasto strafe (L2 / R2).",
		],
		&[OFF, ON],
		0,
		Cost::None,
		None,
	),
];

pub fn section() -> UiSection {
	UiSection { title: S_LS, rows: &ROWS }
}

pub fn value(o: &PcOptions, id: &str) -> Option<i32> {
	match id {
		crate::ls_timer::KEY => Some(crate::ls_timer::on(o) as i32),
		crate::god_mode::KEY => Some(crate::god_mode::on(o) as i32),
		crate::ammo_max::KEY => Some(crate::ammo_max::on(o) as i32),
		crate::strafe_lock::KEY => Some(crate::strafe_lock::on(o) as i32),
		_ => None,
	}
}

pub fn apply(o: &mut PcOptions, id: &str, v: i32) -> bool {
	if ![crate::ls_timer::KEY, crate::god_mode::KEY, crate::ammo_max::KEY, crate::strafe_lock::KEY].contains(&id) {
		return false;
	}
	o.extra_set(id, (v != 0).then(|| "on".to_string()));
	true
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn rows_default_off_and_round_trip() {
		let mut o = PcOptions::parse("");
		assert_eq!((value(&o, "speedtimer"), value(&o, "ammomax"), value(&o, "x")), (Some(0), Some(0), None));
		assert!(apply(&mut o, "speedtimer", 1) && crate::ls_timer::on(&o) && !crate::ammo_max::on(&o));
		assert!(apply(&mut o, "ammomax", 1) && crate::ammo_max::on(&o));
		assert_eq!(value(&o, "lockstrafe"), Some(0));
		assert!(apply(&mut o, "lockstrafe", 1) && crate::strafe_lock::on(&o) && value(&o, "lockstrafe") == Some(1));
		assert!(apply(&mut o, "speedtimer", 0) && !crate::ls_timer::on(&o) && !apply(&mut o, "fire", 1));
	}
}
