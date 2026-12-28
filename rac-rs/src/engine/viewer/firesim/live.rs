//! Draw only the written prefix of the particle ring until it first wraps.
//! After a wrap all slots remain eligible until the next GPU clear. Death,
//! phase and alpha are still resolved by vs_part from this frame's sim.
use wgpu::util::DeviceExt;

pub(in crate::viewer) struct Quads {
	index: Option<wgpu::Buffer>,
	written: u32,
}

impl Quads {
	pub(super) fn new(device: &wgpu::Device) -> Self {
		let enabled = super::tune("fire_live", 0.) > 0.5
			&& ["RAC_WGSL_DIR", "RAC_FIRE_SIM_WGSL", "RAC_FIRE_SIM_STEP_WGSL"].iter()
				.all(|key| std::env::var_os(key).is_none());
		// In CORNER, 3 repeats 0 and 4 repeats 2. Both vertex paths use
		// vi only to look up that corner, preserving order and diagonal.
		let index = enabled.then(|| device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
			label: Some("fire quad"),
			contents: bytemuck::cast_slice(&[0u16, 1, 2, 0, 2, 5]),
			usage: wgpu::BufferUsages::INDEX,
		}));
		Self { index, written: 0 }
	}

	pub(super) fn enabled(&self) -> bool {
		self.index.is_some()
	}

	pub(super) fn clear(&mut self) {
		self.written = 0;
	}

	pub(super) fn spawn(&mut self, n: u32, pool: u32) {
		self.written = (self.written + n).min(pool);
	}

	pub(in crate::viewer) fn draw(&self, pass: &mut wgpu::RenderPass<'_>, first: u32, pool: u32) {
		if let Some(index) = &self.index {
			pass.set_index_buffer(index.slice(..), wgpu::IndexFormat::Uint16);
			pass.draw_indexed(0..6, 0, first..first + self.written);
		} else {
			pass.draw(0..6, first..first + pool);
		}
	}
}
