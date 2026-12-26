// Original distant assemblies are in world space with the identity transform.
// Slot is supplied by firstInstance. Do not fetch a skinning pose or history.
@vertex fn distant(@location(0) pos:vec3f,@location(1) uv:vec2f,@location(2) n:vec3f,
                   @location(3) tint:vec4f,@builtin(instance_index) slot:u32)->Out{
 let x=pos-eye();let z=dot(x,cam.f.xyz);
 let xy=vec2f(dot(x,cam.r.xyz)/cam.r.w,dot(x,cam.u.xyz)/cam.u.w)+cam.now.yz*vec2f(2.,-2.)/wh*z;
 return Out(vec4f(xy,cam.params[7].w+cam.params[10].w*z,z),uv,n,tint.rgb,slot,x,vec3f(0.,0.,tint.a),pos,0.);
}
@fragment fn distant_surface(v:Out)->Winner{
 let page=pages[v.slot].info;let layer=i32(page.y);
 let dx=dpdx(v.uv);let dy=dpdy(v.uv);
 let enc=encode(v);
 var alpha=1.;
 switch u32(page.x){
 case 0u:{alpha=textureSampleGrad(small,linear,v.uv,layer,dx,dy).a;}
 case 1u:{alpha=textureSampleGrad(med,linear,v.uv,layer,dx,dy).a;}
 default:{alpha=textureSampleGrad(big,linear,v.uv,layer,dx,dy).a;}
 }
 if(alpha*v.delta.z<.25){discard;}
 return enc;
}
