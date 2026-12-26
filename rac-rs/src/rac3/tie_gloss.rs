//! [b14 G] R&C3's tie gloss / glow layers (tie materials with GS ALPHA 0x58 / 0x68, tie_modes.rs). A class whose last material
//! is such a layer has its flagged packets drawn again (formats tie_layer.rs) with that material. 0x58 = Cs * Ad + Cd (Ad = the
//! frame alpha the base draw left = the base texel's RAW alpha, so the weight is that alpha / 0x80, up to 2x), 0x68 = Cs * FIX
//! + Cd. Cs = the layer texel x the constant vertex colour 0xff (>> 7, capped).
//! Drawn with the base uvs the layer tiles ~23x too often: the bright yellow speckle
//! lattice on level 22's cables where the PS2 shows a smooth faint orange shine.
//! [b18 G4] The ST source is decoded: a per-frame reflection map of the vertex normals (formats
//! tie_layer.rs `normals`, generator A / B). Each layer face goes to the engine with its base uv, world normal and instance
//! origin (`GlossVert`); the engine's layer pass (retail_glow_layer.rs) computes the ST, samples the weight texture (the base
//! texel's raw alpha, or FIX) at the base uv and the layer texture at the ST. Generator B's scale is not checked against RAM
//! [I], so only generator-A faces are drawn (`DRAW_B`).

use rac_engine::viewer::retail_glow::{GlossLayer, GlossVert, GlowRun};
use rac_formats::level::{texture_key, Level, Texture, TextureGroup};
use rac_formats::shrubs::{MATERIAL_BITS, WRAP_SHIFT};
use rac_formats::ties::layer::{raw_alpha_mips, tie_layer, TieLayer, GEN_A, GEN_B};
use rac_formats::ties::LitTie;
use std::collections::{BTreeMap, HashMap, HashSet};

use crate::tie_modes::GLOSS;

/// [b18 G4] Generator-B faces are drawn too (their scale 0.48 / -0.48 is [I], not checked against RAM).
const DRAW_B: bool = false;

/// The added colour of one texel (the CPU twin of the engine's `fs_gloss`): `base_a` = the base texel's raw alpha (the frame alpha Ad, 0x80 = 1.0), `layer` = the layer
/// texel. No DATE: every base alpha weighs (0x58), FIX weighs every texel (0x68); the GS clamps each channel at 255.
#[cfg(test)]
fn added(base_a: u8, layer: [u8; 4], alpha: u32, fix: u8) -> [u8; 4] {
	let w = if alpha == GLOSS { base_a as u32 } else { fix as u32 };
	let ch = |v: u8| (((v as u32 * 0xff) >> 7).min(255) * w >> 7).min(255) as u8;
	[ch(layer[0]), ch(layer[1]), ch(layer[2]), 0]
}

/// Force all layers on for diagnostics. By default only opaque bases use 0x58 gloss.
fn drawn() -> bool {
	static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	*ON.get_or_init(|| drawn_with(std::env::var("RAC3_TIE_GLOSS").ok().as_deref()))
}

/// The gate of `drawn` on the variable's value (pure; review 17 B m5).
fn drawn_with(v: Option<&str>) -> bool {
	v.is_some_and(|v| v.trim() == "1")
}

/// The layers of the level's tie classes by class id.
fn layers(l: &Level, table: &[&[u8]]) -> HashMap<u32, TieLayer> {
	let mut out = HashMap::new();
	for e in table {
		let (start, class) = (u32::from_le_bytes([e[0], e[1], e[2], e[3]]) as usize, u32::from_le_bytes([e[4], e[5], e[6], e[7]]));
		match l.block(start).and_then(|d| tie_layer(l.game, d, &e[16..32])) {
			Ok(Some(x)) => {
				out.insert(class, x);
			}
			Ok(None) => {}
			Err(err) => eprintln!("rac3: level {}: tie class {class} layer: {err}", l.id),
		}
	}
	out
}

