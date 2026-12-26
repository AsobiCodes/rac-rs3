
// film_light.rs. The game shades a body in its picture's own values: ambient + colour * cosine of two lights, times the picture.
fn filmFar(pos:vec3f)->bool{return cam.space[0].w>.5 && room[1026].w>=0. && probe(pos).x<0.;}
fn filmLive(pos:vec3f)->bool{return cam.space[1].w<3. && filmFar(pos);}
fn filmSide(c:vec4f,to:vec4f,n:vec3f)->vec3f{let q=dot(n,to.xyz);return c.rgb*max(q,-abs(c.w)*q);}
fn filmBody(n:vec3f,v:vec3f,ink:vec3f,finish:vec4f,glow:vec3f,contact:f32,tail:bool)->vec3f{
 if(tail){return ink*1.1+glow;}
 let sum=clamp(cam.space[0].rgb+filmSide(cam.space[1],cam.space[2],n)+filmSide(cam.space[3],cam.space[4],n),vec3f(0.),vec3f(1.99));
 let light=pow(sum,vec3f(2.2))*(.35+.65*contact);
 // A small glint of the stronger light, so metal still reads as metal.
 let to=cam.space[2].xyz;
 let width=finish.x*finish.x+.02;
 let shine=brdf(v,to,n,width)*max(0.,dot(n,to));
 let sun=cam.space[1].rgb*cam.space[1].rgb;
 let f0=mix(vec3f(.04),max(ink,vec3f(.041)),finish.y);
 return ink*light+sun*f0*(.5*shine/(1.+.2*shine))+glow;
}
// Scenery out there: its colour is final, so the map's response that follows (present.wgsl) is taken off first.
fn filmStill(c:vec3f)->vec3f{
 let q=u32(round(cam.space[2].w*16777216.));
 if(q==0u){return c;}
 let b=c*127./max(vec3f(f32(q&255u),f32((q>>8u)&255u),f32((q>>16u)&255u)),vec3f(50.));
 let l=max(.00001,dot(b,vec3f(.2126,.7152,.0722)));
 return b*pow(l/.18,1./clamp(cam.space[0].w-2.,.4,2.)-1.);
}
