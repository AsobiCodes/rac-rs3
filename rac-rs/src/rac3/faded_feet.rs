//! The feet of rocks and towers that stand in mist. The game has no mist for them: the lowest strip of such a piece has a picture of its
//! own whose alpha falls evenly from 255 at its top edge to 0 at the foot, drawn over the sky (tie materials of mode 0x44) [C: disc
//! census of all maps, every picture that fades evenly to nothing at a free lower edge: ties and ground of the maps 1, 16 and 26, no other]. The scene that stands in for the ties has no such fade, so the heights of
//! these strips go to the engine, which lets everything there fade into the sky behind it (viewer/feetmist.rs). A strip with ground at its lower edge is only a
//! soft join of two surfaces and does not count.
//! Our picture of such a strip was cut where its alpha falls under the cut-out test: a hard, ragged end far above the foot, with windows and
//! ledges hanging free below it. The strips of a class with a free foot are drawn whole instead (`LitTie::closed`), down to where the
//! game lets them end, and the haze alone fades them and all that sits on them (viewer/feetmist_near.rs).
use crate::tie_modes::{Classes, OVER};
use rac_engine::viewer::feetmist::{near, Field, Foot, GROUND};
use rac_formats::level::{texture_key, Texture, TextureGroup};
use rac_formats::mesh::Mesh;
use rac_formats::shrubs::MATERIAL_BITS;
use rac_formats::ties::LitTie;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Cell of the ground table in metres, and how far around a foot ground counts.
const CELL: f32 = 4.;
const AROUND: i32 = 2;

/// A picture that fades evenly from one edge to the opposite one: along which coordinate (0 = u, 1 = v), and its mean alpha (0..1) on the
/// way. The game lays the same kind of picture upright and sideways (map 16, tie 0x1d15: 0x20058 and 0x20057 on one tower).
struct Ramp {
	axis: usize,
	rows: Vec<f32>,
}

fn ramp(t: &Texture) -> Option<Ramp> {
	let (w, h) = (t.w as usize, t.h as usize);
	if w < 8 || h < 8 || t.rgba.len() < w * h {
		return None;
	}
	let alpha = |x: usize, y: usize| t.rgba[y * w + x][3] as f32;
	let rows: Vec<f32> = (0..h).map(|y| (0..w).map(|x| alpha(x, y)).sum::<f32>() / (w as f32 * 255.)).collect();
	let columns: Vec<f32> = (0..w).map(|x| (0..h).map(|y| alpha(x, y)).sum::<f32>() / (h as f32 * 255.)).collect();
	let falls = |a: &mut dyn Iterator<Item = f32>| {
		let a: Vec<f32> = a.collect();
		a[0] >= 0.85 && a[a.len() - 1] <= 0.05 && a.windows(2).filter(|r| r[1] > r[0] + 0.03).count() <= 2
	};
	[(1, rows), (0, columns)].into_iter().find(|(_, a)| falls(&mut a.iter().copied()) || falls(&mut a.iter().rev().copied())).map(|(axis, rows)| Ramp { axis, rows })
}

/// The heights solid surfaces reach in each cell of the plan.
#[derive(Default)]
struct Ground(HashMap<(i32, i32), Vec<f32>>);

impl Ground {
	fn cell(p: [f32; 3]) -> (i32, i32) {
		((p[0] / CELL).floor() as i32, (p[1] / CELL).floor() as i32)
	}

	fn add(&mut self, [a, b, c]: [[f32; 3]; 3]) {
		let span = (0..2).map(|j| a[j].max(b[j]).max(c[j]) - a[j].min(b[j]).min(c[j])).fold(0., f32::max);
		let n = (1 + (span / 3.) as usize).min(200);
		for i in 0..=n {
			for j in 0..=n - i {
				let (p, q) = (i as f32 / n as f32, j as f32 / n as f32);
				let v: [f32; 3] = std::array::from_fn(|k| a[k] + (b[k] - a[k]) * p + (c[k] - a[k]) * q);
				self.0.entry(Self::cell(v)).or_default().push(v[2]);
			}
		}
	}

	/// Is there a surface at the height of `p` or below it?
	fn under(&self, p: [f32; 3]) -> bool {
		let (x, y) = Self::cell(p);
		(-AROUND..=AROUND).any(|i| (-AROUND..=AROUND).any(|j| self.0.get(&(x + i, y + j)).is_some_and(|v| v.iter().any(|&z| z < p[2] + 1.5))))
	}
}

