//! [PC] [b29 C4] Camera tab rows of R&C1 parity: Wheel zoom (`c4_zoom.rs`), First-person toggle (`c4_fp.rs`).
//! Options-file keys `wheelzoom` / `fptoggle` (`=on`; no line = Off = retail / build 28 behaviour). Env `RAC3_WHEELZOOM=1`,
//! `RAC3_FPTOGGLE=1` force a row on for test runs.
use crate::opt_rows::{row, OFF, ON, TOG};
use rac_engine::pcopts::PcOptions;
use rac_engine::ui::{Cost, UiRow, UiSection, T5};

pub const KEY_ZOOM: &str = "wheelzoom";
pub const KEY_FP: &str = "fptoggle";
pub const S_C4: T5 = ["Camera extras", "Extras cam\u{e9}ra", "Kamera-Extras", "Extras de c\u{e1}mara", "Extra telecamera"];

pub static ROWS: [UiRow; 6] = [
	crate::aim_rows::POSITION,
	crate::aim_rows::CROSSHAIR,
	crate::aim_rows::LOCKON,
	crate::aim_rows::LOCKSTR,
	row(
		KEY_ZOOM,
		TOG,
		["Mouse wheel zoom", "Zoom \u{e0} la molette", "Mausrad-Zoom", "Zoom con la rueda", "Zoom con la rotella"],
		[
			"The wheel moves the camera closer (up) or farther (down) while you play, within safe limits; it keeps its setting until you quit. The wheel no longer changes weapons then (keys 1-8 still do). Off = the wheel changes weapons.",
			"La molette rapproche (haut) ou \u{e9}loigne (bas) la cam\u{e9}ra en jeu, dans des limites s\u{fb}res ; r\u{e9}glage gard\u{e9} jusqu'\u{e0} la fermeture. La molette ne change plus d'arme (touches 1-8 ok). Non = la molette change d'arme.",
			"Das Mausrad bringt die Kamera im Spiel n\u{e4}her (hoch) oder weiter weg (runter), in sicheren Grenzen; bleibt bis zum Beenden. Das Rad wechselt dann keine Waffen (Tasten 1-8 schon). Aus = das Rad wechselt Waffen.",
			"La rueda acerca (arriba) o aleja (abajo) la c\u{e1}mara al jugar, dentro de l\u{ed}mites seguros; se mantiene hasta salir. La rueda ya no cambia de arma (teclas 1-8 s\u{ed}). No = la rueda cambia de arma.",
			"La rotella avvicina (su) o allontana (gi\u{f9}) la telecamera mentre giochi, entro limiti sicuri; resta fino all'uscita. La rotella non cambia pi\u{f9} arma (tasti 1-8 s\u{ec}). No = la rotella cambia arma.",
		],
		&[OFF, ON],
		0,
		Cost::None,
		None,
	),
	row(
		KEY_FP,
		TOG,
		["First-person look: press to toggle", "Vue subjective : appuyer pour basculer", "Ich-Blick: Taste zum Umschalten", "Vista en primera persona: pulsar para alternar", "Vista in prima persona: premi per alternare"],
		[
			"The first-person look key (C by default, rebindable in Controls) switches the look on with one press and off with the next, so you can look around with the mouse without holding it. Off = hold the key.",
			"La touche de vue subjective (C par d\u{e9}faut, modifiable dans Commandes) l'active d'une pression et la coupe \u{e0} la suivante, pour regarder \u{e0} la souris sans la maintenir. Non = la maintenir.",
			"Die Ich-Blick-Taste (standardm\u{e4}\u{df}ig C, in Steuerung \u{e4}nderbar) schaltet den Blick mit einem Druck ein und mit dem n\u{e4}chsten aus, ohne sie zu halten. Aus = Taste halten.",
			"La tecla de vista en primera persona (C por defecto, cambiable en Controles) la activa con una pulsaci\u{f3}n y la desactiva con la siguiente, sin mantenerla. No = mantenerla.",
			"Il tasto della vista in prima persona (C di default, modificabile in Comandi) l'attiva con una pressione e la disattiva con la successiva, senza tenerlo premuto. No = tienilo premuto.",
		],
		&[OFF, ON],
		0,
		Cost::None,
		None,
	),
];

/// The Camera tab's last section (modern_menu.rs `split_camera`).
pub fn section() -> UiSection {
	UiSection { title: S_C4, rows: &ROWS }
}

fn on(o: &PcOptions, key: &str, env: &str) -> bool {
	std::env::var_os(env).is_some_and(|v| v != "0") || o.extra_get(key).is_some_and(|v| v.trim().eq_ignore_ascii_case("on"))
}

pub fn zoom_on() -> bool {
	on(&crate::options::get(), KEY_ZOOM, "RAC3_WHEELZOOM")
}

pub fn fp_on() -> bool {
	on(&crate::options::get(), KEY_FP, "RAC3_FPTOGGLE")
}

/// `opt_rows::value` hook: None = not this row.
pub fn value(o: &PcOptions, id: &str) -> Option<i32> {
	if let Some(v) = crate::aim_rows::value(o, id) { return Some(v); }
	let k = [KEY_ZOOM, KEY_FP].contains(&id).then_some(id)?;
	Some(o.extra_get(k).is_some_and(|v| v.trim().eq_ignore_ascii_case("on")) as i32)
}

/// `opt_rows::apply` hook: false = not this row.
pub fn apply(o: &mut PcOptions, id: &str, v: i32) -> bool {
	if crate::aim_rows::apply(o, id, v) { return true; }
	if ![KEY_ZOOM, KEY_FP].contains(&id) {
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
		for k in [KEY_ZOOM, KEY_FP] {
			assert_eq!(value(&o, k), Some(0));
			assert!(apply(&mut o, k, 1));
			assert_eq!(value(&o, k), Some(1));
			assert!(apply(&mut o, k, 0));
			assert_eq!(value(&o, k), Some(0));
		}
		assert!(value(&o, "debug").is_none() && !apply(&mut o, "debug", 1));
		assert!(PcOptions::parse("wheelzoom=on\n").extra_get(KEY_ZOOM).is_some());
		assert_eq!(section().rows.len(), 6);
		for key in [crate::aim_rows::LOCKON.id, crate::aim_rows::LOCKSTR.id] {
			assert!(section().rows.iter().any(|r| r.id == key));
		}
	}
}
