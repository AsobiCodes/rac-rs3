//! [R3W15] The blend modes of R&C3's tie materials.
//!
//! A tie class's material record is five A+D quadwords (80 bytes). On R&C3 the fifth is the GS ALPHA register (R&C1 / R&C2:
//! MIPTBP2): low word at +0x40, FIX byte at +0x44, register id 0x42 at +0x48 [C: disc census of all 34 levels, 8752 materials,
//! `world::tests::tie_material_census`; the frame's DMA list in RAM pairs each material's packets with that ALPHA]:
//! 0x44 (7872) blended by the texel alpha, the R&C1 / R&C2 rule the engine's tie pipeline draws;
//! 0x20 (733) Cs: opaque whatever the texel alpha says (it only lands in the frame's alpha byte);
//! 0x58 (141) Cs * Ad + Cd: a gloss layer added with the frame alpha under it as its weight;
//! 0x68 (6) Cs * FIX + Cd: a glow added with a fixed weight (levels 1, 14, 32).
//! The decoded tie meshes hold faces of the 0x44 and 0x20 materials only [C `tests::split_census`, levels 1, 14, 21: no face key
//! names the texture of a 0x58 / 0x68 material]: the game draws the gloss and glow layers in a pass of their own, which the
//! native picture draws separately (tie_gloss.rs). A texture shared by an opaque and a blended class gets two versions.

use rac_formats::bytes::R;
use rac_formats::level::{texture_key, Level, Texture, TextureGroup};
use rac_formats::shrubs::MATERIAL_BITS;
use std::collections::HashMap;

const OPAQUE: u32 = 0x20;
pub(super) const OVER: u32 = 0x44;
pub(super) const GLOSS: u32 = 0x58;

/// The texture keys a class draws opaque and never blended: their alpha is no coverage.
pub fn closed(classes: &Classes, class: u32) -> Vec<u32> {
	let mats = classes.get(&class).map_or(&[][..], Vec::as_slice);
	mats.iter().filter(|m| m.alpha == OPAQUE && !mats.iter().any(|o| o.texture == m.texture && o.alpha == OVER)).map(|m| texture_key(TextureGroup::Tie, m.texture as u32)).collect()
}

/// One material of a tie class: the level's tie texture index, the ALPHA register's low word and its FIX byte.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Material {
	pub texture: u8,
	pub alpha: u32,
	pub fix: u8,
}

/// Tie class id -> its materials.
pub type Classes = HashMap<u32, Vec<Material>>;

/// The materials of every tie class of the level.
pub fn classes(l: &Level) -> R<Classes> {
	let mut out = Classes::new();
	for e in l.table(0x20, 32)? {
		let (start, class) = (u32_le(e, 0) as usize, u32_le(e, 4));
		out.insert(class, materials(l.block(start)?, &e[16..32]));
	}
	Ok(out)
}

fn u32_le(b: &[u8], o: usize) -> u32 {
	b.get(o..o + 4).map_or(0, |x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]))
}

/// The materials of a class block (R&C2-family header: material count byte +0xf, records' offset u32 +0x1c); `remap`: the class
/// table entry's texture indices by material. A record without the ALPHA register id counts as blended (the engine's rule).
fn materials(data: &[u8], remap: &[u8]) -> Vec<Material> {
	let (n, at) = (data.get(0xf).copied().unwrap_or(0) as usize, u32_le(data, 0x1c) as usize);
	(0..n.min(remap.len()))
		.map_while(|k| data.get(at + k * 80..at + k * 80 + 80).map(|r| (k, r)))
		.map(|(k, r)| Material { texture: remap[k], alpha: if u32_le(r, 0x48) == 0x42 { u32_le(r, 0x40) } else { OVER }, fix: r[0x44] })
		.collect()
}

/// Which base textures are safe to change in place, and which need a separate opaque copy?
/// A class remap can name a slot that did not decode, so these sets come from the materials.
fn texture_sets(classes: &Classes) -> (Vec<u8>, Vec<u8>) {
	let mut usage = [(false, false); 256];
	for m in classes.values().flatten() {
		let e = &mut usage[m.texture as usize];
		e.0 |= m.alpha == OPAQUE;
		e.1 |= m.alpha == OVER;
	}
	(0..=u8::MAX).filter(|&t| usage[t as usize].0).partition(|&t| !usage[t as usize].1)
}

