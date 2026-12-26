//! An empty page of the menu for a mod: the interface's own background and live model, and on it whatever the script draws. The script sends
//! its picture as one text command of the ordinary draw list whose text starts with `MARK` (no change of the loader or its interface): one
//! drawing command per line, colours RRGGBBAA, places in page units (2560 x 1440 in the middle of the window, one unit = half a design unit;
//! a wider or taller window goes on past the edges). Engine side only: no game and no mod is named here.
//! Asleep without a mod: `take` runs only inside a mod's `draw_submit`, `current` is one atomic load before the first page.
//!
//! `L w col x y ..` line, `D w col on off x y ..` dashed, `F top bottom x y ..` filled outline (upright colour run), `O w col x y ..` closed line,
//! `H top bottom x y .. | x y ..` filled outlines with holes (even-odd), `N n r turn w top bottom edge x y` regular shape (n < 3 = circle),
//! `A rx ry a0 a1 w col x y` arc, degrees, `G rx ry col x y` glow, `T face size align max col x y text` (one of the interface's faces or a font of the mod, letters.rs), `K kind size x y` pad sign,
//! `I size alpha x y id` picture of an item, `M hero|class|none x y w h heading ring` the live model, `S move|select|back` a sound (once).
pub mod gpu;
pub mod letters;
pub mod mesh;

use crate::omni::cabi::OmniDrawCmd;
use crate::ui::{
	prim::{Align, FontRole, GlyphKind, Prim, Rect, Rgba, Symbol, TextRun},
	rows::UiSound,
};
use mesh::Shape;
use std::sync::{
	Arc, Mutex,
	atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};

pub const MARK: &str = "\u{1}page1\n";
/// Page units per design unit.
pub const UNIT: f32 = 2.;
const FRESH: Duration = Duration::from_millis(1000);
const MAX_LINES: usize = 6000;
const MAX_NUMBERS: usize = 120_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
	/// The player's figure in what he wears now.
	Hero,
	/// An object class of the game.
	Class(u16),
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Model {
	pub who: Who,
	/// Design units.
	pub body: Rect,
	pub heading: f32,
	/// Width of the ring it stands on against the menu's usual one.
	pub ring: f32,
}
/// A picture the pack looks up: class, place in design units, opacity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Picture {
	pub class: u16,
	pub rect: Rect,
	pub alpha: f32,
}
#[derive(Debug, Default, PartialEq)]
pub struct List {
	pub shapes: Vec<Shape>,
	pub prims: Vec<Prim>,
	pub pictures: Vec<Picture>,
	pub model: Option<Model>,
	/// Lines that could not be read.
	pub bad: usize,
}

struct Now {
	text: Vec<u8>,
	list: Arc<List>,
	at: Instant,
}
static EVER: AtomicBool = AtomicBool::new(false);
static NOW: Mutex<Option<Now>> = Mutex::new(None);

fn lock() -> std::sync::MutexGuard<'static, Option<Now>> {
	NOW.lock().unwrap_or_else(|e| e.into_inner())
}

/// Takes the page's command out of a mod's list. `None` = there is none, the list goes on as it is.
pub fn take(cmds: &[OmniDrawCmd], pool: &[u8]) -> Option<Vec<OmniDrawCmd>> {
	let text = |c: &OmniDrawCmd| {
		let a = c.text_off as usize;
		pool.get(a..a.checked_add(c.text_len as usize)?)?.strip_prefix(MARK.as_bytes())
	};
	let Some(page) = cmds.iter().rev().find_map(text) else {
		if EVER.load(Ordering::Relaxed) {
			*lock() = None;
		}
		return None;
	};
	put(page);
	Some(cmds.iter().filter(|c| text(c).is_none()).copied().collect())
}

/// A new picture of the page; the same text again only keeps it alive (its sound is not repeated: the script sends a sound once).
pub fn put(text: &[u8]) {
	let mut now = lock();
	if let Some(n) = now.as_mut().filter(|n| n.text == text) {
		n.at = Instant::now();
		return;
	}
	let (list, sounds) = read(std::str::from_utf8(text).unwrap_or(""));
	if list.bad > 0 && now.as_ref().is_none_or(|n| n.list.bad == 0) {
		eprintln!("mod page: {} line(s) not understood", list.bad);
	}
	sounds.into_iter().for_each(crate::ui::sound::request);
	*now = Some(Now { text: text.to_vec(), list: Arc::new(list), at: Instant::now() });
	EVER.store(true, Ordering::Release);
}

/// The page to draw in this picture.
pub fn current() -> Option<Arc<List>> {
	if !EVER.load(Ordering::Acquire) {
		return None;
	}
	lock().as_ref().filter(|n| n.at.elapsed() < FRESH).map(|n| n.list.clone())
}

