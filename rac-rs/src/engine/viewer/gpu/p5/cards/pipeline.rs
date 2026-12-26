use super::{Device,RenderPipeline};
pub(in crate::viewer) struct Pipes { pub colour:RenderPipeline,pub depth:RenderPipeline }
impl Pipes {
    pub(in crate::viewer) fn new(dev:&Device,layout:&wgpu::PipelineLayout,format:wgpu::TextureFormat,depth_format:wgpu::TextureFormat)->Option<Self> {
        if crate::devtune::f32("scene_cards",0.)<0.5 || std::env::var_os("RAC_STUDIO_CARD_ATLAS").is_none(){return None;}
        let start=crate::viewer::SHADER.find("fn world_clip(")?;
        let clip=&crate::viewer::SHADER[start..];
        let code=String::from(&clip[..clip.find("\n}")?+2])+"\n"+include_str!("../cards.wgsl");
        crate::viewer::pipe_guard::optional(dev,"distant cards",|| {
            let module=crate::viewer::registry::shader(&dev, wgpu::ShaderModuleDescriptor {
                label:Some("distant plant surfaces"),source:wgpu::ShaderSource::Wgsl(code.into()),
            });
            let attrs=wgpu::vertex_attr_array![0=>Float32x4,1=>Float32x4,2=>Float32x4,3=>Float32x4,4=>Float32x4,
                5=>Float32x4,6=>Float32x4,7=>Float32x4,8=>Float32x4];
            let make=|depth| crate::viewer::registry::render(&dev, &wgpu::RenderPipelineDescriptor {
                label:Some("distant plant coverage"),layout:Some(layout),
                vertex:wgpu::VertexState {module:&module,entry_point:Some("card_vs"),compilation_options:Default::default(),
                    buffers:&[Some(wgpu::VertexBufferLayout {array_stride:144,step_mode:wgpu::VertexStepMode::Instance,attributes:&attrs})]},
                fragment:Some(wgpu::FragmentState {module:&module,entry_point:Some("card_fs"),compilation_options:Default::default(),
                    targets:&[Some(wgpu::ColorTargetState {format,blend:None,write_mask:if depth {wgpu::ColorWrites::empty()} else {wgpu::ColorWrites::ALL}})]}),
                depth_stencil:Some(wgpu::DepthStencilState {
                    format:depth_format,depth_write_enabled:Some(true),depth_compare:Some(crate::gs_state::ztest()),
                    bias:wgpu::DepthBiasState {constant:if depth {crate::viewer::tiez::z_bias()} else {0},..Default::default()},
                    stencil:Default::default(),
                }),
                primitive:Default::default(),multisample:wgpu::MultisampleState {count:crate::viewer::scene_msaa::msaa(),..Default::default()},
                cache:None,multiview_mask:None,
            });
            Self {colour:make(false),depth:make(true)}
        })
    }
}
