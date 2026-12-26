//! R&C3's render-state addresses in RAM and the game's camera of one field (model: rac2/addrs.rs + rac2/scene.rs `View`).
//! [C: Veldin field 3900, `./full\f19_ram.bin`, our notes section 4] Camera basis 0x1e7800: three unit rows
//! (world axes; columns = view right, down, forward), +0x30 the eye x1024, +0x3c 1024.0. Projection block at basis - 0x1c0 (+0 and
//! +0x14 = focal lengths / 32), half screen (256, 224) at basis - 0x70 (R&C2: - 0x80; R&C3 keeps the far word 1048576.0 and the
//! unit 32.0 at basis - 0x80), core-base word at basis + 0x3158 (also 0x1ea958; 0x922000 on Veldin).

use rac_engine::viewer::Camera;

/// Veldin's camera basis (the finder's answer on the dump; other levels are found by shape).
pub const CAM_BASIS_VELDIN: u32 = 0x1e7800;
/// Projection block below the basis.
pub const PROJ_BELOW: u32 = 0x1c0;
/// Camera projection far word and scale sit immediately before the half extents.
pub const FAR_BELOW: u32 = 0x80;
/// Half screen below the basis (R&C2: 0x80).
pub const HALF_BELOW: u32 = 0x70;
/// Core-base word above the basis on Veldin (R&C2: 0x1c18); other levels keep it elsewhere above the basis (`Addrs::core_word`).
pub const CORE_ABOVE: u32 = 0x3158;
/// How far above the basis the core-base word is searched [C: Veldin 0x3158, level 2 0x1ed8].
pub const CORE_SEARCH: u32 = 0x8000;
/// The core-base word's fixed twin [C: Veldin 0x1ea958 = 0x922000].
pub const CORE_BASE: u32 = 0x1ea958;
/// The projection block's unit (focal length in pixels = value x 32) [C: basis - 0x7c holds 32.0 too].
pub const PROJ_UNIT: f32 = 32.0;
/// Next level word (written at New Game / Load, read by the front end; 0 again inside the level [C: f19 dump]).
pub const NEXT_LEVEL: u32 = 0x1d9d04;
/// The running level's number [C: dumps of levels 1, 2, 3 in play hold 1, 2, 3 here (also at 0x143050 and 0x1685e8)]. Read only
/// when no next-level word was seen (a game resumed from a quick save inside a level).
pub const CUR_LEVEL: u32 = 0x1d545c;

/// [b159 P11c-1] The exit flag of the level main loop: 1 from the request for another planet until the new level's image is there, else 0.
/// Always read it through `exit_flag`, never at a fixed address.
/// [C: `sw v0,off(gp)` of the request code, gp 0x1dc8b0, and saves of 31 levels] it is at 0x1d6674, but the images of the levels
/// 12, 18, 26 and 29 have 0x50 more bytes in front of it and level 19 has 0x40 more; there the word at 0x1d6674 is a constant (7; 0x14
/// on level 19). That constant tells which image is in RAM, also in the fields where the level word already names the next planet.
const EXIT_FLAG: u32 = 0x1d6674;

/// Where the exit flag of the image in RAM is.
pub fn exit_flag_at(ram: &[u8]) -> u32 {
	match u32_at(ram, EXIT_FLAG) {
		Some(7) => EXIT_FLAG + 0x50,
		Some(0x14) => EXIT_FLAG + 0x40,
		_ => EXIT_FLAG,
	}
}

/// The exit flag (`exit_flag_at`).
pub fn exit_flag(ram: &[u8]) -> Option<u32> {
	u32_at(ram, exit_flag_at(ram))
}

#[cfg(test)]
#[test]
fn the_exit_flag_moves_with_the_level_image() {
	let mut ram = vec![0u8; 0x1d_7000];
	for (mark, at) in [(0u32, 0x1d_6674usize), (7, 0x1d_66c4), (0x14, 0x1d_66b4)] {
		ram[0x1d_6674..0x1d_6678].copy_from_slice(&mark.to_le_bytes());
		assert_eq!((exit_flag_at(&ram) as usize, exit_flag(&ram)), (at, Some(0)));
		ram[at] = 1;
		assert_eq!(exit_flag(&ram), Some(1));
		ram[at] = 0;
	}
	assert_eq!(exit_flag(&[]), None);
}

/// The render state's addresses of one level.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Addrs {
	pub basis: u32,
	pub proj: u32,
	pub half: u32,
	/// Word holding the level core's RAM address.
	pub core: u32,
}

