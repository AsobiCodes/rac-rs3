//! Some packet recipes retain a representation at every distance.
//! The existing vertex stage collapses negative-reach geometry to its
//! foot at the far end. Preserve hysteresis even for these zero-area draws.
use super::geology::tuned;

pub(super) fn adapt(text:&mut String) {
    if tuned("empty_form",0.) < 0.5 || !text.contains("let pastRange=false;")
        || ["RAC_WGSL_DIR","RAC_E28_TAP","RAC_GF_LEDGER"].iter().any(|k|std::env::var_os(k).is_some()) {
        return;
    }
    const OLD:&str="let was=choice[id.x];";
    const CHOICE:&str="choice[id.x]=k+1u;";
    if [OLD,CHOICE,"choice[id.x]=0u;", "keep=choice[id]==k+1u;",
        "let left=saturate((1.+(dot(cam.f.xyz,c)-dot(abs(cam.f.xyz),it.h.xyz))*reach()/it.h.w)*5.);",
        "x=foot+(x-foot)*left;past*=left;",
        "let z=dot(cam.f.xyz,c);let d=dot(abs(cam.f.xyz),h);let near=z-d;"
    ].iter().any(|s|text.matches(*s).count()!=1)
        || text.matches("choice[").count()!=4 {return;}
    *text=text.replacen(OLD,"let was=choice[id.x]&0x7fffffffu;",1)
        .replacen(CHOICE,r#"
 // The compact list tests precise equality, the next camera uses the
 // same low bits either way. Never touch the threshold itself.
 if(it.h.w< -0.001 && near*reach() > -it.h.w*1.0001+0.25 &&
    all(abs(c)<vec3f(8192.)) && all(abs(h)<vec3f(8192.))){
    choice[id.x]=(k+1u)|0x80000000u;
    return;
 }
 choice[id.x]=k+1u;"#,1);
}
