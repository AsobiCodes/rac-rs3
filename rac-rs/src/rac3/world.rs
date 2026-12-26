//! One R&C3 level's world for the engine's native renderer (model: rac2/world.rs): the level file decoded by rac-formats' R&C3
//! entry (`rc3::level::load_level`, R&C2's layout): terrain, the four texture groups, shrubs, the level lights and fog; ties and the
//! sky when their decoders answer. No moby classes yet.

use rac_formats::gameplay::{DirLight, Lighting};
use rac_formats::level::{Level, Texture};
use rac_formats::mesh::Mesh;
use rac_formats::shrubs::ShrubInstance;
use rac_formats::sky::Sky;
use rac_formats::ties::LitTie;
use std::collections::HashMap;

pub struct World {
	pub level: usize,
	pub terrain: Vec<Mesh>,
	/// [R3W11] Which terrain chunk `terrain` is (chunks.rs; 0 = the core's own, the only one of most levels).
	pub chunk: usize,
	pub shrubs: Vec<ShrubInstance>,
	/// The shrub classes' far pictures by class id (engine `layer_fx/boards.rs`).
	pub boards: HashMap<u32, Vec<Texture>>,
	pub ties: Vec<LitTie>,
	/// [R3T] The game's tie colours by tie record (tiecol.rs); native.rs keeps them for the window.
	pub tie_cols: crate::tiecol::TieCols,
	pub tie_move: crate::tie_move::TieMove,
	pub textures: HashMap<u32, Texture>,
	pub sky: Option<Sky>,
	pub lighting: Lighting,
	/// [R3] The faces the retail glow draws (glow.rs).
	pub glow: Vec<rac_engine::viewer::retail_glow::GlowRun>,
	/// [b17 X] The texture pack's replacements for this level (texpack.rs; None = no pack), adopted by host.rs `take_world`.
	pub repl: Option<rac_engine::texpack::prepared::Prepared>,
	/// [b17 A] The level's collision for the plants (veg.rs; `load` sets it, `from_level` leaves it None).
	pub coll: Option<std::sync::Arc<rac_formats::physics::World>>,
	/// [b73 S] The level's occlusion in hidden-by-design mode (`Occlusion::hidden_by_design`), handed to the scene (scene_load.rs).
	pub occ: rac_formats::occlusion::Occlusion,
	/// The feet the game fades into the sky (faded_feet.rs); the engine lays mist there (scene_load.rs).
	pub feet: Vec<rac_engine::viewer::feetmist::Foot>,
	/// [b73 SH, R3-SHADOW-L9] The terrain was decoded while the game had lit only part of the block (`game_lit`): native.rs decodes
	/// the chunk again once the game has lit more of it. None: every fragment took the game's colours (or no RAM was given).
	pub unlit: Option<Unlit>,
}

/// The level file's textures as the scene uploads them, and the texture pack over them. Needs the file only (native/flight.rs).
pub(crate) struct Pictures {
	pub(crate) textures: HashMap<u32, Texture>,
	modes: crate::tie_modes::Classes,
	repl: Option<rac_engine::texpack::prepared::Prepared>,
}

impl Pictures {
	pub(crate) fn of(l: &Level) -> Result<Pictures, String> {
		let id = l.id;
		let mut textures = l.all_textures()?;
		// [R3W15] Each tie material names its blend: opaque texels for the textures of the opaque ones.
		let modes = crate::tie_modes::classes(l).unwrap_or_else(|e| {
			eprintln!("rac3: level {id}: tie materials: {e}");
			Default::default()
		});
		let (opaque, mixed) = crate::tie_modes::opaque(&mut textures, &modes);
		eprintln!("rac3: level {id}: tie modes: {opaque} opaque tie textures, {mixed} with opaque and blended users");
		// [b18 R2, review 17 B M3] The texture pack AFTER the opaque fix: its jobs fingerprint the texels the scene uploads, and the
		// tie textures of the opaque set keep their original (texpack.rs `prepare`; b19 F, review 18 B n6 / n5: the whole set, no
		// texel scan per load).
		let repl = crate::texpack::prepare(l, &textures, &crate::tie_modes::opaque_keys(&textures, &modes));
		Ok(Pictures { textures, modes, repl })
	}

