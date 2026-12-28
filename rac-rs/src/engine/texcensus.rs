//! RAC_TEXCENSUS=FILE[,FIELD]: find-out switch, off by default. Once a map is loaded, one line per picture in use is written: content id,
//! size, whether it comes from the disc, what uses it, pieces, square metres, texels a metre, one place. Only what the running game holds in
//! memory. The scene (fast packet, or the plain world where a map has none), the sky, the live objects and the effects seen so far. The game
//! ends as soon as the list is written.
use rac_formats::census::{self, DISC, T, Thumb};
use rac_formats::level::Texture;
use rac_formats::mesh::Mesh;
use rac_formats::shrubs::bare_key;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

use super::texcensus_look as detail;

/// Bins of the texel density, eight an octave.
const BINS: usize = 160;
type V = [f32; 3];

/// Where the player can walk: cells of 4 m, widened by 16 m each way. Without it everything counts as near.
#[derive(Default, Clone)]
struct Walk {
	lo: V,
	n: [usize; 3],
	bits: Vec<bool>,
}
const CELL: f32 = 4.;

impl Walk {
	fn of(floors: &[[V; 3]]) -> Self {
		let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
		for p in floors.iter().flatten() {
			for k in 0..3 {
				(lo[k], hi[k]) = (lo[k].min(p[k] - 20.), hi[k].max(p[k] + 20.));
			}
		}
		let n: [usize; 3] = std::array::from_fn(|k| ((hi[k] - lo[k]) / CELL).max(0.) as usize + 1);
		if floors.is_empty() || n.iter().product::<usize>() > 200_000_000 {
			return Self::default();
		}
		let mut bits = vec![false; n.iter().product()];
		for q in floors {
			// Points of the triangle no more than a cell apart.
			let long = (0..3).map(|i| sub(q[(i + 1) % 3], q[i]).iter().map(|v| v * v).sum::<f32>().sqrt()).fold(0., f32::max);
			let m = ((long / CELL).ceil() as usize).clamp(1, 64);
			for a in 0..=m {
				for b in 0..=m - a {
					let (u, v) = (a as f32 / m as f32, b as f32 / m as f32);
					let c: [usize; 3] = std::array::from_fn(|k| ((q[0][k] + (q[1][k] - q[0][k]) * u + (q[2][k] - q[0][k]) * v - lo[k]) / CELL) as usize);
					bits[(c[2] * n[1] + c[1]) * n[0] + c[0]] = true;
				}
			}
		}
		for step in [1, n[0], n[0] * n[1]] {
			for _ in 0..4 {
				let old = bits.clone();
				for i in 0..bits.len() {
					bits[i] = old[i] || (i >= step && old[i - step]) || old.get(i + step).is_some_and(|v| *v);
				}
			}
		}
		Self { lo, n, bits }
	}
	fn has(&self, p: V) -> bool {
		self.bits.is_empty() || {
			let c: [f32; 3] = std::array::from_fn(|k| (p[k] - self.lo[k]) / CELL);
			(0..3).all(|k| c[k] >= 0. && (c[k] as usize) < self.n[k]) && self.bits[(c[2] as usize * self.n[1] + c[1] as usize) * self.n[0] + c[0] as usize]
		}
	}
	fn near(&self, p: [V; 3]) -> bool {
		self.has(middle(p)) || p.iter().any(|&p| self.has(p))
	}
}

/// The floors of the collision, before the scene is built.
pub fn floors(f: &[[V; 3]]) {
	let w = Walk::of(f);
	eprintln!("texcensus: {} floors, walk cells {:?}", f.len(), w.n);
	state(|s| s.walk = w);
}

/// Everything one user of a picture adds up: `hist`, `area`, `big` near where the player walks, `all` everywhere.
struct Use {
	hist: [f32; BINS],
	area: f64,
	all: f64,
	pieces: usize,
	/// Largest single triangle: its area and middle.
	big: (f32, V),
	by: BTreeMap<String, f64>,
}

impl Default for Use {
	fn default() -> Self {
		Self { hist: [0.; BINS], area: 0., all: 0., pieces: 0, big: (0., [0.; 3]), by: BTreeMap::new() }
	}
}

