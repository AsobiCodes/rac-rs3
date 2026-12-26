//! - `hold(n)`: the game thread asks for `n` hushed fields (each field the native title is up: 2; a press into retail: `PRESS_HUSH`).
//! - `hushed`: game.rs, each field's SPU batch right after `spumix::drain`: a hushed field keys on no BANK voice; stream voices still
//!   start (their key-on follows a `StreamSrc` in the same batch: the music), the R&C1 `retail::snd::hush_batch` / R&C2
//!   `modern_tabs::hushed` rule, byte for byte the same filter.
//! - `tick`: queue a UI event. The game thread maps events to R3's original sounds (`bank`) once per field.
pub mod bank;

use rac_engine::spumix::Batch;
use rac_engine::ui::UiSound;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

/// Hushed fields after a press into retail (the press itself, the page change and its open sound).
pub const PRESS_HUSH: u32 = 12;

static HUSH: AtomicU32 = AtomicU32::new(0);
static FIELD: AtomicU64 = AtomicU64::new(0);

/// Game thread: at least `n` more fields are hushed.
pub fn hold(n: u32) {
	HUSH.fetch_max(n, Ordering::Relaxed);
}

/// Hushed fields left (tests, logs).
pub fn left() -> u32 {
	HUSH.load(Ordering::Relaxed)
}

/// The key-on mask kept when `streams` are the voices that got a stream in the same batch. Pure.
pub fn keep(kon: u32, streams: u32) -> u32 {
	kon & streams
}

/// game.rs: the field's batch with retail's bank voices dropped while hushed (one hushed field used per call).
pub fn hushed(mut b: Batch) -> Batch {
	use ee_oracle::snd989::voices::Reg;
	if HUSH.load(Ordering::Relaxed) == 0 {
		return b;
	}
	HUSH.fetch_sub(1, Ordering::Relaxed);
	let mut stream = [0u32; 2]; // per core: voices that got a stream this batch
	for e in b.ev.iter().filter(|e| e.w.reg == Reg::StreamSrc) {
		let v = e.w.index as usize;
		if v < 48 {
			stream[v / 24] |= 1 << (v % 24);
		}
	}
	b.ev.retain_mut(|e| {
		if e.w.reg != Reg::Kon {
			return true;
		}
		e.w.value = keep(e.w.value, stream.get(e.w.index as usize).copied().unwrap_or(0));
		e.w.value != 0
	});
	b
}

/// Game thread: the field the front end runs (log lines only).
pub fn at(field: u64) {
	FIELD.store(field, Ordering::Relaxed);
}

/// Queue a native menu sound, including in silent diagnostic runs.
pub fn tick(s: UiSound) {
	rac_engine::ui::sound::request(s);
	if std::env::var_os("RAC3_LOG").is_some() {
		let w = match s {
			UiSound::Move => "move",
			UiSound::Select => "select",
			UiSound::Back => "back",
		};
		eprintln!("rac3: nm1: sound {w} at field {}", FIELD.load(Ordering::Relaxed));
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn only_stream_voices_keep_their_key_on_and_holds_only_grow() {
		assert_eq!(keep(0b1011, 0b0010), 0b0010);
		assert_eq!(keep(0xff, 0), 0);
		HUSH.store(0, Ordering::Relaxed);
		hold(2);
		hold(PRESS_HUSH);
		hold(2);
		assert_eq!(left(), PRESS_HUSH);
		HUSH.store(0, Ordering::Relaxed);
	}
}
