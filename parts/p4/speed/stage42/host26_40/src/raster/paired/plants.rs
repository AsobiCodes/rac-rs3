//! Only the built-in indexed vertex path can certify the foot envelope.
//! Pairing already skips shader overrides and E28 captures.
use crate::programs::geology::tuned;

// Keep the exact deformation here. An extra offset, an altered current
// marker or a different shrink axis must leave the rigid-only test intact.
const POSITION: &str = r#" let it=items[survivors[index]];
 let p=vec4f(v.xyz,1.);
 var x=vec3f(dot(it.x,p),dot(it.y,p),dot(it.z,p))-eye();
 var past=vec3f(0.);
 if(afloat(norm.w)){let root=vec3f(it.x.w,it.y.w,it.z.w);let lean=current(root,v.xyz,color.a,cam.now.w);x+=lean;past=current(root,v.xyz,color.a,cam.now.w-.0125)-lean;}
 if(it.h.w<0.){
  // It shrinks into its foot over the last part of the way, so nothing leaves in one step.
  let c=it.c.xyz-eye();
  let left=saturate((1.+(dot(cam.f.xyz,c)-dot(abs(cam.f.xyz),it.h.xyz))*reach()/it.h.w)*5.);
  let foot=vec3f(it.x.w,it.y.w,it.z.w)-eye();
  x=foot+(x-foot)*left;past*=left;
 }
 let cof=mat3x3f(cross(it.y.xyz,it.z.xyz),cross(it.z.xyz,it.x.xyz),cross(it.x.xyz,it.y.xyz));
 let n=normalize(norm.xyz*cof+vec3f(0.,0.,1e-12))*sign(dot(it.x.xyz,cof[0]));
 let z=dot(x,cam.f.xyz);
 let xy=vec2f(dot(x,cam.r.xyz)/cam.r.w,dot(x,cam.u.xyz)/cam.u.w)+cam.now.yz*vec2f(2.,-2.)/wh*z;"#;

pub(super) fn adapt(text: &mut String, level: u8) {
    let mode = tuned("pair_plants", 0.);
    if !(mode > 0.5) || std::env::var_os("RAC_GF_LEDGER").is_some() { return; }
    const RIGID: &str = " if(!(it.h.w>=0.) || !all(abs(it.x)<=vec4f(1e5))";
    const TEST: &str = " return blocked(it,b);";
    if [POSITION, RIGID, TEST,
        "fn afloat(mark:f32)->bool {return abs(mark-101./127.)<.003;}",
        "return Out(vec4f(xy,cam.params[7].w+cam.params[10].w*z,z),chartUV,",
        "fn pairBlocked(id:u32,b:Bounds)->bool{",
    ].iter().any(|s| text.matches(*s).count() != 1) { return; }

    *text = text.replacen(RIGID, " if(!all(abs(it.x)<=vec4f(1e5))", 1)
        .replacen(TEST, " if(!(it.h.w>=0.)){return pairPlantBlocked(it,b);}\n return blocked(it,b);", 1);
    text.push('\n');
    text.push_str(include_str!("plants.wgsl"));
    if mode >= 1.5 { eprintln!("pair plants: trim shader on map {level}"); }
}

// An upper bound before camera, tier, command prefix and visibility tests.
// A template is eligible only if a validated tier survived raster::boxes,
// including its moving-normal exclusion. No GPU readback or per-frame log.
pub(in crate::raster) fn report(rows: &[[f32; 24]], bounds: &[[f32; 8]]) {
    if !(tuned("pair_plants", 0.) >= 1.5) { return; }
    let mut negative = 0;
    let mut candidates = 0;
    for row in rows {
        if !(row[19] < -0.001 && row[19] >= -1e5 && row[23] >= 0.) { continue; }
        negative += 1;
        let start = row[15] as usize;
        let end = start.saturating_add(row[22] as usize);
        if bounds.get(start..end).is_some_and(|tiers| tiers.iter().any(|b| b[3] != 0.)) {
            candidates += 1;
        }
    }
    eprintln!("pair plants: rows={} negative={negative} candidates={candidates}", rows.len());
}
