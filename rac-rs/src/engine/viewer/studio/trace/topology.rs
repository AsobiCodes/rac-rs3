//! Validate immutable class topology once per point count. A weak owner
//! prevents address reuse from matching a different class after streaming.
use std::sync::{Arc,Weak};
use rac_formats::mobies::MobyClass;
struct Indices { owner:Weak<MobyClass>, count:usize, local:Vec<[u32;3]> }
#[derive(Default)]
pub(super) struct Cache(std::collections::HashMap<usize,Indices>);
impl Cache {
    pub(super) fn append(&mut self,c:&Arc<MobyClass>,count:usize,base:u32,out:&mut Vec<[u32;3]>) {
        if self.0.len()>128 {self.0.retain(|_,v|v.owner.strong_count()>0);}
        let indices=self.0.entry(Arc::as_ptr(c) as usize).or_insert_with(||Indices{
            owner:Arc::downgrade(c),count:0,local:Vec::new()});
        if indices.count!=count {
            indices.local.clear();
            indices.local.extend(c.mesh.faces.iter().filter_map(|&(_,f)|f.iter().all(|&i|(i as usize)<count).then_some(f)));
            indices.count=count;
        }
        if base==0 {out.extend_from_slice(&indices.local);}
        else {out.extend(indices.local.iter().map(|f|f.map(|v|v+base)));}
    }
}
