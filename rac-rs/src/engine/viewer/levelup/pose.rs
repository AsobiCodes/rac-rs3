//! Where every moving thing is at one time of the clip. No drawing in here.
use super::clip::{Clip, Crank, Rod, Row};
use std::f32::consts::{PI, TAU};

pub const ONE: Row = [[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.]];
/// Not there: every point falls together, nothing is drawn.
pub const NONE: Row = [[0.; 4]; 3];

pub fn mul(a: &Row, b: &Row) -> Row {
	std::array::from_fn(|i| std::array::from_fn(|k| (0..3).map(|j| a[i][j] * b[j][k]).sum::<f32>() + if k == 3 { a[i][3] } else { 0. }))
}

pub fn point(m: &Row, p: [f32; 3]) -> [f32; 3] {
	std::array::from_fn(|i| m[i][0] * p[0] + m[i][1] * p[1] + m[i][2] * p[2] + m[i][3])
}

fn turn_x(a: f32) -> Row {
	let (s, c) = a.sin_cos();
	[[1., 0., 0., 0.], [0., c, -s, 0.], [0., s, c, 0.]]
}

fn lift(z: f32) -> Row {
	let mut m = ONE;
	m[2][3] = z;
	m
}

/// A round bar of length 1 along x with radius 1, laid from `p` to `q` with radius `r`.
fn between(p: [f32; 3], q: [f32; 3], r: f32) -> Row {
	let d: [f32; 3] = std::array::from_fn(|k| q[k] - p[k]);
	let l = dot(d, d).sqrt();
	if l < 1e-5 {
		return NONE;
	}
	let d = d.map(|x| x / l);
	let s = cross(d, if d[2].abs() < 0.9 { [0., 0., 1.] } else { [0., 1., 0.] });
	let n = dot(s, s).sqrt();
	let s = s.map(|x| x / n);
	let z = cross(d, s);
	std::array::from_fn(|i| [d[i] * l, s[i] * r, z[i] * r, p[i]])
}

