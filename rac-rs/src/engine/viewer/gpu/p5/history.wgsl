// Turn the previous main-view depth into farthest-covered 16x16 tiles.
// An uncovered sample or partial tile cannot certify an occlusion.
@group(0) @binding(0) var last_depth:texture_depth_multisampled_2d;
@group(0) @binding(1) var<storage,read_write> history:array<f32>;
var<workgroup> zmax:array<f32,64>;
@compute @workgroup_size(8,8)
fn history_main(@builtin(global_invocation_id) tid:vec3u,@builtin(local_invocation_index) lane:u32,@builtin(workgroup_id) tile:vec3u){
    let wh=textureDimensions(last_depth);
    var z=0.;
    for(var t=0u;t<4u;t++){
        let at=tid.xy*2u+vec2u(t&1u,t>>1u);
        if(any(at>=wh)){z=1.;continue;}
        for(var s=0u;s<textureNumSamples(last_depth);s++){
            z=max(z,textureLoad(last_depth,vec2i(at),i32(s)));
        }
    }
    zmax[lane]=z;
    workgroupBarrier();
    for(var k=32u;k>0u;k>>=1u){
        if(lane<k){zmax[lane]=max(zmax[lane],zmax[lane+k]);}
        workgroupBarrier();
    }
    if(lane==0u){history[tile.y*160u+tile.x]=zmax[0];}
}
