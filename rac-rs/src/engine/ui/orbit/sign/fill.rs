//! Closed outlines (lines and cubics) -> coverage 0..=1 of every pixel, exact at every size (signed areas, summed row by row).
use super::Shape;

pub struct Fill {
	w: usize,
	h: usize,
	acc: Vec<f32>,
}
impl Fill {
	pub fn new(w: usize, h: usize) -> Self {
		Self { w, h, acc: vec![0.; w * h + 2] }
	}
	fn line(&mut self, a: [f32; 2], b: [f32; 2]) {
		if a[1] == b[1] {
			return;
		}
		let (dir, a, b) = if a[1] < b[1] { (1., a, b) } else { (-1., b, a) };
		let dxdy = (b[0] - a[0]) / (b[1] - a[1]);
		let right = self.w as f32 - 1.;
		let mut x = a[0] - a[1].min(0.) * dxdy;
		for y in (a[1].max(0.) as usize)..self.h.min(b[1].ceil().max(0.) as usize) {
			let dy = (y as f32 + 1.).min(b[1]) - (y as f32).max(a[1]);
			let next = x + dxdy * dy;
			let (x0, x1) = (x.min(next).clamp(0., right), x.max(next).clamp(0., right));
			self.step(y * self.w, x0, x1, dy * dir);
			x = next;
		}
	}
	/// One row's share `d` of an edge that runs from `x0` to `x1`.
	fn step(&mut self, row: usize, x0: f32, x1: f32, d: f32) {
		let (first, last) = (x0.floor(), x1.ceil());
		let (i, n) = (row + first as usize, (last - first) as usize);
		let acc = &mut self.acc;
		if n <= 1 {
			let mid = 0.5 * (x0 + x1) - first;
			acc[i] += d - d * mid;
			acc[i + 1] += d * mid;
			return;
		}
		let s = 1. / (x1 - x0);
		let f = 1. - (x0 - first);
		let e = x1 - last + 1.;
		let (a0, am) = (0.5 * s * f * f, 0.5 * s * e * e);
		acc[i] += d * a0;
		if n == 2 {
			acc[i + 1] += d * (1. - a0 - am);
		} else {
			let a1 = s * (f + 0.5);
			acc[i + 1] += d * (a1 - a0);
			for v in &mut acc[i + 2..i + n - 1] {
				*v += d * s;
			}
			let a2 = a1 + (n as f32 - 3.) * s;
			acc[i + n - 1] += d * (1. - a2 - am);
		}
		acc[i + n] += d * am;
	}
	pub fn shape(&mut self, s: Shape, place: impl Fn([f32; 2]) -> [f32; 2]) {
		for (start, segs) in s {
			let first = place(**start);
			let mut at = first;
			for q in *segs {
				let p = |i: usize| place([q[i], q[i + 1]]);
				if q.len() == 2 {
					self.line(at, p(0));
					at = p(0);
					continue;
				}
				let (a, b, c, d) = (at, p(0), p(2), p(4));
				let len: f32 = [(a, b), (b, c), (c, d)].iter().map(|(u, v)| (u[0] - v[0]).hypot(u[1] - v[1])).sum();
				let n = (len / 4.).ceil().clamp(4., 64.) as usize;
				for k in 1..=n {
					let t = k as f32 / n as f32;
					let u = 1. - t;
					let w = [u * u * u, 3. * u * u * t, 3. * u * t * t, t * t * t];
					let e = [0, 1].map(|j| w[0] * a[j] + w[1] * b[j] + w[2] * c[j] + w[3] * d[j]);
					self.line(at, e);
					at = e;
				}
			}
			self.line(at, first);
		}
	}
	pub fn done(mut self) -> Vec<f32> {
		for y in 0..self.h {
			let mut sum = 0.;
			for v in &mut self.acc[y * self.w..(y + 1) * self.w] {
				sum += *v;
				*v = sum.abs().min(1.);
			}
		}
		self.acc.truncate(self.w * self.h);
		self.acc
	}
}
