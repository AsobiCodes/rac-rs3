//! [PC] [b20 C, R3-9] R&C3's Camera tab rows (as R&C1 / R&C2's Camera tab): the mouse rows of `pc_mouse.rs` (Mouse speed, Camera
//! speed, Mouse up / down, Mouse left / right) and "Mouse camera response": Instant = the late look (late_look.rs: the picture
//! turns in the redraw the mouse moved, default), Per game field = build 19's feel (the picture turns when the game's field shows
//! it, two to three fields later). Options-file key `latelook` (`field` when Per game field; the default writes no line). The value
//! goes through `pc_mouse::value` / `set` / `load` / `take_changes`, so every page that already shows the mouse rows takes it.
use crate::pc_controls::row;
use rac_engine::ui::{Cost, RowKind, UiRow, UiSection, T5};
use std::sync::atomic::{AtomicBool, Ordering};

pub const S_RESPONSE: T5 = ["Mouse camera", "Cam\u{e9}ra \u{e0} la souris", "Mauskamera", "C\u{e1}mara con rat\u{f3}n", "Telecamera col mouse"];
pub const ID: &str = "late_look";
const KEY: &str = "latelook";
static DIRTY: AtomicBool = AtomicBool::new(false);

const RESPONSE: &[T5] = &[
	["Instant", "Imm\u{e9}diate", "Sofort", "Inmediata", "Immediata"],
	["Wait for camera", "Par image du jeu", "Pro Spielbild", "Por imagen del juego", "Per fotogramma di gioco"],
];

pub static ROWS: [UiRow; 1] = [row(
	ID,
	RowKind::Choice,
	["Mouse camera response", "R\u{e9}ponse de la cam\u{e9}ra", "Kamera-Reaktion", "Respuesta de la c\u{e1}mara", "Risposta della telecamera"],
	[
		"Instant turns the view as you move the mouse. Wait for camera shows each turn when the game updates its camera.",
		"Imm\u{e9}diate : l'image tourne d\u{e8}s que la souris bouge. Par image du jeu : l'image attend la cam\u{e9}ra du jeu.",
		"Sofort: das Bild dreht sich, sobald die Maus sich bewegt. Pro Spielbild: das Bild wartet auf die Kamera des Spiels.",
		"Inmediata: la imagen gira en cuanto mueves el rat\u{f3}n. Por imagen del juego: la imagen espera a la c\u{e1}mara del juego.",
		"Immediata: l'immagine ruota appena muovi il mouse. Per fotogramma di gioco: l'immagine aspetta la telecamera del gioco.",
	],
	RESPONSE,
	0,
	Cost::None,
	None,
)];

/// The Camera tab's section of this file (after the Mouse section; modern_menu.rs `split_camera`).
pub fn section() -> UiSection {
	UiSection { title: S_RESPONSE, rows: &ROWS }
}

/// The row's value (0 Instant, 1 Per game field); None = not this row.
pub fn value(id: &str) -> Option<i32> {
	if id != ID {
		return crate::opt_rows_cam_mode::value(id); // [b21 S] Camera Smooth / Classic
	}
	Some((!crate::late_look::on_row()) as i32)
}

/// Sets the row; false = not this row.
pub fn set(id: &str, v: i32) -> bool {
	if id != ID {
		return crate::opt_rows_cam_mode::set(id, v); // [b21 S]
	}
	crate::late_look::set_on(v.clamp(0, 1) == 0);
	DIRTY.store(true, Ordering::Relaxed);
	true
}

/// Startup: the options file's value.
pub fn load(get: &dyn Fn(&str) -> Option<String>) {
	crate::late_look::set_on(!get(KEY).is_some_and(|v| v.trim().eq_ignore_ascii_case("field")));
	crate::opt_rows_cam_mode::load(get); // [b21 S]
	DIRTY.store(false, Ordering::Relaxed);
}

/// The options-file line after a change (once); None = the default, the line goes.
pub fn take_changes() -> Vec<(&'static str, Option<String>)> {
	let mut out = crate::opt_rows_cam_mode::take_changes(); // [b21 S]
	if DIRTY.swap(false, Ordering::Relaxed) {
		out.push((KEY, (!crate::late_look::on_row()).then(|| "field".to_string())));
	}
	out
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_row_loads_sets_and_writes_only_a_non_default() {
		let _g = crate::pc_mouse::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
		load(&|_| None);
		assert_eq!(value(ID), Some(0));
		assert!(take_changes().is_empty());
		crate::opt_rows_cam_mode::take_changes();
		assert!(set(ID, 1) && !set("nope", 1));
		assert_eq!(value(ID), Some(1));
		assert_eq!(take_changes(), vec![(KEY, Some("field".to_string()))]);
		load(&|k| (k == KEY).then(|| " Field ".to_string()));
		assert_eq!(value(ID), Some(1));
		set(ID, 0);
		assert_eq!(take_changes(), vec![(KEY, None)]);
		assert_eq!(section().rows.len(), 1);
		assert_eq!(ROWS[0].def, 0);
	}
}
