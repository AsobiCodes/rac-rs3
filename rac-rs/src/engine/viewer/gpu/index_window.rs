//! Small-card actor index moves. Keep a single active bank and one reusable
//! transfer window. The two legs of each copy are disjoint wgpu buffers.
//! Fresh indices are still queued after all retained ranges have moved.
use super::{GatedQueue, GrowPlan, Scene, plan64};
use wgpu::{Buffer, BufferUsages as Use, CommandEncoder, Device};

const WINDOW: usize = 8 << 20;
type Copy = (u32, u32, u32);

pub(super) fn capacity(full: usize) -> usize {
	if full > WINDOW && crate::devtune::f32("index_window", 0.) > 0.5
		&& crate::devtune::f32("body_ready", 0.) < 0.5
		&& crate::vram::now().is_some_and(|c| c.budget < 6_600_000_000)
	{
		eprintln!("memory: actor index window {WINDOW} bytes, full bank {full}");
		WINDOW
	} else { full }
}

/// Insertions preserve the order of the retained runs. Replacements can
/// move runs in both directions. Reject arbitrary permutations before
/// recording anything, so the caller can use its ordinary full rebuild.
pub(super) fn fits(bank: &Buffer, temp: &Buffer, copies: &[Copy], end: usize) -> bool {
	let flags = Use::COPY_DST | Use::COPY_SRC;
	if temp.size() != WINDOW as u64 || temp.size() >= bank.size() || bank == temp
		|| end as u64 > bank.size() / 4 || !bank.usage().contains(flags | Use::INDEX)
		|| !temp.usage().contains(flags) || !plan64::body_install::available(bank)
		|| !plan64::body_install::available(temp) || crate::devtune::f32("index_window", 0.) <= 0.5
		|| crate::devtune::f32("body_ready", 0.) >= 0.5 { return false; }
	let (mut a, mut b) = (0u64, 0u64);
	for &(s, d, n) in copies {
		if n == 0 || u64::from(s) < a || u64::from(d) < b { return false; }
		a = u64::from(s) + u64::from(n);
		b = u64::from(d) + u64::from(n);
		if a > bank.size() / 4 || b > end as u64 { return false; }
	}
	true
}

fn transfer(enc: &mut CommandEncoder, bank: &Buffer, temp: &Buffer, batch: &[Copy]) {
	let mut offset = 0;
	for &(s, _, n) in batch {
		enc.copy_buffer_to_buffer(bank, u64::from(s)*4, temp, offset, u64::from(n)*4);
		offset += u64::from(n)*4;
	}
	offset = 0;
	for &(_, d, n) in batch {
		enc.copy_buffer_to_buffer(temp, offset, bank, u64::from(d)*4, u64::from(n)*4);
		offset += u64::from(n)*4;
	}
}

/// Monotone, non-overlapping input and output runs are required by fits().
/// A left shift can overlap earlier left shifts, never a later source.
/// Mirror that order for right shifts. Gather each strip before scattering.
pub(super) fn record(device: &Device, queue: &GatedQueue, bank: &Buffer, temp: &Buffer, copies: &[Copy]) {
	let _span = crate::viewer::profile::span("index_window");
	let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("actor index window") });
	let mut batch = Vec::new();
	let cap = (WINDOW / 4) as u32;
	let mut free = cap;
	let left = copies.iter().filter(|(s,d,_)| s > d);
	let right = copies.iter().rev().filter(|(s,d,_)| s < d);
	for &(s, d, len) in left.chain(right) {
		let mut remain = len;
		while remain != 0 {
			let take = remain.min(free);
			let offset = if s > d { len-remain } else { remain-take };
			batch.push((s+offset, d+offset, take));
			remain -= take;
			free -= take;
			if free == 0 {
				transfer(&mut enc, bank, temp, &batch);
				batch.clear();
				free = cap;
			}
		}
	}
	transfer(&mut enc, bank, temp, &batch);
	queue.move_indices(enc.finish());
}

pub(super) fn append(device: &Device, queue: &GatedQueue, scene: &Scene, plan: &GrowPlan) -> bool {
	let bank = &scene.props.ibuf;
	let Some(temp) = scene.props_ibuf_spare.as_ref() else { return false };
	if !fits(bank, temp, &plan.copies, plan.n_idx) { return false; }
	if plan.copies.iter().any(|(s,d,_)| s != d) {
		record(device, queue, bank, temp, &plan.copies);
	}
	for (dst, r) in &plan.chunks {
		queue.write_buffer(bank, *dst as u64 * 4, bytemuck::cast_slice(&plan.fresh[r.clone()]));
	}
	true
}
