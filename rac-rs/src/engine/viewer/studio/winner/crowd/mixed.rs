//! Split a rigid mixed fixture only at complete material boundaries.
//! An ordered-only material must never write an opaque depth sample, either
//! from the source image or from the chain actually bound in this frame.
use super::{Live, Scene};

#[derive(Clone)]
pub(super) struct Materials {
    pages: Vec<(u32,bool)>,
    indices: usize,
    /// The listed fixture: every other page must be fully covered. Else any page with solid texels stays in the packet (cut-outs).
    strict: bool,
}

impl Materials {
    pub(super) fn classify(a:&Live<'_>)->Option<Self>{
        if a.alpha!=128 || a.additive || a.stretched || a.tint.is_some() ||
            a.costume_crc!=0 || a.part!=0 || a.pose.is_some_and(|p|p.len()!=1) {
            return None;
        }
        let mut pages:Vec<(u32,bool)>=Vec::new();
        let mut solid=0;
        for &(key,_) in &a.class.mesh.faces {
            if key&rac_formats::mobies::KEY_MASK!=key{return None;}
            let covered=if let Some(&(_,opaque))=pages.iter().find(|r|r.0==key){
                opaque
            }else{
                let tex=a.textures.get(&key)?;
                if tex.rgba.is_empty() || tex.w.checked_mul(tex.h)?!=tex.rgba.len(){return None;}
                let opaque=tex.rgba.iter().all(|px|px[3]==255);
                if !opaque && tex.rgba.iter().any(|px|px[3]>250){return None;}
                pages.push((key,opaque));
                opaque
            };
            if covered{solid+=1;}
        }
        if solid==0 || solid==a.class.mesh.faces.len(){return None;}
        Some(Self{pages,indices:a.class.mesh.faces.len()*3,strict:true})
    }
    /// `veiled` = the half-transparent materials (veil.rs).
    pub(super) fn veiled(a:&Live<'_>,veiled:Vec<u32>)->Self{
        let mut pages:Vec<(u32,bool)>=veiled.into_iter().map(|k|(k,false)).collect();
        for &(m,_) in &a.class.mesh.faces {
            let key=m&rac_formats::mobies::KEY_MASK;
            if !pages.iter().any(|p|p.0==key){pages.push((key,true));}
        }
        Self{pages,indices:a.class.mesh.faces.len()*3,strict:false}
    }
    pub(super) fn ordered(&self,key:u32)->bool{
        self.pages.iter().any(|&(k,opaque)|key==k && !opaque)
    }
    // Ordinary alpha passes still receive every original draw. Coverage is
    // claimed only after the actual slot and all its textures can be matched.
    pub(super) fn matches(&self,s:&Scene,slot:usize)->bool{
        let Some(inst)=s.props_inst.get(slot)else{return false;};
        if s.props_sj.is_none() || inst.a[1].fract()!=0. ||
           (self.strict && inst.k[1]!=u32::MAX && inst.tint[3]!=inst.a[1]){return false;}
        let Some(runs)=s.slot_runs.get(slot)else{return false;};
        let mut count=0usize;
        let mut has_alpha=false;
        for &(di,_,n) in runs {
            if n==0{continue;}
            let Some(d)=s.props.draws.get(di as usize)else{return false;};
            let Some(&(_,opaque))=self.pages.iter().find(|(k,_)|s.tex_slots.get(k)==Some(&d.texture))
                else{return false;};
            let (lo,hi)=s.tie_alpha.bound(d.texture);
            if (self.strict && opaque && lo!=255) || (!opaque && hi>250){return false;}
            count+=n as usize;
            has_alpha|=!opaque;
        }
        count==self.indices && has_alpha
    }
}
