//! [PC] The game's own water particles (splash, drops, bubbles, rings of the pool, fx_pool.rs). While the engine throws its own water
//! (viewer/waterspray.rs) their pictures leave the layers; the game's particles themselves live on untouched.
//! Find-out: `RAC3_WATERLOG=1` = every particle born within 6 m of the hero while water is near him, and the pictures round him;
//! `RAC3_WATERKINDS=22,23` (hex) = other kinds than `KINDS` for one run.
use crate::addrs::u32_at;
use crate::fx_motion::Billboard;
use rac_engine::viewer::gpu::layer_fx::WorldTri;
use std::sync::{Mutex, OnceLock};

type V = [f32; 3];

/// Pool types of the game's water pictures.
const KINDS: &[u8] = &[0x23, 0x2d, 0x2e];

const RING: u8 = 0x2d;

/// The splash of a dive: white spikes on the water, spawned by the hero's entry (R&C1's 0x2ff098 has the same class).
const SPLASH: u16 = 0x307;

/// The game's bubble (22): place, way (m a field, bytes 32..44) and half size (60..64) of a new one become one of ours.
const AIR: u8 = 0x22;

/// The bubbles of this field and of the last one by their pool slot, and the new ones waiting for `dives`.
#[derive(Default)]
struct Bubbles {
	now: Vec<(usize, V)>,
	last: Vec<(usize, V)>,
	born: Vec<(V, V, f32)>,
}
static BUBBLES: Mutex<Bubbles> = Mutex::new(Bubbles { now: Vec::new(), last: Vec::new(), born: Vec::new() });

fn air(slot: usize, s: &[u8]) {
	let f = |at: usize| f32::from_le_bytes(s[at..at + 4].try_into().unwrap());
	let Ok(mut b) = BUBBLES.lock() else { return };
	let p = place(s);
	if b.now.last().is_some_and(|l| l.0 >= slot) {
		// The pool is read from its first slot again: a new field.
		b.last = std::mem::take(&mut b.now);
	}
	if !b.last.iter().any(|l| l.0 == slot && dist(l.1, p) < 0.6) && b.born.len() < 256 {
		let rate = rac_engine::field::field_rate();
		b.born.push((p, [f(32) * rate, f(36) * rate, f(40) * rate].map(|v| if v.is_finite() { v.clamp(-8.0, 8.0) } else { 0.0 }), f(60)));
	}
	b.now.push((slot, p));
}

/// Dives the game showed, for the engine (`dives`).
static DIVES: Mutex<Vec<(u32, V)>> = Mutex::new(Vec::new());

/// Whether the engine's own thrown water stands in for the game's.
fn ours() -> bool {
	let g = rac_engine::gfx::graphics();
	g.particles && g.water_q > 0 && rac_engine::viewer::waterspray::on()
}

/// Takes the game's splashes over our water out of the drawn list; each new one is a dive for `dives`. Returns their classes: the caller
/// keeps those native, else the overlay draws them as orphan runs.
pub fn splashes(ram: &[u8], list: &mut Vec<crate::scene::MobyRec>) -> Vec<u32> {
	static SEEN: Mutex<Vec<u32>> = Mutex::new(Vec::new());
	let (mut here, mut hidden) = (Vec::new(), Vec::new());
	if ours() {
		list.retain(|m| {
			let splash = crate::addrs_moby::class_id(ram, m.addr) == Some(SPLASH);
			if splash && log_on() {
				eprintln!("[water splash] moby {:x} at {:.2?}: waters, height {:?}", m.addr, m.pos, rac_engine::viewer::waterspray::found(m.pos));
			}
			let is = splash && rac_engine::viewer::waterspray::tell(m.pos);
			if is {
				here.push((m.addr, m.pos));
				hidden.push(m.class);
			}
			!is
		});
	}
	let (Ok(mut seen), Ok(mut dives)) = (SEEN.lock(), DIVES.lock()) else { return hidden };
	dives.extend(here.iter().filter(|h| !seen.contains(&h.0)));
	dives.truncate(16);
	*seen = here.into_iter().map(|h| h.0).collect();
	hidden
}

/// The dives since the last call, as throws of water.
pub fn dives(g: &mut rac_engine::viewer::Gpu) {
	use rac_engine::viewer::waterspray::{Kind, Throw};
	// How fast he falls: a dive after a fall is big, the splash of climbing or leaping out small.
	static LAST: Mutex<Option<V>> = Mutex::new(None);
	let hero = crate::ground::hero();
	let last = LAST.lock().map(|mut l| std::mem::replace(&mut *l, hero)).unwrap_or_default();
	let fall = hero.zip(last).map_or(0.0, |(h, l)| (l[2] - h[2]) * rac_engine::field::field_rate());
	// The game's splash comes a few fields after he met the water, which has slowed him by then: the fastest fall of the last moments.
	static PEAK: Mutex<f32> = Mutex::new(0.0);
	let fall = PEAK.lock().map_or(fall, |mut p| {
		if hero != last {
			*p = if fall < 40.0 { fall.max(*p * 0.92) } else { 0.0 };
		}
		*p
	});
	let size = if fall > 2.0 { (fall / 8.0).clamp(0.5, 1.2) } else { 0.4 };
	let now = DIVES.lock().map(|mut d| std::mem::take(&mut *d)).unwrap_or_default();
	if log_on() && !now.is_empty() {
		eprintln!("[water dive] {now:?} hero {hero:?} falls {fall:.1} m/s size {size:.2}");
	}
	let throws: Vec<Throw> = now.into_iter().map(|(_, at)| Throw { at, vel: [0.0; 3], size, kind: Kind::Dive }).collect();
	g.water_spray(&throws);
	let born = BUBBLES.lock().map(|mut b| std::mem::take(&mut b.born)).unwrap_or_default();
	let air: Vec<Throw> = born.into_iter().map(|(at, vel, size)| Throw { at, vel, size, kind: Kind::Air }).collect();
	g.water_spray(&air);
}

