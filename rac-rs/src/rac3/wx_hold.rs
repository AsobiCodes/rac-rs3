//! [b36 WX] The held weapon while its native model is not built yet (a weapon switch, the first fields after a load): the standing
//! rule (everything native) forbids handing its packets to the GS overlay (engine gsfull/orphan.rs), which drew the gun at PS2
//! resolution. The class's index-list keys go into the native set instead, so the overlay skips the run and the native picture has
//! no gun for those fields (1..2 fields after a switch [C run wx_a1: field 166 only]; 10 after a load). A unit whose decode failed,
//! or one still not built after `HOLD_MAX` fields, goes back to the overlay: an unseen gun is worse than a coarse one.

/// Fields the held weapon may wait for its native model unseen (TEX_WAIT in scene_draw is 100: a texture that takes that long is
/// the rare case; 50 fields = 1 s).
pub const HOLD_MAX: u64 = 50;

/// Is the held weapon, `waited` fields without a native model, left out of the picture (true) or handed to the overlay (false)?
pub fn hide(waited: u64, failed: bool) -> bool {
	!failed && waited <= HOLD_MAX && on()
}

/// `RAC3_WX_HOLD=0` = the old rule (the overlay draws the gun until it is built), for a find-out comparison.
fn on() -> bool {
	static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	*ON.get_or_init(|| std::env::var("RAC3_WX_HOLD").map_or(true, |v| v.trim() != "0"))
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_switch_waits_unseen_then_gives_way() {
		assert!(hide(0, false));
		assert!(hide(HOLD_MAX, false));
		assert!(!hide(HOLD_MAX + 1, false), "still not built after 1 s: the overlay draws it");
	}

	#[test]
	fn a_failed_decode_is_never_hidden() {
		assert!(!hide(0, true));
	}
}
