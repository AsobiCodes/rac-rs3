//! Native 1x DLSS and a direct, ungraded HUD. The old copy sampled
//! scene depth exactly once at the same pixel to write a second image.
//! Load the original attachment instead. No sampled depth in this group.
use super::{SlotGpu, SHADER, copy_depth, make_pipe};
use wgpu::*;

pub(super) struct Native {
    pipeline: RenderPipeline,
    group: Option<BindGroup>,
}

impl Native {
    pub(super) fn new(device:&Device, layout:&BindGroupLayout, colour:TextureFormat, depth:TextureFormat) -> Option<Self> {
        if crate::devtune::f32("hud_native",0.)<=0.5 || crate::viewer::scene_msaa::msaa()!=1 ||
            !depth.has_stencil_aspect() ||
            ["RAC_WGSL_DIR","RAC_E28_TAP","RAC_GPU_PASSES"].iter().any(|k|std::env::var_os(k).is_some())
        {return None;}
        let (header,_)=SHADER.split_once("struct CopyOut")?;
        let source=format!("{header}\n{}",r#"
@fragment fn fs_native_hud(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    return vec4<f32>(ld(vec2<i32>(pos.xy), u.size.zw), 1.0);
}
"#);
        let shader=crate::viewer::registry::shader(device,ShaderModuleDescriptor {
            label:Some("upscale native HUD"), source:ShaderSource::Wgsl(source.into()),
        });
        let mut z=copy_depth(depth);
        z.depth_write_enabled=Some(false);
        let pipeline=make_pipe(device,&shader,"fs_native_hud",layout,(colour,Some(z),1));
        Some(Self {pipeline,group:None})
    }

    pub(super) fn update(&mut self, device:&Device, layout:&BindGroupLayout, ubuf:&Buffer, output:&TextureView) {
        self.group=Some(device.create_bind_group(&BindGroupDescriptor {
            label:Some("native HUD colour only"),layout,entries:&[
                BindGroupEntry{binding:0,resource:ubuf.as_entire_binding()},
                BindGroupEntry{binding:1,resource:BindingResource::TextureView(output)},
            ],
        }));
    }
}

impl SlotGpu {
    pub(in crate::viewer::upscale) fn native_draw(&self, scene:&TextureView)->Option<(&RenderPipeline,&BindGroup)> {
        let t=self.targets.as_ref()?;
        let native=self.native.as_ref()?;
        let z=scene.texture();
        if t.render!=t.win || z.size()!=t.depth.texture().size() || z.format()!=self.formats.1
            || z.sample_count()!=1 || t.msaa.texture().sample_count()!=1 || t.depth.texture().sample_count()!=1
            || !z.usage().contains(TextureUsages::RENDER_ATTACHMENT) {return None;}
        Some((&native.pipeline,native.group.as_ref()?))
    }
}
