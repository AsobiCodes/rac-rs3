//! Draw, light and reflect one continuous curve through the live PAL links.
use super::{
	atlas, lamp,
	look_power::tune,
	parts::{self, At, Card},
	rows::{Cell, Class, Kind, Look, Part, When},
};
const RIBBON: Part = Part {
	kind: Kind::Lash,
	class: Class::Sprite,
	when: When::Live,
	cell: Cell {
		layer: 0,
		first: atlas::C_STREAK,
		frames: 1,
		grid: 4,
	},
	size: [0.54; 2],
	colour: [[1.; 4]; 2],
	life: 0.,
	additive: true,
	glow: 1.,
	tinted: false,
};
pub fn ribbon() -> &'static Look {
	static LOOK: Look = Look {
		name: "Live lash",
		parts: &[RIBBON],
	};
	&LOOK
}

// A folded or foreshortened link can cover the face even when both
// endpoints are well outside the shell. Project onto its centre plane.
pub(super) fn protect(eye: [f32; 3], centre: [f32; 3], radius: f32, at: &At<'_>, cards: &mut [Card]) {
	let floor = tune("wfx_lash_face", 0.5).clamp(0.5, 1.);
	let share = face_share(eye, centre, radius, at.pos, at.to.unwrap_or(at.pos), floor);
	for c in cards.iter_mut().filter(|c| c.g[2] >= 0.) {
		c.c0[3] *= share;
		c.c1[3] *= share;
	}
}

fn face_share(eye: V, centre: V, radius: f32, a: V, b: V, floor: f32) -> f32 {
	let axis: [f32; 3] = std::array::from_fn(|i| centre[i] - eye[i]);
	let depth2 = axis.iter().map(|x| x * x).sum::<f32>();
	if depth2 < radius * radius {
		return 1.;
	}
	let project = |p: [f32; 3]| {
		let z = (0..3).map(|i| (p[i] - eye[i]) * axis[i]).sum::<f32>().max(0.001);
		std::array::from_fn(|i| eye[i] + (p[i] - eye[i]) * depth2 / z)
	};
	let (mid, half) = lamp::span(project(a), project(b));
	let r = lamp::dist(mid, half, centre) / radius.max(0.1);
	let x = ((r - 0.63) / 0.32).clamp(0., 1.);
	floor + (1. - floor) * x * x * (3. - 2. * x)
}

// Only local additive haze in front of the wearer. Allow for the
// projected footprint of a puff whose centre is outside the silhouette.
// The shell, independent impact waves and thin strands have other kinds.
pub(super) fn coverage(eye: [f32; 3], centre: [f32; 3], r: f32, pos: [f32; 3], size: f32) -> f32 {
	let axis: [f32; 3] = std::array::from_fn(|i| centre[i] - eye[i]);
	let depth2 = axis.iter().map(|x| x * x).sum::<f32>();
	if depth2 <= r * r || (0..3).map(|i| (pos[i] - centre[i]).powi(2)).sum::<f32>() > (1.6 * r).powi(2) {
		return 0.;
	}
	let z = (0..3).map(|i| (pos[i] - eye[i]) * axis[i]).sum::<f32>();
	if z <= 0. {
		return 0.;
	}
	let scale = depth2 / z;
	let offset = (0..3).map(|i| ((pos[i] - eye[i]) * scale - axis[i]).powi(2)).sum::<f32>().sqrt();
	let edge = (offset - 0.25 * size * scale) / r.max(0.1);
	((0.89 - edge) / 0.28).clamp(0., 1.)
}

pub(super) fn clear_afterglow(cards: &mut [Card], eye: [f32; 3], centre: [f32; 3], r: f32, veil: f32, t: f32) {
	let cut = veil * (1. - tune("wfx_lash_haze", 0.16).min(1.));
	for c in cards {
		if !matches!(c.kind(), parts::K_SPRITE | parts::K_FLASH) || c.g[2] < 0. || c.g[3] % 2. != 1. {
			continue;
		}
		let Some(pos) = parts::pos_at(c, t) else { continue };
		let k = 1. - cut * coverage(eye, centre, r, pos, c.size_at(t));
		c.c0[3] *= k;
		c.c1[3] *= k;
	}
}

pub const TAG: u8 = 137;
type V = [f32; 3];
pub(super) type Path = [V; 10];

/// Nine stable, consecutive observations. Never bridge a missing actor.
pub(super) fn path(points: &[super::feed::WfxPoint]) -> Option<Path> {
	let mut links = points.iter().filter(|p| p.tag == TAG);
	let first = links.next()?;
	let mut path = [first.pos; 10];
	path[1] = first.to?;
	for i in 1..9 {
		let p = links.next()?;
		if p.id != first.id.wrapping_add(i as u32) || p.pos != path[i] {
			return None;
		}
		path[i + 1] = p.to?;
	}
	Some(path)
}

