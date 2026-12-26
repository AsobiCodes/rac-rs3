//! Which RAM state a GS field shows. The game thread labels the RAM after game field N with N (game.rs) and hands the graphics
//! jobs the game sent DURING field N to the GS under the same number. The game sends at the start of a field the list it built in
//! the field before, so the jobs of field N draw the state of field N - 1 [C runs x2n / x2g / x2h, Veldin robot explosion, every
//! field: with the RAM of the same number the native picture showed the robot gone and the blast dome (class 0x70) one field
//! before the overlay's fire, a lone red ball; the emulated picture never shows that state]. The window therefore draws the
//! mobies of field N - lag under the overlay of field N.
//!
//! The camera has the same lead [C runs v1n / v1v / v1g, Veldin, the camera turning: against the emulated picture of the same
//! field the native picture's mean difference is 17..21 grey levels with the view of field N and 7..8 (the level of a still camera)
//! with the view of field N - 1].
//!
//! Find-out switches: RAC3_MOBYLAG=n (mobies and their shadows, default 1), RAC3_VIEWLAG=n (the camera, default 1).

use std::sync::OnceLock;

fn env(name: &str, default: u64) -> u64 {
	std::env::var(name).ok().and_then(|v| v.trim().parse().ok()).unwrap_or(default)
}

/// Fields the moby list of a GS field lies back.
pub fn mobies() -> u64 {
	static L: OnceLock<u64> = OnceLock::new();
	*L.get_or_init(|| env("RAC3_MOBYLAG", 1))
}

/// Fields the camera of a GS field lies back.
pub fn view() -> u64 {
	static L: OnceLock<u64> = OnceLock::new();
	*L.get_or_init(|| env("RAC3_VIEWLAG", 1))
}
