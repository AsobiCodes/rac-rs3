//! Preserve the forward actor's UV grain, material roughness and short
//! contact queries for split painted fixtures only. Bit 23 is separate from
//! the wardrobe and equipment tags. Other actors keep their existing finish.
pub(crate) fn adapt(text:&mut String) {
    if !text.contains("let liveMask=pages[slot].info.w;"){return;}
    let active=crate::programs::geology::tuned("winner_split_material",0.)>0.5;
    if !active{return;}
    let before="  let f=a.finish;";
    let Some(at)=text.find(before)else{return;};
    text.insert_str(at,r#"  let rigidSurface=tagged(slot,8388608u) && !charted && style==0u && liveMask<= -4096. && liveMask>= -6143.;
  var localAO=light.y;
  if(rigidSurface){
   let rowId=u32(-4096.-liveMask);
   let cameraSep=distance(pos,eye());
   if(cameraSep<14.){
    localAO=mix(placedContact(p,pos,n,distance(pos,grAnchor())),1.,smoothstep(8.,14.,cameraSep));
   }
   let v0=placedGrain(p,pos,d,z,n,n,uv,uv,1040u+rowId*5u,&a);
   a.ink*=v0.w;
   n=v0.xyz;
  }
"#);
    *text=text.replace("let contact=a.ao*light.y*mix(.55,1.,bounce.w);",
                       "let contact=a.ao*localAO*mix(.55,1.,bounce.w);")
        .replace("f,light.xy*vec2f(1.,a.ao),bounce,incident",
                 "f,vec2f(light.x,localAO*a.ao),bounce,incident");
    text.push_str(r#"
fn placedGrain(p:vec2i,pos:vec3f,d:vec3f,z:f32,g:vec3f,n:vec3f,st:vec2f,uv:vec2f,tag:u32,coat:ptr<function,ActorCoat>)->vec4f{
 let basis=room[tag];let opt=room[tag+1u];let local=true;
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
 (*coat).finish.x=clamp((*coat).finish.x+.42*opt.z*(grain.w-.5),.136,.871);
 (*coat).fuzz=opt.w;
 let slopes=(grain.xy-.5)*opt.z*.51*select(1.43,1.04,basis.z>.23);
 let a=cross(dy,n);let b=cross(n,dx);
 let t=a*du.x+b*dv.x;let r=a*du.y+b*dv.y;
 let bump=t*inverseSqrt(max(1e-20,dot(t,t)))*slopes.x+r*inverseSqrt(max(1e-20,dot(r,r)))*slopes.y;
 return vec4f(normalize(n+bump*sign(dot(dx,a))),max(.56,1.+opt.z*(grain.z-.5)*1.57*.51));
}
fn placedContact(px:vec2i,pos:vec3f,gn:vec3f,dst:f32)->f32{
 let feet=false;
 let rad=.16;
 let s=select(vec3f(0.,0.,1.),vec3f(1.,0.,0.),abs(gn.z)>.77);
 let b=normalize(cross(gn,s));let t=cross(gn,b);
 let count=select(3u,8u,dst<3.6);var sum=0.;
 let phase=select(.3,6.283185*grPhase(px),dst<3.6);
 for(var j=0u;j<count;j++){
  let angle=f32(j)*2.39996+phase;let amount=(f32(j)+.37)/f32(count);
  let d=gn*sqrt(1.-amount)+sqrt(amount)*(cos(angle)*b+sin(angle)*t);
  var rq:ray_query;
  rayQueryInitialize(&rq,world,RayDesc(1u,3u,.002,rad,pos+gn*.003,d));
  rayQueryProceed(&rq);
  let h=rayQueryGetCommittedIntersection(&rq);
  if(h.kind!=0u){sum+=1.-smoothstep(0.,rad,h.t);}
 }
 let settle=select(1.,1.+.64*(1.-smoothstep(.36,1.33,dst)),feet);
 return max(.06,1.-sum/f32(count)*.97*settle);
}

"#);
}
