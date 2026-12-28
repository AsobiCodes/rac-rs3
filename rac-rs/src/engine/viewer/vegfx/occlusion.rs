//! Same-picture Winner rejection for single-sub packed vegetation.
//! Three ordered dispatches. A failed gate leaves all ordinary draws intact.
use super::{GatedQueue, Plan, VegFx, VegU};
use crate::viewer::registry;
use wgpu::{Buffer, BufferUsages as Use, ComputePipeline, Device};
mod models;
pub(super) use models::Models;

const CAP:u32 = 65536;
const MAX:usize = 512;
const HEADER:usize = 54; // four matrix rows, eye/wind, widen/touch, 48 contact regions
const CHUNKS:usize = HEADER + MAX*3;
const WORDS:usize = CHUNKS + MAX + CAP as usize/64;

pub(super) struct Occlusion {
    tiles:Buffer, work:Buffer, keep:Buffer, out:Buffer, args:Buffer,
    pipes:[ComputePipeline;3],
    words:Vec<[u32;4]>, slots:[Option<u32>;MAX],
    count:u32, jobs:u32, chunks:u32, active:bool,
}

impl Occlusion {
    pub(super) fn new(d:&Device) -> Option<Self> {
        let limits = d.limits();
        if !cfg!(feature="scene-winner") || crate::devtune::f32("plant_depth",0.) < 0.5
            || crate::devtune::f32("plant_motion",0.) >= 0.5
            || ["RAC_WGSL_DIR","RAC_E28_TAP"].iter().any(|k|std::env::var_os(k).is_some())
            || limits.max_storage_buffers_per_shader_stage < 6
            || limits.max_storage_buffer_binding_size < u64::from(CAP)*64 || limits.max_buffer_size < u64::from(CAP)*64
            || !d.features().contains(wgpu::Features::INDIRECT_FIRST_INSTANCE) { return None; }
        let module = registry::shader(d,wgpu::include_wgsl!("occlusion/hidden.wgsl"));
        let pipes = ["reduceDepth","classify","compact"].map(|entry|registry::compute(d,&wgpu::ComputePipelineDescriptor{
            label:Some(entry),layout:None,module:&module,entry_point:Some(entry),
            compilation_options:Default::default(),cache:None,
        }));
        let buffer = |label:&str,size:u64,usage:Use| d.create_buffer(&wgpu::BufferDescriptor{
            label:Some(label),size,usage:Use::STORAGE|usage,mapped_at_creation:false,
        });
        Some(Self {
            tiles:buffer("plant depths",512*512*4,Use::empty()),
            work:buffer("plant jobs",WORDS as u64*16,Use::COPY_DST),
            keep:buffer("plant survivors",u64::from(CAP)*4,Use::empty()),
            out:buffer("plant output",u64::from(CAP)*64,Use::VERTEX),
            args:buffer("plant draws",MAX as u64*20,Use::INDIRECT),
            words:vec![[0;4];WORDS],slots:[None;MAX],pipes,
            count:0,jobs:0,chunks:0,active:false,
        })
    }

    pub(super) fn reset(&mut self) {
        self.active=false;
        self.count=0;
        self.jobs=0;
        self.chunks=0;
    }

    pub(super) fn prepare(&mut self,q:&GatedQueue,p:&Plan,draws:&[(u32,u32,u32)],
                          eye:[f32;3],vp:&[[f32;4];4],u:&VegU) {
        self.reset();
        let (Some(kit),Some(models))=(&p.kit,&p.occ) else {return};
        let count=kit.packed.len();
        if count==0 || count>CAP as usize || draws.len()>MAX ||
            !p.inst.usage().contains(Use::STORAGE) || p.inst.size() < count as u64*64 ||
            u.burn.head[0]!=0. || u.burn.jh[0]!=0. || !self.header(eye,vp,u) {return;}
        self.slots.fill(None);
        let mut next=0u32;
        for (j,&(model,first,n)) in draws.iter().enumerate() {
            if n==0 || first!=next || n>count as u32-next {return;}
            next+=n;
            let Some(Some(shape))=models.0.get(model as usize) else {continue};
            let job=self.jobs;
            self.slots[j]=Some(job);
            let base=HEADER+3*job as usize;
            self.words[base]=[first,n,shape.index[0],shape.index[1]];
            self.words[base+1..base+3].copy_from_slice(&shape.coeff);
            for k in (0..n).step_by(64) {
                self.words[CHUNKS+self.chunks as usize]=[job,first+k,n-k,0];
                self.chunks+=1;
            }
            self.jobs+=1;
        }
        if next!=count as u32 || self.jobs==0 {return;}
        q.write_buffer(&self.work,0,bytemuck::cast_slice(&self.words[..CHUNKS+self.chunks as usize]));
        self.count=next;
    }