	/// The pack's files are read from now on, before a scene build is there.
	pub(crate) fn begin(&mut self) {
		if let Some(p) = &mut self.repl { p.begin(); }
	}
}

/// [b73 SH, R3-SHADOW-L9] A terrain block decoded with only `lit` of its `total` fragments in the game's own colours (the rest in
/// R&C1's formula colours, dark green on level 9's sand): `block` = the block's file bytes, to count what RAM holds lit later
/// (`rac_formats::terrain::terrain_game_ready`).
pub struct Unlit {
	pub chunk: usize,
	pub block: Vec<u8>,
	pub lit: usize,
	pub total: usize,
	/// The lit count native.rs last saw in RAM and the field it changed (None: not checked yet).
	pub seen: Option<(usize, u64)>,
}

impl World {
	/// Level `id` from the disc. `ram` + `core_base`: the running game's RAM and core address, to check that the decoded core is
	/// the one in RAM (the level id comes from the next-level word, a guess); None skips the check.
	/// `want` = the terrain chunk the game has resident (`chunks::ram_sig`); None or unknown = the first, the core's own.
	pub fn load(iso: &str, id: usize, ram: Option<(&[u8], u32)>, want: Option<crate::chunks::Sig>) -> Result<World, String> {
		let photo=crate::scenery::view();
		let (id,ram)=photo.map_or((id,ram),|v|(v.level,None));
		// [062 TRAVEL] Read while the game was on its way (native/flight.rs).
		let (l, raw, pictures) = match photo.is_none().then(|| crate::native::flight::take(iso, id)).flatten() {
			Some((l, raw, p)) => (l, raw, Some(p)),
			None => rac_formats::rc3::level::load_level_image(iso, id).map(|(l, raw)| (l, raw, None))?,
		};
		if let Some((ram, base)) = ram {
			let share = core_share(ram, base, &l.core);
			eprintln!("rac3: level {id}: core in RAM at {base:#x} matches the disc's in {:.0} % of the checked windows", share * 100.0);
			if share < 0.5 {
				return Err(format!("level {id}: the core in RAM is not this level's"));
			}
		}
		// [R3W11] Terrain chunks (chunks.rs): chunk 0 is the core's own head; another chunk is decoded from its own block.
		let blocks = rac_formats::rc2::level::chunk_blocks(&raw).unwrap_or_else(|e| {
			eprintln!("rac3: level {id}: terrain chunk table: {e}; the level keeps its first chunk");
			Vec::new()
		});
		let sigs: Vec<Option<crate::chunks::Sig>> = blocks.iter().map(|b| rac_formats::rc2::level::chunk_sig(b)).collect();
		let chunk = photo.map_or_else(||crate::chunks::pick(&sigs,want), |v|v.chunk);
		if chunk!=0 && sigs.get(chunk).and_then(|v|*v).is_none(){
			return Err(format!("level {id}: unavailable terrain block {chunk}"));
		}
		// [R3-ICE] The terrain lit by the game's own baked vertex colours when the RAM holds this block; else R&C1's formula.
		let block = match chunk {
			0 => l.terrain_block().ok(),
			k => blocks.get(k).map(|b| b.as_slice()),
		};
		let game = ram.zip(block).and_then(|((ram, base), b)| game_lit(&l, b, ram, base));
		let unlit = match (&game, block) {
			(Some((_, lit, total)), Some(b)) if lit < total => Some(Unlit { chunk, block: b.to_vec(), lit: *lit, total: *total, seen: None }),
			(None, Some(b)) if ram.is_some() => Some(Unlit { chunk, block: b.to_vec(), lit: 0, total: usize::MAX, seen: None }),
			_ => None,
		};
		let other = match (chunk, game.map(|g| g.0)) {
			(k, Some(t)) => Some((k, t)),
			(0, None) => None,
			(k, None) => match rac_formats::rc2::level::terrain_meshes_of(&l, &blocks[k]) {
				Ok(t) => Some((k, t)),
				Err(e) => {
					eprintln!("rac3: level {id}: terrain chunk {k} does not decode: {e}; using chunk 0");
					None
				}
			},
		};
		crate::chunks::register(id, sigs);
		// [b73 SH] Every chunk block of the level, for the crossing gate (`chunk_ready`).
		if let Ok(mut c) = CHUNK_BLOCKS.lock() {
			if c.0 != id || c.1.len() != blocks.len().max(1) {
				let first = l.terrain_block().ok().map(|b| std::sync::Arc::new(b.to_vec()));
				c.0 = id;
				c.1 = (0..blocks.len().max(1)).map(|k| if k == 0 { first.clone() } else { blocks.get(k).map(|b| std::sync::Arc::new(b.clone())) }).collect();
			}
		}
		let pictures = match pictures { Some(p) => p, None => Pictures::of(&l)? };
		crate::glow::truth(&l, &raw, &pictures.textures);
		let mut w = Self::from_pictures(&l, other, pictures)?;
		// [b17 A] The plants' collision: the core's for chunk 0, a streamed chunk's own block otherwise (veg.rs; b18 R2: kept per
		// level and chunk, a chunk crossing does not decode it again).
		w.coll = crate::veg::collision_cached(&l, &raw, w.chunk);
		if rac_engine::solid::live::on() {
			rac_engine::solid::live::ground(id, (0..blocks.len().max(1)).map(|k| crate::veg::collision_cached(&l, &raw, k)).collect());
		}
		w.unlit = unlit.filter(|u| u.chunk == w.chunk);
		Ok(w)
	}