/// A shared texel's alpha is transparency on a 0x44 draw but the reflection weight on
/// a 0x20 + 0x58 draw. Keep the original key for the blended material and for gathering
/// the reflection passes. Give opaque users their own slot after that gather.
#[derive(Default)]
pub struct Split {
	by_class: HashMap<u32, HashMap<u32, u32>>,
	// Authored base keys, before any opaque aliases replace the mesh keys.
	gloss: HashMap<u32, Vec<u32>>,
}

impl Split {
	pub fn prepare(textures: &mut HashMap<u32, Texture>, classes: &Classes) -> Self {
		let mut split = Self::default();
		let key = |t: u8| texture_key(TextureGroup::Tie, t as u32);
		// Reserve even missing textures. A face referencing one must never pick up
		// a different material's opaque copy. Bits 8..15 carry the mip bias.
		let mut reserved = [false; 256];
		for m in classes.values().flatten() {
			reserved[m.texture as usize] = true;
		}
		let (opaque, shared) = texture_sets(classes);
		for t in shared {
			// Face keys lack a material index. Ambiguous users neither switch
			// material nor consume the last slot needed by an unambiguous user.
			let owners: Vec<u32> = classes.iter().filter_map(|(&class, mats)| {
				let uses = |alpha| mats.iter().any(|m| m.texture == t && m.alpha == alpha);
				(uses(OPAQUE) && !uses(OVER)).then_some(class)
			}).collect();
			eprintln!("rac3: tie texture {t} is drawn opaque and blended; opaque only in {owners:?}; users {:?}", classes.iter().filter(|c| c.1.iter().any(|m| m.texture == t)).collect::<Vec<_>>());
			if owners.is_empty() {
				continue;
			}
			let Some(src) = textures.get(&key(t)) else { continue };
			let Some(alias) = (0..255).rev().filter(|&i| !reserved[i as usize]).map(key).find(|k| !textures.contains_key(k)) else { break };
			eprintln!("rac3: tie texture {t}: opaque copy {alias:x} for the classes {owners:?}, alpha {:?}", src.rgba.iter().map(|c| c[3]).min().zip(src.rgba.iter().map(|c| c[3]).max()));
			let mut tex = Texture { w: src.w, h: src.h, rgba: src.rgba.clone() };
			tex.rgba.iter_mut().for_each(|c| c[3] = 255);
			textures.insert(alias, tex);
			for class in owners {
				split.by_class.entry(class).or_default().insert(key(t), alias);
			}
		}
		// 0x58 reads the frame alpha left by 0x20. A shared key is safe
		// only if the corresponding opaque alias could actually be made.
		for (&class, mats) in classes {
			if !mats.last().is_some_and(|m| m.alpha == GLOSS) { continue; }
			for m in mats.iter().filter(|m| m.alpha == OPAQUE) {
				let base = key(m.texture);
				if opaque.contains(&m.texture) || split.alias(class, base).is_some() {
					split.gloss.entry(class).or_default().push(base);
				}
			}
		}
		split
	}

	pub fn contains(&self, class: u32) -> bool {
		self.by_class.contains_key(&class)
	}

	pub fn gloss_bases(&self, class: u32) -> &[u32] {
		self.gloss.get(&class).map_or(&[], Vec::as_slice)
	}

	pub fn has_gloss(&self) -> bool {
		!self.gloss.is_empty()
	}

	/// Shared by the gloss pass and base draw. The caller supplies the original
	/// face key, before the base draw switches to the opaque texture.
	pub fn alias(&self, class: u32, key: u32) -> Option<u32> {
		self.by_class.get(&class)?.get(&(key & !MATERIAL_BITS)).copied()
	}

	pub fn apply(&self, class: u32, faces: &mut [(u32, [u32; 3])]) {
		if !self.contains(class) {
			return;
		}
		for (key, _) in faces {
			if let Some(alias) = self.alias(class, *key) {
				*key = (*key & MATERIAL_BITS) | alias;
			}
		}
	}
}