fn sub(a: V, b: V) -> V {
	std::array::from_fn(|i| a[i] - b[i])
}
fn dot(a: V, b: V) -> f32 {
	a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn length(v: V) -> f32 {
	dot(v, v).sqrt()
}
fn unit(v: V) -> V {
	let d = length(v).max(1e-7);
	v.map(|x| x / d)
}
fn side(t: V, v: V) -> V {
	unit([t[1] * v[2] - t[2] * v[1], t[2] * v[0] - t[0] * v[2], t[0] * v[1] - t[1] * v[0]])
}

// Shared Hermite tangent. Both BÃƒÆ’Ã‚Â©zier handles stay within one third of
// the shorter chord, with nonnegative projection along each neighbour.
// At a reversal they meet at the PAL knot. No loop, even at a zero span.
// The same parameter list is read by our own tool and emitted verbatim for WGSL.
macro_rules! lash_parameters {
    ($($name:ident = $value:literal;)+) => {
        $(pub(super) const $name: f32 = $value;)+
        pub(super) const SHADER_PARAMS: &str = concat!($("const ", stringify!($name), ": f32 = ", stringify!($value), ";\n",)+);
    };
}
#[allow(dead_code)]
mod settings {
	lash_parameters! {
		L_STEPS = 24.0;
		L_COIL = 1.8;
		L_SWING = 3.25;
		L_TURN = 0.21;
		L_SKIP = 2.85;
		L_BIAS = 0.39;

		L_PEAK = 0.44;

		L_GRIP = 0.18;


		L_WAKE = 0.60;

		L_FLOW = 0.115;

		L_BLADE = 0.64;





		L_HZ = 50.0;
		L_WIDTH = 0.126;
		L_BASE = 1.87;
		L_THIN = 1.65;
		L_TAPER = 0.54;
		L_REACH = 10.5;
		L_SWEEP = 196.0;
		L_BEND = 0.91;
		L_LONG = 0.92;
		L_SHORT = 0.69;
		L_HIGH = 0.81;
		L_LOW = 0.54;
		L_BOLT = 1.14;
		L_LAMPS = 5.0;
		L_LIT = 0.62;
		L_GRIP_POWER = 0.34;
		L_RADIUS = 2.45;
		L_POWER = 7.3;


		L_TIP_LUX = 0.62;
		L_MIN_ANGLE = 0.0054;
	}
}
use settings::*;

// Shared by the ribbon shader, lamps, surface receivers and reflections.
#[derive(Clone, Copy, PartialEq)]
struct Palette {
	body: V,
	thread: V,
	ice: V,
	halo: V,
	sheet: V,
	arc: V,
	flash: V,
	lamp: V,
	capsule: V,
	rim: V,
}
const EVOLVED: Palette = Palette {
	body: [0.006, 0.43, 1.32],
	thread: [1.53, 1.82, 2.1],
	ice: [1.20, 1.54, 1.94],
	halo: [0.003, 0.287, 0.87],
	sheet: [0.001, 0.048, 0.347],
	arc: [1.32, 1.73, 2.4],
	flash: [1.56, 2.0, 2.22],
	lamp: [0.012, 0.61, 1.28],
	capsule: [0.075, 0.88, 1.55],
	rim: [0.012, 0.66, 1.17],
};
/// Linear point dye for the early tiers, also carried on the live links.
pub const fn early_glow() -> [f32; 3] {
	[1., 0.018, 0.]
}
const fn early_light(gain: f32) -> V {
	let [r, g, b] = early_glow();
	[r * gain, g * gain, b * gain]
}
// The art supplies masks. Keep the peak energy of each layer and warm
// the core without adding blue to the fringe or the afterglow.
const EARLY: Palette = Palette {
	body: early_light(1.32),
	thread: [2.1, 0.090, 0.],
	ice: [1.94, 0.17, 0.],
	halo: [0.87, 0.006, 0.],
	sheet: [0.347, 0.001, 0.],
	arc: [2.4, 0.105, 0.],
	flash: [2.22, 0.158, 0.],
	lamp: early_light(1.28),
	capsule: early_light(1.55),
	rim: early_light(1.17),
};
const PALETTES: [Palette; 9] = {
	let mut rows = [EVOLVED; 9];
	rows[0] = EARLY; // V1
	rows[1] = EARLY; // V2
	rows
};
fn palette(selector: u8) -> &'static Palette {
	PALETTES.get(selector as usize).unwrap_or(&EVOLVED)
}
pub(super) fn shader_params() -> String {
	use std::fmt::Write;
	let mut src = String::from(settings::SHADER_PARAMS);
	src.push_str(
		"struct LashDye { body:vec3f, thread:vec3f, ice:vec3f, halo:vec3f, sheet:vec3f, arc:vec3f, flash:vec3f }\nfn lash_dye(level:f32)->LashDye {\n",
	);
	for (i, p) in PALETTES.iter().enumerate().filter(|(_, p)| **p != EVOLVED).chain([(PALETTES.len(), &EVOLVED)]) {
		let mut row = String::from("LashDye(");
		for [r, g, b] in [p.body, p.thread, p.ice, p.halo, p.sheet, p.arc, p.flash] {
			write!(row, "vec3f({r:.7},{g:.7},{b:.7}),").unwrap();
		}
		row.push(')');
		if i == PALETTES.len() {
			writeln!(src, "return {row}; }}").unwrap();
		} else {
			writeln!(src, "if level == {i}.0 {{ return {row}; }}").unwrap();
		}
	}
	src
}
const STEPS: usize = L_STEPS as usize;
const LAST: usize = STEPS * 9;
pub(super) const CAP: usize = LAST + STEPS * 8 + 14 + 2 + 16 + 2;
fn ramp(lo: f32, hi: f32, x: f32) -> f32 {
	let a = ((x - lo) / (hi - lo)).clamp(0., 1.);
	a * a * (3. - 2. * a)
}
fn mix(a: V, b: V, t: f32) -> V {
	std::array::from_fn(|i| a[i] + t * (b[i] - a[i]))
}
fn unwrap_delta(x: f32) -> f32 {
	x.sin().atan2(x.cos())
}
fn polar(h: V, p: V) -> V {
	let d = sub(p, h);
	[d[1].atan2(d[0]), d[0].hypot(d[1]), p[2]]
}
fn cartesian(h: V, v: V) -> V {
	let (s, c) = v[0].sin_cos();
	[h[0] + c * v[1], h[1] + s * v[1], v[2]]
}
struct Coil {
	polar: Path,
	weight: [f32; 9],
}
impl Coil {
	fn new(p: &Path) -> Self {
		let mut v = p.map(|x| polar(p[0], x));
		let mut turn = [0.; 9];
		// Move the unwrap seam away from the established direction. A
		// near-half-turn then stays a round arc even when it crosses pi.
		let mut seam = [0.; 9];
		for i in 1..9 {
			let prev: f32 = turn[i - 1];
			let bias = L_BIAS * (prev / L_BIAS).clamp(-1., 1.);
			seam[i] = unwrap_delta(v[i + 1][0] - v[i][0] - bias);
			turn[i] = seam[i] + bias;
			v[i + 1][0] = v[i][0] + turn[i];
		}
		turn[0] = turn[1];
		v[0][0] = v[1][0] - turn[1];
		seam[0] = seam[1];
		// One extended tip does not make the coil a spiral.
		let mut radii = v.map(|x| x[1]);
		radii.sort_by(f32::total_cmp);
		let open = ramp(L_COIL, L_SWING, radii[8]);
		let weight = std::array::from_fn(|i| {
			let a = turn[i];
			let agree = |j: usize| ramp(0., L_TURN, turn[j] * a.signum());
			let left = agree(i.saturating_sub(1).max(1));
			let right = agree((i + 1).min(8));
			// An isolated reversal stays Cartesian. Fade out at the ambiguous half turn.
			open * ramp(0., L_TURN, a.abs())
				* (1. - ramp(L_SKIP, std::f32::consts::PI, seam[i].abs()))
				* if i <= 1 {
					agree(2)
				} else if i == 8 {
					left
				} else {
					left.max(right)
				}
		});
		Self { polar: v, weight }
	}
	fn slope(&self, i: usize) -> V {
		let v = &self.polar;
		if i == 0 {
			return sub(v[1], v[0]);
		}
		if i == 9 {
			return sub(v[9], v[8]);
		}
		let (a, b) = (sub(v[i], v[i - 1]), sub(v[i + 1], v[i]));
		std::array::from_fn(|k| if a[k] * b[k] > 0. { 2. * a[k] * b[k] / (a[k] + b[k]) } else { 0. })
	}
}

