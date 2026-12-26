//! [PC] [b30 LS] R&C1-parity speedrun tools for R&C3, behind the row "Speedrun timer" (default Off = nothing runs, nothing is drawn,
//! nothing is written). R&C1 has no tracker in this tree (the parity table says OpenRAC-only), so the splits file format is defined here.
//! Real time (RTA) runs from the first field after the timer starts; load-removed time (LRT) = RTA minus the time the game spends
//! loading. Loading [C: probe run ls_probe, RAC3_P4PROBE] = the loader state word 0x1d4b48 is not 5 (idle) or the exit flag 0x1d6674 is
//! 1 (the planet change request, the flight and the loads behind it); the level word 0x1d545c flips at the request, so an arrival is
//! "loading ended and the level word is another level". First arrival at a level of this run = a split. The first level seen
//! at the start is not a split. F12 resets (also turning the row Off). `RAC3_SPEEDTIMER=1` forces the row on for runs.
//! File `rac3_splits.txt` in the player dir, rewritten at every split: line 1 `RAC3 splits v1`, then per split
//! `index<TAB>planet<TAB>RTA<TAB>LRT` (times h:mm:ss.mmm), the same lines LiveSplit-style tools can read as columns.
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Instant;

pub const KEY: &str = "speedtimer";
const LEVEL: usize = 0x1d_545c;
const LOADER: usize = 0x1d_4b48;
const IDLE: u32 = 5;

#[derive(Clone, Debug, PartialEq)]
pub struct Split {
	pub level: u32,
	pub rta: u64,
	pub lrt: u64,
}

#[derive(Default, Debug)]
pub struct Run {
	started: bool,
	last_ms: u64,
	pub rta: u64,
	pub loads: u64,
	pub loading: bool,
	seen: u64,
	last_level: u32,
	pub splits: Vec<Split>,
}

impl Run {
	/// One field at wall clock `now` (ms): `level` = the level word, `loading` = the loader rule. True = a new split was added.
	pub fn step(&mut self, now: u64, level: u32, loading: bool) -> bool {
		let valid = (1..=39).contains(&level);
		if !self.started {
			if !valid || loading {
				return false;
			}
			*self = Run { started: true, last_ms: now, seen: 1 << level, last_level: level, ..Run::default() };
			return false;
		}
		let dt = now.saturating_sub(self.last_ms);
		self.last_ms = now;
		self.rta += dt;
		if loading {
			self.loads += dt;
		}
		self.loading = loading;
		if loading || !valid || level == self.last_level {
			return false;
		}
		self.last_level = level;
		if self.seen & (1 << level) != 0 {
			return false;
		}
		self.seen |= 1 << level;
		self.splits.push(Split { level, rta: self.rta, lrt: self.rta - self.loads });
		true
	}

	pub fn lrt(&self) -> u64 {
		self.rta - self.loads
	}
}

/// h:mm:ss.mmm (m:ss.mmm under an hour).
pub fn fmt(ms: u64) -> String {
	let (h, m, s) = (ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60);
	if h > 0 { format!("{h}:{m:02}:{s:02}.{:03}", ms % 1000) } else { format!("{m}:{s:02}.{:03}", ms % 1000) }
}

/// The splits file text.
pub fn file_text(splits: &[Split]) -> String {
	let mut t = String::from("RAC3 splits v1\n");
	for (i, s) in splits.iter().enumerate() {
		t += &format!("{}\t{}\t{}\t{}\n", i + 1, crate::planets::name(s.level).unwrap_or("?"), fmt(s.rta), fmt(s.lrt));
	}
	t
}

static RUN: Mutex<Option<Run>> = Mutex::new(None);
static RESET: AtomicBool = AtomicBool::new(false);

fn run() -> std::sync::MutexGuard<'static, Option<Run>> {
	RUN.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn on(o: &rac_engine::pcopts::PcOptions) -> bool {
	std::env::var_os("RAC3_SPEEDTIMER").is_some_and(|v| v != "0") || o.extra_get(KEY).is_some_and(|v| v.trim().eq_ignore_ascii_case("on"))
}

fn t0() -> Instant {
	static T: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
	*T.get_or_init(Instant::now)
}

