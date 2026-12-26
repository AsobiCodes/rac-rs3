//! [b14 G] The glow sources of R&C3's mobies (Clank's eyes, moby lamps) for the engine's retail glow (glow.rs, engine
//! viewer/retail_glow.rs `set_glow_dyn`). An opaque moby draw leaves texel alpha x vertex alpha / 128 in the frame alpha
//! (our notes "The retail glow (bloom) chain"); the PS2's glow chain blurs the pixels where that is above 0x80. The native
//! moby textures keep alpha doubled and clamped, so the raw planes come from `texreq::glow` (on for R&C3 only). Each field the
//! faces of the shown mobies whose GS texture has texels above 0x80 are placed as the engine places the slot's vertices
//! (`props_set.rs SlotJob::fill`: the posed positions when skinned, x scale, `place_mirrored`) and handed over as glow faces;
//! their texture = the raw alpha x the moby's draw alpha / 128. The faces only MARK pixels: the colour is the drawn picture's.

use rac_engine::gsfull::texreq;
use rac_engine::prop::{Kind, Prop};
use rac_engine::viewer::retail_glow::{GlowRun, GlowVert};
use rac_engine::viewer::{place_mirrored, Gpu, Posed};
use rac_formats::mesh::Mesh;
use rac_formats::mobies::{MobyClass, KEY_MASK};
use rac_formats::shrubs::WRAP_SHIFT;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

/// The faces of one class by texture key with its wrap bits (key & KEY_MASK | wrap << WRAP_SHIFT).
type Groups = Vec<(u32, Vec<[u32; 3]>)>;

