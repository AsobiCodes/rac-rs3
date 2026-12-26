//! [R3] The world's glow sources for the engine's retail glow (engine viewer/retail_glow.rs; our notes "The retail glow
//! (bloom) chain"): the terrain and tie faces whose texture holds texels with a raw alpha above 0x80 (lamp strips, bulbs). The
//! PS2 leaves that alpha in the frame and its glow chain blurs exactly those pixels. The faces only MARK the pixels: the engine
//! takes their colour from the drawn level picture, as the PS2 does. Mobies (Clank's eyes, lamps): glow_moby.rs, each field.

use rac_engine::viewer::retail_glow::{GlowRun, GlowVert};
use rac_formats::level::{texture_key, Level, Texture, TextureGroup};
use rac_formats::mesh::Mesh;
use rac_formats::shrubs::{ShrubInstance, MATERIAL_BITS, WRAP_SHIFT};
use rac_formats::ties::LitTie;
use std::collections::{BTreeMap, HashMap};

#[path = "tie_gloss.rs"]
pub(crate) mod tie_gloss;
/// [b75 FX2] The sky shells' glow (G12).
#[path = "glow_sky.rs"]
pub(crate) mod sky;
/// [b14 G] The mobies' glow faces, each field (called from scene_draw.rs `frame`).
#[path = "glow_moby.rs"]
pub(crate) mod moby;
#[allow(unused_imports)]
pub use moby::{mobies, treasures};

/// A marked picture that is stone, no lamp: its marked texels are dark (mean below 120 of 255) and the picture as a whole has hardly a colour.
/// The PS2 blurs only the drawn dark brown there, which nobody sees; `lamp_shine` made lamps of them. All 162 marked pictures of maps 1..30 [C]:
/// true for the asteroids of map 11 (ties 0x51, 0x52) and one dark grey tie picture of map 22 (0x2a); the nearest real lamp has 0.56 where the
/// limit is 0.53. Not for the original glow, which wants every mark. RAC_TUNE stone_dark, read when the level loads.
fn stone(rgba: &[[u8; 4]], a: &[u8]) -> bool {
	let (mut lit, mut n, mut all) = (0u64, 0u64, [0u64; 3]);
	for (c, &a) in rgba.iter().zip(a) {
		(0..3).for_each(|k| all[k] += u64::from(c[k]));
		if a > 0x80 {
			lit += u64::from(c[0].max(c[1]).max(c[2]));
			n += 1;
		}
	}
	let (most, least) = (all[0].max(all[1]).max(all[2]), all[0].min(all[1]).min(all[2]));
	n > 0 && lit < 120 * n && (most - least) as f32 <= 0.53 * most as f32
}

/// The raw alpha planes (`Level::glow_alphas`) of the terrain and tie textures by texture key.
fn alphas(l: &Level, textures: &HashMap<u32, Texture>) -> HashMap<u32, Vec<u8>> {
	let dark = rac_engine::viewer::retail_glow::shines() && rac_engine::devtune::f32("stone_dark", 1.) > 0.5;
	let mut out = HashMap::new();
	for g in [TextureGroup::Terrain, TextureGroup::Tie] {
		match l.glow_alphas(g) {
			Ok(v) => out.extend(v.into_iter().enumerate().filter_map(|(i, a)| Some((texture_key(g, i as u32), a?)))),
			Err(e) => eprintln!("rac3: level {}: glow alphas: {e}", l.id),
		}
	}
	if dark {
		out.retain(|k, a| !textures.get(k).is_some_and(|t| stone(&t.rgba, a)));
	}
	out
}

