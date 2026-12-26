use super::SceneInputs;

impl SceneInputs {
    /// Issue four independent samples at a time, keeping first crossing and refinement order.
    pub fn enable_grouped_relief(&mut self) {
        self.geometry.insert("grouped_relief".into(), Vec::new());
    }
}

pub(super) fn shader(source: &str) -> String {
    // All four lighting variants use the same two searches. Keep inactive shader text intact.
    let mut out = source.replace("\r\n", "\n");
    for (old, new) in [
        (r#"for(var i=1;i<=i32(steps);i++){
     let t=f32(i)/steps;if(t+reliefTile(tile,st+t*ray,mip).z>=1.){b=t;break;}a=t;
    }"#, r#"for(var i=1;i<=i32(steps);i+=4){
    let u=vec4f(f32(i)/steps,f32(i+1)/steps,f32(i+2)/steps,f32(i+3)/steps);
    let h=vec4f(reliefTile(tile,st+u.x*ray,mip).z,
      reliefTile(tile,st+u.y*ray,mip).z,
      reliefTile(tile,st+u.z*ray,mip).z,
      reliefTile(tile,st+u.w*ray,mip).z);
    let hit=(u+h>=vec4f(1.)) & (u<=vec4f(1.));
    if(any(hit)){
     let lane=firstTrailingBit(dot(select(vec4u(0),vec4u(1,2,4,8),hit),vec4u(1)));
     b=u[lane];a=f32(i+i32(lane)-1)/steps;break;
    }
    a=min(u.w,1.);
   }"#),
        (r#"for(var i=1;i<=i32(steps);i++){let t=f32(i)/steps;if(t+textureSampleLevel(atlas,linear,tileUV(u0+ray*t,repeat),panel,mip).z>=1.){b=t;break;}a=t;}"#, r#"for(var i=1;i<=i32(steps);i+=4){
    let u=vec4f(f32(i)/steps,f32(i+1)/steps,f32(i+2)/steps,f32(i+3)/steps);
    let h=vec4f(textureSampleLevel(atlas,linear,tileUV(u0+ray*u.x,repeat),panel,mip).z,
      textureSampleLevel(atlas,linear,tileUV(u0+ray*u.y,repeat),panel,mip).z,
      textureSampleLevel(atlas,linear,tileUV(u0+ray*u.z,repeat),panel,mip).z,
      textureSampleLevel(atlas,linear,tileUV(u0+ray*u.w,repeat),panel,mip).z);
    let hit=(u+h>=vec4f(1.)) & (u<=vec4f(1.));
    if(any(hit)){
     let lane=firstTrailingBit(dot(select(vec4u(0),vec4u(1,2,4,8),hit),vec4u(1)));
     b=u[lane];a=f32(i+i32(lane)-1)/steps;break;
    }
    a=min(u.w,1.);
   }"#),
    ] {
        assert_eq!(out.matches(old).count(), 1);
        out = out.replacen(old, new, 1);
    }
    out
}

