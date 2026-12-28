//! For a verified primary attribute set, bit 0x800 implies 0x400. The
//! original hit filter still rejects ordinary surfaces, so every survivor
//! takes the very first return in crest_gd_crest and skips the indoor test.
use crate::programs::geology::tuned;

pub(crate) fn facade_only(text: &mut String) {
    if !(tuned("facade_only",0.)>0.5) || text.contains("fn e28row(")
        || ["RAC_WGSL_DIR","RAC_E28_TAP","RAC_R10_TAP"].iter().any(|k|std::env::var_os(k).is_some())
    { return; }
    if let Some((range, body))=specialize(text) {
        text.replace_range(range,&body);
    }
}

fn specialize(text:&str)->Option<(std::ops::Range<usize>,String)> {
    const ENTRY:&str="fn l03_primary(px:vec2i,k:f32)->vec4f {";
    const CREST:&str="fn crest_gd_crest(p:vec3f,v:vec3f,d:f32,a:vec4u,weight:vec2f,pixel:vec2f)->vec3f{";
    const INDOOR:&str="if(!l03_rocks_indoors && (b.w&1024u)==0u && l03_indoors(eye()+ray*hit.t)){return vec4f(0.);}";
    if !text.split_once(CREST)?.1.trim_start()
        .starts_with("if((a.w&1024u)!=0u){return l03_dv_stands(p,v,d,a,weight,pixel);}")
    { return None; }
    let start=text.find(ENTRY)?;
    let end=start+text[start..].find("\n}")?;
    let body=&text[start..end];
    let (_,tail)=body.split_once("let b=attr[hit.primitive_index];")?;
    let tail=tail.trim_start().strip_prefix("if((b.w&2048u)==0u){return vec4f(0.);}")?;
    let tail=tail.trim_start().strip_prefix(INDOOR)?.trim_start();
    if !tail.starts_with("l03_st_pixel=vec2f(px)+.5;") { return None; }
    // Both the original light path and primary_cone pass the same arguments.
    // Leave the latter's atmosphere evaluation and early gain exit in place.
    if tail.matches("crest_gd_crest(").count()!=1 ||
        !(tail.contains("let color=crest_gd_crest(eye()+ray*hit.t,-ray,hit.t,b,hit.barycentrics,l03_st_pixel);")
          || tail.contains("let surface=crest_gd_crest(point,-ray,hit.t,b,hit.barycentrics,l03_st_pixel);"))
    { return None; }
    let cut=start+body.find(INDOOR)?;
    let replacement=tail.replacen("crest_gd_crest(","l03_dv_stands(",1);
    Some((cut..end,replacement))
}