// Use the engine's exact pair and alpha, including its endpoint and new-id rules.
// Change only the lash observations, so lights and the displayed curve share knots.
pub(super) fn smooth(prev: &[super::feed::WfxPoint], cur: &[super::feed::WfxPoint], pts: &mut [super::feed::WfxPoint], t: f32) {
	if !(0. < t && t < 1.) {
		return;
	}
	let id = |v: &[super::feed::WfxPoint]| v.iter().find(|q| q.tag == TAG).map(|p| p.id);
	if id(prev) != id(cur) {
		return;
	}
	let (Some(a), Some(b), Some(mut p)) = (path(prev), path(cur), path(pts)) else {
		return;
	};
	coil_blend(&a, &b, &mut p, t);
	for (i, q) in pts.iter_mut().filter(|q| q.tag == TAG).take(9).enumerate() {
		q.pos = p[i];
		q.to = Some(p[i + 1]);
	}
}
fn coil_blend(a: &Path, b: &Path, p: &mut Path, t: f32) {
	let (x, y) = (Coil::new(a), Coil::new(b));
	for i in 1..10 {
		let w = |c: &Coil| c.weight[i - 1].max(c.weight[i.min(8)]);
		let mut v = mix(x.polar[i], y.polar[i], t);
		v[0] = x.polar[i][0] + t * unwrap_delta(y.polar[i][0] - x.polar[i][0]);
		p[i] = mix(p[i], cartesian(p[0], v), w(&x).min(w(&y)));
	}
}
fn cubic(a: V, b: V, m: V, n: V, t: f32) -> V {
	std::array::from_fn(|k| {
		let d = b[k] - a[k];
		a[k] + t * (m[k] + t * (3. * d - 2. * m[k] - n[k] + t * (m[k] + n[k] - 2. * d)))
	})
}
fn tangent(p: &Path, j: usize, dt: f32) -> V {
	if j == 0 {
		return sub(p[1], p[0]);
	}
	if j == 9 {
		return sub(p[9], p[8]);
	}
	let (a, b) = (sub(p[j], p[j - 1]), sub(p[j + 1], p[j]));
	let (l, r) = (length(a).sqrt().max(1e-5), length(b).sqrt().max(1e-5));
	std::array::from_fn(|k| dt * (r * a[k] / l + l * b[k] / r) / (l + r))
}
fn sample(p: &Path) -> [V; LAST + 1] {
	let c = Coil::new(p);
	let mut nodes = [[0.; 3]; LAST + 1];
	for j in 0..9 {
		let dt = length(sub(p[j + 1], p[j])).sqrt();
		let (a, b) = (tangent(p, j, dt), tangent(p, j + 1, dt));
		let (m, n) = (c.slope(j), c.slope(j + 1));
		nodes[j * STEPS] = p[j];
		for s in 1..STEPS {
			let t = s as f32 / STEPS as f32;
			let xyz = cubic(p[j], p[j + 1], a, b, t);
			let arc = cubic(c.polar[j], c.polar[j + 1], m, n, t);
			nodes[j * STEPS + s] = mix(xyz, cartesian(p[0], arc), c.weight[j]);
		}
	}
	nodes[LAST] = p[9];
	nodes
}
// The trail stops at the eighth knot, which moves in arc-length space.
// The strip envelope always includes the full-strength ninth connector.
fn width(u: f32, stop: f32) -> f32 {
	let s = u.min(0.321);
	let body = (1. - s) * (L_GRIP + 6.75 * s * (1. - s));
	let distal = ((u - 0.321) / (stop - 0.321).max(0.001)).clamp(0., 1.);
	let narrow = (1. - ramp(0., 0.37, distal)).powi(2) * 0.94 + 0.06;
	L_PEAK * L_BLADE * body * narrow * (1. - ramp(0.78 * stop, stop, u))
}

