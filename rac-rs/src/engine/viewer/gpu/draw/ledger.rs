//! Logical submissions crossing the opaque/ordered ownership boundary.
//! Count slot runs before coalescing, once per source span, not per depth pass.
use super::*;
use super::pass_tail::Mobies;
use crate::viewer::{gpu::coverage::Ledger,studio::winner::Stage};

pub(super) fn submit(mut l:Ledger,scene:&Scene,stage:&Stage,m:&Mobies<'_>,clip:&[Draw],opaque:&[Draw],late:&[Draw]){
    let p=&stage.coverage;
    let restore=crate::viewer::gpu::coverage::enabled();
    let mut record=|piece:usize,d:&Draw,why:&'static str|{
        if why.is_empty(){l.claim("packet",1);}
        else if restore{l.residual(why,1);}
        else {l.missing(why,piece,d.start as usize,d.texture as u32,[0,0,2560,1440]);}
    };
    for (d,piece,why) in &p.world {record(*piece,d,why);}
    for d in &scene.ties.draws {let (piece,why)=p.tie(d);record(piece,d,why);}
    for &k in scene.shrub_opaque.iter().chain(&scene.shrub_faded){
        record(k,&scene.shrubs.draws[k],p.shrubs.get(k).copied().unwrap_or("shrub-source"));
    }
    l.residual("terrain",scene.tfrags.draws.len());
    if restore {l.residual("billboards",scene.shrub_bb_quads.len());}
    else {for (i,q) in scene.shrub_bb_quads.iter().enumerate(){l.missing("billboard",i,0,q.class_id as u32,[0,0,2560,1440]);}}
    if m.clipped.is_some(){
        for g in 1..=3 {for d in scene.clip_group(g){
            super::submission::expect("clip-tail",g,d.texture,d.start,d.count);
        }}
    }
    if let Some((batch,_))=m.metal {
        for g in 0..=3 {
            let group=crate::viewer::gpu::tail_order::TailOrder::group_slice(&scene.tail.metal_ends,g,&batch.draws);
            for d in group {
                super::submission::expect(if g==0 {"metal-main"}else{"metal-tail"},g,d.texture,d.start,d.count);
            }
        }
    }
    if let Some(b)=m.marker {l.claim("marker",b.draws.len());}
    if let Some(b)=m.debris {l.claim("debris",b.draws.len());}

    if m.clipped.is_some(){
        for d in clip {
            if scene.tie_alpha.bound(d.texture).1<=60 {
                l.claim("clipped-zero-coverage",1);
            } else {l.residual("clipped",1);}
        }
    }
    if m.props.is_some() {
        for (s,runs) in scene.slot_runs.iter().enumerate() {
            if !scene.prop_live(s){continue;}
            let n=runs.iter().filter(|x|x.2!=0).count();
            if n==0 {continue;}
            if scene.tail.in_add(s) {l.claim("additive",n);}
            else if scene.tail.is_late(s) {
                for &(di,start,count) in runs {
                    if let Some(d)=scene.props.draws.get(di as usize){
                        super::submission::expect("actor-tail",s,d.texture,start,count);
                    }else{l.missing("tail-index",s,di as usize,u32::MAX,[0,0,2560,1440]);}
                }
            }
            else if stage.faded(s) {l.claim("skin-fade",n);}
            else if stage.blended(s) {
                for &(di,_,count) in runs {
                    if count==0 {continue;}
                    let page=scene.props.draws.get(di as usize).map_or(u32::MAX,|d|d.texture as u32);
                    l.missing("ordered-before-live-depth",s,di as usize,page,[0,0,2560,1440]);
                }
            }
            else if stage.covered(s) {l.claim("skin",n);}
            else {
                // Check the ranges handed to the two real host rounds. A stale
                // admission bit or a hole in a coalesced run cannot earn credit.
                for &(di,start,count) in runs {
                    if count==0 {continue;}
                    let Some(src)=scene.props.draws.get(di as usize) else {
                        l.missing("actor-index",s,di as usize,u32::MAX,[0,0,2560,1440]);continue;
                    };
                    let emitted=opaque.iter().chain(late).any(|d| d.texture==src.texture &&
                        d.start<=start && d.start+d.count>=start+count);
                    if emitted {l.residual("actor",1);}
                    else if scene.blend_only(s) || scene.tie_alpha.bound(src.texture).1<=60 {l.claim("no-opaque-samples",1);}
                    else {
                        let why=if scene.tie_alpha.bound(src.texture).1<=60 {"alpha"}
                            else if !restore {"opaque-filter"} else {"missing-host-span"};
                        l.missing(why,s,di as usize,src.texture as u32,[0,0,2560,1440]);
                    }
                }
            }
        }
    }
    super::submission::with(|dst|{
        dst.submitted+=l.submitted;
        dst.dropped+=l.dropped;
        for (k,v) in l.classes {*dst.classes.entry(k).or_default()+=v;}
        for (k,v) in l.reasons {*dst.reasons.entry(k).or_default()+=v;}
    });
}
