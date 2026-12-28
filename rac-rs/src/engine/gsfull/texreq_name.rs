//! [PC] [P6b] Texture packs for the textures `texreq` reads from GS memory (R&C3's RAM mobies: Ratchet, weapons, effects classes).
//! `read_new` names every texture it reads (the PCSX2 name, `gsname::name_for_draw`, the same one the GPU capture gives its HUD prims)
//! when a pack is enabled (`hudrepl::enabled()`; otherwise `note` returns at once); `replacement` gives the pack's image for a TEX0
//! word, decoded off the render thread (`hudrepl`). The caller (R&C3 `scene_draw.rs`) swaps the texels of the class's key; the original
//! stays until the file is decoded (`Repl::Pending`, the caller asks again next field).
use super::layer_repl::{self, Repl};
use crate::texpack::hudrepl;
use crate::texpack::name::TexName;
use std::collections::HashMap;
use std::sync::Mutex;

/// TEX0 word -> the name of the texture as it was read last.
static NAMES: Mutex<Option<HashMap<u64, TexName>>> = Mutex::new(None);
/// TEX0 word -> the hash of the bytes `NAMES` was made from.
static BYTES: Mutex<Option<HashMap<u64, u64>>> = Mutex::new(None);

/// Was the name of `t` made from these bytes?
pub(super) fn is_of(t: u64, raw: u64) -> bool {
	!hudrepl::enabled() || BYTES.lock().is_ok_and(|g| g.as_ref().is_some_and(|m| m.get(&t) == Some(&raw)))
}

/// A texture was read from the 4 MB of local memory at `m` (VRAM_SIZE bytes): names it (None: a format that is no texture).
///
/// # Safety
/// `m` points at `VRAM_SIZE` readable bytes, as for `texreq::read`.
pub(super) unsafe fn note(m: *const u8, t: u64, raw: u64) {
	if !hudrepl::enabled() {
		return;
	}
	if let Ok(mut g) = BYTES.lock() {
		g.get_or_insert_with(HashMap::new).insert(t, raw);
	}
	// SAFETY: the caller's.
	let vram = unsafe { std::slice::from_raw_parts(m, super::gs_mem::VRAM_SIZE) };
	// RAC_TEXNAMES: the GS textures the game reads are named into the same TSV (origin "cap").
	if crate::texpack::discover::on().is_some() {
		use crate::texpack::discover::{self, Draw, Origin};
		let d = Draw { tex0: t, clamp: 0, texa: 0x80 | 0x80 << 32, texclut: 0, tex1: 0, mip1: 0, mip2: 0, w: 0, h: 0, field: 0 };
		if let Some(p) = discover::probe(Origin::Cap, 0, d) {
			discover::record(p, vram);
		}
	}
	// The TEXA `texreq::read` decodes with (the PS2 default 0x80 / 0x80), CLUT storage mode CSM1.
	let named = crate::texpack::gsname::name_for_draw(vram, t, 0, 0x80 | 0x80 << 32, 0, false);
	if let Ok(mut g) = NAMES.lock() {
		let map = g.get_or_insert_with(HashMap::new);
		match named {
			Some(n) => map.insert(t, n.name),
			None => map.remove(&t),
		};
	}
}

/// The pack's image for the texture of TEX0 word `t`: `None` (nothing: no pack / no file / not named), `Pending` (decoding), `Done`.
pub fn replacement(t: u64) -> Repl {
	if !hudrepl::enabled() {
		return Repl::None;
	}
	let Some(name) = NAMES.lock().ok().and_then(|g| g.as_ref().and_then(|m| m.get(&t).copied())) else { return Repl::None };
	layer_repl::replace_named(&name)
}

/// [P6c] The pack's image for the moby-group level texture `key` (R&C3's level-file moby classes: crates, small robots): the name the
/// level load found a pack file for (`prepared::moby_name`), decoded like `replacement`.
pub fn replacement_for_key(key: u32) -> Repl {
	if !hudrepl::enabled() {
		return Repl::None;
	}
	match crate::texpack::prepared::moby_name(key) {
		Some(n) => layer_repl::replace_named(&n),
		None => Repl::None,
	}
}

/// [P83 OWN-PAGE] The page behind a detailed model's own one, for a texture (`t` = TEX0 word) or a level texture (`key`); None in the outer
/// Option: the texture's page is no detailed model's own.
pub fn under(t: u64) -> Option<Repl> {
	let name = NAMES.lock().ok().and_then(|g| g.as_ref().and_then(|m| m.get(&t).copied()))?;
	hudrepl::is_top(&name).then(|| layer_repl::replace_under(&name))
}

/// [P89 PAINT] The name of the texture as it was read last.
pub fn named(t: u64) -> Option<TexName> {
	NAMES.lock().ok().and_then(|g| g.as_ref().and_then(|m| m.get(&t).copied()))
}

/// [P89 PAINT] Has the body `id` pages of its own, under any name?
pub fn owns(id: u64) -> bool {
	hudrepl::enabled() && crate::texpack::packs().is_some_and(|p| crate::texpack::body_mat::prefetch::owns(&p, id))
}

/// [P89 PAINT] Is there a page in the layout of the detailed body `id` for this texture (`t`) or level texture (`key`)? Loads nothing.
pub fn covered(id: u64, key: u32, t: Option<u64>) -> bool {
	let own = |n: &TexName| hudrepl::is_top(n) || crate::texpack::packs().is_some_and(|p| p.bodies.contains_key(&(id, *n)));
	match t {
		Some(t) => named(t).is_some_and(|n| own(&n)),
		None => crate::texpack::body_mat::level_page(id, key).is_some() || crate::texpack::prepared::moby_name(key).is_some_and(|n| own(&n)),
	}
}

/// The body `id` came into the level: the files of its own pages are read from now on, not only once the game has drawn it and its texture has a
/// name. A body with many paints is left alone.
pub fn expect(id: u64) {
	if crate::texpack::body_mat::prefetch::enabled() {
		return crate::texpack::body_mat::expect(id);
	}
	if !hudrepl::enabled() {
		return;
	}
	let Some(p) = crate::texpack::packs() else { return };
	let names: Vec<TexName> = p.bodies.keys().filter(|k| k.0 == id).map(|k| k.1).collect();
	if names.len() <= 6 {
		for n in names {
			layer_repl::replace_body(id, &n);
		}
	}
}

/// [P83 BODY-PAGES] The page of the body `id` alone for a texture (`t` = TEX0 word) or a level texture (`key`).
pub fn body(id: u64, t: u64) -> Option<Repl> {
	let name = NAMES.lock().ok().and_then(|g| g.as_ref().and_then(|m| m.get(&t).copied()))?;
	layer_repl::replace_body(id, &name)
}

pub fn body_key(id: u64, key: u32) -> Option<Repl> {
	// [P88 BODY-NAMES] A body's own page does not depend on a texture pack that knows the same name.
	layer_repl::replace_body(id, &crate::texpack::body_mat::level_page(id, key).or_else(|| crate::texpack::prepared::moby_name(key))?)
}

pub fn under_key(key: u32) -> Option<Repl> {
	let name = crate::texpack::prepared::moby_name(key)?;
	hudrepl::is_top(&name).then(|| layer_repl::replace_under(&name))
}

/// A new level: the names are forgotten with the held textures.
pub fn clear() {
	if let Ok(mut g) = NAMES.lock() {
		*g = None;
	}
	if let Ok(mut g) = BYTES.lock() {
		*g = None;
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn nothing_without_a_pack() {
		assert!(matches!(replacement(0x1234), Repl::None));
		clear();
	}
}
