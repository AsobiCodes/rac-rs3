//! [PC] The window's graphics device is gone (a driver reset, a pulled card): how the program finds out and does not fall over it (no retail counterpart).
//! wgpu gives a lost device no error in `Device::poll`, it panics there (30.0.1, backend/wgpu_core.rs). So every wait of ours goes through `poll`:
//! a panic in it is caught, the device counts as lost, and a device that is lost is not asked again. What the player is told and what is saved is the
//! host's part: one that says so (`host_tells`) asks `gone` in its window loop, for the others `gpu_errors::frame_check` closes the game as before.
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

/// Why there is no picture any more.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gone {
	/// The driver was reset or the card took too long.
	Reset,
	/// The device was lost because the card ran out of memory.
	Memory,
	/// The card is there, but its errors did not end (`gpu_errors::frame_check`).
	Errors,
	/// The files of the map's new picture are missing or damaged.
	Files,
}

/// `RAC_NEED_RT=1` (an installed R&C3): the new picture is the only one. Vulkan alone, and a map that cannot be drawn with it ends the game with a
/// save and a sentence (`give_up`) instead of showing the picture of before.
pub fn new_look_only() -> bool {
	std::env::var("RAC_NEED_RT").is_ok_and(|v| v == "1")
}
/// 0 = none, 1 = memory, 2 = files, 3 = an error of the drawing.
static GIVEN_UP: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
pub fn give_up(why: u8) {
	let n = if why == 0 { 3 } else { why };
	if new_look_only() && GIVEN_UP.swap(n, Ordering::AcqRel) != n {
		super::gpu_errors::context("renderer unavailable");
		eprintln!("winner: this map cannot be drawn ({}), the game ends", ["", "graphics memory", "files", "an error"][n as usize & 3]);
	}
}

static HOST_TELLS: AtomicBool = AtomicBool::new(false);
/// The GS capture's own second device is gone: the HUD goes back to the processor (gsfull/ovl_pipe.rs).
static CAPTURE: AtomicBool = AtomicBool::new(false);
static PRETENDED: AtomicBool = AtomicBool::new(false);
/// Tests: the next `poll` meets the panic.
static NEXT_FAILS: AtomicBool = AtomicBool::new(false);

/// The host shows the message itself: `gpu_errors` asks for no quit.
pub fn host_tells() {
	HOST_TELLS.store(true, Ordering::Release);
}

pub(super) fn told() -> bool {
	HOST_TELLS.load(Ordering::Acquire)
}

/// Any thread, any time: is the picture over, and why?
pub fn gone() -> Option<Gone> {
	match GIVEN_UP.load(Ordering::Acquire) {
		1 => return Some(Gone::Memory),
		2 => return Some(Gone::Files),
		3 => return Some(Gone::Errors),
		_ => {}
	}
	match super::gpu_errors::lost_why() {
		Some(w) if super::gpu_errors::memory_loss(&w) => Some(Gone::Memory),
		Some(_) => Some(Gone::Reset),
		None => super::gpu_errors::stopped().then_some(Gone::Errors),
	}
}

fn caught<R>(f: impl FnOnce() -> R) -> Result<R, String> {
	std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).map_err(|e| {
		let s = e.downcast_ref::<String>().map(String::as_str).or_else(|| e.downcast_ref::<&str>().copied()).unwrap_or("no text");
		// Our own error handler (gpu_errors.rs) in a guarded job or a test run: no loss, whoever guards it gets it.
		if s.starts_with("wgpu error:") {
			std::panic::resume_unwind(e);
		}
		s.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(400).collect()
	})
}

/// `Device::poll` of the window's device. Err also when it is lost: nothing more comes back from it, whoever waits must not wait again.
pub fn poll(d: &wgpu::Device, how: wgpu::PollType) -> Result<wgpu::PollStatus, wgpu::PollError> {
	let lost = super::gpu_errors::is_lost();
	if lost && !pretended() {
		return Err(wgpu::PollError::Timeout);
	}
	match caught(|| {
		if NEXT_FAILS.swap(false, Ordering::AcqRel) {
			panic!("made-up device loss (RAC_GPU_FAKE_LOST)");
		}
		d.poll(how)
	}) {
		Ok(r) if !lost => r,
		Ok(_) => Err(wgpu::PollError::Timeout),
		Err(why) => {
			super::gpu_errors::mark_lost(why);
			Err(wgpu::PollError::Timeout)
		}
	}
}

