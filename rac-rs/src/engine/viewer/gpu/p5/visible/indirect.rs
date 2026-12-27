//! One indirect stream per immutable layer and visible list. Only adjacent
//! commands sharing a material are combined. No draw sorting or reordering.
use super::{Command, LayerSet};
use crate::viewer::presenter::GatedQueue;
use wgpu::{BufferUsages as Use, Device};
pub(super) struct Encoded {
    commands: wgpu::Buffer,
    runs: Vec<(usize,u64,u32)>,
}
impl Encoded {
    fn new(device:&Device,queue:&GatedQueue,list:&[Command])->Option<Self> {
        if list.len()<4 || list.len() as u64*20>device.limits().max_buffer_size {return None;}
        let mut args=Vec::<[u32;5]>::with_capacity(list.len());
        let mut runs=Vec::<(usize,u64,u32)>::new();
        for cmd in list {
            if let Some(last)=runs.last_mut().filter(|x|x.0==cmd.material && x.2<4096) {
                last.2+=1;
            } else {runs.push((cmd.material,args.len() as u64*20,1));}
            args.push([cmd.indices.len() as u32,cmd.instances.len() as u32,cmd.indices.start,0,cmd.instances.start]);
        }
        if runs.len()*2>list.len() {return None;}
        // This buffer can survive several frames. Do not hand it to the frame pool.
        let commands=device.create_buffer(&wgpu::BufferDescriptor {
            label:Some("visible layer commands"),size:args.len() as u64*20,
            usage:Use::INDIRECT|Use::COPY_DST,mapped_at_creation:false,
        });
        queue.write_buffer(&commands,0,bytemuck::cast_slice(&args));
        Some(Self {commands,runs})
    }
    pub(super) fn draw(&self,pass:&mut wgpu::RenderPass<'_>,mats:&[crate::viewer::gpu::p5::residency::Page]) {
        for &(material,offset,count) in &self.runs {
            pass.set_bind_group(1,mats[material].bind(),&[]);
            pass.multi_draw_indexed_indirect(&self.commands,offset,count);
        }
    }
}
impl LayerSet {
    pub(in crate::viewer) fn prepare_indirect(&self,dev:&Device,queue:&GatedQueue,m:[[f32;4];4],eye:[f32;3]) {
        if self.classifier.is_some() || crate::devtune::f32("scene_indirect",0.)<0.5 || !dev.features().contains(wgpu::Features::INDIRECT_FIRST_INSTANCE) {return;}
        let mut cache=self.lists(m,eye);
        if cache.encoded.is_empty() {
            cache.encoded=cache.lists.iter().map(|list|Encoded::new(dev,queue,list)).collect();
        }
    }
}
