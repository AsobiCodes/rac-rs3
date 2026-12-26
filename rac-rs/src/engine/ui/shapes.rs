//! The line shapes of the UI: the four pad symbols drawn on the hint-bar button discs (the mockup's SVG paths) and the two list
//! chevrons. Each is a stroke of width 2 along a centre line, so the shape is a signed distance (`distance`) and the renderer
//! rasterises it once per pixel size into the glyph atlas (`raster`, anti-aliased by the exact distance), then draws it tinted like
//! a letter. The disc behind a symbol is an ordinary rounded rectangle. Geometry is in the mockup's view boxes: 24 x 24 for the
//! symbols, 14 x 14 for the chevrons.
use super::prim::Symbol;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Shape {
	Cross,
	Circle,
	Square,
	Triangle,
	ChevronLeft,
	ChevronRight,
	/// [HUD C] Solid signs of the slanted HUD: the bolt's hexagon ring, a contact's diamond and the heading arrow, each also with the
	/// wider outline that lies under it.
	Nut,
	Diamond,
	DiamondRim,
	Arrow,
	ArrowRim,
}

pub const ALL: [Shape; 11] = [Shape::Cross, Shape::Circle, Shape::Square, Shape::Triangle, Shape::ChevronLeft, Shape::ChevronRight, Shape::Nut, Shape::Diamond, Shape::DiamondRim, Shape::Arrow, Shape::ArrowRim];

/// Half of the stroke width, in view-box units.
const HALF: f32 = 1.0;

impl Shape {
	pub fn id(self) -> u32 {
		self as u32
	}

	pub fn from_id(id: u32) -> Option<Shape> {
		ALL.get(id as usize).copied()
	}

	pub fn of_symbol(s: Symbol) -> Shape {
		match s {
			Symbol::Cross => Shape::Cross,
			Symbol::Circle => Shape::Circle,
			Symbol::Square => Shape::Square,
			Symbol::Triangle => Shape::Triangle,
		}
	}

	/// Side of the view box the shape is drawn in.
	pub fn view_box(self) -> f32 {
		match self {
			Shape::ChevronLeft | Shape::ChevronRight => 14.0,
			Shape::Nut | Shape::Arrow | Shape::ArrowRim => 32.0,
			_ => 24.0,
		}
	}
}

fn seg(px: f32, py: f32, a: (f32, f32), b: (f32, f32)) -> f32 {
	let (dx, dy) = (b.0 - a.0, b.1 - a.1);
	let t = (((px - a.0) * dx + (py - a.1) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
	let (cx, cy) = (a.0 + dx * t - px, a.1 + dy * t - py);
	(cx * cx + cy * cy).sqrt()
}

/// Signed distance to a closed polygon.
fn poly(x: f32, y: f32, p: &[(f32, f32)]) -> f32 {
	let (mut d, mut inside) = (f32::MAX, false);
	for (i, &a) in p.iter().enumerate() {
		let b = p[(i + 1) % p.len()];
		d = d.min(seg(x, y, a, b));
		if (a.1 > y) != (b.1 > y) && x < (b.0 - a.0) * (y - a.1) / (b.1 - a.1) + a.0 {
			inside = !inside;
		}
	}
	if inside { -d } else { d }
}

const ARROW: [(f32, f32); 4] = [(16.0, 4.0), (27.0, 28.0), (16.0, 22.0), (5.0, 28.0)];

/// Signed distance (view-box units, negative inside the stroke) from `(x, y)` (view-box coordinates, origin top-left) to the shape.
pub fn distance(shape: Shape, x: f32, y: f32) -> f32 {
	let (dx, dy) = (x - 12.0, y - 12.0);
	match shape {
		// M8 8l8 8M16 8l-8 8, round caps
		Shape::Cross => seg(x, y, (8.0, 8.0), (16.0, 16.0)).min(seg(x, y, (16.0, 8.0), (8.0, 16.0))) - HALF,
		// circle r 4.8
		Shape::Circle => ((dx * dx + dy * dy).sqrt() - 4.8).abs() - HALF,
		// rect 7.6..16.4, sharp corners (the distance of the square, not the round one)
		Shape::Square => (dx.abs().max(dy.abs()) - 4.4).abs() - HALF,
		// M12 7.5 l4.8 8.5 H7.2 z, round joins
		Shape::Triangle => {
			let (a, b, c) = ((12.0, 7.5), (16.8, 16.0), (7.2, 16.0));
			seg(x, y, a, b).min(seg(x, y, b, c)).min(seg(x, y, c, a)) - HALF
		}
		Shape::Nut => {
			let p: [(f32, f32); 6] = std::array::from_fn(|i| {
				let (s, c) = (std::f32::consts::FRAC_PI_3 * i as f32).sin_cos();
				(16.0 + 12.0 * s, 16.0 - 12.0 * c)
			});
			poly(x, y, &p).abs() - 3.0
		}
		Shape::Diamond => (dx.abs() + dy.abs() - 8.0) * std::f32::consts::FRAC_1_SQRT_2,
		Shape::DiamondRim => (dx.abs() + dy.abs() - 8.0) * std::f32::consts::FRAC_1_SQRT_2 - 2.0,
		Shape::Arrow => poly(x, y, &ARROW),
		Shape::ArrowRim => poly(x, y, &ARROW) - 2.0,
		// M9 2L4 7l5 5 and M5 2l5 5-5 5, round caps and joins
		Shape::ChevronLeft => seg(x, y, (9.0, 2.0), (4.0, 7.0)).min(seg(x, y, (4.0, 7.0), (9.0, 12.0))) - HALF,
		Shape::ChevronRight => seg(x, y, (5.0, 2.0), (10.0, 7.0)).min(seg(x, y, (10.0, 7.0), (5.0, 12.0))) - HALF,
	}
}

/// Coverage bitmap (`px` x `px`, 0..255) of the shape scaled so its view box fills the bitmap, turned clockwise by `turn` full turns.
pub fn raster(shape: Shape, px: u32, turn: f32) -> Vec<u8> {
	let (sin, cos) = (turn * std::f32::consts::TAU).sin_cos();
	let c = shape.view_box() * 0.5;
	let px = px.max(1);
	let unit = shape.view_box() / px as f32;
	let mut out = Vec::with_capacity((px * px) as usize);
	for j in 0..px {
		for i in 0..px {
			let (x, y) = ((i as f32 + 0.5) * unit, (j as f32 + 0.5) * unit);
			let (x, y) = if turn == 0.0 { (x, y) } else { (c + (x - c) * cos + (y - c) * sin, c - (x - c) * sin + (y - c) * cos) };
			let d = distance(shape, x, y) / unit; // in output pixels
			out.push(((0.5 - d).clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
		}
	}
	out
}
