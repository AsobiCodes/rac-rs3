//! Controller rumble, generic: a game feeds the two motor values of the PS2 pad (`set`: small motor on / off, big motor 0..=255)
//! once per frame; they go to the host pad as XInput vibration (an Xbox-style pad) and as an HID output report to a DualShock 4 /
//! DualSense (pspad_out.rs; its write handle is opened only while rumble is on). Off until a game calls `enable(true)`, so R&C1 / R&C2
//! (which never call it) are untouched. Only a changed value is sent.
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

static ON: AtomicBool = AtomicBool::new(false);
/// The last pair sent (small << 8 | big), plus 1 << 16 once something was sent.
static LAST: AtomicU32 = AtomicU32::new(0);

/// Switches rumble on / off. Off stops the motors at the next `set`.
pub fn enable(on: bool) {
	ON.store(on, Ordering::Relaxed);
}

/// The XInput motor values for the PS2 pair: (big -> low-frequency motor, small -> high-frequency motor).
pub fn xinput_values(small: bool, big: u8) -> (u16, u16) {
	((big as u16) * 257, if small { 0xffff } else { 0 })
}

/// Feeds the PS2 motor values of this frame. Returns the XInputSetState return code when a call was made (0 ok, 1167 no pad).
pub fn set(small: bool, big: u8) -> Option<u32> {
	let (small, big) = if ON.load(Ordering::Relaxed) { (small, big) } else { (false, 0) };
	let key = (small as u32) << 8 | big as u32 | 1 << 16;
	let changed = LAST.swap(key, Ordering::Relaxed) != key;
	// DualShock 4 / DualSense over HID (pspad_out.rs): the changed value, plus a resend of a running motor about once a second.
	let on = ON.load(Ordering::Relaxed);
	if let Some(e) = super::pspad_out::send(small, big, changed, on) {
		if std::env::var_os("RAC_RUMBLE_LOG").is_some() {
			eprintln!("rumble: small {} big {big} -> HID write error {e}", small as u8);
		}
	}
	if !changed {
		return None;
	}
	let (l, r) = xinput_values(small, big);
	let rc = super::xinput::vibrate(l, r);
	if std::env::var_os("RAC_RUMBLE_LOG").is_some() {
		eprintln!("rumble: small {} big {big} -> XInputSetState({l}, {r}) = {rc:?}", small as u8);
	}
	rc
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn values_scale() {
		assert_eq!(xinput_values(false, 0), (0, 0));
		assert_eq!(xinput_values(true, 255), (65535, 65535));
		assert_eq!(xinput_values(false, 128), (32896, 0));
	}

	#[test]
	fn off_sends_zero_once() {
		enable(false);
		let _ = set(true, 200);
		assert_eq!(set(true, 200), None, "unchanged value is not sent twice");
	}
}
