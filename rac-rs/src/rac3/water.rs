//! [R3] R&C3's water surfaces in the native picture. The game draws them with the VU1 program R&C2 uses (program 10, the same
//! image [C: RAC2_PROGLOG, levels 28 and 29: whole hash 0xebf0416d29b0d0b3]); gsfull's overlay mode skips the program and keeps
//! its input (`gsfull::water::WATER`: GS state and vertices in world space per field). Each batch becomes the engine's fogged
//! water quads (`Gpu::water_quads`) with its GS texture in `Gpu::fx_tex`, as rac2/water.rs does; this first stage has no frame
//! smoothing, so the batches are drawn as the game sent them, except the ones the game cut to its camera's view ([b73 F]
//! R3-LIQUID-FLICKER: re-cut for the shown camera, engine gsfull/water_fit.rs).
//! Only the native picture has it (the compare mode's GS half draws the whole frame, so nothing is captured there).

use rac_engine::gsfull::water::{WVert, WaterBatch};
use rac_engine::gsfull::water_fit::{refit, Cam, Fit};
use std::borrow::Cow;
use rac_engine::prims::WorldQuad;
use rac_engine::viewer::retail_glow::{mark_uv, GlowVert};
use rac_engine::viewer::Gpu;
use rac_formats::level::Texture;
use std::collections::HashMap;

/// [b33 WATER2] R3-19: the VU1 program of the level lakes / seas (whole hash of its chunk-0 image, `RAC2_PROGLOG`): Florana's lake by the
/// landing pad is moby class 0xb37 (draw 0x310838, water height = pVars + 0x4c), whose packet runs this program with MSCAL 0 (a wave grid
/// around the camera, ESUM / ESADD / MFP: `gsfull::vu1::efu`). It is not program 10, so `Water` never sees it: the overlay runs it as an
/// effect (`vif_rc2::set_extra_fx`, lib.rs) and the window depth-tests its pixels against the native world.
pub const LAKE_PROG: u64 = 0xd1ee_8273_4fee_5a74;

/// A surface can change on an in-place reload as well as a planet transition.
/// Until both live textures are valid, retain the original surface program.
/// Florana has its own single-texture grid. The two-pass material is selected
/// by its records in dust.rs, independently of the level number.
pub(crate) fn lake_gate(level: u32, core: u32) {
	use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
	static LAST: AtomicU64 = AtomicU64::new(u64::MAX);
	let key = (u64::from(level) << 32) | u64::from(core);
	if LAST.swap(key, Relaxed) != key {
		crate::lake::reset();
		rac_engine::gsfull::vif_rc2::set_extra_fx(if level == 2 { &[] } else { &[LAKE_PROG] });
	}
}

/// Fields between the batches' field and the camera they were built around (rac2/water.rs `CAMERA_LAG`).
const CAMERA_LAG: u64 = 1;

/// [b74 K] Most fields the water waits for its first textures (`Water::field`).
const WAIT_MAX: u32 = 12;

/// fx_tex keys of the water textures: WATER_TEX + n (below the engine's flag bits at 1 << 20).
const WATER_TEX: usize = 0x1_0000;

/// The water textures uploaded for this level: (TEX0, the batch's picture number `WaterBatch::take`) -> (fx_tex key, the version
/// uploaded under it: texreq's for number 0, water_takes' for the others).
#[derive(Default)]
pub(crate) struct Water {
	keys: HashMap<(u64, u8), (usize, u32)>,
	/// [b73 F] R3-LIQUID-FLICKER: the batches the game builds around its camera (engine gsfull/water_fit.rs) and the newest field
	/// pair noted.
	fit: Fit,
	noted: u64,
	/// [b74 K] Fields the whole surface was held back because no batch had its texture yet (see `field`).
	waited: u32,
}

/// [b73 F] The engine's camera of a shown view (forward = the basis' third column).
pub(crate) fn cam_of(v: &crate::addrs::View) -> Cam {
	let f = [v.basis[0][2], v.basis[1][2], v.basis[2][2]];
	let l = (f[0] * f[0] + f[1] * f[1] + f[2] * f[2]).sqrt().max(1e-12);
	Cam { eye: v.eye, fwd: f.map(|x| x / l) }
}

