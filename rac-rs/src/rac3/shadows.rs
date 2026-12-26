//! [R3W16] R&C3's moby shadow records read from RAM as the engine's shadow casters (model: rac2/shadows.rs; the engine builds and
//! draws the volumes, viewer/shadowvol.rs).
//!
//! R&C3 keeps R&C1's / R&C2's pass [C level 21 RAM, state l21_2070]: the sphere ring 0x47b5f0 matches R&C1 Novalis 0x29b8b8 in
//! 71 of 83 words, the ring dispatch 0x47aba8 takes type 0 (sphere, 0x20 B) and type 1 (capsule, 0x30 B), the record head is
//! {prim count, straddle, d, h}, up axis +0x10, light +0x20, prims from +0x30. Differences from R&C2:
//! - the record buffer is not static: the gate 0x413f28 passes the build 0x47b2d8 the word [gp + 0x2044] (level 21: 0x689000) and
//!   the size word [0x1d66a8] (0xf000); the build stops 0x1000 before the end;
//! - the caster count is the gate: word [gp + 0x2530] (level 21: 0x1dede0), 0 = no build and no volumes this frame;
//! - the caster list (8-byte entries {moby, fade u16, straddle u16}) is the build's `lui / addiu s4` (level 21: 0x21c4a0).
//! The gp offsets and the list address belong to the level's code, so they are found by the build's code words per level:
//! `lw s7, count(gp)` ... `lui s4`, `addiu s4` ...

use crate::addrs::u32_at;
use rac_engine::shadowgeom::{RecCaster, RecPrim};
use crate::native::Casters;
use std::sync::Arc;

/// Match the pose interpolation used by scene_draw. Clone only the retained
/// field handles under the lock. Never blend across a missed field or load.
pub fn sample(shared: &crate::shared::Shared, field: u64, fraction: Option<f32>) -> Arc<Casters> {
	let (now, before) = {
		let Ok(s) = shared.native.lock() else { return Arc::default() };
		let Some(now) = s.shadows_at(field) else { return Arc::default() };
		let before = fraction.and_then(|t| {
			let previous = field.checked_sub(1)?;
			if !t.is_finite() || !(0.0..1.0).contains(&t) || now.0.is_empty() { return None; }
			let mut it = s.shadows.iter().rev().skip_while(|(f, _)| *f > field);
			if it.next()?.0 != field { return None; }
			let (f, old) = it.next()?;
			(*f == previous && !old.0.is_empty()).then(|| (old.clone(), t))
		});
		(now, before)
	};
	let Some((old, t)) = before else { return now };
	let records = rac_engine::shadowgeom::motion::blend(&old.0, &old.1, &now.0, &now.1, t);
	Arc::new((records, now.1.clone()))
}

pub fn log_field(field: u64) -> bool {
	static LOG: std::sync::OnceLock<Option<bool>> = std::sync::OnceLock::new();
	LOG.get_or_init(|| std::env::var_os("RAC3_SHADOWLOG").map(|v| v == "all"))
		.is_some_and(|all| all || field % 60 == 0)
}

/// Level code is searched in this range (the boot program's permanent part ends at 0x1d5680).
const CODE: std::ops::Range<u32> = 0x1d5000..0x80_0000;
/// Most casters read (the game's list holds fewer).
const MOST: u32 = 48;
/// A prim farther than this from its record's slab is not a shadow prim (the buffer holds something else).
const NEAR: f32 = 200.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadowAddrs {
	/// The build's `addiu s3, s3, -0x1000` (checked again every field: a trip replaces the level's code).
	pub at: u32,
	/// gp offsets of the caster count and of the word that holds the record buffer.
	pub count: i16,
	pub buf: i16,
	/// The caster list.
	pub list: u32,
}

const TAIL: u32 = 0x2673_f000; // addiu s3, s3, -0x1000
const SUM: u32 = 0x02b3_9821; // addu s3, s5, s3

