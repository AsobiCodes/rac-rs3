//! What a new texture slot of a body needs to know of its picture: smaller levels, bounds of its alpha, its name in the list of materials (a sum
//! over all bytes, 1.3 ms for a page of 512 with its companion). A body brings up to a dozen new pages in one picture; one after the other they
//! held it for 30 ms. Worked out here for many beside each other, the values are the same. RAC_TUNE tex_ready=0: one after the other.
use super::scene_ctx::{moby_chain, moby_word_for};
use super::*;
use std::sync::Arc;

/// So many at once: their levels are held until they are on the card.
pub(super) const AT_ONCE: usize = 16;

pub(super) struct Ready {
	pub key: u32,
	pub slot_key: u32,
	pub wrap: u32,
	/// The game's own levels; else `mips`, made here.
	pub chain: Option<Arc<Vec<Texture>>>,
	pub mips: Option<Arc<super::slot_pixels::Mips>>,
	pub alpha: Option<(u8, u8)>,
	pub clear: bool,
	pub word: u32,
}

impl Ready {
	fn of(level: Option<usize>, key: u32, slot_key: u32, textures: &impl crate::viewer::gpu::plan64::TextureSet) -> Ready {
		let wrap = (key >> crate::shrubs::WRAP_SHIFT) & 3;
		let kcode = if super::k_slot(key) { key >> crate::mobies::K_CODE_SHIFT } else { 0 };
		let t = textures.get(&(key & crate::mobies::KEY_MASK));
		let chain = moby_chain(slot_key, t);
		let word = moby_word_for(slot_key, chain.as_deref()) | crate::viewer::studio::actor_surface(level, t);
		let chain = chain.filter(|_| kcode != 0);
		Ready {
			key,
			slot_key,
			wrap,
			mips: t.filter(|_| chain.is_none() && wrap == 0).map(crate::viewer::targets::mip_chain).map(Arc::new),
			alpha: crate::viewer::tie_alpha::bounds(t, chain.as_ref().map(|c| c.as_slice())),
			clear: super::draw::clear_slots(&[(slot_key, 0)].into_iter().collect(), 1, textures)[0],
			chain,
			word,
		}
	}
	/// `keys`: (face key, slot key).
	pub(super) fn all(level: Option<usize>, keys: &[(u32, u32)], textures: &impl crate::viewer::gpu::plan64::TextureSet) -> Vec<Ready> {
		if crate::devtune::f32("tex_ready", 1.) > 0.5 {
			keys.par_iter().with_max_len(1).map(|&(k, s)| Ready::of(level, k, s, textures)).collect()
		} else {
			keys.iter().map(|&(k, s)| Ready::of(level, k, s, textures)).collect()
		}
	}
}

impl Gpu {
    pub fn prepare_cast_pages<'a>(&self, bodies: impl Iterator<Item = (usize, &'a Arc<rac_formats::mobies::MobyClass>, u64)>, textures: &impl crate::viewer::gpu::plan64::TextureSet) {
        #[cfg(feature = "scene-winner")]
        if super::pixels::enabled("page_batch") && super::pixels::local() && crate::devtune::f32("pages_early", 1.) > 0.5
            && let Some(stage) = &self.metalenv.studio.winner {
            stage.incoming_pages(bodies, textures);
        }
        #[cfg(not(feature = "scene-winner"))]
        let _ = (bodies, textures);
    }

	/// Drop unclaimed paired pages even when the frame skips presentation.
	pub fn finish_body_pages(&self) {
		super::slot_pixels::ahead::next_frame();
		#[cfg(feature = "scene-winner")]
		crate::viewer::studio::winner::pages::early::pair::finish();
	}

	/// The pages of bodies that are about to be put in the second draw: (texture key, has a companion below). Only what is not on the card yet.
	pub fn prepare_pages(&self, want: &[(u32, bool)], textures: &impl crate::viewer::gpu::plan64::TextureSet) {
		#[cfg(feature = "scene-winner")]
		if let Some(stage) = &self.metalenv.studio.winner {
			stage.prepare_pages(want, textures);
		}
		#[cfg(not(feature = "scene-winner"))]
		let _ = (want, textures);
	}
}

