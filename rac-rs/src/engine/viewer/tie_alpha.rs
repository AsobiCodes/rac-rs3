//! Build the two lists of scenery draws that can contribute to the stencil mark
//! and the transparent pass. The original full list still drives depth, color,
//! mirrors, sun shadows and water. Only classify the texture actually uploaded
//! for a new tie slot. Shared, replaced or unknown slots use the full path.

use super::{bindless, Draw};
use crate::level::Texture;

#[derive(Default)]
pub(super) struct Slots {
	min: Vec<u8>,
    // Dynamic prop slots have no replacement indirection. Keep their bounds
    // separate from the scenery lists and invalidate both on a rebind.
    props: Vec<(u8,u8)> ,
    // Additional build-time proofs only suppress ordered prop rounds.
    // Keep them out of material classification, shadows and depth decisions.
    ordered: std::collections::HashMap<usize, (wgpu::BindGroup, (u8, u8))>,
}

/// Smallest and largest alpha of a picture and its levels. None: nothing known, or the whole range.
pub(super) fn bounds(t:Option<&Texture>,chain:Option<&[Texture]>)->Option<(u8,u8)>{
    let t=t?;
    let (mut lo,mut hi)=(255u8,0u8);
    for tex in std::iter::once(t).chain(chain.unwrap_or_default().iter()){
        if tex.w==0 || tex.h==0 || tex.rgba.len()!=tex.w as usize*tex.h as usize{return None;}
        for px in &tex.rgba {
            lo=lo.min(px[3]); hi=hi.max(px[3]);
            if lo==0 && hi==255{return None;}
        }
    }
    Some((lo,hi))
}

impl Slots {
	/// Authored levels are independent. Generated levels use averaging with
	/// rounding (targets::mip_chain), which preserves any integral lower bound.
	pub(super) fn record(&mut self, slot: usize, base: Option<&Texture>, chain: Option<&[Texture]>) {
		fn minimum(t: &Texture) -> u8 {
			if t.w == 0 || t.h == 0 || t.rgba.len() != (t.w as usize).saturating_mul(t.h as usize) {
				return 0;
			}
			t.rgba.iter().map(|px| px[3]).min().unwrap_or(0)
		}
		let min = match chain {
			Some(levels) => levels.iter().map(minimum).min().unwrap_or(0),
			None => base.map_or(0, minimum),
		};
		if min >= 160 && slot < 4096 {
			if self.min.len() <= slot { self.min.resize(slot + 1, 0); }
			self.min[slot] = min;
		}
	}

    pub(super) fn prop(&mut self,slot:usize,t:Option<&Texture>,chain:Option<&[Texture]>){
        if slot<4096 {self.prop_bounds(slot,bounds(t,chain));}
    }
    /// `prop` with the bounds (`bounds`) already found.
    pub(super) fn prop_bounds(&mut self,slot:usize,b:Option<(u8,u8)>){
        self.ordered.remove(&slot);
        let Some(b)=b.filter(|_|slot<4096) else{return};
        if slot>=self.props.len(){self.props.resize(slot+1,(0,255));}
        self.props[slot]=b;
    }
    pub(super) fn bound(&self,slot:usize)->(u8,u8){self.props.get(slot).copied().unwrap_or((0,255))}
    pub(super) fn note_ordered(&mut self, slot: usize, bind: &wgpu::BindGroup, bounds: (u8,u8)) {
        if slot < 4096 && (bounds.0 == 255 || bounds.1 <= 186) {
            self.ordered.insert(slot, (bind.clone(), bounds));
        }
    }

    pub(super) fn has_ordered(&self) -> bool { !self.ordered.is_empty() }

    pub(super) fn ordered(&self, slot: usize, binds: &[wgpu::BindGroup]) -> Option<(u8,u8)> {
        let (bind, bounds) = self.ordered.get(&slot)?;
        (binds.get(slot)? == bind).then_some(*bounds)
    }

	pub(super) fn forget(&mut self, slot: usize) {
        self.ordered.remove(&slot);
        if let Some(a)=self.props.get_mut(slot){*a=(0,255);}
		if let Some(a) = self.min.get_mut(slot) { *a = 0; }
	}

