//! The title's sign: outlines (sign/outline.rs) filled at the window's own pixels, so it is sharp at every size. The parts are
//! pictures of the UI atlas and move by themselves; no shader of its own. `Sign::frame` never waits and never takes input.
#[path = "sign/outline.rs"]
mod outline;
#[path = "sign/fill.rs"]
mod fill;
use crate::ui::{
	kit::Scale,
	prim::{Prim, Rect, Rgba},
};
use fill::Fill;
use outline::*;

pub(super) type Shape = &'static [(&'static [f32; 2], &'static [&'static [f32]])];
pub type Picture = (u32, (u32, u32, Vec<u8>));
type Flight = (usize, f32, Shape, Shape, Shape, f32);
/// Where the sign lies in the outlines' own pixels.
const BOX: Rect = Rect::new(58., 158., 2648., 446.);
/// Seconds of the opening movement.
pub const OPENING: f32 = 2.;
const IDS: u32 = 0x5_e000;
const LIGHT: u32 = 0x20;
const GLOW: u32 = 0x40;
const BLUE: [f32; 3] = [1., 170., 252.];

#[derive(Clone, Copy, PartialEq)]
enum Look {
	Run,
	Blue,
}
struct Part {
	shape: Shape,
	look: Look,
	/// When it appears (seconds) and how far it slides in from the right (outline pixels).
	at: f32,
	slide: f32,
}
const PARTS: [Part; 8] = [
	Part { shape: R1, look: Look::Run, at: 0., slide: 0. },
	Part { shape: C, look: Look::Run, at: 0., slide: 0. },
	Part { shape: HYPHEN, look: Look::Blue, at: 0., slide: 0. },
	Part { shape: R2, look: Look::Run, at: 0., slide: 0. },
	Part { shape: S, look: Look::Run, at: 0., slide: 0. },
	Part { shape: THREE, look: Look::Run, at: 1.5, slide: 90. },
	Part { shape: ARC, look: Look::Blue, at: 0., slide: 0. },
	Part { shape: STAR, look: Look::Blue, at: 1.36, slide: 0. },
];
const LETTERS: [usize; 5] = [0, 1, 3, 4, 5];
const ARC_AT: usize = 6;
const STAR_AT: usize = 7;
/// (part, start of its rocket, solid letter, trail, rocket, shift of the path)
const FLIGHTS: [Flight; 2] = [(0, 0.1, SOLID1, TRAIL1, ROCKET1, 0.), (3, 0.42, SOLID2, TRAIL2, ROCKET2, 1224.5)];
const FLIGHT: f32 = 0.62;
const COOL: f32 = 0.3;
/// The rocket's tail on its way into the first R.
const WAY: [[f32; 2]; 4] = [[88., 590.], [122., 462.], [188., 350.], [280., 307.]];

fn ease(t: f32) -> f32 {
	let v = t.clamp(0., 1.);
	v * v * (3. - 2. * v)
}

