//! [PC] The energy barriers of the levels for the engine's `viewer/energyfield.rs`: which objects are one, where they stand and how far
//! they are open, read from the game's memory each field; and the game's own triangles of them, which go out only where ours stand.
//! Two kinds [C, disassembly of maps 12 and 23]:
//! * the generic field (classes 0x1a77, 0x1cf7): a slab. Own data at record + 0x68: +0 number of its box, +4 strength 0..1, +0x1c colour
//!   bytes, +0x1f = not drawn. The box is a matrix (three half axes, middle) in a table whose address the class's draw function loads.
//! * the shield of the battlefields (class 0x1e6f): a stretched ball. +0x4c largest radius, +0x5c strength while it opens or closes;
//!   its half axes are the record's rows times that radius. Its colour stands in the level's constants.
//! And the rings round the hanging gadget targets [C, disassembly of map 13, the same on 3 5 9 10 16 17 18 19 22 28; colour 80084010 (A B G R)
//! in the code of all]: class 0x323 (0x2ffe08, draw 0x3000d0) sends them out of both sides along its second row, half a ball 2.5 m long and
//! 1 m wide each; class 0x2f6 (draw 0x300280) over a ball of 1 m [gp - 0x57c]. The routine (0x3ee020) lays 5 / 10 bands of a page over
//! it; the game leaves them out over 64 m.
//! And the flying disc of the robot singer [C, disassembly of map 21]: class 0x1c6c (update 0x3b1328, thrown by class 0x1bc5 at 0x3a8e5c)
//! draws (0x3b1690) one flat square, corners 2 m from its middle, turned by the angle at own data + 0x24, colour ff20af (B G R), and its last three
//! places paler. Own data: +0x10 the way of one field (0.4 m), +0x30 its age (gone at 251). It turns to its goal by 0.3 degrees a field.

use crate::addrs_moby::{self as am, Table};
use crate::fx_motion::Billboard;
use rac_engine::prims::WorldQuad;
use rac_engine::viewer::energyfield::{self, Field, Shape};
use rac_engine::viewer::gpu::layer_fx::WorldTri;
use std::sync::Mutex;

type V = [f32; 3];
const SLAB: [u16; 2] = [0x1a77, 0x1cf7];
const SHIELD: u16 = 0x1e6f;
const TARGET: u16 = 0x323;
const HOLD: u16 = 0x2f6;
/// The thrown disc: class, radius of ours (m; its cutting edge at 0.8), fields it lives.
pub(crate) const DISC: u16 = 0x1c6c;
pub(crate) const DISC_R: f32 = 2.2;
const DISC_LIFE: f32 = 251.0;
pub(crate) const DISC_RGB: V = [0.62, 0.10, 1.0];
const RINGS_RGB: V = [0.20, 1.0, 0.16];
const FEET: u32 = 0x1a_4c60;
const PVARS: u32 = 0x68;
const UPDATE: u32 = 0x64;
/// The shield's two shells are 7f280800 and 7f201810 (A B G R) [C, map 12]: a deep blue violet.
const SHIELD_RGB: V = [0.17, 0.22, 1.0];

struct State {
	level: u32,
	/// Update function of a slab class -> the address of its box table's pointer (None: not found).
	tables: Vec<(u32, Option<u32>)>,
	now: Vec<Field>,
	/// The way of a thrown disc in this field.
	ways: Vec<(u32, V)>,
}
static STATE: Mutex<State> = Mutex::new(State { level: u32::MAX, tables: Vec::new(), now: Vec::new(), ways: Vec::new() });

fn u32_at(ram: &[u8], a: u32) -> Option<u32> {
	let a = (a & 0x01ff_ffff) as usize;
	Some(u32::from_le_bytes(ram.get(a..a + 4)?.try_into().ok()?))
}

fn f32_at(ram: &[u8], a: u32) -> Option<f32> {
	u32_at(ram, a).map(f32::from_bits).filter(|v| v.is_finite() && v.abs() < 1e5)
}