struct Words<'a>(std::str::SplitAsciiWhitespace<'a>);
impl<'a> Words<'a> {
	fn s(&mut self) -> Option<&'a str> {
		self.0.next()
	}
	fn n(&mut self) -> Option<f32> {
		number(self.s()?)
	}
	fn c(&mut self) -> Option<Rgba> {
		let v = self.s().filter(|s| s.len() == 8)?;
		let v = u32::from_str_radix(v, 16).ok()?;
		let [r, g, b, a] = v.to_be_bytes();
		Some(Rgba { r, g, b, a })
	}
	fn points(self) -> Option<Vec<[f32; 2]>> {
		let v = self.0.map(number).collect::<Option<Vec<_>>>()?;
		(v.len() >= 4 && v.len() % 2 == 0).then(|| v.chunks_exact(2).map(|p| [p[0], p[1]]).collect())
	}
}
fn number(s: &str) -> Option<f32> {
	s.parse::<f32>().ok().filter(|v| v.is_finite() && v.abs() <= 20_000.)
}
fn arc(x: f32, y: f32, rx: f32, ry: f32, a0: f32, a1: f32) -> Vec<[f32; 2]> {
	let n = ((a1 - a0).abs().min(360.) / 360. * (rx.max(ry) * 2.).clamp(24., 160.)).ceil().max(2.) as usize;
	(0..=n)
		.map(|k| {
			let (s, c) = (a0 + (a1 - a0) * k as f32 / n as f32).to_radians().sin_cos();
			[x + rx * c, y + ry * s]
		})
		.collect()
}

fn read(text: &str) -> (List, Vec<UiSound>) {
	let (mut l, mut sounds) = (List::default(), Vec::new());
	let mut room = MAX_NUMBERS;
	for line in text.lines().take(MAX_LINES).filter(|s| !s.is_empty()) {
		room = room.saturating_sub(line.len() / 3);
		if room == 0 || one(&mut l, &mut sounds, line).is_none() {
			l.bad += 1;
		}
	}
	(l, sounds)
}

fn one(l: &mut List, sounds: &mut Vec<UiSound>, line: &str) -> Option<()> {
	let (kind, rest) = line.split_once(' ')?;
	let mut w = Words(rest.split_ascii_whitespace());
	match kind {
		"L" | "O" => {
			let (width, colour) = (w.n()?, w.c()?);
			l.shapes.push(Shape::Line { points: w.points()?, closed: kind == "O", width, colour });
		}
		"D" => {
			let (width, colour, on, off) = (w.n()?, w.c()?, w.n()?, w.n()?);
			for points in mesh::dashes(&w.points()?, on, off) {
				l.shapes.push(Shape::Line { points, closed: false, width, colour });
			}
		}
		"F" => {
			let (top, bottom) = (w.c()?, w.c()?);
			l.shapes.push(Shape::Fill { rings: vec![w.points()?], top, bottom });
		}
		"H" => {
			let (top, bottom) = (w.c()?, w.c()?);
			let body = rest.splitn(3, ' ').nth(2)?;
			let rings = body.split('|').map(|r| Words(r.split_ascii_whitespace()).points()).collect::<Option<Vec<_>>>()?;
			l.shapes.push(Shape::Fill { rings, top, bottom });
		}
		"N" => {
			let (n, r, turn, width) = (w.n()?, w.n()?, w.n()?, w.n()?);
			let (top, bottom, edge, x, y) = (w.c()?, w.c()?, w.c()?, w.n()?, w.n()?);
			let n = if n < 3. { (r * 2.).clamp(24., 120.) as usize } else { n.min(64.) as usize };
			let points: Vec<_> = (0..n)
				.map(|k| {
					let (s, c) = (turn + 360. * k as f32 / n as f32).to_radians().sin_cos();
					[x + r * c, y + r * s]
				})
				.collect();
			if top.a.max(bottom.a) > 0 {
				l.shapes.push(Shape::Fill { rings: vec![points.clone()], top, bottom });
			}
			if width > 0. && edge.a > 0 {
				l.shapes.push(Shape::Line { points, closed: true, width, colour: edge });
			}
		}
		"A" => {
			let (rx, ry, a0, a1, width, colour) = (w.n()?, w.n()?, w.n()?, w.n()?, w.n()?, w.c()?);
			let mut points = arc(w.n()?, w.n()?, rx, ry, a0, a1);
			let closed = (a1 - a0).abs() >= 360.;
			if closed {
				points.pop();
			}
			l.shapes.push(Shape::Line { points, closed, width, colour });
		}
		"G" => {
			let (rx, ry, colour) = (w.n()?, w.n()?, w.c()?);
			l.shapes.push(Shape::Glow { at: [w.n()?, w.n()?], radius: [rx, ry], colour });
		}
		"T" => text_run(l, rest)?,
		"K" => {
			let kind = match w.s()? {
				"cross" => (Symbol::Cross, 0x8fb4ff),
				"circle" => (Symbol::Circle, 0xff8f8f),
				"square" => (Symbol::Square, 0xf0a6e0),
				"triangle" => (Symbol::Triangle, 0x7fe0b0),
				_ => return None,
			};
			let (size, x, y) = (w.n()? / UNIT, w.n()? / UNIT, w.n()? / UNIT);
			let rect = Rect::new(x - size / 2., y - size / 2., size, size);
			l.prims.push(Prim::Glyph { rect, kind: GlyphKind::Symbol(kind.0), colour: Rgba::rgb(kind.1) });
		}
		"I" => {
			let (size, alpha, x, y) = (w.n()? / UNIT, w.n()?, w.n()? / UNIT, w.n()? / UNIT);
			let class = w.s()?.parse().ok()?;
			l.pictures.push(Picture { class, rect: Rect::new(x - size / 2., y - size / 2., size, size), alpha: alpha.clamp(0., 1.) });
		}
		"M" => {
			let who = match w.s()? {
				"none" => return Some(()),
				"hero" => Who::Hero,
				v => Who::Class(v.parse().ok()?),
			};
			let body = Rect::new(w.n()? / UNIT, w.n()? / UNIT, w.n()? / UNIT, w.n()? / UNIT);
			l.model = Some(Model { who, body, heading: w.n()?, ring: w.n()?.clamp(0.1, 2.) });
		}
		"S" => sounds.push(match w.s()? {
			"move" => UiSound::Move,
			"select" => UiSound::Select,
			"back" => UiSound::Back,
			_ => return None,
		}),
		_ => return None,
	}
	Some(())
}

