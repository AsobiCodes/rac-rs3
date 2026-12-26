//! [b14 L2] The game's dynamic point lights (shots, explosions, effects), read per field for the native picture's terrain relight
//! (item 12: the Rift Inducer's pink ground tint).
//! The level table 16 x 0x40 lies right below the slots, as in R&C1 (its slot
//! 13, the camera-yaw light (1.0, 0.8, 0.0, -0.3), at table - 0xc0 on levels 1, 7, 16, 28).
//! The slots move with each level's data (level 1 0x1f1b40, 7 0x1efd40, 16 0x1f1180, 28 0x1ef3c0 [C]): they are found by the
//! allocator's slot loop in the level's code, as tie_hide.rs finds the tie globals.
//! Seen [C: runs l_d098 / l_d108, state l1_2640_w2, the Rift Inducer fired from field 100]: field 98 all slots free; field 108
//! slot 0 = rgb (0.45, 0.2, 1.0), intensity 0, pos (365.06, 110.75, 79.89), radius 5, state 2.

use rac_engine::dynlight::{LIGHT_SLOTS, PointLight, SlotLight};

/// The slots as the engine takes them (None = free).
pub type Table = [Option<PointLight>; LIGHT_SLOTS];

/// The allocators' scan of the slot records
/// the same words in both allocators of every level seen [C: levels 1, 7, 16, 28].
const LOOP: [u32; 6] = [0x2a22_0008, 0x1040_0004, 0x2463_0030, 0x8c62_0000, 0x5440_fffb, 0x2631_0001];
const BACK: usize = 12;
const AHEAD: usize = 40;
/// The slot records follow the slots [C: 0x1f1b40 + 0x100 = 0x1f1c40 on level 1, the same on 7, 16, 28].
const RECORDS: usize = LIGHT_SLOTS * SLOT;
const SLOT: usize = 0x20;
const REC: usize = 0x30;
/// Where a level's code lies (as tie_hide.rs: past the boot program's permanent part).
const CODE: std::ops::Range<usize> = 0x1d_0000..0x60_0000;
/// Fields between two code scans while a level shows no allocator.
const RESCAN: u32 = 50;
/// A radius past this is no light (a slot read while the level's data is not in yet).
const MAX_RADIUS: f32 = 10_000.0;

fn rd32(ram: &[u8], a: usize) -> Option<u32> {
	ram.get(a..a + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()))
}

fn rdf(ram: &[u8], a: usize) -> Option<f32> {
	rd32(ram, a).map(f32::from_bits)
}

/// `lui r, hi` at one of the words `from` (in order) and the first `addiu r, r, lo` after it within 8 words: hi << 16 + lo. A `lui`
/// of the right register with no `addiu` after it is another use of the register: the next `lui` is tried [b15 P, review m6].
fn hi_lo(ram: &[u8], from: impl Iterator<Item = usize>, lui: u32, addiu: u32) -> Option<usize> {
	for p in from {
		let w = rd32(ram, p)?;
		if w >> 16 != lui {
			continue;
		}
		let Some(lo) = (1..=8).find_map(|k| rd32(ram, p + 4 * k).filter(|v| v >> 16 == addiu)) else { continue };
		return Some(((w & 0xffff) << 16).wrapping_add(lo as u16 as i16 as i32 as u32) as usize & 0x01ff_ffff);
	}
	None
}

/// The slots of the allocator whose record loop stands at `a`, None unless both loads are there and agree (records = slots + 0x100).
fn slots_at(ram: &[u8], a: usize) -> Option<usize> {
	for (k, want) in LOOP.iter().enumerate() {
		if rd32(ram, a + 4 * k)? != *want {
			return None;
		}
	}
	let rec = hi_lo(ram, (1..=BACK).rev().filter_map(|k| a.checked_sub(4 * k)), 0x3c02, 0x2442)?;
	let slots = hi_lo(ram, (LOOP.len()..AHEAD).map(|k| a + 4 * k), 0x3c03, 0x2463)?;
	(rec == slots + RECORDS && ram.len() >= rec + LIGHT_SLOTS * REC).then_some(slots)
}

