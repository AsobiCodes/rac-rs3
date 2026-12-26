//! RAC_GF_LEDGER=1: the packet's masked instances around the eye, once, with the pages, their alpha and what the live scene draws there.
use super::Packet;
use crate::viewer::{Scene,gpu::p5::LayerSet};

/// Per page: lowest and highest alpha and the share of texels the .36 cut removes, of a small mip.
pub(super) fn alpha(data:&scene_winner::Data)->Vec<[f32;3]>{
    let Some(pages)=data.get("pages") else{return Vec::new()};
    pages.chunks_exact(32).map(|row|{
        let [bank,layer,..]:[f32;8]=bytemuck::pod_read_unaligned(row);
        let none=[-1.;3];
        let (key,side,mip)=match bank as i32 {0=>("bank0",128usize,2usize),1=>("bank1",512,4),2=>("bank2",1280,5),_=>return none};
        if bank<0. || layer<0. || layer.fract()!=0. {return none;}
        let Some(bytes)=data.get(key) else{return none};
        let size=|k:usize|4*(side>>k)*(side>>k);
        let start=layer as usize*(0..8).map(size).sum::<usize>()+(0..mip).map(size).sum::<usize>();
        let Some(px)=bytes.get(start..start+size(mip)) else{return none};
        let a=||px.chunks_exact(4).map(|p|p[3]);
        [f32::from(a().min().unwrap_or(0)),f32::from(a().max().unwrap_or(0)),a().filter(|&a|a<92).count() as f32/a().count().max(1) as f32]
    }).collect()
}
impl Packet {
    pub(in crate::viewer) fn near(&mut self,layers:&LayerSet,s:&Scene,eye:[f32;3]){
        if !super::logging() || std::mem::replace(&mut self.near_done,true) {return;}
        let names:std::collections::HashMap<_,_>=self.keys.iter().map(|(k,v)|(*v,*k)).collect();
        let slots:std::collections::HashMap<_,_>=s.tex_slots.iter().map(|(k,v)|(*v,*k)).collect();
        for (id,row) in self.rows.iter().enumerate() {
            let span=&self.batches[self.batch[id]];
            let d=(0..3).map(|j|(row[12+j]-eye[j]).powi(2)).sum::<f32>().sqrt();
            if !span.masked || d>16. {continue;}
            let pages:Vec<_>=span.pages.iter().map(|p|format!("{p}={:x?}{:?}",names.get(p),self.alpha.get(*p))).collect();
            let piece=self.pal.iter().find(|p|*p.1==id).map(|p|*p.0);
            let layer=self.layers.iter().find_map(|(n,m)|m.iter().find(|p|*p.1==id).map(|p|(n.clone(),*p.0)));
            eprintln!("GF_NEAR id={id} d={d:.1} at={:.1?} half={:.1?} solid={} hidden={} stand={:?} piece={piece:?} layer={layer:?} pages={pages:?}",
                &row[12..15],&row[16..19],span.solid,self.hidden.contains(&(id as u32)),self.replaced.get(&id));
            let piece=piece.or(layer.map(|l|l.1.2));
            for &(tie,_) in layers.tie_pieces().iter().filter(|p|Some(p.1)==piece) {
                let Some(r)=s.tie_ranges.get(tie).map(|l|&l[0]) else{continue};
                for d in &s.tie_draws[r.start as usize..r.end as usize] {
                    eprintln!("  tie {tie} key={:x?} route={:?}",slots.get(&d.texture),self.tie(d));
                }
            }
        }
    }
}
