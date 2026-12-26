//! Give the outer PAL energy ribbon its own material only alongside a
//! verified live strand. Match the tip and axis even with a clipped tail.
//! Keep all triangles, original texture coordinates, blend order and extent.
use super::{Runs, Vertex, WfxPoint, d2, dot, sub, layer_fx};

fn owned(q: &[Vertex], points: &[WfxPoint], tag: u8) -> bool {
    if q[0].light[0]!=21. || q[0].light[3]!=-16. { return false; }
    let p = [q[0].pos, q[1].pos, q[2].pos];
    let Some(i) = (0..3).find(|&j| (q[j].uv[0]-q[(j+1)%3].uv[0]).abs()<0.0001)
        else { return false };
    let other = p[(i+2)%3];
    let edge = std::array::from_fn(|j| 0.5*(p[i][j]+p[(i+1)%3][j]));
    let (near,far) = if q[i].uv[0] < q[(i+2)%3].uv[0] {(other,edge)} else {(edge,other)};
    let ray = sub(far,near);
    let len = dot(ray,ray);
    if len<0.01 {return false;}
    points.iter().any(|pt| {
        if pt.tag!=tag || pt.normal.is_none() || d2(far,pt.pos)>1.21 {return false;}
        let Some(tail)=pt.to else{return false};
        let track=sub(pt.pos,tail);
        let along=dot(ray,track);
        along>0. && along*along>0.86*len*dot(track,track)
    })
}

pub(super) fn fit(runs: &mut Runs, original: &mut Runs, points: &[WfxPoint], tag: u8) {
    if !points.iter().any(|p|p.tag==tag && p.to.is_some()) {return;}
    let mut matched=0;
    for (&key,verts) in runs.iter_mut() {
        if key.0 & layer_fx::ORDERED_LAYER==0 || !key.1 || layer_fx::early(key.2) {continue;}
        for start in (0..verts.len()/4*4).step_by(4) {
            if !owned(&verts[start..start+4],points,tag) {continue;}
            original.entry(key).or_insert_with(||verts.clone());
            for v in &mut verts[start..start+4] {v.light[0]=61.;}
            matched+=1;
        }
    }
    if crate::devtune::f32("wfx_dump_lamps",0.)>0. {
        eprintln!("[wfx live ribbons] {matched} triangles use the outer sleeve");
    }
}
