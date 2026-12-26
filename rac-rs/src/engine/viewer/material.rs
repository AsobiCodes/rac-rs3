//! Use the existing no-metal variant only for non-metal geometry. Pipeline
//! layouts, depth writes, culling, blend order and fire shadows stay the same.
//! A warmup in progress falls back to the frame's regular pipeline.

use super::{bindless, metalpipe::Pipes, Draw};
use wgpu::{RenderPass, RenderPipeline};

/// A plain vertex reads bits 16..19. A texture-array vertex instead reads
/// bits 12..15 of the first instance. Check all four bits, even though only
/// the first one gates metal_look. Never infer this flag from a texture.
const MASK: u32 = super::metalfx::DRAW_FLAGS;
const ARRAY_MASK: u32 = MASK >> 4;
const MIN_RUN: usize = 48;

pub(super) fn enabled() -> bool {
	static ENABLE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	*ENABLE.get_or_init(|| !std::env::var("RAC_MATERIAL_GROUPS").is_ok_and(|s| s == "0"))
}

pub(super) struct Group {
	cull: u8,
	offset: u64,
	count: u32,
	plain: bool,
	finish: bool,
}

/// Split only long spans with no metal. Adjacent small spans stay together
/// in the regular shader. Offsets refer to exactly the same indirect buffer.
fn split(runs: &bindless::Runs, len: usize, plain: impl Fn(usize) -> bool, mut emit: impl FnMut(Group)) {
	let mut at = 0;
	for &(cull, off, count) in runs {
		let mut send = |lo: usize, hi: usize, plain| {
			if lo < hi { emit(Group { cull, offset: off + (lo - at) as u64 * 20, count: (hi - lo) as u32, plain, finish: false }); }
		};
		let end = at + count as usize;
		let mut start = at;
		if end <= len && count as usize >= MIN_RUN {
			let mut i = at;
			while i < end {
				if !plain(i) { i += 1; continue; }
				let lo = i;
				while i < end && plain(i) { i += 1; }
				if i - lo >= MIN_RUN {
					send(start, lo, false);
					send(lo, i, true);
					start = i;
				}
			}
		}
		send(start, end, false);
		at = end;
	}
}

/// The main view can differ from both the reflection and stencil lists.
/// Read the flags from the argument buffer as it is built, before upload.
pub(super) fn main_groups(args: &[[u32; 5]], runs: &bindless::Runs) -> Vec<Group> {
	let mut groups = Vec::new();
	let Some(&(_, off, _)) = runs.first().filter(|_| enabled()) else { return groups };
	let Some(args) = args.get((off / 20) as usize..) else { return groups };
	split(runs, args.len(), |i| args[i][4] & ARRAY_MASK == 0, |g| groups.push(g));
	for g in &mut groups {
		let first = ((g.offset - off) / 20) as usize;
		g.finish = !g.plain && args.get(first..first + g.count as usize)
			.is_some_and(|slice| slice.iter().all(|arg| !mirror(arg[4] << 4)));
	}
	if !groups.iter().any(|g| g.plain || g.finish) { groups.clear(); }
	groups
}

fn mirror(inst: u32) -> bool {
	(inst >> super::metalfx::KIND_SHIFT) & 3 == u32::from(crate::pack::METAL_MIRROR)
}

pub(super) fn ties(pass: &mut RenderPass<'_>, bl: &bindless::Bindless, groups: &[Group]) -> bool {
	let Some((buf, _)) = bl.indirect.as_ref().filter(|_| !groups.is_empty()) else { return false };
	let Some(plain) = bl.tie.plain_if_ready() else { return false };
	let full = &bl.tie[0];
	let finish = bl.tie.finish_if_ready().map_or(full, |t| &t[0]);
	for g in groups {
		let p = if g.plain { &plain[0] } else if g.finish { finish } else { full };
		pass.set_pipeline(&p[g.cull as usize]);
		pass.multi_draw_indexed_indirect(buf, g.offset, g.count);
	}
	true
}

pub(super) fn copy(pass: &mut RenderPass<'_>, bl: &bindless::Bindless, draws: &[Draw], runs: &bindless::Runs, buf: &wgpu::Buffer, flip: impl Fn(u8) -> usize) -> bool {
	if draws.len() < MIN_RUN { return false; }
	let Some(plain) = bl.pipeline.plain_if_ready() else { return false };
	let light_cull = bl.pipeline_cull.plain_if_ready();
	let full = bl.pipeline.aux_view();
	let full_cull = bl.pipeline_cull.aux_view();
	split(runs, draws.len(), |i| bindless::first_instance(&draws[i]) & ARRAY_MASK == 0, |g| {
		let p = if g.cull != 0 {
			let c = if g.plain { light_cull.unwrap_or(full_cull) } else { full_cull };
			&c[flip(g.cull)]
		} else if g.plain { plain } else { full };
		pass.set_pipeline(p);
		pass.multi_draw_indexed_indirect(buf, g.offset, g.count);
	});
	true
}

/// Direct draws use the instance number actually sent to the vertex stage.
/// Rebind only on a change of pipeline or texture. In particular a run of
/// culled props no longer switches to the two-sided pipeline between draws.
pub(super) fn direct<'a>(
	pass: &mut RenderPass<'_>, pipeline: &Pipes<RenderPipeline>, cull: &Pipes<[RenderPipeline; 2]>,
	groups: &[wgpu::BindGroup], draws: impl Iterator<Item = &'a Draw>, instance: impl Fn(&Draw) -> u32,
	flip: impl Fn(u8) -> usize, can_specialize: bool, auxiliary: bool,
) {
	let full = (auxiliary && can_specialize).then(|| pipeline.aux_view());
	let full_cull = (auxiliary && can_specialize).then(|| cull.aux_view());
	let light = can_specialize.then(|| pipeline.plain_if_ready()).flatten();
	let light_cull = can_specialize.then(|| cull.plain_if_ready()).flatten();
	let use_finish = can_specialize && !auxiliary;
	let finish = use_finish.then(|| pipeline.finish_if_ready()).flatten();
	let finish_cull = use_finish.then(|| cull.finish_if_ready()).flatten();
	let mut last = None;
	let mut slot = None;
	for d in draws {
		let inst = instance(d);
		let plain = inst & MASK == 0 && if d.cull == 0 { light.is_some() } else { light_cull.is_some() };
		let soft = !plain && !mirror(inst) && if d.cull == 0 { finish.is_some() } else { finish_cull.is_some() };
		if last != Some((d.cull, plain, soft)) {
			let p = if d.cull == 0 {
				if plain { light.unwrap() } else if soft { finish.unwrap() } else { full.unwrap_or_else(|| &**pipeline) }
			} else {
				let c = if plain { light_cull.unwrap() } else if soft { finish_cull.unwrap() } else { full_cull.unwrap_or_else(|| &**cull) };
				&c[flip(d.cull)]
			};
			pass.set_pipeline(p);
			last = Some((d.cull, plain, soft));
		}
		if slot != Some(d.texture) {
			pass.set_bind_group(1, &groups[d.texture], &[]);
			slot = Some(d.texture);
		}
		pass.draw_indexed(d.start..d.start + d.count, 0, inst..inst + 1);
	}
}
