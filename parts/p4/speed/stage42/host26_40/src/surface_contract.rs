//! Specialise both area and point lighting from the same material contract.
fn once(s:&mut String,old:&str,new:&str){
    assert_eq!(s.matches(old).count(),1,"surface contract {old}");
    *s=s.replacen(old,new,1);
}
fn module(name:&str,source:&str)->String{
    if let Some(dir)=std::env::var_os("RAC_WGSL_DIR"){
        if let Ok(text)=std::fs::read_to_string(std::path::Path::new(&dir).join(name)){
            eprintln!("GR shader {name}");
            return text;
        }
    }
    source.to_owned()
}
/// A glowing surface of the world (lamp glass, light pipes): its own light and all that falls on it are bounded together, over its picture.
/// The lights made from such a piece also fall on the piece itself; the sum was one flat burnt area. The bound is one factor for the
/// material (the mean of its picture), so the picture's contrast and colour stay. `RAC_LAMP_SUM` = 0: the old look.
fn lamp_sum(s:&mut String){
    let mean=std::env::var("RAC_LAMP_SUM").ok().and_then(|v|v.parse::<f32>().ok()).filter(|v|v.is_finite() && *v>=0.).unwrap_or(LAMP_SUM);
    if mean<=0. {return;}
    let at=" let nv=saturate(dot(n,v));let weight=m.w*(";
    once(s,at,&(LAMP_SUM_CODE.replace(".62/mean",&format!("{mean:?}/mean"))+at));
}
/// Largest mean brightness (linear) of a glowing surface.
const LAMP_SUM:f32=0.62;
const LAMP_SUM_CODE:&str=r#" if(!actors){
  // A glowing surface: own light and everything that falls on it are bounded together, over its picture, so the picture stays readable.
  let own=emitter*balance.w;let ownPeak=max(own.r,max(own.g,own.b));
  if(ownPeak>.02){
   let ink=max(.02,max(print.r,max(print.g,print.b)));
   let wide=samplePage(slot,uv,lod+3.).rgb;let mean=select(max(.05,max(wide.r,max(wide.g,wide.b))),ink,panel>=0);
   let top=max(1.1,.62/mean);let knee=.5*top;
   let drive=max(color.r,max(color.g,color.b))/ink;
   let held=min(drive,knee)+knee*(1.-exp(-max(0.,drive-knee)/knee));
   color*=mix(1.,held/max(.0001,drive),smoothstep(.02,.25,ownPeak));
  }
 }