fn w(ram: &[u8], a: u32) -> u32 {
	u32_at(ram, a).unwrap_or(0)
}

fn f(ram: &[u8], a: u32) -> f32 {
	f32::from_bits(w(ram, a))
}

fn v3(ram: &[u8], a: u32) -> [f32; 3] {
	[f(ram, a), f(ram, a + 4), f(ram, a + 8)]
}

impl ShadowAddrs {
	fn head(ram: &[u8], a: u32) -> bool {
		w(ram, a) == TAIL && w(ram, a - 4) == SUM && w(ram, a - 0x20) >> 16 == 0x8f97 && w(ram, a - 0x14) >> 16 == 0x3c14 && w(ram, a - 0x10) >> 16 == 0x2694
	}

	pub fn find(ram: &[u8]) -> Option<ShadowAddrs> {
		let end = CODE.end.min(ram.len() as u32 & !3);
		let words = |a: u32| ram.get(a as usize..end as usize).into_iter().flat_map(|s| s.chunks_exact(4)).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).zip((a..end).step_by(4));
		let at = words(CODE.start).find(|&(x, a)| x == TAIL && Self::head(ram, a))?.1;
		let jal = 0x0c00_0000 | (at - 0x44) >> 2;
		let call = words(CODE.start).find(|&(x, a)| x == jal && w(ram, a + 4) >> 16 == 0x8f84)?.1;
		let list = (w(ram, at - 0x14) << 16).wrapping_add(w(ram, at - 0x10) as u16 as i16 as i32 as u32);
		Some(ShadowAddrs { at, count: w(ram, at - 0x20) as u16 as i16, buf: w(ram, call + 4) as u16 as i16, list })
	}

	/// The build is still where it was found.
	pub fn valid(&self, ram: &[u8]) -> bool {
		Self::head(ram, self.at)
	}

	/// This field's casters and the mobies of the caster list (the engine draws those after the volumes, so that a caster does
	/// not darken itself). Empty while the gate is closed or the buffer does not hold records.
	pub fn read(&self, ram: &[u8], gp: u32) -> (Vec<RecCaster>, Vec<u32>) {
		let at = |off: i16| w(ram, gp.wrapping_add(off as i32 as u32));
		let (n, buf) = (at(self.count), at(self.buf) & 0x01ff_ffff);
		if n == 0 || n > MOST || buf < CODE.start || buf as usize + 0x2000 > ram.len() {
			return Default::default();
		}
		// Keep original record indices through validation. Dropping a bad
		// caster or a null owner independently shifts every subsequent pair.
		records(ram, buf, n).into_iter().map(|(i, rec)| {
			(rec, w(ram, self.list + 8 * i) & 0x01ff_ffff)
		}).unzip()
	}
}

/// At most `most` records at `r`; ends at a zero or implausible prim count, an unknown prim type or the end of RAM. A record
/// whose numbers are not a caster's is left out.
fn records(ram: &[u8], mut r: u32, most: u32) -> Vec<(u32, RecCaster)> {
	let mut out = Vec::new();
	'rec: for i in 0..most {
		let n = w(ram, r);
		if n == 0 || n > 64 || r as usize + 0x30 + n as usize * 0x30 > ram.len() {
			break;
		}
		let (d, h) = (f(ram, r + 8), f(ram, r + 12));
		let mut rc = RecCaster { straddle: w(ram, r + 4) != 0, band: [d - h, d + h], up: v3(ram, r + 0x10), light: v3(ram, r + 0x20), prims: Vec::new() };
		r += 0x30;
		for _ in 0..n {
			match w(ram, r) {
				0 => {
					rc.prims.push(RecPrim::Sphere { c: v3(ram, r + 0x10), r: f(ram, r + 0x1c), n: w(ram, r + 4) });
					r += 0x20;
				}
				1 => {
					rc.prims.push(RecPrim::Capsule { p0: v3(ram, r + 0x10), r0: f(ram, r + 0x1c), p1: v3(ram, r + 0x20), r1: f(ram, r + 0x2c), n0: w(ram, r + 4), n1: w(ram, r + 8) });
					r += 0x30;
				}
				_ => break 'rec,
			}
		}
		if sane(&rc, d, h) {
			out.push((i, rc));
		}
	}
	out
}

