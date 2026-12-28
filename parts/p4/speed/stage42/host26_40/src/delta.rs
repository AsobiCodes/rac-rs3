//! Same-frame lighting for a depth-writing 127/128 layer. Keep the real
//! first-layer colour for the hardware blend, test exact raster coverage,
//! and redo every depth-dependent contact. An unchanged pixel can reuse
//! its sun ray, plus typed actor lighting when its entire input is stable.
use super::*;
use programs::geology::tuned;

pub(super) fn requested() -> bool {
    tuned("fade_delta",0.) > 0.5 && tuned("fade_target",0.)>0.5
        && !actor_pass::enabled() && !repeat_light::enabled()
        && !cast_solid::enabled() && !near_shadow::enabled()
        && ["RAC_WGSL_DIR","RAC_E28_TAP","RAC_R10_TAP","RAC_LAMP_QUEUE","RAC_LIGHT_CACHE"]
            .iter().all(|k|std::env::var_os(k).is_none())
        && ["actor_empty","shade_wave","fade_reuse","point_bins","depth_contact",
            "lamp_mask","shade_key","flash_work","sun_samples","lighting_bins"]
            .iter().all(|k|tuned(k,0.)<=0.5)
}

pub(super) fn selected(raster:bool,split:bool)->bool {
    fade_sun::enabled(raster,split) && requested()
}

pub(super) fn marker(code:&mut String) {
    code.push('\n');
    code.push_str(include_str!("delta/marker.wgsl"));
}

pub(super) fn lighting(code:&mut String) {
    let actors=include_str!("delta/actor.wgsl");
    let prepare=if code.contains("fn l01_prepare(") {"l01_prepare(id);"} else {""};
    code.push('\n');
    code.push_str(&actors.replace("PREPARE_RIG",prepare));

    let at=code.find("fn sunForPixel(").expect("sunlight body");
    let end=at+code[at..].find("\n}").expect("end of sunlight")+2;
    let sun=&code[at..end];
    let direct="if(dot(n,l)>-.1){";
    // shortShadow is bounded below by .16. Thus a nonzero stored X is
    // an unambiguous miss, including the quantization to rgba8unorm.
    // For an untouched sample the ray, world and all flags are identical.
    // Contact AO + the short shadow still see the newly rasterized depth.
    let reuse=sun.matches(direct).count()==1
        && sun.contains("if(z<36.&&!inside){direct=shortShadow(pos+n*.008,l);}")
        && sun.contains("textureStore(visibility,p,vec4f(direct,ao,grounded,1.));")
        && code.contains("return 1.-.84*coverage;");
    let specialized=if reuse {
        let branch=r#"if(textureLoad(lateMark,p,0).x==0.){
   let oldLight=textureLoad(earlySun,p,0);
   grounded=oldLight.z;direct=oldLight.x;
   if(direct>0. && z<36. && !inside){direct=shortShadow(pos+n*.008,l);}
  }else if(dot(n,l)>-.1){"#;
        sun.replacen("fn sunForPixel(","fn lateSunPixel(",1).replacen(direct,branch,1)
    }else{
        // Unknown light recipe. Compute fresh sunlight and preserve the
        // exact previous binding layout. Both sampled views are unorm.
        String::from(r#"fn lateSunPixel(id:vec3u){
 let p=vec2i(id.xy);
 if(textureLoad(lateMark,p,0).x>=0. || textureLoad(earlySun,p,0).x>=0.){sunForPixel(id);}
}"#)
    };
    let begin=code.find("@compute @workgroup_size(8,8) fn fadeSun(").expect("actor sun border");
    let end=begin+code[begin..].find("\n}").expect("end of actor sun")+2;
    let entry=code[begin..end].replacen("fn fadeSun(","fn lateSun(",1)
        .replace("sunForPixel(id);","lateSunPixel(id);");
    code.push('\n');
    code.push_str(&specialized);
    code.push('\n');
    code.push_str(&entry);
    code.push('\n');
}

pub(super) struct Light {
    pub mark:TextureView,
    pub sun:ComputeJob,
    pub actor:ComputeJob,
}

pub(super) fn pair(d:&Device,m:&ShaderModule,base:&[(u32,Res<'_>)],spec:&TextureView)->Option<[Light;2]>{
    use BindingResource::TextureView as V;
    let view=|key|base.iter().find_map(|(i,r)| match r {V(v) if *i==key=>Some(*v),_=>None});
    let sun=view(6)?;
    let color=view(7)?;
    let size=sun.texture().size();
    if size!=spec.texture().size() || size!=color.texture().size()
        || sun.texture().format()!=TextureFormat::Rgba8Unorm {return None;}
    let read=TextureUsages::TEXTURE_BINDING;
    let make=|fmt,usage|texture(d,size,fmt,read|usage).create_view(&Default::default());
    let mark=make(TextureFormat::R8Unorm,TextureUsages::RENDER_ATTACHMENT);
    let next=make(TextureFormat::Rgba8Unorm,TextureUsages::STORAGE_BINDING);
    let mut sb:Vec<_>=base.iter().filter(|(i,_)|*i<=4).cloned().collect();
    sb.extend([(5,V(&next)),(39,V(&mark)),(40,V(sun))]);
    let sun_pass=cp(d,m,"lateSun",sb);
    let mut ab=base.to_vec();
    for (i,b) in &mut ab {
        if *i==6 {*b=V(&next);}
        if *i==7 {*b=V(spec);}
    }
    ab.extend([(16,V(color)),(39,V(&mark)),(40,V(sun))]);
    if tuned("fade_delta",0.)>=1.5 {eprintln!("winner: same-frame coverage relight {}x{}",size.width,size.height);}
    Some(["lateActorLight","lateActorMetal"].map(|entry|Light {
        mark:mark.clone(),sun:sun_pass.clone(),actor:cp(d,m,entry,ab.clone())
    }))
}
