//! Rumble for PlayStation controllers over HID (DualShock 4, DualSense): the output reports that carry the two motor values.
//!
//! Fed by `rumble::set` next to the XInput call. The pad's path is published by pspad.rs when it opens a controller; the
//! write handle here is a separate one, opened (read + write) only once rumble is on, so a failed open never touches the read
//! path. A sync write on the read handle would also wait behind the pending read, hence the second handle.
//! Layouts (public, as in the Linux hid-sony / hid-playstation drivers); only the rumble valid-flags are set, so the light bar,
//! player LEDs and audio fields of the pad stay as they are (their fields are sent as zero but marked "not valid"):
//! - DualShock 4 USB: report 0x05, 32 bytes: [1] flags (0x01 = rumble), [4] right / weak motor, [5] left / strong motor.
//! - DualShock 4 Bluetooth: report 0x11, 78 bytes: [1] 0xC0 (HID + CRC), [3] flags 0x01, [6] right, [7] left, CRC32 in [74..78].
//! - DualSense USB: report 0x02, 63 bytes: [1] flag0 0x03 (compatible vibration + haptics select), [3] right, [4] left,
//!   [39] flag2 0x04 (compatible vibration 2, newer firmware).
//! - DualSense Bluetooth: report 0x31, 78 bytes: [1] sequence << 4, [2] tag 0x10, then the same fields as USB from [3]; CRC32 in [74..78].
//! The Bluetooth CRC is the zlib CRC32 over 0xA2 followed by the first 74 bytes, stored little-endian.
//! The pad stops the motors after a few seconds without a report, so a running motor is resent every second.
use std::sync::Mutex;

/// zlib CRC32 (poly 0xEDB88320), bitwise.
pub fn crc32(seed_bytes: &[&[u8]]) -> u32 {
	let mut c = !0u32;
	for part in seed_bytes {
		for &b in *part {
			c ^= b as u32;
			for _ in 0..8 {
				c = if c & 1 != 0 { (c >> 1) ^ 0xedb8_8320 } else { c >> 1 };
			}
		}
	}
	!c
}

fn is_ds5(product: u16) -> bool {
	matches!(product, 0x0ce6 | 0x0df2)
}

/// The motor values of the PS2 pair for the HID pads: (right / weak, left / strong).
pub fn motors(small: bool, big: u8) -> (u8, u8) {
	(if small { 255 } else { 0 }, big)
}

/// The output report that sets the motors (`seq` = the Bluetooth DualSense sequence counter, 0..=15).
pub fn report(product: u16, bt: bool, small: bool, big: u8, seq: u8) -> Vec<u8> {
	let (right, left) = motors(small, big);
	let mut r;
	match (is_ds5(product), bt) {
		(false, false) => {
			r = vec![0u8; 32];
			r[0] = 0x05;
			r[1] = 0x01;
			r[4] = right;
			r[5] = left;
		}
		(false, true) => {
			r = vec![0u8; 78];
			r[0] = 0x11;
			r[1] = 0xc0;
			r[3] = 0x01;
			r[6] = right;
			r[7] = left;
		}
		(true, false) => {
			r = vec![0u8; 63];
			r[0] = 0x02;
			ds5_common(&mut r[1..], right, left);
		}
		(true, true) => {
			r = vec![0u8; 78];
			r[0] = 0x31;
			r[1] = (seq & 0x0f) << 4;
			r[2] = 0x10;
			ds5_common(&mut r[3..], right, left);
		}
	}
	if bt {
		let c = crc32(&[&[0xa2], &r[..74]]);
		r[74..78].copy_from_slice(&c.to_le_bytes());
	}
	r
}

/// DualSense common output block: valid_flag0 / 1, motor right, motor left, ..., valid_flag2 at 38.
fn ds5_common(c: &mut [u8], right: u8, left: u8) {
	c[0] = 0x03;
	c[2] = right;
	c[3] = left;
	c[38] = 0x04;
}

/// The controller the reader opened: (interface path as UTF-16 with a NUL, product id, Bluetooth).
type Target = (Vec<u16>, u16, bool);
static TARGET: Mutex<Option<Target>> = Mutex::new(None);

/// pspad.rs: a controller was opened (Some) / is gone (None).
pub(super) fn set_target(t: Option<Target>) {
	if let Ok(mut g) = TARGET.lock() {
		*g = t;
	}
}

/// Sends the motors to the PlayStation controller, if one is open and rumble is on. `changed`: the values differ from the last call;
/// otherwise the call only repeats a running motor about once a second. Returns the Windows error code (0 = ok) when a write was tried.
pub fn send(small: bool, big: u8, changed: bool, on: bool) -> Option<u32> {
	sys::send(small, big, changed, on)
}

#[cfg(windows)]
mod sys {
	use super::{report, TARGET};
	use std::ffi::c_void;
	use std::ptr::null_mut;
	use std::sync::Mutex;
	use std::time::{Duration, Instant};

	type Handle = *mut c_void;
	const INVALID: Handle = -1isize as Handle;
	const GENERIC_READ: u32 = 0x8000_0000;
	const GENERIC_WRITE: u32 = 0x4000_0000;
	const SHARE_READ_WRITE: u32 = 3;
	const OPEN_EXISTING: u32 = 3;

	#[link(name = "kernel32")]
	unsafe extern "system" {
		fn CreateFileW(name: *const u16, access: u32, share: u32, sa: *mut c_void, disposition: u32, flags: u32, template: Handle) -> Handle;
		fn WriteFile(h: Handle, buf: *const u8, len: u32, written: *mut u32, overlapped: *mut c_void) -> i32;
		fn CloseHandle(h: Handle) -> i32;
		fn GetLastError() -> u32;
	}