/// The level's tie layer runs (`GlowRun::layer`), one per (base texture and wrap, layer). `ties` = the placed ties in record
/// order (tiecol.rs `placed`: the records of known classes), `textures` = the level's decoded pictures.
pub(crate) fn runs(l: &Level, ties: &[LitTie], textures: &HashMap<u32, Texture>, split: &crate::tie_modes::Split) -> Vec<GlowRun> {
	if !drawn() && (!split.has_gloss() || std::env::var_os("RAC3_TIE_GLOSS").is_some()) {
		return Vec::new();
	}
	let table: Vec<&[u8]> = match l.table(0x20, 32) {
		Ok(t) => t.into_iter().filter(|e| e.len() >= 32).collect(),
		Err(e) => {
			eprintln!("rac3: level {}: tie layers: {e}", l.id);
			return Vec::new();
		}
	};
	let mut layers = layers(l, &table);
	if !drawn() {
		layers.retain(|&class, layer| layer.alpha == GLOSS && !split.gloss_bases(class).is_empty());
	}
	if layers.is_empty() {
		return Vec::new();
	}
	let classes: Vec<(u32, [f32; 16])> = match rac_formats::rc2::gameplay::tie_placements(&l.gameplay) {
		Ok(p) => p,
		Err(e) => {
			eprintln!("rac3: level {}: tie layers: {e}", l.id);
			return Vec::new();
		}
	};
	let known: HashSet<u32> = table.iter().map(|e| u32::from_le_bytes([e[4], e[5], e[6], e[7]])).collect();
	let mut raw: HashMap<u32, Vec<Level8>> = match raw_alpha_mips(l, TextureGroup::Tie) {
		Ok(v) => v.into_iter().enumerate().filter_map(|(i, a)| Some((texture_key(TextureGroup::Tie, i as u32), a?))).collect(),
		Err(e) => {
			eprintln!("rac3: level {}: tie layers: raw alphas: {e}", l.id);
			return Vec::new();
		}
	};
	// Pictures whose new page has the layer in its colour already (own_places.rs) get no second one.
	let had = crate::own_places::tone(l.id as usize);
	raw.retain(|key, _| !had.iter().any(|h| h.0 == *key));
	// The layer pictures' authored levels 1.. (the PS2 reads the layer at the base's GS level too; b19 G).
	let chains: HashMap<u32, Vec<Vec<[u8; 4]>>> = match l.mip_chains(TextureGroup::Tie) {
		Ok(v) => v.into_iter().enumerate().filter_map(|(i, c)| Some((texture_key(TextureGroup::Tie, i as u32), c?.into_iter().skip(1).map(|t| t.rgba).collect()))).collect(),
		Err(e) => {
			eprintln!("rac3: level {}: tie layers: mip chains: {e}", l.id);
			HashMap::new()
		}
	};
	let placed = classes.into_iter().filter(|c| known.contains(&c.0)).zip(ties);
	let out = gather(placed, &layers, &raw, &chains, textures, (!drawn()).then_some(split));
	eprintln!("rac3: level {}: tie layers: {} classes, {} runs, {} faces", l.id, layers.len(), out.len(), out.iter().filter_map(|r| r.layer.as_ref()).map(|g| g.verts.len() / 3).sum::<usize>());
	out
}

/// The TEX1 K of a tie face key in mip units (raw signed 12 bits / 16; the key carries the base material's K, which the probes show
/// the layer pass shares: TEX1 0xff7700000128 on both writes of b19 run g19_px4 [C]); 0 without one.
fn face_k(key: u32) -> f32 {
	let k = rac_formats::shrubs::key_k(key).unwrap_or(0) as i32;
	(if k >= 2048 { k - 4096 } else { k }) as f32 / 16.0
}

