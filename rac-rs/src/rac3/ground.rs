//! [PC] [b19 S] Snow & sand for R&C3 (parity P3; R&C2 rac2/ground_table.rs + rac2/ground_src.rs `game_field`): the listed ground
//! (`ROWS`, engine `Pack::ground`) and the per-redraw sources (`frame`: the hero and the walking mobies to the engine's
//! `ground_src::field`). Explosions reach the core through the engine's blast fire (viewer/firefx_blast.rs `on_size_blast`; on R&C3
//! the pack's blasts are the warm wide game lights of fx_lights.rs) and the hero's prints through the `PoolFx` hero (`hero`).
//!
//! R&C3 has NO snow floor in its playable 3D levels (our notes); only the plain sand of
//! Veldin (level 1) and of the desert battle area (level 18) is listed. Mixed sand / rock edge textures, the far dune smears and
//! the orange dust levels 9 / 13 / 29 (no sand texture on their sheets) keep the PS2 ground.
use rac_engine::ground_rows::{row, GroundKind::Sand, GroundRow};
use rac_engine::viewer::Gpu;
use std::sync::Mutex;

pub static ROWS: &[GroundRow] = &[
	// Veldin (level 1): flat yellow sand (sheet L01 #1, #17)
	row(0x0df0af9ad923b156, Sand),
	row(0x72a7e6420b080675, Sand),
	// desert battle area (level 18): yellow sand, plain and with pebbles (sheet L18 #0, #1, #3, #5, #6, #8, #9, #22)
	row(0x12a287248f5b6575, Sand),
	row(0x09ad4093f691cd5b, Sand),
	row(0x9db0f558c19126ae, Sand),
	row(0xc517aaa131ceb462, Sand),
	row(0x8aaf75f629a79f8c, Sand),
	row(0xa9810a6d06f3fbf7, Sand),
	row(0x91bdc1440538bb3b, Sand),
	row(0x4c8630dc8153e62b, Sand),
];

/// The hero's position of the last redraw with mobies (metres): the engine's prints (`PoolFx::hero`, fx_lights.rs) and the crater
/// collision's probe log (crater_coll.rs).
/// [b20 F1, review 19 B n1] Kept per level with the hero's record: (level, record, position this redraw).
static HERO: Mutex<Hero> = Mutex::new(Hero { level: u64::MAX, rec: None, pos: None });

struct Hero {
	level: u64,
	rec: Option<u32>,
	pos: Option<[f32; 3]>,
}

/// The moby table's first record = Ratchet's [C], told with every table read.
static START: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub fn table(start: u32) {
	START.store(start, std::sync::atomic::Ordering::Relaxed);
}

/// Ratchet's record; `now` = the lowest one drawn, for a game that told no table.
pub fn record(now: Option<u32>) -> Option<u32> {
	Some(START.load(std::sync::atomic::Ordering::Relaxed)).filter(|&s| s != 0).or(now)
}

/// The hero's position (None: no record drawn yet on this level, or Ratchet's record not drawn this redraw).
pub fn hero() -> Option<[f32; 3]> {
	HERO.lock().ok().and_then(|h| h.pos)
}

/// [b20 F1, review 19 B n1] One redraw of the hero record: a new level forgets it; the lowest base record seen on the level is
/// Ratchet's (the moby table's start [C]), so while Ratchet is hidden (a cutscene) no other moby takes his prints / trench / the crater
/// probe: the position is None. `now` = this redraw's lowest base record (`hero_at`), `drawn` = the position of record `r` if drawn.
fn hero_step(h: &mut Hero, level: u64, now: Option<(u32, [f32; 3])>, drawn: impl Fn(u32) -> Option<[f32; 3]>) {
	if h.level != level {
		*h = Hero { level, rec: None, pos: None };
	}
	if let Some((a, _)) = now {
		if h.rec.is_none_or(|r| a < r) {
			h.rec = Some(a);
		}
	}
	h.pos = h.rec.and_then(drawn);
}