/// The feet of one triangle with the picture `rows` (its corners `q`, their place `v` along the fade): where it fades to nothing. A strip
/// is often cut into rows of triangles, so the lowest one need not reach the solid part: its slope tells both ends. False = it does not
/// fade downwards: a surface like any other.
fn foot(rows: &[f32], q: [[f32; 3]; 3], v: [f32; 3], tie: u32, key: u32, mut put: impl FnMut(Foot)) -> bool {
	let base = v[0].min(v[1]).min(v[2]).floor();
	let a = v.map(|y| rows[((y - base).clamp(0., 1.) * (rows.len() - 1) as f32) as usize]);
	let (mut hi, mut lo) = (0, 0);
	for i in 1..3 {
		if a[i] > a[hi] { hi = i; }
		if a[i] < a[lo] { lo = i; }
	}
	let rise = q[hi][2] - q[lo][2];
	if rise < 0.5 { return rise > -0.5 && a[lo] < 0.5; }
	if a[lo] > 0.15 || a[hi] - a[lo] < 0.2 { return true; }
	let slope = rise / (a[hi] - a[lo]);
	let (end, full) = (q[lo][2] - a[lo] * slope, q[lo][2] + slope * (1. - a[lo]));
	put(Foot { at: q[lo], full, tie, key, corner: true });
	if !near::on() { return true; }
	// The whole width of the piece in the plan, not its corners alone: the nearest foot decides at each place.
	let span = (0..2).map(|j| q[0][j].max(q[1][j]).max(q[2][j]) - q[0][j].min(q[1][j]).min(q[2][j])).fold(0., f32::max);
	let n = (1 + (span / 1.5) as usize).min(60);
	for i in 0..=n {
		let at = |a: [f32; 3], b: [f32; 3]| [a[0] + (b[0] - a[0]) * i as f32 / n as f32, a[1] + (b[1] - a[1]) * i as f32 / n as f32, end];
		[(0, 1), (1, 2), (2, 0)].map(|(j, k)| put(Foot { at: at(q[j], q[k]), full, tie, key, corner: false }));
	}
	true
}

/// The fading strips to be drawn whole, by class.
pub type Strips = HashMap<u32, Vec<u32>>;

/// Every faded foot that hangs free, and the strips they belong to. `ties` with the keys of the level file; `class` = the class of each of them.
pub fn feet(terrain: &[Mesh], ties: &[LitTie], class: &[u32], textures: &HashMap<u32, Texture>, modes: &Classes) -> (Vec<Foot>, Strips) {
	let key = |t: u8| texture_key(TextureGroup::Tie, t as u32);
	let mut over: HashSet<u32> = modes.values().flatten().filter(|m| m.alpha == OVER).map(|m| key(m.texture)).collect();
	over.extend(terrain.iter().flat_map(|m| &m.faces).map(|f| f.0 & !MATERIAL_BITS));
	let ramps: HashMap<u32, Ramp> = over.into_iter().filter_map(|k| Some((k, ramp(textures.get(&k)?)?))).collect();
	if ramps.is_empty() {
		return Default::default();
	}
	let mut ground = Ground::default();
	let corners = |m: &Mesh, f: &[u32; 3]| f.map(|k| m.positions[k as usize]);
	let mut found = Vec::new();
	for (m, f) in terrain.iter().flat_map(|m| m.faces.iter().map(move |f| (m, f))) {
		let (key, q) = (f.0 & !MATERIAL_BITS, corners(m, &f.1));
		match ramps.get(&key) {
			Some(r) if foot(&r.rows, q, f.1.map(|k| m.uvs[k as usize][r.axis]), GROUND, key, |f| found.push((GROUND, f))) => {}
			_ => ground.add(q),
		}
	}
	for (tie, (t, c)) in ties.iter().zip(class).enumerate() {
		let tie = tie as u32;
		let m = &t.lods[0];
		for f in &m.faces {
			let (k, q) = (f.0 & !MATERIAL_BITS, corners(m, &f.1));
			let faded = ramps.get(&k).filter(|_| modes.get(c).is_some_and(|x| x.iter().any(|m| m.alpha == OVER && key(m.texture) == k)));
			match faded {
				Some(r) if foot(&r.rows, q, f.1.map(|k| m.uvs[k as usize][r.axis]), tie, k, |f| found.push((*c, f))) => {}
				_ => ground.add(q),
			}
		}
	}
	found.retain(|f| !ground.under(f.1.at));
	let mut strips = Strips::new();
	for (class, f) in found.iter().filter(|f| near::on() && f.0 != GROUND) {
		let list = strips.entry(*class).or_default();
		if !list.contains(&f.key) { list.push(f.key); }
	}
	(found.into_iter().map(|f| f.1).collect(), strips)
}

/// The haze for these feet; it stays under every floor of `coll` (the level's collision).
pub fn field(level: usize, feet: &[Foot], coll: Option<&rac_formats::physics::World>) -> Option<Arc<Field>> {
	let floors = coll.into_iter().flat_map(|c| &c.tris).filter(|t| t.n[2] > 0.5).map(|t| t.v);
	let f = Field::new(feet, floors)?;
	eprintln!("rac3: level {level}: {} faded feet, solid from {:.1} to {:.1} m", feet.len(), f.range.0, f.range.1);
	Some(Arc::new(f))
}
