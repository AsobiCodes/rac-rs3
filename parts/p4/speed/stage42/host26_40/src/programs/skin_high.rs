//! Winner live poses. Extend the constant-index live path to the coat,
//! and write the raster attributes as one aligned vector after position.
//! Keep the ordinary path intact for procedural transforms.
use super::geology::tuned;

pub(super) fn adapt(_d: &wgpu::Device, text: &mut String) {
    if tuned("skin_high", 0.) <= 0.5
        || std::env::var_os("RAC_WGSL_DIR").is_some()
        || std::env::var_os("RAC_E28_TAP").is_some()
    {
        return;
    }
    if let Some(code) = rewrite(text) {
        *text = code;
    }
}

fn once(code: &mut String, from: &str, to: &str) -> Option<()> {
    let mut hits = code.match_indices(from);
    let at = hits.next()?.0;
    if hits.next().is_some() { return None; }
    code.replace_range(at..at + from.len(), to);
    Some(())
}

fn rewrite(text: &str) -> Option<String> {
    // Refuse unknown sources, including alternative hidden-mask layouts.
    let mut code = include_str!("../../skin.wgsl").to_owned();
    super::live_skin::adapt(&mut code);
    crate::skin_tiles::shader(&mut code);
    if text != code { return None; }

    // Only the live condition makes animate(bind,b,time) return bind and
    // selects a zero angle for every joint, even under inverse stretch.
    // Copy the ordinary unrolled path so the non-coat branch keeps no
    // per-influence hair test. The last active joint still supplies length.
    const LIVE: &str = " if(!hair && cam.params[11].x<.5){";
    const ELSE: &str = " }else{\n for(var j=0u;j<3u;j++){";
    const APPLY: &str = "   p+=w*bind;";
    const TRAIL: &str = "if(hair){way+=w*(still*m);lean+=w*b.root.xyz;long=b.pivot.w;}";
    let (_, after) = code.split_once(LIVE)?;
    let (body, slow) = after.split_once(ELSE)?;
    if body.matches(APPLY).count() != 3 || slow.matches(TRAIL).count() != 1
        || !code.contains("if(cam.params[11].x<.5){return p;}")
        || !slow.contains("n+=w*rotate(bn*m,select(0.,angle,cam.params[11].x>.5));")
    {
        return None;
    }
    let hair = body.replace(APPLY, "   p+=w*bind;\n   way+=w*(still*m);lean+=w*b.root.xyz;long=b.pivot.w;");
    once(&mut code, ELSE, &format!(" }}else if(cam.params[11].x<.5){{{hair}{ELSE}"))?;

    // Use the very same normalized direction for the coat and the packed
    // output. Both consumers see n after the last ordered contribution.
    once(&mut code, " if(hair && cam.params[11].x<.5){",
        " let skinUnit=normalize(n);\n if(hair && cam.params[11].x<.5){")?;
    once(&mut code, "let up=normalize(n);", "let up=skinUnit;")?;
    once(&mut code, "let size=length(way)/", "let strandLength=length(way);let size=strandLength/")?;
    once(&mut code, "back*length(way)*.6", "back*strandLength*.6")?;

    // Keep old.xyz's source live for only the tail, and read it only
    // when the motion history is valid. Each invocation owns both writes.
    once(&mut code, "let previous=posed[i].p.xyz;", "")?;
    once(&mut code, "struct Output { p:vec4f,uv:vec2f,color:u32,n:u32 }",
        "struct Output { p:vec4f,attributes:vec4u }")?;
    once(&mut code, OLD_END, NEW_END)?;
    Some(code)
}

// Offset 16 remains the two UV floats, offset 24 is the exact tint word,
// and offset 28 is the packed normal. No integer travels through a float.
const OLD_END: &str = r#" posed[i]=Output(vec4f(p,a.p.w),a.uv.xy,tint,pack4x8snorm(vec4f(normalize(n),0.)));
 old[i]=vec4f(select(p,previous,cam.prev.w>.5 && !fresh),1.);"#;
const NEW_END: &str = r#" var history=p;
 if(cam.prev.w>.5 && !fresh){history=posed[i].p.xyz;}
 let tailWords=vec4u(bitcast<vec2u>(a.uv.xy),tint,pack4x8snorm(vec4f(skinUnit,0.)));
 posed[i]=Output(vec4f(p,a.p.w),tailWords);
 old[i]=vec4f(history,1.);"#;
