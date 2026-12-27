//! Persistent geometry. Only the four clip planes, eye and density cross the bus.
//! Keep CPU submission for unsupported streams and secondary views.
use super::{Batch5, LayerSet, Range, visible::planes};
use crate::viewer::presenter::GatedQueue;
use wgpu::{Buffer, BufferUsages as Use, Device, util::DeviceExt};
type View = ([[f32;4];4], [f32;3], u8);
const NEVER:f32=1.0e15;
const CAP:usize=262144;
struct Templates {
    items:Vec<[[u32;4];7]>,
    runs:Vec<(usize,u64,u32)>,
}
impl Templates {
    fn build(layer:&Batch5)->Option<Self> {
        let mut t=Self{items:Vec::new(),runs:Vec::new()};
        for r in &layer.runs {
            let p=&layer.parts[r.mesh];
            if p.adaptive.is_some() || p.groups.is_some(){return None;}
            let threshold=r.tier.map_or(NEVER,|a|a.1);
            let mut add=|slot:u32,mat:usize,base:&Range<u32>,mid:Option<&Range<u32>>,far:Option<&Range<u32>>,original:bool| {
                if t.items.len()>=CAP{return None;}
                let (c,e)=layer.boxes[slot as usize];
                let [a,b]=p.bands.unwrap_or([NEVER;2]);
                let m=if mid.is_some(){a}else{NEVER};
                let f=if far.is_some(){b}else{NEVER};
                let g=if mid.is_some() && far.is_none(){r.tier.map_or(NEVER,|v|v.0)}else{NEVER};
                let mid=mid.unwrap_or(base);
                let far=far.unwrap_or(base);
                if let Some(last)=t.runs.last_mut().filter(|x|x.0==mat && x.2<4096){last.2+=1;}
                else {t.runs.push((mat,t.items.len() as u64*20,1));}
                let pack=|v:[f32;3],w:f32|[v[0],v[1],v[2],w].map(f32::to_bits);
                t.items.push([pack(r.center,r.radius),pack(c,r.distance.min(NEVER)),pack(e,threshold),
                    [m,f,g,if original{1.}else{0.}].map(f32::to_bits),
                    [slot,r.low as u32,r.high as u32,base.len() as u32],
                    [base.start,mid.start,mid.len() as u32,far.start],[far.len() as u32,0,0,0]]);
                Some(())
            };
            for (j,(mat,base)) in p.spans.iter().enumerate() {
                for slot in r.start..r.end {
                    add(slot,*mat,base,p.light.get(j).map(|x|&x.1),p.far.get(j).map(|x|&x.1),false)?;
                }
            }
            if let Some((_,_,part,slot))=r.tier {
                for (mat,base) in &layer.parts[part].spans {add(slot,*mat,base,None,None,true)?;}
            }
        }
        (!t.items.is_empty()).then_some(t)
    }
}
pub(super) struct Stream {
    args:Buffer, bind:wgpu::BindGroup, runs:Vec<(usize,u64,u32)>, groups:u32,
}
impl Stream {
    fn new(dev:&Device,pipeline:&wgpu::ComputePipeline,frame:&Buffer,tiles:&Buffer,l:&Batch5)->Option<Self> {
        let t=Templates::build(l)?;
        let n=t.items.len() as u32;
        let size=u64::from(n)*112;
        if size>dev.limits().max_buffer_size.min(dev.limits().max_storage_buffer_binding_size as u64)
            || n.div_ceil(64)>dev.limits().max_compute_workgroups_per_dimension {return None;}
        let items=dev.create_buffer_init(&wgpu::util::BufferInitDescriptor {label:Some("layer placements"),
            contents:bytemuck::cast_slice(&t.items),usage:Use::STORAGE});
        let args=dev.create_buffer(&wgpu::BufferDescriptor {label:Some("layer GPU commands"),
            size:u64::from(n)*20,usage:Use::STORAGE|Use::INDIRECT,mapped_at_creation:false});
        let entries=[frame,&items,&args,tiles].into_iter().enumerate().map(|(i,b)|wgpu::BindGroupEntry{
            binding:i as u32,resource:b.as_entire_binding()}).collect::<Vec<_>>();
        let bind=dev.create_bind_group(&wgpu::BindGroupDescriptor{label:Some("layer culling"),
            layout:&pipeline.get_bind_group_layout(0),entries:&entries});
        eprintln!("studio GPU layer: {n} ordered candidates, {} material runs",t.runs.len());
        Some(Self {args,bind,runs:t.runs,groups:n.div_ceil(64)})
    }
    pub(super) fn issue(&self,p:&mut wgpu::RenderPass<'_>,mats:&[crate::viewer::gpu::p5::residency::Page]) {
        for &(mat,offset,n) in &self.runs {
            p.set_bind_group(1,mats[mat].bind(),&[]);
            p.multi_draw_indexed_indirect(&self.args,offset,n);
        }
    }
}
pub(super) struct Classifier {
    tiles:super::history::Tiles, frame:Buffer, pipeline:wgpu::ComputePipeline, key:std::sync::Mutex<Option<View>>,
}
impl Classifier {
    pub(super) fn new(dev:&Device,layers:&mut [Batch5])->Option<Self>{
        if crate::devtune::f32("scene_compute",0.)<0.5 || !dev.features().contains(wgpu::Features::INDIRECT_FIRST_INSTANCE)
            || dev.limits().max_storage_buffers_per_shader_stage<3 || dev.limits().max_compute_invocations_per_workgroup<64 {return None;}
        let module=crate::viewer::registry::shader(&dev, wgpu::include_wgsl!("driven.wgsl"));
        let pipeline=crate::viewer::registry::compute(&dev, &wgpu::ComputePipelineDescriptor{
            label:Some("ordered layer culling"),layout:None,module:&module,entry_point:Some("classify"),
            compilation_options:Default::default(),cache:None});
        let frame=dev.create_buffer(&wgpu::BufferDescriptor{label:Some("layer clip planes"),size:160,
            usage:Use::UNIFORM|Use::COPY_DST,mapped_at_creation:false});
        let tiles=super::history::Tiles::new(dev);
        for l in layers.iter_mut(){l.driven=Stream::new(dev,&pipeline,&frame,&tiles.data,l);}
        layers.iter().any(|l|l.driven.is_some()).then_some(Self{tiles,frame,pipeline,key:Default::default()})
    }
}
impl LayerSet {
    pub(super) fn classified(&self,key:View)->bool {
        self.classifier.as_ref().is_some_and(|c|*c.key.lock().unwrap_or_else(|e|e.into_inner())==Some(key))
    }
    pub(in crate::viewer) fn classify(&self,dev:&Device,depth:&wgpu::TextureView,queue:&GatedQueue,enc:&mut wgpu::CommandEncoder,m:[[f32;4];4],eye:[f32;3]){
        let Some(c)=&self.classifier else{return};
        let density=crate::viewer::vegfx::want();
        let [a,b,d,e]=planes(m);
        let history=self.classified((m,eye,density)) && c.tiles.record(dev,enc,depth);
        let words=[a,b,d,e,[eye[0],eye[1],eye[2],density as f32],m[0],m[1],m[2],m[3],[if history{1.}else{0.},0.,0.,0.]];
        queue.write_buffer(&c.frame,0,bytemuck::cast_slice(&words));
        let mut pass=enc.begin_compute_pass(&wgpu::ComputePassDescriptor{label:Some("layer classify"),timestamp_writes:crate::viewer::passtime::cw("layer classify")});
        pass.set_pipeline(&c.pipeline);
        for l in &self.layers {
            if let Some(s)=&l.driven {
                pass.set_bind_group(0,&s.bind,&[]);
                pass.dispatch_workgroups(s.groups,1,1);
            }
        }
        *c.key.lock().unwrap_or_else(|e|e.into_inner())=Some((m,eye,density));
    }
}
