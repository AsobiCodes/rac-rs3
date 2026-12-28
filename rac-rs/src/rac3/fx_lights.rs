//! [PC] [b19 X] Weapon lights and the explosions' fire for R&C3 (parity P3; R&C1 rac1/weapon_lights.rs + retail/bomb_blast.rs, R&C2
//! rac2/fx_rows.rs + host/ov_fire.rs). The game supplies light slots, blast domes and
//! live warm particles (fx_pool.rs). Matched smoke puffs go through the engine volume pass.
//! - the game's own dynamic point lights (dynlights.rs: 8 slots, R&C1's layout). Not every shot takes one [C: b19 X runs on Veldin: the
//!   Rift Inducer's charge takes slot 0, rgb (0.45, 0.2, 1.0), radius 5; the Shock Blaster, the Nitro Launcher and the explosion of
//!   state l1_x157 take none]. Each live slot is a weapon light (`ShotPoint`, engine viewer/shotlight.rs: a moving point light on the
//!   world, the mobies and metal; Lighting + Particles Enhanced with Global illumination not Off) in the slot's own colour.
//! - the blast dome, moby class id 0x0070 (RC3_STATUS "A = FIELD PAIRING" [C]: the ball every explosion on Veldin starts with). While
//!   a dome is drawn it is a wide warm weapon light (the explosion's flash on the world) and the pack's `BlastPoint` (Fire Medium /
//!   High: burning patches and scorch on the ground under it, viewer/firefx_blast.rs, whose light glows from them).
//! The retail effect sprites stay the GS picture laid over the native one (Fire never hides a retail
//! flame). Nothing is fed while the native world is not drawn (`frame` is called only with a camera).
use rac_engine::dynlight::LIGHT_SLOTS;
use rac_engine::fxpool::{BlastPoint, PoolFx};
use rac_engine::shot_rows::{ShotPoint, ShotRow, ShotSrc};
use rac_engine::viewer::{Camera, Gpu};
use std::cell::RefCell;
use std::sync::Mutex;

/// `ShotPoint::tag` of a game light slot and of an explosion (a blast dome).
pub const TAG_SLOT: u8 = 1;
pub const TAG_BLAST: u8 = 2;
/// The blast dome's class id (record u16 +0xaa, addrs_moby.rs `CLASS_ID`) [C: RC3_STATUS, `RAC3_MOBYHIDE=70` hides it].
pub const DOME_ID: u16 = 0x0070;
/// The ground fire's blast size (R&C1 rac1/retail/bomb_blast.rs `SIZE`).
const BLAST_SIZE: f32 = 3.0;
/// The explosion light's colour (R&C1's R.Y.N.O. rocket row, rac1/weapon_lights.rs).
const BLAST_RGB: [f32; 3] = [1.0, 0.6, 0.25];
/// A slot that moves farther than this (m) between two fields holds a new light (shots fly < 2 m a field).
const JUMP: f32 = 4.0;
/// Dome headers not seen for this many game fields are forgotten (another level reuses the address for another class).
const DOME_KEEP: u32 = 600;

const fn row(tag: u8, rgb: [f32; 3], reach: f32, gain: f32, flicker: f32) -> ShotRow {
	ShotRow { src: ShotSrc::Point(tag), rgb, reach, gain, spec: 1.0, flicker, gather: 0.0, max: 8, with: None, hero_r: 0.0, follow: 0.0, level: false }
}

