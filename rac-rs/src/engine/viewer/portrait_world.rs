//! Opt-in dense coat in the native level pass. The immutable strand buffer
//! stays on the device. Only the displayed pose and camera change per draw.
use super::{Gpu, Uniforms, pipe_guard, pipewarm, registry, targets};
use wgpu::util::DeviceExt;

const LABEL: Option<&str> = Some("portrait world");
const HEADER: u64 = 8 * 16;
const JOINTS: usize = 256;

pub(in crate::viewer) struct Hair {
    pipeline: wgpu::RenderPipeline,
    bind: wgpu::BindGroup,
    frame: wgpu::Buffer,
    rows: wgpu::Buffer,
    count: u32,
    head: usize,
    joint: usize,
    last: usize,
}

impl Hair {
    fn new(gpu: &Gpu) -> Option<Self> {
        let coat = crate::portrait::Coat::load()?;
        let count = u32::try_from(coat.rows.len()).ok()?;
        if count == 0 || coat.rows.len().checked_sub(coat.head)? != coat.tail.len() {
            return None;
        }
        let mut last = coat.joint;
        let mut weights = Vec::with_capacity(coat.tail.len().max(1));
        for skin in &coat.tail {
            let mut row = [0f32; 8];
            for k in 0..3 {
                if skin.weights[k] == 0. { continue; }
                last = last.max(skin.joints[k] as usize);
                row[k] = skin.joints[k] as f32;
                row[k+4] = skin.weights[k];
            }
            weights.push(row);
        }
        if weights.is_empty() { weights.push([0.; 8]); }
        if last >= JOINTS { return None; }
        let d = &gpu.device;
        let result = pipe_guard::optional(d, "portrait world", || {
            let rows = d.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: LABEL, contents: bytemuck::cast_slice(&coat.rows), usage: wgpu::BufferUsages::VERTEX,
            });
            let tail = d.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: LABEL, contents: bytemuck::cast_slice(&weights), usage: wgpu::BufferUsages::STORAGE,
            });
            let frame = d.create_buffer(&wgpu::BufferDescriptor {
                label: LABEL, size: HEADER + JOINTS as u64 * 48, mapped_at_creation: false,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            });
            let entry = |binding, visibility, ty| wgpu::BindGroupLayoutEntry {
                binding, visibility, count: None,
                ty: wgpu::BindingType::Buffer { ty, has_dynamic_offset: false, min_binding_size: None },
            };
            let layout = registry::group(d, &wgpu::BindGroupLayoutDescriptor {
                label: LABEL, entries: &[
                    entry(0, wgpu::ShaderStages::VERTEX_FRAGMENT, wgpu::BufferBindingType::Uniform),
                    entry(1, wgpu::ShaderStages::VERTEX, wgpu::BufferBindingType::Storage { read_only: true }),
                ],
            });
            let bind = d.create_bind_group(&wgpu::BindGroupDescriptor {
                label: LABEL, layout: &layout, entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: frame.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: tail.as_entire_binding() },
                ],
            });
            let pipeline = Self::pipeline(gpu, &layout);
            Self { pipeline, bind, frame, rows, count, head: coat.head, joint: coat.joint, last }
        });
        if result.is_some() {
            eprintln!("portrait world: {} head + {} tail, joint {}, {}x MSAA",
                coat.head, coat.tail.len(), coat.joint, targets::msaa());
        }
        result
    }

    fn pipeline(gpu: &Gpu, layout: &wgpu::BindGroupLayout) -> wgpu::RenderPipeline {
        let d = &gpu.device;
        let pl = registry::layout(d, &wgpu::PipelineLayoutDescriptor {
            label: LABEL, bind_group_layouts: &[Some(layout)], immediate_size: 0,
        });
        let module = registry::shader(d, wgpu::ShaderModuleDescriptor {
            label: LABEL, source: wgpu::ShaderSource::Wgsl(include_str!("portrait_world.wgsl").into()),
        });
        let cache = pipewarm::cache();
        registry::render(d, &wgpu::RenderPipelineDescriptor {
            label: LABEL, layout: Some(&pl), multiview_mask: None, cache: cache.as_ref().map(|c| &c.cache),
            vertex: wgpu::VertexState {
                module: &module, entry_point: Some("vs_hair"), compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: 96, step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &wgpu::vertex_attr_array![0=>Float32x4,1=>Float32x4,2=>Float32x4,
                        3=>Float32x4,4=>Float32x4,5=>Float32x4],
                })],
            },
            fragment: Some(wgpu::FragmentState {
                module: &module, entry_point: Some("fs_hair"), compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: gpu.config.format, blend: None, write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleStrip, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: gpu.depth_format, depth_write_enabled: Some(true), depth_compare: Some(crate::gs_state::ztest()),
                stencil: Default::default(), bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState { count: targets::msaa(), ..Default::default() },
        })
    }
}

pub(in crate::viewer) fn draw(gpu: &Gpu, pass: &mut wgpu::RenderPass<'_>, u: &Uniforms) {
    let Some(pose) = crate::portrait::world_pose() else { return };
    let Some(h) = gpu.portrait_world.get_or_init(|| Hair::new(gpu)) else { return };
    if pose.len() <= h.last { return; }
    let info = [h.head as f32, h.joint as f32, u8::from(gpu.config.format.is_srgb()) as f32, 0.];
    let [x,y,z,w] = u.view_proj;
    let header = [x,y,z,w,u.eye,u.sun,u.ambient[1],info];
    gpu.queue.write_buffer(&h.frame, 0, bytemuck::cast_slice(&header));
    gpu.queue.write_buffer(&h.frame, HEADER, bytemuck::cast_slice(&pose[..=h.last]));
    pass.set_pipeline(&h.pipeline);
    pass.set_bind_group(0, &h.bind, &[]);
    pass.set_vertex_buffer(0, h.rows.slice(..));
    pass.draw(0..8, 0..h.count);
    // Ocean and blended moby draws inherit the level bind.
    pass.set_bind_group(0, &gpu.ubind, &[]);
}