// Compile only the selected A/B variant. Keep capture-only tap.wgsl unchanged.
pub(super) fn review_source(mut code: std::borrow::Cow<'static, str>) -> std::borrow::Cow<'static, str> {
    use std::borrow::Cow;
    // Keep diagnostic all-lamp controls intact. The same source contract
    // covers the five High lighting variants, including capture-only tap.
    if code.contains("fn gloss(") && std::env::var("RAC_R10_LAMP_Z").as_deref()!=Ok("1") {
        code=Cow::Owned(code.replace("if(rays<3 && rating>.025 && room[1028].w<.001){",
                                     "if(rays<5 && rating>.025){"));
    }
    let text=code.as_ref();
    let enabled = |name: &str| std::env::var(name).as_deref() == Ok("1");
    if text.contains("fn reef_f(") && enabled("RAC_R10_PICTURE") {
        return Cow::Owned(text.replace("normalize(-p)", "normalize(lensView[1].xyz-p)")
            .replace("dot(-v.pos,v.normal)", "dot(lensView[1].xyz-v.pos,v.normal)"));
    }
    if !text.contains("fn gloss(") || text.contains("fn e28row(") {
        return code;
    }
    if enabled("RAC_R10_PICTURE") {
        code = Cow::Owned(receivers(&code));
    }
    if enabled("RAC_R10_FLASH_Z") {
        code = Cow::Owned(code.replace("RayDesc(5u,1u,.004,len-radius", "RayDesc(5u,3u,.004,len-radius")
            .replace("if(cutoff<=0.){continue;}", r#"if(cutoff<=0.){continue;}
   let shadowDelta=w-.012*n;
   let travel=length(shadowDelta);
   if(travel>.012){
    var shadowRay:ray_query;
    rayQueryInitialize(&shadowRay,world,RayDesc(5u,3u,.003,travel-.006,pos+.012*n,shadowDelta/travel));
    rayQueryProceed(&shadowRay);
    if(rayQueryGetCommittedIntersection(&shadowRay).kind!=0u){continue;}
   }"#));
    }
    if enabled("RAC_R10_LAMP_Z") {
        code = Cow::Owned(code.replace("if(rays<3 && rating>.025 && room[1028].w<.001){", "if(power>=.001){")
            .replace("let wRay=c+b.xyz*mix(t,ts,clamp(lobe*.1,0.,.79));",
                     "let wRay=c+b.xyz*mix(t,ts,clamp(lobe*.1,0.,.79))-.008*n;")
            .replace("5u,1u,.025,max(.03,length(wRay)-max(.11,b.w)),pos+n*.024",
                     "5u,3u,.001,max(.002,length(wRay)-.001),pos+n*.008")
            .replace("attenuation=mix(1.,.055,smoothstep(.025,.065,rating));","attenuation=0.;"));
    }
    code
}

fn receivers(text: &str) -> String {
    let mut s = text.replace("fn normal(g:vec4u,d:vec3f)", "fn normal(g:vec4u,d:vec3f,viewZ:f32)")
        .replace("RayDesc(5u,mask,.003,reach", "RayDesc(1u,mask,.003,reach")
        .replace("normal(g,d)", "normal(g,d,z)")
        .replace("((cam.params[0].x-eye().z)/d.z)", "viewZ")
        .replace("var c=vec3f(.22,.255,.184);", "var c=vec3f(.22,.255,.184); var reflectedEmit=vec3f(0.);")
        .replace("c=textureSampleLevel(atlas,linear,t,i32(tile.w),lod).rgb;c=c*c;",
                 "let sampleHit=textureSampleLevel(atlas,linear,t,i32(tile.w),lod); c=sampleHit.rgb*sampleHit.rgb; reflectedEmit=c*max(0.,room[tag+2u].x)*sampleHit.a*1.2;")
        .replace("rad=mix(c*(hit.rgb+.19),rad,", "rad=mix(c*(hit.rgb+.19)+reflectedEmit,rad,")
        .replace("normalize(v+l)", "r10Half(v+l)")
        .replace("normalize(l+v)", "r10Half(l+v)")
        .replace("normalize(v+specL)", "r10Half(v+specL)")
        .replace("normalize(v+key.xyz)", "r10Half(v+key.xyz)")
        .replace("let hit=vec2i(wh*.5+vec2f(dot(delta,cam.r.xyz),-dot(delta,cam.u.xyz))*(1280./cam.r.w)/max(.1,dot(delta,cam.f.xyz)));",
                 "let hit=r10Project(delta);")
        .replace("&&tagged(textureLoad(gb,hit,0).w&4095u,128u)",
                 "&&abs(dist(hit)-dot(delta,cam.f.xyz))<.09 && tagged(textureLoad(gb,hit,0).w&4095u,128u)")
        .replace("let projected=vec2i(wh*.5+vec2f(dot(clip,cam.r.xyz),-dot(clip,cam.u.xyz))*(1280./cam.r.w)/max(.1,dot(clip,cam.f.xyz)));",
                 "let projected=r10Project(clip);");
    s.push_str(r#"
fn r10Half(x:vec3f)->vec3f { return x*inverseSqrt(max(1.e-14,dot(x,x))); }
fn r10Project(delta:vec3f)->vec2i {
 let z=dot(delta,cam.f.xyz);
 if(z<cam.params[7].w/(1.-cam.params[10].w)){return vec2i(-1);}
 let q=vec2f(dot(delta,cam.r.xyz),-dot(delta,cam.u.xyz));
 return vec2i(floor(wh*.5+cam.now.yz+q*(1280./cam.r.w)/z));
}
"#);
    let flash = if s.contains("fn flashes(worldReceiver:") { "!actors," } else { "" };
    let tail = if s.contains("substrate:vec3f,reflector:") { "color,0.,0.," } else { "" };
    let extra = format!("var r10Flash=vec3f(0.); if(cam.actor_light.w>0.){{r10Flash=flashes({flash}p,z,pos,n,v,pigment,m,{tail}false);}} ");
    s.replace("textureStore(radiance,p,vec4f(vec3f(.067,", &(extra.clone()+"textureStore(radiance,p,vec4f(r10Flash+vec3f(.067,"))
        .replace("textureStore(radiance,p,vec4f(vec3f(.045,", &(extra+"textureStore(radiance,p,vec4f(r10Flash+vec3f(.045,"))
}
