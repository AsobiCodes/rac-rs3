//! When the GI grid coincides with half-size depth, the two filters have
//! identical taps. Keep both intermediate formats and both axis passes.
use super::{Post, Targets, Views, POST_SHADER, GI_BLUR_TOL};

pub(super) fn shader(mut source:String)->(String,bool) {
    let active=crate::devtune::f32("paired_blur",0.)>0.5
        && GI_BLUR_TOL==0.05 && std::env::var_os("RAC_WGSL_DIR").is_none()
        && ["fs_blur","fs_giblur"].iter().all(|entry|{
            let marker=format!("@fragment fn {entry}(");
            let Some(start)=POST_SHADER.find(&marker) else {return false;};
            let Some(end)=POST_SHADER[start..].find("\n}") else {return false;};
            source.contains(&POST_SHADER[start..start+end+2])
        });
    if active {
        source.push('\n');
        source.push_str(include_str!("paired_blur.wgsl"));
    }
    (source,active)
}

pub(super) fn mrt(device:&wgpu::Device, pl:&wgpu::PipelineLayout, shader:&wgpu::ShaderModule,
    fs:&str, formats:[wgpu::TextureFormat;2])->wgpu::RenderPipeline {
    crate::viewer::registry::render(device, &wgpu::RenderPipelineDescriptor {
        label: Some(fs), layout: Some(pl),
        vertex: wgpu::VertexState { module: shader, entry_point: Some("vs_full"), compilation_options: Default::default(), buffers: &[] },
        fragment: Some(wgpu::FragmentState {
            module: shader, entry_point: Some(fs), compilation_options: Default::default(),
            targets: &formats.map(|format| Some(wgpu::ColorTargetState {format,blend:None,write_mask:wgpu::ColorWrites::ALL})),
        }),
        primitive: Default::default(), depth_stencil: None, multisample: Default::default(),
        multiview_mask: None, cache: None,
    })
}

pub(super) fn groups(post:&Post, device:&wgpu::Device, t:&Targets, div:u32,
    gi:&[wgpu::TextureView;2])->Option<[wgpu::BindGroup;2]> {
    // Both sets of views cover whole, single-sample textures. The generation
    // guard in gi_on invalidates these bindings on any resize.
    if post.p_paired.is_none() || div!=2 || gi.iter().chain(&t.ao)
        .any(|v|v.texture().size()!=t.lin.texture().size()) {return None;}
    Some(std::array::from_fn(|i| {
        let buf=if i==0 {&post.ubuf} else {&post.ubuf_v};
        post.bind(device,buf,t,&t.scene,Views {
            lin:Some(&t.lin), ao:Some(&t.ao[i]), gi:Some(&gi[i]), ..Default::default()
        })
    }))
}
