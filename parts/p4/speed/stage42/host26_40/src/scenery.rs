//! Both visibility modes share the Studio material and reflection functions.
use std::borrow::Cow;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

mod facade;
pub(super) use facade::facade_only;

impl crate::Renderer {
    pub fn set_primary_near(&mut self, words: [f32; 2]) {
        self.params[crate::frame_words::PRIMARY_NEAR.range()].copy_from_slice(&words);
    }
}

// The room BLAS is unchanged. Only the extra primary query can be proven
// empty this way. The regular scene and every reflection keep their rays.
pub(super) fn primary(text: &mut String) {
    if !text.contains("space:array<vec4f,6>") || text.contains("fn e28row(")
        || crate::programs::geology::tuned("primary_span",0.) < 0.5 { return; }
    let Some(at) = text.find("fn l03_primary(px:vec2i,k:f32)") else { return };
    let Some(end) = text[at..].find("\n}") else { return };
    let Some(anchor) = text[at..at+end].find("    if(farPlane<.48") else { return };
    if crate::programs::geology::tuned("primary_span",0.) >= 1.5 {
        // The current eye and jitter are part of the proof. Other programs
        // or a changed camera contract keep the unmodified query.
        if std::env::var_os("RAC_WGSL_DIR").is_some() || std::env::var_os("RAC_E28_TAP").is_some()
            || !text.contains("let q=(vec2f(p)+.5-cam.now.yz-wh*.5)*cam.r.w/1280.;")
            || !text.contains("return cam.f.xyz+cam.r.xyz*q.x-cam.u.xyz*q.y;")
            || !text.contains("fn eye()->vec3f{return cam.eye.xyz+cam.r.xyz*cam.now.x;}")
            || !text.contains("let reach=select(371.,572.,") {return;}
        text.insert_str(at+anchor, r#"    let cell=min(vec2u(3u,1u),vec2u((vec2f(px)+.5)*vec2f(4.,2.)/wh));
    let regions=u32(max(0.,-select(cam.space[5].z,cam.space[5].w,cell.y!=0u)));
    let nearest=(regions>>(cell.x*6u))&63u;
    if(nearest==63u || farPlane<10.*f32(nearest)){return vec4f(0.);}
"#);
        return;
    }
    text.insert_str(at + anchor, r#"    let octant=select(0u,1u,delta.x>=0.)|select(0u,2u,delta.y>=0.);
    let bins=u32(select(cam.space[5].z,cam.space[5].w,delta.z>=0.));
    let minimum=2.*f32((bins>>(6u*octant))&63u);
    if(farPlane<minimum){return vec4f(0.);}
"#);
}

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