/// A part's picture: whole pixels from the sign's corner, `k` = pixels per outline pixel.
#[derive(Clone, Copy)]
struct Tile {
	x: i32,
	y: i32,
	w: usize,
	h: usize,
	k: f32,
}
impl Tile {
	/// The place of part `i`; a letter with a rocket has room for its way in.
	fn of(i: usize, k: f32) -> Self {
		let more = if i == 0 || i == 3 { [40., 70.] } else { [0.; 2] };
		let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
		for (start, segs) in PARTS[i].shape {
			for p in std::iter::once(&start[..]).chain(segs.iter().copied()).flat_map(|q| q.chunks_exact(2)) {
				for j in 0..2 {
					lo[j] = lo[j].min(p[j]);
					hi[j] = hi[j].max(p[j]);
				}
			}
		}
		let a = [(lo[0] - more[0] - BOX.x) * k, (lo[1] - BOX.y) * k].map(|v| v.floor() as i32 - 1);
		let b = [(hi[0] - BOX.x) * k, (hi[1] + more[1] - BOX.y) * k].map(|v| v.ceil() as i32 + 2);
		Self { x: a[0], y: a[1], w: (b[0] - a[0]) as usize, h: (b[1] - a[1]) as usize, k }
	}
	fn put(&self, p: [f32; 2]) -> [f32; 2] {
		[(p[0] - BOX.x) * self.k - self.x as f32, (p[1] - BOX.y) * self.k - self.y as f32]
	}
	fn fill(&self, s: Shape) -> Vec<f32> {
		let mut f = Fill::new(self.w, self.h);
		f.shape(s, |p| self.put(p));
		f.done()
	}
	/// Outline pixel in the middle of pixel (x, y).
	fn source(&self, x: usize, y: usize) -> [f32; 2] {
		[(x as f32 + 0.5 + self.x as f32) / self.k + BOX.x, (y as f32 + 0.5 + self.y as f32) / self.k + BOX.y]
	}
	fn colour(&self, look: Look, x: usize) -> [f32; 3] {
		if look == Look::Blue {
			return BLUE;
		}
		let at = ((self.source(x, 0)[0] - 60.) / 60.).clamp(0., RUN.len() as f32 - 1.001);
		let (i, f) = (at as usize, at.fract());
		[252., RUN[i] + (RUN[i + 1] - RUN[i]) * f, 1.]
	}
	fn picture(&self, cover: &[f32], colour: impl Fn(usize) -> [f32; 3]) -> (u32, u32, Vec<u8>) {
		let row: Vec<_> = (0..self.w).map(colour).collect();
		let px = cover.iter().enumerate().flat_map(|(i, a)| {
			let c = row[i % self.w];
			[c[0] as u8, c[1] as u8, c[2] as u8, (a * 255. + 0.5) as u8]
		});
		(self.w as u32, self.h as u32, px.collect())
	}
	/// A letter while its rocket is on the way: `t` seconds since the rocket's start. Fast in, soft stop.
	fn flying(&self, t: f32, (_, _, solid, trail, rocket, dx): Flight) -> (u32, u32, Vec<u8>) {
		let v = (1. - t / FLIGHT).clamp(0., 1.).powi(2);
		let u = 1. - v;
		let tail = [0, 1].map(|j| v * v * v * WAY[0][j] + 3. * v * v * u * WAY[1][j] + 3. * v * u * u * WAY[2][j] + u * u * u * WAY[3][j]);
		let dir = [0, 1].map(|j| v * v * (WAY[1][j] - WAY[0][j]) + 2. * v * u * (WAY[2][j] - WAY[1][j]) + u * u * (WAY[3][j] - WAY[2][j]));
		let end = (WAY[3][1] - WAY[2][1]).atan2(WAY[3][0] - WAY[2][0]);
		let (sn, cs) = (dir[1].atan2(dir[0]) - end).sin_cos();
		let mut f = Fill::new(self.w, self.h);
		f.shape(rocket, |[x, y]| {
			let (x, y) = (x - dx - WAY[3][0], y - WAY[3][1]);
			self.put([dx + tail[0] + cs * x - sn * y, tail[1] + sn * x + cs * y])
		});
		let (ship, solid, trail) = (f.done(), self.fill(solid), self.fill(trail));
		let heat = if t <= 0. { 0. } else { 1. - ease((t - FLIGHT) / COOL) };
		let gone = if t <= 0. { 0. } else { 1. };
		let head = tail[0] - tail[1];
		let mut px = Vec::with_capacity(self.w * self.h * 4);
		for (i, (&ship, &solid)) in ship.iter().zip(&solid).enumerate() {
			let (x, y) = (i % self.w, i / self.w);
			let [sx, sy] = self.source(x, y);
			let behind = head - (sx - dx - sy);
			let open = trail[i] * ((behind + 6.) / 12.).clamp(0., 1.) * gone;
			let letter = solid * (1. - open.max(ship * gone));
			let fire = open * heat * (-behind.max(0.) / 95.).exp();
			let body = ship * heat;
			let sum = letter + fire + body;
			let c = self.colour(Look::Run, x);
			let mix = |j: usize| (letter * c[j] + fire * [255., 214., 120.][j] + body * [255., 250., 236.][j]) / sum.max(0.001);
			px.extend([mix(0) as u8, mix(1) as u8, mix(2) as u8, (sum.min(1.) * 255. + 0.5) as u8]);
		}
		(self.w as u32, self.h as u32, px)
	}
}

