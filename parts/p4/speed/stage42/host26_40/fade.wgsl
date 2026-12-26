// The same camera prefix as the visibility and lighting passes.
struct Frame {
    eye:vec4f, r:vec4f, u:vec4f, f:vec4f, now:vec4f, prev:vec4f,
    params:array<vec4f,12>, tags:array<vec4u,512>
}
@group(0) @binding(0) var<uniform> cam:Frame;
@group(0) @binding(1) var gb:texture_2d<u32>;
@group(0) @binding(2) var previous:texture_2d<f32>;

@vertex fn vertex(@builtin(vertex_index) n:u32)->@builtin(position) vec4f {
    return vec4f(f32(n&1u)*4.-1.,f32(n&2u)*2.-1.,0.,1.);
}

@fragment fn fragment(@builtin(position) p:vec4f)->@location(0) vec4f {
    let at=vec2i(p.xy);
    let slot=textureLoad(gb,at,0).w&4095u;
    if((cam.tags[slot>>2u][slot&3u]&128u)==0u){discard;}
    // Nonfading actors reproduce their own colour. Reflection strength and
    // motion vectors stay with the foremost depth-writing sample.
    return textureLoad(previous,at,0);
}
