//! A one-field R3 progression request. Never change the native version, XP,
//! level thresholds, inventory ownership or card. The game samples the active
//! record during its update. Restore it before snapshotting or drawing menus.
use crate::addrs::{u32_at, CUR_LEVEL};
use std::sync::Mutex;

const COMMAND: u32 = 0xe5_0000;
const STRIDE: u32 = 240;
const POWER: u32 = 0x6c;
/// A word equal in V1 and the version (a radius: 5.0 / 6.0 on
/// four families) or not a positive float (an id, 0) is not damage and is never touched.
const DAMAGE: [u32; 4] = [0x6c, 0x70, 0x74, 0x78];
const N: usize = crate::arsenal::ALL.len();

#[derive(Copy, Clone, Default)]
struct Request {
	base: u8,
	id: u8,
	bought: u8,
	total: u8,
	/// Levels 9 / 10 (extended word): damage cells beyond V8's, 0..=255 = none..all of them bought.
	bonus: u8,
	/// [b73 A] "Grid damage" (span word): 0..=254 = how far the damage cells carry the weapon from V1's damage to its version's.
	span: Option<u8>,
}
static PENDING: Mutex<(u64, [Request; N])> = Mutex::new((0, [Request { base: 0, id: 0, bought: 0, total: 0, bonus: 0, span: None }; N]));
/// The most the cells of grid levels 9 / 10 add over the V8 record, as a fraction of it (all of them bought).
const BONUS_MAX: f32 = 0.5;
/// Bit 7 of the word's total byte: the byte before it is the bonus fraction, not the bought count (all V8 cells are bought then).
const EXTENDED: u8 = 0x80;
/// [b73 A] Total byte 0x7f: a span word (the byte before it = the V1 -> version fraction). Build 72 and older refuse it (total > 64).
const SPAN: u8 = 0x7f;

pub fn command(reference: u32, word: u32) -> Option<bool> {
	if reference != COMMAND { return None }
	let [base, id, mut bought, mut total] = word.to_le_bytes();
	let mut bonus = 0;
	let mut span = None;
	if total == SPAN {
		span = Some(bought.min(254));
		(bought, total) = (0, 0);
	} else if total & EXTENDED != 0 {
		total &= !EXTENDED;
		(bonus, bought) = (bought, total);
		if bonus == 0 { return Some(false) }
	}
	let Some(slot) = crate::arsenal::ALL.iter().position(|f| f.base == base && f.records.contains(&id))
	else { return Some(false) };
	if id == 0 || total > 64 || bought > total { return Some(false) }
	let mut pending = PENDING.lock().unwrap_or_else(|e| e.into_inner());
	let tick = rac_engine::omni::tick_no();
	if pending.0 != tick { *pending = (tick, [Request::default(); N]); }
	pending.1[slot] = Request { base, id, bought, total, bonus, span };
	Some(true)
}

pub struct Applied {
	level: Option<u32>,
	patches: [(u32, u32, u32); 4 * N],
	count: usize,
}

impl Default for Applied {
	fn default() -> Self { Self { level: None, patches: [(0, 0, 0); 4 * N], count: 0 } }
}

impl Applied {
	fn push(&mut self, at: u32, src: u32, dst: u32) {
		if src != dst && self.count < self.patches.len() {
			self.patches[self.count] = (at, src, dst);
			self.count += 1;
		}
	}

	/// Only undo our own write. A level load or retail move wins.
	pub fn restore(self, ram: &mut [u8]) {
		if self.count == 0 || self.level != u32_at(ram, CUR_LEVEL) { return }
		for &(p, original, placed) in &self.patches[..self.count] {
			if u32_at(ram, p) == Some(placed) {
				ram[p as usize..p as usize + 4].copy_from_slice(&original.to_le_bytes());
			}
		}
	}
}

/// A damage-like word: a positive finite float below 1e7 (not 0, not an id or a small integer).
fn plausible(w: u32) -> Option<f32> {
	let f = f32::from_bits(w);
	(f.is_finite() && f > 0.0 && f < 1.0e7 && (w >> 23) & 0xff != 0).then_some(f)
}

