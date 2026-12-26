//! PAL effect particles. Program 2 submits
//! positions relative to the eye. Pool positions are already in world space.
//! Only the warm additive burst family contributes lights. Grey smoke is matched separately.
use crate::addrs::u32_at;
use rac_engine::shot_rows::ShotPoint;

const SLOTS: usize = 2048;
pub const BURST: u8 = 3;

#[derive(Default)]
pub struct Frame {
	pub lights: Vec<ShotPoint>,
	pub smoke: crate::fx_smoke::Puffs,
	/// Places of the game's water pictures (water_fx.rs).
	pub water: Vec<[f32; 3]>,
	pub air: crate::sea_air::Air,
	/// The drops of the game's rain (rain.rs).
	pub rain: Vec<[[f32; 3]; 2]>,
	/// Lights of weapon parts our picture leaves out (weapon_shape.rs).
	pub loose: Vec<[f32; 3]>,
}

#[derive(Default)]
pub struct Reader {
	code: Option<u32>,
	retry: u64,
	/// Searches without a find: the first ones follow soon (a level or save just loaded), then one a second.
	missed: u32,
	last: Option<(u32, u64)>,
}

// The allocator loads the free cursor, materializes the occupancy bitmap,
// then loads the inclusive upper bound from the next gp-relative word.
fn layout(ram: &[u8], pc: u32, gp: u32) -> Option<(u32, u32)> {
	let free = u32_at(ram, pc)?;
	let hi = u32_at(ram, pc + 4)?;
	let lo = u32_at(ram, pc + 8)?;
	if free >> 16 != 0x8f98
		|| hi >> 16 != 0x3c0f
		|| lo >> 16 != 0x25ef
		|| u32_at(ram, pc + 12)? != (0x8f99_0000 | (free.wrapping_add(4) & 0xffff))
		|| u32_at(ram, pc + 16)? != 0x2301_f800
	{
		return None;
	}
	let head = gp.wrapping_add_signed(free as i16 as i32 - 4);
	let bitmap = (hi << 16).wrapping_add_signed(lo as i16 as i32);
	((0x100000..0x280000).contains(&head) && (0x100000..0x300000).contains(&bitmap)).then_some((head, bitmap))
}

impl Reader {
	pub fn read(&mut self, ram: &[u8], gp: u32, core: u32, field: u64, smoke: bool, stream: Option<&mut crate::weapon_fx::Stream>) -> Frame {
		if self.last.is_none_or(|(c, f)| c != core || field < f) {
			(self.retry, self.missed) = (0, 0);
			self.code = None;
		}
		self.last = Some((core, field));
		if self.code.is_some_and(|pc| layout(ram, pc, gp).is_none()) {
			(self.code, self.retry, self.missed) = (None, 0, 0);
		}
		if self.code.is_none() && field >= self.retry {
			self.retry = field.saturating_add(if self.missed < 12 { 5 } else { 60 });
			self.missed = self.missed.saturating_add(1);
			self.code = (0x100000..0x600000).step_by(4).find(|&pc| layout(ram, pc, gp).is_some());
		}
		let Some((head, bm)) = self.code.and_then(|pc| layout(ram, pc, gp)) else {
			return Frame::default();
		};
		crate::fire_puffs::Worn::read(ram); // whether the wrenches burn
		if crate::water_fx::log_on() {
			crate::water_fx::births(ram, head, bm, field);
		}
		decode(ram, core, head, bm, smoke, stream).unwrap_or_default()
	}
}