impl Use {
	fn add(&mut self, area: f32, density: f32, times: f32, near: bool) {
		if area.is_finite() && density.is_finite() && area > 0. {
			self.all += f64::from(area * times);
			if !near {
				return;
			}
			let k = ((density.max(1e-3).log2() + 4.) * 8.).clamp(0., BINS as f32 - 1.) as usize;
			self.hist[k] += area * times;
			self.area += f64::from(area * times);
		}
	}
	fn join(&mut self, o: &Use) {
		for (a, b) in self.hist.iter_mut().zip(&o.hist) {
			*a += b;
		}
		self.area += o.area;
		self.all += o.all;
		self.pieces += o.pieces;
		if o.big.0 > self.big.0 {
			self.big = o.big;
		}
		for (k, v) in &o.by {
			*self.by.entry(k.clone()).or_default() += v;
		}
	}
	/// Density below which this share of the surface lies.
	fn at(&self, share: f64) -> f32 {
		let mut left = self.hist.iter().map(|&v| f64::from(v)).sum::<f64>() * share;
		for (k, &v) in self.hist.iter().enumerate() {
			left -= f64::from(v);
			if left <= 0. {
				return ((k as f32 + 0.5) / 8. - 4.).exp2();
			}
		}
		0.
	}
}

/// What is known of a picture itself.
#[derive(Clone)]
pub struct Look {
	pub(crate) id: u64,
	pub(crate) w: usize,
	pub(crate) h: usize,
	pub(crate) thumb: Option<Thumb>,
	/// Error against the picture halved 1, 2, 3 .. times and enlarged again, as a share of its contrast.
	pub(crate) soft: Vec<f32>,
	/// Contrast, share of black texels, different colours (4 bits a channel), largest distance between the channels.
	pub(crate) std: f32,
	pub(crate) dark: f32,
	pub(crate) colours: usize,
	pub(crate) chroma: f32,
}

struct Row {
	group: &'static str,
	look: Look,
	/// What the renderer does with the picture (rock, masonry, relief sheet ..), or "-".
	code: String,
	name: String,
	used: Use,
}

#[derive(Default)]
struct State {
	level: usize,
	chunk: usize,
	scene: Vec<Row>,
	plain: Vec<Row>,
	sky: Vec<Row>,
	effects: HashMap<u64, Row>,
	/// Kind of the original pieces: 0 terrain, 1 tie, 2 shrub.
	pieces: Vec<u8>,
	walk: Walk,
	/// Disc picture -> size of the replacement the game has loaded for it (0 = named, but it could not be read).
	have: HashMap<u64, (usize, usize)>,
	done: bool,
}
static STATE: Mutex<Option<State>> = Mutex::new(None);

pub fn on() -> bool {
	census::ask().is_some()
}
fn state<R>(f: impl FnOnce(&mut State) -> R) -> R {
	f(STATE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default())
}
fn sub(a: V, b: V) -> V {
	std::array::from_fn(|i| a[i] - b[i])
}
/// Area of a triangle and the texels a metre of a picture `w` x `h` on it.
fn measure(p: [V; 3], uv: [[f32; 2]; 3], w: f32, h: f32) -> (f32, f32) {
	let (e, f) = (sub(p[1], p[0]), sub(p[2], p[0]));
	let c = [e[1] * f[2] - e[2] * f[1], e[2] * f[0] - e[0] * f[2], e[0] * f[1] - e[1] * f[0]];
	let double = c.iter().map(|v| v * v).sum::<f32>().sqrt();
	let (a, b) = ([uv[1][0] - uv[0][0], uv[1][1] - uv[0][1]], [uv[2][0] - uv[0][0], uv[2][1] - uv[0][1]]);
	(double * 0.5, ((a[0] * b[1] - a[1] * b[0]).abs() * w * h / double.max(1e-9)).sqrt())
}
fn middle(p: [V; 3]) -> V {
	std::array::from_fn(|i| (p[0][i] + p[1][i] + p[2][i]) / 3.)
}

/// The original pieces of a map, in the order of its scenery catalogue.
pub(crate) fn pieces(kinds: impl Iterator<Item = u8>) {
	if on() {
		let v: Vec<u8> = kinds.collect();
		state(|s| s.pieces = v);
	}
}