/// [b73 A] The damage words of the active record `rec`: (address, word, value, V1's value when it is a float). Words equal in V1
/// (a radius) are left out.
fn damage_words(ram: &[u8], rec: u32, v1: u32) -> impl Iterator<Item = (u32, u32, f32, Option<f32>)> + '_ {
	DAMAGE.into_iter().filter_map(move |o| {
		let w = u32_at(ram, rec + o)?;
		let b = plausible(w)?;
		let a = u32_at(ram, v1 + o).and_then(plausible);
		(a != Some(b)).then_some((rec + o, w, b, a))
	})
}

/// Full investment is represented by NO edit, even for forms whose retail
/// power falls, or jumps tenfold on the first Omega purchase.
/// [b73 A] Span word ("Grid damage"): every damage word of the version goes s of the way from V1's word to its own (s = 0 = V1's
/// hits); a word V1 lacks follows the main power's ratio. Bonus word (levels 9 / 10 past V8): every damage word x (1 + BONUS_MAX *
/// bonus). Old partial word (no sender since b73): +0x6c only, the final fifth.
fn adjustment(ram: &[u8], table: u32, req: Request, out: &mut Applied) -> Option<()> {
	if (req.bought >= req.total && req.bonus == 0 && req.span.is_none()) || *ram.get(0x142ca0 + req.base as usize)? == 0
		|| *ram.get(0x1425c0 + req.base as usize)? != req.id { return None }
	let (family, version) = crate::arsenal::record(req.id.into())?;
	if family.base != req.base || version < 2 || (req.bonus != 0 && version != 8) { return None }
	let prev = table + STRIDE * u32::from(family.records[version as usize - 2]);
	let rec = table + STRIDE * u32::from(req.id);
	if u32_at(ram, prev + 0x46)? as u16 != u16::from(req.id)
		|| u32_at(ram, rec)? as u16 != 1 + ((version as u16 - 1) << 8) { return None }
	let src = u32_at(ram, rec + POWER)?;
	let max = f32::from_bits(src);
	let old = f32::from_bits(u32_at(ram, prev + POWER)?);
	if !max.is_finite() || !old.is_finite() || max <= 0.0 || old <= 0.0 { return None }
	if req.span.is_some() || req.bonus != 0 {
		let v1 = table + STRIDE * u32::from(family.records[0]);
		if u32_at(ram, v1)? as u16 != 1 || u32_at(ram, v1 + 0x46)? as u16 != u16::from(family.records[1]) { return None }
		if let Some(s) = req.span {
			let s = f32::from(s) / 255.0;
			let main = plausible(u32_at(ram, v1 + POWER)?)?;
			let now = main + (max - main) * s;
			for (at, w, b, a) in damage_words(ram, rec, v1) {
				let value = a.map_or(b * now / max, |a| a + (b - a) * s);
				out.push(at, w, value.to_bits());
			}
		} else { // levels 9 / 10: above the V8 record, at most +BONUS_MAX
			let k = 1.0 + BONUS_MAX * f32::from(req.bonus) / 255.0;
			for (at, w, b, _) in damage_words(ram, rec, v1) { out.push(at, w, (b * k).to_bits()); }
		}
		return Some(());
	}
	let start = if old < max { old.max(max * 0.8) } else { max * 0.8 };
	let value = start + (max - start) * (f32::from(req.bought) / f32::from(req.total));
	out.push(rec + POWER, src, value.min(max).to_bits());
	Some(())
}

pub fn begin(ram: &mut [u8]) -> Applied {
	let mut applied = Applied::default();
	let tick = rac_engine::omni::tick_no();
	let requests = {
		let mut pending = PENDING.lock().unwrap_or_else(|e| e.into_inner());
		if tick == 0 || pending.0 != tick { return applied }
		std::mem::take(&mut *pending).1
	};
	if crate::omni_bind::mode(ram) != Some(crate::omni_bind::MODE_PLAY) { return applied }
	let Some(t) = crate::ammo_max::item_table(ram, tick) else { return applied };
	applied.level = u32_at(ram, CUR_LEVEL);
	for r in requests {
		let _ = adjustment(ram, t, r, &mut applied);
	}
	for &(at, _, dst) in &applied.patches[..applied.count] {
		ram[at as usize..at as usize + 4].copy_from_slice(&dst.to_le_bytes());
	}
	applied
}