/// Adds `m`'s faces whose texture is in `alphas` to the runs (one per texture key and wrap).
fn add(runs: &mut BTreeMap<u32, GlowRun>, m: &Mesh, tie: Option<u32>, alphas: &HashMap<u32, Vec<u8>>, textures: &HashMap<u32, Texture>) {
	for &(key, f) in &m.faces {
		let base = key & !MATERIAL_BITS;
		let (Some(a), Some(t)) = (alphas.get(&base), textures.get(&base)) else { continue };
		if a.len() != t.rgba.len() || f.iter().any(|&i| i as usize >= m.positions.len() || i as usize >= m.uvs.len()) {
			continue;
		}
		let wrap = key >> WRAP_SHIFT & 3;
		let run = runs.entry(base | wrap << WRAP_SHIFT).or_insert_with(|| GlowRun {
			w: t.w as u32,
			h: t.h as u32,
			rgba: t.rgba.iter().zip(a).map(|(c, &a)| [c[0], c[1], c[2], a]).collect(),
			clamp: [wrap & 1 != 0, wrap & 2 != 0],
			verts: Vec::new(),
			layer: None,
			ties: Vec::new(),
		});
		let first = run.verts.len() as u32;
		run.verts.extend(f.iter().map(|&i| GlowVert { pos: m.positions[i as usize], uv: m.uvs[i as usize], col: m.colours.get(i as usize).map_or([128; 4], |c| c.map(|v| v.clamp(0., 255.) as u8)) }));
		if let Some(t) = tie {
			match run.ties.last_mut() {
				Some((o, at)) if *o == t && at.end == first => at.end += 3,
				_ => run.ties.push((t, first..first + 3)),
			}
		}
	}
}

/// The disc's plant table holds small lamps too, with no mark: a plain white picture under a strong colour of the instance (the bars in the roof
/// of Aquatos' sewers 1,243,243 on 225 [C, map 28, 1104 of them; map 14, 689 green ones; no other map]). The PS2 shows picture x colour at full
/// value; our body of it knows only the white picture. The colour is final (`TOLD`). RAC_TUNE plant_lamps, read when the level loads.
fn plants(runs: &mut BTreeMap<u32, GlowRun>, shrubs: &[ShrubInstance], textures: &HashMap<u32, Texture>) {
	let white = whites(textures);
	let (mut n, mut faces) = (0, 0);
	for s in shrubs.iter().filter(|_| !white.is_empty()) {
		let count = s.mesh.colours.len().max(1) as f32;
		let c = [0, 1, 2].map(|k| s.mesh.colours.iter().map(|c| c[k]).sum::<f32>() / count);
		let (most, least) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
		if most < 200. || least > 0.35 * most || !s.mesh.faces.iter().any(|f| white.contains(&(f.0 & !MATERIAL_BITS))) {
			continue;
		}
		n += 1;
		for &(key, f) in s.mesh.faces.iter().filter(|f| white.contains(&(f.0 & !MATERIAL_BITS)) && f.1.iter().all(|&i| (i as usize) < s.mesh.positions.len() && (i as usize) < s.mesh.uvs.len())) {
			let base = key & !MATERIAL_BITS;
			let wrap = key >> WRAP_SHIFT & 3;
			let t = &textures[&base];
			let run = runs.entry(base | wrap << WRAP_SHIFT).or_insert_with(|| GlowRun { w: t.w as u32, h: t.h as u32, rgba: t.rgba.iter().map(|c| [c[0], c[1], c[2], 255]).collect(), clamp: [wrap & 1 != 0, wrap & 2 != 0], verts: Vec::new(), layer: None, ties: Vec::new() });
			run.verts.extend(f.iter().map(|&i| GlowVert { pos: s.mesh.positions[i as usize], uv: s.mesh.uvs[i as usize], col: [c[0].min(254.) as u8, c[1].min(254.) as u8, c[2].min(254.) as u8, rac_engine::viewer::retail_glow::TOLD] }));
			faces += 1;
		}
	}
	if n > 0 {
		eprintln!("rac3: plant lamps: {n} bodies, {faces} faces");
	}
}
/// The plants' plain white pictures.
fn whites(textures: &HashMap<u32, Texture>) -> std::collections::HashSet<u32> {
	textures.iter().filter(|(k, t)| **k >> 16 == texture_key(TextureGroup::Shrub, 0) >> 16 && !t.rgba.is_empty() && {
		let m = [0, 1, 2].map(|c| t.rgba.iter().map(|p| u64::from(p[c])).sum::<u64>() / t.rgba.len() as u64);
		m.iter().all(|&v| v >= 200) && m.iter().max().unwrap() - m.iter().min().unwrap() <= 10
	}).map(|(&k, _)| k).collect()
}
fn plants_on() -> bool { rac_engine::devtune::f32("plant_lamps", 1.) > 0.5 }

