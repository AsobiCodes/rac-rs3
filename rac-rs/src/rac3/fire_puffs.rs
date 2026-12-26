//! Bodies set alight. [C, map 22 0x4582e8] A function runs for every enemy whose state holds byte 0x5f, each field: on every bone (list
//! 0x43ee78), with a chance of one half, it makes a particle of kind 4 (0x4699d8) with the start colour 82 a1 05 at alpha 30, end alpha 0,
//! blend 44. That is no fire: seen in the game it is a lime green cloud (acid), so green ones stay the game's. The same kind in warm colours
//! burns on Ratchet (0x4fc258, 0x4ece00) and on burning wreckage (0x32d3b8, 0x2fd258).
//! The upgrade with the two burning wrenches [C, map 22: crate class 1f8, 0x33cb00] runs a timer, hero +0x234 = 1000 fields. While it runs, its
//! object (0x338cc0) lays particles of kind 97 on both wrenches and on his armour every field. Kind 97 is every explosion too, so only those
//! close to him under that timer count (`Worn`).
//! A body that DIES by fire (the burning wrenches kill) [C, map 22: death state byte 0x18 = 1, 0x459df8, then 0x44e538]: each field, on every
//! bone, one particle of kind 0x55 in plain grey 80 80 80, alpha 40 to 0, one in three a small flame, two in three a dark rimmed blob, half
//! of those laid over. The kind has 38 makers in many colours; this one is told by its two growth numbers, equal and opposite (`dying`).
//! Here they are named fire for the engine (`Pack::fire_rows`): it draws its own flames on the body (viewer/firefx_skin.rs) and the
//! game's pictures leave the native layers. Grey and cold particles of the kind stay as they are. Seen on maps 4 and 7: on; RAC_TUNE burn_skin=0 = the game's pictures.
use crate::addrs::u32_at;
use rac_engine::fire_option::{FireKind, FireRow};

pub const KIND: u8 = 4;
/// The engine's type for a kind 97 that burns on him (no kind of the game: they end below 80).
pub const WORN: u8 = 0xf1;
static ROWS: &[FireRow] = &[FireRow { key: KIND as u32, kind: FireKind::Skin, dark: false }, FireRow { key: WORN as u32, kind: FireKind::Worn, dark: false }];

const HERO: u32 = 0x1a_4be0;
const HERO_AT: u32 = 0x1a_71a0;
const TIMER: u32 = 0x234;
/// Metres from his place to the end of a wrench in the swing.
const REACH: f32 = 2.6;

pub fn rows(_level: usize) -> &'static [FireRow] {
	ROWS
}

pub fn enabled() -> bool {
	let g = crate::options::graphics();
	g.lighting != 0 && g.particles && rac_engine::fire_option::enabled() && rac_engine::devtune::f32("burn_skin", 1.) > 0.5
}

static BURNING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether the wrenches burn now (the last field read).
pub fn burning() -> bool {
	BURNING.load(std::sync::atomic::Ordering::Relaxed)
}

/// Where he burns: his place while the timer runs.
pub struct Worn(Option<[f32; 3]>);

fn at(b: &[u8], o: usize) -> Option<[f32; 3]> {
	let v: [f32; 3] = [0, 4, 8].map(|k| b.get(o + k..o + k + 4).map_or(f32::NAN, |x| f32::from_le_bytes(x.try_into().unwrap())));
	v.iter().all(|x| x.is_finite()).then_some(v)
}

impl Worn {
	pub fn read(ram: &[u8]) -> Self {
		let on = u32_at(ram, HERO + TIMER).is_some_and(|t| (1..=60_000).contains(&t));
		BURNING.store(on, std::sync::atomic::Ordering::Relaxed);
		Self(on.then(|| u32_at(ram, HERO_AT)).flatten().and_then(|m| at(ram, m as usize + 16)))
	}
	/// The engine's type of a live slot that is fire on a body.
	pub fn kind(&self, s: &[u8]) -> Option<u8> {
		if burns(s) || dying(s) {
			return Some(KIND);
		}
		let hero = self.0?;
		let p = at(s, 16)?;
		let near = (0..3).map(|k| (p[k] - hero[k]).powi(2)).sum::<f32>() < REACH * REACH;
		(near && s[0] == 97 && s[1] & 0x83 == 0 && s[3] == 0x48 && s[7] != 0 && s[4] > s[6]).then_some(WORN)
	}
}

/// A live slot of the burning death: kind 0x55, grey, its growth across and up equal and opposite [C 0x44e688, 0x475ed0].
pub fn dying(s: &[u8]) -> bool {
	let f = |o: usize| f32::from_le_bytes([s[o], s[o + 1], s[o + 2], s[o + 3]]);
	let (a, b) = (f(0x28), f(0x2c));
	s[0] == 0x55 && s[1] & 0x83 == 0 && matches!(s[3], 0x44 | 0x48) && s[4..7] == [128; 3] && s[7] != 0 && (0.0005..0.02).contains(&a) && a == -b
}

/// A live pool slot (64 bytes) that is fire on a body: warm, redder than green, laid over or added.
pub fn burns(s: &[u8]) -> bool {
	if s[0] != KIND || s[1] & 0x83 != 0 || !matches!(s[3], 0x44 | 0x48) || s[7] == 0 {
		return false;
	}
	let [r, g, b] = [s[4], s[5], s[6]].map(f32::from);
	r > 60. && r > 1.05 * g && b < 0.6 * r
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn fire_and_nothing_else() {
		let mut s = [0; 64];
		s[..8].copy_from_slice(&[4, 0, 7, 0x44, 0xa1, 0x62, 5, 0x30]);
		assert!(burns(&s));
		s[4..7].copy_from_slice(&[254, 169, 130]);
		s[3] = 0x48;
		assert!(burns(&s));
		for c in [[0x82, 0xa1, 5], [90, 90, 90], [40, 160, 20], [60, 90, 254]] {
			s[4..7].copy_from_slice(&c);
			assert!(!burns(&s));
		}
	}
}