impl Water {
	/// The water of the scene of field `scene` as the engine's water quads; a batch whose texture the GS has not read yet is asked
	/// for (gsfull::texreq) and left out until it arrives. `shown`: the camera this redraw draws the world with (None = as sent).
	/// [b73 F] R3-LIQUID-FLICKER: a batch the game cut to its own camera's view (level 7's lava plane) is re-cut for `shown`
	/// (engine gsfull/water_fit.rs): the drawn camera runs up to 3 fields of turn ahead of the game's (late look, camera hand),
	/// and the plane stopped short of the leading side, a band that jumped every field.
	pub(crate) fn field(&mut self, g: &mut Gpu, scene: u64, shown: Option<Cam>) {
		// The light patches are added to the frame (`Blend::AddDst`): the engine's water pass honours the blend only when asked.
		rac_engine::prims::FOGGED_ADDITIVE.store(true, std::sync::atomic::Ordering::Relaxed);
		// [b75 WC] An Enhanced liquid keeps the retail hue and brightness of its surface (level 18's purple sea, level 35's ice water).
		g.set_liquid_keeps_colour(true);
		// R&C3 uploads another picture under a kept TEX0 word inside one field (level 35's floor): the batches carry which one.
		rac_engine::gsfull::water_takes::set_on(true);
		// [b70 L, b73 L2] the level's liquids drawn as terrain (water_looks.rs `TERRAIN_LIQUIDS`), drawn by the engine's water pass.
		g.set_terrain_liquids(crate::water_looks::terrain_liquids(g.level));
		// Object surfaces are registered with the posed draw list in scene_draw.
		let fields = rac_engine::gsfull::water::fields();
		let at = fields.iter().rposition(|f| f.0 <= scene + CAMERA_LAG).or(fields.len().checked_sub(1));
		let own = at.map(|i| &fields[i]);
		if let Some(i) = at.filter(|&i| i > 0 && fields[i - 1].0 + 1 == fields[i].0 && fields[i].0 != self.noted) {
			self.noted = fields[i].0;
			self.fit.note(&fields[i - 1].1, &fields[i].1);
		}
		let mut quads = std::mem::take(&mut g.water_quads);
		quads.clear();
		crate::lake::draw(g, scene, &mut quads);
		let list = own.map_or(&[][..], |l| l.1.as_slice());
		// The shield shares the water program. Keep its original quads for the Classic split.
		let shell = if crate::arsenal::ALL.iter().position(|f| f.base == 0x16).is_some_and(crate::weapon_options::enabled) {
            // GS N presents the poses captured in RAM N-1. Retain the
            // chosen water list for suppression, even if it is newer.
            let shown_gs=scene.saturating_sub(crate::field_lag::mobies()).saturating_add(CAMERA_LAG);
            rac_engine::viewer::shield_track::note_shown(list,&fields,shown_gs,crate::smooth::fraction())
        } else {
            rac_engine::viewer::shield_track::reset();
            Vec::new()
        };
		let mut shell_quads = Vec::new();
		let fitted: Vec<Cow<WaterBatch>> = list
			.iter()
			.enumerate()
			.map(|(i, b)| match shown.filter(|_| self.fit.built(i, b)).and_then(|c| refit(b, c)) {
				Some(r) => Cow::Owned(r),
				None => Cow::Borrowed(b),
			})
			.collect();
		let mut mask: Option<&WaterBatch> = None;
		let mut missing = 0;
		let mut glow = Vec::new();
		for (i, b) in list.iter().enumerate() {
			let fb: &WaterBatch = &fitted[i];
			if blend(b.alpha) == Blend::Mask {
				mask = Some(fb);
				continue;
			}
			if stale(list, i) || frame_copy(b) {
				continue;
			}
			if blend(b.alpha) == Blend::Sub {
				glow.extend(marks(fb));
				continue;
			}
			let Some(key) = self.key(g, b) else {
				missing += 1;
				continue;
			};
			// [R3W13] A layer that reads the frame alpha of its mask: the exact pair where the engine can draw it.
			let dest = if shell.contains(&i) { &mut shell_quads } else { &mut quads };
			if let Some(pairs) = crate::water_gain::pairs(mask, fb, key, i) {
				dest.extend(pairs);
				continue;
			}
			dest.extend(triangles(fb).map(|t| quad(t, key, fb, mask)));
		}
		crate::barriers::quads(&mut quads);
		rac_engine::viewer::shieldfx::set_bubble_from(if shell_quads.is_empty() { usize::MAX } else { quads.len() });
		quads.append(&mut shell_quads);
		if log() && scene % 30 == 0 {
			let first = quads.first().map(|q| (q.pos[0], q.colour[0], q.tex, q.additive));
			eprintln!("rac3: water: scene {scene} own {:?} batches {} quads {} without texture {missing} first {first:?}", own.map(|f| f.0), list.len(), quads.len());
		}
		// [b74 K] R3-DAXX-BLOB: right after a load (or arrival) none of the level's water textures has been read by the GS yet, and
		// the lake alone drew as one flat dark sheet (q64 field 40, Daxx: dark blob over the water) until the textures came a field
		// later. While no texture is held and some are asked for, the surface waits (at most WAIT_MAX fields: a batch whose texture
		// never comes must not hide the water for good).
		if missing > 0 && self.keys.is_empty() && self.waited < WAIT_MAX {
			self.waited += 1;
			quads.clear();
		}
		g.water_quads = quads;
		g.set_glow_marks(&glow);
	}

