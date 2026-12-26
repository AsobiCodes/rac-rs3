//! Captured world effects without a weapon-class owner. Retain the game's
//! triangles and draw accents at their actual positions. No guessed target.
use super::Billboard;
use rac_engine::viewer::{
	gpu::layer_fx::{beam::BeamFilter, WorldTri},
	wfx::{
		feed::WfxPoint,
		look_arc, look_discharge as style, look_energy, look_unit,
		rows::{Src, WfxRow},
	},
};

const BOLT: u8 = 140;
const BEAM: u8 = 141;
const FLASH: u8 = 142;
const HIT: u8 = 143;
const SMALL: u8 = 144;
const LARGE: u8 = 145;
const MAX: usize = 64;

// The measured billboard classes below have diameters 0.16 / 0.29 / 0.62.
// Unowned effects never borrow the player's weapon radius.
pub(crate) fn volume(tag: u8) -> f32 {
    match tag {
        SMALL => 0.08, BOLT => 0.145, LARGE => 0.31,
        BEAM => 0.16, HIT => 0.42, _ => 0.32,
    }
}
fn bolt_tag(tag: u8) -> bool {
	matches!(tag, BOLT | SMALL | LARGE)
}
type V = [f32; 3];

pub(crate) fn rows(out: &mut Vec<WfxRow>) {
	let t = look_arc::ArcTint { core: [1.; 3], glow: [1.; 3], spark: [1.; 3] };
	let carrier = look_arc::plasma_bolt("wfx_free", "Free bolt", t);
	let bolt = style::flight(carrier, 0.29, 3.1, 0.87, 3);
	let small = style::flight(look_unit::tracer("wfx_round", "Fast round", style::WHITE), 0.16, 2.1, 0.64, 3);
	let large = style::flight(carrier, 0.62, 4.6, 1.22, 5);
	let beam = style::source(look_energy::beam("wfx_ray", "Energy ray", style::WHITE));
	let flash = style::source(look_unit::muzzle("wfx_free_flash", "Launch", style::WHITE));
	let hit = style::source(look_energy::hit_scaled("wfx_free_hit", "Contact", style::WHITE, 0.42));
	for (tag, look) in [(SMALL, small), (LARGE, large), (BOLT, bolt), (BEAM, beam), (FLASH, flash), (HIT, hit)] {
		out.push(WfxRow { src: Src::Point(tag), look, hide: false });
	}
}
fn d2(a: V, b: V) -> f32 {
	(0..3).map(|k| (a[k] - b[k]).powi(2)).sum()
}
fn valid(v: V) -> bool {
	v.iter().all(|x| x.is_finite() && x.abs() < 16384.)
}

fn colour(t: &WorldTri) -> Option<V> {
	if !t.effect || !t.additive || t.zwrite || t.replace || !t.depth {
		return None;
	}
	let c = t.col.iter().max_by(|a, b| a[3].total_cmp(&b[3]))?;
	if c[3] < 0.09 {
		return None;
	}
	// Incorporate the texture's centre when the vertex colour is white.
	let tex = t.tex.rgba.get((t.tex.h / 2) * t.tex.w + t.tex.w / 2)?;
	let rgb: V = std::array::from_fn(|k| c[k] * (0.14 + 0.86 * f32::from(tex[k]) / 255.));
	let peak = rgb.iter().copied().fold(0., f32::max);
	if !valid(rgb) || peak < 0.18 || rgb.iter().all(|&x| x > peak * 0.88) {
		return None;
	}
	Some(rgb.map(|x| (x / peak).clamp(0.015, 1.)))
}

#[derive(Default)]
pub(super) struct Layers {
	beams: BeamFilter,
	ids: Vec<u32>,
	motion: Vec<Option<V>>,
	next_motion: Vec<Option<V>>,
	next: Vec<u32>,
	serial: u32,
	pub points: Vec<WfxPoint>,
	spare: Vec<WfxPoint>,
	shown: Vec<WfxPoint>,
}
impl Layers {
	pub(super) fn display(&mut self, fraction: Option<f32>) -> &[WfxPoint] {
		let Some(t) = fraction.filter(|t| (0.0..1.0).contains(t) && rac_engine::viewer::pace::presentation_fixes()) else { return &self.points };
		let lerp = |a: V, b: V| std::array::from_fn(|k| a[k] + t * (b[k] - a[k]));
		self.shown.clear();
		for &p in &self.points {
			let mut q = p;
			if bolt_tag(p.tag) || p.tag == BEAM {
				if let Some(a) = self.spare.iter().find(|a| a.tag == p.tag && a.id == p.id) {
					q.pos = lerp(a.pos, p.pos);
					q.to = a.to.zip(p.to).map(|(x, y)| lerp(x, y)).or(p.to);
				} else if bolt_tag(p.tag) {
					if let Some(x) = p.to { q.pos = lerp(x, p.pos); }
				}
			}
			self.shown.push(q);
		}
		&self.shown
	}

