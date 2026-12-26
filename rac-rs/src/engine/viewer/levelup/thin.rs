//! Nothing comes out of thin air. A clip is made and checked with the bare skins of its pieces; the faces that close a cut, the ribs inside a
//! plate and the works are the game's own, and some of them would stand out of the closed weapon or come through a skin in one picture. This
//! looks through the clip's camera, with the player's own shapes, and leaves out what would.
use super::clip::{Clip, Part};
use super::cut::Tri;
use super::inner;
use super::pose::{self, Pose};
use super::whole::{self, Closed};
use std::collections::BTreeMap;

/// The small picture that is looked at.
const W: usize = 480;
const H: usize = 270;
/// Metres: nearer to the uncut skin than this is on it.
const ON: f32 = 0.0015;
/// The same at the lock, where the last pieces come home in the flash.
const HOME: f32 = 0.014;
/// Points of the small picture that count as seen, and as a sudden plate.
const SEEN: u32 = 2;
const PLATE: u32 = 60;
/// Numbers from here on are skins (+ piece).
const SKIN: u32 = 1 << 30;
/// Metres a face can pass through a skin from one picture to the next.
const PASS: f32 = 0.012;
/// The tag of a plate's inside; the tags of its cut faces are `Tri::cut`.
pub const INSIDE: u8 = 255;

type Face = [[f32; 3]; 3];
/// What of a piece is not its skin: piece, tag.
pub type Group = (u32, u8);

#[derive(Default)]
pub struct Thin {
	/// Left out for the whole scene.
	pub out: Vec<Group>,
	/// Per place (`pose::Pose::places`): the pictures in which it is there.
	pub show: Vec<[u16; 2]>,
	/// Pieces of the other weapon that stand out of the closed one and are never out of sight: piece, end, points (the clip's own fault).
	pub fault: Vec<(u32, u8, u32)>,
}

struct Layer {
	z: Vec<f32>,
	who: Vec<u32>,
}

impl Layer {
	fn new() -> Self {
		Self { z: vec![f32::MAX; W * H], who: vec![u32::MAX; W * H] }
	}

	fn draw(&mut self, view: &[[f32; 4]; 4], m: &super::clip::Row, faces: impl Iterator<Item = Face>, who: u32) {
		// Place and camera in one.
		let k: [[f32; 4]; 3] = [0, 1, 3].map(|r| std::array::from_fn(|c| (0..3).map(|j| view[j][r] * m[j][c]).sum::<f32>() + if c == 3 { view[3][r] } else { 0. }));
		for f in faces {
			let p = f.map(|p| {
				let to = |r: &[f32; 4]| r[0] * p[0] + r[1] * p[1] + r[2] * p[2] + r[3];
				let w = to(&k[2]).max(0.05);
				[(to(&k[0]) / w + 1.) * 0.5 * W as f32, (1. - to(&k[1]) / w) * 0.5 * H as f32, w]
			});
			self.face(p, who);
		}
	}

	fn face(&mut self, p: Face, who: u32) {
		let [a, b, c] = p;
		let all = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
		if all.abs() < 1e-6 {
			return;
		}
		let side = |k: usize, n: usize| {
			let (lo, hi) = (a[k].min(b[k]).min(c[k]), a[k].max(b[k]).max(c[k]));
			((lo - 0.5).ceil().max(0.) as usize, (hi + 0.5).floor().clamp(0., n as f32) as usize)
		};
		let ((x0, x1), (y0, y1)) = (side(0, W), side(1, H));
		for y in y0..y1 {
			for x in x0..x1 {
				let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
				let u = ((px - a[0]) * (c[1] - a[1]) - (py - a[1]) * (c[0] - a[0])) / all;
				let v = ((b[0] - a[0]) * (py - a[1]) - (b[1] - a[1]) * (px - a[0])) / all;
				if u < 0. || v < 0. || u + v > 1. {
					continue;
				}
				let z = a[2] + (b[2] - a[2]) * u + (c[2] - a[2]) * v;
				let i = y * W + x;
				if z < self.z[i] {
					(self.z[i], self.who[i]) = (z, who);
				}
			}
		}
	}
}

/// One piece, sorted: its skin and the rest by tag.
struct Sorted {
	skin: Vec<Face>,
	rest: Vec<(Group, Vec<Face>)>,
}

