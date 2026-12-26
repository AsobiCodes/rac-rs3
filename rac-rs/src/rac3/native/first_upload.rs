//! A restored world may be decoded before the renderer has even opened.
//! Keep that overlap. Count only time when the host can take the world
//! against the normal upload deadline, without holding the scene mutex.

use crate::shared::Shared;
use rac_engine::viewer::gpu::arrival;
use std::sync::atomic::Ordering;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

// Do not let a quickload advance without its first world while the device
// is still creating pipelines. PAL 114 cold starts exceeded 30 seconds,
// leaving the locked HUD alone over a black target. Quit and F1 still cancel.
const STARTUP: Duration = Duration::from_secs(30);
fn window_budget(budget: Duration) -> Duration {
    if budget > UPLOAD && crate::retail_ui::wanted() {
        Duration::from_secs(180)
    } else { STARTUP }
}
const UPLOAD: Duration = Duration::from_secs(5);
// A restored camera can arrive on the first field. Keep gameplay behind
// the existing cancellable ticket while the first device cache is filled.
// Later world transitions retain their short deadline.
fn scene_budget(field: u64) -> Duration {
	// Do not release a restored game into an uninitialized world on a
    // slow cold upload. The ticket also wakes on error, shutdown and F1.
    if rac_engine::serve::first(field) <= 1 { Duration::MAX } else { UPLOAD }
}

#[derive(Clone, Default)]
pub(super) struct Renderer(Arc<OnceLock<Instant>>);

pub(super) fn cancelled(sh: &Shared) -> bool {
	sh.quit.load(Ordering::Relaxed) || sh.quit_req.load(Ordering::Relaxed) || sh.emu.load(Ordering::Relaxed) || sh.no_picture.load(Ordering::Relaxed)
}

impl Renderer {
	pub(super) fn open(&self) -> bool { self.0.get().is_some() }

	pub(super) fn started(&self) {
		self.0.get_or_init(Instant::now);
	}

	fn expired(&self, begin: Instant, now: Instant, budget: Duration) -> bool {
		match self.0.get() {
			None => now.saturating_duration_since(begin) >= window_budget(budget),
			Some(&opened) => now.saturating_duration_since(opened.max(begin)) >= budget,
		}
	}

	pub(super) fn wait(&self, sh: &Shared, level: u32, field: u64, start: impl FnOnce(arrival::Upload)) -> bool {
		sh.native_live.store(false, Ordering::Release);
		sh.arriving.store(true, Ordering::Release);
		rac_engine::hot::waited(true); // [062 TRAVEL] the loader's threads need not hold back
		let begin = Instant::now();
		let budget = scene_budget(field);
		let limit = if self.0.get().is_some() { budget } else { window_budget(budget).saturating_add(budget) };
		// [b159 P11a-1] The deadline is for a load that never reaches the renderer, not for an install that is under way.
		let done = arrival::wait(limit, start, |installing| cancelled(sh) || !installing && self.expired(begin, Instant::now(), budget));
		sh.arriving.store(false, Ordering::Release);
		rac_engine::hot::waited(false);
		if !done || std::env::var_os("RAC3_LOG").is_some() || std::env::var_os("RAC_TEST_WINDOW").is_some() {
			let end = Instant::now();
			let startup = self.0.get().copied().unwrap_or(end).min(end).saturating_duration_since(begin);
			let scene = end.duration_since(begin) - startup;
			let result = if done { "ready" } else { "bypassed" };
			let why = if done { "" } else if cancelled(sh) { ", cancelled" }
				else if self.expired(begin, end, budget) { ", timeout" } else { ", ticket dropped" };
			eprintln!("rac3: native: level {level} first upload {result} at field {field} (window {} ms, scene {} ms{why})",
				startup.as_millis(), scene.as_millis());
		}
		done
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn startup_overlaps_decode_and_leaves_the_full_upload_budget() {
		let boot = Renderer::default();
		let begin = Instant::now();
		let open = begin + Duration::from_millis(7500);
		assert!(!boot.expired(begin, open, UPLOAD));
		boot.0.set(open).unwrap();
		assert!(!boot.expired(begin, open + Duration::from_millis(4999), UPLOAD));
		assert!(boot.expired(begin, open + UPLOAD, UPLOAD));
		assert!(!boot.expired(begin, open + Duration::from_secs(35), scene_budget(1)));
		assert!(!boot.expired(begin, open + Duration::from_secs(60), scene_budget(1)));
		assert_eq!(scene_budget(2), UPLOAD);
		// Once the renderer is open, a later arrival starts with five seconds.
		let later = open + Duration::from_secs(60);
		assert!(!boot.expired(later, later, UPLOAD));
		assert!(boot.expired(later, later + UPLOAD, UPLOAD));
	}

	#[test]
	fn a_missing_window_is_bounded_and_failure_or_f1_releases_the_wait() {
		let sh = Shared::default();
		let boot = Renderer::default();
		let now = Instant::now();
		assert!(boot.expired(now, now + STARTUP, UPLOAD));
		assert!(!boot.wait(&sh, 1, 1, drop));
		let mut held = None;
		assert!(!boot.wait(&sh, 1, 1, |ticket| {
			held = Some(ticket);
			sh.emu.store(true, Ordering::Relaxed);
		}));
		assert!(!sh.arriving.load(Ordering::Acquire));
		assert!(!sh.native_live.load(Ordering::Acquire));
	}

	#[test]
	fn the_renderers_start_does_not_acknowledge_a_scene() {
		let sh = Shared::default();
		let boot = sh.native.lock().unwrap().renderer.clone();
		assert!(!boot.wait(&sh, 1, 1, |_ticket| super::super::renderer_started(&sh)));
		assert!(boot.0.get().is_some());
		assert!(boot.wait(&sh, 1, 1, |ticket| {
			assert!(sh.arriving.load(Ordering::Acquire));
			ticket.ready();
		}));
		assert!(!sh.arriving.load(Ordering::Acquire));
	}
}
