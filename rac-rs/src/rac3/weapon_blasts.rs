//! [b73 E] PAL explosions of the player's own shots. The game spawns a blast dome, moby class 0x0070, where a shot
//! explodes [C b59 97.ram, field 114: five drawn 0x0070 domes ~10 m out beside three live RY3NO missiles]. A dome that
//! appears within `NEAR` m of a shot the tracker followed (this field or the last few) is that weapon's blast: ONE point
//! on the dome's first field, so the kit's Birth parts fire once. A pause, a Quick Select change or a level change makes
//! no new dome, so it makes no blast (a shot leaving the feed would, as a Death part).
use super::{
	WfxPoint, active, mob, point,
	tracks::{Tracks, valid},
};
use crate::arsenal::ALL;
use rac_engine::viewer::wfx::{
	look_blast::{self, Blast, FIRE},
	rows::Look,
};

/// The game's blast dome (see the file head).
const DOME: u16 = 0x0070;
/// Row tags: 64 + family index (0..31 muzzles, 32..63 shots in flight).
pub(super) const TAG: u8 = 64;
/// Shots that end WITHOUT a dome (the Nitro Launcher at V1 and V5, saves 0008 and 0230): the whole explosion is ours, fire ball included.
/// Row tags `BARE` + family index.
pub(super) const BARE: u8 = 160;
/// Fields a dome may still come after the shot's end.
const WAIT: u64 = 2;
/// Fields from the Nitro shot's end to its detonation: the game first draws rings that shrink to the place (0008: end at field 80,
/// rings 82..88, sparks from 90 on).
const FUSE: u64 = 9;
/// The upgraded one (V5, 0230) takes longer: end at 57, sparks from 70 on. V2..V4 not seen [?].
const FUSE_V5: u64 = 12;
/// Metres between a followed shot's last place and the dome's centre.
const NEAR: f32 = 5.0;

const fn blast(r: f32, ground: bool, smoke: f32) -> Blast {
	Blast {
		r,
		fireball: false,
		ground,
		smoke,
	}
}

/// The families whose shots explode, with their blast. The game draws its own fireball; the kit adds the flash, ring,
/// sparks, debris, embers, smoke, scorch and light (`fireball: false`). Sizes from the retail domes' reach [I].
pub(super) fn spec(base: u8) -> Option<(&'static str, Blast)> {
	Some(match base {
		0x3f => ("r3 annihilator blast", blast(3.0, false, 0.8)),
		0x97 => ("r3 ry3no blast", blast(4.0, false, 0.6)),
		0x77 => ("r3 nitro blast", blast(3.5, true, 1.0)),
		0x13 => ("r3 bouncer blast", blast(2.0, true, 0.5)),
		_ => return None,
	})
}

/// The blast look of family `i` (tuning prefix `<family key>_blast`), or None for a family whose shots do not explode.
pub(super) fn look(i: usize) -> Option<&'static Look> {
	let f = ALL.get(i)?;
	let (name, b) = spec(f.base)?;
	Some(look_blast::blast_lit(&format!("{}_blast", f.key), name, FIRE, b, 7.4))
}

/// The same blast for a shot without a dome: with its own fire ball, more smoke and a stronger light.
pub(super) fn bare(i: usize) -> Option<&'static Look> {
	let f = ALL.get(i)?;
	let (name, b) = spec(f.base)?;
	let full = Blast { r: b.r * 1.15, fireball: true, ground: false, smoke: b.smoke.max(0.8) };
	Some(look_blast::blast_rich(&format!("{}_bare", f.key), name, FIRE, full, 7.4))
}

#[derive(Default)]
pub(super) struct Blasts {
	/// Ended shots that no dome has claimed yet: (field, family, place).
	open: Vec<(u64, u8, [f32; 3])>,
	serial: u32,
	stamp: Option<(u32, u32)>,
	seen: Vec<u32>,
	next: Vec<u32>,
}

impl Blasts {
	pub fn sample(&mut self, ram: &[u8], table: mob::Table, level: u32, field: u64, tracks: &Tracks, out: &mut Vec<WfxPoint>) {
		if self.stamp == Some((level, table.start)) {
			let ends = tracks.gone().iter().filter(|g| {
				let base = ALL[g.0 as usize].base;
				spec(base).is_some() && base != 0x13 && crate::weapon_options::enabled(g.0 as usize)
			});
			let first = self.open.len();
			self.open.extend(ends.map(|g| (field, g.0, g.1)));
			for o in &self.open[first..] {
				crate::blast_layers::own(field, level, o.2);
			}
		} else {
			self.open.clear();
		}
		// A new level or moby table: take what is there as old, make no blast.
		let fresh = self.stamp != Some((level, table.start));
		self.stamp = Some((level, table.start));
		self.next.clear();
		for rec in (table.own_end..table.end).step_by(256) {
			if mob::class_id(ram, rec) != Some(DOME) || !active(ram, table, rec) {
				continue;
			}
			self.next.push(rec);
			if fresh || self.seen.contains(&rec) {
				continue;
			}
			let Some(pos) = mob::position(ram, rec).filter(|p| valid(*p)) else {
				continue;
			};
			let owner = tracks.near(pos, NEAR);
			// A new PAL dome and a successful weapon association are separate
			// observations. Log both even if a different actor caused the blast.
			if super::hits::log() {
				eprintln!("[wfx dome] field {field} class 0070 rec {rec:08x} at {pos:.2?} near_track={}", owner.is_some());
			}
			self.open.retain(|o| (0..3).map(|k| (o.2[k] - pos[k]).powi(2)).sum::<f32>() > NEAR * NEAR);
			let Some((i, class)) = owner else { continue };
			let Some(f) = ALL.get(i as usize) else { continue };
			if spec(f.base).is_none() || !crate::weapon_options::enabled(i as usize) {
				continue;
			}
			// The last upgrade uses a smaller query. Trigger once on the observed
			// dome, never on an ammo change or every rocket retirement.
			out.push(point(if class == 0x1dce { 132 } else { TAG + i }, rec, pos));
			if super::hits::log() {
				eprintln!("[wfx blast] family {:02x} class {class:04x} dome {rec:08x} at {pos:.2?} field {field}", f.base);
			}
		}
		std::mem::swap(&mut self.seen, &mut self.next);
		self.open_ends(ram, field, out);
	}

	/// The shots whose dome did not come: our own explosion at the shot's last place.
	fn open_ends(&mut self, ram: &[u8], field: u64, out: &mut Vec<WfxPoint>) {
		let fuse = if crate::arsenal::held(ram).is_some_and(|(f, v)| f.base == 0x77 && v >= 5) { FUSE_V5 } else { FUSE };
		let mut k = 0;
		while k < self.open.len() {
			let (born, i, mut pos) = self.open[k];
			let nitro = ALL[i as usize].base == 0x77;
			if field < born + if nitro { fuse } else { WAIT } {
				if nitro {
					// The charge glows on at its place until it goes off.
					let mut glow = point(32 + i, 0x2000_0000 | born as u32, [pos[0], pos[1], pos[2] + 0.25]);
					glow.normal = Some([1.0, 0.0, 0.0]);
					out.push(glow);
				}
				k += 1;
				continue;
			}
			self.open.swap_remove(k);
			pos[2] += 0.6;
			self.serial = self.serial.wrapping_add(1);
			out.push(point(BARE + i, 0x4000_0000 | self.serial, pos));
			if super::hits::log() {
				eprintln!("[wfx blast] family {:02x} without a dome at {pos:.2?} field {field}", ALL[i as usize].base);
			}
		}
	}
}
