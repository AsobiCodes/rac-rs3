// Where one ground picture ends and the next begins, both run into each other (seams.rs lays the table, page_seams.rs finds the borders).
// `seamData`: 0 = on, mask of the cells, first list, first border / 1 = reach in metres, size of a cell, share of the noise, softness /
// 2.. one line a page: w over 4 = it has borders / cells (place, first, count)
// / lists of borders / borders: both ends with the two pages, and for either page how its picture goes on over the border, turned back
// as in a mirror. With the page number: bit 11 = two bodies that stand in one another (short reach), above it the way from that page's
// side over the border, in the other face. Never a part of the picture that lies past its own edge (a painted way to sand would bring the sand of its far side).
@group(0) @binding(38) var<storage,read> seamData:array<vec4u>;
struct SeamPage{page:u32,phi:f32,uv:vec2f,gu:vec3f,gv:vec3f,score:f32}
struct SeamSkin{rgb:vec3f,n:vec3f,cavity:f32,rough:f32}
// The pages mixed into this point besides the one it is lit as, with their shares; the picture's directions of that one when it is a neighbour's.
var<private> seamCount:u32=0u;
var<private> seamSide:array<SeamPage,2>;
var<private> seamShare:array<f32,2>;
var<private> seamTurned:bool=false;
var<private> seamGu:vec3f;
var<private> seamGv:vec3f;
fn seamHash(c:vec3i)->u32{
 let q=vec3u(c+vec3i(1024))&vec3u(2047u,2047u,1023u);
 return q.x|(q.y<<11u)|(q.z<<22u);
}
fn seamRand(c:vec3f)->f32{let q=fract(c*vec3f(.1031,.1030,.0973));let d=dot(q,q.yzx+33.33);return fract((q.x+q.y+2.*d)*(q.z+d));}
fn seamNoise(p:vec3f)->f32{
 let i=floor(p);let t=p-i;let f=t*t*(3.-2.*t);
 let a=mix(vec4f(seamRand(i),seamRand(i+vec3f(0.,1.,0.)),seamRand(i+vec3f(0.,0.,1.)),seamRand(i+vec3f(0.,1.,1.))),
  vec4f(seamRand(i+vec3f(1.,0.,0.)),seamRand(i+vec3f(1.,1.,0.)),seamRand(i+vec3f(1.,0.,1.)),seamRand(i+vec3f(1.,1.,1.))),f.x);
 let b=mix(a.xz,a.yw,f.y);return mix(b.x,b.y,f.z);
}
fn seamWay(w:u32)->vec3f{
 let q=vec2f(f32(w&1023u),f32((w>>10u)&1023u))/511.5-1.;var v=vec3f(q,1.-abs(q.x)-abs(q.y));
 if(v.z<0.){v=vec3f((1.-abs(q.yx))*select(vec2f(-1.),vec2f(1.),q>=vec2f(0.)),v.z);}
 return normalize(v);
}
// How the picture lies under one pixel: the words the first pass would have stored for this page here (visibility.wgsl, encode).
fn seamWords(g:vec4u,s:SeamPage,z:f32,d:vec3f,n:vec3f)->vec4u{
 let k=z*cam.r.w/1280.;let dn=min(-.05,dot(n,d));
 let x=cam.r.xyz*k;let y=-cam.u.xyz*k;let rx=x-d*dot(x,n)/dn;let ry=y-d*dot(y,n)/dn;
 let dx=vec2f(dot(s.gu,rx),dot(s.gv,rx));let dy=vec2f(dot(s.gu,ry),dot(s.gv,ry));
 let major=select(dx,dy,dot(dx,dx)<dot(dy,dy));let long=max(1.e-14,dot(major,major));
 let rho=clamp(.5*log2(long)+24.,0.,31.);
 let anis=u32(round(saturate(1.-abs(dx.x*dy.y-dx.y*dy.x)/max(1.e-7,long))*63.));
 let axis=major*inverseSqrt(long);
 var o=g;o.x=pack2x16unorm(fract(s.uv));
 o.y=(g.y&0x00ffffffu)|(pack4x8snorm(vec4f(0.,0.,0.,axis.x))&0xff000000u);
 o.z=(g.z&0x00ffffffu)|(pack4x8unorm(vec4f(0.,0.,0.,axis.y*.5+.5))&0xff000000u);
 o.w=s.page|(u32(rho*256.)<<12u)|(anis<<26u);
 return o;
}
fn seamLift(page:u32,uv:vec2f,g:vec4u)->f32{
 let ticket=pageTicket(page);if(ticket.x<1.){return .5;}
 let mip=max(0.,f32((g.w>>12u)&16383u)/256.-24.+10.-f32(9u-textureNumLevels(pagePair)));
 return textureSampleLevel(pagePair,linear,uv,2*i32(ticket.x)-1,mip).r;
}
// The point as the page that shows most there; what the others add waits in seamSide.
fn seamMeet(g:vec4u,z:f32,d:vec3f)->vec4u{
 seamCount=0u;seamTurned=false;
 let head=seamData[0];let own=g.w&4095u;
 if(head.x==0u || own>=2048u || z>140.){return g;}
 if(bitcast<f32>(seamData[2u+own].w)<4.){return g;}
 let par=bitcast<vec4f>(seamData[1]);let pos=eye()+z*d;let c=vec3i(floor(pos/par.y));let key=seamHash(c);
 var at=(key*2654435769u)>>8u;var row=vec4u(0u);
 for(var i=0u;i<12u;i++){row=seamData[2050u+((at+i)&head.y)];if(row.z==0u || row.x==key){break;}}
 if(row.z==0u || row.x!=key){return g;}
 let n=normal(g,d);
 var side:array<SeamPage,4>;var near:array<f32,4>;var count=1u;var met=false;
 side[0]=SeamPage(own,1.,unpack2x16unorm(g.x),vec3f(0.),vec3f(0.),0.);near[0]=par.x;
 for(var i=0u;i<row.z;i++){
  let k=row.y+i;let b=head.w+6u*seamData[head.z+(k>>2u)][k&3u];
  let a0=seamData[b];let a1=seamData[b+1u];
  let A=bitcast<vec3f>(a0.xyz);let e=bitcast<vec3f>(a1.xyz)-A;let r=pos-A;
  let off=r-e*saturate(dot(r,e)/max(1.e-6,dot(e,e)));let far=length(off);
  if(far>=par.x){continue;}
  for(var h=0u;h<2u;h++){
   let mark=select(a0.w,a1.w,h==1u);let page=mark&2047u;let reach=select(par.x,min(par.x,.5),(mark&2048u)!=0u);var j=0u;
   if(far>=reach){continue;}
   while(j<count && side[j].page!=page){j++;}
   if(j==count){
    if(count==4u){
     // The furthest makes room.
     j=1u;if(near[2]>near[j]){j=2u;}if(near[3]>near[j]){j=3u;}
     if(near[j]<=far){continue;}
    }else{count++;}
    near[j]=par.x;
   }
   if(far>near[j]){continue;}
   let U=bitcast<vec4f>(seamData[b+2u+2u*h]);let V=bitcast<vec4f>(seamData[b+3u+2u*h]);
   if(j==0u){
    // Its own face: the same steps the other way, in its own plane.
    let ed=normalize(e);let into=normalize(cross(ed,n)+vec3f(0.,0.,1.e-9));let turn=into*select(-1.,1.,dot(off,into)>=0.);
    let away=seamWay(mark>>12u);met=true;near[0]=far;
    side[0].gu=ed*dot(ed,U.xyz)+turn*dot(away,U.xyz);side[0].gv=ed*dot(ed,V.xyz)+turn*dot(away,V.xyz);
   }else{
    // The neighbour's picture goes on in the face this point lies in.
    if(abs(dot(n,normalize(cross(U.xyz,V.xyz)+vec3f(0.,0.,1.e-12))))<.5){continue;}
    near[j]=far;side[j]=SeamPage(page,1.-far/reach,vec2f(U.w+dot(U.xyz,r),V.w+dot(V.xyz,r)),U.xyz,V.xyz,0.);
   }
  }
 }
 if(!met || count<2u){return g;}
 var top=-9.;
 for(var j=0u;j<count;j++){
  let s=side[j];let off=vec3f(f32(s.page&63u)*1.7,f32(s.page>>6u)*3.1,f32(s.page&15u)*.7);
  let ragged=.65*seamNoise(pos*1.9+off)+.35*seamNoise(pos*6.3+off);
  let words=select(g,seamWords(g,s,z,d,n),vec4<bool>(j>0u));
  side[j].score=s.phi+.5*(seamLift(s.page,fract(s.uv),words)-.5)+par.z*(ragged-.5);
  top=max(top,side[j].score);
 }
 var share:array<f32,4>;var all=0.;var best=0u;
 for(var j=0u;j<count;j++){
  share[j]=max(0.,side[j].score-top+par.w)*saturate(side[j].phi*6.);all+=share[j];
  if(share[j]>share[best]){best=j;}
 }
 // The two strongest beside it.
 for(var j=0u;j<count;j++){
  if(j==best || share[j]<.004*all){continue;}
  if(seamCount<2u){seamSide[seamCount]=side[j];seamShare[seamCount]=share[j];seamCount++;}
  else{let w=select(0u,1u,seamShare[1]<seamShare[0]);if(share[j]>seamShare[w]){seamSide[w]=side[j];seamShare[w]=share[j];}}
 }
 var kept=share[best];for(var j=0u;j<seamCount;j++){kept+=seamShare[j];}
 for(var j=0u;j<seamCount;j++){seamShare[j]/=kept;}
 if(best==0u){return g;}
 seamTurned=true;seamGu=side[best].gu;seamGv=side[best].gv;
 return seamWords(g,side[best],z,d,n);
}
// Metres for the whole width and height of a picture, from its steps for a metre.
fn seamFrame(gu:vec3f,gv:vec3f,n:vec3f)->array<vec3f,2>{
 let e=dot(gu,gu);let f=dot(gu,gv);let h=dot(gv,gv);let k=1./max(1.e-12,e*h-f*f);
 let T=(gu*h-gv*f)*k;let B=(gv*e-gu*f)*k;
 return array<vec3f,2>(T-n*dot(T,n),B-n*dot(B,n));
}
// A picture that ends here does not take the colour of its far side into its last points (a thin bright line along the border).
fn seamInside(uv:vec2f,g:vec4u)->vec2f{
 let k=min(.02,.8*exp2(f32((g.w>>12u)&16383u)/256.-24.));return clamp(uv,vec2f(k),vec2f(1.-k));
}
fn seamMix(g:vec4u,z:f32,d:vec3f,v:vec3f,face:vec3f,first:SeamSkin)->SeamSkin{
 var o=first;var left=1.;for(var j=0u;j<seamCount;j++){left-=seamShare[j];}
 var rgb=first.rgb*left;var n=first.n*left;var cavity=first.cavity*left;var rough=max(0.,first.rough)*left;var known=select(0.,left,first.rough>=0.);
 for(var j=0u;j<seamCount;j++){
  let s=seamSide[j];let w=seamShare[j];let words=seamWords(g,s,z,d,face);let uv=seamInside(fract(s.uv),words);
  rgb+=w*surface(s.page,uv,words).rgb;
  var m=face;var low=vec2f(1.);
  let ticket=pageTicket(s.page);
  if(ticket.x>0.){
   let layer=2*i32(ticket.x)-2;let major=f32((words.w>>12u)&16383u)/256.-24.;let anis=f32(words.w>>26u)/63.;
   let mip=max(0.,major+log2(max(.25,1.-anis))-.35+10.-f32(9u-textureNumLevels(pagePair)));
   low=textureSampleLevel(pagePair,linear,uv,layer+1,mip).rg;
   let k=(textureSampleLevel(pagePair,linear,uv,layer,mip).rg*255.-128.)/127.*ticket.z;let t=seamFrame(s.gu,s.gv,face);
   m=normalize(normalize(t[0])*k.x-normalize(t[1])*k.y+face*sqrt(max(.06,1.-dot(k,k))));
   low.r=.84+.16*low.r;
   if(low.g<=.995){rough+=w*low.g;known+=w;}
  }
  n+=w*m;cavity+=w*low.r;
 }
 o.rgb=rgb;o.n=normalize(n);o.n=normalize(o.n+v*max(0.,.05-dot(o.n,v)));o.cavity=cavity;
 // A page without a roughness picture has its material's own.
 o.rough=select(-1.,rough/max(.001,known),known>.5);
 return o;
}
