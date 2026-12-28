//! One set of box levels per image. Authored levels and K still belong to each slot.
use super::{
	pixels,
	scene_ctx::{moby_chain, moby_word_for},
	tex_ready::Ready,
};
use crate::viewer::{studio, tie_alpha};
mod cold;
pub(super) mod ahead;
use rac_formats::{level::Texture, mobies::KEY_MASK};
use rayon::prelude::*;
use std::collections::HashMap;
use std::sync::Arc;

pub(in crate::viewer) type Mips = Vec<(u32, u32, Vec<[u8; 4]>)>;
#[derive(Clone)]
pub(in crate::viewer) struct Base {
	levels: Arc<Mips>,
	alpha: Option<(u8, u8)>,
	clear: bool,
	rgb: u64,
}
#[cfg(feature = "scene-winner")]
impl Base {
	pub(in crate::viewer) fn bytes(&self) -> usize {
		self.levels.capacity() * size_of::<(u32, u32, Vec<[u8; 4]>)>()
			+ self.levels.iter().map(|(_, _, v)| v.capacity() * 4).sum::<usize>() + 64
	}
}
static LEVELS: pixels::Store<cold::Parts> = pixels::Store::new(72 << 20);

pub(super) fn enabled() -> bool {
	pixels::enabled("slot_batch") && pixels::local() && crate::devtune::f32("tex_ready", 1.) > 0.5
}

fn fast() -> bool {
	pixels::enabled("slot_batch") && crate::devtune::f32("slot_fast", 0.) > 0.5
}

fn levels(at: pixels::Epoch, t: &Texture, parallel: bool, fast: bool) -> Base {
	#[cfg(feature = "scene-winner")]
	if parallel && fast && t.rgba.len() >= 65536
		&& let Some(base) = studio::winner::pages::early::flight::slot(at, t)
	{
		return base;
	}
	let item = {
		let _span = (parallel && crate::devtune::f32("paint_prime", 0.) > 0.5 && t.rgba.len() >= 65536)
			.then(|| crate::viewer::profile::span("paint_claim"));
		LEVELS.get(at, t.w, t.h, &t.rgba, || cold::reserve(t))
	};
	item.value.read(t, parallel, fast)
}

pub(crate) fn warm(at: pixels::Epoch, t: &Texture) {
	if pixels::enabled("slot_batch") && at == pixels::epoch() && t.w > 0 && t.h > 0 && t.w.checked_mul(t.h) == Some(t.rgba.len()) {
		let _ = pixels::attempt(|| levels(at, t, false, fast()));
	}
}

/// A completing decoder can race a redraw. Reserve only the empty cells
/// under the store's pending entry, then compute outside all initializers.
/// A cold redraw remains free to compute the same products independently.
pub(crate) fn prime(at: pixels::Epoch, t: &Texture) {
	if at != pixels::epoch() || t.w == 0 || t.h == 0 || t.w.checked_mul(t.h) != Some(t.rgba.len()) { return; }
	let _ = pixels::attempt(|| {
		let item = LEVELS.get(at, t.w, t.h, &t.rgba, || cold::reserve(t));
		item.value.speculate(at, t);
	});
}

fn base(t: &Texture) -> (bool, Option<(u8, u8)>) {
	let (mut lo, mut hi, mut clear) = (255u8, 0u8, 0usize);
	for p in &t.rgba {
		lo = lo.min(p[3]);
		hi = hi.max(p[3]);
		clear += usize::from(p[3] < 192);
	}
	let valid = !t.rgba.is_empty() && t.w.checked_mul(t.h) == Some(t.rgba.len());
	(
		!t.rgba.is_empty() && clear * 5 >= t.rgba.len() * 3,
		(valid && (lo, hi) != (0, 255)).then_some((lo, hi)),
	)
}

pub(super) fn priming() -> bool {
	crate::devtune::f32("slot_prime", 0.) > 0.5
}

// Lives for one exact pixels::groups bucket in one call. Keep the two
// material lookup paths separate even when their source bytes match.
pub(super) struct Shared {
	prime: bool,
	generated: Option<Base>,
	generated_flag: Option<u32>,
	plain: Option<(u32, bool, Option<(u8, u8)>)>,
}

impl Shared {
	pub(super) fn new(prime: bool) -> Self {
		Self { prime, generated: None, generated_flag: None, plain: None }
	}
}

// A refresh already has canonical slot keys. A fresh face may include other bits.
pub(super) fn group(at: pixels::Epoch, level: Option<usize>, keys: &[(u32, u32)], t: Option<&Texture>,
	shared: &mut Shared) -> Vec<Ready> {
	if !shared.prime { shared.generated = None; }
	one(at, level, keys, t, fast(), shared)
}