/// fx_lights.rs `frame` while the weapon lights / Fire want no game lights: a pool with only the field clock and the hero, so the
/// engine's Snow & sand still steps (viewer/gpu/particle_fx.rs ticks it inside `set_particles`); None while Snow & sand is Off (the
/// old call). The hero goes in `tick_hero`, which only Snow & sand and the raw fire jets read (no water rings, no flame nozzle).
pub fn pool(field: u64) -> Option<rac_engine::fxpool::PoolFx<'static>> {
	(rac_engine::snow_option::level() > 0).then(|| rac_engine::fxpool::PoolFx {
		sprite_slots: &[],
		sprite_types: &[],
		sprite_texs: &[],
		ribbons: &[],
		lines: &[],
		line_slots: &[],
		frames: field as u32,
		hero: None,
		movers: &[],
		shots: &[],
		blasts: &[],
		blast_gate: None,
		flame_lights: &[],
		tick: &[],
		tick_hero: hero(),
	})
}

/// The hero record among the drawn entries (address, unit, header, position): the lowest record that draws its base unit
/// (fur.rs `hero_of`: Ratchet's record is the moby table's start [C]).
pub fn hero_at<'a>(list: impl Iterator<Item = (u32, u32, u32, [f32; 3])> + 'a) -> Option<(u32, [f32; 3])> {
	list.filter(|&(_, unit, hdr, _)| unit == hdr).min_by_key(|e| e.0).map(|(a, _, _, p)| (a, p))
}

/// The other records that draw their base unit (one per record): (record, position, radius in metres); `radius` = None skips one
/// (a class not decoded yet).
pub fn movers<'a>(list: &'a [crate::scene::MobyRec], hero: Option<u32>, radius: impl Fn(&crate::scene::MobyRec) -> Option<f32>) -> Vec<(u32, [f32; 3], f32)> {
	let mut out: Vec<(u32, [f32; 3], f32)> = Vec::with_capacity(list.len());
	for m in list.iter().filter(|m| m.class == m.hdr && Some(m.addr) != hero) {
		if out.iter().any(|o| o.0 == m.addr) {
			continue;
		}
		if let Some(r) = radius(m).filter(|r| r.is_finite()) {
			out.push((m.addr, m.pos, r));
		}
	}
	out
}

/// scene_draw.rs `frame`, every redraw with this field's mobies: the hero and the movers to the engine's Snow & sand core. Off
/// (Snow & sand Off) costs one atomic load in the core.
pub fn frame(g: &Gpu, level: u64, field: u64, list: &[crate::scene::MobyRec], radius: impl Fn(&crate::scene::MobyRec) -> Option<f32>) {
	let now = hero_at(list.iter().map(|m| (m.addr, m.class, m.hdr, m.pos)));
	let drawn = |r: u32| list.iter().find(|m| m.addr == r && m.class == m.hdr).map(|m| m.pos);
	let mut hero: Option<(u32, [f32; 3])> = None;
	if let Ok(mut h) = HERO.lock() {
		match record(None) {
			Some(r) => *h = Hero { level, rec: Some(r), pos: drawn(r) },
			None => hero_step(&mut h, level, now, drawn),
		}
		hero = h.rec.zip(h.pos);
	}
	let ground = rac_engine::snow_option::level() > 0;
	let shell = rac_engine::viewer::shield_track::bubble().is_some();
	crate::barriers::frame(g.level as u32); // (`level` here counts the loads)
	let through = rac_engine::viewer::energyfield::wants_movers();
	let movers = if shell || through || (ground && g.has_ground()) { movers(list, hero.map(|h| h.0), radius) } else { Vec::new() };
	rac_engine::viewer::shield_track::publish_phase(field, &movers, hero.map(|h| h.1), crate::smooth::fraction());
	if through {
		rac_engine::viewer::energyfield::movers(field, movers.iter().map(|m| (m.0, m.1)).chain(hero));
	}
	if !ground {
		return;
	}
	let inp = rac_engine::ground_src::Inputs { hero: hero.map(|h| h.1), movers: &movers, no_ground: !g.has_ground(), ..Default::default() };
	rac_engine::ground_src::field(level as u32, field, &inp, &|p| g.ground_under(p));
}