"#;
/// Largest strength of a surface's own light (linear, times its picture).
const OWN_LIGHT:f32=1.;
pub(super) fn apply(s:&mut String){
    for (name,src) in [
        ("live_aperture.wgsl",include_str!("../live_aperture.wgsl")),
        ("cast_contact.wgsl",include_str!("../cast_contact.wgsl")),
        ("receiver_grain.wgsl",include_str!("../receiver_grain.wgsl")),
    ] {s.push('\n');s.push_str(&module(name,src));}
    // A surface's own light has a soft upper bound for the whole material, never per texel: the contrast of its picture stays.
    // Up to half the bound nothing changes, so weak lamps keep their strength;
    // and the bloom, which takes what lies above its threshold, is bounded with it. RAC_OWN_LIGHT = the bound, 0 = none (the old look).
    let bound=std::env::var("RAC_OWN_LIGHT").ok().and_then(|v|v.parse::<f32>().ok()).filter(|v|v.is_finite() && *v>=0.).unwrap_or(OWN_LIGHT);
    if bound>0. {
        let h=bound*0.5;
        for (old,value) in [("var energy=intensity;","intensity"),("var energy=c.x;","c.x")] {
            once(s,old,&format!("var energy=min({value},{h:?})+{h:?}*(1.-exp(-max(0.,{value}-{h:?})/{h:?}));"));
        }
    }
    lamp_sum(s);
    // A rejected light needs its position and extent only. Avoid loading
    // radiance and cone coefficients on that branch. Keep light order intact.
    once(s,"let e=room[k+1];let b=room[k+2];let face=room[k+3];","let b=room[k+2];");
    once(s,"if(gate<=0.||r2<.0001){continue;}",
        "if(gate<=0.||r2<.0001){continue;} let e=room[k+1]; if(e.w*gate*gate<.000999*(r2+2.*b.w*b.w+.32*vv+.35)){continue;} let face=room[k+3];");
    // A class derived from an atlas is not a second source of emission.
    // Preserve dedicated display recipes and unregistered replacement charts.
    once(s,"if(kind!=7u){color+=emitter*balance.w;}",r#"let grRegistered=!actors && !legacy && row>0u && !tagged(slot,16u);
 if(kind!=7u || grRegistered){color+=emitter*balance.w;}"#);
    once(s,"if(kind==7u && !gear){","if(kind==7u && !gear && !grRegistered){");
    once(s,"  let f=a.finish;",r#"  let liveMask=pages[slot].info.w;
  if(!charted && (style==0u || style==46u) && liveMask<= -4096. && liveMask>= -6143.){
   a=grSurface(a,tex.rgb,tint,uv,lod,pos,u32(-4096.-liveMask));
  }
  // A part the game draws unlit in a word of its own (lamps, signs, light doors: a tail) shows picture times word, whatever the room, the
  // sun and the exposure do; it goes over the finished light once (below), so no later step can dim it or add to it (tail_shine = strength).
  // Past full, half of the excess keeps its hue instead of burning out. A plain grey word stays an ordinary lit part.
  var tailLight=vec3f(0.);
  if(style==46u && pages[slot].gain.w>0.){
   let top=max(tint.r,max(tint.g,tint.b));let low=min(tint.r,min(tint.g,tint.b));
   let own=max(smoothstep(1.2,1.7,top),smoothstep(.02,.31,top-low));
   var word=castCodes(tex.rgb)*tint;
   word=mix(saturate(word),word/max(1.,max(word.r,max(word.g,word.b))),.5);
   tailLight=word*word*(.79+.21*word)*own*pages[slot].gain.w;
   a.glow*=1.-own;
  }
  let f=a.finish;"#);
    once(s,"result=dv_illumination(pos,n,v,a.ink,f.x,contact,result,true)*cam.actor_light.rgb*room[1030].w;",
        "result=dv_illumination(pos,n,v,a.ink,f.x,contact,result,true); if(!charted && (style==0u || style==46u) && liveMask<= -4096.){result+=grLens(a.ink,pos);} result*=cam.actor_light.rgb*room[1030].w;
  // Strong paint (warning rings, red lines) keeps its own hue under a coloured light: the light's brightest part counts for all three
  // parts of such a paint, as bright as a grey sheet lies there. White light: nothing changes. Strength = the fraction of gain.w (paint_hue).
  let paintHue=select(0.,fract(-pages[slot].gain.w)/.875,style==0u && !charted && pages[slot].gain.w<= -1.);
  if(paintHue>.01){
   let code=castCodes(a.ink);let top=max(code.r,max(code.g,code.b));let low=min(code.r,min(code.g,code.b));
   let vivid=paintHue*smoothstep(.5,.75,(top-low)/max(top,.01))*smoothstep(.3,.55,top);
   if(vivid>.01){
    let sheet=subject_lighting(n,v,vec3f(.5),vec4f(1.,0.,0.,0.),light.xy*vec2f(1.,a.ao),bounce,Incident(incident.diffuse,vec3f(0.)),0.,legacy,actorWeight,hero)*reflectedScale;
    let there=2.*max(vec3f(0.),dv_illumination(pos,n,v,vec3f(.5),1.,contact,sheet,true))*cam.actor_light.rgb*room[1030].w;
    result+=vivid*a.ink*(1.-.75*f.y)*(max(there.r,max(there.g,there.b))-there);
   }
  }
  result=max(result,tailLight);");
    // grLens is the coating on an actor. A similarly coloured wall
    // inside its radius has no lens and still receives the normal lights.
    once(s,"finish:f32,metal:f32)->Incident","finish:f32,metal:f32,seed:f32)->Incident");
    once(s,"lamps(pos,n,v,a.ink,f.x,f.z,f.y)","lamps(pos,n,v,a.ink,f.x,f.z,f.y,-1.)");
    once(s,"lamps(pos,n,v,base,m.x,m.z,m.y)","lamps(pos,n,v,base,m.x,m.z,m.y,select(grPhase(p),-1.,actors))");
    // Use the High light allocation once for both TLAS masks. The previous
    // actor query bypassed the score and ran even on non-shadowing lights.
    once(s,"if(rays<3 && rating>.025 && room[1028].w<.001){",
         "if(rays<5 && rating>.025 && distance(pos,eye())<88.){");
    once(s,"attenuation=mix(1.,.055,smoothstep(.025,.065,rating));}",
        r#"attenuation=mix(1.,.055,smoothstep(.025,.065,rating));}
   if(seed>=0. && !legacy){
    let contact=grLamp(pos+n*.008,wRay,b,seed);
    attenuation*=mix(1.,contact,smoothstep(.025,.065,rating)*(1.-smoothstep(68.,88.,distance(pos,eye()))));
   }"#);
    once(s,"let ao=light.y*terrainAO*mix(.55,1.,bounce.w);",r#"let grDist=distance(pos,grAnchor());
 let grPlane=normal(g,d);
 let grFoot=select(0.,1.-smoothstep(.41,1.47,grDist),!actors && grPlane.z>.5);
 var grNear=light.y;
 if(!actors && !legacy && grDist<3.6 && z<14.){
  grNear=mix(grContact(p,pos,grPlane,grDist),light.y,smoothstep(8.,14.,z));
 }
 let ao=grNear*terrainAO*mix(.55,1.,bounce.w);"#);
    once(s,".326)*(.75+.25*ao);",".326)*mix(.75+.25*ao,ao,grFoot);");
    once(s,"indirect+sunlit+.59*highlights","indirect+sunlit+.59*highlights*mix(1.,ao,grFoot)");
    once(s,"if(!actors && light.z>0. && kind!=7u)","if(!actors && light.z>0. && kind!=7u && grDist>=3.6)");
    once(s,"if(!actors&&row>0u&&z<100.){","if(!actors&&row>0u){");
    once(s,"if(tile.z>0.&&opt.x>0.){","if(tile.z>0.&&opt.x>0.&&distance(pos,eye())<120.){");
    let begin=s.find("  let coords=select(vec2f(pos.x+pos.y,pos.z)").expect("grain projection");
    let end=begin+s[begin..].find("\n }").expect("grain end");
    s.replace_range(begin..end,r#"  let micro=grGrain(p,pos,d,z,normal(g,d),n,st,uv,tag);
  cavity*=micro.w;n=micro.xyz;"#);
}