fn one(at: pixels::Epoch, level: Option<usize>, keys: &[(u32, u32)], t: Option<&Texture>,
	fast: bool, shared: &mut Shared) -> Vec<Ready> {
	// moby_chain compares level zero and may copy the whole authored
	// chain. Only the sampler varies between these requests. Never carry
	// a chain to a different source key, K code, or subsequent repaint.
	let mut previous: Option<(u32, Arc<Vec<Texture>>)> = None;
	let slots: Vec<_> = keys
		.iter()
		.map(|&(key, slot)| {
			let wrap = (slot >> crate::shrubs::WRAP_SHIFT) & 3;
			let id = slot & !(3u32 << crate::shrubs::WRAP_SHIFT);
			let chain = if let Some((_, c)) = previous.as_ref().filter(|(k, _)| *k == id) {
				Some(c.clone())
			} else {
				let chain = moby_chain(slot, t);
				if shared.prime && keys.len() > 1 && let Some(c) = &chain {
					previous = Some((id, c.clone()));
				}
				chain
			};
			(key, slot, wrap, chain)
		})
		.collect();
	let prepared = if let Some(t) = t.filter(|_| slots.iter().any(|s| s.2 == 0 && s.3.is_none())) {
		Some(&*shared.generated.get_or_insert_with(|| levels(at, t, true, fast)))
	} else { None };
	let plain = || {
		if let Some(t) = t.filter(|t| fast && t.rgba.len() >= 65536) {
			let (flag, (clear, alpha)) = rayon::join(
				|| studio::actor_surface(level, Some(t)), || cold::scan(t));
			(flag, clear, alpha)
		} else {
			let (clear, alpha) = t.map(base).unwrap_or_default();
			(studio::actor_surface(level, t), clear, alpha)
		}
	};
	let (flag, clear, bounds) = match (&prepared, t) {
		(Some(p), Some(t)) => {
			let lookup = || studio::actor_surface_rgb(level, t, p.rgb);
			let flag = if shared.prime { *shared.generated_flag.get_or_insert_with(lookup) } else { lookup() };
			(flag, p.clear, p.alpha)
		}
		_ if shared.prime => *shared.plain.get_or_insert_with(plain),
		_ => plain(),
	};
	let mut authored = None;
	slots
		.into_iter()
		.map(|(key, slot_key, wrap, chain)| {
			let word = moby_word_for(slot_key, chain.as_deref()) | flag;
			let alpha = if let Some(c) = &chain {
				*authored.get_or_insert_with(|| {
					if fast { cold::authored(bounds, c) } else { tie_alpha::bounds(t, Some(c.as_slice())) }
				})
			} else {
				bounds
			};
			let mips = prepared.as_ref().filter(|_| wrap == 0 && chain.is_none()).map(|p| p.levels.clone());
			Ready {
				key,
				slot_key,
				wrap,
				chain,
				mips,
				alpha,
				clear,
				word,
			}
		})
		.collect()
}

fn grouped(level: Option<usize>, keys: &[(u32, u32)], textures: &impl crate::viewer::gpu::plan64::TextureSet) -> Vec<Ready> {
	let at = pixels::epoch();
	let mut groups = HashMap::<u32, Vec<(u32, u32)>>::new();
	for &(k, s) in keys {
		groups.entry(k & KEY_MASK).or_default().push((k, s));
	}
	let groups: Vec<_> = groups.into_iter().collect();
	let unique = pixels::groups(groups.iter().map(|(key, _)| (false, textures.get(key))));
	let fast = fast();
	let prime = priming();
	let mut by_slot: HashMap<_, _> = unique
		.par_iter()
		.flat_map_iter(|indices| {
			// pixels::groups compared dimensions and all bytes. Share only
			// source-derived work, never authored chains or slot-local words.
			let groups = &groups;
			let mut shared = Shared::new(prime);
			indices.iter().flat_map(move |&i| {
				let (key, slots) = &groups[i];
				if !fast && !prime { shared.generated = None; }
				one(at, level, slots, textures.get(key), fast, &mut shared).into_iter().map(|r| (r.slot_key, r))
			})
		})
		.collect();
	keys.iter().map(|&(_, slot)| by_slot.remove(&slot).unwrap()).collect()
}

pub(super) fn fresh(batch: bool, level: Option<usize>, keys: &[(u32, u32)], textures: &impl crate::viewer::gpu::plan64::TextureSet) -> Vec<Ready> {
	if batch && let Some(result) = pixels::attempt(|| grouped(level, keys, textures)) {
		return result;
	}
	Ready::all(level, keys, textures)
}

#[cfg(test)]
mod tests {
	use super::*;
	#[test]
	fn odd_sizes_wrap_and_slot_order() {
		let t = Texture {
			w: 7,
			h: 5,
			rgba: (0..35).map(|i| [i * 7; 4]).collect(),
		};
		let wrap = 1 << crate::shrubs::WRAP_SHIFT;
		let textures = HashMap::from([(31, t)]);
		let keys = [(31 | wrap, 31 | wrap), (17, 17), (31, 31)];
		let old = Ready::all(None, &keys, &textures);
		let new = grouped(None, &keys, &textures);
		for (a, b) in new.iter().zip(old) {
			assert_eq!(
				(a.slot_key, a.word, a.wrap, a.alpha, a.clear),
				(b.slot_key, b.word, b.wrap, b.alpha, b.clear)
			);
			assert_eq!(a.mips, b.mips);
		}
	}
}