	/// A new level: its own textures (the old level's keys leave fx_tex) and no water drawn.
	pub(crate) fn clear(&mut self, g: &mut Gpu) {
		self.keys.values().for_each(|k| drop(g.fx_tex.remove(&k.0)));
		self.keys.clear();
		self.fit.clear();
		self.noted = 0;
		self.waited = 0;
		crate::lake::clear_textures(g);
		rac_engine::gsfull::water_takes::reset();
		rac_engine::viewer::shield_track::reset();
		g.water_quads.clear();
		g.set_glow_marks(&[]);
	}

	fn key(&mut self, g: &mut Gpu, b: &WaterBatch) -> Option<usize> {
		let (tex0, id) = (b.tex0, (b.tex0, b.take));
		let held = self.keys.get(&id).copied();
		let got = if b.take == 0 { rac_engine::gsfull::texreq::get_versioned(tex0) } else { rac_engine::gsfull::water_takes::taken(tex0, b.take) };
		let Some((t, ver)) = got else {
			if held.is_none() && b.take == 0 {
				rac_engine::gsfull::texreq::want(tex0);
			}
			return held.map(|h| h.0); // renewed and not read again yet: the texture drawn so far stays
		};
		if held.map(|h| h.1) == Some(ver) {
			return held.map(|h| h.0);
		}
		// (a held version with the pending mark is uploaded again: the pack's file may be ready now)
		let k = held.map_or(WATER_TEX + self.keys.len(), |h| h.0);
		// [b76 TX] a texture pack's water texture (named when the GS read it, texreq_name; the batches of later takes have no name):
		// the pack's image replaces the texels; while its file is still decoding the original is drawn and asked again next field.
		let (mut tex, mut stored) = (Texture { w: t.w, h: t.h, rgba: t.rgba.clone() }, ver);
		if b.take == 0 {
			match crate::p6b_moby::swap(tex0) {
				crate::p6b_moby::Swap::Done(r) => tex = r,
				crate::p6b_moby::Swap::Pending => stored = ver.wrapping_add(1 << 31),
				crate::p6b_moby::Swap::None => {}
			}
		}
		g.winner_effect_texture(k,&tex);
		let bind = g.upload_texture(Some(&tex));
		g.fx_tex.insert(k, bind);
		self.keys.insert(id, (k, stored));
		Some(k)
	}
}

/// Debug: RAC3_WATERLOG=1 prints every 30th scene's water (batches, quads, batches still without their texture).
fn log() -> bool {
	static ON: rac_engine::serve::PerOrder<bool> = rac_engine::serve::PerOrder::new();
	*ON.get_or_init(|| std::env::var_os("RAC3_WATERLOG").is_some())
}

/// A batch's triangles by its GS PRIM: 3 list, 4 strip, 5 fan.
pub(crate) fn triangles(b: &WaterBatch) -> impl Iterator<Item = [&WVert; 3]> {
	let v = &b.verts;
	let n = v.len();
	let (prim, count) = match b.prim & 7 {
		3 => (3, n / 3),
		4 | 5 => (b.prim & 7, n.saturating_sub(2)),
		_ => (0, 0),
	};
	(0..count).map(move |i| match prim {
		3 => [&v[i * 3], &v[i * 3 + 1], &v[i * 3 + 2]],
		4 => [&v[i], &v[i + 1], &v[i + 2]],
		_ => [&v[0], &v[i + 1], &v[i + 2]],
	})
}