    fn header(&mut self,eye:[f32;3],vp:&[[f32;4];4],u:&VegU) -> bool {
        if !eye.iter().chain(vp.iter().flatten()).chain(&u.t).chain(&u.a)
            .chain(u.act.iter().flatten()).all(|x|x.abs()<8192.)
            || !(u.k[1].abs()<=32. && u.f[0]>=0. && u.f[0]<=1024.
                && u.a[0]>=0. && u.a[0]<=8. && u.a[1]>=0. && u.a[1]<=40.
                && u.a[2]>=0. && u.a[3]>=0.) {return false;}
        for r in 0..4 {
            self.words[r]=std::array::from_fn(|k|vp[k][r].to_bits());
        }
        let wind=1.25*(u.t[1]*u.t[1]+u.t[2]*u.t[2]).sqrt()*u.t[3].abs();
        self.words[4]=[eye[0],eye[1],eye[2],wind].map(f32::to_bits);
        self.words[5]=[u.f[0],u.k[1].abs(),u.a[0]+u.a[1],0.].map(f32::to_bits);
        // Enclose each trail segment and moby in an XY rectangle. The
        // height test is intentionally omitted so every potential bend survives.
        let (nt,no)=(u.a[0] as usize,u.a[1] as usize);
        for j in 0..nt+no {
            let (a,b,r)=if j<nt {
                (u.act[j],u.act[(j+1).min(nt-1)],u.a[2])
            } else {
                let p=u.act[8+j-nt];
                (p,p,p[3].abs()+u.a[3])
            };
            let margin=r+0.125;
            self.words[6+j]=[a[0].min(b[0])-margin,a[1].min(b[1])-margin,
                a[0].max(b[0])+margin,a[1].max(b[1])+margin].map(f32::to_bits);
        }
        true
    }

    pub(super) fn draw(&self,pass:&mut wgpu::RenderPass,j:usize,first:u32) -> bool {
        if !self.active {return false;}
        let Some(Some(job))=self.slots.get(j) else {return false};
        pass.set_vertex_buffer(1,self.out.slice(u64::from(first)*64..));
        pass.draw_indexed_indirect(&self.args,u64::from(*job)*20);
        true
    }
}

impl VegFx {
    pub(in crate::viewer) fn plant_occlude(&mut self,d:&Device,enc:&mut wgpu::CommandEncoder,
                                          depth:&wgpu::TextureView,transfer:&Buffer,size:[u32;2]) {
        let (Some(o),Some(p))=(&mut self.occlusion,&self.plan) else {return};
        if o.count==0 || self.motion.is_some() || self.capture.is_some() {return;}
        let tex=depth.texture();
        let (w,h)=(tex.width(),tex.height());
        if w>4096 || h>4096 || size.contains(&0) || w>size[0]*4 || h>size[1]*4 ||
            tex.sample_count()!=1 || !tex.usage().contains(wgpu::TextureUsages::TEXTURE_BINDING)
            || transfer.size()<128 || !transfer.usage().contains(Use::UNIFORM) {return;}
        let inputs=[
            wgpu::BindingResource::TextureView(depth),
            transfer.as_entire_binding(),o.tiles.as_entire_binding(),o.work.as_entire_binding(),
            wgpu::BindingResource::Buffer(wgpu::BufferBinding{buffer:&p.inst,offset:0,
                size:std::num::NonZeroU64::new(u64::from(o.count)*64)}),
            o.keep.as_entire_binding(),o.out.as_entire_binding(),o.args.as_entire_binding(),
        ];
        let groups:[(&[usize],u32,u32);3]=[
            (&[0,2],w.div_ceil(64),h.div_ceil(64)),
            (&[0,1,2,3,4,5],o.chunks,1),
            (&[3,4,5,6,7],o.jobs,1),
        ];
        let mut pass=enc.begin_compute_pass(&wgpu::ComputePassDescriptor{
            label:Some("plant occlusion"),timestamp_writes:None,
        });
        for (pipe,(ids,x,y)) in o.pipes.iter().zip(groups) {
            let entries:Vec<_>=ids.iter().map(|&i|wgpu::BindGroupEntry{
                binding:i as u32,resource:inputs[i].clone(),
            }).collect();
            let bind=d.create_bind_group(&wgpu::BindGroupDescriptor{
                label:Some("plant occlusion"),layout:&pipe.get_bind_group_layout(0),entries:&entries,
            });
            pass.set_pipeline(pipe);
            pass.set_bind_group(0,&bind,&[]);
            pass.dispatch_workgroups(x,y,1);
        }
        o.active=true;
    }
}
