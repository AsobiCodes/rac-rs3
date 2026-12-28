//! [PC] Detailed bodies at less work for the processor (RAC_TUNE lean_pose=1: Medium and Low; 2 = the default: High too).
//! A body of hundreds of thousands of vertices was bent on the processor in every picture, copied to the card, and handed to the
//! rays whole. Here the card bends it for everything drawn (gpu/pose_lean.rs, the same sums), the processor bends only the corners of a
//! coarser shell, and only that shell goes to the rays. The arrays keep their full length: what is not a corner keeps an older place, so
//! nothing on the processor may read a lean body's vertices but those `need` asked for; the corners stand in `Shell`.
use rac_formats::mobies::{MobyClass, Skin};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};

pub(super) type Row = ([f32; 3], [f32; 3], Skin);

/// Vertices of a class with what bends them side by side: read out of the big arrays one by one they cost a wait for the memory each.
#[derive(Clone, Default)]
pub struct Part {
	pub at: Vec<usize>,
	pub(super) rows: Vec<Row>,
	#[cfg(all(target_arch="x86_64", not(target_feature="avx")))]
	pub(super) quads: Option<Arc<super::large::fast::quads::Plan>>,
}
impl Part {
	pub(super) fn new(c: &MobyClass, at: Vec<usize>) -> Self {
		Part { rows: at.iter().map(|&i| (c.mesh.positions[i], c.normals[i], c.skin[i])).collect(), at, ..Default::default() }
	}
	fn corners(c: &MobyClass, at: Vec<usize>) -> Self {
		let part = Self::new(c, at);
		#[cfg(all(target_arch="x86_64", not(target_feature="avx")))]
		if part.rows.len() >= 256 && crate::devtune::f32("pose_quads", 0.) > 0.5 {
			let plan = super::large::fast::quads::Plan::new(&part.rows);
			return Self { quads: Some(Arc::new(plan)), ..part };
		}
		part
	}
	pub(super) fn bend(&self, mats: &[[f32; 12]], unit: f32, serial: bool) -> Vec<([f32; 3], [f32; 3])> {
		self.map(serial, |(p, n, s)| rac_formats::anim::skin_vertex(p, n, s, mats, unit))
	}
	pub(super) fn map<T: Send>(&self, serial: bool, vertex: impl Fn(&Row) -> T + Sync + Send) -> Vec<T> {
		use rayon::prelude::*;
		if serial {
			self.rows.iter().map(vertex).collect()
		} else {
			self.rows.par_iter().with_min_len(4096).map(vertex).collect()
		}
	}
}
/// The shell of a class: vertices of the class, faces over them.
pub struct Form {
	pub corners: Part,
	pub faces: Vec<(u32, [u32; 3])>,
	/// Further vertices kept in place for a reader on the processor.
	pub extra: Part,
}
/// The corners of one picture.
#[derive(Default)]
pub struct Shell {
	pub pts: Vec<[f32; 3]>,
	/// The farthest corner from the body's origin.
	pub reach: f32,
}
impl Form {
	pub(super) fn bend(&self, c: &MobyClass, mats: &[[f32; 12]], serial: bool) -> Shell {
		let positions_only = crate::devtune::f32("shell_positions", 1.) > 0.5;
		self.bend_shell(mats, c.scale / 1024., serial, positions_only)
	}
	fn bend_shell(&self, mats: &[[f32; 12]], unit: f32, serial: bool, positions_only: bool) -> Shell {
		let pts = if positions_only {
			self.corners.map(serial, |(p, _, s)| s.skin_position(p, mats, unit))
		} else {
			self.corners.bend(mats, unit, serial).into_iter().map(|v| v.0).collect()
		};
		Shell::from_points(pts)
	}
}

impl Shell {
	pub(super) fn from_points(pts: Vec<[f32; 3]>) -> Self {
		let reach = pts.iter().map(|p| p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).fold(0f32, f32::max).sqrt();
		Shell { pts, reach }
	}
}
#[derive(Default)]
struct Known {
	class: Weak<MobyClass>,
	form: Option<Arc<Form>>,
	asked: HashSet<u32>,
}
static KNOWN: Mutex<Option<HashMap<usize, Known>>> = Mutex::new(None);
/// The card can bend (its pipeline is there).
pub(in crate::viewer) static READY: AtomicBool = AtomicBool::new(false);

pub fn wanted() -> bool {
	static TIER: OnceLock<bool> = OnceLock::new();
	let small = *TIER.get_or_init(|| std::env::var("RAC_RENDER_TIER").is_ok_and(|v| v == "medium" || v == "low"));
	crate::devtune::f32("lean_pose", 2.) > if small { 0.5 } else { 1.5 }
}