/// How a batch's GS ALPHA (A, B, C, D in bits 0..7) lands in the native picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Blend {
	/// Source-alpha-over (and everything else).
	Over,
	/// Cs As + Cd.
	Add,
	/// (Cd - Cs) Ad + Cd: the frame under it brightened in the strength of the mask pass before it (water_gain.rs; without a
	/// mask it draws nothing, as its vertex alpha of 0 does in the `Over` blend).
	Gain,
	/// Cs Ad + Cd: added in the strength of the frame's alpha, which the mask pass before it wrote.
	AddDst,
	/// A = B with D = Cd: no colour at all, the pass only writes the frame's alpha for the `AddDst` pass after it.
	Mask,
	/// (0 - Cs) C + Cd: light taken away. The game's light cones (level 14's street lamps) come with a vertex colour of 0: the
	/// pass changes no colour and only raises the frame alpha, which makes the pixels glow sources (`marks`). Drawn as
	/// source-alpha-over the cones were solid black shapes under the lamps. A pass that would take colour away is not drawn [P].
	Sub,
}

/// Level 28's sludge is six passes per patch [C: run wl28_28, RAC2_WATERLOG]: the green base (ALPHA 0x44, vertex alpha 96), twice a
/// mask pass (0x6a = (0 - 0) FIX + Cd, vertex alpha 255) followed by the light patches (0x58 = Cs Ad + Cd, vertex alpha 0), and a
/// "top layer" (0x44) that is no pass at all (`stale`). Drawn as source-alpha-over, the mask passes painted the whole surface an
/// opaque flat green (run a2_28).
pub(crate) fn blend(alpha: u64) -> Blend {
	let (a, b, c, d) = (alpha & 3, alpha >> 2 & 3, alpha >> 4 & 3, alpha >> 6 & 3);
	match (a, b, d) {
		_ if a == b && d == 1 => Blend::Mask,
		(0, 2, 1) if c == 1 => Blend::AddDst,
		(0, 2, 1) => Blend::Add,
		(1, 0, 1) if c == 1 => Blend::Gain,
		(2, 0, 1) => Blend::Sub,
		_ => Blend::Over,
	}
}

/// [b20 F2] A batch that lays a copy of the frame back over the frame through the frame alpha of its mask pass: ALPHA 0x54
/// `(Cs - Cd) Ad + Cd` with a direct-colour texture (the scene copy in a PSMCT16 side buffer). Level 18's tunnel portal is such a
/// pair [C: run f2_l18w, RAC2_WATERLOG: per field a mask (ALPHA 0x800000006a, TEX0 0x80064ec51130727a, 4 verts) and the copy pass
/// (ALPHA 0x8000000054, TEX0 0x620213280 = PSMCT16 at 0x3280); also a 33-vertex pair 0x4a / 0x54 on TEX0 0x620213260]. The native
/// picture has no such copy: texreq read the side buffer as a texture and the pass, drawn as source-alpha-over at vertex alpha
/// 128, laid an opaque bright lavender oval over the tunnel end (b19 tour `l18_purple_crop.jpg`; gone with `RAC_DRAWSKIP=quads`,
/// run f2_l18d5). Not drawing it is retail's picture minus the bend (as gsfull `zlayer::is_frame_copy_blend` in the overlay).
pub(crate) fn frame_copy(b: &WaterBatch) -> bool {
	rac_engine::gsfull::zlayer::is_frame_copy_blend(0x50, b.alpha, b.tex0)
}

/// The texel alpha of the light cones' one-texel texture [C: level 14, tex0 0x80063aa5553071d9: (128, 128, 128, 124)]; taken
/// for every `Sub` batch [I].
const CONE_TEXEL_ALPHA: f32 = 124.0;

/// The glow marks of a `Sub` batch: its triangles with a vertex that lifts the frame alpha above 0x80, each vertex with the
/// frame alpha it gives [C: level 14, run c14g1: ALPHA 0x9000000062, vertex (0, 0, 0, 144) x texel alpha 124 / 128: frame
/// 0x80312512 -> 0x8b312512, the colour kept; the retail glow chain then spreads the scene's colour inside the cone].
pub(crate) fn marks(b: &WaterBatch) -> impl Iterator<Item = GlowVert> + '_ {
	let alpha = |v: &WVert| f32::from(v.rgba[3]) * CONE_TEXEL_ALPHA / 128.0;
	triangles(b).filter(move |t| t.iter().any(|v| alpha(v) > 128.0)).flatten().map(move |v| GlowVert { pos: v.xyz, uv: mark_uv(alpha(v)), col: [128; 4] })
}

