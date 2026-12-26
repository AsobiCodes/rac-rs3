//! One R&C3 level from the disc image, in the shape of the shared `Level`.
//!
//! Level table [C]: sector 1001 (header table), byte 0x7400 + 24 k = the record of level k; its word +8 is the LBA of the level's
//! record sector. Record sector [C, Veldin LBA 0x3fd]: {0x60, base LBA, level k, 0, then from +0x10 (sector, sectors) pairs relative
//! to the base}: primary, sound bank, gameplay WAD, occlusion map, terrain chunks 4..6 = R&C2's LEVELn.WAD header with the base LBA
//! in the size word. So the level's sectors from the base, with the record's pairs over its first bytes, ARE a LEVELn.WAD image,
//! and R&C2's loader (`rc2::level::from_wad`) builds the `Level` (`Game::Rc3`).

use crate::bytes::{u32_at, R};
use crate::gamelayout::Game;
use crate::iso::Disc;
use crate::level::Level;
use std::path::Path;

/// First sector of the header table and the byte offset of the level records in it [C: recgen_iso.py rc3_level_records].
const TABLE_LBA: u64 = 1001;
const RECORDS: usize = 0x7400;
const RECORD_SIZE: usize = 24;
/// Highest level id with a record slot (multiplayer maps end at 55) [C: README "51 level records"].
pub const MAX_LEVEL: usize = 55;
/// Header pairs read from the record (+0x10..+0x48: primary, sound, gameplay, occlusion, three terrain chunks).
const PAIRS: usize = 7;

/// Where level `id`'s data sits: (record LBA, base LBA, the record's first 0x48 bytes).
fn record(disc: &mut Disc, id: usize) -> R<(u64, u64, Vec<u8>)> {
	if id > MAX_LEVEL {
		return Err(format!("rc3: level {id} is past the level table"));
	}
	let at = RECORDS + RECORD_SIZE * id;
	let table = disc.read_bytes(TABLE_LBA, at + RECORD_SIZE).map_err(|e| e.to_string())?;
	let lba = u32_at(&table, at + 8)? as u64;
	if lba == 0 {
		return Err(format!("rc3: level {id} has no record"));
	}
	let rec = disc.read_bytes(lba, 0x10 + PAIRS * 8).map_err(|e| e.to_string())?;
	if u32_at(&rec, 0)? != 0x60 || u32_at(&rec, 8)? as usize != id {
		return Err(format!("rc3: level {id}: record sector {lba:#x} is not a level record"));
	}
	Ok((lba, u32_at(&rec, 4)? as u64, rec))
}

/// Every level id that has a record in the level table.
pub fn level_ids(iso: &str) -> R<Vec<usize>> {
	let mut disc = Disc::open(Path::new(iso)).map_err(|e| e.to_string())?;
	let table = disc.read_bytes(TABLE_LBA, RECORDS + RECORD_SIZE * (MAX_LEVEL + 1)).map_err(|e| e.to_string())?;
	Ok((0..=MAX_LEVEL).filter(|&k| u32_at(&table, RECORDS + RECORD_SIZE * k + 8).map_or(false, |l| l != 0)).collect())
}

/// Level `id`'s LEVELn.WAD-shaped image: the sectors from the base up to the end of its last block, with the record's header
/// (the 0x60 word and the pairs) over the first bytes (sector 0 of the base is not part of any block: the sound bank starts at 1).
pub fn level_image(iso: &str, id: usize) -> R<Vec<u8>> {
	let mut disc = Disc::open(Path::new(iso)).map_err(|e| e.to_string())?;
	let (_, base, rec) = record(&mut disc, id)?;
	let mut end = 1u64;
	for k in 0..PAIRS {
		let (s, n) = (u32_at(&rec, 0x10 + k * 8)? as u64, u32_at(&rec, 0x14 + k * 8)? as u64);
		if n != 0 {
			if s == 0 {
				return Err(format!("rc3: level {id}: block {k} overlaps the header sector"));
			}
			end = end.max(s + n);
		}
	}
	let end = end.min(disc.sector_count.saturating_sub(base));
	let mut raw = disc.read_sectors(base, end).map_err(|e| e.to_string())?;
	raw[..rec.len()].copy_from_slice(&rec);
	raw[0x10 + PAIRS * 8..0x60].fill(0);
	Ok(raw)
}

/// Level `id` from the disc image at `iso`.
pub fn load_level(iso: &str, id: usize) -> R<Level> {
	Ok(load_level_image(iso, id)?.0)
}

/// Level `id` and its LEVELn.WAD-shaped image (`rc2::level::chunk_blocks` / `chunk_collisions` read the terrain chunks from it).
pub fn load_level_image(iso: &str, id: usize) -> R<(Level, Vec<u8>)> {
	if let Some(r) = prefetched(iso, id) {
		return r;
	}
	read_level_image(iso, id)
}

fn read_level_image(iso: &str, id: usize) -> R<(Level, Vec<u8>)> {
	let raw = level_image(iso, id)?;
	Ok((crate::rc2::level::from_wad(Game::Rc3, id, &raw)?, raw))
}

/// [b76 SP] [PC] One level image read ahead on its own thread (the disc read + the WAD unpack of `load_level_image`), started while
/// the game still flies to the level, so the native world's decode at the arrival does not wait for it. The next
/// `load_level_image` of the same disc and level takes it (waiting for the thread if it still runs); another level's or disc's
/// read is dropped. The result is the very value `load_level_image` gives. RAC3_PREFETCH=0 = off.
struct Ahead {
	iso: String,
	id: usize,
	job: std::thread::JoinHandle<R<(Level, Vec<u8>)>>,
}

static AHEAD: std::sync::Mutex<Option<Ahead>> = std::sync::Mutex::new(None);

fn prefetch_on() -> bool {
	static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	*ON.get_or_init(|| std::env::var("RAC3_PREFETCH").map_or(true, |v| v != "0"))
}

/// Starts reading level `id` ahead (nothing when it is already read ahead or the switch is off). True when a read started.
pub fn prefetch(iso: &str, id: usize) -> bool {
	if !prefetch_on() || id > MAX_LEVEL {
		return false;
	}
	let Ok(mut slot) = AHEAD.lock() else { return false };
	if slot.as_ref().is_some_and(|a| a.iso == iso && a.id == id) {
		return false;
	}
	let path = iso.to_string();
	// The same stack as the world loader that would read it otherwise (rac3 native.rs `spawn`).
	let job = std::thread::Builder::new().name("rc3-level-ahead".into()).stack_size(64 << 20).spawn(move || read_level_image(&path, id));
	match job {
		Ok(job) => {
			*slot = Some(Ahead { iso: iso.to_string(), id, job });
			true
		}
		Err(_) => false,
	}
}

/// The read-ahead image of `id` on `iso`, if one was started (taken: a second load reads the disc again).
fn prefetched(iso: &str, id: usize) -> Option<R<(Level, Vec<u8>)>> {
	let mut slot = AHEAD.lock().ok()?;
	if !slot.as_ref().is_some_and(|a| a.iso == iso && a.id == id) {
		return None;
	}
	let a = slot.take()?;
	drop(slot);
	a.job.join().ok()
}

#[cfg(test)]
#[path = "level_tests.rs"]
mod tests;