#[derive(Default)]
struct State {
	level: u64,
	/// Class header -> (the decoded class's address, its faces by texture).
	classes: HashMap<u32, (usize, Arc<Groups>)>,
	/// Engine texture key -> the raw plane it was made from and whether that plane gave a glow texture (some texel above 0x80 at the
	/// key's draw alpha). `false`: the engine may still hold an older texture under the key (a texture that stopped glowing), which
	/// is never drawn [b15 P, review m1].
	uploaded: HashMap<u64, (Arc<Vec<u8>>, bool)>,
	/// [b15 P, review m4] Per-redraw scratch kept between calls (no allocation per redraw): the TEX0 of each texture key (rebuilt
	/// when `tex0_stamp` of the game's TEX0 map changes), this call's planes, faces by key, and the lists handed to the engine.
	tex0_of: HashMap<u32, u64>,
	tex0_stamp: u64,
	planes: HashMap<u32, Option<(u32, u32, Arc<Vec<u8>>)>>,
	runs: HashMap<u64, Vec<GlowVert>>,
	keys: Vec<u64>,
	verts: Vec<GlowVert>,
	draws: Vec<(u64, u32)>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

/// The game's treasures: their whole skin is marked, and they are polished metal, no lamps. 0x46e = the titanium bolt.
const TREASURE: &[u16] = &[0x46e];
/// Class headers of the treasures that are in the level now.
static HERE: Mutex<Vec<u32>> = Mutex::new(Vec::new());

/// The live classes (unit key, the game's number).
pub fn treasures(live: impl Iterator<Item = (u32, u16)>) {
	let mut h = HERE.lock().unwrap_or_else(|e| e.into_inner());
	h.clear();
	h.extend(live.filter(|c| TREASURE.contains(&c.1)).map(|c| c.0));
}

/// Neither the original glow nor the light of the new scenery wants the marks: nothing is built then.
fn glow_on() -> bool {
	rac_engine::viewer::retail_glow::marks_read()
}

/// [b15 P, review m2] The draw alpha a glow texture is made for: steps of 8 (nearest), so a fading moby (retail alpha stepping every
/// field) uploads at most 33 textures per base texture and wrap instead of one per alpha value. 0x80 (an opaque draw) is exact; the
/// step moves the 0x80 threshold of an edge texel by at most 4 / 128.
fn quant(alpha: u8) -> u8 {
	((alpha as u32 + 4) & !7).min(255) as u8
}

/// `RAC_TUNE` lit_ink (default 1; 0: the lit faces of moving objects have no colour of their own).
fn moby_ink() -> bool {
	rac_engine::devtune::f32("lit_ink", 1.) > 0.5
}

/// What a moby texture's key needs this field.
#[derive(Debug, PartialEq)]
enum Plan {
	/// The engine texture of this plane is current; it glows (true) or the plane has no glow at this alpha (false).
	Same(bool),
	/// A new plane: upload these texels.
	Upload(Vec<[u8; 4]>),
	/// A new plane without any texel above 0x80: nothing to draw, whatever the engine still holds under the key.
	Dark,
}

fn plan(prev: Option<&(Arc<Vec<u8>>, bool)>, plane: &Arc<Vec<u8>>, alpha: u8) -> Plan {
	match prev {
		Some((p, glows)) if Arc::ptr_eq(p, plane) => Plan::Same(*glows),
		_ => scaled(plane, alpha).map_or(Plan::Dark, Plan::Upload),
	}
}

/// A cheap order-free fingerprint of the game's TEX0 -> (key, version) map: the key -> TEX0 table is rebuilt only when it changes.
fn stamp(ram_tex: &HashMap<u64, (u32, u32)>) -> u64 {
	ram_tex.iter().fold(ram_tex.len() as u64, |a, (&t0, &(k, _))| a.wrapping_add((t0 ^ ((k & KEY_MASK) as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)).wrapping_mul(0xff51_afd7_ed55_8ccd)))
}

/// The faces of `m` grouped by texture key with wrap (cull and K bits dropped); faces with an index past the mesh are left out.
fn groups(m: &Mesh) -> Groups {
	let mut by: BTreeMap<u32, Vec<[u32; 3]>> = BTreeMap::new();
	let n = m.positions.len().min(m.uvs.len());
	for &(key, f) in &m.faces {
		if f.iter().all(|&i| (i as usize) < n) {
			by.entry(key & KEY_MASK | key & 3 << WRAP_SHIFT).or_default().push(f);
		}
	}
	by.into_iter().collect()
}

/// The frame alpha of a moby with draw alpha `alpha` over raw texel alpha `plane`, as glow texels (colour unused); None when
/// no texel reaches above 0x80.
fn scaled(plane: &[u8], alpha: u8) -> Option<Vec<[u8; 4]>> {
	let out: Vec<[u8; 4]> = plane.iter().map(|&a| [0, 0, 0, (a as u32 * alpha as u32 / 0x80).min(255) as u8]).collect();
	out.iter().any(|p| p[3] > 0x80).then_some(out)
}

/// The draw alpha a shown moby writes into the frame alpha; None: additive or invisible (no glow source).
fn draw_alpha(p: &Prop) -> Option<u8> {
	match p.kind {
		Kind::Scenery => Some(0x80),
		Kind::Retail { add: true, .. } => None,
		Kind::Retail { alpha, .. } => (alpha > 0).then_some(alpha),
	}
}

/// The size of GS texture `t0` (TW, TH, at most 1024).
fn tex_size(t0: u64) -> (u32, u32) {
	(1 << ((t0 >> 26) & 0xf).min(10), 1 << ((t0 >> 30) & 0xf).min(10))
}

/// The colour the game gives a body's tail at this moment (`PROP_TINTS`): the vertex it starts at and the corner colour, 128 = the picture's
/// own. A lamp the game recolours or switches off shines in that colour, as the body itself is drawn.
type Told = Option<(usize, [u8; 4])>;

fn told(tint: Option<([f32; 3], usize)>) -> Told {
	tint.filter(|_| moby_ink()).map(|(c, start)| {
		let c = c.map(|x| (x * 128.0).round().clamp(0.0, 254.0) as u8);
		(start, [c[0], c[1], c[2], 0])
	})
}

/// Appends the world vertices of `faces` of slot `p` (`posed` positions where the slot is skinned), as `SlotJob::fill`.
fn place(out: &mut Vec<GlowVert>, p: &Prop, m: &Mesh, posed: Option<&Posed>, faces: &[[u32; 3]], told: Told, gleam: bool) {
	let xf = place_mirrored(p.pos, p.rot, p.mirror);
	for f in faces {
		for &i in f {
			let i = i as usize;
			let v = posed.and_then(|ps| ps.0.get(i)).copied().unwrap_or(m.positions[i]);
			let a = v.map(|c| c * p.scale);
			let pos = std::array::from_fn(|k| xf[k] * a[0] + xf[4 + k] * a[1] + xf[8 + k] * a[2] + xf[12 + k]);
			let mut col = told.filter(|t| i >= t.0).map_or([128, 128, 128, 0], |t| t.1);
			if gleam {
				col[3] = rac_engine::viewer::retail_glow::GLEAM;
			}
			out.push(GlowVert { pos, uv: m.uvs[i], col });
		}
	}
}

/// Clears the engine's moby glow faces (scene_draw.rs `frame` returns early: no moby list yet, a regrow, a level change).
pub fn none(g: &mut Gpu) {
	g.set_glow_dyn(&[], &[]);
}

/// Hands this field's moby glow faces to the engine. `level` = scene_draw's level generation, `decoded` its classes, `ram_tex`
/// its TEX0 -> (texture key, version) map, `props` / `posed` this field's slots (scene_draw.rs `Props::props`).
pub fn mobies(g: &mut Gpu, level: u64, decoded: &HashMap<u32, Arc<MobyClass>>, ram_tex: &HashMap<u64, (u32, u32)>, file: Option<&crate::file_tex::LevelTex>, props: &[Prop], posed: &HashMap<usize, Arc<Posed>>) {
	if !glow_on() {
		return;
	}
	let Ok(mut guard) = STATE.lock() else { return };
	let st = guard.get_or_insert_with(State::default);
	if st.level != level {
		*st = State { level, ..State::default() };
		g.clear_glow_textures();
	}
	let s = stamp(ram_tex);
	if s != st.tex0_stamp || st.tex0_of.is_empty() {
		st.tex0_of.clear();
		st.tex0_of.extend(ram_tex.iter().map(|(&t0, &(k, _))| (k & KEY_MASK, t0)));
		st.tex0_stamp = s;
	}
	st.planes.clear();
	for v in st.runs.values_mut() {
		v.clear();
	}
	for (si, p) in props.iter().enumerate().filter(|(_, p)| p.shown) {
		let (Some(alpha), Some(c)) = (draw_alpha(p), decoded.get(&p.class_id)) else { continue };
		let ptr = Arc::as_ptr(c) as usize;
		let gr = match st.classes.get(&p.class_id) {
			Some((at, gr)) if *at == ptr => gr.clone(),
			_ => {
				let gr = Arc::new(groups(&c.mesh));
				st.classes.insert(p.class_id, (ptr, gr.clone()));
				gr
			}
		};
		let qa = quant(alpha);
		let gleam = HERE.lock().is_ok_and(|h| h.contains(&p.class_id));
		let told = told(rac_engine::viewer::PROP_TINTS.with_borrow(|t| t.get(si).copied().flatten()));
		for (kw, faces) in gr.iter() {
			let base = kw & KEY_MASK;
			let tex0_of = &st.tex0_of;
			// [b22 X] A level class drawn with the level file's textures (file_tex.rs) has its plane from the file (`glow_alphas`), no GS read.
			let plane = st.planes.entry(base).or_insert_with(|| {
				let gs = tex0_of.get(&base).and_then(|&t0| Some((tex_size(t0), texreq::glow::alpha(t0)?)));
				gs.map(|((w, h), a)| (w, h, a)).or_else(|| file.and_then(|f| f.glow.get(&base).cloned()))
			});
			let Some((w, h, plane)) = plane.as_ref() else { continue };
			let (w, h) = (*w, *h);
			if plane.len() != (w * h) as usize {
				continue;
			}
			let key = (base as u64) << 32 | ((kw >> WRAP_SHIFT & 3) as u64) << 8 | qa as u64;
			let glows = match plan(st.uploaded.get(&key), plane, qa) {
				Plan::Same(glows) => glows,
				Plan::Upload(mut rgba) => {
					// The disc's own colour of the lamp, for lamp_shine.rs: without it a lamp shone only in what our picture shows of it.
					if let Some(t) = file.and_then(|f| f.tex.get(&base)).filter(|t| t.rgba.len() == rgba.len() && moby_ink()) {
						rgba.iter_mut().zip(&t.rgba).for_each(|(o, c)| o[..3].copy_from_slice(&c[..3]));
					}
					g.set_glow_texture(key, &GlowRun { w, h, rgba, clamp: [kw >> WRAP_SHIFT & 1 != 0, kw >> WRAP_SHIFT & 2 != 0], verts: Vec::new(), layer: None, ties: Vec::new() });
					st.uploaded.insert(key, (plane.clone(), true));
					true
				}
				Plan::Dark => {
					st.uploaded.insert(key, (plane.clone(), false));
					false
				}
			};
			if !glows || !g.has_glow_texture(key) {
				continue;
			}
			rac_engine::viewer::pose_cache::lean::need(c, *kw, faces);
			place(st.runs.entry(key).or_default(), p, &c.mesh, posed.get(&si).map(|x| &**x), faces, told, gleam);
		}
	}
	if st.runs.len() > 64 {
		st.runs.retain(|_, v| !v.is_empty());
	}
	st.keys.clear();
	st.keys.extend(st.runs.iter().filter(|(_, v)| !v.is_empty()).map(|(&k, _)| k));
	st.keys.sort_unstable();
	st.verts.clear();
	st.draws.clear();
	for k in &st.keys {
		let v = &st.runs[k];
		st.draws.push((*k, v.len() as u32));
		st.verts.extend_from_slice(v);
	}
	g.set_glow_dyn(&st.verts, &st.draws);
}

#[cfg(test)]
mod tests {
	use super::*;

