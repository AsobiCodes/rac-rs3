//! [PC] Where the lava lies open to the air. The level's own
//! ground and pieces (`Solid`, kept with the scene) are drawn from above into a grid round the eye: per cell the free height over the lava
//! and the way to the next place with less than `LOW` of it. The shader reads the grid (lavafx.wgsl `air_over`, binding 8): a stone sinks before
//! such a place, embers and steam stay under what hangs over them. World data only: nothing in front of the camera can hide a stone.
//! RAC_TUNE lava_cover=1; 0 = as before.
use super::super::presenter::GatedQueue;
use std::sync::Arc;

type V3 = [f32; 3];
/// The grid: cells a side, their size (m), how far the eye may leave its middle before a new one is made.
const SIDE: usize = 384;
const CELL: f32 = 0.5;
const MOVE: f32 = 16.0;
/// The game may cut a lava plane to the camera's view: its box is another one in nearly every frame. A box that touches a kept one of the same
/// top (`GAP` m, as `place_boxes`) is joined with it, rounded outwards to `ROUND` m; most boxes kept; a new grid for new boxes at most this often.
const GAP: f32 = 2.0;
const ROUND: f32 = 16.0;
const MOST: usize = 16;
const PAUSE: std::time::Duration = std::time::Duration::from_millis(500);
/// A surface counts as over the lava from here (what lies on or under it is its bed or its own sheet) up to `HIGH` m.
const SKIN: f32 = 0.02;
const HIGH: f32 = 8.0;
/// Free height a stone needs, and the way that is told in the second channel (m).
const LOW: f32 = 1.5;
const WAY: f32 = 4.0;

/// The triangles of the level's ground and pieces, packed.
#[derive(Clone, Default)]
pub(crate) struct Solid(Arc<Vec<[V3; 3]>>);

impl Solid {
	/// A face with a missing corner is left out; empty for a game that names no liquid sheets.
	pub(crate) fn of<'a>(meshes: impl Iterator<Item = &'a crate::mesh::Mesh>) -> Solid {
		if !(crate::looks::get().quad_surface.is_some() && wanted()) {
			return Solid::default();
		}
		let mut out = Vec::new();
		for m in meshes {
			out.extend(m.faces.iter().filter_map(|(_, f)| {
				let t = f.map(|i| m.positions.get(i as usize).copied());
				Some([t[0]?, t[1]?, t[2]?])
			}));
		}
		Solid(Arc::new(out))
	}
}

impl Solid {
	/// Tells one scene's triangles from another's.
	pub(crate) fn id(&self) -> usize {
		Arc::as_ptr(&self.0) as usize
	}
	pub(crate) fn list(&self) -> Arc<Vec<[V3; 3]>> {
		self.0.clone()
	}
}

fn wanted() -> bool {
	crate::devtune::f32("lava_cover", 1.0) > 0.5
}

/// The grid of a frame: its low corner and the two channels (free height / `HIGH`, way / `WAY`; 255 = open).
struct Grid {
	lo: [f32; 2],
	texels: Vec<[u8; 2]>,
}

/// What the grid was made from.
#[derive(Default)]
pub(crate) struct Cover {
	/// The scene (its triangles' place, its level) and the eye.
	made: Option<((usize, usize), [f32; 2])>,
	/// The one seen new last at the end.
	boxes: Vec<[f32; 6]>,
	/// `boxes` changed since the grid was made, and when that was.
	due: bool,
	last: Option<std::time::Instant>,
	texture: Option<wgpu::Texture>,
	view: Option<wgpu::TextureView>,
	lo: [f32; 2],
}

/// `b` lies in one of `known` with the same top.
fn holds(known: &[[f32; 6]], b: &[f32; 6]) -> bool {
	known.iter().any(|k| (k[5] - b[5]).abs() < 0.05 && k[0] - 0.1 <= b[0] && k[1] - 0.1 <= b[1] && k[3] + 0.1 >= b[3] && k[4] + 0.1 >= b[4])
}

