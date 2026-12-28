//! [PC] Longer fur on a suit (RAC_TUNE fur_len, default 0.6; 0 = off = the suit's own strands alone). The blades grow once per suit on a thread
//! of their own (coat/grow.rs); where they grow the game's pack says (`Looks::fur`). They are added behind the suit's own points and
//! triangles and never reach the rays. skin.wgsl knows their points by the third weight plus 2 and lengthens, drops and trails them.
use super::{Crowd, EXTRA_V, Live, MobyClass, TintRun, backend};
use std::sync::{Arc, OnceLock, Weak};
use std::time::Instant;
mod grow;
pub(super) use grow::Coat;

/// Points added to the pool for it, so that no other body loses its place.
pub(super) const ROOM: usize = 262_144;
/// Largest way and fall a point can carry (metres in the rest pose).
const REACH: f32 = 0.1;

pub(super) fn length() -> f32 { crate::devtune::f32("fur_len", 0.6).clamp(0., 1.5) }
/// Room is taken when the map loads. The test server may ask for it in a later order.
pub(super) fn room() -> usize {
	EXTRA_V + if crate::looks::get().fur.is_some() && (length() > 0. || crate::serve::on()) { ROOM } else { 0 }
}

#[derive(Default)]
pub(super) struct Coats(Option<(Weak<MobyClass>, Arc<OnceLock<Coat>>)>);
impl Coats {
	/// The finished coat of this suit. The first call starts it; until it is there the suit wears its own strands.
	pub(super) fn of(&mut self, a: &Live<'_>) -> Option<Arc<OnceLock<Coat>>> {
		if a.costume_crc == 0 || length() <= 0. { return None }
		let (parts, zone) = crate::looks::get().fur?;
		if self.0.as_ref().is_none_or(|(k, _)| k.as_ptr() != Arc::as_ptr(a.class)) {
			let cell = Arc::new(OnceLock::new());
			self.0 = Some((Arc::downgrade(a.class), cell.clone()));
			let class = a.class.clone();
			std::thread::spawn(move || {
				let (at, mesh) = (Instant::now(), &class.mesh);
				let kind = |f: &[u32; 3]| mesh.uvs.get(f[0] as usize).and_then(|&uv| backend::costume_uv(uv)).map_or(0, |v| v.0);
				let (mut strands, mut cloth, mut free) = (Vec::new(), Vec::new(), Vec::new());
				for (_, f) in &mesh.faces {
					let k = kind(f);
					if k == parts.hair { strands.push(*f) }
					else if parts.free.contains(&k) { free.extend(f.map(|i| mesh.positions[i as usize])) }
					else if !parts.skin.contains(&k) { cloth.push(*f) }
				}
				let coat = grow::grow(&grow::Body { points: &mesh.positions, normals: &mesh.normals, strands: &strands, cloth: &cloth, free: &free }, zone);
				eprintln!("fur: {} strands, {} blades in {:.0} ms", strands.len(), coat.blades.len(), at.elapsed().as_secs_f32() * 1e3);
				let _ = cell.set(coat);
			});
		}
		self.0.as_ref().map(|c| c.1.clone()).filter(|c| c.get().is_some())
	}
	pub(super) fn hair(suit: bool) -> Option<u32> { crate::looks::get().fur.filter(|_| suit && length() > 0.).map(|f| f.0.hair) }
}

fn pack(v: &mut [f32; 16], normal: [f32; 3], way: [f32; 3], fall: f32) {
	let part = |x: f32, r: f32| ((x / r).clamp(-1., 1.) * 2047. + 2048.).round() as u32;
	let sum = normal.iter().map(|x| x.abs()).sum::<f32>().max(1e-9);
	let [x, y, z] = normal.map(|x| x / sum);
	let turn = |a: f32, b: f32| if z < 0. { (1. - b.abs()) * if a < 0. { -1. } else { 1. } } else { a };
	v[4] = (part(turn(x, y), 1.) | part(turn(y, x), 1.) << 12) as f32;
	v[5] = (part(way[0], REACH) | part(way[1], REACH) << 12) as f32;
	v[6] = (part(way[2], REACH) | part(fall, REACH) << 12) as f32;
	v[12] += 2.;
}

