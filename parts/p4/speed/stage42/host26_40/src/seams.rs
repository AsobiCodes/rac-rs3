//! Ground pictures run into each other where they meet (seams.wgsl; the table comes from the engine, winner/page_seams.rs, as `seams`).
use super::Data;
use wgpu::*;

/// RAC_TUNE ground_blend: 0 = the programs and their inputs stay as they were. The engine asks here too.
pub fn on() -> bool { crate::programs::geology::tuned("ground_blend", 0.) > 0.5 }

/// The table on the card; without one a line of noughts = nothing is mixed.
pub fn buffer(d: &Device, q: &Queue, data: &Data) -> Buffer {
    let none = [0u8; 16];
    let bytes = data.get("seams").map_or(&none[..], Vec::as_slice);
    let b = d.create_buffer(&BufferDescriptor { label: Some("ground borders"), size: bytes.len() as u64, usage: BufferUsages::STORAGE | BufferUsages::COPY_DST, mapped_at_creation: false });
    q.write_buffer(&b, 0, bytes);
    b
}
const EDITS: [(&str, &str); 3] = [
    // The point as the page that shows most there ...
    ("let p=vec2i(id.xy);let g=textureLoad(gb,p,0);if(tagged(g.w&4095u,128u)!=actors){return;}let z=dist(p);let d=dir(p);",
     "let p=vec2i(id.xy);let g0=textureLoad(gb,p,0);if(tagged(g0.w&4095u,128u)!=actors){return;}let z=dist(p);let d=dir(p);var g1=g0;if(!actors){g1=seamMeet(g0,z,d);}let g=g1;"),
    // ... and what the others add to its colour, relief and roughness.
    ("{tex=surface(slot,st,g);}",
     "{if(seamCount>0u){st=seamInside(st,g);}tex=surface(slot,st,g);}\n if(seamCount>0u){let r=seamMix(g0,z,d,v,normal(g0,d),SeamSkin(tex.rgb,n,cavity,pageRough));tex=vec4f(r.rgb,tex.w);n=r.n;cavity=r.cavity;pageRough=r.rough;}"),
    // The directions of the picture are known where it is a neighbour's: there is no point of its own beside it.
    (" let a=pageStep(p,vec2i(hop,0),reach,pos,slot,uv,n);let b=pageStep(p,vec2i(0,hop),reach,pos,slot,uv,n);\n",
     " var a=PageStep(vec3f(0.),vec2f(0.),false);var b=a;\n if(seamTurned){let t=seamFrame(seamGu,seamGv,n);a=PageStep(t[0],vec2f(1.,0.),true);b=PageStep(t[1],vec2f(0.,1.),true);}\n else{a=pageStep(p,vec2i(hop,0),reach,pos,slot,uv,n);b=pageStep(p,vec2i(0,hop),reach,pos,slot,uv,n);}\n"),
];
/// Every lighting program, after `page_relief::surface`, whose text it reads.
pub(crate) fn surface(s: &mut String) {
    if !on() || s.contains("fn e28row(") || !s.contains("fn shade(") { return }
    for (old, new) in EDITS {
        assert_eq!(s.matches(old).count(), 1, "ground borders {old}");
        *s = s.replacen(old, new, 1);
    }
    s.push_str(include_str!("../seams.wgsl"));
}
