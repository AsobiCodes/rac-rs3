//! Optional second glass draw. Keep the original depth tests, texture,
//! order and pixel alpha. Only resolve records emitted for this exact
//! draw in the current view. IDs after the ordinary panes are reserved
//! for flat draws, so coincident glass cannot sample a posed colour.
use super::{Cache,Pipes,Targets};
use crate::viewer::{Draw,MetalDraw,Scene};
use wgpu::{BindGroup,RenderPass};

pub(super) const EXTRA:usize=24;
#[derive(Default)]
pub(super) struct Sheets{
    issued:Vec<Draw>, reported:bool, inspected:bool,
}
// Grouped overlays retain an index span per placed object. Admit only
// an uninterrupted union of registered panes. A mixed base material is
// insufficient evidence that the whole overlay is a pane.
fn pane_classes(s:&Scene,slots:&[(usize,usize)])->Vec<u32>{
    let mut keys=Vec::new();
    for (&class,runs) in s.props_class.iter().zip(&s.slot_runs){
        if runs.is_empty() || class==0 || keys.contains(&class){continue;}
        if runs.iter().all(|&(i,_,_)|
            s.props.draws.get(i as usize).is_some_and(|d|slots.iter().any(|r|r.0==d.texture))){
            keys.push(class);
        }
    }
    keys
}
impl Sheets {
    pub(super) fn clear(&mut self){self.issued.clear();}
    pub(super) fn reserve()->usize{
        if crate::devtune::f32("winner_metal_sheet",0.)>0.5 {EXTRA}else{0}
    }
    pub(super) fn write(&mut self,pass:&mut RenderPass<'_>,m:&MetalDraw,first:usize,
        targets:&Targets,pipes:&Pipes,s:&Scene,slots:&[(usize,usize)]){
        if targets.groups.len()<=first{return;}
        let (Some(batch),Some(tex))=(&m.props,&m.tex) else{return;};
        let ranges=crate::viewer::gpu::glass::ranges(None,&m.glass_ranges,false);
        let keys=pane_classes(s,slots);
        if !self.inspected && batch.draws.iter().any(|d|d.texture==1){
            eprintln!("winner: flat glass classes {keys:x?} known {ranges:?} spans {:x?}",m.glass_ranges);
            self.inspected=true;
        }
        let mode=crate::devtune::f32("winner_metal_sheet",0.).round() as u8;
        for draw in &batch.draws{
            if draw.texture!=1 || draw.count==0 || draw.cull>2 || self.issued.len()>=EXTRA {continue;}
            let selected=super::segments::select(draw,&m.glass_ranges,&keys,&ranges,mode);
            for draw in selected.iter().take(EXTRA-self.issued.len()){
                if self.issued.is_empty(){
                    pass.set_pipeline(&pipes.source[1]);
                    pass.set_vertex_buffer(0,batch.vbuf.slice(..));
                    pass.set_index_buffer(batch.ibuf.slice(..),wgpu::IndexFormat::Uint32);
                    pass.set_bind_group(1,&tex[1],&[]);
                }
                let key=first+self.issued.len();
                pass.set_bind_group(3,&targets.groups[key].write,&[]);
                let word=crate::viewer::metalfx::chrome_instance(draw);
                pass.draw_indexed(draw.start..draw.start+draw.count,0,word..word+1);
                self.issued.push(*draw);
            }
        }
        if !self.reported && !self.issued.is_empty(){
            let spans:Vec<_>=self.issued.iter().map(|d|(d.start,d.count)).collect();
            eprintln!("winner: flat glass source records for {} draws {spans:?}",self.issued.len());
            self.reported=true;
        }
    }
}

impl Cache {
    pub(in crate::viewer) fn subdraws(&self,d:&Draw)->Vec<Draw>{
        super::segments::partition(d,&self.sheets.issued)
    }
    pub(in crate::viewer) fn flat_sheet(&self,pass:&mut RenderPass<'_>,d:&Draw,tex:&BindGroup,bind:&BindGroup)->bool{
        if d.texture!=1 || self.sheets.issued.is_empty(){return false;}
        let Some(i)=self.sheets.issued.iter().position(|a|
            (a.start,a.count,a.cull,a.inst)==(d.start,d.count,d.cull,d.inst)) else{return false;};
        let (Some(pipes),Some(t))=(&self.pipes,&self.targets)else{return false;};
        let Some(group)=t.groups.get(self.keys.len()+i)else{return false;};
        pass.set_pipeline(&pipes.resolve[1][d.cull as usize]);
        pass.set_bind_group(1,tex,&[]);
        pass.set_bind_group(2,bind,&[]);
        pass.set_bind_group(3,&group.read,&[]);
        let word=crate::viewer::metalfx::chrome_instance(d);
        pass.draw_indexed(d.start..d.start+d.count,0,word..word+1);
        true
    }
}