	fn mesh() -> Mesh {
		Mesh { name: String::new(), positions: vec![[1.0, 0.0, 0.0], [0.0, 2.0, 0.0], [0.0, 0.0, 3.0]], uvs: vec![[0.0; 2], [1.0, 0.0], [0.0, 1.0]], faces: vec![(0x20_0001 | 3 << 24 | 5 << 28, [0, 1, 2]), (0x20_0002, [2, 1, 0]), (0x20_0001 | 1 << 26, [0, 1, 2]), (0x20_0001, [0, 1, 9])], colours: Vec::new(), lit: None, strip_phase: Vec::new(), normals: Vec::new() }
	}

	fn prop(kind: Kind) -> Prop {
		use rac_engine::prop::Sched;
		Prop { class_id: 1, pos: [10.0, 20.0, 30.0], rot: [0.3, -0.2, 1.1], mirror: false, order: 0, shown: true, retail_drawn: false, cast: false, anim: rac_formats::anim::PropAnim::new(0), scale: 2.0, tint: None, light: None, index: None, sched: Sched::default(), kind }
	}

	/// Faces group by texture with wrap, the cull and K bits dropped; a face past the mesh is left out.
	#[test]
	fn faces_group_by_texture_and_wrap() {
		let g = groups(&mesh());
		assert_eq!(g.iter().map(|x| (x.0, x.1.len())).collect::<Vec<_>>(), vec![(0x20_0001, 1), (0x20_0002, 1), (0x20_0001 | 1 << 26, 1)]);
		assert_eq!(g[0].1[0], [0, 1, 2]);
	}