/// `Pack::shot_lights`: R&C1's Blaster bolt row (reach 5 m, gain 1, steady) for the game's light slots (each point carries its slot's
/// own colour) and its R.Y.N.O. rocket row (reach 7 m, gain 1.2, flicker 0.12) for the explosions.
/// [b74 QC, G9] The slot row's colour is the slot's light level (`ShotRow::level`): the game keeps a faint (0, 0, 0.12..0.23) light
/// on the hero [C: RAC3_FXLOG runs b74QCfx_0108 / b74QCsg_0121, slot at the hero's own place, radius 5]; raised to full it painted
/// Ratchet blue-violet (the PS2 lights no moby with its slots, native.rs world_table).
// The reduced row is only for a duplicate of an identified WFX blast.
const ACCENT: u8 = 3;
const SHARE: f32 = 0.36 / rac_engine::shot_rows::MAX_SHOTS as f32;
pub static SHOTS: &[ShotRow] = &[
    ShotRow { level: true, ..row(TAG_SLOT, [0.7, 0.95, 1.0], 5.0, 1.0, 0.0) },
    row(TAG_BLAST, BLAST_RGB, 7.0, 1.2, 0.12),
    ShotRow { gather: 6.0, max: 2, ..row(crate::fx_pool::BURST, BLAST_RGB, 4.5, 0.65, 0.0) },
    row(TAG_BLAST + ACCENT, BLAST_RGB, 1.6 * BLAST_SIZE, SHARE / 1.12, 0.12),
];

pub fn burst_enabled() -> bool {
	let g = crate::options::graphics();
	g.lighting != 0 && g.particles && g.gi_q > 0
}

/// Game thread (scene.rs via moby_dbg.rs `apply`, every field): the level word the list belongs to and the class headers whose
/// records are blast domes, with an age.
static DOMES: Mutex<(u32, Vec<(u32, u32)>)> = Mutex::new((u32::MAX, Vec::new()));

/// [b20 F1, review 19 B m2] One field of the dome headers: `level` = the level word (a change forgets every header: the next level
/// reuses the addresses for other classes), `drawn` = (class header, is a dome) of this field's records. A header drawn this field
/// by a record that is no dome is dropped at once (its class is another now); the rest age out after `DOME_KEEP` fields.
fn step_domes(d: &mut (u32, Vec<(u32, u32)>), level: u32, drawn: impl Iterator<Item = (u32, bool)>) {
	if d.0 != level {
		*d = (level, Vec::new());
	}
	let v = &mut d.1;
	v.iter_mut().for_each(|e| e.1 += 1);
	for (hdr, dome) in drawn {
		match (v.iter().position(|e| e.0 == hdr), dome) {
			(Some(i), true) => v[i].1 = 0,
			(None, true) => v.push((hdr, 0)),
			(Some(i), false) => {
				v.swap_remove(i);
			}
			(None, false) => {}
		}
	}
	v.retain(|e| e.1 < DOME_KEEP);
}

/// Notes the blast domes' class headers of this field's moby list (the render side has the records but not their class ids).
pub fn note_domes(ram: &[u8], list: &[crate::scene::MobyRec]) {
	if log_on() {
		// Find-out: every class id the first time it is drawn, with its blend (an explosion's new classes show up here).
		static SEEN: Mutex<Vec<u16>> = Mutex::new(Vec::new());
		static CALLS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
		let n = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
		if let Ok(mut seen) = SEEN.lock() {
			for m in list {
				let id = crate::addrs_moby::class_id(ram, m.addr).unwrap_or(0xffff);
				if !seen.contains(&id) {
					seen.push(id);
					eprintln!("rac3: fx: call {n}: class id {id:#x} hdr {:#x} rec {:#x} alpha {:#x} add {} pos {:.1?}", m.hdr, m.addr, m.alpha, m.additive, m.pos);
				}
			}
		}
	}
	let Ok(mut d) = DOMES.lock() else { return };
	let level = rac_formats::bytes::u32_at(ram, crate::addrs::CUR_LEVEL as usize).unwrap_or(u32::MAX);
	// Only base records name their class (a part unit's record is the same record: one look per record is enough); a record whose
	// class id does not read this field says nothing.
	step_domes(&mut d, level, list.iter().filter(|m| m.class == m.hdr).filter_map(|m| crate::addrs_moby::class_id(ram, m.addr).map(|id| (m.hdr, id == DOME_ID))));
}

