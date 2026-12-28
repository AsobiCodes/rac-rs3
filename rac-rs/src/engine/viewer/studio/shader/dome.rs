//! Some cloud programs supply their entire background, including alpha.
//! Only the stock pair has been audited for this property. Derivatives,
//! cloud integration, foreground scenery, camera and the final blend stay.
fn matches(text:&str, expected:[u8;32])->bool {
    let mut sha=crate::slim::sha256::Sha256::default();
    sha.update(text.replace("\r\n","\n").as_bytes());
    sha.end()==expected
}

pub(super) fn adapt(text:String, scene:&str)->String {
    if crate::devtune::f32("dome_work",0.)<=0.5 || std::env::var_os("RAC_WGSL_DIR").is_some()
        || std::env::var_os("RAC_E28_TAP").is_some() {return text;}
    let Some([a,b])=crate::looks::get().dome_sources else{return text};
    if !matches(&text,a) || !matches(scene,b) {return text;}
    let mut sky=text.replace("\r\n","\n");
    let Some(start)=sky.find("    let col=at_dome(i,source,dx,dy);") else{return text};
    let Some(end)=sky.find("    var result=st_highlights(ht_air(") else{return text};
    let Some(body)=sky.get(start..end) else{return text};
    let Some((_,tail))=sky.split_once("fn cm_dome(") else{return text};
    let Some(rule)=tail.lines().find(|line|line.contains("let gold=level==")) else{return text};
    let original=body.replace("    let v=st_axis(i.w);","")
        .replace("let airField=cm_dome(","airField=cm_dome(");
    let joined=format!(r#"    let v=st_axis(i.w);
    let level=u32(st_data[1038].x);
{rule}
    let replaceBackground=gold && at_quality()>=2u && textureNumLayers(ap_plates)>=53u && u.keep_tail.x<.5;
    var airField:vec4f;
    if(replaceBackground){{
        airField=cm_dome(i,vec4f(0.),v,vec3f(0.));
    }}else{{
{original}
    }}
"#);
    sky.replace_range(start..end,&joined);
    sky
}