/// The shapes and the clip, for one picture after the other.
struct Look<'a> {
	clip: &'a Clip,
	pieces: Vec<Sorted>,
	bodies: [&'a [Face]; 2],
	parts: Vec<Vec<Face>>,
	/// The part of every place behind the pieces.
	part: Vec<usize>,
	/// Numbers in the dark layer below this are groups (`groups`), above it places.
	groups: Vec<Group>,
	/// `Thin::show` as far as it is known.
	show: Vec<[u16; 2]>,
}

/// Skins (who = piece) and everything else (who = group, or `groups.len()` + place).
struct Seen {
	skin: Layer,
	dark: Layer,
}

impl Look<'_> {
	fn at(&self, f: usize) -> (Pose, pose::View) {
		let t = f as f32 / self.clip.fps;
		let mut p = pose::at(self.clip, t);
		p.places.iter_mut().zip(&self.show).filter(|(_, s)| !(s[0]..=s[1]).contains(&(f as u16))).for_each(|(m, _)| *m = pose::NONE);
		(p, pose::view(self.clip, t, 16. / 9.))
	}

	fn see(&self, f: usize, out: &[bool]) -> Seen {
		let (p, v) = self.at(f);
		let mut s = Seen { skin: Layer::new(), dark: Layer::new() };
		let mut g = 0;
		for (i, q) in self.pieces.iter().enumerate() {
			let there = p.places[i] != pose::NONE;
			if there {
				s.skin.draw(&v.m, &p.places[i], q.skin.iter().copied(), i as u32);
			}
			for (_, faces) in &q.rest {
				if there && !out[g] {
					s.dark.draw(&v.m, &p.places[i], faces.iter().copied(), g as u32);
				}
				g += 1;
			}
		}
		for (k, m) in p.places[self.pieces.len()..].iter().enumerate().filter(|(_, m)| **m != pose::NONE) {
			s.dark.draw(&v.m, m, self.parts[self.part[k]].iter().copied(), (self.groups.len() + k) as u32);
		}
		s
	}

	fn body(&self, f: usize, side: usize) -> Layer {
		let ((p, v), mut l) = (self.at(f), Layer::new());
		l.draw(&v.m, &whole::body(self.clip, &p, side), self.bodies[side].iter().copied(), 0);
		l
	}

	/// What stands out of the uncut body at the picture beside it: points per number.
	/// `on`: metres in front of its skin that still are on it.
	fn stands_out(&self, f: usize, side: usize, on: f32, out: &[bool]) -> BTreeMap<u32, u32> {
		let (s, b) = (self.see(f, out), self.body(f, side));
		let mut n = BTreeMap::new();
		for i in 0..W * H {
			let near = s.dark.z[i].min(s.skin.z[i]);
			// Edges of the body fall on other points when a piece is a hair off: a neighbour's skin is enough.
			let far = [i, i.saturating_sub(1), (i + 1).min(W * H - 1), i.saturating_sub(W), (i + W).min(W * H - 1)].into_iter().map(|i| b.z[i]).fold(f32::MAX, f32::min);
			let dark = s.dark.z[i] < s.skin.z[i];
			if near == f32::MAX || near > if dark { b.z[i] } else { far } - on {
				continue;
			}
			*n.entry(if dark { s.dark.who[i] } else { SKIN + s.skin.who[i] }).or_default() += 1;
		}
		n
	}

	/// A place of the works, or a corner of the other weapon's piece, that stands out of the closed one is not there until it is out of sight
	/// once; the same backwards from the lock. Is there anything new?
	fn windows(&mut self, ends: &[usize; 2], seen: &[Vec<u32>], out: &[bool], fault: &mut Vec<(u32, u8, u32)>) -> bool {
		let (first, places, mut more) = (self.groups.len(), self.show.len(), false);
		let all = ends[0]..ends[1] + 1;
		for (side, &end) in ends.iter().enumerate() {
			let (on, least) = [(ON, SEEN), (HOME, PLATE / 2)][side];
			for (who, n) in self.stands_out(end, side, on, out) {
				let k = if who >= SKIN { (who - SKIN) as usize } else { (who as usize).wrapping_sub(first) + self.pieces.len() };
				if n < least || k >= places || k < self.pieces.len() && (self.clip.pieces[k].side == side || (self.clip.same_weapon && self.clip.pieces[k].side == 0) || self.clip.one_body()) {
					continue;
				}
				let works = k >= self.pieces.len();
				let hidden = |f: &usize| seen[*f][k] < SEEN && seen[(*f + 1).min(ends[1])][k] < SEEN;
				let f = if side == 0 { all.clone().skip(1).find(hidden) } else { all.clone().rev().skip(1).find(hidden) };
				// Only a corner of a piece may be missing for a while, not the piece.
				let little = |f: &usize| works || (if side == 0 { ends[0]..*f } else { *f..ends[1] + 1 }).all(|f| seen[f][k] < PLATE);
				match f.filter(little) {
					Some(f) => (self.show[k][side], more) = (f as u16, true),
					// Works that never go out of sight are left out; a piece must be seen: the clip's fault.
					None if works => (self.show[k], more) = ([1, 0], true),
					None if !fault.iter().any(|x| x.0 == k as u32) => fault.push((k as u32, side as u8, n)),
					None => {}
				}
			}
		}
		more
	}
}

