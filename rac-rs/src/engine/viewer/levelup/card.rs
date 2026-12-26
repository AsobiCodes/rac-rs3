//! The card of the big weapon change in the HUD's leaned language: names, levels, two rows of numbers. Only shapes and letters: the
//! numbers and words come from the pack.
use crate::ui::font::FontSet;
use crate::ui::prim::FontRole;
use ab_glyph::{point, Font};
use std::collections::HashMap;

/// What the pack knows about the change.
#[derive(Clone, Debug, Default)]
pub struct Text {
	pub title: String,
	pub names: [String; 2],
	pub levels: [String; 2],
	/// Word, before, after.
	pub rows: Vec<(String, f32, f32)>,
	/// The key and what it does.
	pub skip: [String; 2],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Mark {
	p: [f32; 2],
	uv: [f32; 2],
	c: [f32; 4],
	edge: [f32; 4],
}
pub const MARKS: usize = 6_000;

type C = [f32; 3];
const WHITE: C = [0.961, 0.984, 1.];
const CYAN: C = [0.290, 0.910, 1.];
const GOLD: C = [1., 0.722, 0.239];
const SECOND: C = [0.624, 0.725, 0.796];
const INK: C = [0.102, 0.071, 0.024];
const PLATE: C = [0.024, 0.078, 0.184];
const DIM: C = [0.329, 0.439, 0.549];
const DARK: C = [0.020, 0.043, 0.122];
const LEAN: f32 = 0.30;
const X: f32 = 84.;
const WIDE: f32 = 430.;

const SMALL: (FontRole, f32) = (FontRole::SemiBold, 26.);
const NAME: (FontRole, f32) = (FontRole::Condensed, 82.);
/// The weapon begins right of this.
const NAME_WIDE: f32 = 455.;
const LEVEL: (FontRole, f32) = (FontRole::SemiBold, 64.);
const ROW: (FontRole, f32) = (FontRole::SemiBold, 30.);
const NUMBER: (FontRole, f32) = (FontRole::SemiBold, 54.);
const GAIN: (FontRole, f32) = (FontRole::SemiBold, 28.);
const KEY: (FontRole, f32) = (FontRole::SemiBold, 24.);
/// A pad's sign (a cross) is small in the font.
const SIGN: (FontRole, f32) = (FontRole::SemiBold, 44.);
fn of_key(key: &str) -> ((FontRole, f32), f32) {
	if key.is_ascii() { (KEY, 815.) } else { (SIGN, 821.) }
}

struct Slot {
	at: [f32; 2],
	size: [f32; 2],
	off: [f32; 2],
}

pub struct Card {
	text: Text,
	/// Points of the window per point of the 1920 x 1080 picture, and where that begins.
	pub scale: f32,
	from: [f32; 2],
	pub side: u32,
	pub letters: Vec<u8>,
	/// Size of the names: a long one is smaller, both alike.
	name: (FontRole, f32),
	slots: HashMap<(u32, char), Slot>,
}

fn ease(t: f32, a: f32, b: f32) -> f32 {
	let x = ((t - a) / (b - a)).clamp(0., 1.);
	x * x * (3. - 2. * x)
}

fn mix(a: C, b: C, k: f32) -> C {
	std::array::from_fn(|i| a[i] + (b[i] - a[i]) * k)
}

/// A round number a good way above the value: the length of its bar.
fn whole(v: f32) -> f32 {
	let v = (v * 1.19).max(1.);
	let ten = 10f32.powf(v.log10().floor());
	[1., 1.5, 2., 3., 4., 5., 6., 8., 10.].into_iter().map(|k| k * ten).find(|&k| k >= v).unwrap_or(ten * 10.)
}

/// The places behind the point a number has, two at most ("1.75", "2.5", "55").
fn places(v: f32) -> usize {
	(0..2).find(|&n| (v - (v * 10f32.powi(n)).round() / 10f32.powi(n)).abs() < 0.004).unwrap_or(2) as usize
}

enum Side {
	Left,
	Middle,
	Right,
}

struct Pen<'a> {
	c: &'a Card,
	out: Vec<Mark>,
	k: f32,
}

impl Card {
	pub fn new(text: Text, size: (u32, u32)) -> Self {
		let (w, h) = (size.0 as f32, size.1 as f32);
		let scale = (w / 1920.).min(h / 1080.);
		let side = if scale > 1.4 { 2048 } else { 1024 };
		let wide = text.names.iter().map(|n| FontSet::get().width(NAME.0, NAME.1, n)).fold(1., f32::max);
		let name = (NAME.0, (NAME.1 * (NAME_WIDE / wide).min(1.)).floor());
		let mut c = Self { name, text, scale, from: [(w - 1920. * scale) * 0.5, (h - 1080. * scale) * 0.5], side, letters: vec![0; (side * side) as usize], slots: HashMap::new() };
		let mut pen = [1u32, 1, 0];
		let t = c.text.clone();
		let names = format!("{}{}", t.names[0], t.names[1]);
		let rows: String = t.rows.iter().map(|r| r.0.as_str()).collect();
		for (font, s) in [(SMALL, t.title.as_str()), (name, &names), (LEVEL, &(t.levels[0].clone() + &t.levels[1])), (ROW, &rows), (NUMBER, "0123456789."), (GAIN, "+-0123456789."), (of_key(&t.skip[0]).0, &t.skip[0]), (KEY, &t.skip[1])] {
			for ch in s.chars() {
				c.letter(font, ch, &mut pen);
			}
		}
		c
	}

