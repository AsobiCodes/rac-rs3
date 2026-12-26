// sun_edge.rs. One ray per pixel, spread round the sun's disc in a 3 x 3 order: nine neighbours hold nine even parts of the soft edge.
fn sunEdge(p:vec2i,z:f32,d:vec3f,g:vec4u)->vec4f{
 let own=textureLoad(sun,p,0);
 if(cam.space[4].w<.5){return own;}
 var near:array<f32,8>;var spread=0.;
 for(var i=0;i<8;i++){
  let k=i+select(0,1,i>3);
  near[i]=textureLoad(sun,clamp(p+vec2i(k%3-1,k/3-1),vec2i(0),vec2i(wh)-1),0).x;
  spread=max(spread,abs(near[i]-own.x));
 }
 if(spread<.02){return own;}
 // Only the same surface: its plane and its direction, never what lies in front of it or behind.
 let face=normalize(unpack4x8snorm(g.y).xyz+vec3f(0.,0.,.0001));
 let plane=dot(face,d)*z;let reach=.012+.0015*z;
 var sum=own.x;var count=1.;
 for(var i=0;i<8;i++){
  let k=i+select(0,1,i>3);
  let q=clamp(p+vec2i(k%3-1,k/3-1),vec2i(0),vec2i(wh)-1);
  if(abs(dot(face,dir(q))*dist(q)-plane)>reach || dot(face,unpack4x8snorm(textureLoad(gb,q,0).y).xyz)<.7){continue;}
  sum+=near[i];count+=1.;
 }
 return vec4f(sum/count,own.yzw);
}
