//! Same-frame soft shadows. Only the moving-light attenuation is shared.
//! The sharp static shadow and material response remain native per pixel.
pub(super) fn spacing()->Option<u32>{
    match std::env::var("RAC_LIGHT_FILTER").as_deref(){
        Ok("field2")=>Some(2), Ok("field4"|"field4soft")=>Some(4), _=>None,
    }
}

fn replace_once(text:&mut String,before:&str,after:&str){
    assert_eq!(text.matches(before).count(),1,"moving shadow source {before}");
    *text=text.replacen(before,after,1);
}

pub(super) fn adapt(text:&mut String,step:u32) {
    // This dispatch always uses 160 x 90 groups. A 16 x 16 tile can
    // have either 64 or 16 moving-shadow receivers.
    let soft=std::env::var("RAC_LIGHT_FILTER").as_deref()==Ok("field4soft");
    let helper=include_str!("../transmission.wgsl")
        .replace("SMOOTH_FIELD",if soft{"true"}else{"false"})
        .replace("STEP_WIDTH",&step.to_string())
        .replace("TILE_SIDE",&(16/step).to_string())
        .replace("TAP_REACH",if step==2{".0025"}else{".006"});
    let begin=text.find("fn lamps(").expect("local light function");
    let end=begin+text[begin..].find("\n}").expect("local light loop");
    let mut body=text[begin..end].to_owned();
    replace_once(&mut body,"   var rq:ray_query;","   if(!writing){\n   var rq:ray_query;");
    replace_once(&mut body,"   if(seed>=0. && !legacy){","   }\n   if(writing && seed>=0. && !legacy){");
    replace_once(&mut body,
        "  result.specular+=light*(fresnel*(lobe/(1.+.085*lobe))+lacquer/(1.+3.*lacquer));",
        r#"  let glossCoeff=fresnel*(lobe/(1.+.085*lobe))+lacquer/(1.+3.*lacquer);
  result.specular+=light*glossCoeff;
  if(writing){
   let available=power*e.rgb;
   openLight.diffuse+=available*factor;
   openLight.specular+=available*glossCoeff;
  }"#);
    text.replace_range(begin..end,&body);
    let begin=text.find("fn grLamp(").expect("live visibility");
    let end=begin+text[begin..].find("\n}").expect("visibility loop");
    let mut body=text[begin..end].to_owned();
    replace_once(&mut body," for(var j=0u;j<24u;j++){",r#" let tile=sampleLocation/STEP;
 let phase=(tile.x&1u)|((tile.y&1u)<<1u);
 for(var ki=0u;ki<6u;ki++){
  let j=ki*4u+phase;"#);
    replace_once(&mut body," return sum/24.;"," return sum/6.;");
    if soft{
        replace_once(&mut body,"ki<6u","ki<12u");
        replace_once(&mut body,"ki*4u+phase","ki*2u+(phase&1u)");
        replace_once(&mut body,"return sum/6.;","return sum/12.;");
    }
    text.replace_range(begin..end,&body);
    replace_once(text," let v=-normalize(d);var n=normal(g,d);let uv=unpack2x16unorm(g.x);",r#" sampleLocation=id.xy;
 if(writing && pos.z>grAnchor().z+1.39){
  collectLight(p,g,d,z,pos,Incident(vec3f(0.),vec3f(0.)));
  return;
 }
 let v=-normalize(d);var n=normal(g,d);let uv=unpack2x16unorm(g.x);"#);
    replace_once(text,"let lightfield=lamps(pos,n,v,base,m.x,m.z,m.y,select(grPhase(p),-1.,actors));",r#"var lightfield=lamps(pos,n,v,base,m.x,m.z,m.y,select(grPhase(p),-1.,actors));
 if(writing){collectLight(p,g,d,z,pos,lightfield);return;}
 if(!actors){lightfield=applyLight(id.xy,slot,z,normal(g,d),lightfield);}"#);
    replace_once(text,"grNear=mix(grContact(p,pos,grPlane,grDist),light.y,smoothstep(8.,14.,z));",r#"if(localContact<0. || grDist<.35){localContact=grContact(p,pos,grPlane,grDist);}
  grNear=mix(localContact,light.y,smoothstep(8.,14.,z));"#);
    text.push('\n');
    text.push_str(&helper);
    eprintln!("winner: same-frame moving shadow field {step}x{step}, smooth {soft}");
}