/// The fast packet of a map as it goes to the card.
#[cfg(feature = "scene-winner")]
pub(crate) fn packet(level: usize, chunk: usize, g: &BTreeMap<String, Vec<u8>>) {
	if !on() {
		return;
	}
	let rows = scene(g).unwrap_or_default();
	eprintln!("texcensus: map {level} terrain {chunk}: packet with {} pictures in use", rows.len());
	state(|s| {
		(s.level, s.chunk) = (level, chunk);
		s.scene = rows;
	});
}

#[cfg(feature = "scene-winner")]
fn scene(g: &BTreeMap<String, Vec<u8>>) -> Option<Vec<Row>> {
	use rayon::prelude::*;
	let get = |k: &str| g.get(k).map(|v| &v[..]);
	let v: Vec<[f32; 8]> = get("vertices")?.chunks_exact(32).map(bytemuck::pod_read_unaligned).collect();
	let ix: Vec<u32> = get("indices")?.chunks_exact(4).map(bytemuck::pod_read_unaligned).collect();
	let batches: Vec<[u32; 4]> = get("batches")?.chunks_exact(16).map(bytemuck::pod_read_unaligned).collect();
	let pages: Vec<[f32; 8]> = get("pages")?.chunks_exact(32).map(bytemuck::pod_read_unaligned).collect();
	let items: Vec<[f32; 24]> = get("instances")?.chunks_exact(96).map(bytemuck::pod_read_unaligned).collect();
	let style: Vec<u32> = get("style")?.chunks_exact(4).skip(48).map(bytemuck::pod_read_unaligned).collect();
	let gone: std::collections::HashSet<usize> = get("source_replacements").unwrap_or_default().chunks_exact(8).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]) as usize).collect();
	let kinds = state(|s| std::mem::take(&mut s.pieces));
	let walk = state(|s| s.walk.clone());
	let owner: Vec<&str> = get("instances.tsv").and_then(|t| std::str::from_utf8(t).ok()).map(|t| {
		t.lines().skip(1).map(|l| {
			let mut c = l.split_whitespace().skip(1);
			match c.next().unwrap_or("?") {
				"PAL" => match c.nth(2).and_then(|p| p.parse::<usize>().ok()).and_then(|p| kinds.get(p)) {
					Some(0) => "game/ground",
					Some(1) => "game/building",
					Some(2) => "game/shrub",
					_ => "game/piece",
				},
				a => a,
			}
		}).collect()
	}).unwrap_or_default();
	// Every shape once: per page its triangles by area and density, then each placement with its scale.
	type Shape = Vec<(usize, Vec<(f32, f32, [V; 3])>)>;
	let side = |p: usize| pages.get(p).map_or(0., |p| match p[0] as i32 { 0 => 128., 1 => 512., _ => 1280f32 });
	let shapes: Vec<Shape> = batches.par_iter().map(|b| {
		let list = ix.get(b[0] as usize..(b[0] + b[1] + b[2]) as usize).unwrap_or_default();
		let mut by: BTreeMap<usize, Vec<(f32, f32, [V; 3])>> = BTreeMap::new();
		for t in list.chunks_exact(3) {
			let q = [0, 1, 2].map(|j| v[t[j] as usize]);
			let p = q.map(|q| [q[0], q[1], q[2]]);
			let page = q[0][3] as usize;
			let m = measure(p, q.map(|q| [q[4], q[5]]), side(page), side(page));
			by.entry(page).or_default().push((m.0, m.1, p));
		}
		by.into_iter().collect()
	}).collect();
	let mut used: HashMap<usize, Use> = HashMap::new();
	for (id, m) in items.iter().enumerate().filter(|(id, m)| m[23] >= 0. && !gone.contains(id)) {
		let r = |i: usize| [m[4 * i], m[4 * i + 1], m[4 * i + 2]];
		let (a, b, c) = (r(0), r(1), r(2));
		let det = a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0]);
		let k = det.abs().cbrt();
		for (page, list) in shapes.get(m[15] as usize).into_iter().flatten() {
			let u = used.entry(*page).or_default();
			let before = u.all;
			for &(area, dense, p) in list {
				let p = p.map(|at| std::array::from_fn(|r| (0..3).map(|c| m[4 * r + c] * at[c]).sum::<f32>() + m[4 * r + 3]));
				let near = walk.near(p);
				u.add(area * k * k, dense / k.max(1e-6), 1., near);
				if near && area * k * k > u.big.0 {
					u.big = (area * k * k, middle(p));
				}
			}
			u.pieces += 1;
			let sum = u.all - before;
			let name = owner.get(id).copied().unwrap_or("added");
			if let Some(v) = u.by.get_mut(name) {
				*v += sum;
			} else {
				u.by.insert(name.to_string(), sum);
			}
		}
	}
	// Layer after layer, each with its 8 steps.
	let picture = |p: &[f32; 8]| -> Option<(usize, &[[u8; 4]])> {
		let k = p[0] as usize;
		let n = [128usize, 512, 1280][k.min(2)];
		let layer: usize = (0..8).map(|k| (n >> k).pow(2) * 4).sum();
		let bank = get(&format!("bank{k}"))?;
		let at = p[1] as usize * layer;
		Some((n, bytemuck::cast_slice(bank.get(at..at + n * n * 4)?)))
	};
	let mut list: Vec<(usize, Use)> = used.into_iter().collect();
	list.sort_by_key(|u| u.0);
	Some(list.into_par_iter().filter_map(|(page, used)| {
		let p = pages.get(page)?;
		let (n, px) = picture(p)?;
		let bits = style.get(page).copied().unwrap_or(0);
		let panel = (bits >> 14) & 15;
		let code = match p[3] {
			x if x == -78. || x == -79. => "rock".into(),
			x if x == -80. => "ice".into(),
			x if (-85. ..=-81.).contains(&x) => format!("masonry{}", -x),
			_ if panel > 0 => format!("sheet{panel}"),
			x if x < 0. => format!("role{}", -x),
			_ => "-".to_string(),
		};
		Some(Row { group: "scene", look: detail::look(n, n, px, true), code, name: format!("page {page} class {} gain {:.2},{:.2},{:.2}", p[2], p[4], p[5], p[6]), used })
	}).collect())
}

