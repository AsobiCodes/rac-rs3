//! Light of things far from any room in a film: a ship in space, a ship high over the land.
//! The room's volume of light ends there, and `ambient` falls back to the map's open sky from all sides: right for a prop beside
//! its room, but it lights a ship in space evenly, without a dark side. In a film the game's own light for that body takes over:
//! its ambient colour and two directions (`cam.space`: ambient and switch, colour + back share A, to-light A, the same for B).
//! Scenery out there (`cam.space[0].w` = 2) is the game's own product of picture and corner colour, which already holds its light.
//! A film without such a body gives no light for one (`cam.space[1].w` = 4, a back share never gets there): any other live body out there keeps the scene's.
//! In play, and inside a room, nothing changes.
use crate::Renderer;

const AT: usize = crate::frame_words::FILM_LIGHT.at();

impl Renderer {
	/// `None` = no film, the scene's own light everywhere. `gain` = the map's response of present.wgsl (colour gain, power): made for its rooms,
	/// taken off again from the scenery out there (`filmStill`), whose colour is final.
	pub fn set_film_light(&mut self, light: Option<[[f32; 4]; 5]>, gain: [f32; 4]) {
		let mut v = [0f32; 20];
		if let Some(rows) = light.filter(|r| r.iter().flatten().all(|x| x.is_finite() && x.abs() <= 8.)) {
			for (out, row) in v.chunks_exact_mut(4).zip(rows) {
				out.copy_from_slice(&row);
			}
			v[3] = v[3].max(1.);
			if v[3] >= 2. && gain.iter().all(|g| (0.4..2.).contains(g)) {
				// Three colours of 8 bits in one exact number, the power behind the switch.
				let q = |k: usize| (gain[k] * 127.).round() as u32;
				v[11] = (q(0) | q(1) << 8 | q(2) << 16) as f32 / 16_777_216.;
				v[3] = 2. + gain[3];
			}
		}
		if self.params[AT + 3] != v[3] {
			self.reset_history();
		}
		// The last of the five rows ends before its w: that word is not ours.
		let own = crate::frame_words::FILM_LIGHT.range();
		let n = own.len();
		self.params[own].copy_from_slice(&v[..n]);
	}
}

/// Every lighting program: the frame gets the rows, and the last step of a live body asks for them.
pub(super) fn surface(s: &mut String) {
	if s.contains("fn e28row(") || !s.contains("fn shade(") { return; }
	let one = |s: &mut String, old: &str, new: &str| {
		assert_eq!(s.matches(old).count(), 1, "film light {old}");
		*s = s.replacen(old, new, 1);
	};
	one(s, "mk:array<vec4f,4>", "mk:array<vec4f,4>,space:array<vec4f,6>");
	one(s, "textureStore(radiance,p,vec4f(result,select(0.,mirror,",
		"let far=filmLive(pos);if(far){result=filmBody(n,v,a.ink,f,a.glow,contact,style==46u);}textureStore(radiance,p,vec4f(result,select(0.,mirror*select(1.,.3,far),");
	if s.contains("vec4f(color,mirrorGain)") {
		one(s, "textureStore(radiance,p,vec4f(color,mirrorGain));",
			"if(actors&&kind!=7u&&filmLive(pos)){color=filmBody(n,v,pigment,m,emitter*balance.w,ao,false);mirrorGain*=.3;}if(!actors&&kind!=7u&&cam.space[0].w>1.5&&filmFar(pos)){color=filmStill(tex.rgb*pow(min(bake,vec3f(2.)),vec3f(2.2))*(.35+.65*ao))+emitter*balance.w;mirrorGain*=.3;}textureStore(radiance,p,vec4f(color,mirrorGain));");
	}
	s.push_str(include_str!("../film_light.wgsl"));
}
