//! Opt-in diagnostic only. Stripe counters to reduce contention, asynchronously
//! report one full frame at a time. Never include these runs in speed results.
use wgpu::{Buffer, BufferUsages as Use, CommandEncoder, Device};

const BYTES: u64 = 4096 * 8 * 4;
pub(in crate::viewer) fn on() -> bool { crate::devtune::f32("studio_meter", 0.) > 0.5 }

pub(in crate::viewer) fn fallback()->bool { !on() && crate::devtune::f32("studio_fallback",0.)>0.5 }
pub(super) fn enabled()->bool { on() || fallback() }
pub(super) fn layout() -> wgpu::BindGroupLayoutEntry {
	wgpu::BindGroupLayoutEntry {
		binding: 18, count: None, visibility: wgpu::ShaderStages::FRAGMENT,
		ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: false },
			has_dynamic_offset: false, min_binding_size: None },
	}
}

pub(super) struct Meter {
	bins: Buffer,
	device: Device,
	frame: u64,
}

impl Meter {
	pub(super) fn new(device: &Device) -> Self {
		let bins = device.create_buffer(&wgpu::BufferDescriptor {
			label: Some("studio work counters"), size: BYTES, mapped_at_creation: false,
			usage: Use::STORAGE | Use::COPY_SRC | Use::COPY_DST,
		});
		Self { bins, device: device.clone(), frame: 0 }
	}
	pub(super) fn bind<'a>(&'a self, entries: &mut Vec<wgpu::BindGroupEntry<'a>>) {
		entries.push(wgpu::BindGroupEntry { binding: 18, resource: self.bins.as_entire_binding() });
	}
	pub(super) fn frame(&mut self, enc: &mut CommandEncoder, active: bool) {
		let frame = self.frame;
		if active && frame > 0 && frame % 12 == 0 {
			let buf = self.device.create_buffer(&wgpu::BufferDescriptor {
				label: Some("studio counter readback"), size: BYTES, mapped_at_creation: false,
				usage: Use::MAP_READ | Use::COPY_DST,
			});
			enc.copy_buffer_to_buffer(&self.bins, 0, &buf, 0, BYTES);
			let read = buf.clone();
			enc.map_buffer_on_submit(&buf, wgpu::MapMode::Read, .., move |result| {
				if result.is_err() { return; }
				let mut totals = [0u64; 8];
				{
					let Ok(view) = read.slice(..).get_mapped_range() else { read.unmap(); return };
					for (i, &v) in bytemuck::cast_slice::<u8, u32>(&view).iter().enumerate() { totals[i & 7] += v as u64; }
				}
				read.unmap();
				if fallback() && crate::viewer::studio::receiver::fades(){
                    eprintln!("contact records frame {frame} ordered actor candidates covered origin normal exact nearby {:?}",totals);
                    return;
                }
                if fallback() {eprintln!("studio fallback: frame {frame} attempts matched placed placed_matched {:?}",totals);return;}
				eprintln!("studio work: frame {frame} shaded lights lit samples shadow contact reflection other {:?}", totals);
			});
		}
		enc.clear_buffer(&self.bins, 0, None);
		self.frame += 1;
	}
}