fn v3(ram: &[u8], a: u32) -> Option<V> {
	Some([f32_at(ram, a)?, f32_at(ram, a + 4)?, f32_at(ram, a + 8)?])
}

/// upper half + sign-extended lower half of a lui / addiu (or lw) pair.
fn pair(hi: u32, lo: u32) -> u32 {
	((hi & 0xffff) << 16).wrapping_add((lo as u16 as i16 as i32) as u32)
}

/// The address the class's draw function loads its box table from. The update function hands the draw function over by
/// `lui a0; move a1, zero-page; jal; addiu a0, a0`, and the first `lui r; lw r, (r)` in it is the table.
fn table_word(ram: &[u8], update: u32) -> Option<u32> {
	for a in (update..update + 0x900).step_by(4) {
		let (w0, w2, w3) = (u32_at(ram, a)?, u32_at(ram, a + 8)?, u32_at(ram, a + 12)?);
		if w0 >> 16 != 0x3c04 || w2 >> 26 != 3 || w3 >> 16 != 0x2484 {
			continue;
		}
		let draw = pair(w0, w3);
		for b in (draw..draw + 0x60).step_by(4) {
			let (w, x) = (u32_at(ram, b)?, u32_at(ram, b + 4)?);
			let r = w >> 16 & 31;
			if w >> 26 == 15 && x >> 26 == 0x23 && x >> 21 & 31 == r && x >> 16 & 31 == r {
				return Some(pair(w, x));
			}
		}
	}
	None
}