	/// The frame alpha is texel alpha x draw alpha / 128; a texture without a texel above 0x80 then gives nothing.
	#[test]
	fn alpha_scales_with_the_draw_alpha() {
		assert_eq!(scaled(&[0x40, 0x90], 0x80).unwrap().iter().map(|p| p[3]).collect::<Vec<_>>(), vec![0x40, 0x90]);
		assert!(scaled(&[0x40, 0x90], 0x40).is_none());
		assert_eq!(scaled(&[0xff], 0xff).unwrap()[0][3], 255);
		assert_eq!(draw_alpha(&prop(Kind::Retail { alpha: 0x60, ovr: None, add: true })), None);
		assert_eq!(draw_alpha(&prop(Kind::Retail { alpha: 0x60, ovr: None, add: false })), Some(0x60));
		assert_eq!(draw_alpha(&prop(Kind::Scenery)), Some(0x80));
	}

	/// The vertices land where the engine's slot fill puts them, also from the posed positions.
	#[test]
	fn vertices_match_the_slot_fill() {
		let (m, p) = (mesh(), prop(Kind::Scenery));
		let xf = place_mirrored(p.pos, p.rot, p.mirror);
		let fill = |v: [f32; 3]| -> [f32; 3] { std::array::from_fn(|k| xf[k] * v[0] * 2.0 + xf[4 + k] * v[1] * 2.0 + xf[8 + k] * v[2] * 2.0 + xf[12 + k]) };
		let mut out = Vec::new();
		place(&mut out, &p, &m, None, &[[2, 1, 0]], None, false);
		assert_eq!(out[0], GlowVert { pos: fill([0.0, 0.0, 3.0]), uv: [0.0, 1.0], col: [128, 128, 128, 0] });
		let posed: Posed = (vec![[5.0, 5.0, 5.0]], Vec::new());
		out.clear();
		place(&mut out, &p, &m, Some(&posed), &[[0, 1, 2]], Some((1, [255, 0, 0, 0])), false);
		assert_eq!([out[0].col, out[1].col], [[128, 128, 128, 0], [255, 0, 0, 0]], "only the tail takes the game's colour");
		assert_eq!((out[0].pos, out[1].pos), (fill([5.0, 5.0, 5.0]), fill([0.0, 2.0, 0.0])));
		assert_eq!(tex_size(2 << 26 | 3 << 30), (4, 8));
	}

