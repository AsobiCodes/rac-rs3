//! [b159 CONTROLS2] The interaction the game offers now, and the button it wants for it (vendor, ship, vehicle, talk, lift, Hacker).
//!
//! Retail [C, disassembly + RAM of 29 levels, our notes section 4]: every interaction prompt goes through one function,
//! claim(slot, owner, text id, life, x, y, z) (level 1: 0x4724f8, once per level at another address). Its record (28 bytes a slot, slot
//! 0 = play): +0 owner (0 = free), +4 text id (stays after the end), +8 life (1 = renewed every field, longer = a timed hint). The
//! caller tests "claimed AND Triangle newly pressed" in the same field. The text of the id starts with the button's glyph byte:
//! 0x12 Triangle nearly always, 0x10 Cross for the talks. Owner 5 with id 0 holds the box and offers nothing.
//! Only read here. The key itself ends in the pad word like every other key.
use crate::{menu_sites, nm3_hand, pause_root::rd, situation};
use rac_engine::input::kbm::{self, Offer, Play};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

/// The start of the claim function; None = an address half that differs per level.
const HEAD: [Option<u32>; 11] = [
	Some(0x2402_001c), Some(0x27bd_ffc0), Some(0x0082_2018), None, Some(0xffb0_0000), None,
	Some(0xffb1_0008), Some(0xffb2_0010), Some(0x00c0_882d), Some(0xffb5_0028), Some(0x0083_8021),
];
/// The function's length, the `lui` / `addiu` of the record and the first call of the text lookup inside it.
const LEN: u32 = 0xf8;
const REC_HI: u32 = 0xc;
const REC_LO: u32 = 0x14;
const LOOKUP: u32 = 0x74;
/// Level code (a second copy above it uses the same record: levels 21, 31, 34, 35).
const CODE: std::ops::Range<usize> = 0x10_0000..0x60_0000;
/// Fields between two searches while a level has no such code yet.
const RESCAN: u64 = 50;
/// A prompt the caller renews every field has life 1; 2 is one field of margin. Timed hints have 0x96.
const LIFE: std::ops::RangeInclusive<u32> = 1..=2;

fn head_at(ram: &[u8], a: usize) -> bool {
	HEAD.iter().enumerate().all(|(k, w)| w.is_none_or(|w| rd(ram, (a + 4 * k) as u32) == Some(w)))
}

fn scan(ram: &[u8]) -> Option<u32> {
	let first = HEAD[0]?.to_le_bytes();
	let code = ram.get(CODE)?;
	code.chunks_exact(4).enumerate().filter(|(_, w)| **w == first).map(|(i, _)| CODE.start + 4 * i).find(|&a| head_at(ram, a)).map(|a| a as u32)
}

fn button(glyph: u8) -> Option<u16> {
	Some(match glyph { 0x10 => 0x40, 0x11 => 0x20, 0x12 => 0x10, 0x13 => 0x80, _ => return None })
}

/// The first byte of text `id` in the bank the claim function's own lookup reads.
fn first_byte(ram: &[u8], func: u32, id: u32) -> Option<u8> {
	let r = |a| rd(ram, a).unwrap_or_default();
	if r(func + LOOKUP) >> 26 != 3 { return None; }
	let (bank, n) = menu_sites::bank_for_get(ram, nm3_hand::jal_of(&r, func + LOOKUP))?;
	let row = (0..n).map(|k| bank + 16 * k).find(|&row| rd(ram, row + 4) == Some(id))?;
	ram.get(rd(ram, row)? as usize).copied()
}

#[derive(Default)]
pub struct Finder {
	func: u32,
	retry: u64,
	code: u64,
	/// The last text id looked up and its button (the bank has ~3900 rows).
	text: Option<(u32, Option<u16>)>,
}

