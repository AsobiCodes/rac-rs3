//! [b22 X, R3-18] Level moby classes drawn with the textures of the LEVEL FILE instead of the GS copy (R&C2 build 54, `rac2/scene.rs`
//! `LevelTex`).
//! The level file says what each slot draws: this module keeps, per level, the core offset of every textured AD slot of the
//! level classes (-> class-local texture index), each class's 16 remap bytes and the level's moby textures (`rc2::mobies::FileTex`).
//! A class decoded from RAM this way carries level texture keys (group 1, `texture_key(Moby, n)`) on its faces and no TEX0 list; the
//! retail glow of its lamps / eyes reads the level file's own raw alpha planes (`LevelTex::glow`, glow_moby.rs), so no GS word of it
//! is read at all (no tex_guard / texreq work for it).
//! Switch RAC3_FILETEX=0: every class reads its words from GS memory again (build 21).

use rac_formats::level::{texture_key, Level, Texture, TextureGroup};
use rac_formats::mobies::MobyClass;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// What the level file says each level class draws with.
#[derive(Default)]
pub struct LevelTex {
	/// Core offset of each AD texture slot of the level classes -> the class-local texture index the file holds there.
	pub slots: HashMap<u32, u8>,
	/// Class key (core offset of its header) -> the class's level-table remap bytes; only classes whose every slot has a texture.
	pub remap: HashMap<u32, [u8; 16]>,
	/// The level's moby textures by face key (`texture_key(Moby, n)`).
	pub tex: HashMap<u32, Texture>,
	/// The raw palette alpha planes of the moby textures that hold a texel above 0x80 (`Level::glow_alphas`) with their size, by
	/// face key: the retail glow of lamps / eyes of level classes (glow_moby.rs) reads them here instead of from GS memory.
	pub glow: HashMap<u32, (u32, u32, Arc<Vec<u8>>)>,
}

static LEVEL_TEX: Mutex<Vec<(usize, Arc<LevelTex>)>> = Mutex::new(Vec::new());

/// RAC3_FILETEX=0 reads every RAM class's textures from GS memory again (build 21).
pub fn on() -> bool {
	static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	*ON.get_or_init(|| std::env::var_os("RAC3_FILETEX").is_none_or(|v| v != "0"))
}

/// The level's file textures (None until `register` ran for it, or switched off).
pub fn level(id: u64) -> Option<Arc<LevelTex>> {
	if !on() {
		return None;
	}
	LEVEL_TEX.lock().ok()?.iter().find(|k| k.0 as u64 == id).map(|k| k.1.clone())
}

/// A TEX0 in one of the alpha-plane formats (PSMT8H, PSMT4HL, PSMT4HH): textures the game loads at run time and keeps parked for
/// good (R&C2: Ratchet's armor, the weapons). A level class re-pointed at one is not drawn from the level file.
pub fn parked_format(tex0: u64) -> bool {
	matches!(tex0 >> 20 & 0x3f, 0x1b | 0x24 | 0x2c)
}

/// Fills `LEVEL_TEX` for level `l` (world.rs `from_level`); `textures` = every texture of the level by key.
pub fn register(l: &Level, textures: &HashMap<u32, Texture>) {
	if !on() {
		return;
	}
	let mut lt = LevelTex::default();
	let moby = |i: u32| texture_key(TextureGroup::Moby, i);
	let (mut classes, mut bad) = (0, 0);
	let Ok(table) = l.table(0x18, 32) else { return };
	for e in table {
		let (off, _cid) = (u32::from_le_bytes(e[0..4].try_into().unwrap()), u32::from_le_bytes(e[4..8].try_into().unwrap()));
		if off == 0 || lt.remap.contains_key(&off) {
			continue;
		}
		classes += 1;
		let remap: &[u8] = &e[0x10..0x20];
		let ok = |i: u32| remap.get(i as usize).is_some_and(|&r| r != 0xff && textures.contains_key(&moby(r as u32)));
		let slots = l.block(off as usize).ok().and_then(|b| rac_formats::rc2::mobies::file_slots(b).ok());
		match slots.filter(|s| s.iter().all(|&(_, i)| i < 16 && ok(i))) {
			Some(s) => {
				lt.slots.extend(s.into_iter().map(|(at, i)| (off + at, i as u8)));
				lt.remap.insert(off, remap.try_into().unwrap());
			}
			None => bad += 1,
		}
	}
	lt.tex = textures.iter().filter(|(k, _)| (*k & rac_formats::mobies::KEY_MASK) >> 16 == 1).map(|(k, t)| (*k, Texture { w: t.w, h: t.h, rgba: t.rgba.clone() })).collect();
	if let Ok(v) = l.glow_alphas(TextureGroup::Moby) {
		for (i, a) in v.into_iter().enumerate() {
			if let (Some(a), Some(t)) = (a, lt.tex.get(&moby(i as u32))) {
				if a.len() == t.rgba.len() {
					lt.glow.insert(moby(i as u32), (t.w as u32, t.h as u32, Arc::new(a)));
				}
			}
		}
	}
	eprintln!("rac3: level {}: {} of {classes} level classes have every texture slot in the level file ({} slots, {bad} without), {} moby textures ({} with glow)", l.id, lt.remap.len(), lt.slots.len(), lt.tex.len(), lt.glow.len());
	if let Ok(mut k) = LEVEL_TEX.lock() {
		k.retain(|e| e.0 != l.id);
		k.push((l.id, Arc::new(lt)));
	}
}