/// Same top, and no more than `GAP` between them.
fn touch(a: &[f32; 6], b: &[f32; 6]) -> bool {
	(a[5] - b[5]).abs() < 0.05 && (0..2).all(|k| a[k] - b[k + 3] <= GAP && b[k] - a[k + 3] <= GAP)
}

/// Both in one, its sides on whole `ROUND` m.
fn joined(a: &[f32; 6], b: &[f32; 6]) -> [f32; 6] {
	let mut o: [f32; 6] = std::array::from_fn(|k| if k < 3 { a[k].min(b[k]) } else { a[k].max(b[k]) });
	for k in 0..2 {
		o[k] = (o[k] / ROUND).floor() * ROUND;
		o[k + 3] = (o[k + 3] / ROUND).ceil() * ROUND;
	}
	o
}

impl Cover {
	/// Takes a frame's boxes in. True: there is something new.
	fn take(&mut self, boxes: &[[f32; 6]]) -> bool {
		let mut fresh = false;
		for b in boxes.iter().filter(|b| b.iter().all(|x| x.is_finite())) {
			if holds(&self.boxes, b) {
				continue;
			}
			let mut b = *b;
			self.boxes.retain(|k| !holds(&[b], k));
			while let Some(i) = self.boxes.iter().position(|k| touch(k, &b)) {
				b = joined(&self.boxes.remove(i), &b);
			}
			self.boxes.push(b);
			fresh = true;
		}
		// Too many: the oldest that this frame does not show goes; it comes back when it is seen again.
		while self.boxes.len() > MOST {
			let Some(i) = self.boxes.iter().position(|k| !boxes.iter().any(|b| holds(&[*k], b))) else { break };
			self.boxes.remove(i);
		}
		fresh
	}
	/// This frame's grid and the uniform's row (low corner, cells a metre, 1 = there is a grid).
	pub(crate) fn frame(&mut self, device: &wgpu::Device, queue: &GatedQueue, level: usize, solid: Option<&Solid>, boxes: &[[f32; 6]], eye: V3) -> (wgpu::TextureView, [f32; 4]) {
		let row = self.update(device, queue, level, solid, boxes, eye);
		(self.view.clone().expect("made by update"), row)
	}
	fn update(&mut self, device: &wgpu::Device, queue: &GatedQueue, level: usize, solid: Option<&Solid>, boxes: &[[f32; 6]], eye: V3) -> [f32; 4] {
		if self.texture.is_none() {
			let size = wgpu::Extent3d { width: SIDE as u32, height: SIDE as u32, depth_or_array_layers: 1 };
			self.texture = Some(device.create_texture(&wgpu::TextureDescriptor { label: Some("lava cover"), size, mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2, format: wgpu::TextureFormat::Rg8Unorm, usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST, view_formats: &[] }));
			self.view = self.texture.as_ref().map(|t| t.create_view(&Default::default()));
		}
		let Some(solid) = solid.filter(|s| !s.0.is_empty() && !boxes.is_empty() && wanted()) else { return [0.0; 4] };
		let id = (Arc::as_ptr(&solid.0) as usize, level);
		if self.made.is_some_and(|m| m.0 != id) {
			(self.made, self.boxes, self.last) = (None, Vec::new(), None);
		}
		self.due |= self.take(boxes);
		let near = self.made.is_some_and(|m| (m.1[0] - eye[0]).abs() < MOVE && (m.1[1] - eye[1]).abs() < MOVE);
		if !near || (self.due && self.last.is_none_or(|t| t.elapsed() >= PAUSE)) {
			let began = std::time::Instant::now();
			(self.due, self.last) = (false, Some(began));
			let g = grid(&solid.0, &self.boxes, [eye[0], eye[1]]);
			let t = self.texture.as_ref().expect("made above");
			queue.write_texture(t.as_image_copy(), bytemuck::cast_slice(&g.texels), wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(SIDE as u32 * 2), rows_per_image: None }, t.size());
			(self.made, self.lo) = (Some((id, [eye[0], eye[1]])), g.lo);
			if std::env::var_os("RAC_LAVAFX_LOG").is_some() {
				let n = g.texels.iter().filter(|t| (t[0] as f32) < LOW / HIGH * 255.0).count();
				eprintln!("lava cover: {} boxes, {} triangles, {n} cells with something under {LOW} m, {:.1} ms", self.boxes.len(), solid.0.len(), began.elapsed().as_secs_f32() * 1000.0);
			}
		}
		[self.lo[0], self.lo[1], 1.0 / CELL, 1.0]
	}
}