fn faces<'a>(out: &mut BTreeMap<u32, Use>, m: &Mesh, size: &dyn Fn(u32) -> (f32, f32), scale: f32, times: f32, at: impl Fn(V) -> V, name: &str, own: impl Fn(u32) -> bool, walk: Option<&Walk>) {
	let mut seen = std::collections::HashSet::new();
	for (k, f) in &m.faces {
		let k = bare_key(*k);
		let q = f.map(|i| i as usize);
		let (Some(p), Some(uv)) = (corners(&m.positions, q), corners(&m.uvs, q)) else { continue };
		// A fixed finish: a colour of a table, no place on a picture.
		let k = if uv[0][1] < -9. { u32::MAX } else { k };
		if !own(k) {
			continue;
		}
		let (w, h) = if k == u32::MAX { (0., 0.) } else { size(k) };
		let (area, dense) = measure(p, uv, w, h);
		let u = out.entry(k).or_default();
		let near = walk.is_none_or(|w| w.near(p));
		u.add(area * scale * scale, dense / scale.max(1e-6), times, near);
		if near && area * scale * scale > u.big.0 {
			u.big = (area * scale * scale, at(middle(p)));
		}
		*u.by.entry(name.to_string()).or_default() += f64::from(area * scale * scale * times);
		if seen.insert(k) {
			u.pieces += times as usize;
		}
	}
}
fn corners<C: Copy>(v: &[C], f: [usize; 3]) -> Option<[C; 3]> {
	Some([*v.get(f[0])?, *v.get(f[1])?, *v.get(f[2])?])
}

