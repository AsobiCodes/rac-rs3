//! [PC] Vegetation for R&C3 (build 17 item 8; R&C2: rac2/veg.rs, R&C1's Graphics row: Off / Moderate / Lush with Lighting
//! Enhanced): the engine's plant planner and draw (engine viewer/vegfx.rs, plain-mesh terrain `vegfx/plain.rs`), placed with the
//! level's own collision and bent by Ratchet and the mobies the game draws this field.
//! Collision: R&C3's level core has R&C2's layout (`rc3::level::load_level_image` -> `rc2::level::from_wad`), so the core index
//! +0x14 wrapper block is read by `rac_formats::collision::collision` unchanged; checked per level by `veg_census` (RC3_ISO).
//! A streamed terrain chunk carries its own collision as on R&C2 (`rc2::level::chunk_collisions` of the raw level image).
//! Which ground gets grass is the engine's texture rule (green, plantable texels; metal / sand / stone get none); `veg_census`
//! prints the blade count per level and texture for the check against the PS2 pictures.

use rac_engine::viewer::Gpu;
use rac_engine::viewer::vegfx::lawn;
use rac_formats::level::{Level, Texture};
use rac_formats::mesh::Mesh;
use rac_formats::physics::World as Coll;
use rac_formats::shrubs::ShrubInstance;
use rac_formats::ties::LitTie;
use std::collections::HashMap;
use std::sync::Arc;

/// The level's collision as the engine's ray-test world (cells of 4 m, each face visible only through its own cell, as R&C1 / R&C2).
/// `chunk`: the resident terrain chunk's own collision block (`rc2::level::chunk_collisions`; None = chunk 0, the core's).
pub fn collision(l: &Level, chunk: Option<&[u8]>) -> Option<Arc<Coll>> {
	let faces = match chunk {
		Some(b) => rac_formats::collision::collision_block(b),
		None => rac_formats::collision::collision(l),
	};
	match faces {
		Ok(faces) if !faces.is_empty() => {
			eprintln!("rac3: collision: {} triangles", faces.len());
			Some(Arc::new(Coll::homed(faces.into_iter().map(|f| (f.v, f.kind, Some(f.cell))), 4.0)))
		}
		Ok(_) => None,
		Err(e) => {
			eprintln!("rac3: collision: {e}");
			None
		}
	}
}

/// [b18 R2, review 17 B m1] The plants' collision of terrain chunk `chunk` of level `id` (world.rs `World::load`), kept for the
/// level: a streamed chunk crossing (and crossing back) decodes the chunk collision blocks (`rc2::level::chunk_collisions`, every
/// chunk at once) and builds the ray-test world once per level and chunk, not on every crossing. `raw` = the level image.
pub fn collision_cached(l: &Level, raw: &[u8], chunk: usize) -> Option<Arc<Coll>> {
	let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
	if c.level != Some(l.id) {
		*c = Cache { level: Some(l.id), ..Cache::default() };
	}
	if let Some(w) = c.worlds.get(&chunk) {
		return w.clone();
	}
	let w = match chunk {
		0 => collision(l, None),
		k => {
			let blocks = c.blocks.get_or_insert_with(|| rac_formats::rc2::level::chunk_collisions(raw));
			collision(l, blocks.get(k).map(|v| &v[..]))
		}
	};
	c.worlds.insert(chunk, w.clone());
	w
}

/// The per-level cache of `collision_cached` (one level at a time).
#[derive(Default)]
struct Cache {
	level: Option<usize>,
	blocks: Option<Vec<Vec<u8>>>,
	worlds: HashMap<usize, Option<Arc<Coll>>>,
}

static CACHE: std::sync::LazyLock<std::sync::Mutex<Cache>> = std::sync::LazyLock::new(Default::default);