	/// `other`: (chunk number, its terrain) instead of the core's own terrain.
	pub fn from_level(l: &Level, other: Option<(usize, Vec<Mesh>)>) -> Result<World, String> {
		Self::from_pictures(l, other, Pictures::of(l)?)
	}

	fn from_pictures(l: &Level, other: Option<(usize, Vec<Mesh>)>, pictures: Pictures) -> Result<World, String> {
		let id = l.id;
		let Pictures { mut textures, modes, repl } = pictures;
		let lights = rac_formats::rc2::gameplay::lights(&l.gameplay).unwrap_or_else(|e| {
			eprintln!("rac3: level {id}: lights: {e}");
			Vec::new()
		});
		let (chunk, terrain) = match other {
			Some(o) => o,
			None => (0, rac_formats::rc2::level::terrain_meshes(l)?),
		};
		// [b22 X, R3-18] The level classes' texture slots and the level's moby textures: scene.rs decodes a level class read from RAM with
		// them, not with the TEX0 words of the game's recycling VRAM ring (file_tex.rs).
		crate::file_tex::register(l, &textures);
		// [R3T] One tie per tie record (gameplay order, the game's colour index), neutral colours until the game's own arrive.
		let (mut ties, tie_cols) = crate::tiecol::placed(l, &lights).unwrap_or_else(|e| {
			eprintln!("rac3: level {id}: ties skipped: {e}");
			Default::default()
		});
		let shrubs = rac_formats::shrubs::lit_instances(l, &lights).unwrap_or_else(|e| {
			eprintln!("rac3: level {id}: shrubs skipped: {e}");
			Vec::new()
		});
		let boards = l.shrub_billboard_textures().unwrap_or_else(|e| {
			eprintln!("rac3: level {id}: shrub far pictures skipped: {e}");
			HashMap::new()
		});
		let mut sky = rac_formats::sky::sky(l).unwrap_or_else(|e| {
			eprintln!("rac3: level {id}: sky skipped: {e}");
			None
		});
		// [b76 TX] texture packs: the sky shells' replacements (as R&C2 world.rs; the engine finds the sky block's PCSX2 names).
		sky = sky.map(|s| rac_engine::texpack::extra_hd::hd_sky(l, s));
		if let (Some(s), Ok(bg)) = (sky.as_mut(), rac_formats::rc2::gameplay::background(&l.gameplay)) {
			s.colour = [bg[0], bg[1], bg[2], 255];
		}
		let lighting = lighting(l, lights);
		eprintln!("rac3: level {id}: terrain chunk {chunk}: {} terrain meshes, {} ties, {} shrubs, {} textures, sky {}, {} lights, fog {:?} {:?}", terrain.len(), ties.len(), shrubs.len(), textures.len(), sky.is_some(), lighting.lights.len(), lighting.fog_colour, lighting.fog);
		let split = crate::tie_modes::Split::prepare(&mut textures, &modes);
		let glow = crate::glow::runs(l, &terrain, &ties, &shrubs, &textures, &split);
		let placements = rac_formats::rc2::gameplay::tie_placements(&l.gameplay).unwrap_or_default();
		let classes: Vec<u32> = placements.iter().zip(tie_cols.placed()).filter_map(|(p, &ok)| ok.then_some(p.0)).collect();
		let (feet, strips) = crate::faded_feet::feet(&terrain, &ties, &classes, &textures, &modes);
		// Glow / reflection weights above still refer to the authored textures.
		for ((class, _), tie) in placements.iter().zip(tie_cols.placed()).filter_map(|(p, &ok)| ok.then_some(p)).zip(&mut ties) {
			tie.closed = crate::tie_modes::closed(&modes, *class);
			tie.closed.extend(strips.get(class).into_iter().flatten()); // [PC] faded feet stand down to their end; the haze fades them (faded_feet.rs)
			for mesh in &mut tie.lods {
				split.apply(*class, &mut mesh.faces);
			}
		}
		let tie_move = crate::tie_move::TieMove::new(&placements, tie_cols.placed());
		// [b73 S, R3-SPHERE] Ties no camera cell of the level shows (retail's tie draw: skipped when `mask[rec+0x11] & rec+0x10`
		// is 0, level 4 0x4c3864..0x4c38a0; the record bytes = the file mapping) are left out where the grid covers them.
		let mut occ = rac_formats::occlusion::Occlusion::hidden_by_design(l);
		// [b74 QA, G1] Default: each frame the mask the game's own tie draw used (tie_hide.rs `MaskReader` -> the engine's forced
		// mask, formats `Occlusion::with_retail_mask`), so a tie the camera's cell hides is left out as on the PS2 [C level 7 q69:
		// the wall over the lava sea]. Every tie keeps its own bytes then; one `design_bytes` would make UNMAPPED (named by no
		// cell, out of the grid) joins the hidden-by-design mask instead (`keep_ever`: the fallback and Culling Off draw it as b73 S).
		// RAC3_OCC=cell = b74 QS's probe of the grid lookup. OPT-IN for now (RAC3_OCC=game): it did not remove the G1 wall
		// and on level 4 3 tie
		// records keep file bytes where the game's record says unmapped (formats `tie_bytes`), which the game mask could hide.
		// Default = b73 S's hidden-by-design mask in every frame.
		let mode = std::env::var("RAC3_OCC").unwrap_or_default();
		let retail = mode == "game";
		let (mut hidden, mut keep) = (0, Vec::new());
		if let Ok(mut f) = crate::tie_hide::FILE_OCC.lock() {
			let mut it = ties.iter();
			*f = tie_cols.placed().iter().map(|&p| if p { it.next().map(|t| t.cull.occ) } else { None }).collect();
		}
		for t in &mut ties {
			let b = occ.design_bytes(t.cull.occ, t.cull.centre);
			hidden += !occ.ever_visible(b) as usize;
			if retail && b != t.cull.occ {
				keep.push(t.cull.occ);
			} else {
				t.cull.occ = b;
			}
		}
		for b in keep {
			occ.keep_ever(b);
		}
		let occ = if retail { occ.with_retail_mask() } else if mode == "cell" { occ.per_cell() } else { occ };
		let how = if retail { " (game mask)" } else if mode == "cell" { " (per cell)" } else { " (design)" };
		eprintln!("rac3: level {id}: occlusion {}{how}: {hidden} ties no camera cell shows are left out", if occ.enabled { "grid" } else { "none" });
		Ok(World { level: id, terrain, chunk, shrubs, boards, ties, tie_cols, tie_move, textures, sky, lighting, glow, repl, coll: None, occ, feet, unlit: None })
	}
}

