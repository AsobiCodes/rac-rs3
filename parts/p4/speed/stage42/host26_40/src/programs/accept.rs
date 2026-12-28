//! Share exact post inputs inside each 8x8 dispatch. Apply after level_shade,
//! post_gate and scenery so the primary-hit and grade conventions stay intact.
use super::geology::tuned;

pub(super) fn adapt(d:&wgpu::Device,text:&mut String) {
    let full=tuned("accept",0.)>0.5;
    let air_cache=tuned("air_cache",0.)>0.5;
    if !(full || air_cache)
        || ["RAC_E28_TAP","RAC_WGSL_DIR"].iter().any(|k|std::env::var_os(k).is_some())
        || text.contains("fn e28row(") || text.contains("var<workgroup>")
    { return; }
    let limit=d.limits().max_compute_workgroup_storage_size;
    if full && limit>=16384 {
        if let Some(code)=rewrite(text) { *text=code; return; }
    }
    if air_cache && limit>=36*(16+4) {
        if let Some(code)=air_only(text) { *text=code; }
    }
}

fn one(code:&mut String,old:&str,new:&str)->Option<()> {
    let mut m=code.match_indices(old);
    let at=m.next()?.0;
    if m.next().is_some() {return None;}
    code.replace_range(at..at+old.len(),new);
    Some(())
}

fn air_only(src:&str)->Option<String> {
    const ENTRY:&str="@compute @workgroup_size(8,8)fn resolve(@builtin(global_invocation_id) id:vec3u){";
    // The local index is valid only for the original tap loops and pixel mapping.
    let original=include_str!("../../post.wgsl");
    let taps=original.get(original.find("fn airTap(")?..original.find(ENTRY)?)?;
    if !src.contains(taps) || src.matches("airAt(").count()!=2
        || !src.contains("var fog=airAt(p,z);")
        || !src.split_once(ENTRY)?.1.trim_start().starts_with("let p=vec2i(id.xy);")
    { return None; }
    let mut code=src.to_owned();
    air(&mut code)?;
    // All lanes stage before any optional resolve exit. The linear variant
    // copies this call along with the rest of the entry body.
    one(&mut code,ENTRY,&format!("{ENTRY}\n stageAir6(id);"))?;
    code.push('\n');
    code.push_str(include_str!("accept/air.wgsl"));
    Some(code)
}

fn rewrite(src:&str)->Option<String> {
    let mut code=src.to_owned();
    for entry in ["resolve","linearAA","taa"] {
        let marker=format!("@compute @workgroup_size(8,8)fn {entry}(@builtin(global_invocation_id) id:vec3u)");
        if code.matches(&marker).count()!=1{return None;}
    }
    // Compute the same linear distance for the cache as for uncached
    // contact reads, without changing the order of the depth arithmetic.
    let distance=src.split_once("fn dist(p:vec2i)->f32{let z=textureLoad(depth,p,0);")?.1
        .split_once('}')?.0;
    code.push_str("\nfn acceptDistance(z:f32)->f32{");
    code.push_str(distance);
    code.push_str("}\n");
    code.push_str(include_str!("accept/tiles.wgsl"));
    air(&mut code)?;
    let start=code.find("fn resolve(")?;
    let end=code.find("@group(0) @binding(14) var velocity:")?;
    let mut resolve=code.get(start..end)?.to_owned();
    neighbourhood(&mut resolve)?;
    writes(&mut resolve)?;
    code.replace_range(start..end,&resolve);
    history(&mut code)?;
    Some(code)
}

fn air(code:&mut String)->Option<()> {
    // Change only the integer lookup. Keep the two original weight loops,
    // including the second accumulation of the four central samples.
    one(code,"let base=vec2i(floor(at));let f=at-floor(at);",
        "let base=vec2i(floor(at))-(p/8)*2+2;let f=at-floor(at);")?;
    let start=code.find("fn airTap(")?;
    let end=start+code[start..].find("fn airAt(")?;
    let mut tap=code.get(start..end)?.to_owned();
    one(&mut tap,"let q=clamp(i,vec2i(0),vec2i(textureDimensions(air))-1);","let q=i;")?;
    one(&mut tap,"min(dist(q*4+2),260.)","acceptAirZ[q.y*6+q.x]")?;
    code.replace_range(start..end,&tap);
    let read="textureLoad(air,vec2i(t.yz),0)";
    if code.matches(read).count()!=2 {return None;}
    *code=code.replace(read,"acceptAir[i32(t.z)*6+i32(t.y)]");
    Some(())
}