/// PAL ground checked by material_review and the collision census. Only
/// allow lawn, moss and mixed leaf patches, never a green tint alone (the
/// metal panel at 13/5 alone would get 10,022 tufts). The engine still tests
/// the actual texel, slope, shade, surface and cover at every site.
const LAWNS: &[(usize, &[u32])] = &[
	(4, &[47]),
	(2, &[4, 6, 7, 8, 9, 10, 11, 12]),
	(5, &[54, 55, 56, 58, 59, 60, 61, 62]),
	(11, &[0, 1, 2, 3, 14, 21, 22, 38, 39, 40, 41, 42]),
	(14, &[12]),
	(16, &[18, 24, 25, 26, 27, 28]),
	(17, &[30, 38, 39]),
	(24, &[32]), // the jungle outside the hall
	(26, &[12, 16, 17, 18, 20, 21, 31, 32, 33, 34, 35]),
];

fn reviewed(level: usize) -> &'static [u32] {
	LAWNS.iter().find(|&&(l, _)| l == level).map_or(&[], |&(_, ids)| ids)
}

/// Whether this level has reviewed ground. Only the list decides: a rule by colour planted green metal in R&C1.
pub fn grows(level: usize) -> bool {
	!reviewed(level).is_empty()
}

/// After `load_scene` (host.rs `take_world`): the plan of this world's plants on a worker thread (none without collision, none on a
/// level `grows` leaves out).
pub fn plan(g: &mut Gpu, coll: Option<&Arc<Coll>>, terrain: Vec<Mesh>, shrubs: Vec<ShrubInstance>, textures: HashMap<u32, Texture>, ties: Vec<LitTie>, level: usize) {
	// [b20 F1, tour 19 item 1] What this level gets (the engine's `veg: replanned` line follows when the planner is done; blade
	// counts with RAC_VEG_LOG=1).
	eprintln!("rac3: veg: level {level}: {}", plan_note(level, coll.is_some(), terrain.len(), crate::options::graphics().veg));
	crate::metal_mat::install_look(); // [b20 F1] R&C3's metal look knobs (once; before the first world is drawn)
	match coll.filter(|_| grows(level) && lawn::any(&terrain)) {
		Some(c) => g.plan_veg_plain(c, Arc::new(terrain), shrubs, textures, ties, &HashMap::new(), level),
		None => g.clear_veg_plain(),
	}
}

/// [b21 F, b20 F1 finding] Glowing liquid ground: a terrain texture whose mean opaque colour is a bright green far above its red
/// and blue (`GOO_G`, `GOO_LEAD`).
/// Every grass
/// texture of the grass levels 2 / 5 / 14 / 16 has G <= 104 and G - max(R, B) <= 37 [C: same census], so the rule leaves them.
pub const GOO_G: f32 = 140.0;
pub const GOO_LEAD: f32 = 60.0;

/// The texture is glowing liquid (`GOO_G`).
pub fn goo(t: &Texture) -> bool {
	let (mut n, mut sum) = (0usize, [0.0f32; 3]);
	for p in t.rgba.iter().filter(|p| p[3] >= 128) {
		n += 1;
		for k in 0..3 {
			sum[k] += p[k] as f32;
		}
	}
	let [r, g, b] = sum.map(|s| s / n.max(1) as f32);
	n > 0 && g >= GOO_G && g - r.max(b) >= GOO_LEAD
}

/// The planner's copy of the terrain without the faces on glowing liquid (`goo`; the face key's low byte is the texture). The
/// drawn terrain is `load_scene`'s own: only the plants change. Logged once per level when it drops anything.
pub fn without_goo(mut terrain: Vec<Mesh>, textures: &HashMap<u32, Texture>, level: usize) -> Vec<Mesh> {
	// Precompute one lookup per reviewed texture instead of sorting every
	// face of the level on the window thread while the first frame waits.
	let mut allowed = [false; 256];
	if std::env::var("RAC_VEG_LOG").is_ok_and(|v| v == "1") {
		eprintln!("rac3: veg: level {level}: sheets to look at for the list {:?}", lawn::candidates(&terrain, textures));
	}
	for &id in reviewed(level) {
		allowed[id as usize] = !textures.get(&id).is_some_and(goo);
	}
	// Preserve pavement, walkways and other non-plantable faces as cover.
	let dropped = rac_engine::viewer::vegfx::underlay::select(&mut terrain, &allowed);
	eprintln!("rac3: veg: level {level}: excluded {dropped} non-lawn faces");
	terrain
}

