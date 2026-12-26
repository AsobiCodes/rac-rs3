//! `RAC_SLIM_TEST` (comma list): `log` = one line per file read (start and seconds since the first one, reading, unpacking, thread), `threads=N` = at
//! most N threads unpack, `high` = those helpers at normal priority, not one step below, `old` = as on a processor without AVX2, `older` = without SSE4.1 either, `room=N` = the packer believes that N MB are free on the drive and a write past that
//! breaks off in the middle.
use std::path::Path;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicI64, Ordering::Relaxed};
use std::time::Instant;

#[derive(Default)]
pub struct Set { pub log: bool, pub high: bool, pub threads: Option<usize>, pub room: Option<AtomicI64> }

pub fn set() -> &'static Set {
	static S: OnceLock<Set> = OnceLock::new();
	S.get_or_init(|| {
		let mut s = Set::default();
		let v = std::env::var("RAC_SLIM_TEST").unwrap_or_default();
		for w in v.split(',') {
			match w { "log" => s.log = true, "high" => s.high = true, "old" => super::old_cpu(1), "older" => super::old_cpu(2), _ => if let Some(n) = w.strip_prefix("threads=") { s.threads = n.parse().ok() } else if let Some(n) = w.strip_prefix("room=") { s.room = n.parse().ok().map(|n: i64| AtomicI64::new(n << 20)) } }
		}
		s
	})
}

/// `room=`: writes `n` bytes (negative: gives them back). False = they do not fit.
pub fn room(n: i64) -> bool {
	let Some(r) = &set().room else { return true };
	if r.fetch_sub(n, Relaxed) >= n { return true }
	r.fetch_add(n, Relaxed);
	false
}

/// The times of one read, printed when it goes.
pub struct Clock<'a>(Option<(Instant, Instant, String, &'a Path)>);
impl<'a> Clock<'a> {
	pub fn new(p: &'a Path) -> Self { Self(set().log.then(|| { let now = Instant::now(); (now, now, String::new(), p) })) }
	pub fn mark(&mut self, what: &str, bytes: usize) {
		if let Some(c) = &mut self.0 {
			let now = Instant::now();
			c.2 += &format!(" {what} {:.1} ms {bytes}", (now - c.1).as_secs_f64() * 1e3);
			c.1 = now;
		}
	}
}
impl Drop for Clock<'_> {
	fn drop(&mut self) {
		static FIRST: OnceLock<Instant> = OnceLock::new();
		let Some(c) = &self.0 else { return };
		let t = std::thread::current();
		println!("slim: at {:.1} ms{} | {} | {}", c.0.saturating_duration_since(*FIRST.get_or_init(|| c.0)).as_secs_f64() * 1e3, c.2, t.name().unwrap_or("-"), c.3.display());
	}
}
