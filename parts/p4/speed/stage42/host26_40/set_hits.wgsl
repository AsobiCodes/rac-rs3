// sunlight sees the original receiver, before the late opaque draw. Split
// an f32 into exact integers for the transient RGBA16F gloss attachment.
fn l04_limit(p:vec2i,d:vec3f,z:f32){
 let farPlane=length(d*z);
 let reach=select(371.,572.,l03_level==16. || l03_level==26. || l03_level==44. || l03_level==54.);
 let eligible=textureLoad(depth,p,0)>0. && farPlane>=.48 &&
    !(farPlane<=10. && tagged(textureLoad(gb,p,0).w&4095u,128u));
 let limit=min(reach,farPlane-(.00048+.0031*smoothstep(19.,189.,farPlane)));
 let bits=bitcast<u32>(select(0.,limit,eligible));
 textureStore(reflected,p,vec4f(vec3f(vec3u(bits&2047u,(bits>>11u)&2047u,bits>>22u)),0.));
}
fn l04_primary(px:vec2i)->vec4f{
 let g=textureLoad(gb,px,0);
 if(g.w!=0xfffff000u){return vec4f(0.);}
 let delta=dir(px)*dist(px);
 let t=length(delta);
 let b=attr[g.z];
 let bc=unpack2x16unorm(g.x);
 let reach=select(371.,572.,l03_level==16. || l03_level==26. || l03_level==44. || l03_level==54.);
 l03_st_pixel=vec2f(px)+.5;
 let color=l03_dv_stands(eye()+delta,-normalize(delta),t,b,bc,l03_st_pixel);
 let gain=smoothstep(.45,1.3,t)*(1.-smoothstep(.71*reach,reach,t));
 return vec4f(color,-gain);
}
