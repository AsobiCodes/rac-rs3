//! [PC] [b19 S] Sand-crater collision of R&C3 (parity P3; R&C2 rac2/crater_coll.rs, the glue of `rac_formats::coll_drive`): the one
//! part of Snow & sand that changes game RAM on purpose. Once per game field, before the field (game.rs): the craters the sources
//! made (`ground_src::take_new`, always drained), the switch (`ground_tune` "cratercoll" under Snow & sand), the level key (the level
//! word), the res address (the word holding the collision tree) and the hero; the driver rewrites the tree in RAM (cells rebuilt on a
//! worker, installed at `coll_ram::REGION`) and the picture shows the collided craters (`set_live` / `clear_live`).
//!
//! - the retail segment test has R&C2's 8 anchor words (`lui $t7 / addiu $t7` = res at words 3 / 4) and one loose-word hash of its
//!   own over the same 1031 words, `SEG_HASH`, the same on levels 1 (entry 0x3fa5f8, res 0x1eaa00) and 18 (0x40db30, res 0x1eaa80);
//! - the res word holds a collision tree in R&C2's format (`coll_ram::tree_reads`; the level files parse with the shared
//!   `formats::collision` reader too);
//! - the driver's table + region 0xc0000..0x100000 is zero in all 24 R&C3 states (14 levels): free below the boot program.
//! [I] R&C3 reads a cell's face count with `lbu` as R&C1 / R&C2 (the same segment test words); a level whose tree does not read stays
//! untouched (`res_of` None: the craters wait, nothing is written).
//! Off (`RAC_CRATERCOLL=0`, the Game row, Snow & sand Off): no RAM written; a table a quick save carried is restored by the driver.

use rac_engine::ground_crater::{self, Crater};
use rac_engine::{ground_src, ground_tune, snow_option};
use rac_formats::coll_drive::{Driver, Facts, Picture, Show};
use rac_formats::coll_ram::{self as cr, Dent};
use std::sync::Mutex;

/// The segment test's first 8 loose words (rac2/modcam_probe.rs `SEG.anchor`; R&C3 the same [C]).
const ANCHOR: [u32; 8] = [0x7220_0000, 0xd8bd_0000, 0x4a20_0000, 0x3c0f_0000, 0x25ef_0000, 0x4a20_0000, 0x3c01_0000, 0];
/// Loose words hashed and their FNV-1a 64 on R&C3 [C: levels 1 and 18].
const SEG_WORDS: usize = 1031;
pub const SEG_HASH: u64 = 0xf2d5_e6de_64e5_b277;
/// Where the level code may hold it (R&C3 levels 1 / 18: 0x3fa5f8 / 0x40db30).
const SCAN: (u32, u32) = (0x20_0000, 0x60_0000);
/// Fields between two scans while nothing is found (a level load, the front end).
const RESCAN: u32 = 50;
/// The running level's number (rac3/addrs.rs `CUR_LEVEL`).
const LEVEL: u32 = crate::addrs::CUR_LEVEL;

fn rd32(ram: &[u8], a: u32) -> Option<u32> {
	rac_formats::bytes::u32_at(ram, (a & 0x01ff_ffff) as usize).ok()
}

/// rac2/modcam_probe.rs `loose`: the relocation-blind form of a code word.
pub fn loose(w: u32) -> u32 {
	match w >> 26 {
		2 | 3 => w & 0xfc00_0000,
		1 | 4 | 5 | 6 | 7 | 0x14 | 0x15 | 0x16 | 0x17 => w,
		op if op >= 8 => w & 0xffff_0000,
		_ => w,
	}
}

fn anchored(ram: &[u8], a: u32) -> bool {
	ANCHOR.iter().enumerate().all(|(k, &w)| rd32(ram, a + 4 * k as u32).is_some_and(|v| loose(v) == w))
}

/// The segment test's entry and its res address (`lui` / `addiu` at words 3 / 4), the whole loose hash checked.
pub fn find_seg(ram: &[u8]) -> Option<(u32, u32)> {
	(SCAN.0..SCAN.1).step_by(4).find(|&a| anchored(ram, a) && seg_hash(ram, a) == Some(SEG_HASH)).and_then(|a| Some((a, res_at(ram, a)?)))
}

fn seg_hash(ram: &[u8], a: u32) -> Option<u64> {
	let mut h = 0xcbf2_9ce4_8422_2325u64;
	for k in 0..SEG_WORDS as u32 {
		h = (h ^ loose(rd32(ram, a + 4 * k)?) as u64).wrapping_mul(0x100_0000_01b3);
	}
	Some(h)
}

fn res_at(ram: &[u8], a: u32) -> Option<u32> {
	let hi = rd32(ram, a + 12)? & 0xffff;
	let lo = rd32(ram, a + 16)? as u16 as i16 as i32;
	Some(((hi << 16) as i32).wrapping_add(lo) as u32)
}

