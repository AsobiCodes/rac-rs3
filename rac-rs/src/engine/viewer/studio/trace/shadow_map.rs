//! One orthographic shadow map for nearby dynamic casters. Each texel keeps
//! all occupied depth slices. The lighting pass can reject a whole light
//! segment only if its conservative footprint misses every occupied slice.
use super::{Trace,GatedQueue};
use wgpu::{Buffer,BufferUsages as Use,CommandEncoder,Device,BindGroup,ComputePipeline};
struct Job(ComputePipeline,BindGroup);
pub(in crate::viewer) struct ShadowMap {
    map:Buffer,
    params:Buffer,
    raster:Job,
    levels:[Job;4],
}
impl ShadowMap {
    pub(in crate::viewer) fn new(d:&Device,map:&Buffer,t:&Trace)->Self {
        let module=module(d);
        let params=d.create_buffer(&wgpu::BufferDescriptor{
            label:Some("posed caster groups"),size:16+64*32,usage:Use::UNIFORM|Use::COPY_DST,mapped_at_creation:false,
        });
        let make=|entry:&str,data:&[&Buffer]| {
            let pipeline=program(d,&module,entry);
            let entries:Vec<_>=data.iter().enumerate().map(|(i,b)|wgpu::BindGroupEntry{
                binding:i as u32,resource:b.as_entire_binding(),
            }).collect();
            let bind=d.create_bind_group(&wgpu::BindGroupDescriptor{
                label:Some(entry),layout:&pipeline.get_bind_group_layout(0),entries:&entries,
            });
            Job(pipeline,bind)
        };
        let raster=make("stamp",&[map,&params,&t.vertex,&t.index]);
        let levels=["tile2","tile4","tile8","tile16"].map(|name|make(name,&[map]));
        eprintln!("winner: layered shadow map active, 32 depth slices");
        Self{map:map.clone(),params,raster,levels}
    }

    pub(in crate::viewer) fn record(&self,q:&GatedQueue,e:&mut CommandEncoder,t:&Trace,anchor:[f32;4]){
        e.clear_buffer(&self.map,0,None);
        let Some(chunks)=t.chunks.as_ref() else{return};
        if !t.visible || !chunks.ready_for_map() || anchor[..3].iter().any(|a|!a.is_finite() || a.abs()>4096.) {return;}
        let mut words=[0u32;4+32*16];
        words[..3].copy_from_slice(&[anchor[0],anchor[1],anchor[2]+0.68].map(f32::to_bits));
        let mut count=0u32;
        let mut total=0usize;
        let mut spans = chunks.replay_spans();
        if spans.len()>32 {
            // The final slot always used world vertices. The optional
            // finer BLAS partition has the same contiguous identity tail.
            let (a,b,m) = spans[31];
            let mut end = a+b;
            for &(start,n,t) in &spans[32..] {
                if start!=end || m.map(f32::to_bits)!=t.map(f32::to_bits) {return;}
                end+=n;
            }
            spans[31].1=end-a;
            spans.truncate(32);
        }
        for (i,(start,n,matrix)) in spans.into_iter().enumerate(){
            if n==0 || start!=total || start+n>t.tri.len() || matrix.iter().any(|v|!v.is_finite()){return;}
            let end=count+(n as u32).div_ceil(128);
            let dst=&mut words[4+i*16..4+(i+1)*16];
            dst[..4].copy_from_slice(&[count,end,start as u32,n as u32]);
            dst[4..].copy_from_slice(&matrix.map(f32::to_bits));
            total+=n;
            count=end;
            words[3]=(i+1) as u32;
        }
        if count==0 || total!=t.tri.len(){return;}
        q.write_buffer(&self.params,0,bytemuck::cast_slice(&words));
        let mut pass=e.begin_compute_pass(&wgpu::ComputePassDescriptor{
            label:Some("posed caster depth coverage"),timestamp_writes:None,
        });
        for (job,n) in std::iter::once((&self.raster,count)).chain(self.levels.iter().map(|j|(j,16))){
            pass.set_pipeline(&job.0);
            pass.set_bind_group(0,&job.1,&[]);
            pass.dispatch_workgroups(n,1,1);
        }
    }
}

fn module(d:&Device)->wgpu::ShaderModule {
        let module=crate::viewer::registry::shader(d, wgpu::ShaderModuleDescriptor{
            label:Some("layered moving shadow"),source:wgpu::ShaderSource::Wgsl(include_str!("shadow_map.wgsl").into()),
        });
        module
}
fn program(d:&Device,module:&wgpu::ShaderModule,entry:&str)->ComputePipeline {
            let pipeline=crate::viewer::registry::compute(d, &wgpu::ComputePipelineDescriptor{
                label:Some(entry),layout:None,module,entry_point:Some(entry),
                compilation_options:Default::default(),cache:None,
            });
        pipeline
}
pub(in crate::viewer) fn boot(d:&Device) {
    let source=module(d);
    for entry in ["stamp","tile2","tile4","tile8","tile16"] { program(d,&source,entry); }
}
