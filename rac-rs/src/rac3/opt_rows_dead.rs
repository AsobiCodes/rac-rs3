//! [PC] [b20 F1, review 19 B m4] The Graphics / Game rows that do nothing on the level in the window, beyond Water / Waves / World
//! shadows (opt_rows_water.rs `dead_on`): Vegetation where no grass grows (veg.rs `grows`), Snow & sand and Craters where the loaded
//! world has no listed sand (ground.rs `ROWS`), Metal where it has no listed metal texture (metal_mat.rs
//! `METAL_TEXTURES`). The texture facts are taken once per loaded world (scene_load.rs `prepare` -> `install`), by
//! the engine's texture identity (metalfx `texture_hash`: FNV-1a over w, h and RGB). A level whose world was not seen yet greys
//! none of the texture rows (unknown = live).
use rac_formats::level::Texture;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

/// The facts of the last loaded world: (level, has listed metal, has listed sand).
static FACTS: Mutex<Option<(usize, bool, bool)>> = Mutex::new(None);
/// Bumped by every `note_world` (opt_rows_water.rs `follow` writes the dims again when it changes).
static GEN: AtomicUsize = AtomicUsize::new(0);

/// The engine's texture identity (metal_mat.rs / ground.rs rows use it).
pub fn texture_hash(t: &Texture) -> u64 {
	rac_engine::viewer::metal_texture_hash(t)
}

/// (has listed metal, has listed sand) of a texture set (pure).
pub fn facts_of<'a>(textures: impl Iterator<Item = &'a Texture>) -> (bool, bool) {
	let (mut metal, mut sand) = (false, false);
	for t in textures {
		let h = texture_hash(t);
		metal |= crate::metal_mat::METAL_TEXTURES.binary_search_by_key(&h, |r| r.0).is_ok();
		sand |= crate::ground::ROWS.iter().any(|r| r.tex == h);
		if metal && sand {
			break;
		}
	}
	(metal, sand)
}

/// Only publish the loader's result when this scene actually becomes visible.
/// A load can be superseded while a different planet is still on screen.
pub fn note_world(level: usize, (metal, sand): (bool, bool)) {
	if let Ok(mut f) = FACTS.lock() {
		*f = Some((level, metal, sand));
	}
	GEN.fetch_add(1, Ordering::Relaxed);
	eprintln!("rac3: rows: level {level}: listed metal {metal}, listed sand {sand}");
}

/// The generation of the facts (changes with every loaded world).
pub fn generation() -> usize {
	GEN.load(Ordering::Relaxed)
}

/// The texture facts of `level` (None: that level's world was not seen).
fn facts(level: usize) -> Option<(bool, bool)> {
	FACTS.lock().ok().and_then(|f| *f).filter(|f| f.0 == level).map(|f| (f.1, f.2))
}

/// The extra rows greyed on `level` (pure given `facts`): (row id, greyed).
pub fn dead_with(level: usize, facts: Option<(bool, bool)>) -> [(&'static str, bool); 3] {
	let no_sand = facts.is_some_and(|f| !f.1);
	[
		("vegetation", !crate::veg::grows(level)),
		(crate::opt_rows_ground::SNOW.id, no_sand),
		(crate::opt_rows_ground::ID_CRATERS, no_sand),
	]
}

/// `dead_with` on the facts of the last loaded world.
pub fn dead_on(level: usize) -> [(&'static str, bool); 3] {
	dead_with(level, facts(level))
}

/// No level in the window: nothing greyed.
pub fn none() -> [(&'static str, bool); 3] {
	dead_with(0, None).map(|(id, _)| (id, false))
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn dead_rows_by_level_and_world() {
		let d = dead_with(5, Some((true, false)));
		assert_eq!(d.map(|x| x.1), [false, true, true], "Daxx has grass but no listed sand");
		let d = dead_with(18, Some((true, true)));
		assert_eq!(d.map(|x| x.1), [true, false, false], "desert battle area: sand, no grass");
		assert!(dead_with(17, None)[1..].iter().all(|x| !x.1), "an unseen world greys no texture row");
		assert!(none().iter().all(|x| !x.1));
		assert_eq!(dead_with(1, None).map(|x| x.0), ["vegetation", "snow", "cratercoll"]);
	}

	#[test]
	fn facts_by_texture_identity() {
		let t = Texture { w: 1, h: 1, rgba: vec![[1, 2, 3, 255]] };
		assert_eq!(facts_of([&t].into_iter()), (false, false), "an unlisted texture");
		// The listed identities are the hash of real level textures: a set holding none of them says no.
		assert_eq!(texture_hash(&t), texture_hash(&Texture { w: 1, h: 1, rgba: vec![[1, 2, 3, 0]] }), "alpha is not in the identity");
	}

	/// The disc's levels 1 / 18 have listed sand and metal, level 5 only metal (RC3_ISO, else the dev PC's copy; returns without it).
	#[test]
	fn facts_of_real_levels() {
		let iso = std::env::var("RC3_ISO").unwrap_or_else(|_| "./full/rc3_pal.iso".into());
		if !std::path::Path::new(&iso).is_file() {
			return;
		}
		for (id, want) in [(1, (true, true)), (18, (true, true)), (5, (true, false))] {
			let Ok((l, _)) = rac_formats::rc3::level::load_level_image(&iso, id) else { continue };
			let tex = l.all_textures().expect("textures");
			assert_eq!(facts_of(tex.values()), want, "level {id}");
		}
	}
}
