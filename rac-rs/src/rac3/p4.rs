//! [PC] [b24 P4] Game-thread entry of package P4 (fast travel, debug mode): one call per field from game.rs after the field ran.
//! `RAC3_P4PROBE=1` prints the trip words each time one changes (find-out runs only).

use std::sync::atomic::{AtomicBool, Ordering};

/// The front end's trip state word (gp - 0x7d68), the exit flag, the next / current level words, the loaded image pointer.
const WORDS: [(&str, usize); 7] = [("loader", 0x1d_4b48), ("hold", 0x1d_4b4c), ("ready", 0x1d_b8cc), ("exit", 0x1d_6674), ("next", 0x1d_9d04), ("cur", 0x1d_545c), ("image", 0x1d_4b50)];

static PROBE: AtomicBool = AtomicBool::new(false);

pub(crate) struct P4 {
	last: [u32; 7],
	armed: bool,
	blk: Option<u32>,
	/// [b26 R] The segment clock `t` seen last field, how many natural +1 ticks were seen, and whether the block was disowned.
	seg_t: Option<u32>,
	ticks: u8,
	off: bool,
}

impl P4 {
	pub(crate) fn new() -> P4 {
		PROBE.store(std::env::var_os("RAC3_P4PROBE").is_some(), Ordering::Relaxed);
		P4 { last: [u32::MAX; 7], armed: false, blk: None, seg_t: None, ticks: 0, off: false }
	}

	pub(crate) fn field(&mut self, m: &mut ee_oracle::Machine, field: u64) {
		dump(m, field);
		stack(m, field);
		if crate::debug_keys::field(&mut m.cpu.mem.ram[..], field) { // [b29 D] god / ammo / bolts / hide HUD + the test feed
			WARP.store(1, Ordering::Relaxed);
		}
		self.warp(m, field);
		self.travel(m, field);
		crate::section_skip::field(&mut m.cpu.mem.ram, field);
		if PROBE.load(Ordering::Relaxed) {
			let now = WORDS.map(|w| rdr(&m.cpu.mem.ram, w.1 as u32));
			if now != self.last {
				let s: Vec<String> = WORDS.iter().zip(now).map(|(w, v)| format!("{}={v:#x}", w.0)).collect();
				eprintln!("rac3-p4: field {field} pc {:08x} {}", m.cpu.pc, s.join(" "));
				self.last = now;
			}
		}
	}
}

/// `RAC3_P4DUMP=f1,f2,...` and `RAC3_P4DIR=dir`: the whole RAM after those fields (find-out runs only).
pub(crate) fn dump(m: &ee_oracle::Machine, field: u64) {
	let Ok(list) = std::env::var("RAC3_P4DUMP") else { return };
	if list.split(',').any(|f| f.trim().parse::<u64>().ok() == Some(field)) {
		let dir = std::env::var("RAC3_P4DIR").unwrap_or_else(|_| ".".into());
		let _ = std::fs::write(format!("{dir}/ram_{field}.bin"), &m.cpu.mem.ram[..0x200_0000.min(m.cpu.mem.ram.len())]);
	}
}

/// `RAC3_P4STACK=f1,f2`: the return-address candidates on the guest stack after those fields (words that follow a `jal` / `jalr`).
pub(crate) fn stack(m: &mut ee_oracle::Machine, field: u64) {
	let Ok(list) = std::env::var("RAC3_P4STACK") else { return };
	if !list.split(',').any(|f| f.trim().parse::<u64>().ok() == Some(field)) {
		return;
	}
	let sp = m.cpu.g(29) as u32;
	let mut out = Vec::new();
	for k in 0..0x30u32 {
		let w = rdr(&m.cpu.mem.ram, sp + 4 * k);
		if (0x10_0000..0x60_0000).contains(&w) && w & 3 == 0 {
			let prev = rdr(&m.cpu.mem.ram, w - 8);
			if prev >> 26 == 3 || (prev >> 26 == 0 && prev & 0x3f == 9) {
				out.push(format!("{:x}@{:x}", w, 4 * k));
			}
		}
	}
	eprintln!("rac3-p4: stack field {field} sp {sp:x} pc {:x}: {}", m.cpu.pc, out.join(" "));
}