	fn letter(&mut self, (role, px): (FontRole, f32), ch: char, pen: &mut [u32; 3]) {
		let key = (px as u32, ch);
		if self.slots.contains_key(&key) {
			return;
		}
		let set = FontSet::get();
		let font = set.font(role);
		let g = font.glyph_id(ch).with_scale_and_position(set.px_scale(role, px * self.scale), point(0., 0.));
		let Some(o) = font.outline_glyph(g) else { return };
		let b = o.px_bounds();
		let (w, h) = (b.width().ceil() as u32 + 1, b.height().ceil() as u32 + 1);
		if pen[0] + w + 1 > self.side {
			*pen = [1, pen[1] + pen[2] + 1, 0];
		}
		if pen[1] + h + 1 > self.side || w + 2 > self.side {
			return;
		}
		let (x0, y0, side) = (pen[0], pen[1], self.side);
		o.draw(|x, y, v| {
			if let Some(p) = self.letters.get_mut(((y0 + y) * side + x0 + x) as usize) {
				*p = (v.clamp(0., 1.) * 255.) as u8;
			}
		});
		self.slots.insert(key, Slot { at: [x0 as f32, y0 as f32], size: [w as f32, h as f32], off: [b.min.x, b.min.y] });
		pen[0] += w + 1;
		pen[2] = pen[2].max(h);
	}

	/// All marks of one moment; `lock` = the second of the change.
	pub fn marks(&self, t: f32, lock: f32) -> Vec<Mark> {
		let mut p = Pen { c: self, out: Vec::new(), k: ease(t, 0.05, 0.45) };
		let (new, a) = (t >= lock, t - lock);
		let flash = if new { (-a * 5.).exp() } else { 0. };
		let gold = mix(GOLD, [1.; 3], flash);
		p.text(X, 322., &self.text.title, SMALL, CYAN, 1., Side::Left);
		p.text(X - 3., 406., self.name(t, lock), self.name, mix(WHITE, GOLD, flash), 1., Side::Left);
		let pop = if new { (7. * (-a * 9.).exp() * (a * 28.).cos()).trunc() } else { 0. };
		p.slant(X, 438., 118., 88., if new { PLATE } else { GOLD }, if new { 0.84 } else { 1. });
		p.text(X + 72., 505., &self.text.levels[0], LEVEL, if new { SECOND } else { INK }, 1., Side::Middle);
		for i in 0..3 {
			let lit = new || (t * 3.2) % 3. >= i as f32;
			p.slant(X + 146. + i as f32 * 20., 470., 10., 24., CYAN, if lit { 1. } else { 0.27 });
		}
		p.slant(X + 222. - pop, 438. - pop, 118. + 2. * pop, 88. + 2. * pop, if new { gold } else { PLATE }, if new { 1. } else { 0.84 });
		p.text(X + 294., 505., &self.text.levels[1], LEVEL, if new { INK } else { DIM }, 1., Side::Middle);
		let done = if new { 1. } else { ease(t, 0.4, lock - 0.03) };
		p.plate(X, 550., WIDE, 5., SECOND, 0.27);
		p.plate(X, 550., (WIDE * done).max(4.), 5., gold, 1.);
		for (i, (word, from, to)) in self.text.rows.iter().enumerate() {
			let (y, late) = (634. + i as f32 * 98., lock + 0.12 * i as f32);
			p.row(y, word, [*from, *to], ease(t, late + 0.12, late + 0.55), ease(t, late + 0.5, late + 0.7));
		}
		p.skip(&self.text.skip);
		p.out
	}

	/// The name changes in the flash of the lock.
	fn name(&self, t: f32, lock: f32) -> &str {
		&self.text.names[usize::from(t >= lock)]
	}
}