/// [b19 F, review 18 B n6] The keys of every tie texture `opaque` makes opaque (present in `textures`): a texture pack keeps their
/// original (texpack.rs `prepare`), also those already at alpha 255, whose pack image could bring soft alpha edges back.
pub fn opaque_keys(textures: &HashMap<u32, Texture>, classes: &Classes) -> Vec<u32> {
	texture_sets(classes).0.into_iter().map(|t| texture_key(TextureGroup::Tie, t as u32)).filter(|k| textures.contains_key(k)).collect()
}

/// Opaque texels for the textures of the 0x20 materials. Returns (textures made opaque, textures with users of both kinds).
pub fn opaque(textures: &mut HashMap<u32, Texture>, classes: &Classes) -> (usize, usize) {
	let (set, mixed) = texture_sets(classes);
	for &t in &set {
		if let Some(x) = textures.get_mut(&texture_key(TextureGroup::Tie, t as u32)) {
			x.rgba.iter_mut().for_each(|c| c[3] = 255);
		}
	}
	(set.len(), mixed.len())
}

#[cfg(test)]
mod tests {
	use super::*;

	/// Find-out: per level of RC3_LEVELS (env RC3_ISO), do the decoded tie meshes hold faces of the added materials (0x58 / 0x68)?
	#[test]
	#[ignore]
	fn split_census() {
		let iso = std::env::var("RC3_ISO").expect("RC3_ISO");
		for id in std::env::var("RC3_LEVELS").expect("RC3_LEVELS").split(',').filter_map(|x| x.parse::<usize>().ok()) {
			let l = rac_formats::rc3::level::load_level(&iso, id).unwrap();
			let modes = classes(&l).unwrap();
			let placed = rac_formats::rc2::ties::lit_placements(&l, &[]).unwrap();
			let cls: Vec<u32> = rac_formats::rc2::gameplay::tie_placements(&l.gameplay).unwrap().iter().map(|p| p.0).collect();
			let (mut ties, mut faces, mut far, mut shown) = (0, 0, 0, 0);
			for (t, c) in placed.iter().zip(&cls).filter_map(|(t, c)| Some((t.as_ref()?, modes.get(c)?))) {
				let added: Vec<u8> = c.iter().filter(|m| m.alpha != OPAQUE && m.alpha != OVER).map(|m| m.texture).filter(|&x| c.iter().filter(|m| m.texture == x).all(|m| m.alpha != OPAQUE && m.alpha != OVER)).collect();
				ties += !added.is_empty() as usize;
				faces += t.lods[0].faces.iter().filter(|f| added.contains(&(f.0 as u8))).count();
				if !added.is_empty() {
					far += t.lods[1..].iter().map(|l| l.faces.iter().filter(|f| added.contains(&(f.0 as u8))).count()).sum::<usize>();
				}
			}
			for e in l.table(0x20, 32).unwrap() {
				let (start, class) = (u32_le(e, 0) as usize, u32_le(e, 4));
				let d = l.block(start).unwrap();
				if modes[&class].iter().any(|m| m.alpha != OPAQUE && m.alpha != OVER) && shown < 6 {
					shown += 1;
					let w: Vec<String> = (0..0x1c).map(|k| format!("{:x}", u32_le(d, k * 4))).collect();
					eprintln!("class {class}: header {} | entry {:02x?} | modes {:x?}", w.join(" "), &e[8..32], modes[&class].iter().map(|m| (m.texture, m.alpha, m.fix)).collect::<Vec<_>>());
				}
			}
			eprintln!("level {id}: faces of the added materials in LOD 1 / 2 meshes: {far}");
			eprintln!("level {id}: {} classes, {} placed ties of classes with added materials, {faces} faces of those materials in their meshes", modes.len(), ties);
		}
	}

	fn mat(texture: u8, alpha: u32) -> Material {
		Material { texture, alpha, fix: 0x40 }
	}