fn decode(ram: &[u8], core: u32, head: u32, bm: u32, smoke: bool, mut stream: Option<&mut crate::weapon_fx::Stream>) -> Option<Frame> {
	let base = u32_at(ram, head)?;
	if base < 0x200000 || base % 64 != 0 || u32_at(ram, core.checked_add(0x4c)?)? != base {
		return None;
	}
	let count = u32_at(ram, head + 12)? as usize;
	let last = u32_at(ram, head + 8)? as usize;
	if count == 0 {
		return Some(Frame::default());
	}
	if last >= SLOTS || count > last + 1 {
		return None;
	}
	let bits = ram.get(bm as usize..bm as usize + SLOTS / 8)?;
	if bits.iter().map(|b| b.count_ones() as usize).sum::<usize>() != count || bits[last / 8] & (1 << (last % 8)) == 0 {
		return None;
	}
	let pool = ram.get(base as usize..base as usize + (last + 1) * 64)?;
	let mut points = Frame::default();
	let fire = crate::fire_puffs::enabled().then(|| crate::fire_puffs::Worn::read(ram));
	for (byte, &mask) in bits.iter().enumerate() {
		let mut live = mask;
		while live != 0 {
			let i = byte * 8 + live.trailing_zeros() as usize;
			live &= live - 1;
			let s = pool.get(i * 64..i * 64 + 64)?;
			if let Some(sample) = stream.as_deref_mut() { sample.note(s); }
			crate::water_fx::note(&mut points.water, i, s);
			crate::weapon_shape::note(ram, &mut points.loose, s);
			crate::sea_air::note(&mut points.air, i, s);
			crate::rain::note(&mut points.rain, s);
			if let Some(p) = burst(s) {
				points.lights.push(p);
			}
			if let Some(kind) = fire.as_ref().and_then(|f| f.kind(s)) {
				crate::fx_smoke::note_fire(&mut points.smoke, i, s, kind);
			}
			if smoke && s[0] == crate::fx_smoke::KIND {
				crate::fx_smoke::note(&mut points.smoke, i, s);
			}
		}
	}
	Some(points)
}

fn burst(s: &[u8]) -> Option<ShotPoint> {
	// Ignore parked, non-sprite, invisible and alpha-over records.
	if s[0] != 97 || s[1] & 0x83 != 0 || !matches!(s[2], 40..=42) || s[3] != 0x48 || s[7] == 0 || s[4] <= s[6] {
		return None;
	}
	let pos = std::array::from_fn(|i| f32::from_le_bytes(s[16 + i * 4..20 + i * 4].try_into().unwrap()));
	if !pos.iter().all(|v| v.is_finite() && v.abs() < 16384.0) {
		return None;
	}
	let scale = (s[7] as f32 / 128.0).min(1.0) / 255.0;
	let rgb = Some(std::array::from_fn(|i| s[4 + i] as f32 * scale));
	// id zero asks the engine to match by position across slot recycling.
	Some(ShotPoint {
		tag: BURST,
		id: 0,
		pos,
		rgb,
	})
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn only_live_warm_bursts() {
		let mut s = [0; 64];
		s[..8].copy_from_slice(&[97, 32, 40, 72, 255, 127, 64, 127]);
		assert_eq!(burst(&s).unwrap().tag, BURST);
		for (k, v) in [(0, 85), (1, 128), (1, 1), (2, 0), (3, 68), (7, 0), (4, 1)] {
			let mut bad = s;
			bad[k] = v;
			assert!(burst(&bad).is_none());
		}
		s[16..20].copy_from_slice(&f32::NAN.to_le_bytes());
		assert!(burst(&s).is_none());
	}

	#[test]
	fn saved_allocators_when_available() {
		let mut reader = Reader::default();
		for n in 25..=49 {
			let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../../b50/player/quick_{n:04}.r3s"));
			let Ok(bytes) = std::fs::read(path) else { continue };
			let save = crate::states::unpack(&bytes).unwrap();
			let (_, mut ram) = save.files.into_iter().find(|(k, _)| k == "eeMemory.bin").unwrap();
			let core = crate::addrs::Addrs::find(&ram).unwrap().core;
			let p = reader.read(&ram, 0x1dc8b0, core, save.field, true, None);
			let (h, b) = layout(&ram, reader.code.unwrap(), 0x1dc8b0).unwrap();
			assert!(decode(&ram, core, h, b, true, None).is_some(), "q{n}");
			if n == 34 {
				assert!(!p.smoke.is_empty());
				assert!(decode(&ram, core, h, b, false, None).unwrap().smoke.is_empty());
				assert_eq!(u32_at(&ram, h + 12), Some(1037));
				ram[b as usize] ^= 1;
				assert!(decode(&ram, core, h, b, true, None).is_none());
				ram[b as usize] ^= 1;
				ram[core as usize + 0x4c] ^= 64;
				assert!(decode(&ram, core, h, b, true, None).is_none());
			}
			if matches!(n, 33 | 34 | 37) {
				assert!(!p.lights.is_empty(), "q{n}");
			}
			if matches!(n, 40 | 42..=46) {
				assert!(p.lights.is_empty(), "q{n}");
			}
		}
	}
}