impl Pen<'_> {
	fn quad(&mut self, p: [[f32; 2]; 4], uv: [[f32; 2]; 4], c: C, a: f32, edge: [[f32; 4]; 4]) {
		let c = [c[0], c[1], c[2], a * self.k];
		if self.out.len() + 6 <= MARKS {
			self.out.extend([0, 1, 2, 0, 2, 3].map(|i| Mark { p: p[i], uv: uv[i], c, edge: edge[i] }));
		}
	}

	fn to(&self, x: f32, y: f32) -> [f32; 2] {
		[self.c.from[0] + x * self.c.scale, self.c.from[1] + y * self.c.scale]
	}

	/// A plate leaned by `lean` of its height; soft by half a point at every edge.
	fn shape(&mut self, x: f32, y: f32, w: f32, h: f32, lean: f32, c: C, a: f32) {
		let s = self.c.scale;
		let ([x, y], w, h) = (self.to(x, y), w * s, h * s);
		let o = h * lean;
		let cos = 1. / (1. + lean * lean).sqrt();
		let at = |px: f32, py: f32| {
			let left = x + o * (1. - (py - y) / h);
			([px, py], [(px - left) * cos, (left + w - px) * cos, py - y, y + h - py])
		};
		let left = |py: f32| x + o * (1. - (py - y) / h);
		let (t, b) = (y - 1., y + h + 1.);
		let q = [at(left(t) - 1.5, t), at(left(t) + w + 1.5, t), at(left(b) + w + 1.5, b), at(left(b) - 1.5, b)];
		self.quad(q.map(|q| q.0), [[-1.; 2]; 4], c, a, q.map(|q| q.1));
	}
	fn slant(&mut self, x: f32, y: f32, w: f32, h: f32, c: C, a: f32) {
		self.shape(x, y, w, h, LEAN, c, a);
	}
	fn plate(&mut self, x: f32, y: f32, w: f32, h: f32, c: C, a: f32) {
		self.shape(x, y, w, h, 0., c, a);
	}

	#[allow(clippy::too_many_arguments)]
	fn text(&mut self, x: f32, y: f32, s: &str, font: (FontRole, f32), c: C, a: f32, side: Side) {
		if a <= 0. {
			return;
		}
		let z = self.c.scale;
		let run = FontSet::get().place(font.0, font.1 * z, 0., s);
		let [x, y] = self.to(x, y);
		let x = x - match side { Side::Left => 0., Side::Middle => run.width * 0.5, Side::Right => run.width };
		// A soft dark edge below, then the letters.
		for (dx, dy, c, a) in [(-1., 3., DARK, 0.28), (1., 3., DARK, 0.28), (0., 2., DARK, 0.30), (0., 0., c, a)] {
			for &(ch, at) in &run.chars {
				let Some(g) = self.c.slots.get(&(font.1 as u32, ch)) else { continue };
				let (px, py) = (x + at + g.off[0] + dx * z, (y + g.off[1] + dy * z).round());
				let k = 1. / self.c.side as f32;
				let (u0, v0, u1, v1) = (g.at[0] * k, g.at[1] * k, (g.at[0] + g.size[0]) * k, (g.at[1] + g.size[1]) * k);
				let (qx, qy) = (px + g.size[0], py + g.size[1]);
				self.quad([[px, py], [qx, py], [qx, qy], [px, qy]], [[u0, v0], [u1, v0], [u1, v1], [u0, v1]], c, a, [[9.; 4]; 4]);
			}
		}
	}

	fn row(&mut self, y: f32, word: &str, [from, to]: [f32; 2], k: f32, gain: f32) {
		let v = from + (to - from) * k;
		self.text(X, y, word, ROW, SECOND, 1., Side::Left);
		let n = if k <= 0. { places(from) } else if k >= 1. { places(to) } else { places(from).max(places(to)) };
		let show = format!("{v:.n$}");
		let wide = FontSet::get().width(NUMBER.0, NUMBER.1, &show);
		self.text(X + WIDE, y, &show, NUMBER, if to != from { mix(WHITE, GOLD, k) } else { WHITE }, 1., Side::Right);
		if to != from {
			self.text(X + WIDE - wide.max(66.) - 19., y, &format!("{:+.1$}", to - from, places(to - from)), GAIN, CYAN, gain, Side::Right);
		}
		let step = whole(from.max(to)) / 10.;
		for c in 0..10 {
			let (at, x) = (c as f32 * step, X + c as f32 * 43.4);
			let full = ((v - at) / step).clamp(0., 1.);
			self.slant(x, y + 16., 37., 12., SECOND, 0.31);
			if full > 0. {
				self.slant(x, y + 16., 37. * full, 12., if at + step > from + 0.01 && v > from { GOLD } else { WHITE }, 1.);
			}
		}
	}

	fn skip(&mut self, [key, word]: &[String; 2]) {
		if key.is_empty() {
			return;
		}
		let (font, low) = of_key(key);
		let w = (FontSet::get().width(font.0, font.1, key) + if font.1 == KEY.1 { 18. } else { 8. }).max(34.);
		self.plate(X, 790., w, 34., SECOND, 0.86);
		self.plate(X + 2., 792., w - 4., 30., PLATE, 1.);
		self.text(X + w * 0.5, low, key, font, WHITE, 1., Side::Middle);
		self.text(X + w + 14., 815., word, KEY, SECOND, 1., Side::Left);
	}
}