#[cfg(test)]
mod tests {
	use super::*;
	use rac_engine::ground_rows::{kind_of, GroundKind};

	#[test]
	fn ground_rows_are_sand_and_listed_once() {
		let mut t: Vec<u64> = ROWS.iter().map(|r| r.tex).collect();
		t.sort_unstable();
		t.dedup();
		assert_eq!(t.len(), ROWS.len());
		assert!(ROWS.iter().all(|r| r.kind == GroundKind::Sand), "R&C3 lists no snow / dirt yet");
		assert_eq!(kind_of(ROWS, 0x0df0af9ad923b156), Some(GroundKind::Sand));
		assert_eq!(kind_of(ROWS, 0xa289fa13d701623b), None, "the level 18 metal plate is no ground");
	}

	#[test]
	fn ground_hero_is_the_first_base_record() {
		let l = [(0x1d3_b300, 0x150_0000, 0x150_0000, [1.0, 0.0, 0.0]), (0x1d3_b1c0, 0x7, 0x140_f6c0, [9.0; 3]), (0x1d3_b1c0, 0x140_f6c0, 0x140_f6c0, [2.0, 0.0, 0.0])];
		assert_eq!(hero_at(l.into_iter()), Some((0x1d3_b1c0, [2.0, 0.0, 0.0])));
		assert_eq!(hero_at(std::iter::empty()), None);
	}

	/// Review 19 B n1: a hidden Ratchet gives no hero (no other moby takes over); a new level forgets the record.
	#[test]
	fn ground_hero_is_kept_per_level() {
		let mut h = Hero { level: u64::MAX, rec: None, pos: None };
		hero_step(&mut h, 1, Some((0x100, [1.0; 3])), |r| (r == 0x100).then_some([1.0; 3]));
		assert_eq!((h.rec, h.pos), (Some(0x100), Some([1.0; 3])));
		hero_step(&mut h, 1, Some((0x300, [3.0; 3])), |r| (r == 0x300).then_some([3.0; 3]));
		assert_eq!((h.rec, h.pos), (Some(0x100), None), "Ratchet hidden: the next record is no hero");
		hero_step(&mut h, 2, Some((0x300, [3.0; 3])), |r| (r == 0x300).then_some([3.0; 3]));
		assert_eq!((h.rec, h.pos), (Some(0x300), Some([3.0; 3])), "new level");
		hero_step(&mut h, 2, Some((0x80, [0.5; 3])), |r| (r == 0x80).then_some([0.5; 3]));
		assert_eq!(h.rec, Some(0x80), "a lower record is the table start");
	}

	#[test]
	fn ground_movers_one_per_record_without_the_hero() {
		let rec = |addr: u32, class: u32, hdr: u32, x: f32| crate::scene::MobyRec { retail_id: u16::MAX, addr, class, hdr, pose: None, tint: None, pos: [x, 0.0, 0.0], rows: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], scale: 1.0, alpha: 128, additive: false, light: ([0; 3], 0), metal: None };
		let l = [rec(0x100, 0xa, 0xa, 0.0), rec(0x200, 0xb, 0xb, 1.0), rec(0x200, 0xb1, 0xb, 1.0), rec(0x200, 0xb, 0xb, 1.0), rec(0x300, 0xc, 0xc, 2.0)];
		let m = movers(&l, Some(0x100), |m| (m.addr != 0x300).then_some(0.5));
		assert_eq!(m, vec![(0x200, [1.0, 0.0, 0.0], 0.5)], "the hero, a part entry, a repeat and an undecoded class are left out");
	}
}
