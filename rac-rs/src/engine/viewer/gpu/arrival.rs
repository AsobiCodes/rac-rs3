//! A scene's first draw may need the render thread to finish uploading its
//! world first. Carry the acknowledgement with the world through the worker,
//! so a previous scene completing late can never open the new scene's gate.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub struct Upload(mpsc::Sender<()>, Arc<AtomicBool>);

impl Upload {
	/// [b159 P11a-1] Called by the render thread when it starts to install the scene: from here on the wait has no time limit. The game must
	/// not play on unseen behind a frozen picture. A failed install still drops the ticket, and quitting still cancels.
	pub fn installing(&self) {
		self.1.store(true, Ordering::Release);
	}

	/// Called by the render thread after the scene and its first models are usable.
	pub fn ready(self) {
		let _ = self.0.send(());
	}
}

/// Run on the simulation thread without any renderer/scene locks. The upload
/// must be able to run independently of the next simulation or graphics job.
/// A failed load drops its ticket. Cancellation and timeout release the caller
/// to the normal fallback path even if the window has stopped redrawing.
/// `cancel` gets whether the render thread is installing the scene (`Upload::installing`): a deadline of its own must stop then too.
pub fn wait(limit: Duration, start: impl FnOnce(Upload), cancel: impl Fn(bool) -> bool) -> bool {
	let (tx, rx) = mpsc::channel();
	let taken = Arc::new(AtomicBool::new(false));
	let begin = Instant::now();
	start(Upload(tx, taken.clone()));
	loop {
		let installing = taken.load(Ordering::Acquire);
		if cancel(installing) { return false; }
		let limit = if installing { Duration::MAX } else { limit };
		let left = limit.saturating_sub(begin.elapsed());
		match rx.recv_timeout(left.min(Duration::from_millis(8))) {
			Ok(()) => return true,
			Err(RecvTimeoutError::Disconnected) => return false,
			Err(RecvTimeoutError::Timeout) if begin.elapsed() >= limit && !taken.load(Ordering::Acquire) => return false,
			Err(RecvTimeoutError::Timeout) => (),
		}
	}
}

/// Keep the travel picture visible. A direct restore can have no picture
/// yet, so give it a star field behind the moving status ring.
pub fn draw(out: &mut Vec<crate::overlay::Quad>, w: f32, h: f32, backdrop: bool, time: f32) {
	use crate::overlay::rect;
	let scale = (h / 720.0).max(0.5);
	if !backdrop {
		rect(out, [0.0, 0.0, w, h], [0.005, 0.013, 0.027, 1.0]);
		let mut seed = 41_u32;
		let mut next = || {
			seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
			(seed >> 8) as f32 / 16777216.0
		};
		for _ in 0..192 {
			let (x, y, d) = (next(), next(), next());
			let r = (scale * (0.8 + d * d)).max(1.0);
			rect(out, [x * w, y * h, r, r], [0.48, 0.86, 1.0, 0.12 + 0.68 * d]);
		}
	}
	for i in 0..12 {
		let phi = std::f32::consts::TAU * (time - i as f32 / 12.0);
		let x = w - (48.0 - 14.0 * phi.cos()) * scale;
		let y = h - (48.0 - 14.0 * phi.sin()) * scale;
		rect(out, [x - 3.0 * scale, y - 1.5 * scale, 6.0 * scale, 3.0 * scale], [0.39, 0.94, 1.0, 1.0 - i as f32 / 13.0]);
		out.last_mut().unwrap().angle = phi;
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	#[test]
	fn an_upload_can_complete_early_fail_or_be_cancelled() {
		let limit = Duration::from_secs(1);
		assert!(wait(limit, Upload::ready, |_| false));
		assert!(!wait(limit, drop, |_| false));
		let mut old = None;
		assert!(!wait(limit, |tx| old = Some(tx), |_| true));
		let mut new = None;
		assert!(!wait(Duration::ZERO, |tx| {
			new = Some(tx);
			old.take().unwrap().ready();
		}, |_| false));
		new.unwrap().ready();
	}

	/// [b159 P11a-1] A scene being installed is waited for past the limit; a failed install (ticket dropped) or quitting still ends it.
	#[test]
	fn an_install_that_has_begun_is_waited_for() {
		let slow = |end: fn(Upload)| move |t: Upload| {
			t.installing();
			std::thread::spawn(move || {
				std::thread::sleep(Duration::from_millis(40));
				end(t);
			});
		};
		assert!(wait(Duration::ZERO, slow(Upload::ready), |_| false));
		assert!(!wait(Duration::ZERO, slow(drop), |_| false));
		assert!(!wait(Duration::ZERO, slow(Upload::ready), |installing| installing), "cancelled");
	}

	#[test]
	fn a_restore_has_a_backdrop_and_travel_keeps_its_picture() {
		let mut v = Vec::new();
		draw(&mut v, 1280.0, 720.0, false, 0.0);
		assert_eq!(v[0].rect, [0.0, 0.0, 1280.0, 720.0]);
		let end = v.last().unwrap().rect;
		v.clear();
		draw(&mut v, 1280.0, 720.0, true, 0.3);
		assert!(v.iter().all(|q| q.rect[2] <= 6.0));
		assert_ne!(end, v.last().unwrap().rect);
	}
}
