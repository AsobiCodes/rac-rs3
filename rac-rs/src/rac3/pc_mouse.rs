//! [PC] R&C3's mouse rows (build 16 item 10): Mouse speed, Camera speed, Mouse up / down and Mouse left / right (Normal /
//! Inverted). They replace the env switches of builds 13..15, with the same defaults (100 %, Normal): `RAC3_MOUSE=<percent>` (0 = no
//! mouse look) and `RAC3_MOUSE_Y=invert` still override the rows when set (find-out runs, scripts).
//!
//! Mouse speed scales every mouse count (the direct camera turn, the stick path, first person); Camera speed scales the turn the
//! mouse gives the camera on top of it (100 = as the mouse speed says). Options-file keys (R&C2's names): `mousespeed`, `camspeed`
//! (percent), `mouse_ud`, `mouse_lr` (`normal` | `inverted`); a value at its default is not written. The package that owns the
//! options file calls `load` with a reader of it at start and writes what `take_changes` returns.
use crate::pc_controls::{row, slider};
use rac_engine::input::kbm;
use rac_engine::ui::{Cost, RowKind, UiRow, T5};
use rac_engine::camera_turn::inversion::{self, INVERTED, LIKE};
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU8, Ordering};
use std::sync::OnceLock;

pub const SPEED: (i32, i32, i32) = (10, 300, 10);
pub const CAM: (i32, i32, i32) = (10, 200, 10);
const DEF: u16 = 100;
static MOUSE: AtomicU16 = AtomicU16::new(DEF);
static CAMERA: AtomicU16 = AtomicU16::new(DEF);
/// 0 Normal, 1 Inverted.
static INV_UD: AtomicU8 = AtomicU8::new(0);
static INV_LR: AtomicU8 = AtomicU8::new(0);
static DIRTY: AtomicBool = AtomicBool::new(false);

const NORMAL_INVERTED: &[T5] = &[["Normal", "Normal", "Normal", "Normal", "Normale"], ["Inverted", "Invers\u{e9}", "Invertiert", "Invertido", "Invertito"]];

pub const S_MOUSE: T5 = ["Mouse", "Souris", "Maus", "Rat\u{f3}n", "Mouse"];
pub static ROWS: [UiRow; 4] = [
	row(
		"mouse_speed",
		slider(SPEED.0, SPEED.1, SPEED.2, " %"),
		["Mouse speed", "Vitesse de la souris", "Mausgeschwindigkeit", "Velocidad del rat\u{f3}n", "Velocit\u{e0} del mouse"],
		[
			"How far the camera turns for a move of the mouse (also in first person and in Quick Select). 100 % is the default.",
			"De combien la cam\u{e9}ra tourne pour un mouvement de la souris (aussi \u{e0} la premi\u{e8}re personne). 100 % par d\u{e9}faut.",
			"Wie weit sich die Kamera f\u{fc}r eine Mausbewegung dreht (auch in der Ego-Sicht). 100 % ist der Standard.",
			"Cu\u{e1}nto gira la c\u{e1}mara por un movimiento del rat\u{f3}n (tambi\u{e9}n en primera persona). 100 % por defecto.",
			"Di quanto ruota la telecamera per un movimento del mouse (anche in prima persona). 100 % \u{e8} il valore predefinito.",
		],
		&[],
		DEF as i32,
		Cost::None,
		None,
	),
	row(
		"camera_speed",
		slider(CAM.0, CAM.1, CAM.2, " %"),
		["Camera speed", "Vitesse de la cam\u{e9}ra", "Kamerageschwindigkeit", "Velocidad de la c\u{e1}mara", "Velocit\u{e0} telecamera"],
		[
			"How fast the mouse turns the follow camera, on top of the mouse speed. 100 % is the default.",
			"Vitesse de rotation de la cam\u{e9}ra avec la souris, en plus de la vitesse de la souris. 100 % par d\u{e9}faut.",
			"Wie schnell die Maus die Kamera dreht, zus\u{e4}tzlich zur Mausgeschwindigkeit. 100 % ist der Standard.",
			"Qu\u{e9} tan r\u{e1}pido gira la c\u{e1}mara con el rat\u{f3}n, adem\u{e1}s de la velocidad del rat\u{f3}n. 100 % por defecto.",
			"Quanto veloce il mouse ruota la telecamera, oltre alla velocit\u{e0} del mouse. 100 % \u{e8} il valore predefinito.",
		],
		&[],
		DEF as i32,
		Cost::None,
		None,
	),
	row(
		"mouse_ud",
		RowKind::Choice,
		["Mouse up / down", "Souris haut / bas", "Maus oben / unten", "Rat\u{f3}n arriba / abajo", "Mouse su / gi\u{f9}"],
		[
			"Normal: moving the mouse up looks up. Inverted: it looks down.",
			"Normal : souris vers le haut = regarder en haut. Invers\u{e9} : vers le bas.",
			"Normal: Maus nach oben = nach oben schauen. Invertiert: nach unten.",
			"Normal: rat\u{f3}n arriba = mirar arriba. Invertido: abajo.",
			"Normale: mouse su = guarda su. Invertito: guarda gi\u{f9}.",
		],
		NORMAL_INVERTED,
		0,
		Cost::None,
		None,
	),
	row(
		"mouse_lr",
		RowKind::Choice,
		["Mouse left / right", "Souris gauche / droite", "Maus links / rechts", "Rat\u{f3}n izquierda / derecha", "Mouse sinistra / destra"],
		[
			"Normal: moving the mouse right turns the camera right. Inverted: left.",
			"Normal : souris \u{e0} droite = cam\u{e9}ra \u{e0} droite. Invers\u{e9} : \u{e0} gauche.",
			"Normal: Maus nach rechts = Kamera nach rechts. Invertiert: links.",
			"Normal: rat\u{f3}n a la derecha = c\u{e1}mara a la derecha. Invertido: izquierda.",
			"Normale: mouse a destra = telecamera a destra. Invertito: sinistra.",
		],
		NORMAL_INVERTED,
		0,
		Cost::None,
		None,
	),
];