// Store the exact displayed centreline once for lamps and reflections.
// Delay camera-facing geometry until prepare(), after the retail ST match.
#[derive(Default)]
pub(super) struct Motion {
	history: Vec<[V; LAST + 1]>,
	field: f32,
}

impl Motion {
	pub(super) fn draw(&mut self, live: Option<Path>, current: Option<Path>, past: &[(u32, Path)], alpha: f32, field: u32, selector: u8, out: &mut Vec<Card>) {
		let Some(p) = live else { return };
		let nodes = sample(&p);
		let mut u = [0.; LAST + 1];
		for i in 1..=LAST {
			u[i] = u[i - 1] + length(sub(nodes[i], nodes[i - 1]));
		}
		let total = u[LAST];
		if total < 1e-5 {
			return;
		}
		for x in &mut u {
			*x /= total;
		}
		let stop = u[8 * STEPS].max(1e-5);
		for i in 1..=LAST {
			let mut c = parts::segment(&RIBBON, nodes[i - 1], nodes[i], 0., [1.; 4], u[i], 1.);
			c.g[0] = -1. - u[i - 1];
			c.g[1] = selector as f32;
			c.f[2] = stop;
			out.push(c);
		}

		// Reconstruct half-field samples from contiguous PAL observations.
		// Never feed an interpolated display frame back into the next wake.
		let delay = if past.is_empty() { 0. } else { (1. - alpha).clamp(0., 1.) };
		self.field = field as f32 - delay;
		self.history.clear();
		let Some(cur) = current else { return };
		let row = |age: usize| if age == 0 { Some(&cur) } else { past.get(age - 1).map(|p| &p.1) };
		for j in 1..=4 {
			let age = delay + j as f32 * 0.5;
			let (Some(a), Some(b)) = (row(age.ceil() as usize), row(age.floor() as usize)) else {
				break;
			};
			let mut path = *b;
			if age.fract() > 0. {
				let t = 1. - age.fract();
				path = std::array::from_fn(|i| mix(a[i], b[i], t));
				coil_blend(a, b, &mut path, t);
			}
			self.history.push(sample(&path));
		}
	}
}
fn body(mesh: &[Card]) -> Option<&[Card]> {
	mesh.get(..LAST)
}

