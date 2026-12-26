//! Both PC modes use the shared camera. Static follows directly and Smooth
//! uses springs. Classic keeps the retail camera. RAC3_CAMERA overrides the file.
use crate::pc_controls::row;
use rac_engine::ui::{Cost, RowKind, UiRow, UiSection, T5};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

pub const S_CAMERA: T5 = ["Camera", "Cam\u{e9}ra", "Kamera", "C\u{e1}mara", "Telecamera"];
pub const ID: &str = "camera_mode";
const KEY: &str = "camera";
static DIRTY: AtomicBool = AtomicBool::new(false);
const SMOOTH: u8 = 0;
const CLASSIC: u8 = 1;
const STATIC: u8 = 2;
static MODE: AtomicU8 = AtomicU8::new(SMOOTH);

const MODES: &[T5] = &[["Smooth", "Fluide", "Weich", "Suave", "Fluida"], ["Classic", "Classique", "Klassisch", "Cl\u{e1}sica", "Classica"], ["Static", "Statique", "Statisch", "Estática", "Statica"]];

pub static ROWS: [UiRow; 1] = [row(
	ID,
	RowKind::Choice,
	["Camera", "Cam\u{e9}ra", "Kamera", "C\u{e1}mara", "Telecamera"],
	[
		"Smooth eases into turns. Static follows your input directly. Classic uses the original PS2 camera.",
		"Fluide amortit les mouvements. Statique suit directement vos commandes. Classique reprend la caméra PS2.",
		"Weich dämpft Bewegungen. Statisch folgt direkt deiner Eingabe. Klassisch nutzt die PS2-Kamera.",
		"Suave amortigua los giros. Estática responde directamente. Clásica usa la cámara de PS2.",
		"Fluida ammorbidisce i movimenti. Statica segue direttamente i comandi. Classica usa la telecamera PS2.",
	],
	MODES,
	0,
	Cost::None,
	None,
)];

/// The Camera tab's first section (modern_menu.rs `split_camera`).
pub fn section() -> UiSection {
	UiSection { title: S_CAMERA, rows: &ROWS }
}

fn parse_mode(v: &str) -> Option<u8> {
	match v.trim().to_ascii_lowercase().as_str() {
		"smooth" => Some(SMOOTH),
		"classic" => Some(CLASSIC),
		"static" => Some(STATIC),
		_ => None,
	}
}

fn active() -> u8 {
	static E: OnceLock<Option<u8>> = OnceLock::new();
	E.get_or_init(|| parse_mode(&std::env::var("RAC3_CAMERA").ok()?))
		.unwrap_or_else(|| MODE.load(Ordering::Relaxed))
}

pub fn pc_follow() -> bool { active() != CLASSIC }
pub fn springs() -> bool { active() == SMOOTH }

pub fn value(id: &str) -> Option<i32> {
	(id == ID).then(|| MODE.load(Ordering::Relaxed) as i32)
}

/// Sets the row; false = not this row.
pub fn set(id: &str, v: i32) -> bool {
	if id != ID {
		return false;
	}
	MODE.store(v.clamp(0, 2) as u8, Ordering::Relaxed);
	DIRTY.store(true, Ordering::Relaxed);
	true
}

/// Startup: the options file's value.
pub fn load(get: &dyn Fn(&str) -> Option<String>) {
	MODE.store(get(KEY).and_then(|v| parse_mode(&v)).unwrap_or(SMOOTH), Ordering::Relaxed);
	DIRTY.store(false, Ordering::Relaxed);
}

/// The options-file line after a change (once); None = the default, the line goes.
pub fn take_changes() -> Vec<(&'static str, Option<String>)> {
	if !DIRTY.swap(false, Ordering::Relaxed) {
		return Vec::new();
	}
	let key = match MODE.load(Ordering::Relaxed) {
		CLASSIC => Some("classic"),
		STATIC => Some("static"),
		_ => None,
	};
	vec![(KEY, key.map(str::to_owned))]
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn camera_modes_round_trip() {
		let _g = crate::pc_mouse::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
		load(&|_| None);
		assert_eq!(value(ID), Some(0));
		assert!(take_changes().is_empty());
		assert!(set(ID, 1) && !set("nope", 1));
		assert_eq!(value(ID), Some(1));
		assert_eq!(take_changes(), vec![(KEY, Some("classic".to_string()))]);
		load(&|k| (k == KEY).then(|| " Classic ".to_string()));
		assert_eq!(value(ID), Some(1));
		assert!(set(ID, 2));
		assert_eq!(take_changes(), vec![(KEY, Some("static".to_string()))]);
		load(&|_| Some(" Static ".into()));
		assert_eq!(value(ID), Some(2));
		assert_eq!(MODES.len(), 3);
		load(&|k| (k == KEY).then(|| "junk".to_string()));
		assert_eq!(value(ID), Some(0));
		set(ID, 0);
		assert_eq!(take_changes(), vec![(KEY, None)]);
		assert_eq!((section().rows.len(), ROWS[0].def), (1, 0));
		assert_eq!((parse_mode(" SMOOTH"), parse_mode("classic"), parse_mode("x")), (Some(SMOOTH), Some(CLASSIC), None));
	}
}