/// The world normal of the object normal `n` under the placement `m`
/// unit length; None for a zero normal (no layer block).
fn world_normal(m: &[f32; 16], n: [f32; 3]) -> Option<[f32; 3]> {
	let w: [f32; 3] = std::array::from_fn(|r| m[r] * n[0] + m[4 + r] * n[1] + m[8 + r] * n[2]);
	let l = (w[0] * w[0] + w[1] * w[1] + w[2] * w[2]).sqrt();
	(l > 1e-6 && l.is_finite()).then(|| w.map(|c| c / l))
}

/// One authored level of a texture's raw alphas: (width, height, alphas).
type Level8 = (usize, usize, Vec<u8>);

/// The weight texture of a layer (`GlossLayer` doc) and its levels 1..: 0x58 = the base texture's raw alphas per authored level
/// (the frame alpha the base draw leaves at the level the GS reads it), 0x68 = FIX in one texel.
fn weight(raw: &[Level8], alpha: u32, fix: u8) -> (u32, u32, Vec<[u8; 4]>, Vec<Vec<[u8; 4]>>) {
	let px = |a: &[u8]| a.iter().map(|&a| [0, 0, 0, a]).collect::<Vec<_>>();
	match raw.first() {
		Some((w, h, a)) if alpha == GLOSS => (*w as u32, *h as u32, px(a), raw[1..].iter().map(|m| px(&m.2)).collect()),
		_ => (1, 1, vec![[0, 0, 0, fix]], Vec::new()),
	}
}