fn dome_hdrs() -> Vec<u32> {
	DOMES.lock().map(|d| d.1.iter().map(|e| e.0).collect()).unwrap_or_default()
}

/// Identities over fields: a thing (light slot, dome record) keeps its id while it lives and stays near; a new one takes a new id.
#[derive(Default)]
pub struct Births {
	field: Option<u64>,
	/// (key: slot index or record address, position, id).
	live: Vec<(u32, [f32; 3], u32)>,
	next: u32,
}

impl Births {
	/// Takes the things of `field` (the same field again = no change); a field that goes back (a quick load) starts afresh.
	/// Returns the ids, parallel to `now`.
	pub fn step(&mut self, field: u64, now: &[(u32, [f32; 3])]) -> Vec<u32> {
		if self.field == Some(field) {
			return now.iter().map(|(k, p)| self.live.iter().find(|e| e.0 == *k && dist(e.1, *p) <= JUMP).map_or(0, |e| e.2)).collect();
		}
		if self.field.is_some_and(|f| field < f) {
			self.live.clear();
		}
		self.field = Some(field);
		let mut live = Vec::with_capacity(now.len());
		for &(k, p) in now {
			let id = match self.live.iter().find(|e| e.0 == k && dist(e.1, p) <= JUMP) {
				Some(e) => e.2,
				None => {
					self.next = self.next.wrapping_add(1).max(1);
					self.next
				}
			};
			live.push((k, p, id));
		}
		self.live = live;
		self.live.iter().map(|e| e.2).collect()
	}
}

