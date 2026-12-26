//! SCES-52456, level 23. The giant fight film borrows the tails of the
//! two frame buffers (49b518). Its command stream can then overwrite the
//! skin tasks ahead of the VU0 dispatcher at 424748. Both processors wait
//! for each other forever. Keep all three consumers inside the shortened
//! allocation, and let the existing swap at 4a7180 derive the pointers.
use ee_oracle::cpu::Cpu;
use rac_formats::bytes::u32_at;
use std::sync::atomic::{AtomicBool, Ordering};

const TAIL: usize = 0x1d66a4;
const SHADOW: usize = 0x1d66a8;
const NORMAL: (u32, u32) = (0x1e000, 0xf000);
// The swap also moves the command limiter. Smaller reservations let the
// scene emit more commands and overwrite live shadows (q80, field 7).
// The final cursor can cross the skin start after dispatch. The measured
// 0xe61f0 end must remain short of the shadow list, still consumed later.
const FILM: (u32, u32) = (0xc000, 0x4000);
const BUFFERS: [u32; 2] = [0x506000, 0x686000];
const CAPACITY: u32 = 0xf0000;
const EPILOGUE: u32 = 0x4247c0;

/// The save was made inside the damaged batch: the display lists built around it are torn, too.
static TORN: AtomicBool = AtomicBool::new(false);
const TORN_FIELDS: u64 = 30;

/// Do not send this field's lists to the GS. The torn ones write over the palettes at blocks 0x2c00..0x3370, which the game uploads
/// once per level: a black comm screen and a black Clank for the rest of the film.
pub fn torn(field: u64) -> bool {
	field < TORN_FIELDS && TORN.load(Ordering::Relaxed)
}

fn word(b: &[u8], at: usize) -> u32 {
	u32_at(b, at).unwrap_or_default()
}

fn layout(r: &[u8]) -> bool {
	word(r, 0x4a71b8) == 0x8c8466a4 && word(r, 0x4a71c4) == 0x8ce766a8
		&& word(r, 0x1e01a0) == BUFFERS[0] && word(r, 0x1e01a4) == BUFFERS[1]
}

fn shortened(r: &[u8]) -> bool {
	word(r, 0x1d545c) == 23 && word(r, 0x1e01b0) == CAPACITY && word(r, 0x1a30b0) == 358
		&& word(r, 0x1d4b48) == 5 && word(r, 0x1d6674) == 0 && layout(r)
}

fn set(r: &mut [u8], sizes: (u32, u32)) {
	r[TAIL..TAIL + 4].copy_from_slice(&sizes.0.to_le_bytes());
	r[SHADOW..SHADOW + 4].copy_from_slice(&sizes.1.to_le_bytes());
}

/// Quicksaves can be taken between the swaps. Recognise our exact pair in
/// memory rather than relying on a host flag that would be lost on restore.
pub fn field(r: &mut [u8]) -> bool {
	match (word(r, TAIL), word(r, SHADOW)) {
		NORMAL if shortened(r) => {
			set(r, FILM);
			eprintln!("rac3: giant film frame buffers reserved");
		}
		FILM if !shortened(r) && layout(r) => {
			set(r, NORMAL);
			eprintln!("rac3: normal frame buffer reservations restored");
		}
		_ => {}
	}
	// The short command buffers are unsafe for the second GPU capture.
	// The software GS still processes every upload, HUD and subtitle.
	(word(r, TAIL), word(r, SHADOW)) == FILM && shortened(r)
}

fn old_wait(r: &[u8], spr: &[u8], pc: u32, vu: u32, y: u32) -> bool {
	if !(0x3dd1e8..=0x3dd214).contains(&pc) || pc & 3 != 0 || vu != 0x02f00001 || y >> 31 == 0 {
		return false;
	}
	if !shortened(r) || (word(r, TAIL), word(r, SHADOW)) != NORMAL {
		return false;
	}
	let Some(&base) = BUFFERS.get(word(r, 0x1e01b4) as usize) else { return false };
	let skin = base + CAPACITY - NORMAL.0;
	word(r, 0x3dd210) == 0x1000fff5 && word(r, 0x4247a8) == 0x0c0f70b4
		&& word(r, EPILOGUE as usize) == 0x3c011000
		&& word(spr, 0x1ff0) == 0x4247b0 && word(r, 0x200000) == 0x1dc8b0
		&& word(r, 0x200018) == 0x41dfc8 && (0x1ff0000..0x2000000).contains(&word(r, 0x200008))
		&& word(r, 0x1dec70) == skin && word(r, 0x1e01a8) > skin + 0x230
		&& word(r, skin as usize + 0x230) == 0x30000018
}

