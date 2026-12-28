//! Forward bodies take the common fog and reflections, then replace the
//! entire wall grade. Only the linear/no-grade variants have no later glow.
//! Check the final recipe so extensions cannot silently lose their colour.
pub(super) fn adapt(code: &mut String) {
    let source = include_str!("../post.wgsl");
    let Some((_, rest)) = source.split_once(" let slot=g.w&4095u;") else { return };
    let Some((check, _)) = rest.split_once(" let lo=film[0];") else { return };
    let gate = " let g=textureLoad(gb,p,0);let n=unpack4x8snorm(g.y).xyz;";
    if code.matches(check).count() != 1 || code.matches(gate).count() != 1 ||
        !code.contains("var fog=airAt(p,z);") { return; }
    code.insert_str(code.find(gate).unwrap() + gate.len(), r#"
 if(cam.f.w==0. || cam.policy.z>.5){
  let mat=g.w&4095u;
  if(c.w<0. || (tagged(mat,128u) && tagged(mat,4096u))){
   var direct=c.rgb;
   if(!(c.w<0.)){
    if(tagged(mat,8388608u) && tagged(mat,4096u)){
     fog=paintedAir(dir(p),z,fog);
    }
    direct=max(vec3f(0.),c.rgb+r.rgb*c.w/max(.0001,r.w))*fog.w+fog.rgb;
   }
   textureStore(hdrOut,p,vec4f(max(vec3f(0.),direct),1.));
   if(cam.f.w!=0.){textureStore(output,p,vec4f(direct,z));}
   return;
  }
 }
"#);
}
