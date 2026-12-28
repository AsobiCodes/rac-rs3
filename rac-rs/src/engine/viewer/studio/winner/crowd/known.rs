//! Streams have local indices and either local joints or a recorded palette base.
//! Page numbers are valid until the shelf retires their keys.
use super::{Arc, HashMap, HashSet, Live, MobyClass, Signature, Texture, TintRun, Weak, coat, cover, liquid, mixed, paged, signature, veil};
use std::collections::VecDeque;
use super::pack::Source;
mod place;
pub(super) use place::Stored;

const LIMIT: usize = 256;
const IMAGE_BYTES: usize = 32 << 20;
const STREAM_BYTES: usize = 48 << 20;

#[derive(Clone, Copy)]
pub(super) struct Chart {
	pub base: u32,
	pub figure: bool,
	pub bias: f32,
	pub equipment: bool,
	pub on_page: bool,
}

impl Chart {
	fn read(a: &Live<'_>, general: bool, scan_pages: bool) -> Result<Self, &'static str> {
		let mesh = &a.class.mesh;
		let suit = a.costume_crc != 0;
		let base = if suit { u32::from_str_radix(mesh.name.strip_prefix("studio/").ok_or("unsigned costume")?, 16).map_err(|_| "costume key")? } else { 0 };
		let figure = general && !suit && mesh.uvs.first().is_some_and(|uv| (1105.0..1775.0).contains(&uv[0]));
		let bias = if suit || figure { 0. } else { super::chart(&mesh.uvs).ok_or("UV chart")? };
		// A root weapon can be part zero. Its UV code identifies the swatch.
		let equipment = !suit && mesh.uvs.iter().all(|uv| (10.0..45.0).contains(&(uv[0] - bias)) && (-45.0..-9.0).contains(&uv[1]));
		Ok(Self { base, figure, bias, equipment, on_page: scan_pages && paged::has(mesh) })
	}
}

struct Image {
	w: usize,
	h: usize,
	pixels: Arc<Vec<[u8; 4]>>,
	version: u64,
	cover: Option<(cover::Cover, f32)>,
}

impl Image {
	fn same(&self, t: &Texture) -> bool {
		(self.w, self.h) == (t.w, t.h) && *self.pixels == t.rgba
	}
}

pub(super) struct Plan {
	pub enabled: bool,
	pub eligible: bool,
	pub holes: bool,
	pub apron: bool,
	pub fixture: bool,
	pub wet: Option<liquid::Window>,
	pub open: Vec<(u32, f32)>,
	pub split: Option<mixed::Materials>,
	pub asked: cover::Pages,
}

#[derive(Clone)]
pub(super) struct Bind<V = Vec<[f32; 16]>> {
	pub vertices: V,
	pub indices: Vec<u32>,
	pub patches: Vec<TintRun>,
	pub hair: Vec<u32>,
	pub used: Vec<u32>,
	pub worn: Option<coat::Worn>,
	pub wet: Option<liquid::Window>,
	pub split: Option<mixed::Materials>,
	pub asked: cover::Pages,
}

impl<V: std::ops::Deref<Target = [[f32; 16]]>> Bind<V> {
	fn bytes(&self) -> usize {
		self.vertices.len() * 64 + (self.indices.len() + self.hair.len() + self.used.len()) * 4 + self.patches.len() * 8 + self.asked.0.len() * 8
	}
}

#[derive(PartialEq)]
pub(super) struct Variant {
	signature: Signature,
	class_id: u32,
	detailed: bool,
	alpha: u8,
	additive: bool,
	stretched: bool,
	furry: bool,
}

impl Variant {
	pub fn new(a: &Live<'_>, furry: bool) -> Self {
		Self { signature: signature(a), class_id: a.class_id, detailed: a.detailed, alpha: a.alpha, additive: a.additive, stretched: a.stretched, furry }
	}
}

struct Saved {
	// Hints for eviction only. A slot number never identifies a cache hit.
	slot: usize,
	touched: u64,
	class: Weak<MobyClass>,
	variant: Variant,
	tint: Option<u32>,
	// Only pages read by the CPU need a pixel version. Other materials need a live descriptor.
	images: Vec<(u32, u64)>,
	local: Vec<u32>,
	bind: Arc<Stored>,
}

#[derive(Default)]
pub(super) struct Cache {
	generation: crate::viewer::gpu::pixels::Epoch,
	charts: HashMap<(usize, bool), (Weak<MobyClass>, Chart)>,
	images: HashMap<u32, Image>,
	bytes: usize,
	version: u64,
	saved: VecDeque<Saved>,
	clock: u64,
	streams: usize,
}

impl Cache {
	pub fn chart(&mut self, a: &Live<'_>, general: bool, enabled: bool) -> Result<Chart, &'static str> {
		if !enabled {
			return Chart::read(a, general, false);
		}
		let generation = crate::viewer::gpu::pixels::epoch();
		if generation != self.generation {
			*self = Self { generation, ..Self::default() };
		}
		let key = (Arc::as_ptr(a.class) as usize, a.costume_crc != 0);
		if let Some((_, chart)) = self.charts.get(&key) {
			return Ok(*chart);
		}
		let chart = Chart::read(a, general, true)?;
		if self.charts.len() >= LIMIT {
			self.charts.clear()
		}
		self.charts.insert(key, (Arc::downgrade(a.class), chart));
		Ok(chart)
	}

	// A key can receive new pixels in the same allocation. Check the bytes before trusting its version.
	fn image(&mut self, key: u32, t: &Texture) -> Option<&mut Image> {
        self.record(key, t, None)
    }

    fn record(&mut self, key: u32, t: &Texture, source: Option<&Arc<Vec<[u8; 4]>>>) -> Option<&mut Image> {
		if !self.images.get(&key).is_some_and(|i| source.is_some_and(|p| Arc::ptr_eq(&i.pixels, p)) && (i.w, i.h) == (t.w, t.h) || i.same(t)) {
			let bytes = t.rgba.len() * 4;
			if bytes > IMAGE_BYTES {
				return None;
			}
			if let Some(old) = self.images.remove(&key) {
				self.bytes -= old.pixels.len() * 4
			}
			if self.images.len() >= LIMIT || self.bytes + bytes > IMAGE_BYTES {
				self.images.clear();
				self.bytes = 0;
			}
			self.version += 1;
			self.bytes += bytes;
			self.images.insert(key, Image { w: t.w, h: t.h, pixels: source.cloned().unwrap_or_else(|| Arc::new(t.rgba.clone())), version: self.version, cover: None });
		}
		self.images.get_mut(&key)
	}

	pub fn get(&mut self, a: &Live<'_>, variant: &Variant, warm: bool) -> Option<(&Arc<Stored>, &[u32], Option<u32>)> {
		let s = self.saved.iter_mut().rev().find(|s| {
            if s.class.as_ptr() != Arc::as_ptr(a.class) { return false; }
            if &s.variant == variant { return true; }
            if !warm || s.variant.signature.3 <= 1 { return false; }
            // Only palette length may differ. Never bypass class, material,
            // pose mode, tint presence, page version or local texture checks.
            let mut probe=Variant::new(a,variant.furry);
            probe.signature.3=s.variant.signature.3;
            probe==s.variant && super::warm::fits(a,s.variant.signature.3,variant.signature.3)
        })?;
		if !s.images.iter().all(|&(key, v)| match a.textures.get(&key) {
			None => v == 0,
			Some(t) => self.images.get(&key).is_some_and(|i| i.version == v && i.same(t)),
		}) || !s.local.iter().all(|k| a.textures.contains_key(k))
		{
			return None;
		}
		// Keep insertion order intact: newest variant wins, and only the
		// back of the deque can be anchored at its first palette base.
		if crate::devtune::f32("keep_recent", 0.) > 0.5 {
			self.clock = self.clock.wrapping_add(1);
			s.touched = self.clock;
			s.slot = a.slot;
		}
		if warm && &s.variant != variant { crate::viewer::profile::span_add("cast_warm_pack",1.); }
        Some((&s.bind, &s.local, s.tint))
	}

	// Prefer a stream still in use, including a body filtered out of the
	// previous index list. Do not retain the slot: the allocator, texture
	// shelf, first-frame motion reset and capacity fallbacks must see the
	// usual set. A recycled slot can only affect this eviction preference.
	fn make_room(&mut self, bytes: usize, slots: &HashMap<usize, super::Entry>, round: u32) {
		let mut order: Vec<_> = self.saved.iter().enumerate().map(|(i, s)| {
			let recent = slots.get(&s.slot).is_some_and(|e| {
				round.wrapping_sub(e.seen) <= 1 && e.mesh.ptr_eq(&s.class)
					&& e.signature == s.variant.signature && e.furry == s.variant.furry
			});
			(s.class.strong_count() != 0, recent, s.touched, i)
		}).collect();
		order.sort_unstable();
		let mut remove = [false; LIMIT];
		let mut count = self.saved.len();
		for (_, _, _, i) in order {
			if count < LIMIT && self.streams + bytes <= STREAM_BYTES { break; }
			remove[i] = true;
			count -= 1;
			self.streams -= self.saved[i].bind.bytes();
		}
		let mut i = 0;
		self.saved.retain(|_| {
			let keep = !remove[i];
			i += 1;
			keep
		});
	}

	#[allow(clippy::too_many_arguments)]
	pub fn save(&mut self, a: &Live<'_>, variant: Variant, inputs: Inputs, bind: Bind, fast: bool,
		slots: &HashMap<usize, super::Entry>, round: u32) -> Source {
		let bytes = bind.bytes();
		if inputs.large || inputs.images.len() > LIMIT || inputs.local.len() > LIMIT || bytes > STREAM_BYTES {
			return Source::Owned(bind.resident());
		}
		if crate::devtune::f32("keep_recent", 0.) > 0.5 {
			// A miss for the same variant supersedes its earlier pixels.
			// Never let an older copy resurface through out-of-order eviction.
			self.saved.retain(|s| {
				if s.class.as_ptr() == Arc::as_ptr(a.class) && s.variant == variant {
					self.streams -= s.bind.bytes();
					return false;
				}
				true
			});
			if self.saved.len() >= LIMIT || self.streams + bytes > STREAM_BYTES {
				self.make_room(bytes, slots, round);
			}
			self.clock = self.clock.wrapping_add(1);
		} else {
			while self.saved.len() >= LIMIT || self.streams + bytes > STREAM_BYTES {
				self.streams -= self.saved.pop_front().unwrap().bind.bytes();
			}
		}
		self.streams += bytes;
		let (saved, source) = if fast {
			// A slot may use only a small fraction of a class's corners.
			// Keep the same packed allocation size as cloning the stream.
			let mut bind = bind;
			bind.vertices.shrink_to_fit();
			bind.indices.shrink_to_fit();
			bind.patches.shrink_to_fit();
			bind.hair.shrink_to_fit();
			bind.used.shrink_to_fit();
			let saved = Stored::new(bind);
			(saved.clone(), Source::Cached(saved, a.tint, inputs.scratch))
		} else {
			(Stored::new(bind.clone()), Source::Owned(bind.resident()))
		};
		self.saved.push_back(Saved { slot: a.slot, touched: self.clock, class: Arc::downgrade(a.class), variant, tint: a.tint, images: inputs.images, local: inputs.local, bind: saved });
		source
	}

	pub fn retire(&mut self, gone: &HashSet<u32>) {
		self.saved.retain(|s| !s.local.iter().any(|k| gone.contains(k)));
		self.streams = self.saved.iter().map(|s| s.bind.bytes()).sum();
	}
}

#[derive(Default)]
pub(super) struct Inputs {
    pub scratch: Vec<[f32; 16]>,
    pub private: bool,
	pub scans: super::scan::ResultSet,
	images: Vec<(u32, u64)>,
	pub local: Vec<u32>,
	large: bool,
}

impl Inputs {
	pub fn cover(&mut self, cache: &mut Cache, key: u32, t: &Texture) -> (cover::Cover, f32) {
		let ready = self.scans.iter().find(|p| p.0 == key).map(|p| &p.1);
        let read = || {
            if let Some(answer) = ready { return answer.value; }
            if veil::pane(t) { (cover::Cover::Soft, 0.) } else { cover::sampled(&t.rgba) }
		};
		if self.private { return read(); }
        let Some(image) = cache.record(key, t, ready.map(|p| &p.pixels)) else {
			self.large = true;
			return read();
		};
		self.images.push((key, image.version));
		*image.cover.get_or_insert_with(read)
	}

	// Contours, mixed fixtures and liquid windows can read pixels even when glass is disabled.
	pub fn track(&mut self, cache: &mut Cache, a: &Live<'_>, key: u32) {
		if self.private || self.large || self.images.iter().any(|p| p.0 == key) {
			return;
		}
		let version = match a.textures.get(&key) {
			None => 0,
			Some(t) => match cache.image(key, t) {
				Some(image) => image.version,
				None => {
					self.large = true;
					return;
				}
			},
		};
		self.images.push((key, version));
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_repaint_or_reshape_changes_the_version() {
		let mut cache = Cache::default();
		let mut t = Texture { w: 2, h: 1, rgba: vec![[0; 4], [255; 4]] };
		let first = cache.image(7, &t).unwrap().version;
		assert_eq!(cache.image(7, &t).unwrap().version, first);
		assert_ne!(cache.image(8, &t).unwrap().version, first);
		t.rgba[0][3] = 255;
		let next = cache.image(7, &t).unwrap().version;
		assert_ne!(next, first);
		(t.w, t.h) = (1, 2);
		assert_ne!(cache.image(7, &t).unwrap().version, next);
	}
}