/// The runs of `placed` (class id and placement, its placed tie): each layer face of a drawn generator, one run per (base
/// texture and wrap, layer) with its weight and layer textures. The diagnostic
/// override passes None to keep all eligible layer faces.
fn gather<'a>(placed: impl Iterator<Item = ((u32, [f32; 16]), &'a LitTie)>, layers: &HashMap<u32, TieLayer>, raw: &HashMap<u32, Vec<Level8>>, chains: &HashMap<u32, Vec<Vec<[u8; 4]>>>, textures: &HashMap<u32, Texture>, automatic: Option<&crate::tie_modes::Split>) -> Vec<GlowRun> {
	let mut runs: BTreeMap<(u32, u8, u32, u8, [bool; 2]), GlowRun> = BTreeMap::new();
	for ((class, mat), tie) in placed {
		let (Some(layer), m) = (layers.get(&class), &tie.lods[0]) else { continue };
		if m.faces.len() != layer.mesh_faces || layer.normals.len() != m.positions.len() {
			continue;
		}
		let Some(lt) = textures.get(&texture_key(TextureGroup::Tie, layer.texture as u32)).filter(|t| t.w * t.h > 0 && t.rgba.len() == t.w * t.h) else { continue };
		for (&fi, &kind) in layer.faces.iter().zip(&layer.gens) {
			if !(kind == GEN_A || (DRAW_B && kind == GEN_B)) {
				continue;
			}
			let Some(&(key, f)) = m.faces.get(fi) else { continue };
			// A class can have several materials in the very same layer packet.
			let base = key & !MATERIAL_BITS;
			if automatic.is_some_and(|split| !split.gloss_bases(class).contains(&base)) {
				continue;
			}
			let wrap = key >> WRAP_SHIFT & 3;
			let (Some(a), Some(bt)) = (raw.get(&base), textures.get(&base)) else { continue };
			if a.first().is_none_or(|a0| a0.2.len() != bt.w * bt.h || a0.2.is_empty()) || f.iter().any(|&i| i as usize >= m.positions.len() || i as usize >= m.uvs.len()) {
				continue;
			}
			let Some(ns) = f.iter().map(|&i| world_normal(&mat, layer.normals[i as usize])).collect::<Option<Vec<_>>>() else { continue };
			let lkey = texture_key(TextureGroup::Tie, layer.texture as u32);
			let run = runs.entry((base | wrap << WRAP_SHIFT, layer.texture, layer.alpha, layer.fix, layer.clamp)).or_insert_with(|| {
				let (w, h, rgba, weight_mips) = weight(a, layer.alpha, layer.fix);
				let mips = chains.get(&lkey).cloned().unwrap_or_default();
				let gloss = GlossLayer { w: lt.w as u32, h: lt.h as u32, rgba: lt.rgba.clone(), clamp: layer.clamp, verts: Vec::new(), weight_mips, mips };
				GlowRun { w, h, rgba, clamp: [wrap & 1 != 0, wrap & 2 != 0], verts: Vec::new(), layer: Some(gloss), ties: Vec::new() }
			});
			let g = run.layer.as_ref().expect("layer run");
			let km = [face_k(key), g.weight_mips.len() as f32, g.mips.len() as f32, 0.0];
			let o = [mat[12], mat[13], mat[14], if kind == GEN_B { 1.0 } else { 0.0 }];
			let verts = &mut run.layer.as_mut().expect("layer run").verts;
			verts.extend(f.iter().zip(ns).map(|(&i, n)| GlossVert { pos: m.positions[i as usize], uv: m.uvs[i as usize], n, o, km }));
		}
	}
	// A layer that adds nothing anywhere (weight 0 everywhere, or a black layer texture) is not drawn.
	runs.into_values().filter(|r| r.rgba.iter().any(|c| c[3] != 0) && r.layer.as_ref().is_some_and(|g| g.rgba.iter().any(|c| c[0] | c[1] | c[2] != 0))).collect()
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::tie_modes;

	#[test]
	fn automatic_gloss_is_limited_to_the_split_faces_of_a_layer() {
		use rac_formats::mesh::Mesh;
		use rac_formats::ties::TieCull;
		let material = |texture, alpha| tie_modes::Material { texture, alpha, fix: 0x80 };
		let classes = tie_modes::Classes::from([
			(1, vec![material(3, 0x20), material(4, 0x44), material(5, GLOSS)]),
			(2, vec![material(3, 0x44)]),
		]);
		let key = |t| texture_key(TextureGroup::Tie, t);
		let tex = || Texture { w: 1, h: 1, rgba: vec![[32, 64, 128, 80]] };
		let mut textures = HashMap::from([(key(3), tex()), (key(4), tex()), (key(5), tex())]);
		let split = tie_modes::Split::prepare(&mut textures, &classes);
		let raw = HashMap::from([(key(3), vec![(1, 1, vec![55])]), (key(4), vec![(1, 1, vec![70])])]);
		let layer = TieLayer {
			texture: 5, alpha: GLOSS, fix: 0x80, clamp: [false; 2], faces: vec![0, 1], mesh_faces: 2,
			normals: vec![[0.0, 0.0, 1.0]; 3], gens: vec![GEN_A; 2],
		};
		let layers = HashMap::from([(1, layer)]);
		let mut mesh = Mesh::new(String::new());
		mesh.positions = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
		mesh.uvs = vec![[0.0; 2]; 3];
		mesh.faces = vec![(key(3) | (1 << WRAP_SHIFT), [0, 1, 2]), (key(4), [2, 1, 0])];
		let tie = LitTie {
			lods: [mesh.clone(), mesh.clone(), mesh], morph: Default::default(), slots: Default::default(), cols: Vec::new(),
			cull: TieCull { centre: [0.0; 3], radius: 1.0, dist: 100.0, lod: [1.0; 3], occ: (0, 0) }, closed: Vec::new(), front: Default::default(),
		};
		let mat = std::array::from_fn(|i| if i % 5 == 0 { 1.0 } else { 0.0 });
		let draw = |filter| gather(std::iter::once(((1, mat), &tie)), &layers, &raw, &HashMap::new(), &textures, filter);
		let auto = draw(Some(&split));
		assert_eq!(auto.len(), 1);
		assert_eq!(auto[0].rgba[0][3], 55, "weight comes from the original texture");
		assert_eq!(auto[0].clamp, [true, false]);
		assert_eq!(auto[0].layer.as_ref().unwrap().verts.len(), 3);
		assert_eq!(draw(None).len(), 2, "diagnostic override still draws both materials");
	}

	/// Gloss: the base alpha weighs the layer at EVERY base alpha (no DATE; 0x40 = half, 0x80 = once, 0xff = about twice,
	/// clamped); glow: FIX weighs it; the layer texel is doubled by the vertex colour 0xff and capped.
	#[test]
	fn added_weighs_every_base_alpha_without_a_date_test() {
		let px = [0x40, 0x80, 0x10, 0x99];
		assert_eq!(added(0x40, px, GLOSS, 0), [0x3f, 0x7f, 0x0f, 0]);
		assert_eq!(added(0x7f, px, GLOSS, 0), [0x7e, 0xfd, 0x1e, 0]);
		assert_eq!(added(0x80, px, GLOSS, 0x80), [0x7f, 0xff, 0x1f, 0]);
		assert_eq!(added(0xff, px, GLOSS, 0), [0xfd, 0xff, 0x3d, 0]);
		assert_eq!(added(0x00, px, GLOSS, 0x80), [0; 4]);
		assert_eq!(added(0x00, px, 0x68, 0x80), [0x7f, 0xff, 0x1f, 0]);
		assert_eq!(added(0xff, px, 0x68, 0x80), [0x7f, 0xff, 0x1f, 0]);
		assert_eq!(added(0x10, [0xff; 4], 0x68, 0xff), [0xff, 0xff, 0xff, 0]);
	}

	/// [b17 G2] The probe's level 22 pixel: layer texel (35, 14, 0), base frame alpha 0x24 -> the GS
	/// adds (19, 7, 0); the GS wrote +14 / +5 / 0 (dst 0x24060909 -> 0x80060e17: dither and the filtered texel).
	#[test]
	fn added_matches_the_probed_level_22_pixel() {
		assert_eq!(added(0x24, [35, 14, 0, 128], GLOSS, 0x80), [19, 7, 0, 0]);
	}

	/// Full layer diagnostics require RAC3_TIE_GLOSS=1. Automatic gloss is tested separately.
	#[test]
	fn all_layers_require_the_diagnostic_switch() {
		assert!(drawn_with(Some("1")) && drawn_with(Some(" 1\n")));
		assert!(!drawn_with(None) && !drawn_with(Some("0")) && !drawn_with(Some("")) && !drawn_with(Some("yes")));
		assert_eq!(drawn(), drawn_with(std::env::var("RAC3_TIE_GLOSS").ok().as_deref()));
	}

	/// [b18 G4] Gloss weighs by the base raw alphas at the base size, glow by FIX in one texel.
	#[test]
	fn weight_is_the_raw_alpha_or_fix() {
		let raw: Vec<Level8> = vec![(2, 1, vec![0x10, 0x80]), (1, 1, vec![0x05])];
		assert_eq!(weight(&raw, GLOSS, 0x40), (2, 1, vec![[0, 0, 0, 0x10], [0, 0, 0, 0x80]], vec![vec![[0, 0, 0, 0x05]]]));
		assert_eq!(weight(&raw, 0x68, 0x40), (1, 1, vec![[0, 0, 0, 0x40]], Vec::new()));
		assert_eq!(weight(&[], GLOSS, 0x40), (1, 1, vec![[0, 0, 0, 0x40]], Vec::new()));
	}

	/// [b19 G] The face key's K in mip units: the probe's TEX1 K 0xf77 = -137 / 16; a positive K; none for a non-tie key.
	#[test]
	fn face_k_reads_the_signed_key_k() {
		let key = |k: u32| (2 << 16) | (k & 0xff) << rac_formats::shrubs::K_LO_SHIFT | (k >> 8) << rac_formats::shrubs::K_HI_SHIFT;
		assert_eq!(face_k(key(0xf77)), -137.0 / 16.0);
		assert_eq!(face_k(key(0x020)), 2.0);
		assert_eq!(face_k(5), 0.0);
	}

	/// [b18 G4] The normal turns with the placement's linear part and comes out unit; a zero normal is none.
	#[test]
	fn world_normal_rotates_and_normalises() {
		// 90 degrees about z, scale 2: x -> 2y.
		let m = [0.0, 2.0, 0.0, 0.0, -2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 2.0, 0.0, 5.0, 6.0, 7.0, 1.0];
		let n = world_normal(&m, [1.0, 0.0, 0.0]).unwrap();
		assert!(n[0].abs() < 1e-6 && (n[1] - 1.0).abs() < 1e-6 && n[2].abs() < 1e-6);
		assert_eq!(world_normal(&m, [0.0; 3]), None);
	}

	fn u32_le(b: &[u8], o: usize) -> u32 {
		b.get(o..o + 4).map_or(0, |x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]))
	}

	/// [b17 G] Find-out: each class layer's texture (size, mean and max colour) and the base textures' raw alpha spread (RC3_ISO,
	/// RC3_LEVELS).
	#[test]
	#[ignore]
	fn layer_texture_dump() {
		let iso = std::env::var("RC3_ISO").expect("RC3_ISO");
		for id in std::env::var("RC3_LEVELS").expect("RC3_LEVELS").split(',').filter_map(|x| x.parse::<usize>().ok()) {
			let l = rac_formats::rc3::level::load_level(&iso, id).unwrap();
			let table: Vec<&[u8]> = l.table(0x20, 32).unwrap().into_iter().filter(|e| e.len() >= 32).collect();
			let textures = l.all_textures().unwrap();
			let raw: HashMap<u32, Vec<u8>> = l.raw_alphas(TextureGroup::Tie).unwrap().into_iter().enumerate().filter_map(|(i, a)| Some((texture_key(TextureGroup::Tie, i as u32), a?))).collect();
			let mut ls: Vec<(u32, TieLayer)> = layers(&l, &table).into_iter().collect();
			ls.sort_by_key(|x| x.0);
			for (class, x) in ls {
				let t = textures.get(&texture_key(TextureGroup::Tie, x.texture as u32));
				let stat = t.map(|t| {
					let n = t.rgba.len().max(1) as u64;
					let s = t.rgba.iter().fold([0u64; 4], |a, c| [a[0] + c[0] as u64, a[1] + c[1] as u64, a[2] + c[2] as u64, a[3] + c[3] as u64]);
					let m = t.rgba.iter().fold([0u8; 4], |a, c| [a[0].max(c[0]), a[1].max(c[1]), a[2].max(c[2]), a[3].max(c[3])]);
					format!("{}x{} mean {:?} max {:?}", t.w, t.h, s.map(|v| v / n), m)
				});
				if let (Some(t), Ok(dir)) = (t, std::env::var("RC3_DUMP_DIR")) {
					let px: Vec<u8> = t.rgba.iter().flat_map(|c| *c).collect();
					std::fs::write(format!("{dir}/l{id}_tex{}_{}x{}.rgba", x.texture, t.w, t.h), px).unwrap();
				}
				let ra = raw.get(&texture_key(TextureGroup::Tie, x.texture as u32)).map(|a| (a.iter().min().copied(), a.iter().max().copied()));
				let gens = (x.gens.iter().filter(|&&g| g == GEN_A).count(), x.gens.iter().filter(|&&g| g == GEN_B).count(), x.gens.iter().filter(|&&g| g == 0).count());
				let nz = x.normals.iter().filter(|n| n.iter().any(|&c| c != 0.0)).count();
				eprintln!("L{id} class {class}: layer tex {} alpha {:#x} fix {:#x} clamp {:?} faces {} / {} gens A/B/none {gens:?} normals {nz} / {} | {:?} | layer raw alpha min/max {:?}", x.texture, x.alpha, x.fix, x.clamp, x.faces.len(), x.mesh_faces, x.normals.len(), stat, ra);
			}
			let mut spread = [0usize; 3];
			for a in raw.values() {
				for &v in a {
					spread[(v as usize).min(0x100) * 3 / 0x101] += 1;
				}
			}
			eprintln!("L{id} tie raw alpha thirds {spread:?}");
		}
	}

	/// [b18 G3] Find-out: per LOD 0 packet of the layer classes the 16-byte entry, the control byte +0x20 and the 4 qwords after
	/// the index stream (the layer block the EE tie renderer 0x4bb210 reads: colour qword (ff,ff,ff,80), vertex count, packed
	/// normals) (RC3_ISO, RC3_LEVELS).
	#[test]
	#[ignore]
	fn layer_block_dump() {
		let iso = std::env::var("RC3_ISO").expect("RC3_ISO");
		for id in std::env::var("RC3_LEVELS").expect("RC3_LEVELS").split(',').filter_map(|x| x.parse::<usize>().ok()) {
			let l = rac_formats::rc3::level::load_level(&iso, id).unwrap();
			let table: Vec<&[u8]> = l.table(0x20, 32).unwrap().into_iter().filter(|e| e.len() >= 32).collect();
			let mut ls: Vec<(u32, TieLayer)> = layers(&l, &table).into_iter().collect();
			ls.sort_by_key(|x| x.0);
			for (class, _) in ls.iter().take(4) {
				let e = table.iter().find(|e| u32_le(e, 4) == *class).unwrap();
				let d = l.block(u32_le(e, 0) as usize).unwrap();
				let pt = u32_le(d, 0) as usize;
				let hx = |b: &[u8]| b.chunks(4).map(|c| format!("{:08x}", u32_le(c, 0))).collect::<Vec<_>>().join(" ");
				eprintln!("L{id} class {class} lod0 packets {}", d[0xc]);
				for p in 0..(d[0xc] as usize).min(6) {
					let en = &d[pt + p * 16..pt + p * 16 + 16];
					let st = pt + u32_le(en, 0) as usize;
					let ctl20 = d[st + 0x20];
					let dinky = d[st + 0x28] as usize;
					let (reg, fat) = ((dinky.saturating_sub(4)) / 2, (en[9] as usize * 16).saturating_sub(dinky.saturating_sub(4) * 8) / 24);
					let blk = st + en[11] as usize * 16;
					eprintln!("  pkt {p}: entry {:02x?} ctl20 {ctl20:#x} start {st:#x} dinky {dinky} regular {reg} fat {fat} ctl {}", en, hx(&d[st..st + 0x30]));
					for k in 0..3 {
						let a = blk + k * 16;
						if a + 16 <= d.len() {
							eprintln!("    +{:#x}: {}", a - st, hx(&d[a..a + 16]));
						}
					}
				}
			}
		}
	}

	/// Find-out: the classes with added materials, their headers, materials and LOD 0 packet entries (RC3_ISO, RC3_LEVELS).
	#[test]
	#[ignore]
	fn gloss_dump() {
		let iso = std::env::var("RC3_ISO").expect("RC3_ISO");
		for id in std::env::var("RC3_LEVELS").expect("RC3_LEVELS").split(',').filter_map(|x| x.parse::<usize>().ok()) {
			let l = rac_formats::rc3::level::load_level(&iso, id).unwrap();
			let modes = tie_modes::classes(&l).unwrap();
			let mut shown = 0;
			for e in l.table(0x20, 32).unwrap() {
				let (start, class) = (u32_le(e, 0) as usize, u32_le(e, 4));
				let Some(ms) = modes.get(&class) else { continue };
				if !ms.iter().any(|m| m.alpha == 0x58 || m.alpha == 0x68) || shown >= 3 {
					continue;
				}
				shown += 1;
				let d = l.block(start).unwrap();
				let hx = |b: &[u8]| b.chunks(4).map(|c| format!("{:08x}", u32_le(c, 0))).collect::<Vec<_>>().join(" ");
				eprintln!("L{id} class {class} start {start:#x} len {:#x}\n  hdr {}\n  entry {:02x?}\n  mats {:x?}", d.len(), hx(&d[..0x70.min(d.len())]), &e[8..32], ms.iter().map(|m| (m.texture, m.alpha, m.fix)).collect::<Vec<_>>());
				let mat_at = u32_le(d, 0x1c) as usize;
				for k in 0..d[0xf] as usize {
					eprintln!("  mat {k}: {}", hx(&d[mat_at + k * 80..mat_at + k * 80 + 80]));
				}
				for lod in 0..3 {
					let pt = u32_le(d, lod * 4) as usize;
					let n = d[0xc + lod] as usize;
					for p in 0..n.min(6) {
						let en = &d[pt + p * 16..pt + p * 16 + 16];
						let st = pt + u32_le(en, 0) as usize;
						let ctl = &d[st..st + 0x30];
						eprintln!("  lod {lod} pkt {p}: entry {} | ctl {}", hx(en), hx(ctl));
					}
				}
				let tail = 0x70.min(d.len());
				eprintln!("  after hdr 0x30..0x70: {}", hx(&d[0x30..tail]));
			}
		}
	}

	/// [b19 G] Find-out: the mean raw alpha per authored mip of the tie textures the level's layer faces sit on (RC3_ISO,
	/// RC3_LEVELS).
	#[test]
	#[ignore]
	fn layer_base_alpha_mips() {
		let iso = std::env::var("RC3_ISO").expect("RC3_ISO");
		for id in std::env::var("RC3_LEVELS").expect("RC3_LEVELS").split(',').filter_map(|x| x.parse::<usize>().ok()) {
			let l = rac_formats::rc3::level::load_level(&iso, id).unwrap();
			let mips = rac_formats::ties::layer::raw_alpha_mips(&l, TextureGroup::Tie).unwrap();
			for (i, c) in mips.iter().enumerate() {
				let Some(c) = c else { continue };
				let means: Vec<String> = c.iter().map(|(w, h, a)| format!("{w}x{h}:{:.0}/{}", a.iter().map(|&x| x as f32).sum::<f32>() / a.len() as f32, a.iter().max().unwrap())).collect();
				let e = l.table(TextureGroup::Tie as usize, 16).unwrap()[i];
				eprintln!("L{id} tie tex {i}: cbp {:#x} {}", u16::from_le_bytes([e[10], e[11]]), means.join(" "));
			}
			// Per layer class: the layer texture and the base textures (with K) of its layer faces on the class mesh.
			let table: Vec<&[u8]> = l.table(0x20, 32).unwrap().into_iter().filter(|e| e.len() >= 32).collect();
			let ls = layers(&l, &table);
			let (ties, _) = crate::tiecol::placed(&l, &[]).unwrap();
			let cls: Vec<u32> = rac_formats::rc2::gameplay::tie_placements(&l.gameplay).unwrap().iter().map(|p| p.0).collect();
			let known: HashSet<u32> = table.iter().map(|e| u32_le(e, 4)).collect();
			let mut seen = HashSet::new();
			for (c, t) in cls.into_iter().filter(|c| known.contains(c)).zip(&ties) {
				let Some(ly) = ls.get(&c) else { continue };
				if !seen.insert(c) { continue }
				let mut bases: BTreeMap<u32, usize> = BTreeMap::new();
				for &fi in &ly.faces {
					if let Some(&(key, _)) = t.lods[0].faces.get(fi) {
						*bases.entry(key).or_default() += 1;
					}
				}
				let b: Vec<String> = bases.iter().map(|(k, n)| format!("tex {} K {:.2} x{n}", (k & !MATERIAL_BITS) & 0xffff, face_k(*k))).collect();
				eprintln!("L{id} class {c}: layer tex {} alpha {:#x} fix {:#x}: {}", ly.texture, ly.alpha, ly.fix, b.join(", "));
			}
		}
	}
}