/// The resident terrain block lies at the core base, where `chunks::ram_sig`
/// reads it [C q258: head {0x40, 0x22b, 20.0, 0x2b6} at core 0x914000]. None (the formula colours stay) when no fragment matches.
/// Also the count of fragments that took the game's colours and the fragment count ([b73 SH] native.rs decodes again when short).
fn game_lit(l: &Level, block: &[u8], ram: &[u8], base: u32) -> Option<(Vec<Mesh>, usize, usize)> {
	let img = ram.get((base & 0x01ff_ffff) as usize..)?;
	let lights = rac_formats::rc2::gameplay::lights(&l.gameplay).unwrap_or_default();
	match rac_formats::terrain::terrain_lit_game(block, img, 0, &lights) {
		Ok((t, n)) => {
			eprintln!("rac3: level {}: terrain colours: {n} of {} fragments from the game's RAM", l.id, t.len());
			let total = t.len();
			(n > 0).then_some((t, n, total))
		}
		Err(e) => {
			eprintln!("rac3: level {}: terrain colours from RAM: {e}; formula colours", l.id);
			None
		}
	}
}

/// [b73 SH] The terrain chunk blocks of the level last loaded (level, block per chunk; chunk 0 = the core's own head).
static CHUNK_BLOCKS: std::sync::Mutex<(usize, Vec<Option<std::sync::Arc<Vec<u8>>>>)> = std::sync::Mutex::new((usize::MAX, Vec::new()));