/// The part of `p` with `s * (z - h) >= 0`.
fn cut(p: &[V3], h: f32, s: f32) -> Vec<V3> {
	let mut out = Vec::with_capacity(p.len() + 1);
	for (i, &a) in p.iter().enumerate() {
		let b = p[(i + 1) % p.len()];
		let (da, db) = (s * (a[2] - h), s * (b[2] - h));
		if da >= 0.0 {
			out.push(a);
		}
		if (da >= 0.0) != (db >= 0.0) {
			let t = da / (da - db);
			out.push(std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t));
		}
	}
	out
}

/// Every cell the flat outline `p` touches: per row of cells the span of its part in that row.
fn cells(p: &[V3], lo: [f32; 2], mut hit: impl FnMut(usize)) {
	let y = p.iter().fold([f32::MAX, f32::MIN], |m, v| [m[0].min(v[1]), m[1].max(v[1])]);
	let row = |y: f32| ((y - lo[1]) / CELL).floor().clamp(0.0, SIDE as f32 - 1.0) as usize;
	if y[1] < lo[1] || y[0] >= lo[1] + SIDE as f32 * CELL {
		return;
	}
	for r in row(y[0])..=row(y[1]) {
		let (a, b) = (lo[1] + r as f32 * CELL, lo[1] + (r + 1) as f32 * CELL);
		let mut x = [f32::MAX, f32::MIN];
		let mut add = |v: f32| x = [x[0].min(v), x[1].max(v)];
		for (i, u) in p.iter().enumerate() {
			let w = p[(i + 1) % p.len()];
			if (a..=b).contains(&u[1]) {
				add(u[0]);
			}
			for h in [a, b] {
				if (u[1] < h) != (w[1] < h) {
					add(u[0] + (w[0] - u[0]) * (h - u[1]) / (w[1] - u[1]));
				}
			}
		}
		let c = x.map(|x| (x - lo[0]) / CELL);
		if c[1] < 0.0 || c[0] >= SIDE as f32 || c[0] > c[1] {
			continue;
		}
		for k in c[0].max(0.0) as usize..=(c[1] as usize).min(SIDE - 1) {
			hit(r * SIDE + k);
		}
	}
}

