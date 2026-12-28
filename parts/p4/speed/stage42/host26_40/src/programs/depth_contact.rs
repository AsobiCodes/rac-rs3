//! Same-frame depth and ray contacts. Preserve sample positions and order.
//! Only terminate a sum when every possible suffix gives the same clamp.
use super::geology::tuned;

pub(super) fn adapt(_d:&wgpu::Device, text:&mut String) {
    if !(tuned("depth_contact",0.)>0.5) || text.contains("fn e28row(")
        || ["RAC_WGSL_DIR","RAC_E28_TAP"].iter().any(|k|std::env::var_os(k).is_some())
    { return; }
    if let Some((a,b))=block(text,"fn grContact(")
        && let Some(s)=ground(&text[a..b]) { text.replace_range(a..b,&s); }
    if let Some((a,b))=block(text,"fn shortShadow(")
        && let Some(s)=short(&text[a..b]) { text.replace_range(a..b,&s); }
    rings(text);
}

fn block(text:&str,head:&str)->Option<(usize,usize)> {
    if text.matches(head).count()!=1 {return None;}
    let a=text.find(head)?;
    Some((a,a+text[a..].find("\n}")?+2))
}

// Two consecutive rays per iteration, with the original crossing tests.
// The ID and origin cannot change in the loop. All six counts are even.
// A miss adds zero. A hit adds 1 - smoothstep, always nonnegative. Leave
// a 0.001 guard below the 0.06 floor when deciding to skip the next pair.
fn ground(body:&str)->Option<String> {
    let source=include_str!("../../cast_contact.wgsl").replace("\r\n","\n");
    let (a,b)=block(&source,"fn grContact(")?;
    let reference=source[a..b].replace("select(8u,22u,feet)",
        "u32(select(budget(8.,4.,2.),budget(22.,12.,6.),feet))");
    if reference!=body.replace("\r\n","\n") {return None;}
    let (prefix,loop_body)=reference.split_once(" for(var j=0u;j<count;j++){")?;
    let (ray,result)=loop_body.split_once("  if(h.kind!=0u){sum+=1.-smoothstep(0.,rad,h.t);}\n }")?;
    let (settle,finish)=result.split_once(" return max(.06,1.-sum/f32(count)*.97*settle);")?;
    if finish.trim()!="}" || !ray.contains("let id=textureLoad(gb,px,0).w&4095u;")
        || !ray.contains("if(!tagged(id,1073741952u)){") || !ray.contains("let origin=pos+gn*.008;")
        || !ray.contains("RayDesc(1u,3u,.002,rad,pos+gn*.008,d)") {return None;}
    let trace=ray.replace("let id=textureLoad(gb,px,0).w&4095u;","")
        .replace("if(!tagged(id,1073741952u)){","if(canCross){")
        .replace("let origin=pos+gn*.008;","")
        .replace("rad,pos+gn*.008,d","rad,origin,d");
    Some(format!(r#"fn depthProbe(j:u32,count:u32,phase:f32,gn:vec3f,b:vec3f,t:vec3f,
 origin:vec3f,rad:f32,canCross:bool)->f32{{{trace}
 if(h.kind!=0u){{return 1.-smoothstep(0.,rad,h.t);}}
 return 0.;
}}
{prefix}{settle}
 let origin=pos+gn*.008;
 let canCross=!tagged(textureLoad(gb,px,0).w&4095u,1073741952u);
 for(var j=0u;j<count;j+=2u){{
  sum+=depthProbe(j,count,phase,gn,b,t,origin,rad,canCross);
  sum+=depthProbe(j+1u,count,phase,gn,b,t,origin,rad,canCross);
  if(feet && 1.-sum/f32(count)*.97*settle<.059){{return .06;}}
 }}
 return max(.06,1.-sum/f32(count)*.97*settle);
}}"#))
}

// The screen projection can hit the same integer texel several times.
// Reuse only its depth: each gap still uses its own z. A coverage of 1
// already equals the upper bound of both smoothstep factors.
fn short(body:&str)->Option<String> {
    let s=body.replace("\r\n","\n");
    let (prefix,rest)=s.split_once(" for(var j=1u;j<=6u;j++){")?;
    let (step,tail)=rest.split_once("  let gap=s.z-dist(p);")?;
    if !step.contains("let p=vec2i(") || !step.contains("let s=q+step*(.03*f32(j));")
        || tail.trim()!="coverage=max(coverage,smoothstep(.013,.032,gap)*(1.-smoothstep(.08,.15,gap)));\n }\n return 1.-.84*coverage;\n}"
    {return None;}
    let mut out=prefix.to_owned();
    out.push_str(" var prior=vec2i(0);var depthAt=0.;\n");
    for j in 1..=6 {
        out+=&format!(" {{let j={j}u;{step}");
        if j==1 { out+=" depthAt=dist(p);"; }
        else { out+=" if(any(prior!=p)){depthAt=dist(p);}"; }
        out+=" prior=p;let gap=s.z-depthAt;\n  coverage=max(coverage,smoothstep(.013,.032,gap)*(1.-smoothstep(.08,.15,gap)));\n }\n";
        if j==3 {out+=" if(coverage==1.){return 1.-.84*coverage;}\n";}
    }
    out+=" return 1.-.84*coverage;\n}";
    Some(out)
}