#[derive(Default)]
struct St {
	drv: Driver,
	pic: Picture,
	/// (level key, entry, res) of the last find; `wait` = fields to the next scan.
	seg: Option<(u32, u32, u32)>,
	wait: u32,
	/// [b20 F1, review 19 B m1] Craters handed to the driver wait for a res (the level key they were made on); cleared once a table
	/// exists, on a level change or while the collision is off.
	waiting: Option<u32>,
}

/// [b20 F1, review 19 B m1] Whether this field needs the res address (and so may scan for the segment test): only while craters
/// arrive or wait, or a table exists (it keeps its res). Otherwise nothing scans (front end, movies, levels without a crater).
fn wants_res(active: bool, new: usize, waiting: bool, table: bool) -> bool {
	active && (new > 0 || waiting || table)
}

static ST: Mutex<Option<St>> = Mutex::new(None);

/// The ground offset of `ds` at (x, y): the engine's crater profile (the worker calls it per cell vertex; as rac2's).
pub fn profile(ds: &[Dent], x: f32, y: f32) -> f32 {
	let mut c = [Crater { at: [0.0; 3], r: 0.0, d: 0.0 }; cr::MAX];
	for (o, d) in c.iter_mut().zip(ds) {
		*o = Crater { at: d.at, r: d.r, d: d.d };
	}
	ground_crater::dz(&c[..ds.len().min(cr::MAX)], x, y)
}

/// The res address while its word holds a tree (or our region): None = not yet. The entry is re-checked by its anchor words
/// every field (cheap); a miss scans again at most every `RESCAN` fields.
fn res_of(st: &mut St, ram: &[u8], key: u32) -> Option<u32> {
	let ok = st.seg.is_some_and(|(k, e, _)| k == key && anchored(ram, e));
	if !ok {
		st.seg = None;
		if st.wait > 0 {
			st.wait -= 1;
			return None;
		}
		st.wait = RESCAN;
		st.seg = find_seg(ram).map(|(e, r)| (key, e, r));
		if let Some((_, e, r)) = st.seg {
			eprintln!("rac3 crater coll: level {key}: segment test {e:#x}, res {r:#x}");
		}
	}
	let res = st.seg?.2;
	let tree = rd32(ram, res)?;
	// Review 19 B n3: a res word cleared during a death reload (0) is no tree.
	(tree == cr::REGION || (tree >= cr::END && cr::tree_reads(ram, tree))).then_some(res)
}

