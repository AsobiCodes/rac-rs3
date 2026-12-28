//! The ordinary actor recipe has one additional specular lobe. Its
//! sample can slide along the emitter, even behind a diffuse terminator.
use super::tuned;

pub(super) fn enabled() -> bool {
    tuned("flash_back", 0.) > 0.5
        // flash_work already tests the actual specular point.
        && tuned("flash_work", 0.) <= 0.5
        && ["RAC_WGSL_DIR", "RAC_E28_TAP", "RAC_R10_TAP", "RAC_R10_FLASH_Z",
            "RAC_LAMP_QUEUE", "RAC_LIGHT_CACHE"]
            .iter().all(|key| std::env::var_os(key).is_none())
}

pub(super) fn insert(body: &mut String) -> Option<()> {
    const INCIDENT: &str = "let incident=dye.rgb*(dye.w*cutoff*cutoff/(d2+seg.w*seg.w));";
    if !body.starts_with("fn flashes(p:vec2i,z:f32,pos:vec3f,n:vec3f,v:vec3f,pigment:vec3f,m:vec4f,actor:bool)->vec3f {")
        || body.contains("var strips=") || body.contains("var shadowRay:")
    {
        return None;
    }
    for term in [
        "let sourceSpan=cam.flash[i+2u];let seg=vec4f(sourceSpan.xyz,abs(sourceSpan.w));",
        "let delta=src.xyz-pos;",
        "let nl=saturate(dot(n,l));let wrap=clamp(seg.w*inverseSqrt(d2+seg.w*seg.w),0.,1.);",
        INCIDENT, "if(fxBlocked(pos,n,w,seg.w)){continue;}",
        "let gloss=pow(saturate(dot(n,normalize(v+l+vec3f(.000001)))),mix(49.,3.,max(m.x,wrap)));",
        "let diffuse=pigment*(1.-m.y)*saturate((dot(n,l)+wrap)/(1.+wrap));",
        "var highlight=gloss*nl;",
        "let at=clamp((vr*dot(delta,reflected)-dot(delta,seg.xyz))/max(.00001,dot(seg.xyz,seg.xyz)-vr*vr),-1.,1.);",
        "let point=delta+at*seg.xyz;",
        "let response=width/max(1.e-7,width+dot(miss,miss));",
        "highlight=max(highlight,response*response*saturate((dot(n,point)+seg.w)*inverseSqrt(dot(point,point)+seg.w*seg.w)));",
        "incident*(diffuse+f0*highlight*(.69+1.31*m.z));",
    ] {
        if body.matches(term).count() != 1 { return None; }
    }
    let at = body.find(INCIDENT)?;
    body.insert_str(at, SKIP);
    Some(())
}

// A negative wrapped cosine makes both diffuse and gloss*nl zero. For
// any at in [-1,1], n.(delta+at*seg) <= n.delta+abs(n.seg). Leave the
// same rounding margin as flash_span, keep grazing or singular inputs,
// and never skip a fill. burst_rays sees its original query below this
// branch. A skipped first record leaves its visibility cache empty.
const SKIP: &str = r#"if(actor && sourceSpan.w>0. && dye.w>0. && dot(n,l)+wrap< -0.0001){
    let flashBackPad=.0001*(1.+length(delta)+length(seg.xyz)+seg.w);
    if(dot(n,delta)+abs(dot(n,seg.xyz))+seg.w < -flashBackPad){
     let flashHalf=v+l+vec3f(.000001);
     if(flashBackPad<16. && seg.w>=.0001 && dot(n,n)<4. && dot(v,v)<4. &&
        dot(flashHalf,flashHalf)>1e-12 && all(abs(m.xyz)<=vec3f(1.,1e6,1e6)) &&
        all(abs(dye)<=vec4f(1e6)) && all(abs(pigment)<=vec3f(1e6))){continue;}
    }
   }
   "#;
