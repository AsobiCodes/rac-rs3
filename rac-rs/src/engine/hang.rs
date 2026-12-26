//! [PC] Hang detection for the game thread, game-neutral (R&C3 caller; R&C2 `ramdump::hang_report` is the older copy: debt).
//! - `report`: after a "spin" error (the game thread never reached its vblank wait): pc samples, registers and the stack's code words
//!   on stderr, the RAM into `hang.bin` when RAC_RAMDUMP_DIR is set.
//! - `Beat` + `start_monitor`: the game thread stores its field number once per field; a monitor thread logs ONE line when no field
//!   finished for `STALL_SECS` (what the thread was doing = the `runlog::Phase` steps, plus the watchdog's stack notes), and one line
//!   when it runs again. It never kills or stops anything.
use ee_oracle::Machine;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const STALL_SECS: u64 = 5;

pub fn report(m: &Machine) {
	let mut pcs = std::collections::BTreeMap::<u32, u32>::new();
	for _ in 0..20000 {
		*pcs.entry(m.cpu.pc).or_default() += 1;
		std::hint::spin_loop();
	}
	eprintln!("hang: pc samples {:x?}", pcs);
	let g = |i: usize| m.cpu.g(i) as u32;
	eprintln!("hang: ra {:08x} sp {:08x} a0-a3 {:08x} {:08x} {:08x} {:08x} s0-s3 {:08x} {:08x} {:08x} {:08x} v0 {:08x} v1 {:08x}", g(31), g(29), g(4), g(5), g(6), g(7), g(16), g(17), g(18), g(19), g(2), g(3));
	let sp = g(29);
	let words: Vec<String> = (0..256u32)
		.map(|i| ((sp + i * 4) & 0x01ff_fffc) as usize)
		.filter(|a| a + 4 <= m.cpu.mem.ram.len())
		.map(|a| u32::from_le_bytes(m.cpu.mem.ram[a..a + 4].try_into().unwrap()))
		.filter(|v| (0x100000..0x500000).contains(v) && v % 4 == 0)
		.map(|v| format!("{v:x}"))
		.collect();
	eprintln!("hang: stack code words: {}", words.join(" "));
	if let Ok(dir) = std::env::var("RAC_RAMDUMP_DIR") {
		let _ = std::fs::write(format!("{dir}/hang.bin"), &m.cpu.mem.ram[..m.cpu.mem.ram.len().min(32 << 20)]);
	}
}

/// The game thread's heartbeat.
#[derive(Default)]
pub struct Beat {
	field: AtomicU64,
	stop: AtomicBool,
}

impl Beat {
	/// One finished field (the game thread, every field: one relaxed store).
	#[inline]
	pub fn field(&self, n: u64) {
		self.field.store(n, Relaxed);
	}
	pub fn stop(&self) {
		self.stop.store(true, Relaxed);
	}
}

/// What a stall note says (pure, for tests).
pub fn stall_line(field: u64, secs: u64, phases: &str) -> String {
	format!("game thread: no field finished for {secs} s (last field {field}); step: {phases}")
}

/// Starts the monitor thread (`stall` = the seconds without a field that count as a stall; STALL_SECS normally). Loading screens that
/// really take that long are logged too: it is a note, not an action.
pub fn start_monitor(beat: Arc<Beat>, stall: Duration) {
	let _ = std::thread::Builder::new().name("hang-watch".into()).spawn(move || {
		let (mut last, mut since, mut told) = (u64::MAX, Instant::now(), false);
		while !beat.stop.load(Relaxed) && Arc::strong_count(&beat) > 1 {
			std::thread::sleep(Duration::from_millis(250));
			let f = beat.field.load(Relaxed);
			if f != last {
				if told {
					eprintln!("game thread: running again at field {f} after {:.1} s", since.elapsed().as_secs_f32());
				}
				(last, since, told) = (f, Instant::now(), false);
			} else if !told && since.elapsed() >= stall {
				told = true;
				eprintln!("{}", stall_line(f, since.elapsed().as_secs(), &crate::runlog::phases_text()));
			}
		}
	});
}

#[cfg(test)]
mod tests {
	#[test]
	fn the_stall_line_names_the_step() {
		assert_eq!(super::stall_line(12, 6, "ee: frame (lap 13)"), "game thread: no field finished for 6 s (last field 12); step: ee: frame (lap 13)");
	}
}
