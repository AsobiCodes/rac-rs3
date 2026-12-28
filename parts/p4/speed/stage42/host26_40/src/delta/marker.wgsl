// Exactly the moving_cut surface test. A rejected or occluded triangle
// leaves all three outputs and the existing depth untouched.
struct LateWinner {
 @location(0) packed:vec4u,
 @location(1) velocity:vec2f,
 @location(2) changed:f32,
}
@fragment fn moving_late(v:Out)->LateWinner{
 let dx=dpdx(v.uv);let dy=dpdy(v.uv);
 let w=moving_pixel(v);
 if(tagged(v.slot,67108864u) && textureSampleGrad(med,linear,v.uv,i32(pages[v.slot].info.y),dx,dy).a<.5){discard;}
 return LateWinner(w.packed,w.velocity,1.);
}
