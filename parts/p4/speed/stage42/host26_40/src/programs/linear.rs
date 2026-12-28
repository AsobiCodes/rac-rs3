//! A separate resolve entry for a frame with linearAA. The subsequent
//! filter overwrites the entire HDR view. Preserve the regular pipeline
//! for captures, raster scenery, and any change to a different AA mode.
use super::super::{ComputeJob,Device,ShaderModule,Res,cp,compute,CommandEncoder,extent};
use super::geology::tuned;

pub(crate) fn enabled(raster:bool)->bool {
    !raster && tuned("linear_pass",0.)>0.5 && tuned("accept",0.)<=0.5
        && ["RAC_WGSL_DIR","RAC_E28_TAP","RAC_R10_TAP"].iter().all(|n|std::env::var_os(n).is_none())
}

pub(super) fn adapt(text:&mut String,raster:bool) {
    if !enabled(raster) {return;}
    // The host owns post.wgsl. All optional filtering that shares this
    // entry was already installed before we specialize it. Both branches
    // consume actual depth, fog, reflections, tags, and the same weights.
    const HEAD:&str="@compute @workgroup_size(8,8)fn resolve(";
    let start=text.find(HEAD).expect("linear resolve entry");
    let end=start+text[start..].find("if(cam.f.w==0.){return;}").expect("linear resolve end");
    let mut body=text[start..end].replacen(HEAD,"@compute @workgroup_size(8,8)fn resolveLinear(",1);
    let glow=body.find("var glow=vec3f(0.);if(cam.f.w>0.&&cam.policy.z<.5)").expect("linear glow");
    let stop=glow+body[glow..].find("if(tagged(slot,2u)){").expect("linear edge");
    body.replace_range(glow..stop,"let glow=vec3f(0.);\n ");
    // M66 already gates each temporary store. With either recipe, omit
    // that store and leave both early and final writes to output intact.
    for term in ["direct","hdr-glow"] {
        let write=format!("textureStore(hdrOut,p,vec4f(max(vec3f(0.),{term}),1.));");
        body=body.replace(&format!("if(!(cam.f.w!=0. && cam.policy.z>.5)){{{write}}}"),"")
            .replace(&write,"");
    }
    body=body.replace("if(cam.f.w==0. || cam.policy.z>.5){","{")
        .replace("if(cam.f.w!=0.){textureStore(output,p,vec4f(direct,z));}","textureStore(output,p,vec4f(direct,z));")
        .replace("if(cam.f.w!=0. && cam.policy.z>.5 && front.w<0.)","if(front.w<0.)");
    assert!(!body.contains("hdrOut") && !body.contains("textureSample") && !body.contains("film["));
    text.push('\n');
    text.push_str(&body);
    text.push_str("textureStore(output,p,vec4f(hdr,z));\n}\n");
}

pub(crate) struct Jobs {
    base:ComputeJob,
    fast:Option<ComputeJob>,
}
impl Jobs {
    pub(crate) fn new(d:&Device, shader:&ShaderModule, bindings:Vec<(u32,Res<'_>)>,raster:bool)->Self {
        let fast=enabled(raster).then(||{
            let small=bindings.iter().filter(|(i,_)|!matches!(*i,5|13|15|16)).cloned().collect();
            cp(d,shader,"resolveLinear",small)
        });
        Self {base:cp(d,shader,"resolve",bindings),fast}
    }
    pub(crate) fn record(&self,e:&mut CommandEncoder,linear:bool) {
        let (w,h)=extent::groups(8);
        let job=if linear {self.fast.as_ref().unwrap_or(&self.base)}else{&self.base};
        compute(e,job,w,h);
    }
}
