//! Live matrices already include the pose. Use constant vector indices for
//! each influence. Hair, procedural motion and unfamiliar inputs use the
//! original loop. Preserve the order of the three additions and all cutoffs.
pub(super) fn adapt(text: &mut String) {
    let Some(a) = text.find(" for(var j=0u;j<3u;j++){") else { return };
    let Some(b) = text[a..].find(" if(hair && cam.params[11].x<.5){") else { return };
    let mut fast = String::from(" if(!hair && cam.params[11].x<.5){\n");
    for (weight,joint) in [("x","y"), ("y","z"), ("z","w")] {
        fast += &format!(r#"
  if(!(weights.{weight}<=.000001)){{
   let w=weights.{weight};
   let b=skeleton[u32(a.b.{joint})];
   fresh=fresh || b.root.w== -8192.;
   let m=mat3x3f(b.x.xyz,b.y.xyz,b.z.xyz);
   let bind=a.p.xyz*m+vec3f(b.x.w,b.y.w,b.z.w);
   p+=w*bind;
   let bn=select(normal,normal*b.pivot.xyz,b.pivot.x>0.);
   n+=w*rotate(bn*m,0.);
  }}
"#);
    }
    fast += " }else{\n";
    fast += &text[a..a+b];
    fast += " }\n";
    text.replace_range(a..a+b, &fast);
}
