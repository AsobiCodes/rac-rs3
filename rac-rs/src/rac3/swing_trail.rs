//! The trail behind the wrench. [C, map 13 0x330a20, the same function on every map] The game draws a swing as a ready made half ring round
//! Ratchet (three for the combo, one for the overhead hit) and slides one picture along it, CLAMP on, in the time of the swing; the ring's
//! pieces are straight, the picture is a thin bright line: a white polyline beside the wrench. Here the wrench itself (class 0x47, there only
//! while it is out; two of them under the Inferno upgrade) leaves the band (engine viewer/swing_ribbon.rs) wherever its head swings fast as
//! seen from Ratchet: every combo hit, the spin, the overhead hit, the throw. The game's half ring leaves the native layers.
//! The band's colour is that of the game's picture for the wrench in use. RAC_TUNE swing_trail (1 = our band, 2 = no band and no half ring).
use rac_engine::gsfull::layer_tris::LayerTri;
use rac_engine::viewer::gpu::layer_fx::WorldTri;
use rac_engine::viewer::swing_ribbon::{Head, Swing};
use std::collections::HashMap;

type V = [f32; 3];
const WRENCH: u16 = 0x47;
/// Speed of the head as seen from Ratchet, metres a field: below no band, from the second on the whole one. Running moves it about 0.06.
const SLOW: f32 = 0.3;
const FAST: f32 = 0.65;
/// Fields the pictures of the game's half ring stay known after they were last seen sliding.
const KNOWN: u64 = 30;

#[derive(Default)]
pub struct Trails {
	swings: HashMap<u32, Swing>,
	/// The head as seen from Ratchet in the field before.
	seen: HashMap<u32, (u64, V)>,
	field: u64,
	colour: Option<V>,
	/// The game's pictures of the half ring and the field they were last seen sliding in.
	pictures: Vec<(u64, u64)>,
	list: Vec<WorldTri>,
}

pub fn on() -> bool {
	rac_engine::devtune::f32("swing_trail", 2.) > 0.5
}

/// Our own band is drawn; 2 (the default) = only the game's half ring is taken out: the band still lies beside the head.
fn band() -> bool {
	rac_engine::devtune::f32("swing_trail", 2.) < 1.5
}

