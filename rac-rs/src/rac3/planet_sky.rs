//! [PC] R&C3's sky looks per level (build 17 items 5 and 7; R&C2: rac2/planet_sky.rs, rac2/planet_clouds.rs): sun rays, star
//! twinkle, volumetric clouds.
//!
//! [b18 R2, review 17 B M1] ONE per-level truth: the kind of each level is `planet_sun::LEVELS` (package S's table). Sun rays,
//! the open-air haze (planet_fog.rs) and the clouds act only on its sun / dusk levels (`planet_sun::sun_level`); halls, ship
//! insides, space and the vid-comics get none, whatever an older table here said (build 17 had its own OUTDOOR list with the
//! space flight 12 and level 11, and no 22).
//!
//! Sun rays (`Looks::rays_from_key`): where package S fitted a painted sun (`Looks::sky_sun`) the rays come from it anyway; on the
//! other sun / dusk levels from the level's key light (the light the world shadows take). No own sun disc (`sun_disc` false, the
//! painted skies keep theirs) and every retail sky shell stays (`sky_mask` 0).
//!
//! Stars: the engine's starfield finds a level's star textures by itself (engine/viewer/starfield.rs `detect`, as on R&C2); only the
//! twinkle depth is R&C3's: the space levels (`Kind::Space`) dip softly (R&C1 / R&C2's 0.2), everything else fully (the engine
//! default 0.35).
//!
//! Clouds: no default (as R&C2): the volumetric cloud sky starts only with the file's `clouds=` key or a preset; the look per
//! planet is planet_clouds.rs; `cloudlook=fair` = one fair-weather look on the day planets (R&C2's key).

use crate::planet_sun::{kind, sun_level, Kind};
use rac_engine::looks::CloudLook;
use std::sync::atomic::{AtomicBool, Ordering};

#[path = "planet_clouds.rs"]
mod planet_clouds;

/// Sun rays from the key light where no painted sun is known: the day (`Kind::Sun`) levels of `planet_sun::LEVELS` only. [b19 F,
/// review 18 B m4] Not the dusk levels: 22 is a night city with a moon and 11 lights from straight overhead; no PS2 picture shows a
/// key light there to cast rays from (the painted dusk 17 keeps rays from its painting, `Looks::sky_sun`).
pub fn rays_from_key(level: usize) -> bool {
	kind(level) == Kind::Sun
}

/// The twinkle dip depth: the space levels softly, the rest fully (the engine default).
pub fn twinkle(level: usize) -> f32 {
	if kind(level) == Kind::Space {
		0.2
	} else {
		0.35
	}
}

/// The cloud look of `level` under the cloud mode `fair` (pure): per planet (`planet_clouds::look`), or FAIR on the day planets;
/// never on a level without a sun.
pub fn clouds_in(level: usize, fair: bool) -> Option<CloudLook> {
	if !sun_level(level) {
		return None;
	}
	if fair {
		return planet_clouds::DAY.contains(&level).then_some(planet_clouds::FAIR);
	}
	planet_clouds::look(level)
}

/// `Looks::clouds` (drawn only when the file asks for clouds): `clouds_in` under the mode `set_cloud_mode` last stored.
pub fn clouds(level: usize) -> Option<CloudLook> {
	clouds_in(level, FAIR_ONLY.load(Ordering::Relaxed))
}

/// The sea of clouds below the city (levels 16 and 26, one city): the console's lowest shell there is one picture of grey-white clouds
/// that turns [C: sky block, shell 6 from -57 to 3 degrees].
pub fn cloud_sea(level: usize) -> Option<rac_engine::looks::CloudSea> {
	matches!(level, 16 | 26).then_some(rac_engine::looks::CloudSea {
		lit: [0.78, 0.84, 0.90],
		dark: [0.36, 0.46, 0.58],
		far: [0.62, 0.74, 0.84],
		sun: [0.552, -0.452, 0.700],
		over: 15.,
		swell: 0.72,
		soft: 11.,
		wind: 200.,
	})
}

/// pc_options key (R&C2's): `cloudlook=fair` keeps one fair-weather look on the day planets; anything else = per planet.
pub const KEY_LOOK: &str = "cloudlook";
static FAIR_ONLY: AtomicBool = AtomicBool::new(false);

/// Whether the file's `cloudlook=` value asks for the fair-weather look (pure).
pub fn fair_mode(v: Option<&str>) -> bool {
	v.is_some_and(|v| v.trim().eq_ignore_ascii_case("fair"))
}