	pub fn update(
		&mut self,
		tris: &[WorldTri],
		boards: &[Option<Billboard>],
		prior: &[Option<Billboard>],
		pairs: &[Option<usize>],
		eye: V,
		reset: bool,
		carriers: &[crate::fx_carriers::Carrier],
	) {
		let mut old_points = std::mem::take(&mut self.spare);
		std::mem::swap(&mut self.points, &mut old_points);
		self.points.clear();
		self.next.clear();
		self.next.resize(tris.len(), 0);
		self.next_motion.clear();
		self.next_motion.resize(tris.len(), None);
		if reset {
			self.ids.clear();
			self.motion.clear();
		}
		let mut ranked = Vec::new();
		let mut flashes = Vec::new();
		for (i, t) in tris.iter().enumerate() {
			let Some(rgb) = colour(t) else { continue };
			let old = pairs.get(i).copied().flatten();
			let (tag, head, tail) = if let Some(b) = boards[i] {
				if i > 0 && boards[i - 1].is_some_and(|x| x.centre == b.centre) {
					continue;
				}
				let Some(prev) = old.and_then(|j| prior.get(j)).copied().flatten() else {
					if !reset && flashes.len() < 96 && t.col[0][3] > 0.3 && valid(b.centre) {
						flashes.push((b.centre, rgb));
					}
					continue;
				};
				// A coherent bolt keeps its footprint. Growing fire and
				// shrinking embers must not be reinterpreted as launches.
				let old_r = prev.xy.iter().map(|p| p[0] * p[0] + p[1] * p[1]).fold(0., f32::max);
				let r = b.xy.iter().map(|p| p[0] * p[0] + p[1] * p[1]).fold(0., f32::max);
				if !(0.6 * old_r..1.65 * old_r).contains(&r)
					|| !(0.0016..1.0).contains(&r)
					|| !(0.0225..4.01).contains(&d2(prev.centre, b.centre))
				{
					continue;
				}
				// The glow of a weapon or a body that itself moves: no round.
				if crate::fx_carriers::rides(carriers, prev.centre, b.centre) {
					continue;
				}
				(
					if r < 0.015 {
						SMALL
					} else if r > 0.16 {
						LARGE
					} else {
						BOLT
					},
					b.centre,
					prev.centre,
				)
			} else {
				let Some((a, b)) = self.beams.span(t) else { continue };
				// Reject isolated slivers from meshes. A program ribbon is
				// paired with another triangle of the same texture.
				let linked =
					|q: &WorldTri| q.id == t.id && q.additive && q.effect && q.pos.iter().filter(|x| t.pos.contains(x)).count() >= 2;
				if !tris.get(i + 1).is_some_and(linked) && !(i > 0 && linked(&tris[i - 1])) {
					continue;
				}
				if i > 0
					&& tris[i - 1].id == t.id
					&& tris[i - 1].pos.iter().filter(|x| t.pos.contains(x)).count() >= 2
					&& self.next[i - 1] != 0
				{
					continue;
				}
				(BEAM, b, a)
			};
			if bolt_tag(tag) {
				// A moving aura, footfall or wheel glint is not enough to launch
				// a volley. Require a second step with a consistent heading.
				let v: V = std::array::from_fn(|k| head[k] - tail[k]);
				self.next_motion[i] = Some(v);
				let Some(u) = old.and_then(|j| self.motion.get(j)).copied().flatten() else { continue };
				let a = d2(u, [0.; 3]);
				let b = d2(v, [0.; 3]);
				let along = (0..3).map(|k| u[k] * v[k]).sum::<f32>();
				if !(0.3 * a..3.2 * a).contains(&b) || along < 0.76 * (a * b).sqrt() {
					continue;
				}
			}
			let old_id = old.and_then(|j| self.ids.get(j)).copied().unwrap_or(0);
			let id = if old_id != 0 {
				old_id
			} else {
				self.serial = self.serial.wrapping_add(1).max(1);
				self.serial
			};
			self.next[i] = id;
			let score = t.col[0][3].min(1.0) / (1. + d2(head, eye).min(d2(tail, eye)) * 0.0025);
			ranked.push((score, WfxPoint { tag, id, pos: head, to: Some(tail), rgb: Some(rgb), normal: None }, old_id == 0));
		}
		std::mem::swap(&mut self.ids, &mut self.next);
		std::mem::swap(&mut self.motion, &mut self.next_motion);
		ranked.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
		// A fresh PAL burst close to a retired flying source confirms a hit.
		for p in old_points.iter().filter(|p| bolt_tag(p.tag)) {
			if reset || ranked.iter().any(|q| q.1.id == p.id) {
				continue;
			}
			if let Some(&(pos, rgb)) = flashes.iter().find(|f| d2(f.0, p.pos) < 0.64) {
				if !self.points.iter().any(|q: &WfxPoint| d2(q.pos, pos) < 0.16) {
					self.points.push(WfxPoint { tag: HIT, pos, rgb: Some(rgb), to: None, ..*p });
					if self.points.len() >= 12 {
						break;
					}
				}
			}
		}
		if reset || !rac_engine::viewer::pace::presentation_fixes() { old_points.clear(); }
		self.spare = old_points;
		let mut count = 0;
		for (_, p, new) in ranked {
			if count >= MAX {
				break;
			}
			let a = p.to.unwrap();
			if self.points.iter().any(|q| q.tag == p.tag && d2(q.pos, p.pos) < 0.14 && q.to.is_some_and(|b| d2(a, b) < 0.14)) {
				continue;
			}
			count += 1;
			self.points.push(p);
			// Tracking a new streak is not evidence that a muzzle fired.
			if new && !reset && flashes.iter().any(|f| d2(a, f.0) < 0.49)
				&& !self.points.iter().any(|q| q.tag == FLASH && d2(a, q.pos) < 0.49) {
				self.points.push(WfxPoint { tag: FLASH, pos: a, to: None, ..p });
			}
			// Use only a captured flash at an endpoint, never a made-up hit
			// halfway along a chain of beam segments.
			if p.tag == BEAM && new && !reset && flashes.iter().any(|f| d2(p.pos, f.0) < 0.5) {
				self.points.push(WfxPoint { tag: HIT, to: None, ..p });
			}
		}
	}
}