/// A soft spot with four short rays.
fn glow() -> (u32, u32, Vec<u8>) {
	let px = (0..64 * 64).flat_map(|i| {
		let (x, y) = ((i % 64) as f32 - 31.5, (i / 64) as f32 - 31.5);
		let far = (1. - x.hypot(y) / 31.5).max(0.);
		let a = far.powi(3) * 0.8 + (1. - (x.abs().min(y.abs()) / 2.2).min(1.)) * far * 0.45;
		[190, 236, 255, (a.min(1.) * 255.) as u8]
	});
	(64, 64, px.collect())
}

fn image(id: u32, rect: Rect, a: f32) -> Prim {
	Prim::Image { rect, id: IDS + id, radius: 0., tint: Rgba::rgb(0xffffff).tint(a.clamp(0., 1.)) }
}

/// Window pixels from the sign's corner -> design units.
struct Place<'a> {
	left: f32,
	top: f32,
	k: f32,
	sc: &'a Scale,
}
impl Place<'_> {
	fn px(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
		let s = self.sc;
		Rect::new((self.left + x - s.ox) / s.s, (self.top + y - s.oy) / s.s, w / s.s, h / s.s)
	}
	fn tile(&self, b: Tile, slide: f32) -> Rect {
		self.px(b.x as f32 + slide, b.y as f32, b.w as f32, b.h as f32)
	}
	/// A square round an outline pixel.
	fn spot(&self, x: f32, y: f32, r: f32) -> Rect {
		self.px((x - BOX.x - r) * self.k, (y - BOX.y - r) * self.k, 2. * r * self.k, 2. * r * self.k)
	}
}

#[derive(Default)]
pub struct Sign {
	/// Pixels per outline pixel of the pictures handed out.
	k: f32,
	/// Which letters are finished.
	docked: [bool; 2],
	skipped: bool,
}
impl Sign {
	/// Any key: the finished sign at once.
	pub fn skip(&mut self) {
		self.skipped = true;
	}
	/// Draws the sign into `area` (design units, its own proportions kept) `t` seconds after the menu opened. Returns new or changed
	/// pictures; the caller gives them to the atlas before the page is painted.
	pub fn frame(&mut self, t: f32, area: Rect, sc: &Scale, out: &mut Vec<Prim>) -> Vec<Picture> {
		let t = if self.skipped { t.max(OPENING) } else { t };
		let k = (area.w / BOX.w).min(area.h / BOX.h) * sc.s;
		let at = Place {
			left: (area.cx() * sc.s - BOX.w * k * 0.5 + sc.ox).round(),
			top: (area.cy() * sc.s - BOX.h * k * 0.5 + sc.oy).round(),
			k,
			sc,
		};
		let mut new = Vec::new();
		if self.k != k {
			(self.k, self.docked) = (k, [false; 2]);
			new = Self::pictures(k);
		}
		for (n, f) in FLIGHTS.into_iter().enumerate() {
			if self.docked[n] {
				continue;
			}
			let (b, since) = (Tile::of(f.0, k), t - f.1);
			self.docked[n] = since >= FLIGHT + COOL;
			let picture = if self.docked[n] { b.picture(&b.fill(PARTS[f.0].shape), |x| b.colour(Look::Run, x)) } else { b.flying(since, f) };
			new.push((IDS + f.0 as u32, picture));
		}
		let arc = ease((t - 0.72) / 0.72);
		for (i, p) in PARTS.iter().enumerate() {
			let on = ease((t - p.at) / if i == STAR_AT { 0.16 } else { 0.3 });
			let rect = at.tile(Tile::of(i, k), (p.slide * (1. - on) * k).round());
			if i == ARC_AT {
				let clip = Rect::new(rect.x, rect.y, rect.w * arc, rect.h);
				if arc > 0. {
					out.extend([Prim::ClipPush { rect: clip, radius: 0. }, image(i as u32, rect, 1.), Prim::ClipPop]);
				}
			} else if on > 0. {
				out.push(image(i as u32, rect, on));
			}
		}
		lights(t, arc, &at, out);
		sweep(t, &at, out);
		new
	}
	/// Everything that keeps its picture at this size.
	fn pictures(k: f32) -> Vec<Picture> {
		let mut new = vec![(IDS + GLOW, glow())];
		for (i, p) in PARTS.iter().enumerate() {
			let (b, id) = (Tile::of(i, k), IDS + i as u32);
			let cover = b.fill(p.shape);
			if i != 0 && i != 3 {
				new.push((id, b.picture(&cover, |x| b.colour(p.look, x))));
			}
			if LETTERS.contains(&i) || i == STAR_AT {
				let bright = if p.look == Look::Run { [255., 226., 150.] } else { [214., 244., 255.] };
				new.push((id + LIGHT, b.picture(&cover, |_| bright)));
			}
		}
		new
	}
}