/// Why a unit is not drawn from the level file (the caller reads its TEX0 words as before).
#[derive(Debug, PartialEq)]
pub enum No {
	/// Not a level class of this level (boot data, run-time blocks, the hero).
	NotLevel,
	/// A slot word is in an alpha-plane format (`parked_format`).
	Parked,
	/// The decode refused (a slot that is not the level file's).
	Slot(String),
}

// Marcadia transport 0x191f has a flat two-triangle packet. The game writes a
// dummy TEX0 over its untextured slot. Reserve a local marker only if the
// remap has room and no real texture references it.
const DUMMY: u64 = 0x8000_0004_cc00_7ffb;
fn flat_marker(remap: &mut [u8; 16]) -> Option<(u32, u32)> {
	let i = remap.iter().position(|&x| x == 0xff)?;
	let marker = (0..255u8).rev().find(|x| !remap.contains(x))?;
	remap[i] = marker;
	Some((i as u32, texture_key(TextureGroup::Moby, marker as u32)))
}

#[test]
fn flat_marker_preserves_real_slots() {
	let mut r = [254; 16];
	assert_eq!(flat_marker(&mut r), None);
	r[5] = 255;
	assert_eq!(flat_marker(&mut r), Some((5, texture_key(TextureGroup::Moby, 253))));
	assert_eq!(r[0], 254);
}

/// Unit `unit` (class header or part, `moby_parts`) decoded with the level file's textures.
pub fn decode(ram: &[u8], unit: u32, core: u32, lt: &LevelTex) -> Result<MobyClass, No> {
	let (hdr, _) = crate::moby_parts::split(unit);
	let remap = hdr.checked_sub(core).and_then(|k| lt.remap.get(&k)).ok_or(No::NotLevel)?;
	let part = crate::moby_parts::range(ram, unit);
	let words = rac_formats::rc2::mobies::tex0_words(ram, hdr as usize, part).map_err(|e| No::Slot(e.to_string()))?;
	if words.iter().any(|&(_, t)| parked_format(t)) {
		return Err(No::Parked);
	}
	let mut remap = *remap;
	let local = |at: u32| lt.slots.get(&at.wrapping_sub(core)).map(|&i| i as u32);
	let dummy = words.iter().any(|&(a, t)| t == DUMMY && local(a).is_none());
	let flat = if dummy { flat_marker(&mut remap) } else { None };
	let slot = |at: usize| local(at as u32).or_else(|| {
		let (index, _) = flat?;
		words.contains(&(at as u32, DUMMY)).then_some(index)
	});
	if part.is_none() {
		crate::metal::scan(ram, hdr);
	}
	let file = rac_formats::rc2::mobies::FileTex { slot: &slot, remap: &remap };
	let mut class = rac_formats::rc2::mobies::moby_class_ram_file(ram, hdr as usize, hdr, part, &file).map_err(|e| No::Slot(e.to_string()))?;
	if let Some((_, marker)) = flat {
		for (key, _) in &mut class.mesh.faces {
			if *key & rac_formats::mobies::KEY_MASK == marker {
				*key = (*key & !0xffff) | rac_formats::mobies::FLAT_SLOT;
			}
		}
	}
	Ok(class)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_alpha_plane_formats_are_parked() {
		// PSMT8 (0x13) is the VRAM ring's format, PSMT8H 0x1b / PSMT4HL 0x24 / PSMT4HH 0x2c are the run-time textures.
		assert!(!parked_format(0x8005_c3a5_1130_7346));
		assert!(parked_format(0x8005_c3a5_11b0_7346));
		assert!(parked_format(0x24 << 20));
		assert!(parked_format(0x2c << 20));
		assert!(!parked_format(0));
	}

	#[test]
	fn a_unit_outside_the_level_table_is_not_a_level_class() {
		let lt = LevelTex::default();
		assert_eq!(decode(&[0u8; 64], 0x10, 0x20, &lt).err(), Some(No::NotLevel), "header below the core");
		assert_eq!(decode(&[0u8; 64], 0x30, 0x20, &lt).err(), Some(No::NotLevel), "no such class key");
	}
}
