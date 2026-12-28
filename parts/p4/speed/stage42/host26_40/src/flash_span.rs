//! Actor lighting ignores supplemental fixture tubes. The integer portion
//! of actor_light.w still carries the count and the strip bit. Its optional
//! fractional part is (end of ordinary lights + 1) / 128, exact in f32.
//! A record without the tag retains the full mask.
use super::geology::tuned;

pub(super) fn adapt(text: &mut String) {
    if tuned("flash_span", 0.) <= 0.5 || text.contains("fn e28row(") {return;}
    let Some(a) = text.find("fn flashes(worldReceiver:") else {return;};
    let Some(b) = text[a..].find("\n}").map(|n| n+a) else {return;};
    let mut body = text[a..b].to_owned();
    if !body.contains("var highlight=gloss*nl;")
        || !body.contains("let diffuse=pigment*(1.-m.y)*saturate((dot(n,l)+wrap)/(1.+wrap));")
        || !body.contains("if(fxBlocked(pos,n,w,seg.w)){continue;}")
        || !body.contains("let nl=saturate(dot(n,l));let wrap=clamp(")
        || !body.contains("let point=delta+at*seg.xyz;") {return;}
    if body.contains("var strips=") {
        if !body.contains("if(!worldReceiver){continue;}")
            || !body.contains("if(dye.w<0.){")
            || !body.contains("let r=delta+tSpec*seg.xyz;")
            || !body.contains("saturate((dot(n,r)+seg.w)*inverseSqrt(") {return;}
        body = body.replace("let masks=select(bins.xy,bins.zw,(idx&1u)!=0u);",r#"var masks=select(bins.xy,bins.zw,(idx&1u)!=0u);
 if(!worldReceiver && cam.actor_light.w>64.){
  let edgeTag=u32(fract(cam.actor_light.w)*128.);
  if(edgeTag!=0u){
   let edgeCount=edgeTag-1u;
   if(edgeCount<32u){masks=vec2u(masks.x&((1u<<edgeCount)-1u),0u);}
   else if(edgeCount<64u){masks.y&=(1u<<(edgeCount-32u))-1u;}
  }
 }"#);
    }
    // When the wrapped diffuse and nl are both zero, the only possible
    // contribution is the actor / strip specular lobe. Its numerator uses
    // a point on the emitter with a parameter clamped to [-1,1]. Check the
    // full segment with slack before skipping. Keep all grazing cases.
    let Some(at) = body.find("let nl=saturate(dot(n,l));let wrap=clamp(") else {return;};
    let Some(len) = body[at..].find(");\n") else {return;};
    let insert = at + len + 2;
    let wide = if body.contains("var strips=") { "actor || dye.w<0." } else { "actor" };
    body.insert_str(insert, &format!(r#"
   if(dot(n,l)+wrap< -0.0001){{
    if(!({wide})){{continue;}}
    let padN=.0001*(1.+length(delta)+length(seg.xyz)+seg.w);
    if(dot(n,delta)+abs(dot(n,seg.xyz))+seg.w < -padN){{continue;}}
   }}"#));
    text.replace_range(a..b,&body);
}