/// What one run of pictures tells: the groups that come through a skin at once; per picture the places that are seen.
type Told = (Vec<(u32, usize, u32)>, Vec<(usize, Vec<(u32, u32)>)>);

fn walk(l: &Look, frames: std::ops::Range<usize>, out: &[bool]) -> Told {
	let (mut through, mut seen) = (Vec::new(), Vec::new());
	let mut was: Option<Seen> = None;
	for f in frames {
		let s = l.see(f, out);
		let (mut n, mut places) = (BTreeMap::<u32, u32>::new(), BTreeMap::<u32, u32>::new());
		for i in 0..W * H {
			let who = s.dark.who[i];
			if s.skin.z[i] < s.dark.z[i] {
				*places.entry(SKIN + s.skin.who[i]).or_default() += 1;
				continue;
			}
			if who == u32::MAX {
				continue;
			}
			*places.entry(who).or_default() += 1;
			// It lay behind this very skin a picture ago, and the skin is still there, behind it.
			if let Some(w) = &was {
				let under = w.dark.who[i] == who && w.dark.z[i] >= w.skin.z[i] && w.dark.z[i] - w.skin.z[i] < PASS;
				if under && s.skin.who[i] == w.skin.who[i] && s.skin.z[i] - s.dark.z[i] < PASS {
					*n.entry(who).or_default() += 1;
				}
			}
		}
		through.extend(n.into_iter().filter(|x| x.1 >= PLATE).map(|(who, k)| (who, f, k)));
		let first = l.groups.len() as u32;
		seen.push((f, places.into_iter().filter(|&(who, n)| who >= first && n >= SEEN).map(|(who, n)| (if who >= SKIN { who - SKIN } else { who - first + l.pieces.len() as u32 }, n)).collect()));
		was = Some(s);
	}
	(through, seen)
}

