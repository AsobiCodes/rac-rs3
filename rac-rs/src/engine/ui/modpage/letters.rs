//! Typefaces a mod brings along: `fonts/*.ttf` (top level) of a switched-on mod's folder, used by the file's name without its ending. Only a
//! mod's own page is written with them, as outlines in its mesh; the interface's faces and glyph cache are not touched.
use super::mesh::Shape;
use crate::ui::prim::{Align, Rgba};
use ab_glyph::{Font, FontVec, GlyphId, OutlineCurve, Point};
use std::path::Path;
use std::sync::{Mutex, OnceLock};

const MAX_FILES: usize = 16;
const MAX_BYTES: u64 = 8 << 20;

struct Face {
	name: String,
	font: FontVec,
	/// Font units of one em.
	em: f32,
}
static FACES: Mutex<Vec<Face>> = Mutex::new(Vec::new());

/// Reads the fonts of one folder. A file that is no font is left out.
pub fn load(folder: &Path) {
	let Ok(dir) = std::fs::read_dir(folder) else { return };
	let mut files: Vec<_> = dir.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("ttf"))).collect();
	files.sort();
	let mut faces = FACES.lock().unwrap_or_else(|e| e.into_inner());
	for p in files.iter().take(MAX_FILES) {
		let Some(name) = p.file_stem().and_then(|s| s.to_str()) else { continue };
		if faces.iter().any(|f| f.name == name) || std::fs::metadata(p).map_or(true, |m| m.len() > MAX_BYTES) {
			continue;
		}
		let font = std::fs::read(p).ok().and_then(|b| FontVec::try_from_vec(b).ok());
		match font.and_then(|f| Some((f.units_per_em().filter(|v| *v > 0.)?, f))) {
			Some((em, font)) => faces.push(Face { name: name.into(), font, em }),
			None => eprintln!("mod page: {name}.ttf is no font this can read"),
		}
	}
}
fn once() {
	static DONE: OnceLock<()> = OnceLock::new();
	DONE.get_or_init(|| crate::omni::draw_art::images::enabled_mods().iter().for_each(|(_, folder)| load(&folder.join("fonts"))));
}

pub struct Run<'a> {
	pub face: &'a str,
	pub size: f32,
	pub align: Align,
	/// 0 = no limit; a longer line gets smaller, down to two thirds.
	pub max: f32,
	pub colour: Rgba,
	pub at: [f32; 2],
	pub text: &'a str,
}

/// One line as filled outlines, one shape per letter. False = there is no such face.
pub fn write(out: &mut Vec<Shape>, r: &Run) -> bool {
	once();
	let faces = FACES.lock().unwrap_or_else(|e| e.into_inner());
	let Some(f) = faces.iter().find(|f| f.name == r.face) else { return false };
	let mut pen = 0.;
	let mut last: Option<GlyphId> = None;
	let mut letters = Vec::new();
	for c in r.text.chars() {
		let id = f.font.glyph_id(c);
		pen += last.map_or(0., |l| f.font.kern_unscaled(l, id));
		letters.push((id, pen));
		pen += f.font.h_advance_unscaled(id);
		last = Some(id);
	}
	let mut k = r.size / f.em;
	if r.max > 0. && pen * k > r.max {
		k *= (r.max / (pen * k)).max(0.66);
	}
	let x = r.at[0] - pen * k * match r.align { Align::Left => 0., Align::Center => 0.5, Align::Right => 1. };
	let y = r.at[1] + (f.font.ascent_unscaled() + f.font.descent_unscaled()) * 0.5 * k;
	for (id, at) in letters {
		let Some(o) = f.font.outline(id) else { continue };
		let rings = rings(&o.curves, |p| [x + (at + p.x) * k, y - p.y * k]);
		if !rings.is_empty() {
			out.push(Shape::Fill { rings, top: r.colour, bottom: r.colour });
		}
	}
	true
}

fn rings(curves: &[OutlineCurve], place: impl Fn(Point) -> [f32; 2]) -> Vec<Vec<[f32; 2]>> {
	let mut out: Vec<Vec<[f32; 2]>> = Vec::new();
	let mut end: Option<Point> = None;
	for c in curves {
		let p: &[Point] = match c {
			OutlineCurve::Line(a, b) => &[*a, *b],
			OutlineCurve::Quad(a, b, c) => &[*a, *b, *c],
			OutlineCurve::Cubic(a, b, c, d) => &[*a, *b, *c, *d],
		};
		if end.is_none_or(|e| (e.x - p[0].x).abs() + (e.y - p[0].y).abs() > 0.01) {
			out.push(vec![place(p[0])]);
		}
		let steps = if p.len() == 2 { 1 } else { 6 };
		for s in 1..=steps {
			let t = s as f32 / steps as f32;
			let mut q = p.to_vec();
			while q.len() > 1 {
				q = q.windows(2).map(|w| Point { x: w[0].x + (w[1].x - w[0].x) * t, y: w[0].y + (w[1].y - w[0].y) * t }).collect();
			}
			out.last_mut().unwrap().push(place(q[0]));
		}
		end = p.last().copied();
	}
	out.retain(|r| r.len() > 2);
	out
}