type P = [f32; 2];
fn delta(a: P, b: P) -> P {
	[a[0] - b[0], a[1] - b[1]]
}
fn plus(a: P, b: P, k: f32) -> P {
	[a[0] + k * b[0], a[1] + k * b[1]]
}
fn len(p: P) -> f32 {
	p[0].hypot(p[1])
}
fn normal(p: P) -> P {
	let l = len(p).max(0.001);
	[-p[1] / l, p[0] / l]
}
fn hash(mut i: u32) -> f32 {
	i = (i ^ (i >> 16)).wrapping_mul(0x7feb352d);
	i = (i ^ (i >> 15)).wrapping_mul(0x846ca68b);
	(i ^ (i >> 16)) as f32 / 4294967296.
}

struct Anchors {
	bolts: [(P, P); 8],
	pivots: [P; 4],
}
fn anchors() -> &'static Anchors {
	static DATA: std::sync::OnceLock<Anchors> = std::sync::OnceLock::new();
	DATA.get_or_init(|| {
		let uv = crate::texpack::json::parse(include_str!("lash/uv.json")).expect("lash UV data");
		let pair = |name: &str, key: &str| -> P {
			let a = uv.get(name).unwrap().get(key).unwrap().as_array().unwrap();
			std::array::from_fn(|i| a[i].as_f64().unwrap() as f32)
		};
		Anchors {
			bolts: std::array::from_fn(|i| {
				let n = format!("bolt{i}");
				(pair(&n, "from"), pair(&n, "to"))
			}),
			pivots: ["burst", "emitter", "spark0", "spark1"].map(|n| pair(n, "pivot")),
		}
	})
}

// Offsets and distances below are in G26's 900-line picture space.
// Encode offsets in view-plane metres at each endpoint so that depth,
// aspect, subpixel jitter and the scene's world_clip all remain shared.
impl Motion {
	pub(super) fn prepare(&self, mesh: &[Card], cam: &super::Camera, retail: Option<f32>, out: &mut Vec<Card>) {
		let Some(cards) = body(mesh) else { return };
		let fw = [cam.pitch.cos() * cam.yaw.cos(), cam.pitch.cos() * cam.yaw.sin(), cam.pitch.sin()];
		let right = side(fw, cam.up);
		let down = side(fw, right);
		let focal = 450. / cam.tan_half.max(0.001);
		let depth = |p| dot(sub(p, cam.pos), fw);
		let project = |p| {
			let v = sub(p, cam.pos);
			let k = focal / depth(p).max(0.25);
			[dot(v, right) * k, dot(v, down) * k]
		};
		let node = |i: usize| -> V {
			let v = if i == LAST { cards[LAST - 1].b } else { cards[i].p0 };
			[v[0], v[1], v[2]]
		};
		let u = |i: usize| if i == 0 { 0. } else { cards[i - 1].f[3] };
		let stop = cards[0].f[2];
		let grip = length(sub(cam.pos, node(0))).max(0.001);
		let scale = tune("wfx_lash_width", 1.).clamp(0.2, 1.4);
		let gain = tune("wfx_lash_glow", 1.);
		let wake = tune("wfx_lash_afterglow", L_WAKE).clamp(0., 1.) / L_WAKE;
		let t = self.field;
		let phase = retail.unwrap_or(t * L_FLOW / L_HZ);
		let mut screen = [[0.; 2]; LAST + 1];
		let mut lengths = [0.; LAST + 1];
		let mut band = [0.; LAST + 1];
		let mut edges = [[0.; 4]; LAST + 1];
		let mut trail = edges;
		let mut normals = [[0.; 2]; LAST + 1];
		for i in 0..=LAST {
			screen[i] = project(node(i));
			if i > 0 {
				lengths[i] = lengths[i - 1] + len(delta(screen[i], screen[i - 1]));
			}
		}
		for i in 0..=LAST {
			let p = node(i);
			let z = depth(p);
			if z <= 0.25 {
				continue;
			}
			let (a, b) = (i.saturating_sub(1), (i + 1).min(LAST));
			let x = side(sub(node(b), node(a)), sub(cam.pos, p));
			let size = (width(u(i), stop) / grip).max(L_MIN_ANGLE) * length(sub(cam.pos, p));
			let offset = |k: f32| project(std::array::from_fn(|j| p[j] + k * x[j]));
			let q = (0.5 * len(delta(offset(size), offset(-size)))).clamp(6.5, 79.);
			band[i] = q;
			let n = normal(delta(screen[b], screen[a]));
			normals[i] = n;
			let radius = (q * L_WIDTH + L_BASE).max(L_THIN + L_TAPER * (1. - u(i))) * scale;
			let edge = radius * L_REACH;
			let pack = |d: f32| [n[0] * d * z / focal, n[1] * d * z / focal, d.abs(), radius];
			edges[i] = pack(edge);
			let mut sweep: f32 = 0.;
			for row in &self.history {
				if depth(row[i]) <= 0.25 {
					break;
				}
				let v = delta(project(row[i]), screen[i]);
				let d = v[0] * n[0] + v[1] * n[1];
				if d.abs() < sweep.abs() || d * sweep < 0. {
					break;
				}
				sweep = d;
			}
			trail[i] = pack(sweep.clamp(-L_SWEEP, L_SWEEP));
		}
		// On the inside of a turn, neighbouring normals converge. End the
		// wake before their intersection instead of piling it up in a fan.
		for i in 0..8 * STEPS {
			let dp = delta(screen[i + 1], screen[i]);
			let dn = delta(normals[i + 1], normals[i]);
			let closing = dp[0] * dn[0] + dp[1] * dn[1];
			for j in [i, i + 1] {
				let [x, y, d, _] = trail[j];
				let sign = (x * normals[j][0] + y * normals[j][1]).signum();
				if closing * sign < -0.0001 {
					let limit = L_BEND * (dp[0] * dp[0] + dp[1] * dp[1]) / closing.abs();
					if limit < d {
						trail[j] = [x * limit / d, y * limit / d, limit, trail[j][3]];
					}
				}
			}
		}
		// Wake first. The core covers its leading edge. No extra pass.
		for mode in [1, 0] {
			let sheet = mode == 1;
			if sheet && wake <= 0. {
				continue;
			}
			let edge = if sheet { &trail } else { &edges };
			let count = if sheet { 8 * STEPS } else { LAST };
			for i in 0..count {
				if depth(node(i)).min(depth(node(i + 1))) <= 0.25 {
					continue;
				}
				if sheet && (edge[i][2].max(edge[i + 1][2]) <= 2.) {
					continue;
				}
				let mut c = cards[i];
				c.c0 = edge[i];
				c.c1 = edge[i + 1];
				c.f[1] = phase;
				c.v0 = [mode as f32, gain * if sheet { wake } else { 1. }, scale, 0.];
				out.push(c);
			}
		}

		self.accents(cards, &screen, &lengths, &band, node, depth, project, focal, gain, scale, out);
	}

