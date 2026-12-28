//! Dispatch all disjoint pose orders at once. There is one palette per
//! order and one four-word address per 64 vertices. Recurring classes stay
//! in a vertex arena, keyed by their immutable allocation, never by slot.
use super::{Arc,Buffer,GatedQueue,JOINTS,MobyClass,Order,Use,Weak,words};

#[derive(Default)]
pub(super) struct Bundle {
    pipeline:Option<Option<wgpu::ComputePipeline>>,
    vertices:Option<Buffer>,
    ranges:Vec<(Weak<MobyClass>,usize,usize)>,
    jobs:Option<Buffer>,
    group:Option<(Buffer,wgpu::BindGroup)>,
    rows:Vec<[u32;4]>,
}

fn allocate(d:&wgpu::Device,size:usize,label:&'static str)->Buffer {
    d.create_buffer(&wgpu::BufferDescriptor {
        label:Some(label), size:size as u64, usage:Use::STORAGE|Use::COPY_DST,
        mapped_at_creation:false,
    })
}

fn shader()->Option<String> {
    let mut code=include_str!("../pose_lean.wgsl").to_owned();
    for (before,after) in [
        ("let head=bitcast<vec4u>(job[0]);",r#"let address=bitcast<vec4u>(job[id.x>>6u]);
    let first=address.z;
    let v=address.x+(id.x&63u);
    let head=bitcast<vec4u>(job[first]);"#),
        ("if (id.x>=head.y)", "if (v>=head.y)"),
        ("let at=id.x*10u;", "let at=(address.y+v)*10u;"),
        ("let r=1u+3u*j;", "let r=first+1u+3u*j;"),
        ("let unit=job[0].w;", "let unit=job[first].w;"),
        ("let o=(head.x+id.x)*6u;", "let o=(head.x+v)*6u;"),
    ] {
        if code.matches(before).count()!=1{return None;}
        code=code.replacen(before,after,1);
    }
    Some(code)
}

impl Bundle {
    // All reservations are decided before publishing any rows. Limit growth
    // and rebuild the live working set if the current tail would overflow.
    fn fit(&mut self,d:&wgpu::Device,q:&GatedQueue,orders:&[Order],limit:usize)->bool {
        let limit=limit.min(1_572_864);
        let mut live:Vec<&Arc<MobyClass>>=Vec::with_capacity(orders.len());
        let mut count=0;
        for o in orders.iter().filter(|o|o.due) {
            if live.iter().any(|c|Arc::ptr_eq(c,&o.class)){continue;}
            let n=o.class.skin.len();
            if n!=o.class.mesh.positions.len() || n!=o.class.normals.len(){return false;}
            count+=n;
            live.push(&o.class);
        }
        if count>limit{return false;}
        self.ranges.retain(|(c,_,_)|c.strong_count()>0);
        let mut used=self.ranges.last().map_or(0,|r|r.1+r.2);
        let mut cap=self.vertices.as_ref().map_or(0,|b|b.size() as usize/40);
        let new=live.iter().filter(|c|!self.ranges.iter().any(|r|r.0.as_ptr()==Arc::as_ptr(c)))
            .map(|c|c.skin.len()).sum::<usize>();
        if cap<used+new {
            if cap<count {
                cap=count.max(262144).next_power_of_two().min(limit);
                self.vertices=Some(allocate(d,cap*40,"live pose vertices"));
                self.group=None;
            }
            used=0;
            self.ranges.clear();
        }
        let buffer=self.vertices.as_ref().unwrap();
        for c in live {
            if self.ranges.iter().any(|r|r.0.as_ptr()==Arc::as_ptr(c)){continue;}
            q.write_buffer(buffer,used as u64*40,bytemuck::cast_slice(&words(c)));
            self.ranges.push((Arc::downgrade(c),used,c.skin.len()));
            used+=c.skin.len();
        }
        true
    }

    pub(super) fn ready(&mut self,d:&wgpu::Device) {
        if self.pipeline.is_some() || crate::devtune::f32("pose_bundle",0.)<=0.5 {return;}
        self.pipeline=Some(shader().and_then(|code|crate::viewer::pipe_guard::optional(d,"grouped poses",||{
            let m=crate::viewer::registry::shader(d,wgpu::ShaderModuleDescriptor {
                label:Some("grouped poses"),source:wgpu::ShaderSource::Wgsl(code.into()),
            });
            crate::viewer::registry::compute(d,&wgpu::ComputePipelineDescriptor {
                label:Some("grouped poses"),layout:None,module:&m,entry_point:Some("bend"),
                compilation_options:Default::default(),cache:None,
            })
        })));
    }

    pub(super) fn encode(&mut self,d:&wgpu::Device,q:&GatedQueue,e:&mut wgpu::CommandEncoder,
        pose:&Buffer,orders:&mut [Order])->bool
    {
        if !matches!(self.pipeline,Some(Some(_))) || crate::splitview::two_passes()
            || crate::viewer::gpuskin::check::on() {return false;}
        let _span=crate::viewer::profile::span("pose_bundle");
        // Preserve the ordering of all writes to a given destination.
        let mut spans:Vec<_>=orders.iter().filter(|o|o.due)
            .map(|o|(o.base,o.base+o.class.skin.len())).collect();
        spans.sort_unstable();
        if spans.windows(2).any(|p|p[0].1>p[1].0)
            || spans.iter().any(|&(a,b)|a>=b || b as u64*24>pose.size()) {return false;}
        let groups:usize=spans.iter().map(|&(a,b)|(b-a).div_ceil(64)).sum();
        let limit=d.limits();
        if groups==0 || groups>limit.max_compute_workgroups_per_dimension as usize {return false;}
        let budget=limit.max_buffer_size.min(limit.max_storage_buffer_binding_size as u64) as usize;
        let needed=groups+orders.iter().filter(|o|o.due).map(|o|1+3*o.mats.len().min(JOINTS)).sum::<usize>();
        if needed*16>budget || !self.fit(d,q,orders,budget/40){return false;}
        let Some(vertices)=&self.vertices else{return false;};
        let pipeline=self.pipeline.as_ref().unwrap().as_ref().unwrap();
        let rows=&mut self.rows;
        rows.clear();
        rows.resize(groups,[0;4]);
        let mut next=0;
        for o in orders.iter().filter(|o|o.due) {
            let Some((_,offset,_))=self.ranges.iter().find(|r|r.0.as_ptr()==Arc::as_ptr(&o.class)) else{return false;};
            let n=o.class.skin.len();
            let joints=o.mats.len().min(JOINTS);
            let block=rows.len() as u32;
            rows.push([o.base as u32,n as u32,joints as u32,(o.class.scale/1024.).to_bits()]);
            rows.extend_from_slice(bytemuck::cast_slice(&o.mats[..joints]));
            for i in (0..n).step_by(64) {
                rows[next]=[i as u32,*offset as u32,block,0];
                next+=1;
            }
        }
        if self.jobs.as_ref().is_none_or(|b|b.size()<(needed*16) as u64){
            let cap=(needed*16).next_power_of_two().min(budget);
            self.jobs=Some(allocate(d,cap,"live pose palettes"));
            self.group=None;
        }
        let jobs=self.jobs.as_ref().unwrap();
        q.write_buffer(jobs,0,bytemuck::cast_slice(rows));
        if self.group.as_ref().is_none_or(|(old,_)|old!=pose) {
            let entries=[vertices,jobs,pose].map(wgpu::Buffer::as_entire_binding);
            let bound=std::array::from_fn::<_,3,_>(|i|wgpu::BindGroupEntry{binding:i as u32,resource:entries[i].clone()});
            let b=d.create_bind_group(&wgpu::BindGroupDescriptor {
                label:Some("live pose bank"),layout:&pipeline.get_bind_group_layout(0),entries:&bound,
            });
            self.group=Some((pose.clone(),b));
        }
        let mut pass=e.begin_compute_pass(&wgpu::ComputePassDescriptor{
            label:Some("lean pose"),timestamp_writes:crate::viewer::passtime::cw("lean pose"),
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0,&self.group.as_ref().unwrap().1,&[]);
        pass.dispatch_workgroups(groups as u32,1,1);
        for o in orders{o.due=false;}
        true
    }
}