fn dist(a: [f32; 3], b: [f32; 3]) -> f32 {
	(0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f32>().sqrt()
}

/// The field's points and blasts from the light slots and the dome records.
pub fn points(slots: &crate::dynlights::Table, slot_ids: &[u32], domes: &[[f32; 3]], dome_ids: &[u32]) -> (Vec<ShotPoint>, Vec<BlastPoint>) {
	let mut shots: Vec<ShotPoint> = slots
		.iter()
		.flatten()
		.zip(slot_ids)
		.map(|(l, &id)| ShotPoint { tag: TAG_SLOT, id, pos: l.pos, rgb: Some(l.rgb.map(|c| c.clamp(0.0, 2.0))) })
		.collect();
	shots.extend(domes.iter().zip(dome_ids).map(|(&pos, &id)| ShotPoint { tag: TAG_BLAST, id, pos, rgb: None }));
	let blasts = domes.iter().zip(dome_ids).map(|(&pos, &id)| BlastPoint { id, pos, size: BLAST_SIZE }).collect();
	(shots, blasts)
}

#[derive(Default)]
struct State {
	slots: Births,
	domes: Births,
	owned: Vec<u32>,
	world: Option<(usize, u64)>,
}

thread_local! {
	/// [b20 F1, review 19 B m3] The domes' births while the engine's blast fire makes no crater (Fire Off, Particles / Lighting
	/// Classic): render thread only.
	static OWN: RefCell<Births> = RefCell::new(Births::default());
}

/// [b20 F1, review 19 B m3] Whether the engine's blast fire turns the pack's blasts into craters this redraw (viewer/firefx.rs
/// `active` + firefx_blast.rs `note`: Fire not Off with the sources wanted); otherwise the pack hands each new dome to Snow & sand
/// itself, so the Craters row works whatever the Fire row says.
fn engine_craters(wanted: bool, fire_on: bool) -> bool {
	wanted && fire_on
}

/// The dome records drawn in field `mfield` (one per record: a record draws several units) and the game's light table of `vfield`.
fn sources(sh: &crate::shared::Shared, vfield: u64, mfield: u64) -> Option<(crate::dynlights::Table, Vec<(u32, [f32; 3])>, Vec<ShotPoint>)> {
	let (table, list, burst) = {
		let s = sh.native.lock().ok()?;
		let burst = s.bursts.iter().rev().find(|(f, _)| *f == vfield).map(|(_, p)| p.lights.clone()).unwrap_or_default();
		let list = if rac_engine::devtune::f32("blast_walk", 0.) > 0.5 {
			s.records_at(mfield).map(|m| m.1.clone())
		} else { s.mobies_at(mfield).map(|m| m.2) };
		(s.lights_at(vfield), list, burst)
	};
	let hdrs = dome_hdrs();
	let mut domes: Vec<(u32, [f32; 3])> = Vec::new();
	for m in list.iter().flat_map(|l| l.iter()).filter(|m| hdrs.contains(&m.hdr)) {
		if !domes.iter().any(|d| d.0 == m.addr) {
			domes.push((m.addr, m.pos));
		}
	}
	Some((table, domes, burst))
}

/// The positions of the domes born this field (`ids` from `Births::step`, `before` = its `next` before the step).
fn born(domes: &[(u32, [f32; 3])], ids: &[u32], before: u32) -> Vec<[f32; 3]> {
	domes.iter().zip(ids).filter(|&(_, &i)| i > before).map(|(d, _)| d.1).collect()
}

thread_local! {
	/// Render thread only.
	static STATE: RefCell<State> = RefCell::new(State::default());
}

/// RAC3_FXLOG set: every new light / blast on stderr (find-out runs).
pub fn log_on() -> bool {
	static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	*ON.get_or_init(|| std::env::var_os("RAC3_FXLOG").is_some_and(|v| v != "0"))
}

/// Do the weapon lights or Fire want the sources this redraw (both need Lighting and Particles Enhanced)?
fn wanted() -> bool {
	let g = crate::options::graphics();
	g.lighting != 0 && g.particles && (rac_engine::fire_option::enabled() || g.gi_q > 0 || rac_engine::smoke_option::level() > 0)
}

/// Per redraw with a native world (`cam`), after the props. `field` = the newest GS field (host.rs); the lights are those of the view
/// field (as native.rs `tie_frame`), the domes those of the moby field (field_lag.rs). `coll` = the level's collision world for the
/// ground fire. Off: the engine is handed no pool, so its lights and fires fade out and forget.
pub fn frame(g: &mut Gpu, sh: &crate::shared::Shared, field: u64, cam: &Camera, coll: Option<&rac_formats::physics::World>, smoke: &crate::fx_smoke::Batch) {
	let vfield = field.saturating_sub(crate::field_lag::view() + crate::smooth::near_back());
	let mfield = field.saturating_sub(crate::field_lag::mobies());
	// The simulation can be several fields ahead. Select the pair that
	// actually owns the displayed hand, also when the fire pass is off.
	rac_engine::viewer::wfx::feed::display_field(mfield as u32, crate::smooth::fraction());
	let want = wanted();
	if !want {
		STATE.with(|s| *s.borrow_mut() = State::default());
		// [b20 F1, review 19 B m3] Craters without the fire: each new dome to Snow & sand (it checks Snow & sand / Craters itself).
		if rac_engine::snow_option::level() > 0 {
			if let Some((_, domes, _)) = sources(sh, vfield, mfield) {
				own_craters(mfield, &domes);
			}
		}
		// [b19 S] hero prints / trench also without Fire or GI; [b20 F1, review 19 B n2] on the view field as the path below.
		g.set_particles(&[], &[], &[], &[], cam, crate::ground::pool(vfield));
		g.wfx.flash_camera(cam, g.config.width as f32 / g.config.height.max(1) as f32);
		return;
	}
	let Some((table, domes, burst)) = sources(sh, vfield, mfield) else {
		if rac_engine::viewer::wfx::feed::wanted() && rac_engine::wfx_option::enabled() && rac_engine::gfx::graphics().enhanced() {
			g.set_particles(&smoke.sprites, &[], &[], &[], cam, crate::ground::pool(vfield));
			g.wfx.flash_camera(cam, g.config.width as f32 / g.config.height.max(1) as f32);
		}
		return;
	};
	if !engine_craters(want, rac_engine::fire_option::enabled()) {
		own_craters(mfield, &domes);
	} else {
		OWN.with(|o| *o.borrow_mut() = Births::default());
	}
	let slots: Vec<(u32, [f32; 3])> = table.iter().enumerate().filter_map(|(k, l)| l.map(|l| (k as u32, l.pos))).collect();
	STATE.with(|s| {
		let mut s = s.borrow_mut();
		let key = (g.level, rac_engine::viewer::wfx::feed::generation());
		if s.world.replace(key) != Some(key) {
			s.owned.clear();
		}
		let (n0, d0) = (s.slots.next, s.domes.next);
		let (sid, did) = (s.slots.step(vfield, &slots), s.domes.step(mfield, &domes));
		let dpos: Vec<[f32; 3]> = domes.iter().map(|d| d.1).collect();
		if log_on() && (s.slots.next != n0 || s.domes.next != d0) {
			let (ls, ld) = (table.iter().flatten().zip(&sid).filter(|(_, i)| **i > n0).count(), did.iter().filter(|&&i| i > d0).count());
			eprintln!("rac3: fx: field {field}: {ls} new light slot(s) {:?}, {ld} new blast dome(s) at {:.2?}", table.iter().flatten().map(|l| (l.rgb, l.pos, l.radius)).collect::<Vec<_>>(), dpos);
		}
		let (mut shots, blasts) = points(&table, &sid, &dpos, &did);
		if burst_enabled() {
			shots.extend(burst.into_iter().filter(|p| !dpos.iter().any(|&d| dist(p.pos, d) < 4.0)));
		}
		s.owned.retain(|id| did.contains(id));
		if rac_engine::viewer::wfx::feed::wanted() && rac_engine::wfx_option::enabled() && rac_engine::gfx::graphics().enhanced() {
			for (&(rec, pos), &id) in domes.iter().zip(&did) {
				if id > d0 && rac_engine::viewer::wfx::feed::owns_blast(mfield as u32, rec, pos) {
					s.owned.push(id);
				}
			}
			for shot in &mut shots {
				if shot.tag == TAG_BLAST && s.owned.contains(&shot.id) { shot.tag += ACCENT; }
			}
		} else { s.owned.clear(); }
		let fx = PoolFx {
			sprite_slots: &smoke.slots,
			sprite_types: &smoke.types,
			sprite_texs: &smoke.texs,
			ribbons: &[],
			lines: &[],
			line_slots: &[],
			frames: vfield as u32,
			hero: None,
			movers: &[],
			shots: &shots,
			blasts: &blasts,
			blast_gate: None,
			flame_lights: &[],
			tick: &[],
			tick_hero: crate::ground::hero(), // [b19 S]
		};
		g.set_particles(&smoke.sprites, &[], &[], &[], cam, Some(fx));
	});
	g.wfx.flash_camera(cam, g.config.width as f32 / g.config.height.max(1) as f32);
    g.fire_ground(coll);
}

/// [b20 F1, review 19 B m3] The domes born in `mfield` become craters (`ground_src::on_size_blast`, the engine's size rule) while the
/// engine's blast fire does not make them.
fn own_craters(mfield: u64, domes: &[(u32, [f32; 3])]) {
	OWN.with(|o| {
		let mut o = o.borrow_mut();
		let before = o.next;
		let ids = o.step(mfield, domes);
		for p in born(domes, &ids, before) {
			if log_on() {
				eprintln!("rac3: fx: field {mfield}: crater from a dome at {p:.2?} (no blast fire)");
			}
			rac_engine::ground_src::on_size_blast(p, BLAST_SIZE);
		}
	});
}

#[cfg(test)]
mod tests {
	use super::*;
	use rac_engine::dynlight::PointLight;

	#[test]
	fn a_thing_keeps_its_id_while_it_lives_near() {
		let mut b = Births::default();
		let a = b.step(10, &[(0, [1.0, 2.0, 3.0])]);
		assert_eq!(b.step(11, &[(0, [2.5, 2.0, 3.0])]), a, "the shot flies on: the same light");
		assert_eq!(b.step(11, &[(0, [2.5, 2.0, 3.0])]), a, "the same field again");
		let c = b.step(12, &[(0, [40.0, 2.0, 3.0])]);
		assert_ne!(c, a, "a jump is a new light");
		assert!(b.step(13, &[]).is_empty());
		assert_ne!(b.step(14, &[(0, [40.0, 2.0, 3.0])]), c, "freed and taken again: new");
	}

	#[test]
	fn a_field_going_back_starts_afresh() {
		let mut b = Births::default();
		let a = b.step(50, &[(3, [0.0; 3])]);
		assert_ne!(b.step(20, &[(3, [0.0; 3])]), a);
	}

	#[test]
	fn slots_and_domes_become_points_and_blasts() {
		let mut t: crate::dynlights::Table = [None; LIGHT_SLOTS];
		t[2] = Some(PointLight { rgb: [0.45, 0.2, 1.0], intensity: 0.0, pos: [1.0, 2.0, 3.0], radius: 5.0 });
		let (s, b) = points(&t, &[7], &[[5.0, 5.0, 0.0]], &[9]);
		assert_eq!(s, vec![ShotPoint { tag: TAG_SLOT, id: 7, pos: [1.0, 2.0, 3.0], rgb: Some([0.45, 0.2, 1.0]) }, ShotPoint { tag: TAG_BLAST, id: 9, pos: [5.0, 5.0, 0.0], rgb: None }]);
		assert_eq!(b, vec![BlastPoint { id: 9, pos: [5.0, 5.0, 0.0], size: BLAST_SIZE }]);
	}

	/// Review 19 B m2: a level change forgets every dome header; a header drawn by a non-dome record is dropped at once.
	#[test]
	fn dome_headers_follow_the_level_and_the_class() {
		let mut d = (u32::MAX, Vec::new());
		step_domes(&mut d, 1, [(0x0145_0280, true), (0x0150_0000, false)].into_iter());
		assert_eq!(d.1, vec![(0x0145_0280, 0)]);
		step_domes(&mut d, 1, std::iter::empty());
		assert_eq!(d.1, vec![(0x0145_0280, 1)], "not drawn: kept, one older");
		step_domes(&mut d, 1, [(0x0145_0280, false)].into_iter());
		assert!(d.1.is_empty(), "the header now draws another class");
		step_domes(&mut d, 1, [(0x0145_0280, true)].into_iter());
		step_domes(&mut d, 2, std::iter::empty());
		assert!(d.1.is_empty() && d.0 == 2, "a new level starts empty");
		step_domes(&mut d, 2, [(7, true)].into_iter());
		for _ in 0..DOME_KEEP {
			step_domes(&mut d, 2, std::iter::empty());
		}
		assert!(d.1.is_empty(), "aged out");
	}

	/// Review 19 B m3: the pack makes the craters itself exactly when the engine's blast fire does not.
	#[test]
	fn craters_come_from_one_side_only() {
		assert!(engine_craters(true, true));
		assert!(!engine_craters(true, false) && !engine_craters(false, true) && !engine_craters(false, false));
		let mut b = Births::default();
		let d = [(0x100, [1.0, 2.0, 3.0])];
		let before = b.next;
		let ids = b.step(5, &d);
		assert_eq!(born(&d, &ids, before), vec![[1.0, 2.0, 3.0]], "a new dome is born");
		let before = b.next;
		let ids = b.step(6, &d);
		assert!(born(&d, &ids, before).is_empty(), "the same dome next field is no new crater");
	}

	#[test]
	fn rows_name_both_tags() {
		assert!(SHOTS.iter().any(|r| r.src == ShotSrc::Point(TAG_SLOT)) && SHOTS.iter().any(|r| r.src == ShotSrc::Point(TAG_BLAST)));
	}
}