/// Called by `opt_rows_atmo::init` (options.rs `apply`: at the start and after every change, not per verdict) with the file's
/// `cloudlook=` value.
pub fn set_cloud_mode(v: Option<&str>) {
	FAIR_ONLY.store(fair_mode(v), Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
	use super::*;

	/// Review 17 B M1: rays, haze and clouds only where `planet_sun::LEVELS` has a sun; the build 17 disagreements settled.
	#[test]
	fn sky_follows_the_sun_table() {
		for lv in 0..=41 {
			let sunless = crate::planet_sun::sunless(lv);
			assert!(!rays_from_key(lv) || !sunless, "level {lv}: rays only on sun levels");
			assert_eq!(rays_from_key(lv), kind(lv) == Kind::Sun, "level {lv}: rays from the key light on the day levels");
			for fair in [false, true] {
				assert!(clouds_in(lv, fair).is_none() || !sunless, "level {lv}: clouds on a sunless level");
			}
			assert!(crate::planet_fog::air(lv) == 0.0 || !sunless, "level {lv}: haze on a sunless level");
		}
		// The space flight 12 had rays in build 17 (A's OUTDOOR list); the night city 22 and the overhead-lit 11 get none (b19 F).
		assert!(!rays_from_key(12) && !rays_from_key(22) && !rays_from_key(11) && crate::planet_sun::kind(22) == Kind::Dusk);
		for lv in [3, 6, 7, 8, 10, 12, 20, 21, 23, 24, 27, 28, 30, 31, 32, 33, 34, 35, 36] {
			assert!(!rays_from_key(lv) && clouds_in(lv, false).is_none(), "level {lv}: no open sky");
		}
	}

	#[test]
	fn twinkle_and_cloud_looks() {
		for lv in 0..=41 {
			assert_eq!(twinkle(lv), if kind(lv) == Kind::Space { 0.2 } else { 0.35 }, "level {lv}");
			if let Some(k) = clouds_in(lv, false) {
				assert!(k.top > k.base && k.mid > k.top && k.high > k.mid && [k.cu, k.sc, k.ac, k.ci, k.cc, k.tower].iter().all(|c| (0.0..=1.0).contains(c)), "level {lv}");
			}
		}
		assert_eq!(twinkle(3), 0.2);
		assert_eq!(twinkle(1), 0.35);
		// The fair mode is a parameter (review 17 B m4: no global written by a test or a verdict).
		assert!(planet_clouds::DAY.iter().all(|&l| clouds_in(l, true).is_some()));
		assert!((0..=41).filter(|l| !planet_clouds::DAY.contains(l)).all(|l| clouds_in(l, true).is_none()));
		assert!(fair_mode(Some(" Fair ")) && !fair_mode(Some("planet")) && !fair_mode(None));
	}

	/// Sheet input (RC3_ISO = the R&C3 PAL disc; RC3_DUMP = an output folder): every sky texture of every level as
	/// `<lv>_<key>_WxH.rgba`, the untextured shells' mean colour and the background colour in `<lv>_info.txt`, and the tie / shrub
	/// textures of the ice-cave vid-comic 35 as `ice35_<key>_<faces>_WxH.rgba`.
	#[test]
	#[ignore = "reads the R&C3 disc (RC3_ISO), writes RC3_DUMP"]
	fn sky_texture_dump() {
		let iso = std::env::var("RC3_ISO").expect("RC3_ISO");
		let dir = std::path::PathBuf::from(std::env::var("RC3_DUMP").expect("RC3_DUMP"));
		std::fs::create_dir_all(&dir).unwrap();
		let raw = |t: &rac_formats::level::Texture| -> Vec<u8> { t.rgba.iter().flatten().copied().collect() };
		for id in (1..=36).filter(|l| *l != 15 && *l != 25) {
			let Ok((l, _)) = rac_formats::rc3::level::load_level_image(&iso, id) else { continue };
			let mut info = String::new();
			match rac_formats::sky::sky(&l) {
				Ok(Some(s)) => {
					info += &format!("colour {:?} shells {} untextured {:?}\n", s.colour, s.meshes.len(), s.untextured);
					for (i, c) in s.colours.iter().enumerate() {
						let n = c.len().max(1) as f32;
						let m: [f32; 4] = std::array::from_fn(|k| c.iter().map(|v| v[k]).sum::<f32>() / n);
						info += &format!("shell {i}: mean rgba {m:.2?}\n");
					}
					for (k, t) in &s.textures {
						std::fs::write(dir.join(format!("{id:02}_{k:05x}_{}x{}.rgba", t.w, t.h)), raw(t)).unwrap();
					}
				}
				Ok(None) => info += "no sky\n",
				Err(e) => info += &format!("sky error {e}\n"),
			}
			std::fs::write(dir.join(format!("{id:02}_info.txt")), info).unwrap();
			if id == 35 {
				let Ok(w) = crate::world::World::from_level(&l, None) else { continue };
				let mut faces: std::collections::HashMap<u32, usize> = Default::default();
				for m in w.ties.iter().map(|t| &t.lods[0]).chain(w.shrubs.iter().map(|s| &s.mesh)) {
					for (k, _) in &m.faces {
						*faces.entry(rac_formats::shrubs::bare_key(*k)).or_default() += 1;
					}
				}
				for (k, t) in w.textures.iter().filter(|(k, _)| matches!(**k >> 16, 2 | 3)) {
					let n = faces.get(k).copied().unwrap_or(0);
					std::fs::write(dir.join(format!("ice35_{k:05x}_{n}_{}x{}.rgba", t.w, t.h)), raw(t)).unwrap();
				}
			}
		}
	}
}