fn dot(a: V, b: V) -> f32 {
	a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The wrench's head from its skinned points: (middle, middle to outer end, thickness). The swing is in the joints, not in the place of the
/// model, so nothing is known about its origin: the head is the broader end of the tool's own long axis.
fn head(points: &[V]) -> Option<(V, V, f32)> {
	if points.len() < 4 {
		return None;
	}
	let n = points.len() as f32;
	let mid: V = std::array::from_fn(|k| points.iter().map(|p| p[k]).sum::<f32>() / n);
	let from: Vec<V> = points.iter().map(|p| std::array::from_fn(|k| p[k] - mid[k])).collect();
	// The long axis: the direction the points spread most in, found by turning towards it.
	let mut axis = *from.iter().max_by(|a, b| dot(**a, **a).total_cmp(&dot(**b, **b)))?;
	for _ in 0..24 {
		let mut next = [0f32; 3];
		for d in &from {
			let k = dot(*d, axis);
			(0..3).for_each(|i| next[i] += d[i] * k);
		}
		let l = dot(next, next).sqrt();
		if !(l > 1e-12) {
			return None;
		}
		axis = next.map(|x| x / l);
	}
	let along: Vec<f32> = from.iter().map(|d| dot(*d, axis)).collect();
	let (lo, hi) = along.iter().fold((f32::MAX, f32::MIN), |(a, b), x| (a.min(*x), b.max(*x)));
	let long = hi - lo;
	if !(long > 1e-6) {
		return None;
	}
	let side = |i: usize| (dot(from[i], from[i]) - along[i] * along[i]).max(0.).sqrt();
	let broad = |keep: &dyn Fn(f32) -> bool| (0..from.len()).filter(|&i| keep(along[i])).map(side).fold(0f32, f32::max);
	let (top, foot) = (broad(&|x| x > hi - 0.3 * long), broad(&|x| x < lo + 0.3 * long));
	let (end, way, thick) = if top >= foot { (hi, 1., top) } else { (lo, -1., foot) };
	let half = 0.15 * long;
	Some((std::array::from_fn(|k| mid[k] + axis[k] * (end - way * half)), axis.map(|x| x * way * half), 0.7 * thick))
}

/// The light of a picture: its colours, the strong and bright ones first, at full brightness.
fn light(t: &rac_formats::level::Texture) -> Option<V> {
	let (mut sum, mut all) = ([0f32; 3], 0f32);
	for p in &t.rgba {
		let c: V = std::array::from_fn(|k| p[k] as f32 / 255.);
		let (hi, lo) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
		let w = p[3] as f32 / 255. * hi * (0.05 + hi - lo);
		(0..3).for_each(|k| sum[k] += c[k] * w);
		all += w;
	}
	let top = sum.iter().copied().fold(0., f32::max);
	(all > 0. && top > 0.).then(|| sum.map(|x| x / top))
}

impl Trails {
	/// Takes the game's half ring out of a field's layers, while a wrench is out.
	pub fn hide(&mut self, field: u64, tris: &mut Vec<LayerTri>) {
		self.pictures.retain(|p| field >= p.1 && field - p.1 <= KNOWN);
		if !on() || self.swings.is_empty() {
			return;
		}
		for t in tris.iter().filter(|t| t.slid && t.world.is_none()) {
			match self.pictures.iter_mut().find(|p| p.0 == t.id) {
				Some(p) => p.1 = field,
				None => {
					self.pictures.push((t.id, field));
					self.colour = light(&t.tex).or(self.colour);
					if crate::weapon_fx::log_on() {
						eprintln!("rac3: swing: the game's picture {:016x} {}x{}, light {:?}, add {}", t.id, t.tex.w, t.tex.h, self.colour, t.additive);
					}
				}
			}
		}
		if !self.pictures.is_empty() {
			tris.retain(|t| t.world.is_some() || !self.pictures.iter().any(|p| p.0 == t.id));
		}
	}

	/// The wrenches of every field up to `field` that was not read yet.
	pub fn follow(&mut self, sh: &crate::shared::Shared, field: u64) {
		if !on() || field < self.field || field - self.field > 8 {
			self.swings.clear();
			self.seen.clear();
			self.field = field.saturating_sub(1);
		}
		if !on() {
			return;
		}
		let (lists, classes) = {
			let Ok(s) = sh.native.lock() else { return };
			let l: Vec<_> = s.mobies.iter().filter(|(f, _)| *f > self.field && *f <= field).cloned().collect();
			if !l.iter().any(|(_, l)| l.iter().any(|m| m.retail_id == WRENCH)) {
				(l, Vec::new())
			} else {
				(l, s.moby_classes.clone())
			}
		};
		for (f, list) in &lists {
			self.field = self.field.max(*f);
			let Some(hero) = list.iter().filter(|m| m.addr != 0 && m.class == m.hdr).min_by_key(|m| m.addr) else { continue };
			for m in list.iter().filter(|m| m.retail_id == WRENCH && m.class == m.hdr && m.alpha > 8) {
				let Some(class) = classes.iter().find(|c| c.hdr == m.hdr).map(|c| &c.class) else { continue };
				let k = m.scale / class.scale.max(1e-6);
				let points = m.pose.as_ref().map(|p| rac_formats::anim::skin(class, p).0);
				let Some((mid, reach, thick)) = head(points.as_deref().unwrap_or(&class.mesh.positions)) else { continue };
				let turn = |p: V| -> V { std::array::from_fn(|j| (0..3).map(|i| p[i] * k * m.rows[i][j]).sum()) };
				let at: V = { let p = turn(mid); std::array::from_fn(|j| m.pos[j] + p[j]) };
				let from: V = { let d: V = std::array::from_fn(|j| at[j] - hero.pos[j]); hero.rows.map(|r| dot(d, r) / dot(r, r).max(1e-9).sqrt()) };
				let speed = match self.seen.insert(m.addr, (*f, from)) {
					Some((g, p)) if *f > g && f - g <= 2 => (0..3).map(|j| (from[j] - p[j]).powi(2)).sum::<f32>().sqrt() / (f - g) as f32,
					_ => 0.,
				};
				let x = ((speed - SLOW) / (FAST - SLOW)).clamp(0., 1.);
				let power = x * x * (3. - 2. * x);
				let head = Head { at, reach: turn(reach), thick: thick * k, power };
				if crate::weapon_fx::log_on() {
					eprintln!("rac3: swing {f} {:x} speed {speed:.3} power {power:.2} head {at:.2?} reach {:.2?} thick {:.2}", m.addr, head.reach, head.thick);
				}
				self.swings.entry(m.addr).or_default().push(*f, head);
			}
		}
		let now = self.field;
		self.swings.retain(|_, s| s.last().is_some_and(|(f, _)| now - f <= 12));
		self.seen.retain(|_, s| now - s.0 <= 12);
	}

	/// The bands for a picture `fraction` of the way from the field before the newest to the newest (None = the newest).
	pub fn at(&mut self, eye: Option<V>, fraction: Option<f32>) -> &[WorldTri] {
		self.list.clear();
		if let Some(eye) = eye.filter(|_| on() && band()) {
			let now = self.field as f64 - 1. + fraction.unwrap_or(1.).clamp(0., 1.) as f64;
			let fire = crate::fire_puffs::burning();
			for s in self.swings.values() {
				s.tris(now, eye, self.colour.unwrap_or([1., 0.72, 0.42]), fire, &mut self.list);
			}
		}
		&self.list
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_head_is_the_far_end() {
		let mut p: Vec<V> = (0..20).map(|i| [0., 0., i as f32 * 0.05 - 0.2]).collect();
		p.extend([[0.2, 0., 1.], [-0.2, 0., 1.], [0.2, 0., 1.3], [-0.2, 0., 1.3]]);
		let (mid, reach, thick) = head(&p).unwrap();
		assert!(mid[0].abs() < 0.05 && mid[2] > 0.9 && mid[2] < 1.2);
		assert!(reach[2] > 0.1 && thick > 0.1 && thick < 0.3);
		// Moved and turned over, the head stays the head and as thick as it was.
		let q: Vec<V> = p.iter().map(|p| [3. - p[2], p[0] - 5., p[1]]).collect();
		let (m, r, t) = head(&q).unwrap();
		assert!((m[0] - (3. - mid[2])).abs() < 0.01 && r[0] < -0.1 && (t - thick).abs() < 0.01);
	}
}