/// The head of the arc and the star's flash, afterwards its quiet shimmer.
fn lights(t: f32, arc: f32, at: &Place, out: &mut Vec<Prim>) {
	if arc > 0. && arc < 1. {
		const MIDDLE: [[f32; 2]; 7] = [[570., 503.], [720., 541.], [940., 566.], [1300., 585.], [1700., 584.], [2150., 567.], [2572., 539.]];
		let x = 570. + 2002. * arc;
		let i = MIDDLE.iter().rposition(|p| p[0] <= x).unwrap_or(0).min(5);
		let y = MIDDLE[i][1] + (MIDDLE[i + 1][1] - MIDDLE[i][1]) * (x - MIDDLE[i][0]) / (MIDDLE[i + 1][0] - MIDDLE[i][0]);
		out.push(image(GLOW, at.spot(x, y, 70.), 0.9));
	}
	let lit = t - PARTS[STAR_AT].at;
	if lit > 0. {
		let flash = (-(lit - 0.12).max(0.) * 5.).exp() * ease(lit / 0.12);
		let calm = ease((lit - 0.3) / 0.8) * (0.30 + 0.16 * (t * 1.7).sin());
		out.push(image(GLOW, at.spot(2634., 529., 100. + 110. * flash), flash.max(calm)));
		out.push(image(STAR_AT as u32 + LIGHT, at.tile(Tile::of(STAR_AT, at.k), 0.), flash.max(calm * 0.7)));
	}
}

/// The slow light over the orange: one pass of 3.4 seconds every 9, slanted like the letters, made of upright slices.
fn sweep(t: f32, at: &Place, out: &mut Vec<Prim>) {
	const ROWS: i32 = 8;
	const HALF: i32 = 15;
	const WIDE: f32 = 15.;
	const HIGH: f32 = 340.;
	let run = (t - OPENING - 1.2).rem_euclid(9.) / 3.4;
	if t < OPENING + 1.2 || run > 1. {
		return;
	}
	let k = at.k;
	let step = (WIDE * k).round().max(2.);
	let centre = -300. + 3250. * run;
	for i in LETTERS {
		let b = Tile::of(i, k);
		let rect = at.tile(b, 0.);
		for row in 0..ROWS {
			let edge = |n: i32| (HIGH * k * n as f32 / ROWS as f32).round();
			let middle = centre + (3.5 - row as f32) * HIGH / ROWS as f32 * 0.19;
			let from = (middle * k / step).round();
			for n in -HALF..=HALF {
				let x = (from + n as f32) * step;
				let off = ((x + step * 0.5) / k - middle) / (WIDE * HALF as f32);
				let a = 0.34 * (1. - off * off).max(0.).powi(2);
				if a > 0.004 && x + step > b.x as f32 && x < (b.x + b.w as i32) as f32 {
					let slice = at.px(x, (5. * k).round() + edge(row), step, edge(row + 1) - edge(row));
					out.extend([Prim::ClipPush { rect: slice, radius: 0. }, image(i as u32 + LIGHT, rect, a), Prim::ClipPop]);
				}
			}
		}
	}
}

#[cfg(test)]
#[test]
fn the_sign_is_whole_and_ends_in_time() {
	let (sc, area) = (Scale::fit(1920, 1080), Rect::new(250., 20., 780., 137.));
	let (mut s, mut out) = (Sign::default(), Vec::new());
	let first = s.frame(0., area, &sc, &mut out);
	assert!(first.iter().all(|(_, (w, h, px))| px.len() == (w * h * 4) as usize && *w > 8 && *h > 8));
	assert!(first.iter().filter(|(id, _)| *id != IDS + GLOW).all(|(_, p)| p.2.chunks_exact(4).any(|c| c[3] == 255)));
	assert!(!s.frame(1., area, &sc, &mut out).is_empty(), "a rocket is on the way");
	s.skip();
	assert_eq!(s.frame(1.01, area, &sc, &mut out).len(), 2, "both letters in their final form");
	assert!(s.frame(1.02, area, &sc, &mut out).is_empty());
}
