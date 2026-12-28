//! [PC] [P89] When a shader may be built in the background (no retail counterpart). While the game is played, one builder at a time and only when
//! the game keeps its speed; on loading pages, in menus, in films and in `--prepare` all of them. Measured on a laptop with six cores: eight
//! builders took a large level down to 38 of 50 steps a second for minutes.
//! [FPS8] Up to 12 processor threads (`calm`): one builder in all, also when it began on a loading page, a higher bar for the speed, and
//! after each job a rest as long as the job while the game is too slow. A single set can take the driver four minutes there (RTX 3060
//! laptop: `bindless.pipeline` set 6, 233 s) and nothing can halt it half way: a thread stopped inside the driver may hold its lock.
//! A set a frame asked for goes before the ones nobody has asked for yet; until it is there a simpler one stands in (metalpipe.rs `get`).
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// Below this share of the game's own speed the builders wait...
const SPEED: f64 = 0.96;
/// ...for this long, then it is looked at again.
const PAUSE: Duration = Duration::from_secs(5);
/// But one job every so often, or a slow PC never gets done.
const AT_LEAST: Duration = Duration::from_secs(30);

/// Few processor threads: the builders give way more. RAC_TUNE=shader_calm=0 / 1: never / always.
pub(crate) fn calm() -> bool {
	static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	*ON.get_or_init(|| match crate::devtune::f32("shader_calm", -1.) {
		v if v >= 0. => v >= 0.5,
		_ => std::thread::available_parallelism().is_ok_and(|n| n.get() <= 12),
	})
}

/// Threads of the background work beside a running game.
pub(crate) fn beside_game() -> usize {
	if calm() { 1 } else { 2 }
}

static PLAY: AtomicBool = AtomicBool::new(false);
static RUNNING: AtomicUsize = AtomicUsize::new(0);
static STATE: Mutex<State> = Mutex::new(State { seen: None, slow: None, last: None, rest: AT_LEAST });

struct State {
	/// Since when, and from which field on, the speed is measured.
	seen: Option<(Instant, u64)>,
	/// The game was too slow at this moment.
	slow: Option<Instant>,
	/// The last job that began in play.
	last: Option<Instant>,
	/// How long a slow game is left alone after `last`.
	rest: Duration,
}

/// Once per picture. `play`: the world is on the screen and moves.
pub fn frame(play: bool, field: u64) {
	PLAY.store(play, Ordering::Release);
	let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
	if !play {
		s.seen = None;
		return;
	}
	let Some((t, f)) = s.seen else {
		s.seen = Some((Instant::now(), field));
		return;
	};
	let dt = t.elapsed();
	// One field more or less in a second is already 2 %: the higher bar needs the longer look.
	if dt >= Duration::from_secs(if calm() { 3 } else { 1 }) {
		if (field.saturating_sub(f)) as f64 / dt.as_secs_f64() < (if calm() { 0.98 } else { SPEED }) * f64::from(crate::field::field_rate()) {
			s.slow = Some(Instant::now());
		}
		s.seen = Some((Instant::now(), field));
	}
}

/// A builder at work; the next one may begin when it is dropped.
pub(crate) struct Turn(Instant);
impl Drop for Turn {
	fn drop(&mut self) {
		if calm() {
			let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
			s.last = Some(Instant::now());
			s.rest = AT_LEAST.max(self.0.elapsed());
		}
		RUNNING.fetch_sub(1, Ordering::AcqRel);
	}
}

/// An installed R&C3 draws its maps with the new renderer alone. The sets nobody has asked for are those of the one before: 600 to 860 pipelines at
/// every start, 30 to 45 s of a processor core during play. They wait for the next loading page, menu or film. RAC_TUNE=shader_in_play=1: as before.
fn wanted_only() -> bool {
	static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	*ON.get_or_init(|| super::gpu_lost::new_look_only() && crate::devtune::f32("shader_in_play", 0.) < 0.5)
}

/// Recheck the gate between two independent driver calls. A job that
/// began during loading can otherwise keep compiling for a minute in play.
pub(crate) fn spare_room_time() -> bool {
    !super::metalpipe::boot::groups::stopped() && (!PLAY.load(Ordering::Acquire) || !wanted_only())
}

/// Waits until a job may begin. None: the program ends. `asked`: a frame wants this set.
pub(crate) fn enter(asked: bool) -> Option<Turn> {
	loop {
		if super::metalpipe::boot::groups::stopped() {
			return None;
		}
		if !PLAY.load(Ordering::Acquire) {
			RUNNING.fetch_add(1, Ordering::AcqRel);
			return Some(Turn(Instant::now()));
		}
		if (asked || super::pipewarm::idle() && !wanted_only()) && free() && RUNNING.compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire).is_ok() {
			STATE.lock().unwrap_or_else(|e| e.into_inner()).last = Some(Instant::now());
			return Some(Turn(Instant::now()));
		}
		std::thread::sleep(Duration::from_millis(50));
	}
}

fn free() -> bool {
	let s = STATE.lock().unwrap_or_else(|e| e.into_inner());
	may(s.slow.map(|t| t.elapsed()), s.last.map(|t| t.elapsed()), s.rest)
}

fn may(slow: Option<Duration>, last: Option<Duration>, rest: Duration) -> bool {
	slow.is_none_or(|t| t > PAUSE) || last.is_none_or(|t| t > rest)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_slow_game_holds_the_builders_but_not_for_ever() {
		let s = |n| Some(Duration::from_secs(n));
		assert!(may(None, s(1), AT_LEAST), "full speed");
		assert!(!may(s(1), s(3), AT_LEAST), "too slow a moment ago");
		assert!(may(s(6), s(6), AT_LEAST), "long enough ago");
		assert!(may(s(1), s(31), AT_LEAST), "one job every half minute all the same");
		assert!(!may(s(1), s(200), Duration::from_secs(233)), "after a long one as long a rest");
	}
}