/// The level's glow runs: `terrain` and the ties' nearest shapes, with `textures` = the level's decoded pictures.
pub fn runs(l: &Level, terrain: &[Mesh], ties: &[LitTie], shrubs: &[ShrubInstance], textures: &HashMap<u32, Texture>, split: &crate::tie_modes::Split) -> Vec<GlowRun> {
	// [b14 G] the raw alpha planes of the GS textures (Clank's eyes and the moby lamps, glow_moby.rs); R&C3 only.
	rac_engine::gsfull::texreq::glow::set_on(true);
	let alphas = alphas(l, textures);
	sky::stash(l); // [b75 FX2] the sky's glow faces (host.rs hands them over with these runs)
	let mut runs = BTreeMap::new();
	if !alphas.is_empty() {
		for m in terrain {
			add(&mut runs, m, None, &alphas, textures);
		}
		for (i, t) in ties.iter().enumerate() {
			add(&mut runs, &t.lods[0], Some(i as u32), &alphas, textures);
		}
	}
	if plants_on() {
		plants(&mut runs, shrubs, textures);
	}
	if std::env::var("RC3_GLOW_LOG").is_ok() {
		let n: usize = terrain.iter().map(|m| m.colours.iter().filter(|c| c[3] > 128.5).count()).sum();
		let t: usize = terrain.iter().map(|m| m.colours.len()).sum();
		eprintln!("rac3: level {}: [V4] terrain vertices with alpha above 0x80: {n} of {t}", l.id);
	}
	eprintln!("rac3: level {}: glow: {} textures with texels above 0x80, {} of them drawn by terrain / ties", l.id, alphas.len(), runs.len());
	let mut out: Vec<GlowRun> = runs.into_values().collect();
	out.extend(tie_gloss::runs(l, ties, textures, split));
	out
}

/// What the disc says about the lights of a level, for `viewer::lamp_truth`: its glowing faces and the ground of all its chunks with the painted
/// light. From the level file alone, so it is the same at every load and there before the game's memory is. Ties give no painted light: the game
/// sends their colours only when it draws them. Once a level (the engine keeps the last two).
pub fn truth(l: &Level, raw: &[u8], textures: &HashMap<u32, Texture>) {
	use rac_engine::viewer::lamp_truth::{self, Face};
	if !lamp_truth::on() || lamp_truth::has(l.id) {
		return;
	}
	let blocks = rac_formats::rc2::level::chunk_blocks(raw).unwrap_or_default();
	let mut terrain = rac_formats::rc2::level::terrain_meshes(l).unwrap_or_default();
	for b in blocks.iter().skip(1) {
		terrain.extend(rac_formats::rc2::level::terrain_meshes_of(l, b).unwrap_or_default());
	}
	let alphas = alphas(l, textures);
	let mut runs = BTreeMap::new();
	let ties = rac_formats::rc2::ties::lit_placements(l, &[]).unwrap_or_default();
	let said: HashMap<u32, ([f32; 3], bool)> = textures.iter().filter_map(|(&k, t)| Some((k, lamp_truth::picture(&t.rgba)?))).collect();
	let mut seen = Vec::new();
	for m in terrain.iter().chain(ties.iter().flatten().map(|t| &t.lods[0])) {
		if !alphas.is_empty() {
			add(&mut runs, m, None, &alphas, textures);
		}
		for &(key, f) in &m.faces {
			if let Some(h) = said.get(&(key & !MATERIAL_BITS)) {
				if f.iter().all(|&i| (i as usize) < m.positions.len()) {
					seen.push((*h, f.map(|i| m.positions[i as usize])));
				}
			}
		}
	}
	// All plants are built for this once more: only where the map has such a picture.
	if plants_on() && !whites(textures).is_empty() {
		let lights = rac_formats::rc2::gameplay::lights(&l.gameplay).unwrap_or_default();
		plants(&mut runs, &rac_formats::shrubs::lit_instances(l, &lights).unwrap_or_default(), textures);
	}
	let mut ground = Vec::new();
	for m in &terrain {
		for &(_, f) in &m.faces {
			let f = f.map(|i| i as usize);
			if f.iter().all(|&i| i < m.positions.len() && i < m.colours.len()) {
				ground.push(Face { at: f.map(|i| m.positions[i]), light: f.map(|i| [0, 1, 2].map(|k| m.colours[i][k] / 128.)) });
			}
		}
	}
	lamp_truth::hand(l.id, &runs.into_values().collect::<Vec<_>>(), ground, &seen);
}

