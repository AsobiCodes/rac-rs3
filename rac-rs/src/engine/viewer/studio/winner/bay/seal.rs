//! The renderer samples linear colour only where reverse Z is positive.
//! The library's aperture tests depth without writing it. Mark the same
//! pane after shading so sky cannot subsequently replace clear-depth water.
use wgpu::*;
pub(super) struct Seal { pipe:RenderPipeline, points:Buffer }
impl Seal {
    pub fn new(d:&Device,n:usize)->Self {
        let module=crate::viewer::registry::shader(&d, ShaderModuleDescriptor{
            label:Some("pane depth"),
            source:ShaderSource::Wgsl("@vertex fn depth(@location(0) p:vec4f)->@builtin(position) vec4f{return p;}".into()),
        });
        let pipe=crate::viewer::registry::render(&d, &RenderPipelineDescriptor{
            label:Some("pane depth"),layout:None,vertex:VertexState{
                module:&module,entry_point:Some("depth"),compilation_options:Default::default(),
                buffers:&[Some(VertexBufferLayout{array_stride:16,step_mode:VertexStepMode::Vertex,
                    attributes:&vertex_attr_array![0=>Float32x4]})],
            },primitive:Default::default(),fragment:None,multiview_mask:None,cache:None,multisample:Default::default(),
            depth_stencil:Some(DepthStencilState{format:TextureFormat::Depth32Float,depth_write_enabled:Some(true),
                depth_compare:Some(CompareFunction::GreaterEqual),stencil:Default::default(),
                // One pixel of the pane's slope nearer: the old glass behind it is tested at the samples, up to 0.4 pixels off the centre.
                bias:DepthBiasState{constant:0,slope_scale:1.,clamp:0.}}),
        });
        let points=d.create_buffer(&BufferDescriptor{label:Some("bay seal points"),size:n as u64*16,mapped_at_creation:false,
            usage:BufferUsages::VERTEX|BufferUsages::COPY_DST});
        Self{pipe,points}
    }
    pub fn record(&self,q:&Queue,e:&mut CommandEncoder,depth:&TextureView,clip:&[[f32;4]]){
        if clip.is_empty(){return;}
        // The game's own pane (its painted rings, seams and veil) lies up to 16 mm behind this one: from some places it won and came through
        // for single pictures. Nearer by a share of the distance (reverse Z: z / w grows by it), the same for the whole pane.
        let lift=crate::devtune::f32("pane_lift",0.01).clamp(0.,0.05);
        let near:Vec<[f32;4]>=clip.iter().map(|p|[p[0],p[1],p[2]*(1.+lift),p[3]]).collect();
        q.write_buffer(&self.points,0,bytemuck::cast_slice(&near));
        let mut p=e.begin_render_pass(&RenderPassDescriptor{
            label:Some("pane depth"),color_attachments:&[],depth_stencil_attachment:Some(RenderPassDepthStencilAttachment{
                view:depth,depth_ops:Some(Operations{load:LoadOp::Load,store:StoreOp::Store}),stencil_ops:None,
            }),..Default::default()
        });
        p.set_pipeline(&self.pipe);
        p.set_vertex_buffer(0,self.points.slice(..));
        p.draw(0..clip.len() as u32,0..1);
    }
}
