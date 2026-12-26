//! [R3W11] Terrain chunks (model: rac2/chunks.rs): the native world draws the terrain chunk the game has resident.
//!
//! [C, world.rs test `chunk_census` on the PAL disc] The level records of levels 4 7 8 9 10 19 24 hold two or three
//! terrain chunks (header pairs 4..6, `rac_formats::rc2::level::chunk_blocks`: R&C2's layout). Chunk 0's first 0x50 bytes equal
//! the head of the core (the terrain block sits at core + 0 on every level), so chunk 0 is the core's own terrain as in R&C2.
//! Level 8's third block is 0x40 bytes without a terrain header: such a block has no signature and is never picked.
//! [I: R&C2's rule, the same engine] The game keeps ONE chunk at the core base and streams the next one over it when Ratchet
//! crosses into its area. The tracker reads which chunk is resident (`ram_sig`) and asks the world loader for it (native.rs).

use rac_formats::rc2::level::chunk_sig;
use std::sync::Mutex;

/// A chunk's identity: its fragment count and its first fragment's sphere (`chunk_sig`).
pub type Sig = [u8; 20];

/// The chunk signatures of each level the loader has decoded (None: a block without a terrain header).
static SIGS: Mutex<Vec<(usize, Vec<Option<Sig>>)>> = Mutex::new(Vec::new());

/// Record level `level`'s chunk signatures (`World::load`; empty: a level with one terrain block).
pub fn register(level: usize, sigs: Vec<Option<Sig>>) {
	if let Ok(mut s) = SIGS.lock() {
		s.retain(|e| e.0 != level);
		s.push((level, sigs));
	}
}

/// The chunk of `sigs` that `sig` names; the first when it names none (or is None).
pub fn pick(sigs: &[Option<Sig>], sig: Option<Sig>) -> usize {
	find(sigs, sig).unwrap_or(0)
}

fn find(sigs: &[Option<Sig>], sig: Option<Sig>) -> Option<usize> {
	let s = sig?;
	sigs.iter().position(|&c| c == Some(s))
}

/// The signature of the terrain block resident at the core base `base` of the RAM `ram` (None: no such header there).
pub fn ram_sig(ram: &[u8], base: u32) -> Option<Sig> {
	let a = (base & 0x01ff_ffff) as usize;
	chunk_sig(ram.get(a..a + 0x50)?)
}

/// Which chunk of `level` the RAM signature `ram` names. None: the level's chunks are not known yet (its world was never
/// decoded), it has none, or `ram` is none of them (the old level's terrain while a new level loads, a half-streamed block).
pub fn index(level: usize, ram: Option<Sig>) -> Option<usize> {
	let s = SIGS.lock().ok()?;
	find(&s.iter().find(|e| e.0 == level)?.1, ram)
}

#[cfg(test)]
mod tests {
	use super::*;

	fn sig(n: u8) -> Sig {
		[n; 20]
	}

	#[test]
	fn pick_takes_the_named_chunk_else_the_first() {
		let sigs = [Some(sig(1)), None, Some(sig(3))];
		assert_eq!(pick(&sigs, Some(sig(3))), 2);
		assert_eq!(pick(&sigs, Some(sig(9))), 0);
		assert_eq!(pick(&sigs, None), 0);
		assert_eq!(pick(&[], Some(sig(1))), 0);
	}

	#[test]
	fn index_knows_only_registered_levels_and_their_chunks() {
		register(900, vec![Some(sig(1)), Some(sig(2))]);
		assert_eq!(index(900, Some(sig(2))), Some(1));
		assert_eq!(index(900, Some(sig(7))), None);
		assert_eq!(index(900, None), None);
		assert_eq!(index(901, Some(sig(1))), None);
		register(900, Vec::new());
		assert_eq!(index(900, Some(sig(2))), None);
	}

	#[test]
	fn ram_sig_needs_the_terrain_header() {
		let mut ram = vec![0u8; 0x200];
		assert_eq!(ram_sig(&ram, 0x100), None);
		ram[0x100] = 0x40;
		ram[0x104] = 7;
		ram[0x140] = 9;
		let s = ram_sig(&ram, 0x100).unwrap();
		assert_eq!((s[0], s[4]), (7, 9));
		assert_eq!(ram_sig(&ram, 0x1f0), None);
	}
}
