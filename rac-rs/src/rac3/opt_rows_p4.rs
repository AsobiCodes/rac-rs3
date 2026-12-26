//! [PC] [b24 P4] The Game tab's P4 rows (R&C1's Fast travel and Debug mode rows): `fasttravel` (skip the flight and landing of a
//! planet change, fast_travel.rs) and `debug` (debug keys and the planet warp list, pc_debug.rs). Both default Off = retail's behaviour;
//! keys `fasttravel=on` / `debug=on` in pc_options.txt (extra keys, read live).
use crate::opt_rows::{row, OFF, ON, TOG};
use rac_engine::achievements::popup;
use rac_engine::pcopts::PcOptions;
use rac_engine::ui::{Cost, UiRow, T5};

pub const KEY_TRAVEL: &str = "fasttravel";
pub const KEY_DEBUG: &str = "debug";

pub static ROWS: [UiRow; 5] = [
	row(popup::KEY, TOG,
		["Achievement notifications", "Notifications de succès", "Erfolgsmeldungen", "Avisos de logros", "Notifiche obiettivi"],
		[
			"Show a message when you unlock an achievement. Turning this off keeps tracking your progress.",
			"Afficher un message pour chaque succès. Le suivi continue sans les messages.",
			"Zeigt neue Erfolge an. Der Fortschritt wird auch ohne Meldungen gespeichert.",
			"Muestra un aviso al desbloquear un logro. Tu progreso se guarda aunque desactives los avisos.",
			"Mostra un avviso per ogni obiettivo sbloccato. I progressi vengono salvati anche senza avvisi.",
		],
		&[OFF, ON], 1, Cost::None, None),
	row("supporters", TOG,
		["Supporter drawings","Dessins des fans","Fanzeichnungen","Dibujos de fans","Disegni dei fan"],
		["Show the supporter drawings on the level 18 wall.","Afficher les dessins au niveau 18.","Zeigt die Zeichnungen in Level 18.","Mostrar dibujos en el nivel 18.","Mostra i disegni nel livello 18."],
		&[OFF,ON],0,Cost::None,None),
	row(
		KEY_TRAVEL,
		TOG,
		["Fast travel: skip the space flight", "Voyage rapide : sans le vol spatial", "Schnellreise: Raumflug \u{fc}berspringen", "Viaje r\u{e1}pido: sin el vuelo espacial", "Viaggio rapido: salta il volo spaziale"],
		[
			"A trip to another planet skips the space flight (the landing still plays). Off plays it as the original.",
			"Un voyage vers une autre plan\u{e8}te saute le vol spatial (l'atterrissage reste). Non le joue comme l'original.",
			"Eine Reise zu einem anderen Planeten \u{fc}berspringt den Raumflug (die Landung bleibt). Aus spielt ihn wie das Original.",
			"Un viaje a otro planeta se salta el vuelo espacial (el aterrizaje se mantiene). No lo reproduce como el original.",
			"Un viaggio verso un altro pianeta salta il volo spaziale (l'atterraggio resta). No lo riproduce come l'originale.",
		],
		&[OFF, ON],
		0,
		Cost::None,
		None,
	),
	row(
		KEY_DEBUG,
		TOG,
		["Debug mode", "Mode d\u{e9}bogage", "Debug-Modus", "Modo de depuraci\u{f3}n", "Modalit\u{e0} debug"],
		[
			"Shift+F12 or L3+R3 free camera, P freeze, . step. PageUp next planet, PageDown previous, F10 split view, F3 +10000 bolts, F4 hide HUD. Achievements disabled.",
			"Maj+F12 ou L3+R3 caméra libre, P pause, . une image. Page préc. planète suivante, Page suiv. précédente, F10 écran partagé, F3 +10000 boulons, F4 masquer l'ATH. Succès désactivés.",
			"Umschalt+F12 oder L3+R3 freie Kamera, P Pause, . Einzelbild. Bild auf nächster Planet, Bild ab voriger, F10 geteilter Bildschirm, F3 +10000 Bolzen, F4 HUD aus. Keine Erfolge.",
			"Mayús+F12 o L3+R3 cámara libre, P pausa, . un fotograma. RePág planeta siguiente, AvPág anterior, F10 pantalla dividida, F3 +10000 tornillos, F4 ocultar HUD. Sin logros.",
			"Maiusc+F12 o L3+R3 telecamera libera, P pausa, . un fotogramma. PagSu pianeta successivo, PagGiù precedente, F10 schermo diviso, F3 +10000 bulloni, F4 nascondi HUD. Obiettivi disattivati.",
		],
		&[OFF, ON],
		0,
		Cost::None,
		None,
	),
	row(
		crate::button_swap::KEY,
		TOG,
		["Button swap (Cross / Circle)", "Boutons invers\u{e9}s (Croix / Rond)", "Tasten tauschen (Kreuz / Kreis)", "Intercambiar botones (Cruz / C\u{ed}rculo)", "Scambia pulsanti (Croce / Cerchio)"],
		[
			"Cross and Circle trade places, menus included: Circle confirms and Cross goes back. Off = the original layout.",
			"Croix et Rond \u{e9}changent leur place, menus compris : Rond valide et Croix revient. Non = disposition d'origine.",
			"Kreuz und Kreis tauschen die Pl\u{e4}tze, auch in den Men\u{fc}s: Kreis best\u{e4}tigt, Kreuz geht zur\u{fc}ck. Aus = Originalbelegung.",
			"Cruz y C\u{ed}rculo intercambian su lugar, tambi\u{e9}n en los men\u{fa}s: C\u{ed}rculo confirma y Cruz vuelve. No = disposici\u{f3}n original.",
			"Croce e Cerchio si scambiano, anche nei menu: Cerchio conferma e Croce torna indietro. No = disposizione originale.",
		],
		&[OFF, ON],
		0,
		Cost::None,
		None,
	),
];



