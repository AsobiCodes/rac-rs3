//! Combat lights: process both mask words with one cursor. A point light
//! needs neither of the closest-point solves used by an elongated emitter.
//! Preserve the original per-receiver accumulation and fill compression.
use super::geology::tuned;

pub(super) fn adapt(_d: &wgpu::Device, text: &mut String) {
    if tuned("flash_work", 0.) <= 0.5 || text.contains("fn e28row(")
        || std::env::var_os("RAC_E28_TAP").is_some()
        || std::env::var_os("RAC_WGSL_DIR").is_some()
    {
        return;
    }
    let Some(a) = text.find("fn flashes(") else { return };
    let Some(b) = text[a..].find("\n}").map(|n| a+n) else { return };
    if let Some(new) = rewrite(&text[a..b]) {
        text.replace_range(a..b, &new);
    }
}

fn rewrite(body: &str) -> Option<String> {
    let (head, rest) = body.split_once(" for(var side=0u;side<2u;side++){")?;
    let (old, tail) = rest.split_once("  let landed=incident*")?;
    let (sum, finish) = tail.split_once("\n  }\n }\n let fillPeak=")?;
    // The area recipe gives a separate lobe to strips. It must keep its
    // original code. Preserve either original spill expression verbatim.
    let world = head.starts_with("fn flashes(worldReceiver:bool,");
    let response = if world {
        "(diffuse*(1.+spill)+f0*highlight*(.69+1.31*m.z));"
    } else {
        "(diffuse+f0*highlight*(.69+1.31*m.z));"
    };
    if !(world || head.starts_with("fn flashes(p:vec2i,"))
        || !head.contains("var fillLight=vec3f(0.);")
        || !sum.starts_with(response)
        || !sum.ends_with("if(sourceSpan.w<0.){fill+=landed;fillLight+=incident*saturate((dot(n,l)+wrap)/(1.+wrap));}else{result+=landed;}")
        || !finish.contains("return result+fill*(fillHeld/max(.0001,fillPeak));")
        || old.contains("var strips=") || old.contains("padN")
    {
        return None;
    }
    let bits = if old.contains("var mask=masks[side];") { "masks" }
        else if old.contains("var mask=select(receiverBits.x,receiverBits.y,side!=0u);") { "receiverBits" }
        else { return None };
    for anchor in [
        "let i=3u*(side*32u+firstTrailingBit(mask));mask&=mask-1u;",
        "let sourceSpan=cam.flash[i+2u];let seg=vec4f(sourceSpan.xyz,abs(sourceSpan.w));",
        "let t=clamp(-dot(delta,seg.xyz)/max(.000001,dot(seg.xyz,seg.xyz)),-1.,1.);",
        "let cutoff=1.-d2/(src.w*src.w);",
        "let incident=dye.rgb*(dye.w*cutoff*cutoff/(d2+seg.w*seg.w));",
        "if(max(incident.r,max(incident.g,incident.b))<.00012){continue;}",
        "if(fxBlocked(pos,n,w,seg.w)){continue;}",
        "let f0=mix(vec3f(.04),pigment,m.y);",
        "let gloss=pow(saturate(dot(n,normalize(v+l+vec3f(.000001)))),mix(49.,3.,max(m.x,wrap)));",
        "let diffuse=pigment*(1.-m.y)*saturate((dot(n,l)+wrap)/(1.+wrap));",
        "let at=clamp((vr*dot(delta,reflected)-dot(delta,seg.xyz))/max(.00001,dot(seg.xyz,seg.xyz)-vr*vr),-1.,1.);",
        "highlight=max(highlight,response*response*saturate((dot(n,point)+seg.w)*inverseSqrt(dot(point,point)+seg.w*seg.w)));",
    ] {
        if old.matches(anchor).count()!=1 {return None;}
    }
    let spill = if world {
        if !old.contains("let spill=select(0.,cam.policy.w,worldReceiver && all(seg.xyz==vec3f(0.)));") {
            return None;
        }
        "let spill=select(0.,cam.policy.w,worldReceiver && isPoint);"
    } else { "" };
    let sum = sum.replace("saturate((dot(n,l)+wrap)/(1.+wrap))", "lambert");
    Some(format!("{head} let workBits={bits};\n{WORK}\n  {spill}\n  let landed=incident*{sum}\n }}\n let fillPeak={finish}"))
}

