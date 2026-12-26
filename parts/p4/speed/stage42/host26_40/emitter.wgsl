// Only query the world along the selected direction. Never feed an emitter
// intersection to the jittered environment ray. Mask 1 is static scenery.
fn fxVisible(p:vec3f,n:vec3f,h:vec3f,radius:f32)->f32{
 let toLight=h-.018*n;
 let len=length(toLight);
 if(len<=radius+.006){return 1.;}
 var rq:ray_query;
 rayQueryInitialize(&rq,world,RayDesc(5u,1u,.004,len-radius,p+.018*n,toLight/len));
 rayQueryProceed(&rq);
 return select(1.,0.,rayQueryGetCommittedIntersection(&rq).kind!=0u);
}

// Use the interpolated receiver normal, before stochastic grain and microrelief.
// The cone integrates microsurface spread. An equal-endpoint sweep is a sphere.
fn fxSpec(p:vec3f,n:vec3f,v:vec3f,m:vec4f)->vec3f{
 let count=u32(cam.fxCount.x);
 if(count==0u){return vec3f(0.);}
 let ray=reflect(-v,n);
 let rough=saturate(m.x);
 let slope=.008+.31*rough*rough;
 var light=vec3f(0.);
 var run=-1.;
 var best=0.;
 var chosen=vec4f(0.);
 var rgb=vec3f(0.);
 for(var i=0u;i<count;i+=8u){
  let bound=cam.fxBounds[i/8u];
  let delta=bound.xyz-p;
  let t=dot(delta,ray);
  let edge=t+bound.w;
  let broad=bound.w+slope*min(75.,edge);
  let side=delta-ray*t;
  if(edge<=0. || t-bound.w>75. || dot(side,side)>broad*broad){continue;}
  for(var j=i;j<min(i+8u,count);j++){
   let a=cam.fxShape[j*3u];
   let b=cam.fxShape[j*3u+1u];
   let ab=b.xyz-a.xyz;
   let start=a.xyz-p;
   let axis=dot(ray,ab);
   let z=dot(ray,start);
   let lateral=ab-axis*ray;
   let offset=start-z*ray;
   // Closest point to the mirror ray, with the axial interval clipped.
   var u=saturate(-dot(offset,lateral)/max(1e-12,dot(lateral,lateral)));
   if(min(z,z+axis)<=0. || max(z,z+axis)>=75.){
    if(max(z,z+axis)<=0. || min(z,z+axis)>=75.){continue;}
    let ends=(vec2f(.0001,74.9999)-z)/axis;
    u=saturate(clamp(u,min(ends.x,ends.y),max(ends.x,ends.y)));
   }
   let h=start+u*ab;
   let along=z+u*axis;
   if(along<=0. || along>=75.){continue;}
   let miss=offset+u*lateral;
   let width=a.w+slope*along;
   let q=dot(miss,miss)/(width*width);
   if(q>=1.){continue;}
   let facing=smoothstep(-a.w,a.w,dot(n,h));
   let power=(1.-q)*(1.-q)*(a.w/width)*facing*(1.-smoothstep(70.,75.,along));
   if(run!=b.w){
    if(best>0.){light+=rgb*best*fxVisible(p,n,chosen.xyz,chosen.w);}
    run=b.w;best=0.;
   }
   if(power>best){
    best=power;chosen=vec4f(h,a.w);rgb=cam.fxShape[j*3u+2u].rgb;
   }
  }
 }
 if(best>0.){light+=rgb*best*fxVisible(p,n,chosen.xyz,chosen.w);}
 let grazing=pow(1.-saturate(dot(n,v)),4.);
 let response=.035+.24*m.y+.08*m.z+.08*m.w+.22*grazing*max(m.w,m.z);
 return light*response;
}