fn w(ram: &[u8], a: usize) -> u32 {
	ram.get(a..a + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// Window thread: F12 resets the timer (true = taken; only while the row is On).
pub fn key(k: winit::keyboard::KeyCode, repeat: bool) -> bool {
	if k != winit::keyboard::KeyCode::F12 || !on(&crate::options::get()) {
		return false;
	}
	if !repeat {
		RESET.store(true, Ordering::SeqCst);
	}
	true
}

/// Game thread, once per field after the game ran (game.rs).
pub fn field(ram: &[u8], field: u64) {
	let enabled = on(&crate::options::get());
	let mut g = run();
	if !enabled || RESET.swap(false, Ordering::SeqCst) {
		if g.take().is_some() {
			eprintln!("rac3-ls: timer reset at field {field}");
		}
		if !enabled {
			return;
		}
	}
	if ram.len() < 0x1e_0000 {
		return;
	}
	let (level, loading) = (w(ram, LEVEL), w(ram, LOADER) != IDLE || crate::addrs::exit_flag(ram) == Some(1)); // [b159 P11c-1]
	let r = g.get_or_insert_with(Run::default);
	let was = (r.loading, r.splits.len());
	let split = r.step(t0().elapsed().as_millis() as u64, level, loading);
	if was.0 != r.loading {
		eprintln!("rac3-ls: field {field} loading {} (level {level}) RTA {} LRT {}", r.loading, fmt(r.rta), fmt(r.lrt()));
	}
	if split {
		let s = r.splits.last().cloned().unwrap();
		eprintln!("rac3-ls: SPLIT {} level {} ({}) RTA {} LRT {}", r.splits.len(), s.level, crate::planets::name(s.level).unwrap_or("?"), fmt(s.rta), fmt(s.lrt));
		let _ = std::fs::write(rac_engine::pcopts::player_dir().join("rac3_splits.txt"), file_text(&r.splits));
	}
}

/// Window thread: the small overlay at the bottom left (timer lines + the last 3 splits).
pub fn draw(hud: &mut Vec<rac_engine::overlay::Quad>, _w: f32, h: f32) {
	if !on(&crate::options::get()) {
		return;
	}
	let g = run();
	let Some(r) = g.as_ref().filter(|r| r.started) else { return };
	let size = (h * 0.026).max(8.0);
	let mut lines = vec![(format!("RTA {}", fmt(r.rta)), [1.0, 1.0, 1.0, 0.95]), (format!("LRT {}{}", fmt(r.lrt()), if r.loading { " LOAD" } else { "" }), if r.loading { [1.0, 0.8, 0.3, 0.95] } else { [0.6, 1.0, 0.7, 0.95] })];
	let from = r.splits.len().saturating_sub(3);
	for (i, s) in r.splits.iter().enumerate().skip(from) {
		lines.push((format!("{} {} {}", i + 1, crate::planets::name(s.level).unwrap_or("?"), fmt(s.lrt)), [0.8, 0.9, 1.0, 0.9]));
	}
	let x = h * 0.02;
	let top = h - size * 1.25 * lines.len() as f32 - h * 0.03;
	let wmax = lines.iter().map(|l| rac_engine::overlay::text_width(&l.0, size)).fold(0.0, f32::max);
	rac_engine::overlay::rect(hud, [x - 4.0, top - 3.0, wmax + 8.0, size * 1.25 * lines.len() as f32 + 4.0], [0.0, 0.0, 0.0, 0.45]);
	for (i, (s, c)) in lines.iter().enumerate() {
		rac_engine::overlay::text(hud, s, x, top + i as f32 * size * 1.25, size, *c);
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn time_format() {
		assert_eq!(fmt(61_234), "1:01.234");
		assert_eq!(fmt(3_600_000 + 5_007), "1:00:05.007");
	}

	#[test]
	fn the_timer_pauses_in_loads_and_splits_on_first_arrival() {
		let mut r = Run::default();
		assert!(!r.step(0, 0, false), "no valid level yet");
		assert!(!r.step(1000, 2, false));
		assert!(!r.step(2000, 2, false) && r.rta == 1000, "the start level is not a split");
		assert!(!r.step(3000, 3, true), "the level word flips at the request: loading, no split");
		assert!(!r.step(9000, 3, true));
		assert_eq!((r.rta, r.loads, r.lrt()), (8000, 7000, 1000));
		assert!(r.step(9500, 3, false), "arrival");
		assert_eq!(r.splits, vec![Split { level: 3, rta: 8500, lrt: 1500 }]);
		assert!(!r.step(9600, 3, false));
		assert!(!r.step(9700, 2, true) && !r.step(9800, 2, false), "back to a seen level: no split");
		assert_eq!(r.splits.len(), 1);
	}

	#[test]
	fn file_lines() {
		let t = file_text(&[Split { level: 3, rta: 8500, lrt: 1500 }]);
		assert!(t.starts_with("RAC3 splits v1\n1\t") && t.ends_with("\t0:08.500\t0:01.500\n"));
	}
}