fn text_run(l: &mut List, rest: &str) -> Option<()> {
	let mut it = rest.splitn(8, ' ');
	let face = it.next()?;
	let size = number(it.next()?).filter(|v| *v > 0.)?;
	let align = match it.next()? {
		"l" => Align::Left,
		"c" => Align::Center,
		"r" => Align::Right,
		_ => return None,
	};
	let max = number(it.next()?)?.max(0.);
	let colour = Words(it.next()?.split_ascii_whitespace()).c()?;
	let at = [number(it.next()?)?, number(it.next()?)?];
	let text: String = it.next()?.chars().filter(|c| !c.is_control()).take(400).collect();
	let role = match face {
		"regular" => FontRole::Regular,
		"medium" => FontRole::Medium,
		"semibold" => FontRole::SemiBold,
		"condensed" => FontRole::Condensed,
		_ => {
			if letters::write(&mut l.shapes, &letters::Run { face, size, align, max, colour, at, text: &text }) {
				return Some(());
			}
			FontRole::Medium // the mod's font is not there: still readable
		}
	};
	l.prims.push(Prim::Text(TextRun { x: at[0] / UNIT, y: at[1] / UNIT, role, px: size / UNIT, colour, align, max_w: max / UNIT, track: 0., text }));
	Some(())
}

#[cfg(test)]
mod tests {
	use super::*;
	fn cmd(off: usize, len: usize) -> OmniDrawCmd {
		OmniDrawCmd { kind: 1, text_off: off as u32, text_len: len as u32, ..Default::default() }
	}
	#[test]
	fn the_page_leaves_the_list_and_the_rest_stays() {
		let page = format!("{MARK}N 6 20 0 2 11223344 11223344 ffffffff 5 6\nT medium 26 c 0 ffffffff 10 20 Two  words\nnonsense\n");
		let pool = format!("abc{page}");
		let rest = take(&[cmd(0, 3), cmd(3, page.len()), cmd(u32::MAX as usize, 9)], pool.as_bytes()).unwrap();
		assert_eq!(rest.len(), 2);
		let l = current().unwrap();
		assert_eq!((l.shapes.len(), l.prims.len(), l.bad), (2, 1, 1));
		assert!(matches!(&l.prims[0], Prim::Text(t) if t.text == "Two  words" && t.x == 5. && t.px == 13.));
		assert!(take(&[cmd(0, 3)], pool.as_bytes()).is_none() && current().is_none());
	}
	#[test]
	fn broken_numbers_never_get_through() {
		let (l, _) = read("L 2 ffffffff 0 0 nan 5\nL 2 ffffffff 0 0 1e30 5\nL 2 ffffff 0 0 1 1\nL 2 ffffffff 0 0 1\nI 9 1 1 1 99999\nM hero 1 1 1\nT medium 1 q 0 ffffffff 1 1 a");
		assert_eq!((l.bad, l.shapes.len(), l.model), (7, 0, None));
	}
}
