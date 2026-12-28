//! Specialize the composite only after the independent shoreline identity
//! comparison. Ordinary, graded and shoreline draws share the same layout.
use super::{Post, COMP_RETURN, COMP_RETURN_GRADED, POST_SHADER, graded_post_shader, lattice, pair, shore_visible};
use crate::viewer::studio;

// Verify the entire integrated film before lattice and shore rewrites.
// The optional paired AO helper belongs to the engine, before the film.
pub(super) fn recognized(source:&str, graded:bool) -> bool {
    if !(crate::devtune::f32("film_anchor",0.)>0.5)
        || ["RAC_WGSL_DIR","RAC_E28_TAP"].iter().any(|key|std::env::var_os(key).is_some()) {
        return false;
    }
    let Some(spec)=crate::looks::get().shore_film.as_ref() else { return false };
    let base=pair::shader(POST_SHADER.to_owned()).replace("\r\n","\n");
    let Some((_,helper))=base.split_once(COMP_RETURN) else {return false;};
    let end=if graded {COMP_RETURN_GRADED} else {COMP_RETURN};
    let normalized=source.replace("\r\n","\n");
    let Some((_,film))=normalized.split_once(&format!("{end}{helper}\n")) else {return false;};
    let mut sha=crate::slim::sha256::Sha256::default();
    sha.update(film.as_bytes());
    sha.end()==spec.ordinary
}

pub(super) fn ordinary() -> (String,bool,Option<[u8;32]>) {
    let mut text=studio::post_source(pair::shader(POST_SHADER.to_owned()));
    let known=shore_visible::known(&text);
    let active=recognized(&text,false) && Post::project_film(&mut text);
    if crate::devtune::f32("film_anchor",0.)>0.5 {
        eprintln!("post: film anchor vertex {}",entry("fs_comp",active));
    }
    (text,active,known)
}

pub(super) fn grade(post:&Post) -> (String,&'static str) {
    let mut text=studio::post_source(graded_post_shader());
    let active=post.film_anchor && recognized(&text,true) && Post::project_film(&mut text);
    (super::glare::source(lattice::shader(text,post.lattice.is_some()), &post.glare),entry("fs_comp_grade",active))
}

pub(super) fn visibility(entries:&mut [wgpu::BindGroupLayoutEntry], active:bool) {
    if active {
        // P, half-resolution depth, bloom, linear sampler and glow.
        for item in entries {
            if matches!(item.binding,0|3|5|6|7) {item.visibility |= wgpu::ShaderStages::VERTEX;}
        }
    }
}

pub(super) fn entry(fs:&str,active:bool) -> &'static str {
    if active && matches!(fs,"fs_comp"|"fs_comp_grade") {"vs_film_anchor"} else {"vs_full"}
}

impl Post {
	/// [PC] Brightness / Contrast: the graded composite's pipeline for `format`, built on first use (pipe-guarded).
	pub(in crate::viewer) fn comp_grade(&self, device: &wgpu::Device, format: wgpu::TextureFormat) -> Option<&wgpu::RenderPipeline> {
		self.p_comp_grade
			.get_or_init(|| {
				crate::viewer::pipe_guard::guard(device, crate::viewer::pipe_guard::Effect::Grade, || {
					let (source,vertex)=grade(self);
                    let shader = crate::viewer::registry::shader(&device, wgpu::ShaderModuleDescriptor { label: Some("post grade"), source: wgpu::ShaderSource::Wgsl(crate::devtune::wgsl("post_grade", source.into())) });
					let pl = crate::viewer::registry::layout(&device, &wgpu::PipelineLayoutDescriptor { label: Some("post grade"), bind_group_layouts: &[Some(&self.layout)], immediate_size: 0 });
					crate::viewer::registry::render(&device, &wgpu::RenderPipelineDescriptor {
						label: Some("fs_comp_grade"),
						layout: Some(&pl),
						vertex: wgpu::VertexState { module: &shader, entry_point: Some(vertex), compilation_options: Default::default(), buffers: &[] },
						fragment: Some(wgpu::FragmentState { module: &shader, entry_point: Some("fs_comp_grade"), compilation_options: Default::default(), targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })] }),
						primitive: Default::default(),
						depth_stencil: None,
						multisample: wgpu::MultisampleState { count: crate::viewer::scene_msaa::msaa(), ..Default::default() },
						multiview_mask: None,
						cache: None,
					})
				})
			})
			.as_ref()
	}
}
