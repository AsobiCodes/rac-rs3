// Each 16x16 group owns 32x32 output tiles of one cascade. The outer
// ring of its 34x34 raw tiles belongs to the neighbouring groups.
@group(0) @binding(0) var shadow: texture_depth_2d_array;
@group(0) @binding(1) var nearest: sampler;
@group(0) @binding(2) var ranges: texture_storage_2d_array<rg32float, write>;

// Use (min, -max) so the same componentwise min joins either axis.
var<workgroup> rawDepth: array<vec2f,1156>;

fn tileRange(tile: vec2i, layer: i32, dims: vec2f) -> vec2f {
    // The map is 2048 square, mip zero only. The four common corners
    // are exact binary fractions at the centres of four disjoint 2x2
    // footprints. Gather returns all four source depths without blending.
    let o = vec2f(tile * 4);
    let a = textureGather(shadow, nearest, (o + vec2f(1.,1.)) / dims, layer);
    let b = textureGather(shadow, nearest, (o + vec2f(3.,1.)) / dims, layer);
    let c = textureGather(shadow, nearest, (o + vec2f(1.,3.)) / dims, layer);
    let d = textureGather(shadow, nearest, (o + vec2f(3.,3.)) / dims, layer);
    let lo = min(min(a,b),min(c,d));
    let hi = max(max(a,b),max(c,d));
    return vec2f(min(min(lo.x,lo.y),min(lo.z,lo.w)),
                -max(max(hi.x,hi.y),max(hi.z,hi.w)));
}

// xy covers columns 0..2, zw covers columns 1..3 of this row.
fn tileRow(i: u32) -> vec4f {
    let middle = min(rawDepth[i+1u],rawDepth[i+2u]);
    return vec4f(min(rawDepth[i],middle),min(middle,rawDepth[i+3u]));
}

fn putRange(p: vec2i, layer: i32, v: vec2f) {
    textureStore(ranges,p,layer,vec4f(v.x,-v.y,0.,0.));
}

@compute @workgroup_size(16,16,1)
fn cs_tile_join(@builtin(workgroup_id) group: vec3u,
                @builtin(local_invocation_id) localId: vec3u,
                @builtin(local_invocation_index) lane: u32) {
    let origin = vec2i(group.xy) * 32;
    let layer = i32(group.z);
    let last = vec2i(textureDimensions(ranges)) - vec2i(1);
    let dims = vec2f(textureDimensions(shadow));
    // Clamp the tile coordinate before the gather, matching cs_grow at
    // the outer map edge. At reduced quality the cleared remainder of the
    // full depth image participates in the reduction just as in cs_raw.
    for (var i = lane; i < 1156u; i += 256u) {
        let tile = origin + vec2i(i32(i%34u),i32(i/34u)) - vec2i(1);
        rawDepth[i] = tileRange(clamp(tile,vec2i(0),last),layer,dims);
    }
    workgroupBarrier();

    // Each lane reads four rows of four raw tiles. Adjacent outputs
    // share both middle rows and both middle columns of their 3x3.
    let at = localId.xy * 2u;
    let p = origin + vec2i(at);
    let i = at.y*34u + at.x;
    let middle = min(tileRow(i+34u),tileRow(i+68u));
    let top = min(tileRow(i),middle);
    let bottom = min(middle,tileRow(i+102u));
    putRange(p,layer,top.xy);
    putRange(p+vec2i(1,0),layer,top.zw);
    putRange(p+vec2i(0,1),layer,bottom.xy);
    putRange(p+vec2i(1,1),layer,bottom.zw);
}