/// The log text of `plan`: whether level `level` is planted and why not (`row` = the Vegetation verdict, 0 Off / Classic lighting).
fn plan_note(level: usize, coll: bool, terrain: usize, row: u8) -> String {
	let row_s = ["Off", "Moderate", "Lush"][row.min(2) as usize];
	if !grows(level) {
		"no plants (not a grass level)".to_owned()
	} else if !coll {
		"no plants (no collision decoded)".into()
	} else if terrain == 0 {
		"no plants (no terrain meshes)".into()
	} else if row == 0 {
		format!("planned, hidden while the Vegetation row is {row_s} (or Lighting Classic)")
	} else {
		format!("planting {row_s} on {terrain} terrain meshes")
	}
}

/// Every field drawn: Ratchet's position and the mobies the game draws this field (class, position, scale) bend the plants; a
/// ready plan or a row change is taken up.
pub fn field<'a>(g: &mut Gpu, coll: Option<&Coll>, hero: Option<[f32; 3]>, mobies: impl Iterator<Item = &'a crate::scene::MobyRec>) {
	g.veg.actors(hero, mobies.map(|m| (m.class, m.pos, m.scale)));
	g.veg_follow(coll);
}

/// Swamp levels (plants on any ground texture): none proven on R&C3 (level 19's swamp floor is mud / moss, the census decides
/// with the normal rule) [I].
pub fn swamp(_level: usize) -> bool {
	false
}

#[cfg(test)]
mod tests {
	use super::*;

	/// [b19 F, review 18 B m1] Grass only on the census-and-picture levels: never on an indoor / space / vid-comic level, nor on the
	/// city / metal levels whose pictures show no grass.
	#[test]
	fn grass_only_on_proven_levels() {
		let planted: Vec<usize> = (0..48).filter(|&l| grows(l)).collect();
		assert_eq!(planted, vec![2, 4, 5, 11, 14, 16, 17, 24, 26]);
		assert!(LAWNS.iter().all(|&(l, ids)| (l == 24 || crate::planet_sun::sun_level(l)) && ids.iter().all(|&i| i < 256)), "every grass level has a sun, or is looked at");
		for l in [3, 6, 7, 8, 10, 12, 13, 20, 21, 23, 27, 28, 32, 35] {
			assert!(!grows(l), "level {l}: no grass");
		}
	}

	/// [b20 F1] The plan log names why a level has no plants.
	#[test]
	fn plan_note_says_why() {
		assert!(plan_note(5, true, 40, 1).starts_with("planting Moderate"));
		assert!(plan_note(2, true, 40, 2).starts_with("planting Lush"));
		assert!(plan_note(3, true, 40, 1).contains("not a grass level"));
		assert!(plan_note(5, false, 40, 1).contains("no collision"));
		assert!(plan_note(5, true, 0, 1).contains("no terrain"));
		assert!(plan_note(16, true, 9, 0).contains("hidden"));
	}

	/// [b20 F1, tour 19 item 1] The engine's planner gate (viewer/vegfx/plain.rs `plan_veg_plain`: `running() && pc_ext()`) is open
	/// for R&C3; NONE's answers kept it shut, so no plant was ever planned.
	#[test]
	fn pack_opens_the_planner_gate() {
		assert!((crate::pack_bind::RAC3.running)() && (crate::pack_bind::RAC3.pc_ext)());
		assert_eq!((crate::pack_bind::RAC3.veg_for_load)(), crate::options::graphics().veg);
	}

