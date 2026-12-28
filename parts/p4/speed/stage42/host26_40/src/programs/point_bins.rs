//! Exact neighbours of the same visibility texture and the same camera.
//! No inter-wave lane mapping. Only sunlight uses a workgroup barrier.
use super::geology::tuned;

pub(super) fn adapt(_d: &wgpu::Device, text: &mut String) {
    if tuned("point_bins", 0.) <= 0.5 || text.contains("fn e28row(")
        || std::env::var_os("RAC_E28_TAP").is_some()
        || std::env::var_os("RAC_WGSL_DIR").is_some()
    {
        return;
    }
    edge(text);
    contact(text);
}

// The rgba8unorm target is single-level and the same size as wh. Gather at
// the common corner of each 2x2 square, half a texel away from either change
// of footprint. The material sampler repeats, so use integer loads at borders.
// Component order relative to the upper left texel is w z / x y.
const RING: &str = r#"
fn pointRing(p:vec2i)->array<f32,8>{
 if(all(p>vec2i(0)) && all(p<vec2i(wh)-1)){
  let uv=vec2f(p)/wh;
  let hi=vec2f(p+vec2i(1))/wh;
  let a=textureGather(0,sun,linear,uv);
  let b=textureGather(0,sun,linear,vec2f(hi.x,uv.y));
  let c=textureGather(0,sun,linear,vec2f(uv.x,hi.y));
  let e=textureGather(0,sun,linear,hi);
  return array<f32,8>(a.w,a.z,b.z,a.x,b.y,c.x,c.y,e.y);
 }
 var ring:array<f32,8>;
 for(var i=0;i<8;i++){
  let k=i+select(0,1,i>3);
  ring[i]=textureLoad(sun,clamp(p+vec2i(k%3-1,k/3-1),vec2i(0),vec2i(wh)-1),0).x;
 }
 return ring;
}
"#;

fn edge(text: &mut String) {
    if !text.contains("@binding(9) var linear:sampler;")
        || !text.contains("@binding(6) var sun:texture_2d<f32>;") { return; }
    let Some(a) = text.find("fn sunEdge(") else { return };
    let Some(b) = text[a..].find("\n}").map(|n| n+a) else { return };
    let body = &text[a..b];
    const SKIP: &str = "if(cam.space[4].w<.5){return own;}";
    if body.matches(SKIP).count()!=1 { return; }
    let mut out = body.replace(SKIP, &format!("{SKIP}\n let pointNear=pointRing(p);"));
    let taps = [0,1,2,3,5,6,7,8];
    if out.contains("var near:array<f32,8>;") {
        let Some(start) = out.find("var near:array<f32,8>;") else { return };
        let Some(end) = out.find("if(spread<.02)") else { return };
        if end<=start || !out[start..end].contains("spread=max(spread,abs(near[i]-own.x));")
            || !out[end..].contains("sum+=near[i];") { return; }
        let mut spread = String::from("let near=pointNear;var spread=0.;\n");
        for i in 0..8 {
            spread += &format!(" spread=max(spread,abs(near[{i}]-own.x));\n");
        }
        out.replace_range(start..end,&spread);
    } else {
        for (i,k) in taps.into_iter().enumerate() {
            let from = format!("let N{k}=textureLoad(sun,q{k},0).x;");
            if out.matches(&from).count()!=1 { return; }
            out = out.replace(&from,&format!("let N{k}=pointNear[{i}];"));
        }
    }
    text.replace_range(a..b,&out);
    text.push_str(RING);
}

