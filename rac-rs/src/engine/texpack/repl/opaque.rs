//! Some render states force solid coverage even for palettes with unused alpha.
//! Resolve that rule before filtering, including any later plain-chain rebuild.
//! A shared PNG may still be translucent when drawn in another material slot.
use super::{Entry, Image, Job, LevelRepl, PackFile, load_file};
use crate::texpack::{bc,dds::Fmt};
use crate::level::Texture;
use crate::texpack::veil;
use std::{collections::HashMap,sync::Arc};

/// What the game's own picture says about the cover of a replacement.
#[derive(Default)]
pub(super) struct Cover {
	/// The render state ignores the alpha.
	pub(super) opaque:bool,
	/// See-through everywhere: the game's own picture, its alpha decides.
	pub(super) veil:Option<Arc<Texture>>,
}

impl LevelRepl {
	/// `veils`: the game's own picture of every texture it has nowhere solid (veil.rs).
	pub(in crate::texpack) fn with_opaque(level:u32,jobs:Vec<Job>,keys:&[u32],veils:HashMap<u32,Arc<Texture>>)->Arc<LevelRepl> {
		let mut fresh=Self::new(level,jobs);
		if !keys.is_empty() || !veils.is_empty(){
			let table=Arc::get_mut(&mut fresh).expect("replacement jobs not started");
			for k in keys{
				if let Some(e)=table.entries.get_mut(k){e.cover.opaque=true;}
			}
			for (k,own) in veils{
				if let Some(e)=table.entries.get_mut(&k).filter(|e|!e.cover.opaque){e.cover.veil=Some(own);}
			}
		}
		fresh
	}
}
impl Entry {
	pub(super) fn decoded(&self,f:&PackFile)->Result<Image,String>{
		let mut image=load_file(f)?;
		if let Some(own)=&self.cover.veil{veil::keep_file(self.key,own,&mut image);}
		if self.cover.opaque {
			for (i,bytes) in image.levels.iter_mut().enumerate(){
				if image.fmt!=Fmt::Rgba8 {
					let w=(image.w>>i).max(1);
					let h=(image.h>>i).max(1);
					*bytes=if image.fmt==Fmt::Bc7 {
						crate::texpack::bc7dec::decode_level(w,h,bytes)?
					} else {bc::decode(image.fmt,w,h,bytes)};
				}
				for a in bytes.iter_mut().skip(3).step_by(4){*a=255;}
			}
			image.fmt=Fmt::Rgba8;
		}
		Ok(image)
	}
}

