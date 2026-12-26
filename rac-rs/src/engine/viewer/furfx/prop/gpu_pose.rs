//! Compute into the existing welded fur vertex buffer after the ordinary slot
//! and pose uploads. No second host copy of a high-detail character each frame.
//! The skin math is generated from the same function as the visible props.
use crate::viewer::{Vertex, gpuskin::PropsGpu, presenter::GatedQueue};
use wgpu::{Device, Buffer, BufferUsages as Use, util::DeviceExt};

pub(super) struct Pose {
	model: Buffer, selector: Buffer, pipeline: wgpu::ComputePipeline, n: u32,
}
fn source()->Option<String> {
	let shader=crate::viewer::SHADER;
	let layout=&shader[shader.find("struct PropInst {")?..];
	let records=layout[..layout.find("@vertex fn vs_props(")?].replace("@group(2)", "@group(0)");
	let body=&shader[shader.find("fn vs_props_pose(")?..];
	let code=&body[..body.find("\n}")?+2];
	let code=code.replace("-> VOut", "-> Skin").replace("return vs_main(", "return skin_out(");
	Some(records+include_str!("gpu_pose.wgsl")+&code)
}
impl Pose {
	pub(super) fn new(dev:&Device, model:&[Vertex])->Option<Self> {
		if crate::devtune::f32("fur_compute",0.)<0.5 || model.is_empty() || std::mem::size_of::<Vertex>()!=64
			|| std::mem::size_of_val(model) as u64>dev.limits().max_storage_buffer_binding_size as u64
			|| dev.limits().max_storage_buffers_per_shader_stage<4 {return None;}
        let pipeline=pose_pipe(dev)?;
		let n=model.len() as u32;
		let model=dev.create_buffer_init(&wgpu::util::BufferInitDescriptor {
			label:Some("unposed surface"),contents:bytemuck::cast_slice(model),usage:Use::STORAGE,
		});
		let selector=dev.create_buffer(&wgpu::BufferDescriptor {
			label:Some("pose slot"),size:16,usage:Use::UNIFORM|Use::COPY_DST,mapped_at_creation:false,
		});
		Some(Self {model,selector,pipeline,n})
	}
	pub(super) fn record(&self,dev:&Device,q:&GatedQueue,enc:&mut wgpu::CommandEncoder,pg:&PropsGpu,out:&Buffer,slot:u32) {
		q.write_buffer(&self.selector,0,bytemuck::cast_slice(&[slot,self.n,0u32,0]));
		// The prop pool can grow. Bind the current allocations at encode time.
		let entries=[&pg.insts,&pg.pose,&self.model,out,&self.selector];
		let entries:Vec<_>=entries.iter().enumerate().map(|(i,b)|wgpu::BindGroupEntry {
			binding:i as u32,resource:b.as_entire_binding(),
		}).collect();
		let bg=dev.create_bind_group(&wgpu::BindGroupDescriptor {
			label:Some("pose inputs"),layout:&self.pipeline.get_bind_group_layout(0),entries:&entries,
		});
		let mut p=enc.begin_compute_pass(&wgpu::ComputePassDescriptor {label:Some("fur pose"),timestamp_writes:None});
		p.set_pipeline(&self.pipeline);
		p.set_bind_group(0,&bg,&[]);
		p.dispatch_workgroups(self.n.div_ceil(64),1,1);
	}
}

static REFUSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(super) fn boot_pose(dev: &Device) {
    use std::sync::atomic::Ordering;
    REFUSED.store(false, Ordering::Release);
    REFUSED.store(pose_pipe(dev).is_none(), Ordering::Release);
}

pub(super) fn pose_pipe(dev:&Device)->Option<wgpu::ComputePipeline>{
        if crate::viewer::registry::enabled() && REFUSED.load(std::sync::atomic::Ordering::Acquire) {
            return None;
        }
		let src=source()?;
		crate::viewer::pipe_guard::optional(dev,"surface compute pose",|| {
			let module=crate::viewer::registry::shader(&dev, wgpu::ShaderModuleDescriptor {
				label:Some("surface pose"),source:wgpu::ShaderSource::Wgsl(src.into()),
			});
			crate::viewer::registry::compute(&dev, &wgpu::ComputePipelineDescriptor {
				label:Some("surface pose"),layout:None,module:&module,entry_point:Some("skin_main"),
				compilation_options:Default::default(),cache:None,
			})
		})
}