/// [b73 SH, R3-SHADOW-L9] How many fragments of `level`'s chunk `chunk` the game holds lit at the core base `base` of `ram` now, and
/// the fragment count (`rac_formats::terrain::terrain_game_ready`). None: that block is not known (no load of the level yet).
pub fn chunk_ready(level: usize, chunk: usize, ram: &[u8], base: u32) -> Option<(usize, usize)> {
	let b = {
		let c = CHUNK_BLOCKS.lock().ok()?;
		if c.0 != level {
			return None;
		}
		c.1.get(chunk)?.clone()?
	};
	let img = ram.get((base & 0x01ff_ffff) as usize..)?;
	Some(rac_formats::terrain::terrain_game_ready(&b, img))
}

/// The share of 64-byte windows of `core` that RAM holds at `base` + the same offset, over the part the game does not patch
/// [C our notes: Veldin 100 % equal from core + 0x220000 on, terrain and moby / shrub areas patched].
pub fn core_share(ram: &[u8], base: u32, core: &[u8]) -> f32 {
	let (lo, hi) = (core.len() / 4, core.len() * 3 / 4);
	let offs: Vec<usize> = (0..16).map(|k| (lo + (hi - lo) * k / 16) & !63).collect();
	let hit = offs.iter().filter(|&&o| ram.get(base as usize + o..base as usize + o + 64).is_some_and(|r| core.get(o..o + 64) == Some(r))).count();
	hit as f32 / offs.len() as f32
}