/// One game field (game.rs, right before `m.frame()`).
pub fn field(ram: &mut [u8], field: u64) {
	let new: Vec<Dent> = ground_src::take_new().into_iter().map(|c| Dent { at: c.at, r: c.r, d: c.d }).collect();
	let tune = ground_tune::get();
	let active = tune.crater_coll_active(snow_option::level());
	let Ok(mut g) = ST.lock() else { return };
	let st = g.get_or_insert_with(St::default);
	// Off: the driver still runs (it restores a table a quick save carried).
	let key = rd32(ram, LEVEL).unwrap_or(u32::MAX);
	let table = cr::Table::read(ram).is_some();
	if !active || table || st.waiting.is_some_and(|k| k != key) {
		st.waiting = None;
	}
	if active && !new.is_empty() {
		st.waiting = Some(key);
	}
	let res = if wants_res(active, new.len(), st.waiting.is_some(), table) { res_of(st, ram, key) } else { None };
	let fields_per_s = 1.0 / rac_engine::field::field_dt().max(1e-3);
	let k = Facts { active, key, res, hero: crate::ground::hero(), fields_per_s, settle_s: tune.crater_settle_s as f32 };
	let mut out = st.drv.field(ram, &k, new, profile);
	match st.pic.show(key, &mut out) {
		Show::Same => {}
		Show::Clear => ground_src::clear_live(),
		Show::Set(l) => ground_src::set_live(&l.iter().map(|d| Crater { at: d.at, r: d.r, d: d.d }).collect::<Vec<_>>()),
	}
	for l in &out.lines {
		eprintln!("rac3 crater coll: field {field}: {l}");
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	/// eeMemory of an R&C3 quick save (`RAC3QS01`: named blobs, the size as u64 after each name).
	fn state_ram(p: &str) -> Option<Vec<u8>> {
		let d = std::fs::read(p).ok()?;
		let i = d.windows(12).position(|w| w == b"eeMemory.bin")? + 12;
		let n = u64::from_le_bytes(d.get(i..i + 8)?.try_into().ok()?) as usize;
		d.get(i + 8..i + 8 + n).map(|r| r.to_vec()).filter(|r| r.len() >= 0x200_0000)
	}

	/// Review 19 B m1: no scan without a crater or a table; a waiting crater or a table keeps the res.
	#[test]
	fn crater_coll_scans_only_when_needed() {
		assert!(!wants_res(true, 0, false, false), "nothing waits: no scan");
		assert!(!wants_res(false, 3, true, true), "collision off: no scan");
		assert!(wants_res(true, 1, false, false) && wants_res(true, 0, true, false) && wants_res(true, 0, false, true));
	}

	#[test]
	fn crater_coll_res_is_lui_plus_signed_addiu() {
		let mut ram = vec![0u8; 0x1000];
		ram[0x10c..0x110].copy_from_slice(&0x3c0f_001fu32.to_le_bytes());
		ram[0x110..0x114].copy_from_slice(&0x25ef_aa80u32.to_le_bytes());
		assert_eq!(res_at(&ram, 0x100), Some(0x1e_aa80));
		assert_eq!(loose(0x3c0f_001f), 0x3c0f_0000);
		assert_eq!(loose(0x0c12_3456), 0x0c00_0000);
	}

	/// The engine profile pinned as rac2/crater_coll.rs (collision cells and picture must agree).
	#[test]
	fn crater_coll_rc3_profile_matches_the_engine() {
		let cs = [Crater { at: [0.0; 3], r: 1.2, d: 0.624 }, Crater { at: [3.0, 0.0, 0.0], r: 0.8, d: 0.416 }];
		let ds: Vec<Dent> = cs.iter().map(|c| Dent { at: c.at, r: c.r, d: c.d }).collect();
		for x in [0.0, 0.6, 1.1, 2.3, 3.0, 3.38] {
			assert!((ground_crater::dz(&cs, x, 0.0) - profile(&ds, x, 0.0)).abs() < 1e-6);
		}
		assert_eq!(profile(&[], 0.0, 0.0), 0.0);
	}

	/// The R&C3 desert battle area (state ./states_l18_2600.r3s, Veldin states_l1_2640.r3s): the segment test is found, its
	/// res word holds a tree the shared reader takes, and a 2 m crater built offline at the hero's ground (the first moby record)
	/// lowers the collision floor under him, every rebuilt cell within the game's limits.
	#[test]
	fn crater_coll_rc3_state_builds_a_bowl() {
		use rac_formats::{coll_cells as cc, coll_dent as cd, coll_job as cj};
		for (p, hero_rec) in [("./states_l18_2600.r3s", None), ("./states_l1_2640.r3s", Some(0x1d3_b1c0u32))] {
			let Some(ram) = state_ram(p) else {
				eprintln!("skipped: {p} not found");
				continue;
			};
			let (entry, res) = find_seg(&ram).expect("segment test");
			let tree = rd32(&ram, res).expect("tree");
			eprintln!("{p}: seg {entry:#x} res {res:#x} tree {tree:#x}");
			assert!(cr::tree_reads(&ram, tree), "the res word holds an R&C2-format tree");
			let len = cj::tree_len(&ram[tree as usize..]).expect("tree len");
			// The hero: the given record, else the lowest record of the moby table that reads a position over ground.
			let pos = |r: u32| -> Option<[f32; 3]> {
				let f = |o: u32| rd32(&ram, r + crate::addrs_moby::POS + o).map(f32::from_bits).filter(|v| v.is_finite() && v.abs() < 5000.0);
				Some([f(0)?, f(4)?, f(8)?])
			};
			let hit = hero_rec.into_iter().chain((0x1d0_0000..0x1e0_0000).step_by(0x100)).find_map(|r| {
				let h = pos(r)?;
				let g = cd::probe_down(&ram, 0, tree, h[0], h[1], h[2] + 1.0, h[2] - 3.0)?;
				Some((h, g.0))
			});
			let (h, z0) = hit.expect("a record over collision ground");
			eprintln!("hero {h:?}, ground {z0}");
			let e = cr::Entry { at: [h[0], h[1], z0], r: 2.0, full: 0.4, age: 0, applied: 0.4, kind: 0 };
			let out = cj::build_list(&ram[tree as usize..tree as usize + len], tree, vec![e], 1, profile);
			eprintln!("cells {} dropped {} err {:?} region {}", out.cells, out.dropped, out.err, out.region.len());
			assert!(out.err.is_none() && out.cells > 0 && out.dropped == 0, "{:?}", out.err);
			let mut m = ram.clone();
			cr::install(&mut m, tree, &out.region);
			for (i, w) in cc::read_index(&m[cr::REGION as usize..]).expect("index") {
				let a = cr::REGION as usize + (w >> 8) as usize;
				if a < cr::END as usize {
					let c = cc::Cell::decode(&m[a..]).expect("cell");
					assert!(c.faces.len() <= cc::MAX_FACES && c.qwc() == (w & 0xff) as usize, "{i:?}");
				}
			}
			let z = cd::probe_down(&m, 0, cr::REGION, h[0], h[1], z0 + 1.0, z0 - 3.0).map(|p| p.0);
			eprintln!("bowl floor under the hero: {z:?} (ground {z0})");
			assert!(z.is_some_and(|z| z < z0 - 0.3), "{z:?}");
		}
	}
}
