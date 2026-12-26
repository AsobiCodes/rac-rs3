//! Classes of the game's bodies that are not drawn while a sea of our own stands in the level (viewer/studio/winner/seaworld.rs): its old
//! plants and boards out there. The renderer writes the list, the pack's list of bodies asks.
use std::sync::Mutex;

static AWAY: Mutex<Vec<u32>> = Mutex::new(Vec::new());

pub fn set(classes: &[u32]) {
	let mut a = AWAY.lock().unwrap_or_else(|e| e.into_inner());
	if a.as_slice() != classes { *a = classes.to_vec(); }
}
/// The classes of now, empty nearly always.
pub fn away() -> Vec<u32> { AWAY.lock().unwrap_or_else(|e| e.into_inner()).clone() }
