//! Keep the same samples and their order. Only prune work whose result the
//! original program multiplied by zero, discarded, or explicitly selected out.
use super::geology::tuned;
#[path = "ray_gate/flash_back.rs"]
mod flash_back;

/// A different recipe (including snapshots) must keep its own path.
fn body(text: &mut String, start: &str, change: impl FnOnce(&mut String) -> Option<()>) {
    let Some(a) = text.find(start) else { return };
    let Some(tail) = text[a..].find("\n}") else { return };
    let mut f = text[a..a+tail].to_owned();
    if change(&mut f).is_some() { text.replace_range(a..a+tail, &f); }
}

pub(super) fn surface(s: &mut String) {
    if s.contains("fn e28row(") { return; }
    if flash_back::enabled() { body(s, "fn flashes(p:", flash_back::insert); }
    if tuned("ray_gate", 0.) < 0.5 { return; }
    body(s, "fn flashes(p:", |f| {
        // The extra specular response of actors, and the strip light recipes,
        // are never culled by the diffuse test. Keep grazing angles as well.
        let terms = ["let diffuse=pigment*(1.-m.y)*saturate((dot(n,l)+wrap)/(1.+wrap));",
            "let nl=saturate(dot(n,l));let wrap=clamp(",
            "var highlight=gloss*nl;", "if(fxBlocked(pos,n,w,seg.w)){continue;}"];
        if !terms.iter().all(|t| f.contains(t)) || f.contains("var strips=") { return None; }
        let at = f.find("let incident=dye.rgb*")?;
        f.insert_str(at, "if(!actor && dot(n,l)+wrap< -0.00001){continue;}\n   ");
        Some(())
    });
    body(s, "fn lamps(", |f| {
        // Open lamps still consume a slot and still shade the moving casters.
        // Only the static ray observed exclusively under !openLamps is unused.
        let a = f.find("var rq:ray_query;")?;
        let b = f[a..].find("if(seed>=0. && !legacy){")? + a;
        let guards = "if(!openLamps && rayQueryGetCommittedIntersection(&rq).kind!=0u){";
        if !f[a..b].contains(guards) || f[a..b].matches("&rq").count() != 3 ||
            !f[a..b].contains("RayDesc(5u,1u,") { return None; }
        f.insert_str(b, "}\n   ");
        f.insert_str(a, "if(!openLamps){\n   ");
        Some(())
    });
    body(s, "fn aerial(", |f| {
        // For this fog path the host already supplies in-scattering. Skip the
        // eight brick reads only on the exact branch that selects zero.
        let a = f.find("for(var i=0u;i<8u;i++){")?;
        let b = f.find("let rf=cam.mk[3];")?;
        if a >= b || !f[b..].contains("if(rf.z>0. && hall<=.001){") ||
            !f[b..].contains("let scatter=select(acc*(1.-decay)*room[1035].z,vec3f(0.),((bits>>25u)&3u)!=0u);") ||
            !f[b..].contains("let bits=bitcast<u32>(rf.w);") { return None; }
        f.insert_str(b, "}\n ");
        f.insert_str(a, "if(!(cam.mk[3].z>0. && hall<=.001 && ((bitcast<u32>(cam.mk[3].w)>>25u)&3u)!=0u)){\n ");
        Some(())
    });
    body(s, "fn sunlight(", |f| {
        if f.contains("nearWrite") || !f.contains("if(textureLoad(depth,p,0)>0.){")
            || !f.contains("var direct=0.;var ao=1.;var grounded=0.;")
            || !f.ends_with("textureStore(visibility,p,vec4f(direct,ao,grounded,1.));") { return None; }
        let a = f.find("let p=vec2i(id.xy);")? + "let p=vec2i(id.xy);".len();
        f.insert_str(a, "if(textureLoad(depth,p,0)<=0.){textureStore(visibility,p,vec4f(0.,1.,0.,1.));return;}\n ");
        Some(())
    });
}
