//! Soft edges of sun shadows. The sunlight pass sends one ray per pixel to a point on the rim of the sun's disc and stores hit or
//! miss; the short history of the picture (about three fields) cannot settle that, so walls showed a fine raster wherever the edge is
//! wide. The lighting takes the mean of the pixel and its eight neighbours on the same surface instead; outside an edge all nine are
//! equal and nothing changes. The switch is `space[4].w` (frame_words.rs).
use crate::Renderer;

const AT: usize = crate::frame_words::SUN_EDGE.at();

impl Renderer {
	/// Every frame.
	pub fn set_sun_edge(&mut self, on: bool) {
		self.params[AT] = f32::from(on as u8);
	}
}

/// After `film_light::surface`, which adds `space`.
pub(super) fn surface(s: &mut String) {
	if s.contains("fn e28row(") || !s.contains("fn shade(") { return; }
	let old = "let light=textureLoad(sun,p,0);";
	assert_eq!(s.matches(old).count(), 1, "sun edge");
	*s = s.replacen(old, "let light=sunEdge(p,z,d,g);", 1);
	s.push_str(include_str!("../sun_edge.wgsl"));
}