/// The same for the GS capture. `shared`: it draws on the window's device; else its own device can go without the window's.
pub(crate) fn poll_capture(d: &wgpu::Device, how: wgpu::PollType, shared: bool) -> Result<wgpu::PollStatus, wgpu::PollError> {
	if shared {
		return poll(d, how);
	}
	if capture_gone() {
		return Err(wgpu::PollError::Timeout);
	}
	caught(|| d.poll(how)).unwrap_or_else(|why| {
		if !CAPTURE.swap(true, Ordering::AcqRel) {
			eprintln!("gscap: the capture's device is lost ({why}), the HUD is drawn by the processor");
		}
		Err(wgpu::PollError::Timeout)
	})
}

pub(crate) fn capture_gone() -> bool {
	CAPTURE.load(Ordering::Acquire) || super::gpu_errors::is_lost() && !pretended()
}

/// The backend's crate knows no engine: it gets `poll` as a function (`gpu_errors::install`).
pub(super) fn install() {
	#[cfg(feature = "scene-winner")]
	scene_winner::upload::set_poll(poll);
}

// ---- tests ----

/// RAC_GPU_FAKE_LOST (hidden test runs only): `FIELD` = the device counts as lost from this field on, `FIELD,poll` = the next wait for the card
/// panics from then on, as wgpu does; `FIELD,draw` = the drawing itself fails from then on (the device is well); `again` besides = the answer to the message is "Start again".
fn wish() -> Option<&'static Wish> {
	static W: OnceLock<Option<Wish>> = OnceLock::new();
	W.get_or_init(|| {
		let hidden = std::env::var_os("RAC_TEST_WINDOW").is_some_and(|v| v == "hidden");
		std::env::var("RAC_GPU_FAKE_LOST").ok().filter(|_| hidden).and_then(|v| parse(&v))
	}).as_ref()
}

/// Field, poll, again, draw.
type Wish = (u64, bool, bool, bool);

fn parse(v: &str) -> Option<Wish> {
	let mut w = v.split(',').map(str::trim);
	let field = w.next()?.parse().ok()?;
	let rest: Vec<&str> = w.collect();
	Some((field, rest.contains(&"poll"), rest.contains(&"again"), rest.contains(&"draw")))
}

/// The loss is made up: the card is well, and a test run goes the player's way instead of ending with a panic.
pub fn pretended() -> bool {
	PRETENDED.load(Ordering::Acquire)
}

/// The host's window loop, `field` = the game's field.
pub fn pretend(field: u64) {
	let Some(&(at, poll, _, draw)) = wish() else { return };
	if field < at || PRETENDED.swap(true, Ordering::AcqRel) {
		return;
	}
	eprintln!("gpu: RAC_GPU_FAKE_LOST at field {field}{}", if poll { ", the next wait fails" } else { "" });
	if draw {
		super::gpu_errors::stop("made-up drawing error (RAC_GPU_FAKE_LOST)".into());
	} else if poll {
		NEXT_FAILS.store(true, Ordering::Release);
	} else {
		super::gpu_errors::mark_lost("made up (RAC_GPU_FAKE_LOST)".into());
	}
}

/// A hidden run's answer to the message.
pub fn pretend_again() -> bool {
	wish().is_some_and(|w| w.2)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_panic_in_a_wait_is_caught_with_its_words() {
		assert_eq!(caught(|| 3), Ok(3));
		let e = caught(|| -> u8 { panic!("Error in Device::poll:\n  Parent device is lost") }).unwrap_err();
		assert_eq!(e, "Error in Device::poll: Parent device is lost");
		assert!(std::panic::catch_unwind(|| caught(|| -> u8 { panic!("wgpu error: Validation Error") })).is_err(), "not a loss: passed on");
	}

	#[test]
	fn the_test_switch() {
		assert_eq!(parse("120"), Some((120, false, false, false)));
		assert_eq!(parse("120, again"), Some((120, false, true, false)));
		assert_eq!(parse("9,poll,again"), Some((9, true, true, false)));
		assert_eq!(parse("9,draw"), Some((9, false, false, true)));
		assert_eq!(parse("on"), None);
	}
}
