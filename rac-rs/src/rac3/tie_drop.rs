//! [R3] b75 TD: R&C3 switches the engine's PS2 tie triangle drop
//! OPT-IN until the player answers build 74's
//! question "copy the PS2 drop or keep showing the wall": env `RAC3_TIEDROP=1` (behind the eye) / `=2` (+ the GS-space guard,
//! test only) or `tiedrop=on` in pc_options.txt. To make it the default, `DEFAULT` = `MODE_BEHIND`.

use rac_engine::pcopts::PcOptions;
use rac_engine::viewer::tie_drop::{MODE_BEHIND, MODE_GUARD, MODE_OFF};

const KEY: &str = "tiedrop";
const DEFAULT: u8 = MODE_OFF;

/// Scripted shots can place the eye inside the outer shell of a room.
/// A front-facing subject must be well clear of the camera. Keep the
/// first-person view, free look, terrain and actors on their usual plane.
pub fn scripted_near(r: &[u8], v: &crate::addrs::View) -> f32 {
	use crate::addrs::u32_at;
	if u32_at(r, 0x1a71a4) != Some(0x74) || u32_at(r, 0x1a6200) != Some(3) { return 0.0; }
	let mut along = 0.0;
	let mut len2 = 0.0;
	for i in 0..3 {
		let Some(p) = u32_at(r, 0x1a4c60 + 4*i as u32).map(f32::from_bits) else { return 0.0 };
		let d = p - v.eye[i];
		along += d * v.basis[i][2];
		len2 += d*d;
	}
	if along > 2.0 && along*along > 0.65 * len2 { (along * 0.15).min(0.75) } else { 0.0 }
}

fn mode_of(env: Option<&str>, key: Option<&str>) -> u8 {
	if let Some(v) = env {
		return match v.trim() {
			"1" => MODE_BEHIND,
			"2" => MODE_GUARD,
			_ => MODE_OFF,
		};
	}
	match key.map(|v| v.trim().to_ascii_lowercase()) {
		Some(v) if v == "on" => MODE_BEHIND,
		Some(v) if v == "off" => MODE_OFF,
		_ => DEFAULT,
	}
}

/// Sets the engine switch once at window start (host.rs `run`).
pub fn apply(o: &PcOptions) {
	let env = std::env::var("RAC3_TIEDROP").ok();
	rac_engine::viewer::tie_drop::set(mode_of(env.as_deref(), o.extra_get(KEY)));
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn env_wins_then_key_then_default() {
		assert_eq!(mode_of(Some("1"), Some("off")), MODE_BEHIND);
		assert_eq!(mode_of(Some("2"), None), MODE_GUARD);
		assert_eq!(mode_of(Some("0"), Some("on")), MODE_OFF);
		assert_eq!(mode_of(None, Some("On")), MODE_BEHIND);
		assert_eq!(mode_of(None, Some("off")), MODE_OFF);
		assert_eq!(mode_of(None, None), DEFAULT);
	}
}