/// The mean alpha of the mask pass's texture [C: level 28, texture 0x80060f25dd30b07d dumped by RAC2_TEXDUMP: 60.3 of 255]. An
/// `AddDst` batch is added in the strength of the frame alpha its mask pass wrote, the mask's vertex alpha x its texel alpha at
/// the MASK's coordinates [C: pixel trace px16_28: frame alpha 14, 31, 108, 80, 112, 65 of 128 before the six light passes]. The
/// native picture has no frame alpha and one texture per quad, so the texel alpha is replaced by its mean [P].
const MASK_MEAN: f32 = 60.3 / 255.0;

/// The strength of an `AddDst` batch without a mask pass before it (never seen) [P].
const DST_ALPHA: f32 = 0.5;

/// A run of the water program that draws nothing on the PS2: before each patch's first pass the game runs the program once more
/// with the new patch's registers set and no new vertices, so the capture holds the vertices of two runs before under the new
/// TEX0 [C: run wl14_28: per patch base, mask, light, mask, light, then texture 0x...7069 with the second mask's coordinates and
/// its vertex alpha 255; pixel trace px16_28: the PS2 writes the pixel in the five passes only]. Drawn, its alpha of 255 / 128
/// covered the whole surface with a flat opaque green (run t14n_28).
fn stale(list: &[WaterBatch], i: usize) -> bool {
	let b = &list[i];
	let same = |o: &WaterBatch| {
		o.tex0 != b.tex0 && o.verts.len() == b.verts.len() && o.verts.iter().zip(&b.verts).all(|(x, y)| x.xyz == y.xyz && x.st == y.st && x.rgba == y.rgba)
	};
	!b.verts.is_empty() && list[i.saturating_sub(STALE_BACK)..i].iter().any(same)
}

/// Batches before a batch that are compared with it in `stale` (the copy is of the run two before).
const STALE_BACK: usize = 4;

/// One triangle as a quad with its last corner doubled. GS modulate: colour and alpha are vertex byte / 128; the blend by
/// `blend` (rac2/water.rs `quad`). `mask`: the last mask pass before the batch (the strength of an `AddDst` batch).
fn quad(t: [&WVert; 3], key: usize, b: &WaterBatch, mask: Option<&WaterBatch>) -> WorldQuad {
	let c = [t[0], t[1], t[2], t[2]];
	let uv = |w: &WVert| {
		let q = if w.st[2] != 0.0 { w.st[2] } else { 1.0 };
		[w.st[0] / q, w.st[1] / q]
	};
	let kind = blend(b.alpha);
	let colour = |w: &WVert| {
		let mut k = w.rgba.map(|x| x as f32 / 128.0);
		if kind == Blend::Gain {
			k[3] = 0.0;
		}
		if kind == Blend::AddDst {
			// The mask covers the same patch: its vertex nearest to this one carries the alpha.
			let near = mask.and_then(|m| m.verts.iter().min_by(|x, y| dist2(x, w).total_cmp(&dist2(y, w))));
			k[3] = near.map_or(DST_ALPHA, |m| m.rgba[3] as f32 / 128.0 * MASK_MEAN);
		}
		k
	};
	WorldQuad { pos: c.map(|w| w.xyz), uv: c.map(uv), colour: c.map(colour), tex: key, additive: kind != Blend::Over && kind != Blend::Gain }
}

fn dist2(a: &WVert, b: &WVert) -> f32 {
	(0..3).map(|k| (a.xyz[k] - b.xyz[k]).powi(2)).sum()
}

#[cfg(test)]
mod tests {
	use super::*;

	fn batch(prim: u64, n: usize) -> WaterBatch {
		let verts = (0..n).map(|i| WVert { xyz: [i as f32, 0.0, 0.0], st: [i as f32, 2.0, 2.0], ..Default::default() }).collect();
		WaterBatch { prim, alpha: 0x44, verts, ..Default::default() }
	}

	#[test]
	fn a_frame_copy_pass_is_not_drawn() {
		// [b20 F2] level 18's portal: the copy pass reads the PSMCT16 side buffer, its mask and every other water pass stay.
		let mut copy = batch(4, 4);
		(copy.alpha, copy.tex0) = (0x80_0000_0054, 0x6_2021_3280);
		assert!(frame_copy(&copy));
		copy.tex0 = 0x8006_4ec5_1130_727a; // the same blend from an indexed texture (the screen wipe's black pass): drawn
		assert!(!frame_copy(&copy));
		let mut mask = batch(4, 4);
		(mask.alpha, mask.tex0) = (0x80_0000_006a, 0x8006_4ec5_1130_727a);
		assert!(!frame_copy(&mask));
		assert!(!frame_copy(&batch(4, 4)), "the base pass 0x44");
	}

