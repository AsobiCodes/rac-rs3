struct Lens { view:vec4f, light:vec4f }
@group(0) @binding(0) var<uniform> cam:Lens;
@group(0) @binding(1) var maps:texture_2d_array<f32>;
@group(0) @binding(2) var filt:sampler;
struct Model {
    @builtin(position) clip:vec4f,
    @location(0) normal:vec3f,
    @location(1) tint:vec3f,
    @location(2) uv:vec2f,
    @location(3) @interpolate(flat) layer:u32,
    @location(4) point:vec3f
}
fn spin(v:vec3f)->vec3f{
    let a=cam.view.x;
    let h=cam.view.y;
    let x=cos(a)*v.x+sin(a)*v.y;
    let y=-sin(a)*v.x+cos(a)*v.y;
    return vec3f(x,cos(h)*v.z+sin(h)*y,cos(h)*y-sin(h)*v.z);
}
@vertex fn vertex(@location(0) p:vec3f,@location(1) n:vec4f,@location(2) tint:vec4u,@location(3) uv:vec2f)->Model{
    let view=spin(p);
    return Model(vec4f(view.xy*cam.view.z,0.5+0.46*view.z,1.),spin(n.xyz),vec3f(tint.xyz)/128.,uv,tint.w,view);
}
@fragment fn shade(m:Model)->@location(0) vec4f{
    let tex=textureSampleLevel(maps,filt,m.uv,i32(m.layer),0.);
    let flat=normalize(cross(dpdx(m.point),dpdy(m.point)));
    if tex.a<0.24 {discard;}
    let n=normalize(select(m.normal,flat,cam.view.w<0.5 || dot(m.normal,m.normal)<0.001));
    let eye=vec3f(0.,0.,-1.);
    let normal=select(n,-n,n.z>0.);
    let albedo=tex.rgb*m.tint;
    if cam.view.w<0.5{return vec4f(albedo*(0.62+0.53*saturate(dot(normal,normalize(vec3f(-0.4,0.8,-0.6))))),1.);}
    let key=normalize(cam.light.xyz);
    let diffuse=saturate(dot(normal,key));
    let side=saturate(dot(normal,normalize(vec3f(0.7,0.36,-0.25))));
    let metal=pow(saturate(dot(normal,normalize(key+eye))),20.);
    let edge=pow(1.-saturate(-normal.z),3.);
    let glow=smoothstep(0.6,1.,max(albedo.r,albedo.b));
    let reflection=vec3f(0.36,0.72,1.)*(0.115*side+0.20*edge)+vec3f(1.,0.93,0.80)*metal*0.16;
    let rgb=albedo*(0.71+diffuse*0.57+glow*0.12)+reflection;
    return vec4f(rgb,1.);
}