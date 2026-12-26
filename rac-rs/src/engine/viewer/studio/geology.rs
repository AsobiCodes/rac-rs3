//! Pack-owned surface art. Every new layer follows the existing tiled material
//! library in mip-major order. A table only applies to its exact source pages.
use std::path::Path;

const WIDTH: usize = 512;
const LAYERS: usize = 4;
const MIPS: usize = 10;
const ROOTS: f32 = -78.0;
const MARK: f32 = -79.0;
const ICE: f32 = -80.0;
const ROCK_RECEIVER: u32 = 1 << 27;
const HEADER: usize = 28;
const TAIL: usize = 5_592_400;

fn word(data: &[u8], off: usize) -> Option<usize> {
	Some(u32::from_le_bytes(data.get(off..off + 4)?.try_into().ok()?) as usize)
}

// The sunlight pass does not bind the material table. Mark only known
// geological receivers once, after all static page ranges have settled.
pub(super) fn receivers(data: &mut super::backend::Data) -> Option<()> {
	let indices: Vec<_> = data.get("pages")?.chunks_exact(32).enumerate()
		.filter_map(|(i, page)| {
			let ice = page[12..16] == ICE.to_le_bytes();
			(ice || page[12..16] == MARK.to_le_bytes() || page[12..16] == ROOTS.to_le_bytes()).then_some((192 + 4 * i, ice))
		}).collect();
	let style = data.get_mut("style")?;
	for (i, ice) in indices {
		let mut bits = (word(style, i)? as u32) | ROCK_RECEIVER;
		// Old terrain weights the per-triangle normal at 86 percent.
		// The glacier mesh has continuous normals across terrain strips.
		if ice { bits &= !1; }
		style.get_mut(i..i + 4)?.copy_from_slice(&bits.to_le_bytes());
	}
	Some(())
}

fn page_offsets(ids: &[u8], slots: &[u8]) -> Option<Vec<usize>> {
	let mut list = Vec::new();
	for raw in ids.chunks_exact(4) {
		let slot = word(raw, 0)?;
		if slot >= 2048 { return None; }
		let off = 32 * slot + 12;
		if word(slots, off)? != 0 || list.last().is_some_and(|&prev| prev >= off) { return None; }
		list.push(off);
	}
	Some(list)
}

// Expand backwards so the source mips remain intact. The original slot and
// layer indices are stable and the renderer doesn't need another binding.
fn interleave(data: &mut Vec<u8>, depth: usize, layers: &[u8]) -> Option<()> {
	let mut src = data.len();
	let mut ink = layers.len();
	data.try_reserve_exact(ink).ok()?;
	data.resize(src + ink, 0);
	for m in (0..MIPS).rev() {
		let step = 4 * (WIDTH >> m).pow(2);
		let origin = src - depth * step;
		let next = ink - LAYERS * step;
		data[src + next..src + ink].copy_from_slice(&layers[next..ink]);
		data.copy_within(origin..src, origin + next);
		ink = next;
		src = origin;
	}
	data[8..12].copy_from_slice(&((depth + LAYERS) as u32).to_le_bytes());
	Some(())
}

pub(in crate::viewer::studio) fn install(
	dir: &Path,
	library: &mut Vec<u8>,
	slots: &mut [u8],
	limit: usize,
) -> Option<()> {
	let path = dir.join("strata.bin");
	if !crate::slim::is_file(&path) { return Some(()); }
	let size = crate::slim::size(&path).ok()?;
	if !(HEADER + TAIL..=HEADER + TAIL + 8192).contains(&(size as usize)) { return None; }
	let data = crate::slim::read(path).ok()?;
	let role = match data.get(..8)? {
		b"STRATA01" => MARK,
		b"GLACIE01" => ICE,
		_ => return None,
	};
	let depth = word(library, 8)?;
	if word(library, 0)? != WIDTH || word(library, 4)? != WIDTH || word(library, 12)? != MIPS
		|| depth == 0 || depth + LAYERS > limit || library.len() != 16 + depth * (TAIL / LAYERS)
		|| word(&data, 8)? != crc32fast::hash(library) as usize {
		return None;
	}
	let count = word(&data, 16)?;
	if count > 2048 || word(&data, 20)? != TAIL || data.len() != HEADER + count * 4 + TAIL { return None; }
	let (ids, layers) = data[HEADER..].split_at(4 * count);
	if word(&data, 24)? != crc32fast::hash(&data[HEADER..]) as usize { return None; }
	if word(&data, 12)? != crc32fast::hash(slots) as usize { return None; }
	let offsets = page_offsets(ids, slots)?;
	interleave(library, depth, layers)?;
	for off in offsets { slots[off..off+4].copy_from_slice(&role.to_le_bytes()); }
	eprintln!("studio: geological surfaces in {}, {count} material pages", dir.display());
	Some(())
}
