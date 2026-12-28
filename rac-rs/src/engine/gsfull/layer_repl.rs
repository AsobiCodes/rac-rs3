//! [PC] Texture packs for the effect and world-layer triangles (the software GS's native layers, `gs_layers.rs`): the textures of
//! sparks, smoke, flames and shots are read from local memory as RGBA and handed to the native draw, so a pack's image goes in right
//! there. The name is the PCSX2 name of the texture as local memory holds it (`gsname::name_for_draw`, the same one the GPU capture
//! gives its HUD prims), the image comes from the HUD registry (`hudrepl`, decoded on loader threads). While the file is still decoding
//! the caller keeps the original and does not cache it, so the next field asks again. Without a pack the first line returns.
use crate::level::Texture;
use crate::texpack::gsname;
use crate::texpack::hudrepl::{self, Count, HudImg, State};
use std::sync::Arc;

/// What the pack has for a layer texture.
pub enum Repl {
	/// Nothing (no pack, no file, a format that is no texture, a region of a bigger one): the original stays.
	None,
	/// The file is still decoding (or decodes again): the original is drawn now and must not be cached.
	Pending,
	/// The pack's image.
	Done(Texture),
}

/// The engine texture of a decoded replacement (RGBA8, straight alpha on the engine's scale).
pub fn texture_of(img: &HudImg) -> Texture {
	Texture { w: img.w as usize, h: img.h as usize, rgba: img.rgba.chunks_exact(4).map(|p| [p[0], p[1], p[2], p[3]]).collect() }
}

/// After `Slot::rearm`: `Pending` when the slot was queued again, else the original stays (`None`).
fn pending_if(rearmed: bool) -> Repl {
	if rearmed {
		Repl::Pending
	} else {
		Repl::None
	}
}

/// The replacement of the texture `tex0` names in `vram` (4 MB of local memory with the uploads flushed).
pub fn replace(vram: &[u8], tex0: u64, texa: u64, texclut: u64) -> Repl {
	if !hudrepl::enabled() {
		return Repl::None;
	}
	let Some(n) = gsname::name_for_draw(vram, tex0, 0, texa, texclut, false) else { return Repl::None };
	let (tw, th) = (1u32 << ((tex0 >> 26) & 15).min(10), 1u32 << ((tex0 >> 30) & 15).min(10));
	if n.x != 0 || n.y != 0 || n.w != tw || n.h != th {
		return Repl::None;
	}
	replace_named(&n.name)
}

/// [P6b] The pack's image for an already made name (`replace`'s tail; `texreq_name.rs` names the GS textures of R&C3's RAM mobies).
pub fn replace_named(name: &crate::texpack::name::TexName) -> Repl {
	of_slot(hudrepl::lookup(name))
}

/// [P83 OWN-PAGE] `replace_named` without the detailed models' own pages.
pub fn replace_under(name: &crate::texpack::name::TexName) -> Repl {
	of_slot(hudrepl::lookup_under(name))
}

/// [P83 BODY-PAGES] The page `name` of the detailed body `id` alone (None: it has no such page).
pub fn replace_body(id: u64, name: &crate::texpack::name::TexName) -> Option<Repl> {
	if crate::devtune::f32("paint_live", 0.) > 0.5 {
		return crate::texpack::body_mat::page_with_room(id, name, |extra, pending| {
			let slot = hudrepl::lookup_body(id, name)?;
			let img = read_slot(slot.clone());
			if matches!(&img, Err(Repl::Pending)) { pending(&slot); }
			Some(img.map_or_else(|state| state, |img| Repl::Done(bulk(&img, extra))))
		});
	}
	crate::texpack::body_mat::page(id, name, || hudrepl::lookup_body(id, name).map(of_slot)) // [P85 BODY-MAT]
}

fn of_slot(slot: Arc<hudrepl::Slot>) -> Repl {
	read_slot(slot).map_or_else(|state| state, |img| Repl::Done(texture_of(&img)))
}

fn read_slot(slot: Arc<hudrepl::Slot>) -> Result<Arc<HudImg>, Repl> {
	hudrepl::count(Count::Prims);
	match slot.state() {
		State::Ready => match slot.image() {
			Some(img) => {
				hudrepl::count(Count::Replaced);
				Ok(img)
			}
			None => Err(Repl::Pending),
		},
		State::Pending => Err(Repl::Pending),
		// Pending only when a loader has really taken the request.
		State::Released | State::Dropped | State::OverBudget => Err(pending_if(slot.rearm())),
		_ => {
			hudrepl::count(Count::Missing);
			Err(Repl::None)
		}
	}
}

// As in texture_of, discard an incomplete final pixel. Reserve space for
// the second plane only when the stacker will actually append it.
fn bulk(img: &HudImg, extra: usize) -> Texture {
	let src = img.rgba.as_chunks::<4>().0;
	let paired = img.w == img.h && extra == src.len();
	let mut rgba = Vec::with_capacity(src.len() + if paired { extra } else { 0 });
	rgba.extend_from_slice(src);
	Texture { w: img.w as usize, h: img.h as usize, rgba }
}

/// Poll every slot in caller order. Only immutable image copies are split
/// across the local pool. Return successes in the same order as the polls.
pub fn level_batch(keys: impl Iterator<Item = u32>) -> Vec<(u32, Texture)> {
	use rayon::prelude::*;
	let ready: Vec<_> = keys.filter_map(|k| {
		if !hudrepl::enabled() { return None; }
		let name = crate::texpack::prepared::moby_name(k)?;
		Some((k, read_slot(hudrepl::lookup(&name)).ok()?))
	}).collect();
	if ready.len() < 2 {
		return ready.into_iter().map(|(k, img)| (k, bulk(&img, 0))).collect();
	}
	ready.into_par_iter().map(|(k, img)| (k, bulk(&img, 0))).collect()
}

/// A second use of a decoded page may share its immutable pixels. Always
/// poll the pack and verify the full image before sharing. Alpha repair is
/// relative to this destination's previous page, even on a cache hit.
pub fn shared_named(name: &crate::texpack::name::TexName, existing: Option<Arc<Texture>>,
	old: Option<(u32, &Texture)>) -> Result<Arc<Texture>, Repl> {
	let img = read_slot(hudrepl::lookup(name))?;
	let mut page = existing.filter(|p| p.w == img.w as usize && p.h == img.h as usize
		&& p.rgba.as_slice() == img.rgba.as_chunks::<4>().0)
		.unwrap_or_else(|| Arc::new(bulk(&img, 0)));
	if let Some((key, original)) = old {
		if let Some(t) = Arc::get_mut(&mut page) {
			crate::texpack::veil::keep(key, original, t);
		} else if let Some(t) = crate::texpack::veil::repaired(key, original, &page) {
			return Ok(Arc::new(t));
		}
	}
	Ok(page)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn an_image_becomes_a_texture() {
		let img = HudImg { w: 2, h: 1, rgba: vec![1, 2, 3, 4, 5, 6, 7, 8] };
		let t = texture_of(&img);
		assert_eq!((t.w, t.h, t.rgba), (2, 1, vec![[1, 2, 3, 4], [5, 6, 7, 8]]));
	}

	#[test]
	fn without_a_pack_the_original_stays() {
		assert!(matches!(replace(&[], 0, 0, 0), Repl::None));
	}

	#[test]
	fn only_a_real_rearm_is_pending() {
		assert!(matches!(pending_if(true), Repl::Pending));
		assert!(matches!(pending_if(false), Repl::None));
	}
}
