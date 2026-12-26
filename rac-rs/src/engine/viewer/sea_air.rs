//! Air the game lets rise in the sea outside a map's windows (machines, vents): place in the world and half size, of the drawn field. The
//! game's own pictures of it lie behind the pane our sea is drawn over; whoever draws that sea (studio/winner/bay.rs) shows them in it.
use std::sync::Mutex;

/// Pack writes once a redraw, the sea's draw reads; both on the window's thread.
static AIR: Mutex<Vec<[f32; 4]>> = Mutex::new(Vec::new());

/// The bubbles of the picture drawn next; empty = none.
pub fn set(v: Vec<[f32; 4]>) {
	if let Ok(mut a) = AIR.lock() {
		*a = v;
	}
}

pub(crate) fn get() -> Vec<[f32; 4]> {
	AIR.lock().map(|a| a.clone()).unwrap_or_default()
}