pub fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
	a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
	[a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// How many bars one carrier can have: pin, arm, sleeve, thin rod, hanging cable.
pub const BARS: usize = 5;

/// The places of one moment, in the order the buffer has them: pieces, instances, `BARS` per rod, arms.
pub struct Pose {
	pub root: Row,
	pub places: Vec<Row>,
}

pub fn count(c: &Clip) -> usize {
	c.pieces.len() + c.instances.len() + c.rods.len() * BARS + c.arms.len()
}

pub fn at(c: &Clip, t: f32) -> Pose {
	let f = (t * c.fps).clamp(0., (c.frames - 1) as f32);
	let now = f as u16;
	let root = c.root.at(f);
	let mut places = Vec::with_capacity(count(c));
	for p in &c.pieces {
		if !(p.span[0]..p.span[1]).contains(&now) {
			places.push(NONE);
			continue;
		}
		let track = &c.tracks[p.track];
		let mut m = mul(&root, &track.at(f));
		if p.dives {
			let mut d = ONE;
			d[1][3] = track.dive.at(f);
			m = mul(&m, &d);
		}
		places.push(mul(&m, &p.rest));
	}
	let axis = mul(&root, &lift(c.axis_z));
	let (on, angle) = ((c.mech[0]..c.mech[1]).contains(&t), c.drive.at(f));
	for i in &c.instances {
		places.push(if on { mul(&mul(&axis, &i.place), &turn_x(angle * i.speed)) } else { NONE });
	}
	bars(c, f, now, angle, &root, &mut places);
	for a in &c.arms {
		places.push(if (a.span[0]..a.span[1]).contains(&now) { mul(&mul(&root, &c.tracks[a.track].at(f)), &a.rest) } else { NONE });
	}
	for (m, show) in places.iter_mut().zip(&c.show) {
		if !(show[0]..=show[1]).contains(&now) {
			*m = NONE;
		}
	}
	Pose { root, places }
}

/// The crank pin of the mechanism nearest to a place: every rod is driven by one.
fn crank(c: &Clip, r: &Rod, x: f32, a: f32, angle: f32) -> [f32; 3] {
	let far = |k: &Crank| (k.x - x).abs() * 8. + (((k.a - a + PI).rem_euclid(TAU)) - PI).abs();
	let Some(k) = c.cranks.iter().min_by(|a, b| far(a).total_cmp(&far(b))) else { return [x, r.rail * a.cos(), c.axis_z + r.rail * a.sin()] };
	let w = k.turn + angle * k.speed;
	[k.x + 0.017, r.rail * k.a.cos() + 0.010 * w.cos(), c.axis_z + r.rail * k.a.sin() + 0.010 * w.sin()]
}

fn bars(c: &Clip, f: f32, now: u16, angle: f32, root: &Row, places: &mut Vec<Row>) {
	let mut ends = vec![[0f32; 3]; c.rods.len()];
	for (i, r) in c.rods.iter().enumerate() {
		let track = &c.tracks[r.track];
		let pin = track.at(f);
		let h = [pin[0][3], pin[1][3], pin[2][3]];
		ends[i] = h;
		if track.open.at(f) <= 0.03 || now >= r.until {
			places.extend([NONE; BARS]);
			continue;
		}
		let turn = (h[2] - c.axis_z).atan2(h[1]);
		let g = r.parent.map_or_else(|| crank(c, r, h[0].clamp(r.lo, r.hi), turn, angle), |p| ends[p]);
		// A pin across the barrel: turned by 90 degrees about y.
		let w = 0.0058;
		let bar: Row = if r.turned { [[0., 0., w, 0.], [0., w, 0., 0.], [-r.long, 0., 0., 0.]] } else { [[r.long, 0., 0., 0.], [0., w, 0., 0.], [0., 0., w, 0.]] };
		places.push(mul(&mul(root, &pin), &bar));
		places.push(mul(root, &between(g, h, r.arm)));
		let mid = std::array::from_fn(|k| g[k] + (h[k] - g[k]) * 0.52);
		places.push(if r.sleeve > 0. { mul(root, &between(g, mid, r.sleeve)) } else { NONE });
		places.push(if r.thin > 0. { mul(root, &between(crank(c, r, (h[0] - 0.09).clamp(0., 0.9), turn + 0.5, angle), h, r.thin)) } else { NONE });
		// Every second small plate and every free claw drags a cable that swings.
		let (big, first) = (r.thin <= 0., r.thin <= 0. && r.parent.is_none());
		places.push(if first || r.thin > 0. && r.sleeve < 0.012 && i % 2 == 0 {
			let a = turn - 0.35;
			let from = [(h[0] + 0.05).clamp(0., 0.93), 0.072 * a.cos(), c.axis_z + 0.072 * a.sin()];
			let end = if r.turned { h } else { std::array::from_fn(|k| h[k] + pin[k][0] * 0.03) };
			let swing = 0.9 * (f / c.fps * 13. + i as f32 * 1.3).sin() + i as f32;
			mul(root, &mul(&between(from, end, if big { 0.0052 } else { 0.0034 }), &turn_x(swing)))
		} else {
			NONE
		});
	}
}

/// The part of the mechanism a bar is made of.
/// `parts`: how many there are, the two cables last.
pub fn bar_part(c: &Clip, parts: usize, bar: usize) -> usize {
	match bar % BARS {
		4 => parts - 2 + bar / BARS / 2 % 2,
		k => c.hardware[[0, 1, 2, 1][k]],
	}
}

/// World to picture: columns of the matrix the shader takes, and what leads back from a point of the picture.
pub struct View {
	pub m: [[f32; 4]; 4],
	pub eye: [f32; 3],
	/// Half width and height at distance 1, then the shift: a point of the picture (-1 to 1) plus it, times it.
	pub lens: [f32; 4],
}

const NEAR: f32 = 0.05;
const FAR: f32 = 12.;

/// The clip's own camera. Wider windows than 16:9 show more at the sides, narrower ones keep the width.
pub fn view(c: &Clip, t: f32, aspect: f32) -> View {
	let m = c.camera.at(t * c.fps);
	let (tx, ty) = if aspect > 16. / 9. { (c.tan * aspect * 9. / 16., c.tan * 9. / 16.) } else { (c.tan, c.tan / aspect) };
	let [small, aside] = c.fit.as_ref().map_or([1., 0.], |f| f.at(t * c.fps));
	let (wide, high) = (c.tan / tx, c.tan / ty);
	let (tx, ty) = (tx / small, ty / small);
	let eye = [m[0][3], m[1][3], m[2][3]];
	let axis = |k: usize| [m[0][k], m[1][k], m[2][k]];
	let (x, y, z) = (axis(0), axis(1), axis(2));
	let row = |a: [f32; 3], s: f32| [a[0] * s, a[1] * s, a[2] * s, -dot(a, eye) * s];
	// The shift is in widths of the film's picture: the weapon stands right of the middle.
	let (rx, ry, rz) = (row(x, 1. / tx), row(y, 1. / ty), row(z, 1.));
	let (sx, sy) = ((2. * c.shift[0] * small - aside) * wide, 2. * c.shift[1] * small * high);
	let k = FAR / (FAR - NEAR);
	let rows = [
		std::array::from_fn(|i| rx[i] + sx * rz[i]),
		std::array::from_fn(|i| ry[i] + sy * rz[i]),
		std::array::from_fn(|i| -k * rz[i] - if i == 3 { k * NEAR } else { 0. }),
		std::array::from_fn::<f32, 4, _>(|i| -rz[i]),
	];
	View { m: std::array::from_fn(|c| std::array::from_fn(|r| rows[r][c])), eye, lens: [tx, ty, sx, sy] }
}
