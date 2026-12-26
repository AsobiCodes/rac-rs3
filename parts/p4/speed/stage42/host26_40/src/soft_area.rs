//! Optional private area filter. The regular dispatch still uses the
//! original 24 visibility tests per eligible light and f32 storage.
pub(super) fn adapt(text:&mut String){
    let start=text.find("struct LitBundle{").expect("light bundle");
    let end=text.find("@compute @workgroup_size(16,16) fn vgCollect(").expect("light dispatch");
    text.replace_range(start..end,include_str!("../soft_area.wgsl"));
    for (before,after) in [
        (r#"fn shade(id:vec3u,actors:bool,metalOn:bool){"#,r#"fn shade(id:vec3u,actors:bool,metalOn:bool){
 loc=vec2i(id.xy);
 if(writing){fullLit.ink[id.x+id.y*2560u]=vec4u(0);}
"#),
        (r#"grNear=fullLit.ink[address].w;"#,r#"grNear=abs(bitcast<f32>(fullLit.ink[address].w));"#),
        (r#"  if(rays<5 && rating>.025"#,r#"  var removed=0.;
  if(rays<5 && rating>.025"#),
        (r#"    let contact=grLamp(pos+n*.008,wRay,b,seed);"#,r#"    let initial=attenuation;let contact=grLamp(pos+n*.008,wRay,b,seed);"#),
        (r#"    attenuation*=mix(1.,contact,smoothstep(.025,.065,rating)*(1.-smoothstep(68.,88.,distance(pos,eye()))));"#,r#"    attenuation*=mix(1.,contact,smoothstep(.025,.065,rating)*(1.-smoothstep(68.,88.,distance(pos,eye()))));
    removed=initial-attenuation;"#),
        (r#"  result.specular+=light*(fresnel*(lobe/(1.+.085*lobe))+lacquer/(1.+3.*lacquer));"#,r#"  let glossFactor=fresnel*(lobe/(1.+.085*lobe))+lacquer/(1.+3.*lacquer);
  result.specular+=light*glossFactor;
  let missing=power*e.rgb*removed;
  loss.diffuse+=missing*factor;loss.specular+=missing*glossFactor;"#),
        (r#" return sum/24.;"#,r#" return sum/f32(cap);"#),
        (r#" for(var j=0u;j<24u;j++){"#,r#" let useFilter=writing && smoothReceiver();
 partialLight=partialLight || useFilter;
 let cap=select(24u,4u,useFilter);
 let phaseCode=(u32(loc.x)%6u+u32(loc.y)*3u)%6u;
 for(var i=0u;i<cap;i++){
  let j=select(i,i*6u+phaseCode,useFilter);"#),
    ]{
        let start=if before.starts_with(" for("){text.find("fn grLamp(").expect("lamp query")}else{0};
        assert_eq!(text[start..].matches(before).count(),1,"soft light contract {before}");
        let at=start+text[start..].find(before).unwrap();
        text.replace_range(at..at+before.len(),after);
    }
    eprintln!("winner: private four-sample area filter active");
}
