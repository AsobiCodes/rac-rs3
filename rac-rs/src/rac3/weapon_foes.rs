//! Thrown energy of the game's enemies, in the light of our own weapons: a halo, a wake, sparks and a light on the floor. So far the
//! flying disc of map 21 (class, own data and its picture: barriers.rs; the disc itself is drawn by the engine's energyfield.rs).
use super::{WfxPoint, WfxRow, Src, active, mob, point};
use crate::barriers::{DISC as CLASS, DISC_R, DISC_RGB, disc, disc_on};
use rac_engine::viewer::wfx::{look_energy::EnergyTint, look_unit};

pub(super) const DISC: u8 = 147;
const SPARKS: u8 = 148;
/// The solid part of the disc (m).
pub(super) const REACH: f32 = 0.8 * DISC_R;

pub(super) fn rows(out: &mut Vec<WfxRow>) {
	let t = EnergyTint { core: DISC_RGB.map(|v| 0.55 + 0.45 * v), glow: DISC_RGB, spark: [0.86, 0.42, 1.0] };
	for (tag, look) in [(DISC, look_unit::saw("wfx_foe_disc", "Thrown disc", t, REACH)), (SPARKS, look_unit::shed("wfx_foe_shed", "Sparks of a disc", t))] {
		out.push(WfxRow { src: Src::Point(tag), look, hide: false });
	}
}

pub(super) fn sample(ram: &[u8], table: mob::Table, out: &mut Vec<WfxPoint>) {
	if !disc_on() {
		return;
	}
	for rec in table.records() {
		if mob::class_id(ram, rec) != Some(CLASS) || !active(ram, table, rec) {
			continue;
		}
		let Some((pos, _, _, age)) = disc(ram, rec) else { continue };
		out.push(point(DISC, rec, pos));
		// A handful of sparks off the edge every third field, each time from another side.
		if age % 3 == 0 {
			let (s, c) = (age as f32 * 2.4).sin_cos();
			out.push(point(SPARKS, rec ^ age << 24 | 1, [pos[0] + REACH * c, pos[1] + REACH * s, pos[2]]));
		}
	}
}