/// The plain world of a map (what is drawn where it has no packet) and its sky. `repl`: the pictures that replace the disc's.
pub fn world(level: usize, chunk: usize, meshes: [(&str, Vec<&Mesh>); 3], textures: &HashMap<u32, Texture>, sky: Option<&rac_formats::sky::Sky>, repl: Option<Arc<crate::texpack::repl::LevelRepl>>) {
	if !on() {
		return;
	}
	if let Some(r) = &repl {
		r.wait(std::time::Duration::from_secs(60));
	}
	let held = |k: u32| -> Option<Look> {
		let t = repl.as_ref()?.entry(k)?;
		let t = match &*t.cpu.lock().unwrap() {
			crate::texpack::repl::Cpu::Ready(t) => t.clone(),
			_ => return None,
		};
		let m = t.mips.first()?;
		Some(detail::packed(m.w as usize, m.h as usize, &m.data))
	};
	let have: HashMap<u64, (usize, usize)> = textures.iter().filter_map(|(&k, t)| {
		repl.as_ref()?.entry(k)?;
		Some((census::id(t.w, t.h, &t.rgba), held(k).map_or((0, 0), |l| (l.w, l.h))))
	}).collect();
	let bad = have.values().filter(|v| v.0 == 0).count();
	eprintln!("texcensus: map {level}: {} disc pictures of the world, {} with a replacement loaded, {bad} of them not readable", textures.len(), have.len());
	state(|s| s.have.extend(have));
	let walk = state(|s| s.walk.clone());
	let list = |parts: &[(&str, Vec<&Mesh>)], textures: &HashMap<u32, Texture>, group: &'static str| -> Vec<Row> {
		let mut looks: HashMap<u32, Look> = HashMap::new();
		for (_, ms) in parts {
			for k in ms.iter().flat_map(|m| m.faces.iter().map(|f| bare_key(f.0))) {
				if !looks.contains_key(&k) {
					if let Some(l) = held(k).or_else(|| textures.get(&k).map(|t| detail::look(t.w, t.h, &t.rgba, false))) {
						looks.insert(k, l);
					}
				}
			}
		}
		let mut out = BTreeMap::new();
		for (name, ms) in parts {
			for m in ms {
				faces(&mut out, m, &|k| looks.get(&k).map_or((0., 0.), |l| (l.w as f32, l.h as f32)), 1., 1., |p| p, name, |k| k != u32::MAX, (group == "plain").then_some(&walk));
			}
		}
		out.into_iter().filter_map(|(k, used)| Some(Row { group, look: looks.get(&k)?.clone(), code: "-".into(), name: format!("key {k:x}"), used })).collect()
	};
	let plain = list(&meshes, textures, "plain");
	let sky = sky.map(|s| list(&[("sky", s.meshes.iter().collect())], &s.textures, "sky")).unwrap_or_default();
	eprintln!("texcensus: map {level} terrain {chunk}: plain world {} pictures, sky {}", plain.len(), sky.len());
	state(|s| {
		(s.level, s.chunk) = (level, chunk);
		(s.plain, s.sky) = (plain, sky);
	});
}

/// A picture of the effect layers (sparks, smoke, water strips ..), as drawn.
pub(crate) fn effect(t: &Texture) {
	if !on() || t.w * t.h < 16 || t.rgba.len() != t.w * t.h {
		return;
	}
	let id = census::id(t.w, t.h, &t.rgba);
	state(|s| {
		s.effects.entry(id).or_insert_with(|| Row { group: "effect", look: detail::look(t.w, t.h, &t.rgba, false), code: "-".into(), name: "-".into(), used: Use::default() }).used.pieces += 1;
	});
}

/// One class of live objects.
pub struct Body<'a> {
	/// weapon or hero, character, object ..
	pub kind: &'a str,
	pub name: String,
	pub mesh: &'a Mesh,
	/// Metres a unit of the mesh, how many stand on the map, one place.
	pub scale: f32,
	pub count: usize,
	pub at: V,
}

