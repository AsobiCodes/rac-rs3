//! The sky shells the game turns (drifting clouds). A shell's head holds its three angles at +4 +6 +8 (65536 = one turn) and what a game
//! step adds to them at +0xa +0xc +0xe; the draw of every shell adds and builds its matrix from them [C map 16 0x4b9058: `lui v0` /
//! `lw v0` of the sky pointer, shell a0 at +0x20, `STEP`, then angle * 2 pi / 65536]. The angles are read from the game's memory each
//! field, so the speed is the game's own and a loaded save goes on where it was. Shells that never turn have no speed on the disc and cost nothing.
use crate::addrs::u32_at;
use rac_engine::viewer::Gpu;
use std::collections::VecDeque;

/// `lhu` of speed x y z and angle x y z off the shell head in a2.
const STEP: [u32; 6] = [0x94cc_000a, 0x94cb_000c, 0x94ca_000e, 0x94c8_0004, 0x94c4_0006, 0x94c3_0008];
/// Where a level's code lies (as tie_hide.rs).
const CODE: std::ops::Range<u32> = 0x1d_0000..0x60_0000;
/// Fields between two scans while a level shows no such code.
const RESCAN: u32 = 50;
const MASK: u32 = 0x01ff_ffff;

/// The angles of a field's shells.
pub type Angles = Vec<[u16; 3]>;

/// Where the word with the sky's address lies, by the code at `at`.
fn pointer(ram: &[u8], at: u32) -> Option<u32> {
	(0..6).all(|k| u32_at(ram, at + 4 * k) == Some(STEP[k as usize])).then_some(())?;
	let back = |top: u32| (1..12).filter_map(|k| u32_at(ram, at.checked_sub(4 * k)?)).find(|w| w >> 16 == top);
	let (hi, lo) = (back(0x3c02)?, back(0x8c42)?);
	Some(((hi & 0xffff) << 16).wrapping_add(lo as u16 as i16 as u32) & MASK)
}

#[derive(Default)]
pub struct Reader {
	/// (level, code, pointer word).
	found: Option<(u32, u32, u32)>,
	miss: Option<(u32, u32)>,
}

impl Reader {
	/// This field's angles; empty when the level has no sky or its code is not there yet.
	pub fn read(&mut self, ram: &[u8], level: u32) -> Angles {
		self.global(ram, level).and_then(|p| angles(ram, p)).unwrap_or_default()
	}

	fn global(&mut self, ram: &[u8], level: u32) -> Option<u32> {
		if let Some((l, at, p)) = self.found {
			if l == level && pointer(ram, at) == Some(p) {
				return Some(p);
			}
			self.found = None;
		}
		if let Some((l, n)) = self.miss.as_mut().filter(|m| m.0 == level && m.1 > 0) {
			(*l, *n) = (level, *n - 1);
			return None;
		}
		let hit = CODE.step_by(4).find_map(|a| (u32_at(ram, a)? == STEP[0]).then(|| Some((a, pointer(ram, a)?)))?);
		self.miss = hit.is_none().then_some((level, RESCAN));
		self.found = hit.map(|(a, p)| (level, a, p));
		hit.map(|h| h.1)
	}
}

fn angles(ram: &[u8], word: u32) -> Option<Angles> {
	let sky = u32_at(ram, word)? & MASK;
	let n = u32_at(ram, sky.checked_add(4)?)? >> 16;
	(sky != 0 && (1..=8).contains(&n)).then_some(())?;
	(0..n).map(|k| {
		let s = u32_at(ram, sky + 0x20 + 4 * k)? & MASK;
		let (a, b) = (u32_at(ram, s + 4)?, u32_at(ram, s + 8)?);
		Some([a as u16, (a >> 16) as u16, b as u16])
	}).collect()
}

/// Keeps the angles of the last fields.
pub fn note(all: &mut VecDeque<(u64, Angles)>, field: u64, now: Angles, keep: usize) {
	if all.back().is_some_and(|x| x.0 >= field) {
		all.clear();
	}
	all.push_back((field, now));
	while all.len() > keep {
		all.pop_front();
	}
}

/// More than this between two fields is a jump of the game (a load), not a turn.
const JUMP: i32 = 256;

/// Turns the shells to where they stand at the drawn moment: between two fields they slide as the camera does (smooth.rs).
pub fn show(all: &VecDeque<(u64, Angles)>, g: &mut Gpu, field: u64) {
	let mut past = all.iter().rev().skip_while(|x| x.0 > field);
	let Some((n, now)) = past.next() else { return };
	let back = crate::smooth::fraction().zip(past.next().filter(|(p, a)| p + 1 == *n && a.len() == now.len()));
	let turn = std::f32::consts::TAU / 65536.;
	let shown: Vec<[f32; 3]> = now.iter().enumerate().map(|(k, a)| std::array::from_fn(|j| {
		let step = back.map_or(0., |(t, (_, old))| {
			let d = a[j].wrapping_sub(old[k][j]) as i16 as i32;
			if d.abs() < JUMP { (t - 1.) * d as f32 } else { 0. }
		});
		(a[j] as f32 + step) * turn
	})).collect();
	g.turn_sky(&shown);
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn reads_the_shells() {
		let mut r = vec![0u8; 0x1e_0000];
		let mut put = |a: usize, w: u32| r[a..a + 4].copy_from_slice(&w.to_le_bytes());
		put(0x1d_1000, 0x3c02_001e);
		put(0x1d_1004, 0x8c42_f000);
		for (k, w) in STEP.iter().enumerate() {
			put(0x1d_1020 + 4 * k, *w);
		}
		put(0x1d_f000, 0x1000);
		put(0x1004, 1 << 16);
		put(0x1020, 0x2000);
		put(0x2004, 0x0002_0001);
		put(0x2008, 0x0004_2949);
		assert_eq!(Reader::default().read(&r, 16), vec![[1, 2, 0x2949]]);
	}
}
