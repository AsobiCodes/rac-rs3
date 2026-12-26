//! [PC] Build 17: R&C3's per-level looks (`Pack::looks`, engine looks.rs): the sun and world shadows (package S, planet_sun.rs),
//! the air, sky, clouds, stars, ice and plants (package A, planet_fog.rs / planet_sky.rs / planet_ice.rs / veg.rs) and the water
//! (package W, water_looks.rs). Every other field keeps the engine's neutral default (`NONE`): a level with no fitted entry keeps
//! the PS2 look.
use rac_engine::looks::{Looks, NONE};

pub static LOOKS: Looks = Looks {
	fur: Some((&crate::fur_zones::PARTS, crate::fur_zones::zone)),
	lawn_field: true,
	// package S: the sun per level, world shadows on every sun / dusk level (planet_sun.rs `LEVELS`)
	sun_mobys_only: crate::planet_sun::mobys_only,
	sun_small_casters: crate::planet_sun::sun_small_casters,
	sun_min_rise: crate::planet_sun::sun_min_rise,
	sun_face_test: crate::planet_sun::sun_face_test,
	sun_roof_free: crate::planet_sun::sun_roof_free, // [b75 SH] G8: no cast sun shadow under a roof
	sun_far: crate::planet_sun::sun_far, // [b75 SH2] the far cascade (shadows past 110 m)
	sky_sun: crate::planet_sun::sky_sun,
	sky_key: crate::planet_sun::sky_key,
	// The two measured painted suns already guide shadows. Align the
	// enhanced key light, water highlights and reflected sky with them.
	sky_key_lit: crate::planet_sun::sky_key,
	sky_key_water: crate::planet_sun::sky_key,
	sunless: crate::planet_sun::sunless,
	// package A: rays on the outdoor levels, haze, clouds, stars, ice and plants
	rays_from_key: crate::planet_sky::rays_from_key,
	air: crate::planet_fog::air,
	far_air: |level| if level < 30 { 0.4 } else { 1.0 }, // the player: see further; 30.. = the comics, whose black fog is the picture's frame
	retail_fog_shape: |_| true, // as R&C2: the sky stays clear of the volume, the air starts at the retail fog's near distance
	twinkle: crate::planet_sky::twinkle,
	clouds: crate::planet_sky::clouds,
	cloud_sea: crate::planet_sky::cloud_sea,
	ice_keys: crate::planet_ice::ice_keys,
	swamp: crate::veg::swamp,
	// Draw order belongs to the engine. The pack identifies the surfaces and materials.
	advanced_liquids: true,
	// Studio grades, not room IDs. Maps 02, 04, 05, 12, 17 and offshore arenas.
	scenic_water: |grade| matches!(grade, 3 | 4 | 5 | 12 | 16 | 40 | 41 | 45 | 47 | 50 | 51 | 55),
	sludge_air: |level| match level {
		6 | 10 | 13 | 17 => Some([0.48, 0.391, 0.122]),
		18 => Some([0.343, 0.217, 0.419]),
		8 | 9 | 27 | 28 => Some([0.207, 0.396, 0.13]),
		_ => None,
	},
	quad_surface: Some(crate::water_looks::surface),
	before_haze: crate::orb_layers::before_haze,
	known_tide: crate::water_looks::known_tide,
    // These are the offshore surfaces enabled by the pack's sh_offshore.
    studio_offshore: |level| matches!(level, 9 | 29),
    // Opaque harbours and the separate sea beneath the dive clouds.
    // Map 17: pale crystals all over the start (0174, the player: out with them).
    no_far_rocks: |level| level==17,
    open_swell: |level| match level { 5 => 1.0, 12 => 0.62, 14 => 0.43, 9 | 29 => 0.88, _ => 0. },
    original_shape: crate::own_places::boxes,
    original_tone: crate::own_places::tone,
    original_tint: crate::own_places::tint,
    soft_plates: |map| if map == 18 { &[("B/props", 8)] } else { &[] }, // the desert's blown sand with stones (shrub 3342)
    room_hue: crate::own_places::room_hue,
    offshore_layers: |level| matches!(level, 9 | 14 | 29).then_some(crate::lake::OFFSHORE_LAYERS),
	split_water_quads: crate::water_looks::split_water_quads,
	// [b71 C2] level 22: the green haze pane (a blended moby) lies over the lava / far scenery quads (as the PS2 picture)
	quads_before_blend: |l| l == 22,
	water_quad_texture: crate::lake::water_key,
	// [b72 W3] R3-LAVA-WATER: the opaque 0xb37 surface hides the fogged quads under it (level 2: the lava pools below the swamp)
	water_covers_below: crate::lake::covers_below,
	// [b18 E2] the native retail glow also under Enhanced (the post chain has no glow mask of its own; S2 finding 2)
	retail_glow_post: |_| true,
	..NONE
};

#[cfg(test)]
mod tests {
	/// [b18 E2] R&C3 keeps its native retail glow under the Enhanced image on every level; the engine default (R&C1 / R&C2) does not.
	#[test]
	fn retail_glow_stays_under_enhanced() {
		assert!((0..40).all(|l| (super::LOOKS.retail_glow_post)(l)));
		assert!((0..40).all(|l| !(rac_engine::looks::NONE.retail_glow_post)(l)));
	}
}
