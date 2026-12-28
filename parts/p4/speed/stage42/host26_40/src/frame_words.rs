//! Who owns which word of the frame uniform behind the flash bins and the 256 words of metal codes: `mk` (4 vec4) and `space` (6 vec4) of the
//! shaders. A word given twice compiles and spoils one of the two pictures in silence
//! So: a new value takes a free word HERE, and every writer names its row. An overlap does not compile.
use crate::metal;

/// Name for people, first word, number of words.
pub(crate) struct Row(&'static str, usize, usize);
impl Row {
	/// The place in `Renderer::params`.
	pub(crate) const fn at(&self) -> usize { metal::OFFSET + metal::CODES + self.1 }
	pub(crate) const fn range(&self) -> std::ops::Range<usize> { self.at()..self.at() + self.2 }
}

/// mk[0] to mk[2]: zenith, 1; horizon, strength of the reflections; ground, 0 (metal.rs `set_metal_sky` writes all twelve).
pub(crate) const METAL_SKY: Row = Row("metal sky", 0, 12);
/// mk[3]: near, far, amount, packed colour (fog.rs).
pub(crate) const RETAIL_FOG: Row = Row("retail fog", 12, 4);
/// space[0] to space[4].z (film_light.rs). Their w: 0 = switch and power of the response, 1 = back share of light A, 4 = no light for a live
/// body, 2 = the response's colour gain, 3 = back share of light B.
pub(crate) const FILM_LIGHT: Row = Row("film light", 16, 19);
/// space[4].w (sun_edge.rs).
pub(crate) const SUN_EDGE: Row = Row("soft edges of the sun's shadows", 35, 1);
/// space[5].xy (lamp_budget.rs).
pub(crate) const LAMP_RAYS: Row = Row("order of the lamps' shadow rays", 36, 2);
/// space[5].zw, conservative first possible marked static hit (scenery.rs).
pub(crate) const PRIMARY_NEAR: Row = Row("nearest scenery per octant", 38, 2);
const ALL: [&Row; 6] = [&METAL_SKY, &RETAIL_FOG, &FILM_LIGHT, &SUN_EDGE, &LAMP_RAYS, &PRIMARY_NEAR];
/// Words of `mk` and `space` together.
pub(crate) const WORDS: usize = 40;

const _: () = {
	let mut end = 0;
	let mut i = 0;
	while i < ALL.len() {
		assert!(!ALL[i].0.is_empty() && ALL[i].1 == end, "frame words: a gap or a word given twice");
		end += ALL[i].2;
		i += 1;
	}
	assert!(end == WORDS);
};