impl Finder {
	/// The button the offered interaction wants this field; `code` changes when new level code arrived.
	pub fn offered(&mut self, ram: &[u8], field: u64, code: u64) -> Option<u16> {
		if self.code != code || (self.func != 0 && !head_at(ram, self.func as usize)) {
			*self = Finder { code, retry: 0, ..Default::default() };
		}
		if self.func == 0 {
			if field < self.retry { return None; }
			let Some(f) = scan(ram) else { self.retry = field + RESCAN; return None };
			self.func = f;
		}
		let r = |a| rd(ram, a).unwrap_or_default();
		let rec = nm3_hand::hi_lo(&r, self.func + REC_HI, self.func + REC_LO);
		let (owner, id, life) = (rd(ram, rec)?, rd(ram, rec + 4)?, rd(ram, rec + 8)?);
		if owner == 0 || id == 0 || !LIFE.contains(&life) { return None; }
		if self.text.is_none_or(|(i, _)| i != id) {
			self.text = Some((id, first_byte(ram, self.func, id).and_then(button)));
		}
		self.text?.1
	}
}

static FINDER: Mutex<Option<Finder>> = Mutex::new(None);
/// The claim function of this level (0 = not found), for `from_claim`.
static FUNC: AtomicU32 = AtomicU32::new(0);

/// Game thread, once per field before the pad is made (game.rs): the situation and the offer for the engine's key evaluation. A press
/// only counts in a field in which the game renews the prompt. `swap`: Cross and Circle change places on the pad after the keys
/// (button_swap.rs), so the offered button is handed over the other way round.
pub fn publish(ram: &[u8], field: u64, frozen: bool, swap: bool) {
	let sit = situation::of(ram);
	// A ride has rows of its own for getting out (Triangle, kbm_table.rs).
	let offer = if frozen || situation::riding(sit) {
		Offer::Nothing
	} else {
		let mut g = FINDER.lock().unwrap_or_else(|e| e.into_inner());
		let f = g.get_or_insert_with(Finder::default);
		let v = f.offered(ram, field, crate::modern_open::code_gen());
		FUNC.store(f.func, Ordering::Relaxed);
		match v {
			Some(b) => Offer::Button(crate::button_swap::swap(b, swap)),
			// No claim function in this level's code: not known, the engine presses the table's fallback.
			None if f.func == 0 => Offer::Unknown,
			None => Offer::Nothing,
		}
	};
	kbm::set_play(Play { sit, offer, steer_ad: false });
}

/// Game thread, after `publish`: a prompt in reach wants this button; the player sits in a ride (Triangle gets him out).
pub fn wants(button: u16) -> (bool, bool) {
	let p = kbm::play();
	(p.offer == Offer::Button(button), situation::riding(p.sit))
}

/// The id of the text at `ptr` in the bank, for a text that does not come through the lookup (the help tips). The last answer is kept.
pub fn text_id(ram: &[u8], ptr: u32) -> Option<u32> {
	static LAST: Mutex<(u32, u32, Option<u32>)> = Mutex::new((0, 0, None));
	let func = FUNC.load(Ordering::Relaxed);
	if func == 0 || !head_at(ram, func as usize) { return None; }
	let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
	if (last.0, last.1) != (func, ptr) {
		let r = |a| rd(ram, a).unwrap_or_default();
		let row = menu_sites::bank_for_get(ram, nm3_hand::jal_of(&r, func + LOOKUP))
			.and_then(|(bank, n)| (0..n).map(|k| bank + 16 * k).find(|&row| rd(ram, row) == Some(ptr)));
		*last = (func, ptr, row.and_then(|row| rd(ram, row + 4)));
	}
	last.2
}

/// Whether a text lookup returning to `ret` was made by the claim function: that text IS the interaction prompt (prompt_kind.rs).
pub fn from_claim(ret: u32) -> bool {
	within(FUNC.load(Ordering::Relaxed), ret)
}

fn within(func: u32, ret: u32) -> bool {
	func != 0 && (func..func + LEN).contains(&ret)
}

#[cfg(test)]
mod tests {
	use super::*;

	const FUNC: usize = 0x44_0028;
	const REC: usize = 0x2d_09b0;

	fn wr(ram: &mut [u8], a: usize, v: u32) {
		ram[a..a + 4].copy_from_slice(&v.to_le_bytes());
	}

