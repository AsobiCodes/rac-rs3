//! The ordered A and B shaders both discard a fully opaque texel when
//! moby_alpha is 128. A tint replaces the alpha code on some vertices,
//! so apply this fact to whole triangles, never across an interpolated seam.
use super::{Draw, Scene};
use std::sync::OnceLock;

#[derive(Default)]
pub(in crate::viewer::gpu) struct TintProof(OnceLock<Proof>);
struct Proof {
    start:u32,
    end:u32,
    vertices:usize,
    // Smallest contiguous span containing every possibly mixed triangle.
    // Indices are local to the class group and stay valid across a rebase.
    spans:Vec<(u32,u32)>,
}

// The cache is derived entirely from its owner's immutable group indices.
// Populating it cannot change class equality.
impl PartialEq for TintProof {
    fn eq(&self, _: &Self) -> bool {true}
}

fn span(ids:&[u32],vertices:usize,start:u32,end:u32) -> (u32,u32) {
    let full=(0,ids.len() as u32);
    if ids.len()%3!=0 {return full;}
    let selected=|j| j>=start && (end==0 || j<end);
    let mut lo=ids.len();
    let mut hi=0;
    for (n,t) in ids.chunks_exact(3).enumerate() {
        if t.iter().any(|&v| v as usize>=vertices) {return full;}
        if selected(t[0])!=selected(t[1]) || selected(t[0])!=selected(t[2]) {
            lo=lo.min(3*n);
            hi=3*n+3;
        }
    }
    if hi==0 {(0,0)} else {(lo as u32,(hi-lo) as u32)}
}

pub(super) fn possible(scene:&Scene,s:usize,g:usize,d:&Draw,at:u32,n:u32)->Option<(u32,u32)> {
    let inst=scene.props_inst.get(s)?;
    let (a,b)=(inst.a[1],inst.tint[3]);
    let (start,end)=(inst.k[1],inst.k[0]>>16);
    if start==u32::MAX || a==b || !(0.0..8.0).contains(&a) || a.fract()!=0.0 || b!= -2.0 {
        return None;
    }
    let class=scene.class_faces.get(scene.props_class.get(s)?)?;
    let (key,ids)=class.groups.get(g)?;
    let vertices=scene.props_ranges.get(s)?.len();
    if scene.slot_runs.get(s)?.len()!=class.groups.len() || ids.len()!=n as usize
        || scene.tex_slots.get(&(*key & crate::mobies::SLOT_MASK))!=Some(&d.texture)
        || at<d.start || at.checked_add(n)?>d.start.checked_add(d.count)? || (at-d.start)%3!=0
    {return None;}
    let proof=class.tint_proof.0.get_or_init(||Proof{
        start,end,vertices,
        spans:class.groups.iter().map(|(_,ids)|span(ids,vertices,start,end)).collect(),
    });
    if (proof.start,proof.end,proof.vertices)!=(start,end,vertices) {return None;}
    let (offset,count)=*proof.spans.get(g)?;
    if offset.checked_add(count)?>n {return None;}
    Some((at.checked_add(offset)?,count))
}