	fn tex(c: [u8; 4], n: usize) -> Texture {
		Texture { w: n, h: 1, rgba: vec![c; n] }
	}

	/// [b21 F] Level 2's pool colour is liquid; the grass levels' lawns (census means) are not; see-through texels do not count.
	#[test]
	fn glowing_green_is_liquid_and_lawns_are_not() {
		assert!(goo(&tex([73, 174, 88, 255], 4)), "L2 tex 53");
		for c in [[79, 90, 28], [93, 104, 58], [52, 70, 33], [49, 55, 31], [91, 83, 62]] {
			assert!(!goo(&tex([c[0], c[1], c[2], 255], 4)), "lawn {c:?}");
		}
		assert!(!goo(&tex([73, 174, 88, 0], 4)), "all see-through: no mean");
		let mut t = tex([73, 174, 88, 255], 4);
		t.rgba[0] = [255, 0, 255, 0];
		assert!(goo(&t), "a cut texel is left out of the mean");
	}

	/// [b21 F] Only the liquid texture's faces leave the planner's terrain.
	#[test]
	fn liquid_faces_are_dropped() {
		let mut m = Mesh::new("t".into());
		m.faces = vec![(53, [0, 1, 2]), (4, [0, 1, 2]), (53 | 0x100, [0, 1, 2])];
		let textures: HashMap<u32, Texture> = [(53, tex([73, 174, 88, 255], 4)), (4, tex([79, 90, 28, 255], 4))].into();
		let out = without_goo(vec![m], &textures, 2);
		assert_eq!(out[0].faces, vec![(4, [0, 1, 2])]);
	}

	#[test]
	fn new_ground_keeps_only_reviewed_surfaces() {
		for (level, keep, reject) in [(2, 4, 45), (11, 38, 5), (17, 30, 37), (26, 12, 19), (26, 35, 108)] {
			let mut mesh = Mesh::new("ground".into());
			mesh.faces = vec![(keep | 0x100, [0, 1, 2]), (reject, [0, 1, 2])];
			let out = without_goo(vec![mesh], &HashMap::new(), level);
			assert_eq!(out[0].faces, vec![(keep | 0x100, [0, 1, 2])]);
		}
	}

	#[test]
	fn no_collision_plans_nothing() {
		let c = Coll::new(std::iter::empty(), 4.0);
		assert!(c.line([0.0, 0.0, 1.0], [0.0, 0.0, -1.0], rac_formats::physics::qmask::TWO_SIDED).is_none());
		assert!((0..40).all(|l| !swamp(l)));
	}

	/// Review 17 B m1: a chunk crossing reuses the level's collision (the same Arc), a new level starts over. Needs the disc
	/// (RC3_ISO, else the dev PC's copy; returns without it).
	#[test]
	fn chunk_collision_is_kept_per_level() {
		let iso = std::env::var("RC3_ISO").unwrap_or_else(|_| "./full/rc3_pal.iso".into());
		if !std::path::Path::new(&iso).is_file() {
			return;
		}
		let (l, raw) = rac_formats::rc3::level::load_level_image(&iso, 4).unwrap();
		let a = collision_cached(&l, &raw, 0).expect("level 4 chunk 0 collision");
		let b = collision_cached(&l, &raw, 1);
		assert!(Arc::ptr_eq(&a, &collision_cached(&l, &raw, 0).unwrap()), "crossing back to chunk 0 reuses it");
		if let Some(b) = b {
			assert!(!Arc::ptr_eq(&a, &b) && Arc::ptr_eq(&b, &collision_cached(&l, &raw, 1).unwrap()));
		}
		let (l1, raw1) = rac_formats::rc3::level::load_level_image(&iso, 1).unwrap();
		let c = collision_cached(&l1, &raw1, 0).unwrap();
		assert!(!Arc::ptr_eq(&a, &c), "another level is decoded");
	}