// For |t| <= 1, each coordinate of delta + t*seg has magnitude at
// least max(0,abs(delta)-abs(seg)). Leave slack for f32 subtraction,
// multiplication and the original squared-distance cutoff. Always run
// the original cutoff for borderline cases and very small radii.
const WORK: &str = r#" if((workBits.x|workBits.y)==0u){return vec3f(0.);}
 let f0=mix(vec3f(.04),pigment,m.y);
 let matte=pigment*(1.-m.y);
 let reflected=reflect(-v,n);
 var bits=workBits.x;var upper=workBits.y;var baseIndex=0u;
 loop {
  if(bits==0u){
   if(upper==0u){break;}
   bits=upper;upper=0u;baseIndex=32u;
  }
  let i=3u*(baseIndex+firstTrailingBit(bits));bits&=bits-1u;
  let src=cam.flash[i];let sourceSpan=cam.flash[i+2u];
  let seg=vec4f(sourceSpan.xyz,abs(sourceSpan.w));
  let delta=src.xyz-pos;
  let isPoint=all(seg.xyz==vec3f(0.));
  var w=delta;
  if(!isPoint){
   let gap=max(vec3f(0.),abs(delta)-abs(seg.xyz));
   let limit=src.w*1.001+.001;
   if(src.w>1.e-8 && dot(gap,gap)>limit*limit){continue;}
   let t=clamp(-dot(delta,seg.xyz)/max(.000001,dot(seg.xyz,seg.xyz)),-1.,1.);
   w=delta+t*seg.xyz;
  }
  let d2=dot(w,w);
  let cutoff=1.-d2/(src.w*src.w);
  if(cutoff<=0.){continue;}
  let l=w*inverseSqrt(max(1.e-7,d2));
  let cosine=dot(n,l);let nl=saturate(cosine);
  let wrap=clamp(seg.w*inverseSqrt(d2+seg.w*seg.w),0.,1.);
  var point=delta;
  if(actor && !isPoint){
   let vr=dot(seg.xyz,reflected);
   let at=clamp((vr*dot(delta,reflected)-dot(delta,seg.xyz))/max(.00001,dot(seg.xyz,seg.xyz)-vr*vr),-1.,1.);
   point=delta+at*seg.xyz;
  }
  // A back-facing actor can still see the far end of a luminous strip.
  // Test the actual specular point before ruling out its blocker query.
  if(cosine+wrap<=0. && (!actor || dot(n,point)+seg.w<=0.)){continue;}
  let dye=cam.flash[i+1u];
  let incident=dye.rgb*(dye.w*cutoff*cutoff/(d2+seg.w*seg.w));
  if(sourceSpan.w>0.){
   if(max(incident.r,max(incident.g,incident.b))<.00012){continue;}
   if(fxBlocked(pos,n,w,seg.w)){continue;}
  }
  let lambert=saturate((cosine+wrap)/(1.+wrap));
  let diffuse=matte*lambert;
  var highlight=0.;
  if(nl>0.){
   let gloss=pow(saturate(dot(n,normalize(v+l+vec3f(.000001)))),mix(49.,3.,max(m.x,wrap)));
   highlight=gloss*nl;
  }
  if(actor){
   let miss=point-reflected*max(0.,dot(point,reflected));
   let width=seg.w*seg.w+m.x*m.x*dot(point,point);
   let response=width/max(1.e-7,width+dot(miss,miss));
   highlight=max(highlight,response*response*saturate((dot(n,point)+seg.w)*inverseSqrt(dot(point,point)+seg.w*seg.w)));
  }"#;
