//! One visibility rule for the four lighting recipes, skinned receivers,
//! and pool reflections. The camera grid is already culled to 64 sources.
//! A negative source extent is only the supplemental static fixture tail.
use std::borrow::Cow;

fn replace(s: &mut String, before: &str, after: &str) {
    assert_eq!(s.matches(before).count(), 1, "flash shader {before}");
    *s = s.replacen(before, after, 1);
}

fn extend(s: &mut String) {
    replace(s, "let seg=cam.flash[i+2u];",
        "let sourceSpan=cam.flash[i+2u];let seg=vec4f(sourceSpan.xyz,abs(sourceSpan.w));");
    s.push('\n');
    s.push_str(include_str!("../fx_visibility.wgsl"));
}

pub(super) fn surface(s: &mut String) {
    if !s.contains("fn flashes(") { return; }
    extend(s);
    // Keep an explicit diagnostic's earlier blocker query single-sampled.
    if s.contains("var shadowRay:ray_query;") { return; }
    // Area strips already left the loop before this expression. Cull only
    // contributions too faint to resolve, and trace every remaining one.
    let incident = "let incident=dye.rgb*(dye.w*cutoff*cutoff/(d2+seg.w*seg.w));";
    let query = r#"
   if(sourceSpan.w>0.){
    if(max(incident.r,max(incident.g,incident.b))<.00012){continue;}
    if(fxBlocked(pos,n,w,seg.w)){continue;}
   }"#;
    replace(s, incident, &format!("{incident}{query}"));
}

pub(super) fn pool(mut src: Cow<'static,str>) -> Cow<'static,str> {
    let s = src.to_mut();
    extend(s);
    let test = "let eff=d2+seg.w*seg.w;";
    replace(s, test, &format!(r#"
   if(dye.w>0. && sourceSpan.w>0. && fxBlocked(pos,n,w,seg.w)){{continue;}}
   {test}"#));
    src
}