/// Thin axis first; a flat ball is a round sheet, a full one a dome.
fn placed(id: u32, square: bool, centre: V, mut axes: [V; 3], rgb: V, strength: f32) -> Option<Field> {
	let len = |a: &V| (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
	let thin = (0..3).min_by(|&a, &b| len(&axes[a]).total_cmp(&len(&axes[b])))?;
	axes.swap(0, thin);
	let (t, x, y) = (len(&axes[0]), len(&axes[1]), len(&axes[2]));
	if !(t > 1e-3 && x > 0.05 && x < 200.0 && y > 0.05 && y < 200.0) {
		return None;
	}
	let shape = match square {
		true => Shape::Square,
		false if t < 0.35 * x.min(y) => Shape::Round,
		false => Shape::Dome,
	};
	Some(Field { id, shape, centre, axes, rgb, strength: strength.clamp(0.0, 1.0) })
}

fn slab(ram: &[u8], r: u32, word: u32) -> Option<Field> {
	let pv = u32_at(ram, r + PVARS).filter(|&p| p != 0)?;
	if u32_at(ram, pv + 0x1c)? >> 24 != 0 {
		return None;
	}
	let number = u32_at(ram, pv).filter(|&n| n < 4096)?;
	let m = u32_at(ram, word).filter(|&t| t != 0)? + 128 * number;
	let axes = [v3(ram, m)?, v3(ram, m + 16)?, v3(ram, m + 32)?];
	let c = u32_at(ram, pv + 0x1c)?.to_le_bytes();
	placed(r, true, v3(ram, m + 48)?, axes, [c[0], c[1], c[2]].map(|b| (f32::from(b) / 128.0).min(1.0)), f32_at(ram, pv + 4)?)
}

fn shield(ram: &[u8], r: u32) -> Option<Field> {
	let pv = u32_at(ram, r + PVARS).filter(|&p| p != 0)?;
	let big = f32_at(ram, pv + 0x4c)?;
	let axes = am::rows(ram, r)?.map(|row| row.map(|x| x * big));
	let strength = match *ram.get((r + am::SLOT) as usize)? {
		4 => 1.0,
		2 | 3 => f32_at(ram, pv + 0x5c)?,
		_ => return None,
	};
	placed(r, false, am::position(ram, r)?, axes, SHIELD_RGB, strength)
}

/// The rings of a hanging target: two horns or one shell.
fn rings(ram: &[u8], r: u32, id: u16) -> Option<[Option<Field>; 2]> {
	let at = am::position(ram, r)?;
	let feet = v3(ram, FEET)?;
	let far = (0..3).map(|k| (at[k] - feet[k]).powi(2)).sum::<f32>().sqrt();
	let strength = ((64.0 - far) / 8.0).clamp(0.0, 1.0);
	let [x, y, z] = am::rows(ram, r)?;
	let one = |n: u32, shape, y: V| Field { id: r + n, shape, centre: at, axes: [y, x, z], rgb: RINGS_RGB, strength };
	if strength <= 0.0 {
		return None;
	}
	Some(match id {
		HOLD => [Some(one(0, Shape::Shell, y)), None],
		_ => [Some(one(0, Shape::Horn, y.map(|v| v * 2.5))), Some(one(1, Shape::Horn, y.map(|v| v * -2.5)))],
	})
}

/// `RAC_TUNE energy_blade=1`: the thrown disc is ours.
pub(crate) fn disc_on() -> bool {
	rac_engine::devtune::f32("energy_blade", 1.0) > 0.5
}

/// A thrown disc: place, way of one field, how far it is there (it grows in at its birth and dies away at its end), age in fields.
pub(crate) fn disc(ram: &[u8], r: u32) -> Option<(V, V, f32, u32)> {
	let pv = u32_at(ram, r + PVARS).filter(|&p| p != 0)?;
	let age = u32_at(ram, pv + 0x30).filter(|a| *a < 400)?;
	let strength = ((age as f32 + 1.0) / 6.0).min((DISC_LIFE - age as f32) / 10.0).clamp(0.0, 1.0);
	Some((am::position(ram, r)?, v3(ram, pv + 0x10)?, strength, age))
}

/// The barriers of this field (scene.rs, game thread).
pub fn observe(level: u32, ram: &[u8], table: Table) {
	let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
	if s.level != level {
		(s.level, s.tables) = (level, Vec::new());
	}
	s.now.clear();
	s.ways.clear();
	let discs = disc_on();
	let targets = rac_engine::devtune::f32("target_rings", 1.0) > 0.5;
	for r in table.records() {
		let Some(id) = am::class_id(ram, r).filter(|i| *i == SHIELD || targets && matches!(*i, TARGET | HOLD) || discs && *i == DISC || SLAB.contains(i)) else { continue };
		if !am::live_record(ram, r, 0) {
			continue;
		}
		if id == TARGET || id == HOLD {
			s.now.extend(rings(ram, r, id).into_iter().flatten().flatten());
			continue;
		}
		if id == DISC {
			let Some((centre, way, strength, _)) = disc(ram, r) else { continue };
			s.ways.push((r, way));
			s.now.push(Field { id: r, shape: Shape::Blade, centre, axes: [[0.0, 0.0, 0.1], [DISC_R, 0.0, 0.0], [0.0, DISC_R, 0.0]], rgb: DISC_RGB, strength });
			continue;
		}
		let f = if id == SHIELD {
			shield(ram, r)
		} else {
			let update = u32_at(ram, r + UPDATE).unwrap_or(0) & 0x01ff_ffff;
			let word = match s.tables.iter().find(|t| t.0 == update) {
				Some(t) => t.1,
				None => {
					let w = table_word(ram, update);
					s.tables.push((update, w));
					w
				}
			};
			word.and_then(|w| slab(ram, r, w))
		};
		s.now.extend(f);
	}
}

/// Every redraw (ground.rs `frame`, after the water): the engine gets this field's barriers.
pub fn frame(level: u32) {
	let s = STATE.lock().unwrap_or_else(|e| e.into_inner());
	match crate::smooth::fraction().filter(|t| (0.0..1.0).contains(t)) {
		// Between two fields of the game a flying thing stands between its two places.
		Some(t) if s.level == level && !s.ways.is_empty() => {
			let mut list = s.now.clone();
			for f in &mut list {
				if let Some((_, way)) = s.ways.iter().find(|w| w.0 == f.id) {
					f.centre = std::array::from_fn(|k| f.centre[k] - way[k] * (1.0 - t));
				}
			}
			energyfield::set(&list);
		}
		_ => energyfield::set(if s.level == level { &s.now } else { &[] }),
	}
	static LOG: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	static LAST: Mutex<Vec<Field>> = Mutex::new(Vec::new());
	if *LOG.get_or_init(|| std::env::var_os("RAC3_BARRIERLOG").is_some()) {
		let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
		if *last != s.now {
			last.clone_from(&s.now);
			s.now.iter().for_each(|f| eprintln!("[barrier] {f:.2?}"));
		}
	}
}

/// `p` lies on the skin of `f`, as exactly as the captured places are (up to 0.2 m nearer to the eye).
fn on_skin(f: &Field, p: V) -> bool {
	let l = f.local(p);
	let free: V = std::array::from_fn(|k| 0.3 / f.half(k).max(0.05));
	match f.shape {
		// The bands lie on chords of the half ball, up to 0.13 m inside it.
		Shape::Horn => {
			let (t, r) = (l[0], (l[1] * l[1] + l[2] * l[2]).sqrt());
			let want = (1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(2)).sqrt();
			(-0.06..1.06).contains(&t) && (r - want).abs() < 0.16 || t.abs() < 0.06 && r < 0.4
		}
		// The square and its paler older places, 1.2 m behind it at most, and the field or two the layers are late.
		Shape::Blade => (p[2] - f.centre[2]).abs() < 0.12 && (l[1] * l[1] + l[2] * l[2]).sqrt() * f.half(1) < 4.2,
		Shape::Square => (0..3).all(|k| l[k].abs() < 1.0 + free[k]),
		_ => {
			let r = |k: V| (0..3).map(|i| (l[i] * k[i]).powi(2)).sum::<f32>();
			let wide: V = std::array::from_fn(|k| 1.0 / (1.0 + free[k]));
			let tight: V = std::array::from_fn(|k| 1.0 / (1.0 - free[k].min(0.6)));
			r(wide) < 1.0 && r(tight) > 1.0
		}
	}
}

fn ours() -> Vec<Field> {
	if !energyfield::will_draw() {
		return Vec::new();
	}
	STATE.lock().unwrap_or_else(|e| e.into_inner()).now.iter().filter(|f| f.strength > 0.0).copied().collect()
}

/// The game's own barrier out of the water program's quads (water.rs `field`).
pub fn quads(list: &mut Vec<WorldQuad>) {
	let ours = ours();
	if !ours.is_empty() {
		list.retain(|q| !ours.iter().any(|f| q.pos.iter().all(|p| on_skin(f, *p))));
	}
}

/// The same for a field's captured layers (orb_layers.rs, three parallel lists).
pub fn filter<S>(w: &mut Vec<WorldTri>, boards: &mut Vec<Option<Billboard>>, sources: &mut Vec<S>) {
	let ours = ours();
	if ours.is_empty() || boards.len() != w.len() || sources.len() != w.len() {
		return;
	}
	let keep: Vec<bool> = w.iter().zip(boards.iter()).map(|(t, b)| !(t.additive && b.is_none() && ours.iter().any(|f| t.pos.iter().all(|p| on_skin(f, *p))))).collect();
	if keep.iter().all(|k| *k) {
		return;
	}
	let (mut a, mut b, mut c) = (keep.iter(), keep.iter(), keep.iter());
	w.retain(|_| *a.next().unwrap());
	boards.retain(|_| *b.next().unwrap());
	sources.retain(|_| *c.next().unwrap());
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn only_the_skin_of_the_shield_goes_out() {
		let f = placed(1, false, [0.0; 3], [[0.0, 1.0, 0.0], [8.0, 0.0, 0.0], [0.0, 0.0, 15.0]], SHIELD_RGB, 1.0).unwrap();
		assert_eq!(f.shape, Shape::Round);
		assert!(on_skin(&f, [0.0, 1.0, 0.0]) && on_skin(&f, [8.0, 0.0, 0.0]) && on_skin(&f, [0.0, 0.0, -15.0]));
		assert!(!on_skin(&f, [0.0, 3.0, 0.0]) && !on_skin(&f, [0.0, 0.0, 0.0]));
	}
}
