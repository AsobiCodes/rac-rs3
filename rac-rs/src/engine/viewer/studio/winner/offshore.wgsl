
// The host resolves the sea on a terrain hit without moving the bed's depth.
// Use that same pack shader and the current packet depth, before forward actors.
@group(1) @binding(6) var offshore_z:texture_depth_2d;
@group(1) @binding(7) var<uniform> offshore_frame:array<vec4f,4>;

@vertex fn vs_offshore(@builtin(vertex_index) n:u32)->@builtin(position) vec4f {
    return vec4f(f32(n&1u)*4.-1.,f32(n&2u)*2.-1.,0.,1.);
}

@fragment @diagnostic(off, derivative_uniformity)
fn fs_offshore(@builtin(position) p:vec4f)->@location(0) vec4f {
    if(!st_active() || at_family()!=1u || !sh_offshore()){discard;}
    let screen=offshore_frame[3];
    let wh=vec2f(textureDimensions(offshore_z));
    let px=floor(p.xy*wh/screen.xy)+.5;
    let inverse=textureLoad(offshore_z,vec2i(px),0);
    if(inverse<=0.){discard;}
    let ndc=((px-screen.zw)/wh-.5)*vec2f(2.,-2.);
    let r=offshore_frame[0];
    let up=offshore_frame[1];
    let f=offshore_frame[2];
    let v=f.xyz+r.xyz*ndc.x+up.xyz*ndc.y;
    let z=r.w/(inverse*(1.-f.w)+f.w);
    if(u.eye.z+v.z*z>sh_height()+.196){discard;}
    let ocean=sh_ocean(st_axis(v),length(v)*z);
    if(ocean.w<=.001){discard;}
    return vec4f(sh_output(ocean.rgb),ocean.w);
}