/// The grid round `eye` over the lava `boxes`. A cell in several boxes (lava over lava) keeps the freest of them.
fn grid(solid: &[[V3; 3]], boxes: &[[f32; 6]], eye: [f32; 2]) -> Grid {
	let half = 0.5 * SIDE as f32 * CELL;
	let lo = eye.map(|e| ((e - half) / CELL).floor() * CELL);
	let mut free: Vec<Option<f32>> = vec![None; SIDE * SIDE];
	// Once for all boxes: what stands inside the grid and near the height of any of them.
	let z = boxes.iter().fold([f32::MAX, f32::MIN], |m, b| [m[0].min(b[5] + SKIN), m[1].max(b[5] + HIGH)]);
	let span = SIDE as f32 * CELL;
	let apart = |t: &[V3; 3], k: usize, a: f32, b: f32| t.iter().all(|v| v[k] < a) || t.iter().all(|v| v[k] > b);
	let solid: Vec<&[V3; 3]> = solid.iter().filter(|t| !(apart(t, 2, z[0], z[1]) || apart(t, 0, lo[0], lo[0] + span) || apart(t, 1, lo[1], lo[1] + span))).collect();
	for b in boxes {
		let to = |x: f32, k: usize| ((x - lo[k]) / CELL).clamp(0.0, SIDE as f32);
		let (x0, x1, y0, y1) = (to(b[0], 0).floor() as usize, to(b[3], 0).ceil() as usize, to(b[1], 1).floor() as usize, to(b[4], 1).ceil() as usize);
		if x0 >= x1 || y0 >= y1 {
			continue;
		}
		let (low, high) = (b[5] + SKIN, b[5] + HIGH);
		// Only what stands over the part of the box inside the grid.
		let end = |k: usize| lo[k] + SIDE as f32 * CELL;
		let b = [b[0].max(lo[0]), b[1].max(lo[1]), b[2], b[3].min(end(0)), b[4].min(end(1)), b[5]];
		let mut over = vec![HIGH; SIDE * SIDE];
		for &t in &solid {
			let r = |k: usize| (t[0][k].min(t[1][k]).min(t[2][k]), t[0][k].max(t[1][k]).max(t[2][k]));
			let (x, y, z) = (r(0), r(1), r(2));
			if z.1 < low || z.0 > high || x.1 < b[0] || x.0 > b[3] || y.1 < b[1] || y.0 > b[4] {
				continue;
			}
			let p = cut(&cut(t, low, 1.0), high, -1.0);
			if p.is_empty() {
				continue;
			}
			// The lowest point of the part stands for all its cells: a steep face is cut into bands, so that a slope does not lie low all over.
			let zs = p.iter().fold([f32::MAX, f32::MIN], |m, v| [m[0].min(v[2]), m[1].max(v[2])]);
			let bands = ((zs[1] - zs[0]) / 0.5).ceil().max(1.0) as usize;
			for n in 0..bands {
				let (a, c) = (zs[0] + n as f32 * 0.5, zs[0] + (n + 1) as f32 * 0.5);
				let q = if bands == 1 { p.clone() } else { cut(&cut(&p, a, 1.0), c, -1.0) };
				if !q.is_empty() {
					cells(&q, lo, |i| over[i] = over[i].min(a - b[5]));
				}
			}
		}
		for i in (y0..y1).flat_map(|y| (x0..x1).map(move |x| y * SIDE + x)) {
			free[i] = Some(free[i].map_or(over[i], |f| f.max(over[i])));
		}
	}
	let way = ways(&free);
	let byte = |x: f32, m: f32| (x / m * 255.0).clamp(0.0, 255.0) as u8;
	Grid { lo, texels: free.iter().zip(way).map(|(f, w)| [byte(f.unwrap_or(HIGH), HIGH), byte(w, WAY)]).collect() }
}

/// The way (m) from each cell to the next one with less than `LOW` over the lava, by two passes over the grid.
fn ways(free: &[Option<f32>]) -> Vec<f32> {
	let mut d: Vec<f32> = free.iter().map(|f| if f.is_some_and(|f| f < LOW) { 0.0 } else { WAY }).collect();
	let n = SIDE as i32;
	let mut step = |x: i32, y: i32, by: [(i32, i32); 4]| {
		let i = (y * n + x) as usize;
		for (a, b) in by {
			let (u, v) = (x + a, y + b);
			if (0..n).contains(&u) && (0..n).contains(&v) {
				d[i] = d[i].min(d[(v * n + u) as usize] + CELL * ((a * a + b * b) as f32).sqrt());
			}
		}
	};
	for y in 0..n {
		for x in 0..n {
			step(x, y, [(-1, 0), (0, -1), (-1, -1), (1, -1)]);
		}
	}
	for y in (0..n).rev() {
		for x in (0..n).rev() {
			step(x, y, [(1, 0), (0, 1), (1, 1), (-1, 1)]);
		}
	}
	d
}