fn f32_at(ram: &[u8], a: u32) -> Option<f32> {
	ram.get(a as usize..a as usize + 4).map(|b| f32::from_le_bytes(b.try_into().unwrap()))
}

pub fn u32_at(ram: &[u8], a: u32) -> Option<u32> {
	ram.get(a as usize..a as usize + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()))
}

impl Addrs {
	/// The camera basis by its shape: a 16-aligned block in 0x1a0000..0x280000 whose +0x3c word is 1024.0, three unit rows, a
	/// projection scale 3..60 at basis - 0x1c0 and the half screen 256 x 224 at basis - 0x70 (the last candidate with a core word
	/// wins, as R&C2's: stale copies sit lower). The core-base word sits above the basis at a distance that differs per level
	/// (Veldin + 0x3158, level 2 + 0x1ed8): it is found by the shape of the heap map around it (`core_word`).
	pub fn find(ram: &[u8]) -> Option<Addrs> {
		let mut found = None;
		let mut p = 0x1a0000u32;
		while p < 0x280000 && (p as usize) + 0x40 <= ram.len() {
			if u32_at(ram, p + 0x3c) == Some(0x4480_0000) && Self::shape(ram, p) {
				if let Some(core) = Self::core_word(ram, p) {
					found = Some((p, core));
				}
			}
			p += 16;
		}
		let (basis, core) = found?;
		Some(Addrs { basis, proj: basis - PROJ_BELOW, half: basis - HALF_BELOW, core })
	}

	/// The core-base word in basis .. basis + CORE_SEARCH: part of the level's heap map, a row of page-aligned RAM addresses
	/// [C Veldin 0x1ea948: 0x522000 x2, (other), 0x822000, core 0x922000 x2, ... and 0x54 above the core word 0x1f0c000 x2; level 2
	/// 0x1e7f88: 0x4f3000 x2, 0x673000, 0x7f3000, core 0x8f3000 x2, ..., + 0x54 0x1f0c000 x2]. Shape: the word equals its upper
	/// neighbour, the pair 0x10 below is a lower page address twice, the word 4 below lies between, and the pair 0x54 above is a
	/// higher page address twice.
	pub fn core_word(ram: &[u8], basis: u32) -> Option<u32> {
		let page = |a: u32| u32_at(ram, a).filter(|w| w & 0xfff == 0 && (0x20_0000..0x200_0000).contains(w));
		let pair = |a: u32| page(a).filter(|&w| page(a + 4) == Some(w));
		(basis..basis + CORE_SEARCH).step_by(4).find(|&a| {
			let Some(c) = pair(a) else { return false };
			pair(a - 0x10).is_some_and(|lo| lo < c) && page(a - 4).is_some_and(|m| m <= c) && pair(a + 0x54).is_some_and(|hi| hi > c)
		})
	}

	fn shape(ram: &[u8], p: u32) -> bool {
		let f = |a: u32| f32_at(ram, a);
		if f(p - HALF_BELOW) != Some(256.0) || f(p - HALF_BELOW + 4) != Some(224.0) {
			return false;
		}
		let unit = (0..3).all(|r| {
			let v: Option<Vec<f32>> = (0..3).map(|k| f(p + r * 16 + k * 4)).collect();
			v.is_some_and(|v| (v.iter().map(|x| x * x).sum::<f32>().sqrt() - 1.0).abs() < 0.02)
		});
		unit && f(p - PROJ_BELOW).is_some_and(|s| (3.0..60.0).contains(&s))
	}

	/// Whether the block still has its shape (a level load moves it).
	pub fn valid(&self, ram: &[u8]) -> bool {
		u32_at(ram, self.basis + 0x3c) == Some(0x4480_0000) && Self::shape(ram, self.basis) && Self::core_word(ram, self.basis) == Some(self.core)
	}

	/// The level core's RAM address.
	pub fn core_base(&self, ram: &[u8]) -> Option<u32> {
		u32_at(ram, self.core).map(|c| c & 0x01ff_ffff)
	}
}

/// The game's render camera of one field.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
	pub eye: [f32; 3],
	/// Rows = world axes; columns = view right, down, forward.
	pub basis: [[f32; 3]; 3],
	/// Focal lengths in screen pixels.
	pub fx: f32,
	pub fy: f32,
	pub half: [f32; 2],
}

