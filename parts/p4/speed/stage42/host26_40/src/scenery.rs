//! Both visibility modes share the Studio material and reflection functions.
use std::borrow::Cow;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

static TAXIS: AtomicBool = AtomicBool::new(false);
static ROCKS: AtomicBool = AtomicBool::new(false);
/// Before a renderer is made: far rocks of ours inside the level's caves and rooms (`l03_indoors`), as before. The original has none there.
pub fn set_rocks(on: bool) { ROCKS.store(on, Relaxed); }
/// Before a renderer is made: painted taxis on rings in the sky of the towns. The game has none there, only its own solid ships, and ours were
/// see-through ovals beside them: off unless asked for.
pub fn set_taxis(on: bool) { TAXIS.store(on, Relaxed); }

pub(super) fn apply(mut code: Cow<'static,str>, level: u8, raster: bool) -> Cow<'static,str> {
    let gloss = code.contains("fn gloss(");
    let resolve = code.contains("var r=textureLoad(gloss,p,0);");
    if !gloss && !resolve { return code; }
    let text = code.to_mut();
    let splice = |s:&mut String, from:&str, to:&str| {
        assert_eq!(s.matches(from).count(),1,"scenery contract: {from}");
        *s=s.replacen(from,to,1);
    };
    if gloss {
        if raster {
            splice(text,"let p=vec2i(id.xy);let z=dist(p);let d=dir(p);let pos=eye()+d*z;",
                "let p=vec2i(id.xy);let z=dist(p);let d=dir(p);let pos=eye()+d*z;l04_limit(p,d,z);");
        }
        splice(text,"let k=textureLoad(lit,p,0).w;",r#"let k=textureLoad(lit,p,0).w;
 var front=l03_primary(p,k);
 if(front.w>=0. && k>=0. && textureLoad(depth,p,0)>0.){
    let delta=dir(p)*dist(p);
    let farPlane=length(delta);
    if(farPlane>=29.){
      let scene=textureLoad(lit,p,0).rgb;
      let ray=delta/farPlane;
      let traffic=l03_ct_commute(ray,farPlane,scene);
      if(any(traffic!=scene)){front=vec4f(traffic,-1.);}
    }
 }
 if(front.w<0.){textureStore(reflected,p,front);return;}"#);
        splice(text,"let b=attr[h.primitive_index];let hn=oct(b.w);let point=origin+r*h.t;",r#"let b=attr[h.primitive_index];let hn=oct(b.w);let point=origin+r*h.t;
  if((b.w&3584u)==3072u){
   let reflectedSet=l03_dv_reflection(point,-r,h.t,b,h.barycentrics);
   textureStore(reflected,p,vec4f(reflectedSet*.62*k,k));
   return;
  }"#);
        text.push_str(&format!("\nconst l03_level={level}.0;\nconst l03_taxis={};\nconst l03_rocks_indoors={};\n", TAXIS.load(Relaxed), ROCKS.load(Relaxed)));
        let override_text=std::env::var_os("RAC_WGSL_DIR").and_then(|d|std::fs::read_to_string(std::path::Path::new(&d).join("scenery.wgsl")).ok()); let shared=override_text.as_deref().unwrap_or(include_str!("../scenery.wgsl"));
        if raster {
            splice(text,"l03_primary(p,k)","l04_primary(p)");
            text.push_str(shared.split_once("// The host already has the static room").unwrap().0);
            text.push_str(include_str!("../set_hits.wgsl"));
        } else {
            text.push_str(shared);
        }
    }
    if resolve {
        // Negative w in the gloss image marks a primary hit. The unrelated
        // water convention uses the lit image. Never spread a primary into
        // the roughness filter or apply receiver fog to it a second time.
        splice(text,"var r=textureLoad(gloss,p,0);",r#"let front=textureLoad(gloss,p,0);
 var r=select(front,vec4f(0.),front.w<0.);"#);
        splice(text,"r+=textureLoad(gloss,s,0)*",r#"let adjacent=textureLoad(gloss,s,0);
   r+=select(adjacent,vec4f(0.),adjacent.w<0.)*"#);
        splice(text,"if(c.w<0.){hdr=c.rgb+glow;}",r#"if(c.w<0.){hdr=c.rgb+glow;}
 if(front.w<0.){hdr=c.rgb+glow;}"#);
        if raster {

            // Only maps with a host response need this route. Keep the current
            // sample's metadata out of the temporal mix. History stores true Z.
            if matches!(level,2|4|16) {
                splice(text,"textureStore(hdrOut,p,vec4f(max(vec3f(0.),hdr-glow),1.));",r#"let setWeight=select(0.,-front.w,front.w<0. && c.w>=0.);
 textureStore(hdrOut,p,vec4f(max(vec3f(0.),hdr-glow),1.-setWeight));"#);
                splice(text,"vec4f(hdr,z)","vec4f(hdr,select(z,-setWeight,setWeight>0.))");
                splice(text,"vec3f(.061)),1.);","vec3f(.061)),1.+min(0.,c.w));");
            }
        }
    }
    code
}