/// `cuts`: skin and cut faces, and the inside, of every piece. `parts`: the mechanism's with the two cables.
pub fn check(clip: &Clip, cuts: &[(&[Tri], &[inner::Point])], bodies: [&[Face]; 2], parts: &[Part], closed: &Closed) -> Thin {
	let pieces: Vec<Sorted> = cuts.iter().enumerate().map(|(i, (tris, inside))| {
		let mut rest: BTreeMap<u8, Vec<Face>> = BTreeMap::new();
		let mut skin = Vec::new();
		for t in *tris {
			let f = t.c.map(|c| c.p);
			if t.key.is_some() { skin.push(f) } else { rest.entry(t.cut).or_default().push(f) }
		}
		if !inside.is_empty() {
			rest.insert(INSIDE, inside.as_chunks::<3>().0.iter().map(|q| q.map(|q| q.0)).collect());
		}
		Sorted { skin, rest: rest.into_iter().map(|(k, f)| ((i as u32, k), f)).collect() }
	}).collect();
	let groups: Vec<Group> = pieces.iter().flat_map(|p| p.rest.iter().map(|r| r.0)).collect();
	let bars = clip.rods.len() * pose::BARS;
	let part: Vec<usize> = clip.instances.iter().map(|i| i.part).chain((0..bars).map(|i| pose::bar_part(clip, parts.len(), i))).chain(clip.arms.iter().map(|a| a.part)).collect();
	let parts = parts.iter().map(|p| p.faces.iter().map(|f| f.map(|i| p.points[i as usize])).collect()).collect();
	let places = pieces.len() + part.len();
	let mut l = Look { clip, pieces, bodies, parts, part, groups, show: vec![[0, u16::MAX]; places] };
	let mut out = vec![false; l.groups.len()];
	let last = clip.frames - 1;
	// The last picture of the closed old weapon (its pieces lie in their places then) and the last one with pieces.
	let ends = [((closed.before * clip.fps + 1e-3).floor().max(0.) as usize).min(last), ((closed.after * clip.fps - 1e-2).ceil() as usize).clamp(1, last) - 1];
	let first = l.groups.len();
	let many = std::thread::available_parallelism().map_or(2, |n| n.get() / 2).clamp(1, 8);
	let all = ends[0]..ends[1] + 1;
	let step = all.len().div_ceil(many).max(1);
	let mut thin = Thin::default();
	// What goes shows what is behind it, so some rounds.
	for turn in 0..5 {
		// The new pieces are quite at home only in the last picture of all.
		for (side, f) in [ends[0], last].into_iter().enumerate() {
			for _ in 0..4 {
				let n = l.stands_out(f, side, ON, &out);
				let bare = n.into_iter().filter(|x| x.1 >= SEEN && (x.0 as usize) < first).map(|x| out[x.0 as usize] = true).count();
				if bare == 0 {
					break;
				}
			}
		}
		let told: Vec<Told> = std::thread::scope(|s| {
			let (l, out) = (&l, &out);
			let jobs: Vec<_> = all.clone().step_by(step).map(|a| s.spawn(move || walk(l, a.saturating_sub(1).max(ends[0])..(a + step).min(ends[1] + 1), out))).collect();
			jobs.into_iter().map(|j| j.join().unwrap_or_default()).collect()
		});
		if turn < 2 {
			told.iter().flat_map(|t| &t.0).filter(|t| (t.0 as usize) < first).for_each(|t| out[t.0 as usize] = true);
		}
		if turn == 0 {
			continue;
		}
		let mut seen = vec![vec![0u32; places]; clip.frames];
		for (f, who) in told.iter().flat_map(|t| &t.1) {
			who.iter().for_each(|&(k, n)| seen[*f][k as usize] = n);
		}
		if !l.windows(&ends, &seen, &out, &mut thin.fault) {
			break;
		}
	}
	thin.show = std::mem::take(&mut l.show);
	thin.out = l.groups.iter().zip(&out).filter(|x| *x.1).map(|x| *x.0).collect();
	thin
}

/// `both` and `text` are for the tool that writes the files (P_probe).
#[allow(dead_code)]
impl Thin {
	/// The same for two shapes of one weapon (near and far quality).
	pub fn both(mut self, o: &Self) -> Self {
		self.out.extend(o.out.iter().filter(|g| !self.out.contains(g)).copied().collect::<Vec<_>>());
		self.show.iter_mut().zip(&o.show).for_each(|(a, b)| *a = [a[0].max(b[0]), a[1].min(b[1])]);
		self
	}

	/// What `check` found, kept beside the clip as `FROM-TO.thin`, so that the game need not look again.
	pub fn text(&self, clip: &[u8]) -> String {
		let mut s = format!("thin 1 {:016x} {}\n", mark(clip), self.show.len());
		self.out.iter().for_each(|g| s += &format!("out {} {}\n", g.0, g.1));
		self.show.iter().enumerate().filter(|x| *x.1 != [0, u16::MAX]).for_each(|(i, w)| s += &format!("show {i} {} {}\n", w[0], w[1]));
		s
	}

	/// None = made for another state of the clip, or damaged.
	pub fn read(text: &str, clip: &[u8]) -> Option<Self> {
		let mut lines = text.lines();
		let head: Vec<&str> = lines.next()?.split(' ').collect();
		let ["thin", "1", of, n] = head[..] else { return None };
		if u64::from_str_radix(of, 16).ok()? != mark(clip) {
			return None;
		}
		let mut t = Self { show: vec![[0, u16::MAX]; n.parse::<usize>().ok().filter(|n| *n < 0xffff)?], ..Self::default() };
		for l in lines {
			let w: Vec<&str> = l.split(' ').collect();
			match w[..] {
				["out", i, k] => t.out.push((i.parse().ok()?, k.parse().ok()?)),
				["show", i, a, b] => *t.show.get_mut(i.parse::<usize>().ok()?)? = [a.parse().ok()?, b.parse().ok()?],
				_ => return None,
			}
		}
		Some(t)
	}
}