	// Private material audit. Contact sheets group candidate terrain by level and
	// texture number. They contain private disc data and stay outside releases.
	#[test]
	#[ignore = "requires PAL disc and private output directory"]
	fn material_review() {
		let iso = std::env::var("RC3_ISO").unwrap();
		let dest = std::path::PathBuf::from(std::env::var("RAC3_GROUND_REVIEW").unwrap());
		assert!(dest.is_dir());
		for level in [1, 2, 4, 5, 9, 11, 13, 14, 16, 17, 18, 19, 26, 29] {
			let (l, _) = rac_formats::rc3::level::load_level_image(&iso, level).unwrap();
			let textures = l.all_textures().unwrap();
			let terrain = rac_formats::rc2::level::terrain_meshes(&l).unwrap();
			let world = collision(&l, None).unwrap();
			let rows = rac_engine::viewer::vegfx::plain::plain_census(&world, &terrain, &textures, level, 2);
			let mut rgb = vec![0; 8 * 64 * rows.len().div_ceil(8) * 64 * 3];
			for (i, r) in rows.iter().enumerate() {
				let t = &textures[&r.tex];
				for y in 0..64 {
					for x in 0..64 {
						let idx = ((i / 8 * 64 + y) * 512 + i % 8 * 64 + x) * 3;
						let src = (y * t.h / 64) * t.w + x * t.w / 64;
						rgb[idx..idx + 3].copy_from_slice(&t.rgba[src][..3]);
					}
				}
				println!("ground {level} {i} {} {} {} {:.2}", r.tex, r.blades, r.faces, r.grass_share);
			}
			let img = rac_engine::render::Image { w: 512, h: rgb.len() / (512 * 3), rgb };
			std::fs::write(dest.join(format!("level{level}.png")), rac_engine::render::png(&img)).unwrap();
		}
	}

	/// Census (RC3_ISO; optional RC3_VEG_LEVEL): per level, the collision triangle count and every terrain texture with the blade
	/// clumps (Lush) the planner puts on it. Prints a table; asserts only that the 3D levels' collision decodes.
	#[test]
	#[ignore = "reads the R&C3 disc (RC3_ISO)"]
	fn veg_census() {
		let iso = std::env::var("RC3_ISO").expect("RC3_ISO");
		let only: Option<usize> = std::env::var("RC3_VEG_LEVEL").ok().and_then(|v| v.parse().ok());
		let mut bad = Vec::new();
		for id in (1..=36).filter(|l| *l != 15 && *l != 25 && only.is_none_or(|o| o == *l)) {
			let Ok((l, _)) = rac_formats::rc3::level::load_level_image(&iso, id) else {
				println!("LEVEL {id}: does not load");
				continue;
			};
			let (Ok(terrain), Ok(textures)) = (rac_formats::rc2::level::terrain_meshes(&l), l.all_textures()) else {
				println!("LEVEL {id}: no terrain / textures");
				continue;
			};
			let Some(coll) = collision(&l, None) else {
				println!("LEVEL {id}: NO COLLISION");
				bad.push(id);
				continue;
			};
			let rows = rac_engine::viewer::vegfx::plain::plain_census(&coll, &terrain, &textures, id, 2);
			let total: usize = rows.iter().map(|r| r.blades).sum();
			println!("LEVEL {id}: {} terrain textures, {total} blade clumps", rows.len());
			for r in rows.iter().filter(|r| r.blades > 0 || r.plantable) {
				// [b21 F] the collision surface ids (kind & 0x1f) under its clumps
				let kinds: Vec<String> = r.kinds.iter().enumerate().filter(|(_, n)| **n > 0).map(|(k, n)| format!("{k:#x}:{n}")).collect();
				println!("  tex {:3} {:?} faces {:5} grass {:.2} mean {:?} blades {} kinds [{}]", r.tex, r.size, r.faces, r.grass_share, r.mean.map(|c| c as u8), r.blades, kinds.join(" "));
			}
		}
		assert!(bad.iter().all(|l| *l >= 30), "3D levels without collision: {bad:?}");
	}
}