fn sane(rc: &RecCaster, d: f32, h: f32) -> bool {
	let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
	let (l, up) = (rc.light, rc.up);
	let near = |p: [f32; 3], r: f32| p.iter().all(|x| x.is_finite()) && r.is_finite() && (0.0..NEAR).contains(&r) && (dot(up, p) - d).abs() < NEAR;
	[d, h].iter().chain(&up).chain(&l).all(|x| x.is_finite())
		&& dot(l, l) > 1e-6
		&& (dot(up, up) - 1.0).abs() < 0.1
		&& rc.prims.iter().all(|p| match *p {
			RecPrim::Sphere { c, r, n } => near(c, r) && n <= 64,
			RecPrim::Capsule { p0, r0, p1, r1, n0, n1 } => near(p0, r0) && near(p1, r1) && n0 <= 64 && n1 <= 64,
		})
}

#[cfg(test)]
mod tests {
	use super::*;

	fn put(ram: &mut [u8], a: u32, x: u32) {
		ram[a as usize..a as usize + 4].copy_from_slice(&x.to_le_bytes());
	}

	fn putf(ram: &mut [u8], a: u32, x: &[f32]) {
		x.iter().enumerate().for_each(|(i, v)| put(ram, a + 4 * i as u32, v.to_bits()));
	}

	/// The build's words of level 21, its call, one sphere record and one capsule record behind the pointers.
	fn ram() -> (Vec<u8>, u32) {
		let mut r = vec![0u8; 0x70_0000];
		let (at, gp) = (0x47b31cu32, 0x1dc8b0u32);
		for (o, x) in [(0x20, 0x8f97_2530u32), (0x14, 0x3c14_0022), (0x10, 0x2694_c4a0), (4, SUM), (0, TAIL)] {
			put(&mut r, at - o, x);
		}
		put(&mut r, 0x413fd8, 0x0c00_0000 | (at - 0x44) >> 2);
		put(&mut r, 0x413fdc, 0x8f84_2044);
		put(&mut r, 0x412f10, 0x0c00_0000 | (at - 0x44) >> 2); // the other caller: `addiu a1` in its delay slot
		put(&mut r, 0x412f14, 0x2405_2000);
		put(&mut r, gp + 0x2530, 2);
		put(&mut r, gp + 0x2044, 0x68_9000);
		put(&mut r, 0x21c4a0, 0x14e_f3c0);
		put(&mut r, 0x21c4a8, 0x151_1ac0);
		let b = 0x68_9000;
		put(&mut r, b, 1);
		putf(&mut r, b + 8, &[10.0, 0.12, 0.0, 0.0, 1.0, 0.0, 0.4, 0.0, -0.9]);
		put(&mut r, b + 0x34, 6);
		putf(&mut r, b + 0x40, &[1.0, 2.0, 10.5, 0.3]);
		let c = b + 0x50;
		put(&mut r, c, 1);
		put(&mut r, c + 4, 1);
		putf(&mut r, c + 8, &[10.0, 0.12, 0.0, 0.0, 1.0, 0.0, 0.4, 0.0, -0.9]);
		put(&mut r, c + 0x30, 1);
		put(&mut r, c + 0x34, 8);
		put(&mut r, c + 0x38, 6);
		putf(&mut r, c + 0x40, &[1.0, 2.0, 11.0, 0.2, 1.0, 2.0, 10.4, 0.1]);
		(r, gp)
	}

