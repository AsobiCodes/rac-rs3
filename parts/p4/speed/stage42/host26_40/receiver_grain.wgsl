fn grProject(x:vec3f,g:vec3f)->vec2f{
 let a=abs(g);return select(select(x.yz,x.xz,a.y>a.x),x.xy,a.z>=max(a.x,a.y));
}
fn grGrain(p:vec2i,pos:vec3f,d:vec3f,z:f32,g:vec3f,n:vec3f,st:vec2f,uv:vec2f,tag:u32)->vec4f{
 let basis=room[tag];let opt=room[tag+1u];let local=room[tag+2u].z==1.;
 let stepX=cam.r.xyz*z*cam.r.w/1280.;let stepY= -cam.u.xyz*z*cam.r.w/1280.;
 let denom=min(-.0001,dot(g,d));
 let dx=stepX-d*dot(g,stepX)/denom;let dy=stepY-d*dot(g,stepY)/denom;
 var du:vec2f;var dv:vec2f;var coords:vec2f;
 if(local){
  let ux=fract(unpack2x16unorm(textureLoad(gb,p+vec2i(1,0),0).x)-uv+.5)-.5;
  let uy=fract(unpack2x16unorm(textureLoad(gb,p+vec2i(0,1),0).x)-uv+.5)-.5;
  du=ux*2.*opt.y;dv=uy*2.*opt.y;coords=st*2.*opt.y;
 }else{
  du=grProject(dx,g)*opt.y;dv=grProject(dy,g)*opt.y;coords=grProject(pos,g)*opt.y;
 }
 let lod=max(0.,8.68+.5*log2(max(max(dot(du,du),dot(dv,dv)),1e-10)));
 let grain=textureSampleLevel(atlas,linear,fract(coords),i32(basis.x),lod);
 let slopes=(grain.xy-.5)*opt.z*select(1.43,1.04,basis.z>.23);
 let a=cross(dy,n);let b=cross(n,dx);
 let t=a*du.x+b*dv.x;let r=a*du.y+b*dv.y;
 let bump=t*inverseSqrt(max(1e-20,dot(t,t)))*slopes.x+r*inverseSqrt(max(1e-20,dot(r,r)))*slopes.y;
 return vec4f(normalize(n+bump*sign(dot(dx,a))),max(.56,1.+opt.z*(grain.z-.5)*1.57));
}