/// `RAC3_MOUSE` (percent, read once): wins over the row.
fn env_gain() -> Option<f32> {
	static G: OnceLock<Option<f32>> = OnceLock::new();
	*G.get_or_init(|| std::env::var("RAC3_MOUSE").ok().and_then(|v| v.trim().parse::<f32>().ok()).map(|p| (p / 100.0).clamp(0.0, 10.0)))
}

/// `RAC3_MOUSE_Y=invert` (read once): wins over the row.
fn env_invert() -> bool {
	static I: OnceLock<bool> = OnceLock::new();
	*I.get_or_init(|| std::env::var("RAC3_MOUSE_Y").is_ok_and(|v| v.trim().eq_ignore_ascii_case("invert")))
}

/// The mouse sensitivity (1.0 = 100 %); 0 = no mouse look (env only).
/// [b159 CONTROLS2] Times the speed the engine's rows give this situation (on foot / while aiming / in vehicles).
pub fn gain() -> f32 {
	let part = kbm::opts::mouse_scale(kbm::play().sit, AIMING.load(Ordering::Relaxed));
	env_gain().unwrap_or(MOUSE.load(Ordering::Relaxed) as f32 / 100.0) * part
}

/// The strafe / aim button is held (game thread, once per field).
static AIMING: AtomicBool = AtomicBool::new(false);
pub fn set_aiming(on: bool) {
	AIMING.store(on, Ordering::Relaxed);
}

/// The up / down sign in the Hovership: an inversion of its own (`opts::fly_invert`, given the one on foot).
pub fn fly_y_sign() -> f32 {
	axis_sign(kbm::opts::fly_invert(y_sign() < 0.0))
}

/// The camera speed factor (1.0 = 100 %).
pub fn cam_gain() -> f32 {
	CAMERA.load(Ordering::Relaxed) as f32 / 100.0
}

/// The sign of the up / down turn: +1 = mouse down looks down (pitch + = the camera up, `mouse_look::Look::field`).
pub fn y_sign() -> f32 {
	axis_sign(env_invert() || INV_UD.load(Ordering::Relaxed) == 1)
}

/// The sign of the left / right turn: +1 = mouse right turns right.
pub fn x_sign() -> f32 {
	axis_sign(INV_LR.load(Ordering::Relaxed) == 1)
}

fn parse_pct(v: Option<String>, r: (i32, i32, i32)) -> u16 {
	v.and_then(|s| s.trim().parse::<i32>().ok()).map_or(DEF, |p| p.clamp(r.0, r.1) as u16)
}

// This pack exposes only two row values (0 Normal, 1 Inverted).
// Normal is the default and is omitted from the options file.
fn axis_mode(inverted: bool) -> u8 {
	if inverted { INVERTED } else { LIKE }
}

fn axis_sign(inverted: bool) -> f32 {
	inversion::sign_for(axis_mode(inverted), 1.0)
}

fn parse_inv(v: Option<String>) -> u8 {
	u8::from(inversion::mode_of(v.as_deref()) == INVERTED)
}

/// Startup: the options file's values (`get(key)`).
pub fn load(get: &dyn Fn(&str) -> Option<String>) {
	MOUSE.store(parse_pct(get("mousespeed"), SPEED), Ordering::Relaxed);
	CAMERA.store(parse_pct(get("camspeed"), CAM), Ordering::Relaxed);
	INV_UD.store(parse_inv(get("mouse_ud")), Ordering::Relaxed);
	INV_LR.store(parse_inv(get("mouse_lr")), Ordering::Relaxed);
	DIRTY.store(false, Ordering::Relaxed);
	crate::opt_rows_camera::load(get); // [b20 C] Mouse camera response
}

