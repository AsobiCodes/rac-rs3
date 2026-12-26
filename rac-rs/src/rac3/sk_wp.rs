//! [PC] [b32 SK] Weapons panel "Power" / "Next" computed from the sources the retail page reads (retail fn 0x45c408 [C ramf.bin, Florana user
//! save, disassembled]; its text buffers stay "---" on Veldin, so they cannot be read there):
//! - record = table + 0xf0 * byte[0x1425c0 + weapon] (the current tier's record); tier = rec+1; XP total = i32[0x142de0 + 4 * weapon] >> 5;
//! - LV = tier + 1 (retail "%s %d" with tier + 1);
//! - Next "%s: %d/%d": have = xp - prev, span = rec.0x68 - prev, prev = (tier > 0 && rec.0x68 > 0) ? record(tier - 1).0x68 : 0 (max 0);
//!   span <= 0 prints "Full" (text 0x1606); labels are text ids 0x1604 (Power) / 0x1605 (Next);
//! - Power = (int)(rec.0x6c float * 20) times a factor by weapon id and tier (fn 0x45c270: 0x10 tier 4..7 x2; 0x13 x2; 0x15 tier < 4 x20,
//!   < 8 x13; 0x2f x5; 0x4f tier 2 x2, 3 x3, 4..7 x4; 0x57 tier 1 x1.25, 2 x1.5, 3 x4, 4..7 x10) [C jump tables 0x2ba530 / 0x2ba550].
//! Verified on Florana (Shock Blaster V2: Power 50, Next 147/250) [C ramf.bin]; Veldin weapons from ramv2.bin [I no retail text to compare].

const OWNED: u32 = 0x14_2ca0;
const SLOT: u32 = 0x14_25c0;
const XP: u32 = 0x14_2de0;
const REC: u32 = 0xf0;