	/// fs_tie_lt64 discards alpha >= 64/128. Use 160/255 to leave ample
	/// margin for filtering. fs_tiez_mark also accepts intermediate alpha,
	/// so only constant 255 can leave that list. Clamp and repeat samplers
	/// keep the same bounds even between mip levels. Keep the original order.
	pub(super) fn prepare(&self, args: &mut Vec<[u32; 5]>, draws: &[Draw], mark: bool) -> Lists {
		if self.min.is_empty() || draws.is_empty() { return Lists::default(); }
		let alpha = |d: &Draw| self.min.get(d.texture).copied().unwrap_or(0);
		let mut mid = false;
		let start = args.len();
		let low = bindless::push_args(args, draws.iter().copied().filter(|d| {
			let a = alpha(d);
			mid |= (160..255).contains(&a);
			a < 160
		}), true);
		let kept = args.len() - start;
		if kept == draws.len() {
			args.truncate(start);
			return Lists::default();
		}
		let marked = (mark && mid).then(|| bindless::push_args(args, draws.iter().copied().filter(|d| alpha(d) < 255), true));
		static LOG: std::sync::Once = std::sync::Once::new();
		LOG.call_once(|| {
			if std::env::var_os("RAC_GPU_PASSES").is_some() {
				let count = marked.as_ref().map_or(kept, |runs| runs.iter().map(|r| r.2 as usize).sum());
				eprintln!("tie alpha: {} draws, {} low alpha, {} stencil candidates", draws.len(), kept, count);
			}
		});
		Lists { low: Some(low), marked, visible: None, materials: Vec::new() }
	}
}

/// Replaced at each write of the indirect buffer. An empty list means no
/// matching draws. None means to use the original list (or the matching low list).
#[derive(Default)]
pub(super) struct Lists {
	low: Option<bindless::Runs>,
	marked: Option<bindless::Runs>,
	visible: Option<bindless::Runs>,
	pub(super) materials: Vec<super::material::Group>,
}

impl Lists {
	pub(super) fn main<'a>(&'a self, all: &'a bindless::Runs) -> &'a bindless::Runs {
		self.visible.as_ref().unwrap_or(all)
	}

	pub(super) fn low<'a>(&'a self, all: &'a bindless::Runs) -> &'a bindless::Runs {
		self.low.as_ref().unwrap_or(all)
	}

	pub(super) fn mark<'a>(&'a self, all: &'a bindless::Runs) -> &'a bindless::Runs {
		self.marked.as_ref().unwrap_or_else(|| self.low(all))
	}
}

/// This view only. Keep the original indirect list for other cameras, including
/// planar reflections. Use the same jittered view-projection as the vertex shader.
/// The AABB covers both morph endpoints. Missing bounds and moved ties stay in.
fn visible(scene: &super::Scene, vp: &[[f32; 4]; 4]) -> Option<Vec<Draw>> {
	use super::mirror::copy_cull::Frustum;
	let all = &scene.ties.draws;
	if all.len() < 32 || scene.tie_lod.len() != scene.tie_ranges.len() || scene.tie_lod.len() != scene.tie_cull.len() {
		return None;
	}
	let f = Frustum::new(vp);
	let mut kept = Vec::with_capacity(all.len());
	let mut pos = 0usize;
	for (i, &lod) in scene.tie_lod.iter().enumerate() {
		if lod == u8::MAX { continue; }
		let lod = lod as usize;
		let range = scene.tie_ranges[i].get(lod)?;
		let end = pos.checked_add(range.end.checked_sub(range.start)? as usize)?;
		let batch = all.get(pos..end)?;
		pos = end;
		if let Some(b) = scene.sun_bb.ties.get(i).and_then(|b| b[lod].as_ref()) {
			if !scene.tie_home.contains_key(&i) && f.rejects(b) { continue; }
		}
		kept.extend_from_slice(batch);
	}
	(pos == all.len() && kept.len() < all.len()).then_some(kept)
}

pub(super) fn build(args: &mut Vec<[u32; 5]>, all: &bindless::Runs, scene: &super::Scene, vp: &[[f32; 4]; 4], mark: bool) -> Lists {
	static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	let clip = *ENABLED.get_or_init(|| !std::env::var("RAC_TIE_VIEW").is_ok_and(|s| s == "0"));
	let culled = if clip { visible(scene, vp) } else { None };
	let view = culled.as_deref().unwrap_or(&scene.ties.draws);
	let mut lists = scene.tie_alpha.prepare(args, view, mark);
	if culled.is_some() {
		lists.visible = Some(bindless::push_args(args, view.iter().copied(), true));
		static LOG: std::sync::Once = std::sync::Once::new();
		LOG.call_once(|| {
			if std::env::var_os("RAC_GPU_PASSES").is_some() {
				eprintln!("tie view: {} of {} draws kept for the main camera", view.len(), scene.ties.draws.len());
			}
		});
	}
	lists.materials = super::material::main_groups(args, lists.main(all));
	lists
}

