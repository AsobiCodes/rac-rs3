// Appended to the exact visibility module. No material pages or alpha samples.
// The as-yet unused gloss image holds the per-pixel OLD receiver limit.
@group(0) @binding(17) var scratch:texture_2d<f32>;
struct SetVertex {
 @builtin(position) clip:vec4f,
 @location(0) bc:vec2f,
 @location(1) @interpolate(flat) primitive:u32,
 @location(2) worldPos:vec3f,
}
@vertex fn set_vertex(@location(0) pos:vec3f,@builtin(vertex_index) n:u32,
 @builtin(instance_index) base:u32)->SetVertex{
 let x=pos-eye();let z=dot(x,cam.f.xyz);
 let xy=vec2f(dot(x,cam.r.xyz)/cam.r.w,dot(x,cam.u.xyz)/cam.u.w)+cam.now.yz*vec2f(2.,-2.)/wh*z;
 let bc=array<vec2f,3>(vec2f(0.),vec2f(1.,0.),vec2f(0.,1.))[n%3u];
 return SetVertex(vec4f(xy,cam.params[7].w+cam.params[10].w*z,z),bc,base+n/3u,pos);
}
@fragment fn set_pixel(v:SetVertex)->Winner{
 // Preserve gb.y for the post pass's cross-pixel normal comparisons.
 let n=normalize(cross(dpdx(v.worldPos),dpdy(v.worldPos))+vec3f(0.,0.,1.e-12));
 let p=vec2i(v.clip.xy);
 let t=length(dir(p))/v.clip.w;
 let limit=vec3u(textureLoad(scratch,p,0).xyz);
 let farT=bitcast<f32>(limit.x|(limit.y<<11u)|(limit.z<<22u));
 if(t<.453 || t>=farT){discard;}
 let off=v.worldPos-cam.params[7].xyz;
 let xy=vec2f(dot(off,cam.params[8].xyz)/cam.params[8].w,-dot(off,cam.params[9].xyz)/cam.params[9].w);
 let prev=(xy/max(.1,dot(off,cam.params[10].xyz))+1.)*.5*wh;
 let motion=select(vec2f(0.),prev-v.clip.xy+cam.now.yz,cam.prev.w>.5);
 // Page zero stays in bounds. All-ones payload is unreachable for
 // ordinary rho <= 7936 and for moving_solid's bounded codebook.
 let normalWord=pack4x8snorm(vec4f(n,0.));
 return Winner(vec4u(pack2x16unorm(v.bc),normalWord,v.primitive,0xfffff000u),motion);
}
// Finish primary coverage before ordered water, greenery and glass touch lit.
@vertex fn set_cover(@builtin(vertex_index) n:u32)->@builtin(position) vec4f{
 return vec4f(f32(n&1u)*4.-1.,f32(n&2u)*2.-1.,0.,1.);
}
@fragment fn set_blend(@builtin(position) pixel:vec4f)->@location(0) vec4f{
 let front=textureLoad(scratch,vec2i(pixel.xy),0);
 if(front.w>=0.){discard;}
 return vec4f(front.rgb*(-front.w),-front.w);
}