#[cfg(test)]
mod tests {
	use super::*;
	fn quad(x0: f32, y0: f32, x1: f32, y1: f32, z: f32) -> [[V3; 3]; 2] {
		[[[x0, y0, z], [x1, y0, z], [x1, y1, z]], [[x0, y0, z], [x1, y1, z], [x0, y1, z]]]
	}
	fn at(g: &Grid, x: f32, y: f32) -> [f32; 2] {
		let i = |v: f32, k: usize| ((v - g.lo[k]) / CELL) as usize;
		let t = g.texels[i(y, 1) * SIDE + i(x, 0)];
		[t[0] as f32 / 255.0 * HIGH, t[1] as f32 / 255.0 * WAY]
	}

	/// A plane cut to the view of a player who walks and turns: a new box in each of 600 frames. Few are kept, and few grids are asked for.
	#[test]
	fn boxes_cut_to_the_view_become_few() {
		let mut c = Cover::default();
		let mut fresh = 0;
		for i in 0..600 {
			let f = i as f32;
			let (x, y, turn) = (f * 0.16, 20.0 * (f * 0.01).sin(), f * 0.03);
			let p = [turn - 0.6, turn + 0.6].map(|a| [x + 70.0 * a.cos(), y + 70.0 * a.sin()]);
			let lo: [f32; 2] = std::array::from_fn(|k| [x, y][k].min(p[0][k]).min(p[1][k]));
			let hi: [f32; 2] = std::array::from_fn(|k| [x, y][k].max(p[0][k]).max(p[1][k]));
			let b = [lo[0], lo[1], 5.0, hi[0], hi[1], 5.0];
			fresh += c.take(&[b]) as u32;
			assert!(c.boxes.len() < 8 && holds(&c.boxes, &b));
		}
		assert!(fresh < 60, "{fresh}");
		// Lava at many heights: never more than `MOST`, the shown one always among them.
		for i in 0..100 {
			let b = [0.0, 0.0, 6.0 + i as f32, 9.0, 9.0, 6.0 + i as f32];
			c.take(&[b]);
			assert!(c.boxes.len() <= MOST && holds(&c.boxes, &b));
		}
	}

	/// A floor 6 cm over the lava closes it, a bed under it does not, a bridge 3 m up leaves the stones and holds the embers.
	#[test]
	fn a_floor_over_the_lava_closes_it() {
		let mut s = quad(0.0, 0.0, 10.0, 10.0, 5.06).to_vec();
		s.extend(quad(-30.0, -30.0, 30.0, 30.0, 4.9));
		s.extend(quad(-20.0, -20.0, -15.0, -15.0, 8.0));
		let g = grid(&s, &[[-30.0, -30.0, 5.0, 30.0, 30.0, 5.0]], [0.0, 0.0]);
		assert!(at(&g, 5.0, 5.0)[0] < 0.1 && at(&g, 5.0, 5.0)[1] < 0.01);
		assert!(at(&g, -10.0, 5.0)[0] > 7.9 && at(&g, -10.0, 5.0)[1] > 3.9);
		let edge = at(&g, -2.25, 5.0);
		assert!(edge[0] > 7.9 && (1.4..2.6).contains(&edge[1]), "{edge:?}");
		let bridge = at(&g, -17.0, -17.0);
		assert!((2.8..3.1).contains(&bridge[0]) && bridge[1] > 3.9, "{bridge:?}");
	}

	/// A pillar's upright face marks the cells it stands in; one that ends under the lava marks none.
	#[test]
	fn an_upright_face_counts_where_it_stands() {
		let wall = |z0: f32, z1: f32| [[[2.0, 0.0, z0], [2.0, 6.0, z0], [2.0, 6.0, z1]], [[2.0, 0.0, z0], [2.0, 6.0, z1], [2.0, 0.0, z1]]];
		let b = [[-30.0, -30.0, 5.0, 30.0, 30.0, 5.0]];
		assert!(at(&grid(&wall(0.0, 20.0), &b, [0.0, 0.0]), 2.1, 3.0)[1] < 0.6);
		assert!(at(&grid(&wall(0.0, 4.9), &b, [0.0, 0.0]), 2.1, 3.0)[1] > 3.9);
	}
}
