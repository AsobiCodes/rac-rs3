//! Draws the shapes of a mod's page on the interface's sheet, under its texts. The objects live as long as pages are drawn.
use super::{List, UNIT, mesh::Mesh};
use crate::ui::kit::Scale;
use std::sync::{Arc, Mutex};

const CODE: &str = "
@group(0) @binding(0) var<uniform> win: vec4<f32>;
struct V { @builtin(position) at: vec4<f32>, @location(0) c: vec4<f32> }
@vertex fn vs(@location(0) p: vec2<f32>, @location(1) c: vec4<f32>) -> V {
	return V(vec4<f32>(p.x / win.x * 2.0 - 1.0, 1.0 - p.y / win.y * 2.0, 0.0, 1.0), c);
}
@fragment fn fs(v: V) -> @location(0) vec4<f32> { return vec4<f32>(v.c.rgb * v.c.a, v.c.a); }
";

struct Kept {
	device: wgpu::Device,
	format: wgpu::TextureFormat,
	pipe: wgpu::RenderPipeline,
	group: wgpu::BindGroup,
	size: wgpu::Buffer,
	/// What the buffers hold.
	shown: Option<(Arc<List>, (u32, u32), wgpu::Buffer, wgpu::Buffer, u32)>,
}
static KEPT: Mutex<Option<Kept>> = Mutex::new(None);
/// The page that the next `draw` shows (window thread sets it with the page itself).
static NEXT: Mutex<Option<Arc<List>>> = Mutex::new(None);

pub fn show(l: Arc<List>) {
	*NEXT.lock().unwrap_or_else(|e| e.into_inner()) = Some(l);
}

fn kept(d: &wgpu::Device, format: wgpu::TextureFormat) -> Kept {
	let shader = d.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("mod page"), source: wgpu::ShaderSource::Wgsl(CODE.into()) });
	let size = d.create_buffer(&wgpu::BufferDescriptor {
		label: Some("mod page size"),
		size: 16,
		usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
		mapped_at_creation: false,
	});
	let blend = wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING;
	let pipe = d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
		label: Some("mod page"),
		layout: None,
		vertex: wgpu::VertexState {
			module: &shader,
			entry_point: Some("vs"),
			compilation_options: Default::default(),
			buffers: &[Some(wgpu::VertexBufferLayout {
				array_stride: 24,
				step_mode: wgpu::VertexStepMode::Vertex,
				attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x4],
			})],
		},
		fragment: Some(wgpu::FragmentState {
			module: &shader,
			entry_point: Some("fs"),
			compilation_options: Default::default(),
			targets: &[Some(wgpu::ColorTargetState { format, blend: Some(blend), write_mask: wgpu::ColorWrites::ALL })],
		}),
		primitive: Default::default(),
		depth_stencil: None,
		multisample: Default::default(),
		multiview_mask: None,
		cache: None,
	});
	let group = d.create_bind_group(&wgpu::BindGroupDescriptor {
		label: Some("mod page"),
		layout: &pipe.get_bind_group_layout(0),
		entries: &[wgpu::BindGroupEntry { binding: 0, resource: size.as_entire_binding() }],
	});
	Kept { device: d.clone(), format, pipe, group, size, shown: None }
}
fn filled(d: &wgpu::Device, data: &[u8], usage: wgpu::BufferUsages) -> wgpu::Buffer {
	let b = d.create_buffer(&wgpu::BufferDescriptor { label: Some("mod page"), size: data.len() as u64, usage, mapped_at_creation: true });
	if let Ok(mut v) = b.slice(..).get_mapped_range_mut() {
		v.copy_from_slice(data);
	}
	b.unmap();
	b
}

/// Nothing happens unless `show` came before it for this picture.
pub fn draw(d: &wgpu::Device, enc: &mut wgpu::CommandEncoder, target: &wgpu::Texture) {
	let Some(list) = NEXT.lock().unwrap_or_else(|e| e.into_inner()).take() else { return };
	// Left over from a picture that was never drawn, and the page is gone since: not over another menu page.
	if super::current().is_none() {
		return;
	}
	let mut guard = KEPT.lock().unwrap_or_else(|e| e.into_inner());
	if guard.as_ref().is_some_and(|k| k.format != target.format() || k.device != *d) {
		*guard = None;
	}
	let k = guard.get_or_insert_with(|| kept(d, target.format()));
	let win = (target.width(), target.height());
	if !k.shown.as_ref().is_some_and(|s| Arc::ptr_eq(&s.0, &list) && s.1 == win) {
		let sc = Scale::fit(win.0, win.1);
		let m = Mesh::build(&list.shapes, sc.s / UNIT, [sc.ox, sc.oy]);
		k.shown = None;
		if m.indices.is_empty() {
			return;
		}
		let vertices = filled(d, bytemuck::cast_slice(&m.vertices), wgpu::BufferUsages::VERTEX);
		let indices = filled(d, bytemuck::cast_slice(&m.indices), wgpu::BufferUsages::INDEX);
		let size = filled(d, bytemuck::cast_slice(&[win.0 as f32, win.1 as f32, 0., 0.]), wgpu::BufferUsages::COPY_SRC);
		enc.copy_buffer_to_buffer(&size, 0, &k.size, 0, 16);
		k.shown = Some((list, win, vertices, indices, m.indices.len() as u32));
	}
	let Some((_, _, vertices, indices, count)) = &k.shown else { return };
	let view = target.create_view(&Default::default());
	let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
		label: Some("mod page"),
		color_attachments: &[Some(wgpu::RenderPassColorAttachment {
			view: &view,
			depth_slice: None,
			resolve_target: None,
			ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
		})],
		depth_stencil_attachment: None,
		timestamp_writes: None,
		occlusion_query_set: None,
		multiview_mask: None,
	});
	pass.set_pipeline(&k.pipe);
	pass.set_bind_group(0, &k.group, &[]);
	pass.set_vertex_buffer(0, vertices.slice(..));
	pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
	pass.draw_indexed(0..*count, 0, 0..1);
}
