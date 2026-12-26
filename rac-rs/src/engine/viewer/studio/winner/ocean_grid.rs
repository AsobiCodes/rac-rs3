//! Take a complete opaque surface once, before effects. The producer emits
//! matching base and detail grids in the same order. No tag or altitude alone
//! is sufficient, in particular on a scene with another liquid below a cave.
use super::{Stream,WorldQuad};

pub(super) fn claim(stream:&mut Stream,quads:&[WorldQuad],keys:[usize;2],
    visible:&impl Fn(&WorldQuad)->bool)->bool {
    if keys[0]==keys[1] || !stream.vertices.is_empty(){return false;}
    let mut ids=[Vec::new(),Vec::new()];
    let mut height=None;
    for (i,q) in quads.iter().enumerate() {
        let tex=crate::prims::plain_tex(q.tex);
        let Some(k)=keys.iter().position(|&id|tex==id) else {continue};
        if !visible(q) || q.additive || crate::prims::gain_kind(q.tex)!=0 {return false;}
        if k==0 && q.colour.iter().any(|c|c[3]<0.999 || !c[3].is_finite()){return false;}
        let z=*height.get_or_insert(q.pos[0][2]);
        if q.pos.iter().any(|p|!p.iter().all(|v|v.is_finite()) || (p[2]-z).abs()>0.002){return false;}
        ids[k].push(i);
    }
    let Some(z)=height else {return false};
    if ids[0].is_empty() || ids[0].len()!=ids[1].len()
        || ids[0].iter().zip(&ids[1]).any(|(&a,&b)|quads[a].pos!=quads[b].pos) {
        return false;
    }
    stream.owned.resize(quads.len(),false);
    for id in ids.into_iter().flatten(){stream.owned[id]=true;}
    // One instance, using the existing streaming vertex format.
    stream.vertices.resize(6,[0.;12]);
    stream.vertices[0][2]=z;
    true
}
