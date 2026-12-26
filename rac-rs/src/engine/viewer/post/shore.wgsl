// Projection helpers for using the same liquid ray and hit reconstruction
// in the composite, where we have eye and scaled camera axes instead of a VP.
fn project(point:vec3f)->vec3f {
    let v=point-p.cam[0].xyz;
    let x=p.cam[2].xyz;
    let y=p.cam[3].xyz;
    let z=dot(v,p.cam[1].xyz);
    let uv=vec2f(dot(v,x)/dot(x,x),-dot(v,y)/dot(y,y))*(.5/max(.0001,z))+.5;
    return vec3f(uv,z);
}
fn on_screen(v:vec3f)->bool {
    return v.z>p.proj.z && all(v.xy>=vec2f(0.)) && all(v.xy<vec2f(1.));
}
fn scene_z(uv:vec2f)->f32 {
    let cell=clamp(vec2i(uv*p.size.xy),vec2i(0),vec2i(p.size.xy)-vec2i(1));
    return linear_depth(textureLoad(depth_ms,cell,0));
}
fn wpos_at(cell:vec2i)->vec4f {
    if(p.gi.w<.5){return vec4f(0.);}
    return textureLoad(wpos_in,cell,0);
}
fn shore_trace(point:vec3f,ray:vec3f,foot:f32)->vec4f {
    if(ray.z<=0.){return vec4f(0.);}
    return liq_trace(point+vec3f(0.,0.,.035),ray,.109+.16*smoothstep(.04,1.3,foot));
}