/// The level lights and fog as the engine's `Lighting` (as R&C2's).
fn lighting(l: &Level, lights: Vec<DirLight>) -> Lighting {
	let (colour, fog) = rac_formats::rc2::gameplay::fog(&l.gameplay).unwrap_or(([0.0; 3], [0.0, 1e9, 255.0, 255.0]));
	Lighting { fog_colour: colour.map(|c| c as u8), fog, lights, zones: Vec::new(), points: Vec::new(), point_grid: Vec::new() }
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn core_share_counts_equal_windows() {
		let core: Vec<u8> = (0..0x10000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8).collect();
		let mut ram = vec![0u8; 0x20000];
		ram[0x1000..0x11000].copy_from_slice(&core);
		assert_eq!(core_share(&ram, 0x1000, &core), 1.0);
		assert_eq!(core_share(&ram, 0x800, &core), 0.0);
	}

	/// The level settings block's first words of the levels in RC3_LEVELS (env RC3_ISO): where the fog lives.
	#[test]
	#[ignore]
	fn settings_words() {
		let iso = std::env::var("RC3_ISO").expect("RC3_ISO");
		for id in std::env::var("RC3_LEVELS").expect("RC3_LEVELS").split(',').filter_map(|x| x.parse::<usize>().ok()) {
			let Ok(l) = rac_formats::rc3::level::load_level(&iso, id) else { continue };
			let g = &l.gameplay;
			let s = u32::from_le_bytes(g[0..4].try_into().unwrap()) as usize;
			let w: Vec<String> = (0..16).map(|k| u32::from_le_bytes(g[s + k * 4..s + k * 4 + 4].try_into().unwrap())).map(|w| format!("{w:08x}")).collect();
			eprintln!("level {id}: settings at {s:#x}: {} fog {:?}", w.join(" "), lighting(&l, Vec::new()).fog);
			let ix: Vec<String> = l.index.chunks_exact(4).take(48).map(|c| format!("{:x}", u32::from_le_bytes(c.try_into().unwrap()))).collect();
			eprintln!("level {id}: index ({} bytes): {}", l.index.len(), ix.join(" "));
		}
	}

	/// The terrain chunks of the levels in RC3_LEVELS (env RC3_ISO): how many, whether each decodes, whether chunk 0 is the core's head.
	#[test]
	#[ignore]
	fn chunk_census() {
		let iso = std::env::var("RC3_ISO").expect("RC3_ISO");
		for id in std::env::var("RC3_LEVELS").expect("RC3_LEVELS").split(',').filter_map(|x| x.parse::<usize>().ok()) {
			let Ok((l, raw)) = rac_formats::rc3::level::load_level_image(&iso, id) else { continue };
			let blocks = rac_formats::rc2::level::chunk_blocks(&raw).unwrap_or_default();
			let head = l.terrain_block().map(|b| b[..0x50.min(b.len())].to_vec()).unwrap_or_default();
			let core_at = l.terrain_block().map(|b| b.as_ptr() as usize - l.core.as_ptr() as usize).unwrap_or(usize::MAX);
			eprintln!("level {id}: {} chunk blocks; core terrain at core+{core_at:#x}, {} meshes, sig {:x?}", blocks.len(), rac_formats::rc2::level::terrain_meshes(&l).map(|t| t.len()).unwrap_or(0), rac_formats::rc2::level::chunk_sig(&head).map(|s| s[..4].to_vec()));
			for (k, b) in blocks.iter().enumerate() {
				let n = rac_formats::rc2::level::terrain_meshes_of(&l, b).map(|t| t.len() as i64).unwrap_or(-1);
				eprintln!("  chunk {k}: {:#x} B, sig {:x?}, head equals the core's {}, {n} meshes", b.len(), rac_formats::rc2::level::chunk_sig(b).map(|s| s[..4].to_vec()), b.get(..0x50) == Some(&head[..]));
			}
		}
	}

	/// Veldin from the disc against the f19 dump (env RC3_ISO, RC3_RAM).
	/// Find-out: the material records of the tie classes (five A+D quadwords each) as the disc has them.
	#[test]
	#[ignore]
	fn tie_material_census() {
		let iso = std::env::var("RC3_ISO").expect("RC3_ISO");
		for id in std::env::var("RC3_LEVELS").expect("RC3_LEVELS").split(',').filter_map(|x| x.parse::<usize>().ok()) {
			let l = rac_formats::rc3::level::load_level(&iso, id).unwrap();
			for e in l.table(0x20, 32).unwrap() {
				let w = |b: &[u8], o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap());
				let (start, class) = (w(e, 0) as usize, w(e, 4));
				let data = l.block(start).unwrap();
				let (n, at) = (data[0xf] as usize, w(data, 0x1c) as usize);
				for k in 0..n {
					let r = &data[at + k * 80..at + k * 80 + 80];
					let words: Vec<String> = (0..20).map(|i| format!("{:x}", w(r, i * 4))).collect();
					eprintln!("level {id} tie {class} material {k} texture {}: {}", e[16 + k], words.join(" "));
				}
			}
		}
	}

	#[test]
	#[ignore]
	fn veldin_loads_and_matches_ram() {
		let ram = std::fs::read(std::env::var("RC3_RAM").expect("RC3_RAM")).unwrap();
		let w = World::load(&std::env::var("RC3_ISO").expect("RC3_ISO"), 1, Some((&ram, 0x922000)), None).unwrap();
		assert!(!w.terrain.is_empty() && !w.textures.is_empty());
	}
}
