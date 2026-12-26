//! Surface materials for PAL water patches, native lakes and terrain. Several
//! scenes submit both liquids and unrelated particles through VU program 10.
//! Classification uses the submitted texture, tint and blend before the engine
//! tests geometry. The original base draw remains even for unclassified effects.
#[path = "water_surface.rs"]
mod water_surface;
pub use water_surface::surface;

use rac_engine::gfx::Graphics;
use rac_engine::pcopts::PcOptions;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Main liquid or haze, independent of how the level draws it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
	Water,
	Sludge,
	Lava,
	Plasma,
	Molten,
	Dust,
}

/// (level, kind): only levels proven above (the second column's tag is in the module doc).
// Florana also has the native class 0xb37 lake (lake.rs).
// [b73 Z2, R3-LIQUID-SHADER] Level 18's purple sea is no program-10 batch but the class 0xb37 harbour surface (harbour.rs, z 92,
// "native harbour at [482, 240, 92]") drawn as fogged quads (lake.rs water_key TEX): its kind names the liquid look the water pass
// gives those quads (`liquid`). Purple with ripple rings round the sand islands [C free-camera sweep runs b73Z2a_l18] = toxic sludge [I].
pub const KINDS: [(usize, Kind); 19] = [
	(2, Kind::Water), (4, Kind::Water), (5, Kind::Water), (6, Kind::Sludge),
	(7, Kind::Lava), (8, Kind::Sludge), (9, Kind::Sludge), (10, Kind::Lava),
	(12, Kind::Water), (13, Kind::Sludge), (17, Kind::Sludge), (18, Kind::Sludge),
	(20, Kind::Molten), (21, Kind::Plasma), (22, Kind::Molten), (28, Kind::Sludge),
	(29, Kind::Dust), (34, Kind::Molten), (35, Kind::Water),
];

/// The primary kind of `level`'s surface (None = not known: PS2 look).
pub fn kind(level: usize) -> Option<Kind> {
	KINDS.iter().find(|k| k.0 == level).map(|k| k.1)
}

/// [b70 L, R3-LIQUIDS] Water the game draws as LEVEL TERRAIN (no program 10, no moby program): (level, terrain texture keys =
/// `texture_key(Terrain, i)`).
/// The engine's
/// water pass draws these faces as still water drawn opaque.
/// [b73 L2] R3-LIQUID-SHADER: one list for every liquid drawn as terrain, (level, [(key, kind)]): kind None = water, Some(l) = the
/// engine's look of that liquid over the game's texture (`Gpu::set_terrain_liquids`; plasma / molten take `Liquid::Lava` as
/// `liquid`). Only keys proven by a picture go here.
pub const TERRAIN_LIQUIDS: [(usize, &[(u32, Option<rac_engine::looks::Liquid>)]); 1] = [(14, &[(0x1, None), (0x2, None), (0x7, None), (0x14, None)])];

/// The terrain texture keys of `level` that are a liquid, with their kind (empty = none).
pub fn terrain_liquids(level: usize) -> &'static [(u32, Option<rac_engine::looks::Liquid>)] {
	TERRAIN_LIQUIDS.iter().find(|t| t.0 == level).map_or(&[], |t| t.1)
}

/// [b73 L] Levels whose class 0xb37 lake is drawn natively as water by dust.rs's two-pass surface
pub const LAKE_WATER: [usize; 1] = [19];

/// Water treatment of the primary patch set.
pub fn liquid(level: usize) -> Option<rac_engine::looks::Liquid> {
	use rac_engine::looks::Liquid;
	match kind(level)? {
		Kind::Lava => Some(Liquid::Lava),
		Kind::Plasma => Some(Liquid::Plasma),
		Kind::Molten => Some(Liquid::Molten),
		Kind::Water if level == 35 => Some(Liquid::ColdWater),
		Kind::Sludge => Some(Liquid::Sludge),
		Kind::Water | Kind::Dust => None,
	}
}

/// The level's program-10 batches are a liquid (water or another): the water pass takes them.
fn fogged_liquid(level: usize) -> bool {
	kind(level) == Some(Kind::Water) || liquid(level).is_some()
}

/// The Enhanced water pass runs on this level: its batches, its native lake or its terrain water are a proven liquid.
pub fn enhanced(level: usize) -> bool {
	fogged_liquid(level) || LAKE_WATER.contains(&level) || !terrain_liquids(level).is_empty() || !crate::moby_liquids::of(level).is_empty()
}

