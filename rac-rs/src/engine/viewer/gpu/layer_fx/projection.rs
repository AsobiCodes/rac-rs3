//! Place captured GS layers with the camera that produced their field. The pack
//! supplies that camera, the GS depth convention and world-space hero spheres.
//! The display camera is used later, when the engine draws these world points.

use super::WorldTri;
use crate::gsfull::fx_native::WVert;
use crate::gsfull::layer_tris::{LayerTri, LayerVert, depth_with};

#[path = "held.rs"]
mod held;
#[path = "packet.rs"]
mod packet;
pub use packet::Packet;
pub use held::{Held, HeldBounds};

/// Basis columns are right, down and forward. Focal lengths and half extents
/// are in the same GS pixels as the captured vertices and sprite offsets.
pub struct Projection {
	pub eye: [f32; 3],
	pub basis: [[f32; 3]; 3],
	pub fx: f32,
	pub fy: f32,
	pub half: [f32; 2],
	/// GS depth offset from the same field as the camera.
	pub offset: f32,
	/// The weapon in the hand: what glows inside its barrel stays behind the barrel's wall (None = no such rule).
	pub held: Option<Held>,
}

/// [b75 FX] Effect-record corners at the depth their GS z names (pack opt-in, `set_gs_depth`; off = the emitter pull below, R&C2).
/// R&C3 draws its mobies BEFORE the effect program, so the PS2 depth-tests every effect sprite at its own z against them: a level 7 flash
/// whose sprites sit 0.5..1.2 m behind Ratchet (z 72497..80201 vs his 86578, RAC_GSPIX 300,210 / 260,223 field 31, q0314) fails behind
/// him on the PS2, while the radius pull (up to 1.5 m) put it in front of him and washed him white natively.
/// [b75 FX2] Modes: 0 off (R&C2), `GS_BACK` 1 = the GS depth only pushes a corner BACK from the emitter pull (never further toward the
/// eye), `GS_FULL` 2 = every corner at its GS depth (b75 FX). Plain GS depth put a big blue effect quad over the rolling drum's face on
/// level 4 (q0296 n29; the PS2 writes no effect prim there, RAC_GSPIX_COLS 330:176-188 run b75FX2px_0296) while q0314's flash (the
/// reason for the rule) only needs the push back: its sprites sit behind Ratchet, the emitter pull had put them up to 1.5 m in front.
static GS_DEPTH: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
pub const GS_BACK: u8 = 1;
pub const GS_FULL: u8 = 2;

/// The pack's switch for `GS_DEPTH` (set once before the GS pipe starts): 0, `GS_BACK` or `GS_FULL`.
pub fn set_gs_depth(mode: u8) {
	GS_DEPTH.store(mode, std::sync::atomic::Ordering::Relaxed);
}

fn gs_depth() -> u8 {
	GS_DEPTH.load(std::sync::atomic::Ordering::Relaxed)
}

/// The tie-break a depth-tested effect keeps in front of the surface it was emitted on (the old minimum pull).
const TIE: f32 = 0.05;

fn in_hero(hero: &[[f32; 4]], p: [f32; 3]) -> bool {
	hero.iter().any(|s| (0..3).map(|k| (p[k] - s[k]).powi(2)).sum::<f32>() <= s[3] * s[3])
}

/// `WorldTri::surface` of the triangle to be: its fog goes to the shader, not into the colour.
fn surface(t: &LayerTri) -> bool {
	!t.additive && !t.replace && t.world.is_none() && t.depth
}

fn colour(t: &LayerTri, p: LayerVert) -> [f32; 4] {
	// Decals take RGBA from the texel. Untextured lines use RGB / 255,
	// modulation uses RGB / 128, and fog leaves the blend factor alone.
	let mut c = if t.decal { [1.0; 4] } else { p.rgba.map(|x| x as f32 / 128.0) };
	if t.untextured {
		c[..3].iter_mut().zip(p.rgba).for_each(|(x, r)| *x = r as f32 / 255.0);
	}
	if !surface(t) {
		c[..3].iter_mut().for_each(|x| *x *= p.f as f32 / 255.0);
	}
	c
}

