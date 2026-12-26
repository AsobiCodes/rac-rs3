//! Diagnostic only. Intersect the actual draw stream with the slot intervals.
//! Keep triangle order even when two slots share a draw or one slot spans pages.
use super::{Scene,Draw};
pub(super) fn split(scene:&Scene,draws:&[Draw],roles:&[u8])->Option<Vec<(u8,Vec<Draw>)>> {
    if roles.is_empty() || draws.is_empty(){return None;}
    let mut marked=Vec::new();
    for (slot,runs) in scene.slot_runs.iter().enumerate(){
        let role=roles.get(slot).copied().unwrap_or(0);
        if role==0 {continue;}
        for &(_,start,count) in runs {
            if count!=0 {marked.push((start,start.checked_add(count)?,role));}
        }
    }
    marked.sort_unstable();
    if marked.windows(2).any(|w|w[0].1>w[1].0){return None;}
    let mut out=Vec::<(u8,Vec<Draw>)>::new();
    let mut total=[0u64;3];
    for d in draws {
        let end=d.start.checked_add(d.count)?;
        let mut at=d.start;
        let mut ix=marked.partition_point(|v|v.1<=at);
        while at<end {
            let (role,next)=match marked.get(ix) {
                Some(&(a,_,_)) if a>at=>(0,end.min(a)),
                Some(&(_,b,k))=>{ix+=1;(k,end.min(b))},
                None=>(0,end),
            };
            if next<=at || (next-at)%3!=0{return None;}
            if out.last().is_none_or(|x|x.0!=role){out.push((role,Vec::new()));}
            out.last_mut()?.1.push(Draw{start:at,count:next-at,..*d});
            total[role as usize]+=u64::from(next-at)/3;
            at=next;
        }
    }
    if crate::devtune::f32("studio_roles",0.)>=2.{eprintln!("studio roles: other player held triangles {total:?} contiguous groups {}",out.len());}
    Some(out)
}
pub(super) fn label(role:u8)->&'static str {
    match role {1=>"player opaque",2=>"held opaque",_=>"other props opaque"}
}