	#[allow(clippy::too_many_arguments)]
	fn accents(&self, cards: &[Card], screen: &[P], lengths: &[f32], band: &[f32],
		node: impl Fn(usize) -> V, depth: impl Fn(V) -> f32, project: impl Fn(V) -> P,
		focal: f32, gain: f32, scale: f32, out: &mut Vec<Card>) {
		let t = self.field;
		let uv = anchors();
		let mut quad = |i: usize, origin: P, dx: P, dy: P, kind: u32, intensity: f32| {
			let z = depth(node(i));
			if z <= 0.25 || intensity <= 0. {
				return;
			}
			let mut c = cards[i.min(LAST - 1)];
			c.p0[..3].copy_from_slice(&node(i));
			let k = z / focal;
			let o = delta(origin, screen[i]);
			c.c0 = [o[0] * k, o[1] * k, dx[0] * k, dx[1] * k];
			c.c1 = [dy[0] * k, dy[1] * k, 0., 0.];
			c.v0 = [kind as f32, gain * intensity, scale, 0.];
			out.push(c);
		};
		let along = |s: f32| {
			let j = lengths.partition_point(|&d| d < s).clamp(1, LAST);
			let f = ((s - lengths[j - 1]) / (lengths[j] - lengths[j - 1]).max(0.001)).clamp(0., 1.);
			plus(screen[j - 1], delta(screen[j], screen[j - 1]), f)
		};
		// One deterministic epoch spans alternately two and three fields.
		// Only two bins may throw long branches. Shorter forks stay near the blade.
		let epoch = ((t + 0.33) / 2.5).floor() as u32;
		for n in 0..14u32 {
			let seed = epoch.wrapping_mul(991).wrapping_add(n * 317);
			let rand = |k: u32| hash(seed.wrapping_add(k));
			let target = if n == 1 {
				0.085 + rand(1) * 0.043
			} else {
				((n as f32 + 0.10 + rand(1) * 0.8) / 14.).powf(1.17)
			};
			let j = cards.partition_point(|c| c.f[3] < target) + 1;
			if j > LAST || depth(node(j - 1)).min(depth(node(j))) <= 0.25 {
				continue;
			}
			let speed = self.history.get(1).map_or(0., |row| length(sub(row[j], node(j))));
			if speed < rand(2) * 3.7 && n % 3 != 0 && n != 1 {
				continue;
			}
			let large = n == 3 || n == 9;
			let span = if large { L_LONG } else { L_SHORT };
			let s = lengths[j];
			let length = ((108. + rand(3) * 113.) * (0.66 + 0.48 * ramp(8., 50., band[j])) * span)
				.min(s * 1.7)
				.min((lengths[LAST] - s) * 1.7);
			let (mut a, mut b) = (along(s - length * 0.5), along(s + length * 0.5));
			let l = len(delta(b, a));
			if l < 42. * span || l > 300. * span {
				continue;
			}
			if l < 0.78 * length {
				a = along(s - 0.09 * length);
				b = along(s + 0.49 * length);
				if len(delta(b, a)) < 38. * span {
					continue;
				}
			}
			let flip = if (n + epoch) % 4 == 3 { -1. } else { 1. };
			let sign = if (n + epoch) % 2 == 0 { -1. } else { 1. };
			let lift = if large { L_HIGH } else { L_LOW };
			let jump = if n % 3 == 1 {
				0.
			} else {
				flip * sign * (0.39 + rand(7) * 0.53) * (band[j] + 10.) * lift
			};
			b = plus(b, normal(delta(b, a)), jump);
			let axis = delta(b, a);
			let h = flip * if rand(5) < 0.5 { -1. } else { 1. } * ((band[j] * 1.09 + 36.) * (0.68 + rand(6) * 0.74)).min(108.) * lift;
			let shear = (rand(8) - 0.5) * 0.8;
			let dy = plus(normal(axis), axis, shear / len(axis).max(0.001)).map(|v| v * h);
			let id = (n * 5 + (epoch % 8) * 3 + 1) % 8;
			let (from, to) = uv.bolts[id as usize];
			let dx = plus(axis, dy, from[1] - to[1]).map(|v| v / (to[0] - from[0]));
			quad(j, plus(plus(a, dx, -from[0]), dy, -from[1]), dx, dy, 2 + id, L_BOLT);
		}
		let mut sprite = |i: usize, id: usize, p: P, w: f32, h: f32, angle: f32, power: f32| {
			let (s, c) = angle.sin_cos();
			let (dx, dy) = ([c * w, s * w], [-s * h, c * h]);
			let [x, y] = uv.pivots[id];
			quad(i, plus(plus(p, dx, -x), dy, -y), dx, dy, 10 + id as u32, power);
		};
		sprite(0, 1, screen[0], 73., 73., t * 0.31, 1.53);
		let tip = screen[LAST];
		sprite(LAST, 0, tip, 112., 97., 0.28 * (t * 2.).sin(), 1.27);
		let step = self
			.history
			.first()
			.filter(|r| depth(r[LAST]) > 0.25)
			.map_or([0.; 2], |r| delta(tip, project(r[LAST])));
		let dir = step[1].atan2(step[0]);
		for n in 0..16u32 {
			let life = 4. + hash(201 + n) * 2.;
			let cycle = t / life + n as f32 / 16.;
			let age = cycle.fract();
			let seed = (cycle.floor() as u32).wrapping_mul(151).wrapping_add(n * 721);
			let a = dir + (hash(seed.wrapping_add(1)) - 0.5) * 3.95;
			let r = 8. + age * (52. + hash(seed.wrapping_add(2)) * 103.);
			let l = 8. + hash(seed.wrapping_add(3)) * 21.;
			let p = [tip[0] + r * a.cos(), tip[1] + r * a.sin() + age * age * 10.];
			sprite(
				LAST,
				2 + (n % 2) as usize,
				p,
				l,
				l * if n % 2 == 1 { 0.42 } else { 0.28 },
				a,
				(1. - ramp(0.2, 1., age)) * 1.78,
			);
		}
		// Separate soft footprints keep the full Gaussian beyond each image.
		for (i, r, power) in [(0, 34., 1.68), (LAST, 31., 1.06)] {
			let d = 3. * r;
			quad(i, plus(screen[i], [1., 1.], -d), [2. * d, 0.], [0., 2. * d], 14, power);
		}
	}
}
fn at_u(cards: &[Card], u: f32) -> V {
	let i = cards.partition_point(|c| c.f[3] < u).min(cards.len() - 1);
	let c = &cards[i];
	let begin = -1. - c.g[0];
	let f = ((u - begin) / (c.f[3] - begin).max(1e-7)).clamp(0., 1.);
	std::array::from_fn(|k| c.p0[k] + f * (c.b[k] - c.p0[k]))
}