#[cfg(all(test, feature = "scene-winner"))]
mod tests {
	use super::*;
	use crate::viewer::studio::winner::pages::early::pair::Batch;

	fn image(w: usize, h: usize) -> Texture {
		let rgba = (0..w * h).map(|i| [i as u8, 77, 201, (i * 41 + 9) as u8]).collect();
		Texture { w, h, rgba }
	}

	#[test]
	fn wrapped_k_slot_keeps_the_authored_chain_and_its_alpha() {
		use crate::viewer::gpu::scene_ctx::{GS_LEVELS, register_runtime_chain};
		let base = 0x1ffaa;
		let textures = HashMap::from([(base, image(2, 2))]);
		let batch = Batch::new(&[(base, false)], &textures, |_, _| true).unwrap();
		let mip = [11, 22, 33, 250];
		register_runtime_chain(base, Some(vec![image(2, 2), Texture { w: 1, h: 1, rgba: vec![mip] }]));
		let (ready, _) = batch.join(1, || {
			// Test builds can have a separate K table on each thread.
			let code = crate::mobies::intern_k(37);
			let key = base | (code << crate::mobies::K_CODE_SHIFT) | (1 << crate::shrubs::WRAP_SHIFT);
			Ready::of(None, key, key, &textures)
		});
		register_runtime_chain(base, None);
		assert_eq!(ready.wrap, 1);
		assert_eq!(ready.alpha, Some((9, 250)));
		assert_ne!(ready.word & GS_LEVELS, 0);
		assert_eq!((ready.word >> 2) & 0xfff, 37);
		assert!(ready.mips.is_none());
		let levels = ready.chain.unwrap();
		assert_eq!(levels.len(), 2);
		assert_eq!(levels[0].rgba, textures[&base].rgba);
		assert_eq!(levels[1].rgba, [mip]);
	}

	#[test]
	fn first_sixteen_and_tail_match_the_original_slots() {
		let wrap = 3 << crate::shrubs::WRAP_SHIFT;
		let k = 1 << crate::mobies::K_CODE_SHIFT;
		let textures: HashMap<_, _> = (0..17).map(|i| (0x10000 + i, if i == 0 { image(1, 7) } else { image(5, 3) })).collect();
		let keys: Vec<_> = (0..17)
			.map(|i| {
				let key = (0x10000 + i)
					| match i {
						1 => wrap,
						2 => k,
						3 => wrap | k,
						_ => 0,
					};
				(key, key)
			})
			.collect();
		let batch = Batch::new(&[(0x10000, false)], &textures, |_, _| true).unwrap();
		let mut chunks = keys.chunks(AT_ONCE);
		let first = chunks.next().unwrap();
		let (mut ready, _pages) = batch.join(first.len(), || Ready::all(None, first, &textures));
		assert_eq!(ready.len(), 16);
		for tail in chunks {
			ready.extend(Ready::all(None, tail, &textures));
		}
		assert_eq!(ready.len(), 17);
		assert_eq!(ready[0].alpha, Some((9, 255)));
		assert_eq!(ready[0].mips.as_ref().unwrap().iter().map(|m| (m.0, m.1)).collect::<Vec<_>>(), [(1, 3), (1, 1)]);
		assert_eq!(ready[1].wrap, 3);
		assert!(ready[1].mips.is_none() && ready[3].mips.is_none());
		for (got, &(key, slot)) in ready.iter().zip(&keys) {
			let old = Ready::of(None, key, slot, &textures);
			assert_eq!((got.key, got.slot_key, got.wrap, got.word), (old.key, old.slot_key, old.wrap, old.word));
			assert_eq!((got.alpha, got.clear), (old.alpha, old.clear));
			assert!(got.chain.is_none() && old.chain.is_none());
			assert_eq!(got.mips, old.mips);
		}
	}
}