fn on(o: &PcOptions, key: &str) -> bool {
	o.extra_get(key).is_some_and(|v| v.trim().eq_ignore_ascii_case("on"))
}

/// Fast travel is on.
pub fn travel_on(o: &PcOptions) -> bool {
	on(o, KEY_TRAVEL)
}

/// Debug mode is on.
pub fn debug_on(o: &PcOptions) -> bool {
	o.debug_on()
}

/// `opt_rows::value` hook: None = not this row.
pub fn value(o: &PcOptions, id: &str) -> Option<i32> {
	match id {
		popup::KEY => Some(popup::from_opts(o) as i32),
		"supporters" => Some(on(o,id) as i32),
		KEY_TRAVEL => Some(travel_on(o) as i32),
		KEY_DEBUG => Some(debug_on(o) as i32),
		crate::button_swap::KEY => Some(crate::button_swap::on(o) as i32),
		_ => None,
	}
}

/// `opt_rows::apply` hook: false = not this row.
pub fn apply(o: &mut PcOptions, id: &str, v: i32) -> bool {
	if id == popup::KEY {
		o.extra_set(id, (v == 0).then(|| "off".to_string()));
		return true;
	}
	if id == KEY_DEBUG { o.debug = Some(v != 0); return true; }
	if !matches!(id, "supporters" | KEY_TRAVEL | crate::button_swap::KEY) {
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
		assert_eq!((value(&o, "fasttravel"), value(&o, "debug"), value(&o, "x")), (Some(0), Some(0), None));
		assert!(apply(&mut o, "fasttravel", 1) && travel_on(&o) && !debug_on(&o));
		assert!(apply(&mut o, "debug", 1) && debug_on(&o));
		assert!(debug_on(&PcOptions::parse(&o.to_text())));
		assert!(apply(&mut o, "fasttravel", 0) && !travel_on(&o));
		assert!(!apply(&mut o, "fire", 1));
		assert!(PcOptions::parse("fasttravel=on\n").extra_get("fasttravel").is_some());
	}
}
