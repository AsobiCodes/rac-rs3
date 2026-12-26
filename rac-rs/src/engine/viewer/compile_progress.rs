//! Count finished driver work, independently of the number of pictures presented.
//! A setup pipeline is one unit. Lazy arrays are counted once, at their OnceLock.
use std::sync::{Mutex, OnceLock};
use std::sync::atomic::{AtomicBool,AtomicUsize,Ordering};
use std::time::{Duration,Instant};

static ACTIVE: AtomicBool = AtomicBool::new(false);
static BUILT: AtomicUsize = AtomicUsize::new(0);
static TOTAL: AtomicUsize = AtomicUsize::new(0);
static WRITE: Mutex<Option<Instant>> = Mutex::new(None);
static SENDING: AtomicBool = AtomicBool::new(false);

pub fn start() {
	if super::registry::enabled() { return; }
	// gpu/setup.rs: 26 fixed level pipelines (including the scene instancer)
	// and the 14 entries in part_pipes. Additional sets register on submission.
	BUILT.store(0,Ordering::Relaxed);
	TOTAL.store(40,Ordering::Relaxed);
	ACTIVE.store(true,Ordering::Release);
}

pub fn counts() -> (usize,usize) {
	if super::registry::enabled() { return super::registry::counts(); }
	let ready = BUILT.load(Ordering::Acquire);
	let count = (ready, TOTAL.load(Ordering::Acquire).max(ready));
	if crate::diag::on() { observe(count); }
	count
}

/// Called by the event loop, including hidden launches where there is no GDI
/// card. Report progress and the longest gap between pump callbacks independently
/// of the render worker. No timer, additional worker or synchronous cache read.
fn observe(count: (usize, usize)) {
	struct Sample {
		last: Instant,
		logged: Instant,
		count: (usize, usize),
		gap: Duration,
	}
	static SAMPLE: Mutex<Option<Sample>> = Mutex::new(None);
	let Ok(mut state) = SAMPLE.try_lock() else { return };
	let now = Instant::now();
	let s = state.get_or_insert(Sample { last: now, logged: now, count: (0, 0), gap: Duration::ZERO });
	s.gap = s.gap.max(now.saturating_duration_since(s.last));
	s.last = now;
	if s.count != count || (count.0 < count.1 && now.duration_since(s.logged) >= Duration::from_secs(2)) {
		eprintln!("shader progress: {} / {} sets, longest pump gap {} ms", count.0, count.1, s.gap.as_millis());
		s.logged = now;
		s.gap = Duration::ZERO;
		s.count = count;
	}
}

pub(crate) fn queued() {
	if ACTIVE.load(Ordering::Relaxed) { TOTAL.fetch_add(1,Ordering::Relaxed); }
}

pub(crate) fn completed() {
	if !ACTIVE.load(Ordering::Acquire) { return; }
	BUILT.fetch_add(1,Ordering::Release);
	let Some(cache) = super::pipewarm::cache() else { return };
	let Ok(mut last) = WRITE.try_lock() else { return };
	if last.is_some_and(|t| t.elapsed() < Duration::from_secs(4)) || SENDING.swap(true,Ordering::AcqRel) { return; }
	*last = Some(Instant::now());
	drop(last);
	if std::thread::Builder::new().name("pipeline-checkpoint".into()).spawn(move || {
		cache.save();
		SENDING.store(false,Ordering::Release);
	}).is_err() { SENDING.store(false,Ordering::Release); }
}

/// The event loop is still running when close is requested. A slow driver
/// must not prevent cancellation. Keep the last complete file on timeout.
pub fn closing(wait: bool) {
	static FINAL: OnceLock<std::sync::Mutex<std::sync::mpsc::Receiver<()>>> = OnceLock::new();
	let rx = FINAL.get_or_init(|| {
		let (tx,rx) = std::sync::mpsc::channel();
		if let Some(c) = super::pipewarm::cache() {
			let _ = std::thread::Builder::new().name("pipeline-quit".into()).spawn(move || {
				c.save();
				let _ = tx.send(());
			});
		}
		Mutex::new(rx)
	});
	// Only after run_app returns. The window thread never waits during pumping.
	if wait {
		if let Ok(r) = rx.lock() { let _ = r.recv_timeout(Duration::from_millis(850)); }
	}
}