	/// The claim function, the lookup, its finder and a two-text bank, as on level 3 (save 0010: an armour vendor).
	fn ram() -> Vec<u8> {
		let mut m = vec![0u8; 0x200_0000];
		for (k, w) in HEAD.iter().enumerate() { wr(&mut m, FUNC + 4 * k, w.unwrap_or(0)); }
		wr(&mut m, FUNC + 0xc, 0x3c03_002d);
		wr(&mut m, FUNC + 0x14, 0x2463_09b0);
		let (get, find, info, holder, bank) = (0x40_0000usize, 0x40_0100usize, 0x2e_0000usize, 0x2e_1000usize, 0x1b0_0000usize);
		let jal = |t: usize| 0x0c00_0000 | (t as u32 >> 2);
		wr(&mut m, FUNC + 0x74, jal(get));
		wr(&mut m, get + 8, jal(find));
		wr(&mut m, get + 0x20, 0x3c02_002e);
		wr(&mut m, get + 0x24, 0x8c42_1000);
		wr(&mut m, find, 0x3c02_002e);
		wr(&mut m, find + 12, 0x2442_0000);
		wr(&mut m, find + 16, 0x8c43_002c);
		wr(&mut m, info + 44, 2);
		wr(&mut m, holder, bank as u32);
		for (k, (id, text)) in [(0x8bbu32, &b"\x12 Activate Armor Vendor\0"[..]), (0x15f3, &b"\x10 Talk / \x12 Abort\0"[..])].into_iter().enumerate() {
			let at = bank + 0x100 + 0x40 * k;
			wr(&mut m, bank + 16 * k, at as u32);
			wr(&mut m, bank + 16 * k + 4, id);
			wr(&mut m, bank + 16 * k + 8, u32::MAX);
			m[at..at + text.len()].copy_from_slice(text);
		}
		m
	}

	fn claim(m: &mut [u8], owner: u32, id: u32, life: u32) {
		for (k, v) in [owner, id, life].into_iter().enumerate() { wr(m, REC + 4 * k, v); }
	}

	#[test]
	fn the_live_prompt_names_its_own_button() {
		let mut m = ram();
		let mut f = Finder::default();
		assert_eq!(f.offered(&m, 0, 1), None, "nothing claimed");
		claim(&mut m, 1, 0x8bb, 1);
		assert_eq!(f.offered(&m, 1, 1), Some(0x10));
		claim(&mut m, 0x10, 0x15f3, 1);
		assert_eq!(f.offered(&m, 2, 1), Some(0x40), "a talk is Cross");
	}

	#[test]
	fn old_text_blockers_and_timed_hints_offer_nothing() {
		let mut m = ram();
		let mut f = Finder::default();
		for (owner, id, life) in [(0, 0x8bb, 0), (5, 0, 1), (15, 0x8bb, 0x96), (1, 0x777, 1)] {
			claim(&mut m, owner, id, life);
			assert_eq!(f.offered(&m, 0, 1), None, "{owner} {id:#x} {life:#x}");
		}
	}

	#[test]
	fn a_level_change_drops_the_old_address() {
		let mut m = ram();
		let mut f = Finder::default();
		claim(&mut m, 1, 0x8bb, 1);
		assert_eq!(f.offered(&m, 0, 1), Some(0x10));
		wr(&mut m, FUNC, 0);
		assert_eq!(f.offered(&m, 1, 2), None);
		wr(&mut m, FUNC, HEAD[0].unwrap());
		assert_eq!(f.offered(&m, 2, 2), None, "the next search waits");
		assert_eq!(f.offered(&m, 1 + RESCAN, 2), Some(0x10));
	}

	#[test]
	fn a_lookup_by_the_claim_function_is_known_by_its_return_address() {
		assert!(within(FUNC as u32, FUNC as u32 + LOOKUP + 8));
		assert!(!within(FUNC as u32, FUNC as u32 + LEN));
		assert!(!within(0, 8), "no level code yet");
	}
}