/// Only saves made *inside* the damaged batch need this. Drop that batch,
/// drain the DMA and restore the dispatcher's saved registers via its normal
/// epilogue. No field, dialogue, game event or cutscene is skipped.
pub fn resume(c: &mut Cpu) {
	if old_wait(&c.mem.ram, &c.mem.spr, c.pc, c.vi[29], c.vf[9][1]) {
		c.vi[29] = 0;
		c.pc = EPILOGUE;
		c.npc = EPILOGUE + 4;
		TORN.store(true, Ordering::Relaxed);
		eprintln!("rac3: resumed giant film from damaged skin batch");
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn put(r: &mut [u8], p: usize, v: u32) {
		r[p..p + 4].copy_from_slice(&v.to_le_bytes());
	}
	fn scene() -> Vec<u8> {
		let mut r = vec![0; 0x800000];
		for (p, v) in [
			(0x1d545c, 23), (0x1a30b0, 358), (0x1d4b48, 5), (0x1e01b0, CAPACITY),
			(0x1e01a0, BUFFERS[0]), (0x1e01a4, BUFFERS[1]), (0x4a71b8, 0x8c8466a4), (0x4a71c4, 0x8ce766a8),
		] { put(&mut r, p, v); }
		set(&mut r, NORMAL);
		r
	}

	#[test]
	fn film_tasks_and_late_shadow_list_fit_both_sides() {
		for base in BUFFERS {
			let skin = base + CAPACITY - FILM.0;
			let sh = base + CAPACITY - FILM.1;
			assert!(base + 0xe61f0 + 0x2000 < sh && skin + 0x3ac0 < sh);
			assert!(sh + 0xea0 + 0x1000 < base + CAPACITY);
		}
	}

	#[test]
	fn only_known_film_reserves_and_restores_across_save() {
		let mut r = scene();
		for (p, v) in [(0x1d545c, 12), (0x1a30b0, 716), (0x1e01b0, 0x180000), (0x4a71c4, 0), (0x1d6674, 1)] {
			let old = word(&r, p);
			put(&mut r, p, v);
			field(&mut r);
			assert_eq!(word(&r, TAIL), NORMAL.0);
			put(&mut r, p, old);
		}
		assert!(field(&mut r));
		assert!(field(&mut r));
		assert_eq!((word(&r, TAIL), word(&r, SHADOW)), FILM);
		put(&mut r, 0x1e01b0, 0x180000);
		assert!(!field(&mut r));
		assert_eq!((word(&r, TAIL), word(&r, SHADOW)), NORMAL);
	}

	#[test]
	fn damaged_dispatch_only() {
		let mut r = scene();
		let mut spr = vec![0; 0x4000];
		put(&mut spr, 0x1ff0, 0x4247b0);
		for (addr, v) in [
			(0x3dd210, 0x1000fff5), (0x4247a8, 0x0c0f70b4), (0x4247c0, 0x3c011000),
			(0x200000, 0x1dc8b0), (0x200018, 0x41dfc8), (0x200008, 0x1fff710),
			(0x1dec70, 0x5d8000), (0x1e01a8, 0x5d8c30), (0x5d8230, 0x30000018),
		] { put(&mut r, addr, v); }
		let stalled = |r: &[u8]| old_wait(r, &spr, 0x3dd210, 0x02f00001, 0xbf174d97);
		assert!(stalled(&r));
		assert!(!old_wait(&r, &spr, 0x3dd210, 0, 0xbf174d97));
		for addr in [0x1e01a8, 0x5d8230, 0x200018, 0x1a30b0, 0x4247a8] {
			let v = word(&r, addr);
			put(&mut r, addr, 0);
			assert!(!stalled(&r));
			put(&mut r, addr, v);
		}
	}
}