fn kinds() -> &'static [u8] {
	static K: OnceLock<Vec<u8>> = OnceLock::new();
	K.get_or_init(|| match std::env::var("RAC3_WATERKINDS") {
		Ok(v) => v.split(',').filter_map(|x| u8::from_str_radix(x.trim(), 16).ok()).collect(),
		Err(_) => KINDS.to_vec(),
	})
}

pub fn log_on() -> bool {
	static ON: rac_engine::serve::PerOrder<bool> = rac_engine::serve::PerOrder::new();
	*ON.get_or_init(|| std::env::var("RAC3_WATERLOG").is_ok_and(|v| v == "1"))
}

fn place(s: &[u8]) -> V {
	std::array::from_fn(|k| f32::from_le_bytes(s[16 + 4 * k..20 + 4 * k].try_into().unwrap()))
}

fn dist(a: V, b: V) -> f32 {
	(0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f32>().sqrt()
}

/// A live pool slot: a water picture's place.
pub fn note(water: &mut Vec<V>, slot: usize, s: &[u8]) {
	use rac_engine::viewer::waterspray::{over, tell};
	if s[0] == AIR && rac_engine::viewer::waterspray::bubbles::on() && over(place(s)) {
		water.push(place(s));
		air(slot, s);
	}
	// A ring lies on the water: in ground water (no surface of its own known) it tells the height.
	if kinds().contains(&s[0]) && (if s[0] == RING { tell(place(s)) } else { over(place(s)) }) {
		water.push(place(s));
	}
}

/// Takes the pictures at these places out of a field's layers (three parallel lists).
pub fn filter<S: Copy>(field: u64, water: &[V], w: &mut Vec<WorldTri>, boards: &mut Vec<Option<Billboard>>, sources: &mut Vec<S>) {
	if log_on() {
		log(field, w, boards);
	}
	if water.is_empty() || !ours() || boards.len() != w.len() || sources.len() != w.len() {
		return;
	}
	let keep: Vec<bool> = boards.iter().map(|b| !b.as_ref().is_some_and(|b| water.iter().any(|p| (0..3).all(|k| (p[k] - b.centre[k]).abs() < 0.004)))).collect();
	let (mut a, mut b, mut c) = (keep.iter(), keep.iter(), keep.iter());
	w.retain(|_| *a.next().unwrap());
	boards.retain(|_| *b.next().unwrap());
	sources.retain(|_| *c.next().unwrap());
}

/// The find-out's births (game thread, once a field): kind, picture, blend, colour, place from the hero and the raw rest.
pub fn births(ram: &[u8], head: u32, bm: u32, field: u64) {
	static LAST: Mutex<Vec<(u8, V)>> = Mutex::new(Vec::new());
	let (Some(hero), Ok(mut last)) = (crate::ground::hero(), LAST.lock()) else { return };
	last.resize(2048, (0xfe, [0.0; 3]));
	let Some(base) = u32_at(ram, head) else { return };
	for i in 0..2048usize {
		let live = ram.get(bm as usize + i / 8).is_some_and(|b| b >> (i % 8) & 1 != 0);
		let Some(s) = ram.get(base as usize + i * 64..base as usize + i * 64 + 64) else { return };
		let p = place(s);
		let old = std::mem::replace(&mut last[i], if live { (s[0], p) } else { (0xfe, p) });
		if live && (old.0 != s[0] || dist(old.1, p) > 2.0) && dist(p, hero) < 6.0 {
			let d: V = std::array::from_fn(|k| p[k] - hero[k]);
			eprintln!("[water birth] f {field} slot {i} kind {:02x} tex {} blend {:02x} flags {:02x} col {:?} from hero {d:.2?} rest {:02x?}", s[0], s[2], s[3], s[1], &s[4..8], &s[28..64]);
		}
	}
}

/// The pictures within 5 m of the hero, one line per picture and shape.
fn log(field: u64, w: &[WorldTri], boards: &[Option<Billboard>]) {
	let Some(hero) = crate::ground::hero() else { return };
	let mut kinds = std::collections::BTreeMap::new();
	for (t, b) in w.iter().zip(boards) {
		let m: V = std::array::from_fn(|k| (t.pos[0][k] + t.pos[1][k] + t.pos[2][k]) / 3.0);
		if dist(m, hero) < 5.0 {
			let size = dist(t.pos[0], t.pos[1]).max(dist(t.pos[1], t.pos[2]));
			let e = kinds.entry((t.id, t.additive, b.is_some(), t.effect)).or_insert((0, 0f32, m[2] - hero[2], t.col[0], (t.tex.w, t.tex.h)));
			*e = (e.0 + 1, e.1.max(size), e.2, e.3, e.4);
		}
	}
	for ((id, add, board, fx), (n, size, dz, col, dim)) in kinds {
		eprintln!("[water layers] f {field} tex {id:016x} {dim:?} add={add} board={board} fx={fx} n={n} size={size:.2} dz={dz:.2} col={col:.2?}");
	}
}
