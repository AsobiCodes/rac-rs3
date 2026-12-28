//! The second sunlight dispatch of the 127/128 fade exists only for
//! actorLight. All ordinary receivers have already consumed the first one.
//! Retain the full dispatch if foliage or a different pass can read it.
use super::*;

pub(super) fn enabled(raster: bool, split: bool) -> bool {
    !raster && !split && std::env::var_os("RAC_E28_TAP").is_none()
        && crate::programs::geology::tuned("fade_sun", 0.) > 0.5
}

pub(super) fn shader(source: &mut String) {
    // The full entry and fade entry call the same body, at the same pixel.
    // Shade only tiles intersecting an actor, with one pixel of padding for
    // sunEdge's 3x3 neighbourhood. The contact calculation only reads depth.
    const HEAD: &str = "@compute @workgroup_size(8,8) fn sunlight(@builtin(global_invocation_id) id:vec3u){";
    assert_eq!(source.matches(HEAD).count(), 1);
    *source = source.replacen(HEAD, "fn sunForPixel(id:vec3u){", 1);
    source.push_str(r#"
@compute @workgroup_size(8,8) fn sunlight(@builtin(global_invocation_id) id:vec3u){
 sunForPixel(id);
}
var<workgroup> seenActor:atomic<u32>;
@compute @workgroup_size(8,8) fn fadeSun(@builtin(global_invocation_id) id:vec3u,
    @builtin(workgroup_id) group:vec3u, @builtin(local_invocation_index) lane:u32){
 let top=vec2i(group.xy)*8-vec2i(1);
 let edge=vec2i(textureDimensions(gb))-1;
 for(var j=lane;j<100u;j+=64u){
  let q=clamp(top+vec2i(i32(j%10u),i32(j/10u)),vec2i(0),edge);
  if(tagged(textureLoad(gb,q,0).w&4095u,128u)){atomicStore(&seenActor,1u);}
 }
 workgroupBarrier();
 if(atomicLoad(&seenActor)!=0u){sunForPixel(id);}
}
"#);
}

pub(super) fn job(d:&Device, light:&ShaderModule, frame:&Buffer, depth:&TextureView,
    gb:&TextureView, lamps:&Buffer, tlas:&Tlas, sun:&TextureView) -> ComputeJob {
    use BindingResource::TextureView as V;
    if crate::programs::geology::tuned("winner_report",0.) > 0.5 {
        eprintln!("winner: actor tiles with one-pixel sun border");
    }
    cp(d,light,"fadeSun",vec![(0,frame.as_entire_binding()),(1,V(depth)),(2,V(gb)),
        (3,lamps.as_entire_binding()),(4,tlas.as_binding()),(5,V(sun))])
}
