//! Resolve the pack's offshore surface over the opaque terrain, using the
//! original host light bindings. The scene depth remains the terrain hit.
use crate::viewer::{gpuskin::PropsGpu, projection, registry};
use wgpu::*;

type Key = (TextureFormat, TextureFormat, u32, u32, u32);
struct Pass {
    key: Key,
    pipe: RenderPipeline,
    group: BindGroup,
    frame: Buffer,
}
pub(super) struct Surface(Option<Pass>);

impl Surface {
    pub(super) fn load(level: usize) -> Option<Self> {
        if !(crate::looks::get().studio_offshore)(level) {return None;}
        let path = super::super::profile()?.dir.join("scene.wgsl");
        std::fs::read_to_string(path).ok()?.contains("fn sh_ocean(").then_some(Self(None))
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn update(&mut self, d: &Device, q: &Queue, pg: &PropsGpu, depth: &TextureView,
        key: Key, cam: &super::backend::Camera, far: f32) {
        if self.0.as_ref().is_none_or(|p| p.key != key) {
            self.0 = Some(Pass::new(d, pg, depth, key));
        }
        let v = |[x,y,z]: [f32;3], scale: f32, w: f32| [x*scale,y*scale,z*scale,w];
        let near = projection::RETAIL_NEAR;
        let frame = [
            v(cam.right,cam.tan_half[0],near),
            v(cam.up,cam.tan_half[1],0.),
            v(cam.forward,1.,near/far),
            [key.3 as f32,key.4 as f32,cam.jitter[0],cam.jitter[1]],
        ];
        if let Some(p) = &self.0 {q.write_buffer(&p.frame,0,bytemuck::cast_slice(&frame));}
    }

    pub(super) fn draw(&self, pass: &mut RenderPass<'_>, world: &BindGroup) {
        let Some(p) = &self.0 else {return};
        pass.set_pipeline(&p.pipe);
        pass.set_bind_group(0,world,&[]);
        pass.set_bind_group(1,&p.group,&[]);
        pass.draw(0..3,0..1);
    }
}

impl Pass {
    fn new(d: &Device, pg: &PropsGpu, depth: &TextureView, key: Key) -> Self {
        let label = Some("offshore surface");
        let (images,pipe) = programs(d,pg,key);
        let frame = d.create_buffer(&BufferDescriptor {label,size:64,
            usage:BufferUsages::UNIFORM|BufferUsages::COPY_DST,mapped_at_creation:false});
        let group = d.create_bind_group(&BindGroupDescriptor {label,layout:&images,entries:&[
            BindGroupEntry {binding:6,resource:BindingResource::TextureView(depth)},
            BindGroupEntry {binding:7,resource:frame.as_entire_binding()},
        ]});
        Self {key,pipe,group,frame}
    }
}

pub(super) fn programs(d:&Device, pg:&PropsGpu, key:Key) -> (BindGroupLayout,RenderPipeline) {
        let label = Some("offshore surface");
        let entry = |binding,ty| BindGroupLayoutEntry {
            binding,ty,visibility:ShaderStages::FRAGMENT,count:None,
        };
        let images = registry::group(d,&BindGroupLayoutDescriptor {label,entries:&[
            entry(6,BindingType::Texture {sample_type:TextureSampleType::Depth,
                view_dimension:TextureViewDimension::D2,multisampled:false}),
            entry(7,BindingType::Buffer {ty:BufferBindingType::Uniform,
                has_dynamic_offset:false,min_binding_size:None}),
        ]});
        let world = registry::input(&pg.moby_pipelines[0],0);
        let layout = registry::layout(d,&PipelineLayoutDescriptor {
            label,bind_group_layouts:&[Some(&world),Some(&images)],immediate_size:0,
        });
        let module = &pg.maker.mods.plain;
        let pipe = registry::render(d,&RenderPipelineDescriptor {
            label,layout:Some(&layout),
            vertex:VertexState {module,entry_point:Some("vs_offshore"),
                compilation_options:Default::default(),buffers:&[]},
            fragment:Some(FragmentState {module,entry_point:Some("fs_offshore"),
                compilation_options:Default::default(),targets:&[Some(ColorTargetState {
                    format:key.0,blend:Some(BlendState::ALPHA_BLENDING),write_mask:ColorWrites::COLOR,
                })]}),
            primitive:Default::default(),
            depth_stencil:Some(DepthStencilState {
                format:key.1,depth_write_enabled:Some(false),depth_compare:Some(CompareFunction::Always),
                stencil:Default::default(),bias:Default::default(),
            }),
            multisample:MultisampleState {count:key.2,..Default::default()},multiview_mask:None,cache:None,
        });
        (images,pipe)
}