#[cfg(test)]
mod tests {
	use super::*;

	fn mesh(faces: Vec<(u32, [u32; 3])>) -> Mesh {
		Mesh { name: String::new(), positions: vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]], uvs: vec![[0.0; 2], [1.0, 0.0], [0.0, 1.0]], faces, colours: vec![[64.0, 128.0, 255.0, 128.0]; 3], lit: None, strip_phase: Vec::new(), normals: Vec::new() }
	}

	/// Brown stone is no lamp, marked all over (asteroid 0x52) or in veins (0x51); a dark orange or purple lamp is one.
	#[test]
	fn stone_is_no_lamp() {
		let all = |c: [u8; 3]| vec![[c[0], c[1], c[2], 255]; 100];
		assert!(stone(&all([89, 76, 49]), &[149; 100]));
		let mut veins = all([85, 73, 47]);
		veins[..12].fill([113, 66, 21, 255]);
		assert!(stone(&veins, &[[205u8; 12].as_slice(), &[128; 88]].concat()));
		assert!(!stone(&all([102, 57, 8]), &[156; 100]) && !stone(&all([91, 40, 81]), &[158; 100]) && !stone(&all([249, 248, 236]), &[138; 100]));
	}

	#[test]
	fn only_faces_of_glow_textures_are_taken_and_keep_their_wrap() {
		let tex = |v: u8| Texture { w: 2, h: 1, rgba: vec![[v, v, v, 255]; 2] };
		let textures = HashMap::from([(5, tex(10)), (6, tex(20)), (texture_key(TextureGroup::Tie, 1), tex(30))]);
		let tie = texture_key(TextureGroup::Tie, 1);
		let alphas = HashMap::from([(5, vec![0x80, 0xff]), (tie, vec![0x90, 0x10])]);
		let mut runs = BTreeMap::new();
		add(&mut runs, &mesh(vec![(5, [0, 1, 2]), (6, [0, 1, 2]), (5, [2, 1, 0]), (tie | 2 << WRAP_SHIFT, [0, 1, 2]), (5, [0, 1, 9])]), None, &alphas, &textures);
		let v: Vec<GlowRun> = runs.into_values().collect();
		assert_eq!(v.len(), 2);
		assert_eq!((v[0].verts.len(), v[0].clamp, &v[0].rgba[..]), (6, [false, false], &[[10, 10, 10, 0x80], [10, 10, 10, 0xff]][..]));
		assert_eq!(v[0].verts[1], GlowVert { pos: [1.0, 0.0, 0.0], uv: [1.0, 0.0], col: v[0].verts[1].col });
		assert_eq!((v[1].verts.len(), v[1].clamp, v[1].rgba[0]), (3, [false, true], [30, 30, 30, 0x90]));
	}

	/// [b24 V4] Which texture groups of a level hold glow textures (env RC3_ISO, RC3_LV).
	#[test]
	#[ignore]
	fn level_glow_groups() {
		for lv in std::env::var("RC3_LV").expect("RC3_LV").split(',').map(|v| v.parse::<usize>().unwrap()) {
		let l = rac_formats::rc3::level::load_level(&std::env::var("RC3_ISO").expect("RC3_ISO"), lv).unwrap();
		for g in [TextureGroup::Terrain, TextureGroup::Moby, TextureGroup::Tie, TextureGroup::Shrub] {
			let v = l.glow_alphas(g).unwrap();
			let idx: Vec<usize> = v.iter().enumerate().filter(|(_, a)| a.is_some()).map(|(i, _)| i).collect();
			eprintln!("l{lv} {:#x}: {} textures, glow at {idx:?}", g as u32, v.len());
		}
		}
	}
}