/// The first allocator in the level's code: (its loop address, the slots).
fn scan(ram: &[u8]) -> Option<(usize, usize)> {
	let end = CODE.end.min(ram.len().saturating_sub(4 * AHEAD));
	(CODE.start..end).step_by(4).find_map(|a| (rd32(ram, a)? == LOOP[0]).then(|| slots_at(ram, a).map(|s| (a, s)))?)
}

/// The slots at `slots`: a slot is a light while its record's state word is not 0 (the allocators' own test) and its values are
/// finite with a radius in (0, MAX_RADIUS].
pub fn read(ram: &[u8], slots: usize) -> Table {
	std::array::from_fn(|k| {
		let (a, r) = (slots + SLOT * k, slots + RECORDS + REC * k);
		if rd32(ram, r + 0x10)? == 0 {
			return None;
		}
		let f = |o: usize| rdf(ram, a + o);
		let l = PointLight { rgb: [f(0)?, f(4)?, f(8)?], intensity: f(0xc)?, pos: [f(0x10)?, f(0x14)?, f(0x18)?], radius: f(0x1c)? };
		let ok = l.rgb.iter().chain(&l.pos).chain([&l.intensity]).all(|x| x.is_finite()) && l.radius > 0.0 && l.radius <= MAX_RADIUS;
		ok.then_some(l)
	})
}

/// The engine's slot table for `now`: a slot that stays a light keeps its serial, a new one takes a fresh serial (as R&C1's
/// frame_upload.rs `upload_lights`), so `dynlight::Tracker` sees moves, new lights and freed ones.
pub fn serials(prev: &[Option<SlotLight>; LIGHT_SLOTS], now: &Table) -> [Option<SlotLight>; LIGHT_SLOTS] {
	let next = prev.iter().flatten().map(|t| t.serial).max().unwrap_or(0) + 1;
	std::array::from_fn(|k| now[k].map(|light| SlotLight { light, serial: prev[k].map_or(next + k as u32, |t| t.serial) }))
}

/// Game-thread side: the running level's slots, found once per level and checked every field.
#[derive(Default)]
pub struct Reader {
	/// (level, allocator loop address, slots).
	found: Option<(i32, usize, usize)>,
	/// (level, fields until the next scan, scans without a find) while the level showed no allocator.
	miss: Option<(i32, u32, u32)>,
	/// The level a missing allocator was logged for (once per level, always: a level without slots gets no light silently otherwise).
	logged: i32,
}

impl Reader {
	fn slots(&mut self, ram: &[u8], level: i32) -> Option<usize> {
		if let Some((l, a, s)) = self.found {
			if l == level && slots_at(ram, a) == Some(s) {
				return Some(s);
			}
			self.found = None;
		}
		if let Some((l, n, _)) = &mut self.miss {
			if *l == level && *n > 0 {
				*n -= 1;
				return None;
			}
		}
		match scan(ram) {
			Some((a, s)) => {
				if std::env::var_os("RAC3_LOG").is_some() {
					eprintln!("rac3: native: light slots at {s:#x} (allocator loop {a:#x}, level {level})");
				}
				self.found = Some((level, a, s));
				self.miss = None;
				Some(s)
			}
			None => {
				let scans = self.miss.filter(|m| m.0 == level).map_or(0, |m| m.2) + 1;
				// A level's code can still be loading at the first scan: the miss counts from the second.
				if scans >= 2 && self.logged != level {
					self.logged = level;
					eprintln!("rac3: native: level {level}: no dynamic light allocator in the level's code ({scans} scans): no shot / explosion light on the terrain");
				}
				self.miss = Some((level, RESCAN, scans));
				None
			}
		}
	}

	/// This field's lights (all free while the level's code shows no allocator). [b76 GX] Also keeps the level table's code-set slots
	/// 12..15 for the native picture (`reserved_now`).
	pub fn read(&mut self, ram: &[u8], level: i32) -> Table {
		let slots = self.slots(ram, level);
		if let Ok(mut r) = RESERVED.lock() {
			*r = slots.and_then(|s| reserved(ram, s)).map(|rows| (level, rows));
		}
		slots.map_or([None; LIGHT_SLOTS], |s| read(ram, s))
	}
}