/// The live objects are known: the list is written and the game ends.
pub fn finish(bodies: &[Body<'_>], textures: &impl crate::viewer::gpu::plan64::TextureSet) {
	use rayon::prelude::*;
	if state(|s| std::mem::replace(&mut s.done, true)) {
		return;
	}
	let Some((file, _)) = census::ask() else { return };
	let rows: Vec<Row> = bodies.par_iter().flat_map_iter(|b| {
		let mut out = BTreeMap::new();
		let paged = b.mesh.uvs.iter().any(|&uv| crate::viewer::studio::body_page::on_page(uv));
		faces(&mut out, b.mesh, &|k| textures.get(&k).map_or((0., 0.), |t| (t.w as f32, t.h as f32)), b.scale, b.count.max(1) as f32, |_| b.at, b.kind, |_| true, None);
		out.into_iter().filter_map(|(k, mut used)| {
			used.pieces = b.count;
			let mut code = String::from("-");
			let look = if k == u32::MAX {
				code = "table of finishes".into();
				detail::none()
			} else {
				let t = textures.get(&k)?;
				// A page with a companion under it (roughness, metal ..): the colour is the upper half.
				let h = if paged && t.h == 2 * t.w { t.h / 2 } else { t.h };
				detail::look(t.w, h, &t.rgba[..t.w * h], false)
			};
			Some(Row { group: "object", look, code, name: format!("{} key {k:x}{}", b.name, if paged { " own page" } else { "" }), used })
		}).collect::<Vec<_>>()
	}).collect();
	let text = state(|s| {
		let scene = if s.scene.is_empty() { &s.plain } else { &s.scene };
		let mut all: Vec<&Row> = scene.iter().chain(&s.sky).chain(&rows).collect();
		all.extend(s.effects.values());
		write(s.level, s.chunk, &all, &s.have)
	});
	let ok = std::fs::write(file, text);
	eprintln!("texcensus: written {file}: {}", ok.is_ok());
	std::process::exit(0);
}

/// Same content, same group and same treatment = one line.
fn write(level: usize, chunk: usize, all: &[&Row], have: &HashMap<u64, (usize, usize)>) -> String {
	use std::fmt::Write;
	let mut one: BTreeMap<(&str, u64, &str), (&Row, Use, Vec<&str>)> = BTreeMap::new();
	for r in all {
		// Finishes without a picture: one line a class.
		let id = if r.look.w == 0 { r.name.bytes().fold(7u64, |a, b| a.wrapping_mul(31).wrapping_add(b.into())) } else { r.look.id };
		let e = one.entry((r.group, id, &r.code)).or_insert_with(|| (r, Use::default(), Vec::new()));
		e.1.join(&r.used);
		e.2.push(&r.name);
	}
	let disc = DISC.lock().unwrap_or_else(|e| e.into_inner());
	let disc = disc.as_ref();
	let known: Vec<(u64, [f32; T * T], &census::Disc)> = disc.into_iter().flatten().filter_map(|(k, d)| Some((*k, detail::level(&d.thumb)?, d))).collect();
	let mut out = String::from("map\tterrain\tgroup\tid\tw\th\torigin\tlike\tlike_w\tlike_h\tcorr\tsoft\tcontrast\tdark\tcolours\tchroma\tcode\tpieces\tarea\tall\tmedian\tlow\tx\ty\tz\tbig\tby\thist\thave_w\thave_h\tnames\n");
	for ((group, id, code), (r, u, names)) in &one {
		let l = &r.look;
		let same = disc.is_some_and(|d| d.contains_key(&l.id));
		let like = l.thumb.as_ref().and_then(detail::level).and_then(|t| known.iter().map(|k| (detail::corr(&t, &k.1), k)).max_by(|a, b| a.0.total_cmp(&b.0)));
		let origin = if l.w == 0 { "none" } else if same { "disc" } else { "other" };
		let (c, k) = like.map_or((0., None), |(c, k)| (c, Some(k)));
		// The replacement loaded for this very picture, or for the disc picture it is an enlarged copy of (corr says how sure).
		let better = have.get(id).or_else(|| k.and_then(|k| have.get(&k.0)));
		let by: Vec<String> = u.by.iter().map(|(k, v)| format!("{k}={v:.1}")).collect();
		let hist: Vec<String> = u.hist.iter().enumerate().filter(|(_, v)| **v > 0.).map(|(k, v)| format!("{k}:{v:.2}")).collect();
		let soft: Vec<String> = l.soft.iter().map(|v| format!("{v:.3}")).collect();
		let _ = writeln!(out, "{level}\t{chunk}\t{group}\t{id:016x}\t{}\t{}\t{origin}\t{:016x}\t{}\t{}\t{c:.3}\t{}\t{:.1}\t{:.2}\t{}\t{:.1}\t{code}\t{}\t{:.2}\t{:.2}\t{:.1}\t{:.1}\t{:.1}\t{:.1}\t{:.1}\t{:.2}\t{}\t{}\t{}\t{}\t{}",
			l.w, l.h, k.map_or(0, |k| k.0), k.map_or(0, |k| k.2.w), k.map_or(0, |k| k.2.h), soft.join(","), l.std, l.dark, l.colours, l.chroma, u.pieces, u.area, u.all, u.at(0.5), u.at(0.05), u.big.1[0], u.big.1[1], u.big.1[2], u.big.0,
			by.join(","), hist.join(","), better.map_or(-1, |b| b.0 as i64), better.map_or(-1, |b| b.1 as i64), names.iter().take(6).copied().collect::<Vec<_>>().join(" | "));
	}
	out
}