	/// [b15 P, review m2] A fading moby shares one glow texture per 8 alpha steps; an opaque draw (0x80) keeps its exact key.
	#[test]
	fn alpha_is_quantized_to_steps_of_eight() {
		assert_eq!(quant(0x80), 0x80);
		assert_eq!((quant(0x7c), quant(0x83)), (0x80, 0x80));
		assert_eq!((quant(0x84), quant(0x8b)), (0x88, 0x88));
		assert_eq!(quant(0xff), 0xff);
		assert_eq!(quant(1), 0);
		let distinct: std::collections::HashSet<u8> = (1..=255u8).map(quant).collect();
		assert!(distinct.len() <= 33);
	}

	/// [b15 P, review m1] A plane that stops glowing (new Arc, no texel above 0x80) is `Dark`, also when the old plane glowed, and
	/// is then remembered as not glowing: the old engine texture under the key is never drawn.
	#[test]
	fn a_plane_that_stops_glowing_is_not_drawn() {
		let lit = Arc::new(vec![0x10u8, 0xff]);
		let off = Arc::new(vec![0x10u8, 0x20]);
		let Plan::Upload(first) = plan(None, &lit, 0x80) else { panic!("a new glowing plane uploads") };
		assert_eq!(first.len(), 2);
		let mut cache = (lit.clone(), true);
		assert_eq!(plan(Some(&cache), &lit, 0x80), Plan::Same(true));
		assert_eq!(plan(Some(&cache), &off, 0x80), Plan::Dark);
		cache = (off.clone(), false);
		assert_eq!(plan(Some(&cache), &off, 0x80), Plan::Same(false), "no re-scale every field while it stays dark");
		// Glowing again (the texels rewritten): a new upload replaces the old texture.
		assert!(matches!(plan(Some(&cache), &lit, 0x80), Plan::Upload(_)));
	}

	/// [b15 P, review m4] The TEX0 map's stamp moves with its content, also when the size stays (a TEX0 pointing at another key).
	#[test]
	fn the_tex0_stamp_follows_the_map() {
		let mut m: HashMap<u64, (u32, u32)> = HashMap::from([(10, (0x20_0001, 1)), (11, (0x20_0002, 1))]);
		let a = stamp(&m);
		assert_eq!(a, stamp(&m.clone()));
		m.insert(11, (0x20_0003, 1));
		assert_ne!(stamp(&m), a);
		m.insert(11, (0x20_0002, 7));
		assert_eq!(stamp(&m), a, "a version bump alone keeps the table (the key -> TEX0 pairs are the same)");
	}
}
