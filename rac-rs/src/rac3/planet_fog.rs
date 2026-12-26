//! [PC] R&C3's volumetric fog per level (`Looks::air`, build 17 item 6; R&C2: rac2/planet_fog.rs). The engine's volume
//! (engine/viewer/volfog/density.rs `level_params`) is driven by the level's retail fog (`rc2::gameplay::fog`, the same block on
//! R&C3: weight = (255 - fog[3]) / 255) times `air`; with `retail_fog_shape` (looks.rs, as R&C2) the sky stays clear and the
//! air starts at the retail fog's near distance, so the volume only gives depth to the haze the PS2 picture already paints.
//!
//! `air` 1 only on the outdoor levels whose PS2 picture shows the retail fog as open-air haze over distance:
//!   1 Veldin (warm dust haze over the canyon, weight 0.45), 2 Florana (green jungle haze, 0.65), 5 Daxx (grey haze over the
//!   harbour town, 0.30), 11 (blue city with a dusk sky behind the towers, 0.30), 14 (grey-teal plaza haze, 0.75), 16 (blue haze
//!   between the skyscrapers, 0.30), 17 (purple dusk haze round the airship, 0.60), 26 Metropolis (pale city haze, 0.20).
//! [b18 R2, review 17 B M1] and only where `planet_sun::LEVELS` has a sun (`planet_sun::sun_level`): the one per-level truth. Level 11
//! is the open dusk sky of t17_11 f002931 (PS2 picture: clouds over the blue towers), which package S's table lists as Indoor in
//! build 17: while it does, 11 gets no air.
//! Every other level keeps the PS2 look (`air` 0):
//!   - space / ship levels 3, 23, 27 (stars or a ship hull behind; R&C2's wave-1 lesson: a volume lays a band over a starfield);
//!   - the halls 6, 7, 8, 10, 20, 21, 24, 28: their fog is a coloured room tint (red, deep blue, orange, magenta, black), not
//!     air; a volume in a closed room would flood it with that colour;
//!   - [b24 V4] 17 (the airship town): the volume laid a pale yellow-green haze over the far scenery where the PS2 picture has the
//!     retail fog's dark purple. It was listed
//!     as `17 (purple dusk haze round the airship, 0.60)` above: the retail fog IS that purple, the volume only washed it out;
//!   - 22, the industrial city under a night sky (tour t17s_22 n000110): a dusk level by the sun table, but its dark fog is a night
//!     tint near the lamps, not haze over distance;
//!   - the skydives 9, 12, 29 (the spawn of these levels): the game draws its own dust / cloud layers the camera falls through;
//!   - 4 (the picture at spawn is the save box: no view of the level was had), 13, 18, 19 (weights 0.05 / 0.02 / 0.03: under or at
//!     the engine's 0.04 floor, nothing to give depth to);
//!   - the vid-comics 30..36 (side view, black fog = the comic frame's dark edge).

/// The levels whose PS2 picture shows open-air haze (see the module notes).
pub const HAZE: [usize; 7] = [1, 2, 5, 11, 14, 16, 26];

/// Open-air haze 0..1 on top of the retail fog weight: 1 on the fitted haze levels that have a sun (`planet_sun::sun_level`), 0 (the
/// retail fog as it is) elsewhere.
pub fn air(level: usize) -> f32 {
	if let Some(v) = crate::v4_dbg::air_override(level) {
		return v;
	}
	if HAZE.contains(&level) && crate::planet_sun::sun_level(level) {
		1.0
	} else {
		0.0
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn haze_levels_get_air_and_everything_else_keeps_the_retail_fog() {
		for lv in 0..40 {
			assert_eq!(air(lv), if HAZE.contains(&lv) && crate::planet_sun::sun_level(lv) { 1.0 } else { 0.0 }, "level {lv}");
		}
		for lv in [3, 6, 7, 8, 9, 10, 12, 17, 20, 21, 22, 23, 24, 27, 28, 29, 30, 33, 35, 36] {
			assert_eq!(air(lv), 0.0, "level {lv}: space, hall, skydive or vid-comic");
		}
		assert!((0..=41).filter(|&l| crate::planet_sun::kind(l) == crate::planet_sun::Kind::Space).all(|l| air(l) == 0.0), "a space level never gets air");
		// The retail fog weights (k14s logs; engine volfog/density.rs `fog_weight` = (fog[2] - fog[3]) / 255, nothing under 0.04):
		// every haze level has a weight the volume acts on.
		let w = |min: f32| (255.0 - min) / 255.0;
		for (lv, min) in [(1, 140.25), (2, 89.25), (5, 178.5), (11, 178.5), (14, 63.75), (16, 178.5), (26, 204.0)] {
			assert!(HAZE.contains(&lv) && w(min) >= 0.04, "level {lv}");
		}
	}
}