fn rdr(ram: &[u8], a: u32) -> u32 {
	ram.get(a as usize..a as usize + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// Loader state word, its HOLD word (the flight clears it at its closing segment, R&C2's design) and the exit flag [C: probe run p4b,
/// level 1 -> 2: state 2 and hold 1 from field 119 to ~400, hold 0 and state 5 when the flight ends; exit flag 1 from the request].
const LOADER: usize = 0x1d_4b48;
const HOLD: usize = 0x1d_4b4c;

/// Fast travel's flight cut: with the exit flag set, the loader in state 2 and its hold word set, the hold is cleared (the loader goes
/// on at once, the flight function ends on its own as soon as the loader is done). Returns true when it wrote.
pub(crate) fn fast_travel_hold(m: &mut ee_oracle::Machine) -> bool {
	let ram = &m.cpu.mem.ram;
	// [b159 P11c-1] the exit flag of the image in RAM, not one address
	if crate::addrs::exit_flag(ram) != Some(1) || rdr(ram, LOADER as u32) != 2 || rdr(ram, HOLD as u32) == 0 {
		return false;
	}
	m.cpu.mem.wr32(HOLD as u32, 0);
	true
}


const SEG_SIG: [u32; 5] = [0x27bd_ffe0, 0x3c02_001e, 0xffb0_0000, 0x2404_0001, 0xffb1_0008];

/// The segment clock block of this level's image, found by the signature (None = not found).
pub(crate) fn seg_block(ram: &[u8]) -> Option<u32> {
	let end = ram.len().min(0x80_0000);
	let mut found = (0x2c_0000..end.saturating_sub(40)).step_by(4).filter_map(|p| {
		let ok = SEG_SIG.iter().enumerate().all(|(i, w)| rdr(ram, (p + 4 * i) as u32) == *w);
		let a = rdr(ram, (p + 20) as u32);
		let tail = rdr(ram, (p + 24) as u32) == 0xffbf_0010 && rdr(ram, (p + 28) as u32) == 0x0000_882d;
		(ok && tail && a >> 16 == 0x2450).then(|| 0x1e_0000u32.wrapping_add((a & 0xffff) as u16 as i16 as i32 as u32))
	});
	let first = found.next()?;
	found.next().is_none().then_some(first)
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Tick {
	/// First sight, or the same value again.
	Wait,
	Ok,
	Bad,
}

/// One field's look at the clock `t`: +1 is a tick (counted), the same value waits, anything else (a jump, a fall) is not a clock.
/// A fall to a small value is the segment restarting and only re-bases.
pub(crate) fn tick(last: &mut Option<u32>, ticks: &mut u8, t: u32) -> Tick {
	let r = match *last {
		None => Tick::Wait,
		Some(l) if t == l => Tick::Wait,
		Some(l) if t == l.wrapping_add(1) => {
			*ticks = ticks.saturating_add(1);
			Tick::Ok
		}
		Some(_) if t < 4 => Tick::Wait,
		Some(_) => Tick::Bad,
	};
	*last = Some(t);
	r
}

/// Fast travel: after the hold was cleared, every segment of the flight is cut at once (`t` = `len`), so the flight and its closing
/// segment end as soon as the loader allows. Returns true when it wrote.
pub(crate) fn cut_segments(m: &mut ee_oracle::Machine, blk: u32) -> bool {
	let (t, len) = (blk + 0x34, rdr(&m.cpu.mem.ram, blk + 0x40) & 0xffff);
	if !(1..0x2000).contains(&len) || rdr(&m.cpu.mem.ram, t) >= len {
		return false;
	}
	m.cpu.mem.wr32(t, len);
	true
}

impl P4 {
	/// Fast travel (Game row `fasttravel`, or env RAC3_FASTTRAVEL for runs), once per field: arm on the hold clear, then cut segments.
	fn travel(&mut self, m: &mut ee_oracle::Machine, field: u64) {
		let exit = crate::addrs::exit_flag(&m.cpu.mem.ram).unwrap_or(0); // [b159 P11c-1]
		if exit != 1 {
			(self.armed, self.blk, self.seg_t, self.ticks, self.off) = (false, None, None, 0, false);
			return;
		}
		if !(std::env::var_os("RAC3_FASTTRAVEL").is_some() || crate::opt_rows_p4::travel_on(&crate::options::get())) {
			return;
		}
		if !self.armed && fast_travel_hold(m) {
			self.blk = seg_block(&m.cpu.mem.ram);
			self.armed = self.blk.is_some();
			eprintln!("rac3-p4: fast travel: hold cleared at field {field}, segment block {:x?}", self.blk);
		}
		if let Some(b) = self.blk.filter(|_| self.armed && !self.off) {
			if rdr(&m.cpu.mem.ram, LOADER as u32) == 5 {
				// Write only once `t` was seen to tick +1 per field (a look-alike block never does); a jump disowns the block.
				let t = rdr(&m.cpu.mem.ram, b + 0x34);
				match tick(&mut self.seg_t, &mut self.ticks, t) {
					Tick::Bad => {
						self.off = true;
						eprintln!("rac3-p4: fast travel: block {b:#x} does not tick as a segment clock (t {t}); not writing");
					}
					Tick::Ok | Tick::Wait if self.ticks >= 2 => {
						if cut_segments(m, b) {
							self.seg_t = None;
						}
					}
					_ => {}
				}
			}
		}
	}
}

use std::sync::atomic::AtomicI32;

/// A warp asked by the debug key (+1 next planet, -1 previous), taken by the game thread at the end of a field.
static WARP: AtomicI32 = AtomicI32::new(0);

pub(crate) fn debug_on() -> bool {
	std::env::var_os("RAC3_DEBUG").is_some() || crate::opt_rows_p4::debug_on(&crate::options::get())
}

/// Window thread: a key press. True = taken (Debug mode on and PageUp: warp to the next planet, PageDown the previous; F10 is the split view, split_view.rs).
pub(crate) fn key(k: winit::keyboard::KeyCode, shift: bool) -> bool {
	if crate::debug_keys::key(k) { // [b29 D] F7 god, F8 ammo, F3 bolts, F4 hide HUD ([b73 D] the free camera keys: director.rs BINDS)
		return true;
	}
	if !matches!(k, winit::keyboard::KeyCode::PageUp | winit::keyboard::KeyCode::PageDown) || !debug_on() {
		return false;
	}
	WARP.store(if k == winit::keyboard::KeyCode::PageDown { -1 } else { 1 }, Ordering::Relaxed);
	true
}

/// The level the next warp leaves from, and the request in force.
const CUR_LEVEL: u32 = 0x1d_545c;

impl P4 {
	/// Debug warp: a pending key (or env `RAC3_DEBUGWARP=FIELD:DIR,...` for runs) asks the running level for the next / previous
	/// planet of planets.rs, the way the ship does (travel.rs find rule). Not while a trip is already in force.
	fn warp(&mut self, m: &mut ee_oracle::Machine, field: u64) {
		let mut dir = WARP.swap(0, Ordering::Relaxed);
		if dir == 0 {
			if let Ok(s) = std::env::var("RAC3_DEBUGWARP") {
				dir = s.split(',').filter_map(|p| p.split_once(':')).find(|(f, _)| f.trim().parse() == Ok(field)).and_then(|(_, d)| d.trim().parse().ok()).unwrap_or(0);
			}
		}
		// [b73 D] The planet list (Shift+F1, engine devcam): a row of planets.rs.
		let pick = rac_engine::devcam::take_warp().and_then(|row| crate::planets::PLANETS.get(row)).map(|p| p.level);
		if (dir == 0 && pick.is_none()) || !debug_on() || crate::addrs::exit_flag(&m.cpu.mem.ram) != Some(0) { // [b159 P11c-1]
			if pick.is_some() {
				rac_engine::devcam::note("WARP DROPPED: A TRIP IS UNDER WAY");
			}
			return;
		}
		let cur = rdr(&m.cpu.mem.ram, CUR_LEVEL);
		// [b26 R] Not while a menu is up, and not from a level word that is no level (the step would start from Florana).
		if crate::menu_keys::paused() || !(1..=39).contains(&cur) {
			eprintln!("rac3-p4: debug warp at field {field}: refused (menu up or level {cur} unknown)");
			rac_engine::devcam::note("WARP DROPPED: ONLY IN GAMEPLAY");
			return;
		}
		let to = pick.unwrap_or_else(|| crate::planets::step(cur, dir.signum()));
		match crate::travel::find(&m.cpu.mem.ram) {
			Some(target) => {
				m.cpu.mem.wr32(target, to);
				let flag = crate::addrs::exit_flag_at(&m.cpu.mem.ram); // [b159 P11c-1]
				m.cpu.mem.wr32(flag, 1);
				eprintln!("rac3-p4: debug warp at field {field}: level {cur} -> {to} ({})", crate::planets::name(to).unwrap_or("?"));
				crate::debug_keys::note(&format!("WARP -> {}", crate::planets::name(to).unwrap_or("?")));
				rac_engine::devcam::note(&format!("WARP {cur:02} -> {to:02} {}", crate::planets::name(to).unwrap_or("?").to_uppercase()));
			}
			None => eprintln!("rac3-p4: debug warp at field {field}: no travel request code in level {cur}"),
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn finds_the_segment_block_by_the_signature() {
		let mut ram = vec![0u8; 0x50_0000];
		for (i, w) in [0x27bd_ffe0u32, 0x3c02_001e, 0xffb0_0000, 0x2404_0001, 0xffb1_0008, 0x2450_6d80, 0xffbf_0010, 0x0000_882d].iter().enumerate() {
			ram[0x4d_8220 + 4 * i..][..4].copy_from_slice(&w.to_le_bytes());
		}
		assert_eq!(seg_block(&ram), Some(0x1e_6d80));
		assert_eq!(seg_block(&vec![0u8; 0x50_0000]), None);
		// Another level's block (0x1e5640 seen in the Florana image) comes from its own addiu.
		ram[0x4d_8220 + 20..][..4].copy_from_slice(&0x2450_5640u32.to_le_bytes());
		assert_eq!(seg_block(&ram), Some(0x1e_5640));
	}

	#[test]
	fn a_second_match_or_a_missing_tail_is_refused() {
		let words = [0x27bd_ffe0u32, 0x3c02_001e, 0xffb0_0000, 0x2404_0001, 0xffb1_0008, 0x2450_6d80, 0xffbf_0010, 0x0000_882d];
		let put = |ram: &mut Vec<u8>, at: usize, w: &[u32]| {
			for (i, x) in w.iter().enumerate() {
				ram[at + 4 * i..][..4].copy_from_slice(&x.to_le_bytes());
			}
		};
		let mut ram = vec![0u8; 0x50_0000];
		put(&mut ram, 0x4d_8220, &words);
		put(&mut ram, 0x4e_0000, &words);
		assert_eq!(seg_block(&ram), None, "two matches");
		let mut ram = vec![0u8; 0x50_0000];
		put(&mut ram, 0x4d_8220, &words[..6]);
		assert_eq!(seg_block(&ram), None, "tail words missing");
	}

	#[test]
	fn the_clock_must_tick_before_anything_is_written() {
		let (mut last, mut n) = (None, 0u8);
		assert_eq!(tick(&mut last, &mut n, 10), Tick::Wait);
		assert_eq!(tick(&mut last, &mut n, 11), Tick::Ok);
		assert_eq!(tick(&mut last, &mut n, 12), Tick::Ok);
		assert_eq!(n, 2);
		assert_eq!(tick(&mut last, &mut n, 900), Tick::Bad);
		let (mut last, mut n) = (Some(50), 0u8);
		assert_eq!(tick(&mut last, &mut n, 50), Tick::Wait);
		assert_eq!(n, 0);
	}

	#[test]
	fn rdr_reads_little_endian_and_stops_at_the_end() {
		assert_eq!(rdr(&[1, 2, 3, 4, 5], 0), 0x0403_0201);
		assert_eq!(rdr(&[1, 2, 3, 4, 5], 2), 0);
	}
}