	#[test]
	fn the_build_is_found_by_its_words_and_the_records_are_read() {
		let (mut r, gp) = ram();
		let a = ShadowAddrs::find(&r).unwrap();
		assert_eq!(a, ShadowAddrs { at: 0x47b31c, count: 0x2530, buf: 0x2044, list: 0x21c4a0 });
		assert!(a.valid(&r));
		let (recs, owners) = a.read(&r, gp);
		assert_eq!(owners, vec![0x14e_f3c0, 0x151_1ac0]);
		assert_eq!(recs.len(), 2);
		assert_eq!(recs[0], RecCaster { straddle: false, band: [10.0 - 0.12, 10.0 + 0.12], up: [0.0, 0.0, 1.0], light: [0.4, 0.0, -0.9], prims: vec![RecPrim::Sphere { c: [1.0, 2.0, 10.5], r: 0.3, n: 6 }] });
		assert!(recs[1].straddle);
		assert_eq!(recs[1].prims, vec![RecPrim::Capsule { p0: [1.0, 2.0, 11.0], r0: 0.2, p1: [1.0, 2.0, 10.4], r1: 0.1, n0: 8, n1: 6 }]);
		// The gate closed: nothing. Another level's code in place: not valid.
		put(&mut r, gp + 0x2530, 0);
		assert_eq!(a.read(&r, gp), Default::default());
		put(&mut r, a.at, 0);
		assert!(!a.valid(&r));
		assert_eq!(ShadowAddrs::find(&r), None);
	}

	/// A buffer that holds something else (a prim far from the slab, a wild radius, no light) gives no caster.
	#[test]
	fn records_that_are_no_casters_are_left_out() {
		let (mut r, gp) = ram();
		let a = ShadowAddrs::find(&r).unwrap();
		putf(&mut r, 0x68_9040, &[1.0, 2.0, 5000.0, 0.3]);
		let (casters, owners) = a.read(&r, gp);
		assert_eq!(casters.len(), 1);
		assert_eq!(owners, [0x151_1ac0], "the second owner survives a rejected first record");
		putf(&mut r, 0x68_9050 + 0x20, &[0.0, 0.0, 0.0]);
		assert_eq!(a.read(&r, gp).0.len(), 0);
		put(&mut r, 0x68_9000, 9999);
		assert_eq!(a.read(&r, gp).0.len(), 0);
		put(&mut r, gp + 0x2044, 0x4000_0000);
		assert_eq!(a.read(&r, gp), Default::default());
	}

	#[test]
	fn adjacent_shadow_moves_with_the_pose_and_stops_at_a_gap() {
		let sh = crate::shared::Shared::default();
		let caster = |x| RecCaster { prims: vec![RecPrim::Sphere { c: [x, 0.0, 0.0], r: 0.7, n: 8 }], ..RecCaster::default() };
		let data = |x| Arc::new((vec![caster(x)], vec![123]));
		let mut s = sh.native.lock().unwrap();
		s.shadows.extend([(14, data(1.0)), (15, data(3.0)), (17, data(4.0)), (18, Arc::default())]);
		drop(s);
		assert_eq!(sample(&sh, 15, Some(0.25)).0, [caster(1.5)]);
		assert_eq!(sample(&sh, 15, None).0, [caster(3.0)]);
		assert_eq!(sample(&sh, 17, Some(0.25)).0, [caster(4.0)]);
		assert!(sample(&sh, 18, Some(0.25)).0.is_empty());
	}

	/// Find-out: the addresses in a RAM dump (RC3_RAM = eeMemory.bin, RC3_GP = the gp register, hex).
	#[test]
	#[ignore]
	fn dump_addrs() {
		let r = std::fs::read(std::env::var("RC3_RAM").expect("RC3_RAM")).unwrap();
		let gp = u32::from_str_radix(&std::env::var("RC3_GP").expect("RC3_GP"), 16).unwrap();
		let a = ShadowAddrs::find(&r).expect("build");
		let (recs, owners) = a.read(&r, gp);
		eprintln!("{a:x?}: {} records, owners {owners:x?}", recs.len());
	}
}