impl Projection {
	fn ray(&self, p: &LayerVert) -> impl Fn(f32) -> [f32; 3] + '_ {
		let (a, b) = ((p.px - self.half[0]) / self.fx, (p.py - self.half[1]) / self.fy);
		move |d| std::array::from_fn(|k| self.eye[k] + d * (self.basis[k][2] + a * self.basis[k][0] + b * self.basis[k][1]))
	}

	/// Keep depth writers at their true depth so shallow geometry can protrude
	/// through a sheet (e.g. the platform rims in the R&C2 lava capture).
	pub fn exact(&self, p: &LayerVert) -> [f32; 3] {
		self.ray(p)(depth_with(p.z, self.offset))
	}

	/// Blended layers win ties with their own surfaces despite depth rounding.
	/// The small relative term limits parallax errors on distant glass.
	pub fn unproject(&self, p: &LayerVert, hero: &[[f32; 4]]) -> [f32; 3] {
		let d = depth_with(p.z, self.offset) / 1.002;
		let at = self.ray(p);
		let pull = if in_hero(hero, at(d)) { 0.02 } else { 0.15 };
		at((d - pull).max(0.1))
	}

	/// Convert pixel offsets about a camera-relative centre to metres and
	/// return the desired pull per corner. A glow centred on an emitter needs
	/// up to one radius to clear its surface (rec_user8 field 6400). The hero
	/// and held objects still occlude their own glows (field 4000).
	pub fn offsets(&self, rel: [f32; 3], tested: bool, hero: &[[f32; 4]]) -> impl Fn([f32; 2]) -> ([f32; 2], f32) {
		let depth: f32 = (0..3).map(|k| rel[k] * self.basis[k][2]).sum();
		let centre = std::array::from_fn(|k| self.eye[k] + rel[k]);
		let scale = if in_hero(hero, centre) { 0.1 } else { 1.0 };
		let inside = tested && self.held.as_ref().is_some_and(|h| h.holds(centre));
		let (fx, fy) = (self.fx, self.fy);
		move |off| {
			let (x, y) = (off[0] / fx * depth, off[1] / fy * depth);
			let pull = if inside { 0. } else if tested { (scale * (x * x + y * y).sqrt()).clamp(0.05, 1.5) } else { 0.05 };
			([x, y], pull)
		}
	}

	/// [b75 FX] With `set_gs_depth` on: the along-ray pull that puts a depth-tested record corner (camera-relative `rel` plus the view-plane
	/// offset `m` in metres) at the view depth its GS z names, `TIE` in front. None: off, not depth-tested, or no usable z (then the
	/// emitter pull of `offsets` applies). Negative when the PS2 draws it behind its record point.
	pub fn gs_pull(&self, rel: [f32; 3], m: [f32; 2], z: u32, tested: bool) -> Option<f32> {
		if !tested || gs_depth() == 0 || z == 0 || z >= 0x00ff_0000 {
			return None;
		}
		let depth: f32 = (0..3).map(|k| rel[k] * self.basis[k][2]).sum();
		let target = depth_with(z, self.offset) - TIE;
		if !(depth > 1e-3) || !target.is_finite() {
			return None;
		}
		let at: [f32; 3] = std::array::from_fn(|k| rel[k] + m[0] * self.basis[k][0] + m[1] * self.basis[k][1]);
		let len = (at[0] * at[0] + at[1] * at[1] + at[2] * at[2]).sqrt();
		Some((1.0 - target.max(0.1) / depth) * len)
	}

	/// [b75 FX2] The pull of a corner whose emitter pull is `emitter`: `gs_pull` where it applies, in mode `GS_BACK` never above `emitter`.
	pub fn corner_pull(&self, rel: [f32; 3], m: [f32; 2], z: u32, tested: bool, emitter: f32) -> f32 {
		match self.gs_pull(rel, m, z, tested) {
			Some(g) if gs_depth() == GS_FULL => g,
			Some(g) => g.min(emitter),
			None => emitter,
		}
	}

	/// World records have camera-relative points and optional screen offsets.
	/// A large sprite near the eye cannot move more than a quarter of the way.
	pub fn place(&self, w: &WVert, tested: bool, hero: &[[f32; 4]]) -> [f32; 3] {
		self.place_z(w, tested, hero, 0)
	}

	/// `place` with the corner's GS z (`gs_pull`; 0 = none).
	pub fn place_z(&self, w: &WVert, tested: bool, hero: &[[f32; 4]], z: u32) -> [f32; 3] {
		let ([a, b], bias) = self.offsets(w.p, tested, hero)(w.off);
		let bias = self.corner_pull(w.p, [a, b], z, tested, bias);
		self.position(w.p, [a, b], bias)
	}

	fn position(&self, rel: [f32; 3], [a, b]: [f32; 2], bias: f32) -> [f32; 3] {
		let at = std::array::from_fn(|k| self.eye[k] + rel[k] + a * self.basis[k][0] + b * self.basis[k][1]);
		let d: [f32; 3] = std::array::from_fn(|k| at[k] - self.eye[k]);
		let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
		let bias = bias.min(0.25 * len);
		if len > 1e-4 { std::array::from_fn(|k| at[k] - d[k] / len * bias) } else { at }
	}

	/// Screen depth is irrelevant when the capture provides world records.
	/// Keep only complete, finite triangles before populating pack history.
	pub fn triangle(&self, t: &LayerTri, hero: &[[f32; 4]]) -> Option<WorldTri> {
		let pos = match &t.world {
			Some(w) => std::array::from_fn(|i| self.place_z(&w[i], t.depth, hero, t.v[i].z)),
			None if t.v.iter().any(|p| p.z == 0 || p.z >= 0x00ff_0000) => return None,
			None if t.replace && t.zwrite => t.v.map(|p| self.exact(&p)),
			None => t.v.map(|p| self.unproject(&p, hero)),
		};
		Self::finish(t, pos)
	}

	/// A shared anchor has one depth and one hero/weapon test. Keep the
	/// unbounded pulls for a later display camera, exactly as corner_pull
	/// returned them before position limits each to a quarter of the ray.
	pub fn sprite(&self, t: &LayerTri, hero: &[[f32; 4]]) -> Option<(WorldTri, [[f32; 2]; 3], [f32; 3])> {
		let w = t.world?;
		let rel = w[0].p;
		let offset = self.offsets(rel, t.depth, hero);
		let corners = w.map(|c| offset(c.off));
		let xy = corners.map(|c| c.0);
		let pull = std::array::from_fn(|i| self.corner_pull(rel, xy[i], t.v[i].z, t.depth, corners[i].1));
		let pos = std::array::from_fn(|i| self.position(rel, xy[i], pull[i]));
		Some((Self::finish(t, pos)?, xy, pull))
	}

	fn finish(t: &LayerTri, pos: [[f32; 3]; 3]) -> Option<WorldTri> {
		if !pos.iter().flatten().all(|x| x.is_finite()) {
			return None;
		}
		Some(WorldTri {
			pos,
			uv: t.v.map(|p| p.uv),
			col: t.v.map(|p| colour(t, p)),
			fog: if surface(t) { t.v.map(|p| p.f as f32) } else { [255.0; 3] },
			id: t.id,
			tex: t.tex.clone(),
			additive: t.additive,
			depth: t.depth,
			effect: t.world.is_some(),
			replace: t.replace,
			zwrite: t.zwrite,
			alpha: t.alpha,
		})
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn camera() -> Projection {
		Projection {
			eye: [3., 1., 2.],
			basis: [[1., 0., 0.], [0., 0., 1.], [0., -1., 0.]],
			fx: 400., fy: 200., half: [256., 224.], offset: 480., held: None,
		}
	}

	fn layer() -> LayerTri {
		let p = LayerVert { px: 296., py: 264., z: 51948, rgba: [255, 128, 0, 64], uv: [0.; 2], f: 204 };
		LayerTri {
			v: [p; 3],
			tex: std::sync::Arc::new(crate::level::Texture { w: 1, h: 1, rgba: vec![[255; 4]] }),
			id: 5, additive: false, decal: false, world: None, depth: true,
			untextured: false, replace: false, zwrite: false, lash_source: None, slid: false, alpha: Default::default(),
		}
	}

	#[test]
	fn exact_depth_is_reserved_for_depth_writing_replacements() {
		let mut t = layer();
		let view = camera();
		let d = depth_with(t.v[0].z, view.offset);
		let at = |z: f32| [3. + z * 0.1, 1. + z, 2. - z * 0.2];
		for (replace, zwrite) in [(false, false), (true, false), (false, true), (true, true)] {
			t.replace = replace;
			t.zwrite = zwrite;
			let z = if replace && zwrite { d } else { d / 1.002 - 0.15 };
			assert_eq!(view.triangle(&t, &[]).unwrap().pos, [at(z); 3]);
		}
	}

	#[test]
	fn different_camera_ranges_apply_to_all_corners_of_a_queued_sheet_and_glass() {
		let mut t = layer();
		t.v.iter_mut().for_each(|p| p.z = 32);
		let near = camera();
		let far = Projection { offset: 96., ..camera() };
		for (v, d) in [(&near, 1024.0), (&far, 4096.0), (&near, 1024.0)] {
			for sheet in [false, true] {
				t.replace = sheet;
				t.zwrite = sheet;
				let expected = 1.0 + if sheet { d } else { d / 1.002 - 0.15 };
				for p in v.triangle(&t, &[]).unwrap().pos {
					assert_eq!(p[1], expected);
				}
			}
		}
	}

	#[test]
	fn world_effects_ignore_screen_depth_and_use_the_emitter_for_occlusion() {
		let mut t = layer();
		let view = camera();
		t.v[1].z = 0;
		assert!(view.triangle(&t, &[]).is_none());
		let rel = [0., 10., 0.];
		t.world = Some([WVert { p: rel, off: [40., 20.] }; 3]);
		let hero = [[3., 11., 2., 0.5]];
		let held = view.triangle(&t, &hero).unwrap();
		let free = view.triangle(&t, &[]).unwrap();
		assert!(held.effect && held.pos[0][1] > free.pos[0][1]);
		assert_eq!(view.offsets(rel, false, &[])([40., 20.]), ([1., 1.], 0.05));
		t.world.as_mut().unwrap()[2].off[1] = f32::NAN;
		assert!(view.triangle(&t, &hero).is_none());
	}

	#[test]
	fn fog_preserves_alpha_for_decals_lines_and_modulation() {
		let mut t = layer();
		let draw = |t: &LayerTri| camera().triangle(t, &[]).unwrap().col[0];
		assert_eq!(draw(&t), [255. / 128. * 0.8, 0.8, 0., 0.5]);
		t.untextured = true;
		assert_eq!(draw(&t), [0.8, 128. / 255. * 0.8, 0., 0.5]);
		t.untextured = false;
		t.decal = true;
		assert_eq!(draw(&t), [0.8, 0.8, 0.8, 1.]);
	}
}