	struct Out {
		h: Handle,
		path: Vec<u16>,
		product: u16,
		bt: bool,
		seq: u8,
		sent: Option<Instant>,
		/// The last failed open (retried after a second).
		failed: Option<Instant>,
		/// Whether a non-zero motor value was sent last (a stop must still be sent once).
		running: bool,
	}
	unsafe impl Send for Out {}
	static OUT: Mutex<Option<Out>> = Mutex::new(None);

	fn log(msg: std::fmt::Arguments) {
		if std::env::var_os("RAC_RUMBLE_LOG").is_some() {
			eprintln!("rumble: hid {msg}");
		}
	}

	pub fn send(small: bool, big: u8, changed: bool, on: bool) -> Option<u32> {
		let target = TARGET.lock().ok()?.clone();
		let mut g = OUT.lock().ok()?;
		// The pad changed or went away: drop the old write handle.
		if g.as_ref().is_some_and(|o| target.as_ref().map(|t| &t.0) != Some(&o.path)) {
			if let Some(o) = g.take() {
				if o.h != INVALID {
					unsafe { CloseHandle(o.h) };
				}
			}
		}
		let (path, product, bt) = target?;
		let now = Instant::now();
		if g.is_none() {
			if !on {
				return None; // write access only while Vibration is on
			}
			let h = unsafe { CreateFileW(path.as_ptr(), GENERIC_READ | GENERIC_WRITE, SHARE_READ_WRITE, null_mut(), OPEN_EXISTING, 0, null_mut()) };
			let err = if h == INVALID { unsafe { GetLastError() } } else { 0 };
			log(format_args!("open {:04x} {} for write = error {err}", product, if bt { "BT" } else { "USB" }));
			*g = Some(Out { h, path, product, bt, seq: 0, sent: None, failed: (h == INVALID).then_some(now), running: false });
			if h == INVALID {
				return Some(err);
			}
		}
		let o = g.as_mut()?;
		if o.h == INVALID {
			// Retry the open once a second while rumble is on.
			if on && o.failed.is_none_or(|t| now.duration_since(t) >= Duration::from_secs(1)) {
				*g = None;
			}
			return None;
		}
		let nonzero = small || big != 0;
		let keep = nonzero && o.sent.is_none_or(|t| now.duration_since(t) >= Duration::from_secs(1));
		if !(changed || keep) {
			return None;
		}
		if !changed && !nonzero && !o.running {
			return None;
		}
		let r = report(o.product, o.bt, small, big, o.seq);
		o.seq = (o.seq + 1) & 0x0f;
		let mut n = 0u32;
		let ok = unsafe { WriteFile(o.h, r.as_ptr(), r.len() as u32, &mut n, null_mut()) } != 0;
		let err = if ok { 0 } else { unsafe { GetLastError() } };
		log(format_args!("write report {:#04x} ({} bytes) small {} big {big} = error {err}", r[0], r.len(), small as u8));
		o.sent = Some(now);
		o.running = nonzero;
		Some(err)
	}
}

#[cfg(not(windows))]
mod sys {
	pub fn send(_small: bool, _big: u8, _changed: bool, _on: bool) -> Option<u32> {
		None
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn crc32_known_vector() {
		assert_eq!(crc32(&[b"123456789"]), 0xcbf4_3926);
		assert_eq!(crc32(&[b"1234", b"56789"]), 0xcbf4_3926, "parts chain");
	}

	#[test]
	fn dualshock4_usb_report() {
		let r = report(0x05c4, false, true, 200, 0);
		assert_eq!(r.len(), 32);
		assert_eq!(&r[..6], &[0x05, 0x01, 0, 0, 255, 200]);
		assert!(r[6..].iter().all(|&b| b == 0), "no LED fields");
		assert_eq!(&report(0x09cc, false, false, 0, 0)[4..6], &[0, 0]);
	}

	#[test]
	fn dualshock4_bt_report_has_crc() {
		let r = report(0x05c4, true, false, 77, 0);
		assert_eq!(r.len(), 78);
		assert_eq!(&r[..8], &[0x11, 0xc0, 0, 0x01, 0, 0, 0, 77]);
		let c = crc32(&[&[0xa2], &r[..74]]);
		assert_eq!(&r[74..], &c.to_le_bytes());
		// Independent check of the same CRC: whole message through one slice.
		let mut m = vec![0xa2];
		m.extend_from_slice(&r[..74]);
		assert_eq!(crc32(&[&m]), c);
	}

	#[test]
	fn dualsense_reports() {
		let u = report(0x0ce6, false, true, 9, 0);
		assert_eq!(u.len(), 63);
		assert_eq!((u[0], u[1], u[3], u[4], u[39]), (0x02, 0x03, 255, 9, 0x04));
		assert_eq!(u[2], 0, "flag1 (LED / audio) stays unset");
		let b = report(0x0df2, true, false, 130, 3);
		assert_eq!(b.len(), 78);
		assert_eq!((b[0], b[1], b[2], b[3], b[5], b[6], b[41]), (0x31, 0x30, 0x10, 0x03, 0, 130, 0x04));
		let c = crc32(&[&[0xa2], &b[..74]]);
		assert_eq!(&b[74..], &c.to_le_bytes());
		assert_eq!(report(0x0ce6, true, false, 0, 17)[1], 0x10, "sequence wraps at 16");
	}

	#[test]
	fn no_pad_no_write() {
		assert_eq!(send(true, 1, true, true), None);
	}
}
