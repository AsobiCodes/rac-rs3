//! Diagnostic full-rate material buffer. Reuse the active profile's material
//! and lighting code on either side of the split. No dependency on an art fork.
const BOUNCE:&str="let bounce=st_irradiance(i.w,m.n);";
const HEADER:&str="fn at_resolve(vertex:VOut,c:vec4f,gn:vec3f,placed:bool)->vec3f {";
fn requested()->bool {
    crate::devtune::f32("studio_deferred",0.)>0.5 && !super::trace::meter::on()
}
pub(super) fn request(l:&wgpu::Limits,r:&mut wgpu::Limits) {
    if !requested() || l.max_color_attachment_bytes_per_sample<24 || l.max_color_attachments<3
        || l.max_sampled_textures_per_shader_stage<24 {return;}
    r.max_color_attachment_bytes_per_sample=r.max_color_attachment_bytes_per_sample.max(24);
    r.max_sampled_textures_per_shader_stage=r.max_sampled_textures_per_shader_stage.max(24);
}
pub(in crate::viewer) fn on(d:&wgpu::Device)->bool {
    let l=d.limits();
    requested() && l.max_color_attachment_bytes_per_sample>=24 && l.max_color_attachments>=3
        && l.max_sampled_textures_per_shader_stage>=24 && super::trace::enabled(d)
}
pub(super) fn source(s:&mut String) {
    let mut extra=std::env::var_os("RAC_STUDIO_LAB").and_then(|dir|std::fs::read_to_string(std::path::PathBuf::from(dir).join("deferred.wgsl")).ok())
        .unwrap_or_else(||include_str!("deferred.wgsl").to_owned());
    let split=s.find(HEADER).and_then(|a|{
        let body=&s[a+HEADER.len()..];
        let (prefix,tail)=body.split_once(BOUNCE)?;
        let (light,_)=tail.split_once("\n}")?;
        if !prefix.contains("let separation=distance(i.w,u.eye.xyz);")
            || !light.contains("return mix(at_shade(") {return None;}
        let paint=if prefix.contains("let pigmentMetal=m.metallic;") {
            "pigmentMetal,reflection"
        } else {"m.metallic,1."};
        Some((a+HEADER.len(),prefix.to_owned(),light.to_owned(),paint))
    });
    let Some((at,prefix,light,paint))=split else {
        // The current profile is the only supported source of these function
        // signatures. Never guess a boundary in a new lighting library.
        extra=extra.replace("// DG_MATERIAL","return vec3f(0.);")
            .replace("// DG_LIGHT","return vec3f(0.);");
        s.push_str(&extra);
        return;
    };
    let material=format!(r#"{prefix}
    if(aux || sf_gain!=0. || crown.w!=0. || st_relief.depth!=0. || at_row(i)>=4095u ||
        (i.style>0u && i.style<19u) || i.style>=64u || ST_VIEW!=0u){{return vec3f(.0);}}
    dg_store(i,g,m,{paint});
    return vec3f(.0);"#);
    extra=extra.replace("// DG_MATERIAL",&material)
        .replace("// DG_LIGHT",&format!("{BOUNCE}{light}"));
    s.insert_str(at,r#"
    let coord=vec2u(vertex.pos.xy);
    if(u.keep_tail.x<=0. && coord.x<2560u && coord.y<1440u){
        let prior=dg_out[coord.y*2560u+coord.x];
        if(prior.rgb.w==1. && all(prior.key==dg_key(vertex,c,gn,placed))){return prior.rgb.xyz;}
    }
"#);
    if super::trace::meter::fallback() {
        *s=s.replace("let prior=dg_out[",r#"let stripe=((coord.x&63u)+64u*(coord.y&63u))*8u;
        atomicAdd(&dg_count[stripe],1u);
        if(placed){atomicAdd(&dg_count[stripe+2u],1u);}
        let prior=dg_out["#).replace("return prior.rgb.xyz;",r#"atomicAdd(&dg_count[stripe+1u],1u);
        if(placed){atomicAdd(&dg_count[stripe+3u],1u);}
        return prior.rgb.xyz;"#);
        s.push_str("\n@group(0) @binding(18) var<storage,read_write> dg_count:array<atomic<u32>>;\n");
    }
    eprintln!("studio: compact deferred, 3 x RGBA16Uint and linear depth");
    s.push_str(&extra);
}