/// How the fur trails behind the way of each joint. Kept here and not in the shader, so that it is the same at every frame rate.
#[derive(Clone)]
pub(super) struct Worn {
	at: Option<Instant>,
	/// Joint, middle of its hair in the rest pose, that place in the last picture, its speed, the lean and the speed of the lean.
	joints: Vec<(usize, [f32; 3], [f32; 3], [f32; 3], [f32; 3], [f32; 3])>,
}
impl Worn {
	fn new(vertices: &[[f32; 16]]) -> Self {
		let mut sum = std::collections::BTreeMap::<usize, [f32; 4]>::new();
		for v in vertices {
			for k in 0..3 {
				let w = v[10 + k] - if k == 2 { 2. } else { 0. };
				if w <= 0.001 { continue }
				let s = sum.entry(v[13 + k] as usize).or_default();
				for i in 0..3 { s[i] += w * v[i] }
				s[3] += w;
			}
		}
		Self { at: None, joints: sum.into_iter().map(|(j, s)| (j, [0, 1, 2].map(|i| s[i] / s[3]), [0.; 3], [0.; 3], [0.; 3], [0.; 3])).collect() }
	}
	/// Writes the length (word 15) and the lean (words 16 to 18) of the suit's rows.
	pub(super) fn trail(&mut self, rows: &mut [[f32; 20]], fresh: bool) {
		let now = Instant::now();
		let dt = self.at.replace(now).map_or(0., |t| (now - t).as_secs_f32());
		let long = length();
		for row in rows.iter_mut() { row[15] = long; }
		for (j, p, last, speed, lean, pull) in &mut self.joints {
			let Some(row) = rows.get_mut(*j) else { continue };
			let at = [0, 1, 2].map(|r| (0..3).map(|k| row[4 * r + k] * p[k]).sum::<f32>() + row[4 * r + 3]);
			let step = [0, 1, 2].map(|k| at[k] - last[k]);
			let far = step.iter().map(|x| x * x).sum::<f32>().sqrt();
			*last = at;
			if fresh || dt <= 0. || dt > 0.25 || far > 60. * dt.max(1. / 60.) {
				(*speed, *lean, *pull) = ([0.; 3], [0.; 3], [0.; 3]);
			} else {
				let keep = (-dt / 0.05).exp();
				for k in 0..3 { speed[k] = speed[k] * keep + step[k] / dt * (1. - keep) }
				let fast = speed.iter().map(|x| x * x).sum::<f32>().sqrt();
				let share = (1. - (-fast / 4.).exp()) / fast.max(1e-6);
				let n = (dt * 120.).ceil().max(1.);
				let h = dt / n;
				for _ in 0..n as usize {
					for k in 0..3 {
						pull[k] += (256. * (-speed[k] * share - lean[k]) - 14. * pull[k]) * h;
						lean[k] += pull[k] * h;
					}
				}
			}
			row[16..19].copy_from_slice(lean);
		}
	}
}

// A blade depends only on the uncombed source triangle. Keep this
// arithmetic identical for sequential and parallel insertion.
fn blade(b: &grow::Blade, [p, q, tip]: [[f32; 16]; 3]) -> [[f32; 16]; 5] {
	std::array::from_fn(|k| {
		let point = &b.points[k];
		let mut v = match k { 4 => tip, 1 | 3 => q, _ => p };
		let share = match k { 4 => 0., 2 | 3 => b.share + (1. - b.share) * grow::MIDDLE, _ => b.share };
		for i in [8, 9] { v[i] += (tip[i] - v[i]) * share }
		v[..3].copy_from_slice(&point.at);
		pack(&mut v, [tip[4], tip[5], tip[6]], point.way, point.fall);
		v
	})
}

/// The suit's streams while they are built.
pub(super) struct Streams<'a> {
	pub direct: bool,
	pub vertices: &'a mut Vec<[f32; 16]>,
	pub indices: &'a mut Vec<u32>,
	pub hair: &'a mut Vec<u32>,
	pub patches: &'a mut Vec<TintRun>,
}
impl Crowd {
	/// Puts the coat behind the suit. `strands` = the triangles of its own hair, in the order of the mesh.
	pub(super) fn wear(&self, coat: Option<&Arc<OnceLock<Coat>>>, strands: &[u32], tinted: bool, s: Streams<'_>) -> Option<Worn> {
		let coat = coat?.get()?;
		let count = coat.blades.len() * 5;
		if self.room == EXTRA_V || count == 0 || count > ROOM || s.vertices.len() + count > EXTRA_V || coat.blades.iter().any(|b| b.strand as usize >= strands.len()) {
			return None;
		}
		let corners = |b: u32| { let t = strands[b as usize] as usize * 3; [0, 1, 2].map(|k| s.indices[t + k] as usize) };
		let first = s.vertices.len();
		// Source faces all precede first. Append the new blade vertices
		// directly into the reserved tail while their tips are uncombed.
		let mut added = Vec::with_capacity(if s.direct { 0 } else { count });
		if s.direct && count >= 16384 && crate::viewer::bgpool::local_frame_threads() >= 2 && super::arrive::enabled() {
			use rayon::prelude::*;
			let _span = crate::viewer::profile::span("cast_blades");
			s.vertices.resize(first + count, [0.; 16]);
			let (src, dst) = s.vertices.split_at_mut(first);
			let src = &*src;
			dst.par_chunks_exact_mut(5).zip(coat.blades.par_iter()).with_min_len(1024)
				.for_each(|(out, b)| out.copy_from_slice(&blade(b, corners(b.strand).map(|i| src[i]))));
		} else {
			for b in &coat.blades {
				let group = blade(b, corners(b.strand).map(|i| s.vertices[i]));
				if s.direct { s.vertices.extend_from_slice(&group); } else { added.extend_from_slice(&group); }
			}
		}
		for &(strand, way) in &coat.combed {
			let i = corners(strand)[2];
			let v = &mut s.vertices[i];
			if v[12] < 1.5 { let n = [v[4], v[5], v[6]]; pack(v, n, way, 0.); }
		}
		let worn = Worn::new(if s.direct { &s.vertices[first..] } else { &added });
		s.vertices.extend(added);
		if tinted { s.patches.push(TintRun { offset: first as u32, len: count as u32 }) }
		for b in 0..coat.blades.len() {
			for f in grow::FACES {
				s.hair.push(s.indices.len() as u32 / 3);
				s.indices.extend(f.map(|k| (first + b * 5) as u32 + k));
			}
		}
		Some(worn)
	}
}