/// [b76 GX, G11] The level-light table (16 x 0x40, R&C1's layout) lies right below the slots [C: level 2 quick_0276 RAM: table
/// 0x1eed80 = slots 0x1ef180 - 0x400, slots 0..3 = the level's 4 lights, slot 13 (1.0, 0.8, 0.0, wrap -0.3) towards (0.337, 0.798,
/// -0.5), slot 14 (0.9, 0.9, 0.6, -0.25)]. The level file holds only the level's own lights, so the native `light_rows` had slots
/// 12..15 at zero: the bolts (classes 0x11 / 0x13, light word 0xd) took their ambient (16, 16, 24) alone and drew dark navy where
/// the PS2 lights them gold (vertex colour (132, 108, 24) x a grey texel, RAC_GSPIX 400,290 run b76GXpx_0276).
const LEVEL_TABLE: usize = 0x400;

/// The rows `Gpu::reserved_lights` takes.
pub type Rows = [[[f32; 4]; 4]; 4];

/// (level, rows) of the last field read; None while no allocator is found (the native picture then keeps the level file's rows).
static RESERVED: std::sync::Mutex<Option<(i32, Rows)>> = std::sync::Mutex::new(None);

/// Slots 12..15 of the level table below `slots` (engine `dynlight::reserved_rows`).
pub fn reserved(ram: &[u8], slots: usize) -> Option<Rows> {
	let t = slots.checked_sub(LEVEL_TABLE)?;
	rac_engine::dynlight::reserved_rows(|o| rdf(ram, t + o as usize))
}

/// The code-set level-light rows of `level` as the game thread last read them (render thread: per redraw into `reserved_lights`).
/// `RAC3_RESERVED=0` = none (the old picture: slots 12..15 dark).
pub fn reserved_now(level: i32) -> Option<Rows> {
	static OFF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	if *OFF.get_or_init(|| std::env::var("RAC3_RESERVED").is_ok_and(|v| v == "0")) {
		return None;
	}
	RESERVED.lock().ok()?.filter(|r| r.0 == level).map(|r| r.1)
}

#[cfg(test)]
mod tests {
	use super::*;

	const SLOTS: usize = 0x1f_1b40;
	const AT: usize = 0x42_4ce0;

	fn put(ram: &mut [u8], a: usize, w: u32) {
		ram[a..a + 4].copy_from_slice(&w.to_le_bytes());
	}

	/// Level 1's float allocator around its loop [C: 0x424cb4..0x424d10] and slot 0 as in field 108 of run l_d108.
	fn level1() -> Vec<u8> {
		let mut ram = vec![0u8; 0x60_0000];
		put(&mut ram, AT - 0x2c, 0x3c02_001f); // 0x424cb4 lui v0, 0x1f
		put(&mut ram, AT - 0x1c, 0x2442_1c40); // 0x424cc4 addiu v0, v0, 0x1c40
		for (k, w) in LOOP.iter().enumerate() {
			put(&mut ram, AT + 4 * k, *w);
		}
		put(&mut ram, AT + 0x24, 0x3c03_001f); // 0x424d04 lui v1, 0x1f
		put(&mut ram, AT + 0x30, 0x2463_1b40); // 0x424d10 addiu v1, v1, 0x1b40
		for (o, v) in [(0x0, 0.45f32), (0x4, 0.2), (0x8, 1.0), (0xc, 0.0), (0x10, 365.057), (0x14, 110.753), (0x18, 79.894), (0x1c, 5.0)] {
			put(&mut ram, SLOTS + o, v.to_bits());
		}
		put(&mut ram, SLOTS + RECORDS + 0x10, 2);
		ram
	}

	#[test]
	fn the_allocator_names_the_slots() {
		let ram = level1();
		assert_eq!(slots_at(&ram, AT), Some(SLOTS));
		assert_eq!(scan(&ram), Some((AT, SLOTS)));
		// Records that do not follow the slots: not this table.
		let mut bad = ram.clone();
		put(&mut bad, AT - 0x1c, 0x2442_1c50);
		assert_eq!(scan(&bad), None);
	}