fn mark(b: &[u8]) -> u64 {
	b.iter().fold(0xcbf2_9ce4_8422_2325, |h, &x| (h ^ u64::from(x)).wrapping_mul(0x100_0000_01b3))
}

/// How deep the uncut weapon hides a place, from 26 sides.
pub struct Shell {
	ways: Vec<([[f32; 3]; 3], Vec<f32>)>,
	low: [f32; 3],
}

const SIDE: usize = 440;
/// Metres per point: a weapon is never longer than 1.5 m.
const STEP: f32 = 0.0036;

impl Shell {
	pub fn new(body: &[Face]) -> Self {
		let all = || body.iter().flatten();
		let ends: [(f32, f32); 3] = std::array::from_fn(|k| all().fold((f32::MAX, f32::MIN), |e, p| (e.0.min(p[k]), e.1.max(p[k]))));
		let low = ends.map(|e| (e.0 + e.1) * 0.5);
		let way = |w: [f32; 3]| {
			let unit = |v: [f32; 3]| v.map(|x| x / pose::dot(v, v).sqrt());
			let d = unit(w);
			let a = unit(pose::cross(d, if d[2].abs() < 0.9 { [0., 0., 1.] } else { [0., 1., 0.] }));
			let axes = [a, pose::cross(d, a), d];
			let mut z = vec![f32::MIN; SIDE * SIDE];
			for f in body {
				let [a, b, c] = f.map(|p| Self::to(&axes, low, p));
				let all = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
				if all.abs() < 1e-6 {
					continue;
				}
				let side = |k: usize| ((a[k].min(b[k]).min(c[k])).ceil().max(0.) as usize, ((a[k].max(b[k]).max(c[k])).floor() + 1.).clamp(0., SIDE as f32) as usize);
				let ((x0, x1), (y0, y1)) = (side(0), side(1));
				for y in y0..y1 {
					for x in x0..x1 {
						let (px, py) = (x as f32, y as f32);
						let u = ((px - a[0]) * (c[1] - a[1]) - (py - a[1]) * (c[0] - a[0])) / all;
						let v = ((b[0] - a[0]) * (py - a[1]) - (b[1] - a[1]) * (px - a[0])) / all;
						if u >= 0. && v >= 0. && u + v <= 1. {
							let at = &mut z[y * SIDE + x];
							*at = at.max(a[2] + (b[2] - a[2]) * u + (c[2] - a[2]) * v);
						}
					}
				}
			}
			(axes, z)
		};
		let all: Vec<_> = whole::ways().collect();
		let ways = std::thread::scope(|s| {
			let jobs: Vec<_> = all.chunks(4).map(|c| s.spawn(|| c.iter().map(|&w| way(w)).collect::<Vec<_>>())).collect();
			jobs.into_iter().flat_map(|j| j.join().unwrap_or_default()).collect()
		});
		Self { ways, low }
	}

	fn to(axes: &[[f32; 3]; 3], low: [f32; 3], p: [f32; 3]) -> [f32; 3] {
		let q = std::array::from_fn(|k| p[k] - low[k]);
		[pose::dot(q, axes[0]) / STEP + SIDE as f32 * 0.5, pose::dot(q, axes[1]) / STEP + SIDE as f32 * 0.5, pose::dot(q, axes[2])]
	}

	/// Behind the skin from every side but one or two: a slit in the skin shows no more than that.
	pub fn hides(&self, p: [f32; 3]) -> bool {
		let bare = self.ways.iter().filter(|(axes, z)| {
			let q = Self::to(axes, self.low, p);
			let (x, y) = ((q[0].round().max(0.) as usize).min(SIDE - 1), (q[1].round().max(0.) as usize).min(SIDE - 1));
			z[y * SIDE + x] < q[2] - 0.0005
		}).count();
		bare < 3
	}
}

/// Is a place inside the outermost planes of a piece? `hull` = whole.rs `hull`, a corner per direction.
pub fn within(hull: &[[f32; 3]], p: [f32; 3]) -> bool {
	hull.len() == 26 && whole::ways().zip(hull).all(|(w, &h)| pose::dot(w, p) <= pose::dot(w, h) + 0.0005)
}