fn i32_at(ram: &[u8], a: u32) -> Option<i32> {
	ram.get(a as usize..a as usize + 4).map(|s| i32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

/// (Power, have, span) of base weapon `item` with the record table `t`; None when the weapon is not owned / unreadable.
/// `span` <= 0: the weapon is at its top level ("Full").
pub fn power_next(ram: &[u8], t: u32, item: u32) -> Option<(i32, i32, i32)> {
	if *ram.get((OWNED + item) as usize)? == 0 {
		return None;
	}
	let cur = u32::from(*ram.get((SLOT + item) as usize)?);
	let rec = t + REC * cur;
	let tier = u32::from(*ram.get(rec as usize + 1)?);
	let p = power(ram, rec, item)?;
	let top = i32_at(ram, rec + 0x68)?;
	let prev = if top > 0 && tier > 0 {
		// The returning items jump between tables at V2 and V3.
		let (family, version) = crate::arsenal::record(cur)?;
		if u32::from(family.base) != item || version < 2 { return None; }
		let prior = u32::from(family.records[version as usize-2]);
		i32_at(ram, t + REC * prior + 0x68)?.max(0)
	} else { 0 };
	let xp = i32_at(ram, XP + 4 * item)? >> 5;
	Some((p as i32, xp - prev, top - prev))
}

/// The same from a mod with levels of its own (arsenal::own): the real damage of a hit now, and the way to the mod's next level.
fn own_power_next(ram: &[u8], t: u32, item: u32) -> Option<(i32, i32, i32)> {
	let (rec, own) = crate::arsenal::own(item)?;
	Some((own_power(ram, t + REC * rec, item, &own)?.round() as i32, own.have as i32, own.span as i32))
}

/// The "Power" of a weapon of a mod, `rec` = the record of its version. The mod counts its bonuses once: `hit` is the finished damage. One that
/// gives only the factor writes the finished damage into the record while the game runs and takes it out when it rests: the factor counts then only.
pub fn own_power(ram: &[u8], rec: u32, item: u32, own: &rac_engine::omni::hud_items::Own) -> Option<f32> {
	if let Some(hit) = own.hit {
		return Some(page_power(item, own.version - 1, hit));
	}
	let plays = crate::omni_bind::mode(ram) == Some(crate::omni_bind::MODE_PLAY);
	Some(power(ram, rec, item)? * if plays { 1.0 } else { own.factor })
}

/// The game's own "Power" of one record of base weapon `item`: the damage of a hit times what a whole shot does with it (more hits, more
/// parts). It never goes down from level to level; the bare damage of a hit does (Plasma Coil V4 210, Plasma Storm V5 150).
pub fn power(ram: &[u8], rec: u32, item: u32) -> Option<f32> {
	let tier = *ram.get(rec as usize + 1)?;
	Some(page_power(item, tier, f32::from_bits(i32_at(ram, rec + 0x6c)? as u32)))
}

fn page_power(item: u32, tier: u8, hit: f32) -> f32 {
	hit * 20.0 * match (item, tier) {
		(0x10, 4..=7) | (0x13, _) => 2.0,
		(0x15, 0..=3) => 20.0,
		(0x15, 4..=7) => 13.0,
		(0x2f, _) => 5.0,
		(0x4f, 2) => 2.0,
		(0x4f, 3) => 3.0,
		(0x4f, 4..=7) => 4.0,
		(0x57, 1) => 1.25,
		(0x57, 2) => 1.5,
		(0x57, 3) => 4.0,
		(0x57, 4..=7) => 10.0,
		_ => 1.0,
	}
}

/// The panel lines "Power: 50" and "Next: 147/250" (or "Next: Full") with the game-language labels from the text table (ids 0x1604 /
/// 0x1605 / 0x1606, `names` = the table), None when the weapon has no readable record.
pub fn lines(ram: &[u8], t: u32, names: Option<(u32, u32)>, item: u32) -> Option<(String, String)> {
	let (p, have, span) = own_power_next(ram, t, item).or_else(|| power_next(ram, t, item))?;
	let word = |id: u32, d: &str| names.and_then(|(s, n)| crate::pause_root::text(ram, s, n, id)).filter(|w| !w.is_empty()).unwrap_or_else(|| d.to_string());
	let next = if span > 0 { format!("{}: {have}/{span}", word(0x1605, "Next")) } else { format!("{}: {}", word(0x1605, "Next"), word(0x1606, "Full")) };
	Some((format!("{}: {p}", word(0x1604, "Power")), next))
}

#[cfg(test)]
mod tests {
	use super::*;

	fn dump(name: &str) -> Option<Vec<u8>> {
		std::fs::read(format!("./notes/b22/MP/{name}")).ok()
	}

	#[test]
	fn florana_equals_the_retail_text() {
		let Some(r) = dump("ramf.bin") else { return };
		// retail on Florana (Shock Blaster V2, item 0x27): "Power: 50", "Next: 147/250"
		assert_eq!(power_next(&r, 0x2c_31c0, 0x27), Some((50, 147, 250)));
		assert_eq!(power_next(&r, 0x2c_31c0, 0x77), Some((200, 68, 200)));
		assert_eq!(power_next(&r, 0x2c_31c0, 0x28), None);
	}

	#[test]
	fn veldin_weapons_read_from_the_record() {
		let Some(r) = dump("ramv2.bin") else { return };
		assert_eq!(power_next(&r, 0x2c_5600, 0x11), Some((160, 0, 600)));
		assert_eq!(power_next(&r, 0x2c_5600, 0x57), Some((240, 0, 400)));
	}

	#[test]
	fn returning_weapons_find_their_own_previous_threshold() {
		let mut ram = vec![0u8;0x20_0000];
		let t = 0x18_0000;
		let put = |ram: &mut [u8], at: u32, v: i32| ram[at as usize..at as usize+4].copy_from_slice(&v.to_le_bytes());
		ram[(OWNED+0x11) as usize] = 1;
		ram[(SLOT+0x11) as usize] = 0xae;
		ram[(t+REC*0xae+1) as usize] = 2;
		put(&mut ram, t+REC*0xa1+0x68, 1200);
		put(&mut ram, t+REC*0xad+0x68, 1900);
		put(&mut ram, t+REC*0xae+0x68, 2050);
		put(&mut ram, XP+4*0x11, 1380 << 5);
		assert_eq!(power_next(&ram, t, 0x11), Some((0,180,850)));
	}

	#[test]
	fn the_power_of_a_mod_counts_once() {
		let own = |hit| rac_engine::omni::hud_items::Own { version: 5, factor: 1.12, have: 0, span: 0, max: 325, more: 0, hit, rise: None };
		// N60 V5: 3.5 a hit in the game, 392 with 12 of 100 more, whether the record already holds them or not.
		for held in [3.5f32, 3.92] {
			let mut ram = vec![0u8; 0x400];
			ram[0x101] = 4;
			ram[0x16c..0x170].copy_from_slice(&held.to_le_bytes());
			assert_eq!(own_power(&ram, 0x100, 0x2f, &own(Some(3.92))).unwrap().round(), 392.0);
		}
		let mut ram = vec![0u8; 0x400];
		ram[0x101] = 4;
		ram[0x16c..0x170].copy_from_slice(&3.5f32.to_le_bytes());
		assert_eq!(own_power(&ram, 0x100, 0x2f, &own(None)).unwrap().round(), 392.0, "the short line while the game rests");
	}

	#[test]
	fn the_factors_follow_the_jump_tables() {
		let mut r = vec![0u8; 0x400_0000];
		let t = 0x300_0000u32;
		r[(OWNED + 0x57) as usize] = 1;
		r[(SLOT + 0x57) as usize] = 0x58;
		let rec = (t + REC * 0x58) as usize;
		r[rec + 1] = 4;
		r[rec + 0x6c..rec + 0x70].copy_from_slice(&1.0f32.to_le_bytes());
		r[rec + 0x68..rec + 0x6c].copy_from_slice(&900i32.to_le_bytes());
		r[rec - 0xf0 + 0x68..rec - 0xf0 + 0x6c].copy_from_slice(&400i32.to_le_bytes());
		r[(XP + 4 * 0x57) as usize..(XP + 4 * 0x57) as usize + 4].copy_from_slice(&(500i32 << 5).to_le_bytes());
		assert_eq!(power_next(&r, t, 0x57), Some((200, 100, 500)));
	}
}
