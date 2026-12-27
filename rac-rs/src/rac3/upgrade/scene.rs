//! The game mode word's place A (level data: `known`; a scan only on a map that is not in the list): [A] = mode,
//! [A+4] = -2 (the new mode for one field at a change), [A+8] = the mode being entered. A level-up: [A+4] = 8 (field 1), [A+8] = 8
//! (field 2), [A] = 8 from field 6 for the whole scene (fade, the weapon turning in lightning, the flash, the new version) and its
//! "You got ..." message, then 0. The slot map 0x1425c0 + base takes the new record near the scene's end (field 153 of ~160), so
//! a reveal keyed to the version rise comes after retail's scene; keyed to mode 8 it covers it from its first frame.
use crate::arsenal::{self, ALL};

/// The word's place on each of the 34 maps [C, 815 quick saves: one place a map, the same in every save]. A map is never scanned for it: a
/// scan while the map was still loading took 0x1d5b8c and kept it; retail's scene is then not seen as one and ours begins after it.
fn known(level: u32) -> Option<u32> {
	match level {
		12 | 18 | 26 | 29 => Some(0x1d_66dc),
		19 => Some(0x1d_66cc),
		1..=36 => Some(0x1d_668c),
		_ => None,
	}
}
const SCAN: (u32, u32) = (0x1d_5680, 0x1e_0000);
/// Fields between two scans of a level whose word was not found yet.
const RESCAN: u32 = 32;
pub const UPGRADE: u32 = 8;
const XP: u32 = 0x14_2de0;
const REC: u32 = 0xf0;

fn rd(ram: &[u8], a: u32) -> Option<u32> {
	ram.get(a as usize..a as usize + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn i32_at(ram: &[u8], a: u32) -> Option<i32> {
	rd(ram, a).map(|v| v as i32)
}

/// The layout outside a change field: modes <= 8 around the -2 word.
fn fits(ram: &[u8], a: u32) -> bool {
	rd(ram, a + 4) == Some(0xffff_fffe) && [a - 4, a, a + 8].iter().all(|&w| rd(ram, w).is_some_and(|v| v <= 8))
}

#[derive(Default)]
pub struct Mode {
	level: u32,
	at: Option<u32>,
	wait: u32,
}

impl Mode {
	/// The mode word's place on this level (kept per level; looked for only while the layout holds).
	fn place(&mut self, ram: &[u8], level: u32) -> Option<u32> {
		if level != self.level {
			*self = Mode { level, ..Mode::default() };
		}
		if self.at.is_some() {
			return self.at;
		}
		// RAC_TUNE=up_scan=1: the scan of 0.6.2, to show the fault
		if let Some(a) = known(level).filter(|_| rac_engine::devtune::f32("up_scan", 0.) < 0.5) {
			self.at = fits(ram, a).then_some(a); // not before the map's data is there
			if self.at.is_some() {
				eprintln!("upgrade: level {level} mode word {a:#x}");
			}
			return self.at;
		}
		if self.wait > 0 {
			self.wait -= 1;
			return None;
		}
		self.wait = RESCAN;
		if let Some(a) = known(level).filter(|&a| fits(ram, a)) {
			self.at = Some(a);
			return self.at;
		}
		let mut hits = (SCAN.0..SCAN.1).step_by(4).filter(|&a| fits(ram, a));
		self.at = hits.next().filter(|_| hits.next().is_none());
		if let Some(a) = self.at {
			eprintln!("upgrade: level {level} mode word {a:#x}");
		}
		self.at
	}

	/// Retail's upgrade scene starts or runs this field (any of the three words holds mode 8).
	pub fn upgrading(&mut self, ram: &[u8], level: u32) -> bool {
		let Some(a) = self.place(ram, level) else { return false };
		[a, a + 4, a + 8].iter().any(|&w| rd(ram, w) == Some(UPGRADE))
	}
}

/// The family retail is upgrading: its XP (i32 0x142de0 + 4 * base, >> 5) reached the threshold (+0x68) of its current record
/// (table `t` + 0xf0 * slot byte) and a next version exists; the held weapon first when several are due. (index, [from, to]).
/// `not`: families a mod speaks for.
pub fn due(ram: &[u8], t: u32, not: impl Fn(usize) -> bool) -> Option<(usize, [u8; 2])> {
	let held = arsenal::held(ram).map(|(f, _)| f.base);
	let mut found = None;
	for (i, f) in ALL.iter().enumerate() {
		let Some((_, v)) = arsenal::current(ram, f.base.into()) else { continue };
		if v == 0 || not(i) || ram.get((0x14_2ca0 + u32::from(f.base)) as usize).copied().unwrap_or(0) == 0 {
			continue;
		}
		let next = f.records.get(usize::from(v)).copied().unwrap_or(0);
		let Some(&slot) = ram.get((0x14_25c0 + u32::from(f.base)) as usize) else { continue };
		let slot = u32::from(slot);
		let (Some(top), Some(xp)) = (i32_at(ram, t + REC * slot + 0x68), i32_at(ram, XP + 4 * u32::from(f.base))) else { continue };
		if next == 0 || top <= 0 || xp >> 5 < top {
			continue;
		}
		if held == Some(f.base) {
			return Some((i, [v, v + 1]));
		}
		found = found.or(Some((i, [v, v + 1])));
	}
	found
}

#[cfg(test)]
mod tests {
	use super::*;

	/// While a map loads, another place looks like the word: it must not be taken, and the right one counts once it is there.
	#[test]
	fn a_look_alike_during_the_load_is_not_kept() {
		let mut ram = vec![0u8; 0x1e_1000];
		let put = |ram: &mut [u8], a: u32, v: u32| ram[a as usize..a as usize + 4].copy_from_slice(&v.to_le_bytes());
		put(&mut ram, 0x1d_5b90, 0xffff_fffe);
		let mut m = Mode::default();
		assert!(!m.upgrading(&ram, 16) && m.at.is_none());
		put(&mut ram, 0x1d_6690, 0xffff_fffe);
		assert!(!m.upgrading(&ram, 16));
		assert_eq!(m.at, Some(0x1d_668c));
		put(&mut ram, 0x1d_6690, UPGRADE);
		assert!(m.upgrading(&ram, 16));
	}
}
