//! The next paint normally comes from the previous one. Windows may consume
//! that single notification during a minimize/restore or a capture switch.
//! Retry from the event loop, independent of the renderer and the game clock.

use std::time::{Duration, Instant};
use winit::event_loop::{ActiveEventLoop, ControlFlow};
use winit::window::Window;

const RETRY: Duration = Duration::from_millis(120);

pub(super) struct Redraw {
	deadline: Instant,
	// A hidden tour can drop one notification to exercise the real event loop.
	drop_at: Option<u64>,
}

impl Redraw {
	pub fn new(hidden: bool) -> Self {
		let drop_at = if hidden {
			std::env::var("RAC3_TEST_DROP_REDRAW").ok().and_then(|s| s.parse().ok())
		} else { None };
		Self { deadline: Instant::now() + RETRY, drop_at }
	}

	fn due(&mut self, now: Instant) -> bool {
		if now < self.deadline { return false; }
		self.deadline = now + RETRY;
		true
	}

	pub fn frame(&mut self, window: &Window, field: u64) {
		self.deadline = Instant::now() + RETRY;
		if self.drop_at.is_some_and(|at| field >= at) {
			self.drop_at = None;
			eprintln!("rac3: test dropped redraw after field {field}");
			return;
		}
		window.request_redraw();
	}

	pub fn idle(&mut self, el: &ActiveEventLoop, window: &Window) {
		let now = Instant::now();
		if !self.due(now) {
			// A paint while minimized can move the deadline beyond the
			// current WaitUntil. Do not spin on an already expired timer.
			if matches!(el.control_flow(),ControlFlow::WaitUntil(t) if t <= now) {
				el.set_control_flow(ControlFlow::WaitUntil(self.deadline));
			}
			return;
		}
		if window.is_minimized() == Some(true) {
			// Wait for messages, but also check for a missed restore signal.
			el.set_control_flow(ControlFlow::WaitUntil(self.deadline));
			return;
		}
		el.set_control_flow(ControlFlow::Poll);
		window.request_redraw();
		if std::env::var_os("RAC3_LOG").is_some() {
			eprintln!("rac3: requested redraw after missed paint");
		}
	}

	pub fn restore(&mut self, el: &ActiveEventLoop, window: &Window) {
		self.deadline = Instant::now() + RETRY;
		el.set_control_flow(ControlFlow::Poll);
		window.request_redraw();
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn retry_without_another_window_message_is_rate_limited() {
		let mut r = Redraw::new(false);
		let first = r.deadline;
		assert!(!r.due(first - Duration::from_millis(1)));
		assert!(r.due(first));
		assert!(!r.due(first));
		assert!(r.due(first + RETRY));
		let after_sleep = first + Duration::from_secs(30);
		assert!(r.due(after_sleep));
		assert!(!r.due(after_sleep));
		assert_eq!(r.deadline, after_sleep + RETRY);
		assert!(r.drop_at.is_none());
	}
}