	/// A class block with the header's count and offset and `n` records whose fifth quadword is ALPHA.
	#[test]
	fn materials_read_the_fifth_quadword() {
		let mut d = vec![0u8; 0x40 + 3 * 80];
		d[0xf] = 3;
		d[0x1c] = 0x40;
		for (k, (a, fix, reg)) in [(0x44u32, 0x80u8, 0x42u32), (0x68, 0x59, 0x42), (0x1234, 7, 0x36)].into_iter().enumerate() {
			let r = 0x40 + k * 80;
			d[r + 0x40..r + 0x44].copy_from_slice(&a.to_le_bytes());
			d[r + 0x44] = fix;
			d[r + 0x48..r + 0x4c].copy_from_slice(&reg.to_le_bytes());
		}
		let m = materials(&d, &[9, 4, 2, 0]);
		assert_eq!(m, vec![Material { texture: 9, alpha: 0x44, fix: 0x80 }, Material { texture: 4, alpha: 0x68, fix: 0x59 }, Material { texture: 2, alpha: OVER, fix: 7 }]);
		d[0xf] = 9; // more records than the block holds: the ones that are there
		assert_eq!(materials(&d, &[0; 16]).len(), 3);
	}

	#[test]
	fn undecidable_materials_leave_the_last_spare_slot_free() {
		let classes = Classes::from([
			(1, vec![mat(1, OVER), mat(1, OPAQUE), mat(2, OPAQUE)]),
			(2, vec![mat(2, OVER), mat(254, OVER)]),
		]);
		let key = |t| texture_key(TextureGroup::Tie, t);
		// Slots 0..252 are occupied. 254 is named by a draw but missing its
		// texture, so only 253 can safely hold an opaque copy.
		let mut textures: HashMap<_, _> = (0..253).map(|t| (key(t), Texture { w: 1, h: 1, rgba: vec![[1, 2, 3, 0]] })).collect();
		let split = Split::prepare(&mut textures, &classes);
		assert_eq!(split.alias(1, key(1)), None);
		assert_eq!(split.alias(1, key(2)), Some(key(253)));
		assert_eq!(split.alias(2, key(2)), None);
		assert!(!textures.contains_key(&key(254)));
	}

	#[test]
	fn mixed_materials_keep_their_own_alpha_and_mip_bias() {
		let classes = Classes::from([(1, vec![mat(3, OPAQUE), mat(5, OVER), mat(7, OPAQUE)]), (2, vec![mat(5, OPAQUE), mat(5, OVER), mat(7, OVER), mat(8, 0x58)])]);
		assert_eq!(texture_sets(&classes), (vec![3], vec![5, 7]));
		let tex = || Texture { w: 1, h: 1, rgba: vec![[1, 2, 3, 0]] };
		let key = |t: u32| texture_key(TextureGroup::Tie, t);
		let mut textures = HashMap::from([(key(3), tex()), (key(5), tex()), (texture_key(TextureGroup::Shrub, 3), tex())]);
		assert_eq!(opaque(&mut textures, &classes), (1, 2));
		assert_eq!(textures[&key(3)].rgba[0], [1, 2, 3, 255]);
		assert_eq!(textures[&key(5)].rgba[0][3], 0);
		assert_eq!(textures[&texture_key(TextureGroup::Shrub, 3)].rgba[0][3], 0);
		textures.insert(key(7), tex());
		let split = Split::prepare(&mut textures, &classes);
		let flags = (3 << rac_formats::shrubs::WRAP_SHIFT) | (0x52 << rac_formats::shrubs::K_LO_SHIFT);
		let orig = [(key(7) | flags, [0; 3]), (key(5), [0; 3])];
		let mut faces = orig;
		split.apply(2, &mut faces);
		assert_eq!(faces, orig);
		split.apply(1, &mut faces);
		assert_eq!(faces[1], orig[1]);
		assert_eq!(faces[0].0 & rac_formats::shrubs::MATERIAL_BITS, flags);
		assert_eq!(textures[&(faces[0].0 & !flags)].rgba[0], [1, 2, 3, 255]);
		assert_eq!(textures[&key(7)].rgba[0][3], 0);
	}
}
