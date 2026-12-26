//! Use the same linear baked fill and zone lighting as Studio's at_shade.
//! Both camera and probes come from this record. Keep the legacy ship response.
#[path="surface_contract.rs"]
mod surface_contract;
#[path="strip_response.rs"]
mod strip_response;
pub(super) fn adapt(source: &str) -> String {
    // Reversed depth clears to zero. A valid hit may be beyond the
    // old distance limit, including at the reconstruction fallback of 400.
    let mut out = source
        .replace("if(z<300.){", "if(textureLoad(depth,p,0)>0.){")
        .replace("if(z>=300.){", "if(textureLoad(depth,p,0)<=0.){");
    // Smooth paint filters the dye only. Preserve the material's own
    // normal and cavity samples, even on a coated receiver with zero
    // displacement depth. The non-world variants have no finish field.
    out = out.replace("if(!actors&&row>0u&&z<100.&&worldRole!=1u){",
                      "if(!actors&&row>0u&&z<100.){");
    // Studio traces blade volumes on the geometric plane. A relief-normal
    // discontinuity must not move the ray or its footprint across the lawn.
    for (key, value) in [
        ("if(!actors&&!bed&&z<18.&&n.z>.48){",
         "let planeNormal=normal(g,d); if(!actors&&!bed&&z<18.&&planeNormal.z>.48){"),
        ("let rx=dx-d*dot(dx,n)/min(-.05,dot(n,d));let ry=dy-d*dot(dy,n)/min(-.05,dot(n,d));",
         "let denom=min(-.05,dot(planeNormal,d));let rx=dx-d*dot(dx,planeNormal)/denom;let ry=dy-d*dot(dy,planeNormal)/denom;"),
        ("hv_surface(pos,rx,ry,select(n,normal(g,d),dry),v,",
         "hv_surface(pos,rx,ry,planeNormal,v,"),
    ] {
        assert_eq!(out.matches(key).count(), 1, "terrain contract {key}");
        out = out.replacen(key,value,1);
    }
    for (key, value) in [
        ("let extra=paint*paint*(.79+.21*paint)*(.128*day);",
         "let extra=paint*paint*(.79+.21*paint)*(.29*clamp(1.1-.435*day,.6,1.08));"),
        ("result*=cam.actor_light.rgb*room[1030].w;",
         "result=dv_illumination(pos,n,v,a.ink,f.x,contact,result,true)*cam.actor_light.rgb*room[1030].w;"),
        ("if(actors){color*=cam.actor_light.rgb;}",
         "color=dv_illumination(pos,n,v,pigment,m.x,ao,color,actors); if(actors){color*=cam.actor_light.rgb;}"),
        ("if(rf.z>0.){", "if(rf.z>0. && hall<=.001){"),
        ("textureStore(air,vec2i(id.xy),vec4f(fc*amount+scatter,1.-amount));", "var mist=fc*amount+scatter; if(dv_map()){mist+=dv_air(view,distEye)*(1.-amount);} textureStore(air,vec2i(id.xy),vec4f(mist,1.-amount));"),
        ("let source=mix(airData.rgb,",
         "let hall=dv_hall(eye()); let source=mix(mix(airData.rgb,vec3f(.062,.035,.157),hall),"),
        ("textureStore(air,vec2i(id.xy),vec4f(source*veil+acc*(1.-decay)*room[1035].z,1.-veil));",
         r#"var path=vec4f(source*veil+acc*(1.-decay)*room[1035].z,1.-veil);
 if(dv_map()){path=vec4f(path.rgb+dv_air(view,distEye)*(1.-veil),path.w);}
 if(hall>.001){
  let span=min(distEye,87.);
  let haze=.481*hall*(1.-exp(-.012*span))*smoothstep(.2,5.9,span);
  path=path*(1.-haze)+vec4f(vec3f(.059,.025,.173)*haze+hall*dv_beamway(-view,span),0.);
 }
 textureStore(air,vec2i(id.xy),path);"#),
    ] {
        assert_eq!(out.matches(key).count(), 1, "lighting contract {key}");
        out = out.replacen(key,value,1);
    }
    surface_contract::apply(&mut out);
    crate::body_page::apply(&mut out); // [P85 BODY-MAT]
    crate::liquid::apply(&mut out);
    out=strip_response::apply(&out).into_owned();
    out.push_str(include_str!("../fixtures.wgsl"));
    out
}

// Both fixture implementations take the same actor argument. Never
// depend on what follows the light call (a material can omit its lens).
// Applied after relief and emitter specialization. Leave all earlier fields at
// their original offsets. The no-emitter pipeline can share the larger buffer.
pub(super) fn l01(source:&str, pad_shapes:bool) -> String {
    let mut out=source.to_owned();
    let end=out.find("struct Frame{").expect("L01 frame");
    let end=end+out[end..].find('}').unwrap();
    let pad=if pad_shapes {",l01Pad:array<vec4f,201>"} else {""};
    out.insert_str(end,&format!("{pad},l01:array<vec4f,28>"));
    let mut fixture=include_str!("../winner_l01.wgsl").to_owned();
    if let Some(dir)=std::env::var_os("RAC_WGSL_DIR") {
        let p=std::path::Path::new(&dir).join("winner_l01.wgsl");
        if let Ok(text)=std::fs::read_to_string(&p) {
            eprintln!("L01 fixture from {}",p.display());
            fixture=text;
        }
    }
    let base=include_str!("../fixtures.wgsl").replace("\r\n","\n");
    out=out.replace("\r\n","\n");
    assert_eq!(out.matches(base.as_str()).count(),1);
    out=out.replacen(base.as_str(),&fixture,1);
    for (a,b,n) in [
        ("{shade(id,", "{l01_prepare(id);shade(id,",4),
        ("fn aerial(@builtin(global_invocation_id) id:vec3u){",
         "fn aerial(@builtin(global_invocation_id) id:vec3u){l01_prepare(id);",1),
        ("if(dv_map()){mist+=dv_air(view,distEye)*(1.-amount);}", "",1),
        ("if(dv_map()){path=vec4f(path.rgb+dv_air(view,distEye)*(1.-veil),path.w);}", "",1),
    ] {
        assert_eq!(out.matches(a).count(),n,"L01 {a}");
        out=out.replace(a,b);
    }
    if let Some(dir)=std::env::var_os("RAC_WGSL_DUMP") {
        let file=format!("winner_l01_{}_{}.wgsl",out.contains("fxShape:"),pad_shapes);
        let _=std::fs::create_dir_all(&dir);
        let _=std::fs::write(std::path::Path::new(&dir).join(file),&out);
    }
    out
}