fn neighbourhood(s:&mut String)->Option<()> {
    let gate=s.contains("if(c.w<0. || (tagged(mat,128u) && tagged(mat,4096u)))");
    one(s,"let p=vec2i(id.xy);",r#"acceptStage(id);
 let here=acceptOffset(id,14)+45;
 let mirror=acceptOffset(id,12)+26;
 let p=vec2i(id.xy);"#)?;
    one(s,"let z=dist(p);","let z=acceptD[here];")?;
    one(s,"let c=textureLoad(lit,p,0);","let c=acceptLit[here];")?;
    if gate {
        // This is the existing post_gate water exit, before reflection
        // weighting, fog and tag lookup. The entire group has staged first.
        one(s,"let c=acceptLit[here];",r#"let c=acceptLit[here];
 if(c.w<0. && (cam.f.w==0. || cam.policy.z>.5)){
  if(cam.f.w==0.){textureStore(hdrOut,p,vec4f(max(vec3f(0.),c.rgb),1.));}
  else{textureStore(output,p,vec4f(c.rgb,z));}
  return;
 }
 "#)?;
    }
    one(s,"textureLoad(gloss,p,0)","acceptGloss[mirror]")?;
    one(s,"textureLoad(gloss,s,0)","acceptGloss[mirror+step.x+step.y*12]")?;
    one(s,"saturate(1.-abs(dist(s)-z)*6.)","saturate(1.-abs(acceptD[here+step.x+step.y*14]-z)*6.)")?;
    one(s,"let g=textureLoad(gb,p,0);","let g=acceptGB[here];")?;
    if s.contains("let lean=vec2f(leanAt(") {
        one(s,"let own=textureLoad(depth,p,0);let lean=vec2f(leanAt(p,vec2i(1,0),own),leanAt(p,vec2i(0,1),own));",
            r#"let own=acceptZ[here];
 let aSlope=vec2f(acceptZ[here+1],acceptZ[here+14])-own;
 let bSlope=own-vec2f(acceptZ[here-1],acceptZ[here-14]);
 let lean=select(bSlope,aSlope,abs(aSlope)<abs(bSlope));"#)?;
    }
    one(s,"let s=p+step;let other=textureLoad(gb,s,0);let dz=dist(s)-z;",
        "let at=here+step.x+step.y*14;let other=acceptGB[at];let dz=acceptD[at]-z;")?;
    one(s,"detail+=textureLoad(lit,s,0).rgb;","detail+=acceptLit[at].rgb;")?;
    // The dynamic contact circle can extend past the tile. It keeps both
    // original texture reads. Only expand the two constant stencils.
    expand(s,4,"vec2i(1,2),vec2i(-2,1),vec2i(-1,-2),vec2i(2,-1)")?;
    expand(s,8,"vec2i(1,0),vec2i(-1,0),vec2i(0,1),vec2i(0,-1),vec2i(3,3),vec2i(-3,-3),vec2i(3,-3),vec2i(-3,3)")?;
    Some(())
}

fn expand(s:&mut String,n:usize,steps:&str)->Option<()> {
    let marker=format!("for(var i=0u;i<{n}u;i++){{");
    let start=s.find(&marker)?;
    let body_at=start+marker.len();
    let end=body_at+s[body_at..].find('}')?;
    let body=&s[body_at..end];
    let array=format!("array<vec2i,{n}>({steps})[i]");
    if body.contains('{') || body.matches(&array).count()!=1 {return None;}
    let mut code=String::new();
    for step in steps.split("),") {
        let v=format!("{})",step.trim_end_matches(')'));
        code.push_str("{\n");
        code.push_str(&body.replace(&array,&v));
        code.push_str("}\n");
    }
    s.replace_range(start..end+1,&code);
    Some(())
}

fn writes(s:&mut String)->Option<()> {
    // Renderer::record fills cam.policy.z from linear_aa. Its immediately
    // following linearAA dispatch reads grade and always overwrites linear.
    // The first capture or other consumer of linear is after that dispatch.
    for value in ["max(vec3f(0.),direct),1.","max(vec3f(0.),hdr-glow),1.",
                  "max(vec3f(0.),hdr-glow),1.-setWeight"] {
        let store=format!("textureStore(hdrOut,p,vec4f({value}));");
        if s.contains(&store) {
            one(s,&store,&format!("if(!(cam.policy.z>.5 && cam.f.w!=0.)){{{store}}}"))?;
        }
    }
    Some(())
}

fn history(code:&mut String)->Option<()> {
    // Share today's input only. All five bilinear history taps, reprojection,
    // rejection, min/max, sharpening and both output stores remain in order.
    one(code,"let p=vec2i(id.xy);let c=textureLoad(current,p,0);let z=dist(p);",
        "acceptHistoryInput(id);let here=acceptOffset(id,10)+11;let p=vec2i(id.xy);let c=acceptNow[here];let z=dist(p);")?;
    for (delta,i) in [("+vec2i(1,0)","+1"),("-vec2i(1,0)","-1"),("+vec2i(0,1)","+10"),("-vec2i(0,1)","-10")] {
        one(code,&format!("textureLoad(current,p{delta},0)"),&format!("acceptNow[here{i}]"))?;
    }
    Some(())
}