pub(super) const LIGHT_CAP: usize = L_LAMPS as usize + 1;

pub(super) fn lights(mesh: &[Card], budget: usize, out: &mut Vec<lamp::KitLight>) {
	let Some(cards) = body(mesh) else { return };
	let count = budget.min(L_LAMPS as usize);
	let radius = tune("wfx_lash_radius", L_RADIUS);
	let gain = tune("wfx_lash_power", L_POWER);
	let grip = tune("wfx_lash_grip", L_GRIP_POWER).clamp(0., 1.);
	let mut put = |a: V, b: V, power: f32| {
		let (pos, seg) = lamp::span(a, b);
		let rgb = palette(cards[0].g[1] as u8).lamp.map(|x| x * gain * power);
		out.push(lamp::KitLight { pos, seg, rgb, reach: radius });
	};
	for i in 0..count {
		let step = L_LIT / count as f32;
		let u = i as f32 * step;
		let power = grip + (1. - grip) * ramp(0., 0.21, u + 0.5 * step);
		put(at_u(cards, u), at_u(cards, u + step), power);
	}
	if budget > count {
		let tip = at_u(cards, 1.);
		put(tip, tip, L_TIP_LUX);
	}
}

impl super::WeaponFx {
	/// Forward path only. Six conservative bounds over eight contiguous segments
	/// each. No second upload to the winner and no previous-frame contribution.
	pub(in crate::viewer) fn lash_receivers(&self, enabled: bool) -> [[f32; 4]; 128] {
		let mut rows = [[0.0_f32; 4]; 128];
		if !enabled || !self.on || !crate::splitview::fx(true) { return rows; }
		let Some(cards) = body(&self.lash_mesh) else { return rows };
		let gain = tune("wfx_lash_receivers", 1.).clamp(0., 2.);
		if gain <= 0. { return rows; }
		let mut cores = [super::reflection::ReflectionCore::default(); 48];
		if self.lash_chain(&mut cores, L_POWER) != 48 { return rows; }
		let dye = palette(cards[0].g[1] as u8);
		let row = |v: V, w: f32| [v[0], v[1], v[2], w];
		rows[0] = row(dye.lamp, gain * tune("wfx_lash_power", L_POWER).max(0.) / L_POWER);
		rows[1] = row(dye.rim, tune("wfx_lash_radius", L_RADIUS).max(0.1));
		rows[2] = row(dye.capsule, tune("wfx_lash_mirror", 0.3215).clamp(0., 2.)
			* tune("wfx_reflection_gain", 1.).max(0.) * tune("wfx_lash_glow", 1.).max(0.));
		rows[3][0] = tune("wfx_lash_rim", 1.).clamp(0., 2.);
		for (group, chunk) in cores.chunks_exact(8).enumerate() {
			let mut lo = [f32::INFINITY; 3];
			let mut hi = [f32::NEG_INFINITY; 3];
			for (i, c) in chunk.iter().enumerate() {
				let j = group * 8 + i;
				for k in 0..3 {
					lo[k] = lo[k].min(c.a_radius[k]).min(c.b_kind[k]);
					hi[k] = hi[k].max(c.a_radius[k]).max(c.b_kind[k]);
				}
				let link = j * 9 / 48;
				let first = (link * 48).div_ceil(9);
				let last = ((link + 1) * 48).div_ceil(9);
				let index = link * STEPS + (j - first) * STEPS / (last - first);
				let weight = 1. - 0.45 * ramp(0.38, 0.82, -1. - cards[index].g[0]);
				rows[10 + j * 2] = c.a_radius;
				rows[11 + j * 2] = [c.b_kind[0], c.b_kind[1], c.b_kind[2], weight];
			}
			let centre: V = std::array::from_fn(|k| (lo[k] + hi[k]) * 0.5);
			let half: V = std::array::from_fn(|k| hi[k] - centre[k]);
			rows[4 + group] = row(centre, length(half) + rows[1][3]);
		}
		if crate::devtune::f32("wfx_dump_cores", 0.) > 0. {
			eprintln!("[wfx forward] lash=48 gain={} reach={} mirror={}", rows[0][3], rows[1][3], rows[2][3]);
		}
		rows
	}