	#[test]
	fn a_slot_is_a_light_while_its_record_is_taken() {
		let mut ram = level1();
		let t = read(&ram, SLOTS);
		let l = t[0].unwrap();
		assert_eq!(l.rgb, [0.45, 0.2, 1.0]);
		assert_eq!((l.intensity, l.radius), (0.0, 5.0));
		assert_eq!(l.pos, [365.057, 110.753, 79.894]);
		assert!(t[1..].iter().all(|s| s.is_none()));
		// Freed (state 0): no light even though the slot keeps its values.
		put(&mut ram, SLOTS + RECORDS + 0x10, 0);
		assert!(read(&ram, SLOTS)[0].is_none());
		// Taken but garbage (NaN, radius 0): no light.
		put(&mut ram, SLOTS + RECORDS + 0x10, 1);
		put(&mut ram, SLOTS + 0x14, f32::NAN.to_bits());
		assert!(read(&ram, SLOTS)[0].is_none());
	}

	#[test]
	fn a_kept_light_keeps_its_serial() {
		let l = |x: f32| Some(PointLight { pos: [x, 1.0, 0.0], radius: 5.0, rgb: [1.0; 3], intensity: 0.0 });
		let mut now: Table = [None; LIGHT_SLOTS];
		now[0] = l(1.0);
		let a = serials(&[None; LIGHT_SLOTS], &now);
		now[0] = l(2.0);
		now[3] = l(9.0);
		let b = serials(&a, &now);
		assert_eq!(b[0].unwrap().serial, a[0].unwrap().serial);
		assert_eq!(b[0].unwrap().light.pos[0], 2.0);
		assert!(b[3].unwrap().serial > a[0].unwrap().serial);
		// Freed: the field between shows the slot empty (the engine's Tracker unassigns it there), then it is a light again.
		let c = serials(&b, &[None; LIGHT_SLOTS]);
		assert!(c.iter().all(|s| s.is_none()));
		let d = serials(&c, &now);
		assert!(d[0].is_some() && d[3].is_some());
	}

	#[test]
	fn the_reader_rescans_only_after_a_pause() {
		let ram = vec![0u8; 0x60_0000];
		let mut r = Reader::default();
		assert!(r.read(&ram, 1).iter().all(|s| s.is_none()));
		assert_eq!(r.miss, Some((1, RESCAN, 1)));
		let ram = level1();
		// Still inside the pause: no scan yet.
		assert!(r.read(&ram, 1)[0].is_none());
		// Another level scans at once.
		assert!(r.read(&ram, 2)[0].is_some());
		assert_eq!(r.found, Some((2, AT, SLOTS)));
	}

	/// [b15 P, review m6] A `lui` with no `addiu` behind it (another use of the register) no longer ends the search: the next
	/// `lui` is tried, nearest the loop first.
	#[test]
	fn a_lui_without_its_addiu_is_skipped() {
		let mut ram = level1();
		// An unrelated `lui v0, 0x7` right before the real pair (the first candidate of a nearest-first search).
		put(&mut ram, AT - 0x4, 0x3c02_0007);
		// Nearest first: the lui at AT - 4 has no addiu v0 within 8 words (the next words are LOOP's), so the search goes on to
		// 0x424cb4 / 0x424cc4.
		assert_eq!(slots_at(&ram, AT), Some(SLOTS));
		let from = [AT - 4, AT - 0x2c].into_iter();
		assert_eq!(hi_lo(&ram, from, 0x3c02, 0x2442), Some(0x1f_1c40));
	}

	/// A level with no allocator is logged as missing from the second scan on, once; the first scan may be the code still loading.
	#[test]
	fn a_missing_allocator_counts_its_scans() {
		let ram = vec![0u8; 0x60_0000];
		let mut r = Reader::default();
		r.read(&ram, 7);
		assert_eq!((r.miss, r.logged), (Some((7, RESCAN, 1)), 0));
		r.miss = Some((7, 0, 1));
		r.read(&ram, 7);
		assert_eq!((r.miss, r.logged), (Some((7, RESCAN, 2)), 7));
	}
}
