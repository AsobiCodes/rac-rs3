//! Diagnostic counts are fragments, never whole draw losses. Keep the
//! indirect-count buffer separate from writable fragment storage.
use std::borrow::Cow;
pub(super) fn audit()->bool {
    std::env::var("RAC_GF_LEDGER").as_deref()==Ok("1")
}
pub(super) fn visibility(code:Cow<'static,str>)->Cow<'static,str>{
    let repair=std::env::var("RAC_GF_RESIDUAL").as_deref()==Ok("1");
    if !repair && !audit(){return code;}
    let mut s=code.into_owned();
    if repair {
        // A draw needs a valid representation at any range. The packet
        // selects only complete authored tiers, checked during upload.
        s=s.replace("let pastRange=it.h.w!=300. && select(near>it.h.w,near*reach()>=-it.h.w,it.h.w<0.);","let pastRange=false;");
    }
    if audit() {
        s=s.replace("struct Item{","@group(0) @binding(21) var<storage,read_write> gf:array<atomic<u32>>;\nstruct Item{")
            .replace("if(fade<=noise){discard;}","if(fade<=noise){atomicAdd(&gf[0],1u);discard;}")
            .replace("if(rayQueryGetCommittedIntersection(&rq).kind!=0u){discard;}",
                "if(rayQueryGetCommittedIntersection(&rq).kind!=0u){atomicAdd(&gf[1],1u);discard;}")
            .replace("if(alpha<.36){discard;}","if(alpha>=.25 && alpha<.36 && v.slot<2048u){atomicAdd(&gf[4100u+v.slot],1u);}if(alpha<.36){atomicAdd(&gf[2],1u);if(v.slot<2048u){atomicAdd(&gf[4u+v.slot*2u],1u);}discard;}if(v.slot<2048u){atomicAdd(&gf[5u+v.slot*2u],1u);}")
            .replace("if(z+d<cam.params[7].w","if(pastRange){atomicAdd(&gf[3],1u);}\nif(z+d<cam.params[7].w");
    }
    if repair || std::env::var("RAC_GF_ALPHA_CONTROL").as_deref()==Ok("1"){
        s=s.replace("if(alpha<.36){","if(alpha<.25){");
    }
    Cow::Owned(s)
}
