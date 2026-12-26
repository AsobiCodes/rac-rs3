//! Keep packet order intact. Each run contributes its original complete quads.
use super::{Gpu, Vertex};

pub(super) fn use_bit(bit: u32) -> bool {
	(crate::devtune::f32("packet_fast", 0.) as u32 & bit) != 0
}

pub(super) fn vertices<'a>(g: &Gpu, runs: impl Iterator<Item=&'a [Vertex]> + Clone, count: usize) -> wgpu::Buffer {
	use crate::viewer::framebuf;
	let bytes = (count * std::mem::size_of::<Vertex>()) as u64;
	let label = "replace layer vertices";
	let usage = wgpu::BufferUsages::VERTEX;
	if use_bit(8) {
		let buf = framebuf::frame_buffer(&g.device, label, bytes, usage);
		if let Some(mut staging) = g.queue.write_buffer_with(&buf, 0, std::num::NonZeroU64::new(bytes).unwrap()) {
			let mut start = 0;
			for run in runs.clone() {
				let data = bytemuck::cast_slice::<Vertex, u8>(run);
				staging.slice(start..start + data.len()).copy_from_slice(data);
				start += data.len();
			}
			drop(staging);
			return buf;
		}
	}
	let all: Vec<_> = runs.flatten().copied().collect();
	framebuf::upload(&g.device, &g.queue, label, bytemuck::cast_slice(&all), usage)
}
