//! Submit the original distant meshes directly to the fast G-buffer.
//! Reuse the game's resident vertex/index buffers and page bank.
use super::*;
pub struct Distant {
    pipeline:DrawJob,
    lists:Vec<(Buffer,Buffer,Vec<(std::ops::Range<u32>,u32)>)>,
    /// The bodies the eye stands in, drawn in the same pass.
    pub inside:inside::Inside,
}
impl Distant {
    pub(super) fn new(d:&Device,module:&ShaderModule,frame:&Buffer,instances:&Buffer,pages:&Buffer,
        views:&[TextureView],sampler:&Sampler)->Self {
        use BindingResource::{Sampler as S,TextureView as V};
        let pipeline=rp(d,module,"distant","distant_surface",false,vec![
            (0,frame.as_entire_binding()),(10,pages.as_entire_binding()),
            (11,V(&views[0])),(12,V(&views[1])),(13,V(&views[2])),(14,S(sampler))]);
        Self{pipeline,lists:Vec::new(),inside:inside::Inside::new(d,frame,instances,pages,views,sampler)}
    }
    pub fn clear(&mut self){self.lists.clear();}
    pub fn submit(&mut self,vertices:&Buffer,indices:&Buffer,list:Vec<(std::ops::Range<u32>,u32)>){
        if !list.is_empty(){self.lists.push((vertices.clone(),indices.clone(),list));}
    }
    pub(super) fn draw(&self,pass:&mut RenderPass<'_>){
        self.inside.draw(pass);
        if self.lists.is_empty(){return;}
        pass.set_pipeline(&self.pipeline.0);
        pass.set_bind_group(0,&self.pipeline.1,&[]);
        for (vertices,indices,items) in &self.lists{
            pass.set_vertex_buffer(0,vertices.slice(..));
            pass.set_index_buffer(indices.slice(..),IndexFormat::Uint32);
            for (ix,slot) in items {pass.draw_indexed(ix.clone(),0,*slot..*slot+1);}
        }
    }
}
