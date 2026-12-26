//! PAL item families from the table's +0x46 next-record links, not model IDs.
//! The five old vendors' V2 and V3 entries are each in a different part of
//! the table. RY3NO ends at V5. The wrench and the ammo sentinel aren't guns.
use crate::addrs::u32_at;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Aim {
	/// The held-item loop consumes a point and a direction.
	Direct,
	/// Choose a location along the sight, without snapping it to an enemy.
	Place,
	/// Let the game's multiple-target, area and melee routines run unchanged.
	Retail,
}

use Aim::{Direct, Place, Retail};

#[derive(Clone, Copy, Debug)]
pub struct Family {
	pub base: u8,
	pub name: &'static str,
	pub key: &'static str,
	pub aim: Aim,
	pub records: [u8; 8],
}

const fn family(base: u8, name: &'static str, key: &'static str, aim: Aim) -> Family {
	let (second, third) = match base {
		0x10 => (0xa0, 0xba),
		0x11 => (0xa1, 0xae),
		0x13 => (0xa6, 0xb4),
		0x15 => (0xa2, 0xa8),
		0x16 => (0xa7, 0xc0),
		_ => (base + 1, base + 2),
	};
	let mut records = [base, second, third, third+1, third+2, third+3, third+4, third+5];
	if base == 0x97 { records = [base, second, third, third+1, third+2, 0, 0, 0]; }
	Family { base, name, key, aim, records }
}

pub static ALL: [Family; 20] = [
	family(0x27, "Shock Blaster", "wfx_shock", Direct),
	family(0x2f, "N60 Storm", "wfx_storm", Direct),
	family(0x37, "Infector", "wfx_infector", Direct),
	family(0x3f, "Annihilator", "wfx_rocket", Direct),
	family(0x47, "Spitting Hydra", "wfx_hydra", Retail),
	family(0x4f, "Disc Blade Gun", "wfx_disc", Direct),
	family(0x57, "Agents of Doom", "wfx_agents", Place),
	family(0x5f, "Rift Inducer", "wfx_rift", Direct),
	family(0x67, "Holo Shield Glove", "wfx_holo", Place),
	family(0x6f, "Flux Rifle", "wfx_flux", Direct),
	family(0x77, "Nitro Launcher", "wfx_nitro", Direct),
	family(0x7f, "Plasma Whip", "wfx_whip", Retail),
	family(0x87, "Suck Cannon", "wfx_suck", Direct),
	family(0x8f, "Qwack-O-Ray", "wfx_qwack", Direct),
	family(0x97, "RY3NO", "wfx_ryno", Retail),
	family(0x10, "Plasma Coil", "wfx_coil", Direct),
	family(0x11, "Lava Gun", "wfx_lava", Direct),
	family(0x13, "Bouncer", "wfx_bouncer", Direct),
	family(0x15, "Miniturret Glove", "wfx_turret", Place),
	family(0x16, "Shield Charger", "wfx_shield", Retail),
];

const LOOKUP: [(u8, u8); 256] = {
	let mut lookup = [(u8::MAX, 0); 256];
	let mut i = 0;
	while i < ALL.len() {
		let mut j = 0;
		while j < 8 {
			let id = ALL[i].records[j] as usize;
			if id != 0 {
				assert!(lookup[id].0 == u8::MAX);
				lookup[id] = (i as u8, j as u8 + 1);
			}
			j += 1;
		}
		i += 1;
	}
	lookup
};

/// Family and one-based version. Never wrap a script-supplied ID into a gun.
pub fn record(id: u32) -> Option<(&'static Family, u8)> {
	let &(i, version) = LOOKUP.get(id as usize)?;
	Some((ALL.get(i as usize)?, version))
}

/// A mod's own numbers for base weapon `item` and the record of the version it really has. While the pause page is open the game's memory holds
/// the game's own version, which may be an older one.
pub fn own(item: u32) -> Option<(u32, rac_engine::omni::hud_items::Own)> {
	let own = rac_engine::omni::hud_items::get(item)?.own?;
	let (family, _) = record(item).filter(|(f, _)| u32::from(f.base) == item)?;
	let rec = u32::from(*family.records.get(usize::from(own.version) - 1)?);
	(rec != 0).then_some((rec, own))
}

/// The level a mod gives an item ("LV 50"), the only one a page may write then.
pub fn own_level(item: u32) -> Option<String> {
	let (f, _) = record(item)?;
	rac_engine::omni::hud_items::get(f.base.into()).map(|own| rac_engine::ui::slant_style::level_text(&own.label))
}

/// A weapon's name without the version the game writes behind it ("N60 Storm V4"): beside a mod's level it would be a second one.
pub fn bare_name(name: &str) -> &str {
	name.rsplit_once(" V").filter(|(_, v)| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit())).map_or(name, |(n, _)| n)
}

/// The version of base weapon `item`: the one a mod says, else the one in the game's memory.
pub fn version(ram: &[u8], item: u32) -> Option<u8> {
	own(item).map(|(_, o)| o.version).or_else(|| current(ram, item).map(|(_, v)| v))
}

/// The rounds of base weapon `item` when the game's memory holds `n`: the ones that wait outside of the game's magazine belong to them.
pub fn rounds(item: u32, n: u32) -> u32 {
	own(item).map_or(n, |(_, o)| n.saturating_add(o.more))
}

pub fn current(ram: &[u8], id: u32) -> Option<(&'static Family, u8)> {
	let (f, v) = record(id)?;
	if id != u32::from(f.base) { return Some((f, v)); }
	let mapped = *ram.get(0x14_25c0 + f.base as usize)?;
	record(mapped.into()).filter(|(cur, _)| cur.base == f.base)
}

pub fn held(ram: &[u8]) -> Option<(&'static Family, u8)> {
	current(ram, u32_at(ram, crate::weapon_keys::IN_HAND as u32)?)
}

pub fn same(a: u32, b: u32) -> bool {
	if a == b { return a != 0; }
	let wrench = |v| matches!(v, 9 | 0xa4 | 0xa5 | 0xc6..=0xca);
	if wrench(a) && wrench(b) { return true; }
	matches!((record(a), record(b)), (Some((x, _)), Some((y, _))) if x.base == y.base)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn links_are_unique_and_reversible() {
		assert_eq!((0..256).filter(|&id| record(id).is_some()).count(), 157);
		for f in &ALL {
			for (i, &id) in f.records.iter().enumerate().filter(|(_, x)| **x != 0) {
				assert!(same(f.base.into(), id.into()) && same(id.into(), f.base.into()));
				assert_eq!(record(id.into()).unwrap().1 as usize, i+1);
			}
		}
		assert!(same(0x2f, 0x33) && same(0x10, 0xbf) && same(0x09, 0xca));
		assert!(!same(0x10, 0x11) && !same(0x0c, 0x10) && !same(0x97, 0x9c));
		assert!(!same(0, 0) && record(0x12f).is_none());
	}

	#[test]
	fn a_name_loses_its_version_only() {
		assert_eq!(["N60 Storm V4", "RY3NO", "Agents V", "Mega V12", "V-Gun"].map(bare_name), ["N60 Storm", "RY3NO", "Agents V", "Mega", "V-Gun"]);
	}

	#[test]
	fn hand_and_progress_must_agree() {
		let mut ram = vec![0; 0x1d4c44];
		ram[crate::weapon_keys::IN_HAND] = 0x2f;
		ram[0x1425ef] = 0x33;
		assert_eq!(held(&ram).unwrap().1, 5);
		ram[0x1425ef] = 0xa0;
		assert!(held(&ram).is_none() && held(&ram[..1]).is_none());
	}
}