// Projection is separable before the camera basis is applied. Cache those
// exact two factors for every column and row in reach, including off-screen
// coordinates. Keep the basis, distance reconstruction and sums in place.
// An 8x8 group with 60 pixels of padding covers fixed taps (+/-16) as well
// as every radial offset (radius at most 51). Each slot has a unique writer.
const TABLE: &str = r#"
var<workgroup> pointX:array<f32,128>;
var<workgroup> pointY:array<f32,128>;
var<workgroup> pointCircle:array<vec2f,8>;
fn pointSetup(id:vec3u){
 let local=id.xy & vec2u(7u);
 let lane=local.x+local.y*8u;
 let base=vec2i(id.xy-local)-vec2i(60);
 for(var i=lane;i<128u;i+=64u){
  let p=base+vec2i(i32(i));
  let q=(vec2f(p)+.5-cam.now.yz-wh*.5)*cam.r.w/1280.;
  pointX[i]=q.x;
  pointY[i]=q.y;
 }
 if(lane<8u){
  let a=f32(lane)*.785398+.396;
  pointCircle[lane]=vec2f(cos(a),sin(a));
 }
}
fn pointDir(base:vec2i,p:vec2i)->vec3f{
 let at=p-base;
 return cam.f.xyz+cam.r.xyz*pointX[at.x]-cam.u.xyz*pointY[at.y];
}
"#;

fn contact(text: &mut String) {
    const SUN: &str = "@compute @workgroup_size(8,8) fn sunlight(@builtin(global_invocation_id) id:vec3u){";
    const CONTACT: &str = "fn contact(p:vec2i,z:f32,n:vec3f,pos:vec3f)->f32{";
    const FADE: &str = "@compute @workgroup_size(8,8) fn fadeSun(";
    const SEEN: &str = "workgroupBarrier();\n if(atomicLoad(&seenActor)!=0u){sunForPixel(id);}";
    for s in [
        SUN, CONTACT, "ao=contact(p,z,n,pos);",
        "let q=(vec2f(p)+.5-cam.now.yz-wh*.5)*cam.r.w/1280.;",
        "return cam.f.xyz+cam.r.xyz*q.x-cam.u.xyz*q.y;",
    ] {
        if text.matches(s).count()!=1 { return; }
    }
    if text.matches("contact(").count()!=2 { return; }
    let fade = text.contains("fn sunForPixel(");
    if fade && (text.matches(FADE).count()!=1 || text.matches(SEEN).count()!=1
        || text.matches("sunForPixel(").count()!=3) { return; }
    let Some(a) = text.find(CONTACT) else { return };
    let Some(b) = text[a..].find("\n}").map(|n| a+n) else { return };
    let body = &text[a..b];
    for s in [
        "vec2i(4,1)", "vec2i(-4,-1)", "vec2i(1,-4)", "vec2i(-1,4)",
        "vec2i(16,12)", "vec2i(-16,-12)", "vec2i(12,-16)", "vec2i(-12,16)",
        "for(var j=0u;j<8u;j++){", "let a=f32(j)*.785398+.396;",
        "let q=p+vec2i(vec2f(cos(a),sin(a))*clamp(311./z,5.,51.));",
        "dir(q)*dist(q)",
    ] {
        if body.matches(s).count()!=1 { return; }
    }
    if !matches!(body.matches("let s=p+step;let delta=eye()+dir(s)*dist(s)-pos;").count(), 1|8) {
        return;
    }
    let out = body.replace(CONTACT,&format!("{CONTACT}\n let pointBase=p-(p & vec2i(7))-vec2i(60);"))
        .replace("let a=f32(j)*.785398+.396;","")
        .replace("vec2f(cos(a),sin(a))","pointCircle[j]")
        .replace("dir(s)*dist(s)","pointDir(pointBase,s)*dist(s)")
        .replace("dir(q)*dist(q)","pointDir(pointBase,q)*dist(q)");
    text.replace_range(a..b,&out);
    *text = text.replacen(SUN,&format!("{SUN}\n pointSetup(id);workgroupBarrier();"),1);
    // Reuse fadeSun's existing tile synchronization, before any lane can
    // enter sunForPixel. Neither contact nor sunForPixel contains a barrier.
    if fade {
        *text = text.replacen(SEEN,&format!("pointSetup(id);\n {SEEN}"),1);
    }
    text.push_str(TABLE);
}