const SUN:&str="@compute @workgroup_size(8,8) fn sunlight(@builtin(global_invocation_id) id:vec3u){";
const FADE:&str="workgroupBarrier();\n if(atomicLoad(&seenActor)!=0u){sunForPixel(id);}";
const CIRCLE:&str=r#"
var<workgroup> depthCircle:array<vec2f,8>;
fn depthAngles(id:vec3u){
 if((id.y&7u)==0u){
  let j=id.x&7u;
  let a=f32(j)*.785398+.396;
  depthCircle[j]=vec2f(cos(a),sin(a));
 }
}
"#;

// sun_samples can already have expanded this array. Otherwise use its
// original offsets and expose four independent depth reads at a time.
fn fixed_ring(fixed:&str)->Option<String> {
    let (head,body)=fixed.split_once(" for(var i=0u;i<8u;i++){\n  let step=array<vec2i,8>(")?;
    let (steps,body)=body.split_once(")[i];")?;
    let steps:Vec<_>=steps.split("vec2i(").skip(1).map(|p|p.trim_end_matches(',')).collect();
    if steps.len()!=8 || !steps.iter().all(|p|p.ends_with(')')) {return None;}
    let tap=body.trim().strip_prefix("let s=p+step;")?.strip_suffix('}')?;
    if tap.matches("dist(s)").count()!=1 {return None;}
    let mut out=head.to_owned();
    for group in steps.chunks_exact(4) {
        out+=" {\n";
        for (i,step) in group.iter().enumerate() {
            out+=&format!("  let fp{i}=p+vec2i({step};let fz{i}=dist(fp{i});\n");
        }
        for i in 0..4 {
            let term=tap.replace("dist(s)",&format!("fz{i}"));
            out+=&format!("  {{let s=fp{i};{term}}}\n");
        }
        out+=" }\n";
    }
    Some(out)
}

// Share the eight original GPU sin/cos evaluations across a tile.
// If point_bins already set up these values, use that table directly.
fn rings(text:&mut String) {
    let Some((a,b))=block(text,"fn contact(") else {return};
    let raw=text[a..b].replace("\r\n","\n");
    let Some((fixed,rest))=raw.split_once(" for(var j=0u;j<8u;j++){") else{return};
    let Some((ring,end))=rest.split_once("\n }\n return max(.23,exp(-.235*occ));") else{return};
    if end.trim()!="}" || !fixed.contains("var occ=0.;")
        || !fixed.contains("occ+=max(0.,dot(n,delta)*inverseSqrt(dd+.00001)-.08)*max(0.,1.-dd*2.7);")
        || !ring.contains("occ+=.86*max(0.,dot(n,delta)*inverseSqrt(d2+.00001)-.045)*saturate(1.-d2*3.);")
        || !ring.contains("clamp(311./z,5.,51.)") { return; }
    let shared=ring.contains("pointCircle[j]") && text.contains("var<workgroup> pointCircle:");
    let fade=text.contains("fn sunForPixel(");
    if !shared && (text.matches(SUN).count()!=1 || text.matches("contact(").count()!=2
        || !ring.contains("let a=f32(j)*.785398+.396;") || !ring.contains("vec2f(cos(a),sin(a))")
        || (fade && (text.matches(FADE).count()!=1 || text.matches("sunForPixel(").count()!=3
            || !text.contains("@compute @workgroup_size(8,8) fn fadeSun(")))) {return;}
    let ring=ring.replace("let a=f32(j)*.785398+.396;","")
        .replace("vec2f(cos(a),sin(a))","depthCircle[j]").replace("clamp(311./z,5.,51.)","depthRadius");
    // At 6.3, exp(-.235*occ) < .228. Every remaining term is >= 0.
    let mut out=fixed_ring(fixed).unwrap_or_else(||fixed.to_owned());
    out+=" if(occ>=6.3){return .23;}\n let depthRadius=clamp(311./z,5.,51.);\n";
    for j in 0..8 {
        out+=&format!(" {{let j={j}u;{ring}\n }}\n");
    }
    out+=" return max(.23,exp(-.235*occ));\n}";
    text.replace_range(a..b,&out);
    if !shared {
        *text=text.replacen(SUN,&format!("{SUN}\n depthAngles(id);workgroupBarrier();"),1);
        if fade { *text=text.replacen(FADE,&format!("depthAngles(id);\n {FADE}"),1); }
        text.push_str(CIRCLE);
    }
}
