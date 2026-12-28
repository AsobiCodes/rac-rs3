//! One entry per pass, local to the renderer. Compare live handles, including
//! views of subresources. The depth input alone is always re-viewed in full.
use wgpu::{BindGroup, BindGroupLayout, Buffer, Device, TextureView};

#[derive(Default)]
pub(super) struct Cache {
	pub(super) core: Option<Depth>,
	pub(super) mirror: Option<Depth>,
	pub(super) glow: Option<Depth>,
	pub(super) halo: Option<(TextureView, BindGroup)>,
}

pub(super) fn reuse() -> bool {
	crate::devtune::f32("lamp_reuse", 0.) > 0.5
}

pub(super) struct Depth {
	layout: BindGroupLayout,
	uniform: Buffer,
	view: TextureView,
	front: Option<[TextureView; 2]>,
	group: BindGroup,
}

pub(super) fn group(slot: &mut Option<Depth>, device: &Device, label: &'static str,
	layout: &BindGroupLayout, uniform: &Buffer, depth: &TextureView, front: Option<[&TextureView; 2]>) -> BindGroup {
	let keep = reuse();
	if !keep {
		*slot = None;
	}
	let same = slot.as_ref().filter(|old| old.view.texture() == depth.texture());
	if let Some(old) = same {
		if &old.layout == layout && &old.uniform == uniform && old.front.as_ref().map(|[a, b]| [a, b]) == front {
			return old.group.clone();
		}
	}
	let view = match same {
		Some(old) => old.view.clone(),
		None => depth.texture().create_view(&wgpu::TextureViewDescriptor {
			aspect: wgpu::TextureAspect::DepthOnly, ..Default::default()
		}),
	};
	let buffer = wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() };
	let z = wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&view) };
	let make = |entries: &[wgpu::BindGroupEntry<'_>]| device.create_bind_group(&wgpu::BindGroupDescriptor {
		label: Some(label), layout, entries,
	});
	let group = match front {
		Some([a, b]) => make(&[buffer, z,
			wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(a) },
			wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(b) }]),
		None => make(&[buffer, z]),
	};
	if keep {
		*slot = Some(Depth { layout: layout.clone(), uniform: uniform.clone(), view,
			front: front.map(|[a, b]| [a.clone(), b.clone()]), group: group.clone() });
	}
	group
}