	/// Append to the unused tail of the host's gated reflection list.
	/// Reserve at least sixteen of the 64 rows for shots and bursts.
	/// Redistribute the available rows across all nine links. Strength is premultiplied in RGB.
	pub fn lash_capsules(&self, dst: &mut [super::reflection::ReflectionCore]) -> usize {
		let power = tune("wfx_reflection_gain", 1.) * tune("wfx_lash_glow", 1.) * L_POWER;
		self.lash_chain(dst, power)
	}

	fn lash_chain(&self, dst: &mut [super::reflection::ReflectionCore], power: f32) -> usize {
		let Some(cards) = body(&self.lash_mesh) else { return 0 };
		let n = dst.len().min(super::reflection::MAX_CORES).min(48);
		// A single chord across several links would light the hollow centre.
		if n < 9 {
			return 0;
		}
		let scale = tune("wfx_lash_width", 1.).clamp(0.2, 1.4);
		if power <= 0. || !self.on || !crate::gfx::graphics().enhanced() || !crate::wfx_option::enabled() {
			return 0;
		}
		for (j, dst) in dst.iter_mut().take(n).enumerate() {
			let boundary = |k: usize| {
				if k == n {
					return cards.len();
				}
				let link = (k * 9) / n;
				let first = (link * n).div_ceil(9);
				let count = ((link + 1) * n).div_ceil(9) - first;
				link * STEPS + (k - first) * STEPS / count
			};
			let a = &cards[boundary(j)];
			let b = &cards[boundary(j + 1) - 1];
			let u = 0.5 * (-1. - a.g[0] + b.f[3]);
			let [r, g, blue] = palette(a.g[1] as u8).capsule.map(|v| v * power);
			*dst = super::reflection::ReflectionCore {
				a_radius: [a.p0[0], a.p0[1], a.p0[2], (0.5 * width(u, a.f[2]) * scale).max(0.012)],
				b_kind: [b.b[0], b.b[1], b.b[2], 3.],
				radiance: [r, g, blue, 0.],
			};
		}
		n
	}
}