/// The fogged quads of an Enhanced level whose program-10 batches are not a proven liquid (only its terrain or its lake is): the
/// water pass takes none of them (`Looks::water_quad_texture` names a key no quad has).
pub fn fogged_not_water(level: usize) -> bool {
	enhanced(level) && !fogged_liquid(level)
}

/// The level in the renderer (host.rs `take_world`: `set_level(w.level)`); `usize::MAX` = none.
static LEVEL: AtomicUsize = AtomicUsize::new(usize::MAX);

pub fn set_level(level: usize) {
	LEVEL.store(level, Ordering::Relaxed);
}

pub fn level() -> usize {
	LEVEL.load(Ordering::Relaxed)
}

/// `Looks::known_tide`: no R&C3 sea has a measured tide [?]; the engine finds the tide-free height itself.
pub fn known_tide(_level: usize) -> Option<(f32, f32)> {
	None
}

/// `Looks::split_water_quads`: the level's quads are several meshes at several heights (height runs, one plane each).
pub fn split_water_quads(level: usize) -> bool {
	enhanced(level)
}

/// `Looks::water_before_mobies`: retail draws the fogged water after the terrain and ties, before the moby batches (R&C2) [I for R&C3].
pub fn water_before_mobies(level: usize) -> bool {
	enhanced(level)
}

/// The water part of the Graphics verdict (options.rs `verdict`, after the lighting row): R&C2's rule (Water follows the row, High by
/// default, needs Lighting Enhanced) and only on a level whose batches are water. Waves: key `waves`, On by default.
pub fn fill(g: Graphics, o: &PcOptions) -> Graphics {
	let q = if g.lighting != 0 && enhanced(level()) { o.water.map_or(3, |v| v.min(3)) } else { 0 };
	Graphics { water: q != 0, water_q: q, waves: o.waves.unwrap_or(true), ..g }
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn only_proven_water_levels_get_the_enhanced_pass() {
		for lv in 0..40 {
			assert_eq!(enhanced(lv), matches!(lv, 2 | 4 | 5 | 6 | 7 | 8 | 9 | 10 | 12 | 13 | 14 | 17 | 18 | 19 | 20 | 21 | 22 | 27 | 28 | 34 | 35), "level {lv}");
			assert_eq!(split_water_quads(lv), enhanced(lv));
			assert_eq!(fogged_not_water(lv), matches!(lv, 14 | 19 | 27), "levels 14 / 19 / 27: only the terrain / lake / moby liquid is");
		}
		assert_eq!(liquid(7), Some(rac_engine::looks::Liquid::Lava));
		assert_eq!(liquid(28), Some(rac_engine::looks::Liquid::Sludge));
		assert_eq!(liquid(29), None, "dust haze is no liquid");
		assert_eq!(liquid(2), None, "water keeps the water look");
		assert_eq!(terrain_liquids(14), &[(0x1, None), (0x2, None), (0x7, None), (0x14, None)]);
		assert!(terrain_liquids(28).is_empty(), "level 28's sludge is program 10, no terrain");
		assert!(terrain_liquids(27).is_empty(), "q323's green layer is moby 0x19d5, no terrain (b73 L2)");
		assert_eq!(kind(28), Some(Kind::Sludge));
		assert_eq!(liquid(18), Some(rac_engine::looks::Liquid::Sludge), "level 18's purple harbour sea (b73 Z2)");
		assert_eq!(kind(29), Some(Kind::Dust));
		assert_eq!(kind(2), Some(Kind::Water));
	}

	#[test]
	fn the_verdict_needs_lighting_and_a_water_level() {
		let lit = Graphics { lighting: 1, ..Graphics::CLASSIC };
		let o = PcOptions::default();
		set_level(35);
		let g = fill(lit, &o);
		assert!(g.water && g.water_q == 3 && g.waves);
		assert!(!fill(Graphics::CLASSIC, &o).water, "Classic lighting: no improved water");
		let mut off = PcOptions::default();
		off.water = Some(0);
		off.waves = Some(false);
		let g = fill(lit, &off);
		assert!(!g.water && g.water_q == 0 && !g.waves);
		set_level(29);
		assert!(!fill(lit, &o).water, "dust haze is no water");
		set_level(usize::MAX);
	}
}