/// The form of a class, None while it is made or when the class stays whole.
pub fn form(class: &Arc<MobyClass>) -> Option<Arc<Form>> {
	if class.skin.len() < crate::devtune::f32("lean_min", 16384.) as usize || !READY.load(Ordering::Acquire) || !wanted() {
		return None;
	}
	let n = class.skin.len();
	if !class.metal.is_empty() || class.mesh.positions.len() != n || class.normals.len() != n {
		return None;
	}
	let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
	let known = known.get_or_insert_default();
	let key = Arc::as_ptr(class) as usize;
	if let Some(k) = known.get(&key).filter(|k| k.class.as_ptr() == Arc::as_ptr(class) && k.class.strong_count() > 0) {
		return k.form.clone();
	}
	known.retain(|_, k| k.class.strong_count() > 0);
	known.insert(key, Known { class: Arc::downgrade(class), ..Known::default() });
	let class = class.clone();
	let made = std::thread::Builder::new().name("lean-form".into()).spawn(move || {
		let t = std::time::Instant::now();
		let (at, faces) = shell(&class, f32::INFINITY);
		let f = Form { corners: Part::corners(&class, at), faces, extra: Part::default() };
		eprintln!("lean_pose: {} vertices, {} faces: {} corners, {} faces for the rays, {} ms", class.skin.len(), class.mesh.faces.len(), f.corners.at.len(), f.faces.len(), t.elapsed().as_millis());
		if let Some(k) = KNOWN.lock().unwrap_or_else(|e| e.into_inner()).as_mut().and_then(|m| m.get_mut(&key)) {
			k.form = Some(Arc::new(f));
		}
	});
	drop(made);
	None
}

/// A reader on the processor needs the vertices of these faces (one `group` once per class).
pub fn need(class: &Arc<MobyClass>, group: u32, faces: &[[u32; 3]]) {
	if class.skin.len() < 4096 || !wanted() { return; }
	let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
	let Some(k) = known.as_mut().and_then(|m| m.get_mut(&(Arc::as_ptr(class) as usize))) else { return };
	let Some(f) = &k.form else { return };
	if !k.asked.insert(group) { return; }
	let mut extra: Vec<usize> = f.extra.at.iter().copied().chain(faces.iter().flatten().map(|&i| i as usize).filter(|&i| i < class.skin.len())).collect();
	extra.sort_unstable();
	extra.dedup();
	eprintln!("lean_pose: {} vertices kept for the glow, {} of the class", extra.len(), class.skin.len());
	k.form = Some(Arc::new(Form { corners: f.corners.clone(), faces: f.faces.clone(), extra: Part::new(class, extra) }));
}

/// One corner per cell and leading joint: the vertex nearest to the middle of its cell's vertices.
/// `most`: the largest cell, in the units of the class.
pub(super) fn shell(c: &MobyClass, most: f32) -> (Vec<usize>, Vec<(u32, [u32; 3])>) {
	let p = &c.mesh.positions;
	let (mut lo, mut hi) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
	for v in p {
		for k in 0..3 {
			lo[k] = lo[k].min(v[k]);
			hi[k] = hi[k].max(v[k]);
		}
	}
	let size = (0..3).map(|k| (hi[k] - lo[k]).powi(2)).sum::<f32>().sqrt();
	let cell = (size * crate::devtune::f32("lean_cell", 0.006)).min(most).max(1e-6);
	let mut cells: HashMap<([i32; 3], u8), u32> = HashMap::new();
	let mut sums: Vec<([f32; 3], f32)> = Vec::new();
	let of: Vec<u32> = p.iter().enumerate().map(|(i, v)| {
		// A rigid class has no skin: one joint for all.
		let joint = c.skin.get(i).map_or(0, |s| s.joints[(1..3).fold(0, |a, b| if s.weights[b] > s.weights[a] { b } else { a })]);
		let key = (std::array::from_fn(|k| ((v[k] - lo[k]) / cell) as i32), joint);
		let i = *cells.entry(key).or_insert_with(|| {
			sums.push(([0.; 3], 0.));
			sums.len() as u32 - 1
		});
		let s = &mut sums[i as usize];
		for k in 0..3 { s.0[k] += v[k]; }
		s.1 += 1.;
		i
	}).collect();
	let mut best = vec![(f32::INFINITY, 0usize); sums.len()];
	for (i, (v, &q)) in p.iter().zip(&of).enumerate() {
		let (m, n) = sums[q as usize];
		let d = (0..3).map(|k| (v[k] - m[k] / n).powi(2)).sum::<f32>();
		if d < best[q as usize].0 { best[q as usize] = (d, i); }
	}
	let mut seen = HashSet::new();
	let faces = c.mesh.faces.iter().filter_map(|&(_, f)| {
		if f.iter().any(|&i| i as usize >= of.len()) { return None; }
		let t = f.map(|i| of[i as usize]);
		if t[0] == t[1] || t[1] == t[2] || t[0] == t[2] { return None; }
		let mut s = t;
		s.sort_unstable();
		seen.insert(s).then_some((0, t))
	}).collect();
	(best.into_iter().map(|b| b.1).collect(), faces)
}

#[cfg(test)]
mod tests {
	use super::super::tests::{class, mats};
	use super::*;

	#[test]
	fn shell_order_and_reach_match_full_skinning() {
		let c = class(8193);
		let mats = mats(-0.3125);
		let unit = c.scale / 1024.;
		for at in [vec![], vec![8192, 1, 0], (0..8193).rev().collect()] {
			let form = Form { corners: Part::new(&c, at), faces: vec![], extra: Part::default() };
			let want = form.bend_shell(&mats, unit, true, false);
			for serial in [true, false] {
				let got = form.bend_shell(&mats, unit, serial, true);
				assert_eq!(got.reach.to_bits(), want.reach.to_bits());
				assert_eq!(got.pts.len(), want.pts.len());
				for (a, b) in got.pts.iter().zip(&want.pts) {
					assert_eq!(a.map(f32::to_bits), b.map(f32::to_bits));
				}
			}
		}
	}
}
