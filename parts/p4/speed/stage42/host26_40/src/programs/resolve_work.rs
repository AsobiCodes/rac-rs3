//! Drop the temporary linear write only if linearAA immediately replaces it.
//! Keep all temporal samples and preserve the original actor/underlay order.
use super::geology::tuned;

pub(super) fn adapt(text: &mut String) {
    if tuned("resolve_work",0.)<=0.5 || tuned("accept",0.)>0.5
        || ["RAC_WGSL_DIR","RAC_E28_TAP"].iter().any(|k|std::env::var_os(k).is_some())
        || !text.contains("fn linearAA(")
        || !text.contains("textureStore(hdrOut,vec2i(id.xy),max(vec4f(0.),filtered(id)));")
    {return;}
    let Some(a)=text.find("fn resolve(") else {return;};
    let Some(b)=text[a..].find("\n}").map(|n|a+n) else {return;};
    if let Some(new)=optimized(&text[a..b]) {
        text.replace_range(a..b,&new);
    }
}

fn one(code:&mut String,old:&str,new:&str)->Option<()> {
    let mut at=code.match_indices(old);
    let i=at.next()?.0;
    if at.next().is_some(){return None;}
    code.replace_range(i..i+old.len(),new);
    Some(())
}

fn optimized(input:&str)->Option<String> {
    let mut f=input.replace("\r\n","\n");
    if f.matches("rim").count()!=3 || f.matches("textureStore(hdrOut,").count()!=2
        || !f.contains("if(cam.policy.z>.5){textureStore(output,p,vec4f(hdr,z));return;}")
        || !f.contains("if(cam.f.w==0. || cam.policy.z>.5){") {return None;}
    for value in ["direct","hdr-glow"] {
        let store=format!("textureStore(hdrOut,p,vec4f(max(vec3f(0.),{value}),1.));");
        one(&mut f,&store,&format!("if(!(cam.f.w!=0. && cam.policy.z>.5)){{{store}}}"))?;
    }
    // The branch selecting a painted foreground before the receiver grade
    // is later than the early actor/water return. Keep that precedence.
    // In the linear path no bloom is added, so the overwrite is just c.rgb.
    let mut receiver=String::from("let needsRim=c.w>.001&&!tagged(g.w&4095u,4u);\n ");
    if f.contains("if(front.w<0.){hdr=c.rgb+glow;}") {
        receiver.push_str("if(cam.f.w!=0. && cam.policy.z>.5 && front.w<0.){textureStore(output,p,vec4f(c.rgb,z));return;}\n ");
    }
    receiver.push_str("var rim=0.;");
    one(&mut f,"var rim=0.;",&receiver)?;
    one(&mut f,"if(c.w>.001&&!tagged(slot,4u)){","if(needsRim){")?;
    one(&mut f,"let s=p+step;let other=textureLoad(gb,s,0);let dz=dist(s)-z;",
        "let s=p+step;let dz=dist(s)-z;\n  if(needsRim){let other=textureLoad(gb,s,0);")?;
    one(&mut f,"rim+=max(0.,dn-.065)*saturate(1.-abs(dz)*8.);",
        "rim+=max(0.,dn-.065)*saturate(1.-abs(dz)*8.);}")?;
    for n in [4usize,8] {
        let prefix=format!("for(var i=0u;i<{n}u;i++){{\n");
        let needle=format!("let step=array<vec2i,{n}>(");
        let at=f.find(&needle)?;
        let start=f[..at].rfind(&prefix)?;
        if !f[start+prefix.len()..at].trim().is_empty(){return None;}
        let (steps,tail)=f[at+needle.len()..].split_once(")[i];")?;
        let ending=if n==4 {"\n  }"}else{"\n }"};
        let body=tail.split_once(ending)?.0;
        if body.contains("[i]") || body.contains("return;") {return None;}
        let steps:Vec<_>=steps.split("vec2i(").skip(1).map(|p|p.trim_end_matches(',')).collect();
        if steps.len()!=n || !steps.iter().all(|v|v.ends_with(')')){return None;}
        let end=f.len()-tail.len()+body.len();
        let end=end+f[end..].find('}')?+1;
        let mut expanded=String::new();
        for xy in steps {expanded+=&format!("{{let step=vec2i({xy};{body}\n }}\n ");}
        f.replace_range(start..end,&expanded);
    }
    Some(f)
}