impl View {
	pub fn read(ram: &[u8], a: &Addrs) -> Option<View> {
		let b = a.basis;
		let v3 = |p: u32| -> Option<[f32; 3]> { Some([f32_at(ram, p)?, f32_at(ram, p + 4)?, f32_at(ram, p + 8)?]) };
		if f32_at(ram, b + 0x3c)? != 1024.0 {
			return None;
		}
		let eye = v3(b + 0x30)?.map(|v| v / 1024.0);
		let basis = [v3(b)?, v3(b + 0x10)?, v3(b + 0x20)?];
		let (fx, fy) = (f32_at(ram, a.proj)? * PROJ_UNIT, f32_at(ram, a.proj + 0x14)? * PROJ_UNIT);
		let half = [f32_at(ram, a.half)?, f32_at(ram, a.half + 4)?];
		let ok = eye.iter().chain(basis.iter().flatten()).all(|x| x.is_finite()) && fx > 1.0 && fy > 1.0 && half[0] > 1.0 && half[1] > 1.0;
		ok.then_some(View { eye, basis, fx, fy, half })
	}

	/// The picture's shape the game draws for (4:3 or 16:9 when within 2 %).
	pub fn aspect(&self) -> f32 {
		let a = (self.half[0] * self.fy) / (self.half[1] * self.fx);
		[4.0 / 3.0, 16.0 / 9.0].into_iter().find(|s| (a / s - 1.0).abs() < 0.02).unwrap_or(a.clamp(1.0, 2.5))
	}

	/// The engine camera in a window of shape `window` (as R&C2's `View::camera`).
	pub fn camera(&self, window: f32) -> Camera {
		let col = |j: usize| [self.basis[0][j], self.basis[1][j], self.basis[2][j]];
		let (f, d) = (col(2), col(1));
		let l = (f[0] * f[0] + f[1] * f[1] + f[2] * f[2]).sqrt().max(1e-9);
		let f = f.map(|x| x / l);
		let fit = (self.aspect() / window).max(1.0);
		Camera { pos: self.eye, yaw: f[1].atan2(f[0]), pitch: f[2].clamp(-1.0, 1.0).asin(), tan_half: self.half[1] / self.fy * fit, up: d.map(|x| -x) }
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	/// The Veldin dump (env RC3_RAM = ./full\f19_ram.bin).
	#[test]
	#[ignore]
	fn finds_the_veldin_camera() {
		let ram = std::fs::read(std::env::var("RC3_RAM").expect("RC3_RAM")).unwrap();
		let a = Addrs::find(&ram).expect("camera basis");
		assert_eq!(a.basis, CAM_BASIS_VELDIN);
		assert_eq!(a.core, CAM_BASIS_VELDIN + CORE_ABOVE);
		assert_eq!(a.core_base(&ram), Some(0x922000));
		assert_eq!(u32_at(&ram, CORE_BASE), Some(0x922000));
		let v = View::read(&ram, &a).expect("view");
		assert!((v.eye[0] - 365.68).abs() < 0.1 && (v.eye[1] - 103.76).abs() < 0.1 && (v.eye[2] - 80.51).abs() < 0.1, "{:?}", v.eye);
		assert!((v.aspect() - 16.0 / 9.0).abs() < 1e-4, "{}", v.aspect());
	}

	#[test]
	fn camera_looks_along_the_forward_column() {
		let v = View { eye: [0.0; 3], basis: [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]], fx: 400.0, fy: 600.0, half: [256.0, 224.0] };
		let c = v.camera(16.0 / 9.0);
		assert!((c.yaw - std::f32::consts::FRAC_PI_2).abs() < 1e-5 && c.pitch.abs() < 1e-5);
		assert_eq!(c.up, [0.0, 0.0, 1.0]);
	}
}

#[cfg(test)]
mod level_tests {
	use super::*;

	/// Another level's dump (env RC3_RAM2, e.g. ./coord\dumps\l2_3000.bin): the finder answers and the core is page aligned.
	#[test]
	#[ignore]
	fn finds_another_levels_camera() {
		let ram = std::fs::read(std::env::var("RC3_RAM2").expect("RC3_RAM2")).unwrap();
		let a = Addrs::find(&ram).expect("camera basis");
		let core = a.core_base(&ram).unwrap();
		eprintln!("basis {:#x} core word {:#x} core {core:#x} view {:?}", a.basis, a.core, View::read(&ram, &a));
		assert!(core & 0xfff == 0 && core > 0x20_0000);
		let m = crate::addrs_moby::MobyAddrs::find(&ram, a.basis, core).expect("moby table");
		let t = m.read(&ram, core).unwrap();
		eprintln!("moby table word {:#x}: {} records", m.table, t.records().count());
	}
}