	#[test]
	fn triangles_by_prim() {
		let first = |b: &WaterBatch| triangles(b).map(|t| t.map(|v| v.xyz[0] as u32)).collect::<Vec<_>>();
		assert_eq!(first(&batch(3, 6)), [[0, 1, 2], [3, 4, 5]]);
		assert_eq!(first(&batch(4, 5)), [[0, 1, 2], [1, 2, 3], [2, 3, 4]]);
		assert_eq!(first(&batch(5, 5)), [[0, 1, 2], [0, 2, 3], [0, 3, 4]]);
		assert!(first(&batch(1, 5)).is_empty());
	}

	#[test]
	fn quad_divides_st_by_q_and_reads_the_blend() {
		let b = batch(3, 3);
		let q = quad([&b.verts[0], &b.verts[1], &b.verts[2]], 7, &b, None);
		assert_eq!(q.uv[1], [0.5, 1.0]);
		assert_eq!((q.tex, q.additive), (7, false));
		let add = WaterBatch { alpha: 0x48, ..batch(3, 3) };
		assert!(quad([&add.verts[0], &add.verts[1], &add.verts[2]], 7, &add, None).additive);
	}

	#[test]
	fn the_sludge_passes_of_level_28() {
		assert_eq!(blend(0x32_0000_0044), Blend::Over);
		assert_eq!(blend(0x80_0000_006a), Blend::Mask);
		assert_eq!(blend(0x80_0000_0058), Blend::AddDst);
		assert_eq!(blend(0x80_0000_0048), Blend::Add);
		assert_eq!(blend(0x80_0000_0051), Blend::Gain);
		let lit = WaterBatch { alpha: 0x58, ..batch(3, 3) };
		let q = quad([&lit.verts[0], &lit.verts[1], &lit.verts[2]], 7, &lit, None);
		assert!(q.additive && q.colour[0][3] == DST_ALPHA, "the vertex alpha (0 in the game's batch) is not the factor");
		let mut mask = WaterBatch { alpha: 0x6a, ..batch(3, 3) };
		mask.verts.iter_mut().for_each(|v| v.rgba[3] = 255);
		let q = quad([&lit.verts[0], &lit.verts[1], &lit.verts[2]], 7, &lit, Some(&mask));
		assert!((q.colour[0][3] - 255.0 / 128.0 * MASK_MEAN).abs() < 1e-6, "the mask's vertex alpha x the mean texel alpha");
	}

	#[test]
	fn a_light_cone_only_marks_glow_pixels() {
		assert_eq!(blend(0x90_0000_0062), Blend::Sub);
		let mut cone = WaterBatch { alpha: 0x62, ..batch(3, 6) };
		cone.verts.iter_mut().for_each(|v| v.rgba = [0, 0, 0, 144]);
		cone.verts[3..].iter_mut().for_each(|v| v.rgba[3] = 0x80);
		cone.verts[1].rgba[3] = 0x80;
		let m: Vec<GlowVert> = marks(&cone).collect();
		assert_eq!(m.len(), 3, "a triangle whose vertices all leave the frame alpha at 0x80 or under raises nothing");
		assert_eq!(m[0], GlowVert { pos: [0.0, 0.0, 0.0], uv: mark_uv(139.5), col: [128; 4] });
		assert_eq!(m[1], GlowVert { pos: [1.0, 0.0, 0.0], uv: mark_uv(124.0), col: [128; 4] });
	}

	#[test]
	fn a_run_without_new_vertices_is_left_out() {
		// Per patch: base, mask, light, then the next patch's set-up run with the mask's vertices under the base texture.
		let base = WaterBatch { tex0: 0x7069, ..batch(3, 6) };
		let mut mask = WaterBatch { tex0: 0xb07d, alpha: 0x6a, ..batch(3, 6) };
		mask.verts.iter_mut().for_each(|v| v.st[0] += 0.5);
		let mut light = WaterBatch { tex0: 0xb07d, alpha: 0x58, ..batch(3, 6) };
		light.verts.iter_mut().for_each(|v| v.st[0] += 0.75);
		let copy = WaterBatch { tex0: 0x7069, alpha: 0x44, ..mask.clone() };
		let list = [base, mask, light, copy];
		assert_eq!((0..4).map(|i| stale(&list, i)).collect::<Vec<_>>(), [false, false, false, true]);
	}
}