/// `Pack::ui` `get` of a mouse row.
pub fn value(id: &str) -> Option<i32> {
	Some(match id {
		"mouse_speed" => MOUSE.load(Ordering::Relaxed) as i32,
		"camera_speed" => CAMERA.load(Ordering::Relaxed) as i32,
		"mouse_ud" => INV_UD.load(Ordering::Relaxed) as i32,
		"mouse_lr" => INV_LR.load(Ordering::Relaxed) as i32,
		_ => return crate::opt_rows_camera::value(id),
	})
}

/// `Pack::ui` `set` of a mouse row; false = not a mouse row.
pub fn set(id: &str, v: i32) -> bool {
	match id {
		"mouse_speed" => MOUSE.store(v.clamp(SPEED.0, SPEED.1) as u16, Ordering::Relaxed),
		"camera_speed" => CAMERA.store(v.clamp(CAM.0, CAM.1) as u16, Ordering::Relaxed),
		"mouse_ud" => INV_UD.store(v.clamp(0, 1) as u8, Ordering::Relaxed),
		"mouse_lr" => INV_LR.store(v.clamp(0, 1) as u8, Ordering::Relaxed),
		_ => return crate::opt_rows_camera::set(id, v),
	}
	DIRTY.store(true, Ordering::Relaxed);
	true
}

/// The options-file lines after a change (once): `(key, value)`, None = the default, the line goes.
pub fn take_changes() -> Vec<(&'static str, Option<String>)> {
	let mut out = crate::opt_rows_camera::take_changes(); // [b20 C]
	if !DIRTY.swap(false, Ordering::Relaxed) {
		return out;
	}
	let pct = |v: u16| (v != DEF).then(|| v.to_string());
	let inv = |v: u8| inversion::file_value(axis_mode(v == 1));
	out.extend([
		("mousespeed", pct(MOUSE.load(Ordering::Relaxed))),
		("camspeed", pct(CAMERA.load(Ordering::Relaxed))),
		("mouse_ud", inv(INV_UD.load(Ordering::Relaxed))),
		("mouse_lr", inv(INV_LR.load(Ordering::Relaxed))),
	]);
	out
}

/// [b20 C] One lock for the tests of the mouse / camera rows (they share the row statics).
#[cfg(test)]
pub static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod tests {
	use super::*;
	use super::TEST_LOCK as LOCK;

	#[test]
	fn the_defaults_are_the_env_defaults_of_builds_13_to_15() {
		let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
		load(&|_| None);
		assert_eq!((gain(), cam_gain(), y_sign(), x_sign()), (1.0, 1.0, 1.0, 1.0));
		assert!(take_changes().is_empty(), "loading is not a change");
		for r in &ROWS {
			assert_eq!(value(r.id), Some(r.def), "{}", r.id);
		}
	}

	#[test]
	fn rows_set_the_values_and_only_non_defaults_are_written() {
		let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
		load(&|_| None);
		assert!(set("mouse_speed", 150) && set("mouse_ud", 1) && set("mouse_lr", 1) && set("camera_speed", 60));
		assert!(!set("nope", 1));
		assert_eq!((gain(), cam_gain()), (1.5, 0.6));
		assert_eq!((y_sign(), x_sign()), (-1.0, -1.0));
		let c = take_changes();
		assert_eq!(c.iter().find(|k| k.0 == "mousespeed").unwrap().1.as_deref(), Some("150"));
		assert_eq!(c.iter().find(|k| k.0 == "mouse_ud").unwrap().1.as_deref(), Some("inverted"));
		assert!(take_changes().is_empty());
		set("mouse_speed", 100);
		set("mouse_ud", 0);
		let c = take_changes();
		assert_eq!(c.iter().find(|k| k.0 == "mousespeed").unwrap().1, None, "default = the line goes");
		assert_eq!(c.iter().find(|k| k.0 == "mouse_ud").unwrap().1, None);
	}

	#[test]
	fn the_file_values_load_clamped() {
		let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
		let file = |k: &str| match k {
			"mousespeed" => Some("5000".to_string()),
			"camspeed" => Some(" 40 ".to_string()),
			"mouse_ud" => Some("Inverted".to_string()),
			"mouse_lr" => Some("garbage".to_string()),
			_ => None,
		};
		load(&file);
		assert_eq!((value("mouse_speed"), value("camera_speed"), value("mouse_ud"), value("mouse_lr")), (Some(300), Some(40), Some(1), Some(0)));
		load(&|_| None);
	}
}
