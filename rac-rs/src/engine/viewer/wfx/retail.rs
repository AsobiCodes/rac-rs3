//! Enhanced PAL only. Meter additive light on the displayed camera, before
//! depth/soft fade (an upper estimate). Keep UVs, positions, depth and opacity.
//! No matching art or no projection means no cut.
use super::{
	Camera, PartKey, Texture, Vertex, WeaponFx, exposure,
	feed::{FlashView, WfxPoint},
	look_power::tune,
};
use crate::viewer::gpu::layer_fx::{self, WorldTri};
use std::{
	collections::{BTreeMap, HashMap},
	sync::Arc,
};

type V = [f32; 3];
type Runs = BTreeMap<PartKey, Vec<Vertex>>;
#[path = "shock_layers.rs"]
mod shock_layers;
#[path = "lash_layers.rs"]
mod lash_layers;
const W: usize = 128;
const H: usize = 72;
const N: usize = W * H;
fn sub(a: V, b: V) -> V {
	std::array::from_fn(|i| a[i] - b[i])
}
fn dot(a: V, b: V) -> f32 {
	a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn d2(a: V, b: V) -> f32 {
	let v = sub(a, b);
	dot(v, v)
}
fn cross(a: V, b: V) -> V {
	[a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

// The layer slot is private to the renderer and can be reused. Match the
// triangle actually handed to set_ordered_layer_tris on this redraw instead.
type Id = [[u32; 5]; 3];
fn id(pos: [V; 3], uv: [[f32; 2]; 3]) -> Id {
	std::array::from_fn(|i| [pos[i][0], pos[i][1], pos[i][2], uv[i][0], uv[i][1]].map(f32::to_bits))
}
#[derive(Clone, Copy)]
struct Lens {
	eye: V,
	x: V,
	y: V,
	z: V,
}
impl Lens {
	fn project(&self, p: V) -> Option<[f32; 2]> {
		let d = sub(p, self.eye);
		let z = dot(d, self.z);
		if z <= 0.02 {
			return None;
		}
		let xy = [W as f32 * 0.5 + dot(d, self.x) / z, H as f32 * 0.5 + dot(d, self.y) / z];
		xy.iter().all(|x| x.is_finite()).then_some(xy)
	}
}
impl crate::viewer::Gpu {
	/// Only after ordered upload: key allocation can change on this call.
	/// Bind each inferred/confirmed source to its actual depth-tested run.
	pub fn bind_lash_art(&mut self) {
		let ids = self.wfx.retail.art_ids;
		let keys = ids.map(|id| id.and_then(|id| self.layer_key(id, true)));
		self.wfx.retail.art_keys = keys;
	}
}

impl WeaponFx {
	pub fn flash_camera(&mut self, cam: &Camera, aspect: f32) {
		if !self.on || self.retail.view.is_none() {
			return;
		}
		let (s, c) = cam.pitch.sin_cos();
		let f = [c * cam.yaw.cos(), c * cam.yaw.sin(), s];
		let r = cross(f, cam.up);
		let l = dot(r, r).sqrt().max(1e-6);
		let right = r.map(|v| v / l);
		let fy = 0.5 * H as f32 / cam.tan_half.max(0.001);
		let fx = fy * (W as f32 / H as f32) / aspect.max(0.01);
		self.retail.lens = Some(Lens { eye: cam.pos, x: right.map(|v| v * fx), y: cross(right, f).map(|v| -v * fy), z: f });
		if self.retail.lash.is_some() && crate::devtune::f32("wfx_dump_lamps", 0.) > 0. {
			eprintln!("[wfx lash camera] eye {:?} forward {f:?} right {right:?} tan_half {} aspect {aspect}", cam.pos, cam.tan_half);
		}
	}
	/// Call immediately before smoke.finish in orb_layers::apply. One entry
	/// per projected triangle, in placed() order. None means unconfirmed.
	pub fn lash_sources(&mut self, sources: &[Option<(u8, u64)>]) {
		self.retail.sources.clear();
		if self.on && self.retail.lash.is_some() {
			self.retail.sources.extend_from_slice(sources);
		}
	}
	pub fn flash_layers(&mut self, tris: &[WorldTri]) {
		let mut sources = std::mem::take(&mut self.retail.sources);
		self.flash_layers_with_sources(tris, &sources);
		sources.clear();
		self.retail.sources = sources;
	}

	fn flash_layers_with_sources(&mut self, tris: &[WorldTri], sources: &[Option<(u8, u64)>]) {
		let meter = &mut self.retail;
		meter.strips.clear();
		meter.owned_links = 0;
		meter.strip_tris.clear();
		meter.art_ids = [None;2];
		meter.art_keys = [None;2];
		meter.phase = None;
		meter.sourced = !sources.is_empty();
		meter.art.clear();
		if !self.on
			|| meter.lens.is_none()
			|| meter
				.view
				.is_none_or(|v| !v.firing && self.pts.is_empty() && meter.wearer.is_none() && super::feed::recent_arc(v.field).is_none())
		{
			return;
		}
		if meter.lash.is_some() && !self.lash_mesh.is_empty() && crate::gfx::graphics().enhanced() && crate::wfx_option::enabled() {
			if let (Some(edges), Some(lens)) = (meter.view.and_then(|v| v.lash_edges), meter.lens) {
				if crate::devtune::f32("lash_layers", 1.) <= 0.5 || !meter.owned_lash(tris, sources, edges, lens) {
					meter.collect_strips(tris, sources, edges, lens);
				}
			}
		}
		// Include alpha-over cloud art only for the Hydra pass. Other meters
		// retain the additive-only filter.
		let hydra = meter.view.is_some_and(|v| v.hydra);
		for t in tris.iter().filter(|t| t.effect && (t.additive || hydra) && !t.replace && !t.zwrite) {
			meter.art.entry(id(t.pos, t.uv)).or_insert_with(|| t.tex.clone());
		}
	}
}

#[derive(Default)]
pub(super) struct Retail {
	pub lash: Option<super::look_lash::Path>,
	pub view: Option<FlashView>,
	pub wearer: Option<(V, f32, f32)>,
	lens: Option<Lens>,
	pub(super) phase: Option<f32>,
	strips: Vec<Strip>,
	owned_links: usize,
	strip_tris: Vec<(Id, [[f32;4];3])>,
	art_ids: [Option<u64>;2],
	art_keys: [Option<u32>;2],
	sourced: bool,
	sources: Vec<Option<(u8, u64)>>,
	art: HashMap<Id, Arc<Texture>>,
	original: Runs,
	sum: Vec<V>,
	strongest: Vec<V>,
	white: Vec<f32>,
}

fn min_rgb(v: V) -> f32 {
	v[0].min(v[1]).min(v[2])
}
fn edge(a: [f32; 2], b: [f32; 2], p: [f32; 2]) -> f32 {
	(b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
}
// Half-open edges: both halves of a billboard must never count its diagonal.
fn inside(x: f32, a: [f32; 2], b: [f32; 2]) -> bool {
	x > 0. || x == 0. && (a[1] < b[1] || a[1] == b[1] && a[0] < b[0])
}
fn sample(t: &Texture, uv: [f32; 2]) -> [f32; 4] {
	let at = |u: f32, n: usize| u.rem_euclid(1.) * n as f32 - 0.5;
	let x = at(uv[0], t.w);
	let y = at(uv[1], t.h);
	let (a, b) = (x - x.floor(), y - y.floor());
	let texel = |i: i32, j: i32| t.rgba[j.rem_euclid(t.h as i32) as usize * t.w + i.rem_euclid(t.w as i32) as usize];
	let (x, y) = (x.floor() as i32, y.floor() as i32);
	let (p, q, r, s) = (texel(x, y), texel(x + 1, y), texel(x, y + 1), texel(x + 1, y + 1));
	std::array::from_fn(|k| ((1. - b) * ((1. - a) * p[k] as f32 + a * q[k] as f32) + b * ((1. - a) * r[k] as f32 + a * s[k] as f32)) / 255.)
}
fn meter(sum: &mut [V], strongest: &mut [V], lens: Lens, mut tri: [Vertex; 3], t: &Texture) {
	let [Some(a), Some(mut b), Some(mut c)] = tri.map(|v| lens.project(v.pos)) else { return };
	let area = edge(a, b, c);
	if area.abs() < 1e-5 || t.w == 0 || t.h == 0 || t.rgba.len() < t.w * t.h {
		return;
	}
	if area < 0. {
		std::mem::swap(&mut b, &mut c);
		tri.swap(1, 2);
	}
	let iz = tri.map(|v| 1. / dot(sub(v.pos, lens.eye), lens.z));
	let range = |k: usize, n: usize| (a[k].min(b[k]).min(c[k]) as usize)..(a[k].max(b[k]).max(c[k]).ceil() as usize).min(n);
	for y in range(1, H) {
		for x in range(0, W) {
			let p = [x as f32 + 0.5, y as f32 + 0.5];
			let (i, j, k) = (edge(b, c, p), edge(c, a, p), edge(a, b, p));
			if !inside(i, b, c) || !inside(j, c, a) || !inside(k, a, b) {
				continue;
			}
			let (i, j, k) = (i * iz[0], j * iz[1], k * iz[2]);
			let rw = 1. / (i + j + k);
			let mix = |a: f32, b: f32, c: f32| (i * a + j * b + k * c) * rw;
			let uv = std::array::from_fn(|u| mix(tri[0].uv[u], tri[1].uv[u], tri[2].uv[u]));
			let tex = sample(t, uv);
			let colour = |u: usize| mix(tri[0].colour[u], tri[1].colour[u], tri[2].colour[u]);
			let opacity = (colour(3) * tex[3]).clamp(0., 1.);
			for u in 0..3 {
				let light = tex[u] * colour(u).max(0.) * opacity;
				sum[y * W + x][u] += light;
				strongest[y * W + x][u] = strongest[y * W + x][u].max(light);
			}
		}
	}
}

fn mid(a: Vertex, b: Vertex) -> Vertex {
	let mut m = a;
	m.pos = std::array::from_fn(|k| 0.5 * (a.pos[k] + b.pos[k]));
	m.uv = std::array::from_fn(|k| 0.5 * (a.uv[k] + b.uv[k]));
	m.colour = std::array::from_fn(|k| 0.5 * (a.colour[k] + b.colour[k]));
	m.normal = std::array::from_fn(|k| 0.5 * (a.normal[k] + b.normal[k]));
	m.light = std::array::from_fn(|k| 0.5 * (a.light[k] + b.light[k]));
	m
}

// Restrict RGB corrections to the clipped interior. Split on the original
// plane with interpolated attributes; no edge is pulled towards the centre.
struct Map<'a> {
	lens: Lens,
	gain: &'a [f32],
	bounds: [f32; 4],
}
impl Map<'_> {
	fn at(&self, [x, y]: [f32; 2]) -> f32 {
		// Smooth only within the clipped region. A clear sample always
		// returns identity, including transparent centres and outer edges.
		if x < 0.5 || y < 0.5 || x >= W as f32 - 0.5 || y >= H as f32 - 0.5 {
			return 1.;
		}
		let here = self.gain[y as usize * W + x as usize];
		if here >= 1. {
			return 1.;
		}
		let (u, v) = (x - 0.5, y - 0.5);
		let i = v as usize * W + u as usize;
		let (a, b) = (u.fract(), v.fract());
		let row = |i: usize| self.gain[i] * (1. - a) + self.gain[i + 1] * a;
		here.max(row(i) * (1. - b) + row(i + W) * b)
	}
	fn shade(&self, out: &mut Vec<Vertex>, [a, b, c]: [Vertex; 3], depth: u8) -> bool {
		let keep = |out: &mut Vec<Vertex>| {
			out.extend([a, b, c, c]);
			false
		};
		let [Some(p), Some(q), Some(r)] = [a, b, c].map(|v| self.lens.project(v.pos)) else { return keep(out) };
		let lo = [p[0].min(q[0]).min(r[0]), p[1].min(q[1]).min(r[1])];
		let hi = [p[0].max(q[0]).max(r[0]), p[1].max(q[1]).max(r[1])];
		if hi[0] < self.bounds[0] || hi[1] < self.bounds[1] || lo[0] > self.bounds[2] || lo[1] > self.bounds[3] {
			return keep(out);
		}
		if depth > 0 && (hi[0] - lo[0]).max(hi[1] - lo[1]) > 2. {
			let (ab, bc, ca) = (mid(a, b), mid(b, c), mid(c, a));
			let offset = out.len();
			let mut edited = false;
			for sub in [[a, ab, ca], [ab, b, bc], [ca, bc, c], [ab, bc, ca]] {
				edited |= self.shade(out, sub, depth - 1);
			}
			if edited {
				return true;
			}
			out.truncate(offset);
			return keep(out);
		}
		let gains = [p, q, r].map(|v| self.at(v));
		if gains == [1.; 3] || self.at([(p[0] + q[0] + r[0]) / 3., (p[1] + q[1] + r[1]) / 3.]) == 1. {
			return keep(out);
		}
		let mut tri = [a, b, c];
		for (v, g) in tri.iter_mut().zip(gains) {
			for u in 0..3 {
				v.colour[u] *= g;
			}
		}
		out.extend([tri[0], tri[1], tri[2], tri[2]]);
		true
	}
}

// A PAL span is two consecutive DIRECT draws. Clipping can turn either
// two-triangle strip into fans. Store all their triangle identities together.
struct Strip {
	kind: usize,
	tris: std::ops::Range<usize>,
}
const CONNECTOR: (u8,u64) = (0x0e,0x8000000048);
const TRAIL: [(u8,u64);2] = [(0x2b,0x4f00000068),(0x2b,0x1a00000068)];

fn draw_len(q: &[WorldTri]) -> usize {
	// Each new triangle shares an edge with the draw so far. UVs separate
	// consecutive spans even where the trail shares both world positions.
	let mut n = 1;
	while n < q.len().min(4) {
		let t = &q[n];
		let shared = (0..3).filter(|&i| q[..n].iter().any(|a| (0..3).any(|j|
			t.pos[i] == a.pos[j] && t.uv[i] == a.uv[j] && t.col[i] == a.col[j]
		))).count();
		if shared != 2 { break; }
		n += 1;
	}
	n
}

fn material(q: &[WorldTri], split: usize, kind: usize, src: &[Option<(u8,u64)>]) -> bool {
	let first = &q[0];
	q.iter().enumerate().all(|(i,t)| {
		if t.effect || !t.depth || !t.additive || t.replace || t.zwrite || t.id != first.id {
			return false;
		}
		if src.is_empty() {
			// Legacy caller without a source stream: native textures only.
			return t.tex.w == first.tex.w && t.tex.h == first.tex.h;
		}
		let expected = if kind == 0 { CONNECTOR } else { TRAIL[usize::from(i >= split)] };
		src[i] == Some(expected)
	})
}

fn corners(q: &[WorldTri], rgb: [u8; 3], alpha: u8, end: bool, du: f32) -> bool {
	// Projection multiplies the GS RGB by fog/255 and leaves alpha alone.
	let mut lit = 0;
	let origin = q[0].uv[0][0];
	for t in q {
		for (c,uv) in t.col.into_iter().zip(t.uv) {
			if c[3] != alpha as f32 / 128. { return false; }
			if end && q.len() > 2 && uv[0] > origin + 0.0001 {
				// The clipped tip stops before black. GS interpolation and FIX
				// each quantize the fade from the intact edge towards zero.
				let fade = 1. - (uv[0]-origin)/du;
				if !(0.0..=1.0).contains(&fade) || (0..3).any(|k|
					(c[k] - q[0].col[0][k]*fade).abs() > 2./128.) { return false; }
				continue;
			}
			if end && q.len() == 2 && c[..3] == [0.;3] { continue; }
			let fog = (c[2] * (128.*255.) / rgb[2] as f32).round();
			if !(1.0..=255.0).contains(&fog) ||
				(0..3).any(|k| (c[k] - rgb[k] as f32 * fog / (128.*255.)).abs() > 0.00001) {
				return false;
			}
			lit += 1;
		}
	}
	if !end { return lit == 3*q.len(); }
	// Clipping repeats the intact edge in additional fan triangles.
	if q.len() == 2 { lit == 3 } else { (2..3*q.len()).contains(&lit) }
}

// Find the intact cross-sections by ST, independent of strip/fan winding.
// A clipping plane can cut away either end, leaving only the other to test.
fn section(q: &[WorldTri], far: bool) -> Option<(V,f32)> {
	let u = q.iter().flat_map(|t| t.uv).map(|p| p[0]).reduce(if far { f32::max } else { f32::min })?;
	let side = |v: f32| q.iter().find_map(|t| {
		let i = t.uv.iter().position(|p| (p[0]-u).abs()<0.0001 && (p[1]-v).abs()<0.0001)?;
		Some(t.pos[i])
	});
	let (a,b) = (side(0.)?,side(1.)?);
	Some((std::array::from_fn(|i| (a[i]+b[i])*0.5), d2(a,b).sqrt()))
}

fn paired_edges(a: &[WorldTri], b: &[WorldTri], kind: usize, lens: Lens) -> Option<[Option<V>;2]> {
	let mut ends = [None;2];
	for (i,end) in ends.iter_mut().enumerate() {
		let (Some((p,wa)),Some((r,wb))) = (section(a,i==1),section(b,i==1)) else { continue };
		// 0e draws a half-width second pass. Both passes have one centre
		// line, allowing for GS subpixels and quantized depth.
		if wa <= 0. || wb <= 0. || d2(p,r) > 0.08*0.08 { return None; }
		if kind == 0 && (wa <= wb || (wa - 2.*wb).abs() > 0.18*wa + 0.002) { return None; }
		lens.project(p)?;
		lens.project(r)?;
		*end = Some(p);
	}
	if ends == [None;2] || (a.len() == 2 && b.len() == 2 && ends.contains(&None)) { return None; }
	Some(ends)
}

impl Retail {
	fn collect_strips(&mut self, tris: &[WorldTri], sources: &[Option<(u8,u64)>], edges: super::feed::LashEdges, lens: Lens) {
		if !sources.is_empty() && sources.len() != tris.len() { return; }
		let mut next = [0;2];
		let mut last = [None;2];
		let mut adjacent = [0;2];
		let trace = crate::devtune::f32("wfx_dump_lamps", 0.) > 0.;
		let view = self.view.unwrap();
		let field = view.field;
		// PAL 35a77c..35a7cc. The two early connector passes have different
		// greens. Match only a complete pair on a live, anchored lash.
		let warm = view.selector < 2;
		let connector = if warm { [[128,64,32], [128,32,32]] } else { [[32,64,128];2] };
		// PAL 359fe8..35a04c and gs_layers::fix_colour. FIX 26 on
		// (255,32,32) yields (51,6,6), after integer truncation.
		let trail = if warm { [51,6,6] } else { [13,26,51] };
		if trace {
			eprintln!("[wfx lash anchors] field {field} joints {:?} trail {:?}", edges.connector, edges.trail);
		}
		for (i,t) in tris.iter().enumerate() {
			if i < adjacent[0].max(adjacent[1]) || t.effect || !t.additive { continue; }
			// Slot and raw ALPHA are from before FIX and texture promotion.
			// A missing entry in an aligned source stream is never inferred.
			let kind = match sources.get(i) {
				Some(Some(CONNECTOR)) => 0,
				Some(Some(reg)) if *reg == TRAIL[0] => 1,
				None if t.tex.w == 32 && t.tex.h == 32 => 0,
				None if t.tex.w == 64 && t.tex.h == 64 => 1,
				_ => continue,
			};
			let j = next[kind];
			let spans: &[_] = if kind == 0 { &edges.connector } else { &edges.trail };
			if j >= spans.len() || self.art_ids[kind].is_some_and(|id| id != t.id) { continue; }
			if j != 0 && i != adjacent[kind] { continue; }
			let n = draw_len(&tris[i..]);
			if n < 2 || i+n >= tris.len() { continue; }
			let m = draw_len(&tris[i+n..]);
			if m < 2 { continue; }
			let q = &tris[i..i+n+m];
			let src = if sources.is_empty() { &[][..] } else { &sources[i..i+q.len()] };
			if !material(q,n,kind,src) { continue; }
			let (a,b) = q.split_at(n);
			if kind == 0 {
				if !corners(a,connector[0],95,false,1.) || !corners(b,connector[1],95,false,1.) { continue; }
			} else {
				// gs_layers::fix_colour has folded FIX into RGB and set As to 128.
				if !corners(a,[78;3],128,j==7,1.) || !corners(b,trail,128,j==7,0.33) { continue; }
			}
			let Some([start,finish]) = paired_edges(a,b,kind,lens) else { continue };
			// The displayed GS chain and sampled RAM joints can be at different
			// points in the swing. Identify the owner at the hand, then follow
			// adjacent drawn edges (connector overlap is about 0.116 world units).
			let error = if j == 0 {
				let (Some([hand,_]),Some(p)) = (spans[0],start) else { continue };
				let e = d2(p,hand);
				if e > 1.0 { continue; }
				e
			} else {
				match (last[kind],start) {
					(Some(p),Some(r)) if d2(p,r) <= 0.20*0.20 => d2(p,r),
					(None,None) => 0., // consecutive clipped exit and re-entry
					_ => continue,
				}
			};
			if kind == 0 && self.phase.is_none() {
				let uv = [0,1].map(|k| a.iter().flat_map(|t| t.uv).map(|p| p[k]).fold(f32::INFINITY, f32::min));
				let [s,t] = uv.map(|x| x-x.round());
				self.phase = Some(if s.abs() >= t.abs() { s } else { t });
			}
			if trace {
				eprintln!("[wfx lash pair] field {field} i {i} kind {kind} span {j} tex {:016x} error {:.3} uv {:?}",t.id,error.sqrt(),t.uv);
			}
			adjacent[kind] = i+q.len();
			next[kind] += 1;
			last[kind] = finish;
			self.art_ids[kind] = Some(t.id);
			let first = self.strip_tris.len();
			self.strip_tris.extend(q.iter().map(|t| (id(t.pos,t.uv),t.col)));
			self.strips.push(Strip { kind, tris: first..self.strip_tris.len() });
		}
	}

	fn hide_strips(&mut self, runs: &mut Runs, field: u32) {
		if self.strips.is_empty() && !self.strip_tris.is_empty() { return self.hide_owned(runs, field); }
		let mut count = [0;2];
		let mut used = 0u32;
		if !self.strips.is_empty() {
			for (&key,verts) in runs.iter_mut() {
				if !key.1 || key.0 & layer_fx::ORDERED_LAYER == 0 || layer_fx::early(key.2) { continue; }
				let Some(kind) = self.art_keys.iter().position(|k| *k == Some(key.2)) else { continue };
				let mut i = 0;
				while i+16 <= verts.len() {
					let which = self.strips.iter().enumerate().find(|(j,s)| {
						s.kind == kind && used & (1<<j) == 0 && i + 4*s.tris.len() <= verts.len() &&
						self.strip_tris[s.tris.clone()].iter().zip(verts[i..].chunks_exact(4)).all(|((tri,c),q)| {
							*c == [q[0].colour,q[1].colour,q[2].colour] &&
							*tri == id([q[0].pos,q[1].pos,q[2].pos],[q[0].uv,q[1].uv,q[2].uv])
						})
					});
					if let Some((j,s)) = which {
						self.original.entry(key).or_insert_with(|| verts.clone());
						let end = i + 4*s.tris.len();
						for v in &mut verts[i..end] { v.colour = [0.;4]; }
						count[s.kind] += 2;
						used |= 1<<j;
						i = end;
					} else { i += 4; }
				}
			}
		}
		if crate::devtune::f32("wfx_dump_lamps", 0.) > 0. {
			eprintln!("[wfx lash strips] field {field} replaced {} connector {} trail {} unmatched_of_34 {} sourced {} phase {:?}",
				count[0]+count[1], count[0], count[1], 34-count[0]-count[1], self.sourced, self.phase);
		}
	}
}

fn clear_meter(sum: &mut Vec<V>, strongest: &mut Vec<V>) {
	for grid in [sum, strongest] {
		grid.resize(N, [0.; 3]);
		grid.fill([0.; 3]);
	}
}

impl Retail {
	pub fn begin(&mut self) {
		self.lash = None;
		self.sources.clear();
		self.strips.clear();
		self.owned_links = 0;
		self.strip_tris.clear();
		self.art_ids = [None;2];
		self.art_keys = [None;2];
		self.phase = None;
		self.original.clear();
		self.art.clear();
		self.lens = None;
		self.view = None;
		self.wearer = None;
	}
	pub fn restore(&mut self, runs: &mut Runs) {
		for (key, verts) in std::mem::take(&mut self.original) {
			if let Some(run) = runs.get_mut(&key) {
				*run = verts;
			}
		}
	}

	pub fn limit(&mut self, runs: &mut Runs, eye: V, points: &[WfxPoint], bouncer: &super::look_bouncer::State) {
		let (Some(view), Some(lens)) = (self.view, self.lens) else { return };
		if self.lash.is_some() && crate::gfx::graphics().enhanced() && crate::wfx_option::enabled() {
			self.hide_strips(runs, view.field);
		}
		if self.art.is_empty() { return; }
		let protected = super::look_coil::preserve(view.coil, points);
		let rift_guard = super::look_rift::guard(view.held_tag, points);
		let paint_guard = super::look_ry3no::guard(view.held_tag, points);
		let holo_guard = super::look_holo::guard(view.held_tag, points);
		let [shock, nitro] = super::look_shock_nitro::protected();
		if let Some(tags) = shock.filter(|t| t[0]==view.held_tag) {
			shock_layers::fit(runs, &mut self.original, points, tags[1]);
		}
		let streaks = [super::look_storm::protected(), shock, nitro];
		if streaks.iter().flatten().any(|tags| tags[0] == view.held_tag) { return; }
		let (spread, budget, shoulder) = white_budget(view.held_tag, points);
		let arc = view.hydra.then(|| super::feed::recent_arc(view.field)).flatten();
		let violet = if arc.is_some() { tune("wfx_hydra_band", 1.25).clamp(0.,2.) } else { 0. };
		let (mut rings, mut clouds) = (0,0);
		let haze = if self.wearer.is_some() { tune("wfx_lash_haze", 0.16).min(1.) } else { 1. };
		let lazy = crate::viewer::partfx::walk();
		if !lazy { clear_meter(&mut self.sum, &mut self.strongest); }
		let mut selected = Vec::new();
		for (&key, verts) in runs.iter_mut() {
			let regular = key.1 && !layer_fx::early(key.2);
			if (!regular && arc.is_none()) || key.0 & layer_fx::ORDERED_LAYER == 0 {
				continue;
			}
			for start in (0..verts.len() / 4 * 4).step_by(4) {
				let q = &verts[start..start + 4];
				let board = billboard(q, eye);
				let centre = board.map_or_else(
					|| std::array::from_fn(|k| (q[0].pos[k]+q[1].pos[k]+q[2].pos[k])/3.), |x| x.0);
				let hand = d2(centre, view.tip) < 6.25;
				if protected.is_some_and(|tags| coil_protected(centre, view, points, tags))
					|| rift_guard(centre, hand) || paint_guard(centre, hand) || holo_guard(centre, hand)
					|| bouncer.protect(view.held_tag, centre, points)
					|| streak_protected(&streaks, points, centre) { continue; }
				// The PAL ring can be a large or oblique effect triangle, and the
				// first pink puff can be alpha-over. Keep their exact vertices and
				// opacity, including birth. Neither enters the white limiter.
				if let Some(p) = arc {
					let (mid, half) = super::lamp::span(p.pos, p.to.unwrap_or(p.pos));
					let [r,g,b,_] = q[0].colour;
					let ring = key.1 && b >= r.max(g) && b > 0.;
					let cloud = r > 0. && r >= g && b >= 0.68*r && g <= 1.05*b;
					let close = d2(centre, view.tip) < 6.25 || super::lamp::dist(mid, half, centre) < 2.15;
					if close && (ring || cloud) && self.art.contains_key(&id([q[0].pos,q[1].pos,q[2].pos], [q[0].uv,q[1].uv,q[2].uv])) {
						self.original.entry(key).or_insert_with(|| verts.clone());
						if ring { rings += 1; } else { clouds += 1; }
						for v in &mut verts[start..start+4] {
							let light = v.colour[2].max(0.) * violet;
							let lift = if ring { [0.56,0.34,1.05] } else { [0.47,0.16,0.30] };
							for i in 0..3 { v.colour[i] += light * lift[i]; }
						}
						continue;
					}
				}
				if !regular { continue; }
				let Some((centre, diameter)) = board else { continue };
				let Some(tex) = self.art.get(&id([q[0].pos, q[1].pos, q[2].pos], [q[0].uv, q[1].uv, q[2].uv])) else { continue };
				// Hand proximity alone never identifies an owned packet.
				let local = self
					.wearer
					.map_or(1., |(c, r, veil)| 1. - (1. - haze) * veil * super::look_lash::coverage(eye, c, r, centre, diameter));
				let nearby = points.iter().any(|p| d2(centre, p.pos) < 1.25 * 1.25 || p.to.is_some_and(|b| d2(centre, b) < 1.25 * 1.25));
				if !(view.firing && hand || nearby || local < 1.) {
					continue;
				}
				if local < 1. {
					self.original.entry(key).or_insert_with(|| verts.clone());
					for v in &mut verts[start..start + 4] {
						// Independent wearer veil, not part of flash metering.
						v.colour[3] *= local;
					}
				}
				if lazy && selected.is_empty() { clear_meter(&mut self.sum, &mut self.strongest); }
				meter(&mut self.sum, &mut self.strongest, lens, [verts[start], verts[start + 1], verts[start + 2]], tex);
				selected.push((key, start));
			}
		}
		if arc.is_some() && crate::devtune::f32("wfx_dump_lamps", 0.) > 0. {
			eprintln!("[wfx hydra] field {} ring tris {rings} cloud tris {clouds}", view.field);
		}
		self.white.clear();
		// A frame with no metered triangles must never read a prior grid.
		// The independent ring/cloud edits and their log have already run.
		if lazy && selected.is_empty() { return; }
		self.white.extend(self.sum.iter().copied().map(min_rgb).filter(|&v| v > 1.));
		let clipped = self.white.len();
		let keep = (budget * N as f32).round() as usize;
		let mut changed = 0;
		if clipped > keep {
			// Reserve the brightest samples, irrespective of how many cards
			// crossed them. Only an already blown launch needs a shoulder
			// below display white. Away from launch retain full PAL white.
			let cutoff = if keep == 0 { f32::INFINITY } else { *self.white.select_nth_unstable_by(keep, |a, b| b.total_cmp(a)).1 };
			let floor = if view.firing || spread { shoulder.clamp(0., 1.) } else { 1. };
			let mut bounds = [W as f32, H as f32, 0., 0.];
			self.white.clear();
			for (i, &rgb) in self.sum.iter().enumerate() {
				let w = min_rgb(rgb);
				let g = if w > 1. && w <= cutoff {
					let (x, y) = ((i % W) as f32, (i / W) as f32);
					bounds = [bounds[0].min(x), bounds[1].min(y), bounds[2].max(x + 1.), bounds[3].max(y + 1.)];
					let k = ((w - 1.) * 4.).min(1.);
					// Even at a blown intersection, retain at least the strongest
					// individual retail layer in each channel. A lone sprite is unchanged.
					let base = (0..3).map(|u| self.strongest[i][u] / rgb[u]).fold(0., f32::max);
					((1. - (1. - floor) * k) / w).max(base)
				} else {
					1.
				};
				self.white.push(g);
			}
			let map = Map { lens, gain: &self.white, bounds };
			let mut next = 0;
			while next < selected.len() {
				let key = selected[next].0;
				let verts = runs.get_mut(&key).unwrap();
				let prior = changed;
				let mut out = Vec::with_capacity(verts.len());
				let mut prev = 0;
				while next < selected.len() && selected[next].0 == key {
					let start = selected[next].1;
					out.extend_from_slice(&verts[prev..start]);
					if map.shade(&mut out, [verts[start], verts[start + 1], verts[start + 2]], 4) {
						changed += 1;
					}
					prev = start + 4;
					next += 1;
				}
				if changed == prior {
					continue;
				}
				out.extend_from_slice(&verts[prev..]);
				self.original.entry(key).or_insert_with(|| std::mem::take(verts));
				*verts = out;
			}
		}
		if crate::devtune::f32("wfx_dump_lamps", 0.) > 0. && !selected.is_empty() {
			log_meter(view.field, selected.len(), clipped, budget, changed);
		}
	}
}

fn log_meter(field: u32, quads: usize, clipped: usize, budget: f32, changed: i32) {
	eprintln!(
		"[wfx meter] field {} quads {} clipped {:.3}% target {:.3}% edited {} scale 1",
		field,
		quads,
		100. * clipped as f32 / N as f32,
		100. * budget,
		changed
	);
}

fn white_budget(held: u8, points: &[WfxPoint]) -> (bool, f32, f32) {
	use exposure::{Emitter, emitter};
	let fan = points.iter().any(|p| p.tag == 32 + held && emitter(p.tag) == Emitter::Fan);
	let salvo = points.iter().any(|p| p.tag == 32 + held && emitter(p.tag) == Emitter::Salvo);
	let (share, shoulder) = if fan {
		(tune("wfx_fan_share", 0.23), tune("wfx_fan_alpha", 0.44))
	} else if salvo {
		(tune("wfx_salvo_share", 0.15), tune("wfx_salvo_alpha", 0.34))
	} else {
		(1., exposure::retail_alpha())
	};
	let budget = tune("wfx_white_share", 0.015).min(0.015) * share.min(1.);
	(fan || salvo, budget, shoulder)
}

fn streak_protected(tags: &[Option<&[u8; 4]>; 3], points: &[WfxPoint], centre: V) -> bool {
	points.iter().any(|p| {
		if !tags.iter().flatten().any(|t| t.contains(&p.tag)) { return false; }
		let (mid, half) = super::lamp::span(p.pos, p.to.unwrap_or(p.pos));
		super::lamp::dist(mid, half, centre) < 1.25
	})
}

fn coil_protected(centre: V, view: FlashView, points: &[WfxPoint], tags: &[u8; 3]) -> bool {
	(view.coil && d2(centre, view.tip) < 6.25) || points.iter().any(|p| {
		tags.contains(&p.tag) && (d2(centre, p.pos) < 1.5625 || p.to.is_some_and(|b| d2(centre, b) < 1.5625))
	})
}

fn billboard(q: &[Vertex], eye: V) -> Option<(V, f32)> {
	let [a, b, c] = [q[0].pos, q[1].pos, q[2].pos];
	let (a, b, c) = if d2(a, b) > d2(a, c).max(d2(b, c)) {
		(a, c, b)
	} else if d2(b, c) > d2(a, c) {
		(b, a, c)
	} else {
		(a, b, c)
	};
	let u = sub(a, b);
	let v = sub(c, b);
	let (w, l) = (dot(u, u), dot(v, v));
	if w.min(l) < 0.09 * w.max(l) || w + l < 0.0001 || dot(u, v).abs() > 0.075 * (w * l).sqrt() {
		return None;
	}
	let centre = std::array::from_fn(|k| (a[k] + c[k]) * 0.5);
	let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
	let area = dot(n, n).sqrt();
	let z = dot(n, sub(centre, eye)).abs() / area;
	let diameter = d2(a, c).sqrt();
	if !z.is_finite() || z < 0.02 || !diameter.is_finite() {
		return None;
	}
	Some((centre, diameter))
}
