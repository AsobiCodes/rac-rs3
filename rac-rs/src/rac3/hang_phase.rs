//! [PC] [b76 SY] The game thread's step marker for the stall notes (engine `runlog::Phase`) and the field heartbeat (engine `hang`).
//! A stuck game thread is logged with the step it is in ("frame" = inside the machine's field, "post" = the host work after it)
//! by `hang-watch` after 5 s without a field, and the window watchdog's notes name it too. Log only: nothing is stopped.
use rac_engine::hang::Beat;
use rac_engine::runlog::Phase;
use std::sync::Arc;
use std::time::Duration;

pub(crate) const STEPS: &[&str] = &["pre", "frame", "post"];
pub(crate) static PHASE: Phase = Phase::new(STEPS);
pub(crate) const PRE: usize = 0;
pub(crate) const FRAME: usize = 1;
pub(crate) const POST: usize = 2;

/// Seconds without a field that count as a stall (RAC3_HANG_SECS overrides it: the forced-hang proof uses 2).
fn stall() -> Duration {
	let s = std::env::var("RAC3_HANG_SECS").ok().and_then(|v| v.parse::<u64>().ok()).filter(|s| *s > 0).unwrap_or(rac_engine::hang::STALL_SECS);
	Duration::from_secs(s)
}

/// On the game thread, once: registers the marker and starts the monitor.
pub(crate) fn start() -> Arc<Beat> {
	rac_engine::runlog::watch(&PHASE);
	rac_engine::runlog::watch_names(&["ee"]);
	let beat = Arc::new(Beat::default());
	rac_engine::hang::start_monitor(beat.clone(), stall());
	beat
}

/// A test hook for the forced-hang proof: RAC3_FORCE_HANG=<field> sleeps the game thread 8 s at that field (inside the "frame" step).
pub(crate) fn forced(field: u64) -> bool {
	static AT: std::sync::OnceLock<Option<u64>> = std::sync::OnceLock::new();
	*AT.get_or_init(|| std::env::var("RAC3_FORCE_HANG").ok().and_then(|v| v.parse().ok())) == Some(field)
}
