//! Optional capture fence for hidden tours. The normal single-slot presenter can
//! replace unread pictures. Hold only selected fields until the window saves them,
//! or the GS reports that the field has no picture. Disabled for normal play.

use std::sync::{Condvar, Mutex};
use std::time::Duration;

#[derive(Debug)]
pub struct CaptureFields {
	spans: std::sync::RwLock<Vec<(u64, u64)>>,
	through: Mutex<u64>,
	ready: Condvar,
}

impl CaptureFields {
	pub fn parse(list: &str, last: u64) -> Result<Self, String> {
		let mut spans = Vec::new();
		for span in list.split(',').map(str::trim) {
			let (a, b) = span.split_once('-').unwrap_or((span, span));
			let (Ok(a), Ok(b)) = (a.parse::<u64>(), b.parse::<u64>()) else {
				return Err(format!("invalid capture range {span:?}"));
			};
			if a == 0 || a > b || b > last || spans.len() >= 128 {
				return Err(format!("capture range {span:?} outside 1..={last} or too many ranges"));
			}
			spans.push((a, b));
		}
		Ok(Self { spans: spans.into(), through: Mutex::new(0), ready: Condvar::new() })
	}

	/// The test server (serve.rs): nothing asked for; the same fields counted from `base`; the next order's fields in place of these.
	pub fn none() -> Self {
		Self { spans: Vec::new().into(), through: Mutex::new(0), ready: Condvar::new() }
	}

	pub fn moved(self, base: u64) -> Self {
		for s in self.spans.write().unwrap_or_else(|e| e.into_inner()).iter_mut() {
			*s = (s.0 + base, s.1 + base);
		}
		self
	}

	pub fn replace(&self, by: Option<Self>) {
		let new = by.map(|b| b.spans.into_inner().unwrap_or_else(|e| e.into_inner())).unwrap_or_default();
		*self.spans.write().unwrap_or_else(|e| e.into_inner()) = new;
	}

	pub fn wants(&self, field: u64) -> bool {
		self.spans.read().unwrap_or_else(|e| e.into_inner()).iter().any(|&(a, b)| (a..=b).contains(&field))
	}

	pub fn finish(&self, field: u64) {
		if self.wants(field) {
			let mut done = self.through.lock().unwrap_or_else(|e| e.into_inner());
			*done = (*done).max(field);
			self.ready.notify_one();
		}
	}

	/// Called by the field producer only after submitting a field. Limit the
	/// wait even on device loss, a window close, or an aborted render thread.
	pub fn wait(&self, field: u64, budget: Duration) -> bool {
		if !self.wants(field) {
			return true;
		}
		let done = self.through.lock().unwrap_or_else(|e| e.into_inner());
		let (done, _) = self.ready.wait_timeout_while(done, budget, |n| *n < field).unwrap_or_else(|e| e.into_inner());
		*done >= field
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn only_explicit_intervals_can_block() {
		let plan = CaptureFields::parse("4, 9-12, 19", 19).unwrap();
		assert_eq!((0..=20).filter(|&f| plan.wants(f)).collect::<Vec<_>>(), [4, 9, 10, 11, 12, 19]);
		assert!(plan.wait(3, Duration::ZERO));
		assert!(!plan.wait(4, Duration::ZERO));
		plan.finish(4);
		assert!(plan.wait(4, Duration::ZERO));
		assert!(!plan.wait(9, Duration::ZERO));
		std::thread::scope(|s| {
			s.spawn(|| plan.finish(9));
			assert!(plan.wait(9, Duration::from_secs(2)));
		});
		assert!(!plan.wait(10, Duration::ZERO));
	}

	#[test]
	fn refuse_bad_intervals() {
		for bad in ["", "-1", "3,0", "7-2", "7-", "7-10", "9,,1", "0-0", "1-2-3"] {
			assert!(CaptureFields::parse(bad, 9).is_err());
		}
	}
}
