// Relief of a picture that brought its own normal, height and roughness pictures (page_relief.rs). `pagePair` holds two layers for
// each: normal x, y / height, roughness. The page's kind carries the ticket in its fraction: layer pair + 1, depth in mm, strength / 10.
@group(0) @binding(36) var pagePair:texture_2d_array<f32>;
@group(0) @binding(37) var pagePaint:texture_2d_array<f32>; // the colours of the same pictures, one layer each (samplePage)
struct PageRelief{st:vec2f,n:vec3f,rough:f32,cavity:f32}
struct PageStep{at:vec3f,uv:vec2f,ok:bool}
fn pageTicket(slot:u32)->vec3f{
 let w=u32(fract(pages[slot].info.z)*524288.);
 return vec3f(f32(w>>11u),f32((w>>5u)&63u)*.001,f32(w&31u)*.1);
}
// The way to a neighbour on the same face and in the same piece of the picture; at an edge or a seam the other side is taken.
fn pageStep(p:vec2i,o:vec2i,far:f32,pos:vec3f,slot:u32,uv:vec2f,n:vec3f)->PageStep{
 for(var side=1;side>-2;side-=2){
  let q=p+o*side;let g=textureLoad(gb,q,0);
  if((g.w&4095u)!=slot){continue;}
  let t=fract(unpack2x16unorm(g.x)-uv+.5)-.5;
  if(any(abs(t)>vec2f(far))){continue;}
  let r=dir(q);
  if(dot(normal(g,r),n)<.8){continue;}
  let s=eye()+dist(q)*r-pos;
  if(abs(dot(s,n))>.4*length(s)){continue;}
  return PageStep(s,t,true);
 }
 return PageStep(vec3f(0.),vec2f(0.),false);
}
fn pageRelief(p:vec2i,z:f32,d:vec3f,g:vec4u,slot:u32,uv:vec2f,v:vec3f,n:vec3f,ticket:vec3f)->PageRelief{
 let layer=2*i32(ticket.x)-2;
 let major=f32((g.w>>12u)&16383u)/256.-24.;let span=exp2(major);
 let anis=f32(g.w>>26u)/63.;
 let top=10.-f32(9u-textureNumLevels(pagePair));
 let mip=max(0.,major+log2(max(.25,1.-anis))-.35+top);
 var o=PageRelief(uv,n,-1.,1.);
 // Far enough for the 16 bits of the stored picture place: close to a wall one pixel is less than two of its steps.
 let hop=i32(clamp(ceil(.00037/span),2.,8.));
 let reach=1.7*span*f32(hop)+.00006;let pos=eye()+z*d;
 let a=pageStep(p,vec2i(hop,0),reach,pos,slot,uv,n);let b=pageStep(p,vec2i(0,hop),reach,pos,slot,uv,n);
 let det=a.uv.x*b.uv.y-b.uv.x*a.uv.y;
 let whole=a.ok && b.ok && abs(det)>.02*length(a.uv)*length(b.uv);
 var T=vec3f(0.);var B=vec3f(0.);let nv=dot(n,v);
 if(whole){
  // Metres of the wall for the whole width and height of the picture.
  T=(a.at*b.uv.y-b.at*a.uv.y)/det;B=(b.at*a.uv.x-a.at*b.uv.x)/det;
  T-=n*dot(T,n);B-=n*dot(B,n);
  let depth=ticket.y*(1.-smoothstep(7.,12.,z))*smoothstep(.05,.25,nv)*(1.-smoothstep(2.5,4.5,mip));
  let e=dot(T,T);let f=dot(T,B);let h=dot(B,B);let gram=e*h-f*f;
  if(depth>.0004 && gram>1.e-9){
   let q=vec2f(dot(v,T),dot(v,B));
   let ray=-depth/max(nv,.35)*vec2f(h*q.x-f*q.y,e*q.y-f*q.x)/gram;
   // Under half a texel of the size in use nothing would move.
   let texels=length(ray)*exp2(top-mip);
   if(texels>.5){
    let steps=clamp(ceil(texels*.7),5.,14.);
    var t0=0.;var g0=1.-textureSampleLevel(pagePair,linear,uv,layer+1,mip).r;var hit=0.;
    if(g0>0.){
     hit=1.;
     for(var i=1.;i<=steps;i+=1.){
      let t=i/steps;let gap=1.-textureSampleLevel(pagePair,linear,uv+t*ray,layer+1,mip).r-t;
      if(gap<=0.){hit=mix(t0,t,g0/max(.0001,g0-gap));break;}
      t0=t;g0=gap;
     }
    }
    let push=hit*ray;
    // Nothing is fetched from beyond the edge of the picture: the next wall may wear another one.
    o.st=uv+push*smoothstep(vec2f(0.),abs(push)+.0001,min(uv,1.-uv));
   }
  }
 }
 let low=textureSampleLevel(pagePair,linear,o.st,layer+1,mip).rg;
 o.rough=select(low.g,-1.,low.g>.995);o.cavity=.84+.16*low.r;
 if(whole){
  var axis=vec2f(unpack4x8snorm(g.y).w,unpack4x8unorm(g.z).w*2.-1.);
  var c=textureSampleLevel(pagePair,linear,o.st,layer,mip).rg;
  if(anis>.35){
   let w=axis*span*.25;
   c=.5*(textureSampleLevel(pagePair,linear,o.st-w,layer,mip).rg+textureSampleLevel(pagePair,linear,o.st+w,layer,mip).rg);
  }
  let k=(c*255.-128.)/127.*ticket.z;
  // The picture's green points up in the picture, its place counts down.
  let turned=normalize(T)*k.x-normalize(B)*k.y+n*sqrt(max(.06,1.-dot(k,k)));
  o.n=normalize(turned);o.n=normalize(o.n+v*max(0.,.05-dot(o.n,v)));
 }
 return o;
}
// Roughness, metal, coat, mirror: a wet or polished place mirrors, a rusty one does not, whatever the material of the page is.
fn pageFinish(m:vec4f,rough:f32)->vec4f{
 let shine=1.-rough;let live=smoothstep(.1,.35,shine);
 return vec4f(clamp(rough,.09,1.),m.y,max(m.z*live,.45*smoothstep(.4,.85,shine)),max(m.w*live,.5*smoothstep(.35,.8,shine)));
}
